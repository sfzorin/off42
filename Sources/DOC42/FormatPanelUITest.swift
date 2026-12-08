import AppKit
import Shared

extension DocWindowController {
    /// K42_SCRIPT=auditformatpanel: drives the Format side panel's own controls (segments, popups, fields, steppers)
    /// in a temporary document window and checks the text, the page setup, Undo/Redo and the panel's displayed state.
    /// The user's document, undo history and panel preferences are left untouched.
    func auditFormatPanel() -> Bool {
        let fixture = TextDocument()
        fixture.undoManager?.groupsByEvent = false
        fixture.makeWindowControllers()
        guard let editor = fixture.editor, let window = editor.window, let undo = fixture.undoManager else {
            print("FAIL DOC format panel: create native editor")
            return false
        }
        let savedSidebar = UserDefaults.standard.object(forKey: "doc.sidebar")
        editor.showWindow(nil)
        window.makeKeyAndOrderFront(nil)
        editor.setComments(shown: false)
        editor.setSidebar(nil)
        defer {
            undo.removeAllActions()
            fixture.updateChangeCount(.changeCleared)
            editor.close()
            fixture.close()
            if let savedSidebar { UserDefaults.standard.set(savedSidebar, forKey: "doc.sidebar") } else {
                UserDefaults.standard.removeObject(forKey: "doc.sidebar")
            }
            self.window?.makeKeyAndOrderFront(nil)
        }

        var checked = 0, failed = 0
        func check(_ condition: Bool, _ name: String) {
            checked += 1
            if !condition { failed += 1 }
            print("\(condition ? "PASS" : "FAIL") DOC format panel: \(name)")
        }
        func near(_ a: CGFloat, _ b: CGFloat) -> Bool { abs(a - b) < 0.05 }
        let cm = DocRuler.cm
        let panel = editor.sidebar.format

        func settle() {
            window.contentView?.layoutSubtreeIfNeeded()
            window.displayIfNeeded()
        }
        func reset() {
            undo.removeAllActions()
            undo.disableUndoRegistration()
            fixture.setup = PageSetup()
            fixture.storage.setAttributedString(NSAttributedString(string: "First paragraph.\nSecond paragraph.", attributes: Styles.normal.attributes))
            editor.textView.typingAttributes = Styles.normal.attributes
            editor.textView.setSelectedRange(NSRange(location: 2, length: 0))
            undo.enableUndoRegistration()
            fixture.updateChangeCount(.changeCleared)
            panel.sync()
            settle()
        }
        /// One user gesture = one closed undo group, as an event loop would make it.
        func gesture(_ body: () -> Void) {
            undo.beginUndoGrouping()
            body()
            undo.endUndoGrouping()
            settle()
        }
        func send(_ control: NSControl) {
            gesture { _ = control.sendAction(control.action, to: control.target) }
        }
        func type(_ text: String, into field: NSTextField) {
            gesture {
                field.stringValue = text
                NotificationCenter.default.post(name: NSControl.textDidEndEditingNotification, object: field)
            }
        }
        func paragraph(at location: Int = 2) -> NSParagraphStyle {
            (fixture.storage.attribute(.paragraphStyle, at: location, effectiveRange: nil) as? NSParagraphStyle) ?? .default
        }
        func stepper(after field: NSTextField) -> NSStepper? {
            field.superview?.subviews.compactMap { $0 as? NSStepper }.first
        }
        func validated(_ action: Selector) -> NSControl.StateValue {
            let item = NSMenuItem(title: "", action: action, keyEquivalent: "")
            _ = editor.validateMenuItem(item)
            return item.state
        }

        // Opening: the toolbar/menu command shows the Format page and the menu item carries the check mark.
        reset()
        editor.toggleFormatPanelAction(nil)
        settle()
        check(!editor.sidebar.isHidden && editor.sidebar.page == .format && !panel.isHidden, "Format command opens the Format page")
        check(validated(#selector(DocWindowController.toggleFormatPanelAction(_:))) == .on, "View › Format Panel is checked while shown")
        check(editor.sidebar.switcher.selectedSegment == DocSidebar.Page.format.rawValue, "side panel switcher shows Format")
        let clipped = [panel.alignment, panel.lineSpacing].filter {
            $0.bounds.width + 1 < $0.fittingSize.width || $0.bounds.width < 10
        }
        check(clipped.isEmpty, "panel controls are laid out at their natural width")
        for c in clipped { print("  clipped: \(Swift.type(of: c)) bounds=\(c.bounds.size) fitting=\(c.fittingSize)") }

        // Alignment segment → paragraph, one undo step, redo.
        panel.alignment.selectedSegment = 1
        send(panel.alignment)
        check(paragraph().alignment == .center && paragraph(at: 20).alignment != .center, "Centre applies to the selected paragraph only")
        undo.undo(); settle()
        check(paragraph().alignment != .center && panel.alignment.selectedSegment == 0, "Undo restores alignment and the segment")
        undo.redo(); settle()
        check(paragraph().alignment == .center && panel.alignment.selectedSegment == 1, "Redo reapplies alignment")

        // Spacing field: typed value applies once; ending editing without a change records nothing.
        reset()
        type("12", into: panel.before)
        check(near(paragraph().paragraphSpacingBefore, 12), "Spacing before field sets 12 pt")
        undo.undo(); settle()
        check(near(paragraph().paragraphSpacingBefore, 0) && !undo.canUndo, "Spacing change is exactly one undo step")
        check(panel.before.stringValue == LocalizedDecimal.string(0, fractionDigits: 0), "Undo updates the spacing field")
        // A real event loop closes no group when nothing registers, so these two count text edits instead.
        reset()
        var edits = 0
        let observer = NotificationCenter.default.addObserver(forName: NSTextStorage.didProcessEditingNotification, object: fixture.storage,
                                                              queue: nil) { _ in edits += 1 }
        let original = panel.after.stringValue
        let before = paragraph()
        type(original, into: panel.after)
        check(edits == 0 && paragraph() == before, "unchanged field makes no edit")
        type("abc", into: panel.after)
        check(edits == 0 && paragraph() == before && panel.after.stringValue == original, "invalid input is rejected and the field restored")
        NotificationCenter.default.removeObserver(observer)

        // Indents: decimal comma, first-line offset kept, stepper increments.
        reset()
        type("1,5", into: panel.left)
        check(near(paragraph().headIndent, 1.5 * cm) && near(paragraph().firstLineHeadIndent, 1.5 * cm), "Left indent accepts a decimal comma")
        if let s = stepper(after: panel.first) {
            s.doubleValue += s.increment
            send(s)
        }
        check(near(paragraph().firstLineHeadIndent - paragraph().headIndent, 0.25 * cm), "First-line stepper adds 0.25 cm")
        type("-0.5", into: panel.first)
        check(near(paragraph().firstLineHeadIndent - paragraph().headIndent, -0.5 * cm), "negative first line makes a hanging indent")
        type("2", into: panel.right)
        check(near(paragraph().tailIndent, -2 * cm), "Right indent sets the tail indent")
        undo.undo(); undo.undo(); undo.undo(); undo.undo(); settle()
        check(near(paragraph().headIndent, 0) && near(paragraph().firstLineHeadIndent, 0) && near(paragraph().tailIndent, 0) && !undo.canUndo,
              "four indent edits undo in four steps back to the original")

        // Line spacing popup.
        reset()
        panel.lineSpacing.selectItem(at: 2)
        send(panel.lineSpacing)
        check(near(paragraph().lineHeightMultiple, 1.5), "Line spacing 1.5 applies")

        // The panel follows the selection.
        let p = NSMutableParagraphStyle()
        p.alignment = .right
        p.paragraphSpacingBefore = 18
        undo.disableUndoRegistration()
        fixture.storage.addAttribute(.paragraphStyle, value: p, range: NSRange(location: 17, length: 17))
        undo.enableUndoRegistration()
        editor.textView.setSelectedRange(NSRange(location: 20, length: 0))
        settle()
        check(panel.alignment.selectedSegment == 2 && panel.before.stringValue == LocalizedDecimal.string(18, fractionDigits: 0),
              "panel shows the newly selected paragraph")

        // Page: orientation, margins preset, columns — all undoable page-setup changes in the Document tab.
        reset()
        let page = editor.sidebar.document
        editor.showInspector(.document)
        page.sync()
        settle()
        check(!editor.sidebar.isHidden && editor.sidebar.page == .document && !page.isHidden && panel.isHidden,
              "Document tab replaces the Paragraph tab")
        let clippedPage = [page.orientation, page.columns, page.margins].filter {
            $0.bounds.width + 1 < $0.fittingSize.width || $0.bounds.width < 10
        }
        check(clippedPage.isEmpty, "Document tab controls are laid out at their natural width")
        for c in clippedPage { print("  clipped: \(Swift.type(of: c)) bounds=\(c.bounds.size) fitting=\(c.fittingSize)") }
        page.orientation.selectedSegment = 1
        send(page.orientation)
        check(editor.currentSetup.isLandscape && page.orientation.selectedSegment == 1, "Landscape segment turns the page")
        undo.undo(); settle()
        check(!editor.currentSetup.isLandscape && page.orientation.selectedSegment == 0, "Undo restores portrait and the segment")
        let narrow = DocWindowController.marginPresets.firstIndex { $0.cm.0 == 1.27 } ?? 2
        page.margins.selectItem(at: narrow)
        send(page.margins)
        check(editor.currentMarginPreset() == narrow && page.margins.indexOfSelectedItem == narrow, "Margins popup applies a preset")
        page.columns.selectedSegment = 1
        send(page.columns)
        check(editor.currentSetup.columns == 2, "Columns segment sets two columns")
        undo.undo(); settle()
        check(editor.currentSetup.columns == 1 && page.columns.selectedSegment == 0, "Undo restores one column")
        // Margin and column-spacing fields: a typed value applies once and Undo restores the field.
        let topBefore = editor.currentSetup.margins.top
        type("3", into: page.top)
        check(near(editor.currentSetup.margins.top, 3 * cm) && undo.canUndo, "Top margin field sets the margin")
        undo.undo(); settle()
        check(near(editor.currentSetup.margins.top, topBefore)
              && abs((Double(page.top.stringValue.replacingOccurrences(of: ",", with: ".")) ?? -1) - Double(topBefore / cm)) < 0.01,
              "Undo restores the top margin and its field")
        type("1", into: page.gap)
        check(near(editor.currentSetup.columnSpacing, cm), "Column spacing field sets the spacing")
        undo.undo(); settle()
        // A double click on the ruler margin opens this tab with that field focused.
        editor.setSidebar(nil); settle()
        editor.showInspector(.document); editor.sidebar.document.focusMargin(.minY); settle()
        check(editor.sidebar.page == .document && (window.firstResponder as? NSTextView)?.delegate === page.top,
              "Focusing a margin edits its Document tab field")

        // Closing with the same command from its own tab; preferences restored by the defer above.
        editor.showInspector(.format)
        settle()
        editor.toggleFormatPanelAction(nil)
        settle()
        check(editor.sidebar.isHidden, "Format command closes the panel again")

        print("DOC format panel UI regressions: \(checked - failed)/\(checked) passed")
        return failed == 0
    }
}
