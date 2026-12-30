// SPDX-License-Identifier: GPL-3.0-or-later
// The bridge's side of AMD's frame generation (redstone.h). Not a header: tools/macos/metal-bridge.sh compiles this one file as Objective-C++.
// It brings depth and motion to the network's size, finds the camera and hands the wires over; redstone-net.h and redstone-mtl4.h make the picture.
// From HybridMac by bobaknabe, changed for WinMac on 27 December 2026 (see redstone.h).
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include "redstone.h"
#include "redstone-mtl4.h"
#include "redstone-acts.h"
#include "redstone-row.h"
#include <dlfcn.h>
#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <chrono>
#include <cstddef>
#include <cstring>
#include <memory>
#include <mutex>
#include <string>
#include <sys/stat.h>

namespace {

#define RS_CODE(...) #__VA_ARGS__
const char *const CAMERA =
#include "redstone-camera.h"
;
#undef RS_CODE

const char *const HEAD = "#include <metal_stdlib>\nusing namespace metal;\n";

const char *const PROGRAMS = R"METAL(
struct Take { uint w; uint h; uint out_w; uint out_h; float mv_sx; float mv_sy; float z_scale; float z_bias; float jitter_x; float jitter_y; };
static inline float distance_of(float z, constant Take &a) { return isfinite(z) ? saturate(z * a.z_scale + a.z_bias) : 0.0f; }
static inline bool left_out(float2 m, constant Take &a)
{
    const float2 px = m * float2(a.mv_sx, a.mv_sy);
    return !isfinite(px.x) || !isfinite(px.y) || abs(px.x) > float(a.w) || abs(px.y) > float(a.h);
}
// Depth and motion at the network's size, each texel that of the sample next to it: between two surfaces there is nothing. The samples lie off the middle of their
// pixels by the picture's jitter, the picture itself does not. A motion vector the title left out becomes that of the nearest surface around it.
kernel void rs_take(texture2d<float, access::read> d [[texture(0)]], texture2d<float, access::read> m [[texture(1)]],
    texture2d<float, access::write> to_d [[texture(2)]], texture2d<float, access::write> to_m [[texture(3)]],
    constant Take &a [[buffer(0)]], uint2 at [[thread_position_in_grid]])
{
    if (at.x >= a.out_w || at.y >= a.out_h) return;
    const float2 grow = float2(float(a.w), float(a.h)) / float2(float(a.out_w), float(a.out_h));
    const int2 end = int2(int(a.w), int(a.h)) - 1;
    const int2 from = clamp(int2(floor((float2(at) + 0.5f) * grow - float2(a.jitter_x, a.jitter_y))), int2(0), end);
    to_d.write(float4(distance_of(d.read(uint2(from)).x, a), 0, 0, 1), at);
    float2 v = m.read(uint2(from)).xy;
    if (left_out(v, a)) {
        const int2 lo = max(from - 3, int2(0));
        const int2 hi = min(from + 3, end);
        float best = -1;
        v = 0;
        for (int y = lo.y; y <= hi.y; y++)
            for (int x = lo.x; x <= hi.x; x++) {
                const uint2 p = uint2(uint(x), uint(y));
                const float2 w = m.read(p).xy;
                if (left_out(w, a)) continue;
                const float z = distance_of(d.read(p).x, a);
                if (z > best) { best = z; v = w; }
            }
    }
    to_m.write(float4(v * float2(a.mv_sx, a.mv_sy) / grow, 0, 1), at);
}

struct View { float tx; float ty; float Tx; float Ty; float pixels; uint fresh; uint w; uint h; };
// The first 208 bytes are read by the steps (redstone-net.h): from the picture before to this one, from the picture before to the one before that, the size shown, and `last`.
struct State { float to_current[16]; float to_older[16]; uint shown[4]; float last[16]; float share; uint pictures; };

// One threadgroup finds the camera (redstone-camera.h). Every thread has its share of the points and of the guesses.
kernel void rs_camera(texture2d<float, access::read> depth [[texture(0)]], texture2d<float, access::read> motion [[texture(1)]],
    constant View &v [[buffer(0)]], device State &out [[buffer(1)]],
    threadgroup RsPoint *points [[threadgroup(0)]], threadgroup float *sums [[threadgroup(1)]], threadgroup RsPose *poses [[threadgroup(2)]],
    uint me [[thread_index_in_threadgroup]], uint3 size [[threads_per_threadgroup]],
    uint lane [[thread_index_in_simdgroup]], uint group [[simdgroup_index_in_threadgroup]], uint groups [[simdgroups_per_threadgroup]])
{
    const uint crew = size.x;
    if (v.fresh != 0) {
        if (me == 0) {
            for (int i = 0; i < 16; i++) out.to_current[i] = out.to_older[i] = out.last[i] = i % 5 == 0 ? 1.0f : 0.0f;
            out.share = 0;
        }
        return;
    }
    const float2 part = float2(2, -2) / float2(float(v.w), float(v.h));
    float squares = 0;
    float here = 0;
    for (uint i = me; i < uint(RS_POINTS); i += crew) {
        const uint2 at = uint2((2 * (i % uint(RS_COLUMNS)) + 1) * v.w / uint(2 * RS_COLUMNS), (2 * (i / uint(RS_COLUMNS)) + 1) * v.h / uint(2 * RS_ROWS));
        const float2 now = (float2(at) + 0.5f) * part + float2(-1, 1);
        const float2 before = now + motion.read(at).xy * part;
        const float d = depth.read(at).x;
        RsPoint p;
        p.x = now.x * v.tx; p.y = now.y * v.ty; p.X = before.x * v.Tx; p.Y = before.y * v.Ty;
        p.d = isfinite(d) && isfinite(p.X) && isfinite(p.Y) ? max(d, 0.0f) : -1.0f;
        if (p.d >= 0) { squares += p.d * p.d; here += 1; }
        points[i] = p;
    }
    squares = simd_sum(squares);
    here = simd_sum(here);
    if (lane == 0) { sums[group * 2] = squares; sums[group * 2 + 1] = here; }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    squares = 0;
    here = 0;
    for (uint g = 0; g < groups; g++) { squares += sums[g * 2]; here += sums[g * 2 + 1]; }
    const float scale = 1 / sqrt(max(squares / max(here, 1.0f), 1e-12f));
    threadgroup_barrier(mem_flags::mem_threadgroup);

    // Its best guess of all this thread makes, then the best of its SIMD group, then of all.
    float best = -1;
    RsPose mine = rs_rest();
    for (uint g = me; g < uint(RS_GUESSES); g += crew) {
        RsPoint three[3];
        for (int k = 0; k < 3; k++) { three[k] = points[rs_pick(int(g), k)]; if (three[k].d >= 0) three[k].d *= scale; }
        RsPose guess;
        if (!rs_guess(three, guess)) continue;
        float agree = 0;
        for (int i = 0; i < RS_POINTS / 4; i++) {
            RsPoint p = points[i * 4 + ((i >> 3) & 3)];
            if (p.d < 0) continue;
            p.d *= scale;
            agree += rs_agrees(rs_off(guess, p, v.pixels));
        }
        if (agree > best) { best = agree; mine = guess; }
    }
    const float top = simd_max(best);
    const uint who = simd_min(best == top ? lane : 1000u);
    if (lane == who) { sums[group] = top; poses[group] = mine; }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (me == 0) {
        uint first = 0;
        for (uint g = 1; g < groups; g++) if (sums[g] > sums[first]) first = g;
        const RsPose won = poses[first];
        poses[0] = won;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);

    for (int round = 0; round < RS_ROUNDS; round++) {
        RsPose c = poses[0];
        float s[27];
        for (int k = 0; k < RS_SUMS; k++) s[k] = 0;
        for (uint i = me; i < uint(RS_POINTS); i += crew) {
            RsPoint p = points[i];
            if (p.d < 0) continue;
            p.d *= scale;
            rs_add(s, c, p, rs_weight(round, rs_off(c, p, v.pixels)));
        }
        for (int k = 0; k < RS_SUMS; k++) {
            const float whole = simd_sum(s[k]);
            if (lane == 0) sums[group * uint(RS_SUMS) + uint(k)] = whole;
        }
        threadgroup_barrier(mem_flags::mem_threadgroup);
        if (me == 0) {
            float z[6];
            for (int k = 0; k < RS_SUMS; k++) {
                s[k] = 0;
                for (uint g = 0; g < groups; g++) s[k] += sums[g * uint(RS_SUMS) + uint(k)];
            }
            if (rs_solve(s, z)) { rs_move(c, z); poses[0] = c; }
        }
        threadgroup_barrier(mem_flags::mem_threadgroup);
    }

    const RsPose c = poses[0];
    float fit = 0;
    for (uint i = me; i < uint(RS_POINTS); i += crew) {
        RsPoint p = points[i];
        if (p.d < 0) continue;
        p.d *= scale;
        if (rs_off(c, p, v.pixels) < 1) fit += 1;
    }
    fit = simd_sum(fit);
    if (lane == 0) sums[group] = fit;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (me != 0) return;
    fit = 0;
    for (uint g = 0; g < groups; g++) fit += sums[g];
    const float share = fit / float(RS_POINTS);
    float there[16];
    float back[16];
    rs_matrix(c, scale, v.tx, v.ty, v.Tx, v.Ty, there);
    const RsPose home = rs_back(c);
    rs_matrix(home, scale, v.Tx, v.Ty, v.tx, v.ty, back);
    bool good = share >= 0.3f;
    for (int i = 0; i < 16; i++) good = good && isfinite(there[i]) && isfinite(back[i]);
    // Not found: a camera at rest. The network then goes by the motion vectors, wherever the two differ.
    for (int i = 0; i < 16; i++) {
        const float still = i % 5 == 0 ? 1.0f : 0.0f;
        out.to_older[i] = out.last[i];
        out.to_current[i] = good ? back[i] : still;
        out.last[i] = good ? there[i] : still;
    }
    out.share = share;
    out.pictures += 1;
}

struct Wires { uint groups[3]; uint count; uint2 at[1]; };
struct Reach { float z_scale; float z_bias; float over_x; float over_y; uint w; uint h; };
// Whole wires (redstone.h) in our depth and motion. They stand still in the world, so they move by the camera just found; without one they stay out.
kernel void rs_wires(texture2d<float, access::write> depth [[texture(0)]], texture2d<float, access::write> motion [[texture(1)]],
    const device Wires &wires [[buffer(0)]], const device State &camera [[buffer(1)]], constant Reach &r [[buffer(2)]], uint i [[thread_position_in_grid]])
{
    if (i >= wires.count || camera.share < 0.3f) return;
    const uint2 wire = wires.at[i];
    const float2 size = float2(float(r.w), float(r.h));
    const float2 x = (float2(float(wire.x & 0xFFFFu), float(wire.x >> 16u)) + 0.5f) * float2(r.over_x, r.over_y);
    const float d = saturate(as_type<float>(wire.y) * r.z_scale + r.z_bias);
    if (!(d > 0) || any(x >= size)) return;
    const device float *T = camera.last;                  // from this picture to the one before
    const float2 n = x / size * float2(2, -2) + float2(-1, 1);
    const float w = T[3] * n.x + T[7] * n.y + T[11] * d + T[15];
    const float2 to = float2(T[0] * n.x + T[4] * n.y + T[8] * d + T[12], T[1] * n.x + T[5] * n.y + T[9] * d + T[13]) / w;
    const float2 m = (to - n) * float2(0.5f, -0.5f) * size;
    if (!isfinite(m.x) || !isfinite(m.y)) return;
    depth.write(float4(d, 0, 0, 1), uint2(x));
    motion.write(float4(m, 0, 1), uint2(x));
}
)METAL";

struct TakeArgs { uint32_t w, h, out_w, out_h; float mv_sx, mv_sy, z_scale, z_bias, jitter_x, jitter_y; };
struct ViewArgs { float tx, ty, Tx, Ty, pixels; uint32_t fresh, w, h; };
struct ReachArgs { float z_scale, z_bias, over_x, over_y; uint32_t w, h; };
struct State { float to_current[16], to_older[16]; uint32_t shown[4]; float last[16], share; uint32_t pictures; };
static_assert(offsetof(State, last) == 144 && offsetof(State, share) == 208, "what the steps read of the camera");

constexpr float NEAR_PLANE = 0.1f;

enum : unsigned { NET_W = 1280, NET_H = 720 };           // what the network was converted for (tools/macos/redstone/convert.py)

// What makes the pictures of one size and format, gone when the last command buffer that uses it is done.
struct Config { MTLPixelFormat format; unsigned width, height; };
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunguarded-availability-new" // made on macOS 26 only (redstone_ready)
struct Pictures {
    RSNet *net = nullptr;
    RS4 *runs = nullptr;
    Config config = {};
    __strong id<MTLBuffer> camera = nil;
    __strong id<MTLTexture> depth[2] = { nil, nil }, motion = nil;       // the network's size; the depths take turns
    int turn = 0;
    float tx = 0, ty = 0;                        // half the view as the last picture had it
    std::shared_ptr<RSActs> acts;                // with the Neural Engine; under `lock`
    std::shared_ptr<RSRow> row;                  // at 3x and 4x; under `lock`
    ~Pictures() { rs4_close(runs); rs_close(net); }
};
#pragma clang diagnostic pop

id<MTLDevice> gpu;
std::string folder;
__strong id<MTLComputePipelineState> take_program, camera_program, wires_program;
std::atomic<int> programs{0};                    // 0 not asked for, 1 being made, 2 there, 3 not to be had

std::mutex lock;                                 // the five below, handed over by the thread that makes them
std::shared_ptr<Pictures> made;
Config wanted;
bool making = false, refused = false;
std::string reason, way;

std::atomic<float> share{0};

// The Neural Engine (redstone-acts.h). Asked for by the bridge; the rest is under `lock`.
std::atomic<int> neural_wanted{0};
bool neural_opening = false;
std::weak_ptr<Pictures> neural_refused;          // these pictures have none: it is not asked again until they are made anew or it is chosen again

// 3x and 4x (redstone-row.h), in the same way.
std::atomic<int> most_wanted{2};
bool row_opening = false;
std::weak_ptr<Pictures> row_refused;

bool same(const Config &a, const Config &b)
{
    return a.format == b.format && a.width == b.width && a.height == b.height;
}

void say(char *why, size_t room, const std::string &text) { if (why && room) snprintf(why, room, "%s", text.c_str()); }

void make_programs()
{
    int none = 0;
    if (!programs.compare_exchange_strong(none, 1)) return;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
        @autoreleasepool {
            NSError *error = nil;
            MTLCompileOptions *options = [MTLCompileOptions new];
            options.mathMode = MTLMathModeSafe;  // it asks for numbers that are none
            id<MTLLibrary> library = [gpu newLibraryWithSource:[NSString stringWithFormat:@"%s%s%s", HEAD, CAMERA, PROGRAMS] options:options error:&error];
            NSString *const names[3] = { @"rs_take", @"rs_camera", @"rs_wires" };
            id<MTLComputePipelineState> all[3] = { nil, nil, nil };
            for (int i = 0; i < 3 && library; i++) {
                id<MTLFunction> function = [library newFunctionWithName:names[i]];
                if (!function) continue;
                MTLComputePipelineDescriptor *d = [MTLComputePipelineDescriptor new];
                d.computeFunction = function;
                d.supportIndirectCommandBuffers = NO;
                all[i] = [gpu newComputePipelineStateWithDescriptor:d options:MTLPipelineOptionNone reflection:nil error:&error];
            }
            const bool good = all[0] && all[1] && all[2];
            if (!good) fprintf(stderr, "winmac_metal: Redstone's own programs were not made: %s\n", error.localizedDescription.UTF8String ?: "?");
            take_program = all[0]; camera_program = all[1]; wires_program = all[2];
            programs.store(good ? 2 : 3, std::memory_order_release);
        }
    });
}

// WINMAC_REDSTONE_MATH: strict is the way of M3 and M4, portable that of M1 and M2. Without it the best one this chip can do.
const char *way_asked()
{
    const char *e = getenv("WINMAC_REDSTONE_MATH");
    return !e ? nullptr : !strcmp(e, "strict") ? "simd" : !strcmp(e, "portable") ? "simd32" : nullptr;
}
const char *way_said(const char *name)
{
    return !strcmp(name, "m5") ? "the chip's neural cores" : !strcmp(name, "simd32") ? "the way for M1 and M2" : "the way for M3 and M4";
}

} // namespace

static std::string named_folder()
{
    const char *named = getenv("WINMAC_REDSTONE_ROOT");
    @autoreleasepool { return named && named[0] ? named : std::string(NSHomeDirectory().UTF8String ?: "") + "/Library/Application Support/WinMac/redstone"; }
}

extern "C" int redstone_there(id<MTLDevice> device, char *why, size_t room)
{
    gpu = device;
    const std::string own = named_folder();
    const char *root = own.c_str();
    if (root[0] != '/') { say(why, room, "WINMAC_REDSTONE_ROOT has to be a whole path"); return 0; }
    struct stat there;
    if (stat(root, &there)) { say(why, room, "it is not installed (sh tools/macos/redstone/install.sh, once)"); return 0; }
    if (@available(macOS 26.0, *)) {} else { say(why, room, "AMD Redstone needs macOS 26 here"); return 0; }
    if (![device supportsFamily:MTLGPUFamilyApple7]) { say(why, room, "AMD Redstone needs an Apple graphics chip"); return 0; }
    for (const char *file : { "redstone.json", "plan.json" }) {      // the rest is read and checked when the pictures are made ready
        const std::string path = std::string(root) + "/" + file;
        if (FILE *f = fopen(path.c_str(), "rb")) { fclose(f); continue; }
        say(why, room, std::string("AMD Redstone's file ") + file + " is not there or cannot be read");
        return 0;
    }
    folder = root;
    return 1;
}

// Of a title's depth z: near / distance is z (1 - near / far) + near / far where the far plane is 0, and 1 - z (1 - near / far) where it is 1.
static TakeArgs take_args(const struct redstone_picture *p)
{
    const float n = std::isfinite(p->near_plane) && p->near_plane > 0 ? p->near_plane : NEAR_PLANE;
    const float beyond = std::isfinite(p->far_plane) && p->far_plane > n ? n / p->far_plane : 0;
    const float unit = NEAR_PLANE / n;
    TakeArgs a = { p->w, p->h, NET_W, NET_H, p->mv_sx, p->mv_sy, 0, 0, p->jitter_x, p->jitter_y };
    a.z_scale = (p->reversed ? 1 : -1) * (1 - beyond) * unit;
    a.z_bias = (p->reversed ? beyond : 1) * unit;
    return a;
}

// WINMAC_REDSTONE_CLEAN=1: a last step of HybridMac's own, which looks up what is covered, in place of AMD's.
static bool own_last_step()
{
    static const bool own = [] { const char *e = getenv("WINMAC_REDSTONE_CLEAN"); return e && !strcmp(e, "1"); }();
    return own;
}

// What the plan has steps for (DISPLAYS in tools/macos/redstone/layout.py). Depth and motion come to it as NET_W x NET_H at every size, which is a third
// of the largest one or more, as it asks for.
const struct { unsigned w, h; } SHOWN[] = { { 1920, 1080 }, { 2048, 1152 }, { 2304, 1296 }, { 2560, 1440 }, { 3840, 2160 } };
static bool makes(uint64_t w, uint64_t h)
{
    for (const auto &one : SHOWN) if (w == one.w && h == one.h) return true;
    return false;
}

extern "C" int redstone_ready(MTLPixelFormat format, uint64_t w, uint64_t h, char *why, size_t room)
{
    if (@available(macOS 26.0, *)) {
    make_programs();
    if (programs.load(std::memory_order_acquire) == 3) { say(why, room, "AMD Redstone's own programs were not made (see the line before)"); return -1; }
    if (!makes(w, h)) {
        std::string no = "AMD Redstone makes pictures of";
        for (const auto &one : SHOWN) no += (&one == SHOWN ? " " : ", ") + std::to_string(one.w) + "x" + std::to_string(one.h);
        say(why, room, (no + ", not " + std::to_string(w) + "x" + std::to_string(h)).c_str());
        return -1;
    }
    const Config c = { format, unsigned(w), unsigned(h) };
    std::lock_guard<std::mutex> hold(lock);
    if (made && same(made->config, c)) return programs.load(std::memory_order_acquire) == 2;
    if (making) return 0;
    if (refused && same(wanted, c)) { say(why, room, "AMD Redstone refused this picture: " + reason); return -1; }
    wanted = c;
    making = true;
    refused = false;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
        @autoreleasepool {
            const auto began = std::chrono::steady_clock::now();
            char wrong[400] = "";
            auto fresh = std::make_shared<Pictures>();
            fresh->config = c;
            fresh->net = rs_open(gpu, @(folder.c_str()), c.format, { c.width, c.height, NET_W, NET_H }, way_asked(), wrong, sizeof wrong);
            fresh->camera = [gpu newBufferWithLength:sizeof(State) options:MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked];
            const auto plane = [&](MTLPixelFormat f, NSString *name) {
                MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:f width:NET_W height:NET_H mipmapped:NO];
                d.usage = MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite;
                d.storageMode = MTLStorageModePrivate;
                d.hazardTrackingMode = MTLHazardTrackingModeUntracked;
                id<MTLTexture> t = [gpu newTextureWithDescriptor:d];
                t.label = name;
                return t;
            };
            for (int i = 0; i < (own_last_step() ? 2 : 1); i++) fresh->depth[i] = plane(MTLPixelFormatR32Float, @"Redstone depth");
            if (!own_last_step()) fresh->depth[1] = fresh->depth[0];
            fresh->motion = plane(MTLPixelFormatRG16Float, @"Redstone motion");
            bool good = fresh->net && fresh->camera && fresh->depth[0] && fresh->depth[1] && fresh->motion;
            if (good) {
                NSArray *more = fresh->depth[1] == fresh->depth[0] ? @[ fresh->camera, fresh->depth[0], fresh->motion ]
                                                                    : @[ fresh->camera, fresh->depth[0], fresh->depth[1], fresh->motion ];
                fresh->runs = rs4_open(fresh->net, more, wrong, sizeof wrong);
                good = fresh->runs != nullptr;
            }
            const double ms = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - began).count();
            const std::string how = good ? way_said(rs_way(fresh->net)) : "", error = wrong[0] ? wrong : "no memory";
            if (good) {
                auto *state = static_cast<State *>(fresh->camera.contents);
                memset(state, 0, sizeof *state);
                state->shown[0] = c.width; state->shown[1] = c.height;
                fprintf(stderr, "winmac_metal: AMD Redstone for %ux%u made in the background in %.0f ms (%s, %.0f MiB)\n",
                        c.width, c.height, ms, how.c_str(), double(fresh->runs->set.allocatedSize) / 1048576);
            } else fprintf(stderr, "winmac_metal: AMD Redstone for %ux%u refused after %.0f ms: %s\n", c.width, c.height, ms, error.c_str());
            std::lock_guard<std::mutex> hold(lock);
            making = false;
            refused = !good;
            reason = error;
            if (good) { made = fresh; way = how; }
        }
    });
    return 0;
    }
    say(why, room, "AMD Redstone needs macOS 26 here");
    return -1;
}

// The helper lies beside the bridge (tools/macos/metal-bridge.sh builds both).
static std::string helper_path()
{
    Dl_info at = {};
    if (!dladdr(reinterpret_cast<const void *>(&redstone_neural_want), &at) || !at.dli_fname) return "";
    const std::string own = at.dli_fname;
    const size_t cut = own.rfind('/');
    return cut == std::string::npos ? "" : own.substr(0, cut) + "/winmac-neural";
}

// Under `lock`. Opens it in the background for these pictures, or lets it go.
API_AVAILABLE(macos(26.0))
static void neural_look(const std::shared_ptr<Pictures> &with)
{
    if (!neural_wanted.load()) {
        if (with->acts) { with->acts = nullptr; fprintf(stderr, "winmac_metal: AMD Redstone: the graphics chip runs both networks again (Neural Engine off)\n"); }
        neural_refused.reset();
        return;
    }
    if (with->acts && with->acts->broken) {
        fprintf(stderr, "winmac_metal: AMD Redstone: the Neural Engine is given up, the graphics chip makes the pictures: %s\n", with->acts->broke.c_str());
        with->acts = nullptr;
        neural_refused = with;
    }
    if (with->acts || neural_opening || neural_refused.lock() == with) return;
    neural_opening = true;
    const std::shared_ptr<Pictures> of = with;   // a block would keep only the reference
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
        const auto began = std::chrono::steady_clock::now();
        std::string wrong;
        const std::shared_ptr<RSActs> fresh = rs_acts_open(of->net, @(folder.c_str()), helper_path().c_str(), wrong);
        const double ms = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - began).count();
        if (fresh) fprintf(stderr, "winmac_metal: AMD Redstone: both networks run on the Neural Engine from now on (ready after %.0f ms, in a program of its own)\n", ms);
        else fprintf(stderr, "winmac_metal: AMD Redstone: not on the Neural Engine, the graphics chip makes the pictures: %s\n", wrong.c_str());
        std::lock_guard<std::mutex> hold(lock);
        neural_opening = false;
        if (fresh) of->acts = fresh; else neural_refused = of;
    });
}

// The same for 3x and 4x.
API_AVAILABLE(macos(26.0))
static void row_look(const std::shared_ptr<Pictures> &with)
{
    if (most_wanted.load() <= 2) {
        if (with->row) { with->row = nullptr; fprintf(stderr, "winmac_metal: AMD Redstone: one made picture for each of the title's again, the memory for more is given back\n"); }
        row_refused.reset();
        return;
    }
    if (with->row && with->row->faulted) {
        fprintf(stderr, "winmac_metal: AMD Redstone: the graphics chip refused the pictures of 3x and 4x, it stays at 2x\n");
        with->row = nullptr;
        row_refused = with;
    }
    if (with->row || row_opening || row_refused.lock() == with) return;
    row_opening = true;
    const std::shared_ptr<Pictures> of = with;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
        const auto began = std::chrono::steady_clock::now();
        std::string wrong;
        const std::shared_ptr<RSRow> fresh = rsnet::rs_row_open(of->net, wrong);
        const double ms = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - began).count();
        if (fresh) fprintf(stderr, "winmac_metal: AMD Redstone: up to %d pictures for each of the title's, where the screen has room for them (ready after %.0f ms, %.0f MiB)\n",
                           most_wanted.load(), ms, double(fresh->set.allocatedSize) / 1048576);
        else fprintf(stderr, "winmac_metal: AMD Redstone: no 3x or 4x, it stays at 2x: %s\n", wrong.c_str());
        std::lock_guard<std::mutex> hold(lock);
        row_opening = false;
        if (fresh) of->row = fresh; else row_refused = of;
    });
}

extern "C" void redstone_pictures_want(int most)
{
    const int n = most < 2 ? 2 : most > 4 ? 4 : most, was = most_wanted.exchange(n);
    if (was == n) return;
    std::lock_guard<std::mutex> hold(lock);
    row_refused.reset();
    if (n <= 2 && made) made->row = nullptr;     // at once: the next picture may be long in coming
}

extern "C" void redstone_neural_want(int on)
{
    if (neural_wanted.exchange(on != 0) == (on != 0)) return;
    std::lock_guard<std::mutex> hold(lock);
    neural_refused.reset();                      // chosen again, asked again
}
extern "C" int redstone_neural_state(void)
{
    if (!neural_wanted.load()) return 0;
    struct stat there;
    return stat((named_folder() + "/neural").c_str(), &there) ? 3 : 1;
}
extern "C" void redstone_neural_counts(unsigned *made_, unsigned *left, double *networks, double *chip)
{
    *made_ = *left = 0;
    *networks = *chip = 0;
    if (@available(macOS 26.0, *)) {
        std::shared_ptr<RSActs> acts;
        { std::lock_guard<std::mutex> hold(lock); if (made) acts = made->acts; }
        if (!acts) return;
        *made_ = acts->made.exchange(0);
        *left = acts->left.exchange(0);
        const double n = acts->networks.exchange(0), c = acts->chip.exchange(0);
        *networks = *made_ ? n / *made_ : 0;
        *chip = *made_ ? c / *made_ : 0;
    }
}

// Keeps what a command buffer uses until it is done: a Metal 4 command buffer keeps nothing itself.
API_AVAILABLE(macos(26.0))
@interface WinMacRedstoneUse : NSObject
{ @public std::shared_ptr<Pictures> with; std::shared_ptr<RSActs> acts; RSTurn turn; std::shared_ptr<RSRow> row; RSRowTurn part; id<MTLTexture> before, now, middle; }
@end
@implementation WinMacRedstoneUse
- (void)dealloc { if (with && with->camera) share.store(static_cast<const State *>(with->camera.contents)->share); }
@end

extern "C" int redstone_make(id<MTL4CommandBuffer> commands, const struct redstone_picture *p, void (^before)(id<MTL4ComputeCommandEncoder>), id<MTLFence> done,
                             id __strong *keep, char *why, size_t room)
{
    std::shared_ptr<Pictures> with;
    std::shared_ptr<RSActs> acts;
    std::shared_ptr<RSRow> row;
    {
        std::lock_guard<std::mutex> hold(lock);
        with = made;
        if (with) { neural_look(with); row_look(with); acts = with->acts; row = with->row; }
    }
    if (!with || programs.load(std::memory_order_acquire) != 2) { say(why, room, "AMD Redstone was not ready"); return -1; }
    if (!p->depth || !p->motion || !p->w || !p->h || p->w > p->depth.width || p->h > p->depth.height || p->w > p->motion.width || p->h > p->motion.height) {
        say(why, room, "depth and motion of another size"); return -1;
    }
    const Config &c = with->config;
    const float fov = std::isfinite(p->fov) && p->fov > 1 && p->fov < 179 ? p->fov * float(M_PI) / 180 : 1.0471975512f;
    const float ty = std::tan(fov / 2), tx = ty * float(NET_W) / float(NET_H);
    const bool fresh = p->reset || with->ty <= 0;
    const float Tx = fresh ? tx : with->tx, Ty = fresh ? ty : with->ty;
    const ViewArgs view = { tx, ty, Tx, Ty, float(NET_H) / (2 * Ty), fresh ? 1u : 0u, NET_W, NET_H };
    const TakeArgs take = take_args(p);
    const ReachArgs reach = { take.z_scale, take.z_bias, float(NET_W) / float(c.width), float(NET_H) / float(c.height), NET_W, NET_H };
    const int turn = with->turn ^ 1;
    // The wires and the depth of the last picture are for our own last step alone, and there is one from 1280x720 to 1920x1080 only.
    const bool own = own_last_step() && rs_own_last(with->net);
    static std::atomic<bool> told{false};
    if (own_last_step() && !own && !told.exchange(true))
        fprintf(stderr, "winmac_metal: WINMAC_REDSTONE_CLEAN=1 is for 1920x1080 alone, %ux%u keeps AMD's own last step\n", c.width, c.height);

    RSFrame frame = rs_frame();                  // the camera is found below and read from `camera`
    frame.near_plane = NEAR_PLANE;
    frame.fov_y = fov;
    frame.reset = fresh;
    RSInput in = {};
    in.color = p->now;
    in.color_before = p->before;
    in.depth = with->depth[turn];
    in.depth_before = own && !fresh ? with->depth[turn ^ 1] : nil;
    in.motion = with->motion;
    in.output = p->out;
    in.camera = with->camera;
    id<MTLTexture> depth = in.depth, motion = in.motion, from_depth = p->depth, from_motion = p->motion;
    id<MTLBuffer> camera = with->camera, wires = fresh ? nil : p->wires;
    void (^prelude)(id<MTL4ComputeCommandEncoder>, id<MTL4ArgumentTable>, RS4 *) = ^(id<MTL4ComputeCommandEncoder> e, id<MTL4ArgumentTable> table, RS4 *runs) {
        const auto barrier = [&] { [e barrierAfterEncoderStages:MTLStageDispatch beforeEncoderStages:MTLStageDispatch visibilityOptions:MTL4VisibilityOptionDevice]; };
        [e setComputePipelineState:take_program];
        [table setTexture:from_depth.gpuResourceID atIndex:0];
        [table setTexture:from_motion.gpuResourceID atIndex:1];
        [table setTexture:depth.gpuResourceID atIndex:2];
        [table setTexture:motion.gpuResourceID atIndex:3];
        [table setAddress:runs->put(&take, sizeof take) atIndex:0];
        [e dispatchThreadgroups:MTLSizeMake(NET_W / 16, NET_H / 16, 1) threadsPerThreadgroup:MTLSizeMake(16, 16, 1)];
        barrier();
        const NSUInteger wide = camera_program.threadExecutionWidth;
        const NSUInteger crew = std::max<NSUInteger>(std::min<NSUInteger>(256, camera_program.maxTotalThreadsPerThreadgroup) / wide, 1) * wide;
        [e setComputePipelineState:camera_program];
        [table setTexture:depth.gpuResourceID atIndex:0];
        [table setTexture:motion.gpuResourceID atIndex:1];
        [table setAddress:runs->put(&view, sizeof view) atIndex:0];
        [table setAddress:camera.gpuAddress atIndex:1];
        [e setThreadgroupMemoryLength:864 * 20 atIndex:0];
        [e setThreadgroupMemoryLength:((crew / wide) * 27 * 4 + 15) & ~15ul atIndex:1];
        [e setThreadgroupMemoryLength:(crew / wide) * 48 atIndex:2];
        [e dispatchThreadgroups:MTLSizeMake(1, 1, 1) threadsPerThreadgroup:MTLSizeMake(crew, 1, 1)];
        if (!wires) return;
        barrier();
        [e setComputePipelineState:wires_program];
        [table setAddress:wires.gpuAddress atIndex:0];
        [table setAddress:runs->put(&reach, sizeof reach) atIndex:2];
        [e dispatchThreadgroupsWithIndirectBuffer:wires.gpuAddress threadsPerThreadgroup:MTLSizeMake(64, 1, 1)];
    };
    char wrong[300] = "";
    // A picture nobody shows later is made whole here, as is the first of a history: there is nothing between it and the one before.
    if (!p->late || fresh) acts = nullptr;
    WinMacRedstoneUse *use = [WinMacRedstoneUse new];
    int got = acts ? rs_acts_begin(with->net, with->runs, acts.get(), commands, &in, &frame, done, before, prelude, use->turn, wrong, sizeof wrong)
                   : rs4_encode(with->net, with->runs, commands, &in, &frame, done, before, prelude, nil, wrong, sizeof wrong);
    if (got == 1 && row && p->late) { use->row = row; use->part = rs_row_of(with->net, *row); use->before = p->before; use->now = p->now; use->middle = p->out; }
    if (got == 1 && acts) { use->acts = acts; got = 2; }
    if (got < 0) { say(why, room, std::string("AMD Redstone refused a picture: ") + wrong); return -1; }
    with->tx = tx;
    with->ty = ty;
    with->turn = turn;
    use->with = with;
    *keep = use;
    return got;
}

extern "C" int redstone_finish(id keep, id queue, char *why, size_t room)
{
    if (@available(macOS 26.0, *)) {
        WinMacRedstoneUse *use = keep;
        std::string wrong;
        if (use && use->acts && rs_acts_finish(use->with->net, use->with->runs, use->acts, use->turn, (id<MTL4CommandQueue>)queue, wrong)) return 1;
        say(why, room, wrong);
    }
    return 0;
}

extern "C" int redstone_between_ready(id keep)
{
    if (@available(macOS 26.0, *)) { WinMacRedstoneUse *use = keep; return use && use->row && !use->row->faulted; }
    return 0;
}

extern "C" int redstone_between(id keep, id queue, const float *at, int n, id<MTLTexture> __strong *out, char *why, size_t room)
{
    if (@available(macOS 26.0, *)) {
        WinMacRedstoneUse *use = keep;
        std::string wrong = "nothing is ready for it";
        if (use && use->row && rs_row_make(use->with->net, use->with->runs->set, use->row, use->part, at, n, use->before, use->now, use->middle, use->with->camera, (id<MTL4CommandQueue>)queue, use, wrong)) {
            for (int i = 0; i < n; i++) out[i] = use->row->out[i];
            return 1;
        }
        say(why, room, wrong);
    }
    return 0;
}

extern "C" void redstone_let_go(void)
{
    std::lock_guard<std::mutex> hold(lock);
    made = nullptr;
}

extern "C" uint64_t redstone_bytes(void)
{
    std::lock_guard<std::mutex> hold(lock);
    if (@available(macOS 26.0, *)) return made && made->runs ? made->runs->set.allocatedSize + (made->row ? made->row->set.allocatedSize : 0) : 0;
    return 0;
}

extern "C" float redstone_camera_share(void) { return share.load(); }

extern "C" const char *redstone_way(void)
{
    static char text[64];
    std::lock_guard<std::mutex> hold(lock);
    snprintf(text, sizeof text, "%s", way.c_str());
    return text;
}
