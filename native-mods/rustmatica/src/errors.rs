//! Ошибки и диагностические сообщения мода.

/// Ключи ошибок для translation.
pub mod codes {
    /// Схема повреждена и не может быть загружена.
    pub const SCHEMA_CORRUPT: &str = "rustematica.err.schema_corrupt";
    /// Нет доступного мира.
    pub const NO_WORLD: &str = "rustematica.err.no_world";
    /// Недостаточно места в инвентаре.
    pub const INSUFFICIENT_ITEMS: &str = "rustematica.err.insufficient_items";
    /// Очередь отображения заполнена.
    pub const RENDER_FULL: &str = "rustematica.err.render_full";
    /// Mapping-очередь заполнена.
    pub const MAPPING_QUEUE_FULL: &str = "rustematica.err.mapping_queue_full";
    /// Требуемый API не доступен.
    pub const API_UNAVAILABLE: &str = "rustematica.err.api_unavailable";
    /// Несовместимая версия Horizon.
    pub const VERSION_MISMATCH: &str = "rustematica.err.version_mismatch";
}

/// Описание ошибки парсинга NBT/схемы.
#[derive(Debug, Clone)]
pub struct ParseError {
    /// Причина.
    pub code: &'static str,
    /// Дополнительное описание.
    pub detail: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.detail)
    }
}

impl std::error::Error for ParseError {}
