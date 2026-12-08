import AppKit

/// File › New from Template… (approved 2026-12-08, canvas page 4a): a separate window, not a tab of the start window.
/// Title and search on top, category chips (and the app's own switches, such as LBL42's A4 sheets / label printer), a
/// grid of templates drawn in their true proportions on the desk colour, and Cancel / Create. A click selects a template,
/// a double-click or Create opens it as a new untitled document; the start window closes after that.
final class TemplatesWindowController: NSWindowController, NSSearchFieldDelegate, NSWindowDelegate {
    private let source: TemplateSource
    private let onCreated: () -> Void
    private let search = NSSearchField()
    private var grid: WelcomeCardGrid?
    private var cards: [WelcomeCard] = []
    private var chips: [ActionChip] = []
    private var category: String?

    init(app: Theme42.App, source: TemplateSource, onCreated: @escaping () -> Void) {
        self.source = source
        self.onCreated = onCreated
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 580),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.titlebarAppearsTransparent = true
        window.title = source.title
        window.minSize = NSSize(width: 640, height: 440)
        window.identifier = NSUserInterfaceItemIdentifier("Suite42Templates")
        window.setFrameAutosaveName("Suite42Templates")
        super.init(window: window)
        window.delegate = self
        build()
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    override func showWindow(_ sender: Any?) {
        if window?.isVisible != true { window?.center() }
        super.showWindow(sender)
        window?.makeFirstResponder(search)
    }

    private func build() {
        guard let window else { return }
        let title = NSTextField(labelWithString: source.title)
        title.font = .systemFont(ofSize: 14, weight: .bold)
        search.placeholderString = L("Search templates")
        search.setAccessibilityLabel(L("Search templates"))
        search.delegate = self
        search.sendsSearchStringImmediately = true
        search.translatesAutoresizingMaskIntoConstraints = false
        search.widthAnchor.constraint(equalToConstant: 200).isActive = true
        let topSpacer = NSView()
        topSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let top = NSStackView(views: [title, topSpacer, search])

        var rows: [NSView] = [top]
        var extra: NSButton?
        let content: NSView
        switch source {
        case .none:
            content = NSView()
        case .cards(_, let categories, let more, let make):
            if let more {
                let b = NSButton(title: more.title, target: more.target, action: more.action)
                b.controlSize = .large
                extra = b
            }
            cards = make()
            if !categories.isEmpty {
                let all = [L("All")] + categories
                chips = all.enumerated().map { i, name in
                    let chip = ActionChip(name) { [weak self] in self?.choose(category: i == 0 ? nil : name) }
                    chip.pill = false
                    chip.isOn = i == 0
                    return chip
                }
                let row = NSStackView(views: chips)
                row.spacing = 4
                rows.append(row)
            }
            let grid = WelcomeCardGrid(cards: cards, onPick: { [weak self] in self?.created() })
            grid.selectionMode = true
            self.grid = grid
            content = grid
        case .custom(_, let make):
            content = make { [weak self] in self?.created() }
            grid = Self.firstGrid(in: content)
            grid?.selectionMode = true
            search.isHidden = true
        }
        rows.append(content)

        let cancel = NSButton(title: L("Cancel"), target: self, action: #selector(cancelAction))
        cancel.keyEquivalent = "\u{1b}"
        let create = NSButton(title: L("Create"), target: self, action: #selector(createAction))
        create.keyEquivalent = "\r"
        create.bezelColor = .controlAccentColor
        for b in [cancel, create] { b.controlSize = .large }
        let bottomSpacer = NSView()
        bottomSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let bottom = NSStackView(views: (extra.map { [$0] } ?? []) + [bottomSpacer, cancel, create])
        bottom.spacing = 8
        rows.append(bottom)

        let stack = NSStackView(views: rows)
        stack.orientation = .vertical
        stack.alignment = .width
        stack.spacing = 12
        stack.edgeInsets = NSEdgeInsets(top: 10, left: 20, bottom: 18, right: 20)
        content.setContentHuggingPriority(.defaultLow, for: .vertical)
        content.setContentCompressionResistancePriority(.defaultLow, for: .vertical)
        stack.translatesAutoresizingMaskIntoConstraints = false
        let root = NSView()
        root.addSubview(stack)
        window.contentView = root
        // `.width` alignment only makes the rows equally wide: tie each to the stack so they span the window.
        for row in rows {
            row.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -(stack.edgeInsets.left + stack.edgeInsets.right)).isActive = true
        }
        // Under the title bar: its traffic lights share the row with the title.
        let guide = window.contentLayoutGuide as? NSLayoutGuide
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: guide?.topAnchor ?? root.topAnchor),
            stack.leadingAnchor.constraint(equalTo: root.leadingAnchor), stack.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            stack.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
        window.titleVisibility = .hidden
    }

    private static func firstGrid(in view: NSView) -> WelcomeCardGrid? {
        if let grid = view as? WelcomeCardGrid { return grid }
        for sub in view.subviews { if let hit = firstGrid(in: sub) { return hit } }
        return nil
    }

    private func choose(category name: String?) {
        category = name
        for chip in chips { chip.isOn = chip.title == (name ?? L("All")) }
        filter()
    }

    func controlTextDidChange(_ obj: Notification) { filter() }

    private func filter() {
        let query = search.stringValue.trimmingCharacters(in: .whitespaces)
        let shown = cards.filter { card in
            (category == nil || card.category == category)
                && (query.isEmpty || card.title.localizedCaseInsensitiveContains(query) || card.subtitle.localizedCaseInsensitiveContains(query))
        }
        grid?.set(cards: shown)
    }

    @objc private func cancelAction() { close() }

    @objc private func createAction() {
        guard let grid = grid ?? window?.contentView.flatMap(Self.firstGrid) else { return }
        if !grid.pickSelected() { NSSound.beep() }
    }

    private func created() {
        close()
        onCreated()
    }
}

// MARK: - Cards

/// One template: its preview (an image now or loaded later), a name, a line about it, an optional detail, and the
/// category it is listed under.
public final class WelcomeCard {
    public let title: String
    public let subtitle: String
    public let detail: String
    public let category: String?
    public var image: NSImage?
    /// Round previews (round stickers) are clipped to a circle.
    public let round: Bool
    public let action: () -> Void
    /// Loads the preview off the main thread; the card redraws when it arrives.
    public var load: ((@escaping (NSImage?) -> Void) -> Void)?

    public init(title: String, subtitle: String = "", detail: String = "", category: String? = nil, image: NSImage? = nil,
                round: Bool = false, load: ((@escaping (NSImage?) -> Void) -> Void)? = nil, action: @escaping () -> Void) {
        self.title = title
        self.subtitle = subtitle
        self.detail = detail
        self.category = category
        self.image = image
        self.round = round
        self.load = load
        self.action = action
    }
}

/// A grid of template cards, three columns in the standard window, scrolling when there are more. In selection mode a
/// click selects (the first card is selected at the start) and a double-click or `pickSelected()` opens it; otherwise a
/// click opens it at once.
public final class WelcomeCardGrid: NSScrollView {
    private let canvas = Canvas()
    private var views: [WelcomeCardView] = []
    private let onPick: () -> Void
    public var selectionMode = false { didSet { select(selectionMode ? views.first : nil) } }
    private var selected: WelcomeCardView?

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
            let v = WelcomeCardView(card: card)
            v.onClick = { [weak self, weak v] count in
                guard let self, let v else { return }
                if self.selectionMode && count < 2 { self.select(v) } else { self.open(v) }
            }
            canvas.addSubview(v)
            return v
        }
        select(selectionMode ? views.first : nil)
        needsLayout = true
    }

    private func select(_ view: WelcomeCardView?) {
        selected?.isSelected = false
        selected = view
        view?.isSelected = true
        if let view { canvas.scrollToVisible(view.frame) }
    }

    private func open(_ view: WelcomeCardView) {
        view.card.action()
        onPick()
    }

    /// Opens the selected card; false when none is selected.
    @discardableResult
    public func pickSelected() -> Bool {
        guard let selected else { return false }
        open(selected)
        return true
    }

    public var cardCount: Int { views.count }
    public func cardTitles() -> [String] { views.map(\.card.title) }

    public override func layout() {
        super.layout()
        let width = contentView.bounds.width
        let gap: CGFloat = 16, pad: CGFloat = 4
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

/// A template card: the preview on a desk-coloured stage (a white sheet in its true proportions, with a soft shadow),
/// then its name and description. The selected card has an accent ring.
final class WelcomeCardView: NSView {
    static let minWidth: CGFloat = 220
    static let height: CGFloat = 176
    private static let stage: CGFloat = 128
    override var isFlipped: Bool { true }
    let card: WelcomeCard
    var onClick: ((Int) -> Void)?
    var isSelected = false { didSet { needsDisplay = true; setAccessibilitySelected(isSelected) } }
    private var hovering = false { didSet { needsDisplay = true } }

    init(card: WelcomeCard) {
        self.card = card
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
        if bounds.contains(convert(event.locationInWindow, from: nil)) { onClick?(event.clickCount) }
    }
    override func accessibilityPerformPress() -> Bool { onClick?(2); return true }

    override func draw(_ dirtyRect: NSRect) {
        let stage = NSRect(x: 3, y: 3, width: bounds.width - 6, height: Self.stage)
        let stagePath = NSBezierPath(roundedRect: stage, xRadius: 9, yRadius: 9)
        Theme42.desk.setFill()
        stagePath.fill()
        if isSelected {
            NSColor.controlAccentColor.setStroke()
            stagePath.lineWidth = 3
        } else {
            (hovering ? NSColor.tertiaryLabelColor : NSColor.separatorColor).setStroke()
            stagePath.lineWidth = 1
        }
        stagePath.stroke()
        if let image = card.image, image.size.width > 0, image.size.height > 0 {
            let fit = min((stage.width - 40) / image.size.width, (stage.height - 24) / image.size.height)
            let size = NSSize(width: image.size.width * fit, height: image.size.height * fit)
            let r = NSRect(x: stage.midX - size.width / 2, y: stage.midY - size.height / 2, width: size.width, height: size.height).integral
            NSGraphicsContext.saveGraphicsState()
            let shadow = NSShadow()
            shadow.shadowColor = NSColor.black.withAlphaComponent(0.18)
            shadow.shadowBlurRadius = 3
            shadow.shadowOffset = NSSize(width: 0, height: -1)
            shadow.set()
            let outline = card.round ? NSBezierPath(ovalIn: r) : NSBezierPath(roundedRect: r, xRadius: 2, yRadius: 2)
            NSColor.white.setFill()
            outline.fill()
            NSGraphicsContext.restoreGraphicsState()
            NSGraphicsContext.saveGraphicsState()
            outline.addClip()
            image.draw(in: r, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: [.interpolation: NSImageInterpolation.high])
            NSGraphicsContext.restoreGraphicsState()
        }
        let p = NSMutableParagraphStyle()
        p.lineBreakMode = .byTruncatingTail
        let w = bounds.width - 6
        (card.title as NSString).draw(in: NSRect(x: 5, y: Self.stage + 12, width: w, height: 17),
                                      withAttributes: [.font: NSFont.systemFont(ofSize: 12.5, weight: .semibold), .foregroundColor: NSColor.labelColor, .paragraphStyle: p])
        let sub = card.detail.isEmpty ? card.subtitle : "\(card.subtitle) · \(card.detail)"
        (sub as NSString).draw(in: NSRect(x: 5, y: Self.stage + 30, width: w, height: 16),
                               withAttributes: [.font: NSFont.systemFont(ofSize: 11.5), .foregroundColor: NSColor.secondaryLabelColor, .paragraphStyle: p])
    }
}
