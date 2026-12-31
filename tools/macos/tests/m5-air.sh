#!/bin/bash
# tools/macos/m5-air.sh: play's settings are the profile's and then what a session proved; the environment and arguments
# win; adopt takes only switches whose whole interval says quicker. evaluate.sh runs with the same profile.
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/winmac-m5air.XXXXXX")"; trap 'rm -rf "$work"' EXIT
export WINMAC_M5_AIR_MEASURED="$work/measured.txt" WINMAC_GAME_EXE="$work/t.exe" DRY=1; : > "$WINMAC_GAME_EXE"
no() { if "$@"; then echo "should have failed: $*" >&2; exit 1; fi; } # "! x" alone never ends a script under set -e
clean() { env -i PATH="$PATH" HOME="$HOME" TMPDIR="${TMPDIR:-/tmp}" DRY=1 WINMAC_GAME_EXE="$WINMAC_GAME_EXE" WINMAC_M5_AIR_MEASURED="$WINMAC_M5_AIR_MEASURED" "$@"; }
[ -z "$(cut -d= -f1 <(grep -E '^[A-Z0-9_]+=' "$here/profiles/m5-air-16gb.txt") | sort | uniq -d)" ]
[ "$(grep -cE '^[A-Z0-9_]+=' "$here/profiles/m5-air-16gb.txt")" = "$(grep -cE '^[A-Z0-9_]+=[^ ]*$' "$here/profiles/m5-air-16gb.txt")" ]
clean "$here/m5-air.sh" play > "$work/play"
while read -r kv; do grep -qxF "$kv" "$work/play" || { echo "missing in play: $kv" >&2; exit 1; }; done < <("$here/m5-air.sh" show)
no grep -qE 'HELPER_PRIORITY|RECORD_PRIORITY|RECORD_LIMIT|DRY_SPLIT|HEAP_EARLY|FENCE_WAIT|BARRIER_TRACK|REAP_IDLE|SPARE_TEXTURES|UPLOAD_AHEAD|DSTORAGE_NOCACHE|DSTORAGE_BEHIND|ARENA_AHEAD' "$work/play"
clean WINMAC_AMBIENT_FLOOR=0.30 "$here/m5-air.sh" play WINMAC_RENDER_SCALE=0.50 > "$work/play"
grep -qx WINMAC_AMBIENT_FLOOR=0.30 "$work/play"; grep -qx WINMAC_RENDER_SCALE=0.50 "$work/play"
grep -qx WINMAC_METAL_LEAN_SYNC=1 "$work/play"; grep -qx WINMAC_METAL_UPLOAD_NEAR=1 "$work/play"; grep -qx WINMAC_METAL_HEAP_COMPACT=1 "$work/play"; grep -qx WINMAC_METAL_STAGING_FIT=1 "$work/play"
# A profile over it, for play and for a measured session; the world stays the same, and so does the profile below.
clean PROFILE=performance-720p "$here/m5-air.sh" play > "$work/play"
grep -qx WINMAC_OUTPUT=1280x720 "$work/play"; grep -qx WINMAC_RENDER_SCALE=0.60 "$work/play"; grep -qx WINMAC_FSR4=1 "$work/play"
no env PROFILE=nothing "$here/m5-air.sh" show 2> /dev/null
[ -z "$(comm -13 <(clean "$here/m5-air.sh" play | cut -d= -f1 | sort) <(cut -d= -f1 "$work/play" | sort))" ]
[ "$(diff <(clean "$here/m5-air.sh" play) "$work/play" | grep -c '^>')" = 2 ]
# A session where the helpers' priority and the uploads ahead won, the limit lost, the split made no difference and
# the rest did not run; one that ran at the 30 fps cap throughout says nothing.
python3 - > "$work/log" <<'PY'
import random
random.seed(5)
for what, gain in (("helper", -1.5), ("ahead", -1.5), ("record", 1.5), ("split", 0), ("walk", -1.5), ("lean", -1.5)):
    for t in range(160):
        b = (t & 3) in (1, 2)
        ms = (33 if what == "walk" else 41) + random.gauss(0, 0.8) + gain * b
        print(f"x {what} sides: turn {t} side {'AB'[b]}: 30 frames in 1.25 s, {ms:.3f} ms a frame, P95 {ms * 1.3:.3f} ms, 0 over 100 ms")
PY
"$here/m5-air.sh" adopt "$work/log" > /dev/null
[ "$(grep -v '^#' "$work/measured.txt" | tr '\n' ' ')" = "WINMAC_METAL_UPLOAD_AHEAD=1 WINMAC_METAL_LEAN_SYNC=1 WINMAC_METAL_HELPER_PRIORITY=1 " ] || { cat "$work/measured.txt" >&2; exit 1; }
clean "$here/m5-air.sh" play > "$work/play"; grep -qx WINMAC_METAL_HELPER_PRIORITY=1 "$work/play"
# What was measured goes over the profile's own, and the environment over both.
grep -qx WINMAC_METAL_UPLOAD_AHEAD=1 "$work/play"; grep -qx WINMAC_METAL_SUBMIT_PRIORITY=critical "$work/play"
clean WINMAC_METAL_SUBMIT_PRIORITY=above "$here/m5-air.sh" play | grep -qx WINMAC_METAL_SUBMIT_PRIORITY=above
# The native ARM64 runtime is asked for by name and brings only its name: every setting else is Rosetta's.
clean "$here/m5-air.sh" play > "$work/play"; no grep -q '^WINMAC_WINE_ARM64=\|^WINMAC_ARM64' "$work/play"
clean WINMAC_WINE_ARM64=1 "$here/m5-air.sh" play > "$work/arm64"
[ "$(diff "$work/play" "$work/arm64" | grep '^[<>]' | tr '\n' ' ')" = "> WINMAC_ARM64_TRANSLATOR=crossarch > WINMAC_WINE_ARM64=1 " ] || { diff "$work/play" "$work/arm64" >&2; exit 1; }
"$here/m5-air.sh" reset > /dev/null; [ ! -e "$work/measured.txt" ]
echo "m5-air.sh: passed"
