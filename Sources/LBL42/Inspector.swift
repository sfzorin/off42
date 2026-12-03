import AppKit
import UniformTypeIdentifiers
import Shared

/// Under the large label: buttons that add elements, then the selected element's settings (or the label's own
/// size, sheet and analogs when nothing is selected).
final class Inspector: NSView {
    unowned let owner: LabelWindowController
    let form = FormView()
    private var analogsCache: [String: [StockName]] = [:]

    init(owner: LabelWindowController) {
        self.owner = owner
        super.init(frame: .zero)
        form.translatesAutoresizingMaskIntoConstraints = false
        addSubview(form)
        NSLayoutConstraint.activate([
            form.topAnchor.constraint(equalTo: topAnchor), form.bottomAnchor.constraint(equalTo: bottomAnchor),
            form.leadingAnchor.constraint(equalTo: leadingAnchor), form.trailingAnchor.constraint(equalTo: trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError() }

    var model: LabelModel { owner.file.model }

    func rebuild() {
        form.clear()
        addBar()
        if let id = owner.selectedElement, let e = model.element(id) { element(e) } else { labelSection() }
    }

    private func addBar() {
        let items: [(String, String, Selector)] = [
            (L("Text"), "textformat", #selector(LabelWindowController.addTextAction(_:))),
            (L("Code"), "qrcode", #selector(LabelWindowController.addCodeAction(_:))),
            (L("Picture"), "photo", #selector(LabelWindowController.addPictureAction(_:))),
            (L("Mark"), "exclamationmark.triangle", #selector(LabelWindowController.addMarkAction(_:))),
            (L("Frame"), "rectangle", #selector(LabelWindowController.addFrameAction(_:))),
            (L("Line"), "line.diagonal", #selector(LabelWindowController.addLineAction(_:))),
            (L("Icon"), "star.square.on.square", #selector(LabelWindowController.addIconAction(_:))),
        ]
        let buttons = items.map { title, symbol, action -> NSButton in
            let b = NSButton(image: Theme42.symbol(symbol, size: 14) ?? NSImage(), target: owner, action: action)
            b.bezelStyle = .texturedRounded
            b.toolTip = L("Add %@", title)
            b.setAccessibilityLabel(L("Add %@", title))
            return b
        }
        let shapes = NSPopUpButton(frame: .zero, pullsDown: true)
        shapes.bezelStyle = .texturedRounded
        shapes.addItem(withTitle: "")
        shapes.lastItem?.image = Theme42.symbol("star", size: 14)
        let shapeItems: [(String, String, Selector)] = [
            (L("Ellipse"), "circle", #selector(LabelWindowController.addEllipseAction(_:))),
            (L("Polygon"), "hexagon", #selector(LabelWindowController.addPolygonAction(_:))),
            (L("Star"), "star", #selector(LabelWindowController.addStarAction(_:))),
            (L("Seal"), "seal", #selector(LabelWindowController.addBurstAction(_:))),
            (L("Wavy shape"), "rosette", #selector(LabelWindowController.addScallopAction(_:))),
            (L("Tag"), "tag", #selector(LabelWindowController.addTagAction(_:))),
        ]
        for (title, symbol, action) in shapeItems {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
            item.target = owner
            item.image = Theme42.symbol(symbol, size: 13)
            shapes.menu?.addItem(item)
        }
        shapes.toolTip = L("Add a shape")
        shapes.setAccessibilityLabel(L("Add a shape"))
        let line = NSStackView(views: [NSTextField(labelWithString: L("Add:"))] + buttons + [shapes])
        line.spacing = 4
        form.add(line)
    }

    // MARK: The label itself

    private func labelSection() {
        let m = model
        form.title(L("Label %@ × %@ mm", mm(m.label.width), mm(m.label.height)), big: true)
        if m.output.target == "roll" {
            form.note(L("Printed on a label printer: set the size and the printer in the left pane."))
            return
        }
        if let stock = owner.report?.stock, stock.id != "custom" {
            form.note(L("Sheet %@: %d × %d = %d labels.", stock.name, stock.columns, stock.rows, stock.perSheet))
            let analogs = analogsCache[stock.id] ?? ((try? LabelCore.analogs(of: stock.id)) ?? [])
            analogsCache[stock.id] = analogs
            if !analogs.isEmpty {
                form.title(L("Same die-cut, also fits"))
                form.note(analogs.prefix(12).map(\.name).joined(separator: "\n"))
            }
        } else {
            form.note(L("Your own sheet: the labels are placed on A4 with the gaps below."))
            let w = form.numberField(m.label.width) { [weak self] v in self?.owner.setLabelSize(width: v, height: nil) }
            let h = form.numberField(m.label.height) { [weak self] v in self?.owner.setLabelSize(width: nil, height: v) }
            form.row(L("Size"), w, NSTextField(labelWithString: "×"), h, NSTextField(labelWithString: L("mm")))
            let gx = form.numberField(m.output.custom?.gapX ?? 0) { [weak self] v in
                self?.owner.edit(L("Gap"), coalesce: "gapx") { m in var c = m.output.custom ?? CustomSheet(); c.gapX = max(0, v); m.output.custom = c }
            }
            let gy = form.numberField(m.output.custom?.gapY ?? 0) { [weak self] v in
                self?.owner.edit(L("Gap"), coalesce: "gapy") { m in var c = m.output.custom ?? CustomSheet(); c.gapY = max(0, v); m.output.custom = c }
            }
            form.row(L("Gaps"), gx, NSTextField(labelWithString: "×"), gy, NSTextField(labelWithString: L("mm")))
        }
        let corner = form.numberField(m.label.cornerRadius) { [weak self] v in
            self?.owner.edit(L("Corner Radius"), coalesce: "corner") { $0.label.cornerRadius = max(0, min(20, v)) }
        }
        if m.label.shape == "rectangle" { form.row(L("Corners"), corner, NSTextField(labelWithString: L("mm"))) }
        paletteSection()
        form.title(L("Layers"))
        if !m.elements.isEmpty { form.note(L("Top first. Elements of a group are marked ◆ and select together.")) }
        for e in m.elements.reversed() {
            var title = e.title.count > 34 ? String(e.title.prefix(34)) + "…" : e.title
            if !e.group.isEmpty { title = "◆ " + title }
            if e.hidden { title += " — " + L("hidden") }
            let b = form.button(title) { [weak self] in self?.owner.select(element: e.id) }
            b.bezelStyle = .recessed
            b.alignment = .left
            form.add(b)
        }
    }

    // MARK: A selected element

    private func element(_ e: Element) {
        let id = e.id
        let edit: (String, String?, @escaping (inout Element) -> Void) -> Void = { [weak self] name, key, change in
            self?.owner.edit(name, coalesce: key.map { "\($0)-\(id)" }) { m in m.update(id, change) }
        }
        switch e.kind {
        case .text(let t):
            form.title(L("Text"), big: true)
            let content = form.field(t.content, multiline: true) { v in edit(L("Edit Text"), "content") { $0.content = v } }
            form.add(content, height: 64)
            columnsMenu(for: id)
            let size = form.numberField(t.size, width: 46) { v in edit(L("Font Size"), "size") { el in
                if case .text(var s) = el.kind { s.size = max(3, min(200, v)); s.minSize = min(s.minSize, s.size); el.kind = .text(s) } } }
            let bold = form.check(L("Bold"), t.bold) { on in edit(L("Bold"), nil) { el in if case .text(var s) = el.kind { s.bold = on; el.kind = .text(s) } } }
            form.row(L("Size"), size, NSTextField(labelWithString: L("pt")), bold)
            let minSize = form.numberField(t.minSize, width: 46) { v in edit(L("Smallest Size"), "min") { el in
                if case .text(var s) = el.kind { s.minSize = max(3, min(s.size, v)); el.kind = .text(s) } } }
            form.row(L("Shrink to"), minSize, NSTextField(labelWithString: L("pt")))
            form.note(L("Long text gets smaller down to this size; beyond it the label is marked as a problem."))
            let aligns = ["left", "center", "right"], valigns = ["top", "middle", "bottom"]
            let align = form.segmented([L("Left"), L("Centre"), L("Right")], selected: aligns.firstIndex(of: t.align) ?? 0) { i in
                edit(L("Alignment"), nil) { el in if case .text(var s) = el.kind { s.align = aligns[i]; el.kind = .text(s) } } }
            form.row(L("Align"), align)
            let valign = form.segmented([L("Top"), L("Middle"), L("Bottom")], selected: valigns.firstIndex(of: t.valign) ?? 0) { i in
                edit(L("Alignment"), nil) { el in if case .text(var s) = el.kind { s.valign = valigns[i]; el.kind = .text(s) } } }
            form.row("", valign)
            let wrap = form.check(L("Wrap lines"), t.wrap) { on in edit(L("Wrap Lines"), nil) { el in if case .text(var s) = el.kind { s.wrap = on; el.kind = .text(s) } } }
            form.row("", wrap)

        case let .code(format, content, caption):
            form.title(L("Code"), big: true)
            let kind = form.popup(CodeFormat.all.map { ($0.id, $0.id == "dataMatrixRect" ? L("Data Matrix (rectangular)") : $0.name) }, selected: format) { f in
                edit(L("Code Type"), nil) { el in if case let .code(_, c, cap) = el.kind { el.kind = .code(format: f, content: c, caption: cap) } } }
            form.row(L("Type"), kind)
            let value = form.field(content) { v in edit(L("Edit Code"), "content") { $0.content = v } }
            form.add(value)
            columnsMenu(for: id)
            if !["qr", "dataMatrix", "dataMatrixRect", "pdf417", "aztec"].contains(format) {
                let cap = form.check(L("Digits under the bars"), caption) { on in
                    edit(L("Code Caption"), nil) { el in if case let .code(f, c, _) = el.kind { el.kind = .code(format: f, content: c, caption: on) } } }
                form.add(cap)
            }
            form.note(L("The code is checked on every label: a wrong check digit, a value that cannot be encoded or bars too thin to scan are shown as problems."))

        case .mark(let symbol):
            form.title(L("Mark"), big: true)
            let symbols = (try? LabelCore.symbols(lang: LabelFile.coreLanguage)) ?? []
            let popup = form.popup(symbols.map { ($0.id, "\($0.name) — \($0.category)") }, selected: symbol) { s in
                edit(L("Mark"), nil) { $0.kind = .mark(symbol: s) } }
            form.add(popup)

        case .image:
            form.title(L("Picture"), big: true)
            form.add(form.button(L("Replace Picture…"), symbol: "photo") { [weak self] in self?.owner.replacePicture(id) })

        case .line, .rect, .ellipse, .polygon, .star, .scallop, .tag, .path, .icon:
            form.title(e.title, big: true)
            shapeSection(e, edit)
        }
        if case .text(let t) = e.kind { typeSection(t, edit) }
        fillSection(e, edit)
        strokeSection(e, edit)
        appearanceSection(e, edit)
        arrangeSection(e)

        form.title(L("Position"))
        let x = form.numberField(e.x) { v in edit(L("Move"), "x") { $0.x = v } }
        let y = form.numberField(e.y) { v in edit(L("Move"), "y") { $0.y = v } }
        form.row(L("X, Y"), x, y, NSTextField(labelWithString: L("mm")))
        let w = form.numberField(e.width) { v in edit(L("Resize"), "w") { $0.width = max(0, v) } }
        let h = form.numberField(e.height) { v in edit(L("Resize"), "h") { $0.height = max(0, v) } }
        form.row(L("Size"), w, h, NSTextField(labelWithString: L("mm")))
        // Degrees, like the core stores them (any angle; −360…360).
        let turn = form.numberField(e.rotation, width: 46) { v in edit(L("Rotate"), "rotation") { $0.rotation = max(-360, min(360, v)) } }
        form.row(L("Rotation"), turn, NSTextField(labelWithString: "°"))
        let name = form.field(e.name, width: 150, placeholder: L("for problem messages")) { v in edit(L("Rename"), "name") { $0.name = v } }
        form.row(L("Name"), name)
        let lock = form.check(L("Locked"), e.locked) { on in edit(on ? L("Lock") : L("Unlock"), nil) { $0.locked = on } }
        let hidden = form.check(L("Hidden"), e.hidden) { on in edit(on ? L("Hide") : L("Show"), nil) { $0.hidden = on } }
        form.row("", lock, hidden)
        let duplicate = form.button(L("Duplicate"), symbol: "plus.square.on.square") { [weak self] in self?.owner.duplicateElementAction(nil) }
        let delete = form.button(L("Delete"), symbol: "trash") { [weak self] in self?.owner.deleteElementAction(nil) }
        form.line(duplicate, delete)
    }

    /// "Insert column ▾": table columns and the running number, inserted as {Column} at the end of the content.
    private func columnsMenu(for id: String) {
        let headers = model.headers
        var items: [(id: String, title: String)] = [("", L("Insert a column…"))]
        items += headers.map { ("{\($0)}", $0) }
        items.append(("{serial}", L("Running number")))
        let popup = form.popup(items, selected: "") { [weak self] token in
            guard !token.isEmpty else { return }
            self?.owner.select(element: id)
            self?.owner.insertField(token)
        }
        form.add(popup)
        if headers.isEmpty, model.batch.mode == "list" { form.note(L("Import or paste a table in the left pane to use its columns.")) }
    }
}
