// SPDX-License-Identifier: GPL-3.0-or-later
import SwiftUI

private func rgb(_ c: (CGFloat, CGFloat, CGFloat)) -> Color { Color(.sRGB, red: c.0, green: c.1, blue: c.2) }
let accent = rgb(Brand.sky)
let deep = rgb(Brand.deep)
let ink = rgb(Brand.graphite)
let slate = rgb((0x19 / 255, 0x1D / 255, 0x25 / 255))
let picked = rgb((0x1E / 255, 0x33 / 255, 0x41 / 255))
let good = rgb((0x7F / 255, 0xD6 / 255, 0xA4 / 255))
let caution = rgb((0xF0 / 255, 0xBE / 255, 0x72 / 255))

struct Mark: View {
    var size: CGFloat
    var body: some View {
        Canvas { ctx, area in
            let box = CGRect(origin: .zero, size: area)
            ctx.fill(Path(Brand.path(Brand.wing, in: box)), with: .linearGradient(
                Gradient(colors: [accent, deep]), startPoint: .zero, endPoint: CGPoint(x: area.width, y: area.height)))
            ctx.fill(Path(Brand.path(Brand.air, in: box)), with: .color(.white))
        }.frame(width: size, height: size).accessibilityHidden(true)
    }
}

/// A donation platform's mark in the colour around it; a heart where there is none.
struct PlatformIcon: View {
    var url: URL
    var size: CGFloat = 16
    static func image(_ url: URL) -> NSImage? {
        guard let name = Links.icon(url), let file = Bundle.main.url(forResource: name, withExtension: "svg", subdirectory: "icons"),
              let image = NSImage(contentsOf: file) else { return nil }
        image.isTemplate = true
        return image
    }
    var body: some View {
        Group {
            if let image = Self.image(url) { Image(nsImage: image).resizable().scaledToFit() } else { Image(systemName: "heart.fill") }
        }.frame(width: size, height: size).accessibilityHidden(true)
    }
}

struct Panel<Content: View>: View {
    @ViewBuilder var content: () -> Content
    var body: some View {
        VStack(alignment: .leading, spacing: 14, content: content)
            .padding(20).frame(maxWidth: .infinity, alignment: .leading)
            .background(slate, in: RoundedRectangle(cornerRadius: 14))
            .overlay(RoundedRectangle(cornerRadius: 14).stroke(.white.opacity(0.06)))
    }
}

struct Pill: View {
    var text: String
    var colour: Color
    var body: some View {
        Text(text).font(.caption.weight(.semibold)).lineLimit(1).foregroundStyle(colour)
            .padding(.horizontal, 11).padding(.vertical, 5)
            .background(colour.opacity(0.14), in: Capsule())
    }
}

struct Primary: ButtonStyle {
    @Environment(\.isEnabled) private var enabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(.system(size: 15, weight: .semibold)).foregroundStyle(ink)
            .padding(.horizontal, 26).frame(height: 44)
            .background(LinearGradient(colors: [accent, accent.opacity(0.86)], startPoint: .top, endPoint: .bottom),
                        in: RoundedRectangle(cornerRadius: 12))
            .opacity(!enabled ? 0.4 : configuration.isPressed ? 0.75 : 1)
            .contentShape(Rectangle())
    }
}
