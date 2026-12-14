//! Guest catalog search, adapted from Overtone's YouTube Music provider.
//! The audio worker resolves tracks separately from catalog search.

use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;

use serde_json::{Value, json};

use super::Track;

const SEARCH: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
const MAX_BODY: u64 = 4 * 1024 * 1024;
const MAX_TRACKS: usize = 12;

pub(super) fn search(query: &str) -> Result<Vec<Track>, ()> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let body = json!({
        "context": { "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": "1.20260101.01.00",
            "hl": "en"
        }},
        "query": query,
        // Select Songs to prefer audio releases with accurate artist and duration.
        "params": "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D",
    });
    static CATALOG: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::AgentBuilder::new()
            .redirects(0)
            .timeout_connect(Duration::from_secs(5))
            .timeout(Duration::from_secs(12))
            .build()
    });
    let response = CATALOG
        .post(SEARCH)
        .set("Content-Type", "application/json")
        .set("Origin", "https://music.youtube.com")
        .set("Referer", "https://music.youtube.com/")
        .send_bytes(body.to_string().as_bytes())
        .map_err(|_| ())?;
    if response.status() != 200 {
        return Err(());
    }
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(MAX_BODY + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    if bytes.len() as u64 > MAX_BODY {
        return Err(());
    }
    let page: Value = serde_json::from_slice(&bytes).map_err(|_| ())?;
    let mut results = Vec::new();
    collect(page.get("contents").ok_or(())?, &mut results);
    Ok(results)
}

fn collect(node: &Value, results: &mut Vec<Track>) {
    if results.len() >= MAX_TRACKS {
        return;
    }
    match node {
        Value::Object(fields) => {
            if let Some(item) = fields.get("musicResponsiveListItemRenderer") {
                if let Some(track) = parse_track(item)
                    && !results.iter().any(|existing| existing.id == track.id)
                {
                    results.push(track);
                }
                return;
            }
            for child in fields.values() {
                collect(child, results);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect(item, results);
            }
        }
        _ => {}
    }
}

fn parse_track(item: &Value) -> Option<Track> {
    let columns = item.get("flexColumns")?.as_array()?;
    let mut runs = columns.iter().filter_map(|col| {
        col.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs")?
            .as_array()
    });
    let heading = runs.next()?;
    let id = [
        item.pointer("/playlistItemData/videoId"),
        heading.first()?.pointer("/navigationEndpoint/watchEndpoint/videoId"),
        item.pointer("/navigationEndpoint/watchEndpoint/videoId"),
        item.pointer(concat!(
            "/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer",
            "/playNavigationEndpoint/watchEndpoint/videoId"
        )),
    ]
    .into_iter()
    .flatten()
    .find_map(Value::as_str)?;
    if id.len() != 11
        || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    let title: String = heading
        .iter()
        .filter_map(|run| run.get("text")?.as_str())
        .collect();
    let title = title.trim();
    if title.is_empty() {
        return None;
    }
    let mut artists = Vec::new();
    let mut fallback = None;
    let mut duration = 0;
    for run in runs.flatten() {
        let Some(part) = run.get("text").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if let Some(seconds) = parse_duration(part) {
            duration = seconds;
            continue;
        }
        let browse_id = run
            .pointer("/navigationEndpoint/browseEndpoint/browseId")
            .and_then(Value::as_str);
        if browse_id.is_some_and(|id| id.starts_with("UC")) {
            artists.push(part);
        } else if browse_id.is_none()
            && fallback.is_none()
            && !matches!(part, "" | "•" | "," | "&" | "Song" | "Video" | "Single")
            && !part.ends_with(" views")
            && !part.ends_with(" plays")
        {
            fallback = Some(part);
        }
    }
    if duration == 0 {
        duration = item
            .pointer("/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text/runs/0/text")
            .and_then(Value::as_str)
            .and_then(parse_duration)
            .unwrap_or_default();
    }
    Some(Track {
        id: id.to_owned(),
        cover: cover_url(item, id),
        title: title.chars().take(180).collect(),
        artist: if artists.is_empty() {
            fallback.unwrap_or_default().chars().take(120).collect()
        } else {
            artists.join(", ").chars().take(120).collect()
        },
        duration,
    })
}

// Album art near 144px stays sharp in the small Retina HUD without fetching
// the largest image for every song.
fn cover_url(item: &Value, id: &str) -> String {
    let thumbnails = item
        .get("thumbnail")
        .or_else(|| item.get("thumbnailRenderer"))
        .and_then(|v| v.pointer("/musicThumbnailRenderer/thumbnail/thumbnails"))
        .and_then(Value::as_array);
    thumbnails
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let url = t.get("url")?.as_str()?;
            let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
            if path.is_empty() || url.len() > 2048
                || !url.bytes().all(|b| b.is_ascii_graphic() && !matches!(b, b'\\' | b'"' | b'\'' | b'<' | b'>'))
                || !host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
                || !["ytimg.com", "ggpht.com", "googleusercontent.com"].iter().any(|&domain| {
                    host == domain || host.strip_suffix(domain).is_some_and(|prefix| prefix.ends_with('.'))
                })
            {
                return None;
            }
            let width = t.get("width").and_then(Value::as_u64).unwrap_or_default();
            let height = t.get("height").and_then(Value::as_u64).unwrap_or_default();
            let score = (width == 0 || width != height, width.abs_diff(144));
            Some((score, url))
        })
        .min_by_key(|(score, _)| *score)
        .map(|(_, url)| url.to_owned())
        .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
}

fn parse_duration(text: &str) -> Option<u64> {
    let (left, seconds) = text.trim().rsplit_once(':')?;
    let seconds = seconds.parse::<u64>().ok()?;
    if seconds >= 60 {
        return None;
    }
    let minutes = if let Some((hours, minutes)) = left.split_once(':') {
        let minutes = minutes.parse::<u64>().ok()?;
        if minutes >= 60 {
            return None;
        }
        hours
            .parse::<u64>()
            .ok()?
            .checked_mul(60)?
            .checked_add(minutes)?
    } else {
        left.parse::<u64>().ok()?
    };
    minutes.checked_mul(60)?.checked_add(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_a_small_square_cover_from_the_catalog() {
        let row = json!({"thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[
            {"width": 60, "height": 60, "url": "https://lh3.googleusercontent.com/small"},
            {"width": 120, "height": 120, "url": "https://lh3.googleusercontent.com/album"},
            {"width": 144, "height": 90, "url": "https://i.ytimg.com/wide"},
            {"width": 544, "height": 544, "url": "https://lh3.googleusercontent.com/large"}
        ]}}}});
        assert_eq!(cover_url(&row, "abc123456-_"), "https://lh3.googleusercontent.com/album");
    }

    #[test]
    fn falls_back_to_the_track_thumbnail_for_untrusted_artwork() {
        for url in [
            "http://i.ytimg.com/album",
            "https://notytimg.com/album",
            "https://example.org@lh3.googleusercontent.com/album",
            "https://lh3.googleusercontent.com.example.org/album",
        ] {
            let row = json!({"thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":url}]}}}});
            assert_eq!(cover_url(&row, "abc123456-_"), "https://i.ytimg.com/vi/abc123456-_/mqdefault.jpg");
        }
    }

    #[test]
    fn catalog_skips_non_tracks_invalid_ids_and_duplicates() {
        let item = |id: &str| json!({"musicResponsiveListItemRenderer": {
            "playlistItemData": {"videoId": id},
            "flexColumns": [
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Example"}]}}},
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [
                    {"text": "Song"}, {"text": " • "}, {"text": "Artist A", "navigationEndpoint": {
                        "browseEndpoint": {"browseId": "UCexample"}
                    }}, {"text": "1:03:09"}
                ]}}}
            ]
        }});
        let page = json!({"contents": [
            {"musicResponsiveListItemRenderer": {"flexColumns": []}},
            item("abc123"), item("abc123456?x"), item("abc123456-_"), item("abc123456-_")
        ]});
        let mut tracks = Vec::new();
        collect(&page, &mut tracks);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, "abc123456-_");
        assert_eq!(tracks[0].title, "Example");
        assert_eq!(tracks[0].artist, "Artist A");
        assert_eq!(tracks[0].duration, 3789);
        assert_eq!(tracks[0].cover, "https://i.ytimg.com/vi/abc123456-_/mqdefault.jpg");
    }
}
