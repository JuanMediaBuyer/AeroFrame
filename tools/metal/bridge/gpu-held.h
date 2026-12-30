// WINMAC_GPU_HELD (on unless 0): the log says what holds the GPU's clock, whenever that changes.
//
// A hot chip has to give way somewhere. Silica saw it on an M5: after some starts of the Mac the processor's fast cores
// gave way (40.6 ms a frame), after others the GPU did (48.5 ms), and only a restart of the Mac was seen to change
// which. macOS names what holds the GPU's clock in its power controller's states; FAST_DIE is the second case.
// Nothing is slowed, raised or set here: it is a reading for the log and no more.
//
// The reading is Silica's (tools/metal/bridge/gpu-brake.h, 55e821a4, GPL-3.0-or-later), changed: no picture, and the
// line has the minute's shares. Every 5 s on a queue of its own; the library is Apple's own and not documented, so it is
// looked up while running and nothing happens without it. tools/macos/tests/gpu-held.sh uses the upper part too.
#include <dlfcn.h>
#include <dispatch/dispatch.h>

enum { GH_EVERY_S = 5, GH_READINGS = 12, GH_NEEDED = 11, GH_NAME = 16 };

// One reading: the part of the time the GPU was busy, and what held its clock for most of that.
struct gh_reading { double busy, held; char by[GH_NAME]; };
// The last minute's readings.
struct gh_minute { struct gh_reading r[GH_READINGS]; unsigned n; };

static void gh_add(struct gh_minute *m, const struct gh_reading *r) { m->r[m->n++ % GH_READINGS] = *r; }

// What held the clock in most of the minute's busy readings, and its mean share of the busy time in them; empty while
// there is no full minute, or no load in it.
static const char *gh_holder(const struct gh_minute *m, double *share)
{
    *share = 0;
    if (m->n < GH_READINGS) return "";
    const char *best = "";
    int most = 0, busy = 0;
    for (int i = 0; i < GH_READINGS; i++) {
        if (m->r[i].busy < 0.6) continue;
        busy++;
        int same = 0;
        double held = 0;
        for (int j = 0; j < GH_READINGS; j++)
            if (m->r[j].busy >= 0.6 && !strcmp(m->r[i].by, m->r[j].by)) same++, held += m->r[j].held;
        if (same > most) most = same, best = m->r[i].by, *share = held / same;
    }
    return busy >= GH_NEEDED ? best : "";
}

// Apple's reader of the chip's counters.
static struct {
    void *subscription;
    CFMutableDictionaryRef channels;
    CFDictionaryRef last;
    CFDictionaryRef (*sample)(void *, CFMutableDictionaryRef, CFTypeRef);
    CFDictionaryRef (*delta)(CFDictionaryRef, CFDictionaryRef, CFTypeRef);
    CFStringRef (*channel)(CFDictionaryRef), (*state)(CFDictionaryRef, int32_t);
    int32_t (*states)(CFDictionaryRef);
    int64_t (*residency)(CFDictionaryRef, int32_t);
} gh;

static int gh_open(void)
{
    void *lib = dlopen("/usr/lib/libIOReport.dylib", RTLD_LAZY);
    if (!lib) return 0;
    CFDictionaryRef (*group)(CFStringRef, CFStringRef, uint64_t, uint64_t, uint64_t) = dlsym(lib, "IOReportCopyChannelsInGroup");
    void *(*subscribe)(void *, CFMutableDictionaryRef, CFMutableDictionaryRef *, uint64_t, CFTypeRef) = dlsym(lib, "IOReportCreateSubscription");
    gh.sample = dlsym(lib, "IOReportCreateSamples");
    gh.delta = dlsym(lib, "IOReportCreateSamplesDelta");
    gh.channel = dlsym(lib, "IOReportChannelGetChannelName");
    gh.state = dlsym(lib, "IOReportStateGetNameForIndex");
    gh.states = dlsym(lib, "IOReportStateGetCount");
    gh.residency = dlsym(lib, "IOReportStateGetResidency");
    if (!group || !subscribe || !gh.sample || !gh.delta || !gh.channel || !gh.state || !gh.states || !gh.residency) return 0;
    CFDictionaryRef found = group(CFSTR("GPU Stats"), NULL, 0, 0, 0);
    if (!found) return 0;
    NSMutableDictionary *want = CFBridgingRelease(CFDictionaryCreateMutableCopy(NULL, 0, found));
    CFRelease(found);
    NSMutableArray *keep = [NSMutableArray array];
    for (id c in want[@"IOReportChannels"])
        if ([(__bridge NSString *)gh.channel((__bridge CFDictionaryRef)c) isEqual:@"PWRCTRL"]) [keep addObject:c];
    if (!keep.count) return 0;
    want[@"IOReportChannels"] = keep;
    gh.subscription = subscribe(NULL, (__bridge CFMutableDictionaryRef)want, &gh.channels, 0, NULL);
    if (gh.subscription) gh.last = gh.sample(gh.subscription, gh.channels, NULL);
    return gh.last != NULL;
}

// What happened since the last call. 0: nothing to be read.
static int gh_read(struct gh_reading *out)
{
    CFDictionaryRef now = gh.sample(gh.subscription, gh.channels, NULL);
    if (!now) return 0;
    NSDictionary *d = CFBridgingRelease(gh.delta(gh.last, now, NULL));
    CFRelease(gh.last);
    gh.last = now;
    *out = (struct gh_reading){ 0 };
    int64_t all = 0, off = 0, most = 0;
    for (id o in d[@"IOReportChannels"]) {
        CFDictionaryRef c = (__bridge CFDictionaryRef)o;
        for (int32_t i = 0, n = gh.states(c); i < n; i++) {
            int64_t t = gh.residency(c, i);
            NSString *name = (__bridge NSString *)gh.state(c, i);
            all += t;
            if ([name hasPrefix:@"IDLE"] || [name isEqual:@"STANDBY"]) { off += t; continue; }
            if (t > most) most = t, strlcpy(out->by, name.UTF8String ?: "?", GH_NAME);
        }
    }
    if (all <= 0) return 0;
    out->busy = (double)(all - off) / (double)all;
    out->held = all > off ? (double)most / (double)(all - off) : 0;
    return 1;
}

#ifndef GPU_HELD_TEST
// Called at every present, on the presenting thread; only the first call does anything.
static void gh_start(void)
{
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        const char *e = getenv("WINMAC_GPU_HELD");
        if (e && !strcmp(e, "0")) return;
        dispatch_queue_t queue = dispatch_queue_create("winmac.gpu-held", dispatch_queue_attr_make_with_qos_class(DISPATCH_QUEUE_SERIAL, QOS_CLASS_UTILITY, 0));
        static dispatch_source_t timer;
        timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, queue);
        dispatch_source_set_timer(timer, dispatch_time(DISPATCH_TIME_NOW, 0), GH_EVERY_S * NSEC_PER_SEC, NSEC_PER_SEC / 2);
        dispatch_source_set_event_handler(timer, ^{
            static int opened;
            static struct gh_minute minute;
            static char said[GH_NAME];
            @autoreleasepool {
                if (!opened) {
                    if (gh_open()) { opened = 1; return; }
                    fprintf(stderr, "winmac_metal: what holds the GPU's clock cannot be read here (WINMAC_GPU_HELD)\n");
                    dispatch_source_cancel(timer);
                    return;
                }
                struct gh_reading r;
                if (!gh_read(&r)) return;
                gh_add(&minute, &r);
                double share;
                const char *by = gh_holder(&minute, &share);
                if (!*by || !strcmp(by, said)) return;
                strlcpy(said, by, sizeof said);
                fprintf(stderr, "winmac_metal: the GPU's clock was held by %s for %.0f %% of the last minute's work (WINMAC_GPU_HELD)%s\n", by, share * 100,
                        strcmp(by, "FAST_DIE") ? "" : ": the GPU gives way to the heat of the processor's fast cores; a restart of the Mac was seen to change that");
            }
        });
        dispatch_resume(timer);
    });
}
#endif
