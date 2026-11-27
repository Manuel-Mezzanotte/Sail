// Turns the paintings of the new tab's skies into Sail's pictures: each
// painting is reduced to its light, tinted with three colors of one hue
// and woven with a fine grid of monospaced characters, denser where the
// painting is dark, lighter where it is bright:
//
//   swiftc -O scripts/weave-sky.swift -o /tmp/weave-sky
//   /tmp/weave-sky assets/sky/paintings assets/sky
//
// The paintings (`morning`, `noon`, `sunset`, `night`) were made for Sail
// with Figma's image generator on 27 November 2026, at the author's
// request; the tint and the characters are done here.
import AppKit
import CoreText
import Foundation

let width = 2000, height = 1125

func clamp(_ v: Double) -> Double { min(max(v, 0), 1) }
func mix(_ a: Double, _ b: Double, _ t: Double) -> Double { a + (b - a) * t }

typealias RGB = (Double, Double, Double)

func mix(_ a: RGB, _ b: RGB, _ t: Double) -> RGB {
    (mix(a.0, b.0, t), mix(a.1, b.1, t), mix(a.2, b.2, t))
}

func rgb(_ hex: Int) -> RGB {
    (Double((hex >> 16) & 0xFF) / 255, Double((hex >> 8) & 0xFF) / 255, Double(hex & 0xFF) / 255)
}

func hash(_ x: Int, _ y: Int, _ seed: Int) -> Double {
    var h = UInt64(bitPattern: Int64(x &* 374_761_393 &+ y &* 668_265_263 &+ seed &* 2_147_483_647))
    h = (h ^ (h >> 13)) &* 1_274_126_177
    h ^= h >> 16
    return Double(h & 0xFFFFFF) / Double(0x1000000)
}

/// Each sky's tint: shadow, middle and light, all of one hue.
let tints: [String: (RGB, RGB, RGB)] = [
    "morning": (rgb(0x3A2232), rgb(0xC58C86), rgb(0xFCEBDC)),
    "noon": (rgb(0x0C2842), rgb(0x5893C0), rgb(0xEEF6FB)),
    "sunset": (rgb(0x43170A), rgb(0xCF7740), rgb(0xFDE6C6)),
    "night": (rgb(0x02061A), rgb(0x24438C), rgb(0xDDE8FF)),
]

/// The painting's light, at the picture's size.
func lightOf(_ url: URL) -> [Double] {
    guard let image = NSImage(contentsOf: url),
          let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
        fatalError("cannot read \(url.path)")
    }
    var bytes = [UInt8](repeating: 0, count: width * height * 4)
    bytes.withUnsafeMutableBytes { buffer in
        let context = CGContext(data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8,
                                bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
        context.interpolationQuality = .high
        // Cover: the painting fills the picture, cut at the edges if needed.
        let scale = max(Double(width) / Double(cg.width), Double(height) / Double(cg.height))
        let w = Double(cg.width) * scale, h = Double(cg.height) * scale
        context.draw(cg, in: CGRect(x: (Double(width) - w) / 2, y: (Double(height) - h) / 2, width: w, height: h))
    }
    var light = [Double](repeating: 0, count: width * height)
    for i in 0..<(width * height) {
        let r = Double(bytes[i * 4]) / 255, g = Double(bytes[i * 4 + 1]) / 255, b = Double(bytes[i * 4 + 2]) / 255
        light[i] = 0.2126 * r + 0.7152 * g + 0.0722 * b
    }
    // Stretch the light to the whole range, as a print would.
    let sorted = light.sorted()
    let low = sorted[Int(Double(sorted.count) * 0.01)], high = sorted[Int(Double(sorted.count) * 0.995)]
    return light.map { clamp(($0 - low) / max(high - low, 0.01)) }
}

// MARK: Characters

/// The characters, from the lightest to the densest.
let ramp = Array(".-:+=x*X5S$08#")
let cellW = 6, cellH = 10

/// Each character drawn once into a cell, as coverage from 0 to 1, top row
/// first.
func glyphCells() -> [[Double]] {
    let font = CTFontCreateWithName("Menlo-Regular" as CFString, 9.2, nil)
    return ramp.map { character in
        var bytes = [UInt8](repeating: 0, count: cellW * cellH)
        bytes.withUnsafeMutableBytes { buffer in
            let context = CGContext(data: buffer.baseAddress, width: cellW, height: cellH, bitsPerComponent: 8,
                                    bytesPerRow: cellW, space: CGColorSpaceCreateDeviceGray(),
                                    bitmapInfo: CGImageAlphaInfo.none.rawValue)!
            let attributes: [NSAttributedString.Key: Any] = [
                NSAttributedString.Key(kCTFontAttributeName as String): font,
                NSAttributedString.Key(kCTForegroundColorAttributeName as String): CGColor(gray: 1, alpha: 1),
            ]
            let line = CTLineCreateWithAttributedString(NSAttributedString(string: String(character), attributes: attributes))
            context.textPosition = CGPoint(x: 0.2, y: 2.2)
            CTLineDraw(line, context)
        }
        // The bitmap's rows come bottom-up.
        var cell = [Double](repeating: 0, count: cellW * cellH)
        for y in 0..<cellH {
            for x in 0..<cellW {
                cell[y * cellW + x] = Double(bytes[(cellH - 1 - y) * cellW + x]) / 255
            }
        }
        return cell
    }
}

/// Weaves the light with characters: in each cell the character of its
/// darkness, its strokes pushing the light a little away from the cell's
/// tone, and a faint line between the rows.
func weave(_ light: [Double], seed: Int) -> [Double] {
    let glyphs = glyphCells()
    var out = light
    for cy in 0..<((height + cellH - 1) / cellH) {
        for cx in 0..<((width + cellW - 1) / cellW) {
            var sum = 0.0, count = 0.0
            for y in (cy * cellH)..<min((cy + 1) * cellH, height) {
                for x in (cx * cellW)..<min((cx + 1) * cellW, width) {
                    sum += light[y * width + x]
                    count += 1
                }
            }
            let mean = sum / count
            let jitter = (hash(cx, cy, seed) - 0.5) * 0.22
            let dense = 0.10 + 0.90 * clamp(1 - mean + jitter)
            let glyph = glyphs[Int((dense * Double(ramp.count - 1)).rounded())]
            // Light strokes on the dark, dark ones on the light, changing
            // gently so flat skies show no blocks.
            let t = clamp((mean - 0.25) / 0.30)
            let push = mix(0.16, -0.22, t * t * (3 - 2 * t))
            for y in 0..<cellH {
                let py = cy * cellH + y
                guard py < height else { break }
                for x in 0..<cellW {
                    let px = cx * cellW + x
                    guard px < width else { break }
                    let i = py * width + px
                    var value = out[i] + push * glyph[y * cellW + x]
                    if y == cellH - 1 { value *= 0.96 }
                    out[i] = clamp(value)
                }
            }
        }
    }
    return out
}

func tint(_ l: Double, _ t: (RGB, RGB, RGB)) -> RGB {
    l < 0.5 ? mix(t.0, t.1, l / 0.5) : mix(t.1, t.2, (l - 0.5) / 0.5)
}

let arguments = CommandLine.arguments
let input = URL(fileURLWithPath: arguments.count > 1 ? arguments[1] : "assets/sky/paintings")
let output = URL(fileURLWithPath: arguments.count > 2 ? arguments[2] : "assets/sky")
try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)

for (index, name) in ["morning", "noon", "sunset", "night"].enumerated() {
    let painting = input.appendingPathComponent("\(name).jpg")
    let woven = weave(lightOf(painting), seed: 17 + index * 7)
    let palette = tints[name]!
    var pixels = [UInt8](repeating: 255, count: width * height * 4)
    for i in 0..<(width * height) {
        let color = tint(woven[i], palette)
        pixels[i * 4] = UInt8(clamp(color.0) * 255)
        pixels[i * 4 + 1] = UInt8(clamp(color.1) * 255)
        pixels[i * 4 + 2] = UInt8(clamp(color.2) * 255)
    }
    let provider = CGDataProvider(data: Data(bytes: &pixels, count: pixels.count) as CFData)!
    let image = CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                        bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                        bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                        provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)!
    let jpeg = NSBitmapImageRep(cgImage: image).representation(using: .jpeg, properties: [.compressionFactor: 0.80])!
    try jpeg.write(to: output.appendingPathComponent("\(name).jpg"))
    print("\(name).jpg \(jpeg.count / 1024) KB")
}
