import AppKit
import Shared

/// Right inspector: Brush (presets, palette, recent colours) | Document (canvas size with anchor, background).
final class PaintInspector: NSViewController {
    weak var owner: PaintWindowController?
    let tabs = InspectorTabs([L("Brush"), L("Document")])
    private let brushPane = NSStackView()
    private let documentPane = NSStackView()
    private let recentRow = NSStackView()
    private let paletteGrid = NSStackView()
    let widthField = NSTextField()
    let heightField = NSTextField()
    private var anchorButtons: [NSButton] = []
    private(set) var anchor = CGPoint(x: 0.5, y: 0.5)
    let backgroundPopUp = NSPopUpButton(frame: .zero, pullsDown: false)
    let backgroundColor = ColorButton(symbol: "square.fill", toolTip: L("Background colour"), color: .white, allowsNone: false)

    /// 24 fixed colours: greys, vivid tones and darker/lighter variants.
    static let palette: [String] = [
        "000000", "404040", "808080", "BFBFBF", "E6E6E6", "FFFFFF",
        "E53935", "FB8C00", "FDD835", "43A047", "1E88E5", "8E24AA",
        "B71C1C", "E65100", "F9A825", "1B5E20", "0D47A1", "4A148C",
        "F8BBD0", "FFE0B2", "FFF9C4", "C8E6C9", "BBDEFB", "795548",
    ]

    override func loadView() {
        let root = NSView()
        root.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.inspector")
        tabs.onChange = { [weak self] i in self?.show(i) }
        let below = tabs.pin(in: root)

        // Brush pane
        let presets = NSStackView()
        presets.orientation = .vertical
        presets.alignment = .leading
        presets.spacing = 2
        for preset in BrushPreset.allCases {
            let b = NSButton(title: preset.title, target: self, action: #selector(presetChosen(_:)))
            b.bezelStyle = .accessoryBarAction
            b.tag = preset.rawValue
            b.alignment = .left
            b.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.preset.\(preset.rawValue)")
            presets.addArrangedSubview(b)
        }
        paletteGrid.orientation = .vertical
        paletteGrid.spacing = 6
        paletteGrid.alignment = .leading
        for row in stride(from: 0, to: Self.palette.count, by: 6) {
            let line = NSStackView(views: Self.palette[row..<min(row + 6, Self.palette.count)].map { hex in
                swatch(PaintColor.color(hex: hex) ?? .black)
            })
            line.spacing = 6
            paletteGrid.addArrangedSubview(line)
        }
        paletteGrid.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.palette")
        recentRow.spacing = 6
        recentRow.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.recentColours")
        configure(brushPane, [Inspector42.header(L("Presets")), presets, Inspector42.header(L("Colours")), paletteGrid,
                              Inspector42.header(L("Recent colours")), recentRow])

        // Document pane
        for (field, id, tip) in [(widthField, "width", L("Width in pixels")), (heightField, "height", L("Height in pixels"))] {
            field.alignment = .right
            field.controlSize = .small
            field.font = .monospacedDigitSystemFont(ofSize: 12, weight: .regular)
            field.toolTip = tip
            field.setAccessibilityLabel(tip)
            field.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.canvas\(id.capitalized)")
            field.widthAnchor.constraint(equalToConstant: 64).isActive = true
            let formatter = NumberFormatter()
            formatter.minimum = 1
            formatter.maximum = NSNumber(value: PaintDocument.maxSide)
            formatter.allowsFloats = false
            field.formatter = formatter
        }
        let times = NSTextField(labelWithString: "×")
        times.textColor = .secondaryLabelColor
        let px = NSTextField(labelWithString: L("px"))
        px.textColor = .secondaryLabelColor
        let sizeRow = NSStackView(views: [widthField, times, heightField, px])
        sizeRow.spacing = 6

        let anchorGrid = NSStackView()
        anchorGrid.orientation = .vertical
        anchorGrid.spacing = 2
        for y in 0..<3 {
            let line = NSStackView()
            line.spacing = 2
            for x in 0..<3 {
                let b = NSButton()
                b.bezelStyle = .accessoryBarAction
                b.setButtonType(.pushOnPushOff)
                b.imagePosition = .imageOnly
                b.tag = y * 3 + x
                b.target = self
                b.action = #selector(anchorChosen(_:))
                b.toolTip = L("Anchor")
                b.widthAnchor.constraint(equalToConstant: 22).isActive = true
                b.heightAnchor.constraint(equalToConstant: 22).isActive = true
                anchorButtons.append(b)
                line.addArrangedSubview(b)
            }
            anchorGrid.addArrangedSubview(line)
        }
        anchorGrid.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.anchor")
        updateAnchor()
        let anchorLabel = NSTextField(labelWithString: L("Anchor"))
        anchorLabel.font = .systemFont(ofSize: 11)
        anchorLabel.textColor = .secondaryLabelColor
        let apply = NSButton(title: L("Resize Canvas"), target: self, action: #selector(resizeCanvas(_:)))
        apply.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.resizeCanvas")
        apply.controlSize = .small
        apply.keyEquivalent = ""

        backgroundPopUp.addItems(withTitles: [L("White"), L("Transparent"), L("Colour")])
        backgroundPopUp.target = self
        backgroundPopUp.action = #selector(backgroundChosen(_:))
        backgroundPopUp.controlSize = .small
        backgroundPopUp.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.background")
        backgroundColor.target = self
        backgroundColor.action = #selector(backgroundColorChosen(_:))
        backgroundColor.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.backgroundColour")
        let backgroundRow = NSStackView(views: [backgroundPopUp, backgroundColor])
        backgroundRow.spacing = 6
        configure(documentPane, [Inspector42.header(L("Canvas size")), sizeRow, anchorLabel, anchorGrid, apply,
                                 Inspector42.header(L("Background")), backgroundRow])

        for pane in [brushPane, documentPane] {
            root.addSubview(pane)
            NSLayoutConstraint.activate([
                pane.topAnchor.constraint(equalTo: below, constant: 12),
                pane.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: Inspector42.inset),
                pane.trailingAnchor.constraint(lessThanOrEqualTo: root.trailingAnchor, constant: -Inspector42.inset),
            ])
        }
        view = root
        show(0)
        reloadRecents()
    }

    private func configure(_ pane: NSStackView, _ views: [NSView]) {
        pane.orientation = .vertical
        pane.alignment = .leading
        pane.spacing = 8
        pane.translatesAutoresizingMaskIntoConstraints = false
        views.forEach(pane.addArrangedSubview)
        // Extra space above each section heading after the first.
        for (i, v) in views.enumerated() where i > 0 && v.accessibilityRole() == .staticText && (v as? NSTextField)?.attributedStringValue.length ?? 0 > 0
            && ((v as? NSTextField)?.attributedStringValue.attribute(.kern, at: 0, effectiveRange: nil) != nil) {
            pane.setCustomSpacing(18, after: views[i - 1])
        }
    }

    func show(_ tab: Int) {
        tabs.selectedSegment = tab
        brushPane.isHidden = tab != 0
        documentPane.isHidden = tab != 1
        if tab == 1 { updateDocument() }
    }

    private func swatch(_ color: NSColor) -> NSView {
        let b = PaintSwatch(color: color)
        b.target = self
        b.action = #selector(swatchChosen(_:))
        return b
    }

    func reloadRecents() {
        guard isViewLoaded else { return }
        recentRow.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let recents = PaintWindowController.recentColors
        if recents.isEmpty {
            let none = NSTextField(labelWithString: L("Colours you paint with appear here."))
            none.font = .systemFont(ofSize: 11)
            none.textColor = .tertiaryLabelColor
            recentRow.addArrangedSubview(none)
        } else {
            recents.forEach { recentRow.addArrangedSubview(swatch($0)) }
        }
    }

    func updateDocument() {
        guard isViewLoaded, let doc = owner?.drawing else { return }
        widthField.integerValue = doc.width
        heightField.integerValue = doc.height
        switch doc.background {
        case .white: backgroundPopUp.selectItem(at: 0)
        case .transparent: backgroundPopUp.selectItem(at: 1)
        case .color(let c): backgroundPopUp.selectItem(at: 2); backgroundColor.color = c
        }
        backgroundColor.isEnabled = backgroundPopUp.indexOfSelectedItem == 2
    }

    private func updateAnchor() {
        for b in anchorButtons {
            let on = b.tag == Int(anchor.y * 2) * 3 + Int(anchor.x * 2)
            b.state = on ? .on : .off
            b.image = NSImage.suite(on ? "circle.fill" : "circle", L("Anchor"), pointSize: on ? 8 : 6)
        }
    }

    // MARK: Actions

    @objc private func presetChosen(_ sender: NSButton) {
        guard let preset = BrushPreset(rawValue: sender.tag) else { return }
        owner?.applyPreset(preset)
    }

    @objc private func swatchChosen(_ sender: PaintSwatch) { owner?.setColor(sender.color) }

    @objc private func anchorChosen(_ sender: NSButton) {
        anchor = CGPoint(x: CGFloat(sender.tag % 3) / 2, y: CGFloat(sender.tag / 3) / 2)
        updateAnchor()
    }

    @objc private func resizeCanvas(_ sender: Any?) {
        view.window?.makeFirstResponder(nil)
        guard let doc = owner?.drawing else { return }
        let w = widthField.integerValue, h = heightField.integerValue
        guard PaintDocument.validSize(w, h) else { NSSound.beep(); updateDocument(); return }
        doc.resizeCanvas(width: w, height: h, anchor: anchor)
        UserDefaults.standard.set([w, h], forKey: PaintWindowController.sizeKey)
    }

    @objc private func backgroundChosen(_ sender: NSPopUpButton) {
        let bg: PaintBackground
        switch sender.indexOfSelectedItem {
        case 0: bg = .white
        case 1: bg = .transparent
        default: bg = .color(backgroundColor.color ?? .white)
        }
        owner?.setBackground(bg)
    }

    @objc private func backgroundColorChosen(_ sender: ColorButton) {
        backgroundPopUp.selectItem(at: 2)
        owner?.setBackground(.color(sender.color ?? .white))
    }
}

/// A round colour swatch button.
final class PaintSwatch: NSButton {
    let color: NSColor

    init(color: NSColor) {
        self.color = color
        super.init(frame: NSRect(x: 0, y: 0, width: 26, height: 26))
        title = ""
        isBordered = false
        toolTip = "#" + PaintColor.hex(color)
        setAccessibilityLabel(toolTip)
        translatesAutoresizingMaskIntoConstraints = false
        widthAnchor.constraint(equalToConstant: 26).isActive = true
        heightAnchor.constraint(equalToConstant: 26).isActive = true
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    override func draw(_ dirtyRect: NSRect) {
        let circle = NSBezierPath(ovalIn: bounds.insetBy(dx: 3, dy: 3))
        color.setFill()
        circle.fill()
        NSColor.labelColor.withAlphaComponent(0.25).setStroke()
        circle.lineWidth = 0.5
        circle.stroke()
        if isHighlighted {
            let ring = NSBezierPath(ovalIn: bounds.insetBy(dx: 1, dy: 1))
            NSColor.controlAccentColor.setStroke()
            ring.lineWidth = 1.5
            ring.stroke()
        }
    }
}
