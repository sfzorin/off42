import AppKit
import Shared

enum PaintTool: Int, CaseIterable {
    case brush = 1, pencil, eraser, fill, eyedropper, rectangle, ellipse, line, arrow, text

    var title: String {
        switch self {
        case .brush: return L("Brush")
        case .pencil: return L("Pencil")
        case .eraser: return L("Eraser")
        case .fill: return L("Fill")
        case .eyedropper: return L("Eyedropper")
        case .rectangle: return L("Rectangle")
        case .ellipse: return L("Ellipse")
        case .line: return L("Line")
        case .arrow: return L("Arrow")
        case .text: return L("Text")
        }
    }

    var symbol: String {
        switch self {
        case .brush: return "paintbrush"
        case .pencil: return "pencil"
        case .eraser: return "eraser"
        case .fill: return "drop.halffull"
        case .eyedropper: return "eyedropper"
        case .rectangle: return "rectangle"
        case .ellipse: return "circle"
        case .line: return "line.diagonal"
        case .arrow: return "arrow.right"
        case .text: return "textformat"
        }
    }

    /// Single-key shortcut while the canvas has focus.
    var key: String {
        switch self {
        case .brush: return "b"
        case .pencil: return "n"
        case .eraser: return "e"
        case .fill: return "g"
        case .eyedropper: return "i"
        case .rectangle: return "r"
        case .ellipse: return "o"
        case .line: return "l"
        case .arrow: return "a"
        case .text: return "t"
        }
    }

    var isStroke: Bool { self == .brush || self == .pencil || self == .eraser }
    var isShape: Bool { self == .rectangle || self == .ellipse || self == .line || self == .arrow }
    static let shapes: [PaintTool] = [.rectangle, .ellipse, .line, .arrow]
    /// Tools that paint pixels (need an unlocked, visible layer).
    var paints: Bool { self != .eyedropper }

    /// Which of size / hardness / opacity / tolerance the strip shows for this tool.
    var usesSize: Bool { isStroke || isShape || self == .text }
    var usesHardness: Bool { self == .brush || self == .eraser }
    var usesOpacity: Bool { self != .eyedropper }
    var usesTolerance: Bool { self == .fill }
}

struct ToolSettings: Equatable {
    var size: CGFloat
    /// 0 = soft edge from the centre, 1 = hard edge.
    var hardness: CGFloat
    var opacity: CGFloat
    /// Dab spacing as a fraction of the size.
    var spacing: CGFloat = 0.25
    /// 0…0.9: how much the pointer path is smoothed.
    var smoothing: CGFloat = 0.5
    /// Flood fill: largest per-channel difference (0…255) still filled.
    var tolerance: Int = 32

    static func defaults(_ tool: PaintTool) -> ToolSettings {
        switch tool {
        case .brush: return ToolSettings(size: 12, hardness: 0.8, opacity: 1)
        case .pencil: return ToolSettings(size: 1, hardness: 1, opacity: 1, spacing: 0, smoothing: 0)
        case .eraser: return ToolSettings(size: 24, hardness: 0.8, opacity: 1)
        case .fill: return ToolSettings(size: 1, hardness: 1, opacity: 1)
        case .eyedropper: return ToolSettings(size: 1, hardness: 1, opacity: 1)
        case .text: return ToolSettings(size: 36, hardness: 1, opacity: 1)
        default: return ToolSettings(size: 4, hardness: 1, opacity: 1)
        }
    }
}

/// Brush presets: parameter sets for the brush (Pencil switches to the pencil tool).
enum BrushPreset: Int, CaseIterable {
    case round, soft, pencil, marker, airbrush

    var title: String {
        switch self {
        case .round: return L("Round")
        case .soft: return L("Soft")
        case .pencil: return L("Pencil")
        case .marker: return L("Marker")
        case .airbrush: return L("Airbrush")
        }
    }

    var tool: PaintTool { self == .pencil ? .pencil : .brush }

    var settings: ToolSettings {
        switch self {
        case .round: return ToolSettings(size: 12, hardness: 0.8, opacity: 1)
        case .soft: return ToolSettings(size: 40, hardness: 0, opacity: 1)
        case .pencil: return ToolSettings.defaults(.pencil)
        case .marker: return ToolSettings(size: 18, hardness: 0.9, opacity: 0.5, spacing: 0.15)
        case .airbrush: return ToolSettings(size: 80, hardness: 0, opacity: 0.2, spacing: 0.08, smoothing: 0.6)
        }
    }
}

/// One brush, pencil or eraser stroke: round dabs stamped along the smoothed pointer path into a stroke buffer,
/// merged into the layer at the stroke's opacity when it ends (dabs inside one stroke do not build up opacity).
final class PaintStroke {
    let tool: PaintTool
    let settings: ToolSettings
    let buffer: CGContext
    private(set) var dirty = CGRect.null
    private(set) var lastPoint: CGPoint?
    private var smoothed: CGPoint?
    private var lastPressure: CGFloat = 1
    private var travelled: CGFloat = 0
    private let gradient: CGGradient?
    private let color: CGColor

    init?(tool: PaintTool, settings: ToolSettings, color: NSColor, width: Int, height: Int) {
        guard let ctx = PaintColor.context(width, height) else { return nil }
        self.tool = tool
        self.settings = settings
        buffer = ctx
        // The eraser stamps an opaque mask; its merge removes pixels.
        let c = tool == .eraser ? NSColor.black : color
        self.color = PaintColor.cg(c)
        let h = min(1, max(0, settings.hardness))
        gradient = h >= 0.99 || tool == .pencil ? nil :
            CGGradient(colorsSpace: PaintColor.space, colors: [PaintColor.cg(c), PaintColor.cg(c), PaintColor.cg(c, alpha: 0)] as CFArray,
                       locations: [0, h, 1])
        buffer.setShouldAntialias(tool != .pencil)
        buffer.setFillColor(self.color)
    }

    private var spacing: CGFloat {
        tool == .pencil ? 1 : max(1, settings.size * max(0.02, settings.spacing))
    }

    func begin(at p: CGPoint, pressure: CGFloat = 1) {
        smoothed = p
        lastPoint = p
        lastPressure = pressure
        travelled = 0
        stamp(p, pressure: pressure)
    }

    /// Adds a pointer sample; `smooth: false` for straight lines (⇧-click).
    func add(_ raw: CGPoint, pressure: CGFloat = 1, smooth: Bool = true) {
        guard let s = smoothed else { begin(at: raw, pressure: pressure); return }
        let k = smooth ? min(0.9, max(0, settings.smoothing)) : 0
        let p = CGPoint(x: s.x + (raw.x - s.x) * (1 - k), y: s.y + (raw.y - s.y) * (1 - k))
        smoothed = p
        segment(to: p, pressure: pressure)
    }

    /// Ends at the actual pointer position (smoothing lags behind it).
    func end(at p: CGPoint, pressure: CGFloat = 1) {
        if let s = smoothed, hypot(p.x - s.x, p.y - s.y) > 0.5 { segment(to: p, pressure: pressure) }
    }

    private func segment(to b: CGPoint, pressure: CGFloat) {
        guard let a = lastPoint else { return }
        let dx = b.x - a.x, dy = b.y - a.y, length = hypot(dx, dy)
        guard length > 0 else { return }
        let step = spacing
        var position = step - travelled
        let p0 = lastPressure
        while position <= length {
            let t = position / length
            stamp(CGPoint(x: a.x + dx * t, y: a.y + dy * t), pressure: p0 + (pressure - p0) * t)
            position += step
        }
        travelled = length - (position - step)
        lastPoint = b
        lastPressure = pressure
    }

    /// Stamps one dab (exposed for selftests).
    func stamp(_ p: CGPoint, pressure: CGFloat = 1) {
        let pr = min(1, max(0.05, pressure))
        let size = max(1, settings.size * pr)
        let r = size / 2
        let ctx = buffer
        if tool == .pencil {
            // Hard, aliased pixels.
            let rect: CGRect
            if size < 1.5 {
                rect = CGRect(x: floor(p.x), y: floor(p.y), width: 1, height: 1)
                ctx.fill(rect)
            } else {
                let s = size.rounded()
                rect = CGRect(x: (p.x - s / 2).rounded(), y: (p.y - s / 2).rounded(), width: s, height: s)
                ctx.fillEllipse(in: rect)
            }
            dirty = dirty.union(rect)
            return
        }
        let rect = CGRect(x: p.x - r, y: p.y - r, width: size, height: size)
        ctx.saveGState()
        ctx.setAlpha(pr < 1 ? pr : 1)
        if let gradient {
            ctx.drawRadialGradient(gradient, startCenter: p, startRadius: 0, endCenter: p, endRadius: r, options: [])
        } else {
            ctx.fillEllipse(in: rect)
        }
        ctx.restoreGState()
        dirty = dirty.union(rect.insetBy(dx: -1, dy: -1))
    }

    /// Draws the stroke buffer into `ctx` (a layer bitmap or a preview copy), limited to `rect`.
    func merge(into ctx: CGContext, rect: CGRect? = nil) {
        guard !dirty.isNull, let image = buffer.makeImage() else { return }
        ctx.saveGState()
        ctx.clip(to: rect ?? dirty)
        ctx.setAlpha(min(1, max(0, settings.opacity)))
        ctx.setBlendMode(tool == .eraser ? .destinationOut : .normal)
        PaintColor.draw(image, in: CGRect(x: 0, y: 0, width: ctx.width, height: ctx.height), of: ctx)
        ctx.restoreGState()
    }

    /// Clears the buffer (shape previews redraw from scratch each drag).
    func reset() {
        if !dirty.isNull { buffer.clear(dirty.insetBy(dx: -2, dy: -2)) }
        dirty = .null
    }

    // MARK: Shapes

    /// Draws a rectangle, ellipse, line or arrow from `a` to `b` into the buffer (replacing what was there).
    func shape(_ kind: PaintTool, from a: CGPoint, to b: CGPoint) {
        reset()
        let ctx = buffer
        let w = max(1, settings.size)
        ctx.saveGState()
        ctx.setStrokeColor(color)
        ctx.setFillColor(color)
        ctx.setLineWidth(w)
        ctx.setLineCap(.round)
        ctx.setLineJoin(.round)
        let rect = CGRect(x: min(a.x, b.x), y: min(a.y, b.y), width: abs(b.x - a.x), height: abs(b.y - a.y))
        var bounds = rect
        switch kind {
        case .rectangle:
            ctx.setLineJoin(.miter)
            ctx.stroke(rect)
        case .ellipse:
            ctx.strokeEllipse(in: rect)
        case .line, .arrow:
            ctx.move(to: a)
            let angle = atan2(b.y - a.y, b.x - a.x)
            let head = max(10, w * 4)
            var end = b
            if kind == .arrow, hypot(b.x - a.x, b.y - a.y) > 1 {
                end = CGPoint(x: b.x - cos(angle) * head * 0.6, y: b.y - sin(angle) * head * 0.6)
            }
            ctx.addLine(to: end)
            ctx.strokePath()
            if kind == .arrow, hypot(b.x - a.x, b.y - a.y) > 1 {
                let spread: CGFloat = .pi / 7
                let p1 = CGPoint(x: b.x - cos(angle - spread) * head, y: b.y - sin(angle - spread) * head)
                let p2 = CGPoint(x: b.x - cos(angle + spread) * head, y: b.y - sin(angle + spread) * head)
                ctx.move(to: b); ctx.addLine(to: p1); ctx.addLine(to: p2); ctx.closePath()
                ctx.fillPath()
                bounds = bounds.union(CGRect(x: min(p1.x, p2.x), y: min(p1.y, p2.y), width: abs(p1.x - p2.x), height: abs(p1.y - p2.y)))
            }
        default: break
        }
        ctx.restoreGState()
        dirty = bounds.insetBy(dx: -w - 2, dy: -w - 2)
    }

    /// Rasterizes text with its top-left at `origin`; `size` is the font size in pixels.
    func text(_ string: String, at origin: CGPoint, font: NSFont, color textColor: NSColor) {
        reset()
        guard !string.isEmpty else { return }
        let attributed = NSAttributedString(string: string, attributes: [.font: font, .foregroundColor: textColor])
        let bounds = attributed.boundingRect(with: NSSize(width: 100_000, height: 100_000), options: [.usesLineFragmentOrigin])
        let rect = CGRect(origin: origin, size: CGSize(width: ceil(bounds.width) + 2, height: ceil(bounds.height) + 2))
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: buffer, flipped: true)
        attributed.draw(with: rect, options: [.usesLineFragmentOrigin])
        NSGraphicsContext.restoreGraphicsState()
        dirty = rect.insetBy(dx: -2, dy: -2)
    }

    /// Constrains a drag for ⇧: squares/circles for boxes, 45° steps for lines.
    static func constrain(_ kind: PaintTool, from a: CGPoint, to b: CGPoint) -> CGPoint {
        let dx = b.x - a.x, dy = b.y - a.y
        if kind == .rectangle || kind == .ellipse {
            let s = max(abs(dx), abs(dy))
            return CGPoint(x: a.x + (dx < 0 ? -s : s), y: a.y + (dy < 0 ? -s : s))
        }
        let angle = (atan2(dy, dx) / (.pi / 4)).rounded() * (.pi / 4), length = hypot(dx, dy)
        return CGPoint(x: a.x + cos(angle) * length, y: a.y + sin(angle) * length)
    }
}

enum PaintFill {
    /// Scanline flood fill of the region connected to (x, y) whose pixels differ from the seed by at most
    /// `tolerance` in every premultiplied channel. Returns the changed rectangle, or nil when nothing was filled.
    @discardableResult
    static func fill(_ layer: PaintLayer, x: Int, y: Int, color: NSColor, opacity: CGFloat, tolerance: Int) -> CGRect? {
        let w = layer.width, h = layer.height
        guard x >= 0, y >= 0, x < w, y < h else { return nil }
        let px = layer.bytes
        let seed = px + (y * w + x) * 4
        let s0 = Int(seed[0]), s1 = Int(seed[1]), s2 = Int(seed[2]), s3 = Int(seed[3])
        let tol = max(0, min(255, tolerance))
        func matches(_ i: Int) -> Bool {
            let p = px + i * 4
            return abs(Int(p[0]) - s0) <= tol && abs(Int(p[1]) - s1) <= tol && abs(Int(p[2]) - s2) <= tol && abs(Int(p[3]) - s3) <= tol
        }
        var mask = [Bool](repeating: false, count: w * h)
        var stack = [(x, y)]
        var minX = x, maxX = x, minY = y, maxY = y
        while let (sx, sy) = stack.popLast() {
            let row = sy * w
            guard !mask[row + sx], matches(row + sx) else { continue }
            var l = sx, r = sx
            while l > 0, !mask[row + l - 1], matches(row + l - 1) { l -= 1 }
            while r < w - 1, !mask[row + r + 1], matches(row + r + 1) { r += 1 }
            for i in l...r { mask[row + i] = true }
            minX = min(minX, l); maxX = max(maxX, r); minY = min(minY, sy); maxY = max(maxY, sy)
            for ny in [sy - 1, sy + 1] where ny >= 0 && ny < h {
                let nrow = ny * w
                var i = l
                while i <= r {
                    if !mask[nrow + i], matches(nrow + i) {
                        stack.append((i, ny))
                        // Skip the rest of this run: the scan from (i, ny) covers it.
                        while i <= r, matches(nrow + i) { i += 1 }
                    }
                    i += 1
                }
            }
        }
        let c = PaintColor.components(color)
        let a = min(1, max(0, c.a * opacity))
        let sr = c.r * a * 255, sg = c.g * a * 255, sb = c.b * a * 255, sa = a * 255
        let keep = 1 - a
        for yy in minY...maxY {
            for xx in minX...maxX where mask[yy * w + xx] {
                let p = px + (yy * w + xx) * 4
                p[0] = UInt8(min(255, (sr + CGFloat(p[0]) * keep).rounded()))
                p[1] = UInt8(min(255, (sg + CGFloat(p[1]) * keep).rounded()))
                p[2] = UInt8(min(255, (sb + CGFloat(p[2]) * keep).rounded()))
                p[3] = UInt8(min(255, (sa + CGFloat(p[3]) * keep).rounded()))
            }
        }
        return CGRect(x: minX, y: minY, width: maxX - minX + 1, height: maxY - minY + 1)
    }
}
