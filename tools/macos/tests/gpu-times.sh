#!/bin/sh
# The GPU profile's sums (tools/metal/bridge/gpu-times.h): programs alone and in mixed encoders apart, passes by their
# targets with empty ones apart, and WINMAC_METAL_GPU_TIMES_AFTER's window.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/winmac-gpu-times.XXXXXX")
trap 'rm -rf "$work"' EXIT
{
    cat <<'OBJC'
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
#include <assert.h>
#include <os/lock.h>
#include <stdatomic.h>
#include <unistd.h>
typedef uint64_t u64;
static id<MTLDevice> device;
static id<MTLCounterSet> gt_set;
static u64 now_ns(void) { return (u64)(CACurrentMediaTime() * 1e9); }
OBJC
    sed -n '/^#define GT_MAX/,/^                uint32_t pre_copies/p' "$root/tools/macos/metal-bridge.sh"
    echo '#include "gpu-times.h"'
    cat <<'OBJC'
int main(void)
{
    device = MTLCreateSystemDefaultDevice();
    assert(gt_env_level() == 0);
    usleep(300000);
    assert(gt_env_level() == 2);
    u64 ms = [device queryTimestampFrequency] / 1000;
    struct gt_rec r[5] = {
        { .kind = 0, .calls = 1, .pipe = 0xa0, .pipes = 1 }, { .kind = 0, .calls = 9, .pipe = 0xa0, .pipes = 3 },
        { .kind = 1, .calls = 7, .w = 864, .h = 480, .gx = 4, .gy = 70, .gz = 260 }, { .kind = 1, .w = 864, .h = 480, .gx = 4, .gy = 70, .gz = 260 },
        { .kind = 1, .calls = 2, .w = 864, .h = 480, .gx = 1, .gy = 115 } };
    const u64 t[10] = { 1, 1 + 2 * ms, 10 * ms, 15 * ms, 20 * ms, 23 * ms, 30 * ms, 31 * ms, 40 * ms, 44 * ms };
    gt_account_timestamps(t, r, 5, 1); // the first only opens the five seconds
    gt.last_ns -= 5100000000ull;
    gt_account_timestamps(t, r, 5, 1);
    assert(gt_dispatched(9000, 100000000) == 9000 && gt_env_level() == 2); // inside the window: nothing opens
    usleep(500000);
    assert(gt_env_level() == 0);
    assert(gt_dispatched(300, 100000000) == 300 && gt_env_level() == 0);   // 3,000 a second: not heavy
    assert(gt_dispatched(900, 100000000) == 900 && gt_env_level() == 2);   // 9,000: the profile again
    usleep(300000);
    assert(gt_env_level() == 0);
    gt_dispatched(900, 100000000);
    assert(gt_env_level() == 0);                                           // not twice within five minutes
    return 0;
}
OBJC
} > "$work/check.m"
/usr/bin/clang -Wno-unused -O2 -fobjc-arc -mmacosx-version-min=26.0 -framework Metal -framework Foundation -framework QuartzCore \
    -iquote "$root/tools/metal/bridge" "$work/check.m" -o "$work/check"
WINMAC_METAL_GPU_TIMES=2 WINMAC_METAL_GPU_TIMES_ROWS=600 WINMAC_METAL_GPU_TIMES_AFTER=0.2,0.4 WINMAC_METAL_GPU_TIMES_HEAVY=5000,0.2 "$work/check" 2> "$work/log" || { cat "$work/log"; exit 1; }
for line in 'profile (WINMAC_METAL_GPU_TIMES=2) starts' 'compute 7 ms in 2 encoders (10 dispatches), render 8 ms in 3 passes' \
    'by targets 864x480, 1 colours (first f115), depth f0: 4.0 ms in 1 passes, 2 draws' \
    'by targets 864x480, 4 colours (first f70), depth f260: 3.0 ms in 1 passes, 7 draws' \
    'by targets 864x480, 4 colours (first f70), depth f260, nothing drawn: 1.0 ms in 1 passes, 0 draws' \
    'by pipeline 0xa0: 5.0 ms in 1 encoders (1 with other pipelines too)' 'by pipeline 0xa0: 2.0 ms in 1 encoders (0 with other' \
    'profile (WINMAC_METAL_GPU_TIMES=2) ends' 'a heavy scene (9000 dispatches a second): the profile starts again'; do
    grep -Fq "$line" "$work/log" || { echo "missing: $line"; cat "$work/log"; exit 1; }
done
echo "GPU profile checks passed"
