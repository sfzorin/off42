// Draws AppIcon.iconset (16…1024 px) for a Suite42 app, macOS 11+ style.
// usage: swift make_icon.swift <out-dir> <PDF42|DOC42|XLS42|IMG42|PPT42|SCN42|LBL42> [preview.png]
//        swift make_icon.swift --png <out-dir> <APP>   writes <app>-<px>.png (16…512) for the web, Windows and Linux
//        (scripts/export-app-icons.sh copies them everywhere, so every platform shows these same icons).
//
// Family look: a coloured squircle (Apple icon grid: 824/1024 body, 100 px margins, soft drop shadow). Each app
// shows its tool rather than a generic file sheet: PDF42 a signed sheet with a seal, DOC42 a fountain-pen nib,
// XLS42 a table with a chart, IMG42 a photograph, PPT42 a screen on a tripod, SCN42 a page leaving a scanner,
// LBL42 a sheet of stickers with one barcode label peeling off, SIG42 (the web signatures and stamps tool) a rubber
// stamp over its impression.
// Glyphs are drawn in a 100×100, y-down space (the design mockups' SVG coordinates) mapped onto the body.
// Sizes ≤ 32 px keep only each object's silhouette with thicker marks.
import AppKit

var args = CommandLine.arguments
let pngMode = args.count > 1 && args[1] == "--png"
if pngMode { args.remove(at: 1) }
let outDir = URL(fileURLWithPath: args[1])
let app = args[2]

func rgb(_ hex: Int, _ a: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: CGFloat(hex >> 16 & 0xFF) / 255, green: CGFloat(hex >> 8 & 0xFF) / 255, blue: CGFloat(hex & 0xFF) / 255, alpha: a)
}

/// Background gradient (top, bottom).
let palette: [String: (top: NSColor, bottom: NSColor)] = [
    "PDF42": (rgb(0xFF6A5C), rgb(0xD81E35)),
    "DOC42": (rgb(0x4FA3FF), rgb(0x1659D6)),
    "XLS42": (rgb(0x3FD486), rgb(0x0E8A4A)),
    "IMG42": (rgb(0xB57CFF), rgb(0x6A2BD9)),
    "PPT42": (rgb(0xFFB547), rgb(0xE5671A)),
    "SCN42": (rgb(0x3FD8E0), rgb(0x0B8FA6)),
    "LBL42": (rgb(0xFF9470), rgb(0xF2603A)),
    "SIG42": (rgb(0xF477B8), rgb(0xB21F78)),
]
guard let colors = palette[app] else { fatalError("unknown app \(app)") }

/// Output pixels per 1024-unit; shadows are specified in device space, so they are scaled by hand.
var deviceScale: CGFloat = 1

/// Superellipse (n = 5) — close to Apple's continuous-corner icon shape.
func squircle(_ r: NSRect) -> NSBezierPath {
    let p = NSBezierPath()
    let n: CGFloat = 5, steps = 720
    for i in 0..<steps {
        let t = CGFloat(i) / CGFloat(steps) * 2 * .pi
        let c = cos(t), s = sin(t)
        let x = r.midX + r.width / 2 * copysign(pow(abs(c), 2 / n), c)
        let y = r.midY + r.height / 2 * copysign(pow(abs(s), 2 / n), s)
        i == 0 ? p.move(to: NSPoint(x: x, y: y)) : p.line(to: NSPoint(x: x, y: y))
    }
    p.close()
    return p
}

/// `blur` and `dy` are in 1024-unit icon space; dy < 0 casts downwards.
func withShadow(_ color: NSColor, blur: CGFloat, dy: CGFloat, _ draw: () -> Void) {
    NSGraphicsContext.saveGraphicsState()
    let sh = NSShadow()
    sh.shadowColor = color
    sh.shadowBlurRadius = blur * deviceScale
    sh.shadowOffset = NSSize(width: 0, height: dy * deviceScale)
    sh.set()
    draw()
    NSGraphicsContext.restoreGraphicsState()
}

// MARK: - Glyph space (100×100, y down)

func rr(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ r: CGFloat) -> NSBezierPath {
    NSBezierPath(roundedRect: NSRect(x: x, y: y, width: w, height: h), xRadius: r, yRadius: r)
}

func circle(_ cx: CGFloat, _ cy: CGFloat, _ r: CGFloat) -> NSBezierPath {
    NSBezierPath(ovalIn: NSRect(x: cx - r, y: cy - r, width: r * 2, height: r * 2))
}

/// Absolute SVG path data: M, L, H, V, C and Z.
func path(_ d: String) -> NSBezierPath {
    let p = NSBezierPath()
    var tokens: [String] = []
    var number = ""
    for ch in d {
        if ch.isLetter { if !number.isEmpty { tokens.append(number); number = "" }; tokens.append(String(ch)) }
        else if ch == " " || ch == "," { if !number.isEmpty { tokens.append(number); number = "" } }
        else if ch == "-" && !number.isEmpty { tokens.append(number); number = "-" }
        else { number.append(ch) }
    }
    if !number.isEmpty { tokens.append(number) }
    var i = 0, command = "M", current = NSPoint.zero
    func next() -> CGFloat { defer { i += 1 }; return CGFloat(Double(tokens[i])!) }
    while i < tokens.count {
        if tokens[i].first!.isLetter { command = tokens[i]; i += 1; if command == "Z" { p.close(); continue } }
        switch command {
        case "M": current = NSPoint(x: next(), y: next()); p.move(to: current); command = "L"
        case "L": current = NSPoint(x: next(), y: next()); p.line(to: current)
        case "H": current = NSPoint(x: next(), y: current.y); p.line(to: current)
        case "V": current = NSPoint(x: current.x, y: next()); p.line(to: current)
        case "C":
            let c1 = NSPoint(x: next(), y: next()), c2 = NSPoint(x: next(), y: next())
            current = NSPoint(x: next(), y: next())
            p.curve(to: current, controlPoint1: c1, controlPoint2: c2)
        default: fatalError("unsupported path command \(command)")
        }
    }
    return p
}

func fill(_ p: NSBezierPath, _ color: NSColor) { color.setFill(); p.fill() }

func stroke(_ p: NSBezierPath, _ color: NSColor, _ width: CGFloat) {
    p.lineWidth = width
    p.lineCapStyle = .round
    p.lineJoinStyle = .round
    color.setStroke()
    p.stroke()
}

/// Fills with a soft drop shadow (icon-space units, scaled to glyph space).
func lifted(_ p: NSBezierPath, _ color: NSColor, alpha: CGFloat = 0.26) {
    withShadow(NSColor.black.withAlphaComponent(alpha), blur: 26, dy: -10) { fill(p, color) }
}

/// Rotates clockwise by `degrees` around (cx, cy), like SVG `rotate()`.
func rotated(_ degrees: CGFloat, _ cx: CGFloat, _ cy: CGFloat, _ draw: () -> Void) {
    NSGraphicsContext.saveGraphicsState()
    let t = NSAffineTransform()
    t.translateX(by: cx, yBy: cy)
    t.rotate(byDegrees: degrees)
    t.translateX(by: -cx, yBy: -cy)
    t.concat()
    draw()
    NSGraphicsContext.restoreGraphicsState()
}

func clipped(_ clip: NSBezierPath, _ draw: () -> Void) {
    NSGraphicsContext.saveGraphicsState()
    clip.addClip()
    draw()
    NSGraphicsContext.restoreGraphicsState()
}

func star(_ cx: CGFloat, _ cy: CGFloat, outer: CGFloat, inner: CGFloat, points: Int) -> NSBezierPath {
    let p = NSBezierPath()
    for k in 0..<(points * 2) {
        let r = k % 2 == 0 ? outer : inner
        let a = -CGFloat.pi / 2 + CGFloat(k) * .pi / CGFloat(points)
        let pt = NSPoint(x: cx + r * cos(a), y: cy + r * sin(a))
        k == 0 ? p.move(to: pt) : p.line(to: pt)
    }
    p.close()
    return p
}

/// Draws in a 1024×1024 coordinate space (origin bottom-left).
func drawIcon(small: Bool) {
    // Body
    let bodyRect = NSRect(x: 100, y: 100, width: 824, height: 824)
    let body = squircle(bodyRect)
    withShadow(NSColor.black.withAlphaComponent(0.28), blur: 28, dy: -12) {
        colors.bottom.setFill()
        body.fill()
    }
    NSGraphicsContext.saveGraphicsState()
    body.addClip()
    NSGradient(starting: colors.top, ending: colors.bottom)!.draw(in: bodyRect, angle: -90)
    // Soft top light
    NSGradient(colors: [NSColor.white.withAlphaComponent(0.22), NSColor.white.withAlphaComponent(0)])!
        .draw(in: NSRect(x: 100, y: 560, width: 824, height: 364), angle: -90)

    // Glyph space: (0, 0) top-left of the body, 100 units across, y down.
    let t = NSAffineTransform()
    t.translateX(by: bodyRect.minX, yBy: bodyRect.maxY)
    t.scaleX(by: bodyRect.width / 100, yBy: -bodyRect.height / 100)
    t.concat()
    drawGlyph(small: small)
    NSGraphicsContext.restoreGraphicsState()

    NSColor.white.withAlphaComponent(0.18).setStroke()
    body.lineWidth = 4
    body.stroke()
}

func drawGlyph(small: Bool) {
    let white = NSColor.white
    switch app {
    case "PDF42":
        // A signed sheet, tilted, with a round seal overlapping its corner.
        let ink = rgb(0xB3122A)
        rotated(-6, 50, 50) {
            lifted(rr(22, 14, 52, 68, 5), white)
            guard !small else { return }
            fill(rr(29, 23, 30, 4, 2), rgb(0xF0C9CD))
            for (y, w) in [(31.0, 38.0), (37, 34), (43, 36)] { fill(rr(29, CGFloat(y), CGFloat(w), 3, 1.5), rgb(0xEEDDE0)) }
            stroke(path("M28 66 C32 54 37 70 42 60 C45 54 47 66 52 61"), rgb(0x1F3D94), 2.6)
        }
        if small {
            stroke(circle(66, 66, 16), ink, 6)
        } else {
            fill(circle(66, 66, 16), white.withAlphaComponent(0.15))
            stroke(circle(66, 66, 16), ink, 3.4)
            stroke(circle(66, 66, 10.5), ink, 1.4)
            fill(star(66, 66.4, outer: 6, inner: 2.6, points: 5), ink)
        }

    case "DOC42":
        // A fountain-pen nib over a few faint lines, finishing a handwritten stroke.
        if !small {
            for (y, w) in [(22.0, 34.0), (30, 26), (38, 30)] { fill(rr(16, CGFloat(y), CGFloat(w), 3, 1.5), white.withAlphaComponent(0.28)) }
        }
        let nibBlue = rgb(0x2C6FE0)
        rotated(38, 52, 48) {
            let nib = path("M52 10 C65 26 72 42 68 57 L60 70 L52 86 L44 70 L36 57 C32 42 39 26 52 10 Z")
            withShadow(NSColor.black.withAlphaComponent(0.25), blur: 22, dy: -9) { fill(nib, white) }
            if small {
                fill(circle(52, 46, 6), nibBlue)
                return
            }
            clipped(nib) { NSGradient(starting: white, ending: rgb(0xE3EBF8))!.draw(in: NSRect(x: 30, y: 10, width: 44, height: 76), angle: 0) }
            stroke(path("M52 48 L52 84"), nibBlue, 2.4)
            fill(circle(52, 46, 4.2), nibBlue)
        }
        if !small { stroke(path("M14 84 C24 78 32 86 42 80 C48 77 52 82 58 80"), white.withAlphaComponent(0.85), 3) }

    case "XLS42":
        // A table whose numbers rise into a bar chart.
        let panel = rr(17, 19, 66, 62, 8)
        lifted(panel, white)
        if !small {
            clipped(panel) {
                fill(NSBezierPath(rect: NSRect(x: 17, y: 19, width: 66, height: 13)), rgb(0xD5F3E2))
                stroke(path("M39 32 V81 M61 32 V81"), rgb(0xE6F2EA), 1.2)
            }
        }
        let bars: [(CGFloat, CGFloat, CGFloat, Int)] = small
            ? [(25, 56, 18, 0x13A35A), (44, 45, 29, 0x13A35A), (63, 34, 40, 0x0E8A4A)]
            : [(25, 58, 16, 0x13A35A), (45, 47, 27, 0x13A35A), (65, 37, 37, 0x0E8A4A)]
        for (x, y, h, c) in bars { fill(rr(x, y, small ? 12 : 10, h, 2), rgb(c)) }
        if !small { stroke(path("M30 52 L50 41 L70 31"), rgb(0xF2A93B), 2.6) }

    case "PPT42":
        // A presentation screen on a tripod, showing a pie and bars.
        let accent = rgb(0xE5671A)
        if !small { lifted(rr(13, 16, 74, 6, 3), rgb(0xFFF3E2), alpha: 0.2) }
        lifted(small ? rr(15, 18, 70, 44, 3) : rr(17, 20, 66, 42, 3), white)
        if small {
            fill(circle(38, 40, 12), accent)
        } else {
            fill(circle(36, 41, 11), rgb(0xFCE3CF))
            let wedge = NSBezierPath()
            wedge.move(to: NSPoint(x: 36, y: 41))
            wedge.appendArc(withCenter: NSPoint(x: 36, y: 41), radius: 11, startAngle: -90, endAngle: 17, clockwise: false)
            wedge.close()
            fill(wedge, accent)
            fill(rr(54, 44, 6, 11, 1.5), rgb(0xF4A259))
            fill(rr(63, 37, 6, 18, 1.5), accent)
            fill(rr(72, 30, 6, 25, 1.5), rgb(0xC9520F))
        }
        stroke(path("M50 62 V72 M50 72 L37 87 M50 72 L63 87"), white, small ? 7 : 4)

    case "SCN42":
        // A page leaving a dark scanner through a glowing slot.
        lifted(rr(26, 12, 48, 48, 4), white)
        if !small {
            fill(rr(32, 20, 26, 4, 2), rgb(0x7FD3DC))
            for (y, w) in [(28.0, 36.0), (34, 32), (40, 34)] { fill(rr(32, CGFloat(y), CGFloat(w), 3, 1.5), rgb(0xCDEBEF)) }
        }
        let scanner = rr(13, 54, 74, 28, 8)
        withShadow(NSColor.black.withAlphaComponent(0.3), blur: 24, dy: -10) { fill(scanner, rgb(0x0D3A47)) }
        if !small {
            clipped(scanner) { NSGradient(starting: rgb(0x175062), ending: rgb(0x0A2E39))!.draw(in: NSRect(x: 13, y: 54, width: 74, height: 28), angle: 90) }
            fill(rr(19, 60, 62, 3, 1.5), rgb(0x1E5766))
            fill(circle(76, 73, 2.6), rgb(0x5CF2A0))
            withShadow(rgb(0x7FF7FF, 0.95), blur: 40, dy: 0) { fill(rr(9, 49, 82, 6, 3), rgb(0xA6FCFF)) }
            fill(rr(9, 50, 82, 4, 2), rgb(0xE9FFFF))
        } else {
            fill(rr(9, 48, 82, 8, 4), rgb(0xE9FFFF))
        }

    case "SIG42":
        // A rubber stamp above the impression it left: a signature inside an inked frame.
        let ink = rgb(0x8E145E)
        lifted(rr(14, 62, 72, 24, 5), white)
        if !small {
            stroke(rr(18.5, 66.5, 63, 15, 3), ink.withAlphaComponent(0.55), 1.4)
            stroke(path("M24 78 C28 66 32 80 37 72 C40 67 42 77 46 74 C49 72 50 70 53 73 C55 75 58 74 61 71"), ink, 2.4)
            stroke(path("M63 76 L76 76"), ink.withAlphaComponent(0.55), 1.6)
        }
        fill(circle(50, 18, small ? 11 : 10), white)
        fill(rr(44, 25, 12, 14, 3), white.withAlphaComponent(small ? 1 : 0.85))
        lifted(rr(25, 37, 50, 15, 5), white)
        fill(rr(27, 51, 46, small ? 6 : 4.5, 2), ink)
        if !small { fill(rr(30, 41, 18, 3, 1.5), rgb(0xF7D3E7)) }

    case "LBL42":
        // A sticker sheet with one barcode label peeling off its corner.
        let coral = rgb(0xF2603A)
        rotated(-5, 50, 50) {
            lifted(rr(18, 12, 54, 72, 5), white)
            if !small {
                for row in 0..<4 { for col in 0..<2 {
                    fill(rr(23 + CGFloat(col) * 23, 17 + CGFloat(row) * 16.5, 20, 13, 3), rgb(0xFDE3DA))
                } }
            }
        }
        rotated(9, 58, 60) {
            let label = rr(34, 44, 46, 30, 6)
            withShadow(NSColor.black.withAlphaComponent(0.28), blur: 22, dy: -8) { fill(label, white) }
            if small {
                for (i, x) in [42.0, 50, 58, 66].enumerated() { fill(rr(CGFloat(x), 51, i % 2 == 0 ? 4 : 3, 16, 0), rgb(0x2A1A16)) }
            } else {
                fill(rr(39, 49, 13, 4, 2), coral)
                let bars: [(Double, Double)] = [(40, 1.6), (43, 0.8), (45, 2.4), (49, 0.8), (51, 1.6), (54, 0.8), (56, 2.4), (60, 1.2),
                                                (62.5, 0.8), (64.5, 2.4), (68, 0.8), (70, 1.6), (73, 0.8)]
                for (x, w) in bars { fill(rr(CGFloat(x), 56, CGFloat(w), 12, 0), rgb(0x2A1A16)) }
                // The peeled corner: the label's back curls up showing the liner colour.
                fill(path("M80 61 L80 68 C80 71.3 77.3 74 74 74 L67 74 C71 70 75 66 80 61 Z"), rgb(0xFFD2C2))
                stroke(path("M80 61 C75 66 71 70 67 74"), coral.withAlphaComponent(0.6), 1)
            }
        }

    default: // IMG42
        // A photograph on top of another, with a sparkle for editing.
        if !small { rotated(9, 54, 45) { fill(rr(26, 20, 56, 50, 5), white.withAlphaComponent(0.45)) } }
        rotated(-6, 48, 52) {
            lifted(rr(18, 26, 60, 54, 5), white)
            let inner = small ? rr(18, 26, 60, 54, 5) : rr(23, 31, 50, 38, 2.5)
            clipped(inner) {
                if !small { NSGradient(starting: rgb(0xC9B0FF), ending: rgb(0xF4ECFF))!.draw(in: NSRect(x: 23, y: 31, width: 50, height: 38), angle: 90) }
                fill(circle(61, 40, small ? 7 : 5), rgb(0xFFC23C))
                let bottom: CGFloat = small ? 80 : 69
                fill(path("M23 \(bottom) L38 49 L48 60 L56 52 L73 \(bottom) Z"), rgb(0x7B3FE4))
                if !small { fill(path("M23 69 L38 49 L44 56 L33 69 Z"), rgb(0x5A23C2)) }
            }
        }
        if !small { fill(star(80, 23, outer: 9, inner: 2.4, points: 4), white) }
    }
}

func render(_ px: Int) -> NSBitmapImageRep {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px, bitsPerSample: 8,
                               samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                               colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    let ctx = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.current = ctx
    ctx.imageInterpolation = .high
    let t = NSAffineTransform()
    t.scale(by: CGFloat(px) / 1024)
    deviceScale = CGFloat(px) / 1024
    t.concat()
    drawIcon(small: px <= 32)
    NSGraphicsContext.restoreGraphicsState()
    return rep
}

if pngMode {
    try FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)
    for px in [16, 32, 48, 64, 128, 256, 512] {
        let name = "\(app.lowercased())-\(px).png"
        try render(px).representation(using: .png, properties: [:])!.write(to: outDir.appendingPathComponent(name))
    }
    exit(0)
}

let iconset = outDir.appendingPathComponent("AppIcon.iconset")
try? FileManager.default.removeItem(at: iconset)
try FileManager.default.createDirectory(at: iconset, withIntermediateDirectories: true)
for base in [16, 32, 128, 256, 512] {
    try render(base).representation(using: .png, properties: [:])!.write(to: iconset.appendingPathComponent("icon_\(base)x\(base).png"))
    try render(base * 2).representation(using: .png, properties: [:])!.write(to: iconset.appendingPathComponent("icon_\(base)x\(base)@2x.png"))
}
