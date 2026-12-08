import AppKit
import Shared

// Raster painting model ("New Drawing"): a stack of premultiplied sRGB RGBA layers over a document background.
// Every layer context has a flipped CTM, so all drawing uses top-down pixel coordinates (y down), and the bitmap's
// first memory row is the top row: pixel (x, y) lives at byte offset (y * width + x) * 4.

enum PaintBlend: String, CaseIterable {
    case normal, multiply, screen

    var cg: CGBlendMode {
        switch self {
        case .normal: return .normal
        case .multiply: return .multiply
        case .screen: return .screen
        }
    }

    var title: String {
        switch self {
        case .normal: return L("Normal")
        case .multiply: return L("Multiply")
        case .screen: return L("Screen")
        }
    }

    /// OpenRaster `composite-op` value.
    var oraOperation: String {
        switch self {
        case .normal: return "svg:src-over"
        case .multiply: return "svg:multiply"
        case .screen: return "svg:screen"
        }
    }

    init(oraOperation: String?) {
        switch oraOperation {
        case "svg:multiply": self = .multiply
        case "svg:screen": self = .screen
        default: self = .normal
        }
    }
}

enum PaintBackground: Equatable {
    case white, transparent, color(NSColor)

    /// Equal when stored alike (colours compared as 8-bit sRGB).
    static func == (a: PaintBackground, b: PaintBackground) -> Bool { a.token == b.token }

    var cgColor: CGColor? {
        switch self {
        case .white: return CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1)
        case .transparent: return nil
        case .color(let c): return (c.usingColorSpace(.sRGB) ?? c).cgColor
        }
    }

    /// Stored form in OpenRaster files and defaults: "white", "transparent" or "#RRGGBB".
    var token: String {
        switch self {
        case .white: return "white"
        case .transparent: return "transparent"
        case .color(let c): return "#" + PaintColor.hex(c)
        }
    }

    init?(token: String) {
        switch token {
        case "white": self = .white
        case "transparent": self = .transparent
        default:
            guard token.hasPrefix("#"), token.count == 7, let c = PaintColor.color(hex: String(token.dropFirst())) else { return nil }
            self = .color(c)
        }
    }
}

enum PaintColor {
    static let space = CGColorSpace(name: CGColorSpace.sRGB)!
    static let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue

    static func hex(_ color: NSColor) -> String {
        let c = color.usingColorSpace(.sRGB) ?? .black
        func v(_ x: CGFloat) -> Int { Int((min(1, max(0, x)) * 255).rounded()) }
        return String(format: "%02X%02X%02X", v(c.redComponent), v(c.greenComponent), v(c.blueComponent))
    }

    static func color(hex: String) -> NSColor? {
        guard hex.count == 6, let v = Int(hex, radix: 16) else { return nil }
        return NSColor(srgbRed: CGFloat(v >> 16 & 0xFF) / 255, green: CGFloat(v >> 8 & 0xFF) / 255, blue: CGFloat(v & 0xFF) / 255, alpha: 1)
    }

    /// Straight (non-premultiplied) sRGB components 0…1.
    static func components(_ color: NSColor) -> (r: CGFloat, g: CGFloat, b: CGFloat, a: CGFloat) {
        let c = color.usingColorSpace(.sRGB) ?? .black
        return (c.redComponent, c.greenComponent, c.blueComponent, c.alphaComponent)
    }

    static func cg(_ color: NSColor, alpha: CGFloat = 1) -> CGColor {
        let c = components(color)
        return CGColor(colorSpace: space, components: [c.r, c.g, c.b, c.a * alpha])!
    }

    /// A transparent bitmap context with the flipped (top-down) CTM used throughout painting.
    static func context(_ width: Int, _ height: Int) -> CGContext? {
        guard width > 0, height > 0, width <= 16_384, height <= 16_384 else { return nil }
        guard let ctx = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                                  space: space, bitmapInfo: bitmapInfo) else { return nil }
        ctx.translateBy(x: 0, y: CGFloat(height))
        ctx.scaleBy(x: 1, y: -1)
        ctx.interpolationQuality = .high
        return ctx
    }

    /// Draws `image` upright into `rect` of a top-down context.
    static func draw(_ image: CGImage, in rect: CGRect, of ctx: CGContext) {
        ctx.saveGState()
        ctx.translateBy(x: 0, y: rect.minY + rect.maxY)
        ctx.scaleBy(x: 1, y: -1)
        ctx.draw(image, in: rect)
        ctx.restoreGState()
    }
}

final class PaintLayer {
    let id = UUID()
    var name: String
    var visible = true
    var locked = false
    var opacity: CGFloat = 1
    var blend: PaintBlend = .normal
    fileprivate(set) var context: CGContext

    var width: Int { context.width }
    var height: Int { context.height }
    var byteCount: Int { width * height * 4 }
    var bytes: UnsafeMutablePointer<UInt8> { context.data!.assumingMemoryBound(to: UInt8.self) }

    init?(name: String, width: Int, height: Int) {
        guard let ctx = PaintColor.context(width, height) else { return nil }
        self.name = name
        context = ctx
    }

    func image() -> CGImage? { context.makeImage() }

    func snapshot() -> Data { Data(bytes: bytes, count: byteCount) }

    func restore(_ data: Data) {
        guard data.count == byteCount else { return }
        data.withUnsafeBytes { bytes.update(from: $0.bindMemory(to: UInt8.self).baseAddress!, count: byteCount) }
    }

    /// Bytes of an integral rectangle (clipped to the layer), row by row.
    func region(_ rect: CGRect) -> Data {
        let r = PaintLayer.clip(rect, width, height)
        guard !r.isEmpty else { return Data() }
        var out = Data(count: Int(r.width) * Int(r.height) * 4)
        let x0 = Int(r.minX), y0 = Int(r.minY), w = Int(r.width)
        out.withUnsafeMutableBytes { raw in
            let dst = raw.bindMemory(to: UInt8.self).baseAddress!
            for row in 0..<Int(r.height) {
                (dst + row * w * 4).update(from: bytes + ((y0 + row) * width + x0) * 4, count: w * 4)
            }
        }
        return out
    }

    func writeRegion(_ rect: CGRect, _ data: Data) {
        let r = PaintLayer.clip(rect, width, height)
        let x0 = Int(r.minX), y0 = Int(r.minY), w = Int(r.width)
        guard !r.isEmpty, data.count == w * Int(r.height) * 4 else { return }
        data.withUnsafeBytes { raw in
            let src = raw.bindMemory(to: UInt8.self).baseAddress!
            for row in 0..<Int(r.height) {
                (bytes + ((y0 + row) * width + x0) * 4).update(from: src + row * w * 4, count: w * 4)
            }
        }
    }

    /// Region bytes of a full-layer snapshot.
    static func region(of snapshot: Data, width: Int, height: Int, rect: CGRect) -> Data {
        let r = clip(rect, width, height)
        guard !r.isEmpty, snapshot.count == width * height * 4 else { return Data() }
        var out = Data(count: Int(r.width) * Int(r.height) * 4)
        let x0 = Int(r.minX), y0 = Int(r.minY), w = Int(r.width)
        snapshot.withUnsafeBytes { s in
            let src = s.bindMemory(to: UInt8.self).baseAddress!
            out.withUnsafeMutableBytes { raw in
                let dst = raw.bindMemory(to: UInt8.self).baseAddress!
                for row in 0..<Int(r.height) { (dst + row * w * 4).update(from: src + ((y0 + row) * width + x0) * 4, count: w * 4) }
            }
        }
        return out
    }

    static func clip(_ rect: CGRect, _ width: Int, _ height: Int) -> CGRect {
        guard !rect.isNull, !rect.isInfinite else { return .null }
        let r = rect.integral.intersection(CGRect(x: 0, y: 0, width: width, height: height))
        return r.isNull || r.isEmpty ? .zero : r
    }

    func clear() { context.clear(CGRect(x: 0, y: 0, width: width, height: height)) }

    func copy(named newName: String) -> PaintLayer? {
        guard let layer = PaintLayer(name: newName, width: width, height: height) else { return nil }
        layer.restore(snapshot())
        layer.opacity = opacity; layer.blend = blend; layer.visible = visible
        return layer
    }

    /// Straight RGBA of one pixel.
    func pixel(_ x: Int, _ y: Int) -> [UInt8] {
        guard x >= 0, y >= 0, x < width, y < height else { return [0, 0, 0, 0] }
        let p = bytes + (y * width + x) * 4
        return [p[0], p[1], p[2], p[3]]
    }

    /// Small preview for the layers list.
    func thumbnail(side: CGFloat) -> NSImage {
        let scale = side / CGFloat(max(width, height))
        let size = NSSize(width: max(1, CGFloat(width) * scale), height: max(1, CGFloat(height) * scale))
        let image = image()
        return NSImage(size: size, flipped: false) { r in
            guard let ctx = NSGraphicsContext.current?.cgContext else { return false }
            let square: CGFloat = 4
            ctx.setFillColor(NSColor.white.cgColor); ctx.fill(r)
            ctx.setFillColor(NSColor(white: 0.82, alpha: 1).cgColor)
            var y: CGFloat = 0, row = 0
            while y < r.height {
                var x: CGFloat = (row % 2 == 0) ? 0 : square
                while x < r.width { ctx.fill(CGRect(x: x, y: y, width: square, height: square)); x += square * 2 }
                y += square; row += 1
            }
            ctx.interpolationQuality = .medium
            if let image { ctx.draw(image, in: r) }
            return true
        }
    }
}

/// Layers, background and the undoable operations on them. Not tied to a window (selftests use it directly).
final class PaintDocument {
    private(set) var width: Int
    private(set) var height: Int
    /// Bottom layer first.
    var layers: [PaintLayer] = []
    var background: PaintBackground = .white
    var activeIndex = 0
    var undoManager: UndoManager?
    /// Called after any change, including undo/redo: the changed rectangle (nil = everything, structure too).
    var onChange: ((CGRect?) -> Void)?

    var active: PaintLayer? { layers.indices.contains(activeIndex) ? layers[activeIndex] : nil }
    var bounds: CGRect { CGRect(x: 0, y: 0, width: width, height: height) }

    static let maxSide = 8192

    static func validSize(_ w: Int, _ h: Int) -> Bool {
        w >= 1 && h >= 1 && w <= maxSide && h <= maxSide && w * h <= 64_000_000
    }

    init?(width: Int, height: Int, background: PaintBackground = .white, firstLayer: Bool = true) {
        guard Self.validSize(width, height) else { return nil }
        self.width = width
        self.height = height
        self.background = background
        if firstLayer {
            guard let layer = PaintLayer(name: L("Layer %d", 1), width: width, height: height) else { return nil }
            layers = [layer]
        }
    }

    // MARK: Compositing

    /// Composites the region `rect` (all if nil) into `ctx` (a top-down context of the document's size).
    /// `replacing` substitutes the image drawn for one layer (stroke preview).
    func composite(into ctx: CGContext, rect: CGRect? = nil, replacing: (layer: PaintLayer, image: CGImage)? = nil) {
        let area = rect.map { PaintLayer.clip($0, width, height) } ?? bounds
        guard !area.isEmpty else { return }
        ctx.saveGState()
        ctx.clip(to: area)
        ctx.clear(area)
        if let bg = background.cgColor { ctx.setFillColor(bg); ctx.fill(area) }
        for layer in layers where layer.visible && layer.opacity > 0 {
            guard let image = (replacing?.layer === layer ? replacing?.image : nil) ?? layer.image() else { continue }
            ctx.saveGState()
            ctx.setAlpha(layer.opacity)
            ctx.setBlendMode(layer.blend.cg)
            PaintColor.draw(image, in: bounds, of: ctx)
            ctx.restoreGState()
        }
        ctx.restoreGState()
    }

    func flattened(over fill: CGColor? = nil) -> CGImage? {
        guard let ctx = PaintColor.context(width, height) else { return nil }
        composite(into: ctx)
        if let fill, let image = ctx.makeImage() {
            ctx.clear(bounds)
            ctx.setFillColor(fill); ctx.fill(bounds)
            PaintColor.draw(image, in: bounds, of: ctx)
        }
        return ctx.makeImage()
    }

    /// Composited colour at a pixel (straight alpha), as the eyedropper sees it.
    static func color(in ctx: CGContext, x: Int, y: Int) -> NSColor? {
        guard x >= 0, y >= 0, x < ctx.width, y < ctx.height, let data = ctx.data else { return nil }
        let p = data.assumingMemoryBound(to: UInt8.self) + (y * ctx.width + x) * 4
        let a = CGFloat(p[3]) / 255
        guard a > 0 else { return nil }
        return NSColor(srgbRed: min(1, CGFloat(p[0]) / 255 / a), green: min(1, CGFloat(p[1]) / 255 / a), blue: min(1, CGFloat(p[2]) / 255 / a), alpha: a)
    }

    func color(atX x: Int, y: Int) -> NSColor? {
        guard let ctx = PaintColor.context(width, height) else { return nil }
        composite(into: ctx, rect: CGRect(x: x, y: y, width: 1, height: 1))
        return Self.color(in: ctx, x: x, y: y)
    }

    // MARK: Undo

    /// Registers undo for pixels of `layer` changed inside `rect`; `before` is the full-layer snapshot taken first.
    func commitPixels(_ layer: PaintLayer, before: Data, rect: CGRect, name: String) {
        let r = PaintLayer.clip(rect, layer.width, layer.height)
        guard !r.isEmpty else { return }
        registerRegionUndo(layer, rect: r, data: PaintLayer.region(of: before, width: layer.width, height: layer.height, rect: r), name: name)
        onChange?(r)
    }

    private func registerRegionUndo(_ layer: PaintLayer, rect: CGRect, data: Data, name: String) {
        guard let undoManager else { return }
        undoManager.registerUndo(withTarget: self) { doc in
            // A later canvas resize replaced the layer's bitmap; it is undone first (LIFO), so sizes match here.
            let current = layer.region(rect)
            layer.writeRegion(rect, data)
            doc.registerRegionUndo(layer, rect: rect, data: current, name: name)
            doc.onChange?(rect)
        }
        undoManager.setActionName(name)
    }

    struct State {
        var width: Int, height: Int
        var layers: [PaintLayer]
        var contexts: [CGContext]
        var props: [(name: String, visible: Bool, locked: Bool, opacity: CGFloat, blend: PaintBlend)]
        var background: PaintBackground
        var activeIndex: Int
    }

    func state() -> State {
        State(width: width, height: height, layers: layers, contexts: layers.map(\.context),
              props: layers.map { ($0.name, $0.visible, $0.locked, $0.opacity, $0.blend) }, background: background, activeIndex: activeIndex)
    }

    func apply(_ s: State) {
        width = s.width; height = s.height
        layers = s.layers
        for (i, layer) in layers.enumerated() {
            layer.context = s.contexts[i]
            (layer.name, layer.visible, layer.locked, layer.opacity, layer.blend) = s.props[i]
        }
        background = s.background
        activeIndex = min(max(0, s.activeIndex), max(0, layers.count - 1))
    }

    /// Runs a structural or property change as one undoable step.
    func change(_ name: String, _ body: () -> Void) {
        let before = state()
        body()
        registerStateUndo(before, name: name)
        onChange?(nil)
    }

    private func registerStateUndo(_ s: State, name: String) {
        guard let undoManager else { return }
        undoManager.registerUndo(withTarget: self) { doc in
            let current = doc.state()
            doc.apply(s)
            doc.registerStateUndo(current, name: name)
            doc.onChange?(nil)
        }
        undoManager.setActionName(name)
    }

    // MARK: Layer operations

    func nextLayerName() -> String {
        var n = layers.count + 1
        while layers.contains(where: { $0.name == L("Layer %d", n) }) { n += 1 }
        return L("Layer %d", n)
    }

    @discardableResult
    func addLayer(image: CGImage? = nil, name: String? = nil) -> PaintLayer? {
        guard let layer = PaintLayer(name: name ?? nextLayerName(), width: width, height: height) else { return nil }
        if let image {
            // Centred, at its pixel size.
            let r = CGRect(x: ((width - image.width) / 2), y: ((height - image.height) / 2), width: image.width, height: image.height)
            PaintColor.draw(image, in: r, of: layer.context)
        }
        change(image == nil ? L("Add Layer") : L("Paste")) {
            let at = min(layers.count, activeIndex + 1)
            layers.insert(layer, at: at)
            activeIndex = at
        }
        return layer
    }

    func deleteLayer(at index: Int) {
        guard layers.count > 1, layers.indices.contains(index) else { return }
        change(L("Delete Layer")) {
            layers.remove(at: index)
            activeIndex = min(index, layers.count - 1)
            if index < activeIndex { activeIndex -= 1 }
        }
    }

    func duplicateLayer(at index: Int) {
        guard layers.indices.contains(index), let copy = layers[index].copy(named: L("%@ copy", layers[index].name)) else { return }
        change(L("Duplicate Layer")) {
            layers.insert(copy, at: index + 1)
            activeIndex = index + 1
        }
    }

    func moveLayer(from: Int, to: Int) {
        guard layers.indices.contains(from), to >= 0, to < layers.count, from != to else { return }
        change(L("Move Layer")) {
            let layer = layers.remove(at: from)
            layers.insert(layer, at: to)
            activeIndex = to
        }
    }

    /// Resizes the canvas, keeping pixels at the anchor (0, 0.5 or 1 horizontally/vertically; 0 = left/top).
    @discardableResult
    func resizeCanvas(width w: Int, height h: Int, anchor: CGPoint) -> Bool {
        guard Self.validSize(w, h), w != width || h != height else { return false }
        let dx = (CGFloat(w - width) * anchor.x).rounded(.down), dy = (CGFloat(h - height) * anchor.y).rounded(.down)
        var contexts: [CGContext] = []
        for layer in layers {
            guard let ctx = PaintColor.context(w, h) else { return false }
            if let image = layer.image() { PaintColor.draw(image, in: CGRect(x: dx, y: dy, width: CGFloat(width), height: CGFloat(height)), of: ctx) }
            contexts.append(ctx)
        }
        change(L("Canvas Size")) {
            width = w; height = h
            for (layer, ctx) in zip(layers, contexts) { layer.context = ctx }
        }
        return true
    }

    /// Replaces the whole document (used when opening a file); not undoable.
    func load(width w: Int, height h: Int, layers newLayers: [PaintLayer], background bg: PaintBackground) {
        width = w; height = h; layers = newLayers; background = bg
        activeIndex = max(0, newLayers.count - 1)
        onChange?(nil)
    }
}
