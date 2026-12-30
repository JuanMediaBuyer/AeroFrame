// The Metal library of translated programs, as the bridge makes it: `convert <folder> <a.dxil>...` writes <folder>/<a>.metallib
// for each container (with its root signature in it). The converter is set as metal-bridge.sh's configure() sets it for a
// GPU of family Apple 10 with bounds checks as the bridge leaves them there, so the bytes are those of the game's own cache.
// MSC_LIB: the converter library. For trace-swap.py, which puts such a library in place of another in a recorded frame.
#define main original_main
#include "../msc-probes/msc_probes.m"
#undef main
#define PRIVATE(name, type, ...) { void (*f) type = dlsym(h, name); if (f) f(__VA_ARGS__); }
static NSData *library(NSString *path, void *h)
{
  NSData *d = [NSData dataWithContentsOfFile:path];
  P in = d ? msc.object_from_dxil(d.bytes, d.length, 0) : NULL, c = msc.compiler_create(), err = NULL;
  if (!in) return nil;
  const char *flags = getenv("MSC_COMPAT_FLAGS");
  msc.set_compat(c, flags ? strtoull(flags, NULL, 0) : 2 | 4 | 16 | 0x80 | 0x600);
  msc.set_gpu_family(c, 1010);
  PRIVATE("_Z21IRCompilerEnableYieldP10IRCompilerb17DXIL2AIRYieldModett", (P, bool, int, uint16_t, uint16_t), c, 1, 3, 128, 2048)
  PRIVATE("_Z33IRCompilerSupportGloballyCoherentP10IRCompilerb", (P, bool), c, 1)
  PRIVATE("_Z29IRCompilerEnableFP64EmulationP10IRCompilerb", (P, bool), c, 1)
  PRIVATE("_Z27IRCompilerPatchFloatToUnormP10IRCompilerb", (P, bool), c, 1)
  PRIVATE("_Z32IRCompilerEnableGOSPayloadReadWAP10IRCompilerb", (P, bool), c, 1)
  PRIVATE("_Z31IRCompilerEnableShaderDetectionP10IRCompilerb", (P, bool), c, 1)
  P out = msc.compile(c, NULL, in, &err);
  if (!out) fprintf(stderr, "%s: the converter refused it (error %u)\n", path.UTF8String, err ? msc.error_code(err) : 0);
  NSMutableData *bytes = nil;
  P lib = msc.metallib_create();
  int (*stage)(P) = dlsym(h, "IRObjectGetMetalIRShaderStage");
  if (out && msc.get_metallib(out, stage ? stage(out) : STAGE_COMPUTE, lib)) {
    bytes = [NSMutableData dataWithLength:msc.metallib_size(lib)];
    msc.metallib_bytes(lib, bytes.mutableBytes);
  }
  msc.metallib_destroy(lib);
  if (out) msc.object_destroy(out);
  msc.object_destroy(in);
  msc.compiler_destroy(c);
  return bytes;
}
int main(int argc, char **argv)
{
  if (argc < 3) return fprintf(stderr, "usage: MSC_LIB=<libmetalirconverter.dylib> convert <folder> <a.dxil>...\n"), 2;
  load_msc();
  void *h = dlopen(getenv("MSC_LIB") ?: "/usr/local/lib/libmetalirconverter.dylib", RTLD_NOW);
  __block int bad = 0;
  // The converter recurses deep on long programs.
  dispatch_semaphore_t done = dispatch_semaphore_create(0);
  NSThread *t = [[NSThread alloc] initWithBlock:^{
    for (int k = 2; k < argc; k++) @autoreleasepool {
      NSString *in = @(argv[k]), *name = in.lastPathComponent.stringByDeletingPathExtension;
      NSData *lib = library(in, h);
      if (!lib || ![lib writeToFile:[@(argv[1]) stringByAppendingPathComponent:[name stringByAppendingString:@".metallib"]] atomically:NO]) bad++;
    }
    dispatch_semaphore_signal(done);
  }];
  t.stackSize = 512 << 20;
  [t start];
  dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
  return bad != 0;
}
