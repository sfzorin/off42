import AppKit
import Shared
import UniformTypeIdentifiers

/// File › Save As… (approved 2026-12-08): every format PPT42 writes in one panel. There is no Export menu: PDF,
/// notes pages, slide images, a movie and the outline are chosen here and written beside the presentation, which
/// stays open in its own format.
struct DeckSaveFormat: Equatable {
    enum Kind: Equatable { case document(String), pdf, notesPDF, images, movie, outline(String) }
    let title: String
    let ext: String
    let kind: Kind

    var isCopy: Bool { if case .document = kind { return false }; return true }

    static var all: [DeckSaveFormat] {
        [
            DeckSaveFormat(title: "PowerPoint (.pptx)", ext: "pptx", kind: .document("org.openxmlformats.presentationml.presentation")),
            DeckSaveFormat(title: "OpenDocument (.odp)", ext: "odp", kind: .document("org.oasis-open.opendocument.presentation")),
            DeckSaveFormat(title: L("PowerPoint Template (.potx)"), ext: "potx", kind: .document("org.openxmlformats.presentationml.template")),
            DeckSaveFormat(title: L("OpenDocument Template (.otp)"), ext: "otp", kind: .document("org.oasis-open.opendocument.presentation-template")),
            DeckSaveFormat(title: "PDF (.pdf)", ext: "pdf", kind: .pdf),
            DeckSaveFormat(title: L("PDF with Notes Pages (.pdf)"), ext: "pdf", kind: .notesPDF),
            DeckSaveFormat(title: L("Slide Images (folder)"), ext: "", kind: .images),
            DeckSaveFormat(title: L("Movie (.mp4)"), ext: "mp4", kind: .movie),
            DeckSaveFormat(title: L("Outline (.rtf)"), ext: "rtf", kind: .outline("rtf")),
            DeckSaveFormat(title: L("Outline (Markdown)"), ext: "md", kind: .outline("md")),
        ]
    }

    func warning(_ name: String) -> String? {
        switch kind {
        case .document("org.oasis-open.opendocument.presentation"), .document("org.oasis-open.opendocument.presentation-template"):
            return L("Some PowerPoint effects (3D, some transitions) are simplified in OpenDocument.")
        case .document: return nil
        case .pdf, .notesPDF: return L("PDF can't be edited. This window stays with %@; the PDF is saved alongside.", name)
        case .images: return L("A folder of pictures, one per slide. This window stays with %@.", name)
        case .movie: return L("The slides play one after another with their transitions. This window stays with %@.", name)
        case .outline: return L("Only the slide titles and text are kept. This window stays with %@.", name)
        }
    }
}

final class DeckSaveAccessory: NSObject {
    let formats = DeckSaveFormat.all
    let popup = NSPopUpButton(frame: .zero, pullsDown: false)
    let warning = NSTextField(wrappingLabelWithString: "")
    let imageFormat = NSPopUpButton(), imageWidth = NSPopUpButton()
    let includeHidden = NSButton(checkboxWithTitle: L("Include hidden slides"), target: nil, action: nil)
    let seconds = NSTextField(string: LocalizedDecimal.string(5, fractionDigits: 0))
    let movieSize = NSPopUpButton()
    let view = NSStackView()
    private let imageRow: NSStackView, movieRow: NSStackView
    weak var panel: NSSavePanel?
    private let name: String

    init(document: PresentationDocument) {
        name = document.fileURL?.lastPathComponent ?? document.displayName ?? L("Presentation")
        let own = PresentationDocument.extensionFor(document.fileType ?? "")
        popup.addItems(withTitles: formats.map(\.title))
        popup.selectItem(at: formats.firstIndex { $0.ext == own } ?? 0)
        popup.identifier = NSUserInterfaceItemIdentifier("PPT42.saveFormat")
        warning.textColor = .secondaryLabelColor
        warning.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        warning.preferredMaxLayoutWidth = 440
        warning.identifier = NSUserInterfaceItemIdentifier("PPT42.saveWarning")
        imageFormat.addItems(withTitles: ["PNG", "JPEG"])
        imageWidth.addItems(withTitles: ["1280", "1920", "3840"].map { L("%@ pixels wide", $0) })
        imageWidth.selectItem(at: 1)
        imageRow = NSStackView(views: [imageFormat, imageWidth, includeHidden])
        movieSize.addItems(withTitles: ["1280 × 720", "1920 × 1080", "3840 × 2160"])
        movieSize.selectItem(at: 1)
        seconds.widthAnchor.constraint(equalToConstant: 50).isActive = true
        movieRow = NSStackView(views: [NSTextField(labelWithString: L("Seconds per slide:")), seconds, NSTextField(labelWithString: L("Size:")), movieSize])
        super.init()
        view.orientation = .vertical
        view.alignment = .centerX
        view.spacing = 8
        view.edgeInsets = NSEdgeInsets(top: 12, left: 20, bottom: 12, right: 20)
        view.detachesHiddenViews = true
        for v in [NSStackView(views: [NSTextField(labelWithString: L("Format:")), popup]), warning, imageRow, movieRow] as [NSView] { view.addArrangedSubview(v) }
        popup.target = self
        popup.action = #selector(formatChanged)
    }

    var format: DeckSaveFormat { formats[max(0, popup.indexOfSelectedItem)] }

    var secondsPerSlide: Double { max(0.5, LocalizedDecimal.parse(seconds.stringValue) ?? 5) }

    @objc func formatChanged() {
        let f = format
        warning.stringValue = f.warning(name) ?? ""
        warning.isHidden = warning.stringValue.isEmpty
        imageRow.isHidden = f.kind != .images
        movieRow.isHidden = f.kind != .movie
        view.layoutSubtreeIfNeeded()
        view.frame.size = NSSize(width: max(480, view.fittingSize.width), height: view.fittingSize.height)
        guard let panel else { return }
        panel.allowedContentTypes = f.ext.isEmpty ? [] : [UTType(filenameExtension: f.ext) ?? .data]
        panel.allowsOtherFileTypes = f.ext.isEmpty
        var base = (panel.nameFieldStringValue as NSString).deletingPathExtension
        if base.isEmpty { base = L("Presentation") }
        panel.nameFieldStringValue = f.ext.isEmpty ? base : base + "." + f.ext
        panel.accessoryView = view
    }
}

extension DeckWindowController {
    func runSaveAsPanel() {
        guard let doc, let window else { return }
        commitEditing()
        let accessory = DeckSaveAccessory(document: doc)
        let panel = NSSavePanel()
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false
        if let dir = doc.fileURL?.deletingLastPathComponent() { panel.directoryURL = dir }
        panel.nameFieldStringValue = doc.fileURL?.deletingPathExtension().lastPathComponent ?? (doc.displayName as NSString? ?? "").deletingPathExtension
        accessory.panel = panel
        accessory.formatChanged()
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url, let self else { return }
            self.saveAs(to: url, format: accessory.format, accessory: accessory) { error in
                if let error { NSApp.presentError(error) }
            }
        }
    }

    /// Writes a format: presentation formats convert the document; the others are written alongside it.
    func saveAs(to url: URL, format: DeckSaveFormat, accessory: DeckSaveAccessory? = nil, completion: @escaping (Error?) -> Void) {
        guard let doc else { completion(nil); return }
        commitEditing()
        let deck = self.deck
        do {
            switch format.kind {
            case .document(let type):
                doc.save(to: url, ofType: type, for: .saveAsOperation) { completion($0) }
                return
            case .pdf: try Renderer.pdf(deck, notes: false).write(to: url, options: .atomic)
            case .notesPDF: try Renderer.pdf(deck, notes: true).write(to: url, options: .atomic)
            case .outline(let kind): try Outline.export(deck, format: kind).write(to: url, options: .atomic)
            case .images:
                let width = [1280, 1920, 3840][max(0, accessory?.imageWidth.indexOfSelectedItem ?? 1)]
                let urls = try SlideImages.export(deck, to: url.deletingPathExtension(), jpeg: accessory?.imageFormat.indexOfSelectedItem == 1,
                                                  width: width, includeHidden: accessory?.includeHidden.state == .on)
                NSWorkspace.shared.activateFileViewerSelecting(urls.prefix(1).map { $0 })
            case .movie:
                var o = VideoExport.Options()
                o.secondsPerSlide = accessory?.secondsPerSlide ?? 5
                o.width = [1280, 1920, 3840][max(0, accessory?.movieSize.indexOfSelectedItem ?? 1)]
                banner.show(.info, L("Saving the movie…"))
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
                    let result = Result { try VideoExport.export(deck, to: url, options: o) }
                    self?.banner.hide()
                    if case .failure(let e) = result { completion(e) } else { completion(nil) }
                }
                return
            }
            completion(nil)
        } catch { completion(error) }
    }
}
