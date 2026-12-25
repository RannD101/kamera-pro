#!/usr/bin/env bash
# Build APK Kamera Pro (Android).
#
# Langkah:
#   1. Bangun inti Rust untuk Android (arm64-v8a, armeabi-v7a, x86_64)
#      dengan cargo-ndk -> app/src/main/jniLibs/<abi>/libkamera_android.so
#   2. Bangun APK dengan Gradle.
#      - Jika platforms/android/keystore.properties ada: assembleRelease (ditandatangani).
#      - Jika tidak ada: assembleDebug (tetap bisa dipasang di HP).
#   3. Salin hasil ke platforms/android/dist/kamera-pro-<versi>.apk
#
# Prasyarat: Rust + target android + cargo-ndk, Android SDK + NDK,
# JDK 17, Gradle 8.x.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"

export JAVA_HOME=${JAVA_HOME:-/usr/lib/jvm/java-17-openjdk-amd64}
export ANDROID_HOME=${ANDROID_HOME:-/opt/android-sdk}
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/27.2.12479018}
export PATH="$HOME/.cargo/bin:$PATH"
if [ -f "$HOME/.cargo/env" ]; then
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
fi

GRADLE=${GRADLE:-/opt/gradle-8.11.1/bin/gradle}
export GRADLE

echo "== 1/3 Bangun inti Rust untuk Android (3 ABI) =="
cd "$REPO"
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 \
    -o platforms/android/app/src/main/jniLibs \
    build --release -p kamera-android

echo "== 2/3 Bangun APK =="
cd "$HERE"
if [ -f keystore.properties ]; then
    TASK=assembleRelease
    APK=app/build/outputs/apk/release/app-release.apk
else
    TASK=assembleDebug
    APK=app/build/outputs/apk/debug/app-debug.apk
fi
"$GRADLE" --no-daemon -q "$TASK"

echo "== 3/3 Salin APK =="
mkdir -p dist
V=$(grep -oP 'appVersion = "\K[^"]+' app/build.gradle.kts)
cp "$APK" "dist/kamera-pro-$V.apk"
"$ANDROID_HOME/build-tools/35.0.0/apksigner" verify --print-certs "dist/kamera-pro-$V.apk" | head -2
echo "APK siap: $HERE/dist/kamera-pro-$V.apk"
