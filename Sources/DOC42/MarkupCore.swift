import AppKit
import Shared
#if OFF42_MAC_MARKUP_CORE
import COff42Markup
#endif

/// Markdown and HTML files are edited as their own text. The shared Rust core (doc42-core `markup`, also used by
/// the `off42 markup` command) parses the file into blocks whose every character knows its source range, and turns
/// formatted-view edits into source edits. DOC42 shows the blocks and sends commands; saving writes the source.
enum MarkupKind: Equatable {
    case markdown, html

    var name: String { self == .markdown ? "Markdown" : "HTML" }
}

/// One paragraph of the formatted view (a table is one block; its cells are separated by "\n").
struct MarkupBlock: Decodable {
    enum Style: String, Decodable { case paragraph, heading, code, rule, raw, table }
    struct Piece: Decodable {
        let kind: String
        let rendered: [Int]
        let source: [Int]
        let src: String?
    }
    struct Span: Decodable {
        let kind: String
        let href: String?
        let content: [Int]
    }
    struct ListLevel: Decodable {
        let ordered: Bool
        let number: Int
    }
    struct Cell: Decodable {
        let row: Int
        let column: Int
        let header: Bool
        let rendered: [Int]
    }

    let style: Style
    let level: Int
    let quote: Int
    let lists: [ListLevel]
    let marker: Bool
    let text: String
    let pieces: [Piece]
    let spans: [Span]
    let cells: [Cell]
    let length: Int

    enum CodingKeys: String, CodingKey { case style, level, quote, lists, marker, text, pieces, spans, cells }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        style = try c.decode(Style.self, forKey: .style)
        level = try c.decodeIfPresent(Int.self, forKey: .level) ?? 0
        quote = try c.decodeIfPresent(Int.self, forKey: .quote) ?? 0
        lists = try c.decodeIfPresent([ListLevel].self, forKey: .lists) ?? []
        marker = try c.decodeIfPresent(Bool.self, forKey: .marker) ?? false
        text = try c.decode(String.self, forKey: .text)
        pieces = try c.decode([Piece].self, forKey: .pieces)
        spans = try c.decodeIfPresent([Span].self, forKey: .spans) ?? []
        cells = try c.decodeIfPresent([Cell].self, forKey: .cells) ?? []
        length = (text as NSString).length
    }
}

/// A source replacement and the blocks `first ..< first + removed` it replaced with `blocks`.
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

struct MarkupCommandError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

/// An open Markdown/HTML file in the core.
final class MarkupSession {
    let kind: MarkupKind
    private(set) var blocks: [MarkupBlock] = []
    /// Rendered start of each block (blocks are joined by one "\n").
    private(set) var starts: [Int] = []
    private let handle: UnsafeMutableRawPointer

    /// False when DOC42 was built without the Rust core (plain `swift build`): Markdown and HTML are then converted.
    static var available: Bool {
        #if OFF42_MAC_MARKUP_CORE
        return true
        #else
        return false
        #endif
    }

    init?(source: String, kind: MarkupKind) {
        #if OFF42_MAC_MARKUP_CORE
        let bytes = Array(source.utf8)
        guard let h = bytes.withUnsafeBufferPointer({ off42_markup_open($0.baseAddress, $0.count, kind == .markdown ? 0 : 1) }) else { return nil }
        handle = h
        self.kind = kind
        let (ok, data) = Self.receive { off42_markup_blocks(h, $0, $1) }
        guard ok, let blocks = try? JSONDecoder().decode([MarkupBlock].self, from: data) else {
            off42_markup_free(h)
            return nil
        }
        self.blocks = blocks
        reindex()
        #else
        return nil
        #endif
    }

    deinit {
        #if OFF42_MAC_MARKUP_CORE
        off42_markup_free(handle)
        #endif
    }

    /// The file text.
    var source: String {
        #if OFF42_MAC_MARKUP_CORE
        let (_, data) = Self.receive { off42_markup_source(handle, $0, $1) }
        return String(decoding: data, as: UTF8.self)
        #else
        return ""
        #endif
    }

    var text: String { blocks.map(\.text).joined(separator: "\n") }
    var length: Int { blocks.isEmpty ? 0 : starts[starts.count - 1] + blocks[blocks.count - 1].length }

    /// Applies a command (see doc42-core `markup::Command`); the text is unchanged when it throws.
    func apply(_ command: [String: Any]) throws -> MarkupChange {
        #if OFF42_MAC_MARKUP_CORE
        let json = try JSONSerialization.data(withJSONObject: command)
        let (ok, data) = json.withUnsafeBytes { raw in
            Self.receive { off42_markup_apply(handle, raw.bindMemory(to: UInt8.self).baseAddress, raw.count, $0, $1) }
        }
        guard ok else { throw MarkupCommandError(message: String(decoding: data, as: UTF8.self)) }
        let change = try JSONDecoder().decode(MarkupChange.self, from: data)
        blocks.replaceSubrange(change.first ..< change.first + change.removed, with: change.blocks)
        reindex()
        return change
        #else
        throw MarkupCommandError(message: "DOC42 was built without the markup core")
        #endif
    }

    private func reindex() {
        starts.removeAll(keepingCapacity: true)
        var at = 0
        for b in blocks {
            starts.append(at)
            at += b.length + 1
        }
    }

    #if OFF42_MAC_MARKUP_CORE
    private final class Sink { var data = Data() }

    private static func receive(_ body: (UnsafeMutableRawPointer, off42_markup_receive) -> Bool) -> (Bool, Data) {
        let sink = Sink()
        let ok = withExtendedLifetime(sink) {
            body(Unmanaged.passUnretained(sink).toOpaque()) { context, bytes, count in
                guard let context else { return }
                let sink = Unmanaged<Sink>.fromOpaque(context).takeUnretainedValue()
                sink.data = bytes.map { Data(bytes: $0, count: count) } ?? Data()
            }
        }
        return (ok, sink.data)
    }
    #endif
}

/// Blocks → document text with the DOC42 look.
enum MarkupRenderer {
    private static let bullets = ["\u{2022}", "\u{25E6}", "\u{25AA}"]

    /// Blocks joined by "\n"; `trailingBreak` adds the break that ends the last one (more blocks follow).
    static func render(_ blocks: ArraySlice<MarkupBlock>, sheet: StyleSheet, baseURL: URL?, trailingBreak: Bool) -> NSAttributedString {
        let out = NSMutableAttributedString()
        for (k, b) in zip(blocks.indices, blocks) {
            out.append(render(b, sheet: sheet, baseURL: baseURL, trailingBreak: trailingBreak || k != blocks.index(before: blocks.endIndex)))
        }
        return out
    }

    static func render(_ b: MarkupBlock, sheet: StyleSheet, baseURL: URL?, trailingBreak: Bool) -> NSAttributedString {
        let id: String
        switch b.style {
        case .heading: id = "Heading\(min(6, max(1, b.level)))"
        default: id = b.quote > 0 ? "Quote" : "Normal"
        }
        var base = sheet.attributes(id)
        base[Styles.styleKey] = id == "Normal" ? nil : id
        let font = base[.font] as? NSFont ?? Styles.normal.font
        let paragraph = ((base[.paragraphStyle] as? NSParagraphStyle) ?? Styles.normal.paragraph).mutableCopy() as! NSMutableParagraphStyle
        if b.quote > 1 {
            paragraph.headIndent += CGFloat(b.quote - 1) * 24
            paragraph.firstLineHeadIndent = paragraph.headIndent
        }
        if !b.lists.isEmpty {
            let depth = CGFloat(b.lists.count)
            paragraph.headIndent += 36 + (depth - 1) * 24
            paragraph.firstLineHeadIndent = paragraph.headIndent - 36
            paragraph.tabStops = [NSTextTab(textAlignment: .left, location: paragraph.firstLineHeadIndent + 12),
                                  NSTextTab(textAlignment: .left, location: paragraph.headIndent)]
            paragraph.paragraphSpacing = 2
        }
        switch b.style {
        case .code, .raw:
            base[.font] = NSFont.monospacedSystemFont(ofSize: font.pointSize - 1, weight: .regular)
            base[.backgroundColor] = NSColor(white: 0.95, alpha: 1)
            if b.style == .raw { base[.foregroundColor] = NSColor(white: 0.4, alpha: 1) }
            paragraph.paragraphSpacing = 0
            paragraph.lineHeightMultiple = 1.05
        case .rule:
            paragraph.alignment = .center
            base[.foregroundColor] = NSColor(white: 0.6, alpha: 1)
        default: break
        }
        base[.paragraphStyle] = paragraph
        let text = trailingBreak ? b.text + "\n" : b.text
        let out = NSMutableAttributedString(string: text, attributes: base)
        func range(_ r: [Int]) -> NSRange { NSRange(location: r[0], length: r[1] - r[0]) }

        for span in b.spans {
            let r = range(span.content)
            guard r.length > 0, NSMaxRange(r) <= out.length else { continue }
            func trait(_ t: NSFontTraitMask) {
                out.enumerateAttribute(.font, in: r) { value, sub, _ in
                    let f = value as? NSFont ?? font
                    out.addAttribute(.font, value: NSFontManager.shared.convert(f, toHaveTrait: t), range: sub)
                }
            }
            switch span.kind {
            case "strong": trait(.boldFontMask)
            case "emphasis": trait(.italicFontMask)
            case "strike": out.addAttribute(.strikethroughStyle, value: NSUnderlineStyle.single.rawValue, range: r)
            case "underline": out.addAttribute(.underlineStyle, value: NSUnderlineStyle.single.rawValue, range: r)
            case "code":
                out.addAttribute(.font, value: NSFont.monospacedSystemFont(ofSize: font.pointSize - 1, weight: .regular), range: r)
                out.addAttribute(.backgroundColor, value: NSColor(white: 0.95, alpha: 1), range: r)
            case "link":
                if let href = span.href { out.addAttribute(.link, value: URL(string: href, relativeTo: baseURL) ?? href, range: r) }
                out.addAttribute(.foregroundColor, value: NSColor.linkColor, range: r)
                out.addAttribute(.underlineStyle, value: NSUnderlineStyle.single.rawValue, range: r)
            case "superscript", "subscript":
                out.addAttribute(.baselineOffset, value: span.kind == "superscript" ? font.pointSize * 0.35 : -font.pointSize * 0.15, range: r)
                out.addAttribute(.font, value: NSFontManager.shared.convert(font, toSize: font.pointSize * 0.75), range: r)
            case "mark": out.addAttribute(.backgroundColor, value: NSColor.systemYellow.withAlphaComponent(0.4), range: r)
            default: break
            }
        }
        for piece in b.pieces where piece.kind == "generated" {
            let r = range(piece.rendered)
            if r.length > 0, NSMaxRange(r) <= out.length { out.addAttribute(.foregroundColor, value: NSColor.labelColor, range: r) }
        }
        // Pictures: the core renders each as one U+FFFC.
        for piece in b.pieces where piece.src != nil {
            let r = range(piece.rendered)
            guard r.length == 1, NSMaxRange(r) <= out.length, let src = piece.src,
                  let url = URL(string: src, relativeTo: baseURL) ?? URL(string: src.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? ""),
                  let image = MarkdownReader.loadImage(url, baseURL: baseURL),
                  let attachment = image.attribute(.attachment, at: 0, effectiveRange: nil) else { continue }
            out.addAttribute(.attachment, value: attachment, range: r)
        }
        if b.style == .table, !b.cells.isEmpty {
            let table = NSTextTable()
            table.numberOfColumns = max(1, (b.cells.map(\.column).max() ?? 0) + 1)
            table.collapsesBorders = true
            for cell in b.cells {
                // A cell paragraph runs to its break: the next "\n" (the block's own break for the last cell).
                var r = range(cell.rendered)
                if NSMaxRange(r) < out.length { r.length += 1 }
                guard NSMaxRange(r) <= out.length else { continue }
                let block = NSTextTableBlock(table: table, startingRow: cell.row, rowSpan: 1, startingColumn: cell.column, columnSpan: 1)
                block.setWidth(0.5, type: .absoluteValueType, for: .border)
                block.setBorderColor(NSColor(white: 0.6, alpha: 1))
                block.setWidth(4, type: .absoluteValueType, for: .padding)
                block.setValue(100 / CGFloat(table.numberOfColumns), type: .percentageValueType, for: .width)
                let p = paragraph.mutableCopy() as! NSMutableParagraphStyle
                p.textBlocks = [block]
                p.paragraphSpacing = 0
                if cell.header {
                    block.backgroundColor = NSColor(white: 0.95, alpha: 1)
                    out.addAttribute(.font, value: NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask), range: r)
                }
                out.addAttribute(.paragraphStyle, value: p, range: r)
            }
        }
        return out
    }
}
