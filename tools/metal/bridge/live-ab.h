// Which of two ways is quicker in play, measured inside one session: two starts of the game differ by more than any of
// these does (up to 27 % measured), two half minutes of one drive do not.
//
// WINMAC_MTL4_NAME_RESIDENCY (Metal 4 path, WINMAC_METAL_RESIDENCY_DETACH=1): whether every command buffer names the
// residency set (useResidencySet). 1, unless set: it does. 0: the set is only asked to be resident when it changed and
// every WINMAC_METAL_RESIDENCY_KEEP ms, as upstream does since #546. There it took macOS out of a state in which it
// wires and unwires the set at every submission (GPU 41-47 ms to 32-34 ms on a 16 GB M5 Air, in 5 of 7 starts); alone,
// with 13.5 of 16 GiB wired, it cost 2.5 ms a frame here (reports/metalwatch-pengvin-20261225.md). So it is asked, not
// assumed.
//
// WINMAC_METAL_LIVE_AB=<residency|alias|ahead|fault>:<seconds>: that switch changes sides every so many seconds, at a present, and
// a line every four changes says what a frame cost on each. The first second after a change is not counted. Off unless set.
// Sums over a session say little: in one of 43 minutes the two sides of `ahead` were 0.39 ms apart although all but 0.02 % of the
// encoders were the same on both, and two turns of 32 made it. So each turn has a line of its own too, side A as set, which
// tools/macos/sides.py reads in blocks of A B B A (--residency, --alias, --compute, --fault).
#pragma once
#include <math.h>
enum { LAB_NONE, LAB_RESIDENCY, LAB_ALIAS, LAB_AHEAD, LAB_FAULT };
static const char *const lab_names[] = { "", "residency", "alias", "compute", "fault" };
static int lab_what; static u64 lab_every;
static _Atomic int lab_side; // 1: the other way than the switch says
static _Atomic u64 lab_gpu;  // the GPU's time so far, never set back
static void lab_read(const char *v)
{
    lab_what = LAB_NONE;
    const char *colon = v ? strchr(v, ':') : NULL;
    if (!colon) return;
    double s = atof(colon + 1);
    if (!(s >= 3.0 && s <= 600.0)) return;
    if (!strncmp(v, "residency:", 10)) lab_what = LAB_RESIDENCY;
    else if (!strncmp(v, "alias:", 6)) lab_what = LAB_ALIAS;
    else if (!strncmp(v, "ahead:", 6)) lab_what = LAB_AHEAD;
    else if (!strncmp(v, "fault:", 6)) lab_what = LAB_FAULT;
    lab_every = (u64)(s * 1e9);
}
static void lab_init(void)
{
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        const char *v = getenv("WINMAC_METAL_LIVE_AB");
        if (!v || !*v || !strcmp(v, "0")) return;
        lab_read(v);
        fprintf(stderr, lab_what ? "winmac_metal: WINMAC_METAL_LIVE_AB=%s: changes sides while you play, a line says what each cost\n"
                                 : "winmac_metal: WINMAC_METAL_LIVE_AB=%s: not <residency|alias|ahead|fault>:<3 to 600 seconds>; nothing changes sides\n", v);
    });
}
static int lab_other(int what) { return lab_what == what && atomic_load_explicit(&lab_side, memory_order_relaxed); }
static int name_residency(void)
{
    static _Atomic int on = -1;
    int v = atomic_load_explicit(&on, memory_order_relaxed);
    if (v < 0) { const char *e = getenv("WINMAC_MTL4_NAME_RESIDENCY"); v = !(e && !strcmp(e, "0")); atomic_store(&on, v); }
    return v ^ lab_other(LAB_RESIDENCY);
}
struct lab_sum { u64 frames, wall, gpu, slow; };
static struct lab_sum lab_sums[2]; static u64 lab_changes;
// The turn under way: its frames in ms, in order, and the GPU's time in them. Only the presenting thread uses them.
enum { LAB_MOST = 20000 };
static float lab_ms[LAB_MOST]; static int lab_n; static u64 lab_turn_gpu;
static char lab_turn[240]; // the finished turn's line, until it is said
static void (*lab_changed)(int other); // for a side that is not read but set: called with it at each change
static int lab_shorter(const void *a, const void *b) { float x = *(const float *)a, y = *(const float *)b; return (x > y) - (x < y); }
static void lab_turn_done(u64 turn, int side)
{
    const int n = lab_n; lab_turn[0] = 0;
    if (n > 1) {
        double all = 0, step = 0; int slow = 0;
        for (int i = 0; i < n; i++) { all += lab_ms[i]; slow += lab_ms[i] > 100.0f; if (i) step += fabsf(lab_ms[i] - lab_ms[i - 1]); }
        qsort(lab_ms, (size_t)n, sizeof *lab_ms, lab_shorter);
        snprintf(lab_turn, sizeof lab_turn, "%s sides: turn %llu side %c: %d frames in %.2f s, %.3f ms a frame, P95 %.3f ms, step %.3f ms, %d over 100 ms; GPU %.3f ms",
                 lab_names[lab_what], turn, side ? 'B' : 'A', n, all / 1e3, all / n, lab_ms[n * 95 / 100], step / (n - 1), slow, (double)lab_turn_gpu / n / 1e6);
    }
    lab_n = 0; lab_turn_gpu = 0;
}
// One present at `now`, with `gpu` the GPU's time so far. Returns 1 when a line is due. Only the presenting thread calls it.
static int lab_step(u64 now, u64 gpu)
{
    static u64 last, last_gpu, changed;
    if (!lab_what) return 0;
    if (!last) { last = changed = now; last_gpu = gpu; return 0; }
    u64 wall = now - last, spent = gpu - last_gpu;
    last = now; last_gpu = gpu;
    int side = atomic_load(&lab_side), due = 0;
    // A frame of a quarter of a second is a load or a menu, not a cost of either way.
    if (now - changed > 1000000000ull && wall < 250000000ull) {
        struct lab_sum *s = &lab_sums[side];
        s->frames++; s->wall += wall; s->gpu += spent; s->slow += wall > 50000000ull;
        if (lab_n < LAB_MOST) { lab_ms[lab_n++] = (float)((double)wall / 1e6); lab_turn_gpu += spent; }
    }
    if (now - changed >= lab_every) {
        lab_turn_done(lab_changes, side);
        // 0 1 1 0: a scene that grows heavier weighs on both alike.
        lab_changes++;
        atomic_store(&lab_side, (int)(((lab_changes + 1) / 2) & 1));
        changed = now;
        due = lab_changes % 4 == 0;
    }
    return due;
}
static void lab_present(void)
{
    lab_init();
    if (!lab_what) return;
    const int was = lab_other(lab_what), due = lab_step(clock_gettime_nsec_np(CLOCK_UPTIME_RAW), atomic_load(&lab_gpu));
    if (lab_changed && lab_what == LAB_FAULT && was != lab_other(lab_what)) lab_changed(!was);
    if (lab_turn[0]) { fprintf(stderr, "winmac_metal: %s\n", lab_turn); lab_turn[0] = 0; }
    if (!due) return;
    double f[2], g[2], sl[2];
    for (int i = 0; i < 2; i++) {
        double n = lab_sums[i].frames ? (double)lab_sums[i].frames : 1.0;
        f[i] = lab_sums[i].wall / n / 1e6; g[i] = lab_sums[i].gpu / n / 1e6; sl[i] = 100.0 * lab_sums[i].slow / n;
    }
    fprintf(stderr, "winmac_metal: live A/B %s after %llu changes: as set %.2f ms a frame (GPU %.2f, over 50 ms %.1f %%, %llu frames), the other way %.2f ms (GPU %.2f, over 50 ms %.1f %%, %llu frames)\n",
            lab_what == LAB_AHEAD ? "ahead" : lab_names[lab_what], lab_changes, f[0], g[0], sl[0], lab_sums[0].frames, f[1], g[1], sl[1], lab_sums[1].frames);
}
