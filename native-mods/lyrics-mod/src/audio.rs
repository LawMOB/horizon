//! Resolve and check a public audio stream on the playback worker. The returned
//! URL is temporary and must never be written to the saved queue or logs.
use serde_json::{Value, json};
use std::io::Read;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

const PLAYER: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";
pub(super) const USER_AGENT: &str =
    "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)";
const LIMIT: u64 = 2 * 1024 * 1024;
const PROBE_BYTES: u64 = 1024;

struct Profile {
    name: &'static str,
    version: &'static str,
    client_id: &'static str,
    user_agent: &'static str,
}

// Both guest profiles are inherited from Overtone's public-stream provider.
// Keep this list short: a failed song must not occupy a worker indefinitely.
const PROFILES: &[Profile] = &[
    Profile { name: "IOS", version: "20.10.4", client_id: "5", user_agent: USER_AGENT },
    Profile {
        name: "ANDROID_VR", version: "1.60.19", client_id: "28",
        user_agent: "com.google.android.apps.youtube.vr.oculus/1.60.19 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip",
    },
];

/// Check a small byte range before returning a signed URL. An OK player response
/// alone does not establish that its media URL is usable (it can still be 403).
/// Playback, buffering and further ranges remain WebKit's responsibility.
pub(super) fn stream(id: &str) -> Option<String> {
    if id.len() != 11 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
        return None;
    }
    static CLIENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::AgentBuilder::new()
            .redirects(0)
            .timeout_connect(Duration::from_secs(3))
            .build()
    });
    let deadline = Instant::now() + Duration::from_secs(14);
    for profile in PROFILES {
        let Some(page) = player(&CLIENT, id, profile, deadline) else { continue };
        for url in candidates(&page, id) {
            if playable(&CLIENT, url, deadline) { return Some(url.to_owned()); }
        }
    }
    None
}

fn remaining(deadline: Instant, cap: Duration) -> Option<Duration> {
    let left = deadline.checked_duration_since(Instant::now())?;
    (!left.is_zero()).then_some(left.min(cap))
}

fn player(client: &ureq::Agent, id: &str, profile: &Profile, deadline: Instant) -> Option<Value> {
    let mut context = json!({
        "clientName": profile.name, "clientVersion": profile.version,
        "hl": "en", "gl": "US"
    });
    if profile.name == "IOS" {
        context["deviceMake"] = json!("Apple");
        context["deviceModel"] = json!("iPhone16,2");
        context["osName"] = json!("iPhone");
        context["osVersion"] = json!("18.3.2");
    } else {
        context["deviceMake"] = json!("Oculus");
        context["deviceModel"] = json!("Quest 3");
        context["osName"] = json!("Android");
        context["osVersion"] = json!("12");
        context["androidSdkVersion"] = json!(32);
    }
    let body = json!({
        "context": {"client": context}, "videoId": id,
        "contentCheckOk": true, "racyCheckOk": true
    });
    let response = client
        .post(PLAYER)
        .timeout(remaining(deadline, Duration::from_secs(5))?)
        .set("Content-Type", "application/json")
        .set("User-Agent", profile.user_agent)
        .set("X-YouTube-Client-Name", profile.client_id)
        .set("X-YouTube-Client-Version", profile.version)
        .send_bytes(&serde_json::to_vec(&body).ok()?)
        .ok()?;
    if response.status() != 200 || response.content_type() != "application/json" {
        return None;
    }
    let mut bytes = Vec::new();
    response.into_reader().take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT { return None; }
    serde_json::from_slice(&bytes).ok()
}

fn playable(client: &ureq::Agent, url: &str, deadline: Instant) -> bool {
    let Some(timeout) = remaining(deadline, Duration::from_secs(2)) else { return false };
    let Ok(response) = client
        .get(url)
        .timeout(timeout)
        // This is also the WKWebView user agent: validate the actual consumer.
        .set("User-Agent", USER_AGENT)
        .set("Range", "bytes=0-1023")
        .set("Accept-Encoding", "identity")
        .call()
    else { return false };
    if !matches!(response.status(), 200 | 206)
        || response.content_type() != "audio/mp4"
        || (response.status() == 206
            && !response.header("Content-Range").is_some_and(|s| s.starts_with("bytes 0-")))
    {
        return false;
    }
    // A server ignoring Range can reply 200. Only consume this prefix anyway.
    let mut bytes = Vec::with_capacity(PROBE_BYTES as usize);
    response.into_reader().take(PROBE_BYTES).read_to_end(&mut bytes).is_ok()
        && bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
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

fn candidates<'a>(page: &'a Value, id: &str) -> Vec<&'a str> {
    if page.pointer("/playabilityStatus/status").and_then(Value::as_str) != Some("OK")
        || page.pointer("/videoDetails/videoId").and_then(Value::as_str) != Some(id)
    {
        return Vec::new();
    }
    let mut formats: Vec<_> = ["adaptiveFormats", "formats"]
        .into_iter()
        .filter_map(|key| page.get("streamingData")?.get(key)?.as_array())
        .flatten()
        .filter_map(|format| {
            let itag = format.get("itag")?.as_u64()?;
            let mut mime = format.get("mimeType")?.as_str()?.split(';');
            let kind = mime.next()?.trim();
            let codec = mime.find_map(|s| s.trim().strip_prefix("codecs="))?.trim_matches('"');
            let url = format.get("url")?.as_str()?;
            if kind != "audio/mp4"
                || !matches!((itag, codec), (140, "mp4a.40.2") | (139, "mp4a.40.5"))
                || format.get("drmFamilies").is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
                || format.get("drmTrackType").is_some()
                || !media_url(url)
            {
                return None;
            }
            Some((itag != 140, url))
        })
        .collect();
    // A lower bitrate HE-AAC source is preferable to an unavailable AAC-LC URL.
    formats.sort_by_key(|(rank, _)| *rank);
    let mut urls = Vec::new();
    for (_, url) in formats {
        if !urls.contains(&url) { urls.push(url); }
        if urls.len() == 2 { break; }
    }
    urls
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_clear_supported_aac_candidates_for_the_requested_song() {
        let id = "abc123456-_";
        let low = "https://rr1.googlevideo.com/videoplayback?itag=139";
        let standard = "https://rr1.googlevideo.com/videoplayback?itag=140";
        let mut page = json!({
            "playabilityStatus": {"status":"OK"}, "videoDetails": {"videoId": id},
            "streamingData": {"adaptiveFormats": [
                {"mimeType":"audio/mp4; codecs=\"mp4a.40.5\"", "itag":139, "url":low},
                {"mimeType":"audio/mp4; codecs=\"mp4a.40.2\"", "itag":140, "url":standard},
                {"mimeType":"audio/mp4; codecs=\"mp4a.40.2\"", "itag":140, "signatureCipher":"s=encrypted"},
                {"mimeType":"video/mp4; codecs=\"mp4a.40.2\"", "itag":140, "url":standard},
                {"mimeType":"audio/webm", "itag":140, "url":standard},
                {"mimeType":"audio/mp4; codecs=\"mp4a.40.2\"", "itag":140, "url":"https://rr1.googlevideo.com/drm", "drmFamilies":["FAIRPLAY"]},
                {"mimeType":"audio/mp4; codecs=\"mp4a.40.99\"", "itag":140, "url":"https://rr1.googlevideo.com/unsupported"}
            ], "formats": [
                {"mimeType":"audio/mp4; codecs=\"mp4a.40.2\"", "itag":140, "url":standard}
            ]}
        });
        assert_eq!(candidates(&page, id), vec![standard, low]);
        assert!(candidates(&page, "abc12345678").is_empty());
        page["playabilityStatus"]["status"] = json!("LOGIN_REQUIRED");
        assert!(candidates(&page, id).is_empty());
        page["playabilityStatus"]["status"] = json!("OK");
        page["streamingData"]["adaptiveFormats"].as_array_mut().unwrap().drain(..2);
        page["streamingData"]["formats"] = json!([]);
        assert!(candidates(&page, id).is_empty());
    }

    #[test]
    fn rejects_spoofed_or_non_https_media_hosts() {
        for url in [
            "http://rr1.googlevideo.com/a", "https://googlevideo.com.example.org/a",
            "https://example.org@rr1.googlevideo.com/a", "https://example.org\\.googlevideo.com/a",
            "https://rr1.googlevideo.com/\n", "https://rr1.googlevideo.com/",
        ] {
            assert!(!media_url(url), "{url}");
        }
    }
}
