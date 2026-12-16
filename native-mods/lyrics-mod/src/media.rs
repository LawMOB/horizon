//! A selection replaces queued work. Only running requests survive a skip, and
//! their results can only be used for the matching video ID.
use super::{Track, audio, lyrics, request};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

const STREAM_TTL: Duration = Duration::from_secs(180);
const MAX_LYRICS_JSON: usize = 128 * 1024;

#[derive(Default)]
struct Jobs {
    in_flight: Vec<(String, Receiver<Option<(Instant, String)>>)>,
    cache: VecDeque<(String, Instant, String)>,
    waiting: bool,
}

impl Jobs {
    fn invalidate(&mut self, id: &str) {
        self.cache.retain(|(key, ..)| key != id);
        for (key, _) in &mut self.in_flight {
            if key.as_str() == id {
                // Count this job against the worker limit but discard its result.
                key.clear();
            }
        }
    }

    fn cached(&self, id: &str, ttl: Duration) -> Option<&String> {
        self.cache.iter().find(|(key, fetched, _)| key == id && fetched.elapsed() < ttl)
            .map(|(_, _, value)| value)
    }

    fn start(&mut self, track: &Track, resolve: fn(&Track) -> Option<String>) -> bool {
        let work = track.clone();
        let Some(rx) = request(move || resolve(&work).map(|value| (Instant::now(), value))) else {
            return false;
        };
        self.in_flight.push((track.id.clone(), rx));
        true
    }

    fn running(&self, id: &str) -> bool {
        self.in_flight.iter().any(|(key, _)| key == id)
    }

    fn poll(
        &mut self,
        track: &Track,
        limit: usize,
        ttl: Duration,
        resolve: fn(&Track) -> Option<String>,
    ) -> Option<Option<String>> {
        if !self.waiting && self.in_flight.is_empty() {
            return None;
        }
        let mut failed = false;
        self.in_flight.retain(|(id, rx)| {
            let result = match rx.try_recv() {
                Ok(value) => value,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => None,
            };
            if !id.is_empty() {
                if let Some((fetched, value)) = result {
                    self.cache.retain(|(key, ..)| key != id);
                    self.cache.push_front((id.clone(), fetched, value));
                    self.cache.truncate(6);
                } else if id == &track.id {
                    failed = true;
                }
            }
            false
        });
        if !self.waiting {
            return None;
        }
        if let Some(value) = self.cached(&track.id, ttl).cloned() {
            self.waiting = false;
            return Some(Some(value));
        }
        if !failed && (self.in_flight.len() >= limit || self.running(&track.id)) {
            return None;
        }
        if !failed && self.start(track, resolve) {
            return None;
        }
        self.waiting = false;
        Some(None)
    }
}

fn stream(track: &Track) -> Option<String> {
    audio::stream(&track.id)
}

fn lines(track: &Track) -> Option<String> {
    let lines = lyrics::lookup(track);
    if lines.is_empty() {
        return None;
    }
    // Spelling out a large transcript on every tick would stall the game.
    serde_json::to_string(&lines).ok().filter(|s| s.len() <= MAX_LYRICS_JSON)
}

#[derive(Default)]
pub(super) struct Media {
    track: Option<Track>,
    streams: Jobs,
    lyrics: Jobs,
    prefetch: Option<Instant>,
}

impl Media {
    pub fn select(&mut self, track: &Track, retry: bool) {
        self.track = Some(track.clone());
        if retry {
            self.streams.invalidate(&track.id);
        }
        self.streams.waiting = true;
        self.lyrics.waiting = true;
        self.prefetch = None;
    }

    /// Refresh only the audio URL. The HUD keeps its lyrics, play/pause intent
    /// and position; a retry must not become another track selection.
    pub fn refresh(&mut self) {
        let Some(current) = &self.track else { return };
        self.streams.invalidate(&current.id);
        self.streams.waiting = true;
        self.prefetch = None;
    }

    /// Emit each result once. A missing URL becomes null on the HUD, and a
    /// missing transcript becomes an empty array so playback can continue.
    pub fn poll(&mut self, upcoming: Option<&Track>) -> (Option<Option<String>>, Option<String>) {
        let Some(current) = &self.track else { return (None, None) };
        let url = self.streams.poll(current, 2, STREAM_TTL, stream);
        let text = self.lyrics.poll(current, 1, Duration::MAX, lines)
            .map(|s| s.unwrap_or_else(|| "[]".into()));
        if matches!(url, Some(Some(_))) {
            self.prefetch = Some(Instant::now());
        }
        // Keep one stream slot free for an immediate skip, even on a slow network.
        // Long songs would outlive an immediate prefetch. Allow 30s for startup.
        if let Some(started) = self.prefetch
            && started.elapsed().as_secs() >= current.duration.saturating_sub(150)
            && self.streams.in_flight.is_empty()
            && let Some(next) = upcoming
            && next.id != current.id
            && self.streams.cached(&next.id, STREAM_TTL).is_none()
        {
            self.prefetch = None;
            self.streams.start(next, stream);
        }
        (url, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn song(id: &str) -> Track {
        Track {
            id: id.into(), title: id.into(), artist: String::new(),
            cover: String::new(), duration: 180,
        }
    }

    #[test]
    fn skips_ignore_late_results_but_previous_can_reuse_them() {
        let mut media = Media::default();
        let (a, a_rx) = mpsc::channel();
        let (b, b_rx) = mpsc::channel();
        media.streams.in_flight = vec![("a".into(), a_rx), ("b".into(), b_rx)];
        for id in ["a", "b"] {
            media.lyrics.cache.push_back((id.into(), Instant::now(), "[]".into()));
            media.select(&song(id), false);
        }
        a.send(Some((Instant::now(), "first".into()))).unwrap();
        assert_eq!(media.poll(None), (None, Some("[]".into())));
        b.send(None).unwrap();
        assert_eq!(media.poll(None), (Some(None), None));
        media.select(&song("a"), false);
        assert_eq!(media.poll(None).0, Some(Some("first".into())));
        assert_eq!(media.poll(None), (None, None));
    }

    #[test]
    fn retry_ignores_cached_and_already_pending_urls() {
        let mut media = Media::default();
        let (old, old_rx) = mpsc::channel();
        let (new, new_rx) = mpsc::channel();
        media.streams.cache.push_back(("a".into(), Instant::now(), "expired".into()));
        media.streams.in_flight.push(("a".into(), old_rx));
        media.select(&song("a"), false);
        media.lyrics.waiting = false;
        media.refresh();
        assert!(!media.lyrics.waiting);
        media.streams.in_flight.push(("a".into(), new_rx));
        old.send(Some((Instant::now(), "ignored".into()))).unwrap();
        let poll = |jobs: &mut Jobs| jobs.poll(&song("a"), 2, STREAM_TTL, |_| None);
        assert_eq!(poll(&mut media.streams), None);
        new.send(Some((Instant::now(), "fresh".into()))).unwrap();
        assert_eq!(poll(&mut media.streams), Some(Some("fresh".into())));
    }
}
