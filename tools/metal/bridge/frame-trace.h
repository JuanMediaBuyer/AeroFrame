// WINMAC_METAL_TRACE=<folder>: whole frames of a running title written as a GPU trace (.gputrace), for timing its real
// work afterwards without the title: tools/metal/trace-swap.py puts another version of a shader into one,
// tools/macos/trace-ab.py replays both and compares (included by the bridge, tools/macos/metal-bridge.sh). The process
// needs MTL_CAPTURE_ENABLED=1 from its start; with that, Metal's calls go through Apple's recorder all the time, so a
// session run for a trace says nothing about the frame rate.
//
// A trace is asked for by a file <folder>/go, whose content is the number of frames (one if empty, four at most). It
// begins with the first submission after a present and ends with the first after that many more: submissions are made
// on another thread than presents, so the frame's work is whole but may begin with the tail of the one ahead. The file
// is renamed to `taken` (or `refused`, with the reason in the log). It waits until the disk holds what the device has
// allocated and FT_SPARE more, since macOS needs room for swap, and is refused after FT_PATIENCE without.
// WINMAC_METAL_TRACE_SUBMITS=<first>,<count>: these submissions instead, for work that presents nothing (tests).
// One call that the recorder does not support (an archive opened, some private ones) makes it refuse every later capture
// of the process, whatever is to be captured. So a capture is begun and ended with nothing in it at the first submission
// and once a minute (1 ms, 120 KB, deleted): a session that cannot be recorded says so at once, with Apple's reason, and
// leaves the file `unable`.
#define FT_SPARE (6ull << 30)
#define FT_PATIENCE 180000000000ull       // 3 minutes: the recorder itself takes memory for as long as it waits
static int ft_mode = -1;                 // 0 off, 1 waits for the file, 2 counts submissions
static char ft_dir[1024];
static _Atomic u64 ft_presents;
static u64 ft_submits, ft_first, ft_count, ft_until, ft_asked_at, ft_polled, ft_made, ft_began;
static u64 ft_short_since;               // when the disk was first found too full for this request
static int ft_state;                     // 0 idle, 1 asked for, 2 recording
static int ft_on(void)
{
    if (ft_mode >= 0) return ft_mode;
    const char *dir = getenv("WINMAC_METAL_TRACE"), *subs = getenv("WINMAC_METAL_TRACE_SUBMITS");
    int mode = 0;
    if (dir && dir[0] == '/' && strlen(dir) < sizeof ft_dir - 64) {
        snprintf(ft_dir, sizeof ft_dir, "%s", dir);
        unsigned long long a = 0, b = 0;
        mode = subs && sscanf(subs, "%llu,%llu", &a, &b) == 2 && b ? 2 : 1;
        ft_first = a; ft_count = b;
        if (![[MTLCaptureManager sharedCaptureManager] supportsDestination:MTLCaptureDestinationGPUTraceDocument]) {
            fprintf(stderr, "winmac_metal: WINMAC_METAL_TRACE: no trace here, MTL_CAPTURE_ENABLED=1 is not set\n");
            mode = 0;
        } else fprintf(stderr, "winmac_metal: WINMAC_METAL_TRACE: frames are recorded to %s on request\n", ft_dir);
    }
    return ft_mode = mode;
}
static NSString *ft_why(NSError *e)
{
    return [NSString stringWithFormat:@"%@ %@", e.localizedDescription ?: @"?", e.localizedFailureReason ?: @""];
}
static int ft_unable;
static void ft_try(void)
{
    static u64 next;
    u64 now = now_ns();
    if (ft_unable || now < next) return;
    next = now + 60000000000ull;
    MTLCaptureManager *m = [MTLCaptureManager sharedCaptureManager];
    if (m.isCapturing) return;
    MTLCaptureDescriptor *d = [MTLCaptureDescriptor new];
    d.captureObject = [m newCaptureScopeWithDevice:device];
    d.destination = MTLCaptureDestinationGPUTraceDocument;
    d.outputURL = [NSURL fileURLWithPath:[NSString stringWithFormat:@"%s/try.tmp.gputrace", ft_dir]];
    NSError *e = nil;
    [[NSFileManager defaultManager] removeItemAtURL:d.outputURL error:nil];
    if ([m startCaptureWithDescriptor:d error:&e]) [m stopCapture];
    else {
        ft_unable = 1;
        fprintf(stderr, "winmac_metal: WINMAC_METAL_TRACE: UNABLE, this session cannot be recorded: %s\n", ft_why(e).UTF8String);
        [ft_why(e) writeToFile:[NSString stringWithFormat:@"%s/unable", ft_dir] atomically:YES encoding:NSUTF8StringEncoding error:nil];
    }
    [[NSFileManager defaultManager] removeItemAtURL:d.outputURL error:nil];
}
static void ft_present(void) { atomic_fetch_add_explicit(&ft_presents, 1, memory_order_relaxed); }
static void ft_answer(const char *as)
{
    char from[1100], to[1100];
    snprintf(from, sizeof from, "%s/go", ft_dir); snprintf(to, sizeof to, "%s/%s", ft_dir, as);
    rename(from, to);
}
// Ahead of a submission's first command, with the submit lock held: no command buffer of it is begun.
static void ft_submission(void)
{
    if (!ft_on()) return;
    u64 frame = atomic_load_explicit(&ft_presents, memory_order_relaxed), n = ft_submits++;
    if (ft_state == 0) {
        if (ft_mode == 1) ft_try();
        if (ft_mode == 2) { if (n != ft_first) return; }
        else {
            u64 now = now_ns();
            if (now < ft_polled + 250000000ull) return;
            ft_polled = now;
            char path[1100], text[16] = "";
            snprintf(path, sizeof path, "%s/go", ft_dir);
            FILE *f = fopen(path, "r");
            if (!f) { ft_short_since = 0; return; }
            size_t got = fread(text, 1, sizeof text - 1, f); (void)got;
            fclose(f);
            int frames = atoi(text);
            ft_count = frames < 1 ? 1 : frames > 4 ? 4 : (u64)frames;
        }
        ft_state = 1; ft_asked_at = frame;
        if (ft_mode == 1) return;
    }
    MTLCaptureManager *m = [MTLCaptureManager sharedCaptureManager];
    if (ft_state == 1) {
        if (ft_mode == 1 && frame == ft_asked_at) return;
        u64 need = device.currentAllocatedSize, room = 0;
        struct statfs fs;
        if (statfs(ft_dir, &fs) == 0) room = (u64)fs.f_bavail * fs.f_bsize;
        if (room < need + FT_SPARE) {
            u64 now = now_ns(), since = ft_short_since;
            int over = ft_mode == 2 || (since && now - since > FT_PATIENCE);
            if (!since || over)
                fprintf(stderr, "winmac_metal: WINMAC_METAL_TRACE: %s, the disk has %.1f GiB free; the trace may take %.1f and %.0f stay free\n",
                        over ? "refused" : "waits for room", room / 1073741824.0, need / 1073741824.0, FT_SPARE / 1073741824.0);
            ft_state = 0;
            // The request stays: it is read again in five seconds, and the frame is another by then.
            if (!over) { if (!since) ft_short_since = now; ft_polled = now + 4750000000ull; return; }
            ft_answer("refused"); ft_short_since = 0; if (ft_mode == 2) ft_mode = 0;
            return;
        }
        ft_short_since = 0;
        // What the GPU still writes would be read half done.
        for (int i = 0; i < 2000 && atomic_load(&cb_inflight) > 0; i++) usleep(1000);
        MTLCaptureDescriptor *d = [MTLCaptureDescriptor new];
        d.captureObject = device;
        d.destination = MTLCaptureDestinationGPUTraceDocument;
        d.outputURL = [NSURL fileURLWithPath:[NSString stringWithFormat:@"%s/frame-%llu.gputrace", ft_dir, (unsigned long long)(ft_mode == 2 ? n : frame)]];
        NSError *e = nil;
        ft_began = now_ns();
        if (![m startCaptureWithDescriptor:d error:&e]) {
            fprintf(stderr, "winmac_metal: WINMAC_METAL_TRACE: not started: %s\n", ft_why(e).UTF8String);
            ft_answer("refused"); ft_state = 0; if (ft_mode == 2) ft_mode = 0;
            return;
        }
        ft_state = 2; ft_until = (ft_mode == 2 ? n : frame) + ft_count;
        fprintf(stderr, "winmac_metal: WINMAC_METAL_TRACE: recording from frame %llu, %.1f GiB allocated, %d buffers in flight, started in %.0f ms\n",
                (unsigned long long)frame, need / 1073741824.0, atomic_load(&cb_inflight), (now_ns() - ft_began) / 1e6);
        return;
    }
    if ((ft_mode == 2 ? n : frame) < ft_until) return;
    [m stopCapture];
    ft_state = 0; ft_made++;
    fprintf(stderr, "winmac_metal: WINMAC_METAL_TRACE: trace %llu written in %.1f s, up to frame %llu\n",
            (unsigned long long)ft_made, (now_ns() - ft_began) / 1e9, (unsigned long long)frame);
    ft_answer("taken");
    if (ft_mode == 2) ft_mode = 0;
}
