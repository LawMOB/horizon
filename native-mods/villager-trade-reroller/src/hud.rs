//! `RerollerHud`.
//!
//! Java scales the whole panel with the pose matrix, so width and height can differ. Horizon has no
//! GUI pose scale: the box stretches by each axis, the text by the smaller of the two.

use mod_api::{ClientHost, DrawContext, Text};

use crate::config::{valid_scale, Kind, Status, Target};
use crate::controller::State;
use crate::names::{self, Workstation};
use crate::Data;

const HEIGHT: i32 = 58;

#[derive(Default)]
pub struct Hud {
    pub hidden: bool,
    page: i64,
    last_found: String,
}

impl Hud {
    pub fn next_page(&mut self) {
        self.page += 1;
    }
}

/// The requested scale and the two axis scales, from the config or a positioning draft.
#[derive(Clone, Copy)]
pub(crate) struct Scales {
    pub all: f64,
    pub x: f64,
    pub y: f64,
}

pub(crate) fn scales(data: &Data) -> Scales {
    Scales { all: data.config.hud_scale, x: data.config.hud_scale_x, y: data.config.hud_scale_y }
}

pub(crate) fn extract(data: &mut Data, host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    let state = data.controller.state;
    if !data.config.hud_enabled || state == State::Idle || data.hud.hidden {
        return;
    }
    let [width, height] = draw.size();
    let (width, height) = (width as i32, height as i32);
    let s = scales(data);
    let lines = lines(data, host, width, height, false, s);
    let accent = match state {
        State::Found => 0xFF8D_D99B,
        State::Paused => 0xFFE7_C67A,
        _ => 0xFF9D_BBCB,
    };
    draw_panel(data, host, draw, &lines, [data.config.hud_x, data.config.hud_y], accent, height, s);
}

fn measure(host: &dyn ClientHost, s: &str) -> i32 {
    host.text_width(&Text::literal(s)).unwrap_or(0)
}

/// The same layout is used by the HUD, the positioning preview and the size calculations.
pub(crate) fn lines(
    data: &mut Data,
    host: &dyn ClientHost,
    width: i32,
    height: i32,
    preview: bool,
    s: Scales,
) -> Vec<String> {
    let scale = effective_scale(data, host, width, height, s);
    let logical_w = (f64::from(width - 12) / (scale * valid_scale(s.x))) as i32 + 12;
    let logical_h = (f64::from(height) / (scale * valid_scale(s.y))) as i32;
    layout(data, host, logical_w, logical_h, preview)
}

fn layout(data: &mut Data, host: &dyn ClientHost, width: i32, height: i32, preview: bool) -> Vec<String> {
    let tr = |key: &str, args: &[&str]| names::tr(host, key, args);
    let state = data.controller.state;
    let (found, paused) = (state == State::Found, state == State::Paused);
    let status = tr(if found { "hud.found" } else if paused { "hud.paused" } else { "hud.running" }, &[]);
    let seconds = if preview { 45 } else { data.controller.stats.seconds() };
    let time = format!("{}:{:02}", seconds / 60, seconds % 60);
    let config_key = data.key_name(host, "open_config");
    let toggle_key = data.key_name(host, "start_stop");
    let controls = if found {
        tr("hud.review", &[&config_key])
    } else {
        let key = if paused { "hud.resume_controls" } else { "hud.pause_controls" };
        tr(key, &[&toggle_key, &config_key])
    };
    let attempts = if preview { 12 } else { data.controller.stats.attempts }.to_string();
    let stats = tr("hud.stats", &[&attempts, &time]);
    if !data.config.hud_details {
        return vec![tr("hud.header", &[]), status, stats, controls];
    }
    let station = Workstation::from(&data.config.workstation);
    let at = data.config.lectern().map_or_else(String::new, |[x, y, z]| format!(" · {x}, {y}, {z}"));
    let mut result = vec![
        format!("{} | {status}", tr("hud.header", &[])),
        format!("{stats} | {}{at}", station.name(host)),
    ];
    if paused && !preview {
        result.extend(wrap(host, &data.controller.status(host), logical_width(data, width) - 12));
    }
    let capacity = (((height - 20) / 10 - result.len() as i32 - 1).max(1)) as usize;
    let mut pages: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut entries = 0;
    let mut found_page = None;
    let mut signature = String::new();
    let rows_width = logical_width(data, width) - 16;
    let shown = data.config.targets.iter().filter(|t| t.applies_to(&data.config.workstation));
    for (i, target) in shown.enumerate() {
        let rows = target_lines(host, target, rows_width);
        if !current.is_empty() && (current.len() + rows.len() > capacity || entries >= 6) {
            pages.push(std::mem::take(&mut current));
            entries = 0;
        }
        if target.status == Status::Found {
            found_page.get_or_insert(pages.len());
            signature.push_str(&format!("{i}:{};", target.best_price));
        }
        current.extend(rows);
        entries += 1;
    }
    if !current.is_empty() {
        pages.push(current);
    }
    if pages.is_empty() {
        pages.push(vec![tr("hud.no_targets", &[])]);
    }
    if signature != data.hud.last_found {
        if let Some(page) = found_page {
            data.hud.page = page as i64;
        }
        data.hud.last_found = signature;
    }
    data.hud.page = data.hud.page.rem_euclid(pages.len() as i64);
    let count = pages.len();
    let page = data.hud.page as usize;
    result.append(&mut pages[page]);
    let mut last = String::new();
    if count > 1 {
        let next_key = data.key_name(host, "next_hud_page");
        last = tr("hud.page", &[&(page + 1).to_string(), &count.to_string(), &next_key]) + " | ";
    }
    result.push(last + &controls);
    result
}

fn target_lines(host: &dyn ClientHost, t: &Target, width: i32) -> Vec<String> {
    let tr = |key: &str, args: &[&str]| names::tr(host, key, args);
    let book = t.kind == Kind::Enchantment;
    let mut name = names::target(host, t);
    if !book {
        name = format!("{} × {name}", t.min_quantity);
    }
    let status = tr(&format!("hud.target.{}", t.status.name().to_lowercase()), &[]);
    let payment = names::name(host, if book { "minecraft:emerald" } else { &t.payment_item_id }, false);
    let mut limit = format!("{} {payment}", t.max_emerald_cost);
    if !book && !t.second_payment_item_id.trim().is_empty() {
        limit.push_str(&format!(" + {} {}", t.max_second_payment, names::name(host, &t.second_payment_item_id, false)));
    }
    let mut best = tr("hud.not_found", &[]);
    if t.best_price >= 0 {
        let mut cost = format!("{} {payment}", t.best_price);
        if t.best_second_price > 0 {
            let second = names::name(host, if book { "minecraft:book" } else { &t.second_payment_item_id }, false);
            cost.push_str(&format!(" + {} {second}", t.best_second_price));
        }
        let mut actual = String::new();
        if !book && t.best_quantity != t.min_quantity {
            actual = format!("{} × {}: ", t.best_quantity, names::found(host, t));
        }
        if book && t.best_level != t.min_level {
            actual = format!("{}: ", names::found(host, t));
        }
        best = tr("hud.best_short", &[&(actual + &cost)]);
    }
    let row = format!("{} | {} | {best}", tr("hud.target_row", &[&status, &name]), tr("hud.limit_short", &[&limit]));
    wrap(host, &row, width)
}

fn wrap(host: &dyn ClientHost, text: &str, width: i32) -> Vec<String> {
    let mut rest = text;
    let mut result = Vec::new();
    let max = width.max(12);
    while !rest.is_empty() {
        let mut end = 0;
        for (i, c) in rest.char_indices() {
            if measure(host, &rest[..i + c.len_utf8()]) > max {
                break;
            }
            end = i + c.len_utf8();
        }
        if end == 0 {
            break;
        }
        if end < rest.len()
            && let Some(space) = rest[..end].rfind(' ').filter(|i| *i > 0)
        {
            end = space;
        }
        result.push(rest[..end].to_owned());
        rest = rest[end..].trim_start();
    }
    result
}

fn effective_scale(data: &Data, host: &dyn ClientHost, width: i32, height: i32, s: Scales) -> f64 {
    let mut scale = valid_scale(s.all);
    // A complete target must fit, including wrapped prices, above the fixed controls.
    for _ in 0..4 {
        let mut minimum = HEIGHT;
        if data.config.hud_details {
            let mut rows = 1;
            let logical = (f64::from(width - 12) / (scale * valid_scale(s.x))) as i32 + 12;
            let available = logical_width(data, logical) - 16;
            for t in data.config.targets.iter().filter(|t| t.applies_to(&data.config.workstation)) {
                rows = rows.max(target_lines(host, t, available).len() as i32);
            }
            minimum = 8 + 10 * (3 + rows);
        }
        let fit = f64::from(height - 12) / (f64::from(minimum) * valid_scale(s.y));
        let fitted = scale.min(fit.max(0.1));
        if fitted == scale {
            break;
        }
        scale = fitted;
    }
    scale
}

fn row_height(data: &Data) -> i32 {
    if data.config.hud_details { 10 } else { 12 }
}
fn logical_height(data: &Data, rows: usize) -> i32 {
    (if data.config.hud_details { 8 } else { 10 }) + row_height(data) * rows as i32
}
fn logical_width(data: &Data, screen: i32) -> i32 {
    (if data.config.hud_details { 360 } else { 200 }).min(screen - 12).max(1)
}

/// The preview panel's `[width, height]` on a canvas of `width` × `height`.
pub(crate) fn panel_size(data: &mut Data, host: &dyn ClientHost, width: i32, height: i32, s: Scales) -> [i32; 2] {
    let scale = effective_scale(data, host, width, height, s);
    let sx = scale * valid_scale(s.x);
    let rows = lines(data, host, width, height, true, s).len();
    let panel_w = (f64::from(logical_width(data, (f64::from(width - 12) / sx) as i32 + 12)) * sx).ceil();
    let panel_h = (f64::from(logical_height(data, rows)) * scale * valid_scale(s.y)).ceil();
    [panel_w as i32, panel_h as i32]
}

pub(crate) fn position(fraction: f64, screen: i32, panel: i32) -> i32 {
    let fraction = if fraction.is_finite() { fraction } else { 0.0 };
    6 + (fraction.clamp(0.0, 1.0) * f64::from((screen - panel - 12).max(0))).round() as i32
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_panel(
    data: &Data,
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    lines: &[String],
    at: [f64; 2],
    accent: u32,
    area_height: i32,
    s: Scales,
) {
    let screen = draw.size()[0] as i32;
    let scale = effective_scale(data, host, screen, area_height, s);
    let (sx, sy) = (scale * valid_scale(s.x), scale * valid_scale(s.y));
    let width = logical_width(data, (f64::from(screen - 12) / sx) as i32 + 12);
    let height = logical_height(data, lines.len());
    let x = position(at[0], screen, (f64::from(width) * sx).ceil() as i32) as f32;
    let y = position(at[1], area_height, (f64::from(height) * sy).ceil() as i32) as f32;
    let (sx, sy) = (sx as f32, sy as f32);
    let (w, h) = (width as f32 * sx, height as f32 * sy);
    draw.fill([x, y, w, sy], accent);
    draw.fill([x, y + h - sy, w, sy], accent);
    draw.fill([x, y + sy, sx, h - 2.0 * sy], accent);
    draw.fill([x + w - sx, y + sy, sx, h - 2.0 * sy], accent);
    draw.fill([x + sx, y + sy, w - 2.0 * sx, h - 2.0 * sy], 0xE018_1C20);
    let highlights = [("found", 0xFF8D_D99B), ("acquired", 0xFF88_C8EF), ("ignored", 0xFFAA_AAAA)]
        .map(|(status, color)| (names::tr(host, &format!("hud.target.{status}"), &[]) + ":", color));
    let top = if data.config.hud_details { 4 } else { 6 };
    for (i, line) in lines.iter().enumerate() {
        let available = width - 16;
        let line = if measure(host, line) > available {
            let room = (available - measure(host, "...")).max(0);
            super::screens::clip_with(&|t| measure(host, t) as f32, line, room as f32) + "..."
        } else {
            line.clone()
        };
        let mut color = if i == 1 {
            accent
        } else if i == lines.len() - 1 {
            0xFFB8_BDC5
        } else {
            0xFFF1_F1F1
        };
        for (prefix, c) in &highlights {
            if line.starts_with(prefix.as_str()) {
                color = *c;
            }
        }
        let row = (top + i as i32 * row_height(data)) as f32;
        use mod_api::client::hud_layout::{GuiDraw, PoseOp};
        let scale = sx.min(sy);
        let _ = draw.gui_paint(&[
            GuiDraw::Push(vec![PoseOp::Translate(x + 8.0 * sx, y + row * sy), PoseOp::Scale(scale, scale)]),
            GuiDraw::Text { text: Text::literal(line), x: 0, y: 0, color, shadow: true },
            GuiDraw::Pop,
        ]);
    }
}

pub(crate) fn found_notice(host: &dyn ClientHost, draw: &mut dyn DrawContext, text: &str) {
    let width = draw.size()[0];
    let w = (width - 12.0).clamp(16.0, 188.0);
    let x = width - w - 6.0;
    let label = names::tr(host, "hud.found", &[]);
    let detail = super::screens::clip_with(&|s| draw.text_width(s), text, w - 12.0);
    draw.fill([x, 6.0, w, 28.0], 0xF020_2020);
    draw.text(&label, [x + 6.0, 11.0], 0xFF8D_D99B, true);
    draw.text(&detail, [x + 6.0, 22.0], 0xFFFF_FFFF, true);
}
