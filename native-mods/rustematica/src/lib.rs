//! Rustematica вЂ” native Rust РјРѕРґ СЃС…РµРј РїРѕСЃС‚СЂРѕРµРє РґР»СЏ Horizon.

pub mod commands;
pub mod config;
pub mod editor;
pub mod errors;
pub mod gui;
pub mod hotkeys;
pub mod i18n;
pub mod ids;
pub mod keybinds;
pub mod interaction;
pub mod json;
pub mod material_list;
pub mod placement;
pub mod persistence;
mod platform_paths;
pub mod render;
pub mod schema_files;
#[cfg(target_os = "ios")]
mod ios_files;
pub mod schematic;
pub mod state;
pub mod compare;
pub mod screens;
pub mod version_compat;

#[cfg(test)]
mod integration_tests;

pub use config::Config;

use std::sync::{Arc, Mutex};

use mod_api::{self, Hooks};
use uuid::Uuid;

#[cfg(test)]
use crate::compare::block_state::CellStatus;
use crate::compare::report::ComparisonReport;
use crate::compare::scan::{scan_placement_detailed, HostWorldProvider, ScanProgress};
use crate::gui::{
    apply_scroll, ensure_materials_cache, hit_test_gui, prepare_materials_cache, render_gui,
    GuiAction, SCROLL_BUTTON_STEP, TAB_COUNT, WHEEL_STEP,
};
use crate::i18n::{either, pick, Lang};
use crate::interaction::easy_place::PlaceTarget;
use crate::placement::placement::{ComparisonMode, LayerMode, Placement, PlacementMode, RenderStyle};
use crate::schematic::transform::LocalBlockPos;
use crate::state::{ComparisonCache, ModState};

/// РћСЃРЅРѕРІРЅРѕР№ С…СѓРєРё РјРѕРґР°.
#[derive(Default)]
pub struct SchematicHooks {
    /// Global mod state.
    state: Arc<Mutex<ModState>>,
    /// Debounce state for the section-mesh scene.
    section_sync: Mutex<SectionSync>,
}

#[derive(Default)]
struct SectionSync {
    last_key: Option<u64>,
    pending_key: Option<u64>,
    pending_since: Option<std::time::Instant>,
}

/// ID РјРѕРґР° РґР»СЏ С…СѓРєРѕРІ Horizon.
pub const ID: &str = "rustematica";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const MOD_ID: &str = ID;

/// Р Р°РґРёСѓСЃ РѕС‚РѕР±СЂР°Р¶РµРЅРёСЏ РїСЂРёР·СЂР°С‡РЅС‹С… Р±Р»РѕРєРѕРІ (РІ Р±Р»РѕРєР°С…).
const GHOST_VIEW_DISTANCE: f64 = 96.0;
/// РњР°РєСЃРёРјСѓРј ghost-Р±Р»РѕРєРѕРІ, СЃРѕР±РёСЂР°РµРјС‹С… Р·Р° РєР°РґСЂ (СЃРѕРІРїР°РґР°РµС‚ СЃ Р±СЋРґР¶РµС‚РѕРј
/// model instances РІ Horizon Рё РѕРіСЂР°РЅРёС‡РёРІР°РµС‚ СЂР°Р±РѕС‚Сѓ СЂРµРЅРґРµСЂР° РЅР° РѕРіСЂРѕРјРЅС‹С… СЃС…РµРјР°С…).
/// Nearest visible ghost blocks drawn with their full textured block models.
/// Farther blocks use the much cheaper flat-quad silhouette path so huge
/// schematics stay close to the game's uncapped frame rate.
/// Up to this many visible blocks the whole ghost stays fully textured.
/// Quads kept free for fallback cubes of detailed blocks after the LOD mesh.
/// РРЅС‚РµСЂРІР°Р» Р°РІС‚Рѕ-РїСЂРѕРІРµСЂРєРё РјРёСЂР° РІ С‚РёРєР°С… (РѕРєРѕР»Рѕ 2 СЃРµРєСѓРЅРґ).
const AUTO_VERIFY_TICKS: i32 = 40;
/// Р‘СЋРґР¶РµС‚ СЃС‹СЂС‹С… РєР»РµС‚РѕРє Р°РІС‚Рѕ-РїСЂРѕРІРµСЂРєРё Р·Р° РѕРґРёРЅ РєР»РёРµРЅС‚СЃРєРёР№ С‚РёРє.
const AUTO_VERIFY_CELLS_PER_TICK: usize = 4096;
/// Р”РѕРїРѕР»РЅРёС‚РµР»СЊРЅС‹Р№ Р»РёРјРёС‚ РІСЂРµРјРµРЅРё РЅР° Р°РІС‚Рѕ-РїСЂРѕРІРµСЂРєСѓ Р·Р° С‚РёРє (РјСЃ), С‡С‚РѕР±С‹
/// РјРµРґР»РµРЅРЅС‹Рµ host-РІС‹Р·РѕРІС‹ РЅР° РѕРіСЂРѕРјРЅС‹С… СЃС…РµРјР°С… РЅРµ РІС‹Р·С‹РІР°Р»Рё С„СЂРёР·С‹.
const AUTO_VERIFY_TICK_BUDGET_MS: u128 = 1;
/// Р Р°Р·РјРµСЂ РѕРґРЅРѕРіРѕ РЅРµРґРµР»РёРјРѕРіРѕ РїРѕРґ-С€Р°РіР° Р°РІС‚Рѕ-РїСЂРѕРІРµСЂРєРё (РєР»РµС‚РѕРє).
const AUTO_VERIFY_SUBSTEP_CELLS: usize = 256;
/// РРЅС‚РµСЂРІР°Р» Р°РІС‚Рѕ-РѕР±РЅРѕРІР»РµРЅРёСЏ СЃС…РµРј РёР· РїР°РїРєРё `schemas/` РІ С‚РёРєР°С… (РѕРєРѕР»Рѕ 2 СЃРµРєСѓРЅРґ).
const AUTO_SCHEMA_REFRESH_TICKS: i32 = 40;
/// РЁР°Рі РёР·РјРµРЅРµРЅРёСЏ РїСЂРѕР·СЂР°С‡РЅРѕСЃС‚Рё.
const OPACITY_STEP: i32 = 15;

/// Определить эффективный язык интерфейса по `config.json` и языку игры.
/// Вызывать только в мире: `client_session()` недоступен в фазе Setup.
fn refresh_ui_language(host: &dyn mod_api::ClientHost, state: &mut ModState) {
    let setting = state.config.get().language;
    let game = host.client_session().client_language();
    state.ui_language = crate::i18n::resolve_language(&setting, game.as_deref());
}

/// Язык интерфейса только по `config.json` (без обращения к игровой сессии);
/// безопасно в `client_setup`, где мир ещё не создан.
fn refresh_ui_language_from_config(state: &mut ModState) {
    let setting = state.config.get().language;
    state.ui_language = crate::i18n::resolve_language(&setting, None);
}

fn short_uuid(id: &Uuid) -> String {
    id.to_string().chars().take(8).collect()
}

fn short_dim(dim: &str) -> &str {
    dim.strip_prefix("minecraft:").unwrap_or(dim)
}

/// Collect candidate standalone model ids for every block referenced by the
/// loaded schematics. The host's block registry is handled separately in
/// `standalone_models`, so schematics loaded later also have candidates.
fn dye_rgb(name: &str) -> u32 {
    match name {
        "white" => 0xE8ECEC,
        "orange" => 0xE07820,
        "magenta" => 0xC050C0,
        "light_blue" => 0x6AA8D8,
        "yellow" => 0xE0C030,
        "lime" => 0x80C030,
        "pink" => 0xE890A8,
        "gray" => 0x4A5058,
        "light_gray" => 0x9AA0A0,
        "cyan" => 0x208890,
        "purple" => 0x7A30A8,
        "blue" => 0x3038A8,
        "brown" => 0x704020,
        "green" => 0x4A7020,
        "red" => 0xA82820,
        "black" => 0x202428,
        _ => 0xC0C0C0,
    }
}

/// РџСЂРёР±Р»РёР·РёС‚РµР»СЊРЅС‹Р№ С†РІРµС‚ РґР»СЏ fallback-РєСѓР±Р° (РїРѕР»СѓРїСЂРѕР·СЂР°С‡РЅС‹Рµ РјРѕРґРµР»Рё РІСЂРѕРґРµ СЃС‚РµРєР»Р°).
pub(crate) fn approximate_block_rgb(block_id: &str) -> Option<u32> {
    if block_id == "minecraft:glass" {
        return Some(0xDCECF0);
    }
    if let Some(path) = block_id.strip_prefix("minecraft:") {
        if let Some(dye) = path.strip_suffix("_stained_glass") {
            return Some(dye_rgb(dye));
        }
    }
    match block_id {
        "minecraft:tinted_glass" => Some(0x302838),
        "minecraft:ice" | "minecraft:packed_ice" | "minecraft:frosted_ice" | "minecraft:blue_ice" => {
            Some(0x9BB8F0)
        }
        "minecraft:water" | "minecraft:flowing_water" => Some(0x3F76E4),
        "minecraft:lava" | "minecraft:flowing_lava" => Some(0xE06010),
        "minecraft:slime_block" => Some(0x80C070),
        "minecraft:honey_block" => Some(0xF0A020),
        _ => None,
    }
}

/// Р¦РІРµС‚ fallback-РєСѓР±Р°: СЃС‚Р°С‚СѓСЃ СЃСЂР°РІРЅРµРЅРёСЏ, РёРЅР°С‡Рµ С†РІРµС‚ РјР°С‚РµСЂРёР°Р»Р° (СЃС‚РµРєР»Рѕ Рё С‚.Рї.).
#[cfg(test)]
fn effective_ghost_alpha(status: Option<CellStatus>, alpha: u8) -> u8 {
    render::ghost_alpha(status, alpha)
}

#[cfg(test)]
fn ghost_model_tint(status: Option<CellStatus>, alpha: u8) -> u32 {
    let alpha = render::ghost_alpha(status, alpha);
    ((alpha as u32) << 24) | render::status_rgb(status)
}
fn player_position(host: &dyn mod_api::ClientHost) -> Option<[f64; 3]> {
    host.local_player()
        .and_then(|p| p.entity().position(host))
}

fn player_origin(host: &dyn mod_api::ClientHost) -> Option<LocalBlockPos> {
    player_position(host).map(|p| {
        LocalBlockPos::new(p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32)
    })
}

fn player_world_y(host: &dyn mod_api::ClientHost) -> Option<i32> {
    player_position(host).map(|p| p[1].floor() as i32)
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn safe_world_folder(folder: &str) -> bool {
    !folder.is_empty()
        && folder != "."
        && folder != ".."
        && !folder.contains('/')
        && !folder.contains('\\')
        && !folder.contains(':')
        && !folder.contains('\0')
}

/// Resolve where the current world keeps its schematic placements.
///
/// A local/integrated world stores them inside the world itself:
/// `<instance>/saves/<save_folder>/rustematica/schematics.json`.
/// External servers have no world folder on this side, so they get a
/// per-server file under `<storage>/worlds/<server>-<hash>/rustematica/...`
/// (still never shared with another world).
fn resolve_world_storage(
    host: &dyn mod_api::ClientHost,
    storage_base: &std::path::Path,
) -> (Option<std::path::PathBuf>, Option<String>) {
    let server = host.client_session().client_server();
    if let Some(folder) = server.as_ref().and_then(|s| s.save_folder.as_deref()) {
        if safe_world_folder(folder) {
            let world_dir = host.instance_dir().join("saves").join(folder);
            let path = crate::persistence::world_state_path(&world_dir);
            return (Some(path), Some(format!("saves/{folder}")));
        }
    }
    let key = server
        .as_ref()
        .and_then(|s| s.address.clone())
        .or_else(|| server.as_ref().and_then(|s| s.name.clone()));
    if let Some(key) = key {
        let hash = fnv1a64(key.as_bytes());
        let mut slug = String::new();
        for ch in key.chars() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                slug.push(ch);
            } else if ch == ':' {
                slug.push('_');
            }
            if slug.len() >= 32 {
                break;
            }
        }
        if slug.is_empty() {
            slug.push_str("server");
        }
        let dir = storage_base
            .join("worlds")
            .join(format!("{slug}-{hash:016x}"));
        let path = crate::persistence::world_state_path(&dir);
        return (Some(path), Some(format!("server {key}")));
    }
    (None, None)
}

/// Full-brightness MapColor RGB for the 26.3 API, which exposes only the id.
pub(crate) fn map_palette_rgb(map_id: u8) -> Option<u32> {
    // Same palette as horizon-items/src/blocks.rs::MAP_COLORS. Shade 2 uses
    // these channels unchanged. Id 0 is NONE; unknown ids use caller fallbacks.
    const MAP_COLORS: [u32; 62] = [
        0, 8368696, 16247203, 13092807, 16711680, 10526975, 10987431, 31744, 16777215, 10791096,
        9923917, 7368816, 4210943, 9402184, 16776437, 14188339, 11685080, 6724056, 15066419, 8375321,
        15892389, 5000268, 10066329, 5013401, 8339378, 3361970, 6704179, 6717235, 10040115, 1644825,
        16445005, 6085589, 4882687, 55610, 8476209, 7340544, 13742497, 10441252, 9787244, 7367818,
        12223780, 6780213, 10505550, 3746083, 8874850, 5725276, 8014168, 4996700, 4993571, 5001770,
        9321518, 2430480, 12398641, 9715553, 6035741, 1474182, 3837580, 5647422, 1356933, 6579300,
        14200723, 8365974,
    ];
    if map_id == 0 {
        return None;
    }
    MAP_COLORS.get(usize::from(map_id)).copied()
}

fn preview_entry_rgb(host: &dyn mod_api::ClientHost, entry: &crate::schematic::palette::PaletteEntry) -> u32 {
    let state_string = entry.state_string();
    let states = mod_api::HostBlockStates::block_states(host);
    if let Some(block_state) = host.block_state_id(&state_string) {
        if let Some(map_id) = states.map_color(block_state) {
            if let Some(rgb) = map_palette_rgb(map_id) {
                return rgb;
            }
        }
    }
    if let Some(rgb) = approximate_block_rgb(&entry.block_id) {
        return rgb;
    }
    // Deterministic readable colour for unknown/modded states.
    let mut hash = 2_166_136_261u32;
    for byte in entry.block_id.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(16_777_619);
    }
    let r = 110 + ((hash >> 16) & 0x3F);
    let g = 110 + ((hash >> 8) & 0x3F);
    let b = 110 + (hash & 0x3F);
    (r << 16) | (g << 8) | b
}

/// Build and upload the selected schema's preview while the mod menu is open.
fn ensure_schema_preview(host: &mut dyn mod_api::ClientHost, state: &mut ModState) {
    let Some(key) = state.selected_schema.clone() else {
        state.preview_cache = None;
        return;
    };
    let Some(schema) = state.schemas.get(&key).cloned() else {
        state.preview_cache = None;
        return;
    };
    let size = render::preview::PREVIEW_SIZE;
    let cache_key = format!("{key}:{:x}:{size}", Arc::as_ptr(&schema) as usize);
    let needs_build = state
        .preview_cache
        .as_ref()
        .is_none_or(|cache| cache.key != cache_key);
    if needs_build {
        let rgba = {
            let host_ref: &dyn mod_api::ClientHost = &*host;
            render::preview::build_schematic_preview(&schema, size, |entry| {
                preview_entry_rgb(host_ref, entry)
            })
        };
        state.preview_cache = Some(render::preview::PreviewCache {
            key: cache_key,
            schema_key: key,
            width: size,
            height: size,
            rgba,
            uploaded: false,
        });
    }
    if let Some(cache) = state.preview_cache.as_mut() {
        if !cache.uploaded
            && !cache.rgba.is_empty()
            && host.mod_image(cache.width, cache.height, &cache.rgba)
        {
            cache.uploaded = true;
        }
    }
}

/// Р—Р°РїРёСЃР°С‚СЊ РєСЂР°С‚РєРёР№ РѕС‚С‡С‘С‚ Рѕ СЃС…РµРјР°С… РІ `<storage>/debug.log` РґР»СЏ РґРёР°РіРЅРѕСЃС‚РёРєРё.
fn write_schema_debug_log(state: &ModState, summary: &crate::state::SchemaSyncSummary) {
    let mut log = String::new();
    log.push_str(&format!(
        "schemas_dir: {}\n",
        state.storage.schemas_dir().display()
    ));
    log.push_str(&format!("index entries: {}\n", state.schema_index.entries.len()));
    let mut keys: Vec<&String> = state.schemas.keys().collect();
    keys.sort();
    for key in keys {
        if let Some(schema) = state.schemas.get(key) {
            log.push_str(&format!(
                "OK {} -> regions={} blocks={}\n",
                key,
                schema.region_count(),
                schema.total_block_count()
            ));
        }
    }
    for (file, error) in &summary.failed {
        log.push_str(&format!("ERR {} -> {}\n", file, error));
    }
    log.push_str(&format!("loaded in cache: {}\n", state.schemas.len()));
    let path = state.storage.base_dir.join("debug.log");
    let _ = std::fs::write(path, log);
}

/// РџРѕР»РЅРѕСЃС‚СЊСЋ РїРµСЂРµС‡РёС‚Р°С‚СЊ СЃС…РµРјС‹ РёР· storage Рё РЅРѕСЂРјР°Р»РёР·РѕРІР°С‚СЊ РёС… palette states
/// РїРѕ block metadata Р·Р°РїСѓС‰РµРЅРЅРѕР№ РёРіСЂС‹.
fn load_all_schemas_with_host(
    host: &dyn mod_api::ClientHost,
    state: &mut ModState,
) -> crate::state::SchemaSyncSummary {
    let summary = state.sync_schemas_from_folder(Some(host), true);
    write_schema_debug_log(state, &summary);
    summary
}

/// Copy a schematic chosen in the file dialog into the schemas folder, load
/// it immediately and select it for the next Add placement.
fn finish_schema_import(host: &dyn mod_api::ClientHost, state: &mut ModState, source: &std::path::Path) {
    use crate::schema_files::ImportOutcome;
    let lang = state.ui_language;
    let schemas_dir = state.storage.schemas_dir();
    match crate::schema_files::import_schema_file(source, &schemas_dir) {
        Ok(ImportOutcome::Imported { dest, file_name }) => {
            let summary = load_all_schemas_with_host(host, state);
            if let Some((_, why)) = summary.failed.iter().find(|(file, _)| file == &file_name) {
                let _ = std::fs::remove_file(&dest);
                state.status_message = Some(either(
                    lang,
                    format!("Import failed: {file_name} could not be loaded: {why}"),
                    format!("Ошибка импорта: не удалось загрузить {file_name}: {why}"),
                ));
                return;
            }
            let selected = state.select_schema(&file_name);
            if selected {
                let _ = state.save_persistent_state();
                ensure_materials_cache(state);
            }
            state.status_message = Some(if lang == Lang::Ru {
                format!(
                    "Импортировано {file_name} в схемы{}. Нажмите Добавить размещение.",
                    if selected { " и схема выбрана" } else { "" }
                )
            } else {
                format!(
                    "Imported {file_name} into schemas{}. Press Add placement.",
                    if selected { " and selected it" } else { "" }
                )
            });
        }
        Ok(ImportOutcome::AlreadyPresent { file_name }) => {
            let _ = load_all_schemas_with_host(host, state);
            let selected = state.select_schema(&file_name);
            if selected {
                let _ = state.save_persistent_state();
                ensure_materials_cache(state);
            }
            state.status_message = Some(if lang == Lang::Ru {
                format!(
                    "{file_name} уже есть в папке схем{}",
                    if selected { " (схема выбрана)" } else { "" }
                )
            } else {
                format!(
                    "{file_name} is already in the schemas folder{}",
                    if selected { " (selected)" } else { "" }
                )
            });
        }
        Err(why) => {
            state.status_message = Some(either(
                lang,
                format!("Import failed: {why}"),
                format!("Ошибка импорта: {why}"),
            ));
        }
    }
}

/// РђРІС‚Рѕ-РѕР±РЅРѕРІР»РµРЅРёРµ СЃС…РµРј РёР· РїР°РїРєРё: РїРµСЂРµС‡РёС‚С‹РІР°РµС‚ С‚РѕР»СЊРєРѕ РЅРѕРІС‹Рµ/РёР·РјРµРЅС‘РЅРЅС‹Рµ С„Р°Р№Р»С‹
/// Рё РІС‹РіСЂСѓР¶Р°РµС‚ РёСЃС‡РµР·РЅСѓРІС€РёРµ.
fn auto_refresh_schemas_with_host(
    host: &dyn mod_api::ClientHost,
    state: &mut ModState,
) -> crate::state::SchemaSyncSummary {
    let summary = state.sync_schemas_from_folder(Some(host), false);
    if summary.changed() {
        write_schema_debug_log(state, &summary);
    }
    summary
}

// в”Ђв”Ђв”Ђ РџСЂРѕРІРµСЂРєР° РјРёСЂР° в”Ђв”Ђв”Ђ

/// РџСЂРѕРІРµСЂРёС‚СЊ СЂР°Р·РјРµС‰РµРЅРёРµ РїРѕ С‚РµРєСѓС‰РµРјСѓ РјРёСЂСѓ Рё СЃРѕС…СЂР°РЅРёС‚СЊ СЂРµР·СѓР»СЊС‚Р°С‚ РІ РєСЌС€.
fn verify_placement(host: &dyn mod_api::ClientHost, state: &mut ModState, id: Uuid) -> bool {
    // Р СѓС‡РЅР°СЏ РїСЂРѕРІРµСЂРєР° Р·Р°РјРµРЅСЏРµС‚ РѕС‚Р»РѕР¶РµРЅРЅСѓСЋ Р°РІС‚Рѕ-РїСЂРѕРІРµСЂРєСѓ СЌС‚РѕРіРѕ СЂР°Р·РјРµС‰РµРЅРёСЏ.
    state.cancel_auto_verify(Some(id));
    let Some(pl) = state.placement_clone(id) else {
        return false;
    };
    if pl.dimension != state.dimension {
        let lang = state.ui_language;
        state.status_message = Some(either(
            lang,
            format!(
                "Verify: placement is in {}, current dimension is {}",
                short_dim(&pl.dimension),
                short_dim(&state.dimension)
            ),
            format!(
                "Проверка: размещение в {}, текущее измерение {}",
                short_dim(&pl.dimension),
                short_dim(&state.dimension)
            ),
        ));
        return false;
    }
    let dim = state.dimension.clone();
    let Some(provider) = HostWorldProvider::new(host, &dim) else {
        state.status_message = Some(
            pick(
                state.ui_language,
                "Verify: world is not loaded yet",
                "Проверка: мир ещё не загружен",
            )
            .into(),
        );
        return false;
    };
    let py = player_world_y(host);
    let (chunks, cells) = scan_placement_detailed(&pl, &provider, py);
    let report = ComparisonReport::from_chunk_results(chunks);
    let fingerprint = crate::compare::scan::cells_fingerprint(&cells);
    state.comparisons.insert(
        id,
        ComparisonCache {
            report,
            cells,
            dimension: dim,
            fingerprint,
        },
    );
    true
}

/// РџСЂРѕРґРІРёРЅСѓС‚СЊ РїРѕС€Р°РіРѕРІСѓСЋ Р°РІС‚Рѕ-РїСЂРѕРІРµСЂРєСѓ РЅР° РѕРґРёРЅ С‚РёРє (РѕРіСЂР°РЅРёС‡РµРЅРЅС‹Р№ Р±СЋРґР¶РµС‚
/// РєР»РµС‚РѕРє Рё РІСЂРµРјРµРЅРё). Р РµР·СѓР»СЊС‚Р°С‚ РїРѕРїР°РґР°РµС‚ РІ РєСЌС€ С‚РѕР»СЊРєРѕ РїРѕ Р·Р°РІРµСЂС€РµРЅРёРё СЃРєР°РЅР°.
fn advance_auto_verify_tick(host: &dyn mod_api::ClientHost, state: &mut ModState) {
    if state.auto_verify_progress.is_none() {
        while let Some(id) = state.auto_verify_queue.pop() {
            let Some(pl) = state.placement_clone(id) else {
                continue;
            };
            if pl.dimension != state.dimension {
                continue;
            }
            let dim = state.dimension.clone();
            let Some(provider) = HostWorldProvider::new(host, &dim) else {
                return;
            };
            let py = player_world_y(host);
            state.auto_verify_progress = Some(ScanProgress::new(pl, &provider, py));
            break;
        }
    }
    let Some(mut progress) = state.auto_verify_progress.take() else {
        return;
    };
    let dim = state.dimension.clone();
    let Some(provider) = HostWorldProvider::new(host, &dim) else {
        state.auto_verify_progress = Some(progress);
        return;
    };
    let started = std::time::Instant::now();
    let mut budget = AUTO_VERIFY_CELLS_PER_TICK;
    let mut done = false;
    while budget > 0 {
        let step = budget.min(AUTO_VERIFY_SUBSTEP_CELLS);
        done = progress.advance(&provider, step);
        budget = budget.saturating_sub(step);
        if done {
            break;
        }
        if started.elapsed().as_millis() >= AUTO_VERIFY_TICK_BUDGET_MS {
            break;
        }
    }
    if done {
        let id = progress.placement_id();
        let (chunks, cells) = progress.into_result();
        let report = ComparisonReport::from_chunk_results(chunks);
        let fingerprint = crate::compare::scan::cells_fingerprint(&cells);
        state.comparisons.insert(
            id,
            ComparisonCache {
                report,
                cells,
                dimension: dim,
                fingerprint,
            },
        );
    } else {
        state.auto_verify_progress = Some(progress);
    }
}

fn report_summary(report: &ComparisonReport) -> String {
    format!(
        "{} {:.0}% | ok {} miss {} wrong {} state {} extra {}",
        report.primary_status(),
        report.completion_percent(),
        report.matches,
        report.missing,
        report.wrong_blocks,
        report.wrong_states,
        report.extras
    )
}

// в”Ђв”Ђв”Ђ РЎР»РѕРё Рё СЃС‚РёР»Рё в”Ђв”Ђв”Ђ

fn placement_max_layer(pl: &Placement) -> i32 {
    pl.schematic
        .bounds()
        .map(|b| (b.4 - b.1).max(0))
        .unwrap_or(0)
}

fn layer_anchor(pl: &Placement) -> i32 {
    match &pl.layer_mode {
        LayerMode::Single { layer } => *layer,
        LayerMode::Range { min_layer, .. } => *min_layer,
        LayerMode::AllAbove { min_layer } => *min_layer,
        LayerMode::AllBelow { max_layer } => *max_layer,
        _ => 0,
    }
}

fn step_placement_layer(pl: &mut Placement, delta: i32) {
    let max = placement_max_layer(pl);
    let current = match &pl.layer_mode {
        LayerMode::Single { layer } => *layer,
        _ => layer_anchor(pl),
    };
    let next = (current + delta).clamp(0, max);
    pl.layer_mode = LayerMode::Single { layer: next };
}

fn normalize_layer_mode(mode: LayerMode, max: i32) -> LayerMode {
    match mode {
        LayerMode::Single { layer } => LayerMode::Single {
            layer: layer.clamp(0, max),
        },
        LayerMode::Range {
            min_layer,
            max_layer,
        } => {
            let lo = min_layer.clamp(0, max);
            let hi = max_layer.clamp(0, max);
            LayerMode::Range {
                min_layer: lo.min(hi),
                max_layer: lo.max(hi),
            }
        }
        LayerMode::AllAbove { min_layer } => LayerMode::AllAbove {
            min_layer: min_layer.clamp(0, max),
        },
        LayerMode::AllBelow { max_layer } => LayerMode::AllBelow {
            max_layer: max_layer.clamp(0, max),
        },
        other => other,
    }
}

fn placement_range_shrink(pl: &mut Placement) {
    let max = placement_max_layer(pl);
    let anchor = layer_anchor(pl).clamp(0, max);
    pl.layer_mode = match &pl.layer_mode {
        LayerMode::Range {
            min_layer,
            max_layer,
        } => {
            let lo = (*min_layer).min(*max_layer).clamp(0, max);
            let hi = (*min_layer).max(*max_layer).clamp(0, max);
            LayerMode::Range {
                min_layer: lo,
                max_layer: if hi > lo { hi - 1 } else { hi },
            }
        }
        LayerMode::Single { layer } => {
            let lo = (*layer).clamp(0, max);
            LayerMode::Range {
                min_layer: lo,
                max_layer: lo,
            }
        }
        _ => LayerMode::Range {
            min_layer: anchor,
            max_layer: anchor,
        },
    };
}

fn placement_range_expand(pl: &mut Placement) {
    let max = placement_max_layer(pl);
    let anchor = layer_anchor(pl).clamp(0, max);
    pl.layer_mode = match &pl.layer_mode {
        LayerMode::Range {
            min_layer,
            max_layer,
        } => {
            let lo = (*min_layer).min(*max_layer).clamp(0, max);
            let hi = (*min_layer).max(*max_layer).clamp(0, max);
            LayerMode::Range {
                min_layer: lo,
                max_layer: (hi + 1).min(max),
            }
        }
        LayerMode::Single { layer } => {
            let lo = (*layer).clamp(0, max);
            LayerMode::Range {
                min_layer: lo,
                max_layer: (lo + 2).min(max),
            }
        }
        _ => LayerMode::Range {
            min_layer: anchor,
            max_layer: (anchor + 2).min(max),
        },
    };
}

fn next_render_style(style: &RenderStyle) -> RenderStyle {
    match style {
        RenderStyle::All => RenderStyle::Missing,
        RenderStyle::Missing => RenderStyle::WrongBlock,
        RenderStyle::WrongBlock => RenderStyle::RegionOutline,
        RenderStyle::RegionOutline => RenderStyle::OriginMarker,
        RenderStyle::OriginMarker => RenderStyle::All,
    }
}

fn next_comparison_mode(mode: &ComparisonMode) -> ComparisonMode {
    match mode {
        ComparisonMode::Off => ComparisonMode::On,
        ComparisonMode::On => ComparisonMode::OnHighlight,
        ComparisonMode::OnHighlight => ComparisonMode::Off,
    }
}

// в”Ђв”Ђв”Ђ Easy Place в”Ђв”Ђв”Ђ

/// Р‘Р»РѕРє, СЃРѕСЃРµРґРЅРёР№ СЃ РіСЂР°РЅСЊСЋ, РІ РєРѕС‚РѕСЂСѓСЋ РїРѕРїР°Р» Р»СѓС‡ РІР·РіР»СЏРґР°.
pub fn adjacent_target_from_hit(
    bx: i32,
    by: i32,
    bz: i32,
    hx: f64,
    hy: f64,
    hz: f64,
) -> (i32, i32, i32) {
    let fx = (hx - bx as f64).clamp(0.0, 1.0);
    let fy = (hy - by as f64).clamp(0.0, 1.0);
    let fz = (hz - bz as f64).clamp(0.0, 1.0);
    let dx = fx.min(1.0 - fx);
    let dy = fy.min(1.0 - fy);
    let dz = fz.min(1.0 - fz);
    if dx <= dy && dx <= dz {
        (bx + if fx < 0.5 { -1 } else { 1 }, by, bz)
    } else if dy <= dz {
        (bx, by + if fy < 0.5 { -1 } else { 1 }, bz)
    } else {
        (bx, by, bz + if fz < 0.5 { -1 } else { 1 })
    }
}

/// РљР°РЅРґРёРґР°С‚С‹ ID РїСЂРµРґРјРµС‚Р° РІ РёРЅРІРµРЅС‚Р°СЂРµ РґР»СЏ Р±Р»РѕРєР° СЃС…РµРјС‹.
pub fn item_candidates(block_id: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |id: String| {
        if !out.contains(&id) {
            out.push(id);
        }
    };
    push(block_id.to_string());
    let path = block_id.strip_prefix("minecraft:").unwrap_or(block_id);
    if let Some(base) = path.strip_suffix("_wall_hanging_sign") {
        push(format!("minecraft:{base}_hanging_sign"));
    }
    if let Some(base) = path.strip_suffix("_wall_sign") {
        push(format!("minecraft:{base}_sign"));
    }
    if let Some(base) = path.strip_suffix("_wall_torch") {
        push(format!("minecraft:{base}_torch"));
    }
    if let Some(base) = path.strip_suffix("_wall_fan") {
        push(format!("minecraft:{base}_fan"));
    }
    if let Some(base) = path.strip_suffix("_wall_banner") {
        push(format!("minecraft:{base}_banner"));
    }
    if path.ends_with("_wall_banner") || path.ends_with("_banner") {
        push("minecraft:banner".to_string());
    }
    if path.ends_with("_wall_sign") || path.ends_with("_sign") {
        push("minecraft:sign".to_string());
    }
    match block_id {
        "minecraft:redstone_wire" => push("minecraft:redstone".to_string()),
        "minecraft:tripwire" => push("minecraft:string".to_string()),
        "minecraft:wall_torch" => push("minecraft:torch".to_string()),
        "minecraft:water" | "minecraft:flowing_water" => {
            push("minecraft:water_bucket".to_string())
        }
        "minecraft:lava" | "minecraft:flowing_lava" => push("minecraft:lava_bucket".to_string()),
        "minecraft:farmland" | "minecraft:dirt_path" => push("minecraft:dirt".to_string()),
        "minecraft:snow_layer" => push("minecraft:snow".to_string()),
        "minecraft:cocoa" => push("minecraft:cocoa_beans".to_string()),
        "minecraft:kelp_plant" => push("minecraft:kelp".to_string()),
        "minecraft:big_dripleaf_stem" => push("minecraft:big_dripleaf".to_string()),
        "minecraft:cave_vines_plant" => push("minecraft:glow_berries".to_string()),
        "minecraft:cave_vines" => {
            push("minecraft:glow_berries".to_string());
            push("minecraft:cave_vines".to_string());
        }
        "minecraft:wall_mushroom" => push("minecraft:brown_mushroom".to_string()),
        _ => {}
    }
    out
}

fn placement_block_at(
    pl: &Placement,
    wx: i32,
    wy: i32,
    wz: i32,
    player_y: Option<i32>,
) -> Option<(String, String)> {
    if !pl.visible {
        return None;
    }
    let (sx, sy, sz) = pl.world_to_schematic(wx, wy, wz)?;
    let region = pl.schematic.region_at(sx, sy, sz)?;
    let layer = pl.layer_of_schematic_y(sy);
    if !pl.layer_matches(layer, player_y) {
        return None;
    }
    let palette_id = region.palette_id_at(sx, sy, sz)?;
    let entry = region.palette.get(palette_id)?;
    if entry.is_air() {
        return None;
    }
    Some((entry.block_id.clone(), entry.state_string().to_string()))
}

/// РќР°Р№С‚Рё Р±Р»РѕРє СЃС…РµРјС‹ РІ РјРёСЂРѕРІРѕР№ РїРѕР·РёС†РёРё (СЃРЅР°С‡Р°Р»Р° РІ С‚РµРєСѓС‰РµРј СЂР°Р·РјРµС‰РµРЅРёРё, Р·Р°С‚РµРј РІ РѕСЃС‚Р°Р»СЊРЅС‹С…).
fn schematic_block_at(
    state: &ModState,
    wx: i32,
    wy: i32,
    wz: i32,
    player_y: Option<i32>,
) -> Option<(String, String)> {
    let mut order: Vec<Uuid> = Vec::with_capacity(state.placements.len());
    if let Some(id) = state.current_placement {
        order.push(id);
    }
    for p in &state.placements {
        if let Ok(pl) = p.read() {
            if Some(pl.id) != state.current_placement {
                order.push(pl.id);
            }
        }
    }
    for id in order {
        let Some(pl) = state.placement_clone(id) else {
            continue;
        };
        if pl.dimension != state.dimension {
            continue;
        }
        if let Some(found) = placement_block_at(&pl, wx, wy, wz, player_y) {
            return Some(found);
        }
    }
    None
}

pub(crate) enum EasyPlacePrep {
    /// Р¦РµР»Рё РЅРµС‚: РѕР±С‹С‡РЅРѕРµ РґРµР№СЃС‚РІРёРµ РёРіСЂРѕРєР° РЅРµ С‚СЂРѕРіР°РµРј.
    NoTarget,
    /// РЎР»РѕС‚ РІС‹Р±СЂР°РЅ (РµСЃР»Рё РЅСѓР¶РЅРѕ), РІР°РЅРёР»СЊРЅС‹Р№ `key.use` РїРѕСЃС‚Р°РІРёС‚ РЅСѓР¶РЅС‹Р№ Р±Р»РѕРє.
    Ready,
    /// РќСѓР¶РЅРѕРіРѕ РїСЂРµРґРјРµС‚Р° РЅРµС‚ РІ С…РѕС‚Р±Р°СЂРµ РёР»Рё СЃР»РѕС‚ РЅРµРґРѕСЃС‚СѓРїРµРЅ: Р±Р»РѕРєРёСЂСѓРµРј `key.use`,
    /// РЅРѕ Easy Place РЅРµ РІС‹РєР»СЋС‡Р°РµРј вЂ” РѕРЅ Р·Р°СЂР°Р±РѕС‚Р°РµС‚ СЃР°Рј, РєРѕРіРґР° РїСЂРµРґРјРµС‚ РїРѕСЏРІРёС‚СЃСЏ.
    Blocked(String),
}

/// Read hotbar stacks through the 26.3 player menu without changing slots
/// until a matching item is found. Empty menu slots are represented by None.
fn find_hotbar_slot_with_item(host: &mut dyn mod_api::ClientHost, block_id: &str) -> Option<u8> {
    let candidates = item_candidates(block_id);
    let player = host.local_player()?;
    let menu = player.container_menu(host)?;
    // In 26.3 menu.kind is server-only. Read the 46-slot player inventory
    // only during gameplay; never interpret a container's slots as a hotbar.
    if host.current_screen().is_some() || menu.slot_count(host) != Some(46) {
        return None;
    }
    for slot in 0..9u8 {
        if let Some(Some(stack)) = menu.slot(host, 36 + slot as usize) {
            if stack_matches_candidates(host, &stack, &candidates) {
                if host.select_hotbar_slot(slot).is_ok() {
                    return Some(slot);
                }
            }
        }
    }
    None
}

fn stack_matches_candidates(
    host: &dyn mod_api::ClientHost,
    stack: &mod_api::ItemStack,
    candidates: &[String],
) -> bool {
    let item_id = stack.item().id(host);
    candidates.iter().any(|c| *c == item_id)
}

/// РђРІС‚РѕРІС‹Р±РѕСЂ РёР· РёРЅРІРµРЅС‚Р°СЂСЏ: РµСЃР»Рё РїСЂРµРґРјРµС‚Р° РЅРµС‚ РІ С…РѕС‚Р±Р°СЂРµ, РёС‰РµРј РµРіРѕ РІ РѕСЃРЅРѕРІРЅРѕРј
/// РёРЅРІРµРЅС‚Р°СЂРµ (СЃР»РѕС‚С‹ 9..=35 РјРµРЅСЋ РёРіСЂРѕРєР°) Рё РјРµРЅСЏРµРј РјРµСЃС‚Р°РјРё СЃ С‚РµРєСѓС‰РёРј СЃР»РѕС‚РѕРј
/// С…РѕС‚Р±Р°СЂР° РѕР±С‹С‡РЅС‹Рј menu-РєР»РёРєРѕРј (`Swap`). Р’РѕР·РІСЂР°С‰Р°РµС‚ true, РµСЃР»Рё РїСЂРµРґРјРµС‚ С‚РµРїРµСЂСЊ
/// РІ РІС‹Р±СЂР°РЅРЅРѕР№ СЂСѓРєРµ.
fn pull_item_from_inventory(host: &mut dyn mod_api::ClientHost, block_id: &str) -> bool {
    let candidates = item_candidates(block_id);
    let Some(player) = host.local_player() else {
        return false;
    };
    let Some(menu) = player.container_menu(host) else {
        return false;
    };
    if host.current_screen().is_some() || menu.slot_count(host) != Some(46) {
        return false;
    }
    let Some(selected) = player.selected_slot(host) else {
        return false;
    };
    if selected > 8 {
        return false;
    }
    let Some(slot_count) = menu.slot_count(host) else {
        return false;
    };
    let mut main_slot = None;
    for slot in 9..=35usize {
        if slot >= slot_count {
            break;
        }
        if let Some(Some(stack)) = menu.slot(host, slot) {
            if stack_matches_candidates(host, &stack, &candidates) {
                main_slot = Some(slot);
                break;
            }
        }
    }
    let Some(slot) = main_slot else {
        return false;
    };
    let submitted = menu.click(
        host,
        &[mod_api::MenuClick::Swap {
            slot,
            with: mod_api::SwapWith::Hotbar(selected as u8),
        }],
    );
    if !submitted {
        return false;
    }
    // РЎР»РѕС‚ С…РѕС‚Р±Р°СЂР° СѓР¶Рµ РІС‹Р±СЂР°РЅ; РїСЂРѕРІРµСЂСЏРµРј, С‡С‚Рѕ РєР»РёРµРЅС‚СЃРєР°СЏ РїСЂРµРґСЃРєР°Р·Р°РЅРЅР°СЏ СЂСѓРєР°
    // СЃРѕРґРµСЂР¶РёС‚ РЅСѓР¶РЅС‹Р№ РїСЂРµРґРјРµС‚ (СЃРµСЂРІРµСЂ РјРѕР¶РµС‚ РїРѕРїСЂР°РІРёС‚СЊ РїРѕР·Р¶Рµ).
    menu.slot(host, 36 + selected as usize)
        .flatten()
        .map(|stack| stack_matches_candidates(host, &stack, &candidates))
        .unwrap_or(false)
}

fn easy_place_notice(host: &mut dyn mod_api::ClientHost, state: &mut ModState, message: String) {
    if state.easy_place.last_error.as_deref() != Some(message.as_str()) {
        let _ = host.show_action_bar(mod_api::Text::literal(message.clone()));
    }
    state.easy_place.last_error = Some(message.clone());
    state.status_message = Some(message);
}

/// РџРѕРґРіРѕС‚РѕРІРёС‚СЊ Easy Place Рє РѕР±С‹С‡РЅРѕРјСѓ РЅР°Р¶Р°С‚РёСЋ `key.use` РёРіСЂРѕРєР°: РЅР°Р№С‚Рё Р±Р»РѕРє СЃС…РµРјС‹
/// РїРѕРґ РїСЂРёС†РµР»РѕРј, РїСЂРё РЅРµРѕР±С…РѕРґРёРјРѕСЃС‚Рё РІС‹Р±СЂР°С‚СЊ РЅСѓР¶РЅС‹Р№ СЃР»РѕС‚ С…РѕС‚Р±Р°СЂР°. РќРёРєР°РєРёС…
/// СЃРѕР±СЃС‚РІРµРЅРЅС‹С… РєР»РёРєРѕРІ РјРѕРґ РЅРµ РѕС‚РїСЂР°РІР»СЏРµС‚ вЂ” СѓСЃС‚Р°РЅРѕРІРєСѓ РґРµР»Р°РµС‚ РІР°РЅРёР»СЊРЅС‹Р№ `key.use`.
pub(crate) fn easy_place_prepare(
    host: &mut dyn mod_api::ClientHost,
    state: &mut ModState,
) -> EasyPlacePrep {
    if host.current_screen().is_some() {
        state.easy_place.target = None;
        return EasyPlacePrep::NoTarget;
    }
    let Some((_dist, hit)) = host.view_hit() else {
        state.easy_place.target = None;
        state.easy_place.last_error = None;
        return EasyPlacePrep::NoTarget;
    };
    let (tx, ty, tz) = adjacent_target_from_hit(
        hit.block_x,
        hit.block_y,
        hit.block_z,
        hit.x,
        hit.y,
        hit.z,
    );
    let py = player_world_y(host);
    let Some((block_id, _state_str)) = schematic_block_at(state, tx, ty, tz, py) else {
        state.easy_place.target = None;
        state.easy_place.last_error = None;
        return EasyPlacePrep::NoTarget;
    };

    if let Some(eye) = host
        .local_player()
        .and_then(|p| p.entity().eye_position(host))
    {
        let dx = (tx as f64 + 0.5) - eye[0];
        let dy = (ty as f64 + 0.5) - eye[1];
        let dz = (tz as f64 + 0.5) - eye[2];
        if (dx * dx + dy * dy + dz * dz).sqrt() > 5.6 {
            state.easy_place.target = None;
            return EasyPlacePrep::NoTarget;
        }
    }

    let found_hotbar = find_hotbar_slot_with_item(host, &block_id).is_some();
    if !found_hotbar && !pull_item_from_inventory(host, &block_id) {
        state.easy_place.target = None;
        let message = either(
            state.ui_language,
            format!(
                "Easy Place: no {} in inventory (waiting, Easy Place stays on)",
                block_id
            ),
            format!(
                "Easy Place: нет {} в инвентаре (ждём, Easy Place остаётся включён)",
                block_id
            ),
        );
        easy_place_notice(host, state, message.clone());
        return EasyPlacePrep::Blocked(message);
    }

    state.easy_place.target = Some(PlaceTarget::new(tx, ty, tz, block_id.clone()));
    if state.easy_place.last_error.take().is_some() {
        let _ = host.show_action_bar(mod_api::Text::literal(format!("Easy Place: {}", block_id)));
    }
    state.status_message = Some(either(
        state.ui_language,
        format!("Easy Place: {} at {}, {}, {}", block_id, tx, ty, tz),
        format!("Easy Place: {} в {}, {}, {}", block_id, tx, ty, tz),
    ));
    EasyPlacePrep::Ready
}

fn scroll_placement_into_view(state: &mut ModState) {
    const VISIBLE: usize = 2;
    let ids = state.placement_ids();
    if let Some(cur) = state.current_placement {
        if let Some(idx) = ids.iter().position(|id| *id == cur) {
            let max_scroll = ids.len().saturating_sub(VISIBLE);
            let scroll = state.ui_scroll[1].min(max_scroll);
            if idx < scroll {
                state.ui_scroll[1] = idx;
            } else if idx >= scroll + VISIBLE {
                state.ui_scroll[1] = (idx + 1).saturating_sub(VISIBLE).min(max_scroll);
            }
        }
    }
}

fn with_current_placement<F: FnOnce(&mut Placement)>(
    state: &mut ModState,
    f: F,
) -> Option<Uuid> {
    let id = state.current_placement?;
    if state.update_placement(id, f) {
        Some(id)
    } else {
        None
    }
}

fn apply_gui_action(
    host: &dyn mod_api::ClientHost,
    state: &mut ModState,
    action: GuiAction,
    view_size: [f32; 2],
) {
    apply_gui_action_inner(host, state, action, view_size);
    ensure_materials_cache(state);
}

fn apply_gui_action_inner(
    host: &dyn mod_api::ClientHost,
    state: &mut ModState,
    action: GuiAction,
    view_size: [f32; 2],
) {
    let lang = state.ui_language;
    let current_id = state.current_placement;
    match action {
        GuiAction::SwitchTab(tab) => {
            state.current_tab = tab.min(TAB_COUNT - 1);
        }
        GuiAction::ScrollUp => {
            apply_scroll(
                state,
                -(SCROLL_BUTTON_STEP as i32),
                view_size[0],
                view_size[1],
            );
        }
        GuiAction::ScrollDown => {
            apply_scroll(state, SCROLL_BUTTON_STEP as i32, view_size[0], view_size[1]);
        }
        GuiAction::SelectSchema(key) => {
            if state.select_schema(&key) {
                let _ = state.save_persistent_state();
                state.status_message = Some(either(
                    lang,
                    format!("Schema selected: {} (press Add placement)", key),
                    format!("Схема выбрана: {} (нажмите Добавить размещение)", key),
                ));
            }
        }
        GuiAction::AddPlacement => {
            let Some(origin) = player_origin(host) else {
                state.status_message = Some(
                    pick(
                        lang,
                        "Add placement: player position unavailable",
                        "Добавление: позиция игрока недоступна",
                    )
                    .into(),
                );
                return;
            };
            match state.add_selected_placement(origin) {
                Some(id) => {
                    state.current_placement = Some(id);
                    state.invalidate_comparison(id);
                    scroll_placement_into_view(state);
                    let _ = state.save_persistent_state();
                    state.status_message = Some(either(
                        lang,
                        format!(
                            "Added placement {} at {}, {}, {}",
                            short_uuid(&id),
                            origin.x,
                            origin.y,
                            origin.z
                        ),
                        format!(
                            "Добавлено размещение {} в {}, {}, {}",
                            short_uuid(&id),
                            origin.x,
                            origin.y,
                            origin.z
                        ),
                    ));
                }
                None => {
                    state.status_message = Some(
                        pick(
                            lang,
                            "Select a schema first (Schemas tab)",
                            "Сначала выберите схему (вкладка Схемы)",
                        )
                        .into(),
                    );
                }
            }
        }
        GuiAction::ReloadSchemas => {
            let summary = load_all_schemas_with_host(host, state);
            let count = state.schemas.len();
            let dir = state.storage.schemas_dir().display().to_string();
            state.status_message = Some(if lang == Lang::Ru {
                match summary.status_line() {
                    Some(detail) => format!("Перечитано схем: {} из {dir} ({detail})", count),
                    None => format!("Перечитано схем: {} из {dir}", count),
                }
            } else {
                match summary.status_line() {
                    Some(detail) => format!("Reloaded {} schema(s) from {dir} ({detail})", count),
                    None => format!("Reloaded {} schema(s) from {dir}", count),
                }
            });
        }
        GuiAction::ImportSchema => {
            let initial = crate::schema_files::dialog_initial_dir(&state.storage.schemas_dir());
            if crate::schema_files::start_pick_dialog(initial) {
                state.status_message = Some(
                    pick(
                        lang,
                        "Choose a .litematic or .schem file in the file dialog...",
                        "Выберите файл .litematic или .schem в диалоге...",
                    )
                    .into(),
                );
            } else {
                state.status_message = Some(
                    pick(
                        lang,
                        "Import: file dialog is already open",
                        "Импорт: диалог выбора файла уже открыт",
                    )
                    .into(),
                );
            }
        }
        GuiAction::OpenSchemasFolder => {
            let dir = state.storage.schemas_dir();
            match crate::schema_files::open_folder(&dir) {
                Ok(()) => {
                    state.status_message = Some(either(
                        lang,
                        format!("Opened schemas folder: {}", dir.display()),
                        format!("Открыта папка схем: {}", dir.display()),
                    ));
                }
                Err(error) => {
                    state.status_message = Some(either(
                        lang,
                        format!("Open schemas folder failed: {error}"),
                        format!("Не удалось открыть папку схем: {error}"),
                    ));
                }
            }
        }
        GuiAction::SelectPlacement(id) => {
            state.current_placement = Some(id);
            state.state_dirty = true;
            let _ = state.save_persistent_state();
            state.status_message = Some(either(
                lang,
                format!("Selected placement {}", short_uuid(&id)),
                format!("Выбрано размещение {}", short_uuid(&id)),
            ));
        }
        GuiAction::DeletePlacement => {
            let Some(id) = current_id else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
                return;
            };
            if state.remove_placement(id) {
                let _ = state.save_persistent_state();
                state.status_message = Some(either(
                    lang,
                    format!("Deleted placement {}", short_uuid(&id)),
                    format!("Удалено размещение {}", short_uuid(&id)),
                ));
            }
        }
        GuiAction::RotateCcw => {
            if let Some(id) = with_current_placement(state, |p| p.rotate_ccw()) {
                state.invalidate_comparison(id);
                let _ = state.save_persistent_state();
                let rot = state
                    .placement_clone(id)
                    .map(|p| p.rotation.degrees())
                    .unwrap_or(0);
                state.status_message = Some(either(
                    lang,
                    format!("Rotated {} to {} deg CCW", short_uuid(&id), rot),
                    format!("Повёрнуто {} на {}° против часовой", short_uuid(&id), rot),
                ));
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::RotateCw => {
            if let Some(id) = with_current_placement(state, |p| p.rotate_cw()) {
                state.invalidate_comparison(id);
                let _ = state.save_persistent_state();
                let rot = state
                    .placement_clone(id)
                    .map(|p| p.rotation.degrees())
                    .unwrap_or(0);
                state.status_message = Some(either(
                    lang,
                    format!("Rotated {} to {} deg CW", short_uuid(&id), rot),
                    format!("Повёрнуто {} на {}° по часовой", short_uuid(&id), rot),
                ));
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::Mirror => {
            if let Some(id) = with_current_placement(state, |p| p.toggle_mirror()) {
                state.invalidate_comparison(id);
                let _ = state.save_persistent_state();
                let mirror = state
                    .placement_clone(id)
                    .map(|p| p.mirror.as_str().to_string())
                    .unwrap_or_default();
                state.status_message = Some(either(
                    lang,
                    format!("Mirror {}: {}", short_uuid(&id), mirror),
                    format!("Отражение {}: {}", short_uuid(&id), mirror),
                ));
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::MoveToPlayer => {
            let Some(origin) = player_origin(host) else {
                state.status_message = Some(pick(lang, "Player position unavailable", "Позиция игрока недоступна").into());
                return;
            };
            let mut placed = origin;
            if let Some(id) = with_current_placement(state, |p| {
                placed = p.origin_for_world_min(origin);
                p.origin = placed;
            }) {
                state.invalidate_comparison(id);
                let _ = state.save_persistent_state();
                state.status_message = Some(either(
                    lang,
                    format!("Moved {} to {}, {}, {}", short_uuid(&id), placed.x, placed.y, placed.z),
                    format!("Перемещено {} в {}, {}, {}", short_uuid(&id), placed.x, placed.y, placed.z),
                ));
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::ToggleVisible => {
            if let Some(id) = with_current_placement(state, |p| p.toggle_visibility()) {
                let _ = state.save_persistent_state();
                let visible = state
                    .placement_clone(id)
                    .map(|p| p.visible)
                    .unwrap_or(false);
                state.status_message = Some(either(
                    lang,
                    format!(
                        "Placement {}: {}",
                        short_uuid(&id),
                        if visible { "visible" } else { "hidden" }
                    ),
                    format!(
                        "Размещение {}: {}",
                        short_uuid(&id),
                        if visible { "видимо" } else { "скрыто" }
                    ),
                ));
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::StyleNext => {
            if let Some(id) = with_current_placement(state, |p| {
                p.render_style = next_render_style(&p.render_style);
            }) {
                let _ = state.save_persistent_state();
                let style = state
                    .placement_clone(id)
                    .map(|p| p.render_style.as_str().to_string())
                    .unwrap_or_default();
                state.status_message = Some(either(
                    lang,
                    format!("Render style: {}", style),
                    format!("Стиль рендера: {}", style),
                ));
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::CompareNext => {
            if let Some(id) = with_current_placement(state, |p| {
                p.comparison_mode = next_comparison_mode(&p.comparison_mode);
            }) {
                let _ = state.save_persistent_state();
                let mode = state
                    .placement_clone(id)
                    .map(|p| p.comparison_mode.clone())
                    .unwrap_or(ComparisonMode::Off);
                if mode != ComparisonMode::Off {
                    if verify_placement(host, state, id) {
                        if let Some(cache) = state.comparisons.get(&id) {
                            state.status_message = Some(either(
                                lang,
                                format!("Verify ({}): {}", mode.as_str(), report_summary(&cache.report)),
                                format!("Проверка ({}): {}", mode.as_str(), report_summary(&cache.report)),
                            ));
                        }
                    }
                } else {
                    state.status_message = Some(pick(lang, "Compare mode: off", "Сравнение: выкл").into());
                }
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::RunVerify => {
            let Some(id) = current_id else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
                return;
            };
            if state
                .placement_clone(id)
                .map(|p| p.comparison_mode == ComparisonMode::Off)
                .unwrap_or(false)
            {
                state.update_placement(id, |p| p.comparison_mode = ComparisonMode::On);
            }
            let _ = state.save_persistent_state();
            if verify_placement(host, state, id) {
                if let Some(cache) = state.comparisons.get(&id) {
                    state.status_message = Some(either(
                        lang,
                        format!("Verify: {}", report_summary(&cache.report)),
                        format!("Проверка: {}", report_summary(&cache.report)),
                    ));
                }
            }
        }
        GuiAction::OpacityDown => {
            if with_current_placement(state, |p| {
                p.opacity = (p.opacity as i32 - OPACITY_STEP).clamp(0, 255) as u8;
            })
            .is_some()
            {
                let _ = state.save_persistent_state();
                let op = state.current_placement_clone().map(|p| p.opacity).unwrap_or(0);
                state.status_message = Some(either(
                    lang,
                    format!("Placement opacity: {}", op),
                    format!("Прозрачность размещения: {}", op),
                ));
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::OpacityUp => {
            if with_current_placement(state, |p| {
                p.opacity = (p.opacity as i32 + OPACITY_STEP).clamp(0, 255) as u8;
            })
            .is_some()
            {
                let _ = state.save_persistent_state();
                let op = state.current_placement_clone().map(|p| p.opacity).unwrap_or(0);
                state.status_message = Some(either(
                    lang,
                    format!("Placement opacity: {}", op),
                    format!("Прозрачность размещения: {}", op),
                ));
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::SetLayerMode(mode) => {
            if let Some(id) = with_current_placement(state, |p| {
                let max = placement_max_layer(p);
                p.layer_mode = normalize_layer_mode(mode, max);
            }) {
                state.invalidate_comparison(id);
                let _ = state.save_persistent_state();
                state.status_message = Some(pick(lang, "Layer mode updated", "Режим слоёв обновлён").into());
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::LayerDown | GuiAction::LayerUp => {
            let delta = if matches!(action, GuiAction::LayerUp) { 1 } else { -1 };
            if let Some(id) = with_current_placement(state, |p| step_placement_layer(p, delta)) {
                state.invalidate_comparison(id);
                let _ = state.save_persistent_state();
                let layer = state.current_placement_clone().map(|p| layer_anchor(&p)).unwrap_or(0);
                state.status_message = Some(either(
                    lang,
                    format!("Layer: {}", layer),
                    format!("Слой: {}", layer),
                ));
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::LayerToPlayer => {
            let Some(py) = player_world_y(host) else {
                state.status_message = Some(pick(lang, "Player position unavailable", "Позиция игрока недоступна").into());
                return;
            };
            if let Some(id) = with_current_placement(state, |p| {
                let max = placement_max_layer(p);
                let layer = p.layer_of_world_y(py).clamp(0, max);
                p.layer_mode = LayerMode::Single { layer };
            }) {
                state.invalidate_comparison(id);
                let _ = state.save_persistent_state();
                let layer = state.current_placement_clone().map(|p| layer_anchor(&p)).unwrap_or(0);
                state.status_message = Some(either(
                    lang,
                    format!("Layer from player Y {}: {}", py, layer),
                    format!("Слой по Y игрока {}: {}", py, layer),
                ));
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::RangeShrink | GuiAction::RangeExpand => {
            let expand = matches!(action, GuiAction::RangeExpand);
            if let Some(id) = with_current_placement(state, |p| {
                if expand {
                    placement_range_expand(p);
                } else {
                    placement_range_shrink(p);
                }
            }) {
                state.invalidate_comparison(id);
                let _ = state.save_persistent_state();
                state.status_message = Some(pick(lang, "Layer range updated", "Диапазон слоёв обновлён").into());
            } else {
                state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
            }
        }
        GuiAction::ConfigOpacityDown | GuiAction::ConfigOpacityUp => {
            let delta = if matches!(action, GuiAction::ConfigOpacityUp) {
                OPACITY_STEP
            } else {
                -OPACITY_STEP
            };
            let mut cfg = state.config.get();
            cfg.ghost_opacity = (cfg.ghost_opacity as i32 + delta).clamp(0, 255) as u8;
            let new_opacity = cfg.ghost_opacity;
            state.config.set(cfg);
            if let Some(id) = current_id {
                state.update_placement(id, |p| p.opacity = new_opacity);
            }
            let _ = state.save_persistent_state();
            state.status_message = Some(either(
                lang,
                format!("Ghost opacity: {}", new_opacity),
                format!("Прозрачность призраков: {}", new_opacity),
            ));
        }
        GuiAction::ThrottleDown | GuiAction::ThrottleUp => {
            let mut cfg = state.config.get();
            let delta = if matches!(action, GuiAction::ThrottleUp) { 1 } else { -1 };
            cfg.easy_place_throttle = (cfg.easy_place_throttle + delta).clamp(1, 40);
            let value = cfg.easy_place_throttle;
            state.config.set(cfg);
            let _ = state.save_persistent_state();
            state.status_message = Some(either(
                lang,
                format!("Easy Place throttle: {} ticks", value),
                format!("Задержка Easy Place: {} тиков", value),
            ));
        }
        GuiAction::ToggleOutline => {
            let mut cfg = state.config.get();
            cfg.show_region_outline = !cfg.show_region_outline;
            let value = cfg.show_region_outline;
            state.config.set(cfg);
            let _ = state.save_persistent_state();
            state.status_message = Some(either(
                lang,
                format!("Region outline: {}", if value { "on" } else { "off" }),
                format!("Контур региона: {}", if value { "вкл" } else { "выкл" }),
            ));
        }
        GuiAction::ToggleBlockOutline => {
            let mut cfg = state.config.get();
            cfg.show_block_outline = !cfg.show_block_outline;
            let value = cfg.show_block_outline;
            state.config.set(cfg);
            let _ = state.save_persistent_state();
            state.status_message = Some(either(
                lang,
                format!("Block outline: {}", if value { "on" } else { "off" }),
                format!("Контур блоков: {}", if value { "вкл" } else { "выкл" }),
            ));
        }
        GuiAction::ToggleOrigin => {
            let mut cfg = state.config.get();
            cfg.show_origin_marker = !cfg.show_origin_marker;
            let value = cfg.show_origin_marker;
            state.config.set(cfg);
            let _ = state.save_persistent_state();
            state.status_message = Some(either(
                lang,
                format!("Origin marker: {}", if value { "on" } else { "off" }),
                format!("Метка начала: {}", if value { "вкл" } else { "выкл" }),
            ));
        }
        GuiAction::ToggleMoveMode => {
            cycle_move_mode(host, state);
        }
        GuiAction::ToggleMoving => {
            toggle_moving(host, state);
        }
        GuiAction::ShiftOrigin(dx, dy, dz) => {
            shift_origin(state, dx, dy, dz);
        }
        GuiAction::ToggleEasyPlace => {
            if state.easy_place.active {
                state.easy_place.stop();
                state.easy_place.target = None;
                state.status_message = Some(pick(lang, "Easy Place: OFF", "Easy Place: ВЫКЛ").into());
            } else {
                state.easy_place.start();
                state.easy_place_counter = 0;
                state.status_message = Some(
                    pick(
                        lang,
                        "Easy Place: ON (RMB on a missing block — hotbar item picks itself)",
                        "Easy Place: ВКЛ (ПКМ по отсутствующему блоку — предмет из хотбара выберется сам)",
                    )
                    .into(),
                );
            }
        }
        GuiAction::SaveState => {
            if state.save_persistent_state() {
                let where_to = state
                    .world_label
                    .clone()
                    .unwrap_or_else(|| "global config".into());
                state.status_message = Some(either(
                    lang,
                    format!("Saved world state ({where_to}) and config.json"),
                    format!("Сохранено состояние мира ({where_to}) и config.json"),
                ));
            } else {
                state.status_message = Some(
                    pick(
                        lang,
                        "Save failed (check storage folder permissions)",
                        "Не удалось сохранить (проверьте права на папку хранения)",
                    )
                    .into(),
                );
            }
        }
        GuiAction::ToggleLanguage => {
            let next = lang.toggle();
            state.ui_language = next;
            let mut cfg = state.config.get();
            cfg.language = next.code().to_string();
            state.config.set(cfg);
            let _ = state.save_persistent_state();
            state.status_message = Some(match next {
                Lang::En => "Language: English".into(),
                Lang::Ru => "Язык: Русский".into(),
            });
        }
        GuiAction::CloseScreen => {
            state.close_screen_requested = true;
        }
    }
}

// в”Ђв”Ђв”Ђ РџРµСЂРµРјРµС‰РµРЅРёРµ СЂР°Р·РјРµС‰РµРЅРёСЏ (Free / Crosshair) в”Ђв”Ђв”Ђ

fn snap_origin_to_player(host: &dyn mod_api::ClientHost, pl: &Placement) -> Option<LocalBlockPos> {
    player_origin(host).map(|player| pl.origin_for_world_min(player))
}

fn crosshair_target_origin(host: &dyn mod_api::ClientHost, pl: &Placement) -> Option<LocalBlockPos> {
    let (_, hit) = host.view_hit()?;
    let (tx, ty, tz) = adjacent_target_from_hit(
        hit.block_x,
        hit.block_y,
        hit.block_z,
        hit.x,
        hit.y,
        hit.z,
    );
    Some(pl.origin_for_world_min(LocalBlockPos::new(tx, ty, tz)))
}

fn set_move_mode(host: &dyn mod_api::ClientHost, state: &mut ModState, mode: PlacementMode) {
    let lang = state.ui_language;
    let Some(pl) = state.current_placement_clone() else {
        state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
        return;
    };
    let mut new_origin = None;
    if pl.moving {
        match mode {
            PlacementMode::Free => match snap_origin_to_player(host, &pl) {
                Some(origin) => new_origin = Some(origin),
                None => {
                    state.status_message = Some(pick(lang, "Player position is unavailable", "Позиция игрока недоступна").into());
                    return;
                }
            },
            PlacementMode::Crosshair => {
                new_origin = crosshair_target_origin(host, &pl);
            }
        }
    }
    state.update_placement(pl.id, |p| {
        p.placement_mode = mode.clone();
        if let Some(origin) = new_origin {
            p.origin = origin;
        }
    });
    if new_origin.is_some() {
        state.invalidate_comparison(pl.id);
    }
    let _ = state.save_persistent_state();
    state.status_message = Some(match mode {
        PlacementMode::Free => pick(
            lang,
            "Move mode: Free placement (origin at player, shift X/Y/Z)",
            "Режим движения: Свободное размещение (начало у игрока, сдвиг X/Y/Z)",
        )
        .into(),
        PlacementMode::Crosshair => pick(
            lang,
            "Move mode: Crosshair binding (edge snaps to looked-at block)",
            "Режим движения: Привязка к прицелу (край схемы цепляется за блок под прицелом)",
        )
        .into(),
    });
}

fn cycle_move_mode(host: &dyn mod_api::ClientHost, state: &mut ModState) {
    let Some(pl) = state.current_placement_clone() else {
        state.status_message = Some(
            pick(state.ui_language, "No active placement", "Нет активного размещения").into(),
        );
        return;
    };
    set_move_mode(host, state, pl.placement_mode.next());
}

fn toggle_moving(host: &dyn mod_api::ClientHost, state: &mut ModState) {
    let lang = state.ui_language;
    let Some(pl) = state.current_placement_clone() else {
        state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into());
        return;
    };
    if pl.moving {
        state.update_placement(pl.id, |p| p.moving = false);
        let _ = state.save_persistent_state();
        state.status_message = Some(either(
            lang,
            format!("Position fixed at {}, {}, {}", pl.origin.x, pl.origin.y, pl.origin.z),
            format!("Позиция зафиксирована: {}, {}, {}", pl.origin.x, pl.origin.y, pl.origin.z),
        ));
        return;
    }
    let new_origin = match pl.placement_mode {
        PlacementMode::Free => match snap_origin_to_player(host, &pl) {
            Some(origin) => Some(origin),
            None => {
                state.status_message = Some(pick(lang, "Player position is unavailable", "Позиция игрока недоступна").into());
                return;
            }
        },
        PlacementMode::Crosshair => crosshair_target_origin(host, &pl),
    };
    state.update_placement(pl.id, |p| {
        p.moving = true;
        if let Some(origin) = new_origin {
            p.origin = origin;
        }
    });
    if new_origin.is_some() {
        state.invalidate_comparison(pl.id);
    }
    let _ = state.save_persistent_state();
    state.status_message = Some(match pl.placement_mode {
        PlacementMode::Free => pick(
            lang,
            "Moving (Free): Alt+arrows / menu shift X/Y/Z; V stops",
            "Перемещение (Свобода): Alt+стрелки / сдвиг X/Y/Z в меню; V — стоп",
        )
        .into(),
        PlacementMode::Crosshair => pick(
            lang,
            "Crosshair binding ON: look at a block; V stops",
            "Привязка к прицелу ВКЛ: смотрите на блок; V — стоп",
        )
        .into(),
    });
}

fn shift_origin(state: &mut ModState, dx: i32, dy: i32, dz: i32) {
    if let Some(id) = with_current_placement(state, |p| p.shift_origin(dx, dy, dz)) {
        state.invalidate_comparison(id);
        let _ = state.save_persistent_state();
        if let Some(origin) = state.placement_clone(id).map(|p| p.origin) {
            let lang = state.ui_language;
            state.status_message = Some(either(
                lang,
                format!("Origin: {}, {}, {}", origin.x, origin.y, origin.z),
                format!("Начало: {}, {}, {}", origin.x, origin.y, origin.z),
            ));
        }
    } else {
        state.status_message = Some(
            pick(state.ui_language, "No active placement", "Нет активного размещения").into(),
        );
    }
}

fn update_crosshair_binding(host: &dyn mod_api::ClientHost, state: &mut ModState) {
    let Some(id) = state.current_placement else {
        return;
    };
    let Some(pl) = state.placement_clone(id) else {
        return;
    };
    if !pl.moving || pl.placement_mode != PlacementMode::Crosshair {
        return;
    }
    if host.current_screen().is_some() {
        return;
    }
    let Some(new_origin) = crosshair_target_origin(host, &pl) else {
        return;
    };
    if new_origin != pl.origin {
        state.update_placement(id, |p| p.origin = new_origin);
        state.invalidate_comparison(id);
        let _ = state.save_persistent_state();
        let lang = state.ui_language;
        state.status_message = Some(either(
            lang,
            format!("Crosshair binding: origin {}, {}, {}", new_origin.x, new_origin.y, new_origin.z),
            format!("Привязка к прицелу: начало {}, {}, {}", new_origin.x, new_origin.y, new_origin.z),
        ));
    }
}

/// Р’С‹РїРѕР»РЅРёС‚СЊ РґРµР№СЃС‚РІРёРµ Р·Р°СЂРµРіРёСЃС‚СЂРёСЂРѕРІР°РЅРЅРѕР№ РєР»Р°РІРёС€Рё (id РёР· `keybinds::HOTKEYS`).
fn run_hotkey_action(host: &mut dyn mod_api::ClientHost, state: &mut ModState, id: &str) {
    let lang = state.ui_language;
    match id {
        "toggle_screen" => {
            if host.mod_screen() == Some(MOD_ID) {
                host.mod_screen_close(MOD_ID);
            } else if host.current_screen().is_none() && state.in_world {
                refresh_ui_language(host, state);
                let lang = state.ui_language;
                state.gui_window_offset = [0.0, 0.0];
                state.gui_window_dragging = false;
                state.ui_hover_action = None;
                state.ui_hover_since = None;
                state.status_message = Some(match lang {
                    Lang::En => "Rustematica: hover a button for help".into(),
                    Lang::Ru => "Rustematica: наведите на кнопку для подсказки".into(),
                });
                let _ = host.mod_screen_open(MOD_ID);
            }
        }
        "next_placement" => {
            if let Some(id) = state.select_next_placement() {
                scroll_placement_into_view(state);
                let _ = state.save_persistent_state();
                state.status_message = Some(either(
                    lang,
                    format!("Selected placement {}", short_uuid(&id)),
                    format!("Выбрано размещение {}", short_uuid(&id)),
                ));
            }
        }
        "rotate" => {
            let shift = host.modifiers().shift();
            let result = with_current_placement(state, |p| {
                if shift {
                    p.rotate_ccw();
                } else {
                    p.rotate_cw();
                }
            });
            match result {
                Some(id) => {
                    state.invalidate_comparison(id);
                    let _ = state.save_persistent_state();
                    let rot = state
                        .placement_clone(id)
                        .map(|p| p.rotation.degrees())
                        .unwrap_or(0);
                    state.status_message = Some(either(
                        lang,
                        format!("Rotated {} to {} deg", short_uuid(&id), rot),
                        format!("Повёрнуто {} на {}°", short_uuid(&id), rot),
                    ));
                }
                None => state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into()),
            }
        }
        "mirror" => match with_current_placement(state, |p| p.toggle_mirror()) {
            Some(id) => {
                state.invalidate_comparison(id);
                let _ = state.save_persistent_state();
                let mirror = state
                    .placement_clone(id)
                    .map(|p| p.mirror.as_str().to_string())
                    .unwrap_or_default();
                state.status_message = Some(either(
                    lang,
                    format!("Mirror {}: {}", short_uuid(&id), mirror),
                    format!("Отражение {}: {}", short_uuid(&id), mirror),
                ));
            }
            None => state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into()),
        },
        "layer_up" | "layer_down" => {
            let delta = if id == "layer_up" { 1 } else { -1 };
            match with_current_placement(state, |p| step_placement_layer(p, delta)) {
                Some(pid) => {
                    state.invalidate_comparison(pid);
                    let _ = state.save_persistent_state();
                    let layer = state
                        .current_placement_clone()
                        .map(|p| layer_anchor(&p))
                        .unwrap_or(0);
                    state.status_message = Some(either(
                        lang,
                        format!("Layer: {}", layer),
                        format!("Слой: {}", layer),
                    ));
                }
                None => state.status_message = Some(pick(lang, "No active placement", "Нет активного размещения").into()),
            }
        }
        "easy_place" => {
            if state.easy_place.active {
                state.easy_place.stop();
                state.easy_place.target = None;
                state.status_message = Some(pick(lang, "Easy Place: OFF", "Easy Place: ВЫКЛ").into());
            } else {
                state.easy_place.start();
                state.easy_place_counter = 0;
                state.status_message = Some(
                    pick(
                        lang,
                        "Easy Place: ON (RMB on a missing block — hotbar item picks itself)",
                        "Easy Place: ВКЛ (ПКМ по отсутствующему блоку — предмет из хотбара выберется сам)",
                    )
                    .into(),
                );
            }
        }
        "world_check" => {
            let Some(pid) = state.current_placement else {
                state.status_message = Some(
                    pick(lang, "Verify: no active placement", "Проверка: нет активного размещения").into(),
                );
                return;
            };
            if state
                .placement_clone(pid)
                .map(|p| p.comparison_mode == ComparisonMode::Off)
                .unwrap_or(false)
            {
                state.update_placement(pid, |p| p.comparison_mode = ComparisonMode::On);
            }
            let _ = state.save_persistent_state();
            if verify_placement(&*host, state, pid) {
                if let Some(cache) = state.comparisons.get(&pid) {
                    state.status_message = Some(either(
                        lang,
                        format!("Verify: {}", report_summary(&cache.report)),
                        format!("Проверка: {}", report_summary(&cache.report)),
                    ));
                }
            }
        }
        "sel_point1" | "sel_point2" => {
            let hit = host
                .view_hit()
                .map(|(_, h)| (h.block_x, h.block_y, h.block_z));
            let point = hit.or_else(|| player_origin(host).map(|p| (p.x, p.y, p.z)));
            match point {
                Some((x, y, z)) => {
                    if id == "sel_point1" {
                        state.selection_point1 = Some((x, y, z));
                        state.status_message = Some(either(
                            lang,
                            format!("Selection point 1: {}, {}, {}", x, y, z),
                            format!("Точка выделения 1: {}, {}, {}", x, y, z),
                        ));
                    } else {
                        state.selection_point2 = Some((x, y, z));
                        state.status_message = Some(either(
                            lang,
                            format!("Selection point 2: {}, {}, {}", x, y, z),
                            format!("Точка выделения 2: {}, {}, {}", x, y, z),
                        ));
                    }
                }
                None => state.status_message = Some(
                    pick(lang, "No target for selection point", "Нет цели для точки выделения").into(),
                ),
            }
        }
        "move_toggle" => toggle_moving(host, state),
        "move_x_neg" => shift_origin(state, -1, 0, 0),
        "move_x_pos" => shift_origin(state, 1, 0, 0),
        "move_y_neg" => shift_origin(state, 0, -1, 0),
        "move_y_pos" => shift_origin(state, 0, 1, 0),
        "move_z_neg" => shift_origin(state, 0, 0, -1),
        "move_z_pos" => shift_origin(state, 0, 0, 1),
        _ => {}
    }
}

fn mix_hash(hash: &mut u64, value: u64) {
    *hash ^= value;
    *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
}

fn mix_i32(hash: &mut u64, value: i32) {
    mix_hash(hash, u64::from(value as u32));
}

/// Fingerprint of every piece of state that changes the section-mesh scene.
/// All placement sizes use this path on the 26.3 SDK.
fn section_scene_key(
    host: &dyn mod_api::ClientHost,
    state: &ModState,
    player_y: Option<i32>,
) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let cfg = state.config.get();
    let enabled = cfg.enabled;
    let show_outline = cfg.show_block_outline;
    mix_hash(&mut hash, u64::from(enabled));
    mix_hash(&mut hash, u64::from(show_outline));
    for byte in state.dimension.as_bytes() {
        mix_hash(&mut hash, u64::from(*byte));
    }
    mix_hash(&mut hash, host.block_sprites_version());
    if !enabled {
        return hash;
    }
    for guard in &state.placements {
        let Ok(pl) = guard.read() else {
            continue;
        };
        if pl.dimension != state.dimension {
            continue;
        }
        let id = pl.id.as_u128();
        mix_hash(&mut hash, id as u64);
        mix_hash(&mut hash, (id >> 64) as u64);
        mix_hash(&mut hash, u64::from(pl.visible));
        mix_hash(&mut hash, u64::from(pl.opacity));
        mix_i32(&mut hash, pl.origin.x);
        mix_i32(&mut hash, pl.origin.y);
        mix_i32(&mut hash, pl.origin.z);
        mix_hash(&mut hash, u64::from(pl.rotation.degrees()));
        let mirror = match pl.mirror {
            crate::schematic::transform::Mirror::None => 0u64,
            crate::schematic::transform::Mirror::X => 1,
            crate::schematic::transform::Mirror::Z => 2,
            crate::schematic::transform::Mirror::XZ => 3,
        };
        mix_hash(&mut hash, mirror);
        match &pl.layer_mode {
            LayerMode::Single { layer } => {
                mix_hash(&mut hash, 0);
                mix_i32(&mut hash, *layer);
            }
            LayerMode::Range {
                min_layer,
                max_layer,
            } => {
                mix_hash(&mut hash, 1);
                mix_i32(&mut hash, *min_layer);
                mix_i32(&mut hash, *max_layer);
            }
            LayerMode::AllAbove { min_layer } => {
                mix_hash(&mut hash, 2);
                mix_i32(&mut hash, *min_layer);
            }
            LayerMode::AllBelow { max_layer } => {
                mix_hash(&mut hash, 3);
                mix_i32(&mut hash, *max_layer);
            }
            LayerMode::PlayerLayer => {
                mix_hash(&mut hash, 4);
                mix_hash(&mut hash, player_y.map_or(u64::MAX, |y| y as u32 as u64));
            }
            LayerMode::All => mix_hash(&mut hash, 5),
        }
        let style = match pl.render_style {
            RenderStyle::All => 0u64,
            RenderStyle::Missing => 1,
            RenderStyle::WrongBlock => 2,
            RenderStyle::RegionOutline => 3,
            RenderStyle::OriginMarker => 4,
        };
        mix_hash(&mut hash, style);
        let comparison = match pl.comparison_mode {
            ComparisonMode::Off => 0u64,
            ComparisonMode::On => 1,
            ComparisonMode::OnHighlight => 2,
        };
        mix_hash(&mut hash, comparison);
        mix_hash(
            &mut hash,
            Arc::as_ptr(&pl.schematic) as usize as u64,
        );
        mix_hash(&mut hash, pl.schematic.total_block_count() as u64);
        if let Some(bounds) = pl.schematic.bounds() {
            mix_i32(&mut hash, bounds.0);
            mix_i32(&mut hash, bounds.1);
            mix_i32(&mut hash, bounds.2);
            mix_i32(&mut hash, bounds.3);
            mix_i32(&mut hash, bounds.4);
            mix_i32(&mut hash, bounds.5);
        }
        match state.comparisons.get(&pl.id) {
            Some(cache) if cache.dimension == pl.dimension => {
                mix_hash(&mut hash, 1);
                mix_hash(&mut hash, cache.cells.len() as u64);
                mix_hash(&mut hash, cache.fingerprint);
            }
            _ => mix_hash(&mut hash, 0),
        }
    }
    hash
}

/// Rebuild and publish the section-mesh scene when the extracted state that
/// feeds it changed (debounced so moving a placement does not rebuild on every
/// step). Returns true when the loaded terrain sections should be remeshed.
fn sync_section_geometry(
    host: &dyn mod_api::ClientHost,
    state: &ModState,
    sync: &mut SectionSync,
) -> bool {
    if state.placements.is_empty() {
        let had_scene = sync.last_key.take().is_some();
        sync.pending_key = None;
        sync.pending_since = None;
        if had_scene {
            render::section_geometry::clear_scene();
        }
        return had_scene;
    }
    const DEBOUNCE_MS: u128 = 120;
    let player_y = player_world_y(host);
    let key = section_scene_key(host, state, player_y);
    let now = std::time::Instant::now();
    if sync.last_key == Some(key) {
        sync.pending_key = None;
        sync.pending_since = None;
        return false;
    }
    if sync.pending_key != Some(key) {
        sync.pending_key = Some(key);
        sync.pending_since = Some(now);
    }
    let immediate = sync.last_key.is_none();
    let waited = sync
        .pending_since
        .map_or(0, |since| now.duration_since(since).as_millis());
    if !immediate && waited < DEBOUNCE_MS {
        return false;
    }

    let cfg = state.config.get();
    let enabled = cfg.enabled;
    let show_outline = cfg.show_block_outline;
    let guards: Vec<_> = state
        .placements
        .iter()
        .filter_map(|p| p.read().ok())
        .collect();
    let sources: Vec<render::section_geometry::SceneSource<'_>> = guards
        .iter()
        .filter_map(|pl| {
            let faces = true;
            let outline = show_outline;
            if !enabled
                || pl.dimension != state.dimension
                || !pl.visible
                || pl.opacity == 0
                || (!faces && !outline)
                || matches!(
                    pl.render_style,
                    RenderStyle::OriginMarker | RenderStyle::RegionOutline
                )
            {
                return None;
            }
            let scan_cells = state
                .comparisons
                .get(&pl.id)
                .filter(|c| c.dimension == pl.dimension)
                .map(|c| c.cells.as_slice());
            Some(render::section_geometry::SceneSource {
                placement: pl,
                scan_cells,
                player_world_y: player_y,
                faces,
                outline,
            })
        })
        .collect();

    let scene = render::section_geometry::build_scene(host, &sources);
    let had_quads = !render::section_geometry::current_scene().is_empty();
    let has_quads = !scene.is_empty();
    let _ = (scene.quad_count(), scene.section_count());
    render::section_geometry::publish_scene(Arc::new(scene));
    sync.last_key = Some(key);
    sync.pending_key = None;
    sync.pending_since = None;
    has_quads || had_quads
}

fn reset_section_geometry(sync: &Mutex<SectionSync>) {
    if let Ok(mut state) = sync.lock() {
        *state = SectionSync::default();
    }
    render::section_geometry::clear_scene();
}

#[mod_api::horizon_mod]
// Window-mode and drag state live in ModState; the hooks below expose the
// window interactions alongside the existing tab/button clicks.
impl Hooks for SchematicHooks {
    /// Р РµРіРёСЃС‚СЂР°С†РёСЏ РјРѕРґР°: РєР»Р°РІРёС€Рё РґР»СЏ Options > Controls Рё crash report СЃРµРєС†РёСЏ.
    fn register(&self, registrar: &mut dyn mod_api::Registrar, _context: &mod_api::RegistrationContext) {
        for spec in keybinds::HOTKEYS {
            registrar.register_key_mapping(
                mod_api::KeyRegistration::new(spec.id, spec.default_key)
                    .label(spec.label)
                    .modifiers(mod_api::ClientModifiers::new(spec.modifiers))
                    .context(mod_api::KeyConflictContext::InGame),
            );
        }
        let state = self.state.lock().unwrap();
        registrar.crash_section(
            "schematic_caches",
            Arc::new(CrashSectionCaches {
                active_placements: state.placements.len(),
                loaded_schemas: state.schemas.len(),
            }),
        );
    }

    /// РљР»РёРµРЅС‚СЃРєР°СЏ РёРЅРёС†РёР°Р»РёР·Р°С†РёСЏ.
    fn client_setup(
        &self,
        host: &mut dyn mod_api::ClientHost,
        _event: &mut mod_api::ClientSetupEvent,
    ) {
        let mut state = self.state.lock().unwrap();
        load_all_schemas_with_host(host, &mut state);
        state.restore_persistent_state();
        refresh_ui_language_from_config(&mut state);
        ensure_materials_cache(&mut state);

        drop(state);
        reset_section_geometry(&self.section_sync);
    }

    /// РљР»РёРµРЅС‚ Р·Р°РіСЂСѓР·РёР» РјРёСЂ.
    fn client_level_load(
        &self,
        host: &mut dyn mod_api::ClientHost,
        _event: &mut mod_api::ClientLevelLoadEvent,
    ) {
        let dimension = host
            .local_player()
            .and_then(|p| p.dimension(host))
            .map(|d| d.to_string())
            .unwrap_or_else(|| "minecraft:overworld".to_string());
        let mut state = self.state.lock().unwrap();
        let (world_state_file, world_label) =
            resolve_world_storage(&*host, &state.storage.base_dir);
        state.set_world_state(world_state_file, world_label);
        state.enter_world(0, &dimension);
        load_all_schemas_with_host(host, &mut state);
        let restored = state.restore_persistent_state();
        refresh_ui_language(&*host, &mut state);
        state.ui_hover_action = None;
        state.ui_hover_since = None;
        state.ui_scroll = [0; TAB_COUNT];
        state.verify_tick_counter = 0;
        state.schema_refresh_tick_counter = 0;
        state.easy_place_counter = 0;
        state.hotkey_was_down = vec![false; keybinds::HOTKEYS.len()];
        scroll_placement_into_view(&mut state);
        ensure_materials_cache(&mut state);
        let lang = state.ui_language;
        state.status_message = Some(if lang == Lang::Ru {
            match &state.world_label {
                Some(label) => format!(
                    "Мир готов ({}): схем: {}, размещений: {} | состояние: {}",
                    short_dim(&dimension),
                    state.schemas.len(),
                    restored,
                    label
                ),
                None => format!(
                    "Мир готов ({}): схем: {}, размещений: {}",
                    short_dim(&dimension),
                    state.schemas.len(),
                    restored
                ),
            }
        } else {
            match &state.world_label {
                Some(label) => format!(
                    "World ready ({}): {} schema(s), {} placement(s) | state: {}",
                    short_dim(&dimension),
                    state.schemas.len(),
                    restored,
                    label
                ),
                None => format!(
                    "World ready ({}): {} schema(s), {} placement(s)",
                    short_dim(&dimension),
                    state.schemas.len(),
                    restored
                ),
            }
        });
        drop(state);
        let _ = host;
        reset_section_geometry(&self.section_sync);
    }

    /// РљР»РёРє РјС‹С€СЊСЋ РїРѕ СЌРєСЂР°РЅСѓ вЂ” СЌР»РµРјРµРЅС‚С‹ GUI.
    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenMouseButtonPressedPreEvent,
    ) -> mod_api::Flow {
        if host.mod_screen() != Some(MOD_ID) {
            return mod_api::Flow::Continue;
        }
        if event.button != 0 {
            return mod_api::Flow::Continue;
        }
        let mouse = event.screen.mouse;
        let w = event.screen.rect[2];
        let h = event.screen.rect[3];
        let mut state = self.state.lock().unwrap();
        ensure_materials_cache(&mut state);
        state.gui_window_dragging = false;
        // Any click hides a visible tooltip and restarts the long-hover delay.
        state.ui_hover_action = None;
        state.ui_hover_since = None;
        match hit_test_gui(&state, mouse, w, h) {
            Some(action) => apply_gui_action(host, &mut state, action, [w, h]),
            None => {
                if gui::point_in_window_title(w, h, state.gui_window_offset, mouse) {
                    state.gui_window_dragging = true;
                }
            }
        }
        drop(state);
        mod_api::Flow::Cancel
    }

    /// Release the mouse: stop dragging the floating window title bar.
    fn screen_mouse_button_released_pre(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenMouseButtonReleasedPreEvent,
    ) -> mod_api::Flow {
        if host.mod_screen() != Some(MOD_ID) {
            return mod_api::Flow::Continue;
        }
        if event.button == 0 {
            if let Ok(mut state) = self.state.lock() {
                state.gui_window_dragging = false;
            }
        }
        mod_api::Flow::Cancel
    }

    /// Drag the floating window by its title bar.
    fn screen_mouse_dragged_pre(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenMouseDraggedPreEvent,
    ) -> mod_api::Flow {
        if host.mod_screen() != Some(MOD_ID) {
            return mod_api::Flow::Continue;
        }
        if event.button == 0 {
            if let Ok(mut state) = self.state.lock() {
                if state.gui_window_dragging {
                    let w = event.screen.rect[2];
                    let h = event.screen.rect[3];
                    let next = [
                        state.gui_window_offset[0] + event.delta[0],
                        state.gui_window_offset[1] + event.delta[1],
                    ];
                    state.gui_window_offset = gui::clamp_window_offset(w, h, next);
                }
            }
        }
        mod_api::Flow::Cancel
    }

    /// РџСЂРѕРєСЂСѓС‚РєР° РєРѕР»РµСЃР° РјС‹С€Рё РЅР°Рґ СЌРєСЂР°РЅРѕРј РјРѕРґР°.
    fn screen_mouse_scrolled_pre(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenMouseScrolledPreEvent,
    ) -> mod_api::Flow {
        if host.mod_screen() != Some(MOD_ID) {
            return mod_api::Flow::Continue;
        }
        let dy = event.scroll[1];
        if dy == 0.0 {
            return mod_api::Flow::Cancel;
        }
        let w = event.screen.rect[2];
        let h = event.screen.rect[3];
        let mut state = self.state.lock().unwrap();
        ensure_materials_cache(&mut state);
        let tab = state.current_tab.min(TAB_COUNT - 1);
        let max = gui::max_scroll_for_tab(&state, tab, w, h);
        if max > 0 {
            let delta = if dy > 0.0 { -WHEEL_STEP } else { WHEEL_STEP };
            apply_scroll(&mut state, delta, w, h);
        }
        drop(state);
        mod_api::Flow::Cancel
    }

    /// РљР»РёРµРЅС‚ РІС‹РіСЂСѓР·РёР» РјРёСЂ.
    fn client_level_unload(
        &self,
        host: &mut dyn mod_api::ClientHost,
        _event: &mut mod_api::ClientLevelUnloadEvent,
    ) {
        let mut state = self.state.lock().unwrap();
        // Flush this world's placements into its own schematics.json before
        // leaving; exit_world() then drops them so nothing leaks to the next world.
        let _ = state.save_persistent_state();
        state.exit_world();
        drop(state);
        let _ = host;
        reset_section_geometry(&self.section_sync);
    }

    /// Р РµСЃСѓСЂСЃС‹ РїРµСЂРµР·Р°РіСЂСѓР¶РµРЅС‹.
    fn client_resources_reloaded(
        &self,
        host: &mut dyn mod_api::ClientHost,
        _event: &mut mod_api::ClientResourcesReloadedEvent,
    ) {
        if let Ok(mut state) = self.state.lock() {
            // The HUD atlas slot horizon/modimage is repacked on reload.
            if let Some(cache) = state.preview_cache.as_mut() {
                cache.uploaded = false;
            }
            // Block names follow the game language, which a resource reload may change.
            if let Some(cache) = state.materials_cache.as_mut() {
                cache.presented_key = None;
            }
        }
        let _ = host;
        if let Ok(mut sync) = self.section_sync.lock() {
            sync.last_key = None;
            sync.pending_key = None;
            sync.pending_since = None;
        }
    }

    /// РљР»РёРµРЅС‚СЃРєРёР№ С‚РёРє: Р°РІС‚Рѕ-РїСЂРѕРІРµСЂРєР° РјРёСЂР° Рё Easy Place.
    fn client_tick_pre(
        &self,
        host: &mut dyn mod_api::ClientHost,
        _event: &mut mod_api::ClientTickPreEvent,
    ) {
        let mut state = self.state.lock().unwrap();
        if state.close_screen_requested {
            state.close_screen_requested = false;
            state.gui_window_dragging = false;
            state.ui_hover_action = None;
            state.ui_hover_since = None;
            if host.mod_screen() == Some(MOD_ID) {
                host.mod_screen_close(MOD_ID);
            }
        }
        if !state.in_world {
            return;
        }
        if host.mod_screen() == Some(MOD_ID) && state.current_tab == 0 {
            ensure_schema_preview(host, &mut state);
        }

        // РђРІС‚Рѕ-РѕР±РЅРѕРІР»РµРЅРёРµ СЃРїРёСЃРєР° СЃС…РµРј РёР· РїР°РїРєРё `schemas/` (~2 СЃРµРєСѓРЅРґС‹):
        // РЅРѕРІС‹Рµ С„Р°Р№Р»С‹ РїРѕРґС…РІР°С‚С‹РІР°СЋС‚СЃСЏ, РёР·РјРµРЅС‘РЅРЅС‹Рµ РїРµСЂРµС‡РёС‚С‹РІР°СЋС‚СЃСЏ, СѓРґР°Р»С‘РЅРЅС‹Рµ РІС‹РіСЂСѓР¶Р°СЋС‚СЃСЏ.
        state.schema_refresh_tick_counter = state.schema_refresh_tick_counter.wrapping_add(1);
        if state.schema_refresh_tick_counter >= AUTO_SCHEMA_REFRESH_TICKS
            && (!cfg!(target_os = "ios") || host.mod_screen() == Some(MOD_ID))
        {
            state.schema_refresh_tick_counter = 0;
            let summary = auto_refresh_schemas_with_host(&*host, &mut state);
            if let Some(message) = summary.status_line() {
                ensure_materials_cache(&mut state);
                let lang = state.ui_language;
                state.status_message = Some(either(
                    lang,
                    format!("Auto-refresh: {}", message),
                    format!("Автообновление: {}", message),
                ));
            }
        }

        // РљР»Р°РІРёС€Рё РјРѕРґР° РёР· Options > Controls: consume_click + edge-trigger РїРѕ СѓРґРµСЂР¶Р°РЅРёСЋ.
        if state.hotkey_was_down.len() != keybinds::HOTKEYS.len() {
            state.hotkey_was_down = vec![false; keybinds::HOTKEYS.len()];
        }
        for (index, spec) in keybinds::HOTKEYS.iter().enumerate() {
            let mut clicks = 0u32;
            while host.consume_click(MOD_ID, spec.id) {
                clicks = clicks.saturating_add(1);
                if clicks >= 1024 {
                    break;
                }
            }
            let down = host.is_down(MOD_ID, spec.id);
            let was_down = state.hotkey_was_down[index];
            if clicks > 0 && !was_down {
                run_hotkey_action(host, &mut state, spec.id);
            }
            state.hotkey_was_down[index] = down;
        }

        // РџСЂРёРІСЏР·РєР° Рє РїСЂРёС†РµР»Сѓ: РїРѕРєР° СЂР°Р·РјРµС‰РµРЅРёРµ РІ СЂРµР¶РёРјРµ Crosshair Рё Moving, РµРіРѕ РєСЂР°Р№
        // СЃР»РµРґСѓРµС‚ Р·Р° Р±Р»РѕРєРѕРј РїРѕРґ РїСЂРёС†РµР»РѕРј.
        update_crosshair_binding(&*host, &mut state);

        // РђРІС‚Рѕ-РѕР±РЅРѕРІР»РµРЅРёРµ РєСЌС€Р° СЃСЂР°РІРЅРµРЅРёСЏ РґР»СЏ РІСЃРµС… СЂР°Р·РјРµС‰РµРЅРёР№ РІ С‚РµРєСѓС‰РµРј РёР·РјРµСЂРµРЅРёРё
        // (РІ С‚РѕРј С‡РёСЃР»Рµ РїСЂРё Compare: off вЂ” С‡С‚РѕР±С‹ СѓСЃС‚Р°РЅРѕРІР»РµРЅРЅС‹Рµ Р±Р»РѕРєРё РЅРµ РїРµСЂРµРєСЂС‹РІР°Р»РёСЃСЊ
        // РїСЂРёР·СЂР°РєРѕРј). Р•СЃР»Рё РєСЌС€Р° РµС‰С‘ РЅРµС‚, СЃРєР°РЅРёСЂСѓРµРј СЃСЂР°Р·Сѓ РЅР° СЃР»РµРґСѓСЋС‰РµРј С‚РёРєРµ.
        state.verify_tick_counter = state.verify_tick_counter.wrapping_add(1);
        let dimension = state.dimension.clone();
        let mut ids: Vec<Uuid> = Vec::new();
        let mut needs_initial_scan = false;
        for p in &state.placements {
            if let Ok(guard) = p.read() {
                if guard.dimension == dimension {
                    ids.push(guard.id);
                    if !state.comparisons.contains_key(&guard.id) {
                        needs_initial_scan = true;
                    }
                }
            }
        }
        let verify_due = state.verify_tick_counter >= AUTO_VERIFY_TICKS
            || (needs_initial_scan && state.verify_tick_counter >= 10);
        if verify_due {
            state.verify_tick_counter = 0;
            for id in ids {
                let already_active = state
                    .auto_verify_progress
                    .as_ref()
                    .is_some_and(|p| p.placement_id() == id);
                if !already_active && !state.auto_verify_queue.contains(&id) {
                    state.auto_verify_queue.push(id);
                }
            }
        }
        // РђРІС‚Рѕ-РїСЂРѕРІРµСЂРєР° РёРґС‘С‚ РїРѕС€Р°РіРѕРІРѕ РєР°Р¶РґС‹Р№ С‚РёРє: РЅР° РѕРіСЂРѕРјРЅС‹С… СЃС…РµРјР°С… СЃРєР°РЅ
        // СЂР°СЃС‚СЏРіРёРІР°РµС‚СЃСЏ РЅР° РЅРµСЃРєРѕР»СЊРєРѕ С‚РёРєРѕРІ, РЅРѕ РЅРµ РІС‹Р·С‹РІР°РµС‚ С„СЂРёР·РѕРІ.
        advance_auto_verify_tick(&*host, &mut state);

        if let Some(result) = crate::schema_files::take_pick_result() {
            match result {
                Ok(Some(path)) => finish_schema_import(&*host, &mut state, &path),
                Ok(None) => {
                    let lang = state.ui_language;
                    state.status_message = Some(pick(lang, "Import cancelled", "Импорт отменён").into());
                }
                Err(why) => {
                    let lang = state.ui_language;
                    state.status_message = Some(either(
                        lang,
                        format!("Import dialog failed: {why}"),
                        format!("Ошибка диалога импорта: {why}"),
                    ));
                }
            }
        }

        let remesh = match self.section_sync.lock() {
            Ok(mut sync) => sync_section_geometry(&*host, &state, &mut sync),
            Err(poisoned) => sync_section_geometry(&*host, &state, &mut poisoned.into_inner()),
        };
        drop(state);
        if remesh {
            render::section_geometry::toggle_biome_parity();
            host.refresh_biome_colors();
        }
    }

    /// Easy Place: РїРµСЂРµРґ РІР°РЅРёР»СЊРЅС‹Рј `key.use` РІС‹Р±РёСЂР°РµРј РЅСѓР¶РЅС‹Р№ РїСЂРµРґРјРµС‚ РІ С…РѕС‚Р±Р°СЂРµ.
    /// РљР»РёРє РґРµР»Р°РµС‚ СЃР°Рј РёРіСЂРѕРє (РјРѕРґ РЅРµ РѕС‚РїСЂР°РІР»СЏРµС‚ СЃРѕР±СЃС‚РІРµРЅРЅС‹Рµ РєР»РёРєРё-В«РїСЂРёРЅС‚РµСЂВ»).
    fn interaction_key_mapping_triggered(
        &self,
        host: &mut dyn mod_api::ClientHost,
        event: &mut mod_api::InteractionKeyMappingTriggeredEvent,
    ) -> mod_api::Flow {
        if event.key != mod_api::InteractionKey::Use || event.hand != mod_api::Hand::Main {
            return mod_api::Flow::Continue;
        }
        let mut state = self.state.lock().unwrap();
        if !state.in_world || !state.easy_place.active {
            return mod_api::Flow::Continue;
        }
        match easy_place_prepare(host, &mut state) {
            EasyPlacePrep::NoTarget | EasyPlacePrep::Ready => mod_api::Flow::Continue,
            EasyPlacePrep::Blocked(_) => {
                // Р‘Р»РѕРєРёСЂСѓРµРј РёСЃРїРѕР»СЊР·РѕРІР°РЅРёРµ, С‡С‚РѕР±С‹ РЅРµ РїРѕСЃС‚Р°РІРёС‚СЊ РЅРµ С‚РѕС‚ РїСЂРµРґРјРµС‚,
                // РЅРѕ Easy Place РѕСЃС‚Р°С‘С‚СЃСЏ РІРєР»СЋС‡С‘РЅРЅС‹Рј Рё СЃР°Рј Р·Р°СЂР°Р±РѕС‚Р°РµС‚ РїРѕР·Р¶Рµ.
                event.cancelled = true;
                event.swing_hand = false;
                mod_api::Flow::Cancel
            }
        }
    }

    /// Р РµРіРёСЃС‚СЂР°С†РёСЏ standalone-РјРѕРґРµР»РµР№ РІСЃРµС… РІР°РЅРёР»СЊРЅС‹С… Р±Р»РѕРєРѕРІ (РґР»СЏ РЅРѕСЂРјР°Р»СЊРЅРѕР№ РѕС‚СЂРёСЃРѕРІРєРё)
    /// Рё СЌРІСЂРёСЃС‚РёС‡РµСЃРєРёС… РјРѕРґРµР»РµР№ Р±Р»РѕРєРѕРІ РёР· РјРѕРґРѕРІС‹С… РїСЂРѕСЃС‚СЂР°РЅСЃС‚РІ РёРјС‘РЅ.
    /// Ask the host to bake candidate standalone models for every registered
    /// block, plus any extra block ids found in loaded schematics. The model
    /// names are derived from naming rules; blockstate files and geometry are
    /// read from the player's own resources at runtime.
    fn add_section_geometry(
        &self,
        _context: &mod_api::RegistrationContext,
        event: &mut mod_api::AddSectionGeometryEvent<'_>,
    ) {
        event
            .renderers
            .register(Arc::new(render::section_geometry::HugeSectionGeometry));
    }

    /// Asked when `refresh_biome_colors` rebuilds the terrain: flip one bit of
    /// the grass tint while a remesh is requested so the engine sees changed
    /// colours and rebuilds every loaded section with the new schematic scene.
    fn biome_colors(
        &self,
        _host: &dyn mod_api::ClientHost,
        event: &mut mod_api::BiomeColorsEvent<'_>,
    ) {
        if render::section_geometry::biome_parity() != 0 {
            event.colors.grass ^= 1;
        }
    }

    fn model_baking_completed(
        &self,
        _host: &mut dyn mod_api::ClientHost,
        _event: &mut mod_api::ModelBakingCompletedEvent,
    ) {
        reset_section_geometry(&self.section_sync);
    }
    // SDK 26.3 has no per-face ModelInstance color/alpha. The existing
    // section renderer draws every exposed textured face, including small
    // schematics, without changing the client renderer or its frame pacing.
    fn submit_custom_geometry(
        &self,
        _host: &dyn mod_api::ClientHost,
        event: &mut mod_api::SubmitCustomGeometryEvent,
    ) {
        let state = self.state.lock().unwrap();
        let cfg = state.config.get();
        if !state.in_world || !cfg.enabled {
            return;
        }
        let mut lines = Vec::new();
        for placement in &state.placements {
            let Ok(placement) = placement.read() else { continue };
            if placement.dimension != state.dimension || !placement.visible || placement.opacity == 0 {
                continue;
            }
            let style = &placement.render_style;
            if matches!(style, RenderStyle::OriginMarker)
                || (cfg.show_origin_marker && !matches!(style, RenderStyle::RegionOutline))
            {
                lines.extend(render::origin_marker_lines(&placement, placement.opacity));
            }
            if matches!(style, RenderStyle::RegionOutline)
                || (cfg.show_region_outline && !matches!(style, RenderStyle::OriginMarker))
            {
                lines.extend(render::region_outline_lines(&placement, placement.opacity));
            }
        }
        for (point, color) in [
            (state.selection_point1, 0xCC00_FFFFu32),
            (state.selection_point2, 0xCCFF_00FFu32),
        ] {
            if let Some((x, y, z)) = point {
                if render::is_in_view(event.view.camera, x, y, z, GHOST_VIEW_DISTANCE) {
                    lines.extend(render::box_lines(
                        [x as f64, y as f64, z as f64],
                        [x as f64 + 1.0, y as f64 + 1.0, z as f64 + 1.0],
                        color,
                        2.5,
                    ));
                }
            }
        }
        drop(state);
        if !lines.is_empty() {
            let _ = event.draw.lines(&lines);
        }
    }
    fn register_client_commands(
        &self,
        _host: &mut dyn mod_api::ClientHost,
        event: &mut mod_api::RegisterClientCommandsEvent<'_>,
    ) {
        for usage in commands::CLIENT_USAGES {
            event.commands.push(mod_api::Command::new(usage));
            if let Some(short) = usage.strip_prefix(commands::ROOT) {
                let alias = format!("{}{}", commands::SHORT_ROOT, short);
                event.commands.push(mod_api::Command::new(&alias));
            }
        }
    }

    /// Р’С‹РїРѕР»РЅРµРЅРёРµ С‡Р°С‚-РєРѕРјР°РЅРґ РјРѕРґР° (Р»РѕРєР°Р»СЊРЅРѕ, РґРѕ РѕС‚РїСЂР°РІРєРё РЅР° СЃРµСЂРІРµСЂ).
    fn command(
        &self,
        host: &mut dyn mod_api::ClientHost,
        event: &mut mod_api::CommandEvent<'_>,
    ) -> mod_api::Flow {
        let Some(args) = commands::extract_args(event.command) else {
            return mod_api::Flow::Continue;
        };
        let mut state = self.state.lock().unwrap();
        commands::execute(host, &mut state, &args);
        drop(state);
        mod_api::Flow::Cancel
    }

    /// РћР±СЂР°Р±РѕС‚РєР° РєР»Р°РІРёС€ (С‚РѕР»СЊРєРѕ РЅР°Р¶Р°С‚РёРµ, Р±РµР· РїРѕРІС‚РѕСЂРѕРІ СѓРґРµСЂР¶Р°РЅРёСЏ).
    fn input_key(
        &self,
        host: &mut dyn mod_api::ClientHost,
        event: &mut mod_api::InputKeyEvent<'_>,
    ) {
        if event.action != mod_api::KeyAction::Press {
            return;
        }
        // Р’ РёРіСЂРѕРІРѕРј РјРёСЂРµ (Р±РµР· СЌРєСЂР°РЅР°) РєР»Р°РІРёС€Рё РѕР±СЂР°Р±Р°С‚С‹РІР°СЋС‚СЃСЏ РІ client_tick_pre С‡РµСЂРµР·
        // consume_click Р·Р°СЂРµРіРёСЃС‚СЂРёСЂРѕРІР°РЅРЅС‹С… РїСЂРёРІСЏР·РѕРє. Р—РґРµСЃСЊ вЂ” С‚РѕР»СЊРєРѕ РєРѕРіРґР° РѕС‚РєСЂС‹С‚ РЅР°С€ СЌРєСЂР°РЅ,
        // С‡С‚РѕР±С‹ РєР»Р°РІРёС€Рё СЂР°Р±РѕС‚Р°Р»Рё Рё РІ GUI СЃ СѓС‡С‘С‚РѕРј С‚РµРєСѓС‰РµРіРѕ РєРµР№РјР°РїРїРёРЅРіР° РёР· Controls.
        if host.mod_screen() != Some(MOD_ID) {
            return;
        }
        if event.key == "key.keyboard.escape" {
            host.mod_screen_close(MOD_ID);
            return;
        }
        let mut state = self.state.lock().unwrap();
        for spec in keybinds::HOTKEYS {
            let Some((bound_key, modifiers)) = host.mod_key(MOD_ID, spec.id) else {
                continue;
            };
            if bound_key == event.key
                && (modifiers.bits & event.modifiers) == modifiers.bits
            {
                run_hotkey_action(host, &mut state, spec.id);
                return;
            }
        }
    }

    /// Р­РєСЂР°РЅ РјРѕРґР° вЂ” Р·Р°РјРµРЅР°/РѕС‚РєСЂС‹С‚РёРµ.
    fn screen_opening(
        &self,
        _host: &dyn mod_api::ClientHost,
        _event: &mut mod_api::ScreenOpeningEvent,
    ) -> Option<mod_api::ScreenOpening> {
        None
    }

    /// РћС‚СЂРёСЃРѕРІРєР° СЌРєСЂР°РЅР°: GUI РјРѕРґ-СЌРєСЂР°РЅР°.
    fn screen_render_post(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenRenderPostEvent,
    ) {
        if host.mod_screen() != Some(MOD_ID) {
            return;
        }
        let size = event.draw.size();
        let w = size[0] as f32;
        let h = size[1] as f32;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let mouse = event.screen.mouse;
        let mut state = self.state.lock().unwrap();
        let now = std::time::Instant::now();
        crate::gui::update_gui_hover(&mut state, mouse, w, h, now);
        prepare_materials_cache(host, &mut state);
        render_gui(&mut *event.draw, &state, w, h, mouse);
    }
}

// в”Ђв”Ђв”Ђ Crash Report Section в”Ђв”Ђв”Ђ

struct CrashSectionCaches {
    active_placements: usize,
    loaded_schemas: usize,
}

impl mod_api::CrashSection for CrashSectionCaches {
    fn value(&self) -> Option<String> {
        Some(format!(
            "schematic: active_placements={} loaded_schemas={}",
            self.active_placements, self.loaded_schemas
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::litematic::Schematic;
    use crate::schematic::palette::{Palette, PaletteEntry};
    use crate::schematic::region::RegionInfo;

    #[test]
    fn map_palette_matches_full_brightness_and_rejects_missing_colors() {
        assert_eq!(map_palette_rgb(0), None);
        assert_eq!(map_palette_rgb(1), Some(0x7FB2_38));
        assert_eq!(map_palette_rgb(12), Some(0x4040_FF));
        assert_eq!(map_palette_rgb(61), Some(0x7FA7_96));
        assert_eq!(map_palette_rgb(62), None);
        assert_eq!(map_palette_rgb(u8::MAX), None);
    }

    fn sample_schematic() -> Schematic {
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        let region = RegionInfo::from_ids(
            "Main".into(),
            LocalBlockPos::new(0, 0, 0),
            LocalBlockPos::new(2, 1, 1),
            palette,
            &[1, 0],
        )
        .unwrap();
        Schematic::from_regions("House", vec![region])
    }

    fn sample_placement() -> Placement {
        Placement::new(Arc::new(sample_schematic()), LocalBlockPos::new(0, 64, 0))
    }

    #[test]
    #[ignore]
    fn bench_large_outline_and_collection() {
        use std::time::Instant;
        let mut blocks = Vec::with_capacity(16_384);
        'outer: for y in 0..16 {
            for z in 0..32 {
                for x in 0..32 {
                    let opacity = 170u8;
                    blocks.push(render::GhostBlockData::new(
                        100 + x, 64 + y, 100 + z,
                        std::sync::Arc::<str>::from("minecraft:stone"),
                        ((opacity as u32) << 24) | 0x0040_C040,
                    ));
                    if blocks.len() == 16_384 { break 'outer; }
                }
            }
        }
        println!("blocks={} lines16k={}", blocks.len(), render::unplaced_block_outline_lines(&blocks, 16384).len());
        for max_lines in [16_384usize, 65_536, 200_000] {
            let t0 = Instant::now();
            let mut n = 0usize;
            for _ in 0..20 {
                n = render::unplaced_block_outline_lines(&blocks, max_lines).len();
            }
            println!("outline max={} lines={} 20x: {:?}", max_lines, n, t0.elapsed());
        }
    }

    #[test]
    fn adjacent_target_uses_face_normal() {
        assert_eq!(adjacent_target_from_hit(10, 64, 5, 10.0, 64.5, 5.5), (9, 64, 5));
        assert_eq!(adjacent_target_from_hit(10, 64, 5, 11.0, 64.5, 5.5), (11, 64, 5));
        assert_eq!(adjacent_target_from_hit(10, 64, 5, 10.5, 64.0, 5.5), (10, 63, 5));
        assert_eq!(adjacent_target_from_hit(10, 64, 5, 10.5, 65.0, 5.5), (10, 65, 5));
        assert_eq!(adjacent_target_from_hit(10, 64, 5, 10.5, 64.5, 5.0), (10, 64, 4));
        assert_eq!(adjacent_target_from_hit(10, 64, 5, 10.5, 64.5, 6.0), (10, 64, 6));
    }

    #[test]
    fn layer_step_cycles_within_bounds_and_switches_to_single() {
        let mut pl = sample_placement(); // 1 layer high: max_layer = 0
        assert_eq!(placement_max_layer(&pl), 0);
        step_placement_layer(&mut pl, 1);
        assert_eq!(pl.layer_mode, LayerMode::Single { layer: 0 });
        pl.layer_mode = LayerMode::All;
        step_placement_layer(&mut pl, -1);
        assert_eq!(pl.layer_mode, LayerMode::Single { layer: 0 });
    }

    #[test]
    fn range_actions_normalize_bounds() {
        let mut pl = sample_placement();
        pl.schematic = Arc::new({
            let mut palette = Palette::new();
            palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
            palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
            let region = RegionInfo::from_ids(
                "Main".into(),
                LocalBlockPos::new(0, 0, 0),
                LocalBlockPos::new(1, 4, 1),
                palette,
                &[1, 1, 1, 1],
            )
            .unwrap();
            Schematic::from_regions("Tall", vec![region])
        });
        assert_eq!(placement_max_layer(&pl), 3);
        pl.layer_mode = LayerMode::Single { layer: 1 };
        placement_range_expand(&mut pl);
        assert_eq!(pl.layer_mode, LayerMode::Range { min_layer: 1, max_layer: 3 });
        placement_range_shrink(&mut pl);
        assert_eq!(pl.layer_mode, LayerMode::Range { min_layer: 1, max_layer: 2 });
        pl.layer_mode = LayerMode::Range { min_layer: 2, max_layer: 0 };
        placement_range_shrink(&mut pl);
        assert_eq!(pl.layer_mode, LayerMode::Range { min_layer: 0, max_layer: 1 });
        let normalized = normalize_layer_mode(
            LayerMode::Range { min_layer: -5, max_layer: 99 },
            3,
        );
        assert_eq!(normalized, LayerMode::Range { min_layer: 0, max_layer: 3 });
    }

    #[test]
    fn styles_and_compare_modes_cycle_fully() {
        let mut style = RenderStyle::All;
        for _ in 0..5 {
            style = next_render_style(&style);
        }
        assert_eq!(style, RenderStyle::All);
        let mut mode = ComparisonMode::Off;
        for _ in 0..3 {
            mode = next_comparison_mode(&mode);
        }
        assert_eq!(mode, ComparisonMode::Off);
    }

    #[test]
    fn schematic_block_lookup_finds_placed_blocks() {
        let mut state = ModState::new();
        state.in_world = true;
        state.dimension = "minecraft:overworld".into();
        let pl = sample_placement(); // stone at local (0,0,0), (1,0,0); air at (0,0,1)
        let id = pl.id;
        state.current_placement = Some(id);
        state.placements.push(std::sync::RwLock::new(pl));
        let found = schematic_block_at(&state, 0, 64, 0, Some(64)).unwrap();
        assert_eq!(found.0, "minecraft:stone");
        // (1,64,0) вЂ” РІРѕР·РґСѓС… РІ СЃС…РµРјРµ, РЅРµ РЅР°С…РѕРґРёС‚СЃСЏ.
        assert!(schematic_block_at(&state, 1, 64, 0, Some(64)).is_none());
        assert!(schematic_block_at(&state, 0, 64, 1, Some(64)).is_none());
        assert!(schematic_block_at(&state, 5, 64, 0, Some(64)).is_none());
        // РЎР»РѕР№ РІРЅРµ С„РёР»СЊС‚СЂР° РЅРµ РЅР°С…РѕРґРёС‚СЃСЏ.
        state.update_placement(id, |p| p.layer_mode = LayerMode::Single { layer: 1 });
        assert!(schematic_block_at(&state, 0, 64, 0, Some(64)).is_none());
    }

    #[test]
    fn ghost_model_tint_keeps_alpha_and_status_color() {
        assert_eq!(ghost_model_tint(None, 170), 0xAAFF_FFFF);
        // РћС‚СЃСѓС‚СЃС‚РІСѓСЋС‰РёРµ Р±Р»РѕРєРё РїРѕР»СѓРїСЂРѕР·СЂР°С‡РЅС‹Рµ, СѓСЃС‚Р°РЅРѕРІР»РµРЅРЅС‹Рµ вЂ” РїР»РѕС‚РЅР°СЏ Р·РµР»С‘РЅР°СЏ РїРѕРґСЃРІРµС‚РєР°.
        assert_eq!(effective_ghost_alpha(Some(CellStatus::Missing), 170), 170);
        assert_eq!(
            ghost_model_tint(Some(CellStatus::Missing), 170),
            (170u32 << 24) | 0x00FF_8F8F
        );
        let match_alpha = effective_ghost_alpha(Some(CellStatus::Match), 170);
        assert_eq!(match_alpha, 235);
        assert_eq!(
            ghost_model_tint(Some(CellStatus::Match), 170),
            (235u32 << 24) | 0x009C_FF9C
        );
        assert_eq!(effective_ghost_alpha(Some(CellStatus::WrongBlock), 0), 0);
        assert_eq!(effective_ghost_alpha(Some(CellStatus::WrongBlock), 255), 255);
        assert_eq!(
            ghost_model_tint(Some(CellStatus::WrongBlock), 255),
            (255u32 << 24) | 0x00FF_2424
        );
        assert!(match_alpha > effective_ghost_alpha(Some(CellStatus::Missing), 170));
    }

    #[test]
    fn item_candidates_include_aliases() {
        assert_eq!(item_candidates("minecraft:stone"), vec!["minecraft:stone"]);
        let c = item_candidates("minecraft:redstone_wire");
        assert!(c.contains(&"minecraft:redstone".to_string()));
    }

    #[test]
    fn scroll_placement_into_view_follows_current() {
        let dir = std::env::temp_dir().join(format!(
            "rustematica_scroll_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mut state = ModState::new();
        state.set_storage(dir.clone());
        let bytes = sample_schematic().to_litematic().unwrap();
        state.load_schematic(&bytes, "house.litematic").unwrap();
        let mut ids = Vec::new();
        for i in 0..5 {
            ids.push(
                state
                    .add_placement("house", LocalBlockPos::new(i, 64, 0))
                    .unwrap(),
            );
        }
        state.current_placement = Some(*ids.last().unwrap());
        state.ui_scroll[1] = 0;
        scroll_placement_into_view(&mut state);
        assert_eq!(state.ui_scroll[1], 3);
        state.current_placement = Some(ids[0]);
        scroll_placement_into_view(&mut state);
        assert_eq!(state.ui_scroll[1], 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
