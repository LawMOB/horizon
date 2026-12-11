// Layout/palette adapted from Waypoints; rounded theme from Overtone/Lyrics.
// See NOTICE-Waypoints.txt and NOTICE-Lyrics.txt. Input uses native Widgets.
use super::*;
use mod_api::client::widgets::{TextFieldLayout, TextFieldView};

const INK: u32 = 0xffff_ffff;
// Overtone's default PlayerTheme (raspberry, tint 1, opacity 92%).
const MUTED: u32 = 0xffb4_b4c0;
const DIM: u32 = 0xff6e_6e7c;
const PANEL: u32 = 0xdd17_1218;
const CARD: u32 = 0xb913_0f17;
const FIELD: u32 = 0xff0c_0a0e;
const TRACK: u32 = 0xff29_242c;
const HOVER: u32 = 0xff48_3141;
const EDGE: u32 = 0x1eff_ffff;
const ACCENT: u32 = 0xffe6_397a;
const ACCENT_HOVER: u32 = 0xffea_578e;
pub(super) const PALETTE: [u32; 16] = [
    0xffff5555, 0xffffaa00, 0xffffff55, 0xff55ff55,
    0xff00aa00, 0xff55ffff, 0xff00aaaa, 0xff5555ff,
    0xff0000aa, 0xffaa00aa, 0xffff55ff, 0xffffffff,
    0xffaaaaaa, 0xff555555, 0xffaa5500, 0xff000000,
];

pub(super) fn tr(host: &dyn ClientHost, key: &str) -> String {
    let key = format!("gui.horizon_waypoints.{key}");
    host.translate(&key).unwrap_or(key)
}

pub(super) fn dimension_name(host: &dyn ClientHost, dimension: &str) -> String {
    match dimension {
        OVERWORLD => tr(host, "overworld"),
        NETHER => tr(host, "nether"),
        THE_END => tr(host, "end"),
        _ => dimension.to_owned(),
    }
}

#[derive(Clone)]
pub(super) enum Action {
    SelectDimension(String), SelectWaypoint(u64), New, Save, Cancel,
    ToggleHidden(u64), RestoreDeleted, Delete(u64), Close,
    PreviousPage, NextPage, Color(u32), Here, CycleDimension,
    Appearance, ToggleDraftHidden, ToggleDraftArchived,
}

#[derive(Clone)]
pub(super) struct Draft {
    pub id: Option<u64>,
    pub dimension: String,
    pub name: String,
    pub coords: [String; 3],
    pub color: String,
    pub size: String,
    pub icon: String,
    pub hidden: bool,
    pub archived: bool,
    pub appearance: bool,
}

impl Draft {
    pub fn new(host: &dyn ClientHost, dimension: &str, position: Option<[f64; 3]>) -> Self {
        let pos = position.filter(|p| p.iter().all(|n| n.is_finite())).unwrap_or([0.0; 3]);
        Self {
            id: None, dimension: dimension.to_owned(), name: tr(host, "default_name"),
            coords: pos.map(|n| (n.floor() as i32).to_string()),
            color: format!("{:06X}", default_color() & 0xffffff),
            size: default_size().to_string(), icon: default_icon(),
            hidden: false, archived: false, appearance: false,
        }
    }

    pub fn from_point(point: &Waypoint, dimension: &str) -> Self {
        Self {
            id: Some(point.id), dimension: dimension.to_owned(), name: point.name.clone(),
            coords: point.pos.map(|n| n.to_string()),
            color: format!("{:06X}", point.color & 0xffffff), size: point.size.to_string(),
            icon: point.icon.clone(), hidden: point.hidden, archived: point.archived,
            appearance: false,
        }
    }
}

#[derive(Clone, Copy)]
enum Field { Name, X, Y, Z, Color, Size, Icon }
struct Label { text: String, at: [f32; 2], color: u32, width: f32 }
struct PaintButton { rect: [f32; 4], label: String, selected: bool, swatch: Option<u32> }

pub(super) struct WaypointScreen {
    pub width: f32,
    pub height: f32,
    pub dimension: String,
    pub widgets: Widgets,
    panel: [f32; 4],
    labels: Vec<Label>,
    fills: Vec<([f32; 4], u32)>,
    buttons: Vec<PaintButton>,
    actions: Vec<(WidgetId, Action)>,
    fields: Vec<(Field, WidgetId)>,
    editor: Option<Draft>,
}

pub(super) fn page_size(height: f32) -> usize {
    (((height - 16.0 - 38.0 - 34.0) / 24.0).floor() as usize).max(1)
}

impl WaypointScreen {
    pub fn new(
        host: &dyn ClientHost, width: f32, height: f32, dimension: &str,
        points: &[Waypoint], deleted: &[Waypoint], editor: Option<Draft>,
        page: usize, confirm: Option<u64>, player: Option<[f64; 3]>,
    ) -> Self {
        let editing = editor.is_some();
        let pw = (width - 16.0).min(if editing { 250.0 } else { 340.0 }).max(120.0);
        let ph = if editing { 178.0_f32.min(height - 8.0) } else { height - 16.0 };
        let px = ((width - pw) / 2.0).round();
        let py = if editing { ((height - ph) / 2.0).round().max(4.0) } else { 8.0 };
        let mut screen = Self {
            width, height, dimension: dimension.to_owned(), widgets: Widgets::new(),
            panel: [px, py, pw, ph], labels: Vec::new(), fills: Vec::new(),
            buttons: Vec::new(), actions: Vec::new(), fields: Vec::new(), editor,
        };
        if editing { screen.editor_layout(host); }
        else { screen.list_layout(host, points, deleted, page, confirm, player); }
        screen
    }

    fn label(&mut self, text: String, at: [f32; 2], color: u32, width: f32) {
        self.labels.push(Label { text, at, color, width });
    }

    fn button(&mut self, rect: [f32; 4], label: String, action: Action, selected: bool) {
        let id = self.widgets.add_button(Button::new(rect, Text::literal(&label)));
        self.actions.push((id, action));
        self.buttons.push(PaintButton { rect, label, selected, swatch: None });
    }

    fn field(&mut self, host: &dyn ClientHost, rect: [f32; 4], kind: Field, value: &str, key: &str, max: usize) {
        let mut field = TextField::new(rect, max);
        field.message = tr(host, key);
        field.set_value(value);
        let id = self.widgets.add_text_field(field);
        self.fields.push((kind, id));
    }

    fn list_layout(
        &mut self, host: &dyn ClientHost, points: &[Waypoint], deleted: &[Waypoint],
        page: usize, confirm: Option<u64>, player: Option<[f64; 3]>,
    ) {
        let [x, y, w, h] = self.panel;
        let right = x + w - 6.0;
        let title = tr(host, "title").replace("{count}", &points.len().to_string());
        self.label(title, [x + 6.0, y + 6.0], INK, w - 111.0);
        self.button([right - 44.0, y + 4.0, 44.0, 12.0], tr(host, "close"), Action::Close, false);
        self.button([right - 94.0, y + 4.0, 46.0, 12.0], tr(host, "new"), Action::New, false);
        let tab_w = (w - 18.0) / 3.0;
        for (i, dim) in [OVERWORLD, NETHER, THE_END].iter().enumerate() {
            self.button([x + 6.0 + i as f32 * (tab_w + 3.0), y + 20.0, tab_w, 12.0],
                dimension_name(host, dim), Action::SelectDimension((*dim).into()), self.dimension == *dim);
        }
        if points.is_empty() {
            self.label(tr(host, "empty"), [x + 8.0, y + 44.0], MUTED, w - 16.0);
        }
        for (slot, point) in points.iter().skip(page * page_size(self.height)).take(page_size(self.height)).enumerate() {
            let ry = y + 38.0 + slot as f32 * 24.0;
            self.fills.push(([x + 4.0, ry, w - 8.0, 22.0], CARD));
            self.fills.push(([x + 8.0, ry + 6.0, 10.0, 10.0], 0xff000000));
            self.fills.push(([x + 9.0, ry + 7.0, 8.0, 8.0], point.color));
            self.button([right - 38.0, ry + 5.0, 38.0, 12.0],
                tr(host, if confirm == Some(point.id) { "sure" } else { "delete" }), Action::Delete(point.id), false);
            self.button([right - 71.0, ry + 5.0, 30.0, 12.0], tr(host, "edit"), Action::SelectWaypoint(point.id), false);
            self.button([right - 104.0, ry + 5.0, 30.0, 12.0],
                tr(host, if point.hidden { "show" } else { "hide" }), Action::ToggleHidden(point.id), point.hidden);
            let mut info_right = right - 110.0;
            if w >= 320.0 {
                let distance = if self.dimension == host.dimension() {
                    player.map(|p| distance_text(p.iter().zip(point.pos).map(|(a,b)| (a - (b as f64 + 0.5)).powi(2)).sum::<f64>().sqrt()))
                        .unwrap_or_else(|| "-".into())
                } else { tr(host, "other_dimension") };
                self.label(dimension_name(host, &self.dimension), [info_right - 55.0, ry + 3.0], MUTED, 55.0);
                self.label(distance, [info_right - 55.0, ry + 13.0], MUTED, 55.0);
                info_right -= 61.0;
            }
            let name = if point.archived { format!("{} {}", tr(host, "archived_tag"), point.name) } else { point.name.clone() };
            self.label(name, [x + 22.0, ry + 3.0], if point.hidden || point.archived { MUTED } else { INK }, info_right - x - 24.0);
            self.label(format!("{} {} {}", point.pos[0], point.pos[1], point.pos[2]),
                [x + 22.0, ry + 13.0], MUTED, info_right - x - 24.0);
        }
        let pages = points.len().div_ceil(page_size(self.height)).max(1);
        self.button([x + 6.0, y + h - 18.0, 104.0, 12.0],
            tr(host, "restore").replace("{count}", &deleted.len().to_string()), Action::RestoreDeleted, false);
        if deleted.is_empty() {
            let id = self.actions.last().unwrap().0;
            self.widgets.button_mut(id).unwrap().active = false;
        }
        self.label(format!("{}/{}", page + 1, pages), [right - 85.0, y + h - 15.0], MUTED, 40.0);
        self.button([right - 42.0, y + h - 18.0, 19.0, 12.0], "<".into(), Action::PreviousPage, false);
        self.button([right - 19.0, y + h - 18.0, 19.0, 12.0], ">".into(), Action::NextPage, false);
    }

    fn editor_layout(&mut self, host: &dyn ClientHost) {
        let draft = self.editor.clone().unwrap();
        let [x, y, w, h] = self.panel;
        let left = x + 6.0;
        let inner = w - 12.0;
        self.label(tr(host, if draft.id.is_some() { "edit_title" } else { "new_title" }), [left, y + 6.0], INK, inner - 66.0);
        self.button([x + w - 66.0, y + 4.0, 60.0, 12.0],
            tr(host, if draft.appearance { "location_tab" } else { "style_tab" }), Action::Appearance, draft.appearance);
        if !draft.appearance {
            self.label(tr(host, "name"), [left, y + 20.0], MUTED, inner);
            self.field(host, [left, y + 30.0, inner, 14.0], Field::Name, &draft.name, "name", 48);
            let third = (inner - 8.0) / 3.0;
            for (i, field) in [Field::X, Field::Y, Field::Z].iter().enumerate() {
                let fx = left + i as f32 * (third + 4.0);
                let label = ["x", "y", "z"][i];
                self.label(tr(host, label), [fx, y + 48.0], MUTED, third);
                self.field(host, [fx, y + 58.0, third, 14.0], *field, &draft.coords[i], label, 12);
            }
            let half = (inner - 4.0) / 2.0;
            self.button([left, y + 76.0, half, 12.0], tr(host, "here"), Action::Here, false);
            self.button([left + half + 4.0, y + 76.0, half, 12.0], dimension_name(host, &draft.dimension), Action::CycleDimension, false);
            self.label(tr(host, "color"), [left, y + 94.0], MUTED, inner);
            let swatch = ((inner + 2.0) / 16.0 - 2.0).min(12.0).floor();
            for (i, color) in PALETTE.iter().copied().enumerate() {
                let rect = [left + i as f32 * (swatch + 2.0), y + 104.0, swatch, swatch];
                let id = self.widgets.add_button(Button::new(rect, Text::literal(format!("#{:06X}", color & 0xffffff))));
                self.actions.push((id, Action::Color(color)));
                self.buttons.push(PaintButton { rect, label: String::new(), selected: parse_color(&draft.color) == Some(color), swatch: Some(color) });
            }
            self.button([left, y + 122.0, inner, 12.0],
                tr(host, if draft.hidden { "visible_no" } else { "visible_yes" }), Action::ToggleDraftHidden, !draft.hidden);
            self.label(tr(host, "death_hint"), [left, y + 138.0], MUTED, inner);
        } else {
            for (key, field, value, row) in [
                ("custom_color", Field::Color, draft.color.as_str(), 0.0),
                ("size", Field::Size, draft.size.as_str(), 1.0),
                ("icon", Field::Icon, draft.icon.as_str(), 2.0),
            ] {
                let top = y + 22.0 + row * 29.0;
                self.label(tr(host, key), [left, top], MUTED, inner);
                self.field(host, [left, top + 10.0, inner, 14.0], field, value, key, 16);
            }
            self.button([left, y + 112.0, inner, 12.0],
                tr(host, if draft.archived { "archived_yes" } else { "archived_no" }), Action::ToggleDraftArchived, draft.archived);
            self.label(tr(host, "icons_hint"), [left, y + 130.0], MUTED, inner);
            self.label(tr(host, "size_hint"), [left, y + 140.0], MUTED, inner);
        }
        let half = (inner - 4.0) / 2.0;
        self.button([left, y + h - 20.0, half, 14.0], tr(host, "save"), Action::Save, true);
        self.button([left + half + 4.0, y + h - 20.0, half, 14.0], tr(host, "cancel"), Action::Cancel, false);
    }

    pub fn action(&self, id: WidgetId) -> Option<Action> {
        self.actions.iter().find(|(widget, _)| *widget == id).map(|(_, action)| action.clone())
    }

    pub fn draft(&self) -> Option<Draft> {
        let mut draft = self.editor.clone()?;
        for (field, id) in &self.fields {
            let value = self.widgets.text_field(*id)?.value().to_owned();
            match field {
                Field::Name => draft.name = value, Field::X => draft.coords[0] = value,
                Field::Y => draft.coords[1] = value, Field::Z => draft.coords[2] = value,
                Field::Color => draft.color = value, Field::Size => draft.size = value,
                Field::Icon => draft.icon = value,
            }
        }
        Some(draft)
    }

    pub fn draw(&mut self, draw: &mut dyn DrawContext, host: &dyn ClientHost, mouse: [f32; 2], status: &str) {
        let [x, y, w, h] = self.panel;
        // Overtone's soft shadow, rounded window and fine highlight.
        for spread in (1..=3).rev() {
            let d = spread as f32;
            rounded(draw, [x - d, y - d + 1.0, w + 2.0 * d, h + 2.0 * d], 5.0 + d,
                (12 * (4 - spread) as u32) << 24);
        }
        rounded_box(draw, self.panel, 5.0, EDGE, PANEL);
        draw.fill([x + 6.0, y + 1.0, (w - 12.0).max(0.0), 1.0], 0x0eff_ffff);
        for (rect, color) in &self.fills { rounded(draw, *rect, 3.0, *color); }
        for label in &self.labels {
            let text = fit_text(draw, &label.text, label.width);
            draw.text(&text, label.at, label.color, false);
        }
        if !status.is_empty() {
            // Dedicated status strip; input labels and footer controls keep their own space.
            let [x, y, w, h] = self.panel;
            let top = y + h - if self.editor.is_some() { 41.0 } else { 31.0 };
            rounded(draw, [x + 4.0, top - 1.0, w - 8.0, 10.0], 3.0, FIELD);
            let text = fit_text(draw, status, w - 16.0);
            draw.text(&text, [x + 8.0, top], 0xffff5555, false);
        }
        let mut themed = ThemedWidgets { draw, buttons: &self.buttons };
        let _ = self.widgets.draw(&mut themed, host, mouse);
    }
}

// Overtone's scanline corners; the long straight section is one fill.
fn rounded(draw: &mut dyn DrawContext, [x, y, w, h]: [f32; 4], radius: f32, color: u32) {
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

fn rounded_box(draw: &mut dyn DrawContext, [x, y, w, h]: [f32; 4], radius: f32, edge: u32, fill: u32) {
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

struct ThemedWidgets<'a> { draw: &'a mut dyn DrawContext, buttons: &'a [PaintButton] }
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn list_reserves_space_for_header_rows_status_and_footer() {
        for height in [180.0, 240.0, 360.0] {
            let bottom = 8.0 + 38.0 + page_size(height) as f32 * 24.0;
            assert!(bottom <= height - 8.0 - 34.0);
        }
    }
    #[derive(Default)]
    struct Recorded {
        buttons: Vec<[f32; 4]>,
        text_colors: Vec<u32>,
    }
    impl DrawContext for Recorded {
        fn text_width(&self, text: &str) -> f32 { text.chars().count() as f32 * 6.0 }
        fn fill(&mut self, _: [f32; 4], _: u32) {}
        fn push_clip(&mut self, _: [f32; 4]) -> Result<(), mod_api::GuiClipRefusal> { Ok(()) }
        fn pop_clip(&mut self) -> Result<(), mod_api::GuiClipRefusal> { Ok(()) }
        fn gui_paint(&mut self, draws: &[GuiDraw]) -> Result<(), mod_api::text::TextFormError> {
            for draw in draws {
                if let GuiDraw::Text { color, .. } = draw { self.text_colors.push(*color); }
            }
            Ok(())
        }
        fn widget_button(&mut self, rect: [f32; 4], _: &Text, _: bool, _: bool) -> Result<(), mod_api::text::TextFormError> {
            self.buttons.push(rect);
            Ok(())
        }
    }

    #[test]
    fn zoomed_buttons_register_where_they_are_painted_and_labels_fade_with_them() {
        let mut recorded = Recorded::default();
        let transform = animation::Transform { scale: 0.8, offset: [10.0, 20.0], alpha: 0.5 };
        let button = PaintButton { rect: [20.0, 30.0, 80.0, 14.0], label: "Save".into(), selected: true, swatch: None };
        {
            let mut draw = ScaledDraw { draw: &mut recorded, transform };
            let mut themed = ThemedWidgets { draw: &mut draw, buttons: std::slice::from_ref(&button) };
            themed.widget_button(button.rect, &Text::literal("Save"), true, false).unwrap();
        }
        let target = recorded.buttons[0];
        assert_eq!(target, [26.0, 44.0, 64.0, 11.2]);
        assert_eq!(transform.inverse([target[0], target[1]]), [20.0, 30.0]);
        assert_eq!(recorded.text_colors, [0x80ff_ffff]);
    }

    #[test]
    fn editor_round_trip_preserves_waypoint_properties() {
        let point = Waypoint { id: 9, name: "Home".into(), pos: [-3, 70, 12], color: 0xff55ff55,
            size: 0.75, icon: "star".into(), hidden: true, archived: true, death: false, death_order: 0 };
        let draft = Draft::from_point(&point, NETHER);
        assert_eq!(draft.coords, ["-3", "70", "12"]);
        assert_eq!(parse_color(&draft.color), Some(point.color));
        assert_eq!(draft.size.parse::<f32>().unwrap(), point.size);
        assert!(draft.hidden && draft.archived);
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
