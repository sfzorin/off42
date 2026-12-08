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
                        Button { model.history(file, undo: true) } label: { Label(tr("editor_undo"), systemImage: "arrow.uturn.backward") }
                    }
                    if model.following[file.id] != nil {
                        Button { model.history(file, undo: false) } label: { Label(tr("editor_redo"), systemImage: "arrow.uturn.forward") }
                    }
                    if file.kind != .image && file.kind != .pdf && !file.isTextEditor {
                        Button { model.beginEdit(file, index: selectedIndex) } label: { Label(tr("edit_office"), systemImage: "pencil") }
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
        Button { transform("rotate") } label: { Label(tr("image_rotate"), systemImage: "rotate.right") }
        Button { transform("rotate_left") } label: { Label(tr("image_rotate_left"), systemImage: "rotate.left") }
        Button { transform("flip_vertical") } label: { Label(tr("image_flip_vertical"), systemImage: "arrow.up.and.down") }
        Button { transform("flip") } label: { Label(tr("image_flip"), systemImage: "arrow.left.and.right.righttriangle.left.righttriangle.right") }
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

/// "Save as" with the formats a file converts to, plus optional extra actions.
struct SaveMenu<Extra: View>: View {
    @Environment(AppModel.self) private var model
    let file: OpenedFile
    let formats: [String]
    @ViewBuilder var extra: () -> Extra

    var body: some View {
        Menu {
            ForEach(formats, id: \.self) { format in
                Button(format.uppercased()) {
                    Task { await model.saveAs(file, to: format) }
                }
                .accessibilityIdentifier("save-\(format)")
            }
            extra()
        } label: {
            Label(tr("save_as"), systemImage: "square.and.arrow.down")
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

/// The engine's HTML as a white page on a grey canvas, with the document's statistics.
struct DocumentView: View {
    let file: OpenedFile
    let html: String
    let info: DocumentInfo

    var body: some View {
        WebPage(html: DocumentPage.html(html), label: tr("doc_preview"))
            .background(Color(.systemGray5))
            .safeAreaInset(edge: .bottom, spacing: 0) {
                Text(tr("doc_stats", String(info.words), String(info.characters), String(info.paragraphs)))
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 8)
                    .padding(.horizontal)
                    .background(.bar)
                    .accessibilityIdentifier("doc-stats")
            }
            .toolbar {
                ToolbarItem(placement: .primaryAction) {
                    SaveMenu(file: file, formats: saveFormats(kind: file.kind))
                }
            }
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
                // Read-only workbooks (XLS) export their values as CSV only, as on Android and the web.
                SaveMenu(file: file, formats: workbook.readOnly ? [] : saveFormats(kind: file.kind)) {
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
