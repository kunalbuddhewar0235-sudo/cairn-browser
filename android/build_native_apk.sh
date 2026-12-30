#!/usr/bin/env bash
set -euo pipefail

# Pure-Rust Android ARM64 APK build script (ZERO javac, ZERO d8, ZERO classes.dex, ZERO Java/Kotlin/JNI).
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ANDROID_DIR="$ROOT_DIR/android"
BUILD_DIR="$ANDROID_DIR/build"
SDK_DIR="${ANDROID_HOME:-/opt/android-sdk}"
BUILD_TOOLS="$SDK_DIR/build-tools/35.0.0"
PLATFORM_JAR="$SDK_DIR/platforms/android-35/android.jar"
NDK_DIR="${ANDROID_NDK_HOME:-$SDK_DIR/ndk/29.0.14206865}"
TOOLCHAIN="$NDK_DIR/toolchains/llvm/prebuilt/linux-x86_64"
KEYSTORE="$ANDROID_DIR/cairn-release.keystore"
OUT_APK="$BUILD_DIR/CairnBrowser-v0.11.0-native-arm64.apk"

echo "==> 1. Building pure-Rust ARM64 NativeActivity binary (libcairn_browser.so)"
export CARGO_HOME="${CARGO_HOME:-/opt/cargo}"
export RUSTUP_HOME="${RUSTUP_HOME:-/opt/rustup}"
export PATH="$CARGO_HOME/bin:$PATH"
export CC_aarch64_linux_android="$TOOLCHAIN/bin/aarch64-linux-android26-clang"
export CXX_aarch64_linux_android="$TOOLCHAIN/bin/aarch64-linux-android26-clang++"
export AR_aarch64_linux_android="$TOOLCHAIN/bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
export CMAKE_TOOLCHAIN_FILE="$NDK_DIR/build/cmake/android.toolchain.cmake"
export ANDROID_ABI="arm64-v8a"
export ANDROID_PLATFORM="android-26"
export AWS_LC_SYS_NO_JITTER_ENTROPY=1
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"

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

if [ ! -f "$KEYSTORE" ]; then
  keytool -genkeypair -v \
    -keystore "$KEYSTORE" \
    -alias cairn \
    -keyalg RSA -keysize 2048 -validity 10000 \
    -storepass cairnpass -keypass cairnpass \
    -dname "CN=Cairn Browser, O=Cairn, C=IN"
fi

"$BUILD_TOOLS/apksigner" sign \
  --ks "$KEYSTORE" \
  --ks-pass pass:cairnpass \
  --key-pass pass:cairnpass \
  --ks-key-alias cairn \
  --out "$OUT_APK" \
  "$BUILD_DIR/aligned.apk"

"$BUILD_TOOLS/apksigner" verify --verbose "$OUT_APK"
echo "==> 5. Verifying ZERO classes.dex & 16KB LOAD alignment"
if unzip -l "$OUT_APK" | grep -q "classes.dex"; then
  echo "ERROR: APK unexpectedly contains classes.dex!" >&2
  exit 1
fi
"$BUILD_TOOLS/zipalign" -c -P 16 4 "$OUT_APK"
ls -lh "$OUT_APK"
echo "NATIVE_APK_READY=$OUT_APK"
