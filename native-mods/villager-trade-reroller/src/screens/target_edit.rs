//! `TargetEditScreen`.

use mod_api::{ClientHost, DrawContext};

use super::{icon, rect, text, Action, Nav, Ui, View};
use crate::access::Access;
use crate::config::{Kind, Status, Target};
use crate::names;
use crate::{Data, Effect};

enum Which {
    Saved(usize),
    Unsaved(Box<Target>),
}

pub(crate) struct TargetEditScreen {
    ui: Ui,
    which: Which,
    items: Vec<String>,
    ids: Vec<String>,
    suggestions: Vec<String>,
    owner: Option<&'static str>,
    drop: [f32; 3],
    error: bool,
}

impl TargetEditScreen {
    pub fn new(index: usize) -> Self {
        Self::of(Which::Saved(index))
    }
    pub fn unsaved(target: Target) -> Self {
        Self::of(Which::Unsaved(Box::new(target)))
    }
    fn of(which: Which) -> Self {
        Self {
            ui: Ui::default(),
            which,
            items: Vec::new(),
            ids: Vec::new(),
            suggestions: Vec::new(),
            owner: None,
            drop: [0.0; 3],
            error: false,
        }
    }
    fn target(&self, data: &Data) -> Target {
        match &self.which {
            Which::Saved(i) => data.config.targets.get(*i).cloned().unwrap_or_default(),
            Which::Unsaved(t) => (**t).clone(),
        }
    }

    /// `save`: reads the fields into the target, adding it to the list; false when they are invalid.
    fn save(&mut self, host: &dyn ClientHost, data: &mut Data) -> bool {
        let mut target = self.target(data);
        let enchantment = target.kind == Kind::Enchantment;
        let value = |name: &str| self.ui.value(name).unwrap_or_default();
        let checked = (|| {
            let id = names::identifier(&names::resolve(host, &value("id"), &self.ids, enchantment))?;
            if !self.ids.contains(&id) {
                return None;
            }
            let level = positive(&value("level"))?;
            let cost = positive(&value("price"))?;
            let mut pay = target.payment_item_id.clone();
            let mut second = target.second_payment_item_id.clone();
            let mut second_max = target.max_second_payment;
            if !enchantment {
                pay = names::identifier(&names::resolve(host, &value("payment"), &self.items, false))?;
                if !self.items.contains(&pay) {
                    return None;
                }
                second = names::resolve(host, &value("second"), &self.items, false);
                if !second.is_empty() {
                    second = names::identifier(&second)?;
                    if !self.items.contains(&second) {
                        return None;
                    }
                }
                second_max = positive(&value("second_max"))?;
            }
            Some((id, level, cost, pay, second, second_max))
        })();
        let Some((id, level, cost, pay, second, second_max)) = checked else {
            self.error = true;
            return false;
        };
        let old_level = if enchantment { target.min_level } else { target.min_quantity };
        if id != target.target_id()
            || cost != target.max_emerald_cost
            || level != old_level
            || pay != target.payment_item_id
            || second != target.second_payment_item_id
            || second_max != target.max_second_payment
        {
            target.reset();
        }
        if enchantment {
            target.enchantment_id = id;
            target.min_level = level;
        } else {
            target.item_id = id;
            target.min_quantity = level;
        }
        target.max_emerald_cost = cost;
        target.payment_item_id = pay;
        target.second_payment_item_id = second;
        target.max_second_payment = second_max;
        match &self.which {
            Which::Saved(i) if *i < data.config.targets.len() => data.config.targets[*i] = target,
            _ => {
                data.config.targets.push(target);
                self.which = Which::Saved(data.config.targets.len() - 1);
            }
        }
        data.effects.push(Effect::Save);
        true
    }

    /// `layoutSuggestions`: at most five rows below the field, or above it near the footer.
    fn lay_suggestions(&mut self) {
        let height = self.ui.size[1] as i32;
        let field = self
            .owner
            .filter(|o| self.ui.focused_field() == Some(*o))
            .and_then(|o| self.ui.field_id(o))
            .and_then(|id| self.ui.widgets.text_field(id))
            .map(|f| f.rect);
        let Some([x, y, w, _]) = field else {
            self.suggestions.clear();
            return;
        };
        self.suggestions.truncate(((height - 96) / 20).max(0) as usize);
        let count = self.suggestions.len() as f32;
        let mut top = y + 22.0;
        if top + count * 20.0 > (height - 70) as f32 {
            top = (y - count * 20.0 - 2.0).max(18.0);
        }
        self.drop = [x, top, w];
    }
}

fn positive(text: &str) -> Option<i32> {
    // `String.trim` strips everything up to a space.
    text.trim_matches(|c: char| c <= ' ').parse().ok().filter(|n| (1..=9999).contains(n))
}

impl View for TargetEditScreen {
    fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }
    fn prepare(&mut self, data: &mut Data, game: &mut dyn Access) {
        self.items = game.vr_item_ids();
        self.items.sort();
        self.ids = if self.target(data).kind == Kind::Item {
            self.items.clone()
        } else {
            let mut ids: Vec<String> = game.vr_enchantments().into_iter().map(|e| e.id).collect();
            if ids.is_empty() {
                ids = names::VANILLA_ENCHANTMENTS.iter().map(|s| format!("minecraft:{s}")).collect();
            }
            ids.sort();
            ids
        };
    }

    fn layout(&mut self, host: &dyn ClientHost, data: &Data, size: [f32; 2]) {
        self.ui.size = size;
        let (width, height) = (size[0] as i32, size[1] as i32);
        let t = self.target(data);
        let item = t.kind == Kind::Item;
        let col = (width - 24) / 2;
        self.suggestions.clear();
        self.ui.begin();
        self.ui.field("id", rect(8, 32, width - 16, 20), 256, t.target_id());
        let level = if item { t.min_quantity } else { t.min_level };
        self.ui.field("level", rect(8, 66, col, 20), 256, &level.to_string());
        self.ui.field("price", rect(16 + col, 66, col, 20), 256, &t.max_emerald_cost.to_string());
        if item {
            self.ui.field("payment", rect(8, 100, width - 16, 20), 256, &t.payment_item_id);
            self.ui.field("second", rect(8, 134, col, 20), 256, &t.second_payment_item_id);
            self.ui.field("second_max", rect(16 + col, 134, col, 20), 256, &t.max_second_payment.to_string());
        }
        let bw = (width - 24) / 3;
        let (second, third) = (12 + bw, 16 + 2 * bw);
        self.ui.key(rect(8, height - 66, bw, 20), "search.continue", Action::Finish(Status::Active, false), true);
        self.ui.key(rect(second, height - 66, bw, 20), "search.acquired", Action::Finish(Status::Acquired, false), true);
        self.ui.key(rect(third, height - 66, bw, 20), "search.ignore", Action::Finish(Status::Ignored, false), true);
        self.ui.key(rect(8, height - 42, bw, 20), "search.reset", Action::Finish(Status::Active, true), true);
        self.ui.key(rect(second, height - 42, bw, 20), "button.done", Action::Done, true);
        self.ui.key(rect(third, height - 42, bw, 20), "button.cancel", Action::Cancel, true);
        self.ui.end(host);
    }

    fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, data: &mut Data, mouse: [f32; 2]) {
        super::background(host, draw);
        let [width, height] = draw.size();
        let (width, height) = (width as i32, height as i32);
        if let Err(e) = self.ui.widgets.draw(draw, host, mouse) {
            eprintln!("[Reroller] fields not drawn: {e:?}");
        }
        let t = self.target(data);
        let item = t.kind == Kind::Item;
        let tr = |key: &str, args: &[&str]| names::tr(host, key, args);
        let title = tr(if item { "button.add_item" } else { "button.add_enchantment" }, &[]);
        draw.text(&title, [8.0, 6.0], 0xFFFF_AA00, true);
        let col = (width - 24) / 2;
        let mut labels = vec![
            (if item { "search.output" } else { "editbox.enchantment_id" }, 8, 22),
            (if item { "search.quantity" } else { "editbox.min_level" }, 8, 56),
            ("search.max_price", 16 + col, 56),
        ];
        if item {
            labels.extend([("search.payment", 8, 90), ("search.second", 8, 124), ("search.second_max", 16 + col, 124)]);
        }
        for (key, x, y) in labels {
            text(draw, &tr(key, &[]), x, y, col, 0xFFAA_AAAA);
        }
        let mut result = if t.best_price < 0 {
            tr("search.no_best", &[])
        } else {
            tr("search.best", &[&t.best_price.to_string(), &t.best_quantity.to_string()])
        };
        if !item && t.best_price == 1 {
            result.push_str(" | ");
            result.push_str(&tr("search.lowest", &[]));
        }
        if !item && t.vanilla_base_minimum > 0 {
            let key = if t.best_price <= t.vanilla_base_minimum { "search.base_reached" } else { "search.base_minimum" };
            text(draw, &tr(key, &[&t.vanilla_base_minimum.to_string()]), 8, 100, width - 16, 0xFF88_DD88);
            text(draw, &tr("search.base_note", &[]), 8, 114, width - 16, 0xFFAA_AAAA);
        }
        if self.error {
            text(draw, &tr("search.invalid", &[]), 8, height - 78, width - 16, 0xFFFF_5555);
        } else {
            text(draw, &result, 8, height - 78, width - 16, 0xFFFF_CC66);
        }
        text(draw, &tr("search.help", &[]), 8, height - 14, width - 16, 0xFFAA_AAAA);
        self.lay_suggestions();
        if self.suggestions.is_empty() {
            return;
        }
        let [x, top, w] = self.drop;
        let h = self.suggestions.len() as f32 * 20.0;
        draw.fill([x - 1.0, top - 1.0, w + 2.0, h + 2.0], 0xFF22_2222);
        let enchantment = self.owner == Some("id") && !item;
        for (i, id) in self.suggestions.iter().enumerate() {
            let y = top + i as f32 * 20.0;
            if mouse[0] >= x && mouse[0] < x + w && mouse[1] >= y && mouse[1] < y + 20.0 {
                draw.fill([x, y, w, 20.0], 0xFF44_5577);
            }
            let item = if enchantment { "minecraft:enchanted_book" } else { id.as_str() };
            icon(host, draw, item, x as i32 + 2, y as i32 + 2);
            text(draw, &names::name(host, id, enchantment), x as i32 + 22, y as i32 + 6, w as i32 - 26, 0xFFFF_FFFF);
        }
    }

    fn pressed(&mut self, action: Action, data: &mut Data, game: &mut dyn Access) -> Nav {
        match action {
            Action::Finish(status, reset) => {
                if !self.save(game.host(), data) {
                    return Nav::Stay;
                }
                if let Which::Saved(i) = self.which {
                    let t = &mut data.config.targets[i];
                    if reset {
                        t.reset();
                    } else {
                        t.status = status;
                    }
                    data.effects.push(Effect::Save);
                }
                Nav::Pop
            }
            Action::Done => {
                if self.save(game.host(), data) {
                    Nav::Pop
                } else {
                    Nav::Stay
                }
            }
            Action::Cancel => Nav::Pop,
            _ => Nav::Stay,
        }
    }

    /// `suggest`: empty and partial input is fine while typing.
    fn changed(&mut self, field: &'static str, host: &dyn ClientHost) {
        let candidates = match field {
            "id" => &self.ids,
            "payment" | "second" => &self.items,
            _ => return,
        };
        self.owner = Some(field);
        let query = self.ui.value(field).unwrap_or_default().trim().to_lowercase();
        // The target's kind decides how "id" names are shown: its candidates are not items then.
        let enchantment = field == "id" && self.ids != self.items;
        self.suggestions = if query.is_empty() || candidates.contains(&query) {
            Vec::new()
        } else {
            candidates.iter().filter(|s| names::matches(host, s, &query, enchantment)).take(5).cloned().collect()
        };
    }

    fn click(&mut self, _host: &dyn ClientHost, _data: &mut Data, at: [f32; 2], button: i32) -> bool {
        self.lay_suggestions();
        let [x, top, w] = self.drop;
        let index = ((at[1] - top) / 20.0).floor();
        if button == 0 && at[0] >= x && at[0] < x + w && index >= 0.0 && (index as usize) < self.suggestions.len() {
            let value = self.suggestions[index as usize].clone();
            if let Some(owner) = self.owner {
                self.ui.set_value(owner, &value);
            }
            self.suggestions.clear();
            return true;
        }
        self.suggestions.clear();
        false
    }
}
