// SPDX-License-Identifier: GPL-3.0-or-later
// What AeroFrame.app shares and what its profiles ask for, on made-up logs: tools/macos/tests/launcher.sh runs it.
import AppKit
import Foundation

@main
struct ReportTests {
    static func redaction() {
        let r = Redactor(game: "/Volumes/Big Disk/My Games/title.exe", folder: "/Volumes/Big Disk/My Games", home: "/Users/pat.example",
                         names: ["pat.example", "Pat Q. Example", "Pats-MacBook-Air", "C02XYZ12ABCD"])
        let dirty = [
            "launch /Volumes/Big Disk/My Games/title.exe",
            #"dir="Z:\Volumes\Big Disk\My Games" and "Z:\\Volumes\\Big Disk\\My Games\\data""#,
            #"home /Users/pat.example/Library Z:\Users\pat.example\x Z:\\Users\\pat.example\\y"#,
            "other /Users/Sam Smith/Downloads/a.log", #"/Volumes/Backup of Sam/x"#,
            "mail pat@example.com and PAT.EXAMPLE on pats-macbook-air.local, Pat Q. Example",
            "serial C02XYZ12ABCD id 0F8FAD5B-D9CB-469F-A165-70867728950E",
            "net 192.168.1.23 fe80:0:0:0:1c2b:3d4e:5f60:7a8b aa:bb:cc:dd:ee:ff",
            "API_KEY=abc123 token: xyz987 Authorization: Bearer qwerty.1 github_token=\"ghp_zzz\""
        ]
        let out = dirty.map(r.clean).joined(separator: "\n")
        for word in ["Big Disk", "My Games", "title.exe", "pat.example", "Pat Q", "pats-macbook", "Pats-Mac", "Sam Smith", "Backup of Sam", "example.com",
                     "C02XYZ", "0F8FAD5B", "192.168", "fe80", "aa:bb", "abc123", "xyz987", "qwerty", "ghp_zzz"] {
            precondition(!out.localizedCaseInsensitiveContains(word), "\(word) is still in:\n\(out)")
        }
        // What helps to find a fault stays.
        let useful = "2026-12-30T15:50:35.503306Z INFO winmac_gpu::metal: metal frame summary frame=5120 fps=25.61 gpu_ms=38.7 drivers/c/users/crossover/AppData/Local/winmac 0x7ff612345678 v0.1.13 2560x1606"
        precondition(r.clean(useful) == useful, r.clean(useful))
        let long = Data((0..<5000).map { "line \($0) /Users/pat.example/x" }.joined(separator: "\n").utf8)
        let short = r.clean(log: long, head: 10, tail: 20)
        precondition(short.contains("4970 lines left out") && short.contains("line 4999 ~/x") && !short.contains("pat.example"))
        // The names of this Mac's own user are found and taken out as well.
        let own = Redactor()
        precondition(!own.clean("at \(NSHomeDirectory())/x by \(NSUserName())").contains(NSUserName()) || NSUserName().count < 3)
        print("log redaction passed")
    }

    static func benchmark() {
        var log = "winmac switches: PROFILE=balanced-1080p WINMAC_OUTPUT=1920x1080 WINMAC_GAME_DIR=Z:\\Users\\pat\\game WINMAC_FSR4_MODE=/Users/pat WINMAC_METALFX_FG=redstone\n"
        for i in 0..<120 {   // ten minutes; the first two slow
            let t = i * 5, fps = i < 24 ? 5.0 : i % 10 == 0 ? 20.0 : 25.0
            log += String(format: "\u{1b}[2m2026-12-30T10:%02d:%02d.000001Z\u{1b}[0m INFO metal frame summary \u{1b}[3mframe\u{1b}[0m\u{1b}[2m=\u{1b}[0m%d \u{1b}[3mfps\u{1b}[0m\u{1b}[2m=\u{1b}[0m%.2f gpu_ms=38.0 gpu_errors=0\n", t / 60, t % 60, i * 100, fps)
            if i >= 24 { log += "winmac_metal: frame generation by AMD Redstone: 25.0 real fps, 20.0 made, 45.0 shown; on the screen every 22 ms\n" }
        }
        let mac = MacInfo(chip: "Apple M5", model: "MacBook Air", gpuCores: 8, performanceCores: 4, memoryGB: 16, macOS: "27.0.1")
        let b = Benchmark(log: Data(log.utf8), mac: mac, app: "Test", engine: "0")!
        precondition(b.nativeFPS == 25 && b.generatedFPS == 20 && b.displayedFPS == 45, "\(b)")
        precondition(b.nativeMedian == 25 && b.nativeLow <= 25 && b.nativeLow >= 20 && b.generator == "AMD Redstone")
        precondition(abs(b.minutes - 595.0 / 60) < 0.01 && b.gpuMs == 38)
        precondition(b.settings["WINMAC_OUTPUT"] == "1920x1080" && b.settings["WINMAC_GAME_DIR"] == nil && b.settings["WINMAC_FSR4_MODE"] == nil)
        precondition(b.text.contains("Native FPS      25.0") && b.text.contains("Generated FPS   20.0") && b.text.contains("Displayed FPS   45.0"))
        precondition(!b.text.contains("pat") && b.text.contains("MacBook Air M5, 8-core GPU, 16 GB"))
        // Without frame generation what is shown is what was rendered, and nothing is called generated.
        let plain = log.split(separator: "\n").filter { !$0.contains("frame generation by") }.joined(separator: "\n")
        let off = Benchmark(log: Data(plain.utf8), mac: mac)!
        precondition(off.generatedFPS == 0 && off.displayedFPS == off.nativeFPS && off.nativeFPS > 23 && off.nativeFPS < 25)
        precondition(Benchmark(log: Data("setup: done\n".utf8), mac: mac) == nil && Benchmark(log: Data(), mac: mac) == nil)
        print("benchmark report passed")
    }

    static func plans(_ root: URL) throws {
        let was = (Settings.frameGeneration, Settings.fsrNative)
        Settings.frameGeneration = true
        defer { Settings.plan = nil; (Settings.frameGeneration, Settings.fsrNative) = was }
        // The Air: a profile's file, FSR 4 Lite and Redstone where they are installed.
        let lines = LaunchPlan.lines(root: root, base: "m5-air-16gb")
        var s = Settings()
        for look in GameProfile.allCases {
            Settings.plan = LaunchPlan(tuned: true, fsrInstalled: true, fsrNative: true, redstoneInstalled: true, lines: lines)
            s.look = look
            let env = s.environment
            precondition(env["PROFILE"] == look.file && FileManager.default.fileExists(atPath: root.path + "/tools/macos/profiles/\(look.file).txt"))
            precondition(env["WINMAC_FSR4"] == "412" && env["WINMAC_FSR4_MODE"] == "lite" && env["WINMAC_METALFX_FG"] == (look == .performance ? "0" : "redstone"))
            precondition(env["WINMAC_OUTPUT"] == nil && env["WINMAC_FG_PICTURES"] == nil && env["WINMAC_REDSTONE_NEURAL"] == nil && env["WINMAC_WINE_ARM64"] == nil)
            for off in ["WINMAC_DEPTH_OF_FIELD", "WINMAC_HEAT_HAZE", "WINMAC_MOTION_BLUR", "WINMAC_METAL_TEX_MIP_DROP"] { precondition(lines[look]![off] == "0", off) }
            // No profile and no page holds the frame rate down.
            precondition(!env.keys.contains { $0.contains("FPS_LIMIT") || $0.contains("FPS_CAP") || $0.contains("MAX_FPS") })
        }
        precondition(Set(GameProfile.allCases.map(\.file)).count == GameProfile.allCases.count && Settings().look == .balanced)
        let light = Set(lines[.light]!.filter { lines[.city]![$0.key] != $0.value }.keys)
        precondition(light == ["WINMAC_AMBIENT_WORLD", "WINMAC_DISTANT_SUN", "WINMAC_AMBIENT_REFLECT"], "\(light)")
        // The city's: Balanced's picture from a little less, and the Neural Engine only where it is prepared.
        precondition(lines[.city]!["WINMAC_TITLE_SET"] == lines[.balanced]!["WINMAC_TITLE_SET"] && lines[.balanced]!["WINMAC_REDSTONE_NEURAL"] == nil)
        for ready in [false, true] {
            Settings.plan = LaunchPlan(tuned: true, fsrInstalled: true, fsrNative: true, redstoneInstalled: true, neuralReady: ready, lines: lines)
            s = Settings()
            for look in [GameProfile.city, .light] {
            s.look = look
            let said = Dictionary(uniqueKeysWithValues: s.summary)
            precondition(said["Render scale"] == "46%" && said["Frame generation"] == "AMD Redstone 2× · " + (ready ? "Neural Engine" : "GPU") && s.changedPicture.isEmpty)
            }
        }
        s = Settings()
        func row(_ name: String) -> String { s.summary.first { $0.0 == name }!.1 }
        precondition(row("Resolution") == "1920 × 1080" && row("Render scale") == "50%" && row("Upscaling") == "FSR 4 Lite" && row("Frame generation") == "AMD Redstone 2× · GPU" && row("Runtime") == "Rosetta 2")
        s.look = .performance
        precondition(row("Resolution") == "1280 × 720" && row("Render scale") == "60%" && row("Frame generation") == "Off")
        // Redstone has no network for that size: chosen by hand it is off as well, and MetalFX is what it says.
        s.values["WINMAC_METALFX_FG"] = "redstone"
        precondition(s.environment["WINMAC_METALFX_FG"] == "0" && s.frameGenerationHint(redstoneInstalled: true).contains("stays off"))
        s.values["WINMAC_METALFX_FG"] = "1"
        precondition(s.environment["WINMAC_METALFX_FG"] == "1" && row("Frame generation") == "MetalFX 2×")
        s.values = [:]
        s.look = .balanced
        precondition(s.changedPicture.isEmpty)
        s.values["WINMAC_FG_PICTURES"] = "3"
        s.values["WINMAC_REDSTONE_NEURAL"] = "1"
        precondition(s.environment["WINMAC_FG_PICTURES"] == "3" && s.environment["WINMAC_REDSTONE_NEURAL"] == "1" && row("Frame generation") == "AMD Redstone 3× · Neural Engine")
        // Redstone's own options go to no other generator.
        s.values["WINMAC_METALFX_FG"] = "1"
        precondition(s.environment["WINMAC_FG_PICTURES"] == nil && s.environment["WINMAC_REDSTONE_NEURAL"] == nil && s.environment["WINMAC_METALFX_FG"] == "1")
        // A component that is not there is not asked for, and nothing takes its place unsaid.
        Settings.plan = LaunchPlan(tuned: true, lines: lines)
        s.values["WINMAC_METALFX_FG"] = "redstone"
        precondition(s.environment["WINMAC_METALFX_FG"] == "0" && row("Frame generation") == "Off")
        precondition(s.environment["WINMAC_FSR4"] == nil && s.environment[upscaler.id] == "temporal" && row("Upscaling") == "MetalFX temporal")
        // Any other Mac: cautious choices, each of which a choice of one's own replaces.
        for (native, installed, wanted) in [(false, true, "temporal"), (true, true, "fsr4-lite"), (true, false, "temporal")] {
            Settings.plan = LaunchPlan(tuned: false, fsrInstalled: installed, fsrNative: native, redstoneInstalled: true)
            precondition(Settings().planned(upscaler.id) == wanted)
        }
        s = Settings()
        var env = s.environment
        precondition(env["PROFILE"] == nil && env["RAYS"] == "0" && env["WINMAC_OUTPUT"] == "1920x1080" && env["WINMAC_METALFX_FG"] == "0")
        precondition(env["WINMAC_MOTION_BLUR"] == "0" && env["WINMAC_MOTION_BLUR_EXPLICIT"] == "1" && env["WINMAC_DEPTH_OF_FIELD"] == "0" && env["WINMAC_HEAT_HAZE"] == "0")
        s.values = ["WINMAC_MOTION_BLUR": "1", "WINMAC_OUTPUT": "1280x720", "RAYS": "1"]
        env = s.environment
        precondition(env["WINMAC_MOTION_BLUR"] == "1" && env["WINMAC_OUTPUT"] == "1280x720" && env["RAYS"] == "1")
        // Options saved by a version without profiles are still read, and an earlier WinMac.app's picture settings stay behind.
        let old = Data(#"{"exe":"/g/t.exe","folder":"/g","profile":"","keepLog":false,"values":{"WINMAC_OUTPUT":"1664x936","WINMAC_MOUSE_SENS":"1.5","WINMAC_DUALSENSE":"1"},"extra":{}}"#.utf8)
        let read = try JSONDecoder().decode(Settings.self, from: old)
        precondition(read.look == .balanced)
        let moved = LaunchProfile(aeroframe: "m5-air-16gb", earlier: old)
        precondition(moved.seed.exe == "/g/t.exe" && moved.seed.values == ["WINMAC_MOUSE_SENS": "1.5", "WINMAC_DUALSENSE": "1"] && moved.key == "aeroframe:m5-air-16gb" && !moved.external)
        print("game profiles passed")
    }

    static func hardware() {
        precondition(MacInfo.shortModel("MacBook Air (13-inch, M5)") == "MacBook Air" && MacInfo.shortModel("") == "Mac")
        let air = MacInfo(chip: "Apple M5", model: "MacBook Air", gpuCores: 8, performanceCores: 4, memoryGB: 16, macOS: "27")
        precondition(air.title == "MacBook Air M5" && air.detail == "8-core GPU · 16 GB Unified Memory" && air.generation == 5)
        precondition(air.fit(airProfile: true) == .validated && air.fit(airProfile: false) == .untested)
        var other = air
        other.gpuCores = 10
        precondition(other.fit(airProfile: true) == .near)
        other = MacInfo(chip: "Apple M1", model: "MacBook Air", gpuCores: 7, performanceCores: 4, memoryGB: 8, macOS: "15")
        precondition(other.fit(airProfile: false) == .small && other.generation == 1)
        precondition(MacInfo(chip: "Apple M12 Max").generation == 12)
        let here = MacInfo.current
        precondition(here.memoryGB > 0 && !here.macOS.isEmpty)
        print("hardware passed: \(here.title), \(here.detail)")
    }

    static func links(_ root: URL) {
        precondition(Links.web("") == nil && Links.web("http://example.com") == nil && Links.web("javascript:alert(1)") == nil && Links.web("file:///etc/passwd") == nil && Links.web("https://x") == nil)
        var links = Links()
        precondition(links.issuesURL == nil && links.donations.isEmpty)
        links.github = "https://example.com/a/b"
        links.donate = [.init(name: "", url: "https://example.com/give"), .init(name: "Bad", url: "")]
        precondition(links.issuesURL?.absoluteString == "https://example.com/a/b/issues" && links.donations.count == 1 && links.donations[0].name == "Donate")
        let own = Links.read(root), github = "https://github.com/JuanMediaBuyer/AeroFrame"
        precondition(own.githubURL?.absoluteString == github && own.issuesURL?.absoluteString == github + "/issues" && own.releasesURL?.absoluteString == github + "/releases")
        precondition(own.donations.map(\.name) == ["PayPal", "Ko-fi"]
            && own.donations.map(\.url.absoluteString) == ["https://paypal.me/JuanMediabuyer", "https://ko-fi.com/juanmediabuyer"])
        for item in own.donations {
            let icon = root.appendingPathComponent("docs/images/\(Links.icon(item.url)!).svg")
            precondition(NSImage(contentsOf: icon)?.isValid == true, item.name)
        }
        precondition(Links.icon(URL(string: "https://paypal.me.example.com/x")!) == nil)
        print("links passed")
    }

    static func main() throws {
        let root = URL(fileURLWithPath: CommandLine.arguments.dropFirst().first ?? FileManager.default.currentDirectoryPath)
        redaction()
        benchmark()
        try plans(root)
        hardware()
        links(root)
    }
}
