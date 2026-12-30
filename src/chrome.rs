//! 100% pure-Rust generated minimal UI shell for Cairn Browser (`cairn://shell`).
//!
//! Pure OLED dark (`#000000`) & pure light (`#FFFFFF`), calm uncluttered layout,
//! single-screen IME-safe search bar, slim 5-button one-handed bottom thumb dock,
//! Dory-2.0-style Elastic Loop dial (`1x`–`4x`), live keyword search with automatic
//! local learning, instant answers, multi-engine `!bangs`, unified 23-source adblock hub,
//! and instant Steam-like Game Mode showing every game in one tap.

/// Return the self-contained browser chrome document string served via `cairn://shell`.
pub fn render_shell_document() -> String {
    SHELL_TEMPLATE.to_string()
}

const SHELL_TEMPLATE: &str = r##"<!doctype html>
<html lang="en" data-theme="dark" data-hand="right" data-motion="120">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<title>Cairn</title>
<style>
  :root {
    --bg: #000000;
    --surface: #0f0f0f;
    --surface-2: #191919;
    --border: #242424;
    --text: #ffffff;
    --muted: #888888;
    --accent: #ffffff;
    --accent-fg: #000000;
    --shield: #22c55e;
    --danger: #ef4444;
    --spring: cubic-bezier(0.22, 1.16, 0.36, 1);
    --ease: cubic-bezier(0.22, 1, 0.36, 1);
    --dur: 220ms;
  }
  [data-theme="light"] {
    --bg: #ffffff;
    --surface: #f4f4f4;
    --surface-2: #eaeaea;
    --border: #e0e0e0;
    --text: #000000;
    --muted: #666666;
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
    position: fixed; inset: 0;
    display: flex; flex-direction: column; justify-content: flex-end;
    pointer-events: none;
  }
  .stage {
    flex: 1; width: 100%; overflow-y: auto; overflow-x: hidden;
    padding: max(14px, env(safe-area-inset-top)) 18px 20px;
    background: var(--bg); pointer-events: auto;
    transition: opacity var(--dur) var(--ease), background var(--dur) var(--ease);
  }
  body.compact-dock .stage,
  body.fs-mode .stage { display: none; pointer-events: none; }

  /* Minimal header */
  .topbar {
    max-width: 780px; margin: 0 auto 12px;
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
  }
  .wordmark {
    font-size: 12px; font-weight: 700; letter-spacing: 0.2em; text-transform: uppercase;
    display: inline-flex; align-items: center; gap: 8px; cursor: pointer;
  }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--text); }
  .dot.priv { background: var(--shield); }
  .subtle-pill {
    font-size: 11px; color: var(--muted); border: 1px solid var(--border);
    border-radius: 999px; padding: 4px 10px; background: transparent;
    cursor: pointer; font-weight: 500;
  }
  .subtle-pill.on { color: var(--text); border-color: var(--text); }

  /* Ultra-minimal Home */
  .home-wrap {
    max-width: 560px; min-height: 62vh; margin: 0 auto;
    display: flex; flex-direction: column; justify-content: center; gap: 22px;
    transition: min-height var(--dur) var(--ease), justify-content var(--dur) var(--ease);
  }
  body.typing .home-wrap {
    min-height: 0; justify-content: flex-start; padding-top: 4px; gap: 12px;
  }
  .home-title {
    font-size: clamp(34px, 9vw, 48px); font-weight: 800; letter-spacing: -0.04em;
    text-align: center; transition: opacity var(--dur) var(--ease), font-size var(--dur) var(--ease);
  }
  body.typing .home-title { font-size: 22px; margin-bottom: 0; }
  .search-wrap { position: relative; width: 100%; }
  .search-bar {
    display: flex; align-items: center; gap: 8px;
    background: var(--surface); border: 1px solid var(--border);
    border-radius: 999px; padding: 6px 8px 6px 10px; height: 52px;
    transition: border-color 160ms var(--ease);
  }
  .search-bar:focus-within { border-color: var(--text); }
  .search-bar input {
    flex: 1; min-width: 0; border: none; outline: none; background: transparent;
    color: var(--text); font-size: 16px; user-select: text;
  }
  .eng-btn {
    flex-shrink: 0; border: none; background: var(--surface-2); color: var(--text);
    border-radius: 999px; padding: 6px 10px; font-size: 11px; font-weight: 700;
    cursor: pointer; white-space: nowrap;
  }
  .go-btn {
    flex-shrink: 0; width: 38px; height: 38px; border-radius: 999px;
    border: none; background: var(--accent); color: var(--accent-fg);
    font-size: 16px; font-weight: 700; cursor: pointer;
    display: inline-flex; align-items: center; justify-content: center;
  }
  .recent-row {
    display: flex; flex-wrap: wrap; gap: 6px; justify-content: center;
  }
  body.typing .recent-row { display: none; }

  /* Suggestions */
  .suggest-box {
    display: none; flex-direction: column; gap: 2px;
    background: var(--surface); border: 1px solid var(--border);
    border-radius: 18px; padding: 6px; max-height: 220px; overflow-y: auto; z-index: 30;
  }
  .suggest-box.open { display: flex; }
  .suggest-box.down { margin-top: 8px; }
  .suggest-item {
    display: flex; align-items: center; justify-content: space-between; gap: 8px;
    padding: 10px 12px; border-radius: 12px; cursor: pointer; font-size: 14px;
  }
  .suggest-item:hover, .suggest-item:active { background: var(--surface-2); }
  .si-val { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .si-meta { font-size: 11px; color: var(--muted); flex-shrink: 0; }

  /* Clean Editorial Results */
  .results-wrap { max-width: 720px; margin: 0 auto; padding-bottom: 16px; }
  .live-bar {
    font-size: 12px; color: var(--muted); padding: 8px 0 10px;
    display: flex; align-items: center; gap: 8px;
  }
  .pulse {
    width: 7px; height: 7px; border-radius: 50%; background: var(--shield);
    animation: pulse 1.1s infinite ease-in-out;
  }
  @keyframes pulse { 0%,100% { opacity: 0.35; } 50% { opacity: 1; } }
  .instant-card {
    background: var(--surface); border: 1px solid var(--border);
    border-radius: 18px; padding: 14px 16px; margin-bottom: 14px;
    display: flex; align-items: center; justify-content: space-between; gap: 12px;
  }
  .instant-expr { font-size: 12px; color: var(--muted); }
  .instant-val { font-size: 26px; font-weight: 800; letter-spacing: -0.02em; }
  .hit {
    padding: 14px 2px; border-bottom: 1px solid var(--border); cursor: pointer;
  }
  .hit:last-child { border-bottom: none; }
  .hit-meta {
    font-size: 11px; color: var(--muted); margin-bottom: 3px;
    display: flex; align-items: center; gap: 6px;
  }
  .learned-tag { color: var(--shield); font-weight: 600; }
  .hit-title { font-size: 17px; font-weight: 700; margin-bottom: 4px; line-height: 1.25; }
  .hit-snip { font-size: 13px; color: var(--muted); line-height: 1.45; }
  .hit-foot {
    display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-top: 8px;
  }
  .explain-box {
    margin-top: 6px; font-family: ui-monospace, monospace; font-size: 11px; color: var(--muted);
  }
  .rate-btn {
    border: 1px solid var(--border); background: transparent; color: var(--muted);
    border-radius: 999px; padding: 3px 9px; font-size: 12px; cursor: pointer;
  }
  .rate-btn:active { background: var(--surface-2); color: var(--text); }
  .chip-row { display: flex; flex-wrap: wrap; gap: 6px; margin: 6px 0 12px; }
  .chip {
    background: var(--surface); border: 1px solid var(--border); color: var(--muted);
    border-radius: 999px; padding: 5px 11px; font-size: 12px; cursor: pointer;
  }
  .chip.active { background: var(--accent); color: var(--accent-fg); border-color: var(--accent); }
  .chip.green { color: var(--shield); border-color: color-mix(in srgb, var(--shield) 45%, var(--border)); }

  /* Minimal Steam-like Game Mode — ALL games visible right away */
  .gm-head {
    max-width: 960px; margin: 0 auto 12px;
    display: flex; align-items: center; justify-content: space-between; gap: 8px;
  }
  .gm-title { font-size: 22px; font-weight: 800; letter-spacing: -0.03em; }
  .gm-grid {
    max-width: 960px; margin: 0 auto;
    display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 12px;
    padding-bottom: 16px;
  }
  @media (max-width: 520px) {
    .gm-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
  }
  .game-tile {
    background: var(--surface); border: 1px solid var(--border); border-radius: 16px;
    overflow: hidden; cursor: pointer; display: flex; flex-direction: column;
    transition: transform 180ms var(--spring), border-color 140ms;
  }
  .game-tile:active { transform: scale(0.96); border-color: var(--text); }
  .tile-cover {
    aspect-ratio: 4 / 3; display: flex; align-items: center; justify-content: center;
    font-size: 36px; font-weight: 900; color: #fff; position: relative;
  }
  .tile-act {
    position: absolute; top: 7px; width: 26px; height: 26px; border-radius: 999px;
    border: none; background: rgba(0,0,0,0.48); color: #fff; font-size: 12px;
    cursor: pointer; display: flex; align-items: center; justify-content: center;
  }
  .tile-act.fav { right: 7px; }
  .tile-act.fav.on { color: #facc15; }
  .tile-act.rm { left: 7px; }
  .tile-body { padding: 10px 11px; }
  .tile-name { font-size: 14px; font-weight: 700; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .tile-cat { font-size: 11px; color: var(--muted); margin-top: 2px; }
  .tile-add {
    border: 1.5px dashed var(--border); background: transparent;
    align-items: center; justify-content: center; min-height: 158px; color: var(--muted);
    gap: 4px; font-size: 13px; font-weight: 600;
  }

  /* Slim 5-Button One-Handed Bottom Dock */
  .dock {
    pointer-events: auto; background: var(--bg);
    border-top: 1px solid var(--border);
    padding: 8px 12px max(10px, env(safe-area-inset-bottom));
  }
  body.fs-mode .dock { display: none; }
  .dock-inner { max-width: 720px; margin: 0 auto; display: flex; flex-direction: column; gap: 7px; }
  [data-hand="right"] .dock-inner { margin-right: 0; }
  [data-hand="left"] .dock-inner { margin-left: 0; }
  body.is-home .omnibox-row { display: none; }

  .omnibox-row { display: flex; align-items: center; gap: 6px; }
  .omnibox-row .search-bar { flex: 1; height: 42px; padding: 4px 6px 4px 8px; }
  .omnibox-row .search-bar input { font-size: 14px; }
  .omnibox-row .go-btn { width: 32px; height: 32px; font-size: 14px; }

  .tab-strip {
    display: none; gap: 6px; overflow-x: auto; padding-bottom: 2px; scrollbar-width: none;
  }
  .tab-strip::-webkit-scrollbar { display: none; }
  .tab-strip.open { display: flex; }
  .tab-pill {
    display: inline-flex; align-items: center; gap: 7px; flex-shrink: 0;
    background: var(--surface); border: 1px solid var(--border); color: var(--muted);
    border-radius: 999px; padding: 6px 12px; font-size: 12px; font-weight: 600; cursor: pointer;
    max-width: 190px;
  }
  .tab-pill.active { color: var(--text); border-color: var(--text); }
  .tab-pill.private { border-style: dashed; }
  .t-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .nav-bar {
    display: grid; grid-template-columns: repeat(5, 1fr); gap: 6px; align-items: center;
  }
  .nav-btn {
    height: 40px; border-radius: 12px; border: none; background: transparent;
    color: var(--muted); font-size: 16px; font-weight: 600; cursor: pointer;
    display: inline-flex; align-items: center; justify-content: center; gap: 4px;
    transition: background 120ms, color 120ms, transform 120ms var(--spring);
  }
  .nav-btn:active { background: var(--surface-2); transform: scale(0.94); }
  .nav-btn.active { color: var(--text); background: var(--surface); }
  .nav-btn:disabled { opacity: 0.32; }
  .badge {
    font-size: 11px; font-weight: 700; font-variant-numeric: tabular-nums;
    padding: 1px 6px; border-radius: 999px; border: 1px solid var(--border);
    color: var(--text);
  }
  .badge.shield { color: var(--shield); border-color: color-mix(in srgb, var(--shield) 45%, var(--border)); }

  /* Buttons & Sheets */
  .btn {
    border: 1px solid var(--border); background: var(--surface-2); color: var(--text);
    border-radius: 12px; padding: 9px 14px; font-size: 13px; font-weight: 600; cursor: pointer;
  }
  .btn.primary { background: var(--accent); color: var(--accent-fg); border-color: var(--accent); }
  .btn.danger { color: var(--danger); border-color: color-mix(in srgb, var(--danger) 40%, var(--border)); }
  .btn.sm { padding: 5px 10px; font-size: 12px; border-radius: 10px; }

  .sheet-backdrop {
    position: fixed; inset: 0; background: rgba(0,0,0,0.6); z-index: 50;
    opacity: 0; pointer-events: none; transition: opacity 180ms var(--ease);
    display: flex; align-items: flex-end; justify-content: center; padding: 10px;
  }
  .sheet-backdrop.open { opacity: 1; pointer-events: auto; }
  .sheet {
    width: 100%; max-width: 560px; max-height: 82vh; overflow-y: auto;
    background: var(--bg); border: 1px solid var(--border); border-radius: 22px;
    padding: 18px; transform: translate3d(0, 28px, 0);
    transition: transform var(--dur) var(--spring);
  }
  .sheet-backdrop.open .sheet { transform: translate3d(0, 0, 0); }
  .sheet h3 { font-size: 18px; font-weight: 800; margin-bottom: 4px; }
  .sheet p.sub { font-size: 12px; color: var(--muted); margin-bottom: 12px; }
  .row {
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
    padding: 11px 0; border-bottom: 1px solid var(--border); font-size: 13px;
  }
  .row:last-child { border-bottom: none; }
  .row .sub { font-size: 11px; color: var(--muted); margin-top: 2px; }
  .field { display: flex; flex-direction: column; gap: 4px; margin-bottom: 10px; }
  .field label { font-size: 12px; color: var(--muted); }
  .field input, .field select {
    background: var(--surface); border: 1px solid var(--border); border-radius: 12px;
    color: var(--text); padding: 10px 12px; font-size: 15px; outline: none; user-select: text;
  }
  .quick-actions { display: grid; grid-template-columns: repeat(4, 1fr); gap: 8px; margin-bottom: 12px; }

  /* Floating Fullscreen exit pill */
  .fs-pill {
    position: fixed; bottom: 14px; right: 14px; z-index: 60;
    background: rgba(0,0,0,0.82); color: #fff; border: 1px solid rgba(255,255,255,0.22);
    border-radius: 999px; padding: 7px 14px; font-size: 12px; font-weight: 600;
    display: none; gap: 10px; align-items: center; pointer-events: auto;
  }
  body.fs-mode .fs-pill { display: inline-flex; }

  .toast {
    position: fixed; top: max(12px, env(safe-area-inset-top)); left: 50%;
    transform: translate3d(-50%, -18px, 0); z-index: 80;
    background: var(--surface-2); color: var(--text); border: 1px solid var(--border);
    border-radius: 999px; padding: 8px 14px; font-size: 12px; font-weight: 600;
    opacity: 0; pointer-events: none; max-width: 90vw;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
    transition: opacity 160ms var(--ease), transform 200ms var(--spring);
  }
  .toast.open { opacity: 1; transform: translate3d(-50%, 0, 0); }
  .toast.warn { border-color: var(--danger); color: var(--danger); }
</style>
</head>
<body class="is-home">
<div class="shell">
  <main class="stage" id="stage"></main>

  <div class="dock" id="dockWrap">
    <div class="dock-inner">
      <div class="suggest-box" id="omniSuggest"></div>
      <div class="tab-strip" id="tabStrip"></div>
      <form class="omnibox-row" id="omniForm">
        <div class="search-bar">
          <button type="button" class="eng-btn" id="enginePill">Cairn</button>
          <input id="omniInput" type="search" enterkeyhint="search" placeholder="Search or URL..." autocomplete="off" spellcheck="false">
          <button type="submit" class="go-btn" title="Go">→</button>
        </div>
      </form>
      <div class="nav-bar">
        <button class="nav-btn" id="btnBack" title="Back">‹</button>
        <button class="nav-btn" id="btnTabs" title="Tabs">▢ <span class="badge" id="tabCount">1</span></button>
        <button class="nav-btn" id="btnGames" title="Game Mode">🎮</button>
        <button class="nav-btn" id="btnAdblock" title="Shield">🛡 <span class="badge shield" id="blockedBadge">0</span></button>
        <button class="nav-btn" id="btnSettings" title="Menu">⋯</button>
      </div>
    </div>
  </div>
</div>

<div class="toast" id="safetyToast"></div>

<div class="fs-pill" id="fsPill">
  <span>Fullscreen</span>
  <button class="btn sm" id="btnExitFs" style="border-radius:999px;background:#fff;color:#000;">Exit</button>
</div>

<!-- Search Engines Sheet -->
<div class="sheet-backdrop" id="enginesSheet">
  <div class="sheet">
    <h3>Search Engines</h3>
    <p class="sub">Default engine or <code>!bang</code> shortcut (e.g. <code>!ddg rust</code>).</p>
    <div id="enginesList" style="margin-bottom:12px;"></div>
    <form id="addEngineForm" style="border-top:1px solid var(--border);padding-top:12px;">
      <div style="display:grid;grid-template-columns:1fr 90px;gap:8px;">
        <div class="field"><label>Name</label><input id="engNameInput" type="text" placeholder="MDN" required></div>
        <div class="field"><label>Bang</label><input id="engBangInput" type="text" placeholder="mdn" required></div>
      </div>
      <div class="field"><label>URL Template (<code>{query}</code>)</label><input id="engUrlInput" type="text" placeholder="https://example.com/search?q={query}" required></div>
      <div style="display:flex;gap:8px;justify-content:flex-end;">
        <button type="button" class="btn" data-close="enginesSheet">Close</button>
        <button type="submit" class="btn primary">Add</button>
      </div>
    </form>
  </div>
</div>

<!-- Add Game Sheet -->
<div class="sheet-backdrop" id="addGameSheet">
  <div class="sheet">
    <h3>Add Game</h3>
    <p class="sub">Paste any web game URL to add a tile to Game Mode.</p>
    <form id="addGameForm">
      <div class="field"><label>Game URL</label><input id="gameUrlInput" type="text" placeholder="https://play2048.co/" required></div>
      <div class="field"><label>Title (optional)</label><input id="gameTitleInput" type="text" placeholder="Auto-detect"></div>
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
        <button type="submit" class="btn primary">Add</button>
      </div>
    </form>
  </div>
</div>

<!-- Adblock Sheet -->
<div class="sheet-backdrop" id="adblockSheet">
  <div class="sheet">
    <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:8px;">
      <div>
        <h3>Adblock Shield</h3>
        <p class="sub" id="adblockSub">23 open-source filter lists merged.</p>
      </div>
      <button class="btn primary sm" id="btnAbToggle">ON</button>
    </div>
    <div style="display:flex;gap:8px;flex-wrap:wrap;margin-bottom:10px;">
      <button class="btn primary sm" id="btnSyncAll">↻ Sync All 23 Lists</button>
      <span class="chip green" id="abRuleChip">0 rules</span>
      <span class="chip" id="abBlockedChip">0 blocked</span>
    </div>
    <form id="abRuleForm" style="display:flex;gap:6px;margin-bottom:10px;">
      <input id="abRuleInput" type="text" placeholder="||ads.example.com^" style="flex:1;background:var(--surface);border:1px solid var(--border);border-radius:10px;padding:8px 10px;color:var(--text);font-size:13px;user-select:text;">
      <button class="btn sm" type="submit">Add</button>
    </form>
    <div id="abSourcesList"></div>
  </div>
</div>

<!-- Minimal Menu / Settings Sheet -->
<div class="sheet-backdrop" id="settingsSheet">
  <div class="sheet">
    <h3>Menu</h3>
    <p class="sub" id="menuMeta">Cairn Search v0.3 • Pure OLED</p>
    <div class="quick-actions">
      <button class="btn sm" id="btnNewTab">+ Tab</button>
      <button class="btn sm" id="btnPrivTab">Private</button>
      <button class="btn sm" id="btnTheme">◐ Theme</button>
      <button class="btn sm" id="btnReload">↻ Reload</button>
    </div>
    <div class="row">
      <div><strong>Reasoning Loops</strong><div class="sub">Dory-style elastic refinement (1× fast – 4× deep)</div></div>
      <div style="display:flex;gap:4px;">
        <button class="btn sm" data-loop="1">1×</button>
        <button class="btn sm" data-loop="2">2×</button>
        <button class="btn sm" data-loop="3">3×</button>
        <button class="btn sm" data-loop="4">4×</button>
      </div>
    </div>
    <div class="row">
      <div><strong>Search Engines</strong><div class="sub">Default engine &amp; !bang shortcuts</div></div>
      <button class="btn sm" id="openEnginesFromSettings">Manage</button>
    </div>
    <div class="row">
      <div><strong>One-Hand Align</strong><div class="sub">Bottom dock thumb zone</div></div>
      <div style="display:flex;gap:4px;">
        <button class="btn sm" data-hand="left">L</button>
        <button class="btn sm" data-hand="center">C</button>
        <button class="btn sm" data-hand="right">R</button>
      </div>
    </div>
    <div class="row">
      <div><strong>HTTPS-Only</strong><div class="sub">Upgrade http:// links automatically</div></div>
      <button class="btn sm primary" id="setHttpsBtn">ON</button>
    </div>
    <div class="row">
      <div><strong>Strip Trackers</strong><div class="sub">Remove utm_*, fbclid, gclid</div></div>
      <button class="btn sm primary" id="setStripBtn">ON</button>
    </div>
    <div class="row">
      <div><strong>DNT / GPC</strong><div class="sub">Anti-fingerprint privacy signal</div></div>
      <button class="btn sm primary" id="setFpBtn">ON</button>
    </div>
    <div class="row">
      <div><strong>Index &amp; WAL</strong><div class="sub" id="walReadout">0 docs • WAL 0 B</div></div>
      <button class="btn sm" id="btnCompactWal">Compact</button>
    </div>
    <div class="row">
      <div><strong>Forward / Explain / Fullscreen</strong><div class="sub">Extra controls</div></div>
      <div style="display:flex;gap:4px;">
        <button class="btn sm" id="btnFwd">›</button>
        <button class="btn sm" id="btnExplain">Why</button>
        <button class="btn sm" id="btnFs">⛶</button>
      </div>
    </div>
    <div style="padding:10px 0;border-bottom:1px solid var(--border);">
      <form id="crawlForm" style="display:flex;gap:6px;">
        <input id="crawlUrlInput" type="text" placeholder="Crawl URL (https://...)" style="flex:1;background:var(--surface);border:1px solid var(--border);border-radius:10px;padding:8px 10px;color:var(--text);font-size:13px;user-select:text;">
        <button class="btn sm primary" type="submit">Crawl</button>
      </form>
      <div id="crawlStatus" style="font-size:11px;color:var(--muted);margin-top:4px;"></div>
    </div>
    <div style="display:flex;gap:8px;justify-content:space-between;margin-top:12px;">
      <div style="display:flex;gap:6px;">
        <button class="btn sm danger" id="btnClearData">Clear</button>
        <button class="btn sm danger" id="btnResetLearn">Reset AI</button>
      </div>
      <button class="btn sm" data-close="settingsSheet">Done</button>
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
    search: { documents: 0, total_clicks: 0, mean_reciprocal_rank: 0, wal_bytes: 0, recurrent_loops: 2, recurrent_updates: 0 },
    adblock: { enabled: true, blocked_count: 0, total_rules: 0, sources: [] },
    last_results: null,
    searching_live: false,
    active_category: "All",
    show_explain: false,
    tab_drawer_open: false,
    last_search_ts: 0,
  };

  let suggestTimer = null;
  let toastTimer = null;
  let omniSuggestOpen = false;
  let isTyping = false;
  let lastStageKey = "";
  let lastStageKind = "";
  let lastTabStripKey = "";
  let lastEnginesKey = "";
  let lastAbSourcesKey = "";

  function activeEngine() {
    const list = (app.engines && app.engines.engines) || [];
    const defId = (app.engines && app.engines.default_id) || "cairn";
    return list.find(e => e.id === defId) || { id: "cairn", name: "Cairn", bang: "cairn", is_cairn: true };
  }

  function formatBytes(n) {
    const v = Number(n || 0);
    if (v < 1024) return `${v} B`;
    if (v < 1048576) return `${(v / 1024).toFixed(1)} KB`;
    return `${(v / 1048576).toFixed(2)} MB`;
  }

  function esc(s) {
    return String(s ?? "").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;");
  }

  function showToast(msg, isWarn = false) {
    const el = document.getElementById("safetyToast");
    if (!el || !msg) return;
    el.textContent = msg;
    el.classList.toggle("warn", !!isWarn);
    el.classList.add("open");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove("open"), 3600);
  }

  function setTyping(on) {
    isTyping = !!on;
    document.body.classList.toggle("typing", isTyping);
  }

  function setSuggestOpen(target, open) {
    const box = document.getElementById(target === "hero" ? "heroSuggest" : "omniSuggest");
    if (box) box.classList.toggle("open", !!open);
    if (target === "omni" && omniSuggestOpen !== !!open) {
      omniSuggestOpen = !!open;
      send({ type: "suggest_open", open: omniSuggestOpen });
    }
  }

  function requestSuggest(target, value) {
    clearTimeout(suggestTimer);
    const trimmed = String(value || "").trim();
    if (!trimmed) { setSuggestOpen(target, false); return; }
    suggestTimer = setTimeout(() => {
      if (trimmed.startsWith("!") && !trimmed.includes(" ")) {
        renderSuggest(target, { query: trimmed, instant_answer: null, suggestions: [] });
        return;
      }
      send({ type: "suggest", target, query: trimmed });
    }, 60);
  }

  function renderSuggest(target, payload) {
    const box = document.getElementById(target === "hero" ? "heroSuggest" : "omniSuggest");
    if (!box) return;
    const q = String(payload.query || "").trim();
    const rows = [];
    if (payload.instant_answer) {
      const a = payload.instant_answer;
      rows.push(`<div class="suggest-item" data-pick="${esc(a.result)}"><strong class="si-val">= ${esc(a.result)}</strong><span class="si-meta">${esc(a.kind)}</span></div>`);
    }
    if (q.startsWith("!") && !q.includes(" ")) {
      const kw = q.slice(1).toLowerCase();
      ((app.engines && app.engines.engines) || [])
        .filter(e => !kw || e.bang.startsWith(kw) || e.name.toLowerCase().includes(kw))
        .slice(0, 5)
        .forEach(e => {
          rows.push(`<div class="suggest-item" data-fill="!${esc(e.bang)} "><span class="si-val"><strong>!${esc(e.bang)}</strong> ${esc(e.name)}</span><span class="si-meta">engine</span></div>`);
        });
    } else {
      (payload.suggestions || []).slice(0, 5).forEach(s => {
        rows.push(`<div class="suggest-item" data-pick="${esc(s)}"><span class="si-val">${esc(s)}</span><span class="si-meta">⌕</span></div>`);
      });
    }
    if (!rows.length) { setSuggestOpen(target, false); return; }
    box.innerHTML = rows.join("");
    box.querySelectorAll("[data-pick]").forEach(el => {
      el.onmousedown = (e) => {
        e.preventDefault();
        setSuggestOpen(target, false);
        setTyping(false);
        send({ type: "omnibox", value: el.dataset.pick });
      };
    });
    box.querySelectorAll("[data-fill]").forEach(el => {
      el.onmousedown = (e) => {
        e.preventDefault();
        const input = document.getElementById(target === "hero" ? "heroInput" : "omniInput");
        if (input) { input.value = el.dataset.fill; input.focus(); }
        setSuggestOpen(target, false);
      };
    });
    setSuggestOpen(target, true);
  }

  function currentStageKind() {
    if (app.compact_dock && !app.game_mode) return "web";
    if (app.game_mode) return "gm";
    if (app.last_results) return "res";
    return "home";
  }

  function currentStageKey() {
    const kind = currentStageKind();
    if (kind === "web") return "web";
    if (kind === "gm") {
      const gSig = (app.games || []).map(g => `${g.id}:${g.favorite?1:0}:${g.title}:${g.category}`).join("|");
      return `gm|${app.active_category}|${gSig}`;
    }
    if (kind === "res") {
      const r = app.last_results;
      const hSig = (r.hits || []).map(h => `${h.doc_id}:${h.learned?1:0}`).join(",");
      return `res|${r.query_id}|${r.query}|${hSig}|${app.searching_live?1:0}|${app.show_explain?1:0}|${r.recurrent_loops||2}`;
    }
    const active = app.tabs.find(t => t.active);
    const eng = activeEngine();
    const loops = (app.search && app.search.recurrent_loops) || 2;
    const rec = (app.recent_searches || []).slice(0, 4).join("|");
    return `home|${active?active.id:0}|${active&&active.is_private?1:0}|${eng.id}|${loops}|${rec}`;
  }

  window.__CAIRN_UPDATE__ = (state) => {
    const prevResults = app.last_results;
    const prevLive = app.searching_live;
    app = Object.assign(app, state);
    if (state.last_results === undefined) app.last_results = prevResults;
    if (state.searching_live === undefined) app.searching_live = prevLive;
    applyChrome();
    if (currentStageKey() !== lastStageKey) {
      render();
    }
  };

  window.__CAIRN_SEARCH_RESULTS__ = (res) => {
    app.last_results = res;
    app.searching_live = !!res.searching_live;
    app.last_search_ts = performance.now();
    app.game_mode = false;
    setSuggestOpen("omni", false);
    setSuggestOpen("hero", false);
    setTyping(false);
    applyChrome();
    lastStageKey = "";
    render();
  };

  window.__CAIRN_SUGGEST__ = (payload) => {
    if (payload) renderSuggest(payload.target === "hero" ? "hero" : "omni", payload);
  };

  window.__CAIRN_SAFETY_WARN__ = (msg) => showToast(msg, true);
  window.__CAIRN_STATUS__ = (msg) => {
    const el = document.getElementById("crawlStatus");
    if (el) el.textContent = msg;
    const ab = document.getElementById("adblockSub");
    if (ab && msg.toLowerCase().includes("filter")) ab.textContent = msg;
    showToast(msg, /error|could not|blocked/i.test(msg));
  };

  function applyChrome() {
    document.documentElement.setAttribute("data-theme", app.theme);
    document.documentElement.setAttribute("data-hand", app.hand_mode);
    document.documentElement.setAttribute("data-motion", app.smooth_120fps ? "120" : "off");
    const isHome = !app.compact_dock && !app.game_mode && !app.last_results;
    document.body.classList.toggle("is-home", isHome);
    document.body.classList.toggle("compact-dock", !!app.compact_dock && !app.game_mode);
    document.body.classList.toggle("fs-mode", !!app.fullscreen);

    const active = app.tabs.find(t => t.active);
    const eng = activeEngine();
    document.getElementById("tabCount").textContent = app.tabs.length;
    document.getElementById("blockedBadge").textContent = app.adblock.blocked_count || 0;
    document.getElementById("btnBack").disabled = !(active && active.can_back) && !app.last_results && !app.game_mode;
    document.getElementById("btnGames").classList.toggle("active", !!app.game_mode);

    const pill = document.getElementById("enginePill");
    if (pill) pill.textContent = eng.is_cairn ? "Cairn" : `!${eng.bang}`;
    const omniIn = document.getElementById("omniInput");
    if (document.activeElement !== omniIn && active) {
      omniIn.value = active.is_internal ? (app.last_results ? app.last_results.query : "") : active.url;
    }

    const strip = document.getElementById("tabStrip");
    strip.classList.toggle("open", !!app.tab_drawer_open);
    const stripKey = app.tabs.map(t => `${t.id}|${t.active?1:0}|${t.is_private?1:0}|${t.is_game?1:0}|${t.title||""}`).join("\n");
    if (stripKey !== lastTabStripKey) {
      lastTabStripKey = stripKey;
      const stripScroll = strip.scrollLeft;
      strip.innerHTML = app.tabs.map(t => `
        <div class="tab-pill ${t.active ? "active" : ""} ${t.is_private ? "private" : ""}" data-switch="${t.id}">
          <span>${t.is_game ? "🎮" : (t.is_private ? "🕶" : "◌")}</span>
          <span class="t-title">${esc(t.title || "New Tab")}</span>
          <span data-close-tab="${t.id}" style="opacity:0.65;">×</span>
        </div>
      `).join("") + `<button class="tab-pill" id="stripNewTab">+ Tab</button>`;
      strip.querySelectorAll("[data-switch]").forEach(el => {
        el.onclick = (e) => {
          if (e.target.dataset.closeTab) return;
          send({ type: "switch_tab", id: Number(el.dataset.switch) });
        };
      });
      strip.querySelectorAll("[data-close-tab]").forEach(el => {
        el.onclick = (e) => { e.stopPropagation(); send({ type: "close_tab", id: Number(el.dataset.closeTab) }); };
      });
      const snt = document.getElementById("stripNewTab");
      if (snt) snt.onclick = () => send({ type: "new_tab" });
      strip.scrollLeft = stripScroll;
    }

    // Engines sheet
    const engList = document.getElementById("enginesList");
    if (engList && app.engines && app.engines.engines) {
      const engKey = app.engines.engines.map(e => `${e.id}|${e.is_default?1:0}|${e.bang}|${e.name}`).join("\n");
      if (engKey !== lastEnginesKey) {
        lastEnginesKey = engKey;
        const prevScroll = engList.scrollTop;
        engList.innerHTML = app.engines.engines.map(e => `
          <div class="row">
            <div style="min-width:0;">
              <strong>${esc(e.name)}</strong> <span class="badge">!${esc(e.bang)}</span>
              <div class="sub">${e.is_cairn ? "Local + Live AI Search" : esc(e.url_template)}</div>
            </div>
            <div style="display:flex;gap:4px;">
              <button class="btn sm ${e.is_default ? "primary" : ""}" data-use-eng="${esc(e.id)}">${e.is_default ? "On" : "Use"}</button>
              ${e.builtin ? "" : `<button class="btn sm danger" data-rm-eng="${esc(e.id)}">×</button>`}
            </div>
          </div>
        `).join("");
        engList.querySelectorAll("[data-use-eng]").forEach(b => b.onclick = () => send({ type: "set_search_engine", id: b.dataset.useEng }));
        engList.querySelectorAll("[data-rm-eng]").forEach(b => b.onclick = () => send({ type: "remove_search_engine", id: b.dataset.rmEng }));
        engList.scrollTop = prevScroll;
      }
    }

    // Adblock sheet
    const abBtn = document.getElementById("btnAbToggle");
    if (abBtn) { abBtn.textContent = app.adblock.enabled ? "ON" : "OFF"; abBtn.classList.toggle("primary", !!app.adblock.enabled); }
    document.getElementById("abRuleChip").textContent = `${(app.adblock.total_rules || 0).toLocaleString()} rules`;
    document.getElementById("abBlockedChip").textContent = `${app.adblock.blocked_count || 0} blocked`;
    const listEl = document.getElementById("abSourcesList");
    if (listEl && app.adblock.sources) {
      const abKey = app.adblock.sources.map(s => `${s.id}|${s.enabled?1:0}|${s.rules_loaded||0}|${s.last_status}`).join("\n");
      if (abKey !== lastAbSourcesKey) {
        lastAbSourcesKey = abKey;
        const prevScroll = listEl.scrollTop;
        listEl.innerHTML = app.adblock.sources.map(s => `
          <div class="row">
            <div style="min-width:0;"><strong>${esc(s.name)}</strong><div class="sub">${esc(s.last_status)}</div></div>
            <button class="btn sm ${s.enabled ? "primary" : ""}" data-toggle-src="${esc(s.id)}">${s.enabled ? "On" : "Off"}</button>
          </div>
        `).join("");
        listEl.querySelectorAll("[data-toggle-src]").forEach(b => b.onclick = () => send({ type: "adblock_toggle_source", id: b.dataset.toggleSrc }));
        listEl.scrollTop = prevScroll;
      }
    }

    // Settings readouts
    const syncT = (id, on) => { const b = document.getElementById(id); if (b) { b.textContent = on ? "ON" : "OFF"; b.classList.toggle("primary", !!on); } };
    syncT("setHttpsBtn", app.https_only);
    syncT("setStripBtn", app.strip_tracking);
    syncT("setFpBtn", app.anti_fingerprint);
    const loops = (app.search && app.search.recurrent_loops) || 2;
    document.querySelectorAll("[data-loop]").forEach(b => b.classList.toggle("primary", Number(b.dataset.loop) === loops));
    const docs = (app.search && app.search.documents) || 0;
    const wal = (app.search && app.search.wal_bytes) || 0;
    const ups = (app.search && app.search.recurrent_updates) || 0;
    document.getElementById("walReadout").textContent = `${docs} docs • WAL ${formatBytes(wal)} • ${ups} learns`;
    document.getElementById("menuMeta").textContent = `Cairn v0.3.1 • ${loops}× loops • ${(app.adblock.total_rules || 0).toLocaleString()} rules`;
  }

  function render() {
    const kind = currentStageKind();
    if (kind === "web") {
      lastStageKind = kind;
      lastStageKey = "web";
      return;
    }
    const stage = document.getElementById("stage");
    const sameKind = kind === lastStageKind;
    const prevScroll = sameKind ? stage.scrollTop : 0;
    if (kind === "gm") {
      renderGameMode(stage);
    } else if (kind === "res") {
      renderSearchResults(stage, app.last_results);
    } else {
      if (document.activeElement && document.activeElement.id === "heroInput") return;
      renderHome(stage);
    }
    lastStageKind = kind;
    lastStageKey = currentStageKey();
    if (sameKind) stage.scrollTop = prevScroll;
  }

  function renderHome(stage) {
    const eng = activeEngine();
    const active = app.tabs.find(t => t.active);
    const isPriv = active && active.is_private;
    const loops = (app.search && app.search.recurrent_loops) || 2;
    stage.innerHTML = `
      <div class="topbar">
        <div class="wordmark"><span class="dot ${isPriv ? "priv" : ""}"></span>${isPriv ? "PRIVATE" : "CAIRN"}</div>
        <button class="subtle-pill" id="homeLoopPill">${loops}× AI</button>
      </div>
      <div class="home-wrap">
        <div class="home-title">${isPriv ? "Private" : "Cairn"}</div>
        <div class="search-wrap">
          <form class="search-bar" id="heroForm">
            <button type="button" class="eng-btn" id="heroEngPill">${eng.is_cairn ? "Cairn" : "!" + esc(eng.bang)}</button>
            <input id="heroInput" type="search" enterkeyhint="search" placeholder="Search anything or enter URL" autocomplete="off" spellcheck="false">
            <button class="go-btn" type="submit">→</button>
          </form>
          <div class="suggest-box down" id="heroSuggest"></div>
        </div>
        ${(app.recent_searches || []).length ? `
          <div class="recent-row">
            ${(app.recent_searches || []).slice(0, 4).map(q => `<button class="chip" data-q="${esc(q)}">${esc(q)}</button>`).join("")}
          </div>
        ` : ""}
      </div>
    `;
    const heroIn = document.getElementById("heroInput");
    heroIn.onfocus = () => {
      setTyping(true);
      setTimeout(() => heroIn.scrollIntoView({ behavior: "smooth", block: "center" }), 120);
    };
    heroIn.oninput = (e) => requestSuggest("hero", e.target.value);
    heroIn.onblur = () => setTimeout(() => { setSuggestOpen("hero", false); setTyping(false); }, 150);
    document.getElementById("heroEngPill").onclick = () => openSheet("enginesSheet");
    document.getElementById("homeLoopPill").onclick = () => openSheet("settingsSheet");
    document.getElementById("heroForm").onsubmit = (e) => {
      e.preventDefault();
      const v = heroIn.value.trim();
      if (!v) return;
      heroIn.blur();
      setSuggestOpen("hero", false);
      setTyping(false);
      send({ type: "omnibox", value: v });
    };
    stage.querySelectorAll("[data-q]").forEach(el => el.onclick = () => send({ type: "omnibox", value: el.dataset.q }));
  }

  function renderSearchResults(stage, res) {
    const hits = res.hits || [];
    const ans = res.instant_answer;
    stage.innerHTML = `
      <div class="topbar">
        <div class="wordmark" id="backHome"><span class="dot"></span>CAIRN</div>
        <button class="subtle-pill" id="toggleLoops">${res.recurrent_loops || 2}× AI</button>
      </div>
      <div class="results-wrap">
        ${app.searching_live ? `<div class="live-bar"><span class="pulse"></span>Searching live web &amp; learning…</div>` : ""}
        ${ans ? `
          <div class="instant-card">
            <div><div class="instant-expr">${esc(ans.expression)}</div><div class="instant-val">${esc(ans.result)}</div></div>
            <button class="btn sm" id="copyInstant">Copy</button>
          </div>
        ` : ""}
        ${(res.spell_suggestions || []).length ? `<div class="chip-row"><span style="font-size:12px;color:var(--muted);padding:5px 0;">Did you mean:</span>${res.spell_suggestions.map(s => `<button class="chip" data-q="${esc(s.suggestion)}">${esc(s.suggestion)}</button>`).join("")}</div>` : ""}
        ${(res.expanded_terms || []).length ? `<div class="chip-row">${res.expanded_terms.map(t => `<span class="chip">+${esc(t.term)}</span>`).join("")}</div>` : ""}
        ${hits.length === 0 && !ans && !app.searching_live ? `
          <div class="hit" style="cursor:default;">
            <div class="hit-title">No results found</div>
            <div class="hit-snip">Check your connection or try <button class="chip" data-q="!ddg ${esc(res.query)}">!ddg ${esc(res.query)}</button></div>
          </div>
        ` : ""}
        ${hits.map(h => `
          <div class="hit" data-open-url="${esc(h.url)}" data-doc-id="${h.doc_id}" data-qid="${res.query_id}">
            <div class="hit-meta">
              <span>${esc(shortHost(h.url))}</span>
              ${h.learned ? `<span class="learned-tag">• Learned</span>` : ""}
            </div>
            <div class="hit-title">${esc(h.title)}</div>
            <div class="hit-snip">${esc(h.snippet)}</div>
            <div class="hit-foot">
              <span style="font-size:11px;color:var(--muted);">${app.show_explain ? `score ${Number(h.score).toFixed(2)} • Δ${Number(h.recurrent_delta || 0).toFixed(2)}` : ""}</span>
              <div style="display:flex;gap:6px;">
                <button class="rate-btn" data-rate="1" data-doc="${h.doc_id}" data-qid="${res.query_id}">👍</button>
                <button class="rate-btn" data-rate="-1" data-doc="${h.doc_id}" data-qid="${res.query_id}">👎</button>
              </div>
            </div>
          </div>
        `).join("")}
        ${(res.related_queries || []).length ? `<div class="chip-row" style="margin-top:12px;">${res.related_queries.map(rq => `<button class="chip" data-q="${esc(rq)}">${esc(rq)}</button>`).join("")}</div>` : ""}
      </div>
    `;
    const cp = document.getElementById("copyInstant");
    if (cp && ans) cp.onclick = () => { if (navigator.clipboard) navigator.clipboard.writeText(ans.result).catch(() => {}); showToast(`Copied ${ans.result}`); };
    document.getElementById("backHome").onclick = () => { app.last_results = null; app.searching_live = false; applyChrome(); render(); };
    document.getElementById("toggleLoops").onclick = () => openSheet("settingsSheet");
    stage.querySelectorAll("[data-q]").forEach(el => el.onclick = () => send({ type: "omnibox", value: el.dataset.q }));
    stage.querySelectorAll("[data-open-url]").forEach(card => {
      card.onclick = (e) => {
        if (e.target.dataset.rate) return;
        const dwell = Math.max(5, Math.min(180, (performance.now() - app.last_search_ts) / 1000));
        send({ type: "search_click", query_id: Number(card.dataset.qid), doc_id: Number(card.dataset.docId), url: card.dataset.openUrl, dwell_secs: dwell });
      };
    });
    stage.querySelectorAll("[data-rate]").forEach(btn => {
      btn.onclick = (e) => {
        e.stopPropagation();
        send({ type: "search_rate", query_id: Number(btn.dataset.qid), doc_id: Number(btn.dataset.doc), rating: Number(btn.dataset.rate) });
        showToast(Number(btn.dataset.rate) > 0 ? "Learned: boosted" : "Learned: lowered");
      };
    });
  }

  function shortHost(u) {
    try { return new URL(u).hostname.replace(/^www\./, ""); } catch (_) { return u; }
  }

  function renderGameMode(stage) {
    const games = app.games || [];
    const cats = ["All", "Favorites", "Puzzle", "Strategy", "Action", "Arcade", "Sim", "Custom"];
    const list = games.filter(g => {
      if (app.active_category === "Favorites") return g.favorite;
      if (app.active_category !== "All") return g.category === app.active_category;
      return true;
    });
    stage.innerHTML = `
      <div class="gm-head">
        <div class="gm-title">Games</div>
        <div style="display:flex;gap:6px;">
          <button class="btn sm primary" id="gmAddBtn">+ Add</button>
          <button class="btn sm" id="gmExitBtn">Done</button>
        </div>
      </div>
      <div class="chip-row" style="max-width:960px;margin:0 auto 12px;overflow-x:auto;flex-wrap:nowrap;">
        ${cats.map(c => `<button class="chip ${app.active_category === c ? "active" : ""}" data-cat="${c}" style="flex-shrink:0;">${c}</button>`).join("")}
      </div>
      <div class="gm-grid">
        ${list.map(g => `
          <div class="game-tile" data-tile-play="${g.id}">
            <div class="tile-cover" style="background:linear-gradient(145deg, ${g.accent_primary}, ${g.accent_secondary});">
              ${esc(g.monogram)}
              <button class="tile-act rm" data-rm-game="${g.id}">×</button>
              <button class="tile-act fav ${g.favorite ? "on" : ""}" data-fav="${g.id}">★</button>
            </div>
            <div class="tile-body">
              <div class="tile-name">${esc(g.title)}</div>
              <div class="tile-cat">${esc(g.category)}</div>
            </div>
          </div>
        `).join("")}
        <div class="game-tile tile-add" id="gmAddTile"><span style="font-size:28px;">+</span><span>Add Game URL</span></div>
      </div>
    `;
    document.getElementById("gmAddBtn").onclick = () => openSheet("addGameSheet");
    document.getElementById("gmAddTile").onclick = () => openSheet("addGameSheet");
    document.getElementById("gmExitBtn").onclick = () => send({ type: "toggle_game_mode", open: false });
    stage.querySelectorAll("[data-cat]").forEach(el => el.onclick = () => {
      app.active_category = el.dataset.cat;
      renderGameMode(stage);
      lastStageKind = "gm";
      lastStageKey = currentStageKey();
    });
    stage.querySelectorAll("[data-tile-play]").forEach(el => {
      el.onclick = (e) => {
        if (e.target.dataset.fav || e.target.dataset.rmGame) return;
        send({ type: "launch_game", id: Number(el.dataset.tilePlay), fullscreen: true });
      };
    });
    stage.querySelectorAll("[data-fav]").forEach(btn => {
      btn.onclick = (e) => { e.stopPropagation(); send({ type: "toggle_game_fav", id: Number(btn.dataset.fav) }); };
    });
    stage.querySelectorAll("[data-rm-game]").forEach(btn => {
      btn.onclick = (e) => { e.stopPropagation(); send({ type: "remove_game", id: Number(btn.dataset.rmGame) }); };
    });
  }

  function closeAllSheets() {
    document.querySelectorAll(".sheet-backdrop").forEach(s => s.classList.remove("open"));
    send({ type: "sheet_open", open: false });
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
  document.querySelectorAll(".sheet-backdrop").forEach(bd => bd.onclick = (e) => { if (e.target === bd) closeSheet(bd.id); });

  const omniIn = document.getElementById("omniInput");
  omniIn.onfocus = () => setTyping(true);
  omniIn.oninput = (e) => requestSuggest("omni", e.target.value);
  omniIn.onblur = () => setTimeout(() => { setSuggestOpen("omni", false); setTyping(false); }, 150);
  document.getElementById("omniForm").onsubmit = (e) => {
    e.preventDefault();
    const v = omniIn.value.trim();
    if (!v) return;
    omniIn.blur();
    setSuggestOpen("omni", false);
    setTyping(false);
    send({ type: "omnibox", value: v });
  };
  document.getElementById("enginePill").onclick = () => openSheet("enginesSheet");
  document.getElementById("openEnginesFromSettings").onclick = () => openSheet("enginesSheet");

  document.getElementById("btnBack").onclick = () => {
    if (app.game_mode) { send({ type: "toggle_game_mode", open: false }); return; }
    if (app.compact_dock) { send({ type: "go_back" }); return; }
    if (app.last_results) { app.last_results = null; app.searching_live = false; applyChrome(); render(); return; }
    send({ type: "go_back" });
  };
  document.getElementById("btnTabs").onclick = () => {
    app.tab_drawer_open = !app.tab_drawer_open;
    applyChrome();
    send({ type: "tab_drawer", open: app.tab_drawer_open });
  };
  document.getElementById("btnGames").onclick = () => {
    closeAllSheets();
    setSuggestOpen("omni", false);
    setSuggestOpen("hero", false);
    app.tab_drawer_open = false;
    app.active_category = "All";
    const openNext = !app.game_mode;
    send({ type: "tab_drawer", open: false });
    send({ type: "toggle_game_mode", open: openNext });
  };
  document.getElementById("btnAdblock").onclick = () => openSheet("adblockSheet");
  document.getElementById("btnSettings").onclick = () => openSheet("settingsSheet");
  document.getElementById("btnNewTab").onclick = () => { closeAllSheets(); send({ type: "new_tab" }); };
  document.getElementById("btnPrivTab").onclick = () => { closeAllSheets(); send({ type: "new_private_tab" }); };
  document.getElementById("btnTheme").onclick = () => send({ type: "toggle_theme" });
  document.getElementById("btnReload").onclick = () => { closeAllSheets(); send({ type: "reload" }); };
  document.getElementById("btnFwd").onclick = () => { closeAllSheets(); send({ type: "go_forward" }); };
  document.getElementById("btnExplain").onclick = () => { app.show_explain = !app.show_explain; closeAllSheets(); render(); };
  document.getElementById("btnFs").onclick = () => { closeAllSheets(); send({ type: "toggle_fullscreen" }); };
  document.getElementById("btnExitFs").onclick = () => send({ type: "set_fullscreen", value: false });
  document.getElementById("setHttpsBtn").onclick = () => send({ type: "toggle_https_only" });
  document.getElementById("setStripBtn").onclick = () => send({ type: "toggle_strip_tracking" });
  document.getElementById("setFpBtn").onclick = () => send({ type: "toggle_anti_fingerprint" });
  document.getElementById("btnCompactWal").onclick = () => send({ type: "compact_wal" });
  document.getElementById("btnClearData").onclick = () => send({ type: "clear_data" });
  document.getElementById("btnResetLearn").onclick = () => send({ type: "reset_learning" });
  document.querySelectorAll("[data-hand]").forEach(b => b.onclick = () => send({ type: "set_hand", mode: b.dataset.hand }));
  document.querySelectorAll("[data-loop]").forEach(b => b.onclick = () => send({ type: "set_loops", loops: Number(b.dataset.loop) }));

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
    document.getElementById("crawlStatus").textContent = "Crawling…";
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
