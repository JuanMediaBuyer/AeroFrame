#!/bin/bash
# The cubic filter that scales the picture to the window (WINMAC_METAL_PRESENT_FILTER=cubic), drawn on this GPU from the
# bridge's own source: the picture itself at its own size, no value outside the four nearest texels when doubled (no halo),
# and nearer to a smooth picture than linear and nearest are.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/winmac-present.XXXXXX")"; trap 'rm -rf "$work"' EXIT
sed -n '/^static NSString \*const PRESENT_SOURCE =/,/^    "}\\n";$/p' "$root/tools/metal/bridge/layer-hud.h" > "$work/source.h"
cat > "$work/t.m" <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include "source.h"
enum { W = 64, H = 48 };
static id<MTLDevice> dev; static id<MTLCommandQueue> queue; static id<MTLLibrary> lib;
static void draw(NSString *name, const uint8_t *in, unsigned scale, uint8_t *out)
{
    MTLTextureDescriptor *t = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm width:W height:H mipmapped:NO];
    t.usage = MTLTextureUsageShaderRead | MTLTextureUsageRenderTarget;
    id<MTLTexture> plane = [dev newTextureWithDescriptor:t];
    [plane replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:in bytesPerRow:W * 4];
    t.width = W * scale; t.height = H * scale;
    id<MTLTexture> target = [dev newTextureWithDescriptor:t];
    MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
    d.vertexFunction = [lib newFunctionWithName:@"present_vertex"]; d.fragmentFunction = [lib newFunctionWithName:name];
    d.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
    MTLRenderPassDescriptor *p = [MTLRenderPassDescriptor new];
    p.colorAttachments[0].texture = target; p.colorAttachments[0].loadAction = MTLLoadActionClear;
    id<MTLCommandBuffer> c = [queue commandBuffer];
    id<MTLRenderCommandEncoder> e = [c renderCommandEncoderWithDescriptor:p];
    [e setRenderPipelineState:[dev newRenderPipelineStateWithDescriptor:d error:nil]];
    [e setFragmentTexture:plane atIndex:0];
    [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
    [e endEncoding]; [c commit]; [c waitUntilCompleted];
    [target getBytes:out bytesPerRow:W * scale * 4 fromRegion:MTLRegionMake2D(0, 0, W * scale, H * scale) mipmapLevel:0];
}
static int clampi(int v, int n) { return v < 0 ? 0 : v >= n ? n - 1 : v; }
static double smooth(double x, double y) { return 127.5 + 60 * sin(x * 1.1) + 60 * cos(y * 0.9 + x * 0.2); }
int main(void)
{
    @autoreleasepool {
        dev = MTLCreateSystemDefaultDevice(); if (!dev) { puts("present-filter.sh: skipped, no GPU"); return 0; }
        queue = [dev newCommandQueue]; NSError *err = nil; lib = [dev newLibraryWithSource:PRESENT_SOURCE options:nil error:&err];
        if (!lib) { fprintf(stderr, "%s\n", err.localizedDescription.UTF8String); return 1; }
        static uint8_t in[W * H * 4], out[W * H * 16];
        srand(7); for (int i = 0; i < W * H * 4; i++) in[i] = i % 4 == 3 ? 255 : rand() % 3 ? rand() : (rand() & 1) * 255;
        draw(@"present_cubic_fragment", in, 1, out);
        for (int i = 0; i < W * H * 4; i++) if (out[i] != in[i]) { fprintf(stderr, "own size: byte %d is %d, not %d\n", i, out[i], in[i]); return 1; }
        draw(@"present_cubic_fragment", in, 2, out);
        for (int y = 0; y < H * 2; y++) for (int x = 0; x < W * 2; x++) for (int k = 0; k < 3; k++) {
            int lo = 255, hi = 0, x0 = (x + 1) / 2 - 1, y0 = (y + 1) / 2 - 1;
            for (int j = 0; j < 4; j++) { int v = in[(clampi(y0 + j / 2, H) * W + clampi(x0 + j % 2, W)) * 4 + k]; lo = MIN(lo, v); hi = MAX(hi, v); }
            int v = out[(y * W * 2 + x) * 4 + k];
            if (v < lo || v > hi) { fprintf(stderr, "doubled: %d,%d is %d, its texels %d to %d\n", x, y, v, lo, hi); return 1; }
        }
        for (int i = 0; i < W * H; i++) in[i * 4] = in[i * 4 + 1] = in[i * 4 + 2] = (uint8_t)lround(smooth(i % W + 0.5, i / W + 0.5));
        double off[3]; NSString *names[] = { @"present_cubic_fragment", @"present_linear_fragment", @"present_fragment" };
        for (int f = 0; f < 3; f++) {
            draw(names[f], in, 2, out); double sum = 0;
            for (int y = 4; y < H * 2 - 4; y++) for (int x = 4; x < W * 2 - 4; x++) { double q = out[(y * W * 2 + x) * 4] - smooth((x + 0.5) / 2, (y + 0.5) / 2); sum += q * q; }
            off[f] = sqrt(sum / ((H * 2 - 8) * (W * 2 - 8)));
        }
        printf("present-filter.sh: ok (off by %.2f cubic, %.2f linear, %.2f nearest)\n", off[0], off[1], off[2]);
        return !(off[0] < off[1] && off[1] < off[2]);
    }
}
OBJC
clang -fobjc-arc -Wall -Werror -I"$work" "$work/t.m" -framework Foundation -framework Metal -o "$work/t"
"$work/t"
