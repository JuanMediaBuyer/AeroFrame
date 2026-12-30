// Reuse the MSC bindings and descriptor layout from the bridge probes.
// Each translated thread reads four input words and stores four results.
#define main original_main
#include "msc_probes.m"
#undef main
static void require(BOOL ok, const char *message) {
  if (!ok) {
    fprintf(stderr, "%s\n", message);
    exit(1);
  }
}

static id<MTLComputePipelineState> make(id<MTLFunction> f) {
  require(f != nil, "Missing Metal function");
  NSError *e = nil;
  id<MTLComputePipelineState> p = [dev newComputePipelineStateWithFunction:f
                                                                     error:&e];
  if (!p) {
    NSLog(@"%@", e);
    exit(1);
  }
  return p;
}
static id<MTLComputePipelineState> program(const char *path) {
  RootParameter1 rp = {KIND_CONSTANTS, 0, {0, 0, 8, 0}, VIS_ALL, 0};
  P root = make_root(&rp, 1, NULL, 0, HEAP_DIRECT);
  NSData *d = read_file(".", path);
  P input = msc.object_from_dxil(d.bytes, d.length, 0),
    c = msc.compiler_create(), err = NULL;
  require(root && input && c, "Could not initialize MSC");
  msc.set_root_signature(c, root);
  msc.set_gpu_family(c, 1010);
  msc.set_compat(c, 2 | 4 | 16 | 0x80 | 0x600);
  msc.set_entry(c, "winmac_main");
  P output = msc.compile(c, NULL, input, &err);
  if (!output) {
    fprintf(stderr, "%s: MSC error %u\n", path, err ? msc.error_code(err) : 0);
    exit(1);
  }
  P lib = msc.metallib_create();
  require(lib && msc.get_metallib(output, STAGE_COMPUTE, lib),
          "No compute library");
  NSMutableData *bytes = [NSMutableData dataWithLength:msc.metallib_size(lib)];
  msc.metallib_bytes(lib, bytes.mutableBytes);
  msc.metallib_destroy(lib);
  msc.object_destroy(output);
  msc.object_destroy(input);
  msc.compiler_destroy(c);
  msc.root_signature_destroy(root);
  return make(function(bytes));
}
static id<MTLBuffer> buf(NSUInteger size) {
  id<MTLBuffer> b = [dev newBufferWithLength:size
                                     options:MTLResourceStorageModeShared];
  require(b != nil, "Metal buffer allocation failed");
  return b;
}
// `survey a.dxil b.dxil`: how the arithmetic of two translations differs, by
// output word (packed fma, packed multiply, scalar fused fma, scalar add),
// with and without NaN results, and the GPU time of each.
static int survey(const char *pa, const char *pb, int f32) {
  load_msc();
  dev = MTLCreateSystemDefaultDevice();
  queue = [dev newCommandQueue];
  id<MTLComputePipelineState> ps[] = {program(pa), program(pb)};
  const uint32_t n = 1 << 22;
  id<MTLBuffer> x = buf(n * 4), o[2] = {buf(n * 4), buf(n * 4)}, heap[2] = {buf(48), buf(48)}, dummy = buf(256);
  uint64_t words[4] = {}, diff[4] = {}, nans[4] = {}, zeros[4] = {}, ulp1[4] = {}, more[4] = {};
  uint32_t seed = 1, zero[8] = {};
  for (int j = 0; j < 2; j++) {
    Entry tab[] = {raw_entry(x, 0, n * 4), raw_entry(o[j], 0, n * 4)};
    memcpy(heap[j].contents, tab, sizeof tab);
  }
  double best[2] = {1e9, 1e9};
  for (int t = 0; t < 24; t++) @autoreleasepool {
    uint32_t *in = x.contents;
    for (uint32_t i = 0; i < n; i++) {
      seed = seed * 1664525u + 1013904223u;
      uint32_t v = seed ^ seed >> 15;
      // Every other round near one another's exponent, where rounding is hard, and no NaN or infinity.
      in[i] = t & 1 ? (v & 0x8fff8fff) | 0x30003000 : v;
      // f32: any bits, numbers near 1, and zeros, denormals, infinities and NaNs among ordinary ones.
      static const uint32_t odd[8] = {0, 0x80000000, 1, 0x807fffff, 0x7f800000, 0xff800000, 0x7fc00001, 0x3f800000};
      if (f32) in[i] = t % 3 == 0 ? v : t % 3 == 1 ? (v & 0x80ffffff) | 0x3f000000 : v & 8 ? odd[v >> 4 & 7] : (v & 0x8fffffff) | 0x30000000;
    }
    for (int j = 0; j < 2; j++) {
      id<MTLCommandBuffer> cb = [queue commandBuffer];
      id<MTLComputeCommandEncoder> e = [cb computeCommandEncoder];
      [e setComputePipelineState:ps[j]];
      [e setBuffer:heap[j] offset:0 atIndex:0];
      [e setBuffer:dummy offset:0 atIndex:1];
      [e setBytes:zero length:32 atIndex:2];
      [e useResource:x usage:MTLResourceUsageRead];
      [e useResource:o[j] usage:MTLResourceUsageWrite];
      for (int k = 0; k < 8; k++)
        [e dispatchThreadgroups:MTLSizeMake(n / 256, 1, 1) threadsPerThreadgroup:MTLSizeMake(64, 1, 1)];
      [e endEncoding];
      [cb commit];
      [cb waitUntilCompleted];
      require(cb.error == nil, "GPU error");
      double ms = (cb.GPUEndTime - cb.GPUStartTime) * 1e3 / 8;
      if (ms < best[j]) best[j] = ms;
    }
    uint32_t *a = o[0].contents, *b = o[1].contents;
    for (uint32_t i = 0; i < n; i++) {
      int w = i & 3;
      if (f32) {
        uint32_t p = a[i], q = b[i], mp = p & 0x7fffffff, mq = q & 0x7fffffff;
        words[w]++;
        if (p == q) continue;
        diff[w]++;
        if (mp > 0x7f800000 && mq > 0x7f800000) nans[w]++;
        else if (mp < 0x800000 && mq < 0x800000) zeros[w]++;
        else if (p - q == 1 || q - p == 1) ulp1[w]++;
        else if (more[w]++ < 2) printf("  %d: in %08x %08x %08x: %08x against %08x\n", w, in[i & ~3u], in[(i & ~3u) + 1], in[(i & ~3u) + 2], p, q);
        continue;
      }
      for (int h = 0; h < (w < 2 ? 2 : 1); h++) {
        uint32_t p = a[i] >> 16 * h & 0xffff, q = b[i] >> 16 * h & 0xffff;
        words[w]++;
        if (p == q) continue;
        diff[w]++;
        if ((p & 0x7fff) > 0x7c00 && (q & 0x7fff) > 0x7c00) nans[w]++;
        else if (((p | q) & 0x7fff) == 0) zeros[w]++;
        else if (p - q == 1 || q - p == 1) ulp1[w]++;
        else if (more[w]++ < 2) printf("  word %d: in %08x %08x %08x %08x: %04x against %04x\n", w, in[i & ~3u], in[(i & ~3u) + 1], in[(i & ~3u) + 2], in[(i & ~3u) + 3], p, q);
      }
    }
  }
  const char *names16[] = {"packed fma", "packed mul", "scalar fma", "scalar add"}, *names32[] = {"max", "legacy mul", "med3", "fma"};
  const char **names = f32 ? names32 : names16;
  for (int w = 0; w < 4; w++)
    printf("%-10s %llu results, %llu differ: %llu NaN payload, %llu zeros or denormals, %llu last bit, %llu more\n", names[w], words[w], diff[w], nans[w], zeros[w], ulp1[w], more[w]);
  printf("GPU time of 1 M threads: %.3f ms against %.3f ms\n", best[0] / (n / 4 / 1048576.0), best[1] / (n / 4 / 1048576.0));
  return 0;
}
int main(int argc, char **argv) {
  @autoreleasepool {
    if (argc == 4 && !strncmp(argv[1], "survey", 6))
      return survey(argv[2], argv[3], argv[1][6] == '3');
    require(argc == 4 &&
                (!strcmp(argv[1], "arithmetic") || !strcmp(argv[1], "rne")),
            "usage: probe rne|arithmetic integer.dxil native.dxil");
    bool arithmetic = !strcmp(argv[1], "arithmetic");
    load_msc();
    dev = MTLCreateSystemDefaultDevice();
    queue = [dev newCommandQueue];
    require(queue != nil, "Metal queue unavailable");
    id<MTLComputePipelineState> ps[] = {program(argv[2]), program(argv[3])};
    NSError *error = nil;
    // Different sentinels catch missed stores. Arithmetic inputs mix bits
    // across lanes and include a deliberate double-rounding case.
    NSString *msl = [NSString
        stringWithFormat:
            @"#include <metal_stdlib>\nusing namespace metal;\n"
             "uint inputWord(uint i){if(!%u)return i; if(i<4)return "
             "uint4(0x3e00,0x3956,1,0)[i]; "
             "i^=i>>16;i*=0x7feb352du;i^=i>>15;i*=0x846ca68bu;return "
             "i^(i>>16);}\n"
             "kernel void fill(device uint* x,device uint* a,device uint* "
             "b,constant uint &base,uint "
             "i[[thread_position_in_grid]]){x[i]=inputWord(base+i);a[i]="
             "0x12340000;b[i]=0x56780000;}\n"
             "kernel void compare(device uint* x,device uint* a,device uint* "
             "b,device atomic_uint* diff,constant uint &base,uint "
             "i[[thread_position_in_grid]]){if(x[i]!=inputWord(base+i)||a[i]!="
             "b[i]||(!%u && "
             "a[i]>65535)){atomic_fetch_add_explicit(diff,1u,memory_order_"
             "relaxed);atomic_fetch_min_explicit(diff+1,i,memory_order_relaxed)"
             ";}}",
            (unsigned)arithmetic, (unsigned)arithmetic];
    id<MTLLibrary> lib = [dev newLibraryWithSource:msl
                                           options:nil
                                             error:&error];
    if (!lib) {
      NSLog(@"%@", error);
      return 2;
    }
    id<MTLComputePipelineState> gen = make([lib newFunctionWithName:@"fill"]),
                                check =
                                    make([lib newFunctionWithName:@"compare"]);
    const uint32_t n = 1 << 23;
    id<MTLBuffer> x = buf(n * 4), a = buf(n * 4), b = buf(n * 4), c = buf(8),
                  heap[2] = {buf(48), buf(48)}, dummy = buf(256);
    for (int j = 0; j < 2; j++) {
      Entry tab[] = {raw_entry(x, 0, n * 4), raw_entry(j ? b : a, 0, n * 4)};
      memcpy(heap[j].contents, tab, sizeof tab);
    }
    // 512 batches of 2^23 contiguous values cover every f32 encoding.
    uint32_t reps = arithmetic ? 8 : 512;
    for (uint32_t t = 0; t < reps; t++)
      @autoreleasepool {
        uint32_t base = t * n, zero[8] = {};
        uint32_t *fail = c.contents;
        fail[0] = 0;
        fail[1] = ~0u;
        id<MTLCommandBuffer> cb = [queue commandBuffer];
        id<MTLComputeCommandEncoder> e = [cb computeCommandEncoder];
        require(e != nil, "No compute encoder");
        [e setComputePipelineState:gen];
        [e setBuffer:x offset:0 atIndex:0];
        [e setBuffer:a offset:0 atIndex:1];
        [e setBuffer:b offset:0 atIndex:2];
        [e setBytes:&base length:4 atIndex:3];
        [e dispatchThreads:MTLSizeMake(n, 1, 1)
            threadsPerThreadgroup:MTLSizeMake(256, 1, 1)];
        for (int j = 0; j < 2; j++) {
          [e memoryBarrierWithScope:MTLBarrierScopeBuffers];
          [e setComputePipelineState:ps[j]];
          [e setBuffer:heap[j] offset:0 atIndex:0];
          [e setBuffer:dummy offset:0 atIndex:1];
          [e setBytes:zero length:32 atIndex:2];
          [e useResource:x usage:MTLResourceUsageRead];
          [e useResource:j ? b : a usage:MTLResourceUsageWrite];
          [e dispatchThreadgroups:MTLSizeMake(n / 256, 1, 1)
              threadsPerThreadgroup:MTLSizeMake(64, 1, 1)];
        }
        [e memoryBarrierWithScope:MTLBarrierScopeBuffers];
        [e setComputePipelineState:check];
        [e setBuffer:x offset:0 atIndex:0];
        [e setBuffer:a offset:0 atIndex:1];
        [e setBuffer:b offset:0 atIndex:2];
        [e setBuffer:c offset:0 atIndex:3];
        [e setBytes:&base length:4 atIndex:4];
        [e dispatchThreads:MTLSizeMake(n, 1, 1)
            threadsPerThreadgroup:MTLSizeMake(256, 1, 1)];
        [e endEncoding];
        [cb commit];
        [cb waitUntilCompleted];
        if (cb.error) {
          NSLog(@"%@", cb.error);
          return 2;
        }
        if (!arithmetic && t == 127)
          require(((uint32_t *)a.contents)[0] == 0x3c00,
                  "Incorrect conversion of +1");
        if (arithmetic && !t) {
          uint32_t *v = a.contents;
          // 1.5 * (683 / 1024) + 2^-24. Only the packed operation has
          // an intermediate f32 rounding at the half midpoint.
          require((v[0] == 0x3c00 || strstr(argv[2], "-alu")) && v[2] == 0x3c01,
                  "Incorrect midpoint result");
        }
        if (fail[0]) {
          uint32_t i = fail[1];
          fprintf(stderr,
                  "chunk %u mismatches %u first index %08x input %08x integer "
                  "%08x native %08x\n",
                  t, fail[0], i + base, ((uint32_t *)x.contents)[i],
                  ((uint32_t *)a.contents)[i], ((uint32_t *)b.contents)[i]);
          return 1;
        }
      }
    printf("%s %s %llu words, 0 mismatches\n", argv[1], dev.name.UTF8String,
           (unsigned long long)reps * n);
  }
}
