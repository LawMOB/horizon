//! Easy Place — установка блоков из схемы.

/// Состояние Easy Place.
#[derive(Clone, Debug, Default)]
pub struct EasyPlaceState {
    /// Активно ли.
    pub active: bool,
    /// Текущая цель.
    pub target: Option<PlaceTarget>,
    /// Прогресс (установлено блоков).
    pub placed_count: usize,
    /// Остановлен ли (пользователем или условием).
    pub stopped: bool,
    /// Последняя ошибка.
    pub last_error: Option<String>,
}

impl EasyPlaceState {
    /// Создать новое состояние.
    pub fn new() -> Self {
        Self::default()
    }

    /// Запустить Easy Place.
    pub fn start(&mut self) {
        self.active = true;
        self.target = None;
        self.stopped = false;
        self.placed_count = 0;
        self.last_error = None;
    }

    /// Остановить Easy Place.
    pub fn stop(&mut self) {
        self.active = false;
        self.stopped = true;
    }

    /// Обновить цель.
    pub fn set_target(&mut self, target: PlaceTarget) {
        self.target = Some(target);
    }
}

/// Цель для установки.
#[derive(Clone, Debug)]
pub struct PlaceTarget {
    /// Позиция.
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Идентификатор блока.
    pub block_id: String,
}

impl PlaceTarget {
    /// Создать новую цель.
    pub fn new(x: i32, y: i32, z: i32, block_id: String) -> Self {
        Self { x, y, z, block_id }
    }

    /// Проверить дистанцию (макс. 6 блоков).
    pub fn within_reach(&self, px: i32, py: i32, pz: i32, range: f32) -> bool {
        let dx = (self.x as f32 - px as f32).abs();
        let dy = (self.y as f32 - py as f32).abs();
        let dz = (self.z as f32 - pz as f32).abs();
        (dx + dy + dz).sqrt() <= range
    }
}
