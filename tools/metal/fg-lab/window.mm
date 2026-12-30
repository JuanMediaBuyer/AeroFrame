// SPDX-License-Identifier: GPL-3.0-or-later
// The whole way of a picture through the built bridge, in a window and without the title: upscale, frame generation, the interface's plane, the display
// (window.sh). Every way to make pictures runs in turn in one process, changed as the settings menu changes it. Told for each: the pictures handed over and
// those that were on the screen, how even they came, how long a real one took to get there, the GPU's time, the memory, and whether the interface
// is the same to the last bit in a made picture and a real one.
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#include <atomic>
#include <cmath>
#include <dlfcn.h>
#include <mach/mach_time.h>
#include <mutex>
#include "painter.h"
typedef uint64_t u64;
#include "bridge-args.h" // from tools/macos/metal-bridge.sh, by window.sh

static double seconds() { static mach_timebase_info_data_t b; if (!b.denom) mach_timebase_info(&b); return double(mach_absolute_time()) * b.numer / b.denom * 1e-9; }

struct Shown { u64 frame; double at; bool read; };   // the frame as it was read from the picture itself (MARK_X); `read`: before the layer gave the texture out again
static std::mutex lock;
static std::vector<Shown> shown;                    // every drawable, in the order they were asked for
static std::vector<double> asked;                   // when each frame was handed over
static std::atomic<int64_t> keep_from{-1};
enum { MARK_X = 1890, MARK_Y = 1050, MARK = 24 };   // a square in the interface's colour of the frame's number
static NSMutableArray<id<MTLTexture>> *kept;        // copies of the drawables of the frames wanted
static NSMutableArray<NSNumber *> *kept_nth;
static id<MTLCommandQueue> copies;
static std::vector<std::pair<const void *, size_t>> holders; // which drawable has which texture of the layer's

// One pixel of `t`, by a draw: the scene is all compute, and a copy would wait behind it until the texture is somebody else's.
static u64 number_at(id<MTLTexture> t, NSUInteger x, NSUInteger y)
{
    static id<MTLRenderPipelineState> one;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        id<MTLLibrary> l = [dev newLibraryWithSource:@"#include <metal_stdlib>\nusing namespace metal;\n"
            "vertex float4 v(uint i [[vertex_id]]) { return float4(i == 1 ? 3 : -1, i == 2 ? 3 : -1, 0, 1); }\n"
            "fragment float4 f(texture2d<float, access::read> t [[texture(0)]], constant uint2 &at [[buffer(0)]]) { return t.read(at); }" options:nil error:nil];
        MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
        d.vertexFunction = [l newFunctionWithName:@"v"]; d.fragmentFunction = [l newFunctionWithName:@"f"];
        d.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
        one = [dev newRenderPipelineStateWithDescriptor:d error:nil];
    });
    MTLTextureDescriptor *c = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm width:1 height:1 mipmapped:NO];
    c.usage = MTLTextureUsageRenderTarget; c.storageMode = MTLStorageModeShared;
    id<MTLTexture> to = [dev newTextureWithDescriptor:c];
    MTLRenderPassDescriptor *p = [MTLRenderPassDescriptor renderPassDescriptor];
    p.colorAttachments[0].texture = to; p.colorAttachments[0].loadAction = MTLLoadActionDontCare; p.colorAttachments[0].storeAction = MTLStoreActionStore;
    id<MTLCommandBuffer> b = [copies commandBuffer];
    id<MTLRenderCommandEncoder> e = [b renderCommandEncoderWithDescriptor:p];
    const uint32_t at[2] = { uint32_t(x), uint32_t(y) };
    [e setRenderPipelineState:one]; [e setFragmentTexture:t atIndex:0]; [e setFragmentBytes:at length:sizeof at atIndex:0];
    [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3]; [e endEncoding]; [b commit]; [b waitUntilCompleted];
    uint8_t bgra[4]; [to getBytes:bgra bytesPerRow:4 fromRegion:MTLRegionMake2D(0, 0, 1, 1) mipmapLevel:0];
    return bgra[2] | u64(bgra[1]) << 8 | u64(bgra[0]) << 16;
}

@interface Glass : CAMetalLayer @end
@implementation Glass
- (id<CAMetalDrawable>)nextDrawable
{
    id<CAMetalDrawable> d = [super nextDrawable];
    if (!d) return d;
    size_t mine;
    {
        std::lock_guard<std::mutex> hold(lock);
        mine = shown.size(); shown.push_back({ 0, 0, false });
        const void *t = (__bridge const void *)d.texture;
        auto h = holders.begin(); while (h != holders.end() && h->first != t) h++;
        if (h == holders.end()) holders.push_back({ t, mine }); else h->second = mine;
    }
    [d addPresentedHandler:^(id<MTLDrawable> p) {
        if (!(p.presentedTime > 0)) return;
        id<MTLTexture> t = ((id<CAMetalDrawable>)p).texture;
        const double k = std::min(double(t.width) / int(W), double(t.height) / int(H)), ox = (t.width - int(W) * k) / 2, oy = (t.height - int(H) * k) / 2;
        const u64 frame = number_at(t, NSUInteger(ox + MARK_X * k), NSUInteger(oy + MARK_Y * k));
        {
            std::lock_guard<std::mutex> hold(lock);
            bool ours = false;
            for (auto &h : holders) if (h.first == (__bridge const void *)t) ours = h.second == mine;
            shown[mine] = { frame, p.presentedTime, ours };
        }
        if (keep_from < 0 || int64_t(frame) < keep_from || int64_t(frame) >= keep_from + 8) return;
        MTLTextureDescriptor *c = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:t.pixelFormat width:t.width height:t.height mipmapped:NO];
        c.storageMode = MTLStorageModeShared;
        id<MTLTexture> to = [dev newTextureWithDescriptor:c];
        id<MTLCommandBuffer> b = [copies commandBuffer];
        id<MTLBlitCommandEncoder> e = [b blitCommandEncoder];
        [e copyFromTexture:t toTexture:to]; [e endEncoding]; [b commit]; [b waitUntilCompleted];
        std::lock_guard<std::mutex> hold(lock);
        for (auto &h : holders) if (h.first == (__bridge const void *)t && h.second == mine && shown[mine].read) { [kept addObject:to]; [kept_nth addObject:@(mine)]; }
    }];
    return d;
}
@end
@interface View : NSView @end
@implementation View
- (CALayer *)makeBackingLayer { Glass *g = [Glass layer]; g.device = dev; g.contentsScale = 2; return g; }
- (BOOL)wantsUpdateLayer { return YES; }
@end
static NSWindow *window;
static View *view;

// The part of winemac the bridge asks for its window.
struct Data { char pad[24]; void *view; } data_;
static void *get_data(void *) { data_.view = (__bridge void *)view; return &data_; }
static void release_data(void *) {}
static void *metal_view(void *v, void *) { return v; }
static void *metal_layer(void *v) { return (__bridge void *)((__bridge NSView *)v).layer; }
static void on_main(dispatch_block_t b) { if (NSThread.isMainThread) b(); else dispatch_sync(dispatch_get_main_queue(), b); }
extern "C" { extern __attribute__((visibility("default"))) void *macdrv_functions[10]; }
void *macdrv_functions[10] = { nullptr, (void *)get_data, (void *)release_data, nullptr, nullptr, nullptr, (void *)metal_view, (void *)metal_layer, nullptr, (void *)on_main };

static u64 bits(float v) { uint32_t u; memcpy(&u, &v, 4); return u; }
static u64 two(float a, float b) { return bits(a) | bits(b) << 32; }
static void save(id<MTLTexture> t, const std::string &to)
{
    const size_t w = t.width, h = t.height;
    std::vector<uint8_t> p(w * h * 4);
    [t getBytes:p.data() bytesPerRow:w * 4 fromRegion:MTLRegionMake2D(0, 0, w, h) mipmapLevel:0];
    CGColorSpaceRef s = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef c = CGBitmapContextCreate(p.data(), w, h, 8, w * 4, s, CGBitmapInfo(uint32_t(kCGImageAlphaNoneSkipFirst) | uint32_t(kCGBitmapByteOrder32Little)));
    CGImageRef i = CGBitmapContextCreateImage(c);
    CGImageDestinationRef d = CGImageDestinationCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:@(to.c_str())], CFSTR("public.png"), 1, nil);
    CGImageDestinationAddImage(d, i, nil); CGImageDestinationFinalize(d);
    CFRelease(d); CGImageRelease(i); CGContextRelease(c); CGColorSpaceRelease(s);
}
static bool interface_at(int x, int y)              // a map and rows of thin letters, in pixels of 1920x1080
{
    const int dx = x - 250, dy = y - 850, r = dx * dx + dy * dy;
    if (r < 150 * 150) return true;
    return x > 1500 && x < 1860 && y > 60 && y < 200 && (y - 60) % 28 < 14 && (x / 3 + y / 5) % 3;
}

// The title's mark over somebody's head: an arrow that goes a constant way each picture, in a band of the interface nothing else is in.
enum { BAND_X = 280, BAND_Y = 300, BAND_W = 1000, BAND_H = 100 };
static double arrow_x(u64 frame, double dt) { return BAND_X + 40 + std::fmod(double(frame) * dt * 240, 900.); }
static double arrow_seen(const std::vector<uint32_t> &p, size_t w, double k, double ox, double oy) // its middle, in the interface's pixels
{
    double sum = 0, n = 0;
    for (size_t y = size_t(oy + BAND_Y * k); y < size_t(oy + (BAND_Y + BAND_H) * k); y++) for (size_t x = size_t(ox + BAND_X * k); x < size_t(ox + (BAND_X + BAND_W) * k); x++) {
        const uint32_t c = p[y * w + x];
        if ((c >> 16 & 255) > 225 && (c >> 8 & 255) < 60 && (c & 255) > 225) { sum += (x + .5 - ox) / k; n++; }
    }
    return n > 100 ? sum / n : -1;
}

struct Way { const char *name; u64 value; };
static int play(const char *library, double fps, double each, int load, const std::string &out)
{
    void *lib = dlopen(library, RTLD_NOW | RTLD_LOCAL);
    if (!lib) { fprintf(stderr, "%s\n", dlerror()); return 1; }
    typedef uint32_t (*Call)(void *);
    Call *calls = (Call *)dlsym(lib, "__wine_unix_call_funcs");
    static _Atomic(u64) done_, errors, gpu;
    static init_args ia; ia.abi = ABI; ia.completion = u64(&done_); ia.errors = u64(&errors); ia.gpu_ns = u64(&gpu);
    if (calls[0](&ia) || !ia.ok) { fprintf(stderr, "init: %s\n", ia.err); return 1; }
    layer_args la = {}; la.hwnd = 1;
    if (calls[2](&la) || !la.ok) { fprintf(stderr, "layer: %s\n", la.err); return 1; }
    on_main(^{ ((CAMetalLayer *)view.layer).framebufferOnly = NO; });
    const int gw = getenv("RENDER_W") ? atoi(getenv("RENDER_W")) : 882, gh = getenv("RENDER_H") ? atoi(getenv("RENDER_H")) : 496;
    const auto texture = [&](u64 format, u64 w, u64 h) {
        texture_args t = {}; t.type = 2; t.format = format; t.width = w; t.height = h; t.depth = t.layers = t.levels = t.samples = 1; t.usage = 7; t.storage = 2;
        if (calls[9](&t) || !t.ok) { fprintf(stderr, "no texture\n"); exit(1); }
        return t.handle;
    };
    const u64 colour = texture(115, gw, gh), depth = texture(55, gw, gh), motion = texture(65, gw, gh), plane_ = texture(70, W, H), overlays[3] = { texture(70, W, H), texture(70, W, H), texture(70, W, H) };
    const auto obj = [](u64 h) { return (__bridge id<MTLTexture>)(void *)h; };

    NSError *error = nil;
    Painter p; p.q = [dev newCommandQueue]; p.cache = out; copies = [dev newCommandQueue];
    id<MTLLibrary> shaders = [dev newLibraryWithSource:@(SCENE) options:nil error:&error];
    const auto pipe = [&](NSString *n) { NSError *e = nil; return [dev newComputePipelineStateWithFunction:[shaders newFunctionWithName:n] error:&e]; };
    p.colour = pipe(@"colour"); p.guide = pipe(@"guide");
    {   // the interface, once
        std::vector<uint32_t> px(W * H);
        for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) px[y * W + x] = interface_at(x, y) ? 0xFF000000u | uint32_t((x * 7) & 255) << 16 | uint32_t((y * 5) & 255) << 8 | uint32_t((x ^ y) & 255) : 0;
        id<MTLBuffer> b = [dev newBufferWithBytes:px.data() length:px.size() * 4 options:0];
        id<MTLCommandBuffer> c = [p.q commandBuffer]; id<MTLBlitCommandEncoder> e = [c blitCommandEncoder];
        for (u64 overlay : overlays) [e copyFromBuffer:b sourceOffset:0 sourceBytesPerRow:W * 4 sourceBytesPerImage:W * H * 4 sourceSize:MTLSizeMake(W, H, 1) toTexture:obj(overlay) destinationSlice:0 destinationLevel:0 destinationOrigin:MTLOriginMake(0, 0, 0)];
        [e endEncoding]; [c commit]; [c waitUntilCompleted];
    }
    std::vector<Way> ways;
    for (const char *w = getenv("WAYS") ?: "013"; *w; w++) ways.push_back({ *w == '0' ? "Off" : *w == '1' ? "MetalFX" : "Redstone", u64(*w - '0') });
    u64 frame = 0;
    int bad = 0;
    const double dt = 1 / (fps > 0 ? fps : 26);
    printf("%-9s %6s %6s %6s %7s %7s %7s %7s %8s %8s %8s %8s %8s\n", "", "real", "made", "seen", "gap ms", "+-", "P95", "never", "late ms", "P95", "GPU ms", "MiB", "scene ms");
    for (const Way &way : ways) {
        panel_args pa = {}; pa.op = 2; pa.slot = 0; pa.value = way.value;
        calls[18](&pa);
        if (pa.value != way.value) { printf("%s: the bridge answers %llu\n", way.name, pa.value); bad++; }
        double began = seconds(), next = began, from = 0; u64 first = 0, gpu0 = 0;
        const u64 base = frame;                     // every way shows the same drive, and its pictures kept are of the same moment
        keep_from = int64_t(base) + (getenv("KEEP_AT") ? atoi(getenv("KEEP_AT")) : 50);
        size_t shown0 = 0; double own = 0;
        const double warm = getenv("WARM") ? atof(getenv("WARM")) : 3;
        for (;;) @autoreleasepool {
            const double now = seconds();
            if (!from && now - began > warm) { from = now; first = frame; gpu0 = gpu; std::lock_guard<std::mutex> hold(lock); shown0 = shown.size(); }
            if (from && now - from > each) break;
            const double t = .15 + ((frame - base) % 200) * dt;
            const simd_float2 jitter = { halton(int(frame % 32) + 1, 2) - .5f, halton(int(frame % 32) + 1, 3) - .5f };
            const Shot s = shot(0, t, p.aspect), S = shot(0, t - dt, p.aspect);
            Cam c = s.cam, C = S.cam; c.jitter = jitter; c.samples = 1; c.first = 0;
            id<MTLBuffer> w = p.prims(s), o = p.prims(S);
            id<MTLCommandBuffer> cb = [p.q commandBuffer];
            for (int i = 0; i <= load; i++) {       // the title's own work, before the upscale
                id<MTLComputeCommandEncoder> e = [cb computeCommandEncoder];
                [e setComputePipelineState:p.colour]; [e setTexture:obj(colour) atIndex:0]; [e setBytes:&c length:sizeof c atIndex:0]; [e setBuffer:w offset:0 atIndex:1];
                [e dispatchThreads:MTLSizeMake(gw, gh, 1) threadsPerThreadgroup:MTLSizeMake(8, 8, 1)]; [e endEncoding];
            }
            const u64 overlay = overlays[frame % 3];
            const uint32_t number = 0xFF000000u | uint32_t(frame & 0xFFFFFF);
            std::vector<uint32_t> square(MARK * MARK, number);
            id<MTLBuffer> sq = [dev newBufferWithBytes:square.data() length:square.size() * 4 options:0];
            id<MTLBlitCommandEncoder> m = [cb blitCommandEncoder];
            [m copyFromBuffer:sq sourceOffset:0 sourceBytesPerRow:MARK * 4 sourceBytesPerImage:MARK * MARK * 4 sourceSize:MTLSizeMake(MARK, MARK, 1) toTexture:obj(overlay)
                destinationSlice:0 destinationLevel:0 destinationOrigin:MTLOriginMake(MARK_X - MARK / 2, MARK_Y - MARK / 2, 0)];
            std::vector<uint32_t> band(BAND_W * BAND_H, 0);
            const double ax = arrow_x(frame, dt) - BAND_X;
            for (int y = 0; y < 40; y++) for (int x = 0; x < BAND_W; x++) { const double in = .5 * (40 - y) * .75 + .5 - std::abs(x + .5 - ax); if (in > 0) band[size_t((y + 30) * BAND_W + x)] = uint32_t(std::min(1., in) * 255) << 24 | 0xFF00FF; }
            id<MTLBuffer> bb = [dev newBufferWithBytes:band.data() length:band.size() * 4 options:0];
            [m copyFromBuffer:bb sourceOffset:0 sourceBytesPerRow:BAND_W * 4 sourceBytesPerImage:BAND_W * BAND_H * 4 sourceSize:MTLSizeMake(BAND_W, BAND_H, 1) toTexture:obj(overlay)
                destinationSlice:0 destinationLevel:0 destinationOrigin:MTLOriginMake(BAND_X, BAND_Y, 0)];
            [m endEncoding];
            id<MTLComputeCommandEncoder> e = [cb computeCommandEncoder];
            [e setComputePipelineState:p.guide]; [e setTexture:obj(depth) atIndex:0]; [e setTexture:obj(motion) atIndex:1]; [e setBytes:&c length:sizeof c atIndex:0]; [e setBuffer:w offset:0 atIndex:1];
            [e setBytes:&C length:sizeof C atIndex:2]; [e setBuffer:o offset:0 atIndex:3];
            [e dispatchThreads:MTLSizeMake(gw, gh, 1) threadsPerThreadgroup:MTLSizeMake(8, 8, 1)]; [e endEncoding];
            [cb commit]; [cb waitUntilCompleted];
            if (from) own += (cb.GPUEndTime - cb.GPUStartTime) * 1e3;

            // K_TEMPORAL_UPSCALE as the title gives it: its jitter is against where the sample lay.
            const float sign = getenv("WRONG_JITTER") ? 1 : -1;
            u64 q[16] = { 28ull | 16ull << 16, colour, depth, motion, 0, 0, plane_, u64(gw) | u64(gh) << 32, u64(W) | u64(H) << 32, u64(gw) | u64(gh) << 32, two(sign * jitter.x, sign * jitter.y),
                two(1, 1), two(1, 0), ((frame - base) % 200 == 0 ? 1ull << 16 : 0) | 0x8ull, two(.1f, 10000), two(float(2 * std::atan(double(c.tan.y)) * 180 / M_PI), float(dt)) };
            submit_args sa = {}; sa.stream = u64(q); sa.words = 16;
            if (calls[7](&sa) || !sa.ok) { printf("submit refused at %llu\n", sa.bad); return 1; }
            { std::lock_guard<std::mutex> hold(lock); asked.push_back(seconds()); }
            present_args r = {}; r.frame = frame; r.refit = frame == 0; r.texture = plane_; r.overlay = overlay;
            calls[3](&r);
            wait_args wa = {}; wa.serial = sa.serial; wa.timeout_ms = 5000; calls[8](&wa);
            frame++;
            if (fps > 0) { next += dt; const double left = next - seconds(); if (left > 0) usleep(useconds_t(left * 1e6)); else next = seconds(); }
        }
        const double span = seconds() - from;
        usleep(300000);
        std::vector<double> at, late; double made = 0, pairs = 0, all = 0; int never = 0;
        {
            std::lock_guard<std::mutex> hold(lock);
            for (size_t i = shown0; i < shown.size(); i++) {
                // The made one comes first, with the same interface as the title's own behind it.
                size_t j = i + 1; while (j < shown.size() && !(shown[j].at > 0)) j++;
                if (!(shown[i].at > 0)) { never++; continue; }
                at.push_back(shown[i].at); all++;
                if (j >= shown.size() || !shown[i].read || !shown[j].read) continue;
                const bool twin = shown[j].frame == shown[i].frame;
                pairs++; made += twin;
                if (!twin && shown[i].frame < asked.size()) late.push_back((shown[i].at - asked[shown[i].frame]) * 1e3);
            }
        }
        if (pairs) made *= all / pairs;
        if (pairs < all * .8) printf("          only %.0f of %.0f pictures read in time\n", pairs, all);
        std::sort(at.begin(), at.end()); std::sort(late.begin(), late.end());
        std::vector<double> gaps; double sum = 0, squares = 0, wait = 0;
        for (size_t i = 1; i < at.size(); i++) { gaps.push_back((at[i] - at[i - 1]) * 1e3); sum += gaps.back(); squares += gaps.back() * gaps.back(); }
        std::sort(gaps.begin(), gaps.end()); for (double l : late) wait += l;
        const double mean = gaps.empty() ? 0 : sum / gaps.size(), off = gaps.empty() ? 0 : std::sqrt(std::max(0., squares / gaps.size() - mean * mean));
        const auto p95 = [](const std::vector<double> &v) { return v.empty() ? 0 : v[size_t(.95 * (v.size() - 1))]; };
        const double frames = double(frame - first);
        printf("%-9s %6.1f %6.1f %6.1f %7.1f %7.1f %7.1f %7d %8.1f %8.1f %8.2f %8.0f %8.1f\n", way.name, frames / span, made / span, at.size() / span, mean, off, p95(gaps), never,
               late.empty() ? 0 : wait / late.size(), p95(late), double(u64(gpu) - gpu0) / frames * 1e-6, dev.currentAllocatedSize / 1048576.0, own / frames);
        fflush(stdout);
        std::lock_guard<std::mutex> hold(lock);
        // The interface in a made picture and in the real one behind it.
        if (kept.count >= 2) {
            std::vector<std::pair<long, id<MTLTexture>>> pics;
            for (NSUInteger i = 0; i < kept.count; i++) pics.push_back({ kept_nth[i].longValue, kept[i] });
            std::sort(pics.begin(), pics.end(), [](auto &a, auto &b) { return a.first < b.first; });
            size_t n = 0;                           // a made one with its real one, else (none made) the first two
            for (size_t i = 0; i + 1 < pics.size(); i++) if (shown[pics[i].first].frame == shown[pics[i + 1].first].frame) { n = i; break; }
            id<MTLTexture> a = pics[n].second, b = pics[n + 1].second;
            const size_t w = a.width, h = a.height; std::vector<uint32_t> A(w * h), B(w * h);
            [a getBytes:A.data() bytesPerRow:w * 4 fromRegion:MTLRegionMake2D(0, 0, w, h) mipmapLevel:0]; [b getBytes:B.data() bytesPerRow:w * 4 fromRegion:MTLRegionMake2D(0, 0, w, h) mipmapLevel:0];
            const double k = std::min(double(w) / int(W), double(h) / int(H)), ox = (w - int(W) * k) / 2, oy = (h - int(H) * k) / 2;
            u64 inside = 0, differ = 0, other = 0, rest = 0;
            for (size_t y = 0; y < h; y++) for (size_t x = 0; x < w; x++) {
                const double X = (x + .5 - ox) / k, Y = (y + .5 - oy) / k;
                if (X < 4 || Y < 4 || X > W - 4 || Y > H - 4) continue;
                bool all = true, none = true;
                for (int j = -2; j <= 2; j++) for (int i = -2; i <= 2; i++) { const bool in = interface_at(int(X) + i, int(Y) + j); all = all && in; none = none && !in; }
                const bool same = (A[y * w + x] & 0xFFFFFF) == (B[y * w + x] & 0xFFFFFF);
                if (all) { inside++; differ += !same; } else if (none && Y > 200) { rest++; other += !same; }
            }
            printf("          interface: %llu of %llu pixels differ between two pictures in a row, %.0f %% of the others\n", differ, inside, rest ? 100. * other / rest : 0);
            if (differ) bad++;
            const double here = arrow_seen(A, w, k, ox, oy), there = arrow_seen(B, w, k, ox, oy);
            if (way.value && here >= 0 && there >= 0)
                printf("          a mark that goes %.2f pixels a picture is %.2f behind the next real one in the made one (half way: %.2f)\n", 240 * dt, there - here, 120 * dt);
            if (getenv("KEEP")) for (auto &q : pics) save(q.second, out + "/" + way.name + "-" + std::to_string(q.first - pics[0].first) + ".png");
        }
        [kept removeAllObjects]; [kept_nth removeAllObjects];
    }
    if (u64(errors)) { printf("%llu GPU errors\n", u64(errors)); bad++; }
    return bad;
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        if (argc < 6) { fprintf(stderr, "window <bridge> <title's rate, 0: as fast as it goes> <seconds each> <load> <folder>\n"); return 2; }
        dev = MTLCreateSystemDefaultDevice();
        kept = [NSMutableArray new]; kept_nth = [NSMutableArray new];
        [NSApplication sharedApplication]; [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 1280, 800) styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
        view = [[View alloc] initWithFrame:NSMakeRect(0, 0, 1280, 800)]; view.wantsLayer = YES;
        window.contentView = view; window.level = NSFloatingWindowLevel; [window center]; [window orderFrontRegardless];
        const std::string library = argv[1], out = argv[5]; const double fps = atof(argv[2]), each = atof(argv[3]); const int load = atoi(argv[4]);
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INTERACTIVE, 0), ^{ const int r = play(library.c_str(), fps, each, load, out); fflush(stdout); _exit(r ? 1 : 0); });
        [NSApp run];
    }
}
