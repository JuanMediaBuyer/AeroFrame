// tools/metal/ambient/run.sh tree: the bridge's own ambient kernels on made-up streets by day and by night, the gather
// over all 2,304 cells against the one over a tree of them (AMBIENT_TREE), and the shading of blades, leaves and edges
// in place against in a pass of their own (AMBIENT_PACK), and all of it against the leaner forms of the same sums
// (AMBIENT_LEAN). Prints the GPU times and how far the light is off; fails past 1.5% at a pixel or 0.2% on the mean for
// the tree, on any difference for the pass of its own, and past 0.01% on the mean or 1% at more than five pixels a scene
// for the leaner forms.
// TREE_SIZE=<width>x<height> asks another size than 864x486.
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <math.h>
#include "../bridge/ambient-source.h"
#ifndef TREE_W
#define TREE_W 864
#define TREE_H 486
#endif
enum { W = TREE_W, H = TREE_H, POINTS = 160 * 90, SAMPLES = 15, COPIES = 8, KINDS = 4, PASSES = 6 };
typedef struct {
    float level, strength, radius, near_z, tan_y, follow, most; uint32_t width, height, flat; float air; uint32_t slices;
    float jump, fresh, dt, held, mean_part, turn, least_part, most_part, sky_gain, sky_least, sky_power, floor[3];
    uint32_t sky_width, sky_height; float reflect_least; uint32_t tick, world; float camera[9];
} Set;

static float noise(int x, int y, int s) {
    uint32_t h = (uint32_t)x * 374761393u + (uint32_t)y * 668265263u + (uint32_t)s * 2246822519u;
    h = (h ^ (h >> 13)) * 1274126177u;
    return ((h ^ (h >> 16)) & 0xffffff) / 16777216.0f;
}

// Ground, two rows of houses with gaps, round things on the road and the sky; every other scene is at night, with lit
// windows and lamps far brighter than all else.
static float look(int scene, float dx, float dy, float *light) {
    float far = 1e9f, cam = 1.7f + scene % 3 * 4, yaw = scene * 0.37f, c = cosf(yaw), s = sinf(yaw), px = 0, py = 0;
    float x = dx * c + s, z = -dx * s + c, y = dy;
    int what = 0, night = scene & 1;
    if (y < 0) { far = -cam / y; what = 1; }
    for (int side = -1; side <= 1; side += 2) if (x * side > 0) {
        float a = side * (8.0f + scene % 4 * 3) / x, along = z * a, up = cam + y * a;
        int house = (int)floorf(along / 14);
        if (up > 0 && up < 6 + 30 * noise(house, side, scene) && noise(house, side, scene + 9) > 0.2f && a < far) {
            far = a; what = 2 + (house & 7); px = along; py = up;
        }
    }
    for (int k = 0; k < 14; k++) {
        float ox = -(noise(k, 1, scene) - 0.5f) * 14, oz = -(noise(k, 2, scene) - 0.4f) * 70, oy = cam - 1;
        float b = ox * x + oy * y + oz * z, a = x * x + y * y + z * z, d = b * b - a * (ox * ox + oy * oy + oz * oz - 1);
        float at = d > 0 ? (-b - sqrtf(d)) / a : 0;
        if (at > 0.3f && at < far) { far = at; what = 20 + k; }
    }
    // Blades of grass and leaves, thinner than the grid of points.
    for (int k = 0; k < 5; k++) {
        float at = 2 * powf(1.9f, k) * (1 + 0.3f * noise(scene, k, 77)), gx = x * at, gy = cam + y * at, wide = k > 2 ? 0.15f : 0.03f;
        if (at >= far) break;
        if (gy > 0 && gy < (k > 2 ? 5.5f : 0.5f) + 0.5f * noise((int)floorf(gx * 3), k, scene)
            && noise((int)floorf(gx / wide), (int)floorf(gy / (wide * (k > 2 ? 1 : 6))), k + scene * 31) < 0.15f * (k > 2 ? noise((int)floorf(gx / 3), k, scene + 5) : 1)) {
            far = at; what = 40 + k;
            break;
        }
    }
    if (far > 1000) {
        float g = night ? 0.01f : 3 * (0.6f + 0.4f * y);
        light[0] = 0.5f * g; light[1] = 0.7f * g; light[2] = g;
        return 1000;
    }
    float g = (night ? 0.03f : 0.8f) * (0.5f + 0.5f * noise((int)floorf(x * far * 2), (int)floorf(z * far * 2 + py * 3), what));
    for (int i = 0; i < 3; i++) light[i] = g * (0.4f + 0.6f * noise(what, i, scene));
    if (night && what < 10 && what > 1 && noise((int)floorf(px / 2), (int)floorf(py / 3), scene) > 0.75f) { light[0] = 6; light[1] = 4; light[2] = 1.5f; }
    if (night && what >= 20 && (what & 1)) { light[0] = 30; light[1] = 25; light[2] = 20; }
    return far;
}

static id<MTLTexture> texture(id<MTLDevice> dev, MTLPixelFormat f, int w, int h) {
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:f width:w height:h mipmapped:NO];
    d.usage = MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite;
    d.storageMode = MTLStorageModeShared;
    return [dev newTextureWithDescriptor:d];
}

static int compare(const void *a, const void *b) { double x = *(const double *)a, y = *(const double *)b; return (x > y) - (x < y); }

static double luma(uint32_t v) {
    return ((v & 511) * 0.2126 + (v >> 9 & 511) * 0.7152 + (v >> 18 & 511) * 0.0722) * exp2((int)(v >> 27) - 24);
}

int main(int argc, char **argv) { @autoreleasepool {
    int scenes = argc > 1 ? atoi(argv[1]) : 12, gw = argc > 2 ? atoi(argv[2]) : 8, gh = argc > 3 ? atoi(argv[3]) : 8;
    id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
    id<MTLCommandQueue> queue = [dev newCommandQueue];
    static NSString *names[PASSES] = {@"ambient_keep", @"ambient_mean", @"ambient_place", @"ambient_gather", @"ambient_raise", @"ambient_hold"};
    id<MTLComputePipelineState> made[KINDS][PASSES], late[KINDS] = {nil};
    for (int m = 0; m < KINDS; m++) {
        NSError *e = nil;
        MTLCompileOptions *co = [MTLCompileOptions new];
        co.mathMode = MTLMathModeSafe;
        co.preprocessorMacros = @{@"AMBIENT_RECIP": @1, @"AMBIENT_SHADE": @1, @"AMBIENT_UNROLL": @1, @"AMBIENT_DEPTH_CACHE": @1, @"AMBIENT_TREE": @(m > 0), @"AMBIENT_PACK": @(m > 1), @"AMBIENT_HOLD_DEPTH": @1, @"AMBIENT_LEAN": @(m > 2)};
        id<MTLLibrary> l = [dev newLibraryWithSource:@(AMBIENT_SOURCE) options:co error:&e];
        for (int i = 0; i < PASSES; i++) {
            id<MTLFunction> f = [l newFunctionWithName:names[i]];
            made[m][i] = f ? [dev newComputePipelineStateWithFunction:f error:&e] : nil;
            if (!made[m][i]) { NSLog(@"%@: %@", names[i], e); return 1; }
        }
        if (m > 1) late[m] = [dev newComputePipelineStateWithFunction:[l newFunctionWithName:@"ambient_late"] error:&e];
    }
    id<MTLTexture> depth = texture(dev, MTLPixelFormatR32Float, W, H), rad = texture(dev, MTLPixelFormatRGBA32Float, W / 2, H / 2);
    id<MTLTexture> light = texture(dev, MTLPixelFormatR32Uint, W, H), shown = texture(dev, MTLPixelFormatR32Uint, W, H);
    id<MTLBuffer> cells = [dev newBufferWithLength:(2 * 2304 + 2 + 288 + 266) * 16 options:0], points = [dev newBufferWithLength:POINTS * 48 options:0];
    id<MTLBuffer> zs = [dev newBufferWithLength:POINTS * 4 options:0], nodes = [dev newBufferWithLength:144 * 5 * 48 options:0], leaves = [dev newBufferWithLength:2304 * 32 options:0];
    id<MTLBuffer> listed = [dev newBufferWithLength:16 options:0], asked = [dev newBufferWithLength:65536 * 48 options:MTLResourceStorageModePrivate];
    static float z[W * H], r[W / 2 * (H / 2) * 4];
    static uint32_t image[KINDS][W * H], held[KINDS][W * H], mirror[W * H];
    static float placed[KINDS][(2 * 2304 + 2 + 288) * 4];
    double all[KINDS][PASSES] = {{0}}, worst = 0, off = 0, lean_worst = 0, lean_off = 0; int lean_past = 0;
    for (int scene = 0; scene < scenes; scene++) {
        Set s = {.level = 1, .strength = 1, .radius = 0.6f, .near_z = 0.1f, .tan_y = 0.45f, .follow = 1, .width = W, .height = H, .jump = 3, .dt = 0.033f,
                 .mean_part = 0.2f, .turn = 1.2f, .least_part = 0.2f, .most_part = 2.5f, .floor = {1e-4f, 1e-4f, 1e-4f}, .sky_width = W / 2, .sky_height = H / 2};
        for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
            float l[3];
            z[y * W + x] = s.near_z / look(scene, ((x + 0.5f) / W * 2 - 1) * s.tan_y * W / H, -((y + 0.5f) / H * 2 - 1) * s.tan_y, l);
            if (!(x & 1) && !(y & 1)) memcpy(r + (y / 2 * (W / 2) + x / 2) * 4, l, sizeof l);
        }
        [depth replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:z bytesPerRow:W * 4];
        [rad replaceRegion:MTLRegionMake2D(0, 0, W / 2, H / 2) mipmapLevel:0 withBytes:r bytesPerRow:W / 2 * 16];
        // Reflections from black to far brighter than the light around, some of one colour alone.
        for (int i = 0; i < W * H; i++) mirror[i] = (uint32_t)(noise(i, 3, scene) * 511) | (uint32_t)(noise(i, 4, scene) * 511) << 9 | (uint32_t)((i & 7 ? noise(i, 5, scene) : 0) * 511) << 18 | (uint32_t)(8 + noise(i / 9, 6, scene) * 12) << 27;
        double t[KINDS][PASSES][SAMPLES];
        for (int n = -1; n < SAMPLES; n++) for (int k = 0; k < KINDS; k++) {
            int m = (n + 1 + k) % KINDS;
            for (int i = 0; i < PASSES; i++) {
                if (n < 0 && i == 0) memset(cells.contents, 0, cells.length);
                Set g = s;
                if (i == 0) { g.width = W / 2; g.height = H / 2; }
                if (i == 5) { g.held = 3; g.reflect_least = 0.15f; if (n < 0) [shown replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:mirror bytesPerRow:W * 4]; }
                static const int size[PASSES][2] = {{64, 36}, {1, 1}, {64, 36}, {160, 90}, {W, H}, {W, H}};
                MTLSize group = i == 3 ? m ? MTLSizeMake(gw, gh, 1) : MTLSizeMake(8, 2, 1) : i == 4 ? MTLSizeMake(16, 48, 1) : i == 1 ? MTLSizeMake(m > 2 ? 32 : 1, 1, 1) : i == 5 ? MTLSizeMake(8, 8, 1) : MTLSizeMake(8, 4, 1);
                id<MTLCommandBuffer> c = [queue commandBuffer];
                id<MTLComputeCommandEncoder> e = [c computeCommandEncoder];
                [e setComputePipelineState:made[m][i]];
                id<MTLBuffer> buffers[8] = {cells, points, nil, zs, nil, i == 4 ? listed : nodes, i == 4 ? asked : leaves, listed};
                for (int b = 0; b < 8; b++) if (buffers[b]) [e setBuffer:buffers[b] offset:0 atIndex:b];
                [e setBytes:&g length:sizeof g atIndex:2];
                [e setTexture:i == 5 ? shown : light atIndex:0]; [e setTexture:i ? depth : rad atIndex:1]; [e setTexture:rad atIndex:2];
                for (int copy = 0; copy < (n < 0 || i > 3 ? 1 : COPIES); copy++)
                    [e dispatchThreadgroups:MTLSizeMake((size[i][0] + group.width - 1) / group.width, (size[i][1] + group.height - 1) / group.height, 1) threadsPerThreadgroup:group];
                if (m > 1 && i == 4) {
                    [e setComputePipelineState:late[m]];
                    [e dispatchThreadgroupsWithIndirectBuffer:listed indirectBufferOffset:0 threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
                }
                [e endEncoding]; [c commit]; [c waitUntilCompleted];
                if (c.status != MTLCommandBufferStatusCompleted) { NSLog(@"%@", c.error); return 1; }
                if (n >= 0) t[m][i][n] = (c.GPUEndTime - c.GPUStartTime) * 1e6 / (i > 3 ? 1 : COPIES);
            }
            if (n < 0) memcpy(placed[m], cells.contents, sizeof placed[m]);
            if (n < 0) [shown getBytes:held[m] bytesPerRow:W * 4 fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0];
            if (n < 0) [light getBytes:image[m] bytesPerRow:W * 4 fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0];
        }
        if (memcmp(placed[0], placed[1], sizeof placed[0]) || memcmp(placed[0], placed[2], sizeof placed[0])) { puts("the cells were placed elsewhere"); return 4; }
        if (memcmp(image[1], image[2], sizeof image[1])) { puts("the pass of its own lights a pixel differently"); return 5; }
        double most = 0, sum = 0;
        for (int i = 0; i < W * H; i++) {
            double a = luma(image[0][i]), e = fabs(a - luma(image[1][i])) / fmax(a, 1e-6);
            if (!isfinite(e)) return 2;
            most = fmax(most, e); sum += e;
        }
        double lean = 0, lean_sum = 0; int changed = 0, past = 0;
        for (int i = 0; i < 2 * W * H; i++) {
            double a = luma(i < W * H ? image[2][i] : held[2][i - W * H]), e = fabs(a - luma(i < W * H ? image[3][i] : held[3][i - W * H])) / fmax(a, 1e-6);
            if (!isfinite(e)) return 2;
            lean = fmax(lean, e); lean_sum += e; changed += e > 0; past += e > 0.01;
        }
        lean_worst = fmax(lean_worst, lean); lean_off = fmax(lean_off, lean_sum / (2 * W * H)); lean_past += past;
        for (int m = 0; m < KINDS; m++) for (int i = 0; i < PASSES; i++) { qsort(t[m][i], SAMPLES, sizeof(double), compare); all[m][i] += t[m][i][SAMPLES / 2]; }
        printf("scene %2d: gather %.0f -> %.0f us, off by %.2f%% at most, %.3f%% on the mean; shading %.0f -> %.0f us, %u pixels in the pass of its own; leaner off by %.2f%% at most, %.4f%% on the mean, %.2f%% of the pixels\n", scene,
               t[0][3][SAMPLES / 2], t[1][3][SAMPLES / 2], most * 100, sum / (W * H) * 100, t[1][4][SAMPLES / 2], t[2][4][SAMPLES / 2], ((uint32_t *)listed.contents)[3],
               lean * 100, lean_sum / (2 * W * H) * 100, changed * 50.0 / (W * H));
        worst = fmax(worst, most); off = fmax(off, sum / (W * H));
    }
    printf("all: gather %.0f -> %.0f us, off by %.2f%% at most, %.3f%% on a scene's mean; shading %.0f -> %.0f us, the same to the bit\n",
           all[0][3] / scenes, all[1][3] / scenes, worst * 100, off * 100, all[1][4] / scenes, all[2][4] / scenes);
    double sums[2] = {0};
    for (int m = 2; m < 4; m++) {
        printf(m > 2 ? "leaner:   " : "as it was:");
        for (int i = 0; i < PASSES; i++) { printf(" %s %.0f", names[i].UTF8String + 8, all[m][i] / scenes); sums[m - 2] += all[m][i] / scenes; }
        printf(", %.0f us in all\n", sums[m - 2]);
    }
    printf("leaner off by %.2f%% at most, %.4f%% on a scene's mean, %d pixels in all past 1%%\n", lean_worst * 100, lean_off * 100, lean_past);
    // An occlusion sample on the line between two pixels may fall to the other one.
    if (lean_past > scenes * 5 || lean_off > 1e-4) return 6;
    return worst > 0.015 || off > 0.002 ? 3 : 0;
} }
