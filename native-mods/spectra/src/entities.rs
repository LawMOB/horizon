//! Owned ESP targets. The client bridge is read only and scoped to one open
//! level; the mod never asks the server for entities or expands render distance.
use super::settings::{Config, ENTITIES, PLAYERS};
use horizon_client::game::spectra::{self, Body};
use mod_api::{ClientHost, LevelRef};

type Point = [f64; 3];
type Bone = [Point; 2];
const MAX_TARGETS: usize = 768;

#[derive(Default)]
pub(super) struct Target {
    pub player: bool,
    pub name: Option<String>,
    pub health: Option<(f32, f32)>,
    current: [Point; 2],
    motion: Point,
    yaw: f32,
    previous_yaw: f32,
    limb_position: f32,
    limb_speed: f32,
    previous_limb_speed: f32,
    humanoid: bool,
    distance_squared: f64,
}

fn fraction(partial_tick: f32) -> f64 {
    if partial_tick.is_finite() { f64::from(partial_tick.clamp(0.0, 1.0)) } else { 1.0 }
}

fn angle(previous: f32, current: f32, t: f64) -> f64 {
    let previous = f64::from(previous);
    let current = f64::from(current);
    if !previous.is_finite() || !current.is_finite() { return 0.0; }
    previous + ((current - previous + 180.0).rem_euclid(360.0) - 180.0) * t
}

impl Target {
    pub fn bounds(&self, partial_tick: f32) -> [Point; 2] {
        let back = 1.0 - fraction(partial_tick);
        self.current.map(|point| std::array::from_fn(|i| point[i] - self.motion[i] * back))
    }

    /// A lightweight articulated body guide, rather than model-part geometry.
    /// Use the game's gait/yaw and interpolation so lines move with the entity.
    pub fn bones(&self, partial_tick: f32) -> [Bone; 12] {
        let t = fraction(partial_tick);
        let [lo, hi] = self.bounds(partial_tick);
        let center = [(lo[0] + hi[0]) * 0.5, lo[1], (lo[2] + hi[2]) * 0.5];
        let height = hi[1] - lo[1];
        let width = (hi[0] - lo[0]).min(hi[2] - lo[2]);
        let yaw = angle(self.previous_yaw, self.yaw, t).to_radians();
        let (sin, cos) = yaw.sin_cos();
        let local = |x: f64, y: f64, z: f64| -> Point {
            [center[0] + x * cos - z * sin, center[1] + y, center[2] + x * sin + z * cos]
        };
        let speed = (f64::from(self.previous_limb_speed) * (1.0 - t)
            + f64::from(self.limb_speed) * t).clamp(0.0, 1.0);
        let phase = (f64::from(self.limb_position) - f64::from(self.limb_speed) * (1.0 - t)) * 0.6662;
        let swing = if phase.is_finite() && speed.is_finite() {
            phase.cos() * speed * height * 0.20
        } else { 0.0 };
        if self.humanoid {
            let shoulder = width * 0.33;
            let hip = width * 0.17;
            let neck = local(0.0, height * 0.83, 0.0);
            let head = local(0.0, height * 0.97, 0.0);
            let pelvis = local(0.0, height * 0.50, 0.0);
            let ls = local(-shoulder, height * 0.78, 0.0);
            let rs = local(shoulder, height * 0.78, 0.0);
            let le = local(-shoulder, height * 0.63, swing * 0.5);
            let re = local(shoulder, height * 0.63, -swing * 0.5);
            let lh = local(-shoulder, height * 0.49, swing);
            let rh = local(shoulder, height * 0.49, -swing);
            let lp = local(-hip, height * 0.50, 0.0);
            let rp = local(hip, height * 0.50, 0.0);
            let lk = local(-hip, height * 0.27, -swing * 0.45);
            let rk = local(hip, height * 0.27, swing * 0.45);
            let lf = local(-hip, height * 0.03, -swing * 0.9);
            let rf = local(hip, height * 0.03, swing * 0.9);
            [[neck, head], [pelvis, neck], [ls, rs], [ls, le], [le, lh], [rs, re],
                [re, rh], [lp, rp], [lp, lk], [lk, lf], [rp, rk], [rk, rf]]
        } else {
            // A four-legged guide for non-humanoids. Different models may have
            // more limbs/wings; their precise geometry remains the game's job.
            let side = width * 0.32;
            let length = (hi[0] - lo[0]).max(hi[2] - lo[2]);
            let front = local(0.0, height * 0.68, length * 0.28);
            let back = local(0.0, height * 0.68, -length * 0.28);
            let head = local(0.0, height * 0.90, length * 0.42);
            let fl = local(-side, height * 0.65, length * 0.28);
            let fr = local(side, height * 0.65, length * 0.28);
            let bl = local(-side, height * 0.65, -length * 0.28);
            let br = local(side, height * 0.65, -length * 0.28);
            let fk1 = local(-side, height * 0.33, length * 0.28 + swing * 0.5);
            let fk2 = local(side, height * 0.33, length * 0.28 - swing * 0.5);
            let bk1 = local(-side, height * 0.33, -length * 0.28 - swing * 0.5);
            let bk2 = local(side, height * 0.33, -length * 0.28 + swing * 0.5);
            [[back, front], [front, head], [fl, fr], [bl, br],
                [fl, fk1], [fk1, local(-side, height * 0.03, length * 0.28 + swing)],
                [fr, fk2], [fk2, local(side, height * 0.03, length * 0.28 - swing)],
                [bl, bk1], [bk1, local(-side, height * 0.03, -length * 0.28 - swing)],
                [br, bk2], [bk2, local(side, height * 0.03, -length * 0.28 + swing)]]
        }
    }

    fn read(&mut self, body: &Body, config: &Config, host: &dyn ClientHost, distance_squared: f64) {
        self.player = body.kind == "minecraft:player";
        let layer = config.layers[if self.player { PLAYERS } else { ENTITIES }];
        self.current = body.bounds;
        self.motion = body.motion;
        self.yaw = body.yaw;
        self.previous_yaw = body.previous_yaw;
        self.limb_position = body.limb_position;
        self.limb_speed = body.limb_speed;
        self.previous_limb_speed = body.previous_limb_speed;
        self.distance_squared = distance_squared;
        self.health = (layer.health && body.hp.is_finite() && body.max_hp.is_finite() && body.max_hp > 0.0)
            .then_some((body.hp.max(0.0), body.max_hp));
        let (namespace, kind) = body.kind.split_once(':').unwrap_or(("minecraft", &body.kind));
        self.humanoid = self.player || [
            "armor_stand", "zombie", "husk", "drowned", "zombie_villager", "skeleton",
            "stray", "bogged", "wither_skeleton", "enderman", "piglin", "piglin_brute",
            "zombified_piglin", "villager", "wandering_trader", "pillager", "vindicator",
            "evoker", "illusioner", "witch", "vex", "allay", "iron_golem", "snow_golem",
            "copper_golem", "warden", "creaking", "breeze",
        ].contains(&kind);
        if layer.names {
            let name = self.name.get_or_insert_with(String::new);
            name.clear();
            if body.name.is_empty() {
                let key = format!("entity.{namespace}.{}", kind.replace('/', "."));
                if let Some(label) = host.translate(&key) { name.push_str(&label); }
                else { name.push_str(&kind.replace('_', " ")); }
            } else {
                name.push_str(&body.name);
            }
        } else { self.name = None; }
    }
}

#[derive(Default)]
pub(super) struct Entities {
    level: Option<LevelRef>,
    items: Vec<Target>,
    count: usize,
}

impl Entities {
    pub fn update(&mut self, host: &dyn ClientHost, config: &Config) {
        let players = config.layers[PLAYERS].enabled;
        let mobs = config.layers[ENTITIES].enabled;
        let current = host.local_player().and_then(|player| {
            Some((player.entity().level(host)?, player.entity().position(host)?))
        });
        let Some((level, center)) = current.filter(|(_, p)| p.iter().all(|v| v.is_finite())) else {
            self.clear();
            return;
        };
        if !players && !mobs { self.clear(); return; }
        if self.level != Some(level) { self.clear(); }
        self.level = Some(level);
        self.count = 0;
        let distance = f64::from(host.graphics_options().render_distance.max(1)) * 16.0;
        let maximum = distance * distance;
        let names = (players && config.layers[PLAYERS].names) || (mobs && config.layers[ENTITIES].names);
        spectra::with_bodies(level, center, distance, players, mobs, names, |bodies| {
            for body in bodies {
                let player = body.kind == "minecraft:player";
                if !(if player { players } else { mobs }) || body.hp <= 0.0 { continue; }
                let [lo, hi] = body.bounds;
                if !lo.iter().chain(&hi).chain(&body.motion).all(|n| n.is_finite())
                    || (0..3).any(|i| hi[i] <= lo[i])
                { continue; }
                let dx = (lo[0] + hi[0]) * 0.5 - center[0];
                let dz = (lo[2] + hi[2]) * 0.5 - center[2];
                let squared = dx * dx + dz * dz;
                if squared > maximum { continue; }
                if self.items.len() == self.count { self.items.push(Target::default()); }
                self.items[self.count].read(body, config, host, squared);
                self.count += 1;
            }
        });
        // The renderer has a shared draw budget; nearby targets receive it first.
        self.items[..self.count].sort_unstable_by(|a, b| a.distance_squared.total_cmp(&b.distance_squared));
        self.count = self.count.min(MAX_TARGETS);
    }

    pub fn targets(&self) -> &[Target] { &self.items[..self.count] }

    pub fn clear(&mut self) {
        self.level = None;
        self.count = 0;
        spectra::clear_bodies();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_box_and_wrapped_yaw_follow_the_render_tick() {
        let target = Target {
            current: [[10.0, 20.0, 30.0], [11.0, 22.0, 31.0]],
            motion: [4.0, -2.0, 6.0],
            ..Target::default()
        };
        assert_eq!(target.bounds(0.0), [[6.0, 22.0, 24.0], [7.0, 24.0, 25.0]]);
        assert_eq!(target.bounds(0.5), [[8.0, 21.0, 27.0], [9.0, 23.0, 28.0]]);
        assert_eq!(target.bounds(1.0), [[10.0, 20.0, 30.0], [11.0, 22.0, 31.0]]);
        assert_eq!(target.bounds(f32::NAN), target.current);
        assert_eq!(angle(179.0, -179.0, 0.5), 180.0);
    }
}
