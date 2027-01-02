//! GUI мода: общий layout используется и для отрисовки, и для кликов/прокрутки.

use std::collections::HashMap;

use uuid::Uuid;

use crate::i18n::{
    compare_label, either, layer_full, layer_short, mirror_label, on_off, pick, style_label,
    status_label, yes_no, Lang,
};
use crate::material_list::MaterialList;
use crate::placement::placement::{ComparisonMode, LayerMode, PlacementMode};
use crate::state::{MaterialCache, MaterialPresentation, ModState};

pub const TAB_COUNT: usize = 6;
pub const TAB_Y: f32 = 22.0;
pub const TAB_H: f32 = 20.0;
pub const MARGIN: f32 = 12.0;
pub const CONTENT_TOP: f32 = 48.0;
pub const STATUS_H: f32 = 22.0;
pub const ROW_H: f32 = 16.0;
pub const BTN_H: f32 = 18.0;
pub const GAP: f32 = 4.0;
pub const SCROLL_BUTTON_STEP: usize = 3;

const LIST_TOP: f32 = 26.0;
const MATERIALS_TOP: f32 = 32.0;
const MATERIALS_ROW_H: f32 = 18.0;
const MATERIALS_ICON: f32 = 18.0;
const MATERIALS_FOOTER: f32 = 14.0;
const LIST_FOOTER: f32 = 16.0;
const PLACEMENT_ROWS: usize = 2;
const PLACEMENT_BTN_H: f32 = 14.0;
pub const WHEEL_STEP: i32 = 2;
/// Long-hover delay before the tooltip appears.
pub const TOOLTIP_DELAY_MS: u64 = 650;
/// Wrap width and line metrics for long-hover tooltips (GUI pixels).
const TOOLTIP_MAX_CHARS: usize = 46;
const TOOLTIP_LINE_H: f32 = 10.0;
const TOOLTIP_PAD_X: f32 = 6.0;
const TOOLTIP_PAD_Y: f32 = 5.0;
const CHAR_W: f32 = 5.5;

const COL_PANEL: u32 = 0xFF0D0D1A;
const COL_TOP: u32 = 0xFF1A1A2E;
const COL_SEP: u32 = 0xFF3A3A4E;
const COL_TEXT: u32 = 0xFFFFFFFF;
const COL_DIM: u32 = 0xFFB8BCD0;
const COL_MUTED: u32 = 0xFF7A7E92;
const COL_SELECTED_ROW: u32 = 0xFF25335C;
const COL_HOVER_ROW: u32 = 0xFF1B2238;
const COL_TAB_ACTIVE: u32 = 0xFF3E4E86;
const COL_TAB: u32 = 0xFF24263C;
const COL_BTN: u32 = 0xFF2C3354;
const COL_BTN_ON: u32 = 0xFF3A64A8;
const COL_BTN_GREEN: u32 = 0xFF2E6A48;
const COL_BTN_RED: u32 = 0xFF7A2E3A;
const COL_BTN_DISABLED: u32 = 0xFF1C1E2E;
const COL_DISABLED_TEXT: u32 = 0xFF666677;
const COL_OK: u32 = 0xFF55DD66;
const COL_BAD: u32 = 0xFFFF6666;
const COL_WARN: u32 = 0xFFFFAA33;
const COL_STATE: u32 = 0xFFFF66FF;
const COL_EXTRA: u32 = 0xFFAAAAAA;

/// Действие GUI, определённое по клику мыши.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuiAction {
    /// Переключить вкладку.
    SwitchTab(usize),
    /// Прокрутить список текущей вкладки вверх.
    ScrollUp,
    /// Прокрутить список текущей вкладки вниз.
    ScrollDown,
    /// Выбрать схему по ключу.
    SelectSchema(String),
    /// Добавить размещение выбранной схемы.
    AddPlacement,
    /// Перечитать каталог схем.
    ReloadSchemas,
    /// Open the system file dialog and import the selected schematic.
    ImportSchema,
    /// Open the schemas folder in the desktop file manager.
    OpenSchemasFolder,
    /// Сделать размещение текущим.
    SelectPlacement(Uuid),
    /// Удалить текущее размещение.
    DeletePlacement,
    /// Повернуть текущее размещение против часовой.
    RotateCcw,
    /// Повернуть текущее размещение по часовой.
    RotateCw,
    /// Отразить текущее размещение.
    Mirror,
    /// Перенести текущее размещение к игроку.
    MoveToPlayer,
    /// Показать/скрыть текущее размещение.
    ToggleVisible,
    /// Следующий стиль рендера.
    StyleNext,
    /// Следующий режим сравнения.
    CompareNext,
    /// Проверить текущее размещение.
    RunVerify,
    /// Уменьшить прозрачность текущего размещения.
    OpacityDown,
    /// Увеличить прозрачность текущего размещения.
    OpacityUp,
    /// Установить режим слоёв.
    SetLayerMode(LayerMode),
    /// Слой вниз.
    LayerDown,
    /// Слой вверх.
    LayerUp,
    /// Слой по позиции игрока.
    LayerToPlayer,
    /// Уменьшить верхнюю границу диапазона.
    RangeShrink,
    /// Увеличить верхнюю границу диапазона.
    RangeExpand,
    /// Уменьшить глобальную прозрачность.
    ConfigOpacityDown,
    /// Увеличить глобальную прозрачность.
    ConfigOpacityUp,
    /// Уменьшить throttle Easy Place.
    ThrottleDown,
    /// Увеличить throttle Easy Place.
    ThrottleUp,
    /// Переключить контур региона.
    ToggleOutline,
    /// Переключить окантовку неустановленных блоков.
    ToggleBlockOutline,
    /// Переключить маркер начала координат.
    ToggleOrigin,
    /// Включить/выключить Easy Place.
    ToggleEasyPlace,
    /// Переключить режим перемещения (Free / Crosshair).
    ToggleMoveMode,
    /// Начать/завершить перемещение текущего размещения.
    ToggleMoving,
    /// Сместить текущее размещение по X/Y/Z.
    ShiftOrigin(i32, i32, i32),
    /// Сохранить состояние и конфиг.
    SaveState,
    /// Переключить язык интерфейса (English / Русский).
    ToggleLanguage,
    /// Close the floating mod window (X in the title bar).
    CloseScreen,
}

/// Подписи вкладок на выбранном языке.
pub fn tab_label(lang: Lang, index: usize) -> &'static str {
    let labels = match lang {
        Lang::En => ["Schemas", "Places", "Layers", "Verify", "Mats", "Settings"],
        Lang::Ru => ["Схемы", "Размещения", "Слои", "Проверка", "Материалы", "Настройки"],
    };
    labels[index.min(TAB_COUNT - 1)]
}

/// Ширина кнопки под её текст (GUI-пиксели, ориентир 5.5 px/символ).
fn label_width(label: &str, min_width: f32) -> f32 {
    (label.chars().count() as f32 * 5.5 + 12.0).max(min_width)
}

#[derive(Clone, Debug, PartialEq)]
enum ElementKind {
    Tab { active: bool },
    Button { enabled: bool, fill: u32 },
    Row { selected: bool },
    Text { color: u32 },
    MaterialRow {
        count: String,
        icon: Option<mod_api::ItemKey>,
        fallback_color: u32,
        striped: bool,
    },
}

#[derive(Clone, Debug)]
struct GuiElement {
    rect: [f32; 4],
    label: String,
    action: Option<GuiAction>,
    kind: ElementKind,
}

/// Floating mod window size for the whole GUI area `w`×`h` (GUI pixels).
/// Slightly enlarged while keeping a strip of the game visible on every side.
pub fn window_size(w: f32, h: f32) -> [f32; 2] {
    let ww = (w - 16.0)
        .clamp(320.0, 600.0)
        .min((w - 12.0).max(120.0));
    let wh = (h - 16.0)
        .clamp(206.0, 400.0)
        .min((h - 12.0).max(80.0));
    [ww, wh]
}

/// Window rectangle `[x, y, w, h]` for screen size `w`×`h` and a saved
/// offset from the centred position. Always clamped inside the screen.
pub fn window_rect(w: f32, h: f32, offset: [f32; 2]) -> [f32; 4] {
    let [ww, wh] = window_size(w, h);
    let base_x = (w - ww) * 0.5;
    let base_y = (h - wh) * 0.5;
    let x = (base_x + offset[0]).clamp(0.0, (w - ww).max(0.0));
    let y = (base_y + offset[1]).clamp(0.0, (h - wh).max(0.0));
    [x, y, ww, wh]
}

/// Clamp a drag offset so the window stays fully on screen.
pub fn clamp_window_offset(w: f32, h: f32, offset: [f32; 2]) -> [f32; 2] {
    let [ww, wh] = window_size(w, h);
    let base_x = (w - ww) * 0.5;
    let base_y = (h - wh) * 0.5;
    [
        offset[0].clamp(-base_x, w - ww - base_x),
        offset[1].clamp(-base_y, h - wh - base_y),
    ]
}

/// Title-bar rectangle of the floating window for dragging.
pub fn window_title_rect(w: f32, h: f32, offset: [f32; 2]) -> [f32; 4] {
    let rect = window_rect(w, h, offset);
    [rect[0], rect[1], rect[2], 20.0]
}

/// Whether `mouse` is over the window title bar.
pub fn point_in_window_title(w: f32, h: f32, offset: [f32; 2], mouse: [f32; 2]) -> bool {
    let rect = window_title_rect(w, h, offset);
    mouse[0] >= rect[0]
        && mouse[0] <= rect[0] + rect[2]
        && mouse[1] >= rect[1]
        && mouse[1] <= rect[1] + rect[3]
}

fn point_in_rect(x: f32, y: f32, rect: &[f32; 4]) -> bool {
    x >= rect[0] && x <= rect[0] + rect[2] && y >= rect[1] && y <= rect[1] + rect[3]
}

fn max_chars(width: f32) -> usize {
    ((width / 5.5).floor() as usize).max(4)
}

fn fit(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    if limit <= 2 {
        return text.chars().take(limit).collect();
    }
    let mut out: String = text.chars().take(limit - 2).collect();
    out.push_str("..");
    out
}

fn brighten(color: u32, add: u32) -> u32 {
    let a = color & 0xFF00_0000;
    let r = (((color >> 16) & 0xFF) + add).min(255);
    let g = (((color >> 8) & 0xFF) + add).min(255);
    let b = ((color & 0xFF) + add).min(255);
    a | (r << 16) | (g << 8) | b
}

fn short_uuid(id: &Uuid) -> String {
    id.to_string().chars().take(8).collect()
}

fn sorted_schema_keys(state: &ModState) -> Vec<String> {
    let mut keys: Vec<String> = state.schemas.keys().cloned().collect();
    keys.sort();
    keys
}

fn layer_kind(mode: &LayerMode) -> u8 {
    match mode {
        LayerMode::All => 0,
        LayerMode::Single { .. } => 1,
        LayerMode::Range { .. } => 2,
        LayerMode::AllAbove { .. } => 3,
        LayerMode::AllBelow { .. } => 4,
        LayerMode::PlayerLayer => 5,
    }
}

fn layer_anchor(mode: &LayerMode) -> i32 {
    match mode {
        LayerMode::Single { layer } => *layer,
        LayerMode::Range { min_layer, .. } => *min_layer,
        LayerMode::AllAbove { min_layer } => *min_layer,
        LayerMode::AllBelow { max_layer } => *max_layer,
        _ => 0,
    }
}

/// Short, readable schema name: file name without folders and extension.
fn friendly_source_name(key: &str) -> String {
    let file = key.rsplit(['/', '\\']).next().unwrap_or(key);
    let stem = file
        .rsplit_once('.')
        .map(|(stem, _ext)| stem)
        .unwrap_or(file);
    stem.trim().to_string()
}

/// Пересчитать кэш материалов, если сменился источник (текущее размещение или выбранная схема).
pub fn ensure_materials_cache(state: &mut ModState) {
    let lang = state.ui_language;
    let current = state.current_placement_clone();
    let (key, source_label, list) = if let Some(pl) = current {
        let schema_name = state.schema_key_of(&pl.schematic);
        let friendly = friendly_source_name(&schema_name);
        let source_label = if friendly.is_empty() || friendly == "schematic" {
            format!(
                "{} {}",
                pick(lang, "Placement", "Размещение"),
                short_uuid(&pl.id)
            )
        } else {
            friendly
        };
        (
            format!("p:{}", pl.id),
            source_label,
            MaterialList::from_placement(&pl),
        )
    } else if let Some(key) = state.selected_schema.clone() {
        if let Some(schema) = state.schemas.get(&key) {
            let friendly = friendly_source_name(&key);
            let source_label = if friendly.is_empty() {
                pick(lang, "Schematic", "Схема").to_string()
            } else {
                friendly
            };
            (
                format!("s:{}", key),
                source_label,
                MaterialList::from_schematic(schema),
            )
        } else {
            (String::new(), String::new(), MaterialList::new())
        }
    } else {
        (String::new(), String::new(), MaterialList::new())
    };
    if key.is_empty() {
        state.materials_cache = None;
        return;
    }
    let fresh = state
        .materials_cache
        .as_ref()
        .map(|c| c.key == key && c.source_label == source_label)
        .unwrap_or(false);
    if !fresh {
        state.materials_cache = Some(MaterialCache {
            key,
            source_label,
            list,
            presentation: HashMap::new(),
            presented_key: None,
        });
    }
}

/// Humanize a block id for the rare block without a translation.
pub fn humanize_block_id(block_id: &str) -> String {
    let (namespace, path) = block_id.split_once(':').unwrap_or(("minecraft", block_id));
    let words = path
        .split(['_', '-'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut word: String = first.to_uppercase().collect();
                    word.push_str(&chars.as_str().to_lowercase());
                    word
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    if namespace == "minecraft" {
        words
    } else {
        format!("{}: {}", namespace, words)
    }
}

/// Resolve an item key that can draw this block's icon.
fn resolve_material_item(
    host: &dyn mod_api::ClientHost,
    block_id: &str,
) -> Option<mod_api::ItemKey> {
    for candidate in crate::item_candidates(block_id) {
        if let Ok(ident) = mod_api::Identifier::parse(&candidate) {
            if let Some(key) = host.item_key(&ident) {
                return Some(key);
            }
        }
    }
    None
}

/// Block name in the game's applied language, else a readable id.
fn block_display_name(host: &dyn mod_api::ClientHost, block_id: &str) -> String {
    let (namespace, path) = block_id.split_once(':').unwrap_or(("minecraft", block_id));
    let key = format!("block.{}.{}", namespace, path);
    if let Some(name) = mod_api::prelude::ConfigClientHost::translate(host, &key) {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    humanize_block_id(block_id)
}

/// ARGB fallback colour for blocks that have no item icon.
fn material_fallback_color(host: &dyn mod_api::ClientHost, block_id: &str) -> u32 {
    if let Some(state) = host.block_state_id(block_id) {
        let states = mod_api::HostBlockStates::block_states(host);
        if let Some(map_id) = states.map_color(state) {
            if map_id != 0 {
                if let Some(rgba) = states.map_color_rgba((map_id << 2) | 2) {
                    if rgba[3] != 0 {
                        return (u32::from(rgba[3]) << 24)
                            | (u32::from(rgba[0]) << 16)
                            | (u32::from(rgba[1]) << 8)
                            | u32::from(rgba[2]);
                    }
                }
            }
        }
    }
    if let Some(rgb) = crate::approximate_block_rgb(block_id) {
        return 0xFF00_0000 | rgb;
    }
    let mut hash = 2_166_136_261u32;
    for byte in block_id.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(16_777_619);
    }
    0xFF00_0000
        | ((110 + ((hash >> 16) & 0x3F)) << 16)
        | ((110 + ((hash >> 8) & 0x3F)) << 8)
        | (110 + (hash & 0x3F))
}

/// Prepare localized names, item icons and fallback colours for the materials cache.
pub fn prepare_materials_cache(host: &dyn mod_api::ClientHost, state: &mut ModState) {
    ensure_materials_cache(state);
    let game_lang = host
        .client_session()
        .client_language()
        .unwrap_or_default();
    let (stamp, block_ids) = {
        let Some(cache) = state.materials_cache.as_ref() else {
            return;
        };
        let stamp = format!("{}|{}", cache.key, game_lang);
        if cache.presented_key.as_deref() == Some(stamp.as_str()) {
            return;
        }
        let ids: Vec<String> = cache.list.iter().map(|e| e.block_id.clone()).collect();
        (stamp, ids)
    };
    let mut presentation = HashMap::with_capacity(block_ids.len());
    for block_id in block_ids {
        let item = resolve_material_item(host, &block_id);
        let name = block_display_name(host, &block_id);
        let fallback_color = material_fallback_color(host, &block_id);
        presentation.insert(
            block_id,
            MaterialPresentation {
                name,
                item,
                fallback_color,
            },
        );
    }
    if let Some(cache) = state.materials_cache.as_mut() {
        cache.presentation = presentation;
        cache.presented_key = Some(stamp);
    }
}

fn list_visible_rows(ch: f32, top: f32) -> usize {
    (((ch - top - LIST_FOOTER) / ROW_H).floor() as usize).max(1)
}

fn materials_visible_rows(ch: f32) -> usize {
    (((ch - MATERIALS_TOP - MATERIALS_FOOTER) / MATERIALS_ROW_H).floor() as usize).max(1)
}

/// Максимальное смещение прокрутки для вкладки.
pub fn max_scroll_for_tab(state: &ModState, tab: usize, w: f32, h: f32) -> usize {
    let win = window_rect(w, h, state.gui_window_offset);
    let cw = win[2] - 2.0 * MARGIN;
    let ch = win[3] - CONTENT_TOP - STATUS_H;
    if cw < 80.0 || ch < 16.0 {
        return 0;
    }
    match tab {
        0 => state.schemas.len().saturating_sub(list_visible_rows(ch, LIST_TOP)),
        1 => state.placements.len().saturating_sub(PLACEMENT_ROWS),
        4 => state
            .materials_cache
            .as_ref()
            .map(|c| c.list.unique_count())
            .unwrap_or(0)
            .saturating_sub(materials_visible_rows(ch)),
        _ => 0,
    }
}

/// Прокрутить список текущей вкладки на `delta` строк (отрицательное — вверх).
pub fn apply_scroll(state: &mut ModState, delta: i32, w: f32, h: f32) {
    let tab = state.current_tab.min(TAB_COUNT - 1);
    let max = max_scroll_for_tab(state, tab, w, h);
    let current = state.ui_scroll[tab].min(max) as i32;
    state.ui_scroll[tab] = (current + delta).clamp(0, max as i32) as usize;
}

struct LayoutBuilder {
    elements: Vec<GuiElement>,
    cx: f32,
    cy: f32,
    cw: f32,
    ch: f32,
    w: f32,
}

impl LayoutBuilder {
    fn new(win: [f32; 4]) -> Option<Self> {
        let [wx, wy, ww, wh] = win;
        let cw = ww - 2.0 * MARGIN;
        let ch = wh - CONTENT_TOP - STATUS_H;
        if cw < 80.0 || ch < 24.0 {
            return None;
        }
        Some(Self {
            elements: Vec::new(),
            cx: wx + MARGIN,
            cy: wy + CONTENT_TOP,
            cw,
            ch,
            w: ww,
        })
    }

    fn text(&mut self, x: f32, y: f32, text: impl Into<String>, color: u32) {
        let width = (self.cx + self.cw - x).max(0.0);
        self.elements.push(GuiElement {
            rect: [x, y, width, 10.0],
            label: text.into(),
            action: None,
            kind: ElementKind::Text { color },
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn button(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: impl Into<String>,
        action: GuiAction,
        enabled: bool,
        fill: u32,
    ) {
        self.elements.push(GuiElement {
            rect: [x, y, w, h],
            label: label.into(),
            action: Some(action),
            kind: ElementKind::Button { enabled, fill },
        });
    }

    fn row(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: impl Into<String>,
        action: GuiAction,
        selected: bool,
    ) {
        self.elements.push(GuiElement {
            rect: [x, y, w, h],
            label: label.into(),
            action: Some(action),
            kind: ElementKind::Row { selected },
        });
    }

    fn button_row(&mut self, y: f32, h: f32, buttons: Vec<(String, GuiAction, bool, u32)>) {
        let n = buttons.len();
        if n == 0 {
            return;
        }
        let inner_x = self.cx + 4.0;
        let avail = self.cw - 8.0;
        let bw = (avail - GAP * (n as f32 - 1.0)) / n as f32;
        for (i, (label, action, enabled, fill)) in buttons.into_iter().enumerate() {
            let x = inner_x + i as f32 * (bw + GAP);
            self.button(x, y, bw, h, label, action, enabled, fill);
        }
    }

    fn header_buttons_right(&mut self, buttons: Vec<(f32, String, GuiAction, bool, u32)>) {
        let y = self.cy + 4.0;
        let mut x = self.cx + self.cw - 4.0;
        for (width, label, action, enabled, fill) in buttons {
            x -= width;
            self.button(x, y, width, BTN_H, label, action, enabled, fill);
            x -= GAP;
        }
    }

    fn can_add(&self, state: &ModState) -> bool {
        state
            .selected_schema
            .as_ref()
            .map(|key| state.schemas.contains_key(key))
            .unwrap_or(false)
    }
}

fn build_tab(lb: &mut LayoutBuilder, state: &ModState, tab: usize) {
    let cx = lb.cx;
    let cy = lb.cy;
    let cw = lb.cw;
    let ch = lb.ch;
    let w = lb.w;

    match tab {
        0 => build_schemas_tab(lb, state, cx, cy, cw, w),
        1 => build_placements_tab(lb, state, cx, cy, cw),
        2 => build_layers_tab(lb, state, cx, cy, cw),
        3 => build_verify_tab(lb, state, cx, cy, cw),
        4 => build_materials_tab(lb, state, cx, cy, cw, ch),
        _ => build_settings_tab(lb, state, cx, cy, cw),
    }
}

/// Right-side preview panel inside the Schemas tab, when the panel is wide
/// enough to keep the schema list usable.
pub fn schemas_preview_rect(cx: f32, cy: f32, cw: f32, ch: f32) -> Option<[f32; 4]> {
    let avail_h = ch - LIST_TOP - LIST_FOOTER;
    if cw < 240.0 || avail_h < 48.0 {
        return None;
    }
    let preview_w = (cw * 0.38).clamp(104.0, 184.0).min(cw - 150.0);
    if preview_w < 84.0 {
        return None;
    }
    let x = cx + cw - 4.0 - preview_w;
    let y = cy + LIST_TOP;
    Some([x, y, preview_w, avail_h])
}

fn build_schemas_tab(lb: &mut LayoutBuilder, state: &ModState, cx: f32, cy: f32, cw: f32, _w: f32) {
    let lang = state.ui_language;
    let keys = sorted_schema_keys(state);
    let n = keys.len();
    let list_y = cy + LIST_TOP;
    let footer_y = cy + lb.ch - LIST_FOOTER;
    let visible = list_visible_rows(lb.ch, LIST_TOP);
    let max_scroll = n.saturating_sub(visible);
    let scroll = state.ui_scroll[0].min(max_scroll);
    let can_add = lb.can_add(state);
    let preview = schemas_preview_rect(cx, cy, cw, lb.ch);
    let list_w = match preview {
        Some(rect) => rect[0] - 8.0 - cx,
        None => cw,
    };

    let add_label = pick(lang, "Add placement", "Добавить");
    let reload_label = pick(lang, "Reload", "Обновить");
    let folder_label = if cfg!(target_os = "ios") {
        pick(lang, "Files...", "Файлы...")
    } else {
        pick(lang, "Open folder", "Открыть")
    };
    let import_label = pick(lang, "Import...", "Импорт...");
    lb.header_buttons_right(vec![
        (
            label_width(add_label, 0.0),
            add_label.into(),
            GuiAction::AddPlacement,
            can_add,
            if can_add { COL_BTN_GREEN } else { COL_BTN_DISABLED },
        ),
        (
            label_width(reload_label, 48.0),
            reload_label.into(),
            GuiAction::ReloadSchemas,
            true,
            COL_BTN,
        ),
        (18.0, "v".into(), GuiAction::ScrollDown, n > visible, COL_BTN),
        (18.0, "^".into(), GuiAction::ScrollUp, n > visible, COL_BTN),
        (
            label_width(folder_label, 0.0),
            folder_label.into(),
            GuiAction::OpenSchemasFolder,
            true,
            COL_BTN,
        ),
        (
            label_width(import_label, 0.0),
            import_label.into(),
            GuiAction::ImportSchema,
            true,
            COL_BTN,
        ),
    ]);

    if keys.is_empty() {
        lb.text(
            cx + 10.0,
            list_y + 4.0,
            pick(lang, "No schemas loaded.", "Схемы не загружены."),
            COL_DIM,
        );
        let dir = state.storage.schemas_dir().display().to_string();
        let line2 = either(
            lang,
            format!("Use Import... or put .litematic/.schem files into: {}", dir),
            format!("Нажмите Импорт или положите файлы .litematic/.schem в: {}", dir),
        );
        lb.text(
            cx + 10.0,
            list_y + 22.0,
            fit(&line2, max_chars(list_w - 20.0)),
            COL_MUTED,
        );
        let line3 = pick(
            lang,
            "Files are picked up automatically (~2s); Reload forces refresh.",
            "Файлы подхватываются автоматически (~2 с); Обновить перечитывает папку.",
        );
        lb.text(
            cx + 10.0,
            list_y + 40.0,
            fit(line3, max_chars(list_w - 20.0)),
            COL_MUTED,
        );
    } else {
        for (di, key) in keys.iter().enumerate().skip(scroll).take(visible) {
            let schema = &state.schemas[key];
            let is_selected = state.selected_schema.as_deref() == Some(key.as_str());
            let (sx, sy, sz) = schema.size().unwrap_or((0, 0, 0));
            let label = format!(
                "{} {} [{}x{}x{}]",
                if is_selected { "★" } else { "•" },
                key,
                sx,
                sy,
                sz
            );
            let ry = list_y + (di - scroll) as f32 * ROW_H;
            lb.row(
                cx + 2.0,
                ry,
                list_w - 4.0,
                ROW_H,
                fit(&label, max_chars(list_w - 20.0)),
                GuiAction::SelectSchema(key.clone()),
                is_selected,
            );
        }
    }

    let selected = state
        .selected_schema
        .as_deref()
        .unwrap_or_else(|| pick(lang, "none", "нет"));
    let foot = if n == 0 {
        format!("{}: {}", pick(lang, "Selected", "Выбрана"), selected)
    } else {
        format!(
            "{}-{} {} {} | {}: {}",
            scroll + 1,
            (scroll + visible).min(n),
            pick(lang, "of", "из"),
            n,
            pick(lang, "Selected", "Выбрана"),
            selected
        )
    };
    lb.text(
        cx + 8.0,
        footer_y,
        fit(&foot, max_chars(cw - 16.0)),
        COL_MUTED,
    );
}

fn build_placements_tab(lb: &mut LayoutBuilder, state: &ModState, cx: f32, cy: f32, cw: f32) {
    let lang = state.ui_language;
    let ids = state.placement_ids();
    let n = ids.len();
    let current = state.current_placement;
    let current_pl = state.current_placement_clone();
    let can_add = lb.can_add(state);

    lb.text(cx + 8.0, cy + 8.0, pick(lang, "Placements", "Размещения"), COL_TEXT);
    let add_label = pick(lang, "Add", "Добавить");
    let del_label = pick(lang, "Del", "Удалить");
    lb.header_buttons_right(vec![
        (
            label_width(add_label, 38.0),
            add_label.into(),
            GuiAction::AddPlacement,
            can_add,
            if can_add { COL_BTN_GREEN } else { COL_BTN_DISABLED },
        ),
        (
            label_width(del_label, 38.0),
            del_label.into(),
            GuiAction::DeletePlacement,
            current.is_some(),
            if current.is_some() { COL_BTN_RED } else { COL_BTN_DISABLED },
        ),
        (18.0, "v".into(), GuiAction::ScrollDown, n > PLACEMENT_ROWS, COL_BTN),
        (18.0, "^".into(), GuiAction::ScrollUp, n > PLACEMENT_ROWS, COL_BTN),
    ]);

    let list_y = cy + 20.0;
    let max_scroll = n.saturating_sub(PLACEMENT_ROWS);
    let scroll = state.ui_scroll[1].min(max_scroll);

    if n == 0 {
        lb.text(
            cx + 10.0,
            list_y + 2.0,
            pick(lang, "No placements yet.", "Размещений пока нет."),
            COL_DIM,
        );
        let hint = pick(
            lang,
            "Select a schema on Schemas tab, then press Add.",
            "Выберите схему на вкладке Схемы и нажмите Добавить.",
        );
        lb.text(
            cx + 10.0,
            list_y + 16.0,
            fit(hint, max_chars(cw - 20.0)),
            COL_MUTED,
        );
    } else {
        for (di, id) in ids.iter().enumerate().skip(scroll).take(PLACEMENT_ROWS) {
            let Some(pl) = state.placement_clone(*id) else {
                continue;
            };
            let is_selected = current == Some(*id);
            let sname = fit(&state.schema_key_of(&pl.schematic), 14);
            let mode_tag = if pl.moving {
                if pl.placement_mode == PlacementMode::Crosshair {
                    pick(lang, " [aim]", " [цель]")
                } else {
                    pick(lang, " [free]", " [своб]")
                }
            } else {
                ""
            };
            let hidden_tag = if pl.visible {
                ""
            } else {
                pick(lang, " [hidden]", " [скрыто]")
            };
            let stats = either(
                lang,
                format!(
                    "R:{} M:{} L:{} C:{}",
                    pl.rotation.degrees(),
                    mirror_label(lang, &pl.mirror).to_uppercase(),
                    layer_short(lang, &pl.layer_mode),
                    compare_label(lang, &pl.comparison_mode)
                ),
                format!(
                    "П:{} О:{} С:{} Ср:{}",
                    pl.rotation.degrees(),
                    mirror_label(lang, &pl.mirror).to_uppercase(),
                    layer_short(lang, &pl.layer_mode),
                    compare_label(lang, &pl.comparison_mode)
                ),
            );
            let label = format!(
                "{} {} {} {}{}{}",
                if is_selected { "★" } else { "•" },
                short_uuid(id),
                sname,
                stats,
                hidden_tag,
                mode_tag
            );
            let ry = list_y + (di - scroll) as f32 * ROW_H;
            lb.row(
                cx + 2.0,
                ry,
                cw - 4.0,
                ROW_H,
                fit(&label, max_chars(cw - 20.0)),
                GuiAction::SelectPlacement(*id),
                is_selected,
            );
        }
    }

    let detail_y = list_y + PLACEMENT_ROWS as f32 * ROW_H + 3.0;
    if let Some(pl) = current_pl {
        let dim = pl.dimension.strip_prefix("minecraft:").unwrap_or(&pl.dimension);
        let line1 = either(
            lang,
            format!(
                "Origin: {}, {}, {} | Dim: {}",
                pl.origin.x, pl.origin.y, pl.origin.z, dim
            ),
            format!(
                "Начало: {}, {}, {} | Изм.: {}",
                pl.origin.x, pl.origin.y, pl.origin.z, dim
            ),
        );
        lb.text(
            cx + 8.0,
            detail_y,
            fit(&line1, max_chars(cw - 16.0)),
            COL_DIM,
        );
        let line2 = either(
            lang,
            format!(
                "Layer: {} | Opacity: {} | Style: {} | Compare: {}",
                layer_full(lang, &pl.layer_mode),
                pl.opacity,
                style_label(lang, &pl.render_style),
                compare_label(lang, &pl.comparison_mode)
            ),
            format!(
                "Слои: {} | Прозрачность: {} | Стиль: {} | Сравнение: {}",
                layer_full(lang, &pl.layer_mode),
                pl.opacity,
                style_label(lang, &pl.render_style),
                compare_label(lang, &pl.comparison_mode)
            ),
        );
        lb.text(
            cx + 8.0,
            detail_y + 11.0,
            fit(&line2, max_chars(cw - 16.0)),
            COL_DIM,
        );
        let row_y = detail_y + 22.0;
        let row_step = 15.0;
        lb.button_row(
            row_y,
            PLACEMENT_BTN_H,
            vec![
                (pick(lang, "Rot CCW", "Влево").into(), GuiAction::RotateCcw, true, COL_BTN),
                (pick(lang, "Rot CW", "Вправо").into(), GuiAction::RotateCw, true, COL_BTN),
                (pick(lang, "Mirror", "Отразить").into(), GuiAction::Mirror, true, COL_BTN),
                (pick(lang, "To player", "К игроку").into(), GuiAction::MoveToPlayer, true, COL_BTN),
            ],
        );
        lb.button_row(
            row_y + row_step,
            PLACEMENT_BTN_H,
            vec![
                (
                    pick(lang, if pl.visible { "Hide" } else { "Show" }, if pl.visible { "Скрыть" } else { "Показать" }).into(),
                    GuiAction::ToggleVisible,
                    true,
                    if pl.visible { COL_BTN } else { COL_BTN_ON },
                ),
                (
                    format!(
                        "{}: {}",
                        pick(lang, "Style", "Стиль"),
                        style_label(lang, &pl.render_style)
                    ),
                    GuiAction::StyleNext,
                    true,
                    COL_BTN,
                ),
                (
                    format!(
                        "{}: {}",
                        pick(lang, "Cmp", "Сравн."),
                        compare_label(lang, &pl.comparison_mode)
                    ),
                    GuiAction::CompareNext,
                    true,
                    if pl.comparison_mode == ComparisonMode::Off { COL_BTN } else { COL_BTN_ON },
                ),
                (pick(lang, "Verify", "Проверить").into(), GuiAction::RunVerify, true, COL_BTN_GREEN),
            ],
        );
        lb.button_row(
            row_y + 2.0 * row_step,
            PLACEMENT_BTN_H,
            vec![
                (pick(lang, "Layer -", "Слой -").into(), GuiAction::LayerDown, true, COL_BTN),
                (pick(lang, "Layer +", "Слой +").into(), GuiAction::LayerUp, true, COL_BTN),
                (pick(lang, "Opacity -", "Прозр. -").into(), GuiAction::OpacityDown, true, COL_BTN),
                (pick(lang, "Opacity +", "Прозр. +").into(), GuiAction::OpacityUp, true, COL_BTN),
            ],
        );
        let crosshair = pl.placement_mode == PlacementMode::Crosshair;
        lb.button_row(
            row_y + 3.0 * row_step,
            PLACEMENT_BTN_H,
            vec![
                (
                    pick(
                        lang,
                        if crosshair { "Mode: Crosshair" } else { "Mode: Free" },
                        if crosshair { "Режим: цель" } else { "Режим: своб." },
                    )
                    .into(),
                    GuiAction::ToggleMoveMode,
                    true,
                    if crosshair { COL_BTN_ON } else { COL_BTN },
                ),
                (
                    either(
                        lang,
                        format!("Move: {}", on_off(lang, pl.moving)),
                        format!("Движ.: {}", on_off(lang, pl.moving)),
                    ),
                    GuiAction::ToggleMoving,
                    true,
                    if pl.moving { COL_BTN_GREEN } else { COL_BTN },
                ),
                ("X -".into(), GuiAction::ShiftOrigin(-1, 0, 0), true, COL_BTN),
                ("X +".into(), GuiAction::ShiftOrigin(1, 0, 0), true, COL_BTN),
            ],
        );
        lb.button_row(
            row_y + 4.0 * row_step,
            PLACEMENT_BTN_H,
            vec![
                ("Y -".into(), GuiAction::ShiftOrigin(0, -1, 0), true, COL_BTN),
                ("Y +".into(), GuiAction::ShiftOrigin(0, 1, 0), true, COL_BTN),
                ("Z -".into(), GuiAction::ShiftOrigin(0, 0, -1), true, COL_BTN),
                ("Z +".into(), GuiAction::ShiftOrigin(0, 0, 1), true, COL_BTN),
            ],
        );
    } else {
        let hint = pick(
            lang,
            "Select a placement above, or press Add (select a schema first).",
            "Выберите размещение выше или нажмите Добавить.",
        );
        lb.text(
            cx + 10.0,
            detail_y + 8.0,
            fit(hint, max_chars(cw - 20.0)),
            COL_MUTED,
        );
    }
}

fn build_layers_tab(lb: &mut LayoutBuilder, state: &ModState, cx: f32, cy: f32, cw: f32) {
    let lang = state.ui_language;
    lb.text(cx + 8.0, cy + 8.0, pick(lang, "Layers", "Слои"), COL_TEXT);
    let Some(pl) = state.current_placement_clone() else {
        let hint = pick(
            lang,
            "No active placement. Select or add one on Places tab.",
            "Нет активного размещения (вкладка Размещения).",
        );
        lb.text(
            cx + 8.0,
            cy + 30.0,
            fit(hint, max_chars(cw - 16.0)),
            COL_MUTED,
        );
        return;
    };
    let (min_y, max_y) = pl.schematic.bounds().map(|b| (b.1, b.4)).unwrap_or((0, 0));
    let max_layer = (max_y - min_y).max(0);
    let anchor = layer_anchor(&pl.layer_mode).clamp(0, max_layer);

    let info = either(
        lang,
        format!(
            "Local layers: 0..{} | World Y: {}..{} | Current: {}",
            max_layer,
            pl.origin.y + min_y,
            pl.origin.y + max_y,
            layer_full(lang, &pl.layer_mode)
        ),
        format!(
            "Локальные слои: 0..{} | Мир Y: {}..{} | Текущий: {}",
            max_layer,
            pl.origin.y + min_y,
            pl.origin.y + max_y,
            layer_full(lang, &pl.layer_mode)
        ),
    );
    lb.text(
        cx + 8.0,
        cy + 30.0,
        fit(&info, max_chars(cw - 16.0)),
        COL_DIM,
    );
    let hint = pick(
        lang,
        "Mode below; ] = layer up, [ = layer down, Range +/- edits upper bound.",
        "Режим ниже; ] = слой вверх, [ = слой вниз, Диапазон +/- меняет верхнюю границу.",
    );
    lb.text(
        cx + 8.0,
        cy + 45.0,
        fit(hint, max_chars(cw - 16.0)),
        COL_MUTED,
    );

    let mode_candidates: [(&str, LayerMode); 6] = [
        (pick(lang, "All", "Все"), LayerMode::All),
        (pick(lang, "Single", "Один"), LayerMode::Single { layer: anchor }),
        (
            pick(lang, "Range", "Диапазон"),
            LayerMode::Range {
                min_layer: anchor,
                max_layer: (anchor + 2).min(max_layer),
            },
        ),
        (
            pick(lang, "Above", "Выше"),
            LayerMode::AllAbove { min_layer: anchor },
        ),
        (
            pick(lang, "Below", "Ниже"),
            LayerMode::AllBelow { max_layer: anchor },
        ),
        (
            pick(lang, "Player", "Игрок"),
            LayerMode::PlayerLayer,
        ),
    ];
    let active_kind = layer_kind(&pl.layer_mode);
    lb.button_row(
        cy + 62.0,
        BTN_H,
        mode_candidates
            .into_iter()
            .map(|(label, mode)| {
                let active = layer_kind(&mode) == active_kind;
                (
                    label.to_string(),
                    GuiAction::SetLayerMode(mode),
                    true,
                    if active { COL_BTN_ON } else { COL_BTN },
                )
            })
            .collect(),
    );
    lb.button_row(
        cy + 86.0,
        BTN_H,
        vec![
            (pick(lang, "Layer -", "Слой -").into(), GuiAction::LayerDown, true, COL_BTN),
            (pick(lang, "Layer +", "Слой +").into(), GuiAction::LayerUp, true, COL_BTN),
            (pick(lang, "From player", "От игрока").into(), GuiAction::LayerToPlayer, true, COL_BTN),
            (pick(lang, "Range -", "Диап. -").into(), GuiAction::RangeShrink, true, COL_BTN),
            (pick(lang, "Range +", "Диап. +").into(), GuiAction::RangeExpand, true, COL_BTN),
        ],
    );
    if let Some((min_x, _min_y, min_z, max_x, _max_y, max_z)) = pl.world_bounds() {
        let bounds = either(
            lang,
            format!(
                "World bounds: X {}..{} Z {}..{} | Origin: {}, {}, {}",
                min_x, max_x, min_z, max_z, pl.origin.x, pl.origin.y, pl.origin.z
            ),
            format!(
                "Границы мира: X {}..{} Z {}..{} | Начало: {}, {}, {}",
                min_x, max_x, min_z, max_z, pl.origin.x, pl.origin.y, pl.origin.z
            ),
        );
        lb.text(
            cx + 8.0,
            cy + 108.0,
            fit(&bounds, max_chars(cw - 16.0)),
            COL_DIM,
        );
    }
    let hint1 = pick(
        lang,
        "Range +/- edits the upper bound; from Single creates a 3-layer range.",
        "Диапазон +/-: верхняя граница; из Один создаёт диапазон в 3 слоя.",
    );
    lb.text(
        cx + 8.0,
        cy + 124.0,
        fit(hint1, max_chars(cw - 16.0)),
        COL_MUTED,
    );
    let hint2 = pick(
        lang,
        "Player mode shows the layer at your feet while walking.",
        "Режим Игрок показывает слой под ногами при ходьбе.",
    );
    lb.text(
        cx + 8.0,
        cy + 138.0,
        fit(hint2, max_chars(cw - 16.0)),
        COL_MUTED,
    );
}

fn build_verify_tab(lb: &mut LayoutBuilder, state: &ModState, cx: f32, cy: f32, cw: f32) {
    let lang = state.ui_language;
    lb.text(cx + 8.0, cy + 8.0, pick(lang, "Verify", "Проверка"), COL_TEXT);
    let Some(pl) = state.current_placement_clone() else {
        let hint = pick(
            lang,
            "No active placement. Select one on the Places tab.",
            "Нет активного размещения. Выберите его на вкладке Размещения.",
        );
        lb.text(
            cx + 8.0,
            cy + 30.0,
            fit(hint, max_chars(cw - 16.0)),
            COL_MUTED,
        );
        return;
    };
    let cmp_fill = if pl.comparison_mode == ComparisonMode::Off {
        COL_BTN
    } else {
        COL_BTN_ON
    };
    let run_label = pick(lang, "Run verify", "Проверить");
    let cmp_label = format!(
        "{}: {}",
        pick(lang, "Cmp", "Сравн."),
        compare_label(lang, &pl.comparison_mode)
    );
    lb.header_buttons_right(vec![
        (
            label_width(run_label, 76.0),
            run_label.into(),
            GuiAction::RunVerify,
            true,
            COL_BTN_GREEN,
        ),
        (
            label_width(&cmp_label, 82.0),
            cmp_label,
            GuiAction::CompareNext,
            true,
            cmp_fill,
        ),
    ]);
    let info = either(
        lang,
        format!(
            "Placement {} | Compare mode: {} | Dim: {}",
            short_uuid(&pl.id),
            compare_label(lang, &pl.comparison_mode),
            pl.dimension
        ),
        format!(
            "Размещение {} | Сравнение: {} | Изм.: {}",
            short_uuid(&pl.id),
            compare_label(lang, &pl.comparison_mode),
            pl.dimension
        ),
    );
    lb.text(
        cx + 8.0,
        cy + 30.0,
        fit(&info, max_chars(cw - 16.0)),
        COL_DIM,
    );

    if let Some(cache) = state.comparisons.get(&pl.id) {
        let r = &cache.report;
        let status = either(
            lang,
            format!(
                "Status: {} | {:.0}% | Checked: {} | Chunks: {}",
                status_label(lang, r.primary_status()),
                r.completion_percent(),
                r.total_checked,
                r.chunk_results.len()
            ),
            format!(
                "Статус: {} | {:.0}% | Проверено: {} | Чанков: {}",
                status_label(lang, r.primary_status()),
                r.completion_percent(),
                r.total_checked,
                r.chunk_results.len()
            ),
        );
        lb.text(
            cx + 8.0,
            cy + 46.0,
            fit(&status, max_chars(cw - 16.0)),
            COL_TEXT,
        );
        let lx = cx + 12.0;
        let rx = cx + cw * 0.5;
        let matches_label = pick(lang, "Matches", "Совпадает");
        let missing_label = pick(lang, "Missing", "Отсутствует");
        let wrong_block_label = pick(lang, "Wrong block", "Неверный блок");
        let wrong_state_label = pick(lang, "Wrong state", "Неверное сост.");
        let extra_label = pick(lang, "Extra", "Лишние");
        let dim_world = cache.dimension.strip_prefix("minecraft:").unwrap_or(&cache.dimension);
        let scanned = either(
            lang,
            format!("Scanned dim: {}", dim_world),
            format!("Изм. скана: {}", dim_world),
        );
        lb.text(lx, cy + 62.0, format!("{}: {}", matches_label, r.matches), COL_OK);
        lb.text(lx, cy + 76.0, format!("{}: {}", missing_label, r.missing), COL_BAD);
        lb.text(lx, cy + 90.0, format!("{}: {}", wrong_block_label, r.wrong_blocks), COL_WARN);
        lb.text(rx, cy + 62.0, format!("{}: {}", wrong_state_label, r.wrong_states), COL_STATE);
        lb.text(rx, cy + 76.0, format!("{}: {}", extra_label, r.extras), COL_EXTRA);
        lb.text(
            rx,
            cy + 90.0,
            fit(&scanned, max_chars(cx + cw - rx - 8.0)),
            COL_DIM,
        );
        let hint1 = pick(
            lang,
            "Ghosts use cached scan: red=missing, orange=wrong block, magenta=state.",
            "Цвета: красный=нет, оранж.=блок, пурпурный=состояние.",
        );
        let hint2 = pick(
            lang,
            "Gray = extra block. Auto refresh ~2s while Compare is On/Highlight.",
            "Серый = лишний блок. Автообновление ~2с при Сравнении Вкл/Подсв.",
        );
        let hint3 = pick(
            lang,
            "Hotkey C runs verify on the current placement.",
            "Клавиша C запускает проверку текущего размещения.",
        );
        lb.text(
            cx + 8.0,
            cy + 106.0,
            fit(hint1, max_chars(cw - 16.0)),
            COL_MUTED,
        );
        lb.text(
            cx + 8.0,
            cy + 120.0,
            fit(hint2, max_chars(cw - 16.0)),
            COL_MUTED,
        );
        lb.text(
            cx + 8.0,
            cy + 134.0,
            fit(hint3, max_chars(cw - 16.0)),
            COL_MUTED,
        );
    } else {
        let line1 = pick(
            lang,
            "No verification data yet. Press Run verify or hotkey C.",
            "Данных проверки пока нет. Нажмите Проверить или клавишу C.",
        );
        let line2 = pick(
            lang,
            "Compare: Off = normal ghosts, On = colors, Highlight = only missing/wrong.",
            "Сравнение: Выкл = обычные призраки, Вкл = цвета, Подсв. = только отсутствующие/неверные.",
        );
        lb.text(
            cx + 8.0,
            cy + 48.0,
            fit(line1, max_chars(cw - 16.0)),
            COL_DIM,
        );
        lb.text(
            cx + 8.0,
            cy + 64.0,
            fit(line2, max_chars(cw - 16.0)),
            COL_MUTED,
        );
    }
}

/// Group thousands in a material count (`,` in English, space in Russian).
pub fn format_material_count(total: usize, lang: Lang) -> String {
    let digits = total.to_string();
    let sep = match lang {
        Lang::En => ',',
        Lang::Ru => ' ',
    };
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(ch);
    }
    out
}

fn material_types_label(n: usize, lang: Lang) -> String {
    match lang {
        Lang::En => format!("{} {}", n, if n == 1 { "type" } else { "types" }),
        Lang::Ru => {
            let rem100 = n % 100;
            let rem10 = n % 10;
            let word = if (11..=14).contains(&rem100) {
                "типов"
            } else if rem10 == 1 {
                "тип"
            } else if (2..=4).contains(&rem10) {
                "типа"
            } else {
                "типов"
            };
            format!("{} {}", n, word)
        }
    }
}

fn build_materials_tab(
    lb: &mut LayoutBuilder,
    state: &ModState,
    cx: f32,
    cy: f32,
    cw: f32,
    ch: f32,
) {
    let lang = state.ui_language;
    lb.text(cx + 8.0, cy + 8.0, pick(lang, "Materials", "Материалы"), COL_TEXT);
    let cache = state.materials_cache.as_ref();
    let n = cache.map(|c| c.list.unique_count()).unwrap_or(0);
    let list_y = cy + MATERIALS_TOP;
    let footer_y = cy + ch - MATERIALS_FOOTER;
    let visible = materials_visible_rows(ch);
    let max_scroll = n.saturating_sub(visible);
    let scroll = state.ui_scroll[4].min(max_scroll);

    let down_label = pick(lang, "Down", "Вниз");
    let up_label = pick(lang, "Up", "Вверх");
    lb.header_buttons_right(vec![
        (
            label_width(down_label, 38.0),
            down_label.into(),
            GuiAction::ScrollDown,
            n > visible,
            COL_BTN,
        ),
        (
            label_width(up_label, 26.0),
            up_label.into(),
            GuiAction::ScrollUp,
            n > visible,
            COL_BTN,
        ),
    ]);

    let Some(c) = cache else {
        let hint = pick(
            lang,
            "Select a placement or schema to see the material list.",
            "Выберите размещение или схему, чтобы увидеть список материалов.",
        );
        lb.text(
            cx + 8.0,
            cy + 38.0,
            fit(hint, max_chars(cw - 16.0)),
            COL_MUTED,
        );
        return;
    };

    let info = format!(
        "{} · {}",
        c.source_label,
        material_types_label(n, lang)
    );
    lb.text(cx + 8.0, cy + 21.0, fit(&info, max_chars(cw - 16.0)), COL_DIM);

    if n == 0 {
        lb.text(
            cx + 8.0,
            list_y + 4.0,
            pick(lang, "No materials (empty schematic).", "Нет материалов (пустая схема)."),
            COL_MUTED,
        );
    } else {
        let row_x = cx + 6.0;
        let row_w = cw - 12.0;
        for (di, entry) in c.list.iter().enumerate().skip(scroll).take(visible) {
            let ry = list_y + (di - scroll) as f32 * MATERIALS_ROW_H;
            let pres = c.presentation.get(&entry.block_id);
            let name = pres
                .map(|p| p.name.clone())
                .unwrap_or_else(|| humanize_block_id(&entry.block_id));
            let count = format!("×{}", format_material_count(entry.total, lang));
            let count_w = count.chars().count() as f32 * CHAR_W;
            let name_w = (row_w - 24.0 - count_w - 8.0).max(20.0);
            let label = fit(&name, max_chars(name_w));
            lb.elements.push(GuiElement {
                rect: [row_x, ry, row_w, MATERIALS_ROW_H],
                label,
                action: None,
                kind: ElementKind::MaterialRow {
                    count,
                    icon: pres.and_then(|p| p.item),
                    fallback_color: pres.map(|p| p.fallback_color).unwrap_or(0xFF8A_8FA8),
                    striped: di % 2 == 1,
                },
            });
        }
    }

    let foot = if n == 0 {
        pick(lang, "No entries", "Нет записей").to_string()
    } else {
        format!("{}-{} / {}", scroll + 1, (scroll + visible).min(n), n)
    };
    lb.text(
        cx + 8.0,
        footer_y + 2.0,
        fit(&foot, max_chars(cw - 16.0)),
        COL_MUTED,
    );
}

fn build_settings_tab(lb: &mut LayoutBuilder, state: &ModState, cx: f32, cy: f32, cw: f32) {
    let lang = state.ui_language;
    lb.text(cx + 8.0, cy + 4.0, pick(lang, "Settings", "Настройки"), COL_TEXT);
    let c = state.config.get();
    let ep = on_off(lang, state.easy_place.active);
    let summary = either(
        lang,
        format!(
            "Ghost opacity: {} | Easy Place throttle: {} ticks | Easy Place: {}",
            c.ghost_opacity, c.easy_place_throttle, ep
        ),
        format!(
            "Прозрачность: {} | Задержка Easy Place: {} тиков | Easy Place: {}",
            c.ghost_opacity, c.easy_place_throttle, ep
        ),
    );
    lb.text(cx + 8.0, cy + 15.0, fit(&summary, max_chars(cw - 16.0)), COL_DIM);
    lb.button_row(
        cy + 27.0,
        BTN_H,
        vec![
            (pick(lang, "Opacity -", "Прозр. -").into(), GuiAction::ConfigOpacityDown, true, COL_BTN),
            (pick(lang, "Opacity +", "Прозр. +").into(), GuiAction::ConfigOpacityUp, true, COL_BTN),
            (
                pick(lang, "Throttle -", "Задерж. -").into(),
                GuiAction::ThrottleDown,
                c.easy_place_throttle > 1,
                if c.easy_place_throttle > 1 { COL_BTN } else { COL_BTN_DISABLED },
            ),
            (
                pick(lang, "Throttle +", "Задерж. +").into(),
                GuiAction::ThrottleUp,
                c.easy_place_throttle < 40,
                if c.easy_place_throttle < 40 { COL_BTN } else { COL_BTN_DISABLED },
            ),
            (
                "Easy Place".into(),
                GuiAction::ToggleEasyPlace,
                true,
                if state.easy_place.active { COL_BTN_ON } else { COL_BTN },
            ),
        ],
    );
    lb.button_row(
        cy + 48.0,
        BTN_H,
        vec![
            (
                format!(
                    "{}: {}",
                    pick(lang, "Region outline", "Контур региона"),
                    on_off(lang, c.show_region_outline)
                ),
                GuiAction::ToggleOutline,
                true,
                if c.show_region_outline { COL_BTN_ON } else { COL_BTN },
            ),
            (
                format!(
                    "{}: {}",
                    pick(lang, "Block outline", "Контур блоков"),
                    on_off(lang, c.show_block_outline)
                ),
                GuiAction::ToggleBlockOutline,
                true,
                if c.show_block_outline { COL_BTN_ON } else { COL_BTN },
            ),
            (
                format!(
                    "{}: {}",
                    pick(lang, "Origin", "Метка начала"),
                    on_off(lang, c.show_origin_marker)
                ),
                GuiAction::ToggleOrigin,
                true,
                if c.show_origin_marker { COL_BTN_ON } else { COL_BTN },
            ),
        ],
    );
    let save_label = pick(lang, "Save state", "Сохранить");
    let reload_label = pick(lang, "Reload schemas", "Обновить схемы");
    let lang_label = match lang {
        Lang::En => "Language: RU",
        Lang::Ru => "Язык: EN",
    };
    lb.button_row(
        cy + 69.0,
        BTN_H,
        vec![
            (save_label.into(), GuiAction::SaveState, true, COL_BTN_GREEN),
            (reload_label.into(), GuiAction::ReloadSchemas, true, COL_BTN),
            (lang_label.into(), GuiAction::ToggleLanguage, true, COL_BTN),
        ],
    );
}

/// Long-hover description for an actionable GUI element.
pub fn tooltip_text(lang: Lang, action: &GuiAction) -> String {
    match action {
        GuiAction::SwitchTab(0) => pick(
            lang,
            "Schemas: browse loaded .litematic/.schem files, see the preview and material list, import files and add a placement of the selected schema.",
            "Схемы: список загруженных .litematic/.schem, превью и материалы, импорт файлов и добавление размещения выбранной схемы.",
        ).into(),
        GuiAction::SwitchTab(1) => pick(
            lang,
            "Places: placements saved in this world. Select the current placement and control rotation, mirror, layer, opacity, style, comparison and origin shifts.",
            "Размещения: размещения, сохранённые в этом мире. Выберите текущее и управляйте поворотом, отражением, слоем, прозрачностью, стилем, сравнением и сдвигом начала.",
        ).into(),
        GuiAction::SwitchTab(2) => pick(
            lang,
            "Layers: which schematic layers are shown (all, one layer, a range, above, below or the layer at the player's feet).",
            "Слои: какие слои схемы показывать (все, один слой, диапазон, выше, ниже или слой под ногами игрока).",
        ).into(),
        GuiAction::SwitchTab(3) => pick(
            lang,
            "Verify: compare the world with the current placement, see match/missing/wrong/extra statistics and color ghost blocks by status.",
            "Проверка: сравнить мир с текущим размещением, увидеть статистику совпадений/отсутствующих/неверных/лишних блоков и раскрасить призраков по статусу.",
        ).into(),
        GuiAction::SwitchTab(4) => pick(
            lang,
            "Materials: block icons, names and total counts for the current placement (or selected schema). Scroll with the wheel or Up/Down.",
            "Материалы: иконки блоков, названия и общее количество для текущего размещения (или выбранной схемы). Прокрутка колесом или кнопками Вверх/Вниз.",
        ).into(),
        GuiAction::SwitchTab(_) => pick(
            lang,
            "Settings: ghost opacity, Easy Place throttle, region/block outline, origin marker, language, saving state and reloading schemas.",
            "Настройки: прозрачность призраков, задержка Easy Place, контур региона/блоков, метка начала, язык, сохранение состояния и перезагрузка схем.",
        ).into(),
        GuiAction::ScrollUp => pick(
            lang,
            "Scroll the current list up. The mouse wheel works too; one click moves 3 rows.",
            "Прокрутить текущий список вверх. Колесо мыши тоже работает; один клик сдвигает 3 строки.",
        ).into(),
        GuiAction::ScrollDown => pick(
            lang,
            "Scroll the current list down. The mouse wheel works too; one click moves 3 rows.",
            "Прокрутить текущий список вниз. Колесо мыши тоже работает; один клик сдвигает 3 строки.",
        ).into(),
        GuiAction::SelectSchema(key) => either(
            lang,
            format!("Select schema '{key}': it becomes the source for the preview, material list and the next Add placement."),
            format!("Выбрать схему «{key}»: она станет источником для превью, списка материалов и следующего добавления размещения."),
        ),
        GuiAction::AddPlacement => pick(
            lang,
            "Add a new placement of the selected schema at the player's position. Select a schema first (the button is green when ready).",
            "Добавить новое размещение выбранной схемы в позиции игрока. Сначала выберите схему (кнопка зелёная, когда можно нажимать).",
        ).into(),
        GuiAction::ReloadSchemas => pick(
            lang,
            "Rescan the schemas folder now: load new or changed .litematic/.schem files and drop deleted ones. Auto-refresh also runs about every 2 seconds.",
            "Перечитать папку схем сейчас: загрузить новые или изменённые .litematic/.schem и убрать удалённые. Автообновление также идёт примерно раз в 2 секунды.",
        ).into(),
        GuiAction::ImportSchema => pick(
            lang,
            "Import a .litematic or .schem file through the file dialog: it is copied into the schemas folder, loaded and selected for placement.",
            "Импортировать файл .litematic или .schem через диалог: он копируется в папку схем, загружается и выбирается для размещения.",
        ).into(),
        GuiAction::OpenSchemasFolder => pick(
            lang,
            "Open the schemas folder in the system file manager to add or remove schematic files.",
            "Открыть папку схем в системном проводнике, чтобы добавить или удалить файлы схем.",
        ).into(),
        GuiAction::SelectPlacement(id) => either(
            lang,
            format!("Select placement {} as current: all placement details and controls below apply to it.", short_uuid(id)),
            format!("Сделать размещение {} текущим: к нему относятся все детали и кнопки управления ниже.", short_uuid(id)),
        ),
        GuiAction::DeletePlacement => pick(
            lang,
            "Delete the current placement from this world. The schematic file itself stays in the schemas folder.",
            "Удалить текущее размещение из этого мира. Сам файл схемы остаётся в папке схем.",
        ).into(),
        GuiAction::RotateCcw => pick(
            lang,
            "Rotate the current placement 90 degrees counter-clockwise around its origin.",
            "Повернуть текущее размещение на 90 градусов против часовой стрелки вокруг начала координат.",
        ).into(),
        GuiAction::RotateCw => pick(
            lang,
            "Rotate the current placement 90 degrees clockwise around its origin.",
            "Повернуть текущее размещение на 90 градусов по часовой стрелке вокруг начала координат.",
        ).into(),
        GuiAction::Mirror => pick(
            lang,
            "Cycle the current placement mirror: none -> X -> Z -> XZ.",
            "Переключить отражение текущего размещения: нет -> X -> Z -> XZ.",
        ).into(),
        GuiAction::MoveToPlayer => pick(
            lang,
            "Move the current placement to the player's position; its origin snaps to the player.",
            "Перенести текущее размещение к игроку: начало выравнивается по позиции игрока.",
        ).into(),
        GuiAction::ToggleVisible => pick(
            lang,
            "Show or hide the current placement's ghost blocks in the world.",
            "Показать или скрыть призрачные блоки текущего размещения в мире.",
        ).into(),
        GuiAction::StyleNext => pick(
            lang,
            "Cycle the render style: all blocks, only missing, only wrong blocks, region outline, origin marker.",
            "Переключить стиль отображения: все блоки, только отсутствующие, только неверные, контур региона, метка начала.",
        ).into(),
        GuiAction::CompareNext => pick(
            lang,
            "Cycle comparison mode: Off = normal ghosts, On = color every block by status, Highlight = show only missing or wrong blocks.",
            "Переключить режим сравнения: Выкл = обычные призраки, Вкл = раскраска по статусу, Подсв. = только отсутствующие или неверные блоки.",
        ).into(),
        GuiAction::RunVerify => pick(
            lang,
            "Scan the world now and compare it with the current placement. Turns comparison colors on if they were off.",
            "Проверить мир сейчас и сравнить с текущим размещением. Включает цвета сравнения, если они были выключены.",
        ).into(),
        GuiAction::OpacityDown => pick(
            lang,
            "Decrease outline/marker opacity by 15. Block faces stay opaque; zero hides the placement.",
            "Уменьшить непрозрачность контуров и меток на 15. Грани блоков непрозрачны; ноль скрывает размещение.",
        ).into(),
        GuiAction::OpacityUp => pick(
            lang,
            "Increase outline/marker opacity by 15. Block faces stay opaque; zero hides the placement.",
            "Увеличить непрозрачность контуров и меток на 15. Грани блоков непрозрачны; ноль скрывает размещение.",
        ).into(),
        GuiAction::SetLayerMode(mode) => match (lang, mode) {
            (Lang::En, LayerMode::All) => "Show all layers of the current placement.".into(),
            (Lang::Ru, LayerMode::All) => "Показывать все слои текущего размещения.".into(),
            (Lang::En, LayerMode::Single { layer }) => format!(
                "Show only layer #{layer} (local layer 0 is the schematic's bottom layer)."
            ),
            (Lang::Ru, LayerMode::Single { layer }) => format!(
                "Показывать только слой #{layer} (локальный слой 0 — нижний слой схемы)."
            ),
            (Lang::En, LayerMode::Range { min_layer, max_layer }) => {
                let (lo, hi) = ((*min_layer).min(*max_layer), (*min_layer).max(*max_layer));
                format!("Show layers #{lo}..#{hi} inclusive.")
            }
            (Lang::Ru, LayerMode::Range { min_layer, max_layer }) => {
                let (lo, hi) = ((*min_layer).min(*max_layer), (*min_layer).max(*max_layer));
                format!("Показывать слои #{lo}..#{hi} включительно.")
            }
            (Lang::En, LayerMode::AllAbove { min_layer }) => {
                format!("Show layer #{min_layer} and everything above it.")
            }
            (Lang::Ru, LayerMode::AllAbove { min_layer }) => {
                format!("Показывать слой #{min_layer} и всё выше него.")
            }
            (Lang::En, LayerMode::AllBelow { max_layer }) => {
                format!("Show layer #{max_layer} and everything below it.")
            }
            (Lang::Ru, LayerMode::AllBelow { max_layer }) => {
                format!("Показывать слой #{max_layer} и всё ниже него.")
            }
            (Lang::En, LayerMode::PlayerLayer) => {
                "Show the layer at the player's feet and follow it while walking.".into()
            }
            (Lang::Ru, LayerMode::PlayerLayer) => {
                "Показывать слой под ногами игрока и следовать за ним при ходьбе.".into()
            }
        },
        GuiAction::LayerDown => pick(
            lang,
            "Step the active layer one down; switches to single-layer mode if needed.",
            "Сдвинуть активный слой на один вниз; при необходимости включает режим одного слоя.",
        ).into(),
        GuiAction::LayerUp => pick(
            lang,
            "Step the active layer one up; switches to single-layer mode if needed.",
            "Сдвинуть активный слой на один вверх; при необходимости включает режим одного слоя.",
        ).into(),
        GuiAction::LayerToPlayer => pick(
            lang,
            "Set a single layer at the player's current feet Y position.",
            "Включить один слой на текущей высоте ног игрока.",
        ).into(),
        GuiAction::RangeShrink => pick(
            lang,
            "Shrink the upper bound of the layer range by one layer.",
            "Уменьшить верхнюю границу диапазона слоёв на один слой.",
        ).into(),
        GuiAction::RangeExpand => pick(
            lang,
            "Expand the upper bound of the layer range by one layer.",
            "Увеличить верхнюю границу диапазона слоёв на один слой.",
        ).into(),
        GuiAction::ConfigOpacityDown => pick(
            lang,
            "Decrease default outline/marker opacity by 15 and apply it to the placement. Block faces stay opaque.",
            "Уменьшить общую непрозрачность контуров и меток на 15. Грани блоков остаются непрозрачными.",
        ).into(),
        GuiAction::ConfigOpacityUp => pick(
            lang,
            "Increase default outline/marker opacity by 15 and apply it to the placement. Block faces stay opaque.",
            "Увеличить общую непрозрачность контуров и меток на 15. Грани блоков остаются непрозрачными.",
        ).into(),
        GuiAction::ThrottleDown => pick(
            lang,
            "Decrease the Easy Place throttle by one tick (1..40).",
            "Уменьшить задержку Easy Place на один тик (1..40).",
        ).into(),
        GuiAction::ThrottleUp => pick(
            lang,
            "Increase the Easy Place throttle by one tick (1..40). Larger values act more slowly and safely.",
            "Увеличить задержку Easy Place на один тик (1..40). Большие значения действуют медленнее и безопаснее.",
        ).into(),
        GuiAction::ToggleOutline => pick(
            lang,
            "Show or hide the region outline around the current placement's bounds.",
            "Показать или скрыть контур региона вокруг границ текущего размещения.",
        ).into(),
        GuiAction::ToggleBlockOutline => pick(
            lang,
            "Show or hide a thin outline around the faces of unplaced (missing) schematic blocks.",
            "Показать или скрыть тонкую окантовку граней неустановленных (отсутствующих) блоков схемы.",
        ).into(),
        GuiAction::ToggleOrigin => pick(
            lang,
            "Show or hide the origin marker at the current placement's anchor point.",
            "Показать или скрыть маркер начала координат в точке привязки текущего размещения.",
        ).into(),
        GuiAction::ToggleEasyPlace => pick(
            lang,
            "Enable or disable Easy Place: right-click a missing schematic block and the mod picks the matching item from the hotbar or inventory.",
            "Включить или выключить Easy Place: ПКМ по отсутствующему блоку схемы — мод выбирает подходящий предмет из хотбара или инвентаря.",
        ).into(),
        GuiAction::ToggleMoveMode => pick(
            lang,
            "Switch movement mode: Free = origin follows the player position and X/Y/Z shifts; Crosshair = the placement edge snaps to the block you look at.",
            "Переключить режим перемещения: Свобода = начало у позиции игрока и сдвиг по X/Y/Z; Цель = край схемы привязывается к блоку, на который вы смотрите.",
        ).into(),
        GuiAction::ToggleMoving => pick(
            lang,
            "Start or stop moving the current placement (same as hotkey V). In Crosshair mode it follows your aim; in Free mode use shift buttons or Alt+arrows.",
            "Начать или завершить перемещение текущего размещения (клавиша V). В режиме Цель схема следует за прицелом; в Свободе используйте кнопки сдвига или Alt+стрелки.",
        ).into(),
        GuiAction::ShiftOrigin(dx, dy, dz) => either(
            lang,
            format!("Shift the current placement origin by X{dx:+}, Y{dy:+}, Z{dz:+} blocks."),
            format!("Сдвинуть начало текущего размещения на X{dx:+}, Y{dy:+}, Z{dz:+} блоков."),
        ),
        GuiAction::SaveState => pick(
            lang,
            "Save current world placements and global config.json to disk right now.",
            "Сохранить размещения текущего мира и общий config.json на диск прямо сейчас.",
        ).into(),
        GuiAction::ToggleLanguage => pick(
            lang,
            "Switch the interface language between English and Russian. The choice is saved to config.json and overrides the game language.",
            "Переключить язык интерфейса между русским и английским. Выбор сохраняется в config.json и заменяет язык игры.",
        ).into(),
        GuiAction::CloseScreen => pick(
            lang,
            "Close the Rustematica window (same as Esc or hotkey O).",
            "Закрыть окно Rustematica (как Esc или клавиша O).",
        ).into(),
    }
}

/// Wrap a tooltip into lines of at most `max_chars` characters.
pub fn wrap_tooltip(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(8);
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.lines() {
        let mut current = String::new();
        let mut len = 0usize;
        for word in paragraph.split_whitespace() {
            let wlen = word.chars().count();
            if len == 0 {
                if wlen <= limit {
                    current.push_str(word);
                    len = wlen;
                } else {
                    // Long unbroken tokens are split at the line limit.
                    let mut rest: Vec<char> = word.chars().collect();
                    while rest.len() > limit {
                        let tail = rest.split_off(limit);
                        let head: String = rest.iter().collect();
                        lines.push(head);
                        rest = tail;
                    }
                    current = rest.into_iter().collect();
                    len = current.chars().count();
                }
            } else if len + 1 + wlen <= limit {
                current.push(' ');
                current.push_str(word);
                len += 1 + wlen;
            } else {
                lines.push(std::mem::take(&mut current));
                if wlen <= limit {
                    current.push_str(word);
                    len = wlen;
                } else {
                    let mut rest: Vec<char> = word.chars().collect();
                    while rest.len() > limit {
                        let tail = rest.split_off(limit);
                        let head: String = rest.iter().collect();
                        lines.push(head);
                        rest = tail;
                    }
                    current = rest.into_iter().collect();
                    len = current.chars().count();
                }
            }
        }
        if len > 0 {
            lines.push(current);
        } else if paragraph.trim().is_empty() {
            lines.push(String::new());
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Tooltip rectangle `[x, y, w, h]` clamped inside the screen.
pub fn tooltip_rect(lines: &[String], mouse: [f32; 2], w: f32, h: f32) -> [f32; 4] {
    let max_line = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    let bw = (max_line as f32 * CHAR_W + TOOLTIP_PAD_X * 2.0 + 4.0).max(40.0);
    let bh = (lines.len().max(1) as f32 * TOOLTIP_LINE_H + TOOLTIP_PAD_Y * 2.0).max(20.0);
    let pref_x = mouse[0] + 10.0;
    let pref_y = mouse[1] + 12.0;
    let x = if pref_x + bw <= w - 4.0 {
        pref_x
    } else {
        mouse[0] - bw - 6.0
    };
    let y = if pref_y + bh <= h - 4.0 {
        pref_y
    } else {
        mouse[1] - bh - 8.0
    };
    let x = x.clamp(4.0, (w - bw - 4.0).max(4.0));
    let y = y.clamp(4.0, (h - bh - 4.0).max(4.0));
    [x, y, bw, bh]
}

fn draw_tooltip(
    draw: &mut dyn mod_api::DrawContext,
    text: &str,
    mouse: [f32; 2],
    w: f32,
    h: f32,
) {
    let max_chars = (((w - 24.0) / CHAR_W).floor() as usize).clamp(16, TOOLTIP_MAX_CHARS);
    let lines = wrap_tooltip(text, max_chars);
    let rect = tooltip_rect(&lines, mouse, w, h);
    let [x, y, bw, bh] = rect;
    draw.fill([x + 2.0, y + 2.0, bw, bh], 0x60000000);
    draw.fill(rect, 0xF0101220);
    let border = 0xFF555A78u32;
    draw.fill([x, y, bw, 1.0], border);
    draw.fill([x, y + bh - 1.0, bw, 1.0], border);
    draw.fill([x, y, 1.0, bh], border);
    draw.fill([x + bw - 1.0, y, 1.0, bh], border);
    for (i, line) in lines.iter().enumerate() {
        draw.text(
            line,
            [x + TOOLTIP_PAD_X, y + TOOLTIP_PAD_Y + i as f32 * TOOLTIP_LINE_H],
            0xFFF0F0F8,
            false,
        );
    }
}

/// Action under `mouse` for tooltips, including disabled buttons.
pub fn hover_action_at(state: &ModState, mouse: [f32; 2], w: f32, h: f32) -> Option<GuiAction> {
    build_layout(state, w, h).into_iter().find_map(|element| {
        let action = element.action?;
        if point_in_rect(mouse[0], mouse[1], &element.rect) {
            Some(action)
        } else {
            None
        }
    })
}

/// Update long-hover tracking. Returns true when the tooltip delay has elapsed.
pub fn update_gui_hover(
    state: &mut ModState,
    mouse: [f32; 2],
    w: f32,
    h: f32,
    now: std::time::Instant,
) -> bool {
    let hovered = hover_action_at(state, mouse, w, h);
    if hovered != state.ui_hover_action {
        state.ui_hover_action = hovered;
        state.ui_hover_since = if state.ui_hover_action.is_some() {
            Some(now)
        } else {
            None
        };
    }
    tooltip_visible_at(state, now)
}

/// Whether the long-hover tooltip should be drawn at `now`.
pub fn tooltip_visible_at(state: &ModState, now: std::time::Instant) -> bool {
    state.ui_hover_action.is_some()
        && state.ui_hover_since.is_some_and(|since| {
            now.saturating_duration_since(since).as_millis() >= TOOLTIP_DELAY_MS as u128
        })
}

fn build_layout(state: &ModState, w: f32, h: f32) -> Vec<GuiElement> {
    let mut elements = Vec::new();
    let win = window_rect(w, h, state.gui_window_offset);
    let [wx, wy, ww, wh] = win;
    if ww < 120.0 || wh < 80.0 {
        return elements;
    }
    let active_tab = state.current_tab.min(TAB_COUNT - 1);
    let gap = 2.0;
    let tab_w = ((ww - 2.0 * MARGIN - gap * (TAB_COUNT as f32 - 1.0)) / TAB_COUNT as f32).max(16.0);
    for i in 0..TAB_COUNT {
        let x = wx + MARGIN + i as f32 * (tab_w + gap);
        elements.push(GuiElement {
            rect: [x, wy + TAB_Y, tab_w, TAB_H],
            label: tab_label(state.ui_language, i).to_string(),
            action: Some(GuiAction::SwitchTab(i)),
            kind: ElementKind::Tab { active: i == active_tab },
        });
    }
    if let Some(mut lb) = LayoutBuilder::new(win) {
        build_tab(&mut lb, state, active_tab);
        lb.button(
            wx + ww - 22.0,
            wy + 3.0,
            16.0,
            14.0,
            "X",
            GuiAction::CloseScreen,
            true,
            COL_BTN_RED,
        );
        elements.extend(lb.elements);
    }
    elements
}

/// Определить, на какой элемент GUI нажат клик в точке `mouse` для экрана `w`×`h`.
pub fn hit_test_gui(state: &ModState, mouse: [f32; 2], w: f32, h: f32) -> Option<GuiAction> {
    for element in build_layout(state, w, h) {
        let Some(action) = element.action else {
            continue;
        };
        let enabled = match element.kind {
            ElementKind::Button { enabled, .. } => enabled,
            _ => true,
        };
        if !enabled {
            continue;
        }
        if point_in_rect(mouse[0], mouse[1], &element.rect) {
            return Some(action);
        }
    }
    None
}

fn draw_schemas_preview(draw: &mut dyn mod_api::DrawContext, state: &ModState, rect: [f32; 4]) {
    draw.fill(rect, 0xFF15172A);
    let pad = 3.0;
    let inner = [
        rect[0] + pad,
        rect[1] + pad,
        (rect[2] - 2.0 * pad).max(0.0),
        (rect[3] - 2.0 * pad).max(0.0),
    ];
    let lang = state.ui_language;
    draw.fill(inner, COL_PANEL);
    let Some(schema_key) = state.selected_schema.as_deref() else {
        let msg = pick(lang, "Select a schema", "Выберите схему");
        let tw = msg.chars().count() as f32 * CHAR_W;
        draw.text(
            msg,
            [
                rect[0] + ((rect[2] - tw) * 0.5).max(2.0),
                rect[1] + rect[3] * 0.5 - 4.0,
            ],
            COL_MUTED,
            false,
        );
        return;
    };
    let schema = state.schemas.get(schema_key);
    let cache = state.preview_cache.as_ref().filter(|cache| {
        cache.uploaded
            && !cache.rgba.is_empty()
            && cache.schema_key == schema_key
    });
    let Some(cache) = cache else {
        let msg = if schema.is_some() {
            pick(lang, "Rendering preview...", "Рендер превью...")
        } else {
            pick(lang, "No preview", "Нет превью")
        };
        let tw = msg.chars().count() as f32 * CHAR_W;
        draw.text(
            msg,
            [
                rect[0] + ((rect[2] - tw) * 0.5).max(2.0),
                rect[1] + rect[3] * 0.5 - 4.0,
            ],
            COL_MUTED,
            false,
        );
        return;
    };
    let side = inner[2].min(inner[3]);
    if side <= 0.0 {
        return;
    }
    let dst = [
        inner[0] + (inner[2] - side) * 0.5,
        inner[1] + (inner[3] - side) * 0.5,
        side,
        side,
    ];
    let src = [0.0, 0.0, cache.width as f32, cache.height as f32];
    let _ = draw.sprite("horizon/modimage", src, dst, None);
}

/// Отрисовать GUI мода в логических координатах `w`×`h`.
pub fn render_gui(
    draw: &mut dyn mod_api::DrawContext,
    state: &ModState,
    w: f32,
    h: f32,
    mouse: [f32; 2],
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let win = window_rect(w, h, state.gui_window_offset);
    let [wx, wy, ww, wh] = win;
    // Dim the world behind the floating mod window.
    draw.fill([0.0, 0.0, w, h], 0xA0000000);
    // Soft drop shadow and window body.
    draw.fill([wx + 4.0, wy + 4.0, ww, wh], 0x50000000);
    draw.fill([wx + 2.0, wy + 2.0, ww, wh], 0x70000000);
    draw.fill([wx, wy, ww, wh], COL_TOP);
    // Title bar (draggable) and tab separator.
    draw.fill([wx, wy, ww, 20.0], COL_PANEL);
    draw.fill([wx, wy + 20.0, ww, 1.0], COL_SEP);
    draw.text("Rustematica", [wx + MARGIN, wy + 6.0], COL_TEXT, false);
    draw.fill([wx, wy + 44.0, ww, 1.0], COL_SEP);

    let elements = build_layout(state, w, h);
    let panel_h = (wh - CONTENT_TOP - STATUS_H).max(0.0);
    if panel_h > 0.0 {
        draw.fill(
            [wx + MARGIN, wy + CONTENT_TOP, ww - 2.0 * MARGIN, panel_h],
            COL_PANEL,
        );
    }

    for el in &elements {
        let hovered = el.action.is_some() && point_in_rect(mouse[0], mouse[1], &el.rect);
        match &el.kind {
            ElementKind::Tab { active } => {
                let base = if *active { COL_TAB_ACTIVE } else { COL_TAB };
                let fill = if hovered && !*active { brighten(base, 18) } else { base };
                draw.fill(el.rect, fill);
                let text = fit(&el.label, max_chars(el.rect[2] - 6.0));
                let text_w = text.chars().count() as f32 * 5.5;
                let tx = el.rect[0] + ((el.rect[2] - text_w).max(0.0)) * 0.5;
                draw.text(
                    &text,
                    [tx, el.rect[1] + 6.0],
                    if *active { COL_TEXT } else { COL_DIM },
                    false,
                );
            }
            ElementKind::Button { enabled, fill } => {
                let base = if *enabled { *fill } else { COL_BTN_DISABLED };
                let color = if hovered && *enabled { brighten(base, 22) } else { base };
                draw.fill(el.rect, color);
                let text = fit(&el.label, max_chars(el.rect[2] - 8.0));
                let text_color = if *enabled { COL_TEXT } else { COL_DISABLED_TEXT };
                let ty = el.rect[1] + ((el.rect[3] - 8.0) * 0.5).max(1.0);
                draw.text(&text, [el.rect[0] + 4.0, ty], text_color, false);
            }
            ElementKind::Row { selected } => {
                if *selected {
                    draw.fill(el.rect, COL_SELECTED_ROW);
                } else if hovered {
                    draw.fill(el.rect, COL_HOVER_ROW);
                }
                let text = fit(&el.label, max_chars(el.rect[2] - 8.0));
                draw.text(
                    &text,
                    [el.rect[0] + 4.0, el.rect[1] + 4.0],
                    if *selected { COL_TEXT } else { COL_DIM },
                    false,
                );
            }
            ElementKind::Text { color } => {
                draw.text(&el.label, [el.rect[0], el.rect[1]], *color, false);
            }
            ElementKind::MaterialRow {
                count,
                icon,
                fallback_color,
                striped,
            } => {
                let [x, y, rw, _rh] = el.rect;
                if *striped {
                    draw.fill(el.rect, 0xFF12_1426);
                }
                // Fixed-size slot behind the block icon keeps all rows aligned.
                let slot = [x, y, MATERIALS_ICON, MATERIALS_ICON];
                draw.fill(slot, 0xFF1B_1E31);
                draw.fill([x, y, MATERIALS_ICON, 1.0], 0xFF25_2A44);
                if let Some(item) = icon {
                    let _ = draw.item(*item, [x + 1.0, y + 1.0], MATERIALS_ICON - 2.0);
                } else {
                    let c = *fallback_color;
                    draw.fill([x + 4.0, y + 4.0, 10.0, 10.0], c);
                    draw.fill([x + 4.0, y + 4.0, 10.0, 2.0], brighten(c, 28));
                    draw.fill([x + 4.0, y + 10.0, 10.0, 4.0], 0x40000000);
                }
                draw.text(&el.label, [x + 24.0, y + 5.0], COL_TEXT, false);
                let count_w = count.chars().count() as f32 * CHAR_W;
                draw.text(count, [x + rw - count_w - 2.0, y + 5.0], COL_DIM, false);
            }
        }
    }

    if state.current_tab.min(TAB_COUNT - 1) == 0 {
        let ch = wh - CONTENT_TOP - STATUS_H;
        if let Some(rect) = schemas_preview_rect(
            wx + MARGIN,
            wy + CONTENT_TOP,
            ww - 2.0 * MARGIN,
            ch,
        ) {
            draw_schemas_preview(draw, state, rect);
        }
    }

    let lang = state.ui_language;
    let status_y = wy + wh - STATUS_H;
    draw.fill([wx, status_y, ww, STATUS_H], COL_TOP);
    draw.fill([wx, status_y, ww, 1.0], COL_SEP);
    let default_msg = either(
        lang,
        format!(
            "P: {} | Curr: {} | World: {} | drag title bar, wheel scrolls",
            state.placements.len(),
            state
                .current_placement
                .map(|id| short_uuid(&id))
                .unwrap_or_else(|| "none".into()),
            yes_no(lang, state.in_world)
        ),
        format!(
            "Разм.: {} | Тек.: {} | Мир: {} | тяните заголовок, колесо — прокрутка",
            state.placements.len(),
            state
                .current_placement
                .map(|id| short_uuid(&id))
                .unwrap_or_else(|| "нет".into()),
            yes_no(lang, state.in_world)
        ),
    );
    let (msg, color) = match &state.status_message {
        Some(m) => (m.clone(), 0xFFE8E8F0),
        None => (default_msg, COL_MUTED),
    };
    let text = fit(&msg, max_chars(ww - 2.0 * MARGIN));
    draw.text(&text, [wx + MARGIN, status_y + 6.0], color, false);
    // Window border on top.
    let border = 0xFF555A78u32;
    draw.fill([wx - 1.0, wy - 1.0, ww + 2.0, 1.0], border);
    draw.fill([wx - 1.0, wy + wh, ww + 2.0, 1.0], border);
    draw.fill([wx - 1.0, wy, 1.0, wh], border);
    draw.fill([wx + ww, wy, 1.0, wh], border);
    if tooltip_visible_at(state, std::time::Instant::now()) {
        if let Some(action) = &state.ui_hover_action {
            let tip = tooltip_text(state.ui_language, action);
            draw_tooltip(draw, &tip, mouse, w, h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::litematic::Schematic;
    use crate::schematic::palette::{Palette, PaletteEntry};
    use crate::schematic::region::RegionInfo;
    use crate::schematic::transform::LocalBlockPos;
    use std::path::PathBuf;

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

    fn state_with_two_schemas() -> (ModState, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "rustematica_gui_{}_{}",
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
        state.load_schematic(&bytes, "alpha.litematic").unwrap();
        state.load_schematic(&bytes, "beta.litematic").unwrap();
        let _id = state
            .add_placement("alpha", LocalBlockPos::new(1, 64, 2))
            .unwrap();
        state.in_world = true;
        (state, dir)
    }

    fn element_enabled(el: &GuiElement) -> bool {
        match el.kind {
            ElementKind::Button { enabled, .. } => enabled,
            _ => true,
        }
    }

    fn center_of_layout(state: &ModState, action: &GuiAction, w: f32, h: f32) -> [f32; 2] {
        let el = build_layout(state, w, h)
            .into_iter()
            .find(|el| el.action.as_ref() == Some(action) && element_enabled(el))
            .expect("layout element for action");
        [
            el.rect[0] + el.rect[2] * 0.5,
            el.rect[1] + el.rect[3] * 0.5,
        ]
    }

    #[test]
    fn six_tabs_fit_and_are_hit_testable() {
        let (mut state, dir) = state_with_two_schemas();
        let w = 426.0;
        let h = 240.0;
        let layout = build_layout(&state, w, h);
        let tabs: Vec<_> = layout
            .iter()
            .filter(|e| matches!(e.kind, ElementKind::Tab { .. }))
            .collect();
        assert_eq!(tabs.len(), 6);
        for (i, tab) in tabs.iter().enumerate() {
            assert!(tab.rect[0] >= 0.0);
            assert!(tab.rect[0] + tab.rect[2] <= w);
            assert!(tab.rect[2] >= 50.0, "tab {i} too narrow: {}", tab.rect[2]);
            if i > 0 {
                assert!(tabs[i - 1].rect[0] + tabs[i - 1].rect[2] <= tab.rect[0]);
            }
            let c = [
                tab.rect[0] + tab.rect[2] * 0.5,
                tab.rect[1] + tab.rect[3] * 0.5,
            ];
            assert_eq!(hit_test_gui(&state, c, w, h), Some(GuiAction::SwitchTab(i)));
        }
        // Выбор схемы и размещения кликом по строкам.
        state.current_tab = 0;
        assert_eq!(
            hit_test_gui(
                &state,
                center_of_layout(&state, &GuiAction::SelectSchema("alpha".into()), w, h),
                w,
                h
            ),
            Some(GuiAction::SelectSchema("alpha".into()))
        );
        state.current_tab = 1;
        let pid = state.placement_ids()[0];
        assert_eq!(
            hit_test_gui(
                &state,
                center_of_layout(&state, &GuiAction::SelectPlacement(pid), w, h),
                w,
                h
            ),
            Some(GuiAction::SelectPlacement(pid))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn all_enabled_actions_on_every_tab_are_clickable() {
        let (mut state, dir) = state_with_two_schemas();
        let w = 426.0;
        let h = 240.0;
        state.select_schema("alpha");
        ensure_materials_cache(&mut state);
        for tab in 0..TAB_COUNT {
            state.current_tab = tab;
            let actions: Vec<GuiAction> = build_layout(&state, w, h)
                .into_iter()
                .filter(|e| e.action.is_some() && element_enabled(e))
                .filter_map(|e| e.action)
                .collect();
            assert!(!actions.is_empty(), "tab {tab} should have clickable actions");
            for action in actions {
                let c = center_of_layout(&state, &action, w, h);
                assert_eq!(
                    hit_test_gui(&state, c, w, h),
                    Some(action.clone()),
                    "tab {tab}, action {action:?}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scroll_moves_schema_window() {
        let (mut state, dir) = state_with_two_schemas();
        let w = 426.0;
        let h = 120.0;
        state.current_tab = 0;
        let max = max_scroll_for_tab(&state, 0, w, h);
        assert_eq!(max, 1);
        let alpha = GuiAction::SelectSchema("alpha".into());
        let beta = GuiAction::SelectSchema("beta".into());
        assert_eq!(
            hit_test_gui(&state, center_of_layout(&state, &alpha, w, h), w, h),
            Some(alpha.clone())
        );
        apply_scroll(&mut state, 1, w, h);
        assert_eq!(state.ui_scroll[0], 1);
        let layout = build_layout(&state, w, h);
        assert!(layout.iter().all(|e| e.action.as_ref() != Some(&alpha)));
        assert!(layout.iter().any(|e| e.action.as_ref() == Some(&beta)));
        apply_scroll(&mut state, 5, w, h);
        assert_eq!(state.ui_scroll[0], 1);
        apply_scroll(&mut state, -5, w, h);
        assert_eq!(state.ui_scroll[0], 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn narrow_window_keeps_tabs_but_skips_content() {
        let (state, dir) = state_with_two_schemas();
        let layout = build_layout(&state, 200.0, 100.0);
        assert_eq!(
            layout
                .iter()
                .filter(|e| matches!(e.kind, ElementKind::Tab { .. }))
                .count(),
            6
        );
        assert!(layout.iter().all(|e| !matches!(e.kind, ElementKind::Button { .. })));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn materials_cache_tracks_source() {
        let (mut state, dir) = state_with_two_schemas();
        ensure_materials_cache(&mut state);
        let cache = state.materials_cache.clone().unwrap();
        assert!(cache.key.starts_with("p:"));
        assert_eq!(cache.source_label, "alpha");
        assert_eq!(cache.list.total_blocks(), 1);
        state.current_placement = None;
        state.select_schema("beta");
        ensure_materials_cache(&mut state);
        let cache = state.materials_cache.clone().unwrap();
        assert_eq!(cache.key, "s:beta");
        assert_eq!(cache.source_label, "beta");
        assert_eq!(cache.list.total_blocks(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schemas_tab_reserves_preview_panel_without_covering_rows() {
        let (mut state, dir) = state_with_two_schemas();
        state.current_tab = 0;
        let w = 426.0;
        let h = 240.0;
        let win = window_rect(w, h, state.gui_window_offset);
        let cx = win[0] + MARGIN;
        let cy = win[1] + CONTENT_TOP;
        let ch = win[3] - CONTENT_TOP - STATUS_H;
        let rect = schemas_preview_rect(cx, cy, win[2] - 2.0 * MARGIN, ch)
            .expect("preview panel at default size");
        assert!(rect[2] >= 100.0 && rect[3] >= 80.0);
        assert!(rect[0] + rect[2] <= win[0] + win[2] - MARGIN + 0.01);
        assert!(rect[1] + rect[3] <= cy + ch + 0.01);
        for key in ["alpha", "beta"] {
            let row = build_layout(&state, w, h)
                .into_iter()
                .find(|e| e.action == Some(GuiAction::SelectSchema(key.into())))
                .expect("schema row");
            assert!(
                row.rect[0] + row.rect[2] <= rect[0] - 4.0,
                "row {key} overlaps preview: {:?} vs {:?}",
                row.rect,
                rect
            );
        }
        // Narrow/tiny layouts omit the preview and keep the full-width list.
        assert!(schemas_preview_rect(MARGIN, CONTENT_TOP, 200.0, 30.0).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn floating_window_is_centered_smaller_than_screen_and_draggable() {
        let (mut state, dir) = state_with_two_schemas();
        let w = 426.0;
        let h = 240.0;
        let win = window_rect(w, h, [0.0, 0.0]);
        assert!(win[2] <= w - 12.0 && win[3] <= h - 12.0, "window inside screen: {win:?}");
        assert!(win[2] >= 400.0 && win[3] >= 214.0, "window enlarged: {win:?}");
        assert!(win[2] > 400.0 || win[3] > 214.0, "window is larger than the old compact layout: {win:?}");
        assert!((win[0] - (w - win[0] - win[2])).abs() <= 1.0);
        assert!((win[1] - (h - win[1] - win[3])).abs() <= 1.0);
        // Dragging shifts the window and clamps it inside the screen.
        state.gui_window_offset = [4.0, -8.0];
        let moved = window_rect(w, h, state.gui_window_offset);
        assert!((moved[0] - (win[0] + 4.0)).abs() <= 1.0);
        assert!((moved[1] - (win[1] - 8.0)).abs() <= 1.0);
        let clamped = clamp_window_offset(w, h, [10_000.0, -10_000.0]);
        let edge = window_rect(w, h, clamped);
        assert!((edge[0] - (w - edge[2])).abs() < 0.01);
        assert!(edge[1].abs() < 0.01);
        // Clicking the title bar starts a drag; clicking outside buttons is not a click.
        let title = [
            win[0] + 40.0,
            win[1] + 10.0,
        ];
        assert!(point_in_window_title(w, h, [0.0, 0.0], title));
        assert_eq!(hit_test_gui(&state, title, w, h), None);
        // The close button is inside the title bar and hit-testable.
        let close = build_layout(&state, w, h)
            .into_iter()
            .find(|e| e.action == Some(GuiAction::CloseScreen))
            .expect("close button");
        let c = [
            close.rect[0] + close.rect[2] * 0.5,
            close.rect[1] + close.rect[3] * 0.5,
        ];
        assert_eq!(hit_test_gui(&state, c, w, h), Some(GuiAction::CloseScreen));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schemas_tab_has_import_and_open_folder_buttons() {
        let (mut state, dir) = state_with_two_schemas();
        state.current_tab = 0;
        let w = 426.0;
        let h = 240.0;
        for action in [GuiAction::ImportSchema, GuiAction::OpenSchemasFolder] {
            let c = center_of_layout(&state, &action, w, h);
            assert_eq!(hit_test_gui(&state, c, w, h), Some(action.clone()));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tooltip_appears_only_after_long_hover_and_resets() {
        use std::time::{Duration, Instant};
        let (mut state, dir) = state_with_two_schemas();
        state.current_tab = 1;
        let w = 426.0;
        let h = 240.0;
        let target = center_of_layout(&state, &GuiAction::RotateCcw, w, h);
        let t0 = Instant::now();
        assert!(!update_gui_hover(&mut state, target, w, h, t0));
        assert_eq!(state.ui_hover_action, Some(GuiAction::RotateCcw));
        assert!(state.ui_hover_since.is_some());
        assert!(!tooltip_visible_at(
            &state,
            t0 + Duration::from_millis(TOOLTIP_DELAY_MS - 1)
        ));
        assert!(tooltip_visible_at(
            &state,
            t0 + Duration::from_millis(TOOLTIP_DELAY_MS)
        ));
        // Small movements inside the same control keep the timer running.
        let t_mid = t0 + Duration::from_millis(TOOLTIP_DELAY_MS - 100);
        assert!(!update_gui_hover(
            &mut state,
            [target[0] + 2.0, target[1] + 1.0],
            w,
            h,
            t_mid
        ));
        assert!(tooltip_visible_at(
            &state,
            t0 + Duration::from_millis(TOOLTIP_DELAY_MS + 5)
        ));
        // Moving to another control restarts the delay.
        let target2 = center_of_layout(&state, &GuiAction::RotateCw, w, h);
        let t1 = t0 + Duration::from_millis(TOOLTIP_DELAY_MS + 10);
        assert!(!update_gui_hover(&mut state, target2, w, h, t1));
        assert_eq!(state.ui_hover_action, Some(GuiAction::RotateCw));
        assert!(!tooltip_visible_at(
            &state,
            t1 + Duration::from_millis(TOOLTIP_DELAY_MS - 1)
        ));
        assert!(tooltip_visible_at(
            &state,
            t1 + Duration::from_millis(TOOLTIP_DELAY_MS)
        ));
        // Leaving the controls (title bar / global dim) clears the tooltip.
        let title = {
            let win = window_rect(w, h, state.gui_window_offset);
            [win[0] + 40.0, win[1] + 10.0]
        };
        assert!(!update_gui_hover(&mut state, title, w, h, t1));
        assert_eq!(state.ui_hover_action, None);
        assert!(state.ui_hover_since.is_none());
        assert!(!tooltip_visible_at(
            &state,
            t1 + Duration::from_millis(TOOLTIP_DELAY_MS * 4)
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disabled_controls_still_explain_themselves_on_hover() {
        let (mut state, dir) = state_with_two_schemas();
        state.current_tab = 0;
        let w = 426.0;
        let h = 240.0;
        let add = build_layout(&state, w, h)
            .into_iter()
            .find(|e| e.action == Some(GuiAction::AddPlacement))
            .expect("add button");
        assert!(!element_enabled(&add));
        let c = [add.rect[0] + add.rect[2] * 0.5, add.rect[1] + add.rect[3] * 0.5];
        // A disabled button is not clickable, but hovering still yields a tooltip.
        assert_eq!(hit_test_gui(&state, c, w, h), None);
        assert_eq!(hover_action_at(&state, c, w, h), Some(GuiAction::AddPlacement));
        let tip = tooltip_text(Lang::En, &GuiAction::AddPlacement);
        assert!(tip.to_lowercase().contains("select a schema"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_action_has_localized_tooltip_text_and_wrapping_stays_in_screen() {
        let actions = vec![
            GuiAction::SwitchTab(0),
            GuiAction::SwitchTab(1),
            GuiAction::SwitchTab(2),
            GuiAction::SwitchTab(3),
            GuiAction::SwitchTab(4),
            GuiAction::SwitchTab(5),
            GuiAction::ScrollUp,
            GuiAction::ScrollDown,
            GuiAction::SelectSchema("house".into()),
            GuiAction::AddPlacement,
            GuiAction::ReloadSchemas,
            GuiAction::ImportSchema,
            GuiAction::OpenSchemasFolder,
            GuiAction::SelectPlacement(Uuid::nil()),
            GuiAction::DeletePlacement,
            GuiAction::RotateCcw,
            GuiAction::RotateCw,
            GuiAction::Mirror,
            GuiAction::MoveToPlayer,
            GuiAction::ToggleVisible,
            GuiAction::StyleNext,
            GuiAction::CompareNext,
            GuiAction::RunVerify,
            GuiAction::OpacityDown,
            GuiAction::OpacityUp,
            GuiAction::SetLayerMode(LayerMode::All),
            GuiAction::SetLayerMode(LayerMode::Single { layer: 3 }),
            GuiAction::SetLayerMode(LayerMode::Range { min_layer: 1, max_layer: 5 }),
            GuiAction::SetLayerMode(LayerMode::AllAbove { min_layer: 2 }),
            GuiAction::SetLayerMode(LayerMode::AllBelow { max_layer: 4 }),
            GuiAction::SetLayerMode(LayerMode::PlayerLayer),
            GuiAction::LayerDown,
            GuiAction::LayerUp,
            GuiAction::LayerToPlayer,
            GuiAction::RangeShrink,
            GuiAction::RangeExpand,
            GuiAction::ConfigOpacityDown,
            GuiAction::ConfigOpacityUp,
            GuiAction::ThrottleDown,
            GuiAction::ThrottleUp,
            GuiAction::ToggleOutline,
            GuiAction::ToggleBlockOutline,
            GuiAction::ToggleOrigin,
            GuiAction::ToggleEasyPlace,
            GuiAction::ToggleMoveMode,
            GuiAction::ToggleMoving,
            GuiAction::ShiftOrigin(1, -1, 0),
            GuiAction::SaveState,
            GuiAction::ToggleLanguage,
            GuiAction::CloseScreen,
        ];
        let has_cyrillic = |s: &str| s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c));
        for action in &actions {
            let en = tooltip_text(Lang::En, action);
            let ru = tooltip_text(Lang::Ru, action);
            assert!(!en.trim().is_empty(), "empty EN tooltip for {action:?}");
            assert!(!ru.trim().is_empty(), "empty RU tooltip for {action:?}");
            assert_ne!(en, ru, "untranslated tooltip for {action:?}");
            assert!(has_cyrillic(&ru), "RU tooltip lacks Cyrillic for {action:?}: {ru}");
            assert!(!has_cyrillic(&en), "EN tooltip has Cyrillic for {action:?}: {en}");
        }
        let long_ru = tooltip_text(Lang::Ru, &GuiAction::RotateCcw)
            + "\n"
            + &tooltip_text(Lang::Ru, &GuiAction::ToggleLanguage);
        let lines = wrap_tooltip(&long_ru, 38);
        assert!(lines.len() >= 3, "expected multi-line wrapping: {lines:?}");
        assert!(lines.iter().all(|l| l.chars().count() <= 38));
        assert!(lines.iter().any(|l| !l.trim().is_empty()));
        // A single huge token is split at the width limit, not lost.
        let token = "x".repeat(95);
        let parts = wrap_tooltip(&token, 40);
        assert!(parts.len() >= 3);
        assert!(parts.iter().all(|l| l.chars().count() <= 40));
        assert_eq!(parts.concat(), token);
        // Tooltips near the right/bottom screen edge are pulled back inside.
        let rect = tooltip_rect(&lines, [424.0, 238.0], 426.0, 240.0);
        assert!(rect[0] >= 4.0 && rect[1] >= 4.0, "rect inside top-left: {rect:?}");
        assert!(rect[0] + rect[2] <= 422.01, "rect inside right edge: {rect:?}");
        assert!(rect[1] + rect[3] <= 236.01, "rect inside bottom edge: {rect:?}");
    }

    #[test]
    fn russian_layout_fits_enlarged_window_without_truncating_controls() {
        let (mut state, dir) = state_with_two_schemas();
        let id = state.placement_ids()[0];
        state.current_placement = Some(id);
        state.select_schema("alpha");
        ensure_materials_cache(&mut state);
        let w = 426.0;
        let h = 240.0;
        let win = window_rect(w, h, state.gui_window_offset);
        let [wx, wy, ww, wh] = win;
        let content_bottom = wy + wh - STATUS_H;
        for lang in [Lang::En, Lang::Ru] {
            state.ui_language = lang;
            for tab in 0..TAB_COUNT {
                state.current_tab = tab;
                let layout = build_layout(&state, w, h);
                for el in &layout {
                    match &el.kind {
                        ElementKind::Tab { .. }
                        | ElementKind::Button { .. }
                        | ElementKind::Row { .. }
                        | ElementKind::MaterialRow { .. } => {}
                        ElementKind::Text { .. } => continue,
                    }
                    if tab != 5 && !matches!(el.kind, ElementKind::Tab { .. }) {
                        assert!(
                            el.rect[1] + el.rect[3] <= content_bottom + 0.01,
                            "{lang:?} tab {tab}: element {:?} '{}' overflows content area {:?}",
                            el.rect,
                            el.label,
                            win
                        );
                    }
                    assert!(
                        el.rect[0] >= wx - 0.01 && el.rect[0] + el.rect[2] <= wx + ww + 0.01,
                        "{lang:?} tab {tab}: element '{}' outside window horizontally: {:?}",
                        el.label,
                        el.rect
                    );
                    if matches!(el.kind, ElementKind::Tab { .. }) {
                        continue;
                    }
                    let inset = if matches!(el.kind, ElementKind::Button { .. }) { 8.0 } else { 8.0 };
                    let drawn = fit(&el.label, max_chars(el.rect[2] - inset));
                    assert_eq!(
                        drawn, el.label,
                        "{lang:?} tab {tab}: control label '{}' truncated to '{}' (width {})",
                        el.label, drawn, el.rect[2]
                    );
                }
            }
        }
        // Places tab still shows both rows and all control rows at this size.
        state.ui_language = Lang::Ru;
        state.current_tab = 1;
        for action in [
            GuiAction::RotateCcw,
            GuiAction::RotateCw,
            GuiAction::Mirror,
            GuiAction::MoveToPlayer,
            GuiAction::ShiftOrigin(0, 1, 0),
            GuiAction::ShiftOrigin(0, 0, -1),
        ] {
            let c = center_of_layout(&state, &action, w, h);
            assert_eq!(hit_test_gui(&state, c, w, h), Some(action.clone()));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tab_labels_are_localized() {
        assert_eq!(tab_label(Lang::En, 0), "Schemas");
        assert_eq!(tab_label(Lang::En, 5), "Settings");
        assert_eq!(tab_label(Lang::Ru, 0), "Схемы");
        assert_eq!(tab_label(Lang::Ru, 1), "Размещения");
        assert_eq!(tab_label(Lang::Ru, 5), "Настройки");
        // Out-of-range indexes clamp instead of panicking.
        assert_eq!(tab_label(Lang::Ru, 99), "Настройки");
    }

    #[test]
    fn settings_tab_has_no_diagnostic_info_lines() {
        let (mut state, dir) = state_with_two_schemas();
        let id = state.placement_ids()[0];
        state.current_placement = Some(id);
        state.current_tab = 5;
        let w = 426.0;
        let h = 240.0;
        for lang in [Lang::En, Lang::Ru] {
            state.ui_language = lang;
            let labels: Vec<String> = build_layout(&state, w, h)
                .into_iter()
                .filter(|e| matches!(e.kind, ElementKind::Text { .. }))
                .map(|e| e.label)
                .collect();
            for banned in [
                "Storage:",
                "World schematics:",
                "Schemas:",
                "Keys:",
                "Defaults:",
                "Хранилище:",
                "Схемы мира:",
                "Схем:",
                "Клавиши:",
                "По умолч.:",
            ] {
                assert!(
                    labels.iter().all(|l| !l.starts_with(banned)),
                    "{lang:?} Settings tab still shows diagnostic line '{banned}': {labels:?}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn humanize_block_ids_counts_and_type_labels() {
        assert_eq!(humanize_block_id("minecraft:stone"), "Stone");
        assert_eq!(
            humanize_block_id("minecraft:oak_wall_sign"),
            "Oak Wall Sign"
        );
        assert_eq!(
            humanize_block_id("mymod:machine_casing"),
            "mymod: Machine Casing"
        );
        assert_eq!(format_material_count(59, Lang::En), "59");
        assert_eq!(format_material_count(6773, Lang::En), "6,773");
        assert_eq!(format_material_count(6773, Lang::Ru), "6 773");
        assert_eq!(format_material_count(47_363, Lang::En), "47,363");
        assert_eq!(format_material_count(1_000_000, Lang::Ru), "1 000 000");
        assert_eq!(material_types_label(1, Lang::En), "1 type");
        assert_eq!(material_types_label(3, Lang::En), "3 types");
        assert_eq!(material_types_label(1, Lang::Ru), "1 тип");
        assert_eq!(material_types_label(3, Lang::Ru), "3 типа");
        assert_eq!(material_types_label(5, Lang::Ru), "5 типов");
        assert_eq!(material_types_label(11, Lang::Ru), "11 типов");
        assert_eq!(material_types_label(21, Lang::Ru), "21 тип");
    }

    fn state_with_two_material_types() -> (ModState, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "rustematica_mats_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mut stone_palette = Palette::new();
        stone_palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        stone_palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        let stone_region = RegionInfo::from_ids(
            "Stone".into(),
            LocalBlockPos::new(0, 0, 0),
            LocalBlockPos::new(2, 1, 1),
            stone_palette,
            &[1, 0],
        )
        .unwrap();
        let mut oak_palette = Palette::new();
        oak_palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        oak_palette.add(PaletteEntry::new("minecraft:oak_planks".into(), vec![]));
        let oak_region = RegionInfo::from_ids(
            "Oak".into(),
            LocalBlockPos::new(3, 0, 0),
            LocalBlockPos::new(2, 1, 1),
            oak_palette,
            &[1, 0],
        )
        .unwrap();
        let schematic = Schematic::from_regions("Mixed", vec![stone_region, oak_region]);
        let bytes = schematic.to_litematic().unwrap();
        let mut state = ModState::new();
        state.set_storage(dir.clone());
        state.load_schematic(&bytes, "house.litematic").unwrap();
        state.select_schema("house");
        state.current_tab = 4;
        ensure_materials_cache(&mut state);
        (state, dir)
    }

    fn material_rows(state: &ModState, w: f32, h: f32) -> Vec<(String, String)> {
        build_layout(state, w, h)
            .into_iter()
            .filter_map(|e| match &e.kind {
                ElementKind::MaterialRow { count, .. } => Some((e.label.clone(), count.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn materials_tab_shows_icon_rows_names_and_counts_without_clutter() {
        let (mut state, dir) = state_with_two_material_types();
        let w = 426.0;
        let h = 240.0;

        // Without runtime presentation the fallback names are still humanized.
        let rows = material_rows(&state, w, h);
        assert_eq!(
            rows,
            vec![
                ("Oak Planks".to_string(), "×1".to_string()),
                ("Stone".to_string(), "×1".to_string()),
            ]
        );
        let layout = build_layout(&state, w, h);
        let texts: Vec<&str> = layout
            .iter()
            .filter(|e| matches!(e.kind, ElementKind::Text { .. }))
            .map(|e| e.label.as_str())
            .collect();
        assert!(
            texts.iter().any(|t| t.contains("house") && t.contains("2 types")),
            "simplified subtitle missing: {texts:?}"
        );
        assert!(texts.iter().any(|t| *t == "1-2 / 2"), "compact footer: {texts:?}");
        assert!(texts.iter().all(|t| !t.contains("minecraft:")));
        assert!(texts.iter().all(|t| !t.contains("Source:")));

        // Insert localized names/fallback colours as the runtime host would.
        {
            let cache = state.materials_cache.as_mut().unwrap();
            cache.presentation.insert(
                "minecraft:oak_planks".into(),
                MaterialPresentation {
                    name: "Дубовые доски".into(),
                    item: None,
                    fallback_color: 0xFFB0_9050,
                },
            );
            cache.presentation.insert(
                "minecraft:stone".into(),
                MaterialPresentation {
                    name: "Камень".into(),
                    item: None,
                    fallback_color: 0xFF80_8080,
                },
            );
        }
        state.ui_language = Lang::Ru;
        let rows = material_rows(&state, w, h);
        assert_eq!(
            rows,
            vec![
                ("Дубовые доски".to_string(), "×1".to_string()),
                ("Камень".to_string(), "×1".to_string()),
            ]
        );
        let layout = build_layout(&state, w, h);
        let win = window_rect(w, h, state.gui_window_offset);
        let material_rows: Vec<&GuiElement> = layout
            .iter()
            .filter(|e| matches!(e.kind, ElementKind::MaterialRow { .. }))
            .collect();
        assert_eq!(material_rows.len(), 2);
        for row in &material_rows {
            assert!(row.rect[0] >= win[0] && row.rect[0] + row.rect[2] <= win[0] + win[2]);
            let max_name = max_chars(row.rect[2] - 24.0 - 8.0);
            assert!(row.label.chars().count() <= max_name);
        }
        let texts: Vec<&str> = layout
            .iter()
            .filter(|e| matches!(e.kind, ElementKind::Text { .. }))
            .map(|e| e.label.as_str())
            .collect();
        assert!(
            texts.iter().any(|t| t.contains("house") && t.contains("2 типа")),
            "localized subtitle missing: {texts:?}"
        );
        // Every row has a count in its own column, and long names are truncated to fit.
        assert!(material_rows.iter().all(|r| matches!(
            &r.kind,
            ElementKind::MaterialRow { count, .. } if count.starts_with('×')
        )));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
