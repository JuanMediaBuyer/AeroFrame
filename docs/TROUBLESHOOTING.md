# Troubleshooting

| What you see | What to do |
|---|---|
| macOS will not open AeroFrame.app | It is not notarized. Follow steps 2 and 3 of `START HERE.txt` |
| "Can't find its source files" | macOS runs a temporary copy. Run `xattr -dr com.apple.quarantine <the AeroFrame folder>` and open it again |
| The app opens without a window | macOS is asking whether it may use the folder it is in. Click **Allow**, or turn it on in System Settings → Privacy & Security → Files and Folders |
| Setup stops | Open **Logs**: the last lines say why. Setup can be run again; finished steps are skipped |
| FSR 4 will not install | It needs macOS 26 and Xcode with the Metal toolchain: `xcodebuild -downloadComponent MetalToolchain` |
| Black screen, very low FPS or missing things on the first start | Shaders are being translated. Wait for `0 left` on the counter, quit, start again |
| Still slow later | Choose **City Performance**; close other apps, above all browsers; use the power adapter; let the Mac cool. A MacBook Air has no fan and slows down when hot |
| Long pauses, or the game closes by itself | Usually memory. Choose **Performance**, close other apps, keep 20 GB of disk free |
| Displayed FPS does not rise with frame generation | It is skipped when there is no time for it, so that native FPS stays as high as it can. Look at **Generated FPS** in the benchmark |
| 3× or 4× looks the same as 2× | A MacBook Air's screen shows 60 pictures a second. They are for faster screens |
| Controls feel late | Turn frame generation off under **Graphics**. It always adds some delay |
| Dark specks in the distance, or light that looks wrong indoors, with **Natural Light** | Choose **City Performance**: the same settings with the earlier lighting. Please report it |
| Odd flashes, blinking scenery | **Graphics → World → Scenery flicker fix**; more in the [tuning guide](tuning.md#8-when-something-is-wrong) |
| A change in the launcher does nothing | The F10 menu's saved choice wins. Set that row to `default` in the game |
| The game hangs | Close its window. If that fails, run in the AeroFrame folder: `WINEPREFIX="$PWD/target/wineprefix-play" target/wine-cx/bin/wineserver -k` |
| Sound crackles | [Mac reference](macos.md), "Reading a stuttering run" |

## Start over with the settings

**Graphics → Reset launch options** goes back to Balanced. It does not touch your game, saves, controls or F10 settings.

## Report a problem

1. Play until it happens, then quit.
2. **Logs → Save clean log**, and **Export benchmark → Save to Downloads**.
3. Read both files, then attach them through **Support → Issues and feedback** ([issues](https://github.com/JuanMediaBuyer/AeroFrame/issues)), with your Mac's model, memory and macOS version.

Never attach game files, saves, GPU captures or the raw files in `bench-logs`.
