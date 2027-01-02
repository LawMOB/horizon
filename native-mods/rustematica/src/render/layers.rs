//! Слои схемы.

use crate::schematic::litematic::Schematic;
use crate::placement::placement::LayerMode;

/// Информация о слоях.
#[derive(Clone, Debug)]
pub struct LayerInfo {
    /// Минимальный Y.
    pub min_y: i32,
    /// Максимальный Y.
    pub max_y: i32,
    /// Текущий слой.
    pub current_layer: i32,
    /// Блоков в слое.
    pub blocks_in_layer: usize,
    /// Процент выполнения для всего диапазона.
    pub completion_percent: f32,
}

impl LayerInfo {
    /// Создать новую информацию о слоях.
    pub fn new(min_y: i32, max_y: i32, current: i32, blocks: usize, completion: f32) -> Self {
        Self {
            min_y,
            max_y,
            current_layer: current,
            blocks_in_layer: blocks,
            completion_percent: completion,
        }
    }
}

/// Фильтровать слои для placement.
pub fn filter_layer(
    _schematic: &Schematic,
    y: i32,
    mode: &LayerMode,
) -> bool {
    match mode {
        LayerMode::Single { layer } => y == *layer,
        LayerMode::Range { min_layer, max_layer } => y >= *min_layer && y <= *max_layer,
        LayerMode::AllAbove { min_layer } => y >= *min_layer,
        LayerMode::AllBelow { max_layer } => y <= *max_layer,
        LayerMode::PlayerLayer => true,
        LayerMode::All => true,
    }
}

/// Получить информацию о слоях из схемы.
pub fn get_layer_info(
    schematic: &Schematic,
    current_layer: i32,
) -> Option<LayerInfo> {
    let bounds = schematic.bounds()?;
    let min_y = bounds.1;
    let max_y = bounds.4;

    Some(LayerInfo::new(min_y, max_y, current_layer, 0, 0.0))
}
