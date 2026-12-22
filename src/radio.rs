// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use crate::config::{RadioRecordMode, RadioSplitMode};
use flate2::read::DeflateDecoder;
use lofty::config::WriteOptions;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::{Accessor, TagExt};
use lofty::tag::{Tag, TagType};
use rodio::Source;
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use ureq::ResponseExt;
use std::time::{Duration, Instant};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{
    CodecParameters, Decoder as SymphDecoder, DecoderOptions, CODEC_TYPE_AAC, CODEC_TYPE_FLAC,
    CODEC_TYPE_MP1, CODEC_TYPE_MP2, CODEC_TYPE_MP3, CODEC_TYPE_NULL, CODEC_TYPE_VORBIS,
};
use symphonia::core::errors::Error as SymphError;
use symphonia::core::formats::{FormatOptions, FormatReader, Packet};
use symphonia::core::io::{MediaSourceStream, ReadOnlySource};
use symphonia::core::meta::{MetadataOptions, StandardTagKey};
use symphonia::core::probe::Hint;

pub const RECOMMENDED_REPO_URL: &str = "https://github.com/deroverda/recommended-radio-streams";
pub const RECOMMENDED_RAW_BASE: &str =
    "https://raw.githubusercontent.com/deroverda/recommended-radio-streams/main/playlists/";
pub const RADIO_BROWSER_HOME_URL: &str = "https://www.radio-browser.info/";
pub const RADIO_BROWSER_SERVERS_URL: &str = "https://all.api.radio-browser.info/json/servers";

const RADIO_BROWSER_FALLBACK_HOSTS: &[&str] = &[
    "de1.api.radio-browser.info",
    "fi1.api.radio-browser.info",
    "at1.api.radio-browser.info",
    "de2.api.radio-browser.info",
];

/// Popular ISO-3166-1 alpha-2 country filters for the RadioBrowser Online search dropdown.
pub const RADIO_BROWSER_COUNTRIES: &[(&str, &str)] = &[
    ("IT", "Italy (IT)"),
    ("US", "United States (US)"),
    ("GB", "United Kingdom (GB)"),
    ("DE", "Germany (DE)"),
    ("FR", "France (FR)"),
    ("ES", "Spain (ES)"),
    ("PT", "Portugal (PT)"),
    ("BR", "Brazil (BR)"),
    ("NL", "Netherlands (NL)"),
    ("PL", "Poland (PL)"),
    ("TR", "Turkey (TR)"),
    ("RU", "Russia (RU)"),
    ("CH", "Switzerland (CH)"),
    ("AT", "Austria (AT)"),
    ("BE", "Belgium (BE)"),
    ("CA", "Canada (CA)"),
    ("AU", "Australia (AU)"),
    ("JP", "Japan (JP)"),
    ("SE", "Sweden (SE)"),
    ("MX", "Mexico (MX)"),
    ("AR", "Argentina (AR)"),
];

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
    pub favicon: Option<String>,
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

static RADIO_PROXY_URL: Mutex<Option<String>> = Mutex::new(None);

/// Validates and normalizes an optional HTTP/HTTPS proxy URL (e.g. `http://127.0.0.1:8080`).
pub fn validate_proxy_url(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err("Proxy URL must start with http:// or https://".to_string());
    }
    ureq::Proxy::new(trimmed).map_err(|e| format!("Invalid proxy URL: {e}"))?;
    Ok(Some(trimmed.to_string()))
}

/// Applies the active HTTP/HTTPS proxy globally for all radio & metadata HTTP requests.
pub fn set_radio_proxy(proxy_url: Option<String>) {
    if let Ok(mut guard) = RADIO_PROXY_URL.lock() {
        *guard = proxy_url.and_then(|s| validate_proxy_url(&s).ok().flatten());
    }
}

pub fn current_radio_proxy() -> Option<String> {
    RADIO_PROXY_URL.lock().ok().and_then(|g| g.clone())
}

pub fn has_radio_proxy() -> bool {
    current_radio_proxy().is_some()
}

fn http_agent() -> ureq::Agent {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();

    let mut cfg = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(15)))
        .user_agent(USER_AGENT)
        .max_redirects(6)
        .tls_config(tls);
    if let Some(proxy_str) = current_radio_proxy() {
        if let Ok(proxy) = ureq::Proxy::new(&proxy_str) {
            cfg = cfg.proxy(Some(proxy));
        }
    }
    cfg.build().into()
}

fn resp_header_str<'a>(resp: &'a ureq::http::Response<ureq::Body>, name: &str) -> Option<&'a str> {
    resp.headers().get(name).and_then(|v| v.to_str().ok())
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
            let body = resp.into_body().read_to_string().ok()?;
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
            .into_body()
            .read_to_string()
            .map_err(|e| format!("Failed to read radio list: {e}"))?;
        combined = parse_radio_m3u(&body, "Radio", false);
    }

    if combined.is_empty() {
        return Err("No stations found in remote directory".to_string());
    }

    save_cached_directory(&combined);
    Ok(combined)
}

/// Returns true when `raw_url` looks like a remote radio playlist file (`.m3u`, `.m3u8`, `.pls`,
/// `.txt`, or GitHub raw/gist URL) suitable for recurring `↻ SYNC` subscriptions.
pub fn is_playlist_list_url(raw_url: &str) -> bool {
    let lower = raw_url.trim().to_ascii_lowercase();
    lower.ends_with(".m3u")
        || lower.ends_with(".m3u8")
        || lower.ends_with(".pls")
        || lower.ends_with(".txt")
        || lower.contains("gist.githubusercontent.com")
        || lower.contains("raw.githubusercontent.com")
}

/// Downloads the official CC0 directory AND refreshes any user-subscribed external `.m3u`/`.pls`
/// playlist URLs, merging & caching the combined station list in `radio_directory.json`.
pub fn fetch_directory_with_subscriptions(
    subscriptions: &[String],
) -> Result<Vec<RadioStation>, String> {
    let mut combined = fetch_recommended_directory()?;
    if subscriptions.is_empty() {
        return Ok(combined);
    }

    let mut handles = Vec::with_capacity(subscriptions.len());
    for sub_url in subscriptions {
        let u = sub_url.trim().to_string();
        if u.is_empty() {
            continue;
        }
        handles.push(std::thread::spawn(move || {
            import_stations_from_url(&u, None).ok()
        }));
    }

    let mut seen_urls: HashSet<String> = combined.iter().map(|s| s.url.clone()).collect();
    for h in handles {
        if let Ok(Some(list)) = h.join() {
            for mut st in list {
                if seen_urls.insert(st.url.clone()) {
                    st.custom = false;
                    combined.push(st);
                }
            }
        }
    }

    save_cached_directory(&combined);
    Ok(combined)
}

// ============================================================================
// RadioBrowser API Online Search (50,000+ community stations, zero API key)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioBrowserQuality {
    All,
    Hq192,
    Flac,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioBrowserOrder {
    Clicks,
    Votes,
    Bitrate,
}

impl RadioBrowserOrder {
    fn api_param(self) -> &'static str {
        match self {
            RadioBrowserOrder::Clicks => "clickcount",
            RadioBrowserOrder::Votes => "votes",
            RadioBrowserOrder::Bitrate => "bitrate",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioBrowserQuery {
    pub query: String,
    pub country_code: Option<String>,
    pub quality: RadioBrowserQuality,
    pub order: RadioBrowserOrder,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioBrowserStation {
    pub stationuuid: String,
    pub name: String,
    pub url: String,
    pub homepage: Option<String>,
    pub favicon: Option<String>,
    pub country_code: String,
    pub tags: String,
    pub codec: String,
    pub bitrate: u32,
    pub votes: i64,
    pub clickcount: i64,
}

impl RadioBrowserStation {
    pub fn is_flac(&self) -> bool {
        self.codec.to_ascii_uppercase().contains("FLAC")
    }

    pub fn quality_badge(&self) -> String {
        let codec = self.codec.trim().to_ascii_uppercase();
        if codec.contains("FLAC") {
            if self.bitrate > 0 {
                format!("FLAC {}k", self.bitrate)
            } else {
                "FLAC".to_string()
            }
        } else if !codec.is_empty() && self.bitrate > 0 {
            format!("{codec} {}k", self.bitrate)
        } else if !codec.is_empty() {
            codec
        } else if self.bitrate > 0 {
            format!("{}k", self.bitrate)
        } else {
            String::new()
        }
    }

    pub fn to_radio_station(&self) -> RadioStation {
        let genre = self
            .tags
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .take(2)
            .collect::<Vec<_>>()
            .join(", ");
        let genre = if genre.is_empty() {
            if !self.country_code.is_empty() {
                format!("RadioBrowser ({})", self.country_code)
            } else {
                "RadioBrowser".to_string()
            }
        } else {
            genre
        };
        RadioStation {
            name: self.name.clone(),
            url: self.url.clone(),
            genre,
            homepage: self.homepage.clone(),
            favicon: self.favicon.clone(),
            custom: true,
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawRadioBrowserServer {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
struct RawRadioBrowserStation {
    #[serde(default)]
    stationuuid: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    url_resolved: String,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    favicon: String,
    #[serde(default)]
    countrycode: String,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    codec: String,
    #[serde(default)]
    bitrate: i64,
    #[serde(default)]
    votes: i64,
    #[serde(default)]
    clickcount: i64,
    #[serde(default)]
    lastcheckok: Option<i32>,
}

static RADIO_BROWSER_ACTIVE_HOST: Mutex<Option<String>> = Mutex::new(None);

fn url_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push('%');
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

fn clean_radio_browser_text(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn build_radio_browser_search_path(q: &RadioBrowserQuery, search_as_tag: bool) -> String {
    let effective_limit = match q.quality {
        RadioBrowserQuality::Hq192 => q.limit.clamp(10, 200).max(160),
        _ => q.limit.clamp(10, 200),
    };
    let mut path = format!(
        "/json/stations/search?hidebroken=true&order={}&reverse=true&limit={effective_limit}",
        q.order.api_param()
    );
    let trimmed = q.query.trim();
    if !trimmed.is_empty() {
        if let Some(tag_only) = trimmed.strip_prefix('#') {
            let t = tag_only.trim();
            if !t.is_empty() {
                path.push_str("&tag=");
                path.push_str(&url_encode_component(&t.to_lowercase()));
            }
        } else if search_as_tag {
            path.push_str("&tag=");
            path.push_str(&url_encode_component(&trimmed.to_lowercase()));
        } else {
            path.push_str("&name=");
            path.push_str(&url_encode_component(trimmed));
        }
    }
    if let Some(cc) = q.country_code.as_deref().map(str::trim).filter(|c| c.len() == 2) {
        path.push_str("&countrycode=");
        path.push_str(&url_encode_component(&cc.to_ascii_uppercase()));
    }
    if q.quality == RadioBrowserQuality::Flac {
        path.push_str("&codec=FLAC");
    }
    path
}

pub fn parse_radio_browser_stations_json(
    body: &str,
    quality: RadioBrowserQuality,
) -> Result<Vec<RadioBrowserStation>, String> {
    let raw: Vec<RawRadioBrowserStation> = serde_json::from_str(body.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Invalid RadioBrowser JSON: {e}"))?;

    let mut out = Vec::with_capacity(raw.len());
    let mut seen_urls: HashSet<String> = HashSet::new();

    for item in raw {
        if item.lastcheckok == Some(0) {
            continue;
        }
        let chosen_url = if !item.url_resolved.trim().is_empty() {
            item.url_resolved.trim()
        } else {
            item.url.trim()
        };
        if !(chosen_url.starts_with("http://") || chosen_url.starts_with("https://")) {
            continue;
        }
        let name = clean_radio_browser_text(&item.name);
        if name.is_empty() {
            continue;
        }
        let codec = item.codec.trim().to_ascii_uppercase();
        let bitrate = item.bitrate.max(0).min(u32::MAX as i64) as u32;
        let is_flac = codec.contains("FLAC");

        match quality {
            RadioBrowserQuality::All => {}
            RadioBrowserQuality::Hq192 => {
                if !is_flac && bitrate < 192 {
                    continue;
                }
            }
            RadioBrowserQuality::Flac => {
                if !is_flac {
                    continue;
                }
            }
        }

        if !seen_urls.insert(chosen_url.to_string()) {
            continue;
        }

        let hp = item.homepage.trim();
        let homepage = if hp.starts_with("http://") || hp.starts_with("https://") {
            Some(hp.to_string())
        } else {
            None
        };
        let fav = item.favicon.trim();
        let favicon = if fav.starts_with("http://") || fav.starts_with("https://") {
            Some(fav.to_string())
        } else {
            None
        };

        let tags = item
            .tags
            .split(',')
            .map(clean_radio_browser_text)
            .filter(|t| !t.is_empty())
            .take(4)
            .collect::<Vec<_>>()
            .join(", ");

        out.push(RadioBrowserStation {
            stationuuid: item.stationuuid.trim().to_string(),
            name,
            url: chosen_url.to_string(),
            homepage,
            favicon,
            country_code: item.countrycode.trim().to_ascii_uppercase(),
            tags,
            codec,
            bitrate,
            votes: item.votes,
            clickcount: item.clickcount,
        });
    }

    Ok(out)
}

fn discover_radio_browser_hosts(agent: &ureq::Agent) -> Vec<String> {
    let mut hosts = Vec::new();
    if let Ok(guard) = RADIO_BROWSER_ACTIVE_HOST.lock() {
        if let Some(cached) = guard.as_ref() {
            hosts.push(cached.clone());
        }
    }

    if let Ok(resp) = agent.get(RADIO_BROWSER_SERVERS_URL).call() {
        let mut body = String::new();
        if resp
            .into_body()
            .into_reader()
            .take(128 * 1024)
            .read_to_string(&mut body)
            .is_ok()
        {
            if let Ok(servers) = serde_json::from_str::<Vec<RawRadioBrowserServer>>(&body) {
                let mut discovered: Vec<String> = servers
                    .into_iter()
                    .map(|s| s.name.trim().to_string())
                    .filter(|n| !n.is_empty() && n.ends_with(".radio-browser.info"))
                    .collect();
                discovered.sort();
                discovered.dedup();
                if !discovered.is_empty() {
                    let seed = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.subsec_nanos() as usize)
                        .unwrap_or(0);
                    let rot = seed % discovered.len();
                    discovered.rotate_left(rot);
                    for h in discovered {
                        if !hosts.contains(&h) {
                            hosts.push(h);
                        }
                    }
                }
            }
        }
    }

    for &fb in RADIO_BROWSER_FALLBACK_HOSTS {
        if !hosts.iter().any(|h| h == fb) {
            hosts.push(fb.to_string());
        }
    }
    hosts
}

fn fetch_radio_browser_path(
    agent: &ureq::Agent,
    hosts: &[String],
    path: &str,
) -> Result<(String, String), String> {
    let mut last_err = String::from("No RadioBrowser mirror available");
    for host in hosts {
        let url = format!("https://{host}{path}");
        match agent.get(&url).call() {
            Ok(resp) => {
                let mut body = String::new();
                if resp
                    .into_body()
                    .into_reader()
                    .take(2 * 1024 * 1024)
                    .read_to_string(&mut body)
                    .is_ok()
                {
                    if let Ok(mut guard) = RADIO_BROWSER_ACTIVE_HOST.lock() {
                        *guard = Some(host.clone());
                    }
                    return Ok((host.clone(), body));
                }
            }
            Err(e) => {
                last_err = format!("RadioBrowser error ({host}): {e}");
            }
        }
    }
    Err(last_err)
}

/// Queries the community RadioBrowser API (50,000+ stations, zero API key) with
/// automatic mirror discovery, broken-station filtering, and optional quality/country filters.
pub fn search_radio_browser(query: &RadioBrowserQuery) -> Result<Vec<RadioBrowserStation>, String> {
    let agent = http_agent();
    let hosts = discover_radio_browser_hosts(&agent);

    let primary_path = build_radio_browser_search_path(query, false);
    let (active_host, body) = fetch_radio_browser_path(&agent, &hosts, &primary_path)?;
    let mut stations = parse_radio_browser_stations_json(&body, query.quality)?;

    // When a user searches a plain genre/keyword (e.g. "jazz" or "ambient") without `#`
    // and name-matching yields relatively few hits, also merge tag-matching stations from
    // the same healthy mirror so genre queries feel intuitive.
    let trimmed = query.query.trim();
    if !trimmed.is_empty()
        && !trimmed.starts_with('#')
        && !trimmed.contains(' ')
        && stations.len() < 25
    {
        let tag_path = build_radio_browser_search_path(query, true);
        if let Ok((_, tag_body)) = fetch_radio_browser_path(&agent, &[active_host], &tag_path) {
            if let Ok(tag_stations) = parse_radio_browser_stations_json(&tag_body, query.quality) {
                let mut seen: HashSet<String> = stations.iter().map(|s| s.url.clone()).collect();
                for st in tag_stations {
                    if seen.insert(st.url.clone()) {
                        stations.push(st);
                    }
                }
            }
        }
    }

    match query.order {
        RadioBrowserOrder::Clicks => stations.sort_by(|a, b| b.clickcount.cmp(&a.clickcount)),
        RadioBrowserOrder::Votes => stations.sort_by(|a, b| b.votes.cmp(&a.votes)),
        RadioBrowserOrder::Bitrate => stations.sort_by(|a, b| {
            b.is_flac()
                .cmp(&a.is_flac())
                .then_with(|| b.bitrate.cmp(&a.bitrate))
                .then_with(|| b.clickcount.cmp(&a.clickcount))
        }),
    }

    let cap = query.limit.clamp(10, 200);
    stations.truncate(cap);
    Ok(stations)
}

/// Best-effort background click notification recommended by RadioBrowser API
/// (`/json/url/{stationuuid}`) to keep community popularity counters accurate.
pub fn notify_radio_browser_click(stationuuid: String) {
    if stationuuid.trim().is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let host = RADIO_BROWSER_ACTIVE_HOST
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(|| RADIO_BROWSER_FALLBACK_HOSTS[0].to_string());
        let url = format!(
            "https://{host}/json/url/{}",
            url_encode_component(stationuuid.trim())
        );
        let _ = http_agent().get(&url).call();
    });
}

/// Imports either a remote `.m3u`/`.pls`/text list URL or creates a single station entry.
pub fn import_stations_from_url(raw_url: &str, custom_name: Option<&str>) -> Result<Vec<RadioStation>, String> {
    let url = raw_url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("URL must start with http:// or https://".to_string());
    }

    let looks_like_list = is_playlist_list_url(url);

    if looks_like_list {
        let agent = http_agent();
        let resp = agent
            .get(url)
            .call()
            .map_err(|e| format!("Cannot fetch URL: {e}"))?;
        let ct = resp_header_str(&resp, "content-type")
            .unwrap_or("")
            .to_ascii_lowercase();
        if ct.starts_with("text/") || ct.contains("mpegurl") || ct.contains("scpls") || looks_like_list {
            let mut body = String::new();
            let _ = resp
                .into_body()
                .into_reader()
                .take(512 * 1024)
                .read_to_string(&mut body);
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
        favicon: None,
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
    let mut pending_logo: Option<String> = None;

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
            if let Some(logo) = extract_quoted_attr(rest, "tvg-logo=") {
                if logo.starts_with("http://") || logo.starts_with("https://") {
                    pending_logo = Some(logo);
                }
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
                let favicon = pending_logo.take();
                out.push(RadioStation {
                    name,
                    url,
                    genre,
                    homepage,
                    favicon,
                    custom,
                });
            } else {
                pending_name = None;
                pending_homepage = None;
                pending_group = None;
                pending_logo = None;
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
                favicon: None,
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
                    favicon: None,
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
        .header("Icy-MetaData", "1")
        .header("Accept", "*/*")
        .call();

    match call_res {
        Ok(resp) => {
            let final_url = resp.get_uri().to_string();
            let ct = resp_header_str(&resp, "content-type")
                .unwrap_or("")
                .to_ascii_lowercase();
            let icy_name = resp_header_str(&resp, "icy-name").map(|s| s.trim().to_string());
            let icy_genre = resp_header_str(&resp, "icy-genre").map(|s| s.trim().to_string());
            let icy_br = resp_header_str(&resp, "icy-br")
                .and_then(|s| s.trim().parse::<u32>().ok())
                .unwrap_or(0);
            let icy_url = resp_header_str(&resp, "icy-url").map(|s| s.trim().to_string());
            let metaint = resp_header_str(&resp, "icy-metaint")
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(0);

            let url_lower = final_url.to_ascii_lowercase();
            let is_pls = url_lower.ends_with(".pls") || ct.contains("scpls");
            let is_m3u = url_lower.ends_with(".m3u")
                || url_lower.ends_with(".m3u8")
                || ct.contains("mpegurl");

            if is_pls {
                let mut body = String::new();
                let _ = resp
                    .into_body()
                    .into_reader()
                    .take(64 * 1024)
                    .read_to_string(&mut body);
                if let Some((_, target)) = parse_pls_entries(&body).into_iter().next() {
                    return open_http_or_icy_stream(&target, info, stop_flag, depth + 1);
                }
                return Err("Empty or invalid .pls playlist".to_string());
            }

            if is_m3u {
                let mut body = String::new();
                let _ = resp
                    .into_body()
                    .into_reader()
                    .take(128 * 1024)
                    .read_to_string(&mut body);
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

            let raw_reader: Box<dyn Read + Send> = Box::new(resp.into_body().into_reader());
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
            // clients reject. Fall back to a lightweight raw TCP/ICY socket for `http://` URLs
            // ONLY when no HTTP proxy is configured (proxy-or-fail: never leak direct TCP!).
            if url.starts_with("http://") && !has_radio_proxy() {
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
                .into_body()
                .read_to_string()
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
        // Keep the last 3 segments on initial tune-in (Apple HLS live-edge recommendation)
        // so playback has a comfortable jitter cushion without gaps between segments.
        while reader.pending_urls.len() > 3 {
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
            if self.stop_flag.load(Ordering::Acquire) || retries > 30 {
                return Ok(false);
            }
            // Poll the media playlist immediately on the first empty check before sleeping,
            // so we never stall 1–3 s waiting for a segment that is already published!
            if retries > 0 {
                let wait_ms = ((self.target_duration_secs * 250.0) as u64).clamp(450, 1200);
                for _ in 0..(wait_ms / 50) {
                    if self.stop_flag.load(Ordering::Acquire) {
                        return Ok(false);
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            retries += 1;
            if let Ok(resp) = self.agent.get(&self.media_playlist_url).call() {
                if let Ok(body) = resp.into_body().read_to_string() {
                    self.ingest_media_playlist(&body);
                }
            }
        }

        let Some(seg_url) = self.pending_urls.pop_front() else {
            return Ok(false);
        };
        let resp = match self.agent.get(&seg_url).call() {
            Ok(r) => r,
            Err(_) => {
                // Retry once on transient CDN glitch before reporting error
                self.agent
                    .get(&seg_url)
                    .call()
                    .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?
            }
        };
        let mut raw = Vec::new();
        resp.into_body()
            .into_reader()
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
// Live Radio Stream Recorder (Lossless Split-by-Track / Single-File Rotation + ID3)
// ============================================================================

/// Rolling pre-buffer duration (ms of audio) kept in memory before a title change in `Auto` mode.
const AUTO_PRE_WINDOW_MS: f64 = 20_000.0;
/// Lookahead duration (ms of audio) collected after a title change in `Auto` mode
/// (total 40 s analysis window centered on the ICY tag: `-20 s .. +20 s`).
const AUTO_POST_WINDOW_MS: f64 = 20_000.0;
/// Safety RAM cap for the 20 s rolling pre-buffer (1 MB — holds >25 s even at 320 kbps).
const AUTO_PRE_MAX_BYTES: usize = 1024 * 1024;
/// Safety RAM cap for the full 40 s (`-20 s .. +20 s`) auto-split window (2 MB — holds >50 s at 320 kbps).
const AUTO_TOTAL_MAX_BYTES: usize = 2 * 1024 * 1024;
/// Absolute RMS threshold (~-36.5 dB) below which a frame is considered silent.
const AUTO_SILENCE_ABS_RMS: f32 = 0.015;
/// Relative RMS threshold (-24 dB below window loudness) for stations with noise floor.
const AUTO_SILENCE_REL_RATIO: f32 = 0.06;
/// Minimum contiguous silent duration (ms) to qualify as a true track boundary.
const AUTO_MIN_SILENCE_MS: f64 = 220.0;
/// Warmup frames skipped at start of `Auto` decode so MP3 bit reservoir never triggers false silence.
const AUTO_WARMUP_FRAMES: usize = 3;
/// Quiet lead-in (ms) kept before the new track starts when splitting inside a silence gap.
const AUTO_LEAD_IN_MS: f64 = 80.0;

#[derive(Debug, Clone)]
pub struct RadioRecordSettings {
    pub output_dir: PathBuf,
    pub mode: RadioRecordMode,
    /// Maximum duration per file in `SingleFile` mode (minutes; 0 = unlimited).
    pub max_mins: u32,
    /// Track-split strategy in `ByTrack` mode (`Auto` ±20 s silence/dip or fixed audio-time delay).
    pub split_mode: RadioSplitMode,
    /// When true, embed live cover art (`APIC` ID3v2) into recorded MP3 files.
    pub embed_artwork: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RadioRecordStatus {
    pub active: bool,
    pub current_file_name: Option<String>,
    pub current_bytes: u64,
    pub files_saved: u32,
    pub file_started_at: Option<Instant>,
    pub pending_split_title: Option<String>,
    pub last_error: Option<String>,
}

struct ActiveRecFile {
    path: PathBuf,
    file_name: String,
    writer: BufWriter<File>,
    bytes_written: u64,
    started_at: Instant,
    station_name: String,
    station_genre: Option<String>,
    track_title: Option<String>,
    ext: String,
    synced: bool,
    is_by_track: bool,
    is_partial: bool,
}

struct BufferedAudioFrame {
    bytes: Vec<u8>,
    duration_ms: f64,
    rms: f32,
}

struct PendingAutoTarget {
    next_title: String,
    /// Frame index in `AutoSplitBuffer::frames` where the ICY `StreamTitle` change occurred (`t = 0`).
    title_mark_idx: usize,
    /// Audio duration (ms) collected since `title_mark_idx` (fills up to `AUTO_POST_WINDOW_MS` = 20 s).
    post_ms: f64,
}

/// Continuous rolling 40-second (`-20 s .. +20 s`) frame-aware audio buffer for `RadioSplitMode::Auto`.
///
/// - During steady playback, retains the most recent 20 seconds of decoded/analyzed audio frames
///   in memory while spilling older frames to disk, so late ICY metadata (titles arriving *after*
///   the new song already began) can still be cut cleanly at the earlier silence/dip.
/// - When an ICY `StreamTitle` change arrives, freezes the front of the buffer and collects
///   20 seconds of post-title audio, then evaluates the entire 40-second window (`-20 s .. +20 s`)
///   to choose the globally best silence gap or crossfade energy valley.
struct AutoSplitBuffer {
    ext: String,
    bitrate_kbps: u32,
    remainder: Vec<u8>,
    frames: VecDeque<BufferedAudioFrame>,
    total_ms: f64,
    total_bytes: usize,
    decoder: Option<Box<dyn SymphDecoder>>,
    decoder_init_failed: bool,
    frames_decoded: usize,
    recent_loud_rms: f32,
    pending: Option<PendingAutoTarget>,
}

impl AutoSplitBuffer {
    fn new(ext: &str, bitrate_kbps: u32) -> Self {
        Self {
            ext: ext.to_string(),
            bitrate_kbps,
            remainder: Vec::with_capacity(8 * 1024),
            frames: VecDeque::with_capacity(1200),
            total_ms: 0.0,
            total_bytes: 0,
            decoder: None,
            decoder_init_failed: false,
            frames_decoded: 0,
            recent_loud_rms: 0.15,
            pending: None,
        }
    }

    fn buffered_bytes(&self) -> usize {
        self.total_bytes + self.remainder.len()
    }

    fn ingest(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.remainder.extend_from_slice(bytes);
        let mut parse_pos = 0usize;
        let mut added_ms = 0.0;

        while parse_pos < self.remainder.len() {
            let Some(frame) = parse_next_audio_frame(&self.remainder, parse_pos, &self.ext) else {
                break;
            };
            let frame_end = frame.start + frame.len;
            if frame_end > self.remainder.len() {
                // Partial frame at tail — retain from `frame.start` for the next chunk
                parse_pos = frame.start;
                break;
            }

            let rms = self.decode_frame_rms(&frame);
            let is_warmup = self.frames_decoded < AUTO_WARMUP_FRAMES;
            let eff_rms = if is_warmup { rms.max(0.20) } else { rms };
            self.frames_decoded += 1;

            if !is_warmup && eff_rms > 0.04 {
                self.recent_loud_rms = self.recent_loud_rms * 0.92 + eff_rms * 0.08;
            }

            let frame_bytes = self.remainder[frame.start..frame_end].to_vec();
            self.total_bytes += frame_bytes.len();
            self.total_ms += frame.duration_ms;
            added_ms += frame.duration_ms;
            self.frames.push_back(BufferedAudioFrame {
                bytes: frame_bytes,
                duration_ms: frame.duration_ms,
                rms: eff_rms,
            });
            parse_pos = frame_end;
        }

        if parse_pos > 0 {
            self.remainder.drain(..parse_pos);
        } else if self.remainder.len() > 16 * 1024 {
            // Fallback if stream bytes have no recognizable frame headers: preserve all audio
            let raw = std::mem::take(&mut self.remainder);
            let dur_ms = estimate_chunk_duration_ms(&raw, &self.ext, self.bitrate_kbps);
            self.total_bytes += raw.len();
            self.total_ms += dur_ms;
            added_ms += dur_ms;
            self.frames.push_back(BufferedAudioFrame {
                bytes: raw,
                duration_ms: dur_ms,
                rms: self.recent_loud_rms.max(0.20),
            });
        }

        if let Some(pending) = &mut self.pending {
            pending.post_ms += added_ms;
        }
    }

    fn decode_frame_rms(&mut self, frame: &ParsedAudioFrame) -> f32 {
        if self.decoder.is_none() && !self.decoder_init_failed {
            let mut params = CodecParameters::new();
            if self.ext == "aac" {
                params
                    .for_codec(CODEC_TYPE_AAC)
                    .with_sample_rate(frame.sample_rate)
                    .with_extra_data(frame.aac_asc.to_vec().into_boxed_slice());
            } else {
                params
                    .for_codec(CODEC_TYPE_MP3)
                    .with_sample_rate(frame.sample_rate);
            }
            match symphonia::default::get_codecs().make(&params, &DecoderOptions::default()) {
                Ok(dec) => self.decoder = Some(dec),
                Err(_) => self.decoder_init_failed = true,
            }
        }

        let Some(dec) = self.decoder.as_mut() else {
            return self.recent_loud_rms.max(0.20);
        };

        let payload_start = frame.start + frame.payload_offset;
        let payload_end = frame.start + frame.len;
        if payload_start >= payload_end || payload_end > self.remainder.len() {
            return self.recent_loud_rms.max(0.20);
        }
        let pkt = Packet::new_from_slice(0, 0, 0, &self.remainder[payload_start..payload_end]);
        match dec.decode(&pkt) {
            Ok(decoded) => {
                let n_frames = decoded.frames();
                if n_frames == 0 {
                    return self.recent_loud_rms.max(0.20);
                }
                let spec = *decoded.spec();
                let mut sbuf = SampleBuffer::<f32>::new(n_frames as u64, spec);
                sbuf.copy_interleaved_ref(decoded);
                let samples = sbuf.samples();
                if samples.is_empty() {
                    return self.recent_loud_rms.max(0.20);
                }
                let sum_sq: f64 = samples
                    .iter()
                    .map(|&s| {
                        let v = f64::from(s);
                        v * v
                    })
                    .sum();
                (sum_sq / samples.len() as f64).sqrt() as f32
            }
            Err(_) => self.recent_loud_rms.max(0.20),
        }
    }

    fn begin_pending_split(&mut self, next_title: String) {
        self.pending = Some(PendingAutoTarget {
            next_title,
            title_mark_idx: self.frames.len(),
            post_ms: 0.0,
        });
    }

    fn is_split_ready(&self) -> bool {
        let Some(p) = &self.pending else {
            return false;
        };
        p.post_ms >= AUTO_POST_WINDOW_MS || self.total_bytes >= AUTO_TOTAL_MAX_BYTES
    }

    /// When no split is pending, pops frames older than `AUTO_PRE_WINDOW_MS` (20 s)
    /// so the rolling pre-buffer always retains the most recent 20 s of audio.
    fn drain_excess_pre_buffer(&mut self) -> Vec<u8> {
        if self.pending.is_some() {
            return Vec::new();
        }
        let mut out = Vec::new();
        while let Some(front) = self.frames.front() {
            let over_time = self.total_ms - front.duration_ms >= AUTO_PRE_WINDOW_MS;
            let over_mem = self.total_bytes > AUTO_PRE_MAX_BYTES;
            if !over_time && !over_mem {
                break;
            }
            let f = self.frames.pop_front().unwrap();
            self.total_ms = (self.total_ms - f.duration_ms).max(0.0);
            self.total_bytes = self.total_bytes.saturating_sub(f.bytes.len());
            out.extend_from_slice(&f.bytes);
        }
        out
    }

    /// Evaluates the full buffered window (`-20 s .. +20 s`), pops frames belonging to the
    /// outgoing track (`0..split_idx`), leaves frames belonging to the new track in `self.frames`,
    /// and returns `(next_title, bytes_for_outgoing_track)`.
    fn take_split_bytes(&mut self) -> Option<(String, Vec<u8>)> {
        let pending = self.pending.take()?;
        let split_idx = self
            .pick_best_split_index(pending.title_mark_idx)
            .min(self.frames.len());
        let mut out = Vec::with_capacity(split_idx.saturating_mul(420));
        for _ in 0..split_idx {
            if let Some(f) = self.frames.pop_front() {
                self.total_ms = (self.total_ms - f.duration_ms).max(0.0);
                self.total_bytes = self.total_bytes.saturating_sub(f.bytes.len());
                out.extend_from_slice(&f.bytes);
            }
        }
        Some((pending.next_title, out))
    }

    /// Computes how many bytes would remain for the new track if the pending split were committed now.
    fn preview_pending_tail_bytes(&self) -> usize {
        let Some(p) = &self.pending else {
            return 0;
        };
        let split_idx = self
            .pick_best_split_index(p.title_mark_idx)
            .min(self.frames.len());
        let frame_tail: usize = self
            .frames
            .iter()
            .skip(split_idx)
            .map(|f| f.bytes.len())
            .sum();
        frame_tail + self.remainder.len()
    }

    /// Drains all buffered frames and trailing remainder bytes (used on stop/switch/mode change).
    fn flush_all(&mut self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.buffered_bytes());
        while let Some(f) = self.frames.pop_front() {
            out.extend_from_slice(&f.bytes);
        }
        if !self.remainder.is_empty() {
            out.extend_from_slice(&self.remainder);
            self.remainder.clear();
        }
        self.total_ms = 0.0;
        self.total_bytes = 0;
        self.pending = None;
        out
    }

    /// Searches the entire 40-second window (`-20 s .. +20 s` around `title_mark_idx`)
    /// and selects the optimal frame index to split between the outgoing and incoming tracks.
    fn pick_best_split_index(&self, title_mark_idx: usize) -> usize {
        let n = self.frames.len();
        if n == 0 {
            return 0;
        }
        let mark = title_mark_idx.min(n);
        if self.decoder_init_failed {
            return mark;
        }

        let mut cum_ms = Vec::with_capacity(n + 1);
        cum_ms.push(0.0f64);
        for f in &self.frames {
            cum_ms.push(cum_ms.last().copied().unwrap_or(0.0) + f.duration_ms);
        }
        let mark_ms = cum_ms[mark];

        // Estimate true song loudness via 75th-percentile RMS across the 40 s window.
        let mut sorted_rms: Vec<f32> = self.frames.iter().map(|f| f.rms).collect();
        sorted_rms.sort_by(|a, b| a.total_cmp(b));
        let p75_rms = sorted_rms[(sorted_rms.len() * 3) / 4];
        let loud_rms = p75_rms.max(self.recent_loud_rms);

        let silence_thresh = if loud_rms > 0.10 {
            AUTO_SILENCE_ABS_RMS.max(loud_rms * AUTO_SILENCE_REL_RATIO)
        } else {
            AUTO_SILENCE_ABS_RMS
        };

        // 1. Detect all contiguous silence gaps >= AUTO_MIN_SILENCE_MS across [-20 s .. +20 s].
        //    Bridge isolated 1-frame low-level glitches so a tiny codec pop never splits a real gap.
        let mut silences: Vec<(usize, usize, f64, f32)> = Vec::new();
        let mut i = 0usize;
        while i < n {
            if self.frames[i].rms < silence_thresh {
                let start = i;
                let mut end = i;
                let mut dur_ms = self.frames[i].duration_ms;
                let mut sum_rms = self.frames[i].rms;
                let mut count = 1usize;
                let mut j = i + 1;
                while j < n {
                    if self.frames[j].rms < silence_thresh {
                        end = j;
                        dur_ms += self.frames[j].duration_ms;
                        sum_rms += self.frames[j].rms;
                        count += 1;
                        j += 1;
                    } else if j + 1 < n
                        && self.frames[j].rms < silence_thresh * 2.0
                        && self.frames[j + 1].rms < silence_thresh
                    {
                        dur_ms += self.frames[j].duration_ms;
                        sum_rms += self.frames[j].rms;
                        count += 1;
                        j += 1;
                    } else {
                        break;
                    }
                }
                if dur_ms >= AUTO_MIN_SILENCE_MS {
                    silences.push((start, end, dur_ms, sum_rms / count as f32));
                }
                i = j;
            } else {
                i += 1;
            }
        }

        let half_window = AUTO_PRE_WINDOW_MS.max(AUTO_POST_WINDOW_MS);

        // 2. Score all silence gaps: longer & deeper silence dominates, with a gentle
        //    tie-breaking preference toward `t = 0` (the ICY title change moment).
        if !silences.is_empty() {
            let mut best = silences[0];
            let mut best_score = f64::NEG_INFINITY;
            for &(start, end, dur_ms, avg_rms) in &silences {
                let center_ms = 0.5 * (cum_ms[start] + cum_ms[end + 1]) - mark_ms;
                let capped_dur = dur_ms.min(2_000.0);
                let depth_bonus = 1.0
                    + 0.5
                        * (1.0 - (f64::from(avg_rms) / f64::from(silence_thresh)).clamp(0.0, 1.0));
                let prox_norm = (center_ms.abs() / half_window).min(1.0);
                let proximity = 1.0 - 0.30 * prox_norm;
                let score = capped_dur * depth_bonus * proximity;
                if score > best_score {
                    best_score = score;
                    best = (start, end, dur_ms, avg_rms);
                }
            }
            return self.pick_silence_split_idx(best.0, best.1, mark);
        }

        // 3. Fallback for crossfaded streams with no true silence: locate the quietest ~300 ms
        //    sliding RMS energy valley across the full 40 s window, with a slight proximity bias
        //    toward `t = 0` so flat/constant-volume streams split cleanly near the ICY tag.
        let win = 12usize.min(n / 3).max(1);
        if n <= win + 2 {
            return mark;
        }
        let start_i = 1usize;
        let end_excl = n.saturating_sub(win);
        if start_i >= end_excl {
            return mark;
        }

        let mut rms_prefix = Vec::with_capacity(n + 1);
        rms_prefix.push(0.0f64);
        for f in &self.frames {
            rms_prefix.push(rms_prefix.last().copied().unwrap_or(0.0) + f64::from(f.rms));
        }

        let mut best_center = mark.min(n - 1);
        let mut best_cost = f64::MAX;
        for idx in start_i..end_excl {
            let avg_rms = (rms_prefix[idx + win] - rms_prefix[idx]) / win as f64;
            let center = idx + win / 2;
            let offset_ms = cum_ms[center] - mark_ms;
            let prox_norm = (offset_ms.abs() / half_window).min(1.0);
            let cost = avg_rms * (1.0 + 0.15 * prox_norm);
            if cost < best_cost {
                best_cost = cost;
                best_center = center;
            }
        }
        best_center.min(n - 1)
    }

    /// Chooses an exact frame boundary inside `[start_idx..=end_idx]`.
    /// - If silence runs all the way to the end of the buffer (`end + 1 == n`, e.g. dead air or a
    ///   >20 s whisper-quiet intro), splits at `mark` (`t = 0`) when inside the span, or near `start`
    ///   otherwise, so the incoming track is never starved to a tiny stub.
    /// - For standard inter-track silences (`<= 2.5 s`), keeps ~80 ms of quiet lead-in before
    ///   the new track starts so Song A keeps its fade-out tail and Song B starts cleanly.
    /// - For long quiet spans (`> 2.5 s`, e.g., a whisper-quiet musical intro on Song B),
    ///   detects if the tail is noticeably louder than the deepest trough and cuts at the end
    ///   of that deepest trough so the quiet intro stays with Song B.
    fn pick_silence_split_idx(&self, start_idx: usize, end_idx: usize, mark: usize) -> usize {
        let n = self.frames.len();
        if n == 0 {
            return 0;
        }
        let start = start_idx.min(n - 1);
        let end = end_idx.min(n - 1).max(start);

        if end + 1 >= n {
            if (start..=end).contains(&mark) {
                return mark;
            }
            return start;
        }

        let total_ms: f64 = (start..=end).map(|i| self.frames[i].duration_ms).sum();

        let effective_end = if total_ms > 2_500.0 && end > start + 12 {
            let sub_win = 8usize.min((end - start + 1) / 3).max(1);
            let mut min_avg = f32::MAX;
            let mut trough_end = end;
            for i in start..=(end + 1 - sub_win) {
                let sum: f32 = (i..i + sub_win).map(|k| self.frames[k].rms).sum();
                let avg = sum / sub_win as f32;
                if avg < min_avg {
                    min_avg = avg;
                    trough_end = i + sub_win - 1;
                }
            }
            let tail_start = (end + 1).saturating_sub(sub_win).max(start);
            let tail_avg: f32 = (tail_start..=end).map(|k| self.frames[k].rms).sum::<f32>()
                / (end - tail_start + 1) as f32;
            if tail_avg > min_avg * 3.0 + 0.002 {
                let mut e = trough_end;
                let trough_ceil = (min_avg * 2.0).max(0.002);
                while e < end && self.frames[e + 1].rms <= trough_ceil {
                    e += 1;
                }
                e
            } else {
                end
            }
        } else {
            end
        };

        let span_ms: f64 = (start..=effective_end)
            .map(|i| self.frames[i].duration_ms)
            .sum();
        let target_lead_in = AUTO_LEAD_IN_MS.min(span_ms * 0.5);
        let mut lead_in = 0.0;
        let mut split_idx = effective_end;
        for idx in (start..=effective_end).rev() {
            split_idx = idx;
            lead_in += self.frames[idx].duration_ms;
            if lead_in >= target_lead_in {
                break;
            }
        }
        split_idx
    }
}

struct PendingDelaySplit {
    next_title: String,
    target_ms: f64,
    accumulated_ms: f64,
}

#[derive(Debug, Clone, Copy)]
enum PendingTitleAction {
    CancelFlicker,
    ReplaceFlicker,
    ForceCommitThenStartNew,
}

pub struct RadioRecorder {
    enabled: bool,
    settings: Option<RadioRecordSettings>,
    active_file: Option<ActiveRecFile>,
    auto_buf: Option<AutoSplitBuffer>,
    pending_delay: Option<PendingDelaySplit>,
    active_feed_id: Option<u64>,
    next_file_partial: bool,
    files_saved: u32,
    last_error: Option<String>,
}

impl Default for RadioRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl RadioRecorder {
    pub fn new() -> Self {
        Self {
            enabled: false,
            settings: None,
            active_file: None,
            auto_buf: None,
            pending_delay: None,
            active_feed_id: None,
            next_file_partial: false,
            files_saved: 0,
            last_error: None,
        }
    }

    pub fn start(&mut self, settings: RadioRecordSettings) {
        self.finish_current_file();
        self.settings = Some(settings);
        self.enabled = true;
        self.next_file_partial = false;
        self.files_saved = 0;
        self.last_error = None;
    }

    /// Registers a newly spawned radio feed ID. When switching stations while recording,
    /// immediately finalizes & renames the outgoing song with ` - partial` and flags the
    /// incoming song on the new station as ` - partial`, while ignoring any late trailing
    /// chunks from the superseded feed thread.
    pub fn begin_stream_feed(&mut self, feed_id: u64, is_station_switch: bool) {
        self.active_feed_id = Some(feed_id);
        if is_station_switch && self.enabled {
            self.finish_current_file_inner(false, true);
            self.next_file_partial = true;
        }
    }

    pub fn on_feed_audio_bytes(
        &mut self,
        feed_id: u64,
        bytes: &[u8],
        ext: &str,
        station_name: &str,
        station_genre: Option<&str>,
        now_playing: Option<&str>,
        bitrate_kbps: u32,
    ) {
        if let Some(expected) = self.active_feed_id {
            if expected != feed_id {
                return;
            }
        }
        self.on_audio_bytes(
            bytes,
            ext,
            station_name,
            station_genre,
            now_playing,
            bitrate_kbps,
        );
    }

    pub fn finish_feed(&mut self, feed_id: u64) {
        if let Some(expected) = self.active_feed_id {
            if expected != feed_id {
                return;
            }
        }
        self.finish_current_file();
    }

    pub fn update_settings(&mut self, settings: RadioRecordSettings) {
        let rotate_needed = self
            .settings
            .as_ref()
            .map(|old| old.output_dir != settings.output_dir || old.mode != settings.mode)
            .unwrap_or(false);
        let leaving_auto = self
            .settings
            .as_ref()
            .map(|old| {
                old.mode == RadioRecordMode::ByTrack
                    && old.split_mode == RadioSplitMode::Auto
                    && (settings.mode != RadioRecordMode::ByTrack
                        || settings.split_mode != RadioSplitMode::Auto)
            })
            .unwrap_or(false);
        let entering_auto = settings.mode == RadioRecordMode::ByTrack
            && settings.split_mode == RadioSplitMode::Auto;

        if let Some(delay) = &mut self.pending_delay {
            if let RadioSplitMode::DelaySecs(secs) = settings.split_mode {
                delay.target_ms = f64::from(secs) * 1000.0;
            }
        }

        if self.enabled && rotate_needed {
            self.settings = Some(settings);
            self.finish_current_file();
            return;
        }

        if self.enabled && leaving_auto {
            // Flush the rolling Auto pre-buffer cleanly before switching to DelaySecs/SingleFile
            let pending_title = self
                .auto_buf
                .as_ref()
                .and_then(|ab| ab.pending.as_ref().map(|p| p.next_title.clone()));
            if let Some(mut ab) = self.auto_buf.take() {
                let ext = ab.ext.clone();
                let can_split = matches!(ext.as_str(), "mp3" | "aac");
                let bytes = ab.flush_all();
                self.write_bytes_to_active(&bytes, &ext, can_split);
            }
            if let (Some(title), RadioSplitMode::DelaySecs(secs)) =
                (pending_title, settings.split_mode)
            {
                if settings.mode == RadioRecordMode::ByTrack {
                    self.pending_delay = Some(PendingDelaySplit {
                        next_title: title,
                        target_ms: f64::from(secs) * 1000.0,
                        accumulated_ms: 0.0,
                    });
                }
            }
        } else if self.enabled && entering_auto {
            // Transfer any in-flight Delay split target into the Auto buffer
            if let Some(delay) = self.pending_delay.take() {
                if let Some(cur) = &self.active_file {
                    let ext = cur.ext.clone();
                    if matches!(ext.as_str(), "mp3" | "aac") {
                        let ab = self
                            .auto_buf
                            .get_or_insert_with(|| AutoSplitBuffer::new(&ext, 128));
                        ab.begin_pending_split(delay.next_title);
                    }
                }
            }
        }

        self.settings = Some(settings);
    }

    pub fn stop(&mut self) {
        self.enabled = false;
        self.next_file_partial = false;
        self.finish_current_file_inner(true, false);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn status(&self) -> RadioRecordStatus {
        let buffered_bytes = self
            .auto_buf
            .as_ref()
            .map(|ab| ab.buffered_bytes() as u64)
            .unwrap_or(0);
        let pending_title = self
            .auto_buf
            .as_ref()
            .and_then(|ab| ab.pending.as_ref().map(|p| p.next_title.clone()))
            .or_else(|| self.pending_delay.as_ref().map(|p| p.next_title.clone()));
        RadioRecordStatus {
            active: self.enabled,
            current_file_name: self.active_file.as_ref().map(|f| f.file_name.clone()),
            current_bytes: self
                .active_file
                .as_ref()
                .map(|f| f.bytes_written)
                .unwrap_or(0)
                + buffered_bytes,
            files_saved: self.files_saved,
            file_started_at: self.active_file.as_ref().map(|f| f.started_at),
            pending_split_title: pending_title,
            last_error: self.last_error.clone(),
        }
    }

    pub fn on_audio_bytes(
        &mut self,
        bytes: &[u8],
        ext: &str,
        station_name: &str,
        station_genre: Option<&str>,
        now_playing: Option<&str>,
        bitrate_kbps: u32,
    ) {
        if !self.enabled || bytes.is_empty() {
            return;
        }
        let Some(settings) = self.settings.clone() else {
            return;
        };

        let clean_title = now_playing
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let can_split_codec = matches!(ext, "mp3" | "aac");
        let use_auto_window = can_split_codec
            && settings.mode == RadioRecordMode::ByTrack
            && settings.split_mode == RadioSplitMode::Auto;

        // Handle station/codec change or initial file creation immediately
        let station_or_codec_changed = self
            .active_file
            .as_ref()
            .map(|cur| cur.station_name != station_name || cur.ext != ext)
            .unwrap_or(false);
        if self.active_file.is_none() || station_or_codec_changed {
            if station_or_codec_changed {
                self.finish_current_file_inner(false, true);
                self.next_file_partial = true;
            } else {
                self.finish_current_file();
            }
            let incoming_partial = self.next_file_partial;
            self.next_file_partial = false;
            if let Err(err) = self.open_new_file(
                &settings,
                ext,
                station_name,
                station_genre.map(ToString::to_string),
                clean_title.clone(),
                incoming_partial,
            ) {
                self.last_error = Some(err);
                self.enabled = false;
                return;
            }
            if use_auto_window {
                let mut ab = AutoSplitBuffer::new(ext, bitrate_kbps);
                ab.ingest(bytes);
                let overflow = ab.drain_excess_pre_buffer();
                self.auto_buf = Some(ab);
                self.write_bytes_to_active(&overflow, ext, can_split_codec);
            } else {
                self.write_bytes_to_active(bytes, ext, can_split_codec);
            }
            return;
        }

        // SingleFile rotation by max minutes
        if can_split_codec && settings.mode == RadioRecordMode::SingleFile {
            if let Some(cur) = &self.active_file {
                if settings.max_mins > 0
                    && cur.started_at.elapsed()
                        >= Duration::from_secs(u64::from(settings.max_mins) * 60)
                {
                    self.finish_current_file();
                    if let Err(err) = self.open_new_file(
                        &settings,
                        ext,
                        station_name,
                        station_genre.map(ToString::to_string),
                        clean_title,
                        false,
                    ) {
                        self.last_error = Some(err);
                        self.enabled = false;
                        return;
                    }
                }
            }
            self.write_bytes_to_active(bytes, ext, can_split_codec);
            return;
        }

        // ByTrack — Bidirectional 40-second (`-20 s .. +20 s`) Auto silence/valley splitter
        if use_auto_window {
            if self.auto_buf.is_none() {
                self.auto_buf = Some(AutoSplitBuffer::new(ext, bitrate_kbps));
            }

            if let Some(new_t) = &clean_title {
                let pending_action = self
                    .auto_buf
                    .as_ref()
                    .and_then(|ab| ab.pending.as_ref())
                    .and_then(|p| {
                        if p.next_title == *new_t {
                            None
                        } else if p.post_ms < 2_500.0 {
                            let cur_active_title = self
                                .active_file
                                .as_ref()
                                .and_then(|c| c.track_title.as_deref());
                            if cur_active_title == Some(new_t.as_str()) {
                                Some(PendingTitleAction::CancelFlicker)
                            } else {
                                Some(PendingTitleAction::ReplaceFlicker)
                            }
                        } else {
                            Some(PendingTitleAction::ForceCommitThenStartNew)
                        }
                    });

                match pending_action {
                    Some(PendingTitleAction::CancelFlicker) => {
                        if let Some(ab) = &mut self.auto_buf {
                            ab.pending = None;
                        }
                    }
                    Some(PendingTitleAction::ReplaceFlicker) => {
                        if let Some(ab) = &mut self.auto_buf {
                            let mark = ab.frames.len();
                            if let Some(p) = &mut ab.pending {
                                p.next_title = new_t.clone();
                                p.title_mark_idx = mark;
                                p.post_ms = 0.0;
                            }
                        }
                    }
                    Some(PendingTitleAction::ForceCommitThenStartNew) => {
                        self.commit_auto_split(&settings, ext, station_name, station_genre, false);
                        if !self.enabled {
                            return;
                        }
                    }
                    None => {}
                }

                let has_pending = self
                    .auto_buf
                    .as_ref()
                    .and_then(|ab| ab.pending.as_ref())
                    .is_some();
                let (cur_title_now, cur_bytes_now) = self
                    .active_file
                    .as_ref()
                    .map(|c| (c.track_title.as_deref(), c.bytes_written))
                    .unwrap_or((None, 0));

                if !has_pending && cur_title_now != Some(new_t.as_str()) {
                    let pre_bytes = self
                        .auto_buf
                        .as_ref()
                        .map(|ab| ab.buffered_bytes() as u64)
                        .unwrap_or(0);
                    let is_untitled_opening_stub =
                        cur_title_now.is_none() && (cur_bytes_now + pre_bytes) < 64 * 1024;
                    if is_untitled_opening_stub {
                        // Replace brief pre-metadata opening file while keeping buffered frames
                        // and carrying over any `partial` flag from a station switch!
                        let carry_partial = self
                            .active_file
                            .as_ref()
                            .map(|c| c.is_partial)
                            .unwrap_or(false);
                        self.finish_current_file_only(false, false);
                        if let Err(err) = self.open_new_file(
                            &settings,
                            ext,
                            station_name,
                            station_genre.map(ToString::to_string),
                            Some(new_t.clone()),
                            carry_partial,
                        ) {
                            self.last_error = Some(err);
                            self.enabled = false;
                            return;
                        }
                    } else if let Some(ab) = &mut self.auto_buf {
                        ab.begin_pending_split(new_t.clone());
                    }
                }
            }

            if let Some(ab) = &mut self.auto_buf {
                ab.ingest(bytes);
            }

            let split_ready = self
                .auto_buf
                .as_ref()
                .map(|ab| ab.is_split_ready())
                .unwrap_or(false);
            if split_ready {
                self.commit_auto_split(&settings, ext, station_name, station_genre, false);
            } else if let Some(overflow) =
                self.auto_buf.as_mut().map(|ab| ab.drain_excess_pre_buffer())
            {
                if !overflow.is_empty() {
                    self.write_bytes_to_active(&overflow, ext, can_split_codec);
                }
            }
            return;
        }

        // ByTrack — Immediate (0 s) or fixed audio-time delay (+N s)
        if can_split_codec && settings.mode == RadioRecordMode::ByTrack {
            if let Some(new_t) = &clean_title {
                if let Some(delay) = &mut self.pending_delay {
                    if delay.next_title != *new_t {
                        if delay.accumulated_ms < 2_500.0 {
                            delay.next_title = new_t.clone();
                            delay.accumulated_ms = 0.0;
                        } else {
                            self.force_commit_pending_delay(
                                &settings,
                                ext,
                                station_name,
                                station_genre,
                            );
                            if !self.enabled {
                                return;
                            }
                        }
                    }
                }

                let (cur_title_now, cur_bytes_now) = self
                    .active_file
                    .as_ref()
                    .map(|c| (c.track_title.as_deref(), c.bytes_written))
                    .unwrap_or((None, 0));
                if self.pending_delay.is_none() && cur_title_now != Some(new_t.as_str()) {
                    let is_untitled_opening_stub =
                        cur_title_now.is_none() && cur_bytes_now < 64 * 1024;
                    if is_untitled_opening_stub
                        || matches!(settings.split_mode, RadioSplitMode::DelaySecs(0))
                    {
                        let carry_partial = is_untitled_opening_stub
                            && self
                                .active_file
                                .as_ref()
                                .map(|c| c.is_partial)
                                .unwrap_or(false);
                        self.finish_current_file();
                        if let Err(err) = self.open_new_file(
                            &settings,
                            ext,
                            station_name,
                            station_genre.map(ToString::to_string),
                            Some(new_t.clone()),
                            carry_partial,
                        ) {
                            self.last_error = Some(err);
                            self.enabled = false;
                            return;
                        }
                    } else if let RadioSplitMode::DelaySecs(secs) = settings.split_mode {
                        self.pending_delay = Some(PendingDelaySplit {
                            next_title: new_t.clone(),
                            target_ms: f64::from(secs) * 1000.0,
                            accumulated_ms: 0.0,
                        });
                    }
                }
            }

            if let Some(mut delay) = self.pending_delay.take() {
                let chunk_ms = estimate_chunk_duration_ms(bytes, ext, bitrate_kbps);
                if delay.accumulated_ms + chunk_ms >= delay.target_ms {
                    let remain_ms = (delay.target_ms - delay.accumulated_ms).max(0.0);
                    let split_off =
                        find_frame_split_offset_for_ms(bytes, ext, remain_ms, bitrate_kbps);
                    if split_off > 0 {
                        self.write_bytes_to_active(&bytes[..split_off], ext, can_split_codec);
                    }
                    self.finish_current_file_only(false, false);
                    if let Err(err) = self.open_new_file(
                        &settings,
                        ext,
                        station_name,
                        station_genre.map(ToString::to_string),
                        Some(delay.next_title),
                        false,
                    ) {
                        self.last_error = Some(err);
                        self.enabled = false;
                        return;
                    }
                    if split_off < bytes.len() {
                        self.write_bytes_to_active(&bytes[split_off..], ext, can_split_codec);
                    }
                } else {
                    delay.accumulated_ms += chunk_ms;
                    self.pending_delay = Some(delay);
                    self.write_bytes_to_active(bytes, ext, can_split_codec);
                }
                return;
            }
        }

        self.write_bytes_to_active(bytes, ext, can_split_codec);
    }

    fn commit_auto_split(
        &mut self,
        settings: &RadioRecordSettings,
        ext: &str,
        station_name: &str,
        station_genre: Option<&str>,
        sync_tag: bool,
    ) {
        let can_split_codec = matches!(ext, "mp3" | "aac");
        let Some((next_title, old_bytes)) =
            self.auto_buf.as_mut().and_then(|ab| ab.take_split_bytes())
        else {
            return;
        };
        if !old_bytes.is_empty() {
            self.write_bytes_to_active(&old_bytes, ext, can_split_codec);
        }
        self.finish_current_file_only(sync_tag, false);
        if let Err(err) = self.open_new_file(
            settings,
            ext,
            station_name,
            station_genre.map(ToString::to_string),
            Some(next_title),
            false,
        ) {
            self.last_error = Some(err);
            self.enabled = false;
            return;
        }
        // If >20 s of the new track is already buffered (e.g. split landed in the pre-window
        // because the title arrived late), spill the oldest excess to the new file right away.
        if let Some(overflow) = self.auto_buf.as_mut().map(|ab| ab.drain_excess_pre_buffer()) {
            if !overflow.is_empty() {
                self.write_bytes_to_active(&overflow, ext, can_split_codec);
            }
        }
    }

    fn force_commit_pending_delay(
        &mut self,
        settings: &RadioRecordSettings,
        ext: &str,
        station_name: &str,
        station_genre: Option<&str>,
    ) {
        let Some(delay) = self.pending_delay.take() else {
            return;
        };
        self.finish_current_file_only(false, false);
        if let Err(err) = self.open_new_file(
            settings,
            ext,
            station_name,
            station_genre.map(ToString::to_string),
            Some(delay.next_title),
            false,
        ) {
            self.last_error = Some(err);
            self.enabled = false;
        }
    }

    fn write_bytes_to_active(&mut self, bytes: &[u8], ext: &str, can_split_codec: bool) {
        if bytes.is_empty() {
            return;
        }
        if let Some(cur) = &mut self.active_file {
            let slice = if !cur.synced && can_split_codec {
                if let Some(offset) = find_audio_frame_sync(bytes, ext) {
                    cur.synced = true;
                    &bytes[offset..]
                } else {
                    return;
                }
            } else {
                cur.synced = true;
                bytes
            };

            if slice.is_empty() {
                return;
            }
            match cur.writer.write_all(slice) {
                Ok(()) => {
                    cur.bytes_written += slice.len() as u64;
                }
                Err(e) => {
                    self.last_error = Some(format!("REC write error: {e}"));
                    self.enabled = false;
                    self.finish_current_file();
                }
            }
        }
    }

    fn open_new_file(
        &mut self,
        settings: &RadioRecordSettings,
        ext: &str,
        station_name: &str,
        station_genre: Option<String>,
        track_title: Option<String>,
        is_partial: bool,
    ) -> Result<(), String> {
        if let Err(e) = std::fs::create_dir_all(&settings.output_dir) {
            return Err(format!("Cannot create recording folder: {e}"));
        }
        let safe_station = sanitize_filename_component(station_name, "Radio", 64);
        let can_split_codec = matches!(ext, "mp3" | "aac");
        let is_by_track = can_split_codec && settings.mode == RadioRecordMode::ByTrack;
        let partial_suffix = if is_by_track && is_partial {
            " - partial"
        } else {
            ""
        };
        let base_name = if is_by_track {
            if let Some(title) = &track_title {
                let safe_title = sanitize_filename_component(title, "Track", 96);
                format!("{safe_station} - {safe_title}{partial_suffix}")
            } else {
                format!("{safe_station} - {}{partial_suffix}", format_local_timestamp())
            }
        } else {
            format!("{safe_station} - {}", format_local_timestamp())
        };

        let path = unique_output_path(&settings.output_dir, &base_name, ext);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("recording.mp3")
            .to_string();

        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .map_err(|e| format!("Cannot create recording file: {e}"))?;

        self.active_file = Some(ActiveRecFile {
            path,
            file_name,
            writer: BufWriter::with_capacity(32 * 1024, file),
            bytes_written: 0,
            started_at: Instant::now(),
            station_name: station_name.to_string(),
            station_genre,
            track_title,
            ext: ext.to_string(),
            synced: !can_split_codec,
            is_by_track,
            is_partial: is_by_track && is_partial,
        });
        self.last_error = None;
        Ok(())
    }

    pub fn finish_current_file(&mut self) {
        self.finish_current_file_inner(false, false);
    }

    fn finish_current_file_inner(&mut self, sync_tag: bool, mark_partial: bool) {
        self.pending_delay = None;
        if let Some(mut ab) = self.auto_buf.take() {
            let ext = ab.ext.clone();
            let can_split_codec = matches!(ext.as_str(), "mp3" | "aac");
            let can_commit_pending = ab.pending.is_some()
                && ab.preview_pending_tail_bytes() >= 4096
                && self.settings.is_some()
                && self.active_file.is_some();

            if can_commit_pending {
                let settings = self.settings.clone().unwrap();
                let (station_name, station_genre) = self
                    .active_file
                    .as_ref()
                    .map(|cur| (cur.station_name.clone(), cur.station_genre.clone()))
                    .unwrap();
                if let Some((next_title, old_bytes)) = ab.take_split_bytes() {
                    if !old_bytes.is_empty() {
                        self.write_bytes_to_active(&old_bytes, &ext, can_split_codec);
                    }
                    // The previous track finished cleanly at the split; only the interrupted tail is partial.
                    self.finish_current_file_only(sync_tag, false);
                    let new_bytes = ab.flush_all();
                    if self
                        .open_new_file(
                            &settings,
                            &ext,
                            &station_name,
                            station_genre,
                            Some(next_title),
                            mark_partial,
                        )
                        .is_ok()
                    {
                        self.write_bytes_to_active(&new_bytes, &ext, can_split_codec);
                    }
                }
            } else {
                let all_bytes = ab.flush_all();
                self.write_bytes_to_active(&all_bytes, &ext, can_split_codec);
            }
        }
        self.finish_current_file_only(sync_tag, mark_partial);
    }

    fn finish_current_file_only(&mut self, sync_tag: bool, mark_partial: bool) {
        let Some(mut cur) = self.active_file.take() else {
            return;
        };
        let _ = cur.writer.flush();
        drop(cur.writer);

        // Clean up tiny pre-title slivers (< 4 KB) so we never leave empty stub files behind
        if cur.bytes_written < 4096 {
            let _ = std::fs::remove_file(&cur.path);
            return;
        }

        let final_path = if mark_partial && cur.is_by_track && !cur.is_partial {
            rename_file_as_partial(&cur.path, &cur.ext)
        } else {
            cur.path
        };

        self.files_saved += 1;

        if cur.ext == "mp3" {
            let station = cur.station_name;
            let genre = cur.station_genre;
            let title = cur.track_title;
            let embed_art = self
                .settings
                .as_ref()
                .map(|s| s.embed_artwork)
                .unwrap_or(false);
            if sync_tag {
                let art = if embed_art {
                    title.as_deref().and_then(cached_track_artwork_only)
                } else {
                    None
                };
                let _ = tag_recorded_mp3(
                    &final_path,
                    &station,
                    genre.as_deref(),
                    title.as_deref(),
                    art.as_ref(),
                );
            } else {
                std::thread::spawn(move || {
                    let art = if embed_art {
                        title.as_deref().and_then(fetch_live_track_artwork)
                    } else {
                        None
                    };
                    let _ = tag_recorded_mp3(
                        &final_path,
                        &station,
                        genre.as_deref(),
                        title.as_deref(),
                        art.as_ref(),
                    );
                });
            }
        }
    }
}

fn rename_file_as_partial(path: &Path, ext: &str) -> PathBuf {
    let Some(parent) = path.parent() else {
        return path.to_path_buf();
    };
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return path.to_path_buf();
    };
    if stem.ends_with(" - partial") {
        return path.to_path_buf();
    }
    let new_base = format!("{stem} - partial");
    let target = unique_output_path(parent, &new_base, ext);
    if std::fs::rename(path, &target).is_ok() {
        target
    } else {
        path.to_path_buf()
    }
}

#[derive(Debug, Clone, Copy)]
struct ParsedAudioFrame {
    start: usize,
    len: usize,
    payload_offset: usize,
    duration_ms: f64,
    sample_rate: u32,
    aac_asc: [u8; 2],
}

/// Scans `buf[from..]` for the next valid MP3 or ADTS AAC audio frame header and computes its
/// exact byte length and audio duration.
fn parse_next_audio_frame(buf: &[u8], from: usize, ext: &str) -> Option<ParsedAudioFrame> {
    if ext == "aac" {
        parse_next_adts_frame(buf, from)
    } else {
        parse_next_mp3_frame(buf, from)
    }
}

fn parse_next_mp3_frame(buf: &[u8], from: usize) -> Option<ParsedAudioFrame> {
    const MP1_L1_BR: [u32; 15] = [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448];
    const MP1_L2_BR: [u32; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384];
    const MP1_L3_BR: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
    const MP2_L1_BR: [u32; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256];
    const MP2_L23_BR: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    const SR_MPEG1: [u32; 3] = [44100, 48000, 32000];
    const SR_MPEG2: [u32; 3] = [22050, 24000, 16000];
    const SR_MPEG25: [u32; 3] = [11025, 12000, 8000];

    if buf.len() < from + 4 {
        return None;
    }
    let mut i = from;
    while i + 4 <= buf.len() {
        if buf[i] != 0xFF {
            i += 1;
            continue;
        }
        let b1 = buf[i + 1];
        if (b1 & 0xE0) != 0xE0 {
            i += 1;
            continue;
        }
        let ver = (b1 >> 3) & 0x03;
        let layer = (b1 >> 1) & 0x03;
        let b2 = buf[i + 2];
        let br_idx = ((b2 >> 4) & 0x0F) as usize;
        let sr_idx = ((b2 >> 2) & 0x03) as usize;
        let pad = ((b2 >> 1) & 0x01) as usize;

        if ver == 1 || layer == 0 || br_idx == 0 || br_idx == 15 || sr_idx == 3 {
            i += 1;
            continue;
        }

        let bitrate_kbps = match (ver, layer) {
            (3, 3) => MP1_L1_BR[br_idx],
            (3, 2) => MP1_L2_BR[br_idx],
            (3, 1) => MP1_L3_BR[br_idx],
            (_, 3) => MP2_L1_BR[br_idx],
            _ => MP2_L23_BR[br_idx],
        };
        let sample_rate = match ver {
            3 => SR_MPEG1[sr_idx],
            2 => SR_MPEG2[sr_idx],
            _ => SR_MPEG25[sr_idx],
        };
        let samples_per_frame: u32 = match (ver, layer) {
            (_, 3) => 384,
            (3, _) => 1152,
            (_, 2) => 1152,
            _ => 576,
        };
        let bitrate_bps = bitrate_kbps as usize * 1000;
        let frame_len = match (ver, layer) {
            (_, 3) => (12 * bitrate_bps / sample_rate as usize + pad) * 4,
            (3, _) | (_, 2) => 144 * bitrate_bps / sample_rate as usize + pad,
            _ => 72 * bitrate_bps / sample_rate as usize + pad,
        };
        if frame_len < 16 || frame_len > 4096 {
            i += 1;
            continue;
        }
        // Confirm next sync when enough bytes are present to reject false sync hits inside audio payload
        if i + frame_len + 2 <= buf.len() {
            let n0 = buf[i + frame_len];
            let n1 = buf[i + frame_len + 1];
            if n0 != 0xFF || (n1 & 0xE0) != 0xE0 || (n1 & 0x18) == 0x08 || (n1 & 0x06) == 0x00 {
                i += 1;
                continue;
            }
        }

        let duration_ms = f64::from(samples_per_frame) * 1000.0 / f64::from(sample_rate);
        return Some(ParsedAudioFrame {
            start: i,
            len: frame_len,
            payload_offset: 0,
            duration_ms,
            sample_rate,
            aac_asc: [0, 0],
        });
    }
    None
}

fn parse_next_adts_frame(buf: &[u8], from: usize) -> Option<ParsedAudioFrame> {
    const ADTS_SR: [u32; 13] = [
        96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
    ];
    if buf.len() < from + 7 {
        return None;
    }
    let mut i = from;
    while i + 7 <= buf.len() {
        if buf[i] != 0xFF || (buf[i + 1] & 0xF6) != 0xF0 {
            i += 1;
            continue;
        }
        let header_len = if (buf[i + 1] & 0x01) == 0 { 9 } else { 7 };
        let b2 = buf[i + 2];
        let b3 = buf[i + 3];
        let b4 = buf[i + 4];
        let b5 = buf[i + 5];
        let sr_idx = ((b2 >> 2) & 0x0F) as usize;
        if sr_idx >= ADTS_SR.len() {
            i += 1;
            continue;
        }
        let frame_len = (((b3 & 0x03) as usize) << 11)
            | ((b4 as usize) << 3)
            | (((b5 >> 5) & 0x07) as usize);
        if frame_len < header_len || frame_len > 8192 {
            i += 1;
            continue;
        }
        if i + frame_len + 2 <= buf.len() {
            if buf[i + frame_len] != 0xFF || (buf[i + frame_len + 1] & 0xF6) != 0xF0 {
                i += 1;
                continue;
            }
        }
        let sample_rate = ADTS_SR[sr_idx];
        let obj_type = ((b2 >> 6) & 0x03) + 1;
        let ch_cfg = ((b2 & 0x01) << 2) | ((b3 >> 6) & 0x03);
        let asc0 = (obj_type << 3) | ((sr_idx as u8) >> 1);
        let asc1 = (((sr_idx as u8) & 0x01) << 7) | (ch_cfg << 3);
        let num_blocks = ((buf[i + 6] & 0x03) as u32) + 1;
        let duration_ms = f64::from(1024 * num_blocks) * 1000.0 / f64::from(sample_rate);
        return Some(ParsedAudioFrame {
            start: i,
            len: frame_len,
            payload_offset: header_len,
            duration_ms,
            sample_rate,
            aac_asc: [asc0, asc1],
        });
    }
    None
}

/// Measures the exact audio duration (ms) of a compressed chunk using frame headers,
/// falling back to stream bitrate estimation when no complete frames fit in the chunk.
pub fn estimate_chunk_duration_ms(bytes: &[u8], ext: &str, bitrate_kbps: u32) -> f64 {
    if bytes.is_empty() {
        return 0.0;
    }
    let mut pos = 0usize;
    let mut total_ms = 0.0;
    let mut covered_bytes = 0usize;
    while pos < bytes.len() {
        let Some(frame) = parse_next_audio_frame(bytes, pos, ext) else {
            break;
        };
        if frame.start + frame.len > bytes.len() {
            break;
        }
        total_ms += frame.duration_ms;
        covered_bytes += frame.len;
        pos = frame.start + frame.len;
    }
    if covered_bytes > 0 {
        let uncovered = bytes.len().saturating_sub(covered_bytes);
        if uncovered > 0 {
            let ms_per_byte = total_ms / covered_bytes as f64;
            total_ms += uncovered as f64 * ms_per_byte;
        }
        total_ms
    } else {
        let br = bitrate_kbps.max(64) as f64;
        (bytes.len() as f64 * 8.0) / br
    }
}

/// Returns the nearest clean audio frame start offset in `bytes` corresponding to `target_ms`.
fn find_frame_split_offset_for_ms(
    bytes: &[u8],
    ext: &str,
    target_ms: f64,
    bitrate_kbps: u32,
) -> usize {
    if target_ms <= 0.0 || bytes.is_empty() {
        return 0;
    }
    let mut pos = 0usize;
    let mut accum_ms = 0.0;
    while pos < bytes.len() {
        let Some(frame) = parse_next_audio_frame(bytes, pos, ext) else {
            break;
        };
        if accum_ms >= target_ms {
            return frame.start;
        }
        if frame.start + frame.len > bytes.len() {
            return frame.start;
        }
        accum_ms += frame.duration_ms;
        pos = frame.start + frame.len;
    }
    if accum_ms > 0.0 {
        return pos.min(bytes.len());
    }
    let br = bitrate_kbps.max(64) as f64;
    let approx = ((target_ms * br) / 8.0).round() as usize;
    approx.min(bytes.len())
}

pub fn sanitize_filename_component(raw: &str, fallback: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_chars));
    let mut prev_space = false;
    for ch in raw.trim().chars() {
        let bad = matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            || (ch as u32) < 0x20;
        let mapped = if bad { ' ' } else { ch };
        if mapped.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(mapped);
            prev_space = false;
        }
        if out.chars().count() >= max_chars {
            break;
        }
    }
    let cleaned = out.trim().trim_matches('.').trim();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned.to_string()
    }
}

pub fn unique_output_path(dir: &Path, base_name: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{base_name}.{ext}"));
    if !first.exists() {
        return first;
    }
    for n in 2..10_000u32 {
        let cand = dir.join(format!("{base_name} ({n}).{ext}"));
        if !cand.exists() {
            return cand;
        }
    }
    dir.join(format!("{base_name}_{}.{ext}", format_local_timestamp()))
}

pub fn split_artist_title(raw: &str) -> (Option<String>, String) {
    let trimmed = raw.trim();
    if let Some((artist, title)) = trimmed.split_once(" - ") {
        let a = artist.trim();
        let t = title.trim();
        if !a.is_empty() && !t.is_empty() {
            return (Some(a.to_string()), t.to_string());
        }
    }
    (None, trimmed.to_string())
}

// ============================================================================
// Live Radio Cover Art Lookup (iTunes + Deezer, Zero API Key) & Shared Cache
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioArtwork {
    pub bytes: Vec<u8>,
    pub mime_is_png: bool,
}

const MAX_ARTWORK_CACHE_ENTRIES: usize = 64;
const MAX_ARTWORK_DOWNLOAD_BYTES: u64 = 1536 * 1024;

static RADIO_ARTWORK_CACHE: Mutex<Option<VecDeque<(String, Option<RadioArtwork>)>>> =
    Mutex::new(None);

fn artwork_cache_get(key: &str) -> Option<Option<RadioArtwork>> {
    let guard = RADIO_ARTWORK_CACHE.lock().ok()?;
    let queue = guard.as_ref()?;
    queue.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

fn artwork_cache_put(key: String, value: Option<RadioArtwork>) {
    let Ok(mut guard) = RADIO_ARTWORK_CACHE.lock() else {
        return;
    };
    let queue = guard.get_or_insert_with(|| VecDeque::with_capacity(MAX_ARTWORK_CACHE_ENTRIES));
    if let Some(pos) = queue.iter().position(|(k, _)| k == &key) {
        queue.remove(pos);
    }
    if queue.len() >= MAX_ARTWORK_CACHE_ENTRIES {
        queue.pop_front();
    }
    queue.push_back((key, value));
}

/// Normalizes a live ICY `StreamTitle` for artwork lookup/caching.
/// Returns `None` for non-song strings (station URLs, commercials, overly short text).
pub fn normalize_artwork_track_key(raw_title: &str) -> Option<String> {
    let cleaned = clean_radio_browser_text(raw_title);
    if cleaned.len() < 4 {
        return None;
    }
    let lower = cleaned.to_ascii_lowercase();
    if lower.contains("http://")
        || lower.contains("https://")
        || lower.contains("www.")
        || lower.starts_with("commercial")
        || lower.starts_with("advert")
        || lower == "unknown"
        || lower == "live"
    {
        return None;
    }
    Some(format!("track:{lower}"))
}

/// Non-blocking RAM-cache lookup used during synchronous shutdown tagging so exit stays instant.
pub fn cached_track_artwork_only(raw_title: &str) -> Option<RadioArtwork> {
    let key = normalize_artwork_track_key(raw_title)?;
    artwork_cache_get(&key).flatten()
}

fn detect_image_mime_is_png(bytes: &[u8]) -> Option<bool> {
    if bytes.len() >= 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        Some(true)
    } else if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        Some(false)
    } else {
        None
    }
}

fn download_validated_artwork(agent: &ureq::Agent, url: &str) -> Option<RadioArtwork> {
    let u = url.trim();
    if !(u.starts_with("https://") || u.starts_with("http://")) {
        return None;
    }
    let resp = agent.get(u).call().ok()?;
    let mut bytes = Vec::new();
    resp.into_body()
        .into_reader()
        .take(MAX_ARTWORK_DOWNLOAD_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    let mime_is_png = detect_image_mime_is_png(&bytes)?;
    Some(RadioArtwork { bytes, mime_is_png })
}

fn artwork_query_tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 3)
        .map(ToString::to_string)
        .collect()
}

fn candidate_matches_query(query_tokens: &[String], artist: &str, track: &str) -> bool {
    if query_tokens.is_empty() {
        return true;
    }
    let hay = format!("{} {}", artist.to_lowercase(), track.to_lowercase());
    let matched = query_tokens.iter().filter(|t| hay.contains(t.as_str())).count();
    let required = if query_tokens.len() <= 2 { 1 } else { 2 };
    matched >= required
}

#[derive(Debug, Deserialize)]
struct ItunesSearchResp {
    #[serde(default)]
    results: Vec<ItunesTrackItem>,
}

#[derive(Debug, Deserialize)]
struct ItunesTrackItem {
    #[serde(default, rename = "artistName")]
    artist_name: String,
    #[serde(default, rename = "trackName")]
    track_name: String,
    #[serde(default, rename = "artworkUrl100")]
    artwork_url_100: String,
}

fn parse_itunes_artwork_url(body: &str, query_tokens: &[String]) -> Option<String> {
    let parsed: ItunesSearchResp = serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()?;
    for item in parsed.results {
        if item.artwork_url_100.trim().is_empty() {
            continue;
        }
        if candidate_matches_query(query_tokens, &item.artist_name, &item.track_name) {
            let upgraded = item
                .artwork_url_100
                .trim()
                .replace("100x100bb", "600x600bb")
                .replace("100x100", "600x600");
            return Some(upgraded);
        }
    }
    None
}

#[derive(Debug, Deserialize)]
struct DeezerSearchResp {
    #[serde(default)]
    data: Vec<DeezerTrackItem>,
}

#[derive(Debug, Deserialize)]
struct DeezerTrackItem {
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: DeezerArtistItem,
    #[serde(default)]
    album: DeezerAlbumItem,
}

#[derive(Debug, Default, Deserialize)]
struct DeezerArtistItem {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Default, Deserialize)]
struct DeezerAlbumItem {
    #[serde(default)]
    cover_big: String,
    #[serde(default)]
    cover_medium: String,
}

fn parse_deezer_artwork_url(body: &str, query_tokens: &[String]) -> Option<String> {
    let parsed: DeezerSearchResp = serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()?;
    for item in parsed.data {
        let cover = if !item.album.cover_big.trim().is_empty() {
            item.album.cover_big.trim()
        } else {
            item.album.cover_medium.trim()
        };
        if cover.is_empty() {
            continue;
        }
        if candidate_matches_query(query_tokens, &item.artist.name, &item.title) {
            return Some(cover.to_string());
        }
    }
    None
}

/// Fetches album artwork (JPEG/PNG) for a live radio track title (`Artist - Title`) using
/// zero-API-key public endpoints (iTunes Search API -> Deezer Public API) with a 64-entry RAM cache.
pub fn fetch_live_track_artwork(raw_title: &str) -> Option<RadioArtwork> {
    let cache_key = normalize_artwork_track_key(raw_title)?;
    if let Some(hit) = artwork_cache_get(&cache_key) {
        return hit;
    }

    let (artist_opt, title) = split_artist_title(raw_title);
    let search_term = match &artist_opt {
        Some(a) => format!("{a} {title}"),
        None => title.clone(),
    };
    let clean_term = clean_radio_browser_text(&search_term);
    if clean_term.len() < 4 {
        artwork_cache_put(cache_key, None);
        return None;
    }
    let tokens = artwork_query_tokens(&clean_term);
    let encoded = url_encode_component(&clean_term);
    let agent = http_agent();

    // 1. iTunes Search API (fast, reliable, crisp 600x600 JPEG artwork, zero API key)
    let itunes_url =
        format!("https://itunes.apple.com/search?term={encoded}&media=music&entity=song&limit=4");
    let mut found_art = None;
    if let Ok(resp) = agent.get(&itunes_url).call() {
        let mut body = String::new();
        if resp
            .into_body()
            .into_reader()
            .take(256 * 1024)
            .read_to_string(&mut body)
            .is_ok()
        {
            if let Some(img_url) = parse_itunes_artwork_url(&body, &tokens) {
                found_art = download_validated_artwork(&agent, &img_url);
            }
        }
    }

    // 2. Fallback: Deezer Public Search API (zero API key)
    if found_art.is_none() {
        let deezer_url = format!("https://api.deezer.com/search?q={encoded}&limit=4");
        if let Ok(resp) = agent.get(&deezer_url).call() {
            let mut body = String::new();
            if resp
                .into_body()
                .into_reader()
                .take(256 * 1024)
                .read_to_string(&mut body)
                .is_ok()
            {
                if let Some(img_url) = parse_deezer_artwork_url(&body, &tokens) {
                    found_art = download_validated_artwork(&agent, &img_url);
                }
            }
        }
    }

    artwork_cache_put(cache_key, found_art.clone());
    found_art
}

/// Fetches and caches a direct image URL (such as a RadioBrowser station favicon) for UI display.
pub fn fetch_artwork_url(url: &str) -> Option<RadioArtwork> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return None;
    }
    let cache_key = format!("url:{trimmed}");
    if let Some(hit) = artwork_cache_get(&cache_key) {
        return hit;
    }
    let agent = http_agent();
    let art = download_validated_artwork(&agent, trimmed);
    artwork_cache_put(cache_key, art.clone());
    art
}

// ============================================================================
// Online Lyrics Lookup via LRCLIB (lrclib.net, Open-Source, Zero API Key)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedLyrics {
    pub artist: String,
    pub title: String,
    pub plain_lyrics: Option<String>,
    pub synced_lyrics_lrc: Option<String>,
    pub instrumental: bool,
}

impl FetchedLyrics {
    pub fn best_plain_text(&self) -> Option<String> {
        if let Some(p) = self.plain_lyrics.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(p.to_string());
        }
        let lrc = self.synced_lyrics_lrc.as_deref()?;
        let lines: Vec<String> = lrc
            .lines()
            .map(|line| {
                let mut rest = line.trim();
                while let Some(after_open) = rest.strip_prefix('[') {
                    if let Some((_, after_close)) = after_open.split_once(']') {
                        rest = after_close.trim_start();
                    } else {
                        break;
                    }
                }
                rest.to_string()
            })
            .collect();
        let joined = lines.join("\n").trim().to_string();
        if joined.is_empty() {
            None
        } else {
            Some(joined)
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawLrclibItem {
    #[serde(default, rename = "artistName")]
    artist_name: String,
    #[serde(default, rename = "trackName")]
    track_name: String,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    instrumental: bool,
    #[serde(default, rename = "plainLyrics")]
    plain_lyrics: Option<String>,
    #[serde(default, rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
}

const MAX_LYRICS_CACHE_ENTRIES: usize = 32;
static LRCLIB_CACHE: Mutex<Option<VecDeque<(String, Option<FetchedLyrics>)>>> = Mutex::new(None);

fn lrclib_cache_get(key: &str) -> Option<Option<FetchedLyrics>> {
    let guard = LRCLIB_CACHE.lock().ok()?;
    let queue = guard.as_ref()?;
    queue.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

fn lrclib_cache_put(key: String, value: Option<FetchedLyrics>) {
    let Ok(mut guard) = LRCLIB_CACHE.lock() else {
        return;
    };
    let queue = guard.get_or_insert_with(|| VecDeque::with_capacity(MAX_LYRICS_CACHE_ENTRIES));
    if let Some(pos) = queue.iter().position(|(k, _)| k == &key) {
        queue.remove(pos);
    }
    if queue.len() >= MAX_LYRICS_CACHE_ENTRIES {
        queue.pop_front();
    }
    queue.push_back((key, value));
}

fn raw_lrclib_to_fetched(item: RawLrclibItem) -> Option<FetchedLyrics> {
    let plain = item
        .plain_lyrics
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let synced = item
        .synced_lyrics
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if !item.instrumental && plain.is_none() && synced.is_none() {
        return None;
    }
    Some(FetchedLyrics {
        artist: item.artist_name.trim().to_string(),
        title: item.track_name.trim().to_string(),
        plain_lyrics: plain,
        synced_lyrics_lrc: synced,
        instrumental: item.instrumental,
    })
}

fn parse_lrclib_get_json(body: &str) -> Option<FetchedLyrics> {
    let item: RawLrclibItem = serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()?;
    raw_lrclib_to_fetched(item)
}

fn parse_lrclib_search_json(
    body: &str,
    query_tokens: &[String],
    target_duration_secs: Option<u32>,
) -> Option<FetchedLyrics> {
    let items: Vec<RawLrclibItem> =
        serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()?;

    let mut best: Option<(i64, FetchedLyrics)> = None;
    for item in items {
        if !candidate_matches_query(query_tokens, &item.artist_name, &item.track_name) {
            continue;
        }
        let dur = item.duration;
        let Some(fetched) = raw_lrclib_to_fetched(item) else {
            continue;
        };
        let mut score: i64 = 0;
        if fetched.synced_lyrics_lrc.is_some() {
            score += 1000;
        } else if fetched.plain_lyrics.is_some() {
            score += 500;
        }
        if let (Some(want), Some(actual)) = (target_duration_secs, dur) {
            let diff = (want as f64 - actual).abs();
            score -= (diff.min(60.0) * 10.0) as i64;
        }
        if best.as_ref().map(|(bs, _)| score > *bs).unwrap_or(true) {
            best = Some((score, fetched));
        }
    }
    best.map(|(_, f)| f)
}

/// Fetches synced (`.lrc`) or plain lyrics from open-source LRCLIB (`https://lrclib.net`)
/// with zero API key and a 32-entry RAM cache.
pub fn fetch_lrclib_lyrics(
    artist: Option<&str>,
    title: &str,
    duration_secs: Option<u32>,
) -> Result<Option<FetchedLyrics>, String> {
    let clean_title = clean_radio_browser_text(title);
    let clean_artist = artist
        .map(clean_radio_browser_text)
        .filter(|s| !s.is_empty());
    if clean_title.len() < 2 {
        return Ok(None);
    }

    let cache_key = format!(
        "{}|{}",
        clean_artist.as_deref().unwrap_or("").to_lowercase(),
        clean_title.to_lowercase()
    );
    if let Some(hit) = lrclib_cache_get(&cache_key) {
        return Ok(hit);
    }

    let agent = http_agent();
    let mut result: Option<FetchedLyrics> = None;

    // 1. Exact lookup when both artist and title are available
    if let Some(art) = clean_artist.as_deref() {
        let mut url = format!(
            "https://lrclib.net/api/get?artist_name={}&track_name={}",
            url_encode_component(art),
            url_encode_component(&clean_title)
        );
        if let Some(d) = duration_secs.filter(|&d| d > 0) {
            url.push_str(&format!("&duration={d}"));
        }
        if let Ok(resp) = agent.get(&url).call() {
            let mut body = String::new();
            if resp
                .into_body()
                .into_reader()
                .take(256 * 1024)
                .read_to_string(&mut body)
                .is_ok()
            {
                result = parse_lrclib_get_json(&body);
            }
        }
    }

    // 2. Fallback: fuzzy search on LRCLIB
    if result.is_none() {
        let q = match clean_artist.as_deref() {
            Some(art) => format!("{art} {clean_title}"),
            None => clean_title.clone(),
        };
        let tokens = artwork_query_tokens(&q);
        let url = format!("https://lrclib.net/api/search?q={}", url_encode_component(&q));
        let resp = agent
            .get(&url)
            .call()
            .map_err(|e| format!("LRCLIB lookup failed: {e}"))?;
        let mut body = String::new();
        resp.into_body()
            .into_reader()
            .take(512 * 1024)
            .read_to_string(&mut body)
            .map_err(|e| format!("LRCLIB read failed: {e}"))?;
        result = parse_lrclib_search_json(&body, &tokens, duration_secs);
    }

    lrclib_cache_put(cache_key, result.clone());
    Ok(result)
}

pub fn tag_recorded_mp3(
    path: &Path,
    station_name: &str,
    station_genre: Option<&str>,
    track_title: Option<&str>,
    artwork: Option<&RadioArtwork>,
) -> Result<(), String> {
    let mut tag = Tag::new(TagType::Id3v2);
    if let Some(raw_title) = track_title.map(str::trim).filter(|s| !s.is_empty()) {
        let (artist, title) = split_artist_title(raw_title);
        tag.set_title(title);
        if let Some(a) = artist {
            tag.set_artist(a);
        }
    } else if !station_name.trim().is_empty() {
        tag.set_title(station_name.trim().to_string());
    }
    if !station_name.trim().is_empty() {
        tag.set_album(station_name.trim().to_string());
    }
    if let Some(g) = station_genre.map(str::trim).filter(|s| !s.is_empty()) {
        tag.set_genre(g.to_string());
    }
    if let Ok(year) = format_local_timestamp()[..4].parse::<u16>() {
        tag.set_date(lofty::tag::items::Timestamp {
            year,
            ..Default::default()
        });
    }
    tag.set_comment("Recorded with NanoAmp".to_string());
    if let Some(art) = artwork {
        if !art.bytes.is_empty() {
            let mime = if art.mime_is_png {
                MimeType::Png
            } else {
                MimeType::Jpeg
            };
            let pic = Picture::unchecked(art.bytes.clone())
                .pic_type(PictureType::CoverFront)
                .mime_type(mime)
                .build();
            tag.push_picture(pic);
        }
    }
    tag.save_to_path(path, WriteOptions::default())
        .map_err(|e| e.to_string())
}

/// Finds the first valid MPEG (MP3) or ADTS (AAC) audio frame sync word in `buf`.
pub fn find_audio_frame_sync(buf: &[u8], ext: &str) -> Option<usize> {
    if buf.len() < 2 {
        return None;
    }
    for i in 0..buf.len() - 1 {
        if buf[i] != 0xFF {
            continue;
        }
        let b1 = buf[i + 1];
        if ext == "aac" {
            // ADTS syncword: 12 bits of 1s (`0xFFF`), layer bits (bits 1..=2) must be 00
            if (b1 & 0xF6) == 0xF0 {
                return Some(i);
            }
        } else {
            // MPEG 1/2/2.5 audio frame sync: 11 bits of 1s, version != 01, layer != 00
            if (b1 & 0xE0) == 0xE0 && (b1 & 0x18) != 0x08 && (b1 & 0x06) != 0x00 {
                return Some(i);
            }
        }
    }
    None
}

/// Formats current local wall-clock time as `YYYYMMDD_HHMMSS` with zero external crates.
pub fn format_local_timestamp() -> String {
    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        struct SystemTimeWin {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
        }
        let mut st = SystemTimeWin {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        unsafe { GetLocalTime(&mut st) };
        format!(
            "{:04}{:02}{:02}_{:02}{:02}{:02}",
            st.year, st.month, st.day, st.hour, st.minute, st.second
        )
    }

    #[cfg(not(target_os = "windows"))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let days = (secs / 86_400) as i64;
        let sod = secs % 86_400;
        let hour = sod / 3600;
        let minute = (sod % 3600) / 60;
        let second = sod % 60;
        // Howard Hinnant's civil_from_days algorithm (exact Gregorian calendar date from Unix epoch)
        let z = days + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = (z - era * 146_097) as u64;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = (yoe as i64) + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = y + if month <= 2 { 1 } else { 0 };
        format!("{year:04}{month:02}{day:02}_{hour:02}{minute:02}{second:02}")
    }
}

fn infer_stream_extension(content_type: &str, final_url: &str) -> &'static str {
    let ct = content_type.to_ascii_lowercase();
    let u = final_url.to_ascii_lowercase();
    if ct.contains("aac") || u.ends_with(".aac") {
        "aac"
    } else if ct.contains("ogg") || u.ends_with(".ogg") {
        "ogg"
    } else if ct.contains("flac") || u.ends_with(".flac") {
        "flac"
    } else {
        "mp3"
    }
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
    fn spawn(
        mut reader: Box<dyn Read + Send>,
        stop_flag: Arc<AtomicBool>,
        info: Arc<Mutex<LiveStreamInfo>>,
        recorder: Option<Arc<Mutex<RadioRecorder>>>,
        feed_id: u64,
        stream_ext: &'static str,
        finish_recorder_on_eof: bool,
    ) -> Self {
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
            const MAX_BUF: usize = 512 * 1024;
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
                        if let Some(rec_arc) = &recorder {
                            let (station_name, station_genre, now_playing, bitrate_kbps) = info
                                .lock()
                                .ok()
                                .map(|g| {
                                    (
                                        g.station_name.clone(),
                                        g.genre.clone(),
                                        g.now_playing.clone(),
                                        g.bitrate_kbps,
                                    )
                                })
                                .unwrap_or_default();
                            if let Ok(mut rec) = rec_arc.lock() {
                                rec.on_feed_audio_bytes(
                                    feed_id,
                                    &chunk[..n],
                                    stream_ext,
                                    &station_name,
                                    station_genre.as_deref(),
                                    now_playing.as_deref(),
                                    bitrate_kbps,
                                );
                            }
                        }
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
            if finish_recorder_on_eof {
                if let Some(rec_arc) = &recorder {
                    if let Ok(mut rec) = rec_arc.lock() {
                        rec.finish_feed(feed_id);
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
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut guard = lock.lock().unwrap();
        while guard.queue.len() < 24 * 1024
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

/// Real-time Symphonia decoder implementing `rodio::Source` (`f32`) over a non-seekable live HTTP stream.
pub struct SymphoniaStreamSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn SymphDecoder>,
    track_id: u32,
    sample_rate: u32,
    channels: u16,
    samples: Vec<f32>,
    sample_pos: usize,
    info: Arc<Mutex<LiveStreamInfo>>,
    stop_flag: Arc<AtomicBool>,
}

/// Extracts live track metadata (e.g. Vorbis Comments on chained Ogg-FLAC / Ogg-Vorbis streams)
/// from Symphonia's container metadata queue and updates `LiveStreamInfo::now_playing`.
fn sync_container_metadata(format: &mut dyn FormatReader, info: &Arc<Mutex<LiveStreamInfo>>) {
    let mut meta_log = format.metadata();
    let mut artist: Option<String> = None;
    let mut title: Option<String> = None;
    let mut saw_rev = false;

    while let Some(rev) = meta_log.pop() {
        saw_rev = true;
        for tag in rev.tags() {
            let val = tag.value.to_string();
            let trimmed = val.trim();
            if trimmed.is_empty() {
                continue;
            }
            match tag.std_key {
                Some(StandardTagKey::Artist) | Some(StandardTagKey::AlbumArtist) => {
                    artist = Some(trimmed.to_string());
                }
                Some(StandardTagKey::TrackTitle) => {
                    title = Some(trimmed.to_string());
                }
                _ => {
                    let k = tag.key.to_ascii_uppercase();
                    if k == "ARTIST" {
                        artist = Some(trimmed.to_string());
                    } else if k == "TITLE" {
                        title = Some(trimmed.to_string());
                    }
                }
            }
        }
    }

    if !saw_rev {
        return;
    }
    let combined = match (artist, title) {
        (Some(a), Some(t)) => Some(format!("{a} - {t}")),
        (None, Some(t)) => Some(t),
        (Some(a), None) => Some(a),
        (None, None) => None,
    };
    if let Some(np) = combined {
        if let Ok(mut guard) = info.lock() {
            guard.now_playing = Some(np);
        }
    }
}

/// Connects to an Internet radio URL (MP3/AAC/OGG/FLAC/PLS/M3U/HLS) and returns a live `rodio::Source`.
#[cfg(test)]
pub fn open_live_stream_source(
    url: &str,
    info: Arc<Mutex<LiveStreamInfo>>,
    stop_flag: Arc<AtomicBool>,
    recorder: Option<Arc<Mutex<RadioRecorder>>>,
) -> Result<SymphoniaStreamSource, String> {
    open_live_stream_source_with_feed(url, info, stop_flag, recorder, 0, true)
}

fn open_live_stream_source_with_feed(
    url: &str,
    info: Arc<Mutex<LiveStreamInfo>>,
    stop_flag: Arc<AtomicBool>,
    recorder: Option<Arc<Mutex<RadioRecorder>>>,
    feed_id: u64,
    finish_recorder_on_eof: bool,
) -> Result<SymphoniaStreamSource, String> {
    let opened = open_http_or_icy_stream(url, &info, &stop_flag, 0)?;
    let stream_ext = infer_stream_extension(&opened.content_type, &opened.final_url);
    let buffered = BufferedStreamReader::spawn(
        opened.reader,
        Arc::clone(&stop_flag),
        Arc::clone(&info),
        recorder,
        feed_id,
        stream_ext,
        finish_recorder_on_eof,
    );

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

    let mut format = probed.format;
    sync_container_metadata(format.as_mut(), &info);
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
        info,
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
                    // Chained Ogg-FLAC / Ogg-Vorbis song transition: refresh container Vorbis
                    // comments for live Now Playing and re-initialize decoder for the new bitstream.
                    sync_container_metadata(self.format.as_mut(), &self.info);
                    if let Some(new_track) = self
                        .format
                        .tracks()
                        .iter()
                        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
                    {
                        self.track_id = new_track.id;
                        if let Ok(new_dec) = symphonia::default::get_codecs()
                            .make(&new_track.codec_params, &DecoderOptions::default())
                        {
                            self.decoder = new_dec;
                        } else {
                            self.decoder.reset();
                        }
                    } else {
                        self.decoder.reset();
                    }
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
                    let mut sbuf = SampleBuffer::<f32>::new(frames as u64, spec);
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
    type Item = f32;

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
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> NonZero<u16> {
        NonZero::new(self.channels.max(1)).unwrap()
    }

    fn sample_rate(&self) -> NonZero<u32> {
        NonZero::new(self.sample_rate.max(8000)).unwrap()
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

struct PcmRingState {
    samples: VecDeque<f32>,
    sample_rate: u32,
    channels: u16,
    ready: bool,
    ended: bool,
    error: Option<String>,
    last_consumed_at: Option<Instant>,
}

// ============================================================================
// Non-ICY Server Now-Playing Fallbacks (Icecast status-json.xsl & AzuraCast)
// ============================================================================

fn extract_origin_and_path(stream_url: &str) -> Option<(String, String)> {
    let (scheme, rest) = if let Some(r) = stream_url.strip_prefix("https://") {
        ("https://", r)
    } else if let Some(r) = stream_url.strip_prefix("http://") {
        ("http://", r)
    } else {
        return None;
    };
    let (host, path) = match rest.split_once('/') {
        Some((h, p)) => (h, format!("/{}", p.split('?').next().unwrap_or(p))),
        None => (rest, "/".to_string()),
    };
    if host.is_empty() {
        return None;
    }
    Some((format!("{scheme}{host}"), path))
}

fn parse_icecast_status_json(body: &str, mount_path: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()?;
    let source = val.get("icestats")?.get("source")?;
    let candidates: Vec<&serde_json::Value> = if let Some(arr) = source.as_array() {
        arr.iter().collect()
    } else if source.is_object() {
        vec![source]
    } else {
        return None;
    };

    let want = mount_path.trim_end_matches('/');
    let matched = candidates
        .iter()
        .copied()
        .find(|s| {
            s.get("listenurl")
                .and_then(|v| v.as_str())
                .map(|lu| {
                    !want.is_empty()
                        && want != "/"
                        && lu.trim_end_matches('/').ends_with(want)
                })
                .unwrap_or(false)
        })
        .or_else(|| {
            if candidates.len() == 1 {
                Some(candidates[0])
            } else {
                None
            }
        })?;

    let title = matched
        .get("title")
        .or_else(|| matched.get("yp_currently_playing"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let artist = matched
        .get("artist")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match artist {
        Some(a) if !title.to_lowercase().contains(&a.to_lowercase()) => {
            Some(format!("{a} - {title}"))
        }
        _ => Some(title.to_string()),
    }
}

fn parse_azuracast_nowplaying_json(body: &str, stream_url: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()?;
    let arr = val.as_array()?;
    let lower_url = stream_url.to_ascii_lowercase();
    let matched = arr
        .iter()
        .find(|item| {
            let listen = item
                .pointer("/station/listen_url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let short = item
                .pointer("/station/shortcode")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            (!listen.is_empty() && (lower_url == listen || lower_url.contains(&listen)))
                || (!short.is_empty() && lower_url.contains(&format!("/{short}/")))
        })
        .or_else(|| if arr.len() == 1 { arr.first() } else { None })?;

    if let Some(text) = matched
        .pointer("/now_playing/song/text")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(text.to_string());
    }
    let artist = matched
        .pointer("/now_playing/song/artist")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let title = matched
        .pointer("/now_playing/song/title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    match artist {
        Some(a) => Some(format!("{a} - {title}")),
        None => Some(title.to_string()),
    }
}

#[derive(Clone, Copy)]
enum FallbackMetaEndpoint {
    Icecast,
    AzuraCast,
}

fn spawn_non_icy_metadata_poller(
    stream_url: String,
    info: Arc<Mutex<LiveStreamInfo>>,
    stop_flag: Arc<AtomicBool>,
) {
    let Some((origin, mount_path)) = extract_origin_and_path(&stream_url) else {
        return;
    };
    std::thread::spawn(move || {
        // Give inline ICY / Ogg Vorbis metadata 6 seconds first; only probe server JSON APIs
        // when the stream provides no inline Now Playing tags.
        for _ in 0..60 {
            if stop_flag.load(Ordering::Acquire) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if info
            .lock()
            .ok()
            .and_then(|g| g.now_playing.clone())
            .is_some()
        {
            return;
        }

        let agent = http_agent();
        let mut active_endpoint: Option<FallbackMetaEndpoint> = None;

        // One-time discovery: probe Icecast status-json.xsl, then AzuraCast /api/nowplaying.
        let icecast_url = format!("{origin}/status-json.xsl");
        if let Ok(resp) = agent.get(&icecast_url).call() {
            let mut body = String::new();
            if resp
                .into_body()
                .into_reader()
                .take(256 * 1024)
                .read_to_string(&mut body)
                .is_ok()
            {
                if let Some(np) = parse_icecast_status_json(&body, &mount_path) {
                    if let Ok(mut g) = info.lock() {
                        g.now_playing = Some(np);
                    }
                    active_endpoint = Some(FallbackMetaEndpoint::Icecast);
                }
            }
        }
        if active_endpoint.is_none() && !stop_flag.load(Ordering::Acquire) {
            let azura_url = format!("{origin}/api/nowplaying");
            if let Ok(resp) = agent.get(&azura_url).call() {
                let mut body = String::new();
                if resp
                    .into_body()
                    .into_reader()
                    .take(256 * 1024)
                    .read_to_string(&mut body)
                    .is_ok()
                {
                    if let Some(np) = parse_azuracast_nowplaying_json(&body, &stream_url) {
                        if let Ok(mut g) = info.lock() {
                            g.now_playing = Some(np);
                        }
                        active_endpoint = Some(FallbackMetaEndpoint::AzuraCast);
                    }
                }
            }
        }

        let Some(kind) = active_endpoint else {
            return;
        };

        while !stop_flag.load(Ordering::Acquire) {
            for _ in 0..150 {
                if stop_flag.load(Ordering::Acquire) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let (ep_url, parsed) = match kind {
                FallbackMetaEndpoint::Icecast => (icecast_url.as_str(), true),
                FallbackMetaEndpoint::AzuraCast => {
                    let az = format!("{origin}/api/nowplaying");
                    if let Ok(resp) = agent.get(&az).call() {
                        let mut body = String::new();
                        if resp
                            .into_body()
                            .into_reader()
                            .take(256 * 1024)
                            .read_to_string(&mut body)
                            .is_ok()
                        {
                            if let Some(np) = parse_azuracast_nowplaying_json(&body, &stream_url) {
                                if let Ok(mut g) = info.lock() {
                                    g.now_playing = Some(np);
                                }
                            }
                        }
                    }
                    continue;
                }
            };
            if parsed {
                if let Ok(resp) = agent.get(ep_url).call() {
                    let mut body = String::new();
                    if resp
                        .into_body()
                        .into_reader()
                        .take(256 * 1024)
                        .read_to_string(&mut body)
                        .is_ok()
                    {
                        if let Some(np) = parse_icecast_status_json(&body, &mount_path) {
                            if let Ok(mut g) = info.lock() {
                                g.now_playing = Some(np);
                            }
                        }
                    }
                }
            }
        }
    });
}

/// Decoupled live Internet radio producer with transparent Auto-Reconnect.
///
/// Runs the HTTP/ICY/HLS connection, lossless `RadioRecorder`, and Symphonia PCM decoder
/// completely independently of the OS audio output device. Switching audio output devices
/// (or recovering from a disconnected Bluetooth/USB DAC) only detaches the old
/// `LiveRadioOutputSource` and attaches a new one to the **same** `LiveRadioFeed` —
/// the HTTP stream and active recording never disconnect, reset, or lose a single byte.
pub struct LiveRadioFeed {
    pcm: Arc<(Mutex<PcmRingState>, Condvar)>,
    info: Arc<Mutex<LiveStreamInfo>>,
    stop_flag: Arc<AtomicBool>,
    active_attempt_stop: Arc<Mutex<Option<Arc<AtomicBool>>>>,
}

impl LiveRadioFeed {
    pub fn spawn(
        url: String,
        info: Arc<Mutex<LiveStreamInfo>>,
        recorder: Arc<Mutex<RadioRecorder>>,
        feed_id: u64,
    ) -> Arc<Self> {
        let pcm = Arc::new((
            Mutex::new(PcmRingState {
                samples: VecDeque::with_capacity(128 * 1024),
                sample_rate: 44100,
                channels: 2,
                ready: false,
                ended: false,
                error: None,
                last_consumed_at: None,
            }),
            Condvar::new(),
        ));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let active_attempt_stop: Arc<Mutex<Option<Arc<AtomicBool>>>> = Arc::new(Mutex::new(None));

        let pcm_bg = Arc::clone(&pcm);
        let info_bg = Arc::clone(&info);
        let stop_bg = Arc::clone(&stop_flag);
        let attempt_slot = Arc::clone(&active_attempt_stop);

        spawn_non_icy_metadata_poller(url.clone(), Arc::clone(&info), Arc::clone(&stop_flag));

        std::thread::spawn(move || {
            let make_attempt_stop = || -> Arc<AtomicBool> {
                let s = Arc::new(AtomicBool::new(stop_bg.load(Ordering::Acquire)));
                if let Ok(mut slot) = attempt_slot.lock() {
                    *slot = Some(Arc::clone(&s));
                }
                s
            };

            let first_stop = make_attempt_stop();
            let mut src = match open_live_stream_source_with_feed(
                &url,
                Arc::clone(&info_bg),
                first_stop,
                Some(Arc::clone(&recorder)),
                feed_id,
                false,
            ) {
                Ok(s) => s,
                Err(e) => {
                    if let Ok(mut g) = info_bg.lock() {
                        g.buffering = false;
                    }
                    if let Ok(mut rec) = recorder.lock() {
                        rec.finish_feed(feed_id);
                    }
                    let (lock, cvar) = &*pcm_bg;
                    if let Ok(mut g) = lock.lock() {
                        if !stop_bg.load(Ordering::Acquire) {
                            g.error = Some(e);
                        }
                        g.ended = true;
                        cvar.notify_all();
                    }
                    return;
                }
            };

            let sr = src.sample_rate().get().max(8000);
            let ch = src.channels().get().max(1);
            let prebuffer_samples = (sr as usize) * (ch as usize);
            let target_ring_samples = (sr as usize) * (ch as usize) * 3;
            let max_ring_samples = (sr as usize) * (ch as usize) * 5;
            let prebuffer_deadline = Instant::now() + Duration::from_secs(3);
            let mut marked_ready = false;
            let mut connected_at = Instant::now();
            let mut reconnect_attempts: usize = 0;
            const RECONNECT_BACKOFF_SECS: &[u64] = &[1, 2, 4, 6, 8, 10];

            while !stop_bg.load(Ordering::Acquire) {
                if marked_ready {
                    let (lock, cvar) = &*pcm_bg;
                    let mut g = lock.lock().unwrap();
                    while g.samples.len() >= target_ring_samples
                        && !stop_bg.load(Ordering::Acquire)
                        && g.last_consumed_at
                            .map(|t| t.elapsed() < Duration::from_millis(500))
                            .unwrap_or(false)
                    {
                        let (ng, _) = cvar
                            .wait_timeout(g, Duration::from_millis(40))
                            .unwrap();
                        g = ng;
                    }
                    if stop_bg.load(Ordering::Acquire) {
                        break;
                    }
                }

                if !src.decode_next_packet() {
                    if stop_bg.load(Ordering::Acquire) {
                        break;
                    }
                    // Transparent Auto-Reconnect on mid-stream disconnect/timeout:
                    if connected_at.elapsed() >= Duration::from_secs(15) {
                        reconnect_attempts = 0;
                    }
                    let mut reconnected = false;
                    while reconnect_attempts < RECONNECT_BACKOFF_SECS.len()
                        && !stop_bg.load(Ordering::Acquire)
                    {
                        let delay_secs = RECONNECT_BACKOFF_SECS[reconnect_attempts];
                        reconnect_attempts += 1;
                        if let Ok(mut g) = info_bg.lock() {
                            g.buffering = true;
                        }
                        for _ in 0..(delay_secs * 20) {
                            if stop_bg.load(Ordering::Acquire) {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        if stop_bg.load(Ordering::Acquire) {
                            break;
                        }
                        let next_stop = make_attempt_stop();
                        if let Ok(new_src) = open_live_stream_source_with_feed(
                            &url,
                            Arc::clone(&info_bg),
                            next_stop,
                            Some(Arc::clone(&recorder)),
                            feed_id,
                            false,
                        ) {
                            src = new_src;
                            connected_at = Instant::now();
                            reconnected = true;
                            break;
                        }
                    }
                    if !reconnected {
                        break;
                    }
                    continue;
                }
                if src.samples.is_empty() {
                    continue;
                }
                let (lock, cvar) = &*pcm_bg;
                if let Ok(mut g) = lock.lock() {
                    g.sample_rate = src.sample_rate.max(8000);
                    g.channels = src.channels.max(1);
                    g.samples.extend(src.samples.iter().copied());
                    if !marked_ready
                        && (g.samples.len() >= prebuffer_samples
                            || Instant::now() >= prebuffer_deadline)
                    {
                        g.ready = true;
                        g.last_consumed_at = Some(Instant::now());
                        marked_ready = true;
                    }
                    if g.samples.len() > max_ring_samples {
                        let ch_n = g.channels.max(1) as usize;
                        let excess = g.samples.len() - max_ring_samples;
                        let aligned = ((excess + ch_n - 1) / ch_n) * ch_n;
                        let to_drop = aligned.min(g.samples.len());
                        g.samples.drain(..to_drop);
                    }
                    cvar.notify_all();
                }
            }

            if let Ok(mut rec) = recorder.lock() {
                rec.finish_feed(feed_id);
            }
            if let Ok(mut g) = info_bg.lock() {
                g.buffering = false;
            }
            let (lock, cvar) = &*pcm_bg;
            if let Ok(mut g) = lock.lock() {
                if !marked_ready && !g.samples.is_empty() {
                    g.ready = true;
                }
                g.ended = true;
                cvar.notify_all();
            }
        });

        Arc::new(Self {
            pcm,
            info,
            stop_flag,
            active_attempt_stop,
        })
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Ok(slot) = self.active_attempt_stop.lock() {
            if let Some(attempt) = slot.as_ref() {
                attempt.store(true, Ordering::Release);
            }
        }
        let (_, cvar) = &*self.pcm;
        cvar.notify_all();
    }

    pub fn is_stopped(&self) -> bool {
        self.stop_flag.load(Ordering::Acquire)
    }

    /// Waits until the underlying stream finishes probing its audio format (or errors/cancels),
    /// then returns a detachable `LiveRadioOutputSource` consumer bound to the given `consumer_stop`.
    pub fn attach_output(
        &self,
        consumer_stop: Arc<AtomicBool>,
    ) -> Result<LiveRadioOutputSource, String> {
        let (lock, cvar) = &*self.pcm;
        let mut guard = lock.lock().unwrap();
        while !guard.ready
            && !guard.ended
            && !self.stop_flag.load(Ordering::Acquire)
            && !consumer_stop.load(Ordering::Acquire)
        {
            let (g, _) = cvar
                .wait_timeout(guard, Duration::from_millis(60))
                .unwrap();
            guard = g;
        }
        if self.stop_flag.load(Ordering::Acquire) || consumer_stop.load(Ordering::Acquire) {
            return Err("Cancelled".to_string());
        }
        if let Some(err) = &guard.error {
            return Err(err.clone());
        }
        if !guard.ready {
            return Err("Radio stream ended".to_string());
        }
        let sample_rate = guard.sample_rate.max(8000);
        let channels = guard.channels.max(1);
        guard.last_consumed_at = Some(Instant::now());
        drop(guard);

        Ok(LiveRadioOutputSource {
            pcm: Arc::clone(&self.pcm),
            info: Arc::clone(&self.info),
            feed_stop: Arc::clone(&self.stop_flag),
            consumer_stop,
            sample_rate,
            channels,
            local_chunk: Vec::with_capacity(1024),
            local_pos: 0,
        })
    }
}

/// Detachable `rodio::Source` consumer pulling PCM from a live `LiveRadioFeed`.
/// Dropping this consumer (e.g. on output device switch) NEVER stops the underlying `LiveRadioFeed`!
pub struct LiveRadioOutputSource {
    pcm: Arc<(Mutex<PcmRingState>, Condvar)>,
    info: Arc<Mutex<LiveStreamInfo>>,
    feed_stop: Arc<AtomicBool>,
    consumer_stop: Arc<AtomicBool>,
    sample_rate: u32,
    channels: u16,
    local_chunk: Vec<f32>,
    local_pos: usize,
}

impl LiveRadioOutputSource {
    fn refill(&mut self) -> bool {
        let (lock, cvar) = &*self.pcm;
        let mut guard = lock.lock().unwrap();
        guard.last_consumed_at = Some(Instant::now());
        cvar.notify_all();

        if guard.samples.is_empty() && !guard.ended {
            // Genuine underrun: signal buffering to the UI & audio watchdog, then wait smoothly
            // for ~0.5 s of PCM so transient network stalls recover cleanly without micro-stutters.
            if let Ok(mut info) = self.info.try_lock() {
                info.buffering = true;
            }
            let min_resume = ((self.sample_rate as usize) * (self.channels as usize)) / 2;
            let rebuffer_deadline = Instant::now() + Duration::from_secs(3);
            while guard.samples.len() < min_resume
                && !guard.ended
                && !self.feed_stop.load(Ordering::Acquire)
                && !self.consumer_stop.load(Ordering::Acquire)
            {
                if !guard.samples.is_empty() && Instant::now() >= rebuffer_deadline {
                    break;
                }
                guard.last_consumed_at = Some(Instant::now());
                cvar.notify_all();
                let (g, _) = cvar
                    .wait_timeout(guard, Duration::from_millis(50))
                    .unwrap();
                guard = g;
            }
            if let Ok(mut info) = self.info.try_lock() {
                info.buffering = false;
            }
        }
        if self.feed_stop.load(Ordering::Acquire)
            || self.consumer_stop.load(Ordering::Acquire)
            || guard.samples.is_empty()
        {
            return false;
        }
        let ch = guard.channels.max(1) as usize;
        let want = guard.samples.len().min(1024);
        let aligned = (want / ch) * ch;
        let n = if aligned > 0 { aligned } else { want };
        self.local_chunk.clear();
        for _ in 0..n {
            if let Some(s) = guard.samples.pop_front() {
                self.local_chunk.push(s);
            }
        }
        guard.last_consumed_at = Some(Instant::now());
        cvar.notify_all();
        self.local_pos = 0;
        !self.local_chunk.is_empty()
    }
}

impl Iterator for LiveRadioOutputSource {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.local_pos >= self.local_chunk.len() && !self.refill() {
            return None;
        }
        let s = self.local_chunk[self.local_pos];
        self.local_pos += 1;
        Some(s)
    }
}

impl Source for LiveRadioOutputSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> NonZero<u16> {
        NonZero::new(self.channels.max(1)).unwrap()
    }

    fn sample_rate(&self) -> NonZero<u32> {
        NonZero::new(self.sample_rate.max(8000)).unwrap()
    }

    fn total_duration(&self) -> Option<Duration> {
        None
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
    fn recorder_sanitizes_filenames_and_splits_artist_title() {
        assert_eq!(
            sanitize_filename_component("SomaFM: Groove/Salad?*", "Radio", 64),
            "SomaFM Groove Salad"
        );
        assert_eq!(
            sanitize_filename_component("   ...   ", "Fallback", 64),
            "Fallback"
        );
        assert_eq!(
            split_artist_title("Uyama Hiroto - Compass"),
            (Some("Uyama Hiroto".to_string()), "Compass".to_string())
        );
        assert_eq!(
            split_artist_title("Midnight Ambient Mix"),
            (None, "Midnight Ambient Mix".to_string())
        );
        let ts = format_local_timestamp();
        assert_eq!(ts.len(), 15);
        assert_eq!(ts.as_bytes()[8], b'_');
    }

    #[test]
    fn recorder_finds_mp3_and_aac_frame_sync() {
        let mp3_buf = [0x12, 0x34, 0xFF, 0xFB, 0x90, 0x64];
        assert_eq!(find_audio_frame_sync(&mp3_buf, "mp3"), Some(2));
        let aac_buf = [0x00, 0xFF, 0xF1, 0x50, 0x80];
        assert_eq!(find_audio_frame_sync(&aac_buf, "aac"), Some(1));
    }

    #[test]
    fn recorder_splits_by_track_and_writes_id3_tags() {
        let tmp = std::env::temp_dir().join(format!(
            "nanoamp_rec_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&tmp);

        // Build a synthetic >4KB MP3 frame payload (MPEG1 Layer 3 128kbps 44.1kHz header = FF FB 90 00)
        let mut fake_mp3 = Vec::with_capacity(5000);
        fake_mp3.extend_from_slice(&[0x00, 0x11]); // leading junk to verify sync skip
        while fake_mp3.len() < 5000 {
            fake_mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
            fake_mp3.extend_from_slice(&[0u8; 413]);
        }

        let mut rec = RadioRecorder::new();
        rec.start(RadioRecordSettings {
            output_dir: tmp.clone(),
            mode: RadioRecordMode::ByTrack,
            max_mins: 0,
            split_mode: RadioSplitMode::DelaySecs(0),
            embed_artwork: false,
        });
        rec.on_audio_bytes(
            &fake_mp3,
            "mp3",
            "SomaFM",
            Some("Ambient"),
            Some("Artist A - Song One"),
            128,
        );
        rec.on_audio_bytes(
            &fake_mp3,
            "mp3",
            "SomaFM",
            Some("Ambient"),
            Some("Artist B - Song Two"),
            128,
        );
        rec.stop();

        let p1 = tmp.join("SomaFM - Artist A - Song One.mp3");
        let p2 = tmp.join("SomaFM - Artist B - Song Two.mp3");
        assert!(p1.exists(), "First split MP3 should exist");
        assert!(p2.exists(), "Second split MP3 should exist");
        assert_eq!(rec.status().files_saved, 2);

        // Wait briefly for the async ID3v2 tagger threads spawned by `finish_current_file`
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut verified = false;
        while Instant::now() < deadline {
            if let Ok(probe) = lofty::probe::Probe::open(&p1) {
                if let Ok(tagged) = probe.read() {
                    if let Some(tag) = lofty::prelude::TaggedFileExt::primary_tag(&tagged) {
                        if tag.title().as_deref() == Some("Song One") {
                            assert_eq!(tag.artist().as_deref(), Some("Artist A"));
                            assert_eq!(tag.album().as_deref(), Some("SomaFM"));
                            assert_eq!(tag.genre().as_deref(), Some("Ambient"));
                            assert!(tag.date().is_some());
                            verified = true;
                            break;
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(verified, "Async ID3v2 tags were not written to recorded MP3");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn recorder_parses_frame_durations_and_delays_early_track_split() {
        // MPEG1 Layer 3 128 kbps 44.1 kHz frame = 417 bytes, 26.1224 ms each.
        // 39 frames ~= 1018.8 ms (~1.02s), 16257 bytes.
        let mut one_sec_mp3 = Vec::with_capacity(39 * 417);
        for _ in 0..39 {
            one_sec_mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
            one_sec_mp3.extend_from_slice(&[0u8; 413]);
        }
        let dur_ms = estimate_chunk_duration_ms(&one_sec_mp3, "mp3", 128);
        assert!(
            (dur_ms - 1018.77).abs() < 5.0,
            "Expected ~1018.8 ms for 39 MP3 frames, got {dur_ms:.2}"
        );

        let tmp = std::env::temp_dir().join(format!(
            "nanoamp_delay_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&tmp);

        let mut rec = RadioRecorder::new();
        rec.start(RadioRecordSettings {
            output_dir: tmp.clone(),
            mode: RadioRecordMode::ByTrack,
            max_mins: 0,
            split_mode: RadioSplitMode::DelaySecs(2),
            embed_artwork: false,
        });

        // 1s of Song One
        rec.on_audio_bytes(&one_sec_mp3, "mp3", "TestFM", None, Some("Song One"), 128);
        assert!(rec.status().pending_split_title.is_none());

        // Station announces Song Two early! First 1s after change must still go to Song One.
        rec.on_audio_bytes(&one_sec_mp3, "mp3", "TestFM", None, Some("Song Two"), 128);
        assert_eq!(
            rec.status().pending_split_title.as_deref(),
            Some("Song Two"),
            "Split should still be pending after only ~1s of a 2s delay"
        );
        assert_eq!(rec.status().files_saved, 0);

        // Next 1s crosses the 2s threshold -> commits split; third 1s writes cleanly into Song Two.
        rec.on_audio_bytes(&one_sec_mp3, "mp3", "TestFM", None, Some("Song Two"), 128);
        rec.on_audio_bytes(&one_sec_mp3, "mp3", "TestFM", None, Some("Song Two"), 128);
        assert!(rec.status().pending_split_title.is_none());
        rec.stop();

        let p1 = tmp.join("TestFM - Song One.mp3");
        let p2 = tmp.join("TestFM - Song Two.mp3");
        assert!(p1.exists() && p2.exists());
        let sz1 = std::fs::metadata(&p1).unwrap().len();
        let sz2 = std::fs::metadata(&p2).unwrap().len();
        // Song One should have ~3s (~48 KB + ID3 tag), Song Two ~1s (~16 KB + ID3 tag)
        assert!(
            sz1 > sz2 * 2,
            "Expected Song One ({sz1} B) to hold the 2s delayed tail and be >2x Song Two ({sz2} B)"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn auto_split_window_handles_late_early_crossfade_and_quiet_intro() {
        let push_frames = |buf: &mut AutoSplitBuffer, rms_vals: &[f32]| {
            buf.frames.clear();
            buf.total_ms = 0.0;
            buf.total_bytes = 0;
            for &rms in rms_vals {
                buf.frames.push_back(BufferedAudioFrame {
                    bytes: vec![0xFF, 0xFB, 0x90, 0x00],
                    duration_ms: 26.122,
                    rms,
                });
                buf.total_ms += 26.122;
                buf.total_bytes += 4;
            }
        };

        // 1. Title arrives LATE (~10 s after Song B started): 40 s window (~1530 frames),
        //    title_mark at frame 765 (t = 0). True silence gap sits BEFORE t = 0 at frames 370..=394 (~650 ms).
        let mut auto = AutoSplitBuffer::new("mp3", 128);
        let mut late_rms = vec![0.30f32; 1530];
        for r in &mut late_rms[370..=394] {
            *r = 0.001;
        }
        push_frames(&mut auto, &late_rms);
        let split_late = auto.pick_best_split_index(765);
        assert!(
            (370..=394).contains(&split_late),
            "Late-title split frame {split_late} should land inside pre-title silence 370..=394"
        );

        // 2. Title arrives EARLY (~10 s before Song A ends): silence sits AFTER t = 0 at frames 1140..=1165.
        let mut early_rms = vec![0.28f32; 1530];
        for r in &mut early_rms[1140..=1165] {
            *r = 0.001;
        }
        push_frames(&mut auto, &early_rms);
        let split_early = auto.pick_best_split_index(765);
        assert!(
            (1140..=1165).contains(&split_early),
            "Early-title split frame {split_early} should land inside post-title silence 1140..=1165"
        );

        // 3. Two silences in 40 s window: brief dramatic 235 ms pause far away (frames 50..=58)
        //    vs real 700 ms track break at frames 420..=446 (late title). Real break must win.
        let mut dual_rms = vec![0.30f32; 1530];
        for r in &mut dual_rms[50..=58] {
            *r = 0.004;
        }
        for r in &mut dual_rms[420..=446] {
            *r = 0.0005;
        }
        push_frames(&mut auto, &dual_rms);
        let split_dual = auto.pick_best_split_index(765);
        assert!(
            (420..=446).contains(&split_dual),
            "Longer/deeper silence (420..=446) should beat brief distant pause, got {split_dual}"
        );

        // 4. Crossfaded stream with NO silence: energy valley BEFORE t = 0 around frame 380 (~-10 s).
        let mut valley_rms = vec![0.30f32; 1530];
        for (i, r) in valley_rms.iter_mut().enumerate() {
            let dist = (i as isize - 380).unsigned_abs() as f32;
            *r = (0.04 + dist * 0.008).min(0.30);
        }
        push_frames(&mut auto, &valley_rms);
        let split_valley = auto.pick_best_split_index(765);
        assert!(
            (370..=390).contains(&split_valley),
            "Crossfade valley split frame {split_valley} should land near pre-title dip (~380)"
        );

        // 5. Completely flat loudness (ambient drone): proximity tie-breaker splits near t = 0 (765).
        let flat_rms = vec![0.25f32; 1530];
        push_frames(&mut auto, &flat_rms);
        let split_flat = auto.pick_best_split_index(765);
        assert!(
            (755..=775).contains(&split_flat),
            "Flat-volume stream should split cleanly near ICY title mark (765), got {split_flat}"
        );

        // 6. Long quiet intro on Song B (>2.5 s): frames 400..=420 dead silence (0.0001),
        //    frames 421..=600 whisper-quiet piano intro (0.009). Must cut around 415..=420,
        //    NOT at 600, so Song B keeps its quiet intro!
        let mut intro_rms = vec![0.30f32; 1530];
        for r in &mut intro_rms[400..=420] {
            *r = 0.0001;
        }
        for r in &mut intro_rms[421..=600] {
            *r = 0.009;
        }
        push_frames(&mut auto, &intro_rms);
        let split_intro = auto.pick_best_split_index(765);
        assert!(
            (412..=422).contains(&split_intro),
            "Long quiet intro should split at end of dead-silence trough (~417), got {split_intro}"
        );
    }

    #[test]
    fn recorder_auto_rolling_prebuffer_retains_20s_and_commits_after_20s_post() {
        // MPEG1 Layer 3 128 kbps 44.1 kHz frame = 417 bytes, 26.1224 ms each.
        // 39 frames ~= 1.0188 s, 16263 bytes.
        let mut one_sec_mp3 = Vec::with_capacity(39 * 417);
        for _ in 0..39 {
            one_sec_mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
            one_sec_mp3.extend_from_slice(&[0u8; 413]);
        }

        let tmp = std::env::temp_dir().join(format!(
            "nanoamp_auto_40s_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&tmp);

        let mut rec = RadioRecorder::new();
        rec.start(RadioRecordSettings {
            output_dir: tmp.clone(),
            mode: RadioRecordMode::ByTrack,
            max_mins: 0,
            split_mode: RadioSplitMode::Auto,
            embed_artwork: false,
        });

        // Feed 25 s of Song One: newest ~20 s remain in rolling pre-buffer, ~5 s spill to disk.
        for _ in 0..25 {
            rec.on_audio_bytes(&one_sec_mp3, "mp3", "AutoFM", None, Some("Song One"), 128);
        }
        let ab = rec.auto_buf.as_ref().expect("Auto buffer should be active");
        assert!(
            ab.total_ms >= 19_900.0 && ab.total_ms <= 20_200.0,
            "Steady-state rolling pre-buffer should stay near 20 s, got {:.1} ms",
            ab.total_ms
        );
        assert!(
            rec.active_file.as_ref().unwrap().bytes_written > 4 * 16_000,
            "Older frames beyond 20 s should already have spilled to Song One on disk"
        );

        // Title changes to Song Two! Must stay pending for 20 s of post-title audio.
        for sec in 1..=19 {
            rec.on_audio_bytes(&one_sec_mp3, "mp3", "AutoFM", None, Some("Song Two"), 128);
            assert_eq!(
                rec.status().pending_split_title.as_deref(),
                Some("Song Two"),
                "Split should remain pending at +{sec} s while collecting 20 s post-window"
            );
            assert_eq!(rec.status().files_saved, 0);
        }

        // 20th post-title second completes the 40 s (-20 s .. +20 s) window and commits the split!
        rec.on_audio_bytes(&one_sec_mp3, "mp3", "AutoFM", None, Some("Song Two"), 128);
        assert!(
            rec.status().pending_split_title.is_none(),
            "Split should commit once +20 s post-window completes"
        );
        assert_eq!(rec.status().files_saved, 1);

        // Stop cleanly flushes Song Two's rolling pre-buffer to disk with zero lost audio.
        rec.stop();
        assert_eq!(rec.status().files_saved, 2);

        let p1 = tmp.join("AutoFM - Song One.mp3");
        let p2 = tmp.join("AutoFM - Song Two.mp3");
        assert!(p1.exists() && p2.exists());
        let total_disk = std::fs::metadata(&p1).unwrap().len() + std::fs::metadata(&p2).unwrap().len();
        let expected_audio = (45 * one_sec_mp3.len()) as u64;
        assert!(
            total_disk >= expected_audio,
            "Total saved bytes ({total_disk}) must preserve all 45 s of audio ({expected_audio} B + ID3 tags)"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn live_radio_feed_survives_output_consumer_detach_and_reattach() {
        let pcm = Arc::new((
            Mutex::new(PcmRingState {
                samples: [0.1f32, -0.1, 0.2, -0.2, 0.3, -0.3, 0.4, -0.4]
                    .into_iter()
                    .collect(),
                sample_rate: 44100,
                channels: 2,
                ready: true,
                ended: false,
                error: None,
                last_consumed_at: None,
            }),
            Condvar::new(),
        ));
        let feed = LiveRadioFeed {
            pcm: Arc::clone(&pcm),
            info: Arc::new(Mutex::new(LiveStreamInfo::default())),
            stop_flag: Arc::new(AtomicBool::new(false)),
            active_attempt_stop: Arc::new(Mutex::new(None)),
        };

        // First output device consumes 2 samples, then detaches (simulating OUT device switch)
        let stop1 = Arc::new(AtomicBool::new(false));
        let mut out1 = feed.attach_output(Arc::clone(&stop1)).unwrap();
        assert_eq!(out1.next(), Some(0.1));
        assert_eq!(out1.next(), Some(-0.1));
        stop1.store(true, Ordering::Release);
        drop(out1);

        // Underlying feed MUST still be alive!
        assert!(!feed.is_stopped(), "Detaching output device must NOT stop LiveRadioFeed");

        // Push fresh samples as live stream continues, then attach a second output device
        {
            let (lock, cvar) = &*pcm;
            let mut g = lock.lock().unwrap();
            g.samples.extend([0.5f32, -0.5]);
            cvar.notify_all();
        }
        let stop2 = Arc::new(AtomicBool::new(false));
        let mut out2 = feed.attach_output(stop2).unwrap();
        assert_eq!(out2.next(), Some(0.5));
        assert_eq!(out2.next(), Some(-0.5));
        feed.stop();
        assert!(feed.is_stopped());
    }

    #[test]
    fn recorder_marks_outgoing_and_incoming_songs_partial_on_station_switch() {
        let tmp = std::env::temp_dir().join(format!(
            "nanoamp_partial_switch_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&tmp);

        let mut chunk = Vec::with_capacity(417 * 15);
        for _ in 0..15 {
            chunk.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
            chunk.extend_from_slice(&[0u8; 413]);
        }

        let mut rec = RadioRecorder::new();
        rec.start(RadioRecordSettings {
            output_dir: tmp.clone(),
            mode: RadioRecordMode::ByTrack,
            max_mins: 0,
            split_mode: RadioSplitMode::DelaySecs(0),
            embed_artwork: false,
        });

        // Feed 1 (Radio A): Song One playing
        rec.begin_stream_feed(1, false);
        rec.on_feed_audio_bytes(1, &chunk, "mp3", "Radio A", None, Some("Song One"), 128);

        // Switch to Feed 2 (Radio B) while REC is active!
        rec.begin_stream_feed(2, true);
        // Any late trailing chunk or finish from old Feed 1 must be ignored
        rec.on_feed_audio_bytes(1, &chunk, "mp3", "Radio A", None, Some("Song One"), 128);
        rec.finish_feed(1);

        // Radio B initially connects with no title for a moment, then announces Song Two (still partial!)
        rec.on_feed_audio_bytes(2, &chunk[..417 * 2], "mp3", "Radio B", None, None, 128);
        rec.on_feed_audio_bytes(2, &chunk, "mp3", "Radio B", None, Some("Song Two"), 128);

        // Next song on Radio B (Song Three) starts cleanly from the beginning -> NOT partial!
        rec.on_feed_audio_bytes(2, &chunk, "mp3", "Radio B", None, Some("Song Three"), 128);
        rec.stop();

        assert!(
            tmp.join("Radio A - Song One - partial.mp3").exists(),
            "Outgoing song on Radio A should be renamed with ' - partial'"
        );
        assert!(
            !tmp.join("Radio A - Song One.mp3").exists(),
            "Non-partial outgoing filename should no longer exist"
        );
        assert!(
            tmp.join("Radio B - Song Two - partial.mp3").exists(),
            "Incoming first song on Radio B should have ' - partial'"
        );
        assert!(
            tmp.join("Radio B - Song Three.mp3").exists(),
            "Subsequent full song on Radio B must NOT have ' - partial'"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn radio_browser_builds_query_paths_and_parses_quality_filters() {
        let q = RadioBrowserQuery {
            query: "jazz fm".to_string(),
            country_code: Some("it".to_string()),
            quality: RadioBrowserQuality::Flac,
            order: RadioBrowserOrder::Votes,
            limit: 80,
        };
        let path = build_radio_browser_search_path(&q, false);
        assert!(path.contains("hidebroken=true"));
        assert!(path.contains("order=votes"));
        assert!(path.contains("name=jazz%20fm"));
        assert!(path.contains("countrycode=IT"));
        assert!(path.contains("codec=FLAC"));

        let tag_q = RadioBrowserQuery {
            query: "#ambient".to_string(),
            country_code: None,
            quality: RadioBrowserQuality::All,
            order: RadioBrowserOrder::Clicks,
            limit: 50,
        };
        let tag_path = build_radio_browser_search_path(&tag_q, false);
        assert!(tag_path.contains("tag=ambient"));
        assert!(!tag_path.contains("name="));

        let sample_json = r#"[
            {
                "stationuuid": "u1",
                "name": "  Radio   Paradise FLAC \n",
                "url": "https://rp.example/old",
                "url_resolved": "https://stream.radioparadise.com/flac",
                "homepage": "https://radioparadise.com",
                "countrycode": "us",
                "tags": "eclectic, rock, indie",
                "codec": "FLAC",
                "bitrate": 0,
                "votes": 5000,
                "clickcount": 12000,
                "lastcheckok": 1
            },
            {
                "stationuuid": "u2",
                "name": "Broken Station",
                "url_resolved": "https://broken.example/live.mp3",
                "codec": "MP3",
                "bitrate": 320,
                "lastcheckok": 0
            },
            {
                "stationuuid": "u3",
                "name": "Low Bitrate FM",
                "url_resolved": "https://low.example/stream.mp3",
                "countrycode": "IT",
                "tags": "pop",
                "codec": "MP3",
                "bitrate": 128,
                "votes": 100,
                "clickcount": 400,
                "lastcheckok": 1
            },
            {
                "stationuuid": "u4",
                "name": "HQ Jazz 256",
                "url_resolved": "https://hq.example/jazz.aac",
                "countrycode": "IT",
                "tags": "jazz, smooth jazz",
                "codec": "AAC",
                "bitrate": 256,
                "votes": 300,
                "clickcount": 900,
                "lastcheckok": 1
            },
            {
                "stationuuid": "u5",
                "name": "Duplicate URL",
                "url_resolved": "https://hq.example/jazz.aac",
                "codec": "AAC",
                "bitrate": 256,
                "lastcheckok": 1
            }
        ]"#;

        let all = parse_radio_browser_stations_json(sample_json, RadioBrowserQuality::All).unwrap();
        assert_eq!(all.len(), 3, "Broken and duplicate URLs must be filtered out");
        assert_eq!(all[0].name, "Radio Paradise FLAC");
        assert_eq!(all[0].country_code, "US");
        assert_eq!(all[0].quality_badge(), "FLAC");
        let converted = all[0].to_radio_station();
        assert!(converted.custom);
        assert_eq!(converted.genre, "eclectic, rock");

        let hq = parse_radio_browser_stations_json(sample_json, RadioBrowserQuality::Hq192).unwrap();
        assert_eq!(hq.len(), 2, "HQ192 should retain both >=192kbps and lossless FLAC (bitrate=0)");

        let flac = parse_radio_browser_stations_json(sample_json, RadioBrowserQuality::Flac).unwrap();
        assert_eq!(flac.len(), 1);
        assert_eq!(flac[0].stationuuid, "u1");
    }

    #[test]
    fn artwork_parsers_validate_candidates_and_embed_apic_into_mp3() {
        assert!(normalize_artwork_track_key("https://radio.example.com").is_none());
        assert!(normalize_artwork_track_key("Commercial Break").is_none());
        assert_eq!(
            normalize_artwork_track_key("  Daft Punk - Get Lucky  ").as_deref(),
            Some("track:daft punk - get lucky")
        );

        let tokens = artwork_query_tokens("Daft Punk Get Lucky");
        let itunes_json = r#"{
            "results": [
                {
                    "artistName": "Unrelated Artist",
                    "trackName": "Wrong Song",
                    "artworkUrl100": "https://img.example/wrong/100x100bb.jpg"
                },
                {
                    "artistName": "Daft Punk",
                    "trackName": "Get Lucky (feat. Pharrell Williams)",
                    "artworkUrl100": "https://img.example/daft/100x100bb.jpg"
                }
            ]
        }"#;
        assert_eq!(
            parse_itunes_artwork_url(itunes_json, &tokens).as_deref(),
            Some("https://img.example/daft/600x600bb.jpg")
        );

        let deezer_json = r#"{
            "data": [
                {
                    "title": "Get Lucky",
                    "artist": { "name": "Daft Punk" },
                    "album": { "cover_big": "https://cdn.deezer.example/cover500.jpg" }
                }
            ]
        }"#;
        assert_eq!(
            parse_deezer_artwork_url(deezer_json, &tokens).as_deref(),
            Some("https://cdn.deezer.example/cover500.jpg")
        );

        // Validate JPEG/PNG magic headers
        assert_eq!(detect_image_mime_is_png(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(false));
        assert_eq!(
            detect_image_mime_is_png(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
            Some(true)
        );
        assert_eq!(detect_image_mime_is_png(b"<html>404</html>"), None);

        // Verify real APIC ID3v2 cover embedding and lofty readback on an MP3 file
        let tmp = std::env::temp_dir().join(format!(
            "nanoamp_apic_test_{}.mp3",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut fake_mp3 = Vec::with_capacity(417 * 4);
        for _ in 0..4 {
            fake_mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
            fake_mp3.extend_from_slice(&[0u8; 413]);
        }
        std::fs::write(&tmp, &fake_mp3).unwrap();

        let png_bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 1];
        let art = RadioArtwork {
            bytes: png_bytes.clone(),
            mime_is_png: true,
        };
        tag_recorded_mp3(
            &tmp,
            "SomaFM",
            Some("Electronic"),
            Some("Daft Punk - Get Lucky"),
            Some(&art),
        )
        .expect("tag_recorded_mp3 with APIC failed");

        let tagged = lofty::probe::Probe::open(&tmp)
            .unwrap()
            .read()
            .expect("Failed to read back tagged MP3");
        let tag = lofty::prelude::TaggedFileExt::primary_tag(&tagged).expect("Missing ID3v2 tag");
        assert_eq!(tag.artist().as_deref(), Some("Daft Punk"));
        assert_eq!(tag.title().as_deref(), Some("Get Lucky"));
        assert_eq!(tag.pictures().len(), 1, "Expected 1 embedded APIC cover picture");
        assert_eq!(tag.pictures()[0].pic_type(), PictureType::CoverFront);
        assert_eq!(tag.pictures()[0].mime_type(), Some(&MimeType::Png));
        assert_eq!(tag.pictures()[0].data(), png_bytes.as_slice());

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn lrclib_parsers_prefer_synced_lyrics_and_strip_lrc_timestamps() {
        let search_json = r#"[
            {
                "artistName": "Daft Punk",
                "trackName": "Get Lucky",
                "duration": 248.0,
                "instrumental": false,
                "plainLyrics": "Like the legend of the phoenix",
                "syncedLyrics": null
            },
            {
                "artistName": "Daft Punk",
                "trackName": "Get Lucky (Radio Edit)",
                "duration": 248.0,
                "instrumental": false,
                "plainLyrics": null,
                "syncedLyrics": "[00:12.50] Like the legend of the phoenix\n[00:16.00] All ends with beginnings"
            }
        ]"#;
        let tokens = artwork_query_tokens("Daft Punk Get Lucky");
        let picked = parse_lrclib_search_json(search_json, &tokens, Some(248))
            .expect("Should pick best matching LRCLIB result");
        assert!(picked.synced_lyrics_lrc.is_some());
        assert_eq!(
            picked.best_plain_text().as_deref(),
            Some("Like the legend of the phoenix\nAll ends with beginnings")
        );

        let get_json = r#"{
            "artistName": "Boards of Canada",
            "trackName": "Roygbiv",
            "instrumental": true,
            "plainLyrics": null,
            "syncedLyrics": null
        }"#;
        let inst = parse_lrclib_get_json(get_json).expect("Should parse instrumental track");
        assert!(inst.instrumental);
        assert!(inst.best_plain_text().is_none());
    }

    #[test]
    fn fallback_metadata_parsers_and_proxy_validation_work_offline() {
        assert_eq!(validate_proxy_url("   ").unwrap(), None);
        assert_eq!(
            validate_proxy_url("http://127.0.0.1:8080").unwrap().as_deref(),
            Some("http://127.0.0.1:8080")
        );
        assert!(validate_proxy_url("ftp://bad.proxy:21").is_err());

        let icecast_json = r#"{
            "icestats": {
                "source": [
                    {
                        "listenurl": "http://ice.example:8000/other",
                        "title": "Other Song"
                    },
                    {
                        "listenurl": "http://ice.example:8000/flac",
                        "artist": "Miles Davis",
                        "title": "So What"
                    }
                ]
            }
        }"#;
        assert_eq!(
            parse_icecast_status_json(icecast_json, "/flac").as_deref(),
            Some("Miles Davis - So What")
        );

        let azura_json = r#"[
            {
                "station": {
                    "shortcode": "coderadio",
                    "listen_url": "https://coderadio.example/listen/coderadio/radio.mp3"
                },
                "now_playing": {
                    "song": {
                        "artist": "Lofi Girl",
                        "title": "Midnight Coding",
                        "text": "Lofi Girl - Midnight Coding"
                    }
                }
            }
        ]"#;
        assert_eq!(
            parse_azuracast_nowplaying_json(
                azura_json,
                "https://coderadio.example/listen/coderadio/radio.mp3"
            )
            .as_deref(),
            Some("Lofi Girl - Midnight Coding")
        );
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
            let mut src = open_live_stream_source(url, Arc::clone(&info), Arc::clone(&stop), None)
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
