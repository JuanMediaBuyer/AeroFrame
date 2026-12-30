// Compute work that need not wait for the pixels drawn before it (Metal 4 path).
//
// Between two render passes the title often runs a few dispatches that only find out what the next pass draws (its
// meshlet culls: 13 times in the frame recorded on 25 Dec 2026). A compute encoder waited for every stage of the pass before, so
// the next pass's vertices could not begin until the last pixel was done. In that frame, replayed on an M5 with 8 GPU
// cores, those waits cost 0.6 ms of 39.3.
//
// WINMAC_MTL4_COMPUTE_AHEAD=1 (off unless set): a compute encoder waits for the vertex, object and mesh stages of the pass before
// it, not for its pixels, when all of this holds:
// - The title stated at least one barrier between the two, and every one of them says that nothing in compute, copy or
//   build work needs the pixels (AHEAD_COMPUTE, from the sync scopes of its enhanced barriers: list/metal.rs,
//   `record_ahead`). A barrier of the layer's own, or one about everything, is not marked, and the encoder waits for all.
// - Nothing older is owed: any barrier not marked for compute and for vertex work, since the last encoder that waited for all
//   pixels, makes the next one wait for them. The recorder puts one that names no stage at the start of every command list.
// - One render pass alone ended since the last compute encoder, none of its programs wrote buffers, and it was not split.
// - The encoder begins with a dispatch, and holds dispatches alone: anything else ends it, and what follows waits for all.
// The render pass after it waits with its vertices for the compute work, and with its pixels for the pass before, as a
// pass right after another does (WINMAC_MTL4_TBDR_PIPE); for all of it, if a barrier in between has vertex work wait for pixels.
// WINMAC_METAL_LIVE_AB=ahead:<seconds> weighs it within one session. A line every 20,000 encoders says how many went ahead.
#pragma once
enum { AHEAD_COMPUTE = 1 << 16, AHEAD_VERTEX = 1 << 17 };
enum { AHEAD_SAID_NOTHING, AHEAD_FREE, AHEAD_WAIT };
struct ahead {
    int said;        // what the barriers since the last render pass say
    int owed;        // an unmarked barrier no encoder has waited for since
    int vertex_owed; // one that has the pixels ahead of vertex work, since the last encoder that waited
    int passes;      // render passes ended since the last compute encoder
    int pixels;      // a render pass began since the last encoder that waited for all: without one a barrier owes nothing
};
static struct ahead ahead_st = { .said = AHEAD_WAIT, .owed = 1, .vertex_owed = 1, .pixels = 1 };
static u64 ahead_went, ahead_not[5];
static int ahead_on(void)
{
    static _Atomic int on = -1;
    int v = atomic_load_explicit(&on, memory_order_relaxed);
    if (v < 0) { const char *e = getenv("WINMAC_MTL4_COMPUTE_AHEAD"); v = e && *e && strcmp(e, "0"); atomic_store(&on, v); }
    return v ^ lab_other(LAB_AHEAD);
}
static void ahead_reset(void) { ahead_st = (struct ahead){ .said = AHEAD_WAIT, .owed = 1, .vertex_owed = 1, .pixels = 1 }; }
// A render pass ended. `whole`: with one fence for all of it, and not in pieces.
static void ahead_pass(int whole) { ahead_st.said = AHEAD_SAID_NOTHING; ahead_st.passes += whole ? 1 : 2; ahead_st.pixels = 1; }
// A barrier, in a render pass or not. Returns 1 when an encoder that went ahead has to end here.
static int ahead_barrier(u64 flags, int in_pass)
{
    if (in_pass) ahead_st.pixels = 1;
    if (!(flags & AHEAD_VERTEX)) ahead_st.vertex_owed |= ahead_st.pixels;
    if (flags & AHEAD_COMPUTE) { if (ahead_st.said == AHEAD_SAID_NOTHING) ahead_st.said = AHEAD_FREE; return 0; }
    ahead_st.said = AHEAD_WAIT; ahead_st.owed |= ahead_st.pixels;
    return 1;
}
// Whether the compute encoder about to begin may go ahead. `clear`: nothing else keeps it (fences armed, no aliasing due).
static int ahead_may(int dispatch, int clear)
{
    int why = !dispatch ? 0 : ahead_st.said != AHEAD_FREE ? 1 : ahead_st.owed || ahead_st.vertex_owed ? 2 : ahead_st.passes != 1 ? 3 : !clear ? 4 : 5;
    if (why < 5) ahead_not[why]++; else ahead_went++;
    u64 all = ahead_went; for (int i = 0; i < 5; i++) all += ahead_not[i];
    if (all % 20000 == 0 && ahead_on())
        fprintf(stderr, "winmac_metal: compute ahead of pixels: %llu encoders of %llu went; the others: no dispatch first %llu, no barrier that lets it %llu, an older one owed %llu, not one pass %llu, other waits %llu\n",
                ahead_went, all, ahead_not[0], ahead_not[1], ahead_not[2], ahead_not[3], ahead_not[4]);
    return why == 5;
}
// The encoder begun waited for every pixel (`all`), or went ahead.
static void ahead_began(int all) { if (all) { ahead_st.owed = 0; ahead_st.vertex_owed = 0; ahead_st.pixels = 0; } ahead_st.passes = 0; ahead_st.said = all ? AHEAD_WAIT : AHEAD_FREE; }
