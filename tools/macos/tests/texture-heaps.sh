#!/bin/sh
# The bridge's heap pool for streamed textures (alloc_private_texture), taken from its source, over this Mac's Metal, with
# no game files and no Wine: one made-up churn of textures placed first-fit and best-fit (WINMAC_METAL_HEAP_FIT). Checks
# that what lies in a heap fits in it, that every heap goes back in the end, and that best fit leaves less unused, and
# less still where nearly empty heaps are emptied (heap_empty, as crates/winmac-gpu/src/mips/compact.rs uses it);
# prints how full the heaps were. The churn's live size and mix give, first-fit, what a session's log had: 1.6 GiB in
# 100 heaps, a fifth of it unused. SEED=<n> for another run.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-tex-heaps.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
bridge="$root/tools/macos/metal-bridge.sh"
prune="$root/tools/metal/bridge/heap-prune.h"
{
    cat <<'C'
#import <Metal/Metal.h>
#include <assert.h>
#include <math.h>
#include <os/lock.h>
#include <stdatomic.h>
#include <time.h>
typedef uint64_t u64;
static id<MTLDevice> device;
static NSMutableArray<id<MTLHeap>> *tex_heaps, *mip_heaps, *rt_heaps, *buf_heaps;
static _Atomic uintptr_t emptying;
typedef int NTSTATUS;
static os_unfair_lock tex_heap_lock = OS_UNFAIR_LOCK_INIT;
static _Atomic u64 tex_heap_free_gen = 1, bh_back, made;
static u64 now_ns(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }
static void make_resident(id r) { (void)r; atomic_fetch_add(&made, 1); }
static void unresident(id r) { (void)r; }
static void keep_heaps(NSUInteger out[3]) { out[0] = out[1] = out[2] = 0; }
C
    sed -n '/^static NSUInteger tex_heap_bytes(void)/,/^}/p; /^static const NSUInteger RT_HEAP_BYTES/p; /^static const NSUInteger TEX_HEAP_MAX_ALLOC/p; /^static _Atomic u64 pruned_bytes;/p; /^static void prune_heap_pool_locked(/,/^}/p; /^static int tex_heap_cache_on(void)/,/^}/p; /^#define TEX_HINT_SLOTS/,/^\/\/ `place`: 0 a texture/p' "$prune" "$bridge" | sed '$d'
    sed -n '/^static id<MTLTexture> alloc_private_texture(/,/^}/p' "$bridge"
    echo '#include "heap-empty.h"'
    cat <<'C'
static u64 seed = 0x9e3779b97f4a7c15;
static u64 rnd(void) { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; return seed; }
static double part(void) { return (double)(rnd() >> 11) / 9007199254740992.0; }
static int by_time(const void *a, const void *b) { double x = *(const double *)a, y = *(const double *)b; return x < y ? -1 : x > y; }
enum { MOST = 40000, STEPS = 90000 };
static __strong id<MTLTexture> live[MOST];
static double until[MOST], took[400000];
static void prune(void) { os_unfair_lock_lock(&tex_heap_lock); prune_heap_pool_locked(mip_heaps, 0); os_unfair_lock_unlock(&tex_heap_lock); }
// Some textures out of the heap being emptied, one chosen first where there is none: 8 at most, or 1 MiB.
static u64 moved, moved_bytes, emptied;
static void empty_some(int n)
{
    static u64 alone[4], list[MOST];
    static int next;
    struct heap_empty_args a = { .op = 0, .list = (u64)(uintptr_t)alone, .count = 4, .unused = 96 << 20, .below = 80 };
    if (!atomic_load(&emptying)) heap_empty(&a);
    if (!atomic_load(&emptying)) return;
    u64 heap = atomic_load(&emptying), bytes = 0;
    for (int i = 0; i < n; i++) list[i] = (u64)(uintptr_t)(__bridge void *)live[i];
    a = (struct heap_empty_args){ .op = 1, .list = (u64)(uintptr_t)list, .count = (u64)n };
    heap_empty(&a);
    int left = 8, stuck = 0;
    for (int i = 0; i < n && left && bytes < 1 << 20 && !stuck; i++) {
        if ((u64)(uintptr_t)(__bridge void *)live[i].heap != heap) continue;
        id<MTLTexture> x = live[i], y = nil;
        MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:x.pixelFormat width:x.width height:x.height mipmapped:YES];
        d.storageMode = x.storageMode; d.hazardTrackingMode = x.hazardTrackingMode; d.usage = x.usage;
        y = alloc_private_texture(d, 2);
        if (!y) { stuck = 1; break; }
        assert((u64)(uintptr_t)(__bridge void *)y.heap != heap && y.allocatedSize == x.allocatedSize);
        live[i] = y;
        atomic_fetch_add(&tex_heap_free_gen, 1);
        moved++; moved_bytes += y.allocatedSize; bytes += y.allocatedSize; left--; a.count--;
    }
    if (stuck) { alone[next++ % 4] = heap; a.op = 3; heap_empty(&a); }
    else if (!a.count) { a.op = 3; heap_empty(&a); assert(!atomic_load(&emptying)); emptied++; }
}
int main(int argc, char **argv)
{
    device = MTLCreateSystemDefaultDevice();
    if (!device) { puts("no Metal device: skipped"); return 0; }
    seed ^= (argc > 1 ? strtoull(argv[1], NULL, 10) : 0) * 0x2545f4914f6cdd1dull;
    int empties = argc > 2;
    static const int widths[] = { 64, 128, 256, 512, 1024, 2048 };
    static const double shares[] = { .16, .46, .75, .93, .99, 1 };
    int n = 0, timed = 0;
    u64 held = 0, samples = 0;
    double size = 0, used = 0, peak = 0;
    for (int step = 0; step < STEPS; step++) @autoreleasepool {
        double want = (1.30 + 0.15 * sin(step / 9000.0)) * 1073741824.0;
        for (int k = 0; k < 6 && n; k++) {
            int i = (int)(rnd() % (u64)n);
            if (until[i] >= step && held <= want) continue;
            held -= live[i].allocatedSize;
            live[i] = live[n - 1]; until[i] = until[n - 1]; live[--n] = nil;
            atomic_fetch_add(&tex_heap_free_gen, 1); // as `release` does
        }
        if (step % 64 == 0) prune();
        if (empties && step % 8 == 0) empty_some(n);
        for (int q = held < want * 0.97 ? 3 : 1; q > 0 && n < MOST; q--) {
            double r = part();
            int w = 0;
            while (r > shares[w]) w++;
            NSUInteger width = (NSUInteger)widths[w], height = rnd() % 5 ? width : width / 2;
            MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:rnd() % 3 ? MTLPixelFormatBC7_RGBAUnorm : MTLPixelFormatBC1_RGBA width:width height:height mipmapped:YES];
            d.storageMode = MTLStorageModePrivate;
            d.hazardTrackingMode = MTLHazardTrackingModeUntracked;
            d.usage = MTLTextureUsageShaderRead | MTLTextureUsagePixelFormatView;
            u64 t = now_ns();
            id<MTLTexture> x = alloc_private_texture(d, 1);
            if (timed < 400000) took[timed++] = (double)(now_ns() - t) / 1e3;
            assert(x && x.heap);
            live[n] = x;
            until[n++] = step + (part() < .3 ? 20000 : 1500) * -log(part() + 1e-12);
            held += x.allocatedSize;
        }
        if (step > STEPS / 3 && step % 200 == 0) {
            double s = 0, u = 0;
            for (id<MTLHeap> h in mip_heaps) { s += h.size; u += h.usedSize; }
            size += s; used += u; samples++;
            if (s > peak) peak = s;
        }
    }
    // What lies in a heap fits in it, and the pool knows every heap that holds something.
    @autoreleasepool {
        NSMutableDictionary<NSValue *, NSMutableArray<id<MTLTexture>> *> *in = [NSMutableDictionary new];
        for (int i = 0; i < n; i++) {
            NSValue *k = [NSValue valueWithPointer:(__bridge void *)live[i].heap];
            if (!in[k]) in[k] = [NSMutableArray new];
            [in[k] addObject:live[i]];
        }
        assert(in.count <= mip_heaps.count);
        for (NSValue *k in in) {
            NSArray<id<MTLTexture>> *all = in[k];
            u64 sum = 0;
            for (id<MTLTexture> x in all) sum += x.allocatedSize;
            assert(sum <= all[0].heap.size + 65536);
        }
    }
    qsort(took, (size_t)timed, sizeof *took, by_time);
    printf("%.0f %.0f MiB, used %.0f, unused %.0f (%.1f %%), peak %.0f, %llu heaps made; a texture %.1f us median, %.1f p99, %.0f worst", (size - used) / samples / 1048576,
           size / samples / 1048576, used / samples / 1048576, (size - used) / samples / 1048576, 100 * (1 - used / size), peak / 1048576, atomic_load(&made), took[timed / 2], took[timed * 99 / 100], took[timed - 1]);
    if (empties) printf(" moved: %llu (%llu MiB), %llu heaps emptied;", moved, moved_bytes >> 20, emptied);
    puts("");
    for (int i = 0; i < n; i++) live[i] = nil;
    prune();
    assert(mip_heaps.count == 0);
    return 0;
}
C
} > "$tmp/check.m"
for arch in arm64 x86_64; do
    /usr/bin/clang -arch $arch -O2 -fobjc-arc -w -iquote "$root/tools/metal/bridge" -framework Metal -framework Foundation "$tmp/check.m" -o "$tmp/check"
    export WINMAC_METAL_TEX_HEAP_CACHE=1
    "$tmp/check" "${SEED:-0}" > "$tmp/first" & a=$!
    WINMAC_METAL_HEAP_FIT=best "$tmp/check" "${SEED:-0}" > "$tmp/best" & b=$!
    WINMAC_METAL_HEAP_FIT=best "$tmp/check" "${SEED:-0}" emptied > "$tmp/emptied" & c=$!
    wait $a; wait $b; wait $c
    for run in first best emptied; do echo "$arch $run: $(cut -d' ' -f2- "$tmp/$run")"; done
    unused() { cut -d' ' -f1 "$tmp/$1"; }
    [ "$(unused best)" -lt "$(unused first)" ]
    [ "$(unused emptied)" -lt "$(unused best)" ]
done
echo "Texture heaps passed"
