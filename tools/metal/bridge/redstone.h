// SPDX-License-Identifier: GPL-3.0-or-later
// AMD's frame generation ("Redstone", ML Frame Generation 4.0.2) beside Apple's: all the bridge (tools/macos/metal-bridge.sh) knows of it. Its model and its
// programs are never part of this repository: tools/macos/redstone/install.sh makes a folder out of AMD's own file on each Mac (WINMAC_REDSTONE_ROOT).
// Without that folder nothing here does anything. redstone-glue.h has the other side. Every call is under the bridge's submit lock.
//
// From HybridMac by bobaknabe (https://github.com/TheHandsomeShr3k/HybridMac, 5e62c75). Changed for WinMac on 27 December 2026: it is encoded
// into the title's own Metal 4 command buffers, takes depth and motion of any render size, and gives its memory back when it is switched off.
#pragma once
#import <Metal/Metal.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

// Its files are where WINMAC_REDSTONE_ROOT says (unset: ~/Library/Application Support/WinMac/redstone) and this Mac can run them; else `why` says what is missing.
int redstone_there(id<MTLDevice> device, char *why, size_t room);

// 1 ready for pictures of this format and size, 0 being made in the background, -1 refused (`why`).
int redstone_ready(MTLPixelFormat format, uint64_t w, uint64_t h, char *why, size_t room);

struct redstone_picture {
    __unsafe_unretained id<MTLTexture> now, before, out;   // `before` has to be the `now` of the last call
    __unsafe_unretained id<MTLTexture> depth, motion;      // the upscale's own, w x h of them: R32Float as the title has it, and motion from now to before
    uint32_t w, h;
    float mv_sx, mv_sy;                          // from what `motion` holds to pixels of w x h
    float jitter_x, jitter_y;                    // where in its pixel `depth` and `motion` were taken, in pixels of w x h away from the middle
    float near_plane, far_plane, fov;            // fov: vertical, in degrees
    int reversed;                                // the far plane is 0
    int late;                                    // the caller hands it over later, so it may be finished then (redstone_finish)
    int reset;                                   // nothing before this one counts
    // Every pixel of a wire, for a wire thinner than a pixel is in depth and motion only in places: the size of an indirect call of 64 threads each,
    // how many there are, then x | y << 16 in pixels of `now` and the title's depth of each. They are written into our depth and motion, as part of
    // the world that stands still. Nil: none.
    __unsafe_unretained id<MTLBuffer> wires;
};
// 1: `out` gets the picture between `before` and `now`. 0: `now` begins a history, there is none this time. -1: nothing was encoded (`why`).
// before: waits for everything the pictures need. done: updated behind all of it. *keep: has to live until the command buffer is done.
API_AVAILABLE(macos(26.0))
int redstone_make(id<MTL4CommandBuffer> commands, const struct redstone_picture *picture, void (^before)(id<MTL4ComputeCommandEncoder>), id<MTLFence> done,
                  id __strong *keep, char *why, size_t room);
// With the Neural Engine chosen and ready, a picture with `late` may answer 2: only its first part is in the command buffer. Once that is done, redstone_finish makes the rest on
// `queue`, with what redstone_make gave as `keep`: 1 and what is committed there afterwards finds the picture, or 0 and there is none this time (`why`). It takes some 10 ms.
int redstone_finish(id keep, id queue, char *why, size_t room);
// Both networks on the Neural Engine in place of the graphics chip (redstone-acts.h). Off: nothing of it is there. Not ready, not set up or failed: the graphics chip makes
// the pictures as before, and the log says why once.
void redstone_neural_want(int on);
// 0 off, 1 chosen (the graphics chip does it until it is ready, and wherever it cannot be), 3 chosen and not set up on this Mac.
int redstone_neural_state(void);
// Since the last call: pictures made and left out, and the mean ms of a made one for the networks and for the graphics chip between them.
void redstone_neural_counts(unsigned *made, unsigned *left, double *networks, double *chip);

// How many pictures at most for each of the title's (WINMAC_FG_PICTURES): 2, 3 or 4, the title's own counted. Up to 2 nothing of redstone-row.h is there; above, its programs and textures are
// made in the background for the next pictures, and let go when it is 2 again and the last command buffer with them is done.
void redstone_pictures_want(int most);
// 1: with what redstone_make gave as `keep`, pictures at other times than the middle can be made.
int redstone_between_ready(id keep);
// The pictures at at[0] to at[n - 1] between `before` (0) and `now` (1), n up to 2, out of the one in the middle, which has to be whole or on its way on `queue`. Where redstone_finish is called, behind it.
// out: what they are in, until the next picture's are made. What is committed on `queue` afterwards finds them. 0: there are none (`why`).
int redstone_between(id keep, id queue, const float *at, int n, id<MTLTexture> __strong *out, char *why, size_t room);

// Switched off: its memory goes when the last command buffer that uses it is done.
void redstone_let_go(void);
// How many of the points looked at fit the camera's movement as it was found, 0 to 1, a few pictures ago.
float redstone_camera_share(void);
// How it computes on this Mac and the bytes it holds, for the log.
const char *redstone_way(void);
uint64_t redstone_bytes(void);

#ifdef __cplusplus
}
#endif
