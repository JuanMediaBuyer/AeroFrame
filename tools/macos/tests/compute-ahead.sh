#!/bin/sh
# WINMAC_MTL4_COMPUTE_AHEAD on this Mac's GPU, through the bridge's own submissions (tools/metal/bridge/compute-ahead.h): what a slow
# pass's pixels or vertices write is there for the compute work, the copy, the vertices and the pixels that come after it
# with the barriers a title states, switched on or not; a barrier marked where it must not be goes wrong switched on (so the
# compute work did go ahead, and the test can tell), and compute work that needs no pixels takes less time with it.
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
  // b[i] = a[i] * mul + add, after a while.
  "static uint late(uint i, uint n) { uint x = i; for (uint k = 0; k < n; k++) x = x * 1664525u + 1013904223u; return x == 0xffffffffu && n == 0xffffffffu ? 1 : 0; }\n"
  "kernel void run(constant A &c [[buffer(2)]], uint i [[thread_position_in_grid]]) { uint z = late(i, c.spin); c.b[i] = c.a[i] * c.mul + c.add + z; }\n"
  "struct V { float4 p [[position]]; };\n"
  // The vertices write b, all of it; and one of a covers the target.
  "vertex V vs(constant A &c [[buffer(2)]], uint i [[vertex_id]]) { if (c.pad) { uint z = late(i, c.spin); c.b[i] = c.a[i] * c.mul + c.add + z; }\n"
  "  V o; o.p = i < 3 ? float4(i == 1 ? 3 : -1, i == 2 ? 3 : -1, 0.5, 1) : float4(-2, -2, 0, 1); return o; }\n"
  // The pixels write b.
  "fragment float4 fs(V in [[stage_in]], constant A &c [[buffer(2)]]) { uint i = uint(in.p.y) * 512 + uint(in.p.x); uint z = late(i, c.spin); if (c.mul) c.b[i] = c.a[i] * c.mul + c.add + z; return float4(1); }\n";
enum { N = 1 << 18, ALL = 0x1ff, FREE = ALL | 1 << 16 | 1 << 17, DRAWS = ALL | 1 << 16 };
static u64 pipe_, draw_, target; static struct new_buffer_args B[5];
static void bar(u64 f) { s[n++] = 2 | 2 << 16; s[n++] = f; }
static void *arg(int from, int to, uint32_t mul, uint32_t add, uint32_t spin, uint32_t pad) { args[na].a = B[from].gpu; args[na].b = B[to].gpu; args[na].mul = mul; args[na].add = add; args[na].spin = spin; args[na].pad = pad; return &args[na++]; }
static int groups = N / 64;
static void run(int from, int to, uint32_t mul, uint32_t add, uint32_t spin) {
    void *a = arg(from, to, mul, add, spin, 0);
    s[n++] = 1 | 12 << 16; s[n++] = pipe_; s[n++] = 0; s[n++] = 0; s[n++] = (u64)a; s[n++] = 32; s[n++] = groups; s[n++] = 1; s[n++] = 1; s[n++] = 64; s[n++] = 1; s[n++] = 1; }
static void copy(u64 from, u64 to, u64 len) { s[n++] = 3 | 6 << 16; s[n++] = from; s[n++] = 0; s[n++] = to; s[n++] = 0; s[n++] = len; }
static void stage(int which, void *a) { s[n++] = 13 | 6 << 16; s[n++] = which; s[n++] = (u64)a; s[n++] = 32; s[n++] = 0; s[n++] = 0; }
static void pass(void *v, void *f, int vertices) {
    s[n] = 5 | 53 << 16; memset(s + n + 1, 0, 52 * 8); s[n + 1] = target; s[n + 3] = 1; s[n + 49] = s[n + 50] = 512; s[n + 51] = s[n + 52] = 1; n += 53;
    s[n++] = 7 | 3 << 16; s[n++] = draw_; s[n++] = 0; stage(0, v); stage(1, f);
    s[n++] = 14 | 6 << 16; s[n++] = 3; s[n++] = 0; s[n++] = vertices; s[n++] = 1; s[n++] = 0; s[n++] = 6 | 1 << 16; }
// A pass whose pixels write `to`; whose vertices do.
static void pixels(int from, int to, uint32_t mul, uint32_t add, uint32_t spin) { pass(arg(0, 0, 0, 0, 0, 0), arg(from, to, mul, add, spin, 0), 3); }
static void vertices(int from, int to, uint32_t mul, uint32_t add, uint32_t spin) { pass(arg(from, to, mul, add, spin, 1), arg(0, 0, 0, 0, 0, 0), N / 3 * 3); }
static u64 go(void) { struct submit_args a = { .stream = (u64)s, .words = n }; if (calls[7](&a) || !a.ok) { printf("submit refused at %llu\n", a.bad); exit(8); } n = 0; return a.serial; }
static void wait_(u64 serial) { struct wait_args w = { .serial = serial, .timeout_ms = 8000 }; calls[8](&w); for (int i = 0; i < 4000 && atomic_load(&comp) < serial; i++) usleep(250); na = 0; }
static int wrong(int b, uint32_t want) { uint32_t *p = (void *)B[b].cpu; int bad = 0; for (int i = 0; i < N / 3 * 3; i++) bad += p[i] != want; return bad; }
static void fill(void) { for (int b = 0; b < 5; b++) for (int i = 0; i < N; i++) ((uint32_t *)B[b].cpu)[i] = 10 * (b + 1); }
// Something waits for all the pixels first: nothing older is owed.
static void clean(void) { bar(0); run(4, 4, 1, 0, 0); }
int main(int c, char **v) { @autoreleasepool {
    void *lib = dlopen(v[1], RTLD_NOW); if (!lib) { puts(dlerror()); return 3; } calls = dlsym(lib, "__wine_unix_call_funcs"); const int on = atoi(v[2]);
    static struct init_args ia; ia.abi = ABI; ia.completion = (u64)&comp; ia.errors = (u64)&errs; ia.gpu_ns = (u64)&ns; if (calls[0](&ia) || !ia.ok) { puts(ia.err); return 5; }
    id<MTLDevice> d = MTLCreateSystemDefaultDevice(); NSError *e; id<MTLLibrary> l = [d newLibraryWithSource:src options:nil error:&e]; if (!l) { NSLog(@"%@", e); return 4; }
    pipe_ = (u64)CFBridgingRetain([d newComputePipelineStateWithFunction:[l newFunctionWithName:@"run"] error:&e]);
    MTLRenderPipelineDescriptor *rd = [MTLRenderPipelineDescriptor new]; rd.vertexFunction = [l newFunctionWithName:@"vs"]; rd.fragmentFunction = [l newFunctionWithName:@"fs"]; rd.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA8Unorm;
    draw_ = (u64)CFBridgingRetain([d newRenderPipelineStateWithDescriptor:rd error:&e]); if (!draw_ || !pipe_) { NSLog(@"%@", e); return 4; }
    for (int b = 0; b < 5; b++) { B[b].len = N * 4; if (calls[16](&B[b]) || !B[b].ok) return 6; }
    struct texture_args tex = { .type = 2, .format = 70, .width = 512, .height = 512, .depth = 1, .layers = 1, .levels = 1, .samples = 1, .usage = 7, .storage = 2 }; if (calls[9](&tex) || !tex.ok) return 7; target = tex.handle;
    int bad = 0; const uint32_t slow = 4000;
    // Of the last two the marks are wrong on purpose.
    const char *names[] = { "pixels, then compute", "vertices, then compute", "an older pass's pixels, then compute", "pixels, then a copy", "ahead, then compute that needs pixels", "ahead, then pixels after pixels",
        "ahead, then vertices after compute", "ahead, then vertices after pixels", "ahead, then a copy of pixels", "a new command list", "an older pass's pixels, vertices, compute", "pixels, marked free", "pixels to vertices, marked free" };
    for (int t = 0; t < 13; t++) { int off = 0; for (int round = 0; round < 12; round++) { fill(); int w = 0; clean();
        switch (t) {
        case 0: bar(ALL); pixels(0, 1, 3, 1, slow); bar(ALL); run(1, 2, 2, 5, 0); wait_(go()); w = wrong(2, 67); break; // 10 -> 31 -> 67
        case 1: bar(ALL); vertices(0, 1, 3, 1, slow); bar(FREE); run(1, 2, 2, 5, 0); wait_(go()); w = wrong(2, 67); break;
        case 2: bar(ALL); pixels(0, 1, 3, 1, slow); bar(ALL); pixels(0, 3, 1, 1, 0); bar(FREE); run(1, 2, 2, 5, 0); wait_(go()); w = wrong(2, 67) + wrong(3, 11); break;
        case 3: bar(ALL); pixels(0, 1, 3, 1, slow); bar(FREE); copy(B[1].handle, B[2].handle, N * 4); wait_(go()); w = wrong(2, 31); break;
        case 4: bar(ALL); pixels(0, 1, 3, 1, slow); bar(FREE); run(0, 3, 1, 1, 0); bar(ALL); run(1, 2, 2, 5, 0); wait_(go()); w = wrong(2, 67) + wrong(3, 11); break;
        case 5: bar(ALL); pixels(0, 1, 3, 1, slow); bar(FREE); run(0, 3, 1, 1, 0); bar(FREE); pixels(1, 2, 2, 5, 0); wait_(go()); w = wrong(2, 67) + wrong(3, 11); break;
        case 6: bar(ALL); pixels(0, 1, 3, 1, slow); bar(FREE); run(0, 3, 1, 1, slow); bar(FREE); vertices(3, 2, 2, 5, 0); wait_(go()); w = wrong(1, 31) + wrong(2, 27); break;
        case 7: bar(ALL); pixels(0, 1, 3, 1, slow); bar(FREE); run(0, 3, 1, 1, 0); bar(DRAWS); vertices(1, 2, 2, 5, 0); wait_(go()); w = wrong(2, 67) + wrong(3, 11); break;
        case 8: bar(ALL); pixels(0, 1, 3, 1, slow); bar(FREE); run(0, 3, 1, 1, 0); bar(FREE); copy(B[1].handle, B[2].handle, N * 4); wait_(go()); w = wrong(2, 31) + wrong(3, 11); break;
        case 9: bar(ALL); pixels(0, 1, 3, 1, slow); bar(FREE); bar(0); run(1, 2, 2, 5, 0); wait_(go()); w = wrong(2, 67); break;
        // The vertices of the second pass wait for the first's pixels, and the compute work for those vertices: so for the pixels.
        case 10: bar(ALL); pixels(0, 1, 3, 1, slow); bar(DRAWS); pixels(0, 3, 1, 1, 0); bar(FREE); run(1, 2, 2, 5, 0); wait_(go()); w = wrong(2, 67); break;
        case 11: bar(ALL); pixels(0, 1, 3, 1, slow); bar(FREE); run(1, 2, 2, 5, 0); wait_(go()); w = wrong(2, 67); break;
        case 12: bar(ALL); pixels(0, 1, 3, 1, slow); bar(FREE); run(0, 3, 1, 1, 0); bar(FREE); vertices(1, 2, 2, 5, 0); wait_(go()); w = wrong(2, 67); break;
        } off += w != 0; }
        printf("  %-44s %s in %d of 12\n", names[t], off ? "wrong" : "right", off ? off : 12);
        if (t < 11) bad += off != 0; else if (on && !off && (t == 11 || on == 2)) { puts("  the compute work did not go ahead"); bad++; } else if (!on && off) bad++; }
    // Eight passes with compute work of one group before each, which takes a while and needs no pixels: the title's culls.
    double best = 1e9; for (int r = 0; r < 20; r++) { fill(); clean(); u64 before = atomic_load(&ns); for (int k = 0; k < 8; k++) { groups = 1; bar(FREE); run(0, 3, 1, 1, 60000); groups = N / 64; bar(FREE); pixels(0, 1, 3, 1, 700); } wait_(go()); usleep(300); double ms = (atomic_load(&ns) - before) / 1e6; if (ms > 0 && ms < best) best = ms; }
    printf("  eight culls and passes: %.3f ms of GPU time\n", best);
    if (atomic_load(&errs)) { printf("GPU errors\n"); return 9; }
    return bad != 0; } }
OBJC
run() { echo "$1:"; shift; env WINMAC_METAL4_CMD=1 WINMAC_METAL_SERIAL_COMPUTE=direct "$@" 2>"$tmp/err" || { r=$?; tail -5 "$tmp/err"; echo "FAILED ($r)"; exit 1; }; grep -q "Metal 4 command path active" "$tmp/err" || { echo "not on Metal 4"; exit 1; }; }
run "off" "$tmp/t" "$bridge" 0
run "on" env WINMAC_MTL4_COMPUTE_AHEAD=1 "$tmp/t" "$bridge" 1
# The barrier for title memory's second address, between compute work and a pass, holds the pass's vertices for the pixels
# before it as well; without it they go ahead, and the rules for them are put to the test.
run "on, without the barrier for a second address" env WINMAC_MTL4_COMPUTE_AHEAD=1 WINMAC_MTL4_ALIAS_VISIBILITY=0 "$tmp/t" "$bridge" 2
echo "Metal 3 path:"; env WINMAC_MTL4_COMPUTE_AHEAD=1 WINMAC_METAL4_CMD=0 WINMAC_METAL_SERIAL_COMPUTE=direct "$tmp/t" "$bridge" 0 2>/dev/null
echo "compute-ahead: ok"
