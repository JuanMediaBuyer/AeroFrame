#!/bin/sh
# tools/metal/bridge/stall-watch.h: a gap between two commits is told once, with the thread that ran
# in it; none is told while commits come; and what a look costs with many threads.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/winmac-stall.XXXXXX")
trap 'rm -rf "$work"' EXIT
for arch in arm64 x86_64; do
/usr/bin/clang -arch $arch -O2 -fobjc-arc -framework Foundation -framework QuartzCore -iquote "$root/tools/metal/bridge" \
    -x objective-c - -o "$work/check" <<'OBJC'
#import <Foundation/Foundation.h>
#import <QuartzCore/QuartzCore.h>
#include <assert.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <unistd.h>
typedef uint64_t u64;
static _Atomic u64 cb_last_commit_ns;
static double tl_now(void) { return CACurrentMediaTime(); }
static u64 now_ns(void) { return (u64)(tl_now() * 1e9); }
#include "stall-watch.h"
static _Atomic int spin, quit;
static void *spinner(void *p) { (void)p; pthread_setname_np("spinner"); while (!atomic_load(&quit)) if (atomic_load(&spin)) { for (volatile int i = 0; i < 100000; i++) {} } else usleep(1000); return NULL; }
static void *sleeper(void *p) { (void)p; while (!atomic_load(&quit)) usleep(20000); return NULL; }
static void commits(int n) { while (n--) { atomic_store(&cb_last_commit_ns, now_ns()); usleep(10000); } }
int main(int argc, char **argv)
{
    (void)argc;
    pthread_t th;
    pthread_create(&th, NULL, spinner, NULL);
    for (int i = 0; i < 200; i++) pthread_create(&th, NULL, sleeper, NULL);
    setenv("WINMAC_METAL_STALL_WATCH", "250", 1);
    stall_watch();
    commits(80);
    fprintf(stderr, "steady over\n");
    atomic_store(&spin, 1);
    int f = open(argv[1], O_RDONLY);
    fcntl(f, F_NOCACHE, 1);
    usleep(350000);
    static char bytes[8 << 20];
    assert(read(f, bytes, sizeof bytes) == (ssize_t)sizeof bytes);
    usleep(400000);
    atomic_store(&spin, 0);
    commits(30);
    static struct stall_mark m;
    double t = tl_now();
    for (int i = 0; i < 50; i++) stall_take(&m);
    fprintf(stderr, "a look at %d threads: %.2f ms\n", m.n, (tl_now() - t) * 1e3 / 50);
    assert(m.n >= 200);
    atomic_store(&quit, 1);
    return 0;
}
OBJC
dd if=/dev/urandom of="$work/data" bs=1m count=8 2>/dev/null
"$work/check" "$work/data" 2> "$work/log"
cat "$work/log"
[ "$(grep -c 'nothing was committed' "$work/log")" = 1 ]
sed -n '/steady over/,$p' "$work/log" | grep -q 'nothing was committed for [78][0-9][0-9] ms.* MiB read.*CPU: spinner('
done
echo "stall watch checks passed"
