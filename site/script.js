// NanoAmp GitHub Pages Interactive Controls (Zero Dependencies)

(function () {
  "use strict";

  // 1. Live Skin Toggle (NanoAmp Brushed Metal <-> NanoAmp Classic Winamp 2.x)
  const htmlEl = document.documentElement;
  const skinToggle = document.getElementById("skin-toggle");
  const skinLabel = document.getElementById("skin-label");
  let currentSkin = "nanoamp";

  function applySkin(skin) {
    currentSkin = skin;
    htmlEl.setAttribute("data-theme", skin);
    skinLabel.textContent = skin === "classic" ? "CLASSIC" : "NANO";
  }

  skinToggle.addEventListener("click", () => {
    applySkin(currentSkin === "nanoamp" ? "classic" : "nanoamp");
  });

  // 2. Interactive Screenshot Tabs + Lightbox
  const shots = {
    theme: {
      src: "assets/screenshots/nanoamp-theme.png",
      alt: "NanoAmp brushed-metal theme — Main Deck, 10-Band EQ, Lyrics & Playlist",
    },
    classic: {
      src: "assets/screenshots/nanoamp-classic.png",
      alt: "NanoAmp Classic Winamp 2.x Tribute theme",
    },
    shade: {
      src: "assets/screenshots/nanoamp-windowshade.png",
      alt: "NanoAmp Windowshade compact mini-bar",
    },
  };

  const previewImg = document.getElementById("preview-img");
  const shotTabs = document.querySelectorAll(".shot-tab");
  const lightbox = document.getElementById("lightbox");
  const lightboxImg = document.getElementById("lightbox-img");
  const lightboxClose = document.getElementById("lightbox-close");
  const zoomBtn = document.getElementById("zoom-btn");

  shotTabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      const key = tab.getAttribute("data-shot");
      if (!shots[key]) return;
      shotTabs.forEach((t) => {
        t.classList.remove("active");
        t.setAttribute("aria-selected", "false");
      });
      tab.classList.add("active");
      tab.setAttribute("aria-selected", "true");
      previewImg.src = shots[key].src;
      previewImg.alt = shots[key].alt;
    });
  });

  function openLightbox() {
    lightboxImg.src = previewImg.src;
    lightboxImg.alt = previewImg.alt;
    lightbox.hidden = false;
  }

  function closeLightbox() {
    lightbox.hidden = true;
  }

  previewImg.addEventListener("click", openLightbox);
  zoomBtn.addEventListener("click", openLightbox);
  lightboxClose.addEventListener("click", closeLightbox);
  lightbox.addEventListener("click", (e) => {
    if (e.target === lightbox) closeLightbox();
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !lightbox.hidden) closeLightbox();
  });

  // 3. Copy Build Command
  const copyBtn = document.getElementById("copy-cmd-btn");
  const buildCmd = document.getElementById("build-cmd");
  copyBtn.addEventListener("click", () => {
    if (!navigator.clipboard) return;
    navigator.clipboard.writeText(buildCmd.textContent.trim()).then(() => {
      const prev = copyBtn.textContent;
      copyBtn.textContent = currentLang === "it" ? "COPIATO!" : "COPIED!";
      setTimeout(() => {
        copyBtn.textContent = prev;
      }, 1600);
    });
  });

  // 4. Lightweight Animated Winamp 20-Band Spectrum & Oscilloscope LCD Canvas
  const canvas = document.getElementById("vis-canvas");
  const ctx = canvas.getContext("2d");
  const lcdDemo = document.getElementById("lcd-demo");
  const visModeLabel = document.getElementById("vis-mode-label");
  const BARS = 20;
  const SEGS = 12;
  const levels = new Float32Array(BARS);
  const peaks = new Float32Array(BARS);
  let visMode = 0; // 0 = Spectrum, 1 = Oscilloscope
  let phase = 0;

  lcdDemo.addEventListener("click", () => {
    visMode = (visMode + 1) % 2;
    visModeLabel.textContent = visMode === 0 ? "SPEC" : "OSC";
  });

  function drawVisualizer() {
    const w = canvas.width;
    const h = canvas.height;
    ctx.clearRect(0, 0, w, h);

    const isClassic = currentSkin === "classic";
    const cLow = isClassic ? "#1eff2c" : "#00ec68";
    const cMid = "#ffc642";
    const cHigh = "#ff5656";
    const cUnlit = isClassic ? "rgba(0,0,0,0)" : "rgba(28, 86, 62, 0.22)";

    phase += 0.055;

    if (visMode === 0) {
      const gap = 3;
      const barW = (w - gap * (BARS + 1)) / BARS;
      const segH = (h - 6) / SEGS;

      for (let i = 0; i < BARS; i++) {
        const target =
          0.18 +
          0.35 * Math.abs(Math.sin(phase * 1.15 + i * 0.42)) +
          0.28 * Math.abs(Math.cos(phase * 0.72 - i * 0.28)) +
          0.16 * Math.abs(Math.sin(phase * 2.1 + i * 0.85));
        const weighted = target * (1.0 - (i / BARS) * 0.25);
        levels[i] = levels[i] * 0.72 + weighted * 0.28;
        if (levels[i] > peaks[i]) {
          peaks[i] = levels[i];
        } else {
          peaks[i] = Math.max(0, peaks[i] - 0.009);
        }

        const lit = Math.round(levels[i] * SEGS);
        const x = gap + i * (barW + gap);
        for (let s = 0; s < SEGS; s++) {
          const y = h - 3 - (s + 1) * segH;
          if (s < lit) {
            const frac = s / SEGS;
            ctx.fillStyle = frac > 0.78 ? cHigh : frac > 0.54 ? cMid : cLow;
            ctx.fillRect(x, y, barW, Math.max(1.5, segH - 1.5));
          } else if (!isClassic) {
            ctx.fillStyle = cUnlit;
            ctx.fillRect(x, y, barW, Math.max(1.5, segH - 1.5));
          }
        }
        const py = h - 3 - peaks[i] * (h - 6);
        ctx.fillStyle = "#e8fff2";
        ctx.fillRect(x, py - 1.5, barW, 2);
      }
    } else {
      ctx.strokeStyle = "rgba(0, 236, 104, 0.22)";
      ctx.beginPath();
      ctx.moveTo(0, h / 2);
      ctx.lineTo(w, h / 2);
      ctx.stroke();

      ctx.strokeStyle = cLow;
      ctx.lineWidth = 2;
      ctx.beginPath();
      for (let x = 0; x <= w; x += 3) {
        const t = x / w;
        const env = Math.sin(t * Math.PI);
        const y =
          h / 2 -
          env *
            (Math.sin(t * 18 + phase * 2.6) * 14 +
              Math.sin(t * 37 - phase * 1.9) * 7);
        if (x === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
    }

    requestAnimationFrame(drawVisualizer);
  }
  requestAnimationFrame(drawVisualizer);

  // 5. Dynamic GitHub Latest Release Tag Lookup (graceful fallback)
  fetch("https://api.github.com/repos/matteobaccan/NanoAmp/releases/latest")
    .then((r) => (r.ok ? r.json() : null))
    .then((rel) => {
      if (!rel || !rel.tag_name) return;
      const badge = document.getElementById("version-badge");
      if (badge) badge.textContent = rel.tag_name;
      const dlBtn = document.getElementById("download-btn");
      if (dlBtn && rel.html_url) dlBtn.href = rel.html_url;
    })
    .catch(() => {});

  // 6. Instant EN / IT Language Switcher (Default: English)
  const I18N = {
    en: {
      nav_features: "Features",
      nav_radio: "Radio",
      nav_ai: "AI & C2PA",
      nav_shortcuts: "Shortcuts",
      nav_download: "Download",
      nav_webplayer: "▶ Web Player",
      badge_mono: "Single Mono-EXE (~6.6 MB)",
      badge_deps: "Zero External Dependencies",
      badge_cpu: "No Dedicated GPU Needed",
      hero_title:
        'Classic Winamp Spirit.<br /><span class="accent-green">Pure Rust Speed.</span><br /><span class="accent-amber">50,000+ Radio, REC &amp; AI Tags Built In.</span>',
      hero_lead:
        "Drop one tiny standalone binary anywhere and play your MP3/FLAC/WAV library or stream & record 470+ curated & 50,000+ RadioBrowser Internet radio stations — complete with live cover art + APIC REC tagging, LRCLIB lyrics, Global Media Keys, 10-band EQ, ReplayGain, speed control, System Tray, 10 languages, and Suno/Udio AI prompt & C2PA inspection.",
      cta_download: "Download NanoAmp",
      cta_webplayer: "▶ Try Web Player",
      cta_github: "View on GitHub",
      cta_build: "Build from Source",
      shot_nano: "NanoAmp Metal",
      shot_classic: "NanoAmp Classic",
      shot_shade: "Windowshade",
      zoom_hint: "Click to enlarge ⤢",
      stat_exe: "Single Mono-EXE · 0 External DLLs",
      stat_radio: "Curated Radio Stations · 16 Genres",
      stat_eq: "Lock-Free Graphic EQ + Soft Limiter",
      stat_i18n: "Built-in Languages · Instant Switch",
      feat_heading: "Everything You Loved About Winamp — Rebuilt in Pure Rust",
      feat_sub:
        "Designed to stay tiny, instant, portable, and unobtrusive across Windows, macOS, and Linux.",
      f1_title: "Zero Dependencies & Portable",
      f1_desc:
        "Statically linked native binary — no FFmpeg, no VLC, no Electron, no WebView2, no VC++ runtime DLLs. Drop an empty <code>.portable</code> file next to <code>nanoamp.exe</code> to run 100% from a USB stick.",
      f2_title: "Radio Pro, Cover Art & Lossless ● REC",
      f2_desc:
        "470+ curated CC0 stations + <strong>50,000+ RadioBrowser Online search (HQ/FLAC)</strong>, Auto-Reconnect, chained <code>Ogg-FLAC</code>, HTTP/S Proxy, live Cover Art + <strong>APIC &amp; ID3v2</strong> embedding in lossless <code>● REC</code> (<strong>±20s Auto-Split</strong>).",
      f3_title: "AI Inspector, LRCLIB Lyrics & Tag Editor",
      f3_desc:
        "Extracts Suno/Udio prompts, <code>[Style]</code>, <code>[Negative tags]</code>, C2PA provenance, <strong>.lrc / SYLT synced karaoke lyrics</strong> + <strong>LRCLIB online fetch (SAVE .LRC)</strong>, Radio History, and inline <code>Alt+3</code> tag editing.",
      f4_title: "10-Band EQ, ReplayGain & Speed",
      f4_desc:
        "Lock-free 10-band RBJ EQ + custom presets (<code>SAVE/DEL</code>), soft 25ms fade, <strong>ReplayGain</strong>, <code>0.5x–2.0x</code> playback speed, <strong>A-B Loop</strong>, and <strong>Sleep Timer (ZZZ)</strong> with 10s fade-out.",
      f5_title: "Global Media Keys, Tray & Magnetic Snap",
      f5_desc:
        "Borderless multi-monitor chrome with <strong>14px Magnetic Edge Snap</strong> &amp; Windowshade Dock (<code>↑/↓</code>), <code>0%–100%</code> opacity, native Windows <strong>System Tray</strong> (red <code>REC</code> LED), <strong>Global Media Keys (K)</strong>, <code>SEL</code> loop &amp; <code>Q</code> queue.",
      f6_title: "Decoupled Output & Watchdog",
      f6_desc:
        "Switch <code>OUT:</code> audio devices live without dropping radio streams or splitting active recordings. Isolated audio worker with heartbeat watchdog recovers automatically if Bluetooth/USB disconnects.",
      radio_heading: "Tune In Worldwide — Offline Ready, One-Click Sync",
      radio_desc:
        'NanoAmp ships with a curated snapshot of <a href="https://github.com/deroverda/recommended-radio-streams" target="_blank" rel="noopener noreferrer">deroverda/recommended-radio-streams</a> (CC0 public domain) so 470+ independent, underground, ambient, electronic, jazz, classical, rock, and chiptune stations are ready immediately on launch.',
      radio_li1:
        "<strong>One-Click ↻ SYNC</strong> fetches all 16 updated per-genre playlists straight from GitHub and caches them locally.",
      radio_li2:
        "<strong>+ URL Import</strong> adds any direct Icecast/SHOUTcast/HLS stream or remote <code>.m3u</code> / <code>.pls</code> playlist.",
      radio_li3:
        "<strong>Lossless ● REC Recorder</strong> with bidirectional <code>±20s</code> <code>SPLIT: AUTO</code> (handles early & late ICY titles), per-station <code>+Ns</code> delay, <code>MAX:</code> rotation, and automatic ID3v2 tags.",
      radio_li4:
        "<strong>Decoupled LiveRadioFeed & Favorites (★)</strong> — switch <code>OUT:</code> devices without breaking REC, with live ICY marquee and homepage links.",
      ai_heading: "Built for Modern AI Music Libraries",
      ai_desc:
        "Generating tracks with Suno, Udio, or Riffusion? NanoAmp scans hundreds of files in milliseconds and decodes every hidden metadata layer without leaving the player.",
      ai_li1:
        "<strong>Lyrics-First View</strong> with syntax-colored <code>[Style]</code>, <code>[Production]</code>, <code>[Negative tags]</code>, and arrangement cues.",
      ai_li2:
        "<strong>Pure-Rust C2PA Parser</strong> decodes <code>GEOB</code> JUMBF/CBOR manifests to reveal provider, exact model version, and creation timestamp.",
      ai_li3:
        "<strong>One-Click Prompt Copy</strong> & direct browser jump via <code>WOAS</code> source URLs plus automatic sidecar <code>.json</code>/<code>.txt</code> loading.",
      ai_li4:
        "<strong>Multi-Field Search</strong> — filter your entire folder by title, artist, lyrics, style tag, or AI model name.",
      keys_title: "CLASSIC WINAMP SHORTCUTS",
      sc_playpause: "Play / Pause",
      sc_prevnext: "Previous / Next Track or Radio",
      sc_stop: "Stop",
      sc_seek: "Seek ±5 seconds",
      sc_vol: "Volume ±5%",
      sc_op: "Window Opacity (0%–100%)",
      sc_jump: "Jump to File / Filter",
      sc_fav: "Toggle Favorite Star (★)",
      sc_sr: "Shuffle / Cycle Repeat",
      sc_queue: "Winamp Queue / Clear Queue",
      sc_ab: "A-B Loop (Set A / B / Clear)",
      sc_tagedit: "Inline ID3 / Tag Editor",
      sc_sleep: "Sleep Timer (ZZZ)",
      sc_shade: "Windowshade / Always on Top",
      sc_panels: "Toggle EQ / AI / Playlist",
      langs_title: "10 BUILT-IN LANGUAGES & FORMATS",
      langs_note:
        "Automatically detects your OS language on first launch and switches instantaneously at runtime with zero external translation files:",
      formats_title: "SUPPORTED AUDIO & STREAM FORMATS",
      dl_titlebar: "GET NANOAMP // WINDOWS · MACOS · LINUX",
      dl_heading: "Ready in Seconds",
      dl_desc:
        "Download a pre-built standalone binary from GitHub Releases, or compile NanoAmp yourself with Rust 1.100.1.",
      dl_releases: "GitHub Releases",
      dl_arch: "Architecture Docs",
      dl_meta: "Metadata & C2PA Guide",
      copy_btn: "COPY",
    },
    it: {
      nav_features: "Funzionalità",
      nav_radio: "Radio",
      nav_ai: "AI & C2PA",
      nav_shortcuts: "Scorciatoie",
      nav_download: "Download",
      nav_webplayer: "▶ Web Player",
      badge_mono: "Mono-EXE Singolo (~6,6 MB)",
      badge_deps: "Zero Dipendenze Esterne",
      badge_cpu: "Nessuna GPU Dedicata",
      hero_title:
        'Spirito Winamp Classico.<br /><span class="accent-green">Velocità Pure Rust.</span><br /><span class="accent-amber">50.000+ Radio, REC &amp; Tag AI Integrati.</span>',
      hero_lead:
        "Copia un solo eseguibile leggerissimo ovunque e ascolta la tua libreria MP3/FLAC/WAV oppure 470+ radio curate e 50.000+ stazioni RadioBrowser — con copertine live + APIC nei file ● REC, testi LRCLIB, tasti multimediali globali, EQ 10 bande, ReplayGain, System Tray, 10 lingue e ispettore AI & C2PA.",
      cta_download: "Scarica NanoAmp",
      cta_webplayer: "▶ Prova nel Browser",
      cta_github: "Apri su GitHub",
      cta_build: "Compila da Sorgente",
      shot_nano: "NanoAmp Metal",
      shot_classic: "NanoAmp Classic",
      shot_shade: "Windowshade",
      zoom_hint: "Clicca per ingrandire ⤢",
      stat_exe: "Mono-EXE · 0 DLL Esterne",
      stat_radio: "Radio Streaming · 16 Generi",
      stat_eq: "EQ Grafico Lock-Free + Limiter",
      stat_i18n: "Lingue Integrate · Cambio Live",
      feat_heading: "Tutto ciò che amavi di Winamp — Riscritto in Pure Rust",
      feat_sub:
        "Progettato per essere minuscolo, immediato, portabile e poco invasivo su Windows, macOS e Linux.",
      f1_title: "Zero Dipendenze e Portabile",
      f1_desc:
        "Binario nativo linkato staticamente — niente FFmpeg, VLC, Electron, WebView2 o DLL runtime. Crea un file vuoto <code>.portable</code> accanto a <code>nanoamp.exe</code> per usarlo al 100% da chiavetta USB.",
      f2_title: "Radio Pro, Cover Art & ● REC Lossless",
      f2_desc:
        "470+ radio curate CC0 + <strong>ricerca online RadioBrowser 50.000+ (HQ/FLAC)</strong>, Auto-Reconnect, <code>Ogg-FLAC</code> chained, Proxy HTTP/S, Cover Art live + embed <strong>APIC &amp; ID3v2</strong> in <code>● REC</code> (<strong>Auto-Split ±20s</strong>).",
      f3_title: "Ispettore AI, Testi LRCLIB & Editor Tag",
      f3_desc:
        "Estrae prompt Suno/Udio, <code>[Style]</code>, <code>[Negative tags]</code>, C2PA, <strong>testi karaoke .lrc / SYLT</strong> + <strong>ricerca online LRCLIB (SALVA .LRC)</strong>, cronologia radio ed editor tag <code>Alt+3</code>.",
      f4_title: "EQ 10 Bande, ReplayGain & Velocità",
      f4_desc:
        "EQ RBJ 10 bande lock-free + preset personalizzati (<code>SAVE/DEL</code>), soft fade 25ms, <strong>ReplayGain</strong>, velocità <code>0.5x–2.0x</code>, <strong>Loop A-B</strong> e <strong>Sleep Timer (ZZZ)</strong> con fade-out 10s.",
      f5_title: "System Tray, Multi-Selezione & Coda",
      f5_desc:
        "Finestra borderless multi-monitor, trasparenza <code>0%–100%</code>, <strong>System Tray</strong> Windows nativa con LED rosso <code>REC</code>, loop <code>SEL</code>, coda Winamp <code>Q</code>, menu <code>MISC</code> e ripresa all'avvio.",
      f6_title: "Uscita Disaccoppiata & Watchdog",
      f6_desc:
        "Cambia uscita audio <code>OUT:</code> in diretta senza interrompere la radio né spezzare la registrazione in corso. Thread audio isolato con watchdog per recupero automatico su disconnessioni Bluetooth/USB.",
      radio_heading: "Sintonizzati nel Mondo — Subito Pronto, Aggiornamento in 1 Click",
      radio_desc:
        'NanoAmp integra uno snapshot curato di <a href="https://github.com/deroverda/recommended-radio-streams" target="_blank" rel="noopener noreferrer">deroverda/recommended-radio-streams</a> (pubblico dominio CC0): oltre 470 radio indipendenti, ambient, elettronica, jazz, classica, rock e chiptune pronte subito all\'avvio.',
      radio_li1:
        "<strong>↻ AGGIORNA in 1 Click</strong> scarica le 16 playlist per genere aggiornate direttamente da GitHub e le salva in cache locale.",
      radio_li2:
        "<strong>+ URL</strong> aggiunge qualsiasi stream Icecast/SHOUTcast/HLS o playlist remota <code>.m3u</code> / <code>.pls</code>.",
      radio_li3:
        "<strong>Registratore ● REC Lossless</strong> con <code>SPLIT: AUTO</code> bidirezionale <code>±20s</code> (gestisce titoli in anticipo o ritardo), ritardo <code>+Ns</code> per stazione, rotazione <code>MAX:</code> e tag ID3v2 automatici.",
      radio_li4:
        "<strong>LiveRadioFeed Disaccoppiato & Preferiti (★)</strong> — cambi device <code>OUT:</code> senza resettare il REC, con titoli ICY live e link ai siti.",
      ai_heading: "Pensato per Librerie di Musica AI",
      ai_desc:
        "Crei brani con Suno, Udio o Riffusion? NanoAmp scansiona centinaia di file in millisecondi e decodifica ogni metadato nascosto direttamente nel player.",
      ai_li1:
        "<strong>Vista Testo predefinita</strong> con direttive <code>[Style]</code>, <code>[Production]</code>, <code>[Negative tags]</code> colorate.",
      ai_li2:
        "<strong>Parser C2PA Pure Rust</strong> decodifica <code>GEOB</code> JUMBF/CBOR mostrando provider, versione esatta del modello e data di creazione.",
      ai_li3:
        "<strong>Copia Prompt in 1 Click</strong>, apertura diretta su Suno via <code>WOAS</code> e lettura automatica dei file sidecar <code>.json</code>/<code>.txt</code>.",
      ai_li4:
        "<strong>Ricerca Multi-Campo</strong> — filtra tutta la cartella per titolo, artista, testo, stile o modello AI.",
      keys_title: "SCORCIATOIE CLASSICHE WINAMP",
      sc_playpause: "Play / Pausa",
      sc_prevnext: "Brano o Radio Prec. / Succ.",
      sc_stop: "Stop",
      sc_seek: "Avanti / Indietro ±5s",
      sc_vol: "Volume ±5%",
      sc_op: "Trasparenza (0%–100%)",
      sc_jump: "Cerca / Jump to File",
      sc_fav: "Preferito (★)",
      sc_sr: "Shuffle / Ripetizione",
      sc_queue: "Coda Winamp / Svuota coda",
      sc_ab: "Loop A-B (Imposta A / B / Off)",
      sc_tagedit: "Editor Tag ID3 inline",
      sc_sleep: "Sleep Timer (ZZZ)",
      sc_shade: "Windowshade / Sempre in primo piano",
      sc_panels: "Mostra/Nascondi EQ / AI / PL",
      langs_title: "10 LINGUE INTEGRATE & FORMATI",
      langs_note:
        "Rileva automaticamente la lingua del sistema operativo al primo avvio e cambia lingua istantaneamente a runtime senza file di traduzione esterni:",
      formats_title: "FORMATI AUDIO & STREAM SUPPORTATI",
      dl_titlebar: "OTTIENI NANOAMP // WINDOWS · MACOS · LINUX",
      dl_heading: "Pronto in Pochi Secondi",
      dl_desc:
        "Scarica il binario standalone dalle GitHub Releases oppure compila NanoAmp in autonomia con Rust 1.100.1.",
      dl_releases: "GitHub Releases",
      dl_arch: "Architettura",
      dl_meta: "Guida Metadati & C2PA",
      copy_btn: "COPIA",
    },
  };

  let currentLang = "en";
  const langToggle = document.getElementById("lang-toggle");
  const langLabel = document.getElementById("lang-label");

  function applyLang(lang) {
    currentLang = lang;
    htmlEl.lang = lang;
    langLabel.textContent = lang.toUpperCase();
    const dict = I18N[lang];
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      const key = el.getAttribute("data-i18n");
      if (dict[key]) {
        el.innerHTML = dict[key];
      }
    });
  }

  langToggle.addEventListener("click", () => {
    applyLang(currentLang === "en" ? "it" : "en");
  });
})();
