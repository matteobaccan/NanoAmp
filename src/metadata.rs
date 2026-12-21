// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use lofty::config::{ParseOptions, ParsingMode, WriteOptions};
use lofty::id3::v2::{Frame, GeneralEncapsulatedObject, Id3v2Tag};
use lofty::iff::wav::WavFile;
use lofty::mpeg::MpegFile;
use lofty::prelude::{Accessor, AudioFile, ItemKey, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::Tag;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const SUPPORTED_AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "ogg", "m4a", "aac", "opus"];

pub fn is_supported_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            SUPPORTED_AUDIO_EXTENSIONS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

/// Lightweight entry stored for every song in the playlist so scanning
/// hundreds/thousands of files stays fast and memory-efficient.
#[derive(Debug, Clone)]
pub struct TrackSummary {
    pub path: PathBuf,
    pub file_name: String,
    pub format_badge: String,
    pub title: String,
    pub artist: String,
    pub duration: Duration,
    pub bitrate_kbps: u32,
    pub sample_rate_hz: u32,
    pub channels: u8,
    pub ai_provider: Option<String>,
    pub ai_model: Option<String>,
    pub ai_created_at: Option<String>,
    pub style_preview: Option<String>,
    pub has_prompt_or_lyrics: bool,
    pub has_sidecar: bool,
    pub replay_gain_db: Option<f32>,
    pub search_blob: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SyncedLyricLine {
    pub time_secs: f32,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditableTags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: Option<u32>,
    pub comment: String,
}

impl TrackSummary {
    pub fn display_label(&self) -> String {
        if self.artist.is_empty() {
            self.title.clone()
        } else {
            format!("{} - {}", self.artist, self.title)
        }
    }
}

/// Complete on-demand inspection data for the currently selected / playing track.
#[derive(Debug, Clone, Default)]
pub struct TrackDetails {
    pub path: PathBuf,
    pub file_name: String,
    pub file_size_bytes: u64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: Option<String>,
    pub year: Option<String>,
    pub comment: Option<String>,
    pub encoder: Option<String>,
    pub replay_gain_db: Option<f32>,
    pub duration: Duration,
    pub bitrate_kbps: u32,
    pub sample_rate_hz: u32,
    pub channels: u8,

    // AI / Suno / Udio / C2PA provenance
    pub ai_provider: Option<String>,
    pub ai_system: Option<String>,
    pub ai_model: Option<String>,
    pub ai_song_id: Option<String>,
    pub ai_created_at: Option<String>,
    pub source_url: Option<String>,
    pub c2pa_present: bool,
    pub c2pa_fields: Vec<(String, String)>,

    // Prompt, style, production, negative tags, and lyrics
    pub explicit_prompt: Option<String>,
    pub style_tags: Vec<String>,
    pub production_notes: Vec<String>,
    pub negative_tags: Vec<String>,
    pub extra_prompt_meta: Vec<(String, String)>,
    pub arrangement_directives: Vec<String>,
    pub lyrics: Option<String>,
    pub synced_lyrics: Vec<SyncedLyricLine>,

    // Sidecar (.json / .txt)
    pub sidecar_path: Option<PathBuf>,
    pub sidecar_raw: Option<String>,

    // Complete raw metadata table (every ID3 / Vorbis / MP4 tag)
    pub raw_tags: Vec<(String, String)>,

    // Embedded cover art bytes (decoded into GPU texture by UI)
    pub cover_art: Option<Vec<u8>>,
}

impl TrackDetails {
    /// Produces a clean copy-ready prompt summary combining style, production,
    /// negative tags, explicit prompt, and section cues.
    pub fn build_copyable_prompt(&self) -> String {
        let mut sections = Vec::new();

        if let Some(prompt) = &self.explicit_prompt {
            if !prompt.trim().is_empty() {
                sections.push(format!("Prompt:\n{}", prompt.trim()));
            }
        }
        if !self.style_tags.is_empty() {
            sections.push(format!("Style: {}", self.style_tags.join(", ")));
        }
        if !self.production_notes.is_empty() {
            sections.push(format!("Production: {}", self.production_notes.join(", ")));
        }
        if !self.negative_tags.is_empty() {
            sections.push(format!("Negative tags: {}", self.negative_tags.join(", ")));
        }
        for (k, v) in &self.extra_prompt_meta {
            sections.push(format!("{k}: {v}"));
        }
        if !self.arrangement_directives.is_empty() {
            sections.push(format!(
                "Arrangement / Directives:\n{}",
                self.arrangement_directives.join("\n")
            ));
        }

        if sections.is_empty() {
            if let Some(lyrics) = &self.lyrics {
                return lyrics.clone();
            }
        }
        sections.join("\n\n")
    }
}

/// Fast metadata reader for playlist population (skips keeping cover art bytes in memory).
pub fn read_track_summary(path: &Path) -> TrackSummary {
    let mut details = read_track_details_internal(path, false);
    let style_preview = if !details.style_tags.is_empty() {
        Some(details.style_tags.join(", "))
    } else {
        details
            .explicit_prompt
            .as_ref()
            .map(|p| truncate_preview(p, 120))
            .or_else(|| details.genre.clone())
    };

    let has_prompt_or_lyrics = details.explicit_prompt.is_some()
        || !details.style_tags.is_empty()
        || !details.arrangement_directives.is_empty()
        || details.lyrics.is_some()
        || details.sidecar_raw.is_some();

    let mut search_parts = vec![
        details.file_name.to_lowercase(),
        details.title.to_lowercase(),
        details.artist.to_lowercase(),
        details.album.to_lowercase(),
    ];
    if let Some(m) = &details.ai_model {
        search_parts.push(m.to_lowercase());
    }
    if let Some(p) = &details.ai_provider {
        search_parts.push(p.to_lowercase());
    }
    if let Some(s) = &style_preview {
        search_parts.push(s.to_lowercase());
    }
    if let Some(p) = &details.explicit_prompt {
        search_parts.push(p.to_lowercase());
    }
    if let Some(l) = &details.lyrics {
        // Include first 600 chars of lyrics/directives in search index
        search_parts.push(l.chars().take(600).collect::<String>().to_lowercase());
    }

    let format_badge = details
        .path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_uppercase())
        .unwrap_or_else(|| "AUDIO".to_string());

    let summary = TrackSummary {
        path: details.path,
        file_name: details.file_name,
        format_badge,
        title: details.title,
        artist: details.artist,
        duration: details.duration,
        bitrate_kbps: details.bitrate_kbps,
        sample_rate_hz: details.sample_rate_hz,
        channels: details.channels,
        ai_provider: details.ai_provider.or(details.ai_system),
        ai_model: details.ai_model,
        ai_created_at: details.ai_created_at,
        style_preview,
        has_prompt_or_lyrics,
        has_sidecar: details.sidecar_path.is_some(),
        replay_gain_db: details.replay_gain_db,
        search_blob: search_parts.join(" "),
    };
    // Drop unneeded memory immediately
    details.raw_tags.clear();
    summary
}

/// Full metadata reader including embedded cover art, raw ID3/Lofty tags,
/// C2PA provenance manifest, smart prompt extraction, and sidecar `.json`/`.txt`.
pub fn read_track_details(path: &Path) -> TrackDetails {
    read_track_details_internal(path, true)
}

fn read_track_details_internal(path: &Path, load_cover_art: bool) -> TrackDetails {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Unknown")
        .to_string();
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&file_name)
        .to_string();
    let file_size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);

    let mut d = TrackDetails {
        path: path.to_path_buf(),
        file_name,
        file_size_bytes,
        title: stem,
        ..Default::default()
    };

    // 1. Read audio properties + generic tags via lofty (MP3, FLAC, OGG, WAV, M4A, etc.)
    let ext_lower = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    let is_mp3 = ext_lower == "mp3";
    let is_wav = ext_lower == "wav";

    if let Ok(probe) = Probe::open(path) {
        if let Ok(tagged_file) = probe.read() {
            let props = tagged_file.properties();
            d.duration = props.duration();
            d.bitrate_kbps = props.audio_bitrate().unwrap_or(0);
            d.sample_rate_hz = props.sample_rate().unwrap_or(0);
            d.channels = props.channels().unwrap_or(2);

            if let Some(tag) = tagged_file.primary_tag().or_else(|| tagged_file.first_tag()) {
                if let Some(t) = tag.title() {
                    if !t.trim().is_empty() {
                        d.title = t.trim().to_string();
                    }
                }
                if let Some(a) = tag.artist() {
                    d.artist = a.trim().to_string();
                }
                if let Some(alb) = tag.album() {
                    d.album = alb.trim().to_string();
                }
                if let Some(g) = tag.genre() {
                    if !g.trim().is_empty() {
                        d.genre = Some(g.trim().to_string());
                    }
                }
                if let Some(date) = tag.date() {
                    d.year = Some(date.year.to_string());
                }
                if load_cover_art && d.cover_art.is_none() {
                    if let Some(pic) = tag.pictures().first() {
                        d.cover_art = Some(pic.data().to_vec());
                    }
                }
                // Collect Lofty items for non-MP3 formats (FLAC Vorbis comments, WAV RIFF/ID3, OGG, M4A, OPUS)
                if !is_mp3 {
                    for item in tag.items() {
                        let key = lofty_item_key_name(item.key());
                        if let Some(text) = item.value().text() {
                            let val = clean_id3_str(text);
                            if val.is_empty() {
                                continue;
                            }
                            d.raw_tags.push((key.clone(), val.clone()));
                            match item.key() {
                                ItemKey::Comment => {
                                    if d.comment.is_none() {
                                        d.comment = Some(val.clone());
                                    }
                                    parse_suno_comment_kv(&mut d, &val);
                                    ingest_custom_kv(&mut d, "comment", &val);
                                }
                                ItemKey::ReplayGainTrackGain => {
                                    if let Some(db) = parse_replay_gain_db(&val) {
                                        d.replay_gain_db = Some(db);
                                    }
                                }
                                ItemKey::ReplayGainAlbumGain => {
                                    if d.replay_gain_db.is_none() {
                                        d.replay_gain_db = parse_replay_gain_db(&val);
                                    }
                                }
                                ItemKey::Lyrics | ItemKey::UnsyncLyrics => {
                                    if d.lyrics.is_none()
                                        || val.len() > d.lyrics.as_ref().map(|s| s.len()).unwrap_or(0)
                                    {
                                        d.lyrics = Some(val.clone());
                                    }
                                }
                                ItemKey::EncoderSoftware => {
                                    if d.encoder.is_none() {
                                        d.encoder = Some(val.clone());
                                    }
                                }
                                ItemKey::AudioSourceUrl | ItemKey::AudioFileUrl => {
                                    if d.source_url.is_none() {
                                        d.source_url = Some(val.clone());
                                    }
                                    infer_provider_from_url(&mut d, &val);
                                }
                                _ => {
                                    ingest_custom_kv(&mut d, &key, &val);
                                    parse_suno_comment_kv(&mut d, &val);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Deep lossless ID3v2 inspection via lofty (TIT2, TPE1, WOAS, TXXX, COMM, USLT, APIC, GEOB/C2PA)
    if is_mp3 {
        if let Ok(file) = File::open(path) {
            let mut reader = BufReader::new(file);
            if let Ok(mpeg) = MpegFile::read_from(&mut reader, ParseOptions::new().read_properties(false)) {
                if let Some(id3v2) = mpeg.id3v2() {
                    parse_lofty_id3v2_tag(id3v2, &mut d, load_cover_art);
                }
            }
        }
    } else if is_wav {
        if let Ok(file) = File::open(path) {
            let mut reader = BufReader::new(file);
            if let Ok(wav) = WavFile::read_from(&mut reader, ParseOptions::new().read_properties(false)) {
                if let Some(id3v2) = wav.id3v2() {
                    parse_lofty_id3v2_tag(id3v2, &mut d, load_cover_art);
                }
            }
        }
    }

    // 3. Parse sidecar .json / .txt / .lrc files if present beside the audio file
    parse_sidecar_files(path, &mut d);
    parse_sidecar_lrc(path, &mut d);

    // 4. Parse Suno/AI inline bracketed directives from lyrics/USLT (and embedded LRC if present)
    if let Some(lyrics) = d.lyrics.clone() {
        extract_directives_from_lyrics(&lyrics, &mut d);
        if d.synced_lyrics.is_empty() {
            let parsed = parse_lrc_text(&lyrics);
            if !parsed.is_empty() {
                d.synced_lyrics = parsed;
            }
        }
    }

    // 5. Infer Suno URL from song ID if WOAS wasn't present
    if d.source_url.is_none() {
        if let (Some(provider), Some(song_id)) = (&d.ai_provider, &d.ai_song_id) {
            if provider.to_ascii_lowercase().contains("suno") && !song_id.is_empty() {
                d.source_url = Some(format!("https://suno.com/song/{song_id}"));
            }
        }
    }

    // Deduplicate style/production/negative lists while preserving order
    dedup_preserve_order(&mut d.style_tags);
    dedup_preserve_order(&mut d.production_notes);
    dedup_preserve_order(&mut d.negative_tags);

    d
}

fn parse_lofty_id3v2_tag(tag: &Id3v2Tag, d: &mut TrackDetails, load_cover_art: bool) {
    for frame in tag {
        let id = frame.id().as_str().to_string();
        match frame {
            Frame::Text(t) => {
                let trimmed = clean_id3_str(&t.value);
                if !trimmed.is_empty() {
                    d.raw_tags.push((id.clone(), trimmed.clone()));
                    match id.as_str() {
                        "TIT2" => d.title = trimmed,
                        "TPE1" => d.artist = trimmed,
                        "TALB" => d.album = trimmed,
                        "TCON" => d.genre = Some(trimmed),
                        "TDRC" | "TYER" => d.year = Some(trimmed),
                        "TSSE" => d.encoder = Some(trimmed),
                        _ => {}
                    }
                }
            }
            Frame::Timestamp(ts) => {
                let rendered = ts.timestamp.to_string();
                if !rendered.is_empty() {
                    d.raw_tags.push((id.clone(), rendered.clone()));
                    if matches!(id.as_str(), "TDRC" | "TYER") {
                        d.year = Some(rendered);
                    }
                }
            }
            Frame::UserText(ext) => {
                let desc = clean_id3_str(&ext.description);
                let val = clean_id3_str(&ext.content);
                let label = if desc.is_empty() {
                    id.clone()
                } else {
                    format!("{id}:{desc}")
                };
                d.raw_tags.push((label, val.clone()));
                ingest_custom_kv(d, &desc, &val);
                parse_suno_comment_kv(d, &val);
            }
            Frame::Url(u) => {
                let url = clean_id3_str(u.url());
                if !url.is_empty() {
                    d.raw_tags.push((id.clone(), url.clone()));
                    if d.source_url.is_none() || id == "WOAS" {
                        d.source_url = Some(url.clone());
                    }
                    infer_provider_from_url(d, &url);
                }
            }
            Frame::UserUrl(ext) => {
                let desc = clean_id3_str(&ext.description);
                let link = clean_id3_str(&ext.content);
                let label = if desc.is_empty() {
                    id.clone()
                } else {
                    format!("{id}:{desc}")
                };
                d.raw_tags.push((label, link.clone()));
                if d.source_url.is_none() && !link.is_empty() {
                    d.source_url = Some(link.clone());
                }
                infer_provider_from_url(d, &link);
            }
            Frame::Comment(c) => {
                let desc = clean_id3_str(&c.description);
                let lang = std::str::from_utf8(&c.language).unwrap_or("und");
                let label = if desc.is_empty() {
                    format!("{id} ({lang})")
                } else {
                    format!("{id}:{desc} ({lang})")
                };
                let text = clean_id3_str(&c.content);
                d.raw_tags.push((label, text.clone()));
                if d.comment.is_none() && !text.is_empty() {
                    d.comment = Some(text.clone());
                }
                parse_suno_comment_kv(d, &text);
                ingest_custom_kv(d, &desc, &text);
            }
            Frame::UnsynchronizedText(l) => {
                let desc = clean_id3_str(&l.description);
                let text = clean_id3_str(&l.content);
                let lang = std::str::from_utf8(&l.language).unwrap_or("und");
                let label = if desc.is_empty() {
                    format!("{id} ({lang})")
                } else {
                    format!("{id}:{desc} ({lang})")
                };
                d.raw_tags.push((label, text.clone()));
                if d.lyrics.is_none() || text.len() > d.lyrics.as_ref().map(|s| s.len()).unwrap_or(0)
                {
                    d.lyrics = Some(text);
                }
            }
            Frame::Picture(pic) => {
                let mime = pic
                    .picture
                    .mime_type()
                    .map(|m| m.as_str())
                    .unwrap_or("image/*");
                let data = pic.picture.data();
                d.raw_tags.push((
                    id.clone(),
                    format!("{} ({:?}, {} bytes)", mime, pic.picture.pic_type(), data.len()),
                ));
                if load_cover_art && d.cover_art.is_none() && !data.is_empty() {
                    d.cover_art = Some(data.to_vec());
                }
            }
            Frame::Binary(bin) => {
                if id == "SYLT" {
                    let parsed = parse_id3v2_sylt(&bin.data);
                    if !parsed.is_empty() && d.synced_lyrics.is_empty() {
                        d.synced_lyrics = parsed;
                    }
                    d.raw_tags.push((
                        id.clone(),
                        format!("<SYLT {} lines, {} bytes>", d.synced_lyrics.len(), bin.data.len()),
                    ));
                    continue;
                }
                if id == "GEOB" {
                    if let Ok(geob) =
                        GeneralEncapsulatedObject::parse(&bin.data, ParsingMode::Relaxed, bin.flags())
                    {
                        let mime = geob.mime_type.as_deref().unwrap_or("");
                        let desc = geob.descriptor.as_deref().unwrap_or("");
                        let summary = format!(
                            "mime={} desc={} ({} bytes)",
                            mime,
                            desc,
                            geob.data.len()
                        );
                        d.raw_tags.push((id.clone(), summary));
                        if mime.to_ascii_lowercase().contains("c2pa")
                            || desc.to_ascii_lowercase().contains("c2pa")
                        {
                            d.c2pa_present = true;
                            parse_c2pa_jumbf(&geob.data, d);
                        }
                        continue;
                    }
                }
                d.raw_tags
                    .push((id.clone(), format!("<binary {} bytes>", bin.data.len())));
            }
            Frame::Private(p) => {
                d.raw_tags.push((
                    id.clone(),
                    format!("owner={} ({} bytes)", p.owner, p.private_data.len()),
                ));
            }
            other => {
                d.raw_tags.push((id.clone(), format!("{other:?}")));
            }
        }
    }
}

fn infer_provider_from_url(d: &mut TrackDetails, url: &str) {
    let lower = url.to_ascii_lowercase();
    if lower.contains("suno.com") || lower.contains("suno.ai") {
        if d.ai_provider.is_none() {
            d.ai_provider = Some("Suno".to_string());
        }
        if d.ai_song_id.is_none() {
            if let Some(id_part) = url.rsplit('/').next() {
                if id_part.len() >= 12 {
                    d.ai_song_id = Some(id_part.to_string());
                }
            }
        }
    } else if lower.contains("udio.com") {
        if d.ai_provider.is_none() {
            d.ai_provider = Some("Udio".to_string());
        }
    } else if lower.contains("riffusion.com") {
        if d.ai_provider.is_none() {
            d.ai_provider = Some("Riffusion".to_string());
        }
    }
}

/// Parses Suno's semicolon-separated comment metadata such as:
/// `made with suno; created=2026-07-09T07:46:46Z; id=246ed8b5-2a7c-4a17-bf9c-a4ff248f98fb`
fn parse_suno_comment_kv(d: &mut TrackDetails, text: &str) {
    let lower = text.to_ascii_lowercase();
    if lower.contains("made with suno") || lower.contains("suno") {
        if d.ai_provider.is_none() {
            d.ai_provider = Some("Suno".to_string());
        }
    } else if lower.contains("udio") {
        if d.ai_provider.is_none() {
            d.ai_provider = Some("Udio".to_string());
        }
    }

    for part in text.split(';') {
        let part = part.trim();
        if let Some((k, v)) = part.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if val.is_empty() {
                continue;
            }
            match key.as_str() {
                "created" | "created_at" | "createdat" => {
                    if d.ai_created_at.is_none() {
                        d.ai_created_at = Some(val.to_string());
                    }
                }
                "id" | "song_id" | "contentid" => {
                    if d.ai_song_id.is_none() {
                        d.ai_song_id = Some(val.to_string());
                    }
                }
                "model" | "version" | "systemversion" => {
                    if d.ai_model.is_none() {
                        d.ai_model = Some(val.to_string());
                    }
                }
                "prompt" => {
                    if d.explicit_prompt.is_none() {
                        d.explicit_prompt = Some(val.to_string());
                    }
                }
                "style" | "tags" => {
                    push_csv(&mut d.style_tags, val);
                }
                _ => {}
            }
        }
    }
}

fn ingest_custom_kv(d: &mut TrackDetails, key: &str, val: &str) {
    let k = key.trim().to_ascii_lowercase();
    let v = val.trim();
    if v.is_empty() {
        return;
    }
    match k.as_str() {
        "prompt" | "gpt_description_prompt" | "ai_prompt" | "udio_prompt" | "suno_prompt"
        | "music_prompt" | "description_prompt" => {
            if d.explicit_prompt.is_none() {
                d.explicit_prompt = Some(v.to_string());
            } else if d.explicit_prompt.as_deref() != Some(v) {
                d.extra_prompt_meta.push((key.to_string(), v.to_string()));
            }
        }
        "style" | "styles" | "tags" | "style_prompt" | "style_tags" | "genre_tags" => {
            push_csv(&mut d.style_tags, v);
        }
        "negative_tags" | "negative_prompt" | "exclude_styles" => {
            push_csv(&mut d.negative_tags, v);
        }
        "production" | "production_notes" => {
            push_csv(&mut d.production_notes, v);
        }
        "model" | "model_version" | "major_model_version" | "model_name" | "suno_model" => {
            if d.ai_model.is_none() {
                d.ai_model = Some(v.to_string());
            }
        }
        "lyrics" | "unsyncedlyrics" => {
            if d.lyrics.is_none() {
                d.lyrics = Some(v.to_string());
            }
        }
        "replaygain_track_gain" => {
            if let Some(db) = parse_replay_gain_db(v) {
                d.replay_gain_db = Some(db);
            }
        }
        "replaygain_album_gain" => {
            if d.replay_gain_db.is_none() {
                d.replay_gain_db = parse_replay_gain_db(v);
            }
        }
        _ => {}
    }
}

/// Extracts Suno/AI prompt tags embedded in lyrics such as:
/// `[Style: arpeggiated synths, modular bassline, ...]`
/// `[Production: plate reverb, echo delays, ...]`
/// `[Negative tags: no snaps, no claps, ...]`
/// `[Intro: Slow needle drop, loud vinyl crackle, ...]`
fn extract_directives_from_lyrics(lyrics: &str, d: &mut TrackDetails) {
    for raw_line in lyrics.lines() {
        let line = raw_line.trim();
        if !line.starts_with('[') || !line.ends_with(']') || line.len() <= 2 {
            continue;
        }
        let inner = line[1..line.len() - 1].trim();
        if inner.is_empty() {
            continue;
        }

        if let Some((head, body)) = inner.split_once(':') {
            let key_lower = head.trim().to_ascii_lowercase();
            let body_trimmed = body.trim();
            match key_lower.as_str() {
                "style" | "styles" | "genre" | "genres" => {
                    push_csv(&mut d.style_tags, body_trimmed);
                    continue;
                }
                "production" | "mix" | "mastering" | "fx" => {
                    push_csv(&mut d.production_notes, body_trimmed);
                    continue;
                }
                "negative tags" | "negative" | "negative prompt" | "exclude" | "no" => {
                    push_csv(&mut d.negative_tags, body_trimmed);
                    continue;
                }
                "mood" | "tempo" | "bpm" | "key" | "instruments" | "instrumentation" | "vocal"
                | "vocals" | "voice" | "energy" | "vibe" => {
                    d.extra_prompt_meta
                        .push((head.trim().to_string(), body_trimmed.to_string()));
                    continue;
                }
                _ => {}
            }
        }

        // Keep descriptive arrangement cues (skip bare [End] / [Fade out] only if tiny? No, keep all meaningful cues!)
        if !d.arrangement_directives.iter().any(|existing| existing == line) {
            d.arrangement_directives.push(line.to_string());
        }
    }
}

/// Walks ISO BMFF JUMBF boxes inside an ID3 `GEOB` (`application/c2pa`) payload
/// and decodes CBOR assertions such as `com.suno.provenance` and `c2pa.actions.v2`.
fn parse_c2pa_jumbf(data: &[u8], d: &mut TrackDetails) {
    let mut assertions: BTreeMap<String, String> = BTreeMap::new();
    walk_jumbf_boxes(data, None, &mut assertions, d);
    for (k, v) in assertions {
        d.c2pa_fields.push((k, v));
    }
}

fn walk_jumbf_boxes(
    slice: &[u8],
    parent_label: Option<&str>,
    assertions: &mut BTreeMap<String, String>,
    d: &mut TrackDetails,
) {
    let mut pos = 0usize;
    let mut current_label: Option<String> = parent_label.map(|s| s.to_string());

    while pos + 8 <= slice.len() {
        let size = u32::from_be_bytes([
            slice[pos],
            slice[pos + 1],
            slice[pos + 2],
            slice[pos + 3],
        ]) as usize;
        let box_type = &slice[pos + 4..pos + 8];

        let (header_len, box_len) = if size == 1 && pos + 16 <= slice.len() {
            let ext = u64::from_be_bytes([
                slice[pos + 8],
                slice[pos + 9],
                slice[pos + 10],
                slice[pos + 11],
                slice[pos + 12],
                slice[pos + 13],
                slice[pos + 14],
                slice[pos + 15],
            ]) as usize;
            (16, ext)
        } else if size == 0 {
            (8, slice.len() - pos)
        } else {
            (8, size)
        };

        if box_len < header_len || pos + box_len > slice.len() {
            break;
        }
        let payload = &slice[pos + header_len..pos + box_len];

        match box_type {
            b"jumb" => {
                walk_jumbf_boxes(payload, current_label.as_deref(), assertions, d);
            }
            b"jumd" => {
                // JUMBF Description Box: 16-byte UUID + 1-byte toggles + optional null-terminated label
                if payload.len() > 17 {
                    let toggles = payload[16];
                    if (toggles & 0x02) != 0 {
                        let label_bytes = &payload[17..];
                        let nul = label_bytes
                            .iter()
                            .position(|&b| b == 0)
                            .unwrap_or(label_bytes.len());
                        if let Ok(lbl) = std::str::from_utf8(&label_bytes[..nul]) {
                            if !lbl.is_empty() {
                                current_label = Some(lbl.to_string());
                            }
                        }
                    }
                }
            }
            b"cbor" => {
                let lbl = current_label
                    .clone()
                    .unwrap_or_else(|| "c2pa.cbor".to_string());
                if let Some(val) = decode_cbor(payload) {
                    extract_c2pa_cbor(&lbl, &val, assertions, d);
                }
            }
            b"json" => {
                let lbl = current_label
                    .clone()
                    .unwrap_or_else(|| "c2pa.json".to_string());
                if let Ok(text) = std::str::from_utf8(payload) {
                    assertions.insert(lbl, truncate_preview(text, 300));
                }
            }
            _ => {}
        }

        pos += box_len;
    }
}

fn extract_c2pa_cbor(
    label: &str,
    value: &CborValue,
    assertions: &mut BTreeMap<String, String>,
    d: &mut TrackDetails,
) {
    let mut flat = Vec::new();
    flatten_cbor("", value, &mut flat);

    for (k, v) in flat {
        let full_key = if k.is_empty() {
            label.to_string()
        } else {
            format!("{label}.{k}")
        };
        let kl = k.to_ascii_lowercase();
        match kl.as_str() {
            "providername" => {
                d.ai_provider = Some(v.clone());
            }
            "systemname" => {
                d.ai_system = Some(v.clone());
                if d.ai_provider.is_none() {
                    d.ai_provider = Some(v.clone());
                }
            }
            "systemversion" => {
                d.ai_model = Some(v.clone());
            }
            "contentid" => {
                if d.ai_song_id.is_none() {
                    d.ai_song_id = Some(v.clone());
                }
            }
            "createdat" => {
                if d.ai_created_at.is_none() {
                    d.ai_created_at = Some(v.clone());
                }
            }
            "claim_generator_info.version" => {
                if d.ai_model.is_none() {
                    d.ai_model = Some(v.clone());
                }
            }
            "claim_generator_info.name" => {
                if d.ai_system.is_none() {
                    d.ai_system = Some(v.clone());
                }
            }
            _ => {}
        }
        // Keep readable assertions (skip huge binary hashes)
        if !v.starts_with("<bytes") {
            assertions.insert(full_key, v);
        }
    }
}

/// Compact read-only RFC 8949 CBOR value tree for C2PA JUMBF assertions.
#[derive(Debug, Clone)]
enum CborValue {
    Int(i128),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<CborValue>),
    Map(Vec<(CborValue, CborValue)>),
    Tag(Box<CborValue>),
    Bool(bool),
    Float(f64),
    Null,
}

fn decode_cbor(data: &[u8]) -> Option<CborValue> {
    let mut pos = 0usize;
    decode_cbor_item(data, &mut pos, 0)
}

fn cbor_read_uint(data: &[u8], pos: &mut usize, ai: u8) -> Option<u64> {
    match ai {
        0..=23 => Some(ai as u64),
        24 => {
            let b = *data.get(*pos)?;
            *pos += 1;
            Some(b as u64)
        }
        25 => {
            let s = data.get(*pos..*pos + 2)?;
            *pos += 2;
            Some(u16::from_be_bytes([s[0], s[1]]) as u64)
        }
        26 => {
            let s = data.get(*pos..*pos + 4)?;
            *pos += 4;
            Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as u64)
        }
        27 => {
            let s = data.get(*pos..*pos + 8)?;
            *pos += 8;
            Some(u64::from_be_bytes([
                s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
            ]))
        }
        _ => None,
    }
}

fn decode_f16(bits: u16) -> f64 {
    let sign = if (bits & 0x8000) != 0 { -1.0 } else { 1.0 };
    let exp = ((bits >> 10) & 0x1f) as i32;
    let frac = (bits & 0x03ff) as f64;
    match exp {
        0 => sign * (frac / 1024.0) * 2.0_f64.powi(-14),
        31 => {
            if frac == 0.0 {
                sign * f64::INFINITY
            } else {
                f64::NAN
            }
        }
        _ => sign * (1.0 + frac / 1024.0) * 2.0_f64.powi(exp - 15),
    }
}

fn decode_cbor_item(data: &[u8], pos: &mut usize, depth: usize) -> Option<CborValue> {
    if depth > 64 {
        return None;
    }
    let head = *data.get(*pos)?;
    *pos += 1;
    let major = head >> 5;
    let ai = head & 0x1f;

    match major {
        0 => Some(CborValue::Int(cbor_read_uint(data, pos, ai)? as i128)),
        1 => Some(CborValue::Int(-1 - (cbor_read_uint(data, pos, ai)? as i128))),
        2 => {
            if ai == 31 {
                let mut buf = Vec::new();
                while *data.get(*pos)? != 0xff {
                    match decode_cbor_item(data, pos, depth + 1)? {
                        CborValue::Bytes(chunk) => buf.extend_from_slice(&chunk),
                        _ => return None,
                    }
                }
                *pos += 1;
                Some(CborValue::Bytes(buf))
            } else {
                let len = usize::try_from(cbor_read_uint(data, pos, ai)?).ok()?;
                let end = pos.checked_add(len)?;
                let slice = data.get(*pos..end)?;
                *pos = end;
                Some(CborValue::Bytes(slice.to_vec()))
            }
        }
        3 => {
            if ai == 31 {
                let mut s = String::new();
                while *data.get(*pos)? != 0xff {
                    match decode_cbor_item(data, pos, depth + 1)? {
                        CborValue::Text(chunk) => s.push_str(&chunk),
                        _ => return None,
                    }
                }
                *pos += 1;
                Some(CborValue::Text(s))
            } else {
                let len = usize::try_from(cbor_read_uint(data, pos, ai)?).ok()?;
                let end = pos.checked_add(len)?;
                let slice = data.get(*pos..end)?;
                *pos = end;
                Some(CborValue::Text(String::from_utf8_lossy(slice).into_owned()))
            }
        }
        4 => {
            let mut items = Vec::new();
            if ai == 31 {
                while *data.get(*pos)? != 0xff {
                    items.push(decode_cbor_item(data, pos, depth + 1)?);
                }
                *pos += 1;
            } else {
                let len = usize::try_from(cbor_read_uint(data, pos, ai)?).ok()?;
                if len > data.len() - *pos {
                    return None;
                }
                items.reserve(len);
                for _ in 0..len {
                    items.push(decode_cbor_item(data, pos, depth + 1)?);
                }
            }
            Some(CborValue::Array(items))
        }
        5 => {
            let mut entries = Vec::new();
            if ai == 31 {
                while *data.get(*pos)? != 0xff {
                    let k = decode_cbor_item(data, pos, depth + 1)?;
                    let v = decode_cbor_item(data, pos, depth + 1)?;
                    entries.push((k, v));
                }
                *pos += 1;
            } else {
                let len = usize::try_from(cbor_read_uint(data, pos, ai)?).ok()?;
                if len > (data.len() - *pos) / 2 {
                    return None;
                }
                entries.reserve(len);
                for _ in 0..len {
                    let k = decode_cbor_item(data, pos, depth + 1)?;
                    let v = decode_cbor_item(data, pos, depth + 1)?;
                    entries.push((k, v));
                }
            }
            Some(CborValue::Map(entries))
        }
        6 => {
            let _tag = cbor_read_uint(data, pos, ai)?;
            let inner = decode_cbor_item(data, pos, depth + 1)?;
            Some(CborValue::Tag(Box::new(inner)))
        }
        7 => match ai {
            20 => Some(CborValue::Bool(false)),
            21 => Some(CborValue::Bool(true)),
            22 | 23 => Some(CborValue::Null),
            24 => {
                let _ = data.get(*pos)?;
                *pos += 1;
                Some(CborValue::Null)
            }
            25 => {
                let s = data.get(*pos..*pos + 2)?;
                *pos += 2;
                Some(CborValue::Float(decode_f16(u16::from_be_bytes([s[0], s[1]]))))
            }
            26 => {
                let s = data.get(*pos..*pos + 4)?;
                *pos += 4;
                Some(CborValue::Float(
                    f32::from_be_bytes([s[0], s[1], s[2], s[3]]) as f64,
                ))
            }
            27 => {
                let s = data.get(*pos..*pos + 8)?;
                *pos += 8;
                Some(CborValue::Float(f64::from_be_bytes([
                    s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
                ])))
            }
            0..=19 => Some(CborValue::Null),
            _ => None,
        },
        _ => None,
    }
}

fn flatten_cbor(prefix: &str, value: &CborValue, out: &mut Vec<(String, String)>) {
    match value {
        CborValue::Map(entries) => {
            for (k, v) in entries {
                let key_str = match k {
                    CborValue::Text(s) => s.clone(),
                    other => format!("{other:?}"),
                };
                let next_prefix = if prefix.is_empty() {
                    key_str
                } else {
                    format!("{prefix}.{key_str}")
                };
                flatten_cbor(&next_prefix, v, out);
            }
        }
        CborValue::Array(items) => {
            if items.len() <= 8 {
                for (i, item) in items.iter().enumerate() {
                    let next_prefix = if items.len() == 1 {
                        prefix.to_string()
                    } else {
                        format!("{prefix}[{i}]")
                    };
                    flatten_cbor(&next_prefix, item, out);
                }
            }
        }
        CborValue::Text(s) => out.push((prefix.to_string(), s.clone())),
        CborValue::Bool(b) => out.push((prefix.to_string(), b.to_string())),
        CborValue::Int(n) => out.push((prefix.to_string(), n.to_string())),
        CborValue::Float(f) => out.push((prefix.to_string(), format!("{f}"))),
        CborValue::Bytes(b) => out.push((prefix.to_string(), format!("<bytes len={}>", b.len()))),
        CborValue::Tag(inner) => flatten_cbor(prefix, inner, out),
        CborValue::Null => {}
    }
}

/// Checks for sidecar `.json` or `.txt` files placed beside the MP3 by Suno/Udio downloaders.
fn parse_sidecar_files(audio_path: &Path, d: &mut TrackDetails) {
    let Some(parent) = audio_path.parent() else {
        return;
    };
    let Some(stem) = audio_path.file_stem().and_then(|s| s.to_str()) else {
        return;
    };

    let candidates = [
        parent.join(format!("{stem}.json")),
        parent.join(format!("{stem}.suno.json")),
        parent.join(format!("{stem}.info.json")),
        parent.join(format!("{stem}.prompt.txt")),
        parent.join(format!("{stem}.txt")),
    ];

    for cand in candidates {
        if !cand.is_file() {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&cand) else {
            continue;
        };
        if content.trim().is_empty() {
            continue;
        }

        d.sidecar_path = Some(cand.clone());
        d.sidecar_raw = Some(content.clone());

        let is_json = cand
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("json"))
            .unwrap_or(false);

        if is_json {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                extract_sidecar_json(&json, d);
            }
        } else {
            // Plain text sidecar: treat as prompt/notes and also parse bracket directives
            if d.explicit_prompt.is_none() {
                d.explicit_prompt = Some(content.trim().to_string());
            }
            extract_directives_from_lyrics(&content, d);
        }
        break;
    }
}

fn extract_sidecar_json(val: &serde_json::Value, d: &mut TrackDetails) {
    let Some(obj) = val.as_object() else {
        return;
    };
    for (k, v) in obj {
        match v {
            serde_json::Value::String(s) => {
                let s_trim = s.trim();
                if s_trim.is_empty() {
                    continue;
                }
                match k.to_ascii_lowercase().as_str() {
                    "gpt_description_prompt" | "prompt" | "description" | "style_prompt" => {
                        if d.explicit_prompt.is_none() {
                            d.explicit_prompt = Some(s_trim.to_string());
                        }
                    }
                    "tags" | "style" | "styles" => push_csv(&mut d.style_tags, s_trim),
                    "negative_tags" | "negative_prompt" => push_csv(&mut d.negative_tags, s_trim),
                    "major_model_version" | "model_name" | "model" | "model_version" => {
                        if d.ai_model.is_none() {
                            d.ai_model = Some(s_trim.to_string());
                        }
                    }
                    "created_at" => {
                        if d.ai_created_at.is_none() {
                            d.ai_created_at = Some(s_trim.to_string());
                        }
                    }
                    "id" => {
                        if d.ai_song_id.is_none() {
                            d.ai_song_id = Some(s_trim.to_string());
                        }
                    }
                    "lyrics" => {
                        if d.lyrics.is_none() {
                            d.lyrics = Some(s.clone());
                        }
                    }
                    _ => {}
                }
            }
            serde_json::Value::Object(_) => {
                // Recurse into nested objects like `metadata: { prompt, tags, ... }`
                extract_sidecar_json(v, d);
            }
            _ => {}
        }
    }
}

fn lofty_item_key_name(key: ItemKey) -> String {
    match key {
        ItemKey::TrackTitle => "TITLE".to_string(),
        ItemKey::TrackArtist => "ARTIST".to_string(),
        ItemKey::AlbumTitle => "ALBUM".to_string(),
        ItemKey::Genre => "GENRE".to_string(),
        ItemKey::Comment => "COMMENT".to_string(),
        ItemKey::Lyrics | ItemKey::UnsyncLyrics => "LYRICS".to_string(),
        ItemKey::EncoderSoftware => "ENCODER".to_string(),
        ItemKey::AudioSourceUrl => "WOAS".to_string(),
        ItemKey::AudioFileUrl => "WOAF".to_string(),
        other => format!("{other:?}"),
    }
}

fn clean_id3_str(s: &str) -> String {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\0')
        .replace('\0', "")
}

fn push_csv(target: &mut Vec<String>, raw: &str) {
    for part in raw.split(',') {
        let p = part.trim();
        if !p.is_empty() {
            target.push(p.to_string());
        }
    }
}

fn dedup_preserve_order(items: &mut Vec<String>) {
    let mut seen = Vec::new();
    items.retain(|item| {
        let lower = item.to_ascii_lowercase();
        if seen.contains(&lower) {
            false
        } else {
            seen.push(lower);
            true
        }
    });
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    let single_line = s.replace(['\r', '\n'], " ");
    let mut chars = single_line.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}

pub fn format_duration(d: Duration) -> String {
    let total_secs = d.as_secs();
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}

/// Parses ReplayGain strings such as `"-6.5 dB"`, `"+1.25 dB"`, or `"-4.2"`.
pub fn parse_replay_gain_db(raw: &str) -> Option<f32> {
    let cleaned = raw
        .trim()
        .trim_end_matches("dB")
        .trim_end_matches("db")
        .trim_end_matches("DB")
        .trim();
    let val = cleaned.parse::<f32>().ok()?;
    if val.is_finite() {
        Some(val.clamp(-24.0, 24.0))
    } else {
        None
    }
}

/// Writes edited basic metadata tags (Title, Artist, Album, Genre, Year, Comment)
/// directly to an audio file via `lofty`.
pub fn write_track_tags(path: &Path, tags: &EditableTags) -> Result<(), String> {
    let mut tagged_file = Probe::open(path)
        .map_err(|e| format!("Cannot open file: {e}"))?
        .read()
        .map_err(|e| format!("Cannot read tags: {e}"))?;

    let tag_type = tagged_file.primary_tag_type();
    if tagged_file.tag(tag_type).is_none() {
        tagged_file.insert_tag(Tag::new(tag_type));
    }
    let tag = tagged_file
        .tag_mut(tag_type)
        .ok_or_else(|| "Unsupported tag format".to_string())?;

    let title = tags.title.trim();
    if title.is_empty() {
        tag.remove_title();
    } else {
        tag.set_title(title.to_string());
    }
    let artist = tags.artist.trim();
    if artist.is_empty() {
        tag.remove_artist();
    } else {
        tag.set_artist(artist.to_string());
    }
    let album = tags.album.trim();
    if album.is_empty() {
        tag.remove_album();
    } else {
        tag.set_album(album.to_string());
    }
    let genre = tags.genre.trim();
    if genre.is_empty() {
        tag.remove_genre();
    } else {
        tag.set_genre(genre.to_string());
    }
    if let Some(y) = tags.year {
        tag.set_date(lofty::tag::items::Timestamp {
            year: y.min(u32::from(u16::MAX)) as u16,
            ..Default::default()
        });
    } else {
        tag.remove_date();
    }
    let comment = tags.comment.trim();
    if comment.is_empty() {
        tag.remove_comment();
    } else {
        tag.set_comment(comment.to_string());
    }

    tagged_file
        .save_to_path(path, WriteOptions::default())
        .map_err(|e| format!("Failed to save tags: {e}"))
}

fn parse_sidecar_lrc(path: &Path, d: &mut TrackDetails) {
    let lrc_path = path.with_extension("lrc");
    if !lrc_path.is_file() {
        return;
    }
    if let Ok(content) = std::fs::read_to_string(&lrc_path) {
        let parsed = parse_lrc_text(&content);
        if !parsed.is_empty() {
            d.synced_lyrics = parsed;
            if d.lyrics.is_none() {
                let plain: Vec<&str> = d
                    .synced_lyrics
                    .iter()
                    .map(|l| l.text.as_str())
                    .filter(|t| !t.is_empty())
                    .collect();
                if !plain.is_empty() {
                    d.lyrics = Some(plain.join("\n"));
                }
            }
        }
    }
}

/// Parses standard `.lrc` karaoke lyrics supporting `[mm:ss.xx]`, `[mm:ss.xxx]`, `[mm:ss]`,
/// multi-timestamp lines (`[00:12.00][01:05.00]Chorus`), and `[offset:+/-ms]`.
pub fn parse_lrc_text(content: &str) -> Vec<SyncedLyricLine> {
    let mut offset_ms: f32 = 0.0;
    let mut lines = Vec::new();

    for raw in content.lines() {
        let mut s = raw.trim().trim_start_matches('\u{feff}');
        if s.is_empty() {
            continue;
        }
        // Check [offset:...] metadata tag
        if let Some(rest) = s
            .strip_prefix("[offset:")
            .or_else(|| s.strip_prefix("[OFFSET:"))
        {
            if let Some(end) = rest.find(']') {
                if let Ok(ms) = rest[..end].trim().parse::<f32>() {
                    offset_ms = ms;
                }
            }
            continue;
        }

        let mut timestamps: Vec<f32> = Vec::new();
        while s.starts_with('[') {
            let Some(close) = s.find(']') else {
                break;
            };
            let tag_inner = &s[1..close];
            if let Some(secs) = parse_lrc_timestamp(tag_inner) {
                timestamps.push(secs);
                s = &s[close + 1..];
            } else {
                break;
            }
        }
        if timestamps.is_empty() {
            continue;
        }
        let text = s.trim().to_string();
        for t in timestamps {
            let adjusted = (t + offset_ms / 1000.0).max(0.0);
            lines.push(SyncedLyricLine {
                time_secs: adjusted,
                text: text.clone(),
            });
        }
    }

    lines.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    lines
}

fn parse_lrc_timestamp(inner: &str) -> Option<f32> {
    let (m_str, s_part) = inner.trim().split_once(':')?;
    let mins: f32 = m_str.trim().parse().ok()?;
    let secs: f32 = s_part.trim().replace(',', ".").parse().ok()?;
    if mins >= 0.0 && secs >= 0.0 && secs < 60.0 {
        Some(mins * 60.0 + secs)
    } else {
        None
    }
}

/// Decodes an ID3v2 `SYLT` (Synchronized Lyrics/Text) binary frame (timestamp format = 2 ms).
fn parse_id3v2_sylt(data: &[u8]) -> Vec<SyncedLyricLine> {
    // Header: 1 byte encoding, 3 bytes language, 1 byte timestamp format (2 = ms), 1 byte content type
    if data.len() < 8 {
        return Vec::new();
    }
    let encoding = data[0];
    let ts_format = data[4];
    if ts_format != 2 {
        return Vec::new();
    }
    let is_utf16 = encoding == 1 || encoding == 2;
    let mut pos = 6usize;

    // Skip null-terminated content descriptor
    if let Some(next_pos) = skip_id3_string(data, pos, is_utf16) {
        pos = next_pos;
    } else {
        return Vec::new();
    }

    let mut out = Vec::new();
    while pos < data.len() {
        let Some((text, after_str)) = read_id3_string(data, pos, encoding) else {
            break;
        };
        if after_str + 4 > data.len() {
            break;
        }
        let ms = u32::from_be_bytes([
            data[after_str],
            data[after_str + 1],
            data[after_str + 2],
            data[after_str + 3],
        ]);
        pos = after_str + 4;
        let cleaned = text.trim().to_string();
        if !cleaned.is_empty() {
            out.push(SyncedLyricLine {
                time_secs: ms as f32 / 1000.0,
                text: cleaned,
            });
        }
    }
    out.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    out
}

fn skip_id3_string(data: &[u8], start: usize, is_utf16: bool) -> Option<usize> {
    if is_utf16 {
        let mut i = start;
        while i + 1 < data.len() {
            if data[i] == 0 && data[i + 1] == 0 {
                return Some(i + 2);
            }
            i += 2;
        }
        None
    } else {
        let rel = data[start..].iter().position(|&b| b == 0)?;
        Some(start + rel + 1)
    }
}

fn read_id3_string(data: &[u8], start: usize, encoding: u8) -> Option<(String, usize)> {
    let is_utf16 = encoding == 1 || encoding == 2;
    let end_after_nul = skip_id3_string(data, start, is_utf16)?;
    let raw = if is_utf16 {
        &data[start..end_after_nul - 2]
    } else {
        &data[start..end_after_nul - 1]
    };
    let s = match encoding {
        0 => raw.iter().map(|&b| b as char).collect(),
        1 => decode_utf16_with_bom(raw),
        2 => {
            let u16s: Vec<u16> = raw
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&u16s)
        }
        _ => String::from_utf8_lossy(raw).into_owned(),
    };
    Some((s, end_after_nul))
}

fn decode_utf16_with_bom(raw: &[u8]) -> String {
    if raw.len() >= 2 && raw[0] == 0xFE && raw[1] == 0xFF {
        let u16s: Vec<u16> = raw[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else {
        let slice = if raw.len() >= 2 && raw[0] == 0xFF && raw[1] == 0xFE {
            &raw[2..]
        } else {
            raw
        };
        let u16s: Vec<u16> = slice
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_suno_style_production_negative_and_directives() {
        let lyrics = "\
[Style: arpeggiated synths, modular bassline, sine sub bass]
[Production: plate reverb, echo delays]
[Negative tags: no snaps, no claps]
[Intro: Slow needle drop, vinyl crackle]
[Verse 1]
Lost in this empty space...";

        let mut d = TrackDetails::default();
        extract_directives_from_lyrics(lyrics, &mut d);

        assert_eq!(
            d.style_tags,
            vec!["arpeggiated synths", "modular bassline", "sine sub bass"]
        );
        assert_eq!(d.production_notes, vec!["plate reverb", "echo delays"]);
        assert_eq!(d.negative_tags, vec!["no snaps", "no claps"]);
        assert_eq!(
            d.arrangement_directives,
            vec!["[Intro: Slow needle drop, vinyl crackle]", "[Verse 1]"]
        );
    }

    #[test]
    fn parses_suno_comment_metadata() {
        let mut d = TrackDetails::default();
        parse_suno_comment_kv(
            &mut d,
            "made with suno; created=2026-07-09T07:46:46Z; id=246ed8b5-2a7c-4a17-bf9c-a4ff248f98fb",
        );
        assert_eq!(d.ai_provider.as_deref(), Some("Suno"));
        assert_eq!(d.ai_created_at.as_deref(), Some("2026-07-09T07:46:46Z"));
        assert_eq!(
            d.ai_song_id.as_deref(),
            Some("246ed8b5-2a7c-4a17-bf9c-a4ff248f98fb")
        );
    }

    #[test]
    fn parses_sidecar_json_prompt() {
        let json: serde_json::Value = serde_json::json!({
            "id": "abc-123",
            "major_model_version": "v4.5",
            "metadata": {
                "gpt_description_prompt": "dark synthwave ballad with analog warmth",
                "tags": "synthwave, dark pop, analog"
            }
        });
        let mut d = TrackDetails::default();
        extract_sidecar_json(&json, &mut d);
        assert_eq!(d.ai_song_id.as_deref(), Some("abc-123"));
        assert_eq!(d.ai_model.as_deref(), Some("v4.5"));
        assert_eq!(
            d.explicit_prompt.as_deref(),
            Some("dark synthwave ballad with analog warmth")
        );
        assert_eq!(d.style_tags, vec!["synthwave", "dark pop", "analog"]);
    }

    #[test]
    fn supports_mp3_flac_wav_and_decodes_real_wav() {
        assert!(is_supported_audio_file(Path::new("song.mp3")));
        assert!(is_supported_audio_file(Path::new("song.FLAC")));
        assert!(is_supported_audio_file(Path::new("song.wav")));
        assert!(is_supported_audio_file(Path::new("song.ogg")));
        assert!(is_supported_audio_file(Path::new("song.m4a")));
        assert!(!is_supported_audio_file(Path::new("notes.txt")));

        // Build a valid 1-second 44.1kHz mono 16-bit PCM WAV file in temp dir
        let sample_rate: u32 = 44_100;
        let num_samples: usize = sample_rate as usize / 4; // 0.25s
        let data_bytes = (num_samples * 2) as u32;
        let riff_size = 36 + data_bytes;

        let mut wav = Vec::with_capacity((44 + data_bytes) as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&riff_size.to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // Mono
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        for i in 0..num_samples {
            let t = i as f32 / sample_rate as f32;
            let sample = ((2.0 * std::f32::consts::PI * 440.0 * t).sin() * 12000.0) as i16;
            wav.extend_from_slice(&sample.to_le_bytes());
        }

        let tmp_wav = std::env::temp_dir().join("nanoamp_test_tone.wav");
        std::fs::write(&tmp_wav, &wav).expect("write test wav");

        let summary = read_track_summary(&tmp_wav);
        assert_eq!(summary.format_badge, "WAV");
        assert_eq!(summary.sample_rate_hz, 44_100);
        assert_eq!(summary.channels, 1);
        assert!(summary.duration.as_millis() >= 200);

        // Verify rodio/symphonia decodes the WAV cleanly
        let file = std::fs::File::open(&tmp_wav).expect("open test wav");
        let decoder = rodio::Decoder::new(std::io::BufReader::new(file))
            .expect("rodio must decode WAV");
        use rodio::Source;
        assert_eq!(decoder.sample_rate().get(), 44_100);
        assert_eq!(decoder.channels().get(), 1);

        let _ = std::fs::remove_file(&tmp_wav);
    }

    #[test]
    fn maps_lofty_item_keys_to_labels() {
        assert_eq!(lofty_item_key_name(ItemKey::Lyrics), "LYRICS");
        assert_eq!(lofty_item_key_name(ItemKey::UnsyncLyrics), "LYRICS");
        assert_eq!(lofty_item_key_name(ItemKey::Comment), "COMMENT");
        assert_eq!(lofty_item_key_name(ItemKey::AudioSourceUrl), "WOAS");
    }

    #[test]
    fn decodes_c2pa_cbor_claims() {
        // CBOR map {"providerName": "Suno", "systemVersion": "v4.5", "verified": true, "n": -5}
        let mut payload = Vec::new();
        payload.push(0xa4); // map(4)
        for (k, v_bytes) in [
            ("providerName", {
                let mut v = vec![0x64];
                v.extend_from_slice(b"Suno");
                v
            }),
            ("systemVersion", {
                let mut v = vec![0x64];
                v.extend_from_slice(b"v4.5");
                v
            }),
            ("verified", vec![0xf5]), // true
            ("n", vec![0x24]),        // -5
        ] {
            payload.push(0x60 | (k.len() as u8));
            payload.extend_from_slice(k.as_bytes());
            payload.extend_from_slice(&v_bytes);
        }
        let val = decode_cbor(&payload).expect("valid CBOR map");
        let mut assertions = BTreeMap::new();
        let mut d = TrackDetails::default();
        extract_c2pa_cbor("c2pa.claim", &val, &mut assertions, &mut d);
        assert_eq!(d.ai_provider.as_deref(), Some("Suno"));
        assert_eq!(d.ai_model.as_deref(), Some("v4.5"));
        assert_eq!(
            assertions.get("c2pa.claim.verified").map(String::as_str),
            Some("true")
        );
        assert_eq!(
            assertions.get("c2pa.claim.n").map(String::as_str),
            Some("-5")
        );
    }

    #[test]
    fn parses_replay_gain_and_lrc_and_writes_tags() {
        assert_eq!(parse_replay_gain_db("-6.5 dB"), Some(-6.5));
        assert_eq!(parse_replay_gain_db("+2.25 db"), Some(2.25));
        assert_eq!(parse_replay_gain_db("invalid"), None);

        let lrc = "\
[offset:+500]
[00:10.00]First line
[00:12.50][01:02.25]Chorus line
[00:05.00]Intro line";
        let lines = parse_lrc_text(lrc);
        assert_eq!(lines.len(), 4);
        assert!((lines[0].time_secs - 5.5).abs() < 0.01);
        assert_eq!(lines[0].text, "Intro line");
        assert!((lines[1].time_secs - 10.5).abs() < 0.01);
        assert!((lines[2].time_secs - 13.0).abs() < 0.01);
        assert_eq!(lines[2].text, "Chorus line");
        assert!((lines[3].time_secs - 62.75).abs() < 0.01);
        assert_eq!(lines[3].text, "Chorus line");

        // Write & read back tags on a synthetic MP3 file
        let tmp = std::env::temp_dir().join(format!(
            "nanoamp_tag_edit_{}.mp3",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut fake_mp3 = Vec::with_capacity(417 * 12);
        for _ in 0..12 {
            fake_mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
            fake_mp3.extend_from_slice(&[0u8; 413]);
        }
        std::fs::write(&tmp, &fake_mp3).unwrap();

        let edited = EditableTags {
            title: "Midnight Signal".to_string(),
            artist: "NanoWave".to_string(),
            album: "Neon Dreams".to_string(),
            genre: "Synthwave".to_string(),
            year: Some(2026),
            comment: "Edited in NanoAmp".to_string(),
        };
        write_track_tags(&tmp, &edited).expect("write_track_tags should succeed");
        let details = read_track_details(&tmp);
        assert_eq!(details.title, "Midnight Signal");
        assert_eq!(details.artist, "NanoWave");
        assert_eq!(details.album, "Neon Dreams");
        assert_eq!(details.genre.as_deref(), Some("Synthwave"));
        assert_eq!(details.year.as_deref(), Some("2026"));
        assert_eq!(details.comment.as_deref(), Some("Edited in NanoAmp"));

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    #[ignore]
    fn real_folder_smoke_test() {
        fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    collect(&p, out);
                } else if p.is_file() && is_supported_audio_file(&p) {
                    out.push(p);
                }
            }
        }
        let dir = std::env::var("NANOAMP_TEST_DIR")
            .unwrap_or_else(|_| r"D:\youtube\mp3\mp3".to_string());
        let start = std::time::Instant::now();
        let mut files = Vec::new();
        collect(Path::new(&dir), &mut files);
        files.sort();
        assert!(!files.is_empty(), "No audio files found in {dir}");

        let mut with_model = 0usize;
        let mut with_style = 0usize;
        let mut with_lyrics = 0usize;
        let mut with_c2pa = 0usize;
        let mut with_cover = 0usize;
        let mut models = std::collections::BTreeMap::<String, usize>::new();

        for (i, path) in files.iter().enumerate() {
            let s = read_track_summary(path);
            if let Some(m) = &s.ai_model {
                with_model += 1;
                *models.entry(m.clone()).or_default() += 1;
            }
            if s.style_preview.is_some() {
                with_style += 1;
            }
            if s.has_prompt_or_lyrics {
                with_lyrics += 1;
            }
            // Also verify full details on first 3 files
            if i < 3 {
                let d = read_track_details(path);
                if d.c2pa_present {
                    with_c2pa += 1;
                }
                if d.cover_art.is_some() {
                    with_cover += 1;
                }
                println!(
                    "SAMPLE [{i}] {} | title={} | artist={} | model={:?} | url={:?} | styles={} | prod={} | neg={} | dirs={} | c2pa_fields={} | cover={}B",
                    d.file_name,
                    d.title,
                    d.artist,
                    d.ai_model,
                    d.source_url,
                    d.style_tags.len(),
                    d.production_notes.len(),
                    d.negative_tags.len(),
                    d.arrangement_directives.len(),
                    d.c2pa_fields.len(),
                    d.cover_art.as_ref().map(|b| b.len()).unwrap_or(0)
                );
            }
        }
        println!(
            "SCANNED {} files in {:?} | with_model={} | with_style={} | with_prompt_or_lyrics={} | sample_c2pa={}/3 | sample_cover={}/3 | models={:?}",
            files.len(),
            start.elapsed(),
            with_model,
            with_style,
            with_lyrics,
            with_c2pa,
            with_cover,
            models
        );
    }
}
