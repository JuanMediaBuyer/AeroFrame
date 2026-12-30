// SPDX-License-Identifier: GPL-3.0-or-later
// Which frame generation makes the pictures between the title's: none, Apple's (MetalFX) or AMD's (Redstone, redstone.h).
// WINMAC_METALFX_FG=0|1|redstone at the start, entry 18 of the settings menu while the title runs. All of it under `submit_lock` but
// `fg_kind` and `fg_redstone_off`, which the upscale only reads.
//
// Redstone needs the Metal 4 way to the screen, the folder tools/macos/redstone/install.sh makes and pictures of 1920x1080, 2048x1152, 2304x1296, 2560x1440 or
// 3840x2160. Where one of these is missing no picture is made: the log and the menu say why, the counter says "RS off", and the title's own pictures
// go on. Nobody takes its place, for who chose Redstone should not have to find out that he looks at MetalFX. While its programs are being made (a
// second or two, once) there is no picture either.
#if WINMAC_HAVE_REDSTONE
#include "redstone.h"
#else // built without it (an SDK before macOS 26): never there
static int redstone_there(id<MTLDevice> d, char *why, size_t room) { (void)d; snprintf(why, room, "this bridge was built without it"); return 0; }
static int redstone_ready(MTLPixelFormat f, uint64_t w, uint64_t h, char *why, size_t room) { (void)f; (void)w; (void)h; (void)why; (void)room; return -1; }
static void redstone_let_go(void) {}
static float redstone_camera_share(void) { return 0; }
static uint64_t redstone_bytes(void) { return 0; }
static int redstone_finish(id keep, id queue, char *why, size_t room) { (void)keep; (void)queue; (void)why; (void)room; return 0; }
static void redstone_neural_want(int on) { (void)on; }
static void redstone_pictures_want(int most) { (void)most; }
static int redstone_between_ready(id keep) { (void)keep; return 0; }
static int redstone_between(id keep, id queue, const float *at, int n, id<MTLTexture> __strong *out, char *why, size_t room) { (void)keep; (void)queue; (void)at; (void)n; (void)out; (void)why; (void)room; return 0; }
static int redstone_neural_state(void) { return -1; }
static void redstone_neural_counts(unsigned *made, unsigned *left, double *networks, double *chip) { *made = *left = 0; *networks = *chip = 0; }
#endif
enum { FG_OFF = 0, FG_METALFX = 1, FG_AS_STARTED = 2, FG_REDSTONE = 3, FG_CANNOT = 4 }; // the last: an answer, Redstone asked for and not to be had
static _Atomic int fg_kind;          // what is asked for, 0 when nothing is or can be made
static _Atomic int fg_redstone_off;  // asked for, and cannot be: nobody makes pictures
static BOOL fg_was_redstone;         // the last picture's history is Redstone's
static int fg_redstone_refusals;     // pictures in a row

static int fg_kind_asked(const char *v)
{
    if (!v || !v[0] || !strcmp(v, "0") || !strcasecmp(v, "false") || !strcasecmp(v, "off")) return FG_OFF;
    return !strcasecmp(v, "redstone") || !strcmp(v, "3") ? FG_REDSTONE : FG_METALFX;
}

static void fg_redstone_not(const char *why)
{
    if (atomic_exchange(&fg_redstone_off, 1)) return;
    fprintf(stderr, "winmac_metal: AMD Redstone was asked for and makes no pictures here, and nothing takes its place: %s\n", why);
    redstone_let_go();
}

// The settings menu's "Neural Engine for Redstone" and WINMAC_REDSTONE_NEURAL=1: off unless asked for.
static int fg_neural_env(void)
{
    const char *e = getenv("WINMAC_REDSTONE_NEURAL");
    return e && !strcmp(e, "1");
}

// The settings menu's "Redstone multiplier" and WINMAC_FG_PICTURES: how many pictures there are at most for each of the title's, that one counted. 2 unless 3 or 4 is asked for.
static _Atomic int fg_most_now = 2;
static int fg_most(void) { return atomic_load_explicit(&fg_most_now, memory_order_relaxed); }
static int fg_most_env(void)
{
    const char *e = getenv("WINMAC_FG_PICTURES");
    return e && !strcmp(e, "3") ? 3 : e && !strcmp(e, "4") ? 4 : 2;
}
static int fg_most_set(int most)
{
    if (most < 2 || most > 4) most = fg_most_env();
    atomic_store(&fg_most_now, most);
    redstone_pictures_want(most);
    return most;
}
static _Atomic unsigned fg_rows[5]; // fg-late.h

// What the pictures are made by from now on.
static void fg_log_anew(void);
static void fg_kind_set(int kind)
{
    fg_log_anew();
    const int was = atomic_exchange(&fg_kind, kind);
    if (kind != FG_REDSTONE) {
        if (was == FG_REDSTONE) redstone_let_go();
        return;
    }
    fg_redstone_refusals = 0;
    atomic_store(&fg_redstone_off, 0);
    char why[300] = "";
    if (!mtl4_cmd_active()) fg_redstone_not("it needs the Metal 4 command path (WINMAC_METAL4_CMD=1)");
    else if (!redstone_there(device, why, sizeof why)) fg_redstone_not(why);
}

// Redstone's, whether it can or not: none of MetalFX's work is done for it.
static BOOL fg_by_redstone(void)
{
    return atomic_load(&fg_kind) == FG_REDSTONE;
}
static BOOL fg_redstone_cannot(void)
{
    return fg_by_redstone() && atomic_load(&fg_redstone_off);
}

// 1: Redstone makes this picture. 0: it is being prepared or cannot, nobody does. -1: MetalFX.
static int fg_redstone_turn(id<MTLTexture> picture)
{
    if (!fg_by_redstone()) return -1;
    if (fg_redstone_cannot()) return 0;
    char why[300] = "";
    const int ready = redstone_ready(picture.pixelFormat, picture.width, picture.height, why, sizeof why);
    if (ready < 0) fg_redstone_not(why);
    return ready > 0;
}

// For a kept log: every 10 s what the title made, what was shown with the made ones between, and when they were on the screen.
static os_unfair_lock fg_log_lock = OS_UNFAIR_LOCK_INIT;
static struct { u64 from, real, made, seen, lost; double last, sum, squares, late; u64 lates; } fg_log;
static void fg_log_shown(double at, u64 handed)
{
    os_unfair_lock_lock(&fg_log_lock);
    if (at > 0) {
        if (fg_log.last > 0 && at > fg_log.last && at - fg_log.last < 0.25) {
            const double gap = at - fg_log.last;
            fg_log.seen++; fg_log.sum += gap; fg_log.squares += gap * gap;
        }
        if (at > fg_log.last) fg_log.last = at;
        if (handed) { fg_log.late += at - (double)handed * 1e-9; fg_log.lates++; }
    } else fg_log.lost++;
    os_unfair_lock_unlock(&fg_log_lock);
}
static void fg_log_anew(void)
{
    os_unfair_lock_lock(&fg_log_lock);
    memset(&fg_log, 0, sizeof fg_log);
    os_unfair_lock_unlock(&fg_log_lock);
}
static int marks_tell(char *to, size_t room, u64 pictures); // fg-marks.h
static void fg_log_picture(id<MTLDrawable> shown, BOOL made, u64 handed)
{
    [shown addPresentedHandler:^(id<MTLDrawable> d) { fg_log_shown(d.presentedTime, made ? 0 : handed); }];
    os_unfair_lock_lock(&fg_log_lock);
    const u64 now = now_ns();
    if (!fg_log.from || now - fg_log.from > 60000000000ull) { memset(&fg_log, 0, sizeof fg_log); fg_log.from = now; }
    if (made) fg_log.made++; else fg_log.real++;
    const double s = (double)(now - fg_log.from) * 1e-9;
    char line[512] = "";
    if (!made && s >= 10) {
        const double mean = fg_log.seen ? fg_log.sum / (double)fg_log.seen : 0;
        const double off = fg_log.seen ? sqrt(fmax(fg_log.squares / (double)fg_log.seen - mean * mean, 0)) : 0;
        const int n = snprintf(line, sizeof line, "winmac_metal: frame generation by %s: %.1f real fps, %.1f made, %.1f shown; on the screen every %.1f ms +- %.1f, "
                 "%llu never shown, a real picture %.1f ms after it was handed over",
                 fg_by_redstone() ? "AMD Redstone" : "MetalFX", (double)fg_log.real / s, (double)fg_log.made / s, (double)(fg_log.real + fg_log.made) / s,
                 mean * 1e3, off * 1e3, fg_log.lost, fg_log.lates ? fg_log.late / (double)fg_log.lates * 1e3 : 0.0);
        if (n > 0 && n < (int)sizeof line) marks_tell(line + n, sizeof line - (size_t)n, fg_log.real);
        const double last = fg_log.last;
        memset(&fg_log, 0, sizeof fg_log);
        fg_log.from = now; fg_log.last = last;
    }
    os_unfair_lock_unlock(&fg_log_lock);
    if (!line[0]) return;
    if (fg_by_redstone()) {
        unsigned done, left;
        double networks, chip;
        char neural[160] = "";
        redstone_neural_counts(&done, &left, &networks, &chip);
        if (done || left)
            snprintf(neural, sizeof neural, "; on the Neural Engine %u made, %u left out, %.1f ms the networks, %.1f ms the graphics chip between them", done, left, networks, chip);
        char rows[120] = "";
        const unsigned two = atomic_exchange(&fg_rows[2], 0), three = atomic_exchange(&fg_rows[3], 0), four = atomic_exchange(&fg_rows[4], 0);
        if (fg_most() > 2) snprintf(rows, sizeof rows, "; up to %dx: %u frames at 2x, %u at 3x, %u at 4x", fg_most(), two, three, four);
        fprintf(stderr, "%s; camera found by %.0f %% of the points, %.0f MiB%s%s\n", line, redstone_camera_share() * 100, (double)redstone_bytes() / 1048576, neural, rows);
    }
    else fprintf(stderr, "%s\n", line);
}
