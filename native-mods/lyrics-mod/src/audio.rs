//! Resolve a public audio stream on the playback worker. The returned URL is
//! temporary and must never be written to the saved queue or logs.
use serde_json::{Value, json};
use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;

const PLAYER: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";
const CLIENT_VERSION: &str = "20.10.4";
const LIMIT: u64 = 2 * 1024 * 1024;

/// Use the iOS guest request from Overtone. The player handles buffering and
/// byte ranges directly so a track change never downloads the whole song here.
pub(super) fn stream(id: &str) -> Option<String> {
    if id.len() != 11 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
        return None;
    }
    static CLIENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::AgentBuilder::new()
            .redirects(0)
            .timeout_connect(Duration::from_secs(3))
            .timeout(Duration::from_secs(7))
            .build()
    });
    let body = json!({
        "context": { "client": {
            "clientName": "IOS", "clientVersion": CLIENT_VERSION,
            "deviceMake": "Apple", "osName": "iPhone", "hl": "en"
        }},
        "videoId": id
    });
    let response = CLIENT
        .post(PLAYER)
        .set("Content-Type", "application/json")
        .set("X-YouTube-Client-Name", "5")
        .set("X-YouTube-Client-Version", CLIENT_VERSION)
        .send_bytes(&serde_json::to_vec(&body).ok()?)
        .ok()?;
    if response.status() != 200 || response.content_type() != "application/json" {
        return None;
    }
    let mut bytes = Vec::new();
    response.into_reader().take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    let page = serde_json::from_slice(&bytes).ok()?;
    choose(&page, id).map(str::to_owned)
}

fn media_url(url: &str) -> bool {
    if url.len() > 16 * 1024 || !url.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return false;
    }
    let Some((host, path)) = url.strip_prefix("https://").and_then(|s| s.split_once('/')) else {
        return false;
    };
    !path.is_empty()
        && (host == "googlevideo.com" || host.ends_with(".googlevideo.com"))
        && host.split('.').all(|label| {
            !label.is_empty() && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn choose<'a>(page: &'a Value, id: &str) -> Option<&'a str> {
    if page.pointer("/playabilityStatus/status")?.as_str()? != "OK"
        || page.pointer("/videoDetails/videoId")?.as_str()? != id
    {
        return None;
    }
    let streams = page.get("streamingData")?;
    ["adaptiveFormats", "formats"]
        .into_iter()
        .filter_map(|key| streams.get(key)?.as_array())
        .flatten()
        .filter_map(|format| {
            let mime = format.get("mimeType")?.as_str()?;
            let url = format.get("url")?.as_str()?;
            if mime.split(';').next()?.trim() != "audio/mp4"
                || !mime.contains("mp4a.40.")
                || !media_url(url)
            {
                return None;
            }
            // Prefer standard AAC-LC at ~128 kb/s, then the nearest AAC variant.
            let standard = format.get("itag").and_then(Value::as_u64) == Some(140);
            let bitrate = format.get("bitrate").and_then(Value::as_u64).unwrap_or(0);
            Some(((!standard, bitrate.abs_diff(128_000)), url))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, url)| url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_direct_aac_for_the_requested_playable_song() {
        let id = "abc123456-_";
        let mp4 = "audio/mp4; codecs=\"mp4a.40.2\"";
        let url = "https://rr1.example.googlevideo.com/videoplayback?a=b&c=d";
        let mut page = json!({
            "playabilityStatus": {"status":"OK"}, "videoDetails": {"videoId": id},
            "streamingData": {"adaptiveFormats": [
                {"mimeType": mp4, "itag": 141, "url":"https://rr1.googlevideo.com/large"},
                {"mimeType": mp4, "itag": 140, "url":url},
                {"mimeType": mp4, "itag": 140},
                {"mimeType":"video/mp4; codecs=\"mp4a.40.2\"", "itag":140, "url":url},
                {"mimeType":"audio/webm", "itag":140, "url":url}
            ]}
        });
        assert_eq!(choose(&page, id), Some(url));
        assert_eq!(choose(&page, "abc12345678"), None);
        page["playabilityStatus"]["status"] = json!("LOGIN_REQUIRED");
        assert_eq!(choose(&page, id), None);
        page["playabilityStatus"]["status"] = json!("OK");
        page["streamingData"]["adaptiveFormats"].as_array_mut().unwrap().drain(..2);
        assert_eq!(choose(&page, id), None);
    }

    #[test]
    fn only_accepts_direct_https_media_hosts() {
        for url in [
            "http://rr1.googlevideo.com/a", "https://googlevideo.com.example.org/a",
            "https://example.org@rr1.googlevideo.com/a", "https://example.org\\.googlevideo.com/a",
            "https://rr1.googlevideo.com/\n", "https://rr1.googlevideo.com/",
        ] {
            assert!(!media_url(url), "{url}");
        }
    }
}
