# Known limitations of Public Beta 0.1.0

**Tested on one Mac.** The profiles were made and played on a MacBook Air M5 with 8 GPU cores and 16 GB. Everything else, other M5 Macs included, is experimental and marked so in the launcher. Less than 16 GB is not supported.

**Little played so far.** The engine in this release was played for 36 minutes on 31 December 2026, with Natural Light. City Performance was played for four hours on two builds just before it; the figures for Balanced and Performance come from earlier ones. The Fidelity profile, 3× and 4× frame generation and ray tracing were not played. Native ARM64 was played once, for half an hour.

**Frame rate**
- 24 to 27 native FPS at 1080p on the MacBook Air M5, not a steady 30. Dense city streets are the slowest: with Balanced, a drive on 30 December spent 27 % of its time under 20. City Performance stays above that most of the time.
- Single frames still take longer. In the last session one in twenty took more than 54 ms, and ten took over 100 ms.
- A fanless Mac slows down as it warms up.
- Frame generation raises displayed FPS only, adds some delay, and can show faults around fast objects and thin lines.
- AMD Redstone needs an output of 1920×1080 or more, so the Performance profile (1280×720) runs without frame generation. MetalFX can be chosen there.
- 3×, 4× and the Neural Engine option are experimental and off by default; City Performance and Natural Light have the Neural Engine on where it is prepared.

**Picture**
- The Air profiles use half the game's crowds and traffic, 70 % of its draw distance and its low preset, with some settings put back by Balanced and more by Fidelity. That is a trade for frame rate; **Graphics → World** changes it.
- The picture is rendered at about half the output size in each direction and scaled up, so fine detail is softer than at full size.
- Motion blur, depth of field and heat haze are off by default.
- Lighting is a stand-in for the game's ray tracing: flatter, above all at night. Ray tracing can be chosen and is too slow for a 16 GB Air.
- With Natural Light, only what is on the screen casts shadows beyond the shadow maps, so some far shadows still come late.
- Some scenery can blink or appear late.

**Setup**
- Not notarized by Apple: macOS asks before the first start.
- Wine and the engine are built on your Mac, which takes about an hour. Apple's Game Porting Toolkit must be downloaded by you.
- FSR 4 comes from a community Metal port and needs macOS 26. On M1 to M4 it costs more GPU time.
- The engine supports one build of one title. Others are not patched and are not expected to work.
- There is no automatic update.

**Names.** Folders, switches and files inside the engine still say WinMac or `WINMAC_`. They are kept on purpose, so that saves, caches and the work of other projects go on fitting.
