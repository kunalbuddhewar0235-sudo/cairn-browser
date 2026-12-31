# Cairn Browser v0.20.0

Cairn Browser is an **Android ARM64 mobile-only**, pure-Rust NativeActivity application using a custom Rust DOM/CSS/layout/JavaScript rendering stack, integrated asynchronous Cairn Search as the default search engine, a unified v0.13.0-style pure-Rust OLED dark/light UI, and an 8 MiB stack, panic-isolated background page loader. Desktop GUI builds and Desktop viewport toggles have been removed. It does not use Android WebView, Wry, Blink, Gecko, WebKit, Servo, Java, Kotlin, C++, or application-authored JNI.

## Build and run

APKs are built and verified directly on GitHub Actions via `.github/workflows/android.yml` (push, pull request, tag `v*`, or manual `workflow_dispatch` with optional `publish_release=true` to attach the APK to a GitHub Release).

For local builds:

```bash
export ANDROID_HOME=/path/to/android-sdk
export ANDROID_NDK_HOME=/path/to/android-ndk
./android/build_native_apk.sh
```

The script requires API 35, build-tools 35.0.0, NDK 29.0.14206865, and an AArch64 Rust target. Set `CAIRN_ALLOW_EPHEMERAL_DEBUG_KEY=1` for a local development APK or provide a private keystore only through environment variables. No signing secret is committed.

Host-side workspace checks:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo audit
cargo deny check
```

The GitHub Actions workflow in `.github/workflows/android.yml` installs the Android and Rust toolchains, runs these checks (plus `gpu-vulkan` software tests), builds the NativeActivity APK, verifies its signature, permissions, zero-DEX status, and 16 KB alignment, publishes a versioned artifact with SHA-256 and source metadata, and optionally publishes a GitHub Release asset on `v*` tags or `workflow_dispatch`.

## Architecture

- Android ARM64 mobile-only target (`desktop-gui`, `winit`, `softbuffer`, `src/gui.rs`, and Desktop viewport toggles removed).
- Honest `Mozilla/5.0 (Linux; Android 15; Mobile) CairnEngine/0.21.0 CairnBrowser/0.21.0` User-Agent plus `Sec-CH-UA*` Client Hints (`Platform-Version: "15.0.0"`) and `Accept-Language` (never spoofs Chrome, Blink, Gecko, Firefox, Safari, or WebKit).
- Chrome-inspired Material You mobile UI across Home/NTP (4×2 shortcuts & Incognito NTP), rounded pill top omnibox with square tab counter & 3-dot overflow menu, 2-column tab switcher grid, Chrome-style menu with Find in Page & Share/Copy URL, clean SERP cards, Downloads, and Settings palette.
- Faster page loading via cross-tab `SharedNetworkState` (isolated per Incognito tab), `TCP_NODELAY`, HTTP/1.1 keep-alive connection pooling with exact `Content-Length`/chunked framing, 5 s subresource timeout, and bounded parallel fetching (`std::thread::scope`) for external CSS, JS (executed in DOM order), and decoded images.
- Background 8 MiB stack website loader (`cairn-loader`) with `catch_unwind` isolation around both page loading and Boa JS evaluation to prevent Android main-thread stack overflows and ANRs.
- Integrated asynchronous Cairn Search v0.8.0 (`cairn-search` with weighted RRF fusion, tracking-parameter stripping, keyless DuckDuckGo/Bing/Mojeek/Google News RSS/Google & DDG Suggest + optional encrypted Brave Search & Google CSE API keys, query-keyed live cache, instant answers, spell suggestions, and WAL-persisted Dory-inspired click learning).
- Boa-based JavaScript runtime (lazily skipped on scriptless internal pages).
- rustls TLS with strict certificate validation, origin-partitioned cache, CORS preflight, and CSP enforcement.
- Naga/wgpu Vulkan rendering.
- Cairn Shield AES-256-GCM and HKDF-SHA-512 persistent-data encryption (fail-closed Android storage migration).
- Argon2id CSHB v2 backups with PBKDF2 CSHB v1 restore compatibility.
- ML-KEM-768 / ML-DSA-65 pairing support.

This is not Chromium, Firefox, or another mature browser engine. OS-enforced renderer isolation, hardware-backed Android key storage, a complete standards-level web platform implementation, and Storage Access Framework integration are not claimed.

## Persistent data

Android preference, bookmark, search-engine, game, and download-metadata records use the Cairn Shield encrypted-record store. Legacy plaintext migration is fail-closed and removes plaintext only after authenticated ciphertext read-back.

Cookies are currently in-memory. Downloaded file contents, IndexedDB, service-worker storage, durable origin storage, and complete durable website storage are not implemented or are not Shield-encrypted.

See [`docs/CAIRN_SHIELD_SECURITY_REPORT.md`](docs/CAIRN_SHIELD_SECURITY_REPORT.md) for verified status, limitations, and remaining work.
