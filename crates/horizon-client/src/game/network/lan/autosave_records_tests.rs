use super::*;

#[test]
#[ignore = "daily"]
fn owner_autosave_records_keep_their_snapshot_and_newer_explicit_save() {
    let mut resources = None;
    let mut game = crate::game::game_tests::tests::server_game(&mut resources);
    let _rx = world_spawn_sync_tests::host_for(&mut game);
    let dir = tempfile::tempdir().unwrap();
    game.world_root = dir.path().to_owned();
    game.level.player_uuid = Some([0, 0, 0, 47]);
    game.lan.as_mut().unwrap().owner = Some(Owner { uuid: 1, saved: None });
    game.advancement_tree();
    assert!(game.adv.tree.find_id("minecraft:story/root").is_some());
    {
        let host = game.lan.as_mut().unwrap();
        host.play
            .entry(1)
            .or_default()
            .stats
            .add("used", "minecraft:diamond_sword", 3);
        host.hub.guests.update(0, |guest| {
            assert!(guest.placed && !guest.released);
            guest.advancements.grant(
                "minecraft:story/root",
                "crafting_table",
                "2026-12-12 00:00:00 +0000",
            );
        });
    }
    assert!(game.store_owner_with_records(false).is_some());
    // Live edits after enqueue must not change the older snapshot that reaches disk.
    {
        let host = game.lan.as_mut().unwrap();
        host.play
            .get_mut(&1)
            .unwrap()
            .stats
            .add("used", "minecraft:diamond_sword", 8);
        host.hub.guests.update(0, |guest| {
            guest
                .advancements
                .revoke("minecraft:story/root", "crafting_table");
        });
    }
    assert!(game.finish_player_autosaves(true).unwrap());
    let stats_file = stats::player_json(dir.path(), "stats", [0, 0, 0, 47]);
    let advancement_file = stats::player_json(dir.path(), "advancements", [0, 0, 0, 47]);
    let read = |path: &std::path::Path| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    };
    assert_eq!(
        read(&stats_file)["stats"]["minecraft:used"]["minecraft:diamond_sword"],
        3
    );
    assert_eq!(read(&advancement_file)["minecraft:story/root"]["done"], true);
    assert!(!stats::player_json(dir.path(), "stats", [0, 0, 0, 1]).exists());
    // The synchronous owner API drains the FIFO before replacing these records.
    assert!(game.store_owner().is_some());
    assert_eq!(
        read(&stats_file)["stats"]["minecraft:used"]["minecraft:diamond_sword"],
        11
    );
    assert!(read(&advancement_file).get("minecraft:story/root").is_none());
}
