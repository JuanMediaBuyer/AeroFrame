![AeroFrame. Built for the Air. Less hardware. More performance.](docs/images/aeroframe.svg)

# AeroFrame · Public Beta 0.1.0

AeroFrame runs one Xbox Series title you own on an Apple Silicon Mac. It is made for the **MacBook Air with 16 GB**: a native Metal backend, FSR 4 Lite upscaling, optional AMD Redstone frame generation, and a launcher that picks sensible settings for your Mac.

**No game is included, and none can be downloaded here.** You need your own lawful copy, in its original folder. AeroFrame is an independent compatibility project. It is not affiliated with or endorsed by any game developer or publisher, Apple, AMD, Microsoft or CodeWeavers.

[Download](https://github.com/JuanMediaBuyer/AeroFrame/releases) · [Install](#install) · [Known limitations](docs/KNOWN-LIMITATIONS.md) · [Troubleshooting](docs/TROUBLESHOOTING.md) · [Changelog](CHANGELOG.md)

## What to expect

These figures come from the logs of real play on **one** Mac: a MacBook Air M5 (8 GPU cores, 16 GB) with macOS 27, FSR 4 Lite and AMD Redstone at 2×.

| Profile | Output, rendered at | Native FPS | Slowest tenth under | Displayed FPS | Played |
|---|---|---|---|---|---|
| **Balanced** (default) | 1920×1080, 50 % | 24 | 20 | 45 to 52 | 37 minutes, on an earlier build |
| **City Performance** | 1920×1080, 46 % | 27 | 24 | 51 to 53 | 4 hours in two sessions |
| **Natural Light** | 1920×1080, 46 % | 25 | 23 | 50 | 36 minutes |
| **Performance** | 1280×720, 60 % | 25 to 27 | not recorded | the same, no frame generation | 74 minutes, on an earlier build |
| **Fidelity** (experimental) | 1920×1080, 50 %, more of the console's detail | not measured | not measured | not measured | not yet |

The sessions were different drives through the game, not a controlled comparison, so small differences between rows prove nothing.

- **Native FPS** is what the game renders and what your controls feel like.
- **Generated FPS** are pictures made in between.
- **Displayed FPS** is both together. AeroFrame always shows them apart.

AeroFrame adds no limit to native FPS. It does not reach a steady 30 native FPS on this Mac. On every other Mac it is **experimental**: it starts with cautious settings and says so.

## Requirements

- Apple Silicon Mac with 16 GB of memory or more.
- macOS 15 or newer. FSR 4 and frame generation need macOS 26.
- Rosetta 2, the Xcode Command Line Tools and [Homebrew](https://brew.sh). FSR 4 needs the full Xcode with its Metal toolchain.
- About 15 GB of free disk space, and an hour for the first setup.
- Apple's **Game Porting Toolkit** `.dmg`, which you download yourself with an Apple account.
- Your own copy of the title. One build of it is supported.

## Install

1. Get the ZIP from [Releases](https://github.com/JuanMediaBuyer/AeroFrame/releases) and extract all of it to a folder you can write to. Keep `AeroFrame.app` beside `setup.sh`.
2. Open `AeroFrame.app`. It is not notarized: [START HERE.txt](START%20HERE.txt) says how to allow it. From a source checkout, run `Build Launcher.command` first.
3. Follow **Setup**: choose the Game Porting Toolkit `.dmg` and run setup.
4. In **Setup**, install **FSR 4** and **AMD Redstone**. Both are optional downloads; the 1080p profiles are made for them.
5. Choose your game's `.exe`, pick a profile and click **Launch Game**.

**The first start is slow.** The game's shaders are translated for your Mac: expect a black screen for a minute, then 1 to 15 FPS for ten minutes or more, with water, effects or objects missing. When the counter at the top left says `0 left`, quit and start again.

**Coming from WinMac?** Your saves, F10 settings and controls are used where they are. AeroFrame takes over the game's location and control options, not the earlier picture options.

## Recommended settings for a 16 GB MacBook Air

- Start with **City Performance**. It is the most played profile and had the highest native FPS at 1080p. For better light on beaches, at sunset and in the distance, try **Natural Light**; what it costs in play has not been measured.
- Leave frame generation at **2×**. The Air's screen shows 60 pictures a second, so 3× and 4× add nothing there.
- Leave ray tracing off. It is too slow for this Mac.
- Close other apps, browsers above all, and keep 20 GB of the disk free.
- Use the power adapter and a hard, cool surface. The Air has no fan and slows down when it is hot.

## Using it

- **Play** has the profiles and shows what the next start will use. **Graphics** and **Performance** change single options.
- In the game, **F10** (or fn + F10) opens the settings menu. What you save there wins over the launcher.
- Click the window to capture the mouse; F6 or Option + Esc releases it. Game pads work.
- **Logs → Export benchmark** writes the figures of your last session.

## Help

[Troubleshooting](docs/TROUBLESHOOTING.md) · [Known limitations](docs/KNOWN-LIMITATIONS.md) · [Tuning guide](docs/tuning.md) · [Engine guide](docs/engine-guide.md) · [Native ARM64 (optional)](docs/macos-arm64.md) · [Developing](DEVELOPING.md)

Bug reports, questions, ideas and results all go to **[GitHub Issues](https://github.com/JuanMediaBuyer/AeroFrame/issues)**. To report a problem, use **Logs → Save clean log** and **Export benchmark**. Both files stay on your Mac until you share them. Never post game files or saves.

## Privacy

AeroFrame sends nothing: no telemetry, no account, no update check. It downloads only what you approve in Setup. **Logs → Save clean log** takes out your name, folders, e-mail and network addresses, serial numbers and keys; read the file before you post it.

## Licence and credits

GPL-3.0-or-later, see [LICENSE](LICENSE). Source: https://github.com/JuanMediaBuyer/AeroFrame. AeroFrame is a modified version of WinMac, changed from December 2026 on.

Contains code from WinMac by sahib453 and the WinMac contributors<br>
https://github.com/sahib453/WinMac

It also holds parts of other free projects. [NOTICE](NOTICE) names each author, what comes from them and what was changed; [Third-party licences](docs/THIRD-PARTY.md) lists every dependency. None of these authors made, reviewed or endorse AeroFrame.

## Support AeroFrame

AeroFrame is free. If you enjoy the project, consider supporting its continued development: [PayPal](https://paypal.me/JuanMediabuyer) · [Ko-fi](https://ko-fi.com/juanmediabuyer)

Donations are optional and unlock nothing. They go to AeroFrame's maintainer, not to the authors of the projects it is built on.
