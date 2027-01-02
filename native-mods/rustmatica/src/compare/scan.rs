//! Сканирование размещения и сравнение с блоками мира.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use mod_api::{BlockState, ClientHost, LevelRef};

use uuid::Uuid;

use crate::placement::placement::Placement;
use crate::placement::placement::{BlockIterStep, PlacementBlockIter};
use crate::schematic::palette::PaletteEntry;
use crate::schematic::transform::{LocalBlockPos, SchematicTransform};

use super::block_state::{BlockStateSnapshot, CellStatus};

/// Максимальный объём области (в блоках) для поиска лишних блоков.
pub const MAX_EXTRA_SCAN_VOLUME: usize = 1_000_000;

/// Результат сканирования одного чанка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkScanResult {
    /// Координаты чанка (block x, block z).
    pub chunk_x: i32,
    pub chunk_z: i32,
    /// Количество совпавших блоков.
    pub matches: usize,
    /// Количество отсутствующих.
    pub missing: usize,
    /// Количество неправильных блоков.
    pub wrong_blocks: usize,
    /// Количество неправильных свойств.
    pub wrong_states: usize,
    /// Количество лишних блоков.
    pub extras: usize,
}

impl ChunkScanResult {
    /// Общее количество проверенных блоков.
    pub fn total_checked(&self) -> usize {
        self.matches + self.missing + self.wrong_blocks + self.wrong_states + self.extras
    }
}

/// Результат проверки одной клетки (для подсветки/отчёта).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedCell {
    /// Мировая позиция.
    pub world: LocalBlockPos,
    /// Позиция в схеме.
    pub schematic: LocalBlockPos,
    /// Статус.
    pub status: CellStatus,
}

/// Провайдер блоков мира для сравнения (чистый интерфейс, без зависимости от API).
pub trait WorldDataProvider {
    /// Блок в позиции (id и свойства); `None` если не загружен/недоступен.
    fn get_block(&self, x: i32, y: i32, z: i32) -> Option<(String, Vec<(String, String)>)>;
    /// Загружен ли чанк.
    fn is_chunk_loaded(&self, chunk_x: i32, chunk_z: i32) -> bool;
    /// Минимальная Y мира.
    fn min_y(&self) -> i32;
    /// Высота мира (количество блоков по Y).
    fn height(&self) -> i32;

    /// Максимальная Y мира.
    fn max_y(&self) -> i32 {
        self.min_y().saturating_add(self.height()).saturating_sub(1)
    }

    /// Снимок состояния блока (по умолчанию из `get_block`).
    fn get_state(&self, x: i32, y: i32, z: i32) -> Option<BlockStateSnapshot> {
        let (block_id, properties) = self.get_block(x, y, z)?;
        Some(BlockStateSnapshot::new(block_id, properties))
    }

    /// Сравнить ожидаемую запись палитры с блоком мира.
    /// `Missing` также возвращается для воздуха и незагруженных/недоступных позиций.
    fn compare_expected(
        &self,
        x: i32,
        y: i32,
        z: i32,
        expected: &PaletteEntry,
    ) -> CellStatus {
        match self.get_state(x, y, z) {
            Some(real) if !real.is_air() => BlockStateSnapshot::from_entry(expected)
                .compare_status(&real.block_id, &real.properties),
            _ => CellStatus::Missing,
        }
    }

    /// Есть ли в позиции не-воздушный реальный блок (для поиска лишних блоков).
    fn is_extra_block(&self, x: i32, y: i32, z: i32) -> bool {
        match self.get_block(x, y, z) {
            Some((block_id, _)) => !crate::schematic::palette::is_air_block(&block_id),
            None => false,
        }
    }
}

/// Провайдер мира через `ClientHost` (клиентский уровень).
pub struct HostWorldProvider<'a> {
    host: &'a dyn ClientHost,
    level: LevelRef,
    dimension: String,
    min_y: i32,
    height: i32,
    /// Резолвнутые handle ожидаемых состояний (ключ — адрес записи палитры).
    expected_states: RefCell<HashMap<usize, Option<BlockState>>>,
    /// Handle'ы воздушных состояний (air / cave_air / void_air).
    air_states: Vec<BlockState>,
    /// Кэш загруженности чанков (host-вызов на чанк, а не на блок).
    chunk_loaded: RefCell<HashMap<(i32, i32), bool>>,
}

impl<'a> HostWorldProvider<'a> {
    /// Создать провайдер для измерения `dimension`, если уровень доступен.
    pub fn new(host: &'a dyn ClientHost, dimension: &str) -> Option<Self> {
        let level = host.level(dimension)?;
        let (min_y, height) = level.height(host).unwrap_or((-64, 384));
        let air_states = ["minecraft:air", "minecraft:cave_air", "minecraft:void_air"]
            .iter()
            .filter_map(|name| host.block_state_id(name))
            .collect();
        Some(Self {
            host,
            level,
            dimension: dimension.to_string(),
            min_y,
            height,
            expected_states: RefCell::new(HashMap::new()),
            air_states,
            chunk_loaded: RefCell::new(HashMap::new()),
        })
    }

    /// Уровень, с которым работает провайдер.
    pub fn level(&self) -> LevelRef {
        self.level
    }

    /// Измерение.
    pub fn dimension(&self) -> &str {
        &self.dimension
    }
}

impl WorldDataProvider for HostWorldProvider<'_> {
    fn get_block(&self, x: i32, y: i32, z: i32) -> Option<(String, Vec<(String, String)>)> {
        let state = self.level.block_state(self.host, [x, y, z])?;
        let text = self.host.block_state_string(state)?;
        let entry = PaletteEntry::parse_state_string(&text)?;
        Some((entry.block_id, entry.properties))
    }

    fn is_chunk_loaded(&self, chunk_x: i32, chunk_z: i32) -> bool {
        if let Some(&loaded) = self.chunk_loaded.borrow().get(&(chunk_x, chunk_z)) {
            return loaded;
        }
        let loaded = self.level.is_loaded(
            self.host,
            [chunk_x.saturating_mul(16), self.min_y, chunk_z.saturating_mul(16)],
        );
        self.chunk_loaded
            .borrow_mut()
            .insert((chunk_x, chunk_z), loaded);
        loaded
    }

    fn compare_expected(
        &self,
        x: i32,
        y: i32,
        z: i32,
        expected: &PaletteEntry,
    ) -> CellStatus {
        let Some(real) = self.level.block_state(self.host, [x, y, z]) else {
            return CellStatus::Missing;
        };
        if self.air_states.iter().any(|&state| state == real) {
            return CellStatus::Missing;
        }
        let key = expected as *const PaletteEntry as usize;
        let expected_state = {
            let mut cache = self.expected_states.borrow_mut();
            if let Some(&cached) = cache.get(&key) {
                cached
            } else {
                let text = expected.state_string();
                let resolved = self.host.block_state_id(&text);
                cache.insert(key, resolved);
                resolved
            }
        };
        match expected_state {
            Some(expected_state) if expected_state == real => CellStatus::Match,
            Some(expected_state) if expected_state.block() == real.block() => {
                CellStatus::WrongState
            }
            Some(_) => CellStatus::WrongBlock,
            None => {
                let Some(text) = self.host.block_state_string(real) else {
                    return CellStatus::WrongBlock;
                };
                let Some(actual) = PaletteEntry::parse_state_string(&text) else {
                    return CellStatus::WrongBlock;
                };
                if actual.is_air() {
                    return CellStatus::Missing;
                }
                BlockStateSnapshot::from_entry(expected)
                    .compare_status(&actual.block_id, &actual.properties)
            }
        }
    }

    fn is_extra_block(&self, x: i32, y: i32, z: i32) -> bool {
        let Some(real) = self.level.block_state(self.host, [x, y, z]) else {
            return false;
        };
        !self.air_states.iter().any(|&state| state == real)
    }

    fn min_y(&self) -> i32 {
        self.min_y
    }

    fn height(&self) -> i32 {
        self.height
    }
}

/// Проверить размещение и вернуть агрегированные результаты по чанкам.
pub fn scan_placement(
    placement: &Placement,
    world: &dyn WorldDataProvider,
) -> Vec<ChunkScanResult> {
    let (results, _) = scan_placement_detailed(placement, world, None);
    results
}

/// Проверить размещение и вернуть результаты по чанкам и список клеток.
pub fn scan_placement_detailed(
    placement: &Placement,
    world: &dyn WorldDataProvider,
    player_world_y: Option<i32>,
) -> (Vec<ChunkScanResult>, Vec<ScannedCell>) {
    let chunks = scan_cells(placement, world, player_world_y);

    let mut per_chunk: BTreeMap<(i32, i32), ChunkScanResult> = BTreeMap::new();
    for cell in &chunks {
        let key = (cell.world.x >> 4, cell.world.z >> 4);
        let entry = per_chunk.entry(key).or_insert_with(|| ChunkScanResult {
            chunk_x: key.0,
            chunk_z: key.1,
            matches: 0,
            missing: 0,
            wrong_blocks: 0,
            wrong_states: 0,
            extras: 0,
        });
        match cell.status {
            CellStatus::Match => entry.matches += 1,
            CellStatus::Missing => entry.missing += 1,
            CellStatus::WrongBlock => entry.wrong_blocks += 1,
            CellStatus::WrongState => entry.wrong_states += 1,
            CellStatus::Extra => entry.extras += 1,
            CellStatus::Unknown => {}
        }
    }
    (per_chunk.into_values().collect(), chunks)
}

/// Проверить блоки размещения в мире; вернуть статусы для каждой клетки.
pub fn scan_cells(
    placement: &Placement,
    world: &dyn WorldDataProvider,
    player_world_y: Option<i32>,
) -> Vec<ScannedCell> {
    let mut cells = Vec::new();
    if placement.schematic.regions.is_empty() {
        return cells;
    }
    let world_min_y = world.min_y();
    let world_max_y = world.max_y();

    // Ожидаемые (не воздушные) блоки схемы.
    for block in placement.iter_blocks(player_world_y) {
        let wx = block.world.x;
        let wy = block.world.y;
        let wz = block.world.z;
        if !world.is_chunk_loaded(wx >> 4, wz >> 4) {
            continue;
        }
        if wy < world_min_y || wy > world_max_y {
            cells.push(ScannedCell {
                world: block.world,
                schematic: block.schematic,
                status: CellStatus::Missing,
            });
            continue;
        }
        let status = world.compare_expected(wx, wy, wz, block.entry);
        cells.push(ScannedCell {
            world: block.world,
            schematic: block.schematic,
            status,
        });
    }

    // Лишние блоки внутри границ схемы (где в схеме воздух).
    if let Some((min_x, min_y, min_z, max_x, max_y, max_z)) = placement.world_bounds() {
        let volume = (max_x as i64 - min_x as i64 + 1)
            .max(0)
            .saturating_mul((max_y as i64 - min_y as i64 + 1).max(0))
            .saturating_mul((max_z as i64 - min_z as i64 + 1).max(0));
        if volume <= MAX_EXTRA_SCAN_VOLUME as i64 {
            for wy in min_y.max(world_min_y)..=max_y.min(world_max_y) {
                for wz in min_z..=max_z {
                    for wx in min_x..=max_x {
                        let Some((sx, sy, sz)) = placement.world_to_schematic(wx, wy, wz) else {
                            continue;
                        };
                        let Some(region) = placement.schematic.region_at(sx, sy, sz) else {
                            continue;
                        };
                        let layer = placement.layer_of_schematic_y(sy);
                        if !placement.layer_matches(layer, player_world_y) {
                            continue;
                        }
                        let expected_id = region.palette_id_at(sx, sy, sz).unwrap_or(0);
                        let expected_entry = region.palette.get(expected_id);
                        let expected_is_air = expected_entry.map(|e| e.is_air()).unwrap_or(true);
                        if !expected_is_air {
                            continue;
                        }
                        if !world.is_chunk_loaded(wx >> 4, wz >> 4) {
                            continue;
                        }
                        if world.is_extra_block(wx, wy, wz) {
                            cells.push(ScannedCell {
                                world: LocalBlockPos::new(wx, wy, wz),
                                schematic: LocalBlockPos::new(sx, sy, sz),
                                status: CellStatus::Extra,
                            });
                        }
                    }
                }
            }
        }
    }

    cells.sort_unstable_by_key(|c| (c.world.x, c.world.y, c.world.z));
    cells
}

/// Найти статус клетки в отсортированном списке `scan_cells`.
pub fn status_at(cells: &[ScannedCell], x: i32, y: i32, z: i32) -> Option<CellStatus> {
    cells
        .binary_search_by(|cell| {
            (cell.world.x, cell.world.y, cell.world.z).cmp(&(x, y, z))
        })
        .ok()
        .map(|index| cells[index].status)
}

/// Cheap fingerprint of a sorted scan's positions and statuses. Re-verification
/// with unchanged results keeps the same fingerprint, so cached render meshes
/// do not rebuild after every periodic auto-verify.
pub fn cells_fingerprint(cells: &[ScannedCell]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for cell in cells {
        for byte in cell.world.x.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
        for byte in cell.world.y.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
        for byte in cell.world.z.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
        let status = match cell.status {
            CellStatus::Match => 1,
            CellStatus::Missing => 2,
            CellStatus::WrongBlock => 3,
            CellStatus::WrongState => 4,
            CellStatus::Extra => 5,
            CellStatus::Unknown => 6,
        };
        hash ^= status;
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

/// План обхода области поиска лишних блоков (линейный индекс по сетке).
#[derive(Clone, Copy, Debug)]
struct ExtraScanPlan {
    min_x: i32,
    y_min: i32,
    min_z: i32,
    dx: u64,
    dz: u64,
    total: u64,
    inverse: SchematicTransform,
    origin: LocalBlockPos,
    layer_min_sy: i32,
    layer_max_sy: i32,
}

/// Пошаговое (инкрементальное) сканирование размещения для авто-проверки.
///
/// Работает порциями по бюджету сырых клеток, поэтому огромные схемы не
/// вызывают длинных пауз в игровом потоке. После завершения результат
/// идентичен [`scan_placement_detailed`].
pub struct ScanProgress {
    placement: Placement,
    player_world_y: Option<i32>,
    world_min_y: i32,
    world_max_y: i32,
    region_index: usize,
    index: usize,
    expected_done: bool,
    extra_plan: Option<ExtraScanPlan>,
    extra_index: u64,
    cells: Vec<ScannedCell>,
    chunks: BTreeMap<(i32, i32), ChunkScanResult>,
    done: bool,
}

impl ScanProgress {
    /// Начать сканирование размещения (снимок размещения хранится внутри).
    pub fn new(
        placement: Placement,
        world: &dyn WorldDataProvider,
        player_world_y: Option<i32>,
    ) -> Self {
        Self {
            placement,
            player_world_y,
            world_min_y: world.min_y(),
            world_max_y: world.max_y(),
            region_index: 0,
            index: 0,
            expected_done: false,
            extra_plan: None,
            extra_index: 0,
            cells: Vec::new(),
            chunks: BTreeMap::new(),
            done: false,
        }
    }

    /// ID сканируемого размещения.
    pub fn placement_id(&self) -> Uuid {
        self.placement.id
    }

    /// Завершено ли сканирование.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Сколько клеток уже накоплено (для прогресса/тестов).
    pub fn scanned_cells(&self) -> usize {
        self.cells.len()
    }

    fn mark_done(&mut self) {
        self.cells
            .sort_unstable_by_key(|c| (c.world.x, c.world.y, c.world.z));
        self.extra_plan = None;
        self.done = true;
    }

    /// Продолжить сканирование, потратив не более `cell_budget` сырых клеток.
    /// Возвращает `true`, когда сканирование полностью завершено.
    pub fn advance(&mut self, world: &dyn WorldDataProvider, cell_budget: usize) -> bool {
        if self.done {
            return true;
        }
        let mut remaining = cell_budget.max(1);

        // Фаза 1: ожидаемые (не воздушные) блоки схемы.
        if !self.expected_done {
            let mut iter = PlacementBlockIter::from_cursor(
                &self.placement,
                self.player_world_y,
                self.region_index,
                self.index,
            );
            while remaining > 0 && !self.expected_done {
                match iter.step_budgeted(&mut remaining) {
                    BlockIterStep::Block(block) => {
                        let wx = block.world.x;
                        let wy = block.world.y;
                        let wz = block.world.z;
                        if !world.is_chunk_loaded(wx >> 4, wz >> 4) {
                            continue;
                        }
                        if wy < self.world_min_y || wy > self.world_max_y {
                            push_scanned_cell(
                                &mut self.cells,
                                &mut self.chunks,
                                block.world,
                                block.schematic,
                                CellStatus::Missing,
                            );
                            continue;
                        }
                        let status = world.compare_expected(wx, wy, wz, block.entry);
                        push_scanned_cell(
                            &mut self.cells,
                            &mut self.chunks,
                            block.world,
                            block.schematic,
                            status,
                        );
                    }
                    BlockIterStep::Pending => break,
                    BlockIterStep::Done => {
                        self.expected_done = true;
                    }
                }
            }
            let (region_index, index) = iter.cursor();
            self.region_index = region_index;
            self.index = index;
            if !self.expected_done {
                return false;
            }
            self.extra_plan = build_extra_scan_plan(
                &self.placement,
                self.world_min_y,
                self.world_max_y,
                self.player_world_y,
            );
            self.extra_index = 0;
        }

        // Фаза 2: лишние блоки внутри границ схемы (где в схеме воздух).
        if let Some(plan) = self.extra_plan {
            while remaining > 0 && self.extra_index < plan.total {
                let idx = self.extra_index;
                self.extra_index += 1;
                remaining -= 1;
                let wx = plan.min_x + (idx % plan.dx) as i32;
                let rest = idx / plan.dx;
                let wz = plan.min_z + (rest % plan.dz) as i32;
                let wy = plan.y_min + (rest / plan.dz) as i32;
                let (Some(dx), Some(dy), Some(dz)) = (
                    wx.checked_sub(plan.origin.x),
                    wy.checked_sub(plan.origin.y),
                    wz.checked_sub(plan.origin.z),
                ) else {
                    continue;
                };
                let local = plan.inverse.transform(LocalBlockPos::new(dx, dy, dz));
                let (sx, sy, sz) = (local.x, local.y, local.z);
                if sy < plan.layer_min_sy || sy > plan.layer_max_sy {
                    continue;
                }
                let Some(region) = self.placement.schematic.region_at(sx, sy, sz) else {
                    continue;
                };
                let expected_id = region.palette_id_at(sx, sy, sz).unwrap_or(0);
                let expected_entry = region.palette.get(expected_id);
                let expected_is_air = expected_entry.map(|e| e.is_air()).unwrap_or(true);
                if !expected_is_air {
                    continue;
                }
                if !world.is_chunk_loaded(wx >> 4, wz >> 4) {
                    continue;
                }
                if world.is_extra_block(wx, wy, wz) {
                    push_scanned_cell(
                        &mut self.cells,
                        &mut self.chunks,
                        LocalBlockPos::new(wx, wy, wz),
                        LocalBlockPos::new(sx, sy, sz),
                        CellStatus::Extra,
                    );
                }
            }
            if self.extra_index < plan.total {
                return false;
            }
        }
        self.mark_done();
        true
    }

    /// Завершить и вернуть результаты в формате [`scan_placement_detailed`].
    pub fn into_result(mut self) -> (Vec<ChunkScanResult>, Vec<ScannedCell>) {
        if !self.done {
            self.mark_done();
        }
        (self.chunks.into_values().collect(), self.cells)
    }
}

fn push_scanned_cell(
    cells: &mut Vec<ScannedCell>,
    chunks: &mut BTreeMap<(i32, i32), ChunkScanResult>,
    world: LocalBlockPos,
    schematic: LocalBlockPos,
    status: CellStatus,
) {
    let key = (world.x >> 4, world.z >> 4);
    let entry = chunks.entry(key).or_insert_with(|| ChunkScanResult {
        chunk_x: key.0,
        chunk_z: key.1,
        matches: 0,
        missing: 0,
        wrong_blocks: 0,
        wrong_states: 0,
        extras: 0,
    });
    match status {
        CellStatus::Match => entry.matches += 1,
        CellStatus::Missing => entry.missing += 1,
        CellStatus::WrongBlock => entry.wrong_blocks += 1,
        CellStatus::WrongState => entry.wrong_states += 1,
        CellStatus::Extra => entry.extras += 1,
        CellStatus::Unknown => {}
    }
    cells.push(ScannedCell {
        world,
        schematic,
        status,
    });
}

fn build_extra_scan_plan(
    placement: &Placement,
    world_min_y: i32,
    world_max_y: i32,
    player_world_y: Option<i32>,
) -> Option<ExtraScanPlan> {
    let (min_x, min_y, min_z, max_x, max_y, max_z) = placement.world_bounds()?;
    let volume = (max_x as i64 - min_x as i64 + 1)
        .max(0)
        .saturating_mul((max_y as i64 - min_y as i64 + 1).max(0))
        .saturating_mul((max_z as i64 - min_z as i64 + 1).max(0));
    if volume > MAX_EXTRA_SCAN_VOLUME as i64 {
        return None;
    }
    let y_min = min_y.max(world_min_y);
    let y_max = max_y.min(world_max_y);
    if y_min > y_max {
        return None;
    }
    let dx = (max_x as i64 - min_x as i64 + 1).max(0) as u64;
    let dy = (y_max as i64 - y_min as i64 + 1).max(0) as u64;
    let dz = (max_z as i64 - min_z as i64 + 1).max(0) as u64;
    let total = dx.saturating_mul(dy).saturating_mul(dz);
    if total == 0 {
        return None;
    }
    let min_schematic_y = placement
        .schematic
        .bounds()
        .map(|b| b.1)
        .unwrap_or(0);
    let (layer_min_sy, layer_max_sy) =
        placement.schematic_y_range(player_world_y, min_schematic_y);
    Some(ExtraScanPlan {
        min_x,
        y_min,
        min_z,
        dx,
        dz,
        total,
        inverse: placement.transform().inverse(),
        origin: placement.origin,
        layer_min_sy,
        layer_max_sy,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::placement::{ComparisonMode, Placement};
    use crate::schematic::palette::{Palette, PaletteEntry};
    use crate::schematic::region::RegionInfo;
    use crate::schematic::litematic::Schematic;
    use std::collections::HashMap;
    use std::sync::Arc;

    struct FakeWorld {
        blocks: HashMap<(i32, i32, i32), (String, Vec<(String, String)>)>,
        loaded: bool,
        min_y: i32,
        height: i32,
    }

    impl FakeWorld {
        fn new() -> Self {
            Self {
                blocks: HashMap::new(),
                loaded: true,
                min_y: -64,
                height: 384,
            }
        }
        fn set(&mut self, x: i32, y: i32, z: i32, state: &str) {
            let entry = PaletteEntry::parse_state_string(state).unwrap();
            self.blocks.insert((x, y, z), (entry.block_id, entry.properties));
        }
    }

    impl WorldDataProvider for FakeWorld {
        fn get_block(&self, x: i32, y: i32, z: i32) -> Option<(String, Vec<(String, String)>)> {
            if !self.loaded {
                return None;
            }
            self.blocks.get(&(x, y, z)).cloned()
        }
        fn is_chunk_loaded(&self, _chunk_x: i32, _chunk_z: i32) -> bool {
            self.loaded
        }
        fn min_y(&self) -> i32 {
            self.min_y
        }
        fn height(&self) -> i32 {
            self.height
        }
    }

    fn placement() -> Placement {
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        palette.add(PaletteEntry::new(
            "minecraft:oak_stairs".into(),
            vec![
                ("facing".into(), "east".into()),
                ("half".into(), "bottom".into()),
            ],
        ));
        // 2x1x2 region
        let size = LocalBlockPos::new(2, 1, 2);
        // (0,0,0)=air, (1,0,0)=stone, (0,0,1)=stairs, (1,0,1)=stone
        let ids = vec![0u32, 1, 2, 1];
        let region = RegionInfo::from_ids(
            "Main".into(),
            LocalBlockPos::new(0, 0, 0),
            size,
            palette,
            &ids,
        )
        .unwrap();
        let schematic = Arc::new(Schematic::from_regions("Test", vec![region]));
        Placement::new(schematic, LocalBlockPos::new(0, 64, 0))
    }

    #[test]
    fn counts_match_missing_wrong_block_wrong_state_and_extras() {
        let p = placement();
        let mut world = FakeWorld::new();
        // (1,64,0) expected stone -> stone (Match)
        world.set(1, 64, 0, "minecraft:stone");
        // (0,64,1) expected stairs[east,bottom] -> stairs[west,bottom] (WrongState)
        world.set(0, 64, 1, "minecraft:oak_stairs[facing=west,half=bottom]");
        // (1,64,1) expected stone -> dirt (WrongBlock)
        world.set(1, 64, 1, "minecraft:dirt");
        // (0,64,0) expected air -> extra glass (Extra)
        world.set(0, 64, 0, "minecraft:glass");
        // (5,64,5) missing expected? add a second region? Instead remove match to test missing separately.
        let (chunks, cells) = scan_placement_detailed(&p, &world, Some(64));
        assert_eq!(chunks.len(), 1);
        let c = &chunks[0];
        assert_eq!(c.chunk_x, 0);
        assert_eq!(c.chunk_z, 0);
        assert_eq!(c.matches, 1);
        assert_eq!(c.wrong_states, 1);
        assert_eq!(c.wrong_blocks, 1);
        assert_eq!(c.extras, 1);
        assert_eq!(c.missing, 0);
        assert_eq!(cells.len(), 4);
        assert!(cells
            .iter()
            .any(|c| c.status == CellStatus::Extra && c.world == LocalBlockPos::new(0, 64, 0)));
    }

    #[test]
    fn scan_progress_matches_synchronous_scan_with_tiny_budgets() {
        let p = placement();
        let mut world = FakeWorld::new();
        world.set(1, 64, 0, "minecraft:stone");
        world.set(0, 64, 1, "minecraft:oak_stairs[facing=west,half=bottom]");
        world.set(1, 64, 1, "minecraft:dirt");
        world.set(0, 64, 0, "minecraft:glass");
        let (expected_chunks, expected_cells) = scan_placement_detailed(&p, &world, Some(64));
        assert!(expected_cells.len() >= 4);

        for budget in [1usize, 2, 3, 5, 64] {
            let mut progress = ScanProgress::new(p.clone(), &world, Some(64));
            let mut steps = 0usize;
            let mut saw_partial = false;
            loop {
                let done = progress.advance(&world, budget);
                steps += 1;
                if done {
                    assert!(progress.is_done());
                    break;
                }
                if progress.scanned_cells() > 0 || steps > 1 {
                    saw_partial = true;
                }
                assert!(steps < 10_000, "budget {budget} did not finish");
            }
            if budget < 64 {
                assert!(steps > 1 && saw_partial);
            }
            let (chunks, cells) = progress.into_result();
            assert_eq!(chunks, expected_chunks, "budget {budget}");
            assert_eq!(cells, expected_cells, "budget {budget}");
        }
    }

    #[test]
    fn scan_progress_handles_large_sparse_regions_incrementally() {
        // Sparse region: mostly air, so the raw-cell budget must advance
        // through air cells without blocking on the whole volume at once.
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        let mut ids = vec![0u32; 16 * 4 * 16];
        ids[0] = 1;
        ids[16 * 4 * 16 - 1] = 1;
        let region = RegionInfo::from_ids(
            "Sparse".into(),
            LocalBlockPos::new(0, 0, 0),
            LocalBlockPos::new(16, 4, 16),
            palette,
            &ids,
        )
        .unwrap();
        let schematic = Arc::new(Schematic::from_regions("Sparse", vec![region]));
        let p = Placement::new(schematic, LocalBlockPos::new(0, 64, 0));
        let world = FakeWorld::new();
        let (expected_chunks, expected_cells) = scan_placement_detailed(&p, &world, Some(64));

        let mut progress = ScanProgress::new(p.clone(), &world, Some(64));
        assert!(!progress.advance(&world, 100));
        assert!(progress.scanned_cells() <= 1);
        let mut steps = 0;
        while !progress.advance(&world, 100) {
            steps += 1;
            assert!(steps < 200, "sparse scan should stay bounded");
        }
        let (chunks, cells) = progress.into_result();
        assert_eq!(chunks, expected_chunks);
        assert_eq!(cells, expected_cells);
        assert_eq!(cells.len(), 2);
    }

    #[test]
    fn missing_block_and_unloaded_chunks() {
        let p = placement();
        let mut world = FakeWorld::new();
        world.set(1, 64, 0, "minecraft:stone");
        // Air in a loaded chunk is also a missing block, not a wrong block.
        world.set(0, 64, 1, "minecraft:air");
        // other positions empty -> missing
        let chunks = scan_placement(&p, &world);
        assert_eq!(chunks[0].matches, 1);
        assert_eq!(chunks[0].missing, 2);
        assert_eq!(chunks[0].wrong_blocks, 0);

        world.loaded = false;
        let chunks = scan_placement(&p, &world);
        assert!(chunks.is_empty());
    }

    #[test]
    fn negative_coordinates_and_boundary_fix() {
        // Regression for cz_min bug (was .min instead of .max) and negative chunks.
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        let region = RegionInfo::from_ids(
            "Neg".into(),
            LocalBlockPos::new(-17, 0, -17),
            LocalBlockPos::new(3, 1, 3),
            palette,
            &[1; 9],
        )
        .unwrap();
        let schematic = Arc::new(Schematic::from_regions("Neg", vec![region]));
        let mut p = Placement::new(schematic, LocalBlockPos::new(0, 64, 0));
        p.comparison_mode = ComparisonMode::On;
        let mut world = FakeWorld::new();
        for x in -17..=-15 {
            for z in -17..=-15 {
                world.set(x, 64, z, "minecraft:stone");
            }
        }
        let chunks = scan_placement(&p, &world);
        assert_eq!(chunks.len(), 4); // spans chunks (-2,-2), (-2,-1), (-1,-2), (-1,-1)
        let total: usize = chunks.iter().map(|c| c.matches).sum();
        assert_eq!(total, 9);
        assert!(chunks.iter().all(|c| c.wrong_blocks == 0 && c.missing == 0));
    }
}
