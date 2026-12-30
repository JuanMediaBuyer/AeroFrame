#!/bin/sh
# The launcher builds the program for the Mac as well (winmac.sh, ensure_native_prebuilder: `cargo build --release -p
# winmac` with no target): it prepares shaders without Wine. A part that is for Windows alone and is not marked so
# breaks only that build, and the launcher then falls back to Wine's slower program with an error nobody looks for.
set -eu
cd "$(dirname "$0")/../../.."
[ "$(uname -m)" = arm64 ] || { echo "native-build.sh: skipped, not an Apple Silicon Mac"; exit 0; }
command -v cargo >/dev/null || { echo "native-build.sh: skipped, no cargo"; exit 0; }
CARGO_TARGET_DIR="${NATIVE_BUILD_DIR:-target/native-check}" cargo check --quiet -p winmac 2>&1 | grep -A6 '^error' && { echo "native-build.sh: the program does not build for the Mac"; exit 1; }
echo "native-build.sh: ok"
