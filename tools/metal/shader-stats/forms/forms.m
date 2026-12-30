// Forms of one calculation against each other on this GPU: `forms <file.json>`, an object of name -> Metal source with a
// kernel `k`. Prints the compiler's own instruction, load and uniform counts and the least time of a dispatch over
// 1920x1080 threads, the forms taking turns so that heat and clocks fall on all alike. Safe maths, as the title's programs.
//   buffer 2: struct R {constant E *heap; uint idx, pad; constant float4 *cb;}, E {ulong va, tex, meta;}: entry idx is cb
//   buffer 3: 64 KiB to read and write; buffer 4: cb itself; texture 0: RGBA32F, write
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
int main(int argc, char **argv) { @autoreleasepool {
    if (argc < 2) { fprintf(stderr, "forms <file.json>\n"); return 2; }
    NSError *e = nil; id<MTLDevice> d = MTLCreateSystemDefaultDevice();
    NSData *text = [NSData dataWithContentsOfFile:@(argv[1])];
    NSDictionary *src = text ? [NSJSONSerialization JSONObjectWithData:text options:0 error:&e] : nil;
    if (!src.count) { fprintf(stderr, "no forms in %s\n", argv[1]); return 1; }
    NSString *pre = @"#include <metal_stdlib>\nusing namespace metal;struct E{ulong va;ulong tex;ulong meta;};"
                     "struct R{constant E*heap;uint idx;uint pad;constant float4*cb;};\n";
    id<MTLBuffer> cb = [d newBufferWithLength:65536 options:0], heap = [d newBufferWithLength:65536 options:0], w = [d newBufferWithLength:65536 options:0];
    for (int i = 0; i < 16384; i++) ((float *)cb.contents)[i] = .5f + i * 1e-4f, ((float *)w.contents)[i] = .25f + i * 1e-4f;
    uint64_t *h = heap.contents; h[3 * 5] = cb.gpuAddress; h[3 * 5 + 2] = 65536;
    struct { uint64_t heap; uint32_t idx, pad; uint64_t cb; } R = {heap.gpuAddress, 5, 0, cb.gpuAddress};
    MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA32Float width:1920 height:1080 mipmapped:NO];
    td.usage = MTLTextureUsageShaderWrite; td.storageMode = MTLStorageModePrivate;
    id<MTLTexture> t = [d newTextureWithDescriptor:td]; id<MTLCommandQueue> q = [d newCommandQueue];
    MTLCompileOptions *opt = [MTLCompileOptions new]; opt.mathMode = MTLMathModeSafe;
    NSArray *names = [src.allKeys sortedArrayUsingSelector:@selector(compare:)]; NSMutableArray *pipes = [NSMutableArray new], *stats = [NSMutableArray new];
    for (NSString *k in names) {
        id<MTLLibrary> l = [d newLibraryWithSource:[pre stringByAppendingString:src[k]] options:opt error:&e];
        MTLComputePipelineReflection *r = nil;
        id<MTLComputePipelineState> p = l ? [d newComputePipelineStateWithFunction:[l newFunctionWithName:@"k"] options:(MTLPipelineOption)(3 | (1ull << 18)) reflection:&r error:&e] : nil;
        if (!p) { fprintf(stderr, "%s: %s\n", k.UTF8String, e.localizedDescription.UTF8String); return 1; }
        // A private key of the driver's: for looking, not for shipping.
        NSDictionary *s = [(id)r respondsToSelector:NSSelectorFromString(@"performanceStatistics")] ? [(id)r valueForKey:@"performanceStatistics"] : nil;
        [stats addObject:[NSString stringWithFormat:@"%6@ instructions %4@ loads %4@ uniforms", s[@"Instruction count"] ?: @"?", s[@"Device load instruction count"] ?: @"?", s[@"Uniform register count"] ?: @"?"]];
        [pipes addObject:p];
    }
    double *best = malloc(sizeof(double) * names.count); for (NSUInteger i = 0; i < names.count; i++) best[i] = 1e9;
    for (int round = 0; round < 12; round++) for (NSUInteger i = 0; i < names.count; i++) @autoreleasepool {
        id<MTLCommandBuffer> c = [q commandBuffer]; id<MTLComputeCommandEncoder> x = [c computeCommandEncoder];
        [x setComputePipelineState:pipes[i]]; [x setBytes:&R length:sizeof R atIndex:2]; [x setBuffer:w offset:0 atIndex:3]; [x setBuffer:cb offset:0 atIndex:4];
        [x setTexture:t atIndex:0]; [x useResource:cb usage:MTLResourceUsageRead]; [x useResource:heap usage:MTLResourceUsageRead];
        for (int n = 0; n < 20; n++) [x dispatchThreads:MTLSizeMake(1920, 1080, 1) threadsPerThreadgroup:MTLSizeMake(8, 8, 1)];
        [x endEncoding]; [c commit]; [c waitUntilCompleted];
        if (c.error) { fprintf(stderr, "%s: %s\n", [names[i] UTF8String], c.error.localizedDescription.UTF8String); return 1; }
        double g = (c.GPUEndTime - c.GPUStartTime) / 20 * 1e3; if (round > 2 && g < best[i]) best[i] = g;
    }
    for (NSUInteger i = 0; i < names.count; i++) printf("%-52s %s  %.3f ms\n", [names[i] UTF8String], [stats[i] UTF8String], best[i]);
} return 0; }
