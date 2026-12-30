#!/bin/bash
# offline-bench.sh <test program.exe> <ignored test> [bridge folder]: one benchmark of the test programs, in this folder's Wine and a
# prefix of its own, with the Metal settings of play. Nothing of the title's is started or read.
#
# The program is `cargo test --profile diag --target x86_64-pc-windows-gnullvm -p winmac-gpu --lib --no-run`'s. OFFLINE_WINE (a bin
# folder), OFFLINE_PREFIX (made if it is not there) and OFFLINE_ENV (a file sourced first: the ARM64 build's) change where.
# A Wine server that stays (`wineserver -p` in that prefix) saves each run some two seconds; `wineserver -k` ends it.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"; root="$(cd "$here/../.." && pwd)"
exe="$1" name="$2" bridge="${3:-$root/target/metal}"
# shellcheck source=/dev/null
[ -z "${OFFLINE_ENV:-}" ] || . "$OFFLINE_ENV"
wine="${OFFLINE_WINE:-$root/target/wine-cx/bin}"
# Never play's own prefix.
export WINEPREFIX="${OFFLINE_PREFIX:-$root/target/wineprefix-offline}" WINEMSYNC=1 WINEDEBUG="${WINEDEBUG:--all}"
case "$WINEPREFIX" in */wineprefix-play*) [ -n "${OFFLINE_ENV:-}" ] || { echo "offline-bench: not in play's prefix" >&2; exit 2; } ;; esac
export WINEDLLOVERRIDES="mscoree,mshtml=;winedbg.exe=d;winemenubuilder.exe=d"
for windows in x86_64-windows aarch64-windows; do
    [ ! -f "$bridge/$windows/winmac_metal.dll" ] || WINMAC_METAL_DLL="Z:$(printf '%s' "$bridge/$windows/winmac_metal.dll" | tr / '\\')"
done
export ROSETTA_ADVERTISE_AVX="${ROSETTA_ADVERTISE_AVX:-1}"
export WINMAC_GPU=metal WINMAC_METAL_DLL WINMAC_METAL_DYLIB="$bridge/arm64-unix/winmac_metal.dylib" WINEDLLPATH="$bridge"
export WINMAC_MSC_LIB="${WINMAC_MSC_LIB:-$(dirname "$wine")/lib/external/D3DMetal.framework/Versions/A/Resources/libmetalirconverter.dylib}"
export WINMAC_METAL4_CMD="${WINMAC_METAL4_CMD:-1}" WINMAC_METAL_MTL4_COMPILER="${WINMAC_METAL_MTL4_COMPILER:-1}"
export WINMAC_METAL_LEAN_SYNC="${WINMAC_METAL_LEAN_SYNC:-1}" WINMAC_METAL_FAST_BUFFERS="${WINMAC_METAL_FAST_BUFFERS:-1}"
exec perl -e 'alarm 85; exec @ARGV' "$wine/wine" "$exe" --exact "$name" --ignored --nocapture --test-threads 1 2>&1
