//! `LabelController`: wrapped text, no name, no value.

use std::rc::Rc;

use mod_api::Text;

use super::{INACTIVE_COLOR, WHITE, Widget};
use crate::api::{Controller, Opt};
use crate::gfx::{Cx, Dim, Gfx, LINE_HEIGHT};

pub struct LabelController;

const X_PADDING: i32 = 4;
const Y_PADDING: i32 = 3;

impl Controller<Text> for LabelController {
    fn format(&self, option: &dyn Opt<Text>) -> Text {
        option.pending_value()
    }
    fn provide_widget(self: Rc<Self>, option: Rc<dyn Opt<Text>>, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        let mut e = LabelControllerElement { option, dim, focused: false, wrapped: Vec::new() };
        e.update_text(cx);
        Box::new(e)
    }
}

struct LabelControllerElement {
    option: Rc<dyn Opt<Text>>,
    dim: Dim,
    focused: bool,
    wrapped: Vec<Text>,
}

impl LabelControllerElement {
    fn update_text(&mut self, cx: &Cx) {
        self.wrapped = cx.split(&self.option.pending_value(), self.dim.width - X_PADDING * 2);
        self.dim.height = self.wrapped.len() as i32 * LINE_HEIGHT + Y_PADDING * 2;
    }
}

impl Widget for LabelControllerElement {
    fn dim(&self) -> Dim {
        self.dim
    }
    fn set_dimension(&mut self, _cx: &Cx, dim: Dim) {
        self.dim = dim;
    }
    fn is_label(&self) -> bool {
        true
    }
    fn render(&mut self, g: &mut Gfx) {
        self.update_text(g.cx);
        let d = self.dim;
        let color = if self.option.available() { WHITE } else { INACTIVE_COLOR };
        for (i, line) in self.wrapped.iter().enumerate() {
            g.text(line, d.x + X_PADDING, d.y + Y_PADDING + i as i32 * LINE_HEIGHT, color);
        }
        if self.focused {
            g.outline(d.x - 1, d.y - 1, d.width + 2, d.height + 2, WHITE);
        }
    }
    fn set_focused(&mut self, _cx: &Cx, focused: bool) {
        self.focused = focused;
    }
    fn is_focused(&self) -> bool {
        self.focused
    }
    fn focusable(&self) -> bool {
        self.option.available()
    }
    fn matches_search(&self, cx: &Cx, query: &str) -> bool {
        cx.string(&self.option.pending_value()).to_lowercase().contains(&query.to_lowercase())
    }
}
