import AppKit
import ImageIO
import Shared
import UniformTypeIdentifiers

/// Commands of the drawing window (menus are wired by the app; the strip and sidebar use them directly).
enum PaintCmd {
    typealias P = PaintWindowController
    static func tool(_ t: PaintTool) -> Command {
        Command(t.title, #selector(P.selectPaintToolAction(_:)), symbol: t.symbol, tag: t.rawValue,
                toolTip: "\(t.title) (\(t.key.uppercased()))")
    }
    static let addLayer = Command(L("New Layer"), #selector(P.addLayerAction(_:)), symbol: "plus", toolTip: L("Add Layer"))
    static let duplicateLayer = Command(L("Duplicate Layer"), #selector(P.duplicateLayerAction(_:)), symbol: "plus.square.on.square")
    static let deleteLayer = Command(L("Delete Layer"), #selector(P.deleteLayerAction(_:)), symbol: "trash")
    static let clearLayer = Command(L("Clear Layer"), #selector(P.clearLayerAction(_:)), symbol: "eraser")
    static let inspector = Command(L("Inspector"), #selector(P.toggleInspectorAction(_:)), symbol: "sidebar.right", toolTip: L("Inspector"))
    static let zoomIn = Command(L("Zoom In"), #selector(P.zoomInAction(_:)), symbol: "plus.magnifyingglass", shortcut: Shortcut("+"))
    static let zoomOut = Command(L("Zoom Out"), #selector(P.zoomOutAction(_:)), symbol: "minus.magnifyingglass", shortcut: Shortcut("-"))
    static let actualSize = Command(L("Actual Size"), #selector(P.actualSizeAction(_:)), symbol: "1.magnifyingglass", shortcut: Shortcut("0"))
    static let zoomToFit = Command(L("Zoom to Fit"), #selector(P.zoomToFitAction(_:)), symbol: "arrow.up.left.and.down.right.magnifyingglass")
}

enum PaintSaveFormat: Int, CaseIterable {
    case openRaster, png, jpeg, tiff

    var title: String {
        switch self {
        case .openRaster: return L("OpenRaster (layers)")
        case .png: return "PNG"
        case .jpeg: return "JPEG"
        case .tiff: return "TIFF"
        }
    }

    var type: UTType {
        switch self {
        case .openRaster: return UTType(filenameExtension: "ora", conformingTo: .image) ?? OpenRaster.type
        case .png: return .png
        case .jpeg: return .jpeg
        case .tiff: return .tiff
        }
    }

    var fileExtension: String {
        switch self {
        case .openRaster: return "ora"
        case .png: return "png"
        case .jpeg: return "jpg"
        case .tiff: return "tiff"
        }
    }

    init?(url: URL) {
        switch url.pathExtension.lowercased() {
        case "ora": self = .openRaster
        case "png": self = .png
        case "jpg", "jpeg": self = .jpeg
        case "tif", "tiff": self = .tiff
        default: return nil
        }
    }
}

/// A raster drawing window ("New Drawing"): layers sidebar, tool strip, canvas, Brush/Document inspector.
final class PaintWindowController: NSWindowController, NSWindowDelegate, NSMenuItemValidation, NSToolbarItemValidation,
                                    PaintCanvasDelegate, NSTextFieldDelegate {
    static let sizeKey = "img.newDrawingSize"
    static let recentKey = "img.paint.recentColors"
    static let defaultSize = (width: 1920, height: 1080)
    /// Open drawing windows (retained until closed).
    static private(set) var controllers: [PaintWindowController] = []

    let drawing: PaintDocument
    let undo = UndoManager()
    let canvas = PaintCanvasView()
    let scroll = NSScrollView()
    let layersPanel = PaintLayersPanel()
    let inspector = PaintInspector()
    let splitController = NSSplitViewController()
    let statusBar = StatusBar42()
    let sizeValue = StatusValue("", toolTip: L("Dimensions"))
    let positionValue = StatusValue("")
    let messageValue = StatusValue("")
    private(set) var strip: ToolStrip!
    private var toolbarController: ToolbarController!
    private var sidebarItem: NSSplitViewItem!
    private var inspectorItem: NSSplitViewItem!

    // Tool state
    private(set) var tool: PaintTool = .brush
    private var settings: [PaintTool: ToolSettings] = Dictionary(uniqueKeysWithValues: PaintTool.allCases.map { ($0, ToolSettings.defaults($0)) })
    private(set) var color: NSColor = .black
    let colorButton = ColorButton(symbol: "paintpalette", toolTip: L("Colour"), color: .black, allowsNone: false)
    let sizeStepper = SizeStepper(toolTip: L("Size"))
    private var hardnessSlider: NSSlider!
    private var opacitySlider: NSSlider!
    private var toleranceSlider: NSSlider!
    private var toolBeforeOption: PaintTool?

    // Composite and in-progress operation
    private var composite: CGContext?
    private var preview: CGContext?
    private var stroke: PaintStroke?
    private var strokeLayer: PaintLayer?
    private var strokeBefore = Data()
    private var shapeStart: CGPoint = .zero
    private var lastPaintPoint: CGPoint?
    private var textField: NSTextField?

    // File state
    private(set) var fileURL: URL?
    private(set) var fileFormat: PaintSaveFormat?
    private var changeCount = 0
    private var savedCount = 0
    var isDirty: Bool { changeCount != savedCount }

    // MARK: - Opening

    /// Opens an empty drawing at once: the pasteboard image's pixel size, else the last size used (1920 × 1080 at first),
    /// on a white background.
    @discardableResult
    static func newDrawing() -> PaintWindowController? {
        let size = pasteboardImageSize() ?? lastSize()
        guard let doc = PaintDocument(width: size.width, height: size.height, background: .white) else { return nil }
        UserDefaults.standard.set([size.width, size.height], forKey: sizeKey)
        let controller = PaintWindowController(drawing: doc)
        controller.showWindow(nil)
        return controller
    }

    /// Opens a layered OpenRaster file as a drawing.
    @discardableResult
    static func open(_ url: URL) throws -> PaintWindowController {
        let result = try PaintOpenRaster.read(url)
        guard let doc = PaintDocument(width: result.width, height: result.height, background: result.background, firstLayer: false) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        doc.load(width: result.width, height: result.height, layers: result.layers, background: result.background)
        let controller = PaintWindowController(drawing: doc)
        controller.fileURL = url
        controller.fileFormat = .openRaster
        controller.updateTitle()
        controller.showWindow(nil)
        NSDocumentController.shared.noteNewRecentDocumentURL(url)
        return controller
    }

    static func lastSize() -> (width: Int, height: Int) {
        if let saved = UserDefaults.standard.array(forKey: sizeKey) as? [Int], saved.count == 2, PaintDocument.validSize(saved[0], saved[1]) {
            return (saved[0], saved[1])
        }
        return defaultSize
    }

    static func pasteboardImageSize() -> (width: Int, height: Int)? {
        let pb = NSPasteboard.general
        guard pb.canReadObject(forClasses: [NSImage.self], options: nil),
              let image = pb.readObjects(forClasses: [NSImage.self], options: nil)?.first as? NSImage else { return nil }
        let reps = image.representations
        let w = reps.map(\.pixelsWide).max() ?? 0, h = reps.map(\.pixelsHigh).max() ?? 0
        if PaintDocument.validSize(w, h) { return (w, h) }
        if let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil), PaintDocument.validSize(cg.width, cg.height) {
            return (cg.width, cg.height)
        }
        return nil
    }

    static var recentColors: [NSColor] {
        (UserDefaults.standard.stringArray(forKey: recentKey) ?? []).compactMap { PaintColor.color(hex: $0) }
    }

    static func noteRecent(_ color: NSColor) {
        let hex = PaintColor.hex(color)
        var list = UserDefaults.standard.stringArray(forKey: recentKey) ?? []
        guard list.first != hex else { return }
        list.removeAll { $0 == hex }
        list.insert(hex, at: 0)
        UserDefaults.standard.set(Array(list.prefix(8)), forKey: recentKey)
        controllers.forEach { $0.inspector.reloadRecents() }
    }

    init(drawing: PaintDocument) {
        self.drawing = drawing
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1240, height: 820),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.minSize = NSSize(width: 760, height: 480)
        window.toolbarStyle = .unified
        window.collectionBehavior.insert(.fullScreenPrimary)
        window.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.window")
        super.init(window: window)
        window.delegate = self
        shouldCascadeWindows = true
        drawing.undoManager = undo
        drawing.onChange = { [weak self] rect in self?.documentChanged(rect, structural: rect == nil) }
        setupContent()
        setupStrip()
        toolbarController = ToolbarController(identifier: "IMG42.paint.toolbar", elements: [
            .toggleSidebar, .sidebarSeparator,
            .group(id: "paint.zoom", label: L("Zoom"), [PaintCmd.zoomOut, PaintCmd.actualSize, PaintCmd.zoomIn]),
            .flexibleSpace,
            .command(PaintCmd.addLayer),
            .command(PaintCmd.inspector),
        ])
        window.toolbar = toolbarController.toolbar
        window.addTitlebarAccessoryViewController(strip)
        window.center()
        for name in [NSNotification.Name.NSUndoManagerDidCloseUndoGroup, .NSUndoManagerDidUndoChange, .NSUndoManagerDidRedoChange] {
            NotificationCenter.default.addObserver(self, selector: #selector(undoChanged(_:)), name: name, object: undo)
        }
        NotificationCenter.default.addObserver(self, selector: #selector(magnified), name: NSScrollView.didEndLiveMagnifyNotification, object: scroll)
        rebuildComposite()
        layersPanel.reload()
        inspector.updateDocument()
        setTool(.brush)
        updateTitle()
        Self.controllers.append(self)
        DispatchQueue.main.async { [weak self] in self?.zoomInitially() }
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    deinit { NotificationCenter.default.removeObserver(self) }

    // MARK: - Layout

    private func setupContent() {
        scroll.contentView = CenteringClipView()
        scroll.documentView = canvas
        scroll.hasHorizontalScroller = true
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.allowsMagnification = true
        scroll.minMagnification = 0.02
        scroll.maxMagnification = 32
        scroll.borderType = .noBorder
        scroll.backgroundColor = Background.neutralColor
        scroll.drawsBackground = true
        scroll.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.scroll")
        canvas.delegate = self
        canvas.magnification = { [weak self] in self?.scroll.magnification ?? 1 }

        for v in [sizeValue, positionValue, messageValue] { statusBar.leading.addArrangedSubview(v) }
        statusBar.zoom.setRange(0.02, 32)
        statusBar.zoom.onChange = { [weak self] z in self?.setZoom(z) }
        statusBar.zoom.onFit = { [weak self] in self?.zoomToFitAction(nil) }

        let main = NSViewController()
        let root = NSView()
        let stack = NSStackView(views: [scroll, statusBar])
        stack.orientation = .vertical
        stack.spacing = 0
        stack.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: root.leadingAnchor), stack.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            stack.topAnchor.constraint(equalTo: root.topAnchor), stack.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            scroll.widthAnchor.constraint(equalTo: stack.widthAnchor), statusBar.widthAnchor.constraint(equalTo: stack.widthAnchor),
            statusBar.heightAnchor.constraint(equalToConstant: StatusBar42.height),
            root.widthAnchor.constraint(greaterThanOrEqualToConstant: 360), root.heightAnchor.constraint(greaterThanOrEqualToConstant: 300),
        ])
        scroll.setContentHuggingPriority(.defaultLow, for: .vertical)
        main.view = root

        layersPanel.owner = self
        inspector.owner = self
        sidebarItem = NSSplitViewItem(sidebarWithViewController: layersPanel)
        sidebarItem.minimumThickness = 200
        sidebarItem.maximumThickness = 340
        sidebarItem.canCollapse = true
        let mainItem = NSSplitViewItem(viewController: main)
        mainItem.minimumThickness = 360
        inspectorItem = NSSplitViewItem(inspectorWithViewController: inspector)
        inspectorItem.minimumThickness = Theme42.inspectorWidth
        inspectorItem.maximumThickness = 420
        inspectorItem.canCollapse = true
        splitController.splitViewItems = [sidebarItem, mainItem, inspectorItem]
        contentViewController = splitController
    }

    private func setupStrip() {
        colorButton.target = self
        colorButton.action = #selector(colorButtonChanged(_:))
        colorButton.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.colour")
        sizeStepper.steps = [1, 2, 3, 4, 5, 6, 8, 10, 12, 16, 20, 24, 32, 40, 48, 64, 80, 96, 128, 160, 200, 256, 300, 400]
        sizeStepper.target = self
        sizeStepper.action = #selector(sizeChanged(_:))
        sizeStepper.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.size")
        let hardness = stripSlider(L("Hardness"), id: "hardness", max: 100)
        let opacity = stripSlider(L("Opacity"), id: "opacity", max: 100)
        let tolerance = stripSlider(L("Tolerance"), id: "tolerance", max: 255)
        hardnessSlider = hardness.slider
        opacitySlider = opacity.slider
        toleranceSlider = tolerance.slider
        strip = ToolStrip([
            .group([PaintTool.brush, .pencil, .eraser, .fill, .eyedropper].map { .tool(PaintCmd.tool($0)) }),
            .group((PaintTool.shapes + [.text]).map { .tool(PaintCmd.tool($0)) }),
            .view(colorButton),
            .view(sizeStepper),
            .view(hardness.view),
            .view(opacity.view),
            .view(tolerance.view),
        ])
        strip.view.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.strip")
    }

    private func stripSlider(_ label: String, id: String, max: Double) -> (view: NSView, slider: NSSlider) {
        let text = NSTextField(labelWithString: label)
        text.font = .systemFont(ofSize: 11)
        text.textColor = .secondaryLabelColor
        let slider = NSSlider(value: max, minValue: 0, maxValue: max, target: self, action: #selector(sliderChanged(_:)))
        slider.controlSize = .small
        slider.toolTip = label
        slider.setAccessibilityLabel(label)
        slider.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.\(id)")
        slider.translatesAutoresizingMaskIntoConstraints = false
        slider.widthAnchor.constraint(equalToConstant: 80).isActive = true
        let stack = NSStackView(views: [text, slider])
        stack.spacing = 6
        stack.edgeInsets = NSEdgeInsets(top: 0, left: 6, bottom: 0, right: 4)
        return (stack, slider)
    }

    // MARK: - Document changes

    private func rebuildComposite() {
        let w = drawing.width, h = drawing.height
        if composite?.width != w || composite?.height != h {
            composite = PaintColor.context(w, h)
            preview = nil
            canvas.frame = NSRect(x: 0, y: 0, width: w, height: h)
        }
        canvas.composite = composite
        canvas.checkerboard = drawing.background == .transparent
        recomposite(nil)
        sizeValue.stringValue = L("%d × %d px", w, h)
    }

    /// Recomposites `rect` (all if nil) and redraws it.
    private func recomposite(_ rect: CGRect?, replacing: (layer: PaintLayer, image: CGImage)? = nil) {
        guard let composite else { return }
        drawing.composite(into: composite, rect: rect, replacing: replacing)
        if let rect { canvas.setNeedsDisplay(rect.insetBy(dx: -1, dy: -1)) } else { canvas.needsDisplay = true }
    }

    func documentChanged(_ rect: CGRect?, structural: Bool) {
        if let rect {
            recomposite(rect)
            layersPanel.table.reloadData()   // thumbnails
            layersPanel.updateControls()
            return
        }
        rebuildComposite()
        if structural {
            layersPanel.reload()
            inspector.updateDocument()
        }
    }

    @objc private func undoChanged(_ note: Notification) {
        switch note.name {
        case .NSUndoManagerDidUndoChange: changeCount -= 1
        case .NSUndoManagerDidRedoChange: changeCount += 1
        default: if !undo.isUndoing && !undo.isRedoing { changeCount += 1 }
        }
        window?.isDocumentEdited = isDirty
    }

    private func updateTitle() {
        window?.title = fileURL?.lastPathComponent ?? L("Untitled Drawing")
        window?.representedURL = fileURL
    }

    private func message(_ text: String) {
        messageValue.stringValue = text
        NSSound.beep()
    }

    // MARK: - Tools

    func setTool(_ t: PaintTool) {
        if t != .text { commitText() }
        tool = t
        strip.select(tag: t.rawValue)
        let s = settings[t] ?? .defaults(t)
        sizeStepper.value = s.size
        hardnessSlider.doubleValue = Double(s.hardness * 100)
        opacitySlider.doubleValue = Double(s.opacity * 100)
        toleranceSlider.doubleValue = Double(s.tolerance)
        var groups: Set<Int> = [0, 1, 2]
        if t.usesSize { groups.insert(3) }
        if t.usesHardness { groups.insert(4) }
        if t.usesOpacity { groups.insert(5) }
        if t.usesTolerance { groups.insert(6) }
        strip.showGroups(groups)
        messageValue.stringValue = ""
        canvas.refreshHover()
    }

    @objc func selectPaintToolAction(_ sender: Any?) {
        let tag = (sender as? NSButton)?.tag ?? (sender as? NSMenuItem)?.tag ?? 0
        if let t = PaintTool(rawValue: tag) { toolBeforeOption = nil; setTool(t) }
    }

    func applyPreset(_ preset: BrushPreset) {
        settings[preset.tool] = preset.settings
        setTool(preset.tool)
    }

    func setColor(_ c: NSColor) {
        color = c.usingColorSpace(.sRGB) ?? c
        colorButton.color = color
    }

    func setBackground(_ bg: PaintBackground) {
        guard bg != drawing.background else { return }
        drawing.change(L("Background")) { drawing.background = bg }
    }

    @objc private func colorButtonChanged(_ sender: ColorButton) { if let c = sender.color { setColor(c) } }

    @objc private func sizeChanged(_ sender: SizeStepper) {
        settings[tool]?.size = sender.value
        canvas.refreshHover()
    }

    @objc private func sliderChanged(_ sender: NSSlider) {
        switch sender {
        case hardnessSlider: settings[tool]?.hardness = CGFloat(sender.doubleValue / 100)
        case opacitySlider: settings[tool]?.opacity = CGFloat(sender.doubleValue / 100)
        case toleranceSlider: settings[tool]?.tolerance = Int(sender.doubleValue.rounded())
        default: break
        }
    }

    private func changeSize(up: Bool) {
        let steps = sizeStepper.steps, value = settings[tool]?.size ?? 1
        let next = up ? (steps.first { $0 > value + 0.01 } ?? value + 1) : (steps.last { $0 < value - 0.01 } ?? max(1, value - 1))
        settings[tool]?.size = min(400, max(1, next))
        sizeStepper.value = settings[tool]?.size ?? 1
        canvas.refreshHover()
    }

    /// The active layer if it can be painted on; otherwise explains why not.
    private func editableLayer() -> PaintLayer? {
        guard let layer = drawing.active else { return nil }
        if layer.locked { message(L("The layer is locked.")); return nil }
        if !layer.visible { message(L("The layer is hidden.")); return nil }
        return layer
    }

    private func pressure(_ event: NSEvent) -> CGFloat {
        guard event.type == .leftMouseDown || event.type == .leftMouseDragged || event.type == .tabletPoint else { return 1 }
        if event.subtype == .tabletPoint || event.type == .tabletPoint { return CGFloat(min(1, max(0.05, event.pressure))) }
        return 1
    }

    var hoverDiameter: CGFloat? {
        tool.isStroke && stroke == nil ? settings[tool]?.size : nil
    }

    // MARK: Canvas events

    func canvasMouseDown(_ p: CGPoint, event: NSEvent) {
        messageValue.stringValue = ""
        if textField != nil { commitText(); if tool == .text { return } }
        let s = settings[tool] ?? .defaults(tool)
        switch tool {
        case .eyedropper:
            pick(at: p)
        case .fill:
            guard let layer = editableLayer() else { return }
            let before = layer.snapshot()
            if let rect = PaintFill.fill(layer, x: Int(floor(p.x)), y: Int(floor(p.y)), color: color, opacity: s.opacity, tolerance: s.tolerance) {
                drawing.commitPixels(layer, before: before, rect: rect, name: L("Fill"))
                Self.noteRecent(color)
            }
        case .text:
            beginText(at: p)
        case .brush, .pencil, .eraser:
            guard let layer = editableLayer(),
                  let stroke = PaintStroke(tool: tool, settings: s, color: color, width: drawing.width, height: drawing.height) else { return }
            self.stroke = stroke
            strokeLayer = layer
            strokeBefore = layer.snapshot()
            if event.modifierFlags.contains(.shift), let last = lastPaintPoint {
                stroke.begin(at: last)
                stroke.add(p, smooth: false)
            } else {
                stroke.begin(at: p, pressure: pressure(event))
            }
            updatePreview(stroke.dirty)
        case .rectangle, .ellipse, .line, .arrow:
            guard let layer = editableLayer(),
                  let stroke = PaintStroke(tool: tool, settings: s, color: color, width: drawing.width, height: drawing.height) else { return }
            self.stroke = stroke
            strokeLayer = layer
            strokeBefore = layer.snapshot()
            shapeStart = event.modifierFlags.contains(.shift) && (tool == .line || tool == .arrow) ? (lastPaintPoint ?? p) : p
            stroke.shape(tool, from: shapeStart, to: p)
            updatePreview(stroke.dirty)
        }
    }

    func canvasMouseDragged(_ p: CGPoint, event: NSEvent) {
        positionValue.stringValue = "\(Int(floor(p.x))), \(Int(floor(p.y)))"
        if tool == .eyedropper { pick(at: p); return }
        guard let stroke else { return }
        let old = stroke.dirty
        if tool.isShape {
            let end = event.modifierFlags.contains(.shift) ? PaintStroke.constrain(tool, from: shapeStart, to: p) : p
            stroke.shape(tool, from: shapeStart, to: end)
            updatePreview(old.union(stroke.dirty))
        } else {
            stroke.add(p, pressure: pressure(event))
            updatePreview(stroke.dirty)
        }
    }

    func canvasMouseUp(_ p: CGPoint, event: NSEvent) {
        guard let stroke, let layer = strokeLayer else { return }
        if tool.isStroke {
            stroke.end(at: p, pressure: pressure(event))
        } else if tool.isShape {
            let end = event.modifierFlags.contains(.shift) ? PaintStroke.constrain(tool, from: shapeStart, to: p) : p
            let old = stroke.dirty
            stroke.shape(tool, from: shapeStart, to: end)
            recomposite(old)
        }
        finish(stroke, on: layer, name: tool.title)
        lastPaintPoint = tool.isShape ? (tool == .line || tool == .arrow ? p : nil) : p
    }

    private func finish(_ stroke: PaintStroke, on layer: PaintLayer, name: String) {
        let rect = stroke.dirty
        stroke.merge(into: layer.context)
        self.stroke = nil
        strokeLayer = nil
        if !rect.isNull {
            drawing.commitPixels(layer, before: strokeBefore, rect: rect, name: name)
            if tool != .eraser { Self.noteRecent(color) }
        }
        strokeBefore = Data()
        canvas.refreshHover()
    }

    /// Shows the active layer with the stroke merged, limited to `rect`.
    private func updatePreview(_ rect: CGRect) {
        guard let stroke, let layer = strokeLayer else { return }
        let r = PaintLayer.clip(rect.insetBy(dx: -2, dy: -2), drawing.width, drawing.height)
        guard !r.isEmpty else { return }
        if preview?.width != drawing.width || preview?.height != drawing.height { preview = PaintColor.context(drawing.width, drawing.height) }
        guard let preview, let data = preview.data else { return }
        // Copy the layer's pixels of `r` into the preview, then draw the stroke over them.
        let dst = data.assumingMemoryBound(to: UInt8.self), src = layer.bytes
        let x0 = Int(r.minX), w = Int(r.width)
        for y in Int(r.minY)..<Int(r.maxY) {
            (dst + (y * drawing.width + x0) * 4).update(from: src + (y * drawing.width + x0) * 4, count: w * 4)
        }
        stroke.merge(into: preview, rect: r)
        if let image = preview.makeImage() { recomposite(r, replacing: (layer, image)) }
    }

    private func pick(at p: CGPoint) {
        guard let composite, let c = PaintDocument.color(in: composite, x: Int(floor(p.x)), y: Int(floor(p.y))) else { return }
        setColor(c.withAlphaComponent(1))
    }

    func canvasKeyDown(_ event: NSEvent) -> Bool {
        let mods = event.modifierFlags.intersection([.command, .control, .option])
        guard mods.isEmpty, let key = event.charactersIgnoringModifiers?.lowercased() else { return false }
        switch key {
        case "[": changeSize(up: false); return true
        case "]": changeSize(up: true); return true
        case "\u{1b}": if stroke != nil { cancelStroke() }; return true
        default:
            if let t = PaintTool.allCases.first(where: { $0.key == key }) { toolBeforeOption = nil; setTool(t); return true }
            return false
        }
    }

    func canvasFlagsChanged(_ event: NSEvent) {
        let option = event.modifierFlags.contains(.option)
        if option, toolBeforeOption == nil, tool != .eyedropper, stroke == nil, textField == nil {
            toolBeforeOption = tool
            setTool(.eyedropper)
        } else if !option, let previous = toolBeforeOption {
            toolBeforeOption = nil
            setTool(previous)
        }
    }

    private func cancelStroke() {
        guard let stroke else { return }
        let rect = stroke.dirty
        self.stroke = nil
        strokeLayer = nil
        strokeBefore = Data()
        recomposite(rect)
    }

    // MARK: Text

    private func beginText(at p: CGPoint) {
        guard editableLayer() != nil else { return }
        let s = settings[.text] ?? .defaults(.text)
        let font = NSFont.systemFont(ofSize: max(4, s.size))
        let field = NSTextField(string: "")
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.font = font
        field.textColor = color.withAlphaComponent(s.opacity)
        field.delegate = self
        field.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.textEntry")
        field.setAccessibilityLabel(L("Text"))
        let height = ceil(font.ascender - font.descender + font.leading) + 4
        field.frame = NSRect(x: p.x, y: p.y - height / 2, width: max(60, s.size * 3), height: height)
        canvas.addSubview(field)
        textField = field
        window?.makeFirstResponder(field)
    }

    func controlTextDidChange(_ obj: Notification) {
        guard let field = obj.object as? NSTextField, field === textField, let font = field.font else { return }
        let width = (field.stringValue as NSString).size(withAttributes: [.font: font]).width
        field.setFrameSize(NSSize(width: max(60, ceil(width) + font.pointSize), height: field.frame.height))
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        guard let field = obj.object as? NSTextField, field === textField else { return }
        let movement = (obj.userInfo?["NSTextMovement"] as? Int).flatMap(NSTextMovement.init(rawValue:))
        if movement == .cancel { field.stringValue = "" }
        commitText()
        window?.makeFirstResponder(canvas)
    }

    private func commitText() {
        guard let field = textField else { return }
        textField = nil
        let text = field.stringValue
        let origin = CGPoint(x: field.frame.minX + 2, y: field.frame.minY + 2)
        let font = field.font ?? .systemFont(ofSize: 36)
        field.delegate = nil
        field.removeFromSuperview()
        guard !text.isEmpty, let layer = drawing.active, !layer.locked,
              let stroke = PaintStroke(tool: .text, settings: settings[.text] ?? .defaults(.text), color: color,
                                       width: drawing.width, height: drawing.height) else { return }
        let before = layer.snapshot()
        stroke.text(text, at: origin, font: font, color: color)
        stroke.merge(into: layer.context)
        drawing.commitPixels(layer, before: before, rect: stroke.dirty, name: L("Text"))
        Self.noteRecent(color)
    }

    // MARK: - Layer actions

    @objc func addLayerAction(_ sender: Any?) { commitText(); drawing.addLayer() }
    @objc func duplicateLayerAction(_ sender: Any?) { commitText(); drawing.duplicateLayer(at: drawing.activeIndex) }
    @objc func deleteLayerAction(_ sender: Any?) { commitText(); drawing.deleteLayer(at: drawing.activeIndex) }

    @objc func clearLayerAction(_ sender: Any?) {
        guard let layer = editableLayer() else { return }
        let before = layer.snapshot()
        layer.clear()
        drawing.commitPixels(layer, before: before, rect: drawing.bounds, name: L("Clear Layer"))
    }

    @objc func delete(_ sender: Any?) { clearLayerAction(sender) }

    @objc func copy(_ sender: Any?) {
        guard let image = drawing.flattened() else { return }
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.writeObjects([NSImage(cgImage: image, size: NSSize(width: image.width, height: image.height))])
    }

    /// Pastes an image as a new layer, centred.
    @objc func paste(_ sender: Any?) {
        guard let image = NSPasteboard.general.readObjects(forClasses: [NSImage.self], options: nil)?.first as? NSImage,
              let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil) else { NSSound.beep(); return }
        commitText()
        drawing.addLayer(image: cg, name: L("Pasted"))
    }

    // MARK: - Zoom and panels

    private func zoomInitially() {
        let visible = scroll.contentView.bounds.size
        if CGFloat(drawing.width) > visible.width || CGFloat(drawing.height) > visible.height { zoomToFitAction(nil) } else { setZoom(1) }
    }

    func setZoom(_ z: CGFloat) {
        let clip = scroll.contentView.bounds
        scroll.setMagnification(min(scroll.maxMagnification, max(scroll.minMagnification, z)), centeredAt: NSPoint(x: clip.midX, y: clip.midY))
        magnified()
    }

    @objc private func magnified() {
        statusBar.zoom.setZoom(scroll.magnification)
        canvas.needsDisplay = true
    }

    @objc func zoomInAction(_ sender: Any?) { setZoom(scroll.magnification * 1.25) }
    @objc func zoomOutAction(_ sender: Any?) { setZoom(scroll.magnification / 1.25) }
    @objc func actualSizeAction(_ sender: Any?) { setZoom(1) }
    @objc func zoomToFitAction(_ sender: Any?) {
        scroll.magnify(toFit: canvas.frame.insetBy(dx: -20, dy: -20))
        magnified()
    }

    @objc func toggleInspectorAction(_ sender: Any?) { inspectorItem.animator().isCollapsed.toggle() }
    /// The app's Info Panel command (⌘I) toggles this window's inspector.
    @objc func toggleInfoAction(_ sender: Any?) { toggleInspectorAction(sender) }

    // MARK: - Saving

    @objc func save(_ sender: Any?) {
        commitText()
        if let fileURL, let fileFormat { write(to: fileURL, format: fileFormat, completion: nil) } else { saveAs(sender) }
    }

    @objc func saveAs(_ sender: Any?) { runSavePanel(completion: nil) }

    private func runSavePanel(completion: ((Bool) -> Void)?) {
        commitText()
        guard let window else { completion?(false); return }
        let panel = NSSavePanel()
        let initial = fileFormat ?? .openRaster
        panel.allowedContentTypes = [initial.type]
        panel.nameFieldStringValue = (fileURL?.deletingPathExtension().lastPathComponent ?? L("Untitled Drawing")) + "." + initial.fileExtension
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false
        let popUp = NSPopUpButton(frame: .zero, pullsDown: false)
        popUp.addItems(withTitles: PaintSaveFormat.allCases.map(\.title))
        popUp.selectItem(at: initial.rawValue)
        popUp.identifier = NSUserInterfaceItemIdentifier("IMG42.paint.saveFormat")
        let handler = FormatHandler(panel: panel)
        popUp.target = handler
        popUp.action = #selector(FormatHandler.changed(_:))
        let label = NSTextField(labelWithString: L("Format:"))
        let note = NSTextField(labelWithString: L("PNG, JPEG and TIFF are flattened; OpenRaster keeps layers."))
        note.font = .systemFont(ofSize: 11)
        note.textColor = .secondaryLabelColor
        let row = NSStackView(views: [label, popUp])
        let accessory = NSStackView(views: [row, note])
        accessory.orientation = .vertical
        accessory.edgeInsets = NSEdgeInsets(top: 10, left: 20, bottom: 10, right: 20)
        panel.accessoryView = accessory
        panel.beginSheetModal(for: window) { [weak self] response in
            withExtendedLifetime(handler) {}
            guard let self, response == .OK, let url = panel.url else { completion?(false); return }
            let format = PaintSaveFormat(rawValue: popUp.indexOfSelectedItem) ?? .openRaster
            self.write(to: url, format: format, completion: completion)
        }
    }

    private final class FormatHandler: NSObject {
        weak var panel: NSSavePanel?
        init(panel: NSSavePanel) { self.panel = panel }
        @objc func changed(_ sender: NSPopUpButton) {
            guard let panel, let format = PaintSaveFormat(rawValue: sender.indexOfSelectedItem) else { return }
            panel.allowedContentTypes = [format.type]
            let base = (panel.nameFieldStringValue as NSString).deletingPathExtension
            panel.nameFieldStringValue = base + "." + format.fileExtension
        }
    }

    private func write(to url: URL, format: PaintSaveFormat, completion: ((Bool) -> Void)?) {
        do {
            try Self.write(drawing, to: url, format: format)
            fileURL = url
            fileFormat = format
            savedCount = changeCount
            window?.isDocumentEdited = false
            updateTitle()
            NSDocumentController.shared.noteNewRecentDocumentURL(url)
            UserDefaults.standard.set([drawing.width, drawing.height], forKey: Self.sizeKey)
            completion?(true)
        } catch {
            if let window { NSAlert(error: error).beginSheetModal(for: window) { _ in completion?(false) } } else { completion?(false) }
        }
    }

    /// Writes the drawing: OpenRaster keeps layers; PNG, JPEG and TIFF are flattened (JPEG over white).
    static func write(_ doc: PaintDocument, to url: URL, format: PaintSaveFormat) throws {
        if format == .openRaster { try PaintOpenRaster.write(doc, to: url); return }
        let white = CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1)
        guard let image = doc.flattened(over: format == .jpeg ? white : nil) else { throw CocoaError(.fileWriteUnknown) }
        let data = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(data, format.type.identifier as CFString, 1, nil) else { throw CocoaError(.fileWriteUnknown) }
        let options: [CFString: Any] = format == .jpeg ? [kCGImageDestinationLossyCompressionQuality: 0.92] : [:]
        CGImageDestinationAddImage(dest, image, options as CFDictionary)
        guard CGImageDestinationFinalize(dest) else { throw CocoaError(.fileWriteUnknown) }
        try (data as Data).write(to: url, options: .atomic)
    }

    // MARK: - Closing

    /// Asks to save unsaved changes; `done(true)` when the window may close.
    func confirmLeaving(_ done: @escaping (Bool) -> Void) {
        commitText()
        guard isDirty, let window else { done(true); return }
        let alert = NSAlert()
        alert.messageText = L("Do you want to save the changes to this drawing?")
        alert.informativeText = L("Your changes will be lost if you don't save them.")
        alert.addButton(withTitle: L("Save"))
        alert.addButton(withTitle: L("Cancel"))
        alert.addButton(withTitle: L("Don't Save"))
        alert.beginSheetModal(for: window) { [weak self] response in
            guard let self else { done(false); return }
            switch response {
            case .alertFirstButtonReturn:
                if let fileURL = self.fileURL, let format = self.fileFormat { self.write(to: fileURL, format: format, completion: done) }
                else { self.runSavePanel(completion: done) }
            case .alertThirdButtonReturn: done(true)
            default: done(false)
            }
        }
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        guard isDirty else { return true }
        confirmLeaving { ok in
            if ok {
                self.savedCount = self.changeCount
                sender.close()
            }
        }
        return false
    }

    func windowWillClose(_ notification: Notification) {
        commitText()
        undo.removeAllActions()
        Self.controllers.removeAll { $0 === self }
    }

    func windowWillReturnUndoManager(_ window: NSWindow) -> UndoManager? { undo }

    // MARK: - Validation

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        if item.action == #selector(selectPaintToolAction(_:)) { item.state = item.tag == tool.rawValue ? .on : .off }
        if item.action == #selector(toggleInspectorAction(_:)) || item.action == #selector(toggleInfoAction(_:)) {
            item.title = inspectorItem.isCollapsed ? L("Show Inspector") : L("Hide Inspector")
        }
        return validate(item.action)
    }

    func validateToolbarItem(_ item: NSToolbarItem) -> Bool { validate(item.action) }

    private func validate(_ action: Selector?) -> Bool {
        switch action {
        case #selector(deleteLayerAction(_:)): return drawing.layers.count > 1
        case #selector(clearLayerAction(_:)), #selector(delete(_:)): return drawing.active.map { !$0.locked } ?? false
        case #selector(paste(_:)): return NSPasteboard.general.canReadObject(forClasses: [NSImage.self], options: nil)
        default: return true
        }
    }
}
