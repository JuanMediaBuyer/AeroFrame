// SPDX-License-Identifier: GPL-3.0-or-later
// The steps of redstone-net.h in a Metal 4 command buffer: the same programs, on the same memory, in the same order, on the title's own queue.
//
// HybridMac (redstone-net.h) puts them into a Metal 3 command buffer. Here the title's work goes out on a Metal 4 queue, and every picture that crossed to a
// Metal 3 queue and back stood still for up to four seconds now and then: that is why FSR 4 runs in line (mtl4-cmd-submit.h), and so does this.
// Nothing is tracked on a Metal 4 queue. Between two steps the encoder waits for what the one before wrote, as a serial encoder does by itself;
// what comes from outside is the caller's to wait for (`before`), and what follows waits for this encoder's fence.
#pragma once
#include "redstone-net.h"
#import <Metal/Metal.h>

struct API_AVAILABLE(macos(26.0)) RS4 {
    enum { TURNS = 8, ROOM = 4096 };             // pictures on their way at once, and the bytes each has for its own numbers
    __strong id<MTL4ArgumentTable> table = nil;
    __strong id<MTLResidencySet> set = nil;      // all of the network's own memory: a command buffer names it, so it is held only while pictures are made
    __strong id<MTLBuffer> ring = nil;
    unsigned turn = 0;
    size_t used = 0;
    uint64_t put(const void *bytes, size_t length)
    {
        const size_t at = (used + 255) & ~size_t(255);
        if (at + length > ROOM) return 0;
        used = at + length;
        memcpy(static_cast<char *>(ring.contents) + size_t(turn) * ROOM + at, bytes, length);
        return ring.gpuAddress + size_t(turn) * ROOM + at;
    }
};

// Everything the pictures need beside the network itself. `more`: what the caller's own steps use.
API_AVAILABLE(macos(26.0))
inline RS4 *rs4_open(RSNet *net, NSArray<id<MTLAllocation>> *more, char *why, size_t n)
{
    using namespace rsnet;
    auto r = std::make_unique<RS4>();
    NSError *error = nil;
    id<MTLDevice> device = net->device;
    MTL4ArgumentTableDescriptor *d = [MTL4ArgumentTableDescriptor new];
    d.maxBufferBindCount = 31;
    d.maxTextureBindCount = SLOTS;
    d.maxSamplerStateBindCount = 16;
    d.initializeBindings = YES;
    d.label = @"Redstone";
    r->table = [device newArgumentTableWithDescriptor:d error:&error];
    MTLResidencySetDescriptor *s = [MTLResidencySetDescriptor new];
    s.label = @"Redstone";
    if (r->table) r->set = [device newResidencySetWithDescriptor:s error:&error];
    r->ring = [device newBufferWithLength:RS4::TURNS * RS4::ROOM options:MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked];
    if (!r->table || !r->set || !r->ring) { say(why, n, "no argument table or residency set: " + string_of(error)); return nullptr; }
    r->ring.label = @"Redstone numbers";
    for (id<MTLBuffer> b : net->buffers) if (b) [r->set addAllocation:b];
    for (id<MTLBuffer> b : net->consts) [r->set addAllocation:b];
    for (id<MTLTexture> t : net->textures) if (t) [r->set addAllocation:t];
    [r->set addAllocation:r->ring];
    for (id<MTLAllocation> m in more) [r->set addAllocation:m];
    [r->set commit];
    return r.release();
}
inline void rs4_close(RS4 *r) API_AVAILABLE(macos(26.0)) { if (r) { [r->set endResidency]; delete r; } }

// What a name of the plan stands for in this picture.
inline id<MTLTexture> rs4_texture(const RSNet *net, const RSInput *in, unsigned i)
{
    using namespace rsnet;
    switch (i) {
        case Color: return in->color;
        case ColorBefore: return in->color_before;
        case Depth: return in->depth;
        case DepthBeforeFull: return in->depth_before;
        case Motion: return in->motion;
        case Output: return in->output;
        default: return net->textures[i];
    }
}

// Everything of a picture that can fail before its first encoder. nil: good. numbers, cameras: where its own numbers lie, until as many pictures as RS4 has turns have followed.
API_AVAILABLE(macos(26.0))
inline const char *rs4_begin(RSNet *net, RS4 *r, const RSInput *in, const RSFrame *frame, RSStart &start, std::vector<uint64_t> &numbers, uint64_t &cameras)
{
    if (const char *what = rs_start(net, in, frame, start)) return what;
    r->turn = (r->turn + 1) % RS4::TURNS;
    r->used = 0;
    numbers.clear();
    for (const auto &one : start.numbers) numbers.push_back(r->put(one.data(), one.size()));
    cameras = in->camera ? in->camera.gpuAddress : r->put(&start.cameras, sizeof start.cameras);
    return std::count(numbers.begin(), numbers.end(), 0ull) || !cameras ? "the numbers of a picture take more room than there is" : nullptr;
}

// The steps from `s` up to `end`, each waiting for the one before. Nothing in here may fail. texture: what a number of the plan's stands for.
template <typename Look>
API_AVAILABLE(macos(26.0))
inline void rs4_put(const RSNet *net, const std::vector<__strong id<MTLComputePipelineState>> &programs, const rsnet::Step *s, const rsnet::Step *end,
                    id<MTL4ComputeCommandEncoder> e, id<MTL4ArgumentTable> table, const Look &texture, const std::vector<uint64_t> &numbers, uint64_t cameras,
                    bool own, bool cancel_jitter, void (^each)(id<MTL4ComputeCommandEncoder>, const char *))
{
    using namespace rsnet;
    // What a slot of the table holds stays there from step to step: only what changes is said.
    uint64_t held[SLOTS] = {};
    const void *pictures[SLOTS] = {}, *pipeline = nullptr;
    int sampler[16];
    std::fill_n(sampler, 16, -1);
    bool any = false;
    for (; s != end; s++) {
        if (s->when == History ? !own : s->when == First ? own : false) continue;
        if (any) [e barrierAfterEncoderStages:MTLStageDispatch beforeEncoderStages:MTLStageDispatch visibilityOptions:MTL4VisibilityOptionDevice];
        any = true;
        if (each) each(e, s->at.c_str());
        id<MTLComputePipelineState> run = programs[size_t(cancel_jitter && s->jitter >= 0 ? s->jitter : s->run)];
        if (pipeline != (__bridge const void *)run) { [e setComputePipelineState:run]; pipeline = (__bridge const void *)run; }
        for (const Bind &b : s->binds) {
            uint64_t at = 0;
            switch (b.kind) {
                case Texture: {
                    id<MTLTexture> t = texture(b.which);
                    if (pictures[b.slot] != (__bridge const void *)t) { [table setTexture:t.gpuResourceID atIndex:b.slot]; pictures[b.slot] = (__bridge const void *)t; }
                    continue;
                }
                case Sampler:
                    if (sampler[b.slot] != b.which) { [table setSamplerState:net->samplers[b.which].gpuResourceID atIndex:b.slot]; sampler[b.slot] = b.which; }
                    continue;
                case Frame: at = numbers[b.which]; break;
                case Const: at = net->consts[b.which].gpuAddress; break;
                case Buffer: at = b.which == Camera ? cameras : net->buffers[b.which].gpuAddress + b.offset; break;
            }
            if (held[b.slot] != at) { [table setAddress:at atIndex:b.slot]; held[b.slot] = at; }
        }
        if (s->how == Groups) [e dispatchThreadgroups:s->groups threadsPerThreadgroup:s->threads];
        else if (s->how == Grid) [e dispatchThreads:s->groups threadsPerThreadgroup:s->threads];
        else [e dispatchThreadgroupsWithIndirectBuffer:net->buffers[s->lists].gpuAddress + s->lists_at threadsPerThreadgroup:s->threads];
    }
}

// As rs_encode, into a Metal 4 command buffer. `in`: color_before has to be there, fence is not used; all of it is resident on the queue.
// before: what the first step waits for (the caller's fences and barriers). prelude: the caller's own steps ahead, each followed by a barrier of its own.
// The encoder signals `done` at its end. each: called ahead of every step and once behind the last, for measuring; nil in play.
API_AVAILABLE(macos(26.0))
inline int rs4_encode(RSNet *net, RS4 *r, id<MTL4CommandBuffer> commands, const RSInput *in, const RSFrame *frame, id<MTLFence> done,
                      void (^before)(id<MTL4ComputeCommandEncoder>), void (^prelude)(id<MTL4ComputeCommandEncoder>, id<MTL4ArgumentTable>, RS4 *),
                      void (^each)(id<MTL4ComputeCommandEncoder>, const char *), char *why, size_t n)
{
    using namespace rsnet;
    const auto refuse = [&](const char *what) { say(why, n, what); return -1; };
    if (!net || !r || !in || !frame || !commands || !in->color_before) return refuse("no command buffer or no picture before");
    RSStart start;
    std::vector<uint64_t> numbers;
    uint64_t cameras = 0;
    if (const char *what = rs4_begin(net, r, in, frame, start, numbers, cameras)) return refuse(what);
    [commands useResidencySet:r->set];
    id<MTL4ComputeCommandEncoder> e = [commands computeCommandEncoder];
    if (!e) return refuse("the command buffer takes no more work");

    // Nothing below may fail.
    e.label = @"Redstone";
    if (before) before(e);
    [e setArgumentTable:r->table];
    const auto barrier = [&] {
        [e barrierAfterEncoderStages:MTLStageDispatch beforeEncoderStages:MTLStageDispatch visibilityOptions:MTL4VisibilityOptionDevice];
    };
    if (prelude) { prelude(e, r->table, r); barrier(); }
    const auto texture = [&](unsigned i) { return rs4_texture(net, in, i); };
    const auto &steps = net->way.steps;
    rs4_put(net, net->programs, steps.data(), steps.data() + steps.size(), e, r->table, texture, numbers, cameras, start.own, frame->cancel_jitter, each);
    if (each) { barrier(); each(e, nullptr); }
    if (done) [e updateFence:done afterEncoderStages:MTLStageDispatch];
    [e endEncoding];
    rs_finish(net, frame);
    return start.reset ? 0 : 1;
}
