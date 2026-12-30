// SPDX-License-Identifier: GPL-3.0-or-later
// Four choices of picture that need no pass of their own (settings menu, entry 18 op 2; WinMac-candidate, 28 December 2026).
// Sharpness: the copy that takes the upscaler's picture to the title sharpens it (mfx_finish). Once a real picture, before the
// title's own tone mapping, its interface and the made pictures, and never fed back into the upscaler's history.
// Shadow detail: the draw that scales a picture to the window lifts what is dark (PRESENT_SOURCE, `lifted`), real and made
// pictures alike. Black stays black, colours keep their hue, and from the middle up next to nothing changes.
// Vibrance and smooth gradients: in that same draw (`looked`), both off unless asked for (29 December 2026).
#pragma once
#include <stdlib.h>
#include <string.h>
#define LOOK_AS_STARTED 255          // the menu's "default": as the environment says
#define LIFTS 3                      // low, medium, high
#define VIVIDS 2                     // low, medium
static int look_env(const char *name, int most)
{
    const char *e = getenv(name);
    if (!e || !e[0]) return -1;
    char *end;
    const long v = strtol(e, &end, 10);
    return *end || v < 0 || v > most ? -1 : (int)v;
}
static int look_sharp = -2, look_lift = -2; // -2: not read yet. Sharpness: -1 as before (WINMAC_METALFX_SHARPNESS, the title), else per cent
static int look_sharpness(void)
{
    if (look_sharp == -2) look_sharp = look_env("WINMAC_SHARPNESS", 100);
    return look_sharp;
}
static int look_shadows(void)
{
    if (look_lift == -2) { look_lift = look_env("WINMAC_SHADOW_DETAIL", LIFTS); if (look_lift < 0) look_lift = 0; }
    return look_lift;
}
static int look_vivid = -2, look_smooth = -2; // vibrance 0 to 2, smooth gradients 0 or 1; as above
static int look_vibrance(void)
{
    if (look_vivid == -2) { look_vivid = look_env("WINMAC_VIBRANCE", VIVIDS); if (look_vivid < 0) look_vivid = 0; }
    return look_vivid;
}
static int look_gradients(void)
{
    if (look_smooth == -2) { look_smooth = look_env("WINMAC_SMOOTH_GRADIENTS", 1); if (look_smooth < 0) look_smooth = 0; }
    return look_smooth;
}
static int look_vibrance_set(unsigned long long v) { look_vivid = v == LOOK_AS_STARTED || v > VIVIDS ? -2 : (int)v; return look_vibrance(); }
static int look_gradients_set(unsigned long long v) { look_smooth = v == LOOK_AS_STARTED || v > 1 ? -2 : (int)v; return look_gradients(); }
static const float LOOK_LIFT[LIFTS + 1] = { 0.0f, 0.35f, 0.65f, 1.0f }, LOOK_VIVID[VIVIDS + 1] = { 0.0f, 0.2f, 0.4f };
static int look_sharpness_set(unsigned long long v) { look_sharp = v == LOOK_AS_STARTED || v > 100 ? -2 : (int)v; return look_sharpness(); }
static int look_shadows_set(unsigned long long v) { look_lift = v == LOOK_AS_STARTED || v > LIFTS ? -2 : (int)v; return look_shadows(); }
// Never sharpened twice: with Sharpness on, the window filter that sharpens by itself (2, MetalFX's scaler) gives way to cubic
// (4), for real and made pictures alike. The menu's choice is kept and counts again once Sharpness is off.
static int look_window_filter(int filter) { return filter == 2 && look_sharpness() > 0 ? 4 : filter; }
// The kernel's `sharpness`: over 1 it is this menu's way, 1 + the part; up to 1 the way before.
static float look_sharp_arg(float before)
{
    const int v = look_sharpness();
    return v < 0 ? before : v == 0 ? 0.0f : 1.0f + (float)v / 100.0f;
}
