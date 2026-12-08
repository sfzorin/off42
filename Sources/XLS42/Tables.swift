import AppKit
import Shared

/// Insert › Table (approved 2026-12-08): the selected range — or the block of filled cells around the cursor —
/// becomes a table: a bold header row with filter buttons, banded rows and a totals row. Everything is ordinary
/// workbook content (cell formatting, an AutoFilter, a conditional-format band rule and SUBTOTAL formulas), so it
/// keeps working after sorting and filtering and is saved the same way in .xlsx, .ods and .xml.
extension SheetWindowController {
    static let tableHeaderFill = NSColor(srgbRed: 0.85, green: 0.90, blue: 0.97, alpha: 1)
    static let tableBandFill = NSColor(srgbRed: 0.95, green: 0.97, blue: 0.99, alpha: 1)
    static let tableLine = NSColor(srgbRed: 0.55, green: 0.66, blue: 0.82, alpha: 1)

    /// The filled block around a cell (Excel's "current region"): grows while a neighbouring row or column has data.
    func currentRegion(around ref: CellRef) -> CellRange {
        func filled(_ r: Int, _ c: Int) -> Bool { r >= 0 && c >= 0 && !sheet[CellRef(row: r, col: c)].value.isEmpty }
        var top = ref.row, bottom = ref.row, left = ref.col, right = ref.col
        var grew = true
        while grew {
            grew = false
            if (left...right).contains(where: { filled(top - 1, $0) }) || (top > 0 && (filled(top - 1, left - 1) || filled(top - 1, right + 1))) { top -= 1; grew = true }
            if (left...right).contains(where: { filled(bottom + 1, $0) }) || filled(bottom + 1, left - 1) || filled(bottom + 1, right + 1) { bottom += 1; grew = true }
            if (top...bottom).contains(where: { filled($0, left - 1) }) { left -= 1; grew = true }
            if (top...bottom).contains(where: { filled($0, right + 1) }) { right += 1; grew = true }
            if bottom - top > 100_000 || right - left > 16_000 { break }
        }
        return CellRange(CellRef(row: max(0, top), col: max(0, left)), CellRef(row: bottom, col: right))
    }

    @objc func insertTableAction(_ sender: Any?) {
        guard let doc, grid.commitEdit(move: nil) else { return }
        let range = grid.selection.count > 1 ? clampedSelection : currentRegion(around: grid.active)
        guard range.rows.count >= 2 else {
            let alert = NSAlert()
            alert.messageText = L("Select the cells for the table")
            alert.informativeText = L("A table needs a header row and at least one row of data.")
            if let window { alert.beginSheetModal(for: window) } else { alert.runModal() }
            return
        }
        guard guardCellOperation(range), guardEditable(range) else { return }
        let i = sheetIndex
        let body = CellRange(CellRef(row: range.start.row + 1, col: range.start.col), range.end)
        let totalsRow = range.end.row + 1
        let totalsFree = range.cols.allSatisfy { sheet[CellRef(row: totalsRow, col: $0)].isBlank }
        doc.change(L("Insert Table")) { wb in
            var s = wb.sheets[i]
            let line = BorderSide(style: "thin", color: Self.tableLine)
            for c in range.cols {
                let ref = CellRef(row: range.start.row, col: c)
                var header = s[ref]
                if header.value.isEmpty {
                    let name = L("Column %d", c - range.start.col + 1)
                    header.input = name
                    header.value = .string(name)
                }
                header.style.bold = true
                header.style.fill = Self.tableHeaderFill
                header.style.bottom = line
                s[ref] = header
            }
            // Banded rows that follow sorting and filtering: a conditional format on the body.
            s.conditionalFormats.append(ConditionalFormat(range: body, kind: .expression("MOD(ROW(),2)=\((body.start.row + 2) % 2)"),
                                                          fill: Self.tableBandFill))
            s.autoFilter = range
            s.filterValues = [:]
            s.customFilters = [:]
            s.filterHidden = []
            if totalsFree {
                for c in range.cols {
                    let ref = CellRef(row: totalsRow, col: c)
                    var cell = Cell()
                    let numeric = body.rows.contains { r in
                        let v = s[CellRef(row: r, col: c)]
                        if case .number = v.value { return true }
                        return false
                    }
                    if c == range.start.col && !numeric {
                        cell.input = L("Total")
                        cell.value = .string(cell.input)
                    } else if numeric {
                        let column = CellRange(CellRef(row: body.start.row, col: c), CellRef(row: body.end.row, col: c))
                        cell.input = "=SUBTOTAL(109,\(column.a1))"
                        cell.style.numberFormat = s[CellRef(row: body.start.row, col: c)].style.numberFormat
                    }
                    cell.style.bold = true
                    cell.style.top = BorderSide(style: "medium", color: Self.tableLine)
                    s[ref] = cell
                }
            }
            wb.sheets[i] = s
        }
        grid.select(range.start)
        grid.select(totalsFree ? CellRef(row: totalsRow, col: range.end.col) : range.end, extend: true)
        grid.needsDisplay = true
    }
}
