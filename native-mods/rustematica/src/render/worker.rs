//! Background worker pool для сравнения схем и подготовки mesh.
//!
//! Архитектура (от official support):
//! 1. Client hook (client_tick_pre): batch world positions → snapshot
//! 2. Workers: compare snapshot with schematic → GhostBlockData
//! 3. Rendering hook (submit_custom_geometry): consume results
//!
//! chunk_sections — server-only, не дает клиенту чанки.
//! level.block_state(host, [x,y,z]) — None для незагруженных.

use mod_api::ClientHost;

use crate::compare::block_state::CellStatus;
use crate::placement::placement::Placement;
use crate::render::ghost::GhostBlockData;
use crate::schematic::transform::LocalBlockPos;

/// Максимальное количество позиций для батча за один тик.
#[allow(dead_code)]
const MAX_BATCH_SIZE: usize = 2048;

/// Snapshot мира — данные, которые workers используют для сравнения.
#[derive(Clone, Debug, Default)]
pub struct WorldSnapshot {
    /// Позиции блоков [x, y, z].
    pub positions: Vec<[i32; 3]>,
    /// BlockState для каждой позиции (None = None из level.block_state).
    pub states: Vec<Option<mod_api::BlockState>>,
}

impl WorldSnapshot {
    /// Создать пустой snapshot.
    pub fn new() -> Self {
        Self {
            positions: Vec::new(),
            states: Vec::new(),
        }
    }

    /// Добавить позицию и state.
    pub fn add(&mut self, pos: [i32; 3], state: Option<mod_api::BlockState>) {
        self.positions.push(pos);
        self.states.push(state);
    }

    /// Проверить, что snapshot пуст.
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }
}

/// Результаты батча: список ghost blocks с цветами.
#[derive(Clone, Debug)]
pub struct WorkerResult {
    /// Позиции и статус для каждого блока.
    pub cells: Vec<ScannedCell>,
    /// Ghost blocks для рендеринга.
    pub ghost_blocks: Vec<GhostBlockData>,
}

impl Default for WorkerResult {
    fn default() -> Self {
        Self {
            cells: Vec::new(),
            ghost_blocks: Vec::new(),
        }
    }
}

/// Сканированная клетка (для WorkerResult).
#[derive(Clone, Debug)]
pub struct ScannedCell {
    pub world: LocalBlockPos,
    pub schematic: LocalBlockPos,
    pub status: CellStatus,
}

#[cfg(test)]
impl ScannedCell {
    fn new(world: LocalBlockPos, schematic: LocalBlockPos, status: CellStatus) -> Self {
        Self {
            world,
            schematic,
            status,
        }
    }
}

/// Состояние воркера — потокобезопасный кэш результатов.
#[derive(Default)]
pub struct WorkerState {
    /// Текущий snapshot.
    pub snapshot: WorldSnapshot,
    /// Результаты батча.
    pub result: WorkerResult,
    /// Флаг, что батч запущен.
    pub processing: bool,
}

impl WorkerState {
    /// Создать новое состояние.
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Установить snapshot для батча.
    pub fn set_snapshot(&mut self, snapshot: WorldSnapshot) {
        self.snapshot = snapshot;
        self.processing = true;
    }

    /// Сбросить флаг processing.
    pub fn clear_processing(&mut self) {
        self.processing = false;
    }

    /// Получить результат (если processing == false).
    pub fn take_result(&mut self) -> Option<WorkerResult> {
        if !self.processing {
            Some(self.result.clone())
        } else {
            None
        }
    }
}

/// Собрать snapshot из размещений.
///
/// Берет world positions из placements и читает world blocks через HostWorldProvider.
#[allow(dead_code)]
#[allow(unused_variables)]
pub fn collect_snapshot(
    host: &dyn ClientHost,
    dimension: &str,
    placements: &[std::sync::RwLock<Placement>],
) -> WorldSnapshot {
    let _ = (host, dimension);
    // TODO: реальный сбор через host.level(dimension)?.block_state(host, [x,y,z])
    WorldSnapshot::new()
}

/// Worker task: compare snapshot with placement and prepare ghost blocks.
///
/// Вызывается из worker pool (rayon).
#[allow(dead_code)]
#[allow(unused_variables)]
pub fn worker_compare(
    _snapshot: &WorldSnapshot,
    _placement: &Placement,
) -> Vec<ScannedCell> {
    // TODO: реальный батч через rayon::par_iter
    Vec::new()
}

/// Prepare ghost blocks from worker results.
///
/// Converts ScannedCell to GhostBlockData with colors.
pub fn prepare_ghost_blocks(cells: &[ScannedCell], opacity: u8) -> Vec<GhostBlockData> {
    cells
        .iter()
        .filter_map(|cell| {
            // Skip air blocks.
            if cell.status == CellStatus::Match || cell.status == CellStatus::Extra {
                return None;
            }

            let color = cell.status.color_with_alpha(opacity);
            Some(GhostBlockData::new(
                cell.world.x,
                cell.world.y,
                cell.world.z,
                "minecraft:air".to_string(),
                color,
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_state_take_result_while_processing() {
        let mut state = WorkerState::new();
        state.set_snapshot(WorldSnapshot::new());
        assert!(state.take_result().is_none()); // processing = true
    }

    #[test]
    fn worker_state_take_result_after_processing() {
        let mut state = WorkerState::new();
        state.set_snapshot(WorldSnapshot::new());
        state.processing = false; // simulate completion
        let result = state.take_result();
        assert!(result.is_some());
        let r = result.unwrap();
        assert!(r.cells.is_empty());
        assert!(r.ghost_blocks.is_empty());
    }

    #[test]
    fn worker_result_default_is_empty() {
        let result = WorkerResult::default();
        assert!(result.cells.is_empty());
        assert!(result.ghost_blocks.is_empty());
    }

    #[test]
    fn world_snapshot_new_is_empty() {
        let snap = WorldSnapshot::new();
        assert!(snap.is_empty());
        assert_eq!(snap.positions.len(), 0);
        assert_eq!(snap.states.len(), 0);
    }

    #[test]
    fn prepare_ghost_blocks_filters_match_and_extra() {
        let cells = vec![
            ScannedCell::new(
                LocalBlockPos::new(0, 64, 0),
                LocalBlockPos::new(0, 64, 0),
                CellStatus::Match,
            ),
            ScannedCell::new(
                LocalBlockPos::new(1, 64, 0),
                LocalBlockPos::new(1, 64, 0),
                CellStatus::Missing,
            ),
            ScannedCell::new(
                LocalBlockPos::new(2, 64, 0),
                LocalBlockPos::new(2, 64, 0),
                CellStatus::WrongBlock,
            ),
            ScannedCell::new(
                LocalBlockPos::new(3, 64, 0),
                LocalBlockPos::new(3, 64, 0),
                CellStatus::Extra,
            ),
            ScannedCell::new(
                LocalBlockPos::new(4, 64, 0),
                LocalBlockPos::new(4, 64, 0),
                CellStatus::WrongState,
            ),
            ScannedCell::new(
                LocalBlockPos::new(5, 64, 0),
                LocalBlockPos::new(5, 64, 0),
                CellStatus::Unknown,
            ),
        ];

        let ghosts = prepare_ghost_blocks(&cells, 0x80);
        assert_eq!(ghosts.len(), 4); // Match + Extra filtered out

        // Verify that only Missing, WrongBlock, WrongState, Unknown are included
        for ghost in &ghosts {
            if ghost.state_string.as_ref() != "minecraft:air" {
                panic!("unexpected state_string: {}", ghost.state_string);
            }
        }
    }

    #[test]
    fn prepare_ghost_blocks_applies_opacity() {
        let cells = vec![ScannedCell::new(
            LocalBlockPos::new(0, 64, 0),
            LocalBlockPos::new(0, 64, 0),
            CellStatus::Missing,
        )];

        let ghosts = prepare_ghost_blocks(&cells, 0x66);
        assert_eq!(ghosts.len(), 1);
        // Check alpha channel: 0x66 << 24
        assert_eq!(ghosts[0].color & 0xFF00_0000, 0x6600_0000);
        // Check color component: Missing = 0xFF3333
        assert_eq!(ghosts[0].color & 0x00FF_FFFF, 0x00FF_3333);
    }

    #[test]
    fn prepare_ghost_blocks_empty_cells() {
        let ghosts = prepare_ghost_blocks(&[], 0xFF);
        assert!(ghosts.is_empty());
    }

    #[test]
    fn worker_snapshot_add_position() {
        let mut snap = WorldSnapshot::new();
        snap.add([1, 64, 2], None);
        assert!(!snap.is_empty());
        assert_eq!(snap.positions.len(), 1);
        assert_eq!(snap.states.len(), 1);
        assert_eq!(snap.positions[0], [1, 64, 2]);
        assert_eq!(snap.states[0], None);
    }
}
