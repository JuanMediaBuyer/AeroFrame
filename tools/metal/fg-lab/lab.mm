// SPDX-License-Identifier: GPL-3.0-or-later
// Made pictures against the true ones (run.sh). A street is drawn at the times of the title's pictures and halfway between them; every way to make the
// picture between gets the same colour, depth and motion as in play and is measured against the one that was really there.
#include "painter.h"
#include "redstone.h"
// Squared error and SSIM (8 x 8 windows of luma) for every kind of thing in the picture.
enum { ALL, CARS, OWNS, WALKERS, THINS, MIRRORS, HIDDEN, KINDS };
static const char *const KIND[KINDS] = { "all", "cars", "own car", "people", "thin", "mirrors", "revealed" };
struct Score { double se[KINDS] = {}, ss[KINDS] = {}, bad[KINDS] = {}; double n[KINDS] = {}; };
static std::vector<float> luma(const Pixels &p) { std::vector<float> y(W * H); for (int i = 0; i < W * H; i++) y[i] = .299f * p[4 * i] + .587f * p[4 * i + 1] + .114f * p[4 * i + 2]; return y; }
static void score(Score &s, const Pixels &made, const Pixels &truth, const std::vector<uint8_t> &what)
{
    const auto x = luma(made), y = luma(truth);
    std::vector<uint8_t> thin(W * H, 0);
    for (int r = 1; r < H - 1; r++) for (int c = 1; c < W - 1; c++) if ((what[r * W + c] & 15) == THIN) for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) thin[(r + j) * W + c + i] = 1;
    dispatch_queue_t many = dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0);
    enum { BANDS = 24 };
    std::array<Score, BANDS> part; Score *parts = part.data();
    const float *X = x.data(), *Y = y.data(); const uint8_t *T = thin.data(), *K = what.data(), *M = made.data(), *R = truth.data();
    dispatch_apply(BANDS, many, ^(size_t band) {
        Score &p = parts[band];
        for (int r = std::max(4, int(band * H / BANDS)); r < std::min<int>(H - 4, int((band + 1) * H / BANDS)); r++) for (int c = 4; c < W - 4; c++) {
            const int i = r * W + c;
            float a = 0, b = 0, aa = 0, bb = 0, ab = 0;
            for (int j = -4; j < 4; j++) for (int k = -4; k < 4; k++) { const float u = X[i + j * W + k], v = Y[i + j * W + k]; a += u; b += v; aa += u * u; bb += v * v; ab += u * v; }
            a /= 64; b /= 64; aa = aa / 64 - a * a; bb = bb / 64 - b * b; ab = ab / 64 - a * b;
            const double ssim = (2 * a * b + 6.5025) * (2 * ab + 58.5225) / ((a * a + b * b + 6.5025) * (aa + bb + 58.5225));
            double e = 0;
            for (int k = 0; k < 3; k++) { const double d = double(M[4 * i + k]) - R[4 * i + k]; e += d * d / 3; }
            const int k = K[i] & 15;
            const bool in[KINDS] = { true, k == CAR, k == OWN, k == PEOPLE, T[i] != 0, (K[i] & 16) != 0, (K[i] & 96) != 0 };
            for (int j = 0; j < KINDS; j++) if (in[j]) { p.se[j] += e; p.ss[j] += ssim; p.bad[j] += e > 30 * 30; p.n[j]++; }
        }
    });
    for (const Score &p : part) for (int j = 0; j < KINDS; j++) { s.se[j] += p.se[j]; s.ss[j] += p.ss[j]; s.bad[j] += p.bad[j]; s.n[j] += p.n[j]; }
}
// Where the two ways differ most, three places for each of them: truth, MetalFX, Redstone side by side, twice as large.
static void sheet(const Pixels &truth, const Pixels &one, const Pixels &two, const std::string &to)
{
    enum { CW = 300, CH = 200, ROWS = 6 };
    std::vector<double> d((W / 20) * (H / 20));
    for (int r = 0; r < H / 20 * 20; r++) for (int c = 0; c < W; c++) for (int k = 0; k < 3; k++) {
        const size_t i = (size_t(r) * W + c) * 4 + k; const double a = one[i] - double(truth[i]), b = two[i] - double(truth[i]);
        d[(r / 20) * (W / 20) + c / 20] += b * b - a * a;
    }
    Pixels page(size_t(W) * H * 4, 255);
    std::vector<std::array<int, 2>> had;
    for (int row = 0; row < ROWS; row++) {
        const double sign = row & 1 ? 1 : -1;                   // even rows: Redstone is nearer to the truth, odd ones: MetalFX
        double best = -1e300; int bx = 0, by = 0;
        for (int y = 0; y + CH / 20 <= H / 20; y++) for (int x = 0; x + CW / 20 <= W / 20; x++) {
            bool near = false; for (auto &h : had) near = near || (abs(h[0] - x) < CW / 20 && abs(h[1] - y) < CH / 20);
            if (near) continue;
            double sum = 0; for (int j = 0; j < CH / 20; j++) for (int i = 0; i < CW / 20; i++) sum += d[(y + j) * (W / 20) + x + i];
            if (sum * sign > best) { best = sum * sign; bx = x; by = y; }
        }
        had.push_back({ bx, by });
        const Pixels *const three[3] = { &truth, &one, &two };
        const int half = row / 2;                               // two columns of three rows, each a triple
        for (int n = 0; n < 3; n++) for (int y = 0; y < CH; y++) for (int x = 0; x < CW; x++) {
            const int X = (row & 1) * (W / 2 + 10) + n * (CW + 8) + x, Y = half * (CH + 12) * 1 + y;
            if (X < W && Y < H) memcpy(&page[(size_t(Y) * W + X) * 4], &(*three[n])[(size_t(by * 20 + y) * W + bx * 20 + x) * 4], 4);
        }
    }
    png(page, 0, 0, W, 3 * (CH + 12), to);
}
// How the bridge draws a made picture (WINMAC_METALFX_FG_GUARD, metal-bridge.sh): the middle of the two where they agree and the made one differs from both.
static Pixels guarded(const Pixels &m, const Pixels &a, const Pixels &b)
{
    const auto step = [](float lo, float hi, float x) { x = std::clamp((x - lo) / (hi - lo), 0.f, 1.f); return x * x * (3 - 2 * x); };
    Pixels out(m.size(), 255);
    const float l[3] = { .2126f / 255, .7152f / 255, .0722f / 255 };
    for (size_t i = 0; i < m.size(); i += 4) {
        float change = 0, error = 0, light = 0;
        for (int k = 0; k < 3; k++) { change += std::abs(float(a[i + k]) - b[i + k]) * l[k]; error += (m[i + k] - (a[i + k] + b[i + k]) * .5f) * l[k]; light += m[i + k] * l[k]; }
        const float doubt = (1 - step(.065f, .21f, change)) * step(.008f, .038f, std::abs(error) - .6f * change) * (1 - step(.81f, .94f, light) * step(.02f, .08f, error));
        for (int k = 0; k < 3; k++) out[i + k] = uint8_t(m[i + k] + ((a[i + k] + b[i + k]) * .5f - m[i + k]) * doubt + .5f);
    }
    return out;
}

int main(int argc, char **argv)
{
    @autoreleasepool { if (@available(macOS 26.0, *)) {
        if (argc < 5) { fprintf(stderr, "lab <cache folder> <picture folder> <render width> <render height> [scene]\n"); return 2; }
        const int gw = atoi(argv[3]), gh = atoi(argv[4]), only = argc > 5 ? atoi(argv[5]) : -1;
        const double dt = 1 / 26.0;
        const std::string out = argv[2];
        NSError *error = nil;
        dev = MTLCreateSystemDefaultDevice();
        resident = [dev newResidencySetWithDescriptor:[MTLResidencySetDescriptor new] error:nil];
        q4 = [dev newMTL4CommandQueue]; [q4 addResidencySet:resident];
        alloc4 = [dev newCommandAllocator]; cb4 = [dev newCommandBuffer]; fence = [dev newFence];
        Painter p; p.q = [dev newCommandQueue]; p.cache = argv[1];
        id<MTLLibrary> lib = [dev newLibraryWithSource:@(SCENE) options:nil error:&error];
        if (!lib) { fprintf(stderr, "%s\n", error.localizedDescription.UTF8String); return 1; }
        const auto pipe = [&](NSString *n) { NSError *e = nil; id<MTLComputePipelineState> s = [dev newComputePipelineStateWithFunction:[lib newFunctionWithName:n] error:&e]; if (!s) fprintf(stderr, "%s\n", e.localizedDescription.UTF8String); return s; };
        p.colour = pipe(@"colour"); p.guide = pipe(@"guide"); p.classes = pipe(@"classes"); p.wires = pipe(@"wires");
        id<MTLLibrary> wide = [dev newLibraryWithSource:@"#include <metal_stdlib>\nusing namespace metal;\nkernel void widen(texture2d<float, access::read> d [[texture(0)]], texture2d<float, access::read> m [[texture(1)]], texture2d<float, access::write> o [[texture(2)]], uint2 at [[thread_position_in_grid]]) { float best = -1; float2 v = 0; for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) { const uint2 p = uint2(clamp(int2(at) + int2(x, y), int2(0), int2(d.get_width(), d.get_height()) - 1)); const float z = d.read(p).x; if (z > best) { best = z; v = m.read(p).xy; } } o.write(float4(v, 0, 1), at); }" options:nil error:&error];
        p.widen = [dev newComputePipelineStateWithFunction:[wide newFunctionWithName:@"widen"] error:&error];

        id<MTLTexture> sum = plane(MTLPixelFormatRGBA32Float, W, H), kinds = plane(MTLPixelFormatR8Uint, W, H), colour[2] = { plane(MTLPixelFormatRGBA8Unorm, W, H), plane(MTLPixelFormatRGBA8Unorm, W, H) };
        id<MTLTexture> depth = plane(MTLPixelFormatR32Float, gw, gh), motion = plane(MTLPixelFormatRG16Float, gw, gh), widened = plane(MTLPixelFormatRG16Float, gw, gh), made = plane(MTLPixelFormatRGBA8Unorm, W, H);

        id<MTLBuffer> listed = [dev newBufferWithLength:16 + 131072 * 8 options:MTLResourceStorageModeShared];
        [resident addAllocation:listed]; [resident commit];
        char why[300] = "";
        const bool red = redstone_there(dev, why, sizeof why);
        if (!red) fprintf(stderr, "Redstone: %s\n", why);
        for (int i = 0; red && i < 200 && redstone_ready(MTLPixelFormatRGBA8Unorm, W, H, why, sizeof why) == 0; i++) usleep(50000);
        MTLFXFrameInterpolatorDescriptor *d = [MTLFXFrameInterpolatorDescriptor new];
        d.colorTextureFormat = d.outputTextureFormat = MTLPixelFormatRGBA8Unorm; d.depthTextureFormat = MTLPixelFormatR32Float; d.motionTextureFormat = MTLPixelFormatRG16Float;
        d.inputWidth = gw; d.inputHeight = gh; d.outputWidth = W; d.outputHeight = H;
        id<MTL4Compiler> compiler = [dev newCompilerWithDescriptor:[MTL4CompilerDescriptor new] error:nil];
        const NSUInteger held = dev.currentAllocatedSize;
        id<MTL4FXFrameInterpolator> apple = [d newFrameInterpolatorWithDevice:dev compiler:compiler];
        const double apple_mb = (dev.currentAllocatedSize - held) / 1048576.0;
        apple.fence = fence;

        const std::vector<std::string> ways = { "the picture before", "mean of both", "MetalFX", "Redstone", "MetalFX, guarded", "Redstone, guarded" };
        std::map<std::string, std::vector<double>> times;
        std::vector<Score> all(ways.size());
        const char *const names[3] = { "drive (126 km/h)", "bend (80 deg/s)", "on foot" };
        for (int scene = 0; scene < 3; scene++) {
            if (only >= 0 && scene != only) continue;
            std::vector<Score> scores(ways.size());
            const double T0 = scene == 2 ? .35 : .15;
            Pixels last, by_apple;
            enum { PICTURES = 9, JUDGED = 3 };
            for (int k = 0; k < PICTURES; k++) @autoreleasepool {
                const double t = T0 + k * dt;
                id<MTLTexture> now = colour[k & 1], before = colour[!(k & 1)];
                const Pixels shown = p.paint(scene, t, now, sum);
                const simd_float2 jitter = { halton(k % 32 + 1, 2) - .5f, halton(k % 32 + 1, 3) - .5f };
                p.guides(scene, t, t - dt, jitter, depth, motion);
                p.go(p.widen, depth, ^(id<MTLComputeCommandEncoder> e) { [e setTexture:depth atIndex:0]; [e setTexture:motion atIndex:1]; [e setTexture:widened atIndex:2]; });
                const bool judge = k >= PICTURES - JUDGED;
                Pixels truth; std::vector<uint8_t> what;
                if (judge) { truth = p.paint(scene, t - dt / 2, nil, sum); what = p.what(scene, t - dt / 2, t - dt, t, kinds); }
                const auto judged = [&](size_t way, const Pixels &m) {
                    if (!judge) return;
                    score(scores[way], m, truth, what); score(all[way], m, truth, what);
                    if (k == PICTURES - 1) { std::string n = ways[way]; std::replace(n.begin(), n.end(), ' ', '-'); png(m, 0, 0, W, H, out + "/" + std::to_string(scene) + "-" + n + ".png"); }
                };
                if (judge && k == PICTURES - 1) png(truth, 0, 0, W, H, out + "/" + std::to_string(scene) + "-truth.png");
                if (judge) {
                    judged(0, last);
                    Pixels m(last.size());
                    for (size_t i = 0; i < m.size(); i++) m[i] = uint8_t((last[i] + shown[i] + 1) / 2);
                    judged(1, m);
                }
                if (apple) {
                    const double ms = run4(^(id<MTL4CommandBuffer> c) {
                        id<MTL4ComputeCommandEncoder> e = [c computeCommandEncoder]; [e updateFence:fence afterEncoderStages:MTLStageDispatch]; [e endEncoding];
                        apple.colorTexture = now; apple.prevColorTexture = before; apple.depthTexture = depth; apple.motionTexture = getenv("RAW_MOTION") ? motion : widened; apple.outputTexture = made;
                        apple.motionVectorScaleX = apple.motionVectorScaleY = 1; apple.jitterOffsetX = apple.jitterOffsetY = 0;
                        if (getenv("APPLE_JITTER")) { apple.jitterOffsetX = jitter.x; apple.jitterOffsetY = jitter.y; }
                        apple.deltaTime = dt; apple.nearPlane = .1f; apple.farPlane = 100000; apple.fieldOfView = 50; apple.aspectRatio = float(W) / H; apple.depthReversed = YES; apple.shouldResetHistory = k == 0;
                        [apple encodeToCommandBuffer:c];
                    });
                    if (k > 1) times["MetalFX"].push_back(ms);
                    if (k) { by_apple = bytes(made); judged(2, by_apple); if (judge) judged(4, guarded(by_apple, last, shown)); }
                }
                if (red) {
                    __block int got = -1; __block id keep = nil; char *reason = why;
                    struct redstone_picture r = {};
                    r.now = now; r.before = before; r.out = made; r.depth = depth; r.motion = motion; r.w = gw; r.h = gh; r.mv_sx = r.mv_sy = 1;
                    if (!getenv("NO_JITTER")) { const float sign = getenv("WRONG_JITTER") ? -1 : 1; r.jitter_x = sign * jitter.x; r.jitter_y = sign * jitter.y; }
                    if (getenv("WIRES")) { p.list(scene, t, kinds, listed); r.wires = listed; if (k == 5) fprintf(stderr, "%u pixels of wires\n", ((uint32_t *)listed.contents)[3]); }
                    r.near_plane = .1f; r.far_plane = 0; r.fov = 50; r.reversed = 1; r.reset = k == 0;
                    const double ms = run4(^(id<MTL4CommandBuffer> c) {
                        id __strong hold = nil;
                        got = redstone_make(c, &r, ^(id<MTL4ComputeCommandEncoder> e) { [e waitForFence:fence beforeEncoderStages:MTLStageDispatch]; }, fence, &hold, reason, 300);
                        keep = hold;
                    });
                    if (got < 0) { fprintf(stderr, "%s\n", why); return 1; }
                    keep = nil;
                    if (k > 1) times["Redstone"].push_back(ms);
                    if (k) { const Pixels m = bytes(made); judged(3, m); if (judge) judged(5, guarded(m, last, shown)); if (k == PICTURES - 1 && !by_apple.empty()) sheet(truth, by_apple, m, out + "/" + std::to_string(scene) + "-sheet.png"); }
                }
                last = shown;
            }
            const auto print = [&](const char *title, const std::vector<Score> &all_) {
                printf("\n%s\n%-20s", title, "PSNR dB / SSIM / bad %");
                for (int j = 0; j < KINDS; j++) printf(" %-20s", KIND[j]);
                puts("");
                for (size_t way = 0; way < ways.size(); way++) {
                    const Score &s = all_[way];
                    if (!s.n[0]) continue;
                    printf("%-22s", ways[way].c_str());
                    for (int j = 0; j < KINDS; j++) { if (s.n[j]) printf("%5.2f %.4f %4.1f    ", 10 * log10(65025 / (s.se[j] / s.n[j])), s.ss[j] / s.n[j], 100 * s.bad[j] / s.n[j]); else printf("%-20s", "-"); }
                    puts("");
                }
            };
            print(names[scene], scores);
            if (only < 0 && scene == 2) print("all three", all);
        }
        for (auto &t : times) { std::sort(t.second.begin(), t.second.end()); printf("%s: %.2f ms (median of %zu)\n", t.first.c_str(), t.second[t.second.size() / 2], t.second.size()); }
        printf("memory: MetalFX %.0f MiB, Redstone %.0f MiB; camera found with %.0f %% of the points\n", apple_mb, redstone_bytes() / 1048576.0, 100 * redstone_camera_share());
    } }
    return 0;
}
