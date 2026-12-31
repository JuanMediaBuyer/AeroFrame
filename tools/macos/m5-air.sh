#!/bin/bash
# The settings of a 16 GB MacBook Air M5 (profiles/m5-air-16gb.txt).
#
#   tools/macos/m5-air.sh play [WINMAC_X=value ...]   everyday play, with your own saves (WINMAC_GAME_EXE is the title)
#   tools/macos/m5-air.sh show                        the settings play would use
#   tools/macos/m5-air.sh adopt bench-logs/eval-....log
#                          writes what that session of evaluate.sh proved quicker to bench-data/m5-air-16gb.measured.txt
#   tools/macos/m5-air.sh reset                       takes that file away: the profile alone
# WINMAC_WINE_ARM64=1 in front of play or show: the native ARM64 runtime of this checkout in Rosetta's place, same settings.
# PROFILE=<name> in front of play or show: profiles/<name>.txt over all that (performance-720p, steady-936p, fidelity-720p,
# quality-050, clear-1080p: 1920x1080 by FSR 4 and Redstone, clearer and with more to see in the dark; balanced-1080p,
# fidelity-1080p: with more of the console's own levels; city-1080p: balanced-1080p for dense traffic; light-1080p: city-1080p with the light put right; clear-1152p, clear-1296p, clear-1440p: the same at 2048x1152, 2304x1296, 2560x1440).
# A switch is adopted only if its whole 95 % interval lies below zero; the rest stay off.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
profile="${WINMAC_M5_AIR_PROFILE:-$here/profiles/m5-air-16gb.txt}"; measured="${WINMAC_M5_AIR_MEASURED:-$here/../../bench-data/m5-air-16gb.measured.txt}"
# Rosetta plays, unless WINMAC_WINE_ARM64=1 asks for the native ARM64 Wine beside it (tools/macos/setup-arm64.sh).
arm64=""; [ "${WINMAC_WINE_ARM64:-0}" != 1 ] || arm64="$here/profiles/m5-air-16gb-arm64.txt"
# The profiles' lines, the later over the earlier, those of the measured file over them.
settings() {
    set -- "$profile" ${arm64:+"$arm64"}; [ ! -f "$measured" ] || set -- "$@" "$measured"
    [ -z "${PROFILE:-}" ] || set -- "$@" "$here/profiles/$PROFILE.txt"
    awk -F= '/^[A-Z0-9_]+=[^ ]*$/ { if (!($1 in at)) { at[$1] = ++n } line[at[$1]] = $0 } END { for (i = 1; i <= n; i++) print line[i] }' "$@"
}
# A side's switch: the option of sides.py, the setting when B won.
switches="--submit WINMAC_METAL_SUBMIT_PRIORITY=critical
--idle WINMAC_METAL_REAP_IDLE=1
--walk WINMAC_METAL_EVICT_WALK=1
--spare WINMAC_METAL_SPARE_TEXTURES=1
--ahead WINMAC_METAL_UPLOAD_AHEAD=1
--near WINMAC_METAL_UPLOAD_NEAR=1
--behind WINMAC_DSTORAGE_BEHIND=1
--lean WINMAC_METAL_LEAN_SYNC=1
--gather WINMAC_SKIP_FINAL_GATHER=1
--helper WINMAC_METAL_HELPER_PRIORITY=1
--recorder WINMAC_RECORD_PRIORITY=1
--record WINMAC_RECORD_LIMIT=5
--fast WINMAC_METAL_FAST_BUFFERS=1
--split WINMAC_MTL4_DRY_SPLIT=1
--barrier WINMAC_METAL_BARRIER_TRACK=1
--heap WINMAC_METAL_HEAP_EARLY=1
--fence WINMAC_FENCE_WAIT=1"
# What the session `$1` says of each switch: its setting where B won.
proved() {
    echo "$switches" | while read -r option setting; do
        name="${setting%%=*}"; [ "$option" != --barrier ] || option=""
        # shellcheck disable=SC2086 # no option: no word
        said="$(python3 "$here/sides.py" $option "$1" | grep '^frame ms in all')" || said="not measured in this session"
        case "$said" in
        *"B is quicker"*) echo "# $said"; echo "$setting" ;;
        *) echo "# $name stays as the profile has it: $said" ;;
        esac
    done
}
[ -z "${PROFILE:-}" ] || [ -f "$here/profiles/$PROFILE.txt" ] || { echo "no profile $here/profiles/$PROFILE.txt" >&2; exit 2; }
case "${1:-}" in
show) settings ;;
reset) rm -f "$measured"; echo "the profile alone: $profile" ;;
adopt)
    log="${2:-}"; [ -f "$log" ] || { echo "which log? $0 adopt bench-logs/eval-....log" >&2; exit 2; }
    mkdir -p "$(dirname "$measured")"
    { echo "# From $(basename "$log") by m5-air.sh adopt. Take a line out to turn that switch off."; proved "$log"; } > "$measured"
    cat "$measured" ;;
play)
    shift
    [ -f "${WINMAC_GAME_EXE:-}" ] || { echo "set WINMAC_GAME_EXE to the title's executable" >&2; exit 2; }
    chip="$(sysctl -n machdep.cpu.brand_string)"; gb=$(($(sysctl -n hw.memsize) >> 30)); cores="$(sysctl -n hw.perflevel0.physicalcpu)"
    if [ "$chip" != "Apple M5" ] || [ "$gb" != 16 ] || [ "$cores" != 4 ]; then
        echo "note: measured on an Apple M5 with 16 GB and 4 performance cores; this is $chip, $gb GB, $cores" >&2
    fi
    for kv in "$@"; do case "$kv" in *=*) export "${kv?}" ;; *) echo "not a setting: $kv" >&2; exit 2 ;; esac; done
    # As every other way to start the title: mac-profile.sh, here on any Mac.
    export WINMAC_MAC_PROFILE=m5-air-16gb
    # shellcheck source=tools/macos/mac-profile.sh
    . "$here/mac-profile.sh"; mac_profile_apply "$here" || exit 1
    if [ "${DRY:-0}" != 0 ]; then env | grep -E '^(WINMAC|RAYS)' | sort; exit 0; fi
    # The log's name says which runtime played: air- is Rosetta, arm64- the native one.
    [ "${WINMAC_WINE_ARM64:-0}" = 1 ] && tag=arm64 || tag=air
    exec "$here/play-logged.sh" "$tag-$(date +%m%d-%H%M%S)" ;;
*) sed -n '2,13s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
