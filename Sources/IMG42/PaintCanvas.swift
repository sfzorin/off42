import AppKit
import Shared

/// Receives canvas input in pixel coordinates (top-down).
protocol PaintCanvasDelegate: AnyObject {
    func canvasMouseDown(_ p: CGPoint, event: NSEvent)
    func canvasMouseDragged(_ p: CGPoint, event: NSEvent)
    func canvasMouseUp(_ p: CGPoint, event: NSEvent)
    func canvasKeyDown(_ event: NSEvent) -> Bool
    func canvasFlagsChanged(_ event: NSEvent)
    /// Diameter of the hover outline in pixels, or nil for none.
    var hoverDiameter: CGFloat? { get }
}

/// The drawing surface: checkerboard under transparent pixels, the composited image and the brush outline.
/// Its bounds are the document's pixel size; the scroll view's magnification zooms it.
final class PaintCanvasView: NSView {
    weak var delegate: PaintCanvasDelegate?
    /// The composited document (background + visible layers).
    var composite: CGContext?
    var magnification: () -> CGFloat = { 1 }
    var checkerboard = true { didSet { needsDisplay = true } }
    private(set) var hover: CGPoint?
    private var panning: (start: NSPoint, origin: NSPoint)?
    var spaceDown = false

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        identifier = NSUserInterfaceItemIdentifier("IMG42.paint.canvas")
        setAccessibilityRole(.image)
        setAccessibilityLabel(L("Drawing"))
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect, .cursorUpdate],
                                       owner: self))
    }

    override func draw(_ rect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let area = rect.intersection(bounds)
        guard !area.isEmpty else { return }
        if checkerboard { drawChecker(area) }
        if let composite, let image = composite.makeImage() {
            ctx.saveGState()
            ctx.interpolationQuality = magnification() >= 2 ? .none : .medium
            ctx.translateBy(x: 0, y: bounds.height)
            ctx.scaleBy(x: 1, y: -1)
            ctx.draw(image, in: CGRect(x: 0, y: 0, width: bounds.width, height: bounds.height))
            ctx.restoreGState()
        }
        if let hover, let d = delegate?.hoverDiameter, d * magnification() >= 4 {
            let r = CGRect(x: hover.x - d / 2, y: hover.y - d / 2, width: d, height: d)
            let path = NSBezierPath(ovalIn: r)
            path.lineWidth = 1 / max(0.01, magnification())
            NSColor.white.withAlphaComponent(0.9).setStroke()
            path.stroke()
            let inner = NSBezierPath(ovalIn: r.insetBy(dx: path.lineWidth, dy: path.lineWidth))
            inner.lineWidth = path.lineWidth
            NSColor.black.withAlphaComponent(0.7).setStroke()
            inner.stroke()
        }
    }

    private func drawChecker(_ area: CGRect) {
        let square = 8 / max(0.0001, magnification())
        CanvasDocumentView.checkerLight.setFill()
        area.fill()
        CanvasDocumentView.checkerDark.setFill()
        let x0 = Int(floor(area.minX / square)), x1 = Int(ceil(area.maxX / square))
        let y0 = Int(floor(area.minY / square)), y1 = Int(ceil(area.maxY / square))
        guard (x1 - x0) * (y1 - y0) < 400_000 else { return }
        for y in y0..<y1 {
            for x in x0..<x1 where (x + y) % 2 == 0 {
                CGRect(x: CGFloat(x) * square, y: CGFloat(y) * square, width: square, height: square).intersection(bounds).fill()
            }
        }
    }

    func point(_ event: NSEvent) -> CGPoint { convert(event.locationInWindow, from: nil) }

    private func setHover(_ p: CGPoint?) {
        let d = (delegate?.hoverDiameter ?? 0) + 4
        if let old = hover { setNeedsDisplay(CGRect(x: old.x - d, y: old.y - d, width: d * 2, height: d * 2)) }
        hover = p
        if let p { setNeedsDisplay(CGRect(x: p.x - d, y: p.y - d, width: d * 2, height: d * 2)) }
    }

    func refreshHover() { setHover(hover) }

    override func mouseMoved(with event: NSEvent) { setHover(point(event)) }
    override func mouseExited(with event: NSEvent) { setHover(nil) }

    override func cursorUpdate(with event: NSEvent) {
        (spaceDown ? NSCursor.openHand : NSCursor.crosshair).set()
    }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        if spaceDown, let clip = enclosingScrollView?.contentView {
            panning = (event.locationInWindow, clip.bounds.origin)
            NSCursor.closedHand.set()
            return
        }
        delegate?.canvasMouseDown(point(event), event: event)
    }

    override func mouseDragged(with event: NSEvent) {
        if let panning, let scroll = enclosingScrollView {
            let m = max(0.01, scroll.magnification)
            let dx = (event.locationInWindow.x - panning.start.x) / m, dy = (event.locationInWindow.y - panning.start.y) / m
            scroll.contentView.scroll(to: NSPoint(x: panning.origin.x - dx, y: panning.origin.y + dy))
            scroll.reflectScrolledClipView(scroll.contentView)
            return
        }
        setHover(point(event))
        delegate?.canvasMouseDragged(point(event), event: event)
    }

    override func mouseUp(with event: NSEvent) {
        if panning != nil {
            panning = nil
            (spaceDown ? NSCursor.openHand : NSCursor.crosshair).set()
            return
        }
        delegate?.canvasMouseUp(point(event), event: event)
    }

    // Tablet pens deliver pressure in tablet events between drags; the drag events carry it as well.
    override func tabletPoint(with event: NSEvent) {}

    override func keyDown(with event: NSEvent) {
        if event.charactersIgnoringModifiers == " " {
            if !spaceDown { spaceDown = true; NSCursor.openHand.set() }
            return
        }
        if delegate?.canvasKeyDown(event) == true { return }
        super.keyDown(with: event)
    }

    override func keyUp(with event: NSEvent) {
        if event.charactersIgnoringModifiers == " " {
            spaceDown = false
            NSCursor.crosshair.set()
            return
        }
        super.keyUp(with: event)
    }

    override func flagsChanged(with event: NSEvent) {
        delegate?.canvasFlagsChanged(event)
        super.flagsChanged(with: event)
    }
}
