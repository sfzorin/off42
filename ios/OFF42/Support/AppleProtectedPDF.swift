import Foundation
import PDFKit

/// Protected PDF bytes stay in the system document reader. The original bytes remain the file's
/// payload for display, Save and Share. Ordinary PDFs keep the existing Rust code path.
enum AppleProtectedPDF {
    private static let nodeLimit = 10_000

    private static let protectedInput = "Protected PDF requires the system PDF reader"

    static func documentInfo(_ data: Data) throws -> PdfInfo {
        do { return try pdfInfo(bytes: data) } catch {
            guard error.engineMessage.contains(protectedInput), let info = try info(for: data) else { throw error }
            return info
        }
    }

    static func pageOutput(_ data: Data, index: UInt32, extract: Bool) throws -> Data {
        do { return try pdfPageOutput(bytes: data, index: index, extract: extract) } catch {
            // The shared mobile editor has always refused to rewrite originally protected files.
            guard error.engineMessage.contains(protectedInput) else { throw error }
            throw issue("Password-protected PDF: use Open")
        }
    }

    static func info(for data: Data) throws -> PdfInfo? {
        // Match the size bound of the portable PDF engine before passing input to either parser.
        guard data.count <= 256 * 1_024 * 1_024 else { throw issue("PDF exceeds file limit") }
        guard let provider = CGDataProvider(data: data as CFData), let cg = CGPDFDocument(provider), cg.isEncrypted
        else { return nil }
        guard cg.isUnlocked else {
            return PdfInfo(
                encrypted: true, editable: false, pages: 0, metadata: [], bookmarks: [], attachments: [], formFields: []
            )
        }
        guard let catalog = cg.catalog, let view = PDFDocument(data: data) else { throw issue("Invalid PDF catalog") }
        guard (1...1000).contains(cg.numberOfPages) else { throw issue("page limit exceeded") }
        try checkSignatures(catalog)
        var metadata = [MetadataEntry]()
        if let source = cg.info {
            for key in ["Title", "Author", "Subject", "Keywords", "Creator", "Producer"] {
                if let value = string(source, key) { metadata.append(MetadataEntry(key: key, value: value)) }
            }
        }
        let bookmarks = readBookmarks(view.outlineRoot)
        let names = dictionary(catalog, "Names").flatMap { dictionary($0, "EmbeddedFiles") }
        let form = dictionary(catalog, "AcroForm")
        let fields = try form.map { try readFields(array($0, "Fields")) } ?? []
        return PdfInfo(
            encrypted: false, editable: view.allowsDocumentChanges, pages: UInt32(cg.numberOfPages), metadata: metadata,
            bookmarks: bookmarks, attachments: names.map(readAttachments) ?? [], formFields: fields)
    }

    private static func readBookmarks(_ root: PDFOutline?) -> [String] {
        guard let root else { return [] }
        var pending = [(root, 0, -1)]
        var visited = Set<ObjectIdentifier>()
        var bookmarks = [String]()
        while let (node, index, depth) = pending.popLast() {
            guard index < node.numberOfChildren else { continue }
            guard depth < 64, bookmarks.count < 10_000, let child = node.child(at: index),
                visited.insert(ObjectIdentifier(child)).inserted
            else { return [] }
            pending.append((node, index + 1, depth))
            bookmarks.append(String(repeating: "  ", count: depth + 1) + (child.label ?? ""))
            pending.append((child, 0, depth + 1))
        }
        return bookmarks
    }

    /// Inspect reachable dictionaries, including streams, without expanding stream contents.
    /// Digital signature fields and signed documents require the same read-only handling as the shared editor.
    private static func checkSignatures(_ catalog: CGPDFDictionaryRef) throws {
        enum Container { case dictionary(CGPDFDictionaryRef), array(CGPDFArrayRef) }
        let limit = 1_000_000
        var pending = [Container.dictionary(catalog)]
        var seenDictionaries = Set<CGPDFDictionaryRef>()
        var seenArrays = Set<CGPDFArrayRef>()
        var count = 0
        func appendContainer(_ value: CGPDFObjectRef) {
            switch CGPDFObjectGetType(value) {
            case .dictionary:
                var valueDict: CGPDFDictionaryRef?
                if CGPDFObjectGetValue(value, .dictionary, &valueDict), let valueDict {
                    pending.append(.dictionary(valueDict))
                }
            case .array:
                var valueArray: CGPDFArrayRef?
                if CGPDFObjectGetValue(value, .array, &valueArray), let valueArray {
                    pending.append(.array(valueArray))
                }
            case .stream:
                var stream: CGPDFStreamRef?
                if CGPDFObjectGetValue(value, .stream, &stream), let stream,
                    let streamDict = CGPDFStreamGetDictionary(stream)
                {
                    pending.append(.dictionary(streamDict))
                }
            default: break
            }
        }
        while let next = pending.popLast() {
            switch next {
            case .dictionary(let d):
                guard seenDictionaries.insert(d).inserted else { continue }
                var ranges: CGPDFObjectRef?
                if CGPDFDictionaryGetObject(d, "ByteRange", &ranges) || name(d, "FT") == "Sig"
                    || name(d, "Type") == "Sig"
                {
                    throw issue("signature fields unsupported for editing or encrypted viewing")
                }
                count += CGPDFDictionaryGetCount(d)
                guard count <= limit else { throw issue("PDF object count limit exceeded") }
                CGPDFDictionaryApplyBlock(
                    d,
                    { _, value, _ in
                        appendContainer(value)
                        return true
                    }, nil)
            case .array(let a):
                guard seenArrays.insert(a).inserted else { continue }
                let length = CGPDFArrayGetCount(a)
                count += length
                guard count <= limit else { throw issue("PDF object count limit exceeded") }
                for i in 0..<length {
                    var value: CGPDFObjectRef?
                    if CGPDFArrayGetObject(a, i, &value), let value { appendContainer(value) }
                }
            }
        }
    }

    private static func issue(_ message: String) -> NSError {
        NSError(domain: "OFF42.PDF", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
    }

    private static func string(_ dict: CGPDFDictionaryRef, _ key: String) -> String? {
        var value: CGPDFStringRef?
        guard CGPDFDictionaryGetString(dict, key, &value), let value else { return nil }
        return CGPDFStringCopyTextString(value) as String?
    }

    private static func name(_ dict: CGPDFDictionaryRef, _ key: String) -> String? {
        var value: UnsafePointer<CChar>?
        guard CGPDFDictionaryGetName(dict, key, &value), let value else { return nil }
        return String(cString: value)
    }

    private static func dictionary(_ dict: CGPDFDictionaryRef, _ key: String) -> CGPDFDictionaryRef? {
        var value: CGPDFDictionaryRef?
        return CGPDFDictionaryGetDictionary(dict, key, &value) ? value : nil
    }

    private static func array(_ dict: CGPDFDictionaryRef, _ key: String) -> CGPDFArrayRef? {
        var value: CGPDFArrayRef?
        return CGPDFDictionaryGetArray(dict, key, &value) ? value : nil
    }

    private static func dictionaries(_ array: CGPDFArrayRef?) -> [CGPDFDictionaryRef] {
        guard let array else { return [] }
        return (0..<min(CGPDFArrayGetCount(array), nodeLimit)).compactMap { i in
            var d: CGPDFDictionaryRef?
            return CGPDFArrayGetDictionary(array, i, &d) ? d : nil
        }
    }

    private static func arrayString(_ a: CGPDFArrayRef, _ index: Int) -> String? {
        var s: CGPDFStringRef?
        guard CGPDFArrayGetString(a, index, &s), let s else { return nil }
        return CGPDFStringCopyTextString(s) as String?
    }

    private static func readAttachments(_ root: CGPDFDictionaryRef) -> [String] {
        var pending = [root]
        var seen = Set<CGPDFDictionaryRef>()
        var out = [String]()
        while let node = pending.popLast() {
            guard seen.count < nodeLimit, seen.insert(node).inserted else { return [] }
            if let pairs = array(node, "Names") {
                let count = CGPDFArrayGetCount(pairs)
                guard count.isMultiple(of: 2), count / 2 <= nodeLimit - out.count else { return [] }
                for i in stride(from: 0, to: count, by: 2) {
                    guard let item = arrayString(pairs, i) else { return [] }
                    out.append(item)
                }
            }
            let children = dictionaries(array(node, "Kids"))
            guard children.count <= nodeLimit - pending.count else { return [] }
            pending.append(contentsOf: children.reversed())
        }
        return out
    }

    private static func readFields(_ roots: CGPDFArrayRef?) throws -> [FormField] {
        typealias Entry = (node: CGPDFDictionaryRef, prefix: String, type: String?, flags: Int)
        var pending: [Entry] = dictionaries(roots).reversed().map { ($0, "", nil, 0) }
        var seen = Set<CGPDFDictionaryRef>()
        var fields = [FormField]()
        while let e = pending.popLast() {
            guard seen.count < nodeLimit, seen.insert(e.node).inserted else { continue }
            let part = string(e.node, "T") ?? ""
            let fullName = [e.prefix, part].filter { !$0.isEmpty }.joined(separator: ".")
            let type = name(e.node, "FT") ?? e.type
            if type == "Sig" { throw issue("signature fields unsupported for editing or encrypted viewing") }
            var flags = e.flags
            var stored = 0
            if CGPDFDictionaryGetInteger(e.node, "Ff", &stored) { flags = stored }
            var hasWidget = name(e.node, "Subtype") == "Widget"
            var children = [Entry]()
            for child in dictionaries(array(e.node, "Kids")) {
                if name(child, "Subtype") == "Widget", string(child, "T") == nil {
                    hasWidget = true
                } else {
                    children.append((child, fullName, type, flags))
                }
            }
            guard children.count <= nodeLimit - pending.count else { continue }
            pending.append(contentsOf: children.reversed())
            guard hasWidget, !fullName.isEmpty, flags & 1 == 0 else { continue }
            let kind: String
            switch type {
            case "Tx": kind = "text"
            case "Ch": kind = flags & (1 << 21) != 0 ? "multi-choice (comma separated)" : "choice"
            case "Btn" where flags & (1 << 16) == 0: kind = flags & (1 << 15) != 0 ? "radio" : "checkbox"
            default: continue
            }
            var value = string(e.node, "V") ?? name(e.node, "V") ?? ""
            if let values = array(e.node, "V") {
                value = (0..<min(CGPDFArrayGetCount(values), nodeLimit)).compactMap { arrayString(values, $0) }.joined(
                    separator: ",")
            }
            fields.append(FormField(name: fullName, kind: kind, value: value))
        }
        return fields
    }
}
