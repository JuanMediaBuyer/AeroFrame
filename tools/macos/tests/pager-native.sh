#!/bin/sh
# The streamed memory's allocator, its own tests on this Mac (tools/macos/tests/pager-native).
set -eu
cd "$(dirname "$0")/pager-native"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/winmac-pager-native}"
cargo test -q "$@" 2>&1 | grep -vE "^warning|^ +(\||=|-->)|^$" | tail -40
