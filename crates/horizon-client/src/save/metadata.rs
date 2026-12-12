use super::{Level, Result, Tag, read_dat, write_dat};
use std::path::{Path, PathBuf};

pub struct ClockSnapshot {
    pub name: String,
    pub total: i64,
    pub partial: f32,
    pub rate: f32,
    pub paused: bool,
}

pub struct Snapshot {
    level: Level,
    world: PathBuf,
    clocks: Vec<ClockSnapshot>,
}

impl Snapshot {
    pub fn new(
        level: &mut Level,
        world: &Path,
        clocks: Vec<ClockSnapshot>,
    ) -> Self {
        level.ensure_player_uuid();
        if level.world_spawn.is_none() {
            level.world_spawn = level.spawn.map(|spawn| spawn.map(|value| value.floor() as i32));
        }
        Self {
            level: level.clone(),
            world: world.to_owned(),
            clocks,
        }
    }

    pub fn write(mut self) -> Result<()> {
        self.level
            .write_internal(&self.world, true, false, false, Some(self.clocks))
    }
}

pub fn write_clocks(world: &Path, clocks: Vec<ClockSnapshot>) -> Result<()> {
    let path = world.join("data/minecraft/world_clocks.dat");
    let existing = read_dat(&path);
    let mut data = match existing.as_ref().and_then(|root| root.get("data")) {
        Some(data @ Tag::Compound(_)) => data.clone(),
        _ => Tag::Compound(Default::default()),
    };
    for snapshot in clocks {
        let mut clock = match data.get(&snapshot.name) {
            Some(clock @ Tag::Compound(_)) => clock.clone(),
            _ => Tag::Compound(Default::default()),
        };
        if let Tag::Compound(map) = &mut clock {
            map.insert("total_ticks".into(), Tag::Long(snapshot.total));
            for (key, value, default) in [
                (
                    "partial_tick",
                    Tag::Float(snapshot.partial.to_bits()),
                    snapshot.partial == 0.0,
                ),
                ("rate", Tag::Float(snapshot.rate.to_bits()), snapshot.rate == 1.0),
                ("paused", Tag::Byte(i8::from(snapshot.paused)), !snapshot.paused),
            ] {
                if default {
                    map.remove(&key.into());
                } else {
                    map.insert(key.into(), value);
                }
            }
        }
        if let Tag::Compound(map) = &mut data {
            map.insert(snapshot.name.as_str().into(), clock);
        }
    }
    write_dat(
        &path,
        Tag::compound([
            ("data", data),
            ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
        ]),
    )
}
