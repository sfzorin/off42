import AppKit
import Shared

enum VectorTool: Int, CaseIterable {
    case select = 1, direct, rect, ellipse, line, pen, text, eyedropper, artboard

    var title: String {
        switch self {
        case .select: return L("Select")
        case .direct: return L("Direct Selection")
        case .rect: return L("Rectangle")
        case .ellipse: return L("Ellipse")
        case .line: return L("Line")
        case .pen: return L("Pen")
        case .text: return L("Text")
        case .eyedropper: return L("Eyedropper")
        case .artboard: return L("Artboard")
        }
    }

    var symbol: String {
        switch self {
        case .select: return "pointer"
        case .direct: return "target"
        case .rect: return "square"
        case .ellipse: return "ellipse"
        case .line: return "line"
        case .pen: return "pen"
        case .text: return "text"
        case .eyedropper: return "eyedropper"
        case .artboard: return "frame"
        }
    }

    /// Single-key shortcut (Illustrator conventions).
    var key: String {
        switch self {
        case .select: return "v"
        case .direct: return "a"
        case .rect: return "m"
        case .ellipse: return "l"
        case .line: return "\\"
        case .pen: return "p"
        case .text: return "t"
        case .eyedropper: return "i"
        case .artboard: return "o"
        }
    }

    var identifierName: String {
        switch self {
        case .select: return "select"
        case .direct: return "direct"
        case .rect: return "rectangle"
        case .ellipse: return "ellipse"
        case .line: return "line"
        case .pen: return "pen"
        case .text: return "text"
        case .eyedropper: return "eyedropper"
        case .artboard: return "artboard"
        }
    }
}

struct NodeRef: Hashable { var sub: Int; var index: Int }

/// The drawing surface: renders the document with Core Graphics at the scroll view's magnification (always sharp)
/// and turns mouse input into model edits through its controller. The view's coordinates are document coordinates.
final class VectorCanvasView: NSView, NSTextFieldDelegate {
    weak var controller: VectorWindowController?
    var tool = VectorTool.select { didSet { if tool != oldValue { finishPen(); endTextEditing(commit: true); window?.invalidateCursorRects(for: self) } ; needsDisplay = true } }
    var magnification: () -> CGFloat = { 1 }

    private enum Drag {
        case move(start: CGPoint, before: VDocument, paths: [[Int]])
        case resize(handle: Int, box: CGRect, before: VDocument, paths: [[Int]])
        case marquee(start: CGPoint, current: CGPoint, base: Set<UUID>)
        case nodes(start: CGPoint, before: VDocument, id: UUID, refs: Set<NodeRef>)
        case handle(before: VDocument, id: UUID, ref: NodeRef, isIn: Bool)
        case create(start: CGPoint, current: CGPoint)
        case pen(before: VDocument, base: VDocument, id: UUID, ref: NodeRef)
    }

    private var drag: Drag?
    private(set) var penObject: UUID?
    private var penHover: CGPoint?
    private var textField: NSTextField?
    private var editingText: UUID?
    private var editingOrigin = CGPoint.zero

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        identifier = NSUserInterfaceItemIdentifier("IMG42.vector.canvas")
        setAccessibilityElement(true)
        setAccessibilityRole(.layoutArea)
        setAccessibilityLabel(L("Vector canvas"))
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    private var doc: VDocument { controller?.doc ?? VDocument.blank() }
    private var scale: CGFloat { max(magnification(), 0.0001) }

    // MARK: - Drawing

    static let checkerLight = NSColor(name: "IMG42.vector.checkerLight") { $0.isDark ? NSColor(white: 0.30, alpha: 1) : .white }
    static let checkerDark = NSColor(name: "IMG42.vector.checkerDark") { $0.isDark ? NSColor(white: 0.22, alpha: 1) : NSColor(white: 0.87, alpha: 1) }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let doc = self.doc
        Theme42.desk.setFill()
        dirtyRect.fill()

        // Checkerboard behind the transparent artboard.
        let ab = doc.artboard
        let area = ab.intersection(dirtyRect)
        if !area.isNull {
            Self.checkerLight.setFill()
            area.fill()
            let s = 8 / scale
            var rects: [CGRect] = []
            let i0 = Int(floor((area.minX - ab.minX) / s)), i1 = Int(ceil((area.maxX - ab.minX) / s))
            let j0 = Int(floor((area.minY - ab.minY) / s)), j1 = Int(ceil((area.maxY - ab.minY) / s))
            if (i1 - i0) * (j1 - j0) < 400_000 {
                for j in j0..<j1 { for i in i0..<i1 where (i + j) % 2 == 1 {
                    rects.append(CGRect(x: ab.minX + CGFloat(i) * s, y: ab.minY + CGFloat(j) * s, width: s, height: s).intersection(ab))
                } }
                ctx.setFillColor(Self.checkerDark.cgColor)
                ctx.fill(rects)
            }
        }

        ctx.saveGState()
        VRender.draw(doc, in: ctx)
        ctx.restoreGState()

        // Artboard outline.
        ctx.setStrokeColor(NSColor.secondaryLabelColor.cgColor)
        ctx.setLineWidth(1 / scale)
        ctx.stroke(ab)

        drawOverlay(ctx, doc)
    }

    private func drawOverlay(_ ctx: CGContext, _ doc: VDocument) {
        guard let controller else { return }
        let accent = NSColor.controlAccentColor.cgColor
        ctx.setLineWidth(1 / scale)
        ctx.setStrokeColor(accent)
        let paths = controller.selectedPaths
        if tool == .direct || tool == .pen {
            for p in paths { drawNodes(ctx, doc, p) }
        } else if !paths.isEmpty {
            for p in paths {
                let b = doc.worldBounds(at: p)
                if !b.isNull { ctx.stroke(b) }
            }
            let box = selectionBox(doc, paths)
            if !box.isNull, tool == .select {
                ctx.stroke(box)
                for h in handlePoints(box) { drawHandle(ctx, h, square: true) }
            }
        }
        switch drag {
        case .marquee(let a, let b, _):
            let r = CGRect(x: min(a.x, b.x), y: min(a.y, b.y), width: abs(a.x - b.x), height: abs(a.y - b.y))
            ctx.setFillColor(NSColor.controlAccentColor.withAlphaComponent(0.1).cgColor)
            ctx.fill(r)
            ctx.stroke(r)
        case .create(let a, let b):
            let b = constrained(a, b, line: tool == .line)
            ctx.setLineDash(phase: 0, lengths: [4 / scale, 3 / scale])
            switch tool {
            case .ellipse: ctx.strokeEllipse(in: rect(a, b))
            case .line: ctx.strokeLineSegments(between: [a, b])
            default: ctx.stroke(rect(a, b))
            }
            ctx.setLineDash(phase: 0, lengths: [])
        default: break
        }
        // Rubber band from the last pen node to the pointer.
        if tool == .pen, let id = penObject, let hover = penHover, drag == nil, let path = doc.path(of: id), let o = doc.object(at: path),
           case .path(let subs) = o.shape, let last = subs.last?.nodes.last {
            let w = doc.worldTransform(at: path)
            ctx.setStrokeColor(accent)
            ctx.move(to: last.point.applying(w))
            ctx.addCurve(to: hover, control1: last.outHandle.applying(w), control2: hover)
            ctx.strokePath()
        }
    }

    private func drawNodes(_ ctx: CGContext, _ doc: VDocument, _ path: [Int]) {
        guard let o = doc.object(at: path) else { return }
        let w = doc.worldTransform(at: path)
        if o.isGroup {
            for i in o.children.indices { drawNodes(ctx, doc, path + [i]) }
            return
        }
        guard let subs = o.subpaths else {
            let b = doc.worldBounds(at: path)
            if !b.isNull { ctx.stroke(b) }
            return
        }
        ctx.setStrokeColor(NSColor.controlAccentColor.cgColor)
        ctx.addPath(VGeometry.cgPath(subs).copy(using: [w]) ?? VGeometry.cgPath(subs))
        ctx.strokePath()
        let selected = controller?.nodeSelection ?? []
        let single = controller?.selection.count == 1
        for (si, s) in subs.enumerated() {
            for (ni, n) in s.nodes.enumerated() {
                let isSelected = single && selected.contains(NodeRef(sub: si, index: ni))
                if isSelected {
                    for h in [n.inHandle, n.outHandle] where !h.near(n.point) {
                        ctx.setStrokeColor(NSColor.controlAccentColor.cgColor)
                        ctx.strokeLineSegments(between: [n.point.applying(w), h.applying(w)])
                        drawHandle(ctx, h.applying(w), square: false)
                    }
                }
                drawHandle(ctx, n.point.applying(w), square: true, filled: isSelected)
            }
        }
    }

    private func drawHandle(_ ctx: CGContext, _ p: CGPoint, square: Bool, filled: Bool = false) {
        let s = (square ? 7 : 6) / scale
        let r = CGRect(x: p.x - s / 2, y: p.y - s / 2, width: s, height: s)
        ctx.setFillColor(filled ? NSColor.controlAccentColor.cgColor : NSColor.white.cgColor)
        ctx.setStrokeColor(NSColor.controlAccentColor.cgColor)
        if square { ctx.fill(r); ctx.stroke(r) } else { ctx.fillEllipse(in: r); ctx.strokeEllipse(in: r) }
    }

    func selectionBox(_ doc: VDocument, _ paths: [[Int]]) -> CGRect {
        paths.reduce(CGRect.null) { $0.union(doc.worldBounds(at: $1)) }
    }

    /// TL, T, TR, R, BR, B, BL, L.
    func handlePoints(_ r: CGRect) -> [CGPoint] {
        [CGPoint(x: r.minX, y: r.minY), CGPoint(x: r.midX, y: r.minY), CGPoint(x: r.maxX, y: r.minY), CGPoint(x: r.maxX, y: r.midY),
         CGPoint(x: r.maxX, y: r.maxY), CGPoint(x: r.midX, y: r.maxY), CGPoint(x: r.minX, y: r.maxY), CGPoint(x: r.minX, y: r.midY)]
    }

    private func rect(_ a: CGPoint, _ b: CGPoint) -> CGRect {
        CGRect(x: min(a.x, b.x), y: min(a.y, b.y), width: abs(a.x - b.x), height: abs(a.y - b.y))
    }

    private var shiftDown = false

    /// With ⇧: squares/circles, or lines at multiples of 45°.
    private func constrained(_ a: CGPoint, _ b: CGPoint, line: Bool) -> CGPoint {
        guard shiftDown else { return b }
        let d = b - a
        if line {
            let angle = (atan2(d.y, d.x) / (.pi / 4)).rounded() * (.pi / 4)
            let len = d.length
            return a + CGPoint(x: cos(angle) * len, y: sin(angle) * len)
        }
        let s = max(abs(d.x), abs(d.y))
        return a + CGPoint(x: d.x < 0 ? -s : s, y: d.y < 0 ? -s : s)
    }

    // MARK: - Hit testing

    /// The topmost editable object under `p`: a direct child of a layer, or the deepest leaf when `deep`.
    func hitTest(_ p: CGPoint, deep: Bool) -> [Int]? {
        let doc = self.doc
        let tol = 4 / scale
        for li in doc.layers.indices.reversed() {
            let layer = doc.layers[li]
            guard layer.visible, !layer.locked else { continue }
            let lt = doc.worldTransform(at: [li])
            let local = p.applying(lt.inverted())
            let ltol = tol / max(lt.scale, 1e-6)
            for ci in layer.children.indices.reversed() {
                let c = layer.children[ci]
                guard c.visible, !c.locked, VRender.hits(c, local, tolerance: ltol) else { continue }
                if deep { return deepest(doc, [li, ci], p) ?? [li, ci] }
                return [li, ci]
            }
        }
        return nil
    }

    private func deepest(_ doc: VDocument, _ path: [Int], _ p: CGPoint) -> [Int]? {
        guard let o = doc.object(at: path) else { return nil }
        guard o.isGroup else { return path }
        let w = doc.worldTransform(at: path)
        let local = p.applying(w.inverted())
        let tol = 4 / scale / max(w.scale, 1e-6)
        for ci in o.children.indices.reversed() {
            let c = o.children[ci]
            guard c.visible, !c.locked, VRender.hits(c, local, tolerance: tol) else { continue }
            return deepest(doc, path + [ci], p)
        }
        return nil
    }

    private func handleHit(_ p: CGPoint, box: CGRect) -> Int? {
        let tol = 6 / scale
        return handlePoints(box).firstIndex { $0.distance(to: p) <= tol }
    }

    /// Node or handle of the single selected path near `p`.
    private func nodeHit(_ p: CGPoint) -> (id: UUID, ref: NodeRef, handle: Bool?)? {
        guard let controller, controller.selection.count == 1, let id = controller.selection.first, let path = doc.path(of: id),
              let o = doc.object(at: path), let subs = o.subpaths else { return nil }
        let w = doc.worldTransform(at: path)
        let tol = 6 / scale
        for ref in controller.nodeSelection {
            guard subs.indices.contains(ref.sub), subs[ref.sub].nodes.indices.contains(ref.index) else { continue }
            let n = subs[ref.sub].nodes[ref.index]
            if !n.inHandle.near(n.point), n.inHandle.applying(w).distance(to: p) <= tol { return (id, ref, true) }
            if !n.outHandle.near(n.point), n.outHandle.applying(w).distance(to: p) <= tol { return (id, ref, false) }
        }
        for (si, s) in subs.enumerated() {
            for (ni, n) in s.nodes.enumerated() where n.point.applying(w).distance(to: p) <= tol { return (id, NodeRef(sub: si, index: ni), nil) }
        }
        return nil
    }

    // MARK: - Mouse

    private func point(_ event: NSEvent) -> CGPoint { convert(event.locationInWindow, from: nil) }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        begin(at: point(event), shift: event.modifierFlags.contains(.shift), option: event.modifierFlags.contains(.option), clickCount: event.clickCount)
    }

    override func mouseDragged(with event: NSEvent) {
        dragged(to: point(event), shift: event.modifierFlags.contains(.shift), option: event.modifierFlags.contains(.option))
    }

    override func mouseUp(with event: NSEvent) { ended(at: point(event)) }

    override func mouseMoved(with event: NSEvent) {
        if tool == .pen, penObject != nil { penHover = point(event); needsDisplay = true }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .activeInKeyWindow, .inVisibleRect, .cursorUpdate], owner: self))
    }

    override func cursorUpdate(with event: NSEvent) { cursor.set() }

    private var cursor: NSCursor {
        switch tool {
        case .select, .direct: return .arrow
        case .text: return .iBeam
        default: return .crosshair
        }
    }

    override func resetCursorRects() { addCursorRect(visibleRect, cursor: cursor) }

    /// Mouse-down in document coordinates (also driven by the self-test).
    func begin(at p: CGPoint, shift: Bool = false, option: Bool = false, clickCount: Int = 1) {
        guard let controller else { return }
        shiftDown = shift
        let doc = self.doc
        switch tool {
        case .select:
            if clickCount == 2, let hit = hitTest(p, deep: true), case .text = doc.object(at: hit)?.shape {
                beginTextEditing(existing: hit); return
            }
            let paths = controller.selectedPaths
            let box = selectionBox(doc, paths)
            if !box.isNull, let h = handleHit(p, box: box) {
                drag = .resize(handle: h, box: box, before: doc, paths: paths); return
            }
            if let hit = hitTest(p, deep: false), let id = doc.object(at: hit)?.id {
                if shift {
                    if controller.selection.contains(id) { controller.selection.remove(id) } else { controller.selection.insert(id) }
                } else if !controller.selection.contains(id) {
                    controller.select([id])
                }
                drag = .move(start: p, before: doc, paths: controller.selectedPaths)
            } else {
                if !shift { controller.select([]) }
                drag = .marquee(start: p, current: p, base: controller.selection)
            }
        case .direct:
            if let hit = nodeHit(p) {
                if let isIn = hit.handle {
                    drag = .handle(before: doc, id: hit.id, ref: hit.ref, isIn: isIn)
                } else {
                    if shift {
                        if controller.nodeSelection.contains(hit.ref) { controller.nodeSelection.remove(hit.ref) } else { controller.nodeSelection.insert(hit.ref) }
                    } else if !controller.nodeSelection.contains(hit.ref) { controller.nodeSelection = [hit.ref] }
                    drag = .nodes(start: p, before: doc, id: hit.id, refs: controller.nodeSelection)
                }
            } else if let hit = hitTest(p, deep: true), let id = doc.object(at: hit)?.id {
                if clickCount == 2, case .text = doc.object(at: hit)?.shape { beginTextEditing(existing: hit); return }
                if !controller.selection.contains(id) || controller.selection.count != 1 { controller.select([id]) }
                controller.nodeSelection = []
                drag = .move(start: p, before: doc, paths: controller.selectedPaths)
            } else {
                controller.select([])
                drag = .marquee(start: p, current: p, base: [])
            }
        case .rect, .ellipse, .line, .artboard:
            drag = .create(start: p, current: p)
        case .pen:
            penDown(at: p)
        case .text:
            if let hit = hitTest(p, deep: true), case .text = doc.object(at: hit)?.shape { beginTextEditing(existing: hit) }
            else { beginTextEditing(at: p) }
        case .eyedropper:
            if let hit = hitTest(p, deep: true), let o = doc.object(at: hit) { controller.pickStyle(from: o) }
        }
        needsDisplay = true
    }

    func dragged(to p: CGPoint, shift: Bool = false, option: Bool = false) {
        guard let controller, let drag else { return }
        shiftDown = shift
        switch drag {
        case .move(let start, let before, let paths):
            var d = p - start
            if shift { if abs(d.x) > abs(d.y) { d.y = 0 } else { d.x = 0 } }
            var doc = before
            for path in paths where doc.isEditable(at: path) { doc.applyWorld(CGAffineTransform(translationX: d.x, y: d.y), at: path) }
            controller.setLive(doc)
        case .resize(let handle, let box, let before, let paths):
            let anchor = handlePoints(box)[(handle + 4) % 8]
            let grip = handlePoints(box)[handle]
            var sx: CGFloat = 1, sy: CGFloat = 1
            if abs(grip.x - anchor.x) > 1e-6 { sx = (p.x - anchor.x) / (grip.x - anchor.x) }
            if abs(grip.y - anchor.y) > 1e-6 { sy = (p.y - anchor.y) / (grip.y - anchor.y) }
            if handle % 2 == 1 { if handle == 1 || handle == 5 { sx = shift ? abs(sy) : 1 } else { sy = shift ? abs(sx) : 1 } }
            else if shift { let s = max(abs(sx), abs(sy)); sx = sx < 0 ? -s : s; sy = sy < 0 ? -s : s }
            if abs(sx) < 0.001 { sx = sx < 0 ? -0.001 : 0.001 }
            if abs(sy) < 0.001 { sy = sy < 0 ? -0.001 : 0.001 }
            let m = CGAffineTransform(translationX: -anchor.x, y: -anchor.y).concatenating(CGAffineTransform(scaleX: sx, y: sy))
                .concatenating(CGAffineTransform(translationX: anchor.x, y: anchor.y))
            var doc = before
            for path in paths where doc.isEditable(at: path) { doc.applyWorld(m, at: path) }
            controller.setLive(doc)
        case .marquee(let start, _, let base):
            self.drag = .marquee(start: start, current: p, base: base)
            let r = rect(start, p)
            let doc = self.doc
            var ids = base
            if tool == .direct {
                // Nodes of the selected path inside the band.
                if let id = controller.selection.first, controller.selection.count == 1, let path = doc.path(of: id), let subs = doc.object(at: path)?.subpaths {
                    let w = doc.worldTransform(at: path)
                    var refs = Set<NodeRef>()
                    for (si, s) in subs.enumerated() { for (ni, n) in s.nodes.enumerated() where r.contains(n.point.applying(w)) { refs.insert(NodeRef(sub: si, index: ni)) } }
                    controller.nodeSelection = refs
                }
            } else {
                for (li, layer) in doc.layers.enumerated() where layer.visible && !layer.locked {
                    for (ci, c) in layer.children.enumerated() where c.visible && !c.locked {
                        let b = doc.worldBounds(at: [li, ci])
                        if !b.isNull, r.intersects(b) { ids.insert(c.id) }
                    }
                }
                controller.selection = ids
            }
        case .nodes(let start, let before, let id, let refs):
            var doc = before
            guard let path = doc.path(of: id) else { return }
            var d = p - start
            if shift { if abs(d.x) > abs(d.y) { d.y = 0 } else { d.x = 0 } }
            let local = doc.worldTransform(at: path).inverted().applyLinear(d)
            doc.modify(at: path) { o in
                guard var subs = o.subpaths else { return }
                for r in refs where subs.indices.contains(r.sub) && subs[r.sub].nodes.indices.contains(r.index) { subs[r.sub].nodes[r.index].move(by: local) }
                o.shape = .path(subs)
            }
            controller.setLive(doc)
        case .handle(let before, let id, let ref, let isIn):
            var doc = before
            guard let path = doc.path(of: id) else { return }
            let local = p.applying(doc.worldTransform(at: path).inverted())
            doc.modify(at: path) { o in
                guard var subs = o.subpaths, subs.indices.contains(ref.sub), subs[ref.sub].nodes.indices.contains(ref.index) else { return }
                var n = subs[ref.sub].nodes[ref.index]
                if isIn { n.inHandle = local } else { n.outHandle = local }
                if n.smooth && !option {
                    let moved = (isIn ? n.inHandle : n.outHandle) - n.point
                    let other = isIn ? n.outHandle : n.inHandle
                    let len = (other - n.point).length
                    if moved.length > 1e-6, len > 1e-6 {
                        let mirrored = n.point - moved * (len / moved.length)
                        if isIn { n.outHandle = mirrored } else { n.inHandle = mirrored }
                    }
                } else if option { n.smooth = false }
                subs[ref.sub].nodes[ref.index] = n
                o.shape = .path(subs)
            }
            controller.setLive(doc)
        case .create(let start, _):
            self.drag = .create(start: start, current: p)
        case .pen(_, let base, let id, let ref):
            var doc = base
            guard let path = doc.path(of: id) else { return }
            let local = p.applying(doc.worldTransform(at: path).inverted())
            doc.modify(at: path) { o in
                guard case .path(var subs) = o.shape, subs.indices.contains(ref.sub), subs[ref.sub].nodes.indices.contains(ref.index) else { return }
                var n = subs[ref.sub].nodes[ref.index]
                n.outHandle = local
                n.inHandle = n.point * 2 - local
                n.smooth = true
                subs[ref.sub].nodes[ref.index] = n
                o.shape = .path(subs)
            }
            controller.setLive(doc)
        }
        needsDisplay = true
    }

    func ended(at p: CGPoint) {
        guard let controller, let current = drag else { return }
        drag = nil
        switch current {
        case .move(_, let before, _): controller.finishLive(before: before, name: L("Move"))
        case .resize(_, _, let before, _): controller.finishLive(before: before, name: L("Resize"))
        case .nodes(_, let before, _, _): controller.finishLive(before: before, name: L("Move Nodes"))
        case .handle(let before, _, _, _): controller.finishLive(before: before, name: L("Edit Curve"))
        case .pen(let before, _, _, _): controller.finishLive(before: before, name: L("Add Node"))
        case .marquee: break
        case .create(let start, _):
            let end = constrained(start, p, line: tool == .line)
            let r = rect(start, end)
            let minimum = 2 / scale
            if tool == .line {
                if start.distance(to: end) >= minimum { controller.addShape(.line, rect: r, from: start, to: end) }
            } else if r.width >= minimum, r.height >= minimum {
                if tool == .artboard { controller.setArtboard(r) }
                else { controller.addShape(tool == .ellipse ? .ellipse : .rect, rect: r, from: start, to: end) }
            }
        }
        needsDisplay = true
    }

    // MARK: - Pen

    private func penDown(at p: CGPoint) {
        guard let controller else { return }
        let before = doc
        if let id = penObject, let path = before.path(of: id), let o = before.object(at: path), case .path(var subs) = o.shape, !subs.isEmpty {
            let w = before.worldTransform(at: path)
            let k = subs.count - 1
            // A click on the first node closes the path.
            if subs[k].nodes.count >= 2, subs[k].nodes[0].point.applying(w).distance(to: p) <= 6 / scale {
                subs[k].closed = true
                controller.commit(L("Close Path")) { $0.modify(at: path) { $0.shape = .path(subs) } }
                penObject = nil
                return
            }
            let local = p.applying(w.inverted())
            subs[k].nodes.append(VNode(local))
            var doc = before
            doc.modify(at: path) { $0.shape = .path(subs) }
            controller.setLive(doc)
            drag = .pen(before: before, base: doc, id: id, ref: NodeRef(sub: k, index: subs[k].nodes.count - 1))
        } else {
            penObject = nil
            let layer = controller.targetLayer()
            let local = p.applying(before.worldTransform(at: [layer]).inverted())
            var o = VObject(name: controller.nextName(.path), shape: .path([VSubpath(nodes: [VNode(local)], closed: false)]),
                            fill: nil, stroke: controller.defaultStroke ?? .black, strokeWidth: controller.defaultStrokeWidth)
            o.lineJoin = .round
            o.lineCap = .round
            var doc = before
            doc.insert(o, parent: [layer], at: doc.layers[layer].children.count)
            controller.setLive(doc)
            controller.select([o.id])
            penObject = o.id
            drag = .pen(before: before, base: doc, id: o.id, ref: NodeRef(sub: 0, index: 0))
        }
    }

    /// Ends the current pen path (Return, Escape or another tool). A lone node is removed.
    func finishPen() {
        guard let id = penObject, let controller else { return }
        penObject = nil
        penHover = nil
        if let o = doc.object(id), case .path(let subs) = o.shape, subs.reduce(0, { $0 + $1.nodes.count }) < 2 {
            controller.commit(L("Delete")) { d in if let p = d.path(of: id) { d.remove(at: p) } }
            controller.select([])
        }
        needsDisplay = true
    }

    // MARK: - Text

    private func beginTextEditing(at p: CGPoint) {
        guard let controller else { return }
        let size = controller.defaultFontSize
        editingText = nil
        editingOrigin = p
        showField(string: "", origin: p, size: size, family: "Helvetica", colour: controller.defaultFill ?? .black)
    }

    private func beginTextEditing(existing path: [Int]) {
        guard let o = doc.object(at: path), case .text(let t) = o.shape else { return }
        let w = doc.worldTransform(at: path)
        editingText = o.id
        editingOrigin = t.origin.applying(w)
        controller?.select([o.id])
        showField(string: t.string, origin: editingOrigin, size: t.fontSize * w.scale, family: t.fontFamily, colour: o.fill ?? .black)
    }

    private func showField(string: String, origin: CGPoint, size: CGFloat, family: String, colour: VColor) {
        endTextEditing(commit: true)
        let font = NSFont(name: family, size: size) ?? NSFontManager.shared.font(withFamily: family, traits: [], weight: 5, size: size)
            ?? .systemFont(ofSize: size)
        let field = NSTextField(string: string)
        field.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.textField")
        field.font = font
        field.textColor = colour.ns
        field.isBordered = false
        field.drawsBackground = true
        field.backgroundColor = NSColor.textBackgroundColor.withAlphaComponent(0.85)
        field.focusRingType = .none
        field.usesSingleLineMode = false
        field.cell?.wraps = false
        field.cell?.isScrollable = true
        field.delegate = self
        let height = ceil(font.ascender - font.descender + 4)
        field.frame = CGRect(x: origin.x - 2, y: origin.y - font.ascender - 2, width: max(size * 8, 120), height: height)
        addSubview(field)
        textField = field
        window?.makeFirstResponder(field)
    }

    func endTextEditing(commit: Bool) {
        guard let field = textField else { return }
        textField = nil
        let string = field.stringValue
        field.delegate = nil
        field.removeFromSuperview()
        window?.makeFirstResponder(self)
        guard commit, let controller else { return }
        if let id = editingText {
            if string.isEmpty { controller.commit(L("Delete")) { d in if let p = d.path(of: id) { d.remove(at: p) } } }
            else { controller.commit(L("Edit Text")) { d in d.modify(id) { o in if case .text(var t) = o.shape { t.string = string; o.shape = .text(t) } } } }
        } else if !string.isEmpty {
            controller.addText(string, at: editingOrigin)
        }
        editingText = nil
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        if (obj.object as? NSTextField) === textField { endTextEditing(commit: true) }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        if selector == #selector(cancelOperation(_:)) { endTextEditing(commit: false); return true }
        if selector == #selector(insertNewline(_:)) { endTextEditing(commit: true); return true }
        if selector == #selector(insertLineBreak(_:)) { textView.insertText("\n", replacementRange: textView.selectedRange()); return true }
        return false
    }

    // MARK: - Keyboard

    override func keyDown(with event: NSEvent) {
        guard let controller else { return }
        let chars = event.charactersIgnoringModifiers ?? ""
        let mods = event.modifierFlags.intersection([.command, .option, .control])
        let step: CGFloat = event.modifierFlags.contains(.shift) ? 10 : 1
        switch chars {
        case "\r", "\u{3}":
            if penObject != nil { finishPen(); return }
        case "\u{1b}":
            if penObject != nil { finishPen(); return }
            controller.select([]); needsDisplay = true; return
        case "\u{7f}", "\u{8}", String(UnicodeScalar(NSDeleteFunctionKey)!):
            controller.deleteSelection(); return
        case Shortcut.leftArrow: controller.nudge(CGPoint(x: -step, y: 0)); return
        case Shortcut.rightArrow: controller.nudge(CGPoint(x: step, y: 0)); return
        case Shortcut.upArrow: controller.nudge(CGPoint(x: 0, y: -step)); return
        case Shortcut.downArrow: controller.nudge(CGPoint(x: 0, y: step)); return
        default:
            if mods.isEmpty, let t = VectorTool.allCases.first(where: { $0.key == chars.lowercased() }) {
                controller.setTool(t); return
            }
        }
        super.keyDown(with: event)
    }
}
