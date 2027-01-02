//! Integration test for world capture -> `.litematic` save -> reload round-trip.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::compare::scan::WorldDataProvider;
use crate::schematic::capture::{capture_region, save_with_backup, CaptureOptions};
use crate::schematic::litematic::load_schematic;
use crate::schematic::palette::PaletteEntry;

struct FixtureWorld {
    blocks: HashMap<(i32, i32, i32), (String, Vec<(String, String)>)>,
}

impl FixtureWorld {
    fn new() -> Self {
        Self {
            blocks: HashMap::new(),
        }
    }
    fn set(&mut self, x: i32, y: i32, z: i32, state: &str) {
        let entry = PaletteEntry::parse_state_string(state).unwrap();
        self.blocks
            .insert((x, y, z), (entry.block_id, entry.properties));
    }
}

impl WorldDataProvider for FixtureWorld {
    fn get_block(&self, x: i32, y: i32, z: i32) -> Option<(String, Vec<(String, String)>)> {
        self.blocks.get(&(x, y, z)).cloned()
    }
    fn is_chunk_loaded(&self, _chunk_x: i32, _chunk_z: i32) -> bool {
        true
    }
    fn min_y(&self) -> i32 {
        -64
    }
    fn height(&self) -> i32 {
        384
    }
}

#[test]
fn capture_save_and_reload_preserves_variant_properties() {
    let states = [
        (0, 0, 0, "minecraft:oak_stairs[facing=east,half=top,shape=straight,waterlogged=false]"),
        (1, 0, 0, "minecraft:stone_stairs[facing=north,half=bottom,shape=inner_left,waterlogged=true]"),
        (2, 0, 0, "minecraft:stone_slab[type=top,waterlogged=false]"),
        (3, 0, 0, "minecraft:oak_slab[type=bottom,waterlogged=true]"),
        (0, 0, 1, "minecraft:glass"),
        (1, 0, 1, "minecraft:light_gray_stained_glass"),
        (2, 0, 1, "minecraft:glass_pane[east=true,north=false,south=true,waterlogged=false,west=false]"),
        (3, 0, 1, "minecraft:red_carpet"),
        (0, 0, 2, "minecraft:tripwire[attached=true,disarmed=false,east=true,north=false,powered=true,south=false,west=true]"),
        (1, 0, 2, "minecraft:tripwire_hook[attached=true,facing=west,powered=true]"),
    ];
    let mut world = FixtureWorld::new();
    for &(x, y, z, state) in &states {
        world.set(x, y, z, state);
    }
    let options = CaptureOptions {
        name: "integration".into(),
        author: "CI".into(),
        description: "round-trip".into(),
        include_air: false,
        unloaded_as_air: false,
    };
    let schematic = capture_region(&world, (0, 0, 0, 3, 0, 2), &options).unwrap();
    assert_eq!(schematic.total_block_count(), states.len());

    let dir = std::env::temp_dir().join(format!(
        "rustematica_integration_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let path = dir.join("integration.litematic");
    save_with_backup(&schematic, &path, false).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let loaded = load_schematic(&bytes).unwrap();
    assert_eq!(loaded.total_block_count(), states.len());
    for &(x, y, z, state) in &states {
        let expected = PaletteEntry::parse_state_string(state).unwrap();
        let actual = loaded.regions[0].entry_at(x, y, z).unwrap();
        assert_eq!(actual.block_id, expected.block_id, "block at {x},{y},{z}");
        let mut a = actual.properties.clone();
        let mut e = expected.properties.clone();
        a.sort();
        e.sort();
        assert_eq!(a, e, "properties at {x},{y},{z}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
