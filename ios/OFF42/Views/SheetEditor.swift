import SwiftUI

/// XLS42 on iPhone and iPad (approved 2026-12-08, canvas pages 6 and 12): the formula bar (cell address and its
/// input) above the grid, a tap selects a cell, a second tap or typing in the formula bar edits it, Return writes it
/// and moves down — one Undo step each, saved in place. Real sheet tabs along the bottom, the active one hanging from
/// the grid. The cell's settings open in the inspector (the half-height panel on iPhone).
struct SheetEditor: View {
    @Environment(AppModel.self) private var model
    @Environment(EditorState.self) private var state
    @Environment(\.horizontalSizeClass) private var sizeClass
    let file: OpenedFile
    let workbook: Workbook
    @State private var grid: [[String]] = []
    @State private var input = ""
    @State private var loadedInput = ""
    @State private var goTo = false
    @State private var goToText = ""
    @FocusState private var editing: Bool
    @State private var looks: [CellKey: CellLook] = [:]
    @State private var pointedRange: NSRange?
    @State private var originCell: (sheet: Int, row: Int, column: Int)?

    private var sheet: Sheet? { workbook.sheets.indices.contains(state.index) ? workbook.sheets[state.index] : nil }
    private var editable: Bool { !workbook.readOnly }

    var body: some View {
        VStack(spacing: 0) {
            if workbook.readOnly || sheet?.truncated == true { note }
            formulaBar
            Divider()
            SheetGrid(
                grid: grid,
                looks: looks,
                selected: (state.row, state.column),
                select: { row, column in
                    if canPointFormula {
                        pointTarget(.cells(.cell(row, column)))
                    } else if editable && row == state.row && column == state.column {
                        focusInput()
                    } else {
                        select(row: row, column: column)
                    }
                },
                selectRow: editable ? { row in
                    if canPointFormula { pointTarget(.rows(row, row)) }
                    else { select(row: row, column: 0) }
                } : nil,
                selectColumn: editable ? { column in
                    if canPointFormula { pointTarget(.columns(column, column)) }
                    else { select(row: 0, column: column) }
                } : nil
            )
            .id(state.index)
            SheetTabs(names: workbook.sheets.map(\.name), current: Binding(get: { state.index }, set: { index in
                if canPointFormula {
                    if originCell == nil { originCell = (state.index, state.row, state.column) }
                    state.index = index
                    editing = true
                } else {
                    commitIfNeeded()
                    state.index = index
                }
            }), commands: editable ? SheetCommands(model: model, file: file) : nil)
            if sizeClass == .regular {
                EditorStatusBar(text: selectionSummary, identifier: "sheet-summary")
            }
        }
        .onChange(of: sheet, initial: true) { _, new in
            grid = new.map { Sheets.grid($0, editable: editable) } ?? []
            if originCell == nil {
                Task { await readInput() }
            }
        }
        // The cells' formatting (bold, colours, borders, alignment) for the grid, read again after each change.
        .task(id: "\(state.index)/\(file.bytes.hashValue)") {
            let bytes = file.bytes, ext = file.ext, sheet = state.index
            let rows = grid.count, columns = grid.first?.count ?? 0
            let read = (try? await Engine.run { SheetLooks.load(bytes: bytes, ext: ext, sheet: sheet, rows: rows, columns: columns) }) ?? [:]
            if !Task.isCancelled { looks = read }
        }
        .onChange(of: state.editCellRequest) { _, _ in focusInput() }
        // The cell's settings replace the keyboard: opening the inspector ends typing in the formula bar.
        .onChange(of: state.inspector) { _, open in if open { editing = false } }
        .alert(tr("editor_go_to_cell"), isPresented: $goTo) {
            TextField("A1", text: $goToText)
                .textInputAutocapitalization(.characters)
                .autocorrectionDisabled()
                .accessibilityIdentifier("go-to-cell")
            Button(tr("text_go")) { goToCell() }
            Button(tr("cancel"), role: .cancel) {}
        }
    }

    private var note: some View {
        VStack(alignment: .leading, spacing: 4) {
            if workbook.readOnly { Text(tr(file.ext == "xls" ? "sheet_read_only" : "sheet_signed_read_only")) }
            if sheet?.truncated == true { Text(tr("sheet_truncated", Engine.maxRows, Engine.maxCols)) }
        }
        .font(.footnote)
        .foregroundStyle(.secondary)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal)
        .padding(.vertical, 8)
        .background(Color(.secondarySystemBackground))
        .accessibilityIdentifier("sheet-note")
    }

    /// The address chip (tap: go to a cell) and the selected cell's input.
    private var formulaBar: some View {
        HStack(spacing: 8) {
            Button { goToText = state.address; goTo = true } label: {
                Text(state.address)
                    .font(.footnote.monospaced().weight(.medium))
                    .padding(.horizontal, 10)
                    .frame(minWidth: 52, minHeight: 30)
                    .background(Color(.tertiarySystemFill), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    .frame(minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(tr("editor_cell", state.address))
            .accessibilityIdentifier("cell-address")
            Button {
                if originCell == nil { originCell = (state.index, state.row, state.column) }
                if !input.hasPrefix("=") { input = "=" + input }
                pointedRange = nil
                editing = true
            } label: {
                Image(suite: "function", side: 18)
                    .foregroundStyle(editing && input.hasPrefix("=") ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                    .frame(width: 32, height: 44)
            }
            .buttonStyle(.plain)
            .disabled(!editable)
            .accessibilityLabel(tr("mob_formula_keys"))
            .accessibilityIdentifier("formula-fx")
            TextField(tr("editor_formula"), text: Binding(
                get: { input },
                set: { next in
                    if next != input {
                        input = next
                        pointedRange = nil
                    }
                }
            ))
                .font(.body.monospaced())
                .focused($editing)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.next)
                .disabled(!editable)
                .onSubmit { commit(moveDown: true) }
                .accessibilityIdentifier("formula-field")
            if editing {
                Button {
                    if let orig = originCell {
                        originCell = nil
                        pointedRange = nil
                        state.index = orig.sheet
                        state.row = orig.row
                        state.column = orig.column
                    }
                    input = loadedInput
                    editing = false
                } label: { Image(suite: "close", side: 18).frame(width: 44, height: 44) }
                    .buttonStyle(.plain)
                    .accessibilityLabel(tr("cancel"))
                    .accessibilityIdentifier("formula-cancel")
            }
        }
        .padding(.horizontal, 10)
        .background(Color(.systemBackground))
        .onChange(of: editing) { was, now in if was && !now { commit(moveDown: false) } }
    }

    /// The selected cell's displayed value, or the column letter and row number for an empty cell.
    private var selectionSummary: String {
        let value = grid.indices.contains(state.row) && grid[state.row].indices.contains(state.column) ? grid[state.row][state.column] : ""
        return value.isEmpty ? state.address : state.address + " · " + value
    }

    private var canPointFormula: Bool {
        guard editable, editing else { return false }
        return Formula.canInsertReference(in: input, caretUTF16: (input as NSString).length, pointed: pointedRange)
    }

    private func pointTarget(_ target: Formula.PointTarget) {
        if originCell == nil { originCell = (state.index, state.row, state.column) }
        let crossSheet: String? = if let orig = originCell, orig.sheet != state.index, workbook.sheets.indices.contains(state.index) {
            workbook.sheets[state.index].name
        } else {
            nil
        }
        let end = (input as NSString).length
        let res = Formula.insertReference(
            in: input,
            selectionUTF16: NSRange(location: end, length: 0),
            pointed: pointedRange,
            sheet: crossSheet,
            target: target,
            replace: false
        )
        input = res.text
        pointedRange = res.pointed
        editing = true
    }

    private func focusInput() {
        guard editable else { return }
        if originCell == nil { originCell = (state.index, state.row, state.column) }
        editing = true
    }

    private func select(row: Int, column: Int) {
        commitIfNeeded()
        state.row = row
        state.column = column
        Task { await readInput() }
    }

    private func goToCell() {
        let text = goToText.trimmingCharacters(in: .whitespaces).uppercased()
        guard let match = text.firstMatch(of: /^([A-Z]{1,3})([0-9]{1,7})$/),
              let row = Int(match.2), row >= 1 else { return model.notify(tr("editor_bad_cell", goToText), error: true) }
        var column = 0
        for scalar in match.1.unicodeScalars { column = column * 26 + Int(scalar.value) - 64 }
        select(row: min(row - 1, Engine.maxRows - 1), column: min(column - 1, Engine.maxCols - 1))
    }

    private func readInput() async {
        let bytes = file.bytes, ext = file.ext, sheet = state.index, address = state.address
        let value = editable ? (try? await Engine.run { try officeRead(bytes: bytes, ext: ext, index: UInt32(sheet), address: address) })?.text : nil
        guard address == state.address, sheet == state.index else { return }
        let shown = value ?? (grid.indices.contains(state.row) && grid[state.row].indices.contains(state.column) ? grid[state.row][state.column] : "")
        loadedInput = shown
        // While typing, an untouched field (just moved into) takes the cell's contents too.
        if !editing || input.isEmpty { input = shown }
    }

    private func commitIfNeeded() {
        if input != loadedInput { commit(moveDown: false) }
    }

    /// Writes the input into the selected cell (a formula when it starts with =) as one Undo step.
    private func commit(moveDown: Bool) {
        if let orig = originCell {
            state.index = orig.sheet
            state.row = orig.row
            state.column = orig.column
        }
        originCell = nil
        pointedRange = nil
        let text = input, sheet = state.index, address = state.address, source = file
        let changed = editable && text != loadedInput
        if moveDown {
            state.row = min(state.row + 1, Engine.maxRows - 1)
            editing = true
        }
        // The next cell starts from its own contents (read below), never from what was typed into this one.
        if moveDown || !changed {
            input = ""
            loadedInput = ""
        } else {
            loadedInput = text
        }
        guard changed else {
            Task { await readInput() }
            return
        }
        Task {
            defer { Task { await readInput() } }
            do {
                let field = OfficeField(count: 0, title: "", text: text, notes: "")
                let bytes = try await Engine.run { try officeWrite(bytes: source.bytes, ext: source.ext, index: UInt32(sheet), address: address, field: field) }
                try await model.replace(source, with: bytes)
            } catch is CancellationError {
            } catch {
                model.notify(error.engineMessage, error: true)
            }
        }
    }
}

/// The selected cell's settings: its input (a value or a formula), what it shows, and Clear. Applies at once.
struct CellInspector: View {
    @Environment(AppModel.self) private var model
    @Environment(EditorState.self) private var state
    let file: OpenedFile
    let workbook: Workbook
    @State private var input = ""
    @State private var loaded = ""
    @State private var page: CellPage = .cell

    private var shown: String {
        guard workbook.sheets.indices.contains(state.index) else { return "" }
        return workbook.sheets[state.index].cells.first { Int($0.row) == state.row && Int($0.col) == state.column }?.text ?? ""
    }

    var body: some View {
        Form {
            Section {
                Picker(tr("xls_tab_cell"), selection: $page) {
                    ForEach(CellPage.allCases) { Text($0.title).tag($0) }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .accessibilityIdentifier("cell-page")
            }
            .listRowBackground(Color.clear)
            .listRowInsets(EdgeInsets(top: 0, leading: 0, bottom: 0, trailing: 0))
            if page == .cell { cellPage } else {
                CellFormatPage(file: file, page: page, editable: !workbook.readOnly)
            }
        }
        .task(id: "\(state.index)/\(state.address)/\(file.bytes.count)/\(file.bytes.hashValue)") { await read() }
    }

    @ViewBuilder
    private var cellPage: some View {
            Section(tr("editor_formula")) {
                TextField(tr("editor_formula"), text: $input, axis: .vertical)
                    .font(.body.monospaced())
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .disabled(workbook.readOnly)
                    .onSubmit(apply)
                    .accessibilityIdentifier("inspector-formula")
                if input != loaded {
                    Button(tr("markup_apply"), action: apply).accessibilityIdentifier("inspector-apply")
                }
            }
            Section(tr("editor_shown_value")) {
                Text(shown.isEmpty ? tr("sheet_empty_cell") : shown)
                    .foregroundStyle(shown.isEmpty ? .secondary : .primary)
                    .accessibilityIdentifier("inspector-value")
            }
            if !workbook.readOnly && !(loaded.isEmpty && shown.isEmpty) {
                Section {
                    Button(role: .destructive) { input = ""; apply() } label: { Label(tr("editor_clear_cell"), suite: "trash") }
                        .accessibilityIdentifier("inspector-clear")
                }
            }
    }

    private func read() async {
        let bytes = file.bytes, ext = file.ext, sheet = state.index, address = state.address
        let value = workbook.readOnly ? shown : ((try? await Engine.run { try officeRead(bytes: bytes, ext: ext, index: UInt32(sheet), address: address) })?.text ?? "")
        loaded = value
        input = value
    }

    private func apply() {
        let text = input, sheet = state.index, address = state.address, source = file
        guard text != loaded else { return }
        loaded = text
        Task {
            do {
                let field = OfficeField(count: 0, title: "", text: text, notes: "")
                let bytes = try await Engine.run { try officeWrite(bytes: source.bytes, ext: source.ext, index: UInt32(sheet), address: address, field: field) }
                try await model.replace(source, with: bytes)
            } catch is CancellationError {
            } catch {
                model.notify(error.engineMessage, error: true)
            }
        }
    }
}

/// Rows are lazy; the column letters stay pinned at the top while scrolling. The selected cell has the accent frame
/// and its column letter and row number are highlighted.
struct SheetGrid: View {
    let grid: [[String]]
    var looks: [CellKey: CellLook] = [:]
    var selected: (Int, Int)? = nil
    var select: ((Int, Int) -> Void)? = nil
    var selectRow: ((Int) -> Void)? = nil
    var selectColumn: ((Int) -> Void)? = nil
    @ScaledMetric(relativeTo: .footnote) private var scaledRowHeight: CGFloat = 36
    @ScaledMetric(relativeTo: .footnote) private var cellWidth: CGFloat = 104
    @ScaledMetric(relativeTo: .footnote) private var headerWidth: CGFloat = 46
    /// At least 44 pt to touch; 46 keeps rows above it when the grid starts at a fractional offset.
    private var rowHeight: CGFloat { max(46, scaledRowHeight) }

    var body: some View {
        let columns = grid.first?.count ?? 0
        ScrollView([.horizontal, .vertical]) {
            LazyVStack(alignment: .leading, spacing: 0, pinnedViews: [.sectionHeaders]) {
                Section {
                    ForEach(grid.indices, id: \.self) { row in
                        HStack(spacing: 0) {
                            if let selectRow {
                                Button { selectRow(row) } label: {
                                    header(String(row + 1), width: headerWidth, active: selected?.0 == row)
                                }
                                .buttonStyle(.plain)
                            } else {
                                header(String(row + 1), width: headerWidth, active: selected?.0 == row)
                            }
                            ForEach(0..<columns, id: \.self) { column in
                                let text = grid[row][column]
                                let isSelected = selected?.0 == row && selected?.1 == column
                                Group {
                                    if let select {
                                        Button { select(row, column) } label: {
                                            cell(text, look: looks[CellKey(row: row, column: column)], selected: isSelected).contentShape(Rectangle())
                                        }
                                        .buttonStyle(.plain)
                                    } else { cell(text, look: looks[CellKey(row: row, column: column)], selected: isSelected) }
                                }
                                .accessibilityLabel("\(Sheets.columnName(column))\(row + 1)")
                                .accessibilityValue(text.isEmpty ? tr("sheet_empty_cell") : text)
                                .accessibilityAddTraits(isSelected ? .isSelected : [])
                                .accessibilityIdentifier("cell-\(row)-\(column)")
                                .accessibilityHidden(select == nil && text.isEmpty)
                            }
                        }
                    }
                } header: {
                    HStack(spacing: 0) {
                        header("", width: headerWidth, active: false)
                        ForEach(0..<columns, id: \.self) { column in
                            if let selectColumn {
                                Button { selectColumn(column) } label: {
                                    header(Sheets.columnName(column), width: cellWidth, active: selected?.1 == column)
                                }
                                .buttonStyle(.plain)
                            } else {
                                header(Sheets.columnName(column), width: cellWidth, active: selected?.1 == column)
                            }
                        }
                    }
                }
            }
        }
        .defaultScrollAnchor(.topLeading)
        .background(Color(.systemBackground))
        .accessibilityIdentifier("sheet-grid")
    }

    private func header(_ text: String, width: CGFloat, active: Bool) -> some View {
        Text(text)
            .font(.footnote.weight(.semibold))
            .foregroundStyle(active ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
            .lineLimit(1)
            .frame(width: width, height: rowHeight)
            .background(active ? AnyShapeStyle(.tint.opacity(0.12)) : AnyShapeStyle(Color(.secondarySystemBackground)))
            .overlay(Rectangle().stroke(Color(.separator), lineWidth: 0.5))
            .accessibilityHidden(true)
    }

    private func cell(_ text: String, look: CellLook?, selected: Bool) -> some View {
        let look = look ?? CellLook()
        let alignment: Alignment = switch look.align {
        case "left": .leading
        case "center": .center
        case "right": .trailing
        default: Sheets.looksNumeric(text) ? .trailing : .leading
        }
        return Text(text)
            .font(.footnote.weight(look.bold ? .bold : .regular))
            .italic(look.italic)
            .underline(look.underline)
            .foregroundStyle(look.color.map { AnyShapeStyle($0) } ?? AnyShapeStyle(.primary))
            .lineLimit(1)
            .padding(.horizontal, 6)
            .frame(width: cellWidth, height: rowHeight, alignment: alignment)
            .background(look.background ?? .clear)
            .overlay(Rectangle().stroke(Color(.separator).opacity(0.6), lineWidth: 0.5))
            .overlay { if look.borders != 0 { CellBorders(mask: look.borders).stroke(Color.primary, lineWidth: 1.2) } }
            .overlay { if selected { Rectangle().stroke(.tint, lineWidth: 2) } }
    }
}

/// Sheet tabs along the bottom edge: the active tab hangs from the grid (same white, no top edge, a frame on its
/// sides and bottom); the others sit on the grey strip.
struct SheetTabs: View {
    let names: [String]
    @Binding var current: Int
    /// Add, rename and delete (nil for read-only workbooks and previews).
    var commands: SheetCommands? = nil
    @State private var renaming: Int?
    @State private var newName = ""
    @State private var deleting: Int?

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 0) {
                ForEach(names.indices, id: \.self) { index in
                    let selected = index == current
                    Button {
                        current = index
                    } label: {
                        Text(names[index])
                            .font(.subheadline.weight(selected ? .semibold : .regular))
                            .foregroundStyle(selected ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
                            .padding(.horizontal, 16)
                            .frame(minHeight: 40)
                            .background {
                                if selected {
                                    UnevenRoundedRectangle(bottomLeadingRadius: 7, bottomTrailingRadius: 7, style: .continuous)
                                        .fill(Color(.systemBackground))
                                        .overlay(HangingTabEdge().stroke(Color(.separator), lineWidth: 0.75))
                                        .shadow(color: .black.opacity(0.08), radius: 1.5, y: 1)
                                }
                            }
                            .frame(minHeight: 44, alignment: .top)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .contextMenu {
                        if commands != nil {
                            Button { newName = names[index]; renaming = index } label: { Label(tr("sheet_rename"), suite: "rename") }
                            if names.count > 1 {
                                Button(role: .destructive) { deleting = index } label: { Label(tr("sheet_delete"), suite: "trash") }
                            }
                        }
                    }
                    .accessibilityAddTraits(selected ? .isSelected : [])
                    .accessibilityIdentifier("sheet-tab-\(index)")
                    if index + 1 < names.count && index != current && index + 1 != current {
                        Divider().frame(height: 18)
                    }
                }
            }
            .padding(.horizontal, 10)
        }
        .safeAreaInset(edge: .trailing, spacing: 0) {
            if let commands {
                Button {
                    Task { if await commands.add(count: names.count) { current = names.count } }
                } label: {
                    Image(suite: "plus").frame(width: 44, height: 44).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(tr("sheet_add"))
                .accessibilityIdentifier("sheet-add")
            }
        }
        .alert(tr("sheet_rename"), isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
            TextField(tr("sheet_name"), text: $newName)
                .accessibilityIdentifier("sheet-rename-field")
            Button(tr("done")) {
                if let index = renaming, let commands { Task { _ = await commands.rename(index, to: newName) } }
                renaming = nil
            }
            .accessibilityIdentifier("sheet-rename-done")
            Button(tr("cancel"), role: .cancel) { renaming = nil }
        }
        .confirmationDialog(tr("sheet_delete"), isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
                            titleVisibility: .visible) {
            Button(tr("sheet_delete"), role: .destructive) {
                if let index = deleting, let commands {
                    Task { if await commands.delete(index) { current = max(0, min(current, names.count - 2)) } }
                }
                deleting = nil
            }
            .accessibilityIdentifier("sheet-delete-confirm")
        } message: {
            Text(tr("sheet_delete_confirm", deleting.map { names.indices.contains($0) ? names[$0] : "" } ?? ""))
        }
        // The strip's top line runs under the active tab, which covers it: the tab hangs from the grid.
        .background {
            Color(.secondarySystemBackground).overlay(alignment: .top) { Rectangle().fill(Color(.separator)).frame(height: 0.75) }
        }
    }
}

/// The borders a cell has (top 1, right 2, bottom 4, left 8).
private struct CellBorders: Shape {
    let mask: Int
    func path(in rect: CGRect) -> Path {
        var path = Path()
        if mask & 1 != 0 { path.move(to: CGPoint(x: rect.minX, y: rect.minY)); path.addLine(to: CGPoint(x: rect.maxX, y: rect.minY)) }
        if mask & 2 != 0 { path.move(to: CGPoint(x: rect.maxX, y: rect.minY)); path.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY)) }
        if mask & 4 != 0 { path.move(to: CGPoint(x: rect.minX, y: rect.maxY)); path.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY)) }
        if mask & 8 != 0 { path.move(to: CGPoint(x: rect.minX, y: rect.minY)); path.addLine(to: CGPoint(x: rect.minX, y: rect.maxY)) }
        return path
    }
}

/// The sides and bottom of a hanging tab (its top edge is open to the grid).
private struct HangingTabEdge: Shape {
    func path(in rect: CGRect) -> Path {
        let r: CGFloat = 7
        var path = Path()
        path.move(to: CGPoint(x: rect.minX, y: rect.minY))
        path.addLine(to: CGPoint(x: rect.minX, y: rect.maxY - r))
        path.addQuadCurve(to: CGPoint(x: rect.minX + r, y: rect.maxY), control: CGPoint(x: rect.minX, y: rect.maxY))
        path.addLine(to: CGPoint(x: rect.maxX - r, y: rect.maxY))
        path.addQuadCurve(to: CGPoint(x: rect.maxX, y: rect.maxY - r), control: CGPoint(x: rect.maxX, y: rect.maxY))
        path.addLine(to: CGPoint(x: rect.maxX, y: rect.minY))
        return path
    }
}
