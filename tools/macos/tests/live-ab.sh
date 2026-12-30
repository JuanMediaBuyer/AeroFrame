#!/bin/sh
# WINMAC_METAL_LIVE_AB (tools/metal/bridge/live-ab.h): what it takes, the order of the sides, and that a cost put on one
# side only is found again on that side, whatever the scene does meanwhile. A clock of its own; no Metal, no waiting.
set -eu
ROOT=$(cd "$(dirname "$0")/../../.." && pwd); TMP=$(mktemp -d "${TMPDIR:-/tmp}/live-ab.XXXXXX"); trap 'rm -rf "$TMP"' EXIT
cat > "$TMP/t.m" <<'C'
#import <Foundation/Foundation.h>
#include <stdatomic.h>
#include <time.h>
#include <math.h>
#include <assert.h>
typedef unsigned long long u64;
#include "live-ab.h"
int main(void)
{
    const char *bad[] = { "", "residency", "residency:", "residency:1", "alias:601", "other:20", "alias:x", "fault:2", NULL };
    for (int i = 0; bad[i]; i++) { lab_read(bad[i]); assert(lab_what == LAB_NONE); }
    assert(!lab_step(5, 5));
    assert(name_residency() == (getenv("WINMAC_MTL4_NAME_RESIDENCY") == NULL));
    lab_read("alias:20"); assert(lab_what == LAB_ALIAS && lab_every == 20000000000ull);
    int set = name_residency(); atomic_store(&lab_side, 1); assert(name_residency() == set); // the other switch stays
    lab_read("ahead:20"); assert(lab_what == LAB_AHEAD && lab_other(LAB_AHEAD) && name_residency() == set);
    lab_read("fault:20"); assert(lab_what == LAB_FAULT && lab_other(LAB_FAULT) && !lab_other(LAB_AHEAD) && name_residency() == set);
    lab_read("residency:10"); assert(name_residency() != set && !lab_other(LAB_ALIAS)); atomic_store(&lab_side, 0); assert(name_residency() == set);
    u64 now = 1000000000ull, gpu = 0; int order[9] = {0}, k = 0, lines = 0, was = 0, turns = 0;
    for (int f = 0; f < 40000 && lab_changes < 40; f++) {
        int side = atomic_load(&lab_side);
        // The scene grows heavier all the time (30 to 45 ms); the other way costs 2 ms more of both.
        u64 cost = 30000000ull + (u64)(now / 40000ull) + (side ? 2000000ull : 0);
        if (f % 997 == 0) cost += 400000000ull; // a load: on neither account
        now += cost; gpu += cost;
        lines += lab_step(now, gpu);
        if (lab_turn[0]) { fprintf(stderr, "winmac_metal: %s\n", lab_turn); lab_turn[0] = 0; turns++; }
        if (atomic_load(&lab_side) != was || !f) { was = atomic_load(&lab_side); }
        if (lab_changes == (u64)k && k < 9) order[k++] = atomic_load(&lab_side);
    }
    int want[9] = {0, 1, 1, 0, 0, 1, 1, 0, 0};
    for (int i = 0; i < 9; i++) assert(order[i] == want[i]);
    double a = lab_sums[0].wall / 1e6 / lab_sums[0].frames, b = lab_sums[1].wall / 1e6 / lab_sums[1].frames;
    printf("as set %.2f ms, the other way %.2f ms, %d lines\n", a, b, lines);
    assert(fabs(b - a - 2.0) < 0.15 && lines == 10 && turns == 40);
    assert(lab_sums[0].wall == lab_sums[0].gpu);
    puts("live-ab: ok");
    return 0;
}
C
/usr/bin/clang -fobjc-arc -Wall -Werror -Wno-unused-function -I "$ROOT/tools/metal/bridge" "$TMP/t.m" -framework Foundation -o "$TMP/t"
env -u WINMAC_MTL4_NAME_RESIDENCY "$TMP/t" 2> "$TMP/turns.log"; WINMAC_MTL4_NAME_RESIDENCY=0 "$TMP/t" 2> /dev/null
# A line a turn, which sides.py reads: the 2 ms are found, by its own name only.
[ "$(grep -c 'residency sides: turn' "$TMP/turns.log")" = 40 ]
python3 "$ROOT/tools/macos/sides.py" --residency "$TMP/turns.log" | tee "$TMP/said"
grep -q 'frame ms in all: .*+[12]\.[0-9]* ms .*B is slower' "$TMP/said"
if python3 "$ROOT/tools/macos/sides.py" --fault "$TMP/turns.log" > /dev/null; then echo "FAIL: another comparison's lines were read"; exit 1; fi
