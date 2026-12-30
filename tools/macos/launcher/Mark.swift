// SPDX-License-Identifier: GPL-3.0-or-later
// AeroFrame's name, version and mark. The app and the icon (Icon.swift) draw the same shape.
import Foundation
import CoreGraphics

enum Brand {
    static let name = "AeroFrame"
    static let tagline = "Built for the Air."
    static let second = "Less hardware. More performance."
    static let channel = "Public Beta"
    /// The bundle's version comes from the file VERSION (Build Launcher.command).
    static var version: String { Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "0.1.0" }
    static var release: String { "\(channel) \(version)" }
    /// The version of the engine, the workspace's in Cargo.toml.
    static var engine: String { Bundle.main.infoDictionary?["AeroFrameEngine"] as? String ?? "development" }

    // An A without a bar, as a wing seen from the front, and the air under it. In a square of 100, y downwards.
    static let wing: [(CGFloat, CGFloat)] = [(41, 14), (59, 14), (93, 86), (71, 86), (50, 41), (29, 86), (7, 86)]
    static let air: [(CGFloat, CGFloat)] = [(43.5, 70), (56.5, 70), (63.5, 86), (36.5, 86)]
    static func path(_ points: [(CGFloat, CGFloat)], in box: CGRect, flipped: Bool = false) -> CGPath {
        let path = CGMutablePath()
        path.addLines(between: points.map { x, y in
            CGPoint(x: box.minX + x / 100 * box.width, y: box.minY + (flipped ? 100 - y : y) / 100 * box.height)
        })
        path.closeSubpath()
        return path
    }
    // sRGB
    static let graphite: (CGFloat, CGFloat, CGFloat) = (0x11 / 255, 0x13 / 255, 0x18 / 255)
    static let sky: (CGFloat, CGFloat, CGFloat) = (0x8B / 255, 0xD0 / 255, 0xEE / 255)
    static let deep: (CGFloat, CGFloat, CGFloat) = (0x3E / 255, 0x8E / 255, 0xD0 / 255)
}
