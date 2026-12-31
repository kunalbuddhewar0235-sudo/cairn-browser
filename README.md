# Cairn Browser v0.16.1

Cairn Browser is an Android ARM64, pure-Rust NativeActivity application using a custom Rust DOM/CSS/layout/JavaScript rendering stack. It does not use Android WebView, Wry, Blink, Gecko, WebKit, Servo, Java, Kotlin, C++, or application-authored JNI.

## Build and run

The primary build target is Android ARM64:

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

The GitHub Actions workflow in `.github/workflows/android.yml` installs the Android and Rust toolchains, runs these checks, builds the NativeActivity APK, verifies its signature and alignment, and publishes a versioned artifact with SHA-256 and source metadata.

## Architecture

- Custom Rust DOM/CSS/layout engine.
- Boa-based JavaScript runtime.
- rustls TLS with strict certificate validation.
- Naga/wgpu Vulkan rendering.
- Cairn Shield AES-256-GCM and HKDF-SHA-512 persistent-data encryption.
- Argon2id CSHB v2 backups with PBKDF2 CSHB v1 restore compatibility.
- ML-KEM-768 / ML-DSA-65 pairing support.

This is not Chromium, Firefox, or another mature browser engine. OS-enforced renderer isolation, hardware-backed Android key storage, a complete standards-level web platform implementation, and Storage Access Framework integration are not claimed.

## Persistent data

Android preference, bookmark, search-engine, game, and download-metadata records use the Cairn Shield encrypted-record store. Legacy plaintext migration is fail-closed and removes plaintext only after authenticated ciphertext read-back.

Cookies are currently in-memory. Downloaded file contents, IndexedDB, service-worker storage, durable origin storage, and complete durable website storage are not implemented or are not Shield-encrypted.

See [`docs/CAIRN_SHIELD_SECURITY_REPORT.md`](docs/CAIRN_SHIELD_SECURITY_REPORT.md) for verified status, limitations, and remaining work.
