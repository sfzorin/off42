import PDFKit
import UIKit
import XCTest
@testable import OFF42

/// The approved mobile editing flow (canvas page 12): New creates a file in place, edits join a multi-step Undo
/// history and are written back where the file lives, recent files are pinned and searched, templates build, the
/// signature becomes page content, and scans carry a text layer and pile up.
@MainActor
final class EditingFlowTests: XCTestCase {
    private func temporaryFolder() throws -> URL {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        return folder
    }

    private func model(_ folder: URL) -> AppModel {
        AppModel(environment: ["OFF42_UITEST_EXPORT_DIR": folder.path, "OFF42_UITEST_CREATE_DIR": folder.path])
    }

    private func cell(_ bytes: Data, _ address: String) throws -> String {
        try officeRead(bytes: bytes, ext: "xlsx", index: 0, address: address).text
    }

    private func write(_ bytes: Data, _ address: String, _ text: String) throws -> Data {
        try officeWrite(bytes: bytes, ext: "xlsx", index: 0, address: address,
                        field: OfficeField(count: 0, title: "", text: text, notes: ""))
    }

    // MARK: New, edit in place, autosave, Undo

    func testNewWorkbookIsCreatedInPlaceAndEditsAreWrittenBack() async throws {
        let folder = try temporaryFolder()
        let model = model(folder)
        await model.create(.spreadsheets)
        let file = try XCTUnwrap(model.files.first, "New opens the created file")
        let url = try XCTUnwrap(file.url, "the file is edited where it lives, not as a copy")
        XCTAssertEqual(url.deletingLastPathComponent().standardizedFileURL.path, folder.standardizedFileURL.path)
        XCTAssertTrue(FileManager.default.fileExists(atPath: url.path))
        // The editor is pushed as soon as the section's browser is in place (OFF42 switches section first).
        for _ in 0..<20 where model.path != [file.id] { try await Task.sleep(for: .milliseconds(50)) }
        XCTAssertEqual(model.path, [file.id], "the editor is pushed")
        XCTAssertTrue(FileStore.savesInPlace(file))

        try await model.replace(file, with: try write(file.bytes, "B2", "42"))
        XCTAssertEqual(model.saveStates[file.id], .edited)
        await model.saveNow(file.id)
        XCTAssertEqual(model.saveStates[file.id], .saved)
        XCTAssertEqual(try cell(Data(contentsOf: url), "B2"), "42", "the edit is in the file on disk")
        XCTAssertEqual(model.recents.entries.count, 1, "the new file is a recent file")
    }

    func testUndoAndRedoWalkSeveralSteps() async throws {
        let folder = try temporaryFolder()
        let model = model(folder)
        await model.create(.spreadsheets)
        let original = try XCTUnwrap(model.files.first)
        try await model.replace(original, with: try write(original.bytes, "A1", "one"))
        let first = try XCTUnwrap(model.files.first)
        try await model.replace(first, with: try write(first.bytes, "A2", "two"))
        let second = try XCTUnwrap(model.files.first)
        try await model.replace(second, with: try write(second.bytes, "A3", "three"))
        XCTAssertTrue(model.canUndo(original.id))
        XCTAssertFalse(model.canRedo(original.id))

        for _ in 0..<3 { model.history(try XCTUnwrap(model.files.first), undo: true) }
        XCTAssertEqual(model.files.first?.bytes, original.bytes, "three Undo steps return to the new file")
        XCTAssertFalse(model.canUndo(original.id))
        model.history(try XCTUnwrap(model.files.first), undo: false)
        model.history(try XCTUnwrap(model.files.first), undo: false)
        let redone = try XCTUnwrap(model.files.first)
        XCTAssertEqual(try cell(redone.bytes, "A2"), "two")
        XCTAssertEqual(try cell(redone.bytes, "A3"), "", "the third step is still to redo")
        XCTAssertTrue(model.canRedo(original.id))

        // The restored state is written back like any edit.
        await model.saveNow(original.id)
        XCTAssertEqual(try cell(Data(contentsOf: try XCTUnwrap(redone.url)), "A2"), "two")
    }

    // MARK: Recent files

    func testRecentsPinFirstSearchTextAndSurviveRelaunch() throws {
        let folder = try temporaryFolder()
        let storage = folder.appendingPathComponent("recent-files.json")
        let store = RecentStore(storage: storage)
        var urls: [URL] = []
        for name in ["Budget.xlsx", "Отчёт.docx", "Notes.md"] {
            let url = folder.appendingPathComponent(name)
            try Data("x".utf8).write(to: url)
            urls.append(url)
        }
        let base = Date(timeIntervalSince1970: 1_800_000_000)
        let budget = try XCTUnwrap(store.record(url: urls[0], section: .spreadsheets, text: "rent 1200", date: base))
        store.record(url: urls[1], section: .documents, text: "Квартальный отчёт о выручке", date: base + 60)
        store.record(url: urls[2], section: .documents, date: base + 120)
        XCTAssertEqual(store.sorted.map(\.name), ["Notes.md", "Отчёт.docx", "Budget.xlsx"], "newest first")

        store.setPinned(budget, true)
        XCTAssertEqual(store.sorted.first?.name, "Budget.xlsx", "pinned files come first")
        store.record(url: urls[0], section: .spreadsheets, date: base + 180)
        XCTAssertEqual(store.entries.count, 3, "opening again refreshes the entry")

        XCTAssertEqual(store.sorted.filter { RecentStore.matches($0, "ВЫРУЧКЕ") }.map(\.name), ["Отчёт.docx"], "search reads the text")
        XCTAssertEqual(store.sorted.filter { RecentStore.matches($0, "otchet") }.count, 0)
        XCTAssertEqual(store.sorted.filter { RecentStore.matches($0, "отчет") }.map(\.name), ["Отчёт.docx"], "diacritics are ignored")
        XCTAssertEqual(store.sorted.filter { RecentStore.matches($0, "1200") }.map(\.name), ["Budget.xlsx"])

        let reloaded = RecentStore(storage: storage)
        XCTAssertEqual(reloaded.sorted.map(\.name), store.sorted.map(\.name))
        XCTAssertEqual(reloaded.sorted.first?.pinned, true)
        XCTAssertEqual(reloaded.resolve(try XCTUnwrap(reloaded.sorted.first))?.lastPathComponent, "Budget.xlsx")
    }

    func testRecentKeyIgnoresTheMovedAppContainer() {
        let old = "/var/mobile/Containers/Data/Application/95958E06-AE88-4301-A849-D6B6D0E3CA09/Documents/A.pdf"
        let new = "/var/mobile/Containers/Data/Application/C1DB4550-8754-4EA0-BBE0-AFDD1282B8B9/Documents/A.pdf"
        XCTAssertEqual(RecentStore.key(old), RecentStore.key(new))
        XCTAssertEqual(RecentStore.key(old), "~/Documents/A.pdf")
        let cloud = "/private/var/mobile/Library/Mobile Documents/com~apple~CloudDocs/A.pdf"
        XCTAssertEqual(RecentStore.key(cloud), cloud)
    }

    // MARK: Templates

    func testEveryTemplateBuildsAnEditableFile() throws {
        for section in [AppSection.documents, .spreadsheets, .presentations] {
            let templates = FileTemplate.all(section)
            XCTAssertFalse(templates.isEmpty, "\(section) has templates")
            for template in templates {
                let bytes = try template.build()
                let first = try officeRead(bytes: bytes, ext: template.ext, index: 0, address: section == .spreadsheets ? "A1" : "")
                XCTAssertFalse(first.text.isEmpty && first.title.isEmpty, "\(template.id) has content")
                if section != .spreadsheets { XCTAssertGreaterThan(first.count, 1, "\(template.id) has several parts") }
            }
        }
    }

    // MARK: PDF signature and markup

    private func signature() -> UIImage {
        UIGraphicsImageRenderer(size: CGSize(width: 300, height: 100)).image { context in
            UIColor.black.setStroke()
            let path = UIBezierPath()
            path.lineWidth = 12
            path.move(to: CGPoint(x: 10, y: 80))
            path.addCurve(to: CGPoint(x: 290, y: 20), controlPoint1: CGPoint(x: 100, y: -20), controlPoint2: CGPoint(x: 200, y: 140))
            path.stroke()
        }
    }

    private func darkPixels(_ pdf: Data, in rect: CGRect) throws -> Int {
        let page = try XCTUnwrap(PDFDocument(data: pdf)?.page(at: 0))
        let bounds = page.bounds(for: .mediaBox)
        let width = Int(bounds.width), height = Int(bounds.height)
        var pixels = [UInt8](repeating: 255, count: width * height * 4)
        let context = try XCTUnwrap(CGContext(data: &pixels, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                                              space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.setFillColor(UIColor.white.cgColor)
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        // Drawn without annotations: only page content counts.
        page.displaysAnnotations = false
        page.draw(with: .mediaBox, to: context)
        var count = 0
        for y in Int(rect.minY)..<Int(rect.maxY) {
            for x in Int(rect.minX)..<Int(rect.maxX) {
                let i = (y * width + x) * 4
                if pixels[i] < 100 && pixels[i + 1] < 100 && pixels[i + 2] < 100 { count += 1 }
            }
        }
        return count
    }

    func testSignatureIsWrittenIntoThePageAndOtherMarkupStays() throws {
        var pdf = try BlankPDF.make()
        pdf = try PDFEdit.addRectangle(pdf, page: 0, rect: CGRect(x: 50, y: 50, width: 100, height: 60))
        let area = CGRect(x: 220, y: 380, width: 160, height: 80)
        XCTAssertEqual(try darkPixels(pdf, in: area), 0)

        let signed = try PDFEdit.placeSignature(pdf, page: 0, at: CGPoint(x: 300, y: 420), image: signature())
        let page = try XCTUnwrap(PDFDocument(data: signed)?.page(at: 0))
        XCTAssertEqual(page.annotations.count, 1, "the signature is no annotation; the rectangle stays one")
        XCTAssertEqual(page.annotations.first?.type, PDFAnnotationSubtype.square.rawValue.replacingOccurrences(of: "/", with: ""))
        XCTAssertGreaterThan(try darkPixels(signed, in: area), 200, "the signature is page content")
    }

    func testMarkupToolsAddAndRemoveAnnotations() throws {
        var pdf = try BlankPDF.make()
        pdf = try PDFEdit.addInk(pdf, page: 0, points: [CGPoint(x: 100, y: 100), CGPoint(x: 150, y: 140), CGPoint(x: 200, y: 110)])
        pdf = try PDFEdit.addText(pdf, page: 0, at: CGPoint(x: 100, y: 600), text: "Approved")
        let page = try XCTUnwrap(PDFDocument(data: pdf)?.page(at: 0))
        XCTAssertEqual(page.annotations.count, 2)
        XCTAssertTrue(page.annotations.contains { $0.contents == "Approved" })
        let removed = try XCTUnwrap(try PDFEdit.removeAnnotation(pdf, page: 0, at: CGPoint(x: 150, y: 130)))
        XCTAssertEqual(PDFDocument(data: removed)?.page(at: 0)?.annotations.count, 1)
        XCTAssertNil(try PDFEdit.removeAnnotation(removed, page: 0, at: CGPoint(x: 500, y: 50)))
    }

    // MARK: Scans

    private func pageImage(_ text: String) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: CGSize(width: 1240, height: 1754), format: format).image { _ in
            UIColor.white.setFill()
            UIRectFill(CGRect(x: 0, y: 0, width: 1240, height: 1754))
            (text as NSString).draw(at: CGPoint(x: 120, y: 200), withAttributes: [.font: UIFont.systemFont(ofSize: 64), .foregroundColor: UIColor.black])
        }
    }

    func testScannedPagesCarryRecognisedTextAndPileUp() throws {
        let scan = try ScanPDF.make(images: [pageImage("Invoice 4711")])
        let document = try XCTUnwrap(PDFDocument(data: scan))
        XCTAssertEqual(document.pageCount, 1)
        XCTAssertTrue(document.string?.contains("4711") ?? false, "the page's text is searchable: \(document.string ?? "")")

        let more = try ScanPDF.make(images: [pageImage("Second page"), pageImage("Third page")], recognise: false)
        let joined = try XCTUnwrap(PDFDocument(data: try ScanPDF.append(more, to: scan)))
        XCTAssertEqual(joined.pageCount, 3, "new pages go after the earlier ones")
        XCTAssertTrue(joined.page(at: 0)?.string?.contains("4711") ?? false)
    }

    // MARK: Formats

    func testJPEGImagesAreSavedInPlace() {
        XCTAssertEqual(SaveAs.imageFormat("JPG"), "jpeg")
        XCTAssertEqual(SaveAs.imageFormat("tif"), "tiff")
        XCTAssertTrue(saveFormats(kind: .image).contains(SaveAs.imageFormat("jpg")))
    }

    // MARK: Engine edit session, cell formats, sheets, slides, New

    private func fixture(_ name: String) throws -> Data {
        let url = try XCTUnwrap(Bundle(for: Self.self).url(forResource: name, withExtension: nil, subdirectory: "fixtures"), name)
        return try Data(contentsOf: url)
    }

    func testWordTypingKeepsFormattingAndBoldIsSaved() throws {
        let docx = try fixture("sample.docx")
        let session = try documentSessionOpen(bytes: docx, ext: "docx")
        let blocks = DocBlock.parse(try session.snapshot(optionsJson: ""))
        let first = try XCTUnwrap(blocks.first { $0.kind == .paragraph && !$0.text.isEmpty })
        // Only the changed middle is replaced.
        let edited = first.text + " — updated"
        let command = try XCTUnwrap(DocCommand.replace(first.id, old: first.text, new: edited))
        XCTAssertTrue(command.contains("\"offset\":\(first.text.unicodeScalars.count)"), command)
        XCTAssertNil(DocCommand.replace(first.id, old: "same", new: "same"))
        _ = try session.apply(commandJson: command)
        _ = try session.apply(commandJson: DocCommand.json(["command": "apply_text_style", "ids": [first.id], "bold": true]))
        _ = try session.apply(commandJson: DocCommand.json(["command": "set_paragraph_style", "ids": [first.id], "style": "heading2"]))
        let saved = try session.save(ext: "docx", dropPackageParts: false)

        let reopened = DocBlock.parse(try documentSessionOpen(bytes: saved, ext: "docx").snapshot(optionsJson: ""))
        let paragraph = try XCTUnwrap(reopened.first { $0.id == first.id } ?? reopened.first { $0.text == edited })
        XCTAssertEqual(paragraph.text, edited)
        XCTAssertTrue(paragraph.runs.allSatisfy(\.bold), "bold is in the saved file")
        XCTAssertEqual(paragraph.style, "heading2")
    }

    func testCellFormatShowsInTheGridLooksAndSheetsAreManaged() async throws {
        let folder = try temporaryFolder()
        let model = model(folder)
        await model.create(.spreadsheets)
        let file = try XCTUnwrap(model.files.first)
        var format = try spreadsheetCellFormat(bytes: file.bytes, ext: "xlsx", sheet: 0, address: "B2")
        format.bold = true
        format.fill = "#FFF2CC"
        format.borderBottom = true
        format.align = "center"
        format.numberFormat = "0"
        format.decimals = 2
        format.thousands = true
        let bytes = try spreadsheetSetFormat(bytes: try write(file.bytes, "B2", "1234.5"), ext: "xlsx", sheet: 0, range: "B2", format: format)
        try await model.replace(file, with: bytes)
        let looks = SheetLooks.load(bytes: bytes, ext: "xlsx", sheet: 0, rows: 10, columns: 10)
        let look = try XCTUnwrap(looks[CellKey(row: 1, column: 1)])
        XCTAssertTrue(look.bold)
        XCTAssertNotNil(look.background)
        XCTAssertEqual(look.borders & 4, 4)
        XCTAssertEqual(look.align, "center")
        let read = try spreadsheetCellFormat(bytes: bytes, ext: "xlsx", sheet: 0, address: "B2")
        XCTAssertEqual(read.decimals, 2)
        XCTAssertTrue(read.thousands)
        XCTAssertEqual(NumberKind.of(read.numberFormat), .number)
        let shown = try spreadsheetOpen(bytes: bytes, kind: "xlsx", maxRows: 10, maxCols: 10).sheets[0].cells
            .first { $0.row == 1 && $0.col == 1 }?.text
        XCTAssertEqual(shown, "1,234.50", "the grid shows the formatted value")

        let commands = SheetCommands(model: model, file: try XCTUnwrap(model.files.first))
        let added = await commands.add(count: 1)
        XCTAssertTrue(added)
        let afterAdd = try XCTUnwrap(model.files.first)
        var names = try spreadsheetOpen(bytes: afterAdd.bytes, kind: "xlsx", maxRows: 1, maxCols: 1).sheets.map(\.name)
        XCTAssertEqual(names.count, 2)
        let renamed = await SheetCommands(model: model, file: afterAdd).rename(1, to: "Totals")
        XCTAssertTrue(renamed)
        names = try spreadsheetOpen(bytes: try XCTUnwrap(model.files.first).bytes, kind: "xlsx", maxRows: 1, maxCols: 1).sheets.map(\.name)
        XCTAssertEqual(names.last, "Totals")
        let deleted = await SheetCommands(model: model, file: try XCTUnwrap(model.files.first)).delete(1)
        XCTAssertTrue(deleted)
        names = try spreadsheetOpen(bytes: try XCTUnwrap(model.files.first).bytes, kind: "xlsx", maxRows: 1, maxCols: 1).sheets.map(\.name)
        XCTAssertEqual(names.count, 1)
        // Each sheet command is one Undo step.
        model.history(try XCTUnwrap(model.files.first), undo: true)
        names = try spreadsheetOpen(bytes: try XCTUnwrap(model.files.first).bytes, kind: "xlsx", maxRows: 1, maxCols: 1).sheets.map(\.name)
        XCTAssertEqual(names, [names.first!, "Totals"])
    }

    func testSlidesAreDrawnByTheEngine() async throws {
        let deck = try fixture("sample.pptx")
        let image = await SlideRenderer.shared.image(SlideSource(bytes: deck, ext: "pptx"), index: 1, width: 320, scale: 2)
        let picture = try XCTUnwrap(image, "the second slide is drawn")
        XCTAssertEqual(picture.size.width * picture.scale, 640, accuracy: 2)
    }

    func testNewImageAndNewPDFAreCreatedInPlace() async throws {
        let folder = try temporaryFolder()
        let model = model(folder)
        await model.create(.images)
        let image = try XCTUnwrap(model.files.first)
        XCTAssertEqual(image.ext, "png")
        XCTAssertEqual(UIImage(data: image.bytes)?.size, CGSize(width: 1600, height: 1200))
        XCTAssertTrue(FileStore.savesInPlace(image))
        await model.create(.pdf)
        let pdf = try XCTUnwrap(model.files.last)
        XCTAssertEqual(PDFDocument(data: pdf.bytes)?.pageCount, 1)
        XCTAssertTrue(FileManager.default.fileExists(atPath: try XCTUnwrap(pdf.url).path))
    }

    func testFormulaPointModeInsertsCellsRowsColumnsAndCrossSheetReferences() async throws {
        let folder = try temporaryFolder()
        let model = model(folder)
        await model.create(.spreadsheets)
        let file = try XCTUnwrap(model.files.first)
        let controller = SheetController()
        await controller.load(file, model: model)
        XCTAssertFalse(controller.readOnly)

        // Seed numbers on Sheet 1 and on a Cyrillic second sheet "Лист 2".
        controller.run(["command": "set_cells", "sheet": 0, "range": "B1:B2", "values": [["10"], ["20"]]])
        controller.run(["command": "set_cells", "sheet": 0, "range": "A3:C3", "values": [["1", "2", "3"]]])
        controller.addSheet()
        controller.renameSheet(1, to: "Лист 2")
        controller.run(["command": "set_cells", "sheet": 1, "range": "C3", "values": [["40"]]])
        controller.show(0)
        controller.select(.cell(0, 0))

        // Pressing '=' enters Formula Point Mode immediately.
        controller.beginTyping("=")
        XCTAssertTrue(controller.editingInput)
        XCTAssertTrue(controller.canInsertReference)

        // Tapping B1 inserts B1, tapping B2 right after replaces it with B2.
        controller.select(.cell(0, 1))
        XCTAssertEqual(controller.input, "=B1")
        controller.select(.cell(1, 1))
        XCTAssertEqual(controller.input, "=B2")

        // Typing '+SUM(' re-arms Point Mode; tapping row header 3 ("нажать на строчки") inserts 3:3.
        let s1 = "=B2+SUM("
        controller.userEditedInput(s1, selection: NSRange(location: (s1 as NSString).length, length: 0))
        XCTAssertTrue(controller.canInsertReference)
        controller.select(CellRange(anchor: CellKey(row: 2, column: 0), focus: CellKey(row: 2, column: 14)), line: .rows)
        XCTAssertEqual(controller.input, "=B2+SUM(3:3")

        // Closing ') + ' and switching to "Лист 2" keeps formula editing alive and quotes the Cyrillic sheet name.
        let s2 = "=B2+SUM(3:3)+"
        controller.userEditedInput(s2, selection: NSRange(location: (s2 as NSString).length, length: 0))
        controller.show(1)
        XCTAssertEqual(controller.index, 1)
        XCTAssertTrue(controller.editingInput)
        controller.select(.cell(2, 2))
        XCTAssertEqual(controller.input, "=B2+SUM(3:3)+'Лист 2'!C3")

        // Reference highlighter recognizes cell, whole-row, and quoted cross-sheet references.
        let refs = Formula.references(controller.input)
        XCTAssertEqual(refs.count, 3)
        XCTAssertEqual(refs[2].sheet, "Лист 2")

        // Committing writes back to Sheet 1 A1 and evaluates 20 + (1+2+3) + 40 = 66.
        controller.commitInput(move: true)
        XCTAssertEqual(controller.index, 0)
        XCTAssertEqual(controller.sheet.cells[CellKey(row: 0, column: 0)], "66")
    }
}
