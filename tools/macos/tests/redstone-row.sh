#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# AMD Redstone at 3x and 4x (redstone-row.h, fg-late.h), as the bridge calls it, without a window and without a title:
#   sh tools/macos/tests/redstone-row.sh [FOLDER]
# FOLDER: Redstone's folder; without one the pictures are left out. A made-up scene at a third, two thirds, a quarter and three quarters, each held against the picture that has to be there and against
# the nearest one there is without it; the picture in the middle must not change by it. And how many pictures a frame gets, for real rates from 12 to 60 a second (fg_pictures_for).
set -e
folder="${1:-$HOME/Library/Application Support/WinMac/redstone}"
here="$(cd "$(dirname "$0")/../../metal/bridge" && pwd)"
work="$(mktemp -d)"
trap 'rm -r "$work"' EXIT
{ echo '#include <math.h>'; echo '#include <stdio.h>'
  sed -n '/^static struct { double due, last, step; } fg_plan;/,/^}/p' "$here/fg-late.h"
  cat <<'C'
static int bad;
// Frames `fps` a second, every fourth `shake` seconds late: how many pictures each gets, and how far the screen is behind at most.
static double run(double fps, int most, double hz, double shake, int *top, double *behind)
{
    fg_plan.due = fg_plan.last = fg_plan.step = 0;
    double sum = 0, shown = 0; *top = 0; *behind = 0;
    for (int i = 0; i < 1200; i++) {
        const double now = 1 + i / fps + (i % 4 == 0 ? shake : 0);
        const int n = fg_pictures_for(now, 1 / hz, most);
        // What the screen really does with them: a made one that is behind when the next frame comes is left out, so count only what is asked for here.
        if (i < 200) continue;
        sum += n; if (n > *top) *top = n;
        shown = (shown > now ? shown : now) + (n - 1) / hz; // the title's own picture is shown whatever comes
        if (shown - now > *behind) *behind = shown - now;
    }
    return sum / 1000;
}
static void check(int good, const char *what) { printf("  %s: %s\n", good ? "ok" : "FAILED", what); bad |= !good; }
int main(void)
{
    const double rates[] = { 12, 15, 18, 20, 22, 24.4, 27, 30, 40, 60 };
    int good2 = 1, over = 0, under = 0, late = 0;
    for (int m = 2; m <= 4; m++) for (int j = 0; j < 2; j++) {
        printf("  up to %dx%s:", m, j ? ", uneven" : "");
        for (unsigned i = 0; i < sizeof rates / sizeof *rates; i++) {
            int top; double behind; const double mean = run(rates[i], m, 60, j ? 0.004 : 0, &top, &behind), room = 60 / rates[i];
            printf(" %g->%.2f", rates[i], mean);
            if (m == 2 && mean != 2) good2 = 0;
            const double want = fmin(fmax(room, 2), m);
            if (mean > want + 0.03) over = 1;
            if (mean < want - (j ? 0.12 : 0.05)) under = 1;
            if (behind > (top - 1) / 60.0 + (rates[i] > 30 ? 9 : 1.5 / 60)) late = 1;
        }
        printf("\n");
    }
    check(good2, "2x is always one made picture for a real one");
    check(!over, "never more than the screen has refreshes for");
    check(!under, "and as many as it has");
    check(!late, "nothing piles up");
    int top; double behind;
    check(run(30, 4, 60, 0.004, &top, &behind) == 2 && top == 2, "30 real ones on 60 Hz: never more than two");
    return bad;
}
C
} > "$work/plan.c"
/usr/bin/clang -O2 -Wall -o "$work/plan" "$work/plan.c" -lm
echo "how many"; "$work/plan" || { echo "redstone-row: FAILED"; exit 1; }
[ -d "$folder" ] || { echo "redstone-row: ok (the pictures left out: Redstone is not set up here)"; exit 0; }
cat > "$work/t.mm" <<'MM'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include "redstone.h"
#include <cmath>
#include <string>
#include <time.h>
#include <unistd.h>
#include <vector>
enum { W = 1920, H = 1080, SW = 960, SH = 540, LAST = 6 };
static double now() { return double(clock_gettime_nsec_np(CLOCK_UPTIME_RAW)) / 1e6; }
// t: in twelfths of a picture, so a third and a quarter are whole
static bool in_box(int x, int y, int t) { return x >= 1400 - 2 * t && x < 1730 - 2 * t && y >= 420 + t && y < 680 + t; }
// Something moves in here that no motion vector tells of, like in a mirror: only the networks can find the way.
static bool in_window(int x, int y) { return x >= 240 && x < 880 && y >= 460 && y < 860; }
static uint32_t dot(int x, int y) { uint32_t h = uint32_t(x) * 73856093u ^ uint32_t(y) * 19349663u; h ^= h >> 13; h *= 0x5bd1e995u; return (h ^ (h >> 15)) & 63; }
static int soft(int x, int y, int c)
{
    const int a = x / c, b = y / c, fx = x % c, fy = y % c;
    return int((dot(a, b) * uint32_t((c - fx) * (c - fy)) + dot(a + 1, b) * uint32_t(fx * (c - fy)) + dot(a, b + 1) * uint32_t((c - fx) * fy) + dot(a + 1, b + 1) * uint32_t(fx * fy)) / uint32_t(c * c));
}
typedef std::vector<uint8_t> Bytes;
static Bytes color(int t)
{
    Bytes p(size_t(W * H * 4));
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
        const bool box = in_box(x, y, t), window = !box && in_window(x, y);
        const int u = box ? x + 2 * t : window ? x - t + 640 : x + t + 64, v = box ? y - t + 200 : window ? y + t : y, n = soft(u, v, 7), m = soft(u, v, 40);
        uint8_t *c = &p[size_t(y * W + x) * 4];
        c[0] = uint8_t(box ? 20 + n : 60 + n + m); c[1] = uint8_t(box ? 40 + 80 * ((u / 18 + v / 18) & 1) + n : 40 + n + 2 * m);
        c[2] = uint8_t(box ? 170 + n : 60 + 70 * ((u / 24 + v / 24) & 1) + n); c[3] = 255;
    }
    return p;
}
static double off(const Bytes &a, const Bytes &b)
{
    double sum = 0, n = 0;
    for (int y = 48; y < H - 48; y++) for (int x = 48; x < W - 48; x++) for (int i = 0; i < 3; i++) { const size_t at = size_t(y * W + x) * 4 + size_t(i); sum += abs(a[at] - b[at]); n++; }
    return sum / n;
}
static uint16_t half(float f) { const _Float16 v = _Float16(f); uint16_t b; memcpy(&b, &v, 2); return b; }
static int failed;
static void check(bool good, const char *what) { printf("  %s: %s\n", good ? "ok" : "FAILED", what); if (!good) failed++; }
static id<MTLDevice> device;
static id<MTL4CommandQueue> q, dq;
static id<MTLFence> fence;
static id<MTLSharedEvent> done;
static uint64_t value;
static id<MTLTexture> texture(MTLPixelFormat f, int w, int h)
{
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:f width:NSUInteger(w) height:NSUInteger(h) mipmapped:NO];
    d.usage = MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite; d.storageMode = MTLStorageModeShared;
    return [device newTextureWithDescriptor:d];
}
static id<MTLTexture> colors[2], depth, motion, out;
static id<MTLResidencySet> set;
static Bytes read(id<MTLTexture> from) // the bridge's own are private
{
    id<MTLTexture> to = texture(MTLPixelFormatBGRA8Unorm, W, H);
    id<MTLCommandQueue> old = [device newCommandQueue];
    id<MTLCommandBuffer> cb = [old commandBuffer];
    id<MTLBlitCommandEncoder> e = [cb blitCommandEncoder];
    [e copyFromTexture:from toTexture:to];
    [e endEncoding]; [cb commit]; [cb waitUntilCompleted];
    Bytes b(size_t(W * H * 4));
    [to getBytes:b.data() bytesPerRow:W * 4 fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0];
    return b;
}
static std::vector<Bytes> real;
// Picture k and, with n, the ones at at[]. 1: the graphics chip made it, 2: the Neural Engine. *more: whether the others are there.
static int one(int k, bool reset, Bytes *middle, const float *at, int n, Bytes *others, bool *more, double *ms)
{
    std::vector<float> z(size_t(SW * SH)); std::vector<uint16_t> v(size_t(SW * SH * 2));
    for (int y = 0; y < SH; y++) for (int x = 0; x < SW; x++) {
        const bool box = in_box(2 * x + 1, 2 * y + 1, 12 * k); const size_t p = size_t(y * SW + x);
        z[p] = box ? 0.0625f : 0.015625f; v[2 * p] = half(box ? 12 : 6); v[2 * p + 1] = half(box ? -6 : 0);
    }
    [colors[k & 1] replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:real[size_t(k)].data() bytesPerRow:W * 4];
    [depth replaceRegion:MTLRegionMake2D(0, 0, SW, SH) mipmapLevel:0 withBytes:z.data() bytesPerRow:SW * 4];
    [motion replaceRegion:MTLRegionMake2D(0, 0, SW, SH) mipmapLevel:0 withBytes:v.data() bytesPerRow:SW * 4];
    struct redstone_picture p = {};
    p.now = colors[k & 1]; p.before = colors[!(k & 1)]; p.out = out; p.depth = depth; p.motion = motion;
    p.w = SW; p.h = SH; p.mv_sx = 1; p.mv_sy = 1; p.near_plane = 0.1f; p.far_plane = 0; p.fov = 60; p.reversed = 1; p.reset = reset; p.late = true;
    id<MTL4CommandAllocator> room = [device newCommandAllocator];
    id<MTL4CommandBuffer> cb = [device newCommandBuffer];
    [cb beginCommandBufferWithAllocator:room]; [cb useResidencySet:set];
    id keep = nil; char why[300] = "";
    int got = redstone_make(cb, &p, ^(id<MTL4ComputeCommandEncoder>) {}, fence, &keep, why, sizeof why);
    [cb endCommandBuffer];
    if (got < 0) { printf("  refused: %s\n", why); return got; }
    [q commit:&cb count:1]; [q signalEvent:done value:++value]; [done waitUntilSignaledValue:value timeoutMS:4000];
    if (got == 2 && !redstone_finish(keep, dq, why, sizeof why)) { printf("  left out: %s\n", why); got = -2; }
    if (more) *more = false;
    if (got > 0 && n && redstone_between_ready(keep)) {
        [dq signalEvent:done value:++value]; [done waitUntilSignaledValue:value timeoutMS:4000];
        id<MTLTexture> made[2] = { nil, nil };
        const double from = now();
        const bool good = redstone_between(keep, dq, at, n, made, why, sizeof why);
        [dq signalEvent:done value:++value]; [done waitUntilSignaledValue:value timeoutMS:4000];
        if (ms) *ms = now() - from;
        if (!good) printf("  no others: %s\n", why);
        else { for (int i = 0; i < n; i++) others[i] = read(made[i]); if (more) *more = true; }
    } else { [dq signalEvent:done value:++value]; [done waitUntilSignaledValue:value timeoutMS:4000]; }
    if (middle) *middle = read(out);
    return got;
}
static bool until(int most, bool want, bool neural) // until the others are there, or gone; and the Neural Engine, if it is wanted
{
    const float at[2] = { 0.25f, 0.75f }; Bytes b[2]; bool more = false;
    redstone_pictures_want(most);
    for (const double end = now() + 30000; now() < end; usleep(20000)) { one(0, true, nullptr, nullptr, 0, nullptr, nullptr, nullptr); const int got = one(1, false, nullptr, at, 2, b, &more, nullptr); if (more == want && (!neural || got == 2)) return true; }
    return false;
}
int main()
{
    @autoreleasepool {
        setvbuf(stdout, nullptr, _IOLBF, 0);
        device = MTLCreateSystemDefaultDevice(); q = [device newMTL4CommandQueue]; dq = [device newMTL4CommandQueue]; fence = [device newFence]; done = [device newSharedEvent];
        for (int k = 0; k <= LAST; k++) real.push_back(color(12 * k));
        set = [device newResidencySetWithDescriptor:[MTLResidencySetDescriptor new] error:nil];
        for (int i = 0; i < 2; i++) [set addAllocation:colors[i] = texture(MTLPixelFormatBGRA8Unorm, W, H)];
        [set addAllocation:depth = texture(MTLPixelFormatR32Float, SW, SH)]; [set addAllocation:motion = texture(MTLPixelFormatRG16Float, SW, SH)]; [set addAllocation:out = texture(MTLPixelFormatBGRA8Unorm, W, H)];
        [set commit];
        char why[300] = "";
        if (!redstone_there(device, why, sizeof why)) { printf("%s\n", why); return 1; }
        int ready;
        while (!(ready = redstone_ready(MTLPixelFormatBGRA8Unorm, W, H, why, sizeof why))) usleep(20000);
        if (ready < 0) { printf("%s\n", why); return 1; }
        // 2x to begin with: nothing of it is there, however long it goes on.
        std::vector<Bytes> plain(LAST + 1);
        const float third[2] = { 1.0f / 3, 2.0f / 3 }, quarter[2] = { 0.25f, 0.75f };
        bool more = false; Bytes b[2];
        for (int k = 0; k <= LAST; k++) one(k, !k, &plain[size_t(k)], third, 2, b, &more, nullptr);
        usleep(300000); one(0, true, nullptr, nullptr, 0, nullptr, nullptr, nullptr); one(1, false, nullptr, third, 2, b, &more, nullptr);
        check(!more, "2x: none of the others' programs and memory");
        const size_t before = device.currentAllocatedSize;
        for (int way = 0; way < 2; way++) {
            const bool neural = way == 1;
            if (neural && access((std::string(getenv("WINMAC_REDSTONE_ROOT")) + "/neural/1920x1080/redstone.json").c_str(), R_OK)) { printf("  the Neural Engine left out: not set up\n"); continue; }
            redstone_neural_want(neural);
            check(until(3, true, neural), neural ? "with the Neural Engine: the others are there" : "3x chosen: the others are there");
            if (!neural) printf("  memory for them: %.0f MB\n", double(device.currentAllocatedSize - before) / 1048576);
            for (int turn = 0; turn < 2; turn++) {
                const float *at = turn ? quarter : third;
                bool same = true, all = true, good = true; double sum = 0, mid = 0, ms = 0, plainly = 0;
                for (int k = 0; k <= LAST; k++) {
                    Bytes m; double t = 0;
                    const int got = one(k, !k, &m, at, 2, b, &more, &t);
                    if (!k) continue;
                    if (got != (neural ? 2 : 1) || !more) { all = false; continue; }
                    if (!neural && m != plain[size_t(k)]) same = false;
                    if (k < 2) continue;
                    ms += t; mid += off(m, color(12 * k - 6));
                    for (int i = 0; i < 2; i++) {
                        const Bytes right = color(12 * (k - 1) + int(lround(12 * at[i])));
                        const double a = off(b[i], right), without = off(real[size_t(i ? k : k - 1)], right);
                        sum += a; plainly += without;
                        if (a > without / 2) good = false;
                    }
                }
                const double pictures = LAST - 1;
                printf("  %s: %.2f of 255 off, the one in the middle %.2f, the nearest real one %.2f; %.1f ms for both\n", turn ? "at 1/4 and 3/4" : "at 1/3 and 2/3", sum / pictures / 2, mid / pictures, plainly / pictures / 2, ms / pictures);
                check(all, "made every time");
                check(good && sum / pictures / 2 < mid / pictures * 1.6 + 0.5, "where things have to be at that time");
                if (!neural) check(same, "the one in the middle is byte for byte the one at 2x");
            }
        }
        redstone_neural_want(0);
        check(until(2, false, false), "2x again: they are gone");
        size_t after = 0;
        for (int i = 0; i < 100; i++) { one(0, true, nullptr, nullptr, 0, nullptr, nullptr, nullptr); after = device.currentAllocatedSize; if (after <= before + (4 << 20)) break; usleep(20000); }
        printf("  left of their memory: %.1f MB\n", (double(after) - double(before)) / 1048576);
        check(after <= before + (4 << 20), "and so is their memory");
        redstone_let_go();
    }
    return failed != 0;
}
MM
cd "$work"
/usr/bin/clang++ -arch arm64 -std=c++20 -mmacosx-version-min=26.0 -O2 -fobjc-arc -fvisibility=hidden -Wall "$here/redstone-helper.mm" -framework CoreML -framework CoreVideo -framework IOSurface -framework Foundation -o winmac-neural &
for arch in x86_64 arm64; do
    { /usr/bin/clang++ -arch $arch -std=c++20 -mmacosx-version-min=26.0 -O2 -fobjc-arc -Wall -iquote "$here" -x objective-c++ -c "$here/redstone-glue.h" -o glue-$arch.o
      /usr/bin/clang++ -arch $arch -std=c++20 -mmacosx-version-min=26.0 -O2 -fobjc-arc -Wall -iquote "$here" t.mm glue-$arch.o -framework Metal -framework Foundation -framework IOSurface -o t-$arch; } &
done
wait
export WINMAC_REDSTONE_ROOT="$folder"
bad=0
for arch in x86_64 arm64; do echo "$arch"; perl -e 'alarm 100; exec @ARGV' "./t-$arch" 2>&1 || bad=1; done
[ $bad = 0 ] && echo "redstone-row: ok" || { echo "redstone-row: FAILED"; exit 1; }
