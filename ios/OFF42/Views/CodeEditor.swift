import SwiftUI
import UIKit

/// State and commands of a text editor shared with SwiftUI: caret position for the status line, Undo/Redo
/// availability, Wrap Lines and text size (both remembered, as on the Mac), and Go to Line.
@MainActor
@Observable
final class CodeEditorController {
    var line = 1
    var column = 1
    var selected = 0
    var lineCount = 1
    var canUndo = false
    var canRedo = false
    var goingToLine = false
    var wrapsLines: Bool = UserDefaults.standard.object(forKey: "doc.text.wrap") as? Bool ?? true {
        didSet {
            UserDefaults.standard.set(wrapsLines, forKey: "doc.text.wrap")
            textView?.wrapsLines = wrapsLines
        }
    }
    var fontSize: CGFloat = {
        let stored = UserDefaults.standard.double(forKey: "doc.text.size")
        return stored > 0 ? CGFloat(stored) : UIFont.preferredFont(forTextStyle: .body).pointSize - 2
    }() {
        didSet {
            UserDefaults.standard.set(Double(fontSize), forKey: "doc.text.size")
            textView?.fontSize = fontSize
        }
    }
    @ObservationIgnored weak var textView: CodeTextView?

    var status: String {
        var text = tr("text_line_column", line, column)
        if selected > 0 { text += " · " + tr("text_selected", selected) }
        return text
    }

    func refresh() {
        guard let view = textView else { return }
        let (line, column) = view.caretPosition
        self.line = line
        self.column = column
        selected = view.selectedRange.length
        lineCount = view.lineCount
        canUndo = view.undoManager?.canUndo ?? false
        canRedo = view.undoManager?.canRedo ?? false
    }

    func undo() { textView?.undoManager?.undo(); textView?.textDidChangeProgrammatically(); refresh() }
    func redo() { textView?.undoManager?.redo(); textView?.textDidChangeProgrammatically(); refresh() }
    func shift(right: Bool) { textView?.shiftLines(right: right) }
    func toggleComment() { textView?.toggleComment() }
    func zoom(_ step: CGFloat) { fontSize = min(max(fontSize + step, 9), 40) }
    func find() {
        textView?.becomeFirstResponder()
        textView?.findInteraction?.presentFindNavigator(showingReplace: true)
    }

    func go(toLine text: String) {
        guard let number = Int(text.trimmingCharacters(in: .whitespaces)) else { return }
        textView?.go(toLine: number)
        refresh()
    }
}

/// A monospaced code editor: line numbers, the caret line tinted, colouring by the engine's tokens, Return/Tab
/// through the engine's helpers, hardware-keyboard commands and an accessory row.
struct CodeEditor: UIViewRepresentable {
    let initialText: String
    let language: String
    let indentUnit: String
    let controller: CodeEditorController
    var identifier = "code-editor"
    /// Called with the text after each edit (Markup view drafts).
    var onChange: ((String) -> Void)? = nil
    /// Hands the editor's live text to the owner (text files read it when saving).
    var attach: ((@escaping () -> String) -> Void)? = nil

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> CodeTextView {
        let view = CodeTextView(language: language, indentUnit: indentUnit)
        view.accessibilityIdentifier = identifier
        view.fontSize = controller.fontSize
        view.wrapsLines = controller.wrapsLines
        view.text = initialText
        view.highlight()
        view.delegate = context.coordinator
        view.onCommand = { [weak controller] command in
            guard let controller else { return }
            switch command {
            case .goToLine: controller.goingToLine = true
            case .zoomIn: controller.zoom(1)
            case .zoomOut: controller.zoom(-1)
            case .find: controller.find()
            }
        }
        view.onEdited = { [weak view] in
            guard let view else { return }
            context.coordinator.edited(view)
        }
        controller.textView = view
        attach?({ [weak view] in view?.text ?? initialText })
        DispatchQueue.main.async { controller.refresh() }
        return view
    }

    func updateUIView(_ view: CodeTextView, context: Context) {
        context.coordinator.parent = self
        controller.textView = view
    }

    @MainActor
    final class Coordinator: NSObject, UITextViewDelegate {
        var parent: CodeEditor
        init(_ parent: CodeEditor) { self.parent = parent }

        func textView(_ textView: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
            guard let view = textView as? CodeTextView else { return true }
            return view.shouldChange(range: range, text: text)
        }

        func textViewDidChange(_ textView: UITextView) {
            guard let view = textView as? CodeTextView else { return }
            view.textDidChangeProgrammatically()
        }

        func edited(_ view: CodeTextView) {
            parent.onChange?(view.text)
            parent.controller.refresh()
        }

        func textViewDidChangeSelection(_ textView: UITextView) {
            (textView as? CodeTextView)?.updateCaretLine()
            parent.controller.refresh()
        }
    }
}

/// UITextView on TextKit 1 with a line-number gutter and a tinted caret line.
final class CodeTextView: UITextView {
    enum Command { case goToLine, zoomIn, zoomOut, find }

    let language: String
    let indentUnit: String
    var onCommand: ((Command) -> Void)?
    var onEdited: (() -> Void)?
    private let gutter = GutterView()
    private let caretLine = UIView()
    private var lineStarts: [Int] = [0]
    private var applyingEdit = false
    private var pendingHighlight: DispatchWorkItem?

    var fontSize: CGFloat = 15 {
        didSet {
            guard fontSize != oldValue else { return }
            applyFont()
        }
    }

    var wrapsLines = true {
        didSet {
            guard wrapsLines != oldValue else { return }
            applyWrapping()
        }
    }

    private var codeFont: UIFont { UIFont.monospacedSystemFont(ofSize: fontSize, weight: .regular) }

    init(language: String, indentUnit: String) {
        self.language = language
        self.indentUnit = indentUnit
        let storage = NSTextStorage()
        let layout = NSLayoutManager()
        let container = NSTextContainer(size: CGSize(width: 0, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        layout.addTextContainer(container)
        storage.addLayoutManager(layout)
        super.init(frame: .zero, textContainer: container)
        autocorrectionType = .no
        autocapitalizationType = .none
        smartQuotesType = .no
        smartDashesType = .no
        smartInsertDeleteType = .no
        spellCheckingType = .no
        keyboardType = .asciiCapable
        isFindInteractionEnabled = true
        alwaysBounceVertical = true
        keyboardDismissMode = .interactive
        backgroundColor = .systemBackground
        caretLine.backgroundColor = UIColor.tintColor.withAlphaComponent(0.08)
        caretLine.isUserInteractionEnabled = false
        insertSubview(caretLine, at: 0)
        gutter.textView = self
        addSubview(gutter)
        inputAccessoryView = makeAccessory()
        applyFont()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override var text: String! {
        didSet { textDidChangeProgrammatically(notify: false) }
    }

    // MARK: Layout

    private var gutterWidth: CGFloat {
        let digits = max(2, String(lineStarts.count).count)
        return CGFloat(digits) * fontSize * 0.62 + 18
    }

    private func applyFont() {
        font = codeFont
        typingAttributes = [.font: codeFont, .foregroundColor: UIColor.label]
        highlight()
        updateInsets()
    }

    private func updateInsets() {
        textContainerInset = UIEdgeInsets(top: 8, left: gutterWidth + 6, bottom: 24, right: 8)
        setNeedsLayout()
    }

    private func applyWrapping() {
        textContainer.widthTracksTextView = wrapsLines
        if !wrapsLines {
            textContainer.size = CGSize(width: 100_000, height: CGFloat.greatestFiniteMagnitude)
        } else {
            textContainer.size = CGSize(width: bounds.width, height: CGFloat.greatestFiniteMagnitude)
        }
        showsHorizontalScrollIndicator = !wrapsLines
        layoutManager.invalidateLayout(forCharacterRange: NSRange(location: 0, length: textStorage.length), actualCharacterRange: nil)
        setNeedsLayout()
        layoutIfNeeded()
        contentSize = contentSize
    }

    /// Without wrapping the container is very wide; the scrollable width follows the longest line.
    override var contentSize: CGSize {
        get { super.contentSize }
        set {
            var size = newValue
            if !wrapsLines {
                let used = layoutManager.usedRect(for: textContainer).width
                size.width = max(bounds.width, used + textContainerInset.left + textContainerInset.right + 16)
            }
            super.contentSize = size
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        gutter.frame = CGRect(x: contentOffset.x, y: contentOffset.y, width: gutterWidth, height: bounds.height)
        gutter.setNeedsDisplay()
        bringSubviewToFront(gutter)
        updateCaretLine()
    }

    func updateCaretLine() {
        let ns = textStorage.string as NSString
        let caret = min(selectedRange.location, ns.length)
        let lineRange = ns.lineRange(for: NSRange(location: caret, length: 0))
        var rect: CGRect
        if lineRange.length == 0 || (caret == ns.length && (ns.length == 0 || ns.character(at: ns.length - 1) == 10)) {
            rect = layoutManager.extraLineFragmentRect
            if rect.isEmpty, ns.length > 0 {
                rect = layoutManager.lineFragmentRect(forGlyphAt: max(0, layoutManager.numberOfGlyphs - 1), effectiveRange: nil)
            }
        } else {
            let glyphs = layoutManager.glyphRange(forCharacterRange: lineRange, actualCharacterRange: nil)
            rect = layoutManager.boundingRect(forGlyphRange: glyphs, in: textContainer)
            let first = layoutManager.lineFragmentRect(forGlyphAt: glyphs.location, effectiveRange: nil)
            rect = rect.union(first)
        }
        if rect.isEmpty { rect.size.height = codeFont.lineHeight }
        caretLine.frame = CGRect(x: contentOffset.x, y: rect.minY + textContainerInset.top,
                                 width: max(bounds.width, contentSize.width), height: rect.height)
        sendSubviewToBack(caretLine)
    }

    // MARK: Text

    var lineCount: Int { lineStarts.count }

    /// 1-based line and column of the caret (column in characters).
    var caretPosition: (Int, Int) {
        let caret = selectedRange.location
        let line = lineIndex(of: caret)
        let ns = textStorage.string as NSString
        let start = lineStarts[line]
        let prefix = ns.substring(with: NSRange(location: start, length: max(0, min(caret, ns.length) - start)))
        return (line + 1, prefix.count + 1)
    }

    func lineIndex(of position: Int) -> Int {
        var low = 0, high = lineStarts.count - 1
        while low < high {
            let mid = (low + high + 1) / 2
            if lineStarts[mid] <= position { low = mid } else { high = mid - 1 }
        }
        return low
    }

    func isLineStart(_ position: Int) -> Bool {
        let i = lineIndex(of: position)
        return lineStarts[i] == position
    }

    private func recountLines() {
        var starts = [0]
        let units = textStorage.string.utf16
        var i = 0
        for unit in units {
            i += 1
            if unit == 10 { starts.append(i) }
        }
        let widthChanged = String(starts.count).count != String(lineStarts.count).count
        lineStarts = starts
        if widthChanged { updateInsets() }
    }

    func textDidChangeProgrammatically(notify: Bool = true) {
        recountLines()
        scheduleHighlight()
        gutter.setNeedsDisplay()
        updateCaretLine()
        if notify { onEdited?() }
    }

    private func scheduleHighlight() {
        pendingHighlight?.cancel()
        if textStorage.length < 100_000 {
            highlight()
        } else {
            let work = DispatchWorkItem { [weak self] in self?.highlight() }
            pendingHighlight = work
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.3, execute: work)
        }
    }

    /// Colours from the engine's tokens; the font stays monospaced everywhere.
    func highlight() {
        guard markedTextRange == nil else { return }
        let full = NSRange(location: 0, length: textStorage.length)
        let tokens = full.length > 0 ? sourceTokens(text: textStorage.string, language: language) : []
        textStorage.beginEditing()
        textStorage.setAttributes([.font: codeFont, .foregroundColor: UIColor.label], range: full)
        for token in tokens {
            let range = NSRange(location: Int(token.start), length: Int(token.end) - Int(token.start))
            guard NSMaxRange(range) <= full.length, range.length > 0 else { continue }
            textStorage.addAttribute(.foregroundColor, value: Self.color(token.kind), range: range)
        }
        textStorage.endEditing()
    }

    static func color(_ kind: SourceTokenKind) -> UIColor {
        switch kind {
        case .comment: return .systemGray
        case .string: return .systemRed
        case .key: return .systemTeal
        case .number: return .systemBlue
        case .keyword: return .systemPurple
        }
    }

    // MARK: Editing commands

    /// Return and Tab go through the engine's helpers (indentation in the file's own unit).
    func shouldChange(range: NSRange, text: String) -> Bool {
        if applyingEdit || markedTextRange != nil { return true }
        let source = textStorage.string
        let start = UInt32(range.location), end = UInt32(NSMaxRange(range))
        if text == "\n" {
            apply(sourceNewline(text: source, selectionStart: start, selectionEnd: end, language: language, indentUnit: indentUnit))
            return false
        }
        if text == "\t" {
            apply(sourceTab(text: source, selectionStart: start, selectionEnd: end, indentUnit: indentUnit))
            return false
        }
        return true
    }

    func shiftLines(right: Bool) {
        let r = selectedRange
        apply(sourceShift(text: textStorage.string, selectionStart: UInt32(r.location), selectionEnd: UInt32(NSMaxRange(r)),
                          right: right, indentUnit: indentUnit))
    }

    func toggleComment() {
        let r = selectedRange
        guard let edit = sourceComment(text: textStorage.string, selectionStart: UInt32(r.location),
                                       selectionEnd: UInt32(NSMaxRange(r)), language: language) else { return }
        apply(edit)
    }

    /// One edit as one Undo step (UITextInput replacement), then the engine's selection.
    func apply(_ edit: SourceEdit) {
        let from = Int(edit.from), to = Int(edit.to)
        let current = (textStorage.string as NSString)
        guard to <= current.length, from <= to else { return }
        if current.substring(with: NSRange(location: from, length: to - from)) != edit.text,
           let start = position(from: beginningOfDocument, offset: from),
           let end = position(from: beginningOfDocument, offset: to),
           let range = textRange(from: start, to: end) {
            applyingEdit = true
            replace(range, withText: edit.text)
            applyingEdit = false
        }
        let length = textStorage.length
        let a = min(Int(edit.selectionStart), length), b = min(max(Int(edit.selectionEnd), a), length)
        selectedRange = NSRange(location: a, length: b - a)
        textDidChangeProgrammatically()
        scrollRangeToVisible(selectedRange)
    }

    func go(toLine number: Int) {
        let line = min(max(number, 1), lineStarts.count) - 1
        selectedRange = NSRange(location: lineStarts[line], length: 0)
        becomeFirstResponder()
        scrollRangeToVisible(selectedRange)
        updateCaretLine()
    }

    // MARK: Hardware keyboard

    override var keyCommands: [UIKeyCommand]? {
        func command(_ title: String, _ input: String, _ flags: UIKeyModifierFlags, _ action: Selector) -> UIKeyCommand {
            let c = UIKeyCommand(title: title, action: action, input: input, modifierFlags: flags)
            c.wantsPriorityOverSystemBehavior = true
            return c
        }
        return [
            command(tr("text_toggle_comment"), "/", .command, #selector(commentKey)),
            command(tr("text_go_to_line"), "l", .command, #selector(goToLineKey)),
            command(tr("text_shift_right"), "]", .command, #selector(shiftRightKey)),
            command(tr("text_shift_left"), "[", .command, #selector(shiftLeftKey)),
            command(tr("text_shift_left"), "\t", .shift, #selector(shiftLeftKey)),
            command(tr("text_zoom_in"), "+", .command, #selector(zoomInKey)),
            command(tr("text_zoom_in"), "=", .command, #selector(zoomInKey)),
            command(tr("text_zoom_out"), "-", .command, #selector(zoomOutKey)),
        ]
    }

    @objc private func commentKey() { toggleComment() }
    @objc private func goToLineKey() { onCommand?(.goToLine) }
    @objc private func shiftRightKey() { shiftLines(right: true) }
    @objc private func shiftLeftKey() { shiftLines(right: false) }
    @objc private func zoomInKey() { onCommand?(.zoomIn) }
    @objc private func zoomOutKey() { onCommand?(.zoomOut) }

    // MARK: Accessory row

    private func makeAccessory() -> UIView {
        let bar = UIInputView(frame: CGRect(x: 0, y: 0, width: 320, height: 44), inputViewStyle: .keyboard)
        bar.allowsSelfSizing = true
        let scroll = UIScrollView()
        scroll.showsHorizontalScrollIndicator = false
        scroll.translatesAutoresizingMaskIntoConstraints = false
        bar.addSubview(scroll)
        let stack = UIStackView()
        stack.axis = .horizontal
        stack.spacing = 6
        stack.translatesAutoresizingMaskIntoConstraints = false
        scroll.addSubview(stack)
        NSLayoutConstraint.activate([
            scroll.leadingAnchor.constraint(equalTo: bar.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: bar.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: bar.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: bar.bottomAnchor),
            scroll.heightAnchor.constraint(equalToConstant: 44),
            stack.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor, constant: 8),
            stack.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor, constant: -8),
            stack.centerYAnchor.constraint(equalTo: scroll.frameLayoutGuide.centerYAnchor),
        ])
        func button(symbol: String? = nil, title: String? = nil, label: String, id: String, action: @escaping () -> Void) -> UIButton {
            var configuration = UIButton.Configuration.gray()
            configuration.cornerStyle = .medium
            configuration.contentInsets = NSDirectionalEdgeInsets(top: 6, leading: 10, bottom: 6, trailing: 10)
            if let symbol { configuration.image = UIImage.suite(symbol) }
            if let title {
                configuration.attributedTitle = AttributedString(title, attributes: AttributeContainer([
                    .font: UIFont.monospacedSystemFont(ofSize: 16, weight: .medium)]))
            }
            let b = UIButton(configuration: configuration, primaryAction: UIAction { _ in action() })
            b.accessibilityLabel = label
            b.accessibilityIdentifier = id
            b.heightAnchor.constraint(greaterThanOrEqualToConstant: 36).isActive = true
            return b
        }
        stack.addArrangedSubview(button(symbol: "decrease.indent", label: tr("text_shift_left"), id: "code-shift-left") { [weak self] in
            self?.shiftLines(right: false) })
        stack.addArrangedSubview(button(symbol: "arrow.right.to.line", label: "Tab", id: "code-tab") { [weak self] in
            guard let self else { return }
            _ = self.shouldChange(range: self.selectedRange, text: "\t") })
        stack.addArrangedSubview(button(symbol: "increase.indent", label: tr("text_shift_right"), id: "code-shift-right") { [weak self] in
            self?.shiftLines(right: true) })
        stack.addArrangedSubview(button(title: "//", label: tr("text_toggle_comment"), id: "code-comment") { [weak self] in
            self?.toggleComment() })
        stack.addArrangedSubview(button(symbol: "number", label: tr("text_go_to_line"), id: "code-go-to-line") { [weak self] in
            self?.onCommand?(.goToLine) })
        for symbol in ["{", "}", "[", "]", "(", ")", "<", ">", "=", "\"", "'", ":", ";", "/", "\\", "|", "#", "-", "_", "*"] {
            stack.addArrangedSubview(button(title: symbol, label: symbol, id: "code-key-\(symbol)") { [weak self] in
                self?.insertText(symbol) })
        }
        stack.addArrangedSubview(button(symbol: "keyboard.chevron.compact.down", label: tr("done"), id: "code-hide-keyboard") { [weak self] in
            _ = self?.resignFirstResponder() })
        return bar
    }
}

/// Line numbers of the visible lines, pinned to the left edge of the text view.
final class GutterView: UIView {
    weak var textView: CodeTextView?

    override init(frame: CGRect) {
        super.init(frame: frame)
        isOpaque = true
        isUserInteractionEnabled = false
        contentMode = .redraw
        isAccessibilityElement = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func draw(_ rect: CGRect) {
        guard let view = textView else { return }
        UIColor.secondarySystemBackground.setFill()
        UIRectFill(bounds)
        UIColor.separator.setFill()
        UIRectFill(CGRect(x: bounds.width - 0.5, y: 0, width: 0.5, height: bounds.height))
        let layout = view.layoutManager
        let inset = view.textContainerInset
        let font = UIFont.monospacedDigitSystemFont(ofSize: max(9, (view.font?.pointSize ?? 15) * 0.8), weight: .regular)
        let current = view.caretPosition.0
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = .right
        let visible = CGRect(x: 0, y: view.contentOffset.y - inset.top, width: view.textContainer.size.width,
                             height: view.bounds.height)
        let glyphs = layout.glyphRange(forBoundingRect: visible, in: view.textContainer)
        func drawNumber(_ number: Int, at fragment: CGRect) {
            let y = fragment.minY + inset.top - view.contentOffset.y
            let attributes: [NSAttributedString.Key: Any] = [
                .font: font, .paragraphStyle: paragraph,
                .foregroundColor: number == current ? UIColor.label : UIColor.secondaryLabel,
            ]
            let height = font.lineHeight
            let lineHeight = view.font?.lineHeight ?? height
            (String(number) as NSString).draw(in: CGRect(x: 0, y: y + (lineHeight - height) / 2 + 1, width: bounds.width - 8, height: height),
                                              withAttributes: attributes)
        }
        layout.enumerateLineFragments(forGlyphRange: glyphs) { fragment, _, _, range, _ in
            let character = layout.characterIndexForGlyph(at: range.location)
            if view.isLineStart(character) { drawNumber(view.lineIndex(of: character) + 1, at: fragment) }
        }
        let extra = layout.extraLineFragmentRect
        if !extra.isEmpty { drawNumber(view.lineCount, at: extra) }
    }
}

/// The status line under a text editor: caret position on the leading side, language · encoding · line ending on
/// the trailing side.
struct CodeStatusLine<Trailing: View>: View {
    let controller: CodeEditorController
    let facts: String
    /// The view buttons at the right end (Markdown/HTML).
    @ViewBuilder var trailing: () -> Trailing

    var body: some View {
        HStack {
            Text(controller.status).accessibilityIdentifier("code-status")
            Spacer(minLength: 12)
            Text(facts).lineLimit(1).truncationMode(.middle).accessibilityIdentifier("code-facts")
            trailing()
        }
        .font(.footnote.monospacedDigit())
        .foregroundStyle(.secondary)
        .padding(.horizontal)
        .padding(.vertical, 8)
        .background(.bar)
    }
}

extension CodeStatusLine where Trailing == EmptyView {
    init(controller: CodeEditorController, facts: String) {
        self.init(controller: controller, facts: facts) { EmptyView() }
    }
}

/// Text view commands for a toolbar menu: wrap, text size, go to line, shift, comment, find.
struct CodeViewMenu: View {
    @Bindable var controller: CodeEditorController

    var body: some View {
        Menu {
            Toggle(isOn: $controller.wrapsLines) { Label(tr("text_wrap_lines"), suite: "text.word.spacing") }
                .accessibilityIdentifier("code-wrap")
            Button { controller.zoom(1) } label: { Label(tr("text_zoom_in"), suite: "textformat.size.larger") }
            Button { controller.zoom(-1) } label: { Label(tr("text_zoom_out"), suite: "textformat.size.smaller") }
            Divider()
            Button { controller.goingToLine = true } label: { Label(tr("text_go_to_line"), suite: "number") }
                .accessibilityIdentifier("menu-go-to-line")
            Button { controller.find() } label: { Label(tr("text_find"), suite: "magnifyingglass") }
            Divider()
            Button { controller.shift(right: true) } label: { Label(tr("text_shift_right"), suite: "increase.indent") }
            Button { controller.shift(right: false) } label: { Label(tr("text_shift_left"), suite: "decrease.indent") }
            Button { controller.toggleComment() } label: { Label(tr("text_toggle_comment"), suite: "text.badge.minus") }
                .accessibilityIdentifier("menu-toggle-comment")
        } label: {
            Label(tr("markup_format"), suite: "ellipsis.curlybraces")
        }
        .accessibilityIdentifier("code-menu")
    }
}

/// "Go to Line" with the line number field (1–count).
struct GoToLineAlert: ViewModifier {
    @Bindable var controller: CodeEditorController
    @State private var number = ""

    func body(content: Content) -> some View {
        content.alert(tr("text_go_to_line_title"), isPresented: $controller.goingToLine) {
            TextField(tr("text_line_number", controller.lineCount), text: $number)
                .keyboardType(.numberPad)
                .accessibilityIdentifier("go-to-line-field")
            Button(tr("text_go")) { controller.go(toLine: number); number = "" }
                .accessibilityIdentifier("go-to-line-go")
            Button(tr("cancel"), role: .cancel) { number = "" }
        } message: {
            Text(tr("text_line_number", controller.lineCount))
        }
    }
}

/// A plain-text or source file: the code editor with its status line (mobile has no page view).
struct TextDocumentView: View {
    @Environment(AppModel.self) private var model
    let file: OpenedFile
    let session: TextSession
    /// The phone screen (TextScreen) puts Undo/Redo and the menu in the kit bars.
    var phone = false
    @State var controller = CodeEditorController()

    var body: some View {
        CodeEditor(initialText: session.text, language: session.language, indentUnit: session.indentUnit,
                   controller: controller, attach: { reader in session.reader = reader })
            .ignoresSafeArea(.container, edges: .bottom)
            .safeAreaInset(edge: .bottom, spacing: 0) { CodeStatusLine(controller: controller, facts: session.facts) }
            .modifier(GoToLineAlert(controller: controller))
            .onDisappear {
                session.text = session.currentText
                session.reader = nil
            }
            .toolbar {
                if !phone { ToolbarItemGroup(placement: .primaryAction) {
                    Button { controller.undo() } label: { Label(tr("editor_undo"), suite: "arrow.uturn.backward") }
                        .disabled(!controller.canUndo)
                        .accessibilityIdentifier("text-undo")
                    Button { controller.redo() } label: { Label(tr("editor_redo"), suite: "arrow.uturn.forward") }
                        .disabled(!controller.canRedo)
                        .accessibilityIdentifier("text-redo")
                    CodeViewMenu(controller: controller)
                } }
            }
    }
}
