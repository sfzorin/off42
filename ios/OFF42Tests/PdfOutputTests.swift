import CoreText
import PDFKit
import UIKit
import UniformTypeIdentifiers
import XCTest
@testable import OFF42

/// The engine's PDFs on iOS: options, pictures next to the file, the device's fonts for other scripts and colour emoji
/// (registered by file or by tables), EPUB and Word 97 files, and workbooks and decks saved as PDF.
final class PdfOutputTests: XCTestCase {
    private func fixture(_ name: String) throws -> Data {
        let url = try XCTUnwrap(Bundle(for: Self.self).url(forResource: name, withExtension: nil, subdirectory: "fixtures"),
                                "fixture \(name)")
        return try Data(contentsOf: url)
    }

    private func temporaryFolder() throws -> URL {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        return folder
    }

    /// Pixels of the first page, drawn at twice its size on white, that match (red, green, blue).
    private func pagePixels(_ pdf: Data, _ matches: (Int, Int, Int) -> Bool) throws -> Int {
        let page = try XCTUnwrap(PDFDocument(data: pdf)?.page(at: 0))
        let bounds = page.bounds(for: .mediaBox)
        let width = Int(bounds.width * 2), height = Int(bounds.height * 2)
        var pixels = [UInt8](repeating: 255, count: width * height * 4)
        let context = try XCTUnwrap(CGContext(data: &pixels, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                                              space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.setFillColor(UIColor.white.cgColor)
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        context.scaleBy(x: 2, y: 2)
        page.draw(with: .mediaBox, to: context)
        var count = 0
        for i in stride(from: 0, to: pixels.count, by: 4) where matches(Int(pixels[i]), Int(pixels[i + 1]), Int(pixels[i + 2])) { count += 1 }
        return count
    }

    private func redPNG() -> Data {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: CGSize(width: 40, height: 30), format: format).image { context in
            UIColor.red.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 40, height: 30))
        }.pngData()!
    }

    func testOptionsCarryTitleFileNameAndLocalDateAndTime() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "Europe/Moscow")!
        let date = calendar.date(from: DateComponents(year: 2026, month: 3, day: 7, hour: 9, minute: 5))!
        let json = PdfOutput.optionsJSON(title: "Отчёт \"Q4\"", fileName: "Отчёт \"Q4\".md", now: date, calendar: calendar)
        let options = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: String])
        XCTAssertEqual(options, ["title": "Отчёт \"Q4\"", "fileName": "Отчёт \"Q4\".md", "date": "2026-03-07", "time": "09:05"])
        XCTAssertNil(options["author"], "the document's own author is kept")
        // The file name titles a document without a title of its own.
        let file = OpenedFile.load(id: 1, name: "Quarterly notes.md", ext: "md", kind: .document, bytes: Data("Plain paragraph.\n".utf8))
        let pdf = try PdfOutput.render(PdfOutput.job(file))
        XCTAssertEqual(PDFDocument(data: pdf)?.documentAttributes?[PDFDocumentAttribute.titleAttribute] as? String, "Quarterly notes")
    }

    func testPicturesNextToTheFileArePrinted() throws {
        for src in ["pic.png", "notes.assets/a%20b.png", "./a.gif"] { XCTAssertTrue(PdfOutput.isRelativePicture(src), src) }
        for src in ["data:image/png;base64,AA", "https://example.com/a.png", "//cdn/a.png", "/abs/a.png", "file:///a.png"] {
            XCTAssertFalse(PdfOutput.isRelativePicture(src), src)
        }
        let folder = try temporaryFolder()
        try FileManager.default.createDirectory(at: folder.appendingPathComponent("notes.assets"), withIntermediateDirectories: true)
        try redPNG().write(to: folder.appendingPathComponent("notes.assets/chart one.png"))
        try Data("secret".utf8).write(to: folder.deletingLastPathComponent().appendingPathComponent("outside-\(UUID().uuidString).png"))
        let markdown = "# Pictures\n\n![Chart](notes.assets/chart%20one.png)\n\n![Missing](missing.png)\n\n![Out](../x.png)\n"
        let file = OpenedFile.load(id: 1, name: "notes.md", ext: "md", kind: .document, bytes: Data(markdown.utf8), folder: folder)
        let job = PdfOutput.job(file)
        XCTAssertEqual(Set(job.resources.keys), ["notes.assets/chart%20one.png"], "only pictures inside the file's folder")
        let red = { (r: Int, g: Int, b: Int) in r > 200 && g < 60 && b < 60 }
        XCTAssertGreaterThan(try pagePixels(try PdfOutput.render(job), red), 500)
        // Without the folder the picture prints as a link.
        let bare = OpenedFile.load(id: 2, name: "notes.md", ext: "md", kind: .document, bytes: Data(markdown.utf8))
        XCTAssertEqual(try pagePixels(try PdfOutput.render(PdfOutput.job(bare)), red), 0)
    }

    func testOtherScriptsAndEmojiPrintWithTheDevicesFonts() throws {
        let samples = ["Привет мир", "مرحبا بالعالم", "שלום עולם", "你好世界", "こんにちは", "안녕하세요", "สวัสดีครับ", "😀"]
        let markdown = "# Scripts\n\n" + samples.joined(separator: "\n\n") + "\n"
        let docx = try documentConvert(bytes: Data(markdown.utf8), from: "md", to: "docx", dropPackageParts: false)
        let file = OpenedFile.load(id: 1, name: "scripts.docx", ext: "docx", kind: .document, bytes: docx)
        let pdf = try PdfOutput.render(PdfOutput.job(file))
        // Every script now has a font in the engine.
        struct Needs: Decodable { struct Script: Decodable { let id: String; let available: Bool }; let scripts: [Script] }
        let needs = try JSONDecoder().decode(Needs.self, from: Data(try documentFontNeeds(bytes: docx, from: "docx").utf8))
        XCTAssertTrue(Set(["arabic", "hebrew", "cjk", "hangul", "thai", "emoji"]).isSubset(of: Set(needs.scripts.map(\.id))))
        for script in needs.scripts { XCTAssertTrue(script.available, script.id) }
        let text = (PDFDocument(data: pdf)?.string ?? "").components(separatedBy: .whitespacesAndNewlines).joined()
        // PDFKit reads right-to-left runs in its own order (lines of Arabic and Hebrew interleave), so those are
        // checked letter by letter; the others as written.
        let rtl: Set<String> = ["مرحبا بالعالم", "שלום עולם"]
        for sample in samples {
            let plain = sample.replacingOccurrences(of: " ", with: "")
            if rtl.contains(sample) {
                XCTAssertTrue(plain.allSatisfy { text.contains($0) }, "\(sample) in \(text)")
            } else {
                XCTAssertTrue(text.contains(plain), "\(sample) in \(text)")
            }
        }
        // Drawn: dark text and the emoji in colour.
        XCTAssertGreaterThan(try pagePixels(pdf) { r, g, b in r < 80 && g < 80 && b < 80 }, 2000)
        XCTAssertGreaterThan(try pagePixels(pdf) { r, g, b in max(r, g, b) - min(r, g, b) > 100 }, 50, "emoji in colour")
    }

    /// RGBA pixels (premultiplied, on white) of an image.
    private struct Pixels {
        let width: Int, height: Int
        var data: [UInt8]

        init(width: Int, height: Int, draw: (CGContext) -> Void) throws {
            self.width = width
            self.height = height
            data = [UInt8](repeating: 255, count: width * height * 4)
            let context = try XCTUnwrap(CGContext(data: &data, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                                                  space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
            context.setFillColor(UIColor.white.cgColor)
            context.fill(CGRect(x: 0, y: 0, width: width, height: height))
            draw(context)
        }

        func rgb(_ x: Int, _ y: Int) -> (Int, Int, Int) {
            let i = (y * width + x) * 4
            return (Int(data[i]), Int(data[i + 1]), Int(data[i + 2]))
        }

        /// Drawn (not white) pixel.
        func ink(_ x: Int, _ y: Int) -> Bool {
            let (r, g, b) = rgb(x, y)
            return 255 - min(r, g, b) > 10
        }

        /// The row bands that hold drawing, top to bottom (gaps over `gap` rows split them; bands under `minimum` dropped).
        func bands(gap: Int = 5, minimum: Int = 20) -> [Range<Int>] {
            var bands: [Range<Int>] = []
            var start: Int?, last = -gap - 1
            for y in 0..<height where (0..<width).contains(where: { ink($0, y) }) {
                if let first = start, y > last + gap { bands.append(first..<(last + 1)); start = y } else if start == nil { start = y }
                last = y
            }
            if let first = start { bands.append(first..<(last + 1)) }
            return bands.filter { $0.count >= minimum }
        }

        struct Stats { let width: Int; let height: Int; let mean: (Double, Double, Double); let darkEdges: Int; let edges: Int }

        /// The drawing in rows `band`: its box, the mean colour of its pixels, and how many of its outer pixels are
        /// darker by over 25 (luminance) than every inner pixel within 3 pixels (a dark fringe).
        func stats(rows band: Range<Int>) -> Stats {
            var minX = width, maxX = -1, sum = (0.0, 0.0, 0.0), count = 0.0, edges = 0, dark = 0
            func luma(_ p: (Int, Int, Int)) -> Double { 0.299 * Double(p.0) + 0.587 * Double(p.1) + 0.114 * Double(p.2) }
            func edge(_ x: Int, _ y: Int) -> Bool {
                ink(x, y) && [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)].contains { !($0.0 >= 0 && $0.0 < width && $0.1 >= 0 && $0.1 < height) || !ink($0.0, $0.1) }
            }
            for y in band {
                for x in 0..<width where ink(x, y) {
                    let p = rgb(x, y)
                    minX = min(minX, x); maxX = max(maxX, x)
                    sum = (sum.0 + Double(p.0), sum.1 + Double(p.1), sum.2 + Double(p.2)); count += 1
                    guard edge(x, y) else { continue }
                    var inner = Double.infinity
                    for dy in -3...3 { for dx in -3...3 {
                        let (u, v) = (x + dx, y + dy)
                        guard u >= 0, u < width, v >= band.lowerBound, v < band.upperBound, ink(u, v), !edge(u, v) else { continue }
                        inner = min(inner, luma(rgb(u, v)))
                    } }
                    guard inner.isFinite else { continue }
                    edges += 1
                    if luma(p) < inner - 25 { dark += 1 }
                }
            }
            return Stats(width: maxX - minX + 1, height: band.count, mean: (sum.0 / count, sum.1 / count, sum.2 / count), darkEdges: dark, edges: edges)
        }
    }

    func testEmojiPrintInTheSystemsColours() throws {
        // Only the system's Apple Color Emoji (its file, as iOS keeps it: `emjc` bitmaps on current iOS) is given to
        // the engine, which draws its pictures; they must look as the system draws the same emoji.
        let face = try XCTUnwrap(DeviceFonts.fallbackFont(for: "😀"))
        XCTAssertTrue(DeviceFonts.register(face).contains("Apple Color Emoji"))
        let samples = ["😀", "🚀", "👍", "👍🏽", "🇯🇵"]
        let markdown = samples.map { "# \($0)" }.joined(separator: "\n\n") + "\n"
        let pdf = try documentPdfWithResources(bytes: Data(markdown.utf8), from: "md", options: "{}", resources: [:])
        let document = try XCTUnwrap(PDFDocument(data: pdf))
        XCTAssertEqual(document.string?.components(separatedBy: .whitespacesAndNewlines).joined(), samples.joined(), "their text is kept")
        let page = try XCTUnwrap(document.page(at: 0))
        let box = page.bounds(for: .mediaBox)
        let scale: CGFloat = 8
        let printed = try Pixels(width: Int(box.width * scale), height: Int(box.height * scale)) { context in
            context.scaleBy(x: scale, y: scale)
            page.draw(with: .mediaBox, to: context)
        }
        let bands = printed.bands()
        // One picture each: the skin tone and the flag are single glyphs, not a thumb and a swatch or two letters.
        XCTAssertEqual(bands.count, samples.count)
        for (sample, band) in zip(samples, bands) {
            let pdf = printed.stats(rows: band)
            let font = UIFont(name: "AppleColorEmoji", size: CGFloat(band.count))!
            let text = NSAttributedString(string: sample, attributes: [.font: font])
            let size = text.size()
            let system = try Pixels(width: Int(size.width) + 20, height: Int(size.height) + 20) { context in
                UIGraphicsPushContext(context)
                context.translateBy(x: 0, y: size.height + 20)
                context.scaleBy(x: 1, y: -1)
                text.draw(at: CGPoint(x: 10, y: 10))
                UIGraphicsPopContext()
            }
            let reference = system.stats(rows: try XCTUnwrap(system.bands().first))
            let message = "\(sample): printed \(pdf), system \(reference)"
            XCTAssertEqual(Double(pdf.width) / Double(pdf.height), Double(reference.width) / Double(reference.height), accuracy: 0.06, message)
            XCTAssertEqual(pdf.mean.0, reference.mean.0, accuracy: 8, message)
            XCTAssertEqual(pdf.mean.1, reference.mean.1, accuracy: 8, message)
            XCTAssertEqual(pdf.mean.2, reference.mean.2, accuracy: 8, message)
            XCTAssertGreaterThan(pdf.edges, 300, message)
            XCTAssertEqual(pdf.darkEdges, 0, "no dark fringe at translucent edges: \(message)")
            print("emoji-colour \(message)")
        }
    }

    func testSystemFontsAreRegisteredByFileOrByTables() throws {
        XCTAssertEqual(PdfOutput.decodeCharacterReferences("x &#x1F600; y &#128077; &amp;"), "x 😀 y 👍 &amp;")
        XCTAssertTrue(DeviceFonts.isEmoji(0x1F600))
        XCTAssertFalse(DeviceFonts.isEmoji(0x2605))
        // Apple Color Emoji: Core Text gives its file, which the engine maps (it is far larger than a font in memory).
        // iOS's Apple faces carry their names as Mac Roman records only; the engine reads those.
        let emoji = try XCTUnwrap(DeviceFonts.fallbackFont(for: "😀"))
        let url = try XCTUnwrap(CTFontCopyAttribute(emoji, kCTFontURLAttribute) as? URL)
        XCTAssertTrue(try registerFontFile(path: url.path).contains("Apple Color Emoji"), url.path)
        XCTAssertTrue(DeviceFonts.register(emoji).contains("Apple Color Emoji"))
        let menloFace = CTFontCreateWithName("Menlo-Regular" as CFString, 12, nil)
        let menloURL = try XCTUnwrap(CTFontCopyAttribute(menloFace, kCTFontURLAttribute) as? URL)
        // Menlo by its tables (a face registered by tables once returns no names a second time), then by its file.
        XCTAssertEqual(try registerFontTables(source: CoreTextTables(menloFace)), ["Menlo"])
        XCTAssertEqual(try registerFontFile(path: menloURL.path), ["Menlo"], menloURL.path)
        // Table by table, for faces whose files cannot be read: tables from Core Text; sbix sliced from one copy.
        let tables = CoreTextTables(emoji)
        let head = try XCTUnwrap(tables.table(tag: "head"))
        XCTAssertEqual(head.count, 54)
        XCTAssertEqual(tables.tableRange(tag: "head", offset: 12, length: 4), Data([0x5F, 0x0F, 0x3C, 0xF5]), "head magic")
        XCTAssertEqual(tables.tableRange(tag: "head", offset: 50, length: 10)?.count, 4, "clipped at the end")
        XCTAssertNil(tables.tableRange(tag: "head", offset: 60, length: 4))
        XCTAssertEqual(tables.tableRange(tag: "sbix", offset: 0, length: 2), Data([0, 1]), "sbix version 1")
        XCTAssertNil(tables.table(tag: "zzzz"))
        XCTAssertNil(tables.table(tag: "toolong"))
    }

    @MainActor
    func testEpubAndWord97OpenAndSave() async throws {
        XCTAssertTrue(Set(["epub", "doc"]).isSubset(of: Set(documentOpenFormats())))
        XCTAssertEqual(Files.engineExtension(name: "book", type: UTType(filenameExtension: "epub")), "epub")
        XCTAssertEqual(Files.engineExtension(name: "old", type: UTType(filenameExtension: "doc")), "doc")
        XCTAssertTrue(Files.pickerTypes(.document).contains(UTType(filenameExtension: "epub")!))
        XCTAssertTrue(Files.pickerTypes(.document).contains(UTType(filenameExtension: "doc")!))
        let folder = try temporaryFolder()
        let model = AppModel(environment: ["OFF42_UITEST_EXPORT_DIR": folder.path])

        let bookOpened = await model.openBytes(name: "book.epub", type: nil, bytes: try fixture("sample.epub"))
        let book = try XCTUnwrap(bookOpened)
        guard case let .document(_, info)? = book.content else { return XCTFail(book.error ?? "EPUB did not open") }
        XCTAssertGreaterThan(info.words, 10)
        XCTAssertEqual(DocumentViewMode.views(ext: "epub"), [.continuous])
        await model.saveAs(book, to: "epub")
        let saved = try Data(contentsOf: folder.appendingPathComponent("book.epub"))
        XCTAssertEqual(try documentInfo(bytes: saved, from: "epub").words, info.words)

        let wordOpened = await model.openBytes(name: "old.doc", type: nil, bytes: try fixture("sample.doc"))
        let word = try XCTUnwrap(wordOpened)
        guard case let .document(html, _)? = word.content else { return XCTFail(word.error ?? "Word 97 did not open") }
        XCTAssertTrue(html.contains("Привет, мир"))
        XCTAssertGreaterThan(PDFDocument(data: try PdfOutput.render(PdfOutput.job(word)))?.pageCount ?? 0, 0)
        // Save As .docx (the default) converts and the screen continues in the .docx.
        await model.saveAs(word, to: "docx")
        let docx = try Data(contentsOf: folder.appendingPathComponent("old.docx"))
        XCTAssertTrue(try documentHtml(bytes: docx, from: "docx").contains("Привет, мир"))
        XCTAssertEqual(model.files.first { $0.id == word.id }?.name, "old.docx")
    }

    @MainActor
    func testWorkbooksAndDecksSaveAsPdfCopies() async throws {
        XCTAssertEqual(PdfOutput.officeFormats(saveFormats(kind: .spreadsheet)), ["xlsx", "ods", "csv", "pdf"])
        XCTAssertEqual(PdfOutput.officeFormats([]), ["pdf"])
        let folder = try temporaryFolder()
        let model = AppModel(environment: ["OFF42_UITEST_EXPORT_DIR": folder.path])
        let bookOpened = await model.openBytes(name: "two-sheets.xlsx", type: nil, bytes: try fixture("two-sheets.xlsx"))
        let book = try XCTUnwrap(bookOpened)
        XCTAssertEqual(PdfOutput.spreadsheetOptions(sheet: 1), #"{"sheet":1,"charts":true}"#)
        XCTAssertEqual(PdfOutput.spreadsheetOptions(sheet: nil), #"{"allSheets":true,"charts":true}"#)
        // The sheet on screen (the second here) is printed, not the workbook's active sheet.
        let output = folder.appendingPathComponent("two-sheets.pdf")
        await model.saveAs(book, to: "pdf", sheet: 1)
        let second = try XCTUnwrap(PDFDocument(url: output)?.string)
        XCTAssertTrue(second.contains("Second value"), second)
        XCTAssertFalse(second.contains("Tea"), second)
        await model.saveAs(book, to: "pdf", sheet: 0)
        let first = try XCTUnwrap(PDFDocument(url: output))
        XCTAssertTrue(first.string?.contains("Tea") == true)
        XCTAssertFalse(first.string?.contains("Second value") == true)
        // "PDF, all sheets": every sheet.
        await model.saveAs(book, to: "pdf", sheet: nil)
        let all = try XCTUnwrap(PDFDocument(url: output))
        XCTAssertEqual(all.pageCount, first.pageCount + PDFDocument(data: try spreadsheetPdf(bytes: book.bytes, from: "xlsx",
                                                                                          options: PdfOutput.spreadsheetOptions(sheet: 1)))!.pageCount)
        XCTAssertTrue(all.string?.contains("Tea") == true && all.string?.contains("Second value") == true)
        XCTAssertEqual(model.files.first { $0.id == book.id }?.name, "two-sheets.xlsx")
        let xlsOpened = await model.openBytes(name: "sample.xls", type: nil, bytes: try fixture("sample.xls"))
        let xls = try XCTUnwrap(xlsOpened)
        await model.saveAs(xls, to: "pdf")
        XCTAssertGreaterThan(try pdfInfo(bytes: try Data(contentsOf: folder.appendingPathComponent("sample.pdf"))).pages, 0)

        let deckOpened = await model.openBytes(name: "deck.pptx", type: nil, bytes: try fixture("sample.pptx"))
        let deck = try XCTUnwrap(deckOpened)
        await model.saveAs(deck, to: "pdf")
        let slides = try Data(contentsOf: folder.appendingPathComponent("deck.pdf"))
        let visible = try presentationOutline(bytes: try fixture("sample.pptx"), from: "pptx").filter { !$0.hidden }.count
        XCTAssertEqual(Int(try pdfInfo(bytes: slides).pages), visible)
        XCTAssertEqual(model.files.count, 3, "PDF copies do not open")
    }

}
