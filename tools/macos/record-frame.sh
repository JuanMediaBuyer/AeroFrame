#!/bin/bash
# One real frame of the title written to disk, to be timed and changed afterwards without the title (docs/frame-trace.md).
#
#   WINMAC_GAME_EXE=/path/to/the/title.exe tools/macos/record-frame.sh [minutes]
#
# Load the save and drive in the city, with traffic. From minute 4 (or the minutes given) on, the frame is taken by itself
# as soon as the GPU has been busy for 15 seconds, and 8 minutes later in any case. The picture then stands still for
# up to three minutes: that is the writing. When this says that it is written, quit the title. About 10 minutes in all.
# The rate in this run is lower than usual and says nothing. Do not go on playing in it: Apple's recorder keeps something
# of every Metal call, 7 MB a second in play, which filled 16 GB of the disk with swap in 40 minutes. The title is closed
# three minutes after the frame is written, or if the disk falls under 4 GB free.
# After the title is gone the frame is mended for the replay (trace-ab.py mend: a clone beside it, which takes little room),
# replayed twice and compared (trace-ab.py check, 15 minutes at most), so that a recording that is not whole is found out at once.
# The frame goes to ~/Downloads/WinMac-frames (WINMAC_FRAMES), about as large as the title's GPU memory (7 to 11 GB). It
# holds the title's own data: keep it on this Mac. WinMac waits with the writing until the disk keeps 6 GB free beside it.
# The save is a copy and the settings are the same as evaluate.sh's, without the changes that take turns and without the
# profilers. DRY=1 prints them and starts nothing.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"; root="$(cd "$here/../.." && pwd)"
minutes="${1:-4}"
case "$minutes" in ''|*[!0-9]*) echo "minutes: a whole number" >&2; exit 2 ;; esac
frames="${WINMAC_FRAMES:-$HOME/Downloads/WinMac-frames}/$(date +%m%d-%H%M%S)"
case "$frames/" in "$root"/*) echo "WINMAC_FRAMES has to lie outside $root" >&2; exit 2 ;; esac
export MTL_CAPTURE_ENABLED=1 WINMAC_METAL_TRACE="$frames" WINMAC_MTL4_WAIT_SECS=60 SIDES=0 PROFILE_AFTER=0 WINMAC_PROGRAM_NAMES=1
if [ "${DRY:-0}" != 0 ]; then echo "WINMAC_METAL_TRACE=$frames"; exec "$here/evaluate.sh"; fi
# In play the title's memory reached 11 GiB, and swap took 4 GB more of the disk in the first ten minutes.
at="$frames"; while [ ! -d "$at" ]; do at="$(dirname "$at")"; done
free=$(df -g "$at" | awk 'NR == 2 {print $4}')
[ "$free" -ge 22 ] || { echo "$free GB free on the disk: a frame needs 22 at the start (11 for itself, about 5 for macOS's memory, 6 that stay free). WINMAC_FRAMES=<folder on another disk> puts it elsewhere." >&2; exit 1; }
mkdir -p "$frames"; : > "$frames/start"
# Whether the last three summaries of the log (15 seconds) had the GPU busy for 34 ms a frame or more.
busy() {
    grep -a 'metal frame summary' "$1" | tail -n 3 | sed -n 's/.* gpu_ms=\([0-9]*\).*/\1/p' | awk '$1 >= 34 {n++} END {exit n < 3}'
}
# The title makes no new pipelines to speak of: what is still being compiled would be missing from the frame.
settled() {
    grep -a 'metal frame summary' "$1" | tail -n 3 | sed 's/\x1b\[[0-9;]*m//g' | sed -n 's/.*pipelines=\[\([0-9, ]*\)\].*/\1/p' |
        awk -F, '{n = $1 + $2 + $3 + $4; if (NR == 1) first = n} END {exit !(NR == 3 && n - first <= 10)}'
}
# Under the recorder the saved pipeline archives cannot be used (docs/frame-trace.md), and compiling all pipelines in play
# would take 5 to 10 minutes with things missing. macOS keeps what a process compiled under the recorder, so the
# pipelines of earlier sessions are compiled once before the title starts, from a clone of the cache (no room on the
# disk) that has neither the archives nor their list: the cache itself is only read.
warm() (
    while IFS= read -r l; do case "$l" in WINMAC_*=*|WINE*=*|RAYS=*) export "$l" ;; esac; done < <(DRY=1 "$here/evaluate.sh")
    cache="${WINEPREFIX:-$root/target/wineprefix-play}/drive_c/users/crossover/AppData/Local/winmac/cache"
    [ -s "$cache/pipelines/early-pipelines.txt" ] || exit 0
    # Outside the checkout (WinMac takes no cache inside it), and on the cache's own disk, where a clone takes no room.
    mkdir -p "$HOME/Library/Caches"
    [ "$(stat -f %d "$cache")" = "$(stat -f %d "$HOME/Library/Caches")" ] || { echo "the cache is on another disk than $HOME"; exit 1; } > "$frames/warm.log"
    copy="$(mktemp -d "$HOME/Library/Caches/winmac-recorder.XXXXXX")"; trap 'rm -rf "$copy"' EXIT
    mkdir "$copy/pipelines"; cp -c "$cache/pipelines/early-pipelines.txt" "$copy/pipelines/"
    for d in shaders shader-containers; do [ ! -d "$cache/$d" ] || cp -cR "$cache/$d" "$copy/$d"; done
    for d in "$cache"/metal/*/ir; do
        [ -d "$d" ] || continue
        to="$copy/metal/$(basename "$(dirname "$d")")"; mkdir -p "$to"; cp -cR "$d" "$to/ir"
    done
    unset WINMAC_DATA_DIR WINMAC_METAL_TRACE
    WINMAC_CACHE_DIR="$copy" WINMAC_PREWARM=recent WINMAC_PREWARM_WINDOW=0 \
        WINMAC_NATIVE_PREBUILD=0 WINMAC_PREWARM_RECORDER=1 "$here/repro-native.sh" "$WINMAC_GAME_EXE" > "$frames/warm.log" 2>&1
)
ask() {
    # Counted from the title's first frames, not from the start: a first start prepares its shaders for minutes.
    local log="" waited=0 told=""
    while [ -z "$log" ] || ! grep -q 'metal frame summary' "$log" 2>/dev/null; do
        sleep 2; waited=$((waited + 2)); [ "$waited" -lt 3600 ] || return 0
        log="$(find "$root/bench-logs" -name 'eval-*.log' -newer "$frames/start" 2>/dev/null | sort | tail -n 1)"
    done
    waited=0
    # The bridge tries the recorder every minute: a session that cannot be recorded ends at once, not when it is due.
    while [ "$waited" -lt $((minutes * 60 + 480)) ]; do
        if [ -e "$frames/unable" ]; then close "this session cannot be recorded: $(cat "$frames/unable")"; return 0; fi
        [ "$waited" -lt $((minutes * 60)) ] || ! busy "$log" || ! settled "$log" || break
        sleep 5; waited=$((waited + 5))
    done
    echo 1 > "$frames/go"
    while [ -e "$frames/go" ]; do
        sleep 1
        if [ -z "$told" ] && grep -q 'WINMAC_METAL_TRACE: waits for room' "$log"; then
            told=1; echo "record-frame: $(grep 'WINMAC_METAL_TRACE: waits for room' "$log" | tail -n 1 | sed 's/.*TRACE: //'). Free some room now: it is tried again every 5 seconds for three minutes."
        fi
    done
    if [ -e "$frames/taken" ]; then echo "record-frame: WRITTEN. Quit the title now; it is closed in three minutes."
        osascript -e 'display notification "Quit the title now. It is closed in three minutes." with title "AeroFrame: the frame is written"' 2>/dev/null || true
    else echo "record-frame: refused; the log has the reason (WINMAC_METAL_TRACE). Quit the title now; it is closed in three minutes."; fi
    sleep 180
    close "it was still open"
}
close() {
    echo "record-frame: closing the title: $1"
    WINEPREFIX="${WINEPREFIX:-$root/target/wineprefix-play}" "$root/target/wine-cx/bin/wineserver" -k 2>/dev/null || true
}
# The recorder's own memory goes to swap for as long as the title runs.
guard() {
    while sleep 10; do
        [ "$(df -g "$HOME" | awk 'NR == 2 {print $4}')" -ge 4 ] || { close "under 4 GB are free on the disk"; return; }
    done
}
echo "record-frame: compiling the pipelines for the recorder (up to 10 minutes the first time; the title starts by itself after it) ..."
warm && echo "record-frame: $(grep -a '^Metal pipelines:' "$frames/warm.log" | tail -n 1)" ||
    echo "record-frame: that did not work ($frames/warm.log): the title compiles them in play, with things missing for some minutes" >&2
[ "${WARM_ONLY:-0}" = 0 ] || exit 0
ask & asker=$!
guard & guarding=$!
trap 'kill $asker $guarding 2>/dev/null || true' EXIT INT TERM
"$here/evaluate.sh" || true
trace="$(find "$frames" -maxdepth 1 -name '*.gputrace' | head -n 1)"
if [ -z "$trace" ] || [ ! -e "$frames/taken" ]; then echo "no frame was written: the reason is above, or in the log at WINMAC_METAL_TRACE" >&2; exit 1; fi
log="$(find "$root/bench-logs" -name 'eval-*.log' -newer "$frames/start" 2>/dev/null | sort | tail -n 1)"
[ -z "$log" ] || cp "$log" "$frames/session.log"
echo "the frame: $trace ($(du -sh "$trace" | cut -f1))"
whole="${trace%.gputrace}-mended.gputrace"
python3 "$here/trace-ab.py" mend "$trace" "$whole" || whole="$trace"
echo "replaying it twice, to see that it is whole (a few minutes, 15 at most) ..."
python3 "$here/trace-ab.py" check "$whole" | tee "$frames/check.txt"
[ "${PIPESTATUS[0]}" = 0 ] || { echo "the recording is kept, but it did not pass: see $frames/check.txt" >&2; exit 1; }
echo "what it costs: tools/macos/trace-ab.py costs $whole"
