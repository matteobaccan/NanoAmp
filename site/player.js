// NanoAmp Web Player — Zero-Dependency HTML5 + Web Audio 10-Band EQ + Curated & RadioBrowser HTTPS Deck

(function () {
  "use strict";

  const EQ_FREQS = [60, 170, 310, 600, 1000, 3000, 6000, 12000, 14000, 16000];
  const EQ_LABELS = ["60", "170", "310", "600", "1K", "3K", "6K", "12K", "14K", "16K"];
  const EQ_PRESETS = {
    Flat: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    Rock: [5, 3, -1, -2, -1, 2, 4, 5, 5, 4],
    Pop: [-1, 2, 4, 5, 3, 0, -1, -1, 1, 2],
    Jazz: [3, 2, 1, 2, -1, -1, 0, 2, 3, 4],
    Classical: [0, 0, 0, 0, 0, 0, -2, -2, -2, -4],
    Electronic: [5, 4, 1, 0, -2, 2, 1, 3, 4, 5],
    "Bass Boost": [8, 6, 4, 2, 0, 0, 0, 0, 0, 0],
    Vocal: [-2, -2, 1, 4, 5, 4, 2, 0, -1, -2],
    Acoustic: [3, 2, 1, 1, 2, 1, 2, 3, 2, 1],
  };

  const COUNTRIES = [
    ["", "All countries"],
    ["IT", "Italy (IT)"],
    ["US", "United States (US)"],
    ["GB", "United Kingdom (GB)"],
    ["DE", "Germany (DE)"],
    ["FR", "France (FR)"],
    ["ES", "Spain (ES)"],
    ["PT", "Portugal (PT)"],
    ["BR", "Brazil (BR)"],
    ["NL", "Netherlands (NL)"],
    ["PL", "Poland (PL)"],
    ["TR", "Turkey (TR)"],
    ["RU", "Russia (RU)"],
    ["CH", "Switzerland (CH)"],
    ["CA", "Canada (CA)"],
    ["AU", "Australia (AU)"],
    ["JP", "Japan (JP)"],
  ];

  const RB_HOSTS = [
    "de1.api.radio-browser.info",
    "fi1.api.radio-browser.info",
    "at1.api.radio-browser.info",
  ];

  const SPEEDS = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

  const I18N = {
    en: {
      nav_home: "← Overview",
      nav_desktop: "Download Mono-EXE",
      btn_add_files: "+ FILES",
      drop_hint: "DROP AUDIO FILES TO ADD TO PLAYLIST",
      tab_radio: "RADIO",
      tab_files: "FILES",
      src_curated: "CURATED",
      src_online: "ONLINE (50K+)",
      btn_search: "SEARCH",
      qual_all: "ALL",
      btn_clear: "CLEAR",
      https_note: "Browser mode plays HTTPS streams & local files.",
      callout_title: "Want Lossless ● REC, HTTP/SHOUTcast/HLS & AI Prompt / C2PA Inspection?",
      callout_desc:
        "Browsers restrict HTTP streams, raw ICY metadata, and direct disk recording. Download the standalone ~6.5 MB Rust Mono-EXE for Windows, Linux, and macOS with zero dependencies.",
      callout_cta: "Download Desktop NanoAmp ↗",
    },
    it: {
      nav_home: "← Panoramica",
      nav_desktop: "Scarica Mono-EXE",
      btn_add_files: "+ FILE",
      drop_hint: "TRASCINA QUI FILE AUDIO PER AGGIUNGERLI ALLA PLAYLIST",
      tab_radio: "RADIO",
      tab_files: "FILE",
      src_curated: "CURATE",
      src_online: "ONLINE (50K+)",
      btn_search: "CERCA",
      qual_all: "TUTTE",
      btn_clear: "SVUOTA",
      https_note: "La versione browser riproduce stream HTTPS e file locali.",
      callout_title: "Vuoi ● REC lossless, stream HTTP/SHOUTcast/HLS e AI Prompt / C2PA?",
      callout_desc:
        "I browser bloccano stream HTTP, metadati ICY grezzi e registrazione su disco. Scarica il Mono-EXE Rust (~6.5 MB) per Windows, Linux e macOS senza dipendenze.",
      callout_cta: "Scarica NanoAmp Desktop ↗",
    },
  };

  // --- Persistent state ---
  let currentSkin = localStorage.getItem("nanoamp_web_skin") || "nanoamp";
  let currentLang = localStorage.getItem("nanoamp_web_lang") || (navigator.language?.startsWith("it") ? "it" : "en");
  let favorites = new Set(JSON.parse(localStorage.getItem("nanoamp_web_favs") || "[]"));

  // --- Playback & UI state ---
  let mode = "radio"; // "radio" | "files"
  let radioSource = "curated"; // "curated" | "online"
  let onlineQuality = "all"; // "all" | "hq" | "flac"
  let onlineLoadedOnce = false;
  let curatedStations = [];
  let onlineStations = [];
  let localTracks = [];
  let activeKind = null; // "radio" | "file"
  let activeId = null;
  let shuffle = false;
  let repeatMode = 0; // 0 = OFF, 1 = ALL, 2 = ONE
  let favOnly = false;
  let showRemaining = false;
  let visMode = 0; // 0 = SPEC, 1 = OSC, 2 = OFF
  let speedIdx = 2; // 1.0x
  let eqEnabled = false;
  let eqPreampDb = 0;
  let eqBandsDb = new Array(10).fill(0);

  // --- Audio Engines (CORS-enabled Web Audio element + direct fallback for non-CORS radios) ---
  const audioCors = new Audio();
  audioCors.crossOrigin = "anonymous";
  audioCors.preload = "none";

  const audioDirect = new Audio();
  audioDirect.preload = "none";

  let activeAudio = audioCors;
  let usingDirectFallback = false;
  let pendingFallbackUrl = null;
  let audioCtx = null;
  let sourceNode = null;
  let preampNode = null;
  let eqNodes = [];
  let analyserNode = null;
  let freqData = null;
  let timeData = null;

  // --- DOM refs ---
  const htmlEl = document.documentElement;
  const skinToggle = document.getElementById("skin-toggle");
  const skinLabel = document.getElementById("skin-label");
  const langToggle = document.getElementById("lang-toggle");
  const langLabel = document.getElementById("lang-label");
  const toggleEqBtn = document.getElementById("toggle-eq-btn");
  const eqModule = document.getElementById("eq-module");
  const eqEnableBtn = document.getElementById("eq-enable-btn");
  const eqPresetSelect = document.getElementById("eq-preset-select");
  const eqResetBtn = document.getElementById("eq-reset-btn");
  const eqSlidersWrap = document.getElementById("eq-sliders");
  const audioModeBadge = document.getElementById("audio-mode-badge");
  const visBox = document.getElementById("vis-box");
  const visCanvas = document.getElementById("player-vis");
  const visCtx = visCanvas.getContext("2d");
  const visModeTag = document.getElementById("vis-mode-tag");
  const clockDisplay = document.getElementById("clock-display");
  const marqueeText = document.getElementById("marquee-text");
  const badgeCodec = document.getElementById("badge-codec");
  const badgeExtra = document.getElementById("badge-extra");
  const badgeStatus = document.getElementById("badge-status");
  const volumeSlider = document.getElementById("volume-slider");
  const volumeVal = document.getElementById("volume-val");
  const speedBtn = document.getElementById("speed-btn");
  const seekSlider = document.getElementById("seek-slider");
  const durationDisplay = document.getElementById("duration-display");
  const coverImg = document.getElementById("cover-img");
  const coverPlaceholder = document.getElementById("cover-placeholder");
  const coverLabel = document.getElementById("cover-label");
  const btnPrev = document.getElementById("btn-prev");
  const btnPlay = document.getElementById("btn-play");
  const btnPause = document.getElementById("btn-pause");
  const btnStop = document.getElementById("btn-stop");
  const btnNext = document.getElementById("btn-next");
  const btnShuffle = document.getElementById("btn-shuffle");
  const btnRepeat = document.getElementById("btn-repeat");
  const btnFavOnly = document.getElementById("btn-fav-only");
  const fileInput = document.getElementById("file-input");
  const dropZone = document.getElementById("drop-zone");
  const dropBanner = document.getElementById("drop-banner");
  const listTitle = document.getElementById("list-title");
  const tabRadioBtn = document.getElementById("tab-radio-btn");
  const tabFilesBtn = document.getElementById("tab-files-btn");
  const radioControls = document.getElementById("radio-controls");
  const filesControls = document.getElementById("files-controls");
  const srcCuratedBtn = document.getElementById("src-curated-btn");
  const srcOnlineBtn = document.getElementById("src-online-btn");
  const radioSearchInput = document.getElementById("radio-search-input");
  const radioSearchBtn = document.getElementById("radio-search-btn");
  const radioGenreSelect = document.getElementById("radio-genre-select");
  const onlineFilterRow = document.getElementById("online-filter-row");
  const onlineCountrySelect = document.getElementById("online-country-select");
  const onlineOrderSelect = document.getElementById("online-order-select");
  const customUrlInput = document.getElementById("custom-url-input");
  const customUrlAdd = document.getElementById("custom-url-add");
  const filesSearchInput = document.getElementById("files-search-input");
  const filesClearBtn = document.getElementById("files-clear-btn");
  const listBox = document.getElementById("list-box");
  const statusMsg = document.getElementById("status-msg");

  function setStatus(msg) {
    statusMsg.textContent = msg;
  }

  function applySkin(skin) {
    currentSkin = skin;
    htmlEl.setAttribute("data-theme", skin);
    skinLabel.textContent = skin === "classic" ? "CLASSIC" : "NANO";
    localStorage.setItem("nanoamp_web_skin", skin);
  }

  function applyLang(lang) {
    currentLang = I18N[lang] ? lang : "en";
    langLabel.textContent = currentLang.toUpperCase();
    localStorage.setItem("nanoamp_web_lang", currentLang);
    const dict = I18N[currentLang];
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      const k = el.getAttribute("data-i18n");
      if (dict[k]) el.textContent = dict[k];
    });
  }

  skinToggle.addEventListener("click", () => applySkin(currentSkin === "nanoamp" ? "classic" : "nanoamp"));
  langToggle.addEventListener("click", () => applyLang(currentLang === "en" ? "it" : "en"));

  function saveFavorites() {
    localStorage.setItem("nanoamp_web_favs", JSON.stringify(Array.from(favorites)));
    updateFavCount();
  }

  function updateFavCount() {
    btnFavOnly.textContent = `★ FAV (${favorites.size})`;
    btnFavOnly.classList.toggle("active", favOnly);
    btnFavOnly.classList.toggle("amber", favOnly);
  }

  // --- Web Audio 10-Band Equalizer Graph ---
  function ensureAudioGraph() {
    if (audioCtx) {
      if (audioCtx.state === "suspended") audioCtx.resume();
      return;
    }
    const AC = window.AudioContext || window.webkitAudioContext;
    if (!AC) return;
    audioCtx = new AC();
    sourceNode = audioCtx.createMediaElementSource(audioCors);
    preampNode = audioCtx.createGain();
    eqNodes = EQ_FREQS.map((freq) => {
      const f = audioCtx.createBiquadFilter();
      f.type = "peaking";
      f.frequency.value = freq;
      f.Q.value = 1.4;
      f.gain.value = 0;
      return f;
    });
    const limiter = audioCtx.createDynamicsCompressor();
    limiter.threshold.value = -2;
    limiter.ratio.value = 12;

    analyserNode = audioCtx.createAnalyser();
    analyserNode.fftSize = 1024;
    analyserNode.smoothingTimeConstant = 0.72;
    freqData = new Uint8Array(analyserNode.frequencyBinCount);
    timeData = new Uint8Array(analyserNode.fftSize);

    let chain = sourceNode;
    chain.connect(preampNode);
    chain = preampNode;
    eqNodes.forEach((node) => {
      chain.connect(node);
      chain = node;
    });
    chain.connect(limiter);
    limiter.connect(analyserNode);
    analyserNode.connect(audioCtx.destination);
    applyEqParams();
  }

  function applyEqParams() {
    if (!preampNode || !eqNodes.length) return;
    const gainLin = eqEnabled ? Math.pow(10, eqPreampDb / 20) : 1.0;
    preampNode.gain.setTargetAtTime(gainLin, audioCtx.currentTime, 0.015);
    eqNodes.forEach((node, i) => {
      node.gain.setTargetAtTime(eqEnabled ? eqBandsDb[i] : 0, audioCtx.currentTime, 0.015);
    });
  }

  function buildEqUI() {
    Object.keys(EQ_PRESETS).forEach((name) => {
      const opt = document.createElement("option");
      opt.value = name;
      opt.textContent = name;
      eqPresetSelect.appendChild(opt);
    });

    const cols = [{ label: "PRE", idx: -1 }, ...EQ_LABELS.map((label, idx) => ({ label, idx }))];
    eqSlidersWrap.innerHTML = "";
    cols.forEach(({ label, idx }) => {
      const col = document.createElement("div");
      col.className = "eq-col" + (idx === -1 ? " preamp" : "");
      const dbEl = document.createElement("span");
      dbEl.className = "eq-db";
      dbEl.id = idx === -1 ? "eq-db-pre" : `eq-db-${idx}`;
      dbEl.textContent = "0";

      const wrap = document.createElement("div");
      wrap.className = "eq-slider-wrap";
      const slider = document.createElement("input");
      slider.type = "range";
      slider.min = "-12";
      slider.max = "12";
      slider.step = "0.5";
      slider.value = "0";
      slider.className = "eq-slider";
      slider.dataset.band = String(idx);
      slider.addEventListener("input", () => {
        const val = parseFloat(slider.value);
        if (idx === -1) {
          eqPreampDb = val;
        } else {
          eqBandsDb[idx] = val;
        }
        dbEl.textContent = val > 0 ? `+${val}` : `${val}`;
        if (!eqEnabled) {
          eqEnabled = true;
          syncEqButtons();
        }
        applyEqParams();
      });
      slider.addEventListener("dblclick", () => {
        slider.value = "0";
        slider.dispatchEvent(new Event("input"));
      });
      wrap.appendChild(slider);

      const freqEl = document.createElement("span");
      freqEl.className = "eq-freq";
      freqEl.textContent = label;

      col.append(dbEl, wrap, freqEl);
      eqSlidersWrap.appendChild(col);
    });
  }

  function syncEqSlidersUI() {
    const preEl = eqSlidersWrap.querySelector('input[data-band="-1"]');
    if (preEl) {
      preEl.value = String(eqPreampDb);
      document.getElementById("eq-db-pre").textContent = eqPreampDb > 0 ? `+${eqPreampDb}` : `${eqPreampDb}`;
    }
    eqBandsDb.forEach((v, i) => {
      const el = eqSlidersWrap.querySelector(`input[data-band="${i}"]`);
      if (el) el.value = String(v);
      const lbl = document.getElementById(`eq-db-${i}`);
      if (lbl) lbl.textContent = v > 0 ? `+${v}` : `${v}`;
    });
  }

  function syncEqButtons() {
    eqEnableBtn.textContent = eqEnabled ? "EQ: ON" : "EQ: OFF";
    eqEnableBtn.classList.toggle("active", eqEnabled);
  }

  eqEnableBtn.addEventListener("click", () => {
    ensureAudioGraph();
    eqEnabled = !eqEnabled;
    syncEqButtons();
    applyEqParams();
  });

  eqPresetSelect.addEventListener("change", () => {
    const vals = EQ_PRESETS[eqPresetSelect.value];
    if (!vals) return;
    ensureAudioGraph();
    eqBandsDb = vals.slice();
    eqEnabled = eqPresetSelect.value !== "Flat";
    syncEqSlidersUI();
    syncEqButtons();
    applyEqParams();
  });

  eqResetBtn.addEventListener("click", () => {
    eqPreampDb = 0;
    eqBandsDb = new Array(10).fill(0);
    eqPresetSelect.value = "Flat";
    syncEqSlidersUI();
    applyEqParams();
  });

  toggleEqBtn.addEventListener("click", () => {
    const open = eqModule.hidden;
    eqModule.hidden = !open;
    toggleEqBtn.classList.toggle("active", open);
  });

  // --- Playback Engine ---
  function stopAllAudio() {
    pendingFallbackUrl = null;
    audioCors.pause();
    audioCors.removeAttribute("src");
    audioCors.load();
    audioDirect.pause();
    audioDirect.removeAttribute("src");
    audioDirect.load();
    usingDirectFallback = false;
    badgeStatus.hidden = true;
    audioModeBadge.textContent = "STOPPED";
    btnPlay.classList.remove("active");
    btnPause.classList.remove("active");
  }

  function applyVolume() {
    const v = parseInt(volumeSlider.value, 10) / 100;
    audioCors.volume = v;
    audioDirect.volume = v;
    volumeVal.textContent = `${Math.round(v * 100)}%`;
  }

  volumeSlider.addEventListener("input", applyVolume);

  speedBtn.addEventListener("click", () => {
    speedIdx = (speedIdx + 1) % SPEEDS.length;
    const sp = SPEEDS[speedIdx];
    speedBtn.textContent = `${sp.toFixed(sp % 1 === 0 ? 1 : 2)}x`;
    if (activeKind === "file") {
      activeAudio.playbackRate = sp;
    }
  });

  function setCover(url, labelText) {
    if (url && url.startsWith("https://")) {
      coverImg.src = url;
      coverImg.hidden = false;
      coverPlaceholder.hidden = true;
      coverImg.onerror = () => {
        coverImg.hidden = true;
        coverPlaceholder.hidden = false;
        coverLabel.textContent = labelText;
      };
    } else {
      coverImg.hidden = true;
      coverPlaceholder.hidden = false;
      coverLabel.textContent = labelText;
    }
  }

  function playRadioStation(st) {
    ensureAudioGraph();
    stopAllAudio();
    activeKind = "radio";
    activeId = st.url;
    activeAudio = audioCors;
    usingDirectFallback = false;
    pendingFallbackUrl = st.url;

    marqueeText.textContent = `LIVE: ${st.name}  •  ${st.genre || "Internet Radio"}`;
    badgeCodec.textContent = st.badge || "LIVE";
    badgeExtra.textContent = st.country || "HTTPS";
    badgeStatus.hidden = true;
    seekSlider.disabled = true;
    seekSlider.value = "0";
    durationDisplay.textContent = "LIVE";
    clockDisplay.textContent = "LIVE";
    audioModeBadge.textContent = "BUFFERING";
    setCover(st.favicon, "ON AIR");
    setStatus(`Connecting to ${st.name}...`);

    audioCors.src = st.url;
    audioCors.playbackRate = 1.0;
    audioCors.play().catch(() => {
      fallbackToDirectRadio(st);
    });
    renderList();
  }

  function fallbackToDirectRadio(st) {
    if (pendingFallbackUrl !== st.url) return;
    pendingFallbackUrl = null;
    audioCors.pause();
    audioCors.removeAttribute("src");
    usingDirectFallback = true;
    activeAudio = audioDirect;
    audioDirect.src = st.url;
    audioDirect.play().then(
      () => {
        badgeStatus.textContent = "DIRECT (NO CORS)";
        badgeStatus.hidden = false;
        audioModeBadge.textContent = "LIVE";
        btnPlay.classList.add("active");
        setStatus(`Playing ${st.name} (direct HTML5 audio — station has no CORS headers)`);
      },
      () => {
        audioModeBadge.textContent = "ERROR";
        setStatus(`Cannot play "${st.name}" in browser (stream offline or unsupported codec)`);
      }
    );
  }

  audioCors.addEventListener("error", () => {
    if (activeKind === "radio" && pendingFallbackUrl) {
      const st = findActiveStation(pendingFallbackUrl);
      if (st) fallbackToDirectRadio(st);
    }
  });

  audioCors.addEventListener("playing", () => {
    pendingFallbackUrl = null;
    audioModeBadge.textContent = activeKind === "radio" ? "LIVE + DSP" : "PLAYING";
    btnPlay.classList.add("active");
    btnPause.classList.remove("active");
    if (activeKind === "radio") {
      const st = findActiveStation(activeId);
      if (st) setStatus(`Streaming ${st.name} (Full Web Audio 10-Band EQ & FFT active)`);
    }
  });

  audioDirect.addEventListener("playing", () => {
    audioModeBadge.textContent = "LIVE";
    btnPlay.classList.add("active");
    btnPause.classList.remove("active");
  });

  audioCors.addEventListener("ended", () => {
    if (activeKind !== "file") return;
    if (repeatMode === 2) {
      audioCors.currentTime = 0;
      audioCors.play();
      return;
    }
    stepItem(1, true);
  });

  function playLocalTrack(track) {
    ensureAudioGraph();
    stopAllAudio();
    activeKind = "file";
    activeId = track.id;
    activeAudio = audioCors;
    usingDirectFallback = false;

    marqueeText.textContent = track.name;
    badgeCodec.textContent = track.ext.toUpperCase();
    badgeExtra.textContent = "LOCAL DSP";
    badgeStatus.hidden = true;
    seekSlider.disabled = false;
    seekSlider.value = "0";
    audioModeBadge.textContent = "PLAYING";
    setCover(null, "LOCAL");
    setStatus(`Playing local file: ${track.name}`);

    audioCors.src = track.url;
    audioCors.playbackRate = SPEEDS[speedIdx];
    audioCors.play().catch((e) => setStatus(`Playback error: ${e.message}`));
    renderList();
  }

  function findActiveStation(url) {
    return (
      curatedStations.find((s) => s.url === url) ||
      onlineStations.find((s) => s.url === url) ||
      null
    );
  }

  function formatTime(secs) {
    if (!Number.isFinite(secs) || secs < 0) return "00:00";
    const m = Math.floor(secs / 60);
    const s = Math.floor(secs % 60);
    return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }

  let seeking = false;
  seekSlider.addEventListener("mousedown", () => (seeking = true));
  seekSlider.addEventListener("touchstart", () => (seeking = true));
  seekSlider.addEventListener("change", () => {
    seeking = false;
    if (activeKind === "file" && Number.isFinite(activeAudio.duration)) {
      activeAudio.currentTime = (parseInt(seekSlider.value, 10) / 1000) * activeAudio.duration;
    }
  });

  audioCors.addEventListener("timeupdate", () => {
    if (activeKind !== "file" || !Number.isFinite(audioCors.duration)) return;
    const cur = audioCors.currentTime;
    const dur = audioCors.duration;
    durationDisplay.textContent = formatTime(dur);
    clockDisplay.textContent = showRemaining ? `-${formatTime(dur - cur)}` : formatTime(cur);
    if (!seeking && dur > 0) {
      seekSlider.value = String(Math.round((cur / dur) * 1000));
    }
  });

  clockDisplay.addEventListener("click", (e) => {
    e.stopPropagation();
    showRemaining = !showRemaining;
  });

  // --- Transport Controls ---
  btnPlay.addEventListener("click", () => {
    if (activeAudio.src && activeAudio.paused) {
      ensureAudioGraph();
      activeAudio.play();
      btnPlay.classList.add("active");
      btnPause.classList.remove("active");
      return;
    }
    const items = getVisibleItems();
    if (items.length > 0) {
      if (mode === "radio") playRadioStation(items[0]);
      else playLocalTrack(items[0]);
    }
  });

  btnPause.addEventListener("click", () => {
    if (!activeAudio.src) return;
    if (activeAudio.paused) {
      activeAudio.play();
      btnPlay.classList.add("active");
      btnPause.classList.remove("active");
    } else {
      activeAudio.pause();
      btnPlay.classList.remove("active");
      btnPause.classList.add("active");
      audioModeBadge.textContent = "PAUSED";
    }
  });

  btnStop.addEventListener("click", () => {
    stopAllAudio();
    clockDisplay.textContent = "00:00";
    seekSlider.value = "0";
  });

  function stepItem(delta, isAuto) {
    const items = getVisibleItems();
    if (!items.length) return;
    const idKey = mode === "radio" ? "url" : "id";
    let idx = items.findIndex((it) => it[idKey] === activeId);
    if (shuffle && items.length > 1) {
      let nextIdx = Math.floor(Math.random() * items.length);
      if (nextIdx === idx) nextIdx = (nextIdx + 1) % items.length;
      idx = nextIdx;
    } else {
      idx = idx < 0 ? 0 : idx + delta;
      if (idx >= items.length) {
        if (isAuto && repeatMode === 0) {
          stopAllAudio();
          return;
        }
        idx = 0;
      } else if (idx < 0) {
        idx = items.length - 1;
      }
    }
    if (mode === "radio") playRadioStation(items[idx]);
    else playLocalTrack(items[idx]);
  }

  btnPrev.addEventListener("click", () => stepItem(-1, false));
  btnNext.addEventListener("click", () => stepItem(1, false));

  btnShuffle.addEventListener("click", () => {
    shuffle = !shuffle;
    btnShuffle.classList.toggle("active", shuffle);
  });

  btnRepeat.addEventListener("click", () => {
    repeatMode = (repeatMode + 1) % 3;
    btnRepeat.textContent = repeatMode === 0 ? "REP: OFF" : repeatMode === 1 ? "REP: ALL" : "REP: 1";
    btnRepeat.classList.toggle("active", repeatMode > 0);
    btnRepeat.classList.toggle("amber", repeatMode === 2);
  });

  btnFavOnly.addEventListener("click", () => {
    favOnly = !favOnly;
    updateFavCount();
    renderList();
  });

  document.addEventListener("keydown", (e) => {
    if (e.target && ["INPUT", "SELECT", "TEXTAREA"].includes(e.target.tagName)) return;
    if (e.code === "Space") {
      e.preventDefault();
      if (activeAudio.src && !activeAudio.paused) btnPause.click();
      else btnPlay.click();
    }
  });

  // --- Curated M3U Loader (HTTPS-safe stations from bundled assets) ---
  function parseM3u(text) {
    const out = [];
    const seen = new Set();
    let group = "Radio";
    let pendingName = null;
    let pendingGroup = null;
    for (const raw of text.split(/\r?\n/)) {
      const line = raw.trim().replace(/^\uFEFF/, "");
      if (!line) continue;
      if (line.startsWith("# Group:")) {
        const g = line.slice(8).trim();
        if (g && g.toLowerCase() !== "all stations") group = g;
      } else if (line.startsWith("#EXTGRP:")) {
        pendingGroup = line.slice(8).trim() || null;
      } else if (line.startsWith("#EXTINF:")) {
        const gMatch = line.match(/group-title="([^"]+)"/i);
        if (gMatch) pendingGroup = gMatch[1];
        const comma = line.indexOf(",");
        if (comma >= 0) pendingName = line.slice(comma + 1).trim();
      } else if (line.startsWith("https://")) {
        // Browser HTTPS pages can only play HTTPS streams (no Mixed Content)
        if (!seen.has(line)) {
          seen.add(line);
          out.push({
            name: pendingName || line.replace(/^https:\/\//, "").split("/")[0],
            url: line,
            genre: pendingGroup || group,
            badge: "HTTPS",
            country: "",
            favicon: "",
          });
        }
        pendingName = null;
        pendingGroup = null;
      } else if (!line.startsWith("#")) {
        pendingName = null;
        pendingGroup = null;
      }
    }
    return out;
  }

  async function loadCuratedRadio() {
    try {
      const resp = await fetch("assets/recommended-radio-streams.m3u");
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      const text = await resp.text();
      curatedStations = parseM3u(text);
      const genres = Array.from(new Set(curatedStations.map((s) => s.genre))).sort();
      radioGenreSelect.innerHTML = `<option value="">All genres (${curatedStations.length})</option>`;
      genres.forEach((g) => {
        const opt = document.createElement("option");
        opt.value = g;
        opt.textContent = g;
        radioGenreSelect.appendChild(opt);
      });
      setStatus(`Loaded ${curatedStations.length} curated HTTPS stations`);
      renderList();
    } catch {
      setStatus("Could not load local curated M3U — switching to RadioBrowser Online");
      switchRadioSource("online");
    }
  }

  // --- RadioBrowser Online Search (HTTPS streams only for browser compatibility) ---
  async function searchRadioBrowser() {
    onlineLoadedOnce = true;
    const q = radioSearchInput.value.trim();
    const cc = onlineCountrySelect.value;
    const order = onlineOrderSelect.value;
    const limit = onlineQuality === "hq" ? 160 : 100;

    let qs = `hidebroken=true&order=${encodeURIComponent(order)}&reverse=true&limit=${limit}`;
    if (q) {
      if (q.startsWith("#")) qs += `&tag=${encodeURIComponent(q.slice(1).trim().toLowerCase())}`;
      else qs += `&name=${encodeURIComponent(q)}`;
    }
    if (cc) qs += `&countrycode=${encodeURIComponent(cc)}`;
    if (onlineQuality === "flac") qs += "&codec=FLAC";

    setStatus("Searching RadioBrowser (50,000+ stations)...");
    listBox.innerHTML = `<div class="list-empty">Searching RadioBrowser...</div>`;

    let data = null;
    for (const host of RB_HOSTS) {
      try {
        const r = await fetch(`https://${host}/json/stations/search?${qs}`);
        if (r.ok) {
          data = await r.json();
          break;
        }
      } catch {
        // try next mirror
      }
    }
    if (!Array.isArray(data)) {
      listBox.innerHTML = `<div class="list-empty">RadioBrowser unreachable right now — try again</div>`;
      setStatus("RadioBrowser lookup failed");
      return;
    }

    const seen = new Set();
    onlineStations = [];
    for (const item of data) {
      if (item.lastcheckok === 0) continue;
      const url = (item.url_resolved || item.url || "").trim();
      if (!url.startsWith("https://")) continue; // Browser HTTPS-only
      if (seen.has(url)) continue;
      const codec = (item.codec || "").toUpperCase();
      const bitrate = Number(item.bitrate) || 0;
      const isFlac = codec.includes("FLAC");
      if (onlineQuality === "flac" && !isFlac) continue;
      if (onlineQuality === "hq" && !isFlac && bitrate < 192) continue;
      seen.add(url);

      const badge = isFlac
        ? bitrate > 0 ? `FLAC ${bitrate}k` : "FLAC"
        : codec && bitrate > 0 ? `${codec} ${bitrate}k` : codec || (bitrate > 0 ? `${bitrate}k` : "HTTPS");

      onlineStations.push({
        name: (item.name || "Radio").replace(/\s+/g, " ").trim(),
        url,
        genre: (item.tags || "").split(",").map((t) => t.trim()).filter(Boolean).slice(0, 2).join(", ") || "RadioBrowser",
        badge,
        isFlac,
        country: (item.countrycode || "").toUpperCase(),
        favicon: (item.favicon || "").startsWith("https://") ? item.favicon : "",
      });
    }
    setStatus(`Found ${onlineStations.length} browser-playable HTTPS stations on RadioBrowser`);
    renderList();
  }

  // --- Local Files Import & Drag-and-Drop ---
  function addLocalFiles(fileList) {
    let added = 0;
    for (const file of fileList) {
      const ext = (file.name.split(".").pop() || "audio").toLowerCase();
      if (!file.type.startsWith("audio/") && !["mp3", "flac", "wav", "ogg", "m4a", "aac", "opus"].includes(ext)) {
        continue;
      }
      localTracks.push({
        id: `local:${file.name}:${file.size}:${Date.now()}:${Math.random()}`,
        name: file.name.replace(/\.[^.]+$/, ""),
        ext,
        url: URL.createObjectURL(file),
      });
      added++;
    }
    if (added > 0) {
      switchMode("files");
      setStatus(`Added ${added} local track(s) (100% client-side, never uploaded)`);
      if (activeKind !== "file" || activeAudio.paused) {
        playLocalTrack(localTracks[localTracks.length - added]);
      }
    }
  }

  fileInput.addEventListener("change", () => {
    if (fileInput.files?.length) addLocalFiles(fileInput.files);
    fileInput.value = "";
  });

  ["dragenter", "dragover"].forEach((ev) => {
    window.addEventListener(ev, (e) => {
      e.preventDefault();
      dropZone.classList.add("drag-over");
      dropBanner.hidden = false;
    });
  });

  ["dragleave", "drop"].forEach((ev) => {
    window.addEventListener(ev, (e) => {
      e.preventDefault();
      if (ev === "drop" && e.dataTransfer?.files?.length) {
        addLocalFiles(e.dataTransfer.files);
      }
      dropZone.classList.remove("drag-over");
      dropBanner.hidden = true;
    });
  });

  // --- Tabs, Filtering & Rendering ---
  function switchMode(newMode) {
    mode = newMode;
    tabRadioBtn.classList.toggle("active", mode === "radio");
    tabFilesBtn.classList.toggle("active", mode === "files");
    radioControls.hidden = mode !== "radio";
    filesControls.hidden = mode !== "files";
    renderList();
  }

  function switchRadioSource(src) {
    radioSource = src;
    srcCuratedBtn.classList.toggle("active", src === "curated");
    srcOnlineBtn.classList.toggle("active", src === "online");
    srcOnlineBtn.classList.toggle("amber", src === "online");
    radioSearchBtn.hidden = src !== "online";
    radioGenreSelect.hidden = src !== "curated";
    onlineFilterRow.hidden = src !== "online";
    if (src === "online" && !onlineLoadedOnce) {
      searchRadioBrowser();
    } else {
      renderList();
    }
  }

  tabRadioBtn.addEventListener("click", () => switchMode("radio"));
  tabFilesBtn.addEventListener("click", () => switchMode("files"));
  srcCuratedBtn.addEventListener("click", () => switchRadioSource("curated"));
  srcOnlineBtn.addEventListener("click", () => switchRadioSource("online"));

  radioSearchInput.addEventListener("input", () => {
    if (radioSource === "curated") renderList();
  });
  radioSearchInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && radioSource === "online") searchRadioBrowser();
  });
  radioSearchBtn.addEventListener("click", searchRadioBrowser);
  radioGenreSelect.addEventListener("change", renderList);
  onlineCountrySelect.addEventListener("change", searchRadioBrowser);
  onlineOrderSelect.addEventListener("change", searchRadioBrowser);

  document.querySelectorAll("[data-quality]").forEach((btn) => {
    btn.addEventListener("click", () => {
      onlineQuality = btn.getAttribute("data-quality");
      document.querySelectorAll("[data-quality]").forEach((b) => {
        b.classList.toggle("active", b === btn);
        b.classList.toggle("amber", b === btn && onlineQuality === "flac");
      });
      searchRadioBrowser();
    });
  });

  customUrlAdd.addEventListener("click", () => {
    const raw = customUrlInput.value.trim();
    if (!raw.startsWith("https://")) {
      setStatus("Browser mode requires an https:// stream URL (for http:// use Desktop NanoAmp)");
      return;
    }
    const st = {
      name: raw.replace(/^https:\/\//, "").split("/")[0],
      url: raw,
      genre: "Custom",
      badge: "HTTPS",
      country: "",
      favicon: "",
    };
    if (!curatedStations.some((s) => s.url === raw)) {
      curatedStations.unshift(st);
    }
    customUrlInput.value = "";
    switchRadioSource("curated");
    playRadioStation(st);
  });

  filesSearchInput.addEventListener("input", renderList);
  filesClearBtn.addEventListener("click", () => {
    localTracks.forEach((t) => URL.revokeObjectURL(t.url));
    localTracks = [];
    if (activeKind === "file") stopAllAudio();
    renderList();
  });

  function getVisibleItems() {
    if (mode === "radio") {
      if (radioSource === "online") {
        return onlineStations.filter((s) => !favOnly || favorites.has(s.url));
      }
      const q = radioSearchInput.value.trim().toLowerCase();
      const g = radioGenreSelect.value;
      return curatedStations.filter((s) => {
        if (favOnly && !favorites.has(s.url)) return false;
        if (g && s.genre !== g) return false;
        if (q && !`${s.name} ${s.genre}`.toLowerCase().includes(q)) return false;
        return true;
      });
    }
    const q = filesSearchInput.value.trim().toLowerCase();
    return localTracks.filter((t) => {
      if (favOnly && !favorites.has(t.name)) return false;
      if (q && !t.name.toLowerCase().includes(q)) return false;
      return true;
    });
  }

  function renderList() {
    const items = getVisibleItems();
    if (mode === "radio") {
      listTitle.textContent =
        radioSource === "online"
          ? `NANOAMP RADIOBROWSER [ONLINE: ${items.length} HTTPS]`
          : `NANOAMP INTERNET RADIO [CURATED: ${items.length} / ${curatedStations.length}]`;
    } else {
      listTitle.textContent = `NANOAMP LOCAL PLAYLIST [${items.length} / ${localTracks.length}]`;
    }

    listBox.innerHTML = "";
    if (!items.length) {
      const msg =
        mode === "files"
          ? "Drag & drop MP3 / FLAC / WAV / OGG files here or click + FILES"
          : favOnly
          ? "No favorites yet — click ★ next to any station"
          : "No matching HTTPS stations";
      listBox.innerHTML = `<div class="list-empty">${msg}</div>`;
      return;
    }

    const frag = document.createDocumentFragment();
    items.forEach((item, idx) => {
      const row = document.createElement("div");
      const id = mode === "radio" ? item.url : item.id;
      const favKey = mode === "radio" ? item.url : item.name;
      const isPlaying = activeId === id;
      const isFav = favorites.has(favKey);

      row.className = "list-row" + (isPlaying ? " active" : "");

      const starBtn = document.createElement("button");
      starBtn.type = "button";
      starBtn.className = "row-star" + (isFav ? " fav" : "");
      starBtn.textContent = isFav ? "★" : "☆";
      starBtn.title = "Toggle favorite";
      starBtn.addEventListener("click", (e) => {
        e.stopPropagation();
        if (favorites.has(favKey)) favorites.delete(favKey);
        else favorites.add(favKey);
        saveFavorites();
        renderList();
      });

      const nameEl = document.createElement("span");
      nameEl.className = "row-name";
      nameEl.textContent = `${isPlaying ? "▶ " : ""}${String(idx + 1).padStart(3, " ")}. ${item.name}`;

      const metaEl = document.createElement("span");
      metaEl.className = "row-meta" + (item.isFlac ? " flac" : "");
      if (mode === "radio") {
        const cc = item.country ? `[${item.country}] ` : "";
        const right = radioSource === "online" ? `${cc}[${item.badge}]` : `[${item.genre}]`;
        metaEl.textContent = right;
      } else {
        metaEl.textContent = `[${item.ext.toUpperCase()}]`;
      }

      row.append(starBtn, nameEl, metaEl);
      row.addEventListener("click", () => {
        if (mode === "radio") playRadioStation(item);
        else playLocalTrack(item);
      });
      frag.appendChild(row);
    });
    listBox.appendChild(frag);
  }

  // --- Real-Time 20-Band FFT Spectrum / Oscilloscope Visualizer ---
  const BARS = 20;
  const SEGS = 12;
  const peaks = new Float32Array(BARS);
  const smooth = new Float32Array(BARS);
  let fallbackPhase = 0;

  visBox.addEventListener("click", () => {
    visMode = (visMode + 1) % 3;
    visModeTag.textContent = visMode === 0 ? "SPEC" : visMode === 1 ? "OSC" : "OFF";
  });

  function drawVis() {
    const w = visCanvas.width;
    const h = visCanvas.height;
    visCtx.clearRect(0, 0, w, h);

    if (visMode === 2) {
      requestAnimationFrame(drawVis);
      return;
    }

    const isClassic = currentSkin === "classic";
    const cLow = isClassic ? "#1eff2c" : "#00ec68";
    const cMid = "#ffc642";
    const cHigh = "#ff5656";
    const cUnlit = isClassic ? "rgba(0,0,0,0)" : "rgba(28, 86, 62, 0.22)";

    const isPlayingNow = activeAudio.src && !activeAudio.paused;
    const hasRealAnalyser = analyserNode && !usingDirectFallback && isPlayingNow;

    if (visMode === 0) {
      const gap = 2;
      const barW = (w - gap * (BARS + 1)) / BARS;
      const segH = (h - 4) / SEGS;

      if (hasRealAnalyser) {
        analyserNode.getByteFrequencyData(freqData);
      } else if (isPlayingNow) {
        fallbackPhase += 0.08;
      }

      for (let i = 0; i < BARS; i++) {
        let lvl = 0;
        if (hasRealAnalyser) {
          const startBin = Math.floor(Math.pow(i / BARS, 1.55) * (freqData.length * 0.65));
          const endBin = Math.max(startBin + 1, Math.floor(Math.pow((i + 1) / BARS, 1.55) * (freqData.length * 0.65)));
          let sum = 0;
          for (let b = startBin; b < endBin; b++) sum += freqData[b];
          lvl = sum / ((endBin - startBin) * 255);
        } else if (isPlayingNow) {
          lvl =
            (0.18 +
              0.32 * Math.abs(Math.sin(fallbackPhase * 1.1 + i * 0.45)) +
              0.25 * Math.abs(Math.cos(fallbackPhase * 0.7 - i * 0.3))) *
            (1 - (i / BARS) * 0.25);
        }

        smooth[i] = smooth[i] * 0.65 + lvl * 0.35;
        if (smooth[i] > peaks[i]) peaks[i] = smooth[i];
        else peaks[i] = Math.max(0, peaks[i] - 0.012);

        const lit = Math.round(smooth[i] * SEGS);
        const peakSeg = Math.min(SEGS - 1, Math.floor(peaks[i] * SEGS));
        const x = gap + i * (barW + gap);

        for (let s = 0; s < SEGS; s++) {
          const y = h - 2 - (s + 1) * segH;
          if (s < lit) {
            visCtx.fillStyle = s >= SEGS - 2 ? cHigh : s >= SEGS - 5 ? cMid : cLow;
            visCtx.fillRect(x, y + 1, barW, Math.max(1, segH - 1.5));
          } else if (cUnlit !== "rgba(0,0,0,0)") {
            visCtx.fillStyle = cUnlit;
            visCtx.fillRect(x, y + 1, barW, Math.max(1, segH - 1.5));
          }
        }
        if (peaks[i] > 0.04) {
          const py = h - 2 - (peakSeg + 1) * segH;
          visCtx.fillStyle = isClassic ? "#ffffff" : "#50deff";
          visCtx.fillRect(x, py + 1, barW, 1.8);
        }
      }
    } else {
      // Oscilloscope
      visCtx.strokeStyle = isClassic ? "#1eff2c" : "#00ec68";
      visCtx.lineWidth = 1.6;
      visCtx.beginPath();
      if (hasRealAnalyser) {
        analyserNode.getByteTimeDomainData(timeData);
        for (let x = 0; x < w; x++) {
          const idx = Math.floor((x / w) * timeData.length);
          const v = (timeData[idx] - 128) / 128;
          const y = h * 0.5 + v * (h * 0.42);
          if (x === 0) visCtx.moveTo(x, y);
          else visCtx.lineTo(x, y);
        }
      } else {
        if (isPlayingNow) fallbackPhase += 0.1;
        for (let x = 0; x < w; x++) {
          const amp = isPlayingNow ? h * 0.25 : 0;
          const y = h * 0.5 + Math.sin(x * 0.08 + fallbackPhase) * amp;
          if (x === 0) visCtx.moveTo(x, y);
          else visCtx.lineTo(x, y);
        }
      }
      visCtx.stroke();
    }

    requestAnimationFrame(drawVis);
  }

  // --- Init ---
  COUNTRIES.forEach(([code, label]) => {
    const opt = document.createElement("option");
    opt.value = code;
    opt.textContent = label;
    onlineCountrySelect.appendChild(opt);
  });

  applySkin(currentSkin);
  applyLang(currentLang);
  buildEqUI();
  syncEqButtons();
  applyVolume();
  updateFavCount();
  loadCuratedRadio();
  requestAnimationFrame(drawVis);
})();
