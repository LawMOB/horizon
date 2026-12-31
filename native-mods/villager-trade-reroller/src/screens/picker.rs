//! `TradePickerScreen`.

use mod_api::{ClientHost, DrawContext, Text};

use super::{clip_with, icon, rect, text, Action, Nav, Ui, View};
use crate::access::Access;
use crate::config::{Kind, Target};
use crate::names::{self, Workstation};
use crate::Data;

struct Choice {
    label: String,
    icon: String,
    target: Target,
}

pub(crate) struct PickerScreen {
    ui: Ui,
    books: bool,
    enchantments: Vec<String>,
    trades: Vec<names::Entry>,
    visible: Vec<Choice>,
    page: usize,
}

impl PickerScreen {
    pub fn new(kind: Kind) -> Self {
        Self { ui: Ui::default(), books: kind == Kind::Enchantment, trades: Vec::new(), enchantments: Vec::new(), visible: Vec::new(), page: 0 }
    }
    fn count(&self) -> usize {
        ((self.ui.size[1] as i32 - 116) / 24).max(1) as usize
    }
    fn choices(&self, host: &dyn ClientHost) -> Vec<Choice> {
        if self.books {
            self.enchantments
                .iter()
                .map(|id| Choice {
                    label: names::name(host, id, true),
                    icon: "minecraft:enchanted_book".into(),
                    target: Target::book(id, 1, 64),
                })
                .collect()
        } else {
            self.trades.iter()
                .filter(|e| e.item != "minecraft:enchanted_book")
                .map(|e| Choice { label: e.label(host), icon: e.item.clone(), target: e.target() })
                .collect()
        }
    }
}

/// `TradeCatalog.enchantments`.
pub(crate) fn tradeable(game: &dyn Access) -> Vec<String> {
    let mut ids: Vec<String> =
        game.vr_enchantments().into_iter().filter(|e| e.tradeable).map(|e| e.id).collect();
    ids.sort();
    if ids.is_empty() {
        ids = names::VANILLA_ENCHANTMENTS
            .iter()
            .filter(|s| !["soul_speed", "swift_sneak", "wind_burst"].contains(s))
            .map(|s| format!("minecraft:{s}"))
            .collect();
    }
    ids
}

impl View for PickerScreen {
    fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }
    fn prepare(&mut self, data: &mut Data, game: &mut dyn Access) {
        if self.books {
            self.enchantments = tradeable(game);
        } else {
            self.trades = game.vr_catalog(Workstation::from(&data.config.workstation).profession);
        }
    }

    fn layout(&mut self, host: &dyn ClientHost, _data: &Data, size: [f32; 2]) {
        self.ui.size = size;
        let (width, height) = (size[0] as i32, size[1] as i32);
        let query = self.ui.value("search").unwrap_or_default().to_lowercase().trim().to_owned();
        self.ui.begin();
        self.ui.field("search", rect(8, 28, width - 16, 20), 128, "");
        self.visible = self
            .choices(host)
            .into_iter()
            .filter(|c| {
                c.label.to_lowercase().contains(&query)
                    || c.target.target_id().contains(&query)
                    || c.target.payment_item_id.contains(&query)
            })
            .collect();
        let count = self.count();
        let mut from = self.page * count;
        if from >= self.visible.len() && self.page > 0 {
            self.page = 0;
            from = 0;
        }
        let measure = |s: &str| host.text_width(&Text::literal(s)).map_or(0.0, |w| w as f32);
        for i in from..self.visible.len().min(from + count) {
            let label = clip_with(&measure, &self.visible[i].label, (width - 66) as f32);
            let y = 54 + (i - from) as i32 * 24;
            self.ui.button(rect(30, y, width - 38, 20), Text::literal(label), Action::Choose(i), true);
        }
        self.ui.key(rect(8, height - 52, 70, 20), "picker.previous", Action::Previous, self.page > 0);
        self.ui.key(rect(82, height - 52, 70, 20), "picker.next", Action::Next, from + count < self.visible.len());
        self.ui.key(rect(156, height - 52, width - 164, 20), "picker.custom", Action::Custom, true);
        self.ui.key(rect(8, height - 26, width - 16, 20), "button.cancel", Action::Cancel, true);
        self.ui.end(host);
    }

    fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, _data: &mut Data, mouse: [f32; 2]) {
        super::background(host, draw);
        let [width, height] = draw.size();
        let (width, height) = (width as i32, height as i32);
        if let Err(e) = self.ui.widgets.draw(draw, host, mouse) {
            eprintln!("[Reroller] buttons not drawn: {e:?}");
        }
        self.ui.hint(draw, "search", &names::tr(host, "picker.search", &[]));
        let title = names::tr(host, if self.books { "picker.books" } else { "picker.trades" }, &[]);
        draw.text(&title, [8.0, 8.0], 0xFFFF_CC66, true);
        let count = self.count();
        let from = self.page * count;
        for i in from..self.visible.len().min(from + count) {
            icon(host, draw, &self.visible[i].icon, 9, 56 + (i - from) as i32 * 24);
        }
        if self.visible.is_empty() {
            draw.text(&names::tr(host, "picker.empty", &[]), [8.0, 58.0], 0xFFBB_BBBB, true);
        }
        text(draw, &names::tr(host, "picker.note", &[]), 8, height - 65, width - 16, 0xFFBB_BBBB);
    }

    fn pressed(&mut self, action: Action, _data: &mut Data, _game: &mut dyn Access) -> Nav {
        let editor = super::target_edit::TargetEditScreen::unsaved;
        match action {
            Action::Choose(i) => match self.visible.get(i) {
                Some(c) => Nav::Replace(Box::new(editor(c.target.clone()))),
                None => Nav::Stay,
            },
            Action::Custom => {
                let mut t = Target::book("", 1, 64);
                t.kind = if self.books { Kind::Enchantment } else { Kind::Item };
                Nav::Replace(Box::new(editor(t)))
            }
            Action::Previous => {
                self.page = self.page.saturating_sub(1);
                self.ui.dirty = true;
                Nav::Stay
            }
            Action::Next => {
                self.page += 1;
                self.ui.dirty = true;
                Nav::Stay
            }
            Action::Cancel => Nav::Pop,
            _ => Nav::Stay,
        }
    }

    fn changed(&mut self, _field: &'static str, _host: &dyn ClientHost) {
        self.page = 0;
        self.ui.dirty = true;
    }
}
