import PDFKit
import SwiftUI

/// Find in a PDF (PdfSearch): every match of the query through PDFKit, all highlighted, the current one selected
/// and scrolled to.
@MainActor
@Observable
final class PdfFinder {
    @ObservationIgnored weak var view: PDFView? {
        didSet {
            guard view !== oldValue else { return }
            NotificationCenter.default.removeObserver(self)
            if let view {
                NotificationCenter.default.addObserver(self, selector: #selector(selectionChanged), name: .PDFViewSelectionChanged, object: view)
            }
        }
    }
    /// Text is selected in the PDF (PdfMarkup shows its context bar).
    private(set) var hasSelection = false
    /// Find selects its matches; those are not the reader's selection.
    @ObservationIgnored private var finding = false

    @objc private func selectionChanged() {
        let text = view?.currentSelection?.string?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        hasSelection = !finding && !text.isEmpty
    }

    /// The lines of the selection as (page index, bounds) for text markups.
    var selectedLines: [(page: Int, bounds: CGRect)] {
        guard let view, let document = view.document, let selection = view.currentSelection else { return [] }
        var out: [(Int, CGRect)] = []
        for line in selection.selectionsByLine() {
            for page in line.pages { out.append((document.index(for: page), line.bounds(for: page))) }
        }
        return out
    }

    func clearSelection() {
        view?.clearSelection()
        hasSelection = false
    }
    var query = ""
    private(set) var matches: [PDFSelection] = []
    private(set) var index = 0

    func update() {
        guard let view, let document = view.document else { return }
        let q = query.trimmingCharacters(in: .whitespaces)
        matches = q.isEmpty ? [] : Array(document.findString(q, withOptions: [.caseInsensitive, .diacriticInsensitive]).prefix(2000))
        index = 0
        show()
    }

    func step(_ delta: Int) {
        guard !matches.isEmpty else { return }
        index = (index + delta + matches.count) % matches.count
        show()
    }

    func clear() {
        query = ""
        matches = []
        view?.highlightedSelections = nil
        view?.clearSelection()
    }

    var count: String {
        query.trimmingCharacters(in: .whitespaces).isEmpty ? "" : tr("mob_find_of", matches.isEmpty ? 0 : index + 1, matches.count)
    }

    private func show() {
        guard let view else { return }
        finding = true
        defer { finding = false; hasSelection = false }
        for match in matches { match.color = UIColor.systemYellow.withAlphaComponent(0.45) }
        view.highlightedSelections = matches.isEmpty ? nil : matches
        if matches.indices.contains(index) {
            view.setCurrentSelection(matches[index], animate: true)
            view.go(to: matches[index])
        } else {
            view.clearSelection()
        }
    }
}

/// PDF42 on a phone (PdfRead, PdfSearch, PdfMarkup, PdfFill, PdfPages): the kit app bar (back, name, "PDF · size",
/// find, Undo, More) over the shared PDF view with its page label and markup tools; find replaces the app bar with the
/// kit search bar; selected text gets the markup context bar; a form gets the "Fill" FAB and the field bar.
struct PdfScreen: View {
    @Environment(AppModel.self) private var model
    let file: OpenedFile
    let info: PdfInfo
    @State private var state = EditorState()
    @State private var finder = PdfFinder()
    @State private var finding = false
    @State private var handOff: [URL] = []
    @State private var receipt: String?
    @State private var fill = PdfFill()
    @State private var filling = false
    @State private var organising = false
    @State private var fieldCount = 0

    private var editable: Bool { info.editable && !info.encrypted }

    var body: some View {
        PDFDocumentView(file: file, info: info, finder: finder)
            .environment(state)
            .background(Theme.desk)
            .overlay(alignment: .top) {
                if finder.hasSelection && !finding && !filling && editable {
                    PdfMarkupBar(mark: mark, copy: {
                        UIPasteboard.general.string = finder.view?.currentSelection?.string
                        finder.clearSelection()
                    })
                    .padding(.top, 12)
                }
            }
            .overlay(alignment: .bottomTrailing) {
                if fieldCount > 0 && !filling && !finding && editable {
                    KitFAB(symbol: "field", title: tr("mob_pdf_fill"), identifier: "pdf-fill") { startFill() }
                        .padding(.bottom, 96)
                }
            }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if filling { PdfFillBar(fill: fill, view: finder.view) }
            }
            .kitAppBar(filling ? tr("mob_pdf_fill") : file.stem, subtitle: filling ? fill.name : EditorTitle.subtitle(file, model: model),
                       nav: filling ? .done : .back, navIdentifier: filling ? "pdf-fill-done" : "editor-back",
                       trailingCount: 3, titleValue: file.name, onNav: { if filling { endFill() } else { model.requestClose(file) } }) {
                if !filling {
                    IconButton(symbol: "search", label: tr("text_find_label"), identifier: "pdf-find") { finding = true }
                        .disabled(info.encrypted).opacity(info.encrypted ? 0.4 : 1)
                    // Marks, texts, signatures and page commands are steps of the file's history.
                    IconButton(symbol: "undo", label: tr("editor_undo"), identifier: "undo") { model.history(file, undo: true) }
                        .disabled(!model.canUndo(file.id)).opacity(model.canUndo(file.id) ? 1 : 0.4)
                    MoreMenu(file: file, extra: {
                        Button { model.history(file, undo: false) } label: { Label(tr("editor_redo"), suite: "redo") }
                            .disabled(!model.canRedo(file.id)).accessibilityIdentifier("redo")
                        if editable {
                            Button { organising = true } label: { Label(tr("mob_pdf_pages"), suite: "pages") }
                                .accessibilityIdentifier("pdf-pages")
                        }
                        // FlowPaper: the page text (a scan's recognised layer included) becomes an editable DOCX.
                        Button { editAsDocument() } label: { Label(tr("mob_pdf_edit_as_doc"), suite: "docEdit") }
                            .disabled(info.encrypted).accessibilityIdentifier("pdf-to-doc")
                        // FlowReceipt: the receipt's merchant, date and total into a new row of Expenses.xlsx.
                        Button { receipt = PDFDocument(data: file.bytes)?.string ?? "" } label: { Label(tr("mob_receipt_add_menu"), suite: "table") }
                            .disabled(info.encrypted).accessibilityIdentifier("pdf-receipt")
                        // The PDF's info and page commands (the shared inspector), as a sheet.
                        Button { state.inspector = true } label: { Label(tr("editor_inspector"), suite: "inspector") }
                            .accessibilityIdentifier("inspector-toggle")
                    })
                }
            }
            .sheet(isPresented: Binding(get: { receipt != nil }, set: { if !$0 { receipt = nil } })) {
                ReceiptSheet(text: receipt ?? "", close: { receipt = nil }, handOff: { url in handOff = [url] })
                    .kitSheet([.large])
            }
            .sheet(isPresented: Binding(get: { !handOff.isEmpty }, set: { if !$0 { handOff = [] } })) {
                ActivitySheet(items: handOff).ignoresSafeArea()
            }
            .sheet(isPresented: $state.inspector) {
                NavigationStack {
                    PDFInspector(file: model.files.first { $0.id == file.id } ?? file, info: info)
                        .navigationTitle(tr("editor_inspector"))
                        .navigationBarTitleDisplayMode(.inline)
                        .toolbar {
                            ToolbarItem(placement: .confirmationAction) {
                                Button(tr("done")) { state.inspector = false }.fontWeight(.semibold).accessibilityIdentifier("inspector-done")
                            }
                        }
                }
                .environment(state)
                .accessibilityIdentifier("inspector")
            }
            .fullScreenCover(isPresented: $organising) {
                PdfPagesScreen(fileID: file.id) { organising = false }
            }
            .toolbar(finding ? .hidden : .visible, for: .navigationBar)
            .safeAreaInset(edge: .top, spacing: 0) {
                if finding {
                    KitSearchBar(text: $finder.query, placeholder: tr("text_find_label"), count: finder.count, steps: true,
                                 identifier: "pdf-find-field", close: { finder.clear(); finding = false },
                                 previous: { finder.step(-1) }, next: { finder.step(1) }, submit: { finder.step(1) })
                        .onChange(of: finder.query) { _, _ in finder.update() }
                }
            }
            .task(id: file.bytes) {
                let bytes = file.bytes
                fieldCount = info.encrypted ? 0 : ((try? await Engine.run { PdfFill.fields(of: bytes).count }) ?? 0)
            }
    }

    /// FlowPaper: the text of every page, paragraph by paragraph (lines of a scan's text layer joined), written as a DOCX
    /// by the engine (`documentConvert` from HTML). The combined app opens it; a store PDF42/SCN42 offers it to DOC42
    /// through the system sheet ("Open in…"), since one store app cannot open another's formats.
    private func editAsDocument() {
        let source = file
        Task {
            do {
                let docx = try await Engine.run { () -> Data in
                    guard let document = PDFDocument(data: source.bytes) else { throw LabelProblem(message: tr("file_unsupported", "pdf")) }
                    var html = "<html><body>"
                    for index in 0..<document.pageCount {
                        let text = document.page(at: index)?.string ?? ""
                        for paragraph in text.components(separatedBy: "\n\n") {
                            let lines = paragraph.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
                            if lines.isEmpty { continue }
                            for line in lines {
                                let escaped = line.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
                                    .replacingOccurrences(of: ">", with: "&gt;")
                                html += "<p>\(escaped)</p>"
                            }
                        }
                        if index < document.pageCount - 1 { html += "<p style=\"page-break-before: always\"></p>" }
                    }
                    html += "</body></html>"
                    return try documentConvert(bytes: Data(html.utf8), from: "html", to: "docx", dropPackageParts: false)
                }
                if model.sections.contains(.documents) {
                    await model.create(bytes: docx, stem: source.stem, ext: "docx", in: source.folder)
                } else {
                    let url = FileManager.default.temporaryDirectory.appendingPathComponent(source.stem + ".docx")
                    try docx.write(to: url, options: .atomic)
                    handOff = [url]
                }
            } catch { model.notify(error.engineMessage, error: true) }
        }
    }

    /// PdfMarkup: the selected lines get the markup, as one step of the file's history.
    private func mark(_ kind: PdfMarkupKind) {
        let lines = finder.selectedLines, source = file
        finder.clearSelection()
        guard !lines.isEmpty else { return }
        Task {
            do {
                let bytes = try await Engine.run { try PDFEdit.addMarkup(source.bytes, lines: lines, kind: kind) }
                if bytes != source.bytes { try await model.replace(source, with: bytes) }
            } catch is CancellationError {
            } catch { model.notify(error.engineMessage, error: true) }
        }
    }

    private func startFill() {
        fill.start(file.bytes, view: finder.view)
        filling = !fill.fields.isEmpty
    }

    /// Done: the values typed into the fields are written as one step of the file's history.
    private func endFill() {
        filling = false
        let values = fill.changed
        guard !values.isEmpty, let source = model.files.first(where: { $0.id == file.id }) else { return }
        Task {
            do {
                let bytes = try await Engine.run { try pdfSetFormFields(bytes: source.bytes, values: values) }
                try await model.replace(source, with: bytes)
            } catch { model.notify(error.engineMessage, error: true) }
        }
    }
}
