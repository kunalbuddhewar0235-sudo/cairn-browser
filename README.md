# Cairn Browser v0.2.0

A simple, one-handed, pure dark/light desktop web browser built in **100% safe Rust beta** (`rustc 1.102.0-beta.3`, `edition = "2024"`, `#![forbid(unsafe_code)]`), powered directly by **[Cairn Search v0.2.0](https://github.com/kunalbuddhewar0235-sudo/cairn-search)** with built-in **post-quantum `rustls` (`aws-lc-rs`) TLS 1.3/1.2**.

All source code in this repository is pure `.rs` Rust — zero standalone HTML/CSS/JS files. Native web rendering and WebGL HTML5 games run through the OS WebView (`tao` + `wry` / WebKit2GTK on Linux, WebView2 on Windows, WKWebView on macOS).

## Features

- **Integrated Cairn Search v0.2 (Fast, Self-Improving, Zero OpenSSL)**:
  - Embedded `cairn-search` with `features = ["rustls-tls"]` (`rustls` + `aws-lc-rs` post-quantum key exchange, strict `webpki-roots` verification).
  - **Append-only checksummed WAL** for O(1) click/rating/reset persistence (no full snapshot rewrite on every click) with explicit **`Compact`** button in Settings and automatic compaction past `4 MiB`.
  - **Retrieval candidate cache + Top-K partial sort** for fast result ranking and opening links.
  - **XML sitemap discovery + conditional GET (`ETag` / `If-Modified-Since` → `304 Not Modified`)** when crawling.
  - **BK-tree + trigram fuzzy index** powering real-time debounced autocomplete dropdowns in both the hero search bar and bottom omnibox.
  - **Instant Answers** (calculator & physical unit conversions like `2 + 2 * 10` or `10 km to mi`) rendered inline as you type and in results with one-click Copy.
  - Full search operators (`"exact phrase"`, `-exclude`, `OR`, `site:`, `inurl:`, `intitle:`, `filetype:`, `prefix*`), click/dwell learning, and 👍/👎 feedback.
- **Multi-Search-Engine Support & `!bang` Shortcuts**:
  - Includes **10 built-in engines**: Cairn Search (default), DuckDuckGo (`!ddg`), Brave (`!br`), Startpage (`!sp`), Wikipedia (`!w`), GitHub (`!gh`), Google (`!g`), Kagi (`!k`), Bing (`!b`), and Mojeek (`!mj`).
  - Tap the **Engine pill** (`Cairn ▾`) next to the omnibox to switch defaults or **`+ Add Custom Search Engine`** with any safe URL template containing `{query}`.
  - Type `!bang query` directly in the omnibox (e.g. `!ddg rust`, `!mdn webgl`) with live `!bang` autocomplete hints.
- **Safety & Privacy Guards**:
  - **URL Safety Validation**: Blocks `javascript:`, `vbscript:`, `data:`, `file:`, and `blob:` schemes in the omnibox, navigation handler, and `+ Add Game` / `+ Add Engine`, and displays warnings for internationalized punycode (`xn--`) homograph domains.
  - **HTTPS-Only Mode** (auto-upgrades `http://` → `https://`, skips loopback `localhost`/`127.0.0.1`/`[::1]`), **Tracking Parameter Stripping** (`utm_*`, `fbclid`, `gclid`), and **DNT / GPC Anti-Fingerprint** headers/properties — all toggleable in Settings.
  - **Private Tabs (`🕶 Private`)**: Never record queries into recent searches; **`Clear Data`** closes all private tabs and wipes recent searches.
- **Pure Dark & Pure Light Mode**: True OLED `#000000` pure dark and `#FFFFFF` pure light themes with one-tap toggle and smooth crossfades.
- **One-Handed Bottom Thumb Dock & Tabs**: Address/search bar, engine switcher, autocomplete dropdown, Back/Forward/Reload, Tabs drawer (`+ New`, `🕶 Private`, switch, close), Game Mode, Adblock shield, Theme toggle, and Settings all sit in the bottom thumb zone (alignable **Left**, **Center**, or **Right**).
- **Smooth Animations up to 120 FPS**: Rust spring-damper physics (`8.333 ms` target frame step) paired with GPU-composited `transform`/`opacity` transitions and a live real-time `FPS` readout.
- **Unified Multi-Source Adblocker (`23` Open-Source Filter Lists)**:
  - Aggregates, deduplicates, and merges **all major open-source adblocker & privacy ecosystems** — **EasyList**, **EasyPrivacy**, **Fanboy** (Annoyance, Social, Cookie Monster), **uBlock Origin** (Filters, Privacy, Badware, Resource Abuse, Quick Fixes, Unbreak), **AdGuard** (Base, Tracking, Social, Mobile, Annoyances), **Peter Lowe's Ad & Tracking List**, **StevenBlack Unified Hosts**, **Dan Pollock's Hosts**, **OISD Big**, **HaGeZi Multi PRO**, **Abuse.ch URLHaus Malware Domains**, and **NoCoin Crypto-Miners**.
  - Ships with a built-in curated seed list for instant offline blocking, plus one-click **`Sync ALL 23 Filter Lists`** (and `--sync-adblock` CLI).
  - Applies top-level navigation blocking in Rust, native WebKit2GTK `UserStyleSheet` cosmetic CSS hiding (`##selector`), document-start `fetch` / `XMLHttpRequest` / `sendBeacon` subresource blocking with live shield counter updates, and exports WebKit Content Blocker JSON (`--export-adblock-json`).
  - *Note*: Only open-source public filter lists are aggregated (respecting each list's license attribution). For 120 FPS startup, the JS subresource interceptor embeds the top 8,000 domains while the full merged domain set runs in Rust.
- **Separate Steam-Like Web Game Mode**:
  - Dedicated tile-based game library with hero spotlight banner, category filters (`All`, `Favorites`, `Recent`, `Puzzle`, `Strategy`, `Action`, `Arcade`, `Sim`, `Custom`), hover spring scale/elevation, favorites (`★`), remove (`×`), play counts, and instant launch.
  - **`+ Add Game`** sheet lets you **paste any URL or link** (safety-validated); Cairn automatically fetches its `<title>` and `<meta description>` and creates a persistent tile.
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
cargo run --release -- --sync-adblock                                           # Download & merge all 23 live filter lists
cargo run --release -- --adblock-check https://ads.doubleclick.net/pixel.js
cargo run --release -- --export-adblock-json rules.json
cargo run --release -- --list-engines                                           # Show built-in & custom engines + !bangs
cargo run --release -- --add-engine MDN mdn "https://developer.mozilla.org/en-US/search?q={query}"
cargo run --release -- --answer "2 + 2 * 10"                                    # Instant calculator / unit conversion
cargo run --release -- --suggest "ex"                                           # BK-tree autocomplete suggestions
cargo run --release -- --add-game https://play2048.co/ --category Puzzle
cargo run --release -- --list-games
cargo run --release -- --benchmark-120fps                                       # Verify 120 Hz (8.333 ms) spring pacing
cargo run --release -- --headless-self-test
```

## Project Layout

- `src/main.rs` — `tao` + `wry` multi-tab desktop host, 120 Hz animation loop, native fullscreen, safety/privacy guards, WebKit `UserStyleSheet` cosmetic blocking, IPC bridge, and CLI tools
- `src/engines.rs` — multi-search-engine registry (`10` built-ins + custom `{query}` engines + `!bang` routing + URL safety checks)
- `src/adblock.rs` — unified pure-Rust ABP/uBlock/hosts parser, 23-source concurrent aggregator, subresource JSON & WebKit Content Blocker exporter
- `src/games.rs` — persistent Steam-like game library with URL safety checks & auto metadata fetching
- `src/motion.rs` — 120 FPS spring-damper physics engine and frame-pacing benchmark
- `src/state.rs` — tabs, private tabs, navigation history, pure dark/light theme, one-handed alignment, HTTPS-only/tracking-strip/DNT prefs, and omnibox safety router
- `src/chrome.rs` — pure-Rust generated UI shell (`cairn://shell`)
