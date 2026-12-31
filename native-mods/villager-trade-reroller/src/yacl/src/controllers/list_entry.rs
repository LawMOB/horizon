//! `ListEntryWidget`: an entry's own widget between its move and remove buttons.

use std::rc::Rc;

use mod_api::Text;

use super::Widget;
use crate::api::AnyListEntry;
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, MouseEvent};
use crate::gui::Button;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Up,
    Down,
    Entry,
    Remove,
}

const PARTS: [Part; 4] = [Part::Up, Part::Down, Part::Entry, Part::Remove];

pub struct ListEntryWidget {
    dim: Dim,
    entry: Rc<dyn AnyListEntry>,
    widget: Box<dyn Widget>,
    remove: Button,
    up: Button,
    down: Button,
    focused: Option<Part>,
    dragging: bool,
    name_string: String,
}

impl ListEntryWidget {
    pub fn new(cx: &Cx, entry: Rc<dyn AnyListEntry>, mut widget: Box<dyn Widget>) -> Self {
        let dim = widget.dim();
        let list = entry.parent_group();
        // -2 to remove the padding
        let last = list.index_of(entry.id()).is_some_and(|i| i + 1 == list.number_of_entries());
        let own = dim.with_height(dim.height.min(20) - if last { 0 } else { 2 });
        widget.set_dimension(cx, dim.moved(40, 0).expanded(-60, 0));
        let button = |x: i32, icon: &str, tooltip: &str| {
            Button::plain(Dim::new(x, dim.y, 20, 20), Text::literal(icon)).with_tooltip(Text::translate(tooltip, vec![]))
        };
        let mut e = ListEntryWidget {
            dim: own,
            name_string: cx.string(&entry.name()).to_lowercase(),
            entry,
            widget,
            remove: button(dim.x_limit() - 20, "\u{274c}", "yacl.list.remove"),
            up: button(dim.x, "\u{2191}", "yacl.list.move_up"),
            down: button(dim.x + 20, "\u{2193}", "yacl.list.move_down"),
            focused: None,
            dragging: false,
        };
        e.update_button_states();
        e
    }
    fn update_button_states(&mut self) {
        let list = self.entry.parent_group();
        let (available, count) = (list.available(), list.number_of_entries());
        let index = list.index_of(self.entry.id());
        self.remove.active = available && count > list.minimum_number_of_entries();
        self.up.active = available && index.is_some_and(|i| i > 0);
        self.down.active = available && index.is_none_or(|i| i + 1 < count);
    }
    fn button(&mut self, part: Part) -> Option<&mut Button> {
        match part {
            Part::Up => Some(&mut self.up),
            Part::Down => Some(&mut self.down),
            Part::Remove => Some(&mut self.remove),
            Part::Entry => None,
        }
    }
    fn press(&mut self, part: Part) {
        let (list, id) = (self.entry.parent_group(), self.entry.id());
        match part {
            Part::Up => list.move_entry(id, -1),
            Part::Down => list.move_entry(id, 1),
            Part::Remove => list.remove_entry(id),
            Part::Entry => {}
        }
        self.update_button_states();
    }
    fn focus_part(&mut self, cx: &Cx, part: Option<Part>) {
        if let Some(old) = self.focused {
            match self.button(old) {
                Some(b) => b.focused = false,
                None => self.widget.set_focused(cx, false),
            }
        }
        self.focused = part;
        if let Some(new) = part {
            match self.button(new) {
                Some(b) => b.focused = true,
                None => self.widget.set_focused(cx, true),
            }
        }
    }
}

impl Widget for ListEntryWidget {
    fn dim(&self) -> Dim {
        self.dim
    }
    fn set_dimension(&mut self, _cx: &Cx, dim: Dim) {
        self.dim = dim;
    }
    fn render(&mut self, g: &mut Gfx) {
        self.update_button_states();
        let y = self.dim.y;
        self.remove.dim.y = y;
        self.up.dim.y = y;
        self.down.dim.y = y;
        let dim = self.widget.dim().with_y(y);
        self.widget.set_dimension(g.cx, dim);
        self.remove.render(g);
        self.up.render(g);
        self.down.render(g);
        self.widget.render(g);
    }
    fn matches_search(&self, _cx: &Cx, query: &str) -> bool {
        self.name_string.contains(&query.to_lowercase())
    }
    fn unfocus(&mut self, cx: &Cx) {
        self.widget.unfocus(cx);
    }
    fn set_focused(&mut self, cx: &Cx, focused: bool) {
        if !focused {
            self.focus_part(cx, None);
        } else if self.focused.is_none() {
            self.focus_part(cx, Some(Part::Entry));
        }
    }
    fn is_focused(&self) -> bool {
        self.focused.is_some()
    }
    fn focus_next(&mut self, cx: &Cx, forward: bool) -> bool {
        self.update_button_states();
        let mut order = PARTS;
        if !forward {
            order.reverse();
        }
        let from = self.focused.and_then(|f| order.iter().position(|&p| p == f)).map_or(0, |i| i + 1);
        for part in &order[from..] {
            if match self.button(*part) {
                Some(b) => b.active,
                None => self.widget.focusable(),
            } {
                self.focus_part(cx, Some(*part));
                return true;
            }
        }
        false
    }
    fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        let over = PARTS.into_iter().find(|&p| match self.button(p) {
            Some(b) => b.is_mouse_over(e.x, e.y),
            None => self.widget.is_mouse_over(e.x, e.y),
        });
        let Some(part) = over else { return false };
        let clicked = match self.button(part) {
            Some(b) => b.mouse_clicked(cx, e),
            None => self.widget.mouse_clicked(cx, e),
        };
        if clicked {
            self.focus_part(cx, Some(part));
            self.dragging = e.button == crate::gfx::MOUSE_LEFT;
            if part != Part::Entry {
                self.press(part);
            }
        }
        true
    }
    fn mouse_released(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        if std::mem::take(&mut self.dragging) && self.focused == Some(Part::Entry) {
            return self.widget.mouse_released(cx, e);
        }
        false
    }
    fn mouse_dragged(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        self.dragging && self.focused == Some(Part::Entry) && self.widget.mouse_dragged(cx, e)
    }
    fn key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        match self.focused {
            Some(Part::Entry) => self.widget.key_pressed(cx, e),
            Some(part) => {
                let pressed = self.button(part).is_some_and(|b| b.key_pressed(cx, e));
                if pressed {
                    self.press(part);
                }
                pressed
            }
            None => false,
        }
    }
    fn char_typed(&mut self, cx: &Cx, c: char) -> bool {
        self.focused == Some(Part::Entry) && self.widget.char_typed(cx, c)
    }

    fn popup_visible(&self) -> bool {
        self.widget.popup_visible()
    }
    fn popup_before(&mut self, g: &mut Gfx) {
        self.widget.popup_before(g);
    }
    fn popup_render(&mut self, g: &mut Gfx) {
        self.widget.popup_render(g);
    }
    fn popup_is_mouse_over(&self, x: f64, y: f64) -> bool {
        self.widget.popup_is_mouse_over(x, y)
    }
    fn popup_mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        self.widget.popup_mouse_clicked(cx, e)
    }
    fn popup_mouse_released(&mut self, cx: &Cx, e: &MouseEvent) {
        self.widget.popup_mouse_released(cx, e);
    }
    fn popup_mouse_dragged(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        self.widget.popup_mouse_dragged(cx, e)
    }
    fn popup_mouse_scrolled(&mut self, cx: &Cx, x: f64, y: f64, vertical: f64) -> bool {
        self.widget.popup_mouse_scrolled(cx, x, y, vertical)
    }
    fn popup_mouse_moved(&mut self, cx: &Cx, x: f64, y: f64) {
        self.widget.popup_mouse_moved(cx, x, y);
    }
    fn popup_key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        self.widget.popup_key_pressed(cx, e)
    }
    fn popup_char_typed(&mut self, cx: &Cx, c: char) -> bool {
        self.widget.popup_char_typed(cx, c)
    }
    fn popup_close(&mut self, cx: &Cx) {
        self.widget.popup_close(cx);
    }
}
