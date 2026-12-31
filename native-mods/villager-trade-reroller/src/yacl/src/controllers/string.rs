//! `StringController` and `StringControllerElement`.

use std::rc::Rc;

use mod_api::Text;

use super::{Base, ControllerWidget, WHITE, Widget, X_PADDING, base_widget};
use crate::api::{AnyOption, Controller, Opt};
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, LINE_HEIGHT, MouseEvent, colored};

/// `IStringController`: a value shown and typed as text.
pub trait StringSource {
    fn get_string(&self) -> String;
    fn set_from_string(&self, value: &str);
    fn is_input_valid(&self, _input: &str) -> bool {
        true
    }
    fn format_value(&self) -> Text {
        Text::literal(self.get_string())
    }
}

pub struct StringController;

impl StringController {
    pub fn create() -> Self {
        StringController
    }
}

struct PlainString(Rc<dyn Opt<String>>);

impl StringSource for PlainString {
    fn get_string(&self) -> String {
        self.0.pending_value()
    }
    fn set_from_string(&self, value: &str) {
        self.0.request_set(value.into());
    }
}

impl Controller<String> for StringController {
    fn format(&self, option: &dyn Opt<String>) -> Text {
        Text::literal(option.pending_value())
    }
    fn provide_widget(self: Rc<Self>, option: Rc<dyn Opt<String>>, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        Box::new(StringControllerElement::new(cx, option.clone(), Box::new(PlainString(option)), dim, true))
    }
}

/// `StringControllerElement`'s fields. Positions count characters.
pub struct StringControllerElement {
    pub base: Base,
    pub source: Box<dyn StringSource>,
    pub instant_apply: bool,
    pub input: Vec<char>,
    pub bounds: Dim,
    pub input_focused: bool,
    pub caret: usize,
    previous_caret: usize,
    pub selection: i32,
    pub render_offset: i32,
    caret_ticks: f32,
    version: u64,
}

impl StringControllerElement {
    pub fn new(cx: &Cx, option: Rc<dyn AnyOption>, source: Box<dyn StringSource>, dim: Dim, instant_apply: bool) -> Self {
        let mut e = StringControllerElement {
            base: Base::new(cx, option, dim),
            input: source.get_string().chars().collect(),
            source,
            instant_apply,
            bounds: Dim::default(),
            input_focused: false,
            caret: 0,
            previous_caret: 0,
            selection: 0,
            render_offset: 0,
            caret_ticks: 0.0,
            version: 0,
        };
        e.version = e.base.option.state_version();
        e.set_bounds(cx, dim);
        e
    }
    /// The listener that takes the text over from the option when its state changes.
    pub fn sync(&mut self) {
        let version = self.base.option.state_version();
        if version != self.version {
            self.version = version;
            self.input = self.source.get_string().chars().collect();
        }
    }
    pub fn text(&self) -> String {
        self.input.iter().collect()
    }
    pub fn field_value_text(&self) -> Text {
        if !self.input_focused && self.input.is_empty() {
            return colored(Text::literal("Click to type..."), "gray");
        }
        if self.instant_apply || !self.input_focused { self.source.format_value() } else { Text::literal(self.text()) }
    }
    pub fn unshifted_length(&self) -> i32 {
        let w = self.base.dim.width;
        if self.base.name_string.is_empty() { w - X_PADDING * 2 } else { w / 8 * 5 }
    }
    pub fn max_unwrap_length(&self) -> i32 {
        let w = self.base.dim.width;
        if self.base.name_string.is_empty() { w - X_PADDING * 2 } else { w / 2 }
    }
    pub fn set_bounds(&mut self, cx: &Cx, dim: Dim) {
        self.base.dim = dim;
        let width = cx.width(&self.field_value_text()).min(self.unshifted_length()).max(6);
        self.bounds = Dim::new(dim.x_limit() - X_PADDING - width, dim.center_y() - LINE_HEIGHT / 2, width, LINE_HEIGHT);
    }
    pub fn check_render_offset(&mut self, cx: &Cx) {
        let width = cx.str_width(&self.text());
        if width < self.unshifted_length() {
            self.render_offset = 0;
            return;
        }
        let limit = self.base.dim.x_limit() - X_PADDING;
        let caret_x = limit - width + self.width_to(cx, self.caret);
        let min_x = limit - self.unshifted_length();
        if caret_x + self.render_offset < min_x {
            self.render_offset = min_x - caret_x;
        } else if caret_x + self.render_offset > limit {
            self.render_offset = limit - caret_x;
        }
    }
    fn width_to(&self, cx: &Cx, end: usize) -> i32 {
        cx.str_width(&self.input[..end.min(self.input.len())].iter().collect::<String>())
    }
    pub fn selection_start(&self) -> usize {
        (self.caret as i32).min(self.caret as i32 + self.selection).max(0) as usize
    }
    pub fn selection_end(&self) -> usize {
        ((self.caret as i32).max(self.caret as i32 + self.selection).max(0) as usize).min(self.input.len())
    }
    fn find_space_index(&self, reverse: bool) -> usize {
        let mut from = self.caret as i32;
        if reverse {
            if self.caret > 0 {
                from -= 2;
            }
            (0..self.input.len() as i32).rev().find(|&i| i <= from && self.input[i as usize] == ' ').map_or(0, |i| i as usize + 1)
        } else {
            if self.caret < self.input.len() {
                from += 1;
            }
            (from as usize..self.input.len()).find(|&i| self.input[i] == ' ').map_or(self.input.len(), |i| i + 1)
        }
    }
    pub fn update_control(&mut self) {
        self.source.set_from_string(&self.text());
        self.sync();
    }
    /// `super.unfocus()` of the classes that extend this one.
    pub fn unfocus_field(&mut self) {
        self.base.focused = false;
        self.input_focused = false;
        self.render_offset = 0;
        if !self.instant_apply {
            self.update_control();
        }
    }
    pub fn is_hovered_input_field(&self, x: f64, y: f64) -> bool {
        self.bounds.is_point_inside(x as i32, y as i32)
    }
}

/// The methods the colour and dropdown elements override.
pub trait StringElement: ControllerWidget {
    fn field(&self) -> &StringControllerElement;
    fn field_mut(&mut self) -> &mut StringControllerElement;

    /// `modifyInput`: refused, with nothing changed, when the controller says the text is invalid.
    fn modify_input(&mut self, f: &mut dyn FnMut(&mut Vec<char>)) -> bool {
        let field = self.field_mut();
        let mut temp = field.input.clone();
        f(&mut temp);
        if !field.source.is_input_valid(&temp.iter().collect::<String>()) {
            return false;
        }
        field.input = temp;
        if field.instant_apply {
            field.update_control();
        }
        true
    }
    fn write(&mut self, cx: &Cx, string: &str) {
        let new: Vec<char> = string.chars().collect();
        let (start, end) = match self.field().selection {
            0 => (self.field().caret.min(self.field().input.len()), self.field().caret.min(self.field().input.len())),
            _ => (self.field().selection_start(), self.field().selection_end()),
        };
        if self.modify_input(&mut |s| {
            s.splice(start..end, new.iter().copied());
        }) {
            let field = self.field_mut();
            field.caret = start + new.len();
            field.selection = 0;
            field.check_render_offset(cx);
        }
    }
    fn do_backspace(&mut self, cx: &Cx) {
        let caret = self.field().caret;
        if self.field().selection != 0 {
            self.write(cx, "");
        } else if caret > 0
            && self.modify_input(&mut |s| {
                s.remove(caret - 1);
            })
        {
            self.field_mut().caret -= 1;
            self.field_mut().check_render_offset(cx);
        }
    }
    fn do_delete(&mut self, cx: &Cx) {
        let caret = self.field().caret;
        if self.field().selection != 0 {
            self.write(cx, "");
        } else if caret < self.field().input.len() {
            self.modify_input(&mut |s| {
                s.remove(caret);
            });
        }
    }
    fn do_paste(&mut self, cx: &Cx) -> bool {
        let text = cx.host.clipboard_text().unwrap_or_default();
        self.write(cx, &text);
        true
    }
    fn do_copy(&mut self, cx: &Cx) -> bool {
        let field = self.field();
        if field.selection == 0 {
            return false;
        }
        let text: String = field.input[field.selection_start()..field.selection_end()].iter().collect();
        cx.host.set_clipboard_text(&text);
        true
    }
    fn do_cut(&mut self, cx: &Cx) -> bool {
        if self.do_copy(cx) {
            self.write(cx, "");
            return true;
        }
        false
    }
    fn do_select_all(&mut self, cx: &Cx) -> bool {
        let field = self.field_mut();
        field.caret = field.input.len();
        field.check_render_offset(cx);
        field.selection = -(field.caret as i32);
        true
    }
    fn default_caret_pos(&self) -> usize {
        self.field().input.len()
    }
    /// `Widget::unfocus`, by its virtual name.
    fn unfocus_element(&mut self, cx: &Cx);

    fn field_mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        self.field_mut().sync();
        if !(self.is_available() && self.base().dim.is_point_inside(e.x as i32, e.y as i32)) {
            self.unfocus_element(cx);
            return false;
        }
        let default_caret = self.default_caret_pos();
        let field = self.field_mut();
        field.input_focused = true;
        if !field.is_hovered_input_field(e.x, e.y) {
            field.caret = default_caret;
            return true;
        }
        // The caret goes before or after the character, by which half of it was clicked.
        let text_x = e.x as i32 - (field.bounds.x_limit() - cx.width(&field.field_value_text()));
        let mut current = 0;
        for i in 0..field.input.len() {
            let w = cx.str_width(&field.input[i].to_string());
            if current + w / 2 > text_x {
                field.caret = i;
                break;
            } else if i == field.input.len() - 1 {
                field.caret = i + 1;
            }
            current += w;
        }
        field.selection = 0;
        true
    }

    fn field_key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        self.field_mut().sync();
        if !self.field().input_focused {
            return false;
        }
        let (shift, control) = (e.has_shift_down(), e.has_control_down());
        match e.name() {
            "escape" | "enter" => {
                self.unfocus_element(cx);
                return true;
            }
            "left" => {
                let f = self.field_mut();
                if shift {
                    if control {
                        let space = f.find_space_index(true);
                        f.selection += f.caret as i32 - space as i32;
                        f.caret = space;
                    } else if f.caret > 0 {
                        f.caret -= 1;
                        f.selection += 1;
                    }
                } else {
                    if f.caret > 0 {
                        if control {
                            f.caret = f.find_space_index(true);
                        } else if f.selection != 0 {
                            f.caret = (f.caret as i32 + f.selection.min(0)).max(0) as usize;
                        } else {
                            f.caret -= 1;
                        }
                    }
                    f.selection = 0;
                }
                f.check_render_offset(cx);
                return true;
            }
            "right" => {
                let f = self.field_mut();
                if shift {
                    if control {
                        let space = f.find_space_index(false);
                        f.selection -= space as i32 - f.caret as i32;
                        f.caret = space;
                    } else if f.caret < f.input.len() {
                        f.caret += 1;
                        f.selection -= 1;
                    }
                } else {
                    if f.caret < f.input.len() {
                        if control {
                            f.caret = f.find_space_index(false);
                        } else if f.selection != 0 {
                            f.caret = ((f.caret as i32 + f.selection.max(0)) as usize).min(f.input.len());
                        } else {
                            f.caret += 1;
                        }
                    }
                    f.selection = 0;
                }
                f.check_render_offset(cx);
                return true;
            }
            "backspace" => {
                self.do_backspace(cx);
                return true;
            }
            "delete" => {
                self.do_delete(cx);
                return true;
            }
            "end" => {
                let f = self.field_mut();
                f.selection = if shift { f.selection - (f.input.len() as i32 - f.caret as i32) } else { 0 };
                f.caret = f.input.len();
                f.check_render_offset(cx);
                return true;
            }
            "home" => {
                let f = self.field_mut();
                f.selection = if shift { f.selection + f.caret as i32 } else { 0 };
                f.caret = 0;
                f.check_render_offset(cx);
                return true;
            }
            _ => {}
        }
        if e.is_paste() {
            self.do_paste(cx)
        } else if e.is_copy() {
            self.do_copy(cx)
        } else if e.is_cut() {
            self.do_cut(cx)
        } else if e.is_select_all() {
            self.do_select_all(cx)
        } else {
            false
        }
    }

    fn field_char_typed(&mut self, cx: &Cx, c: char) -> bool {
        self.field_mut().sync();
        if !self.field().input_focused {
            return false;
        }
        self.write(cx, &c.to_string());
        true
    }

    fn field_is_hovered(&self) -> bool {
        self.is_available() && (self.base().hovered || self.base().focused) || self.field().input_focused
    }
    fn field_hovered_width(&self, cx: &Cx) -> i32 {
        cx.width(&self.value_text(cx)).min(self.field().unshifted_length())
    }
    fn field_unhovered_width(&self, cx: &Cx) -> i32 {
        let w = self.field_hovered_width(cx);
        if self.is_hovered() { w } else { w.min(self.field().max_unwrap_length()) }
    }

    fn render_field_value(&mut self, g: &mut Gfx) {
        let hovered = self.is_hovered();
        let mut value = self.value_text(g.cx);
        if !hovered {
            value = g.cx.shorten_text(&value, self.field().max_unwrap_length());
        }
        let (text_y, color) = (self.text_y(), self.value_color());
        let limit = self.base().dim.x_limit();
        let b = self.field().bounds;
        let text_x = limit - g.cx.width(&value) + self.field().render_offset - X_PADDING;
        let clipped = g.enable_scissor(b.x, b.y - 2, b.x_limit() + 1, b.y_limit() + 4);
        g.text(&value, text_x, text_y, color);
        if hovered {
            let shown: Vec<char> = g.cx.string(&self.value_text(g.cx)).chars().collect();
            g.fill(b.x, b.y_limit(), b.x_limit(), b.y_limit() + 1, WHITE);
            g.fill(b.x + 1, b.y_limit() + 1, b.x_limit() + 1, b.y_limit() + 2, 0xFF40_4040);
            let focused = self.base().focused;
            let field = self.field_mut();
            if field.input_focused || focused {
                field.caret = field.caret.min(shown.len());
                let to = |n: usize| g.cx.str_width(&shown[..n.min(shown.len())].iter().collect::<String>());
                let caret_x = if shown.is_empty() { b.x + b.width / 2 } else { text_x + to(field.caret) };
                let selection_x = text_x + to((field.caret as i32 + field.selection).max(0) as usize);
                if field.selection != 0 {
                    g.fill(caret_x, b.y - 2, selection_x, b.y_limit() - 1, 0x8030_30FF);
                }
                if field.caret != field.previous_caret {
                    field.previous_caret = field.caret;
                    field.caret_ticks = 0.0;
                }
                field.caret_ticks += g.a;
                if field.caret_ticks % 20.0 <= 10.0 {
                    g.fill(caret_x, b.y - 2, caret_x + 1, b.y_limit() - 1, WHITE);
                }
            }
        }
        if clipped {
            g.disable_scissor();
        }
    }
}

/// The `ControllerWidget` half of a string element whose field is `$self.$field`.
macro_rules! string_controls {
    ($($field:ident)?) => {
        fn base(&self) -> &$crate::controllers::Base {
            &self.$($field.)?base
        }
        fn base_mut(&mut self) -> &mut $crate::controllers::Base {
            &mut self.$($field.)?base
        }
        fn is_hovered(&self) -> bool {
            self.field_is_hovered()
        }
        fn hovered_control_width(&self, cx: &$crate::gfx::Cx) -> i32 {
            self.field_hovered_width(cx)
        }
        fn unhovered_control_width(&self, cx: &$crate::gfx::Cx) -> i32 {
            self.field_unhovered_width(cx)
        }
    };
}
pub(crate) use string_controls;

impl ControllerWidget for StringControllerElement {
    string_controls!();
    fn value_text(&self, _cx: &Cx) -> Text {
        self.field_value_text()
    }
    fn render_value_text(&mut self, g: &mut Gfx) {
        self.render_field_value(g);
    }
}

impl StringElement for StringControllerElement {
    fn field(&self) -> &StringControllerElement {
        self
    }
    fn field_mut(&mut self) -> &mut StringControllerElement {
        self
    }
    fn unfocus_element(&mut self, _cx: &Cx) {
        self.unfocus_field();
    }
}

impl Widget for StringControllerElement {
    fn editing_text(&self) -> bool { self.input_focused }
    base_widget!();
    fn set_dimension(&mut self, cx: &Cx, dim: Dim) {
        self.sync();
        self.set_bounds(cx, dim);
    }
    fn render(&mut self, g: &mut Gfx) {
        self.sync();
        self.render_control(g);
    }
    fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        self.field_mouse_clicked(cx, e)
    }
    fn key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        self.field_key_pressed(cx, e)
    }
    fn char_typed(&mut self, cx: &Cx, c: char) -> bool {
        self.field_char_typed(cx, c)
    }
    fn set_focused(&mut self, _cx: &Cx, focused: bool) {
        self.base.focused = focused;
        self.input_focused = focused;
    }
    fn unfocus(&mut self, cx: &Cx) {
        self.unfocus_element(cx);
    }
}
