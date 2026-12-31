//! `OptionDescriptionWidget` and `DescriptionWithName`.

use mod_api::Text;

use crate::api::OptionDescription;
use crate::controllers::WHITE;
use crate::gfx::{Cx, Dim, Gfx, LINE_HEIGHT, styled};

const AUTO_SCROLL_TIMER: u64 = 1500;
/// Lines a second.
const AUTO_SCROLL_SPEED: f32 = 1.0;

#[derive(Default)]
pub struct OptionDescriptionWidget {
    description: Option<(Text, OptionDescription)>,
    wrapped: Option<(i32, Vec<Text>)>,
    pub dim: Dim,
    target_scroll: f32,
    current_scroll: f32,
    max_scroll: i32,
    last_interaction: u64,
    scrolling_backward: bool,
}

impl OptionDescriptionWidget {
    pub fn new(dim: Dim) -> Self {
        OptionDescriptionWidget { dim, ..Self::default() }
    }
    /// `setOptionDescription(DescriptionWithName.of(name, description))`: the name in bold.
    pub fn set(&mut self, cx: &Cx, name: Text, description: OptionDescription) {
        // Each frame over an option sets it again; the same text needs no new wrapping.
        if self.description.as_ref().is_none_or(|(_, d)| d.text != description.text) {
            self.wrapped = None;
        }
        self.description = Some((styled(name, |s| s.bold = Some(true)), description));
        self.target_scroll = 0.0;
        self.current_scroll = 0.0;
        self.last_interaction = cx.host.millis();
    }
    pub fn render(&mut self, g: &mut Gfx) {
        let Some((name, description)) = &self.description else { return };
        self.current_scroll += (self.target_scroll - self.current_scroll) * (g.a * 0.5);
        let d = self.dim;
        let mut y = d.y;
        if g.cx.width(name) > d.width {
            g.scrolling_text(name, d.x, d.x_limit(), y, y + LINE_HEIGHT, WHITE);
        } else {
            g.text(name, d.x, y, WHITE);
        }
        y += 5 + LINE_HEIGHT;
        let clipped = g.enable_scissor(d.x, y, d.x_limit(), d.y_limit());
        y -= self.current_scroll as i32;
        if let Some(image) = &description.image {
            y += image.render(g, d.x, y, d.width) + 5;
        }
        if self.wrapped.as_ref().is_none_or(|(w, _)| *w != d.width) {
            self.wrapped = Some((d.width, g.cx.split(&description.text, d.width)));
        }
        for line in self.wrapped.iter().flat_map(|(_, lines)| lines) {
            g.text(line, d.x, y, WHITE);
            y += LINE_HEIGHT;
        }
        if clipped {
            g.disable_scissor();
        }
        self.max_scroll = (y + self.current_scroll as i32 - d.y - d.height).max(0);
        if g.mouse_over(d) {
            self.last_interaction = g.cx.host.millis();
        }
    }
    pub fn mouse_scrolled(&mut self, cx: &Cx, x: f64, y: f64, vertical: f64) -> bool {
        if !self.dim.contains(x, y) {
            return false;
        }
        self.target_scroll = (self.target_scroll - (vertical as i32 * 10) as f32).clamp(0.0, self.max_scroll as f32);
        self.last_interaction = cx.host.millis();
        true
    }
    pub fn tick(&mut self, cx: &Cx) {
        if let Some(image) = self.description.as_ref().and_then(|(_, d)| d.image.as_ref()) {
            image.tick();
        }
        let now = cx.host.millis();
        if self.max_scroll <= 0 || now.saturating_sub(self.last_interaction) <= AUTO_SCROLL_TIMER {
            return;
        }
        let mut px = AUTO_SCROLL_SPEED / 20.0 * LINE_HEIGHT as f32;
        if self.scrolling_backward {
            px = -px;
            if self.target_scroll + px < 0.0 {
                self.scrolling_backward = false;
                self.last_interaction = now;
            }
        } else if self.target_scroll + px > self.max_scroll as f32 {
            self.scrolling_backward = true;
            self.last_interaction = now;
        }
        self.target_scroll = (self.target_scroll + px).clamp(0.0, self.max_scroll as f32);
    }
}
