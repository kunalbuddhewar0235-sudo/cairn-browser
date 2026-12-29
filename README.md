# Cairn Browser

A simple, one-handed, pure dark/light desktop web browser built in **100% safe Rust beta** (`rustc 1.102.0-beta.3`, `edition = "2024"`, `#![forbid(unsafe_code)]`), powered directly by **[Cairn Search](https://github.com/kunalbuddhewar0235-sudo/cairn-search)**.

All source code in this repository is pure `.rs` Rust — zero standalone HTML/CSS/JS files. Native web rendering and WebGL HTML5 games run through the OS WebView (`tao` + `wry` / WebKit2GTK on Linux, WebView2 on Windows, WKWebView on macOS).

## Features

- **Integrated Self-Improving Search**: Embeds `cairn-search` directly. Clicking results or rating 👍/👎 trains Cairn's pairwise online Learning-to-Rank model and expands future queries automatically.
- **Pure Dark & Pure Light Mode**: True OLED `#000000` pure dark and `#FFFFFF` pure light themes with one-tap toggle and smooth crossfades.
- **One-Handed Bottom Thumb Dock & Tabs**: Address/search bar, Back/Forward/Reload, Tabs drawer badge (`+`, switch, close), Game Mode, Adblock shield, Theme toggle, and Settings all sit in the bottom thumb zone (alignable **Left**, **Center**, or **Right**).
- **Smooth Animations up to 120 FPS**: Rust spring-damper physics (`8.333 ms` target frame step) paired with GPU-composited `transform`/`opacity` transitions and a live real-time `FPS` readout.
- **Unified Multi-Source Adblocker (`23` Open-Source Filter Lists)**:
  - Aggregates, deduplicates, and merges **all major open-source adblocker & privacy ecosystems** — **EasyList**, **EasyPrivacy**, **Fanboy** (Annoyance, Social, Cookie Monster), **uBlock Origin** (Filters, Privacy, Badware, Resource Abuse, Quick Fixes, Unbreak), **AdGuard** (Base, Tracking, Social, Mobile, Annoyances), **Peter Lowe's Ad & Tracking List**, **StevenBlack Unified Hosts**, **Dan Pollock's Hosts**, **OISD Big**, **HaGeZi Multi PRO**, **Abuse.ch URLHaus Malware Domains**, and **NoCoin Crypto-Miners**.
  - Ships with a built-in curated seed list for instant offline blocking, plus one-click **`Sync ALL 23 Filter Lists`** (and `--sync-adblock` CLI).
  - Applies top-level navigation blocking in Rust, native WebKit2GTK `UserStyleSheet` cosmetic CSS hiding (`##selector`), document-start `fetch` / `XMLHttpRequest` / `sendBeacon` subresource blocking with live shield counter updates, and exports WebKit Content Blocker JSON (`--export-adblock-json`).
  - *Note on proprietary data*: Only open-source public filter lists are aggregated (respecting each list's license attribution); closed/proprietary vendor databases cannot be bundled or copied.
- **Separate Steam-Like Web Game Mode**:
  - Dedicated tile-based game library with hero spotlight banner, category filters (`All`, `Favorites`, `Recent`, `Puzzle`, `Strategy`, `Action`, `Arcade`, `Sim`, `Custom`), hover spring scale/elevation, favorites (`★`), remove (`×`), play counts, and instant launch.
  - **`+ Add Game`** sheet lets you **paste any URL or link**; Cairn automatically fetches its `<title>` and `<meta description>` and creates a persistent tile.
  - **Fullscreen Mode**: Click `⛶` or `Play Fullscreen` (or press `F11` while playing any game; press `Esc` or click `Exit` to return cleanly).

## Linux Prerequisites

```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev pkg-config
```

## Build & Run

```bash
# Run unit tests & clippy on Rust beta
cargo clippy --all-targets -- -D warnings
cargo test --all-targets

# Launch the native desktop browser
cargo run --release

# CLI utilities & diagnostics
cargo run --release -- --sync-adblock                  # Download & merge all 23 live filter lists
cargo run --release -- --adblock-check https://ads.doubleclick.net/pixel.js
cargo run --release -- --export-adblock-json rules.json
cargo run --release -- --add-game https://play2048.co/ --category Puzzle
cargo run --release -- --list-games
cargo run --release -- --benchmark-120fps              # Verify 120 Hz (8.333 ms) spring pacing
cargo run --release -- --headless-self-test
```

## Project Layout

- `src/main.rs` — `tao` + `wry` multi-tab desktop host, 120 Hz animation loop, native fullscreen, WebKit `UserStyleSheet` cosmetic blocking, IPC bridge, and CLI tools
- `src/adblock.rs` — unified pure-Rust ABP/uBlock/hosts parser, 23-source concurrent aggregator, subresource JSON & WebKit Content Blocker exporter
- `src/games.rs` — persistent Steam-like game library with auto URL metadata fetching
- `src/motion.rs` — 120 FPS spring-damper physics engine and frame-pacing benchmark
- `src/state.rs` — tabs, navigation history, pure dark/light theme, one-handed alignment, and Cairn Search omnibox router
- `src/chrome.rs` — pure-Rust generated UI shell (`cairn://shell`)
