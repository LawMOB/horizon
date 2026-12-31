//! `MerchantSearchPanel`: a modal search panel within the merchant screen; the trade menu stays open.

use mod_api::{ClientHost, DrawContext, Text};

use super::{clip_with, icon, rect, text, Action, Nav, Ui, View};
use crate::access::Access;
use crate::config::{self, Kind, Target};
use crate::controller;
use crate::names::{self, Workstation, WORKSTATIONS};
use crate::setup::{self, Candidate};
use crate::{Data, Effect};

#[derive(Clone)]
struct Choice {
    name: String,
    icon: String,
    target: Target,
}

pub(crate) struct Panel {
    ui: Ui,
    pub open: bool,
    villager: u32,
    station: &'static Workstation,
    container: i32,
    locked: bool,
    candidates: Vec<Candidate>,
    station_at: Option<usize>,
    enchantments: Vec<(String, u32)>,
    trades: Vec<names::Entry>,
    visible: Vec<Choice>,
    selected: Option<Choice>,
    page: usize,
    query: String,
    message: Option<(&'static str, Option<String>)>,
    focus_search: bool,
}

impl Panel {
    /// The panel of the merchant screen that just opened, when its villager is known.
    pub fn for_merchant(data: &Data, game: &mut dyn Access) -> Option<Panel> {
        let id = data.search.merchant_villager(game.vr_world())?;
        let container = game.vr_merchant()?.container;
        let v = game.vr_villagers().into_iter().find(|v| v.id == id)?;
        let station = WORKSTATIONS.iter().find(|w| w.profession == v.profession)?;
        Some(Panel {
            ui: Ui::default(),
            open: false,
            villager: id,
            station,
            container,
            locked: false,
            candidates: Vec::new(),
            station_at: None,
            enchantments: Vec::new(),
            trades: Vec::new(),
            visible: Vec::new(),
            selected: None,
            page: 0,
            query: String::new(),
            message: None,
            focus_search: false,
        })
    }

    fn find_candidates(&mut self, game: &dyn Access) {
        self.candidates = game
            .vr_villagers()
            .iter()
            .find(|v| v.id == self.villager)
            .map_or_else(Vec::new, |v| setup::candidates(game, v));
    }

    fn trade_lock(&self, game: &dyn Access) -> Option<bool> {
        let menu = game.vr_merchant().filter(|m| m.container == self.container && m.has_offers)?;
        let level = game.vr_villager_level(self.villager)?;
        Some(menu.xp > 0 || menu.level > 1 || level != 1)
    }

    fn show(&mut self, data: &mut Data, game: &mut dyn Access) {
        let Some(locked) = self.trade_lock(game) else { return };
        controller::pause_for_config(data, game);
        self.find_candidates(game);
        self.station_at = (self.candidates.len() == 1).then_some(0);
        self.locked = locked;
        if self.station_at == Some(0) && !self.locked {
            setup::confirm(data, game, self.villager, self.candidates[0]);
        }
        if self.station.id == "lectern" {
            let tradeable = super::picker::tradeable(game);
            let all = game.vr_enchantments();
            self.enchantments = tradeable
                .into_iter()
                .map(|id| {
                    let max = all.iter().find(|e| e.id == id).map_or(5, |e| e.max_level);
                    (id, max)
                })
                .collect();
        } else {
            self.trades = game.vr_catalog(self.station.profession);
        }
        self.open = true;
        self.focus_search = self.selected.is_none();
        self.ui.dirty = true;
    }

    pub fn hide(&mut self) {
        self.open = false;
        self.ui.dirty = true;
    }

    fn choices(&self, host: &dyn ClientHost) -> Vec<Choice> {
        if self.station.id == "lectern" {
            self.enchantments
                .iter()
                .map(|(id, _)| Choice {
                    name: names::name(host, id, true),
                    icon: "minecraft:enchanted_book".into(),
                    target: Target::book(id, 1, 64),
                })
                .collect()
        } else {
            self.trades.iter()
                .map(|e| Choice { name: e.label(host), icon: e.item.clone(), target: e.target() })
                .collect()
        }
    }

    fn row_count(&self) -> usize {
        ((self.ui.size[1] as i32 - 132) / 22).max(1) as usize
    }

    fn save(&mut self, start: bool, data: &mut Data, game: &mut dyn Access) {
        let Some(choice) = self.selected.clone() else { return };
        let number = |name: &str| self.ui.value(name).and_then(|v| v.parse::<i32>().ok());
        let second = if self.ui.field_id("second_price").is_some() { number("second_price") } else { Some(64) };
        let (Some(amount), Some(cost), Some(second)) = (number("quantity"), number("price"), second) else {
            self.message = Some(("merchant.numbers", None));
            return;
        };
        if [amount, cost, second].iter().any(|n| !(1..=9999).contains(n)) {
            self.message = Some(("merchant.numbers", None));
            return;
        }
        let mut target = config::criteria(&choice.target);
        if target.kind == Kind::Enchantment {
            let max = self
                .enchantments
                .iter()
                .find(|(id, _)| *id == target.enchantment_id)
                .map_or(1, |(_, max)| *max as i32);
            if amount > max {
                self.message = Some(("merchant.level_limit", Some(max.to_string())));
                return;
            }
            target.min_level = amount;
        } else {
            target.min_quantity = amount;
        }
        target.max_emerald_cost = cost;
        target.max_second_payment = second;
        target.workstation = self.station.id.into();
        if start {
            if self.trade_lock(game) != Some(false) {
                self.message = Some(("merchant.locked", None));
                return;
            }
            let chosen = self.station_at.and_then(|i| self.candidates.get(i).copied());
            if !chosen.is_some_and(|c| setup::confirm(data, game, self.villager, c)) {
                self.message = Some(("merchant.choose_station", None));
                return;
            }
        }
        data.config.targets.push(target);
        data.effects.push(Effect::Save);
        if start {
            self.hide();
            controller::resume(data, game);
        } else {
            self.selected = None;
            self.focus_search = true;
            self.message = Some(("merchant.added", None));
        }
    }

    /// The toggle button while closed, the whole panel while open.
    pub fn render_panel(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
        if !self.open {
            if let Err(e) = self.ui.widgets.draw(draw, host, mouse) {
                eprintln!("[Reroller] merchant button not drawn: {e:?}");
            }
            return;
        }
        let [width, height] = draw.size();
        draw.fill([8.0, 8.0, width - 16.0, height - 12.0], 0xFFF0_EDE5);
        draw.fill([10.0, 10.0, width - 20.0, height - 16.0], 0xFF20_2020);
        let (width, height) = (width as i32, height as i32);
        let tr = |key: &str, args: &[&str]| names::tr(host, key, args);
        draw.text(&tr("merchant.title", &[]), [16.0, 16.0], 0xFFFF_CC66, true);
        let position = match self.station_at.and_then(|i| self.candidates.get(i)) {
            Some(c) => format!("{}, {}, {}", c.pos[0], c.pos[1], c.pos[2]),
            None => tr("merchant.unset", &[]),
        };
        text(draw, &format!("{} · {position}", self.station.name(host)), 16, 34, width - 152, 0xFFFF_FFFF);
        let status = if self.locked {
            tr("merchant.locked", &[])
        } else if let Some((key, arg)) = &self.message {
            tr(key, &arg.iter().map(String::as_str).collect::<Vec<_>>())
        } else {
            let key = match self.candidates.len() {
                0 => "merchant.missing",
                1 => "merchant.novice",
                _ => "merchant.ambiguous",
            };
            tr(key, &[])
        };
        text(draw, &status, 16, 56, width - 32, 0xFFFF_CC66);
        match &self.selected {
            None => {
                let count = self.row_count();
                let from = self.page * count;
                for i in from..self.visible.len().min(from + count) {
                    icon(host, draw, &self.visible[i].icon, 17, 100 + (i - from) as i32 * 22);
                }
                if self.visible.is_empty() {
                    draw.text(&tr("picker.empty", &[]), [16.0, 101.0], 0xFFFF_FFFF, true);
                }
            }
            Some(choice) => {
                icon(host, draw, &choice.icon, 16, 72);
                text(draw, &choice.name, 38, 76, width - 58, 0xFFFF_FFFF);
                let book = choice.target.kind == Kind::Enchantment;
                let amount = tr(if book { "editbox.min_level" } else { "search.quantity" }, &[]);
                draw.text(&amount, [16.0, 94.0], 0xFFFF_FFFF, true);
                draw.text(&tr("search.max_price", &[]), [(20 + (width - 32) / 2) as f32, 94.0], 0xFFFF_FFFF, true);
                if !choice.target.second_payment_item_id.is_empty() {
                    draw.text(&tr("search.second_max", &[]), [16.0, 132.0], 0xFFFF_FFFF, true);
                }
                let payment = if book { "minecraft:emerald" } else { &choice.target.payment_item_id };
                let payment = names::name(host, payment, false);
                text(draw, &tr("merchant.payment", &[&payment]), 16, height - 68, width - 32, 0xFFBB_BBBB);
            }
        }
        if let Err(e) = self.ui.widgets.draw(draw, host, mouse) {
            eprintln!("[Reroller] merchant panel not drawn: {e:?}");
        }
        if self.selected.is_none() {
            self.ui.hint(draw, "search", &names::tr(host, "picker.search", &[]));
        }
    }
}

impl View for Panel {
    fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }
    fn pauses(&self) -> bool {
        false
    }

    fn layout(&mut self, host: &dyn ClientHost, _data: &Data, size: [f32; 2]) {
        self.ui.size = size;
        let (width, height) = (size[0] as i32, size[1] as i32);
        self.ui.begin();
        if !self.open {
            let at = rect(((width - 276) / 2).max(4), ((height - 166) / 2 - 22).max(2), 110, 20);
            self.ui.key(at, "merchant.open", Action::Show, true);
            self.ui.end(host);
            return;
        }
        let inner = width - 32;
        let half = (inner - 8) / 2;
        let right = 20 + inner / 2;
        self.ui.key(rect(width - 124, 30, 108, 20), "merchant.station", Action::Station, true);
        match self.selected.clone() {
            None => {
                let search = self.ui.field("search", rect(16, 72, inner, 20), 128, &self.query);
                let q = self.ui.value("search").unwrap_or_default().trim().to_lowercase();
                self.visible = self
                    .choices(host)
                    .into_iter()
                    .filter(|c| {
                        c.name.to_lowercase().contains(&q)
                            || c.target.target_id().contains(&q)
                            || c.target.payment_item_id.contains(&q)
                    })
                    .collect();
                let count = self.row_count();
                let mut start = self.page * count;
                if start >= self.visible.len() && self.page > 0 {
                    self.page = 0;
                    start = 0;
                }
                let measure = |s: &str| host.text_width(&Text::literal(s)).map_or(0.0, |w| w as f32);
                for i in start..self.visible.len().min(start + count) {
                    let label = clip_with(&measure, &self.visible[i].name, (width - 68) as f32);
                    let y = 98 + (i - start) as i32 * 22;
                    self.ui.button(rect(36, y, width - 52, 20), Text::literal(label), Action::Choose(i), true);
                }
                self.ui.key(rect(16, height - 28, 65, 20), "picker.previous", Action::Previous, self.page > 0);
                self.ui.key(rect(85, height - 28, 65, 20), "picker.next", Action::Next, start + count < self.visible.len());
                self.ui.key(rect(154, height - 28, width - 170, 20), "merchant.back", Action::Back, true);
                // On iOS the keyboard would cover the choices before the first tap.
                if std::mem::take(&mut self.focus_search) && !cfg!(target_os = "ios") {
                    self.ui.widgets.set_focus(host, Some(search));
                }
            }
            Some(choice) => {
                let t = &choice.target;
                let amount = if t.kind == Kind::Enchantment { t.min_level } else { t.min_quantity };
                self.ui.field("quantity", rect(16, 104, half, 20), 4, &amount.to_string());
                self.ui.field("price", rect(right, 104, half, 20), 4, &t.max_emerald_cost.to_string());
                if !t.second_payment_item_id.is_empty() {
                    self.ui.field("second_price", rect(16, 142, inner, 20), 4, &t.max_second_payment.to_string());
                }
                self.ui.key(rect(16, height - 54, half, 20), "merchant.add", Action::AddTarget, true);
                self.ui.key(rect(right, height - 54, half, 20), "merchant.start", Action::Start, !self.locked);
                self.ui.key(rect(16, height - 28, half, 20), "picker.previous", Action::Cancel, true);
                self.ui.key(rect(right, height - 28, half, 20), "merchant.back", Action::Back, true);
            }
        }
        self.ui.end(host);
    }

    fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, _data: &mut Data, mouse: [f32; 2]) {
        self.render_panel(host, draw, mouse);
    }

    fn pressed(&mut self, action: Action, data: &mut Data, game: &mut dyn Access) -> Nav {
        self.ui.dirty = true;
        match action {
            Action::Show => self.show(data, game),
            Action::Station => {
                self.find_candidates(game);
                self.station_at = (!self.candidates.is_empty())
                    .then(|| self.station_at.map_or(0, |i| (i + 1) % self.candidates.len()));
                if let Some(i) = self.station_at {
                    data.setup.preview(Some(self.villager), self.candidates[i].pos);
                }
            }
            Action::Choose(i) => {
                self.selected = self.visible.get(i).cloned();
                self.message = None;
            }
            Action::Previous => self.page = self.page.saturating_sub(1),
            Action::Next => self.page += 1,
            Action::Cancel => {
                self.selected = None;
                self.message = None;
                self.focus_search = true;
            }
            Action::Back => self.hide(),
            Action::AddTarget => self.save(false, data, game),
            Action::Start => self.save(true, data, game),
            _ => {}
        }
        Nav::Stay
    }

    fn changed(&mut self, field: &'static str, _host: &dyn ClientHost) {
        if field == "search" {
            self.query = self.ui.value("search").unwrap_or_default();
            self.page = 0;
            self.ui.dirty = true;
        }
    }

    fn tick(&mut self, _data: &mut Data, game: &mut dyn Access) -> Nav {
        if self.open {
            match self.trade_lock(game) {
                None => self.hide(),
                Some(locked) if locked != self.locked => {
                    self.locked = locked;
                    self.ui.dirty = true;
                }
                Some(_) => {}
            }
        }
        Nav::Stay
    }
}
