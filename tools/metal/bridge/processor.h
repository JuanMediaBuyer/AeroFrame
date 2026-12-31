// WINMAC_PROCESSOR_LINE (on unless 0): once a minute the log says what the processor did for the game.
//
// "Cores in use" alone does not tell more work from slower work. On 30 December two sessions took 0.7 to 1.8 cores more than
// four before them at a like scene, and nothing in their logs could say which it was or whose. So here: the cores in use and the share of that
// time spent on the fast cores, the clock of both kinds, instructions a picture (the same work is the same number, however hot the
// Mac), and the threads that took most. One reading a minute on a queue of the lowest rank but one, 0.2 to 0.5 ms for 140 threads
// (tools/macos/tests/processor.sh); nothing is slowed, raised or set. Original Mac work.
#pragma once
#include <dispatch/dispatch.h>
#include <libproc.h>
#include <mach/mach.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <time.h>
#include <unistd.h>

enum { PR_THREADS = 1024, PR_TOLD = 8, PR_NAME = 28 };
struct pr_thread { uint64_t id, us; mach_port_t port; };
struct pr_reading { struct rusage_info_v6 r; double at; unsigned long pictures; int threads; struct pr_thread t[PR_THREADS]; };

static _Atomic unsigned long pr_pictures;

static int pr_by_id(const void *a, const void *b)
{
    const uint64_t x = ((const struct pr_thread *)a)->id, y = ((const struct pr_thread *)b)->id;
    return (x > y) - (x < y);
}
static int pr_by_time(const void *a, const void *b)
{
    const uint64_t x = ((const struct pr_thread *)a)->us, y = ((const struct pr_thread *)b)->us;
    return (x < y) - (x > y);
}

// 0: not to be read here. The threads' ports stay ours until pr_drop.
static int pr_read(struct pr_reading *now)
{
    thread_act_array_t list;
    mach_msg_type_number_t n = 0;
    memset(&now->r, 0, sizeof now->r);
    if (proc_pid_rusage(getpid(), RUSAGE_INFO_V6, (rusage_info_t *)&now->r)) return 0;
    if (task_threads(mach_task_self(), &list, &n) != KERN_SUCCESS) return 0;
    now->at = (double)clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 1e9;
    now->pictures = atomic_load(&pr_pictures);
    now->threads = 0;
    for (mach_msg_type_number_t i = 0; i < n; i++) {
        thread_basic_info_data_t b;
        thread_identifier_info_data_t d;
        mach_msg_type_number_t nb = THREAD_BASIC_INFO_COUNT, nd = THREAD_IDENTIFIER_INFO_COUNT;
        if (now->threads < PR_THREADS && thread_info(list[i], THREAD_BASIC_INFO, (thread_info_t)&b, &nb) == KERN_SUCCESS
            && thread_info(list[i], THREAD_IDENTIFIER_INFO, (thread_info_t)&d, &nd) == KERN_SUCCESS)
            now->t[now->threads++] = (struct pr_thread){ d.thread_id,
                (uint64_t)(b.user_time.seconds + b.system_time.seconds) * 1000000 + (uint64_t)(b.user_time.microseconds + b.system_time.microseconds), list[i] };
        else mach_port_deallocate(mach_task_self(), list[i]);
    }
    vm_deallocate(mach_task_self(), (vm_address_t)list, n * sizeof *list);
    qsort(now->t, (size_t)now->threads, sizeof *now->t, pr_by_id);
    return 1;
}
static void pr_drop(struct pr_reading *r)
{
    for (int i = 0; i < r->threads; i++) {
        if (r->t[i].port) mach_port_deallocate(mach_task_self(), r->t[i].port);
        r->t[i].port = 0;
    }
}

// The line for what lies between two readings, of `now` its ports still ours. 0: nothing to tell. Changes `now`'s order in `took`, a copy.
static int pr_line(const struct pr_reading *was, const struct pr_reading *now, struct pr_thread *took, char *out, size_t room)
{
    const double s = now->at - was->at, tick = 125.0 / 3;      // the kernel's 24 MHz, which Rosetta's timebase does not tell
    const double all = (double)(now->r.ri_user_time + now->r.ri_system_time - was->r.ri_user_time - was->r.ri_system_time) * tick / 1e9;
    const double fast = (double)(now->r.ri_user_ptime + now->r.ri_system_ptime - was->r.ri_user_ptime - was->r.ri_system_ptime) * tick / 1e9;
    const double cycles = (double)(now->r.ri_cycles - was->r.ri_cycles), quick = (double)(now->r.ri_pcycles - was->r.ri_pcycles);
    const double work = (double)(now->r.ri_instructions - was->r.ri_instructions);
    const unsigned long pictures = now->pictures - was->pictures;
    if (s <= 0 || all <= 0 || !pictures) return 0;
    const double slow = all - fast;
    int n = snprintf(out, room, "processor: %.2f cores, %.0f %% of it on the fast ones at %.2f GHz, the others at %.2f; %.0f million instructions a picture, %.2f a cycle, %.0f ms a picture; most by",
                     all / s, 100 * fast / all, fast > 0 ? quick / fast / 1e9 : 0, slow > 0.001 ? (cycles - quick) / slow / 1e9 : 0,
                     work / 1e6 / (double)pictures, cycles > 0 ? work / cycles : 0, 1000 * all / (double)pictures);
    int k = 0;
    for (int i = 0, j = 0; i < now->threads; i++) {
        while (j < was->threads && was->t[j].id < now->t[i].id) j++;
        const uint64_t before = j < was->threads && was->t[j].id == now->t[i].id ? was->t[j].us : 0;
        took[k] = now->t[i];
        took[k++].us = now->t[i].us > before ? now->t[i].us - before : 0;
    }
    qsort(took, (size_t)k, sizeof *took, pr_by_time);
    for (int i = 0; i < k && i < PR_TOLD && n > 0 && (size_t)n < room; i++) {
        thread_extended_info_data_t e;
        mach_msg_type_number_t ne = THREAD_EXTENDED_INFO_COUNT;
        memset(&e, 0, sizeof e);
        if (thread_info(took[i].port, THREAD_EXTENDED_INFO, (thread_info_t)&e, &ne) != KERN_SUCCESS) e.pth_name[0] = 0;
        n += snprintf(out + n, room - (size_t)n, "%s %.*s#%llx(%d) %.2f", i ? "," : "", PR_NAME, e.pth_name, (unsigned long long)took[i].id, e.pth_curpri, (double)took[i].us / 1e6 / s);
    }
    return n > 0;
}

// At every present; only the first one does more than count.
static void pr_start(void)
{
    static dispatch_once_t once;
    atomic_fetch_add_explicit(&pr_pictures, 1, memory_order_relaxed);
    dispatch_once(&once, ^{
        const char *e = getenv("WINMAC_PROCESSOR_LINE");
        if (e && !strcmp(e, "0")) return;
        dispatch_queue_t queue = dispatch_queue_create("winmac.processor", dispatch_queue_attr_make_with_qos_class(DISPATCH_QUEUE_SERIAL, QOS_CLASS_UTILITY, 0));
        static dispatch_source_t timer;
        timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, queue);
        dispatch_source_set_timer(timer, dispatch_time(DISPATCH_TIME_NOW, 0), 60 * NSEC_PER_SEC, 5 * NSEC_PER_SEC);
        dispatch_source_set_event_handler(timer, ^{
            static struct pr_reading two[2];
            static struct pr_thread took[PR_THREADS];
            static int turn, has;
            static char line[1024];
            struct pr_reading *now = &two[turn], *was = &two[!turn];
            if (!pr_read(now)) { dispatch_source_cancel(timer); return; }
            if (has && pr_line(was, now, took, line, sizeof line)) fprintf(stderr, "winmac_metal: %s (WINMAC_PROCESSOR_LINE)\n", line);
            pr_drop(now);
            has = 1;
            turn = !turn;
        });
        dispatch_resume(timer);
    });
}
