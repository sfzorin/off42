import AppKit
import Shared
import UniformTypeIdentifiers

/// A format File › Save As… writes. There is no separate Export: other formats and PDF are chosen here.
struct SaveFormat: Equatable {
    let title: String
    let ext: String
    /// NSDocument type name (Info.plist content type).
    let typeName: String
    /// How much formatting the format holds: 0 text, 1 Markdown, 2 HTML, 3 word-processor documents.
    let richness: Int

    init(_ title: String, _ ext: String, _ typeName: String, _ richness: Int) {
        self.title = title
        self.ext = ext
        self.typeName = typeName
        self.richness = richness
    }

    static let pdfType = "com.adobe.pdf"
    static let epubType = "org.idpf.epub-container"

    /// DOC42 does not edit the result: the file is written beside the document and the window stays with it.
    /// (PDF cannot be edited; EPUB only ever opens as an untitled import.)
    var isCopy: Bool { typeName == Self.pdfType || typeName == Self.epubType }

    static var all: [SaveFormat] {
        [
            SaveFormat("Word (.docx)", "docx", "org.openxmlformats.wordprocessingml.document", 3),
            SaveFormat("Word 97 (.doc)", "doc", "com.microsoft.word.doc", 3),
            SaveFormat("OpenDocument (.odt)", "odt", "org.oasis-open.opendocument.text", 3),
            SaveFormat("Rich Text (.rtf)", "rtf", "public.rtf", 3),
            SaveFormat("Markdown (.md)", "md", "net.daringfireball.markdown", 1),
            SaveFormat("HTML (.html)", "html", "public.html", 2),
            SaveFormat(L("Plain Text") + " (.txt)", "txt", "public.plain-text", 0),
            SaveFormat("EPUB (.epub)", "epub", epubType, 3),
            SaveFormat("PDF (.pdf)", "pdf", pdfType, 3),
        ]
    }
}

extension TextDocument {
    /// Formats Save As offers, and the one selected first (the document's own format). A source file
    /// (.rs, .json…) keeps its own type and extension as the first entry.
    func saveFormats() -> (formats: [SaveFormat], current: Int) {
        var formats = SaveFormat.all
        let ext = fileURL?.pathExtension.lowercased() ?? ""
        if let language = sourceLanguage, markup == nil {
            if ext.isEmpty || ext == "txt" || ext == "text" { return (formats, formats.firstIndex { $0.ext == "txt" } ?? 0) }
            let own = SaveFormat("\(language.name) (.\(ext))", ext, fileType ?? "public.plain-text", 0)
            formats.insert(own, at: 0)
            return (formats, 0)
        }
        let type = fileType ?? ""
        let index: Int?
        if let kind = markup?.kind ?? Self.markupKind(type) {
            index = formats.firstIndex { $0.ext == (kind == .markdown ? "md" : "html") }
        } else {
            switch Self.documentType(for: type) {
            case .docFormat: index = formats.firstIndex { $0.ext == "doc" }
            case .openDocument: index = formats.firstIndex { $0.ext == "odt" }
            case .rtf, .rtfd: index = formats.firstIndex { $0.ext == "rtf" }
            default: index = nil
            }
        }
        return (formats, index ?? 0)
    }

    /// How much formatting this document has: Markdown/HTML as their files, text files none, others full.
    var formatRichness: Int {
        if let kind = markup?.kind { return kind == .markdown ? 1 : 2 }
        if sourceLanguage != nil { return 0 }
        return 3
    }

    /// One line shown in the save panel before saving, when the chosen format holds less than the document has.
    func saveWarning(for format: SaveFormat) -> String? {
        let name = fileURL?.lastPathComponent ?? displayName ?? L("Document")
        if format.typeName == SaveFormat.pdfType {
            return L("PDF can't be edited. This window stays with %@; the PDF is saved alongside.", name)
        }
        if format.typeName == SaveFormat.epubType {
            return L("EPUB is saved as a copy. This window stays with %@.", name)
        }
        guard formatRichness > format.richness else { return nil }
        switch format.ext {
        case "md": return L("Markdown keeps headings, emphasis, lists, links, images and tables; colour, alignment, fonts and page setup are not saved.")
        case "txt": return L("Plain text keeps only the text; all formatting is dropped.")
        case "html": return L("HTML does not keep page setup, headers or footers.")
        default: return format.richness == 0 ? L("Plain text keeps only the text; all formatting is dropped.") : nil
        }
    }

    /// A conversion into a text-backed format the document is not yet: reread so views and tools follow the new file.
    func savingConverts(to format: SaveFormat) -> Bool {
        switch format.richness {
        case 1: return markup?.kind != .markdown
        case 2: return format.ext == "html" && markup?.kind != .html
        case 0: return sourceLanguage == nil || markup != nil
        default: return false
        }
    }
}

/// Save panel accessory: format popup, the loss warning and, for PDF, the old Export as PDF options.
final class SaveAsAccessory: NSObject, NSOpenSavePanelDelegate {
    let formats: [SaveFormat]
    let popup = NSPopUpButton(frame: .zero, pullsDown: false)
    let warning = NSTextField(wrappingLabelWithString: "")
    let range = NSPopUpButton(frame: .zero, pullsDown: false)
    let pages = NSTextField(string: "")
    let quality = NSPopUpButton(frame: .zero, pullsDown: false)
    let bookmarks = NSButton(checkboxWithTitle: L("Export headings as bookmarks"), target: nil, action: nil)
    let comments = NSButton(checkboxWithTitle: L("Export comments as notes"), target: nil, action: nil)
    static let qualities: [CGFloat] = [1, 0.9, 0.75, 0.5, 0.3]
    let view = NSStackView()
    let pdfGrid: NSGridView
    private weak var document: TextDocument?
    weak var panel: NSSavePanel?
    /// Extension of the open file, kept when its own format stays selected (.markdown, .htm).
    private let ownExtension: String?
    private let ownIndex: Int

    /// `copies: false` leaves out PDF and EPUB: the save before closing a new document must give it a file.
    init(document: TextDocument, options: PDFOptions, copies: Bool = true) {
        self.document = document
        var (formats, current) = document.saveFormats()
        if !copies {
            let own = formats[current]
            formats.removeAll(where: \.isCopy)
            current = formats.firstIndex(of: own) ?? 0
        }
        self.formats = formats
        ownIndex = current
        let ext = document.fileURL?.pathExtension
        ownExtension = ext.flatMap { UTType(filenameExtension: $0)?.conforms(to: UTType(formats[current].typeName) ?? .data) == true ? $0 : nil }
        popup.addItems(withTitles: formats.map(\.title))
        popup.selectItem(at: current)
        popup.identifier = NSUserInterfaceItemIdentifier("DOC42.saveFormat")
        range.addItems(withTitles: [L("All pages"), L("Pages:")])
        range.selectItem(at: options.pages.isEmpty ? 0 : 1)
        pages.stringValue = options.pages
        pages.placeholderString = L("For example: 1-3, 5")
        quality.addItems(withTitles: [L("Original pictures"), "90%", "75%", "50%", "30%"])
        quality.selectItem(at: Self.qualities.firstIndex(of: options.quality) ?? 0)
        bookmarks.state = options.bookmarks ? .on : .off
        comments.state = options.comments ? .on : .off
        warning.textColor = .secondaryLabelColor
        warning.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        warning.preferredMaxLayoutWidth = 440
        warning.identifier = NSUserInterfaceItemIdentifier("DOC42.saveWarning")
        for v in [range, pages, quality] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            v.widthAnchor.constraint(equalToConstant: 220).isActive = true
        }
        pdfGrid = NSGridView(views: [[NSTextField(labelWithString: L("Range:")), range], [NSGridCell.emptyContentView, pages],
                                     [NSTextField(labelWithString: L("Image quality:")), quality],
                                     [NSGridCell.emptyContentView, bookmarks], [NSGridCell.emptyContentView, comments]])
        pdfGrid.rowSpacing = 6
        pdfGrid.column(at: 0).xPlacement = .trailing
        super.init()
        let row = NSStackView(views: [NSTextField(labelWithString: L("Format:")), popup])
        view.orientation = .vertical
        view.alignment = .centerX
        view.spacing = 8
        view.edgeInsets = NSEdgeInsets(top: 12, left: 20, bottom: 12, right: 20)
        view.detachesHiddenViews = true
        for v in [row, warning, pdfGrid] as [NSView] { view.addArrangedSubview(v) }
        popup.target = self
        popup.action = #selector(formatChanged)
        range.target = self
        range.action = #selector(rangeChanged)
    }

    var format: SaveFormat { formats[max(0, popup.indexOfSelectedItem)] }

    var pdfOptions: PDFOptions {
        var o = PDFOptions()
        o.pages = range.indexOfSelectedItem == 1 ? pages.stringValue : ""
        o.quality = Self.qualities[max(0, quality.indexOfSelectedItem)]
        o.bookmarks = bookmarks.state == .on
        o.comments = comments.state == .on
        return o
    }

    /// The extension the file name gets for the selected format.
    var fileExtension: String { popup.indexOfSelectedItem == ownIndex ? ownExtension ?? format.ext : format.ext }

    @objc func formatChanged() {
        let f = format
        warning.stringValue = document?.saveWarning(for: f) ?? ""
        warning.isHidden = warning.stringValue.isEmpty
        pdfGrid.isHidden = f.typeName != SaveFormat.pdfType
        rangeChanged()
        view.layoutSubtreeIfNeeded()
        view.frame.size = NSSize(width: max(480, view.fittingSize.width), height: view.fittingSize.height)
        guard let panel else { return }
        panel.allowedContentTypes = [UTType(filenameExtension: fileExtension) ?? .data]
        let base = (panel.nameFieldStringValue as NSString).deletingPathExtension
        panel.nameFieldStringValue = (base.isEmpty ? L("Document") : base) + "." + fileExtension
        panel.accessoryView = view   // relayout after rows were shown or hidden
    }

    @objc private func rangeChanged() { pages.isEnabled = range.indexOfSelectedItem == 1 }

    /// An invalid page range keeps the panel open instead of failing afterwards.
    func panel(_ sender: Any, validate url: URL) throws {
        guard format.typeName == SaveFormat.pdfType, let document else { return }
        let view = document.offscreenPages(accepted: true)
        defer { view.detach() }
        _ = try pdfOptions.pageSet(count: view.cards.count)
    }
}

extension DocWindowController {
    /// File › Save As… (and Save of a new document): every format DOC42 writes, with the loss warning inside the panel.
    func runSaveAsPanel() {
        guard let doc, let window else { return }
        doc.commitPendingEdits()
        let accessory = SaveAsAccessory(document: doc, options: Self.lastPDFOptions)
        let panel = NSSavePanel()
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false
        panel.allowsOtherFileTypes = false
        panel.delegate = accessory
        if let dir = doc.fileURL?.deletingLastPathComponent() { panel.directoryURL = dir }
        panel.nameFieldStringValue = doc.fileURL?.deletingPathExtension().lastPathComponent ?? doc.displayName ?? L("Document")
        accessory.panel = panel
        accessory.formatChanged()
        panel.beginSheetModal(for: window) { [weak self] response in
            _ = accessory
            guard response == .OK, let url = panel.url, let self else { return }
            self.saveAs(to: url, format: accessory.format, pdf: accessory.pdfOptions) { error in
                if let error { NSApp.presentError(error) }
            }
        }
    }

    /// Writes the chosen format. Editable formats convert the document: the window refers to the new file.
    /// PDF and EPUB are written beside it and the window stays with the original file.
    func saveAs(to url: URL, format: SaveFormat, pdf: PDFOptions = PDFOptions(), completion: @escaping (Error?) -> Void) {
        guard let doc else { completion(nil); return }
        if format.isCopy {
            do {
                let data: Data
                if format.typeName == SaveFormat.pdfType {
                    data = try doc.pdfData(pdf)
                    Self.lastPDFOptions = pdf
                } else {
                    data = try doc.epubData()
                }
                try data.write(to: url, options: .atomic)
                completion(nil)
            } catch { completion(error) }
            return
        }
        let reread = doc.savingConverts(to: format)
        doc.save(to: url, ofType: format.typeName, for: .saveAsOperation) { [weak self] error in
            guard error == nil, let self, let doc = self.doc else { completion(error); return }
            if reread {
                // What the window shows is what the new file holds; its views and tools are those of the format.
                do { try doc.revert(toContentsOf: url, ofType: format.typeName) } catch { completion(error); return }
            }
            self.applyFormatViews()
            self.window?.isDocumentEdited = doc.isDocumentEdited
            completion(nil)
        }
    }
}
