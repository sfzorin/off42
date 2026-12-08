import AppKit
import Shared
import PDFKit
import UniformTypeIdentifiers

/// File › Save As… (approved 2026-12-08): every output is a format here, with its options in the panel; there is no
/// separate Export. PDF converts the window to the new file; the other formats are written beside it.
struct PDFSaveFormat {
    enum Kind { case pdf, pdfa, protected, smaller, word, rtf, text, html, png, jpeg }
    let kind: Kind
    let title: String
    let ext: String

    static var all: [PDFSaveFormat] {
        [
            PDFSaveFormat(kind: .pdf, title: "PDF (.pdf)", ext: "pdf"),
            PDFSaveFormat(kind: .smaller, title: L("PDF, smaller file (.pdf)"), ext: "pdf"),
            PDFSaveFormat(kind: .protected, title: L("PDF with a password (.pdf)"), ext: "pdf"),
            PDFSaveFormat(kind: .pdfa, title: "PDF/A-2b (.pdf)", ext: "pdf"),
            PDFSaveFormat(kind: .word, title: "Word (.docx)", ext: "docx"),
            PDFSaveFormat(kind: .rtf, title: "Rich Text (.rtf)", ext: "rtf"),
            PDFSaveFormat(kind: .text, title: L("Plain Text (.txt)"), ext: "txt"),
            PDFSaveFormat(kind: .html, title: "HTML (.html)", ext: "html"),
            PDFSaveFormat(kind: .png, title: L("PNG Images (one per page)"), ext: "png"),
            PDFSaveFormat(kind: .jpeg, title: L("JPEG Images (one per page)"), ext: "jpg"),
        ]
    }

    /// One line in the panel saying what the format keeps and where the window stays.
    func warning(document name: String) -> String? {
        switch kind {
        case .pdf: return nil
        case .smaller: return L("Pictures are recompressed at the chosen quality. This window stays with %@.", name)
        case .protected: return L("The copy opens only with the password. This window stays with %@.", name)
        case .pdfa: return L("For archiving: fonts embedded, no attachments or scripts. This window stays with %@.", name)
        case .word, .rtf, .html: return L("Text and pictures are converted; the page layout may change. This window stays with %@.", name)
        case .text: return L("Only the text is kept. This window stays with %@.", name)
        case .png, .jpeg: return L("Each page becomes a picture named after the file. This window stays with %@.", name)
        }
    }
}

final class PDFSaveAccessory: NSObject {
    let formats = PDFSaveFormat.all
    let popup = NSPopUpButton(frame: .zero, pullsDown: false)
    let warning = NSTextField(wrappingLabelWithString: "")
    let quality = NSPopUpButton(frame: .zero, pullsDown: false)
    let password = NSSecureTextField()
    let repeatPassword = NSSecureTextField()
    let resolution = NSPopUpButton(frame: .zero, pullsDown: false)
    let pages = NSPopUpButton(frame: .zero, pullsDown: false)
    let view = NSStackView()
    private let qualityRow: NSStackView
    private let passwordGrid: NSGridView
    private let imageRow: NSStackView
    private let documentName: String
    weak var panel: NSSavePanel?

    init(documentName: String, hasSelection: Bool) {
        self.documentName = documentName
        popup.addItems(withTitles: formats.map(\.title))
        popup.identifier = NSUserInterfaceItemIdentifier("PDF42.saveFormat")
        quality.addItems(withTitles: PDFCompressor.Level.allCases.map(\.title))
        quality.selectItem(at: PDFCompressor.Level.balanced.rawValue)
        quality.identifier = NSUserInterfaceItemIdentifier("PDF42.saveQuality")
        resolution.addItems(withTitles: ["72 dpi", "150 dpi", "200 dpi", "300 dpi"])
        resolution.selectItem(at: 2)
        pages.addItems(withTitles: [L("All pages"), L("Selected pages")])
        pages.isEnabled = hasSelection
        warning.textColor = .secondaryLabelColor
        warning.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        warning.preferredMaxLayoutWidth = 440
        warning.identifier = NSUserInterfaceItemIdentifier("PDF42.saveWarning")
        qualityRow = NSStackView(views: [NSTextField(labelWithString: L("Quality:")), quality])
        passwordGrid = NSGridView(views: [[NSTextField(labelWithString: L("Password:")), password],
                                          [NSTextField(labelWithString: L("Repeat:")), repeatPassword]])
        passwordGrid.column(at: 0).xPlacement = .trailing
        password.widthAnchor.constraint(equalToConstant: 200).isActive = true
        repeatPassword.widthAnchor.constraint(equalToConstant: 200).isActive = true
        imageRow = NSStackView(views: [NSTextField(labelWithString: L("Resolution:")), resolution, pages])
        super.init()
        let row = NSStackView(views: [NSTextField(labelWithString: L("Format:")), popup])
        view.orientation = .vertical
        view.alignment = .centerX
        view.spacing = 8
        view.edgeInsets = NSEdgeInsets(top: 12, left: 20, bottom: 12, right: 20)
        view.detachesHiddenViews = true
        for v in [row, warning, qualityRow, passwordGrid, imageRow] as [NSView] { view.addArrangedSubview(v) }
        popup.target = self
        popup.action = #selector(formatChanged)
    }

    var format: PDFSaveFormat { formats[max(0, popup.indexOfSelectedItem)] }

    @objc func formatChanged() {
        let f = format
        warning.stringValue = f.warning(document: documentName) ?? ""
        warning.isHidden = warning.stringValue.isEmpty
        qualityRow.isHidden = f.kind != .smaller
        passwordGrid.isHidden = f.kind != .protected
        imageRow.isHidden = f.kind != .png && f.kind != .jpeg
        view.layoutSubtreeIfNeeded()
        view.frame.size = NSSize(width: max(480, view.fittingSize.width), height: view.fittingSize.height)
        guard let panel else { return }
        panel.allowedContentTypes = [UTType(filenameExtension: f.ext) ?? .data]
        let base = (panel.nameFieldStringValue as NSString).deletingPathExtension
        var name = base.isEmpty ? documentName : base
        for suffix in [" (compressed)", " (protected)", " (PDF-A)"] where name.hasSuffix(suffix) { name = String(name.dropLast(suffix.count)) }
        switch f.kind {
        case .smaller: name += " (compressed)"
        case .protected: name += " (protected)"
        case .pdfa: name += " (PDF-A)"
        default: break
        }
        panel.nameFieldStringValue = name + "." + f.ext
        panel.accessoryView = view
    }
}

extension PDFDoc {
    override func saveAs(_ sender: Any?) {
        guard let editor, ProcessInfo.processInfo.environment["K42_SCRIPT"] == nil else { super.saveAs(sender); return }
        editor.runSaveAsPanel()
    }
}

extension EditorWindowController {
    func runSaveAsPanel() {
        guard let doc = pdfDoc, let window else { return }
        prepareForSave()
        let name = doc.fileURL?.deletingPathExtension().lastPathComponent ?? doc.displayName ?? L("Document")
        let accessory = PDFSaveAccessory(documentName: name, hasSelection: sidebar.thumbnails.selectedPages.count > 1 || pageGrid.selectedPages.count > 1)
        let panel = NSSavePanel()
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false
        panel.allowsOtherFileTypes = false
        if let dir = doc.fileURL?.deletingLastPathComponent() { panel.directoryURL = dir }
        panel.nameFieldStringValue = name
        accessory.panel = panel
        accessory.formatChanged()
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url, let self else { return }
            withExtendedLifetime(accessory) {}
            self.save(as: accessory, to: url)
        }
    }

    private func save(as accessory: PDFSaveAccessory, to url: URL) {
        guard let doc = pdfDoc, let window else { return }
        let f = accessory.format
        do {
            switch f.kind {
            case .pdf:
                doc.save(to: url, ofType: "com.adobe.pdf", for: .saveAsOperation) { [weak self] error in
                    if let error { self?.presentError(error) }
                }
            case .pdfa:
                exportPDFA(to: url)
            case .protected:
                guard !accessory.password.stringValue.isEmpty, accessory.password.stringValue == accessory.repeatPassword.stringValue else {
                    let e = NSAlert()
                    e.messageText = L("Passwords do not match")
                    e.beginSheetModal(for: window)
                    return
                }
                try PDFOutput.protectedData(exportSnapshot(), password: accessory.password.stringValue).write(to: url, options: .atomic)
                banner.show(.success, L("Saved: %@", url.lastPathComponent))
            case .smaller:
                let level = PDFCompressor.Level(rawValue: accessory.quality.indexOfSelectedItem) ?? .balanced
                let bytes = try doc.data(ofType: "com.adobe.pdf")
                guard let snapshot = PDFDocument(data: bytes) else { throw CocoaError(.fileReadCorruptFile) }
                guard let compressed = try PDFCompressor.compress(snapshot, level: level, original: bytes.count) else { throw CocoaError(.fileWriteUnknown) }
                let data = DocumentWriter.apply(compressed, extras: DocumentExtras.read(bytes, pdf: snapshot), pdf: snapshot)
                let smaller = data.count < bytes.count ? data : bytes
                try smaller.write(to: url, options: .atomic)
                banner.show(.success, L("Saved: %@", L("%@ → %@", PDFCompressor.sizeText(bytes.count), PDFCompressor.sizeText(smaller.count))))
            case .word, .rtf, .text, .html:
                try exportTextData(format: f.ext).write(to: url, options: .atomic)
                banner.show(.success, L("Saved: %@", url.lastPathComponent))
            case .png, .jpeg:
                let snapshot = try exportSnapshot()
                let selected = accessory.pages.indexOfSelectedItem == 1 ? targetIndices : Array(0..<snapshot.pageCount)
                let dpi = [72.0, 150, 200, 300][min(3, max(0, accessory.resolution.indexOfSelectedItem))]
                let base = url.deletingPathExtension().lastPathComponent, dir = url.deletingLastPathComponent()
                let requested = selected.map { dir.appendingPathComponent("\(base) — \($0 + 1).\(f.ext)") }
                guard let outputs = BatchExport.chooseDestinations(requested) else { return }
                try PDFOutput.writeImages(snapshot, pages: selected, dpi: dpi, jpeg: f.kind == .jpeg, to: outputs)
                banner.show(.success, L("Saved %d files", outputs.count))
            }
        } catch { presentError(error) }
    }
}
