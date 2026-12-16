//! HUD-only subset of Overtone's LRCLIB client and LRC parser (see LICENSE).

use std::io::Read;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::Track;

const MAX_BODY: u64 = 512 * 1024;
const USER_AGENT: &str = concat!(
    "Overtone Lyrics iOS 1.1.0 (https://github.com/cosmo-jar/",
    "Overtone-Lyrics-PRO-MAX-SUPER-ULTRA-MEGA-GIGA-PLUS)"
);

// [line milliseconds, display text, [[word milliseconds, word text], ...]].
// Ordinary LRC has no word timing: never manufacture it from the line duration.
pub(super) type Line = (u64, String, Vec<(u64, String)>);

enum Fetch {
    Found(Value),
    Missing,
    Failed,
}

/// Match the actual recording before using its timestamps. A short search is
/// allowed after a missing exact record; both requests remain on the worker.
pub(super) fn lookup(track: &Track) -> Vec<Line> {
    let artist = artist_name(&track.artist);
    let title = title_name(&track.title, artist);
    if title.is_empty() || artist.is_empty() || track.duration > 3600 {
        return Vec::new();
    }
    static RETRY_AT: Mutex<Option<Instant>> = Mutex::new(None);
    let Ok(mut retry_at) = RETRY_AT.try_lock() else { return Vec::new() };
    if retry_at.is_some_and(|deadline| Instant::now() < deadline) {
        return Vec::new();
    }
    static LRCLIB: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::AgentBuilder::new()
            .redirects(0)
            .timeout_connect(Duration::from_secs(3))
            .build()
    });
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut request = LRCLIB
        .get("https://lrclib.net/api/get")
        .timeout(Duration::from_secs(6))
        .set("User-Agent", USER_AGENT)
        .query("track_name", title)
        .query("artist_name", artist);
    if track.duration > 0 {
        request = request.query("duration", &track.duration.to_string());
    }
    match fetch(request, &mut retry_at) {
        Fetch::Found(record) => {
            if recording_matches(&record, title, artist, track.duration) {
                if record["instrumental"].as_bool() == Some(true) { return Vec::new(); }
                let lines = record_lines(&record);
                if !lines.is_empty() { return lines; }
            }
        }
        Fetch::Missing => {}
        Fetch::Failed => return Vec::new(),
    }
    // Without a known duration, multiple similarly named recordings cannot be
    // distinguished safely. Keep only the exact endpoint's result in that case.
    if track.duration == 0 { return Vec::new(); }
    // LRCLIB asks clients to space consecutive requests by 200--500 ms.
    std::thread::sleep(Duration::from_millis(250));
    let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
        return Vec::new();
    };
    let request = LRCLIB
        .get("https://lrclib.net/api/search")
        .timeout(remaining.min(Duration::from_secs(5)))
        .set("User-Agent", USER_AGENT)
        .query("track_name", title)
        .query("artist_name", artist);
    let Fetch::Found(records) = fetch(request, &mut retry_at) else { return Vec::new() };
    let Some(records) = records.as_array() else { return Vec::new() };
    let mut matches: Vec<_> = records.iter().take(20)
        .filter(|record| record["instrumental"].as_bool() != Some(true)
            && recording_matches(record, title, artist, track.duration))
        .collect();
    matches.sort_by(|a, b| {
        let gap = |record: &Value| (record["duration"].as_f64().unwrap_or(0.0) - track.duration as f64).abs();
        gap(a).total_cmp(&gap(b))
    });
    matches.into_iter().find_map(|record| {
        let lines = record_lines(record);
        (!lines.is_empty()).then_some(lines)
    }).unwrap_or_default()
}

fn fetch(request: ureq::Request, retry_at: &mut Option<Instant>) -> Fetch {
    let response = match request.call() {
        Ok(response) if response.status() == 200 && response.content_type() == "application/json" => response,
        Err(ureq::Error::Status(404, _)) => return Fetch::Missing,
        Err(ureq::Error::Status(429 | 503, response)) => {
            let seconds = response.header("Retry-After")
                .and_then(|s| s.parse::<u32>().ok()).unwrap_or(60);
            // A bounded, process-varying delay avoids synchronized retries. No
            // active retry loop runs while the server's backoff is in effect.
            let jitter = u64::from(std::process::id() % 1000);
            *retry_at = Some(Instant::now()
                + Duration::from_secs(u64::from(seconds))
                + Duration::from_millis(1 + jitter));
            return Fetch::Failed;
        }
        _ => return Fetch::Failed,
    };
    let mut body = Vec::new();
    if response.into_reader().take(MAX_BODY + 1).read_to_end(&mut body).is_err()
        || body.len() as u64 > MAX_BODY
    {
        return Fetch::Failed;
    }
    serde_json::from_slice(&body).map(Fetch::Found).unwrap_or(Fetch::Failed)
}

fn canonical(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn artist_name(name: &str) -> &str {
    let name = name.trim();
    if name.to_ascii_lowercase().ends_with(" - topic") {
        name[..name.len() - " - topic".len()].trim_end()
    } else { name }
}

fn decoration(text: &str) -> bool {
    matches!(canonical(text).as_str(), "official audio" | "official video" | "official music video"
        | "lyric video" | "lyrics video" | "official lyric video" | "official lyrics video"
        | "lyrics" | "audio" | "video" | "visualizer" | "official visualizer" | "hd" | "hq" | "4k")
}

fn title_name<'a>(name: &'a str, artist: &str) -> &'a str {
    let mut name = name.trim();
    if let Some((prefix, tail)) = name.split_once(" - ")
        && canonical(prefix) == canonical(artist)
    {
        name = tail.trim();
    }
    loop {
        let before = name;
        for (open, close) in [('(', ')'), ('[', ']')] {
            if let Some(inner) = name.strip_suffix(close)
                && let Some((head, label)) = inner.rsplit_once(open)
                && decoration(label)
            {
                name = head.trim_end();
            }
        }
        for separator in [" - ", " | "] {
            if let Some((head, label)) = name.rsplit_once(separator)
                && decoration(label)
            {
                name = head.trim_end();
            }
        }
        if before == name { break; }
    }
    name
}

fn recording_matches(record: &Value, title: &str, artist: &str, duration: u64) -> bool {
    let Some(record_title) = record["trackName"].as_str() else { return false };
    let Some(record_artist) = record["artistName"].as_str() else { return false };
    if canonical(title_name(record_title, record_artist)) != canonical(title)
        || canonical(artist_name(record_artist)) != canonical(artist)
    {
        return false;
    }
    // LRCLIB's exact endpoint uses the same two-second duration tolerance.
    duration == 0 || record["duration"].as_f64().is_some_and(|seconds| {
        seconds.is_finite() && (seconds - duration as f64).abs() <= 2.0
    })
}

fn record_lines(record: &Value) -> Vec<Line> {
    record["syncedLyrics"].as_str().map(parse).unwrap_or_default()
}

fn timestamp(tag: &str) -> Option<u64> {
    let (minutes, seconds) = tag.split_once(':')?;
    let (seconds, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    if minutes.is_empty() || seconds.is_empty()
        || !minutes.bytes().all(|b| b.is_ascii_digit())
        || !seconds.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let minutes = minutes.parse::<u32>().ok()?;
    let seconds = seconds.parse::<u32>().ok()?;
    if seconds >= 60 { return None; }
    let mut ms = 0;
    for (digit, position) in fraction.bytes().zip([100, 10, 1]) {
        ms += u64::from(digit - b'0') * position;
    }
    Some(u64::from(minutes) * 60_000 + u64::from(seconds) * 1000 + ms)
}

// Preserve enhanced LRC's real word timestamps, including an empty final tag
// that supplies the end of the last word. Text is always passed as plain data.
fn enhanced(rest: &str) -> (String, Vec<(u64, String)>) {
    let mut text = String::new();
    let mut points = Vec::new();
    let mut cursor = 0;
    while let Some(relative) = rest[cursor..].find('<') {
        let open = cursor + relative;
        text.push_str(&rest[cursor..open]);
        if let Some(close) = rest[open..].find('>')
            && let Some(time) = timestamp(&rest[open + 1..open + close])
        {
            points.push((time, text.len()));
            cursor = open + close + 1;
        } else {
            text.push('<');
            cursor = open + 1;
        }
    }
    text.push_str(&rest[cursor..]);
    let start = text.len() - text.trim_start().len();
    let end = text.trim_end().len().max(start);
    let display: String = text[start..end].chars().take(256).collect();
    if points.is_empty() || points.len() > 128
        || points[0].1 > start
        || points.windows(2).any(|pair| pair[0].0 > pair[1].0)
        || text[start..end].chars().count() > 256
    {
        return (display, Vec::new());
    }
    let mut words = Vec::new();
    for (index, &(time, at)) in points.iter().enumerate() {
        let until = points.get(index + 1).map_or(text.len(), |point| point.1);
        let from = at.max(start);
        let to = until.min(end);
        if from < to {
            words.push((time, text[from..to].to_owned()));
        } else if index + 1 == points.len() && at == text.len() {
            words.push((time, String::new()));
        }
    }
    (display, words)
}

fn parse(lrc: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut offset = 0_i64;
    for line in lrc.trim_start_matches('\u{feff}').lines() {
        let mut rest = line.trim();
        if let Some(value) = rest.strip_prefix("[offset:").and_then(|s| s.strip_suffix(']')) {
            offset = value.trim().parse::<i32>().map(i64::from).unwrap_or(0);
            continue;
        }
        let mut times = Vec::new();
        while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|s| s.split_once(']')) {
            let Some(time) = timestamp(tag) else { break };
            if lines.len() + times.len() >= 4096 { return Vec::new(); }
            times.push(time);
            rest = tail.trim_start();
        }
        let Some(&base) = times.iter().min() else { continue };
        let (text, words) = enhanced(rest);
        for time in times {
            let shift = time - base;
            let words: Vec<(u64, String)> = words.iter()
                .map(|(at, word)| (at.saturating_add(shift), word.clone()))
                .collect();
            lines.push((time, text.clone(), words));
        }
    }
    // Preserve the existing port's convention: positive LRC offset advances the
    // transcript. The HUD's user adjustment is separate and explicitly a delay.
    for (time, _, words) in &mut lines {
        *time = time.saturating_add_signed(-offset);
        for (at, _) in words.iter_mut() { *at = at.saturating_add_signed(-offset); }
    }
    lines.sort_by_key(|line| line.0);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn real_word_times_repeated_lines_and_pauses_follow_the_global_offset() {
        let lines = parse(
            "\u{feff}[00:12.05][00:02.1]<00:02.1>A <00:02.5>β<00:03.0>\n[00:10.079]\n[offset:+150]",
        );
        assert_eq!(lines, vec![
            (1950, "A β".into(), vec![(1950, "A ".into()), (2350, "β".into()), (2850, String::new())]),
            (9929, String::new(), Vec::new()),
            (11900, "A β".into(), vec![(11900, "A ".into()), (12300, "β".into()), (12800, String::new())]),
        ]);
    }

    #[test]
    fn ordinary_or_broken_word_tags_never_manufacture_word_timing() {
        assert_eq!(parse("[00:01.12] Hello\n[offset:-80]"), vec![(1200, "Hello".into(), Vec::new())]);
        assert_eq!(parse("[00:01]a <b> c"), vec![(1000, "a <b> c".into(), Vec::new())]);
        assert_eq!(parse("[00:01]<00:02>A<00:01>B"), vec![(1000, "AB".into(), Vec::new())]);
        assert!(parse("[00:61]Invalid").is_empty());
        assert_eq!(parse("[00:00.01]Start\n[offset:+100]"), vec![(0, "Start".into(), Vec::new())]);
    }

    #[test]
    fn enhanced_words_keep_internal_whitespace_and_strip_only_outer_space() {
        let lines = parse("[00:02]<00:02>  Héllo <00:02.5>世界 <00:03>  <00:03.5>");
        assert_eq!(lines, vec![(2000, "Héllo 世界".into(), vec![
            (2000, "Héllo ".into()), (2500, "世界".into()), (3500, String::new()),
        ])]);
    }

    #[test]
    fn recording_match_keeps_live_remix_and_acoustic_versions_separate() {
        let studio = json!({"trackName":"Faded", "artistName":"Alan Walker", "duration":212.1,
            "instrumental":false, "syncedLyrics":"[00:01]Example"});
        assert!(recording_matches(&studio, "Faded", "Alan Walker", 212));
        assert!(recording_matches(&studio, "Faded", "Alan Walker", 214));
        assert!(!recording_matches(&studio, "Faded", "Alan Walker", 215));
        for title in ["Faded (Live)", "Faded (Remix)", "Faded (Acoustic)", "Faded (Sped Up)"] {
            assert!(!recording_matches(&studio, title, "Alan Walker", 212));
        }
        assert!(!recording_matches(&studio, "Faded", "Other Artist", 212));
        assert_eq!(title_name("Alan Walker - Faded (Official Video) [HD]", "Alan Walker"), "Faded");
        assert_eq!(title_name("Faded (Live at Wembley)", "Alan Walker"), "Faded (Live at Wembley)");
        assert_eq!(artist_name("Alan Walker - Topic"), "Alan Walker");
    }
}
