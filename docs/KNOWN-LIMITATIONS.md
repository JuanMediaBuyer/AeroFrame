# Known limitations of Public Beta 0.1.0

**Tested on one Mac.** The profiles were made and played on a MacBook Air M5 with 8 GPU cores and 16 GB. Everything else, other M5 Macs included, is experimental and marked so in the launcher. Less than 16 GB is not supported.

**The final build has not been played yet.** The figures in the README come from sessions on 28 and 29 December 2026. Later changes, among them 3× and 4× frame generation and the Neural Engine option, are compiled and checked but not played.

**Frame rate**
- About 25 native FPS on the MacBook Air M5, not a steady 30. Dense city streets are the slowest: a drive on 30 December spent 27 % of its time under 20. Later changes aim at that and have not been played.
- A fanless Mac slows down as it warms up.
- Frame generation raises displayed FPS only, adds some delay, and can show faults around fast objects and thin lines.
- AMD Redstone needs an output of 1920×1080 or more, so the Performance profile (1280×720) runs without frame generation. MetalFX can be chosen there.
- 3×, 4× and the Neural Engine option are experimental and off by default; City Performance has the Neural Engine on where it is prepared.

**Picture**
- The Air profiles use half the game's crowds and traffic, 70 % of its draw distance and its low preset, with some settings put back by Balanced and more by Fidelity. That is a trade for frame rate; **Graphics → World** changes it.
- The picture is rendered at half the output size in each direction and scaled up, so fine detail is softer than at full size.
- Motion blur, depth of field and heat haze are off by default.
- Lighting is a stand-in for the game's ray tracing: flatter, above all at night. Ray tracing can be chosen and is too slow for a 16 GB Air.
- Some scenery can blink or appear late.

**Setup**
- Not notarized by Apple: macOS asks before the first start.
- Wine and the engine are built on your Mac, which takes about an hour. Apple's Game Porting Toolkit must be downloaded by you.
- FSR 4 comes from a community Metal port and needs macOS 26. On M1 to M4 it costs more GPU time.
- The engine supports one build of one title. Others are not patched and are not expected to work.
- There is no automatic update.

**Names.** Folders, switches and files inside the engine still say WinMac or `WINMAC_`. They are kept on purpose, so that saves, caches and the work of other projects go on fitting.
