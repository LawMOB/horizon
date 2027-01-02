//! Призрачные блоки схемы — рендеринг через model instances (primary path).
//!
//! Путь рендеринга:
//! 1. Resolve ModelRef через `host.render_assets().model(&Identifier)` — по block_id из state_string
//! 2. Собрать `ModelInstance` для каждого блока схемы
//! 3. Вызвать `draw_model_instances(model, &instances)` — batch per model
//! 4. Alpha < 0xFF → translucent, sorted far-to-near автоматически

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use mod_api::{ClientHost, Identifier};
use uuid::Uuid;

use crate::compare::block_state::CellStatus;
use crate::compare::scan::{status_at, ScannedCell};
use crate::placement::placement::{ComparisonMode, Placement, RenderStyle};
use crate::render::index::{PlacementRenderIndex, RenderIndexKey, ViewFrustum};
use crate::schematic::transform::LocalBlockPos;

// ─── ModelRef cache ───

/// Кэш resolved моделей для ghost blocks.
/// Ключ: block state string (canonical `/setblock` format).
/// Значение: `Option<ModelRef>` (None = unknown/unresolved).
#[derive(Default)]
pub struct ModelStateCache {
    pub cache: BTreeMap<String, Option<mod_api::ModelRef>>,
}

impl ModelStateCache {
    pub fn new() -> Self {
        Self { cache: BTreeMap::new() }
    }
    pub fn refresh_generation(&mut self) {
        self.cache.clear();
    }
    pub fn resolve_model(
        &mut self,
        state_string: &str,
        host: &mut dyn ClientHost,
    ) -> Option<mod_api::ModelRef> {
        if let Some(cached) = self.cache.get(state_string) {
            return *cached;
        }
        // Resolve model from block identifier.
        // The identifier is the block name part of the state string
        // (e.g. "minecraft:stone" from "minecraft:stone[variant=cobble]").
        let block_id = state_string.split('[').next().unwrap_or(state_string);
        let Ok(ident) = Identifier::parse(block_id) else {
            self.cache.insert(state_string.to_string(), None);
            return None;
        };
        let result = host.render_assets().model(&ident).ok();
        self.cache.insert(state_string.to_string(), result);
        result
    }
}

// ─── Ghost block data ───

/// Один ghost блок с полной информацией.
#[derive(Clone, Debug)]
pub struct GhostBlockData {
    pub world_x: i32,
    pub world_y: i32,
    pub world_z: i32,
    /// Строка состояния с общим владением: клонирование блока на каждую
    /// часть модели не аллоцирует строку заново.
    pub state_string: Arc<str>,
    pub color: u32,
    /// Статус сравнения (для тонировки модели); `None` — без сравнения/маркер.
    pub status: Option<CellStatus>,
    /// Красить ли блок цветом статуса (Compare: on/highlight). Установленные
    /// блоки (Match) подсвечиваются зелёным всегда, чтобы быть видными в темноте.
    pub color_by_status: bool,
}

impl GhostBlockData {
    pub fn new(
        x: i32,
        y: i32,
        z: i32,
        state_string: impl Into<Arc<str>>,
        color: u32,
    ) -> Self {
        Self {
            world_x: x,
            world_y: y,
            world_z: z,
            state_string: state_string.into(),
            color,
            status: None,
            color_by_status: false,
        }
    }

    pub fn with_status(mut self, status: Option<CellStatus>) -> Self {
        self.status = status;
        self
    }

    pub fn with_color_by_status(mut self, color_by_status: bool) -> Self {
        self.color_by_status = color_by_status;
        self
    }
}

// ─── World-space cube quads builder (fallback path) ───

/// Построить AABB quads для одного блока (fallback для model instances).
/// Возвращает до 6 faces (куб) в world-space.
pub fn build_cube_quads(world_x: i32, world_y: i32, world_z: i32, color: u32) -> Vec<mod_api::WorldQuad> {
    let mut quads = Vec::with_capacity(6);
    write_cube_quads(world_x, world_y, world_z, color, &mut quads);
    quads
}

/// Добавить 6 faces куба в `out` без промежуточной аллокации.
pub fn write_cube_quads(
    world_x: i32,
    world_y: i32,
    world_z: i32,
    color: u32,
    out: &mut Vec<mod_api::WorldQuad>,
) {
    use mod_api::WorldDepth;
    // Чуть раздвигаем куб, чтобы fallback-куб не z-fight-ил с реальными блоками мира.
    const EPS: f64 = 0.004;
    let x0 = world_x as f64 - EPS;
    let y0 = world_y as f64 - EPS;
    let z0 = world_z as f64 - EPS;
    let x1 = world_x as f64 + 1.0 + EPS;
    let y1 = world_y as f64 + 1.0 + EPS;
    let z1 = world_z as f64 + 1.0 + EPS;
    // Per-face brightness so the untextured silhouette still reads as cubes.
    let shade = |percent: u32| -> u32 {
        let scale = |channel: u32| ((channel * percent + 50) / 100).min(255);
        let r = scale((color >> 16) & 0xFF);
        let g = scale((color >> 8) & 0xFF);
        let b = scale(color & 0xFF);
        (color & 0xFF00_0000) | (r << 16) | (g << 8) | b
    };
    out.push(mod_api::WorldQuad::new(
        [[x0, y0, z0], [x0, y0, z1], [x1, y0, z1], [x1, y0, z0]],
        shade(55),
        WorldDepth::Tested,
    ));
    out.push(mod_api::WorldQuad::new(
        [[x0, y1, z1], [x0, y1, z0], [x1, y1, z0], [x1, y1, z1]],
        shade(100),
        WorldDepth::Tested,
    ));
    out.push(mod_api::WorldQuad::new(
        [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]],
        shade(78),
        WorldDepth::Tested,
    ));
    out.push(mod_api::WorldQuad::new(
        [[x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [x0, y0, z1]],
        shade(90),
        WorldDepth::Tested,
    ));
    out.push(mod_api::WorldQuad::new(
        [[x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [x0, y0, z0]],
        shade(68),
        WorldDepth::Tested,
    ));
    out.push(mod_api::WorldQuad::new(
        [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
        shade(84),
        WorldDepth::Tested,
    ));
}

// ─── Layer & style filtering ───

/// Применить фильтр по слоям.
pub fn filter_by_layer(
    _schematic: &crate::schematic::litematic::Schematic,
    placement: &Placement,
    schematic_x: i32,
    schematic_y: i32,
    schematic_z: i32,
) -> bool {
    let tpos = placement
        .transform()
        .transform(LocalBlockPos::new(schematic_x, schematic_y, schematic_z));
    let layer = tpos.y;
    match &placement.layer_mode {
        crate::placement::placement::LayerMode::Single { layer: l } => layer == *l,
        crate::placement::placement::LayerMode::Range {
            min_layer,
            max_layer,
        } => layer >= *min_layer && layer <= *max_layer,
        crate::placement::placement::LayerMode::AllAbove { min_layer } => layer >= *min_layer,
        crate::placement::placement::LayerMode::AllBelow { max_layer } => layer <= *max_layer,
        crate::placement::placement::LayerMode::PlayerLayer => true,
        crate::placement::placement::LayerMode::All => true,
    }
}

/// Проверить render style. MVP: только `All`.
pub fn matches_render_style(_style: RenderStyle, _world_block: Option<&str>) -> bool {
    true
}

// ─── Frustum culling ───

/// Простая проверка: расстояние от камеры до центра блока <= порог.
pub fn is_in_view(
    camera: [f64; 3],
    world_x: i32,
    world_y: i32,
    world_z: i32,
    view_distance: f64,
) -> bool {
    let cx = world_x as f64 + 0.5 - camera[0];
    let cy = world_y as f64 + 0.5 - camera[1];
    let cz = world_z as f64 + 0.5 - camera[2];
    cx * cx + cy * cy + cz * cz <= view_distance * view_distance
}

// ─── Complete ghost block renderer ───

/// Закэшированный пространственный индекс одного размещения.
pub struct CachedPlacementIndex {
    pub key: RenderIndexKey,
    pub index: PlacementRenderIndex,
}

/// Состояние рендера ghost blocks.
pub struct GhostRendererState {
    pub model_cache: ModelStateCache,
    /// Резолвер blockstate JSON -> ванильные модели (модели регистрируются в `standalone_models`).
    pub block_models: crate::render::block_models::BlockModelResolver,
    /// Пространственные индексы размещений (перестраиваются при смене схемы).
    /// (??????????? ??????): ????????? ?? ?????? `block_tint_color` ?? ?????? ?????.
    /// ????????? ??????, ??? ??????? ???? ??????? ?? ?????????? tint index 0
    pub untinted_states: HashSet<mod_api::BlockState>,
    render_indices: HashMap<Uuid, CachedPlacementIndex>,
    /// Cached whole-placement greedy-meshed silhouette LODs.
    pub lod: crate::render::lod::LodCache,
    /// Resolved textured voxel raymarch pipeline; None falls back to coarse meshes.
    pub lod_pipeline: Option<mod_api::RenderPipelineRef>,
    /// Scene key and pipeline handle currently uploaded to the raymarch buffers.
    pub ray_uploaded: Option<(crate::render::lod::LodKey, mod_api::RenderPipelineRef)>,
}

impl GhostRendererState {
    pub fn new() -> Self {
        Self {
            model_cache: ModelStateCache::new(),
            block_models: crate::render::block_models::BlockModelResolver::new(),
            untinted_states: HashSet::new(),
            render_indices: HashMap::new(),
            lod: crate::render::lod::LodCache::default(),
            lod_pipeline: None,
            ray_uploaded: None,
        }
    }
    pub fn refresh_on_reload(&mut self) {
        self.model_cache.refresh_generation();
        self.block_models.clear();
        self.untinted_states.clear();
        self.lod.clear();
        self.lod_pipeline = None;
        self.ray_uploaded = None;
    }

    /// Получить актуальный пространственный индекс размещения (строит при
    /// первом обращении или после замены/изменения схемы).
    pub fn ensure_render_index(&mut self, placement: &Placement) -> &PlacementRenderIndex {
        let key = RenderIndexKey::for_placement(placement);
        let needs_build = match self.render_indices.get(&placement.id) {
            Some(cached) => cached.key != key,
            None => true,
        };
        if needs_build {
            let index = PlacementRenderIndex::build(placement);
            self.render_indices.insert(
                placement.id,
                CachedPlacementIndex { key, index },
            );
        }
        &self
            .render_indices
            .get(&placement.id)
            .expect("render index inserted above")
            .index
    }

    /// Удалить индексы размещений, которых больше нет в состоянии.
    pub fn retain_render_indices(&mut self, active_ids: &HashSet<Uuid>) {
        self.render_indices
            .retain(|id, _| active_ids.contains(id));
        self.lod.retain(active_ids);
    }

    /// Удалить индекс одного размещения.
    pub fn remove_render_index(&mut self, id: &Uuid) {
        self.render_indices.remove(id);
        self.lod.remove(id);
    }

    // Старые методы сбора удалены; используйте `collect_placement_blocks`.
}

fn default_ghost_color(opacity: u8) -> u32 {
    ((opacity as u32) << 24) | 0x0040_C040
}

/// 12 рёбер проволочного параллелепипеда (мировые координаты).
pub fn box_lines(
    min: [f64; 3],
    max: [f64; 3],
    color: u32,
    width: f32,
) -> Vec<mod_api::WorldLine> {
    use mod_api::{WorldDepth, WorldLine};
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let corners = [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y0, z1],
        [x0, y0, z1],
        [x0, y1, z0],
        [x1, y1, z0],
        [x1, y1, z1],
        [x0, y1, z1],
    ];
    const EDGES: [(usize, usize); 12] = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    EDGES
        .iter()
        .map(|&(a, b)| {
            WorldLine::new(corners[a], corners[b], color, width, WorldDepth::ThroughWalls)
        })
        .collect()
}

/// Проволочный маркер начала координат размещения.
pub fn origin_marker_lines(placement: &Placement, opacity: u8) -> Vec<mod_api::WorldLine> {
    let (x, y, z) = (placement.origin.x, placement.origin.y, placement.origin.z);
    let alpha = opacity.clamp(120, 255);
    let color = ((alpha as u32) << 24) | 0x0000_DFFF;
    // Небольшой куб 0.3 блока в центре блока начала координат.
    let (cx, cy, cz) = (x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5);
    box_lines(
        [cx - 0.15, cy - 0.15, cz - 0.15],
        [cx + 0.15, cy + 0.15, cz + 0.15],
        color,
        2.0,
    )
}

/// Проволочный контур региона размещения (12 рёбер, не перекрывает блоки).
pub fn region_outline_lines(placement: &Placement, opacity: u8) -> Vec<mod_api::WorldLine> {
    let Some((min_x, min_y, min_z, max_x, max_y, max_z)) = placement.world_bounds() else {
        return Vec::new();
    };
    let alpha = opacity.clamp(90, 230);
    let color = ((alpha as u32) << 24) | 0x00FF_D24A;
    box_lines(
        [min_x as f64, min_y as f64, min_z as f64],
        [
            max_x as f64 + 1.0,
            max_y as f64 + 1.0,
            max_z as f64 + 1.0,
        ],
        color,
        2.0,
    )
}

// ─── Тонкая окантовка неустановленных блоков ───

/// Ширина линий окантовки блоков (в пикселях экрана).
pub const BLOCK_OUTLINE_WIDTH: f32 = 1.0;
/// Ширина линий окантовки блоков схемы в section-рендерере (крупные схемы).
pub const SCHEMATIC_OUTLINE_WIDTH: f32 = 1.25;

/// Неустановленный блок схемы: его ещё нет в мире (без проверки мира — все
/// призрачные блоки, с проверкой — отсутствующие/неправильные). Air-маркеры
/// лишних блоков не обводятся.
pub fn is_unplaced_ghost(block: &GhostBlockData) -> bool {
    if block.state_string.as_ref() == "minecraft:air"
        || block.state_string.starts_with("minecraft:air[")
    {
        return false;
    }
    matches!(
        block.status,
        None | Some(CellStatus::Missing)
            | Some(CellStatus::WrongBlock)
            | Some(CellStatus::WrongState)
    )
}

fn block_outline_color(status: Option<CellStatus>, opacity: u8, strong: bool) -> u32 {
    let rgb = match status {
        Some(CellStatus::Missing) => 0x00FF_A0A0,
        Some(CellStatus::WrongBlock) => 0x00FF_C08A,
        Some(CellStatus::WrongState) => 0x00FF_A0FF,
        Some(CellStatus::Match) => 0x009C_FF9C,
        _ => 0x009F_CBFF,
    };
    let alpha = if strong {
        // Textured section-mesh blocks need a clearly visible edge.
        ((opacity as u16 * 65 / 100) as u8).clamp(120, 180)
    } else {
        ((opacity as u16 * 40 / 100) as u8).min(88)
    };
    ((alpha as u32) << 24) | rgb
}

/// Тонкая полупрозрачная окантовка по границам неустановленных блоков.
///
/// Каждый блок даёт 12 рёбер куба; общие рёбра соседних блоков не дублируются,
/// чтобы линии не накладывались и не становились ярче. `blocks` должны идти
/// в порядке приоритета (ближайшие первыми), `max_lines` ограничивает выдачу
/// бюджетом линий кадра.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct OutlineEdgeKey {
    axis: u8,
    x: i32,
    y: i32,
    z: i32,
}

/// Fast hasher for outline edges: SipHash is costly on tens of thousands of
/// edges per frame compared to building the lines themselves.
#[derive(Default)]
struct OutlineEdgeHasher(u64);

impl std::hash::Hasher for OutlineEdgeHasher {
    fn finish(&self) -> u64 {
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^ (h >> 33)
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut buf = [0u8; 8];
            buf[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(buf));
        }
    }

    fn write_u8(&mut self, i: u8) {
        self.write_u64(i as u64);
    }

    fn write_i32(&mut self, i: i32) {
        self.write_u64(i as u32 as u64);
    }

    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

type OutlineEdgeSet = HashSet<OutlineEdgeKey, std::hash::BuildHasherDefault<OutlineEdgeHasher>>;

/// Dedup set for outline edges. Dense block regions (the normal case) fit
/// into a compact bitset over their bounding box; far-apart blocks fall back
/// to a fast hash set.
struct OutlineEdgeDedup {
    min_x: i64,
    min_y: i64,
    min_z: i64,
    span_x: usize,
    span_y: usize,
    span_z: usize,
    bits: Vec<u64>,
    hash: OutlineEdgeSet,
}

impl OutlineEdgeDedup {
    fn new(blocks: &[GhostBlockData], capacity: usize) -> Self {
        let mut min_x = i64::MAX;
        let mut min_y = i64::MAX;
        let mut min_z = i64::MAX;
        let mut max_x = i64::MIN;
        let mut max_y = i64::MIN;
        let mut max_z = i64::MIN;
        for block in blocks {
            let x = block.world_x as i64;
            let y = block.world_y as i64;
            let z = block.world_z as i64;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            min_z = min_z.min(z);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            max_z = max_z.max(z);
        }
        let span_x = (max_x - min_x + 2).max(0) as u64;
        let span_y = (max_y - min_y + 2).max(0) as u64;
        let span_z = (max_z - min_z + 2).max(0) as u64;
        let product = span_x.saturating_mul(span_y).saturating_mul(span_z);
        const MAX_BITSET_CELLS: u64 = 8_000_000;
        if product > 0 && product <= MAX_BITSET_CELLS {
            let words = ((product * 3) + 63) / 64;
            Self {
                min_x,
                min_y,
                min_z,
                span_x: span_x as usize,
                span_y: span_y as usize,
                span_z: span_z as usize,
                bits: vec![0u64; words as usize],
                hash: HashSet::default(),
            }
        } else {
            Self {
                min_x: 0,
                min_y: 0,
                min_z: 0,
                span_x: 0,
                span_y: 0,
                span_z: 0,
                bits: Vec::new(),
                hash: HashSet::with_capacity_and_hasher(capacity, Default::default()),
            }
        }
    }

    #[inline]
    fn mark(&mut self, key: OutlineEdgeKey) -> bool {
        if !self.bits.is_empty() {
            let dx = (key.x as i64 - self.min_x) as usize;
            let dy = (key.y as i64 - self.min_y) as usize;
            let dz = (key.z as i64 - self.min_z) as usize;
            let plane = self.span_x * self.span_y * self.span_z;
            let index = (key.axis as usize) * plane + (dx * self.span_y + dy) * self.span_z + dz;
            let word = index >> 6;
            let mask = 1u64 << (index & 63);
            if let Some(slot) = self.bits.get_mut(word) {
                if *slot & mask != 0 {
                    return false;
                }
                *slot |= mask;
                return true;
            }
        }
        self.hash.insert(key)
    }
}

pub fn unplaced_block_outline_lines(
    blocks: &[GhostBlockData],
    max_lines: usize,
) -> Vec<mod_api::WorldLine> {
    block_outline_lines(blocks, max_lines, false)
}

/// Build thin block-edge lines for `blocks`.
///
/// With `include_placed == false` only unplaced ghost blocks are outlined
/// (the classic small-placement overlay). With `true` every non-air block is
/// outlined, used for huge placements drawn inside chunk section meshes where
/// per-block ghost models do not exist.
pub fn block_outline_lines(
    blocks: &[GhostBlockData],
    max_lines: usize,
    include_placed: bool,
) -> Vec<mod_api::WorldLine> {
    use mod_api::{WorldDepth, WorldLine};

    if max_lines == 0 || blocks.is_empty() {
        return Vec::new();
    }
    let capacity = max_lines
        .min(blocks.len().saturating_mul(12))
        .min(65_536);
    let mut lines: Vec<WorldLine> = Vec::with_capacity(capacity);
    let mut seen = OutlineEdgeDedup::new(blocks, capacity);
    let width = if include_placed {
        SCHEMATIC_OUTLINE_WIDTH
    } else {
        BLOCK_OUTLINE_WIDTH
    };
    let push_edge = |seen: &mut OutlineEdgeDedup,
                         lines: &mut Vec<WorldLine>,
                         key: OutlineEdgeKey,
                         from: [f64; 3],
                         to: [f64; 3],
                         color: u32|
     -> bool {
        if lines.len() >= max_lines {
            return false;
        }
        if !seen.mark(key) {
            return true;
        }
        lines.push(WorldLine::new(
            from,
            to,
            color,
            width,
            WorldDepth::Tested,
        ));
        true
    };

    'blocks: for block in blocks {
        let is_air = block.state_string.as_ref() == "minecraft:air"
            || block.state_string.starts_with("minecraft:air[");
        if is_air || (!include_placed && !is_unplaced_ghost(block)) {
            continue;
        }
        let opacity = ((block.color >> 24) & 0xFF) as u8;
        // Status colours only when comparison highlighting is on (plus the
        // always-highlighted Match blocks); Compare: off gets the neutral
        // schematic outline colour instead of the scanner's Missing status.
        let outline_status = if matches!(block.status, Some(CellStatus::Match)) || block.color_by_status {
            block.status
        } else {
            None
        };
        let color = block_outline_color(outline_status, opacity, include_placed);
        let (x, y, z) = (block.world_x, block.world_y, block.world_z);
        let (fx, fy, fz) = (x as f64, y as f64, z as f64);

        for dy in [0i32, 1] {
            for dz in [0i32, 1] {
                let yy = fy + dy as f64;
                let zz = fz + dz as f64;
                if !push_edge(
                    &mut seen,
                    &mut lines,
                    OutlineEdgeKey { axis: 0, x, y: y + dy, z: z + dz },
                    [fx, yy, zz],
                    [fx + 1.0, yy, zz],
                    color,
                ) {
                    break 'blocks;
                }
            }
        }
        for dx in [0i32, 1] {
            for dz in [0i32, 1] {
                let xx = fx + dx as f64;
                let zz = fz + dz as f64;
                if !push_edge(
                    &mut seen,
                    &mut lines,
                    OutlineEdgeKey { axis: 1, x: x + dx, y, z: z + dz },
                    [xx, fy, zz],
                    [xx, fy + 1.0, zz],
                    color,
                ) {
                    break 'blocks;
                }
            }
        }
        for dx in [0i32, 1] {
            for dy in [0i32, 1] {
                let xx = fx + dx as f64;
                let yy = fy + dy as f64;
                if !push_edge(
                    &mut seen,
                    &mut lines,
                    OutlineEdgeKey { axis: 2, x: x + dx, y: y + dy, z },
                    [xx, yy, fz],
                    [xx, yy, fz + 1.0],
                    color,
                ) {
                    break 'blocks;
                }
            }
        }
    }

    lines
}

/// Собрать ghost-блоки одного размещения с учётом стиля, режима сравнения
/// и фильтра слоёв. Маркеры начала/контура рисуются отдельно линиями.
pub fn collect_placement_blocks(
    placement: &Placement,
    scan_cells: Option<&[ScannedCell]>,
    camera: [f64; 3],
    view_distance: f64,
    player_world_y: Option<i32>,
) -> Vec<GhostBlockData> {
    let mut blocks = Vec::new();
    if !placement.visible {
        return blocks;
    }
    let opacity = placement.opacity;

    match placement.render_style {
        RenderStyle::OriginMarker | RenderStyle::RegionOutline => return blocks,
        _ => {}
    }

    if opacity == 0 {
        return blocks;
    }

    // Кэш сравнения теперь используется и при Compare: off — чтобы не прятать
    // установленные блоки под призраком, даже когда цветовая подсветка выключена.
    let has_scan_data = scan_cells.is_some();
    let show_status = placement.comparison_mode != ComparisonMode::Off;
    let cells = scan_cells.unwrap_or(&[]);
    let default_color = default_ghost_color(opacity);

    for block in placement.iter_blocks(player_world_y) {
        let (wx, wy, wz) = (block.world.x, block.world.y, block.world.z);
        if !is_in_view(camera, wx, wy, wz, view_distance) {
            continue;
        }
        let status = if has_scan_data {
            status_at(cells, wx, wy, wz)
        } else {
            None
        };
        if show_status && has_scan_data {
            if matches!(placement.comparison_mode, ComparisonMode::OnHighlight)
                && !matches!(
                    status,
                    Some(CellStatus::Missing)
                        | Some(CellStatus::WrongBlock)
                        | Some(CellStatus::WrongState)
                )
            {
                continue;
            }
            match placement.render_style {
                RenderStyle::Missing => {
                    if status != Some(CellStatus::Missing) {
                        continue;
                    }
                }
                RenderStyle::WrongBlock => {
                    if !matches!(
                        status,
                        Some(CellStatus::WrongBlock) | Some(CellStatus::WrongState)
                    ) {
                        continue;
                    }
                }
                _ => {}
            }
        }
        let color = if show_status && has_scan_data {
            match status {
                Some(st) => st.color_with_alpha(opacity),
                None => default_color,
            }
        } else {
            default_color
        };
        blocks.push(
            GhostBlockData::new(
                wx,
                wy,
                wz,
                block.entry.state_string(),
                color,
            )
            // Статус храним всегда при наличии скана: Match рисуется плотной
            // зелёной подсветкой (виден ночью), остальные — по режиму сравнения.
            .with_status(if has_scan_data { status } else { None })
            .with_color_by_status(show_status),
        );
    }

    // Лишние реальные блоки внутри границ схемы (Extra) не рисуем призрачными
    // кубами: они просто находятся в зоне и не мешают, а полупрозрачные кубы
    // поверх реальных блоков давали z-fighting/артефакты. В отчёте verify они
    // по-прежнему учитываются.
    blocks
}

/// Быстрый сбор блоков размещения через пространственный индекс.
///
/// Опрашивает только ближайшие к камере секции и возвращает не более `limit`
/// ближайших блоков (с учётом стиля, режима сравнения и слоёв). Статусы
/// сравнения ищутся бинарным поиском в отсортированном `scan_cells` без
/// построения промежуточной карты на каждый кадр.
pub fn collect_placement_blocks_indexed(
    placement: &Placement,
    index: &PlacementRenderIndex,
    scan_cells: Option<&[ScannedCell]>,
    camera: [f64; 3],
    frustum: Option<&ViewFrustum>,
    view_distance: f64,
    player_world_y: Option<i32>,
    limit: usize,
) -> Vec<GhostBlockData> {
    if !placement.visible || limit == 0 {
        return Vec::new();
    }
    let opacity = placement.opacity;
    match placement.render_style {
        RenderStyle::OriginMarker | RenderStyle::RegionOutline => return Vec::new(),
        _ => {}
    }
    if opacity == 0 {
        return Vec::new();
    }

    let has_scan_data = scan_cells.is_some();
    let show_status = placement.comparison_mode != ComparisonMode::Off;
    let cells = scan_cells.unwrap_or(&[]);
    let default_color = default_ghost_color(opacity);
    let comparison_mode = placement.comparison_mode.clone();
    let render_style = placement.render_style.clone();
    let status_filter_active = show_status && has_scan_data;

    let candidates = index.collect_nearest(
        placement,
        camera,
        view_distance,
        player_world_y,
        limit,
        |wx, wy, wz, _state_id| {
            if let Some(frustum) = frustum {
                if !frustum.contains_block(wx, wy, wz) {
                    return None;
                }
            }
            let status = if has_scan_data {
                status_at(cells, wx, wy, wz)
            } else {
                None
            };
            if status_filter_active {
                if matches!(comparison_mode, ComparisonMode::OnHighlight)
                    && !matches!(
                        status,
                        Some(CellStatus::Missing)
                            | Some(CellStatus::WrongBlock)
                            | Some(CellStatus::WrongState)
                    )
                {
                    return None;
                }
                match render_style {
                    RenderStyle::Missing => {
                        if status != Some(CellStatus::Missing) {
                            return None;
                        }
                    }
                    RenderStyle::WrongBlock => {
                        if !matches!(
                            status,
                            Some(CellStatus::WrongBlock) | Some(CellStatus::WrongState)
                        ) {
                            return None;
                        }
                    }
                    _ => {}
                }
            }
            Some(status)
        },
    );

    let mut blocks = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let status = candidate.meta;
        let color = if status_filter_active {
            match status {
                Some(st) => st.color_with_alpha(opacity),
                None => default_color,
            }
        } else {
            default_color
        };
        blocks.push(
            GhostBlockData::new(
                candidate.x,
                candidate.y,
                candidate.z,
                index.states[candidate.state_id as usize].clone(),
                color,
            )
            .with_status(if has_scan_data { status } else { None })
            .with_color_by_status(show_status),
        );
    }
    blocks
}

impl Default for GhostRendererState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::litematic::Schematic;
    use crate::schematic::palette::{Palette, PaletteEntry};
    use crate::schematic::region::RegionInfo;

    fn render_test_placement(
        size: [i32; 3],
        ids: &[u32],
    ) -> Placement {
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:dirt".into(), vec![]));
        let region = RegionInfo::from_ids(
            "Main".into(),
            LocalBlockPos::new(0, 0, 0),
            LocalBlockPos::new(size[0], size[1], size[2]),
            palette,
            ids,
        )
        .unwrap();
        let schematic = Arc::new(Schematic::from_regions("Test", vec![region]));
        Placement::new(schematic, LocalBlockPos::new(0, 64, 0))
    }

    #[test]
    fn render_index_cache_rebuilds_after_edit_and_prunes() {
        let mut placement = render_test_placement([2, 1, 1], &[1, 1]);
        let mut state = GhostRendererState::new();
        {
            let index = state.ensure_render_index(&placement);
            assert_eq!(index.block_count, 2);
            assert_eq!(index.states.len(), 1);
            assert_eq!(&*index.states[0], "minecraft:stone");
        }
        // In-place schematic edit must invalidate the cached index.
        let schematic = Arc::make_mut(&mut placement.schematic);
        crate::editor::operations::set_block(
            schematic,
            0,
            0,
            0,
            PaletteEntry::new("minecraft:dirt".into(), vec![]),
        )
        .unwrap();
        {
            let index = state.ensure_render_index(&placement);
            assert_eq!(index.block_count, 2);
            assert!(index.states.iter().any(|s| s.as_ref() == "minecraft:dirt"));
            assert!(index.states.iter().any(|s| s.as_ref() == "minecraft:stone"));
        }
        let mut active = HashSet::new();
        active.insert(placement.id);
        state.retain_render_indices(&active);
        assert!(state.render_indices.contains_key(&placement.id));
        state.retain_render_indices(&HashSet::new());
        assert!(state.render_indices.is_empty());
        let _ = state.ensure_render_index(&placement);
        state.remove_render_index(&placement.id);
        assert!(state.render_indices.is_empty());
    }

    #[test]
    fn indexed_collection_matches_linear_collection() {
        let mut placement = render_test_placement([4, 1, 4], &[
            1, 1, 0, 1, //
            1, 0, 2, 1, //
            0, 1, 1, 2, //
            1, 2, 1, 0,
        ]);
        let index = PlacementRenderIndex::build(&placement);
        // Sorted scan cells covering every expected block with mixed statuses.
        let mut cells = Vec::new();
        for z in 0..4 {
            for x in 0..4 {
                let id = [1u32, 1, 0, 1, 1, 0, 2, 1, 0, 1, 1, 2, 1, 2, 1, 0][(z * 4 + x) as usize];
                if id == 0 {
                    continue;
                }
                let status = match (x + z * 4) % 5 {
                    0 => CellStatus::Match,
                    1 => CellStatus::Missing,
                    2 => CellStatus::WrongBlock,
                    3 => CellStatus::WrongState,
                    _ => CellStatus::Match,
                };
                cells.push(ScannedCell {
                    world: LocalBlockPos::new(x, 64, z),
                    schematic: LocalBlockPos::new(x, 0, z),
                    status,
                });
            }
        }
        cells.sort_unstable_by_key(|c| (c.world.x, c.world.y, c.world.z));
        let camera = [2.0, 65.0, 2.0];

        for (mode, style) in [
            (ComparisonMode::Off, RenderStyle::All),
            (ComparisonMode::On, RenderStyle::All),
            (ComparisonMode::OnHighlight, RenderStyle::All),
            (ComparisonMode::On, RenderStyle::Missing),
            (ComparisonMode::OnHighlight, RenderStyle::WrongBlock),
        ] {
            placement.comparison_mode = mode.clone();
            placement.render_style = style.clone();
            let mut linear = collect_placement_blocks(
                &placement,
                Some(&cells),
                camera,
                100.0,
                Some(64),
            );
            let mut indexed = collect_placement_blocks_indexed(
                &placement,
                &index,
                Some(&cells),
                camera,
                None,
                100.0,
                Some(64),
                1000,
            );
            let key = |b: &GhostBlockData| {
                (
                    b.world_x,
                    b.world_y,
                    b.world_z,
                    b.state_string.to_string(),
                    b.color,
                    b.status.map(|s| s.as_str()),
                    b.color_by_status,
                )
            };
            linear.sort_by_key(key);
            indexed.sort_by_key(key);
            let linear_keys: Vec<_> = linear.iter().map(key).collect();
            let indexed_keys: Vec<_> = indexed.iter().map(key).collect();
            assert_eq!(linear_keys, indexed_keys, "{mode:?} {style:?}");
            assert_eq!(linear.len(), indexed.len());
        }

        // Limit applies after filtering, nearest first.
        let limited = collect_placement_blocks_indexed(
            &placement,
            &index,
            Some(&cells),
            camera,
            None,
            100.0,
            Some(64),
            3,
        );
        assert_eq!(limited.len(), 3);
    }

    #[test]
    fn box_lines_has_twelve_edges() {
        let lines = box_lines([0.0, 0.0, 0.0], [1.0, 2.0, 3.0], 0xFFFFFFFF, 2.0);
        assert_eq!(lines.len(), 12);
        assert!(lines.iter().all(|l| l.width == 2.0 && l.color == 0xFFFFFFFF));
    }

    #[test]
    fn unplaced_outline_only_for_unplaced_blocks() {
        let missing = GhostBlockData::new(0, 0, 0, "minecraft:stone", 0xAAFF3333)
            .with_status(Some(CellStatus::Missing));
        let matched = GhostBlockData::new(0, 1, 0, "minecraft:stone", 0xAA33DD33)
            .with_status(Some(CellStatus::Match));
        let plain = GhostBlockData::new(0, 2, 0, "minecraft:stone", 0xAA40C040);
        let air_marker = GhostBlockData::new(0, 3, 0, "minecraft:air", 0xAAAAAAAA)
            .with_status(Some(CellStatus::Extra));

        assert!(is_unplaced_ghost(&missing));
        assert!(!is_unplaced_ghost(&matched));
        assert!(is_unplaced_ghost(&plain));
        assert!(!is_unplaced_ghost(&air_marker));

        let lines = unplaced_block_outline_lines(&[missing.clone(), matched, plain], 100);
        assert_eq!(lines.len(), 24);
        for line in &lines {
            assert_eq!(line.width, BLOCK_OUTLINE_WIDTH);
            assert_eq!(line.depth, mod_api::WorldDepth::Tested);
            let alpha = (line.color >> 24) & 0xFF;
            assert!(alpha > 0 && alpha < 128);
        }
    }

    #[test]
    fn unplaced_outline_dedupes_shared_edges_and_respects_budget() {
        let a = GhostBlockData::new(0, 0, 0, "minecraft:stone", 0xAAFF3333)
            .with_status(Some(CellStatus::Missing));
        let b = GhostBlockData::new(1, 0, 0, "minecraft:stone", 0xAAFF3333)
            .with_status(Some(CellStatus::Missing));
        // 12 + 12 рёбер минус 4 общих на смежной грани.
        assert_eq!(unplaced_block_outline_lines(&[a.clone(), b], 1000).len(), 20);
        assert_eq!(unplaced_block_outline_lines(&[a.clone()], 5).len(), 5);
        assert!(unplaced_block_outline_lines(&[a], 0).is_empty());
    }

    #[test]
    fn schematic_outline_covers_placed_blocks_for_huge_sections() {
        let matched = GhostBlockData::new(0, 0, 0, "minecraft:stone", 0xAA33DD33)
            .with_status(Some(CellStatus::Match));
        let missing = GhostBlockData::new(1, 0, 0, "minecraft:stone", 0xAAFF3333)
            .with_status(Some(CellStatus::Missing));
        let air_marker = GhostBlockData::new(0, 1, 0, "minecraft:air", 0xAAAAAAAA)
            .with_status(Some(CellStatus::Extra));
        let blocks = [matched, missing, air_marker];
        // Only unplaced blocks by default.
        assert_eq!(unplaced_block_outline_lines(&blocks, 1000).len(), 12);
        // Huge section-mesh placements outline every non-air schematic block.
        let lines = block_outline_lines(&blocks, 1000, true);
        assert_eq!(lines.len(), 20, "two adjacent cubes share one face");
        for line in &lines {
            assert_eq!(line.width, SCHEMATIC_OUTLINE_WIDTH);
            assert_eq!(line.depth, mod_api::WorldDepth::Tested);
            let alpha = (line.color >> 24) & 0xFF;
            assert!((120..=180).contains(&alpha), "alpha {alpha}");
        }
        // A small line budget truncates without panicking.
        assert_eq!(block_outline_lines(&blocks, 7, true).len(), 7);
        assert!(block_outline_lines(&blocks, 0, true).is_empty());
    }

    #[test]
    fn build_cube_returns_6_faces() {
        let quads = build_cube_quads(0, 0, 0, 0x8040C040);
        assert_eq!(quads.len(), 6);
        for q in &quads {
            assert_eq!(q.depth, mod_api::WorldDepth::Tested);
        }
    }

    #[test]
    fn is_in_view_close() {
        let cam: [f64; 3] = [0.0, 0.0, 0.0];
        assert!(is_in_view(cam, 0, 0, 0, 64.0));
    }

    #[test]
    fn is_in_view_far() {
        let cam: [f64; 3] = [0.0, 0.0, 0.0];
        assert!(!is_in_view(cam, 100, 0, 0, 64.0));
    }
}
