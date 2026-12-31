# Cairn Browser — Independent Rust Web Rendering Engine Implementation Log

Branch: `feat/cairn-rust-engine` (branched from `main` at `f2ce573`; **not merged to `main`**)
Toolchain: `rustc 1.102.0-beta.3 (1b0df7e23 2026-12-26)`, Rust Edition `2024`
Targets: `x86_64-unknown-linux-gnu` (host/CI) & `aarch64-linux-android` (Android API 26–35, 16 KB page aligned)

## Repository Audit Summary

1. **Existing Pure-Rust Modules Preserved:**
   - `src/adblock.rs` (1,406 LOC) — unified 23-source ABP/uBlock/hosts adblocker
   - `src/downloads.rs` (508 LOC) — persistent download queue & URL safety checks
   - `src/engines.rs` (263 LOC) — multi-search-engine registry with `!bang` routing
   - `src/games.rs` (406 LOC) — Steam-like persistent Game Mode library
   - `src/motion.rs` (210 LOC) — 120 FPS critically-damped spring motion engine
   - `src/shield.rs` (550 LOC) — YouTube/cookie-rejection script rules (`with_ipc = false`)
   - `src/state.rs` (656 LOC) — tabs, history, private tabs, pure dark/light theme, omnibox classifier
   - `cairn-search` v0.6.0 (`0b81cdf`) — self-improving search engine with `rustls` PQ TLS
   - Added: `src/bookmarks.rs` — persistent bookmarks store (`bookmarks.json`) with URL safety validation
   - Preserved `src/chrome.rs` on disk / library export (legacy shell HTML string; unused by the new engine host)
2. **Prohibited Dependencies Removed (Priority 1):**
   - Removed `wry`, `tao`, `gtk`, `webkit2gtk` (and all transitive GTK/WebKit2GTK/JavaScriptCore/libsoup crates) from `Cargo.toml`.
   - Deleted `android-core/` (`jni = "0.21.1"` + 22 `Java_dev_cairn_browser_MainActivity_*` JNI exports).
   - Deleted `android/src/dev/cairn/browser/MainActivity.java` (1,781 LOC Java WebView host).
   - Deleted `android/build_apk.sh` (`javac` + `d8` -> `classes.dex` pipeline).
   - Replaced with `android:hasCode="false"` pure-Rust `android.app.NativeActivity` (`android/AndroidManifest.xml` + `android/build_native_apk.sh` + `crates/cairn-android/`).
   - Verified `cargo tree --workspace`: **zero** `wry`, `tao`, `webkit2gtk`, `gtk`, `jni`, `servo`, `html5ever`, `selectors`, `stylo`, `mozjs`, `v8`, `chromium`, `cef`, `gecko`, `javascriptcore`, or `soup` on host.
3. **Honest Transitive Dependency Disclosures:**
   - `cairn-android` (ARM64 target only): `android-activity 0.6.2` pulls in `jni v0.22.5` internally for Android platform glue (e.g. `show_soft_input`). Our code has **zero** `jni` dependency, **zero** Java/Kotlin source, **zero** `classes.dex`, and **zero** `Java_*` ELF exports (`ANativeActivity_onCreate` and `android_main` only).
   - `rustls` (via `cairn-search` and `cairn-net`): uses `aws-lc-rs` / `aws-lc-sys` strictly for TLS 1.2/1.3 post-quantum cryptography, NOT as a browser engine or app FFI bridge.
   - `unsafe` isolation: every crate except the single `#[cfg(target_os = "android")]` `ANativeWindow` pixel-blit helper in `crates/cairn-android/src/lib.rs` compiles with `#![forbid(unsafe_code)]`.

## Priority Status Tracker

| Priority | Scope | Implemented | Compiling | Unit Tested | WPT Tested | Android Built | Device Tested |
|---|---|---|---|---|---|---|---|
| P1 | Remove WebView/Wry/GTK/JNI/Java | Yes | Yes | Yes (`cargo tree` clean) | N/A | Yes (0 `classes.dex`) | N/A |
| P2 | Rust-native Android `NativeActivity` | Yes (core loop, touch scroll/tap, basic key input, LowMemory tab suspend) | Yes | Host helper only | N/A | Yes (`minSdkVersion=26`) | **No** (no device in VM) |
| P3 | HTML5 parser, DOM, events, forms, Shadow DOM, CustomElements, observers | Yes (standards-oriented subset) | Yes | Yes (3/3) | Yes (subset) | Yes | **No** |
| P4 | CSS parser, cascade, vars, `@media`, Flex/Grid/Block layout | Yes (via custom CSS engine + `taffy 0.17.0`) | Yes | Yes (3/3) | Yes (subset) | Yes | **No** |
| P5 | Boa JS runtime, DOM bindings, event loop, timers, Promises | Yes (`boa_engine 0.22.0` + classic scripts) | Yes | Yes (1/1) | Yes (subset) | Yes | **No** |
| P6 | Networking, TLS 1.2/1.3, Cookies, CORS, CSP, Cache, WebSocket | Yes (HTTP/1.1 + `rustls` + pure-Rust gzip/deflate/br + RFC 6455 codec) | Yes | Yes (3/3) | Yes (subset) | Yes | **No** |
| P7 | Graphics, display list, partial dirty rect, `tiny-skia`, `image`, Canvas 2D | Yes (software RGBA rasterizer + Canvas 2D subset) | Yes | Yes (1/1) | Yes (subset) | Yes | **No** |
| P8 | WebGL 1/2, WebGPU, WebAssembly | **Partial** (`wgpu 31.0.1` gated behind `gpu-vulkan` feature; WebGL/Wasm not implemented) | Default features only (`gpu-vulkan` not compiled here) | Honest capability check only | Honest check only | No (`gpu-vulkan` off) | **No** |
| P9 | Audio, Video, WebVTT, MSE, DRM | **Partial** (state machine, seeking, WebVTT parser, `SourceBuffer` eviction; no HW decoder; DRM explicitly unsupported) | Yes | Yes (2/2) | Yes (honest DRM check) | Yes | **No** |
| P10 | Cairn Browser integration (tabs, search, bookmarks, adblock, downloads, themes, Game Mode) | Yes (CLI/headless host + Android NativeActivity shell pages) | Yes | Yes (18/18) | Yes | Yes (basic Home/Tabs/Search/Games/Compat views) | **No** |
| P11 | WPT compat suite, workspace checks, ARM64 APK | Yes | Yes | 41/41 total tests | 7/7 in `tests/wpt_compat.rs` | Yes (signed, 16 KB aligned) | **No** |

## Verification Results (Exact Outputs)

- `cargo fmt --all -- --check`: **Not run** — `rustfmt` component is not installed for `beta-x86_64-unknown-linux-gnu` in this VM.
- `cargo check --workspace --all-targets`: **Passed** (0 errors).
- `cargo clippy --workspace --all-targets -- -D warnings`: **Passed** (0 errors, 0 warnings).
- `cargo test --workspace`: **Passed — 41/41 tests (0 failed, 0 ignored)**:
  - `cairn-browser` lib: 18/18 passed (includes new `bookmarks` test)
  - `tests/wpt_compat.rs`: 7/7 passed
  - `cairn-compat`: 2/2 passed
  - `cairn-css`: 2/2 passed
  - `cairn-dom`: 3/3 passed
  - `cairn-engine`: 1/1 passed
  - `cairn-gfx`: 1/1 passed
  - `cairn-js`: 1/1 passed
  - `cairn-layout`: 1/1 passed
  - `cairn-media`: 2/2 passed
  - `cairn-net`: 3/3 passed
  - `cairn-android` host lib: 0 tests (builds cleanly)
- `cargo run -- --headless-self-test`: **Passed**
  - `SELF-TEST OK | engine=CairnEngine 0.9.0 | tls=rustls + aws-lc-rs (built-in TLS 1.3/1.2, post-quantum) | ua=Mozilla/5.0 (Linux; x86_64) CairnEngine/0.9.0 CairnBrowser/0.9.0`
  - `cmds=7 scripts=1 console=["microtask-ok"] pixels=921600 bytes | adblock_sources=23 blocked_test=true`
  - `engines=10 games=8 bookmarks=1 downloads=0 | 120Hz capacity=967742 FPS`
- `cargo run -- --render-html demo.html --out demo.ppm --width 640 --height 360`: **Passed** (`691,215` bytes P6 PPM, 178 unique sampled anti-aliased RGB colors).
- `./android/build_native_apk.sh`: **Passed**
  - Artifact: `android/build/CairnBrowser-v0.9.0-native-arm64.apk` (**gitignored build output**)
  - Size: `16,916,997` bytes (`libcairn_browser.so`: `16,893,376` bytes uncompressed)
  - SHA-256: `710b0738b404b500edfd7879cb724c53e9b0a9e14e996d75b36c0ce846b2d510`
  - Contents: 7 files (`AndroidManifest.xml`, `ic_launcher.xml`, `resources.arsc`, `lib/arm64-v8a/libcairn_browser.so`, `META-INF/*`) — **ZERO `classes.dex`**
  - `aapt2 dump badging`: `package='dev.cairn.browser' versionCode='10' versionName='0.9.0' minSdkVersion='26' targetSdkVersion='35' launchable-activity='android.app.NativeActivity'`
  - `zipalign -c -P 16 4`: **OK**; all 3 ELF `LOAD` segments aligned to `0x4000` (16 KB)
  - `apksigner verify --verbose`: **Verified** (v2 = true, v3 = true, existing `android/cairn-release.keystore`)
  - ELF `NEEDED`: `libandroid.so`, `libdl.so`, `liblog.so`, `libm.so`, `libc.so` (zero `libwebkit`/`libwebview`/`libjvm`)
  - ELF exports: `ANativeActivity_onCreate`, `android_main` (zero `Java_*` exports)

## Bugs Caught and Fixed During Validation

1. `crates/cairn-css/src/parser.rs`: `strip_comments` pushed raw bytes (`b as char`) inside quoted CSS strings, corrupting multi-byte UTF-8 (e.g. `content: "★"`). Fixed to decode full UTF-8 scalar values.
2. `crates/cairn-dom/src/node.rs`: `DomDocument::descendants` recorded children inside the reversed-stack push loop, returning siblings in reverse document order (breaking `<p>` ordering and `get_elements_by_tag_name("input")[0]` form validation). Fixed to emit nodes on `pop()`.
3. `crates/cairn-layout/src/lib.rs`: Updated to `taffy 0.17.0` APIs (`LayoutInput`/`LayoutOutput`, associated alignment constants, `LengthPercentageAuto` for `min_size`/`max_size`).
4. `crates/cairn-net/src/lib.rs`: Switched to `rustls::ClientConfig::builder_with_provider` (zero deprecation warnings), fixed `ParsedUrl::resolve` `Option`, added `RawHttpResponse` alias for clippy.
5. `crates/cairn-android/src/lib.rs` & build config: Fixed `android_main` Rust ABI for `android-activity 0.6.2`, `guard.stride()` type (`usize`), `window` borrow across `render_frame`, and raised `minSdkVersion` / NDK API level to `26` for `libnativewindow.so`.
6. `src/bookmarks.rs`: Switched `cairn_search::json::Json::Object` usage to `BTreeMap` and `UrlSafetyReport::warning`.

## Remaining Engineering Work (Honest Gaps)

- **Physical Android ARM64 testing:** No Android phone/emulator is attached to this VM, so launch, rendering, touch responsiveness, soft-keyboard IME, and network browsing have **not** been device-tested yet.
- **Full real-world web compatibility:** HTML5 adoption-agency algorithm, full CSS Grid/float/bidi/complex text shaping (HarfBuzz-class), nested `<iframe>` browsing contexts, CSS animations/transitions ticking per frame, and full ES module graph loading are not yet implemented.
- **JavaScript/Web APIs:** `fetch` is currently synchronous under the Promise wrapper; `XMLHttpRequest`, Web Workers, full `MutationObserver`/`ResizeObserver`/`IntersectionObserver` dispatch into JS callbacks, and full DOM `querySelector` selector engine in JS remain to be completed.
- **Networking:** HTTP/2 and HTTP/3 (QUIC) are not yet implemented (currently HTTP/1.1 + `rustls` TLS 1.2/1.3).
- **Graphics & Compute:** Vulkan GPU compositing (`gpu-vulkan` / `wgpu`) was not compiled/tested in this build; Canvas 2D is a subset; **WebGL 1/2**, **WebGPU**, and **WebAssembly** are not yet implemented.
- **Media & DRM:** Native Android `MediaCodec`/`AAudio` hardware decoding and audio sync are not wired yet. DRM (Widevine/PlayReady/FairPlay) is unsupported and honestly reported as such.
- **Android UI feature parity:** `cairn-android` currently renders core Home, Search (instant answers), Tabs, Games (starter links), and Diagnostics views natively through `cairn-engine`, while full persistent wiring of `AdBlockEngine` 23-source lists, `DownloadManagerState`, `BookmarkStore`, `GameLibrary`, full live `cairn-search` web results, and full IME composition/clipboard into `NativeActivity` remain follow-up work.

## Detailed Change Log

- **2026-12-30 (P1):** Created branch `feat/cairn-rust-engine` from `f2ce573`. Removed `android-core/`, `MainActivity.java`, `android/build_apk.sh`, and desktop `wry`/`tao`/`gtk`/`webkit2gtk` dependencies.
- **2026-12-30 (P2–P11):** Implemented 10-crate workspace (`cairn-dom`, `cairn-css`, `cairn-layout`, `cairn-net`, `cairn-js`, `cairn-gfx`, `cairn-media`, `cairn-compat`, `cairn-engine`, `cairn-android`), `src/bookmarks.rs`, `src/lib.rs`, pure-Rust `src/main.rs`, and `tests/wpt_compat.rs`. Fixed UTF-8 CSS comment stripping, DOM pre-order traversal, `taffy 0.17.0` & `android-activity 0.6.2` integration, and NDK API 26 linking. Verified clippy clean, 41/41 tests passing, and built signed 16 KB aligned zero-DEX `CairnBrowser-v0.9.0-native-arm64.apk`.
# Historical implementation log

> **Deprecated:** This file records older Cairn Browser versions and is not the current
> verification record. Use `README.md` and
> `docs/CAIRN_SHIELD_SECURITY_REPORT.md` for the current branch status.
