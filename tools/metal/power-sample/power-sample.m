// What the Mac's heat goes to while the title runs: one line for the GPU and one for the title's threads, every <seconds>.
//
//   power-sample <seconds> <process id or name>        until the parent process ends, that process id is gone, or SIGTERM
//
// `gpu clock 1284 MHz of 1578, busy 97%, 11.2 W; thermal state 2 (serious)`: the mean clock over the GPU's busy time.
// `cpu 9.1 W, 7.8 cores: name(id) 1.31 W 62% P90 ...`: each thread's energy, CPU use and the part of it on the
// performance cores, then its instructions a cycle (`i2.4`) and the part of its time spent inside macOS (`s40`: 40 %). The
// threads that use the most energy come first; names that differ in a trailing number only are also added up (`groups:`).
// `kernel: 31000 switches/s, 95000 Unix calls/s, 4000 Mach calls/s`: how often the whole process slept or lost its core,
// and what it asked of macOS. Threads that wake each other for tiny jobs show there and in `s`, not in a profile, which
// sees them inside the wait.
//
// `i` with the watts tells waiting in a loop from work, for x86-64 code under Rosetta on an M5's performance core (a
// program of each kind): a load and `pause` i9 at 7 W, `lock cmpxchg` i0.2 at 4.7 W, a yield i2.0 at 3.6 W, `rdtsc` and
// `pause` i1.0 at 2.5 W; vector sums i9.8 at 8.9 W, branches i3.8 at 4.2 W, reads that miss every cache i0.0 at 1.0 W.
//
// Everything is read from outside the process, without root and without stopping a thread: IOReport (the counters
// `powermetrics` reads) for the GPU and `proc_pidinfo` for the threads. Both are private interfaces: a call that fails
// leaves its part of the line out.
#import <Foundation/Foundation.h>
#import <IOKit/IOKitLib.h>
#include <libproc.h>
#include <mach/mach_time.h>
#include <sys/sysctl.h>

typedef struct IOReportSubscription *Sub;
extern CFDictionaryRef IOReportCopyChannelsInGroup(CFStringRef, CFStringRef, uint64_t, uint64_t, uint64_t);
extern void IOReportMergeChannels(CFDictionaryRef, CFDictionaryRef, CFTypeRef);
extern Sub IOReportCreateSubscription(void *, CFMutableDictionaryRef, CFMutableDictionaryRef *, uint64_t, CFTypeRef);
extern CFDictionaryRef IOReportCreateSamples(Sub, CFMutableDictionaryRef, CFTypeRef);
extern CFDictionaryRef IOReportCreateSamplesDelta(CFDictionaryRef, CFDictionaryRef, CFTypeRef);
extern CFStringRef IOReportChannelGetChannelName(CFDictionaryRef);
extern CFStringRef IOReportChannelGetUnitLabel(CFDictionaryRef);
extern int64_t IOReportSimpleGetIntegerValue(CFDictionaryRef, int);
extern int IOReportStateGetCount(CFDictionaryRef);
extern CFStringRef IOReportStateGetNameForIndex(CFDictionaryRef, int);
extern int64_t IOReportStateGetResidency(CFDictionaryRef, int);

enum { LIST_THREAD_IDS = 28, THREAD_COUNTS = 34, MOST = 1024, TOLD = 16 };
struct counts { uint16_t levels, r0; uint32_t r1; struct { uint64_t instructions, cycles, user, system, energy_nj; } level[4]; };
struct thread { uint64_t id, ticks, fast_ticks, system, nj, instructions, cycles; char name[MAXTHREADNAMESIZE]; };
struct threads { int n; struct proc_taskinfo task; struct thread t[MOST]; };

static double now(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 1e9; }

static pid_t find(const char *name)
{
    if (*name && !name[strspn(name, "0123456789")]) return kill(atoi(name), 0) == 0 ? atoi(name) : -1;
    static pid_t pids[8192];
    int n = proc_listallpids(pids, sizeof pids);
    for (int i = 0; i < n; i++) {
        char p[PROC_PIDPATHINFO_MAXSIZE] = "", b[256] = "";
        proc_name(pids[i], b, sizeof b);
        if (strstr(b, name)) return pids[i];
        // Wine names the process after the program it runs; the path is the loader's.
        if (proc_pidpath(pids[i], p, sizeof p) > 0 && strstr(p, name)) return pids[i];
    }
    return 0;
}

static void take(pid_t pid, struct threads *out)
{
    static uint64_t ids[MOST];
    out->n = 0;
    if (proc_pidinfo(pid, PROC_PIDTASKINFO, 0, &out->task, sizeof out->task) != (int)sizeof out->task) memset(&out->task, 0, sizeof out->task);
    int got = proc_pidinfo(pid, LIST_THREAD_IDS, 0, ids, sizeof ids);
    for (int i = 0; i < got / 8 && out->n < MOST; i++) {
        struct counts c = { 0 };
        struct proc_threadinfo info;
        if (proc_pidinfo(pid, THREAD_COUNTS, ids[i], &c, sizeof c) <= 0 || !c.levels || c.levels > 4) continue;
        struct thread *t = &out->t[out->n++];
        *t = (struct thread){ .id = ids[i] };
        for (int l = 0; l < c.levels; l++) {
            uint64_t ticks = c.level[l].user + c.level[l].system;
            t->ticks += ticks; t->system += c.level[l].system; t->nj += c.level[l].energy_nj;
            t->instructions += c.level[l].instructions; t->cycles += c.level[l].cycles;
            if (l == 0) t->fast_ticks = ticks;
        }
        if (proc_pidinfo(pid, PROC_PIDTHREADID64INFO, ids[i], &info, sizeof info) == (int)sizeof info) strlcpy(t->name, info.pth_name, sizeof t->name);
        if (!t->name[0]) strlcpy(t->name, "unnamed", sizeof t->name);
        for (char *p = t->name; *p; p++) if (*p == ' ') *p = '_';
    }
}

static int by_energy(const void *a, const void *b)
{
    uint64_t x = ((const struct thread *)a)->nj, y = ((const struct thread *)b)->nj;
    return x < y ? 1 : x > y ? -1 : 0;
}

// Instructions a cycle, `i` in the lines.
static double per_cycle(const struct thread *t) { return t->cycles ? (double)t->instructions / t->cycles : 0; }

// The part of the time inside macOS in percent, `s` in the lines.
static double in_system(const struct thread *t) { return t->ticks ? 100.0 * t->system / t->ticks : 0; }

static void tell_threads(const struct threads *a, const struct threads *b, double span)
{
    static struct threads d, g;
    mach_timebase_info_data_t tb;
    mach_timebase_info(&tb);
    double tick = (double)tb.numer / tb.denom / 1e9, watts = 0, cores = 0;
    d.n = g.n = 0;
    for (int i = 0; i < b->n; i++) {
        struct thread t = b->t[i];
        for (int j = 0; j < a->n; j++) if (a->t[j].id == t.id) {
            t.ticks -= a->t[j].ticks; t.fast_ticks -= a->t[j].fast_ticks; t.system -= a->t[j].system; t.nj -= a->t[j].nj;
            t.instructions -= a->t[j].instructions; t.cycles -= a->t[j].cycles;
            break;
        }
        watts += t.nj / 1e9 / span; cores += t.ticks * tick / span;
        d.t[d.n++] = t;
        size_t e = strlen(t.name);
        while (e && isdigit((unsigned char)t.name[e - 1])) e--;
        while (e > 1 && strchr("-_#", t.name[e - 1])) e--;
        if (e) t.name[e] = 0;
        int k = 0;
        while (k < g.n && strcmp(g.t[k].name, t.name)) k++;
        if (k == g.n) { g.t[g.n++] = (struct thread){ 0 }; strlcpy(g.t[k].name, t.name, sizeof t.name); }
        g.t[k].id++; g.t[k].ticks += t.ticks; g.t[k].fast_ticks += t.fast_ticks; g.t[k].system += t.system; g.t[k].nj += t.nj;
        g.t[k].instructions += t.instructions; g.t[k].cycles += t.cycles;
    }
    qsort(d.t, (size_t)d.n, sizeof d.t[0], by_energy);
    qsort(g.t, (size_t)g.n, sizeof g.t[0], by_energy);
    printf("cpu %.2f W, %.2f cores, %d threads:", watts, cores, d.n);
    for (int i = 0; i < d.n && i < TOLD && d.t[i].nj; i++)
        printf(" %s(%llx) %.2fW %.0f%% P%.0f i%.1f s%.0f", d.t[i].name, d.t[i].id, d.t[i].nj / 1e9 / span, 100 * d.t[i].ticks * tick / span, d.t[i].ticks ? 100.0 * d.t[i].fast_ticks / d.t[i].ticks : 0, per_cycle(&d.t[i]), in_system(&d.t[i]));
    printf("\ngroups:");
    for (int i = 0; i < g.n && i < TOLD && g.t[i].nj; i++)
        printf(" %s(%llu) %.2fW %.0f%% i%.1f s%.0f", g.t[i].name, g.t[i].id, g.t[i].nj / 1e9 / span, 100 * g.t[i].ticks * tick / span, per_cycle(&g.t[i]), in_system(&g.t[i]));
    printf("\n");
    // The counters are 32 bits and wrap: their difference as unsigned is right all the same.
    if (a->task.pti_threadnum && b->task.pti_threadnum)
        printf("kernel: %.0f switches/s, %.0f Unix calls/s, %.0f Mach calls/s\n", (uint32_t)(b->task.pti_csw - a->task.pti_csw) / span,
               (uint32_t)(b->task.pti_syscalls_unix - a->task.pti_syscalls_unix) / span, (uint32_t)(b->task.pti_syscalls_mach - a->task.pti_syscalls_mach) / span);
}

// The GPU's clocks in MHz by performance state, from the driver's table (`voltage-states9` of the power manager); 0: none.
static int gpu_clocks(double *mhz, int most)
{
    io_iterator_t it;
    int n = 0;
    if (IOServiceGetMatchingServices(0, IOServiceMatching("AppleARMIODevice"), &it)) return 0;
    for (io_object_t o; !n && (o = IOIteratorNext(it)); IOObjectRelease(o)) {
        NSData *d = CFBridgingRelease(IORegistryEntryCreateCFProperty(o, CFSTR("voltage-states9"), NULL, 0));
        if (![d isKindOfClass:NSData.class]) continue;
        const uint32_t *w = d.bytes;
        // A first entry of 0 MHz is the GPU off: the states P1, P2 .. follow it.
        for (NSUInteger i = 0; i + 1 < d.length / 4 && n < most; i += 2) if (w[i]) mhz[n++] = w[i] > 100000000 ? w[i] / 1e6 : w[i] / 1e3;
    }
    IOObjectRelease(it);
    return n;
}

static void tell_gpu(NSDictionary *delta, double span, const double *mhz, int clocks)
{
    double watts = 0, busy = 0, all = 0, sum = 0;
    for (id x in delta[@"IOReportChannels"]) {
        CFDictionaryRef r = (__bridge CFDictionaryRef)x;
        NSString *name = (__bridge id)IOReportChannelGetChannelName(r);
        if ([name isEqual:@"GPU Energy"]) {
            NSString *unit = [(__bridge id)IOReportChannelGetUnitLabel(r) stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet];
            watts = IOReportSimpleGetIntegerValue(r, 0) / span * ([unit isEqual:@"mJ"] ? 1e-3 : [unit isEqual:@"uJ"] ? 1e-6 : 1e-9);
        } else if ([name isEqual:@"GPUPH"]) {
            for (int i = 0; i < IOReportStateGetCount(r); i++) {
                NSString *s = (__bridge id)IOReportStateGetNameForIndex(r, i);
                double t = IOReportStateGetResidency(r, i);
                all += t;
                if (![s hasPrefix:@"P"]) continue;
                int state = [s substringFromIndex:1].intValue;
                busy += t; sum += t * (state >= 1 && state <= clocks ? mhz[state - 1] : 0);
            }
        }
    }
    NSProcessInfoThermalState th = NSProcessInfo.processInfo.thermalState;
    printf("gpu clock %.0f MHz of %.0f, busy %.0f%%, %.2f W; thermal state %ld\n", busy ? sum / busy : 0, clocks ? mhz[clocks - 1] : 0,
           all ? 100 * busy / all : 0, watts, (long)th);
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        if (argc < 3 || atof(argv[1]) < 1) { fprintf(stderr, "power-sample <seconds> <process id or name>\n"); return 2; }
        double every = atof(argv[1]), mhz[32];
        int clocks = gpu_clocks(mhz, 32);
        pid_t parent = getppid(), pid = 0;
        setvbuf(stdout, NULL, _IOLBF, 0);
        CFMutableDictionaryRef sub = NULL;
        Sub s = NULL;
        CFDictionaryRef energy = IOReportCopyChannelsInGroup(CFSTR("Energy Model"), NULL, 0, 0, 0);
        CFDictionaryRef states = IOReportCopyChannelsInGroup(CFSTR("GPU Stats"), CFSTR("GPU Performance States"), 0, 0, 0);
        if (energy && states) {
            IOReportMergeChannels(energy, states, NULL);
            s = IOReportCreateSubscription(NULL, CFDictionaryCreateMutableCopy(NULL, 0, energy), &sub, 0, NULL);
        }
        static struct threads a, b;
        if ((pid = find(argv[2])) > 0) take(pid, &a);
        else if (pid < 0) return 1;
        CFDictionaryRef before = s ? IOReportCreateSamples(s, sub, NULL) : NULL;
        double at = now();
        while (getppid() == parent) @autoreleasepool {
            [NSThread sleepForTimeInterval:every];
            double t = now();
            time_t wall = time(NULL);
            struct tm tm;
            gmtime_r(&wall, &tm);
            printf("## %02d:%02d:%02d ", tm.tm_hour, tm.tm_min, tm.tm_sec);
            CFDictionaryRef after = s ? IOReportCreateSamples(s, sub, NULL) : NULL;
            if (before && after) tell_gpu(CFBridgingRelease(IOReportCreateSamplesDelta(before, after, NULL)), t - at, mhz, clocks);
            else printf("gpu unread\n");
            if (before) CFRelease(before);
            before = after;
            if (pid && kill(pid, 0) == 0) {
                take(pid, &b);
                if (a.n && b.n) tell_threads(&a, &b, t - at);
                a = b;
            } else if ((pid = find(argv[2])) > 0) take(pid, &a);
            else if (pid < 0) return 0;
            at = t;
        }
    }
    return 0;
}
