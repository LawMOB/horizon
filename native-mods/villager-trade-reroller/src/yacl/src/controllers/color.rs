//! `ColorController`, `ColorControllerElement` and `ColorPickerWidget`.

use std::rc::Rc;

use mod_api::Text;

use super::{
    ControllerWidget, StringControllerElement, StringElement, StringSource, WHITE, Widget, X_PADDING, Y_PADDING, base_widget,
    string_controls,
};
use crate::api::{Controller, Opt, yacl_config};
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, MouseEvent, colored};

/// `java.awt.Color`, as ARGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u32);

impl Color {
    pub fn new(r: u8, g: u8, b: u8) -> Self {
        Self::with_alpha(r, g, b, 255)
    }
    pub fn with_alpha(r: u8, g: u8, b: u8, a: u8) -> Self {
        Color(u32::from_be_bytes([a, r, g, b]))
    }
    /// `new Color(float, float, float)`: `(int) (c * 255 + 0.5)`.
    pub fn from_floats(r: f32, g: f32, b: f32) -> Self {
        let c = |v: f32| (v as f64 * 255.0 + 0.5) as u8;
        Self::new(c(r), c(g), c(b))
    }
    pub fn alpha(self) -> u8 {
        self.0.to_be_bytes()[0]
    }
    pub fn red(self) -> u8 {
        self.0.to_be_bytes()[1]
    }
    pub fn green(self) -> u8 {
        self.0.to_be_bytes()[2]
    }
    pub fn blue(self) -> u8 {
        self.0.to_be_bytes()[3]
    }
    /// `Color.RGBtoHSB`.
    pub fn hsb(self) -> [f32; 3] {
        let (r, g, b) = (self.red() as i32, self.green() as i32, self.blue() as i32);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let brightness = max as f32 / 255.0;
        let saturation = if max != 0 { (max - min) as f32 / max as f32 } else { 0.0 };
        let mut hue = 0.0;
        if saturation != 0.0 {
            let c = |v: i32| (max - v) as f32 / (max - min) as f32;
            hue = if r == max {
                c(b) - c(g)
            } else if g == max {
                2.0 + c(r) - c(b)
            } else {
                4.0 + c(g) - c(r)
            } / 6.0;
            if hue < 0.0 {
                hue += 1.0;
            }
        }
        [hue, saturation, brightness]
    }
    /// `Color.HSBtoRGB`.
    pub fn from_hsb(hue: f32, saturation: f32, brightness: f32) -> Self {
        let c = |v: f32| (v * 255.0 + 0.5) as u8;
        if saturation == 0.0 {
            return Self::new(c(brightness), c(brightness), c(brightness));
        }
        let h = (hue - hue.floor()) * 6.0;
        let f = h - h.floor();
        let p = brightness * (1.0 - saturation);
        let q = brightness * (1.0 - saturation * f);
        let t = brightness * (1.0 - saturation * (1.0 - f));
        let (r, g, b) = match h as i32 {
            0 => (brightness, t, p),
            1 => (q, brightness, p),
            2 => (p, brightness, t),
            3 => (p, q, brightness),
            4 => (t, p, brightness),
            _ => (brightness, p, q),
        };
        Self::new(c(r), c(g), c(b))
    }
}

pub struct ColorController {
    allow_alpha: bool,
}

impl ColorController {
    pub fn create() -> Self {
        ColorController { allow_alpha: false }
    }
    pub fn allow_alpha(mut self, allow: bool) -> Self {
        self.allow_alpha = allow;
        self
    }
}

fn hex(v: u8) -> String {
    format!("{v:02X}")
}

impl Controller<Color> for ColorController {
    fn format(&self, option: &dyn Opt<Color>) -> Text {
        let c = option.pending_value();
        let mut text = Text::literal("#")
            .append(colored(Text::literal(hex(c.red())), "red"))
            .append(colored(Text::literal(hex(c.green())), "green"))
            .append(colored(Text::literal(hex(c.blue())), "blue"));
        if self.allow_alpha {
            text = text.append(Text::literal(hex(c.alpha())));
        }
        text
    }
    fn provide_widget(self: Rc<Self>, option: Rc<dyn Opt<Color>>, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        let source = ColorSource { option: option.clone(), control: self.clone() };
        let mut e = ColorControllerElement {
            field: StringControllerElement::new(cx, option.clone(), Box::new(source), dim, true),
            option,
            control: self,
            preview: Dim::default(),
            hovered_over_preview: false,
            picker: None,
            fade_ticks: 0,
        };
        e.set_dimension(cx, dim);
        Box::new(e)
    }
}

struct ColorSource {
    option: Rc<dyn Opt<Color>>,
    control: Rc<ColorController>,
}

impl StringSource for ColorSource {
    fn get_string(&self) -> String {
        let c = self.option.pending_value();
        let mut value = format!("#{}{}{}", hex(c.red()), hex(c.green()), hex(c.blue()));
        if self.control.allow_alpha {
            value.push_str(&hex(c.alpha()));
        }
        value
    }
    fn set_from_string(&self, value: &str) {
        let value = value.strip_prefix('#').unwrap_or(value);
        let part = |i: usize| value.get(i..i + 2).and_then(|s| u8::from_str_radix(s, 16).ok());
        let (Some(r), Some(g), Some(b)) = (part(0), part(2), part(4)) else { return };
        let a = if self.control.allow_alpha { part(6).unwrap_or(255) } else { 255 };
        self.option.request_set(Color::with_alpha(r, g, b, a));
    }
    fn format_value(&self) -> Text {
        self.control.format(&*self.option)
    }
}

pub struct ColorControllerElement {
    field: StringControllerElement,
    option: Rc<dyn Opt<Color>>,
    control: Rc<ColorController>,
    preview: Dim,
    hovered_over_preview: bool,
    picker: Option<ColorPicker>,
    fade_ticks: i32,
}

impl ColorControllerElement {
    fn over_preview(&self, x: f64, y: f64) -> bool {
        self.preview.is_point_inside(x as i32, y as i32)
    }
    /// `setSelectionLength`: the digit the next key replaces.
    fn select_digit(&mut self) {
        let f = &mut self.field;
        f.selection = i32::from(f.caret < f.input.len() && f.caret > 0);
    }
    fn preview_outline_color(&mut self, cx: &Cx, preview_hovered: bool) -> u32 {
        const OUTLINE: u32 = 0xFF00_0000;
        const FADE_IN: i32 = 80;
        const FADE_OUT: i32 = FADE_IN + 120;
        // Light grey instead of white over a colour that is itself nearly white.
        let [_, s, b] = self.option.pending_value().hsb();
        let highlighted = if s < 0.1 && b > 0.9 { 0xFFC6_C6C6 } else { WHITE };
        if !self.field.base.hovered && !preview_hovered {
            self.fade_ticks = 0;
            return OUTLINE;
        }
        if preview_hovered {
            self.fade_ticks = 0;
            return highlighted;
        }
        if yacl_config::instance(cx.host).show_color_picker_indicator {
            if self.fade_ticks <= FADE_IN {
                return faded(OUTLINE, highlighted, self.fade_ticks, FADE_IN);
            } else if self.fade_ticks <= FADE_OUT {
                return faded(highlighted, OUTLINE, self.fade_ticks - FADE_IN, FADE_OUT - FADE_IN);
            }
            if self.fade_ticks >= FADE_IN + FADE_OUT + 10 {
                self.fade_ticks = 0;
            }
        }
        OUTLINE
    }
    fn remove_color_picker(&mut self) {
        self.picker = None;
        self.hovered_over_preview = false;
    }
}

fn faded(from: u32, to: u32, tick: i32, max: i32) -> u32 {
    let (f, t) = (from.to_be_bytes(), to.to_be_bytes());
    let c = |i: usize| (f[i] as i32 + (t[i] as i32 - f[i] as i32) * tick / max) as u8;
    u32::from_be_bytes([255, c(1), c(2), c(3)])
}

impl ControllerWidget for ColorControllerElement {
    string_controls!(field);
    fn value_text(&self, _cx: &Cx) -> Text {
        self.field.field_value_text()
    }
    fn render_value_text(&mut self, g: &mut Gfx) {
        if self.is_hovered() {
            self.preview = self.preview.moved(-self.field.bounds.width - 8, -2).expanded(4, 4);
            self.fade_ticks += 1;
            self.render_field_value(g);
        }
        let color = self.option.pending_value();
        let p = self.preview;
        if color.alpha() < 255 {
            g.transparent_sprite(p.x, p.y, p.width, p.height);
        }
        g.fill(p.x, p.y, p.x_limit(), p.y_limit(), color.0);
        let over = self.over_preview(g.mouse_x as f64, g.mouse_y as f64);
        let outline = self.preview_outline_color(g.cx, self.hovered_over_preview || over);
        g.outline(p.x, p.y, p.width, p.height, outline);
    }
}

impl StringElement for ColorControllerElement {
    fn field(&self) -> &StringControllerElement {
        &self.field
    }
    fn field_mut(&mut self) -> &mut StringControllerElement {
        &mut self.field
    }
    /// Types over the digits, never adding any.
    fn write(&mut self, _cx: &Cx, string: &str) {
        let string = string.strip_prefix("0x").unwrap_or(string);
        let caret = self.field.caret;
        if !string.chars().all(|c| c.is_ascii_hexdigit()) || caret == 0 {
            return;
        }
        let trimmed: Vec<char> = string.chars().take(self.field.input.len().saturating_sub(caret)).collect();
        if self.modify_input(&mut |s| {
            s.splice(caret..caret + trimmed.len(), trimmed.iter().copied());
        }) {
            self.field.caret += trimmed.len();
            self.select_digit();
            self.field.update_control();
        }
    }
    fn do_backspace(&mut self, _cx: &Cx) {
        let caret = self.field.caret;
        if caret > 1 && self.modify_input(&mut |s| s[caret - 1] = '0') {
            self.field.caret -= 1;
            self.field.update_control();
        }
    }
    fn do_delete(&mut self, _cx: &Cx) {
        let caret = self.field.caret;
        // Java throws past the last digit; nothing is there to clear.
        if caret >= 1 && caret < self.field.input.len() && self.modify_input(&mut |s| s[caret] = '0') {
            self.field.update_control();
        }
    }
    fn do_cut(&mut self, _cx: &Cx) -> bool {
        false
    }
    fn do_copy(&mut self, _cx: &Cx) -> bool {
        false
    }
    fn do_select_all(&mut self, _cx: &Cx) -> bool {
        false
    }
    fn default_caret_pos(&self) -> usize {
        if self.control.allow_alpha { 3 } else { 1 }
    }
    fn unfocus_element(&mut self, _cx: &Cx) {
        if self.picker.is_some() {
            self.remove_color_picker();
        }
        self.fade_ticks = 0;
        self.field.unfocus_field();
    }
}

impl Widget for ColorControllerElement {
    base_widget!();
    fn set_dimension(&mut self, cx: &Cx, dim: Dim) {
        self.field.sync();
        self.field.set_bounds(cx, dim);
        let size = (dim.height - Y_PADDING * 2) / 2;
        self.preview = Dim::new(dim.x_limit() - X_PADDING - size, dim.center_y() - size / 2, size, size);
        if let Some(picker) = &mut self.picker {
            picker.set_dimension(cx, dim, self.control.allow_alpha);
            // Gone once the row is partly scrolled out.
            if dim.y < cx.screen.tab_area.y || dim.y_limit() > cx.screen.tab_area.y_limit() {
                self.remove_color_picker();
            }
        }
    }
    fn render(&mut self, g: &mut Gfx) {
        self.field.sync();
        self.render_control(g);
    }
    fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        if self.over_preview(e.x, e.y) {
            cx.play_down_sound();
            if self.picker.is_some() {
                self.remove_color_picker();
            } else {
                self.picker = Some(ColorPicker::new(cx, self.field.base.dim, self.option.pending_value(), self.control.allow_alpha));
            }
            let mut config = yacl_config::instance(cx.host);
            if config.show_color_picker_indicator {
                config.show_color_picker_indicator = false;
                yacl_config::save(cx.host, config);
            }
        }
        self.field.caret = self.field.caret.max(1);
        self.select_digit();
        true
    }
    fn key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        let previous = std::mem::take(&mut self.field.selection);
        if self.field_key_pressed(cx, e) {
            self.field.caret = self.field.caret.max(1);
            self.select_digit();
            return true;
        }
        self.field.selection = previous;
        false
    }
    fn char_typed(&mut self, cx: &Cx, c: char) -> bool {
        self.field_char_typed(cx, c)
    }
    fn set_focused(&mut self, _cx: &Cx, focused: bool) {
        self.field.base.focused = focused;
        self.field.input_focused = focused;
    }
    fn unfocus(&mut self, cx: &Cx) {
        self.unfocus_element(cx);
    }

    fn popup_visible(&self) -> bool {
        self.picker.is_some()
    }
    fn popup_before(&mut self, g: &mut Gfx) {
        self.hovered_over_preview = self.over_preview(g.mouse_x as f64, g.mouse_y as f64);
    }
    fn popup_render(&mut self, g: &mut Gfx) {
        let option = self.option.clone();
        if let Some(p) = &mut self.picker {
            p.render(g, &*option, self.control.allow_alpha);
        }
    }
    fn popup_is_mouse_over(&self, x: f64, y: f64) -> bool {
        self.picker.as_ref().is_some_and(|p| p.is_mouse_over(x, y))
    }
    fn popup_mouse_clicked(&mut self, _cx: &Cx, e: &MouseEvent) -> bool {
        let option = self.option.clone();
        if let Some(p) = &mut self.picker {
            p.down = None;
            p.set_color_from_mouse(&*option, e.x, e.y, self.control.allow_alpha);
        }
        true
    }
    fn popup_mouse_released(&mut self, _cx: &Cx, _e: &MouseEvent) {
        if let Some(p) = &mut self.picker {
            p.pressed = false;
        }
    }
    fn popup_mouse_dragged(&mut self, _cx: &Cx, e: &MouseEvent) -> bool {
        let option = self.option.clone();
        if let Some(p) = &mut self.picker
            && (p.pressed || p.is_mouse_over(e.x, e.y))
        {
            p.set_color_from_mouse(&*option, e.x, e.y, self.control.allow_alpha);
        }
        true
    }
    fn popup_char_typed(&mut self, cx: &Cx, c: char) -> bool {
        if let Some(p) = &mut self.picker {
            p.char_typed = true;
        }
        self.char_typed(cx, c)
    }
    fn popup_close(&mut self, _cx: &Cx) {
        self.remove_color_picker();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    SatLight,
    Hue,
    Alpha,
}

/// `ColorPickerWidget`.
struct ColorPicker {
    dim: Dim,
    preview: Dim,
    sat_light: Dim,
    hue_gradient: Dim,
    alpha_gradient: Dim,
    /// What the mouse is dragging, set anew by each click.
    down: Option<Part>,
    pressed: bool,
    hue_thumb_x: i32,
    sat_light_thumb_x: i32,
    alpha_thumb_x: i32,
    char_typed: bool,
    saturation: f32,
    light: f32,
    hue: f32,
    alpha: u8,
}

const OUTLINE: i32 = 1;
const PREVIEW_PORTION: i32 = 7;
const SLIDER_HEIGHT: i32 = 7;
const PADDING_X: i32 = 1;
const PADDING_Y: i32 = 3;
const THUMB: i32 = 4;
const BLACK: u32 = 0xFF00_0000;
const THUMB_SHADOW: u32 = 0xFF40_4040;

fn inclusive(d: Dim, x: f64, y: f64) -> bool {
    y >= d.y as f64 && y <= d.y_limit() as f64 && x >= d.x as f64 && x <= d.x_limit() as f64
}

impl ColorPicker {
    fn new(cx: &Cx, dim: Dim, color: Color, alpha: bool) -> Self {
        let mut p = ColorPicker {
            dim,
            preview: dim,
            sat_light: dim,
            hue_gradient: dim,
            alpha_gradient: dim,
            down: None,
            pressed: false,
            hue_thumb_x: 0,
            sat_light_thumb_x: 0,
            alpha_thumb_x: 0,
            char_typed: false,
            saturation: 0.0,
            light: 0.0,
            hue: 0.0,
            alpha: 255,
        };
        p.set_dimension(cx, dim, alpha);
        p.update_hsl(color);
        p.set_thumb_x();
        p
    }
    fn set_dimension(&mut self, cx: &Cx, dim: Dim, allow_alpha: bool) {
        let mut height = dim.height * 2 + 7;
        let x = dim.center_x() - X_PADDING * 2;
        let mut y = dim.y - height - SLIDER_HEIGHT;
        let mut alpha_height = 0;
        if allow_alpha {
            alpha_height = SLIDER_HEIGHT + OUTLINE + PADDING_Y;
            height += alpha_height;
            y -= alpha_height;
        }
        // Below the row when it would reach over the tabs.
        if y < cx.screen.tab_area.y {
            y = dim.y_limit() + SLIDER_HEIGHT;
        }
        self.dim = Dim::new(x, y, dim.x_limit() - x, height);
        let c = self.dim;
        let portion = c.x_limit() / PREVIEW_PORTION;
        let inner = c.y_limit() - SLIDER_HEIGHT - PADDING_Y - c.y - alpha_height;
        self.preview = Dim::new(c.x, c.y, portion - PADDING_X, inner);
        let sx = c.x + portion + PADDING_X + 1;
        self.sat_light = Dim::new(sx, c.y, c.x_limit() - sx, inner);
        self.hue_gradient = Dim::new(c.x, c.y_limit() - SLIDER_HEIGHT - alpha_height, c.width, SLIDER_HEIGHT);
        self.alpha_gradient = Dim::new(c.x, self.hue_gradient.y + alpha_height, c.width, SLIDER_HEIGHT);
    }
    fn is_mouse_over(&self, x: f64, y: f64) -> bool {
        const M: i32 = OUTLINE + 3;
        inclusive(self.dim.moved(-M, -M).expanded(2 * M, 2 * M), x, y)
    }
    fn true_hue(&self) -> f32 {
        (self.hue_thumb_x - self.dim.x) as f32 / self.dim.width as f32
    }
    fn update_hsl(&mut self, color: Color) {
        [self.hue, self.saturation, self.light] = color.hsb();
        self.alpha = color.alpha();
        if std::mem::take(&mut self.char_typed) {
            self.set_thumb_x();
        }
    }
    fn set_thumb_x(&mut self) {
        let at = |d: Dim, v: f32| ((d.x as f32 + d.width as f32 * v) as i32).clamp(d.x, d.x_limit());
        self.hue_thumb_x = at(self.hue_gradient, self.hue);
        self.sat_light_thumb_x = at(self.sat_light, self.saturation);
        let a = self.alpha_gradient;
        self.alpha_thumb_x = (a.x_limit() - a.width * self.alpha as i32 / 255).clamp(a.x, a.x_limit());
    }
    fn sat_light_thumb_y(&self) -> i32 {
        let d = self.sat_light;
        ((d.y as f32 + d.height as f32 * (1.0 - self.light)) as i32).clamp(d.y, d.y_limit())
    }
    fn set_color_from_mouse(&mut self, option: &dyn Opt<Color>, x: f64, y: f64, allow_alpha: bool) {
        self.update_hsl(option.pending_value());
        self.pressed = true;
        let mut part = self.down;
        if part.is_none() {
            part = if inclusive(self.sat_light, x, y) {
                Some(Part::SatLight)
            } else if inclusive(self.hue_gradient, x, y) {
                Some(Part::Hue)
            } else if allow_alpha && inclusive(self.alpha_gradient, x, y) {
                Some(Part::Alpha)
            } else {
                None
            };
            self.down = part;
        }
        let along = |d: Dim| (x.clamp(d.x as f64, d.x_limit() as f64), ((x - d.x as f64) as f32 / d.width as f32).clamp(0.0, 1.0));
        match part {
            Some(Part::SatLight) => {
                let d = self.sat_light;
                let (thumb, saturation) = along(d);
                self.sat_light_thumb_x = thumb as i32;
                self.saturation = saturation;
                self.light = (1.0 - (y - d.y as f64) as f32 / d.height as f32).clamp(0.0, 1.0);
            }
            Some(Part::Hue) => {
                let (thumb, hue) = along(self.hue_gradient);
                self.hue_thumb_x = thumb as i32;
                self.hue = hue;
            }
            Some(Part::Alpha) => {
                let d = self.alpha_gradient;
                self.alpha_thumb_x = along(d).0 as i32;
                self.alpha = (((x - d.x_limit() as f64) / d.width as f64 * -255.0) as i32).clamp(0, 255) as u8;
            }
            None => return,
        }
        let c = Color::from_hsb(self.true_hue(), self.saturation, self.light);
        option.request_set(Color::with_alpha(c.red(), c.green(), c.blue(), self.alpha));
    }
    fn render(&mut self, g: &mut Gfx, option: &dyn Opt<Color>, allow_alpha: bool) {
        let color = option.pending_value();
        self.update_hsl(color);
        let outlined = |g: &mut Gfx, d: Dim| g.fill(d.x - OUTLINE, d.y - OUTLINE, d.x_limit() + OUTLINE, d.y_limit() + OUTLINE, BLACK);
        let c = self.dim;
        g.color_picker_sprite(c.x - 5, c.y - 5, c.width + 10, c.height + 10);

        let p = self.preview;
        outlined(g, p);
        if allow_alpha {
            g.transparent_sprite(p.x, p.y, p.width, p.height);
        }
        g.fill(p.x, p.y, p.x_limit(), p.y_limit(), color.0);

        let s = self.sat_light;
        outlined(g, s);
        // White to the hue, left to right; then nothing to black, top to bottom.
        g.gradient_horizontal(s.x, s.y, s.x_limit(), s.y_limit(), WHITE, Color::from_hsb(self.true_hue(), 1.0, 1.0).0);
        g.fill_gradient(s.x, s.y, s.x_limit(), s.y_limit(), 0, BLACK);
        let (tx, ty) = (self.sat_light_thumb_x, self.sat_light_thumb_y());
        g.fill(tx - THUMB / 2 - 2, ty + THUMB / 2 + 2, tx + THUMB / 2 + 1, ty - THUMB / 2 - 1, THUMB_SHADOW);
        g.fill(tx - THUMB / 2 - 1, ty + THUMB / 2 + 1, tx + THUMB / 2, ty - THUMB / 2, WHITE);

        let h = self.hue_gradient;
        outlined(g, h);
        const RAINBOW: [u32; 7] =
            [0xFFFF_0000, 0xFFFF_FF00, 0xFF00_FF00, 0xFF00_FFFF, 0xFF00_00FF, 0xFFFF_00FF, 0xFFFF_0000];
        for i in 0..6 {
            let x0 = h.x + h.width / 6 * i;
            let x1 = if i == 5 { h.x_limit() } else { h.x + h.width / 6 * (i + 1) };
            g.gradient_horizontal(x0, h.y, x1, h.y_limit(), RAINBOW[i as usize], RAINBOW[i as usize + 1]);
        }
        let slider_thumb = |g: &mut Gfx, x: i32, d: Dim| {
            g.fill(x - THUMB / 2 - 1, d.y - OUTLINE - 1, x + THUMB / 2 + 1, d.y_limit() + OUTLINE + 1, THUMB_SHADOW);
            g.fill(x - THUMB / 2, d.y - OUTLINE, x + THUMB / 2, d.y_limit() + OUTLINE, WHITE);
        };
        slider_thumb(g, self.hue_thumb_x, h);

        let a = self.alpha_gradient;
        if allow_alpha {
            outlined(g, a);
            g.transparent_sprite(a.x, a.y, a.width, SLIDER_HEIGHT);
            g.gradient_horizontal(a.x, a.y, a.x_limit(), a.y_limit(), color.0 | BLACK, 0);
            slider_thumb(g, self.alpha_thumb_x, a);
        }

    }
}

#[cfg(test)]
mod tests {
    use super::Color;

    #[test]
    fn hsb_as_java() {
        assert_eq!(Color::new(255, 0, 0).hsb(), [0.0, 1.0, 1.0]);
        assert_eq!(Color::new(0, 0, 255).hsb(), [4.0 / 6.0, 1.0, 1.0]);
        for c in [Color::new(12, 200, 99), Color::new(255, 254, 1), Color::new(191, 191, 191)] {
            let [h, s, b] = c.hsb();
            assert_eq!(Color::from_hsb(h, s, b), c);
        }
        assert_eq!(Color::from_floats(0.75, 0.75, 1.0), Color::new(191, 191, 255));
    }
}
