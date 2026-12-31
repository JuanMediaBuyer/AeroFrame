#!/bin/bash
# One session with this build's validated settings, logged for reading afterwards: 1920x1080 from 864x480, FSR 4 Lite,
# no rays, no frame generation, the balanced ambient light.
#
#   WINMAC_GAME_EXE=/path/to/the/title.exe tools/macos/evaluate.sh [WINMAC_X=value ...]
#
# Play 45 minutes or more. Minutes 0 to 35 are the measurement. From 36 to 38 the GPU profiler runs by itself (the rate
# falls: that is the profiler). An argument changes one setting of the run (WINMAC_AMBIENT_FLOOR=0.30).
# At 38:30 the CPU profiler follows for 90 seconds (CPU_PROFILE=0 leaves it out). PROFILE_AFTER=0 leaves both profilers out, DRY=1 prints the settings and starts nothing.
# From minute 5 to 35 a change takes turns, off (A) and on (B), in the order A B B A:
#   WINMAC_METAL_EVICT_WALK   16 s each: unused textures are looked for a few at every present, not all in one frame of 15.
#                             On in the profile, so it stays on after the turns. Its line "step from frame to frame" is the one to read
# WINMAC_METAL_UPLOAD_NEAR and WINMAC_DSTORAGE_BEHIND took turns here until 26 December: no shorter frame. The second is off; the first
# is on again since the 30th, for a load that session did not have (profiles/m5-air-16gb.txt).
# Turns at the 30 fps cap tell nothing and are left out.
# Play where it is slow: driving through the city with traffic says most. Leave the menu's settings as they are for those
# minutes: what is changed there is told and its time left out.
# Should something flicker or break, note the time. SIDES=0 leaves the turns out (as the profile has it); a switch set in
# the environment or as an argument (WINMAC_METAL_EVICT_WALK=1) stays as set.
# The settings are profiles/m5-air-16gb.txt, those of every start on this Mac. PROFILE=<name>: those of profiles/<name>.txt over them (quality-050: 960x540
# and the title's texture bias; performance-720p: 1280x720 from 768x432; steady-936p: 1664x936 from the same; fidelity-720p: from 896x504, the title's own shading).
# TRIAL=1 with a profile that has WINMAC_TITLE_SET (fidelity-720p): instead of that change each of its parts is on and
# off in turns of 16 s from minute 5 on, and title-trial.py says what each costs. 32 minutes give five blocks of each of six parts.
# At the end session-report.py prints the goals (30 real fps, GPU time, slow frames, freezes, length) against what was reached.
# Afterwards `tools/macos/m5-air.sh adopt <log>` puts what this session proved into the everyday settings.
# THIS IS A TEST, NOT YOUR GAME: to play on in your own game, use `m5-air.sh play` (PROFILE works there too).
# The saves are played from a copy of bench-data/save (made by `bench.sh save`): yours are not written. What you save in a
# test stays in its copy, is never deleted, and at the end this tells how to go on from it (saves-folder.sh bring). It lies in
# ~/Downloads/WinMac-bench-data (WINMAC_BENCH_DATA): WinMac refuses to start with its data inside its own checkout.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"; root="$(cd "$here/../.." && pwd)"
tag="eval-$(date +%m%d-%H%M%S)"; after="${PROFILE_AFTER:-2160}"
[ -n "${WINMAC_GAME_EXE:-}" ] || { echo "set WINMAC_GAME_EXE to the title's executable" >&2; exit 2; }
[ -f "$WINMAC_GAME_EXE" ] || { echo "no file $WINMAC_GAME_EXE" >&2; exit 2; }
[ -d "$root/bench-data/save" ] || { echo "first: $here/bench.sh save" >&2; exit 1; }
data="${WINMAC_BENCH_DATA:-$HOME/Downloads/WinMac-bench-data}/$tag"
case "$data/" in "$root"/*) echo "WINMAC_BENCH_DATA has to lie outside $root" >&2; exit 2 ;; esac
if [ -n "${PROFILE:-}" ]; then
    [ -f "$here/profiles/$PROFILE.txt" ] || { echo "no profile $here/profiles/$PROFILE.txt" >&2; exit 2; }
    tag="$tag-$PROFILE"; data="$data-$PROFILE"
fi
arm64=""; [ "${WINMAC_WINE_ARM64:-0}" != 1 ] || arm64=1 # no CPU profile there
if [ "${TRIAL:-0}" != 0 ]; then SIDES=0; export WINMAC_TITLE_TRIAL="${WINMAC_TITLE_TRIAL:-16,300}"; fi
if [ "${SIDES:-1}" != 0 ]; then
    export WINMAC_METAL_EVICT_WALK="${WINMAC_METAL_EVICT_WALK:-sides:16,300,1792,on}"
fi
for kv in WINMAC_MTL4_FX_MARKS=1 WINMAC_METAL_CPU_TIMES=1 WINMAC_METAL_STATS=1 WINMAC_METAL_FRAME_TIMES=1 "$@"; do
    case "$kv" in *=*) export "${kv?}" ;; *) echo "not a setting: $kv" >&2; exit 2 ;; esac
done
# The build's own settings, with their reasons, as every start on this Mac has them (mac-profile.sh); what is set above wins.
export WINMAC_MAC_PROFILE=m5-air-16gb
# shellcheck source=tools/macos/mac-profile.sh
. "$here/mac-profile.sh"; mac_profile_apply "$here" || exit 1
# A session is long: said before it, should an accepted change have been lost since (optimizations.json).
python3 -I "$here/optimizations.py" check || echo "evaluate.sh: this build is not the one the list describes" >&2
WINMAC_DATA_DIR="Z:$(printf '%s' "$data" | tr / '\\')"; export WINMAC_DATA_DIR
if [ "$after" != 0 ]; then
    export WINMAC_METAL_GPU_TIMES=2 WINMAC_METAL_GPU_TIMES_AFTER="$after,120" WINMAC_METAL_GPU_TIMES_ROWS=600 WINMAC_PROGRAM_NAMES=1
    # Later, twice at most, 20 s of a crowd: what sets the frames of 45 ms is in no profile yet.
    export WINMAC_METAL_GPU_TIMES_HEAVY="${WINMAC_METAL_GPU_TIMES_HEAVY:-60000,20}"
    # Inside the profiler's minutes, which nothing is measured from: who reads what each program writes, for two moments.
    export WINMAC_METAL_LINEAGE="${WINMAC_METAL_LINEAGE:-Z:$(printf '%s' "$root/bench-logs/$tag.lineage" | tr / '\\')@$((after + 30)),$((after + 90))}"
    # Then a minute and a half of what every thread does: the title's own keep six cores busy, and whether that is work or
    # waiting in a loop is not known. A look at a thread every 5 ms; those that fault often are looked at far less (the risk).
    # Native ARM64 Wine: only on demand, since the sampler takes waiting threads there for running ones (its tests say so).
    # It can also end the process there: suspending a thread that faults crashed 7 of 49 loaded runs of its tests.
    if [ "${CPU_PROFILE:-$([ -n "$arm64" ] && echo 0 || echo 1)}" != 0 ]; then
        export WINMAC_PROFILE="${WINMAC_PROFILE:-Z:$(printf '%s' "$root/bench-logs/$tag.cpu.txt" | tr / '\\')}" WINMAC_PROFILE_AFTER=$((after + 150))
        export WINMAC_PROFILE_FOR=90 WINMAC_PROFILE_MS=5 WINMAC_PROFILE_WRITE=30 WINMAC_PROFILE_RISK=0.001
    fi
fi
if [ "${DRY:-0}" != 0 ]; then env | grep -E '^(WINMAC|RAYS)' | sort; exit 0; fi
# A first start prepares the shaders into the prefix: several GB.
free=$(df -g "$root" | awk 'NR == 2 {print $4}')
[ "$free" -ge 10 ] || { echo "$free GB free on the disk: 10 are needed for the shader cache" >&2; exit 1; }
! pgrep -qf 'winmac\.exe' || { echo "the title is running already: quit it first" >&2; exit 1; }
mkdir -p "$(dirname "$data")" "$root/bench-logs"
# The shaders first, as a step of its own. If it fails, or FSR 4 is asked for and its bridge is older than its source,
# nothing is started: such a session would measure something else.
prep="$root/bench-logs/$tag.prepare"
echo "preparing the shaders: about 10 minutes the first time with a build, some seconds after that (log: $prep)"
if ! WINMAC_PREWARM=only "$here/repro-native.sh" "$WINMAC_GAME_EXE" > "$prep" 2>&1; then
    tail -4 "$prep" >&2; echo "the shader preparation failed, the title was not started. Log: $prep" >&2; exit 1
fi
if [ "${WINMAC_FSR4:-0}" != 0 ] && grep 'MetalFX temporal upscales' "$prep" >&2; then
    echo "the title was not started: it would run without FSR 4" >&2; exit 1
fi
cp -Rc "$root/bench-data/save" "$data"
began="$(mktemp "${TMPDIR:-/tmp}/evaluate.XXXXXX")"
# At the end, however it ends: what was saved in this test is not in your own game, and how it gets there.
told_saves() {
    [ -e "$began" ] || return 0
    if [ -n "$(find "$data"/*/saves -type f -newer "$began" 2>/dev/null | head -n 1)" ]; then
        printf '\nYOU SAVED IN THIS TEST. That is NOT in your own game; it is kept in\n  %s\n' "$data"
        printf 'To go on from it in your own game (yours is kept in Backups):\n  "%s" bring "%s"\n' "$here/saves-folder.sh" "$data"
    fi
    rm -f "$began"
}
echo "A TEST: it starts from the save of $(date -r "$(find "$data"/*/saves -type f -exec stat -f %m {} + | sort -n | tail -n 1)" '+%d %b %H:%M') and does not touch your own game."
# The GPU's clock and each thread's energy beside it (tools/metal/power-sample), where it builds.
power_sample="$root/target/power-sample"
[ "$power_sample" -nt "$root/tools/metal/power-sample/power-sample.m" ] || /usr/bin/clang -O2 -fobjc-arc -framework Foundation \
    -framework IOKit -lIOReport "$root/tools/metal/power-sample/power-sample.m" -o "$power_sample" 2>/dev/null || power_sample=""
# shellcheck source=tools/macos/sys-sample.sh
. "$here/sys-sample.sh"
sample > "$root/bench-logs/$tag.sys" 2>/dev/null & sampler=$!
trap 'kill $sampler 2>/dev/null; told_saves' EXIT INT TERM
"$here/play-logged.sh" "$tag"
log="$root/bench-logs/$tag.log"
for f in "$root/bench-logs/$tag.lineage".*; do
    [ -f "$f" ] && { python3 "$root/tools/metal/lineage.py" "$f" --log "$log" | tail -1; }
done
cpu="$root/bench-logs/$tag.cpu.txt"
if [ -f "$cpu" ]; then
    "$here/symbolize-profile.sh" "$cpu" > "$cpu.named" 2>/dev/null && mv "$cpu.named" "$cpu" || rm -f "$cpu.named"
    echo "what each thread did in minutes 38 to 40: $cpu"
fi
# shellcheck disable=SC2086 # no option: no word
turns() { echo "$2:"; python3 "$here/sides.py" $1 "$log" || true; }
if [ -n "${WINMAC_METAL_SIDES:-}" ]; then turns "" "compute barriers, B the tracker's (WINMAC_METAL_BARRIER_TRACK=${WINMAC_METAL_BARRIER_TRACK:-0})"; fi
case "${WINMAC_METAL_HELPER_PRIORITY:-}" in sides:*) turns --helper "threads a submission waits for, B at its priority" ;; esac
case "${WINMAC_RECORD_PRIORITY:-}" in sides:*) turns --recorder "the title's recording threads, B at a raised priority" ;; esac
case "${WINMAC_METAL_LEAN_SYNC:-}" in sides:*) turns --lean "descriptor slots, B mirrored without shared locks" ;; esac
case "${WINMAC_SKIP_FINAL_GATHER:-}" in sides:*) turns --gather "the probes' final gather, B left out" ;; esac
case "${WINMAC_METAL_UPLOAD_AHEAD:-}" in sides:*) turns --ahead "changed textures, B read ahead of the submission" ;; esac
case "${WINMAC_METAL_UPLOAD_NEAR:-}" in sides:*) turns --near "changed textures, B read by the submitting thread too" ;; esac
case "${WINMAC_DSTORAGE_BEHIND:-}" in sides:*) turns --behind "streamed files, B read and inflated behind the title's threads" ;; esac
case "${WINMAC_METAL_REAP_IDLE:-}" in sides:*) turns --idle "release of done Metal objects, B while the encoding thread waits" ;; esac
case "${WINMAC_METAL_EVICT_WALK:-}" in sides:*) turns --walk "unused textures, B found and let go a few a present" ;; esac
case "${WINMAC_ARENA_AHEAD:-}" in sides:*) turns --arena "streamed memory, B its next 32 MiB made ahead" ;; esac
case "${WINMAC_DSTORAGE_NOCACHE:-}" in sides:*) turns --nocache "streamed files, B read past macOS's file cache" ;; esac
case "${WINMAC_METAL_SPARE_TEXTURES:-}" in sides:*) turns --spare "new textures, B made of ones let go before" ;; esac
case "${WINMAC_METAL_SUBMIT_PRIORITY:-}" in *:sides:*) turns --submit "the encoding thread, B at a fixed priority" ;; esac
case "${WINMAC_RECORD_LIMIT:-}" in *:sides:*) turns --record "recording threads, B no more than ${WINMAC_RECORD_LIMIT%%:*} at once" ;; esac
case "${WINMAC_METAL_HELPER_PRIORITY:-}+${WINMAC_RECORD_LIMIT:-}" in sides:2,*+*:sides:4,*) turns --pair "these two together" ;; esac
case "${WINMAC_METAL_FAST_BUFFERS:-}" in sides:*) turns --fast "slots of plain buffer views, B from their records alone" ;; esac
case "${WINMAC_MTL4_DRY_SPLIT:-}" in sides:*) turns --split "submissions, B in pieces while the GPU is dry" ;; esac
case "${WINMAC_METAL_HEAP_EARLY:-}" in sides:*) turns --heap "descriptor slots, B mirrored ahead of the submissions" ;; esac
case "${WINMAC_FENCE_WAIT:-}" in sides:*) turns --fence "the title's wait for the GPU, B asleep" ;; esac
case "${WINMAC_METAL_REAP_THREAD:-}" in sides:*) turns --release "release of done Metal objects, B a thread of its own" ;; esac
if [ -n "${WINMAC_TITLE_TRIAL:-}" ]; then echo "the title's own shading, part by part:"; python3 "$here/title-trial.py" "$log" || true; fi
# The goals against what was reached: before the profilers, and after them if the session was that long.
# Under Apple's recorder (record-frame.sh) the rate says nothing.
[ "${MTL_CAPTURE_ENABLED:-0}" = 0 ] || exit 0
python3 "$here/session-report.py" "$log" 300 "$([ "$after" = 0 ] && echo 1e9 || echo "$after")" | tee "$root/bench-logs/$tag.report" || true
[ "$after" = 0 ] || python3 "$here/session-report.py" "$log" "$((after + 420))" 1e9 | { grep -v ': too few' || true; } | tee -a "$root/bench-logs/$tag.report" || true
