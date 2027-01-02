//! Главный экран мода.

/// Идентификатор экрана мода.
pub const SCREEN_ID: &str = "rustematica";

/// Размер экрана (GUI пиксели).
pub const SCREEN_WIDTH: f32 = 800.0;
pub const SCREEN_HEIGHT: f32 = 600.0;

/// Вкладка экрана.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Schematics,
    Placements,
    Layers,
    Verification,
    Materials,
    Settings,
    Selection,
}

/// Состояние главного экрана.
#[derive(Clone, Debug)]
pub struct MainScreen {
    /// Активная вкладка.
    pub tab: Tab,
    /// Выбранная схема.
    pub selected_schema: Option<String>,
    /// Выбранное размещение.
    pub selected_placement: Option<String>,
    /// Текущий слой.
    pub current_layer: i32,
    /// Прокрутка списка схем.
    pub scroll_offset: f32,
    /// Ширина панелей.
    pub list_width: f32,
    /// Content width.
    pub content_width: f32,
}

impl MainScreen {
    /// Создать новый экран.
    pub fn new() -> Self {
        Self {
            tab: Tab::default(),
            selected_schema: None,
            selected_placement: None,
            current_layer: 64,
            scroll_offset: 0.0,
            list_width: 200.0,
            content_width: SCREEN_WIDTH - 200.0,
        }
    }

    /// Переключить вкладку.
    pub fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
    }

    /// Закрыть экран.
    pub fn close(&mut self) {
        *self = Self::new();
    }
}
