#pragma once
#include <libproc.h>
#include <sys/resource.h>
#include <sys/sysctl.h>
#include <mach/mach.h>

// 31: what this process has had of the machine since it began (WINMAC_METAL_HITCH_MS, crates/winmac-gpu/src/metal/machine.rs):
// the time its threads ran and the time they were ready to run (running included), summed, in ns; page faults, those read
// from the disk, and pages taken out of the memory compressor. Some 10 us. Original Mac work.
// Asked with `ok` 2 (a program that has room for them), also how the whole Mac stands: the bytes its memory compressor takes
// up and the bytes that lie packed in it, pages packed since it started, and swap in use. macOS packs memory long before it
// swaps, so swap alone says that all is well while the compressor is at work.
struct machine_args { u64 ok, cpu_ns, ready_ns, faults, pageins, decompressions; };
struct machine_mac_args { struct machine_args of_process; u64 compressor, packed, compressions, swap; };
static void machine_mac(struct machine_mac_args *a)
{
    a->compressor = a->packed = a->compressions = a->swap = 0;
    vm_statistics64_data_t vm;
    mach_msg_type_number_t n = HOST_VM_INFO64_COUNT;
    static mach_port_t host;
    if (!host) host = mach_host_self();
    if (host_statistics64(host, HOST_VM_INFO64, (host_info64_t)&vm, &n) == KERN_SUCCESS) {
        a->compressor = (u64)vm.compressor_page_count * vm_kernel_page_size;
        a->packed = (u64)vm.total_uncompressed_pages_in_compressor * vm_kernel_page_size;
        a->compressions = vm.compressions;
    }
    struct xsw_usage swap;
    size_t size = sizeof swap;
    if (sysctlbyname("vm.swapusage", &swap, &size, NULL, 0) == 0) a->swap = swap.xsu_used;
}

static NTSTATUS machine(void *p)
{
    struct machine_args *a = p;
    struct rusage_info_v4 r;
    task_events_info_data_t ev;
    task_vm_info_data_t vm;
    mach_msg_type_number_t n = TASK_EVENTS_INFO_COUNT, m = TASK_VM_INFO_COUNT;
    if (a->ok == 2) machine_mac(p);
    a->ok = 0;
    if (proc_pid_rusage(getpid(), RUSAGE_INFO_V4, (rusage_info_t *)&r)) return 0;
    if (task_info(mach_task_self(), TASK_EVENTS_INFO, (task_info_t)&ev, &n)) return 0;
    if (task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&vm, &m)) return 0;
    // The kernel's own ticks, 24 MHz on Apple silicon: under Rosetta mach_timebase_info says 1/1, which is not theirs.
    a->cpu_ns = (r.ri_user_time + r.ri_system_time) * 125 / 3;
    a->ready_ns = r.ri_runnable_time * 125 / 3;
    a->faults = (u64)(uint32_t)ev.faults;
    a->pageins = (u64)(uint32_t)ev.pageins;
    a->decompressions = m >= TASK_VM_INFO_REV4_COUNT ? (u64)(uint32_t)vm.decompressions : 0;
    a->ok = 1;
    return 0;
}
