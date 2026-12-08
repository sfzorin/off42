import AppKit
import Shared

/// Millimetres for display: up to two decimals, trailing zeros dropped, the region's decimal separator.
func mm(_ value: Double) -> String {
    var s = String(format: "%.2f", value)
    while s.hasSuffix("0") { s.removeLast() }
    if s.hasSuffix(".") { s.removeLast() }
    return LocalizedDecimal.localize(s)
}

/// Reads "12,5" or "12.5".
func number(_ text: String) -> Double? {
    Double(text.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: ",", with: "."))
}

/// The real A4 sheet: the core's rendering of one page plus native overlays for the selected label, labels with
/// problems and, while marking, the stickers already used on a started sheet.
final class SheetView: NSView {
    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    var image: NSImage? { didSet { needsDisplay = true } }
    var preview: SheetPreview? { didSet { needsDisplay = true } }
    var page = 0 { didSet { needsDisplay = true } }
    var used: Set<Int> = [] { didSet { needsDisplay = true } }
    var selectedLabel: Int? { didSet { needsDisplay = true } }
    var markingUsed = false { didSet { needsDisplay = true; window?.invalidateCursorRects(for: self) } }
    var onToggleUsed: ((_ slots: Set<Int>, _ used: Bool) -> Void)?
    var onSelectLabel: ((Int) -> Void)?
    var onOpenLabel: ((Int) -> Void)?
    private var hoverSlot: Int?
    private var paint: (used: Bool, slots: Set<Int>)?

    override init(frame: NSRect) {
        super.init(frame: frame)
        setAccessibilityRole(.image)
        setAccessibilityLabel(L("Label sheet"))
    }

    required init?(coder: NSCoder) { fatalError() }

    /// The A4 page fitted into the view (portrait 210 × 297 mm).
    var pageRect: NSRect {
        let inset = bounds.insetBy(dx: 24, dy: 20)
        let scale = min(inset.width / 210, inset.height / 297)
        let size = NSSize(width: 210 * scale, height: 297 * scale)
        return NSRect(x: bounds.midX - size.width / 2, y: bounds.midY - size.height / 2, width: size.width, height: size.height)
    }

    private func slotRect(_ slot: Int) -> NSRect? {
        guard let places = preview?.places, places.indices.contains(slot), places[slot].count == 4 else { return nil }
        let p = places[slot], r = pageRect, s = r.width / 210
        return NSRect(x: r.minX + p[0] * s, y: r.minY + p[1] * s, width: p[2] * s, height: p[3] * s)
    }

    private func slot(at point: NSPoint) -> Int? {
        guard let count = preview?.places.count else { return nil }
        return (0..<count).first { slotRect($0)?.contains(point) == true }
    }

    override func draw(_ dirtyRect: NSRect) {
        Theme42.desk.setFill()
        bounds.fill()
        let r = pageRect
        NSGraphicsContext.saveGraphicsState()
        let shadow = NSShadow()
        shadow.shadowColor = NSColor.black.withAlphaComponent(0.25)
        shadow.shadowBlurRadius = 10
        shadow.shadowOffset = NSSize(width: 0, height: -3)
        shadow.set()
        NSColor.white.setFill()
        r.fill()
        NSGraphicsContext.restoreGraphicsState()
        image?.draw(in: r, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: [.interpolation: NSImageInterpolation.high])
        guard let preview else { return }

        for slot in preview.problems {
            guard let rect = slotRect(slot) else { continue }
            let path = NSBezierPath(roundedRect: rect.insetBy(dx: -1.5, dy: -1.5), xRadius: 3, yRadius: 3)
            path.lineWidth = 2
            NSColor.systemRed.setStroke()
            path.stroke()
            let badge = NSRect(x: rect.maxX - 9, y: rect.minY - 7, width: 16, height: 16)
            NSColor.systemRed.setFill()
            NSBezierPath(ovalIn: badge).fill()
            ("!" as NSString).draw(in: badge.offsetBy(dx: 5.5, dy: 0.5), withAttributes: [.font: NSFont.boldSystemFont(ofSize: 11), .foregroundColor: NSColor.white])
        }
        if let selectedLabel, !markingUsed, let slot = preview.slots.firstIndex(of: selectedLabel), let rect = slotRect(slot) {
            let path = NSBezierPath(roundedRect: rect.insetBy(dx: -2.5, dy: -2.5), xRadius: 4, yRadius: 4)
            path.lineWidth = 2.5
            Theme42.App.lbl.accent.setStroke()
            path.stroke()
        }
        if markingUsed, page == 0 {
            for slot in 0..<preview.places.count {
                guard let rect = slotRect(slot) else { continue }
                let isUsed = used.contains(slot)
                if isUsed {
                    let check = NSRect(x: rect.midX - 9, y: rect.midY - 9, width: 18, height: 18)
                    NSColor.secondaryLabelColor.withAlphaComponent(0.85).setFill()
                    NSBezierPath(ovalIn: check).fill()
                    Theme42.symbol("xmark", size: 10, weight: .bold)?.tinted(.white).draw(in: check.insetBy(dx: 4, dy: 4))
                }
                if slot == hoverSlot {
                    let path = NSBezierPath(roundedRect: rect.insetBy(dx: -1, dy: -1), xRadius: 3, yRadius: 3)
                    path.lineWidth = 2
                    path.setLineDash([4, 3], count: 2, phase: 0)
                    Theme42.App.lbl.accent.setStroke()
                    path.stroke()
                }
            }
        }
    }

    override func updateTrackingAreas() {
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self))
    }

    override func mouseMoved(with event: NSEvent) {
        let s = slot(at: convert(event.locationInWindow, from: nil))
        if s != hoverSlot { hoverSlot = s; if markingUsed { needsDisplay = true } }
    }

    override func mouseExited(with event: NSEvent) { hoverSlot = nil; needsDisplay = true }

    override func resetCursorRects() {
        if markingUsed { addCursorRect(pageRect, cursor: .pointingHand) }
    }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        guard let preview, let s = slot(at: convert(event.locationInWindow, from: nil)) else { return }
        if markingUsed {
            guard page == 0 else { return }
            let makeUsed = !used.contains(s)
            paint = (makeUsed, [s])
            onToggleUsed?([s], makeUsed)
        } else if preview.slots.indices.contains(s), let label = preview.slots[s] {
            onSelectLabel?(label)
            // Double-click: edit this label drawn large.
            if event.clickCount == 2 { onOpenLabel?(label) }
        }
    }

    /// Dragging across the sheet marks (or unmarks) every sticker it passes, like crossing them out with a pen.
    override func mouseDragged(with event: NSEvent) {
        guard markingUsed, var p = paint, let s = slot(at: convert(event.locationInWindow, from: nil)), !p.slots.contains(s) else { return }
        p.slots.insert(s)
        paint = p
        if used.contains(s) != p.used { onToggleUsed?([s], p.used) }
    }

    override func mouseUp(with event: NSEvent) { paint = nil }
}

extension NSImage {
    func tinted(_ color: NSColor) -> NSImage {
        let image = copy() as! NSImage
        image.lockFocus()
        color.set()
        NSRect(origin: .zero, size: image.size).fill(using: .sourceAtop)
        image.unlockFocus()
        image.isTemplate = false
        return image
    }
}

/// One label drawn large: the rendered instance with selectable, movable and resizable element boxes.
final class LabelCanvas: NSView {
    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    var label = LabelSize(width: 70, height: 37) { didSet { needsDisplay = true } }
    var elements: [Element] = [] { didSet { needsDisplay = true } }
    var image: NSImage? { didSet { needsDisplay = true } }
    var selected: String? { didSet { needsDisplay = true } }
    var problemElements: Set<String> = [] { didSet { needsDisplay = true } }
    /// Elements selected along with `selected` (shift-click or the same group).
    var also: Set<String> = [] { didSet { needsDisplay = true } }
    /// Shift-click on an element: add it to the selection or take it out.
    var onExtend: ((String) -> Void)?
    /// A click on one of several selected elements: it leads the selection, the others stay selected.
    var onPromote: ((String) -> Void)?
    /// Selection changed (nil: the label itself).
    var onSelect: ((String?) -> Void)?
    /// An element's new box in millimetres; `done` at the end of a drag.
    var onFrame: ((String, NSRect, _ done: Bool) -> Void)?
    var onDelete: (() -> Void)?

    private enum Drag { case move(start: NSPoint, original: NSRect), resize(handle: Int, original: NSRect) }
    private var drag: Drag?

    override init(frame: NSRect) {
        super.init(frame: frame)
        setAccessibilityRole(.group)
        setAccessibilityLabel(L("Label design"))
    }

    required init?(coder: NSCoder) { fatalError() }

    var scale: CGFloat {
        let inset = bounds.insetBy(dx: 28, dy: 28)
        return max(0.1, min(inset.width / label.width, inset.height / label.height))
    }

    var labelRect: NSRect {
        let s = scale
        let size = NSSize(width: label.width * s, height: label.height * s)
        return NSRect(x: (bounds.midX - size.width / 2).rounded(), y: (bounds.midY - size.height / 2).rounded(), width: size.width, height: size.height)
    }

    func viewRect(_ e: Element) -> NSRect {
        let r = labelRect, s = scale
        return NSRect(x: r.minX + e.x * s, y: r.minY + e.y * s, width: max(e.width * s, 1), height: max(e.height * s, 1))
    }

    private func outline(_ r: NSRect) -> NSBezierPath {
        switch label.shape {
        case "round", "oval": return NSBezierPath(ovalIn: r)
        default:
            let radius = label.cornerRadius * scale
            return NSBezierPath(roundedRect: r, xRadius: radius, yRadius: radius)
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        Theme42.desk.setFill()
        bounds.fill()
        let r = labelRect
        NSGraphicsContext.saveGraphicsState()
        let shadow = NSShadow()
        shadow.shadowColor = NSColor.black.withAlphaComponent(0.25)
        shadow.shadowBlurRadius = 8
        shadow.shadowOffset = NSSize(width: 0, height: -2)
        shadow.set()
        NSColor.white.setFill()
        outline(r).fill()
        NSGraphicsContext.restoreGraphicsState()
        NSGraphicsContext.saveGraphicsState()
        outline(r).addClip()
        image?.draw(in: r, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: [.interpolation: NSImageInterpolation.high])
        NSGraphicsContext.restoreGraphicsState()

        for e in elements where !e.hidden {
            let v = viewRect(e)
            if problemElements.contains(e.id) {
                let p = NSBezierPath(rect: v.insetBy(dx: -1, dy: -1))
                p.lineWidth = 1.5
                NSColor.systemRed.setStroke()
                p.stroke()
            } else if also.contains(e.id) {
                let p = NSBezierPath(rect: v)
                p.lineWidth = 1
                p.setLineDash([4, 2], count: 2, phase: 0)
                Theme42.App.lbl.accent.setStroke()
                p.stroke()
            } else if e.id != selected {
                let p = NSBezierPath(rect: v)
                p.lineWidth = 0.5
                p.setLineDash([3, 3], count: 2, phase: 0)
                NSColor.tertiaryLabelColor.setStroke()
                p.stroke()
            }
        }
        if let id = selected, let e = elements.first(where: { $0.id == id }) {
            let v = viewRect(e)
            let p = NSBezierPath(rect: v)
            p.lineWidth = 1.5
            Theme42.App.lbl.accent.setStroke()
            p.stroke()
            if !e.locked {
                for h in handles(v) {
                    let box = NSRect(x: h.x - 4, y: h.y - 4, width: 8, height: 8)
                    NSColor.white.setFill()
                    box.fill()
                    Theme42.App.lbl.accent.setStroke()
                    NSBezierPath(rect: box).stroke()
                }
            } else {
                Theme42.symbol("lock.fill", size: 10)?.tinted(Theme42.App.lbl.accent).draw(in: NSRect(x: v.maxX + 3, y: v.minY - 2, width: 10, height: 12))
            }
        }
    }

    /// Corners and edge midpoints: 0 top-left, clockwise.
    private func handles(_ r: NSRect) -> [NSPoint] {
        [NSPoint(x: r.minX, y: r.minY), NSPoint(x: r.midX, y: r.minY), NSPoint(x: r.maxX, y: r.minY), NSPoint(x: r.maxX, y: r.midY),
         NSPoint(x: r.maxX, y: r.maxY), NSPoint(x: r.midX, y: r.maxY), NSPoint(x: r.minX, y: r.maxY), NSPoint(x: r.minX, y: r.midY)]
    }

    private func mmRect(_ e: Element) -> NSRect { NSRect(x: e.x, y: e.y, width: e.width, height: e.height) }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        let p = convert(event.locationInWindow, from: nil)
        if let id = selected, let e = elements.first(where: { $0.id == id }), !e.locked,
           let h = handles(viewRect(e)).firstIndex(where: { hypot($0.x - p.x, $0.y - p.y) <= 6 }) {
            drag = .resize(handle: h, original: mmRect(e))
            return
        }
        let hit = elements.reversed().first { !$0.hidden && viewRect($0).insetBy(dx: -3, dy: -3).contains(p) }
        if let hit, event.modifierFlags.contains(.shift), selected != nil {
            drag = nil
            onExtend?(hit.id)
            return
        }
        if let hit, also.contains(hit.id) {
            selected = hit.id
            onPromote?(hit.id)
        } else {
            selected = hit?.id
            onSelect?(hit?.id)
        }
        if let hit, !hit.locked { drag = .move(start: p, original: mmRect(hit)) } else { drag = nil }
    }

    override func mouseDragged(with event: NSEvent) {
        guard let drag, let id = selected else { return }
        let p = convert(event.locationInWindow, from: nil)
        let s = scale
        let snap: (CGFloat) -> CGFloat = { event.modifierFlags.contains(.option) ? $0 : ($0 * 2).rounded() / 2 }
        var r: NSRect
        switch drag {
        case let .move(start, original):
            guard let e = elements.first(where: { $0.id == id }) else { return }
            _ = e
            r = original
            r.origin.x = snap(original.minX + (p.x - start.x) / s)
            r.origin.y = snap(original.minY + (p.y - start.y) / s)
            // Snap the element's centre to the label's centre lines.
            if abs(r.midX - label.width / 2) < 1 { r.origin.x = label.width / 2 - r.width / 2 }
            if abs(r.midY - label.height / 2) < 1 { r.origin.y = label.height / 2 - r.height / 2 }
        case let .resize(handle, original):
            let lr = labelRect
            let x = snap((p.x - lr.minX) / s), y = snap((p.y - lr.minY) / s)
            var minX = original.minX, minY = original.minY, maxX = original.maxX, maxY = original.maxY
            if [0, 6, 7].contains(handle) { minX = min(x, maxX - 1) }
            if [2, 3, 4].contains(handle) { maxX = max(x, minX + 1) }
            if [0, 1, 2].contains(handle) { minY = min(y, maxY - 0.5) }
            if [4, 5, 6].contains(handle) { maxY = max(y, minY + 0.5) }
            r = NSRect(x: minX, y: minY, width: maxX - minX, height: maxY - minY)
        }
        onFrame?(id, r, false)
    }

    override func mouseUp(with event: NSEvent) {
        if drag != nil, let id = selected, let e = elements.first(where: { $0.id == id }) { onFrame?(id, mmRect(e), true) }
        drag = nil
    }

    override func keyDown(with event: NSEvent) {
        guard let id = selected, let e = elements.first(where: { $0.id == id }) else { return super.keyDown(with: event) }
        let step: Double = event.modifierFlags.contains(.shift) ? 2 : 0.5
        var r = mmRect(e)
        switch event.specialKey {
        case .leftArrow: r.origin.x -= step
        case .rightArrow: r.origin.x += step
        case .upArrow: r.origin.y -= step
        case .downArrow: r.origin.y += step
        case .delete, .deleteForward: onDelete?(); return
        default: return super.keyDown(with: event)
        }
        guard !e.locked else { NSSound.beep(); return }
        onFrame?(id, r, true)
    }
}
