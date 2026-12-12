use super::*;

#[test]
#[ignore = "daily"]
fn autosave_metadata_reopens_the_snapshot_before_a_newer_explicit_save() {
    use horizon_core::nbt::Tag;
    let mut resources = None;
    let mut game = crate::game::game_tests::tests::server_game(&mut resources);
    game.options.execution_role = execution_role::ExecutionRole::IntegratedServer;
    let dir = tempfile::tempdir().unwrap();
    game.world_root = dir.path().to_owned();
    game.world.game_time = 120;
    game.world.end_clock = 310;
    game.ui.end_clock.rate = 0.5;
    game.ui.end_clock.partial = 0.25;
    game.ui.end_clock.paused = true;
    game.level.name = "Autosaved grove".into();
    game.level.seed = 71093;
    game.level.player_uuid = Some([0, 0, 0, 2]);
    game.level.position = Some([4.0, 75.0, 9.0]);
    game.inventory[0] = Some(ItemStack {
        item: "minecraft:diamond".into(),
        count: 5,
        damage: 0,
        extra: None,
    });
    game.level.write(&game.world_root).unwrap();
    game.save_game_metadata_with(false).unwrap();
    game.world.game_time = 720;
    game.world.end_clock = 710;
    game.ui.end_clock.rate = 1.0;
    game.ui.end_clock.partial = 0.0;
    game.ui.end_clock.paused = false;
    game.level.name = "Explicit grove".into();
    game.inventory[0] = Some(ItemStack {
        item: "minecraft:iron_ingot".into(),
        count: 11,
        damage: 0,
        extra: None,
    });
    assert!(game.finish_player_autosaves(true).unwrap());
    let loaded = Level::read(dir.path()).unwrap();
    assert_eq!(loaded.name, "Autosaved grove");
    assert_eq!((loaded.seed, loaded.time), (71093, 120));
    assert_eq!(loaded.inventory, [(0, "minecraft:diamond".into(), 5, 0)]);
    let clocks = horizon_client::save::read_dat(
        &dir.path().join("data/minecraft/world_clocks.dat"),
    ).unwrap();
    let end = clocks.get("data").unwrap().get("minecraft:the_end").unwrap();
    assert_eq!(end.get("total_ticks"), Some(&Tag::Long(310)));
    assert_eq!(end.get("paused"), Some(&Tag::Byte(1)));
    assert_eq!(end.get("rate"), Some(&Tag::Float(0.5_f32.to_bits())));
    game.save_game_metadata().unwrap();
    let loaded = Level::read(dir.path()).unwrap();
    assert_eq!(loaded.name, "Explicit grove");
    assert_eq!((loaded.seed, loaded.time), (71093, 720));
    assert_eq!(loaded.inventory, [(0, "minecraft:iron_ingot".into(), 11, 0)]);
    let clocks = horizon_client::save::read_dat(
        &dir.path().join("data/minecraft/world_clocks.dat"),
    ).unwrap();
    let end = clocks.get("data").unwrap().get("minecraft:the_end").unwrap();
    assert_eq!(end.get("total_ticks"), Some(&Tag::Long(710)));
    assert_eq!(end.get("paused"), None);
    assert_eq!(end.get("rate"), None);
    assert_eq!(end.get("partial_tick"), None);
}
