import AppKit
import Shared
import UniformTypeIdentifiers

/// A format File › Save As… writes. There is no separate Export: CSV, TSV and PDF are chosen here.
struct SheetSaveFormat: Equatable {
    let title: String
    let ext: String
    /// NSDocument type name (Info.plist content type).
    let typeName: String

    static let pdfType = "com.adobe.pdf"
    static let csvType = "public.comma-separated-values-text"
    static let tsvType = "public.tab-separated-values-text"

    var isPDF: Bool { typeName == Self.pdfType }
    var isDelimited: Bool { typeName == Self.csvType || typeName == Self.tsvType }

    static var all: [SheetSaveFormat] {
        [
            SheetSaveFormat(title: "Excel (.xlsx)", ext: "xlsx", typeName: "org.openxmlformats.spreadsheetml.sheet"),
            SheetSaveFormat(title: "OpenDocument (.ods)", ext: "ods", typeName: "org.oasis-open.opendocument.spreadsheet"),
            SheetSaveFormat(title: "Excel 2003 XML (.xml)", ext: "xml", typeName: "public.xml"),
            SheetSaveFormat(title: "CSV (.csv)", ext: "csv", typeName: csvType),
            SheetSaveFormat(title: "TSV (.tsv)", ext: "tsv", typeName: tsvType),
            SheetSaveFormat(title: "PDF (.pdf)", ext: "pdf", typeName: pdfType),
        ]
    }
}

extension SheetDocument {
    /// The format of the open file (first selected in Save As).
    var currentSaveFormatIndex: Int {
        let type = (fileType ?? "").lowercased()
        let all = SheetSaveFormat.all
        if type.contains("opendocument") || type.hasSuffix("ods") { return all.firstIndex { $0.ext == "ods" } ?? 0 }
        if type == "public.xml" || type.contains("2003") { return all.firstIndex { $0.ext == "xml" } ?? 0 }
        if Self.isCSV(type) { return all.firstIndex { $0.ext == (SpreadsheetFile.isTSV(type) ? "tsv" : "csv") } ?? 0 }
        return 0
    }

    /// The file is written beside the workbook and the window stays with it: PDF always, CSV/TSV when the
    /// workbook has more than one sheet (they store one).
    func savesCopy(_ format: SheetSaveFormat) -> Bool {
        format.isPDF || (format.isDelimited && workbook.sheets.count > 1)
    }

    /// One line shown in the save panel when the chosen format keeps less than the workbook has.
    func saveWarning(for format: SheetSaveFormat) -> String? {
        let name = fileURL?.lastPathComponent ?? displayName ?? L("Workbook")
        if format.isPDF { return L("PDF can't be edited. This window stays with %@; the PDF is saved alongside.", name) }
        guard format.isDelimited else { return nil }
        if workbook.sheets.count > 1 {
            return L("%@ keeps the values of the current sheet only. This window stays with %@; the file is saved alongside.",
                     format.ext.uppercased(), name)
        }
        return L("%@ keeps values only: formulas, formatting and charts are not saved.", format.ext.uppercased())
    }
}

/// Save panel accessory: format popup, the loss warning, the CSV delimiter and, for PDF, the former export options.
final class SheetSaveAccessory: NSObject, NSOpenSavePanelDelegate {
    let formats = SheetSaveFormat.all
    let popup = NSPopUpButton(frame: .zero, pullsDown: false)
    let warning = NSTextField(wrappingLabelWithString: "")
    let delimiter = NSPopUpButton(frame: .zero, pullsDown: false)
    let scope = NSPopUpButton(frame: .zero, pullsDown: false)
    let orientation = NSPopUpButton(frame: .zero, pullsDown: false)
    let fit = NSButton(checkboxWithTitle: L("Fit all columns to page width"), target: nil, action: nil)
    let gridlines = NSButton(checkboxWithTitle: L("Print gridlines"), target: nil, action: nil)
    let view = NSStackView()
    private let csvRow: NSStackView
    private let pdfGrid: NSGridView
    private weak var document: SheetDocument?
    weak var panel: NSSavePanel?
    private let ownIndex: Int
    private let ownExtension: String?

    init(document: SheetDocument, options: SheetExport.Options) {
        self.document = document
        ownIndex = document.currentSaveFormatIndex
        let ext = document.fileURL?.pathExtension
        let own = SheetSaveFormat.all[ownIndex]
        ownExtension = ext.flatMap { UTType(filenameExtension: $0)?.conforms(to: UTType(own.typeName) ?? .data) == true ? $0 : nil }
        popup.addItems(withTitles: formats.map(\.title))
        popup.selectItem(at: ownIndex)
        popup.identifier = NSUserInterfaceItemIdentifier("XLS42.saveFormat")
        delimiter.addItems(withTitles: [L("Semicolon (;) — Excel with comma decimals"), L("Comma (,)")])
        delimiter.selectItem(at: NumberFormat.decimal == "," ? 0 : 1)
        delimiter.identifier = NSUserInterfaceItemIdentifier("XLS42.saveDelimiter")
        scope.addItems(withTitles: [L("Current sheet"), L("All sheets"), L("Selection")])
        scope.selectItem(at: options.scope.rawValue)
        orientation.addItems(withTitles: [L("Automatic"), L("Portrait"), L("Landscape")])
        orientation.selectItem(at: options.orientation.rawValue)
        fit.state = options.fitWidth ? .on : .off
        gridlines.state = options.gridlines ? .on : .off
        warning.textColor = .secondaryLabelColor
        warning.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        warning.preferredMaxLayoutWidth = 440
        warning.identifier = NSUserInterfaceItemIdentifier("XLS42.saveWarning")
        csvRow = NSStackView(views: [NSTextField(labelWithString: L("Delimiter:")), delimiter])
        pdfGrid = NSGridView(views: [[NSTextField(labelWithString: L("Range:")), scope],
                                     [NSTextField(labelWithString: L("Orientation:")), orientation],
                                     [NSGridCell.emptyContentView, fit], [NSGridCell.emptyContentView, gridlines]])
        pdfGrid.rowSpacing = 6
        pdfGrid.column(at: 0).xPlacement = .trailing
        super.init()
        let row = NSStackView(views: [NSTextField(labelWithString: L("Format:")), popup])
        view.orientation = .vertical
        view.alignment = .centerX
        view.spacing = 8
        view.edgeInsets = NSEdgeInsets(top: 12, left: 20, bottom: 12, right: 20)
        view.detachesHiddenViews = true
        for v in [row, warning, csvRow, pdfGrid] as [NSView] { view.addArrangedSubview(v) }
        popup.target = self
        popup.action = #selector(formatChanged)
    }

    var format: SheetSaveFormat { formats[max(0, popup.indexOfSelectedItem)] }

    var delimiterCharacter: Character {
        format.typeName == SheetSaveFormat.tsvType ? "\t" : delimiter.indexOfSelectedItem == 0 ? ";" : ","
    }

    var pdfOptions: SheetExport.Options {
        let o = SheetExport.Options.saved
        o.scope = SheetExport.Scope(rawValue: scope.indexOfSelectedItem) ?? .sheet
        o.orientation = SheetExport.Orientation(rawValue: orientation.indexOfSelectedItem) ?? .auto
        o.fitWidth = fit.state == .on
        o.gridlines = gridlines.state == .on
        return o
    }

    var fileExtension: String { popup.indexOfSelectedItem == ownIndex ? ownExtension ?? format.ext : format.ext }

    @objc func formatChanged() {
        let f = format
        warning.stringValue = document?.saveWarning(for: f) ?? ""
        warning.isHidden = warning.stringValue.isEmpty
        csvRow.isHidden = f.typeName != SheetSaveFormat.csvType
        pdfGrid.isHidden = !f.isPDF
        view.layoutSubtreeIfNeeded()
        view.frame.size = NSSize(width: max(480, view.fittingSize.width), height: view.fittingSize.height)
        guard let panel else { return }
        panel.allowedContentTypes = [UTType(filenameExtension: fileExtension) ?? .data]
        let base = (panel.nameFieldStringValue as NSString).deletingPathExtension
        panel.nameFieldStringValue = (base.isEmpty ? L("Workbook") : base) + "." + fileExtension
        panel.accessoryView = view
    }
}

extension SheetWindowController {
    /// File › Save As… (and Save of a new workbook): every format XLS42 writes, with the loss warning in the panel.
    func runSaveAsPanel() {
        guard let doc, let window else { return }
        guard grid.commitEdit(move: nil) else { return }
        let accessory = SheetSaveAccessory(document: doc, options: SheetExport.Options.saved)
        let panel = NSSavePanel()
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false
        panel.allowsOtherFileTypes = false
        panel.delegate = accessory
        if let dir = doc.fileURL?.deletingLastPathComponent() { panel.directoryURL = dir }
        panel.nameFieldStringValue = doc.fileURL?.deletingPathExtension().lastPathComponent ?? doc.displayName ?? L("Workbook")
        accessory.panel = panel
        accessory.formatChanged()
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url, let self else { return }
            self.saveAs(to: url, format: accessory.format, delimiter: accessory.delimiterCharacter, pdf: accessory.pdfOptions) { error in
                if let error { NSApp.presentError(error) }
            }
        }
    }

    /// Writes the chosen format. Workbook formats (and CSV/TSV of a one-sheet workbook) convert the document;
    /// PDF, and CSV/TSV of the current sheet of a larger workbook, are written beside it.
    func saveAs(to url: URL, format: SheetSaveFormat, delimiter: Character = ",", pdf: SheetExport.Options? = nil,
                completion: @escaping (Error?) -> Void) {
        guard let doc else { completion(nil); return }
        storeView()
        if doc.savesCopy(format) {
            do {
                if format.isPDF {
                    let options = pdf ?? SheetExport.Options.saved
                    options.save()
                    let data = SheetExport.pdf(doc.workbook, activeSheet: sheetIndex, selection: printSelection, options: options, base: doc.printInfo)
                    try data.write(to: url, options: .atomic)
                } else {
                    try SheetExport.writeCSV(sheet, to: url, delimiter: delimiter, date1904: doc.workbook.date1904)
                }
                completion(nil)
            } catch { completion(error) }
            return
        }
        doc.csvDelimiter = format.isDelimited ? delimiter : nil
        doc.save(to: url, ofType: format.typeName, for: .saveAsOperation) { [weak self] error in
            self?.window?.isDocumentEdited = doc.isDocumentEdited
            completion(error)
        }
    }
}
