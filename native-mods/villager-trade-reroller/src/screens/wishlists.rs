//! `WishlistsScreen`.

use mod_api::{ClientHost, DrawContext, Text};

use super::{clip_with, rect, text, Action, Nav, Ui, View};
use crate::access::Access;
use crate::config::{self, Wishlist};
use crate::names;
use crate::{Data, Effect};

#[derive(Default)]
pub(crate) struct WishlistsScreen {
    ui: Ui,
    message: Option<&'static str>,
    selected: Option<usize>,
    page: usize,
}

fn all(data: &Data) -> Vec<Wishlist> {
    let mut all = config::starters();
    all.extend(data.config.wishlists.iter().cloned());
    all
}

impl WishlistsScreen {
    fn rows(&self) -> usize {
        ((self.ui.size[1] as i32 - 142) / 24).max(1) as usize
    }
    fn draft(&self) -> String {
        self.ui.value("name").unwrap_or_default()
    }

    fn keep(&mut self, data: &mut Data, list: Wishlist) {
        data.config.wishlists.push(list);
        data.effects.push(Effect::Save);
        self.message = Some("wishlists.saved");
    }

    /// `attempt`: false shows "wishlists.invalid".
    fn attempt(&mut self, action: Action, data: &mut Data, host: &dyn ClientHost) -> Option<Nav> {
        let picked = self.selected.and_then(|i| all(data).into_iter().nth(i));
        let room = data.config.wishlists.len() < 100;
        match action {
            Action::Save if room => {
                let list = config::capture(&self.draft(), &data.config.workstation, &data.config.targets).ok()?;
                self.keep(data, list);
            }
            Action::Import if room => {
                let clipboard = host.clipboard_text().unwrap_or_default();
                let list = config::parse(&clipboard).ok()?;
                self.keep(data, list);
            }
            Action::Export => {
                let json = config::export(&picked?).ok()?;
                if !host.set_clipboard_text(&json) {
                    return None;
                }
                self.message = Some("wishlists.copied");
            }
            Action::Add => {
                let p = picked?;
                if data.config.targets.len() + p.targets.len() > 100 {
                    return None;
                }
                data.config.targets.extend(p.targets.iter().map(config::criteria));
                data.config.workstation = p.workstation;
                data.setup.clear(&mut data.controller);
                data.config.clear_lectern();
                data.effects.push(Effect::Save);
                return Some(Nav::Pop);
            }
            Action::Duplicate if room => {
                let mut p = config::parse(&config::export(&picked?).ok()?).ok()?;
                let draft = self.draft();
                p.name = if !draft.trim().is_empty() && draft != p.name {
                    draft
                } else {
                    let measure = |s: &str| host.text_width(&Text::literal(s)).map_or(0.0, |w| w as f32);
                    format!("{} (copy)", clip_with(&measure, &p.name, 140.0))
                };
                p.name = p.name.chars().take(48).collect();
                self.keep(data, p);
            }
            _ => return None,
        }
        Some(Nav::Stay)
    }
}

impl View for WishlistsScreen {
    fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }

    fn layout(&mut self, host: &dyn ClientHost, data: &Data, size: [f32; 2]) {
        self.ui.size = size;
        let (width, height) = (size[0] as i32, size[1] as i32);
        let all = all(data);
        self.ui.begin();
        self.ui.field("name", rect(8, 28, width - 16, 20), 48, "");
        let rows = self.rows();
        let from = self.page * rows;
        let measure = |s: &str| host.text_width(&Text::literal(s)).map_or(0.0, |w| w as f32);
        for i in from..all.len().min(from + rows) {
            let mark = if self.selected == Some(i) { "✓ " } else { "" };
            let label = format!("{mark}{}", clip_with(&measure, &all[i].name, (width - 64) as f32));
            let y = 54 + (i - from) as i32 * 24;
            self.ui.button(rect(8, y, width - 16, 20), Text::literal(label), Action::Choose(i), true);
        }
        let w = (width - 24) / 3;
        let (second, third) = (12 + w, 16 + 2 * w);
        let picked = self.selected.is_some_and(|i| i < all.len());
        self.ui.key(rect(8, height - 80, w, 20), "wishlists.save", Action::Save, true);
        self.ui.key(rect(second, height - 80, w, 20), "wishlists.import", Action::Import, true);
        self.ui.key(rect(third, height - 80, w, 20), "wishlists.export", Action::Export, picked);
        self.ui.key(rect(8, height - 56, w, 20), "wishlists.add", Action::Add, picked);
        self.ui.key(rect(second, height - 56, w, 20), "wishlists.duplicate", Action::Duplicate, picked);
        self.ui.key(rect(third, height - 56, w, 20), "button.done", Action::Done, true);
        self.ui.key(rect(8, height - 28, 70, 20), "picker.previous", Action::Previous, self.page > 0);
        self.ui.key(rect(82, height - 28, 70, 20), "picker.next", Action::Next, from + rows < all.len());
        self.ui.end(host);
    }

    fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, _data: &mut Data, mouse: [f32; 2]) {
        super::background(host, draw);
        let [width, height] = draw.size();
        let (width, height) = (width as i32, height as i32);
        if let Err(e) = self.ui.widgets.draw(draw, host, mouse) {
            eprintln!("[Reroller] buttons not drawn: {e:?}");
        }
        self.ui.hint(draw, "name", &names::tr(host, "wishlists.name", &[]));
        draw.text(&names::tr(host, "wishlists.title", &[]), [8.0, 8.0], 0xFFFF_CC66, true);
        let message = names::tr(host, self.message.unwrap_or("wishlists.note"), &[]);
        text(draw, &message, 8, height - 94, width - 16, 0xFFDD_DDDD);
    }

    // Java reads and writes the clipboard on the next tick; Horizon only allows it during the input.
    fn input(&mut self, host: &dyn ClientHost, data: &mut Data) {
        let clipboard = |a: &Action| matches!(a, Action::Import | Action::Export);
        let now: Vec<Action> = self.ui.pending.iter().copied().filter(clipboard).collect();
        self.ui.pending.retain(|a| !clipboard(a));
        for action in now {
            self.ui.dirty = true;
            if self.attempt(action, data, host).is_none() {
                self.message = Some("wishlists.invalid");
            }
        }
    }

    fn pressed(&mut self, action: Action, data: &mut Data, game: &mut dyn Access) -> Nav {
        self.ui.dirty = true;
        match action {
            Action::Choose(i) => {
                if let Some(p) = all(data).get(i) {
                    self.selected = Some(i);
                    self.ui.set_value("name", &p.name);
                }
                Nav::Stay
            }
            Action::Done => Nav::Pop,
            Action::Previous => {
                self.page = self.page.saturating_sub(1);
                Nav::Stay
            }
            Action::Next => {
                self.page += 1;
                Nav::Stay
            }
            _ => self.attempt(action, data, game.host()).unwrap_or_else(|| {
                self.message = Some("wishlists.invalid");
                Nav::Stay
            }),
        }
    }
}
