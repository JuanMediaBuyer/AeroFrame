// Inline Metal 4 FX (`MTL4FXTemporalScaler`, `MTL4FXSpatialScaler`,
// `MTL4FXFrameInterpolator`) and native Metal 4 presentation (`present_mtl4_body`).
//
// Included by tools/macos/metal-bridge.sh between mtl4-cmd-state.h and
// mtl4-cmd-submit.h. All macOS 26+ APIs are guarded by WINMAC_HAVE_MTL4FX and
// @available(macOS 26.0, *) so both x86_64 and arm64 compile cleanly at 15.0.

#if WINMAC_HAVE_MTL4 && __has_include(<MetalFX/MTL4FXTemporalScaler.h>) && __has_include(<MetalFX/MTL4FXFrameInterpolator.h>)
#define WINMAC_HAVE_MTL4FX 1
#else
#define WINMAC_HAVE_MTL4FX 0
#endif

#if WINMAC_HAVE_MTL4FX

#ifndef GT_MFX_TEMPORAL
#define GT_MFX_TEMPORAL 0x4F7000ull
#define GT_MFX_SPATIAL  0x4F7100ull
#define GT_MFX_FG       0x4F7200ull
#define GT_PRESENT      0x4F7300ull
#endif

enum {
    MTL4_PRES_RING = 32,
    MTL4_PRES_UBUF_BYTES = 65536,
};
_Static_assert(MTL4_PRES_RING == DISP_HOLD_SLOTS, "a residency set for every slot");

static int mtl4_fx_is_ready = 0;
static __strong id mtl4_fx_compiler;
static __strong id mtl4_disp_queue;
static id<MTLFence> mtl4_disp_fence;
static int mtl4_disp_fence_armed = 0;
static u64 mtl4_disp_done_val = 0; // of `mtl4_drawn_ev`: the title's last picture is drawn

static __strong id mtl4_pres_alloc[MTL4_PRES_RING];
static __strong id mtl4_pres_cb[MTL4_PRES_RING];
static dispatch_semaphore_t mtl4_pres_sem[MTL4_PRES_RING];
static id<MTLBuffer> mtl4_pres_ubuf[MTL4_PRES_RING];
static u64 mtl4_pres_idx = 0;

static __strong id mtl4_at_pres_v;
static __strong id mtl4_at_pres_f;
static __strong id mtl4_at_pres_c;

static id<MTLBuffer> mtl4_proj_res_map, mtl4_proj_res_cam;
static id<MTLTexture> mtl4_proj_res_d, mtl4_proj_res_m;

static void mtl4_fg_project_release(void)
{
    if (mtl4_proj_res_map) { defer_unresident(mtl4_proj_res_map); mtl4_proj_res_map = nil; }
    if (mtl4_proj_res_cam) { defer_unresident(mtl4_proj_res_cam); mtl4_proj_res_cam = nil; }
    if (mtl4_proj_res_d) { defer_unresident(mtl4_proj_res_d); mtl4_proj_res_d = nil; }
    if (mtl4_proj_res_m) { defer_unresident(mtl4_proj_res_m); mtl4_proj_res_m = nil; }
}

static void mtl4_fg_project_sync_residency(void)
{
    if (mtl4_proj_res_map != fg_project_map) {
        if (mtl4_proj_res_map) defer_unresident(mtl4_proj_res_map);
        mtl4_proj_res_map = fg_project_map;
        if (mtl4_proj_res_map) make_resident(mtl4_proj_res_map);
    }
    if (mtl4_proj_res_cam != fg_project_camera) {
        if (mtl4_proj_res_cam) defer_unresident(mtl4_proj_res_cam);
        mtl4_proj_res_cam = fg_project_camera;
        if (mtl4_proj_res_cam) make_resident(mtl4_proj_res_cam);
    }
    if (mtl4_proj_res_d != fg_project_depth) {
        if (mtl4_proj_res_d) defer_unresident(mtl4_proj_res_d);
        mtl4_proj_res_d = fg_project_depth;
        if (mtl4_proj_res_d) make_resident(mtl4_proj_res_d);
    }
    if (mtl4_proj_res_m != fg_project_motion) {
        if (mtl4_proj_res_m) defer_unresident(mtl4_proj_res_m);
        mtl4_proj_res_m = fg_project_motion;
        if (mtl4_proj_res_m) make_resident(mtl4_proj_res_m);
    }
    os_unfair_lock_lock(&residency_lock);
    drain_pending_residency();
    if (residency_dirty) { pace_residency(residency); if (keep_ms() || detach_on()) keep_resident(); residency_dirty = 0; }
    os_unfair_lock_unlock(&residency_lock);
}

static __strong id mfx4_temporal;
static struct mfx_temporal_key mfx4_temporal_k;

static __strong id mfx4_spatial;
static struct mfx_spatial_key mfx4_spatial_k;

static __strong id fx4_scaler;
static id<MTLTexture> fx4_in, fx4_out;
static NSUInteger fx4_iw, fx4_ih, fx4_ow, fx4_oh;
static MTLPixelFormat fx4_ifmt, fx4_ofmt;
static int fx4_failed = 0;

static u64 mfx_fg4_use_clock = 0;

static int mtl4_fx_enabled(void)
{
    static int on = -1;
    if (on < 0) {
        const char *e = getenv("WINMAC_MTL4_FX");
        on = (e && !strcmp(e, "0")) ? 0 : 1;
    }
    return on && mtl4_fx_is_ready;
}

static void mtl4_fx_init(void)
{
    if (!device) return;
    const char *e = getenv("WINMAC_MTL4_FX");
    if (e && !strcmp(e, "0")) return;
    if (@available(macOS 26.0, *)) {
        NSError *err = nil;
        MTL4CompilerDescriptor *cd = [MTL4CompilerDescriptor new];
        id<MTL4Compiler> comp = [device newCompilerWithDescriptor:cd error:&err];
        if (!comp) {
            fprintf(stderr, "winmac_metal: mtl4 fx compiler creation failed: %s\n",
                    err.localizedDescription.UTF8String ?: "?");
            return;
        }
        for (int i = 0; i < MTL4_PRES_RING; i++) {
            mtl4_pres_alloc[i] = [device newCommandAllocator];
            mtl4_pres_cb[i] = [device newCommandBuffer];
            mtl4_pres_sem[i] = dispatch_semaphore_create(1);
            mtl4_pres_ubuf[i] = [device newBufferWithLength:MTL4_PRES_UBUF_BYTES
                                                    options:MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked];
            if (!mtl4_pres_alloc[i] || !mtl4_pres_cb[i] || !mtl4_pres_sem[i] || !mtl4_pres_ubuf[i]) {
                fprintf(stderr, "winmac_metal: mtl4 present ring init failed at slot %d\n", i);
                return;
            }
            make_resident(mtl4_pres_ubuf[i]);
        }
        mtl4_at_pres_v = mtl4_make_arg_table(2, 0, 0, NO);
        mtl4_at_pres_f = mtl4_make_arg_table(4, 8, 0, NO);
        mtl4_at_pres_c = mtl4_make_arg_table(4, 8, 0, NO);
        if (!mtl4_at_pres_v || !mtl4_at_pres_f || !mtl4_at_pres_c) return;

        id<MTL4CommandQueue> dq4 = [device newMTL4CommandQueue];
        id<MTLFence> df4 = [device newFence];
        if (!dq4 || !df4) {
            fprintf(stderr, "winmac_metal: mtl4 display queue creation failed\n");
            return;
        }
        if (residency && !detach_on()) [dq4 addResidencySet:residency];

        mtl4_fx_compiler = comp;
        mtl4_disp_queue = dq4;
        mtl4_disp_fence = df4;
        mtl4_disp_fence_armed = 0;
        mtl4_disp_done_val = 0;
        mtl4_drawn_ev = [device newSharedEvent];
        if (!mtl4_drawn_ev) return;
        mtl4_fx_is_ready = 1;
    }
}

static id mtl4_get_temporal_scaler(
    struct mfx_temporal_key want, NSMutableArray **cb_retain, int *just_created) API_AVAILABLE(macos(26.0))
{
    if (!mtl4_fx_is_ready || !mtl4_fx_compiler) return nil;
    if (![MTLFXTemporalScalerDescriptor supportsMetal4FX:device]) return nil;
    if (mfx4_temporal && memcmp(&mfx4_temporal_k, &want, sizeof(want)) == 0) {
        if (just_created) *just_created = 0;
        return mfx4_temporal;
    }
    if (mfx4_temporal) {
        if (!*cb_retain) *cb_retain = [NSMutableArray new];
        [*cb_retain addObject:mfx4_temporal];
        mfx4_temporal = nil;
    }
    MTLFXTemporalScalerDescriptor *md = mfx_descriptor(want);
    id<MTL4FXTemporalScaler> s4 = [md newTemporalScalerWithDevice:device compiler:(id<MTL4Compiler>)mtl4_fx_compiler];
    if (s4) {
        mfx4_temporal = s4;
        mfx4_temporal_k = want;
        if (just_created) *just_created = 1;
        mfx_remember(want);
        fprintf(stderr, "winmac_metal: MetalFX 4 temporal scaler created %lux%lu -> %lux%lu (cfmt=%lu dfmt=%lu mfmt=%lu rfmt=%lu)\n",
                (unsigned long)want.in_w, (unsigned long)want.in_h,
                (unsigned long)want.out_w, (unsigned long)want.out_h,
                (unsigned long)want.color_fmt, (unsigned long)want.depth_fmt,
                (unsigned long)want.motion_fmt, (unsigned long)want.reactive_fmt);
    } else {
        fprintf(stderr, "winmac_metal: MetalFX 4 temporal scaler unsupported for %lux%lu -> %lux%lu; falling back\n",
                (unsigned long)want.in_w, (unsigned long)want.in_h,
                (unsigned long)want.out_w, (unsigned long)want.out_h);
    }
    return s4;
}

static id mtl4_get_spatial_scaler(
    struct mfx_spatial_key want, NSMutableArray **cb_retain) API_AVAILABLE(macos(26.0))
{
    if (!mtl4_fx_is_ready || !mtl4_fx_compiler) return nil;
    if (![MTLFXSpatialScalerDescriptor supportsMetal4FX:device]) return nil;
    if (mfx4_spatial && memcmp(&mfx4_spatial_k, &want, sizeof(want)) == 0) return mfx4_spatial;
    if (mfx4_spatial) {
        if (!*cb_retain) *cb_retain = [NSMutableArray new];
        [*cb_retain addObject:mfx4_spatial];
        mfx4_spatial = nil;
    }
    MTLFXSpatialScalerDescriptor *sd = [MTLFXSpatialScalerDescriptor new];
    sd.colorTextureFormat = want.color_fmt;
    sd.outputTextureFormat = MTLPixelFormatRGBA16Float;
    sd.inputWidth = want.in_w;
    sd.inputHeight = want.in_h;
    sd.outputWidth = want.out_w;
    sd.outputHeight = want.out_h;
    sd.colorProcessingMode = want.mode;
    id<MTL4FXSpatialScaler> s4 = [sd newSpatialScalerWithDevice:device compiler:(id<MTL4Compiler>)mtl4_fx_compiler];
    if (s4) {
        mfx4_spatial = s4;
        mfx4_spatial_k = want;
        fprintf(stderr, "winmac_metal: MetalFX 4 spatial scaler created %lux%lu -> %lux%lu\n",
                (unsigned long)want.in_w, (unsigned long)want.in_h,
                (unsigned long)want.out_w, (unsigned long)want.out_h);
    }
    return s4;
}

static id<MTLTexture> mtl4_fx4_prepare(
    id<MTLTexture> plane, MTLPixelFormat format, NSUInteger width, NSUInteger height,
    NSMutableArray **cb_retain) API_AVAILABLE(macos(26.0))
{
    if (fx4_failed || !mtl4_fx_is_ready || !mtl4_fx_compiler || plane.width > width || plane.height > height) return nil;
    if (fx4_scaler && fx4_iw == plane.width && fx4_ih == plane.height && fx4_ow == width && fx4_oh == height
        && fx4_ifmt == plane.pixelFormat && fx4_ofmt == format)
        return fx4_out;
    if (fx4_scaler || fx4_in || fx4_out) {
        if (!*cb_retain) *cb_retain = [NSMutableArray new];
        if (fx4_scaler) [*cb_retain addObject:fx4_scaler];
        if (fx4_in) { defer_unresident(fx4_in); [*cb_retain addObject:fx4_in]; }
        if (fx4_out) { defer_unresident(fx4_out); [*cb_retain addObject:fx4_out]; }
        fx4_scaler = nil; fx4_in = nil; fx4_out = nil;
    }
    if (![MTLFXSpatialScalerDescriptor supportsMetal4FX:device]) {
        fx4_failed = 1;
        fprintf(stderr, "winmac_metal: window filter metalfx: %s; the picture is scaled as cubic does\n", "not on this Mac");
        return nil;
    }
    MTLFXSpatialScalerDescriptor *d = [MTLFXSpatialScalerDescriptor new];
    d.inputWidth = plane.width; d.inputHeight = plane.height;
    d.outputWidth = width; d.outputHeight = height;
    d.colorTextureFormat = plane.pixelFormat; d.outputTextureFormat = format;
    d.colorProcessingMode = MTLFXSpatialScalerColorProcessingModePerceptual;
    id<MTL4FXSpatialScaler> s = [d newSpatialScalerWithDevice:device compiler:(id<MTL4Compiler>)mtl4_fx_compiler];
    if (!s) {
        fx4_failed = 1;
        fprintf(stderr, "winmac_metal: window filter metalfx: %s; the picture is scaled as cubic does\n", "Metal made no scaler");
        return nil;
    }
    MTLTextureDescriptor *ti = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:plane.pixelFormat
                                                                                  width:plane.width height:plane.height mipmapped:NO];
    ti.storageMode = MTLStorageModePrivate;
    ti.hazardTrackingMode = MTLHazardTrackingModeUntracked;
    ti.usage = s.colorTextureUsage | MTLTextureUsageShaderRead;
    MTLTextureDescriptor *to = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:format
                                                                                  width:width height:height mipmapped:NO];
    to.storageMode = MTLStorageModePrivate;
    to.hazardTrackingMode = MTLHazardTrackingModeUntracked;
    to.usage = s.outputTextureUsage | MTLTextureUsageShaderRead;
    fx4_in = [device newTextureWithDescriptor:ti];
    fx4_out = [device newTextureWithDescriptor:to];
    if (!fx4_in || !fx4_out) { fx4_failed = 1; fx4_in = nil; fx4_out = nil; return nil; }
    make_resident(fx4_in);
    make_resident(fx4_out);
    fx4_scaler = s;
    fx4_iw = plane.width; fx4_ih = plane.height;
    fx4_ow = width; fx4_oh = height;
    fx4_ifmt = plane.pixelFormat; fx4_ofmt = format;
    fprintf(stderr, "winmac_metal: window filter metalfx: %lux%lu -> %lux%lu\n",
            (unsigned long)fx4_iw, (unsigned long)fx4_ih, (unsigned long)fx4_ow, (unsigned long)fx4_oh);
    return fx4_out;
}

static id mtl4_get_frame_interpolator(
    MTLPixelFormat color_fmt, MTLPixelFormat depth_fmt, MTLPixelFormat motion_fmt,
    MTLPixelFormat ui_fmt, MTLPixelFormat output_fmt,
    NSUInteger in_w, NSUInteger in_h, NSUInteger out_w, NSUInteger out_h) API_AVAILABLE(macos(26.0))
{
    if (!mtl4_fx_is_ready || !mtl4_fx_compiler || !mfx_fg_mtl4_ok || !in_w || !in_h || !out_w || !out_h) return nil;
    int victim = 0;
    u64 oldest = ~0ull;
    for (int i = 0; i < MFX_FG_CACHE_CAP; i++) {
        struct mfx_fg_entry *e = &mfx_fg4_cache[i];
        if (e->used && e->color_fmt == (u64)color_fmt && e->depth_fmt == (u64)depth_fmt
            && e->motion_fmt == (u64)motion_fmt && e->ui_fmt == (u64)ui_fmt
            && e->output_fmt == (u64)output_fmt
            && e->in_w == (u64)in_w && e->in_h == (u64)in_h
            && e->out_w == (u64)out_w && e->out_h == (u64)out_h) {
            e->last_use = ++mfx_fg4_use_clock;
            return e->failed ? nil : e->interp;
        }
        if (!e->used) { victim = i; oldest = 0; }
        else if (e->last_use < oldest) { oldest = e->last_use; victim = i; }
    }
    MTLFXFrameInterpolatorDescriptor *d = [MTLFXFrameInterpolatorDescriptor new];
    d.colorTextureFormat = color_fmt;
    d.outputTextureFormat = output_fmt;
    d.depthTextureFormat = depth_fmt;
    d.motionTextureFormat = motion_fmt;
    if (ui_fmt != MTLPixelFormatInvalid) d.uiTextureFormat = ui_fmt;
    d.inputWidth = in_w;
    d.inputHeight = in_h;
    d.outputWidth = out_w;
    d.outputHeight = out_h;
    id<MTL4FXFrameInterpolator> fg4 = [d newFrameInterpolatorWithDevice:device compiler:(id<MTL4Compiler>)mtl4_fx_compiler];
    struct mfx_fg_entry *slot = &mfx_fg4_cache[victim];
    slot->used = 1;
    slot->failed = (fg4 == nil) ? 1 : 0;
    slot->color_fmt = (u64)color_fmt;
    slot->depth_fmt = (u64)depth_fmt;
    slot->motion_fmt = (u64)motion_fmt;
    slot->ui_fmt = (u64)ui_fmt;
    slot->output_fmt = (u64)output_fmt;
    slot->in_w = (u64)in_w;
    slot->in_h = (u64)in_h;
    slot->out_w = (u64)out_w;
    slot->out_h = (u64)out_h;
    slot->last_use = ++mfx_fg4_use_clock;
    slot->interp = fg4;
    if (!fg4) {
        fprintf(stderr, "winmac_metal: MTL4FXFrameInterpolator creation failed (%lux%lu c=%lu d=%lu mv=%lu ui=%lu -> %lux%lu o=%lu)\n",
                (unsigned long)in_w, (unsigned long)in_h, (unsigned long)color_fmt,
                (unsigned long)depth_fmt, (unsigned long)motion_fmt, (unsigned long)ui_fmt,
                (unsigned long)out_w, (unsigned long)out_h, (unsigned long)output_fmt);
    }
    return fg4;
}

static inline uint64_t mtl4_pres_push(
    id<MTLBuffer> ubuf, size_t *used, const void *bytes, size_t len,
    NSMutableArray *retain, NSMutableArray **unres)
{
    if (!bytes || !len) return ubuf ? ubuf.gpuAddress : 0;
    size_t aligned = (len + 15u) & ~(size_t)15u;
    if (ubuf && *used + aligned <= ubuf.length) {
        size_t off = *used;
        memcpy((uint8_t *)ubuf.contents + off, bytes, len);
        *used = off + aligned;
        return ubuf.gpuAddress + (uint64_t)off;
    }
    size_t alloc_len = aligned < 256u ? 256u : aligned;
    id<MTLBuffer> tmp = [device newBufferWithLength:alloc_len
                                            options:MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked];
    if (!tmp) return 0;
    memcpy(tmp.contents, bytes, len);
    make_resident(tmp);
    if (retain) [retain addObject:tmp];
    if (unres) {
        if (!*unres) *unres = [NSMutableArray new];
        [*unres addObject:tmp];
    }
    return tmp.gpuAddress;
}

static void mtl4_draw_panels(
    id<MTL4RenderCommandEncoder> renc, id<MTL4ArgumentTable> at_v, id<MTL4ArgumentTable> at_f,
    id<MTLBuffer> ubuf, size_t *uused, MTLViewport viewport,
    NSMutableArray *retain, NSMutableArray **unres) API_AVAILABLE(macos(26.0))
{
    if (!panel_pipeline) return;
    id<MTLTexture> snap[PANELS];
    u64 pplace[PANELS], pinset[PANELS];
    int shown = 0;
    os_unfair_lock_lock(&panel_lock);
    shown = panels_shown;
    if (shown) {
        for (int i = 0; i < PANELS; i++) {
            snap[i] = panel_tex[i];
            pplace[i] = panel_place[i];
            pinset[i] = panel_inset[i];
        }
    }
    os_unfair_lock_unlock(&panel_lock);
    if (!shown && !rt_view_tex) return;
    for (int i = 0; i <= PANELS; i++) {
        id<MTLTexture> t = i < PANELS ? (shown ? snap[i] : nil) : rt_view_tex;
        if (!t) continue;
        if (retain) [retain addObject:t];
        float tw = (float)viewport.width, th = (float)viewport.height;
        float w = (float)t.width, h = (float)t.height;
        float inset = i < PANELS ? (float)pinset[i] : 16.0f;
        struct fps_hud_uniform u;
        memset(&u, 0, sizeof(u));
        u64 place = i < PANELS ? pplace[i] : 1;
        u.rect[0] = place == 1 ? inset : floorf((tw - w) * 0.5f);
        u.rect[1] = place == 0 ? floorf((th - h) * 0.5f) : inset;
        u.rect[2] = w;
        u.rect[3] = h;
        u.inv_target[0] = tw > 0.0f ? 1.0f / tw : 0.0f;
        u.inv_target[1] = th > 0.0f ? 1.0f / th : 0.0f;
        uint64_t ua = mtl4_pres_push(ubuf, uused, &u, sizeof(u), retain, unres);
        if (!ua) continue;
        [renc setRenderPipelineState:panel_pipeline];
        [at_v setAddress:ua atIndex:0];
        [at_f setTexture:t.gpuResourceID atIndex:0];
        [renc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:6];
    }
}

static int fg_pass_capture_mtl4(
    id<MTLTexture> color, id<MTL4CommandQueue> q4, u64 frame_id) API_AVAILABLE(macos(26.0))
{
    struct fg_pass_targets *t = fg_temporal_seen ? NULL : fg_pass_find_targets(color);
    if (!t || !t->depth || !t->motion) return 0;
    id<MTLComputePipelineState> spso = mfx_fg_snap_pipeline(0);
    if (!spso) return 0;

    NSUInteger w = t->width, h = t->height;
    NSMutableArray *cap_retain = [NSMutableArray new];
    id<MTLTexture> snap_d = mfx_ensure_private_tex(
        &fg_depth_r32f, &fg_depth_w, &fg_depth_h, &fg_depth_fmt, &fg_depth_usage,
        w, h, MTLPixelFormatR32Float, MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite, cap_retain);
    id<MTLTexture> snap_m = mfx_ensure_private_tex(
        &fg_motion_snap, &fg_mv_w, &fg_mv_h, &fg_mv_fmt, &fg_mv_usage,
        w, h, t->motion.pixelFormat, MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite, cap_retain);
    if (!snap_d || !snap_m) return 0;

    int cap_slot = (int)(mtl4_pres_idx++ & (MTL4_PRES_RING - 1));
    if (!mtl4_wait_sem(mtl4_pres_sem[cap_slot], "present_fg_pass_cap")) return 0;

    os_unfair_lock_lock(&residency_lock);
    drain_pending_residency();
    if (residency_dirty) { pace_residency(residency); if (keep_ms() || detach_on()) keep_resident(); residency_dirty = 0; }
    os_unfair_lock_unlock(&residency_lock);

    int ov = fg_pass_reverse_z_override();
    int rev = (ov >= 0) ? ov : (t->depth_reversed == 1 ? 1 : 0);
    float smv_sx = fg_mv_scale_custom ? fg_mv_sx : 1.0f;
    float smv_sy = fg_mv_scale_custom ? fg_mv_sy : 1.0f;
    struct fg_snap_args sa = {
        (uint32_t)w, (uint32_t)h, smv_sx, smv_sy, (uint32_t)(rev ? 1u : 0u),
        fg_clean() ? 1u : 0u,
    };

    id<MTL4CommandAllocator> calloc4 = (id<MTL4CommandAllocator>)mtl4_pres_alloc[cap_slot];
    id<MTL4CommandBuffer> cb_cap4 = (id<MTL4CommandBuffer>)mtl4_pres_cb[cap_slot];
    id<MTLBuffer> cubuf = mtl4_pres_ubuf[cap_slot];
    id<MTL4ArgumentTable> at_c = (id<MTL4ArgumentTable>)mtl4_at_pres_c;
    size_t cuused = 0;

    [calloc4 reset];
    [cb_cap4 beginCommandBufferWithAllocator:calloc4];
    if (residency && detach_on() && name_residency()) [cb_cap4 useResidencySet:residency];

    id<MTL4ComputeCommandEncoder> ce = [cb_cap4 computeCommandEncoder];
    if (!ce) {
        [cb_cap4 endCommandBuffer];
        dispatch_semaphore_signal(mtl4_pres_sem[cap_slot]);
        return 0;
    }
    [ce waitForFence:mtl4_fence beforeEncoderStages:MTLStageDispatch];
    if (mtl4_rfence_armed) [ce waitForFence:mtl4_rfence beforeEncoderStages:MTLStageDispatch];
    if (mtl4_need_queue_bar || atomic_exchange(&mtl4_post_fault_bar, 0)) {
        [ce barrierAfterQueueStages:MTLStageAll beforeStages:MTLStageDispatch
                  visibilityOptions:MTL4VisibilityOptionDevice | MTL4VisibilityOptionResourceAlias];
        mtl4_need_queue_bar = 0;
    }
    [ce setArgumentTable:at_c];
    [ce setComputePipelineState:spso];
    [at_c setTexture:t->depth.gpuResourceID atIndex:0];
    [at_c setTexture:t->motion.gpuResourceID atIndex:1];
    [at_c setTexture:snap_d.gpuResourceID atIndex:2];
    [at_c setTexture:snap_m.gpuResourceID atIndex:3];
    NSMutableArray *cap_unres = nil;
    [at_c setAddress:mtl4_pres_push(cubuf, &cuused, &sa, sizeof(sa), cap_retain, &cap_unres) atIndex:0];
    [ce dispatchThreadgroups:MTLSizeMake((w + 15) / 16, (h + 15) / 16, 1)
       threadsPerThreadgroup:MTLSizeMake(16, 16, 1)];
    int has_risk = 0;
    __strong id<MTLBuffer> risk_buf = nil;
    size_t risk_off = 0;
    if (fg_project_enabled && !fg_project_failed && fg_risk_pso) {
        [ce barrierAfterEncoderStages:MTLStageDispatch beforeEncoderStages:MTLStageDispatch
                     visibilityOptions:MTL4VisibilityOptionDevice];
        uint32_t zero_risk = 0;
        float rscale[2] = { sa.mv_sx, sa.mv_sy };
        size_t pre_off = cuused;
        uint64_t rbuf_addr = mtl4_pres_push(cubuf, &cuused, &zero_risk, sizeof(zero_risk), cap_retain, &cap_unres);
        if (rbuf_addr && rbuf_addr == cubuf.gpuAddress + (uint64_t)pre_off) {
            risk_buf = cubuf;
            risk_off = pre_off;
        } else if (rbuf_addr && cap_unres.count) {
            risk_buf = (id<MTLBuffer>)cap_unres.lastObject;
            risk_off = 0;
        }
        uint64_t rscale_addr = mtl4_pres_push(cubuf, &cuused, rscale, sizeof(rscale), cap_retain, &cap_unres);
        if (risk_buf && rscale_addr) {
            [ce setComputePipelineState:fg_risk_pso];
            [at_c setTexture:snap_m.gpuResourceID atIndex:0];
            [at_c setAddress:rscale_addr atIndex:0];
            [at_c setAddress:rbuf_addr atIndex:1];
            [ce dispatchThreadgroups:MTLSizeMake(1, 1, 1) threadsPerThreadgroup:MTLSizeMake(128, 1, 1)];
            has_risk = 1;
        } else {
            fg_motion_result(YES);
        }
    }
    [ce updateFence:mtl4_fence afterEncoderStages:MTLStageDispatch];
    [ce endEncoding];
    [cb_cap4 endCommandBuffer];
    mtl4_rfence_armed = 0;
    mtl4_last_was_render = 0;

    [cap_retain addObject:t->depth];
    [cap_retain addObject:t->motion];
    [cap_retain addObject:snap_d];
    [cap_retain addObject:snap_m];
    dispatch_semaphore_t csem = mtl4_pres_sem[cap_slot];
    MTL4CommitOptions *copts = [MTL4CommitOptions new];
    uint32_t cap_qgen = atomic_load_explicit(&mtl4_queue_gen, memory_order_relaxed);
    [copts addFeedbackHandler:^(id<MTL4CommitFeedback> fb) {
        (void)cap_retain;
        al_pair_over(frame_id, 0, fb.GPUStartTime, fb.GPUEndTime, !fb.error);
        if (cap_unres) { for (id<MTLAllocation> al in cap_unres) unresident(al); }
        if (fb.error) {
            if (error_word) atomic_fetch_add(error_word, 1);
            mtl4_note_fault_gen("present_fg_pass_cap", frame_id, cap_qgen, fb.error);
        }
        if (has_risk) {
            fg_motion_result(fb.error != nil || !risk_buf || *(const uint32_t *)((const uint8_t *)risk_buf.contents + risk_off) != 0);
        }
        dispatch_semaphore_signal(csem);
    }];
    al_sends(frame_id);
    [q4 commit:&cb_cap4 count:1 options:copts];
    mtl4_last_on_m3 = 0;

    fg_pass_populate_snap_meta(t, rev);
    fg_pass_log_once("m4-present", t->depth, t->motion, rev, smv_sx, smv_sy);
    return 1;
}

static BOOL fg_project_encode_mtl4(
    id<MTL4CommandBuffer> cb_fg4, id<MTL4ArgumentTable> at_c, id<MTLBuffer> ubuf, size_t *uused,
    id<MTLTexture> current, id<MTLTexture> previous, id<MTLTexture> ui, id<MTLTexture> dst,
    id<MTLTexture> depth, id<MTLTexture> mv, float sx, float sy, float fov, BOOL reverse,
    BOOL reset, NSMutableArray *fg_retain) API_AVAILABLE(macos(26.0))
{
    BOOL valid = fg_project_ready && !reset;
    fg_project_ready = NO;
    NSUInteger w = depth.width, h = depth.height, outW = dst.width, outH = dst.height;
    MTLPixelFormat fmt = MTLPixelFormatRGBA8Unorm;
    MTLTextureUsage read = MTLTextureUsageShaderRead;
    if (!cb_fg4 || !at_c || !ubuf || !isfinite(fov) || fov < 5.0f || fov > 150.0f
        || !fg_project_size(w, h, outW, outH)
        || !isfinite(sx) || !isfinite(sy) || fabsf(sx) > w || fabsf(sy) > h || !sx || !sy
        || previous == current || previous == dst || dst == current || dst == ui || ui == current
        || previous == ui || !fg_project_match(current, fmt, outW, outH, read)
        || !fg_project_match(previous, fmt, outW, outH, read)
        || !fg_project_match(ui, fmt, outW, outH, read)
        || !fg_project_match(dst, fmt, outW, outH, read | MTLTextureUsageShaderWrite)
        || !fg_project_match(depth, MTLPixelFormatR32Float, w, h, read)
        || (mv.pixelFormat != MTLPixelFormatRG16Float && mv.pixelFormat != MTLPixelFormatRG32Float)
        || !fg_project_match(mv, mv.pixelFormat, w, h, read))
        return NO;
    if (!fg_project_init(device, depth, mv)) return NO;
    mtl4_fg_project_sync_residency();

    valid = valid && fg_project_previous.w == w && fg_project_previous.h == h
        && fg_project_previous.outW == outW && fg_project_previous.outH == outH
        && fg_project_previous.reverse == (uint32_t)reverse && fg_project_previous.sx == sx
        && fg_project_previous.sy == sy;
    float focal = 0.5f * h / tanf(fov * (float)(M_PI / 360.0));
    if (fabsf(focal - fg_project_previous.f) > 0.05f * focal) valid = NO;
    FGProjectParams args = {
        (uint32_t)w, (uint32_t)h, (uint32_t)outW, (uint32_t)outH,
        sx, sy, (uint32_t)reverse, valid ? 1u : 0u,
        focal, 1.0f / focal, (float)(outW * h) / (float)(outH * w), 0
    };

    id<MTL4ComputeCommandEncoder> ce = [cb_fg4 computeCommandEncoder];
    if (!ce) return NO;
    [ce waitForFence:mtl4_fence beforeEncoderStages:(MTLStageBlit | MTLStageDispatch)];
    if (mtl4_rfence_armed) [ce waitForFence:mtl4_rfence beforeEncoderStages:(MTLStageBlit | MTLStageDispatch)];
    if (mtl4_need_queue_bar || atomic_exchange(&mtl4_post_fault_bar, 0)) {
        [ce barrierAfterQueueStages:MTLStageAll beforeStages:(MTLStageBlit | MTLStageDispatch)
                  visibilityOptions:MTL4VisibilityOptionDevice | MTL4VisibilityOptionResourceAlias];
        mtl4_need_queue_bar = 0;
    }
    [ce fillBuffer:fg_project_map range:NSMakeRange(0, w * h * 8) value:0];
    [ce barrierAfterEncoderStages:MTLStageBlit beforeEncoderStages:MTLStageDispatch
                visibilityOptions:MTL4VisibilityOptionDevice];
    [ce setArgumentTable:at_c];
    [ce setComputePipelineState:fg_camera_pso];
    [at_c setTexture:depth.gpuResourceID atIndex:0];
    [at_c setTexture:mv.gpuResourceID atIndex:1];
    [at_c setTexture:(valid ? fg_project_depth : depth).gpuResourceID atIndex:6];
    [at_c setTexture:(valid ? fg_project_motion : mv).gpuResourceID atIndex:7];
    [at_c setAddress:fg_project_map.gpuAddress atIndex:0];
    [at_c setAddress:mtl4_pres_push(ubuf, uused, &args, sizeof(args), fg_retain, NULL) atIndex:1];
    [at_c setAddress:fg_project_camera.gpuAddress atIndex:2];
    [ce dispatchThreadgroups:MTLSizeMake(1, 1, 1) threadsPerThreadgroup:MTLSizeMake(128, 1, 1)];
    [ce barrierAfterEncoderStages:MTLStageDispatch beforeEncoderStages:MTLStageDispatch
                visibilityOptions:MTL4VisibilityOptionDevice];
    [ce setComputePipelineState:fg_project_pso];
    MTLSize shape = MTLSizeMake(16, 8, 1);
    [ce dispatchThreads:MTLSizeMake(w, h, 1) threadsPerThreadgroup:shape];
    [ce barrierAfterEncoderStages:MTLStageDispatch beforeEncoderStages:MTLStageDispatch
                visibilityOptions:MTL4VisibilityOptionDevice];
    [ce setComputePipelineState:fg_synthesize_pso];
    [at_c setTexture:current.gpuResourceID atIndex:2];
    [at_c setTexture:previous.gpuResourceID atIndex:3];
    [at_c setTexture:ui.gpuResourceID atIndex:4];
    [at_c setTexture:dst.gpuResourceID atIndex:5];
    [ce dispatchThreads:MTLSizeMake(outW, outH, 1) threadsPerThreadgroup:shape];
    [ce barrierAfterEncoderStages:MTLStageDispatch beforeEncoderStages:MTLStageBlit
                visibilityOptions:MTL4VisibilityOptionDevice];
    [ce copyFromTexture:depth toTexture:fg_project_depth];
    [ce copyFromTexture:mv toTexture:fg_project_motion];
    [ce updateFence:mtl4_fence afterEncoderStages:(MTLStageBlit | MTLStageDispatch)];
    [ce endEncoding];

    if (fg_retain) {
        [fg_retain addObject:fg_project_map];
        [fg_retain addObject:fg_project_camera];
        [fg_retain addObject:fg_project_depth];
        [fg_retain addObject:fg_project_motion];
    }
    mtl4_rfence_armed = 0;
    mtl4_last_was_render = 0;
    mtl4_need_queue_bar = 0;
    fg_project_previous = args;
    fg_project_ready = YES;
    return YES;
}

#include "fg-late.h"

static BOOL present_mtl4_body_impl(
    struct present_args *a, id<CAMetalDrawable> drawable, id<CAMetalDrawable> drawable_interp,
    id<MTLTexture> target, BOOL fit, MTLViewport viewport, id<MTLRenderPipelineState> pipeline,
    u64 start, u64 before_fg, u64 before_real, u64 real_ns) API_AVAILABLE(macos(26.0))
{
    if (!mtl4_fx_is_ready || !mtl4_disp_queue) return NO;
    // No drawable yet: fg-late.h asks for them, one for each picture, when the pictures are made.
    const BOOL late = !drawable;
    const CGSize glass = late ? layer.drawableSize : CGSizeMake(target.width, target.height);
    BOOL between = late ? atomic_load_explicit(&fg_snap_valid, memory_order_acquire) && atomic_load_explicit(&fg_prev_ready, memory_order_acquire)
                        : drawable_interp != nil;
    if (fg_was_late && !late) disp_hold_drain(); // both ways use the same argument tables
    fg_was_late = late;
    mtl4_check_queue_health_locked();
    mtl4_check_disp_queue_health_locked(&mtl4_disp_queue, &mtl4_disp_fence, &mtl4_disp_fence_armed, &mtl4_disp_done_val);
    if (atomic_load(&mtl4_gpu_halted)) {
        pthread_mutex_unlock(&submit_lock);
        a->width = glass.width;
        a->height = glass.height;
        a->cpu_ns = now_ns() - start;
        a->ok = 1;
        return YES;
    }

    id<MTL4CommandQueue> q4 = (id<MTL4CommandQueue>)mtl4_queue;
    id<MTL4CommandQueue> dq4 = (id<MTL4CommandQueue>)mtl4_disp_queue;
    id<MTL4ArgumentTable> at_v = (id<MTL4ArgumentTable>)mtl4_at_pres_v;
    id<MTL4ArgumentTable> at_f = (id<MTL4ArgumentTable>)mtl4_at_pres_f;
    u64 frame_id = a->frame;

    id<MTLTexture> src = a->texture ? OBJ(a->texture) : nil;
    int filter = pipeline ? present_filter() : 0;
    id<MTLTexture> present_src = src;
    BOOL split = fg_composite_target && src && fg_curr_color
        && (fg_composite_target == src
            || ((fg_composite_target.parentTexture ?: fg_composite_target) == (src.parentTexture ?: src)
                && fg_composite_target.width == src.width && fg_composite_target.height == src.height
                && fg_composite_target.pixelFormat == src.pixelFormat));
    if (before_fg && mfx_fg_enabled && mfx_fg_ok && !(a->frame % 120))
        fprintf(stderr, "pace32 projection frame=%llu enabled=%d failed=%d captured=%d split=%d overlay=%d\n",
                a->frame, (int)fg_project_enabled, (int)fg_project_failed, fg_composite_target != nil, (int)split, !!a->overlay);
    fg_composite_target = nil;

    int fg_seeded_this_frame = 0;
    int fg_paced_real = 0;
    double fg_pace_dt = 0.0;
    id<MTLTexture> fg_seed_dst = nil;

    int fg_disp_ready = 0;
    int disp_ip_slot = -1;
    id<MTLTexture> disp_cur_c = nil;
    id<MTLTexture> disp_out_c = nil;
    id<MTLTexture> disp_prev_c = nil;
    id<MTLTexture> disp_depth_tex = nil;
    id<MTLTexture> disp_motion_tex = nil;
    BOOL disp_reset_fg = NO;
    BOOL disp_risky = NO;
    BOOL disp_projected = NO;
    BOOL disp_redstone = NO, disp_marks = NO;
    id disp_begun = nil, disp_row = nil;
    id<MTLTexture> disp_displays = nil; // the copy of the title's displays the pictures of this frame are drawn with
    float disp_mv_sx = 1.0f, disp_mv_sy = 1.0f;
    int disp_depth_rev = 0;
    double disp_half_dt = 0.0;
    int disp_bail_hold = 0;

    // disp-hold.h: this frame's picture is committed to dq4 once q4 has made it.
    BOOL held = disp_hold_on() && !before_fg;
    if (!held) disp_hold_drain();

    // Stage 1: offscreen FG interpolation / seeding on q4 (never blocks q4 on drawables).
    if (__builtin_expect(mfx_fg_enabled && mfx_fg_ok && mfx_fg_mtl4_ok, 0)) {
        int has_snap = atomic_exchange_explicit(&fg_snap_valid, 0, memory_order_acq_rel);
        if (fg_pass_capture_enabled()) {
            if (!has_snap && src && pipeline) has_snap = fg_pass_capture_mtl4(src, q4, frame_id);
            fg_pass_reset_frame();
        }
        if (fg_history_from_pass != fg_snap_from_pass) {
            fg_need_reset = 1;
            fg_history_from_pass = fg_snap_from_pass;
        }
        NSUInteger snap_w = fg_snap_w, snap_h = fg_snap_h;
        fg_snap_w = 0;
        fg_snap_h = 0;
        if (has_snap && src && pipeline && fg_depth_r32f && fg_motion_snap) {
            NSUInteger in_w = snap_w, in_h = snap_h;
            NSUInteger out_w = src.width, out_h = src.height;
            const int turn = fg_redstone_turn(src);
            const BOOL redstone = turn > 0;
            // The interface on a plane of its own is drawn over both pictures below; one inside the picture goes with it.
            if (turn >= 0) split = NO;
            if (!turn) {
                atomic_store_explicit(&fg_prev_ready, 0, memory_order_release);
                fg_need_reset = 1;
                fg_was_redstone = NO;
            }
            id<MTL4FXFrameInterpolator> fg4 = turn >= 0 ? nil : (id<MTL4FXFrameInterpolator>)mtl4_get_frame_interpolator(
                src.pixelFormat, MTLPixelFormatR32Float, fg_motion_snap.pixelFormat,
                split ? src.pixelFormat : MTLPixelFormatInvalid, src.pixelFormat,
                in_w, in_h, out_w, out_h);
            if (fg4) fg_ui_color_extra_usage |= fg4.colorTextureUsage;
            if (split && (!fg4 || (src.usage & fg4.uiTextureUsage) != fg4.uiTextureUsage
                          || (fg_curr_color.usage & fg4.colorTextureUsage) != fg4.colorTextureUsage
                          || (fg_depth_r32f.usage & fg4.depthTextureUsage) != fg4.depthTextureUsage
                          || (fg_motion_snap.usage & fg4.motionTextureUsage) != fg4.motionTextureUsage)) {
                static dispatch_once_t m4_split_fb_once;
                dispatch_once(&m4_split_fb_once, ^{
                    fprintf(stderr, "winmac_metal: FG UI split fallback (mtl4): fg4=%d src_u=0x%lx/0x%lx cur_u=0x%lx/0x%lx\n",
                            fg4 != nil, (unsigned long)src.usage, (unsigned long)(fg4 ? fg4.uiTextureUsage : 0),
                            (unsigned long)fg_curr_color.usage, (unsigned long)(fg4 ? fg4.colorTextureUsage : 0));
                });
                split = NO;
                fg4 = (id<MTL4FXFrameInterpolator>)mtl4_get_frame_interpolator(
                    src.pixelFormat, MTLPixelFormatR32Float, fg_motion_snap.pixelFormat,
                    MTLPixelFormatInvalid, src.pixelFormat, in_w, in_h, out_w, out_h);
                if (fg4) fg_ui_color_extra_usage |= fg4.colorTextureUsage;
            }
            if ((fg4 || redstone)
                && (fg_depth_r32f.usage & fg4.depthTextureUsage) == fg4.depthTextureUsage
                && (fg_motion_snap.usage & fg4.motionTextureUsage) == fg4.motionTextureUsage) {
                MTLTextureUsage col_u = MTLTextureUsageShaderRead | fg4.colorTextureUsage;
                MTLTextureUsage out_u = MTLTextureUsageShaderRead | MTLTextureUsageRenderTarget | fg4.outputTextureUsage;
                if (redstone) out_u |= MTLTextureUsageShaderWrite;
                BOOL separate = !redstone && fg_project_enabled && !fg_project_failed && a->overlay && overlay_pipeline
                    && fg_project_size(in_w, in_h, out_w, out_h)
                    && fg_project_match(src, MTLPixelFormatRGBA8Unorm, out_w, out_h, MTLTextureUsageShaderRead);
                BOOL project = !redstone && fg_project_enabled && !fg_project_failed
                    && ((split && fg_project_size(in_w, in_h, out_w, out_h)
                         && fg_project_match(src, MTLPixelFormatRGBA8Unorm, out_w, out_h, MTLTextureUsageShaderRead))
                        || separate);
                if (project) out_u |= MTLTextureUsageShaderWrite;
                BOOL cut = project && (fg_snap_reset || fg_snap_dt > 0.180f
                    || (fg_prev_time_ns && now_ns() - fg_prev_time_ns > 180000000ull));
                int prev_matches = atomic_load_explicit(&fg_prev_ready, memory_order_acquire)
                    && fg_prev_split == split && !cut
                    && fg_prev_color != nil
                    && fg_prev_w == (u64)out_w && fg_prev_h == (u64)out_h
                    && fg_prev_fmt == (u64)src.pixelFormat
                    && (fg_prev_usage & (u64)col_u) == (u64)col_u;
                fg_prev_split = split;
                if (!prev_matches || !between) {
                    fg_project_ready = fg_was_projected = NO;
                    id<MTLTexture> seed = mfx_ensure_private_tex(
                        &fg_prev_color, &fg_prev_w, &fg_prev_h, &fg_prev_fmt, &fg_prev_usage,
                        out_w, out_h, src.pixelFormat, col_u, nil);
                    if (seed) {
                        fg_seed_dst = seed;
                        fg_seeded_this_frame = 1;
                        atomic_store_explicit(&fg_prev_ready, 1, memory_order_release);
                        fg_need_reset = 1;
                        fg_prev_time_ns = now_ns();
                    } else {
                        atomic_store_explicit(&fg_prev_ready, 0, memory_order_release);
                        fg_need_reset = 1;
                    }
                    drawable_interp = nil; between = NO;
                } else {
                    u64 now_fg = now_ns();
                    double elapsed_s = (fg_prev_time_ns > 0 && now_fg > fg_prev_time_ns)
                        ? (double)(now_fg - fg_prev_time_ns) * 1e-9 : (1.0 / 30.0);
                    double prev_ema = fg_ema_dt > 0.0 ? fg_ema_dt : (1.0 / 30.0);
                    fg_prev_time_ns = now_fg;
                    if (elapsed_s > 0.25) {
                        fg_need_reset = 1;
                        fg_ema_dt = 1.0 / 30.0;
                    } else {
                        double clamped_e = elapsed_s < 0.008 ? 0.008 : (elapsed_s > 0.125 ? 0.125 : elapsed_s);
                        fg_ema_dt = 0.85 * fg_ema_dt + 0.15 * clamped_e;
                    }
                    int hitch_skip = fg_hitch_skip_on();
                    int skip_interp = hitch_skip && elapsed_s > prev_ema * 2.0 && elapsed_s > 0.080;
                    int bail_hold = hitch_skip && elapsed_s > prev_ema * 1.35 && elapsed_s > 0.050;
                    if (skip_interp) {
                        fg_seed_dst = fg_prev_color;
                        fg_seeded_this_frame = 1;
                        fg_need_reset = 1;
                        drawable_interp = nil; between = NO;
                    } else {
                        NSMutableArray *fg_retain = [NSMutableArray new];
                        id<MTLTexture> cur_c = mfx_ensure_private_tex(
                            &fg_curr_color, &fg_curr_w, &fg_curr_h, &fg_curr_fmt, &fg_curr_usage,
                            out_w, out_h, src.pixelFormat, col_u, fg_retain);
                        id<MTLTexture> out_c = mfx_ensure_private_tex(
                            &fg_interp_out, &fg_out_w, &fg_out_h, &fg_out_fmt, &fg_out_usage,
                            out_w, out_h, src.pixelFormat, out_u, fg_retain);
                        id<MTLTexture> plane_of = late && a->overlay ? OBJ(a->overlay) : nil;
                        id<MTLTexture> displays = plane_of ? mfx_ensure_private_tex(&fg_late_displays, &fg_late_w, &fg_late_h, &fg_late_fmt, &fg_late_usage,
                            plane_of.width, plane_of.height, plane_of.pixelFormat, MTLTextureUsageShaderRead, fg_retain) : nil;
                        const BOOL marks = displays && marks_ready(); // its memory is resident with the rest below
                        int fg_slot = (int)(mtl4_pres_idx++ & (MTL4_PRES_RING - 1));
                        int ip_slot = (int)(mtl4_pres_idx++ & (MTL4_PRES_RING - 1));
                        int slots_ok = 0;
                        if (cur_c && out_c && mtl4_wait_sem(mtl4_pres_sem[fg_slot], "present_fg")) {
                            if (mtl4_wait_sem(mtl4_pres_sem[ip_slot], "present_fg_disp")) {
                                slots_ok = 1;
                            } else {
                                dispatch_semaphore_signal(mtl4_pres_sem[fg_slot]);
                            }
                        }
                        if (slots_ok) {
                            // Written below: the made picture and the older of the title's two, which the display read last for the made
                            // picture before this one. The title's own picture after that is only read here. With fg-late.h the title's
                            // displays and the marks are written as well, so all of the frame before has to be drawn.
                            const u64 drawn = late ? mtl4_disp_done_val : mtl4_disp_made_val ?: mtl4_disp_done_val;
                            if (drawn > 0) [q4 waitForEvent:mtl4_drawn_ev value:drawn];
                            os_unfair_lock_lock(&residency_lock);
                            drain_pending_residency();
                            if (residency_dirty) { pace_residency(residency); if (keep_ms() || detach_on()) keep_resident(); residency_dirty = 0; }
                            os_unfair_lock_unlock(&residency_lock);

                            int clean = fg_clean();
                            float dt = (clean && fg_snap_dt > 0.0f && isfinite(fg_snap_dt)) ? fg_snap_dt : (float)elapsed_s;
                            if (dt < 0.004f) dt = 0.004f;
                            if (dt > 0.25f) dt = 0.25f;
                            double half_dt = fg_ema_dt * 0.35;
                            if (half_dt < 0.004) half_dt = 0.004;
                            if (half_dt > 0.014) half_dt = 0.014;

                            float mv_sx = fg_mv_scale_custom ? fg_mv_sx : fg_snap_mv_sx;
                            float mv_sy = fg_mv_scale_custom ? fg_mv_sy : fg_snap_mv_sy;
                            float near_p = (clean && isfinite(fg_snap_near) && fg_snap_near > 0.0f) ? fg_snap_near : 0.1f;
                            float far_p = (clean && isfinite(fg_snap_far) && fg_snap_far > near_p) ? fg_snap_far : 1000.0f;
                            float fov_d = (clean && isfinite(fg_snap_fov) && fg_snap_fov > 0.0f && fg_snap_fov < 180.0f) ? fg_snap_fov : 60.0f;

                            id<MTL4CommandAllocator> fgalloc = (id<MTL4CommandAllocator>)mtl4_pres_alloc[fg_slot];
                            id<MTL4CommandBuffer> cb_fg4 = (id<MTL4CommandBuffer>)mtl4_pres_cb[fg_slot];
                            [fgalloc reset];
                            [cb_fg4 beginCommandBufferWithAllocator:fgalloc];
                            if (residency && detach_on() && name_residency()) [cb_fg4 useResidencySet:residency];

                            id fg_gth = mtl4_gt_acquire(1500);
                            struct gt_rec fg_gtr[2];
                            int fg_gtn = 0;

                            if (!split) {
                                id<MTL4ComputeCommandEncoder> bce = [cb_fg4 computeCommandEncoder];
                                [bce waitForFence:mtl4_fence beforeEncoderStages:MTLStageBlit];
                                if (mtl4_rfence_armed) [bce waitForFence:mtl4_rfence beforeEncoderStages:MTLStageBlit];
                                if (mtl4_need_queue_bar || atomic_exchange(&mtl4_post_fault_bar, 0)) {
                                    [bce barrierAfterQueueStages:MTLStageAll beforeStages:MTLStageBlit
                                               visibilityOptions:MTL4VisibilityOptionDevice | MTL4VisibilityOptionResourceAlias];
                                    mtl4_need_queue_bar = 0;
                                }
                                [bce copyFromTexture:src sourceSlice:0 sourceLevel:0
                                        sourceOrigin:MTLOriginMake(0, 0, 0) sourceSize:MTLSizeMake(out_w, out_h, 1)
                                           toTexture:cur_c destinationSlice:0 destinationLevel:0
                                   destinationOrigin:MTLOriginMake(0, 0, 0)];
                                [bce updateFence:mtl4_fence afterEncoderStages:MTLStageBlit];
                                [bce endEncoding];
                                mtl4_rfence_armed = 0;
                            }

                            BOOL reset_fg = fg_need_reset || fg_snap_reset;
                            BOOL risky = project && (reset_fg || atomic_load(&fg_motion_hold));
                            if (project) {
                                static int last_risk = -1;
                                static unsigned notices;
                                if (risky != last_risk && notices < 24) {
                                    fprintf(stderr, "winmac_metal: motion guard frame=%llu %s\n", frame_id,
                                            risky ? "MetalFX (motion or reset)" : "projection eligible");
                                    ++notices;
                                }
                                last_risk = risky;
                            }
                            id<MTLTexture> prev_c = fg_prev_color;
                            id<MTLBuffer> fgubuf = mtl4_pres_ubuf[fg_slot];
                            size_t fguused = 0;
                            if (fg_gth) {
                                [cb_fg4 writeTimestampIntoHeap:(id<MTL4CounterHeap>)fg_gth atIndex:0];
                                memset(&fg_gtr[0], 0, sizeof(fg_gtr[0]));
                                fg_gtr[0].kind = 0; fg_gtr[0].calls = 1;
                                fg_gtr[0].pipe = GT_MFX_FG; fg_gtr[0].pipes = 1; fg_gtr[0].last_pipe = GT_MFX_FG;
                            }
                            BOOL projected = project && !risky && fg_project_encode_mtl4(
                                cb_fg4, (id<MTL4ArgumentTable>)mtl4_at_pres_c, fgubuf, &fguused,
                                cur_c, prev_c, src, out_c, fg_depth_r32f, fg_motion_snap,
                                mv_sx, mv_sy, fov_d, fg_snap_depth_rev != 0, reset_fg, fg_retain);
                            int made = 1; // 0: there is no picture to show between the two
#if WINMAC_HAVE_REDSTONE
                            if (redstone) {
                                fg_project_ready = NO;
                                // Where the title's sample of a pixel lay: against the jitter it gives its upscaler (as wire-overlay.h looks it up).
                                const BOOL shown_late = late && between;
                                const struct redstone_picture between = {
                                    .now = cur_c, .before = prev_c, .out = out_c, .depth = fg_depth_r32f, .motion = fg_motion_snap,
                                    .w = (uint32_t)in_w, .h = (uint32_t)in_h, .mv_sx = mv_sx, .mv_sy = mv_sy,
                                    .jitter_x = -fg_snap_jx, .jitter_y = -fg_snap_jy,
                                    .near_plane = near_p, .far_plane = far_p, .fov = fov_d,
                                    .reversed = fg_snap_depth_rev, .reset = reset_fg || !fg_was_redstone,
                                    .late = shown_late,
                                };
                                id keep = nil;
                                char why[300] = "";
                                made = redstone_make(cb_fg4, &between, ^(id<MTL4ComputeCommandEncoder> e) {
                                    [e waitForFence:mtl4_fence beforeEncoderStages:MTLStageDispatch];
                                    if (mtl4_rfence_armed) [e waitForFence:mtl4_rfence beforeEncoderStages:MTLStageDispatch];
                                    if (mtl4_need_queue_bar)
                                        [e barrierAfterQueueStages:MTLStageAll beforeStages:MTLStageDispatch visibilityOptions:MTL4VisibilityOptionDevice];
                                }, mtl4_fence, &keep, why, sizeof why);
                                if (keep) [fg_retain addObject:keep];
                                fg_was_redstone = made >= 0;
                                if (made >= 0) {
                                    fg_redstone_refusals = 0;
                                    mtl4_need_queue_bar = 1;
                                    mtl4_rfence_armed = 0;
                                    mtl4_last_was_render = 0;
                                } else if (++fg_redstone_refusals >= 8) {
                                    fg_redstone_not(why);
                                }
                                if (made == 2) disp_begun = keep;
                                if (made > 0 && shown_late && redstone_between_ready(keep)) disp_row = keep;
                                made = made > 0;
                            } else
#endif
                            if (!projected) {
                                fg_project_ready = NO;
                                fg4.colorTexture = cur_c;
                                fg4.prevColorTexture = prev_c;
                                fg4.depthTexture = fg_depth_r32f;
                                fg4.motionTexture = fg_motion_snap;
                                fg4.uiTexture = split ? src : nil;
                                fg4.uiTextureComposited = split;
                                fg4.outputTexture = out_c;
                                fg4.motionVectorScaleX = mv_sx;
                                fg4.motionVectorScaleY = mv_sy;
                                fg4.jitterOffsetX = 0.0f;
                                fg4.jitterOffsetY = 0.0f;
                                fg4.deltaTime = dt;
                                fg4.nearPlane = near_p;
                                fg4.farPlane = far_p;
                                fg4.fieldOfView = fov_d;
                                fg4.aspectRatio = (float)out_w / (float)out_h;
                                fg4.shouldResetHistory = reset_fg || fg_was_projected || fg_was_redstone;
                                fg_was_redstone = NO;
                                fg4.depthReversed = fg_snap_depth_rev ? YES : NO;
                                mtl4_sync_before_fx(cb_fg4);
                                fg4.fence = mtl4_fence;
                                [fg4 encodeToCommandBuffer:cb_fg4];
                                fg4.colorTexture = nil; fg4.prevColorTexture = nil;
                                fg4.depthTexture = nil; fg4.motionTexture = nil;
                                fg4.uiTexture = nil; fg4.outputTexture = nil;
                                mtl4_need_queue_bar = 1;
                                mtl4_rfence_armed = 0;
                                mtl4_last_was_render = 0;
                            } else if (!fg_was_projected) {
                                static dispatch_once_t m4_proj_notice;
                                dispatch_once(&m4_proj_notice, ^{
                                    fprintf(stderr, "winmac_metal: projected interpolation active (mtl4, %lux%lu to %lux%lu)\n",
                                            (unsigned long)in_w, (unsigned long)in_h,
                                            (unsigned long)out_w, (unsigned long)out_h);
                                });
                            }
                            if (fg_gth) {
                                [cb_fg4 writeTimestampIntoHeap:(id<MTL4CounterHeap>)fg_gth atIndex:1];
                                fg_gtn = 1;
                            }
                            fg_was_projected = projected;
                            fg_need_reset = 0;

                            // The displays: the title writes into its plane again two frames on, and the display queue may still be a picture behind.
                            // The last copy is read by then: this queue has waited for the title's last picture above.
                            if (displays) {
                                void (^waits)(id<MTL4ComputeCommandEncoder>, MTLStages) = ^(id<MTL4ComputeCommandEncoder> e, MTLStages stage) {
                                    [e waitForFence:mtl4_fence beforeEncoderStages:stage];
                                    if (mtl4_rfence_armed) [e waitForFence:mtl4_rfence beforeEncoderStages:stage];
                                    if (mtl4_need_queue_bar)
                                        [e barrierAfterQueueStages:MTLStageAll beforeStages:stage visibilityOptions:MTL4VisibilityOptionDevice | MTL4VisibilityOptionResourceAlias];
                                };
                                id<MTL4ComputeCommandEncoder> oce = [cb_fg4 computeCommandEncoder];
                                waits(oce, MTLStageBlit);
                                [oce copyFromTexture:plane_of sourceSlice:0 sourceLevel:0 sourceOrigin:MTLOriginMake(0, 0, 0)
                                          sourceSize:MTLSizeMake(plane_of.width, plane_of.height, 1)
                                           toTexture:displays destinationSlice:0 destinationLevel:0 destinationOrigin:MTLOriginMake(0, 0, 0)];
                                [oce updateFence:mtl4_fence afterEncoderStages:MTLStageBlit];
                                [oce endEncoding];
                                disp_marks = made && marks && marks_find(cb_fg4, displays, fg_motion_snap, mv_sx, mv_sy, in_w, in_h, frame_id, reset_fg, fgubuf, &fguused, fg_retain,
                                                                ^(id<MTL4ComputeCommandEncoder> e) { waits(e, MTLStageDispatch); }, mtl4_fence);
                                [fg_retain addObject:plane_of];
                                [fg_retain addObject:displays];
                                disp_displays = displays;
                            }

                            [cb_fg4 endCommandBuffer];
                            if (fg4) [fg_retain addObject:fg4];
                            [fg_retain addObject:cur_c];
                            [fg_retain addObject:out_c];
                            if (prev_c) [fg_retain addObject:prev_c];
                            if (src) [fg_retain addObject:src];

                            u64 pace_id = before_fg ? frame_id : 0;
                            int pace_projected = projected ? 1 : 0;
                            dispatch_semaphore_t fgsem = mtl4_pres_sem[fg_slot];
                            struct gt_rec *fg_gtr_copy = NULL;
                            if (fg_gth && fg_gtn > 0) {
                                fg_gtr_copy = malloc(sizeof(fg_gtr[0]));
                                if (fg_gtr_copy) memcpy(fg_gtr_copy, &fg_gtr[0], sizeof(fg_gtr[0]));
                            }
                            uint32_t fg_qgen = atomic_load_explicit(&mtl4_queue_gen, memory_order_relaxed);
                            double fgopts_at = ct_on() ? tl_now() : 0;
                            MTL4CommitOptions *fgopts = [MTL4CommitOptions new];
                            [fgopts addFeedbackHandler:^(id<MTL4CommitFeedback> fb) {
                                al_pair_over(frame_id, 1, fb.GPUStartTime, fb.GPUEndTime, !fb.error);
                                if (fgopts_at > 0 && !fb.error && fb.GPUStartTime > 0 && fb.GPUEndTime > fb.GPUStartTime)
                                    gap_count(fgopts_at, fb.GPUStartTime, fb.GPUEndTime);
                                (void)fg_retain;
                                if (fb.error) {
                                    if (error_word) atomic_fetch_add(error_word, 1);
                                    mtl4_note_fault_gen("present_fg", frame_id, fg_qgen, fb.error);
                                } else if (gpu_word && fb.GPUEndTime > fb.GPUStartTime && (fb.GPUEndTime - fb.GPUStartTime) < 60.0) {
                                    u64 cb_ns = (u64)((fb.GPUEndTime - fb.GPUStartTime) * 1e9);
                                    if (pace_id) fprintf(stderr, "pace32 interp frame=%llu projected=%d gpu_ns=%llu\n", pace_id, pace_projected, cb_ns);
                                    atomic_fetch_add(gpu_word, cb_ns);
                                }
                                if (fg_gth) mtl4_gt_account_and_release(fg_gth, fg_gtr_copy, fg_gtr_copy ? fg_gtn : 0);
                                free(fg_gtr_copy);
                                dispatch_semaphore_signal(fgsem);
                            }];
                            al_sends(frame_id);
                            [q4 commit:&cb_fg4 count:1 options:fgopts];
                            mtl4_last_on_m3 = 0;

                            u64 fg_seq = ++fg_interp_count;
                            if (fg_seq == 1) {
                                fprintf(stderr, "winmac_metal: %s 4 Frame Generation active (world=%lux%lu fmt=%lu, mv/depth=%lux%lu, ui_split=%d, drawable=%lux%lu)\n",
                                        redstone ? "AMD Redstone, Metal" : projected ? "Projected" : "MetalFX",
                                        (unsigned long)out_w, (unsigned long)out_h, (unsigned long)src.pixelFormat,
                                        (unsigned long)in_w, (unsigned long)in_h, (int)split,
                                        (unsigned long)glass.width, (unsigned long)glass.height);
                            }
                            if (split && !projected) {
                                static dispatch_once_t m4_ui_split_once;
                                dispatch_once(&m4_ui_split_once, ^{
                                    fprintf(stderr, "winmac_metal: FG single-plane UI split active (mtl4, %lux%lu fmt=%lu)\n",
                                            (unsigned long)out_w, (unsigned long)out_h, (unsigned long)src.pixelFormat);
                                });
                            }

                            fg_disp_ready = 1;
                            disp_ip_slot = ip_slot;
                            disp_cur_c = cur_c;
                            disp_out_c = out_c;
                            disp_prev_c = prev_c;
                            disp_depth_tex = fg_depth_r32f;
                            disp_motion_tex = fg_motion_snap;
                            disp_reset_fg = reset_fg;
                            disp_risky = risky;
                            disp_projected = projected;
                            disp_redstone = redstone;
                            // A history that begins: the slot is given back below, the title's picture is shown alone.
                            if (!made) { drawable_interp = nil; between = NO; }
                            disp_mv_sx = mv_sx;
                            disp_mv_sy = mv_sy;
                            disp_depth_rev = fg_snap_depth_rev;
                            disp_half_dt = half_dt;
                            disp_bail_hold = bail_hold;

                            present_src = split ? src : cur_c;
                            id<MTLTexture> tmp_t = fg_prev_color; fg_prev_color = fg_curr_color; fg_curr_color = tmp_t;
                            u64 tmp_u;
                            tmp_u = fg_prev_w; fg_prev_w = fg_curr_w; fg_curr_w = tmp_u;
                            tmp_u = fg_prev_h; fg_prev_h = fg_curr_h; fg_curr_h = tmp_u;
                            tmp_u = fg_prev_fmt; fg_prev_fmt = fg_curr_fmt; fg_curr_fmt = tmp_u;
                            tmp_u = fg_prev_usage; fg_prev_usage = fg_curr_usage; fg_curr_usage = tmp_u;
                            fg_paced_real = bail_hold || !made ? 0 : 1;
                            fg_pace_dt = bail_hold || !made ? 0.0 : half_dt;
                        } else {
                            drawable_interp = nil; between = NO;
                        }
                    }
                }
            } else {
                drawable_interp = nil; between = NO;
            }
        } else {
            atomic_store_explicit(&fg_prev_ready, 0, memory_order_release);
            fg_need_reset = 1;
            drawable_interp = nil; between = NO;
        }
    }
    if (fg_project_enabled && !fg_seeded_this_frame && !fg_paced_real && !disp_redstone) {
        fg_drop_projection();
        atomic_store_explicit(&fg_prev_ready, 0, memory_order_release);
        fg_need_reset = 1;
    }

    if (__builtin_expect(fg_seeded_this_frame && fg_seed_dst != nil && present_src != nil, 0)) {
        int seed_slot = (int)(mtl4_pres_idx++ & (MTL4_PRES_RING - 1));
        if (mtl4_wait_sem(mtl4_pres_sem[seed_slot], "present_fg_seed")) {
            if (mtl4_disp_done_val > 0) {
                [q4 waitForEvent:mtl4_drawn_ev value:mtl4_disp_done_val];
                mtl4_disp_done_val = mtl4_disp_made_val = 0;
            }
            os_unfair_lock_lock(&residency_lock);
            drain_pending_residency();
            if (residency_dirty) { pace_residency(residency); if (keep_ms() || detach_on()) keep_resident(); residency_dirty = 0; }
            os_unfair_lock_unlock(&residency_lock);

            id<MTLTexture> seed_src = split ? fg_curr_color : present_src;
            id<MTL4CommandAllocator> salloc = (id<MTL4CommandAllocator>)mtl4_pres_alloc[seed_slot];
            id<MTL4CommandBuffer> cb_seed4 = (id<MTL4CommandBuffer>)mtl4_pres_cb[seed_slot];
            [salloc reset];
            [cb_seed4 beginCommandBufferWithAllocator:salloc];
            if (residency && detach_on() && name_residency()) [cb_seed4 useResidencySet:residency];

            id<MTL4ComputeCommandEncoder> sce = [cb_seed4 computeCommandEncoder];
            [sce waitForFence:mtl4_fence beforeEncoderStages:MTLStageBlit];
            if (mtl4_rfence_armed) [sce waitForFence:mtl4_rfence beforeEncoderStages:MTLStageBlit];
            if (mtl4_need_queue_bar || atomic_exchange(&mtl4_post_fault_bar, 0)) {
                [sce barrierAfterQueueStages:MTLStageAll beforeStages:MTLStageBlit
                           visibilityOptions:MTL4VisibilityOptionDevice | MTL4VisibilityOptionResourceAlias];
                mtl4_need_queue_bar = 0;
            }
            [sce copyFromTexture:seed_src sourceSlice:0 sourceLevel:0
                    sourceOrigin:MTLOriginMake(0, 0, 0) sourceSize:MTLSizeMake(present_src.width, present_src.height, 1)
                       toTexture:fg_seed_dst destinationSlice:0 destinationLevel:0
               destinationOrigin:MTLOriginMake(0, 0, 0)];
            [sce updateFence:mtl4_fence afterEncoderStages:MTLStageBlit];
            [sce endEncoding];
            mtl4_rfence_armed = 0;
            mtl4_last_was_render = 0;

            [cb_seed4 endCommandBuffer];
            NSMutableArray *seed_retain = [NSMutableArray new];
            if (seed_src) [seed_retain addObject:seed_src];
            [seed_retain addObject:fg_seed_dst];
            dispatch_semaphore_t ssem = mtl4_pres_sem[seed_slot];
            uint32_t seed_qgen = atomic_load_explicit(&mtl4_queue_gen, memory_order_relaxed);
            double sopts_at = ct_on() ? tl_now() : 0;
            MTL4CommitOptions *sopts = [MTL4CommitOptions new];
            [sopts addFeedbackHandler:^(id<MTL4CommitFeedback> fb) {
                if (sopts_at > 0 && !fb.error && fb.GPUStartTime > 0 && fb.GPUEndTime > fb.GPUStartTime)
                    gap_count(sopts_at, fb.GPUStartTime, fb.GPUEndTime);
                (void)seed_retain;
                al_pair_over(frame_id, 0, fb.GPUStartTime, fb.GPUEndTime, !fb.error);
                if (fb.error) {
                    if (error_word) atomic_fetch_add(error_word, 1);
                    mtl4_note_fault_gen("present_fg_seed", frame_id, seed_qgen, fb.error);
                }
                dispatch_semaphore_signal(ssem);
            }];
            al_sends(frame_id);
            [q4 commit:&cb_seed4 count:1 options:sopts];
            mtl4_last_on_m3 = 0;
        }
    }

    // Stage 2: cross-queue handoff from q4 (render + FG compute) to dq4 (display queue).
    u64 handoff_val = ++mtl4_xval;
    [q4 signalEvent:mtl4_xev value:handoff_val];
    al_closes(frame_id);
    if (!held) [dq4 waitForEvent:mtl4_xev value:handoff_val];

    if (late) {
        WinMacLate *real = [WinMacLate new], *made = nil;
        if (fg_disp_ready && !between) dispatch_semaphore_signal(mtl4_pres_sem[disp_ip_slot]);
        const BOOL shows = fg_disp_ready && between;
        id<MTLTexture> ov = pipeline && a->overlay ? disp_displays ?: OBJ(a->overlay) : nil;
        if (shows) {
            made = [WinMacLate new];
            made->slot = disp_ip_slot; made->frame = frame_id; made->made = YES; made->fit = fit; made->filter = filter;
            made->picture = disp_out_c; made->before = disp_prev_c; made->now = disp_cur_c; made->overlay = ov; made->pipeline = pipeline;
            made->guard = fg_guard_pipeline && !disp_reset_fg && !split && !disp_redstone;
            made->edge = made->guard && fg_edge_pipeline && disp_risky && !disp_projected && disp_depth_tex && disp_motion_tex;
            if (made->edge) {
                made->depth = disp_depth_tex; made->motion = disp_motion_tex;
                made->edge_params[0] = disp_mv_sx; made->edge_params[1] = disp_mv_sy; made->edge_params[2] = disp_depth_rev; made->edge_params[3] = 0;
            }
            made->hud_on = fps_overlay_enabled() && fg_hud_saved;
            made->hud = fg_hud_last;
            made->marks = disp_marks;
            made->begun = disp_begun;
            made->ask = mk.ask;
            made->drawn = ++mtl4_drawn_n;
            made->slots[0] = made->slots[1] = -1;
            // Redstone at 3x and 4x: how many there will be is told when this one is made (fg-late.h). What is not used is given back there.
            if (disp_row && (made->most = fg_most()) > 2) {
                made->row = disp_row;
                for (int i = 0; i < made->most - 2 && made->row; i++) {
                    const int more = (int)(mtl4_pres_idx++ & (MTL4_PRES_RING - 1));
                    ++mtl4_drawn_n;
                    if (mtl4_wait_sem(mtl4_pres_sem[more], "present_fg_more")) made->slots[i] = more;
                    else made->row = nil;
                }
                if (!made->row && made->slots[0] >= 0) { dispatch_semaphore_signal(mtl4_pres_sem[made->slots[0]]); made->slots[0] = -1; }
            }
        }
        const int slot = (int)(mtl4_pres_idx++ & (MTL4_PRES_RING - 1));
        const BOOL whole = pipeline && present_src && mtl4_wait_sem(mtl4_pres_sem[slot], "present_real");
#ifdef WINMAC_HAVE_FSR4
        if (fsr4_requested() && atomic_fetch_add(&fsr4_presents, 1) == 1799 && !atomic_load(&fsr4_encoded))
            fprintf(stderr, "winmac_metal: FSR 4 requested but no neural frame encoded in 1800 presents; check the temporal input path\n");
#endif
        if (whole) {
            real->slot = slot; real->frame = frame_id; real->handed = start; real->fit = fit; real->filter = filter;
            real->picture = present_src; real->overlay = ov; real->pipeline = pipeline;
            real->hud_on = fps_overlay_enabled();
            if (real->hud_on) {
                fill_fps_hud(&real->hud, 1);
                fg_hud_last = real->hud;
                fg_hud_saved = 1;
            }
            real->shown = ++mtl4_xval;
            real->drawn = ++mtl4_drawn_n;
            real->given_up = defer_unresident_take();
            mtl4_disp_done_val = real->drawn;
            fg_late_show(made, real, handoff_val);
            // Read from where the title writes, or from the snapshots the next frame overwrites: not left lying.
            if (!fg_disp_ready || (ov && !disp_displays) || (made && made->edge)) disp_hold_drain();
        } else if (made) {
            dispatch_semaphore_signal(mtl4_pres_sem[disp_ip_slot]);
            for (int i = 0; i < 2; i++) if (made->slots[i] >= 0) dispatch_semaphore_signal(mtl4_pres_sem[made->slots[i]]);
        }
        pthread_mutex_unlock(&submit_lock);
        a->width = glass.width;
        a->height = glass.height;
        a->cpu_ns = now_ns() - start;
        a->ok = 1;
        return YES;
    }

    // Stage 3a: interpolated frame drawable blit on dedicated display queue dq4.
    if (fg_disp_ready && drawable_interp) {
        id<MTL4CommandAllocator> ialloc = (id<MTL4CommandAllocator>)mtl4_pres_alloc[disp_ip_slot];
        id<MTL4CommandBuffer> cb_i4 = (id<MTL4CommandBuffer>)mtl4_pres_cb[disp_ip_slot];
        id<MTLBuffer> iubuf = mtl4_pres_ubuf[disp_ip_slot];
        size_t iuused = 0;
        NSMutableArray *disp_i_retain = [NSMutableArray new];
        if (disp_out_c) [disp_i_retain addObject:disp_out_c];
        if (disp_cur_c) [disp_i_retain addObject:disp_cur_c];
        if (disp_prev_c) [disp_i_retain addObject:disp_prev_c];

        [ialloc reset];
        [cb_i4 beginCommandBufferWithAllocator:ialloc];
        if (residency && detach_on() && name_residency()) [cb_i4 useResidencySet:residency];
        if (held) {
            NSMutableArray<id<MTLTexture>> *reads = [NSMutableArray arrayWithObjects:disp_out_c, disp_cur_c, disp_prev_c, nil];
            if (disp_depth_tex) [reads addObject:disp_depth_tex];
            if (disp_motion_tex) [reads addObject:disp_motion_tex];
            if (a->overlay && overlay_pipeline) [reads addObject:OBJ(a->overlay)];
            if (!disp_hold_keep(cb_i4, disp_ip_slot, reads)) {
                disp_hold_drain();
                [dq4 waitForEvent:mtl4_xev value:handoff_val];
                held = NO;
            }
        }

        id<MTLTexture> itarget = drawable_interp.texture;
        MTLViewport iviewport = picture_viewport(itarget.width, itarget.height, fit);
        id<MTLTexture> iscaled = (filter == 2)
            ? mtl4_fx4_prepare(disp_out_c, itarget.pixelFormat, (NSUInteger)iviewport.width, (NSUInteger)iviewport.height, &disp_i_retain)
            : nil;
        if (iscaled) {
            os_unfair_lock_lock(&residency_lock);
            drain_pending_residency();
            if (residency_dirty) { pace_residency(residency); if (keep_ms() || detach_on()) keep_resident(); residency_dirty = 0; }
            os_unfair_lock_unlock(&residency_lock);
            id<MTL4ComputeCommandEncoder> sbc = [cb_i4 computeCommandEncoder];
            if (mtl4_disp_fence_armed) [sbc waitForFence:mtl4_disp_fence beforeEncoderStages:MTLStageBlit];
            [sbc copyFromTexture:disp_out_c toTexture:fx4_in];
            [sbc updateFence:mtl4_disp_fence afterEncoderStages:MTLStageBlit];
            [sbc endEncoding];
            id<MTL4FXSpatialScaler> ss4 = (id<MTL4FXSpatialScaler>)fx4_scaler;
            ss4.colorTexture = fx4_in;
            ss4.outputTexture = fx4_out;
            ss4.inputContentWidth = fx4_iw;
            ss4.inputContentHeight = fx4_ih;
            ss4.fence = mtl4_disp_fence;
            [ss4 encodeToCommandBuffer:cb_i4];
            ss4.colorTexture = nil; ss4.outputTexture = nil;
        }

        MTL4RenderPassDescriptor *ipass = [MTL4RenderPassDescriptor new];
        ipass.colorAttachments[0].texture = itarget;
        ipass.colorAttachments[0].storeAction = MTLStoreActionStore;
        ipass.colorAttachments[0].loadAction = fit ? MTLLoadActionClear : MTLLoadActionDontCare;
        if (fit) ipass.colorAttachments[0].clearColor = MTLClearColorMake(0, 0, 0, 1);
        NSMutableArray *disp_i_unres = nil;
        id<MTL4RenderCommandEncoder> ienc = [cb_i4 renderCommandEncoderWithDescriptor:ipass];
        if (fit) {
            [ienc setViewport:iviewport];
            [ienc setScissorRect:(MTLScissorRect){ (NSUInteger)iviewport.originX, (NSUInteger)iviewport.originY,
                                                   (NSUInteger)iviewport.width, (NSUInteger)iviewport.height }];
        }
        if (iscaled) {
            [ienc barrierAfterQueueStages:MTLStageAll beforeStages:MTLStageFragment
                        visibilityOptions:MTL4VisibilityOptionDevice];
        }
        [ienc setArgumentTable:at_v atStages:MTLRenderStageVertex];
        [ienc setArgumentTable:at_f atStages:MTLRenderStageFragment];
        // The guard is for MetalFX: it takes a made pixel back where it differs from both pictures, and Redstone's are right there
        // more often than their mean is (tools/metal/fg-lab: 27.0 dB without it, 24.9 with it).
        if (fg_guard_pipeline && !disp_reset_fg && !split && !disp_redstone) {
            BOOL edge = fg_edge_pipeline && disp_risky && !disp_projected && disp_depth_tex && disp_motion_tex;
            uint32_t linear = filter != 0; // nearest only where the title's own picture is: every other one would be rougher than the next
            [ienc setRenderPipelineState:edge ? fg_edge_pipeline : fg_guard_pipeline];
            if (edge) {
                float params[4] = { disp_mv_sx, disp_mv_sy, (float)disp_depth_rev, 0.0f };
                [at_f setTexture:disp_motion_tex.gpuResourceID atIndex:3];
                [at_f setTexture:disp_depth_tex.gpuResourceID atIndex:4];
                [at_f setAddress:mtl4_pres_push(iubuf, &iuused, params, sizeof(params), disp_i_retain, &disp_i_unres) atIndex:1];
                [disp_i_retain addObject:disp_depth_tex];
                [disp_i_retain addObject:disp_motion_tex];
                static dispatch_once_t m4_edge_notice;
                dispatch_once(&m4_edge_notice, ^{
                    fprintf(stderr, "winmac_metal: FG motion edge guard active (mtl4)\n");
                });
            }
            [at_f setTexture:disp_prev_c.gpuResourceID atIndex:1];
            [at_f setTexture:disp_cur_c.gpuResourceID atIndex:2];
            [at_f setAddress:mtl4_pres_push(iubuf, &iuused, &linear, sizeof(linear), disp_i_retain, &disp_i_unres) atIndex:0];
        } else {
            [ienc setRenderPipelineState:present_filter_pipeline(filter, iscaled != nil, pipeline)];
        }
        [at_f setTexture:(iscaled ?: disp_out_c).gpuResourceID atIndex:0];
        [ienc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
        if (a->overlay && overlay_pipeline) {
            id<MTLTexture> ov = OBJ(a->overlay);
            if (ov) [disp_i_retain addObject:ov];
            [ienc setRenderPipelineState:overlay_for(filter)];
            [at_f setTexture:ov.gpuResourceID atIndex:0];
            [ienc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
        }
        if (fps_overlay_enabled() && fps_hud_pipeline && fg_hud_saved) {
            fit_fps_hud(&fg_hud_last, itarget.width, itarget.height, iviewport.width, iviewport.height);
            uint64_t ha = mtl4_pres_push(iubuf, &iuused, &fg_hud_last, sizeof(fg_hud_last), disp_i_retain, &disp_i_unres);
            if (ha) {
                [ienc setRenderPipelineState:fps_hud_pipeline];
                [at_v setAddress:ha atIndex:0];
                [at_f setAddress:ha atIndex:0];
                [ienc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:6];
            }
        }
        mtl4_draw_panels(ienc, at_v, at_f, iubuf, &iuused, iviewport, disp_i_retain, &disp_i_unres);
        if (iscaled) {
            [ienc updateFence:mtl4_disp_fence afterEncoderStages:MTLStageFragment];
            mtl4_disp_fence_armed = 1;
        }
        [ienc endEncoding];
        [cb_i4 endCommandBuffer];

        dispatch_semaphore_t isem = mtl4_pres_sem[disp_ip_slot];
        uint32_t idisp_gen = atomic_load_explicit(&mtl4_disp_gen, memory_order_relaxed);
        MTL4CommitOptions *iopts = [MTL4CommitOptions new];
        u64 interp_commit_ns = now_ns();
        [iopts addFeedbackHandler:^(id<MTL4CommitFeedback> fb) {
            (void)disp_i_retain;
            mtl4_slow_note("present of a made frame", interp_commit_ns, 0, 0, fb.GPUStartTime, fb.GPUEndTime);
            if (disp_i_unres) { for (id<MTLAllocation> al in disp_i_unres) unresident(al); }
            if (fb.error) {
                if (error_word) atomic_fetch_add(error_word, 1);
                mtl4_note_fault_gen("present_fg_disp", frame_id, idisp_gen, fb.error);
            }
            dispatch_semaphore_signal(isem);
        }];
        // Handed over when they are made, the two are on two refreshes in a row by themselves, as even as with a minimum time between them.
        if (!disp_bail_hold && !held && spacing_enabled()) {
            int was_slow = spacing_slow;
            spacing_slow = spacing_active(was_slow && !disp_reset_fg, fg_ema_dt);
            if (spacing_slow) {
                disp_half_dt = spacing_pair(drawable_interp, drawable, frame_id, fg_ema_dt, disp_reset_fg || !was_slow);
                fg_pace_dt = disp_half_dt;
            }
        }
        if (before_fg) pace_display(drawable_interp, frame_id, 1);
        id<CAMetalDrawable> made_drawable = drawable_interp;
        const u64 made_drawn = ++mtl4_drawn_n;
        mtl4_disp_made_val = made_drawn;
        id<MTLSharedEvent> between_ev = mtl4_drawn_ev;
        void (^show_between)(void) = ^{
            id<MTL4CommandBuffer> cb = cb_i4;
            [dq4 waitForDrawable:made_drawable];
            [dq4 commit:&cb count:1 options:iopts];
            [dq4 signalDrawable:made_drawable];
            [dq4 signalEvent:between_ev value:made_drawn];
            [made_drawable present];
        };
        fg_log_picture(made_drawable, YES, 0);
        al_watch(made_drawable, frame_id, 0);
        if (held) disp_hold_commit(mtl4_xev, handoff_val, show_between);
        else show_between();
        fg_note_shown();
        drawable_interp = nil; between = NO;
    } else if (fg_disp_ready) {
        dispatch_semaphore_signal(mtl4_pres_sem[disp_ip_slot]);
    }

    // Stage 3b: real frame drawable blit on dedicated display queue dq4.
    int rp_slot = (int)(mtl4_pres_idx++ & (MTL4_PRES_RING - 1));
    if (!mtl4_wait_sem(mtl4_pres_sem[rp_slot], "present_real")) {
        pthread_mutex_unlock(&submit_lock);
        a->width = target.width; a->height = target.height;
        a->cpu_ns = now_ns() - start; a->ok = 1;
        return YES;
    }
    id<MTL4CommandAllocator> ralloc = (id<MTL4CommandAllocator>)mtl4_pres_alloc[rp_slot];
    id<MTL4CommandBuffer> cb_r4 = (id<MTL4CommandBuffer>)mtl4_pres_cb[rp_slot];
    id<MTLBuffer> rubuf = mtl4_pres_ubuf[rp_slot];
    size_t ruused = 0;
    NSMutableArray *real_retain = [NSMutableArray new];
    if (present_src) [real_retain addObject:present_src];
    [ralloc reset];
    [cb_r4 beginCommandBufferWithAllocator:ralloc];
    if (residency && detach_on() && name_residency()) [cb_r4 useResidencySet:residency];
    NSMutableArray<id<MTLTexture>> *real_reads = [NSMutableArray new];
    if (present_src) [real_reads addObject:present_src];
    if (pipeline && a->overlay) [real_reads addObject:OBJ(a->overlay)];
    if (held && !disp_hold_keep(cb_r4, rp_slot, real_reads)) {
        disp_hold_drain();
        [dq4 waitForEvent:mtl4_xev value:handoff_val];
        held = NO;
    }

#ifdef WINMAC_HAVE_FSR4
    if (fsr4_requested() && atomic_fetch_add(&fsr4_presents, 1) == 1799 && !atomic_load(&fsr4_encoded))
        fprintf(stderr, "winmac_metal: FSR 4 requested but no neural frame encoded in 1800 presents; check the temporal input path\n");
#endif

    id<MTLTexture> plane = pipeline ? present_src : nil;
    id<MTLTexture> scaled = (filter == 2 && plane)
        ? mtl4_fx4_prepare(plane, target.pixelFormat, (NSUInteger)viewport.width, (NSUInteger)viewport.height, &real_retain)
        : nil;
    if (scaled) {
        os_unfair_lock_lock(&residency_lock);
        drain_pending_residency();
        if (residency_dirty) { pace_residency(residency); if (keep_ms() || detach_on()) keep_resident(); residency_dirty = 0; }
        os_unfair_lock_unlock(&residency_lock);
        id<MTL4ComputeCommandEncoder> fbc = [cb_r4 computeCommandEncoder];
        if (mtl4_disp_fence_armed) [fbc waitForFence:mtl4_disp_fence beforeEncoderStages:MTLStageBlit];
        [fbc copyFromTexture:plane toTexture:fx4_in];
        [fbc updateFence:mtl4_disp_fence afterEncoderStages:MTLStageBlit];
        [fbc endEncoding];
        id<MTL4FXSpatialScaler> ss4 = (id<MTL4FXSpatialScaler>)fx4_scaler;
        ss4.colorTexture = fx4_in;
        ss4.outputTexture = fx4_out;
        ss4.inputContentWidth = fx4_iw;
        ss4.inputContentHeight = fx4_ih;
        ss4.fence = mtl4_disp_fence;
        [ss4 encodeToCommandBuffer:cb_r4];
        ss4.colorTexture = nil; ss4.outputTexture = nil;
    }

    MTL4RenderPassDescriptor *rpass = [MTL4RenderPassDescriptor new];
    rpass.colorAttachments[0].texture = target;
    rpass.colorAttachments[0].storeAction = MTLStoreActionStore;
    if (fit) {
        rpass.colorAttachments[0].loadAction = MTLLoadActionClear;
        rpass.colorAttachments[0].clearColor = MTLClearColorMake(0, 0, 0, 1);
    } else if (pipeline) {
        rpass.colorAttachments[0].loadAction = MTLLoadActionDontCare;
    } else {
        double f = (double)(frame_id % 240) / 240.0;
        rpass.colorAttachments[0].loadAction = MTLLoadActionClear;
        rpass.colorAttachments[0].clearColor = MTLClearColorMake(0.1 + 0.5 * f, 0.25, 0.6 - 0.5 * f, 1.0);
    }

    NSMutableArray *real_unres = nil;
    id<MTL4RenderCommandEncoder> renc = [cb_r4 renderCommandEncoderWithDescriptor:rpass];
    if (fit) {
        [renc setViewport:viewport];
        [renc setScissorRect:(MTLScissorRect){ (NSUInteger)viewport.originX, (NSUInteger)viewport.originY,
                                               (NSUInteger)viewport.width, (NSUInteger)viewport.height }];
    }
    if (scaled) {
        [renc barrierAfterQueueStages:MTLStageAll beforeStages:MTLStageFragment
                    visibilityOptions:MTL4VisibilityOptionDevice];
    }
    [renc setArgumentTable:at_v atStages:MTLRenderStageVertex];
    [renc setArgumentTable:at_f atStages:MTLRenderStageFragment];
    if (pipeline) {
        [renc setRenderPipelineState:present_filter_pipeline(filter, scaled != nil, pipeline)];
        [at_f setTexture:(scaled ?: plane).gpuResourceID atIndex:0];
        [renc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
        if (a->overlay && overlay_pipeline) {
            id<MTLTexture> ov = OBJ(a->overlay);
            if (ov) [real_retain addObject:ov];
            [renc setRenderPipelineState:overlay_for(filter)];
            [at_f setTexture:ov.gpuResourceID atIndex:0];
            [renc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
        }
    }
    if (fps_overlay_enabled() && fps_hud_pipeline) {
        struct fps_hud_uniform hud;
        fill_fps_hud(&hud, mfx_fg_enabled && mfx_fg_ok);
        fit_fps_hud(&hud, target.width, target.height, viewport.width, viewport.height);
        fg_hud_last = hud;
        fg_hud_saved = 1;
        uint64_t ha = mtl4_pres_push(rubuf, &ruused, &hud, sizeof(hud), real_retain, &real_unres);
        if (ha) {
            [renc setRenderPipelineState:fps_hud_pipeline];
            [at_v setAddress:ha atIndex:0];
            [at_f setAddress:ha atIndex:0];
            [renc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:6];
        }
    }
    mtl4_draw_panels(renc, at_v, at_f, rubuf, &ruused, viewport, real_retain, &real_unres);
    if (scaled) {
        [renc updateFence:mtl4_disp_fence afterEncoderStages:MTLStageFragment];
        mtl4_disp_fence_armed = 1;
    }
    [renc endEncoding];

    os_unfair_lock_lock(&residency_lock);
    drain_pending_residency();
    if (residency_dirty) { pace_residency(residency); if (keep_ms() || detach_on()) keep_resident(); residency_dirty = 0; }
    os_unfair_lock_unlock(&residency_lock);

    [cb_r4 endCommandBuffer];
    dispatch_semaphore_t rsem = mtl4_pres_sem[rp_slot];
    uint32_t rdisp_gen = atomic_load_explicit(&mtl4_disp_gen, memory_order_relaxed);
    double ropts_at = ct_on() ? tl_now() : 0;
    NSMutableArray<id<MTLAllocation>> *real_defer_unres = defer_unresident_take();
    MTL4CommitOptions *ropts = [MTL4CommitOptions new];
    u64 real_commit_ns = now_ns();
    [ropts addFeedbackHandler:^(id<MTL4CommitFeedback> fb) {
        if (ropts_at > 0 && !fb.error && fb.GPUStartTime > 0 && fb.GPUEndTime > fb.GPUStartTime)
            gap_count(ropts_at, fb.GPUStartTime, fb.GPUEndTime);
        if (ropts_at > 0 && commit_lines_on() && fb.GPUStartTime - ropts_at > 0.25)
            fprintf(stderr, "winmac_metal: the display queue started a picture %.0f ms after it was handed over\n", (fb.GPUStartTime - ropts_at) * 1e3);
        (void)real_retain;
        mtl4_slow_note("present", real_commit_ns, 0, 0, fb.GPUStartTime, fb.GPUEndTime);
        defer_unresident_drain(real_defer_unres);
        if (real_unres) { for (id<MTLAllocation> al in real_unres) unresident(al); }
        if (fb.error) {
            if (error_word) atomic_fetch_add(error_word, 1);
            mtl4_note_fault_gen("present_real", frame_id, rdisp_gen, fb.error);
        }
        dispatch_semaphore_signal(rsem);
    }];

    if (!fg_paced_real && spacing_slow) {
        spacing_slow = 0;
        os_unfair_lock_lock(&spacing_lock);
        spacing_delay(&spacing, 0, 1);
        os_unfair_lock_unlock(&spacing_lock);
    }
    if (before_fg) pace_display(drawable, frame_id, 0);
    if (mfx_fg_enabled) fg_log_picture(drawable, NO, start);
    al_watch(drawable, frame_id, 1);
    u64 disp_done = ++mtl4_xval;
    id<MTLSharedEvent> xev = mtl4_xev, drawn_ev = mtl4_drawn_ev;
    const u64 real_drawn = mfx_fg_enabled ? ++mtl4_drawn_n : 0;
    void (^show)(void) = ^{
        id<MTL4CommandBuffer> cb = cb_r4;
        [dq4 waitForDrawable:drawable];
        [dq4 commit:&cb count:1 options:ropts];
        [dq4 signalDrawable:drawable];
        [dq4 signalEvent:xev value:disp_done];
        if (real_drawn) [dq4 signalEvent:drawn_ev value:real_drawn];
        // No minimum time where it is held: the made picture and this one are committed one after the other then.
        if (fg_paced_real && !held) [drawable presentAfterMinimumDuration:fg_pace_dt];
        else [drawable present];
    };
    if (held) disp_hold_commit(xev, handoff_val, show);
    else show();
    mtl4_disp_done_val = real_drawn;

    pthread_mutex_unlock(&submit_lock);
    a->width = target.width;
    a->height = target.height;
    a->cpu_ns = now_ns() - start;
    a->ok = 1;
    if (before_fg) pace_frame(a->frame, a->pipes_left, before_real - before_fg, real_ns, 1);
    return YES;
}

static BOOL present_mtl4_body(
    struct present_args *a, id<CAMetalDrawable> drawable, id<CAMetalDrawable> drawable_interp,
    id<MTLTexture> target, BOOL fit, MTLViewport viewport, id<MTLRenderPipelineState> pipeline,
    u64 start, u64 before_fg, u64 before_real, u64 real_ns)
{
    if (@available(macOS 26.0, *)) {
        return present_mtl4_body_impl(a, drawable, drawable_interp, target, fit, viewport,
                                      pipeline, start, before_fg, before_real, real_ns);
    }
    return NO;
}

static BOOL present_late(struct present_args *a, u64 start)
{
    if (!fg_late_on() || !a->texture || replay_request(a->frame)) return NO;
    if (@available(macOS 26.0, *)) {
        static dispatch_once_t once;
        dispatch_once(&once, ^{ fg_late_room = dispatch_semaphore_create(FG_LATE_ROOM); });
        const u64 asked = now_ns();
        id<MTLRenderPipelineState> pipeline = make_present_pipeline();
        if (!pipeline) return NO;
        // At most so many of the title's frames on their way. Longer than this nothing goes on: the frame is shown the old way then.
        if (dispatch_semaphore_wait(fg_late_room, dispatch_time(DISPATCH_TIME_NOW, 4 * NSEC_PER_SEC))) return NO;
        a->waited_ns = now_ns() - asked;
        al_got(a->frame, asked, asked + a->waited_ns);
        pthread_mutex_lock(&submit_lock);
        fg_late_posted = NO;
        const BOOL done = present_mtl4_body_impl(a, nil, nil, nil, picture_fit_enabled(), (MTLViewport){ 0 }, pipeline, start, 0, 0, 0);
        const BOOL posted = fg_late_posted;
        if (!done) pthread_mutex_unlock(&submit_lock);
        if (!posted) dispatch_semaphore_signal(fg_late_room);
        return done;
    }
    return NO;
}

#else

static BOOL present_late(struct present_args *a, u64 start) { (void)a; (void)start; return NO; }
static int marks_tell(char *to, size_t room, u64 pictures) { (void)to; (void)room; (void)pictures; return 0; }

static int mtl4_fx_enabled(void) { return 0; }
static void mtl4_fx_init(void) {}
static void mtl4_fg_project_release(void) {}
static BOOL present_mtl4_body(
    struct present_args *a, id<CAMetalDrawable> drawable, id<CAMetalDrawable> drawable_interp,
    id<MTLTexture> target, BOOL fit, MTLViewport viewport, id<MTLRenderPipelineState> pipeline,
    u64 start, u64 before_fg, u64 before_real, u64 real_ns)
{
    (void)a; (void)drawable; (void)drawable_interp; (void)target; (void)fit; (void)viewport;
    (void)pipeline; (void)start; (void)before_fg; (void)before_real; (void)real_ns;
    return NO;
}

#endif
