// WINMAC_METAL_STALL_WATCH=<ms> (with a kept log; play-logged.sh sets 250): what the process did while nothing was
// committed to the GPU for that long. The log of a session had eight stalls of 0.4 to 1.0 s in which the title submitted
// nothing, and no line of it said which thread was held or by what. A thread looks every 50 ms at when the last command
// buffer was committed and does nothing else until that is too long ago. Then it takes the CPU time of every thread and
// the process's counters, and again when work comes, and says the difference: a thread that ran all the while is one that
// computed, none that did is a wait, and page-ins, decompression and bytes read say for what. Threads are read, never
// stopped (`thread_info`; WINMAC_PROFILE stops them and can lose one).
#include <mach/mach.h>
#include <mach/thread_info.h>
#include <libproc.h>
#include <sys/resource.h>

enum { STALL_THREADS = 512, STALL_TOLD = 6 };
struct stall_thread { uint64_t id, cpu_us; };
struct stall_mark {
    double at;
    int n;
    struct stall_thread threads[STALL_THREADS];
    uint64_t pageins, faults, decompressed, read, written, cpu_us;
    int running;
};

static uint64_t stall_us(time_value_t t) { return (uint64_t)t.seconds * 1000000ull + (uint64_t)t.microseconds; }

static void stall_take(struct stall_mark *m)
{
    memset(m, 0, sizeof *m);
    m->at = tl_now();
    thread_act_array_t list = NULL;
    mach_msg_type_number_t n = 0;
    if (task_threads(mach_task_self(), &list, &n) == KERN_SUCCESS) {
        for (mach_msg_type_number_t i = 0; i < n; i++) {
            thread_basic_info_data_t basic;
            thread_identifier_info_data_t ident;
            mach_msg_type_number_t bn = THREAD_BASIC_INFO_COUNT, in = THREAD_IDENTIFIER_INFO_COUNT;
            if (m->n < STALL_THREADS && thread_info(list[i], THREAD_BASIC_INFO, (thread_info_t)&basic, &bn) == KERN_SUCCESS
                && thread_info(list[i], THREAD_IDENTIFIER_INFO, (thread_info_t)&ident, &in) == KERN_SUCCESS) {
                m->threads[m->n++] = (struct stall_thread){ ident.thread_id, stall_us(basic.user_time) + stall_us(basic.system_time) };
                m->cpu_us += m->threads[m->n - 1].cpu_us;
                m->running += basic.run_state == TH_STATE_RUNNING;
            }
            mach_port_deallocate(mach_task_self(), list[i]);
        }
        vm_deallocate(mach_task_self(), (vm_address_t)list, n * sizeof *list);
    }
    task_events_info_data_t ev;
    mach_msg_type_number_t en = TASK_EVENTS_INFO_COUNT;
    if (task_info(mach_task_self(), TASK_EVENTS_INFO, (task_info_t)&ev, &en) == KERN_SUCCESS) {
        m->pageins = (uint64_t)(uint32_t)ev.pageins;
        m->faults = (uint64_t)(uint32_t)ev.faults;
    }
    vm_statistics64_data_t vm;
    mach_msg_type_number_t vn = HOST_VM_INFO64_COUNT;
    mach_port_t host = mach_host_self();
    if (host_statistics64(host, HOST_VM_INFO64, (host_info64_t)&vm, &vn) == KERN_SUCCESS) m->decompressed = vm.decompressions;
    mach_port_deallocate(mach_task_self(), host);
    struct rusage_info_v4 ru;
    if (proc_pid_rusage(getpid(), RUSAGE_INFO_V4, (rusage_info_t *)&ru) == 0) { m->read = ru.ri_diskio_bytesread; m->written = ru.ri_diskio_byteswritten; }
}

static void stall_name(uint64_t id, char *name, size_t size)
{
    struct proc_threadinfo info;
    name[0] = 0;
    if (proc_pidinfo(getpid(), PROC_PIDTHREADID64INFO, id, &info, sizeof info) == (int)sizeof info) snprintf(name, size, "%s", info.pth_name);
    if (!name[0]) snprintf(name, size, "unnamed");
}

// The difference of two marks, as one line. `ms`: since the last command buffer, when work came.
static void stall_tell(const struct stall_mark *a, const struct stall_mark *b, double ms, char *line, size_t size)
{
    struct { uint64_t id, us; } top[STALL_TOLD] = { { 0, 0 } };
    int busy = 0;
    double span = fmax(b->at - a->at, 1e-6) * 1e6;
    for (int i = 0; i < b->n; i++) {
        uint64_t before = 0;
        for (int j = 0; j < a->n; j++) if (a->threads[j].id == b->threads[i].id) { before = a->threads[j].cpu_us; break; }
        uint64_t us = b->threads[i].cpu_us > before ? b->threads[i].cpu_us - before : 0;
        busy += (double)us > span * 0.5;
        for (int k = 0; k < STALL_TOLD; k++)
            if (us > top[k].us) {
                memmove(&top[k + 1], &top[k], (STALL_TOLD - 1 - k) * sizeof top[0]);
                top[k].id = b->threads[i].id; top[k].us = us;
                break;
            }
    }
    int at = snprintf(line, size, "winmac_metal: nothing was committed for %.0f ms; in its last %.0f ms: %d of %d threads ran more than half the time, "
                      "%llu page-ins, %llu faults, %.1f MiB decompressed (the Mac), %.1f MiB read, %.1f written; CPU:",
                      ms, span / 1e3, busy, b->n, b->pageins - a->pageins, b->faults - a->faults,
                      (double)(b->decompressed - a->decompressed) * (double)vm_kernel_page_size / 1048576.0,
                      (double)(b->read - a->read) / 1048576.0, (double)(b->written - a->written) / 1048576.0);
    for (int k = 0; k < STALL_TOLD && top[k].us && at > 0 && (size_t)at < size; k++) {
        char name[MAXTHREADNAMESIZE];
        stall_name(top[k].id, name, sizeof name);
        at += snprintf(line + at, size - (size_t)at, " %s(%llx) %.0f%%", name, top[k].id, 100.0 * (double)top[k].us / span);
    }
}

static void *stall_worker(void *arg)
{
    double limit = (double)(intptr_t)arg / 1e3;
    pthread_setname_np("winmac-stalls");
    struct stall_mark *from = malloc(sizeof *from), *to = malloc(sizeof *to);
    if (!from || !to) return NULL;
    for (;;) {
        usleep(50000);
        u64 last = atomic_load(&cb_last_commit_ns);
        if (!last || (double)(now_ns() - last) / 1e9 < limit) continue;
        @autoreleasepool {
            stall_take(from);
            // Until work comes; a pause or a loading screen is told once, after ten seconds.
            u64 now = last;
            for (int i = 0; i < 1000 && now == last; i++) { usleep(10000); now = atomic_load(&cb_last_commit_ns); }
            stall_take(to);
            char line[1400];
            stall_tell(from, to, (double)((now == last ? now_ns() : now) - last) / 1e6, line, sizeof line);
            fprintf(stderr, "%s\n", line);
            while (atomic_load(&cb_last_commit_ns) == last) usleep(50000);
        }
    }
    return NULL;
}

static void stall_watch(void)
{
    const char *e = getenv("WINMAC_METAL_STALL_WATCH");
    int ms = e ? atoi(e) : 0;
    pthread_t th;
    if (ms >= 50 && !pthread_create(&th, NULL, stall_worker, (void *)(intptr_t)ms)) pthread_detach(th);
}
