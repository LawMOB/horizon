//! Экран списка материалов.

/// Состояние экрана материалов.
#[derive(Clone, Debug, Default)]
pub struct MaterialsScreen {
    /// Фильтр по слою.
    pub layer_filter: Option<i32>,
    /// Фильтр по размещению.
    pub placement_filter: Option<String>,
    /// Показать только недостающие.
    pub show_missing_only: bool,
    /// Прокрутка.
    pub scroll_offset: f32,
}

impl MaterialsScreen {
    /// Создать новый.
    pub fn new() -> Self {
        Self::default()
    }

    /// Установить фильтр по слою.
    pub fn set_layer_filter(&mut self, layer: Option<i32>) {
        self.layer_filter = layer;
    }

    /// Установить фильтр по размещению.
    pub fn set_placement_filter(&mut self, placement: Option<String>) {
        self.placement_filter = placement;
    }

    /// Переключить "только недостающие".
    pub fn toggle_missing_only(&mut self) {
        self.show_missing_only = !self.show_missing_only;
    }
}
