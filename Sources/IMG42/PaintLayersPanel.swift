import AppKit
import Shared

/// Left sidebar: the layer stack (top layer first) with eye and lock toggles, drag to reorder, thumbnails,
/// the active layer's opacity and blend mode, and add / duplicate / delete buttons.
final class PaintLayersPanel: NSViewController, NSTableViewDataSource, NSTableViewDelegate, NSTextFieldDelegate {
    weak var owner: PaintWindowController?
    let table = NSTableView()
    let opacitySlider = NSSlider(value: 100, minValue: 0, maxValue: 100, target: nil, action: nil)
    let opacityValue = NSTextField(labelWithString: "100 %")
    let blendPopUp = NSPopUpButton(frame: .zero, pullsDown: false)
    private let addButton = NSButton()
    private let duplicateButton = NSButton()
    private let deleteButton = NSButton()
    private static let rowType = NSPasteboard.PasteboardType("org.off42.img42.paint-layer-row")
    private var thumbnails: [UUID: NSImage] = [:]

    var document: PaintDocument? { owner?.drawing }

    override func loadView() {
        let root = NSView()
        root.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.layers")

        let column = NSTableColumn(identifier: .init("layer"))
        column.resizingMask = .autoresizingMask
        table.addTableColumn(column)
        table.headerView = nil
        table.rowHeight = 44
        table.style = .sourceList
        table.dataSource = self
        table.delegate = self
        table.allowsEmptySelection = false
        table.registerForDraggedTypes([Self.rowType])
        table.setDraggingSourceOperationMask(.move, forLocal: true)
        table.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.layerList")
        table.setAccessibilityLabel(L("Layers"))
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.autohidesScrollers = true

        opacitySlider.target = self
        opacitySlider.action = #selector(opacityChanged(_:))
        opacitySlider.isContinuous = true
        opacitySlider.controlSize = .small
        opacitySlider.toolTip = L("Layer opacity")
        opacitySlider.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.layerOpacity")
        opacityValue.font = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        opacityValue.textColor = .secondaryLabelColor
        opacityValue.alignment = .right
        opacityValue.widthAnchor.constraint(equalToConstant: 40).isActive = true
        blendPopUp.addItems(withTitles: PaintBlend.allCases.map(\.title))
        blendPopUp.controlSize = .small
        blendPopUp.font = .systemFont(ofSize: 11)
        blendPopUp.target = self
        blendPopUp.action = #selector(blendChanged(_:))
        blendPopUp.toolTip = L("Blend mode")
        blendPopUp.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.layerBlend")

        let opacityLabel = NSTextField(labelWithString: L("Opacity"))
        opacityLabel.font = .systemFont(ofSize: 11)
        let opacityRow = NSStackView(views: [opacityLabel, opacitySlider, opacityValue])
        opacityRow.spacing = 6
        let blendLabel = NSTextField(labelWithString: L("Blend"))
        blendLabel.font = .systemFont(ofSize: 11)
        let blendRow = NSStackView(views: [blendLabel, blendPopUp])
        blendRow.spacing = 6

        for (button, symbol, tip, action, id) in [
            (addButton, "plus", L("Add Layer"), #selector(PaintWindowController.addLayerAction(_:)), "add"),
            (duplicateButton, "plus.square.on.square", L("Duplicate Layer"), #selector(PaintWindowController.duplicateLayerAction(_:)), "duplicate"),
            (deleteButton, "trash", L("Delete Layer"), #selector(PaintWindowController.deleteLayerAction(_:)), "delete"),
        ] {
            button.bezelStyle = .accessoryBarAction
            button.isBordered = false
            button.image = NSImage.suite(symbol, tip, pointSize: 12)
            button.imagePosition = .imageOnly
            button.toolTip = tip
            button.action = action
            button.target = nil
            button.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.layer.\(id)")
        }
        let buttons = NSStackView(views: [addButton, duplicateButton, NSView(), deleteButton])
        buttons.spacing = 4

        let header = Inspector42.header(L("Layers"))
        let stack = NSStackView(views: [header, scroll, opacityRow, blendRow, buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 8
        stack.edgeInsets = NSEdgeInsets(top: 12, left: 10, bottom: 10, right: 10)
        stack.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(stack)
        for v in [scroll, opacityRow, blendRow, buttons] {
            v.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -20).isActive = true
        }
        scroll.setContentHuggingPriority(.defaultLow, for: .vertical)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            stack.topAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor),
            stack.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            scroll.heightAnchor.constraint(greaterThanOrEqualToConstant: 120),
        ])
        view = root
    }

    // MARK: Refresh

    private func row(forLayer index: Int) -> Int { (document?.layers.count ?? 0) - 1 - index }
    private func layerIndex(forRow row: Int) -> Int { (document?.layers.count ?? 0) - 1 - row }

    /// Rebuilds rows (structure changed) and thumbnails.
    func reload() {
        guard isViewLoaded, let document else { return }
        thumbnails.removeAll()
        table.reloadData()
        table.selectRowIndexes([row(forLayer: document.activeIndex)], byExtendingSelection: false)
        updateControls()
    }

    /// Refreshes the active layer's thumbnail (after a stroke).
    func refreshThumbnail(_ layer: PaintLayer?) {
        guard isViewLoaded, let document, let layer, let i = document.layers.firstIndex(where: { $0 === layer }) else { return }
        thumbnails[layer.id] = nil
        table.reloadData(forRowIndexes: [row(forLayer: i)], columnIndexes: [0])
    }

    func updateControls() {
        guard let layer = document?.active else { return }
        opacitySlider.doubleValue = Double(layer.opacity * 100)
        opacityValue.stringValue = "\(Int((layer.opacity * 100).rounded())) %"
        blendPopUp.selectItem(at: PaintBlend.allCases.firstIndex(of: layer.blend) ?? 0)
        deleteButton.isEnabled = (document?.layers.count ?? 0) > 1
    }

    // MARK: Table

    func numberOfRows(in tableView: NSTableView) -> Int { document?.layers.count ?? 0 }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard let document, document.layers.indices.contains(layerIndex(forRow: row)) else { return nil }
        let layer = document.layers[layerIndex(forRow: row)]
        let cell = LayerCell()
        cell.thumbnail.image = thumbnails[layer.id] ?? {
            let t = layer.thumbnail(side: 34)
            thumbnails[layer.id] = t
            return t
        }()
        cell.name.stringValue = layer.name
        cell.name.delegate = self
        cell.name.tag = layerIndex(forRow: row)
        cell.eye.image = NSImage.suite(layer.visible ? "eye" : "eye.slash", layer.visible ? L("Hide layer") : L("Show layer"), pointSize: 11)
        cell.eye.toolTip = layer.visible ? L("Hide layer") : L("Show layer")
        cell.eye.tag = layerIndex(forRow: row)
        cell.eye.target = self
        cell.eye.action = #selector(toggleVisible(_:))
        cell.lock.image = NSImage.suite(layer.locked ? "lock.fill" : "lock", layer.locked ? L("Unlock layer") : L("Lock layer"), pointSize: 11)
        cell.lock.alphaValue = layer.locked ? 1 : 0.35
        cell.lock.toolTip = layer.locked ? L("Unlock layer") : L("Lock layer")
        cell.lock.tag = layerIndex(forRow: row)
        cell.lock.target = self
        cell.lock.action = #selector(toggleLocked(_:))
        cell.name.textColor = layer.visible ? .labelColor : .tertiaryLabelColor
        return cell
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        guard let document, table.selectedRow >= 0 else { return }
        let i = layerIndex(forRow: table.selectedRow)
        if document.layers.indices.contains(i), i != document.activeIndex {
            document.activeIndex = i
            updateControls()
        }
    }

    func tableView(_ tableView: NSTableView, pasteboardWriterForRow row: Int) -> NSPasteboardWriting? {
        let item = NSPasteboardItem()
        item.setString(String(row), forType: Self.rowType)
        return item
    }

    func tableView(_ tableView: NSTableView, validateDrop info: NSDraggingInfo, proposedRow row: Int,
                   proposedDropOperation op: NSTableView.DropOperation) -> NSDragOperation {
        if op == .on { tableView.setDropRow(row, dropOperation: .above) }
        return info.draggingSource as? NSTableView === tableView ? .move : []
    }

    func tableView(_ tableView: NSTableView, acceptDrop info: NSDraggingInfo, row: Int, dropOperation: NSTableView.DropOperation) -> Bool {
        guard let document, let item = info.draggingPasteboard.pasteboardItems?.first,
              let s = item.string(forType: Self.rowType), let from = Int(s) else { return false }
        // Rows are top-first; `row` is the gap above which the layer lands.
        let targetRow = from < row ? row - 1 : row
        let fromIndex = layerIndex(forRow: from), toIndex = layerIndex(forRow: targetRow)
        guard fromIndex != toIndex else { return false }
        document.moveLayer(from: fromIndex, to: toIndex)
        return true
    }

    // MARK: Actions

    @objc private func toggleVisible(_ sender: NSButton) {
        guard let document, document.layers.indices.contains(sender.tag) else { return }
        let layer = document.layers[sender.tag]
        document.change(layer.visible ? L("Hide Layer") : L("Show Layer")) { layer.visible.toggle() }
    }

    @objc private func toggleLocked(_ sender: NSButton) {
        guard let document, document.layers.indices.contains(sender.tag) else { return }
        let layer = document.layers[sender.tag]
        document.change(layer.locked ? L("Unlock Layer") : L("Lock Layer")) { layer.locked.toggle() }
    }

    private var opacityBefore: PaintDocument.State?

    @objc private func opacityChanged(_ sender: NSSlider) {
        guard let document, let layer = document.active else { return }
        let value = CGFloat(sender.doubleValue / 100)
        let ending = NSApp.currentEvent?.type == .leftMouseUp || NSApp.currentEvent?.type == .keyDown || NSApp.currentEvent == nil
        // Live while dragging; one undo step when the drag ends.
        if opacityBefore == nil { opacityBefore = document.state() }
        layer.opacity = value
        opacityValue.stringValue = "\(Int(sender.doubleValue.rounded())) %"
        owner?.documentChanged(nil, structural: false)
        if ending, let before = opacityBefore {
            opacityBefore = nil
            let after = value
            layer.opacity = before.props[document.layers.firstIndex { $0 === layer } ?? 0].opacity
            document.change(L("Layer Opacity")) { layer.opacity = after }
        }
    }

    @objc private func blendChanged(_ sender: NSPopUpButton) {
        guard let document, let layer = document.active, PaintBlend.allCases.indices.contains(sender.indexOfSelectedItem) else { return }
        let blend = PaintBlend.allCases[sender.indexOfSelectedItem]
        guard blend != layer.blend else { return }
        document.change(L("Blend Mode")) { layer.blend = blend }
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        guard let field = obj.object as? NSTextField, let document, document.layers.indices.contains(field.tag) else { return }
        let layer = document.layers[field.tag]
        let name = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty, name != layer.name else { field.stringValue = layer.name; return }
        document.change(L("Rename Layer")) { layer.name = name }
    }
}

private final class LayerCell: NSTableCellView {
    let thumbnail = NSImageView()
    let name = NSTextField()
    let eye = NSButton()
    let lock = NSButton()

    init() {
        super.init(frame: .zero)
        thumbnail.imageScaling = .scaleProportionallyUpOrDown
        thumbnail.wantsLayer = true
        thumbnail.layer?.borderWidth = 0.5
        thumbnail.layer?.borderColor = NSColor.separatorColor.cgColor
        name.isBordered = false
        name.drawsBackground = false
        name.isEditable = true
        name.font = .systemFont(ofSize: 12)
        name.lineBreakMode = .byTruncatingTail
        name.cell?.usesSingleLineMode = true
        name.setAccessibilityLabel(L("Layer name"))
        for b in [eye, lock] {
            b.isBordered = false
            b.bezelStyle = .accessoryBarAction
            b.imagePosition = .imageOnly
            b.widthAnchor.constraint(equalToConstant: 20).isActive = true
        }
        eye.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.layer.visible")
        lock.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.layer.lock")
        textField = name
        imageView = thumbnail
        let stack = NSStackView(views: [eye, thumbnail, name, lock])
        stack.spacing = 6
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            thumbnail.widthAnchor.constraint(equalToConstant: 34), thumbnail.heightAnchor.constraint(equalToConstant: 34),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 2),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -2),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        name.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    }

    required init?(coder: NSCoder) { fatalError("not supported") }
}
