//! Локализация интерфейса мода: английский и русский.
//!
//! Язык выбирается в настройках (`config.json` -> `language`: `auto`, `en`
//! или `ru`). В режиме `auto` используется язык игры (`ClientSession::client_language`),
//! а при его отсутствии — английский.

use crate::placement::placement::{ComparisonMode, LayerMode, RenderStyle};
use crate::schematic::transform::Mirror;

/// Язык интерфейса мода.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    /// English.
    #[default]
    En,
    /// Русский.
    Ru,
}

impl Lang {
    /// Определить язык по коду локали игры (`ru_ru`, `ru-RU`, `en_us`, ...).
    pub fn from_code(code: &str) -> Self {
        let code = code.trim().to_ascii_lowercase();
        if code == "ru" || code.starts_with("ru_") || code.starts_with("ru-") {
            Lang::Ru
        } else {
            Lang::En
        }
    }

    /// Короткий код языка (`en` / `ru`).
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ru => "ru",
        }
    }

    /// Другой язык.
    pub fn toggle(self) -> Self {
        match self {
            Lang::En => Lang::Ru,
            Lang::Ru => Lang::En,
        }
    }
}

/// Выбрать строку на нужном языке.
pub fn pick<'a>(lang: Lang, en: &'a str, ru: &'a str) -> &'a str {
    match lang {
        Lang::En => en,
        Lang::Ru => ru,
    }
}

/// Выбрать готовую строку (в том числе собранную через `format!`) на нужном языке.
pub fn either(lang: Lang, en: String, ru: String) -> String {
    match lang {
        Lang::En => en,
        Lang::Ru => ru,
    }
}

/// Итоговый язык по настройке `language` и языку игры.
pub fn resolve_language(setting: &str, game_language: Option<&str>) -> Lang {
    match setting.trim().to_ascii_lowercase().as_str() {
        "en" => Lang::En,
        "ru" => Lang::Ru,
        _ => game_language.map(Lang::from_code).unwrap_or(Lang::En),
    }
}

/// `ON`/`OFF` (EN) или `ВКЛ`/`ВЫКЛ` (RU).
pub fn on_off(lang: Lang, value: bool) -> &'static str {
    match (lang, value) {
        (Lang::En, true) => "ON",
        (Lang::En, false) => "OFF",
        (Lang::Ru, true) => "ВКЛ",
        (Lang::Ru, false) => "ВЫКЛ",
    }
}

/// `yes`/`no` (EN) или `да`/`нет` (RU).
pub fn yes_no(lang: Lang, value: bool) -> &'static str {
    match (lang, value) {
        (Lang::En, true) => "yes",
        (Lang::En, false) => "no",
        (Lang::Ru, true) => "да",
        (Lang::Ru, false) => "нет",
    }
}

/// Подпись стиля рендера.
pub fn style_label(lang: Lang, style: &RenderStyle) -> &'static str {
    match (lang, style) {
        (Lang::En, RenderStyle::All) => "all",
        (Lang::En, RenderStyle::Missing) => "missing",
        (Lang::En, RenderStyle::WrongBlock) => "wrong",
        (Lang::En, RenderStyle::RegionOutline) => "outline",
        (Lang::En, RenderStyle::OriginMarker) => "origin",
        (Lang::Ru, RenderStyle::All) => "все",
        (Lang::Ru, RenderStyle::Missing) => "недост.",
        (Lang::Ru, RenderStyle::WrongBlock) => "неверн.",
        (Lang::Ru, RenderStyle::RegionOutline) => "контур",
        (Lang::Ru, RenderStyle::OriginMarker) => "метка",
    }
}

/// Подпись режима сравнения.
pub fn compare_label(lang: Lang, mode: &ComparisonMode) -> &'static str {
    match (lang, mode) {
        (Lang::En, ComparisonMode::Off) => "off",
        (Lang::En, ComparisonMode::On) => "on",
        (Lang::En, ComparisonMode::OnHighlight) => "highlight",
        (Lang::Ru, ComparisonMode::Off) => "выкл",
        (Lang::Ru, ComparisonMode::On) => "вкл",
        (Lang::Ru, ComparisonMode::OnHighlight) => "подсв.",
    }
}

/// Подпись зеркального отражения.
pub fn mirror_label(lang: Lang, mirror: &Mirror) -> &'static str {
    match (lang, mirror) {
        (Lang::En, Mirror::None) => "none",
        (Lang::En, Mirror::X) => "x",
        (Lang::En, Mirror::Z) => "z",
        (Lang::En, Mirror::XZ) => "xz",
        (Lang::Ru, Mirror::None) => "нет",
        (Lang::Ru, Mirror::X) => "x",
        (Lang::Ru, Mirror::Z) => "z",
        (Lang::Ru, Mirror::XZ) => "xz",
    }
}

/// Подпись основного статуса проверки (`ComparisonReport::primary_status`).
pub fn status_label<'a>(lang: Lang, key: &'a str) -> &'a str {
    match (lang, key) {
        (Lang::En, "complete") => "complete",
        (Lang::En, "incomplete") => "incomplete",
        (Lang::En, "wrong_blocks") => "wrong_blocks",
        (Lang::En, "wrong_states") => "wrong_states",
        (Lang::En, "extra_blocks") => "extra_blocks",
        (Lang::En, "no_data") => "no_data",
        (Lang::Ru, "complete") => "готово",
        (Lang::Ru, "incomplete") => "не завершено",
        (Lang::Ru, "wrong_blocks") => "неверные блоки",
        (Lang::Ru, "wrong_states") => "неверные состояния",
        (Lang::Ru, "extra_blocks") => "лишние блоки",
        (Lang::Ru, "no_data") => "нет данных",
        (_, _) => key,
    }
}

/// Короткая подпись слоя для компактных строк списка размещений.
pub fn layer_short(lang: Lang, mode: &LayerMode) -> String {
    match (lang, mode) {
        (_, LayerMode::All) => "all".into(),
        (Lang::En, LayerMode::Single { layer }) => format!("s{layer}"),
        (Lang::Ru, LayerMode::Single { layer }) => format!("с{layer}"),
        (Lang::En, LayerMode::Range { min_layer, max_layer }) => {
            format!("r{min_layer}-{max_layer}")
        }
        (Lang::Ru, LayerMode::Range { min_layer, max_layer }) => {
            format!("д{min_layer}-{max_layer}")
        }
        (Lang::En, LayerMode::AllAbove { min_layer }) => format!("a{min_layer}"),
        (Lang::Ru, LayerMode::AllAbove { min_layer }) => format!("в{min_layer}"),
        (Lang::En, LayerMode::AllBelow { max_layer }) => format!("b{max_layer}"),
        (Lang::Ru, LayerMode::AllBelow { max_layer }) => format!("н{max_layer}"),
        (Lang::En, LayerMode::PlayerLayer) => "player".into(),
        (Lang::Ru, LayerMode::PlayerLayer) => "игрок".into(),
    }
}

/// Полная подпись режима слоёв.
pub fn layer_full(lang: Lang, mode: &LayerMode) -> String {
    match (lang, mode) {
        (_, LayerMode::All) => pick(lang, "all", "все").into(),
        (Lang::En, LayerMode::Single { layer }) => format!("single #{layer}"),
        (Lang::Ru, LayerMode::Single { layer }) => format!("слой #{layer}"),
        (Lang::En, LayerMode::Range { min_layer, max_layer }) => {
            let (min_layer, max_layer) = if min_layer <= max_layer {
                (min_layer, max_layer)
            } else {
                (max_layer, min_layer)
            };
            format!("range {min_layer}..{max_layer}")
        }
        (Lang::Ru, LayerMode::Range { min_layer, max_layer }) => {
            let (min_layer, max_layer) = if min_layer <= max_layer {
                (min_layer, max_layer)
            } else {
                (max_layer, min_layer)
            };
            format!("диапазон {min_layer}..{max_layer}")
        }
        (Lang::En, LayerMode::AllAbove { min_layer }) => format!("above #{min_layer}"),
        (Lang::Ru, LayerMode::AllAbove { min_layer }) => format!("выше #{min_layer}"),
        (Lang::En, LayerMode::AllBelow { max_layer }) => format!("below #{max_layer}"),
        (Lang::Ru, LayerMode::AllBelow { max_layer }) => format!("ниже #{max_layer}"),
        (Lang::En, LayerMode::PlayerLayer) => "player".into(),
        (Lang::Ru, LayerMode::PlayerLayer) => "игрок".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_detection_and_resolution() {
        assert_eq!(Lang::from_code("ru_ru"), Lang::Ru);
        assert_eq!(Lang::from_code("RU-by"), Lang::Ru);
        assert_eq!(Lang::from_code("en_us"), Lang::En);
        assert_eq!(Lang::from_code("de_de"), Lang::En);
        assert_eq!(resolve_language("auto", Some("ru_ru")), Lang::Ru);
        assert_eq!(resolve_language("auto", Some("en_us")), Lang::En);
        assert_eq!(resolve_language("auto", None), Lang::En);
        assert_eq!(resolve_language("en", Some("ru_ru")), Lang::En);
        assert_eq!(resolve_language("ru", Some("en_us")), Lang::Ru);
        assert_eq!(Lang::Ru.toggle(), Lang::En);
        assert_eq!(either(Lang::Ru, "on".into(), "вкл".into()), "вкл");
        assert_eq!(either(Lang::En, "on".into(), "вкл".into()), "on");
    }

    #[test]
    fn labels_translate_to_russian() {
        let ru = Lang::Ru;
        assert_eq!(on_off(ru, true), "ВКЛ");
        assert_eq!(on_off(Lang::En, false), "OFF");
        assert_eq!(style_label(ru, &RenderStyle::Missing), "недост.");
        assert_eq!(compare_label(ru, &ComparisonMode::OnHighlight), "подсв.");
        assert_eq!(mirror_label(ru, &Mirror::None), "нет");
        assert_eq!(status_label(ru, "complete"), "готово");
        assert_eq!(
            layer_full(ru, &LayerMode::Range { min_layer: 5, max_layer: 2 }),
            "диапазон 2..5"
        );
        assert!(layer_short(ru, &LayerMode::PlayerLayer).contains("игрок"));
    }
}
