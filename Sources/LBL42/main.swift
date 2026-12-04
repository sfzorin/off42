import AppKit
import Shared

Localization.register(rows: lbl42Strings)

#if APP_STORE
if CommandLine.arguments.contains("--selftest"), !AppStoreEdition.selfCheck() { exit(1) }
#endif

// Checks without UI: the Rust core, every template, outputs and the Swift model round trip. See SelfTest.swift.
if CommandLine.arguments.contains("--selftest") { exit(LabelSelfTest.run() ? 0 : 1) }

let documentController = LabelDocumentController()   // the first instance becomes NSDocumentController.shared
let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
