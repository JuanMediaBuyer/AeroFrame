// The display queue gets a picture when the main queue has made it (WINMAC_MTL4_DISPLAY_HOLD).
//
// The bridge draws a frame on one Metal 4 queue and shows it on another. Without this the display's command buffer is
// committed at once and its queue waits on the GPU for the main queue's event. Every freeze of 4 s that a log has with
// times (four, of 21 and 23 December) went alike: the main queue's buffer started and stood still half way; the display
// queue's wait ran out 4.00 s after its own commit; and 2 to 10 ms later the main buffer went on, before 4 s of its own
// were over. So the main queue stood behind the waiting display queue, which waited for it.
//
// Here the display queue never waits for the main one. A thread waits for the event, with the main work done commits the
// picture, and the GPU has no queue that stands. The picture starts about 0.1 ms later (0.14 instead of 0.04 ms after the
// main queue's end, on an M5); the main queue notices nothing.
//
// - In order: one serial queue commits them all, and nothing else commits to the display queue meanwhile. With frame
//   generation the made picture and the title's are handed over one after the other, both for the same value. A session
//   with Apple's frame recorder, which must see a frame's buffers inside the frame, goes the old way.
// - The wait ends after 4 s as the GPU's does, and the picture is shown then: nothing is stricter or shorter than before.
// - What the picture reads is held by a residency set of the buffer's own: the bridge's set lets go of a texture the title
//   gave up when the next submission is complete, and this buffer may be committed after that.
enum { DISP_HOLD_SLOTS = 32 }; // the display queue's ring (MTL4_PRES_RING)
static dispatch_queue_t disp_hold_queue;
static id disp_hold_sets[DISP_HOLD_SLOTS];
static NSArray *disp_hold_has[DISP_HOLD_SLOTS];
static _Atomic u64 disp_hold_n, disp_hold_out;

static int disp_hold_on(void)
{
    static int on = -1;
    if (on < 0) {
        const char *e = getenv("WINMAC_MTL4_DISPLAY_HOLD"), *rec = getenv("MTL_CAPTURE_ENABLED");
        on = e && !strcmp(e, "1") && !(rec && !strcmp(rec, "1"));
        if (on) {
            disp_hold_queue = dispatch_queue_create("winmac.metal.display_hold",
                dispatch_queue_attr_make_with_qos_class(DISPATCH_QUEUE_SERIAL, QOS_CLASS_USER_INTERACTIVE, 0));
            fprintf(stderr, "winmac_metal: a picture goes to the display queue when the main queue has made it (WINMAC_MTL4_DISPLAY_HOLD=1)\n");
        }
    }
    return on;
}

// Every picture handed over so far is committed when this returns. Under submit_lock, as `disp_hold_commit`.
static void disp_hold_drain(void)
{
    if (disp_hold_queue) dispatch_sync(disp_hold_queue, ^{});
}

// The allocation a texture's memory belongs to.
static id<MTLAllocation> disp_hold_allocation(id<MTLTexture> t)
{
    while (t.parentTexture) t = t.parentTexture;
    if (t.buffer) return t.buffer.heap ? (id<MTLAllocation>)t.buffer.heap : t.buffer;
    return t.heap ? (id<MTLAllocation>)t.heap : t;
}

// `cb` (of ring slot `slot`, whose last use is complete) keeps the memory of the textures `of` resident by itself. NO: it
// cannot, and the caller goes the old way.
static BOOL disp_hold_keep(id<MTL4CommandBuffer> cb, int slot, NSArray<id<MTLTexture>> *of) API_AVAILABLE(macos(26.0))
{
    NSMutableArray *want = [NSMutableArray new];
    for (id<MTLTexture> t in of) {
        id<MTLAllocation> memory = disp_hold_allocation(t);
        if (![want containsObject:memory]) [want addObject:memory];
    }
    if (!want.count) return YES;
    id<MTLResidencySet> set = disp_hold_sets[slot];
    if (!set) {
        MTLResidencySetDescriptor *rd = [MTLResidencySetDescriptor new];
        rd.label = @"winmac.display_hold";
        rd.initialCapacity = 2;
        set = [device newResidencySetWithDescriptor:rd error:nil];
        if (!set) return NO;
        disp_hold_sets[slot] = set;
    }
    if (![disp_hold_has[slot] isEqualToArray:want]) {
        [set removeAllAllocations];
        for (id<MTLAllocation> al in want) [set addAllocation:al];
        [set commit];
        disp_hold_has[slot] = want;
    }
    [cb useResidencySet:set];
    return YES;
}

// `commit` runs once `xev` has `value`, after all those handed over before it.
static void disp_hold_commit(id<MTLSharedEvent> xev, u64 value, void (^commit)(void))
{
    dispatch_async(disp_hold_queue, ^{
        @autoreleasepool {
            atomic_fetch_add(&disp_hold_n, 1);
            if (![xev waitUntilSignaledValue:value timeoutMS:4000]) {
                u64 n = atomic_fetch_add(&disp_hold_out, 1) + 1;
                fprintf(stderr, "winmac_metal: the main queue did not finish a picture's work within 4 s (%llu of %llu pictures); shown as it is\n",
                        n, atomic_load(&disp_hold_n));
            }
            commit();
        }
    });
}
