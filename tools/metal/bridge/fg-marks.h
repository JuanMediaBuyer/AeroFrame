// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// From HybridMac (b449cd6, fb21940). Changed 27 December 2026 for WinMac: encoded on Metal 4, drawn by fg-late.h, no HDR, WinMac's own look-up of the
// interface's plane, its programs made when frame generation first runs.
//
// The title's marks on a made picture. A title may hand its displays over as a picture of their own (a Series S does), and the bridge lays it over the
// world. A made picture stands half way between two real ones, but only the next real one's displays are there. An arrow over a head was then already
// where the head will be, on every second picture: it shook against what it marks. So the marks that go with the world are drawn half way as well.
// What stands still, what only changes, and what is part of something large (the map, a menu), is drawn as it is.

enum { MK_ACROSS = 120, MK_DOWN = 68, MK_TILES = MK_ACROSS * MK_DOWN, MK_MOST = 64, MK_PIECES = 128, MK_STEPS = 5 };
static NSString *const MK_SOURCE = @
// The plane is looked at in tiles, 120 across and up to 68 down. A mark is what stands alone: tiles that touch each other and nothing else, less than 12
// down and less than 32 across. That wide, for a mark is also a button with some words beside it, at the thing it belongs to. Reading all of a 4K plane is
// what this costs, so most of it is only glanced at.
"constant int MK_ACROSS = 120, MK_DOWN = 68, MK_MOST = 64, MK_WIDE = 32, MK_HIGH = 12, MK_PIECES = 128;\n"
// `size`: the plane's; `motion`: its pixels for one of the motion's; `view`: the size of the motion's picture; `side`: a tile's; `part`: how far back a mark
// goes, of the way it came; `anew`: the picture before is not known.
"struct MkAsk { float2 size, motion, view; float side, part; uint anew, bare; };\n"
"struct MkTile { float mass, x, y, xx, yy, r, g, b, left, top, right, bottom; };\n"
// `x`, `y`: its middle; `x0` to `y1`: where it ends, in pixels; `rows`: which of its tiles are the mark's, from the left.
"struct MkMark { float x, y, xx, yy, mass, r, g, b, x0, y0, x1, y1, dx, dy; int left, top, wide, high; uint rows[12]; };\n"
"struct MkMarks { uint count; MkMark at[64]; };\n"
"struct MkGo { float left, top, right, bottom, dx, dy; uint id; };\n"
"struct MkGoing { uint corners, count, first, base; MkGo at[64]; };\n"
// 1: whether there may be something in a tile. 32 looks, two in each of 16 blocks of 4 x 4 pixels: every column and every row of blocks has some, and a disc of
// 10 pixels cannot lie between them (counted, for tiles of 32). Something flat or thin still can, up to 20 pixels across, if it has no edge around it: such a
// mark is missed for a picture now and then, and is drawn as it is. Each look is where four pixels meet, and takes all four in.
"kernel void mk_glance(texture2d<half> plane [[texture(0)]], constant MkAsk &a [[buffer(0)]], device uchar *hint [[buffer(1)]],\n"
"    device uchar *goes [[buffer(2)]], device MkMarks &now [[buffer(3)]], device MkGoing &going [[buffer(4)]], device uint *bits [[buffer(5)]],\n"
"    uint2 at [[thread_position_in_grid]]) {\n"
"    constexpr sampler s(coord::pixel, filter::linear, address::clamp_to_zero);\n"
"    int i = int(at.y) * MK_ACROSS + int(at.x);\n"
"    if (i == 0) { now.count = 0; going.corners = 4; going.count = 0; going.first = 0; going.base = 0; }\n"
"    if ((at.x & 31u) == 0u) bits[at.y * 4u + (at.x >> 5)] = 0;\n"
"    goes[i] = 0;\n"
"    float2 from = float2(at) * a.side;\n"
"    float cell = a.side / 32.0f;\n"
"    half most = 0;\n"
"    for (int k = 0; k < 16; k++) {\n"
"        int r = (k & 1) << 3 | (k & 2) << 1 | (k & 4) >> 1 | k >> 3;\n"
"        most = max(most, plane.sample(s, ceil(from + float2(float(2 * k + 1), float(2 * r + 1)) * cell)).a);\n"
"        most = max(most, plane.sample(s, ceil(from + float2(float(2 * (k ^ 1) + 1), float(2 * (r ^ 1) + 1)) * cell)).a);\n"
"    }\n"
"    hint[i] = uchar(most > 0.0h);\n"
"}\n"
// 2: whether there is, for those and all around them, up to the first look that finds something. A bit for each tile. WinMac: every pixel is looked at,
// not one in four: a mark's last pixels in the next tile were left standing where the mark went from.
"kernel void mk_tiles(texture2d<float> plane [[texture(0)]], constant MkAsk &a [[buffer(0)]], device const uchar *hint [[buffer(1)]],\n"
"    device atomic_uint *bits [[buffer(5)]], uint2 at [[thread_position_in_grid]]) {\n"
"    constexpr sampler s(coord::pixel, filter::linear, address::clamp_to_zero);\n"
"    int x = int(at.x), y = int(at.y);\n"
"    uint any = 0;\n"
"    for (int v = max(y - 1, 0); v <= min(y + 1, MK_DOWN - 1); v++) for (int h = max(x - 1, 0); h <= min(x + 1, MK_ACROSS - 1); h++) any |= hint[v * MK_ACROSS + h];\n"
"    if (any == 0u) return;\n"
"    float2 from = float2(at) * a.side;\n"
"    float most = 0;\n"
"    for (float v = 1; v < a.side && most <= 0.02f; v += 2) for (float h = 1; h < a.side; h += 16) for (int k = 0; k < 8; k++) {\n"
"        float p = h + float(k) * 2;\n"
"        float c = plane.sample(s, from + float2(p, v)).a;\n"
"        most = max(most, p < a.side ? c : 0.0f);\n"
"    }\n"
"    if (most > 0.02f) atomic_fetch_or_explicit(&bits[y * 4 + (x >> 5)], 1u << uint(x & 31), memory_order_relaxed);\n"
"}\n"
// The 63 tiles from 31 to the left of `x` in row `y`, the first in the lowest bit.
"static ulong mk_row(device const uint *bits, int x, int y) {\n"
"    if (y < 0 || y >= MK_DOWN) return 0ul;\n"
"    int from = x - 31, w = from >> 5, by = from & 31;\n"
"    ulong low = w < 0 ? 0ul : ulong(bits[y * 4 + w]), mid = w > 2 ? 0ul : ulong(bits[y * 4 + w + 1]), high = w > 1 ? 0ul : ulong(bits[y * 4 + w + 2]);\n"
"    ulong row = low | mid << 32;\n"
"    return (by == 0 ? row : row >> uint(by) | high << uint(64 - by)) & 0x7ffffffffffffffful;\n"
"}\n"
"static ulong mk_beside(ulong r) { return r | r << 1 | r >> 1; }\n"
// 3: the marks. The first tile of a mark's first row looks for the others, from the row above it to the twelfth.
"kernel void mk_marks(device MkMarks &now [[buffer(3)]], device const uint *bits [[buffer(5)]], uint2 at [[thread_position_in_grid]]) {\n"
"    int x = int(at.x), y = int(at.y);\n"
"    if ((bits[y * 4 + (x >> 5)] >> uint(x & 31) & 1u) == 0u) return;\n"
"    ulong there[13], mark[13];\n"
"    there[0] = mk_row(bits, x, y - 1); there[1] = mk_row(bits, x, y);\n"
"    if ((there[0] & 7ul << 30) != 0ul || (there[1] & 1ul << 30) != 0ul) return;\n"
"    for (int r = 2; r < 13; r++) there[r] = mk_row(bits, x, y + r - 1);\n"
"    for (int r = 0; r < 13; r++) mark[r] = 0ul;\n"
"    mark[1] = 1ul << 31;\n"
"    ulong all = 0ul, more = 1ul;\n"
"    for (int turn = 0; turn < 64 && more != 0ul; turn++) {\n"
"        more = 0ul; all = 0ul;\n"
"        for (int r = 1; r < 13; r++) { ulong had = mark[r]; mark[r] = had | (mk_beside(had | mark[r - 1]) & there[r]); more |= mark[r] ^ had; }\n"
"        for (int r = 11; r >= 0; r--) { ulong had = mark[r]; mark[r] = had | (mk_beside(had | mark[r + 1]) & there[r]); more |= mark[r] ^ had; }\n"
"        for (int r = 0; r < 13; r++) all |= mark[r];\n"
"        if (mark[0] != 0ul || mark[12] != 0ul || (all & (1ul << 62 | 1ul)) != 0ul) return;\n"
"    }\n"
"    int first = int(ctz(all)), wide = 64 - int(clz(all)) - first, high = 0;\n"
"    if (more != 0ul || wide >= MK_WIDE || int(ctz(mark[1])) != 31) return;\n"
"    for (int r = 1; r < 12; r++) if (mark[r] != 0ul) high = r;\n"
"    uint n = atomic_fetch_add_explicit((device atomic_uint *)&now.count, 1u, memory_order_relaxed);\n"
"    if (n >= uint(MK_MOST)) return;\n"
"    device MkMark &m = now.at[n];\n"
"    m.left = x - 31 + first; m.top = y; m.wide = wide; m.high = high; m.dx = 0; m.dy = 0;\n"
"    for (int r = 0; r < MK_HIGH; r++) m.rows[r] = r < 11 ? uint(mark[r + 1] >> uint(first)) : 0u;\n"
"}\n"
// 4: how much there is in each mark, where, and of what colour. A group for each, a thread for each tile.
"kernel void mk_sums(texture2d<float> plane [[texture(0)]], constant MkAsk &a [[buffer(0)]], device MkMarks &now [[buffer(3)]],\n"
"    uint which [[threadgroup_position_in_grid]], uint me [[thread_index_in_threadgroup]], uint all [[threads_per_threadgroup]]) {\n"
"    constexpr sampler s(coord::pixel, filter::linear, address::clamp_to_zero);\n"
"    threadgroup MkTile part[MK_PIECES];\n"
"    if (which >= min(now.count, uint(MK_MOST))) return;\n"
"    device MkMark &m = now.at[which];\n"
"    int wide = m.wide, tiles = wide * m.high;\n"
"    float2 corner = float2(float(m.left), float(m.top)) * a.side;\n"
"    MkTile sum = { 0, 0, 0, 0, 0, 0, 0, 0, 1e6f, 1e6f, -1e6f, -1e6f };\n"
"    for (int i = int(me); i < tiles; i += int(all)) {\n"
"        int h = i % wide, v = i / wide;\n"
"        if ((m.rows[v] >> uint(h) & 1u) == 0u) continue;\n"
"        float2 off = float2(float(h), float(v)) * a.side;\n"
"        MkTile t = { 0, 0, 0, 0, 0, 0, 0, 0, 1e6f, 1e6f, -1e6f, -1e6f };\n"
"        for (float y = 1; y < a.side; y += 2) for (float first = 1; first < a.side; first += 32) {\n"
"            float4 c[16];\n"
"            for (int k = 0; k < 16; k++) c[k] = plane.sample(s, corner + off + float2(first + float(k) * 2, y));\n"
"            for (int k = 0; k < 16; k++) {\n"
"                float x = first + float(k) * 2, w = x < a.side ? c[k].a : 0.0f;\n"
"                t.mass += w; t.x += w * x; t.y += w * y; t.xx += w * x * x; t.yy += w * y * y;\n"
"                t.r += w * c[k].r; t.g += w * c[k].g; t.b += w * c[k].b;\n"
// A look takes in two pixels across and down. What it is short of, is taken to be missing on the outside, so an edge is told to parts of a pixel.
"                if (w > 0.02f) { t.left = min(t.left, x - 2 * w); t.top = min(t.top, y - 2 * w); t.right = max(t.right, x + 2 * w); t.bottom = max(t.bottom, y + 2 * w); }\n"
"            }\n"
"        }\n"
"        sum.mass += t.mass; sum.x += t.mass * off.x + t.x; sum.y += t.mass * off.y + t.y;\n"
"        sum.xx += t.mass * off.x * off.x + 2 * off.x * t.x + t.xx; sum.yy += t.mass * off.y * off.y + 2 * off.y * t.y + t.yy;\n"
"        sum.r += t.r; sum.g += t.g; sum.b += t.b;\n"
"        sum.left = min(sum.left, off.x + t.left); sum.top = min(sum.top, off.y + t.top); sum.right = max(sum.right, off.x + t.right); sum.bottom = max(sum.bottom, off.y + t.bottom);\n"
"    }\n"
"    part[me] = sum;\n"
"    threadgroup_barrier(mem_flags::mem_threadgroup);\n"
"    if (me != 0u) return;\n"
"    for (int i = 1; i < min(int(all), tiles); i++) {\n"
"        MkTile t = part[i];\n"
"        sum.mass += t.mass; sum.x += t.x; sum.y += t.y; sum.xx += t.xx; sum.yy += t.yy; sum.r += t.r; sum.g += t.g; sum.b += t.b;\n"
"        sum.left = min(sum.left, t.left); sum.top = min(sum.top, t.top); sum.right = max(sum.right, t.right); sum.bottom = max(sum.bottom, t.bottom);\n"
"    }\n"
"    float x = sum.x / sum.mass, y = sum.y / sum.mass;\n"
"    m.xx = max(sum.xx / sum.mass - x * x, 0.0f); m.yy = max(sum.yy / sum.mass - y * y, 0.0f);\n"
"    m.x = x + corner.x; m.y = y + corner.y; m.mass = sum.mass;\n"
"    m.r = sum.r / sum.mass; m.g = sum.g / sum.mass; m.b = sum.b / sum.mass;\n"
"    m.x0 = corner.x + sum.left + 1; m.y0 = corner.y + sum.top + 1; m.x1 = corner.x + sum.right - 1; m.y1 = corner.y + sum.bottom - 1;\n"
"}\n"
// 5: which mark of the picture before each one was, and how far it came. It looks the same, and it moved as it did before or as the world does there. One that
// comes or goes has the same form and colour, and more or less of it.
"static bool mk_same(MkMark p, MkMark q) {\n"
"    float most = max(p.mass, q.mass), less = most - min(p.mass, q.mass), x = abs(p.xx - q.xx) - 2.0f, y = abs(p.yy - q.yy) - 2.0f, wide = max(p.xx, q.xx), high = max(p.yy, q.yy);\n"
"    float c = abs(p.r - q.r) + abs(p.g - q.g) + abs(p.b - q.b);\n"
"    return x <= 0.15f * wide && y <= 0.15f * high && c < 0.12f && (less <= 0.12f * most || (less <= 0.6f * most && x <= 0.03f * wide && y <= 0.03f * high && c < 0.04f));\n"
"}\n"
// Whether it moved as a whole: both ends went the way its middle did. A number that counts and a line that is being written stand still at one end.
"static bool mk_whole(float middle, float one, float other) {\n"
"    return abs(middle) < 1.0f || min(one * sign(middle), other * sign(middle)) > 0.25f * abs(middle);\n"
"}\n"
"static float mk_odd(float2 d, float2 last, thread const float2 *world) {\n"
"    float o = length(d - last);\n"
"    for (int k = 0; k < 5; k++) o = min(o, length(d - world[k]));\n"
"    return o;\n"
"}\n"
// Not isfinite(): the fast arithmetic these programs are made with takes it for true and leaves it out.
"static bool mk_finite(float v) { return (as_type<uint>(v) & 0x7f800000u) != 0x7f800000u; }\n"
"kernel void mk_match(texture2d<float, access::read> motion [[texture(1)]], constant MkAsk &a [[buffer(0)]], device uchar *goes [[buffer(2)]],\n"
"    device MkMarks &now [[buffer(3)]], device MkGoing &going [[buffer(4)]],\n"
"    device const MkMarks &before [[buffer(6)]], device atomic_uint *told [[buffer(7)]], uint me [[thread_position_in_grid]]) {\n"
"    int i = int(me), n = int(min(now.count, uint(MK_MOST))), was = a.anew != 0u ? 0 : int(min(before.count, uint(MK_MOST)));\n"
// With tiles that are no whole number of pixels, a line one pixel wide at a tile's end can be found and not be in the sums. There is nothing to go by then, only
// a division by nothing: no mark, and it stays where it is.
"    if (i >= n || now.at[i].mass <= 0.0f) return;\n"
"    atomic_fetch_add_explicit(&told[0], 1u, memory_order_relaxed);\n"
"    MkMark m = now.at[i];\n"
"    float2 at = float2(m.x, m.y), world[5];\n"
"    for (int k = 0; k < 5; k++) {\n"
"        float2 off = float2(k == 1 ? -1.0f : k == 2 ? 1.0f : 0.0f, k == 3 ? -1.0f : k == 4 ? 1.0f : 0.0f) * float2(float(m.wide), float(m.high)) * a.side * 0.5f;\n"
"        float2 p = clamp((at + off) / a.size, float2(0.0f), float2(0.9999f)) * a.view;\n"
"        float4 v = motion.read(uint2(uint(p.x), uint(p.y)));\n"
"        world[k] = mk_finite(v.x) && mk_finite(v.y) ? float2(-v.x, -v.y) * a.motion : float2(0.0f);\n"
"    }\n"
"    float best = 1e9f, next = 1e9f;\n"
"    int with = -1;\n"
"    for (int j = 0; j < was; j++) {\n"
"        MkMark q = before.at[j];\n"
"        if (!mk_same(m, q)) continue;\n"
"        float o = mk_odd(at - float2(q.x, q.y), float2(q.dx, q.dy), world);\n"
"        if (o < best) { next = best; best = o; with = j; } else next = min(next, o);\n"
"    }\n"
"    if (with < 0) return;\n"
"    MkMark q = before.at[with];\n"
"    float2 d = at - float2(q.x, q.y);\n"
"    float far = length(d);\n"
"    if (!mk_whole(d.x, m.x0 - q.x0, m.x1 - q.x1) || !mk_whole(d.y, m.y0 - q.y0, m.y1 - q.y1)) return;\n"
// Two it could be, or one that fits another better: it stays where it is.
"    bool told_apart = next >= best * 1.5f + 4.0f;\n"
"    for (int k = 0; k < n && told_apart; k++) if (k != i && mk_same(now.at[k], q)) told_apart = mk_odd(float2(now.at[k].x - q.x, now.at[k].y - q.y), float2(q.dx, q.dy), world) >= best;\n"
"    if (told_apart) { now.at[i].dx = d.x; now.at[i].dy = d.y; }\n"
"    if (told_apart && far < 1.0f) return;\n"
// So does one that jumps (an icon that went out here and on there), once: if it goes on like that, it moves.
"    if (!told_apart || best > far * 0.5f + a.side) { atomic_fetch_add_explicit(&told[2], 1u, memory_order_relaxed); return; }\n"
"    atomic_fetch_add_explicit(&told[1], 1u, memory_order_relaxed);\n"
"    for (int v = 0; v < m.high; v++) for (int h = 0; h < m.wide; h++) {\n"
"        int k = (m.top + v) * MK_ACROSS + m.left + h;\n"
"        if ((m.rows[v] >> uint(h) & 1u) != 0u) goes[k] = uchar(i + 1);\n"
"    }\n"
"    uint k = atomic_fetch_add_explicit((device atomic_uint *)&going.count, 1u, memory_order_relaxed);\n"
"    MkGo g = { float(m.left) * a.side, float(m.top) * a.side, float(m.left + m.wide) * a.side, float(m.top + m.high) * a.side, d.x, d.y, uint(i + 1) };\n"
"    going.at[k] = g;\n"
"}\n"
// Drawn: first the plane without the marks that go, then each of those by itself, back by its part of the way.
"static uint mk_goes(device const uchar *goes, constant MkAsk &a, float2 uv) {\n"
"    int2 t = clamp(int2(uv * a.size / a.side), int2(0), int2(MK_ACROSS - 1, MK_DOWN - 1));\n"
"    return goes[t.y * MK_ACROSS + t.x];\n"
"}\n"
"static float4 mk_shown(texture2d<float> plane, float2 uv) { return overlay_smooth(plane, uv); }\n"
"fragment float4 mk_rest_fragment(V v [[stage_in]], texture2d<float> plane [[texture(0)]], device const uchar *goes [[buffer(0)]],\n"
"    constant MkAsk &a [[buffer(1)]]) {\n"
"    return mk_goes(goes, a, v.uv) != 0u ? float4(0.0f) : mk_shown(plane, v.uv);\n"
"}\n"
"struct MkV { float4 position [[position]]; float2 uv; uint id [[flat]]; };\n"
"vertex MkV mk_vertex(uint corner [[vertex_id]], uint i [[instance_id]], device const MkGoing &going [[buffer(0)]], constant MkAsk &a [[buffer(1)]]) {\n"
"    MkGo g = going.at[i];\n"
"    float2 p = float2((corner & 1u) != 0u ? g.right : g.left, (corner & 2u) != 0u ? g.bottom : g.top);\n"
"    float2 to = (p - float2(g.dx, g.dy) * a.part) / a.size;\n"
"    MkV v; v.position = float4(to.x * 2.0f - 1.0f, 1.0f - to.y * 2.0f, 0.0f, 1.0f); v.uv = p / a.size; v.id = g.id; return v;\n"
"}\n"
"fragment float4 mk_fragment(MkV v [[stage_in]], texture2d<float> plane [[texture(0)]], device const uchar *goes [[buffer(0)]],\n"
"    constant MkAsk &a [[buffer(1)]]) {\n"
"    return mk_goes(goes, a, v.uv) == v.id ? mk_shown(plane, v.uv) : float4(0.0f);\n"
"}\n";
struct mk_ask { float size[2], motion[2], view[2], side, part; uint32_t anew, bare; };
static id<MTLComputePipelineState> mk_run[MK_STEPS];
static id<MTLRenderPipelineState> mk_rest, mk_one;
static _Atomic int mk_ready;     // 0: not asked for, 1: being made, 2: there, 3: not to be had
static struct { __strong id<MTLBuffer> hint, goes, going, bits, told, marks[2]; __strong id table; int turn; u64 frame; struct mk_ask ask; } mk;

static void marks_programs(void)
{
    static NSString *const step[MK_STEPS] = { @"mk_glance", @"mk_tiles", @"mk_marks", @"mk_sums", @"mk_match" };
    NSError *e = nil;
    int have = 0;
    id<MTLLibrary> lib = [device newLibraryWithSource:[PRESENT_SOURCE stringByAppendingString:MK_SOURCE] options:nil error:&e];
    for (int i = 0; lib && i < MK_STEPS; i++) {
        id<MTLFunction> f = [lib newFunctionWithName:step[i]];
        mk_run[i] = f ? [device newComputePipelineStateWithFunction:f error:&e] : nil;
        have += mk_run[i] != nil;
    }
    // Laid over the picture as overlay_pipeline does it.
    MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
    MTLRenderPipelineColorAttachmentDescriptor *c = d.colorAttachments[0];
    c.pixelFormat = MTLPixelFormatBGRA8Unorm;
    c.blendingEnabled = YES;
    c.sourceRGBBlendFactor = MTLBlendFactorSourceAlpha;
    c.destinationRGBBlendFactor = MTLBlendFactorOneMinusSourceAlpha;
    c.sourceAlphaBlendFactor = MTLBlendFactorZero;
    c.destinationAlphaBlendFactor = MTLBlendFactorOne;
    if (have == MK_STEPS) {
        d.vertexFunction = [lib newFunctionWithName:@"present_vertex"];
        d.fragmentFunction = [lib newFunctionWithName:@"mk_rest_fragment"];
        mk_rest = [device newRenderPipelineStateWithDescriptor:d error:&e];
        d.vertexFunction = [lib newFunctionWithName:@"mk_vertex"];
        d.fragmentFunction = [lib newFunctionWithName:@"mk_fragment"];
        mk_one = [device newRenderPipelineStateWithDescriptor:d error:&e];
    }
    if (!mk_rest || !mk_one) fprintf(stderr, "winmac_metal: a made picture's marks stay as the next real one has them: %s\n", e.localizedDescription.UTF8String ?: "a program is not there");
    atomic_store_explicit(&mk_ready, mk_rest && mk_one ? 2 : 3, memory_order_release);
}
// On with frame generation's clean-up, unless WINMAC_METALFX_FG_MARKS=0. Its programs are made in the background: until then there are no marks.
static BOOL marks_on(void)
{
    static int on = -1;
    if (on < 0) { const char *e = getenv("WINMAC_METALFX_FG_MARKS"); on = (!e || strcmp(e, "0") != 0) && fg_clean(); }
    if (!on) return NO;
    int none = 0;
    if (atomic_compare_exchange_strong(&mk_ready, &none, 1)) dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{ @autoreleasepool { marks_programs(); } });
    return atomic_load_explicit(&mk_ready, memory_order_acquire) == 2;
}
// Whether marks can be looked for. Its memory is made here, before the residency set is brought up to date for the picture in hand.
API_AVAILABLE(macos(26.0))
static BOOL marks_ready(void)
{
    if (!marks_on()) return NO;
    if (!mk.table) {
        const MTLResourceOptions own = MTLResourceStorageModePrivate | MTLResourceHazardTrackingModeUntracked, both = MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked;
        mk.hint = [device newBufferWithLength:MK_TILES options:own];
        mk.goes = [device newBufferWithLength:MK_TILES options:own];
        mk.going = [device newBufferWithLength:16 + MK_MOST * 28 options:own];
        mk.bits = [device newBufferWithLength:MK_DOWN * 16 options:own];
        mk.told = [device newBufferWithLength:16 options:both];
        for (int i = 0; i < 2; i++) mk.marks[i] = [device newBufferWithLength:4 + MK_MOST * 120 options:own];
        mk.table = mk.hint && mk.goes && mk.going && mk.bits && mk.told && mk.marks[0] && mk.marks[1] ? mtl4_make_arg_table(8, 2, 0, NO) : nil;
        if (!mk.table) { atomic_store(&mk_ready, 3); return NO; }
        make_resident(mk.hint); make_resident(mk.goes); make_resident(mk.going); make_resident(mk.bits); make_resident(mk.told); make_resident(mk.marks[0]); make_resident(mk.marks[1]);
        memset(mk.told.contents, 0, 16);
    }
    return YES;
}
// Finds the marks of this picture's displays, and which of the picture before each was. `mx`, `my`: pixels of the motion's picture, `view_w` x `view_h`, for one
// unit of it. To be called for every real picture; one left out, and nothing is known of the picture before. What it writes, the display has read: the
// main queue has waited for the picture before this one to be drawn.
API_AVAILABLE(macos(26.0))
static BOOL marks_find(id<MTL4CommandBuffer> cb, id<MTLTexture> plane, id<MTLTexture> motion, float mx, float my, NSUInteger view_w, NSUInteger view_h, u64 frame, BOOL fresh,
                       id<MTLBuffer> numbers, size_t *used, NSMutableArray *retain, void (^waits)(id<MTL4ComputeCommandEncoder>), id<MTLFence> done)
{
    if (!motion || !view_w || !view_h || motion.width < view_w || motion.height < view_h) return NO;
    const float side = (float)plane.width / MK_ACROSS;
    if (side < 8 || plane.height > MK_DOWN * side) return NO;
    const BOOL known = !fresh && mk.frame && frame == mk.frame + 1 && mk.ask.size[0] == plane.width && mk.ask.size[1] == plane.height;
    mk.turn ^= 1;
    mk.ask = (struct mk_ask){ .size = { plane.width, plane.height }, .motion = { mx * plane.width / view_w, my * plane.height / view_h }, .view = { view_w, view_h },
                              .side = side, .part = 0.5f, .anew = !known };
    NSMutableArray *none = nil;
    const uint64_t ask = mtl4_pres_push(numbers, used, &mk.ask, sizeof mk.ask, retain, &none);
    if (!ask || none) return NO;
    id<MTL4ArgumentTable> table = (id<MTL4ArgumentTable>)mk.table;
    id<MTLBuffer> const all[7] = { mk.hint, mk.goes, mk.marks[mk.turn], mk.going, mk.bits, mk.marks[mk.turn ^ 1], mk.told };
    [table setAddress:ask atIndex:0];
    for (int i = 0; i < 7; i++) [table setAddress:all[i].gpuAddress atIndex:1 + i];
    [table setTexture:plane.gpuResourceID atIndex:0];
    [table setTexture:motion.gpuResourceID atIndex:1];
    id<MTL4ComputeCommandEncoder> e = [cb computeCommandEncoder];
    waits(e);
    [e setArgumentTable:table];
    // Each step reads what the one before it wrote. The first three have a thread for each tile, the sums a group for each mark, the last a thread for each.
    for (int i = 0; i < MK_STEPS; i++) {
        if (i) [e barrierAfterEncoderStages:MTLStageDispatch beforeEncoderStages:MTLStageDispatch visibilityOptions:MTL4VisibilityOptionDevice];
        [e setComputePipelineState:mk_run[i]];
        if (i == 3) [e dispatchThreadgroups:MTLSizeMake(MK_MOST, 1, 1) threadsPerThreadgroup:MTLSizeMake(MIN(mk_run[i].maxTotalThreadsPerThreadgroup, MK_PIECES), 1, 1)];
        else [e dispatchThreads:i == 4 ? MTLSizeMake(MK_MOST, 1, 1) : MTLSizeMake(MK_ACROSS, MK_DOWN, 1) threadsPerThreadgroup:i == 4 ? MTLSizeMake(32, 1, 1) : MTLSizeMake(8, 4, 1)];
    }
    [e updateFence:done afterEncoderStages:MTLStageDispatch];
    [e endEncoding];
    mk.frame = frame;
    return YES;
}
// Lays the displays over a made picture, after marks_find. On the thread of disp-hold.h; `at_v` and `at_f` are the display queue's.
API_AVAILABLE(macos(26.0))
static void marks_draw(id<MTL4RenderCommandEncoder> e, id<MTL4ArgumentTable> at_v, id<MTL4ArgumentTable> at_f, id<MTLTexture> plane, uint64_t ask)
{
    [at_f setTexture:plane.gpuResourceID atIndex:0];
    [at_f setAddress:mk.goes.gpuAddress atIndex:0];
    [at_f setAddress:ask atIndex:1];
    [e setRenderPipelineState:mk_rest];
    [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
    [at_v setAddress:mk.going.gpuAddress atIndex:0];
    [at_v setAddress:ask atIndex:1];
    [e setRenderPipelineState:mk_one];
    [e drawPrimitives:MTLPrimitiveTypeTriangleStrip indirectBuffer:mk.going.gpuAddress];
}
// For the line in the log: how many marks there were in each picture, how many of them went back half the way, and how many could not be told.
static int marks_tell(char *to, size_t room, u64 pictures)
{
    static uint32_t before[3];
    if (!mk.told || !pictures) return 0;
    uint32_t now[3];
    memcpy(now, mk.told.contents, sizeof now);
    const uint32_t seen = now[0] - before[0], went = now[1] - before[1], lost = now[2] - before[2];
    memcpy(before, now, sizeof before);
    return seen ? snprintf(to, room, "; %.1f marks a picture, %.1f of them half way, %.1f not told", (double)seen / pictures, (double)went / pictures, (double)lost / pictures) : 0;
}
