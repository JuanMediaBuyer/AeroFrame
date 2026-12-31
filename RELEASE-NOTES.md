# AeroFrame 0.1.0, Public Beta

*Built for the Air.*

The first public beta of AeroFrame, a compatibility layer that runs one Xbox Series title you own on an Apple Silicon Mac. It is a modified version of WinMac, tuned on a MacBook Air M5 with 16 GB.

**No game is included.** You need your own lawful copy. AeroFrame is an independent project, not affiliated with or endorsed by any game developer or publisher, Apple, AMD, Microsoft or CodeWeavers.

## Highlights

- A launcher with setup, five game profiles, controls, clean logs and benchmark export.
- 1080p output with FSR 4 Lite, and optional AMD Redstone frame generation. Native, generated and displayed FPS are always shown apart.
- **City Performance**, the most played profile, and **Natural Light**, the same settings with corrected ambient light and distant shadows.
- No telemetry, no account, no update check.

## Measured

On one MacBook Air M5 (8 GPU cores, 16 GB), at 1080p with Redstone at 2×: 24 to 27 native FPS and 45 to 53 displayed, depending on the profile and the place. It is not a steady 30 native FPS. The [README](https://github.com/JuanMediaBuyer/AeroFrame#what-to-expect) has the figures of each session.

## Before you download

- Apple Silicon, 16 GB of memory or more, macOS 15 or newer; macOS 26 for FSR 4 and frame generation.
- The first setup builds Wine and the engine on your Mac. It takes about an hour and 15 GB.
- You also need Apple's Game Porting Toolkit, from Apple, with your own Apple account.
- The app is not notarized. `START HERE.txt` says how to open it.
- Every Mac but the MacBook Air M5 is untested. Results from other Macs are welcome.

Please read the [known limitations](https://github.com/JuanMediaBuyer/AeroFrame/blob/main/docs/KNOWN-LIMITATIONS.md) first.

## Files

- `AeroFrame-0.1.0-beta-macOS-arm64.zip`: the launcher and the complete source.
- `AeroFrame-0.1.0-beta-macOS-arm64.zip.sha256`: its checksum. With both files in one folder: `shasum -a 256 -c AeroFrame-0.1.0-beta-macOS-arm64.zip.sha256`

## Credits and licence

GPL-3.0-or-later. Contains code from WinMac by sahib453 and the WinMac contributors (https://github.com/sahib453/WinMac), parts of HybridMac by bobaknabe, parts of Silica by Silica01, and parts of other free projects named in [NOTICE](https://github.com/JuanMediaBuyer/AeroFrame/blob/main/NOTICE). None of them made, reviewed or endorse AeroFrame.

Problems and feedback: https://github.com/JuanMediaBuyer/AeroFrame/issues

AeroFrame is free. If you enjoy the project, consider supporting its continued development: [PayPal](https://paypal.me/JuanMediabuyer) · [Ko-fi](https://ko-fi.com/juanmediabuyer). Donations are optional and unlock nothing.
