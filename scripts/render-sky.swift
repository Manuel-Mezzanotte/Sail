// Paints the skies of the new tab, by day, at dusk and by night:
//
//   swiftc -O scripts/render-sky.swift -o /tmp/render-sky && /tmp/render-sky assets/sky
//
// A gradient sky with soft clouds from warped fractal noise, lit from above
// and shaded below, banks of them on the sides and at the bottom, stars at
// night. Sail's own pictures, made here: nothing downloaded or borrowed.
import AppKit
import Foundation

let width = 1600, height = 1000

// MARK: Noise

/// A repeatable pseudo-random value in 0..<1 for a lattice point.
func hash(_ x: Int, _ y: Int, _ seed: Int) -> Double {
    var h = UInt64(bitPattern: Int64(x &* 374_761_393 &+ y &* 668_265_263 &+ seed &* 2_147_483_647))
    h = (h ^ (h >> 13)) &* 1_274_126_177
    h ^= h >> 16
    return Double(h & 0xFFFFFF) / Double(0x1000000)
}

func smooth(_ t: Double) -> Double { t * t * t * (t * (t * 6 - 15) + 10) }

/// Value noise, smoothly interpolated, in 0..<1.
func noise(_ x: Double, _ y: Double, _ seed: Int) -> Double {
    let xi = Int(floor(x)), yi = Int(floor(y))
    let xf = smooth(x - floor(x)), yf = smooth(y - floor(y))
    let a = hash(xi, yi, seed), b = hash(xi + 1, yi, seed)
    let c = hash(xi, yi + 1, seed), d = hash(xi + 1, yi + 1, seed)
    let top = a + (b - a) * xf, bottom = c + (d - c) * xf
    return top + (bottom - top) * yf
}

/// Fractal noise: octaves of smaller, fainter detail.
func fbm(_ x: Double, _ y: Double, _ seed: Int, octaves: Int = 6) -> Double {
    var sum = 0.0, amplitude = 0.5, frequency = 1.0, norm = 0.0
    for octave in 0..<octaves {
        sum += amplitude * noise(x * frequency, y * frequency, seed + octave * 31)
        norm += amplitude
        amplitude *= 0.5
        frequency *= 2.03
    }
    return sum / norm
}

func clamp(_ v: Double) -> Double { min(max(v, 0), 1) }

func smoothstep(_ a: Double, _ b: Double, _ v: Double) -> Double {
    let t = clamp((v - a) / (b - a))
    return t * t * (3 - 2 * t)
}

typealias RGB = (Double, Double, Double)

func mix(_ a: RGB, _ b: RGB, _ t: Double) -> RGB {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

// MARK: Skies

struct Sky {
    let name: String
    let zenith: RGB, horizon: RGB
    let lit: RGB, shade: RGB
    /// Lower is cloudier.
    let threshold: Double
    let stars: Bool
}

let skies = [
    Sky(name: "day", zenith: (0.16, 0.38, 0.78), horizon: (0.58, 0.76, 0.96),
        lit: (1.0, 1.0, 1.0), shade: (0.62, 0.70, 0.84), threshold: 0.50, stars: false),
    Sky(name: "dusk", zenith: (0.13, 0.15, 0.36), horizon: (0.95, 0.56, 0.40),
        lit: (1.0, 0.80, 0.66), shade: (0.36, 0.27, 0.44), threshold: 0.52, stars: false),
    Sky(name: "night", zenith: (0.015, 0.03, 0.08), horizon: (0.07, 0.12, 0.27),
        lit: (0.60, 0.67, 0.84), shade: (0.05, 0.08, 0.17), threshold: 0.53, stars: true),
]

/// Cloud density at a point: warped fractal noise, gathered in banks on the
/// sides and at the bottom so the middle stays clear for the name.
func density(_ u: Double, _ v: Double, _ seed: Int, _ threshold: Double) -> Double {
    let scale = 3.2
    let warpX = fbm(u * 1.5 + 4.1, v * 1.5 + 1.7, seed + 101, octaves: 4)
    let warpY = fbm(u * 1.5 + 8.3, v * 1.5 + 2.9, seed + 202, octaves: 4)
    let n = fbm(u * scale + warpX * 1.4, v * scale * 1.2 + warpY * 1.4, seed)
    // Banks: more cloud low down and towards the sides.
    let side = pow(abs(u - 0.5) * 2, 1.6)
    let low = smoothstep(0.35, 1.0, v)
    let bank = max(side * 0.55, low * 0.75)
    return smoothstep(threshold, threshold + 0.30, n + bank * 0.28 - 0.08)
}

func render(_ sky: Sky, seed: Int) -> [UInt8] {
    var pixels = [UInt8](repeating: 255, count: width * height * 4)
    for y in 0..<height {
        let v = Double(y) / Double(height)
        let skyColor = mix(sky.zenith, sky.horizon, pow(v, 1.4))
        for x in 0..<width {
            let u = Double(x) / Double(width)
            var color = skyColor
            if sky.stars {
                let star = hash(x, y, seed + 9)
                if star > 0.9985 {
                    let glow = (star - 0.9985) / 0.0015
                    color = mix(color, (0.95, 0.97, 1.0), glow * (1 - v) * 0.9)
                }
            }
            let d = density(u, v, seed, sky.threshold)
            if d > 0 {
                // Light comes from above: a cloud is bright where there is
                // less cloud just above it.
                let above = density(u, v - 0.02, seed, sky.threshold)
                // Small puffs inside, so a cloud has volume rather than a
                // flat middle.
                let puffs = fbm(u * 16, v * 18, seed + 55, octaves: 4)
                let light = clamp(0.66 + (d - above) * 1.5 + (puffs - 0.5) * 0.55 - v * 0.18)
                let cloud = mix(sky.shade, sky.lit, light)
                color = mix(color, cloud, d * 0.96)
            }
            let i = (y * width + x) * 4
            pixels[i] = UInt8(clamp(color.0) * 255)
            pixels[i + 1] = UInt8(clamp(color.1) * 255)
            pixels[i + 2] = UInt8(clamp(color.2) * 255)
        }
    }
    return pixels
}

let output = URL(fileURLWithPath: CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "assets/sky")
try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)

for (index, sky) in skies.enumerated() {
    var pixels = render(sky, seed: 17 + index * 7)
    let provider = CGDataProvider(data: Data(bytes: &pixels, count: pixels.count) as CFData)!
    let image = CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                        bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                        bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                        provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)!
    let jpeg = NSBitmapImageRep(cgImage: image).representation(using: .jpeg, properties: [.compressionFactor: 0.84])!
    try jpeg.write(to: output.appendingPathComponent("\(sky.name).jpg"))
    print("\(sky.name).jpg \(jpeg.count / 1024) KB")
}
