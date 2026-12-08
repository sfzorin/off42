import AppKit
import Shared

@objc(SheetDocument)
final class SheetDocument: NSDocument {
    var workbook = Workbook()

    override init() {
        super.init()
        workbook.sheets = [Sheet(name: L("Sheet%d", 1))]
    }

    override class var autosavesInPlace: Bool { false }

    var editor: SheetWindowController? { windowControllers.first as? SheetWindowController }

    override var isDocumentEdited: Bool {
        if super.isDocumentEdited { return true }
        guard let editor, let pending = editor.grid.pendingEdit else { return false }
        return pending.text != editor.editText(at: pending.cell)
    }

    override func makeWindowControllers() {
        let controller = SheetWindowController()
        addWindowController(controller)
        if let root = controller.window?.contentView { signatureState.install(in: root) }
    }

    override func read(from url: URL, ofType typeName: String) throws {
        try super.read(from: url, ofType: typeName)
        signatureState.load(url)
    }

    // MARK: Digital signatures (Office/OpenDocument XMLDSig, Shared)

    lazy var signatureState = DocumentSignatureState(document: self)

    override func updateChangeCount(_ change: NSDocument.ChangeType) {
        super.updateChangeCount(change)
        if change == .changeDone { signatureState.didEdit() }
    }

    override func save(_ sender: Any?) {
        guard signatureState.confirmSave() else { return }
        // A new workbook is saved through the same panel as Save As: every format, with its loss warning.
        if fileURL == nil, let editor, editor.window != nil { editor.runSaveAsPanel(); return }
        super.save(sender)
    }

    /// File › Save As…: format choice (CSV, TSV and PDF included), loss warning and options in the panel (SaveAs.swift).
    override func saveAs(_ sender: Any?) {
        guard let editor, editor.window != nil else { super.saveAs(sender); return }
        editor.runSaveAsPanel()
    }

    /// Delimiter chosen in Save As for a CSV conversion (nil: comma).
    var csvDelimiter: Character?

    private static let workbookType = "org.openxmlformats.spreadsheetml.sheet"

    private var needsWorkbookFormat: Bool {
        workbook.sheets.count > 1 && fileType.map(Self.isCSV) == true
    }

    private static var multipleSheetsMessage: String {
        L("CSV and TSV store one sheet. Save the workbook as XLSX or ODS to keep all sheets, or save the current sheet as CSV with Save As.")
    }

    // Close and Quit use this entry point as well as the Save command. Keep AppKit's
    // completion delegate so cancelling Save As also cancels the pending close.
    override func save(withDelegate delegate: Any?, didSave didSaveSelector: Selector?, contextInfo: UnsafeMutableRawPointer?) {
        if needsWorkbookFormat {
            runModalSavePanel(for: .saveAsOperation, delegate: delegate, didSave: didSaveSelector, contextInfo: contextInfo)
        } else {
            super.save(withDelegate: delegate, didSave: didSaveSelector, contextInfo: contextInfo)
        }
    }

    override func writableTypes(for saveOperation: NSDocument.SaveOperationType) -> [String] {
        let types = super.writableTypes(for: saveOperation)
        if needsWorkbookFormat { return [Self.workbookType, "org.oasis-open.opendocument.spreadsheet"] }
        return workbook.sheets.count > 1 ? types.filter { !Self.isCSV($0) } : types
    }

    override func prepareSavePanel(_ savePanel: NSSavePanel) -> Bool {
        guard super.prepareSavePanel(savePanel) else { return false }
        if needsWorkbookFormat {
            savePanel.message = Self.multipleSheetsMessage
            savePanel.isExtensionHidden = false
        }
        return true
    }

    override var autosavingFileType: String? {
        needsWorkbookFormat ? Self.workbookType : super.autosavingFileType
    }

    override func save(to url: URL, ofType typeName: String, for saveOperation: NSDocument.SaveOperationType,
                       completionHandler: @escaping (Error?) -> Void) {
        super.save(to: url, ofType: typeName, for: saveOperation) { [weak self] error in
            if error == nil, saveOperation == .saveOperation || saveOperation == .saveAsOperation { self?.signatureState.didSave() }
            completionHandler(error)
        }
    }

    @objc func signDocumentAction(_ sender: Any?) { signatureState.sign() }
    @objc func showSignaturesAction(_ sender: Any?) { signatureState.showDetails() }

    static func isCSV(_ typeName: String) -> Bool {
        let t = typeName.lowercased()
        return t.contains("separated-values") || t.contains("csv") || t.contains("tsv")
    }

    override func read(from data: Data, ofType typeName: String) throws {
        let restored = Calculator.recalculate(try SpreadsheetFile.read(data, typeName: typeName))
        // Failed reads leave the live editor intact; successful Revert discards its draft.
        editor?.grid.cancelEdit()
        workbook = restored
        if let editor {
            editor.workbookDidChange()
            editor.restoreView()
            editor.restoreSplit()
        }
    }

    override func data(ofType typeName: String) throws -> Data {
        editor?.grid.commitEdit(move: nil)
        if editor?.grid.isEditing == true {
            throw NSError(domain: "XLS42", code: 1, userInfo: [NSLocalizedDescriptionKey: editor?.lastAlertMessage ?? L("Invalid value")])
        }
        editor?.storeSplit()
        editor?.storeView()
        if typeName.lowercased() == "public.xml" || typeName.lowercased() == "excel 2003 xml spreadsheet" { return try SpreadsheetML.write(workbook) }
        if Self.isCSV(typeName) {
            guard workbook.sheets.count == 1 else {
                throw NSError(domain: "XLS42", code: 2, userInfo: [NSLocalizedDescriptionKey: Self.multipleSheetsMessage])
            }
            let delimiter: Character = SpreadsheetFile.isTSV(typeName) ? "\t" : csvDelimiter ?? ","
            return try XLSX.writeCSV(workbook.sheets[0], delimiter: delimiter, date1904: workbook.date1904)
        }
        return try SpreadsheetFile.writePackage(workbook, ods: typeName.contains("opendocument") || typeName.lowercased().hasSuffix("ods"))
    }

    /// Applies an undoable change to the workbook, recalculates and refreshes the window.
    func change(_ name: String, recalc: Bool = true, _ body: (inout Workbook) -> Void) {
        let old = workbook
        body(&workbook)
        // Formatting-only changes don't need a recalculation (big sheets stay fast).
        if recalc { workbook = Calculator.recalculate(workbook) }
        undoManager?.beginUndoGrouping()
        undoManager?.registerUndo(withTarget: self) { $0.restore(old, name: name) }
        undoManager?.setActionName(name)
        undoManager?.endUndoGrouping()
        editor?.workbookDidChange()
    }

    private func restore(_ wb: Workbook, name: String) {
        let current = workbook
        workbook = wb
        undoManager?.registerUndo(withTarget: self) { $0.restore(current, name: name) }
        undoManager?.setActionName(name)
        editor?.workbookDidChange()
    }

    /// Non-undoable live update (column resize preview).
    func preview(_ body: (inout Workbook) -> Void) {
        body(&workbook)
        editor?.grid.rebuildLayout()
    }

    override func printOperation(withSettings printSettings: [NSPrintInfo.AttributeKey: Any]) throws -> NSPrintOperation {
        editor?.grid.commitEdit(move: nil)
        if editor?.grid.isEditing == true { throw NSError(domain: "XLS42", code: 1, userInfo: [NSLocalizedDescriptionKey: editor?.lastAlertMessage ?? L("Invalid value")]) }
        let options = SheetExport.Options.saved
        if options.scope == .selection, editor == nil { options.scope = .sheet }
        let info = SheetExport.printInfo(from: printInfo)
        let view = SheetPrintView(workbook: workbook, activeSheet: editor?.sheetIndex ?? 0,
                                  selection: editor?.printSelection, options: options)
        view.prepare(info)
        let op = NSPrintOperation(view: view, printInfo: info)
        op.jobTitle = displayName
        op.printPanel.options.formUnion([.showsPaperSize, .showsOrientation, .showsScaling, .showsPreview, .showsPageSetupAccessory])
        op.printPanel.addAccessoryController(SheetPrintAccessory(options: options))
        ProductionPrint.install(on: op)
        return op
    }

}
