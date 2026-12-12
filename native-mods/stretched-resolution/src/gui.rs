use super::draw::{
    ACCENT, EDGE, INK, MUTED, PANEL, PaintButton, ThemedWidgets, rounded, rounded_box,
};
use super::{Config, fit_text, tr};
use mod_api::client::widgets::{Button, TextField, WidgetId, Widgets};
use mod_api::{ClientHost, DrawContext, Text};

#[derive(Clone, Copy)]
pub(super) enum Action {
    Preset(u32, u32),
    Native,
    Toggle,
    Apply,
    Reset,
    Close,
}

struct Label {
    text: String,
    at: [f32; 2],
    width: f32,
    color: u32,
}

pub(super) struct Screen {
    pub width: f32,
    pub height: f32,
    pub widgets: Widgets,
    panel: [f32; 4],
    labels: Vec<Label>,
    buttons: Vec<PaintButton>,
    actions: Vec<(WidgetId, Action)>,
    width_field: WidgetId,
    height_field: WidgetId,
}

impl Screen {
    pub fn new(host: &dyn ClientHost, width: f32, height: f32, config: &Config) -> Self {
        // The runtime scales very small windows up to at least 240 x 180 logical
        // pixels; all labels and controls fit within that minimum viewport.
        let w = (width - 16.0).clamp(224.0, 340.0);
        let h = 174.0;
        let x = ((width - w) * 0.5).round();
        let y = ((height - h) * 0.5).round();
        let left = x + 8.0;
        let inner = w - 16.0;
        let mut widgets = Widgets::new();
        let half = (inner - 6.0) * 0.5;
        let mut width_box = TextField::new([left, y + 104.0, half, 16.0], 8);
        width_box.message = tr(host, "width");
        width_box.set_value(&config.width.to_string());
        let width_field = widgets.add_text_field(width_box);
        let mut height_box = TextField::new([left + half + 6.0, y + 104.0, half, 16.0], 8);
        height_box.message = tr(host, "height");
        height_box.set_value(&config.height.to_string());
        let height_field = widgets.add_text_field(height_box);
        let mut screen = Self {
            width,
            height,
            widgets,
            panel: [x, y, w, h],
            labels: Vec::new(),
            buttons: Vec::new(),
            actions: Vec::new(),
            width_field,
            height_field,
        };
        screen.label(tr(host, "title"), [left, y + 8.0], inner - 50.0, INK);
        screen.button(
            [x + w - 52.0, y + 5.0, 44.0, 14.0],
            tr(host, "close"),
            Action::Close,
            false,
        );
        screen.button(
            [left, y + 26.0, inner, 14.0],
            tr(host, if config.enabled { "enabled" } else { "disabled" }),
            Action::Toggle,
            config.enabled,
        );
        screen.label(tr(host, "presets"), [left, y + 46.0], inner, MUTED);
        let col = (inner - 9.0) * 0.25;
        screen.button(
            [left, y + 58.0, col, 14.0],
            tr(host, "native"),
            Action::Native,
            !config.enabled,
        );
        for (slot, (rw, rh)) in [(16, 9), (16, 10), (4, 3), (5, 4), (3, 2), (1, 1)]
            .into_iter()
            .enumerate()
        {
            let slot = slot + 1;
            let selected = config.enabled
                && u64::from(config.width) * u64::from(rh)
                    == u64::from(config.height) * u64::from(rw);
            screen.button(
                [left + (slot % 4) as f32 * (col + 3.0), y + 58.0 + (slot / 4) as f32 * 18.0, col, 14.0],
                format!("{rw}:{rh}"),
                Action::Preset(rw, rh),
                selected,
            );
        }
        screen.label(tr(host, "width"), [left, y + 94.0], half, MUTED);
        screen.label(tr(host, "height"), [left + half + 6.0, y + 94.0], half, MUTED);
        screen.label(tr(host, "hint"), [left, y + 125.0], inner, MUTED);
        screen.button(
            [left, y + 152.0, half, 14.0],
            tr(host, "apply"),
            Action::Apply,
            true,
        );
        screen.button(
            [left + half + 6.0, y + 152.0, half, 14.0],
            tr(host, "reset"),
            Action::Reset,
            false,
        );
        screen
    }

    fn label(&mut self, text: String, at: [f32; 2], width: f32, color: u32) {
        self.labels.push(Label { text, at, width, color });
    }

    fn button(&mut self, rect: [f32; 4], label: String, action: Action, selected: bool) {
        let id = self.widgets.add_button(Button::new(rect, Text::literal(&label)));
        self.actions.push((id, action));
        self.buttons.push(PaintButton { rect, label, selected, swatch: None });
    }

    pub fn values(&self) -> (String, String) {
        let value = |id| self.widgets.text_field(id).map_or("", TextField::value).to_owned();
        (value(self.width_field), value(self.height_field))
    }

    /// Rebuilds may follow a resize or a toggle while a custom value is still
    /// being edited. Preserve those strings, including an incomplete number.
    pub fn set_values(&mut self, width: &str, height: &str) {
        if let Some(field) = self.widgets.text_field_mut(self.width_field) {
            field.set_value(width);
        }
        if let Some(field) = self.widgets.text_field_mut(self.height_field) {
            field.set_value(height);
        }
    }

    pub fn action(&self, id: WidgetId) -> Option<Action> {
        self.actions.iter().find(|(widget, _)| *widget == id).map(|(_, action)| *action)
    }

    pub fn draw(&mut self, draw: &mut dyn DrawContext, host: &dyn ClientHost, mouse: [f32; 2], status: &str) {
        let [x, y, w, h] = self.panel;
        for spread in (1..=3).rev() {
            let d = spread as f32;
            rounded(
                draw,
                [x - d, y - d + 1.0, w + 2.0 * d, h + 2.0 * d],
                5.0 + d,
                (12 * (4 - spread) as u32) << 24,
            );
        }
        rounded_box(draw, self.panel, 5.0, EDGE, PANEL);
        draw.fill([x + 6.0, y + 1.0, w - 12.0, 1.0], 0x0eff_ffff);
        for label in &self.labels {
            let text = fit_text(draw, &label.text, label.width);
            draw.text(&text, label.at, label.color, false);
        }
        if !status.is_empty() {
            let text = fit_text(draw, status, w - 16.0);
            draw.text(&text, [x + 8.0, y + 138.0], ACCENT, false);
        }
        let mut themed = ThemedWidgets { draw, buttons: &self.buttons };
        let _ = self.widgets.draw(&mut themed, host, mouse);
    }
}
