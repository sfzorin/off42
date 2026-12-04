import AppKit

/// Start window shown when no document is open: app identity and actions on the left, recent files on the right.
/// The first action is the primary one (filled accent button); each action shows its menu shortcut so the window
/// also teaches the keyboard.
public final class WelcomeWindowController: NSWindowController {
    public struct Action {
        public let title: String
        public let symbol: String
        public let action: Selector
        public init(_ title: String, symbol: String, action: Selector) {
            self.title = title
            self.symbol = symbol
            self.action = action
        }
    }

    private let recentStack = NSStackView()
    private static let recentWidth: CGFloat = 420
    private static let height: CGFloat = 470

    public init(app: Theme42.App, tagline: String, actions: [Action]) {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 760, height: Self.height),
                              styleMask: [.titled, .closable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.isMovableByWindowBackground = true
        window.standardWindowButton(.miniaturizeButton)?.isHidden = true
        window.standardWindowButton(.zoomButton)?.isHidden = true
        super.init(window: window)

        // Left: identity, actions, language
        let icon = NSImageView(image: NSApp.applicationIconImage ?? NSImage())
        icon.translatesAutoresizingMaskIntoConstraints = false
        icon.widthAnchor.constraint(equalToConstant: 112).isActive = true
        icon.heightAnchor.constraint(equalToConstant: 112).isActive = true

        let name = NSTextField(labelWithString: app.name)
        name.font = .systemFont(ofSize: 26, weight: .bold)
        let sub = NSTextField(wrappingLabelWithString: tagline)
        sub.font = .systemFont(ofSize: 13)
        sub.textColor = .secondaryLabelColor
        sub.alignment = .center
        let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? ""
        let ver = NSTextField(labelWithString: version.isEmpty ? "" : L("Version %@", version))
        ver.font = .systemFont(ofSize: 11)
        ver.textColor = .tertiaryLabelColor

        let actionButtons = actions.enumerated().map { WelcomeActionButton($0.element, primary: $0.offset == 0) }
        // Translations can be much longer than English: every action gets the widest natural width.
        let actionWidth = ceil(max(236, actionButtons.map(\.naturalWidth).max() ?? 236))
        actionButtons.forEach { $0.widthAnchor.constraint(equalToConstant: actionWidth).isActive = true }
        let buttons = NSStackView(views: actionButtons)
        buttons.orientation = .vertical
        buttons.spacing = 8

        let languageLabel = NSTextField(labelWithString: L("Language"))
        languageLabel.font = .systemFont(ofSize: 12)
        languageLabel.textColor = .secondaryLabelColor
        let spacer = NSView()
        spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let language = NSStackView(views: [languageLabel, spacer, LanguagePicker()])
        language.spacing = 6
        language.translatesAutoresizingMaskIntoConstraints = false
        language.widthAnchor.constraint(equalToConstant: actionWidth).isActive = true

        let left = NSStackView(views: [icon, name, sub, ver, buttons, NSView(), language])
        left.orientation = .vertical
        left.alignment = .centerX
        left.spacing = 6
        left.setCustomSpacing(12, after: icon)
        left.setCustomSpacing(4, after: name)
        left.setCustomSpacing(26, after: ver)
        left.edgeInsets = NSEdgeInsets(top: 46, left: 28, bottom: 20, right: 28)
        let leftWidth = ceil(max(300, actionWidth + 56))
        sub.preferredMaxLayoutWidth = leftWidth - 56

        let leftBackground = NSVisualEffectView()
        leftBackground.material = .sidebar
        leftBackground.blendingMode = .behindWindow
        left.translatesAutoresizingMaskIntoConstraints = false
        leftBackground.addSubview(left)
        let divider = NSBox()
        divider.boxType = .separator
        divider.translatesAutoresizingMaskIntoConstraints = false
        leftBackground.addSubview(divider)
        NSLayoutConstraint.activate([
            left.leadingAnchor.constraint(equalTo: leftBackground.leadingAnchor),
            left.trailingAnchor.constraint(equalTo: leftBackground.trailingAnchor),
            left.topAnchor.constraint(equalTo: leftBackground.topAnchor),
            left.bottomAnchor.constraint(equalTo: leftBackground.bottomAnchor),
            divider.trailingAnchor.constraint(equalTo: leftBackground.trailingAnchor),
            divider.topAnchor.constraint(equalTo: leftBackground.topAnchor),
            divider.bottomAnchor.constraint(equalTo: leftBackground.bottomAnchor),
            divider.widthAnchor.constraint(equalToConstant: 1),
        ])

        // Right: recent documents
        let header = NSTextField(labelWithString: L("Recent"))
        header.font = .systemFont(ofSize: 17, weight: .bold)
        recentStack.orientation = .vertical
        recentStack.alignment = .leading
        recentStack.spacing = 0
        let right = NSStackView(views: [header, recentStack])
        right.orientation = .vertical
        right.alignment = .leading
        right.spacing = 10
        right.edgeInsets = NSEdgeInsets(top: 40, left: 28, bottom: 20, right: 28)
        right.translatesAutoresizingMaskIntoConstraints = false
        let rightContainer = NSView()
        rightContainer.addSubview(right)
        NSLayoutConstraint.activate([
            right.leadingAnchor.constraint(equalTo: rightContainer.leadingAnchor),
            right.trailingAnchor.constraint(equalTo: rightContainer.trailingAnchor),
            right.topAnchor.constraint(equalTo: rightContainer.topAnchor),
            recentStack.widthAnchor.constraint(equalToConstant: Self.recentWidth - 56),
        ])

        let root = NSStackView(views: [leftBackground, rightContainer])
        root.spacing = 0
        root.distribution = .fill
        root.alignment = .top
        leftBackground.translatesAutoresizingMaskIntoConstraints = false
        rightContainer.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            leftBackground.widthAnchor.constraint(equalToConstant: leftWidth),
            leftBackground.heightAnchor.constraint(equalTo: root.heightAnchor),
            rightContainer.heightAnchor.constraint(equalTo: root.heightAnchor),
            rightContainer.widthAnchor.constraint(equalToConstant: Self.recentWidth),
        ])
        window.contentView = root
        window.setContentSize(NSSize(width: leftWidth + Self.recentWidth, height: Self.height))
        window.center()
        reloadRecent()
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    public override func showWindow(_ sender: Any?) {
        reloadRecent()
        super.showWindow(sender)
    }

    private func reloadRecent() {
        recentStack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let urls = NSDocumentController.shared.recentDocumentURLs.prefix(7)
        #if APP_STORE
        SecurityScopedRecents.remember(NSDocumentController.shared.recentDocumentURLs)
        #endif
        if urls.isEmpty {
            let empty = NSTextField(labelWithString: L("No recent documents"))
            empty.textColor = .tertiaryLabelColor
            recentStack.addArrangedSubview(empty)
        }
        for (i, url) in urls.enumerated() {
            let row = RecentRow(url: url, separator: i < urls.count - 1) { [weak self] in
                #if APP_STORE
                SecurityScopedRecents.beginAccess(url)
                #endif
                NSDocumentController.shared.openDocument(withContentsOf: url, display: true) { _, _, error in
                    if let error { NSApp.presentError(error) } else { self?.close() }
                }
            }
            recentStack.addArrangedSubview(row)
            row.widthAnchor.constraint(equalTo: recentStack.widthAnchor).isActive = true
        }
    }
}

// MARK: - Action button

/// Rounded action with an icon, a title and the menu shortcut on the right; the primary one is filled with the accent.
private final class WelcomeActionButton: NSButton {
    private let primary: Bool
    private let titleLabel: NSTextField
    private let shortcutLabel: NSTextField
    private let iconView: NSImageView
    private var hovering = false { didSet { needsDisplay = true } }
    private var pressed = false { didSet { needsDisplay = true } }

    init(_ action: WelcomeWindowController.Action, primary: Bool) {
        self.primary = primary
        titleLabel = NSTextField(labelWithString: action.title)
        shortcutLabel = NSTextField(labelWithString: Self.shortcut(for: action.action) ?? "")
        iconView = NSImageView(image: Theme42.symbol(action.symbol, size: 14) ?? NSImage())
        super.init(frame: .zero)
        title = ""
        isBordered = false
        target = nil
        self.action = action.action
        setAccessibilityLabel(action.title)
        if primary { keyEquivalent = "\r" }
        wantsLayer = true

        let fg: NSColor = primary ? .white : .labelColor
        titleLabel.font = .systemFont(ofSize: 14, weight: primary ? .semibold : .regular)
        titleLabel.textColor = fg
        shortcutLabel.font = .systemFont(ofSize: 12)
        shortcutLabel.textColor = primary ? NSColor.white.withAlphaComponent(0.75) : .tertiaryLabelColor
        iconView.contentTintColor = primary ? .white : .controlAccentColor
        iconView.translatesAutoresizingMaskIntoConstraints = false
        iconView.widthAnchor.constraint(equalToConstant: 20).isActive = true
        let spacer = NSView()
        spacer.setContentHuggingPriority(.init(1), for: .horizontal)
        let row = NSStackView(views: [iconView, titleLabel, spacer, shortcutLabel])
        row.spacing = 8
        row.edgeInsets = NSEdgeInsets(top: 0, left: 10, bottom: 0, right: 12)
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: leadingAnchor), row.trailingAnchor.constraint(equalTo: trailingAnchor),
            row.centerYAnchor.constraint(equalTo: centerYAnchor),
            heightAnchor.constraint(equalToConstant: 36),
        ])
        translatesAutoresizingMaskIntoConstraints = false
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    var naturalWidth: CGFloat {
        10 + 20 + 8 + titleLabel.intrinsicContentSize.width + 24 + shortcutLabel.intrinsicContentSize.width + 12
    }

    override var wantsUpdateLayer: Bool { true }

    override func updateLayer() {
        layer?.cornerRadius = 9
        effectiveAppearance.performAsCurrentDrawingAppearance {
            let color: NSColor
            if primary {
                color = pressed ? NSColor.controlAccentColor.blended(withFraction: 0.2, of: .black) ?? .controlAccentColor : .controlAccentColor
            } else {
                color = NSColor.labelColor.withAlphaComponent(pressed ? 0.16 : hovering ? 0.11 : 0.07)
            }
            layer?.backgroundColor = color.cgColor
        }
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    override func mouseDown(with event: NSEvent) {
        pressed = true
        super.mouseDown(with: event)   // tracks until mouse-up and sends the action
        pressed = false
    }

    /// The menu-bar shortcut for an action (e.g. "⌘N"), so the welcome window shows what the keyboard does.
    static func shortcut(for action: Selector) -> String? {
        func find(_ menu: NSMenu?) -> NSMenuItem? {
            for item in menu?.items ?? [] {
                if item.action == action, !item.keyEquivalent.isEmpty { return item }
                if let hit = find(item.submenu) { return hit }
            }
            return nil
        }
        guard let item = find(NSApp.mainMenu) else { return nil }
        let m = item.keyEquivalentModifierMask
        var s = ""
        if m.contains(.control) { s += "⌃" }
        if m.contains(.option) { s += "⌥" }
        if m.contains(.shift) || item.keyEquivalent != item.keyEquivalent.lowercased() { s += "⇧" }
        if m.contains(.command) { s += "⌘" }
        return s + item.keyEquivalent.uppercased()
    }
}

// MARK: - Recent row

/// The hover and press highlight fills the whole row, as on the action buttons. The `.accessoryBarAction` bezel it
/// replaces kept the control's standard height and drew a short outline across the middle of the 48 pt row.
private final class RecentRow: NSButton {
    private let onClick: () -> Void
    private var hovering = false { didSet { needsDisplay = true } }
    private var pressed = false { didSet { needsDisplay = true } }

    init(url: URL, separator: Bool, onClick: @escaping () -> Void) {
        self.onClick = onClick
        super.init(frame: .zero)
        title = ""
        isBordered = false
        wantsLayer = true
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
        target = self
        action = #selector(clicked)
        toolTip = url.path
        setAccessibilityLabel(url.lastPathComponent)

        let icon = NSImageView(image: NSWorkspace.shared.icon(forFile: url.path))
        icon.translatesAutoresizingMaskIntoConstraints = false
        icon.widthAnchor.constraint(equalToConstant: 30).isActive = true
        icon.heightAnchor.constraint(equalToConstant: 30).isActive = true
        let name = NSTextField(labelWithString: url.lastPathComponent)
        name.font = .systemFont(ofSize: 13, weight: .medium)
        name.lineBreakMode = .byTruncatingMiddle
        name.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let folder = NSTextField(labelWithString: Self.folderText(url))
        folder.font = .systemFont(ofSize: 12)
        folder.textColor = .secondaryLabelColor
        folder.lineBreakMode = .byTruncatingHead
        folder.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let text = NSStackView(views: [name, folder])
        text.orientation = .vertical
        text.alignment = .leading
        text.spacing = 1
        text.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let date = NSTextField(labelWithString: Self.dateText(url))
        date.font = .systemFont(ofSize: 12)
        date.textColor = .secondaryLabelColor
        date.setContentCompressionResistancePriority(.required, for: .horizontal)
        date.setContentHuggingPriority(.required, for: .horizontal)
        let row = NSStackView(views: [icon, text, date])
        row.spacing = 10
        row.edgeInsets = NSEdgeInsets(top: 0, left: 6, bottom: 0, right: 8)
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: leadingAnchor),
            row.trailingAnchor.constraint(equalTo: trailingAnchor),
            row.centerYAnchor.constraint(equalTo: centerYAnchor),
            heightAnchor.constraint(equalToConstant: 48),
        ])
        if separator {
            let line = NSBox()
            line.boxType = .separator
            line.translatesAutoresizingMaskIntoConstraints = false
            addSubview(line)
            NSLayoutConstraint.activate([
                line.leadingAnchor.constraint(equalTo: text.leadingAnchor), line.trailingAnchor.constraint(equalTo: trailingAnchor),
                line.bottomAnchor.constraint(equalTo: bottomAnchor), line.heightAnchor.constraint(equalToConstant: 1),
            ])
        }
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    @objc private func clicked() { onClick() }

    override var wantsUpdateLayer: Bool { true }

    override func updateLayer() {
        layer?.cornerRadius = 8
        effectiveAppearance.performAsCurrentDrawingAppearance {
            let alpha: CGFloat = pressed ? 0.14 : hovering ? 0.08 : 0
            layer?.backgroundColor = NSColor.labelColor.withAlphaComponent(alpha).cgColor
        }
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    override func mouseDown(with event: NSEvent) {
        pressed = true
        super.mouseDown(with: event)   // tracks until mouse-up and sends the action
        pressed = false
    }

    /// The keyboard focus ring follows the same rounded row.
    override func drawFocusRingMask() { NSBezierPath(roundedRect: bounds, xRadius: 8, yRadius: 8).fill() }
    override var focusRingMaskBounds: NSRect { bounds }

    /// "Documents › Clients" under the home folder (localized Finder names), otherwise the abbreviated path.
    static func folderText(_ url: URL) -> String {
        let dir = url.deletingLastPathComponent().standardizedFileURL
        let home = FileManager.default.homeDirectoryForCurrentUser.standardizedFileURL.pathComponents
        let parts = dir.pathComponents
        guard parts.count > home.count, Array(parts.prefix(home.count)) == home else {
            return (dir.path as NSString).abbreviatingWithTildeInPath
        }
        var names: [String] = []
        var path = URL(fileURLWithPath: home.joined(separator: "/").replacingOccurrences(of: "//", with: "/"))
        for p in parts.dropFirst(home.count) {
            path.appendPathComponent(p)
            names.append(FileManager.default.displayName(atPath: path.path))
        }
        return (names.count > 3 ? ["…"] + names.suffix(3) : names).joined(separator: " › ")
    }

    /// Modification date: "Today, 10:42", "Yesterday" or "28 Nov 2026", in the app's language.
    static func dateText(_ url: URL) -> String {
        guard let date = try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate else { return "" }
        let f = DateFormatter()
        f.locale = Locale(identifier: Language.current.rawValue)
        f.doesRelativeDateFormatting = true
        f.dateStyle = .medium
        f.timeStyle = Calendar.current.isDateInToday(date) ? .short : .none
        return f.string(from: date)
    }
}
