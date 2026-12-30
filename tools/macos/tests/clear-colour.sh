#!/bin/sh
# What a target holds after a clear by its load action, natively and under Rosetta (tools/metal/bridge/clear-colour.h):
# whole numbers saturate and NaN is 0, as D3D has it; other formats take Metal's own answer, bit for bit. No window.
set -eu
ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
TMP=$(mktemp -d "${TMPDIR:-/tmp}/winmac-clear.XXXXXX")
trap 'rm -rf "$TMP"' EXIT
cat > "$TMP/t.m" <<'M'
#import <Metal/Metal.h>
#include <math.h>
#include "clear-colour.h"
#define N(a) (int)(sizeof(a) / sizeof *(a))
int main(void) { @autoreleasepool {
    id<MTLDevice> dev = MTLCreateSystemDefaultDevice(); id<MTLCommandQueue> q = [dev newCommandQueue];
    struct { MTLPixelFormat f; int bytes, bits, sign; } F[] = {
        { MTLPixelFormatR8Uint, 1, 8, 0 }, { MTLPixelFormatRGBA8Uint, 4, 8, 0 }, { MTLPixelFormatR16Uint, 2, 16, 0 }, { MTLPixelFormatRG16Uint, 4, 16, 0 },
        { MTLPixelFormatR32Uint, 4, 32, 0 }, { MTLPixelFormatRGBA32Uint, 16, 32, 0 }, { MTLPixelFormatR8Sint, 1, 8, 1 }, { MTLPixelFormatR16Sint, 2, 16, 1 },
        { MTLPixelFormatR32Sint, 4, 32, 1 }, { MTLPixelFormatRGB10A2Uint, 4, 10, 0 },
        { MTLPixelFormatRG11B10Float, 4, 0, 0 }, { MTLPixelFormatRGBA8Unorm, 4, 0, 0 }, { MTLPixelFormatR16Unorm, 2, 0, 0 }, { MTLPixelFormatRGBA16Float, 8, 0, 0 } };
    double V[] = { 0, 1, 3, 200, 70000, 16777216, 1e30, INFINITY, -1, -200, -1e30, -INFINITY, NAN };
    int wrong = 0, plain = 0;
    for (int i = 0; i < N(F); i++) for (int k = 0; k < N(V); k++) {
        unsigned char got[2][16 * 16] = { { 0 } };
        for (int way = 0; way < 2; way++) {
            MTLTextureDescriptor *t = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:F[i].f width:4 height:4 mipmapped:NO];
            t.usage = MTLTextureUsageRenderTarget; t.storageMode = MTLStorageModeShared;
            id<MTLTexture> x = [dev newTextureWithDescriptor:t];
            MTLRenderPassDescriptor *p = [MTLRenderPassDescriptor new];
            p.colorAttachments[0].texture = x; p.colorAttachments[0].loadAction = MTLLoadActionClear; p.colorAttachments[0].storeAction = MTLStoreActionStore;
            p.colorAttachments[0].clearColor = way ? MTLClearColorMake(V[k], V[k], V[k], V[k]) : clear_colour(x, V[k], V[k], V[k], V[k]);
            id<MTLCommandBuffer> c = [q commandBuffer]; [[c renderCommandEncoderWithDescriptor:p] endEncoding]; [c commit]; [c waitUntilCompleted];
            [x getBytes:got[way] bytesPerRow:4 * F[i].bytes fromRegion:MTLRegionMake2D(0, 0, 4, 4) mipmapLevel:0];
        }
        if (!F[i].bits) { if (memcmp(got[0], got[1], sizeof got[0])) { printf("format %lu: %g changed\n", (unsigned long)F[i].f, V[k]); return 1; } continue; }
        double lo = F[i].sign ? -ldexp(1, F[i].bits - 1) : 0, hi = ldexp(1, F[i].bits - F[i].sign) - 1, v = V[k];
        long long want = isnan(v) ? 0 : v < lo ? (long long)lo : v > hi ? (long long)hi : (long long)v;
        for (int way = 0; way < 2; way++) {
            unsigned w = 0; memcpy(&w, got[way], F[i].bytes < 4 ? F[i].bytes : 4);
            unsigned long long mask = (1ull << F[i].bits) - 1; BOOL ok = (w & mask) == ((unsigned long long)want & mask);
            if (F[i].bits == 10) ok = ok && w >> 30 == (unsigned)(want > 3 ? 3 : want);
            if (way) plain += !ok; else if (!ok) { wrong++; printf("format %lu cleared to %g holds %x\n", (unsigned long)F[i].f, V[k], w); }
        }
    }
    printf("%s: %d wrong; %d as Metal does it alone\n",
#ifdef __x86_64__
        "Rosetta",
#else
        "native",
#endif
        wrong, plain);
    return wrong != 0;
} }
M
for arch in arm64 x86_64; do
    xcrun clang -arch "$arch" -fobjc-arc -w -I "$ROOT/tools/metal/bridge" -framework Metal -framework Foundation "$TMP/t.m" -o "$TMP/t"
    "$TMP/t"
done
echo "clear-colour.sh: ok"
