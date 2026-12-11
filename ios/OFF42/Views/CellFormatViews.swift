import SwiftUI

/// How a cell looks in the grid: the formatting the engine keeps for it (bold, italic, underline, alignment, text and
/// fill colours, borders), read from the workbook's edit snapshot.
struct CellLook: Equatable {
    var bold = false
    var italic = false
    var underline = false
    var align = ""
    var color: Color?
    var background: Color?
    /// Top 1, right 2, bottom 4, left 8.
    var borders = 0
}

struct CellKey: Hashable {
    let row: Int
    let column: Int
}

enum SheetLooks {
    /// The formatted cells of one sheet (cells with the default look are left out). Empty when the engine's edit
    /// session does not open the format (it reads XLSX and ODS).
    static func load(bytes: Data, ext: String, sheet: Int, rows: Int, columns: Int) -> [CellKey: CellLook] {
        guard let session = try? EditSession.open(bytes: bytes, ext: ext),
              let json = try? session.snapshot(optionsJson: #"{"sheet":\#(sheet),"maxRows":\#(max(rows, 1)),"maxCols":\#(max(columns, 1))}"#),
              let root = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any] else { return [:] }
        let sheetObject = (root["sheet"] as? [String: Any]) ?? root
        var looks: [CellKey: CellLook] = [:]
        // Conditional formats and table styles show over the cell's own style.
        for key in ["styles", "rendered"] {
            for entry in (sheetObject[key] as? [[Any]]) ?? [] {
                guard entry.count == 3, let row = entry[0] as? Int, let column = entry[1] as? Int,
                      let style = entry[2] as? [String: Any] else { continue }
                looks[CellKey(row: row, column: column)] = look(style)
            }
        }
        return looks
    }

    static func look(_ style: [String: Any]) -> CellLook {
        CellLook(bold: style["bold"] as? Bool ?? false,
                 italic: style["italic"] as? Bool ?? false,
                 underline: style["underline"] as? Bool ?? false,
                 align: style["align"] as? String ?? "",
                 color: (style["color"] as? String).flatMap(Color.init(hex:)),
                 background: (style["background"] as? String).flatMap(Color.init(hex:)),
                 borders: style["borders"] as? Int ?? 0)
    }
}

extension Color {
    /// "#RRGGBB".
    init?(hex: String) {
        let digits = hex.trimmingCharacters(in: CharacterSet(charactersIn: "#"))
        guard digits.count == 6, let value = UInt32(digits, radix: 16) else { return nil }
        self.init(red: Double((value >> 16) & 0xFF) / 255, green: Double((value >> 8) & 0xFF) / 255, blue: Double(value & 0xFF) / 255)
    }
}

/// The inspector's pages for a cell (approved: Cell, Number, Text, Fill, Borders), as on the Mac.
enum CellPage: String, CaseIterable, Identifiable {
    case cell, number, text, fill, borders
    var id: String { rawValue }
    var title: String {
        switch self {
        case .cell: return tr("xls_tab_cell")
        case .number: return tr("xls_tab_number")
        case .text: return tr("view_text")
        case .fill: return tr("xls_tab_fill")
        case .borders: return tr("xls_tab_borders")
        }
    }
}

/// The number formats offered (the engine composes decimals, the thousands separator and red negatives into them).
enum NumberKind: String, CaseIterable, Identifiable {
    case general, number, currency, percent, date, text
    var id: String { rawValue }

    var title: String {
        switch self {
        case .general: return tr("fmt_general")
        case .number: return tr("xls_tab_number")
        case .currency: return tr("fmt_currency")
        case .percent: return tr("fmt_percent")
        case .date: return tr("fmt_date")
        case .text: return tr("view_text")
        }
    }

    /// The base code for the kind; decimals and the rest are added by the engine.
    var code: String {
        switch self {
        case .general: return "General"
        case .number: return "0"
        case .currency:
            let symbol = Locale.current.currencySymbol ?? "$"
            return ["$", "£", "¥", "₩", "₹"].contains(symbol) ? "\"\(symbol)\"0" : "0\" \(symbol)\""
        case .percent: return "0%"
        case .date: return Locale.current.region?.identifier == "US" ? "m/d/yyyy" : "dd.mm.yyyy"
        case .text: return "@"
        }
    }

    static func of(_ code: String) -> NumberKind {
        let lower = code.lowercased()
        if lower.isEmpty || lower == "general" { return .general }
        if lower == "@" { return .text }
        if lower.contains("%") { return .percent }
        if lower.contains("yy") || lower.contains("d") && lower.contains("m") { return .date }
        if lower.contains("\"") || lower.contains("[$") || code.contains("€") || code.contains("₽") { return .currency }
        return .number
    }

    var hasDecimals: Bool { self == .number || self == .currency || self == .percent }
}

/// Number, Text, Fill and Borders of the selected cell. Each change is written at once as one Undo step.
struct CellFormatPage: View {
    @Environment(AppModel.self) private var model
    @Environment(EditorState.self) private var state
    let file: OpenedFile
    let page: CellPage
    let editable: Bool
    @State private var format: CellFormat?

    static let swatches = ["#000000", "#5F6368", "#C0392B", "#E67E22", "#F1C40F", "#27AE60", "#2E86C1", "#8E44AD"]
    static let fills = ["#FFF2CC", "#FCE4D6", "#E2EFDA", "#DDEBF7", "#EDE2F6", "#F2F2F2", "#FFC7CE", "#C6EFCE"]

    var body: some View {
        Group {
            if let format {
                switch page {
                case .number: number(format)
                case .text: text(format)
                case .fill: fill(format)
                case .borders: borders(format)
                case .cell: EmptyView()
                }
            } else {
                Section { ProgressView().frame(maxWidth: .infinity) }
            }
        }
        .disabled(!editable)
        .task(id: "\(state.index)/\(state.address)/\(file.bytes.hashValue)") { await read() }
    }

    private func number(_ format: CellFormat) -> some View {
        let kind = NumberKind.of(format.numberFormat)
        return Group {
            Section {
                Picker(tr("xls_tab_number"), selection: Binding(get: { kind }, set: { new in
                    write { $0.numberFormat = new.code; if !new.hasDecimals { $0.decimals = 0; $0.thousands = false; $0.negativeRed = false } else if new != kind { $0.decimals = new == .percent ? 0 : 2 } }
                })) {
                    ForEach(NumberKind.allCases) { Text($0.title).tag($0) }
                }
                .pickerStyle(.inline)
                .labelsHidden()
                .accessibilityIdentifier("number-kind")
            }
            if kind.hasDecimals {
                Section {
                    Stepper(value: Binding(get: { Int(format.decimals) }, set: { value in write { $0.decimals = UInt8(clamping: value) } }), in: 0...10) {
                        LabeledContent(tr("fmt_decimals"), value: "\(format.decimals)")
                    }
                    .accessibilityIdentifier("number-decimals")
                    Toggle(tr("fmt_thousands"), isOn: Binding(get: { format.thousands }, set: { value in write { $0.thousands = value } }))
                        .accessibilityIdentifier("number-thousands")
                    Toggle(tr("fmt_negative_red"), isOn: Binding(get: { format.negativeRed }, set: { value in write { $0.negativeRed = value } }))
                        .accessibilityIdentifier("number-negative-red")
                } footer: {
                    Text(numberFormatCode(code: format.numberFormat, decimals: format.decimals, thousands: format.thousands, negativeRed: format.negativeRed))
                        .font(.footnote.monospaced())
                }
            }
        }
    }

    private func text(_ format: CellFormat) -> some View {
        Group {
            Section {
                HStack(spacing: 8) {
                    toggle("text_bold", "bold", format.bold, id: "format-bold") { $0.bold.toggle() }
                    toggle("text_italic", "italic", format.italic, id: "format-italic") { $0.italic.toggle() }
                    toggle("text_underline", "underline", format.underline, id: "format-underline") { $0.underline.toggle() }
                }
            }
            Section(tr("fmt_align")) {
                Picker(tr("fmt_align"), selection: Binding(get: { format.align.isEmpty ? "general" : format.align }, set: { value in write { $0.align = value } })) {
                    Text(tr("fmt_align_auto")).tag("general")
                    Text(tr("fmt_align_left")).tag("left")
                    Text(tr("fmt_align_center")).tag("center")
                    Text(tr("fmt_align_right")).tag("right")
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .accessibilityIdentifier("format-align")
                Toggle(tr("text_wrap_lines"), isOn: Binding(get: { format.wrap }, set: { value in write { $0.wrap = value } }))
                    .accessibilityIdentifier("format-wrap")
            }
            Section(tr("fmt_text_color")) {
                swatchRow(Self.swatches, selected: format.color, id: "text-color") { hex in write { $0.color = hex } }
            }
        }
    }

    private func fill(_ format: CellFormat) -> some View {
        Section(tr("xls_tab_fill")) {
            swatchRow(Self.fills + ["#FFFF00", "#BDD7EE"], selected: format.fill, id: "fill") { hex in write { $0.fill = hex } }
            Button { write { $0.fill = "" } } label: { Label(tr("fmt_no_fill"), suite: "close") }
                .disabled(format.fill.isEmpty)
                .accessibilityIdentifier("fill-none")
        }
    }

    private func borders(_ format: CellFormat) -> some View {
        Section(tr("xls_tab_borders")) {
            HStack(spacing: 12) {
                Button { write { $0.borderTop = true; $0.borderRight = true; $0.borderBottom = true; $0.borderLeft = true } } label: {
                    Text(tr("fmt_borders_all")).frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.bordered)
                .accessibilityIdentifier("borders-all")
                Button { write { $0.borderTop = false; $0.borderRight = false; $0.borderBottom = false; $0.borderLeft = false } } label: {
                    Text(tr("fmt_borders_none")).frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.bordered)
                .accessibilityIdentifier("borders-none")
            }
            Toggle(tr("fmt_border_top"), isOn: Binding(get: { format.borderTop }, set: { v in write { $0.borderTop = v } }))
                .accessibilityIdentifier("border-top")
            Toggle(tr("fmt_border_bottom"), isOn: Binding(get: { format.borderBottom }, set: { v in write { $0.borderBottom = v } }))
                .accessibilityIdentifier("border-bottom")
            Toggle(tr("fmt_border_left"), isOn: Binding(get: { format.borderLeft }, set: { v in write { $0.borderLeft = v } }))
                .accessibilityIdentifier("border-left")
            Toggle(tr("fmt_border_right"), isOn: Binding(get: { format.borderRight }, set: { v in write { $0.borderRight = v } }))
                .accessibilityIdentifier("border-right")
        }
    }

    private func toggle(_ key: String, _ symbol: String, _ on: Bool, id: String, _ change: @escaping (inout CellFormat) -> Void) -> some View {
        Button { write(change) } label: {
            Image(suite: symbol)
                .frame(maxWidth: .infinity, minHeight: 44)
                .foregroundStyle(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                .background(on ? AnyShapeStyle(.tint.opacity(0.15)) : AnyShapeStyle(Color(.tertiarySystemFill)),
                            in: RoundedRectangle(cornerRadius: 9, style: .continuous))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(tr(key))
        .accessibilityAddTraits(on ? .isSelected : [])
        .accessibilityIdentifier(id)
    }

    private func swatchRow(_ colors: [String], selected: String, id: String, pick: @escaping (String) -> Void) -> some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 44), spacing: 8)], spacing: 8) {
            ForEach(colors, id: \.self) { hex in
                Button { pick(hex) } label: {
                    Circle()
                        .fill(Color(hex: hex) ?? .clear)
                        .overlay(Circle().stroke(Color(.separator), lineWidth: 0.5))
                        .overlay { if selected.caseInsensitiveCompare(hex) == .orderedSame { Circle().stroke(.tint, lineWidth: 3).padding(-4) } }
                        .frame(width: 30, height: 30)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(hex)
                .accessibilityAddTraits(selected.caseInsensitiveCompare(hex) == .orderedSame ? .isSelected : [])
                .accessibilityIdentifier("\(id)-\(hex.dropFirst())")
            }
        }
        .padding(.vertical, 4)
    }

    private func read() async {
        let bytes = file.bytes, ext = file.ext, sheet = state.index, address = state.address
        format = try? await Engine.run { try spreadsheetCellFormat(bytes: bytes, ext: ext, sheet: UInt32(sheet), address: address) }
    }

    /// The new format goes into the cell at once (one Undo step); the page shows it straight away.
    private func write(_ change: (inout CellFormat) -> Void) {
        guard var next = format, editable else { return }
        change(&next)
        guard next != format else { return }
        format = next
        let source = file, sheet = state.index, address = state.address, value = next
        Task {
            do {
                let bytes = try await Engine.run {
                    try spreadsheetSetFormat(bytes: source.bytes, ext: source.ext, sheet: UInt32(sheet), range: address, format: value)
                }
                try await model.replace(source, with: bytes)
            } catch is CancellationError {
            } catch {
                model.notify(error.engineMessage, error: true)
                await read()
            }
        }
    }
}

/// Add, rename and delete sheets (one Undo step each), from the "+" tab and each tab's menu.
@MainActor
struct SheetCommands {
    let model: AppModel
    let file: OpenedFile

    func add(count: Int) async -> Bool {
        let source = file
        var number = count + 1
        let names = Set((try? spreadsheetOpen(bytes: source.bytes, kind: source.ext, maxRows: 1, maxCols: 1).sheets.map(\.name)) ?? [])
        while names.contains(tr("sheet_new_name", number)) { number += 1 }
        let name = tr("sheet_new_name", number)
        return await run { try spreadsheetAddSheet(bytes: source.bytes, ext: source.ext, name: name) }
    }

    func rename(_ sheet: Int, to name: String) async -> Bool {
        let source = file, name = name.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return false }
        return await run { try spreadsheetRenameSheet(bytes: source.bytes, ext: source.ext, sheet: UInt32(sheet), name: name) }
    }

    func delete(_ sheet: Int) async -> Bool {
        let source = file
        return await run { try spreadsheetDeleteSheet(bytes: source.bytes, ext: source.ext, sheet: UInt32(sheet)) }
    }

    private func run(_ work: @escaping @Sendable () throws -> Data) async -> Bool {
        do {
            let bytes = try await Engine.run(work)
            try await model.replace(file, with: bytes)
            return true
        } catch is CancellationError {
            return false
        } catch {
            model.notify(error.engineMessage, error: true)
            return false
        }
    }
}
