//! Хранение состояния мода (persistence): state.json, индекс схем, файлы схем, config.json.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::json::{escape_string, parse_json, Json};

/// Индекс схем.
#[derive(Clone, Debug, Default)]
pub struct SchemaIndex {
    /// Загруженные схемы.
    pub entries: Vec<SchemaIndexEntry>,
}

/// Запись индекса.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaIndexEntry {
    /// Путь (имя файла относительно каталога схем).
    pub path: String,
    /// Имя.
    pub name: String,
    /// Размер (байты).
    pub size: u64,
    /// Дата изменения (unix seconds).
    pub modified: i64,
    /// Размерность схемы (например "3x2x4").
    pub dimensions: String,
    /// Валидна ли.
    pub valid: bool,
}

/// Сохраняемое состояние.
#[derive(Clone, Debug, Default)]
pub struct SavedState {
    /// Размещения (ID -> закодированная строка).
    pub placements: BTreeMap<String, String>,
    /// Выделения.
    pub selections: Vec<String>,
    /// Последний открытый.
    pub last_opened: usize,
    /// Предпочтения UI.
    pub ui_preferences: BTreeMap<String, String>,
    /// Версия конфига.
    pub config_version: u32,
}

/// Name of the per-world mod folder inside a world directory.
pub const WORLD_STATE_SUBDIR: &str = "rustematica";
/// Name of the per-world schematic placement file inside the world folder.
pub const WORLD_STATE_FILE: &str = "schematics.json";

/// Path of the per-world schematic placement file:
/// `<world>/rustematica/schematics.json`.
pub fn world_state_path(world_dir: &Path) -> PathBuf {
    world_dir
        .join(WORLD_STATE_SUBDIR)
        .join(WORLD_STATE_FILE)
}

/// Load a saved state from an explicit path (world state file).
pub fn load_state_file(path: &Path) -> SavedState {
    let Ok(text) = std::fs::read_to_string(path) else {
        return SavedState::default();
    };
    let Ok(value) = parse_json(&text) else {
        return SavedState::default();
    };
    SavedState::from_json(&value)
}

/// Save a state to an explicit path atomically (world state file).
pub fn save_state_file(path: &Path, state: &SavedState) -> bool {
    let text = state.to_json().to_string_pretty();
    write_atomic(path, text.as_bytes())
}

impl SavedState {
    /// Сериализовать в JSON-значение.
    pub fn to_json(&self) -> Json {
        let placements = Json::Object(
            self.placements
                .iter()
                .map(|(k, v)| (k.clone(), Json::String(v.clone())))
                .collect(),
        );
        let selections = Json::Array(
            self.selections
                .iter()
                .map(|s| Json::String(s.clone()))
                .collect(),
        );
        let prefs = Json::Object(
            self.ui_preferences
                .iter()
                .map(|(k, v)| (k.clone(), Json::String(v.clone())))
                .collect(),
        );
        Json::object(vec![
            ("config_version", Json::Int(self.config_version as i64)),
            ("last_opened", Json::Int(self.last_opened as i64)),
            ("placements", placements),
            ("selections", selections),
            ("ui_preferences", prefs),
        ])
    }

    /// Разобрать из JSON-значения (недостающие поля — по умолчанию).
    pub fn from_json(value: &Json) -> Self {
        let mut state = Self::default();
        state.config_version = value.get_i64("config_version").unwrap_or(0).max(0) as u32;
        state.last_opened = value.get_i64("last_opened").unwrap_or(0).max(0) as usize;
        if let Some(p) = value.get("placements") {
            state.placements = p.string_map();
        }
        if let Some(Json::Array(items)) = value.get("selections") {
            state.selections = items
                .iter()
                .filter_map(|i| i.as_str().map(str::to_string))
                .collect();
        }
        if let Some(p) = value.get("ui_preferences") {
            state.ui_preferences = p.string_map();
        }
        state
    }
}

/// Файловый storage.
#[derive(Default)]
pub struct FileStorage {
    /// Базовая директория.
    pub base_dir: PathBuf,
}

impl FileStorage {
    /// Создать storage.
    pub fn new(base_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&base_dir);
        let _ = std::fs::create_dir_all(base_dir.join("schemas"));
        Self { base_dir }
    }

    /// Путь к файлу сохранения.
    pub fn save_path(&self) -> PathBuf {
        self.base_dir.join("state.json")
    }

    /// Путь к индексу.
    pub fn index_path(&self) -> PathBuf {
        self.base_dir.join("schema_index.json")
    }

    /// Путь к конфигу.
    pub fn config_path(&self) -> PathBuf {
        self.base_dir.join("config.json")
    }

    /// Каталог файлов схем.
    pub fn schemas_dir(&self) -> PathBuf {
        self.base_dir.join("schemas")
    }

    /// Безопасный путь к файлу схемы внутри каталога `schemas`.
    /// Возвращает `None` для пустых имён и попыток выхода из каталога.
    pub fn schema_path(&self, name: &str) -> Option<PathBuf> {
        let cleaned = sanitize_schema_name(name)?;
        Some(self.schemas_dir().join(cleaned))
    }

    /// Загрузить сохранение.
    pub fn load_state(&self) -> SavedState {
        load_state_file(&self.save_path())
    }

    /// Сохранить состояние.
    pub fn save_state(&self, state: &SavedState) -> bool {
        save_state_file(&self.save_path(), state)
    }

    /// Загрузить индекс схем.
    pub fn load_index(&self) -> SchemaIndex {
        let Ok(text) = std::fs::read_to_string(self.index_path()) else {
            return SchemaIndex::default();
        };
        let Ok(value) = parse_json(&text) else {
            return SchemaIndex::default();
        };
        let mut index = SchemaIndex::default();
        if let Some(Json::Array(items)) = value.get("entries") {
            for item in items {
                let Some(path) = item.get_str("path") else {
                    continue;
                };
                index.entries.push(SchemaIndexEntry {
                    path: path.to_string(),
                    name: item.get_str("name").unwrap_or(path).to_string(),
                    size: item.get_i64("size").unwrap_or(0).max(0) as u64,
                    modified: item.get_i64("modified").unwrap_or(0),
                    dimensions: item.get_str("dimensions").unwrap_or("").to_string(),
                    valid: item.get_bool("valid").unwrap_or(true),
                });
            }
        }
        index
    }

    /// Сохранить индекс схем.
    pub fn save_index(&self, index: &SchemaIndex) -> bool {
        let entries: Vec<Json> = index
            .entries
            .iter()
            .map(|e| {
                Json::object(vec![
                    ("path", Json::String(e.path.clone())),
                    ("name", Json::String(e.name.clone())),
                    ("size", Json::Int(e.size.min(i64::MAX as u64) as i64)),
                    ("modified", Json::Int(e.modified)),
                    ("dimensions", Json::String(e.dimensions.clone())),
                    ("valid", Json::Bool(e.valid)),
                ])
            })
            .collect();
        let value = Json::object(vec![("entries", Json::Array(entries))]);
        write_atomic(&self.index_path(), value.to_string_pretty().as_bytes())
    }

    /// Добавить/обновить запись в индексе.
    pub fn add_to_index(&self, entry: SchemaIndexEntry) -> bool {
        let mut index = self.load_index();
        if let Some(existing) = index.entries.iter_mut().find(|e| e.path == entry.path) {
            *existing = entry;
        } else {
            index.entries.push(entry);
        }
        index.entries.sort_by(|a, b| a.path.cmp(&b.path));
        self.save_index(&index)
    }

    /// Удалить запись из индекса по пути.
    pub fn remove_from_index(&self, path: &str) -> bool {
        let mut index = self.load_index();
        let before = index.entries.len();
        index.entries.retain(|e| e.path != path);
        if index.entries.len() == before {
            return true;
        }
        self.save_index(&index)
    }

    /// Прочитать файл из каталога схем.
    pub fn read_schema_file(&self, name: &str) -> Option<Vec<u8>> {
        let path = self.schema_path(name)?;
        std::fs::read(path).ok()
    }

    /// Записать файл схемы (атомарно).
    pub fn write_schema_file(&self, name: &str, data: &[u8]) -> bool {
        let Some(path) = self.schema_path(name) else {
            return false;
        };
        write_atomic(&path, data)
    }

    /// Список имён файлов схем (`.litematic`, `.schem`) в каталоге схем (отсортирован).
    pub fn list_schema_files(&self) -> Vec<String> {
        let mut names = Vec::new();
        if let Ok(entries) = std::fs::read_dir(self.schemas_dir()) {
            for entry in entries.flatten() {
                let path = entry.path();
                let supported = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("litematic") || ext.eq_ignore_ascii_case("schem"));
                if supported {
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        names.push(name.to_string());
                    }
                }
            }
        }
        names.sort();
        names
    }

    /// Загрузить конфиг из `config.json` (если файл есть и валиден).
    pub fn load_config(&self) -> Option<Config> {
        let text = std::fs::read_to_string(self.config_path()).ok()?;
        let value = parse_json(&text).ok()?;
        let mut config = Config::default();
        if let Some(v) = value.get_bool("enabled") {
            config.enabled = v;
        }
        if let Some(v) = value.get_i64("ghost_opacity") {
            config.ghost_opacity = v.clamp(0, 255) as u8;
        }
        if let Some(v) = value.get_bool("show_region_outline") {
            config.show_region_outline = v;
        }
        if let Some(v) = value.get_bool("show_block_outline") {
            config.show_block_outline = v;
        }
        if let Some(v) = value.get_bool("show_origin_marker") {
            config.show_origin_marker = v;
        }
        if let Some(v) = value.get_i64("easy_place_throttle") {
            config.easy_place_throttle = v.clamp(0, 1000) as i32;
        }
        if let Some(v) = value.get_bool("export_entities") {
            config.export_entities = v;
        }
        if let Some(v) = value.get_bool("export_block_entities") {
            config.export_block_entities = v;
        }
        if let Some(v) = value.get_bool("export_air") {
            config.export_air = v;
        }
        if let Some(v) = value.get_i64("export_unloaded_mode") {
            config.export_unloaded_mode = v.clamp(0, 255) as u8;
        }
        if let Some(v) = value.get_str("author") {
            config.author = v.to_string();
        }
        if let Some(v) = value.get_str("schema_description") {
            config.schema_description = v.to_string();
        }
        if let Some(v) = value.get_i64("last_opened") {
            config.last_opened = v.max(0) as usize;
        }
        if let Some(v) = value.get_i64("gui_scale") {
            config.gui_scale = v.clamp(1, 16) as i32;
        }
        if let Some(v) = value.get_str("language") {
            config.language = match v.trim().to_ascii_lowercase().as_str() {
                "en" => "en".into(),
                "ru" => "ru".into(),
                _ => "auto".into(),
            };
        }
        Some(config)
    }

    /// Сохранить конфиг в `config.json`.
    pub fn save_config(&self, config: &Config) -> bool {
        let value = Json::object(vec![
            ("enabled", Json::Bool(config.enabled)),
            ("ghost_opacity", Json::Int(config.ghost_opacity as i64)),
            ("show_region_outline", Json::Bool(config.show_region_outline)),
            ("show_block_outline", Json::Bool(config.show_block_outline)),
            ("show_origin_marker", Json::Bool(config.show_origin_marker)),
            ("easy_place_throttle", Json::Int(config.easy_place_throttle as i64)),
            ("export_entities", Json::Bool(config.export_entities)),
            ("export_block_entities", Json::Bool(config.export_block_entities)),
            ("export_air", Json::Bool(config.export_air)),
            ("export_unloaded_mode", Json::Int(config.export_unloaded_mode as i64)),
            ("author", Json::String(config.author.clone())),
            ("schema_description", Json::String(config.schema_description.clone())),
            ("last_opened", Json::Int(config.last_opened as i64)),
            ("gui_scale", Json::Int(config.gui_scale as i64)),
            ("language", Json::String(config.language.clone())),
        ]);
        write_atomic(&self.config_path(), value.to_string_pretty().as_bytes())
    }
}

/// Проверить и нормализовать имя файла схемы (добавляет `.litematic`).
pub fn sanitize_schema_name(name: &str) -> Option<String> {
    let trimmed = name.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    // Разрешаем только базовое имя без разделителей путей.
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains(':') || trimmed.contains("..") {
        return None;
    }
    let mut cleaned: String = trimmed
        .chars()
        .filter(|c| !c.is_control() && *c != '<' && *c != '>' && *c != '|' && *c != '?' && *c != '*')
        .collect();
    if cleaned.is_empty() || cleaned == "." {
        return None;
    }
    let lower = cleaned.to_ascii_lowercase();
    if !lower.ends_with(".litematic") && !lower.ends_with(".schem") {
        cleaned.push_str(".litematic");
    }
    Some(cleaned)
}

fn write_atomic(path: &Path, data: &[u8]) -> bool {
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    if std::fs::write(&tmp, data).is_err() {
        return false;
    }
    if std::fs::rename(&tmp, path).is_ok() {
        return true;
    }
    // Windows: если цель существует, пробуем удалить и переименовать.
    let _ = std::fs::remove_file(path);
    if std::fs::rename(&tmp, path).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    std::fs::write(path, data).is_ok()
}

/// Экранирование строки для JSON (реэкспорт).
pub fn json_escape(text: &str) -> String {
    escape_string(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rustematica_test_{}_{}",
            name,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn saved_state_round_trip() {
        let dir = temp_dir("state");
        let storage = FileStorage::new(dir.clone());
        let mut state = SavedState {
            last_opened: 3,
            selections: vec!["sel|1|2|3|4|5|6".into()],
            config_version: 1,
            ..Default::default()
        };
        state.placements.insert("id1".into(), "encoded\"place".into());
        state.ui_preferences.insert("tab".into(), "materials".into());
        assert!(storage.save_state(&state));
        let loaded = storage.load_state();
        assert_eq!(loaded.last_opened, 3);
        assert_eq!(loaded.selections, state.selections);
        assert_eq!(loaded.placements.get("id1").map(String::as_str), Some("encoded\"place"));
        assert_eq!(loaded.ui_preferences.get("tab").map(String::as_str), Some("materials"));
        // Corrupt file falls back to default.
        std::fs::write(storage.save_path(), "not json").unwrap();
        assert_eq!(storage.load_state().last_opened, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn index_add_update_remove() {
        let dir = temp_dir("index");
        let storage = FileStorage::new(dir.clone());
        let entry = SchemaIndexEntry {
            path: "house.litematic".into(),
            name: "House".into(),
            size: 123,
            modified: 456,
            dimensions: "3x2x4".into(),
            valid: true,
        };
        assert!(storage.add_to_index(entry.clone()));
        let index = storage.load_index();
        assert_eq!(index.entries.len(), 1);
        assert_eq!(index.entries[0], entry);
        // update existing
        let mut updated = entry.clone();
        updated.size = 999;
        assert!(storage.add_to_index(updated.clone()));
        assert_eq!(storage.load_index().entries.len(), 1);
        assert_eq!(storage.load_index().entries[0].size, 999);
        assert!(storage.remove_from_index("house.litematic"));
        assert!(storage.load_index().entries.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_files_are_listed_and_sanitized() {
        let dir = temp_dir("schemas");
        let storage = FileStorage::new(dir.clone());
        assert!(storage.write_schema_file("house", b"abc"));
        assert!(storage.write_schema_file("castle.litematic", b"def"));
        assert!(storage.write_schema_file("tower.schem", b"ghi"));
        assert_eq!(storage.read_schema_file("house"), Some(b"abc".to_vec()));
        assert_eq!(storage.read_schema_file("house.litematic"), Some(b"abc".to_vec()));
        assert_eq!(storage.read_schema_file("tower.schem"), Some(b"ghi".to_vec()));
        assert_eq!(
            storage.list_schema_files(),
            vec!["castle.litematic", "house.litematic", "tower.schem"]
        );
        // Path traversal is refused.
        assert!(storage.schema_path("../evil").is_none());
        assert!(storage.schema_path("sub/evil").is_none());
        assert!(storage.write_schema_file("../evil", b"x") == false);
        assert!(storage.schema_path("").is_none());
        assert_eq!(sanitize_schema_name("  my house "), Some("my house.litematic".into()));
        assert_eq!(sanitize_schema_name("house.schem"), Some("house.schem".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_round_trip() {
        let dir = temp_dir("config");
        let storage = FileStorage::new(dir.clone());
        let mut cfg = Config::default();
        cfg.ghost_opacity = 90;
        cfg.show_region_outline = false;
        cfg.show_block_outline = false;
        cfg.export_air = true;
        cfg.gui_scale = 2;
        assert!(storage.save_config(&cfg));
        let loaded = storage.load_config().unwrap();
        assert_eq!(loaded.ghost_opacity, 90);
        assert!(!loaded.show_region_outline);
        assert!(!loaded.show_block_outline);
        assert!(loaded.export_air);
        assert_eq!(loaded.gui_scale, 2);
        assert_eq!(loaded.ghost_opacity, cfg.ghost_opacity);
        assert_eq!(loaded.easy_place_throttle, cfg.easy_place_throttle);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
