// SPDX-License-Identifier: GPL-3.0-or-later
// A colour as three mantissas of nine bits and one exponent of five (D3D11 functional specification 3.2.3, RGB9E5), for the pass that writes an upscaler's picture into the title's target.
//
// The exponent of the largest channel stands in its bits already. It was taken with log2 and the scale with exp2, which Metal's fast mathematics may answer a little beside the whole number: then the
// exponent is one too small or too large at a power of two. Here nothing is rounded but the mantissas themselves (tools/macos/tests/pack-rgb9e5.sh holds it against the exact answer).
// 111 is the difference of the biases (127 - 16), 151 is 127 + 24 for 2^(24 - e). What is below zero or not a number becomes zero. A mantissa that rounds to 512 needs one more bit in all three.
// After WinMac's upstream (WINMAC_METAL_FAST_RGB9E5), as ViceMac has it.
#pragma once
#define PACK_RGB9E5 \
    "static inline uint pack_rgb9e5(float3 v) {\n" \
    "    uint3 bits = as_type<uint3>(v);\n" \
    "    float3 c = as_type<float3>(select(uint3(0u), min(bits, uint3(as_type<uint>(65408.0f))), bits < 0x7f800000u));\n" \
    "    float peak = max(c.r, max(c.g, c.b));\n" \
    "    uint e = max(as_type<uint>(peak) >> 23, 111u) - 111u;\n" \
    "    float scale = as_type<float>((151u - e) << 23);\n" \
    "    if (peak * scale >= 511.5f) { ++e; scale *= 0.5f; }\n" \
    "    uint3 m = uint3(c * scale + 0.5f);\n" \
    "    return m.x | (m.y << 9) | (m.z << 18) | (e << 27);\n" \
    "}\n"
