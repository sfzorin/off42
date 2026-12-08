import AppKit
import NaturalLanguage
import Shared

/// The navigator on the left of the pages (approved 2026-12-08): Outline (headings and the document's other parts),
/// Pages (thumbnails) and Bookmarks. The inspector on the right holds Text, Paragraph and Document.
final class DocNavigatorSidebar: NSView {
    enum Page: Int { case outline, pages, bookmarks }
    static let width: CGFloat = 220

    let tabs = InspectorTabs([L("Outline"), L("Pages"), L("Bookmarks")])
    let outline: NavigatorPanel
    let pages: PageThumbnailsPanel
    let bookmarks: BookmarksPanel
    private(set) var page: Page = .outline

    init(editor: DocWindowController) {
        outline = NavigatorPanel(editor: editor)
        pages = PageThumbnailsPanel(editor: editor)
        bookmarks = BookmarksPanel(editor: editor)
        super.init(frame: .zero)
        identifier = NSUserInterfaceItemIdentifier("DOC42.navigator")
        tabs.onChange = { [weak self] i in
            self?.show(Page(rawValue: i) ?? .outline)
            UserDefaults.standard.set(i, forKey: "doc.navigatorTab")
        }
        let below = tabs.pin(in: self, below: topAnchor)
        for v in [outline, pages, bookmarks] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            addSubview(v)
            NSLayoutConstraint.activate([
                v.topAnchor.constraint(equalTo: below, constant: 8),
                v.leadingAnchor.constraint(equalTo: leadingAnchor),
                v.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -1),
                v.bottomAnchor.constraint(equalTo: bottomAnchor),
            ])
        }
        show(Page(rawValue: UserDefaults.standard.integer(forKey: "doc.navigatorTab")) ?? .outline)
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.windowBackgroundColor.setFill()
        bounds.fill()
        NSColor.separatorColor.setFill()
        NSRect(x: bounds.width - 1, y: 0, width: 1, height: bounds.height).fill()
    }

    func show(_ p: Page) {
        page = p
        tabs.selectedSegment = p.rawValue
        outline.isHidden = p != .outline
        pages.isHidden = p != .pages
        bookmarks.isHidden = p != .bookmarks
        reload()
    }

    func reload() {
        guard !isHidden else { return }
        switch page {
        case .outline: outline.reload()
        case .pages: pages.reload()
        case .bookmarks: bookmarks.reload()
        }
    }

    /// After edits: the visible tab refreshes a moment later.
    func scheduleReload() {
        guard !isHidden else { return }
        switch page {
        case .outline: outline.scheduleReload()
        case .pages: pages.scheduleReload()
        case .bookmarks: bookmarks.scheduleReload()
        }
    }
}

/// Thumbnails of the laid-out pages; a click goes to the page.
final class PageThumbnailsPanel: NSView {
    private weak var editor: DocWindowController?
    private let stack = NSStackView()
    private var scheduled = false

    init(editor: DocWindowController) {
        self.editor = editor
        super.init(frame: .zero)
        stack.orientation = .vertical
        stack.alignment = .centerX
        stack.spacing = 12
        stack.edgeInsets = NSEdgeInsets(top: 4, left: 0, bottom: 16, right: 0)
        let flipped = FlippedView()
        flipped.translatesAutoresizingMaskIntoConstraints = false
        stack.translatesAutoresizingMaskIntoConstraints = false
        flipped.addSubview(stack)
        let scroll = NSScrollView()
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.documentView = flipped
        scroll.translatesAutoresizingMaskIntoConstraints = false
        addSubview(scroll)
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: topAnchor), scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor), scroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            flipped.widthAnchor.constraint(equalTo: scroll.contentView.widthAnchor),
            stack.topAnchor.constraint(equalTo: flipped.topAnchor), stack.bottomAnchor.constraint(equalTo: flipped.bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: flipped.leadingAnchor), stack.trailingAnchor.constraint(equalTo: flipped.trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    func scheduleReload() {
        guard !isHidden, !scheduled else { return }
        scheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) { [weak self] in
            self?.scheduled = false
            self?.reload()
        }
    }

    func reload() {
        guard let editor, !isHidden else { return }
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let current = editor.paged.pageNumber(at: editor.textView.selectedRange().location)
        for (i, card) in editor.paged.cards.prefix(200).enumerated() {
            let width: CGFloat = 132
            let height = width * card.bounds.height / max(1, card.bounds.width)
            let image = NSImage(size: NSSize(width: width, height: height))
            if let rep = card.bitmapImageRepForCachingDisplay(in: card.bounds) {
                card.cacheDisplay(in: card.bounds, to: rep)
                image.lockFocus()
                rep.draw(in: NSRect(x: 0, y: 0, width: width, height: height))
                image.unlockFocus()
            }
            let button = NSButton(image: image, target: self, action: #selector(open(_:)))
            button.isBordered = false
            button.imageScaling = .scaleProportionallyDown
            button.tag = i
            button.wantsLayer = true
            button.layer?.borderWidth = i + 1 == current ? 3 : 0.5
            button.layer?.borderColor = (i + 1 == current ? NSColor.controlAccentColor : NSColor.separatorColor).cgColor
            button.layer?.cornerRadius = 2
            button.setAccessibilityLabel(L("Page %d", i + 1))
            button.translatesAutoresizingMaskIntoConstraints = false
            button.widthAnchor.constraint(equalToConstant: width).isActive = true
            button.heightAnchor.constraint(equalToConstant: height).isActive = true
            let number = NSTextField(labelWithString: "\(i + 1)")
            number.font = .systemFont(ofSize: 11)
            number.textColor = .secondaryLabelColor
            let item = NSStackView(views: [button, number])
            item.orientation = .vertical
            item.spacing = 4
            stack.addArrangedSubview(item)
        }
    }

    @objc private func open(_ sender: NSButton) {
        guard let editor, editor.paged.cards.indices.contains(sender.tag) else { return }
        editor.jump(to: NSRange(location: editor.paged.cards[sender.tag].characterStart, length: 0))
        reload()
    }
}

/// The document's bookmarks; a click goes to one.
final class BookmarksPanel: NSView, NSTableViewDataSource, NSTableViewDelegate {
    private weak var editor: DocWindowController?
    private let table = NSTableView()
    private let empty = NSTextField(wrappingLabelWithString: L("No bookmarks. Insert › Bookmark… adds one at the cursor."))
    private var rows: [NavItem] = []
    private var scheduled = false

    init(editor: DocWindowController) {
        self.editor = editor
        super.init(frame: .zero)
        let column = NSTableColumn(identifier: .init("bookmark"))
        table.addTableColumn(column)
        table.headerView = nil
        table.style = .sourceList
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.action = #selector(clicked)
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        empty.font = .systemFont(ofSize: 12)
        empty.textColor = .secondaryLabelColor
        empty.alignment = .center
        for v in [scroll, empty] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            addSubview(v)
        }
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: topAnchor), scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor), scroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            empty.topAnchor.constraint(equalTo: topAnchor, constant: 24),
            empty.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 16),
            empty.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -16),
        ])
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    func scheduleReload() {
        guard !isHidden, !scheduled else { return }
        scheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [weak self] in
            self?.scheduled = false
            self?.reload()
        }
    }

    func reload() {
        guard let editor, let storage = editor.textView.textStorage else { return }
        rows = NavigatorPanel.items(storage, sheet: editor.doc?.styles).first { $0.title == L("Bookmarks") }?.children ?? []
        table.reloadData()
        empty.isHidden = !rows.isEmpty
    }

    func numberOfRows(in tableView: NSTableView) -> Int { rows.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let field = NSTextField(labelWithString: rows[row].title)
        field.lineBreakMode = .byTruncatingTail
        field.font = .systemFont(ofSize: 12)
        return field
    }

    @objc private func clicked() {
        guard rows.indices.contains(table.clickedRow) else { return }
        editor?.jump(to: rows[table.clickedRow].range)
    }
}

final class FlippedView: NSView { override var isFlipped: Bool { true } }

// MARK: - Panels, document setup and proofing language

extension DocWindowController {
    /// Opens or closes the navigator on the left.
    @objc func toggleNavigatorAction(_ sender: Any?) {
        setNavigator(shown: navigatorSide.isHidden)
        UserDefaults.standard.set(!navigatorSide.isHidden, forKey: "doc.navigatorShown")
    }

    /// Opens or closes the inspector on the right (on the tab it had).
    @objc func toggleInspectorAction(_ sender: Any?) {
        toggleSidebar(sidebar.page)
    }

    /// Document Setup and Custom Margins open the inspector's Document tab (no separate window).
    @objc func documentSetupAction(_ sender: Any?) {
        showInspector(.document)
        sidebar.document.focusMargin(.minY)
    }

    func showInspector(_ page: DocSidebar.Page) {
        setSidebar(page)
        UserDefaults.standard.set(page.rawValue, forKey: "doc.sidebar")
    }

    /// Header and footer of the cursor's section on the first page differ (or stop differing). Undoable.
    func setDifferentFirstPage(_ on: Bool) {
        let hf = currentSetup.effectiveHeaderFooter
        guard hf.differentFirst != on else { return }
        var o = HeaderFooterOptions()
        o.header = hf.header != nil || hf.firstHeader != nil || hf.evenHeader != nil
        o.footer = hf.footer != nil || hf.firstFooter != nil || hf.evenFooter != nil
        o.differentFirst = on
        o.differentOddEven = hf.differentOddEven
        applyHeaderFooterOptions(o)
    }

    // MARK: Proofing language

    /// Spelling languages the system offers, by code.
    static var proofingLanguages: [String] {
        NSSpellChecker.shared.availableLanguages.sorted {
            (Locale.current.localizedString(forIdentifier: $0) ?? $0).localizedStandardCompare(Locale.current.localizedString(forIdentifier: $1) ?? $1) == .orderedAscending
        }
    }

    /// The language spelling is checked in: the one chosen for the document, else the text's own language.
    var proofingLanguage: String? {
        if let chosen = extras.proofing { return chosen }
        let r = NLLanguageRecognizerProxy.dominant(storage.string)
        guard let r else { return nil }
        let available = NSSpellChecker.shared.availableLanguages
        return available.first { $0 == r } ?? available.first { $0.hasPrefix(r + "_") || $0.hasPrefix(r + "-") }
    }

    func fillProofingMenu(_ popup: NSPopUpButton) {
        let menu = NSMenu()
        let auto = NSMenuItem(title: L("Automatic"), action: nil, keyEquivalent: "")
        menu.addItem(auto)
        menu.addItem(.separator())
        for code in Self.proofingLanguages {
            let item = NSMenuItem(title: Locale.current.localizedString(forIdentifier: code)?.capitalized ?? code, action: nil, keyEquivalent: "")
            item.representedObject = code
            menu.addItem(item)
        }
        popup.menu = menu
        if let chosen = extras.proofing, let item = menu.items.first(where: { $0.representedObject as? String == chosen }) {
            popup.select(item)
        } else {
            popup.select(auto)
            if let code = proofingLanguage {
                auto.title = L("Automatic") + " (" + (Locale.current.localizedString(forIdentifier: code)?.capitalized ?? code) + ")"
            }
        }
    }

    /// Menu of the status bar's language value: choosing a language sets the proofing language.
    func proofingStatusMenu() -> NSMenu {
        let menu = NSMenu()
        let auto = NSMenuItem(title: L("Automatic"), action: #selector(proofingMenuAction(_:)), keyEquivalent: "")
        auto.target = self
        auto.state = extras.proofing == nil ? .on : .off
        menu.addItem(auto)
        menu.addItem(.separator())
        for code in Self.proofingLanguages {
            let item = NSMenuItem(title: Locale.current.localizedString(forIdentifier: code)?.capitalized ?? code,
                                  action: #selector(proofingMenuAction(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = code
            item.state = extras.proofing == code ? .on : .off
            menu.addItem(item)
        }
        return menu
    }

    @objc func proofingMenuAction(_ sender: NSMenuItem) {
        setProofingLanguage(sender.representedObject as? String)
    }

    func setProofingLanguage(_ code: String?) {
        extras.proofing = code
        applyProofingLanguage()
        languageKey = -1
        updateStatusBar()
        sidebar.document.sync()
    }

    /// Points the spelling checker at this document's language and rechecks the pages (while this window is key).
    func applyProofingLanguage() {
        guard window?.isKeyWindow == true || window?.isMainWindow == true else { return }
        let checker = NSSpellChecker.shared
        if let code = proofingLanguage {
            checker.automaticallyIdentifiesLanguages = false
            if checker.language() != code {
                checker.setLanguage(code)
                for tv in paged.textViews { tv.checkTextInDocument(nil) }
            }
        } else {
            checker.automaticallyIdentifiesLanguages = true
        }
    }

    func windowDidBecomeKey(_ notification: Notification) { applyProofingLanguage() }
}

/// Dominant language of a text sample as a code ("ru", "en").
enum NLLanguageRecognizerProxy {
    static func dominant(_ text: String) -> String? {
        let r = NLLanguageRecognizer()
        r.processString(String(text.prefix(4000)))
        guard let lang = r.dominantLanguage, lang != .undetermined else { return nil }
        return lang.rawValue
    }
}

/// Dashed guide over the pages while a ruler boundary is dragged.
final class RulerGuideView: NSView {
    var vertical = true
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
    override func draw(_ dirtyRect: NSRect) {
        let path = NSBezierPath()
        if vertical {
            path.move(to: NSPoint(x: bounds.midX, y: 0)); path.line(to: NSPoint(x: bounds.midX, y: bounds.height))
        } else {
            path.move(to: NSPoint(x: 0, y: bounds.midY)); path.line(to: NSPoint(x: bounds.width, y: bounds.midY))
        }
        path.lineWidth = 1
        path.setLineDash([4, 3], count: 2, phase: 0)
        NSColor.controlAccentColor.setStroke()
        path.stroke()
    }
}
