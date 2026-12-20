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
      badge_mono: "Single Mono-EXE (~6.1 MB)",
      badge_deps: "Zero External Dependencies",
      badge_cpu: "No Dedicated GPU Needed",
      hero_title:
        'Classic Winamp Spirit.<br /><span class="accent-green">Pure Rust Speed.</span><br /><span class="accent-amber">Live Radio &amp; AI Tags Built In.</span>',
      hero_lead:
        "Drop one tiny standalone binary anywhere and play your MP3/FLAC/WAV library or stream 470+ curated Internet radio stations — complete with a lock-free 10-band Graphic EQ, live spectrum analyzer, 10 languages, and Suno/Udio AI prompt & C2PA provenance inspection.",
      cta_download: "Download NanoAmp",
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
      f2_title: "Built-In Internet Radio (RAD)",
      f2_desc:
        "HTTP/HTTPS (OS-native TLS / <code>rustls</code>) streaming for Icecast, SHOUTcast (including legacy <code>ICY 200 OK</code>), MP3, AAC/ADTS, OGG, FLAC, <code>.pls</code>, <code>.m3u</code>, and HLS <code>.m3u8</code>/<code>.ts</code> with live ICY song titles.",
      f3_title: "Suno, Udio & C2PA Inspector",
      f3_desc:
        "Inspects prompts, <code>[Style]</code>, <code>[Production]</code>, <code>[Negative tags]</code>, highlighted lyrics, embedded cover art, <code>WOAS</code> Suno links, sidecar <code>.json</code>/<code>.txt</code>, and pure-Rust C2PA manifests.",
      f4_title: "10-Band EQ & Live FFT Visualizer",
      f4_desc:
        "Classic Winamp bands (60 Hz – 16 kHz) + Preamp powered by lock-free RBJ peaking biquads, soft <code>tanh</code> anti-clipping limiter, 10 presets, 20-band spectrum analyzer & oscilloscope — active on files and radio.",
      f5_title: "Frameless, Transparent & Multi-Monitor",
      f5_desc:
        "Borderless chassis with smooth negative-X/mixed-DPI multi-monitor dragging, <code>0%–100%</code> opacity slider, Windowshade mini-bar (<code>Ctrl+W</code>), Always on Top (<code>Ctrl+A</code>), and live <strong>NanoAmp</strong> / <strong>Classic</strong> themes.",
      f6_title: "Device Selector & Disconnect Watchdog",
      f6_desc:
        "Pick any output device via <code>OUT:</code>. An isolated background audio thread with a sample-heartbeat watchdog recovers automatically to System Default if Bluetooth/USB headphones disconnect — zero UI freezes.",
      radio_heading: "Tune In Worldwide — Offline Ready, One-Click Sync",
      radio_desc:
        'NanoAmp ships with a curated snapshot of <a href="https://github.com/deroverda/recommended-radio-streams" target="_blank" rel="noopener noreferrer">deroverda/recommended-radio-streams</a> (CC0 public domain) so 470+ independent, underground, ambient, electronic, jazz, classical, rock, and chiptune stations are ready immediately on launch.',
      radio_li1:
        "<strong>One-Click ↻ SYNC</strong> fetches all 16 updated per-genre playlists straight from GitHub and caches them locally.",
      radio_li2:
        "<strong>+ URL Import</strong> adds any direct Icecast/SHOUTcast/HLS stream or remote <code>.m3u</code> / <code>.pls</code> playlist.",
      radio_li3:
        "<strong>Dedicated Radio Favorites (★)</strong> with instant <code>FAV</code> filter & shuffle rotation.",
      radio_li4:
        "<strong>Live ICY Metadata</strong> scrolls the playing song title in the LCD marquee and links directly to each station's homepage.",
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
      sc_shade: "Windowshade Mini-Bar",
      sc_ontop: "Always on Top",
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
      badge_mono: "Mono-EXE Singolo (~6,1 MB)",
      badge_deps: "Zero Dipendenze Esterne",
      badge_cpu: "Nessuna GPU Dedicata",
      hero_title:
        'Spirito Winamp Classico.<br /><span class="accent-green">Velocità Pure Rust.</span><br /><span class="accent-amber">Radio Live &amp; Tag AI Integrati.</span>',
      hero_lead:
        "Copia un solo eseguibile leggerissimo ovunque e ascolta la tua libreria MP3/FLAC/WAV oppure 470+ radio streaming curate — con EQ grafico a 10 bande lock-free, spettro in tempo reale, 10 lingue e ispettore prompt AI (Suno/Udio) & C2PA.",
      cta_download: "Scarica NanoAmp",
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
      f2_title: "Radio Streaming Integrata (RAD)",
      f2_desc:
        "Streaming HTTP/HTTPS (TLS nativo OS / <code>rustls</code>) per Icecast, SHOUTcast (inclusi <code>ICY 200 OK</code>), MP3, AAC/ADTS, OGG, FLAC, <code>.pls</code>, <code>.m3u</code> e HLS <code>.m3u8</code>/<code>.ts</code> con titoli ICY in diretta.",
      f3_title: "Ispettore Suno, Udio & C2PA",
      f3_desc:
        "Estrae prompt, <code>[Style]</code>, <code>[Production]</code>, <code>[Negative tags]</code>, testi evidenziati, copertine, link Suno <code>WOAS</code>, sidecar <code>.json</code>/<code>.txt</code> e manifesti C2PA in pure Rust.",
      f4_title: "EQ 10 Bande & Spettro FFT Live",
      f4_desc:
        "Bande classiche Winamp (60 Hz – 16 kHz) + Preamp con filtri biquad RBJ lock-free, limiter morbido <code>tanh</code>, 10 preset, spettro a 20 bande e oscilloscopio — attivi su file locali e radio live.",
      f5_title: "Senza Bordi, Trasparente & Multi-Monitor",
      f5_desc:
        "Finestra borderless fluida su setup multi-monitor (anche DPI misti e schermi a sinistra), trasparenza <code>0%–100%</code>, Windowshade (<code>Ctrl+W</code>), Always on Top (<code>Ctrl+A</code>) e doppio tema <strong>NanoAmp</strong> / <strong>Classic</strong>.",
      f6_title: "Scelta Uscita Audio & Recovery",
      f6_desc:
        "Scegli qualsiasi uscita audio da <code>OUT:</code>. Un thread audio isolato con watchdog rileva automaticamente le disconnessioni Bluetooth/USB e passa al device di sistema senza bloccare mai l'interfaccia.",
      radio_heading: "Sintonizzati nel Mondo — Subito Pronto, Aggiornamento in 1 Click",
      radio_desc:
        'NanoAmp integra uno snapshot curato di <a href="https://github.com/deroverda/recommended-radio-streams" target="_blank" rel="noopener noreferrer">deroverda/recommended-radio-streams</a> (pubblico dominio CC0): oltre 470 radio indipendenti, ambient, elettronica, jazz, classica, rock e chiptune pronte subito all\'avvio.',
      radio_li1:
        "<strong>↻ AGGIORNA in 1 Click</strong> scarica le 16 playlist per genere aggiornate direttamente da GitHub e le salva in cache locale.",
      radio_li2:
        "<strong>+ URL</strong> aggiunge qualsiasi stream Icecast/SHOUTcast/HLS o playlist remota <code>.m3u</code> / <code>.pls</code>.",
      radio_li3:
        "<strong>Preferiti Radio dedicati (★)</strong> con filtro <code>FAV</code> e rotazione shuffle.",
      radio_li4:
        "<strong>Metadati ICY Live</strong> con il brano in onda che scorre nel display LCD e link al sito ufficiale della stazione.",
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
      sc_shade: "Barra Windowshade",
      sc_ontop: "Sempre in primo piano",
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
