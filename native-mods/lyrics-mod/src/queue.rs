//! Keep a snapshot of the selected search results until a new song is selected.
use super::Track;
use std::hash::{BuildHasher, RandomState};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// The permutation doubles as the previous/next history. Walking it in either
/// direction never allocates history or draws a new random song on each click.
#[derive(Default)]
pub(super) struct Queue {
    tracks: Vec<Track>,
    order: Vec<usize>,
    cursor: usize,
    shuffled: bool,
    repeat: Repeat,
}

impl Queue {
    pub fn select(&mut self, tracks: &[Track], index: usize) -> Option<Track> {
        let track = tracks.get(index)?.clone();
        self.tracks = tracks.to_vec();
        self.reorder(index);
        Some(track)
    }

    fn reorder(&mut self, current: usize) {
        self.order.clear();
        self.order.extend(0..self.tracks.len());
        self.cursor = current;
        if self.shuffled {
            self.order.swap(0, current);
            self.cursor = 0;
            // Shuffle just the remainder, keeping the currently playing track first.
            let seed = RandomState::new();
            for end in (2..self.order.len()).rev() {
                let other = 1 + seed.hash_one(end) as usize % end;
                self.order.swap(end, other);
            }
        }
    }

    fn next_cursor(&self, direction: i32, automatic: bool) -> Option<usize> {
        let last = self.order.len().checked_sub(1)?;
        if direction == 0 || (automatic && self.repeat == Repeat::One) {
            return Some(self.cursor);
        }
        let wrap = !automatic || self.repeat == Repeat::All;
        if direction < 0 {
            self.cursor.checked_sub(1).or_else(|| wrap.then_some(last))
        } else if self.cursor < last {
            Some(self.cursor + 1)
        } else {
            wrap.then_some(0)
        }
    }

    pub fn step(&mut self, direction: i32, automatic: bool) -> Option<Track> {
        self.cursor = self.next_cursor(direction, automatic)?;
        Some(self.tracks[self.order[self.cursor]].clone())
    }

    pub fn upcoming(&self) -> Option<&Track> {
        let next = self.next_cursor(1, true)?;
        Some(&self.tracks[self.order[next]])
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffled = !self.shuffled;
        if let Some(&current) = self.order.get(self.cursor) {
            self.reorder(current);
        }
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
    }

    pub fn shuffle(&self) -> bool {
        self.shuffled
    }

    pub fn repeat(&self) -> &'static str {
        match self.repeat {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs() -> Vec<Track> {
        ["a", "b", "c", "d"].into_iter().map(|id| Track {
            id: id.into(), title: id.into(), artist: String::new(),
            duration: 180, cover: String::new(),
        }).collect()
    }

    #[test]
    fn new_search_and_invalid_selection_keep_the_playing_queue() {
        let mut results = songs();
        let mut queue = Queue::default();
        assert_eq!(queue.select(&results, 1).unwrap().id, "b");
        results.clear();
        assert!(queue.select(&results, 0).is_none());
        assert_eq!(queue.upcoming().unwrap().id, "c");
        assert_eq!(queue.step(1, true).unwrap().id, "c");
    }

    #[test]
    fn manual_navigation_overrides_repeat_and_wraps_at_both_ends() {
        let mut queue = Queue::default();
        queue.select(&songs(), 3).unwrap();
        assert!(queue.upcoming().is_none());
        assert!(queue.step(1, true).is_none());
        assert_eq!(queue.step(1, false).unwrap().id, "a");
        assert_eq!(queue.step(-1, false).unwrap().id, "d");
        queue.cycle_repeat();
        assert_eq!(queue.step(1, true).unwrap().id, "a");
        queue.cycle_repeat();
        assert_eq!(queue.step(1, true).unwrap().id, "a");
        assert_eq!(queue.step(1, false).unwrap().id, "b");
    }

    #[test]
    fn shuffle_visits_all_songs_and_previous_retraces_actual_order() {
        let mut queue = Queue::default();
        queue.toggle_shuffle();
        let mut played = vec![queue.select(&songs(), 2).unwrap().id];
        for _ in 0..3 {
            let expected = queue.upcoming().unwrap().id.clone();
            let id = queue.step(1, true).unwrap().id;
            assert_eq!(expected, id);
            played.push(id);
        }
        assert!(queue.step(1, true).is_none());
        for id in played[..3].iter().rev() {
            assert_eq!(&queue.step(-1, false).unwrap().id, id);
        }
        queue.toggle_shuffle();
        assert_eq!(queue.upcoming().unwrap().id, "d");
        played.sort();
        assert_eq!(played, ["a", "b", "c", "d"]);
    }

    #[test]
    fn empty_and_single_song_playlists_have_no_phantom_next_song() {
        let mut queue = Queue::default();
        queue.toggle_shuffle();
        assert!(queue.step(-1, false).is_none());
        queue.select(&songs()[..1], 0).unwrap();
        assert!(queue.step(1, true).is_none());
        queue.cycle_repeat();
        assert_eq!(queue.upcoming().unwrap().id, "a");
        assert_eq!(queue.step(1, true).unwrap().id, "a");
    }
}
