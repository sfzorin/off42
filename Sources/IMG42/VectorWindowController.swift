import AppKit
import Shared
import UniformTypeIdentifiers

/// IMG42's vector editor window: layers on the left, canvas with a tool strip, appearance inspector on the right.
/// SVG files save to themselves; PDF, Illustrator (PDF-compatible) and EPS (preview only) open as read-only sources
/// whose changes are kept with Save As (SVG, PDF, PNG, JPEG, WebP when available).
final class VectorWindowController: NSWindowController, NSWindowDelegate, NSMenuItemValidation, NSToolbarDelegate {
    // MARK: Entry points

    private static var openControllers: [VectorWindowController] = []
    static let editableExtensions: Set<String> = ["svg", "pdf", "ai", "eps", "epsf", "epsi"]

    /// Whether the vector editor can open `url` (SVG, PDF, Illustrator or EPS by extension).
    static func canEdit(_ url: URL) -> Bool { editableExtensions.contains(url.pathExtension.lowercased()) }

    /// Open vector windows (quit review).
    static var controllers: [VectorWindowController] { openControllers }

    /// Quit review: asks to save unsaved changes; `done(true)` lets quitting go on.
    func confirmLeaving(_ done: @escaping (Bool) -> Void) {
        canvas.endTextEditing(commit: true)
        guard hasUnsavedChanges, let window else { done(true); return }
        window.makeKeyAndOrderFront(nil)
        let alert = NSAlert()
        alert.messageText = L("Do you want to save the changes made to “%@”?", window.title)
        alert.informativeText = L("Your changes will be lost if you don’t save them.")
        alert.addButton(withTitle: L("Save…"))
        alert.addButton(withTitle: L("Cancel"))
        alert.addButton(withTitle: L("Don’t Save"))
        alert.beginSheetModal(for: window) { [weak self] response in
            guard let self else { done(true); return }
            switch response {
            case .alertFirstButtonReturn: self.save { done($0) }
            case .alertThirdButtonReturn: self.savedDoc = self.doc; done(true)
            default: done(false)
            }
        }
    }

    /// A new untitled document with a 1080 × 1080 artboard, shown in its own window.
    @discardableResult
    static func newVector() -> VectorWindowController {
        let c = VectorWindowController(document: .blank(), url: nil, readOnly: false)
        c.present()
        return c
    }

    /// Opens `url` in a vector window. Returns false when the file is not a format the vector editor handles;
    /// unreadable files of a handled format show an explanation and return true.
    @discardableResult
    static func open(url: URL) -> Bool {
        guard canEdit(url) else { return false }
        if let existing = openControllers.first(where: { $0.fileURL?.standardizedFileURL == url.standardizedFileURL }) {
            existing.window?.makeKeyAndOrderFront(nil)
            return true
        }
        switch load(url) {
        case .success(let loaded):
            let c = VectorWindowController(document: loaded.document, url: url, readOnly: loaded.readOnly)
            c.notice = loaded.notice
            c.present()
            NSDocumentController.shared.noteNewRecentDocumentURL(url)
        case .failure(let message):
            let alert = NSAlert()
            alert.messageText = L("“%@” cannot be edited.", url.lastPathComponent)
            alert.informativeText = message
            alert.runModal()
        }
        return true
    }

    struct Loaded {
        var document: VDocument
        var readOnly: Bool
        var notice: String?
    }

    enum LoadResult { case success(Loaded), failure(String) }

    static func load(_ url: URL) -> LoadResult {
        guard let data = try? Data(contentsOf: url) else { return .failure(L("The file could not be read.")) }
        return load(data, extension: url.pathExtension.lowercased())
    }

    static func load(_ data: Data, extension ext: String) -> LoadResult {
        switch ext {
        case "svg":
            guard let doc = try? VectorSVG.read(data) else { return .failure(L("The file is not a valid SVG document.")) }
            return .success(Loaded(document: doc, readOnly: false, notice: nil))
        case "pdf", "ai":
            let pdf = ext == "ai" ? VectorPDF.pdfData(fromIllustrator: data) : data
            guard let pdf else {
                return .failure(L("This Illustrator file was saved without PDF compatibility, so it contains no data IMG42 can read. Save it again in Illustrator with “Create PDF Compatible File” turned on."))
            }
            guard let result = VectorPDF.importPDF(pdf) else { return .failure(L("The file is damaged or protected and cannot be read.")) }
            var notes = [L("Opened as a copy: use Save As to keep your changes as SVG or PDF.")]
            if result.clipped { notes.append(L("Clipping masks are not kept.")) }
            if result.skippedImages > 0 { notes.append(L("%d images in an unsupported format were left out.", result.skippedImages)) }
            return .success(Loaded(document: result.document, readOnly: true, notice: notes.joined(separator: " ")))
        case "eps", "epsf", "epsi":
            guard let preview = VectorPDF.epsPreview(data), let image = VImageData(image: preview) else {
                return .failure(L("This EPS file has no embedded preview. macOS can no longer convert PostScript, so its contents cannot be shown."))
            }
            let size = CGSize(width: preview.width, height: preview.height)
            let o = VObject(name: L("Preview"), shape: .image(image, CGRect(origin: .zero, size: size)))
            let doc = VDocument(artboard: CGRect(origin: .zero, size: size), layers: [.group(L("Layer %d", 1), [o])])
            return .success(Loaded(document: doc, readOnly: true,
                                   notice: L("Showing the EPS file’s embedded preview image; its PostScript contents cannot be converted on this Mac.")))
        default:
            return .failure(L("This format is not supported."))
        }
    }

    // MARK: State

    private(set) var fileURL: URL?
    /// PDF, Illustrator and EPS sources are never overwritten.
    private(set) var readOnly: Bool
    var notice: String?
    let undo: UndoManager
    var doc: VDocument { didSet { scheduleRefresh() } }
    private var savedDoc: VDocument
    var selection = Set<UUID>() { didSet { if selection != oldValue { nodeSelection = []; scheduleRefresh() } } }
    var nodeSelection = Set<NodeRef>() { didSet { canvas.needsDisplay = true; refreshInspector() } }
    var activeLayer: UUID?
    var defaultFill: VColor? = VColor(0.29, 0.56, 0.89)
    var defaultStroke: VColor? = .black
    var defaultStrokeWidth: CGFloat = 2
    var defaultFontSize: CGFloat = 48
    private var coalesceKey: String?
    private var coalesceTime = Date.distantPast

    var hasUnsavedChanges: Bool { doc != savedDoc }

    // MARK: Views

    let canvas = VectorCanvasView()
    let scrollView = NSScrollView()
    let banner = BannerView()
    let statusBar = StatusBar42()
    let selectionValue = StatusValue("")
    let sizeValue = StatusValue("", toolTip: L("Artboard size"))
    let splitController = NSSplitViewController()
    private var sidebarItem: NSSplitViewItem!
    private var inspectorItem: NSSplitViewItem!
    let outline = NSOutlineView()
    private var outlineItems: [UUID: VectorOutlineItem] = [:]
    private var expanded = Set<UUID>()
    private var syncingOutline = false
    lazy var strip = ToolStrip([
        .tools(VectorTool.allCases.map { Command($0.title, #selector(vectorToolAction(_:)), symbol: $0.symbol, tag: $0.rawValue,
                                                 toolTip: "\($0.title) (\($0.key.uppercased()))") }),
        .buttons([Command(L("Group"), #selector(groupAction(_:)), symbol: "rectangle.on.rectangle"),
                  Command(L("Ungroup"), #selector(ungroupAction(_:)), symbol: "square.on.square.dashed")]),
        .buttons([Command(L("Bring Forward"), #selector(bringForwardAction(_:)), symbol: "bringFront"),
                  Command(L("Send Backward"), #selector(sendBackwardAction(_:)), symbol: "sendBack")]),
    ])
    private let inspector = VectorInspector()

    init(document: VDocument, url: URL?, readOnly: Bool, undoManager: UndoManager? = nil) {
        doc = document
        savedDoc = document
        fileURL = url
        self.readOnly = readOnly
        undo = undoManager ?? UndoManager()
        activeLayer = document.layers.last?.id
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1240, height: 820),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                              backing: .buffered, defer: true)
        window.minSize = NSSize(width: 760, height: 480)
        window.toolbarStyle = .unified
        window.collectionBehavior.insert(.fullScreenPrimary)
        window.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.window")
        window.isReleasedWhenClosed = false
        super.init(window: window)
        window.delegate = self
        setupContent()
        let toolbar = NSToolbar(identifier: "IMG42.vector.toolbar")
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        toolbar.allowsUserCustomization = false
        window.toolbar = toolbar
        window.addTitlebarAccessoryViewController(strip)
        tagStripControls()
        setTool(.select)
        updateTitle()
        refreshNow()
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    private func present() {
        Self.openControllers.append(self)
        window?.center()
        showWindow(nil)
        DispatchQueue.main.async { [weak self] in
            self?.splitController.fitInspector(self!.inspectorItem)
            self?.zoomToFitAction(nil)
        }
    }

    private func setupContent() {
        // Canvas inside a magnifying scroll view.
        canvas.controller = self
        canvas.magnification = { [weak self] in self?.scrollView.magnification ?? 1 }
        scrollView.contentView = CenteringClipView()
        scrollView.documentView = canvas
        scrollView.hasHorizontalScroller = true
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.scrollerStyle = .overlay
        scrollView.allowsMagnification = true
        scrollView.minMagnification = 0.02
        scrollView.maxMagnification = 64
        scrollView.borderType = .noBorder
        scrollView.drawsBackground = true
        scrollView.backgroundColor = Theme42.desk
        scrollView.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.scrollView")
        NotificationCenter.default.addObserver(self, selector: #selector(magnificationChanged), name: NSScrollView.didEndLiveMagnifyNotification, object: scrollView)
        updateCanvasExtent(force: true)

        selectionValue.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.status.selection")
        sizeValue.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.status.size")
        for v in [sizeValue, selectionValue] { statusBar.leading.addArrangedSubview(v) }
        statusBar.zoom.setRange(0.02, 64)
        statusBar.zoom.onChange = { [weak self] z in self?.setZoom(z) }
        statusBar.zoom.onFit = { [weak self] in self?.zoomToFitAction(nil) }

        let main = NSViewController()
        let root = NSView()
        let stack = NSStackView(views: [banner, scrollView, statusBar])
        stack.orientation = .vertical
        stack.spacing = 0
        stack.translatesAutoresizingMaskIntoConstraints = false
        for v in [banner, scrollView, statusBar] { v.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true }
        statusBar.heightAnchor.constraint(equalToConstant: StatusBar42.height).isActive = true
        banner.heightAnchor.constraint(equalToConstant: Theme42.bannerHeight).isActive = true
        scrollView.setContentHuggingPriority(.defaultLow, for: .vertical)
        root.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: root.leadingAnchor), stack.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            stack.topAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor), stack.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            root.widthAnchor.constraint(greaterThanOrEqualToConstant: 360), root.heightAnchor.constraint(greaterThanOrEqualToConstant: 300),
        ])
        banner.isHidden = true
        main.view = root

        let sidebar = NSViewController()
        sidebar.view = makeLayersPanel()
        sidebarItem = NSSplitViewItem(sidebarWithViewController: sidebar)
        sidebarItem.minimumThickness = 200
        sidebarItem.maximumThickness = 360
        sidebarItem.canCollapse = true

        inspector.controller = self
        inspectorItem = NSSplitViewItem(inspectorWithViewController: inspector)
        inspectorItem.minimumThickness = Theme42.inspectorWidth
        inspectorItem.maximumThickness = 420
        inspectorItem.canCollapse = true

        let mainItem = NSSplitViewItem(viewController: main)
        mainItem.minimumThickness = 360
        splitController.splitViewItems = [sidebarItem, mainItem, inspectorItem]
        splitController.splitView.autosaveName = "IMG42.vector.split"
        contentViewController = splitController
        window?.setContentSize(NSSize(width: 1240, height: 820))
    }

    private func makeLayersPanel() -> NSView {
        let root = NSView()
        let header = Inspector42.header(L("Layers"))
        header.translatesAutoresizingMaskIntoConstraints = false

        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("layer"))
        column.resizingMask = .autoresizingMask
        outline.addTableColumn(column)
        outline.outlineTableColumn = column
        outline.headerView = nil
        outline.style = .sourceList
        outline.rowSizeStyle = .default
        outline.allowsMultipleSelection = true
        outline.dataSource = self
        outline.delegate = self
        outline.registerForDraggedTypes([VectorOutlineItem.pasteboardType])
        outline.setDraggingSourceOperationMask(.move, forLocal: true)
        outline.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.layers")
        outline.setAccessibilityLabel(L("Layers"))
        outline.autoresizesOutlineColumn = true

        let scroll = NSScrollView()
        scroll.documentView = outline
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.translatesAutoresizingMaskIntoConstraints = false

        let add = NSButton(image: NSImage.suite("plus", L("New Layer"))!, target: self, action: #selector(newLayerAction(_:)))
        add.toolTip = L("New Layer")
        add.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.layers.add")
        let remove = NSButton(image: NSImage.suite("minus", L("Delete Layer"))!, target: self, action: #selector(deleteLayerAction(_:)))
        remove.toolTip = L("Delete Layer")
        remove.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.layers.remove")
        for b in [add, remove] { b.bezelStyle = .accessoryBarAction; b.isBordered = false; b.imagePosition = .imageOnly }
        let bar = NSStackView(views: [add, remove])
        bar.spacing = 2
        bar.translatesAutoresizingMaskIntoConstraints = false

        for v in [header, scroll, bar] { root.addSubview(v) }
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor, constant: Inspector42.top),
            header.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: Inspector42.inset),
            scroll.topAnchor.constraint(equalTo: header.bottomAnchor, constant: 6),
            scroll.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: bar.topAnchor, constant: -4),
            bar.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 8),
            bar.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -6),
            bar.heightAnchor.constraint(equalToConstant: 24),
        ])
        return root
    }

    private func tagStripControls() {
        func walk(_ v: NSView) {
            if let b = v as? StripButton, let action = b.action {
                if action == #selector(vectorToolAction(_:)), let t = VectorTool(rawValue: b.tag) {
                    b.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.tool.\(t.identifierName)")
                } else {
                    let name = NSStringFromSelector(action).replacingOccurrences(of: "Action:", with: "")
                    b.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.\(name)")
                }
            }
            v.subviews.forEach(walk)
        }
        walk(strip.view)
    }

    // MARK: - Toolbar

    private static let zoomOutItem = NSToolbarItem.Identifier("IMG42.vector.zoomOut")
    private static let zoomInItem = NSToolbarItem.Identifier("IMG42.vector.zoomIn")
    private static let inspectorItemID = NSToolbarItem.Identifier("IMG42.vector.inspector")

    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [.toggleSidebar, .sidebarTrackingSeparator, .flexibleSpace, Self.zoomOutItem, Self.zoomInItem, .flexibleSpace, Self.inspectorItemID]
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] { toolbarDefaultItemIdentifiers(toolbar) }

    func toolbar(_ toolbar: NSToolbar, itemForItemIdentifier id: NSToolbarItem.Identifier, willBeInsertedIntoToolbar flag: Bool) -> NSToolbarItem? {
        let item = NSToolbarItem(itemIdentifier: id)
        switch id {
        case Self.zoomOutItem:
            item.label = L("Zoom Out"); item.image = NSImage.suite("minus.magnifyingglass", L("Zoom Out")); item.action = #selector(zoomOutAction(_:))
        case Self.zoomInItem:
            item.label = L("Zoom In"); item.image = NSImage.suite("plus.magnifyingglass", L("Zoom In")); item.action = #selector(zoomInAction(_:))
        case Self.inspectorItemID:
            item.label = L("Inspector"); item.image = NSImage.suite("sidebar.right", L("Inspector")); item.action = #selector(toggleVectorInspectorAction(_:))
        default: return nil
        }
        item.toolTip = item.label
        item.isBordered = true
        item.target = self
        return item
    }

    // MARK: - Model changes and undo

    /// Applies `change` as one undoable step. Changes with the same `coalesce` key within a second merge (sliders, colour panel).
    func commit(_ name: String, coalesce: String? = nil, _ change: (inout VDocument) -> Void) {
        let before = doc
        var next = doc
        change(&next)
        guard next != before else { return }
        doc = next
        if let coalesce, coalesce == coalesceKey, Date().timeIntervalSince(coalesceTime) < 1 {
            coalesceTime = Date()
            return
        }
        coalesceKey = coalesce
        coalesceTime = Date()
        registerSnapshot(before, name: name)
    }

    /// Live edits during a drag; `finishLive` registers the undo step.
    func setLive(_ d: VDocument) { doc = d }

    func finishLive(before: VDocument, name: String) {
        guard doc != before else { return }
        coalesceKey = nil
        registerSnapshot(before, name: name)
    }

    private func registerSnapshot(_ before: VDocument, name: String) {
        let manual = !undo.groupsByEvent
        if manual { undo.beginUndoGrouping() }
        let selected = selection
        undo.registerUndo(withTarget: self) { $0.restore(before, selection: selected, name: name) }
        undo.setActionName(name)
        if manual { undo.endUndoGrouping() }
    }

    private func restore(_ snapshot: VDocument, selection restored: Set<UUID>, name: String) {
        let current = doc, currentSelection = selection
        undo.registerUndo(withTarget: self) { $0.restore(current, selection: currentSelection, name: name) }
        undo.setActionName(name)
        canvas.endTextEditing(commit: false)
        coalesceKey = nil
        doc = snapshot
        let ids = Set(snapshot.allObjects.map(\.id))
        selection = restored.filter { ids.contains($0) }
        if let pen = canvas.penObject, !ids.contains(pen) { canvas.finishPen() }
    }

    // MARK: - Selection helpers

    func select(_ ids: [UUID]) { selection = Set(ids) }

    /// Paths of selected objects in document order (bottom to top).
    var selectedPaths: [[Int]] {
        selection.compactMap { doc.path(of: $0) }.sorted { $0.lexicographicallyPrecedes($1) }
    }

    /// Index of the layer new objects go into: the active layer when editable, else the topmost editable one.
    func targetLayer() -> Int {
        if selection.count >= 1, let p = selectedPaths.last, doc.layers.indices.contains(p[0]), doc.layers[p[0]].visible, !doc.layers[p[0]].locked { return p[0] }
        if let id = activeLayer, let i = doc.layers.firstIndex(where: { $0.id == id }), doc.layers[i].visible, !doc.layers[i].locked { return i }
        if let i = doc.layers.lastIndex(where: { $0.visible && !$0.locked }) { return i }
        var layer = VObject.group(L("Layer %d", doc.layers.count + 1))
        layer.id = UUID()
        doc.layers.append(layer)
        return doc.layers.count - 1
    }

    func nextName(_ kind: VKind) -> String {
        let n = doc.allObjects.filter { $0.kind == kind }.count + 1
        return VectorSVG.defaultName(kind, n)
    }

    // MARK: - Editing operations

    func addShape(_ kind: VKind, rect r: CGRect, from a: CGPoint, to b: CGPoint) {
        let layer = targetLayer()
        let inv = doc.worldTransform(at: [layer]).inverted()
        let shape: VShape
        switch kind {
        case .ellipse: shape = .ellipse(r.applying(inv))
        case .line: shape = .line(a.applying(inv), b.applying(inv))
        default: shape = .rect(r.applying(inv), radius: .zero)
        }
        var o = VObject(name: nextName(kind), shape: shape, fill: kind == .line ? nil : defaultFill,
                        stroke: kind == .line ? (defaultStroke ?? .black) : defaultStroke, strokeWidth: defaultStrokeWidth)
        if kind == .line { o.lineCap = .round }
        let name = kind == .ellipse ? L("Add Ellipse") : kind == .line ? L("Add Line") : L("Add Rectangle")
        commit(name) { $0.insert(o, parent: [layer], at: $0.layers[layer].children.count) }
        select([o.id])
    }

    func addText(_ string: String, at p: CGPoint) {
        let layer = targetLayer()
        let local = p.applying(doc.worldTransform(at: [layer]).inverted())
        var t = VText(string: string, origin: local)
        t.fontSize = defaultFontSize
        let o = VObject(name: String(string.prefix(32)), shape: .text(t), fill: defaultFill ?? .black)
        commit(L("Add Text")) { $0.insert(o, parent: [layer], at: $0.layers[layer].children.count) }
        select([o.id])
    }

    func setArtboard(_ r: CGRect) {
        commit(L("Resize Artboard")) { $0.artboard = r.integral }
    }

    func pickStyle(from source: VObject) {
        if selection.isEmpty {
            defaultFill = source.fill; defaultStroke = source.stroke; defaultStrokeWidth = source.strokeWidth
            refreshInspector()
            return
        }
        applyStyle(L("Apply Style")) { o in
            o.fill = source.fill; o.stroke = source.stroke; o.strokeWidth = source.strokeWidth
            o.lineCap = source.lineCap; o.lineJoin = source.lineJoin; o.dash = source.dash
        }
    }

    /// Applies a style change to every selected leaf (groups pass it to their contents).
    func applyStyle(_ name: String, coalesce: String? = nil, _ body: @escaping (inout VObject) -> Void) {
        let ids = selection
        commit(name, coalesce: coalesce) { d in
            func apply(_ o: inout VObject) {
                if o.isGroup { var c = o.children; for i in c.indices { apply(&c[i]) }; o.children = c } else { body(&o) }
            }
            for id in ids { d.modify(id) { apply(&$0) } }
        }
    }

    func deleteSelection() {
        if canvas.tool == .direct, selection.count == 1, !nodeSelection.isEmpty { deleteNodes(); return }
        let paths = selectedPaths.filter { $0.count > 1 && doc.isEditable(at: $0) }
        guard !paths.isEmpty else { return }
        commit(L("Delete")) { d in for p in paths.reversed() { d.remove(at: p) } }
        selection = []
    }

    func nudge(_ d: CGPoint) {
        if canvas.tool == .direct, let id = selection.first, selection.count == 1, !nodeSelection.isEmpty {
            let refs = nodeSelection
            commit(L("Move Nodes"), coalesce: "nudgeNodes") { doc in
                guard let path = doc.path(of: id) else { return }
                let local = doc.worldTransform(at: path).inverted().applyLinear(d)
                doc.modify(at: path) { o in
                    guard var subs = o.subpaths else { return }
                    for r in refs where subs.indices.contains(r.sub) && subs[r.sub].nodes.indices.contains(r.index) { subs[r.sub].nodes[r.index].move(by: local) }
                    o.shape = .path(subs)
                }
            }
            return
        }
        let paths = selectedPaths.filter { doc.isEditable(at: $0) }
        guard !paths.isEmpty else { return }
        commit(L("Move"), coalesce: "nudge") { doc in for p in paths { doc.applyWorld(CGAffineTransform(translationX: d.x, y: d.y), at: p) } }
    }

    /// The single selected object whose nodes the inspector edits.
    private var nodeTarget: [Int]? {
        guard selection.count == 1, let id = selection.first, let p = doc.path(of: id), doc.object(at: p)?.subpaths != nil else { return nil }
        return p
    }

    func setNodesSmooth(_ smooth: Bool) {
        guard let path = nodeTarget else { return }
        let refs = nodeSelection
        commit(smooth ? L("Smooth Node") : L("Corner Node")) { d in
            d.modify(at: path) { o in
                guard var subs = o.subpaths else { return }
                for r in refs where subs.indices.contains(r.sub) && subs[r.sub].nodes.indices.contains(r.index) {
                    let s = subs[r.sub]
                    var n = s.nodes[r.index]
                    if smooth {
                        let count = s.nodes.count
                        let prevIndex = r.index > 0 ? r.index - 1 : (s.closed ? count - 1 : nil)
                        let nextIndex = r.index < count - 1 ? r.index + 1 : (s.closed ? 0 : nil)
                        let prev = prevIndex.map { s.nodes[$0].point } ?? n.point
                        let next = nextIndex.map { s.nodes[$0].point } ?? n.point
                        var dir = next - prev
                        if dir.length < 1e-6 { dir = CGPoint(x: 1, y: 0) }
                        let unit = dir * (1 / dir.length)
                        n.inHandle = n.point - unit * ((n.point - prev).length / 3)
                        n.outHandle = n.point + unit * ((next - n.point).length / 3)
                        n.smooth = true
                    } else {
                        n.inHandle = n.point; n.outHandle = n.point; n.smooth = false
                    }
                    subs[r.sub].nodes[r.index] = n
                }
                o.shape = .path(subs)
            }
        }
    }

    /// Inserts a node in the middle of the segment after each selected node (or of the first segment).
    func addNode() {
        guard let path = nodeTarget, let subs0 = doc.object(at: path)?.subpaths else { return }
        var refs = nodeSelection.sorted { ($0.sub, $0.index) > ($1.sub, $1.index) }
        if refs.isEmpty, let first = subs0.firstIndex(where: { $0.nodes.count >= 2 }) { refs = [NodeRef(sub: first, index: 0)] }
        var newSelection = Set<NodeRef>()
        commit(L("Add Node")) { d in
            d.modify(at: path) { o in
                guard var subs = o.subpaths else { return }
                for r in refs where subs.indices.contains(r.sub) && subs[r.sub].nodes.indices.contains(r.index) {
                    var s = subs[r.sub]
                    let nextIndex = r.index + 1 < s.nodes.count ? r.index + 1 : (s.closed ? 0 : nil)
                    guard let ni = nextIndex else { continue }
                    let (a, m, b) = VGeometry.split(s.nodes[r.index], s.nodes[ni])
                    s.nodes[r.index] = a
                    s.nodes[ni] = b
                    s.nodes.insert(m, at: r.index + 1)
                    subs[r.sub] = s
                    newSelection.insert(NodeRef(sub: r.sub, index: r.index + 1))
                }
                o.shape = .path(subs)
            }
        }
        nodeSelection = newSelection
    }

    func deleteNodes() {
        guard let path = nodeTarget, !nodeSelection.isEmpty else { return }
        let refs = nodeSelection
        commit(L("Delete Node")) { d in
            var removeObject = false
            d.modify(at: path) { o in
                guard var subs = o.subpaths else { return }
                for r in refs.sorted(by: { ($0.sub, $0.index) > ($1.sub, $1.index) }) where subs.indices.contains(r.sub) && subs[r.sub].nodes.indices.contains(r.index) {
                    subs[r.sub].nodes.remove(at: r.index)
                }
                subs.removeAll { $0.nodes.count < 2 }
                if subs.isEmpty { removeObject = true }
                o.shape = .path(subs)
            }
            if removeObject { d.remove(at: path) }
        }
        nodeSelection = []
        if doc.object(selection.first ?? UUID()) == nil { selection = [] }
    }

    // MARK: Arrange

    func group() {
        let paths = selectedPaths.filter { $0.count > 1 && doc.isEditable(at: $0) }
        guard let last = paths.last else { return }
        let parent = Array(last.dropLast())
        let parentID = doc.object(at: parent)?.id
        let insertAt = last.last! - paths.filter { Array($0.dropLast()) == parent && $0.last! < last.last! }.count
        var newGroup = VObject.group(nextName(.group))
        newGroup.id = UUID()
        let groupID = newGroup.id
        commit(L("Group")) { d in
            let parentWorld = d.worldTransform(at: parent)
            var members: [VObject] = []
            for p in paths.reversed() {
                // Members keep their place on the canvas inside the target parent.
                guard var o = d.object(at: p) else { continue }
                o.transform = o.transform.concatenating(d.parentTransform(at: p)).concatenating(parentWorld.inverted())
                d.remove(at: p)
                members.insert(o, at: 0)
            }
            newGroup.children = members
            let target = parentID.flatMap { d.path(of: $0) } ?? []
            d.insert(newGroup, parent: target, at: min(insertAt, d.children(of: target).count))
        }
        selection = [groupID]
    }

    func ungroup() {
        let groups = selectedPaths.filter { $0.count > 1 && doc.object(at: $0)?.isGroup == true && doc.isEditable(at: $0) }
        guard !groups.isEmpty else { return }
        var released: [UUID] = []
        commit(L("Ungroup")) { d in
            for p in groups.reversed() {
                guard let g = d.object(at: p) else { continue }
                let parent = Array(p.dropLast())
                d.remove(at: p)
                for (k, var c) in g.children.enumerated() {
                    c.transform = c.transform.concatenating(g.transform)
                    c.opacity *= g.opacity
                    if !g.visible { c.visible = false }
                    d.insert(c, parent: parent, at: p.last! + k)
                    released.append(c.id)
                }
            }
        }
        selection = Set(released)
    }

    func arrange(_ delta: Int) {
        let paths = selectedPaths.filter { $0.count > 1 }
        guard !paths.isEmpty else { return }
        commit(delta > 0 ? L("Bring Forward") : L("Send Backward")) { d in
            let ordered = delta > 0 ? paths.reversed() : paths
            for p in ordered {
                let parent = Array(p.dropLast())
                var list = d.children(of: parent)
                let i = p.last!, j = i + delta
                guard list.indices.contains(j) else { continue }
                list.swapAt(i, j)
                d.setChildren(of: parent, list)
            }
        }
    }

    // MARK: - Refresh

    private var refreshScheduled = false

    private func scheduleRefresh() {
        canvas.needsDisplay = true
        guard !refreshScheduled else { return }
        refreshScheduled = true
        DispatchQueue.main.async { [weak self] in self?.refreshNow() }
    }

    func refreshNow() {
        refreshScheduled = false
        updateCanvasExtent(force: false)
        reloadOutline()
        refreshInspector()
        updateStatus()
        window?.isDocumentEdited = hasUnsavedChanges
        canvas.needsDisplay = true
    }

    func refreshInspector() { inspector.refresh() }

    private func updateStatus() {
        let ab = doc.artboard
        sizeValue.stringValue = "\(VectorSVG.num(ab.width)) × \(VectorSVG.num(ab.height)) px"
        selectionValue.stringValue = selection.isEmpty ? L("%d objects", doc.allObjects.filter { !$0.isGroup }.count) : L("%d selected", selection.count)
        statusBar.zoom.setZoom(scrollView.magnification)
        if let notice {
            banner.show(.info, notice)
        } else { banner.hide() }
    }

    private var extent = CGRect.null

    private func updateCanvasExtent(force: Bool) {
        let ab = doc.artboard
        let pad = max(ab.width, ab.height) * 0.6 + 200
        var r = ab.insetBy(dx: -pad, dy: -pad)
        let content = doc.contentBounds
        if !content.isNull, content.width.isFinite { r = r.union(content.insetBy(dx: -200, dy: -200)) }
        r = r.integral
        guard force || !extent.contains(r) || (extent.width > r.width * 1.5 && canvasIdle) else { return }
        extent = r
        canvas.frame = CGRect(origin: .zero, size: r.size)
        canvas.setBoundsOrigin(r.origin)
        canvas.needsDisplay = true
    }

    private var canvasIdle: Bool { NSEvent.pressedMouseButtons == 0 }

    private func updateTitle() {
        window?.title = fileURL?.lastPathComponent ?? L("Untitled")
        window?.representedURL = fileURL
        window?.subtitle = readOnly ? L("Read-only source") : ""
    }

    // MARK: - Zoom

    @objc private func magnificationChanged() { canvas.needsDisplay = true; updateStatus() }

    func setZoom(_ z: CGFloat, around p: CGPoint? = nil) {
        let target = min(scrollView.maxMagnification, max(scrollView.minMagnification, z))
        let center = p ?? CGPoint(x: scrollView.contentView.bounds.midX, y: scrollView.contentView.bounds.midY)
        scrollView.setMagnification(target, centeredAt: center)
        canvas.needsDisplay = true
        updateStatus()
    }

    @objc func zoomInAction(_ sender: Any?) { setZoom(scrollView.magnification * 1.25) }
    @objc func zoomOutAction(_ sender: Any?) { setZoom(scrollView.magnification * 0.8) }
    @objc func actualSizeAction(_ sender: Any?) { setZoom(1) }

    @objc func zoomToFitAction(_ sender: Any?) {
        let ab = doc.artboard
        let view = scrollView.contentSize
        guard ab.width > 0, ab.height > 0, view.width > 0 else { return }
        let m = min(view.width / ab.width, view.height / ab.height) * 0.9
        scrollView.magnification = min(scrollView.maxMagnification, max(scrollView.minMagnification, m))
        let clip = scrollView.contentView
        let size = clip.bounds.size
        // The canvas's bounds are document coordinates; the clip view scrolls in its own (frame) coordinates.
        let center = canvas.convert(CGPoint(x: ab.midX, y: ab.midY), to: clip)
        clip.scroll(to: clip.constrainBoundsRect(CGRect(x: center.x - size.width / 2, y: center.y - size.height / 2, width: size.width, height: size.height)).origin)
        scrollView.reflectScrolledClipView(clip)
        canvas.needsDisplay = true
        updateStatus()
    }

    // MARK: - Actions

    func setTool(_ t: VectorTool) {
        canvas.tool = t
        strip.select(tag: t.rawValue)
        refreshInspector()
    }

    @objc func vectorToolAction(_ sender: Any?) {
        let tag = (sender as? NSButton)?.tag ?? (sender as? NSMenuItem)?.tag ?? 0
        if let t = VectorTool(rawValue: tag) { setTool(t) }
    }

    @objc func groupAction(_ sender: Any?) { group() }
    @objc func ungroupAction(_ sender: Any?) { ungroup() }
    @objc func bringForwardAction(_ sender: Any?) { arrange(1) }
    @objc func sendBackwardAction(_ sender: Any?) { arrange(-1) }
    @objc func delete(_ sender: Any?) { deleteSelection() }

    @objc override func selectAll(_ sender: Any?) {
        selection = Set(doc.layers.filter { $0.visible && !$0.locked }.flatMap { $0.children.filter { $0.visible && !$0.locked }.map(\.id) })
    }

    @objc func toggleVectorInspectorAction(_ sender: Any?) {
        inspectorItem.animator().isCollapsed.toggle()
    }

    @objc func newLayerAction(_ sender: Any?) {
        var layer = VObject.group(L("Layer %d", doc.layers.count + 1))
        layer.id = UUID()
        commit(L("New Layer")) { $0.layers.append(layer) }
        activeLayer = layer.id
        expanded.insert(layer.id)
    }

    @objc func deleteLayerAction(_ sender: Any?) {
        guard doc.layers.count > 1 else { NSSound.beep(); return }
        let row = outline.selectedRow
        let id = (row >= 0 ? (outline.item(atRow: row) as? VectorOutlineItem)?.id : nil) ?? activeLayer
        guard let id, let path = doc.path(of: id) else { return }
        let layerIndex = path[0]
        let layerID = doc.layers[layerIndex].id
        commit(L("Delete Layer")) { $0.layers.remove(at: layerIndex) }
        if activeLayer == layerID { activeLayer = doc.layers.last?.id }
        selection = selection.filter { doc.object($0) != nil }
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(groupAction(_:)), #selector(bringForwardAction(_:)), #selector(sendBackwardAction(_:)), #selector(delete(_:)):
            return !selection.isEmpty
        case #selector(ungroupAction(_:)): return selectedPaths.contains { doc.object(at: $0)?.isGroup == true }
        case #selector(saveDocument(_:)): return true
        case #selector(vectorToolAction(_:)): item.state = item.tag == canvas.tool.rawValue ? .on : .off; return true
        default: return true
        }
    }

    // MARK: - Window

    func windowWillReturnUndoManager(_ window: NSWindow) -> UndoManager? { undo }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        canvas.endTextEditing(commit: true)
        guard hasUnsavedChanges else { return true }
        let alert = NSAlert()
        alert.messageText = L("Do you want to save the changes made to “%@”?", window?.title ?? L("Untitled"))
        alert.informativeText = L("Your changes will be lost if you don’t save them.")
        alert.addButton(withTitle: L("Save…"))
        alert.addButton(withTitle: L("Cancel"))
        alert.addButton(withTitle: L("Don’t Save"))
        alert.beginSheetModal(for: sender) { [weak self] response in
            guard let self else { return }
            switch response {
            case .alertFirstButtonReturn:
                self.save { saved in if saved { sender.close() } }
            case .alertThirdButtonReturn:
                self.savedDoc = self.doc
                sender.close()
            default: break
            }
        }
        return false
    }

    func windowWillClose(_ notification: Notification) {
        NotificationCenter.default.removeObserver(self)
        undo.removeAllActions()
        Self.openControllers.removeAll { $0 === self }
    }

    // MARK: - Saving

    @objc(saveDocument:) func saveDocument(_ sender: Any?) { save { _ in } }
    @objc(saveDocumentAs:) func saveDocumentAs(_ sender: Any?) { runSavePanel { _ in } }

    func save(completion: @escaping (Bool) -> Void) {
        canvas.endTextEditing(commit: true)
        guard let url = fileURL, !readOnly, url.pathExtension.lowercased() == "svg" else { runSavePanel(completion: completion); return }
        do {
            try VectorSVG.write(doc).write(to: url, options: .atomic)
            savedDoc = doc
            refreshNow()
            completion(true)
        } catch {
            presentError(error)
            completion(false)
        }
    }

    enum SaveFormat: Int, CaseIterable {
        case svg, pdf, png, jpeg, webp
        var title: String {
            switch self {
            case .svg: return "SVG"
            case .pdf: return "PDF"
            case .png: return "PNG"
            case .jpeg: return "JPEG"
            case .webp: return "WebP"
            }
        }
        var type: UTType {
            switch self {
            case .svg: return UTType("public.svg-image") ?? .svg
            case .pdf: return .pdf
            case .png: return .png
            case .jpeg: return .jpeg
            case .webp: return .webP
            }
        }
        var isRaster: Bool { self != .svg && self != .pdf }
        static var available: [SaveFormat] {
            let writable = CGImageDestinationCopyTypeIdentifiers() as? [String] ?? []
            return allCases.filter { $0 != .webp || writable.contains(UTType.webP.identifier) }
        }
    }

    /// Writes the document in `format`. Raster formats use `scale` and keep transparency when asked (not JPEG).
    static func export(_ doc: VDocument, format: SaveFormat, scale: CGFloat, transparent: Bool, to url: URL) throws {
        switch format {
        case .svg: try VectorSVG.write(doc).write(to: url, options: .atomic)
        case .pdf:
            guard let data = VRender.pdfData(doc) else { throw CocoaError(.fileWriteUnknown) }
            try data.write(to: url, options: .atomic)
        default:
            guard let image = VRender.raster(doc, scale: scale, transparent: transparent && format != .jpeg) else {
                throw NSError(domain: "IMG42", code: 2, userInfo: [NSLocalizedDescriptionKey: L("The image is too large to save at this scale.")])
            }
            try ImageWriter.write(image, to: url, type: format.type.identifier, quality: 0.92)
        }
    }

    func runSavePanel(completion: @escaping (Bool) -> Void) {
        guard let window else { completion(false); return }
        canvas.endTextEditing(commit: true)
        let panel = NSSavePanel()
        let formats = SaveFormat.available
        let formatPopup = NSPopUpButton()
        formatPopup.addItems(withTitles: formats.map(\.title))
        formatPopup.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.save.format")
        let scalePopup = NSPopUpButton()
        scalePopup.addItems(withTitles: ["1×", "2×", "3×"])
        scalePopup.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.save.scale")
        let transparent = NSButton(checkboxWithTitle: L("Transparent background"), target: nil, action: nil)
        transparent.state = .on
        transparent.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.save.transparent")
        let grid = NSGridView(views: [
            [NSTextField(labelWithString: L("Format:")), formatPopup],
            [NSTextField(labelWithString: L("Scale:")), scalePopup],
            [NSGridCell.emptyContentView, transparent],
        ])
        grid.column(at: 0).xPlacement = .trailing
        grid.rowSpacing = 8
        let accessory = NSView(frame: NSRect(x: 0, y: 0, width: 320, height: 96))
        grid.translatesAutoresizingMaskIntoConstraints = false
        accessory.addSubview(grid)
        NSLayoutConstraint.activate([grid.centerXAnchor.constraint(equalTo: accessory.centerXAnchor),
                                     grid.topAnchor.constraint(equalTo: accessory.topAnchor, constant: 12),
                                     grid.bottomAnchor.constraint(equalTo: accessory.bottomAnchor, constant: -12)])
        panel.accessoryView = accessory
        let handler = SavePanelFormatHandler(panel: panel, formats: formats, format: formatPopup, scale: scalePopup, transparent: transparent)
        formatPopup.target = handler
        formatPopup.action = #selector(SavePanelFormatHandler.changed(_:))
        let base = (fileURL?.deletingPathExtension().lastPathComponent).map { $0 } ?? L("Untitled")
        panel.nameFieldStringValue = base
        handler.changed(nil)
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false
        if let dir = fileURL?.deletingLastPathComponent() { panel.directoryURL = dir }
        panel.beginSheetModal(for: window) { [weak self] response in
            _ = handler
            guard let self, response == .OK, let url = panel.url else { completion(false); return }
            let format = formats[max(0, formatPopup.indexOfSelectedItem)]
            let scale = CGFloat(scalePopup.indexOfSelectedItem + 1)
            if let source = self.fileURL, self.readOnly, source.standardizedFileURL == url.standardizedFileURL {
                // The source file is never replaced.
                NSSound.beep()
                completion(false)
                return
            }
            do {
                try Self.export(self.doc, format: format, scale: scale, transparent: transparent.state == .on, to: url)
                if format == .svg {
                    self.fileURL = url
                    self.readOnly = false
                    self.notice = nil
                    self.savedDoc = self.doc
                    self.updateTitle()
                    NSDocumentController.shared.noteNewRecentDocumentURL(url)
                }
                self.refreshNow()
                completion(true)
            } catch {
                self.presentError(error)
                completion(false)
            }
        }
    }

    // MARK: - Layers outline support

    func outlineItem(_ id: UUID) -> VectorOutlineItem {
        if let i = outlineItems[id] { return i }
        let i = VectorOutlineItem(id: id)
        outlineItems[id] = i
        return i
    }

    func reloadOutline() {
        syncingOutline = true
        defer { syncingOutline = false }
        outline.reloadData()
        for layer in doc.layers where !expanded.contains(layer.id) && !seenLayers.contains(layer.id) {
            expanded.insert(layer.id); seenLayers.insert(layer.id)
        }
        func expand(_ list: [VObject]) {
            for o in list where o.isGroup && expanded.contains(o.id) {
                outline.expandItem(outlineItem(o.id))
                expand(o.children)
            }
        }
        expand(doc.layers)
        var rows = IndexSet()
        for id in selection { let r = outline.row(forItem: outlineItem(id)); if r >= 0 { rows.insert(r) } }
        if rows.isEmpty, let id = activeLayer { let r = outline.row(forItem: outlineItem(id)); if r >= 0 { rows.insert(r) } }
        outline.selectRowIndexes(rows, byExtendingSelection: false)
    }

    private var seenLayers = Set<UUID>()

    fileprivate func outlineSelectionChanged() {
        guard !syncingOutline else { return }
        var ids = Set<UUID>()
        for row in outline.selectedRowIndexes {
            guard let item = outline.item(atRow: row) as? VectorOutlineItem, let path = doc.path(of: item.id) else { continue }
            if path.count == 1 { activeLayer = item.id } else { ids.insert(item.id); activeLayer = doc.layers[path[0]].id }
        }
        syncingOutline = true
        selection = ids
        syncingOutline = false
        canvas.needsDisplay = true
    }

    fileprivate func setExpanded(_ id: UUID, _ on: Bool) {
        guard !syncingOutline else { return }
        if on { expanded.insert(id) } else { expanded.remove(id) }
    }

    @objc func toggleVisibilityAction(_ sender: NSButton) {
        let row = outline.row(for: sender)
        guard row >= 0, let item = outline.item(atRow: row) as? VectorOutlineItem else { return }
        commit(L("Show or Hide")) { $0.modify(item.id) { $0.visible.toggle() } }
    }

    @objc func toggleLockAction(_ sender: NSButton) {
        let row = outline.row(for: sender)
        guard row >= 0, let item = outline.item(atRow: row) as? VectorOutlineItem else { return }
        commit(L("Lock or Unlock")) { $0.modify(item.id) { $0.locked.toggle() } }
        if doc.object(item.id)?.locked == true { selection.remove(item.id) }
    }

    @objc func renameAction(_ sender: NSTextField) {
        let row = outline.row(for: sender)
        guard row >= 0, let item = outline.item(atRow: row) as? VectorOutlineItem else { return }
        let name = sender.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { refreshNow(); return }
        commit(L("Rename")) { $0.modify(item.id) { $0.name = name } }
    }

    /// Moves `id` into `parent` (nil = layer list) at display position `displayIndex` (topmost first; -1 = on top).
    @discardableResult
    func move(_ id: UUID, toParent parentID: UUID?, displayIndex: Int) -> Bool {
        guard let source = doc.path(of: id) else { return false }
        let isLayer = source.count == 1
        let parent: [Int]
        if let parentID {
            guard !isLayer, let p = doc.path(of: parentID), doc.object(at: p)?.isGroup == true, !p.starts(with: source) else { return false }
            parent = p
        } else {
            guard isLayer else { return false }
            parent = []
        }
        commit(L("Reorder")) { d in
            let parentWorld = d.worldTransform(at: parent)
            let fromParent = d.parentTransform(at: source)
            let sameParent = Array(source.dropLast()) == parent
            let n = d.children(of: parent).count
            var k = displayIndex < 0 ? 0 : displayIndex
            if sameParent, n - 1 - source.last! < k { k -= 1 }
            guard var o = d.remove(at: source) else { return }
            // Paths shift when the source sat before the target parent among the same siblings.
            let target = d.path(of: parentID ?? UUID()) ?? parent
            if !isLayer { o.transform = o.transform.concatenating(fromParent).concatenating(parentWorld.inverted()) }
            let count = d.children(of: parentID == nil ? [] : target).count
            d.insert(o, parent: parentID == nil ? [] : target, at: count - min(max(0, k), count))
        }
        return true
    }
}

/// Keeps the save panel's file type and raster options in step with the chosen format.
final class SavePanelFormatHandler: NSObject {
    let panel: NSSavePanel
    let formats: [VectorWindowController.SaveFormat]
    let format: NSPopUpButton, scale: NSPopUpButton, transparent: NSButton

    init(panel: NSSavePanel, formats: [VectorWindowController.SaveFormat], format: NSPopUpButton, scale: NSPopUpButton, transparent: NSButton) {
        self.panel = panel; self.formats = formats; self.format = format; self.scale = scale; self.transparent = transparent
    }

    @objc func changed(_ sender: Any?) {
        let f = formats[max(0, format.indexOfSelectedItem)]
        panel.allowedContentTypes = [f.type]
        scale.isEnabled = f.isRaster
        transparent.isEnabled = f.isRaster && f != .jpeg
    }
}

// MARK: - Layers outline

final class VectorOutlineItem: NSObject {
    static let pasteboardType = NSPasteboard.PasteboardType("com.off42.img42.vector-object")
    let id: UUID
    init(id: UUID) { self.id = id }
}

final class VectorLayerCell: NSTableCellView {
    let eye = NSButton()
    let lock = NSButton()
    let name = NSTextField(labelWithString: "")

    init(owner: VectorWindowController) {
        super.init(frame: .zero)
        for b in [eye, lock] {
            b.isBordered = false
            b.imagePosition = .imageOnly
            b.bezelStyle = .accessoryBarAction
            b.target = owner
            b.translatesAutoresizingMaskIntoConstraints = false
            b.widthAnchor.constraint(equalToConstant: 20).isActive = true
        }
        eye.action = #selector(VectorWindowController.toggleVisibilityAction(_:))
        lock.action = #selector(VectorWindowController.toggleLockAction(_:))
        eye.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.layers.visible")
        lock.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.layers.lock")
        name.isEditable = true
        name.lineBreakMode = .byTruncatingTail
        name.target = owner
        name.action = #selector(VectorWindowController.renameAction(_:))
        name.translatesAutoresizingMaskIntoConstraints = false
        name.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        textField = name
        let stack = NSStackView(views: [name, eye, lock])
        stack.spacing = 2
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor), stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -4),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    func show(_ o: VObject, isLayer: Bool) {
        name.stringValue = o.name
        name.font = isLayer ? .systemFont(ofSize: NSFont.systemFontSize, weight: .semibold) : .systemFont(ofSize: NSFont.systemFontSize)
        name.textColor = o.visible ? .labelColor : .tertiaryLabelColor
        eye.image = NSImage.suite(o.visible ? "eye" : "eye.slash", o.visible ? L("Hide") : L("Show"))
        eye.toolTip = o.visible ? L("Hide") : L("Show")
        lock.image = NSImage.suite(o.locked ? "lock.fill" : "lock", o.locked ? L("Unlock") : L("Lock"))
        lock.toolTip = o.locked ? L("Unlock") : L("Lock")
        lock.alphaValue = o.locked ? 1 : 0.35
        eye.alphaValue = o.visible ? 0.8 : 0.35
    }
}

extension VectorWindowController: NSOutlineViewDataSource, NSOutlineViewDelegate {
    private func children(of item: Any?) -> [VObject] {
        guard let item = item as? VectorOutlineItem else { return doc.layers }
        return doc.object(item.id)?.children ?? []
    }

    func outlineView(_ outlineView: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int { children(of: item).count }

    func outlineView(_ outlineView: NSOutlineView, child index: Int, ofItem item: Any?) -> Any {
        let list = children(of: item)
        return outlineItem(list[list.count - 1 - index].id)  // topmost first
    }

    func outlineView(_ outlineView: NSOutlineView, isItemExpandable item: Any) -> Bool {
        guard let item = item as? VectorOutlineItem else { return false }
        return doc.object(item.id)?.isGroup == true
    }

    func outlineView(_ outlineView: NSOutlineView, viewFor tableColumn: NSTableColumn?, item: Any) -> NSView? {
        guard let item = item as? VectorOutlineItem, let path = doc.path(of: item.id), let o = doc.object(at: path) else { return nil }
        let cell = outlineView.makeView(withIdentifier: NSUserInterfaceItemIdentifier("IMG42.vector.layerCell"), owner: nil) as? VectorLayerCell
            ?? { let c = VectorLayerCell(owner: self); c.identifier = NSUserInterfaceItemIdentifier("IMG42.vector.layerCell"); return c }()
        cell.show(o, isLayer: path.count == 1)
        return cell
    }

    func outlineViewSelectionDidChange(_ notification: Notification) { outlineSelectionChanged() }
    func outlineViewItemDidExpand(_ notification: Notification) {
        if let i = notification.userInfo?["NSObject"] as? VectorOutlineItem { setExpanded(i.id, true) }
    }
    func outlineViewItemDidCollapse(_ notification: Notification) {
        if let i = notification.userInfo?["NSObject"] as? VectorOutlineItem { setExpanded(i.id, false) }
    }

    func outlineView(_ outlineView: NSOutlineView, pasteboardWriterForItem item: Any) -> NSPasteboardWriting? {
        guard let item = item as? VectorOutlineItem else { return nil }
        let p = NSPasteboardItem()
        p.setString(item.id.uuidString, forType: VectorOutlineItem.pasteboardType)
        return p
    }

    func outlineView(_ outlineView: NSOutlineView, validateDrop info: NSDraggingInfo, proposedItem item: Any?, proposedChildIndex index: Int) -> NSDragOperation {
        guard let s = info.draggingPasteboard.string(forType: VectorOutlineItem.pasteboardType), let id = UUID(uuidString: s),
              let source = doc.path(of: id) else { return [] }
        let target = item as? VectorOutlineItem
        if source.count == 1 { return target == nil ? .move : [] }
        guard let target, let tp = doc.path(of: target.id), doc.object(at: tp)?.isGroup == true, !tp.starts(with: source) else { return [] }
        return .move
    }

    func outlineView(_ outlineView: NSOutlineView, acceptDrop info: NSDraggingInfo, item: Any?, childIndex index: Int) -> Bool {
        guard let s = info.draggingPasteboard.string(forType: VectorOutlineItem.pasteboardType), let id = UUID(uuidString: s) else { return false }
        return move(id, toParent: (item as? VectorOutlineItem)?.id, displayIndex: index)
    }
}
