//! Music search uses Horizon widgets for touch, text input and controller focus.
use super::draw::{ACCENT, EDGE, INK, MUTED, PANEL, PaintButton, ThemedWidgets, rounded_box};
use super::layout::{Layout, MAX_PERCENT, MIN_PERCENT};
use super::timing::LIMIT_MS;
use super::{Track, fit_text, tr};
use mod_api::client::widgets::{Button, TextField, WidgetId, Widgets};
use mod_api::{ClientHost, DrawContext, Text};

const PER_PAGE: usize = 4;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Search,
    Select(usize),
    Page(usize),
    Stop,
    Corner,
    Smaller,
    Larger,
    Timing(i32),
    Close,
}

struct Row {
    rect: [f32; 4],
    title: String,
    artist: String,
    duration: String,
    selected: bool,
}

pub(super) struct Screen {
    pub width: f32,
    pub height: f32,
    pub widgets: Widgets,
    panel: [f32; 4],
    field: WidgetId,
    buttons: Vec<PaintButton>,
    actions: Vec<(WidgetId, Action)>,
    rows: Vec<Row>,
    title: String,
    counter: String,
    size_label: String,
    size_y: f32,
    timing_label: String,
    timing_y: f32,
}

impl Screen {
    pub fn new(
        host: &dyn ClientHost,
        width: f32,
        height: f32,
        query: &str,
        tracks: &[Track],
        page: usize,
        hud: (Option<&str>, Layout, i32),
    ) -> Self {
        let (current_id, layout, offset_ms) = hud;
        let w = (width - 16.0).clamp(224.0, 354.0);
        let pages = tracks.len().div_ceil(PER_PAGE).max(1);
        let page = page.min(pages - 1);
        let show_footer = pages > 1 || current_id.is_some();
        let rows = tracks.len().min(PER_PAGE);
        let h = 110.0 + rows as f32 * 22.0 + if show_footer { 24.0 } else { 0.0 };
        let x = ((width - w) * 0.5).round();
        // Keep the query in place as results arrive or the keyboard opens.
        let y = ((height - 222.0) * 0.5).round();
        let left = x + 8.0;
        let inner = w - 16.0;
        let right = left + inner;
        let mut widgets = Widgets::new();
        let mut search = TextField::new([left, y + 25.0, inner - 56.0, 18.0], 120);
        search.message = tr(host, "hint");
        search.set_value(query);
        let field = widgets.add_text_field(search);
        let mut screen = Self {
            width,
            height,
            widgets,
            panel: [x, y, w, h],
            field,
            buttons: Vec::new(),
            actions: Vec::new(),
            rows: Vec::new(),
            title: tr(host, "title"),
            counter: if pages > 1 { format!("{}/{}", page + 1, pages) } else { String::new() },
            size_label: format!("{}: {}%", tr(host, "hud_size"), layout.percent()),
            size_y: y + 67.0 + rows as f32 * 22.0,
            timing_label: format!("{}: {:+.1}{}", tr(host, "lyric_sync"), offset_ms as f32 / 1000.0, tr(host, "seconds_short")),
            timing_y: y + 91.0 + rows as f32 * 22.0,
        };
        screen.button(
            [right - 52.0, y + 25.0, 52.0, 18.0],
            tr(host, "search"),
            Action::Search,
            true,
        );
        let start = page * PER_PAGE;
        for (slot, track) in tracks.iter().skip(start).take(PER_PAGE).enumerate() {
            let rect = [left, y + 59.0 + slot as f32 * 22.0, inner, 20.0];
            let selected = current_id == Some(track.id.as_str());
            let label = format!("{} {}", track.title, track.artist);
            let id = screen.widgets.add_button(Button::new(rect, Text::literal(label)));
            screen.actions.push((id, Action::Select(start + slot)));
            // Keep the full label for narration, then paint both lines separately.
            screen.buttons.push(PaintButton { rect, label: String::new(), selected, swatch: None });
            screen.rows.push(Row {
                rect,
                title: track.title.clone(),
                artist: track.artist.clone(),
                duration: if track.duration > 0 {
                    format!("{}:{:02}", track.duration / 60, track.duration % 60)
                } else {
                    String::new()
                },
                selected,
            });
        }
        let resize_y = y + 62.0 + rows as f32 * 22.0;
        screen.button(
            [right - 62.0, resize_y, 28.0, 18.0],
            tr(host, "shrink_button"),
            Action::Smaller,
            layout.percent() > MIN_PERCENT,
        );
        screen.button(
            [right - 28.0, resize_y, 28.0, 18.0],
            tr(host, "enlarge_button"),
            Action::Larger,
            layout.percent() < MAX_PERCENT,
        );
        let timing_y = resize_y + 24.0;
        screen.button(
            [right - 106.0, timing_y, 28.0, 18.0],
            tr(host, "shrink_button"),
            Action::Timing(-100),
            current_id.is_some() && offset_ms > -LIMIT_MS,
        );
        screen.button(
            [right - 74.0, timing_y, 42.0, 18.0],
            tr(host, "reset_sync"),
            Action::Timing(0),
            current_id.is_some() && offset_ms != 0,
        );
        screen.button(
            [right - 28.0, timing_y, 28.0, 18.0],
            tr(host, "enlarge_button"),
            Action::Timing(100),
            current_id.is_some() && offset_ms < LIMIT_MS,
        );
        let bottom = y + h - 24.0;
        if pages > 1 {
            screen.button(
                [left, bottom, 26.0, 18.0],
                tr(host, "previous_page"),
                Action::Page(page.saturating_sub(1)),
                page > 0,
            );
            screen.button(
                [left + 60.0, bottom, 26.0, 18.0],
                tr(host, "next_page"),
                Action::Page(page + 1),
                page + 1 < pages,
            );
        }
        if current_id.is_some() {
            screen.button(
                [right - 112.0, bottom, 56.0, 18.0],
                tr(host, "corner"),
                Action::Corner,
                true,
            );
            screen.button(
                [right - 52.0, bottom, 52.0, 18.0],
                tr(host, "stop"),
                Action::Stop,
                true,
            );
        }
        screen.button(
            [right - 52.0, y + 4.0, 52.0, 17.0],
            tr(host, "close"),
            Action::Close,
            true,
        );
        screen
    }

    fn button(&mut self, rect: [f32; 4], label: String, action: Action, active: bool) {
        let mut button = Button::new(rect, Text::literal(&label));
        button.active = active;
        let id = self.widgets.add_button(button);
        self.actions.push((id, action));
        let selected = matches!(action, Action::Search);
        self.buttons.push(PaintButton { rect, label, selected, swatch: None });
    }

    pub fn query(&self) -> String {
        self.widgets.text_field(self.field).map_or("", TextField::value).to_owned()
    }

    pub fn action(&self, id: WidgetId) -> Option<Action> {
        self.actions.iter().find(|(widget, _)| *widget == id).map(|(_, action)| *action)
    }

    pub fn draw(
        &mut self,
        draw: &mut dyn DrawContext,
        host: &dyn ClientHost,
        mouse: [f32; 2],
        status: &str,
    ) {
        let [x, y, w, h] = self.panel;
        let left = x + 8.0;
        rounded_box(draw, self.panel, 5.0, EDGE, PANEL);
        let title = fit_text(draw, &self.title, w - 74.0);
        draw.text(&title, [left, y + 9.0], INK, false);
        let status = fit_text(draw, status, w - 16.0);
        draw.text(&status, [left, y + 47.0], ACCENT, false);
        if !self.counter.is_empty() {
            let counter_x = left + 43.0 - draw.text_width(&self.counter) * 0.5;
            draw.text(&self.counter, [counter_x, y + h - 19.0], MUTED, false);
        }
        let size = fit_text(draw, &self.size_label, w - 84.0);
        draw.text(&size, [left, self.size_y], MUTED, false);
        let timing = fit_text(draw, &self.timing_label, w - 126.0);
        draw.text(&timing, [left, self.timing_y], MUTED, false);
        let mut themed = ThemedWidgets { draw, buttons: &self.buttons };
        let _ = self.widgets.draw(&mut themed, host, mouse);
        for row in &self.rows {
            let [x, y, w, _] = row.rect;
            let detail = if row.selected { INK } else { MUTED };
            let duration_width = draw.text_width(&row.duration);
            let title = fit_text(draw, &row.title, w - 18.0 - duration_width);
            let artist = fit_text(draw, &row.artist, w - 12.0);
            let top = if artist.is_empty() { 6.0 } else { 2.0 };
            draw.text(&title, [x + 6.0, y + top], INK, false);
            draw.text(&artist, [x + 6.0, y + 11.0], detail, false);
            draw.text(&row.duration, [x + w - 6.0 - duration_width, y + top], detail, false);
        }
    }
}
