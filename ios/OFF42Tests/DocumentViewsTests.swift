import PDFKit
import XCTest
@testable import OFF42

/// DOC42's per-format views and Save As (spec of 2026-12-08: Pages | Continuous | Text, no Export).
final class DocumentViewsTests: XCTestCase {
    func testEachFormatOffersItsViews() {
        XCTAssertEqual(DocumentViewMode.views(ext: "docx"), [.pages, .continuous])
        XCTAssertEqual(DocumentViewMode.views(ext: "odt"), [.pages, .continuous])
        XCTAssertEqual(DocumentViewMode.views(ext: "rtf"), [.pages, .continuous])
        XCTAssertEqual(DocumentViewMode.views(ext: "md"), [.continuous, .text])
        XCTAssertEqual(DocumentViewMode.views(ext: "markdown"), [.continuous, .text])
        XCTAssertEqual(DocumentViewMode.views(ext: "html"), [.continuous, .text])
        XCTAssertEqual(DocumentViewMode.views(ext: "htm"), [.continuous, .text])
        XCTAssertEqual(DocumentViewMode.views(ext: "epub"), [.continuous])
        XCTAssertEqual(DocumentViewMode.views(ext: "txt"), [.text])
        XCTAssertEqual(DocumentViewMode.views(ext: "rs"), [.text])
    }

    func testViewsHaveLabelsShortcutsAndDefaults() {
        XCTAssertEqual(DocumentViewMode.allCases.map { tr($0.titleKey) }, ["Pages", "Continuous", "Text"])
        XCTAssertEqual(DocumentViewMode.allCases.map(\.identifier), ["view-pages", "view-continuous", "view-text"])
        XCTAssertEqual(DocumentViewMode.allCases.map(\.shortcut), ["1", "2", "3"])
        XCTAssertEqual(DocumentViewMode.initial(ext: "docx", remembered: nil), .pages)
        XCTAssertEqual(DocumentViewMode.initial(ext: "md", remembered: nil), .continuous)
        XCTAssertEqual(DocumentViewMode.initial(ext: "md", remembered: "text"), .text)
        XCTAssertEqual(DocumentViewMode.initial(ext: "html", remembered: "pages"), .continuous)
        XCTAssertEqual(DocumentViewMode.preferenceKey(ext: "odt"), "view-paged")
        XCTAssertEqual(DocumentViewMode.preferenceKey(ext: "htm"), "view-markup")
        XCTAssertNil(DocumentViewMode.preferenceKey(ext: "py"))
    }

    func testPagesAndContinuousLayOutTheEngineHtml() {
        let html = "<html><head></head><body><p>Hi</p></body></html>"
        XCTAssertTrue(DocumentPage.html(html, mode: .pages).contains("data-off42-view=\"pages\""))
        XCTAssertTrue(DocumentPage.html(html, mode: .pages).contains("max-width:794px"))
        XCTAssertTrue(DocumentPage.html(html, mode: .continuous).contains("max-width:none"))
        XCTAssertTrue(DocumentPage.html(html, mode: .continuous).contains("default-src 'none'"))
    }

    func testSaveAsOffersEveryWrittenFormatWithTheCurrentOneFirst() {
        let writable = saveFormats(kind: .document)
        XCTAssertEqual(writable, ["docx", "odt", "rtf", "md", "html", "txt", "epub"])
        // PDF (the engine's paginated layout) is offered last for every document kind.
        XCTAssertEqual(SaveAs.formats(ext: "docx", writable: writable), writable + ["pdf"])
        XCTAssertEqual(SaveAs.formats(ext: "md", writable: writable), ["md", "docx", "odt", "rtf", "html", "txt", "epub", "pdf"])
        XCTAssertEqual(SaveAs.formats(ext: "markdown", writable: writable), ["markdown", "docx", "odt", "rtf", "html", "txt", "epub", "pdf"])
        XCTAssertEqual(SaveAs.formats(ext: "py", writable: writable), ["py", "docx", "odt", "rtf", "md", "html", "txt", "epub", "pdf"])
        // EPUB saves as EPUB first; a Word 97 file cannot be written, so .docx comes first.
        XCTAssertEqual(SaveAs.formats(ext: "epub", writable: writable), ["epub", "docx", "odt", "rtf", "md", "html", "txt", "pdf"])
        XCTAssertEqual(SaveAs.formats(ext: "doc", writable: writable), ["docx", "odt", "rtf", "md", "html", "txt", "epub", "pdf"])
        XCTAssertEqual(SaveAs.formatLabel("epub"), "EPUB (.epub)")
        for ext in ["odt", "rtf", "html", "htm", "txt", "rs"] {
            XCTAssertEqual(SaveAs.formats(ext: ext, writable: writable).last, "pdf", ext)
        }
        XCTAssertEqual(SaveAs.formatLabel("pdf"), "PDF (.pdf)")
        XCTAssertEqual(SaveAs.formatLabel("txt"), "Plain text (.txt)")
        XCTAssertEqual(SaveAs.formatLabel("docx"), "Word (.docx)")
    }

    func testLossLineOnlyWhenTheTargetHoldsLess() {
        XCTAssertEqual(SaveAs.lossKey(from: "docx", to: "md"), "save_loss_markdown")
        XCTAssertEqual(SaveAs.lossKey(from: "html", to: "md"), "save_loss_markdown")
        XCTAssertNil(SaveAs.lossKey(from: "md", to: "md"))
        XCTAssertEqual(SaveAs.lossKey(from: "md", to: "txt"), "save_loss_text")
        XCTAssertNil(SaveAs.lossKey(from: "txt", to: "docx"))
        XCTAssertNil(SaveAs.lossKey(from: "py", to: "txt"))
        XCTAssertEqual(SaveAs.lossKey(from: "rtf", to: "html"), "save_loss_html")
        XCTAssertNil(SaveAs.lossKey(from: "md", to: "html"))
        XCTAssertEqual(SaveAs.lossKey(from: "md", to: "pdf"), "save_loss_pdf")
        // Word 97: "Word 97 files are saved as .docx" with .docx chosen; other targets as for Word.
        XCTAssertEqual(SaveAs.lossKey(from: "doc", to: "docx"), "save_loss_word97")
        XCTAssertEqual(SaveAs.lossKey(from: "doc", to: "md"), "save_loss_markdown")
        XCTAssertEqual(SaveAs.lossKey(from: "doc", to: "pdf"), "save_loss_pdf")
        XCTAssertNil(SaveAs.lossKey(from: "epub", to: "epub"))
        XCTAssertNil(SaveAs.lossKey(from: "docx", to: "epub"))
        XCTAssertFalse(SaveAs.savesInOwnFormat("doc"))
        XCTAssertTrue(SaveAs.savesInOwnFormat("epub") && SaveAs.savesInOwnFormat("md"))
        XCTAssertEqual(tr("save_loss_word97"), "Word 97 files are saved as .docx.")
        XCTAssertEqual(tr("save_loss_text"), "Plain text keeps only the text; all formatting is dropped.")
        XCTAssertEqual(tr("save_loss_pdf", "a.md"), "PDF can't be edited. a.md stays open; the PDF is saved alongside.")
    }

    func testSaveAsInAnotherEditableFormatReopensButPdfStays() {
        XCTAssertTrue(SaveAs.reopens(from: "md", to: "docx"))
        XCTAssertTrue(SaveAs.reopens(from: "docx", to: "md"))
        XCTAssertFalse(SaveAs.reopens(from: "md", to: "md"))
        XCTAssertFalse(SaveAs.reopens(from: "markdown", to: "md"))
        XCTAssertFalse(SaveAs.reopens(from: "docx", to: "pdf"))
        XCTAssertTrue(SaveAs.reopens(from: "doc", to: "docx"))
        XCTAssertFalse(SaveAs.reopens(from: "docx", to: "epub"))
    }

    /// A Markdown text long enough for several pages, with a marker on its last line.
    static func longMarkdown(_ marker: String) -> String {
        "# Long report\n\n" + (1...90).map { "Paragraph \($0): the quick brown fox jumps over the lazy dog, again and again.\n\n" }
            .joined() + marker + "\n"
    }

    func testPdfIsTheEnginesPaginatedLayoutForEveryDocumentKind() throws {
        let markdown = Data(Self.longMarkdown("Closing words").utf8)
        var sources: [String: Data] = ["md": markdown, "txt": markdown]
        for to in ["html", "docx", "odt", "rtf"] {
            sources[to] = try documentConvert(bytes: markdown, from: "md", to: to, dropPackageParts: false)
        }
        for (from, bytes) in sources {
            let pdf = try documentPdf(bytes: bytes, from: from, title: "Long report")
            let document = try XCTUnwrap(PDFDocument(data: pdf), from)
            XCTAssertGreaterThan(document.pageCount, 1, from)
            XCTAssertEqual(Int(try pdfInfo(bytes: pdf).pages), document.pageCount, from)
            XCTAssertTrue((document.string ?? "").contains("Closing words"), from)
        }
    }

    /// Save As PDF writes the current (edited) text as a copy; the open file stays the original, still unsaved.
    @MainActor
    func testSaveAsPdfWritesTheEditedTextAndStaysOnTheOriginal() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let model = AppModel(environment: ["OFF42_UITEST_EXPORT_DIR": folder.path])

        let opened = await model.openBytes(name: "notes.txt", type: nil, bytes: Data("First line\nSecond line\n".utf8))
        let file = try XCTUnwrap(opened)
        guard case let .text(session)? = file.content else { return XCTFail("notes.txt is not in the text editor") }
        session.text = "First line\nEdited before PDF\n"
        await model.saveAs(file, to: "pdf")
        let pdf = try XCTUnwrap(PDFDocument(data: try Data(contentsOf: folder.appendingPathComponent("notes.pdf"))))
        XCTAssertTrue((pdf.string ?? "").contains("Edited before PDF"), pdf.string ?? "")
        let current = try XCTUnwrap(model.files.first { $0.id == file.id })
        XCTAssertEqual(current.name, "notes.txt", "PDF is saved alongside; the screen stays on the original")
        XCTAssertEqual(model.files.count, 1)
        model.requestClose(current)
        XCTAssertEqual(model.closing?.id, file.id, "the edit is still unsaved")
        model.closing = nil

        let docx = await model.openBytes(name: "report.docx", type: nil,
                                         bytes: try documentConvert(bytes: Data("# Quarterly\n\nBody".utf8), from: "md", to: "docx",
                                                                    dropPackageParts: false))
        let word = try XCTUnwrap(docx)
        await model.saveAs(word, to: "pdf")
        let fromWord = try XCTUnwrap(PDFDocument(data: try Data(contentsOf: folder.appendingPathComponent("report.pdf"))))
        XCTAssertTrue((fromWord.string ?? "").contains("Quarterly"))
        XCTAssertEqual(model.files.first { $0.id == word.id }?.name, "report.docx")
    }
}
