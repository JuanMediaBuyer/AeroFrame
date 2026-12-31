#!/bin/sh
# The processor's line (tools/metal/bridge/processor.h) with a load that is known: two threads that never rest and one that
# rests half the time, as the x86-64 program the bridge is under Rosetta and as an arm64 one. No window. About 3 seconds.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
dir=$(mktemp -d "${TMPDIR:-/tmp}/processor.XXXXXX")
trap 'rm -r "$dir"' EXIT
cat > "$dir/t.c" <<'M'
#include "processor.h"
#include <assert.h>
#include <pthread.h>
static atomic_int stop;
static void *spin(void *p)
{
    pthread_setname_np(p);
    const int half = !strcmp(p, "half");
    volatile double x = 1;
    while (!atomic_load(&stop)) {
        for (int i = 0; i < 2000; i++) x = x * 1.0000001;
        if (half) {
            static uint64_t from;
            uint64_t now = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
            if (!from) from = now;
            if (now - from > 4000000) { usleep(4000); from = 0; }
        }
    }
    return NULL;
}
static void *rest(void *p) { while (!atomic_load(&stop)) usleep(20000); return p; }
int main(void)
{
    static struct pr_reading a, b;
    static struct pr_thread took[PR_THREADS];
    char line[1024];
    pthread_t t[143];
    pthread_create(&t[0], NULL, spin, "one");
    pthread_create(&t[1], NULL, spin, "two");
    pthread_create(&t[2], NULL, spin, "half");
    for (int i = 3; i < 143; i++) pthread_create(&t[i], NULL, rest, NULL);     // as many as the game has
    assert(pr_read(&a));
    assert(!pr_line(&a, &a, took, line, sizeof line)); // no time between them
    pr_drop(&a);
    usleep(900000);
    atomic_fetch_add(&pr_pictures, 30);
    const uint64_t from = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    assert(pr_read(&b));
    assert(pr_line(&a, &b, took, line, sizeof line));
    const double ms = (double)(clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - from) / 1e6;
    const double s = b.at - a.at, all = (double)(took[0].us + took[1].us + took[2].us) / 1e6 / s;
    pr_drop(&b);
    puts(line);
    double cores = 0;
    assert(sscanf(line, "processor: %lf cores", &cores) == 1);
    // What the kernel says of the process and what its threads add up to are two counts of one thing.
    assert(cores > 0.8 && cores < 3.2 && cores > all - 0.25 && cores < all + 0.25);
    assert(strstr(line, " one#") && strstr(line, " two#") && strstr(line, " half#"));
    double fast = 0, slow = 0;
    assert(sscanf(strstr(line, "ones at "), "ones at %lf GHz, the others at %lf", &fast, &slow) == 2);
    assert((fast == 0 || (fast > 0.5 && fast < 6)) && (slow == 0 || (slow > 0.3 && slow < 6)));
    printf("read in %.2f ms with %d threads\n", ms, b.threads);
    atomic_store(&stop, 1);
    for (int i = 0; i < 143; i++) pthread_join(t[i], NULL);
    return 0;
}
M
for arch in x86_64 arm64; do
    clang -arch "$arch" -O2 -Wall -Wextra -Werror -Wno-unused-function -Wno-unused-variable -I"$root/tools/metal/bridge" "$dir/t.c" -o "$dir/$arch"
    "$dir/$arch" || { echo "FAILED: $arch"; exit 1; }
done
echo "processor: ok"
