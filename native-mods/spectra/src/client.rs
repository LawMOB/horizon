//! Read-only bridge compiled inside horizon-client. Sample the same tracked
//! living bodies as the renderer; no Game reference survives this callback.
use super::Game;
use horizon_core::geometry::{Aabb, Vec3};
use mod_api::LevelRef;
use std::cell::RefCell;

#[path = "blocks_client.rs"]
pub mod blocks;

const MAX_BODIES: usize = 4096;

/// Owned per-tick data, reused between ticks to avoid per-frame allocations.
#[derive(Default)]
pub struct Body {
    pub id: u32,
    pub kind: String,
    pub name: String,
    pub bounds: [[f64; 3]; 2],
    pub motion: [f64; 3],
    pub yaw: f32,
    pub previous_yaw: f32,
    pub limb_position: f32,
    pub limb_speed: f32,
    pub previous_limb_speed: f32,
    pub hp: f32,
    pub max_hp: f32,
}

#[derive(Clone, Copy)]
struct Request {
    level: LevelRef,
    center: [f64; 3],
    distance_squared: f64,
    players: bool,
    mobs: bool,
    names: bool,
}

impl Request {
    fn contains(self, position: Vec3) -> bool {
        let dx = position.x - self.center[0];
        let dz = position.z - self.center[2];
        dx * dx + dz * dz <= self.distance_squared
    }
}

#[derive(Default)]
struct Samples {
    requested: Option<Request>,
    level: Option<LevelRef>,
    items: Vec<Body>,
    count: usize,
}

thread_local! {
    static BODIES: RefCell<Samples> = RefCell::new(Samples::default());
}

/// Read this tick and request the next one. A different open level cannot
/// consume samples from the previous world, even when entity IDs are reused.
pub fn with_bodies(
    level: LevelRef,
    center: [f64; 3],
    distance: f64,
    players: bool,
    mobs: bool,
    names: bool,
    read: impl FnOnce(&[Body]),
) {
    BODIES.with_borrow_mut(|samples| {
        if samples.level != Some(level) {
            samples.count = 0;
        }
        samples.requested = (players || mobs).then_some(Request {
            level, center, distance_squared: distance * distance, players, mobs, names,
        });
        read(&samples.items[..samples.count]);
    });
}

/// Called when the layers/world/mod are disabled; requests are not persistent.
pub fn clear_bodies() {
    BODIES.with_borrow_mut(Samples::clear);
}

impl Samples {
    fn clear(&mut self) {
        self.requested = None;
        self.level = None;
        self.count = 0;
    }

    fn push(
        &mut self,
        id: u32,
        kind: &str,
        bounds: Aabb,
        delta: Vec3,
        yaw: f32,
        previous_yaw: f32,
        hp: f32,
        max_hp: f32,
    ) -> &mut Body {
        if self.items.len() == self.count { self.items.push(Body::default()); }
        let body = &mut self.items[self.count];
        self.count += 1;
        let (lo, hi) = (bounds.min_position(), bounds.max_position());
        body.id = id;
        body.kind.clear();
        body.kind.push_str(kind);
        body.name.clear();
        body.bounds = [[lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z]];
        body.motion = [delta.x, delta.y, delta.z];
        body.yaw = yaw;
        body.previous_yaw = previous_yaw;
        body.limb_position = 0.0;
        body.limb_speed = 0.0;
        body.previous_limb_speed = 0.0;
        body.hp = hp;
        body.max_hp = max_hp;
        body
    }

    fn collect(&mut self, game: &Game<'_>) {
        self.count = 0;
        let Some(request) = self.requested.take() else {
            self.level = None;
            return;
        };
        if game.native_client_level() != Some(request.level) {
            self.clear();
            return;
        }
        let Some(remote) = game.remote.as_ref().filter(|r| r.has_level()) else {
            self.clear();
            return;
        };
        self.level = Some(request.level);
        for mob in &game.mobs {
            let player = mob.kind.id == "minecraft:player";
            if mob.removed || !mob.health.is_finite() || mob.health <= 0.0
                || mob.id as i32 == remote.entity_id
                || !(if player { request.players } else { request.mobs })
                || remote.tracked(mob.id as i32).is_none()
                || !request.contains(mob.position)
            {
                continue;
            }
            if self.count >= MAX_BODIES { break; }
            let body = self.push(
                mob.id, &mob.kind.id, mob.bounds(), mob.position.subtract(mob.previous),
                mob.body_yaw, mob.previous_body_yaw, mob.health, mob.attrs.max_health,
            );
            body.limb_position = mob.limb_position;
            body.limb_speed = mob.limb_speed;
            body.previous_limb_speed = mob.previous_limb_speed;
            if request.names {
                if player && let Some((_, name)) = remote.level_player(mob.id as i32) {
                    body.name.push_str(name.unwrap_or_default());
                } else if let Some(name) = &mob.custom_name {
                    body.name.push_str(name);
                }
            }
        }
        if !request.mobs { return; }
        for stand in &game.armor_stands {
            if !stand.health.is_finite() || stand.health <= 0.0
                || remote.tracked(stand.id as i32).is_none()
                || !request.contains(stand.position)
            { continue; }
            if self.count >= MAX_BODIES { break; }
            let body = self.push(
                stand.id, "minecraft:armor_stand", stand.bounds(), stand.position.subtract(stand.previous),
                stand.yaw, stand.previous_yaw, stand.health, 20.0,
            );
            if request.names && let Some(name) = &stand.custom_name {
                body.name.push_str(&name.plain());
            }
        }
        if self.count < MAX_BODIES
            && let Some(dragon) = game.dragon.as_ref().filter(|d| {
                d.id != 0 && d.health.is_finite() && d.health > 0.0
                    && remote.tracked(d.id as i32).is_some() && request.contains(d.position)
            })
        {
            // Same 16 x 8 body as Horizon's query, excluding its eight parts.
            let p = dragon.position;
            let bounds = Aabb::new(
                Vec3::new(p.x - 8.0, p.y, p.z - 8.0),
                Vec3::new(p.x + 8.0, p.y + 8.0, p.z + 8.0),
            );
            self.push(dragon.id, "minecraft:ender_dragon", bounds, p.subtract(dragon.previous),
                dragon.yaw, dragon.previous_yaw, dragon.health, super::dragon::MAX_HEALTH);
        }
    }
}

pub(super) fn tick(game: &Game<'_>) {
    if !mod_api::__private::mod_index("horizon_spectra").is_some_and(mod_api::__private::mod_index_on) {
        clear_bodies();
        blocks::clear();
        return;
    }
    blocks::tick(game);
    BODIES.with_borrow_mut(|samples| samples.collect(game));
}
