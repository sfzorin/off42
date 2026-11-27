import SwiftUI

struct OfficeEditor: View {
    let file: OpenedFile
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var index = 0
    @State private var address = "A1"
    @State private var target = "A1"
    @State private var count = 0
    @State private var field: OfficeField?
    @State private var original: OfficeField?
    @State private var message = ""
    @State private var working = false

    init(file: OpenedFile, start: Int, cell: String) {
        self.file = file
        _index = State(initialValue: start)
        _address = State(initialValue: cell)
        _target = State(initialValue: cell)
    }

    private var changed: Bool { field != original || (file.kind == .presentation && index == count && field != nil) }
    private var indexLabel: String {
        switch file.kind {
        case .presentation: return tr("slide_n", index + 1)
        case .document: return tr("editor_paragraphs") + " · " + String(index + 1)
        default: return field?.title ?? tr("editor_formula")
        }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    if count > 1 || file.kind == .presentation {
                        HStack {
                            Button { index -= 1 } label: { Image(systemName: "chevron.backward") }
                                .disabled(index == 0 || changed || working)
                            Spacer()
                            Text(indexLabel)
                            Spacer()
                            Button { index += 1 } label: { Image(systemName: "chevron.forward") }
                                .disabled(index + 1 >= count || changed || working)
                        }.buttonStyle(.borderless)
                    }
                    if file.kind == .spreadsheet {
                        HStack {
                            TextField(tr("editor_cell", "A1"), text: $address)
                                .textInputAutocapitalization(.characters).autocorrectionDisabled()
                                .onSubmit { if !changed { target = address.uppercased() } }
                            Button(tr("open_file")) { target = address.uppercased() }
                                .disabled(changed || working || address.uppercased() == target)
                        }
                    }
                }
                if let value = field {
                    Section {
                        if file.kind == .presentation { input("editor_title", value.title, \.title) }
                        input(file.kind == .document ? "editor_body" : file.kind == .presentation ? "editor_slide_body" : "editor_formula", value.text, \.text)
                        if file.kind == .presentation { input("slides_notes_title", value.notes, \.notes) }
                    }
                    if file.kind == .presentation && index < count {
                        Button { index = count } label: { Label(tr("editor_add_slide"), systemImage: "plus") }
                            .disabled(changed || working)
                    }
                }
                if !message.isEmpty { Text(message).foregroundStyle(.red) }
            }
            .navigationTitle(file.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(tr("cancel")) { dismiss() }.disabled(working) }
                ToolbarItem(placement: .confirmationAction) {
                    Button(tr("done")) { Task { await apply() } }
                        .disabled(!changed || working || (file.kind == .spreadsheet && address.uppercased() != target))
                        .accessibilityIdentifier("apply-edit")
                }
            }
            .interactiveDismissDisabled(changed || working)
            .task(id: "\(index)/\(target)") { await read() }
        }.presentationDetents([.large])
    }

    private func input(_ key: String, _ value: String, _ path: WritableKeyPath<OfficeField, String>) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(tr(key)).font(.caption).foregroundStyle(.secondary)
            TextField(tr(key), text: Binding(get: { field?[keyPath: path] ?? value }, set: { field?[keyPath: path] = $0 }), axis: .vertical)
                .lineLimit(1...12).accessibilityIdentifier(key)
        }
    }

    private func read() async {
        field = nil
        original = nil
        message = ""
        let i = index, a = target
        do {
            let value: OfficeField
            if file.kind == .presentation && count > 0 && i == count {
                value = OfficeField(count: UInt32(count), title: "", text: "", notes: "")
            } else {
                value = try await Engine.run { try officeRead(bytes: file.bytes, ext: file.ext, index: UInt32(i), address: a) }
            }
            try Task.checkCancellation()
            count = Int(value.count)
            field = value
            original = value
        } catch { if !Task.isCancelled { message = error.engineMessage } }
    }

    private func apply() async {
        guard let field, !working else { return }
        working = true
        defer { working = false }
        let i = index, a = target
        do {
            let bytes = try await Engine.run { try officeWrite(bytes: file.bytes, ext: file.ext, index: UInt32(i), address: a, field: field) }
            try await model.replace(file, with: bytes)
            dismiss()
        } catch { message = error.engineMessage }
    }
}
