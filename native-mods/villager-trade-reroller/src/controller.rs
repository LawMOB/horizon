//! `RerollState`, `SessionStats` and `RerollController`.

use mod_api::Text;

use crate::access::{Access, Mining, ScreenKind, Villager, WorldId};
use crate::config::{Status, Target};
use crate::names::{self, Workstation, WORKSTATIONS};
use crate::{trade, Data, Effect, Open};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Paused,
    PreCheck,
    PlaceLectern,
    WaitForProfession,
    OpenVillager,
    WaitForScreen,
    ReadTrades,
    Found,
    CloseScreen,
    WaitAfterClose,
    BreakLectern,
    WaitBeforeRetry,
}

/// Counts active game ticks only. Pausing, retrying and finding a trade never reset it.
#[derive(Default)]
pub struct SessionStats {
    pub attempts: i32,
    active_ticks: i64,
}

impl SessionStats {
    pub fn tick(&mut self) {
        self.active_ticks += 1;
    }
    pub fn attempt(&mut self) {
        self.attempts += 1;
    }
    pub fn seconds(&self) -> i64 {
        self.active_ticks / 20
    }
    pub fn reset(&mut self) {
        self.attempts = 0;
        self.active_ticks = 0;
    }
}

pub struct Controller {
    pub state: State,
    status_key: &'static str,
    status_args: Vec<String>,
    pub stats: SessionStats,
    session_started: bool,
    session_world: Option<WorldId>,
    /// The villager's UUID and entity id.
    target: Option<([i32; 4], u32)>,
    delay: i32,
    wait_ticks: i32,
    break_ticks: i32,
    station: &'static Workstation,
    pos: Option<[i32; 3]>,
    mining: Option<Mining>,
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            state: State::Idle,
            status_key: "status.idle",
            status_args: Vec::new(),
            stats: SessionStats::default(),
            session_started: false,
            session_world: None,
            target: None,
            delay: 0,
            wait_ticks: 0,
            break_ticks: 0,
            station: &WORKSTATIONS[0],
            pos: None,
            mining: None,
        }
    }
}

impl Controller {
    pub fn breaking_at(&self, pos: [i32; 3]) -> bool {
        self.state == State::BreakLectern && self.break_ticks > 0 && self.pos == Some(pos)
    }
    pub fn running(&self) -> bool {
        !matches!(self.state, State::Idle | State::Paused | State::Found)
    }
    pub fn status(&self, host: &dyn mod_api::ClientHost) -> String {
        let args: Vec<&str> = self.status_args.iter().map(String::as_str).collect();
        names::tr(host, self.status_key, &args)
    }
    pub fn clear_villager_selection(&mut self) {
        self.target = None;
    }
    fn set_state(&mut self, state: State, key: &'static str, ticks: i32, args: Vec<String>) {
        self.state = state;
        self.status_key = key;
        self.status_args = args;
        self.delay = ticks;
    }
}

fn pause(data: &mut Data, game: &mut dyn Access, key: &'static str, args: Vec<String>) {
    game.vr_stop_destroy();
    data.controller.mining = None;
    data.offers_container = None;
    data.controller.set_state(State::Paused, key, 0, args.clone());
    if game.vr_player().is_some() {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        data.effects.push(Effect::Chat(Text::translate(
            "villager-reroll.chat.stopped",
            vec![names::component(key, &args)],
        )));
    }
}

pub fn toggle_start_stop(data: &mut Data, game: &mut dyn Access) {
    if data.controller.running() {
        pause(data, game, "error.stopped_by_player", Vec::new());
    } else {
        resume(data, game);
    }
}

pub fn emergency_stop(data: &mut Data, game: &mut dyn Access) {
    pause(data, game, "error.emergency_stop", Vec::new());
}

pub fn pause_for_config(data: &mut Data, game: &mut dyn Access) {
    if data.controller.running() {
        pause(data, game, "session.editing", Vec::new());
    }
}

pub fn on_disconnect(data: &mut Data, game: &mut dyn Access) {
    if data.controller.running() {
        pause(data, game, "error.null_player", Vec::new());
    }
    data.controller.session_world = None;
    data.controller.target = None;
    data.offers_container = None;
}

pub fn new_session(data: &mut Data, game: &mut dyn Access) {
    game.vr_stop_destroy();
    let c = &mut data.controller;
    c.mining = None;
    c.stats.reset();
    c.session_started = true;
    c.target = None;
    c.state = State::Paused;
    resume(data, game);
}

pub fn resume(data: &mut Data, game: &mut dyn Access) {
    if game.vr_player().is_none() {
        return;
    }
    if data.config.targets.iter().any(|t| t.status == Status::Found) {
        data.controller.set_state(State::Found, "session.choose_action", 0, Vec::new());
        data.open = Some(Open::Results);
        return;
    }
    let world = game.vr_world();
    {
        let c = &mut data.controller;
        if !c.session_started {
            c.stats.reset();
            c.session_started = true;
        }
        if c.session_world != Some(world) {
            c.target = None;
        }
        c.session_world = Some(world);
    }
    let station = data.config.workstation.clone();
    if data.config.targets.iter().any(|t| t.applies_to(&station) && t.active() && t.target_id().trim().is_empty()) {
        pause(data, game, "search.invalid", Vec::new());
        return;
    }
    let enchantments = game.vr_enchantments();
    let items = game.vr_item_ids();
    let unavailable = data.config.targets.iter().filter(|t| t.active() && t.applies_to(&station)).any(|t: &Target| {
        match names::identifier(t.target_id()) {
            None => true,
            Some(id) if t.kind == crate::config::Kind::Enchantment => !enchantments.iter().any(|e| e.id == id),
            Some(id) => !items.contains(&id),
        }
    });
    if unavailable {
        pause(data, game, "help.unavailable", Vec::new());
        return;
    }
    let c = &mut data.controller;
    c.station = Workstation::from(&station);
    c.pos = data.config.lectern();
    c.wait_ticks = 0;
    c.break_ticks = 0;
    data.offers_container = None;
    if game.vr_merchant().is_some() {
        game.vr_close_menu();
    }
    data.controller.set_state(State::PreCheck, "session.resuming", 2, Vec::new());
}

fn target_villager(data: &Data, villagers: &[Villager]) -> Option<Villager> {
    let (uuid, id) = data.controller.target?;
    villagers.iter().find(|v| v.id == id && v.alive && v.uuid == uuid).cloned()
}

fn eligible(data: &Data, v: &Villager) -> bool {
    v.alive
        && !v.baby
        && v.level == 1
        && (v.profession == "none" || v.profession == data.controller.station.profession)
}

fn find_villager(data: &Data, game: &dyn Access, villagers: &[Villager], position: [f64; 3]) -> Option<Villager> {
    // Prefer the villager under the crosshair, otherwise choose the nearest eligible novice.
    if let crate::access::Crosshair::Villager(id) = game.vr_crosshair()
        && let Some(v) = villagers.iter().find(|v| v.id == id && eligible(data, v))
    {
        return Some(v.clone());
    }
    // The player's box (0.6 × 1.8) inflated by 6.
    let low = [position[0] - 6.3, position[1] - 6.0, position[2] - 6.3];
    let high = [position[0] + 6.3, position[1] + 7.8, position[2] + 6.3];
    villagers
        .iter()
        .filter(|v| {
            let (min, max) = v.bounds();
            (0..3).all(|i| min[i] < high[i] && max[i] > low[i]) && eligible(data, v)
        })
        .min_by(|a, b| a.distance_sq(position).total_cmp(&b.distance_sq(position)))
        .cloned()
}

/// Squared distance from `eye` to the nearest point of a box.
fn box_distance_sq(eye: [f64; 3], min: [f64; 3], max: [f64; 3]) -> f64 {
    (0..3).map(|i| (eye[i] - eye[i].clamp(min[i], max[i])).powi(2)).sum()
}

fn block_reach(game: &dyn Access, pos: [i32; 3]) -> bool {
    game.vr_player().is_some_and(|p| {
        let min = pos.map(f64::from);
        let max = min.map(|v| v + 1.0);
        box_distance_sq(p.eye, min, max) < p.block_reach * p.block_reach
    })
}

fn villager_reach(game: &dyn Access, v: &Villager) -> bool {
    game.vr_player().is_some_and(|p| {
        let (min, max) = v.bounds();
        box_distance_sq(p.eye, min, max) < p.entity_reach * p.entity_reach
    })
}

fn has_in_hotbar(game: &dyn Access, item: &str) -> Option<usize> {
    game.vr_hotbar(None).1.iter().position(|s| s.as_ref().is_some_and(|s| s.item == item))
}

/// `HotbarUtil.selectBestTool`: false when breaking the block would ruin a tool or lose its drop.
fn select_best_tool(game: &mut dyn Access, pos: [i32; 3]) -> bool {
    let creative = game.vr_player().is_some_and(|p| p.creative);
    let requires = game.vr_requires_tool(pos);
    let (current, hotbar) = game.vr_hotbar(Some(pos));
    let usable = |slot: &Option<crate::access::Slot>| match slot {
        _ if creative => true,
        None => !requires,
        Some(s) => !(requires && !s.correct) && s.durability_left.is_none_or(|left| left > 10),
    };
    let speed_of = |slot: &Option<crate::access::Slot>| slot.as_ref().map_or(1.0, |s| s.speed);
    let mut best = None;
    let mut speed = -1.0f32;
    if current < hotbar.len() && usable(&hotbar[current]) {
        best = Some(current);
        speed = speed_of(&hotbar[current]);
    }
    for (i, slot) in hotbar.iter().enumerate() {
        let candidate = speed_of(slot);
        if candidate > speed && usable(slot) {
            best = Some(i);
            speed = candidate;
        }
    }
    let Some(best) = best else { return false };
    game.vr_select(best);
    true
}

pub fn tick(data: &mut Data, game: &mut dyn Access) {
    if !data.controller.running() {
        return;
    }
    let Some(player) = game.vr_player() else {
        on_disconnect(data, game);
        return;
    };
    if Some(game.vr_world()) != data.controller.session_world {
        pause(data, game, "session.world_changed", Vec::new());
        return;
    }
    if game.vr_paused() {
        return;
    }
    // On a server menus don't pause the game, and the stop keys don't reach an open screen.
    if !matches!(game.vr_screen(), ScreenKind::None | ScreenKind::Merchant) {
        pause(data, game, "session.menu_open", Vec::new());
        return;
    }
    data.controller.stats.tick();
    if data.controller.delay > 0 {
        data.controller.delay -= 1;
        return;
    }
    let villagers = game.vr_villagers();
    if data.controller.state != State::PreCheck
        && target_villager(data, &villagers).is_none_or(|v| v.distance_sq(player.position) > 36.0)
    {
        pause(data, game, "error.villager_disappeared", Vec::new());
        return;
    }
    let station = data.controller.station;
    let block = station.block();
    let station_name = names::lookup(game.host(), &format!("block.minecraft.{}", station.id));
    let pos = data.controller.pos;
    match data.controller.state {
        State::PreCheck => {
            let selected = &data.config.workstation;
            if !data.config.targets.iter().any(|t| t.applies_to(selected) && t.active()) {
                pause(data, game, "error.no_targets", Vec::new());
                return;
            }
            let Some(pos) = pos else {
                let key = data.key_name(game.host(), "set_position");
                pause(data, game, "error.no_position", vec![key]);
                return;
            };
            let has_selection = data.setup.has_selection();
            let mut v = if has_selection {
                data.setup.selected(game.vr_world(), &villagers)
            } else {
                target_villager(data, &villagers)
            };
            // Never move on to a different villager without the player knowing.
            if v.is_none() && has_selection {
                data.setup.clear(&mut data.controller);
                pause(data, game, "setup.selection_lost", Vec::new());
                return;
            }
            if v.is_none() {
                v = find_villager(data, game, &villagers, player.position);
            }
            if v.as_ref().is_some_and(|v| !eligible(data, v)) {
                pause(data, game, "setup.ineligible", Vec::new());
                return;
            }
            if !block_reach(game, pos) {
                pause(data, game, "help.block_reach", Vec::new());
                return;
            }
            if v.as_ref().is_some_and(|v| !villager_reach(game, v)) {
                pause(data, game, "help.villager_reach", Vec::new());
                return;
            }
            let Some(v) = v else {
                pause(data, game, "error.no_villager", Vec::new());
                return;
            };
            data.controller.target = Some((v.uuid, v.id));
            let at = game.vr_block(pos);
            if !at.air && at.id != block {
                pause(data, game, "error.position_blocked", Vec::new());
                return;
            }
            if at.id == block {
                data.controller.wait_ticks = 0;
                data.controller.set_state(State::WaitForProfession, "status.waiting_for_librarian", 5, Vec::new());
            } else {
                data.controller.set_state(State::PlaceLectern, "status.placing_lectern", 2, Vec::new());
            }
        }
        State::PlaceLectern => {
            let Some(pos) = pos else { return };
            if !block_reach(game, pos) {
                pause(data, game, "help.block_reach", Vec::new());
                return;
            }
            let at = game.vr_block(pos);
            if !at.air && at.id != block {
                pause(data, game, "error.position_blocked", Vec::new());
                return;
            }
            if at.air {
                let Some(slot) = has_in_hotbar(game, &block) else {
                    pause(data, game, "error.no_lecterns", vec![station_name]);
                    return;
                };
                game.vr_select(slot);
                game.vr_place(pos);
            }
            data.controller.wait_ticks = 0;
            data.controller.set_state(State::WaitForProfession, "status.waiting_for_librarian", 20, Vec::new());
        }
        State::WaitForProfession => {
            let Some(pos) = pos else { return };
            let Some(v) = target_villager(data, &villagers) else { return };
            if v.profession == station.profession && game.vr_block(pos).id == block {
                data.controller.set_state(State::OpenVillager, "status.librarian_found", 10, Vec::new());
            } else {
                data.controller.wait_ticks += 1;
                if data.controller.wait_ticks >= 200 {
                    pause(data, game, "status.profession_timeout", Vec::new());
                }
            }
        }
        State::OpenVillager => {
            data.offers_container = None; // Never evaluate offers left over from the previous reroll.
            let Some(v) = target_villager(data, &villagers) else { return };
            if !villager_reach(game, &v) {
                pause(data, game, "help.villager_reach", Vec::new());
                return;
            }
            // `UseEntityCallback` hears the mod's own interaction too.
            data.search.interacted(Some(v.id), game.vr_world());
            game.vr_interact(v.id);
            data.controller.wait_ticks = 0;
            data.controller.set_state(State::WaitForScreen, "status.waiting_for_screen", 2, Vec::new());
        }
        State::WaitForScreen => {
            if offers_ready(data, game).is_some() {
                data.controller.set_state(State::ReadTrades, "status.reading_trades", 0, Vec::new());
            } else {
                data.controller.wait_ticks += 1;
                if data.controller.wait_ticks >= 200 {
                    pause(data, game, "session.trade_timeout", Vec::new());
                }
            }
        }
        State::ReadTrades => {
            let Some(merchant) = offers_ready(data, game) else {
                pause(data, game, "session.trade_timeout", Vec::new());
                return;
            };
            let offers = game.vr_offers();
            let result = trade::check_trades(game.host(), &data.config, &offers);
            data.controller.stats.attempt();
            data.last_offer_seen = result.last_offer_seen;
            if let Some(first) = result.matches.first() {
                game.vr_stop_destroy();
                data.controller.set_state(State::Found, "status.found", 0, vec![first.description.clone()]);
                let enchantments = game.vr_enchantments();
                let attempts = data.controller.stats.attempts.to_string();
                for found in &result.matches {
                    let offer = &offers[found.offer];
                    let target = &mut data.config.targets[found.target];
                    let level = trade::level_in(offer, target);
                    target.record(offer.price, offer.count, level, offer.second_price, &found.description);
                    target.vanilla_base_minimum = trade::vanilla_base_minimum(target, &enchantments);
                    data.effects.push(Effect::Chat(names::component(
                        "chat.match_saved",
                        &[&found.description, &attempts],
                    )));
                }
                data.effects.push(Effect::Save);
                if data.config.found_sound_enabled {
                    data.effects.push(Effect::Sound(player.position));
                }
                if data.config.found_toast_enabled {
                    let text = names::found(game.host(), &data.config.targets[first.target]);
                    data.effects.push(Effect::Toast(text));
                }
                // Keep the merchant screen open so the player can acquire the trade. FOUND never ticks.
            } else if merchant.xp > 0
                || merchant.level > 1
                || target_villager(data, &villagers).is_some_and(|v| v.level > 1)
            {
                pause(data, game, "session.locked", Vec::new());
            } else {
                data.controller.set_state(State::CloseScreen, "status.no_match", 2, Vec::new());
            }
        }
        State::CloseScreen => {
            if game.vr_merchant().is_some() {
                game.vr_close_menu();
            }
            data.offers_container = None;
            let ticks = data.config.close_delay_ticks;
            data.controller.set_state(State::WaitAfterClose, "status.waiting_before_break", ticks, Vec::new());
        }
        State::WaitAfterClose => {
            data.controller.break_ticks = 0;
            data.controller.mining = None;
            data.controller.set_state(State::BreakLectern, "status.breaking_lectern", 0, Vec::new());
        }
        State::BreakLectern => {
            let Some(pos) = pos else { return };
            if !block_reach(game, pos) {
                pause(data, game, "help.block_reach", Vec::new());
                return;
            }
            let at = game.vr_block(pos);
            if at.air {
                game.vr_stop_destroy();
                data.controller.mining = None;
                data.controller.wait_ticks = 0;
                let ticks = data.config.retry_delay_ticks;
                data.controller.set_state(State::WaitBeforeRetry, "status.lectern_broken", ticks, Vec::new());
                return;
            }
            // Never destroy a replacement block placed by another player.
            if at.id != block {
                pause(data, game, "error.position_blocked", Vec::new());
                return;
            }
            let first = data.controller.break_ticks == 0;
            data.controller.break_ticks += 1;
            if first && !select_best_tool(game, pos) {
                pause(data, game, "error.no_safe_tool", vec![station_name]);
                return;
            }
            game.vr_destroy(pos, first, &mut data.controller.mining);
            if data.controller.break_ticks >= 200 {
                pause(data, game, "error.cannot_break", Vec::new());
            }
        }
        State::WaitBeforeRetry => {
            // Trades only change once the villager loses its job. Otherwise the same offers come back.
            let Some(v) = target_villager(data, &villagers) else { return };
            if v.profession == "none" {
                let next = (data.controller.stats.attempts + 1).to_string();
                data.controller.set_state(State::PlaceLectern, "status.attempt", 0, vec![next]);
            } else {
                data.controller.wait_ticks += 1;
                if data.controller.wait_ticks >= 200 {
                    pause(data, game, "session.job_kept", Vec::new());
                }
            }
        }
        State::Idle | State::Paused | State::Found => {}
    }
}

/// `OffersStore.get(menu.containerId)` for the open merchant menu.
fn offers_ready(data: &Data, game: &dyn Access) -> Option<crate::access::Merchant> {
    game.vr_merchant()
        .filter(|m| m.has_offers && (!m.remote || data.offers_container == Some(m.container)))
}
