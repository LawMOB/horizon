//! A small per-recording calibration table; positive values delay the lyrics.
use mod_api::{ClientHost, ConfigPath};

pub(super) const LIMIT_MS: i32 = 10_000;
const MAX_RECORDINGS: usize = 128;
const MAX_BYTES: usize = 16 * 1024;

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Timing {
    entries: Vec<(String, i32)>,
}

fn valid_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

impl Timing {
    fn path() -> ConfigPath {
        ConfigPath::new("overtone_lyrics-sync.json").expect("fixed lyric timing settings path")
    }

    pub fn load(host: &dyn ClientHost) -> Self {
        let Ok(bytes) = host.config_files().read(&Self::path()) else { return Self::default() };
        Self::from_bytes(&bytes)
    }

    fn from_bytes(bytes: &[u8]) -> Self {
        if bytes.len() > MAX_BYTES { return Self::default(); }
        let Ok(entries) = serde_json::from_slice::<Vec<(String, i32)>>(bytes) else {
            return Self::default();
        };
        if entries.len() > MAX_RECORDINGS || entries.iter().any(|(id, ms)| {
            !valid_id(id) || !(-LIMIT_MS..=LIMIT_MS).contains(ms) || ms % 100 != 0
        }) {
            return Self::default();
        }
        let mut unique = Vec::new();
        for (id, ms) in entries {
            if !unique.iter().any(|(key, _)| key == &id) {
                unique.push((id, ms));
            }
        }
        unique.retain(|(_, ms)| *ms != 0);
        Self { entries: unique }
    }

    pub fn save(&self, host: &dyn ClientHost) -> bool {
        let Ok(bytes) = serde_json::to_vec(&self.entries) else { return false };
        host.config_files().write(&Self::path(), &bytes).is_ok()
    }

    pub fn offset(&self, id: &str) -> i32 {
        self.entries.iter().find(|(key, _)| key == id).map_or(0, |(_, ms)| *ms)
    }

    /// None resets the recording. Return a value only when something changed,
    /// so the game saves once per adjustment, never once per rendered frame.
    pub fn change(&mut self, id: &str, delta: Option<i32>) -> Option<i32> {
        if !valid_id(id) || delta.is_some_and(|ms| ms % 100 != 0) { return None; }
        let old = self.offset(id);
        let next = delta.map_or(0, |ms| old.saturating_add(ms).clamp(-LIMIT_MS, LIMIT_MS));
        if old == next { return None; }
        self.entries.retain(|(key, _)| key != id);
        if next != 0 {
            self.entries.insert(0, (id.to_owned(), next));
            self.entries.truncate(MAX_RECORDINGS);
        }
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjustments_clamp_both_directions_and_reset_only_the_selected_recording() {
        let mut timing = Timing::default();
        for _ in 0..150 { timing.change("abc123456-_", Some(100)); }
        assert_eq!(timing.offset("abc123456-_"), 10_000);
        assert_eq!(timing.change("abc123456-_", Some(100)), None);
        assert_eq!(timing.change("abc123456-_", Some(-30_000)), Some(-10_000));
        assert_eq!(timing.change("def123456-_", Some(-100)), Some(-100));
        assert_eq!(timing.change("abc123456-_", None), Some(0));
        assert_eq!(timing.offset("def123456-_"), -100);
        assert_eq!(timing.offset("abc123456-_"), 0);
        assert_eq!(timing.change("abc123456-_", None), None);
    }

    #[test]
    fn settings_round_trip_and_reject_invalid_or_oversized_input() {
        let timing = Timing::from_bytes(br#"[["abc123456-_",-200],["def123456-_",500]]"#);
        assert_eq!(timing.offset("abc123456-_"), -200);
        assert_eq!(timing.offset("def123456-_"), 500);
        let bytes = serde_json::to_vec(&timing.entries).unwrap();
        assert_eq!(Timing::from_bytes(&bytes), timing);
        for bytes in [
            br#"[["short",100]]"#.as_slice(),
            br#"[["abc123456-?",100]]"#,
            br#"[["abc123456-_",101]]"#,
            br#"[["abc123456-_",10100]]"#,
            br#"[["abc123456-_",-10100]]"#,
            b"not JSON",
        ] {
            assert_eq!(Timing::from_bytes(bytes), Timing::default());
        }
        assert_eq!(Timing::from_bytes(&vec![b' '; MAX_BYTES + 1]), Timing::default());
    }

    #[test]
    fn keeps_only_the_most_recent_calibrated_recordings() {
        let mut timing = Timing::default();
        for i in 0..129 { timing.change(&format!("song{i:07}"), Some(100)); }
        assert_eq!(timing.entries.len(), 128);
        assert_eq!(timing.offset("song0000000"), 0);
        assert_eq!(timing.offset("song0000128"), 100);
        timing.change("song0000001", Some(100));
        timing.change("song0000129", Some(100));
        assert_eq!(timing.offset("song0000001"), 200);
        assert_eq!(timing.offset("song0000002"), 0);
    }
}
