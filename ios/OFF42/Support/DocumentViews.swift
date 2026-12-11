import Foundation

/// DOC42's views of a document, offered per format (the desktop status bar's Pages | Continuous | Text buttons):
/// Word-like documents show Pages and Continuous, Markdown and HTML show Continuous (the formatted view) and Text
/// (the markup), and plain text and source files have only the text editor, so no switch.
enum DocumentViewMode: String, CaseIterable, Identifiable {
    case pages, continuous, text

    var id: String { rawValue }
    var titleKey: String { "view_" + rawValue }
    var identifier: String { "view-" + rawValue }
    var symbol: String {
        switch self {
        case .pages: return "pages"
        case .continuous: return "continuous"
        case .text: return "code"
        }
    }

    /// ⌘1, ⌘2, ⌘3 on a hardware keyboard.
    var shortcut: Character {
        switch self {
        case .pages: return "1"
        case .continuous: return "2"
        case .text: return "3"
        }
    }

    /// The views of a file in the order Pages, Continuous, Text; the first is the default.
    static func views(ext: String) -> [DocumentViewMode] {
        let ext = ext.lowercased()
        if TextFiles.isMarkup(ext: ext) { return [.continuous, .text] }
        if ["docx", "odt", "rtf", "doc"].contains(ext) { return [.pages, .continuous] }
        if ext == "epub" { return [.continuous] }
        return [.text]
    }

    /// The preference remembering the last view of a format group (paged documents or markup).
    static func preferenceKey(ext: String) -> String? {
        if TextFiles.isMarkup(ext: ext) { return "view-markup" }
        return views(ext: ext).count > 1 ? "view-paged" : nil
    }

    /// The remembered view when the format offers it, else the format's default.
    static func initial(ext: String, remembered: String?) -> DocumentViewMode {
        let views = views(ext: ext)
        return views.first { $0.rawValue == remembered } ?? views[0]
    }
}

/// DOC42's Save As: the formats offered, the line saying what the chosen format drops, and whether the screen
/// moves to the saved file. Saving in another editable format converts, like Word's Save As; a format DOC42 cannot
/// edit (PDF) is written alongside and the screen stays on the original.
enum SaveAs {
    static let editable: Set<String> = ["docx", "odt", "rtf", "md", "html", "txt"]

    /// One spelling per format family.
    static func canonical(_ ext: String) -> String {
        switch ext.lowercased() {
        case "md", "markdown", "mdown", "mkd": return "md"
        case "html", "htm", "xhtml": return "html"
        default: return ext.lowercased()
        }
    }

    /// The engine's name for an image file's format ("jpeg" for .jpg/.jpe, "tiff" for .tif).
    static func imageFormat(_ ext: String) -> String {
        switch ext.lowercased() {
        case "jpg", "jpe", "jfif": return "jpeg"
        case "tif": return "tiff"
        default: return ext.lowercased()
        }
    }

    /// Formats DOC42 opens but does not write: Save goes to Save As, which offers .docx first.
    static let readOnly: Set<String> = ["doc"]

    /// Whether Save writes the file in its own format (Word 97 files are saved as .docx through Save As).
    static func savesInOwnFormat(_ ext: String) -> Bool { !readOnly.contains(canonical(ext)) }

    /// The file's own format first (the default; a Word 97 file has .docx first), then every format the engine
    /// writes, then PDF (the engine's paginated layout, saved as a copy).
    static func formats(ext: String, writable: [String]) -> [String] {
        let own = ext.lowercased()
        var formats = (savesInOwnFormat(own) ? [own] : []) + writable.filter { canonical($0) != canonical(own) }
        if !formats.contains("pdf") { formats.append("pdf") }
        return formats
    }

    private static func richness(_ ext: String) -> Int {
        switch canonical(ext) {
        case "docx", "doc", "odt", "rtf", "epub": return 3
        case "html": return 2
        case "md": return 1
        default: return 0
        }
    }

    /// The string key of the loss line for saving `from` as `to`, or nil when `to` keeps what `from` can hold.
    static func lossKey(from: String, to: String) -> String? {
        let target = canonical(to)
        guard target != canonical(from) else { return nil }
        if !savesInOwnFormat(from) && target == "docx" { return "save_loss_word97" }
        let source = richness(from)
        switch target {
        case "pdf": return "save_loss_pdf"
        case "md": return source > 1 ? "save_loss_markdown" : nil
        case "txt": return source > 0 ? "save_loss_text" : nil
        case "html": return source > 2 ? "save_loss_html" : nil
        default: return nil
        }
    }

    /// True when the screen moves to the saved file: another format that DOC42 edits (never PDF).
    static func reopens(from: String, to: String) -> Bool {
        canonical(to) != canonical(from) && editable.contains(canonical(to))
    }

    /// "Markdown", "HTML", "Word" ... for the status bar.
    static func formatName(_ ext: String) -> String {
        switch canonical(ext) {
        case "docx", "doc": return "Word"
        case "odt": return "OpenDocument"
        case "rtf": return "RTF"
        case "md": return "Markdown"
        case "html": return "HTML"
        case "epub": return "EPUB"
        default: return ext.uppercased()
        }
    }

    /// "Word (.docx)", "Plain text (.txt)" ... in the format list.
    static func formatLabel(_ ext: String) -> String {
        canonical(ext) == "txt" ? tr("save_format_text") + " (.txt)" : formatName(ext) + " (.\(ext.lowercased()))"
    }
}
