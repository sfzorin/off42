import SwiftUI

// The wide frame at regular width (iPad full screen; canvas TabDoc, TabXls, TabPpt): one 64-pt bar — back, sidebar
// switch, file name and state, Undo/Redo, the file's tools, ⋮, inspector switch (and Play for a deck) — a sidebar on
// the left, the page in the middle, a 340-pt kit inspector with tabs on the right and a 40-pt status bar. The same
// phone screen object draws it, with the same controller, so a live width change keeps the document and its edits.

struct TabletBar<Tools: View, Trailing: View>: View {
    @Environment(AppModel.self) private var model
    let file: OpenedFile
    @Binding var sidebar: Bool
    var hasSidebar = true
    let canUndo: Bool
    let canRedo: Bool
    let undo: () -> Void
    let redo: () -> Void
    let back: () -> Void
    @ViewBuilder var tools: () -> Tools
    @ViewBuilder var trailing: () -> Trailing

    var body: some View {
        HStack(spacing: 4) {
            IconButton(symbol: "back", label: tr("back"), identifier: "editor-back", action: back)
            if hasSidebar {
                IconButton(symbol: "sidebar", label: tr("editor_sidebar"), identifier: "sidebar-toggle", selected: sidebar) {
                    withAnimation(.snappy) { sidebar.toggle() }
                }
            }
            VStack(alignment: .leading, spacing: 0) {
                Text(file.stem).font(.system(size: 17, weight: .semibold)).lineLimit(1).truncationMode(.middle)
                Text(EditorTitle.subtitle(file, model: model)).font(.system(size: 12)).foregroundStyle(Theme.sub).lineLimit(1)
                    .accessibilityIdentifier("file-status")
            }
            .frame(maxWidth: 220, alignment: .leading)
            .accessibilityElement(children: .combine)
            .accessibilityValue(file.name)
            .accessibilityIdentifier("editor-title")
            IconButton(symbol: "undo", label: tr("editor_undo"), identifier: "undo", action: undo)
                .disabled(!canUndo).opacity(canUndo ? 1 : 0.4)
                .keyboardShortcut("z", modifiers: .command)
            IconButton(symbol: "redo", label: tr("editor_redo"), identifier: "redo", action: redo)
                .disabled(!canRedo).opacity(canRedo ? 1 : 0.4)
                .keyboardShortcut("z", modifiers: [.command, .shift])
            Rectangle().fill(Theme.line).frame(width: 1, height: 28).padding(.horizontal, 4)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 2) { tools() }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("editor-toolbar")
            trailing()
        }
        .padding(.horizontal, 8)
        .frame(height: Theme.appBar)
        .background(Theme.background)
        .overlay(alignment: .bottom) { Rectangle().fill(Theme.line).frame(height: 1) }
    }
}

/// A 48-pt tool of the wide bar (its label is the accessibility name).
struct TabletTool: View {
    let symbol: String
    let label: String
    let identifier: String
    var on = false
    let action: () -> Void

    var body: some View {
        IconButton(symbol: symbol, label: label, identifier: identifier, selected: on, action: action)
    }
}

/// A pill menu of the wide bar (style, font, number format).
struct TabletPill<Content: View>: View {
    let title: String
    let identifier: String
    @ViewBuilder var content: () -> Content

    var body: some View {
        Menu(content: content) {
            HStack(spacing: 6) {
                Text(title).font(.system(size: 14)).lineLimit(1)
                Image(systemName: "chevron.down").font(.system(size: 11, weight: .semibold))
            }
            .foregroundStyle(Theme.text)
            .padding(.horizontal, 14).frame(height: 36)
            .overlay(Capsule().stroke(Theme.line2))
            .contentShape(Capsule())
        }
        .frame(minHeight: Theme.touch)
        .accessibilityIdentifier(identifier)
    }
}

/// The right-hand inspector: tabs on top, the content scrolling under them.
struct TabletInspector<Content: View>: View {
    let tabs: [(Int, String)]
    @Binding var tab: Int
    let identifier: String
    @ViewBuilder var content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            KitSegments(items: tabs.map { ($0.0, $0.1) }, selection: $tab, identifier: identifier,
                        segmentIdentifiers: tabs.map { "\(identifier)-\($0.0)" })
            ScrollView {
                VStack(alignment: .leading, spacing: 12) { content() }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.bottom, 24)
            }
        }
        .padding(16)
        .frame(width: 340)
        .frame(maxHeight: .infinity, alignment: .top)
        .background(Theme.sheet)
        .overlay(alignment: .leading) { Rectangle().fill(Theme.line).frame(width: 1) }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("inspector")
    }
}

/// The 40-pt status bar.
struct TabletStatus: View {
    let leading: String
    var trailing = ""
    var identifier = "tab-status"

    var body: some View {
        HStack {
            Text(leading).accessibilityIdentifier(identifier)
            Spacer()
            Text(trailing).fontWeight(.semibold).accessibilityIdentifier(identifier + "-trailing")
        }
        .font(.system(size: 13).monospacedDigit())
        .foregroundStyle(Theme.sub)
        .padding(.horizontal, 16)
        .frame(height: 40)
        .background(Theme.bar)
        .overlay(alignment: .top) { Rectangle().fill(Theme.line).frame(height: 1) }
    }
}
