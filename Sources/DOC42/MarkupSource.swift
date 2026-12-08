import AppKit
import Shared

/// Text view of a file in place of the pages: the Markup view of a Markdown or HTML file, and the
/// Text/Code view of a plain-text or source file (CodeEditor.swift: highlighting, line numbers, indentation).
/// Edits become one undoable document change when the pages come back (or on save).
final class MarkupSourcePane: NSObject, NSTextViewDelegate, NSTextStorageDelegate {
    let scroll = NSScrollView()
    let textView: CodeTextView
    let language: SourceLanguage
    let undo = UndoManager()
    let lineNumbers: LineNumberRuler
    /// Text as shown or last applied: anything else is a pending edit.
    private(set) var applied = ""
    var hasChanges: Bool { textView.string != applied }
    var onChange: (() -> Void)?
    var onSelection: (() -> Void)?
    private(set) var font = MarkupSourcePane.font
    private var pendingHighlight: DispatchWorkItem?
    /// Characters edited since the last colouring pass (nil: nothing to recolour).
    private var editedSinceHighlight: NSRange?

    convenience init(kind: MarkupKind) { self.init(language: kind == .markdown ? .markdown : .html) }

    init(language: SourceLanguage) {
        self.language = language
        let storage = NSTextStorage()
        let layout = NSLayoutManager()
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: NSSize(width: 0, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        layout.addTextContainer(container)
        textView = CodeTextView(frame: NSRect(x: 0, y: 0, width: 600, height: 400), textContainer: container)
        textView.language = language
        lineNumbers = LineNumberRuler(textView: textView, scrollView: scroll)
        super.init()
        textView.identifier = NSUserInterfaceItemIdentifier("DOC42.markupText")
        textView.isRichText = false
        textView.importsGraphics = false
        textView.allowsUndo = true
        textView.usesFindBar = true
        textView.isIncrementalSearchingEnabled = true
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.isAutomaticTextReplacementEnabled = false
        textView.isAutomaticSpellingCorrectionEnabled = false
        textView.isContinuousSpellCheckingEnabled = false
        textView.isAutomaticLinkDetectionEnabled = false
        textView.smartInsertDeleteEnabled = false
        textView.font = Self.font
        textView.textColor = .labelColor
        textView.backgroundColor = .textBackgroundColor
        textView.textContainerInset = NSSize(width: 8, height: 10)
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = false
        textView.autoresizingMask = [.width]
        textView.minSize = NSSize(width: 0, height: 0)
        textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        textView.typingAttributes = [.font: Self.font, .foregroundColor: NSColor.labelColor]
        textView.setAccessibilityLabel(language.family == .markdown || language.family == .html && language != .xml ? L("Markup") : L("Text"))
        textView.delegate = self
        storage.delegate = self
        scroll.identifier = NSUserInterfaceItemIdentifier("DOC42.markupView")
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.borderType = .noBorder
        scroll.drawsBackground = true
        scroll.backgroundColor = .textBackgroundColor
        scroll.documentView = textView
        scroll.hasHorizontalScroller = true
        scroll.verticalRulerView = lineNumbers
        scroll.hasVerticalRuler = true
        scroll.rulersVisible = true
        scroll.contentView.postsBoundsChangedNotifications = true
        scrollObserver = NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: scroll.contentView,
                                                                queue: .main) { [weak self] _ in
            self?.lineNumbers.needsDisplay = true
        }
        // Set in the initializer, so didSet does not run: apply the remembered setting explicitly.
        wrapsLines = UserDefaults.standard.object(forKey: "doc.text.wrap") as? Bool ?? true
        applyWrap()
    }

    deinit {
        if let scrollObserver { NotificationCenter.default.removeObserver(scrollObserver) }
    }
    private var scrollObserver: NSObjectProtocol?

    /// Long lines wrap at the window edge, or scroll sideways (View › Wrap Lines).
    var wrapsLines = true {
        didSet { applyWrap() }
    }

    private func applyWrap() {
        guard let container = textView.textContainer else { return }
        container.widthTracksTextView = wrapsLines
        textView.isHorizontallyResizable = !wrapsLines
        textView.autoresizingMask = wrapsLines ? [.width] : []
        if wrapsLines {
            textView.frame.size.width = scroll.contentSize.width
            container.size = NSSize(width: scroll.contentSize.width, height: CGFloat.greatestFiniteMagnitude)
        } else {
            container.size = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        }
        lineNumbers.needsDisplay = true
    }

    /// Text size (View › Zoom); the file is unaffected.
    func setFontSize(_ size: CGFloat) {
        let size = min(36, max(8, size))
        font = NSFont.monospacedSystemFont(ofSize: size, weight: .regular)
        textView.font = font
        textView.typingAttributes = [.font: font, .foregroundColor: NSColor.labelColor]
        if let s = textView.textStorage { SourceHighlighter.highlight(s, language: language, font: font) }
        UserDefaults.standard.set(Double(size), forKey: "doc.text.size")
        lineNumbers.textDidChange()
    }

    /// 1-based line and column (in characters) of the caret.
    var caretPosition: (line: Int, column: Int) {
        let loc = textView.selectedRange().location
        let line = lineNumbers.line(at: loc)
        let start = lineNumbers.lineStarts[line - 1]
        let ns = textView.string as NSString
        let column = (ns.substring(with: NSRange(location: start, length: max(0, loc - start)))).count + 1
        return (line, column)
    }

    var lineCount: Int { lineNumbers.lineStarts.count }

    /// Selects line `n` (1-based) and scrolls to it.
    func goToLine(_ n: Int) {
        let starts = lineNumbers.lineStarts
        let i = min(max(1, n), starts.count) - 1
        let ns = textView.string as NSString
        let line = ns.lineRange(for: NSRange(location: min(starts[i], ns.length), length: 0))
        textView.window?.makeFirstResponder(textView)
        textView.setSelectedRange(NSRange(location: line.location, length: 0))
        textView.scrollRangeToVisible(line)
        textView.showFindIndicator(for: line.length > 0 ? line : NSRange(location: line.location, length: 0))
    }

    static let font = NSFont.monospacedSystemFont(ofSize: 12, weight: .regular)

    func load(_ text: String) {
        if let size = UserDefaults.standard.object(forKey: "doc.text.size") as? Double, abs(CGFloat(size) - font.pointSize) > 0.1 {
            font = NSFont.monospacedSystemFont(ofSize: CGFloat(size), weight: .regular)
            textView.font = font
            textView.typingAttributes = [.font: font, .foregroundColor: NSColor.labelColor]
        }
        textView.newline = text.contains("\r\n") && !text.replacingOccurrences(of: "\r\n", with: "").contains("\n") ? "\r\n" : "\n"
        textView.indentUnit = CodeTextView.indentUnit(for: text, language: language)
        textView.string = text
        recolor()
        lineNumbers.textDidChange()
        applied = text
        undo.removeAllActions()
        textView.setSelectedRange(NSRange(location: 0, length: 0))
        textView.scrollRangeToVisible(NSRange(location: 0, length: 0))
    }

    func markApplied() { applied = textView.string }

    func find(_ action: NSTextFinder.Action) {
        let item = NSMenuItem()
        item.tag = action.rawValue
        textView.window?.makeFirstResponder(textView)
        textView.performTextFinderAction(item)
    }

    /// Toolbar search: the next match after the selection, wrapping around.
    func search(_ query: String) {
        let ns = textView.string as NSString
        let start = NSMaxRange(textView.selectedRange())
        var found = ns.range(of: query, options: [.caseInsensitive, .diacriticInsensitive], range: NSRange(location: start, length: ns.length - start))
        if found.location == NSNotFound { found = ns.range(of: query, options: [.caseInsensitive, .diacriticInsensitive]) }
        guard found.location != NSNotFound else { NSSound.beep(); return }
        textView.setSelectedRange(found)
        textView.scrollRangeToVisible(found)
        textView.showFindIndicator(for: found)
    }

    func undoManager(for view: NSTextView) -> UndoManager? { undo }

    func textDidChange(_ notification: Notification) {
        recolor()
        lineNumbers.textDidChange()
        onChange?()
    }

    func textViewDidChangeSelection(_ notification: Notification) {
        lineNumbers.needsDisplay = true
        onSelection?()
    }

    // MARK: Highlighting (attributes only: no undo, no edit)

    /// Small files are recoloured whole on every edit. In large ones the edited lines are coloured at once
    /// and the whole file shortly after typing pauses (comments and strings can span lines).
    /// Colouring runs after the edit has been processed: changing attributes beyond the edited characters while
    /// the storage is still processing the edit widens the edited range, and NSTextView then moves the caret to
    /// its end (Return or Tab would put the caret at the end of the file).
    func textStorage(_ storage: NSTextStorage, willProcessEditing editedMask: NSTextStorageEditActions, range editedRange: NSRange, changeInLength delta: Int) {
        guard editedMask.contains(.editedCharacters) else { return }
        let first = editedSinceHighlight == nil
        editedSinceHighlight = editedSinceHighlight.map { NSUnionRange($0, editedRange) } ?? editedRange
        // Edits that do not come through the text view (no textDidChange) are coloured on the next turn.
        if first { DispatchQueue.main.async { [weak self] in self?.recolor() } }
    }

    /// Colours the text edited since the last pass (outside any storage edit).
    func recolor() {
        guard var edited = editedSinceHighlight, let storage = textView.textStorage else { return }
        editedSinceHighlight = nil
        edited = NSIntersectionRange(edited, NSRange(location: 0, length: storage.length))
        let markup = language.family == .markdown || language.family == .html
        storage.beginEditing()
        defer { storage.endEditing() }
        if storage.length < (markup ? 400_000 : 150_000) {
            SourceHighlighter.highlight(storage, language: language, font: font)
            return
        }
        if markup { storage.setAttributes([.font: font, .foregroundColor: NSColor.labelColor], range: NSRange(location: 0, length: storage.length)); return }
        let lines = (storage.string as NSString).lineRange(for: edited)
        SourceHighlighter.highlight(storage, language: language, font: font, range: lines)
        pendingHighlight?.cancel()
        let work = DispatchWorkItem { [weak self, weak storage] in
            guard let self, let storage else { return }
            storage.beginEditing()
            SourceHighlighter.highlight(storage, language: self.language, font: self.font)
            storage.endEditing()
        }
        pendingHighlight = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25, execute: work)
    }
}

enum MarkupHighlighter {
    private static func rx(_ p: String, _ o: NSRegularExpression.Options = []) -> NSRegularExpression { try! NSRegularExpression(pattern: p, options: o) }
    private static let comment = rx("<!--[\\s\\S]*?(-->|$)")
    private static let tag = rx("</?[A-Za-z!?][^>]*>?")
    private static let tagName = rx("^</?[A-Za-z!?][A-Za-z0-9:-]*")
    private static let attribute = rx("\\s([A-Za-z_:@][-A-Za-z0-9_:.]*)")
    private static let value = rx("\"[^\"]*\"|'[^']*'")
    private static let entity = rx("&#?[A-Za-z0-9]+;")
    private static let heading = rx("^ {0,3}(#{1,6})(\\s.*)?$", .anchorsMatchLines)
    private static let fence = rx("^ {0,3}(```|~~~)[\\s\\S]*?(^ {0,3}(```|~~~)[^\\n]*$|\\z)", .anchorsMatchLines)
    private static let code = rx("`[^`\\n]+`")
    private static let emphasis = rx("\\*\\*|__|~~|(?<![\\w*\\\\])\\*(?=\\S)|(?<=\\S)\\*(?![\\w*])")
    private static let link = rx("!?\\[([^\\]\\n]*)\\]\\(([^)\\n]*)\\)")
    private static let listMarker = rx("^\\s*([-*+]|\\d+[.)])(?=\\s)", .anchorsMatchLines)
    private static let quote = rx("^ {0,3}>+", .anchorsMatchLines)
    private static let frontMatter = rx("\\A---\\n[\\s\\S]*?\\n(---|\\.\\.\\.)(\\n|\\z)")

    static func highlight(_ s: NSTextStorage, kind: MarkupKind, font: NSFont) {
        let all = NSRange(location: 0, length: s.length)
        let text = s.string
        s.setAttributes([.font: font, .foregroundColor: NSColor.labelColor], range: all)
        guard s.length < 400_000 else { return }   // very large files: plain text keeps typing fast
        func paint(_ r: NSRegularExpression, _ color: NSColor, group: Int = 0, in range: NSRange? = nil, bold: Bool = false) {
            for m in r.matches(in: text, range: range ?? all) {
                let g = m.range(at: group)
                guard g.location != NSNotFound else { continue }
                s.addAttribute(.foregroundColor, value: color, range: g)
                if bold { s.addAttribute(.font, value: NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask), range: g) }
            }
        }
        switch kind {
        case .html:
            for m in tag.matches(in: text, range: all) {
                s.addAttribute(.foregroundColor, value: NSColor.systemPurple, range: m.range)
                let inner = (text as NSString).substring(with: m.range)
                if let n = tagName.firstMatch(in: inner, range: NSRange(location: 0, length: (inner as NSString).length)) {
                    s.addAttribute(.foregroundColor, value: NSColor.systemBlue, range: NSRange(location: m.range.location + n.range.location, length: n.range.length))
                }
                paint(attribute, .systemOrange, group: 1, in: m.range)
                paint(value, .systemBrown, in: m.range)
            }
            paint(entity, .systemTeal)
            paint(comment, .secondaryLabelColor)
        case .markdown:
            paint(heading, .labelColor, bold: true)
            paint(heading, .systemBlue, group: 1)
            paint(listMarker, .systemOrange, group: 1)
            paint(quote, .systemGreen)
            paint(emphasis, .tertiaryLabelColor)
            paint(link, .systemBlue, group: 2)
            paint(code, .systemPink)
            paint(fence, .systemPink)
            paint(comment, .secondaryLabelColor)
            paint(frontMatter, .secondaryLabelColor)
        }
    }
}

