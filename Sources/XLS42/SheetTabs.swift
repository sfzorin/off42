import AppKit
import Shared

/// Sheet tabs under the grid (approved 2026-12-08, canvas page "XLS42"): "+" on the left; the open sheet is a white
/// tab that hangs from the grid (it continues the sheet: no top edge, rounded bottom corners); the other sheets are
/// text separated by thin lines. A coloured dot shows the tab colour. Dragging a tab reorders the sheets, a double
/// click renames it in place, the context menu holds the other sheet commands.
final class SheetTabBar: NSView, NSTextFieldDelegate {
    struct Tab { let index: Int; let name: String; let color: NSColor? }

    var tabs: [Tab] = [] { didSet { cancelRename(); needsLayout = true; needsDisplay = true; updateAccessibility() } }
    var selected = 0 { didSet { needsDisplay = true; updateAccessibility() } }
    var onSelect: ((Int) -> Void)?
    var onAdd: (() -> Void)?
    var onMove: ((Int, Int) -> Void)?           // sheet index, insert before sheet index
    var onRename: ((Int, String) -> Void)?
    var menuFor: ((Int) -> NSMenu?)?

    static let height: CGFloat = 30
    private let addButton = NSButton()
    private var frames: [NSRect] = []
    private var drag: (tab: Int, start: NSPoint, moved: Bool)?
    private var dropBefore: Int?
    private var renameField: NSTextField?
    private var renaming: Int?

    override init(frame: NSRect) {
        super.init(frame: frame)
        addButton.image = Theme42.symbol("plus", size: 13)
        addButton.isBordered = false
        addButton.bezelStyle = .accessoryBarAction
        addButton.contentTintColor = .secondaryLabelColor
        addButton.toolTip = L("New Sheet")
        addButton.setAccessibilityLabel(L("New Sheet"))
        addButton.identifier = NSUserInterfaceItemIdentifier("XLS42.addSheet")
        addButton.target = self
        addButton.action = #selector(addClicked)
        addSubview(addButton)
        setAccessibilityElement(true)
        setAccessibilityRole(.tabGroup)
        setAccessibilityLabel(L("Sheets"))
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    @objc private func addClicked() { onAdd?() }

    private var font: NSFont { .systemFont(ofSize: 12) }
    private var boldFont: NSFont { .systemFont(ofSize: 12, weight: .semibold) }

    override func layout() {
        super.layout()
        addButton.frame = NSRect(x: 8, y: 1, width: 28, height: 28)
        var x: CGFloat = 40
        frames = tabs.enumerated().map { i, tab in
            let on = tab.index == selected
            let w = ceil((tab.name as NSString).size(withAttributes: [.font: on ? boldFont : font]).width) + 32 + (tab.color != nil ? 13 : 0)
            defer { x += w }
            return NSRect(x: x, y: 0, width: w, height: bounds.height)
        }
        if let renaming, let field = renameField, let i = tabs.firstIndex(where: { $0.index == renaming }) {
            field.frame = frames[i].insetBy(dx: 8, dy: 4).offsetBy(dx: 0, dy: -1)
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.windowBackgroundColor.setFill()
        bounds.fill()
        let line = NSColor.separatorColor
        line.setFill()
        NSRect(x: 0, y: 0, width: bounds.width, height: 1).fill()
        if frames.count != tabs.count { layout() }
        let sheetColor = NSColor(name: nil) { SheetPalette.current($0).background }
        for (i, tab) in tabs.enumerated() {
            let r = frames[i]
            let on = tab.index == selected
            if on {
                // The open sheet: a tab hanging from the grid, white like the sheet, with a soft shadow.
                let shape = NSRect(x: r.minX, y: -1, width: r.width, height: 27)
                let path = Self.hangingTab(shape, radius: 7)
                NSGraphicsContext.saveGraphicsState()
                let shadow = NSShadow()
                shadow.shadowColor = NSColor.black.withAlphaComponent(effectiveAppearance.isDark ? 0.4 : 0.08)
                shadow.shadowOffset = NSSize(width: 0, height: -1)
                shadow.shadowBlurRadius = 2
                shadow.set()
                sheetColor.setFill()
                path.fill()
                NSGraphicsContext.restoreGraphicsState()
                line.setStroke()
                path.lineWidth = 1
                path.stroke()
                // Cover the line where the tab joins the grid.
                sheetColor.setFill()
                NSRect(x: r.minX + 1, y: 0, width: r.width - 2, height: 1.5).fill()
            } else if i > 0, tabs[i - 1].index != selected {
                line.setFill()
                NSRect(x: r.minX, y: 8, width: 1, height: bounds.height - 15).fill()
            }
            var x = r.minX + 16
            if let c = tab.color {
                c.setFill()
                NSBezierPath(ovalIn: NSRect(x: x, y: r.midY - 4.5 + (on ? 0 : 1), width: 7, height: 7)).fill()
                x += 13
            }
            guard tab.index != renaming else { continue }
            let attributes: [NSAttributedString.Key: Any] = [.font: on ? boldFont : font,
                                                             .foregroundColor: on ? NSColor(name: nil) { SheetPalette.current($0).text } : NSColor.secondaryLabelColor]
            let size = (tab.name as NSString).size(withAttributes: attributes)
            (tab.name as NSString).draw(at: NSPoint(x: x, y: r.midY - size.height / 2 + (on ? -1 : 1)), withAttributes: attributes)
        }
        if let before = dropBefore, drag?.moved == true {
            let x = before < frames.count ? frames[before].minX : (frames.last?.maxX ?? 40)
            NSColor.controlAccentColor.setFill()
            NSRect(x: x - 1, y: 4, width: 2, height: bounds.height - 8).fill()
        }
    }

    /// A tab open at the top: straight sides and rounded bottom corners.
    static func hangingTab(_ r: NSRect, radius: CGFloat) -> NSBezierPath {
        let p = NSBezierPath()
        p.move(to: NSPoint(x: r.minX, y: r.minY))
        p.line(to: NSPoint(x: r.minX, y: r.maxY - radius))
        p.appendArc(withCenter: NSPoint(x: r.minX + radius, y: r.maxY - radius), radius: radius, startAngle: 180, endAngle: 90, clockwise: true)
        p.line(to: NSPoint(x: r.maxX - radius, y: r.maxY))
        p.appendArc(withCenter: NSPoint(x: r.maxX - radius, y: r.maxY - radius), radius: radius, startAngle: 90, endAngle: 0, clockwise: true)
        p.line(to: NSPoint(x: r.maxX, y: r.minY))
        return p
    }

    private func tab(at p: NSPoint) -> Int? { frames.firstIndex { $0.contains(p) } }

    override func mouseDown(with event: NSEvent) {
        let p = convert(event.locationInWindow, from: nil)
        guard let i = tab(at: p) else { return }
        if event.clickCount == 2 { beginRename(tabs[i].index); return }
        if tabs[i].index != selected { onSelect?(tabs[i].index) }
        drag = (i, p, false)
    }

    override func mouseDragged(with event: NSEvent) {
        guard var d = drag else { return }
        let p = convert(event.locationInWindow, from: nil)
        if !d.moved, abs(p.x - d.start.x) < 4 { return }
        d.moved = true
        drag = d
        // Insert before the tab whose middle is right of the pointer.
        dropBefore = frames.firstIndex { p.x < $0.midX } ?? frames.count
        needsDisplay = true
    }

    override func mouseUp(with event: NSEvent) {
        defer { drag = nil; dropBefore = nil; needsDisplay = true }
        guard let d = drag, d.moved, let before = dropBefore, before != d.tab, before != d.tab + 1 else { return }
        let target = before < tabs.count ? tabs[before].index : (tabs.last.map { $0.index + 1 } ?? 0)
        onMove?(tabs[d.tab].index, target)
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        let p = convert(event.locationInWindow, from: nil)
        guard let i = tab(at: p) else { return nil }
        return menuFor?(tabs[i].index)
    }

    // MARK: Rename in place

    func beginRename(_ index: Int) {
        guard let i = tabs.firstIndex(where: { $0.index == index }) else { return }
        cancelRename()
        let field = NSTextField(string: tabs[i].name)
        field.font = boldFont
        field.focusRingType = .none
        field.bezelStyle = .roundedBezel
        field.delegate = self
        field.identifier = NSUserInterfaceItemIdentifier("XLS42.renameSheet")
        renaming = index
        renameField = field
        addSubview(field)
        layout()
        needsDisplay = true
        window?.makeFirstResponder(field)
        field.currentEditor()?.selectAll(nil)
    }

    private func cancelRename() {
        renameField?.removeFromSuperview()
        renameField = nil
        renaming = nil
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        if selector == #selector(cancelOperation(_:)) {
            cancelRename()
            needsDisplay = true
            onSelect?(selected)   // focus back to the grid
            return true
        }
        return false
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        guard let field = renameField, let index = renaming else { return }
        let name = field.stringValue
        cancelRename()
        needsDisplay = true
        if tabs.first(where: { $0.index == index })?.name != name { onRename?(index, name) }
    }

    // MARK: Accessibility and tests

    private func updateAccessibility() {
        setAccessibilityValue(tabs.first { $0.index == selected }?.name)
    }

    /// Frame of a sheet's tab (UI checks).
    func frame(ofSheet index: Int) -> NSRect? {
        if frames.count != tabs.count { layout() }
        return tabs.firstIndex { $0.index == index }.map { frames[$0] }
    }
    var isRenaming: Bool { renameField != nil }
    var renameText: NSTextField? { renameField }
}

private extension NSAppearance {
    var isDark: Bool { bestMatch(from: [.aqua, .darkAqua]) == .darkAqua }
}

extension SheetWindowController {
    /// The open sheet's cursor and scroll position → the sheet model (saved in the file, restored on return).
    func storeView() {
        guard let doc, doc.workbook.sheets.indices.contains(sheetIndex) else { return }
        var v = SheetViewState()
        v.active = grid.active
        v.selection = grid.selection.end.row >= RefPart.maxRow || grid.selection.end.col >= RefPart.maxCol
            ? CellRange(grid.active, grid.active) : grid.selection
        let o = grid.scrollOrigin
        v.topLeft = grid.cell(at: NSPoint(x: o.x + 1, y: o.y + 1))
        doc.workbook.sheets[sheetIndex].view = v
        doc.workbook.activeSheet = sheetIndex
    }

    /// Shows the sheet where it was left: its selection and first visible cell.
    func restoreView() {
        let v = sheet.view
        grid.select(v.active)
        if v.selection.count > 1, v.selection.contains(v.active) {
            grid.anchor = v.active
            grid.selection = v.selection
            grid.needsDisplay = true
            selectionDidChange()
        }
        let clip = scrollView.contentView
        let target = NSPoint(x: max(0, min(grid.x(v.topLeft.col), grid.frame.width - clip.bounds.width)),
                             y: max(0, min(grid.y(v.topLeft.row), grid.frame.height - clip.bounds.height)))
        if v.topLeft != CellRef(row: 0, col: 0) || clip.bounds.origin != .zero {
            clip.scroll(to: target)
            scrollView.reflectScrolledClipView(clip)
        }
        // The cursor stays visible even if the saved scroll position no longer shows it.
        grid.reveal(v.active)
    }
}
