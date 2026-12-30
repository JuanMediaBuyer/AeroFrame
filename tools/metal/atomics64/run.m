// The 64-bit image `umax` of translated programs on this Mac's GPU, with no Wine: `atomics64_tests.rs` writes the
// programs, Apple's converter makes them as the bridge does, and each result is compared with the maximum the CPU finds
// for every texel. Forms: the locks in rounds, reduced to a representative a texel first (WINMAC_ATOMIC_UMAX=1), and the
// GPU's own atomic (WINMAC_ATOMIC_LOCKS=0). `run <folder> [rounds of timing]`, with MSC_LIB set; see run.sh.
#define main original_main
#include "../msc-probes/msc_probes.m"
#undef main
static id<MTLComputePipelineState> pipeline(NSData *dxil, P root)
{
    P in = msc.object_from_dxil(dxil.bytes, dxil.length, 0), c = msc.compiler_create(), err = NULL;
    msc.set_root_signature(c, root); msc.set_gpu_family(c, 1010); msc.set_compat(c, 2 | 4 | 16 | 0x80 | 0x600); msc.set_entry(c, "winmac_main");
    static void *h; if (!h) h = dlopen(getenv("MSC_LIB"), RTLD_NOW);
    ((void (*)(P, bool, int, uint16_t, uint16_t))dlsym(h, "_Z21IRCompilerEnableYieldP10IRCompilerb17DXIL2AIRYieldModett"))(c, 1, 3, 128, 2048);
    ((void (*)(P, bool))dlsym(h, "_Z33IRCompilerSupportGloballyCoherentP10IRCompilerb"))(c, 1);
    P o = msc.compile(c, NULL, in, &err); if (!o) return nil;
    P lib = msc.metallib_create(); NSMutableData *b = nil;
    if (msc.get_metallib(o, STAGE_COMPUTE, lib)) { b = [NSMutableData dataWithLength:msc.metallib_size(lib)]; msc.metallib_bytes(lib, b.mutableBytes); }
    msc.metallib_destroy(lib); msc.object_destroy(o); msc.object_destroy(in); msc.compiler_destroy(c);
    if (!b) return nil;
    NSError *e = nil; id<MTLFunction> f = function(b); if (!f) return nil;
    id<MTLComputePipelineState> p = [dev newComputePipelineStateWithFunction:f error:&e]; if (!p) printf("   %s\n", e.localizedDescription.UTF8String);
    return p;
}
int main(int argc, char **argv)
{ @autoreleasepool {
    load_msc(); dev = MTLCreateSystemDefaultDevice(); queue = [dev newCommandQueue];
    int rounds = argc > 2 ? atoi(argv[2]) : 11, bad = 0; const uint32_t W = 512, G = 8192;
    NSArray *lines = [[NSString stringWithContentsOfFile:[@(argv[1]) stringByAppendingString:@"/facts.txt"] encoding:4 error:nil] componentsSeparatedByString:@"\n"];
    unsigned bytes, at, words, gave, k[4]; sscanf([lines[0] UTF8String], "%u %u %u %u %u %u %u %u", &bytes, &at, &words, &gave, k, k + 1, k + 2, k + 3);
    MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRG32Uint width:W height:W mipmapped:NO];
    td.usage = MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite | MTLTextureUsageShaderAtomic; td.storageMode = MTLStorageModeShared;
    id<MTLTexture> t = [dev newTextureWithDescriptor:td]; if (!t) { printf("no atomic RG32Uint texture\n"); return 2; }
    id<MTLBuffer> heap = [dev newBufferWithLength:4096 options:0], none = [dev newBufferWithLength:4096 options:0], marks = [dev newBufferWithLength:bytes options:0], top = [dev newBufferWithLength:256 options:0];
    for (int i = 0; i < 8; i++) ((Entry *)heap.contents)[i] = (Entry){0, t.gpuResourceID._impl, 0};
    ((uint32_t *)none.contents)[0] = ~0u;
    printf("%-22s %-28s %10s   %s\n", dev.name.UTF8String, "", "GPU ms", "for 262,144 threads or 524,288");
    for (NSUInteger li = 1; li < lines.count; li++) @autoreleasepool {
        char name[64]; unsigned shift, threads, dw, view; if (sscanf([lines[li] UTF8String], "%63s %u %u %u %u", name, &shift, &threads, &dw, &view) != 5) continue;
        RootParameter1 rp[3] = {{KIND_CONSTANTS, 0, {0, 0, dw, 0}, VIS_ALL, 0}, {3, 0, {2, 2, 0, 0}, VIS_ALL, 0}, {4, 0, {1, 2, 0, 0}, VIS_ALL, 0}};
        P root = make_root(rp, view ? 3 : 1, NULL, 0, HEAP_DIRECT);
        id<MTLComputePipelineState> p = pipeline([NSData dataWithContentsOfFile:[NSString stringWithFormat:@"%s/%s.dxil", argv[1], name]], root);
        if (!p) { printf("%-26s not made\n", name); bad++; continue; }
        size_t n = msc.root_resource_count(root); ResourceLocation *l = calloc(n, sizeof *l); msc.root_resource_locations(root, l);
        memset(top.contents, 0, 256);
        if (view) { *(uint64_t *)((char *)top.contents + l[1].top_level_offset) = none.gpuAddress; *(uint64_t *)((char *)top.contents + l[2].top_level_offset) = marks.gpuAddress; }
        free(l);
        uint64_t *want = calloc(W * W, 8), *got = calloc(W * W, 8);
        for (uint32_t i = 0; i < G * threads; i++) {
            uint32_t v5 = k[0] * (i >> shift), x = v5 >> 23, y = (k[1] * v5) >> 23; uint64_t key = (uint64_t)((k[3] * i) >> 28) << 32 | (uint32_t)(k[2] * i);
            if (key > want[y * W + x]) want[y * W + x] = key;
        }
        double ms[64]; int wrong = 0; unsigned up = 0, held = 0;
        for (int r = 0; r < rounds && r < 64; r++) @autoreleasepool {
            memset(got, 0, W * W * 8); [t replaceRegion:MTLRegionMake2D(0, 0, W, W) mipmapLevel:0 withBytes:got bytesPerRow:8 * W];
            memset(marks.contents, 0, bytes);
            id<MTLCommandBuffer> cb = [queue commandBuffer]; id<MTLComputeCommandEncoder> e = [cb computeCommandEncoderWithDispatchType:MTLDispatchTypeConcurrent];
            [e setComputePipelineState:p]; [e setBuffer:heap offset:0 atIndex:0]; [e setBuffer:heap offset:2048 atIndex:1]; [e setBuffer:top offset:0 atIndex:2];
            [e useResource:t usage:MTLResourceUsageRead | MTLResourceUsageWrite]; [e useResource:marks usage:MTLResourceUsageRead | MTLResourceUsageWrite]; [e useResource:none usage:MTLResourceUsageRead];
            // As VisHair does it: many small dispatches of the one program, none waiting for another. Each starts at group 0: the same maxima.
            [e dispatchThreadgroups:MTLSizeMake(G, 1, 1) threadsPerThreadgroup:MTLSizeMake(threads, 1, 1)];
            [e endEncoding]; [cb commit]; [cb waitUntilCompleted];
            if (cb.error) { printf("   %s\n", cb.error.localizedDescription.UTF8String); wrong++; }
            ms[r] = (cb.GPUEndTime - cb.GPUStartTime) * 1e3;
            [t getBytes:got bytesPerRow:8 * W fromRegion:MTLRegionMake2D(0, 0, W, W) mipmapLevel:0];
            int d = 0; for (uint32_t i = 0; i < W * W; i++) d += got[i] != want[i];
            wrong += d; up += *(uint32_t *)((char *)marks.contents + gave); for (uint32_t i = 0; i < words; i++) held += ((uint32_t *)((char *)marks.contents + at))[i] != 0;
        }
        for (int i = 1; i < rounds; i++) for (int j = i; j && ms[j - 1] > ms[j]; j--) { double s = ms[j]; ms[j] = ms[j - 1]; ms[j - 1] = s; }
        printf("%-26s %-24s %10.3f   texels wrong %d, lanes that gave up %u, locks left %u (%d runs)\n", name, wrong || held || up ? "WRONG" : "right", ms[rounds / 2], wrong, up, held, rounds);
        bad += wrong != 0 && !strstr(name, "native"); free(want); free(got);
    }
    return bad != 0;
} }
