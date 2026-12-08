import AppKit
import Shared

final class AppDelegate: NSObject, NSApplicationDelegate {
    static weak var shared: AppDelegate?
    private lazy var welcome = WelcomeWindowController(
        app: .lbl, caption: Theme42.App.lbl.caption,
        actions: [
            .init(L("New Label"), action: #selector(NSDocumentController.newDocument(_:))),
            .init(L("Open…"), action: #selector(NSDocumentController.openDocument(_:))),
        ],
        templates: .custom(title: L("Label Templates")) { close in LabelChooser(close: close) })

    @objc func newFromTemplateAction(_ sender: Any?) { welcome.showTemplates() }

    override init() {
        super.init()
        AppDelegate.shared = self
    }

    func applicationWillFinishLaunching(_ notification: Notification) {
        DebugSnapshot.applyAppearanceIfRequested()
        NSApp.mainMenu = MenuBar.build(Cmd.menuBar())
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.activate()
        let paths = CommandLine.arguments.dropFirst().filter { !$0.hasPrefix("-") && FileManager.default.fileExists(atPath: $0) }
        for path in paths {
            NSDocumentController.shared.openDocument(withContentsOf: URL(fileURLWithPath: path), display: true) { _, _, _ in }
        }
        // K42_NEW=1 opens a new label document instead of the start window (snapshots and UI checks).
        if ProcessInfo.processInfo.environment["K42_NEW"] != nil { try? NSDocumentController.shared.openUntitledDocumentAndDisplay(true) }
        // Documents restored by the system or opened from Finder arrive after launch: show the start window only if none did.
        DispatchQueue.main.async { [weak self] in
            if NSDocumentController.shared.documents.isEmpty { self?.showGallery() }
        }
        // K42_SNAPSHOT=out.png renders the front window (the start window, or an opened document) and quits; see DebugSnapshot.
        DebugSnapshot.scheduleIfRequested()
        if let t = ProcessInfo.processInfo.environment["K42_WATCHDOG"].flatMap(Double.init) {
            DispatchQueue.main.asyncAfter(deadline: .now() + t) { print("watchdog: quitting"); exit(3) }
        }
    }

    func applicationShouldOpenUntitledFile(_ sender: NSApplication) -> Bool { false }
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag { showGallery() }
        return true
    }

    /// The start window; `templates` opens it on the New tab (File › New from Template…).
    func showGallery(templates: Bool = false) {
        if templates { welcome.showTemplates(); return }
        welcome.showWindow(nil)
        welcome.window?.makeKeyAndOrderFront(nil)
    }

    func closeGallery() { welcome.close() }

    @objc func showGalleryAction(_ sender: Any?) { showGallery(templates: true) }
}
