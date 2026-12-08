import AppKit
import Shared

/// Right-hand inspector of the vector editor: appearance (fill, stroke, width, opacity), path nodes,
/// arrangement, text size and the artboard. Changes apply at once and undo step by step.
final class VectorInspector: NSViewController, NSTextFieldDelegate {
    weak var controller: VectorWindowController?

    private let fillWell = NSColorWell(style: .minimal)
    private let fillNone = NSButton(checkboxWithTitle: L("None"), target: nil, action: nil)
    private let strokeWell = NSColorWell(style: .minimal)
    private let strokeNone = NSButton(checkboxWithTitle: L("None"), target: nil, action: nil)
    private let widthField = NSTextField()
    private let widthStepper = NSStepper()
    private let opacitySlider = NSSlider(value: 100, minValue: 0, maxValue: 100, target: nil, action: nil)
    private let opacityLabel = NSTextField(labelWithString: "100%")
    private let nodeKind = NSSegmentedControl(labels: [L("Corner"), L("Smooth")], trackingMode: .selectOne, target: nil, action: nil)
    private let addNode = NSButton(title: L("Add Node"), target: nil, action: nil)
    private let deleteNode = NSButton(title: L("Delete Node"), target: nil, action: nil)
    private let groupButton = NSButton(title: L("Group"), target: nil, action: nil)
    private let ungroupButton = NSButton(title: L("Ungroup"), target: nil, action: nil)
    private let forwardButton = NSButton(title: L("Bring Forward"), target: nil, action: nil)
    private let backwardButton = NSButton(title: L("Send Backward"), target: nil, action: nil)
    private let fontSizeField = NSTextField()
    private let artboardWidth = NSTextField()
    private let artboardHeight = NSTextField()
    private var pathSection: [NSView] = []
    private var textSection: [NSView] = []
    private var refreshing = false

    override func loadView() {
        let root = NSView()
        let number = NumberFormatter()
        number.minimum = 0
        number.maximumFractionDigits = 2
        for (field, id) in [(widthField, "strokeWidth"), (fontSizeField, "fontSize"), (artboardWidth, "artboardWidth"), (artboardHeight, "artboardHeight")] {
            field.formatter = number.copy() as? Formatter
            field.alignment = .right
            field.delegate = self
            field.target = self
            field.action = #selector(fieldChanged(_:))
            field.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.inspector.\(id)")
            field.translatesAutoresizingMaskIntoConstraints = false
            field.widthAnchor.constraint(equalToConstant: 64).isActive = true
        }
        widthStepper.minValue = 0
        widthStepper.maxValue = 500
        widthStepper.increment = 0.5
        widthStepper.valueWraps = false
        widthStepper.target = self
        widthStepper.action = #selector(stepperChanged(_:))
        widthStepper.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.inspector.strokeWidthStepper")

        for (well, id) in [(fillWell, "fill"), (strokeWell, "stroke")] {
            well.target = self
            well.action = #selector(colourChanged(_:))
            well.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.inspector.\(id)")
            well.translatesAutoresizingMaskIntoConstraints = false
            well.widthAnchor.constraint(equalToConstant: 44).isActive = true
        }
        fillWell.setAccessibilityLabel(L("Fill"))
        strokeWell.setAccessibilityLabel(L("Stroke"))
        for (box, id) in [(fillNone, "fillNone"), (strokeNone, "strokeNone")] {
            box.target = self
            box.action = #selector(noneChanged(_:))
            box.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.inspector.\(id)")
        }
        opacitySlider.target = self
        opacitySlider.action = #selector(opacityChanged(_:))
        opacitySlider.isContinuous = true
        opacitySlider.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.inspector.opacity")
        opacitySlider.setAccessibilityLabel(L("Opacity"))
        opacityLabel.alignment = .right
        opacityLabel.font = .monospacedDigitSystemFont(ofSize: NSFont.smallSystemFontSize, weight: .regular)
        opacityLabel.translatesAutoresizingMaskIntoConstraints = false
        opacityLabel.widthAnchor.constraint(equalToConstant: 40).isActive = true

        nodeKind.target = self
        nodeKind.action = #selector(nodeKindChanged(_:))
        nodeKind.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.inspector.nodeKind")
        for (b, sel, id) in [(addNode, #selector(addNodeAction(_:)), "addNode"), (deleteNode, #selector(deleteNodeAction(_:)), "deleteNode"),
                             (groupButton, #selector(groupAction(_:)), "group"), (ungroupButton, #selector(ungroupAction(_:)), "ungroup"),
                             (forwardButton, #selector(forwardAction(_:)), "bringForward"), (backwardButton, #selector(backwardAction(_:)), "sendBackward")] {
            b.target = self
            b.action = sel
            b.bezelStyle = .push
            b.controlSize = .small
            b.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.inspector.\(id)")
        }

        func row(_ title: String, _ views: [NSView]) -> NSView {
            let label = NSTextField(labelWithString: title)
            label.textColor = .secondaryLabelColor
            label.translatesAutoresizingMaskIntoConstraints = false
            label.widthAnchor.constraint(equalToConstant: 72).isActive = true
            let s = NSStackView(views: [label] + views)
            s.spacing = 6
            return s
        }
        func pair(_ a: NSView, _ b: NSView) -> NSView {
            let s = NSStackView(views: [a, b])
            s.distribution = .fillEqually
            s.spacing = 6
            return s
        }
        let fillRow = row(L("Fill"), [fillWell, fillNone])
        let strokeRow = row(L("Stroke"), [strokeWell, strokeNone])
        let widthRow = row(L("Width"), [widthField, widthStepper, NSTextField(labelWithString: "px")])
        let opacityRow = row(L("Opacity"), [opacitySlider, opacityLabel])
        let pathHeader = Inspector42.header(L("Path"))
        let nodeRow = row(L("Node"), [nodeKind])
        let nodeButtons = pair(addNode, deleteNode)
        pathSection = [pathHeader, nodeRow, nodeButtons]
        let textHeader = Inspector42.header(L("Text"))
        let sizeRow = row(L("Size"), [fontSizeField, NSTextField(labelWithString: "px")])
        textSection = [textHeader, sizeRow]
        let artboardRow = row(L("Size"), [artboardWidth, NSTextField(labelWithString: "×"), artboardHeight])

        let groupPair = pair(groupButton, ungroupButton), orderPair = pair(forwardButton, backwardButton)
        let stack = NSStackView(views: [
            Inspector42.header(L("Appearance")), fillRow, strokeRow, widthRow, opacityRow,
            pathHeader, nodeRow, nodeButtons,
            textHeader, sizeRow,
            Inspector42.header(L("Arrange")), groupPair, orderPair,
            Inspector42.header(L("Artboard")), artboardRow,
        ])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 8
        for header in stack.arrangedSubviews where header is NSTextField { stack.setCustomSpacing(4, after: header) }
        for v in [opacityRow, nodeButtons, sizeRow, orderPair] { stack.setCustomSpacing(18, after: v) }
        stack.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor, constant: Inspector42.top),
            stack.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: Inspector42.inset),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: root.trailingAnchor, constant: -Inspector42.inset),
            opacitySlider.widthAnchor.constraint(equalToConstant: 120),
        ])
        for v in [nodeButtons, groupPair, orderPair] {
            v.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true
            v.widthAnchor.constraint(greaterThanOrEqualToConstant: 230).isActive = true
        }
        root.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.inspector")
        view = root
    }

    // MARK: State

    private var styleSource: VObject? {
        guard let c = controller else { return nil }
        func leaf(_ o: VObject) -> VObject? { o.isGroup ? o.children.lazy.compactMap(leaf).first : o }
        for p in c.selectedPaths { if let o = c.doc.object(at: p), let l = leaf(o) { return l } }
        return nil
    }

    func refresh() {
        guard isViewLoaded, let c = controller else { return }
        refreshing = true
        defer { refreshing = false }
        let source = styleSource
        let fill = source.map { $0.fill } ?? c.defaultFill
        let stroke = source.map { $0.stroke } ?? c.defaultStroke
        let width = source?.strokeWidth ?? c.defaultStrokeWidth
        fillNone.state = fill == nil ? .on : .off
        strokeNone.state = stroke == nil ? .on : .off
        if let fill, !fillWell.isActive { fillWell.color = fill.ns }
        if let stroke, !strokeWell.isActive { strokeWell.color = stroke.ns }
        let isLine = source?.kind == .line
        fillWell.isEnabled = !isLine && source?.kind != .image
        fillNone.isEnabled = fillWell.isEnabled
        strokeWell.isEnabled = source?.kind != .image
        strokeNone.isEnabled = strokeWell.isEnabled
        widthField.doubleValue = Double(width)
        widthStepper.doubleValue = Double(width)
        let opacity = c.selectedPaths.first.flatMap { c.doc.object(at: $0)?.opacity } ?? 1
        opacitySlider.doubleValue = Double(opacity * 100)
        opacitySlider.isEnabled = !c.selection.isEmpty
        opacityLabel.stringValue = "\(Int((opacity * 100).rounded()))%"

        let single = c.selection.count == 1 ? c.selectedPaths.first.flatMap { c.doc.object(at: $0) } : nil
        let editsNodes = single?.subpaths != nil && (c.canvas.tool == .direct || c.canvas.tool == .pen)
        pathSection.forEach { $0.isHidden = !editsNodes }
        if editsNodes, let subs = single?.subpaths {
            let nodes = c.nodeSelection.compactMap { r in subs.indices.contains(r.sub) && subs[r.sub].nodes.indices.contains(r.index) ? subs[r.sub].nodes[r.index] : nil }
            nodeKind.isEnabled = !nodes.isEmpty
            nodeKind.selectedSegment = nodes.isEmpty ? -1 : (nodes.allSatisfy(\.smooth) ? 1 : nodes.allSatisfy { !$0.smooth } ? 0 : -1)
            deleteNode.isEnabled = !nodes.isEmpty
            addNode.isEnabled = true
        }
        if case .text(let t) = single?.shape {
            textSection.forEach { $0.isHidden = false }
            fontSizeField.doubleValue = Double(t.fontSize)
        } else {
            textSection.forEach { $0.isHidden = true }
        }
        let paths = c.selectedPaths.filter { $0.count > 1 }
        groupButton.isEnabled = !paths.isEmpty
        ungroupButton.isEnabled = paths.contains { c.doc.object(at: $0)?.isGroup == true }
        forwardButton.isEnabled = !paths.isEmpty
        backwardButton.isEnabled = !paths.isEmpty
        if view.window?.firstResponder !== artboardWidth.currentEditor() { artboardWidth.doubleValue = Double(c.doc.artboard.width) }
        if view.window?.firstResponder !== artboardHeight.currentEditor() { artboardHeight.doubleValue = Double(c.doc.artboard.height) }
    }

    // MARK: Actions

    private func setStyle(_ name: String, coalesce: String, defaults: (VectorWindowController) -> Void, _ body: @escaping (inout VObject) -> Void) {
        guard !refreshing, let c = controller else { return }
        if c.selection.isEmpty { defaults(c); refresh(); return }
        c.applyStyle(name, coalesce: coalesce, body)
    }

    @objc private func colourChanged(_ sender: NSColorWell) {
        let colour = VColor(sender.color)
        if sender === fillWell {
            setStyle(L("Change Fill"), coalesce: "fill", defaults: { $0.defaultFill = colour }) { o in if o.kind != .line && o.kind != .image { o.fill = colour } }
        } else {
            setStyle(L("Change Stroke"), coalesce: "stroke", defaults: { $0.defaultStroke = colour }) { o in
                if o.kind != .image { o.stroke = colour; if o.strokeWidth <= 0 { o.strokeWidth = 1 } }
            }
        }
    }

    @objc private func noneChanged(_ sender: NSButton) {
        let none = sender.state == .on
        if sender === fillNone {
            let colour: VColor? = none ? nil : VColor(fillWell.color)
            setStyle(L("Change Fill"), coalesce: "fillNone", defaults: { $0.defaultFill = colour }) { o in if o.kind != .line && o.kind != .image { o.fill = colour } }
        } else {
            let colour: VColor? = none ? nil : VColor(strokeWell.color)
            setStyle(L("Change Stroke"), coalesce: "strokeNone", defaults: { $0.defaultStroke = colour }) { o in if o.kind != .image { o.stroke = colour } }
        }
    }

    private func setWidth(_ w: CGFloat) {
        let width = max(0, min(500, w))
        setStyle(L("Change Stroke Width"), coalesce: "width", defaults: { $0.defaultStrokeWidth = width }) { o in o.strokeWidth = width }
    }

    @objc private func stepperChanged(_ sender: NSStepper) { setWidth(CGFloat(sender.doubleValue)) }

    @objc private func fieldChanged(_ sender: NSTextField) {
        guard !refreshing, let c = controller else { return }
        let v = CGFloat(sender.doubleValue)
        switch sender {
        case widthField: setWidth(v)
        case fontSizeField:
            guard v > 0 else { refresh(); return }
            c.applyStyle(L("Change Font Size")) { o in if case .text(var t) = o.shape { t.fontSize = min(2000, v); o.shape = .text(t) } }
        case artboardWidth, artboardHeight:
            guard v >= 1, v <= 100_000 else { refresh(); return }
            var r = c.doc.artboard
            if sender === artboardWidth { r.size.width = v } else { r.size.height = v }
            c.setArtboard(r)
        default: break
        }
    }

    @objc private func opacityChanged(_ sender: NSSlider) {
        guard !refreshing, let c = controller, !c.selection.isEmpty else { return }
        let value = CGFloat(sender.doubleValue / 100)
        opacityLabel.stringValue = "\(Int(sender.doubleValue.rounded()))%"
        let ids = c.selection
        c.commit(L("Change Opacity"), coalesce: "opacity") { d in for id in ids { d.modify(id) { $0.opacity = value } } }
    }

    @objc private func nodeKindChanged(_ sender: NSSegmentedControl) { controller?.setNodesSmooth(sender.selectedSegment == 1) }
    @objc private func addNodeAction(_ sender: Any?) { controller?.addNode() }
    @objc private func deleteNodeAction(_ sender: Any?) { controller?.deleteNodes() }
    @objc private func groupAction(_ sender: Any?) { controller?.group() }
    @objc private func ungroupAction(_ sender: Any?) { controller?.ungroup() }
    @objc private func forwardAction(_ sender: Any?) { controller?.arrange(1) }
    @objc private func backwardAction(_ sender: Any?) { controller?.arrange(-1) }
}
