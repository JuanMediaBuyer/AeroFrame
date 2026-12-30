// What the GPU does with denormals and with the sign of a zero: the facts the translator's `UNSEEN` pass rests on
// (crates/winmac-shader/src/emit/bitcode/unseen.rs) and its checker computes with (opt/check.rs, `Apple`).
//     xcrun clang -fobjc-arc -O2 -framework Metal -framework Foundation tiny.m -o /tmp/tiny && /tmp/tiny
// `readers` must take a denormal for the zero of its sign and never give one, whatever their other operands; `carriers`
// hand the bits of an operand on, and are printed only. Exit status 1 where a reader does otherwise on this GPU.
#import <Metal/Metal.h>
#import <Foundation/Foundation.h>
static NSString *const src = @"#include <metal_stdlib>\n"
"using namespace metal;\n"
"#pragma METAL fp math_mode(safe)\n"
"#pragma METAL fp contract(off)\n"
"kernel void readers(device const float4 *in [[buffer(0)]], device float *o [[buffer(1)]], uint i [[thread_position_in_grid]])\n"
"{\n"
"    float a = in[i].x, b = in[i].y, c = in[i].z;\n"
"    device float *r = o + i * 32;\n"
"    r[0] = a + b; r[1] = b + a; r[2] = a - b; r[3] = b - a; r[4] = a * b; r[5] = b * a;\n"
"    r[6] = fma(a, b, c); r[7] = fma(b, a, c); r[8] = fma(b, c, a); r[9] = a / b;\n"
"    r[10] = floor(a); r[11] = ceil(a); r[12] = trunc(a); r[13] = rint(a); r[14] = fract(a);\n"
"    r[15] = sqrt(a); r[16] = cos(a); r[17] = exp2(a); r[18] = log2(a); r[19] = saturate(a);\n"
"    r[20] = float(int(a)); r[21] = float(uint(a)); r[22] = dot(float3(a, b, c), float3(b, a, 1)); r[23] = dot(float2(a, c), float2(c, b));\n"
"    r[24] = a < b; r[25] = a <= b; r[26] = a == b; r[27] = b < a; r[28] = b <= a; r[29] = isnan(a) || isnan(b);\n"
"    r[30] = b / a; r[31] = rsqrt(a);\n" // of a zero these two show the sign, so only zeros of one sign are compared
"}\n"
"kernel void carriers(device const float4 *in [[buffer(0)]], device float *o [[buffer(1)]], uint i [[thread_position_in_grid]])\n"
"{\n"
"    float a = in[i].x, b = in[i].y, c = in[i].z;\n"
"    device float *r = o + i * 32;\n"
"    r[0] = fmin(a, b); r[1] = fmax(a, b); r[2] = select(b, a, c > 0); r[3] = -a; r[4] = fabs(a); r[5] = sin(a);\n"
"    r[6] = a * 1.0f; r[7] = a + 0.0f; r[8] = fmin(fmax(a, b), c);\n"
"}\n";
static const char *const reader[] = {"a+b", "b+a", "a-b", "b-a", "a*b", "b*a", "fma(a,b,c)", "fma(b,a,c)", "fma(b,c,a)", "a/b",
    "floor", "ceil", "trunc", "rint", "fract", "sqrt", "cos", "exp2", "log2", "saturate", "int", "uint", "dot3", "dot2",
    "a<b", "a<=b", "a==b", "b<a", "b<=a", "isnan", "b/a", "rsqrt"};
static const char *const carrier[] = {"min(a,b)", "max(a,b)", "select", "-a", "abs", "sin", "a*1", "a+0", "min(max)"};
static const uint32_t any[] = {0, 0x80000000, 1, 0x80000001, 0x00400000, 0x80400000, 0x007fffff, 0x807fffff, 0x00800000, 0x80800000,
    0x3f800000, 0xbf800000, 0x3f000000, 0x7f7fffff, 0xff7fffff, 0x7f800000, 0xff800000, 0x7fc00000, 0x33800000, 0x4b800001};
enum { ANY = sizeof any / sizeof *any, CASES = ANY * ANY * ANY };
static bool tiny(uint32_t x) { return (x & 0x7f800000) == 0 && (x & 0x7fffffff) != 0; }
static uint32_t flushed(uint32_t x) { return tiny(x) ? x & 0x80000000 : x; }
static bool same(uint32_t x, uint32_t y) { return x == y || ((x & 0x7fffffff) > 0x7f800000 && (y & 0x7fffffff) > 0x7f800000); }

static const uint32_t *run(id<MTLDevice> d, id<MTLLibrary> l, NSString *name, bool flush, NSMutableArray *keep)
{
    NSError *e = nil;
    id<MTLComputePipelineState> p = [d newComputePipelineStateWithFunction:[l newFunctionWithName:name] error:&e];
    id<MTLBuffer> in = [d newBufferWithLength:CASES * 16 options:0], out = [d newBufferWithLength:CASES * 128 options:0];
    uint32_t *w = in.contents;
    for (int i = 0; i < CASES; i++) {
        const uint32_t v[3] = {any[i / ANY / ANY], any[i / ANY % ANY], any[i % ANY]};
        for (int k = 0; k < 3; k++) w[i * 4 + k] = flush ? flushed(v[k]) : v[k];
    }
    id<MTLCommandBuffer> cb = [[d newCommandQueue] commandBuffer];
    id<MTLComputeCommandEncoder> c = [cb computeCommandEncoder];
    [c setComputePipelineState:p];
    [c setBuffer:in offset:0 atIndex:0];
    [c setBuffer:out offset:0 atIndex:1];
    [c dispatchThreads:MTLSizeMake(CASES, 1, 1) threadsPerThreadgroup:MTLSizeMake(64, 1, 1)];
    [c endEncoding];
    [cb commit];
    [cb waitUntilCompleted];
    [keep addObject:out];
    return out.contents;
}

int main(void)
{
    @autoreleasepool {
        id<MTLDevice> d = MTLCreateSystemDefaultDevice();
        NSMutableArray *keep = [NSMutableArray new];
        MTLCompileOptions *o = [MTLCompileOptions new];
        o.mathMode = MTLMathModeSafe;
        NSError *e = nil;
        id<MTLLibrary> l = [d newLibraryWithSource:src options:o error:&e];
        if (!l) return fprintf(stderr, "%s\n", e.localizedDescription.UTF8String), 2;
        const uint32_t *given = run(d, l, @"readers", false, keep), *zeros = run(d, l, @"readers", true, keep);
        int bad = 0;
        for (int k = 0; k < 32; k++) {
            int seen = 0, gives = 0;
            for (int i = 0; i < CASES; i++) {
                seen += !same(given[i * 32 + k], zeros[i * 32 + k]);
                gives += tiny(given[i * 32 + k]);
            }
            if (seen || gives) printf("%-10s takes a denormal for something else than a zero %d times, gives one %d times\n", reader[k], seen, gives);
            bad += seen || gives;
        }
        printf("%s: %d operations on %d inputs: %d do not take a denormal for the zero of its sign or give one\n", d.name.UTF8String, 32, CASES, bad);
        const uint32_t *handed = run(d, l, @"carriers", false, keep);
        printf("%-10s of", "");
        for (int k = 0; k < 9; k++) printf("%10s", carrier[k]);
        puts("");
        for (int i = 0; i < CASES; i++) {
            uint32_t a = any[i / ANY / ANY], b = any[i / ANY % ANY], c = any[i % ANY];
            if (c != 0x3f800000 || !(a == 0x00400000 || a == 0x80400000 || a == 0 || a == 0x80000000) || (b & 0x7fffffff)) continue;
            printf("%8x %4s", a, b ? "-0" : "+0");
            for (int k = 0; k < 9; k++) printf("  %8x", handed[i * 32 + k]);
            puts("");
        }
        return bad != 0;
    }
}
