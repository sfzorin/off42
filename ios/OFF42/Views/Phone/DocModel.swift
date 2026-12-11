import UIKit

/// A run of a document paragraph as the edit session describes it.
struct RichRun: Equatable {
    var text: String
    var bold = false
    var italic = false
    var underline = false
    var strike = false
    var size: Double = 12
    var font = ""
    var color: String?
    var highlight: String?
    var link: String?
    /// "superscript", "subscript" or nil (on the baseline).
    var position: String?
}

/// A block of the document (edit42 snapshot): a paragraph with runs, a table, an image or a break.
struct RichBlock: Equatable {
    enum Kind: Equatable { case paragraph, table, image, pageBreak }
    let id: UInt64
    let kind: Kind
    var style = "normal"
    var align = "left"
    var leftIndent: Double = 0
    var firstLineIndent: Double = 0
    var list: (id: Int, numbered: Bool, level: Int)?
    var runs: [RichRun] = []
    var rows: [[String]] = []
    var alt = ""
    var width: Double = 0
    var height: Double = 0
    /// A checklist paragraph: ticked or not; nil when the paragraph is not a checklist item.
    var checked: Bool?
    var pageBreakBefore = false
    /// Space before and after (points) and line spacing (lines), as the document stores them.
    var spaceBefore: Double?
    var spaceAfter: Double?
    var lineSpacing: Double?

    var text: String { runs.map(\.text).joined() }

    static func == (a: RichBlock, b: RichBlock) -> Bool {
        a.id == b.id && a.kind == b.kind && a.style == b.style && a.align == b.align && a.runs == b.runs && a.rows == b.rows
            && a.leftIndent == b.leftIndent && a.firstLineIndent == b.firstLineIndent && a.list?.id == b.list?.id
            && a.list?.numbered == b.list?.numbered && a.list?.level == b.list?.level && a.checked == b.checked
            && a.pageBreakBefore == b.pageBreakBefore && a.spaceBefore == b.spaceBefore && a.spaceAfter == b.spaceAfter
            && a.lineSpacing == b.lineSpacing
    }
}

/// The parsed document snapshot.
struct RichDocument {
    var blocks: [RichBlock] = []
    var editable = true
    var reason: String?
    var words = 0

    static func parse(_ json: String) -> RichDocument {
        guard let root = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any] else { return RichDocument() }
        var result = RichDocument()
        result.editable = root["editable"] as? Bool ?? true
        result.reason = root["reason"] as? String
        result.words = ((root["stats"] as? [String: Any])?["words"] as? NSNumber)?.intValue ?? 0
        for (index, block) in ((root["blocks"] as? [[String: Any]]) ?? []).enumerated() {
            let id = (block["id"] as? NSNumber)?.uint64Value ?? UInt64(10_000_000 + index)
            switch block["type"] as? String {
            case "paragraph":
                result.blocks.append(paragraph(block, id: id))
            case "table":
                let rows = (block["rows"] as? [[[String: Any]]] ?? []).map { row in
                    row.map { cell in ((cell["paragraphs"] as? [[String: Any]]) ?? []).map { paragraph($0, id: 0).text }.joined(separator: "\n") }
                }
                result.blocks.append(RichBlock(id: id, kind: .table, rows: rows))
            case "image":
                result.blocks.append(RichBlock(id: id, kind: .image, alt: block["alt"] as? String ?? "",
                                               width: (block["width"] as? NSNumber)?.doubleValue ?? 0,
                                               height: (block["height"] as? NSNumber)?.doubleValue ?? 0))
            default:
                result.blocks.append(RichBlock(id: id, kind: .pageBreak))
            }
        }
        if result.blocks.isEmpty { result.editable = false }
        return result
    }

    static func paragraph(_ block: [String: Any], id: UInt64) -> RichBlock {
        let runs = ((block["runs"] as? [[String: Any]]) ?? []).filter { $0["deleted"] as? Bool != true }.map { run in
            RichRun(text: run["text"] as? String ?? "", bold: run["bold"] as? Bool ?? false, italic: run["italic"] as? Bool ?? false,
                    underline: run["underline"] as? Bool ?? false, strike: run["strike"] as? Bool ?? false,
                    size: (run["size"] as? NSNumber)?.doubleValue ?? 12, font: run["font"] as? String ?? "",
                    color: run["color"] as? String, highlight: run["highlight"] as? String, link: run["link"] as? String,
                    position: (run["position"] as? String).flatMap { $0 == "baseline" ? nil : $0 })
        }
        var list: (Int, Bool, Int)?
        if let l = block["list"] as? [String: Any] {
            list = ((l["id"] as? NSNumber)?.intValue ?? 0, l["numbered"] as? Bool ?? false, (l["level"] as? NSNumber)?.intValue ?? 0)
        }
        var result = RichBlock(id: id, kind: .paragraph, style: block["style"] as? String ?? "normal", align: block["align"] as? String ?? "left",
                               leftIndent: (block["leftIndent"] as? NSNumber)?.doubleValue ?? 0,
                               firstLineIndent: (block["firstLineIndent"] as? NSNumber)?.doubleValue ?? 0,
                               list: list.map { (id: $0.0, numbered: $0.1, level: $0.2) }, runs: runs)
        result.checked = block["checked"] as? Bool
        result.pageBreakBefore = block["pageBreakBefore"] as? Bool ?? false
        if let spacing = block["spacing"] as? [String: Any] {
            result.spaceBefore = (spacing["before"] as? NSNumber)?.doubleValue
            result.spaceAfter = (spacing["after"] as? NSNumber)?.doubleValue
            result.lineSpacing = (spacing["line"] as? NSNumber)?.doubleValue
        }
        return result
    }
}

/// The run a character belongs to, kept on the text for reading the formatting at the selection.
final class RunInfo: NSObject {
    let run: RichRun
    let block: Int
    init(run: RichRun, block: Int) { self.run = run; self.block = block }
}

extension NSAttributedString.Key {
    static let off42Run = NSAttributedString.Key("off42.run")
}

/// Builds the editable text: one line per block (paragraphs with their runs, tables and pictures as attachments),
/// drawn larger than print so it reads on a phone. Paragraph text never contains "\n" (line breaks inside a paragraph
/// are shown as U+2028, one character each, so offsets stay the engine's).
enum DocLayout {
    /// Points on screen per point of print.
    static var scale: CGFloat { UIFontMetrics(forTextStyle: .body).scaledValue(for: 1.4) }
    /// Indents are drawn at half their print size on a phone.
    static let indentScale: CGFloat = 0.5
    static let ink = UIColor(rgb: 0x1D1D1F)
    static let listGutter: CGFloat = 26

    static func font(_ run: RichRun, style: String) -> UIFont {
        var size = CGFloat(run.size)
        var bold = run.bold
        switch style {
        case "heading1": size = max(size, 20); bold = true
        case "heading2": size = max(size, 16); bold = true
        case "heading3": size = max(size, 14); bold = true
        default: break
        }
        let points = size * scale
        var base = run.font.isEmpty ? nil : UIFont(name: run.font, size: points)
        if base == nil, !run.font.isEmpty, UIFont.familyNames.contains(run.font) {
            base = UIFont.fontNames(forFamilyName: run.font).first.flatMap { UIFont(name: $0, size: points) }
        }
        let font = base ?? UIFont.systemFont(ofSize: points)
        var traits = font.fontDescriptor.symbolicTraits
        if bold { traits.insert(.traitBold) }
        if run.italic { traits.insert(.traitItalic) }
        return font.fontDescriptor.withSymbolicTraits(traits).map { UIFont(descriptor: $0, size: points) } ?? font
    }

    static func paragraphStyle(_ block: RichBlock) -> NSMutableParagraphStyle {
        let style = NSMutableParagraphStyle()
        style.alignment = switch block.align {
        case "center": .center
        case "right": .right
        case "justify": .justified
        default: .natural
        }
        let left = max(0, CGFloat(block.leftIndent) * indentScale)
        let first = left + CGFloat(block.firstLineIndent) * indentScale
        if block.list != nil || block.style == "bullet_list" || block.style == "numbered_list" {
            let level = CGFloat(block.list?.level ?? 0)
            let indent = max(left, listGutter * (level + 1))
            style.headIndent = indent
            style.firstLineHeadIndent = indent
        } else {
            style.headIndent = left
            style.firstLineHeadIndent = max(0, first)
        }
        style.paragraphSpacing = block.spaceAfter.map { CGFloat($0) * scale * 0.5 } ?? (block.style.hasPrefix("heading") ? 6 : 8)
        style.paragraphSpacingBefore = block.spaceBefore.map { CGFloat($0) * scale * 0.5 } ?? (block.style.hasPrefix("heading") ? 10 : 0)
        // A page break before the paragraph shows as extra space (the Pages view shows the actual pages).
        if block.pageBreakBefore { style.paragraphSpacingBefore += 28 }
        style.lineHeightMultiple = block.lineSpacing.map { CGFloat(max(0.5, min(5, $0))) * 1.15 } ?? 1.15
        return style
    }

    static func attributes(_ run: RichRun, block: RichBlock, index: Int) -> [NSAttributedString.Key: Any] {
        var a: [NSAttributedString.Key: Any] = [
            .font: font(run, style: block.style),
            .foregroundColor: run.color.flatMap(UIColor.init(hex:)) ?? ink,
            .paragraphStyle: paragraphStyle(block),
            .off42Run: RunInfo(run: run, block: index),
        ]
        if run.underline || run.link != nil { a[.underlineStyle] = NSUnderlineStyle.single.rawValue }
        if run.strike { a[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
        if let highlight = run.highlight.flatMap(UIColor.init(hex:)) { a[.backgroundColor] = highlight }
        if let position = run.position, let font = a[.font] as? UIFont {
            // Superscript and subscript: two-thirds size, raised or lowered by a third of the size.
            a[.font] = font.withSize(font.pointSize * 0.66)
            a[.baselineOffset] = position == "superscript" ? font.pointSize * 0.35 : -font.pointSize * 0.15
        }
        if run.link != nil, run.color == nil { a[.foregroundColor] = UIColor(rgb: 0x1A5FD0) }
        return a
    }

    /// The text and each block's range in it (UTF-16, without the line break after it).
    static func build(_ document: RichDocument, width: CGFloat, image: (UInt64) -> UIImage?) -> (NSAttributedString, [NSRange]) {
        let text = NSMutableAttributedString()
        var ranges: [NSRange] = []
        for (i, block) in document.blocks.enumerated() {
            let start = text.length
            switch block.kind {
            case .paragraph:
                for run in block.runs where !run.text.isEmpty {
                    let shown = run.text.replacingOccurrences(of: "\r\n", with: "\u{2028}").replacingOccurrences(of: "\n", with: "\u{2028}")
                        .replacingOccurrences(of: "\r", with: "\u{2028}")
                    text.append(NSAttributedString(string: shown, attributes: attributes(run, block: block, index: i)))
                }
            case .table, .image, .pageBreak:
                let attachment = NSTextAttachment()
                let picture: UIImage?
                switch block.kind {
                case .table: picture = TableImage.draw(block.rows, width: width)
                case .image: picture = image(block.id)
                default: picture = TableImage.rule(width: width)
                }
                if let picture {
                    attachment.image = picture
                    let w = min(width, picture.size.width)
                    attachment.bounds = CGRect(x: 0, y: 0, width: w, height: picture.size.height * w / max(picture.size.width, 1))
                }
                var attributes = attributes(RichRun(text: ""), block: block, index: i)
                attributes[.attachment] = attachment
                text.append(NSAttributedString(string: "\u{FFFC}", attributes: attributes))
            }
            // A checklist item's box is the engine's ☐/☒ character (part of the text, so offsets stay the engine's):
            // it is drawn clear and the system checkbox symbol is drawn over it (MarkerView).
            if block.checked != nil, text.length > start, let first = (text.string as NSString).substring(with: NSRange(location: start, length: 1)).unicodeScalars.first,
               (0x2610...0x2612).contains(first.value) {
                text.addAttribute(.foregroundColor, value: UIColor.clear, range: NSRange(location: start, length: 1))
            }
            ranges.append(NSRange(location: start, length: text.length - start))
            if i + 1 < document.blocks.count {
                // The break carries this paragraph's style (alignment and spacing belong to the paragraph's end).
                let template = block.runs.last ?? RichRun(text: "")
                text.append(NSAttributedString(string: "\n", attributes: attributes(template, block: block, index: i)))
            }
        }
        if document.blocks.isEmpty { text.append(NSAttributedString(string: "")) }
        return (text, ranges)
    }
}

/// Tables and page breaks drawn as pictures in the text (read-only on the phone).
enum TableImage {
    static func draw(_ rows: [[String]], width: CGFloat) -> UIImage? {
        let columns = rows.map(\.count).max() ?? 0
        guard columns > 0, width > 20 else { return nil }
        let font = UIFont.systemFont(ofSize: UIFontMetrics(forTextStyle: .body).scaledValue(for: 15))
        let bold = UIFont.systemFont(ofSize: font.pointSize, weight: .semibold)
        let column = width / CGFloat(columns)
        let pad: CGFloat = 8
        var heights: [CGFloat] = []
        for (r, row) in rows.enumerated() {
            var h: CGFloat = font.lineHeight + pad * 2
            for text in row {
                let box = (text as NSString).boundingRect(with: CGSize(width: column - pad * 2, height: .greatestFiniteMagnitude),
                                                          options: .usesLineFragmentOrigin, attributes: [.font: r == 0 ? bold : font], context: nil)
                h = max(h, ceil(box.height) + pad * 2)
            }
            heights.append(h)
        }
        let size = CGSize(width: width, height: heights.reduce(0, +) + 1)
        return UIGraphicsImageRenderer(size: size).image { context in
            let line = UIColor(rgb: 0xDFE3EA)
            UIColor(rgb: 0xEEF1F6).setFill()
            context.fill(CGRect(x: 0, y: 0, width: width, height: heights.first ?? 0))
            var y: CGFloat = 0
            for (r, row) in rows.enumerated() {
                for c in 0..<columns {
                    let text = c < row.count ? row[c] : ""
                    let rect = CGRect(x: CGFloat(c) * column + pad, y: y + pad, width: column - pad * 2, height: heights[r] - pad * 2)
                    (text as NSString).draw(with: rect, options: .usesLineFragmentOrigin,
                                            attributes: [.font: r == 0 ? bold : font, .foregroundColor: DocLayout.ink], context: nil)
                }
                y += heights[r]
                line.setFill()
                context.fill(CGRect(x: 0, y: y - 0.5, width: width, height: 1))
            }
            line.setStroke()
            context.stroke(CGRect(x: 0.5, y: 0.5, width: width - 1, height: size.height - 1))
            for c in 1..<max(columns, 1) { context.fill(CGRect(x: CGFloat(c) * column, y: 0, width: 1, height: size.height)) }
        }
    }

    static func rule(width: CGFloat) -> UIImage? {
        guard width > 0 else { return nil }
        return UIGraphicsImageRenderer(size: CGSize(width: width, height: 24)).image { context in
            UIColor(rgb: 0xC9CCD3).setFill()
            for x in stride(from: 0, to: width, by: 8) { context.fill(CGRect(x: x, y: 11, width: 4, height: 1.5)) }
        }
    }
}
