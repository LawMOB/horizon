//! Экран размещений.

/// Визуальный элемент размещения.
#[derive(Clone, Debug)]
pub struct PlacementItem {
    /// Идентификатор размещения.
    pub id: String,
    /// Имя схемы.
    pub schema_name: String,
    /// Позиция начала.
    pub origin: (i32, i32, i32),
    /// Вращение.
    pub rotation: String,
    /// Отражение.
    pub mirror: String,
    /// Видимо.
    pub visible: bool,
}

/// Состояние экрана размещений.
#[derive(Clone, Debug)]
pub struct PlacementsScreen {
    /// Элементы.
    pub items: Vec<PlacementItem>,
    /// Индекс выбранного.
    pub selected_index: Option<usize>,
    /// Прокрутка.
    pub scroll_offset: f32,
}

impl PlacementsScreen {
    /// Создать пустой экран.
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            selected_index: None,
            scroll_offset: 0.0,
        }
    }

    /// Добавить размещение.
    pub fn add(&mut self, item: PlacementItem) {
        self.items.push(item);
    }

    /// Удалить размещение.
    pub fn remove(&mut self, id: &str) {
        self.items.retain(|i| i.id != id);
    }

    /// Выбрать.
    pub fn select(&mut self, index: usize) {
        if index < self.items.len() {
            self.selected_index = Some(index);
        }
    }
}
