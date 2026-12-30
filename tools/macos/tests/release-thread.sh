#!/bin/sh
# WINMAC_METAL_REAP_THREAD without Wine: one thread makes objects, submits GPU work that writes and reads them, and
# hands each frame's done objects to a second thread that releases them while the first goes on submitting; against the
# first releasing them itself. Every frame's bytes are checked, and the bridge's own count of wrapped bytes has to be
# back where it began. Usage: release-thread.sh [folder of a built bridge, e.g. target/metal]
set -eu
ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
[ "$(uname -s)-$(uname -m)" = Darwin-arm64 ] || { echo "release-thread.sh: skipped (Apple silicon only)"; exit 0; }
BRIDGE=${1:-"$ROOT/target/metal"}
[ -f "$BRIDGE/x86_64-unix/winmac_metal.so" ] || { echo "release-thread.sh: skipped (no bridge in $BRIDGE)"; exit 0; }
TMP=$(mktemp -d "${TMPDIR:-/tmp}/release-thread.XXXXXX"); trap 'rm -rf "$TMP"' EXIT
{
    cat <<'C'
#import <Foundation/Foundation.h>
#include <dlfcn.h>
#include <pthread.h>
#include <pthread/qos.h>
#include <stdatomic.h>
#include <sys/mman.h>
#include <time.h>
typedef uint64_t u64;
C
    sed -n '/^#define ABI /p; /^struct init_args /p; /^struct wrap_args /p; /^struct release_args /p; /^struct submit_args /p; /^struct wait_args /p; /^struct texture_args /p; /^struct new_buffer_args /p; /^struct memory_args /p' "$ROOT/tools/macos/metal-bridge.sh"
    cat <<'C'
enum { PAGE = 16384, WRAPS = 240, TEX = 80, BUFS = 80, EACH = WRAPS + TEX + BUFS, LAG = 5, BLOCK = 40, BLOCKS = 24 };
static uint32_t (**calls)(void *);
static u64 now(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }
static void let_go(u64 h) { struct release_args a = { h }; calls[5](&a); }
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t came = PTHREAD_COND_INITIALIZER;
static u64 box[64][EACH]; static unsigned head, tail; static _Atomic u64 released;
static void *releaser(void *x) {
    (void)x; pthread_set_qos_class_self_np(QOS_CLASS_UTILITY, 0); // as the release thread
    for (;;) {
        u64 b[EACH];
        pthread_mutex_lock(&lock); while (head == tail) pthread_cond_wait(&came, &lock);
        memcpy(b, box[head % 64], sizeof b); head++; pthread_mutex_unlock(&lock);
        for (int i = 0; i < EACH; i++) let_go(b[i]);
        atomic_fetch_add(&released, EACH);
    }
    return NULL;
}
static int cmp(const void *a, const void *b) { double x = *(const double *)a - *(const double *)b; return x < 0 ? -1 : x > 0; }
int main(int argc, char **argv) { @autoreleasepool {
    (void)argc; void *lib = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL); if (!lib) { fprintf(stderr, "%s\n", dlerror()); return 3; }
    calls = dlsym(lib, "__wine_unix_call_funcs"); if (!calls) return 4;
    static _Atomic u64 comp, errs, ns; static struct init_args ia; ia.abi = ABI; ia.completion = (u64)&comp; ia.errors = (u64)&errs; ia.gpu_ns = (u64)&ns;
    if (calls[0](&ia) || !ia.ok) { fprintf(stderr, "init: %s\n", ia.err); return 5; }
    struct new_buffer_args out = { .len = PAGE * 4 }; if (calls[16](&out) || !out.ok) return 6;
    uint8_t *mem = mmap(NULL, (size_t)PAGE * WRAPS * (LAG + 2), PROT_READ | PROT_WRITE, MAP_ANON | MAP_PRIVATE, -1, 0);
    pthread_t t; pthread_create(&t, NULL, releaser, NULL);
    static u64 obj[LAG + 2][EACH], serial[LAG + 2]; static double rel[2][BLOCK * BLOCKS], rest[2][BLOCK * BLOCKS]; int n[2] = { 0 };
    u64 made = 0; int bad = 0; long f = 0; struct memory_args m0 = { 0 }, m1 = { 0 };
    static u64 s[WRAPS * 11 + 64];
    for (int b = 0; b < BLOCKS; b++) { int side = (b & 3) == 1 || (b & 3) == 2; // A B B A
        for (int k = 0; k < BLOCK; k++, f++) {
            int slot = f % (LAG + 2), old = (f + 1) % (LAG + 2); u64 t0 = now(); u64 w = 0;
            for (int i = 0; i < WRAPS; i++) { struct wrap_args a = { .va = (u64)(mem + (size_t)PAGE * (slot * WRAPS + i)), .len = PAGE }; if (calls[4](&a) || !a.ok) return 7; obj[slot][i] = a.handle;
                s[w++] = 4ull | 5ull << 16; s[w++] = a.handle; s[w++] = 0; s[w++] = 64; s[w++] = (u64)((f + i) & 255); }
            for (int i = 0; i < TEX; i++) { struct texture_args a = { .type = 2, .format = 70, .width = 64, .height = 64, .depth = 1, .layers = 1, .levels = 1, .samples = 1, .usage = 1, .storage = 2 }; if (calls[9](&a) || !a.ok) return 8; obj[slot][WRAPS + i] = a.handle; }
            for (int i = 0; i < BUFS; i++) { struct new_buffer_args a = { .len = PAGE }; if (calls[16](&a) || !a.ok) return 9; obj[slot][WRAPS + TEX + i] = a.handle; }
            made += EACH; s[w++] = 2ull | 1ull << 16;
            for (int i = 0; i < WRAPS; i++) { s[w++] = 3ull | 6ull << 16; s[w++] = obj[slot][i]; s[w++] = 0; s[w++] = out.handle; s[w++] = (u64)i * 64; s[w++] = 64; }
            struct submit_args sa = { .stream = (u64)s, .words = w }; if (calls[7](&sa) || !sa.ok) return 10; serial[slot] = sa.serial;
            u64 t1 = now();
            struct wait_args wa = { .serial = sa.serial, .timeout_ms = 5000 }; if (calls[8](&wa) || wa.done < sa.serial) return 11;
            for (int i = 0; i < WRAPS; i++) for (int j = 0; j < 64; j++) bad += ((uint8_t *)out.cpu)[i * 64 + j] != (uint8_t)(f + i);
            u64 t2 = now();
            if (f >= LAG + 1) {
                if (side) { pthread_mutex_lock(&lock); while (tail - head >= 64) { pthread_mutex_unlock(&lock); usleep(100); pthread_mutex_lock(&lock); } memcpy(box[tail % 64], obj[old], sizeof box[0]); tail++; pthread_mutex_unlock(&lock); pthread_cond_signal(&came); }
                else { for (int i = 0; i < EACH; i++) let_go(obj[old][i]); atomic_fetch_add(&released, EACH); }
                if (k > 2) { rel[side][n[side]] = (now() - t2) / 1e6; rest[side][n[side]++] = (t1 - t0) / 1e6; }
            }
            // the memory a wrap covered is used again by the next round's: its release has to be over
            while (atomic_load(&released) + (u64)EACH * (LAG + 1) < made) usleep(20);
            if (f == LAG + 2) calls[20](&m0);
        } }
    calls[20](&m1);
    for (int i = 0; i < 2; i++) { qsort(rel[i], n[i], 8, cmp); qsort(rest[i], n[i], 8, cmp);
        printf("%s: %d objects a frame let go in %.3f ms of the submit thread (95 %%: %.3f); making and submitting %.2f ms (95 %%: %.2f)\n", i ? "release thread" : "submit thread ", EACH, rel[i][n[i] / 2], rel[i][n[i] * 95 / 100], rest[i][n[i] / 2], rest[i][n[i] * 95 / 100]); }
    printf("%ld frames, %llu objects, wrong bytes %d, GPU errors %llu, device memory %.1f -> %.1f MiB\n", f, made, bad, atomic_load(&errs), m0.allocated / 1048576.0, m1.allocated / 1048576.0);
    return bad || atomic_load(&errs) || m1.allocated > m0.allocated + (32ull << 20);
} }
C
} > "$TMP/t.m"
/usr/bin/clang -arch x86_64 -fobjc-arc -O2 -Wall -framework Foundation "$TMP/t.m" -o "$TMP/t"
codesign --force --sign - "$TMP/t" 2>/dev/null
for cmd in 1 0; do
    echo "WINMAC_METAL4_CMD=$cmd"
    WINMAC_METAL4_CMD=$cmd perl -e 'alarm 100; exec @ARGV' "$TMP/t" "$BRIDGE/x86_64-unix/winmac_metal.so" 2> "$TMP/err" || { tail -5 "$TMP/err" >&2; exit 1; }
done
