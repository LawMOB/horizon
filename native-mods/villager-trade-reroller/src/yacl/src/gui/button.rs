//! Vanilla `Button`, with YACL's `TooltipButtonWidget`, `LowProfileButtonWidget` and
//! `ResetButtonWidget`.

use mod_api::Text;

use crate::controllers::{INACTIVE_COLOR, WHITE};
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, MOUSE_LEFT, MouseEvent, NAMESPACE, styled};

/// Pressing answers `true`; the owner then does what the button is for.
pub struct Button {
    pub dim: Dim,
    pub message: Text,
    pub tooltip: Option<Text>,
    pub active: bool,
    pub focused: bool,
    low_profile: bool,
}

impl Button {
    pub fn plain(dim: Dim, message: Text) -> Self {
        Button { dim, message, tooltip: None, active: true, focused: false, low_profile: false }
    }
    /// `LowProfileButtonWidget`: a box only under the mouse or with the focus.
    pub fn low_profile(dim: Dim, message: Text) -> Self {
        Button { low_profile: true, ..Self::plain(dim, message) }
    }
    /// `ResetButtonWidget`.
    pub fn reset(dim: Dim, option_name: Text) -> Self {
        let font = Some(format!("{NAMESPACE}:reset"));
        Button::plain(dim, styled(Text::literal("\u{27F2}"), |s| s.font = font))
            .with_tooltip(Text::translate("yacl.gui.reset_button.tooltip", vec![option_name]))
    }
    pub fn with_tooltip(mut self, tooltip: Text) -> Self {
        self.tooltip = Some(tooltip);
        self
    }
    pub fn is_mouse_over(&self, x: f64, y: f64) -> bool {
        self.active && self.dim.contains(x, y)
    }
    pub fn render(&mut self, g: &mut Gfx) {
        let hovered = g.mouse_over(self.dim);
        let highlighted = hovered || self.focused;
        if self.low_profile {
            if highlighted && self.active {
                g.blit_sprite("widget/button_highlighted", self.dim.x, self.dim.y, self.dim.width, self.dim.height);
            }
            let d = self.dim;
            let color = if self.active { WHITE } else { INACTIVE_COLOR };
            g.scrolling_text(&self.message, d.x + 2, d.x_limit() - 2, d.y, d.y_limit(), color);
        } else {
            let _ = g.draw.widget_button(self.dim.rect(), &self.message, self.active, highlighted && self.active);
        }
        if hovered {
            if let Some(tooltip) = &self.tooltip {
                g.tooltip.set(Some(tooltip.clone()));
            }
        }
    }
    pub fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        if e.button != MOUSE_LEFT || !self.is_mouse_over(e.x, e.y) {
            return false;
        }
        cx.play_down_sound();
        true
    }
    pub fn key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        if !self.active || !e.is_selection() {
            return false;
        }
        cx.play_down_sound();
        true
    }
}
