import SwiftUI

/// Typing on the page (approved 2026-12-08, canvas page 12): a Word, OpenDocument or RTF document as a white page on
/// the light desk (white in both themes), each paragraph typed into where it stands. A paragraph is written back when
/// the cursor leaves it, when typing pauses or when the keyboard is hidden — one Undo step each — and the file is then
/// saved in place. Return starts a new paragraph. Above the keyboard: Undo, Redo and Hide keyboard.
///
/// This is the fallback for formats the engine's edit session does not open (it edits paragraph text through
/// office_read/office_write); Word files use `SessionPageEditor`, which keeps and sets character formatting.
struct ParagraphPageEditor: View {
    @Environment(AppModel.self) private var model
    let file: OpenedFile
    let html: String
    @State private var count = 0
    @State private var texts: [Int: String] = [:]
    @State private var drafts: [Int: String] = [:]
    @State private var styles: [String] = []
    @State private var failure: String?
    @FocusState private var focused: Int?
    @State private var idle: Task<Void, Never>?

    /// How long typing may pause before the paragraph is written back.
    static let idleDelay: Duration = .seconds(2)

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if let failure {
                    ErrorText(text: failure).padding(.bottom, 12)
                }
                LazyVStack(alignment: .leading, spacing: 10) {
                    ForEach(0..<count, id: \.self) { index in
                        paragraph(index)
                    }
                }
            }
            .padding(.horizontal, 28)
            .padding(.vertical, 32)
            .frame(maxWidth: 640, alignment: .topLeading)
            .frame(minHeight: 480, alignment: .top)
            .background(Color.white)
            .clipShape(RoundedRectangle(cornerRadius: 2))
            .shadow(color: .black.opacity(0.15), radius: 3, y: 1)
            .environment(\.colorScheme, .light)
            .padding(.horizontal, 12)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(Color(.systemGray5))
        .accessibilityIdentifier("page-editor")
        .task(id: file.bytes) { await reload() }
        .onChange(of: focused) { old, _ in if let old { commit(old) } }
        .onDisappear { if let focused { commit(focused) } }
        .toolbar {
            ToolbarItemGroup(placement: .keyboard) {
                Button { commitThen { model.history(file, undo: true) } } label: { Label(tr("editor_undo"), suite: "undo") }
                    .disabled(!model.canUndo(file.id) && !hasDraft)
                    .accessibilityIdentifier("format-undo")
                Button { commitThen { model.history(file, undo: false) } } label: { Label(tr("editor_redo"), suite: "redo") }
                    .disabled(!model.canRedo(file.id))
                    .accessibilityIdentifier("format-redo")
                Spacer()
                Button { focused = nil } label: { Label(tr("editor_hide_keyboard"), suite: "down") }
                    .accessibilityIdentifier("hide-keyboard")
            }
        }
    }

    private var hasDraft: Bool { focused.map { drafts[$0] != nil && drafts[$0] != texts[$0] } ?? false }

    private func paragraph(_ index: Int) -> some View {
        let style = styles.indices.contains(index) ? styles[index] : "p"
        return TextField("", text: Binding(get: { drafts[index] ?? texts[index] ?? "" }, set: { value in
            drafts[index] = value
            scheduleIdleCommit(index)
        }), axis: .vertical)
        .font(Self.font(style))
        .foregroundStyle(Color(white: 0.11))
        .focused($focused, equals: index)
        .textInputAutocapitalization(.sentences)
        .padding(.leading, style == "li" ? 18 : 0)
        .overlay(alignment: .topLeading) {
            if style == "li" {
                Circle().fill(Color(white: 0.2)).frame(width: 5, height: 5).padding(.top, 9)
            }
        }
        .frame(minHeight: 28)
        .accessibilityIdentifier("paragraph-\(index)")
        .task { await load(index) }
    }

    static func font(_ style: String) -> Font {
        switch style {
        case "h1": return .system(.title, design: .serif).weight(.bold)
        case "h2": return .system(.title2, design: .serif).weight(.bold)
        case "h3", "h4", "h5", "h6": return .system(.title3, design: .serif).weight(.semibold)
        default: return .system(.body, design: .serif)
        }
    }

    private func reload() async {
        failure = nil
        let bytes = file.bytes, ext = file.ext
        do {
            let first = try await Engine.run { try officeRead(bytes: bytes, ext: ext, index: 0, address: "") }
            let editing = focused
            // Keep what is being typed in the focused paragraph; everything else is read again.
            var kept: [Int: String] = [:]
            if let editing, let draft = drafts[editing] { kept[editing] = draft }
            texts = [0: first.text]
            drafts = kept
            count = Int(first.count)
            styles = Self.paragraphStyles(html: html, count: count)
        } catch {
            count = 0
            failure = error.engineMessage
        }
    }

    private func load(_ index: Int) async {
        guard texts[index] == nil else { return }
        let bytes = file.bytes, ext = file.ext
        if let field = try? await Engine.run({ try officeRead(bytes: bytes, ext: ext, index: UInt32(index), address: "") }),
           bytes == file.bytes {
            texts[index] = field.text
        }
    }

    private func scheduleIdleCommit(_ index: Int) {
        idle?.cancel()
        idle = Task {
            try? await Task.sleep(for: Self.idleDelay)
            guard !Task.isCancelled else { return }
            // A Return splits the paragraph: that is written when the cursor moves on, so indexes stay put while typing.
            if let draft = drafts[index], !draft.contains("\n") { commit(index) }
        }
    }

    private func commitThen(_ action: @escaping () -> Void) {
        guard let focused, hasDraft else { action(); return }
        commit(focused, then: action)
    }

    private func commit(_ index: Int, then action: (() -> Void)? = nil) {
        guard let draft = drafts[index], draft != texts[index] else { action?(); return }
        let source = file
        Task {
            do {
                let field = OfficeField(count: UInt32(count), title: "", text: draft, notes: "")
                let bytes = try await Engine.run {
                    try officeWrite(bytes: source.bytes, ext: source.ext, index: UInt32(index), address: "", field: field)
                }
                texts[index] = draft
                if focused != index { drafts[index] = nil }
                try await model.replace(source, with: bytes)
            } catch is CancellationError {
            } catch {
                model.notify(error.engineMessage, error: true)
            }
            action?()
        }
    }

    /// The style of each body paragraph (h1…h6, li or p) from the engine's HTML, in document order, outside tables.
    /// Used only when it lines up with the engine's paragraphs; otherwise every paragraph is body text.
    static func paragraphStyles(html: String, count: Int) -> [String] {
        var body = html
        if let start = body.range(of: "<body", options: .caseInsensitive) { body = String(body[start.lowerBound...]) }
        body = body.replacingOccurrences(of: "<table[\\s\\S]*?</table>", with: "", options: [.regularExpression, .caseInsensitive])
        guard let regex = try? NSRegularExpression(pattern: "<(h[1-6]|p|li)[\\s>]", options: [.caseInsensitive]) else { return [] }
        let ns = body as NSString
        let tags = regex.matches(in: body, range: NSRange(location: 0, length: ns.length)).map { ns.substring(with: $0.range(at: 1)).lowercased() }
        return tags.count == count ? tags : []
    }
}
