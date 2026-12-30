#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ANDROID_DIR="$ROOT_DIR/android"
CORE_DIR="$ROOT_DIR/android-core"
BUILD_DIR="$ANDROID_DIR/build"
SDK_DIR="${ANDROID_HOME:-/opt/android-sdk}"
BUILD_TOOLS="$SDK_DIR/build-tools/35.0.0"
PLATFORM_JAR="$SDK_DIR/platforms/android-35/android.jar"
NDK_DIR="${ANDROID_NDK_HOME:-$SDK_DIR/ndk/29.0.14206865}"
TOOLCHAIN="$NDK_DIR/toolchains/llvm/prebuilt/linux-x86_64"
KEYSTORE="$ANDROID_DIR/cairn-release.keystore"
OUT_APK="$BUILD_DIR/CairnBrowser-v0.5.0-arm64.apk"

echo "==> 1. Building Rust arm64-v8a native core (libcairn_core.so)"
export CC_aarch64_linux_android="$TOOLCHAIN/bin/aarch64-linux-android24-clang"
export CXX_aarch64_linux_android="$TOOLCHAIN/bin/aarch64-linux-android24-clang++"
export AR_aarch64_linux_android="$TOOLCHAIN/bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
export CMAKE_TOOLCHAIN_FILE="$NDK_DIR/build/cmake/android.toolchain.cmake"
export ANDROID_ABI="arm64-v8a"
export ANDROID_PLATFORM="android-24"
export AWS_LC_SYS_NO_JITTER_ENTROPY=1
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"

cargo build \
  --manifest-path "$CORE_DIR/Cargo.toml" \
  --target aarch64-linux-android \
  --release

SO_PATH="$CORE_DIR/target/aarch64-linux-android/release/libcairn_core.so"
test -f "$SO_PATH"
ls -lh "$SO_PATH"

echo "==> 2. Compiling Android resources with aapt2"
rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR/gen" "$BUILD_DIR/obj" "$BUILD_DIR/dex" "$BUILD_DIR/stage/lib/arm64-v8a"

"$BUILD_TOOLS/aapt2" compile --dir "$ANDROID_DIR/res" -o "$BUILD_DIR/res.zip"
"$BUILD_TOOLS/aapt2" link \
  -I "$PLATFORM_JAR" \
  --manifest "$ANDROID_DIR/AndroidManifest.xml" \
  --java "$BUILD_DIR/gen" \
  -o "$BUILD_DIR/base.apk" \
  "$BUILD_DIR/res.zip"

echo "==> 3. Compiling MainActivity.java"
javac -source 8 -target 8 \
  -bootclasspath "$PLATFORM_JAR:$BUILD_TOOLS/core-lambda-stubs.jar" \
  -classpath "$PLATFORM_JAR" \
  -d "$BUILD_DIR/obj" \
  "$ANDROID_DIR/src/dev/cairn/browser/MainActivity.java" \
  "$BUILD_DIR/gen/dev/cairn/browser/R.java"

echo "==> 4. Dexing bytecode with d8"
"$BUILD_TOOLS/d8" \
  --release \
  --min-api 24 \
  --lib "$PLATFORM_JAR" \
  --output "$BUILD_DIR/dex" \
  $(find "$BUILD_DIR/obj" -name '*.class')

echo "==> 5. Packaging classes.dex and lib/arm64-v8a/libcairn_core.so"
cp "$BUILD_DIR/base.apk" "$BUILD_DIR/unaligned.apk"
cp "$BUILD_DIR/dex/classes.dex" "$BUILD_DIR/stage/classes.dex"
cp "$SO_PATH" "$BUILD_DIR/stage/lib/arm64-v8a/libcairn_core.so"
(
  cd "$BUILD_DIR/stage"
  zip -q -u "$BUILD_DIR/unaligned.apk" classes.dex
  zip -q -u -0 "$BUILD_DIR/unaligned.apk" lib/arm64-v8a/libcairn_core.so
)

echo "==> 6. Zipaligning & signing APK"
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
ls -lh "$OUT_APK"
echo "APK_READY=$OUT_APK"
