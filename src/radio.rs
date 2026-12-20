// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use flate2::read::DeflateDecoder;
use rodio::Source;
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::sync::OnceLock;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{
    Decoder as SymphDecoder, DecoderOptions, CODEC_TYPE_AAC, CODEC_TYPE_FLAC, CODEC_TYPE_MP1,
    CODEC_TYPE_MP2, CODEC_TYPE_MP3, CODEC_TYPE_NULL, CODEC_TYPE_VORBIS,
};
use symphonia::core::errors::Error as SymphError;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::{MediaSourceStream, ReadOnlySource};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const RECOMMENDED_REPO_URL: &str = "https://github.com/deroverda/recommended-radio-streams";
pub const RECOMMENDED_RAW_BASE: &str =
    "https://raw.githubusercontent.com/deroverda/recommended-radio-streams/main/playlists/";

const EMBEDDED_DIRECTORY_M3U_DEFLATE: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/recommended-radio-streams.m3u.deflate"));

const USER_AGENT: &str = concat!("NanoAmp/", env!("CARGO_PKG_VERSION"), " (Winamp-compatible)");

const GENRE_PLAYLIST_FILES: &[(&str, &str)] = &[
    ("ambient-lo-fi-chill.m3u", "Ambient, Lo-Fi & Chill"),
    ("campus-public-radio.m3u", "Campus & Public Radio"),
    ("christmas-holiday.m3u", "Christmas & Holiday"),
    ("classical-opera.m3u", "Classical & Opera"),
    ("decades-oldies-nostalgia.m3u", "Decades, Oldies & Nostalgia"),
    ("electronic.m3u", "Electronic"),
    ("experimental-nerdy-scanners.m3u", "Experimental, Nerdy & Scanners"),
    ("funk-soul-hip-hop-disco.m3u", "Funk, Soul, Hip-Hop & Disco"),
    (
        "global-independent-online-communities.m3u",
        "Global Independent & Online Communities",
    ),
    ("jazz-blues.m3u", "Jazz & Blues"),
    ("metal-heavy.m3u", "Metal & Heavy"),
    ("news-spoken-word.m3u", "News & Spoken Word"),
    ("reggae-dub.m3u", "Reggae & Dub"),
    (
        "rock-indie-alternative-country-folk.m3u",
        "Rock, Indie, Alternative, Country & Folk",
    ),
    (
        "video-game-chiptune-soundtracks.m3u",
        "Video Game, Chiptune & Soundtracks",
    ),
    ("world-regional.m3u", "World & Regional"),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RadioStation {
    pub name: String,
    pub url: String,
    pub genre: String,
    pub homepage: Option<String>,
    #[serde(default)]
    pub custom: bool,
}

impl RadioStation {
    pub fn matches_query(&self, terms: &[&str]) -> bool {
        if terms.is_empty() {
            return true;
        }
        let hay = format!(
            "{} {} {}",
            self.name.to_lowercase(),
            self.genre.to_lowercase(),
            self.url.to_lowercase()
        );
        terms.iter().all(|t| hay.contains(t))
    }
}

#[derive(Debug, Clone, Default)]
pub struct LiveStreamInfo {
    pub station_name: String,
    pub now_playing: Option<String>,
    pub genre: Option<String>,
    pub bitrate_kbps: u32,
    pub sample_rate_hz: u32,
    pub channels: u8,
    pub codec_badge: String,
    pub homepage: Option<String>,
    pub buffering: bool,
}

fn http_agent() -> ureq::Agent {
    let builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(15))
        .user_agent(USER_AGENT)
        .redirects(6);
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let builder = {
        static NATIVE_TLS: OnceLock<Option<Arc<ureq::native_tls::TlsConnector>>> = OnceLock::new();
        let tls = NATIVE_TLS
            .get_or_init(|| ureq::native_tls::TlsConnector::new().ok().map(Arc::new));
        if let Some(connector) = tls {
            builder.tls_connector(connector.clone())
        } else {
            builder
        }
    };
    builder.build()
}

// ============================================================================
// Directory Loading, Caching & Live GitHub Sync
// ============================================================================

fn radio_cache_path() -> Option<PathBuf> {
    crate::config::AppConfig::storage_dir().map(|d| d.join("radio_directory.json"))
}

pub fn load_embedded_directory() -> Vec<RadioStation> {
    let mut decoder = DeflateDecoder::new(EMBEDDED_DIRECTORY_M3U_DEFLATE);
    let mut m3u = String::new();
    let _ = decoder.read_to_string(&mut m3u);
    parse_radio_m3u(&m3u, "Radio", false)
}

pub fn load_cached_directory() -> Vec<RadioStation> {
    if let Some(path) = radio_cache_path() {
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Ok(list) =
                serde_json::from_str::<Vec<RadioStation>>(content.trim_start_matches('\u{feff}'))
            {
                if !list.is_empty() {
                    return list;
                }
            }
        }
    }
    load_embedded_directory()
}

pub fn save_cached_directory(stations: &[RadioStation]) {
    let Some(path) = radio_cache_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(stations) {
        let _ = std::fs::write(path, json);
    }
}

/// Downloads the latest curated station playlists from
/// `https://github.com/deroverda/recommended-radio-streams` across all genres.
pub fn fetch_recommended_directory() -> Result<Vec<RadioStation>, String> {
    let agent = http_agent();
    let mut handles = Vec::with_capacity(GENRE_PLAYLIST_FILES.len());

    // Fetch per-genre playlists in small parallel batches for snappy updates
    for &(file_name, fallback_genre) in GENRE_PLAYLIST_FILES {
        let agent = agent.clone();
        let url = format!("{RECOMMENDED_RAW_BASE}{file_name}");
        handles.push(std::thread::spawn(move || {
            let resp = agent.get(&url).call().ok()?;
            let body = resp.into_string().ok()?;
            Some(parse_radio_m3u(&body, fallback_genre, false))
        }));
    }

    let mut combined = Vec::new();
    let mut seen_urls: HashSet<String> = HashSet::new();
    for handle in handles {
        if let Ok(Some(list)) = handle.join() {
            for st in list {
                if seen_urls.insert(st.url.clone()) {
                    combined.push(st);
                }
            }
        }
    }

    // Fallback to all-stations.m3u if per-genre files ever get renamed upstream
    if combined.is_empty() {
        let url = format!("{RECOMMENDED_RAW_BASE}all-stations.m3u");
        let resp = agent
            .get(&url)
            .call()
            .map_err(|e| format!("Failed to update radio list: {e}"))?;
        let body = resp
            .into_string()
            .map_err(|e| format!("Failed to read radio list: {e}"))?;
        combined = parse_radio_m3u(&body, "Radio", false);
    }

    if combined.is_empty() {
        return Err("No stations found in remote directory".to_string());
    }

    save_cached_directory(&combined);
    Ok(combined)
}

/// Imports either a remote `.m3u`/`.pls`/text list URL or creates a single station entry.
pub fn import_stations_from_url(raw_url: &str, custom_name: Option<&str>) -> Result<Vec<RadioStation>, String> {
    let url = raw_url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("URL must start with http:// or https://".to_string());
    }

    let lower = url.to_ascii_lowercase();
    let looks_like_list = lower.ends_with(".m3u")
        || lower.ends_with(".pls")
        || lower.ends_with(".txt")
        || lower.contains("gist.githubusercontent.com")
        || lower.contains("raw.githubusercontent.com");

    if looks_like_list {
        let agent = http_agent();
        let resp = agent
            .get(url)
            .call()
            .map_err(|e| format!("Cannot fetch URL: {e}"))?;
        let ct = resp.content_type().to_ascii_lowercase();
        if ct.starts_with("text/") || ct.contains("mpegurl") || ct.contains("scpls") || looks_like_list {
            let mut body = String::new();
            let _ = resp.into_reader().take(512 * 1024).read_to_string(&mut body);
            if !is_hls_playlist(&body) {
                let parsed = parse_any_playlist_text(&body, "Custom", true);
                if !parsed.is_empty() {
                    return Ok(parsed);
                }
            }
        }
    }

    let name = custom_name
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| derive_name_from_url(url));

    Ok(vec![RadioStation {
        name,
        url: url.to_string(),
        genre: "Custom".to_string(),
        homepage: None,
        custom: true,
    }])
}

// ============================================================================
// Playlist Parsers (M3U / PLS / Plain Text)
// ============================================================================

pub fn parse_radio_m3u(content: &str, default_genre: &str, custom: bool) -> Vec<RadioStation> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut current_group = default_genre.to_string();
    let mut pending_name: Option<String> = None;
    let mut pending_homepage: Option<String> = None;
    let mut pending_group: Option<String> = None;

    for raw in content.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("# Group:") {
            let g = rest.trim();
            if !g.is_empty() && !g.eq_ignore_ascii_case("All stations") {
                current_group = g.to_string();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTGRP:") {
            let g = rest.trim();
            if !g.is_empty() {
                pending_group = Some(g.to_string());
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("# Homepage:") {
            let hp = rest.trim();
            if !hp.is_empty() {
                pending_homepage = Some(hp.to_string());
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            if let Some(g) = extract_quoted_attr(rest, "group-title=") {
                pending_group = Some(g);
            }
            if let Some((_, title)) = rest.split_once(',') {
                let t = title.trim();
                if !t.is_empty() {
                    pending_name = Some(t.to_string());
                }
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with("http://") || line.starts_with("https://") {
            let url = line.to_string();
            if seen.insert(url.clone()) {
                let name = pending_name
                    .take()
                    .unwrap_or_else(|| derive_name_from_url(&url));
                let genre = pending_group
                    .take()
                    .unwrap_or_else(|| current_group.clone());
                let homepage = pending_homepage.take();
                out.push(RadioStation {
                    name,
                    url,
                    genre,
                    homepage,
                    custom,
                });
            } else {
                pending_name = None;
                pending_homepage = None;
                pending_group = None;
            }
        }
    }

    out
}

pub fn parse_pls_entries(content: &str) -> Vec<(Option<String>, String)> {
    let mut files: Vec<(u32, String)> = Vec::new();
    let mut titles: Vec<(u32, String)> = Vec::new();

    for raw in content.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if let Some((k, v)) = line.split_once('=') {
            let key_lower = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if let Some(num_str) = key_lower.strip_prefix("file") {
                if let Ok(n) = num_str.parse::<u32>() {
                    if val.starts_with("http://") || val.starts_with("https://") {
                        files.push((n, val.to_string()));
                    }
                }
            } else if let Some(num_str) = key_lower.strip_prefix("title") {
                if let Ok(n) = num_str.parse::<u32>() {
                    if !val.is_empty() {
                        titles.push((n, val.to_string()));
                    }
                }
            }
        }
    }

    files.sort_by_key(|(n, _)| *n);
    files
        .into_iter()
        .map(|(n, url)| {
            let title = titles.iter().find(|(tn, _)| *tn == n).map(|(_, t)| t.clone());
            (title, url)
        })
        .collect()
}

pub fn parse_any_playlist_text(content: &str, default_genre: &str, custom: bool) -> Vec<RadioStation> {
    let lower = content.to_ascii_lowercase();
    if lower.contains("[playlist]") && lower.contains("file1=") {
        return parse_pls_entries(content)
            .into_iter()
            .map(|(title, url)| RadioStation {
                name: title.unwrap_or_else(|| derive_name_from_url(&url)),
                url,
                genre: default_genre.to_string(),
                homepage: None,
                custom,
            })
            .collect();
    }
    if lower.contains("#extm3u") || lower.contains("#extinf") {
        return parse_radio_m3u(content, default_genre, custom);
    }

    // Plain text format: "Station Name:\nhttps://..."
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut pending_label: Option<String> = None;
    for raw in content.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with("http://") || line.starts_with("https://") {
            let url = line.to_string();
            if seen.insert(url.clone()) {
                let name = pending_label
                    .clone()
                    .unwrap_or_else(|| derive_name_from_url(&url));
                out.push(RadioStation {
                    name,
                    url,
                    genre: default_genre.to_string(),
                    homepage: None,
                    custom,
                });
            }
        } else {
            pending_label = Some(line.trim_end_matches(':').trim().to_string());
        }
    }
    out
}

fn extract_quoted_attr(haystack: &str, key: &str) -> Option<String> {
    let idx = haystack.find(key)?;
    let rest = &haystack[idx + key.len()..];
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    let val = rest[..end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

fn derive_name_from_url(url: &str) -> String {
    let stripped = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let host = stripped.split('/').next().unwrap_or(stripped);
    let host = host.split(':').next().unwrap_or(host);
    if host.is_empty() {
        "Web Radio".to_string()
    } else {
        host.to_string()
    }
}

fn is_hls_playlist(body: &str) -> bool {
    body.contains("#EXT-X-TARGETDURATION")
        || body.contains("#EXT-X-STREAM-INF")
        || body.contains("#EXT-X-MEDIA-SEQUENCE")
}

// ============================================================================
// Live Stream Connection, ICY Demuxer, HLS Reader & Symphonia Source
// ============================================================================

struct OpenedStream {
    reader: Box<dyn Read + Send>,
    content_type: String,
    final_url: String,
}

fn open_http_or_icy_stream(
    url: &str,
    info: &Arc<Mutex<LiveStreamInfo>>,
    stop_flag: &Arc<AtomicBool>,
    depth: u8,
) -> Result<OpenedStream, String> {
    if stop_flag.load(Ordering::Acquire) {
        return Err("Cancelled".to_string());
    }
    if depth > 4 {
        return Err("Too many playlist redirects".to_string());
    }

    let agent = http_agent();
    let call_res = agent
        .get(url)
        .set("Icy-MetaData", "1")
        .set("Accept", "*/*")
        .call();

    match call_res {
        Ok(resp) => {
            let final_url = resp.get_url().to_string();
            let ct = resp.content_type().to_ascii_lowercase();
            let icy_name = resp.header("icy-name").map(|s| s.trim().to_string());
            let icy_genre = resp.header("icy-genre").map(|s| s.trim().to_string());
            let icy_br = resp
                .header("icy-br")
                .and_then(|s| s.trim().parse::<u32>().ok())
                .unwrap_or(0);
            let icy_url = resp.header("icy-url").map(|s| s.trim().to_string());
            let metaint = resp
                .header("icy-metaint")
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(0);

            let url_lower = final_url.to_ascii_lowercase();
            let is_pls = url_lower.ends_with(".pls") || ct.contains("scpls");
            let is_m3u = url_lower.ends_with(".m3u")
                || url_lower.ends_with(".m3u8")
                || ct.contains("mpegurl");

            if is_pls {
                let mut body = String::new();
                let _ = resp.into_reader().take(64 * 1024).read_to_string(&mut body);
                if let Some((_, target)) = parse_pls_entries(&body).into_iter().next() {
                    return open_http_or_icy_stream(&target, info, stop_flag, depth + 1);
                }
                return Err("Empty or invalid .pls playlist".to_string());
            }

            if is_m3u {
                let mut body = String::new();
                let _ = resp.into_reader().take(128 * 1024).read_to_string(&mut body);
                if is_hls_playlist(&body) {
                    let hls = HlsStreamReader::new(
                        final_url.clone(),
                        body,
                        Arc::clone(stop_flag),
                        Arc::clone(info),
                    )?;
                    let hls_ct = hls.content_hint.clone();
                    return Ok(OpenedStream {
                        reader: Box::new(hls),
                        content_type: hls_ct,
                        final_url,
                    });
                }
                for raw in body.lines() {
                    let l = raw.trim().trim_start_matches('\u{feff}');
                    if l.starts_with("http://") || l.starts_with("https://") {
                        return open_http_or_icy_stream(l, info, stop_flag, depth + 1);
                    }
                }
                return Err("Empty or invalid .m3u playlist".to_string());
            }

            if let Ok(mut guard) = info.lock() {
                if guard.station_name.is_empty() {
                    if let Some(n) = icy_name {
                        if !n.is_empty() {
                            guard.station_name = n;
                        }
                    }
                }
                if guard.genre.is_none() {
                    guard.genre = icy_genre.filter(|g| !g.is_empty());
                }
                if icy_br > 0 {
                    guard.bitrate_kbps = icy_br;
                }
                if guard.homepage.is_none() {
                    guard.homepage = icy_url.filter(|u| u.starts_with("http"));
                }
            }

            let raw_reader: Box<dyn Read + Send> = Box::new(resp.into_reader());
            let reader: Box<dyn Read + Send> = if metaint > 0 {
                Box::new(IcyStreamReader::new(raw_reader, metaint, Arc::clone(info)))
            } else {
                raw_reader
            };

            Ok(OpenedStream {
                reader,
                content_type: ct,
                final_url,
            })
        }
        Err(ureq_err) => {
            // Vintage SHOUTcast v1 servers respond with `ICY 200 OK`, which strict HTTP/1.1
            // clients reject. Fall back to a lightweight raw TCP/ICY socket for `http://` URLs!
            if url.starts_with("http://") {
                if let Ok(opened) = open_raw_icy_v1(url, info) {
                    return Ok(opened);
                }
            }
            Err(format!("Stream connection failed: {ureq_err}"))
        }
    }
}

/// Lightweight raw HTTP/ICY v1 client for vintage SHOUTcast servers returning `ICY 200 OK`.
fn open_raw_icy_v1(url: &str, info: &Arc<Mutex<LiveStreamInfo>>) -> Result<OpenedStream, String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| "Not plain HTTP".to_string())?;
    let (host_port, path) = match rest.split_once('/') {
        Some((hp, p)) => (hp, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().unwrap_or(80)),
        None => (host_port, 80),
    };

    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("DNS error: {e}"))?
        .next()
        .ok_or_else(|| "Cannot resolve host".to_string())?;
    let mut stream =
        TcpStream::connect_timeout(&addr, Duration::from_secs(7)).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));

    let req = format!(
        "GET {path} HTTP/1.0\r\nHost: {host_port}\r\nUser-Agent: {USER_AGENT}\r\nIcy-MetaData: 1\r\nAccept: */*\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).map_err(|e| e.to_string())?;

    let mut br = BufReader::new(stream);
    let mut status_line = String::new();
    br.read_line(&mut status_line).map_err(|e| e.to_string())?;
    if !status_line.contains("200") {
        return Err(format!("Server returned: {}", status_line.trim()));
    }

    let mut ct = String::from("audio/mpeg");
    let mut metaint = 0usize;
    let mut icy_br = 0u32;
    let mut icy_name = None;
    let mut icy_genre = None;

    loop {
        let mut line = String::new();
        let n = br.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let vt = v.trim();
            match kl.as_str() {
                "content-type" => ct = vt.to_ascii_lowercase(),
                "icy-metaint" => metaint = vt.parse().unwrap_or(0),
                "icy-br" => icy_br = vt.parse().unwrap_or(0),
                "icy-name" if !vt.is_empty() => icy_name = Some(vt.to_string()),
                "icy-genre" if !vt.is_empty() => icy_genre = Some(vt.to_string()),
                _ => {}
            }
        }
    }

    if let Ok(mut guard) = info.lock() {
        if guard.station_name.is_empty() {
            if let Some(n) = icy_name {
                guard.station_name = n;
            }
        }
        if guard.genre.is_none() {
            guard.genre = icy_genre;
        }
        if icy_br > 0 {
            guard.bitrate_kbps = icy_br;
        }
    }

    let raw_reader: Box<dyn Read + Send> = Box::new(br);
    let reader: Box<dyn Read + Send> = if metaint > 0 {
        Box::new(IcyStreamReader::new(raw_reader, metaint, Arc::clone(info)))
    } else {
        raw_reader
    };

    Ok(OpenedStream {
        reader,
        content_type: ct,
        final_url: url.to_string(),
    })
}

/// Strips Icecast/SHOUTcast inline ICY metadata frames every `metaint` audio bytes
/// and updates `LiveStreamInfo.now_playing` whenever `StreamTitle='...';` changes.
struct IcyStreamReader {
    inner: Box<dyn Read + Send>,
    metaint: usize,
    bytes_until_meta: usize,
    info: Arc<Mutex<LiveStreamInfo>>,
}

impl IcyStreamReader {
    fn new(inner: Box<dyn Read + Send>, metaint: usize, info: Arc<Mutex<LiveStreamInfo>>) -> Self {
        Self {
            inner,
            metaint,
            bytes_until_meta: metaint,
            info,
        }
    }

    fn read_metadata_block(&mut self) -> io::Result<()> {
        let mut len_buf = [0u8; 1];
        self.inner.read_exact(&mut len_buf)?;
        let meta_len = (len_buf[0] as usize) * 16;
        if meta_len > 0 {
            let mut meta_buf = vec![0u8; meta_len];
            self.inner.read_exact(&mut meta_buf)?;
            let meta_str = String::from_utf8_lossy(&meta_buf);
            if let Some(title) = parse_icy_stream_title(&meta_str) {
                if let Ok(mut guard) = self.info.lock() {
                    guard.now_playing = if title.is_empty() { None } else { Some(title) };
                }
            }
        }
        Ok(())
    }
}

impl Read for IcyStreamReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.bytes_until_meta == 0 {
            self.read_metadata_block()?;
            self.bytes_until_meta = self.metaint;
        }
        let max_read = buf.len().min(self.bytes_until_meta);
        let n = self.inner.read(&mut buf[..max_read])?;
        self.bytes_until_meta -= n;
        Ok(n)
    }
}

pub fn parse_icy_stream_title(meta: &str) -> Option<String> {
    let idx = meta.find("StreamTitle='")?;
    let rest = &meta[idx + "StreamTitle='".len()..];
    // Handle titles containing apostrophes like `Don't Stop Me Now` by matching `';` first
    let end = rest.find("';").or_else(|| rest.find('\''))?;
    let title = rest[..end].trim().trim_matches('\0').trim();
    Some(title.to_string())
}

// ============================================================================
// Pure-Rust HLS (.m3u8) Audio Segment Streamer (AAC / MP3 / MPEG-TS)
// ============================================================================

struct HlsStreamReader {
    agent: ureq::Agent,
    media_playlist_url: String,
    target_duration_secs: f32,
    pending_urls: VecDeque<String>,
    seen_segments: VecDeque<String>,
    current_buf: Vec<u8>,
    current_pos: usize,
    stop_flag: Arc<AtomicBool>,
    content_hint: String,
    first_segment: bool,
}

impl HlsStreamReader {
    fn new(
        playlist_url: String,
        initial_body: String,
        stop_flag: Arc<AtomicBool>,
        info: Arc<Mutex<LiveStreamInfo>>,
    ) -> Result<Self, String> {
        let agent = http_agent();
        let (media_url, media_body) = if initial_body.contains("#EXT-X-STREAM-INF") {
            let variant_rel = pick_hls_variant(&initial_body)
                .ok_or_else(|| "No audio variant found in HLS master playlist".to_string())?;
            let variant_url = resolve_relative_url(&playlist_url, &variant_rel);
            let resp = agent
                .get(&variant_url)
                .call()
                .map_err(|e| format!("HLS variant fetch failed: {e}"))?;
            let body = resp
                .into_string()
                .map_err(|e| format!("HLS variant read failed: {e}"))?;
            (variant_url, body)
        } else {
            (playlist_url, initial_body)
        };

        let mut reader = Self {
            agent,
            media_playlist_url: media_url,
            target_duration_secs: 4.0,
            pending_urls: VecDeque::new(),
            seen_segments: VecDeque::new(),
            current_buf: Vec::new(),
            current_pos: 0,
            stop_flag,
            content_hint: "audio/aac".to_string(),
            first_segment: true,
        };
        reader.ingest_media_playlist(&media_body);
        if reader.pending_urls.is_empty() {
            return Err("No playable segments in HLS playlist".to_string());
        }
        // Keep only the last 2 segments on initial tune-in so playback is near-live
        while reader.pending_urls.len() > 2 {
            reader.pending_urls.pop_front();
        }
        if let Some(first_u) = reader.pending_urls.front() {
            let fl = first_u.to_ascii_lowercase();
            if fl.contains(".mp3") {
                reader.content_hint = "audio/mpeg".to_string();
            } else {
                reader.content_hint = "audio/aac".to_string();
            }
        }
        if let Ok(mut guard) = info.lock() {
            guard.codec_badge = "HLS".to_string();
        }
        Ok(reader)
    }

    fn ingest_media_playlist(&mut self, body: &str) {
        for raw in body.lines() {
            let line = raw.trim().trim_start_matches('\u{feff}');
            if let Some(td) = line.strip_prefix("#EXT-X-TARGETDURATION:") {
                if let Ok(secs) = td.trim().parse::<f32>() {
                    self.target_duration_secs = secs.clamp(1.0, 15.0);
                }
            } else if !line.is_empty() && !line.starts_with('#') {
                let seg_url = resolve_relative_url(&self.media_playlist_url, line);
                if !self.seen_segments.iter().any(|s| s == &seg_url) {
                    self.seen_segments.push_back(seg_url.clone());
                    if self.seen_segments.len() > 48 {
                        self.seen_segments.pop_front();
                    }
                    self.pending_urls.push_back(seg_url);
                }
            }
        }
    }

    fn fetch_next_segment(&mut self) -> io::Result<bool> {
        let mut retries = 0u32;
        while self.pending_urls.is_empty() {
            if self.stop_flag.load(Ordering::Acquire) || retries > 10 {
                return Ok(false);
            }
            retries += 1;
            let wait_ms = ((self.target_duration_secs * 500.0) as u64).clamp(600, 3000);
            for _ in 0..(wait_ms / 50) {
                if self.stop_flag.load(Ordering::Acquire) {
                    return Ok(false);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if let Ok(resp) = self.agent.get(&self.media_playlist_url).call() {
                if let Ok(body) = resp.into_string() {
                    self.ingest_media_playlist(&body);
                }
            }
        }

        let Some(seg_url) = self.pending_urls.pop_front() else {
            return Ok(false);
        };
        let resp = self
            .agent
            .get(&seg_url)
            .call()
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;
        let mut raw = Vec::new();
        resp.into_reader()
            .take(8 * 1024 * 1024)
            .read_to_end(&mut raw)?;

        // Demux MPEG-TS segments (.ts) into elementary audio bytes; otherwise strip HLS ID3 headers
        let payload = if raw.len() >= 188 && raw[0] == 0x47 && (raw.len() < 376 || raw[188] == 0x47)
        {
            extract_audio_from_mpeg_ts(&raw)
        } else if !self.first_segment {
            strip_leading_id3v2(&raw).to_vec()
        } else {
            strip_leading_id3v2(&raw).to_vec()
        };
        self.first_segment = false;

        self.current_buf = payload;
        self.current_pos = 0;
        Ok(true)
    }
}

impl Read for HlsStreamReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.stop_flag.load(Ordering::Acquire) {
                return Ok(0);
            }
            if self.current_pos < self.current_buf.len() {
                let avail = self.current_buf.len() - self.current_pos;
                let n = avail.min(buf.len());
                buf[..n].copy_from_slice(&self.current_buf[self.current_pos..self.current_pos + n]);
                self.current_pos += n;
                return Ok(n);
            }
            if !self.fetch_next_segment()? {
                return Ok(0);
            }
        }
    }
}

fn pick_hls_variant(master: &str) -> Option<String> {
    let mut best: Option<(u64, String)> = None;
    let mut next_bw: Option<u64> = None;
    for raw in master.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let bw = rest
                .split(',')
                .find_map(|kv| kv.trim().strip_prefix("BANDWIDTH="))
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            next_bw = Some(bw);
        } else if !line.is_empty() && !line.starts_with('#') {
            if let Some(bw) = next_bw.take() {
                if best.as_ref().map(|(b, _)| bw > *b).unwrap_or(true) {
                    best = Some((bw, line.to_string()));
                }
            }
        }
    }
    best.map(|(_, u)| u)
}

fn resolve_relative_url(base: &str, rel: &str) -> String {
    if rel.starts_with("http://") || rel.starts_with("https://") {
        return rel.to_string();
    }
    if rel.starts_with('/') {
        if let Some(scheme_end) = base.find("://") {
            let after_scheme = &base[scheme_end + 3..];
            if let Some(slash) = after_scheme.find('/') {
                return format!("{}{}", &base[..scheme_end + 3 + slash], rel);
            }
            return format!("{base}{rel}");
        }
    }
    let base_no_q = base.split('?').next().unwrap_or(base);
    match base_no_q.rfind('/') {
        Some(idx) => format!("{}{}", &base_no_q[..=idx], rel),
        None => rel.to_string(),
    }
}

fn strip_leading_id3v2(data: &[u8]) -> &[u8] {
    let mut slice = data;
    while slice.len() >= 10 && &slice[0..3] == b"ID3" {
        let size = ((slice[6] as usize & 0x7F) << 21)
            | ((slice[7] as usize & 0x7F) << 14)
            | ((slice[8] as usize & 0x7F) << 7)
            | (slice[9] as usize & 0x7F);
        let total = 10 + size;
        if total <= slice.len() {
            slice = &slice[total..];
        } else {
            break;
        }
    }
    slice
}

/// Minimal pure-Rust MPEG-TS audio elementary-stream extractor (188-byte TS packets -> PES payload).
pub fn extract_audio_from_mpeg_ts(ts: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ts.len() / 2);
    let mut audio_pid: Option<u16> = None;

    for pkt in ts.chunks_exact(188) {
        if pkt[0] != 0x47 {
            continue;
        }
        let pusi = (pkt[1] & 0x40) != 0;
        let pid = (((pkt[1] & 0x1F) as u16) << 8) | (pkt[2] as u16);
        if pid == 0 || pid == 0x1FFF {
            continue;
        }
        let afc = (pkt[3] >> 4) & 0x03;
        if afc == 0 || afc == 2 {
            continue;
        }
        let mut off = 4usize;
        if afc == 3 {
            let af_len = pkt[4] as usize;
            off = 5 + af_len;
            if off >= 188 {
                continue;
            }
        }
        let payload = &pkt[off..];
        if pusi && payload.len() >= 9 && payload[0] == 0x00 && payload[1] == 0x00 && payload[2] == 0x01
        {
            let stream_id = payload[3];
            // MPEG/AAC audio PES stream IDs are 0xC0..=0xDF
            if (0xC0..=0xDF).contains(&stream_id) {
                audio_pid = Some(pid);
                let pes_hdr_len = payload[8] as usize;
                let data_start = 9 + pes_hdr_len;
                if data_start < payload.len() {
                    out.extend_from_slice(&payload[data_start..]);
                }
            }
        } else if Some(pid) == audio_pid {
            out.extend_from_slice(payload);
        }
    }
    out
}

// ============================================================================
// Bounded Background Prefetch Buffer + Symphonia Streaming Audio Source
// ============================================================================

struct BufferState {
    queue: VecDeque<u8>,
    eof: bool,
    error: Option<String>,
}

struct BufferedStreamReader {
    state: Arc<(Mutex<BufferState>, Condvar)>,
    stop_flag: Arc<AtomicBool>,
}

impl BufferedStreamReader {
    fn spawn(mut reader: Box<dyn Read + Send>, stop_flag: Arc<AtomicBool>) -> Self {
        let state = Arc::new((
            Mutex::new(BufferState {
                queue: VecDeque::with_capacity(64 * 1024),
                eof: false,
                error: None,
            }),
            Condvar::new(),
        ));
        let state_bg = Arc::clone(&state);
        let stop_bg = Arc::clone(&stop_flag);

        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            const MAX_BUF: usize = 256 * 1024;
            loop {
                if stop_bg.load(Ordering::Acquire) {
                    break;
                }
                // Wait if buffer is full
                {
                    let (lock, cvar) = &*state_bg;
                    let mut guard = lock.lock().unwrap();
                    while guard.queue.len() >= MAX_BUF && !stop_bg.load(Ordering::Acquire) {
                        let (g, _) = cvar
                            .wait_timeout(guard, Duration::from_millis(50))
                            .unwrap();
                        guard = g;
                    }
                    if stop_bg.load(Ordering::Acquire) {
                        break;
                    }
                }

                match reader.read(&mut chunk) {
                    Ok(0) => {
                        let (lock, cvar) = &*state_bg;
                        let mut guard = lock.lock().unwrap();
                        guard.eof = true;
                        cvar.notify_all();
                        break;
                    }
                    Ok(n) => {
                        let (lock, cvar) = &*state_bg;
                        let mut guard = lock.lock().unwrap();
                        guard.queue.extend(&chunk[..n]);
                        cvar.notify_all();
                    }
                    Err(e) => {
                        let (lock, cvar) = &*state_bg;
                        let mut guard = lock.lock().unwrap();
                        guard.error = Some(e.to_string());
                        guard.eof = true;
                        cvar.notify_all();
                        break;
                    }
                }
            }
            let (lock, cvar) = &*state_bg;
            if let Ok(mut guard) = lock.lock() {
                guard.eof = true;
                cvar.notify_all();
            }
        });

        // Wait briefly for initial prefetch so format probing has clean header bytes
        let (lock, cvar) = &*state;
        let deadline = std::time::Instant::now() + Duration::from_secs(6);
        let mut guard = lock.lock().unwrap();
        while guard.queue.len() < 12 * 1024
            && !guard.eof
            && !stop_flag.load(Ordering::Acquire)
            && std::time::Instant::now() < deadline
        {
            let (g, _) = cvar
                .wait_timeout(guard, Duration::from_millis(50))
                .unwrap();
            guard = g;
        }
        drop(guard);

        Self { state, stop_flag }
    }
}

impl Read for BufferedStreamReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let (lock, cvar) = &*self.state;
        let mut guard = lock.lock().unwrap();
        while guard.queue.is_empty() && !guard.eof && !self.stop_flag.load(Ordering::Acquire) {
            let (g, _) = cvar
                .wait_timeout(guard, Duration::from_millis(100))
                .unwrap();
            guard = g;
        }
        if self.stop_flag.load(Ordering::Acquire) {
            return Ok(0);
        }
        if guard.queue.is_empty() {
            return Ok(0);
        }
        let n = buf.len().min(guard.queue.len());
        for slot in &mut buf[..n] {
            *slot = guard.queue.pop_front().unwrap();
        }
        cvar.notify_all();
        Ok(n)
    }
}

impl Drop for BufferedStreamReader {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        let (_, cvar) = &*self.state;
        cvar.notify_all();
    }
}

/// Real-time Symphonia decoder implementing `rodio::Source<Item = i16>` over a non-seekable live HTTP stream.
pub struct SymphoniaStreamSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn SymphDecoder>,
    track_id: u32,
    sample_rate: u32,
    channels: u16,
    samples: Vec<i16>,
    sample_pos: usize,
    stop_flag: Arc<AtomicBool>,
}

/// Connects to an Internet radio URL (MP3/AAC/OGG/FLAC/PLS/M3U/HLS) and returns a live `rodio::Source`.
pub fn open_live_stream_source(
    url: &str,
    info: Arc<Mutex<LiveStreamInfo>>,
    stop_flag: Arc<AtomicBool>,
) -> Result<SymphoniaStreamSource, String> {
    let opened = open_http_or_icy_stream(url, &info, &stop_flag, 0)?;
    let buffered = BufferedStreamReader::spawn(opened.reader, Arc::clone(&stop_flag));

    if stop_flag.load(Ordering::Acquire) {
        return Err("Cancelled".to_string());
    }

    let mut hint = Hint::new();
    let ct = opened.content_type.as_str();
    let url_l = opened.final_url.to_ascii_lowercase();
    if ct.contains("mpeg") || ct.contains("mp3") || url_l.ends_with(".mp3") {
        hint.with_extension("mp3");
    } else if ct.contains("aac") || url_l.ends_with(".aac") {
        hint.with_extension("aac");
    } else if ct.contains("ogg") || url_l.ends_with(".ogg") {
        hint.with_extension("ogg");
    } else if ct.contains("flac") || url_l.ends_with(".flac") {
        hint.with_extension("flac");
    }

    let mss = MediaSourceStream::new(Box::new(ReadOnlySource::new(buffered)), Default::default());
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("Unsupported or unreachable audio stream: {e}"))?;

    let format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "No audio track found in stream".to_string())?;

    let track_id = track.id;
    let codec_type = track.codec_params.codec;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(44100);
    let channels = track
        .codec_params
        .channels
        .map(|c| c.count() as u16)
        .unwrap_or(2)
        .max(1);

    let decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Codec init failed: {e}"))?;

    let codec_badge = match codec_type {
        CODEC_TYPE_MP3 | CODEC_TYPE_MP2 | CODEC_TYPE_MP1 => "MP3",
        CODEC_TYPE_AAC => "AAC",
        CODEC_TYPE_VORBIS => "OGG",
        CODEC_TYPE_FLAC => "FLAC",
        _ => "LIVE",
    }
    .to_string();

    if let Ok(mut guard) = info.lock() {
        guard.sample_rate_hz = sample_rate;
        guard.channels = channels as u8;
        if guard.codec_badge.is_empty() || guard.codec_badge == "LIVE" {
            guard.codec_badge = codec_badge;
        }
        guard.buffering = false;
    }

    Ok(SymphoniaStreamSource {
        format,
        decoder,
        track_id,
        sample_rate,
        channels,
        samples: Vec::new(),
        sample_pos: 0,
        stop_flag,
    })
}

impl SymphoniaStreamSource {
    fn decode_next_packet(&mut self) -> bool {
        let mut consecutive_errors = 0u32;
        loop {
            if self.stop_flag.load(Ordering::Acquire) {
                return false;
            }
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(SymphError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(SymphError::IoError(e)) if e.kind() == io::ErrorKind::UnexpectedEof => {
                    return false;
                }
                Err(_) => return false,
            };

            if packet.track_id() != self.track_id {
                continue;
            }

            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    let spec = *decoded.spec();
                    let frames = decoded.frames();
                    if frames == 0 {
                        continue;
                    }
                    self.sample_rate = spec.rate;
                    self.channels = spec.channels.count().max(1) as u16;
                    let mut sbuf = SampleBuffer::<i16>::new(frames as u64, spec);
                    sbuf.copy_interleaved_ref(decoded);
                    self.samples.clear();
                    self.samples.extend_from_slice(sbuf.samples());
                    self.sample_pos = 0;
                    return !self.samples.is_empty();
                }
                Err(SymphError::DecodeError(_)) => {
                    // Skip corrupt live packets gracefully
                    consecutive_errors += 1;
                    if consecutive_errors > 32 {
                        return false;
                    }
                    continue;
                }
                Err(_) => return false,
            }
        }
    }
}

impl Iterator for SymphoniaStreamSource {
    type Item = i16;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.sample_pos >= self.samples.len() && !self.decode_next_packet() {
            return None;
        }
        let s = self.samples[self.sample_pos];
        self.sample_pos += 1;
        Some(s)
    }
}

impl Source for SymphoniaStreamSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Drop for SymphoniaStreamSource {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_recommended_directory_parses_all_genres() {
        let stations = load_embedded_directory();
        assert!(
            stations.len() > 400,
            "Expected >400 curated stations, got {}",
            stations.len()
        );
        let genres: HashSet<&str> = stations.iter().map(|s| s.genre.as_str()).collect();
        assert!(
            genres.len() >= 14,
            "Expected >=14 genres, got {:?}",
            genres
        );
        assert!(stations.iter().any(|s| s.name.contains("CodeRadio")));
    }

    #[test]
    fn parses_icy_stream_title_with_apostrophe() {
        let raw = "StreamTitle='Queen - Don't Stop Me Now';StreamUrl='';";
        assert_eq!(
            parse_icy_stream_title(raw).as_deref(),
            Some("Queen - Don't Stop Me Now")
        );
    }

    #[test]
    fn parses_pls_playlist() {
        let pls = "[playlist]\nNumberOfEntries=2\nFile1=http://ice.example.com/1.mp3\nTitle1=Station One\nFile2=https://ice.example.com/2.aac\nTitle2=Station Two\n";
        let entries = parse_pls_entries(pls);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0.as_deref(), Some("Station One"));
        assert_eq!(entries[0].1, "http://ice.example.com/1.mp3");
    }

    #[test]
    #[ignore]
    fn live_radio_stream_smoke_test() {
        // 1. Live GitHub sync of recommended-radio-streams
        let synced = fetch_recommended_directory().expect("GitHub sync failed");
        assert!(synced.len() > 400, "Expected >400 synced stations, got {}", synced.len());

        // 2. Tune into a real HTTPS MP3 stream + a real .pls stream from the directory
        let test_urls = [
            ("CodeRadio (HTTPS MP3)", "https://coderadio-admin-v2.freecodecamp.org/listen/coderadio/radio.mp3"),
            ("SomaFM Groove Salad (.pls)", "https://somafm.com/groovesalad256.pls"),
        ];
        for (label, url) in test_urls {
            let info = Arc::new(Mutex::new(LiveStreamInfo::default()));
            let stop = Arc::new(AtomicBool::new(false));
            let mut src = open_live_stream_source(url, Arc::clone(&info), Arc::clone(&stop))
                .unwrap_or_else(|e| panic!("{label} failed to open: {e}"));
            let mut decoded_samples = 0usize;
            for _ in 0..4096 {
                if src.next().is_some() {
                    decoded_samples += 1;
                } else {
                    break;
                }
            }
            stop.store(true, Ordering::Release);
            let meta = info.lock().unwrap().clone();
            println!(
                "{label}: decoded {decoded_samples} samples | {}Hz {}ch {} | {}kbps | now_playing={:?}",
                meta.sample_rate_hz, meta.channels, meta.codec_badge, meta.bitrate_kbps, meta.now_playing
            );
            assert!(decoded_samples >= 2048, "{label} decoded too few samples: {decoded_samples}");
        }
    }
}
