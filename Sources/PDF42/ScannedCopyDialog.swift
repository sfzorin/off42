import AppKit
import Shared
import PDFKit
import UniformTypeIdentifiers

extension EditorWindowController {
    /// A raster copy needs permission to extract page content and to reproduce it at the requested resolution.
    static func canMakeScannedCopy(_ doc: PDFDoc) -> Bool {
        let pdf = doc.pdf
        return !pdf.isLocked && pdf.pageCount > 0 &&
            (!pdf.isEncrypted || pdf.permissionsStatus == .owner || (pdf.allowsCopying && pdf.allowsPrinting))
    }

    static func scannedCopyDPIs(for doc: PDFDoc) -> [Int] {
        let document = doc.pdf
        guard canMakeScannedCopy(doc) else { return [] }
        if !document.isEncrypted || document.permissionsStatus == .owner { return ScannedCopy.supportedDPIs }
        let limit = doc.sourceRasterCopyLimit
        return ScannedCopy.supportedDPIs.filter { $0 <= limit }
    }

    @objc func makeScannedCopyAction(_ sender: Any?) {
        guard let doc = pdfDoc, let pdf, let window, window.attachedSheet == nil else { return }
        let resolutions = Self.scannedCopyDPIs(for: doc)
        guard !resolutions.isEmpty else { presentError(CocoaError(.fileReadNoPermission)); return }
        prepareForSave()
        let source: Data
        do { source = try Self.scannedSnapshot(doc) } catch { presentError(error); return }
        let current = pdfView.currentPage.map(pdf.index(for:)) ?? 0
        let filename = doc.fileURL?.deletingPathExtension().lastPathComponent ?? doc.displayName ?? L("Document")
        let dialog = ScannedCopyDialog(source: source, sourceURL: doc.fileURL, pageIndex: (0..<pdf.pageCount).contains(current) ? current : 0,
                                       resolutions: resolutions, suggestedName: L("%@ (scanned).pdf", filename))
        dialog.present(for: window) { [weak self] url in
            self?.banner.show(.success, L("Scanned copy saved: %@", url.lastPathComponent))
        }
    }

    static func scannedSnapshot(_ doc: PDFDoc) throws -> Data {
        let pdf = doc.pdf
        guard !scannedCopyDPIs(for: doc).isEmpty else { throw CocoaError(.fileReadNoPermission) }
        if pdf.isEncrypted {
            // A normal PDFKit save retains the reader password. Build a readable snapshot while
            // the regular Save path is temporarily holding back overlays for baking and redaction.
            let baked = PageOverlay.bake(pdf, keepTemporary: doc.keepCompareHighlights, serialize: { live in
                let detached = PDFDocument()
                for index in 0..<live.pageCount {
                    guard let page = live.page(at: index)?.copy() as? PDFPage else { return nil }
                    detached.insert(page, at: index)
                }
                return detached.dataRepresentation()
            })
            guard let bytes = baked?.data else { throw CocoaError(.fileWriteUnknown) }
            return AcroFormFixer.ensureFields(bytes)
        }
        if !doc.isDocumentEdited, !doc.keepCompareHighlights, doc.extras.dirty.isEmpty,
           doc.undoManager?.canUndo != true, let original = doc.originalData { return original }
        return try doc.data(ofType: "com.adobe.pdf")
    }
}

final class ScannedCopyDialog: NSObject, NSOpenSavePanelDelegate {
    let sheet = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 610, height: 390),
                        styleMask: [.titled], backing: .buffered, defer: false)
    let dpi = NSPopUpButton()
    let mode = NSPopUpButton()
    let texture = NSPopUpButton()
    let straighten = NSButton(checkboxWithTitle: L("Straighten pages"), target: nil, action: nil)
    let tilt = NSButton(checkboxWithTitle: L("Slight page tilt"), target: nil, action: nil)
    let preview = NSImageView()
    let save = NSButton(title: L("Save Copy…"), target: nil, action: nil)
    let cancel = NSButton(title: L("Cancel"), target: nil, action: nil)
    private let status = NSTextField(wrappingLabelWithString: "")
    private let progress = NSProgressIndicator()
    private let workers = OperationQueue()
    private let source: Data
    private let sourceURL: URL?
    private let pageIndex: Int
    private let suggestedName: String
    private weak var owner: NSWindow?
    private var completed: ((URL) -> Void)?
    private var savePanel: NSSavePanel?
    private var current: BlockOperation?
    private var exporting = false

    init(source: Data, sourceURL: URL?, pageIndex: Int, resolutions: [Int], suggestedName: String) {
        self.source = source
        self.sourceURL = sourceURL
        self.pageIndex = pageIndex
        self.suggestedName = suggestedName
        super.init()
        workers.maxConcurrentOperationCount = 1
        workers.qualityOfService = .userInitiated
        sheet.title = L("Make Scanned Copy")
        sheet.isReleasedWhenClosed = false
        sheet.identifier = NSUserInterfaceItemIdentifier("ScannedCopy")
        dpi.addItems(withTitles: resolutions.map { "\($0) DPI" })
        dpi.selectItem(at: resolutions.firstIndex(of: 200) ?? max(0, resolutions.count - 1))
        for (item, resolution) in zip(dpi.itemArray, resolutions) { item.tag = resolution }
        mode.addItems(withTitles: [L("In colour"), L("Greyscale")])
        texture.addItems(withTitles: [L("Clean"), L("Light grain"), L("Heavy grain")])
        texture.selectItem(at: 1)
        straighten.state = .on
        for control in [dpi, mode, texture, straighten, tilt] as [NSControl] {
            control.target = self
            control.action = #selector(settingsChanged)
        }
        save.target = self
        save.action = #selector(chooseDestination)
        save.keyEquivalent = "\r"
        cancel.target = self
        cancel.action = #selector(cancelClicked)
        cancel.keyEquivalent = "\u{1b}"
        setupLayout()
    }

    private func setupLayout() {
        let resolutionLabel = NSTextField(labelWithString: L("Resolution:"))
        let colourLabel = NSTextField(labelWithString: L("Colour"))
        let textureLabel = NSTextField(labelWithString: L("Scanner texture"))
        dpi.setAccessibilityLabel(resolutionLabel.stringValue)
        mode.setAccessibilityLabel(colourLabel.stringValue)
        texture.setAccessibilityLabel(textureLabel.stringValue)
        preview.setAccessibilityLabel(L("Preview"))
        preview.imageScaling = .scaleProportionallyUpOrDown
        preview.wantsLayer = true
        preview.layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor
        let grid = NSGridView(views: [[resolutionLabel, dpi], [colourLabel, mode], [textureLabel, texture]])
        grid.column(at: 0).xPlacement = .trailing
        grid.rowSpacing = 8
        let settings = NSStackView(views: [grid, straighten, tilt])
        settings.orientation = .vertical
        settings.alignment = .leading
        settings.spacing = 10
        let content = NSView()
        for view in [preview, settings] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            content.addSubview(view)
        }
        let width = max(610, 40 + 250 + 20 + settings.fittingSize.width)
        let note = NSTextField(wrappingLabelWithString: L("Each page becomes an image. Searchable text, links, and digital signatures stay in the original."))
        note.textColor = .secondaryLabelColor
        note.preferredMaxLayoutWidth = width - 40
        status.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        status.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        progress.style = .spinning
        progress.controlSize = .small
        progress.isDisplayedWhenStopped = false
        let buttons = NSStackView(views: [progress, status, NSView(), cancel, save])
        buttons.spacing = 8
        let stack = NSStackView(views: [note, content, buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 14
        stack.translatesAutoresizingMaskIntoConstraints = false
        let area = NSView()
        sheet.contentView = area
        area.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: area.leadingAnchor, constant: 20),
            stack.trailingAnchor.constraint(equalTo: area.trailingAnchor, constant: -20),
            stack.topAnchor.constraint(equalTo: area.topAnchor, constant: 16),
            stack.bottomAnchor.constraint(equalTo: area.bottomAnchor, constant: -16),
            note.widthAnchor.constraint(equalTo: stack.widthAnchor),
            content.widthAnchor.constraint(equalTo: stack.widthAnchor),
            buttons.widthAnchor.constraint(equalTo: stack.widthAnchor),
            content.heightAnchor.constraint(equalToConstant: 245),
            preview.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            preview.topAnchor.constraint(equalTo: content.topAnchor),
            preview.bottomAnchor.constraint(equalTo: content.bottomAnchor),
            preview.widthAnchor.constraint(equalToConstant: 250),
            settings.leadingAnchor.constraint(equalTo: preview.trailingAnchor, constant: 20),
            settings.centerYAnchor.constraint(equalTo: content.centerYAnchor),
            settings.trailingAnchor.constraint(lessThanOrEqualTo: content.trailingAnchor),
        ])
        sheet.setContentSize(NSSize(width: width, height: note.fittingSize.height + 245 + buttons.fittingSize.height + 60))
    }

    func present(for owner: NSWindow, completion: @escaping (URL) -> Void) {
        self.owner = owner
        completed = completion
        NotificationCenter.default.addObserver(self, selector: #selector(cancelClicked), name: NSWindow.willCloseNotification, object: owner)
        showSettings(for: owner)
        settingsChanged()
    }

    private func showSettings(for owner: NSWindow) {
        owner.beginSheet(sheet) { [self] _ in
            guard self.owner != nil, let panel = savePanel else { return }
            panel.beginSheetModal(for: owner) { [self] response in
                let destination = panel.url
                savePanel = nil
                guard self.owner != nil else { return }
                showSettings(for: owner)
                if response == .OK, let destination { startExport(to: destination) }
            }
        }
    }

    private var options: ScannedCopy.Options {
        var result = ScannedCopy.Options()
        result.dpi = dpi.selectedTag()
        result.colorMode = mode.indexOfSelectedItem == 0 ? .color : .grayscale
        result.effect = [0.0, 0.25, 0.65][texture.indexOfSelectedItem]
        result.tiltDegrees = tilt.state == .on ? 0.65 : 0
        result.autoDeskew = straighten.state == .on
        return result
    }

    @objc private func settingsChanged() {
        guard !exporting else { return }
        current?.cancel()
        preview.image = nil
        save.isEnabled = false
        progress.startAnimation(nil)
        status.stringValue = L("Preparing preview…")
        let operation = BlockOperation()
        current = operation
        operation.addExecutionBlock { [weak self, weak operation, source, pageIndex, options] in
            guard let operation, !operation.isCancelled else { return }
            let result = Result { try ScannedCopy.preview(source: source, pageIndex: pageIndex, options: options,
                                                          isCancelled: { operation.isCancelled }) }
            DispatchQueue.main.async {
                guard let self, self.current === operation, !operation.isCancelled else { return }
                self.progress.stopAnimation(nil)
                switch result {
                case .success(let image):
                    self.preview.image = NSImage(cgImage: image, size: NSSize(width: image.width, height: image.height))
                    self.status.stringValue = ""
                    self.save.isEnabled = true
                case .failure(let error):
                    self.status.stringValue = error.localizedDescription
                }
            }
        }
        workers.addOperation(operation)
    }

    @objc private func chooseDestination() {
        guard !exporting, savePanel == nil, let owner else { return }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.pdf]
        panel.nameFieldStringValue = suggestedName
        panel.directoryURL = sourceURL?.deletingLastPathComponent()
        panel.delegate = self
        savePanel = panel
        owner.endSheet(sheet)
    }

    func panel(_ sender: Any, validate url: URL) throws {
        guard let sourceURL else { return }
        let a = url.resolvingSymlinksInPath().standardizedFileURL, b = sourceURL.resolvingSymlinksInPath().standardizedFileURL
        let lhs = try? a.resourceValues(forKeys: [.fileResourceIdentifierKey]).fileResourceIdentifier
        let rhs = try? b.resourceValues(forKeys: [.fileResourceIdentifierKey]).fileResourceIdentifier
        if a == b || (lhs != nil && rhs != nil && (lhs as? NSObject)?.isEqual(rhs) == true) {
            throw NSError(domain: NSCocoaErrorDomain, code: NSFileWriteInvalidFileNameError,
                          userInfo: [NSLocalizedDescriptionKey: L("Choose a different file to preserve the original.")])
        }
    }

    private func setExporting(_ value: Bool) {
        exporting = value
        for control in [dpi, mode, texture, straighten, tilt, save] as [NSControl] { control.isEnabled = !value }
        if value { progress.startAnimation(nil) } else { progress.stopAnimation(nil) }
    }

    func startExport(to url: URL) {
        guard !exporting, owner != nil else { return }
        setExporting(true)
        status.stringValue = ""
        let operation = BlockOperation()
        current = operation
        operation.addExecutionBlock { [weak self, weak operation, source, sourceURL, options] in
            guard let operation, !operation.isCancelled else { return }
            let result = Result {
                try ScannedCopy.export(source: source, sourceURL: sourceURL, to: url, options: options,
                                       isCancelled: { operation.isCancelled }) { page, total in
                    DispatchQueue.main.async { [weak self] in
                        guard self?.current === operation, !operation.isCancelled else { return }
                        self?.status.stringValue = L("Rendering page %ld of %ld…", min(page + 1, total), total)
                    }
                }
            }
            DispatchQueue.main.async {
                guard let self, self.current === operation, !operation.isCancelled else { return }
                self.setExporting(false)
                switch result {
                case .success:
                    self.completed?(url)
                    self.finish()
                case .failure(let error):
                    self.status.stringValue = error.localizedDescription
                }
            }
        }
        workers.addOperation(operation)
    }

    @objc private func cancelClicked() {
        current?.cancel()
        finish()
    }

    private func finish() {
        guard let owner else { return }
        self.owner = nil
        completed = nil
        NotificationCenter.default.removeObserver(self)
        savePanel?.cancel(nil)
        if sheet.sheetParent === owner { owner.endSheet(sheet) }
    }
}
