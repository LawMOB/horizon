//! `dev.isxander.yacl3.gui.controllers`: each controller and the widget it makes.
//!
//! `ItemController` (a dropdown of items with their icons) is the one Java controller not here:
//! no port has needed it yet.

mod action;
mod color;
mod cycling;
mod dropdown;
mod label;
mod list_entry;
mod number;
mod slider;
mod string;
mod toggle;

pub use action::*;
pub use color::*;
pub use cycling::*;
pub use dropdown::*;
pub use label::*;
pub use list_entry::*;
pub use number::*;
pub use slider::*;
pub use string::*;
pub use toggle::*;

use std::rc::Rc;

use mod_api::Text;

use crate::api::AnyOption;
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, LINE_HEIGHT, MouseEvent, italic};

pub const INACTIVE_COLOR: u32 = 0xFFA0_A0A0;
pub const WHITE: u32 = 0xFFFF_FFFF;

/// `AbstractWidget`, plus the `popup_*` calls that stand for its `ControllerPopupWidget`: a
/// widget keeps its own popup, and the screen draws it on top and sends it the input first
/// (`PopupControllerScreen`).
#[allow(unused_variables)]
pub trait Widget {
    fn editing_text(&self) -> bool { false }
    fn dim(&self) -> Dim;
    fn set_dimension(&mut self, cx: &Cx, dim: Dim);
    fn render(&mut self, g: &mut Gfx);
    fn can_reset(&self) -> bool {
        false
    }
    fn is_mouse_over(&self, x: f64, y: f64) -> bool {
        self.dim().is_point_inside(x as i32, y as i32)
    }
    fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        false
    }
    fn mouse_released(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        false
    }
    fn mouse_dragged(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        false
    }
    fn mouse_scrolled(&mut self, cx: &Cx, x: f64, y: f64, vertical: f64) -> bool {
        false
    }
    fn key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        false
    }
    fn char_typed(&mut self, cx: &Cx, c: char) -> bool {
        false
    }
    fn set_focused(&mut self, cx: &Cx, focused: bool) {}
    fn is_focused(&self) -> bool {
        false
    }
    fn unfocus(&mut self, cx: &Cx) {}
    fn matches_search(&self, cx: &Cx, query: &str) -> bool {
        true
    }
    /// Whether Tab can stop here (`nextFocusPath`).
    fn focusable(&self) -> bool {
        true
    }
    /// Tab onto this widget, or onto its next part. False when there is none.
    fn focus_next(&mut self, cx: &Cx, forward: bool) -> bool {
        if self.is_focused() || !self.focusable() {
            return false;
        }
        self.set_focused(cx, true);
        true
    }
    fn is_label(&self) -> bool {
        false
    }

    fn popup_visible(&self) -> bool {
        false
    }
    /// `ControllerPopupWidget.extractBackground`, before the screen behind is drawn.
    fn popup_before(&mut self, g: &mut Gfx) {}
    fn popup_render(&mut self, g: &mut Gfx) {}
    fn popup_is_mouse_over(&self, x: f64, y: f64) -> bool {
        false
    }
    fn popup_mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        false
    }
    fn popup_mouse_released(&mut self, cx: &Cx, e: &MouseEvent) {}
    fn popup_mouse_dragged(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        false
    }
    fn popup_mouse_scrolled(&mut self, cx: &Cx, x: f64, y: f64, vertical: f64) -> bool {
        false
    }
    fn popup_mouse_moved(&mut self, cx: &Cx, x: f64, y: f64) {}
    fn popup_key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        self.key_pressed(cx, e)
    }
    fn popup_char_typed(&mut self, cx: &Cx, c: char) -> bool {
        self.char_typed(cx, c)
    }
    fn popup_close(&mut self, cx: &Cx) {}
}

/// `AbstractWidget.drawButtonRect`.
pub fn draw_button_rect(g: &mut Gfx, dim: Dim, hovered: bool, enabled: bool) {
    let overrides = g.cx.overrides;
    if overrides.draw_button_rect(g, dim, hovered, enabled) {
        return;
    }
    // GuiUtils.BUTTON_SPRITES.get(enabled, hovered)
    let sprite = match (enabled, hovered) {
        (true, false) => "widget/button",
        (true, true) => "widget/button_highlighted",
        (false, false) => "widget/button_disabled",
        (false, true) => "widget/slider_highlighted",
    };
    g.blit_sprite(sprite, dim.x, dim.y, dim.width, dim.height);
}

/// `ControllerWidget`'s fields.
pub struct Base {
    pub option: Rc<dyn AnyOption>,
    pub dim: Dim,
    pub focused: bool,
    pub hovered: bool,
    /// `optionNameString`: the name, translated and in lower case.
    pub name_string: String,
}

impl Base {
    pub fn new(cx: &Cx, option: Rc<dyn AnyOption>, dim: Dim) -> Self {
        let name_string = cx.string(&option.name()).to_lowercase();
        Base { option, dim, focused: false, hovered: false, name_string }
    }
}

pub const X_PADDING: i32 = 5;
pub const Y_PADDING: i32 = 2;

/// `ControllerWidget`: a name at the left, a value at the right.
pub trait ControllerWidget {
    fn base(&self) -> &Base;
    fn base_mut(&mut self) -> &mut Base;
    fn value_text(&self, cx: &Cx) -> Text;

    fn hovered_control_width(&self, cx: &Cx) -> i32 {
        self.unhovered_control_width(cx)
    }
    fn unhovered_control_width(&self, cx: &Cx) -> i32 {
        cx.width(&self.value_text(cx))
    }
    fn control_width(&self, cx: &Cx) -> i32 {
        if self.is_hovered() { self.hovered_control_width(cx) } else { self.unhovered_control_width(cx) }
    }
    fn is_available(&self) -> bool {
        self.base().option.available()
    }
    fn is_hovered(&self) -> bool {
        self.is_available() && (self.base().hovered || self.base().focused)
    }
    fn value_color(&self) -> u32 {
        if self.is_available() { WHITE } else { INACTIVE_COLOR }
    }
    fn text_y(&self) -> i32 {
        let d = self.base().dim;
        (d.y as f32 + d.height as f32 / 2.0 - LINE_HEIGHT as f32 / 2.0) as i32
    }
    /// The name as shown: in italics while changed.
    fn shown_name(&self) -> Text {
        let option = &self.base().option;
        if option.changed() { italic(option.name()) } else { option.name() }
    }
    fn mouse_over(&self, x: i32, y: i32) -> bool {
        self.base().dim.is_point_inside(x, y)
    }
    fn render_hovered_control(&mut self, _g: &mut Gfx) {}
    fn render_value_text(&mut self, g: &mut Gfx) {
        self.render_value_text_at(g, 0);
    }
    fn render_value_text_at(&mut self, g: &mut Gfx, dx: i32) {
        let text = self.value_text(g.cx);
        let x = self.base().dim.x_limit() - g.cx.width(&text) - X_PADDING + dx;
        g.text(&text, x, self.text_y(), self.value_color());
    }
    fn render_control(&mut self, g: &mut Gfx) {
        let hovered = self.mouse_over(g.mouse_x, g.mouse_y);
        self.base_mut().hovered = hovered;
        let dim = self.base().dim;
        let name = g.cx.shorten_text(&self.shown_name(), dim.width - self.control_width(g.cx) - X_PADDING - 7);
        let (available, focused) = (self.is_available(), self.base().focused);
        draw_button_rect(g, dim, (hovered && available) || focused, available);
        g.text(&name, dim.x + X_PADDING, self.text_y(), self.value_color());
        self.render_value_text(g);
        if self.is_hovered() {
            self.render_hovered_control(g);
        }
    }
}

/// The `Widget` calls that only read or write [`Base`].
macro_rules! base_widget {
    () => {
        fn dim(&self) -> $crate::gfx::Dim {
            $crate::controllers::ControllerWidget::base(self).dim
        }
        fn can_reset(&self) -> bool {
            true
        }
        fn is_focused(&self) -> bool {
            $crate::controllers::ControllerWidget::base(self).focused
        }
        fn focusable(&self) -> bool {
            $crate::controllers::ControllerWidget::is_available(self)
        }
        fn matches_search(&self, _cx: &$crate::gfx::Cx, query: &str) -> bool {
            $crate::controllers::ControllerWidget::base(self).name_string.contains(&query.to_lowercase())
        }
    };
    (simple) => {
        $crate::controllers::base_widget!();
        fn set_dimension(&mut self, _cx: &$crate::gfx::Cx, dim: $crate::gfx::Dim) {
            self.base_mut().dim = dim;
        }
        fn set_focused(&mut self, _cx: &$crate::gfx::Cx, focused: bool) {
            self.base_mut().focused = focused;
        }
        fn unfocus(&mut self, _cx: &$crate::gfx::Cx) {
            self.base_mut().focused = false;
        }
    };
}
pub(crate) use base_widget;
