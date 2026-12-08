import AppKit
import Shared
import NaturalLanguage

/// Bottom bar: words (of the selection), language, view layout, zoom slider.
/// The page position is the window subtitle (DocWindowController.updateStatus), so it is not repeated here.
final class DocStatusBar: NSView {
    static let height: CGFloat = 24
    let words = NSTextField(labelWithString: "")
    let language = NSTextField(labelWithString: "")
    let layout = NSSegmentedControl()
    /// Formatted | Markup, for Markdown and HTML files.
    let markup = NSSegmentedControl(labels: [L("Formatted"), L("Markup")], trackingMode: .selectOne, target: nil, action: nil)
    let zoom = NSSlider(value: 100, minValue: 25, maxValue: 300, target: nil, action: nil)
    let zoomLabel = NSTextField(labelWithString: "100%")
    var onZoom: ((CGFloat) -> Void)?
    var onLayout: ((PagedView.ViewMode) -> Void)?
    var onMarkup: ((Bool) -> Void)?

    override init(frame: NSRect) {
        super.init(frame: frame)
        for f in [words, language, zoomLabel] {
            f.font = .systemFont(ofSize: 11)
            f.textColor = .secondaryLabelColor
            f.lineBreakMode = .byTruncatingTail
        }
        words.toolTip = L("Word count")
        language.toolTip = L("Language")
        layout.segmentCount = 4
        let symbols = ["doc", "book", "square.grid.2x2", "globe"]
        let tips = [L("Single Page"), L("Book View (Two Pages)"), L("Multiple Pages"), L("Web Layout")]
        for i in 0..<4 {
            layout.setImage(Theme42.symbol(symbols[i], size: 11), forSegment: i)
            layout.setToolTip(tips[i], forSegment: i)
            layout.setWidth(26, forSegment: i)
        }
        layout.trackingMode = .selectOne
        layout.selectedSegment = 0
        layout.controlSize = .mini
        layout.segmentStyle = .texturedRounded
        layout.target = self
        layout.action = #selector(layoutChanged(_:))
        markup.selectedSegment = 0
        markup.controlSize = .mini
        markup.segmentStyle = .texturedRounded
        markup.font = .systemFont(ofSize: 10)
        markup.setToolTip(L("Formatted document"), forSegment: 0)
        markup.setToolTip(L("Markdown or HTML text of the file"), forSegment: 1)
        markup.identifier = NSUserInterfaceItemIdentifier("DOC42.markupSwitch")
        markup.target = self
        markup.action = #selector(markupChanged(_:))
        markup.isHidden = true
        zoom.controlSize = .mini
        zoom.target = self
        zoom.action = #selector(zoomChanged(_:))
        zoom.toolTip = L("Zoom")
        zoomLabel.alignment = .right
        let left = NSStackView(views: [words, language])
        left.spacing = 18
        let right = NSStackView(views: [markup, layout, zoom, zoomLabel])
        right.spacing = 8
        for v in [left, right] {
            v.translatesAutoresizingMaskIntoConstraints = false
            addSubview(v)
        }
        NSLayoutConstraint.activate([
            left.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12),
            left.centerYAnchor.constraint(equalTo: centerYAnchor),
            right.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -12),
            right.centerYAnchor.constraint(equalTo: centerYAnchor),
            left.trailingAnchor.constraint(lessThanOrEqualTo: right.leadingAnchor, constant: -12),
            zoom.widthAnchor.constraint(equalToConstant: 110),
            zoomLabel.widthAnchor.constraint(equalToConstant: 38),
        ])
        left.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.windowBackgroundColor.setFill()
        bounds.fill()
        NSColor.separatorColor.setFill()
        NSRect(x: 0, y: bounds.height - 1, width: bounds.width, height: 1).fill()
    }

    override var isFlipped: Bool { false }

    func setZoom(_ z: CGFloat) {
        zoom.doubleValue = Double(z * 100)
        zoomLabel.stringValue = "\(Int((z * 100).rounded()))%"
    }

    @objc private func zoomChanged(_ sender: NSSlider) {
        let z = CGFloat(sender.doubleValue / 100)
        zoomLabel.stringValue = "\(Int((z * 100).rounded()))%"
        onZoom?(z)
    }

    /// Segment labels: Formatted | Markup for Markdown/HTML, Pages | Text (or Code) for text and source files.
    func showTextLabels(source: SourceLanguage?) {
        let second = source == nil ? L("Markup") : source!.isCode ? L("Code") : L("Text")
        let first = source == nil ? L("Formatted") : L("Pages")
        guard markup.label(forSegment: 1) != second || markup.label(forSegment: 0) != first else { return }
        markup.setLabel(first, forSegment: 0)
        markup.setLabel(second, forSegment: 1)
        markup.setToolTip(source == nil ? L("Formatted document") : L("Pages as printed"), forSegment: 0)
        markup.setToolTip(source == nil ? L("Markdown or HTML text of the file") : L("Text of the file"), forSegment: 1)
    }

    @objc private func markupChanged(_ sender: NSSegmentedControl) {
        onMarkup?(sender.selectedSegment == 1)
    }

    @objc private func layoutChanged(_ sender: NSSegmentedControl) {
        onLayout?(PagedView.ViewMode(rawValue: sender.selectedSegment) ?? .single)
    }

    /// Dominant language of a text sample, in the interface language.
    static func languageName(_ text: String) -> String {
        let r = NLLanguageRecognizer()
        r.processString(String(text.prefix(4000)))
        guard let lang = r.dominantLanguage, lang != .undetermined else { return "" }
        return Locale.current.localizedString(forLanguageCode: lang.rawValue)?.capitalized ?? lang.rawValue
    }
}

extension DocWindowController {
    func updateStatusBar() {
        updateStatus()
        if !statusBar.isHidden, let pane = markupSource {
            // Text view: caret position and the file's language, encoding and line ending.
            let (line, column) = pane.caretPosition
            let sel = pane.textView.selectedRange()
            var left = L("Line %d, Column %d", line, column)
            if sel.length > 0 { left += " · " + L("%d selected", sel.length) }
            statusBar.words.stringValue = left
            var facts = [pane.language.name]
            if let doc {
                facts.append(String.localizedName(of: doc.textEncoding) + (doc.utf8BOM ? " BOM" : ""))
                facts.append(pane.textView.newline == "\r\n" || doc.lineEnding == "\r\n" ? "CRLF" : "LF")
            }
            statusBar.language.stringValue = facts.joined(separator: " · ")
            languageKey = -1
            syncMarkupControls()
            return
        }
        guard !statusBar.isHidden, let storage = textView.textStorage else { return }
        let sel = textView.selectedRange()
        let body = NSRange(location: 0, length: storage.length)
        let all = cachedBodyStats ?? TextStats.of(storage, body, layout: nil)
        cachedBodyStats = all
        if sel.length > 0 {
            let part = sel == body ? all : TextStats.of(storage, sel, layout: nil)
            statusBar.words.stringValue = L("%d of %d words, %d characters", part.words, all.words, part.characters)
        } else {
            statusBar.words.stringValue = L("%d words, %d characters", all.words, all.characters)
        }
        if languageKey != storage.length / 500 {
            languageKey = storage.length / 500
            statusBar.language.stringValue = DocStatusBar.languageName(storage.string)
        }
        statusBar.setZoom(scroller.magnification)
        statusBar.layout.selectedSegment = paged.viewMode.rawValue
        syncMarkupControls()
    }

    @objc func toggleStatusBarAction(_ sender: Any?) {
        setStatusBar(shown: statusBar.isHidden)
        UserDefaults.standard.set(!statusBar.isHidden, forKey: "doc.statusBar")
    }

    func setStatusBar(shown: Bool) {
        statusBar.isHidden = !shown
        statusHeight?.constant = shown ? DocStatusBar.height : 0
        if shown { updateStatusBar() }
    }

    @objc func viewModeAction(_ sender: Any?) {
        setViewMode(PagedView.ViewMode(rawValue: commandTag(of: sender)) ?? .single)
    }

    func setViewMode(_ m: PagedView.ViewMode) {
        if paged.viewMode != m { headerEditor?.commit() }
        paged.viewMode = m
        if m == .multi, scroller.magnification > 0.6 { scroller.magnification = 0.5 }
        if m == .book, scroller.magnification > 0.8 { scroller.magnification = 0.7 }
        if m == .single || m == .web { scroller.magnification = max(scroller.magnification, 1) }
        syncRulerSetup()
        updateStatusBar()
    }
}
