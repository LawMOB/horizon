//! `ActionController`, and Better Clouds' `CustomActionController` (`centered`).

use std::rc::Rc;

use mod_api::Text;

use super::{Base, ControllerWidget, Widget, draw_button_rect};
use crate::api::ButtonOption;
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, MouseEvent};

pub struct ActionController {
    pub text: Text,
    pub centered: bool,
    /// No click sound: the action plays its own (Sounds' preview button).
    pub silent: bool,
}

impl ActionController {
    pub(crate) fn provide(&self, option: Rc<ButtonOption>, dim: Dim) -> Box<dyn Widget> {
        // The name can change (`CustomButtonOption`), so the search reads it each time.
        let base = Base { option: option.clone(), dim, focused: false, hovered: false, name_string: String::new() };
        Box::new(ActionControllerElement { base, option, text: self.text.clone(), centered: self.centered, silent: self.silent })
    }
}

struct ActionControllerElement {
    base: Base,
    option: Rc<ButtonOption>,
    text: Text,
    centered: bool,
    silent: bool,
}

impl ActionControllerElement {
    fn execute_action(&mut self, cx: &Cx) {
        if !self.silent {
            cx.play_down_sound();
        }
        self.option.execute(cx);
    }
}

impl ControllerWidget for ActionControllerElement {
    fn base(&self) -> &Base {
        &self.base
    }
    fn base_mut(&mut self) -> &mut Base {
        &mut self.base
    }
    fn value_text(&self, _cx: &Cx) -> Text {
        if self.centered { Text::literal("") } else { self.text.clone() }
    }
    fn render_value_text(&mut self, g: &mut Gfx) {
        self.render_value_text_at(g, 0);
    }
}

impl Widget for ActionControllerElement {
    fn dim(&self) -> Dim {
        self.base.dim
    }
    fn set_dimension(&mut self, _cx: &Cx, dim: Dim) {
        self.base.dim = dim;
    }
    fn is_focused(&self) -> bool {
        self.base.focused
    }
    fn focusable(&self) -> bool {
        self.is_available()
    }
    fn set_focused(&mut self, _cx: &Cx, focused: bool) {
        self.base.focused = focused;
    }
    fn unfocus(&mut self, _cx: &Cx) {
        self.base.focused = false;
    }
    fn matches_search(&self, cx: &Cx, query: &str) -> bool {
        cx.string(&self.shown_name()).to_lowercase().contains(&query.to_lowercase())
            || (!self.centered && cx.string(&self.text).to_lowercase().contains(query))
    }
    fn render(&mut self, g: &mut Gfx) {
        if !self.centered {
            self.render_control(g);
            return;
        }
        let d = self.base.dim;
        self.base.hovered = self.mouse_over(g.mouse_x, g.mouse_y);
        let name = self.shown_name();
        draw_button_rect(g, d, self.is_hovered(), self.is_available());
        let x = d.x as f32 + d.width as f32 / 2.0 - (g.cx.width(&name) / 2) as f32;
        g.text(&name, x as i32, self.text_y(), self.value_color());
    }
    fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        if self.is_mouse_over(e.x, e.y) && self.is_available() {
            self.execute_action(cx);
            return true;
        }
        false
    }
    fn key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        if !self.base.focused || !e.is_selection() {
            return false;
        }
        self.execute_action(cx);
        true
    }
}
