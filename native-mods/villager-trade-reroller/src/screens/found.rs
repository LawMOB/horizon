//! `FoundTradeScreen`.

use mod_api::{ClientHost, DrawContext, Text};

use super::{icon, rect, text, Action, Nav, Ui, View};
use crate::access::Access;
use crate::config::{Kind, Status, Target};
use crate::controller;
use crate::names;
use crate::{Data, Effect};

#[derive(Default)]
pub(crate) struct FoundScreen {
    ui: Ui,
    page: usize,
}

/// The targets that have a result.
fn results(data: &Data) -> Vec<usize> {
    (0..data.config.targets.len()).filter(|i| data.config.targets[*i].best_price >= 0).collect()
}

fn lines(host: &dyn ClientHost, t: &Target) -> [String; 4] {
    let tr = |key: &str, args: &[&str]| names::tr(host, key, args);
    let book = t.kind == Kind::Enchantment;
    let quantity = t.best_quantity.to_string();
    let first = if book {
        tr("results.quantity", &[&quantity, &t.best_level.to_string()])
    } else {
        tr("results.item_quantity", &[&quantity])
    };
    let payment = names::name(host, if book { "minecraft:emerald" } else { &t.payment_item_id }, false);
    let mut price = tr("results.price", &[&t.best_price.to_string(), &payment]);
    if t.best_second_price > 0 {
        let second = names::name(host, if book { "minecraft:book" } else { &t.second_payment_item_id }, false);
        price.push_str(&format!(" + {} {second}", t.best_second_price));
    }
    let previous = if t.previous_best_price < 0 {
        tr("results.first", &[])
    } else {
        tr("results.previous", &[&t.previous_best_price.to_string(), &t.previous_best_quantity.to_string()])
    };
    let status = tr(&format!("search.status.{}", t.status.name().to_lowercase()), &[]);
    [first, price, previous, status]
}

impl View for FoundScreen {
    fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }

    fn layout(&mut self, host: &dyn ClientHost, data: &Data, size: [f32; 2]) {
        self.ui.size = size;
        let (width, height) = (size[0] as i32, size[1] as i32);
        let count = results(data).len();
        self.page = self.page.min(count.saturating_sub(1));
        let w = (width - 20) / 2;
        self.ui.begin();
        self.ui.key(rect(8, height - 76, w, 20), "results.keep", Action::Keep, count > 0);
        self.ui.key(rect(12 + w, height - 76, w, 20), "search.continue", Action::Continue, count > 0);
        self.ui.key(rect(8, height - 52, 70, 20), "picker.previous", Action::Previous, self.page > 0);
        self.ui.key(rect(82, height - 52, 70, 20), "picker.next", Action::Next, self.page + 1 < count);
        let none_found = data.config.targets.iter().all(|t| t.status != Status::Found);
        self.ui.key(rect(156, height - 52, width - 164, 20), "results.next_villager", Action::NextVillager, none_found);
        self.ui.key(rect(8, height - 28, width - 16, 20), "button.done", Action::Done, true);
        self.ui.end(host);
    }

    fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, data: &mut Data, mouse: [f32; 2]) {
        super::background(host, draw);
        let [width, height] = draw.size();
        let (width, height) = (width as i32, height as i32);
        if let Err(e) = self.ui.widgets.draw(draw, host, mouse) {
            eprintln!("[Reroller] buttons not drawn: {e:?}");
        }
        draw.text(&names::tr(host, "results.title", &[]), [8.0, 8.0], 0xFFFF_CC66, true);
        if let Some(t) = results(data).get(self.page).map(|i| &data.config.targets[*i]) {
            let item = if t.kind == Kind::Enchantment { "minecraft:enchanted_book" } else { &t.item_id };
            icon(host, draw, item, 8, 30);
            text(draw, &names::found(host, t), 30, 34, width - 40, 0xFFFF_FFFF);
            for (i, line) in lines(host, t).iter().enumerate() {
                text(draw, line, 8, 56 + i as i32 * 14, width - 16, 0xFFDD_DDDD);
            }
        }
        text(draw, &names::tr(host, "results.lock_note", &[]), 8, height - 104, width - 16, 0xFFFF_CC66);
        text(draw, &names::tr(host, "results.action_note", &[]), 8, height - 90, width - 16, 0xFFBB_BBBB);
    }

    fn pressed(&mut self, action: Action, data: &mut Data, game: &mut dyn Access) -> Nav {
        match action {
            Action::Keep | Action::Continue => {
                if let Some(i) = results(data).get(self.page).copied() {
                    data.config.targets[i].status =
                        if action == Action::Keep { Status::Acquired } else { Status::Active };
                    data.effects.push(Effect::Save);
                    self.ui.dirty = true;
                }
                Nav::Stay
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
            Action::NextVillager => {
                controller::pause_for_config(data, game);
                data.setup.clear(&mut data.controller);
                data.config.clear_lectern();
                data.effects.push(Effect::Save);
                if game.vr_player().is_some() {
                    let key = data.key_name(game.host(), "set_position");
                    data.effects.push(Effect::Chat(Text::translate(
                        "villager-reroll.results.aim_next",
                        vec![Text::literal(key)],
                    )));
                }
                Nav::Clear
            }
            Action::Done => Nav::Pop,
            _ => Nav::Stay,
        }
    }
}
