#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "\${BASH_SOURCE[0]}")/../.." && pwd)"
JNI_LIBS="$REPO_ROOT/platform/android/src/main/jniLibs"

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: Rust/Cargo is required to build Qorvexa for Android." >&2
  exit 1
fi
if ! cargo ndk --version >/dev/null 2>&1; then
  echo "error: cargo-ndk is required. Install it with: cargo install cargo-ndk" >&2
  exit 1
fi
if [[ -z "\${ANDROID_NDK_HOME:-}" && -z "\${ANDROID_NDK_ROOT:-}" ]]; then
  echo "error: set ANDROID_NDK_HOME or ANDROID_NDK_ROOT to your Android NDK directory." >&2
  exit 1
fi

mkdir -p "$JNI_LIBS"
cd "$REPO_ROOT"

# cargo-ndk maps Android ABI names to Rust targets and places each .so under
# jniLibs/<abi>/libqorvexa.so. No GitHub Actions or remote build service is used.
cargo ndk \\
  -t arm64-v8a \\
  -t armeabi-v7a \\
  -t x86_64 \\
  -t x86 \\
  -o "$JNI_LIBS" \\
  build --release --lib

for abi in arm64-v8a armeabi-v7a x86_64 x86; do
  library="$JNI_LIBS/$abi/libqorvexa.so"
  if [[ ! -s "$library" ]]; then
    echo "error: expected native library was not produced: $library" >&2
    exit 1
  fi
  echo "built $library"
done
