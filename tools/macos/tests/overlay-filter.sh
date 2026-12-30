#!/bin/bash
# The interface's plane over the picture (overlay_smooth_fragment, with WINMAC_METAL_PRESENT_FILTER other than nearest), drawn
# on this GPU from the bridge's own source and blended as the bridge does: the plane itself at its own size, nothing where
# it is clear whatever colour clear texels hold, and nearer to the plane's true average than one texel in nine is.
# TIME=1: also what it costs from 3840x2160 to 2560x1440.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/winmac-overlay.XXXXXX")"; trap 'rm -rf "$work"' EXIT
sed -n '/^static NSString \*const PRESENT_SOURCE =/,/^    "}\\n";$/p' "$root/tools/metal/bridge/layer-hud.h" > "$work/source.h"
cat > "$work/t.m" <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include "source.h"
static id<MTLDevice> dev; static id<MTLCommandQueue> queue; static id<MTLLibrary> lib;
static id<MTLRenderPipelineState> pipe_of(NSString *name)
{
    MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
    d.vertexFunction = [lib newFunctionWithName:@"present_vertex"]; d.fragmentFunction = [lib newFunctionWithName:name];
    MTLRenderPipelineColorAttachmentDescriptor *a = d.colorAttachments[0];
    a.pixelFormat = MTLPixelFormatBGRA8Unorm; a.blendingEnabled = YES;
    a.sourceRGBBlendFactor = MTLBlendFactorSourceAlpha; a.destinationRGBBlendFactor = MTLBlendFactorOneMinusSourceAlpha;
    a.sourceAlphaBlendFactor = MTLBlendFactorZero; a.destinationAlphaBlendFactor = MTLBlendFactorOne;
    return [dev newRenderPipelineStateWithDescriptor:d error:nil];
}
// `in` (w x h) over grey 0.25 into `out` (W x H); the GPU's milliseconds.
static double draw(id<MTLRenderPipelineState> s, const uint8_t *in, int w, int h, uint8_t *out, int W, int H, int times)
{
    MTLTextureDescriptor *t = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm width:w height:h mipmapped:NO];
    t.usage = MTLTextureUsageShaderRead | MTLTextureUsageRenderTarget;
    id<MTLTexture> plane = [dev newTextureWithDescriptor:t];
    [plane replaceRegion:MTLRegionMake2D(0, 0, w, h) mipmapLevel:0 withBytes:in bytesPerRow:w * 4];
    t.width = W; t.height = H;
    id<MTLTexture> target = [dev newTextureWithDescriptor:t];
    MTLRenderPassDescriptor *p = [MTLRenderPassDescriptor new];
    p.colorAttachments[0].texture = target; p.colorAttachments[0].loadAction = MTLLoadActionClear;
    p.colorAttachments[0].clearColor = MTLClearColorMake(0.25, 0.25, 0.25, 1);
    id<MTLCommandBuffer> c = [queue commandBuffer];
    id<MTLRenderCommandEncoder> e = [c renderCommandEncoderWithDescriptor:p];
    [e setRenderPipelineState:s]; [e setFragmentTexture:plane atIndex:0];
    for (int i = 0; i < times; i++) [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
    [e endEncoding]; [c commit]; [c waitUntilCompleted];
    if (out) [target getBytes:out bytesPerRow:W * 4 fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0];
    return (c.GPUEndTime - c.GPUStartTime) * 1e3 / times;
}
// The plane blended over the grey texel by texel, then averaged over the pixel's own area.
static double truth(const uint8_t *in, int w, double x0, double x1, double y0, double y1, int k)
{
    double sum = 0, all = 0;
    for (int y = (int)y0; y < y1; y++) for (int x = (int)x0; x < x1; x++) {
        double part = (MIN(x1, x + 1) - MAX(x0, x)) * (MIN(y1, y + 1) - MAX(y0, y)); if (part <= 0) continue;
        const uint8_t *q = in + (y * w + x) * 4; double a = q[3] / 255.0;
        sum += part * (q[k] * a + 63.75 * (1 - a)); all += part;
    }
    return sum / all;
}
static double off(const uint8_t *in, int w, int h, const uint8_t *out, int W, int H)
{
    double sum = 0, rx = (double)w / W, ry = (double)h / H;
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) for (int k = 0; k < 3; k++) {
        double d = out[(y * W + x) * 4 + k] - truth(in, w, x * rx, (x + 1) * rx, y * ry, (y + 1) * ry, k); sum += d * d;
    }
    return sqrt(sum / (3.0 * W * H));
}
int main(void)
{
    @autoreleasepool {
        dev = MTLCreateSystemDefaultDevice(); if (!dev) { puts("overlay-filter.sh: skipped, no GPU"); return 0; }
        queue = [dev newCommandQueue]; NSError *err = nil; lib = [dev newLibraryWithSource:PRESENT_SOURCE options:nil error:&err];
        if (!lib) { fprintf(stderr, "%s\n", err.localizedDescription.UTF8String); return 1; }
        id<MTLRenderPipelineState> near = pipe_of(@"overlay_fragment"), smooth = pipe_of(@"overlay_smooth_fragment");
        enum { w = 192, h = 108 };
        static uint8_t in[w * h * 4], one[w * h * 4], two[w * h * 4];
        // Letters: strokes one to three texels wide, opaque, half clear and clear, over clear texels of a loud colour.
        srand(5);
        for (int i = 0; i < w * h; i++) { in[i * 4] = 255; in[i * 4 + 1] = 0; in[i * 4 + 2] = 255; in[i * 4 + 3] = 0; }
        for (int n = 0; n < 220; n++) {
            int x = rand() % w, y = rand() % h, dx = rand() & 1, len = 4 + rand() % 14, wide = 1 + rand() % 3, v = 200 + rand() % 56, a = rand() % 3 ? 255 : 128;
            for (int i = 0; i < len; i++) for (int j = 0; j < wide; j++) {
                int X = x + (dx ? i : j), Y = y + (dx ? j : i); if (X >= w || Y >= h) continue;
                uint8_t *q = in + (Y * w + X) * 4; q[0] = v; q[1] = v; q[2] = v - 100; q[3] = a;
            }
        }
        draw(near, in, w, h, one, w, h, 1); draw(smooth, in, w, h, two, w, h, 1);
        for (int i = 0; i < w * h * 4; i++) if (abs(one[i] - two[i]) > 1) { fprintf(stderr, "own size: byte %d is %d, not %d\n", i, two[i], one[i]); return 1; }
        static const int to[][2] = {{128, 72}, {160, 90}, {96, 54}, {288, 162}};
        for (int i = 0; i < 4; i++) {
            int W = to[i][0], H = to[i][1]; static uint8_t a[288 * 162 * 4], b[288 * 162 * 4];
            draw(near, in, w, h, a, W, H, 1); draw(smooth, in, w, h, b, W, H, 1);
            double n = off(in, w, h, a, W, H), s = off(in, w, h, b, W, H);
            printf("  plane %.2f times the window: off by %.1f nearest, %.1f smooth\n", (double)w / W, n, s);
            if (W < w && s > 0.75 * n) { fprintf(stderr, "no nearer\n"); return 1; }
            // Magenta is in clear texels alone: more red than green anywhere came from one.
            for (int k = 0; k < W * H; k++) if (b[k * 4 + 2] > b[k * 4 + 1] + 2) { fprintf(stderr, "a clear texel's colour shows\n"); return 1; }
        }
        if (getenv("TIME")) {
            uint8_t *big = calloc(3840 * 2160, 4); double t[4][21];
            for (int full = 0; full < 2; full++) {
                // The played screen: a map, some words; and a whole page of the menu.
                for (int y = 0; y < 2160; y++) for (int x = 0; x < 3840; x++) if (full || (x < 700 && y > 1700) || (x > 3300 && y < 160)) big[(y * 3840 + x) * 4 + 3] = big[(y * 3840 + x) * 4] = 200;
                for (int r = 0; r < 21; r++) { t[full * 2][r] = draw(near, big, 3840, 2160, NULL, 2560, 1440, 20); t[full * 2 + 1][r] = draw(smooth, big, 3840, 2160, NULL, 2560, 1440, 20); }
            }
            for (int i = 0; i < 4; i++) { qsort_b(t[i], 21, 8, ^(const void *p, const void *q) { double u = *(double *)p, v = *(double *)q; return u < v ? -1 : u > v; }); printf("  %s, %s: %.3f ms (%.3f to %.3f)\n", i / 2 ? "whole page" : "as played", i % 2 ? "smooth" : "nearest", t[i][10], t[i][3], t[i][17]); }
        }
        puts("overlay-filter.sh: ok");
        return 0;
    }
}
OBJC
clang -fobjc-arc -Wall -Werror -I"$work" "$work/t.m" -framework Foundation -framework Metal -o "$work/t"
"$work/t"
