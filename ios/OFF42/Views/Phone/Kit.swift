import SwiftUI
import UIKit

// MARK: - OFF42 mobile kit
//
// The only building blocks of the phone screens (BRIEF-mobile-v3, canvas page "Стиль"). Every app uses the same
// parts; the accent family (`Theme.app`) is the only per-app difference. Native controls where the kit maps to
// them: the navigation bar (app bar, edit bar, selection bar), sheets with detents (bottom sheet, Save As), menus
// ("More"), segmented pickers (view modes), toggles and sliders.

/// An outline icon: the suite set, or an SF Symbol outline for the few the suite lacks ("dots" = vertical ellipsis).
struct KitIcon: View {
    let name: String
    var side: CGFloat = 22

    var body: some View {
        switch name {
        case "dots":
            Image(systemName: "ellipsis").font(.system(size: side * 0.8, weight: .semibold)).rotationEffect(.degrees(90))
                .frame(width: side, height: side)
        case "subscript":
            // The suite set draws only superscript; the system's outline subscript matches it.
            Image(systemName: "textformat.subscript").font(.system(size: side * 0.8)).frame(width: side, height: side)
        case "dotsH":
            Image(systemName: "ellipsis").font(.system(size: side * 0.8, weight: .semibold)).frame(width: side, height: side)
        default:
            Image(suite: name, side: side)
        }
    }
}

/// A 48-point icon button (app bars, rows). `selected` fills it with the accent container.
struct IconButton: View {
    let symbol: String
    let label: String
    var identifier: String
    var selected = false
    var side: CGFloat = 22
    var size: CGFloat = Theme.iconButton
    var tint: Color? = nil
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            KitIcon(name: symbol, side: side)
                .frame(width: size, height: size)
                .background(selected ? Theme.on : .clear, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(selected ? Theme.onText : (tint ?? Theme.text))
        .accessibilityLabel(label)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier(identifier)
    }
}

// MARK: Bars

enum KitNav {
    case back, close, menu, done, none

    var symbol: String {
        switch self {
        case .back: return "back"
        case .close: return "close"
        case .menu: return "menu"
        case .done: return "check"
        case .none: return ""
        }
    }

    var label: String {
        switch self {
        case .back: return tr("back")
        case .close: return tr("close")
        case .menu: return tr("mob_menu")
        case .done: return tr("done")
        case .none: return ""
        }
    }
}

/// App bar 64 (in the navigation bar): navigation (back, close, menu, or the accent check "Done" of edit mode),
/// title 18 medium with an optional 12 subtitle, then at most three icon buttons and "More" (`trailing`).
/// `tinted` is the selection bar (accent container).
struct KitAppBar<Trailing: View>: ViewModifier {
    let title: String
    var subtitle: String = ""
    var nav: KitNav = .back
    var navIdentifier = "editor-back"
    var tinted = false
    var trailingCount = 3
    /// The accessibility value of the title: an open file's full name (extension included).
    var titleValue = ""
    var onNav: () -> Void
    @ViewBuilder var trailing: () -> Trailing

    private var titleWidth: CGFloat {
        let width = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.screen.bounds.width }.first ?? 390
        return max(90, width - (nav == .none ? 16 : 56) - CGFloat(trailingCount) * Theme.iconButton - 96)
    }

    func body(content: Content) -> some View {
        content
            .navigationBarBackButtonHidden(true)
            .navigationBarTitleDisplayMode(.inline)
            .toolbarBackground(tinted ? Theme.on : Theme.background, for: .navigationBar)
            .toolbarBackground(.visible, for: .navigationBar)
            .toolbar {
                if #available(iOS 26.0, *) {
                    ToolbarItem(placement: .topBarLeading) { leading }.sharedBackgroundVisibility(.hidden)
                    ToolbarItem(placement: .topBarTrailing) { HStack(spacing: 0) { trailing() } }.sharedBackgroundVisibility(.hidden)
                } else {
                    ToolbarItem(placement: .topBarLeading) { leading }
                    ToolbarItem(placement: .topBarTrailing) { HStack(spacing: 0) { trailing() } }
                }
            }
    }

    private var leading: some View {
        HStack(spacing: 4) {
            if nav != .none {
                IconButton(symbol: nav.symbol, label: nav.label, identifier: navIdentifier, side: nav == .done ? 24 : 22,
                           tint: nav == .done ? Theme.accentText : (tinted ? Theme.onText : Theme.text), action: onNav)
            }
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(.system(size: 18, weight: .medium)).lineLimit(1).truncationMode(.middle)
                    .foregroundStyle(tinted ? Theme.onText : Theme.text)
                if !subtitle.isEmpty {
                    Text(subtitle).font(.system(size: 12)).foregroundStyle(Theme.sub).lineLimit(1)
                        .accessibilityIdentifier("file-status")
                }
            }
            // Toolbar items are sized by their content: the title gets the bar's width less the buttons.
            .frame(width: titleWidth, alignment: .leading)
            .accessibilityElement(children: .combine)
            .accessibilityValue(titleValue)
            .accessibilityIdentifier("editor-title")
        }
    }
}

extension View {
    func kitAppBar<T: View>(_ title: String, subtitle: String = "", nav: KitNav = .back, navIdentifier: String = "editor-back",
                            tinted: Bool = false, trailingCount: Int = 3, titleValue: String = "", onNav: @escaping () -> Void,
                            @ViewBuilder trailing: @escaping () -> T) -> some View {
        modifier(KitAppBar(title: title, subtitle: subtitle, nav: nav, navIdentifier: navIdentifier, tinted: tinted, trailingCount: trailingCount,
                           titleValue: titleValue, onNav: onNav, trailing: trailing))
    }

    /// Edit mode bar: the accent check "Done" at the left in place of back, title, then Undo, Redo and More.
    func kitEditBar<M: View>(_ title: String, subtitle: String = "", canUndo: Bool, canRedo: Bool, done: @escaping () -> Void,
                             undo: @escaping () -> Void, redo: @escaping () -> Void, @ViewBuilder more: @escaping () -> M) -> some View {
        kitAppBar(title, subtitle: subtitle, nav: .done, navIdentifier: "doc-done", onNav: done) {
            IconButton(symbol: "undo", label: tr("editor_undo"), identifier: "undo", action: undo).disabled(!canUndo).opacity(canUndo ? 1 : 0.4)
            IconButton(symbol: "redo", label: tr("editor_redo"), identifier: "redo", action: redo).disabled(!canRedo).opacity(canRedo ? 1 : 0.4)
            more()
        }
    }

    /// Selection bar: tinted "Selected: N" with close, select all and More.
    func kitSelectionBar<M: View>(count: Int, close: @escaping () -> Void, selectAll: @escaping () -> Void,
                                  @ViewBuilder more: @escaping () -> M) -> some View {
        kitAppBar(tr("mob_selected_count", count), nav: .close, navIdentifier: "select-close", tinted: true, trailingCount: 2, onNav: close) {
            IconButton(symbol: "checkCircle", label: tr("mob_select_all"), identifier: "select-all", tint: Theme.onText, action: selectAll)
            more()
        }
    }
}

/// "More" in an app bar: a native menu. Destructive items go last with `role: .destructive`.
struct KitMore<Items: View>: View {
    var identifier = "save-menu"
    var tint: Color? = nil
    @ViewBuilder var items: () -> Items

    var body: some View {
        Menu { items() } label: {
            KitIcon(name: "dots").frame(width: Theme.iconButton, height: Theme.iconButton).contentShape(Rectangle())
        }
        .foregroundStyle(tint ?? Theme.text)
        .accessibilityLabel(tr("mob_more"))
        .accessibilityIdentifier(identifier)
    }
}

/// Home header: the pill search field 52 (menu at the left, list/grid toggle at the right).
struct KitHomeHeader: View {
    @Binding var text: String
    var placeholder: String
    var layoutSymbol: String
    var layoutLabel: String
    let menu: () -> Void
    let layout: () -> Void

    var body: some View {
        HStack(spacing: 4) {
            IconButton(symbol: "menu", label: tr("mob_menu"), identifier: "home-drawer", size: Theme.touch, tint: Theme.sub, action: menu)
            TextField(placeholder, text: $text)
                .font(.system(size: 16))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.search)
                .accessibilityIdentifier("browser-search")
            if !text.isEmpty {
                IconButton(symbol: "close", label: tr("mob_clear"), identifier: "search-clear", side: 18, size: Theme.touch, tint: Theme.sub) { text = "" }
            }
            IconButton(symbol: layoutSymbol, label: layoutLabel, identifier: "home-layout", size: Theme.touch, tint: Theme.sub, action: layout)
        }
        .padding(.horizontal, 4)
        .frame(height: Theme.homeSearch)
        .background(Theme.surface, in: Capsule())
    }
}

/// Search bar: back + pill field 48 with a match counter; up/down steps for in-document search.
struct KitSearchBar: View {
    @Binding var text: String
    var placeholder: String
    var count: String = ""
    var steps = false
    var autofocus = true
    var identifier = "find-field"
    let close: () -> Void
    var previous: () -> Void = {}
    var next: () -> Void = {}
    var submit: () -> Void = {}
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: 4) {
            IconButton(symbol: "back", label: tr("mob_close_search"), identifier: "search-close", action: close)
            HStack(spacing: 10) {
                TextField(placeholder, text: $text)
                    .font(.system(size: 16))
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .focused($focused)
                    .submitLabel(.search)
                    .onSubmit(submit)
                    .accessibilityIdentifier(identifier)
                if !count.isEmpty {
                    Text(count).font(.system(size: 13)).foregroundStyle(Theme.sub).lineLimit(1).accessibilityIdentifier("find-count")
                }
            }
            .padding(.horizontal, 16)
            .frame(height: Theme.searchField)
            .background(Theme.surface, in: Capsule())
            if steps {
                IconButton(symbol: "up", label: tr("mob_previous"), identifier: "find-previous", size: Theme.touch, action: previous)
                IconButton(symbol: "down", label: tr("mob_next"), identifier: "find-next", size: Theme.touch, action: next)
            }
        }
        .padding(.leading, 4).padding(.trailing, 8)
        .frame(height: Theme.appBar)
        .background(Theme.background)
        .overlay(alignment: .bottom) { Rectangle().fill(Theme.line).frame(height: 1) }
        .onAppear { if autofocus { focused = true } }
    }
}

// MARK: Strips and bars at the bottom

/// Tool strip 52 above the keyboard: 44×44 buttons, radius 12; the active one in the accent container.
struct KitToolStrip<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 2) { content() }.padding(.horizontal, 4)
        }
        .frame(height: Theme.toolStrip)
        .background(Theme.bar)
        .overlay(alignment: .top) { Rectangle().fill(Theme.line).frame(height: 1) }
    }
}

/// One tool of a strip.
struct KitTool: View {
    let symbol: String
    let label: String
    var identifier: String
    var on = false
    let action: () -> Void

    var body: some View {
        IconButton(symbol: symbol, label: label, identifier: identifier, selected: on, size: Theme.touch, action: action)
    }
}

/// A letter tool (B, I, U, S) of a strip.
struct KitLetterTool: View {
    let letter: String
    let label: String
    var identifier: String
    var font: Font = .system(size: 18)
    var underlined = false
    var on = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(letter).font(font).underline(underlined)
                .frame(width: Theme.touch, height: Theme.touch)
                .background(on ? Theme.on : .clear, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                .foregroundStyle(on ? Theme.onText : Theme.text)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
        .accessibilityIdentifier(identifier)
    }
}

/// The underlined serif "A" that opens the Format sheet, first in a strip.
struct KitFormatTool: View {
    var identifier = "format-sheet"
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text("A").font(.custom("Georgia", size: 22).weight(.bold)).underline()
                .foregroundStyle(Theme.accentText)
                .frame(width: Theme.touch, height: Theme.touch)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(tr("mob_format"))
        .accessibilityIdentifier(identifier)
    }
}

/// The thin separator between groups of a tool strip.
struct KitStripSeparator: View {
    var body: some View { Rectangle().fill(Theme.line).frame(width: 1, height: 24).padding(.horizontal, 4) }
}

/// One item of the bottom action bar.
struct KitAction: Identifiable {
    enum Kind { case normal, danger, on }
    let symbol: String
    let label: String
    let identifier: String
    var kind: Kind = .normal
    var enabled = true
    let action: () -> Void
    var id: String { identifier }
}

/// Bottom action bar 80: icon 22 in a 56×32 pill + 11 label, up to five; "Delete" red and last; the active tool in
/// the accent pill.
struct KitActionBar: View {
    let items: [KitAction]

    var body: some View {
        // More than five would be dropped silently (a hidden Delete was found in PdfPages): stop debug builds instead.
        assert(items.count <= 5, "KitActionBar holds at most five commands")
        return HStack(alignment: .top, spacing: 0) {
            ForEach(items.prefix(5)) { item in
                Button(action: item.action) {
                    VStack(spacing: 4) {
                        KitIcon(name: item.symbol)
                            .frame(width: 56, height: 32)
                            .background(item.kind == .on ? Theme.on : .clear, in: Capsule())
                        Text(item.label).font(.system(size: 11)).lineLimit(1)
                    }
                    .frame(maxWidth: .infinity)
                    .foregroundStyle(color(item))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(!item.enabled)
                .opacity(item.enabled ? 1 : 0.4)
                .accessibilityIdentifier(item.identifier)
            }
        }
        .padding(.top, 8).padding(.horizontal, 4)
        .frame(height: Theme.actionBar, alignment: .top)
        .background(Theme.bar.ignoresSafeArea(edges: .bottom))
        .overlay(alignment: .top) { Rectangle().fill(Theme.line).frame(height: 1) }
    }

    private func color(_ item: KitAction) -> Color {
        switch item.kind {
        case .danger: return Theme.danger
        case .on: return Theme.onText
        case .normal: return Theme.text
        }
    }
}

// MARK: Buttons

/// Extended FAB (icon + word), bottom right; only for the screen's main action.
struct KitFAB: View {
    let symbol: String
    let title: String
    var identifier: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                KitIcon(name: symbol, side: 24)
                Text(title).font(.system(size: 15, weight: .semibold))
            }
            .padding(.leading, 16).padding(.trailing, 20)
            .frame(height: Theme.fabHeight)
            .foregroundStyle(Theme.onFab)
            .background(Theme.fab, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
            .shadow(color: .black.opacity(0.22), radius: 6, y: 4)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(identifier)
        .padding(.trailing, 16).padding(.bottom, 24)
    }
}

/// Primary pill 52 filled with the accent.
struct KitPrimaryButton: View {
    let title: String
    var identifier: String
    var enabled = true
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title).font(.system(size: 16, weight: .semibold)).lineLimit(1)
                .frame(maxWidth: .infinity).frame(height: Theme.pill)
                .foregroundStyle(.white)
                .background(Theme.accent.opacity(enabled ? 1 : 0.4), in: Capsule())
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .accessibilityIdentifier(identifier)
    }
}

/// Secondary pill 52, outlined.
struct KitSecondaryButton: View {
    let title: String
    var identifier: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title).font(.system(size: 16, weight: .semibold)).lineLimit(1)
                .frame(maxWidth: .infinity).frame(height: Theme.pill)
                .foregroundStyle(Theme.accentText)
                .overlay(Capsule().stroke(Theme.line2, lineWidth: 1))
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(identifier)
    }
}

/// The footer of a step screen: one or two pills, full width.
struct KitFooter<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        HStack(spacing: 10) { content() }
            .padding(.horizontal, 16).padding(.top, 12).padding(.bottom, 24)
            .background(Theme.bar.ignoresSafeArea(edges: .bottom))
            .overlay(alignment: .top) { Rectangle().fill(Theme.line).frame(height: 1) }
    }
}

// MARK: Choices

/// A chip: a choice (filled accent container when on), or a drop-down with a chevron.
struct Chip: View {
    let title: String
    var selected = false
    var identifier: String
    var symbol: String? = nil
    var drop = false
    var height: CGFloat = Theme.chip
    let action: () -> Void

    var body: some View {
        Button(action: action) { KitChipLabel(title: title, selected: selected, symbol: symbol, drop: drop, height: height) }
            .buttonStyle(.plain)
            .accessibilityAddTraits(selected ? .isSelected : [])
            .accessibilityIdentifier(identifier)
    }
}

/// The look of a chip (also used as the label of a drop-down `Menu`).
struct KitChipLabel: View {
    let title: String
    var selected = false
    var symbol: String? = nil
    var drop = false
    var height: CGFloat = Theme.chip

    var body: some View {
        HStack(spacing: 6) {
            if let symbol { KitIcon(name: symbol, side: 16) }
            Text(title).font(.system(size: 13, weight: selected ? .semibold : .regular)).lineLimit(1)
            if drop { KitIcon(name: "down", side: 14) }
        }
        .padding(.leading, symbol == nil ? 14 : 10).padding(.trailing, drop ? 10 : 14)
        .frame(height: height)
        .foregroundStyle(selected ? Theme.onText : Theme.text)
        .background(selected ? Theme.on : .clear, in: Capsule())
        .overlay(Capsule().stroke(selected ? .clear : Theme.line2, lineWidth: 1))
        .frame(minHeight: Theme.touch)
        .contentShape(Rectangle())
    }
}

/// Choices as chips, wrapping onto more lines.
struct KitChoices<Value: Hashable>: View {
    let items: [(value: Value, title: String)]
    @Binding var selection: Value
    var identifier: String
    var enabled: (Value) -> Bool = { _ in true }

    var body: some View {
        KitFlow(spacing: 8) {
            ForEach(items.indices, id: \.self) { i in
                let item = items[i]
                Chip(title: item.title, selected: item.value == selection, identifier: "\(identifier)-\(item.value)") { selection = item.value }
                    .disabled(!enabled(item.value))
                    .opacity(enabled(item.value) ? 1 : 0.4)
            }
        }
    }
}

/// A row of chips that scrolls sideways (home filters).
struct KitChipRow<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) { content() }.padding(.horizontal, 16)
        }
    }
}

/// Wraps its children onto lines (chips).
struct KitFlow: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        var x: CGFloat = 0, y: CGFloat = 0, line: CGFloat = 0, widest: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            if x > 0 && x + size.width > width { y += line + spacing; x = 0; line = 0 }
            x += size.width + spacing
            line = max(line, size.height)
            widest = max(widest, x - spacing)
        }
        return CGSize(width: proposal.width ?? widest, height: y + line)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX, y = bounds.minY, line: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            if x > bounds.minX && x + size.width > bounds.maxX { y += line + spacing; x = bounds.minX; line = 0 }
            view.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
            x += size.width + spacing
            line = max(line, size.height)
        }
    }
}

/// View modes are segmented controls (native).
struct KitSegments<Value: Hashable>: View {
    let items: [(value: Value, title: String)]
    @Binding var selection: Value
    var identifier: String
    /// Identifiers of the segments themselves (same order as `items`), when tests or tools address them.
    var segmentIdentifiers: [String] = []

    var body: some View {
        Picker("", selection: $selection) {
            ForEach(items.indices, id: \.self) { i in
                Text(items[i].title).tag(items[i].value)
                    .accessibilityIdentifier(segmentIdentifiers.indices.contains(i) ? segmentIdentifiers[i] : "")
            }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .accessibilityIdentifier(identifier)
    }
}

// MARK: Rows and fields

/// A setting: title, optional subtitle, a trailing control (a switch by default).
struct KitOption<Control: View>: View {
    let title: String
    var subtitle = ""
    @ViewBuilder var control: () -> Control

    var body: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.system(size: 15)).foregroundStyle(Theme.text)
                if !subtitle.isEmpty { Text(subtitle).font(.system(size: 12)).foregroundStyle(Theme.sub) }
            }
            Spacer(minLength: 8)
            control()
        }
        .frame(minHeight: 52)
    }
}

/// A switch row.
struct KitSwitch: View {
    let title: String
    var subtitle = ""
    @Binding var isOn: Bool
    var identifier: String

    var body: some View {
        KitOption(title: title, subtitle: subtitle) {
            Toggle("", isOn: $isOn).labelsHidden().tint(Theme.accent).accessibilityIdentifier(identifier)
        }
    }
}

/// A slider with its name and value.
struct KitSlider: View {
    let title: String
    @Binding var value: Double
    var range: ClosedRange<Double> = 0...100
    var format: (Double) -> String = { "\(Int($0)) %" }
    var identifier: String

    var body: some View {
        VStack(spacing: 8) {
            HStack {
                Text(title).font(.system(size: 14))
                Spacer()
                Text(format(value)).font(.system(size: 14, weight: .semibold))
            }
            Slider(value: $value, in: range).tint(Theme.accent).accessibilityIdentifier(identifier)
        }
    }
}

/// A text field 52 on the surface, with the extension shown after the name.
struct KitField: View {
    @Binding var text: String
    var suffix = ""
    var placeholder = ""
    var identifier: String

    var body: some View {
        HStack(spacing: 0) {
            TextField(placeholder, text: $text)
                .font(.system(size: 16))
                .fixedSize(horizontal: !suffix.isEmpty, vertical: false)
                .accessibilityIdentifier(identifier)
            if !suffix.isEmpty {
                Text(suffix).font(.system(size: 16)).foregroundStyle(Theme.sub)
                Spacer(minLength: 0)
            }
        }
        .padding(.horizontal, 16)
        .frame(height: Theme.pill)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    }
}

/// A small label above a group of a sheet.
struct KitLabel: View {
    let text: String
    var body: some View { Text(text).font(.system(size: 13)).foregroundStyle(Theme.sub).frame(maxWidth: .infinity, alignment: .leading) }
}

/// A navigation row on the surface: leading icon, small caption, value, chevron.
struct KitNavRow<Lead: View>: View {
    let caption: String
    let value: String
    var identifier: String
    @ViewBuilder var lead: () -> Lead
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 14) {
                lead()
                VStack(alignment: .leading, spacing: 0) {
                    Text(caption).font(.system(size: 12)).foregroundStyle(Theme.sub)
                    Text(value).font(.system(size: 15)).foregroundStyle(Theme.text).lineLimit(1)
                }
                Spacer(minLength: 0)
                KitIcon(name: "next", side: 20).foregroundStyle(Theme.sub)
            }
            .padding(.leading, 14).padding(.trailing, 8)
            .frame(minHeight: 56)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(identifier)
    }
}

/// A row of a bottom sheet: icon, title, optional subtitle; destructive in red.
struct KitSheetRow: View {
    let symbol: String
    let title: String
    var subtitle = ""
    var danger = false
    var identifier: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 16) {
                KitIcon(name: symbol).foregroundStyle(danger ? Theme.danger : Theme.sub)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.system(size: 15))
                    if !subtitle.isEmpty { Text(subtitle).font(.system(size: 12)).foregroundStyle(Theme.sub) }
                }
                Spacer(minLength: 0)
            }
            .foregroundStyle(danger ? Theme.danger : Theme.text)
            .frame(minHeight: 52)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(identifier)
    }
}

/// Round quick actions at the top of a sheet (at most four).
struct KitQuickActions: View {
    let items: [KitAction]

    var body: some View {
        HStack(spacing: 0) {
            ForEach(items.prefix(4)) { item in
                Button(action: item.action) {
                    VStack(spacing: 6) {
                        KitIcon(name: item.symbol).frame(width: 52, height: 52).background(Theme.surface, in: Circle())
                        Text(item.label).font(.system(size: 12)).lineLimit(1)
                    }
                    .foregroundStyle(item.kind == .on ? Theme.accentText : Theme.text)
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier(item.identifier)
            }
        }
        .padding(.vertical, 4)
    }
}

/// A section heading: 14 semibold secondary text, optional trailing control.
struct SectionHeader<Trailing: View>: View {
    let title: String
    @ViewBuilder var trailing: () -> Trailing

    var body: some View {
        HStack {
            Text(title).font(.system(size: 14, weight: .semibold)).foregroundStyle(Theme.sub).accessibilityAddTraits(.isHeader)
            Spacer()
            trailing()
        }
        .padding(.top, 18).padding(.bottom, 8)
    }
}

/// The coloured file type badge (W, X, P, PDF, MD, TXT…).
struct KitFileType: View {
    let ext: String
    var side: CGFloat = 40

    var body: some View {
        let type = Theme.fileType(ext)
        Text(type.text)
            .font(.system(size: type.text.count == 1 ? side * 0.375 : (type.text.count <= 3 ? side * 0.275 : side * 0.225), weight: .bold))
            .foregroundStyle(.white)
            .frame(width: side, height: side)
            .background(type.color, in: RoundedRectangle(cornerRadius: side * 0.25, style: .continuous))
            .accessibilityHidden(true)
    }
}

/// A folder in the accent colour on the surface.
struct KitFolderIcon: View {
    var side: CGFloat = 40
    var body: some View {
        KitIcon(name: "folder", side: side * 0.55).foregroundStyle(Theme.accentText)
            .frame(width: side, height: side)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: side * 0.25, style: .continuous))
            .accessibilityHidden(true)
    }
}

// MARK: Overlays

/// Bottom sheet content: title 20 semibold + close, the content, at most one primary button at the bottom.
/// Present it with `.sheet` and `.kitSheet(detents)`.
struct KitSheet<Content: View>: View {
    let title: String
    var primary: String? = nil
    var primaryIdentifier = "sheet-primary"
    var primaryEnabled = true
    var scrolls = true
    var closeIdentifier = "format-close"
    let close: () -> Void
    var action: () -> Void = {}
    @ViewBuilder var content: () -> Content

    var body: some View {
        VStack(spacing: 14) {
            HStack {
                Text(title).font(.system(size: 20, weight: .semibold)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
                Spacer()
                IconButton(symbol: "close", label: tr("close"), identifier: closeIdentifier, size: Theme.touch, action: close)
                    .padding(.trailing, -8)
            }
            .frame(height: 40)
            if scrolls {
                ScrollView { VStack(spacing: 14) { content() }.frame(maxWidth: .infinity, alignment: .leading) }
                    .scrollBounceBehavior(.basedOnSize)
            } else {
                VStack(spacing: 14) { content() }.frame(maxWidth: .infinity, alignment: .leading)
                Spacer(minLength: 0)
            }
            if let primary {
                KitPrimaryButton(title: primary, identifier: primaryIdentifier, enabled: primaryEnabled, action: action)
            }
        }
        .padding(.horizontal, 16).padding(.top, 20).padding(.bottom, 16)
        .foregroundStyle(Theme.text)
    }
}

extension View {
    /// The sheet presentation of the kit: detents, the drag handle, radius 24 and the sheet colour.
    func kitSheet(_ detents: Set<PresentationDetent> = [.medium, .large]) -> some View {
        self.presentationDetents(detents)
            .presentationDragIndicator(.visible)
            .presentationCornerRadius(Theme.sheetCorner)
            .presentationBackground(Theme.sheet)
    }
}

/// The dark context bar of text buttons above a selected text or object.
struct KitContextBar: View {
    let items: [(title: String, identifier: String, action: () -> Void)]

    var body: some View {
        HStack(spacing: 0) {
            ForEach(items.indices, id: \.self) { i in
                Button(items[i].title, action: items[i].action)
                    .font(.system(size: 14))
                    .padding(.horizontal, 11)
                    .frame(height: 44)
                    .accessibilityIdentifier(items[i].identifier)
            }
        }
        .buttonStyle(.plain)
        .foregroundStyle(Theme.toastText)
        .padding(.horizontal, 4)
        .background(Theme.toast, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .shadow(color: .black.opacity(0.28), radius: 7, y: 4)
    }
}

/// A toast with an optional action (Undo).
struct KitToast: View {
    let text: String
    var action: String? = nil
    var identifier = "toast"
    var perform: () -> Void = {}

    var body: some View {
        HStack {
            Text(text).font(.system(size: 14)).frame(maxWidth: .infinity, alignment: .leading)
            if let action {
                Button(action, action: perform).font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(Color(rgb: 0x8FB4FF)).padding(.horizontal, 12).frame(height: 40)
                    .accessibilityIdentifier("\(identifier)-action")
            }
        }
        .foregroundStyle(Theme.toastText)
        .padding(.leading, 16).padding(.trailing, 8)
        .frame(minHeight: 48)
        .background(Theme.toast, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        .shadow(color: .black.opacity(0.25), radius: 5, y: 3)
        .padding(.horizontal, 16)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(identifier)
    }
}

/// The page hint pill (page 2 of 7) at the bottom left of a reading view.
struct KitPageHint: View {
    let text: String
    var identifier = "page-count"

    var body: some View {
        Text(text).font(.system(size: 13).monospacedDigit())
            .foregroundStyle(Theme.toastText)
            .padding(.horizontal, 12).frame(height: 30)
            .background(Theme.toast, in: Capsule())
            .accessibilityIdentifier(identifier)
    }
}

/// An inline notice under the app bar: tonal card, text, text-button actions.
struct KitBanner: View {
    let text: String
    var actions: [(title: String, identifier: String, action: () -> Void)] = []

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(text).font(.system(size: 14)).lineSpacing(3).padding(.trailing, 8)
            if !actions.isEmpty {
                HStack(spacing: 4) {
                    Spacer()
                    ForEach(actions.indices, id: \.self) { i in
                        Button(actions[i].title, action: actions[i].action).font(.system(size: 14, weight: .semibold))
                            .padding(.horizontal, 12).frame(height: 40).accessibilityIdentifier(actions[i].identifier)
                    }
                }
            }
        }
        .buttonStyle(.plain)
        .foregroundStyle(Theme.onText)
        .padding(.leading, 16).padding(.trailing, 8).padding(.top, 12).padding(.bottom, 6)
        .background(Theme.on, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .padding(.horizontal, 12).padding(.vertical, 8)
        // A container: its action buttons keep their own identifiers.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("banner")
    }
}

// MARK: Colours

/// Colour swatches (text colour, highlight, fill). `nil` is "none / automatic".
struct SwatchRow: View {
    let colors: [String?]
    let selected: String?
    var identifier: String
    var size: CGFloat = 32
    let pick: (String?) -> Void

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 12) {
                ForEach(colors.indices, id: \.self) { i in
                    let value = colors[i]
                    let isOn = (value?.uppercased() ?? "") == (selected?.uppercased() ?? "")
                    Button { pick(value) } label: {
                        ZStack {
                            Circle().fill(value.flatMap { Color(hex: $0) } ?? Color.white)
                            if value == nil {
                                Path { p in p.move(to: CGPoint(x: size * 0.25, y: size * 0.75)); p.addLine(to: CGPoint(x: size * 0.75, y: size * 0.25)) }
                                    .stroke(Color.red, lineWidth: 1.5)
                            }
                            Circle().stroke(Color.black.opacity(0.12), lineWidth: 1)
                        }
                        .frame(width: size, height: size)
                        .padding(2)
                        .overlay(Circle().stroke(isOn ? Theme.accent : .clear, lineWidth: 2))
                        .frame(width: Theme.touch, height: Theme.touch)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(value ?? tr("mob_none"))
                    .accessibilityAddTraits(isOn ? .isSelected : [])
                    // "fill-FFF2CC", "fill-none": by colour, so tests and tools do not depend on the order.
                    .accessibilityIdentifier("\(identifier)-" + (value.map { $0.replacingOccurrences(of: "#", with: "").uppercased() } ?? "none"))
                }
            }
        }
    }

    static let text: [String?] = [nil, "#1B1C1F", "#6B7280", "#D33A2C", "#E8710A", "#188038", "#2B6CDF", "#8430CE"]
    static let highlight: [String?] = [nil, "#FDE68A", "#B9F6CA", "#BBDEFB", "#F8BBD0", "#FFE0B2", "#E0E0E0", "#D1C4E9"]
}

// MARK: Save As

/// One format of the Save As sheet.
struct KitFormat: Hashable {
    let ext: String
    let title: String
}

/// The one Save As sheet of every app: file name, "Format" chips, the app's options, the folder row and "Save".
/// Save As converts formats; there is no Export.
struct KitSaveAsSheet<Options: View>: View {
    @State var name: String
    let formats: [KitFormat]
    @State var format: String
    var folder: String
    var pickFolder: () -> Void = {}
    let close: () -> Void
    let save: (_ name: String, _ ext: String) -> Void
    @ViewBuilder var options: (_ ext: String) -> Options

    var body: some View {
        KitSheet(title: tr("mob_save_as_title"), primary: tr("text_save"), primaryIdentifier: "save-confirm",
                 primaryEnabled: !name.trimmingCharacters(in: .whitespaces).isEmpty, closeIdentifier: "save-cancel", close: close,
                 action: { save(name.trimmingCharacters(in: .whitespaces), format) }) {
            KitField(text: $name, suffix: "." + format, identifier: "save-name")
            KitLabel(text: tr("mob_format_label"))
            KitChoices(items: formats.map { ($0.ext, $0.title) }, selection: $format, identifier: "save")
            options(format)
            KitNavRow(caption: tr("mob_folder"), value: folder, identifier: "save-folder", lead: { KitFolderIcon(side: 32) }, action: pickFolder)
        }
    }
}
