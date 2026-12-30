// WINMAC_MTL4_DRY_SPLIT: a Metal 4 submission is committed in pieces while the GPU has nothing to run.
//
// A submission is committed once all of it is encoded. When everything committed before is finished by then, the GPU
// stands still for as long as the encoding takes. In a 91-minute session on a 10-core M5 it stood still 4.6 ms a frame,
// 10.6 % of the time, nearly all of it (89 %) waiting for a commit; between the best and the worst sixth of that session
// the idle time grew by 10.8 ms a frame and the time spent encoding by 11.0, with the same GPU time a frame. So, between
// two encoders, what is encoded already is committed when nothing is left on the GPU (M4_FLUSH_MID_CB, which FSR 4 on
// the Metal 3 queue takes too): every encoder waits for the fence of the one before it, in the same command buffer or
// not, so the order of the work is the same. The submission's serial is signalled after its last piece, as before.
//
// `0`: off. `sides:<turn>,<start>,<length>` (seconds): in turns, off (A) and on (B), for tools/macos/sides.py --split;
// `,on` after it: on from the window's end.
// `test`: at every boundary, whatever the GPU does. A piece is at least DRY_SPLIT_NS of encoding long (not with `test`).
#define DRY_SPLIT_NS 200000ull
static struct { int mode, after; double turn, start, length; u64 from; } dry_split; // mode: 0 off, 1 on, 2 test, 3 in turns
static _Atomic u64 dry_split_n;

static int dry_split_mode(void)
{
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        const char *e = getenv("WINMAC_MTL4_DRY_SPLIT");
        dry_split.mode = !e || !e[0] ? 0 : !strcmp(e, "1") ? 1 : !strcmp(e, "test") ? 2 : 0;
        char after[4] = "";
        if (e && sscanf(e, "sides:%lf,%lf,%lf,%3s", &dry_split.turn, &dry_split.start, &dry_split.length, after) >= 3
            && dry_split.turn >= 2 && dry_split.start >= 0 && dry_split.length > 0) { dry_split.mode = 3; dry_split.after = !strcmp(after, "on"); }
        dry_split.from = now_ns();
        if (dry_split.mode) fprintf(stderr, "winmac_metal: a submission is committed in pieces while the GPU has nothing to run (WINMAC_MTL4_DRY_SPLIT=%s)\n", e);
    });
    return dry_split.mode;
}

// The turn at `now`: -1 outside the window.
static long dry_split_turn(u64 now)
{
    double t = (now - dry_split.from) / 1e9 - dry_split.start;
    return t < 0 || t >= dry_split.length ? -1 : (long)(t / dry_split.turn);
}

// Asked once a submission.
static int dry_split_now(void)
{
    int mode = dry_split_mode();
    if (mode != 3) return mode;
    u64 now = now_ns();
    return sides_is_b(dry_split_turn(now)) || (dry_split.after && (now - dry_split.from) / 1e9 >= dry_split.start + dry_split.length);
}

// Whether to commit here, between two encoders: `on` is dry_split_now's answer, `since` when this piece was begun.
static int dry_split_due(int on, u64 since)
{
    if (!on) return 0;
    if (on != 2 && (atomic_load_explicit(&cb_inflight, memory_order_relaxed) > 0 || now_ns() - since < DRY_SPLIT_NS)) return 0;
    atomic_fetch_add(&dry_split_n, 1);
    return 1;
}

static int dry_split_shorter(const void *a, const void *b) { float x = *(const float *)a, y = *(const float *)b; return (x > y) - (x < y); }

// Once a present, from the thread that presents: one line a turn, without its first 0.75 s.
static void dry_split_frame(void)
{
    if (dry_split_mode() != 3) return;
    static long turn = -1; static int n; static u64 since, last; static float each[4096];
    u64 now = now_ns(); long t = dry_split_turn(now);
    if (t != turn) {
        if (turn >= 0 && n > 1) {
            double all = (last - since) / 1e6;
            qsort(each, (size_t)n, sizeof(float), dry_split_shorter);
            fprintf(stderr, "winmac_metal: split sides: turn %ld side %c: %d frames in %.2f s, %.2f ms a frame, P95 %.2f ms\n",
                    turn, sides_is_b(turn) ? 'B' : 'A', n, all / 1e3, all / n, each[(int)(0.95 * (n - 1))]);
        }
        turn = t; since = 0; n = 0;
    }
    if (t < 0) return;
    if (!since) {
        if ((now - dry_split.from) / 1e9 - dry_split.start - t * dry_split.turn >= 0.75) since = last = now;
        return;
    }
    if (n < 4096) { each[n++] = (now - last) / 1e6f; last = now; }
}
