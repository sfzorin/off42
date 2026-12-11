import Foundation
import Observation

/// Markdown/HTML edited as their own text and plain-text/source files (the engine's `MarkupDocument` and `source_*`,
/// rust/crates/off42-mobile/src/text.rs), as DOC42 does on the Mac. All positions are UTF-16 code units, the
/// coordinates of `NSString` and `UITextView`.
enum TextFiles {
    /// Markdown and HTML open as a markup session (formatted view and markup), not through the rich conversion.
    static func isMarkup(ext: String) -> Bool {
        ["md", "markdown", "mdown", "mkd", "html", "htm", "xhtml"].contains(ext.lowercased())
    }

    /// Plain text, logs and source/configuration files open in the text editor.
    static func isText(name: String, ext: String) -> Bool {
        if isMarkup(ext: ext) { return false }
        if ["txt", "text", "log"].contains(ext.lowercased()) { return true }
        return isSourceFile(name: name) || isSourceFile(name: ext)
    }

    /// Formats the conversion path reads; a text or source file is converted as plain text.
    static let richFormats: Set<String> = ["docx", "odt", "rtf", "md", "html", "txt"]

    /// "UTF-8", "UTF-16 LE", ... for the status line.
    static func encodingName(_ settings: TextFileSettings) -> String {
        let name: String
        switch settings.encoding.lowercased() {
        case "utf-8": name = "UTF-8"
        case "utf-16le": name = "UTF-16 LE"
        case "utf-16be": name = "UTF-16 BE"
        case "windows-1251": name = "Windows-1251"
        case "iso-8859-1": name = "ISO 8859-1"
        default: name = settings.encoding.uppercased()
        }
        return settings.bom ? name + " BOM" : name
    }

    static func lineEndingName(_ settings: TextFileSettings) -> String {
        settings.lineEnding.lowercased() == "crlf" ? "CRLF" : "LF"
    }

    static let languageNames: [String: String] = Dictionary(
        sourceLanguages().map { ($0.id, $0.name) }, uniquingKeysWith: { a, _ in a })

    static func languageName(_ id: String) -> String { languageNames[id] ?? id }

    /// "Markdown · UTF-8 · LF".
    static func facts(language: String, settings: TextFileSettings) -> String {
        [languageName(language), encodingName(settings), lineEndingName(settings)].joined(separator: " · ")
    }

    /// The one replacement that turns `old` into `new`, anchored at the caret (`caret` in `new`) so that a run of
    /// repeated characters is edited where the user typed.
    static func diff(old: String, new: String, caret: Int? = nil) -> (from: Int, to: Int, text: String)? {
        let a = Array(old.utf16), b = Array(new.utf16)
        if a == b { return nil }
        var suffix = 0
        let maxSuffix = min(a.count, b.count, caret.map { max(0, b.count - $0) } ?? Int.max)
        while suffix < maxSuffix, a[a.count - 1 - suffix] == b[b.count - 1 - suffix] { suffix += 1 }
        var prefix = 0
        let maxPrefix = min(a.count, b.count) - suffix
        while prefix < maxPrefix, a[prefix] == b[prefix] { prefix += 1 }
        // Keep surrogate pairs whole.
        if prefix > 0, UTF16.isLeadSurrogate(a[prefix - 1]) { prefix -= 1 }
        if suffix > 0, UTF16.isTrailSurrogate(a[a.count - suffix]) { suffix -= 1 }
        let inserted = String(utf16CodeUnits: Array(b[prefix..<(b.count - suffix)]), count: b.count - suffix - prefix)
        return (prefix, a.count - suffix, inserted)
    }

    static func length(_ text: String) -> Int { text.utf16.count }
}

// MARK: - Formatted view model (doc42-core markup JSON)

struct MarkupPiece: Decodable, Equatable {
    let kind: String
    let rendered: [Int]
    let source: [Int]
    let src: String?
}

struct MarkupSpan: Decodable, Equatable {
    let kind: String
    let href: String?
    let open: [Int]
    let close: [Int]
    let content: [Int]
}

struct MarkupCell: Decodable, Equatable {
    let row: Int
    let column: Int
    let header: Bool
    let rendered: [Int]
}

struct MarkupListLevel: Decodable, Equatable {
    let ordered: Bool
    let number: Int
}

struct MarkupBlock: Decodable, Equatable {
    let style: String
    let level: Int
    let quote: Int
    let lists: [MarkupListLevel]
    let marker: Bool
    let source: [Int]
    let content: [Int]
    let text: String
    let pieces: [MarkupPiece]
    let spans: [MarkupSpan]
    let cells: [MarkupCell]

    enum CodingKeys: String, CodingKey { case style, level, quote, lists, marker, source, content, text, pieces, spans, cells }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        style = try c.decode(String.self, forKey: .style)
        level = try c.decodeIfPresent(Int.self, forKey: .level) ?? 0
        quote = try c.decodeIfPresent(Int.self, forKey: .quote) ?? 0
        lists = try c.decodeIfPresent([MarkupListLevel].self, forKey: .lists) ?? []
        marker = try c.decodeIfPresent(Bool.self, forKey: .marker) ?? false
        source = try c.decodeIfPresent([Int].self, forKey: .source) ?? [0, 0]
        content = try c.decodeIfPresent([Int].self, forKey: .content) ?? [0, 0]
        text = try c.decodeIfPresent(String.self, forKey: .text) ?? ""
        pieces = try c.decodeIfPresent([MarkupPiece].self, forKey: .pieces) ?? []
        spans = try c.decodeIfPresent([MarkupSpan].self, forKey: .spans) ?? []
        cells = try c.decodeIfPresent([MarkupCell].self, forKey: .cells) ?? []
    }

    var length: Int { text.utf16.count }
}

struct MarkupChange: Decodable {
    let from: Int
    let to: Int
    let old: String
    let text: String
    let caret: Int
    let first: Int
    let removed: Int
    let blocks: [MarkupBlock]
    let count: Int?
}

/// One Undo step: the source range `from ..< from + len(text)` held `old` before the change.
struct MarkupStep: Equatable {
    var from: Int
    var old: String
    var text: String
    var typing: Bool

    /// Two adjacent typing steps as one (B was applied right after A and touches A's new text).
    static func merged(_ a: MarkupStep, _ b: MarkupStep) -> MarkupStep? {
        guard a.typing, b.typing else { return nil }
        let an = a.text as NSString, ao = a.old as NSString, bo = b.old as NSString
        let aEnd = a.from + an.length, bEnd = b.from + bo.length
        guard b.from <= aEnd, bEnd >= a.from else { return nil }
        let start = min(a.from, b.from)
        // Text after A over the union of both ranges.
        let before = b.from < a.from ? bo.substring(to: a.from - b.from) : ""
        let after = bEnd > aEnd ? bo.substring(from: aEnd - b.from) : ""
        let afterA = before + a.text + after
        let old = before + (ao as String) + after
        let local = NSRange(location: b.from - start, length: bo.length)
        let new = (afterA as NSString).replacingCharacters(in: local, with: b.text)
        return MarkupStep(from: start, old: old, text: new, typing: true)
    }
}

enum MarkupError: LocalizedError {
    case badChange
    var errorDescription: String? { "The edit could not be applied." }
}

/// An open Markdown or HTML file: the engine session, the formatted blocks, Undo/Redo by source snapshots and the
/// state of the Formatted | Markup switch. Used on the main thread after opening.
@Observable
final class MarkupSession: @unchecked Sendable {
    @ObservationIgnored let document: MarkupDocument
    @ObservationIgnored let originalBytes: Data
    @ObservationIgnored private let originalSource: String
    let kind: String
    let settings: TextFileSettings
    /// The folder of the file when it was opened from Files (relative pictures are read from it when allowed).
    @ObservationIgnored var folder: URL?
    private(set) var blocks: [MarkupBlock]
    private(set) var starts: [Int] = []
    private(set) var renderedText = ""
    /// Bumped on every change of the blocks; the formatted view redraws when it differs from what it shows.
    private(set) var revision = 0
    /// Selection in the formatted view (rendered positions).
    var selection = NSRange(location: 0, length: 0)
    /// Selection to show after a command.
    @ObservationIgnored var pendingSelection: NSRange?
    var showsMarkup = false
    /// The markup being edited in the Markup view; applied as one step when switching back or saving.
    var markupDraft: String?
    private(set) var undoStack: [MarkupStep] = []
    private(set) var redoStack: [MarkupStep] = []

    var isHTML: Bool { kind == "html" }
    /// One indentation step of the markup (computed once).
    @ObservationIgnored private(set) lazy var markupIndentUnit: String = sourceIndentUnit(text: document.source(), language: language)
    var language: String { isHTML ? "html" : "markdown" }

    init(bytes: Data, kind: String, folder: URL? = nil) throws {
        document = try MarkupDocument.open(bytes: bytes, kind: kind)
        originalBytes = bytes
        originalSource = document.source()
        self.kind = document.kind()
        settings = document.settings()
        self.folder = folder
        blocks = try Self.decode(document.blocksJson())
        reindex()
    }

    private static func decode(_ json: String) throws -> [MarkupBlock] {
        try JSONDecoder().decode([MarkupBlock].self, from: Data(json.utf8))
    }

    private func reindex() {
        var position = 0
        starts = blocks.map { block in
            defer { position += block.length + 1 }
            return position
        }
        renderedText = blocks.map(\.text).joined(separator: "\n")
    }

    var source: String { markupDraft ?? document.source() }

    var isEdited: Bool { markupDraft.map { $0 != document.source() } ?? false || document.source() != originalSource }

    /// The file's bytes: unchanged files give back their original bytes.
    func bytes() -> Data {
        commitMarkup()
        return document.source() == originalSource ? originalBytes : document.save()
    }

    // MARK: Commands

    @discardableResult
    func apply(_ command: [String: Any], typing: Bool = false, record: Bool = true) throws -> MarkupChange {
        let data = try JSONSerialization.data(withJSONObject: command)
        let json = try document.apply(commandJson: String(decoding: data, as: UTF8.self))
        return try absorb(json, typing: typing, record: record)
    }

    /// The task items of the Markdown (MdCheck); positions are UTF-16 offsets in the formatted text and source.
    var tasks: [MarkupTask] { isHTML ? [] : markupTasks(document: document) }

    /// Ticks or clears task `index` in the source (`[ ]` ↔ `[x]`), as one Undo step; returns whether it is now ticked.
    @discardableResult
    func toggleTask(_ index: Int) throws -> Bool {
        commitMarkup()
        let json = try markupSetTask(document: document, index: UInt32(index), checked: nil)
        try absorb(json, typing: false, record: true)
        return tasks.indices.contains(index) ? tasks[index].checked : false
    }

    /// A change the engine reports (`MarkupDocument.apply` JSON): the blocks are replaced and the step recorded.
    @discardableResult
    private func absorb(_ json: String, typing: Bool, record: Bool) throws -> MarkupChange {
        let change = try JSONDecoder().decode(MarkupChange.self, from: Data(json.utf8))
        guard change.first >= 0, change.first + change.removed <= blocks.count else {
            blocks = try Self.decode(document.blocksJson())
            reindex()
            revision += 1
            return change
        }
        blocks.replaceSubrange(change.first..<(change.first + change.removed), with: change.blocks)
        reindex()
        if record, change.old != change.text {
            let step = MarkupStep(from: change.from, old: change.old, text: change.text, typing: typing)
            if let last = undoStack.last, redoStack.isEmpty, let merged = MarkupStep.merged(last, step) {
                undoStack[undoStack.count - 1] = merged
            } else {
                undoStack.append(step)
            }
            redoStack.removeAll()
        }
        revision += 1
        return change
    }

    /// A command from the formatting bar on the current selection; the selection afterwards is the change's caret,
    /// or the same range when the text kept its length (Bold on a word keeps the word selected).
    func perform(_ command: [String: Any]) throws {
        let before = renderedText.utf16.count
        let change = try apply(command)
        if renderedText.utf16.count == before {
            pendingSelection = selection
        } else {
            pendingSelection = NSRange(location: min(change.caret, renderedText.utf16.count), length: 0)
        }
        selection = pendingSelection ?? selection
    }

    var canUndo: Bool { !undoStack.isEmpty }
    var canRedo: Bool { !redoStack.isEmpty }

    func undo() {
        commitMarkup()
        guard let step = undoStack.popLast() else { return }
        let to = step.from + TextFiles.length(step.text)
        if let change = try? apply(["op": "source", "from": step.from, "to": to, "text": step.old], record: false) {
            redoStack.append(step)
            pendingSelection = NSRange(location: min(change.caret, renderedText.utf16.count), length: 0)
            if showsMarkup { markupDraft = document.source() }
        } else {
            undoStack.append(step)
        }
    }

    func redo() {
        commitMarkup()
        guard let step = redoStack.popLast() else { return }
        let to = step.from + TextFiles.length(step.old)
        if let change = try? apply(["op": "source", "from": step.from, "to": to, "text": step.text], record: false) {
            undoStack.append(MarkupStep(from: step.from, old: step.old, text: step.text, typing: false))
            pendingSelection = NSRange(location: min(change.caret, renderedText.utf16.count), length: 0)
            if showsMarkup { markupDraft = document.source() }
        } else {
            redoStack.append(step)
        }
    }

    /// Markup view edits become one {"op":"source"} step.
    func commitMarkup() {
        guard let draft = markupDraft else { return }
        let current = document.source()
        guard let edit = TextFiles.diff(old: current, new: draft) else { return }
        _ = try? apply(["op": "source", "from": edit.from, "to": edit.to, "text": edit.text])
        markupDraft = showsMarkup ? document.source() : nil
    }

    func setShowsMarkup(_ value: Bool) {
        guard value != showsMarkup else { return }
        if value {
            markupDraft = document.source()
            showsMarkup = true
        } else {
            commitMarkup()
            markupDraft = nil
            showsMarkup = false
            pendingSelection = NSRange(location: min(selection.location, renderedText.utf16.count), length: 0)
            revision += 1
        }
    }

    // MARK: Queries

    func blockIndex(at position: Int) -> Int {
        guard !starts.isEmpty else { return 0 }
        var low = 0, high = starts.count - 1
        while low < high {
            let mid = (low + high + 1) / 2
            if starts[mid] <= position { low = mid } else { high = mid - 1 }
        }
        return low
    }

    /// The block style at the caret: "heading1".."heading6", "quote", "paragraph", "code", ...
    var currentStyle: String {
        guard !blocks.isEmpty else { return "paragraph" }
        let block = blocks[blockIndex(at: selection.location)]
        if block.style == "heading" { return "heading\(block.level)" }
        if block.quote > 0 && block.style == "paragraph" { return "quote" }
        return block.style
    }

    var currentList: Bool? {
        guard !blocks.isEmpty else { return nil }
        return blocks[blockIndex(at: selection.location)].lists.last?.ordered
    }

    /// The link at the caret or around the selection: its address and rendered range.
    var linkAtSelection: (href: String, range: NSRange)? {
        guard !blocks.isEmpty else { return nil }
        let index = blockIndex(at: selection.location)
        let start = starts[index]
        for span in blocks[index].spans where span.kind == "link" {
            let range = NSRange(location: start + span.content[0], length: span.content[1] - span.content[0])
            if selection.location >= range.location, NSMaxRange(selection) <= NSMaxRange(range) {
                return (span.href ?? "", range)
            }
        }
        return nil
    }

    /// Words, characters and paragraphs of the formatted text, for the status line.
    var counts: (words: Int, characters: Int, paragraphs: Int) {
        var words = 0
        let text = renderedText
        text.enumerateSubstrings(in: text.startIndex..., options: [.byWords, .substringNotRequired]) { _, _, _, _ in words += 1 }
        let paragraphs = blocks.filter { !$0.text.trimmingCharacters(in: .whitespaces).isEmpty }.count
        return (words, text.filter { $0 != "\n" }.count, paragraphs)
    }
}

/// An open plain-text or source file in the text editor.
@Observable
final class TextSession: @unchecked Sendable {
    @ObservationIgnored let originalBytes: Data
    @ObservationIgnored let originalText: String
    /// How the file is written: encoding, BOM and line ending (the sheet "Encoding and lines" changes the last two
    /// and can switch to UTF-8; the text is decoded with the encoding the engine detected).
    var settings: TextFileSettings
    @ObservationIgnored let detected: TextFileSettings
    let language: String
    let indentUnit: String
    /// The text as last reported by the editor.
    @ObservationIgnored var text: String
    /// Reads the live text from the editor, when one is shown.
    @ObservationIgnored var reader: (() -> String)?

    init(bytes: Data, name: String) {
        let file = sourceOpen(bytes: bytes, fileName: name)
        originalBytes = bytes
        originalText = file.text
        text = file.text
        settings = file.settings
        detected = file.settings
        language = file.language
        indentUnit = file.indentUnit
        decodedAs = file.settings.encoding
    }

    var currentText: String { reader?() ?? text }

    var facts: String { TextFiles.facts(language: language, settings: settings) }

    /// The encoding the text was read with: the detected one, or another chosen in "Encoding and lines".
    private(set) var decodedAs = ""
    /// Bumped when the text is read again in another encoding (the editor is recreated with it).
    private(set) var revision = 0

    /// Reads the file's original bytes again in another encoding (TxtEncoding: a file that was detected wrongly).
    /// Edits made so far are replaced by the re-read text.
    func reread(as encoding: String) throws {
        let decoded = try textDecode(bytes: originalBytes, encodingName: encoding)
        text = decoded
        decodedAs = encoding
        settings.encoding = encoding
        settings.bom = false
        revision += 1
    }

    /// The file's bytes in its encoding, BOM and line ending; unedited text gives back the original bytes. Text
    /// read again in another encoding, or written in one, goes through the engine's encoder.
    func bytes() throws -> Data {
        let current = currentText
        let reread = !decodedAs.isEmpty && decodedAs.lowercased() != detected.encoding.lowercased()
        if current == originalText && settings == detected && !reread { return originalBytes }
        if reread || settings.encoding.lowercased() != detected.encoding.lowercased() {
            return try textEncode(text: current, encodingName: settings.encoding, bom: settings.bom, lineEnding: settings.lineEnding)
        }
        return try sourceSave(text: current, settings: settings)
    }
}
