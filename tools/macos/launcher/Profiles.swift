// SPDX-License-Identifier: GPL-3.0-or-later
// The five game profiles, and what they stand for on this Mac. On the M5 Air with 16 GB each is a file of
// tools/macos/profiles over m5-air-16gb.txt, which the launch scripts apply; on any other Mac a few cautious choices.
import Foundation

enum GameProfile: String, CaseIterable, Codable {
    case balanced, city, light, performance, fidelity

    var title: String { self == .city ? "City Performance" : self == .light ? "Natural Light" : rawValue.capitalized }
    var tag: String {
        switch self {
        case .balanced: "Default, sharper"
        case .city: "Fastest at 1080p"
        case .light: "City, better light"
        case .performance: "Higher FPS"
        case .fidelity: "Better visuals"
        }
    }
    var icon: String {
        switch self {
        case .balanced: "circle.lefthalf.filled"
        case .city: "building.2"
        case .light: "sun.horizon"
        case .performance: "gauge.with.dots.needle.67percent"
        case .fidelity: "sparkles"
        }
    }
    /// The file of tools/macos/profiles, without its ending.
    var file: String {
        switch self {
        case .balanced: "balanced-1080p"
        case .city: "city-1080p"
        case .light: "light-1080p"
        case .performance: "performance-720p"
        case .fidelity: "fidelity-1080p"
        }
    }

    /// What is known of it on the Mac it was made for: from kept logs of played sessions, not from estimates.
    var evidence: String {
        switch self {
        case .balanced: "Played for 37 minutes on a MacBook Air M5: 24 native FPS with AMD Redstone, and under 20 in the densest streets. The default."
        case .city: "Played for four hours in two sessions on a MacBook Air M5: 27 native FPS, 51 to 53 displayed with AMD Redstone. A slightly softer picture than Balanced, with the same crowds, traffic and textures."
        case .light: "City Performance with corrected lighting: warm light stays when the sky leaves the picture, and distant things keep their shadows. Played for 36 minutes on a MacBook Air M5: 25 native FPS, 50 displayed with AMD Redstone."
        case .performance: "Played for 74 minutes on a MacBook Air M5 without frame generation: 25 to 27 native FPS, with a softer picture. AMD Redstone needs 1920 × 1080 or more, so frame generation is off here unless you choose MetalFX."
        case .fidelity: "Experimental: more light, shadow, water and grass detail. Not played yet, so expect fewer native FPS than Balanced."
        }
    }
    var tested: Bool { self != .fidelity }

    /// On a Mac without measured settings. Frame generation and ray tracing wait to be chosen.
    var cautious: [String: String] {
        var set = ["RAYS": "0", "WINMAC_DEPTH_OF_FIELD": "0", "WINMAC_HEAT_HAZE": "0", "WINMAC_MOTION_BLUR": "0",
                   "WINMAC_OUTPUT": self == .performance ? "1280x720" : "1920x1080"]
        if self == .fidelity { set["WINMAC_UPSCALER_MODE"] = "quality" }
        return set
    }
}

/// What the app found on this Mac. Without one (the launcher's test) settings mean what they say and nothing is added.
struct LaunchPlan {
    /// The measured settings of tools/macos/profiles apply.
    var tuned = false
    var fsrInstalled = false
    var fsrNative = false
    var redstoneInstalled = false
    /// Redstone's networks are prepared for the Neural Engine; without that a profile that asks for it gets the GPU.
    var neuralReady = false
    /// The profiles' lines, by profile: only to show them, the scripts read the files themselves.
    var lines: [GameProfile: [String: String]] = [:]

    var upscaler: String { fsrInstalled && (tuned || fsrNative) ? "fsr4-lite" : "temporal" }
    var frameGeneration: String { tuned && redstoneInstalled ? "redstone" : "0" }

    static func parse(_ text: String) -> [String: String] {
        var found: [String: String] = [:]
        for line in text.split(whereSeparator: \.isNewline) where !line.hasPrefix("#") {
            let parts = line.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
            if parts.count == 2 { found[String(parts[0])] = String(parts[1]) }
        }
        return found
    }

    static func lines(root: URL, base: String) -> [GameProfile: [String: String]] {
        func read(_ name: String) -> [String: String] {
            parse((try? String(contentsOf: root.appendingPathComponent("tools/macos/profiles/\(name).txt"), encoding: .utf8)) ?? "")
        }
        let common = read(base)
        return Dictionary(uniqueKeysWithValues: GameProfile.allCases.map { ($0, common.merging(read($0.file)) { _, over in over }) })
    }
}

extension Settings {
    static var plan: LaunchPlan?

    var look: GameProfile {
        get { gameProfile.flatMap(GameProfile.init) ?? .balanced }
        set { gameProfile = newValue.rawValue }
    }

    /// The profile's own value of an option, where the Mac's plan gives one.
    func planned(_ key: String) -> String? {
        guard let plan = Self.plan else { return nil }
        if key == upscaler.id { return plan.upscaler }
        if key == displayFrameGeneration.id { return redstoneFits ? plan.frameGeneration : "0" }
        if key == "WINMAC_FG_PICTURES" { return nil }
        if key == "WINMAC_REDSTONE_NEURAL", !plan.neuralReady { return nil }
        return plan.tuned ? plan.lines[look]?[key] : look.cautious[key]
    }

    /// Redstone's networks are for these outputs (tools/macos/redstone/layout.py, DISPLAYS). At any other it makes no picture.
    static let redstoneOutputs = ["1920x1080", "2048x1152", "2304x1296", "2560x1440", "3840x2160"]
    var output: String { values["WINMAC_OUTPUT"] ?? planned("WINMAC_OUTPUT") ?? "1920x1080" }
    var redstoneFits: Bool { Self.redstoneOutputs.contains(output) }

    /// The frame generation the next start uses: "0", "1" (MetalFX) or "redstone". One that is not installed is off, not another.
    var frameGenerator: String {
        guard Self.frameGeneration else { return "0" }
        let choice = values[displayFrameGeneration.id] ?? planned(displayFrameGeneration.id) ?? "0"
        if choice == "redstone", let plan = Self.plan, !plan.redstoneInstalled || !redstoneFits { return "0" }
        return choice
    }

    /// Fills in what the plan says and nothing chose.
    func applyPlan(_ result: inout [String: String]) {
        guard let plan = Self.plan else { return }
        if plan.tuned { result["PROFILE"] = look.file }
        else { for (key, value) in look.cautious where result[key] == nil { result[key] = value } }
        if result[upscaler.id] == nil { result[upscaler.id] = plan.upscaler }
        result[displayFrameGeneration.id] = frameGenerator
        // A choice made here holds against what F10 saved (docs/tuning.md).
        if result["WINMAC_MOTION_BLUR"] != nil { result["WINMAC_MOTION_BLUR_EXPLICIT"] = "1" }
    }

    func defaultLabel(_ option: Option) -> String {
        guard let value = planned(option.id) else { return option.defaultLabel }
        let label = option.id == renderQuality.id && value == "balanced" ? "Balanced (58%)"
            : option.choices.first { $0.0 == value || Double($0.0).map { $0 == Double(value) } == true }?.1 ?? value
        return "Profile · " + label
    }

    /// Options chosen by hand that a profile decides otherwise.
    var changedPicture: [String] {
        let mine = Set((quick + display + world + screenEffects + memoryOptions).map(\.id))
            .subtracting(["WINMAC_METAL_FPS_OVERLAY", "WINMAC_METAL_HUD_SCALE", "WINMAC_SETTINGS_MENU", "WINMAC_PREWARM", wineRuntime.id,
                          "WINMAC_FG_PICTURES", "WINMAC_REDSTONE_NEURAL", displayFrameGeneration.id])
        return values.keys.filter { mine.contains($0) && values[$0] != planned($0) }.sorted()
    }

    /// The Play page's summary of the next start.
    var summary: [(String, String)] {
        let mode = values[renderQuality.id]
        var render = "58%"
        if let mode { render = mode == "quality" ? "the game’s own" : mode }
        else if let scale = planned("WINMAC_RENDER_SCALE").flatMap(Double.init), output == planned("WINMAC_OUTPUT") {
            render = "\(Int((scale * 100).rounded()))%"
        } else if let mode = planned(renderQuality.id), mode != "balanced" { render = mode == "quality" ? "the game’s own" : mode }
        let up = values[upscaler.id] ?? planned(upscaler.id) ?? "fsr4-lite"
        let times = values["WINMAC_FG_PICTURES"] ?? "2"
        let generation = switch frameGenerator {
        case "redstone": "AMD Redstone \(times)×" + ((values["WINMAC_REDSTONE_NEURAL"] ?? planned("WINMAC_REDSTONE_NEURAL")) == "1" ? " · Neural Engine" : " · GPU")
        case "1": "MetalFX 2×"
        default: "Off"
        }
        return [("Resolution", output.replacingOccurrences(of: "x", with: " × ")), ("Render scale", render),
                ("Upscaling", upscaler.choices.first { $0.0 == up }?.1 ?? up), ("Frame generation", generation),
                ("Runtime", wineArm64 ? "Native ARM64 (experimental)" : "Rosetta 2")]
    }
}
