import AppKit
import Shared

/// File › New from Template…: the built-in themes, shown in the suite templates window (Shared TemplatesWindow), and
/// template files opened from it.
enum TemplateGallery {
    static func preview(_ i: Int) -> NSImage {
        var d = Deck.makeDefault(theme: i)
        d.setText(slide: 0, placeholder: "ctrTitle", [Paragraph(L(Themes.all[i].theme.name))])
        d.setText(slide: 0, placeholder: "subTitle", [Paragraph(L("Presentation"))])
        return Renderer.nsImage(d.slides[0], deck: d, pixelWidth: 400)
    }

    /// Open Template File…: a .potx, .otp, .pptx or .odp becomes a new untitled presentation.
    static func openTemplateFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.init(filenameExtension: "potx"), .init(filenameExtension: "otp"), .init(filenameExtension: "pptx"), .init(filenameExtension: "odp")].compactMap { $0 }
        guard panel.runModal() == .OK, let url = panel.url, let data = try? Data(contentsOf: url) else { return }
        do {
            let deck = try DeckIO.read(data, ext: url.pathExtension)
            for window in NSApp.windows where window.identifier?.rawValue == "Suite42Templates" { window.close() }
            newDocument(deck)
        } catch { NSAlert(error: error).runModal() }
    }

    /// A new untitled presentation with `deck`.
    static func newDocument(_ deck: Deck) {
        guard let doc = try? NSDocumentController.shared.makeUntitledDocument(ofType: "org.openxmlformats.presentationml.presentation") as? PresentationDocument else { return }
        doc.replaceDeck(deck)
        NSDocumentController.shared.addDocument(doc)
        doc.makeWindowControllers()
        doc.showWindows()
    }
}

