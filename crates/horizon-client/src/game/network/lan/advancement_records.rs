use super::*;

impl Game<'_> {
    /// `PlayerAdvancements.save`: the existing network player's advancement file.
    pub(in crate::game) fn save_guest_advancements(
        &self,
        host: &LanHost,
        guest: &horizon_client::lan::guest::Guest,
    ) {
        if !guest.placed
            || guest.released
            || !guest.participates_in_player_simulation()
            || self.adv.tree.list.is_empty()
        {
            return;
        }
        let Some(uuid) = self.records_uuid(host, guest.uuid) else {
            return;
        };
        let path = super::stats::player_json(&self.world_root, "advancements", uuid);
        let json = guest
            .advancements
            .to_json(&self.adv.tree, horizon_world::DATA_VERSION);
        if let Err(e) = super::stats::write_player_json(&path, &json) {
            log::warn!("{e}");
        }
    }
    /// `PlayerAdvancements.save` and `ServerStatsCounter.save` of a network player.
    pub(in crate::game) fn save_guest_records(
        &self,
        host: &LanHost,
        guest: &horizon_client::lan::guest::Guest,
    ) {
        if !guest.placed
            || guest.released
            || !guest.participates_in_player_simulation()
            || self.adv.tree.list.is_empty()
        {
            return;
        }
        let Some(uuid) = self.records_uuid(host, guest.uuid) else {
            return;
        };
        self.save_guest_advancements(host, guest);
        if let Some(play) = host.play.get(&guest.conn) {
            play.stats
                .write(&super::stats::player_json(&self.world_root, "stats", uuid));
        }
    }

    /// Capture the owner's current records for the autosave FIFO. The values own their
    /// data; a later live update cannot change the pending write.
    pub(in crate::game) fn queue_guest_records(
        &mut self,
        host: &LanHost,
        guest: &horizon_client::lan::guest::Guest,
    ) {
        if !guest.placed
            || guest.released
            || !guest.participates_in_player_simulation()
            || self.adv.tree.list.is_empty()
        {
            return;
        }
        let Some(uuid) = self.records_uuid(host, guest.uuid) else {
            return;
        };
        let mut records = vec![
            horizon_client::lan::playerdata::RecordSnapshot::Advancements(
                super::stats::player_json(&self.world_root, "advancements", uuid),
                guest.advancements.clone(),
                std::sync::Arc::clone(&self.adv.tree),
            ),
        ];
        if let Some(play) = host.play.get(&guest.conn) {
            records.push(
                horizon_client::lan::playerdata::RecordSnapshot::DeferredJson(
                    super::stats::player_json(&self.world_root, "stats", uuid),
                    Box::new({
                        let snapshot = play.stats.save_snapshot();
                        move || snapshot.to_json()
                    }),
                ),
            );
        }
        self.player_autosaves.enqueue_record_snapshots(records);
    }
}
