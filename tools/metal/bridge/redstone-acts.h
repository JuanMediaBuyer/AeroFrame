// SPDX-License-Identifier: GPL-3.0-or-later
// AMD Redstone with both networks on the Neural Engine: what the graphics chip does ahead of them, between them and behind them, in Metal 4.
//
// The three acts and the plan that names their steps are HybridMac's (bobaknabe, redstone-net.h and neural_text.py, 11ccd1d7; the idea and the first working
// version: 6e656f73, its issue 73). Written anew for WinMac on 30 December 2026, for Metal 4 and beside a net that stays as it is: the first act goes into the title's own
// command buffer in place of the whole network, the other two go to the display queue, on the thread that hands pictures over (fg-late.h). The title's queue
// already waits there until the pictures before are drawn, so nothing new waits for anything.
#pragma once
#include "redstone-far.h"
#include "redstone-mtl4.h"

namespace rsnet {

enum { ACTS = 3, SURFACES = rsfar::SURFACES };
inline const char *surface_name(int i)
{
    static const char *const all[SURFACES] = { "neural_pictures", "neural_way", "neural_warped", "neural_shares" };
    return all[i];
}

// neural/WIDTHxHEIGHT/plan.json. It names the pictures, buffers and numbers of the plan it was made for, so it counts with that one alone (`of`). way: gets the steps,
// behind the programs it already has.
inline bool read_acts(NSData *data, const Plan &plan, const std::string &of, const rsfar::Surface *surfaces, Way &way, size_t end[ACTS],
                      std::map<std::string, Source> &sources, std::string &why)
{
    Reader r;
    NSDictionary *d = r.dict(data.length ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil, "the plan for the Neural Engine");
    if (r.good()) r.number(d[@"v"], "its version", 1, 1);
    if (r.good() && r.word(d[@"of"], "what it belongs to") != of) r.bad("it was made for another plan.json");
    const auto two = [&](id x, const char *what, unsigned &a, unsigned &b) {
        NSArray *l = r.list(x, what, 2, 2);
        if (l.count == 2) { a = r.number(l[0], what, 1, 16384); b = r.number(l[1], what, 1, 16384); }
    };
    unsigned w = 0, h = 0;
    two(d[@"display"], "its size", w, h);
    if (r.good() && (w != plan.w || h != plan.h)) r.bad(text("it is for %ux%u", w, h));
    std::vector<std::string> textures = texture_names(plan);
    for (int i = 0; i < SURFACES; i++) {
        two(r.dict(d[@"surfaces"], "its surfaces")[@(surface_name(i))], surface_name(i), w, h);
        if (r.good() && (w != surfaces[i].w || h != surfaces[i].h)) r.bad(text("%s is %ux%u and not %ux%u", surface_name(i), surfaces[i].w, surfaces[i].h, w, h));
        if (find(textures, surface_name(i)) >= 0) r.bad("a name of ours is taken: " + std::string(surface_name(i)));
        textures.push_back(surface_name(i));
    }
    Plan p = plan;
    NSDictionary *own = r.dict(d[@"sources"], "its sources");
    for (id name in in_order(own)) {
        NSDictionary *s = r.dict(own[name], "a source");
        Source one;
        one.file = r.file(s[@"file"], "a source's file");
        two(s[@"std"], "a source's std", one.major, one.minor);
        if (one.major < 2 || one.major > 4 || one.minor > 9) r.bad("a source's std is unknown");
        const std::string called = r.word(name, "a source's name");
        if (p.sources.count(called)) r.bad("a source of the plan is there twice: " + called);
        p.sources[called] = sources[called] = one;
    }
    const size_t known = way.programs.size();
    const std::vector<std::string> buffers = buffer_names(plan);
    NSArray *three = r.list(d[@"acts"], "its acts", ACTS, ACTS);
    for (NSUInteger i = 0; i < three.count && i < ACTS; i++) {
        const size_t first = way.steps.size();
        for (id s in r.list(three[i], "an act", 1, STEPS)) {
            NSDictionary *step = r.dict(s, "a step");
            if (r.good() && (plan.own_last || ![step[@"when"] isEqual:@"history"])) read_step(r, p, way, step, buffers, textures);
        }
        // The history moves on with the first act: a picture whose numbers come too late may be left out, and the next one still has its past.
        for (size_t k = first; i > 0 && k < way.steps.size(); k++) for (const Bind &b : way.steps[k].binds) for (const auto &pair : plan.swaps)
            if (b.kind == Texture && (b.which == pair.first || b.which == pair.second)) r.bad("a later act looks at the history: step " + way.steps[k].at);
        end[i] = way.steps.size();
    }
    for (size_t i = known; i < way.programs.size(); i++) if (!sources.count(way.programs[i].source)) r.bad("a program that this chip's way does not have: " + way.programs[i].kernel);
    why = r.wrong;
    return r.good();
}

} // namespace rsnet

// Beside a net, which it changes nothing of. Gone when the last picture of it is.
struct API_AVAILABLE(macos(26.0)) RSActs {
    std::vector<rsnet::Step> steps;
    size_t end[rsnet::ACTS] = {};
    std::vector<__strong id<MTLComputePipelineState>> programs;      // the net's own first
    size_t known = 0;                                                // of the net's textures: behind them come the surfaces
    __strong id<MTLTexture> seen[rsnet::SURFACES] = { nil, nil, nil, nil };
    __strong id<MTLResidencySet> set = nil, outer = nil;             // the surfaces, and the pictures of the caller
    __strong NSMutableSet *there = nil;
    __strong id<MTL4ArgumentTable> table = nil;                      // the thread that hands pictures over has one of its own
    __strong id<MTL4CommandAllocator> rooms[2] = { nil, nil };
    __strong id<MTL4CommandBuffer> lists[2] = { nil, nil };
    __strong id<MTLSharedEvent> event = nil;
    uint64_t told = 0;
    std::atomic<bool> faulted{ false };
    rsfar::Far far;                                                  // goes first of all: its helper reads and writes the surfaces
    int late = 0;                                                    // pictures in a row
    std::atomic<bool> broken{ false };
    std::string broke;
    // For the log: pictures made and left out, and the ms the two networks and the waits for the graphics chip took
    std::atomic<unsigned> made{ 0 }, left{ 0 };
    std::atomic<double> networks{ 0 }, chip{ 0 };
};

// One picture on its way: what the later acts need of it.
struct RSTurn { RSInput in = {}; bool own = false, cancel_jitter = false; std::vector<uint64_t> numbers; uint64_t cameras = 0; };

// Not where pictures are waited for: it takes a second or two, and more the first time. helper: the program (redstone-helper.mm).
API_AVAILABLE(macos(26.0))
inline std::shared_ptr<RSActs> rs_acts_open(RSNet *net, NSString *redstone, const char *helper, std::string &why)
{
    using namespace rsnet;
    @autoreleasepool {
        auto a = std::make_shared<RSActs>();
        NSString *folder = [redstone stringByAppendingPathComponent:[NSString stringWithFormat:@"neural/%ux%u", net->plan.w, net->plan.h]];
        Folder main, files;
        if (![NSFileManager.defaultManager fileExistsAtPath:[folder stringByAppendingPathComponent:@"plan.json"]]) {
            why = text("it is not set up for %ux%u (sh tools/macos/redstone/neural.sh, once)", net->plan.w, net->plan.h);
            return nullptr;
        }
        if (!main.open(redstone, why) || !files.open(folder, why)) return nullptr;
        NSData *data = files.get("plan.json", why);
        if (!data || !a->far.open(helper, folder.fileSystemRepresentation, net->plan.w, net->plan.h, why)) return nullptr;
        Way way = net->way;
        way.steps.clear();
        std::map<std::string, Source> sources;
        if (!read_acts(data, net->plan, main.sums["plan.json"], a->far.surfaces, way, a->end, sources, why)) return nullptr;
        const size_t before = net->programs.size();
        for (size_t i = 0; i < before; i++) {
            const Program &p = way.programs[i];
            if (net->programs[i].maxTotalThreadsPerThreadgroup < p.threads || (!p.any_width && net->programs[i].threadExecutionWidth != 32)) { why = p.kernel + " does not run like this here"; return nullptr; }
        }
        RSNet fresh;                             // only for the programs that are new
        fresh.device = net->device;
        fresh.format = net->format;
        fresh.plan = net->plan;
        fresh.plan.sources = sources;
        fresh.way.programs.assign(way.programs.begin() + long(before), way.programs.end());
        if (!fresh.way.programs.empty() && !compile(fresh, files, nullptr, why)) return nullptr;
        a->programs = net->programs;
        a->programs.insert(a->programs.end(), fresh.programs.begin(), fresh.programs.end());
        a->steps = way.steps;
        a->known = net->textures.size();
        why = "no memory or no command buffer for it";
        MTLResidencySetDescriptor *s = [MTLResidencySetDescriptor new];
        s.label = @"Redstone, Neural Engine";
        a->set = [net->device newResidencySetWithDescriptor:s error:nil];
        a->outer = [net->device newResidencySetWithDescriptor:s error:nil];
        a->there = [NSMutableSet new];
        a->event = [net->device newSharedEvent];
        MTL4ArgumentTableDescriptor *d = [MTL4ArgumentTableDescriptor new];
        d.maxBufferBindCount = 31;
        d.maxTextureBindCount = SLOTS;
        d.maxSamplerStateBindCount = 16;
        d.initializeBindings = YES;
        d.label = @"Redstone, later acts";
        a->table = [net->device newArgumentTableWithDescriptor:d error:nil];
        for (int i = 0; i < 2; i++) { a->rooms[i] = [net->device newCommandAllocator]; a->lists[i] = [net->device newCommandBuffer]; if (!a->rooms[i] || !a->lists[i]) return nullptr; }
        if (!a->set || !a->outer || !a->event || !a->table) return nullptr;
        for (int i = 0; i < SURFACES; i++) {
            MTLTextureDescriptor *t = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatR16Float width:a->far.surfaces[i].w height:a->far.surfaces[i].h mipmapped:NO];
            t.usage = MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite;
            t.storageMode = MTLStorageModeShared;
            t.hazardTrackingMode = MTLHazardTrackingModeUntracked;
            a->seen[i] = [net->device newTextureWithDescriptor:t iosurface:a->far.surfaces[i].surface plane:0];
            if (!a->seen[i]) { why = std::string("the graphics chip does not take the memory of ") + surface_name(i); return nullptr; }
            a->seen[i].label = [@"Redstone " stringByAppendingString:@(surface_name(i))];
            [a->set addAllocation:a->seen[i]];
        }
        [a->set commit];
        why.clear();
        return a;
    }
}

API_AVAILABLE(macos(26.0))
inline void rs_acts_put(RSNet *net, RSActs *a, int act, id<MTL4ComputeCommandEncoder> e, id<MTL4ArgumentTable> table, const RSTurn &t)
{
    const auto texture = [&](unsigned i) -> id<MTLTexture> { return i >= a->known ? a->seen[i - a->known] : rs4_texture(net, &t.in, i); };
    const auto *s = a->steps.data();
    rs4_put(net, a->programs, s + (act ? a->end[act - 1] : 0), s + a->end[act], e, table, texture, t.numbers, t.cameras, t.own, t.cancel_jitter, nil);
}

// Act 0, in place of rs4_encode, with the same rules. 0: this picture begins a history and there is nothing more to do for it. 1: the two later acts make `output`, or nobody
// does: the history has moved on already.
API_AVAILABLE(macos(26.0))
inline int rs_acts_begin(RSNet *net, RS4 *r, RSActs *a, id<MTL4CommandBuffer> commands, const RSInput *in, const RSFrame *frame, id<MTLFence> done,
                         void (^before)(id<MTL4ComputeCommandEncoder>), void (^prelude)(id<MTL4ComputeCommandEncoder>, id<MTL4ArgumentTable>, RS4 *), RSTurn &t, char *why, size_t n)
{
    using namespace rsnet;
    const auto refuse = [&](const char *what) { say(why, n, what); return -1; };
    if (!net || !r || !a || !in || !frame || !commands || !in->color_before) return refuse("no command buffer or no picture before");
    RSStart start;
    if (const char *what = rs4_begin(net, r, in, frame, start, t.numbers, t.cameras)) return refuse(what);
    t.in = *in;
    t.own = start.own;
    t.cancel_jitter = frame->cancel_jitter;
    [commands useResidencySet:r->set];
    [commands useResidencySet:a->set];
    id<MTL4ComputeCommandEncoder> e = [commands computeCommandEncoder];
    if (!e) return refuse("the command buffer takes no more work");
    e.label = @"Redstone, ahead of the Neural Engine";
    if (before) before(e);
    [e setArgumentTable:r->table];
    if (prelude) {
        prelude(e, r->table, r);
        [e barrierAfterEncoderStages:MTLStageDispatch beforeEncoderStages:MTLStageDispatch visibilityOptions:MTL4VisibilityOptionDevice];
    }
    rs_acts_put(net, a, 0, e, r->table, t);
    if (done) [e updateFence:done afterEncoderStages:MTLStageDispatch];
    [e endEncoding];
    rs_finish(net, frame);
    return start.reset ? 0 : 1;
}

// The rest of it, on the thread that hands pictures over, once the command buffer with act 0 is done. queue: of that thread alone; what is committed there afterwards finds the picture
// made. False: it is left out (`why`), nothing is held up, and the next one goes on.
API_AVAILABLE(macos(26.0))
inline bool rs_acts_finish(RSNet *net, RS4 *r, const std::shared_ptr<RSActs> &a, const RSTurn &t, id<MTL4CommandQueue> queue, std::string &why)
{
    using namespace rsnet;
    const auto now = [] { return double(clock_gettime_nsec_np(CLOCK_UPTIME_RAW)) / 1e6; };
    const auto over = [&](const std::string &what, bool for_good) {
        a->left++;
        why = what;
        if (!for_good && ++a->late < 8) return false;
        if (!a->broken) a->broke = for_good ? what : what + ", eight times in a row";
        a->broken = true;
        return false;
    };
    if (a->broken) return over(a->broke, true);
    if (a->faulted) return over("the graphics chip refused its work", true);
    if (a->told && ![a->event waitUntilSignaledValue:a->told timeoutMS:200]) return over("the graphics chip was not through with the picture before", false);
    // The caller's pictures take turns, so after a few of them nothing is new. A set that is in use only grows.
    bool grew = false;
    if (a->there.count > 12) {
        MTLResidencySetDescriptor *s = [MTLResidencySetDescriptor new];
        id<MTLResidencySet> other = [net->device newResidencySetWithDescriptor:s error:nil];
        if (other) { a->outer = other; [a->there removeAllObjects]; }
    }
    for (id<MTLTexture> x : { t.in.color, t.in.color_before, t.in.output, t.in.depth, t.in.depth_before, t.in.motion })
        if (x && ![a->there containsObject:x]) { [a->outer addAllocation:x]; [a->there addObject:x]; grew = true; }
    if (grew) [a->outer commit];
    double networks = 0;
    for (int act = 1; act < ACTS; act++) {
        const double asked = now();
        const int went = a->far.run(act - 1, 60, why);
        networks += now() - asked;
        if (went <= 0) return over(why, went < 0);
        id<MTL4CommandAllocator> room = a->rooms[act - 1];
        id<MTL4CommandBuffer> list = a->lists[act - 1];
        [room reset];
        [list beginCommandBufferWithAllocator:room];
        [list useResidencySet:r->set];
        [list useResidencySet:a->set];
        [list useResidencySet:a->outer];
        id<MTL4ComputeCommandEncoder> e = [list computeCommandEncoder];
        e.label = act == 1 ? @"Redstone, between the two networks" : @"Redstone, behind the Neural Engine";
        [e setArgumentTable:a->table];
        rs_acts_put(net, a.get(), act, e, a->table, t);
        [e endEncoding];
        [list endCommandBuffer];
        MTL4CommitOptions *options = [MTL4CommitOptions new];
        const std::shared_ptr<RSActs> held = a;
        id<MTLResidencySet> outer = a->outer;
        [options addFeedbackHandler:^(id<MTL4CommitFeedback> fb) { (void)outer; if (fb.error) held->faulted = true; }];
        [queue commit:&list count:1 options:options];
        [queue signalEvent:a->event value:++a->told];
        if (act == ACTS - 1) { [queue waitForEvent:a->event value:a->told]; break; }
        const double from = now();
        if (![a->event waitUntilSignaledValue:a->told timeoutMS:60]) return over("the graphics chip had no time for it between the networks", false);
        a->chip = a->chip + now() - from;
    }
    a->networks = a->networks + networks;
    a->made++;
    a->late = 0;
    return true;
}
