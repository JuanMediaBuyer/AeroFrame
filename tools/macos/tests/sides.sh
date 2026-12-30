#!/bin/sh
# tools/metal/bridge/sides.h and tools/macos/sides.py: the turns come in the order A B B A within the window, the mode is
# the one asked for in B and as set outside, nothing happens unset, and the script finds a difference put there, and none
# where there is none.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/winmac-sides.XXXXXX")
trap 'rm -rf "$work"' EXIT
# `! command` alone never ends a script under set -e
no() { if "$@"; then echo "sides: should have failed: $*" >&2; exit 1; fi; }
cat > "$work/check.m" <<'OBJC'
#import <Foundation/Foundation.h>
#include <assert.h>
#include <stdatomic.h>
#include <stdlib.h>
typedef uint64_t u64;
static u64 clock_ns = 5000000000ull;
static u64 now_ns(void) { return clock_ns; }
#include "sides.h"
int main(int argc, char **argv)
{
    double gain = argc > 1 ? atof(argv[1]) : 0; const char *said = getenv("WINMAC_METAL_SIDES");
    if (!said) { for (int i = 0; i < 1000; i++) { assert(sides_serial(3) == 3); sides_frame(); clock_ns += 40000000; } return 0; }
    assert(sides_serial(3) == 3);
    int seen[2] = {0}; char order[64] = {0}; long was = -1;
    for (int i = 0; i < 9000; i++) {
        double at = (clock_ns - 5000000000ull) / 1e9, ms = 36 + 4 * sin(at / 40) + (drand48() - 0.5);
        int mode = sides_serial(3), in = at >= 10 && at < 10 + 8 * 32; long turn = in ? (long)((at - 10) / 8) : -1;
        assert(mode == (in && ((turn & 3) == 1 || (turn & 3) == 2) ? 0 : 3));
        if (turn >= 0 && turn < 32 && turn != was) order[turn] = mode ? 'A' : 'B';
        was = turn; if (in) seen[mode == 0]++;
        if (mode == 0) ms -= gain;
        atomic_fetch_add(&sides_busy_ns, (u64)(ms * 1e6)); clock_ns += (u64)((ms + 3) * 1e6); sides_frame();
    }
    assert(!strncmp(order, "ABBAABBAABBAABBAABBAABBAABBAABBA", 32) && seen[0] > 1000 && seen[1] > 1000);
    return 0;
}
OBJC
for arch in arm64 x86_64; do
    /usr/bin/clang -arch $arch -O2 -fobjc-arc -framework Foundation -iquote "$root/tools/metal/bridge" "$work/check.m" -o "$work/check"
    [ -z "$("$work/check" 2>&1)" ]
    for gain in 0 1.5; do
        WINMAC_METAL_SIDES=8,10,256 "$work/check" $gain 2> "$work/$gain.log"
        python3 "$root/tools/macos/sides.py" "$work/$gain.log" > "$work/$gain.txt"
    done
    grep -q "GPU ms a frame.*no difference shown" "$work/0.txt" || { cat "$work/0.txt"; exit 1; }
    grep -q "GPU ms a frame.*-1\.[3-7].*B is quicker" "$work/1.5.txt" || { cat "$work/1.5.txt"; exit 1; }
done
cat "$work/1.5.txt"
echo "sides.sh: the turns, the unset case and the reading of the lines passed"
# The release's turns, as metal/letgo.rs writes them: a slower B is found, and none where there is none.
for gain in 0 3; do
    python3 - "$gain" > "$work/release.log" <<'PY'
import random, sys
random.seed(7)
for t in range(96):
    b = (t & 3) in (1, 2)
    ms = 40 + t / 40 + random.gauss(0, 0.6) + (float(sys.argv[1]) if b else 0)
    print(f"  INFO winmac_gpu::metal::memory: release sides: turn {t} side {'AB'[b]}: 190 frames in 7.25 s, {ms:.3f} ms a frame, P95 {ms * 1.3:.3f} ms, 0 over 100 ms")
PY
    python3 "$root/tools/macos/sides.py" --release "$work/release.log" > "$work/release.txt"
    if [ "$gain" = 0 ]; then grep -q "frame ms in all: .*no difference shown" "$work/release.txt"; else grep -q "frame ms in all: .*B is slower" "$work/release.txt"; fi || { cat "$work/release.txt" >&2; exit 1; }
    # The descriptor mirror's turns are the same lines under their own name.
    sed 's/release sides:/heap sides:/' "$work/release.log" > "$work/heap.log"
    python3 "$root/tools/macos/sides.py" --heap "$work/heap.log" | grep -q "frame ms in all: .*$([ "$gain" = 0 ] && echo 'no difference shown' || echo 'B is slower')"
    no python3 "$root/tools/macos/sides.py" --release "$work/heap.log" > /dev/null
    # Neither reads the other's lines.
    no python3 "$root/tools/macos/sides.py" "$work/release.log" > /dev/null
done
echo "release sides: ok"
# --near also says what the uploads cost by themselves: 0.8 ms less in streaming frames is found where the frame shows nothing.
python3 - > "$work/near.log" <<'PY'
import random
random.seed(11)
for t in range(64):
    b = (t & 3) in (1, 2)
    ms, up = 36 + random.gauss(0, 1.2), 3.0 + random.gauss(0, 0.3) - (0.8 if b else 0)
    print(f"2026-12-26T18:{10 + t // 60:02}:{t % 60:02}.000000Z  INFO winmac_gpu::metal: near uploads: turn {t} side {'AB'[b]}: 90 frames, {up / 3:.3f} ms of uploads a frame; {0 if t < 4 else 20} with 10 textures to read or more, {up:.3f} ms of uploads, {ms + 2:.3f} ms a frame")
    print(f"  INFO winmac_gpu::metal: near sides: turn {t} side {'AB'[b]}: 90 frames in 3.25 s, {ms:.3f} ms a frame, P95 {ms * 1.3:.3f} ms, step 2.000 ms, 0 over 100 ms")
PY
python3 "$root/tools/macos/sides.py" --near "$work/near.log" | tee "$work/near.txt"
grep -q "frame ms in all: .*no difference shown" "$work/near.txt"
grep -q "uploads ms in streaming frames: A [23]\.[0-9]*, B 2\.[0-9]*: -0\.[5-9][0-9]* ms .*B is quicker; 15 blocks" "$work/near.txt"
echo "near uploads: ok"
# The helpers' priority and the recording limit together: each alone and both are told apart.
python3 - > "$work/pair.log" <<'PY'
import math, random
random.seed(3)
side = lambda t: (t & 3) in (1, 2)
for t in range(896):
    h, r = side(t), side(t // 2)
    ms = 41 + 3 * math.sin(t / 60) + (-1.2 if h and r else -1.0 if h else -0.8 if r else 0) + random.gauss(0, 1.2)
    print(f"  INFO winmac_gpu::helper_rank: helper sides: turn {t} side {'AB'[h]}: 30 frames in 1.25 s, {ms:.3f} ms a frame, P95 {ms * 1.3:.3f} ms, 0 over 100 ms")
PY
python3 "$root/tools/macos/sides.py" --pair "$work/pair.log" > "$work/pair.txt"
grep -Eq "priority alone: -(0\.[89]|1\.[01])" "$work/pair.txt" && grep -Eq "limit alone: -0\.[6-9]" "$work/pair.txt" && grep -Eq "^both: -1\.[0-4]" "$work/pair.txt" || { cat "$work/pair.txt" >&2; exit 1; }
python3 "$root/tools/macos/sides.py" --helper "$work/pair.log" | grep -q "frame ms in all: .*B is quicker"
echo "two together: ok"
# Work done in one frame of many: the mean says nothing, the step from frame to frame does. Old lines have no step.
python3 - > "$work/step.log" <<'PY'
import random
random.seed(9)
for t in range(112):
    b = (t & 3) in (1, 2)
    ms = 41 + random.gauss(0, 0.8)
    print(f"x walk sides: turn {t} side {'AB'[b]}: 380 frames in 15.25 s, {ms:.3f} ms a frame, P95 {ms * 1.3:.3f} ms, step {random.gauss(5.6 if b else 6.9, 0.5):.3f} ms, 0 over 100 ms")
PY
python3 "$root/tools/macos/sides.py" --walk "$work/step.log" > "$work/step.txt"
grep -q "frame ms in all: .*no difference shown" "$work/step.txt" && grep -q "step from frame to frame, ms: .*B is quicker" "$work/step.txt" || { cat "$work/step.txt" >&2; exit 1; }
[ "$(python3 "$root/tools/macos/sides.py" --helper "$work/pair.log" | grep -c "step from")" = 0 ]
echo "the step from frame to frame: ok"
# The helpers' turns and the fast buffers', of one length: with one, the other, both or neither quicker, each is told alone.
for real in "-1.5 0" "0 -1.5" "-1.2 -1.2" "1.2 -1.2" "0 0"; do
    # shellcheck disable=SC2086 # two numbers
    python3 - $real > "$work/two.log" <<'PY'
import random, sys
random.seed(11)
helper, fast = map(float, sys.argv[1:])
side = lambda t: (t & 3) in (1, 2)
for t in range(896):
    h, f = side(t), side(t) != side(t // 32)
    ms = 41 + helper * h + fast * f + random.gauss(0, 1.2)
    for what, b in (("helper", h), ("fast", f)):
        print(f"x {what} sides: turn {t} side {'AB'[b]}: 30 frames in 1.25 s, {ms:.3f} ms a frame, P95 {ms * 1.3:.3f} ms, 0 over 100 ms")
PY
    for one in "--helper ${real% *}" "--fast ${real#* }"; do
        case "${one#* }" in 0) say="no difference shown" ;; -*) say="B is quicker" ;; *) say="B is slower" ;; esac
        python3 "$root/tools/macos/sides.py" "${one% *}" "$work/two.log" > "$work/two.txt"
        grep -q "frame ms in all: .*$say" "$work/two.txt" || { echo "$real, $one" >&2; cat "$work/two.txt" >&2; exit 1; }
    done
done
echo "two of one length: ok"
# Frame generation switched on in the menu for two minutes, with every B turn of those 15 ms longer: left out, and told.
python3 - > "$work/menu.log" <<'PY'
import datetime, random
random.seed(5)
start = datetime.datetime(2026, 12, 23, 16, 0, 0)
said = {30: "on", 45: "off"}
for t in range(160):
    at = f"{(start + datetime.timedelta(seconds=8 * (t + 1))).isoformat()}.000000Z"
    b = (t & 3) in (1, 2)
    if t in said:
        print(f"{at} INFO winmac_gpu::x: a line before it\nwinmac_metal: MetalFX frame interpolation {said[t]}")
    ms = 41 + random.gauss(0, 0.6) + (15 if b and 30 <= t < 45 else 0)
    print(f"{at} INFO winmac_gpu::metal::memory: lean sides: turn {t} side {'AB'[b]}: 190 frames in 8.00 s, {ms:.3f} ms a frame, P95 {ms * 1.3:.3f} ms, 0 over 100 ms")
PY
python3 "$root/tools/macos/sides.py" --lean "$work/menu.log" > "$work/menu.txt"
grep -q "frame ms in all: .*no difference shown" "$work/menu.txt" && grep -q "without 1[12][0-9] s in which frame generation was switched" "$work/menu.txt" || { cat "$work/menu.txt" >&2; exit 1; }
# Without the menu's lines the same turns say otherwise: the test tells them apart.
grep -v interpolation "$work/menu.log" > "$work/plain.log"
! python3 "$root/tools/macos/sides.py" --lean "$work/plain.log" | grep -q "frame ms in all: A 41.*no difference shown.*without" || exit 1
[ "$(python3 "$root/tools/macos/sides.py" --lean "$work/plain.log" | grep -c switched)" = 0 ]
echo "switched in the menu: ok"
