//! Horizon Widgets supply focus, text input, controller navigation and hit tests.
use super::catalog::{self, Block};
use super::draw::{ACCENT, EDGE, INK, MUTED, PANEL, PaintButton, ThemedWidgets, rounded_box};
use super::settings::{Config, Style, XRAY, parse_color, parse_range};
use super::{fit_text, tr};
use mod_api::client::widgets::{Button, Outcome, TextField, WidgetId, Widgets};
use mod_api::{ClientHost, DrawContext, ItemKey, Text};

pub(super) const WIDTH: f32 = 354.0;
pub(super) const HEIGHT: f32 = 216.0;
const PAGE: usize = 8;
const PALETTE: [u32; 9] = [
    0xff649d, 0xff5353, 0xff9a44, 0xffdc56, 0x5deb90, 0x53e5ff, 0x5697ff, 0xb58cff, 0xffffff,
];

type Rect = [f32; 4];

#[derive(Clone, Copy)]
enum Action {
    Tab(usize), Enable, Mode(Style), Names, Health, Skeleton, Lines, Color(u32),
    Range(i32), Picker, Back, Group(usize), Page(usize), Toggle(usize),
    SelectFiltered(bool), ClearSearch, Save, Cancel,
}

pub(super) enum Exit { Save, Cancel, Stay }

pub(super) struct Menu {
    pub draft: Config,
    pub error: Option<&'static str>,
    pub screen: Option<Screen>,
    tab: usize,
    color: String,
    range: String,
    blocks: Option<Vec<Block>>,
    query: String,
    group: usize,
    page: usize,
}

impl Menu {
    pub fn new(config: &Config) -> Self {
        Self {
            draft: config.clone(), tab: 0, color: format!("#{:06X}", config.layers[0].color),
            range: config.range.to_string(), blocks: None, query: String::new(), group: 0,
            page: 0, screen: None, error: None,
        }
    }

    fn commit_fields(&mut self) -> bool {
        let Some(rgb) = parse_color(&self.color) else {
            self.error = Some("invalid_color");
            return false;
        };
        let Some(range) = parse_range(&self.range) else {
            self.error = Some("invalid_range");
            return false;
        };
        self.draft.layers[self.tab].color = rgb;
        self.draft.range = range;
        true
    }

    pub fn back(&mut self, host: &dyn ClientHost) -> Exit {
        if self.blocks.is_some() { self.apply(host, Action::Back) }
        else { self.apply(host, Action::Cancel) }
    }

    pub fn input(&mut self, host: &dyn ClientHost, input: impl FnOnce(&mut Widgets) -> Outcome) -> Exit {
        let Some(screen) = &mut self.screen else { return Exit::Stay };
        let action = match input(&mut screen.widgets) {
            Outcome::Pressed(id) => screen.actions.iter().find(|(i, _)| *i == id).map(|(_, a)| *a),
            Outcome::Changed(id) => {
                self.error = None;
                let Some(field) = screen.widgets.text_field(id) else { return Exit::Stay };
                if self.blocks.is_some() {
                    self.query = field.value().to_owned();
                    self.page = 0;
                    // Keep the same focused edit box (including caret, IME and selection).
                    let old = field.clone();
                    let [width, height] = screen.size;
                    let mut next = Screen::new(host, [width, height], self);
                    if let Some(search) = next.search {
                        *next.widgets.text_field_mut(search).unwrap() = old;
                        next.widgets.set_focus(host, Some(search));
                    }
                    self.screen = Some(next);
                } else if Some(id) == screen.color {
                    self.color = field.value().to_owned();
                    let selected = parse_color(&self.color);
                    for button in &mut screen.buttons {
                        if let Some(swatch) = button.swatch {
                            button.selected = selected == Some(swatch & 0xff_ffff);
                        }
                    }
                } else {
                    self.range = field.value().to_owned();
                }
                None
            }
            Outcome::Submitted(_) => {
                screen.widgets.set_focus(host, None);
                if self.blocks.is_none() { self.commit_fields(); }
                None
            }
            _ => None,
        };
        if let Some(action) = action { self.apply(host, action) } else { Exit::Stay }
    }

    fn apply(&mut self, host: &dyn ClientHost, action: Action) -> Exit {
        self.error = None;
        if matches!(action, Action::Tab(_) | Action::Save | Action::Picker) && !self.commit_fields() {
            return Exit::Stay;
        }
        let layer = &mut self.draft.layers[self.tab];
        match action {
            Action::Tab(tab) => {
                self.tab = tab;
                self.color = format!("#{:06X}", self.draft.layers[tab].color);
            }
            Action::Enable => layer.enabled = !layer.enabled,
            Action::Mode(style) => layer.style = style,
            Action::Names => layer.names = !layer.names,
            Action::Lines => layer.lines = !layer.lines,
            Action::Skeleton => layer.skeleton = !layer.skeleton,
            Action::Health => layer.health = !layer.health,
            Action::Color(rgb) => {
                self.color = format!("#{rgb:06X}");
                layer.color = rgb;
            }
            Action::Range(by) => {
                let n = self.range.parse::<i32>().unwrap_or(self.draft.range as i32);
                self.range = n.saturating_add(by).clamp(3, 1000).to_string();
            }
            Action::Picker => self.blocks = Some(catalog::catalog(host)),
            Action::Back => self.blocks = None,
            Action::Group(group) => { self.group = group; self.page = 0; }
            Action::Page(page) => self.page = page,
            Action::ClearSearch => { self.query.clear(); self.page = 0; }
            Action::Toggle(index) => {
                if let Some(block) = self.blocks.as_ref().and_then(|list| list.get(index)) {
                    if !self.draft.selected.remove(&block.id) {
                        self.draft.selected.insert(block.id.clone());
                    }
                }
            }
            Action::SelectFiltered(select) => {
                if let Some(blocks) = &self.blocks {
                    for block in blocks.iter().filter(|b| b.matches(&self.query, self.group)) {
                        if select { self.draft.selected.insert(block.id.clone()); }
                        else { self.draft.selected.remove(&block.id); }
                    }
                }
            }
            Action::Save => return Exit::Save,
            Action::Cancel => return Exit::Cancel,
        }
        if let Some(mut screen) = self.screen.take() { screen.widgets.set_focus(host, None); }
        Exit::Stay
    }
}

struct Row {
    rect: Rect,
    name: String,
    icon: Option<ItemKey>,
    checked: bool,
}

pub(super) struct Screen {
    pub size: [f32; 2],
    pub widgets: Widgets,
    panel: Rect,
    actions: Vec<(WidgetId, Action)>,
    buttons: Vec<PaintButton>,
    labels: Vec<(Rect, String, u32)>,
    rows: Vec<Row>,
    color: Option<WidgetId>,
    search: Option<WidgetId>,
}

impl Screen {
    pub fn new(host: &dyn ClientHost, size: [f32; 2], menu: &Menu) -> Self {
        let x = ((size[0] - WIDTH) * 0.5).round();
        let y = ((size[1] - HEIGHT) * 0.5).round();
        let mut view = Self {
            size, widgets: Widgets::new(), panel: [x, y, WIDTH, HEIGHT],
            actions: Vec::new(), buttons: Vec::new(), labels: Vec::new(), rows: Vec::new(),
            color: None, search: None,
        };
        if let Some(blocks) = &menu.blocks { view.picker(host, menu, blocks); }
        else { view.settings(host, menu); }
        view
    }

    fn rect(&self, [x, y, w, h]: Rect) -> Rect {
        [self.panel[0] + x, self.panel[1] + y, w, h]
    }

    fn label(&mut self, rect: Rect, text: String, color: u32) {
        self.labels.push((self.rect(rect), text, color));
    }

    fn button(&mut self, rect: Rect, label: String, action: Action, selected: bool) {
        let rect = self.rect(rect);
        let mut button = Button::new(rect, Text::literal(&label));
        if let Action::Page(page) = action { button.active = page != usize::MAX; }
        let id = self.widgets.add_button(button);
        self.actions.push((id, action));
        let swatch = if let Action::Color(rgb) = action { Some(0xff00_0000 | rgb) } else { None };
        let label = if matches!(action, Action::Toggle(_)) { String::new() } else { label };
        self.buttons.push(PaintButton { rect, label, selected, swatch });
    }

    fn field(&mut self, rect: Rect, label: String, value: &str, length: usize) -> WidgetId {
        let mut field = TextField::new(self.rect(rect), length);
        field.message = label;
        field.set_value(value);
        self.widgets.add_text_field(field)
    }

    fn settings(&mut self, host: &dyn ClientHost, menu: &Menu) {
        let t = |key| tr(host, key);
        let layer = menu.draft.layers[menu.tab];
        self.label([11.0, 6.0, 229.0, 18.0], t("title"), INK);
        self.button([251.0, 6.0, 93.0, 18.0], t(if layer.enabled { "on" } else { "off" }), Action::Enable, layer.enabled);
        for (i, key) in ["players", "entities", "xray"].into_iter().enumerate() {
            self.button([10.0 + 113.0 * i as f32, 29.0, 108.0, 20.0], t(key), Action::Tab(i), menu.tab == i);
        }
        self.label([11.0, 54.0, 52.0, 18.0], t("mode"), MUTED);
        for (x, w, key, mode) in [
            (65.0, 75.0, "outline", Style::Outline), (144.0, 67.0, "filled", Style::Filled),
            (215.0, 129.0, "both", Style::Both),
        ] {
            self.button([x, 54.0, w, 18.0], t(key), Action::Mode(mode), layer.style == mode);
        }
        if menu.tab == XRAY {
            self.label([11.0, 78.0, 173.0, 19.0], t("range"), MUTED);
            self.button([188.0, 78.0, 34.0, 19.0], "-".into(), Action::Range(-1), false);
            self.field([226.0, 78.0, 80.0, 19.0], t("range"), &menu.range, 4);
            self.button([310.0, 78.0, 34.0, 19.0], "+".into(), Action::Range(1), false);
            self.button([10.0, 102.0, 214.0, 20.0], format!("{} ({})", t("choose"), menu.draft.selected.len()), Action::Picker, false);
            self.button([229.0, 102.0, 115.0, 20.0], t("lines"), Action::Lines, layer.lines);
        } else {
            for (i, (key, action, on)) in [
                ("names", Action::Names, layer.names), ("health", Action::Health, layer.health),
                ("skeleton", Action::Skeleton, layer.skeleton), ("lines", Action::Lines, layer.lines),
            ].into_iter().enumerate() {
                let x = 10.0 + (i % 2) as f32 * 169.0;
                let y = 78.0 + (i / 2) as f32 * 24.0;
                self.button([x, y, 165.0, 20.0], t(key), action, on);
            }
        }
        self.label([11.0, 128.0, 51.0, 19.0], t("color"), MUTED);
        let rgb = parse_color(&menu.color);
        for (i, color) in PALETTE.into_iter().enumerate() {
            self.button([65.0 + i as f32 * 22.0, 128.0, 18.0, 19.0],
                format!("#{color:06X}"), Action::Color(color), rgb == Some(color));
        }
        self.color = Some(self.field([264.0, 128.0, 80.0, 19.0], t("color"), &menu.color, 7));
        let detail = if menu.tab == XRAY { t("loaded") } else {
            format!("{} {}", t("distance"), host.graphics_options().render_distance)
        };
        self.label([11.0, 151.0, 332.0, 15.0], detail, MUTED);
        self.button([10.0, 187.0, 120.0, 21.0], t("cancel"), Action::Cancel, false);
        self.button([135.0, 187.0, 209.0, 21.0], t("save"), Action::Save, true);
    }

    fn picker(&mut self, host: &dyn ClientHost, menu: &Menu, blocks: &[Block]) {
        let t = |key| tr(host, key);
        self.label([10.0, 5.0, 210.0, 17.0], t("choose"), INK);
        self.label([226.0, 5.0, 118.0, 17.0], format!("{} {}", t("selected"), menu.draft.selected.len()), ACCENT);
        self.label([10.0, 25.0, 55.0, 19.0], t("search"), MUTED);
        self.search = Some(self.field([67.0, 25.0, 246.0, 19.0], t("search"), &menu.query, 64));
        self.button([317.0, 25.0, 27.0, 19.0], "x".into(), Action::ClearSearch, false);
        for (group, key) in ["all", "ores", "storage", "furnaces"].into_iter().enumerate() {
            self.button([10.0 + 84.5 * group as f32, 48.0, 80.5, 18.0], t(key), Action::Group(group), group == menu.group);
        }
        let matched: Vec<_> = blocks.iter().enumerate()
            .filter(|(_, b)| b.matches(&menu.query, menu.group)).collect();
        let pages = matched.len().div_ceil(PAGE).max(1);
        let page = menu.page.min(pages - 1);
        if matched.is_empty() {
            self.label([14.0, 94.0, 325.0, 20.0], t("empty"), MUTED);
        }
        for (slot, &(i, block)) in matched.iter().skip(page * PAGE).take(PAGE).enumerate() {
            let rect = [10.0 + (slot % 2) as f32 * 169.0, 70.0 + (slot / 2) as f32 * 23.0, 165.0, 20.0];
            let checked = menu.draft.selected.contains(&block.id);
            self.button(rect, block.name.clone(), Action::Toggle(i), checked);
            self.rows.push(Row { rect: self.rect(rect), name: block.name.clone(), icon: block.icon, checked });
        }
        self.button([10.0, 163.0, 31.0, 18.0], "<".into(), Action::Page(page.checked_sub(1).unwrap_or(usize::MAX)), false);
        self.label([49.0, 163.0, 45.0, 18.0], format!("{} / {}", page + 1, pages), INK);
        self.button([95.0, 163.0, 31.0, 18.0], ">".into(), Action::Page(if page + 1 < pages { page + 1 } else { usize::MAX }), false);
        self.button([131.0, 163.0, 104.0, 18.0], t("select_all"), Action::SelectFiltered(true), false);
        self.button([240.0, 163.0, 104.0, 18.0], t("clear"), Action::SelectFiltered(false), false);
        self.button([10.0, 187.0, 334.0, 21.0], t("back"), Action::Back, true);
    }

    pub fn draw(&mut self, draw: &mut dyn DrawContext, host: &dyn ClientHost, mouse: [f32; 2], error: Option<&str>) {
        rounded_box(draw, self.panel, 6.0, EDGE, PANEL);
        for &([x, y, w, h], ref text, color) in &self.labels {
            draw.text(&fit_text(draw, text, w), [x, y + ((h - 8.0) * 0.5).floor()], color, false);
        }
        if let Some(key) = error {
            draw.text(&fit_text(draw, &tr(host, key), 332.0), [self.panel[0] + 11.0, self.panel[1] + 170.0], ACCENT, false);
        }
        let mut themed = ThemedWidgets { draw, buttons: &self.buttons };
        let _ = self.widgets.draw(&mut themed, host, mouse);
        for row in &self.rows {
            let [x, y, w, _] = row.rect;
            if let Some(icon) = row.icon { let _ = draw.item(icon, [x + 3.0, y + 2.0], 16.0); }
            let label = fit_text(draw, &row.name, w - 39.0);
            draw.text(&label, [x + 22.0, y + 6.0], INK, false);
            if row.checked { draw.text("+", [x + w - 12.0, y + 6.0], INK, false); }
        }
    }
}
