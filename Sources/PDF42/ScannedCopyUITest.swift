import AppKit
import Shared
import PDFKit

extension EditorWindowController {
    @MainActor func auditScannedCopy() async -> Bool {
        guard let doc = pdfDoc, let window else { return false }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        var checks = 0, failures = 0
        func check(_ ok: Bool, _ reason: String) {
            checks += 1
            if !ok { failures += 1 }
            print(ok ? "PASS" : "FAIL", "PDF scanned copy:", reason)
        }
        func wait(_ predicate: () -> Bool, seconds: TimeInterval = 12) async -> Bool {
            let deadline = Date(timeIntervalSinceNow: seconds)
            while !predicate(), Date() < deadline { try? await Task.sleep(nanoseconds: 20_000_000) }
            return predicate()
        }
        func controls(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(controls) }
        func menuItem(_ menu: NSMenu?) -> NSMenuItem? {
            for item in menu?.items ?? [] {
                if item.action == #selector(makeScannedCopyAction(_:)) { return item }
                if let nested = menuItem(item.submenu) { return nested }
            }
            return nil
        }
        func presentedDialog() -> ScannedCopyDialog? {
            window.attachedSheet?.contentView.flatMap { controls($0).compactMap { ($0 as? NSButton)?.target as? ScannedCopyDialog }.first }
        }
        func change(_ control: NSControl) { _ = control.sendAction(control.action, to: control.target) }

        let previous = doc.pdf
        let previousURL = doc.fileURL
        defer { doc.fileURL = previousURL }
        let undo = doc.undoManager
        doc.undoManager = UndoManager()
        defer {
            doc.undoManager?.removeAllActions()
            doc.pdf = previous
            doc.undoManager = undo
            replaceDocument(previous)
            try? FileManager.default.removeItem(at: folder)
        }
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let single = PDFDocument(data: PDFFilesAudit.fixture(["A"], media: "0 0 144 216"))!
            // PDFKit itself creates these encrypted fixtures; validate before making an independent copy.
            for (mask, expected) in [(0, [Int]()), (16, []), (1, []), (17, [100, 150]), (19, ScannedCopy.supportedDPIs)] {
                let settings: [PDFDocumentWriteOption: Any] = [.ownerPasswordOption: "owner", .userPasswordOption: "reader", .accessPermissionsOption: mask]
                guard let data = single.dataRepresentation(options: settings) else { throw CocoaError(.fileWriteUnknown) }
                let protected = PDFDoc()
                try protected.read(from: data, ofType: "com.adobe.pdf")
                check(Self.scannedCopyDPIs(for: protected).isEmpty, "locked PDF is unavailable")
                _ = protected.pdf.unlock(withPassword: "reader")
                check(Self.scannedCopyDPIs(for: protected) == expected, "reader permissions \(mask) select the permitted DPI")
                if !expected.isEmpty {
                    let bytes = try Self.scannedSnapshot(protected)
                    check(PDFDocument(data: bytes)?.isLocked == false && protected.pdf.isEncrypted, "authorized working snapshot is readable and the source stays encrypted")
                }
                _ = protected.pdf.unlock(withPassword: "owner")
                check(Self.scannedCopyDPIs(for: protected) == ScannedCopy.supportedDPIs, "owner can select all six resolutions")
            }
            let working = PDFDocument(data: PDFFilesAudit.fixture(["A", "B"], media: "0 0 144 216"))!
            let testInput = folder.appendingPathComponent("scan-source.pdf")
            let sourceBytes = try PDFSelfTest.unwrap(working.dataRepresentation())
            try sourceBytes.write(to: testInput)
            doc.fileURL = testInput
            let page = working.page(at: 1)!
            page.rotation = 90
            doc.pdf = working
            replaceDocument(working)
            pdfView.displayMode = .singlePage
            pdfView.go(to: page)
            let mark = PDFAnnotation(bounds: CGRect(x: 18, y: 24, width: 100, height: 155), forType: .square, withProperties: nil)
            mark.interiorColor = .red
            mark.color = .red
            add(mark, to: page, name: "Audit")
            doc.updateChangeCount(.changeDone)

            guard let item = menuItem(NSApp.mainMenu), let menu = item.menu else { throw CocoaError(.featureUnsupported) }
            check(validateMenuItem(item), "File menu command is enabled for the active document")
            menu.performActionForItem(at: menu.index(of: item))
            guard await wait({ presentedDialog() != nil }), let dialog = presentedDialog() else { throw CocoaError(.featureUnsupported) }
            guard await wait({ dialog.save.isEnabled && dialog.preview.image != nil }) else { throw CocoaError(.fileReadUnknown) }
            check(dialog.dpi.itemArray.map(\.tag) == ScannedCopy.supportedDPIs && dialog.dpi.selectedTag() == 200, "all six DPI choices and default are available")
            let imageSize = dialog.preview.image?.size ?? .zero
            check(imageSize.width > imageSize.height, "preview shows the selected landscape page")
            dialog.dpi.selectItem(withTag: 150)
            change(dialog.dpi)
            dialog.mode.selectItem(at: 1)
            change(dialog.mode)
            dialog.texture.selectItem(at: 0)
            change(dialog.texture)
            dialog.straighten.performClick(nil)
            dialog.tilt.performClick(nil)
            dialog.tilt.performClick(nil)
            guard await wait({ dialog.save.isEnabled }) else { throw CocoaError(.fileReadUnknown) }
            if let url = doc.fileURL {
                do { try dialog.panel(dialog.sheet, validate: url); check(false, "chooser rejects the original") }
                catch { check(true, "chooser rejects the original") }
            }
            let output = folder.appendingPathComponent(L("%@ (scanned).pdf", "scan-source"))
            dialog.save.performClick(nil)
            guard await wait({ (window.attachedSheet as? NSSavePanel)?.isVisible == true }),
                  let panel = window.attachedSheet as? NSSavePanel else { throw CocoaError(.featureUnsupported) }
            check(panel.nameFieldStringValue == output.lastPathComponent || panel.nameFieldStringValue == output.deletingPathExtension().lastPathComponent,
                  "system panel suggests a separate copy in the source folder")
            // Use the public sheet response API to exercise this handoff in an unattended run.
            // A foreground UI driver can press the system's Save button instead.
            if ProcessInfo.processInfo.environment["K42_EXTERNAL_SAVE"] == nil {
                window.endSheet(panel, returnCode: .OK)
            }
            guard await wait({ FileManager.default.fileExists(atPath: output.path) && window.attachedSheet == nil }),
                  let result = PDFDocument(url: output), let last = result.page(at: 1) else { throw CocoaError(.fileReadUnknown) }
            let copyImage = try PDFOutput.imageData(last, dpi: 36, jpeg: false)
            let bitmap = NSBitmapImageRep(data: copyImage)
            let center = bitmap?.colorAt(x: (bitmap?.pixelsWide ?? 0) / 2, y: (bitmap?.pixelsHigh ?? 0) / 2)?.usingColorSpace(.sRGB)
            check(result.pageCount == 2 && result.string?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty != false, "system Save wrote two image-only pages")
            check(center.map { $0.redComponent < 0.8 && abs($0.redComponent - $0.greenComponent) < 0.02 && abs($0.redComponent - $0.blueComponent) < 0.02 } == true,
                  "the unsaved red annotation became grey pixels in the clean copy")
            check(doc.pdf === working && doc.isDocumentEdited && page.annotations.contains(mark) && doc.fileURL.flatMap { try? Data(contentsOf: $0) } == sourceBytes,
                  "source bytes, live annotation and unsaved status are preserved")

            menu.performActionForItem(at: menu.index(of: item))
            guard await wait({ presentedDialog()?.save.isEnabled == true }), let second = presentedDialog() else { throw CocoaError(.featureUnsupported) }
            let cancelled = folder.appendingPathComponent("cancelled.pdf")
            second.dpi.selectItem(withTag: 600)
            second.startExport(to: cancelled)
            check(second.cancel.isEnabled && !second.save.isEnabled, "cancel stays available during export")
            change(second.cancel)
            _ = await wait { window.attachedSheet == nil }
            try await Task.sleep(nanoseconds: 300_000_000)
            check(!FileManager.default.fileExists(atPath: cancelled.path), "cancel leaves no output")
        } catch {
            check(false, error.localizedDescription)
            if let dialog = presentedDialog() { dialog.cancel.performClick(nil) }
        }
        print("PDF scanned copy UI regressions: \(checks - failures)/\(checks) passed")
        return failures == 0
    }
}
