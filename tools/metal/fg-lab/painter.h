// SPDX-License-Identifier: GPL-3.0-or-later
// What lab.mm and window.mm share: textures, pictures as files and the street drawn (scene.h, world.h).
#pragma once
#import <ImageIO/ImageIO.h>
#import <Metal/Metal.h>
#import <MetalFX/MetalFX.h>
#include <algorithm>
#include <array>
#include <cstdio>
#include <map>
#include <string>
#include <unistd.h>
#include "scene.h"
#include "world.h"
enum { W = 1920, H = 1080 };
static id<MTLDevice> dev;
static id<MTL4CommandQueue> q4;
static id<MTL4CommandAllocator> alloc4;
static id<MTL4CommandBuffer> cb4;
static id<MTLFence> fence;
static id<MTLResidencySet> resident;
typedef std::vector<uint8_t> Pixels;

static id<MTLTexture> plane(MTLPixelFormat f, int w, int h)
{
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:f width:w height:h mipmapped:NO];
    d.usage = MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite | MTLTextureUsageRenderTarget;
    d.storageMode = MTLStorageModeShared;
    id<MTLTexture> t = [dev newTextureWithDescriptor:d];
    [resident addAllocation:t];
    [resident commit];
    return t;
}
static double run4(void (^encode)(id<MTL4CommandBuffer>))
{
    [alloc4 reset];
    [cb4 beginCommandBufferWithAllocator:alloc4];
    encode(cb4);
    [cb4 endCommandBuffer];
    __block double ms = 0;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    MTL4CommitOptions *o = [MTL4CommitOptions new];
    [o addFeedbackHandler:^(id<MTL4CommitFeedback> f) {
        if (f.error) fprintf(stderr, "GPU error: %s\n", f.error.localizedDescription.UTF8String);
        ms = (f.GPUEndTime - f.GPUStartTime) * 1e3;
        dispatch_semaphore_signal(done);
    }];
    [q4 commit:&cb4 count:1 options:o];
    dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
    return ms;
}
static Pixels bytes(id<MTLTexture> t)
{
    Pixels p(t.width * t.height * 4);
    [t getBytes:p.data() bytesPerRow:t.width * 4 fromRegion:MTLRegionMake2D(0, 0, t.width, t.height) mipmapLevel:0];
    return p;
}
static void png(const Pixels &p, int x, int y, int w, int h, const std::string &to)
{
    CGColorSpaceRef s = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    std::vector<uint8_t> cut(size_t(w) * h * 4);
    for (int r = 0; r < h; r++) memcpy(&cut[size_t(r) * w * 4], &p[(size_t(y + r) * W + x) * 4], size_t(w) * 4);
    CGContextRef c = CGBitmapContextCreate(cut.data(), w, h, 8, w * 4, s, CGBitmapInfo(kCGImageAlphaNoneSkipLast));
    CGImageRef i = CGBitmapContextCreateImage(c);
    CGImageDestinationRef d = CGImageDestinationCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:@(to.c_str())], CFSTR("public.png"), 1, nil);
    CGImageDestinationAddImage(d, i, nil); CGImageDestinationFinalize(d);
    CFRelease(d); CGImageRelease(i); CGContextRelease(c); CGColorSpaceRelease(s);
}

// Drawing with Metal 3, as it is no part of what is measured.
struct Painter {
    id<MTLCommandQueue> q;
    id<MTLComputePipelineState> colour, guide, classes, widen, wires;
    std::string cache;
    float aspect = float(W) / H;
    id<MTLBuffer> prims(const Shot &s) { return [dev newBufferWithBytes:s.w.data() length:s.w.size() * sizeof(Prim) options:0]; }
    void go(id<MTLComputePipelineState> p, id<MTLTexture> like, void (^bind)(id<MTLComputeCommandEncoder>))
    {
        id<MTLCommandBuffer> c = [q commandBuffer];
        id<MTLComputeCommandEncoder> e = [c computeCommandEncoder];
        [e setComputePipelineState:p];
        bind(e);
        [e dispatchThreads:MTLSizeMake(like.width, like.height, 1) threadsPerThreadgroup:MTLSizeMake(8, 8, 1)];
        [e endEncoding]; [c commit]; [c waitUntilCompleted];
        if (c.error) fprintf(stderr, "drawing: %s\n", c.error.localizedDescription.UTF8String);
    }
    Pixels paint(int scene, double t, id<MTLTexture> into, id<MTLTexture> sum)
    {
        char name[200]; snprintf(name, sizeof name, "%s/%d-%.5f.rgba", cache.c_str(), scene, t);
        if (FILE *f = fopen(name, "rb")) {
            Pixels p(W * H * 4); const bool whole = fread(p.data(), 1, p.size(), f) == p.size(); fclose(f);
            if (whole) { if (into) [into replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:p.data() bytesPerRow:W * 4]; return p; }
        }
        Shot s = shot(scene, t, aspect);
        id<MTLBuffer> w = prims(s);
        const int side = 4;
        for (int r = 0; r < side; r++) {
            Cam c = s.cam; c.samples = side; c.first = r;
            go(colour, sum, ^(id<MTLComputeCommandEncoder> e) { [e setTexture:sum atIndex:0]; [e setBytes:&c length:sizeof c atIndex:0]; [e setBuffer:w offset:0 atIndex:1]; });
        }
        std::vector<float> f(W * H * 4);
        [sum getBytes:f.data() bytesPerRow:W * 16 fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0];
        Pixels p(W * H * 4);
        for (size_t i = 0; i < p.size(); i++) p[i] = uint8_t(std::min(255.f, f[i] * 255 + .5f));
        if (into) [into replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:p.data() bytesPerRow:W * 4];
        if (FILE *o = fopen(name, "wb")) { fwrite(p.data(), 1, p.size(), o); fclose(o); }
        return p;
    }
    void guides(int scene, double t, double before, simd_float2 jitter, id<MTLTexture> depth, id<MTLTexture> motion)
    {
        const Shot s = shot(scene, t, aspect), S = shot(scene, before, aspect);
        Cam c = s.cam, C = S.cam; c.jitter = jitter;
        id<MTLBuffer> w = prims(s), o = prims(S);
        go(guide, depth, ^(id<MTLComputeCommandEncoder> e) { [e setTexture:depth atIndex:0]; [e setTexture:motion atIndex:1]; [e setBytes:&c length:sizeof c atIndex:0]; [e setBuffer:w offset:0 atIndex:1]; [e setBytes:&C length:sizeof C atIndex:2]; [e setBuffer:o offset:0 atIndex:3]; });
    }
    void list(int scene, double t, id<MTLTexture> like, id<MTLBuffer> into)
    {
        const Shot s = shot(scene, t, aspect);
        Cam c = s.cam; id<MTLBuffer> w = prims(s);
        uint32_t *head = (uint32_t *)into.contents; head[0] = 0; head[1] = head[2] = 1; head[3] = 0;
        go(wires, like, ^(id<MTLComputeCommandEncoder> e) { [e setTexture:like atIndex:0]; [e setBytes:&c length:sizeof c atIndex:0]; [e setBuffer:w offset:0 atIndex:1]; [e setBuffer:into offset:0 atIndex:2]; });
    }
    std::vector<uint8_t> what(int scene, double t, double before, double after, id<MTLTexture> into)
    {
        const Shot s = shot(scene, t, aspect), b = shot(scene, before, aspect), a = shot(scene, after, aspect);
        Cam c = s.cam, B = b.cam, A = a.cam;
        id<MTLBuffer> w = prims(s), wb = prims(b), wa = prims(a);
        go(classes, into, ^(id<MTLComputeCommandEncoder> e) { [e setTexture:into atIndex:0]; [e setBytes:&c length:sizeof c atIndex:0]; [e setBuffer:w offset:0 atIndex:1]; [e setBytes:&B length:sizeof B atIndex:2]; [e setBuffer:wb offset:0 atIndex:3]; [e setBytes:&A length:sizeof A atIndex:4]; [e setBuffer:wa offset:0 atIndex:5]; });
        std::vector<uint8_t> k(W * H);
        [into getBytes:k.data() bytesPerRow:W fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0];
        return k;
    }
};

static float halton(int i, int b) { float f = 1, r = 0; for (; i; i /= b) { f /= b; r += f * (i % b); } return r; }
