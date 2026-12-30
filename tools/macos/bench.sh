#!/bin/bash
# Controlled comparisons in the title: one thing differs, in the order A B B A, each run from the same copy of the same
# save with the same settings, so that what drifts with time (heat, memory) falls on both sides alike.
#
#   tools/macos/bench.sh list                          the tests there are
#   tools/macos/bench.sh save [folder]                 once: copy the save to play from (your saves are never written)
#   tools/macos/bench.sh <test> warm                   before a test that changes shaders or builds: both sides, one
#                                                      after the other, each until the counter's "left" is 0, then quit
#   tools/macos/bench.sh <test>                        the next run of the four: the same command four times
#   tools/macos/bench.sh <test> report [from to]       the comparison, of those minutes in the world
#
# PROFILE=1080 (the default): 1920x1080 from 864x480, FSR 4 Lite. PROFILE=720: 1280x720 from 736x416, MetalFX temporal,
# as the official build was played. PROFILE=air: this Mac's everyday settings at 1664x936. DRY=1 prints what would run and starts nothing. WINMAC_GAME_EXE: the title.
# Play the same route, at least 12 minutes, better 25. Quit other programs first (a browser holds GBs of the Mac's 16).
set -eu
here="$(cd "$(dirname "$0")" && pwd)"; root="$(cd "$here/../.." && pwd)"; profile="${PROFILE:-1080}"
OLD="${WINMAC_OLD:-$HOME/Downloads/WinMac-checkpoint-20261219-f16/checkout}"; OFFICIAL="${WINMAC_OFFICIAL:-$HOME/Downloads/WinMac 3}"
exact='WINMAC_METAL_F16_RNE=1 WINMAC_F16_LEAN=1 WINMAC_NATIVE_F16=1'
# <test> | <what it asks> | <A's build> | <A's settings> | <B's settings>; B is always this build.
tests="build|this candidate against the build before it, both with exact f16|old|$exact|
official|this candidate against the official v0.1.13 as it comes (always PROFILE=720)|official||
mtl4|Metal 4 against Metal 3, submission and compiler|this|WINMAC_METAL4_CMD=0 WINMAC_METAL_MTL4_COMPILER=0|
mtl4-cmd|Metal 4 submission alone|this|WINMAC_METAL4_CMD=0|
f16|exact half-precision shaders|this|WINMAC_METAL_F16_RNE=0 WINMAC_F16_LEAN=0 WINMAC_NATIVE_F16=0|
record6|six recording threads against eight|this||WINMAC_SUBRENDER_WORKERS=6
record5|the title's own five and its second queue against eight|this||WINMAC_SUBRENDER_WORKERS=5
threads5|five recording threads against eight, both without the second queue|this||WINMAC_SUBRENDER_WORKERS=5 WINMAC_TITLE_ASYNC_COMPUTE=0
async|the title's second queue on against off, both with its five threads|this|WINMAC_SUBRENDER_WORKERS=5 WINMAC_TITLE_ASYNC_COMPUTE=0|WINMAC_SUBRENDER_WORKERS=5 WINMAC_TITLE_ASYNC_COMPUTE=1
workers2|two DirectStorage workers against four|this||WINMAC_DSTORAGE_WORKERS=2
memcache|the cache of unpacked BCPack textures, 256 MiB|this||WINMAC_DSTORAGE_MEMCACHE=1 WINMAC_DSTORAGE_MEMCACHE_MB=256
zlibcache|the cache of inflated reads, 256 MiB|this||WINMAC_DSTORAGE_MEMCACHE_ZLIB=1 WINMAC_DSTORAGE_MEMCACHE_ZLIB_MB=256
retina|a drawable of one pixel a point against two|this||WINMAC_METAL_RETINA=0
barriers|filtered and stage-scoped barriers|this||WINMAC_METAL_BARRIER_FILTER=1 WINMAC_METAL_SCOPED_BARRIERS=1
halves|other waits between the halves of a wave|this||WINMAC_HALVES_FAST_FIRST=1 WINMAC_HALVES_GROUP_SKIP=1
minmax|relaxed: minimum and maximum|this||WINMAC_FAST_MINMAX=1
fastmath|shorter float maths, the same bits|this|WINMAC_FAST_MATH=0 WINMAC_FAST_FLUSH=0 WINMAC_SHORT_MINMAX=0|
minmaxshort|minimum and maximum by float compares, the same bits|this|WINMAC_SHORT_MINMAX=0|
floor|ambient light's floor, 0.22 against 0.40|this|WINMAC_AMBIENT_FLOOR=0.22|
dxilmath|relaxed: DXIL fast flags|this||WINMAC_DXIL_FAST_MATH=1"
name="${1:-list}"
case "$name" in
    list|-h|--help) sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'; printf '%s\n' "$tests" | awk -F'|' '{printf "  %-10s %s\n             A: %s %s   B: this %s\n", $1, $2, $3, $4, $5}'; exit 0 ;;
    save)
        from="${2:-$HOME/Library/Application Support/WinMac/Saves}"
        [ -d "$from/7952987A/saves" ] || { echo "no saves under $from" >&2; exit 1; }
        to="$root/bench-data/save"
        [ ! -e "$to" ] || { echo "$to is there already: move it away to take another" >&2; exit 1; }
        mkdir -p "$root/bench-data"; cp -Rc "$from" "$to"
        # What F10 saved would win over the settings of a run (frame generation, a frame-rate cap, the upscaler).
        sed -i '' -E 's/^(frame_generation|frame_rate|upscaler|frame_generation_cleanup|present_filter)[[:space:]]*=.*/\1 = default/' "$to/7952987A/settings.ini"
        echo "$to: from $from"; grep -E '^(frame_generation|frame_rate|upscaler) ' "$to/7952987A/settings.ini"; exit 0 ;;
esac
row="$(printf '%s\n' "$tests" | awk -F'|' -v n="$name" '$1 == n')"
[ -n "$row" ] || { echo "no test $name: $0 list" >&2; exit 2; }
# The official build there has neither FSR 4 nor this build's render scale and preset: at 720 the two can be set alike.
[ "$name" != official ] || profile=720
logs="$root/bench-logs"; base="$name-$profile"
if [ "${2:-}" = report ]; then shift 2; exec python3 "$here/ab-report.py" "$logs" "$base" "$@"; fi
side=; kind=run
if [ "${2:-}" = warm ]; then
    kind=warm
    for i in a b; do [ -e "$logs/ab-$base-warm-$i.log" ] || { tag="ab-$base-warm-$i"; side=$i; break; }; done
    [ -n "$side" ] || { echo "both sides of $base are warm: $0 $name" >&2; exit 1; }
else
    for i in 1a 2b 3b 4a; do [ -e "$logs/ab-$base-$i.log" ] || { tag="ab-$base-$i"; side="${i#?}"; break; }; done
    [ -n "$side" ] || { echo "all four runs of $base are there: $0 $name report" >&2; exit 1; }
fi
field() { printf '%s' "$row" | cut -d'|' -f"$1"; }
build=this; extra="$(field 5)"
if [ "$side" = a ]; then build="$(field 3)"; extra="$(field 4)"; fi
case "$build" in this) tree="$root" ;; old) tree="$OLD" ;; official) tree="$OFFICIAL" ;; esac
[ -x "$tree/tools/macos/play-logged.sh" ] || { echo "no build at $tree" >&2; exit 1; }
[ -n "${WINMAC_GAME_EXE:-}" ] || { echo "set WINMAC_GAME_EXE to the title's executable" >&2; exit 2; }
[ "${DRY:-0}" != 0 ] || [ -d "$root/bench-data/save" ] || { echo "first: $0 save" >&2; exit 1; }
case "$profile" in
    1080) size="WINMAC_OUTPUT=1920x1080 WINMAC_RENDER_SCALE=0.45 WINMAC_UPSCALER_MODE=balanced WINMAC_FSR4=1 WINMAC_FSR4_MODE=lite WINMAC_GRAPHICS_PRESET=low" ;;
    720) size="WINMAC_OUTPUT=1280x720 WINMAC_UPSCALER_MODE=balanced WINMAC_FSR4=0" ;;
    air) size="WINMAC_OUTPUT=1664x936 WINMAC_UPSCALER_MODE=60%" ;;
    *) echo "PROFILE is 1080, 720 or air" >&2; exit 2 ;;
esac
# The same world, work and picture on both sides, whatever each build's own defaults.
fixed="$size WINMAC_FIDELITYFX_METALFX=temporal WINMAC_METALFX_FG=0 RAYS=0 WINMAC_AMBIENT=estimate WINMAC_SKIP_PROBE_RESOLVE=1
 WINMAC_CROWD_DENSITY=0.5 WINMAC_TRAFFIC_DENSITY=0.5 WINMAC_DRAW_SCALE=0.7 WINMAC_METAL_RETINA=1
 WINMAC_METAL_CPU_TIMES=1 WINMAC_METAL_FRAME_TIMES=1"
# air: this Mac's everyday settings (profiles/m5-air-16gb.txt) and picture size, with nothing else set over them.
if [ "$profile" = air ]; then
    [ "$build" = this ] || { echo "PROFILE=air is for this build alone" >&2; exit 2; }
    fixed="$size WINMAC_METAL_CPU_TIMES=1 WINMAC_METAL_FRAME_TIMES=1 WINMAC_METAL_STATS=1"; WINMAC_MAC_PROFILE=m5-air-16gb
else [ "$name" = official ] || fixed="$fixed WINMAC_METAL_SUBMIT_PRIORITY=highest WINMAC_DSTORAGE_WORKERS=4 WINMAC_DSTORAGE_ZLIB=1"
fi
# A copy of the save for this run alone: what the run writes, the next one does not see.
# Outside the checkout: WinMac refuses to start with its data inside it.
data="${WINMAC_BENCH_DATA:-$HOME/Downloads/WinMac-bench-data}/run"
data_wine="Z:$(printf '%s' "$data" | tr '/' '\\')"
echo "$base: $kind $side ($tag), $build build at $tree: ${extra:-nothing more set}" >&2
# shellcheck disable=SC2086
set -- $fixed $extra
if [ "${DRY:-0}" != 0 ]; then printf '%s\n' "$@" "WINMAC_DATA_DIR=$data_wine" "$tree/tools/macos/play-logged.sh"; exit 0; fi
mkdir -p "$logs"
mkdir -p "$(dirname "$data")"
[ ! -d "$data" ] || mv "$data" "$data-before-$tag-$$"
cp -Rc "$root/bench-data/save" "$data"
. "$here/sys-sample.sh"
# Each build writes its log in its own folder; it is brought here when the run ends.
[ ! -e "$tree/bench-logs/$tag.log" ] || { echo "$tree/bench-logs/$tag.log exists: move it away first" >&2; exit 1; }
sample > "$logs/$tag.sys" 2>/dev/null & sampler=$!
trap 'kill $sampler 2>/dev/null; [ "$tree" = "$root" ] || mv "$tree/bench-logs/$tag.log" "$logs/$tag.log" 2>/dev/null' EXIT INT TERM
env WINMAC_MAC_PROFILE="${WINMAC_MAC_PROFILE:-0}" "$@" WINMAC_DATA_DIR="$data_wine" "$tree/tools/macos/play-logged.sh" "$tag"
