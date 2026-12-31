![AeroFrame. Built for the Air. Less hardware. More performance.](docs/images/aeroframe.svg)

# AeroFrame · Public Beta 0.1.0

AeroFrame runs one Xbox Series title you own on an Apple Silicon Mac. It is made for the **MacBook Air with 16 GB**: a native Metal backend, FSR 4 Lite upscaling, optional AMD Redstone frame generation and a launcher that picks sensible settings for your Mac.

[![Support AeroFrame](docs/images/support.svg)](https://ko-fi.com/juanmediabuyer)

**No game is included, and none can be downloaded here.** You need your own lawful copy, in its original folder. AeroFrame is an independent project, not affiliated with or endorsed by any game developer or publisher, Apple, AMD, Microsoft or CodeWeavers.

## What to expect

Measured from the logs of real play on **one** Mac, a MacBook Air M5 (8 GPU cores, 16 GB):

| Profile | Output, rendered at | Native FPS | Displayed FPS | Played |
|---|---|---|---|---|
| **Balanced** (recommended) | 1920×1080, 50 % | 25 | 45 with AMD Redstone | about 10 minutes; a lighter version of it 73 minutes |
| **City Performance** (experimental) | 1920×1080, 46 % | not measured | not measured | not yet; Balanced for dense traffic, which there fell to 16 to 20 native FPS |
| **Performance** | 1280×720, 60 % | 25 to 27 | the same: no frame generation at this size | 74 minutes |
| **Fidelity** (experimental) | 1920×1080, 50 %, more of the console's detail | not measured | not measured | not yet |

**Native FPS** is what the game renders and what your controls feel like. **Generated FPS** are pictures made in between. **Displayed FPS** is both together. AeroFrame shows them apart everywhere and adds no limit to native FPS. It does not reach a steady 30 native FPS on this Mac.

On every other Mac AeroFrame is **experimental**: it starts with cautious settings and says so.

## Requirements

- Apple Silicon Mac with 16 GB of memory or more, macOS 15 or newer. FSR 4 and frame generation need macOS 26.
- Rosetta 2, the Xcode Command Line Tools and [Homebrew](https://brew.sh). FSR 4 needs the full Xcode with its Metal toolchain.
- About 15 GB of free disk space, and an hour for the first setup.
- Apple's **Game Porting Toolkit** `.dmg`, which you download yourself with an Apple account.
- Your own copy of the title.

## Install

1. Get the ZIP from [Releases](https://github.com/JuanMediaBuyer/AeroFrame/releases) and extract all of it to a folder you can write to. Keep `AeroFrame.app` beside `setup.sh`.
2. Open `AeroFrame.app`. It is not notarized: [START HERE.txt](START%20HERE.txt) says how to allow it. From a source checkout, run `Build Launcher.command` first.
3. Follow **Setup**: choose the Game Porting Toolkit `.dmg` and run setup.
4. In **Setup**, install **FSR 4** and **AMD Redstone**. Both are optional downloads; the Balanced profile is made for them.
5. Choose your game's `.exe`, pick a profile and click **Launch Game**.

The first start translates shaders and is slow, with things missing. When the counter says `0 left`, quit and start again.

**Coming from WinMac?** Your saves, F10 settings and controls are used where they are. AeroFrame takes over the game's location and control options, not the earlier picture options.

## Help

[Troubleshooting](docs/TROUBLESHOOTING.md) · [Known limitations](docs/KNOWN-LIMITATIONS.md) · [Changelog](CHANGELOG.md) · [Tuning guide](docs/tuning.md) · [Engine guide](docs/engine-guide.md) · [Native ARM64 (optional)](docs/macos-arm64.md) · [Developing](DEVELOPING.md)

Bug reports, questions, ideas and results all go to **[GitHub Issues](https://github.com/JuanMediaBuyer/AeroFrame/issues)**. To report a problem, use **Logs → Save clean log** and **Export benchmark**. Both files stay on your Mac until you share them. Never post game files or saves.

## Support AeroFrame

AeroFrame is free, and every feature stays free. If it helps you, you can support its development on Ko-fi: **https://ko-fi.com/juanmediabuyer**. Giving is voluntary and unlocks nothing. It goes to AeroFrame's maintainer, not to the authors of the projects it is built on.

## Privacy

AeroFrame sends nothing: no telemetry, no account, no update check. It downloads only what you approve in Setup. **Logs → Save clean log** takes out your name, folders, e-mail and network addresses, serial numbers and keys; read the file before you post it.

## Licence and credits

GPL-3.0-or-later, see [LICENSE](LICENSE). Source: https://github.com/JuanMediaBuyer/AeroFrame. AeroFrame is a modified version of WinMac, changed from December 2026 on.

Contains code from WinMac by sahib453 and the WinMac contributors<br>
https://github.com/sahib453/WinMac

It also holds parts of other free projects. [NOTICE](NOTICE) names each author, what comes from them and what was changed; [Third-party licences](docs/THIRD-PARTY.md) lists every dependency. None of these authors made, reviewed or endorse AeroFrame.
