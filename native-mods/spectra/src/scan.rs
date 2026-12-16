//! The scanner bridge polls only when the block layer requests a new tick.
use horizon_client::game::spectra::blocks;
use mod_api::{ClientHost, LevelRef};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Scanner {
    level: Option<LevelRef>,
    positions: Vec<[i32; 3]>,
}

impl Scanner {
    pub fn update(
        &mut self,
        host: &dyn ClientHost,
        center: [f64; 3],
        range: u32,
        selected: &BTreeSet<String>,
    ) {
        let level = host.local_player().and_then(|player| player.level(host));
        if level != self.level || level.is_none() || selected.is_empty() {
            self.clear();
        }
        let Some(level) = level.filter(|_| !selected.is_empty()) else { return; };
        self.level = Some(level);
        blocks::request(level, center, range.clamp(3, 1000), selected, &mut self.positions);
    }

    pub fn positions(&self) -> &[[i32; 3]] { &self.positions }

    pub fn clear(&mut self) {
        if self.level.take().is_some() { blocks::clear(); }
        self.positions.clear();
    }
}
