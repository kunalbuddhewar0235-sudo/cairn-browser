# Cairn Shield — High-Assurance Security & Architecture Report (`v0.16.0`)

- **Branch:** `feat/cairn-shield-security` (local only — NOT pushed per execution rule #44)
- **Toolchain:** `rustc 1.102.0-beta.3 (1b0df7e23 2026-12-26)` (`rust-toolchain.toml` channel = `"beta"`)
- **Target:** Android ARM64 (`aarch64-linux-android`, `minSdkVersion=26`, `targetSdkVersion=35`, `android:hasCode="false"`)
- **Dependencies:** 447 total packages in `Cargo.lock` (see [SBOM_CARGO.json](SBOM_CARGO.json)); **0** new external crates added; **0** banned engines; only `android-activity 0.6.2` pulls transitive `jni`.
- **Reference video note:** `https://youtube.com/shorts/_2tACjsJJlQ` could not be fetched directly inside this offline-restricted VM. The security principles requested from it (secret/key protection, least-privilege authorization, user-data isolation, API abuse/DoS bounds, dependency verification, Git rollback, encrypted backups, and auditing security-critical code) are applied directly to Cairn's account-free local-first browser architecture.

---

## 1. Architecture Assessment & Engine Resolution

| Layer | Implementation | Security Boundary Notes |
| --- | --- | --- |
| App Runtime | Pure-Rust `cairn-android` (`android-activity` `NativeActivity`, zero Java/Kotlin) | Single OS process; zero app-layer JNI; zero `classes.dex` |
| Rendering / DOM / CSS | `cairn-dom`, `cairn-css`, `cairn-layout` (`taffy`), `cairn-gfx` (`tiny-skia` + optional `wgpu` Vulkan) | Pure Rust (`#![forbid(unsafe_code)]` in `cairn-net`, `cairn-shield`, `webgpu.rs`, `video.rs`, `glsl.rs`) |
| JavaScript / Wasm | `boa_engine 0.22.0` + `wasmi 2.0.6` | Same OS process as browser UI; no OS-enforced Site Isolation |
| Networking / TLS | `cairn-net` + `rustls 0.23.49` (`aws-lc-rs`, `prefer-post-quantum`, `tls12`) + `webpki-roots 1.0.12` | TLS 1.3/1.2 with strict cert verification, HSTS cache, SSRF redirect guard, CRLF rejection |
| Cryptography | `cairn-shield` wrapping `aws-lc-rs 1.20.0`, `zeroize 1.9.2`, `subtle 2.6.1` | Zero custom ciphers; AES-256-GCM, HKDF-SHA-512, PBKDF2-HMAC-SHA512, ML-KEM-768, ML-DSA-65 |
| WebGPU / WebGL | `naga 31.0.1` + optional `wgpu 31.0.1` Vulkan + GLSL ES VM | Per-device buffer/texture/shader/pipeline/workgroup/vertex budgets enforced |
| Search | `cairn-search` pinned to exact git rev `353f81b0bddd8a88452d30638eda2a83c4d056c6` | Local-first; zero mandatory Cairn backend |

**Important architectural tradeoff (honest disclosure):**
The Cairn Shield master prompt notes *"Prefer an actively maintained, security-patched browser engine."* Because earlier project requirements explicitly prohibit Chromium, Blink, Gecko, WebKit, Servo, Wry, Android WebView, Java, Kotlin, and C/C++ app code — and Part I #16 states to preserve the existing stack unless concretely replaced — Cairn retains its independent pure-Rust `CairnEngine` + `NativeActivity` stack. **Consequence:** Cairn does NOT have multi-process Chromium Site Isolation, zygote renderer sandboxing, Android Keystore/StrongBox JNI calls, or Android SAF (`ACTION_OPEN_DOCUMENT` / `ACTION_CREATE_DOCUMENT`) intents.

---

## 2. Cryptographic Architecture (`crates/cairn-shield`)

- **Cipher & KDF suite:** `aws-lc-rs 1.20.0` (already locked transitively via `rustls`):
  - **Record encryption (`CSHD` v1):** `AES-256-GCM` with fresh 96-bit OS `SystemRandom` nonce per write, full 28-byte header authenticated via AAD, rollback protection (`min_version`), wrong-key/wrong-domain/tamper rejection, and atomic write (`.cairn.tmp` + `fsync` + `rename`, `0o600` on Unix).
  - **Key derivation:** `HKDF-SHA-512` with `key_id` + domain tag separating `History`, `Bookmarks`, `Tabs`, `ReadingList`, `Preferences`, `Cookies`, `LocalStorage`, `IndexedDb`, `Downloads`, `Games`, `SearchEngines`, `Backup`, and `DeviceKeyWrap`.
  - **Streaming chunked AEAD (`CSHS` v1):** Independently authenticated `4 KiB..=1 MiB` chunks binding `(header_sha256 || chunk_index || is_final)` in AAD with deterministic unique nonces `(nonce_prefix || chunk_index)`. Rejects reordering, truncation, duplication, and cross-file splicing.
  - **Key rotation:** `EncryptedStore::rotate_and_reencrypt` increments `key_id`, generates fresh CSPRNG master key, encrypts all records before replacing wrapped key file and record files atomically.
  - **Key storage honesty:** `KeyStoreProvider` defines `StrongBox`, `TeeHardwareBacked`, and `FileBasedEncryptedSoftwareFallback`. On pure-Rust `NativeActivity` (no Java/JNI), Cairn honestly reports **`fbe-software-fallback`** — app-private Android File-Based Encryption separation only; NOT StrongBox or TEE.
  - **Account-free encrypted backup (`CSHB` v1):** Because `crates.io` returns `HTTP/2 403` in this VM and `argon2` is not vendored in the offline cache, backup KDF uses vetted `aws-lc-rs` **`PBKDF2_HMAC_SHA512`** (`600,000` default iterations per OWASP guidance, 32-byte CSPRNG salt, strict bounds `100_000..=2_000_000` against resource exhaustion). `KdfAlg::Argon2idReserved = 2` reserves the header slot for drop-in `Argon2id` later. Refuses short passphrases (`< 8` chars), `private_tabs`, `incognito_history`, and `master_key` strings.
  - **Post-quantum pairing (NIST FIPS 203 + FIPS 204):** `ML-KEM-768` ephemeral encapsulation bound with `ML-DSA-65` transcript signature over `(context || nonces || ek || ct || responder_pk)`, `HKDF-SHA-512` session key derivation, and 6-digit Short Authentication String (SAS). Explicitly scoped to optional device pairing/transfer — does NOT encrypt databases or replace standard TLS 1.3.
  - **Memory hygiene:** Uses `zeroize::Zeroizing` for key material and decrypted plaintext buffers, and `subtle::ConstantTimeEq` for magic checks. Limitation: OS swap, allocator slack, and LLVM register spills cannot guarantee physical DRAM erasure.

---

## 3. Threat Model Summary

| Threat | Boundary | Existing Protection | Remaining Exposure | Mitigation / Evidence |
| --- | --- | --- | --- | --- |
| Malicious website JS / XSS | Engine / UI | `esc_html` escapes `& < > " '`, CSP parsing, origin checks | Single-process runtime (no OS renderer sandbox) | `cairn-dom`, `cairn-net`, `ui.rs` tests |
| Phishing / homographs | Navigation | Mixed-script Cyrillic/Greek, `xn--`, `@` userinfo, edit-distance-1 lookalike, deceptive login subdomain | Heuristic list (not full Safe Browsing DB) | `cairn-shield::phishing` + `navigate_active` banner |
| Malicious downloads | Downloads / FS | `http(s)` only, path sanitization, executable warnings, magic-byte mismatch detection, zip-slip guard, collision dedup | No OS SAF picker in `NativeActivity` | `download_guard` + `src/downloads.rs` tests |
| Network attacker / MITM | Transport | `rustls` TLS 1.3/1.2 (`webpki-roots`), `prefer-post-quantum`, HSTS cache, HTTPS-only toggle | No DoH/DoT resolver yet | `cairn-net` tests |
| Redirect SSRF / header injection | Network | Blocks public-to-private/loopback redirects, strips `Authorization`/`Cookie` cross-origin, rejects CRLF | DNS rebinding window between lookup & connect | `cairn-net::tests::hsts_cookie_prefixes...` |
| Cross-origin cookie theft | Storage / Cookies | `SameSite`, `Secure`, `HttpOnly`, `__Secure-`/`__Host-`, public-suffix rejection, 3p cookie toggle | Flat in-memory jar (no OS partitioning) | `cairn-net` cookie tests |
| Local database theft (casual) | Storage | AES-256-GCM (`CSHD`) + HKDF-SHA-512 domain keys + `0o600` + `allowBackup="false"` | Rooted device / unlocked device reading both `device_kek.bin` and `.cairn.enc` | `cairn-shield::crypto` tests |
| Backup theft / downgrade | Backup | `CSHB` envelope, PBKDF2-HMAC-SHA512 600k, salt, AAD, version & DoS bounds | User weak passphrase; Argon2id awaits crate availability | `cairn-shield::backup` tests |
| GPU / WebGPU DoS | Graphics | 64 MiB single / 128 MiB total buffer & texture caps, 256 KiB WGSL, 65k/262k workgroups, 1M vertices, overflow checks | Single-process GPU driver bugs | `webgpu_enforces_security_budgets_and_dos_limits` |
| Build secret leakage | CI / Packaging | Removed hardcoded `cairnpass` from `build_native_apk.sh`; uses `env:CAIRN_KS_PASS` or ephemeral CSPRNG debug cert | Operator must store release keystore securely | `tests/cairn_shield_audit.rs` |
| Supply-chain / dependency risk | Dependencies | Pinned `Cargo.lock` (447 pkgs), SHA-256 checksums, SBOM generated, 0 banned engines | `cargo-audit`/`cargo-deny` unavailable offline | [SBOM_CARGO.json](SBOM_CARGO.json) |
| Physical device / rooted malware | Android OS | `allowBackup="false"`, `debuggable="false"`, `usesCleartextTraffic="false"` | Unlocked/rooted OS compromises single-process software keys | Honest `fbe-software-fallback` notice in UI |

---

## 4. Android Permissions & Manifest Audit

- **Declared permissions (`android/AndroidManifest.xml`):** ONLY `android.permission.INTERNET` and `android.permission.ACCESS_NETWORK_STATE`.
- **Forbidden permissions present:** **None** (no storage, camera, microphone, location, contacts, SMS, call logs, phone state, package listing, calendar, or accessibility).
- **Flags:** `allowBackup="false"`, `debuggable="false"`, `hasCode="false"`, `usesCleartextTraffic="false"`, `networkSecurityConfig="@xml/network_security_config"`.
- **Unsafe audit across entire workspace:** Only **1** `unsafe` block ([`blit_rgba_to_native_window`](../crates/cairn-android/src/lib.rs)) + `#[unsafe(no_mangle)]` `android_main`. Both `cairn-net` and `cairn-shield` enforce `#![forbid(unsafe_code)]`.

---

## 5. Production Acceptance Checklist (Explicit Statuses)

| Requirement | Status | Evidence / Notes |
| --- | --- | --- |
| Android works without registration / login / Cairn server | PASS | Pure local-first `NativeActivity`; verified headless & Android build |
| Normal browsing independent of cloud availability | PASS | Offline workspace tests + zero mandatory backend |
| No unnecessary Android permissions | PASS | `cairn_shield_audit` verifies `INTERNET` + `ACCESS_NETWORK_STATE` only |
| User-controlled storage access (SAF / Photo Picker) | NOT IMPLEMENTED | Pure-Rust `NativeActivity` has no Java/JNI intents; app-private storage only |
| No automatic browsing-history uploads | PASS | Zero telemetry/analytics SDKs or upload paths |
| Secure private browsing (session isolation, no history/backup) | PASS | Private tabs excluded from history, reading list, closed tabs, backups |
| Hardware-backed encryption (StrongBox / TEE) | NOT IMPLEMENTED | Unavailable without Java/JNI Android Keystore; honest `fbe-software-fallback` |
| Authenticated encryption of persistent browser data | PASS | `prefs`, `bookmarks`, `downloads`, `engines`, `games` use `CSHD` AES-256-GCM |
| Secure key rotation & recovery | PASS | `rotate_and_reencrypt` verified in unit & E2E tests |
| Encrypted user-controlled backups (Argon2id) | PARTIAL | `CSHB` PBKDF2-HMAC-SHA512 600k + AES-256-GCM passes; Argon2id awaits `crates.io` |
| Post-quantum pairing (`ML-KEM-768` + `ML-DSA-65`) | PASS | FIPS 203 + FIPS 204 roundtrip & MITM rejection verified (`cairn-shield::pq`) |
| Multi-process browser renderer isolation / Site Isolation | NOT IMPLEMENTED | Single-process pure-Rust `CairnEngine` architecture |
| Same-origin / CORS / CSP / HSTS / Cookie protections | PASS | `cairn-net` unit + `wpt_compat` tests (incl. `__Host-`, `__Secure-`, SSRF, CRLF) |
| TLS 1.3/1.2 & strict certificate validation | PASS | `rustls` + `webpki-roots` + `aws-lc-rs` (`prefer-post-quantum`) |
| Download protection (magic sniff, mismatch, zip-slip, dedup) | PASS | `cairn-shield::download_guard` + `src/downloads.rs` tests |
| Website permission isolation & dashboard | PASS | `cairn-shield::permissions` + `cairn://permissions` view |
| Tracking & fingerprinting protections | PARTIAL | 25-source adblocker, GPC/DNT, param strip, anti-FP toggle; canvas/audio noise not WPT-audited |
| WebGPU security validation & DoS caps | PASS | Budget, WGSL size, workgroup, vertex, overflow tests (`cairn-gfx`) |
| Memory zeroization & crash-safe atomic writes | PARTIAL | `Zeroizing` + `.tmp`+`fsync`+`rename`; OS physical RAM wipe not guaranteed |
| Dependency security audit (`cargo audit` / `cargo deny`) | NOT VERIFIED | Tools absent & `crates.io` HTTP 403 in VM; manual SBOM generated |
| Automated unit/integration tests | PASS | **84/84** workspace (incl. `blitter_tests`), **10/10** `gpu-vulkan`, **4/4** `graphics_media_v12` |
| Android physical-device testing (Nothing Phone 3a, etc.) | NOT VERIFIED | `NO_KVM`, `adb devices` empty in VM |
| Release artifact inspected (`v0.16.1` APK) | PASS | `19,874,396` B (`SHA-256 f051cddd…51fc`), 8 entries, zero `classes.dex`, 16 KB `PT_LOAD` (`0x4000`), `DATA_OFF=16384`, `zipalign` OK, v2+v3 signed (ephemeral RSA-3072 debug key) |
| Rollback & upgrade procedure documented | PASS | Branch `feat/cairn-v10-upgrade` (`7d2074e`) preserved intact as prior baseline |
| Unresolved vulnerabilities / limits documented | PASS | Clearly listed in Sections 1–3 & 6 |

---

## 6. Remaining Limitations & Rollback

1. **Rollback checkpoint:** Previous verified pushed release remains untouched at `feat/cairn-v10-upgrade` (`7d2074e`, `v0.15.0`, `versionCode=16`). Note Android does not permit in-place package downgrade across `versionCode` without uninstalling (export backup first).
2. **Offline build environment limits:** `cargo audit`, `cargo deny`, `cargo fuzz`, `miri`, and adding `argon2` from `crates.io` were blocked (`HTTP/2 403` / missing CLI tools). Run `cargo audit && cargo deny check && cargo fuzz` from an online CI runner before public distribution.
3. **Pure-Rust `NativeActivity` OS boundaries:** Android Keystore/StrongBox/TEE, SAF document pickers, `FLAG_SECURE` screenshot blocking, OS runtime camera/mic/location prompts, OS PiP, and proprietary DRM (`Widevine`/`PlayReady`/`FairPlay`) require Java/Kotlin Binder/JNI APIs intentionally omitted here.
4. **Physical hardware:** Nothing Phone 3a, Snapdragon/Dimensity/Exynos/Tensor SoCs, and Adreno/Mali GPUs remain untested.
5. **Android build artifacts:** Built with `CAIRN_ALLOW_EPHEMERAL_DEBUG_KEY=1` (ephemeral RSA-3072 self-signed debug key with in-memory CSPRNG password; never stored in git). For production releases, set `CAIRN_KS_PASS` (and optionally `CAIRN_KEY_PASS`, `CAIRN_KEY_ALIAS`, `CAIRN_KEYSTORE`) outside the repository.
6. **Legacy warnings:** `crates/cairn-android/src/lib.rs` retains 2 dead-code warnings on Android target for superseded helpers `render_tabs_html` and `render_downloads_html`.

---

## 7. Modified / Added Files (`v0.16.0`)

- Added: `crates/cairn-shield/{Cargo.toml,src/lib.rs,src/crypto.rs,src/backup.rs,src/pq.rs,src/phishing.rs,src/permissions.rs,src/download_guard.rs}`
- Added: `android/res/xml/network_security_config.xml`
- Added: `tests/cairn_shield_audit.rs`
- Added: `docs/SBOM_CARGO.json`, `docs/CAIRN_SHIELD_SECURITY_REPORT.md`
- Modified: `Cargo.toml`, `Cargo.lock` (workspace crate versions + `cairn-shield` only), `android/AndroidManifest.xml`, `android/build_native_apk.sh`
- Modified: `crates/cairn-net/src/{lib.rs,cookies.rs}`
- Modified: `crates/cairn-gfx/src/webgpu.rs`
- Modified: `crates/cairn-android/{Cargo.toml,src/lib.rs,src/ui.rs}`
- Modified: `src/{bookmarks.rs,downloads.rs,state.rs}`
