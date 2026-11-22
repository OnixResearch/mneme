#!/usr/bin/env bash
# Build and optionally install the Mneme NativeActivity APK without Gradle.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_DIR="$ROOT/crates/mneme-android"
PACKAGE="ch.onixresearch.mneme"
ACTIVITY="$PACKAGE/.MnemeActivity"
LIB_NAME="mneme_android"
TARGET="aarch64-linux-android"
ABI="arm64-v8a"
INSTALL=0
VERIFY=0
DEVICE=""

usage() {
  printf 'Usage: bash tools/build-mneme-android.sh [--install|--verify] [--device <serial>]\n'
}

die() {
  printf 'mneme-android: %s\n' "$*" >&2
  exit 65
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --install)
      INSTALL=1
      shift
      ;;
    --verify)
      INSTALL=1
      VERIFY=1
      shift
      ;;
    --device)
      [[ $# -ge 2 ]] || die '--device requires a serial'
      DEVICE="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      die "unknown argument: $1"
      ;;
  esac
done

[[ "$INSTALL" -eq 0 || -n "$DEVICE" ]] || die '--install/--verify require --device'
[[ -n "${ANDROID_HOME:-}" ]] || die 'ANDROID_HOME is not set'
[[ -n "${ANDROID_NDK_HOME:-}" ]] || die 'ANDROID_NDK_HOME is not set'
[[ -n "${JAVA_HOME:-}" ]] || die 'JAVA_HOME is not set'

BT="$ANDROID_HOME/build-tools/35.0.0"
NDK_BIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
for tool in "$ANDROID_HOME/platforms/android-35/android.jar" "$BT/aapt2" "$BT/d8" \
  "$BT/zipalign" "$BT/apksigner" "$JAVA_HOME/bin/jar" "$JAVA_HOME/bin/javac" "$NDK_BIN/aarch64-linux-android24-clang";
do
  [[ -x "$tool" || -f "$tool" ]] || die "missing required Android build input: $tool"
done

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/mneme-android-target}"
export CARGO_INCREMENTAL=0
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_BIN/aarch64-linux-android24-clang"
export CC_aarch64_linux_android="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"
export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
export PATH="$JAVA_HOME/bin:$PATH"

cargo build --locked --release --manifest-path "$APP_DIR/Cargo.toml" --target "$TARGET"

SO="$CARGO_TARGET_DIR/$TARGET/release/lib$LIB_NAME.so"
[[ -f "$SO" ]] || die "built library not found: $SO"
WORK="$CARGO_TARGET_DIR/mneme-android-apk"
rm -rf "$WORK"
mkdir -p "$WORK/lib/$ABI" "$WORK/classes" "$WORK/dex"
cp "$SO" "$WORK/lib/$ABI/"
cp "$APP_DIR/AndroidManifest.xml" "$WORK/AndroidManifest.xml"
mapfile -t JAVA_SOURCES < <(find "$APP_DIR/java" -name '*.java' -type f | sort)
"$JAVA_HOME/bin/javac" --release 8 -encoding UTF-8 -classpath "$ANDROID_HOME/platforms/android-35/android.jar" \
  -d "$WORK/classes" "${JAVA_SOURCES[@]}"
"$JAVA_HOME/bin/jar" cf "$WORK/bridge.jar" -C "$WORK/classes" .
"$BT/d8" --lib "$ANDROID_HOME/platforms/android-35/android.jar" --min-api 24 \
  --output "$WORK/dex" "$WORK/bridge.jar"

(
  cd "$WORK"
  "$BT/aapt2" link -I "$ANDROID_HOME/platforms/android-35/android.jar" \
    --manifest AndroidManifest.xml -o base.apk --min-sdk-version 24 --target-sdk-version 35
  "$JAVA_HOME/bin/jar" uf0 base.apk "lib/$ABI/lib$LIB_NAME.so"
  "$JAVA_HOME/bin/jar" uf base.apk -C dex classes.dex
  "$BT/zipalign" -p -f 4 base.apk aligned.apk
  KEYSTORE="${MNEME_ANDROID_KEYSTORE:-$HOME/.android/debug.keystore}"
  [[ -f "$KEYSTORE" ]] || die "debug keystore not found: $KEYSTORE"
  "$BT/apksigner" sign --ks "$KEYSTORE" --ks-pass pass:android \
    --key-pass pass:android --ks-key-alias androiddebugkey --out mneme-debug.apk aligned.apk
  "$BT/apksigner" verify --verbose mneme-debug.apk
)

APK="$WORK/mneme-debug.apk"
"$BT/aapt2" dump badging "$APK" | grep -E '^package:|^sdkVersion:|^targetSdkVersion:|^native-code:|^application-label:'
printf 'mneme-android: apk=%s\n' "$APK"
[[ "$INSTALL" -eq 1 ]] || exit 0

ADB="${ADB:-$ANDROID_HOME/platform-tools/adb}"
[[ -x "$ADB" ]] || ADB="$(command -v adb || true)"
[[ -n "$ADB" ]] || die 'adb is not available'
"$ADB" -s "$DEVICE" get-state >/dev/null 2>&1 || die "adb device $DEVICE is not available"
"$ADB" -s "$DEVICE" shell input keyevent KEYCODE_WAKEUP
"$ADB" -s "$DEVICE" shell wm dismiss-keyguard
"$ADB" -s "$DEVICE" install -r -t "$APK"
"$ADB" -s "$DEVICE" shell am force-stop "$PACKAGE"
"$ADB" -s "$DEVICE" shell am start -W -n "$ACTIVITY"

if [[ "$VERIFY" -eq 1 ]]; then
  sleep 6
  FOCUS="$("$ADB" -s "$DEVICE" shell dumpsys window | grep -E 'mCurrentFocus|mFocusedApp' | head -n 1 || true)"
  case "$FOCUS" in
    *"$PACKAGE"*) ;;
    *) die "app is not focused after launch: $FOCUS" ;;
  esac
  PID="$("$ADB" -s "$DEVICE" shell pidof "$PACKAGE" | tr -d '\r' || true)"
  [[ -n "$PID" ]] || die "app process is not running after launch: $PACKAGE"
  LOGCAT="$("$ADB" -s "$DEVICE" logcat -d -v brief --pid="$PID")"
  if printf '%s\n' "$LOGCAT" | grep -E 'FATAL EXCEPTION|panicked at|AndroidRuntime.*FATAL'; then
    die 'fatal runtime output found in logcat'
  fi
  printf 'mneme-android: verified foreground package=%s focus=%s\n' "$PACKAGE" "$FOCUS"
fi
