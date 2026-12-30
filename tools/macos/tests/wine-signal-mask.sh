#!/bin/sh
# A caught fault in Wine's Unix code must not let signals in on other threads (ntdll-try-leaves-signal-mask.patch in patches/ and patches-wine12/):
# without the patch the program below stops for ever within a second. Runs it under this checkout's Wine, or $WINE, in a
# prefix of its own, never the game's. Skipped (exit 0) where Wine or the compiler is missing.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
WINE="${WINE:-$root/target/wine-cx/bin/wine}"
cc="$(command -v x86_64-w64-mingw32-gcc || true)"
[ -n "$cc" ] || cc=/opt/homebrew/bin/x86_64-w64-mingw32-gcc
if [ ! -x "$WINE" ] || [ ! -x "$cc" ]; then
    echo "wine-signal-mask: skipped (no Wine or no MinGW compiler)"
    exit 0
fi
work="$(mktemp -d "${TMPDIR:-/tmp}/wine-signal-mask.XXXXXX")"
export WINEPREFIX="$work/prefix" WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml=;winemenubuilder.exe=d" WINEMSYNC=1
done_() { "$(dirname "$WINE")/wineserver" -k 2>/dev/null || true; rm -rf "$work"; }
trap done_ EXIT
"$cc" -O2 -o "$work/mask.exe" "$here/wine-signal-mask.c"
mkdir -p "$WINEPREFIX"
"$WINE" wineboot -i >/dev/null 2>&1 || true
# Native ARM64 Wine: who runs an x86-64 program is said in the prefix (as setup-arm64.sh does).
if [ -f "$(dirname "$WINE")/../lib/wine/aarch64-windows/libcrossarchitecture.dll" ]; then
    export LMISXH_AKMOCL_EFLAGS=0
    "$WINE" reg add 'HKLM\Software\Microsoft\Wow64\amd64' /ve /t REG_SZ /d libcrossarchitecture.dll /f >/dev/null 2>&1 || true
fi
said="$(perl -e 'alarm 60; exec @ARGV' "$WINE" "$work/mask.exe" 5 2>/dev/null | tr -d '\r' || true)"
echo "wine-signal-mask: $said"
case "$said" in *"ran on"*) exit 0 ;; esac
exit 1
