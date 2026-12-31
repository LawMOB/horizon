//! `SetupScreen`.

use mod_api::{ClientHost, DrawContext, Text};

use super::{rect, text, Action, Nav, Ui, View};
use crate::access::{Access, Villager};
use crate::names;
use crate::setup::{self, Candidate};
use crate::Data;

pub(crate) struct SetupScreen {
    ui: Ui,
    villager: Villager,
    candidates: Vec<Candidate>,
    page: usize,
    selected: Option<usize>,
    preview: bool,
    preview_ticks: i32,
    error: bool,
}

impl SetupScreen {
    pub fn new(villager: Villager, candidates: Vec<Candidate>) -> Self {
        let selected = (candidates.len() == 1).then_some(0);
        Self { ui: Ui::default(), villager, candidates, page: 0, selected, preview: false, preview_ticks: 0, error: false }
    }
    fn rows(&self) -> usize {
        ((self.ui.size[1] as i32 - 120) / 24).max(1) as usize
    }
}

impl View for SetupScreen {
    fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }
    fn pauses(&self) -> bool {
        false
    }

    fn layout(&mut self, host: &dyn ClientHost, _data: &Data, size: [f32; 2]) {
        self.ui.size = size;
        let (width, height) = (size[0] as i32, size[1] as i32);
        let half = (width - 20) / 2;
        self.ui.begin();
        if self.preview {
            self.ui.key(rect(8, height - 28, half, 20), "setup.confirm", Action::Confirm, true);
            self.ui.key(rect(12 + half, height - 28, half, 20), "picker.previous", Action::Back, true);
            self.ui.end(host);
            return;
        }
        let rows = self.rows();
        let from = self.page * rows;
        for i in from..self.candidates.len().min(from + rows) {
            let mark = if self.selected == Some(i) { "✓ " } else { "" };
            let label = format!("{mark}{}", setup::label(host, &self.candidates[i]));
            let y = 66 + (i - from) as i32 * 24;
            self.ui.button(rect(8, y, width - 16, 20), Text::literal(label), Action::Choose(i), true);
        }
        let any = self.selected.is_some();
        self.ui.key(rect(8, height - 48, 68, 20), "picker.previous", Action::Previous, self.page > 0);
        self.ui.key(rect(80, height - 48, 68, 20), "picker.next", Action::Next, from + rows < self.candidates.len());
        self.ui.key(rect(width - 156, height - 48, 148, 20), "setup.preview", Action::Preview, any);
        self.ui.key(rect(8, height - 24, half, 20), "setup.confirm", Action::Confirm, any);
        self.ui.key(rect(12 + half, height - 24, half, 20), "button.cancel", Action::Cancel, true);
        self.ui.end(host);
    }

    fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, _data: &mut Data, mouse: [f32; 2]) {
        let [width, height] = draw.size();
        if self.preview {
            // `isInGameUi`: the see-through gradient, so the highlighted block stays in view.
            draw.fill_gradient([0.0, 0.0, width, height], 0xC010_1010, 0xD010_1010);
        } else {
            super::background(host, draw);
        }
        let width = width as i32;
        if let Err(e) = self.ui.widgets.draw(draw, host, mouse) {
            eprintln!("[Reroller] buttons not drawn: {e:?}");
        }
        let tr = |key: &str| names::tr(host, key, &[]);
        if self.preview {
            draw.fill([4.0, 4.0, width as f32 - 8.0, 22.0], 0xCC10_1418);
            text(draw, &tr("setup.preview_note"), 8, 10, width - 16, 0xFFFF_FFFF);
            return;
        }
        draw.text(&tr("setup.title"), [8.0, 8.0], 0xFFFF_CC66, true);
        let line = tr(if self.candidates.is_empty() { "setup.none" } else { "setup.note" });
        text(draw, &line, 8, 26, width - 16, 0xFFFF_FFFF);
        text(draw, &tr("setup.ownership"), 8, 40, width - 16, 0xFFBB_BBBB);
        if self.error {
            text(draw, &tr("setup.changed"), 8, 54, width - 16, 0xFFFF_7777);
        }
    }

    fn pressed(&mut self, action: Action, data: &mut Data, game: &mut dyn Access) -> Nav {
        self.ui.dirty = true;
        match action {
            Action::Choose(i) if i < self.candidates.len() => {
                self.selected = Some(i);
                data.setup.preview(Some(self.villager.id), self.candidates[i].pos);
            }
            Action::Previous => self.page = self.page.saturating_sub(1),
            Action::Next => self.page += 1,
            Action::Preview => {
                if let Some(i) = self.selected {
                    data.setup.preview(Some(self.villager.id), self.candidates[i].pos);
                    self.preview = true;
                }
            }
            Action::Back => self.preview = false,
            Action::Confirm => {
                if let Some(i) = self.selected
                    && setup::confirm(data, game, self.villager.id, self.candidates[i])
                {
                    return Nav::Replace(Box::new(super::list::ListScreen::default()));
                }
                self.error = true;
                self.preview = false;
            }
            Action::Cancel => return Nav::Pop,
            _ => {}
        }
        Nav::Stay
    }

    fn tick(&mut self, data: &mut Data, _game: &mut dyn Access) -> Nav {
        if self.preview
            && let Some(i) = self.selected
        {
            if self.preview_ticks % 40 == 0 {
                data.setup.preview(Some(self.villager.id), self.candidates[i].pos);
            }
            self.preview_ticks += 1;
        }
        Nav::Stay
    }
}
