// SPDX-License-Identifier: GPL-3.0-or-later
// What this Mac is, read once from the system: nothing here leaves the Mac by itself.
import Foundation
import IOKit

struct MacInfo: Equatable {
    var chip = "Apple Silicon"
    /// The product's name without its size and year, e.g. "MacBook Air".
    var model = "Mac"
    var gpuCores: Int?
    var performanceCores: Int?
    var memoryGB = 0
    var macOS = ""

    var chipName: String { chip.replacingOccurrences(of: "Apple ", with: "") }
    var title: String { "\(model) \(chipName)" }
    var detail: String {
        [gpuCores.map { "\($0)-core GPU" }, "\(memoryGB) GB Unified Memory"].compactMap { $0 }.joined(separator: " · ")
    }
    /// M1, M2, ...: 1, 2, ...
    var generation: Int? {
        chip.range(of: #"\bM[0-9]+"#, options: .regularExpression).flatMap { Int(chip[$0].dropFirst()) }
    }

    /// How far the settings for this Mac are known.
    enum Fit: Equatable {
        /// The Mac the Air profile was made and played on: MacBook Air, M5 with 8 GPU cores, 16 GB.
        case validated
        /// The Air profile applies (tools/macos/mac-profile.sh), and nobody has played it on this one.
        case near
        /// Conservative defaults.
        case untested
        /// Under 16 GB, which the game's memory does not fit in.
        case small
    }

    func fit(airProfile: Bool) -> Fit {
        if memoryGB > 0 && memoryGB < 16 { return .small }
        guard airProfile else { return .untested }
        return model == "MacBook Air" && chip == "Apple M5" && gpuCores == 8 && memoryGB == 16 ? .validated : .near
    }

    static let current: MacInfo = {
        var mac = MacInfo()
        func text(_ name: String) -> String? {
            var size = 0
            guard sysctlbyname(name, nil, &size, nil, 0) == 0, size > 1 else { return nil }
            var bytes = [UInt8](repeating: 0, count: size)
            guard sysctlbyname(name, &bytes, &size, nil, 0) == 0 else { return nil }
            return String(decoding: bytes.prefix { $0 != 0 }, as: UTF8.self)
        }
        func number(_ name: String) -> Int? {
            var value: Int64 = 0
            var size = MemoryLayout<Int64>.size
            return sysctlbyname(name, &value, &size, nil, 0) == 0 ? Int(value) : nil
        }
        func property(_ entry: io_registry_entry_t, _ key: String) -> Any? {
            guard entry != 0 else { return nil }
            defer { IOObjectRelease(entry) }
            return IORegistryEntryCreateCFProperty(entry, key as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue()
        }
        if let chip = text("machdep.cpu.brand_string") { mac.chip = chip }
        if let name = property(IORegistryEntryFromPath(kIOMainPortDefault, "IODeviceTree:/product"), "product-name") as? Data {
            mac.model = shortModel(String(decoding: name.prefix { $0 != 0 }, as: UTF8.self))
        }
        mac.gpuCores = property(IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("AGXAccelerator")), "gpu-core-count") as? Int
        mac.performanceCores = number("hw.perflevel0.physicalcpu")
        mac.memoryGB = Int(ProcessInfo.processInfo.physicalMemory >> 30)
        let v = ProcessInfo.processInfo.operatingSystemVersion
        mac.macOS = "\(v.majorVersion).\(v.minorVersion)" + (v.patchVersion > 0 ? ".\(v.patchVersion)" : "")
        return mac
    }()

    static func shortModel(_ product: String) -> String {
        let name = product.split(separator: "(").first.map { $0.trimmingCharacters(in: .whitespaces) } ?? ""
        return name.isEmpty ? "Mac" : name
    }
}
