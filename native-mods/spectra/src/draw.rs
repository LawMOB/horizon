// Rounded theme and animation adapted from Lyrics/Waypoints. See LICENSE.
use super::{animation, fit_text};
use mod_api::client::hud_layout::PoseOp;
use mod_api::client::widgets::{TextFieldLayout, TextFieldView};
use mod_api::{DrawContext, GuiDraw, Text};

pub(super) const INK: u32 = 0xffff_ffff;
// Overtone's default PlayerTheme (raspberry, tint 1, opacity 92%).
pub(super) const MUTED: u32 = 0xffb4_b4c0;
pub(super) const DIM: u32 = 0xff6e_6e7c;
pub(super) const PANEL: u32 = 0xdd17_1218;
pub(super) const FIELD: u32 = 0xff0c_0a0e;
pub(super) const TRACK: u32 = 0xff29_242c;
pub(super) const HOVER: u32 = 0xff48_3141;
pub(super) const EDGE: u32 = 0x1eff_ffff;
pub(super) const ACCENT: u32 = 0xffe6_397a;
pub(super) const ACCENT_HOVER: u32 = 0xffea_578e;

pub(super) struct PaintButton {
    pub rect: [f32; 4],
    pub label: String,
    pub selected: bool,
    pub swatch: Option<u32>,
}

// Overtone's scanline corners; the long straight section is one fill.
pub(super) fn rounded(draw: &mut dyn DrawContext, [x, y, w, h]: [f32; 4], radius: f32, color: u32) {
    if w <= 0.0 || h <= 0.0 || color >> 24 == 0 { return; }
    let radius = radius.max(0.0).min(w * 0.5).min(h * 0.5);
    for row in 0..radius.ceil() as usize {
        let top = row as f32;
        let height = (radius - top).min(1.0);
        let dy = radius - (top + height * 0.5);
        let inset = radius - (radius * radius - dy * dy).max(0.0).sqrt();
        let width = (w - 2.0 * inset).max(0.0);
        draw.fill([x + inset, y + top, width, height], color);
        draw.fill([x + inset, y + h - top - height, width, height], color);
    }
    if h > 2.0 * radius {
        draw.fill([x, y + radius, w, h - 2.0 * radius], color);
    }
}

pub(super) fn rounded_box(draw: &mut dyn DrawContext, [x, y, w, h]: [f32; 4], radius: f32, edge: u32, fill: u32) {
    if w <= 0.0 || h <= 0.0 { return; }
    let radius = radius.max(1.0).min(w * 0.5).min(h * 0.5);
    let inset_at = |r: f32, height: f32, at: f32| {
        let dy = (r - at).max(at - (height - r)).max(0.0);
        r - (r * r - dy * dy).max(0.0).sqrt()
    };
    // Outer and inner spans do not overlap, keeping the translucent panel even.
    for row in 0..radius.ceil() as usize {
        let top = row as f32;
        let height = (radius - top).min(1.0);
        let cy = top + height * 0.5;
        let outer = inset_at(radius, h, cy);
        for y in [y + top, y + h - top - height] {
            if cy < 1.0 || w <= 2.0 {
                draw.fill([x + outer, y, (w - 2.0 * outer).max(0.0), height], edge);
            } else {
                let inner_r = (radius - 1.0).max(0.0);
                let inner = 1.0 + inset_at(inner_r, h - 2.0, cy - 1.0);
                let border = (inner - outer).max(0.0);
                draw.fill([x + outer, y, border, height], edge);
                draw.fill([x + inner, y, (w - 2.0 * inner).max(0.0), height], fill);
                draw.fill([x + w - inner, y, border, height], edge);
            }
        }
    }
    let middle = (h - 2.0 * radius).max(0.0);
    if middle > 0.0 {
        draw.fill([x, y + radius, 1.0, middle], edge);
        draw.fill([x + 1.0, y + radius, (w - 2.0).max(0.0), middle], fill);
        draw.fill([x + w - 1.0, y + radius, 1.0, middle], edge);
    }
}

pub(super) struct ThemedWidgets<'a> { pub draw: &'a mut dyn DrawContext, pub buttons: &'a [PaintButton] }
impl DrawContext for ThemedWidgets<'_> {
    fn widget_button(&mut self, rect: [f32; 4], label: &Text, active: bool, highlighted: bool) -> Result<(), mod_api::text::TextFormError> {
        // Native calls keep controller targets/narration, while a zero-area clip
        // removes the vanilla sprite underneath the rounded, animated surface.
        self.draw.widget_button(rect, label, active, highlighted)?;
        let Some(button) = self.buttons.iter().find(|b| b.rect == rect) else { return Ok(()) };
        if let Some(color) = button.swatch {
            rounded_box(self.draw, rect, 3.0, if button.selected || highlighted { INK } else { EDGE }, color);
        } else {
            let fill = if !active { TRACK } else if button.selected {
                if highlighted { ACCENT_HOVER } else { ACCENT }
            } else if highlighted { HOVER } else { TRACK };
            rounded(self.draw, rect, (rect[3] * 0.5).min(6.0), fill);
            let text = fit_text(self.draw, &button.label, rect[2] - 6.0);
            let tx = rect[0] + ((rect[2] - self.draw.text_width(&text)) * 0.5).max(2.0);
            self.draw.text(&text, [tx, rect[1] + ((rect[3] - 8.0) * 0.5).floor()],
                if !active { DIM } else if highlighted || button.selected { INK } else { MUTED }, false);
        }
        Ok(())
    }

    fn widget_text_field(&mut self, field: &TextFieldView) -> TextFieldLayout {
        rounded_box(self.draw, field.rect, 4.0, if field.focused { ACCENT } else { TRACK }, FIELD);
        self.draw.widget_text_field(field)
    }
}


// Apply the same animation to paint, native controller targets and mouse input.
// Each gui_paint call owns its pose; it cannot leave a scale for a later widget.
pub(super) struct ScaledDraw<'a> {
    pub draw: &'a mut dyn DrawContext,
    pub transform: animation::Transform,
}

impl DrawContext for ScaledDraw<'_> {
    fn size(&self) -> [f32; 2] {
        self.draw.size().map(|size| size / self.transform.scale)
    }

    fn fill(&mut self, rect: [f32; 4], color: u32) {
        self.draw.fill(self.transform.rect(rect), animation::fade(color, self.transform.alpha));
    }

    fn item(&mut self, item: mod_api::ItemKey, at: [f32; 2], size: f32) -> bool {
        self.draw.item(item, self.transform.point(at), size * self.transform.scale)
    }

    fn text_width(&self, text: &str) -> f32 { self.draw.text_width(text) }

    fn text(&mut self, text: &str, at: [f32; 2], color: u32, shadow: bool) {
        let at = self.transform.point(at);
        let _ = self.draw.gui_paint(&[
            GuiDraw::Push(vec![PoseOp::Translate(at[0], at[1]), PoseOp::Scale(self.transform.scale, self.transform.scale)]),
            GuiDraw::Text { text: Text::literal(text), x: 0, y: 0,
                color: animation::fade(color, self.transform.alpha), shadow },
            GuiDraw::Pop,
        ]);
    }

    fn push_clip(&mut self, rect: [f32; 4]) -> Result<(), mod_api::GuiClipRefusal> {
        self.draw.push_clip(self.transform.rect(rect))
    }

    fn pop_clip(&mut self) -> Result<(), mod_api::GuiClipRefusal> {
        self.draw.pop_clip()
    }

    fn widget_button(&mut self, rect: [f32; 4], label: &Text, active: bool, highlighted: bool) -> Result<(), mod_api::text::TextFormError> {
        let clipped = self.draw.push_clip([0.0; 4]).is_ok();
        let result = self.draw.widget_button(self.transform.rect(rect), label, active, highlighted);
        if clipped { let _ = self.draw.pop_clip(); }
        result
    }

    fn widget_text_field(&mut self, field: &TextFieldView) -> TextFieldLayout {
        // Keep the native registration/IME path, but paint text with our pose so
        // glyphs, selection and caret shrink/fade together with the window.
        let [left, top, width, height] = field.rect;
        let [x, y, w, h] = [left + 5.0, top + ((height - 8.0) * 0.5).floor(), (width - 10.0).max(1.0), 8.0];
        let chars: Vec<char> = field.value.chars().collect();
        let cursor = field.cursor.min(chars.len());
        let width = w.max(1.0);
        let mut start = field.scroll.min(cursor);
        while start < cursor {
            let before: String = chars[start..cursor].iter().collect();
            if self.text_width(&before) <= (width - 1.0).max(0.0) { break; }
            start += 1;
        }
        let mut shown = String::new();
        let mut edges = vec![x];
        for ch in &chars[start..] {
            let mut next = shown.clone();
            next.push(*ch);
            let size = self.text_width(&next);
            if size > width { break; }
            shown = next;
            edges.push(x + size);
        }
        let mut view = field.clone();
        // Register the entire field for controller/touch focus and retain the
        // full value for native editing, narration and keyboard composition.
        view.rect = self.transform.rect(field.rect);
        view.scroll = start;
        let clipped = self.draw.push_clip([0.0; 4]).is_ok();
        let _ = self.draw.widget_text_field(&view);
        if clipped { let _ = self.draw.pop_clip(); }

        let clipped = self.push_clip([x, y, w, h]).is_ok();
        if field.focused {
            let first = cursor.min(field.highlight).saturating_sub(start).min(edges.len() - 1);
            let last = cursor.max(field.highlight).saturating_sub(start).min(edges.len() - 1);
            if first < last {
                self.fill([edges[first], y, edges[last] - edges[first], h], 0x805b_3b62);
            }
        }
        self.text(&shown, [x, y], field.text_color, false);
        if field.focused && field.caret_shown {
            let caret = cursor.saturating_sub(start).min(edges.len() - 1);
            self.fill([edges[caret].min(x + width - 1.0), y, 1.0, h], INK);
        }
        if clipped { let _ = self.pop_clip(); }
        TextFieldLayout::new(start, edges)
    }
}
