#!/bin/bash
# Sharpness and shadow detail (tools/metal/bridge/picture-look.h), the bridge's own shaders on this GPU, no window.
# Sharpness: a flat picture stays, nothing goes far past its five texels, the same at any exposure, more contrast in fine texture,
# next to none at a hard edge, and at 0 the copy it was. Shadow detail: black and white stay, order and hue stay, dark is
# lifted, the middle hardly; `off` draws what it drew. Vibrance: greys, black, white and the light stay, nothing clips. Smooth
# gradients: whole codes stay, and the mean of what lies between is right where rounding was off.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/winmac-look.XXXXXX")"; trap 'rm -rf "$work"' EXIT
sed -n '/^static NSString \*const PRESENT_SOURCE =/,/^    "}\\n";$/p' "$root/tools/metal/bridge/layer-hud.h" > "$work/present.h"
{ echo 'static NSString *const FINISH ='; sed -n '/^static id<MTLComputePipelineState> mfx_finish_pipeline/,/^        NSError/p' "$root/tools/macos/metal-bridge.sh" \
    | sed -n '/NSString \*source = /,/^            "}\\n";$/p' | sed 's/NSString \*source = //'; } > "$work/finish.h"
cat > "$work/t.m" <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include "picture-look.h"
#include "present.h"
#include "pack-rgb9e5.h"
#include "finish.h"
enum { W = 64, H = 64 };
struct args { uint32_t w, h; float sharpness, pad; };
static id<MTLDevice> dev; static id<MTLCommandQueue> queue;
#define CHECK(c, ...) do { if (!(c)) { fprintf(stderr, "picture-look.sh: " __VA_ARGS__); fputc('\n', stderr); exit(1); } } while (0)
static id<MTLTexture> tex(MTLPixelFormat f, MTLTextureUsage u)
{
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:f width:W height:H mipmapped:NO];
    d.usage = u; return [dev newTextureWithDescriptor:d];
}
static float in[H][W][4], out[H][W][4];
static void finish(id<MTLComputePipelineState> p, float sharpness)
{
    id<MTLTexture> a = tex(MTLPixelFormatRGBA32Float, MTLTextureUsageShaderRead), b = tex(MTLPixelFormatRGBA32Float, MTLTextureUsageShaderWrite);
    [a replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:in bytesPerRow:W * 16];
    struct args s = { W, H, sharpness, 0 };
    id<MTLCommandBuffer> c = [queue commandBuffer]; id<MTLComputeCommandEncoder> e = [c computeCommandEncoder];
    [e setComputePipelineState:p]; [e setTexture:a atIndex:0]; [e setTexture:b atIndex:1]; [e setBytes:&s length:sizeof s atIndex:0];
    [e dispatchThreadgroups:MTLSizeMake(8, 8, 1) threadsPerThreadgroup:MTLSizeMake(8, 8, 1)];
    [e endEncoding]; [c commit]; [c waitUntilCompleted];
    [b getBytes:out bytesPerRow:W * 16 fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0];
}
static void fill(float (^f)(int x, int y), float scale)
{
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) { float v = f(x, y) * scale; in[y][x][0] = v; in[y][x][1] = v * 0.8f; in[y][x][2] = v * 0.5f; in[y][x][3] = 1; }
}
static double swing(float (*p)[W][4]) { double s = 0; for (int y = 8; y < 56; y++) for (int x = 8; x < 56; x++) s += fabs(p[y][x][1] - p[y][x + 1][1]); return s; }
int main(void)
{
    @autoreleasepool {
        dev = MTLCreateSystemDefaultDevice(); queue = [dev newCommandQueue]; NSError *err = nil;
        CHECK(look_sharp_arg(0.25f) == 0.25f && look_shadows() == 0, "nothing set: not as before");
        CHECK(look_sharpness_set(50) == 50 && look_sharp_arg(0) == 1.5f && look_sharpness_set(0) == 0 && look_sharp_arg(0.5f) == 0, "the menu's per cent");
        for (int f = 0; f < 5; f++) CHECK(look_window_filter(f) == f, "sharpness off: another window filter");
        look_sharpness_set(25);
        for (int f = 0; f < 5; f++) CHECK(look_window_filter(f) == (f == 2 ? 4 : f), "sharpened twice, or another filter changed");
        CHECK(look_sharpness_set(LOOK_AS_STARTED) == -1 && look_shadows_set(3) == 3 && look_shadows_set(LOOK_AS_STARTED) == 0, "back to the start's");
        setenv("WINMAC_SHARPNESS", "50", 1); setenv("WINMAC_SHADOW_DETAIL", "2", 1);
        CHECK(look_sharpness_set(LOOK_AS_STARTED) == 50 && look_shadows_set(LOOK_AS_STARTED) == 2, "the environment");
        setenv("WINMAC_SHARPNESS", "lots", 1); CHECK(look_sharpness_set(LOOK_AS_STARTED) == -1, "a word is no number");

        id<MTLLibrary> lib = [dev newLibraryWithSource:FINISH options:nil error:&err];
        CHECK(lib, "%s", err.localizedDescription.UTF8String);
        id<MTLComputePipelineState> p = [dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"mfx_finish"] error:&err];
        CHECK(p && [lib newFunctionWithName:@"mfx_finish_rgb9e5"], "no finish program");
        float (^texture)(int, int) = ^(int x, int y) { return (float)(0.5 + 0.06 * sin(x * 1.7) + 0.06 * cos(y * 1.9 + x * 0.3)); };
        fill(texture, 1); finish(p, 0); CHECK(!memcmp(in, out, sizeof in), "at 0 it is not the copy it was");
        const double before = swing(in); double last = before; float kept[H][W][4];
        for (int part = 25; part <= 100; part += 25) {
            fill(texture, 1); finish(p, 1 + part / 100.0f);
            const double now = swing(out);
            CHECK(now > last * 1.02, "%d %%: no clearer (%.3f, %.3f)", part, now, last);
            printf("sharpness %d %%: fine contrast x %.2f\n", part, now / before);
            last = now;
            if (part == 50) memcpy(kept, out, sizeof out);
        }
        for (float scale = 0.001f; scale < 2000; scale *= 1000) {
            fill(texture, scale); finish(p, 1.5f);
            for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) for (int k = 0; k < 3; k++)
                CHECK(fabs(out[y][x][k] / scale - kept[y][x][k]) < 2e-4, "another picture at exposure %g", scale);
        }
        srand(5);
        for (int turn = 0; turn < 4; turn++) {
            fill(^(int x, int y) { return turn == 0 ? 0.3f : turn == 1 ? (x < 32 ? 0.02f : 5.0f) : (float)(rand() % 1000) / (turn == 2 ? 50 : 1000); }, 1);
            if (turn == 3) in[20][20][0] = INFINITY;
            finish(p, 2);
            double worst = 0;
            for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) for (int k = 0; k < 3; k++) {
                float lo = INFINITY, hi = 0; const int at[5][2] = { {0,0},{1,0},{-1,0},{0,1},{0,-1} };
                BOOL odd = NO;
                for (int i = 0; i < 5; i++) { int X = MIN(MAX(x + at[i][0], 0), W - 1), Y = MIN(MAX(y + at[i][1], 0), H - 1); float v = in[Y][X][k]; odd |= !isfinite(v); lo = fminf(lo, v); hi = fmaxf(hi, v); }
                if (odd) { CHECK(!isnan(out[y][x][k]), "not a number beside an endless texel"); continue; }
                const float a = sqrtf(lo), b = sqrtf(hi), past = 0.3f * (b - a), v = sqrtf(out[y][x][k]);
                CHECK(v >= a - past - 1e-3f && v <= b + past + 1e-3f, "%d,%d far outside its five texels: %g not in %g..%g", x, y, out[y][x][k], lo, hi);
                worst = fmax(worst, fabs(sqrt(out[y][x][k]) - sqrt(in[y][x][k])) / fmax(sqrt(hi), 1e-6));
            }
            if (turn == 0) CHECK(worst < 1e-5, "a flat picture changed");
            if (turn == 1) { printf("a hard edge, 250 to 1: %.2f %% at most\n", worst * 100); CHECK(worst < 0.01, "a clean hard edge got a halo"); };
        }

        // Shadow detail.
        lib = [dev newLibraryWithSource:PRESENT_SOURCE options:nil error:&err]; CHECK(lib, "%s", err.localizedDescription.UTF8String);
        uint8_t grey[H][W][4], shown[10][H][W][4];
        for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) { int v = (y * W + x) % 256; uint8_t *g = grey[y][x]; g[0] = y < 32 ? v : v / 4; g[1] = y < 32 ? v : v / 2; g[2] = v; g[3] = 255; }
        NSArray *names = @[ @"present_fragment", @"present_linear_fragment", @"present_cubic_fragment", @"lift1_nearest", @"lift2_nearest", @"lift3_nearest", @"lift2_linear", @"lift2_cubic", @"lift1_cubic", @"lift3_cubic" ];
        for (int n = 0; n < 10; n++) {
            MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
            d.vertexFunction = [lib newFunctionWithName:@"present_vertex"]; d.fragmentFunction = [lib newFunctionWithName:names[n]];
            CHECK(d.fragmentFunction, "no %s", [names[n] UTF8String]);
            d.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
            id<MTLTexture> a = tex(MTLPixelFormatBGRA8Unorm, MTLTextureUsageShaderRead), b = tex(MTLPixelFormatBGRA8Unorm, MTLTextureUsageRenderTarget);
            [a replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:grey bytesPerRow:W * 4];
            MTLRenderPassDescriptor *r = [MTLRenderPassDescriptor new];
            r.colorAttachments[0].texture = b; r.colorAttachments[0].loadAction = MTLLoadActionClear;
            id<MTLCommandBuffer> c = [queue commandBuffer]; id<MTLRenderCommandEncoder> e = [c renderCommandEncoderWithDescriptor:r];
            [e setRenderPipelineState:[dev newRenderPipelineStateWithDescriptor:d error:nil]]; [e setFragmentTexture:a atIndex:0];
            [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3]; [e endEncoding]; [c commit]; [c waitUntilCompleted];
            [b getBytes:shown[n] bytesPerRow:W * 4 fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0];
        }
        for (int n = 0; n < 3; n++) CHECK(!memcmp(grey, shown[n], sizeof grey), "%s is not the picture itself", [names[n] UTF8String]);
        for (int n = 3; n < 6; n++) {
            uint8_t (*s)[W][4] = shown[n];
            #define AT(v) s[(v) / W][(v) % W][2]
            for (int v = 1; v < 256; v++) CHECK(AT(v) >= AT(v - 1) && AT(v) >= v, "level %d turns round at %d", n - 2, v);
            CHECK(AT(0) == 0 && AT(255) == 255 && AT(1) <= 2 && AT(192) <= 194, "level %d: black or white moved", n - 2);
            printf("shadow detail %d: 13 -> %d, 26 -> %d, 51 -> %d, 77 -> %d, 128 -> %d, 191 -> %d\n", n - 2, AT(13), AT(26), AT(51), AT(77), AT(128), AT(191));
            for (int v = 0; v < 256; v++) { uint8_t *q = s[32 + v / W][v % W]; CHECK(abs(q[1] * 2 - q[2]) <= 4 && abs(q[0] * 4 - q[2]) <= 8, "level %d: another hue at %d", n - 2, v); }
        }
        CHECK(!memcmp(shown[4], shown[6], sizeof grey) && !memcmp(shown[4], shown[7], sizeof grey), "the filters lift differently");
        // Vibrance and smooth gradients. look(lift, vivid, smooth, in) fills `drawn`.
        uint8_t (*drawn)[W][4] = shown[0], (*given)[W][4] = grey;
        void (^look)(NSString *, float, float, bool) = ^(NSString *name, float lift, float more, bool even) {
            MTLFunctionConstantValues *v = [MTLFunctionConstantValues new]; NSError *bad = nil;
            [v setConstantValue:&lift type:MTLDataTypeFloat atIndex:0]; [v setConstantValue:&more type:MTLDataTypeFloat atIndex:1]; [v setConstantValue:&even type:MTLDataTypeBool atIndex:2];
            MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
            d.vertexFunction = [lib newFunctionWithName:@"present_vertex"]; d.fragmentFunction = [lib newFunctionWithName:name constantValues:v error:&bad];
            CHECK(d.fragmentFunction, "%s", bad.localizedDescription.UTF8String);
            d.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
            id<MTLTexture> a = tex(MTLPixelFormatBGRA8Unorm, MTLTextureUsageShaderRead), b = tex(MTLPixelFormatBGRA8Unorm, MTLTextureUsageRenderTarget);
            [a replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:given bytesPerRow:W * 4];
            MTLRenderPassDescriptor *r = [MTLRenderPassDescriptor new];
            r.colorAttachments[0].texture = b; r.colorAttachments[0].loadAction = MTLLoadActionClear;
            id<MTLCommandBuffer> c = [queue commandBuffer]; id<MTLRenderCommandEncoder> e = [c renderCommandEncoderWithDescriptor:r];
            [e setRenderPipelineState:[dev newRenderPipelineStateWithDescriptor:d error:nil]]; [e setFragmentTexture:a atIndex:0];
            [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3]; [e endEncoding]; [c commit]; [c waitUntilCompleted];
            [b getBytes:drawn bytesPerRow:W * 4 fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0];
        };
        CHECK(look_vibrance() == 0 && look_gradients() == 0, "on without being asked");
        CHECK(look_vibrance_set(2) == 2 && look_vibrance_set(3) == 0 && look_gradients_set(1) == 1 && look_gradients_set(LOOK_AS_STARTED) == 0, "the menu's words");
        for (NSString *name in @[ @"look_nearest", @"look_linear", @"look_cubic" ]) {
            look(name, 0, 0, true); CHECK(!memcmp(grey, drawn, sizeof grey), "%s: a whole code moved", name.UTF8String);
        }
        for (int n = 1; n <= LIFTS; n++) { look(@"look_nearest", LOOK_LIFT[n], 0, false); CHECK(!memcmp(shown[n + 2], drawn, sizeof grey), "another shadow detail %d", n); }
        double rounded = 0, spread = 0; // how far the mean of a plain area is from what the curve says, in codes
        for (int code = 0; code < 80; code++) {
            for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) { memset(grey[y][x], code, 3); grey[y][x][3] = 255; }
            const double m = code / 255.0, d4 = pow(1 - m, 4), want = code * (1 + 0.35 * d4 * m / (m + 0.02));
            double mean = 0; int least = 255, most = 0;
            look(@"look_cubic", LOOK_LIFT[1], 0, true);
            for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) { int v = drawn[y][x][1]; mean += v / (double)(W * H); least = MIN(least, v); most = MAX(most, v);
                CHECK(drawn[y][x][0] == v && drawn[y][x][2] == v, "coloured noise"); }
            CHECK(most - least <= 1 && (code || !most), "more than a code of pattern at %d", code);
            rounded = fmax(rounded, fabs(rint(want) - want)); spread = fmax(spread, fabs(mean - want));
        }
        printf("smooth gradients: a plain area is off by %.2f of a code at most, %.2f when rounded\n", spread, rounded);
        CHECK(spread < 0.05 && rounded > 0.4, "the mean is not the curve's");
        for (int level = 1; level <= VIVIDS; level++) {
            double fullest = 0, light = 0;
            for (int turn = 0; turn < 16; turn++) {
                srand(turn); for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) { for (int k = 0; k < 3; k++) grey[y][x][k] = rand() % 256; if (turn < 2) memset(grey[y][x], x * 4 + 3 * (x == 63), 3); grey[y][x][3] = 255; }
                look(@"look_nearest", 0, LOOK_VIVID[level], false);
                if (turn < 2) { CHECK(!memcmp(grey, drawn, sizeof grey), "a grey got a colour"); continue; }
                for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
                    uint8_t *a = grey[y][x], *b = drawn[y][x];
                    for (int k = 0; k < 3; k++) { CHECK(!(b[k] == 0 && a[k] > 3) && !(b[k] == 255 && a[k] < 252), "clipped: %d to %d", a[k], b[k]); int q = (k + 1) % 3; CHECK((a[k] - a[q]) * (b[k] - b[q]) >= 0, "colours changed places"); fullest = fmax(fullest, abs(b[k] - a[k])); }
                    light = fmax(light, fabs(0.0722 * (b[0] - a[0]) + 0.7152 * (b[1] - a[1]) + 0.2126 * (b[2] - a[2])));
                }
            }
            printf("vibrance %d: a channel moves %.0f codes at most, the light %.2f\n", level, fullest, light);
            CHECK(light <= 0.51 && fullest >= 3 && fullest <= 24, "too much, or the light moved");
        }
        puts("picture-look.sh: ok");
    }
    return 0;
}
OBJC
clang -fobjc-arc -Wall -Werror -Wno-unused-function -I "$root/tools/metal/bridge" -I "$work" -framework Foundation -framework Metal "$work/t.m" -o "$work/t"
"$work/t"
