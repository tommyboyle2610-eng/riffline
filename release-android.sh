#!/usr/bin/env bash
# Builds and signs the Android app into release-android/Riffline-Android.apk.
# Needs JAVA_HOME, ANDROID_HOME and NDK_HOME, and src-tauri/gen/android/keystore.properties pointing at a signing key kept outside the project.
set -euo pipefail
cd "$(dirname "$0")"
export RUSTFLAGS="--remap-path-prefix=$(cygpath -w "$HOME")=~"
npx tauri android build --apk --target aarch64
rm -rf release-android; mkdir release-android
cp src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk release-android/Riffline-Android.apk
