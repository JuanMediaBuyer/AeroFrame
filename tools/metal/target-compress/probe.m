// What MTLTextureUsagePixelFormatView costs this Mac's GPU, by format, size and use: an M5 (Apple family 10) compresses
// no texture made with it. Targets in placement heaps, as the title's alias pool has them. README.md has the results.
#import <Metal/Metal.h>
#import <stdio.h>
#import <stdlib.h>
static id<MTLDevice> dev;
static id<MTLCommandQueue> queue;
static id<MTLLibrary> lib;
static NSString *src = @"#include <metal_stdlib>\nusing namespace metal;\n"
"struct V { float4 p [[position]]; float2 u; };\n"
"vertex V vs(uint i [[vertex_id]]) { V o; float2 q = float2((i << 1) & 2, i & 2); o.p = float4(q * 2 - 1, 0, 1); o.u = q; return o; }\n"
"static float noise(float2 p) { return fract(sin(dot(p, float2(12.9898, 78.233))) * 43758.5453); }\n"
"fragment float4 put(V v [[stage_in]]) { float3 c = float3(0.5 + 0.5 * sin(v.u.x * 9), v.u.y, 0.3) + 0.05 * (noise(floor(v.p.xy)) - 0.5); return float4(c, 1); }\n"
"fragment float4 get(V v [[stage_in]], texture2d<float> t [[texture(0)]]) { float4 a = 0; for (uint i = 0; i < 4; i++) a += t.read(uint2(v.p.xy) + uint2(i & 1, i >> 1)); return a * 0.25; }\n"
"kernel void far(texture2d<float> t [[texture(0)]], texture2d<float, access::write> o [[texture(1)]], uint2 p [[thread_position_in_grid]]) {\n"
"  float4 a = 0; uint2 s = uint2(t.get_width(), t.get_height());\n"
"  for (uint i = 0; i < 16; i++) a += t.read(uint2(p.x * 7 + i * 131 + p.y * 37, p.y * 5 + i * 71 + p.x * 11) % s);\n"
"  o.write(a * 0.0625, p); }\n";

static id<MTLRenderPipelineState> pass(NSString *fragment, MTLPixelFormat f) {
    MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
    d.vertexFunction = [lib newFunctionWithName:@"vs"];
    d.fragmentFunction = [lib newFunctionWithName:fragment];
    d.colorAttachments[0].pixelFormat = f;
    return [dev newRenderPipelineStateWithDescriptor:d error:nil];
}
static id<MTLTexture> target(MTLPixelFormat f, NSUInteger w, NSUInteger h, int views, NSMutableArray *heaps) {
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:f width:w height:h mipmapped:NO];
    d.storageMode = MTLStorageModePrivate;
    d.usage = MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite | MTLTextureUsageRenderTarget | (views ? MTLTextureUsagePixelFormatView : 0);
    MTLHeapDescriptor *hd = [MTLHeapDescriptor new];
    hd.type = MTLHeapTypePlacement;
    hd.storageMode = MTLStorageModePrivate;
    hd.hazardTrackingMode = MTLHazardTrackingModeTracked;
    hd.size = [dev heapTextureSizeAndAlignWithDescriptor:d].size;
    id<MTLHeap> heap = [dev newHeapWithDescriptor:hd];
    [heaps addObject:heap];
    return [heap newTextureWithDescriptor:d offset:0];
}
static void draw(id<MTLCommandBuffer> cb, id<MTLRenderPipelineState> p, id<MTLTexture> to, id<MTLTexture> from) {
    MTLRenderPassDescriptor *r = [MTLRenderPassDescriptor new];
    r.colorAttachments[0].texture = to;
    r.colorAttachments[0].loadAction = MTLLoadActionDontCare;
    r.colorAttachments[0].storeAction = MTLStoreActionStore;
    id<MTLRenderCommandEncoder> e = [cb renderCommandEncoderWithDescriptor:r];
    [e setRenderPipelineState:p];
    if (from) [e setFragmentTexture:from atIndex:0];
    [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
    [e endEncoding];
}
static int by_size(const void *a, const void *b) { double x = *(const double *)a, y = *(const double *)b; return x < y ? -1 : x > y; }

int main(void) {
    @autoreleasepool {
        dev = MTLCreateSystemDefaultDevice();
        queue = [dev newCommandQueue];
        NSError *error = nil;
        lib = [dev newLibraryWithSource:src options:nil error:&error];
        if (!lib) { NSLog(@"%@", error); return 1; }
        printf("%s: microseconds a use, without pixel-format views and with them\n", dev.name.UTF8String);
        id<MTLComputePipelineState> far = [dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"far"] error:nil];
        const struct { const char *name; MTLPixelFormat f; } formats[] = {
            {"RGBA16F", MTLPixelFormatRGBA16Float}, {"RG16F", MTLPixelFormatRG16Float}, {"RG11B10F", MTLPixelFormatRG11B10Float}, {"RGBA8", MTLPixelFormatRGBA8Unorm}};
        const NSUInteger sizes[][2] = {{864, 480}, {1920, 1080}};
        const char *uses[] = {"drawn into", "read in order", "16 far reads"};
        for (int s = 0; s < 2; s++) for (int f = 0; f < 4; f++) for (int u = 0; u < 3; u++) {
            NSMutableArray *heaps = [NSMutableArray array];
            id<MTLTexture> t[2], o[2];
            for (int k = 0; k < 2; k++) {
                t[k] = target(formats[f].f, sizes[s][0], sizes[s][1], k, heaps);
                o[k] = target(formats[f].f, sizes[s][0], sizes[s][1], k, heaps);
            }
            id<MTLRenderPipelineState> put = pass(@"put", formats[f].f), get = pass(@"get", formats[f].f);
            enum { ROUNDS = 25 };
            const int n = u == 2 ? 2 : 24;
            double us[2][ROUNDS];
            for (int i = 0; i < ROUNDS; i++) for (int j = 0; j < 2; j++) @autoreleasepool {
                int k = (i + j) & 1;
                id<MTLCommandBuffer> cb = [queue commandBuffer];
                draw(cb, put, t[k], nil);
                [cb commit];
                [cb waitUntilCompleted];
                cb = [queue commandBuffer];
                for (int z = 0; z < n; z++) {
                    if (u == 0) draw(cb, put, t[k], nil);
                    else if (u == 1) draw(cb, get, o[k], t[k]);
                    else {
                        id<MTLComputeCommandEncoder> e = [cb computeCommandEncoder];
                        [e setComputePipelineState:far];
                        [e setTexture:t[k] atIndex:0];
                        [e setTexture:o[k] atIndex:1];
                        [e dispatchThreads:MTLSizeMake(sizes[s][0], sizes[s][1], 1) threadsPerThreadgroup:MTLSizeMake(8, 8, 1)];
                        [e endEncoding];
                    }
                }
                [cb commit];
                [cb waitUntilCompleted];
                if (cb.error) { NSLog(@"%@", cb.error); return 1; }
                us[k][i] = (cb.GPUEndTime - cb.GPUStartTime) * 1e6 / n;
            }
            for (int k = 0; k < 2; k++) qsort(us[k], ROUNDS, sizeof(double), by_size);
            double a = us[0][ROUNDS / 2], b = us[1][ROUNDS / 2];
            printf("%4lux%-4lu %-8s %-13s %9.1f %9.1f  (%+.0f)\n", (unsigned long)sizes[s][0], (unsigned long)sizes[s][1], formats[f].name, uses[u], a, b, b - a);
        }
    }
    return 0;
}
