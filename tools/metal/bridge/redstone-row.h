// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// Pictures at other times than the middle, for AMD Redstone at 3x and 4x (WINMAC_FG_PICTURES). AMD's networks make the one in the middle, as ever; the others are made of that one and of the two
// real ones, on the graphics chip: every place of the middle goes on along the way that the first network found for it, to the time asked for, and what is seen there is mixed out of the middle and the
// real picture that is nearer in time. Thin things (a wire, a pole) go along the title's own motion, moved to that time by the plan's own programs.
//
// The programs and the look into the plan are HybridMac's (redstone-times.h, 11ccd1d7), word for word. Changed for WinMac on 30 December 2026: encoded on Metal 4, on the queue and the thread that hand
// pictures to the screen (fg-late.h), with memory of its own that is there only while 3x or 4x is chosen. Its quick first picture, made without the networks, is left out: HybridMac itself went back
// from it because a car in front of the camera was there twice. How many pictures there are is decided in fg-late.h.
#pragma once
#include "redstone-mtl4.h"

namespace rsnet {

static const char *const TIMES = R"METAL(
#include <metal_stdlib>
using namespace metal;
struct Between { float t; float close; float real; float unit; };       // unit: a pixel of 1920x1080 in ours
constexpr sampler soft(coord::normalized, address::clamp_to_edge, filter::linear);
#define SIZE float2(RS_W, RS_H)
#define MOVED float2(RS_W / 3, RS_H / 3)
#define SHARED (SIZE / float2((RS_W + 15) / 16 * 16, (RS_H + 15) / 16 * 16))

// The second network says for every fourth pixel how much of each source it takes: 0 and 1 along the title's motion, 2 and 3 along the first network's, 4 what stands still. Here: 0 + 1, 2 + 3, 4.
kernel void rb_shares(const device half *from [[buffer(0)]], texture2d<half, access::write> to [[texture(0)]], uint2 p [[thread_position_in_grid]])
{
    if (p.x >= (RS_W + 15) / 16 * 4 || p.y >= (RS_H + 15) / 16 * 4) return;
    const device half *s = from + ((p.y + 1) * 962 + p.x + 1) * 6;
    to.write(half4(s[0] + s[1], s[2] + s[3], s[4], 0.0h), p);
}

struct Thing { float2 way; float near; bool there; };
// What lands on this place, how far it has come, and how near it is
inline Thing thing(texture2d<uint, access::read> from, float2 at)
{
    const int2 p = clamp(int2(at * MOVED), int2(0), int2(MOVED) - 1);
    const uint2 raw = from.read(uint2(p)).xy;
    Thing x;
    x.there = raw.x != 0x7bff7bffu && raw.y != 0u;
    x.way = x.there ? float2(as_type<half2>(raw.x)) : float2(0.0f);
    x.near = x.there ? as_type<float>(raw.y) : 0.0f;
    return x;
}
inline float2 inside(float2 at) { return clamp(at, float2(0.0f), float2(1.0f)); }
inline float pixels(float2 way) { const float2 v = way * SIZE; return sqrt(v.x * v.x + v.y * v.y); }
inline float ramp(float a, float b, float x) { const float k = clamp((x - a) / (b - a), 0.0f, 1.0f); return k * k * (3.0f - 2.0f * k); }
inline float apart(half3 a, half3 b) { const half3 d = abs(a - b); return float(max(max(d.x, d.y), d.z)); }
// What a difference of 1 in the codes of an SDR picture is here. In the codes of HDR (PQ, with white at 200 cd/m2) it is 1.4 in deep shadow, 0.45 in the middle and 0.25 at white, and still less above it. Calculated; this
// line is within a sixth of it everywhere.
#ifdef RS_PQ
inline float alike(half3 a, half3 b) { const half3 m = max(a, b); return 3.0f * exp(-4.5f * float(max(max(m.x, m.y), m.z))); }
#else
inline float alike(half3, half3) { return 1.0f; }
#endif

// How near a thing is at the time asked for, and where what the picture before shows goes to. The plan's steps that move a picture keep the nearest of all that lands on a place, but by how near it is in the picture it
// comes from. At 100 km/h and 10 pictures a second the road comes 3 m nearer from one to the next: what lies ahead of one's own car in the new picture was behind its bumper until then, and took its place. AMD's networks
// mend that in the middle, and the first picture has none. Whatever stands in the world is told by the camera, and how near it was or will be as well. What moves by itself is taken to go on as before, and what the new
// picture shows there corrects that.
// The camera is State in redstone-glue.h: 16 numbers from the picture before to the new one, 16 from there to the one before that, the size shown, 16 from the new one to the one before, the share of points that agree.
enum { TO_NOW = 0, TO_OLDER = 16, TO_BEFORE = 36, SHARE = 52 };
inline float4 seen_by(constant float *m, float2 at, float near)
{
    const float x = at.x * 2.0f - 1.0f, y = 1.0f - at.y * 2.0f, w = m[3] * x + m[7] * y + m[11] * near + m[15];
    return float4((m[0] * x + m[4] * y + m[8] * near + m[12]) / w * 0.5f + 0.5f, 0.5f - (m[1] * x + m[5] * y + m[9] * near + m[13]) / w * 0.5f, (m[2] * x + m[6] * y + m[10] * near + m[14]) / w, w);
}
inline uint2 cell_of(float2 at) { return uint2(clamp(int2(at * MOVED), int2(0), int2(MOVED) - 1)); }
inline bool inside_it(float2 at) { return all(at >= 0.0f) && all(at <= 1.0f); }
// Near is one over the distance, and the distance goes evenly. How near a thing is at t, by how near it was and is.
inline float near_at(float before, float now, float t) { const float d = (1.0f - t) * now + t * before; return before > 0.0f && now > 0.0f && d > 0.0f ? before * now / d : max(before, now); }
// Whether what goes from here to there is the same thing: as near, give or take a quarter.
inline bool like(float a, float b) { return a > 0.75f * b && a < 1.33f * b; }
// The nearest thing in the cells around: right beside a near thing a cell has that one's motion already, and still its own depth.
inline float front(texture2d<float, access::read> depth, uint2 p)
{
    float most = 0.0f;
    for (int k = 0; k < 9; k++) most = max(most, depth.read(uint2(clamp(int2(p) + int2(k % 3 - 1, k / 3 - 1), int2(0), int2(MOVED) - 1))).x);
    return most;
}
// Out: how near both pictures' things are at t, and by which way back the ones of the picture before go (x, y). z, w: whether what the picture before and the new one show there moves by itself, and by a lot: a car, a person.
kernel void rb_depths(texture2d<float, access::read> motion_before [[texture(0)]], texture2d<float, access::read> depth_before [[texture(1)]], texture2d<float, access::read> motion_now [[texture(2)]],
    texture2d<float, access::read> depth_now [[texture(3)]], texture2d<float, access::read> motion_back [[texture(4)]], texture2d<float, access::write> near_before [[texture(5)]],
    texture2d<float, access::write> near_now [[texture(6)]], texture2d<float, access::write> way_back [[texture(7)]], constant float *camera [[buffer(0)]], constant Between &c [[buffer(1)]],
    uint2 p [[thread_position_in_grid]])
{
    if (any(p >= uint2(MOVED))) return;
    const float2 at = (float2(p) + 0.5f) / MOVED;
    const bool found = camera[SHARE] >= 0.3f;            // without a camera nobody can say who moves by itself
    bool own_now = false, own_before = false;
    // The new picture: what stands in the world, and the rest by what the picture before shows where it came from. The plan allows two pixels whatever the speed. But a cell's motion is that of its nearest pixel, so with
    // 200 pixels from one picture to the next it is off by more, and the road was lost.
    {
        const float2 m = motion_now.read(p).xy;
        const float near = max(depth_now.read(p).x, 0.0f);
        float was = near;
        if (all(isfinite(m)) && m.x < 60000.0f) {
            const float4 q = seen_by(camera + TO_BEFORE, at, near);
            const float2 from = at + m;
            const float goes = pixels(m), room = 2.0f * c.unit + 0.03f * goes;
            float away = q.w > 0.0f ? pixels(q.xy - from) : 1e6f;
            if (away > room) {
                const float4 f = seen_by(camera + TO_BEFORE, at, front(depth_now, p));
                if (f.w > 0.0f) away = min(away, pixels(f.xy - from));
            }
            own_now = found && away > 4.0f * c.unit + 0.12f * goes;
            if (away <= room && q.w > 0.0f) was = max(q.z, 0.0f);
            else if (inside_it(from)) { const float there = depth_before.read(cell_of(from)).x; if (like(there, near)) was = there; }
        }
        near_now.write(float4(near_at(was, near, c.t), 0.0f, 0.0f, 1.0f), p);
    }
    // The picture before. Its own motion says where a thing came from. Its camera counts only where the one of both pictures is known. Where one is not, its numbers say that nothing moves (the identity), and the whole world
    // or, in the first picture after a pause, what stands still on the screen would have been taken for something that does as the camera says.
    constant float *const w = camera + TO_OLDER;
    const bool both = found && !(w[0] == 1.0f && w[5] == 1.0f && w[10] == 1.0f && w[15] == 1.0f && w[3] == 0.0f && w[7] == 0.0f && w[11] == 0.0f && w[12] == 0.0f && w[13] == 0.0f && w[14] == 0.0f);
    const float near = max(depth_before.read(p).x, 0.0f);
    const float2 older = motion_before.read(p).xy;
    float2 back = motion_back.read(p).xy;
    float will = near;
    const float4 o = seen_by(camera + TO_OLDER, at, near), q = seen_by(camera + TO_NOW, at, near);
    const float went = pixels(older), room = 2.0f * c.unit + 0.03f * went;
    float away = both && o.w > 0.0f && q.w > 0.0f ? pixels(o.xy - (at + older)) : 1e6f;
    float2 to = q.xy;
    if (both && away > room) {
        const float most = front(depth_before, p);
        const float4 f = seen_by(camera + TO_OLDER, at, most), g = seen_by(camera + TO_NOW, at, most);
        const float other = f.w > 0.0f && g.w > 0.0f ? pixels(f.xy - (at + older)) : 1e6f;
        if (other < away) { away = other; to = g.xy; }
    }
    own_before = both && away > 4.0f * c.unit + 0.12f * went;
    if (away <= room) {
        if (q.w > 0.0f) will = max(q.z, 0.0f);
        back = at - to;
    } else {
        // It moves by itself. Three steps find the place of the new picture whose way leads here.
        const float2 first = all(isfinite(older)) && older.x < 60000.0f ? -older : float2(0.0f);
        float2 go = first;
        bool known = false;
        for (int k = 0; k < 3; k++) {
            if (!inside_it(at + go)) break;
            const uint2 there = cell_of(at + go);
            const float now = depth_now.read(there).x;
            const float2 m = motion_now.read(there).xy;
            if (!like(now, near) || !(m.x < 60000.0f)) break;
            known = true;
            will = now;
            if (pixels(-m - go) < 0.3f * c.unit) break;
            go = -m;
        }
        if (known) back = -go;
        else {
            // The plan's own answer, where what lies there now can be it.
            const float2 there = at - back;
            const float now = back.x < 60000.0f && inside_it(there) ? depth_now.read(cell_of(there)).x : 0.0f;
            if (like(now, near) && pixels(-back - first) < 0.25f * pixels(first) + 12.0f * c.unit) will = now;
            else back = -first;
        }
    }
    near_before.write(float4(near_at(near, will, c.t), 0.0f, 0.0f, 1.0f), p);
    way_back.write(float4(back, own_before ? 1.0f : 0.0f, own_now ? 1.0f : 0.0f), p);
}

kernel void rb_between(texture2d<half> before [[texture(0)]], texture2d<half> now [[texture(1)]], texture2d<float> way_before [[texture(2)]], texture2d<float> way_now [[texture(3)]],
    texture2d<uint, access::read> half_before [[texture(4)]], texture2d<uint, access::read> half_now [[texture(5)]], texture2d<half> middle [[texture(6)]], texture2d<half> shares [[texture(7)]],
    texture2d<uint, access::read> moved_before [[texture(8)]], texture2d<uint, access::read> moved_now [[texture(9)]], texture2d<half, access::write> to [[texture(10)]],
    constant Between &c [[buffer(0)]], uint2 p [[thread_position_in_grid]])
{
    if (p.x >= RS_W || p.y >= RS_H) return;
    const float2 at = (float2(p) + 0.5f) / SIZE;
    const bool back = c.t < 0.5f;                        // the real picture nearer in time is the one before
    const float gone = abs(1.0f - 2.0f * c.t);           // how much of the way from the middle to that one is behind it by then
#define NEAR(u) (back ? before : now).sample(soft, inside(u), level(0)).xyz
#define OTHER(u) (back ? now : before).sample(soft, inside(u), level(0)).xyz
#define WAY(u) (back ? way_before : way_now).sample(soft, (u), level(0)).xy
#define OTHER_WAY(u) (back ? way_now : way_before).sample(soft, (u), level(0)).xy

    // Which place of the middle has come here by then: the one whose way leads here. Four steps find it, except where two things part.
    float2 from = at, way = WAY(at);
    for (int k = 0; k < 4; k++) {
        from = inside(at - gone * way);
        way = WAY(from);
    }
    const bool found = pixels(from + gone * way - at) < c.close;
    const float2 nearer = from + way;                    // the same place in the real picture nearer in time
    half3 seen, there = half3(0.0h), shown = half3(0.0h);
    float share;
    bool gone_out = false;
    if (found) {
        there = NEAR(nearer);
        shown = middle.sample(soft, from, level(0)).xyz;
        gone_out = any(nearer < 0.0f) || any(nearer > 1.0f);
        seen = mix(shown, there, gone_out ? 0.0h : half(c.real));
        share = max(float(shares.sample(soft, from * SHARED, level(0)).y), 0.02f);
    } else {                                             // Two things part here, and what comes out between them is what lies behind both: it is in the nearer picture, and goes with the farther one.
        const float2 other = inside(at - gone * way), other_way = WAY(other);
        const float one = max(thing(half_before, from).near, thing(half_now, from).near), two = max(thing(half_before, other).near, thing(half_now, other).near);
        seen = NEAR(at + (1.0f - gone) * (two < one ? other_way : way));
        share = 0.05f;
    }

    // What is here by then along the title's own motion. V: its way from the picture before to the new one.
    const Thing a = thing(moved_before, at), b = thing(moved_now, at);
    if (a.there || b.there) {
        const bool first = a.there && (!b.there || a.near > b.near * 1.02f);
        const float2 V = first ? a.way / c.t : -b.way / (1.0f - c.t);
        const float2 then = at + (0.5f - c.t) * V, real = back ? at - c.t * V : at + (1.0f - c.t) * V;
        // Mostly both ways are the same one.
        if (!found || pixels(then - from) > 0.3f * c.unit || pixels(real - nearer) > 0.3f * c.unit) {
            const Thing m0 = thing(half_before, then), m1 = thing(half_now, then);
            const float miss = min(m0.there ? pixels(m0.way * 2.0f - V) : 1e6f, m1.there ? pixels(m1.way * 2.0f + V) : 1e6f);
            const float same = 1.0f - ramp(2.0f * c.unit, 6.0f * c.unit, miss);          // the middle shows the same thing there
            const bool shown_there = all(then >= 0.0f) && all(then <= 1.0f);             // and shows that place at all: at the border it may have come in only later, or gone out before
            float mine = max(float(shares.sample(soft, inside(then) * SHARED, level(0)).x), 0.0f);
            const bool sees = back ? a.there : b.there;                                  // the real picture nearer in time shows it as well
            if (sees) {
                // Where the middle shows something else, what is here by then is covered there, or got lost. Then the real picture has it alone, and the shares of that place are about the other thing.
                mine = mix(0.4f, mine, same);
                if (found) seen = mix(shown, there, gone_out ? 0.0h : half(mix(1.0f, c.real, same)));
            } else mine *= max(same, 0.3f);
            const half3 own = NEAR(real);
            half3 halfway = middle.sample(soft, inside(then), level(0)).xyz;
            if (a.there && b.there && pixels(V + b.way / (1.0f - c.t)) < 4.0f * c.unit) {
                // Both real pictures have it, so the middle shows what one of them does or something between. Anything else is a crumb of the network's, or a wire that has grown pale.
                const half3 far = OTHER(back ? at + (1.0f - c.t) * V : at - c.t * V);
                halfway = clamp(halfway, min(own, far), max(own, far));
                // Something that slides over it (a shadow, a light) does not move with it. Then both real pictures differ along this way, and less so along the network's. A wire differs along its own way
                // too, as it lies between two pixels in one of them, but by little of what is between wire and sky. A shadow differs by all of what the two ways show here. Without that the wires had holes.
                if (found) {
                    const float unlike = alike(own, far), worse = apart(own, far) - apart(there, OTHER(from + OTHER_WAY(from)));
                    const bool one_thing = pixels(a.way / c.t + b.way / (1.0f - c.t)) < 4.0f * c.unit;
                    mine *= 1.0f - ramp(0.02f * unlike, 0.10f * unlike, worse) * (one_thing ? ramp(0.3f, 0.6f, worse / max(apart(own, there), 0.01f * unlike)) : 1.0f);
                }
            }
            // The road goes on under the shadow of a car, and the shadow stays beside the car. So a place of the road takes the light along that it had in the picture before, and the new one shows it otherwise or not at
            // all. Then the network's way is right where all three pictures look alike along it. Told by the light around and not by one point: a wire is thinner than that. (At three quarters nothing gains by it.)
            if (back && found && apart(own, there) > 0.02f * alike(own, there)) {
                const float2 onward = at + (1.0f - c.t) * V, further = from + OTHER_WAY(from);
                const bool twice = a.there && b.there;
                half3 o = own, n = there, m = shown, x = OTHER(further), f = twice ? OTHER(onward) : own;
                for (int k = 0; k < 4; k++) {
                    const float2 beside = float2(k % 2 ? 5.0f : -5.0f, k / 2 ? 5.0f : -5.0f) * c.unit / SIZE;
                    o += NEAR(real + beside);
                    n += NEAR(nearer + beside);
                    m += middle.sample(soft, inside(from + beside), level(0)).xyz;
                    x += OTHER(further + beside);
                    if (twice) f += OTHER(onward + beside);
                }
                const float unlike = 5.0f * alike(o / 5.0h, n / 5.0h), light = apart(o, n), agree = max(apart(n, x), apart(n, m)), again = twice ? apart(o, f) : light;
                mine *= 1.0f - ramp(1.0f, 2.0f, light / (agree + 0.025f * unlike)) * ramp(0.3f, 0.7f, again / max(light, 0.001f));
            }
            const half3 along = mix(own, halfway, half(!shown_there ? 0.0f : sees ? same * (1.0f - c.real) : max(same, 0.5f)));
            seen = half3((float3(seen) * share + float3(along) * mine) / (share + mine));
        }
    }

    // What stands still on the picture, whatever moves behind it.
    const half still = clamp(shares.sample(soft, at * SHARED, level(0)).z, 0.0h, 1.0h);
    if (still > 0.0h) seen = mix(seen, mix(before.read(p).xyz, now.read(p).xyz, half(c.t)), still);
    to.write(half4(seen, 1.0h), p);
}
)METAL";

} // namespace rsnet

// Beside a net, which it changes nothing of. There while 3x or 4x is chosen, and gone when the last picture made with it is.
struct API_AVAILABLE(macos(26.0)) RSRow {
    enum { MORE = 2, TURNS = 3, ROOM = 4096 };   // MORE: at 3x the pictures at a third and at two thirds, at 4x those at a quarter and at three quarters
    __strong id<MTLComputePipelineState> shares = nil, between = nil, depths = nil;
    __strong id<MTLTexture> moved[2] = { nil, nil }, taken = nil, out[MORE] = { nil, nil };
    __strong id<MTLTexture> near[2] = { nil, nil }, way = nil;       // how near both pictures' things are at that time, and which way the ones of the picture before go (rb_depths)
    std::vector<rsnet::Step> move[2];            // the plan's steps that move the picture before (0) and the new one (1) to the middle. Here they move them to another time
    std::vector<uint8_t> amount[2];              // their numbers, and at AMOUNT the part of the motion they go
    uint16_t before = 0, now = 0, half_before = 0, half_now = 0, scratch = 0;
    uint16_t motion[2] = { 0, 0 }, depth[2] = { 0, 0 }, back = 0;    // the title's motion and depth in the picture before (0) and the new one (1), and the plan's own way back
    // The rest is for the one thread that hands pictures over.
    __strong id<MTLBuffer> ring = nil;
    __strong id<MTL4ArgumentTable> table = nil;
    __strong id<MTLResidencySet> set = nil, outer = nil;             // its own memory, and the pictures of the caller
    __strong NSMutableSet *there = nil;
    __strong id<MTL4CommandAllocator> rooms[TURNS] = { nil, nil, nil };
    __strong id<MTL4CommandBuffer> lists[TURNS] = { nil, nil, nil };
    __strong id<MTLSharedEvent> event = nil;
    uint64_t told = 0, of_turn[TURNS] = {};
    unsigned turn = 0;
    std::atomic<bool> faulted{ false };
};

// What it reads of one picture. Taken right behind that one's first steps, for the net's motion and depth change places with every picture, and the title may be a picture on by then.
struct RSRowTurn { __strong id<MTLTexture> motion[2] = { nil, nil }, depth[2] = { nil, nil }, back = nil; };

namespace rsnet {

enum { AMOUNT = 16, SHARES_ROW = 962 * 12, CAMERA_BYTES = 216 };      // CAMERA_BYTES: State in redstone-glue.h

// Everything that can fail. Not where pictures are waited for: it compiles.
API_AVAILABLE(macos(26.0))
inline std::shared_ptr<RSRow> rs_row_open(const RSNet *net, std::string &why)
{
    @autoreleasepool {
        const Plan &plan = net->plan;
        const auto none = [&](const std::string &what) { why = what; return std::shared_ptr<RSRow>(); };
        const std::vector<std::string> textures = texture_names(plan), buffers = buffer_names(plan);
        auto t = std::make_shared<RSRow>();
        const auto named = [&](const std::vector<std::string> &all, const char *name, uint16_t &to) { const int i = find(all, name); to = uint16_t(std::max(i, 0)); return i >= 0; };
        if (!named(textures, "flow_before", t->before) || !named(textures, "flow_now", t->now) || !named(textures, "splat_before", t->half_before) || !named(textures, "splat_now", t->half_now) ||
            !named(textures, "motion_before", t->motion[0]) || !named(textures, "motion_now", t->motion[1]) || !named(textures, "depth_before", t->depth[0]) || !named(textures, "depth_now", t->depth[1]) ||
            !named(textures, "motion_back", t->back) || !named(buffers, "scratch", t->scratch)) return none("the plan names its pictures otherwise");
        if (net->buffers[t->scratch].length < ((plan.h + 15) / 16 * 4 + 1) * SHARES_ROW) return none("the plan keeps its shares elsewhere");
        const Picture *picture = nullptr;
        for (const Picture &p : plan.textures) if (p.name == "splat_now") picture = &p;
        if (!picture || picture->format != MTLPixelFormatRG32Uint || picture->w != plan.w / 3 || picture->h != plan.h / 3) return none("the plan moves pictures otherwise");
        for (const uint16_t i : { t->motion[0], t->motion[1], t->depth[0], t->depth[1], t->back })
            if (net->textures[i].width != picture->w || net->textures[i].height != picture->h) return none("the plan keeps motion and depth at another size");

        // The plan's own steps that move a picture to the middle, one group for each: what empties the place, and all that go by the numbers of that move.
        for (int side = 0; side < 2; side++) {
            const int numbers = find(plan.const_names, side ? "splat_half" : "splat_back");
            const uint16_t place = side ? t->half_now : t->half_before;
            const std::vector<Step> &all = net->way.steps;
            size_t first = all.size(), last = 0;
            for (size_t i = 0; i < all.size() && numbers >= 0; i++) for (const Bind &b : all[i].binds) if (b.kind == Const && b.which == numbers) { first = std::min(first, i); last = i; }
            const auto writes = [&](size_t i) { for (const Bind &b : all[i].binds) if (b.kind == Texture && b.which == place) return true; return false; };
            if (first == all.size() || first == 0 || last + 1 >= all.size()) return none("the plan has no steps that move a picture");
            if (!writes(last)) last++;           // for M1 and M2 one more takes the result out of a buffer
            if (!writes(last)) return none("the plan moves a picture elsewhere");
            t->move[side].assign(all.begin() + long(first) - 1, all.begin() + long(last) + 1);
            bool empties = writes(first - 1);
            for (const Bind &a : all[first - 1].binds) for (const Bind &b : all[first].binds) empties = empties || (a.kind == Buffer && b.kind == Buffer && a.which == b.which);
            if (!empties) return none("the plan does not empty the place a picture is moved to");
            for (const Step &s : t->move[side]) {
                if (s.how != Groups || s.when != Always || s.jitter >= 0) return none("the plan moves a picture in another way");
                for (const Bind &b : s.binds) if (b.kind == Frame || (b.kind == Const && b.which != numbers)) return none("the plan moves a picture by more numbers");
            }
            // They go by this motion and this depth, and here by those of rb_depths instead.
            bool goes = false, deep = false;
            for (const Step &s : t->move[side]) for (const Bind &b : s.binds) if (b.kind == Texture) { goes = goes || b.which == (side ? t->motion[1] : t->back); deep = deep || b.which == t->depth[side]; }
            if (!goes || !deep) return none("the plan moves a picture by another motion");
            t->amount[side] = plan.consts[size_t(numbers)];
            float half = 0;
            if (t->amount[side].size() < AMOUNT + sizeof half) return none("the plan has other numbers for a move");
            memcpy(&half, t->amount[side].data() + AMOUNT, sizeof half);
            if (half != 0.5f) return none("the plan does not move a picture to the middle");
        }

        const auto texture = [&](MTLPixelFormat format, unsigned w, unsigned h, MTLTextureUsage more, NSString *label) {
            MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:format width:w height:h mipmapped:NO];
            d.usage = MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite | more;
            d.storageMode = MTLStorageModePrivate;
            d.hazardTrackingMode = MTLHazardTrackingModeUntracked;
            id<MTLTexture> made = [net->device newTextureWithDescriptor:d];
            made.label = label;
            return made;
        };
        for (int side = 0; side < 2; side++)
            t->moved[side] = texture(picture->format, picture->w, picture->h, picture->atomic ? MTLTextureUsageShaderAtomic : 0, side ? @"Redstone now, at another time" : @"Redstone before, at another time");
        t->taken = texture(MTLPixelFormatRGBA16Float, (plan.w + 15) / 16 * 4, (plan.h + 15) / 16 * 4, 0, @"Redstone shares");
        for (int side = 0; side < 2; side++) t->near[side] = texture(MTLPixelFormatR32Float, picture->w, picture->h, 0, side ? @"Redstone near now" : @"Redstone near before");
        t->way = texture(MTLPixelFormatRGBA16Float, picture->w, picture->h, 0, @"Redstone way back");
        if (!t->moved[0] || !t->moved[1] || !t->taken || !t->near[0] || !t->near[1] || !t->way) return none("no memory for the pictures at other times");
        MTLCompileOptions *options = [MTLCompileOptions new];
        options.mathMode = MTLMathModeRelaxed;
        NSMutableDictionary *macros = [@{ @"RS_W": @(plan.w), @"RS_H": @(plan.h) } mutableCopy];
        if (net->format == MTLPixelFormatRGBA16Float) macros[@"RS_PQ"] = @1;
        options.preprocessorMacros = macros;
        NSError *error = nil;
        id<MTLLibrary> library = [net->device newLibraryWithSource:@(TIMES) options:options error:&error];
        const auto program = [&](NSString *name) -> id<MTLComputePipelineState> {
            id<MTLFunction> f = [library newFunctionWithName:name];
            return f ? [net->device newComputePipelineStateWithFunction:f error:&error] : nil;
        };
        t->shares = program(@"rb_shares");
        t->between = program(@"rb_between");
        t->depths = program(@"rb_depths");
        for (id<MTLComputePipelineState> p : { t->shares, t->between, t->depths })
            if (!p || p.maxTotalThreadsPerThreadgroup < 64) return none("the step for pictures at other times was not made: " + (p ? std::string("this chip runs too few threads at once") : string_of(error)));
        for (int i = 0; i < RSRow::MORE; i++) {
            t->out[i] = texture(net->format, plan.w, plan.h, MTLTextureUsageRenderTarget, @"Redstone, another time");
            if (!t->out[i]) return none("no memory for the pictures at other times");
        }
        why = "no memory or no command buffer for the pictures at other times";
        t->ring = [net->device newBufferWithLength:RSRow::TURNS * RSRow::ROOM options:MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked];
        t->event = [net->device newSharedEvent];
        MTL4ArgumentTableDescriptor *d = [MTL4ArgumentTableDescriptor new];
        d.maxBufferBindCount = 31;
        d.maxTextureBindCount = SLOTS;
        d.maxSamplerStateBindCount = 16;
        d.initializeBindings = YES;
        d.label = @"Redstone, other times";
        t->table = [net->device newArgumentTableWithDescriptor:d error:nil];
        MTLResidencySetDescriptor *s = [MTLResidencySetDescriptor new];
        s.label = @"Redstone, other times";
        t->set = [net->device newResidencySetWithDescriptor:s error:nil];
        t->there = [NSMutableSet new];
        if (!t->ring || !t->event || !t->table || !t->set) return nullptr;
        for (int i = 0; i < RSRow::TURNS; i++) {
            t->rooms[i] = [net->device newCommandAllocator]; t->lists[i] = [net->device newCommandBuffer];
            if (!t->rooms[i] || !t->lists[i]) return nullptr;
        }
        for (id<MTLTexture> x : { t->moved[0], t->moved[1], t->taken, t->near[0], t->near[1], t->way, t->out[0], t->out[1] }) [t->set addAllocation:x];
        [t->set addAllocation:t->ring];
        [t->set commit];
        why.clear();
        return t;
    }
}

} // namespace rsnet

// Behind redstone_make's own encoding of a picture.
API_AVAILABLE(macos(26.0))
inline RSRowTurn rs_row_of(const RSNet *net, const RSRow &r)
{
    // This picture's motion and depth have changed places with the ones before for the next picture (rs_finish), and are found there.
    const auto at = [&](uint16_t which) -> id<MTLTexture> {
        for (const auto &pair : net->plan.swaps) { if (which == pair.first) return net->textures[pair.second]; if (which == pair.second) return net->textures[pair.first]; }
        return net->textures[which];
    };
    RSRowTurn t;
    for (int i = 0; i < 2; i++) { t.motion[i] = at(r.motion[i]); t.depth[i] = at(r.depth[i]); }
    t.back = at(r.back);
    return t;
}

// Puts the pictures at at[0] to at[n - 1], none of them the middle, into out[0] to out[n - 1]. On the thread that hands pictures over, when the one in the middle is made or on its way on `queue`:
// what is committed there afterwards finds them. mine: the net's memory. False: there are none (`why`), and nothing is held up.
API_AVAILABLE(macos(26.0))
inline bool rs_row_make(const RSNet *net, id<MTLResidencySet> mine, const std::shared_ptr<RSRow> &r, const RSRowTurn &turn, const float *at, int n, id<MTLTexture> before, id<MTLTexture> now, id<MTLTexture> middle,
                        id<MTLBuffer> camera, id<MTL4CommandQueue> queue, id keep, std::string &why)
{
    using namespace rsnet;
    const Plan &plan = net->plan;
    const auto refuse = [&](const char *what) { why = what; return false; };
    if (n < 1 || n > RSRow::MORE) return refuse("so many pictures are not made");
    for (int i = 0; i < n; i++) if (!(at[i] > 0.01f && at[i] < 0.99f)) return refuse("not a time between two pictures");
    for (id<MTLTexture> x : { before, now, middle }) if (!texture_fits(x, net->device, net->format, plan.w, plan.h, MTLTextureUsageShaderRead)) return refuse("a picture of another size, format or use");
    if (!camera || camera.length < CAMERA_BYTES) return refuse("the camera has too few bytes");
    if (r->faulted) return refuse("the graphics chip refused its work");
    const unsigned slot = r->turn = (r->turn + 1) % RSRow::TURNS;
    if (r->of_turn[slot] && ![r->event waitUntilSignaledValue:r->of_turn[slot] timeoutMS:200]) return refuse("the graphics chip was not through with the pictures before");
    // The caller's pictures take turns, so after a few of them nothing is new. A set that is in use only grows.
    if (!r->outer || r->there.count > 9) {
        id<MTLResidencySet> other = [net->device newResidencySetWithDescriptor:[MTLResidencySetDescriptor new] error:nil];
        if (!other) return refuse("no residency set for the pictures");
        r->outer = other;
        [r->there removeAllObjects];
    }
    bool grew = false;
    for (id<MTLTexture> x : { before, now, middle }) if (![r->there containsObject:x]) { [r->outer addAllocation:x]; [r->there addObject:x]; grew = true; }
    if (grew) [r->outer commit];
    id<MTLResidencySet> const outer = r->outer;
    size_t used = 0;
    const auto put = [&](const void *bytes, size_t length) -> uint64_t {
        const size_t from = (used + 255) & ~size_t(255);
        if (from + length > RSRow::ROOM) return 0;
        used = from + length;
        memcpy(static_cast<char *>(r->ring.contents) + size_t(slot) * RSRow::ROOM + from, bytes, length);
        return r->ring.gpuAddress + size_t(slot) * RSRow::ROOM + from;
    };
    const float unit = float(plan.h) / 1080;
    uint64_t numbers[RSRow::MORE], amounts[RSRow::MORE][2];
    for (int i = 0; i < n; i++) {
        const float own[4] = { at[i], 1.5f * unit, 0.65f, unit };
        numbers[i] = put(own, sizeof own);
        for (int side = 0; side < 2; side++) {
            std::vector<uint8_t> amount = r->amount[side];
            const float part = side ? 1 - at[i] : at[i];
            memcpy(amount.data() + AMOUNT, &part, sizeof part);
            amounts[i][side] = put(amount.data(), amount.size());
        }
        if (!numbers[i] || !amounts[i][0] || !amounts[i][1]) return refuse("the numbers of the pictures take more room than there is");
    }

    id<MTL4CommandBuffer> list = r->lists[slot];
    id<MTL4ArgumentTable> table = r->table;
    [r->rooms[slot] reset];
    [list beginCommandBufferWithAllocator:r->rooms[slot]];
    [list useResidencySet:mine];
    [list useResidencySet:r->set];
    [list useResidencySet:outer];
    id<MTL4ComputeCommandEncoder> e = [list computeCommandEncoder];
    e.label = @"Redstone, at other times";
    [e setArgumentTable:table];
    const auto barrier = [&] { [e barrierAfterEncoderStages:MTLStageDispatch beforeEncoderStages:MTLStageDispatch visibilityOptions:MTL4VisibilityOptionDevice]; };
    const MTLSize tile = MTLSizeMake(8, 8, 1);
    // An event ahead of this list orders it behind the act that made the middle; this makes what that wrote seen.
    [e barrierAfterQueueStages:MTLStageDispatch beforeStages:MTLStageDispatch visibilityOptions:MTL4VisibilityOptionDevice];
    [e setComputePipelineState:r->shares];
    [table setAddress:net->buffers[r->scratch].gpuAddress atIndex:0];
    [table setTexture:r->taken.gpuResourceID atIndex:0];
    [e dispatchThreads:MTLSizeMake(r->taken.width, r->taken.height, 1) threadsPerThreadgroup:tile];
    for (int i = 0; i < n; i++) {
        barrier();
        // Behind the middle the plan's own order of what is nearer does: what the new picture shows is right there. (HybridMac measured no difference at three quarters.)
        const bool ours = at[i] < 0.5f;
        if (ours) {
            [e setComputePipelineState:r->depths];
            id<MTLTexture> const with[8] = { turn.motion[0], turn.depth[0], turn.motion[1], turn.depth[1], turn.back, r->near[0], r->near[1], r->way };
            for (NSUInteger k = 0; k < 8; k++) [table setTexture:with[k].gpuResourceID atIndex:k];
            [table setAddress:camera.gpuAddress atIndex:0];
            [table setAddress:numbers[i] atIndex:1];
            [e dispatchThreads:MTLSizeMake(r->way.width, r->way.height, 1) threadsPerThreadgroup:tile];
            barrier();
        }
        const auto taken_from = [&](uint16_t which) -> id<MTLTexture> {
            if (which == r->back) return ours ? r->way : turn.back;
            for (int k = 0; k < 2; k++) {
                if (which == r->depth[k]) return ours ? r->near[k] : turn.depth[k];
                if (which == r->motion[k]) return turn.motion[k];
            }
            return net->textures[which];
        };
        for (int side = 0; side < 2; side++) {
            const uint16_t place = side ? r->half_now : r->half_before;
            for (const Step &s : r->move[side]) {
                if (&s != r->move[side].data()) barrier();
                [e setComputePipelineState:net->programs[size_t(s.run)]];
                for (const Bind &b : s.binds) switch (b.kind) {
                    case Texture: [table setTexture:(b.which == place ? r->moved[side] : taken_from(b.which)).gpuResourceID atIndex:b.slot]; break;
                    case Sampler: [table setSamplerState:net->samplers[b.which].gpuResourceID atIndex:b.slot]; break;
                    case Const: [table setAddress:amounts[i][side] atIndex:b.slot]; break;
                    case Buffer: [table setAddress:net->buffers[b.which].gpuAddress + b.offset atIndex:b.slot]; break;
                    case Frame: break;
                }
                [e dispatchThreadgroups:s.groups threadsPerThreadgroup:s.threads];
            }
            barrier();
        }
        [e setComputePipelineState:r->between];
        id<MTLTexture> const with[11] = { before, now, net->textures[r->before], net->textures[r->now], net->textures[r->half_before], net->textures[r->half_now], middle, r->taken,
                                          r->moved[0], r->moved[1], r->out[i] };
        for (NSUInteger k = 0; k < 11; k++) [table setTexture:with[k].gpuResourceID atIndex:k];
        [table setAddress:numbers[i] atIndex:0];
        [e dispatchThreads:MTLSizeMake(plan.w, plan.h, 1) threadsPerThreadgroup:tile];
    }
    [e endEncoding];
    [list endCommandBuffer];
    MTL4CommitOptions *options = [MTL4CommitOptions new];
    const std::shared_ptr<RSRow> held = r;
    [options addFeedbackHandler:^(id<MTL4CommitFeedback> fb) { (void)outer; (void)keep; if (fb.error) held->faulted = true; }];
    [queue commit:&list count:1 options:options];
    [queue signalEvent:r->event value:r->of_turn[slot] = ++r->told];
    [queue waitForEvent:r->event value:r->told];
    return true;
}
