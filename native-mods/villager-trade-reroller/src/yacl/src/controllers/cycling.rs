//! `CyclingListController` and `EnumController`.

use std::rc::Rc;

use mod_api::Text;

use super::{Base, ControllerWidget, Widget, base_widget};
use crate::api::{Controller, Opt};
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, MOUSE_LEFT, MOUSE_RIGHT, MouseEvent};

pub struct CyclingListController<T> {
    values: Vec<T>,
    formatter: Rc<dyn Fn(&T) -> Text>,
}

/// `EnumController`: a [`CyclingListController`] over the enum's constants.
pub type EnumController<T> = CyclingListController<T>;

impl<T> CyclingListController<T> {
    pub fn create(values: impl IntoIterator<Item = T>, formatter: impl Fn(&T) -> Text + 'static) -> Self {
        CyclingListController { values: values.into_iter().collect(), formatter: Rc::new(formatter) }
    }
}

impl<T: Clone + PartialEq + 'static> Controller<T> for CyclingListController<T> {
    fn format(&self, option: &dyn Opt<T>) -> Text {
        (self.formatter)(&option.pending_value())
    }
    fn provide_widget(self: Rc<Self>, option: Rc<dyn Opt<T>>, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        Box::new(CyclingControllerElement { base: Base::new(cx, option.clone(), dim), option, control: self })
    }
}

struct CyclingControllerElement<T> {
    base: Base,
    option: Rc<dyn Opt<T>>,
    control: Rc<CyclingListController<T>>,
}

impl<T: Clone + PartialEq + 'static> CyclingControllerElement<T> {
    fn cycle_value(&mut self, increment: i32) {
        let len = self.control.values.len() as i32;
        let value = self.option.pending_value();
        let mut target = self.control.values.iter().position(|v| *v == value).map_or(-1, |i| i as i32) + increment;
        if target >= len {
            target -= len;
        } else if target < 0 {
            target += len;
        }
        if let Some(v) = self.control.values.get(target as usize) {
            self.option.request_set(v.clone());
        }
    }
}

impl<T: Clone + PartialEq + 'static> ControllerWidget for CyclingControllerElement<T> {
    fn base(&self) -> &Base {
        &self.base
    }
    fn base_mut(&mut self) -> &mut Base {
        &mut self.base
    }
    fn value_text(&self, _cx: &Cx) -> Text {
        self.control.format(&*self.option)
    }
    fn render_value_text(&mut self, g: &mut Gfx) {
        self.render_value_text_at(g, 0);
    }
}

impl<T: Clone + PartialEq + 'static> Widget for CyclingControllerElement<T> {
    base_widget!(simple);
    fn render(&mut self, g: &mut Gfx) {
        self.render_control(g);
    }
    fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        if !self.is_mouse_over(e.x, e.y) || !matches!(e.button, MOUSE_LEFT | MOUSE_RIGHT) || !self.is_available() {
            return false;
        }
        cx.play_down_sound();
        self.cycle_value(if e.button == MOUSE_RIGHT || e.has_shift_down() || e.has_control_down() { -1 } else { 1 });
        true
    }
    fn key_pressed(&mut self, _cx: &Cx, e: &KeyEvent) -> bool {
        if !self.base.focused {
            return false;
        }
        match e.name() {
            "left" => self.cycle_value(-1),
            "right" => self.cycle_value(1),
            _ if e.is_selection() => self.cycle_value(if e.has_control_down() || e.has_shift_down() { -1 } else { 1 }),
            _ => return false,
        }
        true
    }
}
