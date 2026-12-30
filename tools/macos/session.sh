#!/bin/bash
# Everything this build needs from a real session, one stage after another. Quit the title to go on to the next stage;
# stop where you like, the same command goes on from there.
#
#   WINMAC_GAME_EXE=/path/to/the/title.exe tools/macos/session.sh
#
#   1  frame     about 15 minutes. The first start prepares the shaders (slow, things missing: that is normal). Then one
#                real frame is written to disk (record-frame.sh): be at a slow place with traffic by minute 4 of play.
#   2  evaluate  45 minutes of play: the frame rate (evaluate.sh)
#
# STAGE=<name> does that one again. `session.sh status` tells what is done.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"; root="$(cd "$here/../.." && pwd)"
exe_file="$(find "$root/target" -maxdepth 3 -name winmac.exe -path '*release*' 2>/dev/null | head -n 1)"
# What is done belongs to one build.
build="$( { [ -z "$exe_file" ] || cat "$exe_file"; } | shasum | cut -c1-10)"
done_="$root/bench-logs/session-$build"
stages="frame evaluate"
if [ "${1:-}" = status ]; then
    for s in $stages; do if [ -e "$done_/$s" ]; then echo "$s: done"; else echo "$s: to do"; fi; done
    exit 0
fi
[ -f "${WINMAC_GAME_EXE:-}" ] || { echo "set WINMAC_GAME_EXE to the title's executable" >&2; exit 2; }
if [ -n "${STAGE:-}" ]; then
    case " $stages " in *" $STAGE "*) stages="$STAGE" ;; *) echo "no stage $STAGE: $stages" >&2; exit 2 ;; esac
    rm -f "$done_/$STAGE"
fi
mkdir -p "$done_"
stage() {
    case "$1" in
    frame) "$here/record-frame.sh" ;;
    evaluate) "$here/evaluate.sh" ;;
    esac
}
go_on() {
    printf '\nNext: %s. Enter goes on, q stops here (the same command goes on later): ' "$1"
    local answer=""; read -r answer || return 1
    [ "$answer" != q ]
}
first=1
for s in $stages; do
    [ ! -e "$done_/$s" ] || { echo "$s: done already"; continue; }
    if [ $first = 0 ]; then go_on "$s" || exit 0; fi
    first=0
    echo "== $s"
    if stage "$s"; then : > "$done_/$s"; else echo "$s did not finish; the same command does it again" >&2; exit 1; fi
done
echo; echo "All stages are done."
