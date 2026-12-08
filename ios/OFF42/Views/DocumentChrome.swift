import SwiftUI

/// The view buttons at the right end of a document's status bar (Pages | Continuous | Text, as the file offers them),
/// with ⌘1/⌘2/⌘3 on a hardware keyboard. Nothing is shown when the format has one view only.
struct ViewSwitch: View {
    let views: [DocumentViewMode]
    let current: DocumentViewMode
    let select: (DocumentViewMode) -> Void

    var body: some View {
        if views.count > 1 {
            HStack(spacing: 2) {
                ForEach(views) { view in
                    let active = view == current
                    Button { select(view) } label: {
                        Image(suite: view.symbol)
                            .font(.body)
                            .frame(width: 40, height: 32)
                            .foregroundStyle(active ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                            .background(active ? AnyShapeStyle(.tint.opacity(0.15)) : AnyShapeStyle(.clear),
                                        in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .keyboardShortcut(KeyEquivalent(view.shortcut), modifiers: .command)
                    .accessibilityLabel(tr(view.titleKey))
                    .accessibilityAddTraits(active ? .isSelected : [])
                    .accessibilityIdentifier(view.identifier)
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("view-switch")
        }
    }
}

/// A document's status bar: what the file is on the left, the view buttons on the right.
struct DocumentStatusBar: View {
    let status: String
    var statusIdentifier = "doc-format"
    let views: [DocumentViewMode]
    let current: DocumentViewMode
    let select: (DocumentViewMode) -> Void

    var body: some View {
        HStack(spacing: 8) {
            Text(status)
                .font(.footnote)
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .truncationMode(.tail)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityIdentifier(statusIdentifier)
            ViewSwitch(views: views, current: current, select: select)
        }
        .padding(.leading)
        .padding(.trailing, 8)
        .frame(minHeight: 44)
        .background(.bar)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("doc-status-bar")
    }
}

/// Save (the file's own format) and Save As… (a format list with what the chosen format drops) for DOC42 files.
/// Saving in another editable format makes the screen refer to the new file (AppModel.saveAs).
struct DocumentSaveMenu: View {
    @Environment(AppModel.self) private var model
    let file: OpenedFile
    @State private var choosing = false

    var body: some View {
        Menu {
            // A Word 97 file is saved as .docx: Save opens Save As with .docx chosen.
            Button { if SaveAs.savesInOwnFormat(file.ext) { Task { await model.saveAs(file, to: file.ext) } } else { choosing = true } } label: {
                Label(tr("text_save"), suite: "square.and.arrow.down")
            }
            .accessibilityIdentifier("doc-save")
            Button { choosing = true } label: {
                Label(tr("save_as_dialog"), suite: "square.and.arrow.down.on.square")
            }
            .accessibilityIdentifier("save-as")
        } label: {
            Label(tr("text_save"), suite: "square.and.arrow.down")
        }
        .accessibilityIdentifier("save-menu")
        .sheet(isPresented: $choosing) {
            SaveAsSheet(file: file) { format in
                choosing = false
                Task { await model.saveAs(file, to: format) }
            }
        }
    }
}

/// The format choice of Save As…: every format DOC42 writes on iOS, the current one first and chosen.
struct SaveAsSheet: View {
    let file: OpenedFile
    let save: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var chosen: String = ""

    private var formats: [String] { SaveAs.formats(ext: file.ext, writable: saveFormats(kind: .document)) }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(formats, id: \.self) { format in
                        Button { chosen = format } label: {
                            HStack {
                                Text(SaveAs.formatLabel(format)).foregroundStyle(.primary)
                                Spacer()
                                if chosen == format { Image(suite: "checkmark").foregroundStyle(.tint) }
                            }
                            .contentShape(Rectangle())
                        }
                        .accessibilityAddTraits(chosen == format ? .isSelected : [])
                        .accessibilityIdentifier("save-\(format)")
                    }
                } header: {
                    Text(tr("save_format"))
                } footer: {
                    if let key = SaveAs.lossKey(from: file.ext, to: chosen) {
                        Text(tr(key, file.name)).accessibilityIdentifier("save-loss")
                    }
                }
            }
            .accessibilityIdentifier("save-formats")
            .navigationTitle(tr("save_as_dialog"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(tr("cancel")) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(tr("text_save")) { save(chosen) }.accessibilityIdentifier("save-confirm")
                }
            }
        }
        // Full height: every format and the line under the list (what the chosen format drops) stay in view.
        .presentationDetents([.large])
        .onAppear { if chosen.isEmpty { chosen = formats[0] } }
    }
}
