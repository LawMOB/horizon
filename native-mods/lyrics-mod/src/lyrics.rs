//! HUD-only subset of Overtone's LRCLIB client and LRC parser (see LICENSE).

use std::io::Read;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use super::Track;

const MAX_BODY: u64 = 512 * 1024;
const USER_AGENT: &str = concat!(
    "Overtone Lyrics iOS 1.1.0 (https://github.com/cosmo-jar/",
    "Overtone-Lyrics-PRO-MAX-SUPER-ULTRA-MEGA-GIGA-PLUS)"
);

/// One request per song selection, on the lyrics worker. Missing synced lyrics
/// (including instrumental songs) leave the player and now-playing HUD usable.
pub(super) fn lookup(track: &Track) -> Vec<(u64, String)> {
    let title = track.title.trim();
    let artist = track.artist.trim();
    let artist = artist.strip_suffix(" - Topic").unwrap_or(artist);
    if title.is_empty() || artist.is_empty() || track.duration > 3600 {
        return Vec::new();
    }
    static RETRY_AT: Mutex<Option<Instant>> = Mutex::new(None);
    let Ok(mut retry_at) = RETRY_AT.try_lock() else {
        return Vec::new();
    };
    if retry_at.is_some_and(|deadline| Instant::now() < deadline) {
        return Vec::new();
    }
    static LRCLIB: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::AgentBuilder::new()
            .redirects(0)
            .timeout_connect(Duration::from_secs(4))
            .timeout(Duration::from_secs(8))
            .build()
    });
    let mut request = LRCLIB
        .get("https://lrclib.net/api/get")
        .set("User-Agent", USER_AGENT)
        .query("track_name", title)
        .query("artist_name", artist);
    if track.duration > 0 {
        request = request.query("duration", &track.duration.to_string());
    }
    let response = match request.call() {
        Ok(response) if response.status() == 200 && response.content_type() == "application/json" => {
            response
        }
        Err(ureq::Error::Status(429 | 503, response)) => {
            let seconds = response
                .header("Retry-After")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(60);
            *retry_at = Some(Instant::now() + Duration::from_secs(u64::from(seconds) + 1));
            return Vec::new();
        }
        _ => return Vec::new(),
    };
    let mut body = Vec::new();
    if response
        .into_reader()
        .take(MAX_BODY + 1)
        .read_to_end(&mut body)
        .is_err()
        || body.len() as u64 > MAX_BODY
    {
        return Vec::new();
    }
    let Ok(record) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return Vec::new();
    };
    record["syncedLyrics"].as_str().map(parse).unwrap_or_default()
}

fn timestamp(tag: &str) -> Option<u64> {
    let (minutes, seconds) = tag.split_once(':')?;
    let (seconds, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    let minutes = minutes.parse::<u32>().ok()?;
    let seconds = seconds.parse::<u32>().ok()?;
    if seconds >= 60 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut ms = 0;
    for (digit, position) in fraction.bytes().zip([100, 10, 1]) {
        ms += u64::from(digit - b'0') * position;
    }
    Some(u64::from(minutes) * 60_000 + u64::from(seconds) * 1000 + ms)
}

fn parse(lrc: &str) -> Vec<(u64, String)> {
    let mut lines = Vec::new();
    let mut offset = 0_i64;
    for line in lrc.trim_start_matches('\u{feff}').lines() {
        let mut rest = line.trim();
        if let Some(value) = rest
            .strip_prefix("[offset:")
            .and_then(|s| s.strip_suffix(']'))
        {
            offset = value.trim().parse::<i32>().map(i64::from).unwrap_or(0);
            continue;
        }
        let start = lines.len();
        while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|s| s.split_once(']')) {
            let Some(time) = timestamp(tag) else { break };
            if lines.len() >= 4096 {
                return Vec::new();
            }
            lines.push((time, String::new()));
            rest = tail.trim_start();
        }
        if start == lines.len() {
            continue;
        }
        // Discard enhanced LRC word timings. Empty lines explicitly clear the HUD.
        let mut text = String::new();
        let mut parts = rest.split('<');
        text.push_str(parts.next().unwrap_or_default());
        for part in parts {
            if let Some((tag, word)) = part.split_once('>')
                && timestamp(tag).is_some()
            {
                text.push_str(word);
            } else {
                text.push('<');
                text.push_str(part);
            }
        }
        for (_, line) in &mut lines[start..] {
            line.extend(text.trim().chars().take(256));
        }
    }
    for (time, _) in &mut lines {
        *time = time.saturating_add_signed(-offset);
    }
    lines.sort_by_key(|line| line.0);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_lines_and_pauses_follow_the_global_offset() {
        let lines = parse(
            "\u{feff}[00:12.05][00:02.1]<00:02.1>A <00:02.5>β\n[00:10.079]\n[offset:+150]",
        );
        assert_eq!(
            lines,
            vec![(1950, "A β".into()), (9929, String::new()), (11900, "A β".into())]
        );
    }
}
