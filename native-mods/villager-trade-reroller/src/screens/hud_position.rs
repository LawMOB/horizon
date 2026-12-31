//! `HudPositionScreen`: position, size and snapping are drafts until Done is clicked.

use mod_api::{ClientHost, DrawContext, Text};

use super::{rect, text, Action, Nav, Ui, View};
use crate::access::Access;
use crate::config::valid_scale;
use crate::controller;
use crate::hud::{self, Scales};
use crate::names;
use crate::{Data, Effect};

#[derive(Default)]
pub(crate) struct HudPositionScreen {
    ui: Ui,
    ready: bool,
    px: f64,
    py: f64,
    scale: f64,
    scale_x: f64,
    scale_y: f64,
    snap: bool,
    axis: u8,
    grab: Option<[f64; 2]>,
    /// The preview panel's size, from the last frame.
    panel: [i32; 2],
}

/// Snap within eight GUI pixels of either edge or the centre; otherwise drag freely.
pub(crate) fn aligned_fraction(value: f64, travel: i32, snap: bool) -> f64 {
    let value = value.clamp(0.0, 1.0);
    if snap && travel > 0 {
        let nearest = (value * 2.0).round() / 2.0;
        if (value - nearest).abs() * f64::from(travel) <= 8.0 {
            return nearest;
        }
    }
    value
}

fn canvas_height(height: i32) -> i32 {
    (height - 100).max(40)
}

impl HudPositionScreen {
    fn selected(&self) -> f64 {
        match self.axis {
            0 => self.scale,
            1 => self.scale_x,
            _ => self.scale_y,
        }
    }
    fn set_scale(&mut self, value: f64) {
        match self.axis {
            0 => self.scale = value,
            1 => self.scale_x = value,
            _ => self.scale_y = value,
        }
    }
    fn scales(&self) -> Scales {
        Scales { all: self.scale, x: self.scale_x, y: self.scale_y }
    }
    fn size(&self) -> (i32, i32) {
        (self.ui.size[0] as i32, self.ui.size[1] as i32)
    }
}

impl View for HudPositionScreen {
    fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }
    fn positions_hud(&self) -> bool {
        true
    }
    fn prepare(&mut self, data: &mut Data, game: &mut dyn Access) {
        if !self.ready {
            self.ready = true;
            let c = &data.config;
            self.px = c.hud_x;
            self.py = c.hud_y;
            self.scale = valid_scale(c.hud_scale);
            self.scale_x = valid_scale(c.hud_scale_x);
            self.scale_y = valid_scale(c.hud_scale_y);
            self.snap = c.hud_snap;
        }
        self.grab = None;
        controller::pause_for_config(data, game);
    }

    fn layout(&mut self, host: &dyn ClientHost, data: &Data, size: [f32; 2]) {
        self.ui.size = size;
        let (width, height) = self.size();
        let details = data.config.hud_details;
        let count = if details { 4 } else { 3 };
        let w = ((width - 24) / count).min(100);
        let left = (width - count * w - (count - 1) * 4) / 2;
        self.ui.begin();
        self.ui.key(rect(left, height - 28, w, 20), "button.done", Action::Done, true);
        self.ui.key(rect(left + w + 4, height - 28, w, 20), "hud.reset_position", Action::ResetPosition, true);
        self.ui.key(rect(left + 2 * w + 8, height - 28, w, 20), "button.cancel", Action::Cancel, true);
        if details {
            self.ui.key(rect(left + 3 * w + 12, height - 28, w, 20), "hud.next_page", Action::NextPage, true);
        }
        let cw = ((width - 24) / 4).min(100);
        let cl = (width - 4 * cw - 12) / 2;
        let selected = self.selected();
        self.ui.key(rect(cl, height - 52, cw, 20), "hud.smaller", Action::Smaller, selected > 0.5);
        let percent = (selected * 100.0).round() as i64;
        let label = Text::translate("villager-reroll.hud.scale", vec![Text::literal(percent.to_string())]);
        self.ui.button(rect(cl + cw + 4, height - 52, cw, 20), label, Action::Scale, true);
        self.ui.key(rect(cl + 2 * cw + 8, height - 52, cw, 20), "hud.larger", Action::Larger, selected < 1.5);
        let snap = if self.snap { "hud.snap_on" } else { "hud.snap_off" };
        self.ui.key(rect(cl + 3 * cw + 12, height - 52, cw, 20), snap, Action::Snap, true);
        let axis = ["hud.axis_all", "hud.axis_width", "hud.axis_height"][usize::from(self.axis)];
        self.ui.key(rect(width / 2 - 100, height - 76, 200, 20), axis, Action::Axis, true);
        self.ui.end(host);
    }

    fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, data: &mut Data, mouse: [f32; 2]) {
        super::background(host, draw);
        let (width, height) = self.size();
        draw.fill([0.0, 0.0, width as f32, height as f32], 0x8810_1418);
        let canvas = canvas_height(height);
        if self.snap {
            for x in [6, width / 2, width - 6] {
                draw.fill([x as f32, 6.0, 1.0, (canvas - 12) as f32], 0x669D_BBCB);
            }
            for y in [6, canvas / 2, canvas - 6] {
                draw.fill([6.0, y as f32, (width - 12) as f32, 1.0], 0x669D_BBCB);
            }
        }
        let s = self.scales();
        self.panel = hud::panel_size(data, host, width, canvas, s);
        let lines = hud::lines(data, host, width, canvas, true, s);
        hud::draw_panel(data, host, draw, &lines, [self.px, self.py], 0xFF9D_BBCB, canvas, s);
        let hint = names::tr(host, if self.snap { "hud.snap_hint" } else { "hud.drag_hint" }, &[]);
        text(draw, &hint, 8, height - 92, width - 16, 0xFFFF_FFFF);
        if let Err(e) = self.ui.widgets.draw(draw, host, mouse) {
            eprintln!("[Reroller] buttons not drawn: {e:?}");
        }
    }

    fn pressed(&mut self, action: Action, data: &mut Data, _game: &mut dyn Access) -> Nav {
        self.ui.dirty = true;
        let change = |s: &mut Self, delta: f64| s.set_scale(valid_scale(((s.selected() + delta) * 100.0).round() / 100.0));
        match action {
            Action::Done => {
                let c = &mut data.config;
                c.hud_x = self.px;
                c.hud_y = self.py;
                c.hud_scale = self.scale;
                c.hud_scale_x = self.scale_x;
                c.hud_scale_y = self.scale_y;
                c.hud_snap = self.snap;
                data.effects.push(Effect::Save);
                return Nav::Pop;
            }
            Action::ResetPosition => (self.px, self.py) = (0.0, 0.0),
            Action::Cancel => return Nav::Pop,
            Action::NextPage => data.hud.next_page(),
            Action::Smaller => change(self, -0.05),
            Action::Scale => self.set_scale(1.0),
            Action::Larger => change(self, 0.05),
            Action::Snap => self.snap = !self.snap,
            Action::Axis => self.axis = (self.axis + 1) % 3,
            _ => {}
        }
        Nav::Stay
    }

    fn click_outside(&mut self, _host: &dyn ClientHost, _data: &mut Data, at: [f32; 2], button: i32) {
        let (width, height) = self.size();
        let x = hud::position(self.px, width, self.panel[0]);
        let y = hud::position(self.py, canvas_height(height), self.panel[1]);
        let (mx, my) = (f64::from(at[0]), f64::from(at[1]));
        if button == 0
            && mx >= f64::from(x)
            && mx < f64::from(x + self.panel[0])
            && my >= f64::from(y)
            && my < f64::from(y + self.panel[1])
        {
            self.grab = Some([mx - f64::from(x), my - f64::from(y)]);
        }
    }
    fn drag(&mut self, _data: &mut Data, at: [f32; 2], button: i32) -> bool {
        let (Some([gx, gy]), 0) = (self.grab, button) else { return false };
        let (width, height) = self.size();
        let travel_x = (width - self.panel[0] - 12).max(1);
        let travel_y = (canvas_height(height) - self.panel[1] - 12).max(1);
        self.px = aligned_fraction((f64::from(at[0]) - gx - 6.0) / f64::from(travel_x), travel_x, self.snap);
        self.py = aligned_fraction((f64::from(at[1]) - gy - 6.0) / f64::from(travel_y), travel_y, self.snap);
        true
    }
    fn release(&mut self, button: i32) {
        if button == 0 {
            self.grab = None;
        }
    }
}
