//! The slider controllers (`IntegerSliderController`, `LongSliderController`,
//! `FloatSliderController`, `DoubleSliderController`) and `SliderControllerElement`.

use std::rc::Rc;

use mod_api::Text;

use super::{Base, ControllerWidget, Number, WHITE, Widget, X_PADDING, base_widget};
use crate::api::{Controller, Opt};
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, MOUSE_LEFT, MouseEvent};

pub struct SliderController<N> {
    min: N,
    max: N,
    interval: N,
    formatter: Rc<dyn Fn(N) -> Text>,
}

pub type IntegerSliderController = SliderController<i32>;
pub type LongSliderController = SliderController<i64>;
pub type FloatSliderController = SliderController<f32>;
pub type DoubleSliderController = SliderController<f64>;

impl<N: Number> SliderController<N> {
    /// `range(min, max).step(interval)`, with the Java default formatter.
    pub fn create(min: N, max: N, interval: N) -> Self {
        assert!(max.to_f64() > min.to_f64(), "`max` cannot be smaller than `min`");
        assert!(interval.to_f64() > 0.0, "`interval` must be more than 0");
        SliderController { min, max, interval, formatter: Rc::new(N::default_format) }
    }
    pub fn format_value(mut self, f: impl Fn(N) -> Text + 'static) -> Self {
        self.formatter = Rc::new(f);
        self
    }
}

impl<N: Number> Controller<N> for SliderController<N> {
    fn format(&self, option: &dyn Opt<N>) -> Text {
        (self.formatter)(option.pending_value())
    }
    fn provide_widget(self: Rc<Self>, option: Rc<dyn Opt<N>>, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        let mut e = SliderControllerElement {
            base: Base::new(cx, option.clone(), dim),
            option,
            control: self,
            interpolation: 0.0,
            slider_bounds: Dim::default(),
            mouse_down: false,
        };
        e.set_dimension(cx, dim);
        Box::new(e)
    }
}

const THUMB_WIDTH: i32 = 4;
const SHADOW: u32 = 0xFF40_4040;

struct SliderControllerElement<N> {
    base: Base,
    option: Rc<dyn Opt<N>>,
    control: Rc<SliderController<N>>,
    interpolation: f32,
    slider_bounds: Dim,
    mouse_down: bool,
}

/// `roundToInterval`: `Math.round` is floor(x + 0.5).
fn round_to_interval(value: f64, min: f64, max: f64, interval: f64) -> f64 {
    (min + interval * (value / interval + 0.5).floor()).clamp(min, max)
}

impl<N: Number> SliderControllerElement<N> {
    fn range(&self) -> (f64, f64) {
        (self.control.min.to_f64(), self.control.max.to_f64())
    }
    fn set_pending(&mut self, value: f64) {
        self.option.request_set(N::from_f64(value));
        self.calculate_interpolation();
    }
    fn increment_value(&mut self, amount: f64) {
        let (min, max) = self.range();
        let value = self.option.pending_value().to_f64() + self.control.interval.to_f64() * amount;
        self.set_pending(value.clamp(min, max));
    }
    fn set_value_from_mouse(&mut self, mouse_x: f64) {
        let (min, max) = self.range();
        let value = (mouse_x - self.slider_bounds.x as f64) / self.slider_bounds.width as f64 * (max - min);
        self.set_pending(round_to_interval(value, min, max, self.control.interval.to_f64()));
    }
    fn calculate_interpolation(&mut self) {
        let (min, max) = self.range();
        self.interpolation = (((self.option.pending_value().to_f64() - min) / (max - min)) as f32).clamp(0.0, 1.0);
    }
    fn thumb_x(&self) -> i32 {
        (self.slider_bounds.x as f32 + self.slider_bounds.width as f32 * self.interpolation) as i32
    }
    fn hovered_slider(&self, x: f64, y: f64) -> bool {
        self.slider_bounds.is_point_inside(x as i32, y as i32)
    }
}

impl<N: Number> ControllerWidget for SliderControllerElement<N> {
    fn base(&self) -> &Base {
        &self.base
    }
    fn base_mut(&mut self) -> &mut Base {
        &mut self.base
    }
    fn value_text(&self, _cx: &Cx) -> Text {
        self.control.format(&*self.option)
    }
    fn hovered_control_width(&self, cx: &Cx) -> i32 {
        self.slider_bounds.width + self.unhovered_control_width(cx) + 6 + THUMB_WIDTH / 2
    }
    fn mouse_over(&self, x: i32, y: i32) -> bool {
        self.base.dim.is_point_inside(x, y) || self.mouse_down
    }
    fn render_value_text(&mut self, g: &mut Gfx) {
        let dx = if self.is_hovered() { -(self.slider_bounds.width + 6 + THUMB_WIDTH / 2) } else { 0 };
        self.render_value_text_at(g, dx);
    }
    fn render_hovered_control(&mut self, g: &mut Gfx) {
        let b = self.slider_bounds;
        let thumb = self.thumb_x();
        // track, track shadow, thumb shadow, thumb
        g.fill(b.x, b.center_y() - 1, b.x_limit(), b.center_y(), WHITE);
        g.fill(b.x + 1, b.center_y(), b.x_limit() + 1, b.center_y() + 1, SHADOW);
        g.fill(thumb - THUMB_WIDTH / 2 + 1, b.y + 1, thumb + THUMB_WIDTH / 2 + 1, b.y_limit() + 1, SHADOW);
        g.fill(thumb - THUMB_WIDTH / 2, b.y, thumb + THUMB_WIDTH / 2, b.y_limit(), WHITE);
    }
}

impl<N: Number> Widget for SliderControllerElement<N> {
    base_widget!();
    fn set_dimension(&mut self, _cx: &Cx, dim: Dim) {
        self.base.dim = dim;
        let track = if self.base.name_string.is_empty() { dim.width / 2 } else { dim.width / 3 };
        self.slider_bounds = Dim::new(dim.x_limit() - X_PADDING - THUMB_WIDTH / 2 - track, dim.center_y() - 5, track, 10);
    }
    fn render(&mut self, g: &mut Gfx) {
        self.render_control(g);
        self.calculate_interpolation();
    }
    fn is_mouse_over(&self, x: f64, y: f64) -> bool {
        self.mouse_over(x as i32, y as i32)
    }
    fn mouse_clicked(&mut self, _cx: &Cx, e: &MouseEvent) -> bool {
        if !self.is_available() || e.button != MOUSE_LEFT || !self.hovered_slider(e.x, e.y) {
            return false;
        }
        self.mouse_down = true;
        self.set_value_from_mouse(e.x);
        true
    }
    fn mouse_dragged(&mut self, _cx: &Cx, e: &MouseEvent) -> bool {
        if !self.is_available() || e.button != MOUSE_LEFT || !self.mouse_down {
            return false;
        }
        self.set_value_from_mouse(e.x);
        true
    }
    fn mouse_released(&mut self, cx: &Cx, _e: &MouseEvent) -> bool {
        if self.is_available() && self.mouse_down {
            cx.play_down_sound();
        }
        self.mouse_down = false;
        false
    }
    fn mouse_scrolled(&mut self, cx: &Cx, x: f64, y: f64, vertical: f64) -> bool {
        if !self.is_available() || !self.is_mouse_over(x, y) || (!cx.has_shift_down() && !cx.has_control_down()) {
            return false;
        }
        self.increment_value(vertical);
        true
    }
    fn key_pressed(&mut self, _cx: &Cx, e: &KeyEvent) -> bool {
        if !self.base.focused {
            return false;
        }
        match e.name() {
            "left" => self.increment_value(-1.0),
            "right" => self.increment_value(1.0),
            _ => return false,
        }
        true
    }
    fn set_focused(&mut self, _cx: &Cx, focused: bool) {
        self.base.focused = focused;
    }
    fn unfocus(&mut self, _cx: &Cx) {
        self.base.focused = false;
    }
}

#[cfg(test)]
mod tests {
    use super::round_to_interval;

    #[test]
    fn rounds_from_the_minimum() {
        // chunkSize: 16 to 128 by 8
        assert_eq!(round_to_interval(50.0, 16.0, 128.0, 8.0), 64.0);
        assert_eq!(round_to_interval(-9.0, 16.0, 128.0, 8.0), 16.0);
        assert_eq!(round_to_interval(500.0, 16.0, 128.0, 8.0), 128.0);
    }
}
