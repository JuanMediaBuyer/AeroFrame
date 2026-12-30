// SPDX-License-Identifier: GPL-3.0-or-later
// The benchmark report and the shareable log. A report is made of figures and named settings alone; a log is cleaned
// line by line. Both are files on this Mac: nothing is sent.
import Foundation
import IOKit

struct Benchmark: Codable, Equatable {
    var app = ""
    var engine = ""
    var mac = ""
    var gpuCores: Int?
    var memoryGB = 0
    var macOS = ""
    var profile = ""
    var settings: [String: String] = [:]
    var minutes = 0.0
    /// Frames the game itself rendered.
    var nativeFPS = 0.0
    /// Pictures made between them.
    var generatedFPS = 0.0
    /// What reached the screen.
    var displayedFPS = 0.0
    var nativeMedian = 0.0
    var nativeLow = 0.0
    var nativeHigh = 0.0
    var gpuMs = 0.0
    var longFrames = 0
    var gpuErrors = 0
    var generator = "Off"

    /// Settings that say something about speed or the picture. Paths and everything else in the log stay there.
    static let shown = ["PROFILE", "RAYS", "WINMAC_OUTPUT", "WINMAC_RENDER_SCALE", "WINMAC_UPSCALER_MODE", "WINMAC_FIDELITYFX_METALFX",
                        "WINMAC_FSR4", "WINMAC_FSR4_MODE", "WINMAC_METALFX_FG", "WINMAC_FG_PICTURES", "WINMAC_REDSTONE_NEURAL",
                        "WINMAC_GRAPHICS_PRESET", "WINMAC_CROWD_DENSITY", "WINMAC_TRAFFIC_DENSITY", "WINMAC_DRAW_SCALE", "WINMAC_WINE_ARM64",
                        "WINMAC_DEPTH_OF_FIELD", "WINMAC_HEAT_HAZE", "WINMAC_MOTION_BLUR", "WINMAC_METAL_TEX_MIP_DROP", "WINMAC_SET"]

    /// The lines that hold `needle`, without colour codes. Found by their bytes: a log of hours is tens of megabytes.
    static func lines(_ data: Data, with needle: String, most: Int = .max) -> [String] {
        let want = Array(needle.utf8)
        return data.withUnsafeBytes { raw -> [String] in
            guard let base = raw.baseAddress, !raw.isEmpty else { return [] }
            var found: [String] = [], at = 0
            while found.count < most, at < raw.count, let hit = memmem(base + at, raw.count - at, want, want.count) {
                let place = base.distance(to: UnsafeRawPointer(hit))
                var start = place, end = place
                while start > 0, raw[start - 1] != 10 { start -= 1 }
                while end < raw.count, raw[end] != 10 { end += 1 }
                let line = String(decoding: UnsafeRawBufferPointer(rebasing: raw[start..<end]), as: UTF8.self)
                found.append(line.replacingOccurrences(of: "\u{1b}\\[[0-9;]*m", with: "", options: .regularExpression))
                at = end + 1
            }
            return found
        }
    }

    static func number(_ name: String, in line: String) -> Double? {
        line.range(of: "\\b\(name)=-?[0-9.]+", options: .regularExpression).flatMap { Double(line[$0].dropFirst(name.count + 1)) }
    }

    static func time(_ line: String) -> Date? {
        guard let place = line.range(of: #"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d"#, options: .regularExpression) else { return nil }
        return try? Date(String(line[place]) + "Z", strategy: .iso8601)
    }

    /// Nil where the log has no frame figures, such as a setup's or a start that never reached the picture.
    init?(log data: Data, mac info: MacInfo = .current, app: String = Brand.release, engine: String = Brand.engine) {
        var frames = Self.lines(data, with: "metal frame summary")
        guard !frames.isEmpty else { return nil }
        let first = frames.first.flatMap(Self.time)
        if let first, let last = frames.last.flatMap(Self.time) { minutes = last.timeIntervalSince(first) / 60 }
        // Shaders and the first loading make the start slow; a session long enough is judged without its first two minutes.
        let skip = minutes > 5 ? 120.0 : 0
        func counts(_ line: String) -> Bool {
            guard skip > 0, let first, let at = Self.time(line) else { return skip == 0 }
            return at.timeIntervalSince(first) >= skip
        }
        gpuErrors = Int(frames.compactMap { Self.number("gpu_errors", in: $0) }.max() ?? 0)
        frames = frames.filter(counts)
        let rates = frames.compactMap { Self.number("fps", in: $0) }.filter { $0 > 0 }.sorted()
        guard !rates.isEmpty else { return nil }
        func part(_ p: Double) -> Double { rates[min(rates.count - 1, Int(p * Double(rates.count)))] }
        (nativeLow, nativeMedian, nativeHigh) = (part(0.1), part(0.5), part(0.9))
        let gpu = frames.compactMap { Self.number("gpu_ms", in: $0) }
        gpuMs = gpu.isEmpty ? 0 : gpu.reduce(0, +) / Double(gpu.count)
        longFrames = Self.lines(data, with: "metal hitch: ").filter(counts).count

        // "frame generation by AMD Redstone: 29.0 real fps, 0.0 made, 29.0 shown", every few seconds and without a time.
        let made = Self.lines(data, with: "frame generation by ").compactMap { line -> [Double]? in
            guard let place = line.range(of: #"[0-9.]+ real fps, [0-9.]+ made, [0-9.]+ shown"#, options: .regularExpression) else { return nil }
            let n = line[place].split(whereSeparator: { !"0123456789.".contains($0) }).compactMap { Double($0) }
            if n.count == 3, let name = line.range(of: "(?<=frame generation by )[^:]+", options: .regularExpression) { generator = String(line[name]) }
            return n.count == 3 ? n : nil
        }
        let counted = made.count > 24 && skip > 0 ? Array(made.dropFirst(made.count / 10)) : made
        if counted.isEmpty {
            nativeFPS = rates.reduce(0, +) / Double(rates.count)
            displayedFPS = nativeFPS
        } else {
            func mean(_ i: Int) -> Double { counted.reduce(0) { $0 + $1[i] } / Double(counted.count) }
            (nativeFPS, generatedFPS, displayedFPS) = (mean(0), mean(1), mean(2))
        }
        if let line = Self.lines(data, with: "winmac switches", most: 1).first {
            for word in line.split(separator: " ") {
                let parts = word.split(separator: "=", maxSplits: 1).map(String.init)
                // A value goes into the report only if it can be nothing but a setting.
                if parts.count == 2, Self.shown.contains(parts[0]),
                   parts[1].range(of: #"^[A-Za-z0-9.%x-]{1,16}$"#, options: .regularExpression) != nil { settings[parts[0]] = parts[1] }
            }
        }
        profile = settings["PROFILE"] ?? ""
        self.app = "\(Brand.name) \(app)"
        self.engine = engine
        (mac, gpuCores, memoryGB, macOS) = (info.title, info.gpuCores, info.memoryGB, info.macOS)
    }

    var text: String {
        func f(_ x: Double) -> String { String(format: "%.1f", x) }
        var out = """
        \(app) benchmark (engine \(engine))

        Mac        \(mac)\(gpuCores.map { ", \($0)-core GPU" } ?? ""), \(memoryGB) GB, macOS \(macOS)
        Session    \(f(minutes)) minutes of play, menus and loading included\(minutes > 5 ? ", the first two minutes left out" : "")

        Native FPS      \(f(nativeFPS))   frames the game rendered
        Generated FPS   \(f(generatedFPS))   pictures made between them (\(generator))
        Displayed FPS   \(f(displayedFPS))   pictures that reached the screen

        Native, five seconds at a time: median \(f(nativeMedian)), slowest tenth under \(f(nativeLow)), fastest tenth over \(f(nativeHigh))
        GPU time a native frame: \(f(gpuMs)) ms
        Pauses over 100 ms: \(longFrames)
        GPU errors: \(gpuErrors)

        Settings

        """
        for key in Self.shown { if let value = settings[key] { out += "\(key)=\(value)\n" } }
        return out + "\nDisplayed FPS includes generated pictures. Compare Macs by native FPS.\n"
    }

    /// Writes the report as text and as JSON, and gives back the text's place.
    func save(in folder: URL, date: Date = Date()) throws -> URL {
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = "yyyyMMdd-HHmmss"
        let base = folder.appendingPathComponent("AeroFrame-benchmark-" + format.string(from: date))
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(self).write(to: base.appendingPathExtension("json"), options: .withoutOverwriting)
        let file = base.appendingPathExtension("txt")
        try Data(text.utf8).write(to: file, options: .withoutOverwriting)
        return file
    }
}

/// Takes out of a log what says who and where: names, paths, addresses, serial numbers, keys.
struct Redactor {
    private var words: [(String, String)] = []
    private static let patterns: [(NSRegularExpression, String)] = [
        // A key or password by its name, whatever it is.
        (#"(?i)\b([A-Z0-9_-]*(?:token|secret|passw(?:or)?d|api[_-]?key|authorization|cookie)[A-Z0-9_-]*)(["']?\s*[=:]\s*)(?:bearer\s+)?[^\s,;]+"#, "$1$2<removed>"),
        (#"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}"#, "<email>"),
        // Homes and other disks, as macOS and as Wine write them (one backslash or two). The name may hold spaces up to the next separator.
        (#"(?i)([/\\]+Users[/\\]+)(?!Shared\b|crossover\b|<user>)[^/\\\r\n"':,;]+"#, "$1<user>"),
        (#"(?i)([/\\]+Volumes[/\\]+)[^/\\\r\n"':,;]+"#, "$1<disk>"),
        (#"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b"#, "<uuid>"),
        (#"(?i)\b(?:[0-9a-f]{2}:){5}[0-9a-f]{2}\b"#, "<mac-address>"),
        (#"(?i)(?<![0-9a-f:])(?:[0-9a-f]{1,4}:){4,7}[0-9a-f]{1,4}(?![0-9a-f:])"#, "<ip>"),
        (#"(?<![\d.])(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)(?![\d.])"#, "<ip>")
    ].map { (try! NSRegularExpression(pattern: $0.0), $0.1) }

    /// `game`, `folder`: where the player keeps the game, which can say more than the home folder does.
    init(game: String = "", folder: String = "", home: String = NSHomeDirectory(), names: [String] = Redactor.ownNames()) {
        func both(_ path: String, _ word: String) {
            guard path.count > 1 else { return }
            for form in [path, path.replacingOccurrences(of: "/", with: "\\"), path.replacingOccurrences(of: "/", with: "\\\\")] { words.append((form, word)) }
        }
        both(game, "<game>")
        both(folder, "<game folder>")
        let exe = (game as NSString).lastPathComponent
        if exe.count > 4 { words.append((exe, "<game.exe>")) }
        both(home, "~")
        // The longest first, so that no name is cut in two by a shorter one inside it.
        for name in Set(names).filter({ $0.count > 2 }).sorted(by: { ($0.count, $0) > ($1.count, $1) }) { words.append((name, "<name>")) }
    }

    /// The account's names, the computer's and its serial number: only to look for them.
    static func ownNames() -> [String] {
        var names = [NSUserName(), NSFullUserName(), Host.current().localizedName ?? "", ProcessInfo.processInfo.hostName]
        names.append(names[3].components(separatedBy: ".").first ?? "")
        names += NSFullUserName().split(separator: " ").map(String.init).filter { $0.count > 3 }
        let expert = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOPlatformExpertDevice"))
        if expert != 0 {
            for key in ["IOPlatformSerialNumber", "IOPlatformUUID"] {
                if let value = IORegistryEntryCreateCFProperty(expert, key as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue() as? String { names.append(value) }
            }
            IOObjectRelease(expert)
        }
        return names.filter { !["localhost", "mac", "user", "admin", "root", "apple"].contains($0.lowercased()) }
    }

    func clean(_ line: String) -> String {
        var line = line.replacingOccurrences(of: "\u{1b}\\[[0-9;]*m", with: "", options: .regularExpression)
        for (word, with) in words { line = line.replacingOccurrences(of: word, with: with, options: .caseInsensitive) }
        for (pattern, with) in Self.patterns {
            line = pattern.stringByReplacingMatches(in: line, range: NSRange(line.startIndex..., in: line), withTemplate: with)
        }
        return line
    }

    /// The start of a log and its end: what it was started with, and what happened last.
    func clean(log data: Data, head: Int = 400, tail: Int = 3000) -> String {
        let lines = data.split(separator: 10, omittingEmptySubsequences: false)
        var picked = lines.prefix(head).map { String(decoding: $0, as: UTF8.self) }
        if lines.count > head + tail { picked.append("... \(lines.count - head - tail) lines left out ...") }
        picked += lines.dropFirst(head).suffix(tail).map { String(decoding: $0, as: UTF8.self) }
        return "Shared from \(Brand.name) \(Brand.release). Names, paths, addresses and keys were taken out by the app; read it before you post it.\n\n"
            + picked.map(clean).joined(separator: "\n")
    }
}
