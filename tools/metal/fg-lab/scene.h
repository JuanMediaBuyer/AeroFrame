// SPDX-License-Identifier: GPL-3.0-or-later
// A street made of boxes, capsules and a wet road, for lab.mm: every picture at any time, with its depth, its motion and what is to be seen in it.
#pragma once
static const char *const SCENE = R"METAL(
#include <metal_stdlib>
using namespace metal;
struct Prim { float4 a; float4 b; float4 half_; int4 k; };      // box: a = middle, yaw; half_. capsule: a, b = ends, a.w = radius. k: kind, look, class, seed
struct Cam { float4 at; float4 right; float4 up; float4 ahead; float2 tan_; float2 jitter; int count; int samples; int first; int pad; };
struct Hit { float t; int i; float3 n; float3 p; };
constant float FAR = 1e6f;

static float hash(float3 p) { p = fract(p * 0.3183099f + 0.1f); p *= 17; return fract(p.x * p.y * p.z * (p.x + p.y + p.z)); }
static float noise(float2 x, float s) {
    const float2 i = floor(x), f = x - i, u = f * f * (3 - 2 * f);
    return mix(mix(hash(float3(i, s)), hash(float3(i + float2(1, 0), s)), u.x), mix(hash(float3(i + float2(0, 1), s)), hash(float3(i + 1, s)), u.x), u.y);
}
static float3 turned(float3 v, float yaw) { const float c = cos(yaw), s = sin(yaw); return float3(c * v.x + s * v.z, v.y, -s * v.x + c * v.z); }
static bool box(float3 o, float3 d, float3 h, thread float &t, thread float3 &n) {
    const float3 m = 1 / d, k = abs(m) * h, a = -m * o - k, b = -m * o + k;
    const float near = max(max(a.x, a.y), a.z), far = min(min(b.x, b.y), b.z);
    if (near > far || near < 1e-3f || near >= t) return false;
    t = near;
    n = -sign(d) * step(a.yzx, a.xyz) * step(a.zxy, a.xyz);
    return true;
}
static bool capsule(float3 o, float3 d, float3 a, float3 b, float r, thread float &t, thread float3 &n) {
    const float3 ba = b - a, oa = o - a;
    const float bb = dot(ba, ba), bd = dot(ba, d), bo = dot(ba, oa), dO = dot(d, oa), oo = dot(oa, oa);
    float A = bb - bd * bd, B = bb * dO - bo * bd, C = bb * oo - bo * bo - r * r * bb, h = B * B - A * C;
    if (h < 0) return false;
    float x = (-B - sqrt(h)) / A;
    const float y = bo + x * bd;
    if (!(y > 0 && y < bb)) {
        const float3 oc = y <= 0 ? oa : o - b;
        B = dot(d, oc); C = dot(oc, oc) - r * r; h = B * B - C;
        if (h <= 0) return false;
        x = -B - sqrt(h);
    }
    if (x < 1e-3f || x >= t) return false;
    t = x;
    const float3 p = o + x * d;
    n = normalize(p - a - ba * saturate(dot(p - a, ba) / bb));
    return true;
}
static Hit cast(float3 o, float3 d, const device Prim *w, int count, bool any, float reach) {
    Hit h = { reach, -1, 0, 0 };
    if (d.y < -1e-6f) { const float t = -o.y / d.y; if (t > 1e-3f && t < h.t) { h.t = t; h.i = -2; h.n = float3(0, 1, 0); } }
    if (any && h.i != -1) return h;
    for (int i = 0; i < count; i++) {
        const Prim p = w[i];
        if (p.k.x == 0) {
            float3 n;
            if (box(turned(o - p.a.xyz, -p.a.w), turned(d, -p.a.w), p.half_.xyz, h.t, n)) { h.i = i; h.n = turned(n, p.a.w); if (any) return h; }
        } else if (capsule(o, d, p.a.xyz, p.b.xyz, p.a.w, h.t, h.n)) { h.i = i; if (any) return h; }
    }
    h.p = o + h.t * d;
    return h;
}
static float3 sky(float3 d) {
    const float up = saturate(d.y);
    const float2 c = d.xz / max(d.y + 0.15f, 0.05f);
    const float cloud = smoothstep(0.45f, 0.8f, 0.6f * noise(c * 1.3f, 1) + 0.3f * noise(c * 3, 2) + 0.1f * noise(c * 9, 3)) * smoothstep(0.0f, 0.2f, d.y);
    return mix(mix(float3(0.80f, 0.86f, 0.93f), float3(0.25f, 0.47f, 0.85f), pow(up, 0.6f)), float3(1.0f, 0.98f, 0.95f), cloud);
}
constant float3 SUN = float3(0.45f, 0.72f, -0.53f);
// The look of a surface: colour, and how much it mirrors.
static float4 look(thread const Hit &h, const device Prim *w, float3 eye) {
    const float far = 1 / (1 + 0.03f * distance(eye, h.p));                        // fine grain fades away with distance
    if (h.i == -2) {
        const float x = abs(h.p.x), z = h.p.z;
        float g = 0.6f * noise(h.p.xz * 3, 4) + 0.4f * mix(0.5f, noise(h.p.xz * 23, 5), far);
        if (x < 7.2f) {
            const bool line = (x < 0.09f && fract(z / 6) < 0.5f) || abs(x - 3.6f) < 0.07f || abs(x - 6.9f) < 0.09f;
            const float wet = smoothstep(0.42f, 0.62f, noise(h.p.xz * float2(0.35f, 0.12f), 6));
            return float4(line ? float3(0.85f, 0.83f, 0.75f) : float3(0.16f, 0.16f, 0.17f) * (0.6f + 0.8f * g), line ? 0.05f : 0.06f + 0.5f * wet);
        }
        if (x < 11) { const float2 q = fract(h.p.xz / 1.2f); const float j = step(0.03f, q.x) * step(0.03f, q.y); return float4(float3(0.55f, 0.53f, 0.50f) * (0.7f + 0.5f * g) * mix(0.55f, 1.0f, j), 0.02f); }
        return float4(float3(0.24f, 0.36f, 0.14f) * (0.5f + g), 0);
    }
    const Prim p = w[h.i];
    const float3 l = p.k.x == 0 ? turned(h.p - p.a.xyz, -p.a.w) : h.p - p.a.xyz;
    const float s = float(p.k.w);
    switch (p.k.y) {
        case 0: {                                                                       // a house: windows that mirror
            const float2 q = abs(h.n.y) > 0.5f ? l.xz : float2(abs(h.n.x) > abs(h.n.z) ? l.z : l.x, h.p.y);
            const float2 f = fract(q / float2(2.4f, 3.1f));
            const bool glass = abs(h.n.y) < 0.5f && f.x > 0.25f && f.x < 0.75f && f.y > 0.3f && f.y < 0.8f;
            const float3 wall = mix(float3(0.72f, 0.60f, 0.48f), float3(0.62f, 0.66f, 0.70f), hash(float3(s, 1, 2))) * (0.75f + 0.35f * noise(q * 5, s));
            return glass ? float4(0.05f, 0.07f, 0.09f, 0.55f) : float4(wall, 0);
        }
        case 1: {                                                                       // paint, by seed
            const float3 c = 0.12f + 0.75f * float3(hash(float3(s, 3, 1)), hash(float3(s, 5, 1)), hash(float3(s, 7, 1)));
            return float4(c * (abs(l.y) < 0.05f ? 0.4f : 1.0f), 0.28f);
        }
        case 2: return float4(0.03f, 0.04f, 0.05f, 0.5f);                               // a car's glass
        case 3: return float4(float3(0.03f) + 0.05f * step(0.5f, fract(8 * (l.y + l.z))), 0.02f);       // tyres, wires
        case 4: { const float3 c = 0.15f + 0.7f * float3(hash(float3(s, 2, 9)), hash(float3(s, 4, 9)), hash(float3(s, 6, 9))); return float4(c * (0.7f + 0.5f * step(0.5f, fract(h.p.y * 9))), 0); }   // cloth
        case 5: return float4(0.78f, 0.58f, 0.45f, 0);                                  // skin
        case 6: return float4(0.9f, 0.12f, 0.08f, 0.1f);                                // lamps behind
        case 7: return float4(0.55f, 0.57f, 0.58f, 0.15f);                              // steel
        default: return float4(float3(0.20f, 0.42f, 0.16f) * (0.5f + noise(l.xz * 7 + l.y * 3, s)), 0);  // leaves
    }
}
static float3 lit(thread const Hit &h, float3 albedo, const device Prim *w, int count) {
    const float3 sun = normalize(SUN);
    const float c = saturate(dot(h.n, sun));
    const float open = c > 0 ? (cast(h.p + h.n * 0.01f, sun, w, count, true, 80.0f).i == -1 ? 1.0f : 0.0f) : 0.0f;
    return albedo * (c * open * float3(1.25f, 1.15f, 1.0f) + (0.45f + 0.2f * h.n.y) * float3(0.75f, 0.85f, 1.0f));
}
static float3 ray(constant Cam &c, float2 uv) { const float2 n = uv * float2(2, -2) + float2(-1, 1); return normalize(c.ahead.xyz + n.x * c.tan_.x * c.right.xyz + n.y * c.tan_.y * c.up.xyz); }
static float3 seen(constant Cam &c, float3 d, const device Prim *w) {
    const Hit h = cast(c.at.xyz, d, w, c.count, false, FAR);
    if (h.i == -1) return sky(d);
    const float4 m = look(h, w, c.at.xyz);
    float3 v = lit(h, m.xyz, w, c.count);
    if (m.w > 0) {
        const float3 r = reflect(d, h.n);
        const float k = m.w + (1 - m.w) * pow(1 - saturate(-dot(d, h.n)), 5.0f) * min(1.0f, 4 * m.w);
        const Hit g = cast(h.p + h.n * 0.01f, r, w, c.count, false, FAR);
        v = mix(v, g.i == -1 ? sky(r) : lit(g, look(g, w, h.p).xyz, w, c.count), k);
    }
    const float t = distance(c.at.xyz, h.p);
    return mix(v, float3(0.80f, 0.86f, 0.93f), 1 - exp(-t * 0.0022f));
}
kernel void colour(texture2d<float, access::read_write> out [[texture(0)]], constant Cam &c [[buffer(0)]], const device Prim *w [[buffer(1)]], uint2 at [[thread_position_in_grid]]) {
    const float2 size = float2(out.get_width(), out.get_height());
    const int side = c.samples;
    float3 sum = 0;
    for (int x = 0; x < side; x++) {
        const float2 o = (float2(x, c.first) + 0.5f) / side;
        const float2 turned_ = float2(o.x * 0.9f + o.y * 0.3f, o.y * 0.9f - o.x * 0.3f) - float2(0.6f, 0.3f) + 0.5f;
        sum += pow(saturate(seen(c, ray(c, (float2(at) + turned_ + c.jitter) / size), w)), 1 / 2.2f);
    }
    const float3 so_far = c.first ? out.read(at).xyz : 0;
    out.write(float4(so_far + sum / float(side * side), 1), at);
}
static float3 moved(thread const Hit &h, const device Prim *w, const device Prim *W) {
    if (h.i == -2) return h.p;
    const Prim p = w[h.i], q = W[h.i];
    if (p.k.x == 0) return q.a.xyz + turned(turned(h.p - p.a.xyz, -p.a.w), q.a.w);
    const float3 ba = p.b.xyz - p.a.xyz;
    const float s = saturate(dot(h.p - p.a.xyz, ba) / dot(ba, ba));
    return h.p + mix(q.a.xyz - p.a.xyz, q.b.xyz - p.b.xyz, s);
}
static float3 onto(constant Cam &c, float3 p) { const float3 v = p - c.at.xyz; const float z = dot(v, c.ahead.xyz); return float3(dot(v, c.right.xyz) / (z * c.tan_.x) * 0.5f + 0.5f, 0.5f - 0.5f * dot(v, c.up.xyz) / (z * c.tan_.y), z); }
// Depth as the title has it (near / distance, 0 far away) and motion from now to before in pixels.
kernel void guide(texture2d<float, access::write> depth [[texture(0)]], texture2d<float, access::write> motion [[texture(1)]], constant Cam &c [[buffer(0)]],
                  const device Prim *w [[buffer(1)]], constant Cam &C [[buffer(2)]], const device Prim *W [[buffer(3)]], uint2 at [[thread_position_in_grid]]) {
    const float2 size = float2(depth.get_width(), depth.get_height()), uv = (float2(at) + 0.5f + c.jitter) / size;
    const float3 d = ray(c, uv);
    const Hit h = cast(c.at.xyz, d, w, c.count, false, FAR);
    const float3 p = h.i == -1 ? c.at.xyz + d * 1e5f : h.p, before = h.i == -1 ? p + (C.at.xyz - c.at.xyz) : moved(h, w, W);
    const float3 to = onto(C, before);
    depth.write(float4(h.i == -1 ? 0 : 0.1f / dot(p - c.at.xyz, c.ahead.xyz), 0, 0, 1), at);
    motion.write(float4((to.xy - uv) * size, 0, 1), at);
}
// What is to be seen between two pictures: its class (bits 0 to 3), 16 where it mirrors, 32 hidden in the picture before, 64 hidden in the one after.
kernel void classes(texture2d<uint, access::write> out [[texture(0)]], constant Cam &c [[buffer(0)]], const device Prim *w [[buffer(1)]], constant Cam &B [[buffer(2)]],
                    const device Prim *wb [[buffer(3)]], constant Cam &A [[buffer(4)]], const device Prim *wa [[buffer(5)]], uint2 at [[thread_position_in_grid]]) {
    const float2 size = float2(out.get_width(), out.get_height());
    const float3 d = ray(c, (float2(at) + 0.5f) / size);
    const Hit h = cast(c.at.xyz, d, w, c.count, false, FAR);
    uint k = h.i == -1 ? 1 : h.i == -2 ? 0 : uint(w[h.i].k.z);
    if (h.i != -1 && look(h, w, c.at.xyz).w > 0.2f) k |= 16;
    for (int i = 0; i < 2; i++) {
        constant Cam &o = i ? A : B;
        const device Prim *q = i ? wa : wb;
        const float3 p = h.i == -1 ? o.at.xyz + d * 1e5f : moved(h, w, q), s = onto(o, p);
        bool hidden = !(s.z > 0) || any(s.xy < 0) || any(s.xy > 1);
        if (!hidden) { const float far = distance(p, o.at.xyz); const Hit g = cast(o.at.xyz, normalize(p - o.at.xyz), q, c.count, false, FAR); hidden = g.i != -1 && g.t < far * 0.995f - 0.01f; }
        if (hidden) k |= i ? 64 : 32;
    }
    out.write(k, at);
}
// Every pixel of a wire, as wire-overlay.h lists them: the wires alone, drawn at the size shown, where nothing is in front.
struct Wires { atomic_uint groups; uint one[2]; atomic_uint count; uint2 at[131072]; };
kernel void wires(texture2d<uint, access::write> like [[texture(0)]], constant Cam &c [[buffer(0)]], const device Prim *w [[buffer(1)]], device Wires &out [[buffer(2)]], uint2 at [[thread_position_in_grid]]) {
    const float2 size = float2(like.get_width(), like.get_height());
    float z = 0;
    for (int i = 0; i < 4; i++) {
        const Hit h = cast(c.at.xyz, ray(c, (float2(at) + float2(i & 1, i >> 1) * 0.5f + 0.25f) / size), w, c.count, false, FAR);
        if (h.i >= 0 && w[h.i].k.z == 6 && w[h.i].k.y == 3) z = max(z, 0.1f / dot(h.p - c.at.xyz, c.ahead.xyz));
    }
    if (!(z > 0)) return;
    const uint n = atomic_fetch_add_explicit(&out.count, 1u, memory_order_relaxed);
    if (n >= 131072u) return;
    out.at[n] = uint2(at.x | at.y << 16u, as_type<uint>(z));
    atomic_fetch_max_explicit(&out.groups, n / 64u + 1u, memory_order_relaxed);
}
)METAL";
