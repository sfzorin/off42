import PDFKit
import SwiftUI
import WebKit

/// The open file: its viewer, with Save as / Share in the toolbar.
struct FileDetailView: View {
    @Environment(AppModel.self) private var model
    let file: OpenedFile

    @State private var selectedIndex = 0

    private var readOnlyWorkbook: Bool {
        if case let .spreadsheet(workbook)? = file.content { return workbook.readOnly }
        return false
    }

    var body: some View {
        Group {
            switch file.content {
            case let .document(html, info)?: DocumentView(file: file, html: html, info: info)
            case let .spreadsheet(workbook)?: SpreadsheetView(file: file, workbook: workbook, current: $selectedIndex)
            case let .presentation(slides)?: PresentationView(file: file, slides: slides, current: $selectedIndex)
            case let .image(data)?: RasterImageView(file: file, preview: data)
            case let .pdf(info)?: PDFDocumentView(file: file, info: info)
            case let .markup(session)?: MarkupDocumentView(file: file, session: session).id(file.id)
            case let .text(session)?: TextDocumentView(file: file, session: session).id(file.id)
            case nil:
                ScrollView {
                    ErrorText(text: file.error ?? "").padding()
                }
            }
        }
        .toolbar {
            if !readOnlyWorkbook && file.content != nil {
                ToolbarItemGroup(placement: .primaryAction) {
                    if model.previous[file.id] != nil {
                        Button { model.history(file, undo: true) } label: { Label(tr("editor_undo"), suite: "arrow.uturn.backward") }
                    }
                    if model.following[file.id] != nil {
                        Button { model.history(file, undo: false) } label: { Label(tr("editor_redo"), suite: "arrow.uturn.forward") }
                    }
                    // Word 97 files are read only: they are edited after Save As .docx.
                    if file.kind != .image && file.kind != .pdf && !file.isTextEditor && SaveAs.savesInOwnFormat(file.ext) {
                        Button { model.beginEdit(file, index: selectedIndex) } label: { Label(tr("edit_office"), suite: "pencil") }
                        .accessibilityIdentifier("edit-file")
                    }
                }
            }
        }
        .sheet(isPresented: Binding(get: { model.editingID == file.id }, set: { if !$0 { model.editingID = nil } })) {
            OfficeEditor(file: file, start: model.editIndex, cell: model.editAddress)
        }
        .navigationTitle(file.name)
        .navigationBarTitleDisplayMode(.inline)
    }
}

private struct RasterImageView: View {
    @Environment(AppModel.self) private var model
    let file: OpenedFile
    let preview: Data
    @State private var working = false
    @State private var picture: UIImage?

    var body: some View {
        VStack {
            if let picture {
                Image(uiImage: picture).resizable().scaledToFit()
                    .accessibilityLabel(file.name)
                    .accessibilityIdentifier("image-preview")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else { ProgressView() }
            ViewThatFits(in: .horizontal) {
                HStack { controls }
                VStack { controls }
            }.disabled(working).padding()
        }
        .task(id: preview) { picture = UIImage(data: preview) }
        .toolbar { ToolbarItem(placement: .primaryAction) { SaveMenu(file: file, formats: saveFormats(kind: .image)) } }
    }

    @ViewBuilder private var controls: some View {
        Button { transform("rotate") } label: { Label(tr("image_rotate"), suite: "rotate.right") }
        Button { transform("rotate_left") } label: { Label(tr("image_rotate_left"), suite: "rotate.left") }
        Button { transform("flip_vertical") } label: { Label(tr("image_flip_vertical"), suite: "arrow.up.and.down") }
        Button { transform("flip") } label: { Label(tr("image_flip"), suite: "arrow.left.and.right.righttriangle.left.righttriangle.right") }
    }

    private func transform(_ action: String) {
        working = true
        Task {
            defer { working = false }
            do {
                let png = try await Engine.run { try imageOutput(bytes: file.bytes, action: action, format: "png") }
                try await model.replace(file, with: png, asPNG: true)
            } catch { model.notify(error.engineMessage, error: true) }
        }
    }
}

/// "Save as" with the formats a file converts to, plus optional extra actions. A workbook's PDF prints `sheet`.
struct SaveMenu<Extra: View>: View {
    @Environment(AppModel.self) private var model
    let file: OpenedFile
    let formats: [String]
    var sheet: Int? = nil
    @ViewBuilder var extra: () -> Extra

    var body: some View {
        Menu {
            ForEach(formats, id: \.self) { format in
                Button(format.uppercased()) {
                    Task { await model.saveAs(file, to: format, sheet: sheet) }
                }
                .accessibilityIdentifier("save-\(format)")
            }
            extra()
        } label: {
            Label(tr("save_as"), suite: "square.and.arrow.down")
        }
        .accessibilityIdentifier("save-menu")
    }
}

extension SaveMenu where Extra == EmptyView {
    init(file: OpenedFile, formats: [String]) {
        self.init(file: file, formats: formats) { EmptyView() }
    }
}

// MARK: - Documents

/// The document in the Pages view (the engine's paginated layout, page by page on a grey canvas) or the Continuous
/// view (the engine's HTML, text to the screen width), with the format, the document's statistics and the view
/// buttons in the status bar.
struct DocumentView: View {
    let file: OpenedFile
    let html: String
    let info: DocumentInfo
    @AppStorage("view-paged") private var remembered = ""
    @State private var mode: DocumentViewMode?

    var body: some View {
        let views = DocumentViewMode.views(ext: file.ext)
        let current = mode ?? DocumentViewMode.initial(ext: file.ext, remembered: remembered)
        Group {
            if current == .pages {
                DocumentPagesView(file: file, html: html)
            } else {
                WebPage(html: DocumentPage.html(html, mode: current), label: tr("doc_preview"))
            }
        }
        .background(Color(.systemGray5))
        .safeAreaInset(edge: .bottom, spacing: 0) {
            DocumentStatusBar(status: SaveAs.formatName(file.ext) + " · "
                                + tr("doc_stats", String(info.words), String(info.characters), String(info.paragraphs)),
                              statusIdentifier: "doc-stats", views: views, current: current) { view in
                mode = view
                remembered = view.rawValue
            }
        }
        .toolbar {
            ToolbarItem(placement: .primaryAction) { DocumentSaveMenu(file: file) }
        }
    }
}

/// The Pages view: the engine's paginated layout (the same pages as the desktop and Save As PDF) shown by PDFKit as
/// separate sheets on a grey canvas, scrolled and zoomed with the usual gestures. The view is read-only, like the Word
/// preview it replaces; Edit opens the document editor, and the pages are laid out again shortly after the document
/// changes. When the engine cannot lay the document out, the page-wide HTML sheet is shown instead.
struct DocumentPagesView: View {
    let file: OpenedFile
    let html: String
    @State private var pdf: Data?
    @State private var failed = false

    /// How long the view waits after a change before laying the document out again.
    static let relayoutDelay: Duration = .milliseconds(400)

    var body: some View {
        Group {
            if let pdf {
                PagedDocument(data: pdf, label: tr("doc_preview"))
            } else if failed {
                WebPage(html: DocumentPage.html(html, mode: .pages), label: tr("doc_preview"))
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: file.bytes) {
            // Debounced: the first layout starts at once, later ones after the changes have settled.
            if pdf != nil {
                try? await Task.sleep(for: Self.relayoutDelay)
                if Task.isCancelled { return }
            }
            let job = PdfOutput.job(file)
            do {
                let laidOut = try await Engine.run { try PdfOutput.render(job) }
                if Task.isCancelled { return }
                pdf = laidOut
                failed = false
            } catch {
                if !Task.isCancelled { failed = pdf == nil }
            }
        }
    }
}

/// PDFKit showing laid-out pages as separate sheets (page breaks, shadows) on a grey canvas, fitted to the width.
/// Its accessibility value is the page count. A new layout keeps the page being read.
struct PagedDocument: UIViewRepresentable {
    let data: Data
    let label: String

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> PDFView {
        let view = PDFView()
        view.displayMode = .singlePageContinuous
        view.displayDirection = .vertical
        view.displaysPageBreaks = true
        view.pageBreakMargins = UIEdgeInsets(top: 10, left: 12, bottom: 10, right: 12)
        view.pageShadowsEnabled = true
        view.autoScales = true
        view.backgroundColor = .systemGray5
        view.accessibilityIdentifier = "doc-pages"
        view.accessibilityLabel = label
        return view
    }

    func updateUIView(_ view: PDFView, context: Context) {
        guard context.coordinator.loaded != data, let document = PDFDocument(data: data) else { return }
        let index = view.currentPage.flatMap { view.document?.index(for: $0) } ?? 0
        context.coordinator.loaded = data
        view.document = document
        if index > 0, let page = document.page(at: min(index, document.pageCount - 1)) { view.go(to: page) }
        view.accessibilityValue = String(document.pageCount)
    }

    final class Coordinator {
        var loaded: Data?
    }
}

/// A WKWebView that runs no script and loads nothing: JavaScript off, a non-persistent data store, every
/// navigation other than the initial HTML cancelled, and the page's Content-Security-Policy (DocumentPage) blocking
/// network, frames and scripts.
struct WebPage: UIViewRepresentable {
    let html: String
    let label: String

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        configuration.websiteDataStore = .nonPersistent()
        configuration.dataDetectorTypes = []
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.isOpaque = false
        view.backgroundColor = .clear
        view.scrollView.backgroundColor = .clear
        view.navigationDelegate = context.coordinator
        view.accessibilityIdentifier = "doc-preview"
        view.accessibilityHint = label
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {
        guard context.coordinator.loaded != html else { return }
        context.coordinator.loaded = html
        view.loadHTMLString(html, baseURL: nil)
    }

    final class Coordinator: NSObject, WKNavigationDelegate {
        var loaded: String?

        func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
            if let loaded { webView.loadHTMLString(loaded, baseURL: nil) }
        }

        func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                     decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
            let scheme = action.request.url?.scheme ?? "about"
            decisionHandler(action.navigationType == .other && scheme == "about" ? .allow : .cancel)
        }
    }
}

// MARK: - Spreadsheets

/// The sheet's displayed values in a grid, with the sheet tabs at the bottom.
struct SpreadsheetView: View {
    @Environment(AppModel.self) private var model
    let file: OpenedFile
    let workbook: Workbook
    @Binding var current: Int
    @State private var grid: [[String]] = []

    var body: some View {
        let sheet = workbook.sheets.indices.contains(current) ? workbook.sheets[current] : nil
        VStack(spacing: 0) {
            if workbook.readOnly || sheet?.truncated == true {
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
            SheetGrid(grid: grid, select: workbook.readOnly ? nil : { row, col in
                model.beginEdit(file, index: current, address: Sheets.columnName(col) + String(row + 1))
            }).id(current)
            SheetTabs(names: workbook.sheets.map(\.name), current: $current)
        }
        .onChange(of: sheet, initial: true) { _, new in
            grid = new.map { Sheets.grid($0, editable: !workbook.readOnly) } ?? []
        }
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                // Read-only workbooks (XLS) are saved as PDF or their values as CSV only, as on Android. PDF prints the
                // sheet on screen; a workbook of several sheets can also be printed whole.
                SaveMenu(file: file, formats: PdfOutput.officeFormats(workbook.readOnly ? [] : saveFormats(kind: file.kind)), sheet: current) {
                    if workbook.sheets.count > 1 {
                        Button(tr("sheet_pdf_all")) { Task { await model.saveAs(file, to: "pdf", sheet: nil) } }
                            .accessibilityIdentifier("save-pdf-all")
                    }
                    Divider()
                    Button(tr("sheet_values_csv")) {
                        Task { await model.saveSheetValues(file, sheet: current, sheetName: sheet?.name ?? "") }
                    }
                    .accessibilityIdentifier("values-csv")
                }
            }
        }
    }
}

/// Rows are lazy; the column letters stay pinned at the top while scrolling.
struct SheetGrid: View {
    let grid: [[String]]
    var select: ((Int, Int) -> Void)? = nil
    @ScaledMetric(relativeTo: .footnote) private var scaledRowHeight: CGFloat = 36
    @ScaledMetric(relativeTo: .footnote) private var cellWidth: CGFloat = 104
    @ScaledMetric(relativeTo: .footnote) private var headerWidth: CGFloat = 46
    private var rowHeight: CGFloat { max(44, scaledRowHeight) }

    var body: some View {
        let columns = grid.first?.count ?? 0
        ScrollView([.horizontal, .vertical]) {
            LazyVStack(alignment: .leading, spacing: 0, pinnedViews: [.sectionHeaders]) {
                Section {
                    ForEach(grid.indices, id: \.self) { row in
                        HStack(spacing: 0) {
                            header(String(row + 1), width: headerWidth)
                            ForEach(0..<columns, id: \.self) { column in
                                let text = grid[row][column]
                                Group {
                                    if let select {
                                        Button { select(row, column) } label: { cell(text).contentShape(Rectangle()) }
                                            .buttonStyle(.plain)
                                    } else { cell(text) }
                                }
                                .accessibilityLabel("\(Sheets.columnName(column))\(row + 1)")
                                .accessibilityValue(text.isEmpty ? tr("sheet_empty_cell") : text)
                                .accessibilityIdentifier("cell-\(row)-\(column)")
                                .accessibilityHidden(select == nil && text.isEmpty)
                            }
                        }
                    }
                } header: {
                    HStack(spacing: 0) {
                        header("", width: headerWidth)
                        ForEach(0..<columns, id: \.self) { column in
                            header(Sheets.columnName(column), width: cellWidth)
                        }
                    }
                }
            }
        }
        .defaultScrollAnchor(.topLeading)
        .background(Color(.systemBackground))
        .accessibilityIdentifier("sheet-grid")
    }

    private func header(_ text: String, width: CGFloat) -> some View {
        Text(text)
            .font(.footnote.weight(.semibold))
            .foregroundStyle(.secondary)
            .lineLimit(1)
            .frame(width: width, height: rowHeight)
            .background(Color(.secondarySystemBackground))
            .overlay(Rectangle().stroke(Color(.separator), lineWidth: 0.5))
            .accessibilityHidden(true)
    }

    private func cell(_ text: String) -> some View {
        Text(text)
            .font(.footnote)
            .lineLimit(1)
            .padding(.horizontal, 6)
            .frame(width: cellWidth, height: rowHeight, alignment: Sheets.looksNumeric(text) ? .trailing : .leading)
            .overlay(Rectangle().stroke(Color(.separator).opacity(0.6), lineWidth: 0.5))
    }
}

/// Sheet tabs along the bottom edge, as in desktop spreadsheets.
struct SheetTabs: View {
    let names: [String]
    @Binding var current: Int

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 4) {
                ForEach(names.indices, id: \.self) { index in
                    let selected = index == current
                    Button {
                        current = index
                    } label: {
                        Text(names[index])
                            .font(.subheadline.weight(selected ? .semibold : .regular))
                            .padding(.horizontal, 14)
                            .frame(minHeight: 44)
                            .background(selected ? Color(.systemBackground) : Color.clear,
                                        in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                            .foregroundStyle(selected ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(selected ? .isSelected : [])
                    .accessibilityIdentifier("sheet-tab-\(index)")
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
        }
        .background(Color(.secondarySystemBackground))
        .overlay(alignment: .top) { Divider() }
    }
}
