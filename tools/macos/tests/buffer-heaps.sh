#!/bin/sh
# The bridge's buffer heap pool (make_buffer, WINMAC_METAL_BUF_HEAP_MB) taken from its source, over this Mac's Metal,
# with no game files and no Wine: the same made-up run of allocations in heaps of each size. Checks that what a buffer
# holds stays its own, that every empty heap goes back, and that a size out of range is brought into it; then prints how full the
# heaps were. The run is like a title's in its sizes only: 32 MiB steps of streamed memory, bursts of 8 MiB staging
# chunks, sections of 64 KiB to 4 MiB.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-heaps.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
bridge="$root/tools/macos/metal-bridge.sh"
prune="$root/tools/metal/bridge/heap-prune.h"
{
    cat <<'C'
#import <Metal/Metal.h>
#include <assert.h>
#include <os/lock.h>
#include <stdatomic.h>
#include <time.h>
typedef uint64_t u64;
typedef int NTSTATUS;
static id<MTLDevice> device;
static NSMutableArray<id<MTLHeap>> *tex_heaps, *rt_heaps, *buf_heaps;
static _Atomic uintptr_t emptying; // the heap of streamed textures being emptied: none here
static os_unfair_lock buf_heap_lock = OS_UNFAIR_LOCK_INIT;
static _Atomic u64 tex_heap_free_gen, governor_target;
static _Atomic long long mem_buf, resident_heaps;
static u64 now_ns(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }
static void make_resident(id r) { (void)r; atomic_fetch_add(&resident_heaps, 1); }
static void unresident(id r) { (void)r; atomic_fetch_sub(&resident_heaps, 1); }
static u64 hand_out(id object) { return (u64)(uintptr_t)(__bridge_retained void *)object; }
static int over;
static void keep_heaps(NSUInteger out[3]) { out[0] = out[1] = out[2] = over ? 0 : 2; }
C
    sed -n '/^static _Atomic u64 pruned_bytes;/p; /^static _Atomic u64 bh_made/p; /^static void prune_heap_pool_locked(/,/^}/p; /^static NSUInteger buf_heap_bytes(void);/p; /^static void say_buf_heaps(/,/^}/p' "$bridge" "$prune"
    sed -n '/^static const NSUInteger BUF_HEAP_MAX_ALLOC/p; /^static NSUInteger buf_heap_bytes(void)$/,/^}/p; /^struct new_buffer_args {/p; /^static NTSTATUS make_buffer(/,/^}/p' "$bridge"
    cat <<'C'
#define MIB (1ull << 20)
struct held { u64 handle, cpu, len, until, tag; };
static u64 seed = 0x9e3779b97f4a7c15;
static u64 rnd(u64 n) { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; return seed % n; }
static void stamp(struct held *h) { for (u64 at = 0; at < h->len; at += 65536) *(u64 *)(h->cpu + at) = h->tag ^ at; }
static void check(struct held *h) { for (u64 at = 0; at < h->len; at += 65536) assert(*(u64 *)(h->cpu + at) == (h->tag ^ at)); }
static struct held take(u64 len, u64 until)
{
    static u64 tag;
    struct new_buffer_args a = { .len = len };
    make_buffer(&a);
    assert(a.ok == 1 && a.cpu && !(a.cpu & 0x3fff));
    // Zeroed, whatever lay there before.
    for (u64 at = 0; at < len; at += 4096) assert(*(u64 *)(a.cpu + at) == 0);
    struct held h = { a.handle, a.cpu, len, until, ++tag * 0x100000001b3 };
    stamp(&h);
    return h;
}
static void drop(struct held *h) { check(h); (void)(__bridge_transfer id)(void *)(uintptr_t)h->handle; }
static void prune(void) { NSUInteger k[3]; keep_heaps(k); os_unfair_lock_lock(&buf_heap_lock); prune_heap_pool_locked(buf_heaps, k[2]); os_unfair_lock_unlock(&buf_heap_lock); }
int main(void)
{
    device = MTLCreateSystemDefaultDevice();
    if (!device) { puts("no Metal device: skipped"); return 0; }
    static struct held live[4096];
    int n = 0, frames = 6000;
    u64 peak = 0, at_peak_used = 0, heaps_most = 0, calls = 0; double unused = 0, sizes = 0;
    for (int f = 0; f < frames; f++) @autoreleasepool {
        over = f > frames / 3; // past the governor's target: no empty heap is kept
        for (int i = 0; i < n;) if (live[i].until <= (u64)f) { drop(&live[i]); live[i] = live[--n]; } else i++;
        prune();
        u64 want[64]; int m = 0; u64 until[64];
        if (f < 45) { want[m] = 32 * MIB; until[m++] = 1 << 30; }                                  // steps that stay
        if (rnd(40) == 0) { want[m] = 32 * MIB; until[m++] = f + 120 + rnd(1500); }                 // steps that go back
        if (rnd(200) == 0) for (u64 k = 4 + rnd(24); k; k--) { want[m] = 8 * MIB; until[m++] = f + 3 + rnd(600); }
        for (u64 k = rnd(3); k; k--) { want[m] = (1 + rnd(rnd(4) ? 8 : 64)) << 16; until[m++] = f + 1 + (rnd(8) ? rnd(90) : rnd(4000)); }
        for (int i = 0; i < m && n < 4096; i++) {
            live[n++] = take(want[i], until[i]);
            calls++;
        }
        u64 size = 0, used = 0;
        for (id<MTLHeap> h in buf_heaps) { size += h.size; used += h.usedSize; }
        if (size > peak) { peak = size; at_peak_used = used; }
        if (buf_heaps.count > heaps_most) heaps_most = buf_heaps.count;
        unused += size - used; sizes += size;
        assert((u64)resident_heaps == buf_heaps.count);
    }
    u64 made = bh_made, back = bh_back, make_ns = bh_make_ns;
    printf("heaps of %3llu MiB: mean %5.0f MiB, unused %4.0f (%4.1f %%); peak %llu MiB with %llu used; at most %llu heaps, %llu made, %llu given back; %llu allocations, making heaps %.2f ms in all\n",
           (u64)buf_heap_bytes() >> 20, sizes / frames / MIB, unused / frames / MIB, 100 * unused / sizes, peak / MIB, at_peak_used / MIB, heaps_most, made, back, calls, make_ns / 1e6);
    say_buf_heaps();
    @autoreleasepool { while (n) drop(&live[--n]); }
    over = 1;
    prune();
    assert(buf_heaps.count == 0 && resident_heaps == 0 && bh_alone == 0);
    return 0;
}
C
} > "$tmp/heaps.m"
for arch in arm64 x86_64; do
    clang -O2 -Wall -Werror -Wno-unused-variable -Wno-unused-function -fobjc-arc -arch $arch "$tmp/heaps.m" -framework Metal -framework Foundation -o "$tmp/heaps-$arch"
done
for mb in 256 128 64 32; do WINMAC_METAL_BUF_HEAP_MB=$mb "$tmp/heaps-arm64" 2>"$tmp/say"; done
cat "$tmp/say"
echo "under Rosetta:"
for mb in 256 64 32; do WINMAC_METAL_BUF_HEAP_MB=$mb "$tmp/heaps-x86_64" 2>/dev/null; done
WINMAC_METAL_BUF_HEAP_MB=7 "$tmp/heaps-arm64" >/dev/null 2>&1 || { echo "a size below 32 is not taken as 32" >&2; exit 1; }
echo "Buffer heaps passed"
