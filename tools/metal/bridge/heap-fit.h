// WINMAC_METAL_HEAP_FIT=best: a private texture goes into the heap whose largest free run it fills best, of all that can
// take it, the oldest of equal ones. The first that can take it (the default, and unset) is an old heap with a large hole
// as a rule: a small texture then breaks the hole a large one would have filled, and the large one gets a new heap. Over
// a churn made to match a session's heaps (1.6 GiB in 100 heaps of 16 MiB, 19 % of it unused) best fit took 60 to 70 MiB
// less on average and 110 to 140 at the peak (tools/macos/tests/texture-heaps.sh, which runs this code). It asks every heap that has not been asked since it
// last changed, 2 us more a texture.
static int heap_fit_best(void)
{
    static int on = -1;
    if (on < 0) { const char *e = getenv("WINMAC_METAL_HEAP_FIT"); on = e && !strcmp(e, "best"); }
    return on;
}

// Called with tex_heap_lock held. nil: no heap of the pool takes it.
static id<MTLTexture> place_best_fit_locked(NSMutableArray<id<MTLHeap>> *pool, MTLTextureDescriptor *d, MTLSizeAndAlign sa, int use_cache, u64 cur_gen)
{
    // A heap that says it has room and then takes nothing is left out and the next best asked, twice at most.
    id<MTLHeap> refused[2] = { nil, nil };
    for (int attempt = 0; attempt < 3; attempt++) {
        id<MTLHeap> best = nil;
        NSUInteger least = NSUIntegerMax;
        for (id<MTLHeap> h in pool) {
            if (h == refused[0] || h == refused[1]) continue;
            uintptr_t hp = (uintptr_t)(__bridge void *)h;
            if (hp == atomic_load(&emptying)) continue;
            NSUInteger room = use_cache ? tex_hint_room_locked(hp, sa.align, cur_gen) : NSNotFound;
            if (room == NSNotFound) {
                room = [h maxAvailableSizeWithAlignment:sa.align];
                if (use_cache) tex_hint_record_locked(hp, sa.align, cur_gen, room);
            }
            if (room >= sa.size && room < least) { least = room; best = h; }
        }
        if (!best) return nil;
        id<MTLTexture> t = [best newTextureWithDescriptor:d];
        uintptr_t hp = (uintptr_t)(__bridge void *)best;
        if (t) {
            // Its room under every alignment is another now.
            if (use_cache) tex_hint_forget_locked(hp);
            return t;
        }
        if (attempt < 2) refused[attempt] = best;
    }
    return nil;
}
