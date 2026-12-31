//! `ScrollableNavigationBar` over vanilla's `MenuTabBar` and `MenuTabButton`.

use mod_api::Text;

use crate::controllers::WHITE;
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, LINE_HEIGHT};

const HEIGHT: i32 = 24;
const NAV_BAR_MARGIN: i32 = 28;

pub struct Tab {
    pub title: Text,
    pub tooltip: Text,
    dim: Dim,
}

pub struct ScrollableNavigationBar {
    pub tabs: Vec<Tab>,
    width: i32,
    scroll: i32,
    max_scroll: i32,
    /// The tab button with the keyboard focus.
    pub focused: Option<usize>,
}

impl ScrollableNavigationBar {
    pub fn new(cx: &Cx, tabs: Vec<(Text, Text)>) -> Self {
        let tabs = tabs.into_iter().map(|(title, tooltip)| Tab { title, tooltip, dim: Dim::default() }).collect();
        let mut bar = ScrollableNavigationBar { tabs, width: cx.screen.width, scroll: 0, max_scroll: 0, focused: None };
        bar.arrange(cx);
        bar
    }
    pub fn arrange(&mut self, cx: &Cx) {
        let widths: Vec<i32> = self.tabs.iter().map(|t| cx.width(&t.title) + 20).collect();
        let (widths, x, max_scroll) = layout(&widths, self.width);
        self.max_scroll = max_scroll;
        let mut x = x - self.scroll;
        for (tab, w) in self.tabs.iter_mut().zip(widths) {
            tab.dim = Dim::new(x, 0, w, HEIGHT);
            x += w;
        }
    }
    fn set_scroll(&mut self, cx: &Cx, scroll: i32) {
        self.scroll = scroll.clamp(0, self.max_scroll);
        self.arrange(cx);
    }
    /// `ensureVisible`.
    pub fn ensure_visible(&mut self, cx: &Cx, tab: usize) {
        let d = self.tabs[tab].dim;
        if d.x < NAV_BAR_MARGIN {
            self.set_scroll(cx, self.scroll - (NAV_BAR_MARGIN - d.x));
        } else if d.x_limit() > self.width - NAV_BAR_MARGIN {
            self.set_scroll(cx, self.scroll + (d.x_limit() - (self.width - NAV_BAR_MARGIN)));
        }
    }
    pub fn is_mouse_over(&self, y: f64) -> bool {
        y <= HEIGHT as f64
    }
    pub fn mouse_scrolled(&mut self, cx: &Cx, horizontal: f64, vertical: f64) {
        self.set_scroll(cx, self.scroll - (vertical * 15.0) as i32 - (horizontal * 15.0) as i32);
    }
    /// The tab under the mouse.
    pub fn tab_at(&self, x: f64, y: f64) -> Option<usize> {
        self.tabs.iter().position(|t| t.dim.contains(x, y))
    }
    /// The tab a key chooses while the bar has the focus.
    pub fn key_target(&self, e: &KeyEvent, current: usize) -> Option<usize> {
        let count = self.tabs.len();
        if e.has_control_down() {
            if e.name() == "tab" {
                return Some(if e.has_shift_down() { current + count - 1 } else { current + 1 } % count);
            }
            return match e.name().parse::<usize>() {
                Ok(0) => Some(9.min(count - 1)),
                Ok(n) if n < 10 => Some((n - 1).min(count - 1)),
                _ => None,
            };
        }
        match e.name() {
            "left" => current.checked_sub(1),
            "right" => Some(current + 1).filter(|&n| n < count),
            _ => None,
        }
    }
    pub fn render(&mut self, g: &mut Gfx, current: usize) {
        let (first, last) = (self.tabs[0].dim.x, self.tabs[self.tabs.len() - 1].dim.x_limit());
        g.blit("gui/header_separator", 0, HEIGHT - 2, [0.0, 0.0], first, 2, [32, 2], WHITE);
        g.blit("gui/header_separator", last, HEIGHT - 2, [0.0, 0.0], self.width - last, 2, [32, 2], WHITE);
        for (i, tab) in self.tabs.iter().enumerate() {
            let d = tab.dim;
            let (selected, hovered) = (i == current, g.mouse_over(d));
            let highlighted = hovered || self.focused == Some(i);
            let sprite = match (selected, highlighted) {
                (true, true) => "widget/tab_selected_highlighted",
                (true, false) => "widget/tab_selected",
                (false, true) => "widget/tab_highlighted",
                (false, false) => "widget/tab",
            };
            g.blit_sprite(sprite, d.x, d.y, d.width, d.height);
            if selected {
                let texture = if g.cx.in_world { "gui/inworld_menu_background" } else { "gui/menu_background" };
                g.blit(texture, d.x + 2, d.y + 2, [0.0, 0.0], d.width - 4, d.height - 2, [32, 32], WHITE);
                let w = g.cx.width(&tab.title).min(d.width - 4);
                let x = d.x + (d.width - w) / 2;
                g.fill(x, d.y + d.height - 2, x + w, d.y + d.height - 1, WHITE);
            }
            let top = d.y + if selected { 0 } else { 3 };
            g.scrolling_text(&tab.title, d.x + 1, d.x_limit() - 1, top, d.y_limit(), WHITE);
            if hovered {
                g.tooltip.set(Some(tab.tooltip.clone()));
            }
        }
        let text_y = (HEIGHT - LINE_HEIGHT) / 2;
        if self.scroll < self.max_scroll - NAV_BAR_MARGIN {
            g.gradient_horizontal(self.width - 40, 0, self.width, HEIGHT, 0, 0xFF00_0000);
            g.text_shadow(&Text::literal("\u{2192}"), self.width - 10, text_y, WHITE, false);
        }
        if self.scroll > NAV_BAR_MARGIN {
            g.gradient_horizontal(0, 0, 40, HEIGHT, 0xFF00_0000, 0);
            g.text_shadow(&Text::literal("\u{2190}"), 5, text_y, WHITE, false);
        }
    }
}

/// Tab widths, the first tab's x before scrolling, and how far the bar scrolls.
fn layout(natural: &[i32], screen: i32) -> (Vec<i32>, i32, i32) {
    let room = screen - NAV_BAR_MARGIN * 2;
    let mut widths = natural.to_vec();
    let mut total: i32 = widths.iter().sum();
    if total < room {
        // Tabs smaller than an equal share of the bar grow by what the larger ones leave.
        let equal = room / widths.len() as i32;
        let small = widths.iter().filter(|&&w| w < equal).count() as i32;
        if small > 0 {
            let left = room - widths.iter().filter(|&&w| w >= equal).sum::<i32>();
            for w in widths.iter_mut().filter(|w| **w < equal) {
                *w = left / small;
            }
        }
        total = room;
    }
    (widths, ((screen - total) / 2).max(NAV_BAR_MARGIN), (total - room).max(0))
}

#[cfg(test)]
mod tests {
    use super::layout;

    #[test]
    fn equal_tabs_fill_the_bar() {
        assert_eq!(layout(&[50, 60], 256), (vec![100, 100], 28, 0));
    }

    #[test]
    fn long_bars_scroll() {
        assert_eq!(layout(&[150, 150], 256), (vec![150, 150], 28, 100));
    }
}
