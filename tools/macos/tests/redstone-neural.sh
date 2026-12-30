#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# AMD Redstone with its networks on the Neural Engine (redstone-acts.h, redstone-far.h, redstone-helper.mm), as the bridge calls it, without a window and without a title:
#   sh tools/macos/tests/redstone-neural.sh [FOLDER]
# FOLDER: Redstone's folder with neural/1920x1080 in it (tools/macos/redstone/neural.sh); without one it is left out. The same made-up pictures go both ways, and both are held against the
# picture that has to be there. Then what goes wrong: a helper that dies, one that is not there, and an option that is switched off in play. As a program for Rosetta and as a native one.
set -e
folder="${1:-$HOME/Library/Application Support/WinMac/redstone}"
[ -f "$folder/neural/1920x1080/redstone.json" ] || { echo "redstone-neural: left out, not set up on this Mac"; exit 0; }
here="$(cd "$(dirname "$0")/../../metal/bridge" && pwd)"
work="$(mktemp -d)"
trap 'rm -r "$work"' EXIT
cat > "$work/t.mm" <<'MM'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include "redstone.h"
#include <cmath>
#include <libproc.h>
#include <string>
#include <time.h>
#include <unistd.h>
#include <vector>
enum { W = 1920, H = 1080, SW = 960, SH = 540 };
static double now() { return double(clock_gettime_nsec_np(CLOCK_UPTIME_RAW)) / 1e6; }
static bool in_box(int x, int y, int t) { return x >= 1400 - 12 * t && x < 1730 - 12 * t && y >= 420 + 6 * t && y < 680 + 6 * t; }
// Something moves in here that no motion vector tells of, like in a mirror: only the networks can find the way.
static bool in_window(int x, int y) { return x >= 240 && x < 880 && y >= 460 && y < 860; }
static uint32_t dot(int x, int y) { uint32_t h = uint32_t(x) * 73856093u ^ uint32_t(y) * 19349663u; h ^= h >> 13; h *= 0x5bd1e995u; return (h ^ (h >> 15)) & 63; }
static int soft(int x, int y, int c)
{
    const int a = x / c, b = y / c, fx = x % c, fy = y % c;
    return int((dot(a, b) * uint32_t((c - fx) * (c - fy)) + dot(a + 1, b) * uint32_t(fx * (c - fy)) + dot(a, b + 1) * uint32_t((c - fx) * fy) + dot(a + 1, b + 1) * uint32_t(fx * fy)) / uint32_t(c * c));
}
static std::vector<uint8_t> color(int t) // t: in half pictures
{
    std::vector<uint8_t> p(size_t(W * H * 4));
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
        const bool box = in_box(x, y, t), window = !box && in_window(x, y);
        const int u = box ? x + 12 * t : window ? x - 3 * t + 640 : x + 6 * t + 64, v = box ? y - 6 * t + 200 : window ? y + 2 * t : y, n = soft(u, v, 7), m = soft(u, v, 40);
        uint8_t *c = &p[size_t(y * W + x) * 4];
        c[0] = uint8_t(box ? 20 + n : 60 + n + m); c[1] = uint8_t(box ? 40 + 80 * ((u / 18 + v / 18) & 1) + n : 40 + n + 2 * m);
        c[2] = uint8_t(box ? 170 + n : 60 + 70 * ((u / 24 + v / 24) & 1) + n); c[3] = 255;
    }
    return p;
}
static double off(const std::vector<uint8_t> &a, const std::vector<uint8_t> &b, bool window = false)
{
    double sum = 0, n = 0;
    for (int y = 48; y < H - 48; y++) for (int x = 48; x < W - 48; x++) if (!window || in_window(x, y)) for (int i = 0; i < 3; i++) { const size_t at = size_t(y * W + x) * 4 + size_t(i); sum += abs(a[at] - b[at]); n++; }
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
struct Scene { id<MTLTexture> colors[2], depth, motion, out; id<MTLResidencySet> set; };
static Scene s;
static std::vector<std::vector<uint8_t>> all;
// Picture k. Back: what redstone_make said, and with 2 what redstone_finish said behind it (2: made, -2: left out).
static int one(int k, bool late, bool reset, std::vector<uint8_t> *to, double *ms)
{
    std::vector<float> z(size_t(SW * SH));
    std::vector<uint16_t> v(size_t(SW * SH * 2));
    for (int y = 0; y < SH; y++) for (int x = 0; x < SW; x++) {
        const bool box = in_box(2 * x + 1, 2 * y + 1, 2 * k);
        const size_t at = size_t(y * SW + x);
        z[at] = box ? 0.0625f : 0.015625f;
        v[2 * at] = half(box ? 12 : 6); v[2 * at + 1] = half(box ? -6 : 0);
    }
    [s.colors[k & 1] replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:all[size_t(2 * k)].data() bytesPerRow:W * 4];
    [s.depth replaceRegion:MTLRegionMake2D(0, 0, SW, SH) mipmapLevel:0 withBytes:z.data() bytesPerRow:SW * 4];
    [s.motion replaceRegion:MTLRegionMake2D(0, 0, SW, SH) mipmapLevel:0 withBytes:v.data() bytesPerRow:SW * 4];
    struct redstone_picture p = {};
    p.now = s.colors[k & 1]; p.before = s.colors[!(k & 1)]; p.out = s.out; p.depth = s.depth; p.motion = s.motion;
    p.w = SW; p.h = SH; p.mv_sx = 1; p.mv_sy = 1; p.near_plane = 0.1f; p.far_plane = 0; p.fov = 60; p.reversed = 1; p.reset = reset; p.late = late;
    id<MTL4CommandAllocator> room = [device newCommandAllocator];
    id<MTL4CommandBuffer> cb = [device newCommandBuffer];
    [cb beginCommandBufferWithAllocator:room];
    [cb useResidencySet:s.set];
    id keep = nil;
    char why[300] = "";
    int got = redstone_make(cb, &p, ^(id<MTL4ComputeCommandEncoder>) {}, fence, &keep, why, sizeof why);
    [cb endCommandBuffer];
    if (got < 0) { printf("  refused: %s\n", why); return got; }
    [q commit:&cb count:1];
    [q signalEvent:done value:++value];
    [done waitUntilSignaledValue:value timeoutMS:4000];
    if (got == 2) {
        const double from = now();
        const int made = redstone_finish(keep, dq, why, sizeof why);
        [dq signalEvent:done value:++value];
        [done waitUntilSignaledValue:value timeoutMS:4000];
        if (ms) *ms = now() - from;
        if (!made) { printf("  left out after %.0f ms: %s\n", now() - from, why); return -2; }
    }
    if (to) { to->resize(size_t(W * H * 4)); [s.out getBytes:to->data() bytesPerRow:W * 4 fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0]; }
    (void)room; (void)keep;
    return got;
}
static pid_t helper() // of ours alone
{
    pid_t list[64];
    const int n = proc_listchildpids(getpid(), list, sizeof list);
    for (int i = 0; i < n; i++) { char name[64] = ""; proc_name(list[i], name, sizeof name); if (!strcmp(name, "winmac-neural")) return list[i]; }
    return 0;
}
// Until the Neural Engine makes them, or not within `seconds`
static bool until_neural(int &k, double seconds)
{
    for (const double end = now() + seconds * 1000; now() < end; usleep(30000)) { k = (k + 1) % 6; if (one(k, true, true, nullptr, nullptr) == 0 && one((k + 1) % 6, true, false, nullptr, nullptr) == 2) return true; }
    return false;
}
int main()
{
    @autoreleasepool {
        setvbuf(stdout, nullptr, _IOLBF, 0);
        device = MTLCreateSystemDefaultDevice(); q = [device newMTL4CommandQueue]; dq = [device newMTL4CommandQueue]; fence = [device newFence]; done = [device newSharedEvent];
        for (int t = 0; t < 14; t++) all.push_back(color(t));
        s.set = [device newResidencySetWithDescriptor:[MTLResidencySetDescriptor new] error:nil];
        for (int i = 0; i < 2; i++) [s.set addAllocation:s.colors[i] = texture(MTLPixelFormatBGRA8Unorm, W, H)];
        [s.set addAllocation:s.depth = texture(MTLPixelFormatR32Float, SW, SH)];
        [s.set addAllocation:s.motion = texture(MTLPixelFormatRG16Float, SW, SH)];
        [s.set addAllocation:s.out = texture(MTLPixelFormatBGRA8Unorm, W, H)];
        [s.set commit];
        char why[300] = "";
        if (!redstone_there(device, why, sizeof why)) { printf("%s\n", why); return 1; }
        int ready;
        while (!(ready = redstone_ready(MTLPixelFormatBGRA8Unorm, W, H, why, sizeof why))) usleep(20000);
        if (ready < 0) { printf("%s\n", why); return 1; }
        check(redstone_neural_state() == 0, "off to begin with");
        std::vector<std::vector<uint8_t>> chip(7), engine(7);
        for (int k = 0; k < 7; k++) check(one(k, true, !k, &chip[size_t(k)], nullptr) == (k ? 1 : 0), "off: the graphics chip makes it whole");
        check(!helper(), "off: no helper");
        if (getenv("SUMS")) { for (const auto &c : chip) { uint64_t h = 14695981039346656037ull; for (uint8_t b : c) h = (h ^ b) * 1099511628211ull; printf("sum %016llx\n", (unsigned long long)h); } return 0; }
        redstone_neural_want(1);
        int at = 0;
        if (getenv("NO_HELPER")) {
            check(!until_neural(at, 1.5), "without the helper the Neural Engine makes none");
            std::vector<uint8_t> same;
            for (int k = 0; k < 7; k++) one(k, true, !k, &same, nullptr);
            check(same == chip[6], "and the graphics chip makes the same picture as before");
            return failed != 0;
        }
        check(until_neural(at, 30), "chosen: the Neural Engine is ready");
        double sum = 0, most = 0;
        for (int k = 0; k < 7; k++) { double ms = 0; check(one(k, true, !k, &engine[size_t(k)], &ms) == (k ? 2 : 0), "the Neural Engine makes it"); if (k) { sum += ms; most = fmax(most, ms); } }
        for (int k = 2; k < 7; k++) {
            const std::vector<uint8_t> &right = all[size_t(2 * k - 1)];
            const double a = off(chip[size_t(k)], right), b = off(engine[size_t(k)], right), c = off(chip[size_t(k)], engine[size_t(k)]);
            const double wa = off(chip[size_t(k)], right, true), wb = off(engine[size_t(k)], right, true);
            printf("  picture %d: %.2f of 255 off by the graphics chip, %.2f by the Neural Engine, %.3f between them; in the window %.2f and %.2f\n", k, a, b, c, wa, wb);
            check(b < a + 0.15 && c < 0.6 && wb < wa * 1.1 + 0.2, "both the same but for rounding");
        }
        unsigned made, left; double networks, between;
        redstone_neural_counts(&made, &left, &networks, &between);
        printf("  behind the title's queue: %.1f ms on average, %.1f at most; %.1f the networks, %.1f waited for the graphics chip between them\n", sum / 6, most, networks, between);
        check(made >= 6 && !left, "the counts for the log");
        check(one(1, false, false, nullptr, nullptr) == 1, "a picture that is shown at once is made whole");
        // Left out by the thread that hands over (behind): the next one is right all the same.
        for (int k = 0; k < 7; k++) one(k, true, !k, &engine[size_t(k)], nullptr);
        check(off(engine[6], chip[6]) < 0.6, "again the same");
        const pid_t its = helper();
        check(its > 0, "a helper runs");
        kill(its, SIGKILL);
        one(0, true, true, nullptr, nullptr);
        check(one(1, true, false, nullptr, nullptr) == -2, "the helper dies: that picture is left out");
        check(one(2, true, false, &engine[2], nullptr) == 1, "the graphics chip makes the next one");
        check(one(3, true, false, &engine[3], nullptr) == 1 && off(engine[3], chip[3]) < 0.6, "and goes on with the history as it was");
        redstone_neural_want(0); one(4, true, false, nullptr, nullptr);
        redstone_neural_want(1);
        check(until_neural(at, 30), "chosen again, it is there again");
        redstone_neural_want(0); one(4, true, false, nullptr, nullptr);
        for (int i = 0; i < 100 && helper(); i++) usleep(20000);
        check(!helper() && redstone_neural_state() == 0, "switched off, the helper is gone");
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
for arch in x86_64 arm64; do
    echo "$arch"
    perl -e 'alarm 100; exec @ARGV' "./t-$arch" 2>&1 || bad=1
done
mkdir alone; cp t-arm64 alone/
echo "without the helper"; NO_HELPER=1 perl -e 'alarm 60; exec @ARGV' alone/t-arm64 2>&1 || bad=1
[ $bad = 0 ] && echo "redstone-neural: ok" || { echo "redstone-neural: FAILED"; exit 1; }
