# AI Prompt, Tag & C2PA Metadata Guide

NanoAmp inspects audio files deeply to surface both standard music metadata and AI generation metadata embedded by **Suno**, **Udio**, **Riffusion**, custom downloaders, and C2PA provenance manifests.

## Supported Audio Formats
`MP3`, `FLAC`, `WAV`, `OGG`, `M4A`, `AAC`, `OPUS`.

## What NanoAmp Extracts

### 1. Standard ID3v2 / Vorbis / MP4 Tags
| Frame / Tag | Usage in NanoAmp |
|---|---|
| `TIT2` / Title | Track title (falls back to filename stem if absent) |
| `TPE1` / Artist | Artist / creator handle |
| `TALB` / Album | Album name |
| `TCON` / Genre | Genre / fallback style preview |
| `TDRC` / `TYER` | Year / recording date |
| `TSSE` | Encoder (e.g. `Lavf60.16.100`) |
| `APIC` / Picture | Embedded cover artwork displayed in the deck and inspector |

### 2. Suno & AI Service Tags
| Frame | Typical Suno / AI Content | Extracted Fields |
|---|---|---|
| `WOAS` / `WXXX` | `https://suno.com/song/<uuid>` | Direct clickable `Suno ↗` button, inferred AI provider & song ID |
| `COMM` | `made with suno; created=2026-07-09T07:44:18Z; id=<uuid>` | AI provider, creation timestamp, song ID |
| `TXXX` | Custom keys: `prompt`, `gpt_description_prompt`, `style`, `tags`, `negative_tags`, `model`, `comment` | Prompt, style chips, negative tags, model version |
| `USLT` | Full lyrics with inline bracketed directives | Structured prompt cards + syntax-highlighted lyrics |

### 3. Inline Suno Prompt Directives (from `USLT`)
NanoAmp automatically parses bracketed directives placed in `USLT` lyrics:
- `[Style: ...]` / `[Genre: ...]` -> **Style / Genre Tags** (amber chips)
- `[Production: ...]` / `[Mix: ...]` / `[FX: ...]` -> **Production / Mix / FX** (cyan chips)
- `[Negative tags: ...]` / `[Exclude: ...]` -> **Negative Tags** (red chips)
- `[Mood: ...]`, `[Tempo: ...]`, `[BPM: ...]`, `[Key: ...]`, `[Instruments: ...]`, `[Vocal: ...]` -> **Extra Prompt Attributes**
- Section & arrangement cues (`[Intro: Slow needle drop, vinyl crackle]`, `[Verse 1 - Palm-muted Guitars]`, `[Guitar Solo: ...]`) -> **Arrangement Directives** list and highlighted in the **Lyrics** tab.

### 4. Embedded C2PA Provenance (`GEOB` / `application/c2pa`)
Many Suno exports embed an ISO BMFF **JUMBF** manifest store inside an ID3v2 `GEOB` frame (`mime = application/c2pa`).

NanoAmp includes a pure-Rust JUMBF box walker + minimal RFC 8949 CBOR decoder (zero external CBOR crate) that parses C2PA assertions without external native libraries:
- `com.suno.provenance`:
  - `providerName` (e.g. `Suno, Inc.`)
  - `systemName` (e.g. `Suno`)
  - `systemVersion` (exact model engine, e.g. `chirp-auk-turbo-t2`, `chirp-goose-t1`, `chirp-v4-h-s-32`, `chirp-v3p5-engine-s-8`)
  - `createdAt`
  - `contentId`
- `c2pa.actions.v2` (`c2pa.created`, `trainedAlgorithmicMedia`)
- `c2pa.claim.v2` (`claim_generator_info`)

All decoded C2PA assertions are visible under the **TAG & C2PA** tab.

### 5. Sidecar Files (`.json` / `.txt`)
If a downloader saves metadata next to `<song>.mp3`, NanoAmp automatically checks for:
1. `<song>.json`
2. `<song>.suno.json`
3. `<song>.info.json`
4. `<song>.prompt.txt`
5. `<song>.txt`

For JSON sidecars, NanoAmp recursively reads fields such as `prompt`, `gpt_description_prompt`, `tags`, `style`, `negative_tags`, `major_model_version`, `model_name`, `created_at`, `id`, and `lyrics` (including nested `metadata` objects). Tracks with detected sidecar files are marked with a `[DOC]` badge in the playlist.

### 6. Synchronized Karaoke Lyrics (`.lrc` / `SYLT`), LRCLIB & Inline Tag Editing (`Alt+3`)
- **`.lrc` & ID3v2 `SYLT`**: NanoAmp automatically parses sidecar `<song>.lrc` files (supporting `[mm:ss.xx]`, `[mm:ss.xxx]`, multi-timestamp chorus lines, and `[offset:±ms]`) as well as embedded ID3v2 `SYLT` frames, highlighting the active line in real time with click-to-seek.
- **Online Lyrics via LRCLIB (`lrclib.net`, Zero API Key)**:
  - For **local files** without synced lyrics, click **`FETCH LYRICS`** in the `LYRICS` tab to fetch synced or plain lyrics from LRCLIB (immediately enabling live karaoke) and click **`SAVE .LRC`** to write `<song>.lrc` permanently next to the audio file.
  - For **live Internet radio**, open **`LYRICS`** or **`HISTORY`** in the Live Radio Card to view auto-updating lyrics for the track currently on air or any recently played song.
- **ReplayGain**: Parses `REPLAYGAIN_TRACK_GAIN` (with `REPLAYGAIN_ALBUM_GAIN` fallback) from ID3v2 `TXXX`, Vorbis comments, and MP4 freeform atoms to normalize loudness cleanly when `RG` is enabled.
- **Inline Tag Editor (`Alt+3`)**: Edit `Title`, `Artist`, `Album`, `Genre`, `Year`, and `Comment` directly in the `TAGS & C2PA` tab via `lofty` (automatically releasing and re-opening the file handle on Windows when editing the currently playing track).
- **Live Radio `● REC` Tagging & `APIC` Cover Embedding**: Recorded MP3s automatically receive ID3v2 tags (`Title`, `Artist`, `Album`, `Genre`, `Year`, `Comment`) plus embedded `APIC` (`CoverFront`) artwork fetched from iTunes/Deezer when `ART` is enabled.
