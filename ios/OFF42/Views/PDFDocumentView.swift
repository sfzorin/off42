import PDFKit
import SwiftUI

private enum PDFArtwork: Hashable {
    case signature, stamp
}

/// Pages rendered on the device by PDFKit; the engine's page count, metadata, bookmarks, attachments and form fields
/// in an info sheet; save a copy or share.
struct PDFDocumentView: View {
    @Environment(AppModel.self) private var model
    let file: OpenedFile
    let info: PdfInfo
    @State private var showInfo = false
    @State private var page = 1
    @State private var pageCount = 0
    @State private var working = false
    @State private var artwork: PDFArtwork?

    var body: some View {
        Group {
            if info.encrypted {
                ContentUnavailableView { Label { Text(tr("pdf_encrypted")) } icon: { Image(suite: "lock.doc", side: 40) } }
                    .accessibilityIdentifier("pdf-encrypted")
            } else {
                PDFKitView(data: file.bytes, page: $page, pageCount: $pageCount)
                    .id(file.id)
                    .ignoresSafeArea(edges: .bottom)
                    .safeAreaInset(edge: .bottom, spacing: 0) {
                        if pageCount > 0 {
                            Text(tr("pdf_page", page, pageCount))
                                .font(.footnote.monospacedDigit())
                                .padding(.horizontal, 12)
                                .padding(.vertical, 6)
                                .background(.regularMaterial, in: Capsule())
                                .padding(.bottom, 12)
                                .accessibilityIdentifier("pdf-page-label")
                        }
                    }
            }
        }
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                if info.editable && pageCount > 0 {
                    Menu {
                        Button(tr("image_rotate")) { editPage(extract: false) }.accessibilityIdentifier("pdf-rotate")
                        Button(tr("pdf_extract_page")) { editPage(extract: true) }.accessibilityIdentifier("pdf-extract")
                        if model.productName != "SCN42" {
                            Section(tr("section_marks")) {
                                Button { artwork = .signature } label: { Label(tr("sig_title"), suite: "signature") }
                                    .accessibilityIdentifier("pdf-signature")
                                Button { artwork = .stamp } label: { Label(tr("stamp_title"), suite: "seal") }
                                    .accessibilityIdentifier("pdf-stamp")
                            }
                        }
                    } label: { Label(tr("pdf_page", page, pageCount), suite: "doc.badge.ellipsis") }
                    .disabled(working)
                    .accessibilityIdentifier("pdf-page-actions")
                }
                Button {
                    showInfo = true
                } label: {
                    Label(tr("pdf_info"), suite: "info.circle")
                }
                .accessibilityIdentifier("pdf-info-button")
                Button {
                    model.output(name: file.name, bytes: file.bytes, source: file)
                } label: {
                    Label(tr("save_pdf"), suite: "square.and.arrow.down")
                }
                .disabled(working)
                .accessibilityIdentifier("save-pdf")
                ShareButton(name: file.name, bytes: file.bytes).disabled(working)
            }
        }
        .navigationDestination(item: $artwork) { tool in
            Group {
                switch tool {
                case .signature: SignatureView()
                case .stamp: StampView()
                }
            }
            .safeAreaInset(edge: .top, spacing: 0) {
                Label(file.name, suite: "doc.richtext")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 4)
                    .background(.bar)
                    .accessibilityIdentifier("pdf-artwork-document")
            }
        }
        .sheet(isPresented: $showInfo) {
            NavigationStack {
                PDFInfoList(info: info)
                    .navigationTitle(tr("pdf_info"))
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar { DoneButton { showInfo = false } }
            }
            .presentationDetents([.medium, .large])
        }
    }
    private func editPage(extract: Bool) {
        let requested = page
        working = true
        Task {
            defer { working = false }
            do {
                let output = try await Engine.run {
                    try AppleProtectedPDF.pageOutput(file.bytes, index: UInt32(requested - 1), extract: extract)
                }
                if extract {
                    model.output(name: "\(file.stem)-\(requested).pdf", bytes: output)
                } else {
                    try await model.replace(file, with: output)
                }
            } catch { model.notify(error.engineMessage, error: true) }
        }
    }
}

struct PDFInfoList: View {
    let info: PdfInfo

    var body: some View {
        List {
            Section {
                LabeledContent(tr("pdf_pages"), value: String(info.pages))
                    .accessibilityIdentifier("pdf-info-pages")
                ForEach(info.metadata, id: \.key) { entry in
                    LabeledContent(entry.key, value: entry.value)
                }
            }
            if !info.bookmarks.isEmpty {
                Section(tr("pdf_bookmarks")) {
                    ForEach(Array(info.bookmarks.enumerated()), id: \.offset) { _, title in Text(title) }
                }
            }
            if !info.attachments.isEmpty {
                Section(tr("pdf_attachments")) {
                    ForEach(Array(info.attachments.enumerated()), id: \.offset) { _, name in Text(name) }
                }
            }
            if !info.formFields.isEmpty {
                Section(tr("pdf_form_fields")) {
                    ForEach(Array(info.formFields.enumerated()), id: \.offset) { _, field in
                        LabeledContent(field.name, value: field.value.isEmpty ? field.kind : field.value)
                    }
                }
            }
        }
        .listStyle(.insetGrouped)
        .accessibilityIdentifier("pdf-info")
    }
}

/// PDFKit's view: continuous pages on a grey canvas, scaled to the width; reports the current page.
struct PDFKitView: UIViewRepresentable {
    let data: Data
    @Binding var page: Int
    @Binding var pageCount: Int

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> PDFView {
        let view = PDFView()
        view.displayMode = .singlePageContinuous
        view.displayDirection = .vertical
        view.autoScales = true
        view.pageShadowsEnabled = true
        view.backgroundColor = .systemGray5
        view.accessibilityIdentifier = "pdf-view"
        view.document = PDFDocument(data: data)
        context.coordinator.observe(view)
        let count = view.document?.pageCount ?? 0
        DispatchQueue.main.async { pageCount = count; page = 1 }
        return view
    }

    func updateUIView(_ view: PDFView, context: Context) {
        let changed = context.coordinator.parent.data != data
        context.coordinator.parent = self
        if changed, let document = PDFDocument(data: data) {
            let index = min(max(0, page - 1), max(0, document.pageCount - 1))
            context.coordinator.reloading = true
            view.document = document
            if let target = document.page(at: index) { view.go(to: target) }
            context.coordinator.reloading = false
            DispatchQueue.main.async { pageCount = document.pageCount }
        }
    }

    static func dismantleUIView(_ view: PDFView, coordinator: Coordinator) {
        NotificationCenter.default.removeObserver(coordinator)
    }

    final class Coordinator: NSObject {
        var reloading = false
        var parent: PDFKitView

        init(_ parent: PDFKitView) { self.parent = parent }

        func observe(_ view: PDFView) {
            NotificationCenter.default.addObserver(self, selector: #selector(pageChanged(_:)), name: .PDFViewPageChanged, object: view)
        }

        @objc func pageChanged(_ notification: Notification) {
            guard !reloading, let view = notification.object as? PDFView, let page = view.currentPage,
                  let index = view.document?.index(for: page) else { return }
            parent.page = index + 1
        }
    }
}
