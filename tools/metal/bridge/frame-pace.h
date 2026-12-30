static int commit_lines_on(void);
typedef struct {
    _Atomic u64 count, total, longest;
} PaceCosts;

static PaceCosts pace_cb, pace_rc, pace_release;
static _Atomic u64 pace_pending, pace_peak;

static int pace_on(void)
{
    static dispatch_once_t once;
    static int enabled;
    dispatch_once(&once, ^{
        const char *value = getenv("WINMAC_PACE_32");
        enabled = value && !strcmp(value,"1");
    });
    return enabled;
}

static void pace_max(_Atomic u64 *target, u64 value)
{
    u64 previous = atomic_load_explicit(target, memory_order_relaxed);
    while (previous < value && !atomic_compare_exchange_weak_explicit(target, &previous, value,
            memory_order_relaxed, memory_order_relaxed)) {}
}

static void pace_note(PaceCosts *costs, u64 elapsed)
{
    atomic_fetch_add_explicit(&costs->count, 1, memory_order_relaxed);
    atomic_fetch_add_explicit(&costs->total, elapsed, memory_order_relaxed);
    pace_max(&costs->longest, elapsed);
}

static void pace_residency(id<MTLResidencySet> set)
{
    u64 start = pace_on() ? now_ns() : 0;
    [set commit];
    if (start) pace_note(&pace_rc, now_ns()-start);
}

// The GPU's busy and idle time (WINMAC_METAL_CPU_TIMES) from one command buffer, Metal 3's or Metal 4's: committed at
// `commit`, run from `start` to `end`. `start` 0: Metal gives none (the command buffer FSR 4's network is in): taken to
// have started where the one before ended, or at its commit where that is later, and told apart as "no start time".
// Completions do not come in the order the GPU ran (Metal 4's feedback, two queues): the last GAP_HELD are held and
// counted by their start. Counted as they came, one that ran before another already counted would be idle time.
#define GAP_HELD 32
static struct gap_span { double commit, start, end, began; } gap_held[GAP_HELD];
static int gap_held_n;
static _Atomic u64 gap_unstamped_ns;

static double gap_key(const struct gap_span *s)
{
    return s->start > 0 ? s->start : s->end;
}

// With gap_lock held.
static void gap_run(struct gap_span s)
{
    double prev = gap_last_end, start = s.start;
    if (!(start > 0)) {
        start = prev > 0 ? fmin(fmax(prev, s.commit), s.end) : s.end;
        atomic_fetch_add(&gap_unstamped_ns, (u64)((s.end - start) * 1e9));
    }
    if (s.end > prev) gap_last_end = s.end;
    double gap = start - prev;
    if (s.end > prev) {
        u64 busy = (u64)((s.end - fmax(start, prev)) * 1e9);
        atomic_fetch_add(&gap_busy_ns, busy);
        atomic_fetch_add(&sides_busy_ns, busy);
    }
    atomic_fetch_add(&gap_cbs, 1);
    if (prev > 0 && gap > 0.25 && commit_lines_on())
        fprintf(stderr, "winmac_metal: the GPU had nothing to run for %.0f ms, %.0f of them before the next work was committed\n",
                gap * 1e3, s.commit > prev ? (fmin(s.commit, start) - prev) * 1e3 : 0.0);
    if (prev > 0 && gap > 0 && gap < 30.0) {
        atomic_fetch_add(&gap_idle_ns, (u64)(gap * 1e9));
        if (s.commit > prev) atomic_fetch_add(&gap_late_ns, (u64)((fmin(s.commit, start) - prev) * 1e9));
        // Of that, while the work that came next was being encoded: the rest passed before there was any.
        double from = fmax(prev, s.began), to = fmin(s.commit, start);
        if (s.began > 0 && to > from) atomic_fetch_add(&gap_enc_ns, (u64)((to - from) * 1e9));
        if (gap > 0.001) {
            atomic_fetch_add(&gap_big_ns, (u64)(gap * 1e9));
            atomic_fetch_add(&gap_big_n, 1);
        }
    }
}

// `began`: when its encoding began, 0 where that is not known.
static void gap_count_from(double began, double commit, double start, double end)
{
    os_unfair_lock_lock(&gap_lock);
    if (gap_held_n == GAP_HELD) {
        int first = 0;
        for (int i = 1; i < GAP_HELD; i++)
            if (gap_key(&gap_held[i]) < gap_key(&gap_held[first])) first = i;
        struct gap_span s = gap_held[first];
        gap_held[first] = gap_held[--gap_held_n];
        gap_run(s);
    }
    gap_held[gap_held_n++] = (struct gap_span){ commit, start, end, began };
    os_unfair_lock_unlock(&gap_lock);
}
static void gap_count(double commit, double start, double end) { gap_count_from(0, commit, start, end); }

static void commit_timed(id<MTLCommandBuffer> cb)
{
    int pace = pace_on(), trace = ct_on();
    if (pace || trace) {
        double commit = tl_now();
        if (pace) pace_max(&pace_peak, atomic_fetch_add(&pace_pending, 1)+1);
        [cb addCompletedHandler:^(id<MTLCommandBuffer> done) {
            if (pace) atomic_fetch_sub(&pace_pending, 1);
            if (!trace || done.status != MTLCommandBufferStatusCompleted) return;
            double start = done.GPUStartTime, end = done.GPUEndTime;
            if (!(end > start)) return;
            gap_count(commit, start, end);
        }];
    }
    u64 start = pace ? now_ns() : 0;
    [cb commit];
    if (pace) pace_note(&pace_cb, now_ns()-start);
}

static void pace_display(id<MTLDrawable> drawable, u64 frame, int generated)
{
    [drawable addPresentedHandler:^(id<MTLDrawable> shown) {
        double time = shown.presentedTime;
        fprintf(stderr, "pace32 display frame=%llu fg=%d shown_ns=%llu\n",
                frame, generated, time > 0 ? (u64)(time*1e9) : 0);
    }];
}

static void pace_frame(u64 frame, u64 pipes, u64 fg_ns, u64 real_ns, int ok)
{
    u64 pending = atomic_load(&pace_pending);
    u64 peak = atomic_exchange(&pace_peak, pending);
    fprintf(stderr, "pace32 tick frame=%llu ns=%llu ok=%d pipes=%llu pending=%llu peak=%llu"
            " fg_us=%llu real_us=%llu cb_n=%llu cb_us=%llu cb_max_us=%llu"
            " rc_n=%llu rc_us=%llu rc_max_us=%llu free_n=%llu free_us=%llu free_max_us=%llu\n",
            frame, now_ns(), ok, pipes, pending, peak > pending ? peak : pending,
            fg_ns/1000, real_ns/1000,
            atomic_exchange(&pace_cb.count,0), atomic_exchange(&pace_cb.total,0)/1000, atomic_exchange(&pace_cb.longest,0)/1000,
            atomic_exchange(&pace_rc.count,0), atomic_exchange(&pace_rc.total,0)/1000, atomic_exchange(&pace_rc.longest,0)/1000,
            atomic_exchange(&pace_release.count,0), atomic_exchange(&pace_release.total,0)/1000, atomic_exchange(&pace_release.longest,0)/1000);
}
