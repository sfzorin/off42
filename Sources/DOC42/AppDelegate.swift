import AppKit
import Shared

final class AppDelegate: NSObject, NSApplicationDelegate {
    private lazy var welcome = WelcomeWindowController(
        app: .doc, caption: Theme42.App.doc.caption,
        actions: [
            .init(L("New Document"), action: #selector(NSDocumentController.newDocument(_:))),
            .init(L("Open…"), action: #selector(NSDocumentController.openDocument(_:))),
        ],
        templates: .cards(title: L("Document Templates"), categories: DocTemplates.categories, DocTemplates.cards))

    @objc func newFromTemplateAction(_ sender: Any?) { welcome.showTemplates() }

    func applicationWillFinishLaunching(_ notification: Notification) {
        // Autosave every 30 s to a backup location (not over the file): documents survive a crash.
        NSDocumentController.shared.autosavingDelay = 30
        // K42_APPEARANCE=dark|light: UI checks in either appearance, whatever the system uses.
        switch ProcessInfo.processInfo.environment["K42_APPEARANCE"] {
        case "dark": NSApp.appearance = NSAppearance(named: .darkAqua)
        case "light": NSApp.appearance = NSAppearance(named: .aqua)
        default: break
        }
        NSApp.mainMenu = MenuBar.build(Cmd.menuBar)
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.activate()
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { [self] in
            guard NSDocumentController.shared.documents.isEmpty else { return }
            if ProcessInfo.processInfo.environment["K42_NEW"] != nil {
                NSDocumentController.shared.newDocument(nil)
            } else {
                welcome.showWindow(nil)
            }
        }
        NotificationCenter.default.addObserver(forName: NSWindow.didBecomeMainNotification, object: nil, queue: .main) { [weak self] note in
            if (note.object as? NSWindow)?.windowController is DocWindowController { self?.welcome.close() }
        }
        DebugSnapshot.scheduleIfRequested {
            // K42_ZOOM=0.5 zooms the front document (UI checks).
            if let z = ProcessInfo.processInfo.environment["K42_ZOOM"].flatMap(Double.init),
               let editor = NSApp.orderedWindows.compactMap({ $0.windowController as? DocWindowController }).first {
                editor.setZoom(CGFloat(z))
            }
            // K42_SCRIPT drives editor commands (UI checks), see TestScript.swift.
            if let script = ProcessInfo.processInfo.environment["K42_SCRIPT"],
               let editor = NSApp.orderedWindows.compactMap({ $0.windowController as? DocWindowController }).first {
                editor.runTestScript(script)
            }
        }
    }

    func applicationShouldOpenUntitledFile(_ sender: NSApplication) -> Bool { false }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag { welcome.showWindow(nil) }
        return true
    }

    @objc func showWelcomeAction(_ sender: Any?) { welcome.showWindow(nil) }
}
