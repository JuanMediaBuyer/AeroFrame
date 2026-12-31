# Changelog

AeroFrame, https://github.com/JuanMediaBuyer/AeroFrame

## Public Beta 0.1.0 (31 December 2026)

The first release under the name AeroFrame. Its engine is a modified WinMac 0.1.13; [NOTICE](NOTICE) says what came from whom.

**New in AeroFrame**
- A new launcher: Play, Graphics, Performance, Controls, Logs, Support and About, with an original icon and design.
- Hardware detection (chip, GPU cores, memory) and five game profiles: Balanced, City Performance, Natural Light, Performance and Fidelity. Cautious settings on Macs that were not tested.
- Benchmark export in two clicks, with native, generated and displayed FPS kept apart.
- Clean logs to share: names, folders, addresses, serial numbers and keys are taken out.
- Setup for AMD Redstone, and for its networks on the Neural Engine, in the launcher.
- A **Support** page with optional donation links (PayPal and Ko-fi), and links to GitHub, its issues for problems and feedback, and new versions. They are set in `aeroframe-links.json`.
- The game's window, the F10 menu and the shader window carry the new name and colours.

**The engine, against WinMac 0.1.13**
- Tuned for the MacBook Air M5 with 16 GB: memory given back earlier, fewer pauses from streaming, less work for the GPU per frame. Each change is listed in [docs/m5-air-optimizations.md](docs/m5-air-optimizations.md).
- FSR 4 Lite at output sizes up to 2560×1440.
- AMD Redstone frame generation at 2× (3× and 4× to choose) without a limit on native FPS.
- Motion blur, depth of field and heat haze off by default.
- Driving through the dense city: the thread every frame waits for no longer waits for helpers that have no core yet (`WINMAC_METAL_UPLOAD_NEAR`), nearly empty texture memory goes back to macOS (`WINMAC_METAL_HEAP_COMPACT`), and upload memory has about the size used (`WINMAC_METAL_STAGING_FIT`).
- Streamed files are unpacked by the engine's own decoder, 1.18 times as fast on the game's streams, each one checked (`WINMAC_DSTORAGE_ZLIB=whole`), and the log says once a minute what the processor did and for whom. City Performance puts the threads that record the picture before the game's other workers.
- The reflections of metal and other opaque surfaces no longer keep patches of an earlier frame (`WINMAC_METAL_REFLECT_CLEAR`), and the reflections of the scene and their history work again (`WINMAC_METAL_RESOLVE_IMAGES`).
- Natural Light: the warm light of a sky stays when the camera tilts away from it (`WINMAC_AMBIENT_WORLD`), and things beyond the shadow maps are no longer all in full sun (`WINMAC_DISTANT_SUN`).

**Removed**
- WinMac's update check, community server, mirrors and donation links. AeroFrame makes no connection by itself.
