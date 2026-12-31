# Tuning guide

How to set WinMac up for your Mac before the first start, and what to change while you play. Every setting has a working default; this page says what each one trades.

For general settings, the higher source wins. [DualSense launch defaults](#dualsense-launch-defaults) have separate live overrides.

1. **Environment variables** you put in front of a launcher (`WINMAC_*`, `RAYS`). They win over everything.
2. **The F10 menu** and its file, **`settings.ini`**, beside your saves.
3. **The launcher's defaults** (`tools/macos/play-main-mac.sh`, `tools/macos/rays.sh`, `tools/macos/repro-native.sh`).

```bash
# A variable before the launcher applies to that run only:
WINMAC_METAL_PRESENT_FILTER=linear tools/macos/repro-native.sh "/path/to/<title executable>.exe"
```

---

## 1. Pick a launcher

| Launcher | Use it for |
|---|---|
| `tools/macos/repro-native.sh <exe>` | **Recommended.** Native Metal backend, Series S profile, the title's own output size (the stand-in lighting unless `RAYS` says otherwise, see section 3) |
| `WINMAC_GAME_EXE=<exe> tools/macos/play-logged.sh <name>` | The same, with the session's log kept in `bench-logs/<name>.log` (frames over 100 ms are noted) |
| `tools/macos/play-main-mac.sh <exe>` | Apple's D3DMetal path. No Metal ray tracing |

`WINMAC_CONSOLE=series-x` plays the Series X profile (more memory and GPU load; Series S is the measured one).
In the launcher’s **Advanced** tab, search for `WINMAC_SKIP_CPU_CHECK`, enable it and enter `1` only if your environment can execute AVX2 instructions despite failing the startup check. This skips the check alone. Without AVX2 support or emulation, the game can still crash with an illegal instruction. Leave it disabled by default.


The launchers press Enter on the first screens (20, 30 and 40 s in) so a start reaches the menu by itself. `WINMAC_KEYS=` (empty) turns that off.

Intro movies: `WINMAC_SKIP_MOVIES=all` tells the game its Bink movies are not there, so it goes on without them. A list of file names picks some (`WINMAC_SKIP_MOVIES=intro*.bk2,logo.bk2`; `*` is any run of letters, case is ignored). Each movie the game opens is logged once with its name (`a Bink movie opened`), so a `play-logged.sh` log shows which to list. Off by default: a game may wait for a movie it cannot open. If a start hangs at a black screen with it on, unset it.

---

## 2. The F10 settings menu

Press **F10** (fn+F10 on a Mac keyboard), or a pad's **View and Menu buttons together**. Arrows or the d-pad move, Enter or A changes a value, Esc or B goes back, Tab or the shoulders change the page. While the menu is open the game gets no input.

Each change takes effect at once and is written at once to `settings.ini`. `default` leaves what the launcher sets. The menu holds WinMac's own options only; the title's own settings stay the title's.

### Picture page

| Option | Values | Notes |
|---|---|---|
| Upscaler (MetalFX) | temporal, spatial, bilinear | What stands in for the title's FidelityFX upscaler; temporal is the sharpest |
| Frame generation | off, metalfx, redstone | Who makes a picture between every two of the title's: Apple's MetalFX or [AMD Redstone](#amd-redstone), macOS 26 or newer. Doubles the frames shown, not the title's own rate; fast pans show streaks at the edges. `on`, saved before there were two, means `metalfx` |
| Redstone multiplier | 2x, 3x, 4x | With AMD Redstone: up to one, two or three made pictures for each of the title's, never more than the screen has refreshes for ([below](#2x-3x-and-4x)). 2x unless you choose another |
| Neural Engine for Redstone | off, on | On trial, off. With AMD Redstone, its two networks run on the Neural Engine and the graphics chip has that time for the title. Needs `sh tools/macos/redstone/neural.sh` once ([below](#on-the-neural-engine)). |
| FG motion clean-up | off, on | Mended motion vectors for frame generation: less flicker behind fast-moving things |
| Window scaling | nearest, linear, cubic, metalfx | How the picture is scaled to the window |
| Sharpness | off, 25%, 50%, 75%, 100% | Sharpens the picture after the upscale, before the interface is drawn; weak at strong edges, so no halos |
| Shadow detail | off, low, medium, high | Brightens what is dark. Black stays black, bright places hardly change |
| Smooth gradients | off, on | Shadow detail and the scaling to the window add no steps to dark skies and fog; the game's own steps stay |
| Vibrance | off, low, medium | Faint colours a little fuller; greys, strong colours and brightness stay |
| Console light, fog and particles, soft shadows, materials, water and mirrors, grass distance | off, on | Six options, each from the next start: what `WINMAC_GRAPHICS_PRESET=low` takes away, back at the title's own level on the console. Each costs graphics time |
| Frame-rate counter | off, on | The counter at the top: fps, frame time, CPU, memory, Metal pipeline progress. While frame generation runs: the title's own fps, the fps shown (`FG` by MetalFX, `RS` by AMD Redstone) and the generated ones (`26.0 gen`) in place of the frame time |

What frame generation costs: on a 24 GB M5 Pro standing in the city (1920x1080 output, a 3008x1632 window,
one 100 s run each), frame generation took about 2.4 ms of GPU time for each real frame (32.7 ms with it off,
35.0 to 35.1 ms with it on), and with the GPU already busy the whole time the real frame rate went from 29.8 to
27.9 to 28.0 while the window showed twice that. The motion clean-up and the guard were not measurable in it:
35.0 ms with both off, 35.1 ms with both on. The time is MetalFX's interpolation and the second picture drawn
to the window. When frame generation is on and makes no frame, the log says why once, in a line starting
`winmac_metal: frame generation makes no frame:`.

### Controls page

| Option | Values | Notes |
|---|---|---|
| Mouse look speed | 0.5x to 3x | Camera speed for the mouse and trackpad |

### DualSense page

See [USB and Bluetooth support](dualsense.md) before enabling wired playback or the speaker trial.

This page appears with a connected native DualSense and feedback enabled. Xbox and other Wine controllers
keep their existing controls. Press **F10** or click the touchpad and Options together. Use **L1/R1** to
change pages, **Cross** to edit, the D-pad to choose, and **Cross** again to apply. **Circle** cancels
an edit. Disconnecting the pad hides the page and cancels any unfinished change.
After closing the panel with a native DualSense, release any held button, stick or trigger
before using that control again. Other controls work immediately. Wine input retains the
usual wait for all keys and pads to return to rest. Sticks and triggers within 25% of
neutral count as released.
The menu drops queued button taps, trigger peaks and steering left over from before it opened.
The first gameplay poll also discards the menu's buffered neutral input.

| Option | Choices | What changes |
|---|---|---|
| Grip vibration | off, 1 through 10 | Overall grip strength. 10 keeps the original level. |
| Soft vibration boost | off, light, medium, high | Raises quiet effects while keeping silence and full impacts unchanged. |
| Short grip pulses | off, on | Keeps brief vibrations that finish between polls. |
| Grip routing | combined, split | Split sends low tones to the left and high tones to the right when the pad supports both. |
| Trigger vibration | off, 1 through 10 | Vibration on L2 and R2 independently of the grips. |
| Vehicle resistance | off, 10% through 40% in steps of 5% | Strength of active vehicle stops at about 70% travel. The [vehicle observers](macos.md#optional-vehicle-resistance-on-r2) must be enabled at launch. |
| Adaptive resistance | off, 1 through 10 | Strength of game resistance effects outside vehicles. Defaults to 5 with the effects observer enabled. |
| Light bar | system, game, custom, off, blue, red, amber, white | Game follows the title. System restores the previous color. Custom uses the launch RGB value. |
| USB haptics | off, trace, USB | Trace measures the stereo haptics mix without playback. USB sends it to a compatible wired controller. Requires the audio observer. |
| USB strength | off, 1 through 10 | Linear gain for USB haptics. Defaults to 10. Off closes the shared USB output. |
| Controller speaker | off, on | Copy supported controller sounds to the wired speaker. Off mutes both the title and scanner copies. |
| Police scanner | off, Dispatch, Environmental radio, Automatic | Dispatch follows the game's scanner audio by default. Off mutes only the scanner. Environmental radio plays nearby chatter instead. Automatic adds nearby chatter when dispatch is quiet. |
| Test speaker | Cross or Enter | Play two notes on a ready wired speaker at the selected volume. Works with Police scanner off. Requires Controller speaker on and USB playback. |
| Speaker volume | off, 1 through 10 | Software gain for the speaker copy and test notes. Start at 3. Quiet radio gets a gentle boost. Peaks are limited to 50% of full scale. |
| Touchpad | click, map, swipes, both | One-finger map drag, two-finger map zoom and optional gameplay D-pad swipes. Physical click always sends View. |

Each choice is saved under `[dualsense]`. Select `default` to restore the value shown in parentheses.
The optional [controller observers](macos.md#experimental-controller-observers) are set up at launch.
With them installed, changes apply in play, including switching USB haptics between trace and playback.
The two routing and pulse defaults come from `WINMAC_DUALSENSE_SPLIT` and `WINMAC_DUALSENSE_PULSES`.
Grip and trigger vibration default to 10, boost to off and vehicle resistance to 20%.
Turning resistance off lets trigger vibration through even during an active vehicle effect.

Highlight **USB haptics** or **USB strength** to see the current output status below the list.
A muted or unreadable controller output falls back to ordinary grip vibration.
The output level is checked again during playback. An open output can still be silent.
“Sending” means that Core Audio received nonzero samples for the actuator channels.
It cannot tell you whether the motors moved.

With automatic prompts, scripted startup keys do not switch the active device.
The PC layout uses its actual button bindings. With mouse input disabled the camera
directions show I/J/K/L and the stick click shows Z. Unbound triggers keep their pad icons.

---

## 3. Ray-traced lighting (`RAYS`)

On the native Metal backend the title's own lighting can be ray traced: lamps light their own pools, shade is shade, and headlamps throw light where they point. `RAYS` in front of the launcher picks how:

| Setting | Lighting | Needs |
|---|---|---|
| nothing | The stand-ins: the translated shaders with an even fill light in place of the rays, flatter at night | nothing |
| **`RAYS=compute`** | The title's own ray programs, unchanged: its structure builder runs on the Mac and its ray passes walk the structures as translated compute (`tools/macos/rays-compute.sh`). No Metal ray queries | Takes the eight compute helpers of a folder given with `WINMAC_SHADERS_DIR`, where it has them. Set `WINMAC_COMPUTE_PACK=0` to leave them out |
| **`RAYS=1`** | Metal hardware ray tracing: the title's own ray programs, translated as Metal ray queries (`WINMAC_RAY_QUERIES=1`). No shader files are needed | Native Metal backend. Also selected automatically with `WINMAC_SHADERS_DIR` or `WINMAC_SHADER_REPLACE_DIR` |
| **`WINMAC_SHADERS_DIR=<folder>`** | A folder of [replacement shaders](../shaders/replace/README.md) of your own (`<hash>.<stage>.hlsl`, with `.views` beside a tracing one; an `rt/` folder inside is read too). The build compiles it and `RAYS=1` takes every tracing replacement in it; a program with one runs it in place of its translation | Build again after changing it (`tools/macos/winmac.sh --version`). `RAYS=hybrid` needs one. `RAYS_PLUS=1` takes every replacement in it |
| **`WINMAC_RAY_QUERIES`** | `1` (set by `RAYS=1`): a ray program whose every walk of a ray-tracing structure the translator explains is a Metal ray query. A list of 16-digit program hashes: those programs only. `0`: off, tracing is left to replacements | A program `WINMAC_SHADER_REPLACE` names keeps its replacement. The log says `ray queries:` once per program, with the reason where one is not translated |
| **`RAYS=0`** | The stand-ins even with local tracing replacements installed | |
| `RAYS_PLUS=1` | With hardware ray tracing: takes all replacements in the folder `WINMAC_SHADERS_DIR` names and its `rt/` | as above |

```bash
RAYS=compute tools/macos/repro-native.sh "/path/to/<title executable>.exe"
RAYS=compute WINMAC_GAME_EXE="/path/to/<title executable>.exe" tools/macos/play-logged.sh compute1
```

**`RAYS=compute`** sets `WINMAC_BVH_BUILDER=1` (the builder's own programs run), `WINMAC_STRUCTURE_VIEWS=1` (a structure's view gives the ray programs its address; without it every ray misses), `WINMAC_BVH_BRANCH=3` (branch by node kind and box layout with compact parallel ray tests), `WINMAC_RAY_SKIP=0`, and `WINMAC_AMBIENT` and `WINMAC_ALPHA_LIGHT` empty (the stand-ins off). The launcher warns if `WINMAC_METAL_RT` is also set. The title keeps its own quality settings and output size, and the F10 menu is there as in the other modes. The first starts translate every shader again (its switches are part of the translation): about 4,900 programs over two starts of 2.5 minutes here. Measured on a 24 GB M5 Pro (night, standing, 1280x720 rendered for 1920x1080, frame generation off, three runs each): 18.5 fps (lowest 5 s window 16.2) with the GPU at 53 ms a frame, where the stand-ins give 22.7 fps (lowest 21.0) at 42 ms. The README's "Which to choose" says which mode suits what.

Mode 3 reuses direction signs across four child boxes and simplifies parallel ray tests. Use `WINMAC_BVH_BRANCH=2` for the previous implementation. Experimental `WINMAC_BVH_BRANCH=4` builds on mode 3. When a 32-bit box node straddles two 64 KiB pages, it fetches the remaining 48 bytes only through the second page's view. Each mode warms a separate shader cache.

To compare the compute pack, build with `tools/macos/winmac.sh --version` and run the same save with `RAYS=compute` and `WINMAC_COMPUTE_PACK=0` or `1`. Keep the BVH mode fixed. The pack changes auxiliary passes, leaving ray traversal in compute. The log reports `shader replaced hash=` for each active replacement. A custom `WINMAC_SHADER_REPLACE` list overrides the pack.

On native Metal, `WINMAC_METAL_F16_RNE=1` opts into [native half conversion](metal/FP16.md) when the shader requests nearest-even rounding. The switch defaults off. It uses a separate shader cache, so let translation finish before comparing frame rates.

On native Metal, `WINMAC_METAL_LIGHTING_OPT=1` (default) enables compiler cleanup for two classified lighting gather shaders. Each gets a separate cache entry on first use. Set `WINMAC_METAL_LIGHTING_OPT=0` to restore the original translations. Ray counts, shadow resolution and MetalFX settings stay the same.

Set `WINMAC_METAL_REFLECTION_OPT=1` to test the same compiler cleanup on 16 reflection material shaders. Each selected shader compiles once into a separate cache entry. This switch is independent of `WINMAC_METAL_LIGHTING_OPT`. Set `WINMAC_METAL_REFLECTION_OPT=0` (default) to use the original translations.

On native Metal, a pipeline the title made for one colour format that draws into an attachment of another (the phone camera's copy shader is made for R10G10B10A2 and draws into an R11G11B10 target) is made again for the attachment's format, once for each set of formats; without it the camera picture is covered in saturated per-pixel colour noise. `WINMAC_METAL_RT_VARIANTS=0` keeps the title's pipeline, for comparing or troubleshooting.

Hardware rays use `WINMAC_METAL_RT_OVERLAP=1` by default. Metal can run consecutive geometry preparation jobs together when they use the same pipeline and write disjoint ranges in the same private buffer. Set `WINMAC_METAL_RT_OVERLAP=0` to restore a barrier between jobs when comparing performance or troubleshooting rendering issues.

To profile the ray passes, set `WINMAC_METAL_GPU_TIMES=2 WINMAC_METAL_GPU_TIMES_ROWS=600 WINMAC_PROGRAM_NAMES=1` for both logged launches. Use a warm cache and the same view. Pick a program that runs once per rendered frame from the output of `tools/macos/score-compute.py --details` and pass its exact name as the marker.

```bash
tools/macos/score-compute.py --details --frame-marker "<program name>" bench-logs/branch2.log bench-logs/branch3.log
```

The first column estimates GPU milliseconds per rendered frame, counting all dispatches of each program. The marker must appear in every report in a single row with no mixed encoders. Check the dispatch counts against the frame summaries. A report boundary can fall partway through a frame.

**Default resolution** is the title's own unless `WINMAC_OUTPUT` sets it (below): 1920x1080 output in the Series S profile, 1120×624 internal rendering at Balanced (58%) on the supported build, scaled up by MetalFX temporal on native Metal. A smaller size set in the title's own saved settings leaves the output at 1920x1080.

### Compute ray measurements on the M5 Pro

The following runs used a 24 GB M5 Pro, the same nighttime save, 1280×720 rendering, 1920×1080 output and frame generation off. Eight compute helper replacements, since removed from the repository, were active throughout. `tools/macos/score-window.py 76 105` selected about 25 seconds of gameplay per log. The camera angle matched, traffic varied and all four runs reported zero GPU errors.

| Run | Rendered FPS | GPU ms/frame |
|---|---:|---:|
| Mode 3, earlier run | 19.15 | 51.38 |
| Mode 4 | 19.05 | 51.62 |
| Mode 3, repeat | 18.69 | 52.68 |
| Mode 3 with an additional volumetric lighting shader | 19.29 | 50.96 |

Mode 4 fell within the observed range for mode 3. The default stays at 3. The last run used a local build of a 16-stride volumetric lighting shader (`6697dff15287e544.compute.hlsl`). Its pass took 0.183 ms per frame versus 0.209 ms in the mode 3 repeat, measured over the last five GPU reports. Other passes varied by more than this difference. The extra shader remains outside the pack pending broader visual and performance tests.

### Balanced rendering

```bash
RAYS=1 WINMAC_UPSCALER_MODE=balanced tools/macos/repro-native.sh "/path/to/<title executable>.exe"
```

At 1920×1080 output this asks the game for 1120×624 internal rendering instead of 1280×720, about 24% fewer pixels. The window, UI output resolution and lighting selection stay the same. Fine details may look softer. Balanced (58%) is the default for all lighting modes. Choose **Graphics → Render quality → Quality** or set `WINMAC_UPSCALER_MODE=quality` for the game’s original render dimensions.

This startup option uses the FidelityFX render-size function on the supported executable. It checks the executable hash and function entry before installing the hook. Other builds keep their own dimensions. The balanced size is 58% per side rounded to 16 pixels, capped at the game's own size. Check `MetalFX upscaling first dispatch` in the log to verify input and output dimensions.

For experiments, `WINMAC_UPSCALER_MODE` also accepts whole percentages from `50%` through `66%`. Below Balanced the game runs faster where the GPU is the limit and looks softer: `52%` requests 992×560 and `50%` 960×544 at 1080p output (FSR 4 Lite's GPU check passes at 960×544). For a little more detail, `RAYS=1 WINMAC_UPSCALER_MODE=60%` requests 1152×656 at 1080p output. Include the percent sign. `balanced` is equivalent to `58%`. `quality` keeps the original size, which is slightly higher than `66%`.

### Screen-probe reflections on Metal

If reflective surfaces show colored speckles or bright flashes, try
`WINMAC_METAL_INIT_PROBE_RAYS=1` (off by default). When the BVH builder
is inactive and `WINMAC_RAY_SKIP` omits ray activation, this initializes
the reused direction buffer before the screen probes evaluate ray requests.
Both reflection outputs remain enabled. Look for `Metal initialized probe
ray directions` in the log. Omit the switch for a control run.

### Spots of other colours on metal

`WINMAC_METAL_REFLECT_CLEAR=1` (off by default; on in the M5 Air profile). With `WINMAC_RAY_SKIP=resolve` the shading of
what the reflections' rays hit is left out, and nothing else clears the image it goes to: such a texel kept what an
earlier frame had left there, seen as patches of colour on gold and chrome that stay at their place on the screen. The
image now starts black once a frame, and `WINMAC_AMBIENT_REFLECT_FLOOR` gives those texels their share of the light
around. Look for `WINMAC_METAL_REFLECT_CLEAR` in the log. In use in play since 31 December 2026; its cost in play is not measured.

### Noise on metal, old patches on asphalt and walls, no reflections of the scene

`WINMAC_METAL_RESOLVE_IMAGES=1` (off by default; on in the M5 Air profile; needs `WINMAC_SKIP_PROBE_RESOLVE=1`). The left
out temporal resolve of the screen probes writes more than the light the estimate replaces. It keeps how far each pixel
is, and how rough, for the next frame: the reflections found on the screen take the last frame's light only where that
distance still holds, and the reflections' filter and the contact shade use their history by the same test. Never
written, the test always fails. It also begins the reflections of every pixel, which their filter finishes only where a
ray was traced. With the switch, the distance and the roughness are written by the title's own arithmetic, from its
own camera constants, and the reflections, the cloth's light and two more images start empty. It is two small compute
passes and four clears, 0.10 ms a frame at 883x497 on an M5 Air, measured by itself. Look for `WINMAC_METAL_RESOLVE_IMAGES` in the log: `kept=true` means the distance is
written; the line comes again whenever that turns. What rough surfaces would reflect of the probes' light is still not made; `WINMAC_SKIP_PROBE_RESOLVE=0`
dispatches the original resolve and gather, at their cost. In use in play since 31 December 2026; its cost in play is not measured.

### Light that goes when the sky leaves the picture

`WINMAC_AMBIENT_WORLD=1` (off by default; on in `profiles/light-1080p.txt`; Metal with `WINMAC_AMBIENT=estimate`). The estimate
of the light around averages what the screen shows. Tilt the camera from a sunset down to the beach and the sky is not in
that average any more: the sand turns dark and cold. With the switch, 256 directions of the world around the camera hold
the light last seen there. Those in the picture follow it; the others keep theirs, count for less with time (half after
half a minute) and with how much of what is in the picture changes, and are dropped at a cut. They get brighter and darker with
what is in the picture, as the title scales all light with its exposure. What a surface gets then
depends on the way it faces: the least light of `WINMAC_AMBIENT_FLOOR` too, between 0.6 and 1.6 of it and the same on
average, and what `WINMAC_AMBIENT_REFLECT_FLOOR` gives a rough surface. 0.05 to 0.17 ms a frame at 884x498 on an M5 Air,
offscreen. In use in play since 31 December 2026; its cost in play is not measured.

### Sunlight that turns to shade as you come near

`WINMAC_DISTANT_SUN=1` (off by default; on in `profiles/light-1080p.txt`; Metal without ray tracing). Past its shadow maps the
title traces rays for the sun's shadows. Nothing builds the structures those rays need here, so everything out there
stood in full sun until the maps reached it. With the switch each such pixel looks for what stands between it and the sun
in the depth buffer, 70 m far. What is not on the screen shades nothing, so some shadows still come late. 0.08 ms a frame
at 884x498 on an M5 Air, offscreen, in place of the title's pass. `done=true` in the line `WINMAC_DISTANT_SUN` of the log
means it runs. In use in play since 31 December 2026; its cost in play is not measured.

### M4 Max Series X ray-tracing preset (`WINMAC_SET=m4max-seriesx`)

**Applies to:** Apple family 9 (measured on M4 Max, 36 GB, macOS 27.2.1 only). Other Apple Silicon families are unchanged unless opted in; `WINMAC_METAL_BOUNDS=0` and `WINMAC_METAL_IR_YIELD=0` are gated on Apple GPU families 9 and 10 (`1009`/`1010`) while keeping Apple 9's LOD-bias and sample-NaN-to-zero compatibility flags (`0x6be`), leaving bounds checks and default IR flags/yield on for families 7 and 8 (M1/M2).

```sh
tools/macos/play-seriesx-rt.sh "/path/to/<title executable>.exe"
```

Or equivalently `RAYS=1 WINMAC_SET=m4max-seriesx tools/macos/repro-native.sh "/path/to/<title executable>.exe"` (also selectable in **AeroFrame.app** under **Performance & memory preset → M4 Max Series X RT**). It pairs the Series X profile with hardware ray tracing (`RAYS=1`), MetalFX temporal upscaling (`WINMAC_UPSCALER=metalfx`, `WINMAC_UPSCALER_MODE=balanced`), `WINMAC_OUTPUT=2560x1440` + `WINMAC_VIRTUAL_4K_UI=1`, the Metal 4 live command queue + blit coalescing + hoisted indirect draw clamping + read-only depth/stencil `DontCare` + inline `MTL4FX` + Metal 4 pipeline compiler (`WINMAC_METAL4_CMD=1`, `WINMAC_MTL4_BLIT_COALESCE=2`, `WINMAC_MTL4_FX=1`, `WINMAC_METAL_MTL4_COMPILER=1`, `WINMAC_METAL_FWD_PROGRESS=2`, `WINMAC_METAL_CONTENTION_RELIEF=1`), native binary16 + fast math/minmax/legacy-mul/DXIL fast-math + wave64 group skips + DXIL cleanup (`WINMAC_NATIVE_F16=1`, `WINMAC_F16_HOST=1`, `WINMAC_METAL_F16_RNE=0`, `WINMAC_FAST_LEGACY_MUL=1`, `WINMAC_DXIL_FAST_MATH=1`), targeted compute barriers + stage/access-scoped enhanced barrier filtering + direct uncounted indirect compute (`WINMAC_METAL_SERIAL_COMPUTE=0`, `WINMAC_METAL_BARRIER_AFTER_PIPES=d511f57ab09c0a90`, `WINMAC_METAL_BARRIER_FILTER=1`, `WINMAC_METAL_SCOPED_BARRIERS=1`, `WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=1`), and 1 GiB DirectStorage decode caching. The first launch warms a separate shader and Metal 4 pipeline cache (`WINMAC_PREWARM_JOBS=10`, translated DXIL cache 695 MB vs 1,700 MB baseline).

Measured on an M4 Max (36 GB, macOS 27.2.1, warm cache, 0 GPU errors, 0 hitches):

| Mode | Render → Output | Real FPS (FG off) | Displayed FPS (MetalFX 4 FG on) | GPU ms |
|---|---|---:|---:|---:|
| Baseline Series X 4K (`RAYS=1`, Metal 3) | 2226×1252 → 3840×2160 | 13.8–14.5 | — | 67–77 ms |
| `m4max-seriesx` at 4K (`WINMAC_OUTPUT=3840x2160 WINMAC_VIRTUAL_4K_UI=0`) | 2226×1252 → 3840×2160 | 21.4–23.3 (19–21 driving) | — (FG off measured) | 45–53 ms |
| `m4max-seriesx` default (1440p + Virtual 4K UI) | 1484×834 → 2560×1440 | 25.8–30.0 | 48.0–57.4 | 29–39 ms |
| `m4max-seriesx` at 1080p unlocked (`WINMAC_OUTPUT=1920x1080 WINMAC_FRAME_RATE=60`) | 1120×624 → 1920×1080 | 31.3–39.2 | 60+ | 25–32 ms |

If distant trees or buildings blink for a frame on Apple family 9 (M3/M4), put `WINMAC_WAIT_FOR_CULL=1` in front of the command.

### Experimental M1 and M2 profile

Rebuild the Metal bridge, then start with

```sh
WINMAC_APPLE78=1 tools/macos/repro-native.sh "/path/to/<title executable>.exe"
```

On Apple GPU families 7 and 8 this sets 1280×720 output and disables Retina
drawing. Explicit `WINMAC_OUTPUT` and `WINMAC_METAL_RETINA` values win.
Render quality, frame generation and memory settings keep their usual
defaults. A new output size may need several starts to warm the shader cache.
The profile is off by default. Other families and unavailable probes leave
the launcher defaults unchanged. Omit `WINMAC_APPLE78` to turn it off.

For single uncounted dispatches, `WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=3` fences after explicit barriers only. Use mode 2 if the producer can write arguments without a barrier.

On M2 the profile sets `WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=4`.
It keeps the mode 2 fence after a barrier. On a pipeline change it skips
the fence only when consecutive single-record indirect dispatches read
the same argument buffer. This assumes the title marks any intervening
write to that buffer with a barrier. Return to `2` if objects disappear,
lighting flickers or the GPU reports an error.

With `WINMAC_METAL_CPU_TIMES=1`, the five-second indirect dispatch report
includes the number of encoder splits caused solely by a pipeline switch.
A split after an explicit barrier counts toward the total only, even if
the pipeline also changed.

### Single-record indirect arguments

Set `WINMAC_METAL_SINGLE_CLAMP=1` to let one lane clamp a single indirect record without
the shared cost array and two threadgroup barriers. The default is off. Counted jobs
with a zero count still write an empty record. Jobs with multiple records keep the
original path. Only commands that go through the clamp kernel benefit.

### Output size (`WINMAC_OUTPUT`)

The bridge keeps the temporal scaler the upscale last had made (sizes, formats and flags) beside
the shader cache, in `temporal-scaler.key`, and the next start makes the same one in the background
at its first present, while the menus show. The first upscale in the world then takes it (the log says
`reusing prewarmed MetalFX temporal scaler`) and does not wait for its making with the submit lock held.
A first use that comes while it is still being made waits for the rest of it. A key that no longer fits
(another output or render size) is not used: the upscale makes its own, as before, and that one is kept
for the next start. A first start, and a start with `WINMAC_METAL_CACHE=0`, have no key.

`WINMAC_METALFX_PREWARM=1120x624,1920x1080` (render size, output size) makes that scaler instead of the
remembered one, for the usual fixed-size RGBA16Float, Depth32Float_Stencil8 and RG16Float inputs with no
extra flags. `WINMAC_METALFX_PREWARM=0` makes none in the background. Compare the first temporal frame and
earlier menu frames with `WINMAC_METAL_HITCH_MS=1` on repeated warm-cache starts.

`WINMAC_OUTPUT=<width>x<height>` makes the title's output that size, one of its display modes; on the Series S profile up to 1920x1080, and 2048x1152, 2304x1296 and 2560x1440 besides, with FSR 4 Lite and AMD Redstone at that size (four more places in the title are changed, worked out from the size: `crates/winmac-loader/src/resolution.rs`; `PROFILE=clear-1152p`, `clear-1296p`, `clear-1440p`). Any other size goes by `winmac_ultrawide`, with the title's own upscaler and no pictures between; the launcher says so, and with `WINMAC_FSR4_STRICT=1` does not start. At 1280×720 output, Balanced renders at 736×416 on the supported build. It is the way to run `RAYS=compute` faster:

```bash
RAYS=compute WINMAC_OUTPUT=1280x720 tools/macos/repro-native.sh "/path/to/<title executable>.exe"
```

| `RAYS=compute WINMAC_UPSCALER_MODE=quality`, 24 GB M5 Pro, night, standing, frame generation off | fps (lowest 5 s window) | GPU ms |
|---|---|---|
| 1280x720 output, 853x480 rendered (two warm runs) | 24.6 (24.4), 24.4 (24.1) | 40 |
| 1920x1080 output, 1280x720 rendered (the title's own; three runs) | 18.5 on average (16.2) | 53 |

The first starts at a new size translate shaders again (about 4,200 programs over two starts at 1280x720 here). The first of them stopped by itself about a minute into play: the title's own hang check, which ends the title when frames stall that long while shaders are translated. Start it again; `WINMAC_NO_HANG_WATCHDOG=1` turns that check off.

With FSR 4 the output size says more about the picture than the render size: 768x432 shown at 1664x936 is nearer to a 2560x1440 picture, and flickers less, than 960x544 shown at 1280x720, for about 3 ms less of an M5 Air's GPU time. `WINMAC_OUTPUT=1664x936 WINMAC_RENDER_SCALE=0.46` sets it (`PROFILE=steady-936p tools/macos/m5-air.sh play` on that Mac; the figures are in `tools/macos/profiles/steady-936p.txt`, from a made-up scene, not from play).

It changes the title's code at load (`crates/winmac-loader/src/resolution.rs`), at places built in for the supported build, or named by a **title profile**'s `[resolution]` in their place (`docs/asset-policy.md`). Every place is compared before anything is written: on another build the run says `resolution not applied` and the title keeps its own size. The section, every offset an RVA in the executable and every `bytes` what is there in your copy:

```toml
[resolution]
# The block that hands the saved output size to the screen size: 61 bytes of
# mov ecx,[rip+d] / mov eax,[rsi+w] / cmp / jne / mov edx,[rsi+h] / call setter / jmp /
# mov edi,[rsi+h] / mov ebp,[rip+d] / mov ecx,eax / mov edx,edi / call setter /
# cmp ebp,edi / je / mov cl,1 / call (the height changed).
output = { rva = 0x..., bytes = [...] }
pool_check = { rva = 0x..., bytes = [0x48, 0x3d, ..., 0x76, 0x01, 0xcc] }  # cmp rax, imm32 ; jbe +1 ; int3
divide = { rva = 0x..., bytes = [0xf7, 0xb7, ...] }                        # div dword [rdi + disp32]
padding = { rva = 0x..., bytes = [0xcc, ...] }                             # 15 or more int3 of padding
modes = [[1280, 720], [1664, 936], [1920, 1080]]                           # the title's display modes
```

The run checks that each place holds those instructions and compares every byte before it writes any; one that differs leaves the title as it is (`resolution not applied`, with the reason). The start-up lines say which profile was read (`title profile`) and what came of it (`resolution on: the title's output is 1280x720`).

### Upscaler routing and render scale (`WINMAC_UPSCALER`, `WINMAC_RENDER_SCALE`, `WINMAC_RENDER_SIZE`)

All three switches are off by default and apply pure in-place x86-64 guest patches at load time (`crates/winmac-loader/src/upscaler.rs`), so they work identically under both Rosetta and native ARM64/ARM64EC Wine:

- **`WINMAC_UPSCALER=fsr|metalfx|ffx|fidelityfx|own|title`** *(numeric aliases `7|6`; default off)*: Forces both copies of the title's upscaler picker to return type `6` (`own`/`title`, the title's own upscaler) or type `7` (`fsr`/`metalfx`/`ffx`/`fidelityfx`). On the Series X profile, setting `WINMAC_UPSCALER=metalfx` (or `fsr` / `7`) routes upscaling through WinMac's FidelityFX / MetalFX path (`WINMAC_FIDELITYFX_METALFX`); if neither `WINMAC_RENDER_SCALE` nor `WINMAC_RENDER_SIZE` is set, a render scale is automatically derived from `WINMAC_UPSCALER_MODE` (`quality` = `0.67`, `balanced` = `0.58`, `performance` = `0.50`, or `50%..99%`, defaulting to `0.67`) so the title does not assert at `1.0x` on init. Not measured on any Apple family yet.
- **`WINMAC_RENDER_SCALE=<0.2..2.0>`** *(default off)*: Sets an explicit render-scale multiplier for both the title's own upscaler and the FidelityFX path (scales above `1.0` lift the 1.0 upper clamp on the title's own path; render dimensions are capped at 3840×2160). When active, it takes precedence over `WINMAC_UPSCALER_MODE`. Not measured on any Apple family yet.
- **`WINMAC_RENDER_SIZE=<w>x<h>`** *(default off)*: Computes the exact scale for `<w>x<h>` relative to `WINMAC_OUTPUT` (requires `WINMAC_OUTPUT` and wins if both `WINMAC_RENDER_SIZE` and `WINMAC_RENDER_SCALE` are set). Not measured on any Apple family yet.

When `WINMAC_UPSCALER` or a custom render scale is applied without `WINMAC_OUTPUT`, the upscaler's divide-by-zero guard from `[resolution]` is installed automatically so lower render scales (such as `0.5` at 4K) cannot trap. Site offsets can be overridden via an optional `[upscaler]` section in a title profile (`picker`, `picker_copy`, `own_scale`, `own_scale_max`, `own_scale_clamp`, `ffx_scale`).

### Virtual-4K UI scaling (`WINMAC_VIRTUAL_4K_UI`)

- **`WINMAC_VIRTUAL_4K_UI=1`** *(default `0`, off)*: When `WINMAC_OUTPUT` sets a non-4K display mode (such as `2560x1440` or `1920x1080`), applies an atomic 14-site in-place x86-64 guest patch (`crates/winmac-loader/src/virtual_ui.rs`) that keeps Scaleform UI layout in virtual 3840×2160, rescales `Movie::SetViewport` into the physical output size (`Viewport::Scale = 3840.0 / width`), and converts pause-map cursor, hit-testing, world-unproject, and GPU picking coordinates between virtual 4K and physical output pixels. Works identically under both Rosetta and native ARM64/ARM64EC Wine. Site offsets can be overridden via an optional `[virtual_ui]` section in a title profile. Not measured on any Apple family yet.

**After adding replacement shaders, build WinMac again.** Shader sources (`<hash>.<stage>.hlsl`) in the folder `WINMAC_SHADERS_DIR` names are compiled only when WinMac is built, into `target/shader-replace`. Run `./setup.sh` again (finished steps are skipped) or `tools/macos/winmac.sh --version`, then start the game. A folder of compiled replacements (`.dxil` with their `.views` files) named by `WINMAC_SHADER_REPLACE_DIR` needs no build; give it as a `Z:\...` path, and name the programs to replace with `WINMAC_SHADER_REPLACE=<hash>,<hash>,...` (the launcher lists them by itself only from `shaders/replace`).

---

## 4. Mouse and keyboard

| Variable | Default | Effect |
|---|---|---|
| `WINMAC_KEYMAP` | `pc` | `legacy` brings back the older keyboard table |
| `WINMAC_MOUSE_PAD` | on | `0` turns mouse look off |
| `WINMAC_MOUSE_SENS`, `WINMAC_MOUSE_DEADZONE` | | Mouse look speed and dead zone |
| `WINMAC_STEER_RAMP` | on | A / D steering ramps to full lock in about 110 ms; `0` is instant |
| `WINMAC_STICK_DEADZONE` | `0.15` | A pad's stick dead zone |
| `WINMAC_PAD_RUMBLE` | `0` | `1` turns XInput rumble on |
| `WINMAC_PROMPTS` | `auto` with native DualSense input on Metal unless using Xbox layout | `playstation` for fixed symbols or `auto` for live keyboard, PlayStation and Xbox prompts on the supported build. Legacy `switch` selects Nintendo and `0` follows the keyboard fallback. Use `xbox` for original icons |
| `WINMAC_DUALSENSE` | `0` | `1` reads one DualSense via Apple GameController while present (native Metal only) |
| `WINMAC_DUALSENSE_FEEDBACK` | `1` | With native DualSense, `0` disables grip vibration and all trigger effects |
| `WINMAC_DUALSENSE_SPLIT` | `0` | Send low-frequency rumble to the left grip and high-frequency rumble to the right when both are available |
| `WINMAC_DUALSENSE_PULSES` | `0` | Preserve short grip vibrations between polls and during player startup. See [DualSense diagnostics](macos.md#dualsense-diagnostics) |
| `WINMAC_DUALSENSE_NOTCH` | `0` | `1` enables [experimental vehicle resistance on R2](macos.md#optional-vehicle-resistance-on-r2) with native DualSense feedback on the supported Series build |
| `WINMAC_DUALSENSE_SPEED_LIMITER` | `0` | With the notch enabled, `1` permits the [adaptive speed limiter](macos.md#optional-adaptive-speed-limiter) and its F10 switch. Changes driving controls. |
| `WINMAC_DUALSENSE_BRAKE` | `0` | With `WINMAC_DUALSENSE_NOTCH=1`, `1` enables the same stop on L2 for the [known heavy-brake effect](macos.md#optional-brake-resistance-on-l2) |
| `WINMAC_DUALSENSE_EFFECTS` | `0` | With the notch observer, enable game light and both triggers. With brake support, also recognize the second brake pattern. |
| `WINMAC_DUALSENSE_EARLY_BRAKE` | `0` | With notch, brake and effects enabled, [prepare L2 during the transition from throttle to braking](macos.md#optional-brake-resistance-on-l2). Experimental. |
| `WINMAC_DUALSENSE_BRAKE_RETRY` | `1` with early braking | Allows repeated short L2 pulls, a longer coast after sustained throttle and a second pair of brake curves. Set `0` for the original timing. Has no effect without early braking. [Check reverse transitions](macos.md#optional-brake-resistance-on-l2). |
| `WINMAC_DUALSENSE_USB_VOLUME` | `0` | `1` allows [temporary volume adjustment](macos.md#temporary-usb-volume) on a single compatible wired controller. |
| `WINMAC_DUALSENSE_USB_DETAIL` | `2` | `0` leaves samples unchanged. `1` (Standard) lifts quiet USB effects by up to 2.5×. `2` (Strong) raises this to 6× and rejoins Standard at 25% peak. Both grips share a peak follower with immediate attack and 40 ms decay. USB strength applies afterward. Ordinary rumble and triggers are independent. |
| `WINMAC_DUALSENSE_AUDIO` | `0` | Install the PadHaptics observer and default to USB playback. Muted or unavailable output falls back to ordinary vibration. |
| `WINMAC_DUALSENSE_MAP` | `0` | Enable the map camera callback and default to map gestures. |
| `WINMAC_DUALSENSE_TRACE` | `0` | Log per-second request counts and peak motor levels during feedback. See [DualSense diagnostics](macos.md#dualsense-diagnostics) |
| `WINMAC_DUALSENSE_LIGHT` | unset | With native DualSense, an optional six-digit RGB color, e.g. `2864ff` |
| `WINMAC_DUALSENSE_SWIPES` | `0` | With native DualSense, `1` sends D-pad presses for directional swipes |
| `WINMAC_DUALSENSE_GRIP` | `10` | Grip strength from 0 to 10 |
| `WINMAC_DUALSENSE_TRIGGER` | `10` | Trigger vibration from 0 to 10 |
| `WINMAC_DUALSENSE_BOOST` | `0` | Soft grip boost, 0 off, 1 light, 2 medium, 3 high |
| `WINMAC_DUALSENSE_RESISTANCE` | `20` | Vehicle stop strength, 0 off or 10 through 40 in steps of 5 percent |
| `WINMAC_DUALSENSE_ADAPTIVE` | `5` with effects, otherwise `0` | Outside-vehicle resistance from 0 to 10 |
| `WINMAC_DUALSENSE_LIGHT_MODE` | see below | 0 system, 1 game, 2 custom RGB, 3 off, 4 blue, 5 red, 6 amber, 7 white |
| `WINMAC_DUALSENSE_TOUCHPAD` | see below | 0 click, 1 map, 2 D-pad swipes, 3 both. Click always works. |
| `WINMAC_DUALSENSE_AUDIO_MODE` | `2` with audio | 0 off, 1 trace, 2 USB playback. Requires the audio observer. Invalid values select trace only. |
| `WINMAC_DUALSENSE_GAIN` | `10` | USB strength from 0 to 10 |
| `WINMAC_DUALSENSE_SPEAKER` | `0` | Enable the [wired trial](macos.md#wired-controller-speaker-trial) and its F10 controls. Trace reports controller sends and separate levels for the controller mix and scanner. |
| `WINMAC_DUALSENSE_CONTROLLER_SPEAKER` | `1` in the trial | Master switch for the wired speaker copy and test notes. |
| `WINMAC_DUALSENSE_SCANNER` | `1` in the trial | 0 disables only the scanner, 1 selects dispatch, 2 selects environmental radio and 3 selects automatic switching. |
| `WINMAC_DUALSENSE_SPEAKER_LEVEL` | `3` | Speaker copy gain from 0 to 10. Independent of haptic enhancement. |

Left click is the right trigger and right click the left trigger, each a full press.

---

## 5. Memory

| Mac | What to do |
|---|---|
| 16 GB | Nothing; the launcher applies `WINMAC_SET=16gb` (reads `tools/macos/sets/16gb.txt`: unused textures given up near the device's working set with `WINMAC_METAL_GOVERNOR=1`, shader containers kept on disk), a governor budget of 11.5 GiB (`WINMAC_METAL_GOVERNOR_GB`), a pass every 2 frames past its target with textures unused for 15 frames let go (`WINMAC_METAL_GOVERNOR_EVERY`, `WINMAC_METAL_GOVERNOR_AGE`) and `WINMAC_PACKET_REUSE=1`. Each set before the launcher wins; `WINMAC_SET=` leaves the set out |
| 24 GB | Nothing; the launcher sets a Metal budget of 45 % of memory and logs memory every 5 s |
| 32 GB | Nothing; as 24 GB |
| 48 GB and more | Nothing. If runs slow down partway, see [SLOW-RUNS.md](SLOW-RUNS.md) for the wire limit |

If memory is tight or textures turn to coloured noise:

| Variable | Effect |
|---|---|
| `WINMAC_METAL_TEX_MIP_DROP=0..3` | Leaves out the finest levels of large textures (saves memory, less sharp). Default 0 |
| `WINMAC_METAL_BLIT_SCRATCH=1` | Experimental, off by default. Skip the CPU clear between allocation and paired GPU copies for block-compressed formats and depth planes. Set to 0 if those copies show artifacts. |
| `WINMAC_METAL_BUDGET_GB=<n>` | Above this the device gives empty heaps back at once |
| `WINMAC_METAL_GOVERNOR=1` | Frees unused textures and trims idle upload/readback/rect staging buffer pools down to warm floors when the device nears its working set, and refuses a settings change that resets the frame with less than 1.5 GiB of room. The `16gb` set turns it on (`0` turns it off). Its line once a minute says how much of the use is outside the residency set: that part is counted, and no pass can free it |
| `WINMAC_METAL_BUF_HEAP_MB=<32..256>` | Size of each shared Metal buffer heap in MiB (default 256; 32 in the `16gb` set of this candidate). Smaller heaps empty and return to macOS sooner when pager steps or idle staging chunks are released |
| `WINMAC_TRIM_DEFER=1` | Experimental, off by default. With mip handles on the card, defer the submission-time cache check if the store is busy. After three consecutive deferrals the next check waits for the lock. Releasing a texture still enforces the cache limit. |

---

## 6. Picture and speed

| Variable | Default | Effect |
|---|---|---|
| `WINMAC_FIDELITYFX_METALFX` | `temporal` | `spatial`, `bilinear`, or `0` for the title's own upscaler |
| `WINMAC_FSR4` | off; AeroFrame.app: on once installed (M1 to M4 too, where it costs more GPU time) | `1`: AMD's FSR 4 upscales in MetalFX temporal's place, which keeps thin things such as wires whole in motion. Optional: AeroFrame.app's **Setup → FSR 4 upscaler → Install FSR 4**, or `sh tools/macos/fsr4/install.sh`, sets it up once ([tools/macos/fsr4/README.md](../tools/macos/fsr4/README.md)). Frame generation works with it as with MetalFX temporal. Needs 1920×1080 output |
| `WINMAC_FSR4_STRICT` | `0`; `1` in `profiles/m5-air-16gb.txt` | With FSR 4 asked for and its bridge missing or older than its source: `1` starts nothing and says why, `0` says so and lets MetalFX temporal upscale. In play, frames that MetalFX upscales in FSR 4's place are counted in the log and shown as `FSR off` on the frame-rate counter. |
| `WINMAC_MAC_PROFILE` | `auto` | The settings measured for this Mac, applied by every way to start the game (`tools/macos/mac-profile.sh`). There is one, `m5-air-16gb`: a MacBook Air M5 with 16 GB and 4 performance cores, and no other Mac takes it by itself. Whatever you set wins; an output size, a render quality, another upscaler or `RAYS` you choose leave out the lines that belong to the profile's own. `0`: none. What each line rests on: `docs/m5-air-optimizations.md`. |
| `WINMAC_FSR4_MODE` | `lite` | The FSR 4 model: `lite` (4.1.2 INT8 Lite), `lite-pixfix` (Lite with the port's pixelization fix), `full` (the 4.1.1 model), `full-exact` (the same with exact math), `full-lossy` (the 4.1.1 model on fewer frames), and with the port's v4.7 release `lite-rg` and `full-rg` (Lite and the 4.1.1 model on the port's reduced grid, which is lossy and not yet played here). The full models cost more GPU time |
| `WINMAC_SHARPNESS` | unset | 0 to 100 per cent: sharpens the temporal upscaler's picture (FSR 4 or MetalFX) in the copy that follows it, once a real picture. Unset: `WINMAC_METALFX_SHARPNESS`, else what the title asks for (none). "Sharpness" in the F10 menu changes it while the title runs and wins. Over 0, the window filter `metalfx` gives way to `cubic`, so that nothing is sharpened twice. |
| `WINMAC_SHADOW_DETAIL` | `0` | `1` low, `2` medium, `3` high: what is dark is lifted where the picture is drawn to the window, in real and made pictures alike. Of 255, medium makes 13 to 18, 51 to 63 and 128 to 133; black and white stay. "Shadow detail" in the F10 menu wins. |
| `WINMAC_SMOOTH_GRADIENTS` | `0` | `1`: in the draw to the window, real and made pictures alike, what the shadow curve and the scaling put between two 8-bit codes is spread over neighbours in a fixed pattern of one code, not rounded. No pass of its own. The title's picture has 8 bits already: its own steps stay. "Smooth gradients" in the F10 menu |
| `WINMAC_VIBRANCE` | `0` | `1` low, `2` medium, in that same draw: faint colours fuller by up to 20 or 40 %, warm ones half of it, greys and brightness as they are, no channel clipped. "Vibrance" in the F10 menu |
| `WINMAC_METAL_PRESENT_FILTER_EXPLICIT` | off | `1`: `WINMAC_METAL_PRESENT_FILTER` counts for this start whatever the F10 menu has saved for Window scaling (`profiles/clear-1080p.txt`). |
| `WINMAC_FSR4_STEADY_LIGHTS` | off | `1`: a light smaller than a pixel is weighed against its neighbours at the title's exposure before FSR 4 sees it (from PengVIn, GPL-3.0), so that distant lamps pulse less at night. Changes the picture: lamps are a little dimmer and wider. |
| `WINMAC_METALFX_FG` | `1`; `0` in `profiles/m5-air-16gb.txt` | Frame generation: `1` by MetalFX, `redstone` by [AMD Redstone](#amd-redstone), `0` off |
| `WINMAC_ANTI_LAG` | off | `1`: the title is held right before it reads the controller, the keys and the mouse, for as long as the picture would only lie around later. What you press is on the screen sooner; about one real picture in a hundred is lost where the graphics chip is the limit (worked out; up to four in a trial at 55 a second). `2` only measures, `3` does both in turn, ten seconds each. Also in the F10 menu (**Anti-lag**). The log has a line of it every 30 s. From HybridMac; not played on this Mac yet |
| `WINMAC_INPUT_FRESH` | with anti-lag | `1`: the controls are read at the moment the title looks, and not only every 8 ms. `0`: never |
| `WINMAC_ANTI_LAG_TIMES` | off | `1`: a line in the log for every picture shown, for whoever measures |
| `WINMAC_METALFX_FG_MARKS` | on | With the title's interface on a plane of its own, a small mark that moves over the world (a waypoint, a name) is drawn half way in the generated picture instead of where the last one had it. Everything else of the interface is the title's own, to the pixel. `0`: all of it as the title drew it. From HybridMac. |
| `WINMAC_REDSTONE_ROOT` | `~/Library/Application Support/WinMac/redstone` | AMD Redstone's folder, as `tools/macos/redstone/install.sh` made it |
| `WINMAC_FG_PICTURES` | 2x | `3` or `4`: AMD Redstone at 3x or 4x ([below](#2x-3x-and-4x)). F10 has it too |
| `WINMAC_REDSTONE_NEURAL` | `0` | On trial. `1`: with AMD Redstone, both networks run on the Neural Engine ([below](#on-the-neural-engine)). F10 has it too, and what it saved wins at a start, but over `profiles/city-1080p.txt`, which sets `WINMAC_REDSTONE_NEURAL_EXPLICIT=1` |
| `WINMAC_METALFX_FG_SPACING` | `1` on Apple family 10 (M5), `0` on other GPUs | Targets half the smoothed render interval, with feedback from actual drawable presentation times. Feedback starts at 46 ms per rendered frame and stops below 42 ms. Requests stay within 4–35 ms. A longer delay may increase latency or expose interpolation artifacts. `0` goes back to the fixed delay. On an M4 Max (#250) it held pacing at 50 ms / 20 fps, so other GPUs keep it off unless it is set to `1`. |
| `WINMAC_METALFX_FG_FALLBACK` | off | Set `1` to use the first drawable for the rendered frame when the second request fails during frame generation. This skips interpolation for that pair and lets the normal single-frame path refresh history. It does not shorten the wait for the second drawable. |
| `WINMAC_METALFX_FG_PASS_CAPTURE` | off | Set `1` to track render passes (`>= 640×360`) writing `Depth32Float[_Stencil8]` and `RG16Float` motion-vector targets so MetalFX Frame Generation (`WINMAC_METALFX_FG=1`) can run even when the title does not invoke FidelityFX (`K_TEMPORAL_UPSCALE`), such as RAGE `type 6`. Snapshots targets ahead of any overwriting pass (or during `present()` when intact). Distinct from `WINMAC_METALFX_FG_FALLBACK`. Not measured on any Apple family yet. |
| `WINMAC_METALFX_FG_REVERSE_Z` | auto | Optional `0` or `1` override for the reverse-Z depth convention inferred by `WINMAC_METALFX_FG_PASS_CAPTURE=1`. Pairs with `WINMAC_METALFX_FG_MV_SCALE` (`sx,sy`) if motion-vector scaling needs tuning. Not measured on any Apple family yet. |
| `WINMAC_METALFX_FG_PROJECT` | `1` | [Motion projection](#projected-frames) for the frame between two rendered pictures. Apple family 10 GPUs only: other GPUs keep MetalFX interpolation whatever this is set to. Requires frame generation. `0` goes back to MetalFX interpolation. |
| `WINMAC_METALFX_FG_UI_SPLIT` | off (on with `WINMAC_METALFX_FG_PROJECT=1`) | Opt-in, macOS 26+. Not measured per Apple family: on M5 (family 10) an FG-on run with it on by default was 0.8 fps slower, and each frame the HUD pass is not found restarts the interpolator's history. Decouples single-plane HUD composite splitting from `WINMAC_METALFX_FG_PROJECT` so native `MTLFXFrameInterpolator` receives a clean pre-UI `colorTexture` and post-UI `uiTexture` (`uiTextureComposited = YES`) on all Apple Silicon GPUs when the title blends its HUD onto the backbuffer in a final single-quad pass. Set `1` to enable (always on when `WINMAC_METALFX_FG_PROJECT=1`). |
| `WINMAC_METALFX_FG_CLEAN` | `1` | Motion-vector clean-up for frame generation |
| `WINMAC_METALFX_FG_TILED` | off | Set to `1` to share depth and motion validity across each 16×16 frame generation group. Helps when many vectors need repair. Can cost more when all are valid. Compare both paths with `swift tools/macos/tests/FrameMotion.swift --benchmark`. |
| `WINMAC_METALFX_FG_SAFE_MATH` | off | `1` preserves non-finite checks in the frame generation depth and motion snapshot shaders. Motion cleanup still follows `WINMAC_METALFX_FG_CLEAN`. |
| `WINMAC_METALFX_FG_PRESERVE` | `1` | With motion clean-up on, keep valid motion at vehicle edges and repair invalid vectors. Set `0` to widen foreground motion by one pixel. |
| `WINMAC_METALFX_FG_EDGE` | `1` | With projection and the colour guard enabled, repairs the slow side of a depth and motion boundary during fast-motion MetalFX fallback. Checks that the two motion-adjusted samples agree before replacing a generated pixel. |
| `WINMAC_METALFX_FG_GUARD` | `1`; `0` in `profiles/m5-air-16gb.txt` | MetalFX only. Reduce seams and duplicate outlines in generated frames when both rendered frames agree. Set `0` to disable this correction if fast-moving detail looks soft. |
| `WINMAC_METALFX_FG_HITCH_SKIP` | off | `1` bails out of real-frame pacing hold on moderate hitches (`>1.35×` EMA and `>50 ms`) and skips interpolation on severe hitches (`>2×` EMA and `>80 ms`) so slow frames do not compound into multi-frame stalls |
| `WINMAC_METAL_AMBIENT_RECIP` | on for estimated lighting | `1` computes the estimated lighting weights with reciprocals. Keeps all samples, with small rounding changes. Applies only to `WINMAC_AMBIENT=estimate`. |
| `WINMAC_METAL_AMBIENT_SHADE` | on for estimated lighting | `1` reuses reciprocals in the full-resolution estimated light pass. Keeps all 12 occlusion samples. Can be combined with `WINMAC_METAL_AMBIENT_RECIP`. |
| `WINMAC_METAL_AMBIENT_UNROLL_AO` | off | `1` unrolls all 12 occlusion samples using runtime spiral parameters (takes precedence over WINMAC_METAL_AMBIENT_OCCLUSION_UNROLL) to preserve texel selection. Compare output and timing with `sh tools/metal/ambient/run.sh ao-cached` or `ao` without cached depth. |
| `WINMAC_METAL_AMBIENT_LARGE_GROUPS` | on for estimated lighting | `0` restores 8×8 groups. The launcher uses 32×32 groups for native estimated shading when the pipeline supports 1,024 threads. Falls back to 8×8. |
| `WINMAC_METAL_AMBIENT_DEPTH_CACHE` | on for estimated lighting on native Metal | Set `0` to disable. Saves the 160×90 gather depths in a 56.25 KiB GPU buffer for the immediately following estimated lighting pass. Reuse requires the same depth texture and constants. Compiles two additional pipelines on first use and falls back to the original paths if unavailable. |
| `WINMAC_METAL_AMBIENT_TREE` | off; the M5 Air profile sets it | `1` sums the estimated lighting's 2,304 cells as a tree: 144 blocks of 16 and their quarters, opened where they are near a point. The light moves by 0.7 % at most at a pixel in twelve made-up streets by day and night (the image it is written to steps by 0.4 %). There, on an M5, the gather took 0.46 ms instead of 0.87 ms. Compare with `sh tools/metal/ambient/run.sh tree`. |
| `WINMAC_METAL_AMBIENT_PACK` | off; the M5 Air profile sets it | `1`, with `WINMAC_METAL_AMBIENT_DEPTH_CACHE=1` and Metal 4 submission: the pixels of blades, leaves and edges that no point stands for are listed and finished in a pass of their own, with the same result to the bit. In the same streets the shading took 0.45 ms instead of 0.55 ms: 0.29 ms less where grass fills the view, 0.02 ms more where there is none. |
| `WINMAC_METAL_AMBIENT_LEAN` | off; the M5 Air profile sets it | `1` runs the same sums of the estimated lighting with fewer instructions and waits: the spiral of the occlusion samples turned by constants, the scale of a pixel's direction worked out once, the cells' samples read four at a time, the mean shared out among a SIMD group. At 992x560 on an M5 the six passes took 1.60 ms instead of 1.87 ms in eight made-up streets; the light is the same but for a few pixels in 10,000, where an occlusion sample lies on the edge between two pixels. Compare with `TREE_SIZE=992x560 sh tools/metal/ambient/run.sh tree`. |
| `WINMAC_METAL_AMBIENT_CACHED_GROUPS` | off | With `WINMAC_METAL_AMBIENT_DEPTH_CACHE=1`, set to `1` to use 16×48 groups for cached shading only, falling back to 8×8 if unsupported. Overrides `WINMAC_METAL_AMBIENT_LARGE_GROUPS` only for that pass. |
| `WINMAC_METAL_AMBIENT_OCCLUSION_UNROLL` | on for M2 Pro | Unroll the 12 occlusion samples in cached estimated lighting with `WINMAC_METAL_AMBIENT_SHADE=1`. Set `0` for the original loop or `1` to try it on other GPUs. Compare with `sh tools/metal/ambient/run.sh occlusion`. On M5 Pro this changed four packed pixels in one synthetic scene and slowed two of the four scenes. Leave it off there. |
| `WINMAC_METAL_AMBIENT_UNROLL` | on for estimated lighting | `0` restores the compiler default. The launcher asks Metal to unroll the estimated lighting gather loop six iterations at a time. Keeps all 2,304 cells per point. |
| `WINMAC_AUDIO_STEADY` | on for native Metal | Retry a full spatial audio buffer at 1 ms intervals for up to 40 ms. Set `0` to return the error immediately. |
| `WINMAC_AUDIO_KEEP_STREAMS` | off | `1`: a sound stream the title lets go of stays open, as before 24 December. The title forgets the stream's objects without releasing them and in Wine each holds its stream: one long session ended with 146 streams open, their timer threads taking 15 % of a core. By default they now end with the stream. For comparing only. |
| `WINMAC_AUDIO_PATIENCE_MS` | off | `1000`: the title's request for a new sound output, made when one period is more than 100 ms late, is put off until the output has taken nothing for a second, so a short stall is not also a crackle and a 100 ms silence. An output that is really gone is still made anew. Title 1.0.2.1 only. From Silica 919c839, where it is on. Not played here yet. |
| `WINMAC_AUDIO_PRIORITY` | on for native Metal | The title's mixer thread on macOS's real-time policy and the audio decoder threads at high priority. With `WINMAC_PROCESS_PRIORITY` it keeps the mixer at its 187.5 blocks a second while other programs load every core. `0` turns it off; `WINMAC_AUDIO_RT=0` keeps the mixer off the real-time policy. |
| `WINMAC_PROCESS_PRIORITY` | on for native Metal | The process above normal priority and out of the efficiency mode, so other programs' work does not hold its threads back. `0` turns it off. |
| `WINMAC_FAULT_PRIORITY` | off (in turns in play: no shorter frame; Rosetta only) | Rosetta hands every page fault of the process to one thread of its own, which macOS ranks at 31, below the title's job threads (40 to 49): a write to memory WinMac guards can then wait until one of those gives its core up. `1`: that thread runs ahead of them (rank 63, not real-time). Measured on this MacBook Air M5 beside 14 busy threads, not in the title: a fault took 626 to 643 µs on average, one in a hundred over 9 ms, 162 ms at most; with the switch 18 µs, 21 µs and 0.09 ms. Alone it is 33 µs either way. The title has 550 to 630 faults a second here. In the title upstream found no change of the frame rate (#625, one evening on an M5 Pro); 43 minutes with it on this Mac had no turns without it, so they say nothing of its worth: `WINMAC_METAL_LIVE_AB=fault:32` with the switch itself unset compares it. `tools/macos/tests/fault-priority.sh` shows the difference on your Mac. |
| `WINMAC_AUDIO_DIAG` | off | `1` logs mixer timing, opened spatial streams, full buffers, failures and maximum retry time. `mixer_hz` under 187 in an `audio diag` line means the title's mixer made fewer blocks than play in that time (heard as stutter). With the Wine built by `setup.sh`, a `winmac_coreaudio: stream ... ran dry` line says how often the output buffer had less than CoreAudio asked for. Run `python3 tools/macos/underrun-summary.py < run.log` to count reported underruns. Wine omits quiet intervals, so the report count cannot tell you how long the run lasted. |
| `WINMAC_SLEEP_DIRECT` | on for native Metal | For sound that stutters while the CPU is busy. Wine yields before every `Sleep`, and on macOS a yield with every core busy can hold a thread back for a 10 ms scheduler quantum: the title's mixer paces its 5.33 ms blocks with `Sleep(2)`, which then took exactly 10 ms again and again. `1`: a timed `Sleep` of any of the title's threads waits without the yield, and `Sleep(0)` on its audio threads returns at once. `0`: Wine's own `Sleep`. `audio`: its audio threads only (the mixer's pacing thread is not one of them, so this was not enough). With 12 busy processes beside the game on an M5 Pro the mixer made 178 blocks a second on average (101.8 at worst) without it and 187.5 (186.0 at worst) with `1`. `WINMAC_FRAME_WAITS=1` shows the sleeps: `asked` and `latest ... over` |
| `WINMAC_AUDIO_OUTPUT_RT` | off | `1`: the thread that writes each 10 ms period to the output device goes on macOS's real-time policy, as the mixer is. Not measured to help yet |
| `WINMAC_AUDIO_CUSHION_MS` | off | `1` to `100`: playback of the title's output stream waits at its start, and after it ran dry, until that many milliseconds are held, and the buffer is that much longer. Adds that much latency. For Macs whose log shows `ran dry` lines again and again; not measured to help yet. Needs the Wine built by `setup.sh`. |
| `WINMAC_METAL_ERROR_ENCODERS` | `0` | Set to `1` to log faulted encoders. Compute notes show depth copy modes and direct or indirect pipeline handle changes followed by @ and a command stream word offset. Notes are length limited. An encoder can contain several programs. |
| `WINMAC_METAL_RETINA` | `1` | Draws at the display's own pixels. `0` if you get a black window |
| `WINMAC_METAL_PRESENT_FILTER` | `nearest` (`cubic` in the M5 Air profile) | How the picture is scaled to the window: `linear`, `cubic` (Catmull-Rom held between the nearest texels, so no halos; 0.23 ms of an M5 Air's GPU over `nearest` from 1280x720 to 2560x1440, no memory) or `metalfx` (sharpens; 0.67 ms and 29 MiB). Where Metal makes no scaler, or the window is smaller than the picture, `metalfx` scales as `cubic` does; the log's `window filter metalfx:` line says which. A filter chosen in the settings menu (F10) is kept in `settings.ini` and wins over the profile's. With any of the three the interface's plane (3840x2160 whatever the output size) is scaled smoothly too |
| `WINMAC_METAL_ASPECT_16_9` | `1` | **Graphics → Aspect ratio** applies on the next launch. **Fit 16:9** keeps the picture centered in windowed and fullscreen modes with black bars where needed. **Stretch to fill** (`0`) uses the entire window, which can distort the picture. |
| `WINMAC_METAL_FPS_OVERLAY` | on | `0` hides the counter; `WINMAC_METAL_HUD_SCALE=1..6` sizes it. Row 1 shows CPU %, RAM footprint, and macOS thermal pressure `HEAT 0–4` (`0` nominal, `1` moderate, `2` heavy where GPU clocks may throttle, `3` trapping, `4` sleeping; transitions are logged as `winmac_metal: thermal pressure level N (<name>)`) |
| `WINMAC_METAL_NO_APP_NAP` | `1` | Keeps macOS App Nap away from the game's process only |
| `WINMAC_METAL_CPU_TIMES` | unset | Set to `1` for five-second bridge reports. GPU intervals include MetalFX and presentation; “no start time” is the part of the busy time of command buffers Metal gives no start for (FSR 4's), counted from the end of the one before. “Before commit” is the part of idle time before the CPU submitted the next buffer. Pacing and loading can contribute. Scratch savings count cumulative requests, not resident memory. Unset to disable. |
| `WINMAC_METAL_STATS` | unset | Set to `1` for five-second Rust-side `metal cpu breakdown` lines alongside `metal frame summary` (leaving `metal frame summary` unchanged): per-frame queue CPU phases (`exec`, `bitmap_ms`, `sync_ms`, `sub_ms`, `shadow_ms`, `up_full_ms`, `up_un_ms`, `resolve_ms`, `comp_ms`, `reap_ms`, `sub_wait_ms`, `present_wait_ms`) and per-window frame-time percentiles (`p50_ms`, `p95_ms`, `p99_ms`, `max_ms`, `over_100ms`), plus write-watch `take_many` and placed-view cache sweep timing. Summarized by `BUCKETS=1 tools/macos/score-bench.sh` (or `--buckets`). Zero overhead when unset. |
| `WINMAC_PROFILE` | unset | `<file>`: what the process's threads do, sampled from inside, with the title's own addresses (Instruments sees only Rosetta's). `WINMAC_PROFILE_AFTER`, `_FOR` (seconds) set the window, `_MS` the period, `_RISK` how many threads a minute may be lost for each that faults often. `tools/macos/symbolize-profile.sh <file>` names WinMac's functions. `evaluate.sh` takes 90 s of it after the GPU profile. |
| `WINMAC_METAL_LINEAGE` | unset | `<file>[@<s>[,<s>…]]`: writes down what every pass of eight frames reads and writes, from each of those seconds after the start, to `<file>.1`, `.2` and so on. `python3 tools/metal/lineage.py <file>.1` names the programs whose results nothing reads. A diagnostic: the frames written down are slower. Each dispatch is noted with its root constants and a hash of what its buffers of up to 64 KiB hold, so the reader also names programs that do again what an earlier frame did on unchanged inputs. |
| `WINMAC_METAL_GPU_TIMES_AFTER` | unset | `<s>[,<s>]`: `WINMAC_METAL_GPU_TIMES` measures only from that many seconds after the start, for that many (Metal 4 submission only). The rest of the run is played without its cost; the log says where the profile starts and ends |
| `WINMAC_METAL_GPU_TIMES_HEAVY` | unset (`60000,20` in `evaluate.sh`) | `<dispatches a second>,<s>`: after the window of `WINMAC_METAL_GPU_TIMES_AFTER`, a scene with that many dispatches a second over five seconds opens the profile again for so long (60 s at most), twice at most and five minutes apart. Needs `WINMAC_METAL_CPU_TIMES=1` |
| `WINMAC_PAGER_ELASTIC` | `1`; this candidate's launcher: `4` | How the title's streaming budget follows the device's memory. `1`: 64 MiB less every five frames with the use over the governor's target at all, back only with 256 MiB free. `2`: only past a quarter of the room above the target for a second, the unused part first, and back with any room; in play it took the budget under what the title held, and the title stopped at its breakpoint (twice on 20 December). `3`: a cut never goes under the most the title held in the last minute and 256 MiB more; refused near its budget, the title gets 64 MiB more a second unless the device is past its limit (`crates/winmac-gpu/src/pool_budget.rs`). `0`: the title's own budget stays. Changes are logged (`streamed memory: the title's budget`). Not measured in the title `4`: rule 3, and with less than 128 MiB between the budget and what the title holds the budget goes up at once instead of after a refusal, unless the device is past its limit (after upstream's rule, #336). Replayed on the recorded sessions, not played. |
| `WINMAC_DXIL_IDLE_S` | off; M5 Air profile: `120` | Seconds after which the translated code of a shader that no pipeline was made from is given back (263 MiB at the end of a session before, 0 in 276 minutes with it); the next pipeline reads it from disk again. Needs `WINMAC_SPILL_SHADERS=1` (the 16 GB set has it) |
| `WINMAC_ARENA_STEP_MB` | `32` | On trial. `16`, `8`, `4`, `2` or `1`: streamed memory is made and given back in steps of so many MiB. A step stays in memory whole while one page of it is used, and the title's thread stood 23 to 37 ms for one of 32 MiB in play. But smaller is not surely less: in a made-up drive with `WINMAC_PAGER_PACKED=1` and 1.73 GB in use, steps of 8 held 150 MB less, 50 less or 270 more than steps of 32, by how the title's sizes are guessed, and 5 to 13 times as many steps came and went. After Silica |
| `WINMAC_ARENA_AHEAD` | off (played 23 December: no difference shown) | `1`: the next 32 MiB of streamed memory are made before a hand-out needs them, on a thread of their own, and up to two empty steps a half stay. Without it the title's thread that asks makes them, its lock held (38 to 50 ms each in play). Up to 128 MiB more stand committed |
| `WINMAC_DSTORAGE_NOCACHE` | off (played 23 December: no difference shown) | `1`: the title's streamed files are read past macOS's file cache, which on a 16 GB Mac takes memory the title then waits for. Reads are made in pieces of 1 MiB at most: of longer ones macOS keeps all but the end. A part read twice comes from the disk twice. Needs the bridge of the same build (ABI 39) |
| `WINMAC_PAGER_PACKED` | off; M5 Air profile: `1` | `1`: a streamed block takes the 64 KiB pages it was asked for, wherever they are free, not a power of two of them aligned to its size. The title never sees the pages past its own, but on Metal the memory they lie in is wired whole. No block runs over the edge of a 32 MiB step. In play on a 16 GB M5 Air about 2.9 GB stood committed for 1.95 in use. In a made-up drive with 1.73 GB in use, 2.16 to 2.19 GB stood committed for 2.66 to 2.87, by how long the chunks are; what the title's come to is not known yet. Cannot take turns within a session: `python3 tools/macos/streaming-load.py <log> <other log>` compares two at like loads of streaming. The pager's 5 s line says what these pages come to, on and off |
| `WINMAC_PAGER_SLOT_REST` | on | A freed slot of a shared streaming page rests until the storage reads still writing it have landed, so that a new texture never gets memory an old read is about to fill (skuza-oss/vodka#4232). `0`: slots handed out again at once, as before. Tested with no Wine by `tools/macos/tests/pager-native.sh`. |
| `WINMAC_KEEP_SMALL_CATEGORIES` | on | When the title's streaming budget is lowered, its categories of 16 MiB or less keep the title's own budget (upstream #3895, as AMER v5.2.5 carries it: small categories such as the world map must not starve). `0`: every category in the pool's ratio, as before. |
| `WINMAC_METAL_STALL_WATCH` | off; `play-logged.sh`: `250` | `<ms>`: where nothing is committed to the GPU for that long, one line with the threads that ran, page-ins, decompression and bytes read meanwhile. Threads are read, not stopped |
| `WINMAC_METAL_FRAME_TIMES` | on (launcher) | `1` logs every frame's length, one line in five seconds, for percentiles over a whole run (`tools/macos/ab-report.py`) |
| `WINMAC_METAL_VIEW_CENSUS` | off | `1` logs, once a minute while it changes, which render targets are ever viewed in a format other than their own. Every target is made so that it can be, and an M5 then does not compress it. At the sizes rendered here that is worth little (`tools/metal/target-compress/README.md`), so there is no switch to leave it out. Changes nothing itself |
| `WINMAC_METAL_BUFFER_CACHE` | `1` | Keeps buffer view entries per recording thread while nothing moves; `0` off |
| `WINMAC_METAL_CANONICAL_SPANS` | off (the launcher turned it on from 16 to 18 Dec 2026) | `1` routes buffer lookups and GPU page-table entries inside owned multi-wrap spans through the canonical owned `MTLBuffer`, meant to fix disappearing and reappearing geometry. With it on and `WINMAC_METAL_LAZY_RESIDENCY` on (whose 32 MiB steps make those spans), the water showed sharp black squares for a frame at a time, 64x64 render pixels each; they went away with this off alone |
| `WINMAC_HANDLE_FIX` | off | `1` enables the supported build's instance handle-table guard and bounded-lookup fix (adapted from earlier GPL-3.0-or-later projects, see NOTICE) to prevent multi-core frame freezes where the emptier loses finish-job counts or a view lookup probes forever. Not measured on any Apple family yet. |
| `WINMAC_ATOMIC_NATIVE` | off; this candidate's `evaluate.sh`: `1` | `1`: programs whose 64-bit image atomics are all minima or maxima that ask for no old value (485 alpha prepasses and the hair's 2) use the GPU's own atomics instead of lock loops. Apple family 9 and newer, native Metal backend. Only those programs are translated again. Checked on an M5 with no Wine (`tools/metal/atomics64/run.sh`): every texel right, 2 to 8 times quicker than the locks. `WINMAC_ATOMIC_UMAX=1` is not needed with it, and alone is 4 times slower where the lanes of a wave hardly meet. |
| `WINMAC_METAL_SMALL_ATOMICS` | off, experimental | `1` keeps the R8_UINT and R16_UINT textures the title's programs write (two dimensions, one sample) as R32_UINT, the format Metal's texture atomics need; without it marks made there with atomic operations are lost. In this title that is one mask: the alpha prepasses mark in a quarter-size R8_UINT texture what glass and other see-through surfaces cover, and `CS_RayBudgeting_Cull_RayBinning` gives fewer reflection rays, or none, to what is behind them. Without the marks it plans the full number. With `RAYS=0`, where no ray is traced, only the plan changes. Views, targets, clears and copies are translated; a view in another format of the same texel size is refused and logged; `WINMAC_TEXTURE_BACK` does not take such a texture. Each takes 4 or 2 times the memory. No shader is translated again. Not run in the title yet. |
| `WINMAC_METAL_BARRIER_TRACK` | off | `1`: between the dispatches of a Metal 4 submission, the title's compute barriers (about everything) and those the bridge adds at a change of pipeline are left out, and one goes ahead of each dispatch whose memory a dispatch before it touched: read after write, write after read, write after write, the arguments of an indirect one. What a dispatch may touch is told by its program, its root views and its tables' descriptors; what cannot be told counts as everything. Barriers for draws, copies and clears stay. `sides`: only in side B of `WINMAC_METAL_SIDES`. `tools/macos/tests/bar-track.sh` tests the hazards on the GPU. The Metal 3 path is as before. |
| `WINMAC_METAL_BARRIER_TABLES` | unset; `evaluate.sh`: `target/barrier-tables.txt` when there | A file of compute programs, 16 hex digits a line, that take every table descriptor from a place their metadata lists (`tools/metal/fixed-tables` makes it from a folder of shader containers). `WINMAC_METAL_BARRIER_TRACK` takes any other program with tables to touch all memory: nothing at run time tells a program that computes the place from one that does not. |
| `WINMAC_MTL4_DRY_SPLIT` | off | `1`: while the GPU has nothing to run, a Metal 4 submission is committed in pieces, between two encoders, instead of once all of it is encoded. The order of the work, the barriers and the serial a submission is known by stay the same. In a 91-minute session on a 10-core M5 the GPU stood still 4.6 ms a frame, most where the CPU was full and encoding slow. `sides:<seconds a turn>,<start>,<length>[,on]` compares the two in one session (`sides.py --split`); `test` splits everywhere, for tests. The `gpu busy … idle` line says how much of the idle time passed `while encoding` and how many pieces were `split` off. |
| `WINMAC_METAL_FAST_BUFFERS` | off; M5 Air profile `1` | `1`: a descriptor slot of a constant buffer, or of a raw or structured view of a placed buffer, is made from its record alone, and each thread keeps where it found the title's memory instead of asking under one lock. `verify`: the usual way writes, and the log counts slots this one would have written otherwise (slower; for a check). Needs `WINMAC_VIEW_INLINE=all`, which the launcher sets. 0.81 ms a frame less in play on an M5 Air (95 % 0.38 to 1.24); 23 to 75 % less thread time a slot. After ViciousSquid's fork (`c95e037`). In `sides:<turn>x<other>,...` the sides trade places in every B turn of `<other>` seconds, for a comparison beside six of doubled lengths |
| `WINMAC_METAL_LEAN_SYNC` | off; M5 Air profile `1` | `1`: the threads that mirror the title's descriptor slots share no lock while they do it. Which wraps of memory a heap's slots name is kept in the heap as bits, not in one table for the process; the typed view a slot keeps alive is kept by the slot; where a wrap lies is found in a table read without a lock; and the textures streamed by handle are known in 64 parts, not under one lock. What the slots hold is the same. On an M5 under Rosetta, a made-up city frame of 84,000 slots took the four threads 5.8 ms for 10.2, and 10.1 for 19.3 beside six busy threads; In 46 minutes of play on a 16 GB M5 Air: 0.87 ms a frame less (95 % 0.44 to 1.29), 1.19 at a turn's P95. `sides:<seconds a turn>,<start>,<length>[,on]` compares the two in one session (`python3 tools/macos/sides.py --lean <log>`). |
| `WINMAC_METAL_UPLOAD_AHEAD` | off | `1`: textures the title changed in memory are read and converted by the helper threads before the submission that shows them, not while it is encoded. In 28 minutes of play on an M5 Air at 1280x720, 0.77 ms a frame less (95 % 0.05 to 1.50), 1.54 at a turn's P95; in 46 minutes more 0.34 longer (-0.25 to 0.93), so no gain is shown. `sides:...` as above (`sides.py --ahead`). |
| `WINMAC_METAL_HELPER_PRIORITY` | off | `1`: the threads a submission waits for (descriptor and texture helpers, three each, the one that mirrors descriptors ahead, and the one that tells the title the GPU is done) run at the submit thread's priority, ahead of the title's recording threads. At normal priority they stood behind those once the CPU was full. On an M5 Air beside eight or nine busy threads: a frame's descriptor passes 5 ms for 7.4 to 9.6, uploads 1.9 for 2.6; next to nothing beside five. In play no difference (-0.02 ms a frame, 95 % -0.45 to +0.41). `sides:` compares within one session (`sides.py --helper`). |
| `WINMAC_RECORD_PRIORITY` | off | `1`: a thread of the title's that records command lists, and that the title left at normal priority, runs at the highest below real time from its first list on: the title's render thread waits for those lists. From Florida Driving Sim, whose one drive on another Mac was 4.8 ms a frame shorter with it. Not measured here; the helpers' priority, a like idea, made no difference on this Mac. `sides:<seconds a turn>,<start>,<length>[,on]` compares within one session (`sides.py --recorder`). |
| `WINMAC_LIST_PRIORITY` | off | On trial; `1` in `profiles/city-1080p.txt`. `1`: a thread of the title's that has begun 200 command lists runs at macOS's priority 45 from then on, unless the title or WinMac placed it higher or below the usual; every other thread keeps its own. `sides:10`: on and off by turns of 10 s, for a comparison within one session. After ViceMac, which reports more frames in the city under Rosetta from two different sessions; not measured here |
| `WINMAC_EFFECTS_AT_SOURCE` | off; M5 Air profile: `1` | `1`: with depth of field and heat haze off, the title itself leaves their passes out, where before it recorded them and the GPU ran them with shaders made empty. The picture is the same. Only where the executable has the expected bytes; else the log says so and nothing changes |
| `WINMAC_LEAN_SHADERS` | off; M5 Air profile: `1` | `1`: Metal reads a shader's library from its cache file, mapped, not from a copy in memory; macOS can drop such pages and read them again. 1,000 libraries took 9 MiB for 245 in a test on an M5 |
| `WINMAC_WATCH_QUIET` | off | On trial. `1`: the layer's own write to memory that is not guarded takes no lock. Fewer waits between threads by Silica's measurement, no more frames |
| `WINMAC_PIN_TABLES` | off | On trial. `1`: tables of descriptors stay wired while a list uses them, instead of being looked up for each. Some 50 MB more wired by Silica's measurement |
| `WINMAC_RECORD_LIMIT` | off | `<5 to 7>`: no more of the title's recording threads than that work at the same time; tasks still start in the title's order. `WINMAC_SUBRENDER_WORKERS=8` was measured on an M5 Pro; a Mac with four performance cores may do better with fewer: `5` in play on an M5 Air made the slow frames 2.5 ms shorter (P95, 95 % 1.1 to 3.9) and the mean no better (+0.52, -0.10 to +1.15); a second session showed neither (+0.09, -0.85 to +1.03), so the M5 Air profile leaves it out. `<n>:sides:<seconds a turn>,<start>,<length>[,on]` compares within one session (`sides.py --record`; `--pair` with the switch above). A line every 5 s says how long tasks waited for a place. Not together with `WINMAC_SUBRENDER_LPT` or the phase splits. |
| `WINMAC_TITLE_ASYNC_COMPUTE` | the title's own | `0` with `WINMAC_SUBRENDER_WORKERS=5`: five recording threads without the title's second queue. For comparisons only; with six to eight threads the queue is always off (`docs/macos.md`). |
| `WINMAC_FENCE_WAIT` | off | `1`: the title's loop that waits for the GPU to write a fence sleeps until WinMac has written one (1 ms at the longest, then the loop looks again as always). The loop is written for a processor instruction that waits (`mwaitx`), which there is none of here, and kept a whole core busy. The loop is told by its code; any other sleep is as before. `sides:<seconds a turn>,<start>,<length>[,on]` compares the two in one session (`sides.py --fence`). A line every 5 s says how long it slept. |
| `WINMAC_METAL_HEAP_EARLY` | off | **Slower in play on an M5 Air:** 1.06 ms a frame more (95 % 0.18 to 1.94), though the submission's own part fell. `1`: descriptor slots the title writes are mirrored by a thread of their own as its lists close, not all of them by the submission that needs them (needs `WINMAC_HEAP_REPORTS=1`, the default on Metal). `sides:<seconds a turn>,<start>,<length>` compares the two in one session (`sides.py --heap`); `,on` after it leaves it on from the window's end. |
| `WINMAC_METAL_AMBIENT_HOLD_DEPTH` | off; `evaluate.sh`: `1` | `1`: the estimated lighting's pass over reflections takes the depths at its 160×90 points from a small pass ahead of it, not four from the depth texture at every pixel: the same picture (M5, 864×486: 0.26 to 0.19 ms a pass). Metal 4 path only. |
| `WINMAC_MTL4_FX_MARKS` | off; `evaluate.sh`: `1` | `1`: a command buffer with FSR 4 in it that is done more than 0.5 s after its commit says how long the GPU was before, in and after FSR 4. |
| `WINMAC_METAL_SIDES` | off; `evaluate.sh`: `16,300,1792,on` | `<seconds a turn>,<start>,<length>[,on]` (`on`: side B from the window's end): in that window the compute barriers take turns between `WINMAC_METAL_SERIAL_COMPUTE` as set (A) and `WINMAC_METAL_SIDES_SERIAL` (B, `0` unless set), in the order A B B A; `python3 tools/macos/sides.py <log>` gives the difference with its 95 % interval. |
| `WINMAC_METAL_NATIVE_LOD_BIAS` | on for Apple family 10, off for others | The samplers' level-of-detail bias as the title asks for it, through Metal's own sampler (macOS 26). Apple family 10 dropped it before v0.1.14: textures were softer than meant. On an M5 a full-screen layer of six textures takes 0.23 ms without a bias, 0.35 at -1.0 and 0.55 at -1.5; no memory. `0` on Apple family 10 is the bias dropped, as before (upstream's `0` there is a software bias, with every shader converted again). The M5 Air profile has it on since 24 December. With the title's own -0.5 and -1.5 and its 4x and 8x anisotropy, six textures over a full 768x432 layer take 0.02 to 0.2 ms more |
| `WINMAC_SECOND_LODBIAS` | off | `half` or `full`: adds half or all of the second level-of-detail bias of the title's samplers to the first. The console's GPU adds both, D3D12 knows only one, so the second is left out. The log says each value the title asks for (`the title asks for a second level-of-detail bias`); where it says none, the switch changes nothing. It can make textures finer and take GPU time; single textures the console leaves out get it as well. No shader is translated again. After HybridMac cdd757f1 |
| `WINMAC_METAL_ANISO` | unset | An experiment: `1` to `16` is the maximum anisotropy of every sampler heap entry the title filters anisotropically; linear, point and depth samplers stay as they are. No memory and no shader translated again; the log tells each value the title asks for. On an M5 a full-screen layer of six textures at a grazing angle takes 0.056 ms at `1`, 0.20 at `4`, 0.31 at `8` and 0.42 at `16` (with a bias of -1.0: 0.06, 0.22, 0.46 and 0.68). |
| `WINMAC_FSR4_MTL4_INLINE` | on | FSR 4 encoded in line on the Metal 4 command buffer. `0`: a Metal 3 command buffer between two shared events, which now and then never completed and stopped the frame for 4 s. |
| `WINMAC_METAL_BARRIER_AFTER_PIPES` | off | Comma-separated compute shader hashes after which Metal emits a targeted compute memory barrier. Pairing `WINMAC_METAL_SERIAL_COMPUTE=0` with `WINMAC_METAL_BARRIER_AFTER_PIPES=d511f57ab09c0a90` (the exposure histogram clear) replaces whole-frame direct-dispatch pipeline barriers with one targeted barrier per frame. Not measured on any Apple family yet. |
| `WINMAC_METAL_HEAP_FIT` | `first`; this candidate's launcher: `best` | `best` places a streamed texture in the heap whose largest free run it fills best, in place of the first that can take it: 97 to 135 MiB less in heaps on average, 144 to 160 at the peak, in a churn like a session's (`tools/macos/tests/texture-heaps.sh`), for 2 us more a texture. Not measured in the title |
| `WINMAC_METAL_HEAP_COMPACT` | off; on in the M5 Air profile since 30 December | `1`: streamed textures lie in heaps of their own, and a thread empties the heap with the least in it, one after another, while they leave more than 96 MiB unused in all: its textures are copied on the GPU to heaps that have room, a few a frame, and their handles show the copy as after any change of their levels. A heap is resident whole and goes back only when it is empty; a few long-lived small textures kept each one. In a churn with a played session's textures and lifetimes 404 MiB unused become 95 for 0.4 MiB moved a second. No new heap is made for a move, no level is dropped. Every 30 s the log says what was moved (`streamed textures' heaps`). Needs `WINMAC_MIPS_ON_CARD`. Not measured in the title |
| `WINMAC_METAL_STAGING_FIT` | off; on in the M5 Air profile | `1`: a part of a texture upload takes 2 MiB of staging memory first in place of 8, a streamed level a used buffer of about its size in place of a new one, and what lay idle for 90 frames goes back. The same bytes are uploaded. The log's `metal staging memory` line has what stands |
| `WINMAC_METAL_TEX_HEAP_CACHE` | off | `1` caches full private texture heaps so `alloc_private_texture` skips redundant `maxAvailableSizeWithAlignment:` scans until a heap texture is released, and allocates new heaps outside `tex_heap_lock` |
| `WINMAC_METAL_SYNC_SCRATCH` | off | `1` reuses empty descriptor vectors on each recording thread, up to 640 KiB per thread |
| `WINMAC_METAL_THERMAL` | on for native Metal | Thermal pacing for fanless Macs. While macOS reports a serious or critical thermal state, the title's frames are held to `WINMAC_METAL_THERMAL_FPS` (default 30, 10 to 120) by waiting before each present. The cap eases in and out over about 20 frames and lets go after 20 s at fair or nominal. The counter's second row shows `heat 30` while it holds, and the log has a `winmac_metal: thermal state` line at each change. Frame generation still makes a frame between every two. The render scale is not changed: changing it while the title runs resets its frame, which needs 1.5 GiB of room the 16 GB budget does not leave. `0` turns it off. |
| `WINMAC_PROCESSOR_LINE` | on | The log has a line a minute of what the processor did for the game: cores in use, the share of that time on the fast cores and the clock of both kinds, instructions a picture, and the eight threads that took most. Instructions a picture tell more work from a slower Mac: the same work is the same number, however hot it is. One reading a minute of 0.2 to 0.5 ms on a thread of low rank, nothing is changed by it. `0` turns it off |
| `WINMAC_GPU_HELD` | on | The log has a line whenever what holds the GPU's clock over a minute of load changes, as macOS' power controller names it. `FAST_DIE` is the heat of the processor's fast cores: Silica saw the GPU give way to it after some starts of an M5 Mac (48.5 ms a frame against 40.6), until the Mac was restarted. A reading every 5 s (0.5 ms), nothing is changed by it. `0` turns it off |
| `WINMAC_GRAPHICS_PRESET` | unset | From the WinMac-16GB fork, supported build only. `inspect` logs the title's settings block; `cap` holds the title's frame rate at 30 and turns motion blur off; `shadows` adds shadow reductions; `low` adds global illumination, reflections, volumetrics, water, trees, particles and shorter grass and detail distances; `ultralow` (or `lowest`) shortens them further. Written into the settings block each time `frame_settings_mgr_apply` commits it (`crates/winmac-game/src/graphics.rs`). Not measured in this tree |
| `WINMAC_TITLE_SET` | unset; `fidelity-720p` profile: the console's own levels | `name=value,name=value+name=value`: fields of the title's settings block (`crates/winmac-hle/src/title_fields.rs` lists them), written at every apply over `WINMAC_GRAPHICS_PRESET`. A field whose place holds no value of its kind is left alone. `WINMAC_TITLE_DUMP=1` logs what the title chose. |
| `WINMAC_TITLE_TRIAL` | off; `evaluate.sh` with `TRIAL=1`: `16,300` | `<seconds a turn>,<start>`, for measuring only: from `start` seconds on, each part of `WINMAC_TITLE_SET` (between commas) is on for the middle two turns of four, one part after the other, and `tools/macos/title-trial.py <log>` says what each costs the GPU and the frame. The title takes such a change at once as it does from its own menu; a part it reads only with a new world shows no cost. |
| `WINMAC_OUTPUT_SIZE=<w>x<h>` | unset | From the same fork: the UI memory pool sized for that output (72 MiB at 1280x720 against the Series S's 82) and, with a preset, the settings block's output fields. Applied only where `WINMAC_OUTPUT` made the output that very size; otherwise it says so and changes nothing |
| `WINMAC_RENDER_SCALE=<0.25..1.0>` | unset | From the same fork: the internal render size as a part of the output, on the render-size detour `WINMAC_UPSCALER_MODE` uses, winning over it. Never larger than the title's own size (two thirds a side on the Series S profile), never under 34 % (MetalFX temporal upscales by 3 at most) |
| `WINMAC_SKIP_PROBE_RESOLVE=1` | off | From the same fork: with `WINMAC_AMBIENT=estimate`, the screen probes' temporal resolve is not dispatched; the estimate replaces its light image and its own passes still run |
| `WINMAC_SKIP_FINAL_GATHER` | off; M5 Air profile `1`; `evaluate.sh`: `sides:2,300,1792,on` | `1`, with `WINMAC_SKIP_PROBE_RESOLVE=1` and `WINMAC_AMBIENT=estimate`: the two screen-probe final gathers seen in play (`CS_FinalGather_0_1_1_0` and `_1_1_1_0`) are not dispatched, nor is `CS_ScreenProbes_PrefilterRadianceMips`, which prepares the probes' light for them. The gathers write for that resolve and for their own next frame; in two recordings of every GPU access (`WINMAC_METAL_LINEAGE`) nothing else read them. The third writes a buffer only they read (six recordings) and levels 1 to 3 of an image whose one other reader takes level 0. 0.77 and 0.065 ms a frame under the profiler. Any other variant runs, and they run again if a resolve is ever dispatched. `sides:` compares within one session (`sides.py --gather`) |
| `WINMAC_SKIP_COMPUTE_HASHES=<prefix>,...` | unset | From the same fork: dispatches of compute programs whose hash starts with a prefix are left out, as held-back ones are |
| `WINMAC_METAL_SUBMIT_PRIORITY` | unset; M5 Air profile `critical` | `above`, `highest` or `critical`: the Metal submit thread's priority, which CrossOver's wineserver turns into Mach scheduling. Every submission, upload and present runs on that one thread. `highest` moves it to the user-interactive tier only while the process has normal priority; the launcher raises it (`WINMAC_PROCESS_PRIORITY=1`), and then no thread has a tier and `highest` sinks as the thread works: in a session on an M5 Air it was on performance cores 36 % of its time where the CPU held the frame up. `critical` is the fixed priority the title gives its own submitting thread; below real-time. In a model of that load (one pinned thread, eight recording ones) 1 ms of its work took 1.05 ms for 1.20, P95 1.06 for 1.49, and the recording threads did as much. In 77 minutes of play on that Mac frames were 0.36 ms shorter than with `highest` (95 % 0.01 to 0.71), a turn's P95 1.67 ms (0.93 to 2.41). `critical:sides:<seconds a turn>,<start>,<length>[,on]` takes turns with `highest` (`sides.py --submit`) |
| `WINMAC_METAL_REAP_IDLE` | off; `evaluate.sh`: `sides:8,300,1792,on` | `1`: Metal objects the GPU is done with are released by the submit thread while it waits for its next submission, four at a time, instead of all at once at the present (2.9 ms a frame while a city streams in, up to 33 ms at once, on a 16 GB M5 Air; the thread waited 22 to 27 ms of those frames). When an object may go is decided as before. At most 4,096 wait; past that, or with memory past the governor's target, all go at once. With 110 textures a frame and 1,500 in every 20th under Rosetta a present took 0.01 ms for 0.21, the worst 0.8 for 1.9; the work itself stays (0.2 ms a frame). In play on that Mac the longest release of 5 s got 3.9 ms shorter (95 % 2.0 to 5.7); frames 0.23 ms (-0.27 to 0.74), which shows nothing yet. `sides:` compares within one session (`sides.py --idle`) |
| `WINMAC_METAL_EVICT_WALK` | off; M5 Air profile: `1` | `1`: unused textures are found by a walk that never stops, one shard of the table's 64 a present (four in the first round and past the memory's target), and let go oldest first, up to 18 a present; what they held is released in shares over the next presents. Without it every 15th present (every second one past the target) walks the whole table up to four times and lets go of all it finds: in play on a 16 GB M5 Air that frame was 8 ms longer than the others. Each eviction checks its texture again under the table's lock. With 75,000 textures under Rosetta a present takes 0.065 ms on average and 0.2 at P95, for 0.40 and 5.6; past the target 0.21 and 0.32, for 1.85 and 5.5. A first form of it, in turns in play, left the mean as it was and made the step from frame to frame 1.26 ms smaller. `sides:` compares within one session (`sides.py --walk`; read its step line) |
| `WINMAC_METAL_UPLOAD_NEAR` | off; on in the M5 Air profile since 30 December (in turns in play on the 26th, at the 30 fps cap: no shorter frame) | `1`: the submitting thread reads and detiles changed textures beside its helpers and takes what none of them has begun, so it waits for no thread that has no core yet; up to 768 KiB it does alone, beyond that it wakes one helper for each further 512 KiB. The same bytes are uploaded. On an M5 Air with 14 other threads busy, 1 to 4 MiB took 0.40 to 0.70 ms on average and 0.56 to 1.21 at P95, for 0.68 to 1.01 and 2.1 to 2.2; with idle cores hardly less. With the streaming stretches of a city session (air-1226-161515) as the load and 23 threads busy, uploads of 0.4 to 3.8 MiB had a P99 of 1.1 to 2.6 ms without and 0.05 to 0.41 with it. That session waited 1.6 ms a frame for helpers in such stretches (2.8 in the worst third). Whether the frame gets shorter is not compared in play yet: `python3 tools/macos/sides.py --near bench-logs/<log>` says it after a session with `sides:`, for the uploads and for the frames with 10 textures or more by themselves |
| `WINMAC_DSTORAGE_BEHIND` | off (in turns in play: no shorter frame) | `1`: the threads that read and inflate streamed files run at macOS's utility priority (20; in this profile the threads of the title are at 40), so while the title's threads want the performance cores they have them. Reads the title queued at a high priority, and any that has waited 0.4 s, keep the rank they had. In a model with the CPU full a frame took 16.5 ms in place of 20.4 (P99 18.2, 23.5) and the workers did 28 % less; not measured in play. Needs the bridge of the same build (ABI 40) |
| `WINMAC_METAL_SPARE_TEXTURES` | off (played 23 December: no texture found one like it) | `1`: a sampled texture let go, once the GPU is done with it, is kept with its views for the next one of the very same description; at most 4,096 or 32 MiB, 1,024 or 8 MiB past the memory's target, oldest out first. In the slow stretches of the city 50 textures and 41 views are made a frame, at 46 and 55 microseconds a call. All the levels of a texture used again are uploaded, empty ones too. With four threads at it under Rosetta a texture and its two views took 2 to 5 µs for 9 to 24. A line every 5 s says how many were found. Not measured in play yet. `sides:` compares within one session (`sides.py --spare`) |
| `WINMAC_METAL_UPLOAD_AHEAD` | off | `1`: textures the title changed are read and detiled by a thread of their own shortly before the frame's first submission, which otherwise does it while the GPU may be waiting (3.9 ms a frame in 77 minutes on a 16 GB M5 Air, 6.8 in the heaviest fifth). Uploads still go in front of the next submission, and what is written after the early look is read again, as the write watch says. Two passes a frame, at 0.55 and 0.85 of the way to the next one; what is left the submitting thread reads with whoever is free. In the test's frames (12 changed textures) that left 1 of them and 0.23 of 1.09 ms to the submission. A submission ends a running pass after at most four textures. A line every 5 s says how many textures it read and how long submissions waited for it. In play it showed no gain (see above). `sides:` compares within one session (`sides.py --ahead`) |
| `WINMAC_METAL_DRY_COMMIT` | `1` | The submit thread merges the submissions queued behind the one it takes into one command buffer, committed once all of it is encoded. When the GPU has already finished everything committed, it takes the one alone instead (as a lone queued submission always is), so the GPU starts on it while the next is encoded; with work still on the GPU it merges as before. Nothing is reordered and no wait or barrier changes. The frame summary's `dry_commits` counts the submissions committed alone this way; with `WINMAC_METAL_CPU_TIMES=1` the `before commit` figure is the GPU time it aims at. `0` merges as before |
| `WINMAC_METAL_REAP_THREAD` | off | `1`: Metal objects the GPU is done with are released by a thread of their own, at utility priority, instead of the submit thread at each present (0.7 ms a frame on average in a 68-minute session on a 16 GB M5, up to 6 ms over a window of 5 s). When an object may go is decided as before; at most 16,384 wait. **Not shown to help:** in a 91-minute session of this build the frame was 0.46 ms longer with it (95 % interval -0.62 to +1.53); upstream's wider form of it (WinMac #498, not in this build) made frames slower on a 16 GB M5 Air although `reap_ms` fell to 0.01. `sides:<seconds a turn>,<start>,<length>`: the two take turns in that window, A B B A, and `python3 tools/macos/sides.py --release <log>` gives the difference with its 95 % interval. `metal cpu breakdown` has both sides: `reap_ms`, `reap_worst_ms`, `reap_thread_ms`, `reap_waiting`. Test without Wine: `tools/macos/tests/release-thread.sh`. |
| `WINMAC_METAL_SINGLE_READ` | `1` | A refreshed texture's dirty pages, copied out of the title's memory to see whether they changed, are not copied a second time for its uploads, and a level is not hashed as a whole where its page hashes already say it changed. The same bytes are uploaded; part of `detile_ms` in the `metal upload split` line. `0` reads and hashes as before |
| `WINMAC_METAL_UNMAP_KEEP` | `1` | When the title takes away part of a texture's memory, the picture on the GPU stays until something else is mapped there (which is always uploaded, zeros included), instead of being uploaded as black; and what the title wrote to a level no view named yet is uploaded when one does. For black bands or an empty level while textures stream. `0`: the old rules |
| `WINMAC_METAL_BUF_HEAP_MB` | `256` (`32` in the `16gb` set of this candidate, 64 before) | Size of the Metal heaps that shared buffers of up to 32 MiB are placed in: `32` to `256`. An empty heap goes back to macOS, so smaller ones leave less unused; there are more of them in the residency set. With `WINMAC_METAL_MEMLOG=1` (the launchers set it) a `buffer heaps of` line every 5 s has their size, use, largest free run, and the heaps made and given back |
| `WINMAC_BCPACK_DECODER` | `vectors` | Which decoder unpacks the title's BCPack textures; all give the same bytes. `vectors`: all 12 or 16 lanes of a stream stepped at once in 128-bit vectors over tables small enough for the level 1 cache, and blocks rebuilt a machine word at a time. `words`: that rebuild with the lanes of `burst`. `burst`: fast-bcpack's scalar lanes with the older rebuild. `original`: the first decoder, which also has the last word on a stream the others refuse. Also `fast-bcpack` (the crate as published) and `chunks` (as `WINMAC_BCPACK_FAST=1`). An M5 under Rosetta, synthetic streams of 4 KiB to 4 MiB: `vectors` unpacks BC1 to BC5 2.1 to 2.4 times and BC6H and BC7 2.7 to 3.1 times as fast as `burst`, and 400 mixed requests on 10 workers take 59 % less processor time. Streams of very short fragments (16 symbols) in nearly constant lanes are 5 to 10 % slower. With `WINMAC_METAL_CPU_TIMES=1` the `dstorage: last` line has the decoder's own time (`decoding_workers`) and speed |
| `WINMAC_DSTORAGE_KEEP_KB` | 512 | The largest DirectStorage file read a worker reads into its kept buffer (64 to 8192 KiB); a larger read takes a new zeroed buffer each time. The workers together keep at most `WINMAC_DSTORAGE_WORKERS` (one per core) times this. Unmeasured |
| `WINMAC_PIPELINE_WORKERS` | 4 on a 16 GB Mac, else unset | The most general pipeline workers compiling while the title runs (1 to 12; unset: two thirds of the cores, 2 to 12). The 2 screen-pass workers are not counted: the render thread waits on them. |
| `WINMAC_PIPELINE_QOS` | `utility` on a 16 GB Mac, else unset | `utility` or `background`: the general pipeline workers ask macOS for that QoS class so their compiles give way to the title's threads. Wine's threads refuse a QoS class (Wine sets their Mach priorities), so the bridge gives them the class's scheduling priority instead: 20 for `utility`, 4 for `background`, against the default 31; the log's `pipeline workers lowered` line says which. `background` makes first runs take longer. Unset: Windows' below-normal priority, as before. Screen-pass workers stay at normal priority. |
| `WINMAC_PACKET_REUSE` | off | `1` borrows large single Metal command segments and defers assembly of multi-segment batches to the submit thread. Single segments up to 640 bytes keep the copy path. Retains up to 1 MiB of scratch space. |
| `WINMAC_PACKET_WINDOW` | on for native Metal | Set `0` to disable. `1` raises the Metal batch merge threshold from 56,000 to 88,000 words when at least two jobs remain queued and the next is a nonempty batch. Does not wait for more work. |
| `WINMAC_BIND_REUSE` | on for native Metal | Set `0` to disable. `1` skips redundant bindings within a Metal encoder. Compares up to 1,024 bytes of compute arguments or 256 bytes per render stage, and reuses vertex and geometry bindings where possible. |
| `WINMAC_METAL_HEAP_ASSIST` | off | `1` keeps Metal descriptor passes of up to 4,096 slots on the caller. Larger parallel passes use the existing heap workers with the caller (`WINMAC_HEAP_LOCKS=1`, `WINMAC_HEAP_SYNC_THREADS=4`), falling back to Rayon if unavailable. |
| `WINMAC_GLASS_LIMIT` | off | Experimental highlight control for one static glass mesh/pixel pair. Try `0.25`. RGB peaks above half the limit roll off toward it, with alpha unchanged. Values outside `0.0001` to `64` disable it. Other glass, including vehicle windows, is unaffected. |
| `WINMAC_SHADOW_26` | off | Set to `1` to share samples between adjacent pixels of the supported density shadow blur (a 256×256 or 512×512 source into a 256×256 target). After three consecutive texture size or mip mismatches, that axis uses the original shader directly for 60 eligible dispatches before retrying. |
| `WINMAC_EXCHANGE_28` | off | On macOS 26+, set to `1` with `WINMAC_EXCHANGE_DXIL` pointing to the [locally generated HairOnly variant](frame-replay.md#haironly-simd-exchange). The bridge verifies both shader digests and falls back to the original on incompatible inputs. |
| `WINMAC_MIP_BANDS` | off | `1` splits large streamed 2D mip levels across the storage thread and up to three helpers. |
| `WINMAC_METAL_TARGET_EVICT_ANY` | on (launcher) | With `WINMAC_METAL_TARGET_EVICT`, releases a render target the title gave up at any time, not only at a frame reset, once unused for 300 frames and held by nothing else. Stops render targets piling up across cutscenes and new areas. Measured on Apple family 10 (M5 Pro) only. `0` turns it off. |
| `WINMAC_WIRE_OVERLAY` | on (launcher) | Draws overhead wires again at output resolution (MetalFX or FSR 4): the title draws them with conservative rasterization, which Apple GPUs lack, so at render resolution they lose most of their pixels. Right after the title's own pass its wires are drawn again into a coverage target at 9 sub-pixel offsets, and after the upscale the image is darkened by that coverage where the wire is not behind the scene. `WINMAC_WIRE_OVERLAY_COLOR` (`0.05`), `_SAMPLES` (`1`, `4`, `9`), `_GAIN` (`0.85`), `_BIAS` (`0.01`), `_FADE` (metres, `140`), `_JITTER` (`1`, `0`, `-1`), `_OPACITY` (`4`: how strongly the title's own opacity of a wire counts, so a wire the title fades out is not drawn as a dark shape; `0`: not at all) tune it. The wires are drawn without the upscaler's jitter, which is told from the frames before; `_STEADY=0` draws them with it and shifts them back afterwards, as before 22 Dec 2026, when they flickered in the jitter's rhythm. Played on Apple family 10 (M5 Pro) only. `0` turns it off. |
| `WINMAC_UPLOAD_ASSIST` | off | `1` lets the Metal submission thread share dirty texture preparation with three dedicated helpers. Try it for upload stalls during streaming. The extra threads may compete with other CPU work. Restart to change it. |
| `WINMAC_DSTORAGE_ZLIB` | off; `whole` in the M5 Air's profile | `1` or `zlib-rs` switches DirectStorage zlib inflation from `miniz_oxide` to `zlib-rs` with SIMD Adler-32. `whole`: the layer's own decoder for streams that lie whole in memory (`crates/winmac-hle/src/modules/dstorage_whole.rs`), checked by each stream's Adler-32, with `zlib-rs` for whatever it does not answer for; 1.18 times as quick on 128 streams of the title under Rosetta and 1.17 natively, not played yet |
| `WINMAC_DSTORAGE_MEMCACHE` | off | `1` caches decoded file-backed BCPack (and zlib+BCPack) DirectStorage results across 16 LRU shards (`WINMAC_DSTORAGE_MEMCACHE_MB`, default `256`, clamped `32..=4096`). `WINMAC_DSTORAGE_MEMCACHE_ZLIB=1` enables an isolated pool for zlib-only file reads (`WINMAC_DSTORAGE_MEMCACHE_ZLIB_MB`, default `256`). `WINMAC_DSTORAGE_MEMCACHE_CHECK=1` verifies hits against fresh decodes |
| `WINMAC_DSTORAGE_BATCH` | off | `1` drains DirectStorage status batches shortest-remaining-first (with an aging cap) and stages non-full enqueues in a per-queue mutex off the global scheduler lock |
| `WINMAC_XINPUT_ASYNC` | off | `1` polls XInput controllers and dispatches rumble on background threads so Wine HID stalls do not block the title thread |
| `WINMAC_XINPUT_REST` | on for native Metal | `1` lets the background controller poller (`WINMAC_XINPUT_ASYNC=1`) look 20 times a second in place of 250 while every slot is known to be empty, or while a natively read DualSense has taken over for 2 s. A connected pad is read as often as ever; a new one is found up to 50 ms later than the second it already takes. Not measured in play |
| `WINMAC_XMA_QUIET` | off | `1` wakes a sound decoder thread for a voice only when the voice has something to decode, and once 500 looks of its own in a row found nothing it looks every 20 ms in place of 2 ms. If such a look does find something three times, the short look stays for the run. If sound drops out, set `0`. Not measured in play on any Apple family |
| `WINMAC_MSC_SERIAL` | `1` | One shader conversion at a time: D3DMetal's converter gave damaged programs when several ran at once (pipelines refused, a black screen); `0` lets them overlap |
| `WINMAC_EARLY_CACHED` | `1` | Pipelines started early make their programs from the Metal cache only; the others wait for the draw that asks for them. `0` converts them too |
| `WINMAC_CROWD_DENSITY` | `0.5` | How much of the title's own crowd is about, 0 to 1.5 (`0.5` or `50%`). `1` is the title's own |
| `WINMAC_TRAFFIC_DENSITY` | `0.5` | The same for vehicles, on the road and parked |
| `WINMAC_WAIT_FOR_CULL` | off | Set to `1` if distant scenery blinks out for a frame. Waits for the GPU before meshlet culling, which can reduce FPS. An explicit `WINMAC_DRAIN_BEFORE` overrides it, including an empty value. |
| `WINMAC_FRAME_RATE` | the title's own (30) | The most frames a second the title makes, 10 to 240: written into the title's own frame-rate setting, from which it makes both the interval it asks for and the least step of its game clock, so the world keeps its speed (physics, driving, animation) at any limit. Also in F10 (**Frame-rate limit**: 20 to 120) and `settings.ini` (`frame_rate`); an F10 choice wins over this switch. Unlike the test switch `WINMAC_FRAME_HZ`, which only speeds the frame clock up and so makes the world run fast. Checked on Apple family 10 (M5 Pro) only |
| `WINMAC_DRAW_SCALE` | `0.7` | How far the world's detail is drawn, as a part of the title's own, 0.2 to 1.5. Lower is lighter, and far things appear later. `1` leaves it alone. "Object detail distance" in the F10 menu changes it while the game runs and wins over this; at default it is this value. `WINMAC_TITLE_SET=draw_scale=1` sets it from a profile and can be weighed by a trial (`WINMAC_TITLE_TRIAL`) |
| `WINMAC_METAL_F16_RNE` | off | `1` rounds a 32-bit result to 16 bits with the GPU's own conversion where the title rounds to nearest even. The same bits on an M5 under macOS 27 for all 2^32 inputs (`tools/metal/msc-probes/f16-rne.sh`, `docs/metal/FP16.md`); 96 packed operations in a row take a quarter of the time. A shader cache of its own: the first start with it translates every shader |
| `WINMAC_F16_LEAN` | `1` | Shorter exact f16 nearest-even narrowing (f32 addition) and round-to-odd fused `v_fma_f16`, the same bits as the default forms (separate shader cache key, so the first launch translates every shader again). Measured on a 24 GB M5 Pro only, hardware rays, FSR 4, 1920×1080 Balanced, frame generation off: GPU time 30.4 → 27.6 ms a frame standing still (one interleaved pair) and 43.9 → 41.2 ms facing a crowd (separate launches). On for every family because the results are the same; families 7 to 9 (M1 to M4) are not measured for speed (#374). `0` turns it off. |
| `WINMAC_NATIVE_F16` | `1` on Apple family 10 (M5), off on other GPUs | Scalar and packed f16 arithmetic, exact rounding ops (`trunc`/`floor`/`ceil`/`rndne`), `v_cvt_f32_f16`, f16 compares, clamped `v.clamp` forms, and f16 `min`/`max`/`min3`/`max3`/`med3` (when paired with `WINMAC_FAST_MINMAX=1`) as native DXIL binary16 arithmetic (`half` ALU, separate shader cache key, so the first launch translates every shader again); 16-bit transcendentals (`rcp`/`sqrt`/`rsq`/`log`/`exp`/`fract`) additionally require `WINMAC_DXIL_FAST_MATH=1`. Exact where the GPU rounds once to nearest even and keeps denormals. Measured on a 24 GB M5 Pro (facing a crowd, per-program GPU timing: matrix-multiply programs 2.19 → 0.46 ms, compute-graph programs 3.41 → 1.69 ms, no GPU error, no visible change) and on Apple family 9 (M4 Max 36 GB) as part of `m4max-seriesx`. Families 7 and 8 (M1, M2) are not checked: set `1` to try it, `0` turns it off. |
| `WINMAC_SHORT_MINMAX` | off; this candidate's launcher: on | `1` takes a float minimum, maximum or median with the GPU's own operation and puts its zeros and denormals right with float compares, in place of integer tests on the bits. The same bits (`tools/metal/msc-probes/f16-rne.sh`); 15 to 20 % less time for each on an M5 (separate shader cache key). Not measured in the title |
| `WINMAC_SHADER_CLEAN` | off; this candidate's launcher: on | `1` runs clean-up passes over each translated program before it is written: dead code, equal values, folded constants, repeated reads. The same results; the translator's tests run each program before and after against an interpreter (separate shader cache key) |
| `WINMAC_SHADER_CLEAN_PASSES` | `31` | Which passes, a sum: 1 dead code, 2 equal values, 4 folding, 8 what a branch says, 16 repeated reads, and 64, which only a number names: what puts the sign of a zero or a denormal right is left out where nothing the program does can tell. That one is for Apple GPUs, whose arithmetic takes a denormal for a zero by itself (`tools/metal/msc-probes/tiny.m` checks yours). `95` is all of these. The same bits: 0 of 19,113 programs and 0 of 1 million random ones differ in the interpreter, 0 of 60 random ones on an M5. 3.8 % fewer instructions over the 640 busiest programs, up to 20 % in one; of 8 random programs of nothing but float maths, 7 take 16 to 46 % less GPU time and one the same. Not measured in the title. `128`, also only by name (`223` with all the others): a choice between two values is left out where only lanes that take one of them read the result, as in a chain of instructions under one mask (`emit/bitcode/demand.rs`, from Florida Driving Sim). The same results: 0 of 19,113 programs differ in the interpreter. Over 499 compute programs of the title 0.8 % fewer instructions, 2.2 % over the 60 that take the most GPU time and 9 to 12 % in four of those, with no more spilling; its GPU time is not measured, so it is off. Set, it prepares the shaders anew once, beside the ones there are. `256`, also only by name: a rounding to 16 bits is the GPU's own instruction where the program rounds to nearest even; 2 % fewer instructions, about 0.03 ms a frame. `1024` and `2048`, by name only (upstream's passes 64 and 128): an old register value nothing reads any more is not computed (`emit/bitcode/opt/need.rs`), and a thread group does not wait at a barrier for what nothing needs (`emit/bitcode/opt/meet.rs`). Exact: 0 of 19,143 programs of the title differ in the interpreter, those of a thread group run as whole groups too, and the 37 tests that run on this GPU and compare with the console pass. What nobody reads is a zero here, not undefined as upstream has it, so conditions stay plain `and`s and `or`s, which an Apple GPU joins with the comparison behind them: over the 400 compute programs that take the most time of a frame 4.6 % fewer instructions, weighted by their GPU time, against 2.2 % in upstream's form (`1024` alone 3.5 %, `2048` alone 1.3 %; up to 42 % in one program, and up to 4 % more in some). `3167` is `95` with both. `4096`, `8192` and `16384`, by name only: 16-bit floats as an Apple GPU has them, without the integer code that puts right what other hosts do to a NaN or a denormal, and a median between two constants as a maximum and a minimum; an unsigned number to f32 by the GPU's own conversion; and no check of an address or index that the largest value it can have settles (`emit/bitcode/opt/limits.rs`; a check that could fail stays). The same results: all 2^32 inputs of each conversion and 160 random programs on an M5. `32095` is `3167` with these three and `256`, and `profiles/m5-air-16gb.txt` has it now: about 1.0 ms of 39.5 less GPU time on the frame recorded on 25 December, 0.6 of them in the far trees' shadows. Of its passes only `256` changes a bit of the picture: where D3DMetal cut a number to 16 bits it is rounded to the nearest, as the translation means it, so 0.45 % of the G-buffer's colours are one step off, closer to the exact value. `31839` leaves that one out: the same picture bit for bit, about half the gain. `3167` goes back to the shaders of before, which stay on disk. |
| `WINMAC_SHADER_SOLID` | off; M5 Air profile: `1` | `1`: a pixel program that never drops a pixel by itself does not do so in the layer's guard against endless loops either (a loop past its limit ends the pixel with zeros). Apple's GPUs draw nothing behind a finished opaque pixel, but only for programs that cannot drop one. Native Metal, with `WINMAC_SHADER_CLEAN` on. 1,047 of 8,542 pixel programs of the title change; 32 that write depth, drawn over each other, take 5 % less GPU time in all and 9 % on average, with no pixel different (`crates/winmac-gpu/src/solid.rs`). Set, it prepares those programs anew |
| `WINMAC_FAST_MINMAX` | off | `1` lowers float `min`/`max`/`med3` directly to DXIL `FMin`/`FMax` (and `v_med3_f32(x, 0, 1)` to `Saturate`) without bitcast denormal flushes or signed-zero ordering (separate shader cache key). Measured on Apple family 9 (M4 Max 36 GB) as part of `m4max-seriesx`. |
| `WINMAC_FAST_LEGACY_MUL` | off | `1` lowers `v_mul_legacy_f32` directly to `fmul` and `v_mad_legacy_f32`/`v_mac_legacy_f32` to `FMad`, dropping the D3D9 zero-exponent `0 * anything = +0` guard (separate shader cache key). Measured on Apple family 9 (M4 Max 36 GB) and Apple family 10 (M5 Pro 48 GB) as part of `m4max-seriesx`. |
| `WINMAC_DXIL_FAST_MATH` | off | `1` emits LLVM 3.7 `FastMathFlags` (`UnsafeAlgebra | NoSignedZeros | AllowReciprocal`) on DXIL float/half arithmetic, enables float identity/constant folding in the DXIL optimizer, and simplifies emulated RDNA2 float conversions/modifiers (`v_cvt_f32_u32`, `v.omod`, `v_cvt_pkrtz_f16_f32`, `trig_turns`, `fract`, `v_cvt_flr/rpi_i32_f32`, `ftz`, and native `fpext`/`fptrunc` and 16-bit transcendentals with `WINMAC_NATIVE_F16=1`, separate shader cache key). Measured on Apple family 9 (M4 Max 36 GB, macOS 27.2.1) and Apple family 10 (M5 Pro 48 GB, macOS 26.6.2) as part of `m4max-seriesx`. |
| `WINMAC_DEPTH_TWIN_GROUPS` | on | `0` turns off that enhanced barrier groups (`D3D12_BARRIER_GROUP`) bring a depth texture written by a compute shader up to date, as plain barriers do. Without it a shader that reads the texture by an index into the descriptor heap can see what it held before: lamp shadows indoors vanished, or jumped to another lamp's, as the camera moved. Seen on Apple family 10 (M5 Pro) only |
| `WINMAC_APP` | off | `1`: the title runs from an app of its own that says it is a game (`tools/macos/game-app.sh`, mostly links to the installed Wine, which stays as it is; from upstream #508), and macOS turns Game Mode on for it while its window is in full screen. Leave it out to go back; the app in `target/` may be deleted. `WINMAC_APP_NAME` names it. Off because nothing is gained here for certain: on this M5 Air (macOS 27.0.1) a GPU load and a CPU load of 200 s each run the same with Game Mode on and off (29.6 ms a frame at 1301 MHz; 4,606 and 4,615 units a second), another M5 Air without a fan drew 15 % more frames where the CPU was the limit but took 12 ms more GPU time for each, and on an M4 Pro macOS 27 holds the GPU at its lowest clock after 45 to 180 s of it. `log show --last 10m --predicate 'process == "gamepolicyd"'` tells whether it is on. |
| `WINMAC_MTL4_ALIAS_VISIBILITY` | on | Title memory is one memory at two GPU addresses (its own wrap, and a span over neighbouring wraps). On, every full barrier on the Metal 4 queue also makes writes through one address visible at the other (`MTL4VisibilityOptionResourceAlias`). `0` leaves that out: 24 of 24 reads came back old on an M5 (`tools/macos/tests/alias-visibility.sh`), with it 0 of 48. It costs 0.3 to 0.7 µs a barrier. |
| `WINMAC_MTL4_NAME_RESIDENCY` | `1` | Each Metal 4 command buffer names the residency set the queue already has. `0` leaves the call out. Offline there is no difference with memory to spare, and without the call a frame costs 2.4 to 2.8 ms more once 13.5 GiB are wired; upstream measured the opposite in play. `WINMAC_METAL_LIVE_AB=residency:20` decides it in one session. |
| `WINMAC_MTL4_COMPUTE_AHEAD` | off | `1`: compute work after a render pass waits for the pass's vertices, not for its pixels, where every barrier the title states in between says that it needs none (`tools/metal/bridge/compute-ahead.h` has the rules; at any doubt it waits for all, as before). In the first frame recorded on an M5 Air, 13 of the title's culls waited for pixels they do not read: without those waits the replayed frame takes 0.55 ms less of 39.3. Metal 4 path only. A line every 20,000 encoders says how often it applied: in 43 minutes of play 624 of 3.4 million, most of them in the first minutes, and no frame time was gained (reports/dense-city-20261226.md). |
| `WINMAC_METAL_LIVE_AB` | off | `residency:<s>`, `alias:<s>`, `ahead:<s>` or `fault:<s>` (3 to 600 s; `fault` is `WINMAC_FAULT_PRIORITY`): the named choice changes sides every so many seconds within one session. The log has a line for each turn, side A as set and B the other way, which `python3 tools/macos/sides.py --residency` (`--alias`, `--compute`, `--fault`) `bench-logs/<log>` compares with a 95 % interval; go by that. The sums the log also prints drift with the scene: in a session of 43 minutes they were 0.4 ms apart with the same program on both sides. For measuring only. |
| `WINMAC_METAL_LOOKUP_ARCHIVES` | off | `1`: a new pipeline is compiled with every saved pipeline file open to look for shared parts, as before 25 Dec 2026: 1.0 to 2.0 s for the first new pipeline with this Mac's files, against 11 ms without. |
| `WINMAC_CONSERVATIVE_GRID` | off | `1`: the light and fog volumes the title rasterizes conservatively reach every cell of its grid they touch. Apple GPUs have no conservative rasterization; without this small and distant lamps stay dark, and light goes missing in whole squares, mostly by night. Changes some translations: the first start with it prepares those programs. |
| `WINMAC_CONSERVATIVE_GRID_LAYERS` | `8` | With the above: the instances of such a draw go to this many layers of an empty target (a power of two up to 64), so that the grid, which is one tile of the GPU, does not run on one core alone. `1`: one layer. |
| `WINMAC_EVENT_POOL_FIX` | off | `1`: the title's pools of 40 events and 16 locks hand out each slot once. As they are, slot 31 takes slots 32 to 39 with it, a slot from 32 on is given out twice, and a pool with none free gives a slot past its end, whose wait fails at once. It takes more than thirty batch jobs at once, which a Mac with ten cores has not been seen to have. Thirteen bytes in two places of the title's code, compared first (fault found by PengVIn). |
| `WINMAC_CCD_GUARD` | off | `1`: the physics' collision workers no longer read a pair, or an object of one, that another thread has just taken away (a crash at any time, most often a read of `0x156` at `+0x51C3516`). Four places of the title's code, compared first; from PengVIn, GPL-3.0. The crash was never seen on a Mac. |
| `WINMAC_CULL_AREA_FIX` | off | `1`: the far corners of the area the title draws at full detail are worked out in 64-bit floats. In 32-bit ones they jump by up to some 700 units from frame to frame with the upscaler's jitter, and things at the area's edge, such as flowers beside the player, can be gone for a frame. Not played with here. |
| `WINMAC_DEPTH16_BIAS` | off; `1` in `profiles/clear-1080p.txt` | `1`: the depth bias of draws into the console's 16-bit depth with stencil (shadow maps) counts in steps of that format. 32-bit float depth stands in for it, whose steps are at least 256 times smaller, so the offset that keeps a surface out of its own shadow nearly vanished: stripes where headlights fall on walls and road. `1` multiplies the title's bias by 256: the console's offset for depths from 0.5 to 1, half of it with each halving below. 2 to 65536 is the factor itself; too much parts shadows from what casts them. The log names each bias it changes. Not played. |
| `WINMAC_FULL_SUN_SHADOWS` | off; `1` in `profiles/fidelity-1080p.txt` | `1` works out the sun's shadow for every pixel; the title takes every other one in most places, which gives its edges teeth. The title's own programs for every pixel run instead, so nothing is compiled again. Upstream: 0.3 to 0.9 ms a frame on an M5 Pro at 1552x970, none seen in a busy street. Native Metal only |
| `WINMAC_AMBIENT_NOISE_MOVES` | off | `1`: the stand-in lighting's sample pattern moves from frame to frame, so that an upscaler averages it out. Without it the pattern stands still. |
| `WINMAC_METAL_BARRIER_FILTER` | off | `1` inspects D3D12 enhanced barrier groups (`D3D12_BARRIER_GROUP`) and skips calls whose entries are all `SYNC_NONE`, split-barrier begin halves, or strictly read-to-read transitions (excluding `COMMON` and `NO_ACCESS` execution/aliasing barriers). Measured on Apple family 9 (M4 Max 36 GB) as part of `m4max-seriesx`. |
| `WINMAC_METAL_SCOPED_BARRIERS` | off | `1` intersects `D3D12_BARRIER_SYNC_*` with `D3D12_BARRIER_ACCESS_*` (falling back to sync scope if the intersection is empty) to emit stage- and visibility-scoped Metal 4 barriers (omitting device cache flushes on write-after-read barriers, scoping blit brackets, and preserving TBDR render pipelining across non-render barriers). Measured on Apple family 9 (M4 Max 36 GB) as part of `m4max-seriesx`. |
| `WINMAC_MTL4_HOIST_DRAW_CLAMPS` | on (Metal 4) | `0` disables hoisting indirect draw clamp batches across consecutive render passes with no intervening buffer writers or render-write barriers. Measured on Apple family 9 (M4 Max 36 GB, macOS 27.2.1). |
| `WINMAC_METAL_IR_YIELD` | family default | Overrides Metal Shader Converter loop yield (`IRCompilerEnableYield`, on by default on Apple families 9 and 10). `0` disables inserted yield points (separate IR cache key). Gated to Apple families 9 and 10 under `WINMAC_SET=m4max-seriesx` (measured on M4 Max 36 GB and M5 Pro 48 GB; M5 Pro effect was within run variation). |
| `WINMAC_HALVES_GROUP_SKIP` | off | `1` (with `WINMAC_HALVES_WHOLE_WAVE=1`) preserves non-trivial opened `s_cbranch_execz` skips as threadgroup-uniform lockstep branches so empty threadgroups skip the body in hardware (separate shader cache key). Not measured on any Apple family yet. |
| `WINMAC_WINE_ARM64` | off | `1`: run on native ARM64 macOS Wine 12 + `arm64ec-pc-windows-msvc` instead of Rosetta CrossOver Wine. Requires the ARM64 Wine build, standalone Metal Shader Converter, and ARM64EC SDK ([macos-arm64.md](macos-arm64.md)) |
| `WINMAC_ARM64_TRANSLATOR` | `auto` (when `WINMAC_WINE_ARM64=1`) | Selects the default ARM64 Wine prefix when `WINEPREFIX` is unset: `crossarch` (`wineprefix-arm64-play-crossarch`), `fex` (`wineprefix-arm64-play`), or `auto` (prefers CrossArchitecture.framework when `libcrossarchitecture.dll` is installed) |
| `WINMAC_WATER_FIX` | `1` | Fixes in the water's own programs, each for memory the console wrote and the host reads unwritten: coloured specks along every edge between water and what stands in front of it (the temporal resolve's two fallback searches took a neighbour's reflected radiance where no ray was traced), black 16x16 blocks along the waterline and dark blocks on open water (a tile's shared words and tile-list slots), and diamond holes in the water's resolve. 7 programs in the supported build, each under a shader cache key of its own; `0` translates them as they are |
| `WINMAC_FOG_FIX` | `1` | The atmospheric fog's classifier leaves out the tiles its last group lists past the visible grid: rectangular patches of the previous frame's sky while panning past a bright sky. 1 program, under a shader cache key of its own; `0` translates it as it is |
| `WINMAC_CUBE_ARRAYS` | `1` | The far lamps' light profiles read as the cube arrays they are (six programs, PandaChanMan's fix by way of skuza-oss/vodka). Read as 2D arrays, as before (`0`), they give zero on Apple GPUs. Only those programs are translated again. |
| `WINMAC_DEPTH_OF_FIELD` | `1` | `0` leaves depth of field out: the programs that work out a pixel's circle of confusion make it 0, so the whole picture stays in focus, backgrounds in cutscenes and when aiming included. 12 programs in the supported build |
| `WINMAC_DARK_EDGES` | `1` | `0` leaves out the screen gradient behind the dark screen edges (at night the top of the picture is multiplied by 0.1 and the bottom by 0.3), in the composite and in the local-exposure grid's copy of it together. 7 programs |
| `WINMAC_WIND_STEPS` | unset | `4`: the pressure of the title's wind is smoothed 4 times a frame, not 10 (an even number; `0`: as the title does it). The wind is a little less exact. 1.2 to 0.4 ms GPU a frame on an M5, by Silica's measurement (standing) |
| `WINMAC_VIGNETTE` | `1` | `0` leaves out the composite's vignette, the darker corners. 13 programs |
| `WINMAC_HEAT_HAZE` | `1` | `0` takes the early composite's and the in-scattering programs' own no-heat-haze path: no shimmer, with the sky and haze kept. 6 programs |
| `WINMAC_MOTION_BLUR` | unset | `0` (or `off`, `false`, `no`) turns the title's own motion blur setting off each time it commits its settings, and no other setting (the `cap` preset's field; `WINMAC_GRAPHICS_PRESET` not needed). Supported build only; it wins over the in-game choice. Unset, nothing is placed |
| `WINMAC_MOTION_BLUR_EXPLICIT` | off | `1`: `WINMAC_MOTION_BLUR` counts for this start whatever the F10 menu has saved for Motion blur (`profiles/m5-air-16gb.txt`). F10 still changes it while the title runs |

**Water and fog.** `WINMAC_WATER_FIX` and `WINMAC_FOG_FIX` come from earlier GPL-3.0-or-later projects (see [NOTICE](../NOTICE)), ported in `crates/winmac-shader/src/emit/water.rs`: stretches of a program's console code are replaced before translation, and only in the program whose code has the length and hash looked for; the resolve's fallback loads get the ray-ID test the program makes everywhere else. The first start after a change of either switch translates those programs again.

**Screen effects.** The last four rows are screen-effect rows from earlier GPL-3.0-or-later projects (see [NOTICE](../NOTICE)), from Darner, ported in `crates/winmac-shader/src/emit/postfx.rs`: the console code of a program is patched before translation, and only where it has exactly the shape looked for. A switch that is off translates only the programs it changes again, under keys of their own; every other program keeps its translation. In AeroFrame.app they are **Graphics → Screen effects**, and a change applies on the next start. To check a cache's programs: `WINMAC_TEST_POSTFX_DIR=<cache>/shader-containers cargo test --release -p winmac-shader --lib postfx::tests::real_containers -- --ignored --nocapture`.

### Switching frame generation during play

To reproduce the M5 Pro launcher test, choose Hardware rays, FSR 4 Lite, 1920×1080 output and Balanced render quality. Start with Frame generation off. Leave the frame clock at the title's requested interval and display sync on. Projection, spacing and the edge repair are on by default. In AeroFrame.app, add these custom switches for the test.

```text
WINMAC_METAL_F16_RNE=1
WINMAC_METAL_SINGLE_CLAMP=1
WINMAC_METAL_DISPLAY_SYNC=1
```

Enable log retention and add `WINMAC_PACE_32=1` for per-frame diagnostics. Toggle frame generation from F10 during play. Check the log for `MetalFX Frame Generation active` and compare `present_ms` across switches. With display sync disabled, presentation stalled for about one second per frame on the tested Mac. Check `projected=1` in the interpolation timings separately to verify that projection actually ran.

### AMD Redstone

`redstone` has the pictures between made by AMD's ML Frame Generation 4.0.2 (FidelityFX SDK 2.4.0), a network that finds the motion the title gives no vectors for by itself. The integration, its kernels for the M5 and the search for the camera are HybridMac's, by bobaknabe ([NOTICE](../NOTICE)); its Metal 4 command path here is WinMac's. AMD's model is not part of WinMac. Once:

```bash
sh tools/macos/redstone/install.sh
```

It downloads one 37 MB file from AMD's repository (MIT licence), takes the model out without running it, and tests the result on this Mac's GPU. 37 MB stay. Then choose it with F10 or in AeroFrame.app, or start with `WINMAC_METALFX_FG=redstone`. It makes pictures of 1920x1080, 2048x1152, 2304x1296, 2560x1440 and 3840x2160, each worked out at that size: every step of the network, the motion it finds and the last blend have their own grids for it, and none is a 1080p picture enlarged (HybridMac's work for 1440p and 4K; 2048x1152 and 2304x1296 added here). With another output size, or without the folder, no pictures are made: the counter says `RS off`, the menu and the log why, and MetalFX does not take over. A folder made before 2304x1296 is refused as of another version: run the line above again, which needs no download.

Measured on a MacBook Air M5 (8 GPU cores), 882x496 to 1920x1080, in a drawn street whose true pictures between are known (`tools/metal/fg-lab/run.sh`). No title was running:

| | MetalFX | AMD Redstone |
|---|---|---|
| GPU time for a picture | 3.7 to 4.1 ms | 4.1 to 4.5 ms |
| Memory of its own | 42 MiB | 86 MiB |
| Whole picture, PSNR | 26.5 dB | 27.0 dB |
| Pixels far off | 4.1 % | 3.5 % |
| Just uncovered, far off | 15.1 % | 9.8 % |
| Cars going by | 24.7 dB | 23.7 dB |
| The own car | 33.9 dB | 35.3 dB |
| People | 30.8 dB | 31.5 dB |
| Wires and poles | 28.2 dB | 27.6 dB |
| Reflections | 23.2 dB | 23.7 dB |

Neither is better at everything. Both take GPU time from the title, so its own rate falls, and both show a real picture later: some 20 ms at 26 frames a second.

**When a picture is handed over.** With `WINMAC_METAL4_CMD=1` and `WINMAC_MTL4_DISPLAY_HOLD=1`, the window's drawables are asked for when the picture is made, on a thread of their own, no longer when the title presents. Before, two of the three were held while the GPU still worked, and the title's thread stood waiting for the next. In a test window with the GPU loaded to 33 ms a frame, the title got 12.4 real frames a second with frame generation on; now it gets 26 to 29.

#### On the Neural Engine

An option, off until you choose it: Redstone's two networks run on the Neural Engine, and the graphics chip only prepares and blends. The idea, the Core ML models and the first working version are HybridMac's (bobaknabe, 6e656f73). Quit the game and make the models once, for each output size and again after an update of macOS (about a minute, 11 MB beside Redstone's files, which stay as they are):

```bash
sh tools/macos/redstone/neural.sh
```

It tests them on this Mac and writes down whether they are right and fast enough; only then are they used. Then F10, "Neural Engine for Redstone", or `WINMAC_REDSTONE_NEURAL=1`.

- macOS gives the Neural Engine to no program under Rosetta, so a small native one beside the bridge (`winmac-neural`) runs the networks, for both runtimes. Both share the memory, nothing is copied. It runs only while the option is on.
- The title's rate is not held back: the rest of a made picture is worked out on the thread that hands pictures over, after the title's own frame is done. Real and made pictures reach the screen that much later: 9 to 10 ms behind the title's queue on an M5 Air with nothing else to do, where the graphics chip's own way has its 4 to 4.5 ms ahead of it.
- A made picture that is late is left out and the real one shown. After eight in a row, or when the program ends, the graphics chip makes them again and the log says why. MetalFX never takes over.
- In made-up scenes both ways are equally far off the right picture, 0.08 of 255 from each other. How much of the graphics chip's time it frees in play has not been measured here.
- With Redstone's line every 10 s the log tells the pictures made and left out by the Neural Engine and its time.

#### 2x, 3x and 4x

F10, "Redstone multiplier", or `WINMAC_FG_PICTURES=3` or `4`. 2x is the default. 3x and 4x are the most, not a promise: a real picture stands on the screen for a whole number of refreshes, and only pictures that get a refresh of their own are made. On a 60 Hz screen:

| The title's own rate | 2x | 3x | 4x |
|---|---|---|---|
| 30 | 2 | 2 | 2 |
| 27 | 2 | 2.2 | 2.2 |
| 24.4 | 2 | 2.45 | 2.45 |
| 20 | 2 | 3 | 3 |
| 15 | 2 | 3 | 4 |

(Pictures shown for each real one, on average; made-up times, no play.) So at 30 all three are the same, and on such a screen 4x differs from 3x only under 20.

- AMD's networks run once for each real picture, at every multiplier. The further pictures are blended from the same result at their own place in time: some more GPU time, taken only where one is shown.
- Nothing is held back for them and the title is never paced. A made picture that is late is left out, and the real one is shown. A real one followed by two made ones comes up to one refresh (17 ms) later than at 2x.
- At 2x nothing of this is loaded and the picture is the same byte for byte. 3x and 4x take about 25 MB at 1920x1080, given back when you return to 2x.
- It works with the graphics chip's way and with the Neural Engine's. MetalFX stays at 2x.

### Projected frames

On an Apple family 10 GPU with MetalFX frame generation available, the launchers turn projection on with frame generation (`WINMAC_METALFX_FG_PROJECT=1`, with `WINMAC_METALFX_FG_SPACING=1` and `WINMAC_METALFX_FG_EDGE=1`). Other GPUs keep MetalFX interpolation.

Look for `projected interpolation active` in the terminal. The switch leaves the render size, temporal upscaler, lighting and presentation timing alone. To go back to MetalFX interpolation, set `WINMAC_METALFX_FG_PROJECT=0`:

```bash
WINMAC_METALFX_FG_PROJECT=0 tools/macos/repro-native.sh "/path/to/<title executable>.exe"
```

The motion guard samples the repaired motion vectors on the GPU. During quick turns or fast local movement, MetalFX takes over until six quiet snapshots have completed. The guard reads completed work asynchronously, so the first frame of a sudden movement can still use projection. The log reports the first 24 changes of state. During sustained fast movement expect the usual MetalFX cost.

When the title supplies a separate overlay plane, the bridge projects the scene and draws the same overlay on both frames. This keeps the overlay out of the motion calculation.

For a single picture, the bridge looks for one final, blended six-vertex draw into the presented RGBA8 texture. It keeps a copy of the scene just before that draw and projects motion toward the middle of the frame interval. Nearer samples win overlaps. Where the final draw changed a pixel, the generated picture uses the current composite. A cut or a change between separated and combined pictures starts a new history.

Eligible motion grids are 1120×624 and 1280×720 for 1920×1080 output, and 1280×720 for 2560×1440 output. Other sizes and unrecognized single-plane final passes use the regular MetalFX path. This switch does not select a resolution. The extra motion and depth history plus scratch buffers take about 14 MiB at 1280×720 with RG16F motion, or 18 MiB with RG32F.

The final draw is a heuristic. Earlier UI, transparent details, newly visible surfaces and quick changes of direction can still produce artifacts. The colour guard is skipped on separated pictures because comparing the two scenes can erase the HUD.

Run `tools/macos/tests/fg-projection.sh` to check pass selection. On macOS 26+ with the matching SDK, `tools/metal/fg-projection/run.sh --time` compares the two interpolators using synthetic motion and an independently calculated midpoint. The reported GPU times cover interpolation, including clearing its buffers and updating history. Rendering, frame presentation and CPU preparation are outside the measurement.

### Texture data and shader cache

**Textures packed in BCPack.** Many of the title's textures are stored in Microsoft's BCPack format. WinMac unpacks them with the format's constant tables, built in (`crates/winmac-formats/src/bcpack-tables.bin`). `WINMAC_BCPACK_TABLES=<file>` reads another copy of the tables instead (a macOS or `Z:\...` path); you should not need it.

**Shader cache.** Native Metal launches prepare the pack before play by default. `WINMAC_PREWARM=0` skips preparation, `1` forces a rescan and `only` prepares shaders without starting the game. Automatic launches skip completed passes. Use a forced rescan after manually removing individual cache entries. Apple's converter output and the compiled GPU pipelines are kept too, in the `metal` folder beside the translated shaders (`target/wineprefix-play/drive_c/users/crossover/AppData/Local/winmac/cache/metal`), so later starts skip that work as well. New pipelines are saved in small batch files (`pipelines-*.metallib`) every 256 pipelines, 30 s after the first new one, and when the game quits. A new converter (a D3DMetal update) or GPU starts a new folder. `WINMAC_METAL_CACHE=<folder>` moves it; `WINMAC_METAL_CACHE=0` or `WINMAC_METAL_NO_CACHE=1` turns it off.

**Recent Metal pipelines.** After playing, you can prepare matching pipelines from your play history and exit. This is useful after a Metal cache reset if the pipeline history is still available. Use the same rendering options and cache folders as during play. For example, with hardware ray tracing run

```bash
RAYS=1 WINMAC_PREWARM=recent tools/macos/repro-native.sh "/path/to/game.exe"
```

In AeroFrame.app, choose **Graphics → Prepare recent pipelines** for the same one-time operation with your current settings. Follow progress in Session. The command reports progress, archive hits and additions. It can take several minutes. It skips the full shader scan and leaves the usual shader preparation setting unchanged. Without matching history it builds nothing. New scenes and pipelines the pack cannot reproduce still need work during play.

---

### DualSense launch defaults

In AeroFrame.app, open **Controls**. Just below **Control layout**, choose **Configure…**
next to **DualSense**. This works with PC, Xbox and Legacy layouts.
**Basic** shows native input, grip vibration, driving triggers
and the controller speaker. Selecting **Controller speaker → On** also enables the USB audio
observer and wired speaker trial. Speaker volume appears when these options are enabled.
An explicit **Trace only**, a zero USB strength or a saved F10 mute can still silence it.
**Temporary USB volume** requires separate permission in Advanced.
Expand **Advanced** in the dialog for braking, the speed limiter, prompts, touchpad, lights,
USB setup, radio and diagnostics. Collapsing it leaves all choices in effect.
The controller speaker requires USB. Over Bluetooth, navigation audio stays on the Mac.
The dialog saves changes for the next start. Native input defaults to off. Enable it on Metal
to use a connected DualSense. Wine input and its rumble switch stay separate.
The status line reports GameController capabilities. Only the runtime verifies USB audio, the game
build and the available observers. See [requirements and recovery](macos.md#native-dualsense-experimental-metal-only).

* Explicit pickers override the launcher's inherited environment. Default inherits the variable,
  then the script or runtime default. With the CLI, set the variables directly. Named switch sets
  fill missing values. These controls require no changes to the title profile or `winmac.toml`.
* Live DualSense choices in `settings.ini` override the corresponding launch defaults, including
  CLI levels. Select **Default** on an F10 row to follow the launcher again. An F10 selection
  cannot install a missing observer. The speed limiter requires launch permission even if saved on.
* Touchpad defaults combine `MAP` and `SWIPES`. Light defaults to custom with a six-digit `LIGHT`
  color, then game with `EFFECTS`, otherwise system. Numeric switches use decimal integers.
  Invalid CLI levels fall back to defaults. Check the dialog for invalid saved values before launch.
* **Reset DualSense** restores the dialog's launch settings, including button prompts and any old swipe override.
  Existing Advanced entries for managed switches move to the dialog when loaded. The reset leaves
  the selected control layout, saved F10 choices, Wine input and graphics alone.

### Changes on by default since v0.1.10, by Apple family

**Applies to:** measured on Apple family 10 (M5 Pro, 24 GB) only; families 7 to 9 (M1 to M4) are not tested.
Together they gave +2.0 to +3.2 fps and 3 to 6 ms less GPU time a frame with frame generation off (1920x1080,
Balanced, FSR 4, `RAYS=1`). Each one can be turned off on its own if it misbehaves on your Mac:

| Switch | Off with | What it does |
|---|---|---|
| `WINMAC_METAL_GPU_PAGE_PATCH` | `=0` | GPU page-table and released-descriptor patches go through ordered GPU copies, so streamed geometry no longer pops or shows black bands |
| `WINMAC_METAL_RT_CLAMP_PLAIN`, `WINMAC_METAL_RT_SANITIZE_FLOAT3` | `=0` | Out-of-range indices and broken vertices are cleaned before ray-tracing structures are built (`RAYS=1`). Bad vertices become NaN, which the hardware builder of family 9 and 10 and the older builder of families 7 and 8 may treat differently |
| `WINMAC_VIEW_SHAPE_PADDING` | `=0` | Unused fields of a view are zeroed so the view-shape table stays small |
| `WINMAC_COMPUTE_WAIT_MS` | `100` | Native Metal gives compute passes a separate wait budget per frame. This reduces skipped dispatches that feed later passes, including skinning and blendshapes during pipeline compilation. Set `0` to use the shared budget. Applies to all Apple GPU families. Gameplay observations are from an M5 Pro (family 10). |
| `WINMAC_PREWARM_METAL`, `WINMAC_NATIVE_PREBUILD` | `=0` | Shader preparation also builds Metal compute pipelines, natively on Apple Silicon |
| `WINMAC_METAL_REQ_TPG` | `=0` | Compute pipelines declare their threadgroup size to Metal |
| `WINMAC_METAL_MTL4_COMPILER` | `=0` | Apple families 9 and 10 (M3, M4, M5): pipelines are compiled and cached with Metal 4, also when a warm Metal 3 archive exists (the first launch after the switch prepares shaders again, about 3–4 minutes on an M5 Pro). Family 10: same frame rate and GPU time as Metal 3 on an M5 Pro, about 10 s faster loads. Family 9: a tester's M3 Max built 28,128 of 28,164 pipelines with Metal 4 and no failures and saw fewer freezes; frame rate not compared. Families 7 and 8 (M1, M2) keep a warm Metal 3 archive and move to Metal 4 only with `=1` or Prepare all pipelines; not measured there |
| `WINMAC_F16_LEAN` | `=0` | Every family: shorter 16-bit float roundings in translated shaders, the same results. About 2.5 to 3 ms less GPU time a frame on an M5 Pro (families 7 to 9 not measured, #374); the first launch translates every shader again |
| `WINMAC_NATIVE_F16` | `=0` | Every family since 20 Dec 2026 (measured on Apple family 10, M5, only): 16-bit float maths in translated shaders on the GPU's own half-float arithmetic. About 1.7 ms less GPU time a frame in the title's compute-graph programs when a crowd is in view (M5 Pro, per-program timing); the first launch translates every shader again. Other families: off, set `=1` to try |
| The performance switches of `m4max-seriesx` (#381): `WINMAC_FAST_MATH`, `WINMAC_FAST_FLUSH`, `WINMAC_FAST_MINMAX`, `WINMAC_FAST_LEGACY_MUL`, `WINMAC_DXIL_FAST_MATH`, `WINMAC_F16_HOST`, `WINMAC_HALVES_FAST_FIRST`, `WINMAC_HALVES_GROUP_SKIP`, `WINMAC_SHADER_CLEAN`, `WINMAC_METAL_REFLECTION_OPT`, `WINMAC_SHADOW_26`, `WINMAC_METAL4_CMD`, `WINMAC_MTL4_FX`, `WINMAC_METAL_FWD_PROGRESS`, `WINMAC_METAL_CONTENTION_RELIEF`, `WINMAC_METAL_BARRIER_FILTER`, `WINMAC_METAL_SCOPED_BARRIERS`, `WINMAC_METAL_DIRECT_INDIRECT_COMPUTE`, `WINMAC_METAL_SINGLE_CLAMP`, `WINMAC_METAL_TEX_HEAP_CACHE`, `WINMAC_METAL_SYNC_SCRATCH`, `WINMAC_PACKET_REUSE`, `WINMAC_METAL_HEAP_ASSIST`, `WINMAC_DSTORAGE_MEMCACHE`, `WINMAC_DSTORAGE_BATCH`, `WINMAC_HANDLE_FIX`, `WINMAC_XINPUT_ASYNC`; `WINMAC_METAL_IR_YIELD`, `WINMAC_METAL_F16_RNE` and `WINMAC_METAL_SERIAL_COMPUTE` at `0`; `WINMAC_MTL4_BLIT_COALESCE=2`; `WINMAC_METAL_BOUNDS=0` and `WINMAC_METAL_MTL4_COMPILER=1` on every family; `WINMAC_DSTORAGE_MEMCACHE_MB` 1024 (24 GB and more), 512 (16 GB) or 256 | `=0` each (`WINMAC_METAL_BOUNDS=1`, `WINMAC_METAL_IR_YIELD=1`, `WINMAC_METAL_SERIAL_COMPUTE=1` to undo those) | Every family since 20 Dec 2026. Measured on Apple family 10 (24 GB M5 Pro, hardware rays, FSR 4 1920×1080 Balanced, frame generation off, uncapped): 34.4 → 38.5 fps mean, frame time 32.2 → 27.7 ms; by the author on family 9 (M4 Max 36 GB). Families 7 and 8 (M1, M2) are not measured. The fast-maths switches relax float results around zeros, denormals and rounding. The first launch translates every shader again and prepares the Metal 4 pipelines |
| `WINMAC_METALFX_FG_UI_SPLIT` | (off by default) | Opt-in; see the frame generation rows above |

## 7. `settings.ini`

The F10 menu writes `settings.ini` beside the saves:

```
<Wine prefix>/drive_c/users/crossover/AppData/Local/winmac/data/<title id>/settings.ini
```

The default prefix is `target/wineprefix-play` (set `WINEPREFIX` to use another). You can edit the file by hand with the game closed. Example:

```ini
[picture]
upscaler = temporal
frame_generation = metalfx
frame_generation_cleanup = on
present_filter = metalfx
frame_counter = on

[controls]
mouse_speed = 1x

[dualsense]
dualsense_grip = 10
dualsense_boost = light
dualsense_pulses = on
dualsense_split = combined
dualsense_trigger = 10
dualsense_resistance = 20%
dualsense_adaptive = 5
dualsense_light = game
dualsense_audio = default
dualsense_gain = 10
dualsense_touchpad = map
```

With the native Metal launcher, an explicit `WINMAC_METALFX_FG` (`0`, `1` or
`redstone`), a Mac's profile and AeroFrame.app's own choice count as one, and
override `frame_generation` for that launch.
`WINMAC_METALFX_FG_CLEAN` works the same way for `frame_generation_cleanup`.
Omit either switch to use its saved setting. Launching leaves the file
unchanged. You can still change and save either option in F10.

A value the option does not take is reported in the log and ignored. Keys from older versions are left in the file and not used.

---

## 8. When something is wrong

Fixes that depend on the chip are marked by Apple GPU family (M1 is 7, M2 is 8, M3 and M4 are 9, M5 is 10); the README's [Known issues and fixes](../README.md#known-issues-and-fixes) lists the ones you may have to switch yourself. An AI agent helping with setup must tell the user the entries for their chip.

| Symptom | Try |
|---|---|
| Input stops right after an update, or the mouse does nothing | Build the Metal bridge again (`sh tools/macos/metal-bridge.sh target/metal <mingw compiler>`). A bridge older than the program reads the wrong fields |
| A crash some seconds into the start after an update | The same: rebuild the bridge |
| Skin or other surfaces in one flat colour, `BCPack requests fail` in the log | The BCPack tables did not load: unset `WINMAC_BCPACK_TABLES`, or check the file it names (section 6) |
| Very slow first minutes | The in-game `Pipelines` row shows pending Metal pipelines. This queue can grow as you encounter new scenes, even after the shader pack scan finishes. |
| Black window | `WINMAC_METAL_RETINA=0` |
| Runs slow down after hours of play | App Nap or the wire limit: see [SLOW-RUNS.md](SLOW-RUNS.md) |
| A pad is not seen | [macos.md](macos.md), game controllers |
| Distant trees or buildings blink out for a frame | `WINMAC_WAIT_FOR_CULL=1`, or **Scenery flicker fix** in AeroFrame.app. It can lower the frame rate: see [Known issues and fixes](../README.md#known-issues-and-fixes) |

More switches, and the problems they solve: [macos.md](macos.md).

## Metal frame pacing diagnostics

Set `WINMAC_PACE_32=1` before launch with a rebuilt Metal bridge. Save
stderr and the application's timestamped log together for one session.
Unset the variable and restart to disable the extra logging. Per-frame
logging and callbacks add overhead, so use this mode for diagnosis.

```sh
python3 tools/macos/frame-pace.py session.log > report.json
python3 tools/macos/frame-pace.py session.log --span 100:300 --span 300:500
```

Use actual `metal frame summary` frame numbers as endpoints. The first
endpoint is excluded and the second included. Without `--span`, the tool
uses the first and last summaries. At least two are required. Older logs
without `pace32` ticks still provide summary statistics. Times use UTC.

Each `metal frame summary` is followed by a `metal upload split` line when
textures were refreshed: of the summary's `upload_ms`, the CPU time per frame
in the scan of the viewed textures (`scan_ms`), in taking their dirty pages
(`take_ms`, the page-protection calls) and in reading and detiling them
(`detile_ms`), with `rest_ms` for the mid-frame refreshes, mip handles and late
entries, and the textures looked at and found dirty per frame. `upload_ms`
runs on the title's thread before the frame's first submission, so the GPU can
wait on it.

`interval_ms` measures consecutive bridge ticks. `display_ms` uses sorted
positive presentation timestamps, including generated frames. Missing
callbacks or zero timestamps alone do not prove dropped frames. `longest`
lists up to ten tick intervals with available hitch information. Sample
percentiles use the zero-based index `floor((n-1)*p)`.

For each generated, rendered, next-generated sequence with valid timestamps,
`generated_to_real_ms` and `real_to_generated_ms` give the two display gaps.
`pair_imbalance_ms` measures their absolute difference. Inspect the tail of
`display_ms` as well as the median. `interp_gpu_ms` covers the interpolation
command buffer including its final display pass. It excludes the earlier
motion snapshot and scene capture. `projected` counts projected frames
with valid GPU timing, so a fallback to MetalFX is visible in the report.

`fg_us` and `real_us` measure drawable acquisition. `cb_us`, `rc_us` and
`free_us` accumulate CPU time for command buffer commits, residency commits
and handle releases. Concurrent operations can overlap and counters may
straddle a tick boundary. `pending` and `peak` track outstanding timed
command buffers. Shader translation overlap is elapsed wall time, not a
measurement of time blocked on compilation.

## Metal 4 live command path (macOS 26+)

- **`WINMAC_METAL4_CMD=1`** *(default `0`)*: Opts into the Metal 4 command
  submission path (`MTL4CommandQueue`, `MTL4CommandAllocator` ring,
  `MTL4CommandBuffer`, `MTL4ArgumentTable`, unified compute/blit/RT encoding,
  disjoint upload/blit barrier coalescing, and TBDR fragment-only render pass
  pipelining) on macOS 26+ Apple Silicon GPUs supporting `MTLGPUFamilyMetal4`.
  Automatically falls back to Metal 3 on older macOS or GPUs. Works with both
  Metal 3 and Metal 4 (`WINMAC_METAL_MTL4_COMPILER=1`) pipeline archives and
  preserves `WINMAC_FSR4=1` and `WINMAC_METALFX_FG=1` via shared-event
  synchronization. When combined with `WINMAC_METAL_GPU_TIMES=1..4`, uses
  pooled `MTL4CounterHeap` timestamp heaps feeding the same per-stage summary.
- **`WINMAC_MTL4_TBDR_PIPE`** *(default `1`)*: Fragment-only `MTLFence`
  pipelining between consecutive render passes (`0` forces full render-stage
  waits).
- **`WINMAC_MTL4_BLIT_COALESCE`** *(default `1`)*: Coalesces disjoint buffer
  and texture blit barriers (`0` disables, `1` uses 64×64 tile-rounded texture
  regions, `2` uses exact texture boxes).
- **`WINMAC_MTL4_HALT_ON_FAULT`** *(default `1`)*: Halts further Metal 4
  submissions on fatal GPU faults (`AccessRevoked` / `iogpu=11`) or repeated
  timeouts (3 in 15 s) to protect WindowServer.
- **`WINMAC_METAL_TRACE=<folder>`** *(default off; macOS 27)*: writes whole frames as a `.gputrace` on request, for
  `tools/macos/trace-ab.py`. Needs `MTL_CAPTURE_ENABLED=1` from the start of the process. `docs/frame-trace.md`;
  `tools/macos/record-frame.sh` sets all of it.
- **`WINMAC_MTL4_WAIT_SECS`** *(default `20`, range `6`–`60`)*: Bounded wait
  before tripping the Metal 4 halt breaker on a stalled ring slot.
- **`WINMAC_MTL4_MESH_WAR`** *(default `1`)*: Toggles an unused mesh/object
  argument-table slot before mesh draws to work around macOS 26 dirty-tracking
  issues.
- **`WINMAC_MTL4_RT_SPLIT`** *(default `0`, disabled)*: Optionally splits
  compute encoders after N indirect compute dispatches to aid debugging
  long-running IOGPU command buffers.
- **`WINMAC_MTL4_FX`** *(default `1` when `WINMAC_METAL4_CMD=1`)*: Encodes
  `MTL4FXTemporalScaler`, `MTL4FXSpatialScaler`, and
  `MTL4FXFrameInterpolator` inline on the Metal 4 command queue (eliminating
  cross-queue handoffs during upscaling and presentation, while keeping
  `WINMAC_FSR4=1` on its shared-event Metal 3 bridge). Set `WINMAC_MTL4_FX=0`
  to force the Metal 3 MetalFX fallback for A/B testing. Not measured on any Apple family yet.
- **`WINMAC_MTL4_QUEUE_RECOVERY`** *(default `1` when `WINMAC_METAL4_CMD=1`)*:
  Replaces a Metal 4 command queue (`mtl4_queue` or `mtl4_disp_queue`) with a
  fresh `MTL4CommandQueue` on the same device when macOS revokes it, hits
  repeated timeouts, or silently ignores submitted work while advancing fences
  (capped at 32 replacements before falling back to the halt breaker). Adapted
  from earlier GPL-3.0-or-later projects (see NOTICE). Set `0`
  to disable queue replacement and keep the immediate halt breaker. Not measured on any Apple family yet.
- **`WINMAC_MTL4_DISPLAY_HOLD`** *(default `0`; `1` in `profiles/m5-air-16gb.txt`)*:
  `1`: a finished picture goes to the display queue when the main Metal 4 queue
  has made it. Otherwise the display queue gets it at once and waits for the
  main queue on the GPU. In each of four freezes of 4 s whose log has times,
  the main queue stood half way through a command buffer until that wait ran
  out, 4.00 s after the picture was handed over, and went on 2 to 10 ms later.
  The picture starts about 0.1 ms later; frames and GPU time are the same
  (718 frames in 6 s of the bridge's soak program either way). With frame
  generation the same thread shows the pictures ("When a picture is handed
  over"). Not used while Apple's frame recorder runs. The freeze was not
  reproduced outside the title (`tools/metal/bridge/disp-hold.h`).
- **`WINMAC_MTL4_HANDOVER_CHECK`** *(default `1` with `WINMAC_METAL4_CMD=1`)*:
  Each frame the Metal 4 queue waits for the Metal 3 command buffer that runs
  FSR 4. If the GPU's answer is missed, macOS 27 lets the queue go on only
  after 4.00 s, without an error. With this the CPU answers too once that
  command buffer is complete (`tools/metal/bridge/mtl4-handover.h`). `0`: the
  GPU's answer alone. With a kept log (`play-logged.sh`,
  `WINMAC_METAL_CPU_TIMES=1`) these say where a long frame was: `the Metal 4
  queue stood still`, `the display queue started a picture`, `the GPU had
  nothing to run for`. Whether the missed answers of a session are cured by it
  is not measured in the title.
- **`WINMAC_MTL4_GPU_TRAIL`** *(default `1` when `WINMAC_METAL4_CMD=1`)*:
  Stamps a lightweight GPU breadcrumb serial at the end of each Metal 4
  submission and keeps a 64-entry ring of bound pipeline handles and
  draw/dispatch/RT counts so any fault or silent queue skip logs the first
  uncompleted submission. Set `0` to disable. Not measured on any Apple family yet.
- **`WINMAC_MTL4_TEST_QUEUE_REPLACE`** *(default `0`, test-only)*: When set to
  a positive submission count `N`, forces a live `MTL4CommandQueue`
  replacement once `last_serial >= N` and probes the replacement queue.
- **Note on `WINMAC_METAL_GPU_TIMES` with `WINMAC_METAL4_CMD=1`:** Metal 4
  `MTL4CounterHeap` timestamps (`writeTimestampIntoHeap:`) drain prior GPU work
  in the command buffer; use `WINMAC_METAL_GPU_TIMES=1..4` for pass attribution
  and leave it off (`0`) when benchmarking frame rate.


