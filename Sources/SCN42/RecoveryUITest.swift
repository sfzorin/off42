import AppKit
import Shared
import PDFKit

extension ScanWindowController {
    @MainActor func auditRecoveryAlerts(in folder: URL, page: () -> ScanPage, check: (Bool, String) -> Void) throws {
        let journal = RecoveryJournal(directory: folder.appendingPathComponent("journal"))
        let good = UUID(), unsupported = UUID()
        guard let encode = ScanRecovery.capture(isDirty: true, pages: [page()]) else { throw ScanRecovery.Failure.encode }
        try journal.write(id: unsupported, RecoveryPayload(title: unsupported.uuidString, manifest: Data(), blobs: [:]))
        try journal.write(id: good, try encode())
        let damaged = journal.directory.appendingPathComponent("broken.k42recovery")
        try Data("broken".utf8).write(to: damaged)
        let originals = try Dictionary(uniqueKeysWithValues: (journal.scan().records.map(\.file) + [damaged]).map { ($0, try Data(contentsOf: $0)) })
        var opened: [UUID] = [], dialogs = 0
        // Exercise both native modal alerts in their modal run loop.
        let timer = Timer(timeInterval: 0.05, repeats: true) { _ in
            guard NSApp.modalWindow != nil else { return }
            dialogs += 1
            NSApp.stopModal(withCode: .alertFirstButtonReturn)
        }
        RunLoop.main.add(timer, forMode: .modalPanel)
        defer { timer.invalidate() }
        journal.offerRecovery(appName: "SCN42") { record in
            _ = try ScanRecovery.decode(record.payload)
            opened.append(record.id)
        }
        check(opened == [good] && dialogs == 2, "restores the valid scan and reports unreadable neighbours")
        check(originals.allSatisfy { (try? Data(contentsOf: $0.key)) == $0.value },
              "recovery preserves the exact bytes of damaged, unsupported and newly opened records")
    }

    @MainActor func auditQuitReview(in folder: URL, page: () -> ScanPage, check: (Bool, String) -> Void) async throws {
        let windows = [ScanWindowController(), ScanWindowController()]
        defer { windows.forEach { $0.close() } }
        for controller in windows {
            controller.showWindow(nil)
            controller.doc.append([page()])
        }
        let review = WindowQuitReview()
        var replies: [Bool] = []
        func quit() -> NSApplication.TerminateReply {
            review.decide(reply: { replies.append($0) }, next: {
                windows.first { !$0.windowIsClosed && $0.doc.isDirty }
            }) { controller, done in controller.confirmLeaving(done) }
        }
        func answer(_ controller: ScanWindowController, _ choice: NSApplication.ModalResponse) async {
            guard await UITest.wait({ controller.window?.attachedSheet != nil }),
                  let window = controller.window, let sheet = window.attachedSheet else {
                check(false, "quit sheet appears"); return
            }
            window.endSheet(sheet, returnCode: choice)
        }
        func save(_ controller: ScanWindowController) async {
            await answer(controller, .alertFirstButtonReturn)
            guard await UITest.wait({ controller.saveSheet?.window?.sheetParent != nil }),
                  let view = controller.saveSheet?.window?.contentView else { check(false, "save sheet appears during quit"); return }
            func findSave(_ view: NSView) -> NSButton? {
                if let button = view as? NSButton, button.title == L("Save") { return button }
                return view.subviews.lazy.compactMap(findSave).first
            }
            guard let button = findSave(view) else { check(false, "Save button appears"); return }
            button.performClick(nil)
        }
        let invalid = folder.appendingPathComponent("occupied")
        try Data([42]).write(to: invalid)
        guard let originalDestination = Store.testDirectory else { throw CocoaError(.fileWriteUnknown) }
        // Save sheets in the native audit always use K42_SCAN_DIR as their isolated destination.
        setenv("K42_SCAN_DIR", invalid.path, 1)
        defer { setenv("K42_SCAN_DIR", originalDestination.path, 1) }
        var options = Store.saveOptions
        options.folder = invalid.path; options.nameTemplate = "quit-test"; options.format = .pdf; options.openAfter = .none
        Store.saveOptions = options
        check(quit() == .terminateLater, "quit waits for both edited windows")
        await save(windows[0])
        check(await UITest.wait({ replies == [false] }) && windows.allSatisfy { $0.doc.isDirty && !$0.windowIsClosed },
              "failed save cancels quit and leaves both scans open")
        if let window = windows[0].window, let error = window.attachedSheet {
            window.endSheet(error, returnCode: .OK)
            _ = await UITest.wait({ window.attachedSheet == nil })
        }
        setenv("K42_SCAN_DIR", originalDestination.path, 1)
        options.folder = folder.path
        Store.saveOptions = options
        check(quit() == .terminateLater, "quit can be retried after a write failure")
        await answer(windows[0], .alertFirstButtonReturn)
        _ = await UITest.wait({ windows[0].saveSheet?.window?.sheetParent != nil })
        await answer(windows[0], .cancel)
        check(await UITest.wait({ replies == [false, false] }) && !windows[0].windowIsClosed,
              "cancelling the Save options returns to the same scan")
        _ = quit()
        await save(windows[0])
        await answer(windows[1], .alertThirdButtonReturn)
        check(await UITest.wait({ replies == [false, false, false] }) && windows[0].windowIsClosed &&
              windows[0].savedURL.flatMap { PDFDocument(url: $0) }?.pageCount == 1 && !windows[1].windowIsClosed && windows[1].doc.isDirty,
              "cancel in the second window preserves its scan and the first window's saved PDF")
        _ = quit()
        await answer(windows[1], .alertSecondButtonReturn)
        check(await UITest.wait({ replies == [false, false, false, true] }) && windows[1].windowIsClosed,
              "explicit discard approves the last window exactly once")
    }
}
