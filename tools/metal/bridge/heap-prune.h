// The bridge's heap pools' memory policy: empty heaps given back, the budget and the governor's target, and
// how many empty heaps each pool keeps. Included by tools/macos/metal-bridge.sh where these stood.
// Bytes of empty heaps given back since the start (the governor's line, entry 20).
static _Atomic u64 pruned_bytes;
// The buffer heaps since the last line (say_buf_heaps): heaps made and given back, buffers placed in them and those of
// 32 MiB or less that were not, the time making heaps and waiting for the pool's lock.
static _Atomic u64 bh_made, bh_back, bh_placed, bh_alone, bh_make_ns, bh_wait_ns;
static void prune_heap_pool_locked(NSMutableArray<id<MTLHeap>> *pool, NSUInteger keep)
{
    if (!pool || pool.count <= keep) return;
    int removed = 0;
    for (NSInteger k = (NSInteger)pool.count - 1; k >= 0 && pool.count > keep; k--) {
        id<MTLHeap> eh = pool[(NSUInteger)k];
        if (eh.usedSize == 0) {
            atomic_fetch_add(&pruned_bytes, (u64)eh.size);
            if (pool == buf_heaps) atomic_fetch_add(&bh_back, 1);
            if ((uintptr_t)(__bridge void *)eh == atomic_load(&emptying)) atomic_store(&emptying, 0);
            unresident(eh);
            [pool removeObjectAtIndex:(NSUInteger)k];
            removed = 1;
        }
    }
    if (removed && pool != buf_heaps) {
        atomic_fetch_add_explicit(&tex_heap_free_gen, 1, memory_order_release);
    }
}

// Memory policy (24 GB Macs): WINMAC_METAL_BUDGET_GB caps the device's
// allocated size. Above it, empty heaps are given back at once (keep 0) instead
// of staying resident. WINMAC_METAL_KEEP_HEAPS=<tex>,<rt>,<buf> sets how many
// empty heaps each pool keeps below the budget (default 2,1,2).
static double budget_gb(void)
{
    static double v = -1;
    if (v < 0) { const char *e = getenv("WINMAC_METAL_BUDGET_GB"); v = e ? atof(e) : 0; }
    return v;
}
// WINMAC_METAL_GOVERNOR=1: the target the layer aims to keep the device's allocated size under, in bytes, as the
// caller last gave it (entry 20); 0: none. Above it empty heaps are given back at once, as above the budget.
static _Atomic u64 governor_target;
static int over_budget(void)
{
    double b = budget_gb();
    u64 t = atomic_load(&governor_target);
    if (b <= 0 && !t) return 0;
    u64 now = device.currentAllocatedSize;
    return (b > 0 && now / 1073741824.0 > b) || (t && now > t);
}
static void keep_heaps(NSUInteger out[3])
{
    static NSUInteger k[3] = {2, 1, 2};
    static int init;
    if (!init) {
        init = 1;
        const char *e = getenv("WINMAC_METAL_KEEP_HEAPS");
        if (e) sscanf(e, "%lu,%lu,%lu", (unsigned long *)&k[0], (unsigned long *)&k[1], (unsigned long *)&k[2]);
    }
    int over = over_budget();
    for (int i = 0; i < 3; i++) out[i] = over ? 0 : k[i];
}

static NSUInteger buf_heap_bytes(void);
// With the periodic memory line: how full the buffer heaps are. `unused` is what their buffers leave free; `largest
// free run` the largest buffer that would still go in without a new heap: far under `unused`, the free space is in
// pieces (or in many heaps).
static void say_buf_heaps(void)
{
    u64 size = 0, used = 0, run = 0, n = 0, empty = 0;
    os_unfair_lock_lock(&buf_heap_lock);
    for (id<MTLHeap> h in buf_heaps) {
        u64 free_run = [h maxAvailableSizeWithAlignment:65536];
        n++; size += h.size; used += h.usedSize;
        if (!h.usedSize) empty++;
        if (free_run > run) run = free_run;
    }
    os_unfair_lock_unlock(&buf_heap_lock);
    fprintf(stderr, "winmac_metal: buffer heaps of %llu MiB: %llu (%llu empty), %llu MiB, used %llu, unused %llu, largest free run %llu MiB; since the last line: %llu made in %.1f ms, %llu given back, %llu buffers placed, %llu alone, lock waits %.1f ms\n",
            (u64)buf_heap_bytes() >> 20, n, empty, size >> 20, used >> 20, (size - used) >> 20, run >> 20,
            atomic_exchange(&bh_made, 0), atomic_exchange(&bh_make_ns, 0) / 1e6, atomic_exchange(&bh_back, 0),
            atomic_exchange(&bh_placed, 0), atomic_exchange(&bh_alone, 0), atomic_exchange(&bh_wait_ns, 0) / 1e6);
}

static void prune_empty_tex_heaps(void)
{
    static _Atomic u64 last_say;
    if (getenv("WINMAC_METAL_MEMLOG")) {
        u64 n = now_ns(), l = atomic_load(&last_say);
        if (n - l > 5000000000ull) { atomic_store(&last_say, n); say_memory("periodic"); tex_census_say(); say_buf_heaps(); }
    }
    NSUInteger keep[3];
    keep_heaps(keep);
    os_unfair_lock_lock(&tex_heap_lock);
    prune_heap_pool_locked(tex_heaps, keep[0]);
    prune_heap_pool_locked(mip_heaps, keep[0]);
    prune_heap_pool_locked(rt_heaps, keep[1]);
    os_unfair_lock_unlock(&tex_heap_lock);
    os_unfair_lock_lock(&buf_heap_lock);
    prune_heap_pool_locked(buf_heaps, keep[2]);
    os_unfair_lock_unlock(&buf_heap_lock);
}
