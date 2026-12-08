import AppKit
import Shared

/// Format page of the side panel (like the Format inspector in Pages or Word's Paragraph/Layout groups):
/// paragraph alignment, spacing and indents for the selection, and the page's orientation, margins and columns.
/// Every control applies through the same undoable editor methods as the menus and the Paragraph… dialog.
final class FormatPanel: NSView, NSTextFieldDelegate {
    /// The inspector's Paragraph tab, or its Document tab (page, margins, headers and footers, proofing, track changes).
    enum Part { case paragraph, document }
    let part: Part
    private weak var editor: DocWindowController?
    private var syncing = false

    let alignment = NSSegmentedControl()
    let lineSpacing = NSPopUpButton()
    let before = NSTextField(), after = NSTextField()
    let left = NSTextField(), right = NSTextField(), first = NSTextField()
    private var steppers: [ObjectIdentifier: NSStepper] = [:]
    private var shown: [ObjectIdentifier: String] = [:]

    let orientation = NSSegmentedControl()
    let margins = NSPopUpButton()
    let columns = NSSegmentedControl()
    let paper = NSPopUpButton()
    let top = NSTextField(), bottom = NSTextField(), leftMargin = NSTextField(), rightMargin = NSTextField()
    let gap = NSTextField()
    let diagram = MarginDiagram()
    let pageNumbers = NSButton(checkboxWithTitle: L("Page number at the bottom"), target: nil, action: nil)
    let differentFirst = NSButton(checkboxWithTitle: L("Different first page"), target: nil, action: nil)
    let proofing = NSPopUpButton()
    let track = NSButton(checkboxWithTitle: L("Track Changes"), target: nil, action: nil)

    static let multiples: [CGFloat] = [1, 1.15, 1.5, 2]

    init(editor: DocWindowController, part: Part) {
        self.editor = editor
        self.part = part
        super.init(frame: .zero)

        alignment.segmentCount = 4
        for (i, (sym, tip)) in [("text.alignleft", L("Left")), ("text.aligncenter", L("Centre")), ("text.alignright", L("Right")),
                                ("text.justify", L("Justify"))].enumerated() {
            alignment.setImage(NSImage.suite(sym, tip), forSegment: i)
            alignment.setToolTip(tip, forSegment: i)
        }
        alignment.trackingMode = .selectOne
        alignment.segmentDistribution = .fillEqually
        alignment.target = self
        alignment.action = #selector(alignmentChanged)

        lineSpacing.addItems(withTitles: [L("Single"), LocalizedDecimal.localize("1.15"), LocalizedDecimal.localize("1.5"), L("Double")])
        lineSpacing.target = self
        lineSpacing.action = #selector(lineSpacingChanged)

        orientation.segmentCount = 2
        for (i, (sym, title)) in [("rectangle.portrait", L("Portrait")), ("rectangle", L("Landscape"))].enumerated() {
            orientation.setImage(NSImage.suite(sym, title), forSegment: i)
            orientation.setToolTip(title, forSegment: i)
            if part == .paragraph { orientation.setLabel(title, forSegment: i) }
            orientation.setImageScaling(.scaleProportionallyDown, forSegment: i)
        }
        orientation.trackingMode = .selectOne
        orientation.segmentDistribution = .fillEqually
        orientation.target = self
        orientation.action = #selector(orientationChanged)

        margins.addItems(withTitles: DocWindowController.marginPresets.map(\.name))
        margins.menu?.addItem(.separator())
        margins.addItem(withTitle: L("Custom Margins…"))
        margins.target = self
        margins.action = #selector(marginsChanged)

        columns.segmentCount = 3
        for (i, (sym, tip)) in [("rectangle", L("One Column")), ("rectangle.split.2x1", L("Two Columns")),
                                ("rectangle.split.3x1", L("Three Columns"))].enumerated() {
            columns.setImage(NSImage.suite(sym, tip), forSegment: i)
            columns.setToolTip(tip, forSegment: i)
        }
        columns.trackingMode = .selectOne
        columns.segmentDistribution = .fillEqually
        columns.target = self
        columns.action = #selector(columnsChanged)

        let stack: NSStackView
        switch part {
        case .paragraph:
            let more = link(L("Paragraph…"), #selector(DocWindowController.paragraphAction(_:)))
            stack = NSStackView(views: [
                Inspector42.header(L("Alignment")), alignment,
                Inspector42.header(L("Spacing and Indents")),
                grid([(L("Line spacing:"), [lineSpacing]),
                      (L("Spacing before:"), measure(before, unit: L("pt"), step: 2, max: 400)),
                      (L("Spacing after:"), measure(after, unit: L("pt"), step: 2, max: 400)),
                      (L("Left indent:"), measure(left, unit: L("cm"), step: 0.25, max: 20)),
                      (L("Right indent:"), measure(right, unit: L("cm"), step: 0.25, max: 20)),
                      (L("First line:"), measure(first, unit: L("cm"), step: 0.25, min: -20, max: 20))]),
                more,
            ])
            stack.setCustomSpacing(16, after: alignment)
            for v in [alignment] {
                v.translatesAutoresizingMaskIntoConstraints = false
                v.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -28).isActive = true
            }
        case .document:
            paper.addItems(withTitles: DocWindowController.papers.map(\.0))
            paper.target = self
            paper.action = #selector(paperChanged)
            paper.identifier = NSUserInterfaceItemIdentifier("DOC42.document.paper")
            let note = NSTextField(wrappingLabelWithString: L("Margins can also be dragged on the ruler."))
            note.font = .systemFont(ofSize: 11)
            note.textColor = .secondaryLabelColor
            pageNumbers.target = self
            pageNumbers.action = #selector(pageNumbersChanged)
            differentFirst.target = self
            differentFirst.action = #selector(differentFirstChanged)
            track.target = self
            track.action = #selector(trackChanged)
            proofing.target = self
            proofing.action = #selector(proofingChanged)
            proofing.identifier = NSUserInterfaceItemIdentifier("DOC42.document.proofing")
            let headers = link(L("Header and Footer…"), #selector(DocWindowController.headerFooterAction(_:)))
            let fields = grid([(L("Top"), measure(top, unit: L("cm"), step: 0.1, max: 30)),
                               (L("Bottom"), measure(bottom, unit: L("cm"), step: 0.1, max: 30)),
                               (L("Left"), measure(leftMargin, unit: L("cm"), step: 0.1, max: 30)),
                               (L("Right"), measure(rightMargin, unit: L("cm"), step: 0.1, max: 30))])
            fields.column(at: 0).width = 56
            let marginRow = NSStackView(views: [diagram, fields])
            marginRow.alignment = .centerY
            marginRow.spacing = 12
            stack = NSStackView(views: [
                Inspector42.header(L("Page")),
                grid([(L("Size"), [paper]), (L("Orientation"), [orientation]), (L("Columns"), [columns]),
                      (L("Column spacing"), measure(gap, unit: L("cm"), step: 0.1, max: 10))]),
                Inspector42.header(L("Margins")), margins, marginRow, note,
                Inspector42.header(L("Headers and Footers")), pageNumbers, differentFirst, headers,
                Inspector42.header(L("Document")),
                grid([(L("Proofing language"), [proofing])]), track,
            ])
            stack.setCustomSpacing(16, after: stack.views[1])
            stack.setCustomSpacing(16, after: note)
            stack.setCustomSpacing(16, after: headers)
            for v in [margins, note] as [NSView] {
                v.translatesAutoresizingMaskIntoConstraints = false
                v.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -28).isActive = true
            }
            for v in [paper, orientation, proofing] as [NSView] {
                v.translatesAutoresizingMaskIntoConstraints = false
                v.widthAnchor.constraint(equalToConstant: 132).isActive = true
            }
        }
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 10
        stack.edgeInsets = NSEdgeInsets(top: 8, left: Inspector42.inset, bottom: 16, right: Inspector42.inset)

        let flipped = Flipped()
        stack.translatesAutoresizingMaskIntoConstraints = false
        flipped.translatesAutoresizingMaskIntoConstraints = false
        flipped.addSubview(stack)
        let scroll = NSScrollView()
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.documentView = flipped
        scroll.translatesAutoresizingMaskIntoConstraints = false
        addSubview(scroll)
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: topAnchor), scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor), scroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            flipped.widthAnchor.constraint(equalTo: scroll.contentView.widthAnchor),
            stack.topAnchor.constraint(equalTo: flipped.topAnchor), stack.bottomAnchor.constraint(equalTo: flipped.bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: flipped.leadingAnchor), stack.trailingAnchor.constraint(equalTo: flipped.trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    private final class Flipped: NSView { override var isFlipped: Bool { true } }

    // MARK: - Building

    private func link(_ title: String, _ action: Selector) -> NSButton {
        let b = NSButton(title: title, target: nil, action: action)
        b.isBordered = false
        b.contentTintColor = .linkColor
        b.font = .systemFont(ofSize: 12)
        return b
    }

    /// Field + stepper + unit; the field accepts a comma or a point as the decimal separator.
    private func measure(_ f: NSTextField, unit: String, step: Double, min: Double = 0, max: Double) -> [NSView] {
        f.alignment = .right
        f.delegate = self
        f.translatesAutoresizingMaskIntoConstraints = false
        f.widthAnchor.constraint(equalToConstant: 52).isActive = true
        let s = NSStepper()
        s.minValue = min
        s.maxValue = max
        s.increment = step
        s.valueWraps = false
        s.target = self
        s.action = #selector(stepped(_:))
        steppers[ObjectIdentifier(f)] = s
        let u = NSTextField(labelWithString: unit)
        u.font = .systemFont(ofSize: 11)
        u.textColor = .tertiaryLabelColor
        return [f, s, u]
    }

    private func grid(_ rows: [(String, [NSView])]) -> NSGridView {
        let g = NSGridView(views: rows.map { r -> [NSView] in
            let l = NSTextField(labelWithString: r.0.trimmingCharacters(in: CharacterSet(charactersIn: ":：")))
            l.font = .systemFont(ofSize: 12)
            l.textColor = .secondaryLabelColor
            let stack = NSStackView(views: r.1)
            stack.spacing = 4
            return [l, stack]
        })
        g.rowSpacing = 8
        g.columnSpacing = 8
        g.column(at: 0).width = 104
        g.rowAlignment = .none
        for i in 0..<g.numberOfRows { g.row(at: i).yPlacement = .center }
        return g
    }

    // MARK: - State

    private var paragraph: NSParagraphStyle {
        (editor?.currentAttributes[.paragraphStyle] as? NSParagraphStyle) ?? .default
    }

    private func show(_ value: CGFloat, in f: NSTextField, digits: Int) {
        let s = LocalizedDecimal.string(Double(value), fractionDigits: digits)
        f.stringValue = s
        shown[ObjectIdentifier(f)] = s
        steppers[ObjectIdentifier(f)]?.doubleValue = Double(value)
    }

    /// Reads the selection's paragraph and the current section's page setup.
    func sync() {
        guard let editor, !isHidden else { return }
        syncing = true
        defer { syncing = false }
        let p = paragraph
        alignment.selectedSegment = [NSTextAlignment.center: 1, .right: 2, .justified: 3][p.alignment] ?? 0
        let exact = p.minimumLineHeight > 0 && p.minimumLineHeight == p.maximumLineHeight
        let multiple = p.lineHeightMultiple == 0 ? 1 : p.lineHeightMultiple
        if exact {
            lineSpacing.selectItem(at: -1)
            lineSpacing.setTitle(LocalizedDecimal.string(Double(p.minimumLineHeight), fractionDigits: 0) + " " + L("pt"))
        } else if let i = Self.multiples.firstIndex(where: { abs($0 - multiple) < 0.01 }) {
            lineSpacing.selectItem(at: i)
        } else {
            lineSpacing.selectItem(at: -1)
            lineSpacing.setTitle(LocalizedDecimal.string(Double(multiple), fractionDigits: 2))
        }
        show(p.paragraphSpacingBefore, in: before, digits: 0)
        show(p.paragraphSpacing, in: after, digits: 0)
        let k = DocRuler.cm
        show(p.headIndent / k, in: left, digits: 2)
        show((p.tailIndent < 0 ? -p.tailIndent : 0) / k, in: right, digits: 2)
        show((p.firstLineHeadIndent - p.headIndent) / k, in: first, digits: 2)

        let setup = editor.currentSetup
        orientation.selectedSegment = setup.isLandscape ? 1 : 0
        if let i = editor.currentMarginPreset() { margins.selectItem(at: i) } else {
            margins.selectItem(at: -1)
            margins.setTitle(L("Custom"))
        }
        columns.selectedSegment = max(0, min(2, setup.columns - 1))
        guard part == .document else { return }
        let portrait = NSSize(width: min(setup.size.width, setup.size.height), height: max(setup.size.width, setup.size.height))
        if let i = DocWindowController.papers.firstIndex(where: { abs($0.1.width - portrait.width) < 2 && abs($0.1.height - portrait.height) < 2 }) {
            paper.selectItem(at: i)
        } else {
            paper.selectItem(at: -1)
            paper.setTitle(L("Custom") + " · " + DocWindowController.pageMeasurementText(portrait.width) + " × "
                           + DocWindowController.pageMeasurementText(portrait.height) + " " + L("cm"))
        }
        show(setup.margins.top / k, in: top, digits: 2)
        show(setup.margins.bottom / k, in: bottom, digits: 2)
        show(setup.margins.left / k, in: leftMargin, digits: 2)
        show(setup.margins.right / k, in: rightMargin, digits: 2)
        show(setup.columnSpacing / k, in: gap, digits: 2)
        diagram.setup = setup
        pageNumbers.state = editor.hasPageNumbers ? .on : .off
        differentFirst.state = setup.effectiveHeaderFooter.differentFirst ? .on : .off
        track.state = editor.isTrackingChanges ? .on : .off
        editor.fillProofingMenu(proofing)
    }

    /// Puts the cursor in a margin field (a double click on the ruler at that margin).
    func focusMargin(_ edge: NSRectEdge) {
        let f: NSTextField = [NSRectEdge.minY: top, .maxY: bottom, .minX: leftMargin, .maxX: rightMargin][edge] ?? top
        window?.makeFirstResponder(f)
        f.selectText(nil)
    }

    // MARK: - Actions

    private func parse(_ f: NSTextField) -> CGFloat? {
        Double(f.stringValue.replacingOccurrences(of: ",", with: ".").replacingOccurrences(of: "−", with: "-")
            .trimmingCharacters(in: .whitespaces)).map { CGFloat($0) }
    }

    private func applyParagraph(_ name: String, _ transform: (NSMutableParagraphStyle) -> Void) {
        guard let editor else { return }
        editor.applyParagraph(transform)
        editor.activeTextView.undoManager?.setActionName(name)
        editor.syncRuler()
        sync()
    }

    @objc private func alignmentChanged() {
        guard !syncing else { return }
        let a: NSTextAlignment = [.left, .center, .right, .justified][max(0, alignment.selectedSegment)]
        applyParagraph(L("Alignment")) { $0.alignment = a }
    }

    @objc private func lineSpacingChanged() {
        guard !syncing, lineSpacing.indexOfSelectedItem >= 0 else { return }
        let m = Self.multiples[lineSpacing.indexOfSelectedItem]
        applyParagraph(L("Line Spacing")) {
            $0.lineHeightMultiple = m
            $0.minimumLineHeight = 0
            $0.maximumLineHeight = 0
        }
    }

    @objc private func stepped(_ s: NSStepper) {
        guard let (id, _) = steppers.first(where: { $0.value === s }),
              let f = [before, after, left, right, first, top, bottom, leftMargin, rightMargin, gap].first(where: { ObjectIdentifier($0) == id }) else { return }
        f.stringValue = LocalizedDecimal.string(s.doubleValue, fractionDigits: f === before || f === after ? 0 : 2)
        commit(f)
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        if let f = obj.object as? NSTextField { commit(f) }
    }

    /// Applies one edited measurement; untouched fields never create an undo step.
    private func commit(_ f: NSTextField) {
        guard !syncing, f.stringValue != shown[ObjectIdentifier(f)] else { return }
        guard let v = parse(f) else { sync(); return }
        let k = DocRuler.cm
        switch f {
        case before: applyParagraph(L("Spacing")) { $0.paragraphSpacingBefore = max(0, v) }
        case after: applyParagraph(L("Spacing")) { $0.paragraphSpacing = max(0, v) }
        case left:
            applyParagraph(L("Indent")) {
                let offset = $0.firstLineHeadIndent - $0.headIndent
                $0.headIndent = max(0, v * k)
                $0.firstLineHeadIndent = max(0, $0.headIndent + offset)
            }
        case right: applyParagraph(L("Indent")) { $0.tailIndent = -max(0, v * k) }
        case first: applyParagraph(L("Indent")) { $0.firstLineHeadIndent = max(0, $0.headIndent + v * k) }
        case gap:
            if editor?.changeSetup(L("Column Spacing"), { $0.columnSpacing = max(0, v * k) }) != true { NSSound.beep() }
            sync()
        case top, bottom, leftMargin, rightMargin:
            let points = max(0, v * k)
            let ok = editor?.changeSetup(L("Margins")) {
                switch f {
                case top: $0.margins.top = points
                case bottom: $0.margins.bottom = points
                case leftMargin: $0.margins.left = points
                default: $0.margins.right = points
                }
            } ?? false
            if !ok { NSSound.beep() }
            sync()
        default: break
        }
    }

    private func send(_ action: (DocWindowController) -> (Any?) -> Void, tag: Int) {
        guard let editor else { return }
        let item = NSMenuItem()
        item.tag = tag
        action(editor)(item)
        sync()
    }

    @objc private func orientationChanged() {
        guard !syncing else { return }
        send(DocWindowController.orientationAction, tag: orientation.selectedSegment)
    }

    @objc private func marginsChanged() {
        guard !syncing else { return }
        let i = margins.indexOfSelectedItem
        if i < DocWindowController.marginPresets.count {
            send(DocWindowController.marginPresetAction, tag: i)
        } else {
            sync()
            focusMargin(.minY)
        }
    }

    @objc private func paperChanged() {
        guard !syncing, let editor, paper.indexOfSelectedItem >= 0 else { return }
        let size = DocWindowController.papers[paper.indexOfSelectedItem].1
        let landscape = editor.currentSetup.isLandscape
        editor.changeSetup(L("Paper Size")) { $0.size = landscape ? NSSize(width: size.height, height: size.width) : size }
        sync()
    }

    @objc private func pageNumbersChanged() {
        guard !syncing, let editor else { return }
        if (pageNumbers.state == .on) != editor.hasPageNumbers { editor.togglePageNumbersAction(nil) }
        sync()
    }

    @objc private func differentFirstChanged() {
        guard !syncing, let editor else { return }
        editor.setDifferentFirstPage(differentFirst.state == .on)
        sync()
    }

    @objc private func trackChanged() {
        guard !syncing, let editor else { return }
        if (track.state == .on) != editor.isTrackingChanges { editor.toggleTrackChangesAction(nil) }
        sync()
    }

    @objc private func proofingChanged() {
        guard !syncing, let editor else { return }
        editor.setProofingLanguage(proofing.selectedItem?.representedObject as? String)
        sync()
    }

    @objc private func columnsChanged() {
        guard !syncing else { return }
        send(DocWindowController.columnsAction, tag: columns.selectedSegment)
    }
}

/// Small page picture in the Document tab: the page in its orientation, the text area inside its margins.
final class MarginDiagram: NSView {
    var setup = PageSetup() { didSet { needsDisplay = true } }
    override var intrinsicContentSize: NSSize { NSSize(width: 64, height: 84) }

    override func draw(_ dirtyRect: NSRect) {
        let size = setup.size
        let scale = min((bounds.width - 4) / max(1, size.width), (bounds.height - 4) / max(1, size.height))
        let w = size.width * scale, h = size.height * scale
        let page = NSRect(x: (bounds.width - w) / 2, y: (bounds.height - h) / 2, width: w, height: h)
        NSColor.separatorColor.setFill()
        page.fill()
        NSColor.white.setFill()
        page.insetBy(dx: 0.5, dy: 0.5).fill()
        let m = setup.margins
        let text = NSRect(x: page.minX + m.left * scale, y: page.minY + m.bottom * scale,
                          width: max(1, w - (m.left + m.right) * scale), height: max(1, h - (m.top + m.bottom) * scale))
        NSColor.controlAccentColor.withAlphaComponent(0.18).setFill()
        text.fill()
        NSColor.controlAccentColor.withAlphaComponent(0.6).setStroke()
        let path = NSBezierPath(rect: text.insetBy(dx: 0.5, dy: 0.5))
        path.lineWidth = 1
        path.setLineDash([2, 2], count: 2, phase: 0)
        path.stroke()
    }
}
