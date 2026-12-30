#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Colours packed as RGB9E5 (tools/metal/bridge/pack-rgb9e5.h): 16 million of them on the graphics chip, compiled as the bridge does, against the exact answer reckoned in whole numbers here. No window.
set -e
here="$(cd "$(dirname "$0")/../../metal/bridge" && pwd)"
work="$(mktemp -d)"
trap 'rm -r "$work"' EXIT
cat > "$work/t.m" <<'M'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <math.h>
#include "pack-rgb9e5.h"
static uint32_t exact(const float v[3])
{
    double c[3], top = 0;
    for (int i = 0; i < 3; i++) { c[i] = !(v[i] > 0) || isinf(v[i]) ? 0 : v[i] > 65408.0f ? 65408.0 : v[i]; if (c[i] > top) top = c[i]; }
    int e = 0;
    if (top > 0) { int x; frexp(top, &x); e = x - 1 < -16 ? 0 : x - 1 + 16; } // top = m * 2^x, m from 0.5
    if (ldexp(top, 24 - e) >= 511.5) e++;
    uint32_t r = (uint32_t)e << 27;
    for (int i = 0; i < 3; i++) r |= (uint32_t)((float)ldexp(c[i], 24 - e) + 0.5f) << (9 * i); // the last half of a step added as the chip adds it
    return r;
}
static uint64_t seed = 88172645463325252ull;
static uint32_t any(void) { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; return (uint32_t)(seed >> 16); }
static float one(int kind)
{
    union { uint32_t u; float f; } x;
    if (kind == 0) { x.u = any(); return x.f; }                                                    // every pattern of bits there is
    const int e = (int)(any() % 34) - 17;
    if (kind == 1) { x.f = ldexpf(1, e); x.u += any() % 7 - 3; return x.f; }                      // just about a power of two
    if (kind == 2) return ldexpf((float)(any() % 1025) / 1024.0f + ldexpf((float)(any() % 5) - 2, -24), e); // just about halves of a mantissa
    return (float)(any() % 65536) / 65536.0f * ldexpf(1, (int)(any() % 6) - 3);                    // colours as they come
}
int main(void)
{
    @autoreleasepool {
        enum { N = 1 << 24 };
        id<MTLDevice> d = MTLCreateSystemDefaultDevice();
        NSError *error = nil;
        NSString *source = @"#include <metal_stdlib>\nusing namespace metal;\n" PACK_RGB9E5
            "kernel void pack(device const packed_float3 *v [[buffer(0)]], device uint *to [[buffer(1)]], uint i [[thread_position_in_grid]]) { to[i] = pack_rgb9e5(float3(v[i])); }";
        id<MTLLibrary> l = [d newLibraryWithSource:source options:nil error:&error];
        id<MTLComputePipelineState> p = [d newComputePipelineStateWithFunction:[l newFunctionWithName:@"pack"] error:&error];
        if (!p) { printf("%s\n", error.localizedDescription.UTF8String); return 1; }
        id<MTLBuffer> from = [d newBufferWithLength:N * 12ul options:0], to = [d newBufferWithLength:N * 4ul options:0];
        float *v = from.contents;
        for (long i = 0; i < N; i++) for (int j = 0; j < 3; j++) v[3 * i + j] = one((int)(i & 3));
        id<MTLCommandBuffer> cb = [[d newCommandQueue] commandBuffer];
        id<MTLComputeCommandEncoder> e = [cb computeCommandEncoder];
        [e setComputePipelineState:p]; [e setBuffer:from offset:0 atIndex:0]; [e setBuffer:to offset:0 atIndex:1];
        [e dispatchThreads:MTLSizeMake(N, 1, 1) threadsPerThreadgroup:MTLSizeMake(256, 1, 1)];
        [e endEncoding]; [cb commit]; [cb waitUntilCompleted];
        const uint32_t *got = to.contents; long bad = 0;
        for (long i = 0; i < N; i++) { const uint32_t want = exact(v + 3 * i); if (got[i] != want && bad++ < 5) printf("%g %g %g: %08x, not %08x\n", v[3 * i], v[3 * i + 1], v[3 * i + 2], got[i], want); }
        printf("pack-rgb9e5: %s (%ld of %d not the exact answer)\n", bad ? "FAILED" : "ok", bad, N);
        return bad != 0;
    }
}
M
/usr/bin/clang -O2 -fobjc-arc -Wall -iquote "$here" "$work/t.m" -framework Metal -framework Foundation -lm -o "$work/t"
"$work/t"
