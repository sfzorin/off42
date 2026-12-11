import SwiftUI

/// Typing on the page for the formats the engine's edit session opens (Word): the page shows each paragraph with its
/// own formatting (bold, italic, underline, headings, lists, alignment); the paragraph being typed into is plain
/// text until it is written back. Above the keyboard: Undo, Redo, Bold, Italic, Underline, paragraph style,
/// alignment and Hide keyboard. Every change is one Undo step of the file and is saved in place.
struct PageEditor: View {
    let file: OpenedFile
    let html: String
    @State private var sessionOpens: Bool?

    var body: some View {
        Group {
            switch sessionOpens {
            case true?: SessionPageEditor(file: file)
            case false?: ParagraphPageEditor(file: file, html: html)
            case nil: ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: file.ext) {
            let bytes = file.bytes, ext = file.ext
            sessionOpens = (try? await Engine.run { _ = try documentSessionOpen(bytes: bytes, ext: ext) }) != nil
        }
    }
}

struct DocRun: Equatable {
    var text: String
    var bold = false
    var italic = false
    var underline = false
    var strike = false
}

/// A block of the document as the edit session describes it.
struct DocBlock: Identifiable, Equatable {
    enum Kind: Equatable { case paragraph, table, image, pageBreak }
    let id: UInt64
    let kind: Kind
    var style = "normal"
    var align = "left"
    var runs: [DocRun] = []
    /// Tables: the cells' text, row by row; images: their description.
    var rows: [[String]] = []
    var text: String { runs.map(\.text).joined() }

    static func parse(_ json: String) -> [DocBlock] {
        guard let root = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any],
              let blocks = root["blocks"] as? [[String: Any]] else { return [] }
        var result: [DocBlock] = []
        for (index, block) in blocks.enumerated() {
            let id = (block["id"] as? NSNumber)?.uint64Value ?? UInt64(1_000_000 + index)
            switch block["type"] as? String {
            case "paragraph":
                result.append(paragraph(block, id: id))
            case "table":
                let rows = (block["rows"] as? [[[String: Any]]] ?? []).map { row in
                    row.map { cell in
                        ((cell["paragraphs"] as? [[String: Any]]) ?? []).map { paragraph($0, id: 0).text }.joined(separator: "\n")
                    }
                }
                result.append(DocBlock(id: id, kind: .table, rows: rows))
            case "image":
                result.append(DocBlock(id: id, kind: .image, rows: [[block["alt"] as? String ?? ""]]))
            default:
                result.append(DocBlock(id: id, kind: .pageBreak))
            }
        }
        return result
    }

    private static func paragraph(_ block: [String: Any], id: UInt64) -> DocBlock {
        let runs = ((block["runs"] as? [[String: Any]]) ?? []).filter { $0["deleted"] as? Bool != true }.map { run in
            DocRun(text: run["text"] as? String ?? "", bold: run["bold"] as? Bool ?? false, italic: run["italic"] as? Bool ?? false,
                   underline: run["underline"] as? Bool ?? false, strike: run["strike"] as? Bool ?? false)
        }
        return DocBlock(id: id, kind: .paragraph, style: block["style"] as? String ?? "normal",
                        align: block["align"] as? String ?? "left", runs: runs)
    }
}

/// The edit commands the page sends (edit42's command JSON; offsets count Unicode scalars).
enum DocCommand {
    static func json(_ object: [String: Any]) -> String {
        (try? JSONSerialization.data(withJSONObject: object)).map { String(decoding: $0, as: UTF8.self) } ?? "{}"
    }

    static func position(_ id: UInt64, _ offset: Int) -> [String: Any] { ["id": id, "offset": offset] }

    /// Replaces only what changed between the old and the new text, so formatting around it stays.
    static func replace(_ id: UInt64, old: String, new: String) -> String? {
        let a = Array(old.unicodeScalars), b = Array(new.unicodeScalars)
        guard a != b else { return nil }
        var prefix = 0
        while prefix < a.count, prefix < b.count, a[prefix] == b[prefix] { prefix += 1 }
        var suffix = 0
        while suffix < a.count - prefix, suffix < b.count - prefix, a[a.count - 1 - suffix] == b[b.count - 1 - suffix] { suffix += 1 }
        var scalars = String.UnicodeScalarView()
        scalars.append(contentsOf: b[prefix..<(b.count - suffix)])
        var command: [String: Any] = ["command": "insert_text", "at": position(id, prefix), "text": String(scalars)]
        if a.count - suffix > prefix { command["to"] = position(id, a.count - suffix) }
        return json(command)
    }
}

struct SessionPageEditor: View {
    @Environment(AppModel.self) private var model
    let file: OpenedFile
    @State private var blocks: [DocBlock] = []
    @State private var drafts: [UInt64: String] = [:]
    /// The selected characters of the paragraph being typed into (iOS 18), as Unicode-scalar offsets.
    @State private var selected: Range<Int>?
    @State private var failure: String?
    @FocusState private var focused: UInt64?
    @State private var idle: Task<Void, Never>?
    /// After Return: the paragraph the cursor moves to once the split is written (the one after this id).
    @State private var focusAfter: UInt64?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if let failure {
                    ErrorText(text: failure).padding(.bottom, 12)
                }
                LazyVStack(alignment: .leading, spacing: 10) {
                    ForEach(blocks) { block in
                        switch block.kind {
                        case .paragraph: paragraph(block)
                        case .table: table(block)
                        case .image: image(block)
                        case .pageBreak: Divider().padding(.vertical, 8)
                        }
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
            .padding(12)
            .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(Color(.systemGray5))
        .accessibilityIdentifier("page-editor")
        .task(id: file.bytes) { await reload() }
        .onChange(of: focused) { old, _ in
            selected = nil
            if let old { commit(old) }
        }
        .onDisappear { if let focused { commit(focused) } }
        .toolbar { ToolbarItemGroup(placement: .keyboard) { formatBar } }
    }

    // MARK: Format bar

    @ViewBuilder
    private var formatBar: some View {
        Button { commitThen { model.history(file, undo: true) } } label: { Label(tr("editor_undo"), suite: "undo") }
            .disabled(!model.canUndo(file.id) && !hasDraft)
            .accessibilityIdentifier("format-undo")
        Button { commitThen { model.history(file, undo: false) } } label: { Label(tr("editor_redo"), suite: "redo") }
            .disabled(!model.canRedo(file.id))
            .accessibilityIdentifier("format-redo")
        Button { toggle("bold") } label: { Label(tr("text_bold"), suite: "bold") }
            .accessibilityAddTraits(marked("bold") ? .isSelected : [])
            .accessibilityIdentifier("format-bold")
        Button { toggle("italic") } label: { Label(tr("text_italic"), suite: "italic") }
            .accessibilityAddTraits(marked("italic") ? .isSelected : [])
            .accessibilityIdentifier("format-italic")
        Button { toggle("underline") } label: { Label(tr("text_underline"), suite: "underline") }
            .accessibilityAddTraits(marked("underline") ? .isSelected : [])
            .accessibilityIdentifier("format-underline")
        Menu {
            Section(tr("doc_paragraph_style")) {
                styleButton("normal", tr("doc_style_body"))
                styleButton("heading1", tr("doc_style_heading1"))
                styleButton("heading2", tr("doc_style_heading2"))
                styleButton("bullet_list", tr("doc_style_bullets"))
                styleButton("numbered_list", tr("doc_style_numbers"))
            }
            Section(tr("fmt_align")) {
                alignButton("left", tr("fmt_align_left"), "alignLeft")
                alignButton("center", tr("fmt_align_center"), "alignCenter")
                alignButton("right", tr("fmt_align_right"), "alignRight")
                alignButton("justify", tr("doc_justify"), "alignJustify")
            }
        } label: { Label(tr("doc_paragraph_style"), suite: "paragraph") }
        .accessibilityIdentifier("format-paragraph")
        Spacer()
        Button { focused = nil } label: { Label(tr("editor_hide_keyboard"), suite: "down") }
            .accessibilityIdentifier("hide-keyboard")
    }

    private func styleButton(_ style: String, _ title: String) -> some View {
        Button { setParagraph(["command": "set_paragraph_style", "style": style]) } label: {
            if current?.style == style { Label(title, suite: "checkmark") } else { Text(title) }
        }
        .accessibilityIdentifier("style-\(style)")
    }

    private func alignButton(_ align: String, _ title: String, _ symbol: String) -> some View {
        Button { setParagraph(["command": "set_alignment", "alignment": align]) } label: { Label(title, suite: symbol) }
            .accessibilityIdentifier("align-\(align)")
    }

    private var current: DocBlock? { focused.flatMap { id in blocks.first { $0.id == id } } }
    private var hasDraft: Bool { current.map { drafts[$0.id] != nil && drafts[$0.id] != $0.text } ?? false }

    /// Whether the selection (or the whole paragraph) already has the mark.
    private func marked(_ mark: String) -> Bool {
        guard let block = current else { return false }
        let range = selected.flatMap { $0.isEmpty ? nil : $0 }
        var position = 0
        var any = false
        for run in block.runs {
            let count = run.text.unicodeScalars.count
            defer { position += count }
            if let range, position + count <= range.lowerBound || position >= range.upperBound { continue }
            any = true
            let on = switch mark { case "bold": run.bold; case "italic": run.italic; default: run.underline }
            if !on { return false }
        }
        return any
    }

    private func toggle(_ mark: String) {
        guard let id = focused else { return }
        let value = !marked(mark)
        let range = selected.flatMap { $0.isEmpty ? nil : $0 }
        commitThen {
            var command: [String: Any] = ["command": "apply_text_style", mark: value]
            if let range {
                command["from"] = DocCommand.position(id, range.lowerBound)
                command["to"] = DocCommand.position(id, range.upperBound)
            } else {
                command["ids"] = [id]
            }
            perform([DocCommand.json(command)])
        }
    }

    private func setParagraph(_ command: [String: Any]) {
        guard let id = focused else { return }
        commitThen {
            var command = command
            command["ids"] = [id]
            perform([DocCommand.json(command)])
        }
    }

    // MARK: Blocks

    private func paragraph(_ block: DocBlock) -> some View {
        let editing = focused == block.id
        let number = listNumber(block)
        return HStack(alignment: .firstTextBaseline, spacing: 8) {
            if block.style == "bullet_list" {
                Text("•").font(Self.font(block.style))
            } else if let number {
                Text("\(number).").font(Self.font(block.style).monospacedDigit())
            }
            ZStack(alignment: .topLeading) {
                // The paragraph as it is formatted; the text field over it takes the taps and the typing.
                Text(attributed(block))
                    .font(Self.font(block.style))
                    .foregroundStyle(Color(white: 0.11))
                    .multilineTextAlignment(Self.alignment(block.align))
                    .frame(maxWidth: .infinity, alignment: Self.frameAlignment(block.align))
                    .opacity(editing ? 0 : 1)
                    .accessibilityHidden(true)
                field(block)
                    .font(Self.font(block.style).weight(block.runs.allSatisfy(\.bold) && !block.runs.isEmpty ? .bold : .regular))
                    .foregroundStyle(editing ? Color(white: 0.11) : .clear)
                    .multilineTextAlignment(Self.alignment(block.align))
            }
        }
        .frame(minHeight: 28)
    }

    @ViewBuilder
    private func field(_ block: DocBlock) -> some View {
        let text = Binding(get: { drafts[block.id] ?? block.text }, set: { value in
            drafts[block.id] = value
            scheduleCommit(block.id, text: value)
        })
        if #available(iOS 18.0, *) {
            SelectingField(text: text, selected: $selected)
                .focused($focused, equals: block.id)
                .accessibilityIdentifier("paragraph-\(index(of: block))")
        } else {
            TextField("", text: text, axis: .vertical)
                .textInputAutocapitalization(.sentences)
                .focused($focused, equals: block.id)
                .accessibilityIdentifier("paragraph-\(index(of: block))")
        }
    }

    private func index(of block: DocBlock) -> Int { blocks.filter { $0.kind == .paragraph }.firstIndex(of: block) ?? 0 }

    private func table(_ block: DocBlock) -> some View {
        Grid(horizontalSpacing: 0, verticalSpacing: 0) {
            ForEach(block.rows.indices, id: \.self) { r in
                GridRow {
                    ForEach(block.rows[r].indices, id: \.self) { c in
                        Text(block.rows[r][c])
                            .font(.system(.callout, design: .serif))
                            .foregroundStyle(Color(white: 0.11))
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(6)
                            .overlay(Rectangle().stroke(Color(white: 0.75), lineWidth: 0.5))
                    }
                }
            }
        }
        .accessibilityElement(children: .combine)
    }

    private func image(_ block: DocBlock) -> some View {
        HStack(spacing: 8) {
            Image(suite: "photo")
            Text(block.rows.first?.first ?? "").font(.callout).lineLimit(2)
        }
        .foregroundStyle(Color(white: 0.45))
        .frame(maxWidth: .infinity, minHeight: 60)
        .background(Color(white: 0.95), in: RoundedRectangle(cornerRadius: 6))
    }

    private func listNumber(_ block: DocBlock) -> Int? {
        guard block.style == "numbered_list", let at = blocks.firstIndex(of: block) else { return nil }
        var number = 1
        var i = at - 1
        while i >= 0, blocks[i].style == "numbered_list" { number += 1; i -= 1 }
        return number
    }

    private func attributed(_ block: DocBlock) -> AttributedString {
        var result = AttributedString()
        for run in block.runs {
            var piece = AttributedString(run.text)
            var intents: InlinePresentationIntent = []
            if run.bold { intents.insert(.stronglyEmphasized) }
            if run.italic { intents.insert(.emphasized) }
            if run.strike { intents.insert(.strikethrough) }
            if !intents.isEmpty { piece.inlinePresentationIntent = intents }
            if run.underline { piece.underlineStyle = .single }
            result += piece
        }
        if result.characters.isEmpty { result = AttributedString(" ") }
        return result
    }

    static func font(_ style: String) -> Font {
        switch style {
        case "heading1": return .system(.title, design: .serif).weight(.bold)
        case "heading2": return .system(.title2, design: .serif).weight(.bold)
        case "heading3", "heading4", "heading5", "heading6": return .system(.title3, design: .serif).weight(.semibold)
        default: return .system(.body, design: .serif)
        }
    }

    static func alignment(_ align: String) -> TextAlignment {
        switch align { case "center": return .center; case "right": return .trailing; default: return .leading }
    }

    static func frameAlignment(_ align: String) -> Alignment {
        switch align { case "center": return .center; case "right": return .trailing; default: return .leading }
    }

    // MARK: Writing

    private func reload() async {
        let bytes = file.bytes, ext = file.ext
        do {
            let json = try await Engine.run { try documentSessionOpen(bytes: bytes, ext: ext).snapshot(optionsJson: "") }
            let parsed = DocBlock.parse(json)
            // What is being typed in the focused paragraph is kept; everything else is read again.
            drafts = drafts.filter { $0.key == focused && parsed.contains { $0.id == focused } }
            blocks = parsed
            failure = nil
            if let after = focusAfter, let at = parsed.firstIndex(where: { $0.id == after }), at + 1 < parsed.count {
                focusAfter = nil
                focused = parsed[at + 1].id
            }
        } catch {
            failure = error.engineMessage
        }
    }

    private func scheduleCommit(_ id: UInt64, text: String) {
        idle?.cancel()
        // Return starts a new paragraph at once; other typing is written when it pauses.
        if text.contains("\n") {
            focusAfter = id
            commit(id)
            return
        }
        idle = Task {
            try? await Task.sleep(for: ParagraphPageEditor.idleDelay)
            guard !Task.isCancelled else { return }
            commit(id)
        }
    }

    private func commitThen(_ action: @escaping () -> Void) {
        guard let id = focused, hasDraft else { action(); return }
        commit(id, then: action)
    }

    private func commit(_ id: UInt64, then action: (() -> Void)? = nil) {
        guard let draft = drafts[id], let block = blocks.first(where: { $0.id == id }),
              let command = DocCommand.replace(id, old: block.text, new: draft) else { action?(); return }
        if focused != id || draft.contains("\n") { drafts[id] = nil }
        perform([command], then: action)
    }

    /// Runs commands in an edit session of the file's current bytes and saves the result as one Undo step.
    private func perform(_ commands: [String], then action: (() -> Void)? = nil) {
        let source = file
        Task {
            do {
                let bytes = try await Engine.run {
                    let session = try documentSessionOpen(bytes: source.bytes, ext: source.ext)
                    for command in commands { _ = try session.apply(commandJson: command) }
                    return try session.save(ext: source.ext, dropPackageParts: false)
                }
                try await model.replace(source, with: bytes)
            } catch is CancellationError {
            } catch {
                model.notify(error.engineMessage, error: true)
            }
            action?()
        }
    }
}

/// A paragraph's text field that reports its selection (iOS 18), for formatting part of a paragraph.
@available(iOS 18.0, *)
private struct SelectingField: View {
    @Binding var text: String
    @Binding var selected: Range<Int>?
    @State private var selection: TextSelection?

    var body: some View {
        TextField("", text: $text, selection: $selection, axis: .vertical)
            .textInputAutocapitalization(.sentences)
            .onChange(of: selection) { _, value in
                guard case let .selection(range)? = value?.indices else { selected = nil; return }
                let scalars = text.unicodeScalars
                guard let lower = range.lowerBound.samePosition(in: scalars), let upper = range.upperBound.samePosition(in: scalars) else {
                    selected = nil
                    return
                }
                let start = scalars.distance(from: scalars.startIndex, to: lower)
                selected = start..<(start + scalars.distance(from: lower, to: upper))
            }
    }
}
