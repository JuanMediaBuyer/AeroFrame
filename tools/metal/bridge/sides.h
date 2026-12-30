// Two settings of the compute barriers side by side in one session (WINMAC_METAL_SIDES): two runs of the game differ by up
// to 27 % with the same build, so a few per cent can only be seen within one.
//
// WINMAC_METAL_SIDES=<seconds a turn>,<start>,<length>: from `start` seconds after the first submission, for `length`
// seconds, submissions take turns between side A (WINMAC_METAL_SERIAL_COMPUTE as set) and side B
// (WINMAC_METAL_SIDES_SERIAL, `0` unless set: the title's own barriers alone), in the order A B B A, so that a slow drift
// of the scene falls on both. One line a turn, without its first 0.75 s (frames of the turn before are still running),
// with the GPU's busy time a frame; tools/macos/sides.py reads them. B needs
// WINMAC_METAL_BARRIER_AFTER_PIPES=d511f57ab09c0a90 (the exposure histogram's clear): without it frames were white on an
// M5. The barrier stands in both sides then. A fourth value, `on`: side B from the window's end on. Off when unset.
static _Atomic u64 sides_busy_ns;
static struct { int on, serial, after; u64 from, turn, until; } sides;

static int sides_serial_value(const char *v)
{
    if (!v || !v[0] || !strcmp(v, "0")) return 0;
    return !strcmp(v, "pipeline") ? 2 : !strcmp(v, "direct") ? 3 : 1;
}

static int sides_on(void)
{
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        const char *e = getenv("WINMAC_METAL_SIDES");
        double turn = 0, start = 0, length = 0;
        char after[4] = "";
        if (!e || sscanf(e, "%lf,%lf,%lf,%3s", &turn, &start, &length, after) < 3 || !(turn >= 2) || !(start >= 0) || !(length > 0)) return;
        sides.serial = sides_serial_value(getenv("WINMAC_METAL_SIDES_SERIAL"));
        sides.from = now_ns() + (u64)(start * 1e9); sides.turn = (u64)(turn * 1e9); sides.until = sides.from + (u64)(length * 1e9);
        sides.after = !strcmp(after, "on");
        sides.on = 1;
        fprintf(stderr, "winmac_metal: sides: compute barriers in turns of %.0f s from %.0f s on, for %.0f s: A as set, B serial mode %d\n",
                turn, start, length, sides.serial);
    });
    return sides.on;
}

// The turn at `now`: -1 outside the window.
static long sides_turn(u64 now) { return !sides.on || now < sides.from || now >= sides.until ? -1 : (long)((now - sides.from) / sides.turn); }
static int sides_is_b(long turn) { return turn >= 0 && ((turn & 3) == 1 || (turn & 3) == 2); }
static int sides_b_at(u64 now) { return sides_is_b(sides_turn(now)) || (sides.after && now >= sides.until); }

// The barrier mode of one submission: its whole stream takes it.
static int sides_serial(int as_set) { return sides_on() && sides_b_at(now_ns()) ? sides.serial : as_set; }

// Once a present, from the thread that presents.
static void sides_frame(void)
{
    if (!sides_on()) return;
    static long turn = -1, frames;
    static u64 since, busy, last, last_busy;
    u64 now = now_ns(), total = atomic_load(&sides_busy_ns);
    long t = sides_turn(now);
    if (t != turn) {
        if (turn >= 0 && since && frames > 1 && last > since)
            fprintf(stderr, "winmac_metal: sides: turn %ld side %c: %ld frames in %.2f s, GPU %.3f ms a frame, %.3f ms a frame in all\n",
                    turn, sides_is_b(turn) ? 'B' : 'A', frames, (last - since) / 1e9, (last_busy - busy) / 1e6 / frames, (last - since) / 1e6 / frames);
        if (t < 0 && turn >= 0) fprintf(stderr, "winmac_metal: sides: over, compute barriers %s from here on\n", sides.after ? "of side B" : "as set");
        turn = t; since = 0; frames = 0;
    }
    if (t < 0) return;
    if (!since) {
        if (now - (sides.from + (u64)t * sides.turn) >= 750000000ull) { since = now; busy = total; frames = 0; }
    } else frames++;
    last = now; last_busy = total;
}
