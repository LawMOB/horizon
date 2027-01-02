//! Горячие клавиши.

/// Ключи модификаторов.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// Тип действия горячей клавиши.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyAction {
    /// Открыть/закрыть основной экран мода.
    ToggleModScreen,
    /// Переключить видимое размещение.
    ToggleNextPlacement,
    /// Вращение размещения.
    RotatePlacement,
    /// Отражение размещения.
    MirrorPlacement,
    /// Слой вверх.
    LayerUp,
    /// Слой вниз.
    LayerDown,
    /// Easy Place toggle.
    ToggleEasyPlace,
    /// Начать/остановить проверку мира.
    ToggleWorldCheck,
    /// Выделить первую точку.
    SelectionPoint1,
    /// Выделить вторую точку.
    SelectionPoint2,
    /// Очистить выделение.
    ClearSelection,
}

impl HotkeyAction {
    /// Получить перевод названия.
    pub fn translation_key(&self) -> &'static str {
        match self {
            HotkeyAction::ToggleModScreen => "key.schematic.toggle_screen",
            HotkeyAction::ToggleNextPlacement => "key.schematic.next_placement",
            HotkeyAction::RotatePlacement => "key.schematic.rotate",
            HotkeyAction::MirrorPlacement => "key.schematic.mirror",
            HotkeyAction::LayerUp => "key.schematic.layer_up",
            HotkeyAction::LayerDown => "key.schematic.layer_down",
            HotkeyAction::ToggleEasyPlace => "key.schematic.easy_place",
            HotkeyAction::ToggleWorldCheck => "key.schematic.world_check",
            HotkeyAction::SelectionPoint1 => "key.schematic.sel_point1",
            HotkeyAction::SelectionPoint2 => "key.schematic.sel_point2",
            HotkeyAction::ClearSelection => "key.schematic.clear_sel",
        }
    }
}

/// Сохранённые горячие клавиши.
#[derive(Clone, Debug, Default)]
pub struct HotkeyBindings {
    /// Основной экран.
    pub toggle_screen: Option<String>,
    /// Следующее размещение.
    pub next_placement: Option<String>,
    /// Вращение.
    pub rotate: Option<String>,
    /// Отражение.
    pub mirror: Option<String>,
    /// Слой вверх.
    pub layer_up: Option<String>,
    /// Слой вниз.
    pub layer_down: Option<String>,
    /// Easy Place.
    pub easy_place: Option<String>,
    /// Проверка мира.
    pub world_check: Option<String>,
    /// Точка выделения 1.
    pub sel_point1: Option<String>,
    /// Точка выделения 2.
    pub sel_point2: Option<String>,
    /// Очистить выделение.
    pub clear_selection: Option<String>,
}
