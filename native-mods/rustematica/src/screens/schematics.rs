//! Экран списка схем.

/// Визуальный элемент списка схем.
#[derive(Clone, Debug)]
pub struct SchemaListItem {
    /// Имя файла.
    pub name: String,
    /// Размер.
    pub size: u64,
    /// Размеры схемы (wxhxd).
    pub dimensions: (i32, i32, i32),
    /// Валидна.
    pub valid: bool,
    /// Загружена ли в память.
    pub loaded: bool,
    /// Путь (относительный).
    pub path: String,
}

/// Состояние экрана схем.
#[derive(Clone, Debug)]
pub struct SchematicsScreen {
    /// Элементы списка.
    pub items: Vec<SchemaListItem>,
    /// Индекс выбранного.
    pub selected_index: Option<usize>,
    /// Прокрутка.
    pub scroll_offset: f32,
    /// Загрузка фоновая.
    pub loading: bool,
    /// Прогресс загрузки.
    pub load_progress: f32,
}

impl SchematicsScreen {
    /// Создать пустой экран.
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            selected_index: None,
            scroll_offset: 0.0,
            loading: false,
            load_progress: 0.0,
        }
    }

    /// Добавить элемент.
    pub fn add_item(&mut self, item: SchemaListItem) {
        self.items.push(item);
    }

    /// Очистить список.
    pub fn clear(&mut self) {
        self.items.clear();
        self.selected_index = None;
    }

    /// Выбрать элемент.
    pub fn select(&mut self, index: usize) {
        if index < self.items.len() {
            self.selected_index = Some(index);
        }
    }
}
