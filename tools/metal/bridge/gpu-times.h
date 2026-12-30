// WINMAC_METAL_GPU_TIMES: when it measures, and what it sums and prints of the timestamps (included by the bridge,
// tools/macos/metal-bridge.sh, after its counter set `gt_set` and `struct gt_rec`).
// WINMAC_METAL_GPU_TIMES_AFTER=<s>[,<s>]: only from that many seconds after the first submission, for that many (to the
// end if not given). A session is so played and measured as it runs, and its last part profiled. Metal 4's commands only
// (Metal 3's look for the counters once, at the start).
// WINMAC_METAL_GPU_TIMES_HEAVY=<dispatches a second>,<s>: once those seconds are over, a heavy scene (that many dispatches a
// second or more over five seconds) opens the profile again for so long, twice at most and five minutes apart. Crowds
// are what a set minute misses. The line of the calls says the dispatches (`gt_dispatched`).
static u64 gt_from, gt_until;
static _Atomic u64 gt_heavy_until;
static u64 gt_dispatched(u64 dispatches, u64 ns)
{
    static u64 opened, last; static double least = -1, span;
    if (least < 0) {
        const char *e = getenv("WINMAC_METAL_GPU_TIMES_HEAVY");
        least = 0;
        if (e && (sscanf(e, "%lf,%lf", &least, &span) != 2 || !(least > 0) || !(span > 0 && span <= 60))) least = 0;
    }
    u64 now = now_ns();
    if (least > 0 && gt_until && now >= gt_until && ns && opened < 2 && (!last || now - last > 300000000000ull) && dispatches * 1e9 / ns >= least) {
        opened++; last = now;
        atomic_store(&gt_heavy_until, now + (u64)(span * 1e9));
        fprintf(stderr, "winmac_metal: a heavy scene (%.0f dispatches a second): the profile starts again for %.0f s\n", dispatches * 1e9 / ns, span);
    }
    return dispatches;
}
static int gt_env_level(void)
{
    static dispatch_once_t once;
    static int lvl;
    dispatch_once(&once, ^{
        const char *e = getenv("WINMAC_METAL_GPU_TIMES"), *w = getenv("WINMAC_METAL_GPU_TIMES_AFTER");
        lvl = (e && e[0]) ? atoi(e) : 0;
        if (lvl < 0) lvl = 0;
        double after = 0, span = 0;
        if (w && sscanf(w, "%lf,%lf", &after, &span) >= 1 && after > 0) {
            gt_from = now_ns() + (u64)(after * 1e9);
            if (span > 0) gt_until = gt_from + (u64)(span * 1e9);
        }
    });
    if (!lvl || !gt_from) return lvl;
    u64 now = now_ns();
    if (now < atomic_load_explicit(&gt_heavy_until, memory_order_relaxed)) return lvl;
    int on = now >= gt_from && (!gt_until || now < gt_until);
    static _Atomic int said;
    int was = atomic_load(&said);
    if (on != (was == 1) && was < 2 && atomic_compare_exchange_strong(&said, &was, on ? 1 : 2))
        fprintf(stderr, "winmac_metal: the profile (WINMAC_METAL_GPU_TIMES=%d) %s\n", lvl, on ? "starts: the frame rate from here on is the profiler's, not the game's" : "ends");
    return on ? lvl : 0;
}
static int gt_enabled(void)
{
    static int on = -1;
    if (on < 0) {
        on = 0;
        if (gt_env_level() > 0 && [device supportsCounterSampling:MTLCounterSamplingPointAtStageBoundary]) {
            for (id<MTLCounterSet> cs in device.counterSets)
                if ([cs.name isEqualToString:MTLCommonCounterSetTimestamp]) { gt_set = cs; on = 1; }
        }
        fprintf(stderr, "winmac_metal: GPU timestamps per encoder %s\n", on ? "on" : "off (WINMAC_METAL_GPU_TIMES unset or not supported)");
    }
    return on;
}
static os_unfair_lock gt_lock = OS_UNFAIR_LOCK_INIT;
static struct {
    int clock_set; u64 cpu0, gpu0; double ns_per_tick;
    double ms[2]; u64 enc[2], calls[2], submits, last_ns;
    double top_ms[5]; struct gt_rec top[5];
    // Render passes summed per size (the top five hide how many small ones add up).
    struct { uint32_t w, h; u64 passes, draws; double ms; } sz[12];
    // And per size and targets, passes without a draw apart.
    struct { uint32_t w, h, colours, first, depth, empty; u64 passes, draws; double ms; } tg[96];
    // Compute encoders summed by their first pipeline: encoders, dispatches, those with more than one pipeline, ms.
    struct { u64 pipe, enc, calls, mixed; double ms; uint32_t gx, gy, gz, tx, ty, tz; } pp[2048];
} gt;
static void gt_account_timestamps(const uint64_t *t, const struct gt_rec *rec, int n, int raw_ticks)
{
    if (!t || n <= 0) return;
    MTLTimestamp cpu = 0, gpu = 0;
    if (!raw_ticks) [device sampleTimestamps:&cpu gpuTimestamp:&gpu];
    os_unfair_lock_lock(&gt_lock);
    double ns_per_tick = 0;
    if (raw_ticks) {
        static double gt_mtl4_ns_per_tick = 0;
        if (gt_mtl4_ns_per_tick <= 0) {
            if (@available(macOS 26.0, *)) {
                if ([device respondsToSelector:@selector(queryTimestampFrequency)]) {
                    uint64_t freq = [device queryTimestampFrequency];
                    if (freq > 0) gt_mtl4_ns_per_tick = 1e9 / (double)freq;
                }
            }
        }
        ns_per_tick = gt_mtl4_ns_per_tick > 0 ? gt_mtl4_ns_per_tick : gt.ns_per_tick;
    } else {
        if (!gt.clock_set) { gt.clock_set = 1; gt.cpu0 = cpu; gt.gpu0 = gpu; }
        else if (cpu > gt.cpu0 + 200000000ull && gpu > gt.gpu0) {
            gt.ns_per_tick = (double)(cpu - gt.cpu0) / (double)(gpu - gt.gpu0);
        }
        ns_per_tick = gt.ns_per_tick;
    }
    if (ns_per_tick > 0) {
        // WINMAC_METAL_GPU_TIMES=4: every encoder of a submission with its start and length on the GPU's clock, in
        // the order encoded, and what was encoded untimed ahead of it, for four submissions of 60 encoders or more
        // (the 300th, 600th, 900th and 1,200th). For seeing whose time an interval is: the encoders run one after
        // another, each starting where the one ahead ended.
        { static int line_on = -1; static unsigned seen;
          if (line_on < 0) { const char *e = getenv("WINMAC_METAL_GPU_TIMES"); line_on = e && atoi(e) == 4; }
          if (line_on && n >= 60) {
              unsigned k = ++seen;
              if (k == 300 || k == 600 || k == 900 || k == 1200) {
                  uint64_t base = ~0ull;
                  double sum = 0, hi = 0;
                  for (int j = 0; j < n; j++) { uint64_t a = t[2 * j], b = t[2 * j + 1]; if (!a || a == ~0ull || b == ~0ull || b < a) continue;
                      sum += (double)(b - a); if (a < base) base = a; if ((double)b > hi) hi = (double)b; }
                  fprintf(stderr, "winmac_metal: timeline %u: %d encoders in the submission, their times add up to %.2f ms, first start to last end %.2f ms\n",
                          k, n, sum * ns_per_tick / 1e6, (hi - (double)base) * ns_per_tick / 1e6);
                  for (int j = 0; j < n; j++) {
                      uint64_t a = t[2 * j], b = t[2 * j + 1];
                      if (rec[j].pre_copies || rec[j].pre_fills || rec[j].pre_tex)
                          fprintf(stderr, "winmac_metal:     untimed ahead of %d: %u buffer copies, %u fills (%.2f MiB together), %u texture copies\n",
                                  j, rec[j].pre_copies, rec[j].pre_fills, (double)rec[j].pre_bytes / 1048576.0, rec[j].pre_tex);
                      if (!a || a == ~0ull || b == ~0ull) { fprintf(stderr, "winmac_metal:   %d: no sample\n", j); continue; }
                      double at = ((double)a - (double)base) * ns_per_tick / 1e3, len = ((double)b - (double)a) * ns_per_tick / 1e3;
                      if (rec[j].kind == 0) fprintf(stderr, "winmac_metal:   %d: compute start %.0f us, %.0f us long, %u dispatches, first %ux%ux%u of %ux%ux%u, pipeline %#llx\n",
                                                    j, at, len, rec[j].calls, rec[j].gx, rec[j].gy, rec[j].gz, rec[j].tx, rec[j].ty, rec[j].tz, rec[j].pipe);
                      else fprintf(stderr, "winmac_metal:   %d: render %ux%u start %.0f us, %.0f us long, %u draws\n", j, rec[j].w, rec[j].h, at, len, rec[j].calls);
                  }
              }
          } }
        for (int i = 0; i < n; i++) {
            uint64_t a = t[2 * i], b = t[2 * i + 1];
            if (a == ~0ull || b == ~0ull || b < a) continue;
            double ms = (double)(b - a) * ns_per_tick / 1e6;
            int k = rec[i].kind;
            gt.ms[k] += ms; gt.enc[k]++; gt.calls[k] += rec[i].calls;
            if (k == 1) {
                int b = -1;
                for (int j = 0; j < 12; j++) if (gt.sz[j].passes && gt.sz[j].w == rec[i].w && gt.sz[j].h == rec[i].h) { b = j; break; }
                if (b < 0) for (int j = 0; j < 12; j++) if (!gt.sz[j].passes) { b = j; gt.sz[j].w = rec[i].w; gt.sz[j].h = rec[i].h; break; }
                if (b >= 0) { gt.sz[b].passes++; gt.sz[b].draws += rec[i].calls; gt.sz[b].ms += ms; }
                for (int j = 0; j < 96; j++) {
                    uint32_t empty = rec[i].calls == 0;
                    if (gt.tg[j].passes && (gt.tg[j].w != rec[i].w || gt.tg[j].h != rec[i].h || gt.tg[j].colours != rec[i].gx || gt.tg[j].first != rec[i].gy
                                            || gt.tg[j].depth != rec[i].gz || gt.tg[j].empty != empty)) continue;
                    gt.tg[j].w = rec[i].w; gt.tg[j].h = rec[i].h; gt.tg[j].colours = rec[i].gx; gt.tg[j].first = rec[i].gy; gt.tg[j].depth = rec[i].gz; gt.tg[j].empty = empty;
                    gt.tg[j].passes++; gt.tg[j].draws += rec[i].calls; gt.tg[j].ms += ms;
                    break;
                }
            }
            if (k == 0 && rec[i].pipe) {
                int b = -1;
                for (unsigned j = 0, at = (unsigned)((rec[i].pipe >> 4) * 0x9E3779B1u) & 2047; j < 2048; j++, at = (at + 1) & 2047) {
                    // A mixed encoder's first pipeline does not own its whole time.
                    // Keep separate rows so an unsplit run still has usable samples.
                    if (!gt.pp[at].pipe || (gt.pp[at].pipe == rec[i].pipe &&
                        (gt.pp[at].mixed != 0) == (rec[i].pipes > 1))) { b = (int)at; break; }
                }
                if (b >= 0) {
                    if (!gt.pp[b].pipe) { gt.pp[b].pipe = rec[i].pipe; gt.pp[b].gx = rec[i].gx; gt.pp[b].gy = rec[i].gy; gt.pp[b].gz = rec[i].gz;
                                          gt.pp[b].tx = rec[i].tx; gt.pp[b].ty = rec[i].ty; gt.pp[b].tz = rec[i].tz; }
                    gt.pp[b].enc++; gt.pp[b].calls += rec[i].calls; gt.pp[b].ms += ms; if (rec[i].pipes > 1) gt.pp[b].mixed++;
                }
            }
            int worst = 0;
            for (int j = 1; j < 5; j++) if (gt.top_ms[j] < gt.top_ms[worst]) worst = j;
            if (ms > gt.top_ms[worst]) { gt.top_ms[worst] = ms; gt.top[worst] = rec[i]; }
        }
    }
    gt.submits++;
    u64 now = now_ns();
    if (now - gt.last_ns > 5000000000ull) {
        if (gt.last_ns) {
            fprintf(stderr, "winmac_metal: gpu times (5 s, %llu submits): compute %.0f ms in %llu encoders (%llu dispatches), render %.0f ms in %llu passes (%llu draws)\n",
                    gt.submits, gt.ms[0], gt.enc[0], gt.calls[0], gt.ms[1], gt.enc[1], gt.calls[1]);
            for (int j = 0; j < 5; j++) {
                const struct gt_rec *r = &gt.top[j];
                if (gt.top_ms[j] <= 0) continue;
                if (r->kind == 0) fprintf(stderr, "winmac_metal:   %6.2f ms compute, %u dispatches, first %ux%ux%u groups of %ux%ux%u, first pipeline %#llx\n", gt.top_ms[j], r->calls, r->gx, r->gy, r->gz, r->tx, r->ty, r->tz, r->pipe);
                else fprintf(stderr, "winmac_metal:   %6.2f ms render %ux%u, %u draws\n", gt.top_ms[j], r->w, r->h, r->calls);
            }
        }
        if (gt.last_ns) {
            char line[400]; int n = snprintf(line, sizeof line, "winmac_metal: render passes by size (5 s):");
            for (int j = 0; j < 12; j++) if (gt.sz[j].passes && n < (int)sizeof line - 70)
                n += snprintf(line + n, sizeof line - n, " %ux%u %llu passes %llu draws %.0f ms;", gt.sz[j].w, gt.sz[j].h, gt.sz[j].passes, gt.sz[j].draws, gt.sz[j].ms);
            fprintf(stderr, "%s\n", line);
            for (int shown = 0; shown < 24; shown++) {
                int best = -1;
                for (int j = 0; j < 96; j++) if (gt.tg[j].passes && (best < 0 || gt.tg[j].ms > gt.tg[best].ms)) best = j;
                if (best < 0 || gt.tg[best].ms <= 0) break;
                fprintf(stderr, "winmac_metal:   by targets %ux%u, %u colours (first f%u), depth f%u%s: %.1f ms in %llu passes, %llu draws\n", gt.tg[best].w, gt.tg[best].h,
                        gt.tg[best].colours, gt.tg[best].first, gt.tg[best].depth, gt.tg[best].empty ? ", nothing drawn" : "", gt.tg[best].ms, gt.tg[best].passes, gt.tg[best].draws);
                gt.tg[best].ms = 0;
            }
        }
        if (gt.last_ns) {
            // The forty first pipelines whose encoders took most, for telling which programs the compute time is
            // (WINMAC_METAL_GPU_TIMES_ROWS=<n>: that many, and tenths of a millisecond, for a program far down).
            static int gt_rows = 0;
            if (!gt_rows) { const char *v = getenv("WINMAC_METAL_GPU_TIMES_ROWS"); gt_rows = v && atoi(v) > 0 ? atoi(v) : 40; }
            for (int shown = 0; shown < gt_rows; shown++) {
                int best = -1;
                for (int j = 0; j < 2048; j++) if (gt.pp[j].pipe && (best < 0 || gt.pp[j].ms > gt.pp[best].ms)) best = j;
                if (best < 0 || gt.pp[best].ms <= 0) break;
                fprintf(stderr, "winmac_metal:   by pipeline %#llx: %.*f ms in %llu encoders (%llu with other pipelines too), %llu dispatches, first %ux%ux%u groups of %ux%ux%u\n",
                        gt.pp[best].pipe, gt_rows == 40 ? 0 : 1, gt.pp[best].ms, gt.pp[best].enc, gt.pp[best].mixed, gt.pp[best].calls,
                        gt.pp[best].gx, gt.pp[best].gy, gt.pp[best].gz, gt.pp[best].tx, gt.pp[best].ty, gt.pp[best].tz);
                gt.pp[best].ms = 0;
            }
        }
        memset(gt.pp, 0, sizeof gt.pp);
        memset(gt.sz, 0, sizeof gt.sz);
        memset(gt.tg, 0, sizeof gt.tg);
        memset(gt.ms, 0, sizeof gt.ms); memset(gt.enc, 0, sizeof gt.enc); memset(gt.calls, 0, sizeof gt.calls);
        memset(gt.top_ms, 0, sizeof gt.top_ms); gt.submits = 0; gt.last_ns = now;
    }
    os_unfair_lock_unlock(&gt_lock);
}
