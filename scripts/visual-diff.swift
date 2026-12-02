// Pixel diff for the visual-regression gate. Usage:
//   visual-diff <baseline.png> <current.png> <diff-out.png> <max-ratio>
// A pixel "differs" when any channel moves more than 16/255 (absorbs
// sub-pixel AA noise). Exit 0 = within budget, 1 = over budget,
// 2 = size mismatch or unreadable input. Writes a red-on-gray diff
// image only when pixels differ.
import AppKit

func load(_ path: String) -> NSBitmapImageRep? {
    guard let data = FileManager.default.contents(atPath: path) else { return nil }
    return NSBitmapImageRep(data: data)
}

let a = CommandLine.arguments
guard a.count == 5, let maxRatio = Double(a[4]) else {
    fputs("usage: visual-diff <baseline> <current> <diff-out> <max-ratio>\n", stderr); exit(2)
}
guard let base = load(a[1]), let cur = load(a[2]) else { fputs("unreadable input\n", stderr); exit(2) }
let w = base.pixelsWide, h = base.pixelsHigh
guard cur.pixelsWide == w, cur.pixelsHigh == h else {
    print("size mismatch: baseline \(w)x\(h) vs current \(cur.pixelsWide)x\(cur.pixelsHigh)"); exit(2)
}
let out = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: w, pixelsHigh: h, bitsPerSample: 8,
                           samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                           colorSpaceName: .deviceRGB, bytesPerRow: w * 4, bitsPerPixel: 32)!
var differ = 0
for y in 0..<h {
    for x in 0..<w {
        var p = [Int](repeating: 0, count: 4), q = [Int](repeating: 0, count: 4)
        base.getPixel(&p, atX: x, y: y)
        cur.getPixel(&q, atX: x, y: y)
        let d = zip(p.prefix(3), q.prefix(3)).map { abs($0 - $1) }.max() ?? 0
        var o: [Int]
        if d > 16 {
            differ += 1; o = [255, 0, 0, 255]
        } else {
            let g = (q[0] + q[1] + q[2]) / 3 / 3 + 40; o = [g, g, g, 255]
        }
        out.setPixel(&o, atX: x, y: y)
    }
}
let ratio = Double(differ) / Double(w * h)
print(String(format: "%.4f%% pixels differ (%d)", ratio * 100, differ))
if differ > 0, let png = out.representation(using: .png, properties: [:]) {
    try? png.write(to: URL(fileURLWithPath: a[3]))
}
exit(ratio > maxRatio ? 1 : 0)
