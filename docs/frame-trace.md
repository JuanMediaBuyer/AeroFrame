# A real frame, taken apart without the title

A session can write one of its frames to disk (macOS 27, native Metal backend). That frame can then be replayed, timed
encoder by encoder and shader by shader, and replayed again with other versions of its shaders, as often as needed and
without the title. `docs/frame-replay.md` is about another tool, which replays small synthetic passes.

## 1. Take a frame

```bash
WINMAC_GAME_EXE=/path/to/the/title.exe tools/macos/record-frame.sh
```

That is all of it: no other stage runs. First the pipelines of earlier sessions are compiled for the recorder, some
minutes the first time (below); then the title starts by itself. Load the save and drive in the city. From minute 4 on (or the minutes given as an
argument) the frame is taken by itself as soon as the GPU has been busy for 15 seconds. The picture stands still while it is
written, up to three minutes (157 s for 10.8 GiB on an M5 Air); then quit the title. The frame is as large as the GPU memory of the title (7 to 11 GB) and
holds the title's data: it stays on this Mac, in `~/Downloads/WinMac-frames`, never in the checkout. 22 GB have to be free
at the start (`WINMAC_FRAMES=<folder>` puts it on another disk). If the disk is too full when the frame is due, WinMac
tries again every five seconds for three minutes.

**Never play on under the recorder.** Apple's recorder keeps something of every Metal call for as long as the process
lives: swap grew from 1.4 to 17.6 GB in 40 minutes of play, 7 MB a second, and the frame rate fell with it. The same
bridge in a test program grew 1.2 MB a second with the recorder and not at all without. `record-frame.sh` closes the title
three minutes after the frame is written, or when less than 4 GB of the disk are free.

When the title is gone, `trace-ab.py check` replays the frame twice: the same encoders, the same bytes in a sample of its
textures and buffers. `check.txt` beside the frame says so.

`tools/macos/session.sh` does this first, then `evaluate.sh`, then the native ARM64 comparison, and goes on where it
was stopped. The shaders are prepared first, without the recorder, and the prepared cache serves the recorded
session.

**The recorder and the pipeline archives do not go together.** One call to `-[MTLDevice newArchiveWithURL:error:]` makes
Apple's recorder refuse every later capture of that process, of the device, of a queue or of a scope alike: "Capturing
Metal 4 Device is not supported.", with the call named in the error's failure reason (macOS 27.0.1). The first session
in play was refused for that after 14 minutes. Metal 4 itself is recorded and replayed without trouble. So under
`MTL_CAPTURE_ENABLED=1` the bridge neither reads nor writes its archives, they stay on the disk as they are, and
pipelines are compiled again from the cached libraries. macOS keeps what a process compiled under the recorder, which is
why `record-frame.sh` compiles them once before the title starts, in a clone of the cache.
Archives in a compile's options do worse: they end the process (`tools/metal/msc-probes/recorder-archives.m`).

The bridge tries an empty capture (1 ms) at the first submission and once a minute. If it is refused, the log says
`UNABLE` with Apple's reason, the file `unable` appears in the folder and `record-frame.sh` closes the title at once.
A queue as the thing to capture (`MTL4CommandQueue`) works too but holds the same work as the device and is refused for
the same reasons; a capture scope of a Metal 4 queue ends in an exception of Apple's.

By hand: `MTL_CAPTURE_ENABLED=1 WINMAC_METAL_TRACE=<folder> WINMAC_MTL4_WAIT_SECS=60`, then
`echo 1 > <folder>/go` (1 to 4 frames). The file becomes `taken`, or `refused` with the reason in the log: for three
minutes less than 6 GiB would have stayed free on the disk, or the variable was not there from the start.
Measured with 7.5 GiB in 26,000 buffers: 18.5 s, 7.2 GB on the disk, 180 MB of memory more.

## 2. Where its time goes

```bash
tools/macos/trace-ab.py costs <frame.gputrace> --names names.txt
```

FSR 4 can be recorded and replayed like the rest (tried through the bridge at 864x486 to 1920x1080: 2.3 ms, 14 kernels).

Every encoder with its milliseconds and what holds it up, every shader with its share. The GPU's clock is fixed
(`--gpu-state high`) and encoders run one after another, so the sum is not the frame time of the title; compare parts.

Programs have names once `names.txt` lists them. `tools/metal/shader-stats/translate` writes the containers the title's
cache was made from, and `trace-ab.py keys <folder> <program names> names.txt` their keys. On an M5 Air 118 of the 120
busiest compute programs came out byte for byte as in the title's cache.

## 3. Another version of a shader

```bash
translate <bits> new <program.cdxil>            # tools/metal/shader-stats/translate
convert libs new/<program>.dxil                 # tools/metal/shader-stats/convert.m
tools/metal/trace-swap.py list <frame>          # libraries by the SHA-256 of their bytes
tools/metal/trace-swap.py swap <frame> <copy> <old library>=libs/<program>.metallib
cp -Rc <frame> <same>                           # the noise: a trace against itself
tools/macos/trace-ab.py ab <frame> <same> <copy> --rounds 5
tools/macos/trace-ab.py same <frame> <copy> <resource path>...
```

A copy takes no room but for what differs. The new library must take the same arguments: translate with the settings the
frame was recorded with and change one. A difference smaller than the one between `<frame>` and `<same>` is none.

One `gpudebug` session at a time: with three open, every `gpudebug` command waited for ever. `gpudebug --terminate all`
ends what an interrupted run left.
