# Cairn Shield Security Report — v0.16.1

Assessment of source at base commit `4835cf1667190758f48907d5a8b7ccb21b5169be` and the
`fix/cairn-production-readiness` changes. “PASS” means directly verified; it does not imply
browser-engine parity with Chromium, Firefox, or other mature engines.

## 1. Architecture and threat model

- **PASS** — Android application uses Rust `NativeActivity`; manifest declares `android:hasCode="false"`. No WebView or app-authored Java, Kotlin, C++, or JNI shell was added.
- **PARTIAL** — Web content executes in Cairn’s custom Rust engine in the same operating-system process as the app. A compromised parser, JS engine, or graphics driver can affect the browser process.
- **NOT IMPLEMENTED** — OS-enforced renderer process isolation / Site Isolation. Rust module boundaries are not an OS sandbox.
- **PARTIAL** — The local device and app-private directory are the trust boundary. A rooted or unlocked device attacker who can read both the software wrapping key and encrypted files can recover browser data.
- **NOT VERIFIED** — Physical-device startup, resource limits, crash recovery, and background behavior.

## 2. Cryptography and key protection

- **PASS** — Persistent records use `aws-lc-rs` AES-256-GCM with fresh `SystemRandom` nonces, authenticated record headers, domain-separated HKDF-SHA-512 keys, and `Zeroizing` key/plaintext buffers. Record, tamper, nonce, and domain tests pass.
- **PASS** — New CSHB v2 backups use RustCrypto `argon2` 0.6.0 Argon2id (`m=65536 KiB`, `t=3` by default, `p=1`) followed by the Backup-domain HKDF and AES-256-GCM. KDF cost is bounded to 1–5 passes before derivation; salt is 32 random bytes; the complete versioned header is AEAD associated data.
- **PASS** — CSHB v1 PBKDF2-HMAC-SHA512 backups remain restorable within the 100,000–2,000,000 iteration bounds. New backup export rejects PBKDF2. Tests cover new export, legacy restore, tampering, wrong passphrases, downgrade limits, private-data markers, and excessive cost.
- **PARTIAL** — On-disk key protection is an app-private software key relying on Android File-Based Encryption. StrongBox and TEE protection are **NOT IMPLEMENTED** under the current no-Java/Kotlin/JNI architecture; no hardware-backed claim is made.
- **PARTIAL** — Individual writes use temporary-file, fsync, and rename. Multi-record key rotation is not one crash-atomic transaction; interruption during rotation can leave records and the wrapped master key at different generations.
- **NOT VERIFIED** — Secure deletion from flash storage and physical erasure from allocator slack, swap, or CPU registers cannot be guaranteed.

## 3. Persistent data coverage

| Category | Status | Evidence / boundary |
| --- | --- | --- |
| Preferences and serialized history/search terms | PARTIAL | Stored in encrypted `prefs.cairn.enc`; fail-closed legacy migration is implemented and tested at the Shield store layer. Android-target compilation of the integration is pending CI. |
| Bookmarks | PARTIAL | Stored in `bookmarks.cairn.enc`; same migration and verification boundary. |
| Search-engine settings | PARTIAL | Stored in `engines.cairn.enc`; same migration and verification boundary. |
| Game metadata | PARTIAL | Stored in `games.cairn.enc`; same migration and verification boundary. |
| Download metadata | PARTIAL | Stored in `downloads.cairn.enc`. Downloaded file contents are not encrypted by Shield. |
| Tabs | NOT VERIFIED | No encrypted tab persistence integration was found; do not assume tabs are persisted. |
| Cookies | NOT APPLICABLE | Current `CookieJar` is in-memory only; no cookie persistence path was found. |
| Website local/session storage | PARTIAL | JS storage shims exist in runtime memory; durable encrypted persistence was not found. |
| IndexedDB and service-worker storage | NOT IMPLEMENTED | No durable integration was found. |
| Filter cache | NOT APPLICABLE | `adblock_cache.txt` contains downloaded filter-list data, not browsing history; it is not Shield-encrypted. |

Encrypted records are authoritative. Authentication, key-store, UTF-8, or JSON failures no longer
fall back to legacy plaintext; writes are disabled after a record-load failure. A legacy plaintext
file is removed only after encrypted persistence and a byte-for-byte authenticated read-back.
**PARTIAL** — Android app startup and migration behavior still require Android-target CI/runtime
verification. Private-browsing exclusion from every backup payload is **NOT VERIFIED**; current
generic export rejects a small set of explicit JSON field names, not an arbitrary schema.

## 4. Browser engine and web security

- **PARTIAL** — Cairn has a custom DOM/CSS/JavaScript engine. Its security properties must not be inferred from other browsers.
- **NOT VERIFIED** — Same-Origin Policy, CORS, CSP, CORP, COOP, COEP, Referrer Policy, mixed content, redirect handling, origin-separated page execution, and cookie isolation were not exhaustively audited for standards compliance in this change.
- **NOT IMPLEMENTED** — OS process isolation. No Site Isolation parity is claimed.
- **NOT IMPLEMENTED** — Durable origin-partitioned local storage, IndexedDB, and service-worker storage.
- **NOT VERIFIED** — Full standards-compatible URL/IDNA and phishing behavior across malformed URLs, IPv4/IPv6, mixed scripts, redirects, and homographs.

## 5. Network and phishing

- **PARTIAL** — The dependency graph uses `rustls` and `webpki-roots`; component tests cover CORS/CSP, cookie, HSTS, CRLF, private-address redirects, cache partitioning, and private/non-public cache exclusions. Cross-origin unsafe methods now require CORS preflight, cache hits revalidate CORS, cache keys partition by page origin and credential mode, and IPv4/IPv6 private destinations are blocked on initial requests and redirects.
- **NOT VERIFIED** — HTTPS-first, TLS 1.3-only behavior, DNS rebinding resistance, secure DNS/DoH, and complete redirect/credential-stripping behavior were not independently verified here. The configured rustls feature set also permits TLS 1.2.
- **PARTIAL** — Local phishing heuristics and selected homograph/user-information tests exist. No continuously updated Safe Browsing feed or comprehensive malicious-domain reputation service is present.

## 6. Android permissions, downloads, and user permissions

- **PASS** — Source manifest declares only `INTERNET` and `ACCESS_NETWORK_STATE`, with cleartext disabled, app backup disabled, and `hasCode=false`.
- **NOT IMPLEMENTED** — Android Storage Access Framework picker integration; files remain app-private under the current pure-Rust NativeActivity constraints.
- **PARTIAL** — Download guard validates selected names, dangerous extensions, MIME/signature mismatch, and archive paths in unit tests. Complete archive extraction, all file signatures, and end-to-end download behavior are not verified.
- **NOT VERIFIED** — Runtime website permission dashboard behavior, revocation, and unsupported-capability denial were not exercised on Android.

## 7. Post-quantum and graphics

- **PARTIAL** — ML-KEM-768 / ML-DSA-65 pairing code and a test for authenticated transcript/MITM rejection exist. This is pairing only; it does not encrypt browser databases or replace website TLS. Full QR/SAS/replay UX and production identity-key persistence were not verified.
- **NOT VERIFIED** — ML-KEM-1024 / ML-DSA-87 profile support.
- **PARTIAL** — Naga/wgpu validation and GPU resource budgets have component tests. Device-loss handling, Android Vulkan drivers, malicious-page workloads, and physical GPU behavior are not verified.

## 8. Dependencies, build, and test evidence

- **PASS** — `cargo audit` 0.23.0 scanned all 455 locked dependencies without finding a vulnerability advisory. It reported one unmaintained dependency warning: `ttf-parser 0.25.1` (`RUSTSEC-2026-0192`); the advisory reports no fixed upgrade.
- **PASS** — `cargo deny check` 0.22.3 completed successfully in GitHub Actions. Local bans, licenses, and source checks also pass with an explicit license allowlist and the pinned `cairn-search` Git source.
- **PASS** — GitHub Actions workflow uses immutable commit-SHA pins for checkout, Android SDK setup, and artifact upload. Workflow run [52951794394](https://github.com/kunalbuddhewar0235-sudo/cairn-browser/actions/runs/52951794394) passed formatting, workspace check, Clippy, tests, dependency checks, Android build, APK verification, and artifact upload for source commit `e057f277fee2624d811ece608cd219d792e0bb0c`.
- **PASS** — `cargo fmt --all -- --check`, `cargo check --workspace --all-targets`, and `cargo clippy --workspace --all-targets -- -D warnings` passed after the Argon2/storage changes.
- **PASS** — `cargo test --workspace --all-targets`: all 85 tests passed, including Argon2id/legacy backup and encrypted-migration tests.
- **NOT VERIFIED** — Fuzzing/Proptest, installation/startup, and physical-device tests.

## 9. Previously committed APK inspection

The separate `apk/v0.16.1-native-arm64` branch contains a 19,874,396-byte APK.

- **PASS** — Independently calculated SHA-256: `f051cddd6c793c553a3e2c5c65ad7960f98b1c83595f07d5160f02cee74351fc`.
- **PASS** — APK archive contains `lib/arm64-v8a/libcairn_browser.so`; ELF identifies as 64-bit AArch64. No `classes.dex` entry is present.
- **PASS** — Extracted shared object has `PT_LOAD` alignment `0x4000`; APK library data begins at offset 16,384 (16-KiB aligned).
- **PARTIAL** — `jarsigner -verify` verifies the archive’s JAR v1 signature. The signer is a self-signed development certificate; Java reports trust-chain and JAR stream-order warnings. Android `apksigner` v2/v3 verification, packaged manifest/package/version/permissions, and embedded-secret scan are **NOT VERIFIED** because Android build tools are unavailable locally.
- **NOT VERIFIED** — The existing artifact was not rebuilt from this working branch and is not a release artifact for these source changes.

The CI workflow also produced a separate development APK from the source commit above.

- **PASS** — Package `dev.cairn.browser`, version code `18`, version `0.16.1`; APK size 17,273,436 bytes. The downloaded artifact checksum was independently checked against `SHA256SUMS`: `7e7ae08c74a701bfb61c29ce18efba78c4b6eda39837c8123043e746eb8ca873`.
- **PASS** — `apksigner` verified APK Signature Scheme v2 and v3. The artifact uses a temporary self-signed 3072-bit debug certificate (SHA-256 `668d67e8db8df356b8fdf60b81b240bb532aeb08114b5c1362a336026622fb40`); it is not a production release signature. JAR v1 signing is absent.
- **PASS** — `zipalign -c -P 16 4` passed; the packaged shared object is ELF64 AArch64 and all `PT_LOAD` segments have `0x4000` alignment. The APK contains no DEX.
- **PASS** — The APK declares only `INTERNET` and `ACCESS_NETWORK_STATE`; the workflow verified the package/version/permission set and recorded the exact source commit and run ID in `BUILD-METADATA.txt`.
- **PARTIAL** — A targeted scan of all eight APK entries found no PEM private-key, GitHub-token, AWS-key, Slack-token, or Stripe-key patterns. This is not a comprehensive secret-scanning analysis.
- **PASS** — Security-fix workflow run [52957715370](https://github.com/kunalbuddhewar0235-sudo/cairn-browser/actions/runs/52957715370) rebuilt source commit `6b4f139fbc670b105cdeb37de70fd10e60606075`, produced a 17,281,628-byte ARM64 APK, and verified its checksum: `f349b7b830a75c64f2b63164464b8864dce80a7dee3cb008c29086049ea22e61`.

## 10. Production limitations

Do not treat this assessment as a production-readiness approval. Outstanding work includes Android-target CI success and artifact provenance, verified APK signature/manifest, physical-device testing, complete encryption coverage for durable website storage and download files, crash-atomic key rotation, hardware-backed keys, OS-enforced renderer isolation, standards-level browser security review, complete permission/download tests, and end-to-end backup/private-mode validation.
