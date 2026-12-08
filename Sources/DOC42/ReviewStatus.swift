import AppKit
import Shared

/// Review state in the status bar: "● Tracking Changes" while edits are recorded, and the number of tracked changes
/// and open comments; a click on the count goes to the next change or comment after the caret.
extension DocWindowController {
    func updateReviewStatus() {
        statusBar.tracking.isHidden = !isTrackingChanges
        let changes = Revisions.changes(in: storage).count
        let open = allComments().filter { !$0.0.resolved }.count
        var parts: [String] = []
        if changes > 0 { parts.append(L("Changes: %d", changes)) }
        if open > 0 { parts.append(L("Comments: %d", open)) }
        statusBar.review.isHidden = parts.isEmpty
        let text = parts.joined(separator: " · ")
        if statusBar.review.stringValue != text { statusBar.review.stringValue = text }
        if statusBar.review.onClick == nil {
            statusBar.review.onClick = { [weak self] _ in self?.nextReviewItemAction(nil) }
        }
        if statusBar.tracking.onClick == nil {
            statusBar.tracking.onClick = { [weak self] value in self?.showReviewPopover(from: value) }
        }
    }

    /// The next tracked change or comment after the selection, wrapping to the first.
    @objc func nextReviewItemAction(_ sender: Any?) {
        let sel = textView.selectedRange()
        var items: [NSRange] = Revisions.changes(in: storage).map(\.range)
        items += allComments().filter { !$0.0.resolved }.map(\.1)
        items.sort { $0.location < $1.location }
        guard let r = items.first(where: { $0.location >= NSMaxRange(sel) && $0 != sel }) ?? items.first else { NSSound.beep(); return }
        window?.makeFirstResponder(paged.textView(at: r.location) ?? textView)
        textView.setSelectedRange(r)
        paged.scrollRangeToVisible(r)
    }
}

/// What the toolbar's Comments button opens, attached to it: a new comment, the margin and markup switches, track
/// changes, and accepting or rejecting all changes. The same commands are in the View, Edit and Review menus.
final class ReviewPopoverController: NSViewController {
    private weak var editor: DocWindowController?
    private let margin = NSButton(checkboxWithTitle: L("Comments in Margin"), target: nil, action: nil)
    private let markup = NSButton(checkboxWithTitle: L("Changes in Text"), target: nil, action: nil)
    private let track = NSButton(checkboxWithTitle: L("Track Changes"), target: nil, action: nil)
    private let acceptAll = NSButton(title: L("Accept All"), target: nil, action: nil)
    private let rejectAll = NSButton(title: L("Reject All"), target: nil, action: nil)
    weak var popover: NSPopover?

    init(editor: DocWindowController) {
        self.editor = editor
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { fatalError("not supported") }

    override func loadView() {
        let new = NSButton(title: L("New Comment"), target: self, action: #selector(newComment))
        new.bezelStyle = .rounded
        new.keyEquivalent = ""
        func row(_ control: NSView, _ shortcut: String?) -> NSView {
            guard let shortcut else { return control }
            let key = NSTextField(labelWithString: shortcut)
            key.font = .systemFont(ofSize: 11)
            key.textColor = .tertiaryLabelColor
            let spacer = NSView()
            spacer.setContentHuggingPriority(.init(1), for: .horizontal)
            let r = NSStackView(views: [control, spacer, key])
            r.spacing = 12
            return r
        }
        for (b, action, id) in [(margin, #selector(toggleMargin), "margin"), (markup, #selector(toggleMarkup), "markup"),
                                (track, #selector(toggleTrack), "track")] {
            b.target = self
            b.action = action
            b.identifier = NSUserInterfaceItemIdentifier("DOC42.review.\(id)")
        }
        acceptAll.target = self
        acceptAll.action = #selector(accept)
        rejectAll.target = self
        rejectAll.action = #selector(reject)
        let buttons = NSStackView(views: [acceptAll, rejectAll])
        buttons.distribution = .fillEqually
        let line = NSBox()
        line.boxType = .separator
        let stack = NSStackView(views: [row(new, "⌥⌘M"), line, row(margin, "⇧⌘K"), row(markup, nil), row(track, "⇧⌘E"), buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 8
        stack.edgeInsets = NSEdgeInsets(top: 14, left: 14, bottom: 14, right: 14)
        stack.translatesAutoresizingMaskIntoConstraints = false
        let root = NSView()
        root.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: root.topAnchor),
            stack.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            stack.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            stack.widthAnchor.constraint(equalToConstant: 260),
        ])
        for v in stack.arrangedSubviews where v !== line {
            v.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -28).isActive = true
        }
        line.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -28).isActive = true
        view = root
        sync()
    }

    func sync() {
        guard let editor else { return }
        margin.state = editor.comments.shown ? .on : .off
        markup.state = editor.review.showMarkup ? .on : .off
        track.state = editor.isTrackingChanges ? .on : .off
        let has = Revisions.has(editor.storage)
        acceptAll.isEnabled = has
        rejectAll.isEnabled = has
    }

    @objc private func newComment() { popover?.close(); editor?.newCommentAction(nil) }
    @objc private func toggleMargin() { editor?.toggleCommentsAction(nil); sync() }
    @objc private func toggleMarkup() { editor?.toggleMarkupAction(nil); sync() }
    @objc private func toggleTrack() { editor?.toggleTrackChangesAction(nil); sync() }
    @objc private func accept() { editor?.acceptAllChangesAction(nil); sync() }
    @objc private func reject() { editor?.rejectAllChangesAction(nil); sync() }
}

extension DocWindowController {
    /// Toolbar Comments button: the review popover attached to it.
    @objc func showReviewAction(_ sender: Any?) { showReviewPopover(from: sender) }

    func showReviewPopover(from sender: Any?) {
        let vc = ReviewPopoverController(editor: self)
        vc.popover = NSPopover.present(vc, from: sender, toolbarItems: [toolbarItem(for: Cmd.review)],
                                       fallback: (NSRect(x: textView.visibleRect.midX, y: textView.visibleRect.minY + 20, width: 1, height: 1), textView))
    }
}
