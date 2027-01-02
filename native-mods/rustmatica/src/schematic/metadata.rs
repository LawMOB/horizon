//! Метаданные схемы.

/// Метаданные схемы Litematica.
#[derive(Clone, Debug, Default)]
pub struct SchematicMetadata {
    /// Имя схемы.
    pub name: String,
    /// Автор.
    pub author: String,
    /// Описание.
    pub description: String,
    /// Время создания (мс).
    pub time_created: i64,
    /// Время последнего изменения (мс).
    pub time_modified: i64,
    /// Версия формата Litematica.
    pub version: i32,
    /// Общее количество блоков.
    pub block_count: i64,
}

impl SchematicMetadata {
    /// Создать новые метаданные.
    pub fn new() -> Self {
        Self::default()
    }

    /// Получить компактное название.
    pub fn display_name(&self) -> String {
        if self.name.is_empty() {
            "<unnamed>"
        } else {
            &self.name
        }
        .to_string()
    }
}
