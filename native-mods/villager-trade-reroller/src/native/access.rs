//! `mod_villager::Access` for the game: the `Minecraft`, `MultiPlayerGameMode` and level calls
//! the Java classes make.

use crate::game::*;
use mod_api::ClientHost;
use mod_villager::access::{
    Access, BlockInfo, Crosshair, Enchantment, Merchant, Mining as VrMining, OfferInfo, PlayerInfo, ScreenKind, Slot,
    Villager, WorldId,
};

const VILLAGER: &str = "minecraft:villager";

fn floor_hit(pos: [i32; 3], y: f64) -> Hit {
    Hit {
        pos,
        face: [0, 1, 0],
        point: [f64::from(pos[0]) + 0.5, y, f64::from(pos[2]) + 0.5],
        inside: false,
    }
}

fn plain(id: String) -> String {
    id.strip_prefix("minecraft:").map(str::to_owned).unwrap_or(id)
}

/// The level 1 trades of a profession, from the `trade_set` and `villager_trade` files the game loaded.
/// Trades with an item modifier and no fixed price (enchanted books) are left out: book search covers them.
fn novice_trades(game: &Game<'_>, profession: &str) -> Vec<mod_villager::names::Entry> {
    let data = &game.stations().trades;
    let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_owned();
    let count = |v: &serde_json::Value| v.get("count").map_or(Some(1), |c| c.as_i64()).unwrap_or(0) as i32;
    let set = ["", "minecraft:"].iter().map(|n| data.set_for(&format!("{n}{profession}"), 1)).find(|s| !s.is_empty());
    let Some(trades) = set.and_then(|s| data.sets.get(&s)?.get("trades").cloned()) else { return Vec::new() };
    let mut ids: Vec<String> = match &trades {
        serde_json::Value::String(s) => match s.strip_prefix('#') {
            Some(tag) => data.tags.get(tag).cloned().unwrap_or_default(),
            None => vec![s.clone()],
        },
        serde_json::Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
        _ => Vec::new(),
    };
    ids.sort();
    ids.iter()
        .filter_map(|id| {
            let trade = data.trades.get(id)?;
            let (gives, wants) = (trade.get("gives")?, trade.get("wants")?);
            let cost = count(wants);
            let second = trade.get("additional_wants");
            (cost > 0).then(|| mod_villager::names::Entry {
                item: text(gives, "id"),
                payment: text(wants, "id"),
                cost,
                quantity: count(gives),
                second: second.map(|s| text(s, "id")).unwrap_or_default(),
                second_cost: second.map_or(0, count),
            })
        })
        .collect()
}

/// The game, as the mod sees it.
struct GameAccess<'a, 'g>(&'a mut Game<'g>);

fn local_player_action(game: &Game<'_>) -> bool {
    game.options.execution_role.is_client() && game.lan_acting.is_none()
        && game.player.is_some() && !game.spectator() && mod_villager::enabled()
}

pub(super) fn interact(game: &mut Game<'_>, id: i32) {
    if local_player_action(game) {
        let id = id as u32;
        let villager = game.mobs.iter().any(|m| m.id == id && m.kind.id == VILLAGER);
        mod_villager::used_entity(villager.then_some(id), GameAccess(game).vr_world());
    }
}

pub(super) fn use_block(game: &mut Game<'_>, hit: &Hit, item: &str) {
    if mod_villager::names::workstation_item(item).is_some() && local_player_action(game) {
        mod_villager::used_block(&mut GameAccess(game), hit.pos, hit.face, item);
    }
}

pub(super) fn tick(game: &mut Game<'_>) {
    if !game.options.execution_role.is_client() || game.lan_acting.is_some() {
        return;
    }
    if !mod_villager::enabled() {
        mod_villager::disabled(&mut GameAccess(game));
        return;
    }
    let _owner = mod_api::__private::enter(mod_villager::MOD_ID, "client_tick_post");
    mod_villager::end_client_tick(&mut GameAccess(game));
}

fn state_name(game: &Game<'_>, pos: [i32; 3]) -> String {
    let state = game.world.block(pos[0], pos[1], pos[2]);
    game.res.facts().get(state).name.to_string()
}

impl Access for GameAccess<'_, '_> {
    fn host(&self) -> &dyn ClientHost {
        &*self.0
    }
    fn host_mut(&mut self) -> &mut dyn ClientHost {
        &mut *self.0
    }
    fn vr_in_world(&self) -> bool {
        self.0.player.is_some()
    }

    fn vr_player(&self) -> Option<PlayerInfo> {
        let p = self.0.player.as_ref()?;
        let position = [p.position.x, p.position.y, p.position.z];
        Some(PlayerInfo {
            position,
            eye: self.0.aim().map_or([position[0], position[1] + 1.62, position[2]], |a| a.0),
            block_reach: self.0.reach(),
            entity_reach: self.0.entity_reach,
            creative: self.0.creative,
        })
    }

    fn vr_world(&self) -> WorldId {
        (self.0.native_lifecycle.epoch(), self.0.native_level_key())
    }

    fn vr_paused(&self) -> bool {
        self.0.pauses_game()
    }

    fn vr_screen(&self) -> ScreenKind {
        if !self.0.mod_mappings_screen_open() {
            ScreenKind::None
        } else if matches!(self.0.screen, Screen::Mod) && self.0.native_mod_screen.as_deref() == Some(mod_villager::MOD_ID) {
            ScreenKind::Own
        } else if matches!(self.0.screen, Screen::Inventory)
            && self.0.station.as_ref().is_some_and(|s| s.merchant.is_some())
        {
            ScreenKind::Merchant
        } else {
            ScreenKind::Other
        }
    }

    fn vr_villagers(&self) -> Vec<Villager> {
        self.0.mobs
            .iter()
            .filter(|m| m.kind.id == VILLAGER)
            .map(|m| Villager {
                id: m.id,
                uuid: self.0.persist.uuids.get(&m.id).copied().unwrap_or_default(),
                position: [m.position.x, m.position.y, m.position.z],
                width: 0.6,
                height: 1.95,
                profession: plain(m.extra.profession.id()),
                level: m.extra.villager_level.max(1),
                baby: m.is_baby(),
                alive: m.alive(),
            })
            .collect()
    }

    fn vr_crosshair(&self) -> Crosshair {
        match self.0.pick_entity_hit_at() {
            Some((_, Some(id))) if self.0.mobs.iter().any(|m| m.id == id as u32 && m.kind.id == VILLAGER) => {
                Crosshair::Villager(id as u32)
            }
            Some(_) => Crosshair::Entity,
            None => match (self.0.pick(), self.0.aim()) {
                (Some(hit), _) => Crosshair::Block(hit.pos),
                (None, Some((eye, look))) => {
                    let range = self.0.reach().max(self.0.entity_reach);
                    Crosshair::Miss([0, 1, 2].map(|i| (eye[i] + look[i] * range).floor() as i32))
                }
                (None, None) => Crosshair::Entity,
            },
        }
    }

    fn vr_block(&self, pos: [i32; 3]) -> BlockInfo {
        let state = self.0.world.block(pos[0], pos[1], pos[2]);
        let facts = self.0.res.facts().get(state);
        let id = facts.name.to_string();
        let air = matches!(id.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air");
        BlockInfo { replaceable: air || facts.replaceable, air, id }
    }

    fn vr_workstation(&self, pos: [i32; 3]) -> Option<&'static mod_villager::names::Workstation> {
        let state = self.0.world.block(pos[0], pos[1], pos[2]);
        mod_villager::names::workstation_item(&self.0.res.facts().get(state).name)
    }

    fn vr_requires_tool(&self, pos: [i32; 3]) -> bool {
        let state = self.0.world.block(pos[0], pos[1], pos[2]);
        self.0.res.facts().get(state).requires_tool
    }

    fn vr_hotbar(&self, against: Option<[i32; 3]>) -> (usize, Vec<Option<Slot>>) {
        let block = against.map(|pos| state_name(self.0, pos));
        let slots = self.0
            .inventory
            .iter()
            .take(9)
            .map(|stack| {
                stack.as_ref().map(|s| {
                    let items = self.0.res.items();
                    let max = items.stack_max_damage(s);
                    Slot {
                        item: s.item.to_string(),
                        speed: block.as_deref().map_or(1.0, |b| items.mining_speed(Some(s), b)),
                        correct: block.as_deref().is_some_and(|b| items.correct_for_drops(Some(s), b)),
                        durability_left: (max > 0).then(|| max as i32 - s.damage as i32),
                    }
                })
            })
            .collect();
        (self.0.selected, slots)
    }

    fn vr_select(&mut self, slot: usize) {
        if slot < 9 && slot != self.0.selected {
            self.0.selected = slot;
            if self.0.remote.is_some() {
                self.0.remote_send_carried();
            }
        }
    }

    fn vr_place(&mut self, pos: [i32; 3]) {
        // `useItemOn` the middle of the floor's top face.
        let below = [pos[0], pos[1] - 1, pos[2]];
        let hit = floor_hit(below, f64::from(pos[1]));
        let forced = self.0.forced_hit.replace(hit);
        if self.0.remote.is_some() {
            self.0.remote_use_block(Hand::Main);
        } else if let Err(e) = self.0.with_hand(Hand::Main, |g| g.use_hand(Some(&hit))) {
            eprintln!("[Reroller] could not place the workstation: {e:?}");
        }
        self.0.forced_hit = forced;
    }

    fn vr_interact(&mut self, villager: u32) {
        let location = [0.0, 1.0, 0.0];
        if self.0.remote.is_some() {
            let pick = crate::game::remote_vehicles::EntityPick {
                id: villager as i32,
                distance: 0.0,
                location,
                kind: crate::game::remote_vehicles::PickKind::Other,
            };
            let sneaking = self.0.remote_shift_down();
            self.0.send_interact(&pick, 0, sneaking);
        } else if let Err(e) = self.0.interact_entity(Some(InteractTarget { id: villager as i32, location })) {
            eprintln!("[Reroller] could not open the villager: {e:?}");
        }
    }

    fn vr_destroy(&mut self, pos: [i32; 3], start: bool, mining: &mut Option<VrMining>) {
        let forced = self.0.forced_hit.replace(floor_hit(pos, f64::from(pos[1]) + 1.0));
        if self.0.remote.is_some() {
            self.0.remote_mining(start);
        } else {
            // Carries the dig on from the mod's copy: the player's own input, button up, dropped it.
            self.0.mining = mining.map(|m| Mining { pos: m.pos, progress: m.progress, per_tick: m.per_tick, ticks: m.ticks });
            if start {
                self.0.destroy_delay = 0;
            }
            let left = std::mem::replace(&mut self.0.left, true);
            if let Err(e) = self.0.tick_mining() {
                eprintln!("[Reroller] could not break the workstation: {e:?}");
            }
            self.0.left = left;
            *mining = self.0
                .mining
                .as_ref()
                .map(|m| VrMining { pos: m.pos, progress: m.progress, per_tick: m.per_tick, ticks: m.ticks });
        }
        self.0.forced_hit = forced;
    }

    fn vr_stop_destroy(&mut self) {
        if self.0.remote.is_some() {
            self.0.stop_remote_mining();
        } else if !self.0.left {
            self.0.mining = None;
        }
    }

    fn vr_close_menu(&mut self) {
        let host: &mut dyn ClientHost = self.0;
        host.close_screen();
    }

    fn vr_merchant(&self) -> Option<Merchant> {
        if !matches!(self.0.screen, Screen::Inventory) {
            return None;
        }
        let m = self.0.station.as_ref()?.merchant.as_ref()?;
        let remote = self.0.remote.is_some();
        Some(Merchant {
            container: self.0.remote_menu_id(),
            xp: m.session.xp,
            level: m.session.level,
            has_offers: !m.session.offers.is_empty(),
            remote,
        })
    }

    fn vr_villager_level(&self, id: u32) -> Option<i32> {
        self.0.mobs
            .iter()
            .find(|m| m.id == id && m.kind.id == VILLAGER && m.alive() && !m.is_baby())
            .map(|m| m.extra.villager_level.max(1))
    }

    fn vr_offers(&self) -> Vec<OfferInfo> {
        let Some(m) = self.0.station.as_ref().and_then(|s| s.merchant.as_ref()) else {
            return Vec::new();
        };
        m.session.offers
            .iter()
            .map(|offer| {
                let cost = offer.cost_a(self.0.res.items());
                let second = offer.cost_b();
                let result = &offer.result;
                let stored = result.stored_enchantments();
                let enchantments = if stored.is_empty() { result.enchantments() } else { stored };
                OfferInfo {
                    result: result.item.to_string(),
                    count: result.count as i32,
                    payment: cost.item.to_string(),
                    price: cost.count as i32,
                    second: second.as_ref().map_or_else(String::new, |s| s.item.to_string()),
                    second_price: second.as_ref().map_or(0, |s| s.count as i32),
                    enchantments: enchantments.iter().map(|(id, level)| (id.to_string(), *level as i32)).collect(),
                    out_of_stock: offer.out_of_stock(),
                }
            })
            .collect()
    }

    fn vr_particle(&mut self, at: [f64; 3]) {
        use horizon_client::particles::{ParticleOptions, ParticleType};
        self.0.particles.create(&ParticleOptions::simple(ParticleType::HappyVillager), at, [0.0; 3]);
    }

    fn vr_enchantments(&self) -> Vec<Enchantment> {
        if self.0.res.rest.get().is_none() {
            return Vec::new();
        }
        let registry = self.0.active_enchantment_definitions();
        registry
            .list
            .iter()
            .map(|e| Enchantment {
                id: e.id.to_string(),
                max_level: e.max_level as u32,
                tradeable: registry.in_tag("minecraft:tradeable", &e.id),
                double_price: registry.in_tag("minecraft:double_trade_price", &e.id),
            })
            .collect()
    }

    fn vr_catalog(&self, profession: &str) -> Vec<mod_villager::names::Entry> {
        if self.0.res.rest.get().is_none() {
            return mod_villager::names::bundled_catalog(profession);
        }
        novice_trades(self.0, profession)
    }

    fn vr_item_ids(&self) -> Vec<String> {
        let host: &dyn ClientHost = &*self.0;
        if let Some(ids) = host.registry_entries("minecraft:item") {
            return ids.iter().map(ToString::to_string).collect();
        }
        if let Some(rest) = self.0.res.rest.get() {
            return rest.items.registry_order.iter().map(ToString::to_string).collect();
        }
        let mut ids: Vec<_> = mod_villager::names::WORKSTATIONS.iter()
            .flat_map(|w| mod_villager::names::bundled_catalog(w.profession))
            .flat_map(|e| [e.item, e.payment, e.second])
            .filter(|item| !item.is_empty()).collect();
        ids.sort();
        ids.dedup();
        ids
    }

    fn vr_key(&self, id: &str) -> &str {
        self.0.native_input
            .mappings
            .binding(mod_villager::MOD_ID, id)
            .map_or("key.keyboard.unknown", |(input, _)| input)
    }

    fn vr_hud_hidden(&self) -> bool {
        self.0.ui.hide_gui
    }
}
