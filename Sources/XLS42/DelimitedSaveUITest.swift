import AppKit
import Shared

extension UITest {
    @MainActor static func delimitedSave() async -> Int {
        var failures = 0
        func check(_ ok: Bool, _ name: String) {
            if !ok { failures += 1 }
            print(ok ? "ok  " : "FAIL", "delimited Save:", name)
        }
        func wait(_ until: () -> Bool) async -> Bool {
            let deadline = Date(timeIntervalSinceNow: 5)
            while !until(), Date() < deadline { try? await Task.sleep(nanoseconds: 20_000_000) }
            return until()
        }
        func panel() -> NSSavePanel? { NSApp.windows.compactMap { $0 as? NSSavePanel }.first { $0.isVisible } }
        func save(_ doc: SheetDocument, _ url: URL, _ type: String, _ op: NSDocument.SaveOperationType) async -> Error? {
            await withCheckedContinuation { continuation in
                doc.save(to: url, ofType: type, for: op) { continuation.resume(returning: $0) }
            }
        }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: folder) }
            for tab in [false, true] {
                let type = tab ? "public.tab-separated-values-text" : "public.comma-separated-values-text"
                let ext = tab ? "tsv" : "csv"
                let source = folder.appendingPathComponent("inventory." + ext)
                let original = Data((tab ? "item\tcount\nbolts\t42\n" : "item,count\nbolts,42\n").utf8)
                try original.write(to: source)
                let doc = try SheetDocument(contentsOf: source, ofType: type)
                doc.makeWindowControllers(); doc.showWindows()
                defer { doc.close() }
                guard let editor = doc.editor else { throw CocoaError(.fileReadUnknown) }
                editor.addSheet(nil)
                _ = await wait { doc.isDocumentEdited }
                doc.save(nil)
                guard await wait({ panel() != nil }), let dialog = panel() else {
                    check(false, "\(ext) Save opens the workbook format panel"); continue
                }
                check(!dialog.message.isEmpty && !dialog.nameFieldStringValue.hasSuffix("." + ext),
                      "\(ext) Save explains the format change and proposes a workbook name")
                dialog.cancel(nil)
                _ = await wait { panel() == nil }
                check(doc.fileURL == source && doc.isDocumentEdited && (try? Data(contentsOf: source)) == original,
                      "\(ext) cancelling ordinary Save leaves both sheets dirty and the source intact")
                editor.setInput("SECOND", at: CellRef("A1")!)
                let blocked = await save(doc, source, type, .saveOperation)
                check(blocked != nil && (try? Data(contentsOf: source)) == original && doc.isDocumentEdited,
                      "\(ext) direct save refuses a lossy destination")
                let xlsx = "org.openxmlformats.spreadsheetml.sheet"
                let ods = "org.oasis-open.opendocument.spreadsheet"
                check(doc.writableTypes(for: .saveAsOperation) == [xlsx, ods] && doc.autosavingFileType == xlsx,
                      "\(ext) Save As and recovery use whole-workbook formats")
                func hasBoth(_ url: URL) -> Bool {
                    guard let bytes = try? Data(contentsOf: url), let book = try? SpreadsheetFile.read(bytes),
                          book.sheets.count == 2 else { return false }
                    let a = CellRef("A1")!
                    return book.sheets[0][a].input == "item" && book.sheets[1][a].input == "SECOND"
                }
                let backup = folder.appendingPathComponent("recovery-\(ext).xlsx")
                let recovery = await save(doc, backup, xlsx, .autosaveElsewhereOperation)
                check(recovery == nil && hasBoth(backup) && doc.fileURL == source && doc.isDocumentEdited,
                      "\(ext) autosaved recovery contains both sheets without adopting the backup")
                // Save As offers CSV/TSV; with two sheets it writes the current sheet beside the workbook.
                editor.runSaveAsPanel()
                guard await wait({ panel() != nil }), let export = panel() else {
                    check(false, "\(ext) Save As opens"); continue
                }
                func find<T: NSView>(_ id: String, in view: NSView?) -> T? {
                    guard let view else { return nil }
                    if view.identifier?.rawValue == id, let v = view as? T { return v }
                    for sub in view.subviews { if let v: T = find(id, in: sub) { return v } }
                    return nil
                }
                let formatPopup: NSPopUpButton? = find("XLS42.saveFormat", in: export.accessoryView)
                let warningLabel: NSTextField? = find("XLS42.saveWarning", in: export.accessoryView)
                if let formatPopup, let i = SheetSaveFormat.all.firstIndex(where: { $0.ext == ext }) {
                    formatPopup.selectItem(at: i)
                    _ = formatPopup.sendAction(formatPopup.action, to: formatPopup.target)
                }
                check(formatPopup != nil && export.nameFieldStringValue.hasSuffix("." + ext) && warningLabel?.isHidden == false
                      && warningLabel?.stringValue.contains(doc.fileURL?.lastPathComponent ?? "?") == true,
                      "\(ext) Save As offers the format with a note that the current sheet is saved alongside")
                export.cancel(nil)
                _ = await wait { panel() == nil }
                let exportURL = folder.appendingPathComponent("selected." + ext)
                let format = SheetSaveFormat.all.first { $0.ext == ext }!
                let copyError: Error? = await withCheckedContinuation { done in
                    editor.saveAs(to: exportURL, format: format, delimiter: tab ? "\t" : ",") { done.resume(returning: $0) }
                }
                let exported = (try? String(contentsOf: exportURL, encoding: .utf8)) ?? ""
                check(copyError == nil && exported.contains("SECOND") && !exported.contains("bolts") && doc.isDocumentEdited
                      && doc.fileURL == source && (try? Data(contentsOf: source)) == original,
                      "\(ext) Save As writes only the active sheet beside the workbook without changing the source or edited state")
                let output = folder.appendingPathComponent("saved." + (tab ? "ods" : "xlsx"))
                let error = await save(doc, output, tab ? ods : xlsx, .saveAsOperation)
                check(error == nil && hasBoth(output) && !doc.isDocumentEdited && doc.fileURL == output && (try? Data(contentsOf: source)) == original,
                      "\(ext) confirmed Save As adopts the workbook, keeps both sheets and preserves the source")
            }
        } catch { check(false, error.localizedDescription) }
        return failures
    }
}
