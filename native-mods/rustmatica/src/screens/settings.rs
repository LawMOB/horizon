//! Экран настроек.

/// Состояние экрана настроек.
#[derive(Clone, Debug)]
pub struct SettingsScreen {
    /// Прозрачность призрачных блоков.
    pub ghost_opacity: u8,
    /// Показать контур регионов.
    pub show_region_outline: bool,
    /// Показывать лёгкую окантовку неустановленных блоков.
    pub show_block_outline: bool,
    /// Показать маркер начала.
    pub show_origin_marker: bool,
    /// Throttle Easy Place.
    pub easy_place_throttle: i32,
    /// Включить entities при экспорте.
    pub export_entities: bool,
    /// Включить block entities.
    pub export_block_entities: bool,
    /// Включить воздух.
    pub export_air: bool,
    /// Режим незагруженных чанков.
    pub export_unloaded_mode: u8,
    /// Автор сохраняемых схем.
    pub author: String,
    /// Описание сохраняемых схем.
    pub schema_description: String,
    /// Масштаб GUI.
    pub gui_scale: i32,
}

impl Default for SettingsScreen {
    fn default() -> Self {
        Self {
            ghost_opacity: 170,
            show_region_outline: true,
            show_block_outline: true,
            show_origin_marker: true,
            easy_place_throttle: 2,
            export_entities: true,
            export_block_entities: true,
            export_air: false,
            export_unloaded_mode: 0,
            author: "Rustematica".into(),
            schema_description: String::new(),
            gui_scale: 1,
        }
    }
}

impl SettingsScreen {
    /// Применить к глобальной конфигурации.
    pub fn apply_to_config(&self, config: &mut crate::config::Config) {
        config.ghost_opacity = self.ghost_opacity;
        config.show_region_outline = self.show_region_outline;
        config.show_block_outline = self.show_block_outline;
        config.show_origin_marker = self.show_origin_marker;
        config.easy_place_throttle = self.easy_place_throttle;
        config.export_entities = self.export_entities;
        config.export_block_entities = self.export_block_entities;
        config.export_air = self.export_air;
        config.export_unloaded_mode = self.export_unloaded_mode;
        config.author = self.author.clone();
        config.schema_description = self.schema_description.clone();
        config.gui_scale = self.gui_scale;
    }

    /// Создать из глобальной конфигурации.
    pub fn from_config(config: &crate::config::Config) -> Self {
        Self {
            ghost_opacity: config.ghost_opacity,
            show_region_outline: config.show_region_outline,
            show_block_outline: config.show_block_outline,
            show_origin_marker: config.show_origin_marker,
            easy_place_throttle: config.easy_place_throttle,
            export_entities: config.export_entities,
            export_block_entities: config.export_block_entities,
            export_air: config.export_air,
            export_unloaded_mode: config.export_unloaded_mode,
            author: config.author.clone(),
            schema_description: config.schema_description.clone(),
            gui_scale: config.gui_scale,
        }
    }
}
