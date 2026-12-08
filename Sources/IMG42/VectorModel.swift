import AppKit
import Shared
import CoreText
import ImageIO
import UniformTypeIdentifiers

// Vector document model of IMG42's vector editor: a tree of objects in SVG user space (y down).
// Top-level objects are layers (groups). Everything is a value type, so a snapshot of `VDocument`
// is a complete undo state.

/// An sRGB colour with alpha.
struct VColor: Equatable {
    var r: CGFloat, g: CGFloat, b: CGFloat, a: CGFloat

    init(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1) { self.r = r; self.g = g; self.b = b; self.a = a }

    init(_ color: NSColor) {
        let c = color.usingColorSpace(.sRGB) ?? NSColor.black
        self.init(c.redComponent, c.greenComponent, c.blueComponent, c.alphaComponent)
    }

    static let black = VColor(0, 0, 0)
    static let white = VColor(1, 1, 1)

    var cg: CGColor { CGColor(srgbRed: r, green: g, blue: b, alpha: a) }
    var ns: NSColor { NSColor(srgbRed: r, green: g, blue: b, alpha: a) }

    /// `#rrggbb` (alpha is written separately as an opacity attribute).
    var hex: String {
        func c(_ v: CGFloat) -> Int { Int((min(1, max(0, v)) * 255).rounded()) }
        return String(format: "#%02x%02x%02x", c(r), c(g), c(b))
    }

    func close(to o: VColor, tolerance: CGFloat = 0.01) -> Bool {
        abs(r - o.r) <= tolerance && abs(g - o.g) <= tolerance && abs(b - o.b) <= tolerance && abs(a - o.a) <= tolerance
    }
}

/// A path node with its two Bézier handles (absolute positions; a handle equal to the point is retracted).
struct VNode: Equatable {
    var point: CGPoint
    var inHandle: CGPoint
    var outHandle: CGPoint
    var smooth = false

    init(_ p: CGPoint) { point = p; inHandle = p; outHandle = p }
    init(_ p: CGPoint, in i: CGPoint, out o: CGPoint, smooth: Bool) { point = p; inHandle = i; outHandle = o; self.smooth = smooth }

    mutating func move(by d: CGPoint) {
        point = point + d; inHandle = inHandle + d; outHandle = outHandle + d
    }
}

struct VSubpath: Equatable {
    var nodes: [VNode]
    var closed: Bool
}

/// Embedded raster data (PNG/JPEG bytes); decoded lazily and shared between snapshots.
final class VImageData: Equatable {
    let data: Data
    let mimeType: String
    private(set) lazy var image: CGImage? = {
        guard let src = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        return CGImageSourceCreateImageAtIndex(src, 0, nil)
    }()

    init(data: Data, mimeType: String) { self.data = data; self.mimeType = mimeType }

    /// PNG-encodes a CGImage.
    convenience init?(image: CGImage) {
        let out = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(out, UTType.png.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(dest, image, nil)
        guard CGImageDestinationFinalize(dest) else { return nil }
        self.init(data: out as Data, mimeType: "image/png")
    }

    static func == (a: VImageData, b: VImageData) -> Bool { a === b || a.data == b.data }
}

enum VTextAnchor: String { case start, middle, end }

struct VText: Equatable {
    var string: String
    /// Baseline origin of the first line.
    var origin: CGPoint
    var fontFamily = "Helvetica"
    var fontSize: CGFloat = 36
    var bold = false
    var italic = false
    var anchor = VTextAnchor.start
}

indirect enum VShape: Equatable {
    case group([VObject])
    case path([VSubpath])
    case rect(CGRect, radius: CGSize)
    case ellipse(CGRect)
    case line(CGPoint, CGPoint)
    case text(VText)
    case image(VImageData, CGRect)
}

enum VKind: String { case group, path, rect, ellipse, line, text, image }

struct VObject: Equatable {
    var id = UUID()
    var name: String
    var shape: VShape
    var fill: VColor?
    var stroke: VColor?
    var strokeWidth: CGFloat = 1
    var opacity: CGFloat = 1
    var transform = CGAffineTransform.identity
    var visible = true
    var locked = false
    var evenOdd = false
    var lineCap = CGLineCap.butt
    var lineJoin = CGLineJoin.miter
    var dash: [CGFloat] = []

    init(name: String, shape: VShape, fill: VColor? = nil, stroke: VColor? = nil, strokeWidth: CGFloat = 1) {
        self.name = name; self.shape = shape; self.fill = fill; self.stroke = stroke; self.strokeWidth = strokeWidth
    }

    static func group(_ name: String, _ children: [VObject] = []) -> VObject { VObject(name: name, shape: .group(children)) }

    var kind: VKind {
        switch shape {
        case .group: return .group
        case .path: return .path
        case .rect: return .rect
        case .ellipse: return .ellipse
        case .line: return .line
        case .text: return .text
        case .image: return .image
        }
    }

    var isGroup: Bool { if case .group = shape { return true }; return false }

    var children: [VObject] {
        get { if case .group(let c) = shape { return c }; return [] }
        set { if case .group = shape { shape = .group(newValue) } }
    }

    /// Editable outline in local coordinates (rect/ellipse/line converted), nil for text, images and groups.
    var subpaths: [VSubpath]? {
        switch shape {
        case .path(let s): return s
        case .rect, .ellipse, .line: return localPath.map(VGeometry.subpaths(from:))
        default: return nil
        }
    }

    /// Outline in local coordinates for paths and basic shapes.
    var localPath: CGPath? {
        switch shape {
        case .path(let subs): return VGeometry.cgPath(subs)
        case .rect(let r, let radius):
            let rx = min(max(0, radius.width), r.width / 2), ry = min(max(0, radius.height), r.height / 2)
            return rx > 0 && ry > 0 ? CGPath(roundedRect: r, cornerWidth: rx, cornerHeight: ry, transform: nil) : CGPath(rect: r, transform: nil)
        case .ellipse(let r): return CGPath(ellipseIn: r, transform: nil)
        case .line(let a, let b):
            let p = CGMutablePath(); p.move(to: a); p.addLine(to: b); return p
        default: return nil
        }
    }

    /// Bounds in local coordinates (geometry only, stroke excluded).
    var localBounds: CGRect {
        switch shape {
        case .group(let children):
            return children.filter(\.visible).reduce(CGRect.null) { $0.union($1.boundsInParent) }
        case .text(let t): return VRender.textBounds(t)
        case .image(_, let r): return r
        default:
            guard let p = localPath else { return .null }
            let b = p.boundingBoxOfPath
            return b
        }
    }

    var boundsInParent: CGRect {
        let b = localBounds
        return b.isNull ? b : b.applying(transform)
    }
}

struct VDocument: Equatable {
    var artboard: CGRect
    var layers: [VObject]
    /// Original root width/height attributes of an SVG (e.g. "210mm"), kept when its artboard is unchanged.
    var svgSize: (width: String, height: String, viewBox: CGRect)?

    init(artboard: CGRect, layers: [VObject]) { self.artboard = artboard; self.layers = layers }

    static func == (a: VDocument, b: VDocument) -> Bool {
        a.artboard == b.artboard && a.layers == b.layers && a.svgSize?.width == b.svgSize?.width && a.svgSize?.height == b.svgSize?.height
    }

    static func blank(size: CGSize = CGSize(width: 1080, height: 1080)) -> VDocument {
        VDocument(artboard: CGRect(origin: .zero, size: size), layers: [.group(L("Layer %d", 1))])
    }

    // MARK: Tree access by index path (first index = layer)

    func object(at path: [Int]) -> VObject? {
        guard let first = path.first, layers.indices.contains(first) else { return nil }
        var o = layers[first]
        for i in path.dropFirst() {
            let c = o.children
            guard c.indices.contains(i) else { return nil }
            o = c[i]
        }
        return o
    }

    mutating func modify(at path: [Int], _ body: (inout VObject) -> Void) {
        guard let first = path.first, layers.indices.contains(first) else { return }
        func walk(_ o: inout VObject, _ rest: ArraySlice<Int>) {
            guard let i = rest.first else { body(&o); return }
            var c = o.children
            guard c.indices.contains(i) else { return }
            walk(&c[i], rest.dropFirst())
            o.children = c
        }
        walk(&layers[first], path.dropFirst())
    }

    /// Children of the object at `parent` ([] = the layer list).
    func children(of parent: [Int]) -> [VObject] {
        parent.isEmpty ? layers : object(at: parent)?.children ?? []
    }

    mutating func setChildren(of parent: [Int], _ list: [VObject]) {
        if parent.isEmpty { layers = list } else { modify(at: parent) { $0.children = list } }
    }

    func path(of id: UUID) -> [Int]? {
        func search(_ list: [VObject], _ prefix: [Int]) -> [Int]? {
            for (i, o) in list.enumerated() {
                if o.id == id { return prefix + [i] }
                if o.isGroup, let found = search(o.children, prefix + [i]) { return found }
            }
            return nil
        }
        return search(layers, [])
    }

    func object(_ id: UUID) -> VObject? { path(of: id).flatMap { object(at: $0) } }

    mutating func modify(_ id: UUID, _ body: (inout VObject) -> Void) {
        if let p = path(of: id) { modify(at: p, body) }
    }

    @discardableResult
    mutating func remove(at path: [Int]) -> VObject? {
        guard let last = path.last else { return nil }
        let parent = Array(path.dropLast())
        var list = children(of: parent)
        guard list.indices.contains(last) else { return nil }
        let o = list.remove(at: last)
        setChildren(of: parent, list)
        return o
    }

    mutating func insert(_ o: VObject, parent: [Int], at index: Int) {
        var list = children(of: parent)
        list.insert(o, at: min(max(0, index), list.count))
        setChildren(of: parent, list)
    }

    /// Transform from the object's local space to document space (ancestors included).
    func worldTransform(at path: [Int]) -> CGAffineTransform {
        var t = CGAffineTransform.identity
        for k in stride(from: path.count, to: 0, by: -1) {
            if let o = object(at: Array(path.prefix(k))) { t = t.concatenating(o.transform) }
        }
        // `t` was built child-first: child.t · parent.t · …
        return t
    }

    /// Transform of the parent's local space (the space `object.transform` maps into).
    func parentTransform(at path: [Int]) -> CGAffineTransform { worldTransform(at: Array(path.dropLast())) }

    /// Whether the object or one of its ancestors is hidden or locked.
    func isEditable(at path: [Int]) -> Bool {
        for k in 1...max(1, path.count) {
            guard let o = object(at: Array(path.prefix(k))) else { return false }
            if !o.visible || o.locked { return false }
        }
        return true
    }

    /// Bounds of an object in document space.
    func worldBounds(at path: [Int]) -> CGRect {
        guard let o = object(at: path) else { return .null }
        let b = o.localBounds
        return b.isNull ? b : b.applying(worldTransform(at: path))
    }

    /// Applies a document-space transform `m` to the object at `path` (moves/scales it as seen on the canvas).
    mutating func applyWorld(_ m: CGAffineTransform, at path: [Int]) {
        let p = parentTransform(at: path)
        modify(at: path) { $0.transform = $0.transform.concatenating(p).concatenating(m).concatenating(p.inverted()) }
    }

    var allObjects: [VObject] {
        func flat(_ l: [VObject]) -> [VObject] { l.flatMap { [$0] + flat($0.children) } }
        return flat(layers)
    }

    var contentBounds: CGRect {
        layers.indices.reduce(CGRect.null) { $0.union(worldBounds(at: [$1])) }
    }
}

// MARK: - Geometry helpers

func + (a: CGPoint, b: CGPoint) -> CGPoint { CGPoint(x: a.x + b.x, y: a.y + b.y) }
func - (a: CGPoint, b: CGPoint) -> CGPoint { CGPoint(x: a.x - b.x, y: a.y - b.y) }
func * (a: CGPoint, s: CGFloat) -> CGPoint { CGPoint(x: a.x * s, y: a.y * s) }

extension CGPoint {
    var length: CGFloat { hypot(x, y) }
    func distance(to p: CGPoint) -> CGFloat { hypot(x - p.x, y - p.y) }
    func near(_ p: CGPoint, _ eps: CGFloat = 1e-6) -> Bool { abs(x - p.x) <= eps && abs(y - p.y) <= eps }
}

extension CGAffineTransform {
    /// Average linear scale (for stroke widths).
    var scale: CGFloat { sqrt(abs(a * d - b * c)) }
    /// Applies only the linear part (for vectors/deltas).
    func applyLinear(_ v: CGPoint) -> CGPoint { CGPoint(x: a * v.x + c * v.y, y: b * v.x + d * v.y) }
}

enum VGeometry {
    static func cgPath(_ subs: [VSubpath]) -> CGPath {
        let p = CGMutablePath()
        for s in subs where !s.nodes.isEmpty {
            p.move(to: s.nodes[0].point)
            func seg(_ a: VNode, _ b: VNode) {
                if a.outHandle.near(a.point) && b.inHandle.near(b.point) { p.addLine(to: b.point) }
                else { p.addCurve(to: b.point, control1: a.outHandle, control2: b.inHandle) }
            }
            for i in s.nodes.indices.dropFirst() { seg(s.nodes[i - 1], s.nodes[i]) }
            if s.closed {
                if s.nodes.count > 1 { seg(s.nodes[s.nodes.count - 1], s.nodes[0]) }
                p.closeSubpath()
            }
        }
        return p
    }

    /// Converts a CGPath into editable subpaths (quadratics become cubics; a closing node equal to the start is merged).
    static func subpaths(from path: CGPath) -> [VSubpath] {
        var result: [VSubpath] = []
        var current: VSubpath?
        var start = CGPoint.zero
        func flush() { if let c = current, !c.nodes.isEmpty { result.append(c) }; current = nil }
        func ensure() {
            if current == nil { current = VSubpath(nodes: [VNode(start)], closed: false) }
        }
        path.applyWithBlock { el in
            let e = el.pointee
            switch e.type {
            case .moveToPoint:
                flush(); start = e.points[0]; current = VSubpath(nodes: [VNode(start)], closed: false)
            case .addLineToPoint:
                ensure(); current!.nodes.append(VNode(e.points[0]))
            case .addQuadCurveToPoint:
                ensure()
                let p0 = current!.nodes[current!.nodes.count - 1].point, q = e.points[0], p = e.points[1]
                let c1 = p0 + (q - p0) * (2.0 / 3), c2 = p + (q - p) * (2.0 / 3)
                current!.nodes[current!.nodes.count - 1].outHandle = c1
                current!.nodes.append(VNode(p, in: c2, out: p, smooth: false))
            case .addCurveToPoint:
                ensure()
                current!.nodes[current!.nodes.count - 1].outHandle = e.points[0]
                current!.nodes.append(VNode(e.points[2], in: e.points[1], out: e.points[2], smooth: false))
            case .closeSubpath:
                ensure()
                var c = current!
                if c.nodes.count > 1, let last = c.nodes.last, last.point.near(c.nodes[0].point, 1e-4) {
                    c.nodes[0].inHandle = last.inHandle
                    c.nodes.removeLast()
                }
                c.closed = true
                result.append(c)
                current = nil
            @unknown default: break
            }
        }
        flush()
        return result.map(markSmooth)
    }

    /// Marks nodes whose handles are collinear and opposite as smooth.
    static func markSmooth(_ s: VSubpath) -> VSubpath {
        var s = s
        for i in s.nodes.indices {
            let n = s.nodes[i]
            let a = n.inHandle - n.point, b = n.outHandle - n.point
            guard a.length > 1e-6, b.length > 1e-6 else { s.nodes[i].smooth = false; continue }
            let cross = (a.x * b.y - a.y * b.x) / (a.length * b.length)
            let dot = (a.x * b.x + a.y * b.y)
            s.nodes[i].smooth = abs(cross) < 0.02 && dot < 0
        }
        return s
    }

    /// Splits the cubic segment a→b at t = 0.5, returning the updated a, the new middle node and the updated b.
    static func split(_ a: VNode, _ b: VNode) -> (VNode, VNode, VNode) {
        let p0 = a.point, p1 = a.outHandle, p2 = b.inHandle, p3 = b.point
        func mid(_ u: CGPoint, _ v: CGPoint) -> CGPoint { (u + v) * 0.5 }
        let p01 = mid(p0, p1), p12 = mid(p1, p2), p23 = mid(p2, p3)
        let p012 = mid(p01, p12), p123 = mid(p12, p23), m = mid(p012, p123)
        var na = a, nb = b
        let line = p1.near(p0) && p2.near(p3)
        if line { return (a, VNode(mid(p0, p3)), b) }
        na.outHandle = p01
        nb.inHandle = p23
        return (na, VNode(m, in: p012, out: p123, smooth: true), nb)
    }

    /// Converts an SVG elliptical arc into cubic Béziers appended to `path` (current point `p0`).
    static func addArc(_ path: CGMutablePath, from p0: CGPoint, rx: CGFloat, ry: CGFloat, rotation: CGFloat,
                       largeArc: Bool, sweep: Bool, to p: CGPoint) {
        var rx = abs(rx), ry = abs(ry)
        if p0.near(p) { return }
        if rx < 1e-9 || ry < 1e-9 { path.addLine(to: p); return }
        let phi = rotation * .pi / 180, cosP = cos(phi), sinP = sin(phi)
        let dx = (p0.x - p.x) / 2, dy = (p0.y - p.y) / 2
        let x1 = cosP * dx + sinP * dy, y1 = -sinP * dx + cosP * dy
        let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry)
        if lambda > 1 { rx *= sqrt(lambda); ry *= sqrt(lambda) }
        let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1
        let den = rx * rx * y1 * y1 + ry * ry * x1 * x1
        var coef = den == 0 ? 0 : sqrt(max(0, num / den))
        if largeArc == sweep { coef = -coef }
        let cx1 = coef * rx * y1 / ry, cy1 = -coef * ry * x1 / rx
        let cx = cosP * cx1 - sinP * cy1 + (p0.x + p.x) / 2, cy = sinP * cx1 + cosP * cy1 + (p0.y + p.y) / 2
        func angle(_ ux: CGFloat, _ uy: CGFloat, _ vx: CGFloat, _ vy: CGFloat) -> CGFloat {
            let a = atan2(ux * vy - uy * vx, ux * vx + uy * vy)
            return a
        }
        let theta1 = angle(1, 0, (x1 - cx1) / rx, (y1 - cy1) / ry)
        var delta = angle((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry)
        if !sweep && delta > 0 { delta -= 2 * .pi } else if sweep && delta < 0 { delta += 2 * .pi }
        let segments = max(1, Int(ceil(abs(delta) / (.pi / 2) - 1e-7)))
        let step = delta / CGFloat(segments)
        let k = 4.0 / 3.0 * tan(step / 4)
        func point(_ t: CGFloat) -> CGPoint {
            let x = rx * cos(t), y = ry * sin(t)
            return CGPoint(x: cosP * x - sinP * y + cx, y: sinP * x + cosP * y + cy)
        }
        func deriv(_ t: CGFloat) -> CGPoint {
            let x = -rx * sin(t), y = ry * cos(t)
            return CGPoint(x: cosP * x - sinP * y, y: sinP * x + cosP * y)
        }
        var t = theta1
        for i in 0..<segments {
            let t2 = t + step
            let a = point(t), b = i == segments - 1 ? p : point(t2)
            path.addCurve(to: b, control1: a + deriv(t) * k, control2: point(t2) - deriv(t2) * k)
            t = t2
        }
    }

    static func normalized(_ r: CGRect) -> CGRect { r.standardized }
}

// MARK: - Rendering

enum VRender {
    static func font(_ t: VText) -> CTFont {
        var traits: NSFontTraitMask = []
        if t.bold { traits.insert(.boldFontMask) }
        if t.italic { traits.insert(.italicFontMask) }
        let size = max(0.5, t.fontSize)
        if let f = NSFontManager.shared.font(withFamily: t.fontFamily, traits: traits, weight: t.bold ? 9 : 5, size: size) { return f as CTFont }
        if let f = NSFont(name: t.fontFamily, size: size) { return f as CTFont }
        let base = NSFont.systemFont(ofSize: size, weight: t.bold ? .bold : .regular)
        return (t.italic ? NSFontManager.shared.convert(base, toHaveTrait: .italicFontMask) : base) as CTFont
    }

    static func lines(_ t: VText, fill: VColor? = .black, stroke: VColor? = nil, strokeWidth: CGFloat = 0) -> [CTLine] {
        let font = font(t)
        var attrs: [NSAttributedString.Key: Any] = [NSAttributedString.Key(kCTFontAttributeName as String): font]
        attrs[NSAttributedString.Key(kCTForegroundColorAttributeName as String)] = (fill ?? VColor(0, 0, 0, 0)).cg
        if let stroke, strokeWidth > 0 {
            attrs[NSAttributedString.Key(kCTStrokeColorAttributeName as String)] = stroke.cg
            let pct = strokeWidth / max(0.5, t.fontSize) * 100
            attrs[NSAttributedString.Key(kCTStrokeWidthAttributeName as String)] = fill == nil ? pct : -pct
        }
        return t.string.components(separatedBy: "\n").map { CTLineCreateWithAttributedString(NSAttributedString(string: $0, attributes: attrs)) }
    }

    static func textBounds(_ t: VText) -> CGRect {
        let font = font(t)
        let ascent = CTFontGetAscent(font), descent = CTFontGetDescent(font)
        let lineHeight = t.fontSize * 1.2
        var r = CGRect.null
        for (i, line) in lines(t).enumerated() {
            let w = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil))
            let x = t.origin.x - (t.anchor == .middle ? w / 2 : t.anchor == .end ? w : 0)
            let y = t.origin.y + CGFloat(i) * lineHeight
            r = r.union(CGRect(x: x, y: y - ascent, width: max(w, 1), height: ascent + descent))
        }
        return r
    }

    /// Draws the document's layers into a y-down context.
    static func draw(_ doc: VDocument, in ctx: CGContext) {
        for layer in doc.layers { draw(layer, in: ctx) }
    }

    static func draw(_ o: VObject, in ctx: CGContext) {
        guard o.visible, o.opacity > 0 else { return }
        ctx.saveGState()
        defer { ctx.restoreGState() }
        ctx.concatenate(o.transform)
        let layered = o.opacity < 1
        if layered { ctx.setAlpha(o.opacity); ctx.beginTransparencyLayer(auxiliaryInfo: nil) }
        defer { if layered { ctx.endTransparencyLayer() } }
        switch o.shape {
        case .group(let children):
            for c in children { draw(c, in: ctx) }
        case .text(let t):
            let font = font(t)
            let lineHeight = t.fontSize * 1.2
            _ = font
            for (i, line) in lines(t, fill: o.fill, stroke: o.stroke, strokeWidth: o.strokeWidth).enumerated() {
                let w = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil))
                let dx: CGFloat = t.anchor == .middle ? -w / 2 : t.anchor == .end ? -w : 0
                ctx.saveGState()
                ctx.translateBy(x: t.origin.x + dx, y: t.origin.y + CGFloat(i) * lineHeight)
                ctx.scaleBy(x: 1, y: -1)
                // Flipped AppKit views preset a flipped text matrix; lines are drawn in an explicit y-up frame.
                ctx.textMatrix = .identity
                ctx.textPosition = .zero
                CTLineDraw(line, ctx)
                ctx.restoreGState()
            }
        case .image(let data, let rect):
            guard let image = data.image else { break }
            ctx.saveGState()
            ctx.translateBy(x: rect.minX, y: rect.maxY)
            ctx.scaleBy(x: 1, y: -1)
            ctx.interpolationQuality = .high
            ctx.draw(image, in: CGRect(origin: .zero, size: rect.size))
            ctx.restoreGState()
        default:
            guard let path = o.localPath else { break }
            if let fill = o.fill, o.kind != .line {
                ctx.addPath(path)
                ctx.setFillColor(fill.cg)
                ctx.fillPath(using: o.evenOdd ? .evenOdd : .winding)
            }
            if let stroke = o.stroke, o.strokeWidth > 0 {
                ctx.addPath(path)
                ctx.setStrokeColor(stroke.cg)
                ctx.setLineWidth(o.strokeWidth)
                ctx.setLineCap(o.lineCap)
                ctx.setLineJoin(o.lineJoin)
                if !o.dash.isEmpty { ctx.setLineDash(phase: 0, lengths: o.dash) }
                ctx.strokePath()
            }
        }
    }

    /// Whether `point` (in the object's parent space) hits the object; `tolerance` in parent units.
    static func hits(_ o: VObject, _ point: CGPoint, tolerance: CGFloat) -> Bool {
        guard o.visible else { return false }
        let inv = o.transform.inverted()
        let p = point.applying(inv)
        let tol = tolerance / max(o.transform.scale, 1e-6)
        switch o.shape {
        case .group(let children): return children.contains { hits($0, p, tolerance: tol) }
        case .text, .image: return o.localBounds.insetBy(dx: -tol, dy: -tol).contains(p)
        default:
            guard let path = o.localPath else { return false }
            if o.fill != nil, o.kind != .line, path.contains(p, using: o.evenOdd ? .evenOdd : .winding) { return true }
            let width = max(o.stroke != nil ? o.strokeWidth : 0, 0) + 2 * tol
            return path.copy(strokingWithWidth: width, lineCap: .round, lineJoin: .round, miterLimit: 4).contains(p)
        }
    }

    /// Renders the artboard into a bitmap.
    static func raster(_ doc: VDocument, scale: CGFloat, transparent: Bool) -> CGImage? {
        let w = Int((doc.artboard.width * scale).rounded()), h = Int((doc.artboard.height * scale).rounded())
        guard w > 0, h > 0, w <= 30_000, h <= 30_000, w * h <= 400_000_000,
              let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        if !transparent { ctx.setFillColor(.white); ctx.fill(CGRect(x: 0, y: 0, width: w, height: h)) }
        ctx.translateBy(x: 0, y: CGFloat(h))
        ctx.scaleBy(x: scale, y: -scale)
        ctx.translateBy(x: -doc.artboard.minX, y: -doc.artboard.minY)
        ctx.interpolationQuality = .high
        draw(doc, in: ctx)
        return ctx.makeImage()
    }

    /// A one-page vector PDF of the artboard.
    static func pdfData(_ doc: VDocument) -> Data? {
        let out = NSMutableData()
        var box = CGRect(origin: .zero, size: doc.artboard.size)
        guard let consumer = CGDataConsumer(data: out), let ctx = CGContext(consumer: consumer, mediaBox: &box, nil) else { return nil }
        ctx.beginPDFPage(nil)
        ctx.translateBy(x: 0, y: box.height)
        ctx.scaleBy(x: 1, y: -1)
        ctx.translateBy(x: -doc.artboard.minX, y: -doc.artboard.minY)
        draw(doc, in: ctx)
        ctx.endPDFPage()
        ctx.closePDF()
        return out as Data
    }
}
