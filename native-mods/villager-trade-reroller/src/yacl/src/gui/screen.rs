//! `YACLScreen`, its `CategoryTab` and `PopupControllerScreen`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mod_api::client::widgets::{TextField, WidgetId, Widgets};
use mod_api::{ClientHost, DrawContext, Text};

use super::{Button, OptionDescriptionWidget, OptionListWidget, ScreenOverrides, ScrollableNavigationBar};
use crate::api::{ConfigCategory, YetAnotherConfigLib};
use crate::controllers::WHITE;
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, MOUSE_LEFT, MOUSE_RIGHT, MouseEvent, ScreenInfo, ScreenRequest, colored, styled};

/// `AbstractWidget`s of the right pane, and the other two that take the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    None,
    NavBar,
    List,
    Save,
    Cancel,
    /// Undo, or Hide where a mod asks for it.
    Undo,
    Search,
}

struct CategoryTab {
    list: OptionListWidget,
    description: OptionDescriptionWidget,
}

pub struct YaclScreen {
    pub config: YetAnotherConfigLib,
    overrides: Rc<dyn ScreenOverrides>,
    requests: RefCell<Vec<ScreenRequest>>,
    info: ScreenInfo,
    in_world: bool,
    initialized: bool,
    bar: Option<ScrollableNavigationBar>,
    /// None for a placeholder category.
    tabs: Vec<Option<CategoryTab>>,
    current: usize,
    focus: Focus,
    dragging: bool,
    save: Button,
    cancel: Button,
    undo: Button,
    search: Widgets,
    search_id: WidgetId,
    /// `preferredTab`: where the search began.
    preferred: Option<usize>,
    save_message: Option<(Text, Text)>,
    save_message_time: i32,
    mouse: (i32, i32),
    /// Better Clouds' `HiddenScreen`: only the Show button is left.
    hidden: bool,
    closed: bool,
}

fn tr(key: &str) -> Text {
    Text::translate(key, vec![])
}

impl YaclScreen {
    pub fn new(config: YetAnotherConfigLib, overrides: Rc<dyn ScreenOverrides>) -> Self {
        let button = || Button::plain(Dim::default(), Text::literal(""));
        let mut search = Widgets::new();
        let search_id = search.add_text_field(TextField::new([0.0; 4], 32));
        YaclScreen {
            config,
            overrides,
            requests: RefCell::default(),
            info: ScreenInfo::default(),
            in_world: false,
            initialized: false,
            bar: None,
            tabs: Vec::new(),
            current: 0,
            focus: Focus::None,
            dragging: false,
            save: button(),
            cancel: button(),
            undo: button(),
            search,
            search_id,
            preferred: None,
            save_message: None,
            save_message_time: 0,
            mouse: (-1, -1),
            hidden: false,
            closed: false,
        }
    }
    /// Whether the screen asked to be closed; the mod then closes its mod screen.
    pub fn is_closed(&self) -> bool {
        self.closed
    }
    pub fn editing_text(&self) -> bool {
        self.initialized && !self.hidden && !self.closed && match self.focus {
            Focus::Search => true,
            Focus::List => self.tabs.get(self.current).and_then(Option::as_ref)
                .is_some_and(|tab| tab.list.editing_text()),
            _ => false,
        }
    }
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }
    /// Runs `f` with the context the widgets take.
    fn with_cx<R>(&mut self, host: &dyn ClientHost, f: impl FnOnce(&mut Self, &Cx) -> R) -> R {
        let overrides = self.overrides.clone();
        let requests = std::mem::take(&mut self.requests);
        let cx = Cx { host, screen: self.info, in_world: self.in_world, overrides: &*overrides, requests: &requests };
        let out = f(self, &cx);
        for request in requests.take() {
            match request {
                ScreenRequest::Close => self.on_close(),
                ScreenRequest::FinishOrSave => self.finish_or_save(),
                ScreenRequest::CancelOrReset => self.cancel_or_reset(),
                ScreenRequest::Undo => self.undo_changes(),
                ScreenRequest::Rebuild => self.init(&cx),
            }
        }
        out
    }

    /// `init`: every widget made anew for the screen's size. The tab stays.
    fn init(&mut self, cx: &Cx) {
        let (width, height) = (cx.screen.width, cx.screen.height);
        let area = cx.screen.tab_area;
        let third = width / 3;
        let padding = third / 20;
        let padded = third.min(400) - padding * 2;
        let center = third * 2 + width / 6;
        let action_y = height - padding - 20;
        self.save.dim = Dim::new(center - padded / 2, action_y, padded, 20);
        // actionDim.expand(-width / 2 - 2, 0).move(-width / 2 - 2, -22)
        let half = padded - padded / 2 - 2;
        let half_x = center - half / 2 - 2;
        self.cancel.dim = Dim::new(half_x - half / 2, action_y - 22, half, 20);
        self.undo.dim = Dim::new(half_x + half + 4 - half / 2, action_y - 22, half, 20);
        self.undo.message = tr("yacl.gui.undo");
        self.undo.tooltip = Some(tr("yacl.gui.undo.tooltip"));
        if let Some((hide, _)) = cx.overrides.hide_show() {
            self.undo.message = hide;
            self.undo.tooltip = None;
        }
        let search_y = self.undo.dim.y - 22;
        if let Some(field) = self.search.text_field_mut(self.search_id) {
            field.rect = Dim::new(center - padded / 2 + 1, search_y, padded - 2, 18).rect();
            field.set_value("");
            field.message = cx.string(&tr("gui.recipebook.search_hint"));
        }
        self.search.set_focus(cx.host, None);

        let list_dim = Dim::new(area.x, area.y, area.width / 3 * 2, area.height);
        let description_dim = Dim::new(third * 2 + padding, area.y + padding, padded, search_y - 1 - area.y - padding * 2);
        self.tabs = self
            .config
            .categories
            .iter()
            .map(|c| {
                c.placeholder.is_none().then(|| CategoryTab {
                    list: OptionListWidget::new(cx, c, third * 2 + 1, list_dim),
                    description: OptionDescriptionWidget::new(description_dim),
                })
            })
            .collect();
        let titles = self.config.categories.iter().map(|c| (c.name.clone(), c.tooltip.clone())).collect();
        let mut bar = ScrollableNavigationBar::new(cx, titles);
        bar.ensure_visible(cx, self.current);
        self.bar = Some(bar);
        self.focus = Focus::None;
        self.preferred = None;
        self.dragging = false;
        self.initialized = true;
    }

    pub fn pending_changes(&self) -> bool {
        let mut pending = false;
        self.config.consume_options(|o| {
            pending |= o.changed();
            pending
        });
        pending
    }
    fn on_close(&mut self) {
        if self.overrides.closing_saves() {
            (self.config.save_function.clone())();
        }
        self.closed = true;
    }
    pub fn finish_or_save(&mut self) {
        self.save_message = None;
        if self.overrides.closing_saves() || !self.pending_changes() {
            self.on_close();
            return;
        }
        let mut flags = Vec::new();
        self.config.for_each_option(|o| {
            if o.apply_value() {
                for flag in o.flags() {
                    if !flags.iter().any(|f: &crate::api::OptionFlag| f.id == flag.id) {
                        flags.push(flag);
                    }
                }
            }
        });
        // Still changed after applying: something has gone wrong, so back to the bound value.
        self.config.for_each_option(|o| {
            if o.changed() {
                o.forget_pending_value();
            }
        });
        (self.config.save_function.clone())();
        for flag in flags {
            (flag.accept)();
        }
    }
    pub fn cancel_or_reset(&mut self) {
        if self.pending_changes() {
            self.config.for_each_option(|o| o.forget_pending_value());
            self.on_close();
        } else {
            self.config.for_each_option(|o| o.request_set_default());
        }
    }
    pub fn undo_changes(&mut self) {
        self.config.for_each_option(|o| o.forget_pending_value());
    }
    /// `shouldCloseOnEsc`.
    fn should_close_on_esc(&mut self) -> bool {
        if self.pending_changes() {
            self.save_message = Some((colored(tr("yacl.gui.save_before_exit"), "red"), tr("yacl.gui.save_before_exit.tooltip")));
            self.save_message_time = 0;
            return false;
        }
        true
    }

    fn update_buttons(&mut self, cx: &Cx) {
        let pending = self.pending_changes();
        self.save.message = if pending { tr("yacl.gui.save") } else { cx.translatable_fallback("yacl.gui.done", "gui.done") };
        self.save.tooltip = Some(tr(if pending { "yacl.gui.save.tooltip" } else { "yacl.gui.finished.tooltip" }));
        self.cancel.message = if pending { cx.translatable_fallback("yacl.gui.cancel", "gui.cancel") } else { tr("controls.reset") };
        self.cancel.tooltip = Some(tr(if pending { "yacl.gui.cancel.tooltip" } else { "yacl.gui.reset.tooltip" }));
        if let Some((held, not_held)) = cx.overrides.reset_with_shift() {
            self.cancel.active = cx.has_shift_down();
            self.cancel.tooltip = Some(if self.cancel.active { held } else { not_held });
        }
        self.undo.active = if cx.overrides.hide_show().is_some() { cx.in_world } else { pending };
        if let Some((message, tooltip)) = &self.save_message {
            self.save.message = message.clone();
            self.save.tooltip = Some(tooltip.clone());
        }
    }

    /// `Screen.tick`, 20 times a second.
    pub fn tick(&mut self, host: &dyn ClientHost) {
        if !self.initialized {
            return;
        }
        self.with_cx(host, |s, cx| {
            if let Some(Some(tab)) = s.tabs.get_mut(s.current) {
                tab.description.tick(cx);
            }
            if s.save_message.is_some() {
                if s.save_message_time > 140 {
                    s.save_message = None;
                    s.save_message_time = 0;
                } else {
                    s.save_message_time += 1;
                }
            }
        });
    }

    /// Draws the whole screen, and lays it out again when the window's size changed. `a` is the
    /// ticks since the last frame.
    pub fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2], a: f32, in_world: bool) {
        let [w, h] = draw.size();
        let (width, height) = (w as i32, h as i32);
        if !self.initialized || self.info.width != width || self.info.height != height || self.in_world != in_world {
            let top = self.overrides.tab_area_top();
            self.info = ScreenInfo { width, height, tab_area: Dim::new(0, top, width, height - top) };
            self.in_world = in_world;
            self.with_cx(host, |s, cx| s.init(cx));
        }
        let tooltip = Cell::new(None);
        self.with_cx(host, |s, cx| {
            let (mx, my) = (mouse[0] as i32, mouse[1] as i32);
            let moved = std::mem::replace(&mut s.mouse, (mx, my)) != (mx, my);
            s.update_buttons(cx);
            let mut g = Gfx { cx, draw, mouse_x: mx, mouse_y: my, a, tooltip: &tooltip };
            if s.hidden {
                s.undo.active = true;
                s.undo.focused = true;
                s.undo.render(&mut g);
                return;
            }
            let popup = s.popup_open();
            if popup && let Some(owner) = s.popup_owner() {
                if moved {
                    owner.popup_mouse_moved(cx, mouse[0] as f64, mouse[1] as f64);
                }
                owner.popup_before(&mut g);
                (g.mouse_x, g.mouse_y) = (-1, -1);
            }
            s.render_screen(&mut g);
            if popup {
                (g.mouse_x, g.mouse_y) = (mx, my);
                if let Some(owner) = s.popup_owner() {
                    owner.popup_render(&mut g);
                }
            }
        });
        if let Some(text) = tooltip.take() {
            // Tooltip.create: wrapped at 170, no tooltip for empty text.
            let lines = host.text_split(&text, 170).unwrap_or_default();
            if !lines.is_empty() && host.text_string(&text).is_ok_and(|t| !t.is_empty()) {
                let _ = draw.gui_tooltip(&lines, mouse);
            }
        }
    }
    fn render_screen(&mut self, g: &mut Gfx) {
        let cx = g.cx;
        if !cx.overrides.draw_background(g) {
            let whole = [0.0, 0.0, cx.screen.width as f32, cx.screen.height as f32];
            g.draw.blur_behind();
            g.draw.draw_menu_background(whole, cx.in_world);
            if self.tabs[self.current].is_some() {
                render_tab_background(g);
            }
        }
        cx.overrides.before_nav_bar(g);
        self.update_tab_names();
        let current = self.current;
        if let Some(bar) = &mut self.bar {
            bar.render(g, current);
        }
        let Some(tab) = &mut self.tabs[current] else { return };
        tab.list.render(g, &mut tab.description);
        self.save.render(g);
        self.cancel.render(g);
        self.undo.render(g);
        let _ = self.search.draw(g.draw, cx.host, [g.mouse_x as f32, g.mouse_y as f32]);
        if let Some(field) = self.search.text_field(self.search_id) {
            let rect = field.rect.map(|v| v as i32);
            if field.value().is_empty() {
                let hint = tr("gui.recipebook.search_hint");
                g.text(&hint, rect[0] + 4, rect[1] + (rect[3] - 8) / 2, 0x70_7070);
            }
        }
        tab.description.render(g);
    }
    /// `CategoryTab.getTabTitle`: struck out while nothing in the tab matches the search.
    fn update_tab_names(&mut self) {
        let Some(bar) = &mut self.bar else { return };
        for ((shown, tab), category) in bar.tabs.iter_mut().zip(&self.tabs).zip(&self.config.categories) {
            let name = category.name.clone();
            shown.title = match tab {
                Some(tab) if !tab.list.has_search() => styled(colored(name, "dark_gray"), |s| s.strikethrough = Some(true)),
                _ => name,
            };
        }
    }

    fn popup_owner(&mut self) -> Option<&mut Box<dyn crate::controllers::Widget>> {
        self.tabs.get_mut(self.current)?.as_mut()?.list.popup_owner()
    }
    fn popup_open(&mut self) -> bool {
        self.popup_owner().is_some()
    }
    fn button(&mut self, focus: Focus) -> Option<&mut Button> {
        match focus {
            Focus::Save => Some(&mut self.save),
            Focus::Cancel => Some(&mut self.cancel),
            Focus::Undo => Some(&mut self.undo),
            _ => None,
        }
    }
    fn set_focus(&mut self, cx: &Cx, focus: Focus) {
        if self.focus != focus {
            match self.focus {
                Focus::List => {
                    if let Some(Some(tab)) = self.tabs.get_mut(self.current) {
                        tab.list.clear_focus(cx);
                    }
                }
                Focus::NavBar => {
                    if let Some(bar) = &mut self.bar {
                        bar.focused = None;
                    }
                }
                Focus::Search => self.search.set_focus(cx.host, None),
                old => {
                    if let Some(b) = self.button(old) {
                        b.focused = false;
                    }
                }
            }
            self.focus = focus;
        }
        match focus {
            Focus::Search => self.search.set_focus(cx.host, Some(self.search_id)),
            Focus::NavBar => {
                if let Some(bar) = &mut self.bar {
                    bar.focused = Some(self.current);
                }
            }
            _ => {
                if let Some(b) = self.button(focus) {
                    b.focused = true;
                }
            }
        }
        if !matches!(focus, Focus::None | Focus::Search) {
            self.preferred = None;
        }
    }
    fn select_tab(&mut self, cx: &Cx, tab: usize, click_sound: bool) {
        if tab != self.current {
            if click_sound {
                cx.play_down_sound();
            }
            if let Some(Some(old)) = self.tabs.get_mut(self.current) {
                old.list.clear_focus(cx);
            }
            if let Some(open) = self.config.categories.get(tab).and_then(|c: &ConfigCategory| c.placeholder.clone()) {
                open();
                return;
            }
            self.current = tab;
        }
        if let Some(bar) = &mut self.bar {
            bar.ensure_visible(cx, tab);
        }
    }
    fn press(&mut self, cx: &Cx, focus: Focus) {
        match focus {
            Focus::Save => self.finish_or_save(),
            Focus::Cancel => self.cancel_or_reset(),
            Focus::Undo => match cx.overrides.hide_show() {
                Some((hide, show)) => {
                    self.hidden = !self.hidden;
                    if self.hidden {
                        self.undo.message = show;
                    } else {
                        self.undo.message = hide;
                        self.undo.focused = false;
                        cx.request(ScreenRequest::Rebuild);
                    }
                }
                None => self.undo_changes(),
            },
            _ => {}
        }
    }

    pub fn mouse_clicked(&mut self, host: &dyn ClientHost, e: &MouseEvent) {
        if !self.initialized {
            return;
        }
        self.with_cx(host, |s, cx| {
            s.update_buttons(cx);
            if s.hidden {
                s.undo.active = true;
                if s.undo.mouse_clicked(cx, e) {
                    s.press(cx, Focus::Undo);
                }
                return;
            }
            if let Some(owner) = s.popup_owner() {
                if owner.popup_is_mouse_over(e.x, e.y) {
                    owner.popup_mouse_clicked(cx, e);
                    s.dragging = e.button == MOUSE_LEFT;
                } else {
                    owner.popup_close(cx);
                }
                return;
            }
            s.screen_mouse_clicked(cx, e);
        });
    }
    fn screen_mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) {
        if let Some(bar) = &self.bar
            && bar.is_mouse_over(e.y)
        {
            if e.button == MOUSE_LEFT
                && let Some(tab) = bar.tab_at(e.x, e.y)
            {
                self.select_tab(cx, tab, true);
                self.set_focus(cx, Focus::NavBar);
            }
            self.dragging = true;
            return;
        }
        let Some(Some(tab)) = self.tabs.get_mut(self.current) else { return };
        if tab.list.dim.contains(e.x, e.y) {
            if tab.list.mouse_clicked(cx, e, &mut tab.description) {
                self.set_focus(cx, Focus::List);
            }
            self.dragging = true;
            return;
        }
        for focus in [Focus::Save, Focus::Cancel, Focus::Undo] {
            if self.button(focus).is_some_and(|b| b.is_mouse_over(e.x, e.y)) {
                if self.button(focus).is_some_and(|b| b.mouse_clicked(cx, e)) {
                    self.set_focus(cx, focus);
                    self.dragging = true;
                    self.press(cx, focus);
                }
                return;
            }
        }
        let over_search = self.search.text_field(self.search_id).is_some_and(|f| {
            let [x, y, w, h] = f.rect.map(|v| v as i32);
            Dim::new(x, y, w, h).contains(e.x, e.y)
        });
        if over_search && e.button == MOUSE_LEFT {
            self.set_focus(cx, Focus::Search);
            self.search.mouse_pressed(cx.host, [e.x as f32, e.y as f32], 0, e.modifiers);
            self.dragging = true;
        }
    }
    pub fn mouse_released(&mut self, host: &dyn ClientHost, e: &MouseEvent) {
        if !self.initialized {
            return;
        }
        self.with_cx(host, |s, cx| {
            let dragging = std::mem::take(&mut s.dragging);
            if let Some(owner) = s.popup_owner() {
                owner.popup_mouse_released(cx, e);
                return;
            }
            s.search.mouse_released(e.button as i32);
            if dragging && let Some(Some(tab)) = s.tabs.get_mut(s.current) {
                tab.list.mouse_released(cx, e);
            }
        });
    }
    pub fn mouse_dragged(&mut self, host: &dyn ClientHost, e: &MouseEvent) {
        if !self.initialized || !self.dragging || !matches!(e.button, MOUSE_LEFT | MOUSE_RIGHT) {
            return;
        }
        self.with_cx(host, |s, cx| {
            if let Some(owner) = s.popup_owner() {
                owner.popup_mouse_dragged(cx, e);
                return;
            }
            match s.focus {
                Focus::List => {
                    if let Some(Some(tab)) = s.tabs.get_mut(s.current) {
                        tab.list.mouse_dragged(cx, e);
                    }
                }
                Focus::Search => {
                    s.search.mouse_dragged(cx.host, [e.x as f32, e.y as f32], e.button as i32);
                }
                _ => {}
            }
        });
    }
    pub fn mouse_scrolled(&mut self, host: &dyn ClientHost, x: f64, y: f64, horizontal: f64, vertical: f64) {
        if !self.initialized || self.hidden {
            return;
        }
        self.with_cx(host, |s, cx| {
            if s.popup_owner().is_some_and(|owner| owner.popup_mouse_scrolled(cx, x, y, vertical)) {
                return;
            }
            if let Some(bar) = &mut s.bar
                && bar.is_mouse_over(y)
            {
                bar.mouse_scrolled(cx, horizontal, vertical);
                return;
            }
            let Some(Some(tab)) = s.tabs.get_mut(s.current) else { return };
            if tab.list.dim.contains(x, y) {
                tab.list.mouse_scrolled(cx, x, y, vertical);
            } else {
                tab.description.mouse_scrolled(cx, x, y, vertical);
            }
        });
    }
    /// Every key the screen gets, Escape too.
    pub fn key_pressed(&mut self, host: &dyn ClientHost, key: &str, modifiers: u32) {
        if !self.initialized {
            return;
        }
        let e = KeyEvent { key, modifiers };
        self.with_cx(host, |s, cx| {
            s.update_buttons(cx);
            if s.hidden {
                s.undo.active = true;
                if s.undo.key_pressed(cx, &e) {
                    s.press(cx, Focus::Undo);
                }
                return;
            }
            if let Some(owner) = s.popup_owner() {
                owner.popup_key_pressed(cx, &e);
                return;
            }
            if e.name() == "escape" && s.should_close_on_esc() {
                s.on_close();
                return;
            }
            if !s.focused_key_pressed(cx, &e) {
                match e.name() {
                    "tab" => s.focus_tab(cx, !e.has_shift_down()),
                    "up" | "down" | "left" | "right" => s.focus_arrow(cx, e.name()),
                    _ => {}
                }
            }
        });
    }
    fn focused_key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        match self.focus {
            Focus::None => false,
            Focus::NavBar => {
                let target = self.bar.as_ref().and_then(|bar| bar.key_target(e, self.current));
                if let Some(tab) = target {
                    self.select_tab(cx, tab, true);
                    self.set_focus(cx, Focus::NavBar);
                }
                target.is_some()
            }
            Focus::List => {
                let tab = self.tabs.get_mut(self.current).and_then(Option::as_mut);
                tab.is_some_and(|tab| tab.list.key_pressed(cx, e))
            }
            Focus::Search => {
                if e.name() == "tab" {
                    return false;
                }
                let before = self.query();
                let handled = self.search.key_pressed(cx.host, e.key, e.modifiers).handled();
                self.search_changed(cx, &before);
                handled
            }
            focus => {
                let pressed = self.button(focus).is_some_and(|b| b.key_pressed(cx, e));
                if pressed {
                    self.press(cx, focus);
                }
                pressed
            }
        }
    }
    pub fn char_typed(&mut self, host: &dyn ClientHost, c: char) {
        if !self.initialized || self.hidden {
            return;
        }
        self.with_cx(host, |s, cx| {
            if let Some(owner) = s.popup_owner() {
                owner.popup_char_typed(cx, c);
                return;
            }
            match s.focus {
                Focus::List => {
                    if let Some(Some(tab)) = s.tabs.get_mut(s.current) {
                        tab.list.char_typed(cx, c);
                    }
                }
                Focus::Search => {
                    let before = s.query();
                    s.search.char_typed(cx.host, c);
                    s.search_changed(cx, &before);
                }
                _ => {}
            }
        });
    }

    fn query(&self) -> String {
        self.search.text_field(self.search_id).map(|f| f.value().to_owned()).unwrap_or_default()
    }
    /// `updateGlobalSearch`: every tab filters, and the first with a match comes to the front if
    /// the open one has none. The tab the search began in comes back once it matches again.
    fn search_changed(&mut self, cx: &Cx, before: &str) {
        let query = self.query();
        if query == before {
            return;
        }
        let preferred = *self.preferred.get_or_insert(self.current);
        for tab in self.tabs.iter_mut().flatten() {
            tab.list.update_search_query(cx, &query);
        }
        let matches = |s: &Self, i: usize| s.tabs[i].as_ref().is_some_and(|t| t.list.has_search());
        let next = std::iter::once(preferred).chain(0..self.tabs.len()).find(|&i| matches(self, i));
        if let Some(next) = next
            && next != self.current
            && (next == preferred || !matches(self, self.current))
        {
            self.select_tab(cx, next, false);
            self.set_focus(cx, Focus::Search);
        }
    }

    fn can_focus(&mut self, focus: Focus) -> bool {
        match self.button(focus) {
            Some(b) => b.active,
            None => true,
        }
    }
    /// Tab and Shift+Tab through the tab bar, the list, the buttons and the search field, round
    /// and round.
    fn focus_tab(&mut self, cx: &Cx, forward: bool) {
        let mut order = [Focus::NavBar, Focus::List, Focus::Save, Focus::Cancel, Focus::Undo, Focus::Search];
        if !forward {
            order.reverse();
        }
        let start = order.iter().position(|&f| f == self.focus);
        for step in 0..=order.len() {
            let at = match start {
                Some(i) => (i + step) % order.len(),
                None => step % order.len(),
            };
            let focus = order[at];
            if focus == Focus::List {
                let next = match self.tabs.get_mut(self.current).and_then(Option::as_mut) {
                    Some(tab) => tab.list.focus_next(cx, forward, &mut tab.description),
                    None => false,
                };
                if next {
                    self.set_focus(cx, Focus::List);
                    return;
                }
                if step == 0 && start.is_some() {
                    self.set_focus(cx, Focus::None);
                }
            } else if (step > 0 || start.is_none()) && self.can_focus(focus) {
                self.set_focus(cx, focus);
                return;
            }
        }
    }
    /// The arrow keys between the parts of the screen, by where they stand.
    fn focus_arrow(&mut self, cx: &Cx, key: &str) {
        if self.focus == Focus::List || (self.focus == Focus::NavBar && key == "down") || (self.focus == Focus::Search && key == "left") {
            let key = if self.focus == Focus::List { key } else { "down" };
            if let Some(Some(tab)) = self.tabs.get_mut(self.current)
                && tab.list.focus_arrow(cx, key, &mut tab.description)
            {
                self.set_focus(cx, Focus::List);
                return;
            }
        }
        let targets: &[Focus] = match (self.focus, key) {
            (Focus::None, _) => &[Focus::NavBar],
            (Focus::List, "right") => &[Focus::Search],
            (Focus::List | Focus::Search, "up") => &[Focus::NavBar],
            (Focus::Search, "down") => &[Focus::Cancel, Focus::Undo, Focus::Save],
            (Focus::Cancel, "right") => &[Focus::Undo],
            (Focus::Undo, "left") => &[Focus::Cancel],
            (Focus::Cancel | Focus::Undo, "up") => &[Focus::Search],
            (Focus::Cancel | Focus::Undo, "down") => &[Focus::Save],
            (Focus::Save, "up") => &[Focus::Cancel, Focus::Undo, Focus::Search],
            _ => &[],
        };
        for &focus in targets {
            if self.can_focus(focus) {
                self.set_focus(cx, focus);
                return;
            }
        }
    }
}

/// `CategoryTab.renderBackground`: the right pane's darker background and its edges.
fn render_tab_background(g: &mut Gfx) {
    let (area, width) = (g.cx.screen.tab_area, g.cx.screen.width);
    let pane = Dim::new(width / 3 * 2, area.y + 1, width / 3, area.height);
    let uv = [(pane.x_limit() + 2) as f32, (pane.y_limit() + 2) as f32];
    g.blit("gui/menu_list_background", pane.x, pane.y, uv, pane.width + 2, pane.height + 2, [32, 32], WHITE);
    g.blit("gui/header_separator", pane.x - 1, pane.y - 2, [0.0, 0.0], pane.width + 1, 2, [32, 2], WHITE);
    g.vertical_separator(pane.x, pane.y - 1, pane.height + 1, WHITE);
}
