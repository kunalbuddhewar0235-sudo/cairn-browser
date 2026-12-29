//! 100% pure-Rust generated UI shell for Cairn Browser (`cairn://shell`).
//!
//! Zero standalone `.html`, `.css`, or `.js` files exist in this repository: the
//! entire chrome UI (pure dark `#000000` / pure light `#FFFFFF` themes, one-handed
//! bottom thumb dock, tab drawer, Cairn Search results & crawl controls, Steam-like
//! tile Game Mode with `+ Add Game`, fullscreen game overlay pill, Adblock Data Hub
//! covering all 23 open-source filter lists, and 120 Hz spring/GPU-composited animations)
//! is emitted directly from Rust.

/// Return the self-contained browser chrome document string served via `cairn://shell`.
pub fn render_shell_document() -> String {
    SHELL_TEMPLATE.to_string()
}

const SHELL_TEMPLATE: &str = r##"<!doctype html>
<html lang="en" data-theme="dark" data-hand="right" data-motion="120">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<title>Cairn Browser</title>
<style>
  :root {
    --bg: #000000;
    --surface: #0a0a0a;
    --surface-2: #141414;
    --border: #222222;
    --text: #ffffff;
    --muted: #8a8a8a;
    --accent: #ffffff;
    --accent-fg: #000000;
    --shield: #22c55e;
    --danger: #ef4444;
    --spring: cubic-bezier(0.22, 1.18, 0.36, 1);
    --ease: cubic-bezier(0.22, 1, 0.36, 1);
    --dur: 260ms;
    --dock-pad: 12px;
  }
  [data-theme="light"] {
    --bg: #ffffff;
    --surface: #f5f5f5;
    --surface-2: #eaeaea;
    --border: #d8d8d8;
    --text: #000000;
    --muted: #5a5a5a;
    --accent: #000000;
    --accent-fg: #ffffff;
    --shield: #15803d;
    --danger: #dc2626;
  }
  [data-motion="off"] { --dur: 0ms; }
  * { box-sizing: border-box; margin: 0; padding: 0; -webkit-tap-highlight-color: transparent; }
  html, body {
    width: 100%; height: 100%;
    background: var(--bg); color: var(--text);
    font-family: -apple-system, BlinkMacSystemFont, "Inter", "Segoe UI", system-ui, sans-serif;
    overflow: hidden;
    transition: background var(--dur) var(--ease), color var(--dur) var(--ease);
    user-select: none;
  }
  body.compact-dock { background: transparent; }
  .shell {
    position: fixed; inset: 0; display: flex; flex-direction: column;
    justify-content: flex-end; pointer-events: none;
  }
  .stage {
    flex: 1; width: 100%; overflow-y: auto; overflow-x: hidden;
    padding: 20px 18px 18px;
    background: var(--bg);
    pointer-events: auto;
    opacity: 1; transform: translate3d(0,0,0) scale(1);
    transition: opacity var(--dur) var(--ease), transform var(--dur) var(--spring), background var(--dur) var(--ease);
    will-change: transform, opacity;
  }
  body.compact-dock .stage,
  body.fs-mode .stage {
    opacity: 0; transform: translate3d(0, 14px, 0) scale(0.985);
    pointer-events: none; display: none;
  }

  /* Compact header telemetry */
  .top-pill-row {
    display: flex; align-items: center; justify-content: space-between;
    gap: 10px; max-width: 1120px; margin: 0 auto 18px;
  }
  .brand { font-size: 13px; font-weight: 700; letter-spacing: 0.16em; text-transform: uppercase; display: flex; align-items: center; gap: 8px; }
  .brand-dot { width: 8px; height: 8px; border-radius: 50%; background: var(--text); }
  .telemetry {
    display: flex; gap: 8px; align-items: center; font-size: 11px; color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .chip {
    background: var(--surface); border: 1px solid var(--border); border-radius: 999px;
    padding: 4px 10px; color: var(--text); font-size: 11px; font-weight: 500;
    transition: transform 180ms var(--spring), background var(--dur) var(--ease);
  }
  .chip.green { border-color: color-mix(in srgb, var(--shield) 45%, var(--border)); color: var(--shield); }

  /* Home / Cairn Search View */
  .home-hero {
    max-width: 720px; margin: 4vh auto 28px; text-align: center;
  }
  .home-title {
    font-size: clamp(32px, 6vw, 52px); font-weight: 800; letter-spacing: -0.04em;
    margin-bottom: 8px;
  }
  .home-sub { color: var(--muted); font-size: 14px; margin-bottom: 24px; }
  .hero-search {
    display: flex; gap: 8px; background: var(--surface); border: 1px solid var(--border);
    border-radius: 18px; padding: 8px; align-items: center;
    transition: border-color 180ms var(--ease), transform 220ms var(--spring);
  }
  .hero-search:focus-within { border-color: var(--text); transform: scale(1.01); }
  .hero-search input {
    flex: 1; background: transparent; border: none; outline: none;
    color: var(--text); font-size: 16px; padding: 8px 10px; user-select: text;
  }
  .btn {
    border: 1px solid var(--border); background: var(--surface-2); color: var(--text);
    border-radius: 12px; padding: 9px 14px; font-size: 13px; font-weight: 600;
    cursor: pointer; display: inline-flex; align-items: center; justify-content: center; gap: 6px;
    transition: transform 160ms var(--spring), background 160ms var(--ease), opacity 160ms;
    will-change: transform;
  }
  .btn:hover { transform: translate3d(0,-1px,0) scale(1.02); }
  .btn:active { transform: scale(0.95); }
  .btn.primary { background: var(--accent); color: var(--accent-fg); border-color: var(--accent); }
  .btn.danger { color: var(--danger); border-color: color-mix(in srgb, var(--danger) 40%, var(--border)); }
  .btn.icon { width: 42px; height: 42px; padding: 0; border-radius: 14px; font-size: 16px; }

  .quick-row {
    max-width: 720px; margin: 18px auto 0; display: flex; flex-wrap: wrap; gap: 8px; justify-content: center;
  }
  .quick-section { max-width: 1120px; margin: 28px auto 0; }
  .section-head {
    display: flex; align-items: center; justify-content: space-between;
    margin-bottom: 12px; font-size: 12px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--muted);
  }

  /* Search results */
  .results-wrap { max-width: 820px; margin: 0 auto; }
  .meta-bar { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-bottom: 14px; color: var(--muted); font-size: 12px; }
  .result-card {
    background: var(--surface); border: 1px solid var(--border); border-radius: 16px;
    padding: 14px 16px; margin-bottom: 10px; cursor: pointer;
    transition: transform 200ms var(--spring), border-color 160ms var(--ease);
    will-change: transform;
  }
  .result-card:hover { transform: translate3d(0,-2px,0) scale(1.006); border-color: var(--text); }
  .result-url { font-size: 11px; color: var(--muted); margin-bottom: 3px; word-break: break-all; }
  .result-title { font-size: 16px; font-weight: 700; margin-bottom: 5px; }
  .result-snippet { font-size: 13px; color: var(--muted); line-height: 1.45; }
  .result-actions {
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between;
    gap: 8px; margin-top: 10px; font-size: 11px; color: var(--muted);
  }
  .explain-box {
    margin-top: 8px; padding-top: 8px; border-top: 1px solid var(--border);
    font-family: ui-monospace, monospace; font-size: 11px; color: var(--muted);
  }

  /* Steam-like Game Mode */
  .game-hero {
    max-width: 1120px; margin: 0 auto 20px; border-radius: 22px; overflow: hidden;
    border: 1px solid var(--border); padding: 28px 26px; position: relative;
    display: flex; flex-direction: column; gap: 10px; min-height: 180px; justify-content: flex-end;
    transition: transform 260ms var(--spring);
  }
  .game-hero h2 { font-size: clamp(26px, 4.5vw, 40px); font-weight: 800; letter-spacing: -0.03em; color: #fff; }
  .game-hero p { max-width: 560px; color: rgba(255,255,255,0.82); font-size: 14px; line-height: 1.4; }
  .game-hero-actions { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 6px; }
  .game-toolbar {
    max-width: 1120px; margin: 0 auto 14px; display: flex; flex-wrap: wrap; gap: 8px;
    align-items: center; justify-content: space-between;
  }
  .cat-pills { display: flex; gap: 6px; overflow-x: auto; padding-bottom: 2px; }
  .pill {
    background: var(--surface); border: 1px solid var(--border); color: var(--muted);
    padding: 7px 13px; border-radius: 999px; font-size: 12px; font-weight: 600; cursor: pointer;
    white-space: nowrap; transition: transform 160ms var(--spring), background 160ms, color 160ms;
  }
  .pill.active { background: var(--accent); color: var(--accent-fg); border-color: var(--accent); }
  .pill:active { transform: scale(0.94); }

  .game-grid {
    max-width: 1120px; margin: 0 auto;
    display: grid; grid-template-columns: repeat(auto-fill, minmax(185px, 1fr)); gap: 14px;
  }
  .game-tile {
    background: var(--surface); border: 1px solid var(--border); border-radius: 18px;
    overflow: hidden; cursor: pointer; position: relative; display: flex; flex-direction: column;
    transition: transform 240ms var(--spring), border-color 180ms var(--ease), box-shadow 220ms var(--ease);
    will-change: transform;
  }
  .game-tile:hover {
    transform: translate3d(0, -6px, 0) scale(1.035);
    border-color: var(--text);
    box-shadow: 0 18px 34px rgba(0,0,0,0.45);
    z-index: 2;
  }
  [data-theme="light"] .game-tile:hover { box-shadow: 0 16px 30px rgba(0,0,0,0.14); }
  .game-tile:active { transform: scale(0.97); }
  .tile-cover {
    aspect-ratio: 4 / 3; display: flex; align-items: center; justify-content: center;
    font-size: 42px; font-weight: 900; letter-spacing: -0.04em; color: rgba(255,255,255,0.92);
    position: relative;
  }
  .tile-fav {
    position: absolute; top: 8px; right: 8px; width: 28px; height: 28px;
    border-radius: 999px; border: 1px solid rgba(255,255,255,0.22);
    background: rgba(0,0,0,0.48); color: #fff; font-size: 13px; cursor: pointer;
    display: flex; align-items: center; justify-content: center;
  }
  .tile-fav.on { color: #facc15; border-color: #facc15; }
  .tile-body { padding: 11px 12px 12px; display: flex; flex-direction: column; gap: 3px; }
  .tile-title { font-size: 14px; font-weight: 700; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .tile-meta { font-size: 11px; color: var(--muted); display: flex; justify-content: space-between; gap: 6px; }
  .tile-add {
    border: 1.5px dashed var(--border); background: transparent;
    align-items: center; justify-content: center; min-height: 205px; gap: 8px; color: var(--muted);
  }
  .tile-add:hover { color: var(--text); border-color: var(--text); }
  .tile-add .plus { font-size: 36px; font-weight: 300; line-height: 1; }

  /* Bottom-anchored one-handed Thumb Dock */
  .dock-wrap {
    pointer-events: auto;
    background: var(--bg);
    border-top: 1px solid var(--border);
    padding: 8px var(--dock-pad) 10px;
    display: flex; flex-direction: column; gap: 7px;
    transition: transform var(--dur) var(--spring), background var(--dur) var(--ease);
    will-change: transform;
  }
  body.fs-mode .dock-wrap { transform: translate3d(0, 100%, 0); pointer-events: none; }
  [data-hand="right"] .dock-inner { margin-left: auto; margin-right: 0; }
  [data-hand="left"] .dock-inner { margin-left: 0; margin-right: auto; }
  [data-hand="center"] .dock-inner { margin: 0 auto; }
  .dock-inner { width: 100%; max-width: 900px; display: flex; flex-direction: column; gap: 7px; }

  .tab-strip {
    display: flex; gap: 6px; overflow-x: auto; padding-bottom: 2px;
    max-height: 0; opacity: 0; overflow-y: hidden;
    transition: max-height var(--dur) var(--spring), opacity 180ms var(--ease);
  }
  .tab-strip.open { max-height: 52px; opacity: 1; }
  .tab-pill {
    display: inline-flex; align-items: center; gap: 8px; flex-shrink: 0;
    background: var(--surface); border: 1px solid var(--border); color: var(--muted);
    border-radius: 12px; padding: 7px 10px; font-size: 12px; font-weight: 600; cursor: pointer;
    max-width: 210px; transition: transform 160ms var(--spring), border-color 160ms, color 160ms;
  }
  .tab-pill.active { background: var(--surface-2); color: var(--text); border-color: var(--text); }
  .tab-pill .t-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tab-pill .t-close { opacity: 0.65; padding: 0 3px; border-radius: 6px; }
  .tab-pill .t-close:hover { opacity: 1; background: var(--border); }

  .omnibox-row { display: flex; gap: 6px; align-items: center; }
  .omnibox {
    flex: 1; display: flex; align-items: center; gap: 8px;
    background: var(--surface); border: 1px solid var(--border); border-radius: 15px;
    padding: 0 12px; height: 42px;
    transition: border-color 160ms var(--ease);
  }
  .omnibox:focus-within { border-color: var(--text); }
  .omnibox input {
    flex: 1; border: none; outline: none; background: transparent; color: var(--text);
    font-size: 14px; user-select: text;
  }
  .thumb-bar {
    display: flex; align-items: center; justify-content: space-between; gap: 6px;
  }
  .thumb-group { display: flex; align-items: center; gap: 6px; }
  .badge {
    font-size: 10px; font-weight: 700; padding: 2px 6px; border-radius: 999px;
    background: var(--surface-2); border: 1px solid var(--border); color: var(--text);
    font-variant-numeric: tabular-nums;
  }
  .badge.shield { color: var(--shield); border-color: color-mix(in srgb, var(--shield) 45%, var(--border)); }

  /* Floating Fullscreen exit pill (only visible when playing a game fullscreen) */
  .fs-pill {
    position: fixed; bottom: 14px; right: 14px; z-index: 60;
    background: rgba(0,0,0,0.82); color: #fff; border: 1px solid rgba(255,255,255,0.22);
    border-radius: 999px; padding: 8px 14px; font-size: 12px; font-weight: 600;
    display: none; gap: 10px; align-items: center; pointer-events: auto;
    backdrop-filter: blur(12px);
  }
  body.fs-mode .fs-pill { display: inline-flex; }

  /* Bottom Sheets (Add Game, Adblock Hub, Settings) */
  .sheet-backdrop {
    position: fixed; inset: 0; background: rgba(0,0,0,0.58); z-index: 40;
    opacity: 0; pointer-events: none; transition: opacity 200ms var(--ease);
    display: flex; align-items: flex-end; justify-content: center; padding: 12px;
  }
  .sheet-backdrop.open { opacity: 1; pointer-events: auto; }
  .sheet {
    width: 100%; max-width: 680px; max-height: 82vh; overflow-y: auto;
    background: var(--bg); border: 1px solid var(--border); border-radius: 22px;
    padding: 18px; transform: translate3d(0, 36px, 0) scale(0.97);
    transition: transform var(--dur) var(--spring);
    will-change: transform;
  }
  .sheet-backdrop.open .sheet { transform: translate3d(0,0,0) scale(1); }
  .sheet h3 { font-size: 18px; font-weight: 800; margin-bottom: 4px; }
  .sheet p.sub { font-size: 12px; color: var(--muted); margin-bottom: 14px; }
  .field { display: flex; flex-direction: column; gap: 5px; margin-bottom: 12px; }
  .field label { font-size: 12px; color: var(--muted); font-weight: 600; }
  .field input, .field select {
    background: var(--surface); border: 1px solid var(--border); border-radius: 12px;
    color: var(--text); padding: 10px 12px; font-size: 14px; outline: none; user-select: text;
  }
  .field input:focus, .field select:focus { border-color: var(--text); }
  .list-row {
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
    padding: 9px 10px; background: var(--surface); border: 1px solid var(--border);
    border-radius: 12px; margin-bottom: 6px; font-size: 12px;
  }
  .list-row .lr-meta { color: var(--muted); font-size: 11px; }

  /* Multi-engine pill, autocomplete dropdown, instant answers, safety toast & private tabs */
  .hero-search-wrap { position: relative; max-width: 720px; margin: 0 auto; }
  .engine-pill {
    flex-shrink: 0; border: 1px solid var(--border); background: var(--surface-2);
    color: var(--text); border-radius: 10px; padding: 4px 8px; font-size: 11px; font-weight: 700;
    cursor: pointer; display: inline-flex; align-items: center; gap: 4px;
    transition: transform 150ms var(--spring), border-color 150ms;
  }
  .engine-pill:hover { border-color: var(--text); transform: scale(1.03); }
  .dock-inner { position: relative; }
  .suggest-box {
    display: none; flex-direction: column; gap: 3px;
    background: var(--bg); border: 1px solid var(--border); border-radius: 16px;
    padding: 6px; box-shadow: 0 14px 36px rgba(0,0,0,0.45);
    max-height: 220px; overflow-y: auto; z-index: 30;
  }
  .suggest-box.open { display: flex; }
  .suggest-box.down {
    position: absolute; left: 0; right: 0; top: calc(100% + 6px); text-align: left;
  }
  [data-theme="light"] .suggest-box { box-shadow: 0 12px 28px rgba(0,0,0,0.12); }
  .suggest-item {
    display: flex; align-items: center; justify-content: space-between; gap: 8px;
    padding: 8px 10px; border-radius: 10px; cursor: pointer; font-size: 13px; color: var(--text);
    transition: background 120ms var(--ease);
  }
  .suggest-item:hover { background: var(--surface-2); }
  .suggest-item .si-left { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .suggest-item .si-val { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .suggest-item .si-meta { font-size: 11px; color: var(--muted); flex-shrink: 0; }
  .instant-card {
    background: var(--surface); border: 1px solid var(--text); border-radius: 16px;
    padding: 14px 16px; margin-bottom: 12px; display: flex; align-items: center;
    justify-content: space-between; gap: 12px;
  }
  .instant-expr { font-size: 12px; color: var(--muted); margin-bottom: 2px; }
  .instant-val { font-size: 24px; font-weight: 800; letter-spacing: -0.02em; font-variant-numeric: tabular-nums; }
  .tab-pill.private { border-style: dashed; }
  .safety-toast {
    position: fixed; top: 14px; left: 50%; transform: translate3d(-50%, -20px, 0);
    z-index: 70; background: var(--surface-2); color: var(--text);
    border: 1px solid var(--border); border-radius: 999px;
    padding: 8px 14px; font-size: 12px; font-weight: 600;
    opacity: 0; pointer-events: none; max-width: 90vw; white-space: nowrap;
    overflow: hidden; text-overflow: ellipsis;
    transition: opacity 180ms var(--ease), transform 220ms var(--spring);
  }
  .safety-toast.open { opacity: 1; transform: translate3d(-50%, 0, 0); }
  .safety-toast.warn { border-color: var(--danger); color: var(--danger); }
  .chip.green { border-color: color-mix(in srgb, var(--shield) 45%, var(--border)); color: var(--shield); }
  .dock-wrap { padding-bottom: max(10px, env(safe-area-inset-bottom)); }
  .stage { padding-top: max(18px, env(safe-area-inset-top)); }
  .thumb-bar { overflow-x: auto; scrollbar-width: none; -webkit-overflow-scrolling: touch; }
  .thumb-bar::-webkit-scrollbar { display: none; }
  .thumb-group { flex-shrink: 0; }
  @media (max-width: 520px) {
    .btn.icon { width: 36px; height: 36px; border-radius: 11px; font-size: 14px; }
    .btn { padding: 7px 9px; font-size: 12px; border-radius: 10px; }
    .omnibox { height: 40px; }
    .game-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
    .top-pill-row { flex-wrap: wrap; }
  }
</style>
</head>
<body>
<div class="shell">
  <main class="stage" id="stage"></main>

  <div class="dock-wrap" id="dockWrap">
    <div class="dock-inner">
      <div class="suggest-box" id="omniSuggest"></div>
      <div class="tab-strip" id="tabStrip"></div>
      <form class="omnibox-row" id="omniForm">
        <div class="omnibox">
          <button type="button" class="engine-pill" id="enginePill" title="Switch or Add Search Engine">Cairn ▾</button>
          <input id="omniInput" type="text" placeholder="Search Cairn, !bang, or paste URL..." autocomplete="off" spellcheck="false">
        </div>
        <button type="submit" class="btn primary icon" title="Go">→</button>
      </form>
      <div class="thumb-bar">
        <div class="thumb-group">
          <button class="btn icon" id="btnBack" title="Back">‹</button>
          <button class="btn icon" id="btnFwd" title="Forward">›</button>
          <button class="btn icon" id="btnReload" title="Reload">↻</button>
          <button class="btn" id="btnTabs" title="Tabs">Tabs <span class="badge" id="tabCount">1</span></button>
        </div>
        <div class="thumb-group">
          <button class="btn" id="btnGames" title="Game Mode">🎮 Games</button>
          <button class="btn" id="btnAdblock" title="Adblock Data Hub">🛡 <span class="badge shield" id="blockedBadge">0</span></button>
          <button class="btn icon" id="btnTheme" title="Toggle Pure Dark / Light">◐</button>
          <button class="btn icon" id="btnFs" title="Fullscreen (F11)" style="display:none;">⛶</button>
          <button class="btn icon" id="btnNewTab" title="New Tab">+</button>
          <button class="btn icon" id="btnSettings" title="Settings">⋯</button>
        </div>
      </div>
    </div>
  </div>
</div>

<div class="safety-toast" id="safetyToast"></div>

<div class="fs-pill" id="fsPill">
  <span>Playing Fullscreen</span>
  <button class="btn" style="padding:4px 10px;border-radius:999px;" id="btnExitFs">Exit (Esc)</button>
</div>

<!-- Search Engines Sheet -->
<div class="sheet-backdrop" id="enginesSheet">
  <div class="sheet">
    <h3>Search Engines &amp; !Bangs</h3>
    <p class="sub">Pick your default engine, use <code>!bang query</code> shortcuts (e.g. <code>!ddg rust</code>, <code>!w linux</code>), or add any custom search engine using <code>{query}</code>.</p>
    <div id="enginesList" style="margin-bottom:14px;"></div>
    <form id="addEngineForm" style="border-top:1px solid var(--border);padding-top:12px;">
      <div style="font-size:13px;font-weight:700;margin-bottom:8px;">+ Add Custom Search Engine</div>
      <div style="display:grid;grid-template-columns:1fr 110px;gap:8px;">
        <div class="field">
          <label>Name *</label>
          <input id="engNameInput" type="text" placeholder="MDN Web Docs" required>
        </div>
        <div class="field">
          <label>Bang *</label>
          <input id="engBangInput" type="text" placeholder="mdn" required>
        </div>
      </div>
      <div class="field">
        <label>Search URL Template (must contain <code>{query}</code>) *</label>
        <input id="engUrlInput" type="text" placeholder="https://developer.mozilla.org/en-US/search?q={query}" required>
      </div>
      <div style="display:flex;gap:8px;justify-content:flex-end;">
        <button type="button" class="btn" data-close="enginesSheet">Close</button>
        <button type="submit" class="btn primary">Add Engine</button>
      </div>
    </form>
  </div>
</div>

<!-- Add Game Bottom Sheet -->
<div class="sheet-backdrop" id="addGameSheet">
  <div class="sheet">
    <h3>+ Add Web Game</h3>
    <p class="sub">Paste any game URL or link. Cairn fetches its title and description and adds a Steam-style tile to Game Mode.</p>
    <form id="addGameForm">
      <div class="field">
        <label>Game URL / Link *</label>
        <input id="gameUrlInput" type="text" placeholder="https://play2048.co/" required>
      </div>
      <div class="field">
        <label>Custom Title (optional — auto-fetched if blank)</label>
        <input id="gameTitleInput" type="text" placeholder="Auto-detect from page title">
      </div>
      <div class="field">
        <label>Category</label>
        <select id="gameCatInput">
          <option value="Custom">Custom</option>
          <option value="Action">Action</option>
          <option value="Arcade">Arcade</option>
          <option value="Puzzle">Puzzle</option>
          <option value="Strategy">Strategy</option>
          <option value="Sim">Sim</option>
        </select>
      </div>
      <div style="display:flex;gap:8px;justify-content:flex-end;">
        <button type="button" class="btn" data-close="addGameSheet">Cancel</button>
        <button type="submit" class="btn primary">Add to Library</button>
      </div>
    </form>
  </div>
</div>

<!-- Adblock Data Hub Sheet -->
<div class="sheet-backdrop" id="adblockSheet">
  <div class="sheet">
    <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:8px;">
      <div>
        <h3>Unified Adblock Shield</h3>
        <p class="sub" id="adblockSub">Combining 23 major open-source adblocker &amp; tracker databases.</p>
      </div>
      <button class="btn primary" id="btnAbToggle">ON</button>
    </div>
    <div style="display:flex;gap:8px;flex-wrap:wrap;margin-bottom:12px;">
      <button class="btn primary" id="btnSyncAll">↻ Sync ALL 23 Filter Lists</button>
      <span class="chip green" id="abRuleChip">0 rules</span>
      <span class="chip" id="abBlockedChip">0 blocked</span>
    </div>
    <form id="abRuleForm" style="display:flex;gap:8px;margin-bottom:14px;">
      <input id="abRuleInput" type="text" placeholder="Add custom rule (e.g. ||ads.example.com^ or ##.banner)" style="flex:1;background:var(--surface);border:1px solid var(--border);border-radius:12px;padding:8px 12px;color:var(--text);font-size:13px;user-select:text;">
      <button class="btn" type="submit">Add</button>
    </form>
    <div id="abSourcesList"></div>
  </div>
</div>

<!-- Settings Sheet -->
<div class="sheet-backdrop" id="settingsSheet">
  <div class="sheet">
    <h3>Settings, Safety &amp; Ergonomics</h3>
    <p class="sub">Simple one-handed pure dark/light browser powered by Cairn Search v0.2.</p>
    <div class="list-row">
      <div><strong>Theme</strong><div class="lr-meta">Pure OLED #000000 or Pure #FFFFFF</div></div>
      <button class="btn" id="setThemeBtn">Switch</button>
    </div>
    <div class="list-row">
      <div><strong>One-Hand Thumb Dock</strong><div class="lr-meta">Align controls toward your thumb</div></div>
      <div style="display:flex;gap:4px;">
        <button class="btn" data-hand="left">L</button>
        <button class="btn" data-hand="center">C</button>
        <button class="btn" data-hand="right">R</button>
      </div>
    </div>
    <div class="list-row">
      <div><strong>Smooth 120 FPS Animations</strong><div class="lr-meta" id="fpsReadout">Target: 120 FPS (8.33 ms)</div></div>
      <button class="btn" id="setMotionBtn">120 FPS</button>
    </div>
    <div class="list-row">
      <div><strong>HTTPS-Only Mode</strong><div class="lr-meta">Auto-upgrade http:// to https:// (skips localhost)</div></div>
      <button class="btn primary" id="setHttpsBtn">ON</button>
    </div>
    <div class="list-row">
      <div><strong>Strip Tracking Parameters</strong><div class="lr-meta">Remove utm_*, fbclid, gclid from URLs</div></div>
      <button class="btn primary" id="setStripBtn">ON</button>
    </div>
    <div class="list-row">
      <div><strong>Anti-Fingerprint (DNT / GPC)</strong><div class="lr-meta">Signal Global Privacy Control &amp; Do Not Track</div></div>
      <button class="btn primary" id="setFpBtn">ON</button>
    </div>
    <div class="list-row">
      <div><strong>Search Engines &amp; !Bangs</strong><div class="lr-meta">Add custom engines or change default</div></div>
      <button class="btn" id="openEnginesFromSettings">Manage</button>
    </div>
    <div class="list-row">
      <div><strong>Cairn WAL &amp; TLS</strong><div class="lr-meta" id="walReadout">WAL 0 B • TLS ready</div></div>
      <button class="btn" id="btnCompactWal">Compact</button>
    </div>
    <div class="list-row" style="flex-direction:column;align-items:stretch;">
      <div><strong>Crawl Website into Cairn Search</strong><div class="lr-meta">Supports XML sitemaps &amp; conditional GET (304)</div></div>
      <form id="crawlForm" style="display:flex;gap:6px;margin-top:6px;">
        <input id="crawlUrlInput" type="text" placeholder="https://example.com" style="flex:1;background:var(--bg);border:1px solid var(--border);border-radius:10px;padding:8px 10px;color:var(--text);font-size:13px;user-select:text;">
        <button class="btn primary" type="submit">Crawl</button>
      </form>
      <div id="crawlStatus" class="lr-meta" style="margin-top:4px;"></div>
    </div>
    <div style="display:flex;flex-wrap:wrap;gap:8px;justify-content:space-between;margin-top:14px;">
      <div style="display:flex;gap:6px;">
        <button class="btn danger" id="btnClearData">Clear Data</button>
        <button class="btn danger" id="btnResetLearn">Reset Learning</button>
      </div>
      <button class="btn" data-close="settingsSheet">Done</button>
    </div>
  </div>
</div>

<script>
  const send = (msg) => {
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(JSON.stringify(msg));
    }
  };

  let app = {
    theme: "dark",
    hand_mode: "right",
    smooth_120fps: true,
    https_only: true,
    strip_tracking: true,
    anti_fingerprint: true,
    fullscreen: false,
    compact_dock: false,
    game_mode: false,
    tabs: [],
    games: [],
    engines: { default_id: "cairn", engines: [] },
    tls_backend: "",
    recent_searches: [],
    search: { documents: 0, total_clicks: 0, mean_reciprocal_rank: 0, wal_bytes: 0 },
    adblock: { enabled: true, blocked_count: 0, total_rules: 0, sources: [] },
    last_results: null,
    active_category: "All",
    game_filter: "",
    show_explain: false,
    tab_drawer_open: false,
    live_fps: 120,
    last_search_ts: 0,
  };

  let suggestTimer = null;
  let toastTimer = null;
  let omniSuggestOpen = false;

  function activeEngine() {
    const list = (app.engines && app.engines.engines) || [];
    const defId = (app.engines && app.engines.default_id) || "cairn";
    return list.find(e => e.id === defId) || { id: "cairn", name: "Cairn Search", bang: "cairn", is_cairn: true };
  }

  function formatBytes(n) {
    const v = Number(n || 0);
    if (v < 1024) return `${v} B`;
    if (v < 1048576) return `${(v / 1024).toFixed(1)} KB`;
    return `${(v / 1048576).toFixed(2)} MB`;
  }

  function showToast(msg, isWarn = false) {
    const el = document.getElementById("safetyToast");
    if (!el || !msg) return;
    el.textContent = msg;
    el.classList.toggle("warn", !!isWarn);
    el.classList.add("open");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove("open"), 4200);
  }

  function setSuggestOpen(target, open) {
    const id = target === "hero" ? "heroSuggest" : "omniSuggest";
    const box = document.getElementById(id);
    if (box) box.classList.toggle("open", !!open);
    if (target === "omni" && omniSuggestOpen !== !!open) {
      omniSuggestOpen = !!open;
      send({ type: "suggest_open", open: omniSuggestOpen });
    }
  }

  function requestSuggest(target, value) {
    clearTimeout(suggestTimer);
    const trimmed = String(value || "").trim();
    if (!trimmed) {
      setSuggestOpen(target, false);
      return;
    }
    suggestTimer = setTimeout(() => {
      if (trimmed.startsWith("!") && !trimmed.includes(" ")) {
        renderSuggest(target, { query: trimmed, instant_answer: null, suggestions: [] });
        return;
      }
      send({ type: "suggest", target, query: trimmed });
    }, 55);
  }

  function renderSuggest(target, payload) {
    const boxId = target === "hero" ? "heroSuggest" : "omniSuggest";
    const box = document.getElementById(boxId);
    if (!box) return;
    const q = String(payload.query || "").trim();
    const rows = [];

    if (payload.instant_answer) {
      const a = payload.instant_answer;
      rows.push(`<div class="suggest-item" data-pick="${esc(a.result)}">
        <div class="si-left"><span>=</span><strong class="si-val">${esc(a.result)}</strong></div>
        <span class="si-meta">${esc(a.kind)} • ${esc(a.expression)}</span>
      </div>`);
    }

    if (q.startsWith("!") && !q.includes(" ")) {
      const kw = q.slice(1).toLowerCase();
      const engines = (app.engines && app.engines.engines) || [];
      engines
        .filter(e => !kw || e.bang.startsWith(kw) || e.name.toLowerCase().includes(kw))
        .slice(0, 5)
        .forEach(e => {
          const fill = `!${e.bang} `;
          rows.push(`<div class="suggest-item" data-fill="${esc(fill)}" data-target="${target}">
            <div class="si-left"><span>!</span><span class="si-val"><strong>!${esc(e.bang)}</strong> — ${esc(e.name)}</span></div>
            <span class="si-meta">bang shortcut</span>
          </div>`);
        });
    } else {
      (payload.suggestions || []).slice(0, 6).forEach(s => {
        rows.push(`<div class="suggest-item" data-pick="${esc(s)}">
          <div class="si-left"><span>⌕</span><span class="si-val">${esc(s)}</span></div>
          <span class="si-meta">Cairn</span>
        </div>`);
      });
    }

    if (!rows.length) {
      setSuggestOpen(target, false);
      return;
    }
    box.innerHTML = rows.join("");
    box.querySelectorAll("[data-pick]").forEach(el => {
      el.onmousedown = (e) => {
        e.preventDefault();
        setSuggestOpen(target, false);
        send({ type: "omnibox", value: el.dataset.pick });
      };
    });
    box.querySelectorAll("[data-fill]").forEach(el => {
      el.onmousedown = (e) => {
        e.preventDefault();
        const input = document.getElementById(target === "hero" ? "heroInput" : "omniInput");
        if (input) {
          input.value = el.dataset.fill;
          input.focus();
        }
        setSuggestOpen(target, false);
      };
    });
    setSuggestOpen(target, true);
  }

  // Real-time 120 Hz frame meter via requestAnimationFrame.
  let frameCount = 0, fpsTimer = performance.now();
  function fpsTick(now) {
    frameCount++;
    if (now - fpsTimer >= 500) {
      app.live_fps = Math.min(240, Math.round((frameCount * 1000) / (now - fpsTimer)));
      frameCount = 0; fpsTimer = now;
      const el = document.getElementById("fpsReadout");
      if (el) el.textContent = `Live: ${app.live_fps} FPS • Target: ${app.smooth_120fps ? "120 FPS (8.33 ms)" : "Reduced"}`;
      const tel = document.getElementById("fpsChip");
      if (tel) tel.textContent = `${app.live_fps} FPS`;
    }
    requestAnimationFrame(fpsTick);
  }
  requestAnimationFrame(fpsTick);

  function esc(s) {
    return String(s ?? "").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;");
  }

  window.__CAIRN_UPDATE__ = (state) => {
    const prevResults = app.last_results;
    app = Object.assign(app, state);
    if (state.last_results === undefined) app.last_results = prevResults;
    applyChrome();
    render();
  };

  window.__CAIRN_SEARCH_RESULTS__ = (res) => {
    app.last_results = res;
    app.last_search_ts = performance.now();
    app.game_mode = false;
    setSuggestOpen("omni", false);
    setSuggestOpen("hero", false);
    render();
  };

  window.__CAIRN_SUGGEST__ = (payload) => {
    if (!payload) return;
    renderSuggest(payload.target === "hero" ? "hero" : "omni", payload);
  };

  window.__CAIRN_SAFETY_WARN__ = (msg) => showToast(msg, true);

  window.__CAIRN_STATUS__ = (msg) => {
    const el = document.getElementById("crawlStatus");
    if (el) el.textContent = msg;
    const ab = document.getElementById("adblockSub");
    if (ab && msg.toLowerCase().includes("filter")) ab.textContent = msg;
    showToast(msg, msg.toLowerCase().includes("could not") || msg.toLowerCase().includes("error") || msg.toLowerCase().includes("blocked"));
  };

  function applyChrome() {
    document.documentElement.setAttribute("data-theme", app.theme);
    document.documentElement.setAttribute("data-hand", app.hand_mode);
    document.documentElement.setAttribute("data-motion", app.smooth_120fps ? "120" : "off");
    document.body.classList.toggle("compact-dock", !!app.compact_dock && !app.game_mode);
    document.body.classList.toggle("fs-mode", !!app.fullscreen);

    const active = app.tabs.find(t => t.active);
    const eng = activeEngine();
    document.getElementById("tabCount").textContent = app.tabs.length;
    document.getElementById("blockedBadge").textContent = app.adblock.blocked_count || 0;
    document.getElementById("btnBack").disabled = !(active && active.can_back);
    document.getElementById("btnFwd").disabled = !(active && active.can_forward);
    document.getElementById("btnFs").style.display = (active && !active.is_internal) ? "inline-flex" : "none";
    document.getElementById("btnGames").classList.toggle("primary", !!app.game_mode);

    const pill = document.getElementById("enginePill");
    if (pill) {
      const short = eng.is_cairn ? "Cairn" : `!${eng.bang}`;
      pill.textContent = `${short} ▾`;
      pill.title = `Default: ${eng.name} (click to switch or add)`;
    }

    const input = document.getElementById("omniInput");
    input.placeholder = `Search ${eng.name}, !bang, or URL...`;
    if (document.activeElement !== input && active) {
      input.value = active.is_internal ? "" : active.url;
    }

    const strip = document.getElementById("tabStrip");
    strip.classList.toggle("open", !!app.tab_drawer_open);
    strip.innerHTML = app.tabs.map(t => `
      <div class="tab-pill ${t.active ? "active" : ""} ${t.is_private ? "private" : ""}" data-switch="${t.id}">
        <span>${t.is_game ? "🎮" : (t.is_private ? "🕶" : "◌")}</span>
        <span class="t-title">${esc(t.title || "New Tab")}</span>
        <span class="t-close" data-close-tab="${t.id}">×</span>
      </div>
    `).join("") + `<button class="tab-pill" id="stripNewTab">+ New</button><button class="tab-pill private" id="stripPrivateTab">🕶 Private</button>`;

    strip.querySelectorAll("[data-switch]").forEach(el => {
      el.onclick = (e) => {
        if (e.target.dataset.closeTab) return;
        send({ type: "switch_tab", id: Number(el.dataset.switch) });
      };
    });
    strip.querySelectorAll("[data-close-tab]").forEach(el => {
      el.onclick = (e) => {
        e.stopPropagation();
        send({ type: "close_tab", id: Number(el.dataset.closeTab) });
      };
    });
    const snt = document.getElementById("stripNewTab");
    if (snt) snt.onclick = () => send({ type: "new_tab" });
    const spt = document.getElementById("stripPrivateTab");
    if (spt) spt.onclick = () => send({ type: "new_private_tab" });

    // Search engines sheet list
    const engList = document.getElementById("enginesList");
    if (engList && app.engines && app.engines.engines) {
      engList.innerHTML = app.engines.engines.map(e => `
        <div class="list-row">
          <div style="min-width:0;">
            <strong>${esc(e.name)}</strong> <span class="badge">!${esc(e.bang)}</span> ${e.is_default ? `<span class="chip green" style="padding:2px 6px;font-size:10px;">Default</span>` : ""}
            <div class="lr-meta" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${e.is_cairn ? "Local self-improving Cairn Search engine" : esc(e.url_template)}</div>
          </div>
          <div style="display:flex;gap:5px;flex-shrink:0;">
            <button class="btn ${e.is_default ? "primary" : ""}" style="padding:5px 10px;" data-use-eng="${esc(e.id)}">${e.is_default ? "Active" : "Use"}</button>
            ${e.builtin ? "" : `<button class="btn danger" style="padding:5px 9px;" data-rm-eng="${esc(e.id)}" title="Remove">×</button>`}
          </div>
        </div>
      `).join("");
      engList.querySelectorAll("[data-use-eng]").forEach(btn => {
        btn.onclick = () => send({ type: "set_search_engine", id: btn.dataset.useEng });
      });
      engList.querySelectorAll("[data-rm-eng]").forEach(btn => {
        btn.onclick = () => send({ type: "remove_search_engine", id: btn.dataset.rmEng });
      });
    }

    // Adblock sheet content
    const abBtn = document.getElementById("btnAbToggle");
    if (abBtn) {
      abBtn.textContent = app.adblock.enabled ? "ON" : "OFF";
      abBtn.classList.toggle("primary", !!app.adblock.enabled);
    }
    const rChip = document.getElementById("abRuleChip");
    if (rChip) rChip.textContent = `${(app.adblock.total_rules || 0).toLocaleString()} unique rules`;
    const bChip = document.getElementById("abBlockedChip");
    if (bChip) bChip.textContent = `${app.adblock.blocked_count || 0} blocked`;
    const listEl = document.getElementById("abSourcesList");
    if (listEl && app.adblock.sources) {
      listEl.innerHTML = app.adblock.sources.map(s => `
        <div class="list-row">
          <div style="min-width:0;">
            <strong>${esc(s.name)}</strong> <span class="badge">${esc(s.ecosystem)}</span>
            <div class="lr-meta">${esc(s.last_status)}</div>
          </div>
          <button class="btn ${s.enabled ? "primary" : ""}" style="padding:5px 10px;" data-toggle-src="${esc(s.id)}">${s.enabled ? "On" : "Off"}</button>
        </div>
      `).join("");
      listEl.querySelectorAll("[data-toggle-src]").forEach(btn => {
        btn.onclick = () => send({ type: "adblock_toggle_source", id: btn.dataset.toggleSrc });
      });
    }

    const setM = document.getElementById("setMotionBtn");
    if (setM) setM.textContent = app.smooth_120fps ? "120 FPS" : "Reduced";

    const syncToggle = (id, on) => {
      const b = document.getElementById(id);
      if (b) { b.textContent = on ? "ON" : "OFF"; b.classList.toggle("primary", !!on); }
    };
    syncToggle("setHttpsBtn", app.https_only);
    syncToggle("setStripBtn", app.strip_tracking);
    syncToggle("setFpBtn", app.anti_fingerprint);

    const walEl = document.getElementById("walReadout");
    if (walEl) {
      const wb = (app.search && app.search.wal_bytes) || 0;
      const tls = app.tls_backend || (app.search && app.search.tls_backend) || "rustls";
      walEl.textContent = `WAL ${formatBytes(wb)} • ${tls}`;
    }
  }

  function render() {
    if (app.compact_dock && !app.game_mode) return;
    const stage = document.getElementById("stage");
    if (app.game_mode) {
      renderGameMode(stage);
    } else if (app.last_results) {
      renderSearchResults(stage, app.last_results);
    } else {
      // Preserve live typing in hero search input across background state updates.
      if (document.activeElement && document.activeElement.id === "heroInput") return;
      renderHome(stage);
    }
  }

  function renderHome(stage) {
    const games = (app.games || []).slice(0, 6);
    const eng = activeEngine();
    const active = app.tabs.find(t => t.active);
    const isPriv = active && active.is_private;
    stage.innerHTML = `
      <div class="top-pill-row">
        <div class="brand"><span class="brand-dot"></span>${isPriv ? "PRIVATE TAB" : "CAIRN BROWSER"}</div>
        <div class="telemetry">
          <span class="chip" id="fpsChip">${app.live_fps} FPS</span>
          <span class="chip green">🛡 ${(app.adblock.total_rules || 0).toLocaleString()} rules</span>
          <span class="chip">Index ${app.search.documents || 0}</span>
          <span class="chip">MRR ${(app.search.mean_reciprocal_rank || 0).toFixed(2)}</span>
        </div>
      </div>
      <div class="home-hero">
        <div class="home-title">${isPriv ? "Private. Fast. Zero Ads." : "Search. Play. Zero Ads."}</div>
        <div class="home-sub">Default: ${esc(eng.name)} • Type <code>!bang</code> for any engine • Math &amp; unit instant answers • 120 FPS</div>
        <div class="hero-search-wrap">
          <form class="hero-search" id="heroForm">
            <button type="button" class="engine-pill" id="heroEngPill">${eng.is_cairn ? "Cairn" : "!" + esc(eng.bang)} ▾</button>
            <input id="heroInput" type="text" placeholder="Search ${esc(eng.name)}, calculate 2+2, or paste URL..." autocomplete="off" autofocus>
            <button class="btn primary" type="submit">Search</button>
          </form>
          <div class="suggest-box down" id="heroSuggest"></div>
        </div>
        <div class="quick-row">
          ${(app.recent_searches || []).slice(0, 5).map(q => `<button class="pill" data-q="${esc(q)}">${esc(q)}</button>`).join("")}
          <button class="pill active" id="homeOpenGames">🎮 Open Game Mode</button>
          <button class="pill" id="homeDemoCrawl">⚡ Load Demo Web Index</button>
          <button class="pill" id="homeOpenEngines">⌕ Engines</button>
        </div>
      </div>
      <div class="quick-section">
        <div class="section-head"><span>Game Library Preview</span><button class="btn" id="homeAddGame" style="padding:5px 10px;font-size:11px;">+ Add Game</button></div>
        <div class="game-grid">
          ${games.map(tileHtml).join("")}
          <div class="game-tile tile-add" id="homeAddTile"><div class="plus">+</div><div style="font-size:12px;font-weight:600;">Add Game URL</div></div>
        </div>
      </div>
    `;
    const heroIn = document.getElementById("heroInput");
    heroIn.oninput = (e) => requestSuggest("hero", e.target.value);
    heroIn.onblur = () => setTimeout(() => setSuggestOpen("hero", false), 140);
    document.getElementById("heroEngPill").onclick = () => openSheet("enginesSheet");
    document.getElementById("heroForm").onsubmit = (e) => {
      e.preventDefault();
      setSuggestOpen("hero", false);
      const v = heroIn.value.trim();
      if (v) send({ type: "omnibox", value: v });
    };
    stage.querySelectorAll("[data-q]").forEach(el => {
      el.onclick = () => send({ type: "omnibox", value: el.dataset.q });
    });
    document.getElementById("homeOpenGames").onclick = () => send({ type: "toggle_game_mode", open: true });
    document.getElementById("homeDemoCrawl").onclick = () => send({ type: "seed_demo" });
    document.getElementById("homeOpenEngines").onclick = () => openSheet("enginesSheet");
    document.getElementById("homeAddGame").onclick = () => openSheet("addGameSheet");
    document.getElementById("homeAddTile").onclick = () => openSheet("addGameSheet");
    bindTileEvents(stage);
  }

  function renderSearchResults(stage, res) {
    const hits = res.hits || [];
    const ans = res.instant_answer;
    stage.innerHTML = `
      <div class="top-pill-row">
        <div class="brand" style="cursor:pointer;" id="backHome"><span class="brand-dot"></span>CAIRN SEARCH</div>
        <div class="telemetry">
          <span class="chip" id="fpsChip">${app.live_fps} FPS</span>
          <button class="chip" style="cursor:pointer;" id="toggleExplain">${app.show_explain ? "Hide Explain" : "Explain"}</button>
          <button class="chip" style="cursor:pointer;" id="clearRes">Home</button>
        </div>
      </div>
      <div class="results-wrap">
        <div class="meta-bar">
          <strong>"${esc(res.query)}"</strong>
          <span>${res.total_matches} match(es)</span>
          <span>Query #${res.query_id}</span>
          ${(res.expanded_terms || []).map(t => `<span class="chip">+${esc(t.term)}</span>`).join("")}
        </div>
        ${ans ? `
          <div class="instant-card">
            <div>
              <div class="instant-expr">${esc(ans.kind)} • ${esc(ans.expression)}</div>
              <div class="instant-val">${esc(ans.result)}</div>
            </div>
            <button class="btn" id="copyInstant">Copy</button>
          </div>
        ` : ""}
        ${(res.spell_suggestions || []).length ? `<div class="meta-bar">Did you mean: ${(res.spell_suggestions).map(s => `<button class="pill" data-q="${esc(s.suggestion)}">${esc(s.suggestion)}</button>`).join(" ")}</div>` : ""}
        ${(res.related_queries || []).length ? `<div class="meta-bar">Related: ${(res.related_queries).map(rq => `<button class="pill" data-q="${esc(rq)}">${esc(rq)}</button>`).join(" ")}</div>` : ""}
        ${hits.length === 0 && !ans ? `<div class="result-card"><div class="result-title">No indexed matches yet</div><div class="result-snippet">Crawl a website from Settings (⋯), try <code>!ddg ${esc(res.query)}</code> to search another engine, or load the demo web index.</div></div>` : ""}
        ${hits.map(h => `
          <div class="result-card" data-open-url="${esc(h.url)}" data-doc-id="${h.doc_id}" data-qid="${res.query_id}">
            <div class="result-url">${esc(h.url)}</div>
            <div class="result-title">${esc(h.title)}</div>
            <div class="result-snippet">${esc(h.snippet)}</div>
            <div class="result-actions">
              <span>score ${Number(h.score).toFixed(3)} • pr ${Number(h.pagerank).toFixed(2)} • ctr ${Number(h.query_doc_ctr).toFixed(2)}</span>
              <div style="display:flex;gap:6px;">
                <button class="btn" style="padding:4px 9px;font-size:11px;" data-rate="1" data-doc="${h.doc_id}" data-qid="${res.query_id}">👍</button>
                <button class="btn" style="padding:4px 9px;font-size:11px;" data-rate="-1" data-doc="${h.doc_id}" data-qid="${res.query_id}">👎</button>
              </div>
            </div>
            ${app.show_explain && h.contributions ? `<div class="explain-box">${Object.entries(h.contributions).filter(([,v]) => Math.abs(v) > 0.005).map(([k,v]) => `${k}=${v > 0 ? "+" : ""}${Number(v).toFixed(2)}`).join("  ")}</div>` : ""}
          </div>
        `).join("")}
      </div>
    `;
    const cp = document.getElementById("copyInstant");
    if (cp && ans) {
      cp.onclick = () => {
        if (navigator.clipboard) navigator.clipboard.writeText(ans.result).catch(() => {});
        showToast(`Copied: ${ans.result}`);
      };
    }
    document.getElementById("backHome").onclick = () => { app.last_results = null; render(); };
    document.getElementById("clearRes").onclick = () => { app.last_results = null; render(); };
    document.getElementById("toggleExplain").onclick = () => { app.show_explain = !app.show_explain; render(); };
    stage.querySelectorAll("[data-q]").forEach(el => {
      el.onclick = () => send({ type: "omnibox", value: el.dataset.q });
    });
    stage.querySelectorAll("[data-open-url]").forEach(card => {
      card.onclick = (e) => {
        if (e.target.dataset.rate) return;
        const dwell = Math.max(5, Math.min(180, (performance.now() - app.last_search_ts) / 1000));
        send({
          type: "search_click",
          query_id: Number(card.dataset.qid),
          doc_id: Number(card.dataset.docId),
          url: card.dataset.openUrl,
          dwell_secs: dwell,
        });
      };
    });
    stage.querySelectorAll("[data-rate]").forEach(btn => {
      btn.onclick = (e) => {
        e.stopPropagation();
        send({
          type: "search_rate",
          query_id: Number(btn.dataset.qid),
          doc_id: Number(btn.dataset.doc),
          rating: Number(btn.dataset.rate),
        });
      };
    });
  }

  function renderGameMode(stage) {
    const games = app.games || [];
    const cats = ["All", "Favorites", "Recent", "Puzzle", "Strategy", "Action", "Arcade", "Sim", "Custom"];
    const q = (app.game_filter || "").toLowerCase();
    let list = games.filter(g => {
      if (q && !g.title.toLowerCase().includes(q) && !g.domain.toLowerCase().includes(q)) return false;
      if (app.active_category === "Favorites") return g.favorite;
      if (app.active_category === "Recent") return g.play_count > 0;
      if (app.active_category !== "All") return g.category === app.active_category;
      return true;
    });
    if (app.active_category === "Recent") list.sort((a,b) => b.last_played - a.last_played);
    const featured = [...games].sort((a,b) => b.last_played - a.last_played || b.play_count - a.play_count)[0];

    stage.innerHTML = `
      <div class="top-pill-row">
        <div class="brand"><span class="brand-dot"></span>GAME MODE</div>
        <div class="telemetry">
          <span class="chip" id="fpsChip">${app.live_fps} FPS</span>
          <span class="chip">${games.length} games</span>
          <button class="btn primary" style="padding:6px 12px;" id="gmAddBtn">+ Add Game</button>
          <button class="btn" style="padding:6px 12px;" id="gmExitBtn">Browser</button>
        </div>
      </div>
      ${featured ? `
      <div class="game-hero" style="background:linear-gradient(135deg, ${featured.accent_primary}, ${featured.accent_secondary});">
        <div style="font-size:11px;letter-spacing:0.12em;text-transform:uppercase;color:rgba(255,255,255,0.72);">${esc(featured.category)} • ${featured.play_count} plays</div>
        <h2>${esc(featured.title)}</h2>
        <p>${esc(featured.description)}</p>
        <div class="game-hero-actions">
          <button class="btn" style="background:#fff;color:#000;border-color:#fff;" data-play="${featured.id}" data-fs="0">▶ Play</button>
          <button class="btn" style="background:rgba(0,0,0,0.45);color:#fff;border-color:rgba(255,255,255,0.35);" data-play="${featured.id}" data-fs="1">⛶ Play Fullscreen</button>
        </div>
      </div>` : ""}
      <div class="game-toolbar">
        <div class="cat-pills">
          ${cats.map(c => `<button class="pill ${app.active_category === c ? "active" : ""}" data-cat="${c}">${c}</button>`).join("")}
        </div>
        <input id="gmFilter" value="${esc(app.game_filter)}" placeholder="Filter library..." style="background:var(--surface);border:1px solid var(--border);border-radius:999px;padding:7px 14px;color:var(--text);font-size:12px;outline:none;user-select:text;min-width:170px;">
      </div>
      <div class="game-grid">
        ${list.map(tileHtml).join("")}
        <div class="game-tile tile-add" id="gmAddTile"><div class="plus">+</div><div style="font-size:13px;font-weight:700;">Add Game Link</div><div style="font-size:11px;">Paste any URL</div></div>
      </div>
    `;
    document.getElementById("gmAddBtn").onclick = () => openSheet("addGameSheet");
    document.getElementById("gmAddTile").onclick = () => openSheet("addGameSheet");
    document.getElementById("gmExitBtn").onclick = () => send({ type: "toggle_game_mode", open: false });
    document.getElementById("gmFilter").oninput = (e) => { app.game_filter = e.target.value; renderGameMode(stage); document.getElementById("gmFilter").focus(); };
    stage.querySelectorAll("[data-cat]").forEach(el => {
      el.onclick = () => { app.active_category = el.dataset.cat; renderGameMode(stage); };
    });
    stage.querySelectorAll("[data-play]").forEach(el => {
      el.onclick = () => send({ type: "launch_game", id: Number(el.dataset.play), fullscreen: el.dataset.fs === "1" });
    });
    bindTileEvents(stage);
  }

  function tileHtml(g) {
    return `
      <div class="game-tile" data-tile-play="${g.id}">
        <div class="tile-cover" style="background:linear-gradient(145deg, ${g.accent_primary}, ${g.accent_secondary});">
          ${esc(g.monogram)}
          <button class="tile-fav" style="right:auto;left:8px;opacity:0.78;" data-rm-game="${g.id}" title="Remove">×</button>
          <button class="tile-fav ${g.favorite ? "on" : ""}" data-fav="${g.id}" title="Favorite">★</button>
        </div>
        <div class="tile-body">
          <div class="tile-title">${esc(g.title)}</div>
          <div class="tile-meta"><span>${esc(g.category)}</span><span>${g.play_count > 0 ? g.play_count + " plays" : esc(g.domain)}</span></div>
        </div>
      </div>
    `;
  }

  function bindTileEvents(root) {
    root.querySelectorAll("[data-tile-play]").forEach(el => {
      el.onclick = (e) => {
        if (e.target.dataset.fav || e.target.dataset.rmGame) return;
        send({ type: "launch_game", id: Number(el.dataset.tilePlay), fullscreen: false });
      };
    });
    root.querySelectorAll("[data-fav]").forEach(btn => {
      btn.onclick = (e) => {
        e.stopPropagation();
        send({ type: "toggle_game_fav", id: Number(btn.dataset.fav) });
      };
    });
    root.querySelectorAll("[data-rm-game]").forEach(btn => {
      btn.onclick = (e) => {
        e.stopPropagation();
        send({ type: "remove_game", id: Number(btn.dataset.rmGame) });
      };
    });
  }

  function openSheet(id) {
    document.querySelectorAll(".sheet-backdrop").forEach(s => s.classList.remove("open"));
    document.getElementById(id).classList.add("open");
    send({ type: "sheet_open", open: true });
  }
  function closeSheet(id) {
    document.getElementById(id).classList.remove("open");
    const anyOpen = [...document.querySelectorAll(".sheet-backdrop")].some(s => s.classList.contains("open"));
    send({ type: "sheet_open", open: anyOpen });
  }

  document.querySelectorAll("[data-close]").forEach(b => b.onclick = () => closeSheet(b.dataset.close));
  document.querySelectorAll(".sheet-backdrop").forEach(bd => {
    bd.onclick = (e) => { if (e.target === bd) closeSheet(bd.id); };
  });

  // Dock actions
  const omniIn = document.getElementById("omniInput");
  omniIn.oninput = (e) => requestSuggest("omni", e.target.value);
  omniIn.onblur = () => setTimeout(() => setSuggestOpen("omni", false), 140);
  document.getElementById("omniForm").onsubmit = (e) => {
    e.preventDefault();
    setSuggestOpen("omni", false);
    const v = omniIn.value.trim();
    if (v) send({ type: "omnibox", value: v });
  };
  document.getElementById("enginePill").onclick = () => openSheet("enginesSheet");
  document.getElementById("openEnginesFromSettings").onclick = () => openSheet("enginesSheet");
  document.getElementById("btnBack").onclick = () => send({ type: "go_back" });
  document.getElementById("btnFwd").onclick = () => send({ type: "go_forward" });
  document.getElementById("btnReload").onclick = () => send({ type: "reload" });
  document.getElementById("btnTabs").onclick = () => {
    app.tab_drawer_open = !app.tab_drawer_open;
    applyChrome();
    send({ type: "tab_drawer", open: app.tab_drawer_open });
  };
  document.getElementById("btnGames").onclick = () => send({ type: "toggle_game_mode", open: !app.game_mode });
  document.getElementById("btnAdblock").onclick = () => openSheet("adblockSheet");
  document.getElementById("btnTheme").onclick = () => send({ type: "toggle_theme" });
  document.getElementById("btnFs").onclick = () => send({ type: "toggle_fullscreen" });
  document.getElementById("btnExitFs").onclick = () => send({ type: "set_fullscreen", value: false });
  document.getElementById("btnNewTab").onclick = () => send({ type: "new_tab" });
  document.getElementById("btnSettings").onclick = () => openSheet("settingsSheet");
  document.getElementById("setThemeBtn").onclick = () => send({ type: "toggle_theme" });
  document.getElementById("setMotionBtn").onclick = () => send({ type: "toggle_motion" });
  document.getElementById("setHttpsBtn").onclick = () => send({ type: "toggle_https_only" });
  document.getElementById("setStripBtn").onclick = () => send({ type: "toggle_strip_tracking" });
  document.getElementById("setFpBtn").onclick = () => send({ type: "toggle_anti_fingerprint" });
  document.getElementById("btnCompactWal").onclick = () => send({ type: "compact_wal" });
  document.getElementById("btnClearData").onclick = () => send({ type: "clear_data" });
  document.querySelectorAll("[data-hand]").forEach(b => b.onclick = () => send({ type: "set_hand", mode: b.dataset.hand }));
  document.getElementById("btnResetLearn").onclick = () => send({ type: "reset_learning" });

  document.getElementById("addEngineForm").onsubmit = (e) => {
    e.preventDefault();
    const name = document.getElementById("engNameInput").value.trim();
    const bang = document.getElementById("engBangInput").value.trim();
    const url_template = document.getElementById("engUrlInput").value.trim();
    if (!name || !bang || !url_template) return;
    send({ type: "add_search_engine", name, bang, url_template });
    document.getElementById("engNameInput").value = "";
    document.getElementById("engBangInput").value = "";
    document.getElementById("engUrlInput").value = "";
  };

  document.getElementById("addGameForm").onsubmit = (e) => {
    e.preventDefault();
    const url = document.getElementById("gameUrlInput").value.trim();
    const title = document.getElementById("gameTitleInput").value.trim();
    const category = document.getElementById("gameCatInput").value;
    if (!url) return;
    send({ type: "add_game", url, title, category });
    document.getElementById("gameUrlInput").value = "";
    document.getElementById("gameTitleInput").value = "";
    closeSheet("addGameSheet");
  };

  document.getElementById("btnAbToggle").onclick = () => send({ type: "adblock_toggle" });
  document.getElementById("btnSyncAll").onclick = () => send({ type: "adblock_sync" });
  document.getElementById("abRuleForm").onsubmit = (e) => {
    e.preventDefault();
    const rule = document.getElementById("abRuleInput").value.trim();
    if (!rule) return;
    send({ type: "adblock_add_rule", rule });
    document.getElementById("abRuleInput").value = "";
  };
  document.getElementById("crawlForm").onsubmit = (e) => {
    e.preventDefault();
    const url = document.getElementById("crawlUrlInput").value.trim();
    if (!url) return;
    document.getElementById("crawlStatus").textContent = "Crawling...";
    send({ type: "crawl", url });
  };

  window.addEventListener("keydown", (e) => {
    if (e.key === "F11") { e.preventDefault(); send({ type: "toggle_fullscreen" }); }
    else if (e.key === "Escape") {
      setSuggestOpen("omni", false);
      setSuggestOpen("hero", false);
      if (app.fullscreen) send({ type: "set_fullscreen", value: false });
    }
  });

  send({ type: "ready" });
</script>
</body>
</html>
"##;
