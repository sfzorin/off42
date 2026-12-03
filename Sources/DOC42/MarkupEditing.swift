import AppKit
import Shared

extension TextDocument {
    static func markupKind(_ typeName: String) -> MarkupKind? {
        if isMarkdown(typeName) { return .markdown }
        return documentType(for: typeName) == .html ? .html : nil
    }

    var baseURLForMarkup: URL? { readingFrom ?? fileURL?.deletingLastPathComponent() }

    /// Opens a Markdown/HTML file as its own text; false when the core is not part of this build.
    func readMarkup(_ data: Data, kind: MarkupKind) -> Bool {
        let (source, encoding) = TextDecoding.decode(data)
        guard let session = MarkupSession(source: source, kind: kind) else { return false }
        applyImportedSettings(DocxStyles.Extras())
        textEncoding = encoding
        utf8BOM = data.starts(with: [0xEF, 0xBB, 0xBF])
        markup = session
        storage.setAttributedString(MarkupRenderer.render(session.blocks[...], sheet: styles, baseURL: baseURLForMarkup, trailingBreak: false))
        editor?.syncMarkupControls()
        return true
    }
}

/// Undo of a run of typing: one step that removes everything typed in a row.
final class MarkupUndoRun {
    let from: Int
    var length: Int
    var old: String
    init(from: Int, length: Int, old: String) {
        self.from = from
        self.length = length
        self.old = old
    }
}

extension DocWindowController {
    var markupSource: MarkupSourcePane? { extras.markup }
    var markupSession: MarkupSession? { doc?.markup }

    // MARK: Edits in the formatted view

    /// Body text edits of a Markdown/HTML document go to the core; nil for other documents.
    func markupShouldChange(_ view: NSTextView, _ range: NSRange, _ string: String?) -> Bool? {
        guard view.textStorage === storage, markupSession != nil else { return nil }
        guard let string else { return false }   // formatting changes are made through commands
        if view.hasMarkedText() || (view as? PageTextView)?.composing == true {
            extras.markupDirty = true   // input method composition: reconciled when it ends
            return true
        }
        markupApply(["op": "replace", "from": range.location, "to": NSMaxRange(range), "text": string], typing: true)
        return false
    }

    /// Several ranges at once (replace all from the find bar): last to first, one undo step.
    func markupShouldChange(_ view: NSTextView, ranges: [NSValue], strings: [String]?) -> Bool? {
        guard view.textStorage === storage, markupSession != nil else { return nil }
        guard let strings, strings.count == ranges.count else { return false }
        if ranges.count == 1 { return markupShouldChange(view, ranges[0].rangeValue, strings[0]) }
        let undo = doc?.undoManager
        undo?.beginUndoGrouping()
        for (r, s) in zip(ranges.map(\.rangeValue), strings).sorted(by: { $0.0.location > $1.0.location }) {
            markupApply(["op": "replace", "from": r.location, "to": NSMaxRange(r), "text": s])
        }
        undo?.endUndoGrouping()
        return false
    }

    /// After composition ended: the text the input method left becomes one replacement in the source.
    func markupReconcile() {
        guard extras.markupDirty, !textView.hasMarkedText(), let session = markupSession else { return }
        extras.markupDirty = false
        (textView as? PageTextView)?.composing = false
        let old = session.text as NSString
        let new = storage.string as NSString
        var prefix = 0
        while prefix < old.length, prefix < new.length, old.character(at: prefix) == new.character(at: prefix) { prefix += 1 }
        var suffix = 0
        while suffix < old.length - prefix, suffix < new.length - prefix,
              old.character(at: old.length - 1 - suffix) == new.character(at: new.length - 1 - suffix) { suffix += 1 }
        let inserted = new.substring(with: NSRange(location: prefix, length: new.length - prefix - suffix))
        markupApply(["op": "replace", "from": prefix, "to": old.length - suffix, "text": inserted],
                    typing: true, storageDelta: new.length - old.length)
    }

    /// Sends a command to the core and shows its change; beeps when the command is not available here.
    @discardableResult
    func markupApply(_ command: [String: Any], typing: Bool = false, storageDelta: Int = 0, actionName: String? = nil) -> MarkupChange? {
        guard let doc, let session = markupSession else { return nil }
        let oldStarts = session.starts, oldBlocks = session.blocks
        let change: MarkupChange
        do {
            change = try session.apply(command)
        } catch {
            if storageDelta != 0 { rerenderAll() }
            NSSound.beep()
            return nil
        }
        show(change, oldStarts: oldStarts, oldBlocks: oldBlocks, storageDelta: storageDelta)
        registerUndo(change, typing: typing, actionName: actionName)
        doc.updateChangeCount(.changeDone)
        return change
    }

    private func rerenderAll() {
        guard let doc, let session = markupSession else { return }
        storage.setAttributedString(MarkupRenderer.render(session.blocks[...], sheet: doc.styles, baseURL: doc.baseURLForMarkup, trailingBreak: false))
        textView.didChangeText()
    }

    /// Replaces the changed blocks in the text storage (rendered again from the core's blocks).
    private func show(_ change: MarkupChange, oldStarts: [Int], oldBlocks: [MarkupBlock], storageDelta: Int) {
        guard let doc, let session = markupSession else { return }
        extras.markupApplying = true   // the caret placed here is not a user move: typing goes on in the same undo step
        defer { extras.markupApplying = false }
        let count = oldBlocks.count
        var first = change.first
        var oldRange: NSRange
        let atEnd = change.first + change.removed >= count
        if !atEnd {
            let end = oldStarts[change.first + change.removed]
            oldRange = NSRange(location: oldStarts[first], length: end - oldStarts[first])
        } else if first > 0 {
            // The previous block's break goes with the region: render that block again too.
            first -= 1
            let total = oldStarts[count - 1] + oldBlocks[count - 1].length
            oldRange = NSRange(location: oldStarts[first], length: total - oldStarts[first])
        } else {
            let total = count == 0 ? 0 : oldStarts[count - 1] + oldBlocks[count - 1].length
            oldRange = NSRange(location: 0, length: total)
        }
        oldRange.length += storageDelta
        let newCount = change.first - first + change.blocks.count
        let blocks = session.blocks[first ..< first + newCount]
        let rendered = MarkupRenderer.render(blocks, sheet: doc.styles, baseURL: doc.baseURLForMarkup, trailingBreak: !atEnd)
        let safe = NSIntersectionRange(oldRange, NSRange(location: 0, length: storage.length))
        storage.beginEditing()
        storage.replaceCharacters(in: safe, with: rendered)
        storage.endEditing()
        if storage.string != session.text { rerenderAll() }   // never show text the file does not have
        let caret = min(change.caret, storage.length)
        textView.setSelectedRange(NSRange(location: caret, length: 0))
        if caret < storage.length || storage.length > 0 {
            textView.typingAttributes = storage.attributes(at: max(0, min(caret, storage.length) - (caret > 0 ? 1 : 0)), effectiveRange: nil)
        }
        textView.scrollRangeToVisible(NSRange(location: caret, length: 0))
        textView.didChangeText()
    }

    /// Undo puts the source text back: typing in a row is one step; Redo is the undo of the undo.
    private func registerUndo(_ change: MarkupChange, typing: Bool, actionName: String?) {
        guard let undo = doc?.undoManager else { return }
        let length = (change.text as NSString).length
        if typing, change.old.isEmpty, !change.text.contains("\n"), let run = extras.markupTyping, run.from + run.length == change.from,
           undo.canUndo, !undo.isUndoing, !undo.isRedoing {
            run.length += length
            return
        }
        let run = MarkupUndoRun(from: change.from, length: length, old: change.old)
        extras.markupTyping = typing && change.old.isEmpty ? run : nil
        let group = undo.groupingLevel == 0 && !undo.isUndoing && !undo.isRedoing
        if group { undo.beginUndoGrouping() }
        undo.registerUndo(withTarget: self) { editor in
            editor.extras.markupTyping = nil
            editor.markupApply(["op": "source", "from": run.from, "to": run.from + run.length, "text": run.old], actionName: actionName)
        }
        undo.setActionName(actionName ?? L("Typing"))
        if group { undo.endUndoGrouping() }
    }

    /// The caret moved by itself (click, arrows): the next typing is a new undo step.
    func markupSelectionChanged() {
        if !extras.markupApplying { extras.markupTyping = nil }
    }

    // MARK: Commands

    /// Formatting commands of a Markdown/HTML document; false for other documents.
    func markupFormat(_ span: String) -> Bool {
        guard markupSession != nil else { return false }
        let r = textView.selectedRange()
        markupApply(["op": "toggle", "span": span, "from": r.location, "to": NSMaxRange(r)], actionName: L("Format"))
        textView.setSelectedRange(r)
        return true
    }

    func markupParagraphStyle(_ id: String) -> Bool {
        guard markupSession != nil else { return false }
        let r = textView.selectedRange()
        var command: [String: Any] = ["op": "style", "from": r.location, "to": NSMaxRange(r)]
        switch id {
        case "Title": command["style"] = "heading"; command["level"] = 1
        case let h where h.hasPrefix("Heading"): command["style"] = "heading"; command["level"] = Int(h.dropFirst(7)) ?? 1
        case "Quote": command["style"] = "quote"
        default: command["style"] = "paragraph"
        }
        markupApply(command, actionName: L("Apply Style"))
        textView.setSelectedRange(NSRange(location: min(r.location, storage.length), length: min(r.length, storage.length - min(r.location, storage.length))))
        syncControls()
        return true
    }

    func markupList(ordered: Bool) -> Bool {
        guard markupSession != nil else { return false }
        let r = textView.selectedRange()
        markupApply(["op": "list", "ordered": ordered, "from": r.location, "to": NSMaxRange(r)], actionName: L("List"))
        return true
    }

    // MARK: Markup view

    @objc func toggleMarkupSourceAction(_ sender: Any?) {
        setMarkupSource(shown: markupSource == nil)
    }

    func setMarkupSource(shown: Bool) {
        guard shown else { closeMarkupSource(apply: true); return }
        guard markupSource == nil, let doc, let session = doc.markup else { syncMarkupControls(); return }
        doc.commitPendingEdits()
        let pane = MarkupSourcePane(kind: session.kind)
        pane.load(session.source)
        pane.onChange = { [weak self] in
            guard let self, let doc = self.doc else { return }
            self.window?.isDocumentEdited = doc.isDocumentEdited
        }
        extras.markupPanels = (formatStripShown, sidebar.isHidden ? nil : sidebar.page)
        formatStripShown = false
        setSidebar(nil)
        embedMarkupPane(pane.scroll)
        extras.markup = pane
        window?.makeFirstResponder(pane.textView)
        syncMarkupControls()
    }

    /// Back to the formatted view; pending markup edits are applied unless the document is being reread.
    func closeMarkupSource(apply: Bool) {
        guard let pane = markupSource else { return }
        if apply { applyMarkupSource() }
        extras.markup = nil
        pane.scroll.removeFromSuperview()
        if let before = extras.markupPanels {
            formatStripShown = before.strip
            setSidebar(before.sidebar)
            extras.markupPanels = nil
        }
        window?.makeFirstResponder(textView)
        window?.isDocumentEdited = doc?.isDocumentEdited ?? false
        syncMarkupControls()
    }

    /// Pending markup edits become one source edit (the core keeps only the changed part) and one undo step.
    func applyMarkupSource() {
        guard let pane = markupSource, pane.hasChanges, let session = markupSession else { return }
        let length = (session.source as NSString).length
        markupApply(["op": "source", "from": 0, "to": length, "text": pane.textView.string], actionName: L("Edit Markup"))
        pane.markApplied()
    }

    /// The file type changed (Save As): the markup view and source editing exist only for the file's own format.
    func markupKindDidChange() {
        guard let doc, let session = doc.markup else { syncMarkupControls(); return }
        if doc.fileType.flatMap(TextDocument.markupKind) != session.kind {
            closeMarkupSource(apply: true)
            doc.markup = nil   // the text stays; from now on it is an ordinary document
            textView.allowsUndo = true
            doc.undoManager?.removeAllActions(withTarget: self)
        }
        syncMarkupControls()
    }

    func syncMarkupControls() {
        let available = markupSession != nil
        statusBar.markup.isHidden = !available
        statusBar.markup.selectedSegment = markupSource == nil ? 0 : 1
        statusBar.layout.isEnabled = markupSource == nil
        // Undo of a Markdown/HTML document restores source text (registered here), not text view operations.
        if textView.allowsUndo == available { textView.allowsUndo = !available }
    }

    /// Commands for Markdown/HTML documents: what the source can express. nil: decided by the usual rules.
    func validateInMarkup(_ item: NSMenuItem) -> Bool? {
        if item.action == #selector(toggleMarkupSourceAction(_:)) {
            item.state = markupSource == nil ? .off : .on
            return markupSession != nil
        }
        guard let session = markupSession, let action = item.action else { return nil }
        let viewing: Set<Selector> = [
            #selector(findAction(_:)), #selector(findNextAction(_:)), #selector(findPreviousAction(_:)),
            #selector(useSelectionForFindAction(_:)), #selector(showReplaceBarAction(_:)), #selector(findReplaceAction(_:)),
            #selector(toggleStatusBarAction(_:)), #selector(searchChanged(_:)), #selector(statisticsAction(_:)),
            #selector(exportPDFAction(_:)), #selector(exportAsAction(_:)),
        ]
        if markupSource != nil { return viewing.contains(action) ? nil : false }
        var allowed = viewing.union([
            #selector(toggleBold(_:)), #selector(toggleItalic(_:)), #selector(toggleStrike(_:)),
            #selector(applyStyleAction(_:)), #selector(bulletListAction(_:)), #selector(numberedListAction(_:)),
            #selector(zoomInAction(_:)), #selector(zoomOutAction(_:)), #selector(actualSizeAction(_:)), #selector(viewModeAction(_:)),
            #selector(toggleRulerAction(_:)), #selector(toggleFormatBarAction(_:)), #selector(toggleStylesAction(_:)),
            #selector(toggleNavigatorAction(_:)), #selector(toggleAllPanelsAction(_:)), #selector(characterViewerAction(_:)),
            #selector(specialCharacterAction(_:)),
        ])
        if session.kind == .html { allowed.insert(#selector(toggleUnderline(_:))) }
        return allowed.contains(action) ? nil : false
    }
}
