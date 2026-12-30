// The hand-over between the Metal 4 queue and the Metal 3 command buffers that run FSR 4 (and MetalFX without Metal 4),
// every frame: Metal 4 signals, the Metal 3 buffer waits, works and signals, and Metal 4 waits for that.
//
// An M5 on macOS 27 lets a Metal 4 queue whose wait is never answered go on after 4.00 s, without an error (a Metal 3
// buffer fails after 5 s instead; a fence does not wait at all). Two frames of a 46-minute session took 4,001 and
// 4,016 ms, the GPU doing nothing, no error: such a wait. How the answer was missed is not known: the same pattern gave
// none in 215,000 frames with FSR 4 outside the title. So the CPU answers too, once the Metal 3 buffer is complete: what was waited
// for has then happened, and a wait that was answered already is not touched by it.
//
// Every answer is given, also where newer hand-overs are encoded already: the CPU is frames ahead of the GPU, and the
// queue stands at the oldest. One given late does no harm: a shared event's value never goes back, whoever signals
// (checked for the CPU and the GPU). The answers have an event of their own, so that they count for no other wait: the
// other one numbers the display queue's work too.
//
// WINMAC_MTL4_HANDOVER_CHECK=0: the GPU's answer alone, as before. WINMAC_MTL4_TEST_LOSE_HANDOVER=1: the GPU's answer is
// left out, for tests.
static id<MTLSharedEvent> mtl4_m3ev;
static u64 mtl4_m3val;
static os_unfair_lock mtl4_m3_lock = OS_UNFAIR_LOCK_INIT;
// When the last such buffer ended on the GPU, until a Metal 4 command buffer has started after it.
static double mtl4_m3_ended;

static int mtl4_handover_check(void)
{
    static int on = -1;
    if (on < 0) { const char *e = getenv("WINMAC_MTL4_HANDOVER_CHECK"); on = !(e && !strcmp(e, "0")); }
    return on;
}

static void mtl4_sync_to_m3(id<MTLCommandBuffer> m3_cb)
{
    if (!mtl4_cmd_is_active || !m3_cb || !mtl4_xev) return;
    if (@available(macOS 26.0, *)) {
        if (!mtl4_last_on_m3) {
            id<MTL4CommandQueue> q4 = (id<MTL4CommandQueue>)mtl4_queue;
            u64 v = ++mtl4_xval;
            [q4 signalEvent:mtl4_xev value:v];
            [m3_cb encodeWaitForEvent:mtl4_xev value:v];
            mtl4_last_on_m3 = 1;
        }
    }
}

// Called before `m3_cb` is committed, with its last work in it.
static void mtl4_sync_from_m3(id<MTLCommandBuffer> m3_cb)
{
    if (!mtl4_cmd_is_active || !m3_cb || !mtl4_m3ev) return;
    if (@available(macOS 26.0, *)) {
        static int lose = -1;
        if (lose < 0) { const char *e = getenv("WINMAC_MTL4_TEST_LOSE_HANDOVER"); lose = e && !strcmp(e, "1"); }
        id<MTL4CommandQueue> q4 = (id<MTL4CommandQueue>)mtl4_queue;
        u64 v = ++mtl4_m3val;
        if (!lose) [m3_cb encodeSignalEvent:mtl4_m3ev value:v];
        [q4 waitForEvent:mtl4_m3ev value:v];
        int check = mtl4_handover_check();
        if (check || commit_lines_on()) {
            id<MTLSharedEvent> ev = mtl4_m3ev;
            [m3_cb addCompletedHandler:^(id<MTLCommandBuffer> done) {
                // Failed too: nothing more comes of it.
                if (check) ev.signaledValue = v;
                os_unfair_lock_lock(&mtl4_m3_lock);
                mtl4_m3_ended = done.GPUEndTime;
                os_unfair_lock_unlock(&mtl4_m3_lock);
            }];
        }
        mtl4_last_on_m3 = 0;
        mtl4_need_queue_bar = 1;
    }
}

// A Metal 4 command buffer committed at `commit` has started at `start`: a line where the queue stood still behind a
// hand-over (with WINMAC_METAL_HITCH_MS and WINMAC_METAL_CPU_TIMES, which give the times).
static void mtl4_handover_started(double commit, double start)
{
    if (!commit_lines_on() || !(start > 0)) return;
    os_unfair_lock_lock(&mtl4_m3_lock);
    double ended = mtl4_m3_ended;
    if (ended > 0 && start >= ended) mtl4_m3_ended = 0;
    else ended = 0;
    os_unfair_lock_unlock(&mtl4_m3_lock);
    if (ended > 0 && start - fmax(ended, commit) > 0.1)
        fprintf(stderr, "winmac_metal: the Metal 4 queue stood still %.0f ms after the Metal 3 work it waits for (FSR 4) was done\n",
                (start - fmax(ended, commit)) * 1e3);
}
