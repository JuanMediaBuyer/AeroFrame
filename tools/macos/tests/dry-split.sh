#!/bin/sh
# WINMAC_MTL4_DRY_SPLIT on this Mac's GPU, through the bridge's own submissions: a chain of dispatches over compute
# encoders, copies and render passes, each needing the one before it, comes out the same committed in one piece, in pieces
# while the GPU is dry, and in pieces at every boundary; and how long a submission takes from its start to the GPU's end
# when the GPU had nothing to run.
set -eu
here=$(cd "$(dirname "$0")/../../.." && pwd)
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
bridge="${1:-}"
[ -n "$bridge" ] || { sh "$here/tools/macos/metal-bridge.sh" "$tmp/b" none >/dev/null 2>&1; bridge="$tmp/b/x86_64-unix/winmac_metal.so"; }
abi=$(sed -n 's/^#define ABI \([0-9]*\).*/\1/p' "$here/tools/macos/metal-bridge.sh" | head -1)
/usr/bin/clang -arch x86_64 -O2 -fobjc-arc -w -DABI="$abi" -framework Foundation -framework Metal -x objective-c - -o "$tmp/t" <<'OBJC'
#import <Metal/Metal.h>
#include <dlfcn.h>
#include <stdatomic.h>
typedef uint64_t u64;
struct init_args { u64 abi, ok, completion, errors, gpu_ns, max_buffer, working_set, unified, max_samplers, flags, host_flags; char name[64]; char err[128]; char cache[512]; };
struct submit_args { u64 stream, words, ok, serial, bad; }; struct wait_args { u64 serial, timeout_ms, done; };
struct texture_args { u64 type, format, width, height, depth, layers, levels, samples, usage, storage, place, ok, handle, resource_id; };
struct new_buffer_args { u64 len, ok, handle, gpu, cpu; };
static uint32_t (**calls)(void *); static u64 s[1 << 16], n; static _Atomic u64 comp, errs, ns;
static struct { u64 a, b; uint32_t mul, add, spin, pad; } args[8192]; static int na;
static NSString *src = @"#include <metal_stdlib>\nusing namespace metal; struct A { device uint *a; device uint *b; uint mul, add, spin, pad; };\n"
  "kernel void run(constant A &c [[buffer(2)]], uint i [[thread_position_in_grid]]) { uint x = i; for (uint k = 0; k < c.spin; k++) x = x * 1664525u + 1013904223u; uint v = c.a[i]; c.b[i] = v * c.mul + c.add + i + (x == 0xffffffffu && c.spin == 0xffffffffu ? 1 : 0); }\n";
enum { N = 1 << 14, DISPATCHES = 40, STAGES = 24 };
static u64 pipe_, target; static struct new_buffer_args B[2];
static void bar(void) { s[n++] = 2 | 2 << 16; s[n++] = 0x1ff; }
static void run(int from, int to, uint32_t mul, uint32_t add, uint32_t spin, u64 off, u64 groups) {
    args[na].a = B[from].gpu + off; args[na].b = B[to].gpu + off; args[na].mul = mul; args[na].add = add; args[na].spin = spin; void *a = &args[na++];
    s[n++] = 1 | 12 << 16; s[n++] = pipe_; s[n++] = 0; s[n++] = 0; s[n++] = (u64)a; s[n++] = 32; s[n++] = groups; s[n++] = 1; s[n++] = 1; s[n++] = 64; s[n++] = 1; s[n++] = 1; }
static void copy(u64 from, u64 to, u64 len) { s[n++] = 3 | 6 << 16; s[n++] = from; s[n++] = 0; s[n++] = to; s[n++] = 0; s[n++] = len; }
static void pass(void) { s[n] = 5 | 53 << 16; memset(s + n + 1, 0, 52 * 8); s[n + 1] = target; s[n + 3] = 1; s[n + 49] = s[n + 50] = 16; s[n + 51] = s[n + 52] = 1; n += 53; s[n++] = 6 | 1 << 16; }
static double now(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 1e6; }
// One submission: STAGES stages of dispatches with a pass between, every stage reading what the one before wrote.
static void frame(uint32_t *want) {
    int at = 0; na = 0; n = 0;
    for (int g = 0; g < STAGES; g++) {
        run(at, !at, 3, g, 60, 0, N / 64); for (int i = 0; i < N; i++) want[i] = want[i] * 3 + g + i; at = !at; bar();
        if (g % 5 == 4) { copy(B[at].handle, B[!at].handle, N * 4); at = !at; bar(); }
        for (int k = 1; k < DISPATCHES; k++) { args[na].a = B[at].gpu; args[na].b = B[!at].gpu + N * 4 + k * 256; args[na].mul = 1; args[na].add = k; args[na].spin = 200; void *a = &args[na++];
            s[n++] = 1 | 12 << 16; s[n++] = pipe_; s[n++] = 0; s[n++] = 0; s[n++] = (u64)a; s[n++] = 32; s[n++] = 1; s[n++] = 1; s[n++] = 1; s[n++] = 64; s[n++] = 1; s[n++] = 1; }
        bar(); pass(); bar(); }
    if (at) { copy(B[1].handle, B[0].handle, N * 4); bar(); } }
int main(int c, char **v) { @autoreleasepool {
    void *lib = dlopen(v[1], RTLD_NOW); if (!lib) { puts(dlerror()); return 3; } calls = dlsym(lib, "__wine_unix_call_funcs");
    static struct init_args ia; ia.abi = ABI; ia.completion = (u64)&comp; ia.errors = (u64)&errs; ia.gpu_ns = (u64)&ns; if (calls[0](&ia) || !ia.ok) { puts(ia.err); return 5; }
    id<MTLDevice> d = MTLCreateSystemDefaultDevice(); NSError *e; id<MTLLibrary> l = [d newLibraryWithSource:src options:nil error:&e]; if (!l) { NSLog(@"%@", e); return 4; }
    pipe_ = (u64)CFBridgingRetain([d newComputePipelineStateWithFunction:[l newFunctionWithName:@"run"] error:&e]);
    for (int b = 0; b < 2; b++) { B[b].len = N * 4 + 65536; if (calls[16](&B[b]) || !B[b].ok) return 6; }
    struct texture_args tex = { .type = 2, .format = 70, .width = 16, .height = 16, .depth = 1, .layers = 1, .levels = 1, .samples = 1, .usage = 7, .storage = 2 }; if (calls[9](&tex) || !tex.ok) return 7; target = tex.handle;
    static uint32_t want[N]; for (int i = 0; i < N; i++) want[i] = ((uint32_t *)B[0].cpu)[i] = i * 7;
    static double all[400], enc[400]; int bad = 0, frames = c > 2 ? atoi(v[2]) : 200;
    for (int f = 0; f < frames; f++) { frame(want); double t = now(); struct submit_args a = { .stream = (u64)s, .words = n }; if (calls[7](&a) || !a.ok) { printf("submit refused at %llu\n", a.bad); return 8; }
        enc[f] = now() - t; struct wait_args w = { .serial = a.serial, .timeout_ms = 8000 }; calls[8](&w); while (atomic_load(&comp) < a.serial) usleep(20); all[f] = now() - t;
        uint32_t *p = (void *)B[0].cpu; for (int i = 0; i < N; i++) if (p[i] != want[i]) { bad++; break; } }
    int (^by)(const void *, const void *) = ^(const void *x, const void *y) { double p = *(double *)x, q = *(double *)y; return (p > q) - (p < q); };
    qsort_b(all, frames, 8, by); qsort_b(enc, frames, 8, by);
    printf("  %d of %d submissions wrong; encoding %.2f ms, to the GPU's end %.2f ms (medians), %llu GPU errors\n", bad, frames, enc[frames / 2], all[frames / 2], atomic_load(&errs));
    return bad || atomic_load(&errs) ? 9 : 0; } }
OBJC
for m in 0 1 test 0 1; do
    echo "WINMAC_MTL4_DRY_SPLIT=$m:"
    WINMAC_METAL4_CMD=1 WINMAC_METAL_SERIAL_COMPUTE=direct WINMAC_MTL4_DRY_SPLIT=$m "$tmp/t" "$bridge" 2>"$tmp/err" || { r=$?; tail -5 "$tmp/err"; echo "FAILED ($r)"; exit 1; }
    grep -q "Metal 4 command path active" "$tmp/err" || { echo "not on Metal 4"; exit 1; }
done
echo "dry-split: ok"
