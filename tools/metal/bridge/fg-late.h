// SPDX-License-Identifier: GPL-3.0-or-later
// With frame generation: a drawable is asked for when its picture is made, not before.
//
// A layer has three drawables and frame generation shows two for every picture of the title's. Asked for at the title's present, both were kept
// while the graphics chip still worked on the frame, and with the screen's own two refreshes for each there were soon none left: the title then
// waited for the screen, 15 pictures a second instead of 30 and 120 ms behind, for as long as it went on (tools/metal/fg-lab/window.sh, M5, 60 Hz).
// Here the thread that hands pictures to the display queue once the main queue has made them (disp-hold.h) asks for the drawable, draws and shows,
// one picture after the other. The title's thread waits only when two of its frames are not shown yet.
//
// Only with WINMAC_MTL4_DISPLAY_HOLD=1 and frame generation on. Without frame generation everything goes the way it always went.
#include "fg-marks.h"

enum { FG_LATE_ROOM = 2 };
static dispatch_semaphore_t fg_late_room;
static BOOL fg_late_posted;      // the frame in hand has gone to the thread, which gives its room back
static BOOL fg_was_late;         // the last frame was drawn there
static _Atomic u64 fg_late_newest; // the event's value of the newest frame handed over

static BOOL fg_late_on(void)
{
    // Only a frame that gets a picture made: with no upscaler (a menu) or right after a cut the title's own plane is shown, and shown at once. The title
    // writes into it again as soon as it may.
    return atomic_load_explicit(&fg_snap_valid, memory_order_acquire) && atomic_load_explicit(&fg_prev_ready, memory_order_acquire)
        && mfx_fg_enabled && mfx_fg_ok && mfx_fg_mtl4_ok && mtl4_cmd_active() && mtl4_fx_enabled() && disp_hold_on() && !pace_on()
        && !frame_levels_on() && !atomic_load(&mtl4_gpu_halted);
}

API_AVAILABLE(macos(26.0))
@interface WinMacLate : NSObject {
@public
    int slot;                    // of the display queue's ring, whose semaphore is taken
    u64 frame, handed, drawn;    // `drawn`: told by mtl4_drawn_ev once this picture is
    u64 handoff;                 // the event's value that says the main queue has made it
    u64 shown;                   // the title's own picture: told by mtl4_xev as well, 0 for a made one
    BOOL made, fit, guard, edge, hud_on, marks;
    int filter;
    float edge_params[4];
    id<MTLTexture> picture, before, now, depth, motion, overlay;
    id<MTLRenderPipelineState> pipeline;
    struct fps_hud_uniform hud;
    struct mk_ask ask;           // of fg-marks.h, with `marks`
    NSMutableArray<id<MTLAllocation>> *given_up;
    BOOL lost;                   // and that came to nothing
    int most;                    // with `row`: how many pictures there may be for this one of the title's, that one counted
    id row;                      // more than one can be made (redstone_between)
    int slots[2];                // and what the others are drawn with, taken with `slot`; -1: none
    id begun;                    // a made one of which the Neural Engine does the rest (redstone_finish); nil: it is whole
}
@end
@implementation WinMacLate @end

// The title's next frame is made already: its pictures come first, this made one would only keep the screen from them.
API_AVAILABLE(macos(26.0))
static BOOL fg_late_behind(WinMacLate *l)
{
    const u64 newest = atomic_load(&fg_late_newest);
    return l->made && newest > l->handoff && ((id<MTLSharedEvent>)mtl4_xev).signaledValue >= newest;
}

// A picture that does not come in time is left out like one that is behind.
API_AVAILABLE(macos(26.0))
static void fg_late_finish(WinMacLate *l, id<MTL4CommandQueue> dq4)
{
    if (!l->begun) return;
    char why[300] = "";
    l->lost = redstone_finish(l->begun, dq4, why, sizeof why) == 0;
    l->begun = nil;
    static _Atomic int told;
    if (l->lost && atomic_fetch_add(&told, 1) < 8) fprintf(stderr, "winmac_metal: AMD Redstone: a made picture is left out: %s\n", why);
}

// On the thread of disp-hold.h, when the main queue has made the picture. Nobody else uses the display queue, its argument tables or the slot.
API_AVAILABLE(macos(26.0))
static void fg_late_draw(WinMacLate *l, id<MTL4CommandQueue> dq4)
{
    id<MTLSharedEvent> xev = mtl4_xev, drawn_ev = mtl4_drawn_ev;
    dispatch_semaphore_t sem = mtl4_pres_sem[l->slot];
    const BOOL behind = fg_late_behind(l);
    // Before a drawable is asked for, so none is kept while the networks run.
    if (!behind) fg_late_finish(l, dq4);
    id<CAMetalDrawable> drawable = behind || l->lost ? nil : [layer nextDrawable];
    if (!drawable) { // that, or a window out of sight: the picture is left out, what waits for it goes on
        defer_unresident_drain(l->given_up);
        if (l->shown) [dq4 signalEvent:xev value:l->shown];
        [dq4 signalEvent:drawn_ev value:l->drawn];
        dispatch_semaphore_signal(sem);
        return;
    }
    id<MTL4CommandAllocator> alloc = (id<MTL4CommandAllocator>)mtl4_pres_alloc[l->slot];
    id<MTL4CommandBuffer> cb = (id<MTL4CommandBuffer>)mtl4_pres_cb[l->slot];
    id<MTL4ArgumentTable> at_v = (id<MTL4ArgumentTable>)mtl4_at_pres_v, at_f = (id<MTL4ArgumentTable>)mtl4_at_pres_f;
    id<MTLBuffer> ubuf = mtl4_pres_ubuf[l->slot];
    size_t used = 0;
    NSMutableArray *retain = [NSMutableArray new], *unres = nil;
    [alloc reset];
    [cb beginCommandBufferWithAllocator:alloc];
    if (residency && detach_on() && name_residency()) [cb useResidencySet:residency];

    id<MTLTexture> target = drawable.texture;
    MTLViewport viewport = picture_viewport(target.width, target.height, l->fit);
    // Window scaling by MetalFX, as mtl4-fx.h does it where a drawable is there from the start.
    id<MTLTexture> scaled = l->filter == 2
        ? mtl4_fx4_prepare(l->picture, target.pixelFormat, (NSUInteger)viewport.width, (NSUInteger)viewport.height, &retain) : nil;
    if (scaled) {
        os_unfair_lock_lock(&residency_lock);
        drain_pending_residency();
        if (residency_dirty) { pace_residency(residency); if (keep_ms() || detach_on()) keep_resident(); residency_dirty = 0; }
        os_unfair_lock_unlock(&residency_lock);
        [retain addObject:fx4_in]; [retain addObject:fx4_out];
        id<MTL4FXSpatialScaler> scaler = (id<MTL4FXSpatialScaler>)fx4_scaler;
        // Straight from the picture where its use allows: it holds still until `drawn`, as for the draw below, and the scaler waits for the fence itself.
        // Before anything has signalled that fence, the copy goes ahead of the scaler and does.
        const BOOL straight = mtl4_disp_fence_armed && (l->picture.usage & scaler.colorTextureUsage) == scaler.colorTextureUsage
            && l->picture.storageMode == MTLStorageModePrivate;
        if (!straight) {
            id<MTL4ComputeCommandEncoder> copy = [cb computeCommandEncoder];
            if (mtl4_disp_fence_armed) [copy waitForFence:mtl4_disp_fence beforeEncoderStages:MTLStageBlit];
            [copy copyFromTexture:l->picture toTexture:fx4_in];
            [copy updateFence:mtl4_disp_fence afterEncoderStages:MTLStageBlit];
            [copy endEncoding];
        }
        scaler.colorTexture = straight ? l->picture : fx4_in;
        scaler.outputTexture = fx4_out;
        scaler.inputContentWidth = fx4_iw;
        scaler.inputContentHeight = fx4_ih;
        scaler.fence = mtl4_disp_fence;
        [scaler encodeToCommandBuffer:cb];
        scaler.colorTexture = nil; scaler.outputTexture = nil;
    }
    MTL4RenderPassDescriptor *pass = [MTL4RenderPassDescriptor new];
    pass.colorAttachments[0].texture = target;
    pass.colorAttachments[0].storeAction = MTLStoreActionStore;
    pass.colorAttachments[0].loadAction = l->fit ? MTLLoadActionClear : MTLLoadActionDontCare;
    if (l->fit) pass.colorAttachments[0].clearColor = MTLClearColorMake(0, 0, 0, 1);
    id<MTL4RenderCommandEncoder> enc = [cb renderCommandEncoderWithDescriptor:pass];
    if (l->fit) {
        [enc setViewport:viewport];
        [enc setScissorRect:(MTLScissorRect){ (NSUInteger)viewport.originX, (NSUInteger)viewport.originY, (NSUInteger)viewport.width, (NSUInteger)viewport.height }];
    }
    if (scaled) [enc barrierAfterQueueStages:MTLStageAll beforeStages:MTLStageFragment visibilityOptions:MTL4VisibilityOptionDevice];
    [enc setArgumentTable:at_v atStages:MTLRenderStageVertex];
    [enc setArgumentTable:at_f atStages:MTLRenderStageFragment];
    [retain addObject:l->picture];
    if (l->guard) {
        uint32_t linear = l->filter != 0;
        [enc setRenderPipelineState:l->edge ? fg_edge_pipeline : fg_guard_pipeline];
        if (l->edge) {
            [at_f setTexture:l->motion.gpuResourceID atIndex:3];
            [at_f setTexture:l->depth.gpuResourceID atIndex:4];
            [at_f setAddress:mtl4_pres_push(ubuf, &used, l->edge_params, sizeof l->edge_params, retain, &unres) atIndex:1];
            [retain addObject:l->motion]; [retain addObject:l->depth];
        }
        [at_f setTexture:l->before.gpuResourceID atIndex:1];
        [at_f setTexture:l->now.gpuResourceID atIndex:2];
        [at_f setAddress:mtl4_pres_push(ubuf, &used, &linear, sizeof linear, retain, &unres) atIndex:0];
        [retain addObject:l->before]; [retain addObject:l->now];
    } else {
        [enc setRenderPipelineState:present_filter_pipeline(l->filter, scaled != nil, l->pipeline)];
    }
    [at_f setTexture:(scaled ?: l->picture).gpuResourceID atIndex:0];
    [enc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
    if (l->overlay && overlay_pipeline) {
        [retain addObject:l->overlay];
        const uint64_t ask = l->marks ? mtl4_pres_push(ubuf, &used, &l->ask, sizeof l->ask, retain, &unres) : 0;
        if (ask) marks_draw(enc, at_v, at_f, l->overlay, ask);
        else {
            [enc setRenderPipelineState:overlay_for(l->filter)];
            [at_f setTexture:l->overlay.gpuResourceID atIndex:0];
            [enc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
        }
    }
    if (l->hud_on && fps_hud_pipeline) {
        fit_fps_hud(&l->hud, target.width, target.height, viewport.width, viewport.height);
        uint64_t at = mtl4_pres_push(ubuf, &used, &l->hud, sizeof l->hud, retain, &unres);
        if (at) {
            [enc setRenderPipelineState:fps_hud_pipeline];
            [at_v setAddress:at atIndex:0];
            [at_f setAddress:at atIndex:0];
            [enc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:6];
        }
    }
    mtl4_draw_panels(enc, at_v, at_f, ubuf, &used, viewport, retain, &unres);
    if (scaled) {
        [enc updateFence:mtl4_disp_fence afterEncoderStages:MTLStageFragment];
        mtl4_disp_fence_armed = 1;
    }
    [enc endEncoding];
    // What it reads stays resident by itself, whatever the title has given up since (disp-hold.h).
    NSMutableArray<id<MTLTexture>> *reads = [NSMutableArray new];
    for (id r in retain) if ([r conformsToProtocol:@protocol(MTLTexture)]) [reads addObject:r];
    disp_hold_keep(cb, l->slot, reads);
    if (unres) { // more small numbers than the ring's own buffer holds
        os_unfair_lock_lock(&residency_lock);
        drain_pending_residency();
        if (residency_dirty) { pace_residency(residency); if (keep_ms() || detach_on()) keep_resident(); residency_dirty = 0; }
        os_unfair_lock_unlock(&residency_lock);
    }
    [cb endCommandBuffer];

    const u64 frame = l->frame;
    const uint32_t gen = atomic_load_explicit(&mtl4_disp_gen, memory_order_relaxed);
    const BOOL made = l->made;
    const double at = ct_on() ? tl_now() : 0;
    const u64 commit_ns = now_ns();
    MTL4CommitOptions *options = [MTL4CommitOptions new];
    [options addFeedbackHandler:^(id<MTL4CommitFeedback> fb) {
        if (!made && at > 0 && !fb.error && fb.GPUStartTime > 0 && fb.GPUEndTime > fb.GPUStartTime) gap_count(at, fb.GPUStartTime, fb.GPUEndTime);
        (void)retain;
        mtl4_slow_note(made ? "present of a made frame" : "present", commit_ns, 0, 0, fb.GPUStartTime, fb.GPUEndTime);
        defer_unresident_drain(l->given_up);
        if (unres) { for (id<MTLAllocation> al in unres) unresident(al); }
        if (fb.error) {
            if (error_word) atomic_fetch_add(error_word, 1);
            mtl4_note_fault_gen(made ? "present_fg_disp" : "present_real", frame, gen, fb.error);
        }
        dispatch_semaphore_signal(sem);
    }];
    fg_log_picture(drawable, made, l->handed);
    al_watch(drawable, l->frame, !made);
    if (made) fg_note_shown();
    [dq4 waitForDrawable:drawable];
    [dq4 commit:&cb count:1 options:options];
    [dq4 signalDrawable:drawable];
    if (l->shown) [dq4 signalEvent:xev value:l->shown];
    [dq4 signalEvent:drawn_ev value:l->drawn];
    // Always the refresh after the one before. Held back to the middle of a long frame, the title's own picture took two refreshes and the pair three:
    // the title waited for the screen at exactly 50 ms a frame, which kept its frames long, and never came out of it (played, 27 December 2026).
    [drawable present];
}

// 3x and 4x. The screen shows one picture a refresh, so there are never more than it has refreshes for until the title's next one: at 60 Hz and 24 real pictures a second that is three of them for
// two in five frames and two for the others, and with 30 real ones it is two, as at 2x. Counted from when frames come, and nothing is held back for it: a frame that comes sooner than the last ones
// finds the screen busy, has two again, and what is still not shown of the frame before is left out (fg_late_behind). So the title never waits for a made picture, whatever is chosen.
// The rest is on the one thread that hands pictures over.
static struct { double due, last, step; } fg_plan;   // seconds: until when the screen has pictures, when the last frame came, and the mean time between them
static int fg_pictures_for(double now, double refresh, int most)
{
    const double gap = fg_plan.last > 0 ? now - fg_plan.last : 0;
    fg_plan.last = now;
    if (gap <= 0 || gap > 0.25) { fg_plan.step = 0; fg_plan.due = now + 2 * refresh; return 2; }
    fg_plan.step = fg_plan.step > 0 ? 0.8 * fg_plan.step + 0.2 * gap : gap;
    const double from = fmin(fmax(fg_plan.due, now), now + 2 * refresh), until = now + fmin(gap, fg_plan.step);
    // With less than a whole refresh lent from the next frame, or the parts of one that every frame leaves over would never be used.
    const int room = (int)floor((until - from) / refresh + 0.9), n = room < 2 ? 2 : room > most ? most : room;
    fg_plan.due = from + n * refresh;
    return n;
}

// How often the screen with the game's window shows a picture. Asked again every 5 s, where AppKit wants to be asked.
static double fg_refresh(void)
{
    static _Atomic int hz = 60;
    static u64 asked;
    const u64 now = now_ns();
    if (!asked || now - asked > 5000000000ull) {
        asked = now;
        dispatch_async(dispatch_get_main_queue(), ^{
            NSView *view = (__bridge NSView *)metal_view;
            NSScreen *screen = ([view isKindOfClass:[NSView class]] ? view.window.screen : nil) ?: NSScreen.mainScreen;
            const NSInteger most = screen.maximumFramesPerSecond;
            if (most >= 24 && most <= 480) atomic_store(&hz, (int)most);
        });
    }
    return 1.0 / atomic_load(&hz);
}

// The made pictures of a frame: one as ever, or as many as there is room for on the screen.
API_AVAILABLE(macos(26.0))
static void fg_late_made(WinMacLate *l, id<MTL4CommandQueue> dq4)
{
    int n = 2;
    float at[2] = { 0, 0 };
    id<MTLTexture> out[2] = { nil, nil };
    if (l->row && !fg_late_behind(l)) {
        fg_late_finish(l, dq4);
        if (!l->lost) n = fg_pictures_for((double)now_ns() * 1e-9, fg_refresh(), l->most);
        if (n > 2) {
            char why[300] = "";
            at[0] = n == 3 ? 1.0f / 3 : 0.25f;
            at[1] = 1 - at[0];
            if (!redstone_between(l->row, dq4, at, 2, out, why, sizeof why)) {
                n = 2;
                static _Atomic int told;
                if (atomic_fetch_add(&told, 1) < 8) fprintf(stderr, "winmac_metal: AMD Redstone: only the picture in the middle this time: %s\n", why);
            }
        }
        atomic_fetch_add(&fg_rows[n], 1);
    }
    // The first with what was taken for the one in the middle, for `drawn` has to grow from one to the next.
    const u64 drawn = l->drawn;
    const int slot = l->slot;
    for (int i = 0; i < n - 1; i++) {
        WinMacLate *p = l;
        if (n > 2) {
            const float t = n == 3 ? at[i] : 0.25f * (float)(i + 1);
            p = [WinMacLate new];
            p->slot = i ? l->slots[i - 1] : slot;
            p->drawn = drawn + (u64)i;
            p->frame = l->frame; p->handed = l->handed; p->handoff = l->handoff; p->made = YES; p->fit = l->fit; p->filter = l->filter;
            p->picture = n == 4 && i == 1 ? l->picture : out[i != 0];
            p->before = l->before; p->now = l->now; p->overlay = l->overlay; p->pipeline = l->pipeline;
            p->hud_on = l->hud_on; p->hud = l->hud; p->marks = l->marks; p->ask = l->ask;
            p->ask.part = 1 - t;
        }
        fg_late_draw(p, dq4);
    }
    for (int i = l->row ? n - 2 : 2; i < 2; i++) if (l->slots[i] >= 0) dispatch_semaphore_signal(mtl4_pres_sem[l->slots[i]]);
}

// `made` (nil: none this time) and the title's own picture, in this order. On the title's thread, under `submit_lock`.
API_AVAILABLE(macos(26.0))
static void fg_late_show(WinMacLate *made, WinMacLate *real, u64 handoff)
{
    id<MTL4CommandQueue> dq4 = (id<MTL4CommandQueue>)mtl4_disp_queue;
    fg_late_posted = YES;
    real->handoff = handoff;
    if (made) made->handoff = handoff;
    atomic_store(&fg_late_newest, handoff);
    if (made) disp_hold_commit(mtl4_xev, handoff, ^{ fg_late_made(made, dq4); });
    disp_hold_commit(mtl4_xev, handoff, ^{
        fg_late_draw(real, dq4);
        dispatch_semaphore_signal(fg_late_room);
    });
}
