#!/usr/bin/env bash
set -euo pipefail

# Pure-Rust Android ARM64 APK build script (ZERO javac, ZERO d8, ZERO classes.dex, ZERO Java/Kotlin/JNI).
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ANDROID_DIR="$ROOT_DIR/android"
BUILD_DIR="$ANDROID_DIR/build"
SDK_DIR="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-/opt/android-sdk}}"
BUILD_TOOLS_VERSION="${ANDROID_BUILD_TOOLS_VERSION:-35.0.0}"
ANDROID_API_LEVEL="${ANDROID_API_LEVEL:-35}"
NDK_VERSION="${ANDROID_NDK_VERSION:-29.0.14206865}"
BUILD_TOOLS="$SDK_DIR/build-tools/$BUILD_TOOLS_VERSION"
PLATFORM_JAR="$SDK_DIR/platforms/android-$ANDROID_API_LEVEL/android.jar"
NDK_DIR="${ANDROID_NDK_HOME:-$SDK_DIR/ndk/$NDK_VERSION}"
TOOLCHAIN="$NDK_DIR/toolchains/llvm/prebuilt/linux-x86_64"
KEYSTORE="${CAIRN_KEYSTORE:-$ANDROID_DIR/cairn-release.keystore}"
APP_VERSION="$(python3 -c 'import tomllib; print(tomllib.load(open("'"$ROOT_DIR"'/Cargo.toml", "rb"))["workspace"]["package"]["version"])')"
OUT_APK="$BUILD_DIR/CairnBrowser-v${APP_VERSION}-native-arm64.apk"

echo "==> 1. Building pure-Rust ARM64 NativeActivity binary (libcairn_browser.so)"
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export PATH="$CARGO_HOME/bin:$PATH"
export CC_aarch64_linux_android="$TOOLCHAIN/bin/aarch64-linux-android26-clang"
export CXX_aarch64_linux_android="$TOOLCHAIN/bin/aarch64-linux-android26-clang++"
export AR_aarch64_linux_android="$TOOLCHAIN/bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
export CMAKE_TOOLCHAIN_FILE="$NDK_DIR/build/cmake/android.toolchain.cmake"
export ANDROID_ABI="arm64-v8a"
export ANDROID_PLATFORM="android-${ANDROID_MIN_SDK_LEVEL:-26}"
export AWS_LC_SYS_NO_JITTER_ENTROPY=1
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C link-arg=-Wl,-z,max-page-size=16384"

for tool in "$BUILD_TOOLS/aapt2" "$BUILD_TOOLS/zipalign" "$BUILD_TOOLS/apksigner" \
  "$PLATFORM_JAR" "$TOOLCHAIN/bin/aarch64-linux-android26-clang"; do
  if [ ! -e "$tool" ]; then
    echo "ERROR: required Android SDK/NDK file not found: $tool" >&2
    exit 1
  fi
done

cargo build \
  -p cairn-android \
  --target aarch64-linux-android \
  --release \
  "$@"

SO_PATH="$ROOT_DIR/target/aarch64-linux-android/release/libcairn_browser.so"
test -f "$SO_PATH"
ls -lh "$SO_PATH"

echo "==> 2. Compiling Android resources with aapt2 (android:hasCode=false, NO Java/DEX)"
rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR/stage/lib/arm64-v8a"

"$BUILD_TOOLS/aapt2" compile --dir "$ANDROID_DIR/res" -o "$BUILD_DIR/res.zip"
"$BUILD_TOOLS/aapt2" link \
  -I "$PLATFORM_JAR" \
  --manifest "$ANDROID_DIR/AndroidManifest.xml" \
  -o "$BUILD_DIR/unaligned.apk" \
  "$BUILD_DIR/res.zip"

echo "==> 3. Packaging lib/arm64-v8a/libcairn_browser.so (ZERO classes.dex)"
cp "$SO_PATH" "$BUILD_DIR/stage/lib/arm64-v8a/libcairn_browser.so"
(
  cd "$BUILD_DIR/stage"
  zip -q -u -0 "$BUILD_DIR/unaligned.apk" lib/arm64-v8a/libcairn_browser.so
)

echo "==> 4. Aligning (16 KB page boundary) & signing APK"
"$BUILD_TOOLS/zipalign" -P 16 -f 4 "$BUILD_DIR/unaligned.apk" "$BUILD_DIR/aligned.apk"

if [ -n "${CAIRN_KS_PASS:-}" ] && [ -f "$KEYSTORE" ]; then
  CAIRN_KEY_PASS="${CAIRN_KEY_PASS:-$CAIRN_KS_PASS}"
  export CAIRN_KS_PASS CAIRN_KEY_PASS
  KEY_ALIAS="${CAIRN_KEY_ALIAS:-cairn}"
  "$BUILD_TOOLS/apksigner" sign \
    --ks "$KEYSTORE" \
    --ks-pass env:CAIRN_KS_PASS \
    --key-pass env:CAIRN_KEY_PASS \
    --ks-key-alias "$KEY_ALIAS" \
    --out "$OUT_APK" \
    "$BUILD_DIR/aligned.apk"
elif [ "${CAIRN_ALLOW_EPHEMERAL_DEBUG_KEY:-0}" = "1" ]; then
  # Ephemeral self-signed debug certificate (never saved to repo; unique CSPRNG password in memory).
  TMP_KS="$BUILD_DIR/ephemeral-debug.keystore"
  EPHEM_PASS="$(od -An -N24 -tx1 /dev/urandom | tr -d ' \n')"
  export EPHEM_PASS
  keytool -genkeypair -noprompt \
    -keystore "$TMP_KS" \
    -alias cairn-ephemeral \
    -keyalg RSA -keysize 3072 -validity 365 \
    -storepass:env EPHEM_PASS -keypass:env EPHEM_PASS \
    -dname "CN=Cairn Browser Debug, O=Cairn Local Build, C=IN"
  "$BUILD_TOOLS/apksigner" sign \
    --ks "$TMP_KS" \
    --ks-pass env:EPHEM_PASS \
    --key-pass env:EPHEM_PASS \
    --ks-key-alias cairn-ephemeral \
    --out "$OUT_APK" \
    "$BUILD_DIR/aligned.apk"
  rm -f "$TMP_KS"
  unset EPHEM_PASS
else
  echo "ERROR: Refusing to sign with a hardcoded password." >&2
  echo "Set CAIRN_KS_PASS (and optionally CAIRN_KEY_PASS / CAIRN_KEY_ALIAS / CAIRN_KEYSTORE) for release signing," >&2
  echo "or set CAIRN_ALLOW_EPHEMERAL_DEBUG_KEY=1 for a local unsigned-release / ephemeral-debug APK build." >&2
  exit 1
fi

"$BUILD_TOOLS/apksigner" verify --verbose "$OUT_APK"
echo "==> 5. Verifying ZERO classes.dex & 16KB LOAD alignment"
if unzip -l "$OUT_APK" | grep -q "classes.dex"; then
  echo "ERROR: APK unexpectedly contains classes.dex!" >&2
  exit 1
fi
"$BUILD_TOOLS/zipalign" -c -P 16 4 "$OUT_APK"
ls -lh "$OUT_APK"
echo "NATIVE_APK_READY=$OUT_APK"
