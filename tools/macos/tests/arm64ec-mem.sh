#!/bin/sh
# Checks tools/macos/arm64ec-mem.c on this Mac against macOS's own functions, every length to 400 bytes at every
# alignment, overlapping both ways, with unreadable memory right behind; and times it against Wine's C loop.
#   tools/macos/tests/arm64ec-mem.sh [time]
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/arm64ec-mem.XXXXXX")"
trap 'rm -rf "$work"' EXIT
/usr/bin/clang -arch arm64 -O2 -Wall -Wno-gnu-statement-expression -fno-builtin "-DNAME(n)=ours_##n" -c "$here/arm64ec-mem.c" -o "$work/ours.o"
/usr/bin/clang -arch arm64 -O2 -Wall -fno-builtin "$here/tests/arm64ec-mem-test.c" "$work/ours.o" -o "$work/test"
"$work/test" "${1:-}"
