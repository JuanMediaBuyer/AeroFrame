// Pipeline archives under Apple's recorder (MTL_CAPTURE_ENABLED=1): does a compile survive archives in its options?
//
//     clang -fobjc-arc -framework Metal -framework Foundation recorder-archives.m -o r && ./r save a && ./r look a
//     for w in compute render; do for o in 0 1; do MTL_CAPTURE_ENABLED=1 ./r $w a $o; echo "$w $o: $?"; done; done
//
// macOS 27.0.1 on an M5: with 1 both end in a segmentation fault or bus error, in AGXMetalG17G's convertBinaryArchives,
// which gets the recorder's wrappers of the archives. With 0, and without the recorder, all is well. The bridge:
// mtl4_task_options (mtl4-pipeline.h). `look` asks the archive for the whole pipeline: under the recorder it does not
// find this one, whose library is compiled from source and hashes differently there; the title's, loaded as converted
// libraries, are found whichever side had the recorder on.
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
int main(int argc, char **argv)
{
    if (argc < 3) return 2;
    @autoreleasepool {
        id<MTLDevice> d = MTLCreateSystemDefaultDevice();
        NSError *e = nil;
        NSURL *file = [NSURL fileURLWithPath:@(argv[2])];
        int save = !strcmp(argv[1], "save"), render = !strcmp(argv[1], "render");
        id<MTLLibrary> l = [d newLibraryWithSource:@"#include <metal_stdlib>\nusing namespace metal;"
            "kernel void k(device uint *o [[buffer(0)]], uint i [[thread_position_in_grid]]) { o[i] = i * 7 + clz(i); }"
            "vertex float4 vs(uint i [[vertex_id]]) { return float4(i, 0, 0, 1); } fragment float4 fs() { return 1; }" options:nil error:&e];
        MTL4LibraryFunctionDescriptor *(^function)(NSString *) = ^(NSString *name) {
            MTL4LibraryFunctionDescriptor *f = [MTL4LibraryFunctionDescriptor new];
            f.library = l; f.name = name;
            return f;
        };
        MTL4ComputePipelineDescriptor *c = [MTL4ComputePipelineDescriptor new];
        c.computeFunctionDescriptor = function(@"k");
        MTL4RenderPipelineDescriptor *r = [MTL4RenderPipelineDescriptor new];
        r.vertexFunctionDescriptor = function(@"vs"); r.fragmentFunctionDescriptor = function(@"fs");
        r.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA8Unorm;
        MTL4CompilerDescriptor *cd = [MTL4CompilerDescriptor new];
        id<MTL4PipelineDataSetSerializer> kept = nil;
        if (save) {
            MTL4PipelineDataSetSerializerDescriptor *sd = [MTL4PipelineDataSetSerializerDescriptor new];
            sd.configuration = MTL4PipelineDataSetSerializerConfigurationCaptureBinaries;
            cd.pipelineDataSetSerializer = kept = [d newPipelineDataSetSerializerWithDescriptor:sd];
        }
        id<MTL4Archive> a = save ? nil : [d newArchiveWithURL:file error:&e];
        if (!save && !a) { fprintf(stderr, "%s\n", e.localizedDescription.UTF8String); return 1; }
        if (!strcmp(argv[1], "look")) return [a newComputePipelineStateWithDescriptor:c error:&e] ? 0 : 1;
        MTL4CompilerTaskOptions *o = [MTL4CompilerTaskOptions new];
        if (argc > 3 && atoi(argv[3])) o.lookupArchives = @[a];
        id<MTL4Compiler> k = [d newCompilerWithDescriptor:cd error:&e];
        id p = render ? (id)[k newRenderPipelineStateWithDescriptor:r compilerTaskOptions:o error:&e]
                      : (id)[k newComputePipelineStateWithDescriptor:c compilerTaskOptions:o error:&e];
        if (save && ![kept serializeAsArchiveAndFlushToURL:file error:&e]) p = nil;
        if (!p) fprintf(stderr, "%s\n", e.localizedDescription.UTF8String);
        return p == nil;
    }
}
