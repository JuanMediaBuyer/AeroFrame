// SPDX-License-Identifier: GPL-3.0-or-later
// What stands and moves in the street of scene.h at a time in seconds, and where the camera is.
#pragma once
#include <simd/simd.h>
#include <cmath>
#include <vector>
struct V { simd_float3 v; V(float x, float y, float z) : v(simd_make_float3(x, y, z)) {} V(simd_float3 o) : v(o) {} operator simd_float3() const { return v; } };
struct Prim { simd_float4 a, b, half; simd_int4 k; };
struct Cam { simd_float4 at, right, up, ahead; simd_float2 tan, jitter; int count, samples, first, pad; };
enum What { GROUND, SKY, HOUSE, CAR, OWN, PEOPLE, THIN };
struct Shot { std::vector<Prim> w; Cam cam; };

static inline float rnd(int i) { const float x = std::sin(float(i) * 127.1f) * 43758.547f; return x - std::floor(x); }
static void box(std::vector<Prim> &w, V at, float yaw, V half, int look, int cls, int seed) { w.push_back({ simd_make_float4(at.v, yaw), {}, simd_make_float4(half.v, 0), { 0, look, cls, seed } }); }
static void rod(std::vector<Prim> &w, V a, V b, float r, int look, int cls, int seed) { w.push_back({ simd_make_float4(a.v, r), simd_make_float4(b.v, 0), {}, { 1, look, cls, seed } }); }
static simd_float3 turn(V o, float yaw) { const simd_float3 v = o; const float c = cosf(yaw), s = sinf(yaw); return simd_make_float3(c * v.x + s * v.z, v.y, -s * v.x + c * v.z); }
static void car(std::vector<Prim> &w, V at_, float yaw, int cls, int seed)
{
    const simd_float3 at = at_;
    const auto part = [&](V o, V half, int look) { box(w, at + turn(o, yaw), yaw, half, look, cls, seed); };
    part({ 0, .62f, 0 }, { .92f, .32f, 2.2f }, 1);
    part({ 0, 1.15f, -.2f }, { .78f, .26f, 1.1f }, 2);
    part({ 0, 1.43f, -.2f }, { .74f, .03f, .95f }, 1);
    for (int s : { -1, 1 }) part({ s * .7f, .72f, -2.21f }, { .16f, .07f, .02f }, 6);
    for (int s : { -1, 1 }) for (int e : { -1, 1 }) { const simd_float3 o = simd_make_float3(s * .84f, .34f, e * 1.4f); rod(w, at + turn(o - simd_make_float3(.09f, 0, 0), yaw), at + turn(o + simd_make_float3(.09f, 0, 0), yaw), .33f, 3, cls, seed); }
}
static void person(std::vector<Prim> &w, V at_, float yaw, float stride, int seed)
{
    const simd_float3 at = at_;
    const auto p = [&](float x, float y, float z) { return at + turn({ x, y, z }, yaw); };
    const float s = .32f * sinf(stride);
    rod(w, p(0, 1.05f, 0), p(0, 1.42f, .02f), .19f, 4, PEOPLE, seed);
    rod(w, p(0, 1.68f, .03f), p(0, 1.74f, .03f), .11f, 5, PEOPLE, seed);
    rod(w, p(-.1f, .92f, 0), p(-.1f, .08f, s), .075f, 4, PEOPLE, seed + 50);
    rod(w, p(.1f, .92f, 0), p(.1f, .08f, -s), .075f, 4, PEOPLE, seed + 50);
    rod(w, p(-.26f, 1.4f, 0), p(-.29f, .85f, -s * .9f), .05f, 5, PEOPLE, seed);
    rod(w, p(.26f, 1.4f, 0), p(.29f, .85f, s * .9f), .05f, 5, PEOPLE, seed);
}
// 0 drive: 35 m/s behind one's own car. 1 turn: the same car in a bend, the camera swings 80 degrees a second. 2 walk: on foot, cars cross near by, slow pan.
static Shot shot(int scene, double T, float aspect)
{
    Shot s;
    const float t = float(T);
    auto &w = s.w;
    const float speed = scene == 0 ? 35 : scene == 1 ? 16 : 1.6f, z0 = speed * t;
    // Houses, poles with wires between them, a fence and trees: the same every 40 m.
    const int base = 0;
    for (int i = base; i < base + 9; i++) for (int side : { -1, 1 }) {
        const int id = i * 2 + (side > 0);
        const float h = 5 + 14 * rnd(id);
        box(w, { side * (17.f + 2 * rnd(id + 90)), h, i * 22.f }, 0, { 5, h, 8.5f + 2 * rnd(id + 40) }, 0, HOUSE, id);
    }
    for (int i = -1; i < 9; i++) {
        const float z = i * 24.f + 7;
        rod(w, { 7.9f, 0, z }, { 7.9f, 8.2f, z }, .09f, 7, THIN, i);
        rod(w, { 6.7f, 7.8f, z }, { 9.1f, 7.8f, z }, .05f, 7, THIN, i);
        for (float x : { 6.8f, 7.9f, 9.0f }) for (int k = 0; k < 4; k++) {
            const auto hang = [&](int q) { const float u = q / 4.f; return simd_make_float3(x, 7.85f - 3.2f * u * (1 - u), z + 24 * u); };
            rod(w, hang(k), hang(k + 1), .014f, 3, THIN, i);
        }
        rod(w, { -7.8f, 0, z + 9 }, { -7.8f, 5.6f, z + 9 }, .06f, 7, THIN, i);
        rod(w, { -7.8f, 5.6f, z + 9 }, { -5.9f, 5.9f, z + 9 }, .045f, 7, THIN, i);
    }
    for (int i = 0; i < 46; i++) rod(w, { -10.7f, 0, 6 + i * .55f }, { -10.7f, 1.25f, 6 + i * .55f }, .018f, 7, THIN, i);
    rod(w, { -10.7f, 1.2f, 6 }, { -10.7f, 1.2f, 31 }, .022f, 7, THIN, 0);
    for (int i = 0; i < 5; i++) { const float z = 14 + 34 * i; rod(w, { 10.2f, 0, z }, { 10.2f, 3, z }, .14f, 3, HOUSE, i); rod(w, { 10.2f, 3.6f, z }, { 10.2f, 4.8f, z }, 1.3f, 8, HOUSE, i); }
    // People on both pavements, two on the road's edge.
    for (int i = 0; i < 13; i++) {
        const int side = i & 1 ? 1 : -1, way = i % 3 ? 1 : -1;
        const float v = 1.1f + rnd(i + 7), x = side * (8.5f + 1.7f * rnd(i + 30)), z = (scene == 2 ? 3.f : 9.f) + i * (scene == 2 ? 1.7f : 7.f) + way * v * t;
        person(w, { x, 0, z }, way > 0 ? 0 : float(M_PI), 5.2f * v * t + i, i);
    }
    simd_float3 eye; float yaw = 0, pitch = -.06f;
    if (scene == 2) {
        for (int i = 0; i < 3; i++) car(w, { -14 + i * 13.f + 14 * t, 0, 11.5f + i * 3.8f }, float(M_PI) / 2, CAR, 20 + i);
        person(w, { -1.6f + 1.5f * t, 0, 5.2f }, float(M_PI) / 2, 7 * t, 60);
        person(w, { 1.9f - 1.3f * t, 0, 6.6f }, -float(M_PI) / 2, 6.4f * t + 1, 61);
        eye = V( .4f, 1.65f + .03f * sinf(9 * t), z0 );
        yaw = .25f * sinf(1.9f * t); pitch = -.03f;
    } else {
        for (int i = 0; i < 4; i++) car(w, { -1.8f - (i & 1) * 3.4f, 0, 34 + i * 27.f - 24 * t }, float(M_PI), CAR, 30 + i);
        for (int i = 0; i < 3; i++) car(w, { 5.3f, 0, 15 + i * 21.f + (scene == 0 ? 24 : 9) * t }, 0, CAR, 40 + i);
        const float heading = scene == 1 ? .55f * sinf(1.4f * t) : .012f * sinf(3 * t);
        const simd_float3 own = V( 1.8f + (scene == 1 ? .8f * sinf(1.4f * t - .6f) : 0), 0, z0 + 7 );
        car(w, own, heading * .8f, OWN, 77);
        yaw = scene == 1 ? 1.0f * sinf(1.4f * t) : heading;       // up to 80 degrees a second
        eye = own + turn({ 0, 2.15f, -5.6f }, yaw);
    }
    Cam &c = s.cam;
    c = {};
    c.at = simd_make_float4(eye, 0);
    const simd_float3 ahead = turn({ 0, sinf(pitch), cosf(pitch) }, yaw), right = turn({ 1, 0, 0 }, yaw);
    c.ahead = simd_make_float4(ahead, 0); c.right = simd_make_float4(right, 0); c.up = simd_make_float4(simd_cross(ahead, right), 0);
    const float ty = tanf(float(M_PI) * 50 / 360);
    c.tan = { ty * aspect, ty };
    c.count = int(w.size());
    return s;
}
