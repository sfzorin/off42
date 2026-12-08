import PDFKit
import UIKit
import XCTest

/// End-to-end tests on an iPhone and an iPad simulator (CI only): every fixture format opens in its viewer, files are
/// converted through the real Save as flow and the written bytes are checked with the engine, the generators draw
/// and save, and the open file survives rotation, dark mode and Arabic (right to left). App Store screenshots are
/// written to OFF42_SCREENSHOTS (TEST_RUNNER_OFF42_SCREENSHOTS for xcodebuild) and attached to the test results.
///
/// The system save dialog is the one part replaced: with OFF42_UITEST_EXPORT_DIR set the app writes what the user
/// would save into that folder (AppModel.output) instead of presenting fileExporter; `testSystemPickersAppear` checks
/// that the real open and save dialogs come up.
final class AppUITests: XCTestCase {
    private var app: XCUIApplication!
    private var exports: URL!

    private var isPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }
    private var device: String { isPad ? "ipad" : "iphone" }

    override func setUpWithError() throws {
        continueAfterFailure = false
        exports = FileManager.default.temporaryDirectory.appendingPathComponent("exports-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: exports, withIntermediateDirectories: true)
        // iPad screenshots are taken in landscape (2752 × 2064 on a 13-inch iPad), where all three columns show.
        XCUIDevice.shared.orientation = isPad ? .landscapeLeft : .portrait
    }

    override func tearDownWithError() throws {
        app?.terminate()
        try? FileManager.default.removeItem(at: exports)
    }

    // MARK: - Helpers

    private func fixture(_ name: String) -> URL {
        Bundle(for: Self.self).url(forResource: name, withExtension: nil, subdirectory: "fixtures")!
    }

    private func launch(open files: [String] = [], additionalFiles: [URL] = [], start: String? = nil, language: String = "en", locale: String = "en_US",
                        exportStub: Bool = true) {
        app = XCUIApplication()
        if exportStub { app.launchEnvironment["OFF42_UITEST_EXPORT_DIR"] = exports.path }
        let urls = files.map(fixture) + additionalFiles
        if !urls.isEmpty { app.launchEnvironment["OFF42_UITEST_OPEN"] = urls.map(\.path).joined(separator: "\n") }
        if let start { app.launchEnvironment["OFF42_UITEST_START"] = start }
        app.launchArguments += ["-AppleLanguages", "(\(language))", "-AppleLocale", locale]
        // Every run starts from the formats' default views (Pages for Word files, Continuous for Markdown/HTML).
        app.launchArguments += ["-view-paged", "pages", "-view-markup", "continuous"]
        app.launch()
        if let last = urls.last { waitForTitle(last.lastPathComponent) }
    }

    private func element(_ identifier: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: identifier).firstMatch
    }

    @discardableResult
    private func wait(_ identifier: String, timeout: TimeInterval = 30, file: StaticString = #filePath, line: UInt = #line) -> XCUIElement {
        let found = element(identifier)
        XCTAssertTrue(found.waitForExistence(timeout: timeout), "\(identifier) did not appear", file: file, line: line)
        return found
    }

    private func waitUntil(_ timeout: TimeInterval = 30, _ message: @autoclosure () -> String, _ condition: () -> Bool,
                           file: StaticString = #filePath, line: UInt = #line) {
        let end = Date().addingTimeInterval(timeout)
        while Date() < end {
            if condition() { return }
            RunLoop.current.run(until: Date().addingTimeInterval(0.25))
        }
        XCTFail(message(), file: file, line: line)
    }

    /// The open file's name in the navigation bar.
    private func waitForTitle(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
        let title = app.navigationBars.staticTexts[name]
        XCTAssertTrue(title.waitForExistence(timeout: 30), "\(name) is not the open file", file: file, line: line)
    }

    /// Goes back one level in the iPhone navigation stack.
    private func back() {
        // On iPad every column is shown; the first bar button there is the sidebar toggle, not Back.
        guard !isPad else { return }
        let button = app.navigationBars.buttons.element(boundBy: 0)
        if button.exists && button.isHittable { button.tap() }
    }

    /// Taps a row of the file or tool list, going back on iPhone when the list is not shown.
    private func tapRow(_ identifier: String) {
        let row = element(identifier)
        for _ in 0..<3 {
            if row.exists && row.isHittable { break }
            back()
            _ = row.waitForExistence(timeout: 3)
        }
        XCTAssertTrue(row.waitForExistence(timeout: 10), "\(identifier) not in the list")
        row.tap()
    }

    /// Shows a section's list: on iPhone back to the sections and into it, on iPad from the sidebar.
    private func showSection(_ section: String, file: StaticString = #filePath, line: UInt = #line) {
        let row = element("section-\(section)")
        for _ in 0..<4 {
            if row.exists && row.isHittable { break }
            back()
            _ = row.waitForExistence(timeout: 3)
        }
        XCTAssertTrue(row.exists && row.isHittable, "section \(section) not reachable", file: file, line: line)
        row.tap()
    }

    private func section(of name: String) -> String {
        switch (name as NSString).pathExtension {
        case "xlsx", "ods", "csv", "xls": return "spreadsheets"
        case "pptx", "odp": return "presentations"
        case "pdf": return "pdf"
        default: return "documents"
        }
    }

    private func select(file name: String) {
        let row = element("file-\(name)")
        if !(row.exists && row.isHittable) {
            back()
            if !row.waitForExistence(timeout: 3) || !row.isHittable { showSection(section(of: name)) }
        }
        XCTAssertTrue(row.waitForExistence(timeout: 10), "file-\(name) not in the list")
        row.tap()
        waitForTitle(name)
    }

    /// Scrolls until the element can be tapped (forms are lazy lists).
    /// Scrolls the form that holds `anchor` (an element visible now) until the element can be tapped. The drag is
    /// made at the anchor's column, so on iPad it scrolls the detail column, not the lists beside it.
    @discardableResult
    private func reveal(_ identifier: String, from anchor: String? = nil, file: StaticString = #filePath,
                        line: UInt = #line) -> XCUIElement {
        let target = element(identifier)
        let window = app.windows.firstMatch.frame
        var x = window.midX
        if let anchor {
            let frame = element(anchor).frame
            if !frame.isEmpty { x = frame.midX }
        }
        let origin = app.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0))
        for _ in 0..<12 {
            if target.exists && target.isHittable { break }
            let start = origin.withOffset(CGVector(dx: x, dy: window.midY + window.height * 0.2))
            let end = origin.withOffset(CGVector(dx: x, dy: window.midY - window.height * 0.2))
            start.press(forDuration: 0.05, thenDragTo: end)
            RunLoop.current.run(until: Date().addingTimeInterval(0.4))
        }
        XCTAssertTrue(target.exists && target.isHittable, "\(identifier) cannot be reached", file: file, line: line)
        return target
    }

    private func dismissKeyboard() {
        let done = element("keyboard-done")
        if done.exists && done.isHittable { done.tap() }
    }

    private func replaceText(_ identifier: String, with text: String) {
        let field = wait(identifier)
        // The right edge of a multiline text view can hit the scroll bar. Focus its text and select the entire value.
        field.tap()
        if field.elementType == .textView {
            // A synthesized Command-A is not delivered to the text view while the simulator shows the on-screen
            // keyboard, so the new text would be inserted at the caret. Use the edit menu's Select All instead.
            field.press(forDuration: 1.0)
            let selectAll = app.menuItems["Select All"]
            XCTAssertTrue(selectAll.waitForExistence(timeout: 5), "\(identifier) shows no Select All menu item")
            selectAll.tap()
        } else {
            // Triple-tap the occupied line to select its text using the on-screen keyboard.
            field.tap(withNumberOfTaps: 3, numberOfTouches: 1)
        }
        field.typeText(text)
        waitUntil(10, "\(identifier) expected \(text), found \(String(describing: field.value))") {
            (field.value as? String) == text
        }
    }

    /// The screen as the user sees it: XCUIScreen returns the portrait buffer, so landscape shots are turned upright.
    private func upright(_ shot: XCUIScreenshot) -> UIImage {
        let image = shot.image
        guard let cg = image.cgImage, XCUIDevice.shared.orientation.isLandscape, cg.width < cg.height else { return image }
        let width = CGFloat(cg.width), height = CGFloat(cg.height)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let clockwise = XCUIDevice.shared.orientation == .landscapeRight
        return UIGraphicsImageRenderer(size: CGSize(width: height, height: width), format: format).image { context in
            let c = context.cgContext
            if clockwise {
                c.translateBy(x: height, y: 0)
                c.rotate(by: .pi / 2)
            } else {
                c.translateBy(x: 0, y: width)
                c.rotate(by: -.pi / 2)
            }
            UIImage(cgImage: cg).draw(in: CGRect(x: 0, y: 0, width: width, height: height))
        }
    }

    /// A menu item, by identifier when SwiftUI passes it to the menu, else by its label.
    private func menuItem(_ identifier: String, label: String) -> XCUIElement {
        let byID = app.buttons[identifier]
        if byID.waitForExistence(timeout: 3) { return byID }
        let byLabel = app.buttons[label]
        XCTAssertTrue(byLabel.waitForExistence(timeout: 5), "menu item \(label) missing")
        return byLabel
    }

    private func saveAs(_ format: String) {
        wait("save-menu").tap()
        // DOC42: Save As… opens a format list, then Save. Other editors list their formats in the menu.
        let saveAs = app.buttons["save-as"].waitForExistence(timeout: 2) ? app.buttons["save-as"] : app.buttons["Save As…"]
        if saveAs.waitForExistence(timeout: 1) {
            saveAs.tap()
            let row = app.buttons["save-\(format)"]
            XCTAssertTrue(row.waitForExistence(timeout: 10), "save-\(format) not offered")
            row.tap()
            wait("save-confirm").tap()
            return
        }
        menuItem("save-\(format)", label: format.uppercased()).tap()
    }

    /// Waits for the app to write a file into the export folder and returns its bytes.
    private func written(_ name: String, file: StaticString = #filePath, line: UInt = #line) -> Data {
        let url = exports.appendingPathComponent(name)
        waitUntil(30, "\(name) was not written", { FileManager.default.fileExists(atPath: url.path) }, file: file, line: line)
        RunLoop.current.run(until: Date().addingTimeInterval(0.3))
        return (try? Data(contentsOf: url)) ?? Data()
    }

    private func written(prefix: String, ext: String) -> (String, Data) {
        var found: URL?
        waitUntil(30, "no \(prefix)*.\(ext) written") {
            found = (try? FileManager.default.contentsOfDirectory(at: exports, includingPropertiesForKeys: nil))?
                .first { $0.lastPathComponent.hasPrefix(prefix) && $0.pathExtension == ext }
            return found != nil
        }
        RunLoop.current.run(until: Date().addingTimeInterval(0.3))
        return (found?.lastPathComponent ?? "", (try? Data(contentsOf: found!)) ?? Data())
    }

    private func screenshot(_ name: String) {
        RunLoop.current.run(until: Date().addingTimeInterval(1))
        let image = upright(XCUIScreen.main.screenshot())
        let attachment = XCTAttachment(image: image)
        attachment.name = "\(device)-\(name)"
        attachment.lifetime = .keepAlways
        add(attachment)
        if let folder = ProcessInfo.processInfo.environment["OFF42_SCREENSHOTS"] {
            let url = URL(fileURLWithPath: folder, isDirectory: true)
            try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            try? image.pngData()?.write(to: url.appendingPathComponent("\(device)-\(name).png"))
        }
    }

    /// Independent store apps are installed by capture-store.sh. Only real screens which have finished
    /// loading are written. The combined editor continues to use its own test and screenshot path.
    func testStoreDOC42() throws { try captureStore("DOC42") }
    func testStoreXLS42() throws { try captureStore("XLS42") }
    func testStorePPT42() throws { try captureStore("PPT42") }
    func testStorePDF42() throws { try captureStore("PDF42") }
    func testStoreIMG42() throws { try captureStore("IMG42") }
    func testStoreSCN42() throws { try captureStore("SCN42") }
    func testStoreLBL42() throws { try captureStore("LBL42") }

    private func captureStore(_ product: String) throws {
        guard let path = ProcessInfo.processInfo.environment["OFF42_STORE_GALLERY"] else {
            throw XCTSkip("Independent editors are installed by capture-store.sh")
        }
        let output = URL(fileURLWithPath: path, isDirectory: true)
        let gallery = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "gallery", withExtension: nil))
        let examples = [
            ("DOC42", "Field notes.docx", "doc-stats"),
            ("XLS42", "Materials.xlsx", "cell-0-0"),
            ("PPT42", "Studio workshop.pptx", "slide-canvas"),
            ("PDF42", "Field guide.pdf", "pdf-view"),
            ("IMG42", "Studio materials.webp", "image-preview"),
            ("SCN42", "", "scan-import-images"),
            ("LBL42", "", "code-preview")
        ]
        for (name, example, ready) in examples where name == product {
            app = XCUIApplication(bundleIdentifier: "cc.off42." + name.lowercased())
            app.launchArguments = ["-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
            if !example.isEmpty { app.launchEnvironment["OFF42_UITEST_OPEN"] = gallery.appendingPathComponent(example).path }
            if name == "LBL42" { app.launchEnvironment["OFF42_UITEST_START"] = "labels/codes" }
            app.launch()
            let screen = element(ready)
            XCTAssertTrue(screen.waitForExistence(timeout: 40), "\(name) could not open its sample: \(app.debugDescription)")
            if name == "DOC42" {
                let pages = element("doc-pages").textViews.firstMatch
                waitUntil(45, "The document body has not rendered") {
                    (pages.value as? String ?? "").contains("Lay out the paper samples")
                }
            } else if name == "PPT42" {
                XCTAssertTrue(app.images["Picture"].firstMatch.waitForExistence(timeout: 20))
            }
            func capture(_ number: String) throws {
                // Allow navigation, page drawing and the native keyboard transition to settle.
                RunLoop.current.run(until: Date().addingTimeInterval(1))
                let folder = output.appendingPathComponent(name).appendingPathComponent(device)
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                let screenshot = upright(XCUIScreen.main.screenshot())
                let format = UIGraphicsImageRendererFormat()
                format.scale = screenshot.scale
                format.opaque = true
                let image = UIGraphicsImageRenderer(size: screenshot.size, format: format).image { _ in
                    screenshot.draw(at: .zero)
                }
                try XCTUnwrap(image.pngData()).write(to: folder.appendingPathComponent(number + ".png"))
            }
            try capture("01")
            switch name {
            case "DOC42":
                wait("edit-file").tap()
                replaceText("editor_body", with: "Studio field notes — December workshop")
                XCTAssertTrue(wait("apply-edit").isEnabled)
            case "XLS42": wait("cell-1-3").tap(); wait("editor_formula")
            case "PPT42":
                wait("slide-1").tap()
                XCTAssertTrue(app.staticTexts["Recycled fiber"].firstMatch.waitForExistence(timeout: 15))
            case "PDF42": wait("pdf-info-button").tap(); wait("pdf-info-pages")
            case "IMG42":
                let rotate = app.buttons["Rotate clockwise"].firstMatch
                XCTAssertTrue(rotate.waitForExistence(timeout: 15))
                rotate.tap()
                waitForTitle("Studio materials.png")
            case "SCN42":
                app.terminate()
                app.launchEnvironment["OFF42_UITEST_SCAN_IMAGES"] = ["scan-1.png", "scan-2.png"]
                    .map { gallery.appendingPathComponent($0).path }.joined(separator: "\n")
                app.launch()
                wait("pdf-view")
                XCTAssertTrue(wait("pdf-page-label").label.contains("2"))
            default:
                app.terminate()
                app.launchEnvironment["OFF42_UITEST_START"] = "labels/labelSheet"
                app.launch()
                reveal("make-sheet", from: "stock-picker").tap()
                wait("sheet-status")
                reveal("sheet-preview", from: "make-sheet")
            }
            try capture("02")
            app.terminate()
        }
    }

    private let png = Data([0x89, 0x50, 0x4E, 0x47])

    // MARK: - Tests

    func testDocumentsOpenInEveryFormat() {
        let names = ["sample.md", "sample.odt", "sample.rtf", "sample.html", "sample.txt", "sample.docx"]
        launch(open: names)
        for name in names {
            select(file: name)
            switch (name as NSString).pathExtension {
            case "md", "html":
                // Markdown and HTML open as their own text: the formatted view, editable in place.
                let view = app.textViews["markup-formatted"]
                XCTAssertTrue(view.waitForExistence(timeout: 20), name)
                waitUntil(20, "\(name): Quarterly not shown") { textValue(view).contains("Quarterly notes") }
                wait("view-continuous")
                wait("doc-stats")
            case "txt":
                let editor = app.textViews["code-editor"]
                XCTAssertTrue(editor.waitForExistence(timeout: 20), name)
                waitUntil(20, "text not shown") { textValue(editor).contains("Plain text notes") }
                XCTAssertTrue(wait("code-facts").label.contains("UTF-8"))
            default:
                // Word-like files open in Pages: the engine's laid-out pages in PDFKit, whose page text is readable.
                wait("doc-stats")
                let pages = wait("doc-pages")
                XCTAssertTrue(element("view-pages").isSelected, name)
                waitUntil(20, "\(name): Quarterly not shown") { textValue(pages.textViews.firstMatch).contains("Quarterly") }
            }
        }
        XCTAssertTrue((element("doc-stats").label).contains("words"))
        screenshot("1-document")
    }

    private func textValue(_ element: XCUIElement) -> String { element.value as? String ?? "" }

    /// A Markdown file: typing in the formatted view, the Markup view showing the edit, Bold through the formatting
    /// bar, Undo back to the original bytes, then saving the source byte-exact and with the edit.
    func testMarkdownFormattedAndMarkupViews() throws {
        launch(open: ["sample.md"])
        let formatted = app.textViews["markup-formatted"]
        XCTAssertTrue(formatted.waitForExistence(timeout: 20))
        waitUntil(20, "formatted text missing") { textValue(formatted).contains("Quarterly notes") }
        XCTAssertFalse(element("edit-file").exists, "Markdown is edited in place, not in the paragraph sheet")

        // Unedited: Save as MD writes the file's own bytes.
        saveAs("md")
        XCTAssertEqual(written("sample.md"), try Data(contentsOf: fixture("sample.md")))
        try FileManager.default.removeItem(at: exports.appendingPathComponent("sample.md"))

        formatted.tap()
        formatted.typeText("Zebra ")
        waitUntil(10, "typed text not shown") { textValue(formatted).contains("Zebra ") }
        wait("view-text").tap()
        let source = app.textViews["markup-source"]
        XCTAssertTrue(source.waitForExistence(timeout: 10))
        XCTAssertTrue(textValue(source).contains("Zebra "), "the markup shows the edit")
        XCTAssertTrue(wait("code-facts").label.contains("Markdown"))
        wait("view-continuous").tap()
        XCTAssertTrue(formatted.waitForExistence(timeout: 10))

        // One Undo step removes the whole typing run.
        wait("markup-undo").tap()
        waitUntil(10, "Undo did not remove the typing") { !textValue(formatted).contains("Zebra") }
        wait("markup-redo").tap()
        waitUntil(10, "Redo did not restore the typing") { textValue(formatted).contains("Zebra ") }

        // Bold on a selected word writes ** in the markup.
        formatted.doubleTap()
        wait("markup-strong").tap()
        wait("view-text").tap()
        waitUntil(10, "Bold did not reach the markup") { textValue(app.textViews["markup-source"]).contains("**") }
        wait("view-continuous").tap()

        saveAs("md")
        let saved = String(decoding: written("sample.md"), as: UTF8.self)
        // Double-tap selects the word under the caret, so the typed word may itself be the bold one ("**Zebra** ").
        XCTAssertTrue(saved.hasPrefix("# ") && saved.contains("Zebra"), saved)
        XCTAssertTrue(saved.contains("**"), saved)
        saveAs("docx")
        XCTAssertTrue(((try? documentHtml(bytes: written("sample.docx"), from: "docx")) ?? "").contains("Zebra"))
        screenshot("markdown-formatted")
    }

    /// An HTML file: Underline is offered (HTML only) and Insert Link writes an anchor.
    func testHTMLFormattingBarAndLink() throws {
        launch(open: ["sample.html"])
        let formatted = app.textViews["markup-formatted"]
        XCTAssertTrue(formatted.waitForExistence(timeout: 20))
        wait("markup-underline")
        formatted.doubleTap()
        wait("markup-link").tap()
        let address = app.alerts.textFields.matching(NSPredicate(format: "placeholderValue == %@", "https://")).firstMatch
        XCTAssertTrue(address.waitForExistence(timeout: 10), app.debugDescription) // alert fields carry no identifier
        address.tap()
        address.typeText("https://off42.cc/test")
        app.alerts.buttons["link-apply"].firstMatch.tap()
        wait("view-text").tap()
        waitUntil(10, "the link is not in the HTML") { textValue(app.textViews["markup-source"]).contains("href=\"https://off42.cc/test\"") }
        saveAs("html")
        XCTAssertTrue(String(decoding: written("sample.html"), as: UTF8.self).contains("https://off42.cc/test"))
    }

    /// A source file in the text editor: language, encoding and line ending in the status line, Go to Line,
    /// Toggle Comment from the menu, Undo, and saving in the file's own line ending.
    func testSourceFileInTheTextEditor() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("src-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let url = folder.appendingPathComponent("tool.py")
        try Data("def f():\r\n    return 1\r\n".utf8).write(to: url)
        launch(additionalFiles: [url])
        let editor = app.textViews["code-editor"]
        XCTAssertTrue(editor.waitForExistence(timeout: 20))
        let facts = wait("code-facts").label
        XCTAssertTrue(facts.contains("Python") && facts.contains("UTF-8") && facts.contains("CRLF"), facts)
        XCTAssertFalse(element("edit-file").exists)

        editor.tap()
        wait("code-menu").tap()
        menuItem("menu-go-to-line", label: "Go to Line…").tap()
        let field = app.alerts.textFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.typeText("2")
        app.alerts.buttons["Go"].firstMatch.tap()
        waitUntil(10, "Go to Line did not move the caret") { self.element("code-status").label.hasPrefix("Line 2, Column 1") }

        wait("code-menu").tap()
        menuItem("menu-toggle-comment", label: "Toggle Comment").tap()
        waitUntil(10, "line 2 not commented") { textValue(editor).contains("# return 1") || textValue(editor).contains("#     return 1") }
        wait("text-undo").tap()
        waitUntil(10, "Undo did not remove the comment") { !textValue(editor).contains("#") }
        wait("text-redo").tap()
        waitUntil(10, "Redo did not restore the comment") { textValue(editor).contains("#") }

        saveAs("py")
        let saved = String(decoding: written("tool.py"), as: UTF8.self)
        XCTAssertTrue(saved.contains("#") && saved.contains("\r\n") && !saved.replacingOccurrences(of: "\r\n", with: "").contains("\n"), saved)
        screenshot("source-editor")
    }

    func testSpreadsheetsShowTheirCells() {
        let names = ["sample.ods", "sample.csv", "sample.xls", "sample.xlsx"]
        launch(open: names)
        for name in names {
            select(file: name)
            let cell = wait("cell-0-0")
            waitUntil(20, "\(name): A1 is not Item") { (cell.value as? String) == "Item" }
            XCTAssertEqual(element("sheet-note").exists, name == "sample.xls", name)
            XCTAssertTrue(element("sheet-tab-0").exists, name)
        }
        // The formula total of the CSV fixture is calculated by the engine.
        screenshot("2-spreadsheet")
    }

    func testFillAnEmptyCellInANewWorkbook() throws {
        launch()
        showSection("spreadsheets")
        tapRow("new-file")
        wait("editor_formula")
        app.buttons["Cancel"].tap()
        let cell = wait("cell-1-1")
        XCTAssertEqual(cell.label, "B2")
        XCTAssertEqual(cell.value as? String, "Empty")
        XCTAssertGreaterThanOrEqual(cell.frame.height, 44)
        XCTAssertGreaterThanOrEqual(wait("sheet-tab-0").frame.height, 44)
        cell.tap()
        replaceText("editor_formula", with: "42")
        wait("apply-edit").tap()
        XCTAssertEqual(wait("cell-1-1").value as? String, "42")
        saveAs("xlsx")
        let (_, bytes) = written(prefix: "", ext: "xlsx")
        XCTAssertEqual(try officeRead(bytes: bytes, ext: "xlsx", index: 0, address: "B2").text, "42")
        let workbook = XCTAttachment(data: bytes, uniformTypeIdentifier: "org.openxmlformats.spreadsheetml.sheet")
        workbook.name = "\(device)-B2.xlsx"
        workbook.lifetime = .keepAlways
        add(workbook)
    }

    func testNewPresentationEditsAndSaves() throws {
        launch()
        showSection("presentations")
        tapRow("new-file")
        let title = wait("editor_title")
        title.tap()
        title.typeText("Quarterly results")
        let notes = wait("slides_notes_title")
        notes.tap()
        notes.typeText("Discuss totals")
        wait("apply-edit").tap()
        saveAs("pptx")
        let (_, bytes) = written(prefix: "", ext: "pptx")
        let field = try officeRead(bytes: bytes, ext: "pptx", index: 0, address: "")
        XCTAssertEqual(field.title, "Quarterly results")
        XCTAssertEqual(field.notes, "Discuss totals")
    }

    func testEditsTheSelectedSlideAndSheet() throws {
        launch(open: ["sample.pptx", "two-sheets.xlsx"])
        select(file: "two-sheets.xlsx")
        wait("sheet-tab-1").tap()
        wait("edit-file").tap()
        XCTAssertEqual(wait("editor_formula").value as? String, "Second value")
        replaceText("editor_formula", with: "Updated second sheet")
        wait("apply-edit").tap()
        saveAs("xlsx")
        let workbook = written("two-sheets.xlsx")
        XCTAssertEqual(try officeRead(bytes: workbook, ext: "xlsx", index: 0, address: "A1").text, "Item")
        XCTAssertEqual(try officeRead(bytes: workbook, ext: "xlsx", index: 1, address: "A1").text, "Updated second sheet")

        showSection("presentations")
        select(file: "sample.pptx")
        wait("slide-1").tap()
        wait("edit-file").tap()
        XCTAssertEqual(wait("editor_title").value as? String, "Next steps")
        replaceText("editor_title", with: "Follow-up")
        wait("apply-edit").tap()
        saveAs("pptx")
        let deck = written("sample.pptx")
        XCTAssertEqual(try officeRead(bytes: deck, ext: "pptx", index: 0, address: "").title, "Quarterly review")
        XCTAssertEqual(try officeRead(bytes: deck, ext: "pptx", index: 1, address: "").title, "Follow-up")
    }

    func testBookmarkedDocumentOpensAndSaves() throws {
        launch(open: ["bookmarked.docx"])
        wait("doc-pages")
        wait("edit-file").tap()
        XCTAssertEqual(wait("editor_body").value as? String, "Quarterly notes")
        replaceText("editor_body", with: "Quarterly notes updated")
        wait("apply-edit").tap()
        saveAs("docx")
        let bytes = written("bookmarked.docx")
        let preview = try documentPreview(bytes: bytes, from: "docx")
        XCTAssertEqual(preview.info.paragraphs, 6)
        XCTAssertTrue(preview.html.contains("updated"))
        XCTAssertEqual(try officeRead(bytes: bytes, ext: "docx", index: 0, address: "").text, "Quarterly notes updated")
    }

    func testPresentationsShowTheirSlides() {
        launch(open: ["sample.odp", "sample.pptx"])
        for name in ["sample.odp", "sample.pptx"] {
            select(file: name)
            wait("slide-0")
            wait("slide-canvas")
        }
        let second = element("slide-1")
        if second.exists {
            second.tap()
            waitUntil(10, "slide 2 is not selected") { element("slide-1").isSelected }
            element("slide-0").tap()
        }
        screenshot("3-presentation")
    }

    func testSlideStripAdaptsToTheEditorAndKeepsSelection() {
        launch(open: ["sample.pptx"])
        let first = wait("slide-0")
        let second = wait("slide-1")
        second.tap()
        waitUntil(10, "slide 2 was not selected") { second.isSelected }
        let firstOrientation: UIDeviceOrientation = isPad ? .landscapeLeft : .portrait
        for orientation: UIDeviceOrientation in [firstOrientation, isPad ? .portrait : .landscapeLeft, firstOrientation] {
            XCUIDevice.shared.orientation = orientation
            waitForTitle("sample.pptx")
            let window = app.windows.firstMatch
            waitUntil(10, "window did not rotate") { (window.frame.width > window.frame.height) == orientation.isLandscape }
            XCTAssertTrue(second.isSelected)
            if !isPad && orientation.isPortrait {
                waitUntil(10, "portrait thumbnails did not run across the editor") { second.frame.minX > first.frame.maxX }
            } else if orientation.isLandscape {
                waitUntil(10, "landscape thumbnails did not run down the editor") { second.frame.minY > first.frame.maxY }
                if !isPad {
                    let fileListRow = element("file-sample.pptx")
                    XCTAssertFalse(fileListRow.exists && fileListRow.isHittable)
                }
            }
        }
        wait("edit-file").tap()
        XCTAssertEqual(wait("editor_title").value as? String, "Next steps")
    }

    func testPdfPagesRenderWithTheEngineInfo() {
        launch(open: ["sample.pdf"])
        wait("pdf-view")
        let label = wait("pdf-page-label")
        XCTAssertEqual(label.label, "Page 1 of 1")
        screenshot("4-pdf")
        wait("pdf-info-button").tap()
        wait("pdf-info-pages")
        XCTAssertTrue(app.staticTexts["Pages"].exists)
        wait("done").tap()
        wait("pdf-page-actions").tap()
        menuItem("pdf-rotate", label: "Rotate clockwise").tap()
        waitUntil(20, "rotation did not finish") { self.element("pdf-page-actions").isEnabled }
        wait("pdf-page-actions").tap()
        menuItem("pdf-extract", label: "Save current page as PDF").tap()
        let extracted = PDFDocument(data: written("sample-1.pdf"))
        XCTAssertEqual(extracted?.pageCount, 1)
        XCTAssertEqual(extracted?.page(at: 0)?.rotation, 90)
    }

    func testRotateUndoRedoAndSaveAnImage() throws {
        let input = FileManager.default.temporaryDirectory.appendingPathComponent("colors-\(UUID()).png")
        defer { try? FileManager.default.removeItem(at: input) }
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let data = UIGraphicsImageRenderer(size: CGSize(width: 24, height: 12), format: format).pngData { context in
            UIColor.red.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 12, height: 12))
            UIColor.blue.setFill()
            context.fill(CGRect(x: 12, y: 0, width: 12, height: 12))
        }
        try data.write(to: input)
        launch(additionalFiles: [input])
        wait("Rotate clockwise").tap()
        wait("Undo").tap()
        saveAs("png")
        XCTAssertEqual(written(input.lastPathComponent), data)
        try FileManager.default.removeItem(at: exports.appendingPathComponent(input.lastPathComponent))
        wait("Redo").tap()
        saveAs("png")
        let rotated = written(input.lastPathComponent)
        XCTAssertEqual(UIImage(data: rotated)?.size, CGSize(width: 12, height: 24))
        XCTAssertEqual(rotated, try imageOutput(bytes: data, action: "rotate", format: "png"))
    }

    /// Pages | Continuous | Text per format, at the right end of the bottom status bar (spec 2026-12-08).
    func testViewButtonsFollowTheFormatAtTheRightOfTheStatusBar() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("views-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let rust = folder.appendingPathComponent("main.rs")
        try Data("fn main() {}\n".utf8).write(to: rust)
        launch(open: ["sample.docx", "sample.md", "sample.html", "sample.txt"], additionalFiles: [rust])
        func views() -> [String] {
            ["view-pages", "view-continuous", "view-text"].filter { element($0).exists }
        }

        select(file: "sample.docx")
        wait("view-switch")
        XCTAssertEqual(views(), ["view-pages", "view-continuous"])
        XCTAssertTrue(element("view-pages").isSelected)
        XCTAssertEqual(element("view-pages").label, "Pages")
        XCTAssertEqual(element("view-continuous").label, "Continuous")
        // The buttons sit at the right end of the status bar along the bottom of the document.
        let bar = element("doc-status-bar").frame, buttons = element("view-switch").frame
        XCTAssertTrue(bar.maxX - buttons.maxX < 24 && buttons.minY >= bar.minY - 1 && buttons.maxY <= bar.maxY + 1, "\(buttons) in \(bar)")
        XCTAssertGreaterThan(bar.midY, app.frame.height * 0.7, "the status bar is at the bottom")
        element("view-continuous").tap()
        waitUntil(10, "Continuous not selected") { self.element("view-continuous").isSelected }
        element("view-pages").tap()

        for name in ["sample.md", "sample.html"] {
            select(file: name)
            wait("view-switch")
            XCTAssertEqual(views(), ["view-continuous", "view-text"], name)
            XCTAssertEqual(element("view-text").label, "Text")
            XCTAssertTrue(element("view-continuous").isSelected, name)
        }
        element("view-text").tap()
        XCTAssertTrue(app.textViews["markup-source"].waitForExistence(timeout: 10))
        XCTAssertTrue(element("view-text").isSelected)
        element("view-continuous").tap()
        XCTAssertTrue(app.textViews["markup-formatted"].waitForExistence(timeout: 10))

        // Plain text and source files: the text editor only, no view buttons.
        for name in ["sample.txt", "main.rs"] {
            select(file: name)
            XCTAssertTrue(app.textViews["code-editor"].waitForExistence(timeout: 20), name)
            XCTAssertEqual(views(), [], name)
            XCTAssertFalse(element("view-switch").exists, name)
        }
    }

    /// No Export: Save As… lists every format DOC42 writes, says what is lost, and the screen follows the new file.
    func testSaveAsOffersFormatsWithTheLossLineAndOpensTheSavedFile() {
        launch(open: ["sample.md"])
        XCTAssertTrue(app.textViews["markup-formatted"].waitForExistence(timeout: 20))
        wait("save-menu").tap()
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label CONTAINS[c] 'export'")).firstMatch.exists)
        menuItem("save-as", label: "Save As…").tap()
        for format in ["md", "docx", "odt", "rtf", "html", "txt"] {
            XCTAssertTrue(app.buttons["save-\(format)"].waitForExistence(timeout: 10), format)
        }
        XCTAssertTrue(app.buttons["save-pdf"].exists)
        XCTAssertTrue(app.buttons["save-md"].isSelected)
        XCTAssertFalse(element("save-loss").exists)
        app.buttons["save-txt"].tap()
        waitUntil(10, "no loss line for text") { self.element("save-loss").label.hasPrefix("Plain text keeps only the text") }
        app.buttons["save-html"].tap()
        waitUntil(10, "loss line for HTML") { !self.element("save-loss").exists }
        // PDF: the note says the screen stays on this file.
        app.buttons["save-pdf"].tap()
        waitUntil(10, "no PDF note") { self.element("save-loss").label == "PDF can't be edited. sample.md stays open; the PDF is saved alongside." }
        app.buttons["save-docx"].tap()
        wait("save-confirm").tap()
        XCTAssertTrue(((try? documentHtml(bytes: written("sample.docx"), from: "docx")) ?? "").contains("Quarterly"))
        waitForTitle("sample.docx")
        wait("view-pages")
        XCTAssertTrue(element("view-pages").isSelected)
        // A Word file saved as Markdown shows the Markdown loss line.
        wait("save-menu").tap()
        menuItem("save-as", label: "Save As…").tap()
        let md = app.buttons["save-md"]
        XCTAssertTrue(md.waitForExistence(timeout: 10))
        md.tap()
        waitUntil(10, "no Markdown loss line") { self.element("save-loss").label.hasPrefix("Markdown keeps headings") }
    }

    /// Save As PDF writes the edited text as a PDF copy; the screen stays on the original file, which is still unsaved.
    func testSaveAsPdfWritesTheEditedTextAndStaysOnTheOriginal() throws {
        launch(open: ["sample.md"])
        let formatted = app.textViews["markup-formatted"]
        XCTAssertTrue(formatted.waitForExistence(timeout: 20))
        formatted.tap()
        formatted.typeText("Zebra ")
        waitUntil(10, "typed text not shown") { textValue(formatted).contains("Zebra ") }
        saveAs("pdf")
        let pdf = try XCTUnwrap(PDFDocument(data: written("sample.pdf")))
        XCTAssertGreaterThanOrEqual(pdf.pageCount, 1)
        XCTAssertTrue((pdf.string ?? "").contains("Zebra"), pdf.string ?? "")
        XCTAssertTrue((pdf.string ?? "").contains("Quarterly"), pdf.string ?? "")
        // Still on the Markdown file with its edit.
        waitForTitle("sample.md")
        XCTAssertTrue(textValue(formatted).contains("Zebra "))
        XCTAssertFalse(element("file-sample.pdf").exists)
        // Unsaved: closing it asks first.
        back()
        let row = wait("file-sample.md")
        row.swipeLeft()
        let close = app.buttons["Close file"].firstMatch
        XCTAssertTrue(close.waitForExistence(timeout: 10))
        close.tap()
        let discard = app.alerts.buttons["Close without saving"].firstMatch
        XCTAssertTrue(discard.waitForExistence(timeout: 10), "closing the edited file did not ask")
        app.alerts.buttons["Cancel"].firstMatch.tap()
    }

    /// Pages shows the engine's paginated layout: the same pages as the PDF it saves, as separate sheets.
    func testPagesViewShowsTheLaidOutPages() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("pages-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let markdown = "# Long report\n\n" + (1...90).map { "Paragraph \($0): the quick brown fox jumps over the lazy dog, again and again.\n\n" }.joined()
        let docx = try documentConvert(bytes: Data(markdown.utf8), from: "md", to: "docx", dropPackageParts: false)
        let expected = try XCTUnwrap(PDFDocument(data: try documentPdf(bytes: docx, from: "docx", title: "long"))).pageCount
        XCTAssertGreaterThan(expected, 1)
        let url = folder.appendingPathComponent("long.docx")
        try docx.write(to: url)
        launch(additionalFiles: [url])
        XCTAssertTrue(element("view-pages").isSelected)
        let pages = wait("doc-pages")
        waitUntil(20, "the pages were not laid out") { pages.value as? String == String(expected) }
        XCTAssertEqual(pages.label, "Document preview")
        waitUntil(20, "the first page's text is not shown") { textValue(pages.textViews.firstMatch).contains("Long report") }
        // Continuous shows the flowing HTML instead of pages.
        wait("view-continuous").tap()
        XCTAssertTrue(app.webViews["doc-preview"].waitForExistence(timeout: 20))
        XCTAssertFalse(element("doc-pages").exists)
        wait("view-pages").tap()
        waitUntil(20, "Pages did not come back") { self.element("doc-pages").value as? String == String(expected) }
    }

    func testSaveAsConvertsThroughTheSaveFlow() {
        launch(open: ["sample.md", "sample.docx", "sample.csv", "sample.pptx", "sample.xls"])

        // A Word file keeps package parts that ODT cannot carry: the app asks first. Save As converts: the screen
        // then shows the saved ODT file.
        select(file: "sample.docx")
        saveAs("odt")
        let convert = app.alerts.buttons["Convert"].firstMatch
        XCTAssertTrue(convert.waitForExistence(timeout: 20))
        convert.tap()
        let odt = written("sample.odt")
        XCTAssertTrue(((try? documentHtml(bytes: odt, from: "odt")) ?? "").contains("Quarterly"))
        waitForTitle("sample.odt")

        select(file: "sample.md")
        saveAs("docx")
        let docx = written("sample.docx")
        XCTAssertTrue(((try? documentHtml(bytes: docx, from: "docx")) ?? "").contains("Quarterly"))
        waitForTitle("sample.docx")
        wait("view-pages")

        select(file: "sample.csv")
        saveAs("ods")
        let ods = written("sample.ods")
        let book = try? spreadsheetOpen(bytes: ods, kind: "ods", maxRows: 100, maxCols: 100)
        XCTAssertTrue(book?.sheets.first?.cells.contains { $0.text == "Item" } == true)

        select(file: "sample.pptx")
        saveAs("odp")
        let odp = written("sample.odp")
        XCTAssertEqual((try? presentationOutline(bytes: odp, from: "odp"))?.count,
                       (try? presentationOutline(bytes: Data(contentsOf: fixture("sample.pptx")), from: "pptx"))?.count)

        // XLS is read-only: its values export as CSV.
        select(file: "sample.xls")
        wait("save-menu").tap()
        menuItem("values-csv", label: "Sheet values as CSV").tap()
        let (name, csv) = written(prefix: "sample - ", ext: "csv")
        XCTAssertTrue(String(decoding: csv, as: UTF8.self).hasPrefix("Item,"), name)
        wait("notice")
    }

    /// EPUB opens in Continuous only and Save writes EPUB; a Word 97 file shows Pages and saves as .docx.
    func testEpubAndWord97FilesOpenAndSave() {
        launch(open: ["sample.epub", "sample.doc"])
        wait("view-pages")
        XCTAssertTrue(element("view-pages").isSelected)
        XCTAssertTrue(element("view-continuous").exists)
        XCTAssertFalse(element("edit-file").exists, "Word 97 files are not edited in place")
        // Save goes to Save As with .docx chosen and the Word 97 line.
        wait("save-menu").tap()
        menuItem("doc-save", label: "Save").tap()
        XCTAssertTrue(app.buttons["save-docx"].waitForExistence(timeout: 10))
        XCTAssertFalse(app.buttons["save-doc"].exists)
        XCTAssertTrue(app.buttons["save-docx"].isSelected)
        XCTAssertTrue(app.buttons["save-epub"].exists)
        waitUntil(10, "no Word 97 line") { self.element("save-loss").label == "Word 97 files are saved as .docx." }
        wait("save-confirm").tap()
        XCTAssertTrue(((try? documentHtml(bytes: written("sample.docx"), from: "docx")) ?? "").contains("Привет, мир"))
        waitForTitle("sample.docx")

        select(file: "sample.epub")
        XCTAssertTrue(app.webViews["doc-preview"].waitForExistence(timeout: 20))
        XCTAssertFalse(element("view-switch").exists, "EPUB has one view")
        wait("save-menu").tap()
        menuItem("doc-save", label: "Save").tap()
        XCTAssertGreaterThan((try? documentInfo(bytes: written("sample.epub"), from: "epub"))?.words ?? 0, 10)
    }

    /// Workbooks and decks are saved as PDF from their Save As menu: a copy; the screen stays on the original. A
    /// workbook's PDF prints the sheet on screen; "PDF, all sheets" prints every sheet.
    func testSpreadsheetsAndPresentationsSaveAsPdf() throws {
        launch(open: ["two-sheets.xlsx", "sample.pptx"])
        saveAs("pdf")
        let deck = try XCTUnwrap(PDFDocument(data: written("sample.pdf")))
        let outline = try presentationOutline(bytes: Data(contentsOf: fixture("sample.pptx")), from: "pptx")
        XCTAssertEqual(deck.pageCount, outline.filter { !$0.hidden }.count)
        waitForTitle("sample.pptx")
        select(file: "two-sheets.xlsx")
        wait("sheet-tab-1").tap()
        saveAs("pdf")
        let shown = try XCTUnwrap(PDFDocument(data: written("two-sheets.pdf")))
        XCTAssertTrue(shown.string?.contains("Second value") == true, shown.string ?? "")
        XCTAssertFalse(shown.string?.contains("Tea") == true, "only the sheet on screen is printed")
        try FileManager.default.removeItem(at: exports.appendingPathComponent("two-sheets.pdf"))
        wait("save-menu").tap()
        menuItem("save-pdf-all", label: "PDF, all sheets").tap()
        let book = try XCTUnwrap(PDFDocument(data: written("two-sheets.pdf")))
        XCTAssertGreaterThanOrEqual(book.pageCount, 2, "every sheet is printed")
        XCTAssertTrue(book.string?.contains("Tea") == true && book.string?.contains("Second value") == true, book.string ?? "")
        waitForTitle("two-sheets.xlsx")
    }

    func testChangingLabelInputsInvalidatesExport() throws {
        launch(start: "labels/labelSheet")
        reveal("make-sheet", from: "stock-picker").tap()
        wait("sheet-status")
        reveal("label-lines", from: "make-sheet")
        replaceText("label-lines", with: "New batch | BATCH-2 | 200")
        dismissKeyboard()
        XCTAssertFalse(element("sheet-save").exists)
        tapRow("tool-codes")
        wait("code-value")
        tapRow("tool-labelSheet")
        XCTAssertEqual(wait("label-lines").value as? String, "New batch | BATCH-2 | 200")
        reveal("make-sheet", from: "label-lines").tap()
        wait("sheet-status")
        tapRow("tool-codes")
        tapRow("tool-labelSheet")
        reveal("sheet-save", from: "make-sheet").tap()
        let data = written("labels.pdf")
        let pdf = try XCTUnwrap(PDFDocument(data: data))
        XCTAssertGreaterThan(pdf.pageCount, 1)
        XCTAssertTrue(try XCTUnwrap(pdf.page(at: 0)?.string).contains("New batch"))
    }

    func testCodesLabelSheetsAndMarks() {
        launch(start: "labels/codes")
        let preview = wait("code-preview")
        replaceText("code-value", with: "OFF42-0001")
        dismissKeyboard()
        XCTAssertTrue(preview.waitForExistence(timeout: 10))
        screenshot("5-codes")
        reveal("code-save-png", from: "code-preview").tap()
        let code = written("qr.png")
        XCTAssertEqual(code.prefix(4), png)
        XCTAssertNotNil(UIImage(data: code))

        tapRow("tool-labelSheet")
        reveal("make-sheet", from: "stock-picker").tap()
        wait("sheet-status")
        reveal("sheet-save", from: "make-sheet").tap()
        let sheet = written("labels.pdf")
        XCTAssertGreaterThanOrEqual((try? pdfInfo(bytes: sheet))?.pages ?? 0, 1)

        tapRow("tool-marks")
        let search = app.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 20))
        search.tap()
        search.typeText("CE")
        let mark = wait("mark-ce")
        if app.keyboards.count > 0, app.keyboards.buttons["search"].exists { app.keyboards.buttons["search"].tap() }
        mark.tap()
        reveal("mark-save-png", from: "done").tap()
        let markPNG = written("ce.png")
        XCTAssertEqual(markPNG.prefix(4), png)
    }

    func testHomeShowsTheSixEditorSections() {
        launch()
        wait("section-documents")
        let sections = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'section-'"))
        XCTAssertEqual(Set(sections.allElementsBoundByAccessibilityElement.map(\.identifier)),
                       ["section-documents", "section-spreadsheets", "section-presentations", "section-pdf",
                        "section-images", "section-labels"])
        screenshot("0-library")
    }

    func testPDFSignatureAndStampTools() {
        launch(open: ["sample.pdf"])
        wait("pdf-page-actions").tap()
        let signatureAction = menuItem("pdf-signature", label: "Handwritten signature")
        screenshot("6-pdf-page-tools")
        signatureAction.tap()
        XCTAssertEqual(wait("pdf-artwork-document").label, "sample.pdf")
        let name = wait("sig-name")
        name.tap()
        name.typeText("Anna Smith\n")
        reveal("sig-generate", from: "sig-name").tap()
        // The variants follow the form: scroll to the first one.
        let save = reveal("signature-save-0", from: "sig-generate")
        wait("signature-image-0")
        save.tap()
        let signature = written("signature-Anna-Smith.png")
        XCTAssertEqual(signature.prefix(4), png)
        XCTAssertNotNil(UIImage(data: signature))

        app.navigationBars["Handwritten signature"].buttons.firstMatch.tap()
        wait("pdf-page-actions").tap()
        menuItem("pdf-stamp", label: "Stamp").tap()
        XCTAssertEqual(wait("pdf-artwork-document").label, "sample.pdf")
        wait("stamp-preview")
        wait("stamp-save").tap()
        let (_, stamp) = written(prefix: "stamp-", ext: "png")
        XCTAssertEqual(stamp.prefix(4), png)
    }

    func testOpenFileSurvivesRotation() {
        launch(open: ["sample.xlsx"])
        wait("cell-0-0")
        let turned: UIDeviceOrientation = isPad ? .portrait : .landscapeLeft
        XCUIDevice.shared.orientation = turned
        waitForTitle("sample.xlsx")
        let cell = wait("cell-0-0")
        XCTAssertEqual(cell.value as? String, "Item")
        XCUIDevice.shared.orientation = isPad ? .landscapeLeft : .portrait
        waitForTitle("sample.xlsx")
        XCTAssertEqual(wait("cell-0-0").value as? String, "Item")
    }

    /// Runs in a separate xcodebuild invocation after CI switched the simulator to dark mode
    /// (`xcrun simctl ui <device> appearance dark`, TEST_RUNNER_OFF42_SYSTEM_APPEARANCE=dark); the light run checks
    /// the opposite. Either way the app must follow the system: its bars are drawn dark or light.
    func testAppearanceFollowsTheSystem() {
        let dark = ProcessInfo.processInfo.environment["OFF42_SYSTEM_APPEARANCE"] == "dark"
        launch(open: ["sample.pptx"])
        wait("slide-canvas")
        RunLoop.current.run(until: Date().addingTimeInterval(1))
        // The navigation bar above the slide and the canvas around it.
        let image = upright(XCUIScreen.main.screenshot())
        let brightness = averageBrightness(image, rows: 0.07...0.10)
        if dark {
            XCTAssertLessThan(brightness, 0.35, "bar brightness \(brightness) in dark mode")
            screenshot("8-dark")
        } else {
            XCTAssertGreaterThan(brightness, 0.6, "bar brightness \(brightness) in light mode")
        }
    }

    func testArabicIsRightToLeft() {
        launch(start: "documents", language: "ar", locale: "ar_SA")
        let open = wait("open-file")
        XCTAssertEqual(open.label, "فتح ملف")
        let window = app.windows.firstMatch.frame
        // Right to left: the sidebar is on the right on iPad; on iPhone the large title starts at the right edge.
        let anchor = isPad ? app.staticTexts["OFF42"].firstMatch : app.navigationBars.staticTexts["المستندات"].firstMatch
        XCTAssertTrue(anchor.waitForExistence(timeout: 20), "Arabic title missing")
        XCTAssertGreaterThan(anchor.frame.midX, window.midX, "layout is not right to left")
        screenshot("9-arabic")
    }

    func testNavigationAndSystemPickersAppear() {
        launch(exportStub: false)
        if !isPad { wait("section-documents").tap() }
        wait("open-file").tap()
        // The system document picker (its own process) shows a Cancel button.
        let cancel = app.buttons["Cancel"].firstMatch
        XCTAssertTrue(cancel.waitForExistence(timeout: 30), "document picker did not appear")
        cancel.tap()
        XCTAssertTrue(element("open-file").waitForExistence(timeout: 20))
        waitUntil(20, "picker still shown") { element("open-file").isHittable }

        // Through the sections to a generator.
        showSection("presentations")
        wait("open-file")
        showSection("labels")
        tapRow("tool-codes")
        wait("code-preview")

        // The real save dialog (fileExporter) comes up for Save PNG.
        reveal("code-save-png", from: "code-preview").tap()
        // Its look differs between iOS versions (a Cancel button, or a location title over a file name bar), so any
        // of them counts; the suggested file name "qr" shows in the newer layout.
        waitUntil(30, "save dialog did not appear") {
            app.buttons["Cancel"].exists || app.buttons["Move"].exists || app.buttons["Save"].exists
                || app.staticTexts["On My iPhone"].exists || app.staticTexts["On My iPad"].exists
        }
    }

    // MARK: - Pixels

    private func averageBrightness(_ image: UIImage, rows: ClosedRange<CGFloat>) -> CGFloat {
        guard let cgImage = image.cgImage else { return 1 }
        let width = cgImage.width, height = cgImage.height
        let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        context.draw(cgImage, in: CGRect(x: 0, y: 0, width: width, height: height))
        let pixels = context.data!.assumingMemoryBound(to: UInt8.self)
        var total: CGFloat = 0
        var count: CGFloat = 0
        // The bitmap's first row in memory is the top of the image.
        let top = Int(CGFloat(height) * rows.lowerBound), bottom = Int(CGFloat(height) * rows.upperBound)
        for row in top..<bottom {
            for x in stride(from: 0, to: width, by: 8) {
                let i = (row * width + x) * 4
                total += (CGFloat(pixels[i]) * 0.299 + CGFloat(pixels[i + 1]) * 0.587 + CGFloat(pixels[i + 2]) * 0.114) / 255
                count += 1
            }
        }
        return count > 0 ? total / count : 1
    }
}
