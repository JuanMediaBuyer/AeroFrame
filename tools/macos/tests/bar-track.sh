#!/bin/sh
# WINMAC_METAL_BARRIER_TRACK on this Mac's GPU, through the bridge's own submissions: each hazard (read after write, write
# after read, write after write, an indirect dispatch's arguments, across encoders, copies and render passes, across submissions) with the
# recorder's barrier in place comes out right, with the title's own when not tracked, and the same streams without the
# barrier they need go wrong (or the test could not tell).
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
static struct { u64 a, b; uint32_t mul, add, spin, pad; } args[4096]; static int na;
static NSString *src = @"#include <metal_stdlib>\nusing namespace metal; struct A { device uint *a; device uint *b; uint mul, add, spin, pad; };\n"
  // b[i] = a[i] * mul + add, after a while: a hazard shows.
  "kernel void run(constant A &c [[buffer(2)]], uint i [[thread_position_in_grid]]) { uint x = i; for (uint k = 0; k < c.spin; k++) x = x * 1664525u + 1013904223u; uint v = c.a[i]; c.b[i] = v * c.mul + c.add + (x == 0xffffffffu && c.spin == 0xffffffffu ? 1 : 0); }\n"
  "kernel void run2(constant A &c [[buffer(2)]], uint i [[thread_position_in_grid]]) { uint x = i; for (uint k = 0; k < c.spin; k++) x = x * 1664525u + 1013904223u; uint v = c.a[i]; c.b[i] = v * c.mul + c.add + (x == 0xffffffffu && c.spin == 0xffffffffu ? 1 : 0); }\n";
enum { N = 1 << 18, LAZY = 0x1ff | 1 << 9, NEED = 1 | 16 | 1 << 8 | 1 << 10, DISTRUST = 1 | 16 | 1 << 8 | 1 << 11 };
static u64 pipe_[2]; static struct new_buffer_args B[4], I;
static void bar(u64 f) { s[n++] = 2 | 2 << 16; s[n++] = f; }
static void *arg(int from, int to, uint32_t mul, uint32_t add, uint32_t spin) { args[na].a = B[from].gpu; args[na].b = B[to].gpu; args[na].mul = mul; args[na].add = add; args[na].spin = spin; return &args[na++]; }
static void run(int p, int from, int to, uint32_t mul, uint32_t add, uint32_t spin) {
    void *a = arg(from, to, mul, add, spin);
    s[n++] = 1 | 12 << 16; s[n++] = pipe_[p]; s[n++] = 0; s[n++] = 0; s[n++] = (u64)a; s[n++] = 32; s[n++] = N / 64; s[n++] = 1; s[n++] = 1; s[n++] = 64; s[n++] = 1; s[n++] = 1; }
static void indirect(int p, int from, int to, uint32_t mul, uint32_t add) {
    void *a = arg(from, to, mul, add, 0); u64 o[17] = { 0, 2, I.handle, 0, 12, 1, 0, 0, 0xffff, pipe_[p], 0, 0, (u64)a, 32, 64, 1, 1 };
    o[0] = 0; s[n++] = 21 | 17 << 16; memcpy(s + n, o + 1, 16 * 8); n += 16; }
static void copy(u64 from, u64 to, u64 len) { s[n++] = 3 | 6 << 16; s[n++] = from; s[n++] = 0; s[n++] = to; s[n++] = 0; s[n++] = len; }
static u64 target;
static void pass(void) { s[n] = 5 | 53 << 16; memset(s + n + 1, 0, 52 * 8); s[n + 1] = target; s[n + 3] = 1; s[n + 49] = s[n + 50] = 16; s[n + 51] = s[n + 52] = 1; n += 53; s[n++] = 6 | 1 << 16; }
static u64 go(void) { struct submit_args a = { .stream = (u64)s, .words = n }; if (calls[7](&a) || !a.ok) { printf("submit refused at %llu\n", a.bad); exit(8); } n = 0; return a.serial; }
static void wait_(u64 serial) { struct wait_args w = { .serial = serial, .timeout_ms = 8000 }; calls[8](&w); for (int i = 0; i < 4000 && atomic_load(&comp) < serial; i++) usleep(250); na = 0; }
static int wrong(int b, uint32_t want) { uint32_t *p = (void *)B[b].cpu; int bad = 0; for (int i = 0; i < N; i++) bad += p[i] != want; return bad; }
static void fill(void) { for (int b = 0; b < 4; b++) for (int i = 0; i < N; i++) ((uint32_t *)B[b].cpu)[i] = 10 * (b + 1); }
int main(int c, char **v) { @autoreleasepool {
    void *lib = dlopen(v[1], RTLD_NOW); if (!lib) { puts(dlerror()); return 3; } calls = dlsym(lib, "__wine_unix_call_funcs");
    static struct init_args ia; ia.abi = ABI; ia.completion = (u64)&comp; ia.errors = (u64)&errs; ia.gpu_ns = (u64)&ns; if (calls[0](&ia) || !ia.ok) { puts(ia.err); return 5; }
    id<MTLDevice> d = MTLCreateSystemDefaultDevice(); NSError *e; id<MTLLibrary> l = [d newLibraryWithSource:src options:nil error:&e]; if (!l) { NSLog(@"%@", e); return 4; }
    pipe_[0] = (u64)CFBridgingRetain([d newComputePipelineStateWithFunction:[l newFunctionWithName:@"run"] error:&e]); pipe_[1] = (u64)CFBridgingRetain([d newComputePipelineStateWithFunction:[l newFunctionWithName:@"run2"] error:&e]);
    for (int b = 0; b < 4; b++) { B[b].len = N * 4; if (calls[16](&B[b]) || !B[b].ok) return 6; } I.len = 65536; calls[16](&I);
    struct texture_args tex = { .type = 2, .format = 70, .width = 16, .height = 16, .depth = 1, .layers = 1, .levels = 1, .samples = 1, .usage = 7, .storage = 2 }; if (calls[9](&tex) || !tex.ok) return 7; target = tex.handle;
    int tracked = getenv("WINMAC_METAL_BARRIER_TRACK") != NULL, need = c > 2 ? atoi(v[2]) : 1, bad = 0, seen = 0; const uint32_t slow = 3000;
    const char *names[] = { "read after write", "write after read", "write after write", "indirect arguments", "across a copy's encoder", "across submissions", "after a change since recording", "independent ones", "across a render pass" };
    for (int t = 0; t < 9; t++) { int off = 0; for (int round = 0; round < 12; round++) { fill(); u64 z = 0; uint32_t *ip = (void *)I.cpu; ip[0] = ip[1] = ip[2] = 1; int w = 0;
        #define ORDER() do { bar(LAZY); if (need) bar(NEED); } while (0)
        switch (t) {
        case 0: run(0, 0, 1, 3, 1, slow); ORDER(); run(1, 1, 2, 2, 5, 0); z = go(); wait_(z); w = wrong(2, 67); break;                       // 10 -> 31 -> 67
        case 1: run(0, 0, 1, 3, 1, slow); ORDER(); run(1, 2, 0, 1, 7, 0); z = go(); wait_(z); w = wrong(1, 31) + wrong(0, 37); break;       // reads b0 before b0 is written
        case 2: run(0, 0, 1, 3, 1, slow); ORDER(); run(1, 2, 1, 1, 7, 0); z = go(); wait_(z); w = wrong(1, 37); break;
        case 3: { for (int i = 0; i < N; i++) ((uint32_t *)B[3].cpu)[i] = i == 0 ? N / 64 : 1; ip[0] = 0; args[na].a = B[3].gpu; args[na].b = I.gpu; args[na].mul = 1; args[na].add = 0; args[na].spin = slow * 20;
            void *a = &args[na++]; s[n++] = 1 | 12 << 16; s[n++] = pipe_[0]; s[n++] = 0; s[n++] = 0; s[n++] = (u64)a; s[n++] = 32; s[n++] = 1; s[n++] = 1; s[n++] = 1; s[n++] = 64; s[n++] = 1; s[n++] = 1;
            ORDER(); indirect(1, 0, 2, 4, 2); z = go(); wait_(z); w = wrong(2, 42); break; }
        case 4: run(0, 0, 1, 3, 1, slow); bar(LAZY); copy(B[1].handle, B[2].handle, N * 4); bar(LAZY); run(1, 2, 3, 1, 1, 0); z = go(); wait_(z); w = wrong(3, 32); break; // needs none of the recorder's
        case 5: run(0, 0, 1, 3, 1, slow); bar(LAZY); go(); if (need) bar(NEED); run(1, 1, 2, 2, 5, 0); z = go(); wait_(z); w = wrong(2, 67); break;
        case 6: bar(DISTRUST); run(0, 0, 1, 3, 1, slow); bar(LAZY); run(1, 1, 2, 2, 5, slow); bar(LAZY); run(0, 2, 3, 1, 1, 0); z = go(); wait_(z); w = wrong(3, 68); break;
        case 7: run(0, 0, 1, 3, 1, slow); bar(LAZY); run(1, 0, 2, 2, 5, slow); bar(LAZY); run(0, 0, 3, 1, 1, slow); z = go(); wait_(z); w = wrong(1, 31) + wrong(2, 25) + wrong(3, 11); break;
        case 8: run(0, 0, 1, 3, 1, slow); bar(LAZY); pass(); bar(LAZY); run(1, 1, 2, 2, 5, 0); bar(LAZY); run(0, 3, 0, 1, 7, 0); z = go(); wait_(z); w = wrong(1, 31) + wrong(2, 67) + wrong(0, 47); break; // needs none of the recorder's
        } off += w != 0; }
        printf("  %-32s %s in %d of 12\n", names[t], off ? "wrong" : "right", off ? off : 12); bad += off != 0; if (off && t < 4) seen++; }
    // How long 24 dispatches that share nothing take, with the title's barrier before each.
    double best = 1e9; for (int r = 0; r < 20; r++) { fill(); u64 before = atomic_load(&ns); for (int k = 0; k < 24; k++) { if (k) bar(LAZY); args[na].a = B[0].gpu; args[na].b = B[1].gpu + 4096 * 4 * k; args[na].mul = 1; args[na].add = k; args[na].spin = 300; void *a = &args[na++]; s[n++] = 1 | 12 << 16; s[n++] = pipe_[k & 1]; s[n++] = 0; s[n++] = 0; s[n++] = (u64)a; s[n++] = 32; s[n++] = 16; s[n++] = 1; s[n++] = 1; s[n++] = 64; s[n++] = 1; s[n++] = 1; } wait_(go()); usleep(300); double ms = (atomic_load(&ns) - before) / 1e6; if (ms > 0 && ms < best) best = ms; }
    printf("  24 small dispatches that share nothing: %.3f ms of GPU time\n", best);
    if (atomic_load(&errs)) { printf("GPU errors\n"); return 9; }
    if (need) return bad != 0; return seen >= 2 ? 0 : 7; } }
OBJC
run() { echo "$1:"; shift; env WINMAC_METAL4_CMD=1 WINMAC_METAL_SERIAL_COMPUTE=direct WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=1 "$@" 2>"$tmp/err" || { r=$?; tail -5 "$tmp/err"; echo "FAILED ($r)"; exit 1; }; grep -q "Metal 4 command path active" "$tmp/err" || { echo "not on Metal 4"; exit 1; }; }
run "not tracked: the title's barriers, the recorder's passed over" "$tmp/t" "$bridge" 1
run "tracked" env WINMAC_METAL_BARRIER_TRACK=1 "$tmp/t" "$bridge" 1
run "tracked, the recorder's left out: the hazards must show" env WINMAC_METAL_BARRIER_TRACK=1 "$tmp/t" "$bridge" 0
echo "Metal 3 path:"; env WINMAC_METAL_BARRIER_TRACK=1 WINMAC_METAL4_CMD=0 WINMAC_METAL_SERIAL_COMPUTE=direct WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=1 "$tmp/t" "$bridge" 1 2>/dev/null
echo "bar-track: ok"
