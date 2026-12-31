//! The screen framework: what `Screen`, `Button` and `EditBox` do for the Java screens.

mod found;
mod hud_position;
mod list;
mod more;
mod panel;
mod picker;
mod setup_screen;
mod target_edit;
mod wishlists;

use mod_api::client::widgets::{Button, Outcome, TextField, WidgetId, Widgets};
use mod_api::{ClientHost, DrawContext, Text};

use crate::access::Access;
use crate::config::Status;
use crate::{Data, Open};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
    AddBook,
    AddItem,
    Wishlists,
    Results,
    Setup,
    Resume,
    NewSession,
    Done,
    MoveHud,
    Edit(usize),
    Remove(usize),
    Previous,
    Next,
    Custom,
    Cancel,
    Choose(usize),
    Finish(Status, bool),
    Keep,
    Continue,
    NextVillager,
    ResetPosition,
    NextPage,
    Smaller,
    Scale,
    Larger,
    Snap,
    Axis,
    Confirm,
    Preview,
    Back,
    Save,
    Import,
    Export,
    Add,
    Duplicate,
    Show,
    Station,
    AddTarget,
    Start,
    MoreSettings,
}

pub(crate) enum Nav {
    Stay,
    Push(Box<dyn View>),
    Pop,
    Replace(Box<dyn View>),
    /// `setScreen(null)`.
    Clear,
}

/// The widgets of one screen.
#[derive(Default)]
pub(crate) struct Ui {
    pub widgets: Widgets,
    actions: Vec<(WidgetId, Action)>,
    fields: Vec<(&'static str, WidgetId)>,
    old: Vec<(&'static str, TextField)>,
    old_focus: Option<&'static str>,
    pub pending: Vec<Action>,
    pub dirty: bool,
    pub size: [f32; 2],
}

pub(crate) fn rect(x: i32, y: i32, w: i32, h: i32) -> [f32; 4] {
    [x as f32, y as f32, w as f32, h as f32]
}

impl Ui {
    pub fn begin(&mut self) {
        let focused = self.widgets.focused();
        self.old_focus = self.fields.iter().find(|(_, id)| Some(*id) == focused).map(|(n, _)| *n);
        self.old = self.fields.iter().filter_map(|(n, id)| self.widgets.text_field(*id).map(|f| (*n, f.clone()))).collect();
        self.widgets = Widgets::new();
        self.actions.clear();
        self.fields.clear();
    }
    pub fn end(&mut self, host: &dyn ClientHost) {
        if let Some(name) = self.old_focus.take()
            && let Some(id) = self.field_id(name)
        {
            self.widgets.set_focus(host, Some(id));
        }
        self.old.clear();
        self.dirty = false;
    }
    pub fn button(&mut self, rect: [f32; 4], label: Text, action: Action, active: bool) -> WidgetId {
        let mut button = Button::new(rect, label);
        button.active = active;
        let id = self.widgets.add_button(button);
        self.actions.push((id, action));
        id
    }
    /// A `villager-reroll.` labelled button.
    pub fn key(&mut self, rect: [f32; 4], key: &str, action: Action, active: bool) -> WidgetId {
        self.button(rect, crate::names::component(key, &[]), action, active)
    }
    /// A text field that keeps what was typed when the screen is laid out again.
    pub fn field(&mut self, name: &'static str, rect: [f32; 4], max: usize, value: &str) -> WidgetId {
        let field = match self.old.iter().find(|(n, _)| *n == name) {
            Some((_, old)) => {
                let mut old = old.clone();
                old.rect = rect;
                old
            }
            None => {
                let mut new = TextField::new(rect, max);
                new.set_value(value);
                new
            }
        };
        let id = self.widgets.add_text_field(field);
        self.fields.push((name, id));
        id
    }
    pub fn field_id(&self, name: &str) -> Option<WidgetId> {
        self.fields.iter().find(|(n, _)| *n == name).map(|(_, id)| *id)
    }
    pub fn value(&self, name: &str) -> Option<String> {
        let id = self.field_id(name)?;
        self.widgets.text_field(id).map(|f| f.value().to_owned())
    }
    pub fn set_value(&mut self, name: &str, value: &str) {
        if let Some(id) = self.field_id(name)
            && let Some(f) = self.widgets.text_field_mut(id)
        {
            f.set_value(value);
        }
    }
    pub fn focused_field(&self) -> Option<&'static str> {
        let focused = self.widgets.focused()?;
        self.fields.iter().find(|(_, id)| *id == focused).map(|(n, _)| *n)
    }
    fn name_of(&self, id: WidgetId) -> Option<&'static str> {
        self.fields.iter().find(|(_, i)| *i == id).map(|(n, _)| *n)
    }
    /// Queues a button's action; returns the field whose text changed.
    fn take(&mut self, outcome: Outcome) -> Option<&'static str> {
        match outcome {
            Outcome::Pressed(id) => {
                if let Some((_, a)) = self.actions.iter().find(|(i, _)| *i == id) {
                    self.pending.push(*a);
                }
                None
            }
            Outcome::Changed(id) => self.name_of(id),
            _ => None,
        }
    }
    /// `EditBox.setHint`.
    pub fn hint(&self, draw: &mut dyn DrawContext, name: &str, hint: &str) {
        let Some(id) = self.field_id(name) else { return };
        let Some(f) = self.widgets.text_field(id) else { return };
        if f.value().is_empty() && self.widgets.focused() != Some(id) {
            let [x, y, w, h] = f.rect;
            let shown = clip(draw, hint, w - 8.0);
            draw.text(&shown, [x + 4.0, y + (h - 8.0) / 2.0], 0xFF70_7070, true);
        }
    }
}

/// `Font.plainSubstrByWidth`.
pub(crate) fn clip_with(width: &dyn Fn(&str) -> f32, s: &str, max: f32) -> String {
    if width(s) <= max {
        return s.to_owned();
    }
    let mut out = String::new();
    for c in s.chars() {
        out.push(c);
        if width(&out) > max {
            out.pop();
            break;
        }
    }
    out
}

pub(crate) fn clip(draw: &dyn DrawContext, s: &str, max: f32) -> String {
    clip_with(&|t| draw.text_width(t), s, max)
}

/// `g.text(font, font.plainSubstrByWidth(s, max), x, y, color)`.
pub(crate) fn text(draw: &mut dyn DrawContext, s: &str, x: i32, y: i32, max: i32, color: u32) {
    let s = clip(draw, s, max as f32);
    draw.text(&s, [x as f32, y as f32], color, true);
}

pub(crate) fn icon(host: &dyn ClientHost, draw: &mut dyn DrawContext, id: &str, x: i32, y: i32) {
    if host.local_player().is_none() {
        return; // `SearchNames.item` answers an empty stack without a level.
    }
    if let Some(key) = mod_api::Identifier::parse(id).ok().and_then(|id| host.item_key(&id)) {
        draw.item(key, [x as f32, y as f32], 16.0);
    }
}

/// `Screen.extractBackground` in a world (and the title's panorama stays behind on the title screen).
pub(crate) fn background(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    let [w, h] = draw.size();
    host.apply_screen_blur();
    draw.draw_menu_background([0.0, 0.0, w, h], host.local_player().is_some());
}

pub(crate) trait View {
    fn ui(&mut self) -> &mut Ui;
    /// `Screen.isPauseScreen`.
    fn pauses(&self) -> bool {
        true
    }
    fn positions_hud(&self) -> bool {
        false
    }
    /// `onClose` saves the config.
    fn saves_on_close(&self) -> bool {
        false
    }
    /// `init`, the part that needs the game.
    fn prepare(&mut self, _data: &mut Data, _game: &mut dyn Access) {}
    /// `init`, the widgets.
    fn layout(&mut self, host: &dyn ClientHost, data: &Data, size: [f32; 2]);
    fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, data: &mut Data, mouse: [f32; 2]);
    fn pressed(&mut self, action: Action, data: &mut Data, game: &mut dyn Access) -> Nav;
    fn changed(&mut self, _field: &'static str, _host: &dyn ClientHost) {}
    fn tick(&mut self, _data: &mut Data, _game: &mut dyn Access) -> Nav {
        Nav::Stay
    }
    /// A click before the widgets hear it.
    fn click(&mut self, _host: &dyn ClientHost, _data: &mut Data, _at: [f32; 2], _button: i32) -> bool {
        false
    }
    /// A click no widget took.
    fn click_outside(&mut self, _host: &dyn ClientHost, _data: &mut Data, _at: [f32; 2], _button: i32) {}
    fn drag(&mut self, _data: &mut Data, _at: [f32; 2], _button: i32) -> bool {
        false
    }
    fn release(&mut self, _button: i32) {}
    fn scroll(&mut self, _by: f32) {}
    /// Inside the click or key press itself: what Horizon only allows there (the clipboard).
    fn input(&mut self, _host: &dyn ClientHost, _data: &mut Data) {}
    /// A YACL screen takes its own input.
    fn yacl(&mut self) -> Option<&mut more::MoreScreen> {
        None
    }
}

fn lay_out(view: &mut dyn View, host: &dyn ClientHost, data: &Data, size: [f32; 2]) {
    if view.ui().dirty || view.ui().size != size {
        view.ui().size = size;
        view.layout(host, data, size);
    }
}

/// Routes one input into a screen's widgets.
fn press(view: &mut dyn View, host: &dyn ClientHost, data: &mut Data, at: [f32; 2], button: i32, modifiers: u32) {
    if view.click(host, data, at, button) {
        return;
    }
    let outcome = view.ui().widgets.mouse_pressed(host, at, button, modifiers);
    if outcome == Outcome::Ignored {
        view.click_outside(host, data, at, button);
    }
    if let Some(field) = view.ui().take(outcome) {
        view.changed(field, host);
    }
    view.input(host, data);
}

fn type_key(view: &mut dyn View, host: &dyn ClientHost, data: &mut Data, key: &str, modifiers: u32) {
    let outcome = view.ui().widgets.key_pressed(host, key, modifiers);
    if let Some(field) = view.ui().take(outcome) {
        view.changed(field, host);
    }
    view.input(host, data);
}

fn type_char(view: &mut dyn View, host: &dyn ClientHost, c: char) {
    let outcome = view.ui().widgets.char_typed(host, c);
    if let Some(field) = view.ui().take(outcome) {
        view.changed(field, host);
    }
}

#[derive(Default)]
pub(crate) struct Stack {
    views: Vec<Box<dyn View>>,
    /// The top view changed and wants `init`.
    prepare: bool,
    /// The stack went from empty to showing: the mod screen has to open.
    new: bool,
    /// `MerchantSearchPanel` of the open merchant screen.
    panel: Option<panel::Panel>,
}

impl Stack {
    pub fn editing_text(&mut self, merchant: bool) -> bool {
        if merchant {
            return self.panel.as_mut().is_some_and(|p| p.open && p.ui().focused_field().is_some());
        }
        self.views.last_mut().is_some_and(|view| {
            if let Some(yacl) = view.yacl() {
                yacl.editing_text()
            } else {
                view.ui().focused_field().is_some()
            }
        })
    }

    pub fn is_empty(&self) -> bool {
        self.views.is_empty()
    }
    pub fn take_new(&mut self) -> bool {
        std::mem::take(&mut self.new)
    }
    pub fn clear(&mut self) {
        self.views.clear();
    }
    pub fn pauses(&self) -> bool {
        self.views.last().is_some_and(|v| v.pauses())
    }
    pub fn positioning_hud(&self) -> bool {
        self.views.last().is_some_and(|v| v.positions_hud())
    }

    pub fn open(&mut self, open: Open) {
        self.new = true;
        self.prepare = true;
        self.views.clear();
        self.views.push(Box::new(list::ListScreen::default()));
        match open {
            Open::List => {}
            Open::Results => self.views.push(Box::new(found::FoundScreen::default())),
            // `SetupScreen(null, ..)`: closing it returns to the game.
            Open::Setup(villager, candidates) => {
                self.views = vec![Box::new(setup_screen::SetupScreen::new(villager, candidates))];
            }
        }
    }

    fn navigate(&mut self, nav: Nav) -> bool {
        match nav {
            Nav::Stay => return false,
            Nav::Push(view) => self.views.push(view),
            Nav::Pop => {
                self.views.pop();
            }
            Nav::Replace(view) => {
                self.views.pop();
                self.views.push(view);
            }
            Nav::Clear => {
                crate::take_opened_from_mods_page();
                self.views.clear();
            }
        }
        self.prepare = true;
        true
    }

    pub fn tick(&mut self, data: &mut Data, game: &mut dyn Access) {
        let Some(view) = self.views.last_mut() else { return };
        let mut nav = Nav::Stay;
        for action in std::mem::take(&mut view.ui().pending) {
            nav = view.pressed(action, data, game);
            if !matches!(nav, Nav::Stay) {
                break;
            }
        }
        if matches!(nav, Nav::Stay) {
            nav = view.tick(data, game);
        }
        self.navigate(nav);
    }

    pub fn prepare(&mut self, data: &mut Data, game: &mut dyn Access) {
        if std::mem::take(&mut self.prepare)
            && let Some(view) = self.views.last_mut()
        {
            view.prepare(data, game);
            view.ui().dirty = true;
        }
    }

    pub fn render(&mut self, data: &mut Data, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
        if self.prepare {
            return; // Laid out once the next tick has run `init`.
        }
        let Some(view) = self.views.last_mut() else { return };
        lay_out(view.as_mut(), host, data, draw.size());
        view.render(host, draw, data, mouse);
    }

    pub fn mouse_pressed(&mut self, mine: bool, host: &dyn ClientHost, data: &mut Data, at: [f32; 2], button: i32, modifiers: u32) -> bool {
        if mine {
            if let Some(view) = self.views.last_mut() {
                if let Some(y) = view.yacl() {
                    y.input(|s| s.mouse_clicked(host, &more::mouse(at, button, modifiers)));
                    return true;
                }
                press(view.as_mut(), host, data, at, button, modifiers);
            }
            return true;
        }
        let Some(panel) = self.panel.as_mut() else { return false };
        if panel.open {
            press(panel, host, data, at, button, modifiers);
            return true;
        }
        // Only the toggle button.
        let outcome = panel.ui().widgets.mouse_pressed(host, at, button, modifiers);
        let taken = outcome != Outcome::Ignored;
        panel.ui().take(outcome);
        taken
    }

    pub fn mouse_released(&mut self, mine: bool, data: &mut Data, host: &dyn ClientHost, at: [f32; 2], button: i32) -> bool {
        let _ = data;
        if mine {
            if let Some(view) = self.views.last_mut() {
                if let Some(y) = view.yacl() {
                    y.input(|s| s.mouse_released(host, &more::mouse(at, button, 0)));
                    return true;
                }
                view.ui().widgets.mouse_released(button);
                view.release(button);
            }
            return true;
        }
        match self.panel.as_mut() {
            Some(panel) if panel.open => {
                panel.ui().widgets.mouse_released(button);
                true
            }
            _ => false,
        }
    }

    pub fn mouse_dragged(&mut self, mine: bool, host: &dyn ClientHost, data: &mut Data, at: [f32; 2], button: i32) -> bool {
        if mine {
            if let Some(view) = self.views.last_mut()
                && let Some(y) = view.yacl()
            {
                y.input(|s| s.mouse_dragged(host, &more::mouse(at, button, 0)));
            } else if let Some(view) = self.views.last_mut()
                && !view.drag(data, at, button)
            {
                view.ui().widgets.mouse_dragged(host, at, button);
            }
            return true;
        }
        match self.panel.as_mut() {
            Some(panel) if panel.open => {
                panel.ui().widgets.mouse_dragged(host, at, button);
                true
            }
            _ => false,
        }
    }

    pub fn scrolled(&mut self, mine: bool, host: &dyn ClientHost, at: [f32; 2], by: f32) -> bool {
        if mine {
            if let Some(view) = self.views.last_mut() {
                if let Some(y) = view.yacl() {
                    y.input(|s| s.mouse_scrolled(host, at[0] as f64, at[1] as f64, 0.0, by as f64));
                    return true;
                }
                view.scroll(by);
            }
            return true;
        }
        self.panel.as_ref().is_some_and(|p| p.open)
    }

    pub fn key_pressed(&mut self, mine: bool, host: &dyn ClientHost, data: &mut Data, key: &str, modifiers: u32) -> bool {
        if mine {
            if let Some(view) = self.views.last_mut()
                && let Some(y) = view.yacl()
            {
                y.input(|s| s.key_pressed(host, key, modifiers));
                if y.closed() {
                    self.navigate(Nav::Pop);
                }
                return !self.views.is_empty();
            }
            if key == "key.keyboard.escape" {
                // `onClose`.
                if let Some(view) = self.views.last() {
                    if view.saves_on_close() {
                        data.effects.push(crate::Effect::Save);
                    }
                    self.navigate(Nav::Pop);
                }
                // Escape with a screen left stays on it; with none left the game closes the mod screen.
                return !self.views.is_empty();
            }
            if let Some(view) = self.views.last_mut() {
                type_key(view.as_mut(), host, data, key, modifiers);
            }
            return true;
        }
        let Some(panel) = self.panel.as_mut().filter(|p| p.open) else { return false };
        if key == "key.keyboard.escape" {
            panel.hide();
        } else {
            type_key(panel, host, data, key, modifiers);
        }
        true
    }

    pub fn char_typed(&mut self, mine: bool, host: &dyn ClientHost, data: &mut Data, c: char) -> bool {
        if mine
            && let Some(view) = self.views.last_mut()
            && let Some(y) = view.yacl()
        {
            y.input(|s| s.char_typed(host, c));
            return true;
        }
        let _ = data;
        if mine {
            if let Some(view) = self.views.last_mut() {
                type_char(view.as_mut(), host, c);
            }
            return true;
        }
        let Some(panel) = self.panel.as_mut().filter(|p| p.open) else { return false };
        type_char(panel, host, c);
        true
    }

    pub fn merchant_opened(&mut self, data: &Data, game: &mut dyn Access) {
        self.panel = panel::Panel::for_merchant(data, game);
    }
    pub fn merchant_closed(&mut self) {
        self.panel = None;
    }
    pub fn panel_tick(&mut self, data: &mut Data, game: &mut dyn Access) {
        let Some(panel) = self.panel.as_mut() else { return };
        for action in std::mem::take(&mut panel.ui().pending) {
            panel.pressed(action, data, game);
        }
        panel.tick(data, game);
    }
    pub fn render_panel(&mut self, data: &Data, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
        if let Some(panel) = self.panel.as_mut() {
            lay_out(panel, host, data, draw.size());
            panel.render_panel(host, draw, mouse);
        }
    }
}
