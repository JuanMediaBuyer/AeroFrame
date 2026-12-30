// The GPU time of small translated compute programs side by side (`time a.dxil b.dxil ...`, the first is the base), each
// 13 million threads a round, 41 rounds in turn. For programs with the table of f16_host_tests.rs's `probe`.
// Reuse the MSC bindings and descriptor layout from the bridge probes.
// Each translated thread reads four input words and stores four results.
#define main original_main
#include "../msc-probes/msc_probes.m"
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

static int cmpd(const void*a,const void*b){double x=*(double*)a,y=*(double*)b;return x<y?-1:x>y;}
int main(int argc,char**argv){@autoreleasepool{load_msc();dev=MTLCreateSystemDefaultDevice();queue=[dev newCommandQueue];int K=argc-1;id<MTLComputePipelineState>p[16];for(int k=0;k<K;k++)p[k]=program(argv[k+1]);
 uint32_t n=1<<16;id<MTLBuffer>x=buf(n*16),o=buf(n*16),heap=buf(48),dummy=buf(256);uint32_t*in=x.contents,s=1;for(uint32_t i=0;i<n*4;i++){s=s*1664525u+1013904223u;in[i]=((s^s>>15)&0x80ffffff)|0x3f000000;}Entry tab[]={raw_entry(x,0,n*16),raw_entry(o,0,n*16)};memcpy(heap.contents,tab,sizeof tab);uint32_t zero[8]={};
 enum{R=41};static double ms[16][R];for(int r=-4;r<R;r++)for(int j=0;j<K;j++)@autoreleasepool{int k=(j+r+K*8)%K;id<MTLCommandBuffer>cb=[queue commandBuffer];id<MTLComputeCommandEncoder>e=[cb computeCommandEncoder];[e setComputePipelineState:p[k]];[e setBuffer:heap offset:0 atIndex:0];[e setBuffer:dummy offset:0 atIndex:1];[e setBytes:zero length:32 atIndex:2];[e useResource:x usage:1];[e useResource:o usage:2];for(int z=0;z<200;z++)[e dispatchThreadgroups:MTLSizeMake(n/64,1,1) threadsPerThreadgroup:MTLSizeMake(64,1,1)];[e endEncoding];[cb commit];[cb waitUntilCompleted];if(r>=0)ms[k][r]=(cb.GPUEndTime-cb.GPUStartTime)*1e3;}
 for(int k=0;k<K;k++){qsort(ms[k],R,8,cmpd);const char*q=strrchr(argv[k+1],'/');printf("%-34s median %8.3f ms  p10 %8.3f  p90 %8.3f  (%+.1f %%)\n",q?q+1:argv[k+1],ms[k][R/2],ms[k][R/10],ms[k][9*R/10],100*(ms[k][R/2]/ms[0][R/2]-1));}
}}
