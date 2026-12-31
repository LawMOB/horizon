//! What the mod asks of the game beyond `ClientHost`. Implemented for `Game` by the support module
//! `src/native/access.rs`.

/// Stable across ticks, distinct after a level reload or dimension change.
pub type WorldId = (Option<mod_api::WorldEpoch>, mod_api::DimensionKey);

pub struct PlayerInfo {
    pub position: [f64; 3],
    pub eye: [f64; 3],
    pub block_reach: f64,
    pub entity_reach: f64,
    pub creative: bool,
}

#[derive(Clone)]
pub struct Villager {
    pub id: u32,
    pub uuid: [i32; 4],
    pub position: [f64; 3],
    pub width: f64,
    pub height: f64,
    pub profession: String,
    pub level: i32,
    pub baby: bool,
    pub alive: bool,
}

impl Villager {
    pub fn block_position(&self) -> [i32; 3] {
        self.position.map(|v| v.floor() as i32)
    }
    pub fn distance_sq(&self, to: [f64; 3]) -> f64 {
        (0..3).map(|i| (self.position[i] - to[i]).powi(2)).sum()
    }
    pub fn bounds(&self) -> ([f64; 3], [f64; 3]) {
        let [x, y, z] = self.position;
        let h = self.width / 2.0;
        ([x - h, y, z - h], [x + h, y + self.height, z + h])
    }
}

pub enum Crosshair {
    Villager(u32),
    Block([i32; 3]),
    Entity,
    /// Aimed at nothing: the block at the end of the pick ray.
    Miss([i32; 3]),
}

pub struct BlockInfo {
    pub id: String,
    pub air: bool,
    pub replaceable: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScreenKind {
    None,
    Merchant,
    Own,
    Other,
}

pub struct OfferInfo {
    pub result: String,
    pub count: i32,
    pub payment: String,
    pub price: i32,
    pub second: String,
    pub second_price: i32,
    pub enchantments: Vec<(String, i32)>,
    pub out_of_stock: bool,
}

pub struct Merchant {
    pub container: i32,
    pub xp: i32,
    pub level: i32,
    pub has_offers: bool,
    /// A server's menu, whose offers come in their own packet.
    pub remote: bool,
}

pub struct Slot {
    pub item: String,
    /// `getDestroySpeed` against the block asked about.
    pub speed: f32,
    /// `isCorrectToolForDrops`.
    pub correct: bool,
    /// Uses left, for a damageable item.
    pub durability_left: Option<i32>,
}

/// The break of a single-player dig, kept across ticks as `MultiPlayerGameMode` keeps it.
#[derive(Clone, Copy)]
pub struct Mining {
    pub pos: [i32; 3],
    pub progress: f32,
    pub per_tick: f32,
    pub ticks: u32,
}

#[derive(Clone)]
pub struct Enchantment {
    pub id: String,
    pub max_level: u32,
    pub tradeable: bool,
    pub double_price: bool,
}

/// A trait of the mod's own, so the support module can implement it for its wrapper of the game.
pub trait Access {
    fn host(&self) -> &dyn mod_api::ClientHost;
    fn host_mut(&mut self) -> &mut dyn mod_api::ClientHost;
    fn vr_in_world(&self) -> bool;
    fn vr_player(&self) -> Option<PlayerInfo>;
    /// Changes whenever the client's level does.
    fn vr_world(&self) -> WorldId;
    fn vr_paused(&self) -> bool;
    fn vr_screen(&self) -> ScreenKind;
    fn vr_villagers(&self) -> Vec<Villager>;
    fn vr_crosshair(&self) -> Crosshair;
    fn vr_block(&self, pos: [i32; 3]) -> BlockInfo;
    fn vr_workstation(&self, pos: [i32; 3]) -> Option<&'static crate::names::Workstation>;
    fn vr_requires_tool(&self, pos: [i32; 3]) -> bool;
    fn vr_hotbar(&self, against: Option<[i32; 3]>) -> (usize, Vec<Option<Slot>>);
    fn vr_select(&mut self, slot: usize);
    /// `useItemOn` the floor under `pos`, so the held block goes to `pos`.
    fn vr_place(&mut self, pos: [i32; 3]);
    fn vr_interact(&mut self, villager: u32);
    fn vr_destroy(&mut self, pos: [i32; 3], start: bool, mining: &mut Option<Mining>);
    fn vr_stop_destroy(&mut self);
    fn vr_close_menu(&mut self);
    /// Cheap checks when a menu is open. Only read the stacks during ReadTrades.
    fn vr_merchant(&self) -> Option<Merchant>;
    fn vr_offers(&self) -> Vec<OfferInfo>;
    fn vr_villager_level(&self, id: u32) -> Option<i32>;
    fn vr_particle(&mut self, at: [f64; 3]);
    fn vr_enchantments(&self) -> Vec<Enchantment>;
    fn vr_catalog(&self, profession: &str) -> Vec<crate::names::Entry>;
    fn vr_item_ids(&self) -> Vec<String>;
    /// The bound input of one of the mod's keys (`key.keyboard.j`).
    fn vr_key(&self, id: &str) -> &str;
    fn vr_hud_hidden(&self) -> bool;
}
