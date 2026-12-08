import AppKit

/// App menu › Settings… (⌘,): settings every app shares. The interface language lives here since the start window
/// lost its picker (approved 2026-12-08, canvas page 4).
public final class SettingsWindowController: NSWindowController {
    public static let shared = SettingsWindowController()

    private init() {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 460, height: 140),
                              styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.title = L("Settings")
        window.identifier = NSUserInterfaceItemIdentifier("Suite42Settings")
        super.init(window: window)

        let label = NSTextField(labelWithString: L("Language"))
        label.alignment = .right
        let picker = LanguagePicker()
        picker.controlSize = .regular
        picker.font = .systemFont(ofSize: NSFont.systemFontSize)
        let note = NSTextField(wrappingLabelWithString: L("The app restarts in the chosen language."))
        note.font = .systemFont(ofSize: 11)
        note.textColor = .secondaryLabelColor
        let grid = NSGridView(views: [[label, picker], [NSGridCell.emptyContentView, note]])
        grid.column(at: 0).xPlacement = .trailing
        grid.rowSpacing = 6
        grid.columnSpacing = 10
        grid.translatesAutoresizingMaskIntoConstraints = false
        let root = NSView()
        root.addSubview(grid)
        NSLayoutConstraint.activate([
            grid.topAnchor.constraint(equalTo: root.topAnchor, constant: 24),
            grid.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 30),
            grid.trailingAnchor.constraint(lessThanOrEqualTo: root.trailingAnchor, constant: -30),
            grid.bottomAnchor.constraint(lessThanOrEqualTo: root.bottomAnchor, constant: -24),
            note.widthAnchor.constraint(lessThanOrEqualToConstant: 280),
        ])
        window.contentView = root
        window.center()
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    @objc public func showSettingsAction(_ sender: Any?) {
        showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
    }
}
