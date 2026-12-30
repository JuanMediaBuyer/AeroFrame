#!/bin/sh
# WINMAC_WIRE_OVERLAY's shaders (tools/metal/bridge/wire-overlay.h) on this GPU, 864x486 to 1920x1080: a wire in front of
# the scene darkens the picture along its length, one behind it leaves every byte alone, pixels with no wire keep their
# bytes, alpha is never touched, nothing gets brighter, a wire the title fades out is not drawn, and the upscaler's jitter
# neither moves the line nor changes how dark it is (drawn against the jitter; shifted back afterwards, the old way, it does).
set -eu
[ "$(uname -s)-$(uname -m)" = Darwin-arm64 ] || { echo "wire-overlay.sh: skipped (Apple silicon only)"; exit 0; }
root=$(cd "$(dirname "$0")/../../.." && pwd); work=$(mktemp -d "${TMPDIR:-/tmp}/wire-overlay.XXXXXX"); trap 'rm -rf "$work"' EXIT
cat > "$work/t.m" <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
typedef uint64_t u64;
static id<MTLDevice> device;
static void apply_mesh_req_tpg(id d, u64 a, u64 b, u64 c) { (void)d; (void)a; (void)b; (void)c; }
#include "wire-overlay.h"
enum { W = 1920, H = 1080, IW = 864, IH = 486 };
static id<MTLCommandQueue> q; static id<MTLRenderPipelineState> rp, dp; static id<MTLTexture> cov, wdep, dst, depth; static id<MTLBuffer> back;
static id<MTLTexture> tex(MTLPixelFormat f, int w, int h, int u) { MTLTextureDescriptor *t = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:f width:w height:h mipmapped:NO]; t.usage = u; t.storageMode = MTLStorageModePrivate; return [device newTextureWithDescriptor:t]; }
static float half_of(uint16_t h) { int e = h >> 10 & 31, m = h & 1023; float v = e ? ldexpf(1024 + m, e - 25) : ldexpf(m, -24); return h >> 15 ? -v : v; }
// The scene: depth `left` in the left half and `right` in the other (reversed: greater is nearer); the wire's own is 0.6.
static double dark; // how much darker the last picture is, over all its pixels
static uint16_t *run(float left, float right, float jx, float jy, int wire, int steady, float opacity) {
    id<MTLCommandBuffer> c = [q commandBuffer]; id<MTLBuffer> up = [device newBufferWithLength:W * H * 8 options:0]; uint16_t *p = up.contents;
    for (int i = 0; i < W * H; i++) { p[4 * i] = 0x3c00 + i % 700; p[4 * i + 1] = 0x4200 + i % 300; p[4 * i + 2] = 0x4500 + i / W % 200; p[4 * i + 3] = 0x3800 + i % 77; }
    MTLRenderPassDescriptor *d = [MTLRenderPassDescriptor new]; d.depthAttachment.texture = depth; d.depthAttachment.loadAction = MTLLoadActionClear; d.depthAttachment.clearDepth = right; d.depthAttachment.storeAction = MTLStoreActionStore;
    id<MTLRenderCommandEncoder> r = [c renderCommandEncoderWithDescriptor:d]; MTLDepthStencilDescriptor *ds = [MTLDepthStencilDescriptor new]; ds.depthWriteEnabled = YES; ds.depthCompareFunction = MTLCompareFunctionAlways;
    [r setRenderPipelineState:dp]; [r setDepthStencilState:[device newDepthStencilStateWithDescriptor:ds]]; [r setScissorRect:(MTLScissorRect){ 0, 0, IW / 2, IH }]; [r setVertexBytes:&left length:4 atIndex:0]; [r drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3]; [r endEncoding];
    id<MTLBlitCommandEncoder> b = [c blitCommandEncoder]; [b copyFromBuffer:up sourceOffset:0 sourceBytesPerRow:W * 8 sourceBytesPerImage:0 sourceSize:MTLSizeMake(W, H, 1) toTexture:dst destinationSlice:0 destinationLevel:0 destinationOrigin:MTLOriginMake(0, 0, 0)]; [b endEncoding];
    float look[2] = { jx * W / IW, jy * H / IH }, moved[2] = { steady ? look[0] : 0, steady ? look[1] : 0 }, shift[2] = { look[0] - moved[0], look[1] - moved[1] };
    struct { float near_z, fade, w, opacity; uint32_t flags, pad[3]; } a = { 0, 0, 1 / 9.0f, 4, 1 };
    d = [MTLRenderPassDescriptor new]; for (int i = 0; i < 2; i++) { d.colorAttachments[i].texture = i ? wdep : cov; d.colorAttachments[i].loadAction = MTLLoadActionClear; d.colorAttachments[i].storeAction = MTLStoreActionStore; }
    r = [c renderCommandEncoderWithDescriptor:d]; [r setRenderPipelineState:rp]; [r setFragmentBytes:&a length:sizeof a atIndex:2];
    float jit[3] = { 2 * jx / IW, -2 * jy / IH, opacity }; [r setVertexBytes:jit length:12 atIndex:0];
    for (int s = 0; s < 9 && wire; s++) { [r setViewport:(MTLViewport){ (s % 3 - 1) / 3.0 - moved[0], (s / 3 - 1) / 3.0 - moved[1], W, H, 0, 1 }]; [r drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:6]; }
    [r endEncoding]; id<MTLComputeCommandEncoder> x = [c computeCommandEncoder]; float g[2] = { 0.85f, 1.01f }, k[3] = { 0.05f, 0.05f, 0.05f }, sc[2] = { IW / (float)W, IH / (float)H }; u64 o[11] = { 0, 0, 0, W | (u64)H << 32 }; uint32_t rev = 1; [x useResource:depth usage:MTLResourceUsageRead];
    memcpy(&o[4], g, 8); memcpy(&o[5], k, 12); memcpy((char *)&o[6] + 4, &rev, 4); memcpy(&o[7], shift, 8); memcpy(&o[8], sc, 8); o[9] = depth.gpuResourceID._impl; memcpy(&o[10], look, 8); if (!wire_resolve(x, cov, wdep, dst, o)) exit(9); [x endEncoding];
    b = [c blitCommandEncoder]; [b copyFromTexture:dst sourceSlice:0 sourceLevel:0 sourceOrigin:MTLOriginMake(0, 0, 0) sourceSize:MTLSizeMake(W, H, 1) toBuffer:back destinationOffset:0 destinationBytesPerRow:W * 8 destinationBytesPerImage:0]; [b endEncoding];
    [c commit]; [c waitUntilCompleted]; if (c.error) { NSLog(@"%@", c.error); exit(8); }
    uint16_t *was = p, *now = back.contents, *out = malloc(W * H * 2); dark = 0; // what changed: 0 none, 1 darker; the test ends on anything else
    for (int i = 0; i < W * H; i++) { out[i] = 0; if (was[4 * i + 3] != now[4 * i + 3]) { puts("alpha changed"); exit(7); }
        for (int k2 = 0; k2 < 3; k2++) if (was[4 * i + k2] != now[4 * i + k2]) { if (half_of(now[4 * i + k2]) > half_of(was[4 * i + k2])) { puts("a pixel got brighter"); exit(6); } dark += half_of(was[4 * i + k2]) - half_of(now[4 * i + k2]); out[i] = 1; } }
    return out;
}
int main(void) { @autoreleasepool {
    device = MTLCreateSystemDefaultDevice(); q = [device newCommandQueue]; NSError *e = nil;
    cov = tex(MTLPixelFormatR16Float, W, H, 5); wdep = tex(MTLPixelFormatR32Float, W, H, 5); dst = tex(MTLPixelFormatRGBA16Float, W, H, 3); depth = tex(MTLPixelFormatDepth32Float, IW, IH, 5); back = [device newBufferWithLength:W * H * 8 options:0];
    // One wire across the picture, 0.9 output pixels thick, a little slanted; the jitter is the title's (clip space).
    id<MTLLibrary> l = [device newLibraryWithSource:@"#include <metal_stdlib>\nusing namespace metal; struct O{float4 p[[position]];};struct Q{float4 p[[position]];float4 t[[user(texcoord0)]];};\nvertex Q wire(uint i[[vertex_id]],constant packed_float3&j[[buffer(0)]]){float a=(i==1||i==3||i==4),b=(i==2||i==4||i==5);Q o;o.t=float4(0,0,0,j.z);o.p=float4(-0.9+1.8*a+j.x,0.1+0.03*a+(b-0.5)*0.9*2/1080.0+j.y,0.6,1);return o;}\nvertex O full(uint i[[vertex_id]],constant float&z[[buffer(0)]]){O o;o.p=float4(float2(i&1,i>>1)*4-1,z,1);return o;}" options:nil error:&e]; if (!l) { NSLog(@"%@", e); return 1; }
    const u64 colors[2] = { MTLPixelFormatR16Float, MTLPixelFormatR32Float }, add = 1 | 1 << 1 | 1 << 6 | 1 << 14 | 1 << 19 | 15ull << 27, blends[2] = { add, add | 4 << 11 | 4 << 24 };
    char err[256] = { 0 }; u64 none[3] = { 0 }; rp = wire_overlay_pipeline([l newFunctionWithName:@"wire"], 0, MTLPrimitiveTopologyClassTriangle, none, colors, blends, err, sizeof err); if (!rp) { puts(err); return 1; }
    MTLRenderPipelineDescriptor *pd = [MTLRenderPipelineDescriptor new]; pd.vertexFunction = [l newFunctionWithName:@"full"]; pd.depthAttachmentPixelFormat = MTLPixelFormatDepth32Float; dp = [device newRenderPipelineStateWithDescriptor:pd error:&e];
    long n = 0, left = 0, right = 0, gaps = 0; uint16_t *o = run(0.0f, 0.0f, 0, 0, 0, 1, 1); for (int i = 0; i < W * H; i++) n += o[i]; if (n) { printf("no wire: %ld pixels changed\n", n); return 2; }
    o = run(0.9f, 0.9f, 0, 0, 1, 1, 1); for (int i = 0; i < W * H; i++) n += o[i]; if (n) { printf("behind the scene: %ld pixels changed\n", n); return 3; }
    o = run(0.9f, 0.1f, 0, 0, 1, 1, 1); for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) { if (x < W / 2 - 3) left += o[y * W + x]; else if (x > W / 2 + 3) right += o[y * W + x]; }
    for (int x = W / 2 + 4; x < W * 95 / 100 - 4; x++) { int any = 0; for (int y = 0; y < H; y++) any |= o[y * W + x]; gaps += !any; }
    printf("half hidden: %ld pixels changed where the scene is nearer, %ld where the wire is; columns with a gap: %ld\n", left, right, gaps); if (left || !right || gaps) return 4;
    o = run(0.1f, 0.1f, 0, 0, 1, 1, 0); n = 0; for (int i = 0; i < W * H; i++) n += o[i]; if (n) { printf("faded out by the title: %ld pixels changed\n", n); return 7; }
    uint16_t *base = run(0.1f, 0.1f, 0, 0, 1, 1, 0.3f); double was = dark, swing[2] = { 0, 0 }; long moved = 0, lit = 0; for (int i = 0; i < W * H; i++) lit += base[i];
    for (int steady = 1; steady >= 0; steady--) for (int j = 1; j < 8; j++) {
        o = run(0.1f, 0.1f, (j * 5 % 8) / 8.0f - 0.5f, (j * 3 % 8) / 8.0f - 0.5f, 1, steady, 1); double off = fabs(dark / was - 1); if (off > swing[steady]) swing[steady] = off;
        long m = 0; for (int i = 0; i < W * H; i++) m += o[i] != base[i]; if (steady && m > moved) moved = m; }
    printf("over 7 jitters: at most %ld of %ld pixels of the line differ; how dark it is swings by %.2f %% (shifted back afterwards: %.2f %%)\n", moved, lit, 100 * swing[1], 100 * swing[0]);
    return moved * 20 > lit ? 5 : swing[1] > 0.02 ? 10 : 0;
} }
OBJC
/usr/bin/clang -arch arm64 -mmacosx-version-min=15.0 -fobjc-arc -O2 -Wno-unused-function -iquote "$root/tools/metal/bridge" -framework Metal -framework Foundation "$work/t.m" -o "$work/t"
perl -e 'alarm 60; exec @ARGV' "$work/t"
echo "wire overlay: ok"
