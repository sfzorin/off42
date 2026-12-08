import Foundation

/// The engine's PDF of a document (Pages view and Save As PDF), a workbook or a deck, with the options and resources
/// the app supplies: title, file name and the local date and time; the pictures of Markdown and HTML files that sit
/// next to the file; and fonts for the scripts and emoji the document uses (see `DeviceFonts`).
enum PdfOutput {
    /// The options of a workbook's PDF: the sheet shown on screen (`sheet`, 0-based) with its charts, or every sheet
    /// when `sheet` is nil ("PDF, all sheets").
    static func spreadsheetOptions(sheet: Int?) -> String {
        guard let sheet else { return #"{"allSheets":true,"charts":true}"# }
        return #"{"sheet":\#(sheet),"charts":true}"#
    }

    /// Save As formats of a workbook or deck: the formats it is written in, then PDF (a copy; the screen stays).
    static func officeFormats(_ writable: [String]) -> [String] {
        writable.contains("pdf") ? writable : writable + ["pdf"]
    }

    /// The options JSON: the title (the file name without its extension, used when the document has no title of its
    /// own), the file name, and the local date and time for DATE/TIME fields. The author stays the document's own:
    /// iOS gives apps no user name.
    static func optionsJSON(title: String, fileName: String, now: Date = Date(), calendar: Calendar = .current,
                            author: String = "") -> String {
        let c = calendar.dateComponents([.year, .month, .day, .hour, .minute], from: now)
        var options: [String: String] = [
            "title": title,
            "fileName": fileName,
            "date": String(format: "%04d-%02d-%02d", c.year ?? 1970, c.month ?? 1, c.day ?? 1),
            "time": String(format: "%02d:%02d", c.hour ?? 0, c.minute ?? 0),
        ]
        if !author.isEmpty { options["author"] = author }
        let data = (try? JSONSerialization.data(withJSONObject: options, options: [.sortedKeys])) ?? Data("{}".utf8)
        return String(decoding: data, as: UTF8.self)
    }

    /// Whether a picture address names a file next to the document (not data:, not remote, not absolute).
    static func isRelativePicture(_ src: String) -> Bool {
        let lower = src.trimmingCharacters(in: .whitespaces).lowercased()
        if lower.isEmpty || lower.hasPrefix("data:") || lower.hasPrefix("//") || lower.hasPrefix("/") { return false }
        guard let colon = lower.firstIndex(of: ":") else { return true }
        let scheme = lower[..<colon]
        return !(scheme.count > 1 && scheme.allSatisfy { $0.isLetter || $0.isNumber || "+-.".contains($0) })
    }

    /// The relative picture addresses of a Markdown/HTML file, in order, once each.
    static func relativePictures(_ blocks: [MarkupBlock]) -> [String] {
        var seen = Set<String>()
        return blocks.flatMap { $0.pieces.compactMap(\.src) }.filter { isRelativePicture($0) && seen.insert($0).inserted }
    }

    /// The bytes of the pictures readable in the file's folder (Files grants access to the folder of a file opened
    /// from it when the provider allows; others print as links with their text).
    static func resources(pictures: [String], folder: URL?) -> [String: Data] {
        guard let folder else { return [:] }
        let scoped = folder.startAccessingSecurityScopedResource()
        defer { if scoped { folder.stopAccessingSecurityScopedResource() } }
        var found: [String: Data] = [:]
        for src in pictures {
            let plain = String(src.split(separator: "?", maxSplits: 1).first ?? Substring(src))
                .split(separator: "#", maxSplits: 1).first.map(String.init) ?? src
            let path = plain.removingPercentEncoding ?? plain
            let url = folder.appendingPathComponent(path).standardizedFileURL
            // Only files inside the document's folder.
            guard url.path.hasPrefix(folder.standardizedFileURL.path + "/") else { continue }
            if let data = try? Data(contentsOf: url) { found[src] = data }
        }
        return found
    }

    /// Everything a document's PDF needs, gathered on the main thread; laid out with `render` on a worker.
    struct Job: Sendable {
        let bytes: Data
        let from: String
        let options: String
        let resources: [String: Data]
        let text: String
    }

    /// The job for a file's current state (call `AppModel.syncText` first for text editors).
    static func job(_ file: OpenedFile, now: Date = Date()) -> Job {
        let from = file.isTextEditor && !TextFiles.richFormats.contains(file.ext) ? "txt" : file.ext
        var resources: [String: Data] = [:]
        var text = ""
        switch file.content {
        case let .markup(session)?:
            text = session.source
            resources = Self.resources(pictures: relativePictures(session.blocks), folder: file.folder)
        case let .text(session)?: text = session.text
        case let .document(html, _)?: text = decodeCharacterReferences(html)
        default: break
        }
        return Job(bytes: file.bytes, from: from, options: optionsJSON(title: file.stem, fileName: file.name, now: now),
                   resources: resources, text: text)
    }

    /// The paginated PDF of a job: the fonts its scripts and emoji need are registered first.
    static func render(_ job: Job) throws -> Data {
        DeviceFonts.prepare(bytes: job.bytes, from: job.from, text: job.text)
        return try documentPdfWithResources(bytes: job.bytes, from: job.from, options: job.options, resources: job.resources)
    }

    /// HTML numeric character references (&#128512; &#x1F600;) as characters.
    static func decodeCharacterReferences(_ html: String) -> String {
        guard html.contains("&#") else { return html }
        let pattern = try! NSRegularExpression(pattern: "&#(x[0-9a-fA-F]+|[0-9]+);")
        let ns = html as NSString
        var out = ""
        var last = 0
        for match in pattern.matches(in: html, range: NSRange(location: 0, length: ns.length)) {
            out += ns.substring(with: NSRange(location: last, length: match.range.location - last))
            let value = ns.substring(with: match.range(at: 1))
            let code = value.hasPrefix("x") ? UInt32(value.dropFirst(), radix: 16) : UInt32(value)
            if let code, let scalar = Unicode.Scalar(code) { out.unicodeScalars.append(scalar) } else { out += ns.substring(with: match.range) }
            last = match.range.location + match.range.length
        }
        return out + ns.substring(from: last)
    }
}
