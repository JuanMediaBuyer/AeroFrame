#!/bin/sh
# WINMAC_METAL_AMBIENT_HOLD_DEPTH: the estimated lighting's pass over reflections with its points' depths from a pass
# ahead of it writes the same pixels as the one that reads them itself, in each of its branches, and its time on this Mac.
set -eu
here=$(cd "$(dirname "$0")/../../.." && pwd); tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
{ printf '#import <Foundation/Foundation.h>\n#import <Metal/Metal.h>\n'; cat "$here/tools/metal/bridge/ambient-source.h"; cat <<'OBJC'
enum { W = 864, H = 486, CELLS = 2304, R = 40 };
static int cmp(const void *a, const void *b) { double x = *(double *)a, y = *(double *)b; return (x > y) - (x < y); }
int main(void) { @autoreleasepool {
    id<MTLDevice> d = MTLCreateSystemDefaultDevice(); id<MTLCommandQueue> q = [d newCommandQueue]; NSError *e;
    id<MTLComputePipelineState> gather, depths, hold[2];
    for (int m = 0; m < 2; m++) {
        MTLCompileOptions *co = [MTLCompileOptions new]; co.mathMode = MTLMathModeSafe;
        co.preprocessorMacros = @{@"AMBIENT_RECIP": @1, @"AMBIENT_SHADE": @1, @"AMBIENT_UNROLL": @1, @"AMBIENT_HOLD_DEPTH": @(m)};
        id<MTLLibrary> l = [d newLibraryWithSource:@(AMBIENT_SOURCE) options:co error:&e]; if (!l) { NSLog(@"%@", e); return 2; }
        hold[m] = [d newComputePipelineStateWithFunction:[l newFunctionWithName:@"ambient_hold"] error:&e];
        if (!m) gather = [d newComputePipelineStateWithFunction:[l newFunctionWithName:@"ambient_gather"] error:&e];
        else depths = [d newComputePipelineStateWithFunction:[l newFunctionWithName:@"ambient_depths"] error:&e];
    }
    id<MTLBuffer> cells = [d newBufferWithLength:(2 * CELLS + 2 + 288 + 266) * 16 options:0], points = [d newBufferWithLength:160 * 90 * 48 options:0], z = [d newBufferWithLength:160 * 90 * 4 options:0];
    MTLTextureDescriptor *t = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatR32Float width:W height:H mipmapped:NO];
    id<MTLTexture> depth = [d newTextureWithDescriptor:t]; t.pixelFormat = MTLPixelFormatR32Uint; t.usage = 3; id<MTLTexture> light = [d newTextureWithDescriptor:t];
    static float dv[W * H]; static uint32_t in[W * H], out[2][W * H]; int differ = 0, changed = 0; double at[2][R];
    for (int scene = 0; scene < 6; scene++) {
        float s[40] = {1, 1, 0.6f, 0.1f, 0.45f, [15] = scene & 1 ? 0.15f : 2.5f, [16] = 0.2f, 1.2f, 0.2f, 2.5f, [28] = scene & 1 ? -1.0f : 0.15f};
        memcpy(s + 7, (uint32_t[]){W, H}, 8);
        for (int i = 0; i < W * H; i++) {
            int x = i % W, y = i / W;
            dv[i] = scene < 2 ? 0.1f / (2 + x / 80.0f + (x / 18 % 2) * 0.17f + (y / 30 % 2) * 0.23f) : scene < 4 ? (i % 9 ? 0.1f / (1 + i % 71) : 0) : 0.05f;
            in[i] = i % 11 ? ((uint32_t)(i * 2654435761u) & 0x7ffffffu) | (uint32_t)(12 + i % 13) << 27 : 0;
        }
        [depth replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:dv bytesPerRow:W * 4];
        float *c = cells.contents;
        for (int i = 0; i < CELLS; i++) { for (int j = 0; j < 3; j++) c[i * 4 + j] = ((i * 7919 + j * 193) % 509) / 127.f; float *p = c + (CELLS + 1 + i) * 4; p[2] = 0.25f + i % 41; p[3] = p[2] * p[2]; p[0] = p[2] * (i % 64 - 32) / 32; p[1] = p[2] * (18 - i / 64) / 32; }
        for (int i = 0; i < 144; i++) { float *l = c + (2 * CELLS + 2 + i) * 4, *p = l + 144 * 4; l[0] = l[1] = i % 7; l[2] = 1; p[0] = i % 16 - 8; p[1] = i / 16 - 4; p[2] = 1 + i % 9; p[3] = 4 * p[2] * p[2]; }
        for (int j = -1; j < (scene == 0 ? R : 0); j++) for (int k = 0; k < 2; k++) @autoreleasepool {
            int m = (k + j + 1) & 1, n = j < 0 ? 1 : 4;
            if (j < 0) [light replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:in bytesPerRow:W * 4];
            id<MTLCommandBuffer> b = [q commandBuffer]; id<MTLComputeCommandEncoder> x = [b computeCommandEncoderWithDispatchType:MTLDispatchTypeConcurrent];
            [x setBuffer:cells offset:0 atIndex:0]; [x setBuffer:points offset:0 atIndex:1]; [x setBytes:s length:sizeof s atIndex:2]; [x setBuffer:z offset:0 atIndex:3]; [x setTexture:light atIndex:0]; [x setTexture:depth atIndex:1];
            if (j < 0 && k == 0) { [x setComputePipelineState:gather]; [x dispatchThreadgroups:MTLSizeMake(20, 45, 1) threadsPerThreadgroup:MTLSizeMake(8, 2, 1)]; [x memoryBarrierWithScope:3]; }
            for (int i = 0; i < n; i++) {
                if (m) { [x setComputePipelineState:depths]; [x dispatchThreadgroups:MTLSizeMake(20, 12, 1) threadsPerThreadgroup:MTLSizeMake(8, 8, 1)]; [x memoryBarrierWithScope:3]; }
                [x setComputePipelineState:hold[m]]; [x dispatchThreadgroups:MTLSizeMake(W / 8, (H + 7) / 8, 1) threadsPerThreadgroup:MTLSizeMake(8, 8, 1)]; [x memoryBarrierWithScope:3];
            }
            [x endEncoding]; [b commit]; [b waitUntilCompleted]; if (b.error) return 3;
            if (j < 0) [light getBytes:out[m] bytesPerRow:W * 4 fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0]; else at[m][j] = (b.GPUEndTime - b.GPUStartTime) * 1e3 / n;
        }
        for (int i = 0; i < W * H; i++) { differ += out[0][i] != out[1][i]; changed += out[0][i] != in[i]; }
    }
    for (int m = 0; m < 2; m++) qsort(at[m], R, 8, cmp);
    printf("6 scenes: %d pixels differ, %d of %d written; a pass %.3f ms before, %.3f ms with the depths ahead\n", differ, changed, 6 * W * H, at[0][R / 2], at[1][R / 2]);
    return differ || changed < W * H; } }
OBJC
} > "$tmp/t.m"
/usr/bin/clang -O2 -fobjc-arc -w -framework Foundation -framework Metal "$tmp/t.m" -o "$tmp/t"
"$tmp/t" && echo "ambient-hold: ok"
