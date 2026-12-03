import AppKit
import Shared

/// Markup view of a Markdown or HTML file: the file's own text, editable, in place of the pages.
/// Edits become one undoable document change when the formatted view comes back (or on save).
final class MarkupSourcePane: NSObject, NSTextViewDelegate, NSTextStorageDelegate {
    let scroll = NSScrollView()
    let textView: NSTextView
    let kind: MarkupKind
    let undo = UndoManager()
    /// Text as shown or last applied: anything else is a pending edit.
    private(set) var applied = ""
    var hasChanges: Bool { textView.string != applied }
    var onChange: (() -> Void)?

    init(kind: MarkupKind) {
        self.kind = kind
        let storage = NSTextStorage()
        let layout = NSLayoutManager()
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: NSSize(width: 0, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        layout.addTextContainer(container)
        textView = NSTextView(frame: NSRect(x: 0, y: 0, width: 600, height: 400), textContainer: container)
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
        textView.textContainerInset = NSSize(width: 18, height: 14)
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = false
        textView.autoresizingMask = [.width]
        textView.minSize = NSSize(width: 0, height: 0)
        textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        textView.typingAttributes = [.font: Self.font, .foregroundColor: NSColor.labelColor]
        textView.setAccessibilityLabel(L("Markup"))
        textView.delegate = self
        storage.delegate = self
        scroll.identifier = NSUserInterfaceItemIdentifier("DOC42.markupView")
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.borderType = .noBorder
        scroll.drawsBackground = true
        scroll.backgroundColor = .textBackgroundColor
        scroll.documentView = textView
    }

    static let font = NSFont.monospacedSystemFont(ofSize: 12, weight: .regular)

    func load(_ text: String) {
        textView.string = text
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

    func textDidChange(_ notification: Notification) { onChange?() }

    // MARK: Highlighting (attributes only: no undo, no edit)

    func textStorage(_ storage: NSTextStorage, willProcessEditing editedMask: NSTextStorageEditActions, range editedRange: NSRange, changeInLength delta: Int) {
        guard editedMask.contains(.editedCharacters) else { return }
        MarkupHighlighter.highlight(storage, kind: kind, font: Self.font)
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

