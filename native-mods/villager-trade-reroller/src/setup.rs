//! `QuickSetup` and the tracking half of `MerchantSearch`.

use mod_api::Text;

use crate::access::{Access, Crosshair, Villager, WorldId};
use crate::config::STATIONS;
use crate::controller::{self, Controller};
use crate::names::{self, Workstation};
use crate::{Data, Effect, Open};

#[derive(Clone, Copy)]
pub struct Candidate {
    pub pos: [i32; 3],
    pub station: &'static Workstation,
}

#[derive(Default)]
pub struct QuickSetup {
    selected: Option<([i32; 4], u32)>,
    selected_world: Option<WorldId>,
    highlight_ticks: i32,
    highlight: Option<[i32; 3]>,
    preview_villager: Option<u32>,
}

impl QuickSetup {
    pub fn has_selection(&self) -> bool {
        self.selected.is_some()
    }
    pub fn selected(&self, world: WorldId, villagers: &[Villager]) -> Option<Villager> {
        if self.selected_world != Some(world) {
            return None;
        }
        let (uuid, id) = self.selected?;
        villagers.iter().find(|v| v.id == id && v.alive && v.uuid == uuid).cloned()
    }
    pub fn clear(&mut self, controller: &mut Controller) {
        controller.clear_villager_selection();
        self.preview_villager = None;
        self.selected = None;
        self.selected_world = None;
        self.highlight = None;
        self.highlight_ticks = 0;
    }
    pub fn preview(&mut self, villager: Option<u32>, pos: [i32; 3]) {
        self.highlight = Some(pos);
        self.highlight_ticks = 160;
        self.preview_villager = villager;
    }
}

pub fn tick(data: &mut Data, game: &mut dyn Access) {
    if !data.in_world {
        data.setup.clear(&mut data.controller);
        return;
    }
    if data.setup.selected_world.is_some_and(|world| world != game.vr_world()) {
        data.setup.clear(&mut data.controller);
    }
    if data.setup.highlight_ticks <= 0 {
        return;
    }
    let due = data.setup.highlight_ticks % 5 == 0;
    data.setup.highlight_ticks -= 1;
    if !due {
        return;
    }
    if let Some([x, y, z]) = data.setup.highlight {
        for i in 0..4 {
            let dx = if i & 1 == 0 { 0.05 } else { 0.95 };
            let dz = if i & 2 == 0 { 0.05 } else { 0.95 };
            game.vr_particle([f64::from(x) + dx, f64::from(y) + 1.1, f64::from(z) + dz]);
        }
    }
    if let Some(id) = data.setup.preview_villager
        && let Some(v) = game.vr_villagers().iter().find(|v| v.id == id && v.alive)
    {
        game.vr_particle([v.position[0], v.position[1] + 2.1, v.position[2]]);
    }
}

fn fits(profession: &str, station: &Workstation) -> bool {
    profession == "none" || profession == station.profession
}

pub fn candidates(game: &dyn Access, v: &Villager) -> Vec<Candidate> {
    let mut result = Vec::new();
    let [cx, cy, cz] = v.block_position();
    // `BlockPos.betweenClosed` walks x fastest, then y, then z.
    for z in cz - 4..=cz + 4 {
        for y in cy - 2..=cy + 2 {
            for x in cx - 4..=cx + 4 {
                if let Some(station) = game.vr_workstation([x, y, z])
                    && fits(&v.profession, station)
                {
                    result.push(Candidate { pos: [x, y, z], station });
                }
            }
        }
    }
    let distance = |c: &Candidate| v.distance_sq(c.pos.map(|p| f64::from(p) + 0.5));
    result.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
    result
}

fn chat(data: &mut Data, key: &str, args: Vec<Text>) {
    data.effects.push(Effect::Chat(Text::translate(format!("villager-reroll.{key}"), args)));
}

pub fn from_crosshair(data: &mut Data, game: &mut dyn Access) {
    if game.vr_player().is_none() {
        return;
    }
    controller::pause_for_config(data, game);
    match game.vr_crosshair() {
        Crosshair::Villager(id) => {
            let Some(v) = game.vr_villagers().into_iter().find(|v| v.id == id) else { return };
            if v.baby || v.level != 1 || v.profession == "nitwit" {
                chat(data, "setup.ineligible", Vec::new());
                return;
            }
            let found = candidates(game, &v);
            data.open = Some(Open::Setup(v, found));
            return;
        }
        Crosshair::Block(pos) => {
            let id = game.vr_block(pos).id;
            if let Some(station) = STATIONS.iter().find(|s| id == format!("minecraft:{s}")) {
                data.setup.clear(&mut data.controller);
                data.config.workstation = (*station).into();
                data.config.set_lectern(pos);
                data.effects.push(Effect::Save);
                data.setup.preview(None, pos);
                chat(data, "setup.block", vec![Text::translate(format!("block.minecraft.{station}"), Vec::new())]);
                return;
            }
        }
        _ => {}
    }
    chat(data, "setup.aim", Vec::new());
}

pub fn confirm(data: &mut Data, game: &mut dyn Access, villager: u32, candidate: Candidate) -> bool {
    if game.vr_player().is_none() {
        return false;
    }
    let Some(v) = game.vr_villagers().into_iter().find(|v| v.id == villager) else { return false };
    if !v.alive || v.baby || v.level != 1 || game.vr_block(candidate.pos).id != candidate.station.block() {
        return false;
    }
    if !fits(&v.profession, candidate.station) {
        return false;
    }
    data.setup.selected = Some((v.uuid, v.id));
    data.setup.selected_world = Some(game.vr_world());
    data.config.workstation = candidate.station.id.into();
    data.config.set_lectern(candidate.pos);
    data.effects.push(Effect::Save);
    data.setup.preview(Some(v.id), candidate.pos);
    true
}

/// Tracks actual client interactions; never guesses the merchant from the nearest entity.
#[derive(Default)]
pub struct MerchantSearch {
    interacted: Option<u32>,
    interaction_world: Option<WorldId>,
    interaction_ticks: i32,
    placed: Option<([i32; 3], &'static Workstation)>,
    placement_world: Option<WorldId>,
    placement_ticks: i32,
}

impl MerchantSearch {
    pub fn interacted(&mut self, villager: Option<u32>, world: WorldId) {
        self.interacted = villager;
        self.interaction_world = Some(world);
        self.interaction_ticks = 100;
    }
    /// The villager the merchant screen that just opened belongs to.
    pub fn merchant_villager(&self, world: WorldId) -> Option<u32> {
        (self.interaction_ticks > 0 && self.interaction_world == Some(world)).then_some(self.interacted).flatten()
    }
    pub fn remember_placement(&mut self, pos: [i32; 3], station: &'static Workstation, world: WorldId) {
        self.placed = Some((pos, station));
        self.placement_world = Some(world);
        self.placement_ticks = 200;
    }
}

pub fn search_tick(data: &mut Data, game: &mut dyn Access) {
    if data.search.interaction_ticks <= 0 && data.search.placement_ticks <= 0 {
        return;
    }
    let world = game.vr_world();
    let present = data.in_world;
    if data.search.interaction_ticks > 0 {
        data.search.interaction_ticks -= 1;
    }
    if !present || Some(world) != data.search.interaction_world {
        data.search.interacted = None;
        data.search.interaction_world = None;
        data.search.interaction_ticks = 0;
    }
    if data.search.placement_ticks <= 0 || !present || Some(world) != data.search.placement_world {
        data.search.placed = None;
        data.search.placement_ticks = 0;
        return;
    }
    data.search.placement_ticks -= 1;
    let Some((placed, station)) = data.search.placed else { return };
    if data.search.placement_ticks % 5 != 0 || data.controller.running() || game.vr_block(placed).id != station.block() {
        return;
    }
    // The placed block's box inflated by (4, 2, 4).
    let low = [f64::from(placed[0]) - 4.0, f64::from(placed[1]) - 2.0, f64::from(placed[2]) - 4.0];
    let high = [f64::from(placed[0]) + 5.0, f64::from(placed[1]) + 3.0, f64::from(placed[2]) + 5.0];
    let mut near: Vec<Villager> = game
        .vr_villagers()
        .into_iter()
        .filter(|v| {
            let (min, max) = v.bounds();
            (0..3).all(|i| min[i] < high[i] && max[i] > low[i])
                && v.alive
                && !v.baby
                && v.level == 1
                && fits(&v.profession, station)
        })
        .collect();
    if near.len() != 1 {
        return;
    }
    let v = near.remove(0);
    if v.profession != station.profession {
        return; // Wait for the server to assign a profession.
    }
    let found = candidates(game, &v);
    if found.len() == 1 && found[0].pos == placed && confirm(data, game, v.id, found[0]) {
        data.search.placement_ticks = 0;
        chat(data, "merchant.detected", vec![Text::translate(format!("block.minecraft.{}", station.id), Vec::new())]);
    }
}

/// `UseBlockCallback`: the player right-clicked `clicked` on `face` holding `item`.
pub fn used_block(data: &mut Data, game: &mut dyn Access, clicked: [i32; 3], face: [i32; 3], item: &str) {
    if data.controller.running() {
        return;
    }
    let Some(station) = names::workstation_item(item) else { return };
    let pos = if game.vr_block(clicked).replaceable {
        clicked
    } else {
        [clicked[0] + face[0], clicked[1] + face[1], clicked[2] + face[2]]
    };
    if game.vr_block(pos).replaceable {
        let world = game.vr_world();
        data.search.remember_placement(pos, station, world);
    }
}

/// A workstation's display name for a candidate row.
pub fn label(host: &dyn mod_api::ClientHost, c: &Candidate) -> String {
    let [x, y, z] = c.pos;
    format!("{}  {x}, {y}, {z}", names::Workstation::name(c.station, host))
}
