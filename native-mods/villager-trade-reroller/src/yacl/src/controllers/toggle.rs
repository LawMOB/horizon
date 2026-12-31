//! `BooleanController` and `TickBoxController`.

use std::rc::Rc;

use mod_api::Text;

use super::{Base, ControllerWidget, Widget, X_PADDING, base_widget};
use crate::api::{Controller, Opt};
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, MouseEvent, colored};

type Formatter = Rc<dyn Fn(bool) -> Text>;

pub struct BooleanController {
    formatter: Formatter,
    coloured: bool,
}

fn tr(on: bool, yes: &str, no: &str) -> Text {
    Text::translate(if on { yes } else { no }, vec![])
}

impl BooleanController {
    pub fn create() -> Self {
        BooleanController { formatter: Rc::new(Self::on_off_formatter), coloured: false }
    }
    pub fn on_off_formatter(on: bool) -> Text {
        tr(on, "options.on", "options.off")
    }
    pub fn true_false_formatter(on: bool) -> Text {
        tr(on, "yacl.control.boolean.true", "yacl.control.boolean.false")
    }
    pub fn yes_no_formatter(on: bool) -> Text {
        tr(on, "gui.yes", "gui.no")
    }
    pub fn format_value(mut self, f: impl Fn(bool) -> Text + 'static) -> Self {
        self.formatter = Rc::new(f);
        self
    }
    pub fn coloured(mut self, coloured: bool) -> Self {
        self.coloured = coloured;
        self
    }
}

impl Controller<bool> for BooleanController {
    fn format(&self, option: &dyn Opt<bool>) -> Text {
        (self.formatter)(option.pending_value())
    }
    fn provide_widget(self: Rc<Self>, option: Rc<dyn Opt<bool>>, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        Box::new(BooleanControllerElement { base: Base::new(cx, option.clone(), dim), option, control: self })
    }
}

struct BooleanControllerElement {
    base: Base,
    option: Rc<dyn Opt<bool>>,
    control: Rc<BooleanController>,
}

fn toggle(cx: &Cx, option: &dyn Opt<bool>) {
    option.request_set(!option.pending_value());
    cx.play_down_sound();
}

impl ControllerWidget for BooleanControllerElement {
    fn base(&self) -> &Base {
        &self.base
    }
    fn base_mut(&mut self) -> &mut Base {
        &mut self.base
    }
    fn value_text(&self, _cx: &Cx) -> Text {
        let text = self.control.format(&*self.option);
        if self.control.coloured {
            return colored(text, if self.option.pending_value() { "green" } else { "red" });
        }
        text
    }
    fn render_value_text(&mut self, g: &mut Gfx) {
        self.render_value_text_at(g, 0);
    }
}

impl Widget for BooleanControllerElement {
    base_widget!(simple);
    fn render(&mut self, g: &mut Gfx) {
        self.render_control(g);
    }
    fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        if !self.is_mouse_over(e.x, e.y) || !self.is_available() {
            return false;
        }
        toggle(cx, &*self.option);
        true
    }
    fn key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        if !self.base.focused || !e.is_selection() {
            return false;
        }
        toggle(cx, &*self.option);
        true
    }
}

pub struct TickBoxController;

impl TickBoxController {
    pub fn create() -> Self {
        TickBoxController
    }
}

impl Controller<bool> for TickBoxController {
    fn format(&self, _option: &dyn Opt<bool>) -> Text {
        Text::literal("")
    }
    fn provide_widget(self: Rc<Self>, option: Rc<dyn Opt<bool>>, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        Box::new(TickBoxControllerElement { base: Base::new(cx, option.clone(), dim), option })
    }
}

struct TickBoxControllerElement {
    base: Base,
    option: Rc<dyn Opt<bool>>,
}

/// `AbstractWidget.multiplyColor`.
fn multiply_color(argb: u32, amount: f32) -> u32 {
    let c = |shift: u32| (((argb >> shift & 0xFF) as f32 * amount) as u32) << shift;
    argb & 0xFF00_0000 | c(16) | c(8) | c(0)
}

impl ControllerWidget for TickBoxControllerElement {
    fn base(&self) -> &Base {
        &self.base
    }
    fn base_mut(&mut self) -> &mut Base {
        &mut self.base
    }
    fn value_text(&self, _cx: &Cx) -> Text {
        Text::literal("")
    }
    fn unhovered_control_width(&self, _cx: &Cx) -> i32 {
        10
    }
    fn render_value_text(&mut self, g: &mut Gfx) {
        const SIZE: i32 = 10;
        let d = self.base.dim;
        let (x1, y1) = (d.x_limit() - X_PADDING - SIZE, d.center_y() - SIZE / 2);
        let (x2, y2) = (d.x_limit() - X_PADDING, d.center_y() + SIZE / 2);
        let color = self.value_color();
        let shadow = multiply_color(color, 0.25);
        g.outline(x1 + 1, y1 + 1, x2 - x1, y2 - y1, shadow);
        g.outline(x1, y1, x2 - x1, y2 - y1, color);
        if self.option.pending_value() {
            g.fill(x1 + 3, y1 + 3, x2 - 1, y2 - 1, shadow);
            g.fill(x1 + 2, y1 + 2, x2 - 2, y2 - 2, color);
        }
    }
}

impl Widget for TickBoxControllerElement {
    base_widget!(simple);
    fn render(&mut self, g: &mut Gfx) {
        self.render_control(g);
    }
    fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        if !self.is_mouse_over(e.x, e.y) || !self.is_available() {
            return false;
        }
        toggle(cx, &*self.option);
        true
    }
    fn key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        if !self.base.focused || !e.is_selection() {
            return false;
        }
        toggle(cx, &*self.option);
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shadow_colour() {
        assert_eq!(super::multiply_color(0xFFFF_FFFF, 0.25), 0xFF3F_3F3F);
        assert_eq!(super::multiply_color(0xFFA0_A0A0, 0.25), 0xFF28_2828);
    }
}
