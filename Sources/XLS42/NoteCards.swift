import AppKit
import Shared

/// A cell note as a card (approved 2026-12-08), like DOC42's comment cards: a yellow corner marks the cell; the card
/// sits beside it with its arrow pointing at the cell, flat with a soft shadow, author initials and name, the text
/// (edited in place) and Delete. It shows while the cell is selected or under the pointer; the toolbar comment
/// button (View › Show All Notes) shows every card.
final class NoteCardView: NSView, NSTextFieldDelegate {
    let ref: CellRef
    let field = NSTextField(string: "")
    private let avatar = NSTextField(labelWithString: "")
    private let authorLabel = NSTextField(labelWithString: "")
    private let deleteButton = NSButton()
    var onCommit: ((String) -> Void)?
    var onDelete: (() -> Void)?
    static let width: CGFloat = 250
    static let arrow: CGFloat = 8
    static let marker = NSColor(srgbRed: 0.94, green: 0.71, blue: 0, alpha: 1)

    init(ref: CellRef, text: String, author: String?) {
        self.ref = ref
        super.init(frame: NSRect(x: 0, y: 0, width: Self.width + Self.arrow, height: 60))
        identifier = NSUserInterfaceItemIdentifier("XLS42.note.\(ref.a1)")
        wantsLayer = true
        layer?.masksToBounds = false
        let shadow = NSShadow()
        shadow.shadowColor = NSColor.black.withAlphaComponent(0.14)
        shadow.shadowBlurRadius = 10
        shadow.shadowOffset = NSSize(width: 0, height: -3)
        self.shadow = shadow
        let name = author ?? ""
        avatar.stringValue = Self.initials(name)
        avatar.font = .systemFont(ofSize: 9.5, weight: .semibold)
        avatar.textColor = .white
        avatar.alignment = .center
        avatar.wantsLayer = true
        avatar.layer?.cornerRadius = 10
        avatar.layer?.backgroundColor = Self.color(for: name).cgColor
        avatar.isHidden = name.isEmpty
        authorLabel.stringValue = name.isEmpty ? L("Note") : name
        authorLabel.font = .systemFont(ofSize: 12, weight: .semibold)
        field.stringValue = text
        field.isBordered = false
        field.drawsBackground = false
        field.font = .systemFont(ofSize: 12)
        field.focusRingType = .none
        field.cell?.wraps = true
        field.cell?.isScrollable = false
        field.lineBreakMode = .byWordWrapping
        field.placeholderString = L("Note")
        field.delegate = self
        field.setAccessibilityLabel(L("Note for %@", ref.a1))
        deleteButton.image = NSImage.suite("trash", L("Delete Note"), pointSize: 11)
        deleteButton.isBordered = false
        deleteButton.contentTintColor = .secondaryLabelColor
        deleteButton.toolTip = L("Delete Note")
        deleteButton.target = self
        deleteButton.action = #selector(remove)
        for v in [avatar, authorLabel, field, deleteButton] as [NSView] { addSubview(v) }
        layoutCard()
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    static func initials(_ name: String) -> String {
        String(name.split(separator: " ").compactMap(\.first).prefix(2)).uppercased()
    }

    static func color(for author: String) -> NSColor {
        let palette: [NSColor] = [.systemPurple, .systemGreen, .systemBlue, .systemOrange, .systemPink, .systemTeal, .systemIndigo]
        let sum = author.unicodeScalars.reduce(0) { $0 &+ Int($1.value) }
        return palette[abs(sum) % palette.count]
    }

    private func layoutCard() {
        let x0 = Self.arrow + 14
        let inner = Self.width - 28
        avatar.frame = NSRect(x: x0, y: 12, width: 20, height: 20)
        let nameX = avatar.isHidden ? x0 : x0 + 28
        authorLabel.frame = NSRect(x: nameX, y: 13, width: inner - (nameX - x0) - 24, height: 17)
        deleteButton.frame = NSRect(x: Self.arrow + Self.width - 32, y: 11, width: 22, height: 20)
        let textHeight = max(17, ceil(field.cell?.cellSize(forBounds: NSRect(x: 0, y: 0, width: inner, height: 1000)).height ?? 17))
        field.frame = NSRect(x: x0 - 2, y: 40, width: inner + 4, height: textHeight)
        setFrameSize(NSSize(width: Self.width + Self.arrow, height: 40 + textHeight + 12))
    }

    override func draw(_ dirtyRect: NSRect) {
        let card = NSRect(x: Self.arrow, y: 0, width: Self.width, height: bounds.height)
        let path = NSBezierPath(roundedRect: card, xRadius: 12, yRadius: 12)
        // The arrow points at the cell (12 pt below the card's top, level with the cell's first line).
        path.move(to: NSPoint(x: Self.arrow + 1, y: 6))
        path.line(to: NSPoint(x: 0, y: 12))
        path.line(to: NSPoint(x: Self.arrow + 1, y: 18))
        path.close()
        NSColor.controlBackgroundColor.setFill()
        path.fill()
        NSColor.separatorColor.withAlphaComponent(0.5).setStroke()
        path.lineWidth = 0.5
        path.stroke()
    }

    func controlTextDidChange(_ obj: Notification) {
        let old = frame.height
        layoutCard()
        if frame.height != old { needsDisplay = true }
    }

    func controlTextDidEndEditing(_ obj: Notification) { onCommit?(field.stringValue) }

    @objc private func remove() { onDelete?() }
}

extension SheetWindowController {
    /// View › Show All Notes and the toolbar comment button: every note's card stays open.
    var notesShown: Bool {
        get { UserDefaults.standard.bool(forKey: "xls.notesShown") }
        set { UserDefaults.standard.set(newValue, forKey: "xls.notesShown") }
    }

    @objc func toggleNotesAction(_ sender: Any?) {
        notesShown.toggle()
        updateNoteCards()
        window?.toolbar?.validateVisibleItems()
    }

    /// Note under the pointer (shown while hovering).
    func hoverCell(_ ref: CellRef?) {
        let note = ref.flatMap { sheet.comments[$0] != nil ? $0 : nil }
        guard note != hoverNote else { return }
        hoverNote = note
        updateNoteCards()
    }

    /// Places the cards that should be open: all of them, or the selected cell's, the hovered cell's and one being written.
    func updateNoteCards() {
        if noteCardsSheet != sheetIndex {
            noteCards.values.forEach { $0.removeFromSuperview() }
            noteCards = [:]
            noteCardsSheet = sheetIndex
            editingNote = nil
        }
        var wanted = Set<CellRef>()
        if notesShown { wanted.formUnion(sheet.comments.keys) }
        if sheet.comments[grid.active] != nil { wanted.insert(grid.active) }
        if let hoverNote, sheet.comments[hoverNote] != nil { wanted.insert(hoverNote) }
        if let editingNote { wanted.insert(editingNote) }
        for (ref, card) in noteCards where !wanted.contains(ref) || card.superview !== grid {
            // Keep a card while its text is being typed.
            if card.window?.firstResponder === card.field.currentEditor() { continue }
            card.removeFromSuperview()
            noteCards[ref] = nil
        }
        for ref in wanted {
            let text = sheet.comments[ref] ?? ""
            let card = noteCards[ref] ?? {
                let c = NoteCardView(ref: ref, text: text, author: sheet.commentAuthors[ref])
                c.onCommit = { [weak self] value in self?.commitNote(ref, value) }
                c.onDelete = { [weak self] in self?.deleteNote(ref) }
                noteCards[ref] = c
                grid.addSubview(c)
                return c
            }()
            if card.window?.firstResponder !== card.field.currentEditor(), card.field.stringValue != text { card.field.stringValue = text }
            let r = grid.rect(ref)
            card.setFrameOrigin(NSPoint(x: r.maxX + 2, y: max(0, r.midY - 12)))
        }
    }

    /// Insert › Note… (⌥⌘M): opens the cell's card with its text ready to type.
    func beginNote(at ref: CellRef) {
        editingNote = ref
        updateNoteCards()
        guard let card = noteCards[ref] else { return }
        window?.makeFirstResponder(card.field)
        card.field.currentEditor()?.selectAll(nil)
    }

    func commitNote(_ ref: CellRef, _ value: String) {
        editingNote = nil
        let text = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let doc, (sheet.comments[ref] ?? "") != text else { updateNoteCards(); return }
        let i = sheetIndex
        doc.change(text.isEmpty ? L("Delete Note") : L("Note"), recalc: false) { wb in
            wb.sheets[i].comments[ref] = text.isEmpty ? nil : text
            if text.isEmpty { wb.sheets[i].commentAuthors[ref] = nil }
        }
        grid.needsDisplay = true
        updateNoteCards()
    }

    func deleteNote(_ ref: CellRef) {
        editingNote = nil
        if let card = noteCards[ref] { card.removeFromSuperview(); noteCards[ref] = nil }
        guard let doc, sheet.comments[ref] != nil else { updateNoteCards(); return }
        let i = sheetIndex
        doc.change(L("Delete Note"), recalc: false) { wb in
            wb.sheets[i].comments[ref] = nil
            wb.sheets[i].commentAuthors[ref] = nil
        }
        grid.needsDisplay = true
        window?.makeFirstResponder(grid)
        updateNoteCards()
    }
}
