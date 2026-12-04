import AppKit
import Shared
import PDFKit

extension EditorWindowController {
    @MainActor func auditCompression() async -> Bool {
        guard let doc = pdfDoc, let window else { return false }
        var checks = 0, failures = 0
        func check(_ value: Bool, _ name: String) {
            checks += 1
            if !value { failures += 1 }
            print(value ? "PASS" : "FAIL", "PDF compression:", name)
        }
        func wait(_ until: () -> Bool) async -> Bool {
            let deadline = Date(timeIntervalSinceNow: 4)
            while !until(), Date() < deadline { try? await Task.sleep(nanoseconds: 10_000_000) }
            return until()
        }
        let bytes = PDFFilesAudit.fixture()
        do {
            let input = PDFDocument(data: bytes)!
            let output = try PDFCompressor.compress(input, level: .balanced, original: Int.max)
            check(output.flatMap(PDFDocument.init(data:))?.string?.contains("VISIBLE-TWO") == true, "Quartz output retains searchable text")
            let noGain = try PDFCompressor.compress(input, level: .balanced, original: 1)
            check(noGain == nil, "a successful encode larger than the budget reports no gain")
            let missing = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            do {
                _ = try PDFCompressor.compress(input, level: .balanced, original: Int.max, temporaryDirectory: missing)
                check(false, "unwritable destination fails")
            } catch { check(true, "unwritable destination throws a separate error") }
        } catch { check(false, error.localizedDescription) }

        // Hold the initial quality on a worker. The actual sheet must accept another
        // quality and deliver its output before this gate is released.
        let gate = DispatchSemaphore(value: 0)
        let stopped = DispatchSemaphore(value: 0)
        let started = DispatchSemaphore(value: 0)
        let delayed = CompressionDialog(original: bytes.count * 2, signed: false) { level, operation in
            if level == .balanced {
                started.signal()
                _ = gate.wait(timeout: .now() + 6)
                if operation.isCancelled { stopped.signal() }
            }
            return try CompressedPDF(bytes)
        }
        var chosen: Data?
        delayed.present(for: window) { response, result in
            if response == .alertSecondButtonReturn, case .success(let data) = result { chosen = data?.bytes }
        }
        func takeSignal(_ signal: DispatchSemaphore) -> Bool { signal.wait(timeout: .now()) == .success }
        func signalArrived(_ signal: DispatchSemaphore) async -> Bool {
            let deadline = Date(timeIntervalSinceNow: 4)
            repeat {
                if takeSignal(signal) { return true }
                try? await Task.sleep(nanoseconds: 10_000_000)
            } while Date() < deadline
            return false
        }
        check(await signalArrived(started), "selected level starts on a worker while the main loop runs")
        check(!delayed.alert.buttons[1].isEnabled && delayed.alert.buttons[2].isEnabled, "cancel stays available during the selected estimate")
        delayed.popup.selectItem(at: PDFCompressor.Level.smallest.rawValue)
        _ = delayed.popup.sendAction(delayed.popup.action, to: delayed.popup.target)
        check(await wait { delayed.alert.buttons[1].isEnabled }, "selected Smallest becomes available while Balanced is still running")
        delayed.alert.buttons[1].performClick(nil)
        check(await wait { chosen == bytes }, "Apply delivers Smallest without waiting for Balanced")
        gate.signal()
        check(await signalArrived(stopped), "accepting a choice cancels other work")
        let cancelGate = DispatchSemaphore(value: 0), cancelled = DispatchSemaphore(value: 0), running = DispatchSemaphore(value: 0)
        let cancelling = CompressionDialog(original: 10, signed: false) { _, operation in
            running.signal()
            _ = cancelGate.wait(timeout: .now() + 6)
            if operation.isCancelled { cancelled.signal() }
            return nil
        }
        var applied = false
        cancelling.present(for: window) { _, _ in applied = true }
        check(await signalArrived(running), "second operation has started before cancellation")
        cancelling.alert.buttons[2].performClick(nil)
        _ = await wait { window.attachedSheet == nil }
        cancelGate.signal()
        check(await signalArrived(cancelled) && !applied, "cancel closes the sheet and drops late results")
        let original = doc.pdf
        reduceSizeAction(nil)
        func descendants(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(descendants) }
        func applyButton() -> NSButton? {
            window.attachedSheet?.contentView.flatMap { descendants($0).compactMap { $0 as? NSButton }.first { $0.title == L("Compress This Document") } }
        }
        if await wait({ applyButton()?.isEnabled == true }), let button = applyButton() {
            doc.updateChangeCount(.changeDone)
            button.performClick(nil)
            let staleMessage = L("The document changed. Run Reduce File Size again.")
            check(await wait { descendants(banner).compactMap { $0 as? NSTextField }.contains { $0.stringValue == staleMessage } } && doc.pdf === original,
                  "the window rejects a real compression estimate after a document revision")
        } else {
            check(false, "real compression command presents an actionable result")
            if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertThirdButtonReturn) }
        }
        print("PDF compression UI regressions: \(checks - failures)/\(checks) passed")
        return failures == 0
    }
}
