//! Whole-placement greedy-meshed silhouette LOD.
//!
//! A huge schematic cannot be drawn block-by-block through the model-instance path
//! without dropping frames: translucent ghost copies are baked on the CPU every
//! frame, and the host accepts at most 16k model copies. Instead, each placement
//! gets a cached, coarse voxel mesh generated once from the schematic blocks and
//! compressed by greedy rectangle meshing. The full build is then submitted in a
//! few thousand plain `WorldQuad`s, while the nearest blocks keep their full
//! textured models.
//!
//! Block colours come from the game's own stitched block sprites at runtime
//! (`ClientHost::block_sprites` + `sprite_pixels`), so no Mojang colour tables are
//! stored in the mod.

use std::collections::HashMap;
use std::sync::Arc;

use mod_api::{BlockState, ClientHost, SpriteRef, WorldDepth, WorldQuad};
use uuid::Uuid;

use crate::compare::block_state::CellStatus;
use crate::compare::scan::{status_at, ScannedCell};
use crate::placement::placement::{
    ComparisonMode, LayerMode, Placement, RenderStyle,
};
use crate::render::index::RenderIndexKey;
use crate::schematic::palette::PaletteEntry;

/// Dense coarse-grid cells we allow while meshing one placement.
const MAX_GRID_CELLS: u64 = 4_000_000;
/// A factor chosen for a placement mesh is retried with a coarser grid until it fits.
const MAX_FACTOR_ATTEMPTS: u32 = 24;

/// Render pipeline id and fixed GPU buffer sizes for the textured voxel raymarcher.
/// These must match the sizes registered in `register_render_pipelines`.
pub const RAY_PIPELINE_ID: &str = "rustematica:lod";
pub const RAY_VOXEL_BUFFER_BYTES: u32 = 16 * 1024 * 1024;
pub const RAY_FACE_BUFFER_BYTES: u32 = 8 * 1024 * 1024;
pub const RAY_ATLAS_BUFFER_BYTES: u32 = 16 * 1024 * 1024;
pub const RAY_META_BUFFER_BYTES: u32 = 64;

const RAY_MAX_CELLS: usize = (RAY_VOXEL_BUFFER_BYTES / 4) as usize;
const RAY_MAX_STATES: usize = (RAY_FACE_BUFFER_BYTES / 96) as usize;
const RAY_MAX_ATLAS_CELLS: usize = (RAY_ATLAS_BUFFER_BYTES / 1024) as usize;
const RAY_ATLAS_TILE: usize = 16;
const RAY_ATLAS_CELL_BYTES: usize = RAY_ATLAS_TILE * RAY_ATLAS_TILE * 4;

/// Pipeline id for the textured greedy-mesh renderer.
pub const MESH_PIPELINE_ID: &str = "rustematica:mesh";

/// One greedy-meshed textured face rectangle.
#[derive(Clone, Copy, Debug)]
pub struct TexturedQuad {
    pub corners: [[f64; 3]; 4],
    /// Zero-based palette state index (matches the `faces` buffer).
    pub state: u16,
    /// Status code (0 none, 1 match, 2 missing, 3/4 wrong, 5 extra, 6 unknown).
    pub status: u8,
    /// Direction index: Down, Up, North, South, West, East.
    pub face: u8,
}

#[derive(Clone, Debug)]
pub struct TexturedMeshData {
    pub quads: Vec<TexturedQuad>,
    pub factor: u32,
}

/// Textured scene uploaded to the greedy-mesh pipeline.
#[derive(Clone, Debug)]
pub struct TexturedSceneData {
    pub key: LodKey,
    pub placement_id: Uuid,
    pub grid_min: [i32; 3],
    pub opacity: u8,
    pub compare_on: bool,
    pub faces: Vec<u8>,
    pub atlas: Vec<u8>,
    pub primary: TexturedMeshData,
    pub fallback: Option<TexturedMeshData>,
}

impl TexturedSceneData {
    pub fn write_meta(&self, camera: [f64; 3], out: &mut [u8; 64]) {
        out.fill(0);
        let origin = [
            (f64::from(self.grid_min[0]) - camera[0]) as f32,
            (f64::from(self.grid_min[1]) - camera[1]) as f32,
            (f64::from(self.grid_min[2]) - camera[2]) as f32,
        ];
        let mut put = |float_index: usize, value: f32| {
            let offset = float_index * 4;
            out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(0, origin[0]);
        put(1, origin[1]);
        put(2, origin[2]);
        put(3, 1.0);
        put(4, 1.0);
        put(5, 1.0);
        put(6, 1.0);
        put(7, f32::from(self.opacity));
        put(8, if self.compare_on { 1.0 } else { 0.0 });
    }
}

/// Full-resolution (or grid-fit) voxel scene uploaded to the raymarch pipeline.
#[derive(Clone, Debug)]
pub struct RaySceneData {
    pub key: LodKey,
    pub placement_id: Uuid,
    pub grid_min: [i32; 3],
    pub dims: [u32; 3],
    pub cell_size: f32,
    pub opacity: u8,
    pub compare_on: bool,
    pub voxels: Vec<u8>,
    pub faces: Vec<u8>,
    pub atlas: Vec<u8>,
}

impl RaySceneData {
    /// Fill the 64-byte per-frame meta buffer: grid origin relative to the camera,
    /// grid dimensions, ghost opacity and compare flag.
    pub fn write_meta(&self, camera: [f64; 3], out: &mut [u8; 64]) {
        out.fill(0);
        let origin = [
            (f64::from(self.grid_min[0]) - camera[0]) as f32,
            (f64::from(self.grid_min[1]) - camera[1]) as f32,
            (f64::from(self.grid_min[2]) - camera[2]) as f32,
        ];
        let mut put = |float_index: usize, value: f32| {
            let offset = float_index * 4;
            out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(0, origin[0]);
        put(1, origin[1]);
        put(2, origin[2]);
        put(3, self.cell_size);
        put(4, self.dims[0] as f32);
        put(5, self.dims[1] as f32);
        put(6, self.dims[2] as f32);
        put(7, f32::from(self.opacity));
        put(8, if self.compare_on { 1.0 } else { 0.0 });
    }
}

/// Per-face brightness factors, in `Direction::ALL` order:
/// Down, Up, North, South, West, East.
const FACE_SHADE: [u32; 6] = [55, 100, 78, 90, 68, 84];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LodKey {
    render_key: RenderIndexKey,
    origin_x: i32,
    origin_y: i32,
    origin_z: i32,
    rotation: u16,
    mirror: u8,
    opacity: u8,
    layer_min: i32,
    layer_max: i32,
    style: u8,
    comparison: u8,
    scan: Option<(usize, u64)>,
    sprites_version: u64,
    budget: usize,
}

#[derive(Clone, Debug)]
struct StateColors {
    faces_rgb: [[u8; 3]; 6],
    tint_indices: [i8; 6],
    block_state: Option<BlockState>,
}

#[derive(Clone, Debug)]
pub struct CachedLodMesh {
    key: LodKey,
    pub quads: Vec<WorldQuad>,
    pub factor: u32,
}

/// Caches runtime block colours and whole-placement coarse meshes.
pub struct LodCache {
    colors: HashMap<String, StateColors>,
    colors_version: u64,
    meshes: HashMap<Uuid, CachedLodMesh>,
    ray_scene: Option<RaySceneData>,
    textured_scene: Option<TexturedSceneData>,
}

impl Default for LodCache {
    fn default() -> Self {
        Self {
            colors: HashMap::new(),
            colors_version: u64::MAX,
            meshes: HashMap::new(),
            ray_scene: None,
            textured_scene: None,
        }
    }
}

impl LodCache {
    pub fn clear(&mut self) {
        self.colors.clear();
        self.colors_version = u64::MAX;
        self.meshes.clear();
        self.ray_scene = None;
        self.textured_scene = None;
    }

    pub fn retain(&mut self, active: &std::collections::HashSet<Uuid>) {
        self.meshes.retain(|id, _| active.contains(id));
        if self
            .ray_scene
            .as_ref()
            .is_some_and(|scene| !active.contains(&scene.placement_id))
        {
            self.ray_scene = None;
        }
        if self
            .textured_scene
            .as_ref()
            .is_some_and(|scene| !active.contains(&scene.placement_id))
        {
            self.textured_scene = None;
        }
    }

    pub fn remove(&mut self, id: &Uuid) {
        self.meshes.remove(id);
        if self
            .ray_scene
            .as_ref()
            .is_some_and(|scene| scene.placement_id == *id)
        {
            self.ray_scene = None;
        }
        if self
            .textured_scene
            .as_ref()
            .is_some_and(|scene| scene.placement_id == *id)
        {
            self.textured_scene = None;
        }
    }

    pub fn textured_scene(&self) -> Option<&TexturedSceneData> {
        self.textured_scene.as_ref()
    }

    /// Build or reuse the textured greedy-mesh scene for one huge placement.
    pub fn ensure_textured_scene(
        &mut self,
        host: &dyn ClientHost,
        placement: &Placement,
        scan_cells: Option<&[ScannedCell]>,
        scan_sig: Option<(usize, u64)>,
        player_world_y: Option<i32>,
        quad_budget: usize,
    ) -> Option<&TexturedSceneData> {
        let bounds = placement.schematic.bounds()?;
        let min_sy = bounds.1;
        let (layer_min, layer_max) = placement.schematic_y_range(player_world_y, min_sy);
        let sprites_version = host.block_sprites_version();
        let key = LodKey {
            render_key: RenderIndexKey::for_placement(placement),
            origin_x: placement.origin.x,
            origin_y: placement.origin.y,
            origin_z: placement.origin.z,
            rotation: placement.rotation.degrees(),
            mirror: mirror_key(placement.mirror),
            opacity: placement.opacity,
            layer_min,
            layer_max,
            style: style_key(&placement.render_style),
            comparison: comparison_key(&placement.comparison_mode),
            scan: scan_sig,
            sprites_version,
            budget: quad_budget,
        };
        let needs_build = self
            .textured_scene
            .as_ref()
            .is_none_or(|scene| scene.placement_id != placement.id || scene.key != key);
        if needs_build {
            let scene = build_textured_scene(
                host,
                placement,
                scan_cells,
                player_world_y,
                sprites_version,
                quad_budget,
                key,
            );
            self.textured_scene = scene;
        }
        self.textured_scene.as_ref()
    }

    /// Build or reuse the raymarch scene for one huge placement.
    pub fn ensure_ray_scene(
        &mut self,
        host: &dyn ClientHost,
        placement: &Placement,
        scan_cells: Option<&[ScannedCell]>,
        scan_sig: Option<(usize, u64)>,
        player_world_y: Option<i32>,
    ) -> Option<&RaySceneData> {
        let bounds = placement.schematic.bounds()?;
        let min_sy = bounds.1;
        let (layer_min, layer_max) = placement.schematic_y_range(player_world_y, min_sy);
        let sprites_version = host.block_sprites_version();
        let key = LodKey {
            render_key: RenderIndexKey::for_placement(placement),
            origin_x: placement.origin.x,
            origin_y: placement.origin.y,
            origin_z: placement.origin.z,
            rotation: placement.rotation.degrees(),
            mirror: mirror_key(placement.mirror),
            opacity: placement.opacity,
            layer_min,
            layer_max,
            style: style_key(&placement.render_style),
            comparison: comparison_key(&placement.comparison_mode),
            scan: scan_sig,
            sprites_version,
            budget: 0,
        };
        let needs_build = self
            .ray_scene
            .as_ref()
            .is_none_or(|scene| scene.placement_id != placement.id || scene.key != key);
        if needs_build {
            let scene = build_ray_scene(
                host,
                placement,
                scan_cells,
                player_world_y,
                sprites_version,
                key,
            );
            self.ray_scene = scene;
        }
        self.ray_scene.as_ref()
    }

    pub fn ray_scene(&self) -> Option<&RaySceneData> {
        self.ray_scene.as_ref()
    }

    /// Build or reuse the coarse whole-placement mesh.
    pub fn ensure_mesh(
        &mut self,
        host: &dyn ClientHost,
        placement: &Placement,
        scan_cells: Option<&[ScannedCell]>,
        scan_sig: Option<(usize, u64)>,
        player_world_y: Option<i32>,
        budget: usize,
    ) -> &CachedLodMesh {
        let bounds = placement.schematic.bounds().unwrap_or((0, 0, 0, 0, 0, 0));
        let min_sy = bounds.1;
        let (layer_min, layer_max) = placement.schematic_y_range(player_world_y, min_sy);
        let sprites_version = host.block_sprites_version();
        let key = LodKey {
            render_key: RenderIndexKey::for_placement(placement),
            origin_x: placement.origin.x,
            origin_y: placement.origin.y,
            origin_z: placement.origin.z,
            rotation: placement.rotation.degrees(),
            mirror: mirror_key(placement.mirror),
            opacity: placement.opacity,
            layer_min,
            layer_max,
            style: style_key(&placement.render_style),
            comparison: comparison_key(&placement.comparison_mode),
            scan: scan_sig,
            sprites_version,
            budget,
        };
        let needs_build = match self.meshes.get(&placement.id) {
            Some(cached) => cached.key != key,
            None => true,
        };
        if needs_build {
            let mesh = self.build_mesh(
                host,
                placement,
                scan_cells,
                player_world_y,
                budget,
                sprites_version,
                key,
            );
            self.meshes.insert(placement.id, mesh);
        }
        self.meshes
            .get(&placement.id)
            .expect("lod mesh inserted above")
    }

    fn build_mesh(
        &mut self,
        host: &dyn ClientHost,
        placement: &Placement,
        scan_cells: Option<&[ScannedCell]>,
        player_world_y: Option<i32>,
        budget: usize,
        sprites_version: u64,
        key: LodKey,
    ) -> CachedLodMesh {
        let empty = CachedLodMesh {
            key,
            quads: Vec::new(),
            factor: 1,
        };
        if budget == 0 || placement.opacity == 0 {
            return empty;
        }
        let Some(bounds) = placement.schematic.bounds() else {
            return empty;
        };
        let tb = placement
            .transform()
            .transform_bounds(bounds);
        let (min_x, min_y, min_z) = (
            placement.origin.x.saturating_add(tb.0),
            placement.origin.y.saturating_add(tb.1),
            placement.origin.z.saturating_add(tb.2),
        );
        let (max_x, max_y, max_z) = (
            placement.origin.x.saturating_add(tb.3),
            placement.origin.y.saturating_add(tb.4),
            placement.origin.z.saturating_add(tb.5),
        );
        let wx = (max_x as i64 - min_x as i64 + 1).max(1) as u64;
        let wy = (max_y as i64 - min_y as i64 + 1).max(1) as u64;
        let wz = (max_z as i64 - min_z as i64 + 1).max(1) as u64;
        let volume = wx.saturating_mul(wy).saturating_mul(wz);

        // Collect the block states that actually occur under the active layer filter.
        let mut state_ids: HashMap<usize, u32> = HashMap::new();
        let mut state_strings: Vec<Arc<str>> = Vec::new();
        let mut block_count = 0usize;
        for block in placement.iter_blocks(player_world_y) {
            block_count += 1;
            let entry_key = block.entry as *const PaletteEntry as usize;
            if !state_ids.contains_key(&entry_key) {
                let id = state_strings.len() as u32;
                state_ids.insert(entry_key, id);
                state_strings.push(Arc::from(block.entry.state_string()));
            }
        }
        if block_count == 0 {
            return empty;
        }

        // Resolve sprite-average face colours from the player's resources.
        if self.colors_version != sprites_version {
            self.colors.clear();
            self.colors_version = sprites_version;
        }
        let missing: Vec<Arc<str>> = state_strings
            .iter()
            .filter(|s| !self.colors.contains_key(s.as_ref()))
            .cloned()
            .collect();
        if !missing.is_empty() {
            let resolved = resolve_state_colors(host, &missing);
            self.colors.extend(resolved);
        }

        let sample_pos = [
            min_x.saturating_add((max_x - min_x) / 2),
            min_y.saturating_add((max_y - min_y) / 2),
            min_z.saturating_add((max_z - min_z) / 2),
        ];
        let mut natural_tinted: Vec<[[u8; 3]; 6]> = Vec::with_capacity(state_strings.len());
        for state in &state_strings {
            let block_id = state.split('[').next().unwrap_or(state);
            let Some(colors) = self.colors.get(state.as_ref()) else {
                natural_tinted.push([[0xB8, 0xBC, 0xC8]; 6]);
                continue;
            };
            let mut faces = [[0u8; 3]; 6];
            for side in 0..6 {
                let mut rgb = colors.faces_rgb[side];
                let tint_index = colors.tint_indices[side];
                if tint_index >= 0 {
                    let tint = colors
                        .block_state
                        .and_then(|s| host.block_tint_color(s, i32::from(tint_index), sample_pos))
                        .map(|c| {
                            [
                                ((c >> 16) & 0xFF) as u8,
                                ((c >> 8) & 0xFF) as u8,
                                (c & 0xFF) as u8,
                            ]
                        })
                        .unwrap_or_else(|| {
                            let c = crate::render::tint_index_color(block_id, i32::from(tint_index));
                            [
                                ((c >> 16) & 0xFF) as u8,
                                ((c >> 8) & 0xFF) as u8,
                                (c & 0xFF) as u8,
                            ]
                        });
                    for ch in 0..3 {
                        rgb[ch] = ((u32::from(rgb[ch]) * u32::from(tint[ch])) / 255) as u8;
                    }
                }
                faces[side] = rgb;
            }
            natural_tinted.push(faces);
        }

        let mut factor = initial_factor(volume, block_count);
        for _ in 0..MAX_FACTOR_ATTEMPTS {
            // Grid dimensions for this factor.
            let gw = ((wx + u64::from(factor) - 1) / u64::from(factor)).max(1) as usize;
            let gh = ((wy + u64::from(factor) - 1) / u64::from(factor)).max(1) as usize;
            let gd = ((wz + u64::from(factor) - 1) / u64::from(factor)).max(1) as usize;
            let cells = gw.saturating_mul(gh).saturating_mul(gd);
            if cells == 0 || cells as u64 > MAX_GRID_CELLS.saturating_mul(2) {
                factor = factor.saturating_mul(2);
                continue;
            }
            if let Some(quads) = build_mesh_at_factor(
                placement,
                scan_cells,
                player_world_y,
                budget,
                factor,
                (min_x, min_y, min_z),
                (gw, gh, gd),
                &state_ids,
                &natural_tinted,
            ) {
                return CachedLodMesh {
                    key,
                    quads,
                    factor,
                };
            }
            factor = next_factor(factor);
        }
        empty
    }
}

fn mirror_key(mirror: crate::schematic::transform::Mirror) -> u8 {
    match mirror {
        crate::schematic::transform::Mirror::None => 0,
        crate::schematic::transform::Mirror::X => 1,
        crate::schematic::transform::Mirror::Z => 2,
        crate::schematic::transform::Mirror::XZ => 3,
    }
}

fn style_key(style: &RenderStyle) -> u8 {
    match style {
        RenderStyle::All => 0,
        RenderStyle::Missing => 1,
        RenderStyle::WrongBlock => 2,
        RenderStyle::RegionOutline => 3,
        RenderStyle::OriginMarker => 4,
    }
}

fn comparison_key(mode: &ComparisonMode) -> u8 {
    match mode {
        ComparisonMode::Off => 0,
        ComparisonMode::On => 1,
        ComparisonMode::OnHighlight => 2,
    }
}

fn initial_factor(volume: u64, block_count: usize) -> u32 {
    let mut factor = if volume <= MAX_GRID_CELLS {
        1
    } else {
        ((volume as f64 / MAX_GRID_CELLS as f64).cbrt().ceil() as u32).max(2)
    };
    if block_count > 20_000 {
        factor = factor.max(2);
    }
    factor
}

fn next_factor(factor: u32) -> u32 {
    if factor < 4 {
        factor + 1
    } else {
        factor.saturating_mul(2)
    }
}

fn status_code(status: Option<CellStatus>) -> u8 {
    match status {
        None => 0,
        Some(CellStatus::Match) => 1,
        Some(CellStatus::Missing) => 2,
        Some(CellStatus::WrongBlock) => 3,
        Some(CellStatus::WrongState) => 4,
        Some(CellStatus::Extra) => 5,
        Some(CellStatus::Unknown) => 6,
    }
}

fn status_from_code(code: u8) -> Option<CellStatus> {
    match code {
        1 => Some(CellStatus::Match),
        2 => Some(CellStatus::Missing),
        3 => Some(CellStatus::WrongBlock),
        4 => Some(CellStatus::WrongState),
        5 => Some(CellStatus::Extra),
        6 => Some(CellStatus::Unknown),
        _ => None,
    }
}

fn status_rank(code: u8) -> u8 {
    match code {
        3 | 4 => 5,
        1 => 4,
        6 => 3,
        2 => 2,
        5 => 1,
        _ => 0,
    }
}

#[inline]
fn face_color(
    natural: &[[[u8; 3]; 6]],
    state: usize,
    status_code: u8,
    side: usize,
    opacity: u8,
    compare_on: bool,
) -> u32 {
    let status = status_from_code(status_code);
    let alpha = crate::render::ghost_alpha(status, opacity);
    if alpha == 0 {
        return 0;
    }
    let rgb = match status {
        Some(CellStatus::Match) => {
            let c = crate::render::status_rgb(Some(CellStatus::Match));
            [(c >> 16) as u8, (c >> 8) as u8, c as u8]
        }
        Some(st) if compare_on => {
            let c = crate::render::status_rgb(Some(st));
            [(c >> 16) as u8, (c >> 8) as u8, c as u8]
        }
        _ => natural[state][side],
    };
    let factor = FACE_SHADE[side];
    let r = ((u32::from(rgb[0]) * factor + 50) / 100).min(255) as u32;
    let g = ((u32::from(rgb[1]) * factor + 50) / 100).min(255) as u32;
    let b = ((u32::from(rgb[2]) * factor + 50) / 100).min(255) as u32;
    ((alpha as u32) << 24) | (r << 16) | (g << 8) | b
}

#[allow(clippy::too_many_arguments)]
fn build_mesh_at_factor(
    placement: &Placement,
    scan_cells: Option<&[ScannedCell]>,
    player_world_y: Option<i32>,
    budget: usize,
    factor: u32,
    origin: (i32, i32, i32),
    dims: (usize, usize, usize),
    state_ids: &HashMap<usize, u32>,
    natural: &[[[u8; 3]; 6]],
) -> Option<Vec<WorldQuad>> {
    let (min_x, min_y, min_z) = origin;
    let (gw, gh, gd) = dims;
    if gw == 0 || gh == 0 || gd == 0 {
        return None;
    }
    let cells = gw.checked_mul(gh)?.checked_mul(gd)?;
    if cells as u64 > MAX_GRID_CELLS.saturating_mul(2) {
        return None;
    }
    let f = factor as i64;
    let mut grid = vec![0u32; cells];
    let has_scan = scan_cells.is_some();
    let compare_on = placement.comparison_mode != ComparisonMode::Off;
    let highlight_only = placement.comparison_mode == ComparisonMode::OnHighlight;
    let is_missing_style = placement.render_style == RenderStyle::Missing;
    let is_wrong_style = placement.render_style == RenderStyle::WrongBlock;
    let mut statuses = if has_scan {
        vec![0u8; cells]
    } else {
        Vec::new()
    };

    for block in placement.iter_blocks(player_world_y) {
        let wx = block.world.x;
        let wy = block.world.y;
        let wz = block.world.z;
        let mut code = 0u8;
        if let Some(cells_scanned) = scan_cells {
            let status = status_at(cells_scanned, wx, wy, wz);
            if compare_on {
                let allowed = if highlight_only {
                    matches!(
                        status,
                        Some(CellStatus::Missing)
                            | Some(CellStatus::WrongBlock)
                            | Some(CellStatus::WrongState)
                    )
                } else {
                    true
                };
                if !allowed {
                    continue;
                }
                if is_missing_style && status != Some(CellStatus::Missing) {
                    continue;
                }
                if is_wrong_style
                    && !matches!(
                        status,
                        Some(CellStatus::WrongBlock) | Some(CellStatus::WrongState)
                    )
                {
                    continue;
                }
            }
            code = status_code(status);
        }
        let dx = wx as i64 - i64::from(min_x);
        let dy = wy as i64 - i64::from(min_y);
        let dz = wz as i64 - i64::from(min_z);
        if dx < 0 || dy < 0 || dz < 0 {
            continue;
        }
        let cx = (dx / f) as usize;
        let cy = (dy / f) as usize;
        let cz = (dz / f) as usize;
        if cx >= gw || cy >= gh || cz >= gd {
            continue;
        }
        let idx = cx + cz * gw + cy * gw * gd;
        let entry_key = block.entry as *const PaletteEntry as usize;
        let Some(&state_id) = state_ids.get(&entry_key) else {
            continue;
        };
        if grid[idx] == 0 {
            grid[idx] = state_id.saturating_add(1);
            if !statuses.is_empty() {
                statuses[idx] = code;
            }
        } else if !statuses.is_empty() && status_rank(code) > status_rank(statuses[idx]) {
            statuses[idx] = code;
        }
    }

    let opacity = placement.opacity;
    let mut quads: Vec<WorldQuad> = Vec::new();
    let mut mask: Vec<u32> = Vec::new();
    let step = factor as f64;
    const INSET: f64 = 0.01;

    let cell_color = |grid_value: u32, idx: usize, side: usize| -> u32 {
        let state = (grid_value - 1) as usize;
        let code = if statuses.is_empty() { 0 } else { statuses[idx] };
        face_color(natural, state, code, side, opacity, compare_on)
    };

    // Direction indices match mod_api::Direction::ALL: Down, Up, North, South, West, East.
    for side in 0..6usize {
        let normal_axis = side / 2;
        let positive = side % 2 == 1;
        match normal_axis {
            0 => {
                // X faces: iterate x planes, mask rows = y, cols = z.
                for x in 0..gw {
                    mask.clear();
                    mask.resize(gh * gd, 0);
                    let nx = if positive {
                        x.checked_add(1)
                    } else {
                        x.checked_sub(1)
                    };
                    let nx = nx.filter(|&v| v < gw);
                    for y in 0..gh {
                        for z in 0..gd {
                            let idx = x + z * gw + y * gw * gd;
                            let gv = grid[idx];
                            if gv == 0 {
                                continue;
                            }
                            if let Some(nx) = nx {
                                let nidx = nx + z * gw + y * gw * gd;
                                if grid[nidx] != 0 {
                                    continue;
                                }
                            }
                            mask[y * gd + z] = cell_color(gv, idx, side);
                        }
                    }
                    let world_x = if positive {
                        f64::from(min_x) + ((x + 1) as f64) * step - INSET
                    } else {
                        f64::from(min_x) + (x as f64) * step + INSET
                    };
                    let ok = greedy_rects(&mut mask, gd, gh, |z0, y0, w, h, color| {
                        if quads.len() >= budget {
                            return false;
                        }
                        let z_a = f64::from(min_z) + (z0 as f64) * step;
                        let z_b = z_a + (w as f64) * step;
                        let y_a = f64::from(min_y) + (y0 as f64) * step;
                        let y_b = y_a + (h as f64) * step;
                        let corners = if positive {
                            [
                                [world_x, y_a, z_a],
                                [world_x, y_b, z_a],
                                [world_x, y_b, z_b],
                                [world_x, y_a, z_b],
                            ]
                        } else {
                            [
                                [world_x, y_a, z_b],
                                [world_x, y_b, z_b],
                                [world_x, y_b, z_a],
                                [world_x, y_a, z_a],
                            ]
                        };
                        quads.push(WorldQuad::new(corners, color, WorldDepth::Tested));
                        true
                    });
                    if !ok {
                        return None;
                    }
                }
            }
            1 => {
                // Y faces: iterate y planes, mask rows = z, cols = x.
                for y in 0..gh {
                    mask.clear();
                    mask.resize(gd * gw, 0);
                    let ny = if positive {
                        y.checked_add(1)
                    } else {
                        y.checked_sub(1)
                    };
                    let ny = ny.filter(|&v| v < gh);
                    for z in 0..gd {
                        for x in 0..gw {
                            let idx = x + z * gw + y * gw * gd;
                            let gv = grid[idx];
                            if gv == 0 {
                                continue;
                            }
                            if let Some(ny) = ny {
                                let nidx = x + z * gw + ny * gw * gd;
                                if grid[nidx] != 0 {
                                    continue;
                                }
                            }
                            mask[z * gw + x] = cell_color(gv, idx, side);
                        }
                    }
                    let world_y = if positive {
                        f64::from(min_y) + ((y + 1) as f64) * step - INSET
                    } else {
                        f64::from(min_y) + (y as f64) * step + INSET
                    };
                    let ok = greedy_rects(&mut mask, gw, gd, |x0, z0, w, h, color| {
                        if quads.len() >= budget {
                            return false;
                        }
                        let x_a = f64::from(min_x) + (x0 as f64) * step;
                        let x_b = x_a + (w as f64) * step;
                        let z_a = f64::from(min_z) + (z0 as f64) * step;
                        let z_b = z_a + (h as f64) * step;
                        let corners = if positive {
                            [
                                [x_a, world_y, z_b],
                                [x_a, world_y, z_a],
                                [x_b, world_y, z_a],
                                [x_b, world_y, z_b],
                            ]
                        } else {
                            [
                                [x_a, world_y, z_a],
                                [x_a, world_y, z_b],
                                [x_b, world_y, z_b],
                                [x_b, world_y, z_a],
                            ]
                        };
                        quads.push(WorldQuad::new(corners, color, WorldDepth::Tested));
                        true
                    });
                    if !ok {
                        return None;
                    }
                }
            }
            _ => {
                // Z faces: iterate z planes, mask rows = y, cols = x.
                for z in 0..gd {
                    mask.clear();
                    mask.resize(gh * gw, 0);
                    let nz = if positive {
                        z.checked_add(1)
                    } else {
                        z.checked_sub(1)
                    };
                    let nz = nz.filter(|&v| v < gd);
                    for y in 0..gh {
                        for x in 0..gw {
                            let idx = x + z * gw + y * gw * gd;
                            let gv = grid[idx];
                            if gv == 0 {
                                continue;
                            }
                            if let Some(nz) = nz {
                                let nidx = x + nz * gw + y * gw * gd;
                                if grid[nidx] != 0 {
                                    continue;
                                }
                            }
                            mask[y * gw + x] = cell_color(gv, idx, side);
                        }
                    }
                    let world_z = if positive {
                        f64::from(min_z) + ((z + 1) as f64) * step - INSET
                    } else {
                        f64::from(min_z) + (z as f64) * step + INSET
                    };
                    let ok = greedy_rects(&mut mask, gw, gh, |x0, y0, w, h, color| {
                        if quads.len() >= budget {
                            return false;
                        }
                        let x_a = f64::from(min_x) + (x0 as f64) * step;
                        let x_b = x_a + (w as f64) * step;
                        let y_a = f64::from(min_y) + (y0 as f64) * step;
                        let y_b = y_a + (h as f64) * step;
                        let corners = if positive {
                            [
                                [x_b, y_a, world_z],
                                [x_b, y_b, world_z],
                                [x_a, y_b, world_z],
                                [x_a, y_a, world_z],
                            ]
                        } else {
                            [
                                [x_a, y_a, world_z],
                                [x_a, y_b, world_z],
                                [x_b, y_b, world_z],
                                [x_b, y_a, world_z],
                            ]
                        };
                        quads.push(WorldQuad::new(corners, color, WorldDepth::Tested));
                        true
                    });
                    if !ok {
                        return None;
                    }
                }
            }
        }
    }
    Some(quads)
}

/// Greedy 2D rectangle mesh over `mask` (`h` rows of `w` values); matching
/// non-zero values merge into one rectangle. Returns false if `emit` stops early.
fn greedy_rects(
    mask: &mut [u32],
    w: usize,
    h: usize,
    mut emit: impl FnMut(usize, usize, usize, usize, u32) -> bool,
) -> bool {
    for row in 0..h {
        let mut col = 0usize;
        while col < w {
            let value = mask[row * w + col];
            if value == 0 {
                col += 1;
                continue;
            }
            let mut col_end = col + 1;
            while col_end < w && mask[row * w + col_end] == value {
                col_end += 1;
            }
            let mut row_end = row + 1;
            while row_end < h {
                let base = row_end * w;
                if mask[base + col..base + col_end]
                    .iter()
                    .all(|&v| v == value)
                {
                    row_end += 1;
                } else {
                    break;
                }
            }
            if !emit(col, row, col_end - col, row_end - row, value) {
                return false;
            }
            for clear_row in row..row_end {
                let base = clear_row * w;
                mask[base + col..base + col_end].fill(0);
            }
            col = col_end;
        }
    }
    true
}

fn resolve_state_colors(
    host: &dyn ClientHost,
    states: &[Arc<str>],
) -> HashMap<String, StateColors> {
    let mut out: HashMap<String, StateColors> = HashMap::new();
    let mut block_states: Vec<Option<BlockState>> = Vec::with_capacity(states.len());
    for state in states {
        block_states.push(host.block_state_id(state));
    }
    let resolved_states: Vec<BlockState> = block_states.iter().flatten().copied().collect();
    let sprites = if resolved_states.is_empty() {
        Vec::new()
    } else {
        host.block_sprites(&resolved_states)
    };
    let mut block_sprite_map: HashMap<BlockState, usize> = HashMap::new();
    for (i, state) in resolved_states.iter().enumerate() {
        block_sprite_map.insert(*state, i);
    }

    // Gather every sprite referenced by these block states, deduplicated by atlas layer.
    let mut sprite_keys: Vec<(u32, u32)> = Vec::new();
    let mut sprite_refs: Vec<SpriteRef> = Vec::new();
    let mut sprite_index: HashMap<(u32, u32), usize> = HashMap::new();
    for bs in sprites.iter().flatten() {
        for side in &bs.sides {
            for face in side {
                let key = (face.sprite.array, face.sprite.layer);
                if !sprite_index.contains_key(&key) {
                    sprite_index.insert(key, sprite_refs.len());
                    sprite_keys.push(key);
                    sprite_refs.push(face.sprite);
                }
            }
        }
        if let Some(particle) = bs.particle {
            let key = (particle.array, particle.layer);
            if !sprite_index.contains_key(&key) {
                sprite_index.insert(key, sprite_refs.len());
                sprite_keys.push(key);
                sprite_refs.push(particle);
            }
        }
    }
    let mut averages: HashMap<(u32, u32), Option<[u8; 3]>> = HashMap::new();
    for (chunk_start, chunk) in sprite_refs.chunks(64).enumerate() {
        let base = chunk_start * 64;
        if let Ok(pixels) = host.sprite_pixels(chunk) {
            for (i, pixel_data) in pixels.into_iter().enumerate() {
                let key = sprite_keys[base + i];
                averages.insert(key, pixel_data.as_deref().and_then(average_sprite_rgb));
            }
        }
    }

    let avg_for = |sprite: &SpriteRef| -> Option<[u8; 3]> {
        averages
            .get(&(sprite.array, sprite.layer))
            .copied()
            .flatten()
    };

    for (i, state) in states.iter().enumerate() {
        let block_state = block_states[i];
        let block_id = state.split('[').next().unwrap_or(state);
        let fallback = crate::approximate_block_rgb(block_id)
            .map(|c| [((c >> 16) & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, (c & 0xFF) as u8])
            .unwrap_or([0xB8, 0xBC, 0xC8]);
        let bs = block_state
            .and_then(|s| block_sprite_map.get(&s).copied())
            .and_then(|idx| sprites.get(idx))
            .and_then(|entry| entry.as_ref());
        let mut faces_rgb = [fallback; 6];
        let mut tint_indices = [-1i8; 6];
        if let Some(bs) = bs {
            let particle_rgb = bs.particle.and_then(|p| avg_for(&p)).unwrap_or(fallback);
            for side in 0..6 {
                let mut sum = [0u32; 3];
                let mut count = 0u32;
                let mut tint = -1i8;
                for face in &bs.sides[side] {
                    if let Some(rgb) = avg_for(&face.sprite) {
                        for ch in 0..3 {
                            sum[ch] += u32::from(rgb[ch]);
                        }
                        count += 1;
                        if face.tint_index >= 0 && face.tint_index <= 127 {
                            tint = face.tint_index as i8;
                        }
                    }
                }
                if count > 0 {
                    faces_rgb[side] = [
                        (sum[0] / count) as u8,
                        (sum[1] / count) as u8,
                        (sum[2] / count) as u8,
                    ];
                } else {
                    faces_rgb[side] = particle_rgb;
                }
                tint_indices[side] = tint;
            }
        }
        out.insert(
            state.to_string(),
            StateColors {
                faces_rgb,
                tint_indices,
                block_state,
            },
        );
    }
    out
}

/// Weighted average RGBA8 texture colour, transparent texels skipped.
fn average_sprite_rgb(rgba: &[u8]) -> Option<[u8; 3]> {
    if rgba.len() < 4 {
        return None;
    }
    let mut sum = [0u64; 3];
    let mut weight = 0u64;
    for px in rgba.chunks_exact(4) {
        let alpha = u64::from(px[3]);
        if alpha == 0 {
            continue;
        }
        for ch in 0..3 {
            sum[ch] += u64::from(px[ch]) * alpha;
        }
        weight += alpha;
    }
    if weight == 0 {
        return None;
    }
    Some([
        ((sum[0] + weight / 2) / weight) as u8,
        ((sum[1] + weight / 2) / weight) as u8,
        ((sum[2] + weight / 2) / weight) as u8,
    ])
}

/// Small helper used when building a placement's LOD key; exposed for tests.
pub fn layer_mode_key(mode: &LayerMode) -> u8 {
    match mode {
        LayerMode::Single { .. } => 0,
        LayerMode::Range { .. } => 1,
        LayerMode::AllAbove { .. } => 2,
        LayerMode::AllBelow { .. } => 3,
        LayerMode::PlayerLayer => 4,
        LayerMode::All => 5,
    }
}

fn build_textured_scene(
    host: &dyn ClientHost,
    placement: &Placement,
    scan_cells: Option<&[ScannedCell]>,
    player_world_y: Option<i32>,
    sprites_version: u64,
    quad_budget: usize,
    key: LodKey,
) -> Option<TexturedSceneData> {
    if quad_budget == 0 || placement.opacity == 0 {
        return None;
    }
    let bounds = placement.schematic.bounds()?;
    let tb = placement.transform().transform_bounds(bounds);
    let (min_x, min_y, min_z) = (
        placement.origin.x.saturating_add(tb.0),
        placement.origin.y.saturating_add(tb.1),
        placement.origin.z.saturating_add(tb.2),
    );
    let (max_x, max_y, max_z) = (
        placement.origin.x.saturating_add(tb.3),
        placement.origin.y.saturating_add(tb.4),
        placement.origin.z.saturating_add(tb.5),
    );
    let wx = (max_x as i64 - min_x as i64 + 1).max(1) as u64;
    let wy = (max_y as i64 - min_y as i64 + 1).max(1) as u64;
    let wz = (max_z as i64 - min_z as i64 + 1).max(1) as u64;

    let mut state_ids: HashMap<usize, u32> = HashMap::new();
    let mut state_strings: Vec<Arc<str>> = Vec::new();
    let mut block_count = 0usize;
    for block in placement.iter_blocks(player_world_y) {
        block_count += 1;
        let entry_key = block.entry as *const PaletteEntry as usize;
        if !state_ids.contains_key(&entry_key) {
            if state_strings.len() >= RAY_MAX_STATES || state_strings.len() >= 0xFFFE {
                return None;
            }
            let id = state_strings.len() as u32;
            state_ids.insert(entry_key, id);
            state_strings.push(Arc::from(block.entry.state_string()));
        }
    }
    if block_count == 0 {
        return None;
    }
    let compare_on = placement.comparison_mode != ComparisonMode::Off;
    let sample_pos = [
        min_x.saturating_add((max_x - min_x) / 2),
        min_y.saturating_add((max_y - min_y) / 2),
        min_z.saturating_add((max_z - min_z) / 2),
    ];
    let (faces, atlas) =
        resolve_ray_textures(host, &state_strings, sample_pos, sprites_version)?;

    let mut factor = 1u32;
    let mut primary: Option<TexturedMeshData> = None;
    let mut fallback: Option<TexturedMeshData> = None;
    for _ in 0..MAX_FACTOR_ATTEMPTS {
        let gw = ((wx + u64::from(factor) - 1) / u64::from(factor)).max(1) as usize;
        let gh = ((wy + u64::from(factor) - 1) / u64::from(factor)).max(1) as usize;
        let gd = ((wz + u64::from(factor) - 1) / u64::from(factor)).max(1) as usize;
        let Some(cells) = gw.checked_mul(gh).and_then(|v| v.checked_mul(gd)) else {
            return None;
        };
        if cells as u64 > MAX_GRID_CELLS.saturating_mul(2) {
            factor = next_factor(factor);
            continue;
        }
        let cap = if factor == 1 {
            quad_budget
        } else {
            quad_budget.saturating_mul(2).max(4096)
        };
        let Some(quads) = build_textured_mesh_at_factor(
            placement,
            scan_cells,
            player_world_y,
            cap,
            factor,
            (min_x, min_y, min_z),
            (gw, gh, gd),
            &state_ids,
        ) else {
            factor = next_factor(factor);
            continue;
        };
        if quads.len() <= quad_budget {
            primary = Some(TexturedMeshData { quads, factor });
            break;
        }
        // This factor fits with back-face culling; find a coarser fallback that fits
        // completely when culling alone would exceed the quad budget.
        let mut fb_factor = if factor < 4 { factor + 1 } else { next_factor(factor) };
        let mut fb_mesh = None;
        for _ in 0..MAX_FACTOR_ATTEMPTS {
            let fgw = ((wx + u64::from(fb_factor) - 1) / u64::from(fb_factor)).max(1) as usize;
            let fgh = ((wy + u64::from(fb_factor) - 1) / u64::from(fb_factor)).max(1) as usize;
            let fgd = ((wz + u64::from(fb_factor) - 1) / u64::from(fb_factor)).max(1) as usize;
            let Some(fcells) = fgw.checked_mul(fgh).and_then(|v| v.checked_mul(fgd)) else {
                break;
            };
            if fcells as u64 > MAX_GRID_CELLS.saturating_mul(2) {
                fb_factor = next_factor(fb_factor);
                continue;
            }
            if let Some(fq) = build_textured_mesh_at_factor(
                placement,
                scan_cells,
                player_world_y,
                quad_budget,
                fb_factor,
                (min_x, min_y, min_z),
                (fgw, fgh, fgd),
                &state_ids,
            ) {
                fb_mesh = Some(TexturedMeshData {
                    quads: fq,
                    factor: fb_factor,
                });
                break;
            }
            fb_factor = next_factor(fb_factor);
        }
        if fb_mesh.is_some() {
            primary = Some(TexturedMeshData { quads, factor });
            fallback = fb_mesh;
            break;
        }
        factor = fb_factor;
    }
    let primary = primary?;
    Some(TexturedSceneData {
        key,
        placement_id: placement.id,
        grid_min: [min_x, min_y, min_z],
        opacity: placement.opacity,
        compare_on,
        faces,
        atlas,
        primary,
        fallback,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_textured_mesh_at_factor(
    placement: &Placement,
    scan_cells: Option<&[ScannedCell]>,
    player_world_y: Option<i32>,
    cap: usize,
    factor: u32,
    origin: (i32, i32, i32),
    dims: (usize, usize, usize),
    state_ids: &HashMap<usize, u32>,
) -> Option<Vec<TexturedQuad>> {
    let (min_x, min_y, min_z) = origin;
    let (gw, gh, gd) = dims;
    let cells = gw.checked_mul(gh)?.checked_mul(gd)?;
    let f = i64::from(factor);
    let mut grid = vec![0u32; cells];
    let compare_on = placement.comparison_mode != ComparisonMode::Off;
    let highlight_only = placement.comparison_mode == ComparisonMode::OnHighlight;
    let is_missing_style = placement.render_style == RenderStyle::Missing;
    let is_wrong_style = placement.render_style == RenderStyle::WrongBlock;

    for block in placement.iter_blocks(player_world_y) {
        let wx_b = block.world.x;
        let wy_b = block.world.y;
        let wz_b = block.world.z;
        let mut code = 0u8;
        if let Some(scanned) = scan_cells {
            let status = status_at(scanned, wx_b, wy_b, wz_b);
            if compare_on {
                let allowed = if highlight_only {
                    matches!(
                        status,
                        Some(CellStatus::Missing)
                            | Some(CellStatus::WrongBlock)
                            | Some(CellStatus::WrongState)
                    )
                } else {
                    true
                };
                if !allowed {
                    continue;
                }
                if is_missing_style && status != Some(CellStatus::Missing) {
                    continue;
                }
                if is_wrong_style
                    && !matches!(
                        status,
                        Some(CellStatus::WrongBlock) | Some(CellStatus::WrongState)
                    )
                {
                    continue;
                }
            }
            code = status_code(status);
        }
        let dx = wx_b as i64 - i64::from(min_x);
        let dy = wy_b as i64 - i64::from(min_y);
        let dz = wz_b as i64 - i64::from(min_z);
        if dx < 0 || dy < 0 || dz < 0 {
            continue;
        }
        let cx = (dx / f) as usize;
        let cy = (dy / f) as usize;
        let cz = (dz / f) as usize;
        if cx >= gw || cy >= gh || cz >= gd {
            continue;
        }
        let idx = cx + cz * gw + cy * gw * gd;
        let entry_key = block.entry as *const PaletteEntry as usize;
        let Some(&state_id) = state_ids.get(&entry_key) else {
            continue;
        };
        let state_bits = state_id.saturating_add(1) & 0xFFFF;
        if grid[idx] == 0 {
            grid[idx] = state_bits | (u32::from(code) << 16);
        } else if status_rank(code) > status_rank(((grid[idx] >> 16) & 0xFF) as u8) {
            grid[idx] = (grid[idx] & 0xFFFF) | (u32::from(code) << 16);
        }
    }

    let mut quads: Vec<TexturedQuad> = Vec::new();
    let mut mask: Vec<u32> = Vec::new();
    let step = factor as f64;
    const INSET: f64 = 0.0005;

    let cell_key = |gv: u32| -> u32 { (gv & 0xFFFF) << 8 | ((gv >> 16) & 0xFF) };
    let decode = |key: u32| -> (u16, u8) {
        let state = ((key >> 8).saturating_sub(1)) as u16;
        (state, (key & 0xFF) as u8)
    };

    for side in 0..6usize {
        let normal_axis = side / 2;
        let positive = side % 2 == 1;
        let face = side as u8;
        match normal_axis {
            0 => {
                for x in 0..gw {
                    mask.clear();
                    mask.resize(gh * gd, 0);
                    let nx = if positive { x.checked_add(1) } else { x.checked_sub(1) };
                    let nx = nx.filter(|&v| v < gw);
                    for y in 0..gh {
                        for z in 0..gd {
                            let idx = x + z * gw + y * gw * gd;
                            let gv = grid[idx];
                            if gv == 0 {
                                continue;
                            }
                            if let Some(nx) = nx {
                                if grid[nx + z * gw + y * gw * gd] != 0 {
                                    continue;
                                }
                            }
                            mask[y * gd + z] = cell_key(gv);
                        }
                    }
                    let world_x = if positive {
                        f64::from(min_x) + ((x + 1) as f64) * step - INSET
                    } else {
                        f64::from(min_x) + (x as f64) * step + INSET
                    };
                    let ok = greedy_rects(&mut mask, gd, gh, |z0, y0, w, h, key| {
                        if quads.len() >= cap {
                            return false;
                        }
                        let z_a = f64::from(min_z) + (z0 as f64) * step;
                        let z_b = z_a + (w as f64) * step;
                        let y_a = f64::from(min_y) + (y0 as f64) * step;
                        let y_b = y_a + (h as f64) * step;
                        let corners = if positive {
                            [
                                [world_x, y_a, z_a],
                                [world_x, y_b, z_a],
                                [world_x, y_b, z_b],
                                [world_x, y_a, z_b],
                            ]
                        } else {
                            [
                                [world_x, y_a, z_b],
                                [world_x, y_b, z_b],
                                [world_x, y_b, z_a],
                                [world_x, y_a, z_a],
                            ]
                        };
                        let (state, status) = decode(key);
                        quads.push(TexturedQuad {
                            corners,
                            state,
                            status,
                            face,
                        });
                        true
                    });
                    if !ok {
                        return None;
                    }
                }
            }
            1 => {
                for y in 0..gh {
                    mask.clear();
                    mask.resize(gd * gw, 0);
                    let ny = if positive { y.checked_add(1) } else { y.checked_sub(1) };
                    let ny = ny.filter(|&v| v < gh);
                    for z in 0..gd {
                        for x in 0..gw {
                            let idx = x + z * gw + y * gw * gd;
                            let gv = grid[idx];
                            if gv == 0 {
                                continue;
                            }
                            if let Some(ny) = ny {
                                if grid[x + z * gw + ny * gw * gd] != 0 {
                                    continue;
                                }
                            }
                            mask[z * gw + x] = cell_key(gv);
                        }
                    }
                    let world_y = if positive {
                        f64::from(min_y) + ((y + 1) as f64) * step - INSET
                    } else {
                        f64::from(min_y) + (y as f64) * step + INSET
                    };
                    let ok = greedy_rects(&mut mask, gw, gd, |x0, z0, w, h, key| {
                        if quads.len() >= cap {
                            return false;
                        }
                        let x_a = f64::from(min_x) + (x0 as f64) * step;
                        let x_b = x_a + (w as f64) * step;
                        let z_a = f64::from(min_z) + (z0 as f64) * step;
                        let z_b = z_a + (h as f64) * step;
                        let corners = if positive {
                            [
                                [x_a, world_y, z_b],
                                [x_a, world_y, z_a],
                                [x_b, world_y, z_a],
                                [x_b, world_y, z_b],
                            ]
                        } else {
                            [
                                [x_a, world_y, z_a],
                                [x_a, world_y, z_b],
                                [x_b, world_y, z_b],
                                [x_b, world_y, z_a],
                            ]
                        };
                        let (state, status) = decode(key);
                        quads.push(TexturedQuad {
                            corners,
                            state,
                            status,
                            face,
                        });
                        true
                    });
                    if !ok {
                        return None;
                    }
                }
            }
            _ => {
                for z in 0..gd {
                    mask.clear();
                    mask.resize(gh * gw, 0);
                    let nz = if positive { z.checked_add(1) } else { z.checked_sub(1) };
                    let nz = nz.filter(|&v| v < gd);
                    for y in 0..gh {
                        for x in 0..gw {
                            let idx = x + z * gw + y * gw * gd;
                            let gv = grid[idx];
                            if gv == 0 {
                                continue;
                            }
                            if let Some(nz) = nz {
                                if grid[x + nz * gw + y * gw * gd] != 0 {
                                    continue;
                                }
                            }
                            mask[y * gw + x] = cell_key(gv);
                        }
                    }
                    let world_z = if positive {
                        f64::from(min_z) + ((z + 1) as f64) * step - INSET
                    } else {
                        f64::from(min_z) + (z as f64) * step + INSET
                    };
                    let ok = greedy_rects(&mut mask, gw, gh, |x0, y0, w, h, key| {
                        if quads.len() >= cap {
                            return false;
                        }
                        let x_a = f64::from(min_x) + (x0 as f64) * step;
                        let x_b = x_a + (w as f64) * step;
                        let y_a = f64::from(min_y) + (y0 as f64) * step;
                        let y_b = y_a + (h as f64) * step;
                        let corners = if positive {
                            [
                                [x_b, y_a, world_z],
                                [x_b, y_b, world_z],
                                [x_a, y_b, world_z],
                                [x_a, y_a, world_z],
                            ]
                        } else {
                            [
                                [x_a, y_a, world_z],
                                [x_a, y_b, world_z],
                                [x_b, y_b, world_z],
                                [x_b, y_a, world_z],
                            ]
                        };
                        let (state, status) = decode(key);
                        quads.push(TexturedQuad {
                            corners,
                            state,
                            status,
                            face,
                        });
                        true
                    });
                    if !ok {
                        return None;
                    }
                }
            }
        }
    }
    Some(quads)
}

/// Build the textured voxel scene for the raymarch pipeline.
fn build_ray_scene(
    host: &dyn ClientHost,
    placement: &Placement,
    scan_cells: Option<&[ScannedCell]>,
    player_world_y: Option<i32>,
    sprites_version: u64,
    key: LodKey,
) -> Option<RaySceneData> {
    let bounds = placement.schematic.bounds()?;
    let tb = placement.transform().transform_bounds(bounds);
    let (min_x, min_y, min_z) = (
        placement.origin.x.saturating_add(tb.0),
        placement.origin.y.saturating_add(tb.1),
        placement.origin.z.saturating_add(tb.2),
    );
    let (max_x, max_y, max_z) = (
        placement.origin.x.saturating_add(tb.3),
        placement.origin.y.saturating_add(tb.4),
        placement.origin.z.saturating_add(tb.5),
    );
    let wx = (max_x as i64 - min_x as i64 + 1).max(1) as u64;
    let wy = (max_y as i64 - min_y as i64 + 1).max(1) as u64;
    let wz = (max_z as i64 - min_z as i64 + 1).max(1) as u64;

    // Collect active palette states in placement order.
    let mut state_ids: HashMap<usize, u32> = HashMap::new();
    let mut state_strings: Vec<Arc<str>> = Vec::new();
    let mut block_count = 0usize;
    for block in placement.iter_blocks(player_world_y) {
        block_count += 1;
        let entry_key = block.entry as *const PaletteEntry as usize;
        if !state_ids.contains_key(&entry_key) {
            if state_strings.len() >= RAY_MAX_STATES || state_strings.len() >= 0xFFFE {
                return None;
            }
            let id = state_strings.len() as u32;
            state_ids.insert(entry_key, id);
            state_strings.push(Arc::from(block.entry.state_string()));
        }
    }
    if block_count == 0 {
        return None;
    }

    // Choose the finest voxel factor whose grid fits the GPU buffer.
    let mut factor = 1u32;
    let (gw, gh, gd) = loop {
        let gw = ((wx + u64::from(factor) - 1) / u64::from(factor)).max(1) as usize;
        let gh = ((wy + u64::from(factor) - 1) / u64::from(factor)).max(1) as usize;
        let gd = ((wz + u64::from(factor) - 1) / u64::from(factor)).max(1) as usize;
        let cells = gw.checked_mul(gh)?.checked_mul(gd)?;
        if cells <= RAY_MAX_CELLS {
            break (gw, gh, gd);
        }
        factor = factor.checked_add(1).filter(|&f| f <= 4096)?;
    };
    let cell_count = gw.checked_mul(gh)?.checked_mul(gd)?;
    if cell_count == 0 {
        return None;
    }

    let sample_pos = [
        min_x.saturating_add((max_x - min_x) / 2),
        min_y.saturating_add((max_y - min_y) / 2),
        min_z.saturating_add((max_z - min_z) / 2),
    ];
    let (faces, atlas) =
        resolve_ray_textures(host, &state_strings, sample_pos, sprites_version)?;

    // Fill the voxel grid (state index + 1 in the low 16 bits, status code above).
    let mut cells = vec![0u32; cell_count];
    let has_scan = scan_cells.is_some();
    let compare_on = placement.comparison_mode != ComparisonMode::Off;
    let highlight_only = placement.comparison_mode == ComparisonMode::OnHighlight;
    let is_missing_style = placement.render_style == RenderStyle::Missing;
    let is_wrong_style = placement.render_style == RenderStyle::WrongBlock;
    let f = i64::from(factor);
    let mut active = 0usize;
    for block in placement.iter_blocks(player_world_y) {
        let wx_b = block.world.x;
        let wy_b = block.world.y;
        let wz_b = block.world.z;
        let mut code = 0u8;
        if let Some(scanned) = scan_cells {
            let status = status_at(scanned, wx_b, wy_b, wz_b);
            if compare_on {
                let allowed = if highlight_only {
                    matches!(
                        status,
                        Some(CellStatus::Missing)
                            | Some(CellStatus::WrongBlock)
                            | Some(CellStatus::WrongState)
                    )
                } else {
                    true
                };
                if !allowed {
                    continue;
                }
                if is_missing_style && status != Some(CellStatus::Missing) {
                    continue;
                }
                if is_wrong_style
                    && !matches!(
                        status,
                        Some(CellStatus::WrongBlock) | Some(CellStatus::WrongState)
                    )
                {
                    continue;
                }
            }
            code = status_code(status);
        }
        let dx = wx_b as i64 - i64::from(min_x);
        let dy = wy_b as i64 - i64::from(min_y);
        let dz = wz_b as i64 - i64::from(min_z);
        if dx < 0 || dy < 0 || dz < 0 {
            continue;
        }
        let cx = (dx / f) as usize;
        let cy = (dy / f) as usize;
        let cz = (dz / f) as usize;
        if cx >= gw || cy >= gh || cz >= gd {
            continue;
        }
        let idx = cx + cz * gw + cy * gw * gd;
        let entry_key = block.entry as *const PaletteEntry as usize;
        let Some(&state_id) = state_ids.get(&entry_key) else {
            continue;
        };
        let state_bits = state_id.saturating_add(1) & 0xFFFF;
        if cells[idx] == 0 {
            cells[idx] = state_bits | (u32::from(code) << 16);
            active += 1;
        } else if status_rank(code) > status_rank(((cells[idx] >> 16) & 0xFF) as u8) {
            cells[idx] = (cells[idx] & 0xFFFF) | (u32::from(code) << 16);
        }
    }
    if active == 0 {
        return None;
    }

    let mut voxels = Vec::with_capacity(cell_count * 4);
    for cell in cells {
        voxels.extend_from_slice(&cell.to_le_bytes());
    }
    if voxels.len() > RAY_VOXEL_BUFFER_BYTES as usize {
        return None;
    }
    let _ = has_scan;
    Some(RaySceneData {
        key,
        placement_id: placement.id,
        grid_min: [min_x, min_y, min_z],
        dims: [gw as u32, gh as u32, gd as u32],
        cell_size: factor as f32,
        opacity: placement.opacity,
        compare_on,
        voxels,
        faces,
        atlas,
    })
}

/// Resolve real block face sprites from the player's resources into a 16x16 tile
/// atlas plus per-state face records for the raymarch shader.
fn resolve_ray_textures(
    host: &dyn ClientHost,
    states: &[Arc<str>],
    sample_pos: [i32; 3],
    _sprites_version: u64,
) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut block_states: Vec<Option<BlockState>> = Vec::with_capacity(states.len());
    for state in states {
        block_states.push(host.block_state_id(state));
    }
    let resolved_states: Vec<BlockState> = block_states.iter().flatten().copied().collect();
    let sprites = if resolved_states.is_empty() {
        Vec::new()
    } else {
        host.block_sprites(&resolved_states)
    };
    let mut block_sprite_map: HashMap<BlockState, usize> = HashMap::new();
    for (i, state) in resolved_states.iter().enumerate() {
        block_sprite_map.insert(*state, i);
    }

    // Pick one face sprite per side for each state.
    #[derive(Clone, Copy)]
    struct ChosenFace {
        sprite: SpriteRef,
        tint_index: i8,
    }
    let mut chosen: Vec<[Option<ChosenFace>; 6]> = Vec::with_capacity(states.len());
    let mut sprite_index: HashMap<(u32, u32), usize> = HashMap::new();
    let mut sprite_refs: Vec<SpriteRef> = Vec::new();
    let mut register = |sprite: SpriteRef| {
        let key = (sprite.array, sprite.layer);
        if !sprite_index.contains_key(&key) {
            sprite_index.insert(key, sprite_refs.len());
            sprite_refs.push(sprite);
        }
    };
    for (i, block_state) in block_states.iter().enumerate() {
        let bs = block_state
            .and_then(|s| block_sprite_map.get(&s).copied())
            .and_then(|idx| sprites.get(idx))
            .and_then(|entry| entry.as_ref());
        let mut faces = [None; 6];
        if let Some(bs) = bs {
            let particle = bs.particle;
            if let Some(p) = particle {
                register(p);
            }
            for side in 0..6 {
                let face = bs.sides[side]
                    .first()
                    .map(|f| (f.sprite, f.tint_index))
                    .or_else(|| particle.map(|p| (p, -1)));
                if let Some((sprite, tint_index)) = face {
                    register(sprite);
                    faces[side] = Some(ChosenFace {
                        sprite,
                        tint_index: if (0..=127).contains(&tint_index) {
                            tint_index as i8
                        } else {
                            -1
                        },
                    });
                }
            }
        }
        let _ = i;
        chosen.push(faces);
    }

    // Fetch pixels and build the 16x16-tile atlas.
    let mut atlas: Vec<u8> = Vec::new();
    let mut sprite_cell: HashMap<(u32, u32), u32> = HashMap::new();
    let mut next_cell = 0u32;
    for (chunk_start, chunk) in sprite_refs.chunks(32).enumerate() {
        let base = chunk_start * 32;
        let pixels = match host.sprite_pixels(chunk) {
            Ok(p) => p,
            Err(_) => continue,
        };
        for (i, data) in pixels.into_iter().enumerate() {
            if next_cell as usize >= RAY_MAX_ATLAS_CELLS {
                return None;
            }
            let key = (chunk[i].array, chunk[i].layer);
            let cell = next_cell;
            next_cell += 1;
            sprite_cell.insert(key, cell);
            let tile = data
                .as_deref()
                .and_then(resample_sprite_16)
                .unwrap_or_else(|| vec![0u8; RAY_ATLAS_CELL_BYTES]);
            atlas.extend_from_slice(&tile);
            let _ = base;
        }
    }
    // Solid-colour fallback tiles, shared per approximate colour.
    let mut solid_cells: HashMap<[u8; 3], u32> = HashMap::new();
    let mut solid_cell_for = |rgb: [u8; 3], atlas: &mut Vec<u8>| -> Option<u32> {
        if let Some(&cell) = solid_cells.get(&rgb) {
            return Some(cell);
        }
        if next_cell as usize >= RAY_MAX_ATLAS_CELLS {
            return None;
        }
        let cell = next_cell;
        next_cell += 1;
        for _ in 0..RAY_ATLAS_TILE * RAY_ATLAS_TILE {
            atlas.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        solid_cells.insert(rgb, cell);
        Some(cell)
    };

    let mut faces_out: Vec<u8> = Vec::with_capacity(states.len() * 6 * 16);
    for (state_idx, state) in states.iter().enumerate() {
        let block_id = state.split('[').next().unwrap_or(state);
        let fallback = crate::approximate_block_rgb(block_id)
            .map(|c| {
                [
                    ((c >> 16) & 0xFF) as u8,
                    ((c >> 8) & 0xFF) as u8,
                    (c & 0xFF) as u8,
                ]
            })
            .unwrap_or([0xB8, 0xBC, 0xC8]);
        let fallback_cell = solid_cell_for(fallback, &mut atlas)?;
        let block_state = block_states[state_idx];
        for side in 0..6 {
            let (cell, tint) = match chosen[state_idx][side] {
                Some(face) => {
                    let cell = sprite_cell
                        .get(&(face.sprite.array, face.sprite.layer))
                        .copied()
                        .unwrap_or(fallback_cell);
                    let tint = if face.tint_index >= 0 {
                        match block_state.and_then(|s| {
                            host.block_tint_color(s, i32::from(face.tint_index), sample_pos)
                        }) {
                            Some(c) => [
                                ((c >> 16) & 0xFF) as f32 / 255.0,
                                ((c >> 8) & 0xFF) as f32 / 255.0,
                                (c & 0xFF) as f32 / 255.0,
                            ],
                            None => {
                                let c = crate::render::tint_index_color(
                                    block_id,
                                    i32::from(face.tint_index),
                                );
                                [
                                    ((c >> 16) & 0xFF) as f32 / 255.0,
                                    ((c >> 8) & 0xFF) as f32 / 255.0,
                                    (c & 0xFF) as f32 / 255.0,
                                ]
                            }
                        }
                    } else {
                        [1.0, 1.0, 1.0]
                    };
                    (cell, tint)
                }
                None => (fallback_cell, [1.0, 1.0, 1.0]),
            };
            let mut record = [0u8; 16];
            record[0..4].copy_from_slice(&(cell as f32).to_le_bytes());
            record[4..8].copy_from_slice(&tint[0].to_le_bytes());
            record[8..12].copy_from_slice(&tint[1].to_le_bytes());
            record[12..16].copy_from_slice(&tint[2].to_le_bytes());
            faces_out.extend_from_slice(&record);
        }
    }
    if faces_out.len() > RAY_FACE_BUFFER_BYTES as usize
        || atlas.len() > RAY_ATLAS_BUFFER_BYTES as usize
    {
        return None;
    }
    Some((faces_out, atlas))
}

/// Nearest-neighbour resample of a square RGBA8 sprite into a 16x16 tile.
fn resample_sprite_16(rgba: &[u8]) -> Option<Vec<u8>> {
    if rgba.len() < 4 || rgba.len() % 4 != 0 {
        return None;
    }
    let pixels = rgba.len() / 4;
    let edge = (pixels as f64).sqrt().round() as usize;
    if edge == 0 || edge * edge != pixels {
        return None;
    }
    let mut out = Vec::with_capacity(RAY_ATLAS_CELL_BYTES);
    for y in 0..RAY_ATLAS_TILE {
        let sy = y * edge / RAY_ATLAS_TILE;
        for x in 0..RAY_ATLAS_TILE {
            let sx = x * edge / RAY_ATLAS_TILE;
            let at = (sy * edge + sx) * 4;
            out.extend_from_slice(&rgba[at..at + 4]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprite_resample_pads_to_tile() {
        let rgba = vec![255u8; 4 * 4 * 4];
        let tile = resample_sprite_16(&rgba).unwrap();
        assert_eq!(tile.len(), RAY_ATLAS_CELL_BYTES);
        assert!(tile.iter().all(|&b| b == 255));
    }

    #[test]
    fn greedy_merges_equal_rectangles() {
        // 4x3 mask with a 2x2 block of 7 and a 2x1 block of 9.
        let mut mask = vec![0u32; 12];
        mask[0] = 7;
        mask[1] = 7;
        mask[4] = 7;
        mask[5] = 7;
        mask[2] = 9;
        mask[6] = 9;
        let mut rects = Vec::new();
        assert!(greedy_rects(&mut mask, 4, 3, |x, y, w, h, v| {
            rects.push((x, y, w, h, v));
            true
        }));
        assert!(rects.contains(&(0, 0, 2, 2, 7)));
        assert!(rects.contains(&(2, 0, 1, 2, 9)));
        assert!(mask.iter().all(|&v| v == 0));
    }

    #[test]
    fn greedy_stops_when_emit_refuses() {
        let mut mask = vec![1u32; 4];
        let mut calls = 0;
        assert!(!greedy_rects(&mut mask, 2, 2, |_, _, _, _, _| {
            calls += 1;
            false
        }));
        assert_eq!(calls, 1);
    }

    #[test]
    fn sprite_average_ignores_transparent_pixels() {
        // Two opaque red pixels, one transparent green pixel.
        let rgba = [255, 0, 0, 255, 255, 0, 0, 255, 0, 255, 0, 0];
        assert_eq!(average_sprite_rgb(&rgba), Some([255, 0, 0]));
        assert_eq!(average_sprite_rgb(&[0, 0, 0, 0]), None);
    }

    #[test]
    fn layer_mode_keys_are_stable() {
        assert_eq!(layer_mode_key(&LayerMode::All), 5);
        assert_ne!(
            layer_mode_key(&LayerMode::Single { layer: 1 }),
            layer_mode_key(&LayerMode::Range {
                min_layer: 1,
                max_layer: 2
            })
        );
    }

    #[test]
    fn face_color_applies_status_and_alpha() {
        let natural = [[[100u8, 200, 50]; 6]];
        // Compare off: missing block keeps its natural colour and opacity.
        let c = face_color(&natural, 0, 2, 1, 170, false);
        assert_eq!((c >> 24) as u8, 170);
        // Compare on: missing block is highlighted with the missing colour.
        let c = face_color(&natural, 0, 2, 1, 170, true);
        assert_eq!((c >> 24) as u8, 170);
        assert_ne!(c, face_color(&natural, 0, 0, 1, 170, true));
        // Matched block is green and raised in alpha.
        let c = face_color(&natural, 0, 1, 1, 170, false);
        assert_eq!((c >> 24) as u8, 235);
    }
}
