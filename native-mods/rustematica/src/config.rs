//! Конфигурация мода.

use std::sync::Arc;

/// Состояние настройки.
#[derive(Clone, Debug)]
pub struct Config {
    /// Глобально включён мод.
    pub enabled: bool,
    /// Прозрачность призрачных блоков (0–255).
    pub ghost_opacity: u8,
    /// Показывать контуры регионов.
    pub show_region_outline: bool,
    /// Показывать лёгкую окантовку неустановленных блоков.
    pub show_block_outline: bool,
    /// Показывать маркер начала координат.
    pub show_origin_marker: bool,
    /// Throttle Easy Place в тиках.
    pub easy_place_throttle: i32,
    /// Включать entities при экспорте.
    pub export_entities: bool,
    /// Включать block entities при экспорте.
    pub export_block_entities: bool,
    /// Включать воздух при экспорте.
    pub export_air: bool,
    /// Режим сохранения незагруженных чанков: 0=не сохранять (ошибка), 1=воздухом.
    pub export_unloaded_mode: u8,
    /// Автор сохраняемых схем.
    pub author: String,
    /// Описание сохраняемых схем.
    pub schema_description: String,
    /// Последняя открытая схема (индекс).
    pub last_opened: usize,
    /// Масштаб GUI.
    pub gui_scale: i32,
    /// Язык интерфейса мода: `auto` (язык игры), `en` или `ru`.
    pub language: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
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
            last_opened: 0,
            gui_scale: 1,
            language: "auto".into(),
        }
    }
}

/// Потокобезопасная обёртка над конфигурацией.
#[derive(Default)]
pub struct ConfigState {
    inner: Arc<std::sync::Mutex<Config>>,
}

impl ConfigState {
    /// Создать новую конфигурацию.
    pub fn new() -> Self {
        Self::default()
    }

    /// Получить текущую конфигурацию.
    pub fn get(&self) -> Config {
        let guard = self.inner.lock().unwrap();
        guard.clone()
    }

    /// Установить новую конфигурацию.
    pub fn set(&self, config: Config) {
        let mut guard = self.inner.lock().unwrap();
        *guard = config;
    }
}
