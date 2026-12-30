// SPDX-License-Identifier: GPL-3.0-or-later
// Draws the app's icon set: swiftc -parse-as-library Mark.swift Icon.swift -o icon && ./icon <folder.iconset>
import AppKit

@main
enum IconSet {
    static func main() throws {
        func colour(_ c: (CGFloat, CGFloat, CGFloat)) -> CGColor { CGColor(srgbRed: c.0, green: c.1, blue: c.2, alpha: 1) }
        let space = CGColorSpace(name: CGColorSpace.sRGB)!
        for size in [16, 32, 128, 256, 512] {
            for scale in 1...2 {
                let pixels = size * scale
                let ctx = CGContext(data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0,
                                    space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
                ctx.scaleBy(x: CGFloat(pixels) / 100, y: CGFloat(pixels) / 100)
                let tile = CGPath(roundedRect: CGRect(x: 9, y: 9, width: 82, height: 82), cornerWidth: 18.5, cornerHeight: 18.5, transform: nil)
                func fill(_ path: CGPath, _ from: CGColor, _ to: CGColor) {
                    ctx.saveGState()
                    ctx.addPath(path)
                    ctx.clip()
                    let box = path.boundingBox
                    ctx.drawLinearGradient(CGGradient(colorsSpace: space, colors: [from, to] as CFArray, locations: nil)!,
                                           start: CGPoint(x: box.minX, y: box.maxY), end: CGPoint(x: box.maxX, y: box.minY), options: [])
                    ctx.restoreGState()
                }
                fill(tile, CGColor(srgbRed: 0.145, green: 0.165, blue: 0.21, alpha: 1), colour(Brand.graphite))
                let box = CGRect(x: 25, y: 26, width: 50, height: 50)
                fill(Brand.path(Brand.wing, in: box, flipped: true), colour(Brand.sky), colour(Brand.deep))
                ctx.addPath(Brand.path(Brand.air, in: box, flipped: true))
                ctx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
                ctx.fillPath()
                let name = "icon_\(size)x\(size)" + (scale == 2 ? "@2x" : "") + ".png"
                try NSBitmapImageRep(cgImage: ctx.makeImage()!).representation(using: .png, properties: [:])!
                    .write(to: URL(fileURLWithPath: CommandLine.arguments[1]).appendingPathComponent(name))
            }
        }
    }
}
