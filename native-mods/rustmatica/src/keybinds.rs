//! Зарегистрированные в Controls клавиши мода.
//!
//! Каждая запись становится отдельной привязкой в Options > Controls > Rustematica;
//! игрок может переназначить её, а мод читает актуальную привязку через хост.

/// Описание одной клавиши мода.
#[derive(Clone, Copy, Debug)]
pub struct HotkeySpec {
    /// Локальный id привязки в `Registrar::register_key_mapping`.
    pub id: &'static str,
    /// Клавиша по умолчанию (имя vanilla, например `key.keyboard.o`).
    pub default_key: &'static str,
    /// Ключ перевода подписи в Controls.
    pub label: &'static str,
    /// Модификаторы по умолчанию в кодировке GLFW (shift=1, ctrl=2, alt=4).
    pub modifiers: u32,
}

/// Все клавиши мода в порядке регистрации.
pub const HOTKEYS: &[HotkeySpec] = &[
    HotkeySpec {
        id: "toggle_screen",
        default_key: "key.keyboard.o",
        label: "rustematica.key.toggle_screen",
        modifiers: 0,
    },
    HotkeySpec {
        id: "next_placement",
        default_key: "key.keyboard.n",
        label: "rustematica.key.next_placement",
        modifiers: 0,
    },
    HotkeySpec {
        id: "rotate",
        default_key: "key.keyboard.r",
        label: "rustematica.key.rotate",
        modifiers: 0,
    },
    HotkeySpec {
        id: "mirror",
        default_key: "key.keyboard.m",
        label: "rustematica.key.mirror",
        modifiers: 0,
    },
    HotkeySpec {
        id: "layer_up",
        default_key: "key.keyboard.right.bracket",
        label: "rustematica.key.layer_up",
        modifiers: 0,
    },
    HotkeySpec {
        id: "layer_down",
        default_key: "key.keyboard.left.bracket",
        label: "rustematica.key.layer_down",
        modifiers: 0,
    },
    HotkeySpec {
        id: "easy_place",
        default_key: "key.keyboard.k",
        label: "rustematica.key.easy_place",
        modifiers: 0,
    },
    HotkeySpec {
        id: "world_check",
        default_key: "key.keyboard.c",
        label: "rustematica.key.world_check",
        modifiers: 0,
    },
    HotkeySpec {
        id: "sel_point1",
        default_key: "key.keyboard.g",
        label: "rustematica.key.sel_point1",
        modifiers: 0,
    },
    HotkeySpec {
        id: "sel_point2",
        default_key: "key.keyboard.h",
        label: "rustematica.key.sel_point2",
        modifiers: 0,
    },
    // Перемещение схемы (Free placement): Alt + стрелки / PageUp / PageDown.
    HotkeySpec {
        id: "move_toggle",
        default_key: "key.keyboard.v",
        label: "rustematica.key.move_toggle",
        modifiers: 0,
    },
    HotkeySpec {
        id: "move_x_neg",
        default_key: "key.keyboard.left",
        label: "rustematica.key.move_x_neg",
        modifiers: 4,
    },
    HotkeySpec {
        id: "move_x_pos",
        default_key: "key.keyboard.right",
        label: "rustematica.key.move_x_pos",
        modifiers: 4,
    },
    HotkeySpec {
        id: "move_z_neg",
        default_key: "key.keyboard.up",
        label: "rustematica.key.move_z_neg",
        modifiers: 4,
    },
    HotkeySpec {
        id: "move_z_pos",
        default_key: "key.keyboard.down",
        label: "rustematica.key.move_z_pos",
        modifiers: 4,
    },
    HotkeySpec {
        id: "move_y_neg",
        default_key: "key.keyboard.page.down",
        label: "rustematica.key.move_y_neg",
        modifiers: 4,
    },
    HotkeySpec {
        id: "move_y_pos",
        default_key: "key.keyboard.page.up",
        label: "rustematica.key.move_y_pos",
        modifiers: 4,
    },
];

/// Найти спецификацию по её id.
pub fn spec(id: &str) -> Option<&'static HotkeySpec> {
    HOTKEYS.iter().find(|spec| spec.id == id)
}

/// Проверить, что все id уникальны (для тестов/диагностики).
pub fn ids_are_unique() -> bool {
    for (i, a) in HOTKEYS.iter().enumerate() {
        if HOTKEYS[i + 1..].iter().any(|b| b.id == a.id) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_ids_are_unique_and_have_labels() {
        assert!(ids_are_unique());
        assert_eq!(HOTKEYS.len(), 17);
        for item in HOTKEYS {
            assert!(!item.id.is_empty());
            assert!(item.default_key.starts_with("key.keyboard."));
            assert!(!item.label.is_empty());
            assert_eq!(spec(item.id).map(|s| s.id), Some(item.id));
        }
        assert_eq!(spec("move_x_neg").map(|s| s.modifiers), Some(4));
        assert_eq!(spec("move_y_pos").map(|s| s.default_key), Some("key.keyboard.page.up"));
    }

    #[test]
    fn default_layout_avoids_vanilla_gameplay_keys() {
        const VANILLA_DEFAULTS: &[&str] = &[
            "key.keyboard.w",
            "key.keyboard.a",
            "key.keyboard.s",
            "key.keyboard.d",
            "key.keyboard.space",
            "key.keyboard.left.shift",
            "key.keyboard.left.control",
            "key.keyboard.e",
            "key.keyboard.q",
            "key.keyboard.f",
            "key.keyboard.t",
            "key.keyboard.slash",
            "key.keyboard.enter",
            "key.keyboard.tab",
            "key.keyboard.escape",
            "key.keyboard.f1",
            "key.keyboard.f2",
            "key.keyboard.f3",
            "key.keyboard.f5",
            "key.keyboard.1",
            "key.keyboard.2",
            "key.keyboard.3",
            "key.keyboard.4",
            "key.keyboard.5",
            "key.keyboard.6",
            "key.keyboard.7",
            "key.keyboard.8",
            "key.keyboard.9",
        ];
        for item in HOTKEYS.iter().filter(|item| item.modifiers == 0) {
            assert!(
                !VANILLA_DEFAULTS.contains(&item.default_key),
                "{} uses vanilla default {}",
                item.id,
                item.default_key
            );
        }
        assert_eq!(spec("layer_up").map(|s| s.default_key), Some("key.keyboard.right.bracket"));
        assert_eq!(spec("layer_down").map(|s| s.default_key), Some("key.keyboard.left.bracket"));
        assert_eq!(spec("easy_place").map(|s| s.default_key), Some("key.keyboard.k"));
        assert_eq!(spec("next_placement").map(|s| s.default_key), Some("key.keyboard.n"));
    }
}
