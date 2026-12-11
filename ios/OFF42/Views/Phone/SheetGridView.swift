import SwiftUI
import UIKit

/// The phone grid: column letters and row numbers stay in view, frozen rows and columns stay put, a tap selects a
/// cell (a second tap edits it), a header selects its row or column, and dragging the round handles (or a long press
/// and drag) extends the range. Only the visible cells are drawn.
final class SheetGridView: UIScrollView {
    var data = SheetData() { didSet { relayout() } }
    var selection = CellRange.cell(0, 0) { didSet { canvas.setNeedsDisplay() } }
    /// The references of the formula being typed, outlined on the grid in their colours (XlsFormula).
    var references: [(cells: CellRange, color: UIColor)] = [] { didSet { canvas.setNeedsDisplay() } }
    var selectedChart: Int? { didSet { if selectedChart != oldValue { canvas.setNeedsDisplay() } } }
    var accent = UIColor(rgb: 0x2B6CDF) { didSet { canvas.setNeedsDisplay() } }
    var isEditingInput = false
    var isPointingFormula = false
    var readOnly = true
    var onSelect: ((CellRange, SheetLine?, Bool) -> Void)?
    var onCorner: (() -> Void)?
    var onEdit: (() -> Void)?
    var onBeginTyping: ((String) -> Void)?
    var onClear: (() -> Void)?
    var onChart: ((Int) -> Void)?
    /// The charts drawn as images, by their content.
    private var chartImages: [SheetChart: UIImage] = [:]

    let headerWidth: CGFloat = 44
    let headerHeight: CGFloat = 30
    /// 44 pt: every cell is a full touch target (HIG minimum), which the UI tests check.
    let rowHeight: CGFloat = 44
    let defaultWidth: CGFloat = 92
    private(set) var rows = 60
    private(set) var columns = 15
    private var columnX: [CGFloat] = [0]
    private let canvas = Canvas()
    /// The accessibility elements of the cells reported so far (kept for the view's life).
    private var accessibilityCells: [CellKey: UIAccessibilityElement] = [:]
    private var accessibilityCharts: [Int: UIAccessibilityElement] = [:]
    private var activeHandle: Int?
    private var pressAxis: SheetLine?
    private var pressAnchorIndex = 0
    private var pressCellAnchor = CellKey(row: 0, column: 0)

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .systemBackground
        canvas.grid = self
        canvas.isUserInteractionEnabled = false
        canvas.backgroundColor = .clear
        canvas.contentMode = .redraw
        addSubview(canvas)
        showsHorizontalScrollIndicator = true
        bounces = true
        let tap = UITapGestureRecognizer(target: self, action: #selector(tapped(_:)))
        addGestureRecognizer(tap)
        let doubleTap = UITapGestureRecognizer(target: self, action: #selector(doubleTapped(_:)))
        doubleTap.numberOfTapsRequired = 2
        addGestureRecognizer(doubleTap)
        tap.require(toFail: doubleTap)
        let handles = UIPanGestureRecognizer(target: self, action: #selector(handleDrag(_:)))
        handles.delegate = nil
        addGestureRecognizer(handles)
        panGestureRecognizer.require(toFail: handles)
        let press = UILongPressGestureRecognizer(target: self, action: #selector(pressed(_:)))
        press.minimumPressDuration = 0.35
        addGestureRecognizer(press)
        isAccessibilityElement = false
        accessibilityIdentifier = "sheet-grid"
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    private func relayout() {
        rows = min(Engine.maxRows, max(60, data.usedRows + 30))
        columns = min(Engine.maxCols, max(15, data.usedColumns + 5))
        var x: CGFloat = 0
        columnX = [0]
        for c in 0..<columns {
            x += data.widths[c] ?? defaultWidth
            columnX.append(x)
        }
        contentSize = CGSize(width: headerWidth + x, height: headerHeight + CGFloat(rows) * rowHeight)
        canvas.setNeedsDisplay()
        // The cells around the selection are rebuilt on every query; tell assistive clients the layout changed.
        UIAccessibility.post(notification: .layoutChanged, argument: nil)
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        canvas.frame = CGRect(origin: contentOffset, size: bounds.size)
        canvas.setNeedsDisplay()
    }

    // MARK: Geometry (screen = the visible rectangle, origin at its top left)

    private var frozenWidth: CGFloat { columnX[min(data.frozenColumns, columns)] }
    private var frozenHeight: CGFloat { CGFloat(min(data.frozenRows, rows)) * rowHeight }

    func screenX(_ column: Int) -> CGFloat {
        headerWidth + columnX[column] - (column < data.frozenColumns ? 0 : contentOffset.x)
    }

    func screenY(_ row: Int) -> CGFloat {
        headerHeight + CGFloat(row) * rowHeight - (row < data.frozenRows ? 0 : contentOffset.y)
    }

    func cellRect(_ row: Int, _ column: Int) -> CGRect {
        CGRect(x: screenX(column), y: screenY(row), width: columnX[column + 1] - columnX[column], height: rowHeight)
    }

    private func column(atScreenX x: CGFloat) -> Int? {
        guard x >= headerWidth else { return nil }
        let local = x - headerWidth
        let content = local < frozenWidth ? local : local + contentOffset.x
        guard let i = columnX.lastIndex(where: { $0 <= content }) else { return 0 }
        return min(i, columns - 1)
    }

    private func row(atScreenY y: CGFloat) -> Int? {
        guard y >= headerHeight else { return nil }
        let local = y - headerHeight
        let content = local < frozenHeight ? local : local + contentOffset.y
        return min(max(0, Int(content / rowHeight)), rows - 1)
    }

    private func screenPoint(_ gesture: UIGestureRecognizer) -> CGPoint {
        let p = gesture.location(in: self)
        return CGPoint(x: p.x - contentOffset.x, y: p.y - contentOffset.y)
    }

    /// The selection's corner handles (top left, bottom right) on screen.
    private var handlePoints: [CGPoint] {
        let a = cellRect(selection.top, selection.left), b = cellRect(selection.bottom, selection.right)
        return [CGPoint(x: a.minX, y: a.minY), CGPoint(x: b.maxX, y: b.maxY)]
    }

    /// A chart's rectangle on screen: from its anchor cell, at its fixed size.
    func chartRect(_ chart: SheetChart) -> CGRect {
        let row = min(chart.row, rows - 1), column = min(chart.column, columns - 1)
        let origin = cellRect(row, column).origin
        return CGRect(origin: origin, size: SheetChart.size)
    }

    private func chart(at p: CGPoint) -> SheetChart? {
        data.charts.last { chartRect($0).contains(p) }
    }

    func chartImage(_ chart: SheetChart) -> UIImage? {
        if let image = chartImages[chart] { return image }
        let renderer = ImageRenderer(content: SheetChartCard(chart: chart))
        renderer.scale = window?.screen.scale ?? 3
        guard let image = renderer.uiImage else { return nil }
        if chartImages.count > 24 { chartImages.removeAll() }
        chartImages[chart] = image
        return image
    }

    // MARK: Hardware keyboard (iPad / Magic Keyboard)

    override var canBecomeFirstResponder: Bool { !isEditingInput }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        claimGridFocusIfIdle()
    }

    func claimGridFocusIfIdle() {
        guard window != nil, !isEditingInput else { return }
        DispatchQueue.main.async { [weak self] in
            guard let self, self.window != nil, !self.isEditingInput else { return }
            _ = self.becomeFirstResponder()
        }
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        guard !isEditingInput else {
            super.pressesBegan(presses, with: event)
            return
        }
        var handled = false
        for press in presses {
            guard let key = press.key else { continue }
            let mods = key.modifierFlags
            let shift = mods.contains(.shift)
            let hasCmdCtrlAlt = !mods.intersection([.command, .control, .alternate]).isEmpty
            switch key.keyCode {
            case .keyboardUpArrow:
                stepSelection(dr: -1, dc: 0, extend: shift); handled = true
            case .keyboardDownArrow:
                stepSelection(dr: 1, dc: 0, extend: shift); handled = true
            case .keyboardLeftArrow:
                stepSelection(dr: 0, dc: -1, extend: shift); handled = true
            case .keyboardRightArrow:
                stepSelection(dr: 0, dc: 1, extend: shift); handled = true
            case .keyboardTab:
                stepSelection(dr: 0, dc: shift ? -1 : 1, extend: false); handled = true
            case .keyboardReturnOrEnter, .keyboardF2:
                if !readOnly { onEdit?(); handled = true }
            case .keyboardDeleteOrBackspace, .keyboardDeleteForward:
                if !readOnly { onClear?(); handled = true }
            default:
                let chars = key.characters
                if !readOnly && !hasCmdCtrlAlt && !chars.isEmpty && chars.unicodeScalars.allSatisfy({ $0.value >= 32 }) {
                    onBeginTyping?(chars)
                    handled = true
                }
            }
        }
        if !handled {
            super.pressesBegan(presses, with: event)
        }
    }

    private func stepSelection(dr: Int, dc: Int, extend: Bool) {
        let cur = selection.focus
        let nr = min(max(0, cur.row + dr), max(0, rows - 1))
        let nc = min(max(0, cur.column + dc), max(0, columns - 1))
        let next = CellKey(row: nr, column: nc)
        let range = extend ? CellRange(anchor: selection.anchor, focus: next) : CellRange(anchor: next, focus: next)
        onSelect?(range, nil, false)
    }

    // MARK: Gestures

    @objc private func tapped(_ gesture: UITapGestureRecognizer) {
        let p = screenPoint(gesture)
        let r = row(atScreenY: p.y), c = column(atScreenX: p.x)
        switch (r, c) {
        case let (r?, c?):
            if !isPointingFormula, let chart = chart(at: p) { onChart?(chart.id); return }
            if !isPointingFormula && selection.isSingle && selection.top == r && selection.left == c { onEdit?(); return }
            onSelect?(.cell(r, c), nil, false)
            if !isEditingInput { _ = becomeFirstResponder() }
        case let (nil, c?):
            onSelect?(CellRange(anchor: CellKey(row: 0, column: c), focus: CellKey(row: max(rows, data.usedRows) - 1, column: c)), .columns, false)
            if !isEditingInput { _ = becomeFirstResponder() }
        case let (r?, nil):
            onSelect?(CellRange(anchor: CellKey(row: r, column: 0), focus: CellKey(row: r, column: columns - 1)), .rows, false)
            if !isEditingInput { _ = becomeFirstResponder() }
        default:
            if isPointingFormula {
                onCorner?()
            } else {
                onSelect?(CellRange(anchor: CellKey(row: 0, column: 0), focus: CellKey(row: rows - 1, column: columns - 1)), nil, false)
                if !isEditingInput { _ = becomeFirstResponder() }
            }
        }
    }

    @objc private func doubleTapped(_ gesture: UITapGestureRecognizer) {
        let p = screenPoint(gesture)
        guard let r = row(atScreenY: p.y), let c = column(atScreenX: p.x) else { return }
        if isPointingFormula {
            onSelect?(.cell(r, c), nil, false)
            return
        }
        if chart(at: p) != nil { return }
        onSelect?(.cell(r, c), nil, false)
        onEdit?()
    }

    override func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
        guard gesture is UIPanGestureRecognizer, gesture !== panGestureRecognizer else { return super.gestureRecognizerShouldBegin(gesture) }
        let p = screenPoint(gesture)
        activeHandle = handlePoints.firstIndex { hypot($0.x - p.x, $0.y - p.y) < 26 }
        return activeHandle != nil
    }

    @objc private func handleDrag(_ gesture: UIPanGestureRecognizer) {
        guard let handle = activeHandle else { return }
        let p = screenPoint(gesture)
        autoscroll(p)
        guard let r = row(atScreenY: max(p.y, headerHeight + 1)), let c = column(atScreenX: max(p.x, headerWidth + 1)) else { return }
        var range = selection
        if handle == 0 {
            // The top left handle moves that corner; the opposite corner stays.
            range = CellRange(anchor: CellKey(row: selection.bottom, column: selection.right), focus: CellKey(row: r, column: c))
        } else {
            range = CellRange(anchor: CellKey(row: selection.top, column: selection.left), focus: CellKey(row: r, column: c))
        }
        if range != selection { onSelect?(range, nil, true) }
        if gesture.state == .ended || gesture.state == .cancelled { activeHandle = nil }
    }

    @objc private func pressed(_ gesture: UILongPressGestureRecognizer) {
        let p = screenPoint(gesture)
        autoscroll(p)
        if gesture.state == .began {
            if p.x < headerWidth, let r = row(atScreenY: max(p.y, headerHeight + 1)) {
                pressAxis = .rows
                pressAnchorIndex = r
                let range = CellRange(anchor: CellKey(row: r, column: 0), focus: CellKey(row: r, column: columns - 1))
                onSelect?(range, .rows, false)
                return
            }
            if p.y < headerHeight, let c = column(atScreenX: max(p.x, headerWidth + 1)) {
                pressAxis = .columns
                pressAnchorIndex = c
                let range = CellRange(anchor: CellKey(row: 0, column: c), focus: CellKey(row: max(rows, data.usedRows) - 1, column: c))
                onSelect?(range, .columns, false)
                return
            }
            pressAxis = nil
            guard let r = row(atScreenY: max(p.y, headerHeight + 1)), let c = column(atScreenX: max(p.x, headerWidth + 1)) else { return }
            pressCellAnchor = CellKey(row: r, column: c)
            onSelect?(.cell(r, c), nil, false)
        } else if gesture.state == .changed {
            switch pressAxis {
            case .rows?:
                guard let r = row(atScreenY: max(p.y, headerHeight + 1)) else { return }
                let range = CellRange(anchor: CellKey(row: pressAnchorIndex, column: 0), focus: CellKey(row: r, column: columns - 1))
                onSelect?(range, .rows, true)
            case .columns?:
                guard let c = column(atScreenX: max(p.x, headerWidth + 1)) else { return }
                let range = CellRange(anchor: CellKey(row: 0, column: pressAnchorIndex), focus: CellKey(row: max(rows, data.usedRows) - 1, column: c))
                onSelect?(range, .columns, true)
            case nil:
                guard let r = row(atScreenY: max(p.y, headerHeight + 1)), let c = column(atScreenX: max(p.x, headerWidth + 1)) else { return }
                let range = CellRange(anchor: pressCellAnchor, focus: CellKey(row: r, column: c))
                onSelect?(range, nil, true)
            }
        } else if gesture.state == .ended || gesture.state == .cancelled {
            pressAxis = nil
        }
    }

    private func autoscroll(_ p: CGPoint) {
        var offset = contentOffset
        let edge: CGFloat = 30
        if p.y > bounds.height - edge { offset.y += 12 } else if p.y < headerHeight + frozenHeight + edge && offset.y > 0 { offset.y -= 12 }
        if p.x > bounds.width - edge { offset.x += 12 } else if p.x < headerWidth + frozenWidth + edge && offset.x > 0 { offset.x -= 12 }
        offset.x = max(0, min(offset.x, max(0, contentSize.width - bounds.width)))
        offset.y = max(0, min(offset.y, max(0, contentSize.height - bounds.height)))
        if offset != contentOffset { setContentOffset(offset, animated: false) }
    }

    /// Scrolls so the selection's focus cell is in view.
    func reveal() {
        let key = selection.focus
        guard key.row >= data.frozenRows, key.column >= data.frozenColumns else { return }
        let rect = CGRect(x: headerWidth + columnX[key.column] - frozenWidth, y: headerHeight + CGFloat(key.row) * rowHeight - frozenHeight,
                          width: columnX[key.column + 1] - columnX[key.column] + frozenWidth, height: rowHeight + frozenHeight)
        scrollRectToVisible(rect.insetBy(dx: -8, dy: -8), animated: true)
    }

    // MARK: Accessibility: the cells around the selection.

    override var accessibilityElements: [Any]? {
        get {
            var elements: [Any] = []
            let top = max(0, selection.top - 3), left = max(0, selection.left - 2)
            for r in top..<min(rows, top + 8) {
                for c in left..<min(columns, left + 5) {
                    // The same element object per cell: assistive clients (VoiceOver, XCUITest) keep references to
                    // the elements they were given and query them later; fresh objects each time were freed at once.
                    let key = CellKey(row: r, column: c)
                    let element = accessibilityCells[key] ?? UIAccessibilityElement(accessibilityContainer: self)
                    accessibilityCells[key] = element
                    let text = data.cells[CellKey(row: r, column: c)] ?? ""
                    element.accessibilityLabel = CellRange.address(r, c)
                    element.accessibilityValue = text.isEmpty ? tr("sheet_empty_cell") : text
                    // Half a point over the shared grid line on each side: the cell's 44-point row stays at least 44
                    // points after the conversion to screen space (scrolled offsets gave 43.99999…).
                    element.accessibilityFrameInContainerSpace = cellRect(r, c).offsetBy(dx: contentOffset.x, dy: contentOffset.y)
                        .insetBy(dx: -0.5, dy: -0.5)
                    element.accessibilityIdentifier = "cell-\(r)-\(c)"
                    element.accessibilityTraits = selection.contains(r, c) ? .selected : .none
                    elements.append(element)
                }
            }
            for chart in data.charts {
                let element = accessibilityCharts[chart.id] ?? UIAccessibilityElement(accessibilityContainer: self)
                accessibilityCharts[chart.id] = element
                element.accessibilityLabel = chart.title.isEmpty ? tr("mob_chart") : chart.title
                element.accessibilityValue = SheetChart.kindTitle(chart.kind) + ", " + chart.range
                element.accessibilityFrameInContainerSpace = chartRect(chart).offsetBy(dx: contentOffset.x, dy: contentOffset.y)
                element.accessibilityIdentifier = "chart-\(chart.id)"
                element.accessibilityTraits = selectedChart == chart.id ? [.button, .selected] : .button
                elements.append(element)
            }
            return elements
        }
        set {}
    }

    // MARK: Drawing

    final class Canvas: UIView {
        weak var grid: SheetGridView?

        override func draw(_ rect: CGRect) {
            guard let g = grid, let context = UIGraphicsGetCurrentContext() else { return }
            let size = bounds.size
            let fw = g.headerWidth + g.frozenWidth, fh = g.headerHeight + g.frozenHeight
            // Visible rows and columns of the scrolling part.
            let firstRow = max(g.data.frozenRows, Int(g.contentOffset.y / g.rowHeight) + g.data.frozenRows)
            let lastRow = min(g.rows - 1, firstRow + Int(size.height / g.rowHeight) + 2)
            let firstColumn = max(g.data.frozenColumns, (g.columnX.lastIndex { $0 <= g.contentOffset.x + g.frozenWidth } ?? 0))
            var lastColumn = firstColumn
            while lastColumn + 1 < g.columns, g.screenX(lastColumn + 1) < size.width { lastColumn += 1 }
            let frozenRows = 0..<min(g.data.frozenRows, g.rows), frozenColumns = 0..<min(g.data.frozenColumns, g.columns)
            let rowsShown = Array(frozenRows) + Array(firstRow...max(firstRow, lastRow))
            let columnsShown = Array(frozenColumns) + Array(firstColumn...max(firstColumn, lastColumn))

            func clip(rowFrozen: Bool, columnFrozen: Bool) -> CGRect {
                CGRect(x: columnFrozen ? g.headerWidth : fw, y: rowFrozen ? g.headerHeight : fh,
                       width: columnFrozen ? g.frozenWidth : size.width - fw, height: rowFrozen ? g.frozenHeight : size.height - fh)
            }
            // Cells, quadrant by quadrant so scrolled cells never cover frozen ones.
            for rowFrozen in [false, true] {
                for columnFrozen in [false, true] {
                    context.saveGState()
                    context.clip(to: clip(rowFrozen: rowFrozen, columnFrozen: columnFrozen))
                    for r in rowsShown where (r < g.data.frozenRows) == rowFrozen {
                        for c in columnsShown where (c < g.data.frozenColumns) == columnFrozen { drawCell(r, c, g, context) }
                    }
                    context.restoreGState()
                }
            }
            // Charts over the cells, under the headers.
            context.saveGState()
            context.clip(to: CGRect(x: g.headerWidth, y: g.headerHeight, width: size.width, height: size.height))
            for chart in g.data.charts {
                let rect = g.chartRect(chart)
                guard rect.intersects(bounds), let image = g.chartImage(chart) else { continue }
                image.draw(in: rect)
                if g.selectedChart == chart.id {
                    g.accent.setStroke(); context.setLineWidth(2); context.stroke(rect.insetBy(dx: -1, dy: -1))
                }
            }
            // The references of the formula being typed: dashed boxes in their colours.
            for reference in g.references {
                let a = g.cellRect(reference.cells.top, min(reference.cells.left, g.columns - 1))
                let b = g.cellRect(min(reference.cells.bottom, g.rows - 1), min(reference.cells.right, g.columns - 1))
                let box = CGRect(x: a.minX, y: a.minY, width: b.maxX - a.minX, height: b.maxY - a.minY).insetBy(dx: 1, dy: 1)
                reference.color.withAlphaComponent(0.13).setFill(); context.fill(box)
                reference.color.setStroke()
                context.setLineWidth(2); context.setLineDash(phase: 0, lengths: [5, 3]); context.stroke(box)
                context.setLineDash(phase: 0, lengths: [])
            }
            context.restoreGState()
            // Selection.
            let s = g.selection
            let a = g.cellRect(s.top, s.left), b = g.cellRect(s.bottom, s.right)
            let box = CGRect(x: a.minX, y: a.minY, width: b.maxX - a.minX, height: b.maxY - a.minY)
            context.saveGState()
            context.clip(to: CGRect(x: g.headerWidth, y: g.headerHeight, width: size.width, height: size.height))
            let accent = g.accent
            accent.withAlphaComponent(0.1).setFill()
            if !s.isSingle { context.fill(box) }
            accent.setStroke()
            context.setLineWidth(2)
            context.stroke(box)
            for point in [CGPoint(x: box.minX, y: box.minY), CGPoint(x: box.maxX, y: box.maxY)] {
                let dot = CGRect(x: point.x - 6, y: point.y - 6, width: 12, height: 12)
                UIColor.white.setFill(); context.fillEllipse(in: dot)
                accent.setFill(); context.fillEllipse(in: dot.insetBy(dx: 2, dy: 2))
            }
            context.restoreGState()
            // Headers.
            let headerFill = UIColor.secondarySystemBackground, active = accent.withAlphaComponent(0.15)
            let font = UIFont.systemFont(ofSize: 12, weight: .semibold)
            for frozen in [false, true] {
                context.saveGState()
                context.clip(to: CGRect(x: frozen ? g.headerWidth : fw, y: 0, width: frozen ? g.frozenWidth : size.width - fw, height: g.headerHeight))
                for c in columnsShown where (c < g.data.frozenColumns) == frozen {
                    let rect = CGRect(x: g.screenX(c), y: 0, width: g.columnX[c + 1] - g.columnX[c], height: g.headerHeight)
                    (c >= s.left && c <= s.right ? active : headerFill).setFill()
                    context.fill(rect)
                    label(Sheets.columnName(c), in: rect, font: font, color: c >= s.left && c <= s.right ? accent : .secondaryLabel)
                    UIColor.separator.setFill(); context.fill(CGRect(x: rect.maxX - 0.5, y: 0, width: 0.5, height: rect.height))
                }
                context.restoreGState()
                context.saveGState()
                context.clip(to: CGRect(x: 0, y: frozen ? g.headerHeight : fh, width: g.headerWidth, height: frozen ? g.frozenHeight : size.height - fh))
                for r in rowsShown where (r < g.data.frozenRows) == frozen {
                    let rect = CGRect(x: 0, y: g.screenY(r), width: g.headerWidth, height: g.rowHeight)
                    (r >= s.top && r <= s.bottom ? active : headerFill).setFill()
                    context.fill(rect)
                    label(String(r + 1), in: rect, font: font, color: r >= s.top && r <= s.bottom ? accent : .secondaryLabel)
                    UIColor.separator.setFill(); context.fill(CGRect(x: 0, y: rect.maxY - 0.5, width: rect.width, height: 0.5))
                }
                context.restoreGState()
            }
            headerFill.setFill()
            context.fill(CGRect(x: 0, y: 0, width: g.headerWidth, height: g.headerHeight))
            UIColor.separator.setFill()
            context.fill(CGRect(x: 0, y: g.headerHeight - 0.5, width: size.width, height: 0.5))
            context.fill(CGRect(x: g.headerWidth - 0.5, y: 0, width: 0.5, height: size.height))
            // The freeze lines.
            if g.data.frozenRows > 0 { UIColor.systemGray.setFill(); context.fill(CGRect(x: 0, y: fh - 1, width: size.width, height: 2)) }
            if g.data.frozenColumns > 0 { UIColor.systemGray.setFill(); context.fill(CGRect(x: fw - 1, y: 0, width: 2, height: size.height)) }
        }

        private func drawCell(_ r: Int, _ c: Int, _ g: SheetGridView, _ context: CGContext) {
            let rect = g.cellRect(r, c)
            let key = CellKey(row: r, column: c)
            let look = g.data.looks[key] ?? CellLook()
            if let fill = look.background { UIColor(fill).setFill(); context.fill(rect) }
            UIColor.separator.withAlphaComponent(0.5).setFill()
            context.fill(CGRect(x: rect.maxX - 0.5, y: rect.minY, width: 0.5, height: rect.height))
            context.fill(CGRect(x: rect.minX, y: rect.maxY - 0.5, width: rect.width, height: 0.5))
            if look.borders != 0 {
                UIColor.label.setFill()
                if look.borders & 1 != 0 { context.fill(CGRect(x: rect.minX, y: rect.minY, width: rect.width, height: 1)) }
                if look.borders & 2 != 0 { context.fill(CGRect(x: rect.maxX - 1, y: rect.minY, width: 1, height: rect.height)) }
                if look.borders & 4 != 0 { context.fill(CGRect(x: rect.minX, y: rect.maxY - 1, width: rect.width, height: 1)) }
                if look.borders & 8 != 0 { context.fill(CGRect(x: rect.minX, y: rect.minY, width: 1, height: rect.height)) }
            }
            guard let text = g.data.cells[key], !text.isEmpty else { return }
            var traits: UIFontDescriptor.SymbolicTraits = []
            if look.bold { traits.insert(.traitBold) }
            if look.italic { traits.insert(.traitItalic) }
            let base = UIFont.systemFont(ofSize: 14)
            let font = base.fontDescriptor.withSymbolicTraits(traits).map { UIFont(descriptor: $0, size: 14) } ?? base
            let alignment: NSTextAlignment = switch look.align {
            case "left": .left
            case "center": .center
            case "right": .right
            default: Sheets.looksNumeric(text) ? .right : .left
            }
            let style = NSMutableParagraphStyle()
            style.alignment = alignment
            style.lineBreakMode = .byClipping
            var attributes: [NSAttributedString.Key: Any] = [.font: font, .paragraphStyle: style,
                                                             .foregroundColor: look.color.map { UIColor($0) } ?? UIColor.label]
            if look.underline { attributes[.underlineStyle] = NSUnderlineStyle.single.rawValue }
            let inner = rect.insetBy(dx: 6, dy: 0)
            let height = font.lineHeight
            context.saveGState()
            context.clip(to: rect)
            (text as NSString).draw(in: CGRect(x: inner.minX, y: rect.midY - height / 2, width: inner.width, height: height), withAttributes: attributes)
            context.restoreGState()
        }

        private func label(_ text: String, in rect: CGRect, font: UIFont, color: UIColor) {
            let size = (text as NSString).size(withAttributes: [.font: font])
            (text as NSString).draw(at: CGPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2),
                                    withAttributes: [.font: font, .foregroundColor: color])
        }
    }
}

/// The grid in SwiftUI.
struct SheetGridRepresentable: UIViewRepresentable {
    let controller: SheetController

    func makeUIView(context: Context) -> SheetGridView {
        let view = SheetGridView()
        view.onSelect = { range, line, isDrag in
            controller.selectedChart = nil
            controller.select(range, line: line, replacePointed: isDrag)
        }
        view.onCorner = { controller.pointAllRows() }
        view.onEdit = { if !controller.readOnly { controller.beginEditingInput() } }
        view.onBeginTyping = { chars in controller.beginTyping(chars) }
        view.onClear = { if !controller.readOnly { controller.clear() } }
        view.onChart = { id in controller.selectedChart = id }
        view.accent = UIColor(Theme.accent)
        return view
    }

    func updateUIView(_ view: SheetGridView, context: Context) {
        _ = controller.revision
        let wasEditing = view.isEditingInput
        view.readOnly = controller.readOnly
        view.isEditingInput = controller.editingInput
        view.isPointingFormula = controller.canInsertReference
        view.data = controller.sheet
        view.selectedChart = controller.selectedChart
        view.references = controller.activeGridReferences(rows: view.rows, columns: view.columns)
        if view.selection != controller.selection {
            view.selection = controller.selection
            view.reveal()
        }
        if wasEditing && !controller.editingInput {
            view.claimGridFocusIfIdle()
        }
    }
}
