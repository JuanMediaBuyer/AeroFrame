// WINMAC_METAL_BARRIER_TRACK=1: the recorder (crates/winmac-gpu/src/metal/order.rs) marks the barriers of the title's
// between dispatches (BAR_LAZY) and puts one of its own (BAR_NEED) ahead of each dispatch that shares memory with one it
// has to come after. A Metal 4 submission takes the one kind or the other: tracked, the marked ones order nothing between
// dispatches (they still do for blits, builds and render passes), the bridge adds none at a change of pipeline, and the
// recorder's stand; otherwise the recorder's are passed over and all is as before. BAR_DISTRUST: a barrier, and no
// tracking for the rest of the submission (what the recorder went by has changed since). Side B of WINMAC_METAL_SIDES is
// not tracked; with WINMAC_METAL_BARRIER_TRACK=sides that side alone is. The Metal 3 path is never.
enum { BAR_LAZY = 1 << 9, BAR_NEED = 1 << 10, BAR_DISTRUST = 1 << 11 };
static _Atomic u64 bar_left_out;

static int bar_track_now(void)
{
    static int set = -1;
    if (set < 0) { const char *v = getenv("WINMAC_METAL_BARRIER_TRACK"); set = v && !strcmp(v, "1") ? 1 : v && !strcmp(v, "sides") ? 2 : 0; }
    if (!set) return 0;
    const int b = sides_on() && sides_b_at(now_ns());
    return set == 2 ? b : !b;
}
