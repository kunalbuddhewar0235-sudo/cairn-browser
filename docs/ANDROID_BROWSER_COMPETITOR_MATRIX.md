# Android Browser Competitor Research & Comparison Matrix

> **Purpose:** Synthesize the strongest mobile browser patterns from 9 competitors into one coherent, independent, pure-Rust **Cairn Browser** experience on Android — without cloning any single browser or claiming unimplemented OS/engine features.

## Detailed Comparison Matrix

| Feature Area | Safari (iOS 26 ref.) | Chrome | Samsung Browser | Firefox | Brave | Edge | Opera | Vivaldi | DuckDuckGo | **Cairn Browser (v0.15.0 Target)** |
|---|---|---|---|---|---|---|---|---|---|---|
| **Primary Engine** | WebKit | Blink | Blink | Gecko | Blink | Blink | Blink | Blink | Android WebView | **CairnEngine (pure Rust)** |
| **Toolbar Layouts** | Compact / Bottom / Top | Top / Bottom opt-in | Bottom toolbar + customizable | Top / Bottom | Top / Bottom | Bottom toolbar | Bottom nav bar | Top / Bottom | Top / Bottom | **Compact / Bottom / Top + Auto-Hide** |
| **Scroll Auto-Hide** | Yes (collapsing pill) | Yes | Yes | Yes | Yes | Yes | Yes | Optional | No | **Yes (non-game, thresholded)** |
| **Theme & Accent** | Light / Dark / System | Light / Dark / System | Light / Dark / High-contrast | Light / Dark / System | Light / Dark / System | Light / Dark / System | Light / Dark | Custom themes & accents | Light / Dark | **Dark / Light / System + 5 Accents** |
| **Start Page / Speed Dial** | Modular Start Page + Edit | Discover + Shortcuts | Quick Access | Shortcuts + Recent | Top Sites + Stats | Feed + Quick Links | **Speed Dial** | Speed Dial folders | Clean minimal | **Modular Start Page (toggle + reorder + Privacy card + BG presets)** |
| **Tab Overview & Groups** | Thumbnails + Groups + Pinned | Grid + Groups + Search | Grid + Secret mode | Tray + Inactive auto-fold | Grid + Groups | Grid + Workspaces | Carousel/Grid | **Stacks/Groups + Clone + Lock/Search** | Fire-clear tabs | **Grid/List + Thumbnails + Groups + Pin/Lock/Duplicate/Search + Closed** |
| **Private Browsing** | Isolated group | Incognito | Secret mode | Private | Private + Tor (desktop) | InPrivate | Private | Private | Default ephemeral | **Isolated Private Tabs + One-tap Close** |
| **Customizable Page Menu** | **Yes (`Customize Menu`)** | Fixed 3-dot | **Customize menu** | Fixed | Fixed | Customizable | Menu | Menu | Minimal | **Yes (`cairn://menu` + pinned quick actions)** |
| **Reader Mode** | **Yes (clean + TOC)** | Simplified view | Yes | **Yes** | Speedreader | **Immersive Reader** | Reader | Reader | No | **Yes (pure-Rust DOM extraction `cairn://reader`)** |
| **Ad & Tracker Blocking** | Content blockers / ITP | Limited | Extension-based | ETP + uBlock add-on | **Shields (built-in)** | Basic | Built-in | Built-in | **Tracker Radar** | **25-source Rust Shield + per-site controls** |
| **Video Assistant** | Native controls / PiP | Standard | **Video Assistant (gestures, speed, PiP)** | Standard | **Background play / PiP** | Standard | Pop-out | Standard | Standard | **Cairn Video Assistant HUD (play/pause, seek, speed, mute, captions; OS PiP/brightness limited without Java)** |
| **Web Gaming Hub** | No | No | No | No | No | Gaming feed | GX corner | No | No | **Yes (9 curated games, custom URLs, logos, Game Mode, perf HUD, pad)** |
| **Search Providers** | Limited set | Selectable | Selectable | **Fully customizable** | Selectable | Selectable | Selectable | **Fully customizable** | DDG fixed | **Cairn Search + Google/Bing/DDG/Brave/Startpage/Ecosia/Wiki/GH/Kagi/Mojeek + Custom** |
| **Download Manager** | Sheet | Full | Full | Good | Full | Good | Full | Full | Basic | **Progress, speed, size, pause/resume, cancel, retry, delete, clear** |
| **WebGPU / WebGL2** | WebGL2 + WebGPU (Metal) | WebGL2 + WebGPU (Vulkan) | WebGL2 + WebGPU | WebGL2 + WebGPU | WebGL2 + WebGPU | WebGL2 + WebGPU | WebGL2 + WebGPU | WebGL2 + WebGPU | WebView-dependent | **Pure-Rust WebGL 1/2 GLSL-VM + naga/wgpu Vulkan WebGPU (w/ bind groups, cache, destroy, lost)** |
| **Widevine DRM / OS PiP** | Yes (OS) | Yes (OS) | Yes (OS) | Yes (OS) | Yes (OS) | Yes (OS) | Yes (OS) | Yes (OS) | Yes (OS) | **No — honest pure-Rust `NativeActivity` limit (`ClearKey` AES-128-CTR works)** |

## Synthesized Feature Selection for Cairn Browser

- **From Safari:** `Compact / Bottom / Top` toolbar modes, high-contrast rounded pill hierarchy, modular Start Page with hide/reorder & Privacy Report, customizable `Page Menu`, Reader Mode, Tab Group clarity.
- **From Chrome:** Unified omnibox (URL vs search detection, suggestions from history/bookmarks/open tabs), Tab Search, Loading progress bar.
- **From Samsung Internet:** Thumb-zone bottom bar ergonomics, **Cairn Video Assistant** fullscreen control HUD (playback speed, seek, mute, captions, landscape toggle).
- **From Firefox:** Fully customizable search engine registry (now including **Ecosia**), strong privacy controls, clean reader typography.
- **From Brave:** Built-in 25-source Ad & Tracker Shield with per-site toggles and Privacy Report telemetry on Home.
- **From Edge:** Reading List, History panel, Download progress/retry/pause/resume productivity controls.
- **From Opera:** Fast Speed Dial / Favorites grid on Start Page and dedicated gaming launcher hub.
- **From Vivaldi:** Power-user tab controls (Pin, Lock, Duplicate, Tab Groups, Close Others/All, Grid vs List view) + accent colors.
- **From DuckDuckGo:** Simple zero-clutter defaults, private tab isolation, one-tap tracking/data cleanup.

## Honest Engine & Platform Distinction

All 9 competitors ship Chromium/Blink, Gecko, or WebKit wrapped in native Android Java/Kotlin or iOS Swift/Obj-C frameworks. Cairn deliberately ships an **independent pure-Rust `CairnEngine` + `NativeActivity`** (`android:hasCode="false"`). Features that strictly require Android Java/Kotlin APIs (OS Picture-in-Picture, `MediaSessionCompat` lock-screen controls, `AudioManager` system volume, `WindowManager` brightness, `ClipboardManager`, `SpeechRecognizer`, Widevine CDM) or real Android hardware validation (Nothing Phone 3a / Snapdragon / Dimensity / Exynos / Tensor) are explicitly flagged in diagnostics rather than fabricated.
