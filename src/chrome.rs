//! 100% pure-Rust generated minimal UI shell for Cairn Browser (`cairn://shell`).
//!
//! Pure OLED dark (`#000000`) & pure light (`#FFFFFF`), calm uncluttered layout,
//! crisp monochrome vector icons (no emojis), translucent hairline surfaces,
//! segmented controls, drag-handle sheets, single-screen IME-safe search bar,
//! slim 5-button one-handed thumb dock, Dory-2.0-style Elastic Loop dial (`1x`–`4x`),
//! live keyword search with UpsertDoc WAL + full BPTT learning, instant answers,
//! multi-engine `!bangs`, unified 23-source adblock hub, and instant Steam-like
//! Game Mode showing every game in one tap.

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
    --surface: #0d0d0f;
    --surface-2: #17171a;
    --surface-3: #222227;
    --border: rgba(255, 255, 255, 0.10);
    --border-strong: rgba(255, 255, 255, 0.24);
    --halo: rgba(255, 255, 255, 0.11);
    --text: #f5f5f7;
    --text-soft: #c7c7cc;
    --muted: #8b8b93;
    --accent: #ffffff;
    --accent-fg: #000000;
    --shield: #34d399;
    --shield-bg: rgba(52, 211, 153, 0.12);
    --danger: #f87171;
    --danger-bg: rgba(248, 113, 113, 0.12);
    --star: #fbbf24;
    --backdrop: rgba(0, 0, 0, 0.68);
    --spring: cubic-bezier(0.22, 1.14, 0.36, 1);
    --ease: cubic-bezier(0.22, 1, 0.36, 1);
    --dur: 210ms;
    --radius-lg: 24px;
    --radius-md: 16px;
    --radius-sm: 12px;
  }
  [data-theme="light"] {
    --bg: #ffffff;
    --surface: #f5f5f7;
    --surface-2: #ececf0;
    --surface-3: #e1e1e6;
    --border: rgba(0, 0, 0, 0.085);
    --border-strong: rgba(0, 0, 0, 0.24);
    --halo: rgba(0, 0, 0, 0.075);
    --text: #0a0a0b;
    --text-soft: #3a3a40;
    --muted: #6c6c75;
    --accent: #0a0a0b;
    --accent-fg: #ffffff;
    --shield: #059669;
    --shield-bg: rgba(5, 150, 105, 0.10);
    --danger: #dc2626;
    --danger-bg: rgba(220, 38, 38, 0.09);
    --star: #d97706;
    --backdrop: rgba(15, 15, 18, 0.36);
  }
  [data-motion="off"] { --dur: 0ms; }
  @media (prefers-reduced-motion: reduce) {
    :root { --dur: 0ms; }
    .pulse, .live-progress::after { animation: none !important; }
  }

  * { box-sizing: border-box; margin: 0; padding: 0; -webkit-tap-highlight-color: transparent; }
  html, body {
    width: 100%; height: 100%;
    background: var(--bg); color: var(--text);
    font-family: -apple-system, BlinkMacSystemFont, "Inter", "SF Pro Text", "Segoe UI", system-ui, sans-serif;
    -webkit-font-smoothing: antialiased;
    overflow: hidden;
    transition: background var(--dur) var(--ease), color var(--dur) var(--ease);
    user-select: none;
  }
  body.compact-dock,
  html.fs-mode,
  body.fs-mode { background: transparent !important; }
  button, input, select { font-family: inherit; }
  svg.ico {
    width: 18px; height: 18px; flex-shrink: 0;
    fill: none; stroke: currentColor; stroke-width: 1.75;
    stroke-linecap: round; stroke-linejoin: round;
  }
  svg.ico.sm { width: 14px; height: 14px; }
  svg.ico.xs { width: 12px; height: 12px; }
  svg.ico.filled { fill: currentColor; stroke: none; }

  .shell {
    position: fixed; inset: 0;
    display: flex; flex-direction: column; justify-content: flex-end;
    pointer-events: none;
  }
  .stage {
    flex: 1; width: 100%; overflow-y: auto; overflow-x: hidden;
    padding: max(14px, env(safe-area-inset-top)) 18px 24px;
    background: var(--bg); pointer-events: auto;
    overscroll-behavior-y: contain;
    transition: opacity var(--dur) var(--ease), background var(--dur) var(--ease);
  }
  body.compact-dock .stage,
  body.fs-mode .stage { display: none; pointer-events: none; }

  /* Minimal Header */
  .topbar {
    max-width: 780px; margin: 0 auto 14px;
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
  }
  .wordmark {
    font-size: 11px; font-weight: 700; letter-spacing: 0.22em; text-transform: uppercase;
    display: inline-flex; align-items: center; gap: 8px; cursor: pointer;
    color: var(--text); padding: 4px 0;
  }
  .dot {
    width: 7px; height: 7px; border-radius: 50%; background: var(--text);
    box-shadow: 0 0 0 3px var(--halo);
  }
  .dot.priv { background: var(--shield); box-shadow: 0 0 0 3px var(--shield-bg); }
  .status-pill {
    font-size: 11px; color: var(--muted); border: 1px solid var(--border);
    border-radius: 999px; padding: 5px 11px; background: var(--surface);
    cursor: pointer; font-weight: 600; display: inline-flex; align-items: center; gap: 6px;
    font-variant-numeric: tabular-nums;
    transition: border-color 140ms var(--ease), color 140ms var(--ease), transform 140ms var(--spring);
  }
  .status-pill:active { transform: scale(0.96); border-color: var(--border-strong); color: var(--text); }
  .status-pill .mini-dot { width: 6px; height: 6px; border-radius: 50%; background: var(--shield); }

  /* Calm Flagship Home */
  .home-wrap {
    max-width: 560px; min-height: 60vh; margin: 0 auto;
    display: flex; flex-direction: column; justify-content: center; gap: 22px;
    transition: min-height var(--dur) var(--ease), padding var(--dur) var(--ease), gap var(--dur) var(--ease);
  }
  body.typing .home-wrap {
    min-height: 0; justify-content: flex-start; padding-top: 2px; gap: 10px;
  }
  .home-brand { text-align: center; display: flex; flex-direction: column; align-items: center; gap: 6px; }
  .home-title {
    font-size: clamp(38px, 10vw, 54px); font-weight: 800; letter-spacing: -0.045em; line-height: 1;
    transition: font-size var(--dur) var(--ease), opacity var(--dur) var(--ease);
  }
  .home-sub {
    font-size: 12px; color: var(--muted); letter-spacing: 0.01em;
    transition: opacity 140ms var(--ease);
  }
  body.typing .home-title { font-size: 20px; }
  body.typing .home-sub { display: none; }

  .search-wrap { position: relative; width: 100%; }
  .search-bar {
    display: flex; align-items: center; gap: 8px;
    background: var(--surface); border: 1px solid var(--border);
    border-radius: 999px; padding: 6px 7px 6px 8px; height: 54px;
    box-shadow: 0 1px 0 rgba(255,255,255,0.04) inset;
    transition: border-color 160ms var(--ease), box-shadow 180ms var(--ease), background 160ms var(--ease);
  }
  .search-bar:focus-within {
    border-color: var(--border-strong);
    box-shadow: 0 0 0 4px var(--halo);
  }
  .search-bar input {
    flex: 1; min-width: 0; border: none; outline: none; background: transparent;
    color: var(--text); font-size: 16px; user-select: text; padding: 0 4px;
  }
  .search-bar input::placeholder { color: var(--muted); }
  .eng-btn {
    flex-shrink: 0; border: 1px solid var(--border); background: var(--surface-2); color: var(--text);
    border-radius: 999px; padding: 6px 11px; font-size: 11px; font-weight: 700;
    cursor: pointer; white-space: nowrap; letter-spacing: 0.01em;
    transition: background 140ms, border-color 140ms, transform 140ms var(--spring);
  }
  .eng-btn:active { transform: scale(0.95); background: var(--surface-3); }
  .go-btn {
    flex-shrink: 0; width: 40px; height: 40px; border-radius: 999px;
    border: none; background: var(--accent); color: var(--accent-fg);
    cursor: pointer; display: inline-flex; align-items: center; justify-content: center;
    transition: transform 140ms var(--spring), opacity 140ms;
  }
  .go-btn:active { transform: scale(0.92); opacity: 0.9; }

  .recent-row {
    display: flex; flex-wrap: wrap; gap: 7px; justify-content: center;
  }
  body.typing .recent-row { display: none; }

  /* Suggestions */
  .suggest-box {
    display: none; flex-direction: column; gap: 2px;
    background: var(--surface); border: 1px solid var(--border);
    border-radius: 18px; padding: 6px; max-height: 224px; overflow-y: auto; z-index: 30;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.35);
  }
  [data-theme="light"] .suggest-box { box-shadow: 0 10px 28px rgba(0, 0, 0, 0.10); }
  .suggest-box.open { display: flex; }
  .suggest-box.down { margin-top: 8px; }
  .suggest-item {
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
    padding: 10px 12px; border-radius: 12px; cursor: pointer; font-size: 14px;
    color: var(--text-soft); transition: background 110ms;
  }
  .suggest-item:hover, .suggest-item:active { background: var(--surface-2); color: var(--text); }
  .si-val { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .si-meta { font-size: 11px; color: var(--muted); flex-shrink: 0; display: inline-flex; align-items: center; gap: 4px; }

  /* Editorial Search Results */
  .results-wrap { max-width: 720px; margin: 0 auto; padding-bottom: 18px; }
  .live-progress {
    position: relative; height: 2px; background: var(--surface-2);
    border-radius: 999px; overflow: hidden; margin-bottom: 10px;
  }
  .live-progress::after {
    content: ""; position: absolute; inset: 0 auto 0 0; width: 38%;
    background: var(--shield); border-radius: 999px;
    animation: slide-progress 1.15s infinite ease-in-out;
  }
  @keyframes slide-progress {
    0% { transform: translate3d(-110%, 0, 0); }
    100% { transform: translate3d(290%, 0, 0); }
  }
  .live-bar {
    font-size: 12px; color: var(--muted); padding: 0 0 12px;
    display: flex; align-items: center; gap: 8px; font-weight: 500;
  }
  .pulse {
    width: 6px; height: 6px; border-radius: 50%; background: var(--shield);
    animation: pulse 1.1s infinite ease-in-out;
  }
  @keyframes pulse { 0%,100% { opacity: 0.3; } 50% { opacity: 1; } }

  .instant-card {
    background: var(--surface); border: 1px solid var(--border);
    border-radius: 20px; padding: 16px 18px; margin-bottom: 16px;
    display: flex; align-items: center; justify-content: space-between; gap: 14px;
  }
  .instant-expr { font-size: 12px; color: var(--muted); margin-bottom: 2px; }
  .instant-val { font-size: 28px; font-weight: 800; letter-spacing: -0.025em; font-variant-numeric: tabular-nums; }

  .hit {
    padding: 15px 12px; margin: 0 -12px; border-radius: 16px;
    border-bottom: 1px solid var(--border); cursor: pointer;
    transition: background 140ms var(--ease);
  }
  .hit:last-of-type { border-bottom: none; }
  .hit:hover { background: var(--surface); }
  .hit:active { background: var(--surface-2); }
  .hit-meta {
    font-size: 12px; color: var(--muted); margin-bottom: 5px;
    display: flex; align-items: center; gap: 8px;
  }
  .site-ico {
    width: 20px; height: 20px; border-radius: 6px;
    background: var(--surface-2); border: 1px solid var(--border);
    color: var(--text); font-size: 10px; font-weight: 800;
    display: inline-flex; align-items: center; justify-content: center; flex-shrink: 0;
    text-transform: uppercase;
  }
  .learned-pill {
    display: inline-flex; align-items: center; gap: 4px;
    font-size: 10px; font-weight: 700; color: var(--shield);
    background: var(--shield-bg); border-radius: 999px; padding: 2px 7px;
    letter-spacing: 0.02em; text-transform: uppercase;
  }
  .hit-title { font-size: 17px; font-weight: 700; margin-bottom: 5px; line-height: 1.28; letter-spacing: -0.01em; }
  .hit-snip { font-size: 13.5px; color: var(--muted); line-height: 1.5; }
  .hit-foot {
    display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-top: 9px;
  }
  .explain-line {
    font-family: ui-monospace, "SF Mono", monospace; font-size: 11px; color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .rate-group { display: flex; gap: 6px; }
  .rate-btn {
    border: 1px solid var(--border); background: transparent; color: var(--muted);
    border-radius: 999px; width: 32px; height: 28px; cursor: pointer;
    display: inline-flex; align-items: center; justify-content: center;
    transition: background 120ms, color 120ms, border-color 120ms, transform 120ms var(--spring);
  }
  .rate-btn:hover { color: var(--text); border-color: var(--border-strong); }
  .rate-btn:active { background: var(--surface-2); transform: scale(0.92); }

  .chip-row { display: flex; flex-wrap: wrap; gap: 6px; margin: 6px 0 12px; }
  .chip {
    background: var(--surface); border: 1px solid var(--border); color: var(--text-soft);
    border-radius: 999px; padding: 6px 12px; font-size: 12px; font-weight: 500;
    cursor: pointer; display: inline-flex; align-items: center; gap: 5px;
    transition: background 120ms, border-color 120ms, color 120ms, transform 120ms var(--spring);
  }
  .chip:active { transform: scale(0.96); }
  .chip.active { background: var(--accent); color: var(--accent-fg); border-color: var(--accent); font-weight: 600; }
  .chip.green { color: var(--shield); background: var(--shield-bg); border-color: transparent; }

  /* Steam-Inspired Game Mode */
  .gm-head {
    max-width: 960px; margin: 0 auto 12px;
    display: flex; align-items: center; justify-content: space-between; gap: 8px;
  }
  .gm-title-wrap { display: flex; align-items: baseline; gap: 8px; }
  .gm-title { font-size: 24px; font-weight: 800; letter-spacing: -0.035em; }
  .gm-count { font-size: 12px; color: var(--muted); font-variant-numeric: tabular-nums; font-weight: 600; }
  .gm-cats {
    max-width: 960px; margin: 0 auto 14px; display: flex; gap: 6px;
    overflow-x: auto; flex-wrap: nowrap; padding-bottom: 2px;
    scroll-snap-type: x proximity; scrollbar-width: none;
  }
  .gm-cats::-webkit-scrollbar { display: none; }
  .gm-cats .chip { flex-shrink: 0; scroll-snap-align: start; }
  .gm-grid {
    max-width: 960px; margin: 0 auto;
    display: grid; grid-template-columns: repeat(auto-fill, minmax(156px, 1fr)); gap: 12px;
    padding-bottom: 20px;
  }
  @media (max-width: 520px) {
    .gm-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
  }
  .game-tile {
    background: var(--surface); border: 1px solid var(--border); border-radius: 18px;
    overflow: hidden; cursor: pointer; display: flex; flex-direction: column;
    transition: transform 180ms var(--spring), border-color 140ms var(--ease);
  }
  .game-tile:hover { border-color: var(--border-strong); }
  .game-tile:active { transform: scale(0.96); border-color: var(--text); }
  .tile-cover {
    aspect-ratio: 4 / 3; display: flex; align-items: center; justify-content: center;
    font-size: 34px; font-weight: 900; letter-spacing: -0.03em; color: #fff;
    position: relative;
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.22);
  }
  .tile-cover::after {
    content: ""; position: absolute; inset: auto 0 0 0; height: 42%;
    background: linear-gradient(to top, rgba(0,0,0,0.45), transparent);
    pointer-events: none;
  }
  .tile-act {
    position: absolute; top: 8px; width: 28px; height: 28px; border-radius: 999px;
    border: 1px solid rgba(255,255,255,0.16); background: rgba(0,0,0,0.46); color: #fff;
    backdrop-filter: blur(8px); cursor: pointer; z-index: 2;
    display: flex; align-items: center; justify-content: center;
    transition: transform 120ms var(--spring), background 120ms;
  }
  .tile-act:active { transform: scale(0.9); background: rgba(0,0,0,0.72); }
  .tile-act.fav { right: 8px; }
  .tile-act.fav.on { color: var(--star); }
  .tile-act.rm { left: 8px; opacity: 0.85; }
  .tile-body { padding: 10px 12px 11px; }
  .tile-name { font-size: 14px; font-weight: 700; letter-spacing: -0.01em; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .tile-meta { display: flex; align-items: center; justify-content: space-between; font-size: 11px; color: var(--muted); margin-top: 3px; }
  .tile-add {
    border: 1.5px dashed var(--border-strong); background: transparent;
    align-items: center; justify-content: center; min-height: 164px; color: var(--muted);
    gap: 8px; font-size: 13px; font-weight: 600;
  }
  .tile-add:hover { color: var(--text); background: var(--surface); }

  /* Fluid 120 FPS Keyframes (GPU transform & opacity only) */
  @keyframes riseIn {
    from { opacity: 0; transform: translate3d(0, 14px, 0) scale(0.985); }
    to { opacity: 1; transform: translate3d(0, 0, 0) scale(1); }
  }
  .rise { animation: riseIn 290ms var(--spring) both; }
  .rise.d1 { animation-delay: 24ms; }
  .rise.d2 { animation-delay: 48ms; }
  .rise.d3 { animation-delay: 72ms; }
  .rise.d4 { animation-delay: 96ms; }
  .rise.d5 { animation-delay: 120ms; }
  .rise.d6 { animation-delay: 144ms; }

  /* Full-screen Focused Search Overlay (fixes bottom-omnibox blank/IME glitch) */
  .omni-overlay {
    position: fixed; inset: 0; z-index: 65;
    background: var(--bg);
    display: flex; flex-direction: column;
    padding: max(12px, env(safe-area-inset-top)) 16px max(12px, env(safe-area-inset-bottom));
    opacity: 0; pointer-events: none;
    transform: translate3d(0, 18px, 0) scale(0.99);
    transition: opacity 190ms var(--ease), transform 250ms var(--spring);
  }
  .omni-overlay.open {
    opacity: 1; pointer-events: auto;
    transform: translate3d(0, 0, 0) scale(1);
  }
  .omni-top {
    width: 100%; max-width: 680px; margin: 0 auto 12px;
    display: flex; align-items: center; gap: 8px; flex-shrink: 0;
  }
  .omni-top .search-bar { flex: 1; height: 50px; }
  .omni-clear {
    width: 28px; height: 28px; border-radius: 999px; border: none;
    background: var(--surface-2); color: var(--muted); cursor: pointer;
    display: inline-flex; align-items: center; justify-content: center; flex-shrink: 0;
    transition: opacity 120ms, transform 120ms var(--spring);
  }
  .omni-clear:active { transform: scale(0.9); color: var(--text); }
  .omni-cancel {
    border: none; background: transparent; color: var(--text-soft);
    font-size: 14px; font-weight: 600; padding: 8px 6px; cursor: pointer; flex-shrink: 0;
    transition: opacity 120ms, transform 120ms var(--spring);
  }
  .omni-cancel:active { opacity: 0.6; transform: scale(0.95); }
  .omni-body {
    flex: 1; width: 100%; max-width: 680px; margin: 0 auto;
    overflow-y: auto; -webkit-overflow-scrolling: touch; padding-bottom: 24px;
    display: flex; flex-direction: column; gap: 6px;
  }
  .omni-section-label {
    font-size: 11px; font-weight: 700; letter-spacing: 0.08em; text-transform: uppercase;
    color: var(--muted); padding: 10px 4px 4px;
  }
  .omni-row {
    display: flex; align-items: center; justify-content: space-between; gap: 12px;
    padding: 12px 13px; border-radius: 14px; cursor: pointer;
    background: transparent; color: var(--text-soft); font-size: 15px;
    transition: background 120ms var(--ease), transform 120ms var(--spring);
  }
  .omni-row:hover, .omni-row:active { background: var(--surface); color: var(--text); }
  .omni-row:active { transform: scale(0.985); }
  .omni-row.answer {
    background: var(--surface); border: 1px solid var(--border);
    padding: 14px 16px; border-radius: 18px; margin-bottom: 6px;
  }
  .omni-row.answer strong { font-size: 22px; color: var(--text); font-variant-numeric: tabular-nums; }

  /* Full-screen Visual Tab Preview Switcher */
  .tabs-overlay {
    position: fixed; inset: 0; z-index: 62;
    background: var(--bg);
    display: flex; flex-direction: column;
    padding: max(12px, env(safe-area-inset-top)) 14px 0;
    opacity: 0; pointer-events: none;
    transform: translate3d(0, 20px, 0) scale(0.975);
    transition: opacity 200ms var(--ease), transform 260ms var(--spring);
  }
  .tabs-overlay.open {
    opacity: 1; pointer-events: auto;
    transform: translate3d(0, 0, 0) scale(1);
  }
  .tabs-head {
    width: 100%; max-width: 960px; margin: 0 auto 12px;
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
    padding: 0 2px; flex-shrink: 0;
  }
  .tabs-title-wrap { display: flex; align-items: baseline; gap: 8px; }
  .tabs-title { font-size: 24px; font-weight: 800; letter-spacing: -0.035em; }
  .tabs-count { font-size: 13px; color: var(--muted); font-weight: 600; font-variant-numeric: tabular-nums; }
  .tabs-scroll {
    flex: 1; width: 100%; max-width: 960px; margin: 0 auto;
    overflow-y: auto; -webkit-overflow-scrolling: touch;
    padding: 2px 2px 92px;
  }
  .tabs-grid {
    display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px;
  }
  @media (min-width: 720px) {
    .tabs-grid { grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 14px; }
  }
  .tab-card {
    position: relative; display: flex; flex-direction: column;
    background: var(--surface); border: 1px solid var(--border);
    border-radius: 20px; overflow: hidden; cursor: pointer;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.22);
    transition: transform 190ms var(--spring), border-color 150ms var(--ease), opacity 180ms var(--ease);
    touch-action: pan-y;
    will-change: transform, opacity;
  }
  [data-theme="light"] .tab-card { box-shadow: 0 4px 14px rgba(0, 0, 0, 0.06); }
  .tab-card:active { transform: scale(0.965); }
  .tab-card.active {
    border-color: var(--text);
    box-shadow: 0 0 0 1.5px var(--text), 0 10px 26px rgba(0, 0, 0, 0.30);
  }
  .tab-card.private.active {
    border-color: var(--shield);
    box-shadow: 0 0 0 1.5px var(--shield), 0 10px 26px rgba(52, 211, 153, 0.16);
  }
  .tc-head {
    display: flex; align-items: center; gap: 7px;
    padding: 9px 9px 8px 10px;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
  }
  .tc-ico {
    width: 18px; height: 18px; border-radius: 5px; flex-shrink: 0;
    background: var(--surface-2); color: var(--text);
    font-size: 9.5px; font-weight: 800; text-transform: uppercase;
    display: inline-flex; align-items: center; justify-content: center;
  }
  .tc-ico.priv { background: var(--shield-bg); color: var(--shield); }
  .tc-title {
    flex: 1; min-width: 0; font-size: 12px; font-weight: 650;
    overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
    color: var(--text);
  }
  .tc-close {
    width: 22px; height: 22px; border-radius: 999px; border: none;
    background: transparent; color: var(--muted); cursor: pointer; flex-shrink: 0;
    display: inline-flex; align-items: center; justify-content: center;
    transition: background 120ms, color 120ms, transform 120ms var(--spring);
  }
  .tc-close:hover, .tc-close:active { background: var(--surface-3); color: var(--text); transform: scale(0.9); }
  .tc-preview {
    position: relative; aspect-ratio: 3 / 3.5; width: 100%;
    background: var(--bg); overflow: hidden;
    display: flex; align-items: center; justify-content: center;
  }
  .tc-preview img {
    position: absolute; inset: 0; width: 100%; height: 100%;
    object-fit: cover; object-position: top center;
    display: block; background: var(--bg);
  }
  .tc-placeholder {
    width: 100%; height: 100%; padding: 16px 12px;
    display: flex; flex-direction: column; align-items: center; justify-content: center;
    gap: 8px; text-align: center;
    background: radial-gradient(circle at 50% 35%, var(--surface-2) 0%, var(--bg) 78%);
  }
  .tc-placeholder.priv {
    background: radial-gradient(circle at 50% 35%, var(--shield-bg) 0%, var(--bg) 80%);
  }
  .tc-placeholder.game {
    background: radial-gradient(circle at 50% 35%, rgba(99, 102, 241, 0.22) 0%, var(--bg) 80%);
  }
  .tc-mono {
    font-size: 32px; font-weight: 850; letter-spacing: -0.04em; color: var(--text);
    opacity: 0.92; line-height: 1;
  }
  .tc-mini-lines {
    width: 68%; display: flex; flex-direction: column; gap: 5px; margin-top: 4px; opacity: 0.35;
  }
  .tc-mini-lines i {
    display: block; height: 5px; border-radius: 999px; background: var(--muted);
  }
  .tc-mini-lines i:last-child { width: 62%; margin: 0 auto; }
  .tc-badge {
    position: absolute; left: 8px; bottom: 8px;
    font-size: 10px; font-weight: 700; letter-spacing: 0.02em;
    color: var(--text); background: rgba(0, 0, 0, 0.62);
    backdrop-filter: blur(8px); -webkit-backdrop-filter: blur(8px);
    padding: 3px 8px; border-radius: 999px; max-width: calc(100% - 16px);
    overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .tc-badge.priv { color: var(--shield); }
  .tabs-bar {
    position: absolute; left: 0; right: 0; bottom: 0;
    padding: 12px 16px max(14px, env(safe-area-inset-bottom));
    background: linear-gradient(to top, var(--bg) 72%, transparent);
    display: flex; align-items: center; justify-content: center; gap: 10px;
    pointer-events: none;
  }
  .tabs-bar > * { pointer-events: auto; }
  .tabs-fab {
    height: 44px; border-radius: 999px; padding: 0 20px; font-size: 14px; font-weight: 700;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.36);
  }

  /* Slim 5-Button One-Handed Bottom Dock (stable height, zero thrashing) */
  .dock {
    pointer-events: auto;
    background: var(--bg);
    border-top: 1px solid var(--border);
    padding: 7px 12px max(9px, env(safe-area-inset-bottom));
  }
  body.fs-mode .dock,
  body.tabs-open .dock,
  body.omni-open .dock { display: none; }
  .dock-inner { max-width: 720px; margin: 0 auto; display: flex; flex-direction: column; gap: 6px; }
  [data-hand="right"] .dock-inner { margin-right: 0; }
  [data-hand="left"] .dock-inner { margin-left: 0; }
  body.is-home .omnibox-row { display: none; }

  .omnibox-row { display: flex; align-items: center; gap: 6px; }
  .omnibox-row .search-bar {
    flex: 1; height: 42px; padding: 4px 5px 4px 7px;
    background: var(--surface); border: 1px solid var(--border);
  }
  .omnibox-row .search-bar input { font-size: 14.5px; cursor: pointer; }
  .omnibox-row .go-btn { width: 32px; height: 32px; }

  .nav-bar {
    display: grid; grid-template-columns: repeat(5, 1fr); gap: 4px; align-items: center;
  }
  .nav-btn {
    height: 40px; border-radius: 13px; border: none; background: transparent;
    color: var(--muted); font-size: 13px; font-weight: 600; cursor: pointer;
    display: inline-flex; align-items: center; justify-content: center; gap: 5px;
    transition: background 120ms, color 120ms, transform 120ms var(--spring);
  }
  .nav-btn:hover { color: var(--text-soft); }
  .nav-btn:active { background: var(--surface-2); transform: scale(0.92); }
  .nav-btn.active { color: var(--text); background: var(--surface-2); }
  .nav-btn:disabled { opacity: 0.28; }
  .badge {
    font-size: 11px; font-weight: 700; font-variant-numeric: tabular-nums;
    padding: 1px 6px; border-radius: 999px; border: 1px solid var(--border);
    color: var(--text); line-height: 1.35;
  }
  .badge.shield { color: var(--shield); border-color: transparent; background: var(--shield-bg); }
  .nav-btn { position: relative; }
  .dl-dot {
    display: none; position: absolute; top: 8px; right: 16px;
    width: 6px; height: 6px; border-radius: 50%; background: var(--shield);
  }
  .nav-btn.has-dl .dl-dot { display: block; }
  .dl-item {
    padding: 12px 0; border-bottom: 1px solid var(--border);
    display: flex; flex-direction: column; gap: 7px;
  }
  .dl-item:last-child { border-bottom: none; }
  .dl-top { display: flex; align-items: center; gap: 10px; }
  .dl-ico {
    width: 34px; height: 34px; border-radius: 10px; flex-shrink: 0;
    background: var(--surface-2); border: 1px solid var(--border);
    color: var(--text); display: inline-flex; align-items: center; justify-content: center;
  }
  .dl-ico.done { color: var(--shield); background: var(--shield-bg); border-color: transparent; }
  .dl-ico.fail { color: var(--danger); background: var(--danger-bg); border-color: transparent; }
  .dl-info { flex: 1; min-width: 0; }
  .dl-name { font-size: 13.5px; font-weight: 650; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dl-meta { font-size: 11.5px; color: var(--muted); margin-top: 2px; font-variant-numeric: tabular-nums; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dl-prog {
    height: 3px; border-radius: 999px; background: var(--surface-2); overflow: hidden;
  }
  .dl-prog > span {
    display: block; height: 100%; background: var(--shield); border-radius: 999px;
    transition: width 220ms var(--ease);
  }
  .dl-prog.indet > span {
    width: 38%; animation: slide-progress 1.15s infinite ease-in-out;
  }
  .dl-actions { display: flex; align-items: center; gap: 6px; flex-shrink: 0; }
  .dl-empty {
    text-align: center; padding: 28px 12px; color: var(--muted);
    display: flex; flex-direction: column; align-items: center; gap: 8px;
  }
  .dl-empty strong { color: var(--text); font-size: 14px; }
  .dl-empty span { font-size: 12px; }

  /* Buttons, Segmented Controls, Switches & Sheets */
  .btn {
    border: 1px solid var(--border); background: var(--surface-2); color: var(--text);
    border-radius: 12px; padding: 9px 14px; font-size: 13px; font-weight: 600; cursor: pointer;
    display: inline-flex; align-items: center; justify-content: center; gap: 6px;
    transition: transform 120ms var(--spring), background 120ms, border-color 120ms;
  }
  .btn:active { transform: scale(0.96); }
  .btn.primary { background: var(--accent); color: var(--accent-fg); border-color: var(--accent); }
  .btn.danger { color: var(--danger); background: var(--danger-bg); border-color: transparent; }
  .btn.sm { padding: 6px 11px; font-size: 12px; border-radius: 10px; }

  .seg {
    display: inline-flex; background: var(--surface); border: 1px solid var(--border);
    border-radius: 11px; padding: 2px; gap: 2px;
  }
  .seg button {
    border: none; background: transparent; color: var(--muted); border-radius: 8px;
    padding: 5px 10px; font-size: 12px; font-weight: 700; cursor: pointer;
    font-variant-numeric: tabular-nums;
    transition: background 140ms var(--ease), color 140ms var(--ease);
  }
  .seg button.active { background: var(--accent); color: var(--accent-fg); }

  .switch {
    min-width: 48px; height: 28px; border-radius: 999px; border: 1px solid var(--border);
    background: var(--surface-2); color: var(--muted); font-size: 10px; font-weight: 800;
    letter-spacing: 0.04em; cursor: pointer; padding: 0 9px;
    transition: background 150ms var(--ease), color 150ms var(--ease), border-color 150ms;
  }
  .switch.on { background: var(--accent); color: var(--accent-fg); border-color: var(--accent); }

  .sheet-backdrop {
    position: fixed; inset: 0; background: var(--backdrop); z-index: 50;
    backdrop-filter: blur(10px); -webkit-backdrop-filter: blur(10px);
    opacity: 0; pointer-events: none; transition: opacity 180ms var(--ease);
    display: flex; align-items: flex-end; justify-content: center; padding: 10px;
  }
  .sheet-backdrop.open { opacity: 1; pointer-events: auto; }
  .sheet {
    width: 100%; max-width: 560px; max-height: 84vh; overflow-y: auto;
    background: var(--bg); border: 1px solid var(--border-strong); border-radius: var(--radius-lg);
    padding: 10px 18px 18px; transform: translate3d(0, 32px, 0);
    transition: transform var(--dur) var(--spring);
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.52);
  }
  [data-theme="light"] .sheet { box-shadow: 0 20px 50px rgba(0, 0, 0, 0.16); }
  .sheet-backdrop.open .sheet { transform: translate3d(0, 0, 0); }
  .sheet-handle {
    width: 36px; height: 4px; border-radius: 999px; background: var(--surface-3);
    margin: 2px auto 12px;
  }
  .sheet h3 { font-size: 19px; font-weight: 800; letter-spacing: -0.02em; margin-bottom: 3px; }
  .sheet p.sub { font-size: 12px; color: var(--muted); margin-bottom: 12px; line-height: 1.4; }
  .row {
    display: flex; align-items: center; justify-content: space-between; gap: 12px;
    padding: 12px 0; border-bottom: 1px solid var(--border); font-size: 13.5px;
  }
  .row:last-child { border-bottom: none; }
  .row strong { font-weight: 650; }
  .row .sub { font-size: 11.5px; color: var(--muted); margin-top: 2px; line-height: 1.35; }
  .field { display: flex; flex-direction: column; gap: 5px; margin-bottom: 10px; }
  .field label { font-size: 12px; color: var(--muted); font-weight: 500; }
  .field input, .field select, .inline-input {
    background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius-sm);
    color: var(--text); padding: 10px 12px; font-size: 15px; outline: none; user-select: text;
    transition: border-color 140ms, box-shadow 140ms;
  }
  .field input:focus, .field select:focus, .inline-input:focus {
    border-color: var(--border-strong); box-shadow: 0 0 0 3px var(--halo);
  }
  .quick-actions { display: grid; grid-template-columns: repeat(4, 1fr); gap: 8px; margin-bottom: 10px; }
  .qa-btn {
    flex-direction: column; gap: 5px; padding: 10px 6px; border-radius: 14px;
    background: var(--surface); font-size: 11px; font-weight: 600; color: var(--text-soft);
  }
  .qa-btn:hover { color: var(--text); background: var(--surface-2); }
  .priv-note {
    font-size: 11px; color: var(--muted); line-height: 1.4;
    background: var(--surface); border: 1px solid var(--border);
    border-radius: 12px; padding: 9px 11px; margin-top: 10px;
  }

  /* Floating Fullscreen Exit Pill */
  .fs-pill {
    position: fixed; bottom: 16px; right: 16px; z-index: 60;
    background: rgba(12,12,14,0.86); color: #fff; border: 1px solid rgba(255,255,255,0.2);
    backdrop-filter: blur(12px); -webkit-backdrop-filter: blur(12px);
    border-radius: 999px; padding: 6px 8px 6px 14px; font-size: 12px; font-weight: 600;
    display: none; gap: 10px; align-items: center; pointer-events: auto;
  }
  body.fs-mode .fs-pill { display: inline-flex; }
  body.android-host.fs-mode .fs-pill { display: none !important; }

  .toast {
    position: fixed; top: max(14px, env(safe-area-inset-top)); left: 50%;
    transform: translate3d(-50%, -20px, 0); z-index: 80;
    background: var(--surface-2); color: var(--text); border: 1px solid var(--border-strong);
    backdrop-filter: blur(14px); -webkit-backdrop-filter: blur(14px);
    border-radius: 999px; padding: 9px 15px; font-size: 12px; font-weight: 600;
    opacity: 0; pointer-events: none; max-width: 90vw;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
    transition: opacity 160ms var(--ease), transform 200ms var(--spring);
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.35);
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
      <form class="omnibox-row" id="omniForm">
        <div class="search-bar" id="omniBarTap">
          <button type="button" class="eng-btn" id="enginePill">Cairn</button>
          <input id="omniInput" type="search" readonly enterkeyhint="search" placeholder="Search or enter URL" autocomplete="off" spellcheck="false">
          <button type="submit" class="go-btn" title="Go">
            <svg class="ico" viewBox="0 0 24 24"><path d="M5 12h14M13 6l6 6-6 6"/></svg>
          </button>
        </div>
      </form>
      <div class="nav-bar">
        <button class="nav-btn" id="btnBack" title="Back">
          <svg class="ico" viewBox="0 0 24 24"><path d="M15 18l-6-6 6-6"/></svg>
        </button>
        <button class="nav-btn" id="btnTabs" title="Tabs">
          <svg class="ico" viewBox="0 0 24 24"><rect x="4" y="5" width="16" height="14" rx="3"/></svg>
          <span class="badge" id="tabCount">1</span>
        </button>
        <button class="nav-btn" id="btnGames" title="Game Mode">
          <svg class="ico" viewBox="0 0 24 24"><rect x="3" y="7" width="18" height="10" rx="5"/><path d="M8 10v4M6 12h4M15.5 11h.01M17.5 13h.01"/></svg>
        </button>
        <button class="nav-btn" id="btnAdblock" title="Shield">
          <svg class="ico" viewBox="0 0 24 24"><path d="M12 3l7 3v5c0 5-3.2 8.7-7 10-3.8-1.3-7-5-7-10V6l7-3z"/></svg>
          <span class="badge shield" id="blockedBadge">0</span>
        </button>
        <button class="nav-btn" id="btnSettings" title="Menu">
          <span class="dl-dot"></span>
          <svg class="ico" viewBox="0 0 24 24"><circle cx="6" cy="12" r="1.2" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.2" fill="currentColor" stroke="none"/><circle cx="18" cy="12" r="1.2" fill="currentColor" stroke="none"/></svg>
        </button>
      </div>
    </div>
  </div>
</div>

<!-- Full-screen Focused Search Overlay -->
<div class="omni-overlay" id="omniOverlay" aria-hidden="true">
  <form class="omni-top" id="omniOverlayForm">
    <div class="search-bar">
      <button type="button" class="eng-btn" id="omniOverlayEngPill">Cairn</button>
      <input id="omniModalInput" type="search" enterkeyhint="search" placeholder="Search or enter URL" autocomplete="off" spellcheck="false">
      <button type="button" class="omni-clear" id="omniClearBtn" title="Clear" style="display:none;">
        <svg class="ico xs" viewBox="0 0 24 24"><path d="M18 6L6 18M6 6l12 12"/></svg>
      </button>
      <button type="submit" class="go-btn" title="Go">
        <svg class="ico" viewBox="0 0 24 24"><path d="M5 12h14M13 6l6 6-6 6"/></svg>
      </button>
    </div>
    <button type="button" class="omni-cancel" id="omniCancelBtn">Cancel</button>
  </form>
  <div class="omni-body" id="omniOverlayBody"></div>
</div>

<!-- Full-screen Visual Tab Preview Switcher -->
<div class="tabs-overlay" id="tabsOverlay" aria-hidden="true">
  <div class="tabs-head">
    <div class="tabs-title-wrap">
      <div class="tabs-title">Tabs</div>
      <span class="tabs-count" id="tabsOverlayCount">1</span>
    </div>
    <div style="display:flex;gap:6px;">
      <button class="btn sm" id="tabsPrivBtn">Private</button>
      <button class="btn sm" id="tabsDoneBtn">Done</button>
    </div>
  </div>
  <div class="tabs-scroll" id="tabsScroll">
    <div class="tabs-grid" id="tabsGrid"></div>
  </div>
  <div class="tabs-bar">
    <button class="btn primary tabs-fab" id="tabsNewBtn">
      <svg class="ico sm" viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>
      New Tab
    </button>
  </div>
</div>

<div class="toast" id="safetyToast"></div>

<div class="fs-pill" id="fsPill">
  <span>Fullscreen</span>
  <button class="btn sm" id="btnExitFs" style="border-radius:999px;background:#fff;color:#000;border:none;padding:5px 12px;">Exit</button>
</div>

<!-- Search Engines Sheet -->
<div class="sheet-backdrop" id="enginesSheet">
  <div class="sheet">
    <div class="sheet-handle"></div>
    <h3>Search Engines</h3>
    <p class="sub">Choose your default engine or use <code>!bang</code> shortcuts (e.g. <code>!ddg rust</code>).</p>
    <div id="enginesList" style="margin-bottom:12px;"></div>
    <form id="addEngineForm" style="border-top:1px solid var(--border);padding-top:12px;">
      <div style="display:grid;grid-template-columns:1fr 92px;gap:8px;">
        <div class="field"><label>Name</label><input id="engNameInput" type="text" placeholder="MDN" required></div>
        <div class="field"><label>Bang</label><input id="engBangInput" type="text" placeholder="mdn" required></div>
      </div>
      <div class="field"><label>URL Template (<code>{query}</code>)</label><input id="engUrlInput" type="text" placeholder="https://example.com/search?q={query}" required></div>
      <div style="display:flex;gap:8px;justify-content:flex-end;">
        <button type="button" class="btn" data-close="enginesSheet">Close</button>
        <button type="submit" class="btn primary">Add Engine</button>
      </div>
    </form>
  </div>
</div>

<!-- Add Game Sheet -->
<div class="sheet-backdrop" id="addGameSheet">
  <div class="sheet">
    <div class="sheet-handle"></div>
    <h3>Add Game</h3>
    <p class="sub">Paste any web game URL to pin a fullscreen tile inside Game Mode.</p>
    <form id="addGameForm">
      <div class="field"><label>Game URL</label><input id="gameUrlInput" type="text" placeholder="https://play2048.co/" required></div>
      <div class="field"><label>Title (optional)</label><input id="gameTitleInput" type="text" placeholder="Auto-detect from page"></div>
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
        <button type="submit" class="btn primary">Add Game</button>
      </div>
    </form>
  </div>
</div>

<!-- Adblock Sheet -->
<div class="sheet-backdrop" id="adblockSheet">
  <div class="sheet">
    <div class="sheet-handle"></div>
    <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;margin-bottom:8px;">
      <div>
        <h3>Adblock Shield</h3>
        <p class="sub" id="adblockSub" style="margin-bottom:0;">23 open-source filter lists unified.</p>
      </div>
      <button class="switch on" id="btnAbToggle">ON</button>
    </div>
    <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin:10px 0 12px;">
      <button class="btn primary sm" id="btnSyncAll">
        <svg class="ico sm" viewBox="0 0 24 24"><path d="M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7"/></svg>
        Sync All 23 Lists
      </button>
      <span class="chip green" id="abRuleChip">0 rules</span>
      <span class="chip" id="abBlockedChip">0 blocked</span>
    </div>
    <form id="abRuleForm" style="display:flex;gap:6px;margin-bottom:10px;">
      <input id="abRuleInput" class="inline-input" type="text" placeholder="||ads.example.com^" style="flex:1;padding:8px 11px;font-size:13px;">
      <button class="btn sm" type="submit">Add</button>
    </form>
    <div id="abSourcesList"></div>
  </div>
</div>

<!-- Downloads Sheet -->
<div class="sheet-backdrop" id="downloadsSheet">
  <div class="sheet">
    <div class="sheet-handle"></div>
    <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;margin-bottom:10px;">
      <div style="min-width:0;">
        <h3>Downloads</h3>
        <p class="sub" id="dlSub" style="margin-bottom:0;">0 items</p>
      </div>
      <div style="display:flex;gap:6px;flex-shrink:0;">
        <button class="btn sm" id="btnDlFolder">Folder</button>
        <button class="btn sm danger" id="btnDlClear">Clear</button>
      </div>
    </div>
    <form id="dlAddForm" style="display:flex;gap:6px;margin-bottom:10px;">
      <input id="dlUrlInput" class="inline-input" type="url" placeholder="Paste file URL (https://...)" style="flex:1;padding:8px 11px;font-size:13px;" required>
      <button class="btn sm primary" type="submit">Download</button>
    </form>
    <div id="downloadsList"></div>
    <div style="display:flex;justify-content:flex-end;margin-top:12px;">
      <button class="btn sm" data-close="downloadsSheet">Done</button>
    </div>
  </div>
</div>

<!-- Minimal Menu / Settings Sheet -->
<div class="sheet-backdrop" id="settingsSheet">
  <div class="sheet">
    <div class="sheet-handle"></div>
    <h3>Menu</h3>
    <p class="sub" id="menuMeta">Cairn v0.8.0 • Pure OLED</p>
    <div class="quick-actions">
      <button class="btn qa-btn" id="btnNewTab">
        <svg class="ico" viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>
        New Tab
      </button>
      <button class="btn qa-btn" id="btnPrivTab">
        <svg class="ico" viewBox="0 0 24 24"><path d="M3 14s3-5 9-5 9 5 9 5-3 5-9 5-9-5-9-5z"/><circle cx="12" cy="14" r="2.5"/></svg>
        Private
      </button>
      <button class="btn qa-btn" id="btnTheme">
        <svg class="ico" viewBox="0 0 24 24"><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>
        Theme
      </button>
      <button class="btn qa-btn" id="btnReload">
        <svg class="ico" viewBox="0 0 24 24"><path d="M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7"/></svg>
        Reload
      </button>
    </div>
    <div class="row">
      <div><strong>Downloads</strong><div class="sub" id="dlMenuSub">Queue &amp; saved files</div></div>
      <div style="display:flex;align-items:center;gap:6px;">
        <span class="badge" id="dlMenuBadge">0</span>
        <button class="btn sm" id="openDownloadsFromSettings">Open</button>
      </div>
    </div>
    <div class="row">
      <div><strong>Reasoning Loops</strong><div class="sub">Dory-style BPTT ranker (1× fast – 4× deep)</div></div>
      <div class="seg">
        <button data-loop="1">1×</button>
        <button data-loop="2">2×</button>
        <button data-loop="3">3×</button>
        <button data-loop="4">4×</button>
      </div>
    </div>
    <div class="row">
      <div><strong>Search Engines</strong><div class="sub">Default engine &amp; !bang shortcuts</div></div>
      <button class="btn sm" id="openEnginesFromSettings">Manage</button>
    </div>
    <div class="row">
      <div><strong>Thumb Align</strong><div class="sub">One-handed bottom dock anchor</div></div>
      <div class="seg">
        <button data-hand="left">L</button>
        <button data-hand="center">C</button>
        <button data-hand="right">R</button>
      </div>
    </div>
    <div class="row">
      <div><strong>HTTPS-Only</strong><div class="sub">Upgrade http:// links automatically</div></div>
      <button class="switch on" id="setHttpsBtn">ON</button>
    </div>
    <div class="row">
      <div><strong>Strip Trackers</strong><div class="sub">Remove utm_*, fbclid, gclid params</div></div>
      <button class="switch on" id="setStripBtn">ON</button>
    </div>
    <div class="row">
      <div><strong>DNT / GPC</strong><div class="sub">Send global privacy signals</div></div>
      <button class="switch on" id="setFpBtn">ON</button>
    </div>
    <div class="row">
      <div><strong>Reject Cookies</strong><div class="sub">Block 3rd-party cookies &amp; decline popups</div></div>
      <button class="switch on" id="setCookiesBtn">ON</button>
    </div>
    <div class="row">
      <div><strong>Index &amp; WAL</strong><div class="sub" id="walReadout">0 docs • WAL 0 B</div></div>
      <button class="btn sm" id="btnCompactWal">Compact</button>
    </div>
    <div class="row">
      <div><strong>Controls</strong><div class="sub">Forward, score trace, fullscreen</div></div>
      <div style="display:flex;gap:5px;">
        <button class="btn sm" id="btnFwd" title="Forward">
          <svg class="ico sm" viewBox="0 0 24 24"><path d="M9 18l6-6-6-6"/></svg>
        </button>
        <button class="btn sm" id="btnExplain">Why</button>
        <button class="btn sm" id="btnFs" title="Fullscreen">
          <svg class="ico sm" viewBox="0 0 24 24"><path d="M8 3H5a2 2 0 0 0-2 2v3m18 0V5a2 2 0 0 0-2-2h-3M3 16v3a2 2 0 0 0 2 2h3m8 0h3a2 2 0 0 0 2-2v-3"/></svg>
        </button>
      </div>
    </div>
    <div style="padding:11px 0;border-bottom:1px solid var(--border);">
      <form id="crawlForm" style="display:flex;gap:6px;">
        <input id="crawlUrlInput" class="inline-input" type="text" placeholder="Crawl URL (https://...)" style="flex:1;padding:8px 11px;font-size:13px;">
        <button class="btn sm primary" type="submit">Crawl</button>
      </form>
      <div id="crawlStatus" style="font-size:11px;color:var(--muted);margin-top:5px;"></div>
    </div>
    <div class="priv-note">
      Private tabs use isolated ephemeral storage on desktop. On Android, System WebView shares one process cookie jar, so Cairn disables DOM storage, database, cache, form data, geolocation, and 3rd-party cookies per private tab and wipes history/cache on close.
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
  const ICONS = {
    arrow: `<svg class="ico" viewBox="0 0 24 24"><path d="M5 12h14M13 6l6 6-6 6"/></svg>`,
    search: `<svg class="ico xs" viewBox="0 0 24 24"><circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/></svg>`,
    clock: `<svg class="ico xs" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>`,
    up: `<svg class="ico xs" viewBox="0 0 24 24"><path d="M7 10v10M15 5.9L14 10h5.8a2 2 0 0 1 1.9 2.6l-2.3 7A2 2 0 0 1 17.5 21H7V10l4.6-6.2A1.8 1.8 0 0 1 15 5.9z"/></svg>`,
    down: `<svg class="ico xs" viewBox="0 0 24 24"><path d="M17 14V4M9 18.1L10 14H4.2a2 2 0 0 1-1.9-2.6l2.3-7A2 2 0 0 1 6.5 3H17v11l-4.6 6.2A1.8 1.8 0 0 1 9 18.1z"/></svg>`,
    star: `<svg class="ico xs" viewBox="0 0 24 24"><path d="M12 2l3.1 6.3 6.9 1-5 4.9 1.2 6.8L12 17.8 5.8 21l1.2-6.8-5-4.9 6.9-1z"/></svg>`,
    starFill: `<svg class="ico xs filled" viewBox="0 0 24 24"><path d="M12 2l3.1 6.3 6.9 1-5 4.9 1.2 6.8L12 17.8 5.8 21l1.2-6.8-5-4.9 6.9-1z"/></svg>`,
    x: `<svg class="ico xs" viewBox="0 0 24 24"><path d="M18 6L6 18M6 6l12 12"/></svg>`,
    plus: `<svg class="ico" viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>`,
    gamepad: `<svg class="ico xs" viewBox="0 0 24 24"><rect x="3" y="7" width="18" height="10" rx="5"/><path d="M8 10v4M6 12h4"/></svg>`,
    eye: `<svg class="ico xs" viewBox="0 0 24 24"><path d="M3 12s3.5-6 9-6 9 6 9 6-3.5 6-9 6-9-6-9-6z"/><circle cx="12" cy="12" r="2.5"/></svg>`,
    globe: `<svg class="ico xs" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/></svg>`,
    download: `<svg class="ico sm" viewBox="0 0 24 24"><path d="M12 4v11M7 10l5 5 5-5M5 19h14"/></svg>`,
    check: `<svg class="ico sm" viewBox="0 0 24 24"><path d="M5 12l5 5L20 7"/></svg>`,
    alert: `<svg class="ico sm" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 8v5M12 16h.01"/></svg>`,
  };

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
    reject_cookies: true,
    fullscreen: false,
    compact_dock: false,
    game_mode: false,
    tabs: [],
    games: [],
    engines: { default_id: "cairn", engines: [] },
    downloads: { next_id: 1, active_count: 0, items: [] },
    tls_backend: "",
    recent_searches: [],
    search: { documents: 0, total_clicks: 0, mean_reciprocal_rank: 0, wal_bytes: 0, recurrent_loops: 2, recurrent_updates: 0 },
    adblock: { enabled: true, blocked_count: 0, total_rules: 0, sources: [] },
    last_results: null,
    searching_live: false,
    active_category: "All",
    show_explain: false,
    tab_drawer_open: false,
    tabs_open: false,
    omni_focus: false,
    last_search_ts: 0,
  };

  const tabThumbs = Object.create(null);
  let suggestTimer = null;
  let toastTimer = null;
  let blurTimer = null;
  let omniSuggestOpen = false;
  let isTyping = false;
  let searchSeq = 0;
  let activeSearchSeq = 0;
  let lastStageKey = "";
  let lastStageKind = "";
  let lastTabsGridKey = "";
  let lastEnginesKey = "";
  let lastAbSourcesKey = "";
  let lastDownloadsKey = "";
  let lastOmniEmptyKey = "";

  function activeEngine() {
    const list = (app.engines && app.engines.engines) || [];
    const defId = (app.engines && app.engines.default_id) || "cairn";
    return list.find(e => e.id === defId) || { id: "cairn", name: "Cairn", bang: "cairn", is_cairn: true };
  }

  function looksLikeUrl(raw) {
    const s = String(raw || "").trim();
    if (!s || s.includes(" ")) return false;
    const low = s.toLowerCase();
    if (/^(https?|cairn|javascript|vbscript|file|data|blob|about|mailto|tel|sms):/.test(low)) return true;
    if (low === "localhost" || low.startsWith("localhost:")) return true;
    if (s.includes(".") && !s.startsWith("!") && !s.endsWith(".")) {
      const host = s.split("/")[0].split(":")[0];
      const tld = host.split(".").pop() || "";
      return tld.length >= 2 && /^[a-z0-9-]+$/i.test(tld);
    }
    return false;
  }

  function notifyHasResults() {
    if (window.CairnBridge && typeof window.CairnBridge.setHasResults === "function") {
      window.CairnBridge.setHasResults(!!app.last_results);
    }
  }

  function invalidateSearch() {
    searchSeq += 1;
    activeSearchSeq = searchSeq;
  }

  function openOmniOverlay(initialVal) {
    const active = app.tabs.find(t => t.active);
    const seed = initialVal !== undefined
      ? String(initialVal)
      : (active && !active.is_internal ? active.url : (app.last_results ? app.last_results.query : ""));
    app.omni_focus = true;
    app.tabs_open = false;
    app.tab_drawer_open = false;
    document.body.classList.add("omni-open");
    document.body.classList.remove("tabs-open");
    const ov = document.getElementById("omniOverlay");
    if (ov) { ov.classList.add("open"); ov.setAttribute("aria-hidden", "false"); }
    const tabOv = document.getElementById("tabsOverlay");
    if (tabOv) { tabOv.classList.remove("open"); tabOv.setAttribute("aria-hidden", "true"); }
    const modalIn = document.getElementById("omniModalInput");
    const eng = activeEngine();
    const ep = document.getElementById("omniOverlayEngPill");
    if (ep) ep.textContent = eng.is_cairn ? "Cairn" : `!${eng.bang}`;
    send({ type: "omni_focus", open: true });
    if (modalIn) {
      modalIn.value = seed;
      const clr = document.getElementById("omniClearBtn");
      if (clr) clr.style.display = seed.length ? "inline-flex" : "none";
      renderOmniIdle();
      requestAnimationFrame(() => {
        modalIn.focus();
        try { modalIn.select(); } catch (_) {}
      });
    }
  }

  function closeOmniOverlay(notifyNative = true) {
    if (!app.omni_focus) return;
    app.omni_focus = false;
    document.body.classList.remove("omni-open");
    const ov = document.getElementById("omniOverlay");
    if (ov) { ov.classList.remove("open"); ov.setAttribute("aria-hidden", "true"); }
    const modalIn = document.getElementById("omniModalInput");
    if (modalIn) modalIn.blur();
    if (notifyNative) send({ type: "omni_focus", open: false });
  }

  function setTabsOverlay(open, notifyNative = true) {
    const next = !!open;
    app.tabs_open = next;
    app.tab_drawer_open = next;
    if (next) {
      closeOmniOverlay(false);
      setSuggestOpen("hero", false);
      setSuggestOpen("omni", false);
    }
    document.body.classList.toggle("tabs-open", next);
    const ov = document.getElementById("tabsOverlay");
    if (ov) { ov.classList.toggle("open", next); ov.setAttribute("aria-hidden", next ? "false" : "true"); }
    if (next) {
      lastTabsGridKey = "";
      renderTabsGrid();
    }
    if (notifyNative) send({ type: "tabs_open", open: next });
  }

  function submitOmnibox(rawVal) {
    const v = String(rawVal || "").trim();
    if (!v) return;
    if (v.toLowerCase() === "cairn://downloads") {
      clearTimeout(blurTimer);
      setSuggestOpen("hero", false);
      setSuggestOpen("omni", false);
      closeOmniOverlay(false);
      setTyping(false);
      openSheet("downloadsSheet");
      return;
    }
    clearTimeout(blurTimer);
    const wasOmniOpen = !!app.omni_focus;
    setSuggestOpen("hero", false);
    setSuggestOpen("omni", false);
    closeOmniOverlay(false);
    setTabsOverlay(false, false);
    setTyping(false);
    const heroIn = document.getElementById("heroInput");
    if (heroIn) heroIn.blur();
    const omniIn = document.getElementById("omniInput");
    if (omniIn) omniIn.blur();

    searchSeq += 1;
    const seq = searchSeq;
    activeSearchSeq = seq;

    const eng = activeEngine();
    const isBang = v.startsWith("!") && v.includes(" ");
    const likelyCairn = eng.is_cairn && !isBang && !looksLikeUrl(v);
    if (likelyCairn) {
      app.game_mode = false;
      app.compact_dock = false;
      app.last_results = { query: v, query_id: 0, hits: [], searching_live: true, instant_answer: null, seq };
      app.searching_live = true;
      app.last_search_ts = performance.now();
      notifyHasResults();
      applyChrome();
      lastStageKey = "";
      render();
    } else if (v.startsWith("!") && !v.includes(" ")) {
      app.last_results = null;
      app.searching_live = false;
      notifyHasResults();
    } else if (wasOmniOpen) {
      applyChrome();
    }
    send({ type: "omnibox", value: v, seq });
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
    toastTimer = setTimeout(() => el.classList.remove("open"), 3400);
  }

  function setTyping(on) {
    isTyping = !!on;
    document.body.classList.toggle("typing", isTyping);
  }

  function setSuggestOpen(target, open) {
    if (target === "modal") return;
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
    if (!trimmed) {
      if (target === "modal") renderOmniIdle();
      else setSuggestOpen(target, false);
      return;
    }
    suggestTimer = setTimeout(() => {
      if (trimmed.startsWith("!") && !trimmed.includes(" ")) {
        renderSuggest(target, { query: trimmed, instant_answer: null, suggestions: [] });
        return;
      }
      send({ type: "suggest", target, query: trimmed });
    }, 45);
  }

  function renderOmniIdle() {
    const body = document.getElementById("omniOverlayBody");
    if (!body) return;
    const rec = (app.recent_searches || []).slice(0, 6);
    const key = rec.join("|") + "|" + (app.engines && app.engines.default_id);
    if (key === lastOmniEmptyKey && body.children.length > 0 && !body.dataset.suggesting) return;
    lastOmniEmptyKey = key;
    body.dataset.suggesting = "";
    const parts = [];
    if (rec.length) {
      parts.push(`<div class="omni-section-label">Recent</div>`);
      rec.forEach(q => {
        parts.push(`<div class="omni-row" data-omni-pick="${esc(q)}"><span class="si-val">${esc(q)}</span><span class="si-meta">${ICONS.clock}</span></div>`);
      });
    }
    const bangs = ((app.engines && app.engines.engines) || []).slice(0, 5);
    if (bangs.length) {
      parts.push(`<div class="omni-section-label">Quick Shortcuts</div><div class="chip-row" style="margin-top:2px;">` +
        bangs.map(e => `<button type="button" class="chip" data-omni-fill="!${esc(e.bang)} ">!${esc(e.bang)} ${esc(e.name)}</button>`).join("") +
        `</div>`);
    }
    body.innerHTML = parts.join("");
    wireOmniRows(body);
  }

  function wireOmniRows(container) {
    container.querySelectorAll("[data-omni-pick]").forEach(el => {
      const pick = (e) => { e.preventDefault(); submitOmnibox(el.dataset.omniPick); };
      el.onpointerdown = pick;
      el.onmousedown = pick;
    });
    container.querySelectorAll("[data-omni-fill]").forEach(el => {
      const fill = (e) => {
        e.preventDefault();
        const modalIn = document.getElementById("omniModalInput");
        if (modalIn) {
          modalIn.value = el.dataset.omniFill;
          const clr = document.getElementById("omniClearBtn");
          if (clr) clr.style.display = "inline-flex";
          modalIn.focus();
          requestSuggest("modal", modalIn.value);
        }
      };
      el.onpointerdown = fill;
      el.onmousedown = fill;
    });
  }

  function renderSuggest(target, payload) {
    const q = String(payload.query || "").trim();
    if (target === "modal") {
      const body = document.getElementById("omniOverlayBody");
      if (!body) return;
      body.dataset.suggesting = "1";
      const rows = [];
      if (payload.instant_answer) {
        const a = payload.instant_answer;
        rows.push(`<div class="omni-row answer" data-omni-pick="${esc(a.result)}"><div><div class="instant-expr">${esc(a.expression)}</div><strong>= ${esc(a.result)}</strong></div><span class="si-meta">${esc(a.kind)}</span></div>`);
      }
      if (q.startsWith("!") && !q.includes(" ")) {
        const kw = q.slice(1).toLowerCase();
        ((app.engines && app.engines.engines) || [])
          .filter(e => !kw || e.bang.startsWith(kw) || e.name.toLowerCase().includes(kw))
          .slice(0, 6)
          .forEach(e => {
            rows.push(`<div class="omni-row" data-omni-fill="!${esc(e.bang)} "><span class="si-val"><strong>!${esc(e.bang)}</strong> ${esc(e.name)}</span><span class="si-meta">shortcut</span></div>`);
          });
      } else {
        rows.push(`<div class="omni-row" data-omni-pick="${esc(q)}"><span class="si-val"><strong>${esc(q)}</strong></span><span class="si-meta">${looksLikeUrl(q) ? "Open URL" : "Search"}</span></div>`);
        (payload.suggestions || []).filter(s => s.toLowerCase() !== q.toLowerCase()).slice(0, 6).forEach(s => {
          rows.push(`<div class="omni-row" data-omni-pick="${esc(s)}"><span class="si-val">${esc(s)}</span><span class="si-meta">${ICONS.search}</span></div>`);
        });
      }
      body.innerHTML = rows.join("");
      wireOmniRows(body);
      return;
    }
    const box = document.getElementById("heroSuggest");
    if (!box) return;
    const rows = [];
    if (payload.instant_answer) {
      const a = payload.instant_answer;
      rows.push(`<div class="suggest-item" data-pick="${esc(a.result)}"><strong class="si-val" style="font-variant-numeric:tabular-nums;">= ${esc(a.result)}</strong><span class="si-meta">${esc(a.kind)}</span></div>`);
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
        rows.push(`<div class="suggest-item" data-pick="${esc(s)}"><span class="si-val">${esc(s)}</span><span class="si-meta">${ICONS.search}</span></div>`);
      });
    }
    if (!rows.length) { setSuggestOpen(target, false); return; }
    box.innerHTML = rows.join("");
    box.querySelectorAll("[data-pick]").forEach(el => {
      const pick = (e) => {
        e.preventDefault();
        submitOmnibox(el.dataset.pick);
      };
      el.onpointerdown = pick;
      el.onmousedown = pick;
    });
    box.querySelectorAll("[data-fill]").forEach(el => {
      const fill = (e) => {
        e.preventDefault();
        clearTimeout(blurTimer);
        const input = document.getElementById("heroInput");
        if (input) { input.value = el.dataset.fill; input.focus(); }
        setSuggestOpen(target, false);
      };
      el.onpointerdown = fill;
      el.onmousedown = fill;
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
      const ansSig = r.instant_answer ? r.instant_answer.result : "";
      return `res|${r.seq||0}|${r.query_id}|${r.query}|${ansSig}|${hSig}|${app.searching_live?1:0}|${app.show_explain?1:0}|${r.recurrent_loops||2}`;
    }
    const active = app.tabs.find(t => t.active);
    const eng = activeEngine();
    const loops = (app.search && app.search.recurrent_loops) || 2;
    const rec = (app.recent_searches || []).slice(0, 4).join("|");
    return `home|${active?active.id:0}|${active&&active.is_private?1:0}|${eng.id}|${loops}|${rec}|${app.adblock.enabled?1:0}`;
  }

  window.__CAIRN_TAB_THUMB__ = (tabId, dataUrl) => {
    const id = String(tabId);
    if (!dataUrl) return;
    tabThumbs[id] = dataUrl;
    if (app.tabs_open) {
      const img = document.querySelector(`[data-thumb-img="${id}"]`);
      if (img) {
        img.src = dataUrl;
        img.style.display = "block";
        const ph = document.querySelector(`[data-thumb-ph="${id}"]`);
        if (ph) ph.style.display = "none";
      } else {
        lastTabsGridKey = "";
        renderTabsGrid();
      }
    }
  };

  window.__CAIRN_UPDATE__ = (state) => {
    const prevResults = app.last_results;
    const prevLive = app.searching_live;
    const prevOmni = app.omni_focus;
    app = Object.assign(app, state);
    if (state.last_results === undefined) app.last_results = prevResults;
    if (state.searching_live === undefined) app.searching_live = prevLive;
    if (state.tabs_open !== undefined) app.tab_drawer_open = !!state.tabs_open;
    if (state.omni_focus === undefined) app.omni_focus = prevOmni;
    applyChrome();
    if (currentStageKey() !== lastStageKey) {
      render();
    }
  };

  window.__CAIRN_BADGE__ = (count) => {
    const n = Number(count || 0);
    app.adblock.blocked_count = n;
    const b1 = document.getElementById("blockedBadge");
    if (b1) b1.textContent = n;
    const b2 = document.getElementById("abBlockedChip");
    if (b2) b2.textContent = `${n} blocked`;
  };

  window.__CAIRN_CLOSE_TOP__ = () => {
    const anySheet = [...document.querySelectorAll(".sheet-backdrop")].some(s => s.classList.contains("open"));
    if (anySheet) { closeAllSheets(); return true; }
    if (app.omni_focus) {
      closeOmniOverlay(true);
      return true;
    }
    const hs = document.getElementById("heroSuggest");
    if (omniSuggestOpen || (hs && hs.classList.contains("open"))) {
      setSuggestOpen("omni", false);
      setSuggestOpen("hero", false);
      return true;
    }
    if (app.tabs_open || app.tab_drawer_open) {
      setTabsOverlay(false, true);
      return true;
    }
    if (app.game_mode) {
      invalidateSearch();
      send({ type: "toggle_game_mode", open: false });
      return true;
    }
    if (app.last_results && !app.compact_dock) {
      invalidateSearch();
      app.last_results = null;
      app.searching_live = false;
      notifyHasResults();
      applyChrome();
      render();
      return true;
    }
    return false;
  };

  window.__CAIRN_SEARCH_RESULTS__ = (res) => {
    if (!res) return;
    const rSeq = Number(res.seq || 0);
    if (rSeq > 0 && activeSearchSeq > 0 && rSeq < activeSearchSeq) return;
    if (res.from_bg) {
      if (app.compact_dock || app.game_mode || !app.last_results) return;
      if (rSeq > 0 && activeSearchSeq > 0 && rSeq !== activeSearchSeq) return;
      if (res.query_key && app.last_results.query_key && res.query_key !== app.last_results.query_key) return;
      const curQ = String(app.last_results.query || "").trim().toLowerCase();
      const newQ = String(res.query || "").trim().toLowerCase();
      if (curQ && newQ && curQ !== newQ) return;
    }
    if (rSeq > 0 && !res.from_bg) activeSearchSeq = Math.max(activeSearchSeq, rSeq);

    // Always replace results cleanly — never append to prior query results.
    app.last_results = res;
    app.searching_live = !!res.searching_live;
    app.last_search_ts = performance.now();
    app.game_mode = false;
    notifyHasResults();
    setSuggestOpen("omni", false);
    setSuggestOpen("hero", false);
    setTyping(false);
    applyChrome();
    lastStageKey = "";
    render();
  };

  window.__CAIRN_SUGGEST__ = (payload) => {
    if (payload) {
      const t = payload.target === "modal" ? "modal" : (payload.target === "hero" ? "hero" : "omni");
      renderSuggest(t, payload);
    }
  };

  window.__CAIRN_SAFETY_WARN__ = (msg) => showToast(msg, true);
  window.__CAIRN_STATUS__ = (msg) => {
    const el = document.getElementById("crawlStatus");
    if (el) el.textContent = msg;
    const ab = document.getElementById("adblockSub");
    if (ab && msg.toLowerCase().includes("filter")) ab.textContent = msg;
    showToast(msg, /error|could not|blocked/i.test(msg));
  };

  function renderTabsGrid() {
    const grid = document.getElementById("tabsGrid");
    const cnt = document.getElementById("tabsOverlayCount");
    if (cnt) cnt.textContent = String(app.tabs.length);
    if (!grid) return;
    const key = app.tabs.map(t => `${t.id}|${t.active?1:0}|${t.is_private?1:0}|${t.is_game?1:0}|${t.title||""}|${t.url||""}|${tabThumbs[String(t.id)]?1:0}`).join("\n");
    if (key === lastTabsGridKey) return;
    lastTabsGridKey = key;

    // Prune closed tab thumbnails in memory.
    const liveIds = new Set(app.tabs.map(t => String(t.id)));
    Object.keys(tabThumbs).forEach(k => { if (!liveIds.has(k)) delete tabThumbs[k]; });

    grid.innerHTML = app.tabs.map((t, idx) => {
      const host = t.is_internal ? (t.is_private ? "Private Tab" : "Cairn Home") : shortHost(t.url || "");
      const thumb = !t.is_internal ? tabThumbs[String(t.id)] : "";
      const mono = t.is_game ? "G" : (t.is_private ? "P" : ((host || "C").charAt(0).toUpperCase()));
      const phCls = t.is_private ? "priv" : (t.is_game ? "game" : "");
      const delayCls = idx < 6 ? `rise d${idx}` : "";
      const titleText = t.title || (t.is_internal ? (t.is_private ? "Private Tab" : "New Tab") : host);
      return `
        <div class="tab-card ${t.active ? "active" : ""} ${t.is_private ? "private" : ""} ${delayCls}" data-card-tab="${t.id}">
          <div class="tc-head">
            <span class="tc-ico ${t.is_private ? "priv" : ""}">${esc(mono)}</span>
            <span class="tc-title">${esc(titleText)}</span>
            <button type="button" class="tc-close" data-close-card="${t.id}" title="Close">${ICONS.x}</button>
          </div>
          <div class="tc-preview">
            <img data-thumb-img="${t.id}" src="${thumb ? esc(thumb) : ""}" alt="" style="display:${thumb ? "block" : "none"};">
            <div class="tc-placeholder ${phCls}" data-thumb-ph="${t.id}" style="display:${thumb ? "none" : "flex"};">
              <div class="tc-mono">${esc(t.is_internal ? (t.is_private ? "P" : "C") : mono)}</div>
              <div class="tc-mini-lines"><i></i><i></i><i></i></div>
            </div>
            <span class="tc-badge ${t.is_private ? "priv" : ""}">${esc(t.is_private ? "Private" : host)}</span>
          </div>
        </div>
      `;
    }).join("");

    grid.querySelectorAll("[data-card-tab]").forEach(card => {
      const id = Number(card.dataset.cardTab);
      card.onclick = (e) => {
        if (e.target.closest("[data-close-card]") || card.dataset.swiped === "1") return;
        invalidateSearch();
        app.last_results = null;
        app.searching_live = false;
        notifyHasResults();
        setTabsOverlay(false, false);
        send({ type: "switch_tab", id });
      };
      // Live swipe-left/right physics to dismiss a tab card
      let sx = 0, sy = 0, dx = 0, dragging = false, horiz = false;
      card.addEventListener("touchstart", (e) => {
        if (e.touches.length !== 1 || e.target.closest("[data-close-card]")) return;
        sx = e.touches[0].clientX; sy = e.touches[0].clientY; dx = 0;
        dragging = true; horiz = false; card.dataset.swiped = "";
      }, { passive: true });
      card.addEventListener("touchmove", (e) => {
        if (!dragging || e.touches.length !== 1) return;
        const mx = e.touches[0].clientX - sx;
        const my = e.touches[0].clientY - sy;
        if (!horiz) {
          if (Math.abs(mx) > 10 && Math.abs(mx) > Math.abs(my) * 1.25) horiz = true;
          else if (Math.abs(my) > 10) { dragging = false; return; }
          else return;
        }
        dx = mx;
        card.style.transition = "none";
        card.style.transform = `translate3d(${dx}px, 0, 0) rotate(${dx * 0.03}deg)`;
        card.style.opacity = String(Math.max(0.28, 1 - Math.abs(dx) / 260));
      }, { passive: true });
      const endSwipe = () => {
        if (!dragging) return;
        dragging = false;
        if (!horiz) return;
        if (Math.abs(dx) > 96) {
          card.dataset.swiped = "1";
          card.style.transition = "transform 190ms cubic-bezier(0.4,0,1,1), opacity 170ms ease";
          card.style.transform = `translate3d(${dx > 0 ? 340 : -340}px, 0, 0) rotate(${dx > 0 ? 8 : -8}deg)`;
          card.style.opacity = "0";
          setTimeout(() => {
            delete tabThumbs[String(id)];
            send({ type: "close_tab", id });
          }, 160);
        } else {
          card.style.transition = "transform 240ms cubic-bezier(0.22,1.14,0.36,1), opacity 180ms ease";
          card.style.transform = "";
          card.style.opacity = "";
        }
      };
      card.addEventListener("touchend", endSwipe, { passive: true });
      card.addEventListener("touchcancel", endSwipe, { passive: true });
    });
    grid.querySelectorAll("[data-close-card]").forEach(btn => {
      btn.onclick = (e) => {
        e.stopPropagation();
        const id = Number(btn.dataset.closeCard);
        const card = btn.closest(".tab-card");
        if (card) {
          card.style.transition = "transform 180ms cubic-bezier(0.4,0,1,1), opacity 150ms ease";
          card.style.transform = "scale(0.86)";
          card.style.opacity = "0";
          setTimeout(() => {
            delete tabThumbs[String(id)];
            send({ type: "close_tab", id });
          }, 140);
        } else {
          delete tabThumbs[String(id)];
          send({ type: "close_tab", id });
        }
      };
    });
  }

  function applyChrome() {
    document.documentElement.setAttribute("data-theme", app.theme);
    document.documentElement.setAttribute("data-hand", app.hand_mode);
    document.documentElement.setAttribute("data-motion", app.smooth_120fps ? "120" : "off");
    const isHome = !app.compact_dock && !app.game_mode && !app.last_results;
    document.body.classList.toggle("is-home", isHome);
    document.body.classList.toggle("compact-dock", !!app.compact_dock && !app.game_mode);
    document.body.classList.toggle("tabs-open", !!app.tabs_open);
    document.body.classList.toggle("omni-open", !!app.omni_focus);
    document.documentElement.classList.toggle("fs-mode", !!app.fullscreen);
    document.body.classList.toggle("fs-mode", !!app.fullscreen);

    const tabsOv = document.getElementById("tabsOverlay");
    if (tabsOv) {
      tabsOv.classList.toggle("open", !!app.tabs_open);
      tabsOv.setAttribute("aria-hidden", app.tabs_open ? "false" : "true");
    }
    const omniOv = document.getElementById("omniOverlay");
    if (omniOv) {
      omniOv.classList.toggle("open", !!app.omni_focus);
      omniOv.setAttribute("aria-hidden", app.omni_focus ? "false" : "true");
    }

    const active = app.tabs.find(t => t.active);
    const eng = activeEngine();
    document.getElementById("tabCount").textContent = app.tabs.length;
    document.getElementById("blockedBadge").textContent = app.adblock.blocked_count || 0;
    document.getElementById("btnBack").disabled = !(active && active.can_back) && !app.compact_dock && !app.last_results && !app.game_mode;
    document.getElementById("btnGames").classList.toggle("active", !!app.game_mode);
    document.getElementById("btnTabs").classList.toggle("active", !!app.tabs_open);

    const pill = document.getElementById("enginePill");
    if (pill) pill.textContent = eng.is_cairn ? "Cairn" : `!${eng.bang}`;
    const ovPill = document.getElementById("omniOverlayEngPill");
    if (ovPill) ovPill.textContent = eng.is_cairn ? "Cairn" : `!${eng.bang}`;
    const omniIn = document.getElementById("omniInput");
    if (omniIn && active) {
      omniIn.value = active.is_internal ? (app.last_results ? app.last_results.query : "") : active.url;
    }

    if (app.tabs_open) {
      renderTabsGrid();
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
              <strong>${esc(e.name)}</strong> <span class="badge" style="margin-left:4px;">!${esc(e.bang)}</span>
              <div class="sub" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${e.is_cairn ? "Local + Live AI Search (BPTT + WAL)" : esc(e.url_template)}</div>
            </div>
            <div style="display:flex;gap:5px;flex-shrink:0;">
              <button class="btn sm ${e.is_default ? "primary" : ""}" data-use-eng="${esc(e.id)}">${e.is_default ? "Default" : "Use"}</button>
              ${e.builtin ? "" : `<button class="btn sm danger" data-rm-eng="${esc(e.id)}">${ICONS.x}</button>`}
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
    if (abBtn) { abBtn.textContent = app.adblock.enabled ? "ON" : "OFF"; abBtn.classList.toggle("on", !!app.adblock.enabled); }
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
            <button class="switch ${s.enabled ? "on" : ""}" data-toggle-src="${esc(s.id)}">${s.enabled ? "ON" : "OFF"}</button>
          </div>
        `).join("");
        listEl.querySelectorAll("[data-toggle-src]").forEach(b => b.onclick = () => send({ type: "adblock_toggle_source", id: b.dataset.toggleSrc }));
        listEl.scrollTop = prevScroll;
      }
    }

    // Settings readouts
    const syncSwitch = (id, on) => { const b = document.getElementById(id); if (b) { b.textContent = on ? "ON" : "OFF"; b.classList.toggle("on", !!on); } };
    syncSwitch("setHttpsBtn", app.https_only);
    syncSwitch("setStripBtn", app.strip_tracking);
    syncSwitch("setFpBtn", app.anti_fingerprint);
    syncSwitch("setCookiesBtn", app.reject_cookies !== false);
    const loops = (app.search && app.search.recurrent_loops) || 2;
    document.querySelectorAll("[data-loop]").forEach(b => b.classList.toggle("active", Number(b.dataset.loop) === loops));
    document.querySelectorAll("[data-hand]").forEach(b => b.classList.toggle("active", b.dataset.hand === app.hand_mode));
    const docs = (app.search && app.search.documents) || 0;
    const wal = (app.search && app.search.wal_bytes) || 0;
    const ups = (app.search && app.search.recurrent_updates) || 0;
    document.getElementById("walReadout").textContent = `${docs} docs • WAL ${formatBytes(wal)} • ${ups} BPTT learns`;
    document.getElementById("menuMeta").textContent = `Cairn v0.8.0 • ${loops}× BPTT • ${(app.adblock.total_rules || 0).toLocaleString()} rules`;
    renderDownloads();
  }

  window.__CAIRN_DOWNLOADS__ = (dl) => {
    if (dl && typeof dl === "object") {
      app.downloads = dl;
      renderDownloads();
    }
  };

  function renderDownloads() {
    const dl = app.downloads || { items: [], active_count: 0 };
    const items = dl.items || [];
    const active = Number(dl.active_count || 0);
    const done = items.filter(i => i.status === "completed").length;

    const btnSettings = document.getElementById("btnSettings");
    if (btnSettings) btnSettings.classList.toggle("has-dl", active > 0);
    const badge = document.getElementById("dlMenuBadge");
    if (badge) {
      badge.textContent = active > 0 ? `${active} active` : `${items.length}`;
      badge.classList.toggle("shield", active > 0);
    }
    const menuSub = document.getElementById("dlMenuSub");
    if (menuSub) {
      menuSub.textContent = active > 0
        ? `${active} downloading · ${done} saved`
        : (items.length ? `${done} saved · ${items.length} total` : "Queue & saved files");
    }
    const sub = document.getElementById("dlSub");
    if (sub) {
      sub.textContent = active > 0
        ? `${active} active · ${done} completed`
        : (items.length ? `${items.length} item${items.length === 1 ? "" : "s"}` : "0 items");
    }
    const clearBtn = document.getElementById("btnDlClear");
    if (clearBtn) {
      clearBtn.disabled = !items.some(i => i.status !== "queued" && i.status !== "downloading");
    }

    const listEl = document.getElementById("downloadsList");
    if (!listEl) return;
    const key = items.map(i => `${i.id}|${i.status}|${i.downloaded_bytes}|${i.total_bytes}|${i.error}`).join("\n");
    if (key === lastDownloadsKey) return;
    lastDownloadsKey = key;
    const prevScroll = listEl.scrollTop;

    if (!items.length) {
      listEl.innerHTML = `<div class="dl-empty">${ICONS.download}<strong>No downloads yet</strong><span>Tap any download link or paste a file URL above.</span></div>`;
      return;
    }

    listEl.innerHTML = items.map(item => {
      const st = item.status || "queued";
      const dlBytes = Number(item.downloaded_bytes || 0);
      const totBytes = Number(item.total_bytes || 0);
      const pct = totBytes > 0 ? Math.min(100, Math.round((dlBytes / totBytes) * 100)) : 0;
      const isAct = st === "queued" || st === "downloading";
      const host = shortHost(item.url || "");
      const icoCls = st === "completed" ? "done" : (st === "failed" ? "fail" : "");
      const icoSvg = st === "completed" ? ICONS.check : (st === "failed" ? ICONS.alert : ICONS.download);
      let meta = host;
      if (st === "downloading") {
        meta = totBytes > 0
          ? `${formatBytes(dlBytes)} / ${formatBytes(totBytes)} (${pct}%) · ${host}`
          : `${formatBytes(dlBytes)} downloaded · ${host}`;
      } else if (st === "queued") {
        meta = `Queued · ${host}`;
      } else if (st === "completed") {
        meta = `${totBytes > 0 ? formatBytes(totBytes) : formatBytes(dlBytes)} · Saved · ${host}`;
      } else if (st === "failed") {
        meta = `${item.error || "Download failed"} · ${host}`;
      } else if (st === "canceled") {
        meta = `Canceled · ${host}`;
      }
      const progHtml = isAct
        ? `<div class="dl-prog ${totBytes > 0 ? "" : "indet"}"><span style="${totBytes > 0 ? `width:${pct}%` : ""}"></span></div>`
        : "";
      const primaryAct = st === "completed"
        ? `<button class="btn sm primary" data-dl-open="${item.id}">Open</button>`
        : (isAct
            ? `<button class="btn sm" data-dl-cancel="${item.id}">Cancel</button>`
            : `<button class="btn sm" data-dl-retry="${item.id}">Retry</button>`);
      return `
        <div class="dl-item">
          <div class="dl-top">
            <span class="dl-ico ${icoCls}">${icoSvg}</span>
            <div class="dl-info">
              <div class="dl-name">${esc(item.filename)}</div>
              <div class="dl-meta">${esc(meta)}</div>
            </div>
            <div class="dl-actions">
              ${primaryAct}
              <button class="btn sm danger" data-dl-rm="${item.id}" title="Remove">${ICONS.x}</button>
            </div>
          </div>
          ${progHtml}
        </div>
      `;
    }).join("");

    listEl.querySelectorAll("[data-dl-open]").forEach(b => b.onclick = () => send({ type: "open_download", id: Number(b.dataset.dlOpen) }));
    listEl.querySelectorAll("[data-dl-cancel]").forEach(b => b.onclick = () => send({ type: "cancel_download", id: Number(b.dataset.dlCancel) }));
    listEl.querySelectorAll("[data-dl-retry]").forEach(b => b.onclick = () => send({ type: "retry_download", id: Number(b.dataset.dlRetry) }));
    listEl.querySelectorAll("[data-dl-rm]").forEach(b => b.onclick = () => send({ type: "remove_download", id: Number(b.dataset.dlRm) }));
    listEl.scrollTop = prevScroll;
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
    const abOn = !!app.adblock.enabled;
    stage.innerHTML = `
      <div class="topbar">
        <div class="wordmark"><span class="dot ${isPriv ? "priv" : ""}"></span>${isPriv ? "PRIVATE" : "CAIRN"}</div>
        <button class="status-pill" id="homeLoopPill">
          ${abOn ? `<span class="mini-dot"></span>` : ""}${loops}× AI · ${(app.adblock.source_count || 23)} lists
        </button>
      </div>
      <div class="home-wrap rise">
        <div class="home-brand">
          <div class="home-title">${isPriv ? "Private" : "Cairn"}</div>
          <div class="home-sub">${isPriv ? "Zero history saved to recent searches" : "Self-improving search · Pure Rust"}</div>
        </div>
        <div class="search-wrap">
          <form class="search-bar" id="heroForm">
            <button type="button" class="eng-btn" id="heroEngPill">${eng.is_cairn ? "Cairn" : "!" + esc(eng.bang)}</button>
            <input id="heroInput" type="search" enterkeyhint="search" placeholder="Search anything or enter URL" autocomplete="off" spellcheck="false">
            <button class="go-btn" type="submit" title="Search">${ICONS.arrow}</button>
          </form>
          <div class="suggest-box down" id="heroSuggest"></div>
        </div>
        ${(app.recent_searches || []).length ? `
          <div class="recent-row">
            ${(app.recent_searches || []).slice(0, 4).map(q => `<button class="chip" data-q="${esc(q)}">${ICONS.clock}${esc(q)}</button>`).join("")}
          </div>
        ` : ""}
      </div>
    `;
    const heroIn = document.getElementById("heroInput");
    heroIn.onfocus = () => {
      clearTimeout(blurTimer);
      setTyping(true);
      setTimeout(() => heroIn.scrollIntoView({ behavior: "smooth", block: "center" }), 120);
    };
    heroIn.oninput = (e) => requestSuggest("hero", e.target.value);
    heroIn.onblur = () => {
      clearTimeout(blurTimer);
      blurTimer = setTimeout(() => { setSuggestOpen("hero", false); setTyping(false); }, 160);
    };
    document.getElementById("heroEngPill").onclick = () => openSheet("enginesSheet");
    document.getElementById("homeLoopPill").onclick = () => openSheet("settingsSheet");
    document.getElementById("heroForm").onsubmit = (e) => {
      e.preventDefault();
      submitOmnibox(heroIn.value);
    };
    stage.querySelectorAll("[data-q]").forEach(el => el.onclick = () => submitOmnibox(el.dataset.q));
  }

  function renderSearchResults(stage, res) {
    const hits = res.hits || [];
    const ans = res.instant_answer;
    stage.innerHTML = `
      <div class="topbar">
        <div class="wordmark" id="backHome"><span class="dot"></span>CAIRN</div>
        <button class="status-pill" id="toggleLoops">${res.recurrent_loops || 2}× BPTT</button>
      </div>
      <div class="results-wrap">
        ${app.searching_live ? `<div class="live-progress"></div><div class="live-bar"><span class="pulse"></span>Searching live web for "${esc(res.query)}"…</div>` : ""}
        ${ans ? `
          <div class="instant-card rise">
            <div><div class="instant-expr">${esc(ans.expression)}</div><div class="instant-val">${esc(ans.result)}</div></div>
            <button class="btn sm" id="copyInstant">Copy</button>
          </div>
        ` : ""}
        ${(res.spell_suggestions || []).length ? `<div class="chip-row"><span style="font-size:12px;color:var(--muted);padding:6px 2px;">Did you mean:</span>${res.spell_suggestions.map(s => `<button class="chip" data-q="${esc(s.suggestion)}">${esc(s.suggestion)}</button>`).join("")}</div>` : ""}
        ${(res.expanded_terms || []).length ? `<div class="chip-row">${res.expanded_terms.map(t => `<span class="chip">+${esc(t.term)}</span>`).join("")}</div>` : ""}
        ${hits.length === 0 && !ans && !app.searching_live ? `
          <div class="hit rise" style="cursor:default;">
            <div class="hit-title">No results found</div>
            <div class="hit-snip" style="margin-top:6px;">Check your connection or try <button class="chip" data-q="!ddg ${esc(res.query)}">!ddg ${esc(res.query)}</button></div>
          </div>
        ` : ""}
        ${hits.map((h, idx) => {
          const host = shortHost(h.url);
          const initial = (host || "C").charAt(0).toUpperCase();
          const dCls = idx < 6 ? `rise d${idx}` : "";
          return `
          <div class="hit ${dCls}" data-open-url="${esc(h.url)}" data-doc-id="${h.doc_id}" data-qid="${res.query_id}">
            <div class="hit-meta">
              <span class="site-ico">${esc(initial)}</span>
              <span>${esc(host)}</span>
              ${h.learned ? `<span class="learned-pill">Learned</span>` : ""}
            </div>
            <div class="hit-title">${esc(h.title)}</div>
            <div class="hit-snip">${esc(h.snippet)}</div>
            <div class="hit-foot">
              <span class="explain-line">${app.show_explain ? `score ${Number(h.score).toFixed(2)} · Δ${Number(h.recurrent_delta || 0).toFixed(2)}` : ""}</span>
              <div class="rate-group">
                <button class="rate-btn" data-rate="1" data-doc="${h.doc_id}" data-qid="${res.query_id}" title="Boost">${ICONS.up}</button>
                <button class="rate-btn" data-rate="-1" data-doc="${h.doc_id}" data-qid="${res.query_id}" title="Lower">${ICONS.down}</button>
              </div>
            </div>
          </div>`;
        }).join("")}
        ${(res.related_queries || []).length ? `<div class="chip-row" style="margin-top:14px;">${res.related_queries.map(rq => `<button class="chip" data-q="${esc(rq)}">${esc(rq)}</button>`).join("")}</div>` : ""}
      </div>
    `;
    const cp = document.getElementById("copyInstant");
    if (cp && ans) cp.onclick = () => {
      if (navigator.clipboard) navigator.clipboard.writeText(ans.result).catch(() => {});
      cp.textContent = "Copied";
      showToast(`Copied ${ans.result}`);
      setTimeout(() => { cp.textContent = "Copy"; }, 1400);
    };
    document.getElementById("backHome").onclick = () => {
      invalidateSearch();
      app.last_results = null;
      app.searching_live = false;
      notifyHasResults();
      applyChrome();
      render();
    };
    document.getElementById("toggleLoops").onclick = () => openSheet("settingsSheet");
    stage.querySelectorAll("[data-q]").forEach(el => el.onclick = () => submitOmnibox(el.dataset.q));
    stage.querySelectorAll("[data-open-url]").forEach(card => {
      card.onclick = (e) => {
        if (e.target.closest("[data-rate]")) return;
        invalidateSearch();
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
        <div class="gm-title-wrap">
          <div class="gm-title">Games</div>
          <span class="gm-count">${list.length}</span>
        </div>
        <div style="display:flex;gap:6px;">
          <button class="btn sm primary" id="gmAddBtn">+ Add</button>
          <button class="btn sm" id="gmExitBtn">Done</button>
        </div>
      </div>
      <div class="gm-cats">
        ${cats.map(c => `<button class="chip ${app.active_category === c ? "active" : ""}" data-cat="${c}">${c}</button>`).join("")}
      </div>
      <div class="gm-grid">
        ${list.map((g, idx) => `
          <div class="game-tile ${idx < 6 ? `rise d${idx}` : ""}" data-tile-play="${g.id}">
            <div class="tile-cover" style="background:linear-gradient(145deg, ${g.accent_primary}, ${g.accent_secondary});">
              ${esc(g.monogram)}
              <button class="tile-act rm" data-rm-game="${g.id}" title="Remove">${ICONS.x}</button>
              <button class="tile-act fav ${g.favorite ? "on" : ""}" data-fav="${g.id}" title="Favorite">${g.favorite ? ICONS.starFill : ICONS.star}</button>
            </div>
            <div class="tile-body">
              <div class="tile-name">${esc(g.title)}</div>
              <div class="tile-meta"><span>${esc(g.category)}</span>${g.play_count ? `<span>${g.play_count}×</span>` : ""}</div>
            </div>
          </div>
        `).join("")}
        <div class="game-tile tile-add" id="gmAddTile">${ICONS.plus}<span>Add Game URL</span></div>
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
        if (e.target.closest("[data-fav]") || e.target.closest("[data-rm-game]")) return;
        invalidateSearch();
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
    document.querySelectorAll(".sheet-backdrop").forEach(s => {
      s.classList.remove("open");
      const sh = s.querySelector(".sheet");
      if (sh) { sh.style.transition = ""; sh.style.transform = ""; }
    });
    send({ type: "sheet_open", open: false });
  }
  function openSheet(id) {
    closeOmniOverlay(false);
    setTabsOverlay(false, false);
    document.querySelectorAll(".sheet-backdrop").forEach(s => s.classList.remove("open"));
    const bd = document.getElementById(id);
    if (bd) {
      const sh = bd.querySelector(".sheet");
      if (sh) { sh.style.transition = ""; sh.style.transform = ""; }
      bd.classList.add("open");
    }
    send({ type: "sheet_open", open: true });
  }
  function closeSheet(id) {
    const bd = document.getElementById(id);
    if (bd) {
      bd.classList.remove("open");
      const sh = bd.querySelector(".sheet");
      if (sh) { sh.style.transition = ""; sh.style.transform = ""; }
    }
    const anyOpen = [...document.querySelectorAll(".sheet-backdrop")].some(s => s.classList.contains("open"));
    send({ type: "sheet_open", open: anyOpen });
  }

  document.querySelectorAll("[data-close]").forEach(b => b.onclick = () => closeSheet(b.dataset.close));
  document.querySelectorAll(".sheet-backdrop").forEach(bd => bd.onclick = (e) => { if (e.target === bd) closeSheet(bd.id); });

  // Compact bottom omnibox opens the glitch-free full-screen search overlay instead of resizing WebView!
  const omniIn = document.getElementById("omniInput");
  const omniBarTap = document.getElementById("omniBarTap");
  const openFromDock = (e) => {
    if (e.target.closest("#enginePill") || e.target.closest(".go-btn")) return;
    e.preventDefault();
    openOmniOverlay();
  };
  if (omniBarTap) omniBarTap.onclick = openFromDock;
  omniIn.onclick = (e) => { e.preventDefault(); openOmniOverlay(); };
  document.getElementById("omniForm").onsubmit = (e) => {
    e.preventDefault();
    openOmniOverlay();
  };

  const omniModalIn = document.getElementById("omniModalInput");
  const omniClearBtn = document.getElementById("omniClearBtn");
  omniModalIn.oninput = (e) => {
    const val = e.target.value;
    if (omniClearBtn) omniClearBtn.style.display = val.length ? "inline-flex" : "none";
    requestSuggest("modal", val);
  };
  omniClearBtn.onclick = () => {
    omniModalIn.value = "";
    omniClearBtn.style.display = "none";
    renderOmniIdle();
    omniModalIn.focus();
  };
  document.getElementById("omniCancelBtn").onclick = () => closeOmniOverlay(true);
  document.getElementById("omniOverlayForm").onsubmit = (e) => {
    e.preventDefault();
    submitOmnibox(omniModalIn.value);
  };
  document.getElementById("omniOverlayEngPill").onclick = () => openSheet("enginesSheet");
  document.getElementById("enginePill").onclick = () => openSheet("enginesSheet");
  document.getElementById("openEnginesFromSettings").onclick = () => openSheet("enginesSheet");

  // Full-screen Visual Tab Preview Switcher buttons
  document.getElementById("tabsDoneBtn").onclick = () => setTabsOverlay(false, true);
  document.getElementById("tabsNewBtn").onclick = () => {
    invalidateSearch();
    app.last_results = null;
    app.searching_live = false;
    notifyHasResults();
    setTabsOverlay(false, false);
    send({ type: "new_tab" });
  };
  document.getElementById("tabsPrivBtn").onclick = () => {
    invalidateSearch();
    app.last_results = null;
    app.searching_live = false;
    notifyHasResults();
    setTabsOverlay(false, false);
    send({ type: "new_private_tab" });
  };

  document.getElementById("btnBack").onclick = () => {
    if (app.omni_focus) { closeOmniOverlay(true); return; }
    if (app.tabs_open) { setTabsOverlay(false, true); return; }
    if (app.game_mode) { invalidateSearch(); send({ type: "toggle_game_mode", open: false }); return; }
    if (app.compact_dock) { invalidateSearch(); send({ type: "go_back" }); return; }
    if (app.last_results) {
      invalidateSearch();
      app.last_results = null;
      app.searching_live = false;
      notifyHasResults();
      applyChrome();
      render();
      return;
    }
    send({ type: "go_back" });
  };
  document.getElementById("btnTabs").onclick = () => {
    setTabsOverlay(!app.tabs_open, true);
  };
  document.getElementById("btnGames").onclick = () => {
    invalidateSearch();
    closeAllSheets();
    closeOmniOverlay(false);
    setTabsOverlay(false, false);
    setSuggestOpen("omni", false);
    setSuggestOpen("hero", false);
    app.active_category = "All";
    const openNext = !app.game_mode;
    send({ type: "toggle_game_mode", open: openNext });
  };
  document.getElementById("btnAdblock").onclick = () => openSheet("adblockSheet");
  document.getElementById("btnSettings").onclick = () => openSheet("settingsSheet");
  document.getElementById("btnNewTab").onclick = () => {
    invalidateSearch();
    app.last_results = null;
    app.searching_live = false;
    notifyHasResults();
    closeAllSheets();
    send({ type: "new_tab" });
  };
  document.getElementById("btnPrivTab").onclick = () => {
    invalidateSearch();
    app.last_results = null;
    app.searching_live = false;
    notifyHasResults();
    closeAllSheets();
    send({ type: "new_private_tab" });
  };
  document.getElementById("btnTheme").onclick = () => send({ type: "toggle_theme" });
  document.getElementById("btnReload").onclick = () => { closeAllSheets(); send({ type: "reload" }); };
  document.getElementById("btnFwd").onclick = () => { closeAllSheets(); send({ type: "go_forward" }); };
  document.getElementById("btnExplain").onclick = () => { app.show_explain = !app.show_explain; closeAllSheets(); render(); };
  document.getElementById("btnFs").onclick = () => { closeAllSheets(); send({ type: "toggle_fullscreen" }); };
  document.getElementById("btnExitFs").onclick = () => send({ type: "set_fullscreen", value: false });
  document.getElementById("setHttpsBtn").onclick = () => send({ type: "toggle_https_only" });
  document.getElementById("setStripBtn").onclick = () => send({ type: "toggle_strip_tracking" });
  document.getElementById("setFpBtn").onclick = () => send({ type: "toggle_anti_fingerprint" });
  document.getElementById("setCookiesBtn").onclick = () => send({ type: "toggle_reject_cookies" });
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
  document.getElementById("openDownloadsFromSettings").onclick = () => {
    lastDownloadsKey = "";
    renderDownloads();
    openSheet("downloadsSheet");
    if (window.CairnBridge && typeof window.CairnBridge.pollDownloads === "function") {
      window.CairnBridge.pollDownloads();
    }
  };
  document.getElementById("dlAddForm").onsubmit = (e) => {
    e.preventDefault();
    const url = document.getElementById("dlUrlInput").value.trim();
    if (!url) return;
    send({ type: "add_download", url });
    document.getElementById("dlUrlInput").value = "";
  };
  document.getElementById("btnDlFolder").onclick = () => send({ type: "open_downloads_folder" });
  document.getElementById("btnDlClear").onclick = () => send({ type: "clear_completed_downloads" });

  // Touch swipe gestures across dock, omnibox, sheets (with live spring drag), and stage
  (function initSwipeGestures() {
    const dock = document.getElementById("dockWrap");
    const omniForm = document.getElementById("omniForm");
    const stageEl = document.getElementById("stage");

    let dockY = 0, dockX = 0, dockActive = false;
    dock.addEventListener("touchstart", (e) => {
      if (e.touches.length !== 1) return;
      dockX = e.touches[0].clientX;
      dockY = e.touches[0].clientY;
      dockActive = true;
    }, { passive: true });
    dock.addEventListener("touchend", (e) => {
      if (!dockActive || e.changedTouches.length !== 1) return;
      dockActive = false;
      const dx = e.changedTouches[0].clientX - dockX;
      const dy = e.changedTouches[0].clientY - dockY;
      if (dy < -40 && Math.abs(dy) > Math.abs(dx) * 1.4 && !app.tabs_open) {
        setTabsOverlay(true, true);
      }
    }, { passive: true });

    let ox = 0, oy = 0, oActive = false;
    omniForm.addEventListener("touchstart", (e) => {
      if (e.touches.length !== 1) return;
      ox = e.touches[0].clientX;
      oy = e.touches[0].clientY;
      oActive = true;
    }, { passive: true });
    omniForm.addEventListener("touchend", (e) => {
      if (!oActive || e.changedTouches.length !== 1) return;
      oActive = false;
      const dx = e.changedTouches[0].clientX - ox;
      const dy = e.changedTouches[0].clientY - oy;
      if (Math.abs(dx) > 55 && Math.abs(dx) > Math.abs(dy) * 1.8 && app.tabs.length > 1) {
        invalidateSearch();
        app.last_results = null;
        app.searching_live = false;
        notifyHasResults();
        send({ type: "switch_tab_rel", delta: dx < 0 ? 1 : -1 });
      }
    }, { passive: true });

    // Live touch-drag follow for bottom sheets (feels native at 120 Hz!)
    document.querySelectorAll(".sheet-backdrop").forEach(bd => {
      const sheet = bd.querySelector(".sheet");
      if (!sheet) return;
      let startY = 0, startX = 0, dragDy = 0, canDrag = false, vertical = false;
      sheet.addEventListener("touchstart", (e) => {
        if (e.touches.length !== 1) return;
        startY = e.touches[0].clientY;
        startX = e.touches[0].clientX;
        dragDy = 0; vertical = false;
        canDrag = sheet.scrollTop <= 0;
      }, { passive: true });
      sheet.addEventListener("touchmove", (e) => {
        if (!canDrag || e.touches.length !== 1) return;
        const dy = e.touches[0].clientY - startY;
        const dx = e.touches[0].clientX - startX;
        if (dy <= 0 && !vertical) { canDrag = false; return; }
        if (!vertical && dy > 8 && dy > Math.abs(dx) * 1.2) vertical = true;
        if (!vertical) return;
        dragDy = Math.max(0, dy);
        sheet.style.transition = "none";
        sheet.style.transform = `translate3d(0, ${dragDy}px, 0)`;
      }, { passive: true });
      const endDrag = () => {
        if (!canDrag) return;
        canDrag = false;
        if (!vertical) return;
        if (dragDy > 82) {
          closeSheet(bd.id);
        } else {
          sheet.style.transition = "transform 240ms cubic-bezier(0.22,1.14,0.36,1)";
          sheet.style.transform = "translate3d(0, 0, 0)";
        }
      };
      sheet.addEventListener("touchend", endDrag, { passive: true });
      sheet.addEventListener("touchcancel", endDrag, { passive: true });
    });

    if (stageEl) {
      let sx = 0, sy = 0, edge = false;
      stageEl.addEventListener("touchstart", (e) => {
        if (e.touches.length !== 1) return;
        sx = e.touches[0].clientX;
        sy = e.touches[0].clientY;
        edge = sx <= 32;
      }, { passive: true });
      stageEl.addEventListener("touchend", (e) => {
        if (!edge || e.changedTouches.length !== 1) return;
        edge = false;
        const dx = e.changedTouches[0].clientX - sx;
        const dy = e.changedTouches[0].clientY - sy;
        if (dx > 64 && Math.abs(dx) > Math.abs(dy) * 2.0) {
          if (app.game_mode) {
            invalidateSearch();
            send({ type: "toggle_game_mode", open: false });
          } else if (app.last_results) {
            invalidateSearch();
            app.last_results = null;
            app.searching_live = false;
            notifyHasResults();
            applyChrome();
            render();
          }
        }
      }, { passive: true });
    }
  })();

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
