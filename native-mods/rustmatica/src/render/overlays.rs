//! Оверлеи (текстовые надписи, маркеры).

/// Тип маркера.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkerType {
    /// Начало координат размещения.
    Origin,
    /// Точка выделения 1.
    SelectionPoint1,
    /// Точка выделения 2.
    SelectionPoint2,
    /// Граница региона.
    RegionCorner,
}

/// Маркер.
#[derive(Clone, Debug)]
pub struct Marker {
    /// Позиция.
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// Тип.
    pub marker_type: MarkerType,
}

/// Текстовый оверлей.
#[derive(Clone, Debug)]
pub struct TextOverlay {
    /// Позиция (world X, world Z) — Y следует за камерой.
    pub world_x: i32,
    pub world_z: i32,
    /// Текст.
    pub text: String,
    /// Цвет (ARGB).
    pub color: u32,
}
