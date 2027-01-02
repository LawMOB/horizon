//! Huge-schematic geometry added to chunk section meshes (`add_section_geometry`).
//!
//! A huge placement (thousands of blocks, often a one-block-thick shell such as
//! the 2b2t Jesus statue) cannot be drawn through the model-instance path (16k
//! copies, CPU-baked when translucent) nor through the custom-quad path (4,096
//! quads per view, while the full mesh has ~46k faces). The engine's section
//! geometry hook puts arbitrary textured quads into each chunk section's own
//! mesh, on the meshing workers, exactly like Litematica's schematic chunk
//! renderer. Every block face uses the player's own stitched block sprites and
//! baked model face geometry (`block_sprites`), so the build looks like a real
//! block build: real textures, biome tints, face shading, slabs and torches
//! where the model has them.
//!
//! The scene is built on the client thread from extracted placement state and
//! published as an immutable snapshot (`Arc<SectionScene>`); the meshing
//! workers only read it. When the snapshot changes the client asks the engine
//! to rebuild loaded sections by toggling a 1-LSB biome grass tint through
//! `biome_colors` + `refresh_biome_colors` (an invisible change that makes the
//! engine remesh the terrain with the new snapshot).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use mod_api::{ClientHost, SectionGeometry, SectionGeometryContext, SectionQuad};

use crate::compare::block_state::CellStatus;
use crate::compare::scan::{status_at, ScannedCell};
use crate::placement::placement::{ComparisonMode, Placement, RenderStyle};

/// Direction order used by the block sprite API and section quads:
/// Down, Up, North, South, West, East.
const SIDE_OFFSETS: [(i32, i32, i32); 6] = [
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (-1, 0, 0),
    (1, 0, 0),
];

/// Per-face brightness (percent), in the same direction order. Matches the
/// vanilla block shading factors so faces read as a real build.
const SIDE_SHADE: [u32; 6] = [50, 100, 80, 80, 60, 60];

/// Light used for ghost quads: full bright so the schematic is readable at
/// night and in caves, like Litematica's schematic overlay.
const GHOST_LIGHT: [u8; 2] = [15, 15];

/// Outline strip width (in blocks) on each exposed schematic face.
const OUTLINE_WIDTH_BLOCKS: f32 = 0.03;
/// Outward offset of outline strips so they do not z-fight the textured face.
const OUTLINE_OFFSET: f32 = 0.008;
/// Neutral outline colour when comparison highlighting is off.
const OUTLINE_NEUTRAL_RGB: [u8; 3] = [0x9F, 0xCB, 0xFF];
const OUTLINE_UV: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

/// Default whole-face UV mapping (u along the side's first axis, v along its
/// second) for flat fallback quads.
const DEFAULT_UV: [f32; 6] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0];

/// One textured quad ready for `SectionGeometryContext::add`.
#[derive(Clone, Debug)]
pub struct PreparedQuad {
    pub sprite: Arc<str>,
    pub positions: [[f32; 3]; 4],
    pub uvs: [[f32; 2]; 4],
    pub color: u32,
    pub light: [u8; 2],
    pub translucent: bool,
}

/// Immutable per-section geometry snapshot shared with the meshing workers.
#[derive(Default)]
pub struct SectionScene {
    sections: HashMap<[i32; 3], Vec<PreparedQuad>>,
    quads: usize,
}

impl SectionScene {
    pub fn is_empty(&self) -> bool {
        self.quads == 0
    }

    pub fn quad_count(&self) -> usize {
        self.quads
    }

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    fn push(&mut self, origin: [i32; 3], quad: PreparedQuad) {
        self.quads += 1;
        self.sections.entry(origin).or_default().push(quad);
    }
}

static SCENE: OnceLock<RwLock<Arc<SectionScene>>> = OnceLock::new();
static BIOME_PARITY: AtomicU32 = AtomicU32::new(0);

fn scene_cell() -> &'static RwLock<Arc<SectionScene>> {
    SCENE.get_or_init(|| RwLock::new(Arc::new(SectionScene::default())))
}

pub fn current_scene() -> Arc<SectionScene> {
    scene_cell()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn publish_scene(scene: Arc<SectionScene>) {
    *scene_cell().write().unwrap_or_else(|e| e.into_inner()) = scene;
}

pub fn clear_scene() {
    publish_scene(Arc::new(SectionScene::default()));
}

/// Toggle the invisible biome-colour change that makes `refresh_biome_colors`
/// rebuild every loaded section mesh.
pub fn toggle_biome_parity() {
    BIOME_PARITY.fetch_xor(1, Ordering::Relaxed);
}

pub fn biome_parity() -> u32 {
    BIOME_PARITY.load(Ordering::Relaxed)
}

/// The renderer registered through `add_section_geometry`.
pub struct HugeSectionGeometry;

impl SectionGeometry for HugeSectionGeometry {
    fn add(&self, origin: [i32; 3], context: &mut dyn SectionGeometryContext) {
        let scene = current_scene();
        let Some(quads) = scene.sections.get(&origin) else {
            return;
        };
        if quads.is_empty() || quads.len() as u32 > context.remaining() {
            // Never let one section exceed its budget: a refused batch would
            // drop the section's schematic quads entirely.
            return;
        }
        for q in quads {
            let added = context.add(
                &q.sprite,
                SectionQuad {
                    positions: q.positions,
                    uvs: q.uvs,
                    color: q.color,
                    light: q.light,
                    translucent: q.translucent,
                },
            );
            if !added {
                break;
            }
        }
    }
}

#[inline]
fn floor_section(v: i32) -> i32 {
    v.div_euclid(16) * 16
}

/// Atlas key for a `FaceSprite::texture` name: vanilla textures arrive without
/// a namespace (`block/stone`), modded ones with their own (`mymod:block/x`).
fn atlas_key(texture: &str) -> String {
    if texture.is_empty() {
        return String::new();
    }
    if texture.contains(':') {
        texture.to_string()
    } else {
        format!("minecraft:{texture}")
    }
}

#[derive(Clone, Debug)]
struct FaceLayer {
    sprite: Arc<str>,
    corners: [[f32; 3]; 4],
    uvs: [[f32; 2]; 4],
    tint_index: i32,
    translucent: bool,
    /// The face covers a whole block side at the block's outer plane
    /// (`rect == [0,0,1,1]` and `inset == 0`).
    full_face: bool,
    /// Some texels of the sprite are clear (cutout).
    cutout: bool,
}

struct StateVisual {
    block_state: Option<mod_api::BlockState>,
    block_id: String,
    faces: [Vec<FaceLayer>; 6],
    empty: bool,
    /// True only for an opaque full cube: its model covers every side
    /// completely and can hide a neighbour's face. Partial or see-through
    /// models (snow layers, slabs, stairs, glass, leaves, ...) must never cull
    /// a neighbour's full face, otherwise walls get holes around them.
    occluder: bool,
    /// Solid colour for blocks the client does not know: applied to the flat
    /// fallback cube instead of the sprite's own colour.
    fallback_rgb: Option<[u8; 3]>,
}

/// Whether a model is an opaque full cube that hides the touching faces of
/// its neighbours. Only the first layer on each side matters: grass-like
/// blocks draw an opaque base face first and a cutout tinted overlay second.
fn faces_occlude(faces: &[Vec<FaceLayer>; 6]) -> bool {
    faces.iter().all(|side| {
        side.first()
            .is_some_and(|layer| layer.full_face && !layer.translucent && !layer.cutout)
    })
}

/// Build one axis-aligned face quad from a `FaceSprite`'s placement on its
/// side. Corners are relative to the block's [0, 0, 0] corner, in [0, 1], and
/// wind counter-clockwise seen from outside (so solid section quads are not
/// culled from the front).
fn layer_geometry(
    side: usize,
    rect: [f32; 4],
    inset: f32,
    uv: [f32; 6],
) -> Option<([[f32; 3]; 4], [[f32; 2]; 4])> {
    let [a0, b0, a1, b1] = rect;
    if !(a1 > a0 && b1 > b0) || !rect.iter().all(|v| v.is_finite()) {
        return None;
    }
    if !inset.is_finite() || !uv.iter().all(|v| v.is_finite()) {
        return None;
    }
    // Side's two axes from the block's corner nearest (0, 0, 0).
    let (a_ax, b_ax) = match side {
        0 | 1 => (0, 2), // Down, Up: x, z
        2 | 3 => (0, 1), // North, South: x, y
        _ => (2, 1),     // West, East: z, y
    };
    let inset = inset.clamp(0.0, 1.0);
    // Normal axis and the face plane's coordinate along it: negative sides sit
    // at `inset`, positive sides at `1 - inset` (see FaceSprite::inset).
    let (n_ax, n_val, sign) = match side {
        0 => (1, inset, -1.0f32),
        1 => (1, 1.0 - inset, 1.0),
        2 => (2, inset, -1.0),
        3 => (2, 1.0 - inset, 1.0),
        4 => (0, inset, -1.0),
        _ => (0, 1.0 - inset, 1.0),
    };
    let mut normal = [0.0f32; 3];
    normal[n_ax] = sign;
    // (e_a x e_b) compared with the outward normal decides the winding order.
    let mut ea = [0.0f32; 3];
    ea[a_ax] = 1.0;
    let mut eb = [0.0f32; 3];
    eb[b_ax] = 1.0;
    let cross = [
        ea[1] * eb[2] - ea[2] * eb[1],
        ea[2] * eb[0] - ea[0] * eb[2],
        ea[0] * eb[1] - ea[1] * eb[0],
    ];
    let handed = cross[0] * normal[0] + cross[1] * normal[1] + cross[2] * normal[2];
    let ab = if handed > 0.0 {
        [[a0, b0], [a1, b0], [a1, b1], [a0, b1]]
    } else {
        [[a0, b0], [a0, b1], [a1, b1], [a1, b0]]
    };
    let mut corners = [[0.0f32; 3]; 4];
    let mut uvs = [[0.0f32; 2]; 4];
    for (i, [a, b]) in ab.into_iter().enumerate() {
        let mut p = [0.0f32; 3];
        p[n_ax] = n_val;
        p[a_ax] = a.clamp(0.0, 1.0);
        p[b_ax] = b.clamp(0.0, 1.0);
        corners[i] = p;
        // FaceSprite::uv: uv(a, b) = [u0, v0] + a * [du_u, du_v] + b * [dv_u, dv_v].
        let u = (uv[0] + a * uv[2] + b * uv[4]).clamp(0.0, 1.0);
        let v = (uv[1] + a * uv[3] + b * uv[5]).clamp(0.0, 1.0);
        uvs[i] = [u, v];
    }
    Some((corners, uvs))
}

fn resolve_highlight_sprite(host: &dyn ClientHost) -> Option<Arc<str>> {
    let state = host.block_state_id("minecraft:white_concrete")?;
    let sprites = host.block_sprites(&[state]);
    let bs = sprites.into_iter().next().flatten()?;
    for side in &bs.sides {
        if let Some(face) = side.first() {
            let key = atlas_key(&face.texture);
            if !key.is_empty() {
                return Some(Arc::from(key));
            }
        }
    }
    None
}

fn resolve_visual(
    host: &dyn ClientHost,
    state_string: &str,
    highlight: Option<&Arc<str>>,
) -> StateVisual {
    let block_id = state_string
        .split('[')
        .next()
        .unwrap_or(state_string)
        .to_string();
    let block_state = host.block_state_id(state_string);
    let mut faces: [Vec<FaceLayer>; 6] = Default::default();
    let mut resolved_model = false;
    if let Some(bs) = block_state.and_then(|s| host.block_sprites(&[s]).into_iter().next().flatten())
    {
        for side in 0..6 {
            for face in &bs.sides[side] {
                let sprite = atlas_key(&face.texture);
                if sprite.is_empty() {
                    continue;
                }
                let Some((corners, uvs)) = layer_geometry(side, face.rect, face.inset, face.uv)
                else {
                    continue;
                };
                faces[side].push(FaceLayer {
                    sprite: Arc::from(sprite),
                    corners,
                    uvs,
                    tint_index: face.tint_index,
                    translucent: face.translucent,
                    full_face: face.rect == [0.0, 0.0, 1.0, 1.0] && face.inset == 0.0,
                    cutout: face.sprite.cutout,
                });
                resolved_model = true;
            }
        }
    }
    let mut fallback_rgb = None;
    if !resolved_model {
        // Unknown block (not in the client registry) or a model whose faces do
        // not lie flat on a side: draw a solid-looking cube in an approximate
        // block colour so the block never silently disappears.
        if let Some(highlight) = highlight {
            for side in 0..6 {
                if let Some((corners, uvs)) =
                    layer_geometry(side, [0.0, 0.0, 1.0, 1.0], 0.0, DEFAULT_UV)
                {
                    faces[side].push(FaceLayer {
                        sprite: highlight.clone(),
                        corners,
                        uvs,
                        tint_index: -1,
                        translucent: false,
                        full_face: true,
                        cutout: false,
                    });
                }
            }
        }
        let rgb = crate::approximate_block_rgb(&block_id)
            .map(|c| {
                [
                    ((c >> 16) & 0xFF) as u8,
                    ((c >> 8) & 0xFF) as u8,
                    (c & 0xFF) as u8,
                ]
            })
            .unwrap_or([0xB8, 0xBC, 0xC8]);
        fallback_rgb = Some(rgb);
    }
    let empty = !faces.iter().any(|side| !side.is_empty());
    let occluder = resolved_model && faces_occlude(&faces);
    StateVisual {
        block_state,
        block_id,
        faces,
        empty,
        occluder,
        fallback_rgb,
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

fn status_rgb_u8(status: CellStatus) -> [u8; 3] {
    let c = crate::render::status_rgb(Some(status));
    [((c >> 16) & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, (c & 0xFF) as u8]
}

fn shade_rgb(rgb: [u8; 3], shade: u32) -> [u8; 3] {
    [
        ((u32::from(rgb[0]) * shade + 50) / 100).min(255) as u8,
        ((u32::from(rgb[1]) * shade + 50) / 100).min(255) as u8,
        ((u32::from(rgb[2]) * shade + 50) / 100).min(255) as u8,
    ]
}

fn mul_rgb(a: [u8; 3], b: [u8; 3]) -> [u8; 3] {
    [
        ((u32::from(a[0]) * u32::from(b[0]) + 127) / 255) as u8,
        ((u32::from(a[1]) * u32::from(b[1]) + 127) / 255) as u8,
        ((u32::from(a[2]) * u32::from(b[2]) + 127) / 255) as u8,
    ]
}

/// One placement to include in the scene.
pub struct SceneSource<'a> {
    pub placement: &'a Placement,
    pub scan_cells: Option<&'a [ScannedCell]>,
    pub player_world_y: Option<i32>,
    /// Emit textured block faces (huge section-mesh placements).
    pub faces: bool,
    /// Emit block outline strips around exposed faces (Block outline toggle).
    pub outline: bool,
}

fn bilinear(corners: &[[f32; 3]; 4], u: f32, v: f32) -> [f32; 3] {
    let lerp = |a: [f32; 3], b: [f32; 3], t: f32| {
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };
    let bottom = lerp(corners[0], corners[1], u);
    let top = lerp(corners[3], corners[2], u);
    lerp(bottom, top, v)
}

fn face_normal(corners: &[[f32; 3]; 4]) -> Option<[f32; 3]> {
    let e1 = [
        corners[1][0] - corners[0][0],
        corners[1][1] - corners[0][1],
        corners[1][2] - corners[0][2],
    ];
    let e2 = [
        corners[3][0] - corners[0][0],
        corners[3][1] - corners[0][1],
        corners[3][2] - corners[0][2],
    ];
    let n = [
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len < 1.0e-6 {
        return None;
    }
    Some([n[0] / len, n[1] / len, n[2] / len])
}

/// Push a quad into the section that actually contains it. Outline strips on
/// a face lying on a section boundary stick slightly into the neighbouring
/// section; shifting the section origin keeps every corner inside 0..16 as
/// the engine requires.
fn push_quad_clamped(
    scene: &mut SectionScene,
    mut origin: [i32; 3],
    mut positions: [[f32; 3]; 4],
    uvs: [[f32; 2]; 4],
    color: u32,
    light: [u8; 2],
    translucent: bool,
    sprite: Arc<str>,
) {
    for axis in 0..3 {
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        for p in &positions {
            min = min.min(p[axis]);
            max = max.max(p[axis]);
        }
        if min < 0.0 {
            origin[axis] -= 16;
            for p in &mut positions {
                p[axis] += 16.0;
            }
        } else if max > 16.0 {
            origin[axis] += 16;
            for p in &mut positions {
                p[axis] -= 16.0;
            }
        }
    }
    for p in &mut positions {
        for c in p.iter_mut() {
            *c = c.clamp(0.0, 16.0);
        }
    }
    scene.push(
        origin,
        PreparedQuad {
            sprite,
            positions,
            uvs,
            color,
            light,
            translucent,
        },
    );
}

/// Emit four thin border strips around one model face (in block-local space).
#[allow(clippy::too_many_arguments)]
fn push_outline_face(
    scene: &mut SectionScene,
    origin: [i32; 3],
    block_offset: [f32; 3],
    corners: &[[f32; 3]; 4],
    rgb: [u8; 3],
    sprite: &Arc<str>,
) {
    let Some(normal) = face_normal(corners) else {
        return;
    };
    let dist = |a: [f32; 3], b: [f32; 3]| {
        let dx = a[0] - b[0];
        let dy = a[1] - b[1];
        let dz = a[2] - b[2];
        (dx * dx + dy * dy + dz * dz).sqrt()
    };
    let len_u = dist(corners[0], corners[1]);
    let len_v = dist(corners[0], corners[3]);
    if len_u < 1.0e-4 || len_v < 1.0e-4 {
        return;
    }
    let wu = (OUTLINE_WIDTH_BLOCKS / len_u).clamp(0.002, 0.45);
    let wv = (OUTLINE_WIDTH_BLOCKS / len_v).clamp(0.002, 0.45);
    let strips: [(f32, f32, f32, f32); 4] = [
        (0.0, 0.0, 1.0, wv),
        (0.0, 1.0 - wv, 1.0, 1.0),
        (0.0, wv, wu, 1.0 - wv),
        (1.0 - wu, wv, 1.0, 1.0 - wv),
    ];
    let color = 0xFF00_0000u32
        | (u32::from(rgb[0]) << 16)
        | (u32::from(rgb[1]) << 8)
        | u32::from(rgb[2]);
    for (u0, v0, u1, v1) in strips {
        let mut positions = [[0.0f32; 3]; 4];
        let params = [(u0, v0), (u1, v0), (u1, v1), (u0, v1)];
        for (i, (u, v)) in params.into_iter().enumerate() {
            let p = bilinear(corners, u, v);
            positions[i] = [
                block_offset[0] + p[0] + normal[0] * OUTLINE_OFFSET,
                block_offset[1] + p[1] + normal[1] * OUTLINE_OFFSET,
                block_offset[2] + p[2] + normal[2] * OUTLINE_OFFSET,
            ];
        }
        push_quad_clamped(
            scene,
            origin,
            positions,
            OUTLINE_UV,
            color,
            GHOST_LIGHT,
            false,
            sprite.clone(),
        );
    }
}

/// Build the complete per-section quad snapshot for the given huge placements.
pub fn build_scene(host: &dyn ClientHost, sources: &[SceneSource<'_>]) -> SectionScene {
    let mut scene = SectionScene::default();
    if sources.is_empty() {
        return scene;
    }
    let highlight = resolve_highlight_sprite(host);
    let mut visuals: Vec<StateVisual> = Vec::new();
    let mut visual_by_state: HashMap<String, usize> = HashMap::new();

    for source in sources {
        let placement = source.placement;
        let compare_on = placement.comparison_mode != ComparisonMode::Off;
        let highlight_only = placement.comparison_mode == ComparisonMode::OnHighlight;
        let is_missing_style = placement.render_style == RenderStyle::Missing;
        let is_wrong_style = placement.render_style == RenderStyle::WrongBlock;

        let mut cells: Vec<(i32, i32, i32, usize, u8)> = Vec::new();
        let mut occupied: HashSet<(i32, i32, i32)> = HashSet::new();
        // Only opaque full cubes occlude neighbour faces; partial blocks such
        // as snow layers, slabs and stairs leave the neighbouring face visible.
        let mut occluders: HashSet<(i32, i32, i32)> = HashSet::new();
        for block in placement.iter_blocks(source.player_world_y) {
            let wx = block.world.x;
            let wy = block.world.y;
            let wz = block.world.z;
            let mut code = 0u8;
            if let Some(scanned) = source.scan_cells {
                let status = status_at(scanned, wx, wy, wz);
                if compare_on {
                    if highlight_only
                        && !matches!(
                            status,
                            Some(CellStatus::Missing)
                                | Some(CellStatus::WrongBlock)
                                | Some(CellStatus::WrongState)
                        )
                    {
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
            let state_string = block.entry.state_string();
            let state_idx = match visual_by_state.get(&state_string) {
                Some(&idx) => idx,
                None => {
                    let visual = resolve_visual(host, &state_string, highlight.as_ref());
                    let idx = visuals.len();
                    visuals.push(visual);
                    visual_by_state.insert(state_string, idx);
                    idx
                }
            };
            if visuals[state_idx].empty {
                continue;
            }
            if occupied.insert((wx, wy, wz)) {
                if visuals[state_idx].occluder {
                    occluders.insert((wx, wy, wz));
                }
                cells.push((wx, wy, wz, state_idx, code));
            }
        }

        for &(wx, wy, wz, state_idx, code) in &cells {
            let visual = &visuals[state_idx];
            let status = status_from_code(code);
            // Matched blocks are always highlighted; other comparison
            // highlights apply when Compare is on (same rule as the old mesh).
            let flat_status = match status {
                Some(CellStatus::Match) => Some(CellStatus::Match),
                Some(st) if compare_on => Some(st),
                _ => None,
            };
            let alpha = crate::render::ghost_alpha(status, placement.opacity);
            if alpha == 0 {
                continue;
            }
            if !source.faces && !source.outline {
                continue;
            }
            let origin = [floor_section(wx), floor_section(wy), floor_section(wz)];
            let block_offset = [
                (wx - origin[0]) as f32,
                (wy - origin[1]) as f32,
                (wz - origin[2]) as f32,
            ];
            let outline_rgb = match flat_status {
                Some(st) => status_rgb_u8(st),
                None => OUTLINE_NEUTRAL_RGB,
            };
            for side in 0..6 {
                let (dx, dy, dz) = SIDE_OFFSETS[side];
                if occluders.contains(&(wx + dx, wy + dy, wz + dz)) {
                    continue;
                }
                if source.faces {
                    let shade = SIDE_SHADE[side];
                    for layer in &visual.faces[side] {
                        let (sprite, rgb, translucent) = if let Some(st) = flat_status {
                            let rgb = shade_rgb(status_rgb_u8(st), shade);
                            let sprite = highlight.as_ref().unwrap_or(&layer.sprite).clone();
                            (sprite, rgb, false)
                        } else {
                            let tint = if layer.tint_index >= 0 {
                                visual
                                    .block_state
                                    .and_then(|state| {
                                        host.block_tint_color(
                                            state,
                                            layer.tint_index,
                                            [wx, wy, wz],
                                        )
                                    })
                                    .map(|c| {
                                        [
                                            ((c >> 16) & 0xFF) as u8,
                                            ((c >> 8) & 0xFF) as u8,
                                            (c & 0xFF) as u8,
                                        ]
                                    })
                                    .unwrap_or_else(|| {
                                        let c = crate::render::tint_index_color(
                                            &visual.block_id,
                                            layer.tint_index,
                                        );
                                        [
                                            ((c >> 16) & 0xFF) as u8,
                                            ((c >> 8) & 0xFF) as u8,
                                            (c & 0xFF) as u8,
                                        ]
                                    })
                            } else {
                                [255, 255, 255]
                            };
                            let tinted = match visual.fallback_rgb {
                                Some(fb) => mul_rgb(tint, fb),
                                None => tint,
                            };
                            let rgb = shade_rgb(tinted, shade);
                            (layer.sprite.clone(), rgb, layer.translucent)
                        };
                        let positions = layer.corners.map(|p| {
                            [
                                (block_offset[0] + p[0]).clamp(0.0, 16.0),
                                (block_offset[1] + p[1]).clamp(0.0, 16.0),
                                (block_offset[2] + p[2]).clamp(0.0, 16.0),
                            ]
                        });
                        let color = 0xFF00_0000u32
                            | (u32::from(rgb[0]) << 16)
                            | (u32::from(rgb[1]) << 8)
                            | u32::from(rgb[2]);
                        scene.push(
                            origin,
                            PreparedQuad {
                                sprite,
                                positions,
                                uvs: layer.uvs,
                                color,
                                light: GHOST_LIGHT,
                                translucent,
                            },
                        );
                    }
                }
                if source.outline {
                    if let Some(outline_sprite) = highlight.as_ref() {
                        // Overlay layers (grass side tint) often repeat the base
                        // face geometry; outline each distinct face once.
                        let mut seen: Vec<[[f32; 3]; 4]> = Vec::new();
                        for layer in &visual.faces[side] {
                            let duplicate = seen.iter().any(|other| {
                                other.iter().zip(layer.corners.iter()).all(|(a, b)| {
                                    (a[0] - b[0]).abs() < 1.0e-4
                                        && (a[1] - b[1]).abs() < 1.0e-4
                                        && (a[2] - b[2]).abs() < 1.0e-4
                                })
                            });
                            if duplicate {
                                continue;
                            }
                            seen.push(layer.corners);
                            push_outline_face(
                                &mut scene,
                                origin,
                                block_offset,
                                &layer.corners,
                                outline_rgb,
                                outline_sprite,
                            );
                        }
                    }
                }
            }
        }
    }
    scene
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normal_of(corners: [[f32; 3]; 4]) -> [f32; 3] {
        let e1 = [
            corners[1][0] - corners[0][0],
            corners[1][1] - corners[0][1],
            corners[1][2] - corners[0][2],
        ];
        let e2 = [
            corners[2][0] - corners[0][0],
            corners[2][1] - corners[0][1],
            corners[2][2] - corners[0][2],
        ];
        [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ]
    }

    #[test]
    fn face_quads_wind_ccw_toward_their_side_normal() {
        let expected = [
            [0.0, -1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, -1.0],
            [0.0, 0.0, 1.0],
            [-1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
        ];
        for side in 0..6 {
            let (corners, _) =
                layer_geometry(side, [0.0, 0.0, 1.0, 1.0], 0.0, DEFAULT_UV).unwrap();
            let n = normal_of(corners);
            for axis in 0..3 {
                assert!(
                    (n[axis] - expected[side][axis]).abs() < 1e-6,
                    "side {side}: normal {n:?}"
                );
            }
            for corner in corners {
                for axis in 0..3 {
                    assert!((0.0..=1.0).contains(&corner[axis]));
                }
            }
        }
    }

    #[test]
    fn north_face_uses_model_uv_orientation() {
        // A plain cube's north side: u = 1 - x, v = 1 - y.
        let (corners, uvs) = layer_geometry(2, [0.0, 0.0, 1.0, 1.0], 0.0, [1.0, 1.0, -1.0, 0.0, 0.0, -1.0]).unwrap();
        for (corner, uv) in corners.iter().zip(uvs.iter()) {
            assert!((uv[0] - (1.0 - corner[0])).abs() < 1e-6);
            assert!((uv[1] - (1.0 - corner[1])).abs() < 1e-6);
            assert_eq!(corner[2], 0.0);
        }
    }

    fn test_layer(full_face: bool, translucent: bool, cutout: bool) -> FaceLayer {
        FaceLayer {
            sprite: Arc::from("minecraft:block/stone"),
            corners: [[0.0; 3]; 4],
            uvs: [[0.0; 2]; 4],
            tint_index: -1,
            translucent,
            full_face,
            cutout,
        }
    }

    #[test]
    fn only_opaque_full_cubes_occlude_neighbour_faces() {
        let cube: [Vec<FaceLayer>; 6] = std::array::from_fn(|_| vec![test_layer(true, false, false)]);
        assert!(faces_occlude(&cube));

        // A snow layer / slab / stair side is not a full outer face.
        let mut partial = cube.clone();
        partial[2] = vec![test_layer(false, false, false)];
        assert!(!faces_occlude(&partial));

        // Cutout and translucent cubes (leaves, glass) do not hide neighbours.
        let mut cutout = cube.clone();
        cutout[1] = vec![test_layer(true, false, true)];
        assert!(!faces_occlude(&cutout));
        let mut glass = cube.clone();
        glass[4] = vec![test_layer(true, true, false)];
        assert!(!faces_occlude(&glass));

        // Grass: opaque base layer first, cutout tinted overlay second.
        let mut grass = cube.clone();
        grass[2] = vec![
            test_layer(true, false, false),
            test_layer(true, false, true),
        ];
        assert!(faces_occlude(&grass));
    }

    #[test]
    fn outline_face_emits_four_filled_strips_on_the_face() {
        let mut scene = SectionScene::default();
        let (corners, _) = layer_geometry(1, [0.0, 0.0, 1.0, 1.0], 0.0, DEFAULT_UV).unwrap();
        let sprite: Arc<str> = Arc::from("minecraft:block/white_concrete");
        push_outline_face(
            &mut scene,
            [0, 0, 0],
            [2.0, 3.0, 4.0],
            &corners,
            [0x9F, 0xCB, 0xFF],
            &sprite,
        );
        assert_eq!(scene.quad_count(), 4);
        assert_eq!(scene.section_count(), 1);
        let quads = scene.sections.get(&[0, 0, 0]).unwrap();
        assert_eq!(quads.len(), 4);
        let min_y = quads
            .iter()
            .flat_map(|q| q.positions.iter().map(|p| p[1]))
            .fold(f32::INFINITY, f32::min);
        // Strips sit just above the top face (block y=3, face y=4).
        assert!((min_y - 4.008).abs() < 1.0e-3, "min_y={min_y}");
        for q in quads {
            assert_eq!(q.color & 0x00FF_FFFF, 0x009F_CBFF);
            assert!(!q.translucent);
            assert_eq!(q.light, GHOST_LIGHT);
            for p in q.positions {
                for c in p {
                    assert!((0.0..=16.0).contains(&c), "corner outside section: {p:?}");
                }
            }
        }
    }

    #[test]
    fn outline_on_section_boundary_moves_to_neighbour_section() {
        let mut scene = SectionScene::default();
        let (corners, _) = layer_geometry(4, [0.0, 0.0, 1.0, 1.0], 0.0, DEFAULT_UV).unwrap();
        let sprite: Arc<str> = Arc::from("minecraft:block/white_concrete");
        // West face of a block at local x=0 sticks 0.008 blocks into x < 0.
        push_outline_face(
            &mut scene,
            [0, 0, 0],
            [0.0, 3.0, 5.0],
            &corners,
            [255, 255, 255],
            &sprite,
        );
        assert_eq!(scene.quad_count(), 4);
        assert!(scene.sections.contains_key(&[-16, 0, 0]));
        for q in scene.sections.get(&[-16, 0, 0]).unwrap() {
            for p in q.positions {
                for c in p {
                    assert!((0.0..=16.0).contains(&c), "corner outside section: {p:?}");
                }
                assert!(p[0] > 15.9);
            }
        }
    }

    #[test]
    fn inset_moves_faces_inside_the_block() {
        // A slab drawn as a thin box: its top face lies at y = 2/16.
        let (corners, _) = layer_geometry(1, [0.0, 0.0, 1.0, 0.5], 0.875, DEFAULT_UV).unwrap();
        for corner in corners {
            assert!((corner[1] - 0.125).abs() < 1e-6);
        }
    }
}
