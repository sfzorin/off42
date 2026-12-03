import AppKit
import Shared

final class AppDelegate: NSObject, NSApplicationDelegate {
    static weak var shared: AppDelegate?
    private var gallery: GalleryWindowController?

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
        // Documents restored by the system or opened from Finder arrive after launch: show the gallery only if none did.
        DispatchQueue.main.async { [weak self] in
            if NSDocumentController.shared.documents.isEmpty { self?.showGallery() }
        }
        // K42_SNAPSHOT=out.png renders the front window (the gallery, or an opened document) and quits; see DebugSnapshot.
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

    @objc func showGallery() {
        if gallery == nil { gallery = GalleryWindowController() }
        gallery?.showWindow(nil)
        gallery?.window?.makeKeyAndOrderFront(nil)
    }

    func closeGallery() { gallery?.close() }

    @objc func showGalleryAction(_ sender: Any?) { showGallery() }
}
