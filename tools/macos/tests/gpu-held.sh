#!/bin/sh
# What holds the GPU's clock (tools/metal/bridge/gpu-held.h): the minute's verdict on made-up readings, and that the
# reading itself works on this Mac, as the x86-64 program the bridge is under Rosetta and as an arm64 one. No window, no load.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
dir=$(mktemp -d "${TMPDIR:-/tmp}/gpu-held.XXXXXX")
trap 'rm -r "$dir"' EXIT
cat > "$dir/t.m" <<'M'
#import <Foundation/Foundation.h>
#define GPU_HELD_TEST
#include "gpu-held.h"
#include <assert.h>
#include <unistd.h>
#include <time.h>
static void fill(struct gh_minute *m, const char *by, double busy, int n)
{
    struct gh_reading r = { busy, 0.8, "" };
    strlcpy(r.by, by, GH_NAME);
    for (int i = 0; i < n; i++) gh_add(m, &r);
}
int main(void)
{
    double share;
    struct gh_minute m = { 0 };
    fill(&m, "FAST_DIE", 0.9, 11);
    assert(!*gh_holder(&m, &share)); // no full minute yet
    fill(&m, "FAST_DIE", 0.9, 1);
    assert(!strcmp(gh_holder(&m, &share), "FAST_DIE") && share > 0.79 && share < 0.81);
    fill(&m, "PERF", 0.9, 5);
    assert(!strcmp(gh_holder(&m, &share), "FAST_DIE"));
    fill(&m, "PERF", 0.9, 5);
    assert(!strcmp(gh_holder(&m, &share), "PERF"));
    fill(&m, "PERF", 0.1, 2);
    assert(!*gh_holder(&m, &share)); // a menu, not a load
    @autoreleasepool {
        if (!gh_open()) { puts("SKIPPED the reading: this Mac does not give it"); return 0; }
        u_int64_t t = 0;
        struct gh_reading r;
        for (int i = 0; i < 20; i++) {
            usleep(20000);
            u_int64_t a = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
            @autoreleasepool { if (gh_read(&r)) assert(r.busy >= 0 && r.busy <= 1 && r.held >= 0 && r.held <= 1); }
            t += clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - a;
        }
        printf("read: busy %.2f, held by \"%s\" for %.2f; %.2f ms a reading\n", r.busy, r.by, r.held, (double)t / 20e6);
    }
    puts("ok");
    return 0;
}
M
for arch in x86_64 arm64; do
    xcrun clang -arch "$arch" -fobjc-arc -Wall -Werror -I "$root/tools/metal/bridge" "$dir/t.m" -framework Foundation -o "$dir/t"
    "$dir/t"
done
