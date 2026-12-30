#!/bin/sh
# The display queue's pictures held until the main queue has made them (tools/metal/bridge/disp-hold.h): committed in
# order and never before their work is done, with their memory resident although the bridge's set let go of it, and
# after 4 s in any case.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 26 ] || { echo "disp-hold: needs macOS 26, skipped"; exit 0; }
work=$(mktemp -d "${TMPDIR:-/tmp}/winmac-hold.XXXXXX")
trap 'rm -f "$work"/check "$work"/log; rmdir "$work"' EXIT
clang -O2 -fobjc-arc -framework Metal -framework Foundation -framework QuartzCore -framework CoreGraphics \
    -iquote "$root/tools/metal/bridge" -x objective-c - -o "$work/check" <<'OBJC'
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
#include <assert.h>
#include <stdatomic.h>
typedef uint64_t u64;
typedef unsigned long long ull;
static id<MTLDevice> device;
#pragma clang diagnostic ignored "-Wformat"
#include "disp-hold.h"
enum { FRAMES = 120, W = 64 };
int main(int argc, char **argv) API_AVAILABLE(macos(26.0)) {
    @autoreleasepool {
        device = MTLCreateSystemDefaultDevice();
        if (argc > 1) { assert(!disp_hold_on()); disp_hold_drain(); return 0; }
        assert(disp_hold_on());
        id<MTL4CommandQueue> main4 = [device newMTL4CommandQueue], disp4 = [device newMTL4CommandQueue];
        id<MTLSharedEvent> xev = [device newSharedEvent];
        id<MTLHeap> heap; { MTLHeapDescriptor *h = [MTLHeapDescriptor new]; h.size = 4 << 20; h.storageMode = MTLStorageModePrivate; h.type = MTLHeapTypeAutomatic; heap = [device newHeapWithDescriptor:h]; }
        MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA8Unorm width:W height:W mipmapped:NO];
        td.storageMode = MTLStorageModePrivate; td.usage = MTLTextureUsageRenderTarget | MTLTextureUsageShaderRead | MTLTextureUsagePixelFormatView;
        id<MTLTexture> placed = [heap newTextureWithDescriptor:td], view = [placed newTextureViewWithPixelFormat:MTLPixelFormatRGBA8Unorm_sRGB];
        assert(disp_hold_allocation(view) == (id<MTLAllocation>)heap);
        id<MTLTexture> own = [device newTextureWithDescriptor:td];
        assert(disp_hold_allocation([own newTextureViewWithPixelFormat:MTLPixelFormatRGBA8Unorm_sRGB]) == own);

        // Pictures of a main queue that is slow, each made by it and read by the display queue; the main queue's set lets go
        // of a picture as soon as it is encoded.
        MTLResidencySetDescriptor *sd = [MTLResidencySetDescriptor new];
        id<MTLBuffer> back = [device newBufferWithLength:FRAMES * 256 * W options:MTLResourceStorageModeShared];
        id<MTLResidencySet> always = [device newResidencySetWithDescriptor:sd error:nil];
        [always addAllocation:back]; [always commit]; [disp4 addResidencySet:always];
        __block _Atomic int shown = 0, order = 1, early = 0, errors = 0;
        dispatch_semaphore_t slots[DISP_HOLD_SLOTS]; id<MTL4CommandAllocator> alloc[DISP_HOLD_SLOTS]; id<MTL4CommandBuffer> cbs[DISP_HOLD_SLOTS];
        for (int i = 0; i < DISP_HOLD_SLOTS; i++) { slots[i] = dispatch_semaphore_create(1); alloc[i] = [device newCommandAllocator]; cbs[i] = [device newCommandBuffer]; }
        u64 val = 0;
        for (int f = 0; f < FRAMES; f++) @autoreleasepool {
            int s = f % DISP_HOLD_SLOTS;
            dispatch_semaphore_wait(slots[s], DISPATCH_TIME_FOREVER);
            id<MTLTexture> pic = [device newTextureWithDescriptor:td];
            id<MTLResidencySet> made = [device newResidencySetWithDescriptor:sd error:nil];
            [made addAllocation:pic]; [made commit];
            id<MTL4CommandAllocator> ma = [device newCommandAllocator]; id<MTL4CommandBuffer> mc = [device newCommandBuffer];
            [mc beginCommandBufferWithAllocator:ma]; [mc useResidencySet:made];
            MTL4RenderPassDescriptor *rp = [MTL4RenderPassDescriptor new];
            rp.colorAttachments[0].texture = pic; rp.colorAttachments[0].loadAction = MTLLoadActionClear; rp.colorAttachments[0].storeAction = MTLStoreActionStore;
            rp.colorAttachments[0].clearColor = MTLClearColorMake((f + 1) / 255.0, 0, 0, 1);
            [[mc renderCommandEncoderWithDescriptor:rp] endEncoding]; [mc endCommandBuffer];
            // Two pictures in three are made late: the CPU gives the word 0 to 3 ms after the hand-over.
            id<MTLSharedEvent> go = [device newSharedEvent];
            [main4 waitForEvent:go value:1];
            MTL4CommitOptions *mo = [MTL4CommitOptions new];
            [mo addFeedbackHandler:^(id<MTL4CommitFeedback> fb) { (void)ma; (void)made; (void)pic; if (fb.error) errors++; }];
            [main4 commit:&mc count:1 options:mo];
            u64 hand = ++val; [main4 signalEvent:xev value:hand];
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (f % 3) * 1500 * NSEC_PER_USEC), dispatch_get_global_queue(0, 0), ^{ go.signaledValue = 1; });

            [alloc[s] reset]; id<MTL4CommandBuffer> cb = cbs[s]; [cb beginCommandBufferWithAllocator:alloc[s]];
            assert(disp_hold_keep(cb, s, f & 1 ? @[pic, view, pic] : @[pic]));
            assert(disp_hold_keep(cb, s, f & 1 ? @[pic, view, pic] : @[pic])); // the same again: the set stays as it is
            id<MTL4ComputeCommandEncoder> ce = [cb computeCommandEncoder];
            [ce copyFromTexture:pic sourceSlice:0 sourceLevel:0 sourceOrigin:MTLOriginMake(0, 0, 0) sourceSize:MTLSizeMake(W, W, 1)
                       toBuffer:back destinationOffset:(NSUInteger)f * 256 * W destinationBytesPerRow:256 destinationBytesPerImage:256 * W];
            [ce endEncoding]; [cb endCommandBuffer];
            MTL4CommitOptions *o = [MTL4CommitOptions new]; dispatch_semaphore_t sem = slots[s];
            [o addFeedbackHandler:^(id<MTL4CommitFeedback> fb) { (void)pic; if (fb.error) errors++; dispatch_semaphore_signal(sem); }];
            u64 done = ++val;
            disp_hold_commit(xev, hand, ^{
                if (xev.signaledValue < hand) early++;
                if (shown++ != f) order = 0;
                id<MTL4CommandBuffer> c = cb;
                [disp4 commit:&c count:1 options:o]; [disp4 signalEvent:xev value:done];
            });
        }
        disp_hold_drain();
        assert(shown == FRAMES); // a drain is not over before the last commit
        for (int i = 0; i < DISP_HOLD_SLOTS; i++) { dispatch_semaphore_wait(slots[i], DISPATCH_TIME_FOREVER); dispatch_semaphore_signal(slots[i]); }
        for (int f = 0; f < FRAMES; f++) for (int y = 0; y < W; y += 21)
            assert(((uint8_t *)back.contents)[(size_t)f * 256 * W + (size_t)y * 256 + 4 * 37] == f + 1);
        assert(order && !early && !errors && !disp_hold_out);

        // Work that never ends: the picture goes on after 4 s, with a line, and the one after it too.
        id<MTLSharedEvent> never = [device newSharedEvent]; double t0 = CACurrentMediaTime(); __block double at = 0; __block int after = 0;
        disp_hold_commit(never, 1, ^{ at = CACurrentMediaTime() - t0; });
        disp_hold_commit(xev, val, ^{ after = 1; });
        disp_hold_drain();
        assert(at > 3.9 && at < 4.5 && after && disp_hold_out == 1);
        printf("disp-hold: %d pictures in order, none early; a stuck one after %.2f s\n", FRAMES, at);
    }
    return 0;
}
OBJC
WINMAC_MTL4_DISPLAY_HOLD=1 "$work/check" 2> "$work/log" || { cat "$work/log"; exit 1; }
grep -q "within 4 s (1 of 121 pictures); shown as it is" "$work/log"
"$work/check" off
WINMAC_MTL4_DISPLAY_HOLD=1 MTL_CAPTURE_ENABLED=1 "$work/check" off
echo "disp-hold: ok"
