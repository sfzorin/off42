import AppKit
import Shared

/// Straighten ruler under the image while cropping (approved 2026-12-08): drag the scale left or right to tilt the
/// image by up to 45°; the image is cropped to the largest rectangle that stays inside it. The angle is applied when
/// the drag ends (one Undo step); a double click sets it back to 0°.
final class StraightenRuler: NSView {
    static let height: CGFloat = 34
    static let range: ClosedRange<CGFloat> = -45...45
    /// Points per degree on the scale.
    static let spacing: CGFloat = 8

    private(set) var angle: CGFloat = 0 { didSet { needsDisplay = true; updateAccessibility() } }
    var onCommit: ((CGFloat) -> Void)?
    private var dragStart: (x: CGFloat, angle: CGFloat)?

    override init(frame: NSRect) {
        super.init(frame: frame)
        identifier = NSUserInterfaceItemIdentifier("IMG42.straighten")
        setAccessibilityElement(true)
        setAccessibilityRole(.slider)
        setAccessibilityLabel(L("Straighten"))
        toolTip = L("Drag to straighten the image; double-click for 0°")
        updateAccessibility()
    }

    required init?(coder: NSCoder) { fatalError() }

    func reset() { angle = 0 }

    private func updateAccessibility() { setAccessibilityValue(Self.format(angle)) }

    static func format(_ a: CGFloat) -> String {
        LocalizedDecimal.string(Double(a), fractionDigits: 1) + "°"
    }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.windowBackgroundColor.setFill()
        bounds.fill()
        NSColor.separatorColor.setFill()
        NSRect(x: 0, y: bounds.maxY - 1, width: bounds.width, height: 1).fill()
        let mid = bounds.midX
        // The scale moves under a fixed centre mark.
        let first = Int(Self.range.lowerBound), last = Int(Self.range.upperBound)
        for d in first...last {
            let x = mid + (CGFloat(d) - angle) * Self.spacing
            guard x > -2, x < bounds.maxX + 2 else { continue }
            let major = d % 5 == 0
            (major ? NSColor.secondaryLabelColor : NSColor.tertiaryLabelColor).setFill()
            NSRect(x: x - 0.5, y: 6, width: 1, height: major ? 10 : 6).fill()
            if d % 15 == 0 {
                let s = "\(d)°" as NSString
                let attrs: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 9), .foregroundColor: NSColor.tertiaryLabelColor]
                let size = s.size(withAttributes: attrs)
                s.draw(at: NSPoint(x: x - size.width / 2, y: 18), withAttributes: attrs)
            }
        }
        NSColor.controlAccentColor.setFill()
        NSRect(x: mid - 1, y: 3, width: 2, height: 16).fill()
        let label = Self.format(angle) as NSString
        let attrs: [NSAttributedString.Key: Any] = [.font: NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .semibold),
                                                    .foregroundColor: angle == 0 ? NSColor.secondaryLabelColor : NSColor.controlAccentColor]
        let size = label.size(withAttributes: attrs)
        let box = NSRect(x: mid - size.width / 2 - 6, y: 17, width: size.width + 12, height: size.height + 2)
        NSColor.windowBackgroundColor.setFill()
        box.fill()
        label.draw(at: NSPoint(x: box.minX + 6, y: box.minY + 1), withAttributes: attrs)
    }

    override func mouseDown(with event: NSEvent) {
        if event.clickCount == 2 {
            dragStart = nil
            if angle != 0 { angle = 0 }
            return
        }
        dragStart = (convert(event.locationInWindow, from: nil).x, angle)
    }

    override func mouseDragged(with event: NSEvent) {
        guard let start = dragStart else { return }
        let x = convert(event.locationInWindow, from: nil).x
        // Dragging the scale right turns the image left, like moving a dial.
        let value = start.angle - (x - start.x) / Self.spacing
        angle = (min(Self.range.upperBound, max(Self.range.lowerBound, value)) * 10).rounded() / 10
    }

    override func mouseUp(with event: NSEvent) {
        guard dragStart != nil else { return }
        dragStart = nil
        if angle != 0 { onCommit?(angle) }
        angle = 0
    }

    override func scrollWheel(with event: NSEvent) {
        guard abs(event.scrollingDeltaX) > abs(event.scrollingDeltaY) else { super.scrollWheel(with: event); return }
        angle = min(Self.range.upperBound, max(Self.range.lowerBound, angle - event.scrollingDeltaX / Self.spacing))
        if event.phase == .ended || event.momentumPhase == .ended, angle != 0 { onCommit?(angle); angle = 0 }
    }

    /// The image turned by `degrees` (counter-clockwise as seen) and cropped to the largest rectangle of the same
    /// proportions inside it, plus the transform that maps old top-left pixel coordinates to new ones (for marks).
    static func straighten(_ image: CGImage, degrees: CGFloat) -> (CGImage, CGAffineTransform)? {
        let w = CGFloat(image.width), h = CGFloat(image.height)
        let t = degrees * .pi / 180
        let c = abs(cos(t)), s = abs(sin(t))
        let k = min(w / (w * c + h * s), h / (w * s + h * c))
        let size = CGSize(width: max(1, (w * k).rounded()), height: max(1, (h * k).rounded()))
        guard let out = ImageLoader.render(size: size, colorSpace: image.colorSpace.flatMap { $0.model == .rgb ? $0 : nil }, { ctx in
            ctx.interpolationQuality = .high
            ctx.translateBy(x: size.width / 2, y: size.height / 2)
            ctx.rotate(by: t)
            ctx.draw(image, in: CGRect(x: -w / 2, y: -h / 2, width: w, height: h))
        }) else { return nil }
        // Marks use top-left (y down) coordinates, where the same turn has the opposite sign.
        let marks = CGAffineTransform(translationX: -w / 2, y: -h / 2)
            .concatenating(CGAffineTransform(rotationAngle: -t))
            .concatenating(CGAffineTransform(translationX: size.width / 2, y: size.height / 2))
        return (out, marks)
    }
}

extension ImageWindowController {
    /// The ruler shows while editing with the rectangular selection (crop) tool.
    func updateStraightenRuler() {
        let show = isEditingImage && canvas.markup.tool == .selectRect && base != nil && loaded?.isAnimated != true
        if straightenRuler.isHidden == show { straightenRuler.isHidden = !show }
    }

    func straighten(by degrees: CGFloat) {
        guard let image = base, let (out, t) = StraightenRuler.straighten(image, degrees: degrees) else { return }
        replaceBase(out, transform: t, name: L("Straighten"))
    }
}
