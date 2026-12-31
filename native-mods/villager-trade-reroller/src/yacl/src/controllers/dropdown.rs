//! `DropdownStringController`, `EnumDropdownController` and `DropdownWidget`; and Better Clouds'
//! `SelectDropdownController`, which chooses an index from a list that can change.

use std::cell::RefCell;
use std::rc::Rc;

use mod_api::Text;

use super::{
    Base, ControllerWidget, StringControllerElement, StringElement, StringSource, WHITE, Widget, X_PADDING, base_widget, string_controls,
};
use crate::api::{Controller, Opt};
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, LINE_HEIGHT, MOUSE_LEFT, MOUSE_RIGHT, MouseEvent, ScreenRequest, colored};

/// `AbstractDropdownController`: values typed or picked by their text.
pub struct DropdownController<T> {
    allowed: Vec<String>,
    allow_empty: bool,
    allow_any: bool,
    to_string: Rc<dyn Fn(&T) -> String>,
    from_string: Rc<dyn Fn(&str) -> Option<T>>,
}

pub type DropdownStringController = DropdownController<String>;

impl DropdownController<String> {
    pub fn create(allowed: impl IntoIterator<Item = String>) -> Self {
        DropdownController {
            allowed: allowed.into_iter().collect(),
            allow_empty: false,
            allow_any: false,
            to_string: Rc::new(String::clone),
            from_string: Rc::new(|s| Some(s.into())),
        }
    }
    pub fn allow_empty_value(mut self, allow: bool) -> Self {
        self.allow_empty = allow;
        self
    }
    pub fn allow_any_value(mut self, allow: bool) -> Self {
        self.allow_any = allow;
        self
    }
}

impl<T: Clone + PartialEq + 'static> DropdownController<T> {
    /// `EnumDropdownController`: `name` is what each value shows as.
    pub fn of_enum(values: impl IntoIterator<Item = T>, name: impl Fn(&T) -> String + 'static) -> Self {
        let values: Vec<T> = values.into_iter().collect();
        let allowed = values.iter().map(&name).collect();
        let name = Rc::new(name);
        let by_name = name.clone();
        DropdownController {
            allowed,
            allow_empty: false,
            allow_any: false,
            to_string: name,
            from_string: Rc::new(move |s| values.iter().find(|v| by_name(v) == s).cloned()),
        }
    }
    fn string(&self, option: &dyn Opt<T>) -> String {
        (self.to_string)(&option.pending_value())
    }
    fn allowed_values(&self, option: &dyn Opt<T>, input: &str) -> Vec<String> {
        let mut values = self.allowed.clone();
        if self.allow_empty && !values.iter().any(String::is_empty) {
            values.push(String::new());
        }
        if self.allow_any && !input.trim().is_empty() && !self.allowed.iter().any(|v| v == input) {
            values.push(input.into());
        }
        let current = self.string(option);
        if self.allow_any && !self.allowed.contains(&current) {
            values.push(current);
        }
        values
    }
    fn is_value_valid(&self, option: &dyn Opt<T>, value: &str) -> bool {
        if value.trim().is_empty() {
            return self.allow_empty;
        }
        self.allow_any || self.allowed_values(option, "").iter().any(|v| v == value)
    }
    /// The values holding `value`, those that start with it first.
    fn matching(&self, option: &dyn Opt<T>, value: &str) -> Vec<String> {
        let lower = value.to_lowercase();
        let mut values = self.allowed_values(option, value);
        values.retain(|v| v.to_lowercase().contains(&lower));
        values.sort_by(|a, b| {
            let (x, y) = (a.to_lowercase().starts_with(&lower), b.to_lowercase().starts_with(&lower));
            y.cmp(&x).then_with(|| a.cmp(b))
        });
        values
    }
}

impl<T: Clone + PartialEq + 'static> Controller<T> for DropdownController<T> {
    fn format(&self, option: &dyn Opt<T>) -> Text {
        Text::literal(self.string(option))
    }
    fn provide_widget(self: Rc<Self>, option: Rc<dyn Opt<T>>, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        let source = DropdownSource { option: option.clone(), control: self.clone() };
        Box::new(DropdownControllerElement {
            field: StringControllerElement::new(cx, option.clone(), Box::new(source), dim, false),
            option,
            control: self,
            matching: Vec::new(),
            popup: None,
        })
    }
}

struct DropdownSource<T> {
    option: Rc<dyn Opt<T>>,
    control: Rc<DropdownController<T>>,
}

impl<T: Clone + PartialEq + 'static> StringSource for DropdownSource<T> {
    fn get_string(&self) -> String {
        self.control.string(&*self.option)
    }
    fn set_from_string(&self, value: &str) {
        if let Some(v) = (self.control.from_string)(value) {
            self.option.request_set(v);
        }
    }
}

const MAX_SHOWN: usize = 7;
const DROPDOWN_PADDING: i32 = 2;

/// `DropdownWidget`'s state.
struct Dropdown {
    dim: Dim,
    first_visible: usize,
    selected: usize,
}

struct DropdownControllerElement<T> {
    field: StringControllerElement,
    option: Rc<dyn Opt<T>>,
    control: Rc<DropdownController<T>>,
    matching: Vec<String>,
    popup: Option<Dropdown>,
}

impl<T: Clone + PartialEq + 'static> DropdownControllerElement<T> {
    fn compute_matching(&mut self) {
        self.matching = self.control.matching(&*self.option, &self.field.text());
    }
    /// `ensureValidValue`: what is typed becomes the chosen match unless it is a value itself.
    fn ensure_valid_value(&mut self) {
        let text = self.field.text();
        if self.control.is_value_valid(&*self.option, &text) {
            return;
        }
        let selected = self.popup.as_mut().map_or(0, |p| std::mem::take(&mut p.selected));
        let valid = self.control.matching(&*self.option, &text).into_iter().nth(selected);
        self.field.input = valid.unwrap_or_else(|| self.control.string(&*self.option)).chars().collect();
        self.field.caret = self.field.input.len();
        self.compute_matching();
    }
    fn create_dropdown(&mut self, cx: &Cx) {
        self.compute_matching();
        self.popup = Some(Dropdown { dim: Dim::default(), first_visible: 0, selected: 0 });
        self.place_dropdown(cx);
    }
    fn remove_dropdown(&mut self) {
        self.ensure_valid_value();
        self.popup = None;
    }
    fn place_dropdown(&mut self, cx: &Cx) {
        let d = self.field.base.dim;
        let height = d.height * self.matching.len().min(MAX_SHOWN) as i32;
        let mut y = d.y - height - DROPDOWN_PADDING;
        if y < cx.screen.tab_area.y {
            y = d.y_limit() + DROPDOWN_PADDING;
        }
        if let Some(p) = &mut self.popup {
            p.dim = Dim::new(d.x, y, d.width, height);
        }
    }
    fn select_entry(&mut self, next: bool) {
        let len = self.matching.len();
        let Some(p) = &mut self.popup else { return };
        if len == 0 {
            return;
        }
        p.selected = if next { (p.selected + 1) % len } else { (p.selected.min(len - 1) + len - 1) % len };
        let shown = p.selected as i32 - p.first_visible as i32;
        let half = (MAX_SHOWN / 2) as i32;
        if if next { shown >= half } else { shown <= half } {
            // centerOnSelectedItem
            let begin = p.selected.saturating_sub(MAX_SHOWN / 2);
            p.first_visible = begin.min(len.saturating_sub(MAX_SHOWN));
        }
    }
}

impl<T: Clone + PartialEq + 'static> ControllerWidget for DropdownControllerElement<T> {
    string_controls!(field);
    fn value_text(&self, _cx: &Cx) -> Text {
        self.field.field_value_text()
    }
    fn value_color(&self) -> u32 {
        if self.field.input_focused && !self.control.is_value_valid(&*self.option, &self.field.text()) {
            return 0xFFF0_6080;
        }
        if self.is_available() { WHITE } else { super::INACTIVE_COLOR }
    }
    fn render_value_text(&mut self, g: &mut Gfx) {
        self.render_field_value(g);
    }
}

impl<T: Clone + PartialEq + 'static> StringElement for DropdownControllerElement<T> {
    fn field(&self) -> &StringControllerElement {
        &self.field
    }
    fn field_mut(&mut self) -> &mut StringControllerElement {
        &mut self.field
    }
    fn unfocus_element(&mut self, _cx: &Cx) {
        if self.popup.is_some() {
            self.remove_dropdown();
        }
        self.field.unfocus_field();
    }
}

impl<T: Clone + PartialEq + 'static> Widget for DropdownControllerElement<T> {
    base_widget!();
    fn set_dimension(&mut self, cx: &Cx, dim: Dim) {
        self.field.sync();
        self.field.set_bounds(cx, dim);
        if self.popup.is_some() {
            self.place_dropdown(cx);
            if dim.y < cx.screen.tab_area.y || dim.y_limit() > cx.screen.tab_area.y_limit() {
                self.remove_dropdown();
            }
        }
    }
    fn render(&mut self, g: &mut Gfx) {
        self.field.sync();
        self.render_control(g);
    }
    fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        if !self.field_mouse_clicked(cx, e) {
            return false;
        }
        if self.popup.is_none() {
            self.create_dropdown(cx);
            self.do_select_all(cx);
        }
        true
    }
    fn key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        if !self.field.input_focused {
            return false;
        }
        if self.popup.is_some() {
            match e.name() {
                "down" => self.select_entry(true),
                "up" => self.select_entry(false),
                "tab" => self.select_entry(!e.has_shift_down()),
                _ => {
                    let handled = self.field_key_pressed(cx, e);
                    self.compute_matching();
                    self.place_dropdown(cx);
                    return handled;
                }
            }
            return true;
        }
        if matches!(e.name(), "enter" | "keypad.enter") {
            self.create_dropdown(cx);
            return true;
        }
        self.field_key_pressed(cx, e)
    }
    fn char_typed(&mut self, cx: &Cx, c: char) -> bool {
        if !self.field.input_focused {
            return false;
        }
        if self.popup.is_none() {
            self.create_dropdown(cx);
        }
        let typed = self.field_char_typed(cx, c);
        self.compute_matching();
        self.place_dropdown(cx);
        typed
    }
    fn set_focused(&mut self, cx: &Cx, focused: bool) {
        if focused {
            self.do_select_all(cx);
            self.field.base.focused = true;
            self.field.input_focused = true;
        } else {
            self.unfocus_element(cx);
        }
    }
    fn unfocus(&mut self, cx: &Cx) {
        self.unfocus_element(cx);
    }

    fn popup_visible(&self) -> bool {
        self.popup.is_some()
    }
    fn popup_render(&mut self, g: &mut Gfx) {
        let Some(p) = &self.popup else { return };
        if self.matching.is_empty() {
            return;
        }
        let (d, entry) = (p.dim, self.field.base.dim.height);
        g.blit("gui/menu_background", d.x, d.y, [0.0, 0.0], d.width, d.height, [32, 32], 0xFF3F_3F3F);
        g.outline(d.x, d.y, d.width, d.height, WHITE);
        let y = d.y + 2 + entry * (p.selected as i32 - p.first_visible as i32);
        g.fill(d.x, y, d.x_limit(), y + entry, 0x7F00_0000);
        g.outline(d.x, y, d.width, entry, WHITE);
        let last = (p.first_visible + MAX_SHOWN).min(self.matching.len());
        for (row, value) in self.matching[p.first_visible.min(last)..last].iter().enumerate() {
            let text = if value.trim().is_empty() {
                colored(Text::translate("yacl.control.text.blank", vec![]), "gray")
            } else {
                Text::literal(g.cx.shorten(value, self.field.base.dim.width - 20, "..."))
            };
            let row_y = d.y + 2 + entry * row as i32;
            let text_y = (row_y as f32 + entry as f32 / 2.0 - LINE_HEIGHT as f32 / 2.0) as i32;
            g.text(&text, d.x_limit() - X_PADDING - g.cx.width(&text), text_y, WHITE);
        }
    }
    fn popup_is_mouse_over(&self, x: f64, y: f64) -> bool {
        self.popup.as_ref().is_some_and(|p| p.dim.is_point_inside(x as i32, y as i32))
    }
    fn popup_mouse_clicked(&mut self, cx: &Cx, _e: &MouseEvent) -> bool {
        self.unfocus_element(cx);
        true
    }
    fn popup_mouse_scrolled(&mut self, _cx: &Cx, x: f64, y: f64, vertical: f64) -> bool {
        if !self.popup_is_mouse_over(x, y) {
            return false;
        }
        let len = self.matching.len();
        if let Some(p) = &mut self.popup {
            if vertical < 0.0 {
                if p.first_visible + 1 + MAX_SHOWN <= len {
                    p.first_visible += 1;
                }
                p.selected = p.selected.max(p.first_visible);
            } else {
                p.first_visible = p.first_visible.saturating_sub(1);
                p.selected = p.selected.min(p.first_visible + MAX_SHOWN - 1);
            }
        }
        true
    }
    fn popup_mouse_moved(&mut self, _cx: &Cx, x: f64, y: f64) {
        if !self.popup_is_mouse_over(x, y) {
            return;
        }
        let (entry, len) = (self.field.base.dim.height, self.matching.len());
        if let Some(p) = &mut self.popup {
            let index = ((y - p.dim.y as f64) / entry as f64) as usize;
            p.selected = (p.first_visible + index).min(len.saturating_sub(1));
        }
    }
    fn popup_close(&mut self, _cx: &Cx) {
        self.remove_dropdown();
    }
}

/// `SelectDropdownController`. Keep a clone of the `Rc` to call [`Self::update_values`].
pub struct SelectDropdownController {
    values: Rc<dyn Fn() -> Vec<Text>>,
    formatted: RefCell<Vec<Text>>,
}

impl SelectDropdownController {
    /// `values` makes the text of every choice, in order.
    pub fn create(values: impl Fn() -> Vec<Text> + 'static) -> Rc<Self> {
        let formatted = RefCell::new(values());
        Rc::new(SelectDropdownController { values: Rc::new(values), formatted })
    }
    /// `updateValues`: reads the list again, and chooses the first value if the chosen is gone.
    pub fn update_values(&self, option: &dyn Opt<i32>) {
        let values = (self.values)();
        let count = values.len() as i32;
        *self.formatted.borrow_mut() = values;
        if count > 0 && !(0..count).contains(&option.pending_value()) {
            option.request_set(0);
        }
    }
    fn at(&self, index: i32) -> Text {
        usize::try_from(index).ok().and_then(|i| self.formatted.borrow().get(i).cloned()).unwrap_or_else(|| Text::literal("Invalid"))
    }
    fn count(&self) -> i32 {
        self.formatted.borrow().len() as i32
    }
    fn cycle(&self, option: &dyn Opt<i32>, direction: i32) {
        let count = self.count();
        if count > 0 {
            option.request_set((option.pending_value().clamp(0, count - 1) + direction + count) % count);
        }
    }
}

impl Controller<i32> for SelectDropdownController {
    fn format(&self, option: &dyn Opt<i32>) -> Text {
        self.at(option.pending_value())
    }
    fn provide_widget(self: Rc<Self>, option: Rc<dyn Opt<i32>>, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        Box::new(SelectDropdownElement { base: Base::new(cx, option.clone(), dim), option, control: self, popup: None })
    }
}

struct SelectDropdownElement {
    base: Base,
    option: Rc<dyn Opt<i32>>,
    control: Rc<SelectDropdownController>,
    popup: Option<SelectPopup>,
}

struct SelectPopup {
    dim: Dim,
    first_visible: i32,
}

const MAX_VISIBLE: i32 = 7;
const ITEM_HEIGHT: i32 = LINE_HEIGHT + 4;

impl SelectDropdownElement {
    fn toggle_popup(&mut self, cx: &Cx) {
        if self.popup.is_some() {
            self.close(cx);
        } else if self.control.count() > 0 {
            let d = self.base.dim;
            let height = self.control.count().clamp(1, MAX_VISIBLE) * ITEM_HEIGHT + 2;
            let mut y = d.y_limit() + 1;
            if y + height > cx.screen.height {
                y = d.y - height - 1;
            }
            let half = MAX_VISIBLE / 2;
            let selected = self.option.pending_value();
            let first = if selected > half { (selected - half).min(self.control.count() - MAX_VISIBLE).max(0) } else { 0 };
            self.popup = Some(SelectPopup { dim: Dim::new(d.x, y.max(0), d.width, height), first_visible: first });
        }
    }
    /// `SelectDropdownPopup.close`: `setScreen(screen)` makes the screen build itself again.
    fn close(&mut self, cx: &Cx) {
        if self.popup.take().is_some() {
            cx.request(ScreenRequest::Rebuild);
        }
    }
}

impl ControllerWidget for SelectDropdownElement {
    fn base(&self) -> &Base {
        &self.base
    }
    fn base_mut(&mut self) -> &mut Base {
        &mut self.base
    }
    fn value_text(&self, cx: &Cx) -> Text {
        let max = (self.base.dim.width - self.control_width(cx) - X_PADDING).max(0);
        cx.shorten_text(&self.control.format(&*self.option), max)
    }
    /// The name's width, as the Java class has it.
    fn unhovered_control_width(&self, cx: &Cx) -> i32 {
        cx.width(&self.shown_name())
    }
}

impl Widget for SelectDropdownElement {
    base_widget!();
    fn set_dimension(&mut self, _cx: &Cx, dim: Dim) {
        self.base.dim = dim;
    }
    fn render(&mut self, g: &mut Gfx) {
        self.render_control(g);
    }
    fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        if !self.is_mouse_over(e.x, e.y) || !self.is_available() {
            return false;
        }
        match e.button {
            MOUSE_LEFT => self.toggle_popup(cx),
            MOUSE_RIGHT => self.control.cycle(&*self.option, 1),
            _ => return false,
        }
        cx.play_down_sound();
        true
    }
    fn key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        if !self.base.focused {
            return false;
        }
        match e.name() {
            "left" => self.control.cycle(&*self.option, -1),
            "right" => self.control.cycle(&*self.option, 1),
            _ if e.is_selection() => self.toggle_popup(cx),
            _ => return false,
        }
        true
    }
    fn set_focused(&mut self, _cx: &Cx, focused: bool) {
        self.base.focused = focused;
    }
    fn unfocus(&mut self, cx: &Cx) {
        self.base.focused = false;
        self.close(cx);
    }

    fn popup_visible(&self) -> bool {
        self.popup.is_some()
    }
    fn popup_render(&mut self, g: &mut Gfx) {
        let Some(p) = &self.popup else { return };
        let d = p.dim;
        g.fill(d.x, d.y, d.x_limit(), d.y_limit(), 0xFF20_2020);
        g.outline(d.x, d.y, d.width, d.height, 0xFFAA_AAAA);
        let selected = self.option.pending_value();
        for i in 0..self.control.count().min(MAX_VISIBLE) {
            let index = p.first_visible + i;
            if index >= self.control.count() {
                break;
            }
            let y = d.y + 1 + i * ITEM_HEIGHT;
            let hovered = g.mouse_x >= d.x && g.mouse_x <= d.x_limit() && g.mouse_y >= y && g.mouse_y < y + ITEM_HEIGHT;
            if index == selected || hovered {
                let color = if index == selected { 0xFF40_4040 } else { 0xFF30_3030 };
                g.fill(d.x + 1, y, d.x_limit() - 1, y + ITEM_HEIGHT, color);
            }
            let text = g.cx.shorten_text(&self.control.at(index), (d.width - 8).max(0));
            g.text(&text, d.x_limit() - g.cx.width(&text) - 4, y + (ITEM_HEIGHT - LINE_HEIGHT) / 2, WHITE);
        }
    }
    fn popup_is_mouse_over(&self, x: f64, y: f64) -> bool {
        self.popup.as_ref().is_some_and(|p| p.dim.is_point_inside(x as i32, y as i32))
    }
    fn popup_mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        if e.button != MOUSE_LEFT {
            return false;
        }
        if let Some(p) = &self.popup {
            let index = (e.y as i32 - (p.dim.y + 1)) / ITEM_HEIGHT + p.first_visible;
            if (0..self.control.count()).contains(&index) {
                self.option.request_set(index);
                cx.play_down_sound();
            }
        }
        self.close(cx);
        true
    }
    fn popup_mouse_scrolled(&mut self, _cx: &Cx, x: f64, y: f64, vertical: f64) -> bool {
        if !self.popup_is_mouse_over(x, y) {
            return false;
        }
        let max = (self.control.count() - MAX_VISIBLE).max(0);
        if let Some(p) = &mut self.popup {
            p.first_visible = (p.first_visible - vertical.partial_cmp(&0.0).map_or(0, |o| o as i32)).clamp(0, max);
        }
        vertical != 0.0
    }
    /// `PopupControllerScreen.onClose` puts the screen back itself, so it is not built again.
    fn popup_close(&mut self, _cx: &Cx) {
        self.popup = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::YaclOption;

    fn names(c: &DropdownStringController, input: &str) -> Vec<String> {
        let o = YaclOption::create_builder()
            .binding(String::from("beta"), || "beta".into(), |_| {})
            .controller(super::super::StringController)
            .build();
        c.matching(&*o, input)
    }

    #[test]
    fn matches_start_first() {
        let c = DropdownStringController::create(["alphabet", "beta", "bet"].map(String::from));
        assert_eq!(names(&c, "be"), ["bet", "beta", "alphabet"]);
        let any = DropdownStringController::create([]).allow_any_value(true);
        assert_eq!(names(&any, "b"), ["b", "beta"]);
    }
}
