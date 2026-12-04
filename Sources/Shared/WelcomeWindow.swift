import AppKit

/// The start window every app shares (DESIGN.md, "Start window"): app identity and actions on the left, and on the
/// right two tabs, New (a blank file and the app's templates, or an app's own chooser) and Recent (searchable recent
/// files). It opens on Recent when there are recent files. An app with nothing to create (IMG42) passes `.none`
/// and shows Recent alone. The first action is the primary one (filled accent button); each action shows its menu
/// shortcut so the window also teaches the keyboard.
public final class WelcomeWindowController: NSWindowController, NSSearchFieldDelegate {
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

    /// What the New tab shows.
    public enum NewContent {
        /// No New tab: the window shows Recent only.
        case none
        /// A grid of cards: a blank-document card made from the first action, then these.
        case cards(() -> [WelcomeCard])
        /// The app's own view (LBL42's template chooser); `close` dismisses the window after a pick.
        case custom((_ close: @escaping () -> Void) -> NSView)
    }

    public static let recentLimit = 30
    private static let size = NSSize(width: 1040, height: 660)
    private static let sideWidth: CGFloat = 300

    private let app: Theme42.App
    private let actions: [Action]
    private let newContent: NewContent
    private let tabs = NSSegmentedControl()
    private let search = NSSearchField()
    private let recentTitle = NSTextField(labelWithString: L("Recent"))
    private let pane = NSView()
    private let recentScroll = NSScrollView()
    private let recentStack = FlippedStack()
    private var newView: NSView?

    public init(app: Theme42.App, tagline: String, actions: [Action], newContent: NewContent = .cards({ [] })) {
        self.app = app
        self.actions = actions
        self.newContent = newContent
        let window = NSWindow(contentRect: NSRect(origin: .zero, size: Self.size),
                              styleMask: [.titled, .closable, .miniaturizable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.title = app.name
        window.isMovableByWindowBackground = true
        window.standardWindowButton(.zoomButton)?.isHidden = true
        window.identifier = NSUserInterfaceItemIdentifier("Suite42Welcome")
        super.init(window: window)

        let side = makeSide(tagline: tagline)
        let main = makeMain()
        let root = NSView()
        for v in [side, main] { v.translatesAutoresizingMaskIntoConstraints = false; root.addSubview(v) }
        NSLayoutConstraint.activate([
            side.leadingAnchor.constraint(equalTo: root.leadingAnchor), side.topAnchor.constraint(equalTo: root.topAnchor),
            side.bottomAnchor.constraint(equalTo: root.bottomAnchor), side.widthAnchor.constraint(equalToConstant: Self.sideWidth),
            main.leadingAnchor.constraint(equalTo: side.trailingAnchor), main.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            main.topAnchor.constraint(equalTo: root.topAnchor), main.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
        window.contentView = root
        window.setContentSize(Self.size)
        window.center()
        reloadRecent()
        select(tab: hasNew && NSDocumentController.shared.recentDocumentURLs.isEmpty ? 0 : 1)
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    private var hasNew: Bool { if case .none = newContent { return false } else { return true } }

    public override func showWindow(_ sender: Any?) {
        reloadRecent()
        if hasNew, NSDocumentController.shared.recentDocumentURLs.isEmpty { select(tab: 0) }
        super.showWindow(sender)
    }

    // MARK: Left: identity, actions, language

    private func makeSide(tagline: String) -> NSView {
        let icon = NSImageView(image: NSApp.applicationIconImage ?? NSImage())
        icon.imageScaling = .scaleProportionallyUpOrDown
        icon.translatesAutoresizingMaskIntoConstraints = false
        icon.widthAnchor.constraint(equalToConstant: 84).isActive = true
        icon.heightAnchor.constraint(equalToConstant: 84).isActive = true
        let name = NSTextField(labelWithString: app.name)
        name.font = .systemFont(ofSize: 26, weight: .bold)
        let sub = NSTextField(wrappingLabelWithString: tagline)
        sub.font = .systemFont(ofSize: 13)
        sub.textColor = .secondaryLabelColor
        sub.preferredMaxLayoutWidth = Self.sideWidth - 48

        let actionButtons = actions.enumerated().map { WelcomeActionButton($0.element, primary: $0.offset == 0) }
        actionButtons.forEach { $0.widthAnchor.constraint(equalToConstant: Self.sideWidth - 48).isActive = true }
        let buttons = NSStackView(views: actionButtons)
        buttons.orientation = .vertical
        buttons.spacing = 8
        buttons.alignment = .width

        let languageLabel = NSTextField(labelWithString: L("Language"))
        languageLabel.font = .systemFont(ofSize: 12)
        languageLabel.textColor = .secondaryLabelColor
        let spacer = NSView()
        spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let language = NSStackView(views: [languageLabel, spacer, LanguagePicker()])
        language.spacing = 6
        let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? ""
        let ver = NSTextField(labelWithString: version.isEmpty ? "" : L("Version %@", version))
        ver.font = .systemFont(ofSize: 11)
        ver.textColor = .tertiaryLabelColor

        let stack = NSStackView(views: [icon, name, sub, buttons, NSView(), language, ver])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 6
        stack.setCustomSpacing(12, after: icon)
        stack.setCustomSpacing(2, after: name)
        stack.setCustomSpacing(22, after: sub)
        stack.edgeInsets = NSEdgeInsets(top: 52, left: 24, bottom: 18, right: 24)
        for v in [buttons, language] {
            v.translatesAutoresizingMaskIntoConstraints = false
            v.widthAnchor.constraint(equalToConstant: Self.sideWidth - 48).isActive = true
        }

        let background = NSVisualEffectView()
        background.material = .sidebar
        background.blendingMode = .behindWindow
        let divider = NSBox()
        divider.boxType = .separator
        for v in [stack, divider] { v.translatesAutoresizingMaskIntoConstraints = false; background.addSubview(v) }
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: background.leadingAnchor), stack.trailingAnchor.constraint(equalTo: background.trailingAnchor),
            stack.topAnchor.constraint(equalTo: background.topAnchor), stack.bottomAnchor.constraint(equalTo: background.bottomAnchor),
            divider.trailingAnchor.constraint(equalTo: background.trailingAnchor), divider.topAnchor.constraint(equalTo: background.topAnchor),
            divider.bottomAnchor.constraint(equalTo: background.bottomAnchor), divider.widthAnchor.constraint(equalToConstant: 1),
        ])
        return background
    }

    // MARK: Right: New and Recent

    private func makeMain() -> NSView {
        tabs.segmentCount = 2
        tabs.setLabel(L("New"), forSegment: 0)
        tabs.setLabel(L("Recent"), forSegment: 1)
        tabs.trackingMode = .selectOne
        tabs.segmentStyle = .automatic
        tabs.controlSize = .large
        tabs.setWidth(110, forSegment: 0)
        tabs.setWidth(110, forSegment: 1)
        tabs.target = self
        tabs.action = #selector(tabChanged)
        tabs.setAccessibilityLabel(L("Start window"))
        tabs.isHidden = !hasNew
        recentTitle.font = .systemFont(ofSize: 15, weight: .semibold)
        recentTitle.isHidden = hasNew
        search.placeholderString = L("Search recent files")
        search.delegate = self
        search.sendsSearchStringImmediately = true
        search.controlSize = .large
        search.setAccessibilityLabel(L("Search recent files"))
        let spacer = NSView()
        spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let header = NSStackView(views: [tabs, recentTitle, spacer, search])
        header.spacing = 12
        search.translatesAutoresizingMaskIntoConstraints = false
        search.widthAnchor.constraint(equalToConstant: 240).isActive = true

        recentStack.orientation = .vertical
        recentStack.alignment = .width
        recentStack.spacing = 0
        recentScroll.drawsBackground = false
        recentScroll.hasVerticalScroller = true
        recentScroll.autohidesScrollers = true
        recentScroll.documentView = recentStack
        recentStack.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            recentStack.leadingAnchor.constraint(equalTo: recentScroll.contentView.leadingAnchor),
            recentStack.trailingAnchor.constraint(equalTo: recentScroll.contentView.trailingAnchor),
            recentStack.topAnchor.constraint(equalTo: recentScroll.contentView.topAnchor),
        ])

        let main = NSView()
        for v in [header, pane] { v.translatesAutoresizingMaskIntoConstraints = false; main.addSubview(v) }
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: main.topAnchor, constant: 40),
            header.leadingAnchor.constraint(equalTo: main.leadingAnchor, constant: 28),
            header.trailingAnchor.constraint(equalTo: main.trailingAnchor, constant: -28),
            header.heightAnchor.constraint(equalToConstant: 30),
            pane.topAnchor.constraint(equalTo: header.bottomAnchor, constant: 16),
            pane.leadingAnchor.constraint(equalTo: main.leadingAnchor, constant: 20),
            pane.trailingAnchor.constraint(equalTo: main.trailingAnchor, constant: -20),
            pane.bottomAnchor.constraint(equalTo: main.bottomAnchor, constant: -16),
        ])
        return main
    }

    @objc private func tabChanged() { select(tab: tabs.selectedSegment) }

    /// 0 = New, 1 = Recent.
    public func select(tab: Int) {
        let showNew = hasNew && tab == 0
        tabs.selectedSegment = showNew ? 0 : 1
        search.isHidden = showNew
        pane.subviews.forEach { $0.removeFromSuperview() }
        let content: NSView = showNew ? makeNewView() : recentScroll
        content.translatesAutoresizingMaskIntoConstraints = false
        pane.addSubview(content)
        NSLayoutConstraint.activate([
            content.leadingAnchor.constraint(equalTo: pane.leadingAnchor), content.trailingAnchor.constraint(equalTo: pane.trailingAnchor),
            content.topAnchor.constraint(equalTo: pane.topAnchor), content.bottomAnchor.constraint(equalTo: pane.bottomAnchor),
        ])
        if !showNew { window?.makeFirstResponder(search) }
    }

    private func makeNewView() -> NSView {
        if let newView { return newView }
        let close: () -> Void = { [weak self] in self?.close() }
        let view: NSView
        switch newContent {
        case .none:
            view = NSView()
        case .custom(let make):
            view = make(close)
        case .cards(let make):
            let first = actions.first
            let blank = WelcomeCard(title: first?.title ?? L("New"), subtitle: L("Start with an empty file"),
                                    image: Theme42.symbol("plus", size: 34, weight: .light), symbolTint: app.accent) {
                if let first { NSApp.sendAction(first.action, to: nil, from: nil) }
            }
            view = WelcomeCardGrid(cards: [blank] + make(), onPick: close)
        }
        newView = view
        return view
    }

    public func controlTextDidChange(_ obj: Notification) { reloadRecent() }

    private func reloadRecent() {
        recentStack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let all = NSDocumentController.shared.recentDocumentURLs
        #if APP_STORE
        SecurityScopedRecents.remember(all)
        #endif
        let query = search.stringValue.trimmingCharacters(in: .whitespaces)
        let urls = all.filter { query.isEmpty || $0.lastPathComponent.localizedCaseInsensitiveContains(query) }.prefix(Self.recentLimit)
        if urls.isEmpty {
            let empty = NSTextField(labelWithString: query.isEmpty ? L("No recent documents") : L("Nothing found"))
            empty.textColor = .tertiaryLabelColor
            let box = NSStackView(views: [empty])
            box.edgeInsets = NSEdgeInsets(top: 8, left: 8, bottom: 8, right: 8)
            recentStack.addArrangedSubview(box)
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
        }
    }
}

private final class FlippedStack: NSStackView {
    override var isFlipped: Bool { true }
}

// MARK: - Cards

/// One card of the New tab: a preview (an image loaded now or later), a title, a line about it and an optional detail.
public final class WelcomeCard {
    public let title: String
    public let subtitle: String
    public let detail: String
    public var image: NSImage?
    /// A template symbol drawn in this colour instead of a picture (the blank card).
    public let symbolTint: NSColor?
    /// Round previews (round stickers) are clipped to a circle.
    public let round: Bool
    public let action: () -> Void
    /// Loads the preview off the main thread; the card redraws when it arrives.
    public var load: ((@escaping (NSImage?) -> Void) -> Void)?

    public init(title: String, subtitle: String = "", detail: String = "", image: NSImage? = nil, symbolTint: NSColor? = nil,
                round: Bool = false, load: ((@escaping (NSImage?) -> Void) -> Void)? = nil, action: @escaping () -> Void) {
        self.title = title
        self.subtitle = subtitle
        self.detail = detail
        self.image = image
        self.symbolTint = symbolTint
        self.round = round
        self.load = load
        self.action = action
    }
}

/// The New tab's grid of cards (four columns in the standard window), scrolling when there are more.
public final class WelcomeCardGrid: NSScrollView {
    private let canvas = Canvas()
    private var views: [WelcomeCardView] = []
    private let onPick: () -> Void

    public init(cards: [WelcomeCard], onPick: @escaping () -> Void) {
        self.onPick = onPick
        super.init(frame: .zero)
        drawsBackground = false
        hasVerticalScroller = true
        autohidesScrollers = true
        documentView = canvas
        set(cards: cards)
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    public func set(cards: [WelcomeCard]) {
        views.forEach { $0.removeFromSuperview() }
        views = cards.map { card in
            let v = WelcomeCardView(card: card) { [weak self] in card.action(); self?.onPick() }
            canvas.addSubview(v)
            return v
        }
        needsLayout = true
    }

    public var cardCount: Int { views.count }
    public func cardTitles() -> [String] { views.map(\.card.title) }

    public override func layout() {
        super.layout()
        let width = contentView.bounds.width
        let gap: CGFloat = 16, pad: CGFloat = 8
        let columns = max(1, Int((width - 2 * pad + gap) / (WelcomeCardView.minWidth + gap)))
        let w = floor((width - 2 * pad - CGFloat(columns - 1) * gap) / CGFloat(columns))
        for (i, v) in views.enumerated() {
            v.frame = NSRect(x: pad + CGFloat(i % columns) * (w + gap), y: pad + CGFloat(i / columns) * (WelcomeCardView.height + gap),
                             width: w, height: WelcomeCardView.height)
        }
        let rows = (views.count + columns - 1) / columns
        canvas.frame = NSRect(x: 0, y: 0, width: width, height: max(contentView.bounds.height, pad * 2 + CGFloat(rows) * (WelcomeCardView.height + gap)))
    }

    private final class Canvas: NSView { override var isFlipped: Bool { true } }
}

final class WelcomeCardView: NSView {
    static let minWidth: CGFloat = 160
    static let height: CGFloat = 214
    override var isFlipped: Bool { true }
    let card: WelcomeCard
    private let pick: () -> Void
    private var hovering = false { didSet { needsDisplay = true } }

    init(card: WelcomeCard, pick: @escaping () -> Void) {
        self.card = card
        self.pick = pick
        super.init(frame: .zero)
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel(card.title)
        if !card.subtitle.isEmpty { setAccessibilityHelp(card.subtitle) }
        toolTip = card.subtitle.isEmpty ? nil : card.subtitle
        if card.image == nil, let load = card.load {
            load { [weak self] image in
                DispatchQueue.main.async { card.image = image; self?.needsDisplay = true }
            }
        }
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    override func updateTrackingAreas() {
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self))
    }
    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }
    override func mouseUp(with event: NSEvent) {
        if bounds.contains(convert(event.locationInWindow, from: nil)) { pick() }
    }
    override func accessibilityPerformPress() -> Bool { pick(); return true }

    override func draw(_ dirtyRect: NSRect) {
        let stage = NSRect(x: 0, y: 0, width: bounds.width, height: 128)
        let stagePath = NSBezierPath(roundedRect: stage, xRadius: 10, yRadius: 10)
        NSColor.labelColor.withAlphaComponent(hovering ? 0.09 : 0.05).setFill()
        stagePath.fill()
        if hovering {
            NSColor.controlAccentColor.setStroke()
            stagePath.lineWidth = 2
            stagePath.stroke()
        }
        if let image = card.image {
            if let tint = card.symbolTint {
                let s = image.size
                let r = NSRect(x: stage.midX - s.width / 2, y: stage.midY - s.height / 2, width: s.width, height: s.height)
                let tinted = NSImage(size: s, flipped: false) { rect in
                    image.draw(in: rect)
                    tint.set()
                    rect.fill(using: .sourceAtop)
                    return true
                }
                tinted.draw(in: r)
            } else {
                let fit = min((stage.width - 28) / image.size.width, (stage.height - 24) / image.size.height, 1.4)
                let size = NSSize(width: image.size.width * fit, height: image.size.height * fit)
                let r = NSRect(x: stage.midX - size.width / 2, y: stage.midY - size.height / 2, width: size.width, height: size.height)
                NSGraphicsContext.saveGraphicsState()
                let shadow = NSShadow()
                shadow.shadowColor = NSColor.black.withAlphaComponent(0.2)
                shadow.shadowBlurRadius = 6
                shadow.shadowOffset = NSSize(width: 0, height: -2)
                shadow.set()
                let outline = card.round ? NSBezierPath(ovalIn: r) : NSBezierPath(roundedRect: r, xRadius: 3, yRadius: 3)
                NSColor.white.setFill()
                outline.fill()
                NSGraphicsContext.restoreGraphicsState()
                NSGraphicsContext.saveGraphicsState()
                outline.addClip()
                image.draw(in: r, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: [.interpolation: NSImageInterpolation.high])
                NSGraphicsContext.restoreGraphicsState()
            }
        }
        let p = NSMutableParagraphStyle()
        p.lineBreakMode = .byTruncatingTail
        let w = bounds.width - 4
        (card.title as NSString).draw(in: NSRect(x: 2, y: 136, width: w, height: 18),
                                      withAttributes: [.font: NSFont.systemFont(ofSize: 13, weight: .semibold), .foregroundColor: NSColor.labelColor, .paragraphStyle: p])
        (card.subtitle as NSString).draw(with: NSRect(x: 2, y: 156, width: w, height: 32), options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine],
                                         attributes: [.font: NSFont.systemFont(ofSize: 11.5), .foregroundColor: NSColor.secondaryLabelColor])
        (card.detail as NSString).draw(in: NSRect(x: 2, y: 192, width: w, height: 16),
                                       withAttributes: [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: NSColor.tertiaryLabelColor, .paragraphStyle: p])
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
