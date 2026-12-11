import SwiftUI
import UniformTypeIdentifiers

/// One file or folder on the phone home screen: a recent file (where it lives), or an item of a folder on the device.
struct HomeItem: Identifiable, Hashable {
    enum Source { case recent(RecentEntry), file(URL), folder(URL) }
    let source: Source
    let name: String
    /// Opened (recents) or modified (folders).
    let date: Date?
    let opened: Bool
    var pinned = false
    /// Where it lives ("Downloads"), for recents.
    var place = ""

    var id: String {
        switch source {
        case let .recent(entry): return "r-" + entry.id.uuidString
        case let .file(url), let .folder(url): return "f-" + url.standardizedFileURL.path
        }
    }

    var isFolder: Bool { if case .folder = source { return true } else { return false } }
    var entry: RecentEntry? { if case let .recent(entry) = source { return entry } else { return nil } }
    var ext: String { (name as NSString).pathExtension.lowercased() }
    var stem: String { isFolder ? name : (name as NSString).deletingPathExtension }

    static func == (a: HomeItem, b: HomeItem) -> Bool { a.id == b.id && a.name == b.name && a.date == b.date && a.pinned == b.pinned }
    func hash(into hasher: inout Hasher) { hasher.combine(id) }
}

enum HomeScope: Hashable {
    case recent
    case pinned
    /// A folder on this device (the app's folder or one inside it).
    case folder(URL)
}

enum HomeSort: String, CaseIterable, Identifiable {
    case date, name, size
    var id: String { rawValue }
    func title(recent: Bool) -> String {
        switch self {
        case .date: return recent ? tr("mob_sort_opened") : tr("mob_sort_modified")
        case .name: return tr("mob_sort_name")
        case .size: return tr("mob_sort_size")
        }
    }
}

/// Type filter chips of the home screen (by the coloured badge's family).
enum HomeType: String, CaseIterable {
    case all, word, excel, csv, powerpoint, pdf, markdown, text, images
    /// ZIP archives: listed under All only (no chip of their own).
    case archive

    var title: String {
        switch self {
        case .all: return tr("mob_filter_all")
        case .word: return "Word"
        case .excel: return "Excel"
        case .csv: return "CSV"
        case .powerpoint: return "PowerPoint"
        case .pdf: return "PDF"
        case .markdown: return "Markdown"
        case .text: return tr("mob_type_text")
        case .images: return tr("mob_type_images")
        case .archive: return "ZIP"
        }
    }

    static func of(_ ext: String) -> HomeType {
        switch Theme.fileType(ext).text {
        case "W", "EPUB": return .word
        case "X": return .excel
        case "CSV": return .csv
        case "P": return .powerpoint
        case "PDF": return .pdf
        case "MD": return .markdown
        case "ZIP": return .archive
        case "TXT", "HTML", "{ }": return .text
        default: return .images
        }
    }
}

/// The home screen shared by every app (canvas page "Files and home": Main, FilesDrawer, FilesFolder, FilesSearch,
/// FilesActions, FilesSelect, FilesSettings), built only from the kit: the search pill (by name and by the text
/// inside files), type chips, the template strip, recents or a folder with engine-drawn thumbnails as a grid or
/// list, the object sheet of a file, several files at once (long press), and the extended "Create" button that
/// creates a file at once.
struct PhoneHome: View {
    @Environment(AppModel.self) private var model
    @Environment(\.horizontalSizeClass) private var sizeClass
    let section: AppSection
    @State private var query = ""
    @State private var searchingFolder = false
    @State private var scope: HomeScope = .recent
    @AppStorage("home-grid") private var grid = true
    @AppStorage("home-sort") private var sort: HomeSort = .date
    @State private var type: HomeType = .all
    @State private var drawer = false
    @State private var addingFolder = false
    @State private var settings = false
    @State private var choosingTemplate = false
    @State private var items: [HomeItem] = []
    @State private var corpus: [HomeItem] = []
    @State private var textHits: [(item: HomeItem, snippet: String)] = []
    @State private var selecting = false
    @State private var selection: Set<String> = []
    @State private var suppressTap = false
    @State private var actions: HomeItem?
    @State private var renaming: HomeItem?
    @State private var newName = ""
    @State private var creatingFolder = false
    @State private var moving: [HomeItem] = []
    @State private var copying = false
    @State private var deleting: [HomeItem] = []
    @State private var sharing: [URL] = []
    @State private var refresh = 0
    #if SCANNER_EDITION
    @State private var scanning = false
    @State private var importingImages = false
    #endif

    private var edition: String { model.productName }
    private var isScanner: Bool { edition == "SCN42" }
    private var searching: Bool { !query.trimmingCharacters(in: .whitespaces).isEmpty }
    private var inFolder: Bool { if case .folder = scope { return true } else { return false } }

    /// TabHome (regular width, iPad full screen): the drawer's places stay docked on the left and the cards fill the rest.
    /// (The combined development build keeps its own sections sidebar, so the drawer is not docked there.)
    private var wide: Bool { sizeClass == .regular && model.sections.count == 1 }

    var body: some View {
        HStack(spacing: 0) {
            if wide {
                HomeDrawer(section: section, scope: $scope, open: $drawer, settings: $settings, addFolder: { addingFolder = true }, docked: true)
                Rectangle().fill(Theme.line).frame(width: 1).ignoresSafeArea()
            }
            main
        }
        .background(Theme.background)
    }

    private var main: some View {
        ZStack(alignment: .bottomTrailing) {
            VStack(spacing: 0) {
                if searchingFolder && !selecting {
                    KitSearchBar(text: $query, placeholder: tr("browser_search"), count: searching ? tr("mob_files_found", nameHits.count + textHits.count) : "",
                                 identifier: "browser-search", close: { query = ""; searchingFolder = false })
                }
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        if !inFolder && !selecting {
                            KitHomeHeader(text: $query, placeholder: tr("browser_search"), layoutSymbol: grid ? "list" : "grid",
                                          layoutLabel: grid ? tr("mob_as_list") : tr("mob_as_grid"),
                                          menu: {
                                              UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
                                              withAnimation(.snappy) { drawer = true }
                                          }, layout: { grid.toggle() })
                                .padding(.horizontal, 16).padding(.top, 12)
                        }
                        if inFolder && !selecting && !searchingFolder { breadcrumb }
                        if searching {
                            results
                        } else {
                            if !inFolder { typeChips.padding(.top, 12).padding(.bottom, 4) }
                            if scope == .recent, section.creation != nil, !isScanner, !selecting { templates }
                            listHeader
                            content
                        }
                    }
                    .padding(.bottom, selecting ? 100 : 96)
                }
                .scrollDismissesKeyboard(.immediately)
                .refreshable { refresh += 1 }
                if selecting { selectionActions }
            }
            if !selecting && !searching { fab }
            if drawer && !wide { HomeDrawer(section: section, scope: $scope, open: $drawer, settings: $settings, addFolder: { addingFolder = true }).transition(.move(edge: .leading)) }
        }
        .background(Theme.background)
        .modifier(HomeBars(section: section, scope: $scope, selecting: $selecting, selection: $selection, inFolder: inFolder,
                           searchingFolder: $searchingFolder, count: chosen.count, folderTitle: folderTitle,
                           selectAll: { selection = Set(filtered.map(\.id)) }, newFolder: { newName = ""; creatingFolder = true },
                           startSelecting: { selecting = true; selection = [] }, singleSection: model.sections.count == 1))
        .task(id: "\(scope)/\(sort)/\(refresh)/\(model.recents.entries.count)/\(model.files.count)") { load() }
        .onChange(of: model.recents.entries) { _, _ in if scope != .folder(folderURL) { load() } }
        .task(id: "\(query)/\(scope)/\(refresh)") { await search() }
        .fullScreenCover(isPresented: $choosingTemplate) {
            PhoneTemplates(section: section, create: { template in
                choosingTemplate = false
                Task { await model.create(template: template, in: folderURL) }
            }, close: { choosingTemplate = false })
            .environment(model)
            .tint(Theme.accent)
        }
        .sheet(isPresented: $settings) { HomeSettings(section: section) }
        .fileImporter(isPresented: $addingFolder, allowedContentTypes: [.folder]) { result in
            switch result {
            case let .success(url): model.places.add(url); scope = .folder(url)
            case let .failure(error): model.notify(error.localizedDescription, error: true)
            }
        }
        .sheet(item: $actions) { item in
            HomeItemSheet(item: item, section: section, url: url(of: item), close: { actions = nil }) { action in
                actions = nil
                perform(action, on: item)
            }
            .kitSheet([.height(560), .large])
        }
        .sheet(isPresented: Binding(get: { !sharing.isEmpty }, set: { if !$0 { sharing = [] } })) {
            ActivitySheet(items: sharing).ignoresSafeArea()
        }
        .sheet(isPresented: Binding(get: { !moving.isEmpty }, set: { if !$0 { moving = [] } })) {
            FolderPicker(title: copying ? tr("mob_copy_to") : tr("mob_move_to")) { folder in
                transfer(moving, into: folder, copy: copying)
                moving = []
            }
        }
        .alert(tr("mob_rename"), isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
            TextField(tr("mob_name"), text: $newName).accessibilityIdentifier("rename-field")
            Button(tr("done")) { if let item = renaming { rename(item, to: newName) }; renaming = nil }
                .accessibilityIdentifier("rename-done")
            Button(tr("cancel"), role: .cancel) { renaming = nil }
        }
        .alert(tr("mob_new_folder"), isPresented: $creatingFolder) {
            TextField(tr("mob_name"), text: $newName).accessibilityIdentifier("folder-name-field")
            Button(tr("template_create")) { makeFolder() }.accessibilityIdentifier("folder-create")
            Button(tr("cancel"), role: .cancel) {}
        }
        .confirmationDialog(tr("mob_delete_title", deleting.count), isPresented: Binding(get: { !deleting.isEmpty }, set: { if !$0 { deleting = [] } }),
                            titleVisibility: .visible) {
            Button(tr("mob_delete"), role: .destructive) { delete(deleting); deleting = [] }
                .accessibilityIdentifier("delete-confirm")
        } message: { Text(tr("mob_delete_message")) }
        #if SCANNER_EDITION
        .modifier(ScanCapture(scanning: $scanning, importing: $importingImages))
        #endif
    }

    // MARK: Top

    private var folderTitle: String {
        switch scope {
        case .recent: return tr("browser_recent")
        case .pinned: return tr("mob_pinned")
        case let .folder(url): return GrantedFolders.title(url)
        }
    }

    /// "On iPhone › Work › Notes" under the folder's app bar.
    private var breadcrumb: some View {
        let root = model.places.root(of: folderURL) ?? FileStore.documents
        let depth = folderURL.pathComponents.count - root.pathComponents.count
        let parts = [GrantedFolders.title(root)] + folderURL.pathComponents.suffix(max(depth, 0))
        return VStack(spacing: 0) {
            HStack(spacing: 4) {
                ForEach(parts.indices, id: \.self) { i in
                    if i > 0 { KitIcon(name: "next", side: 14) }
                    Text(parts[i]).lineLimit(1)
                }
            }
            .font(.system(size: 13)).foregroundStyle(Theme.sub)
            .frame(maxWidth: .infinity, minHeight: 24, alignment: .leading)
            .padding(.horizontal, 16)
            HStack(spacing: 8) {
                sortMenu
                typeMenu
                Spacer()
                IconButton(symbol: grid ? "list" : "grid", label: grid ? tr("mob_as_list") : tr("mob_as_grid"), identifier: "home-layout",
                           size: Theme.touch, tint: Theme.sub) { grid.toggle() }
            }
            .padding(.leading, 16).padding(.trailing, 12).padding(.vertical, 4)
            Rectangle().fill(Theme.line).frame(height: 1)
        }
    }

    private var typeChips: some View {
        KitChipRow {
            ForEach(availableTypes, id: \.self) { kind in
                Chip(title: kind.title, selected: type == kind, identifier: "type-\(kind.rawValue)") { type = kind }
            }
        }
    }

    private var availableTypes: [HomeType] {
        let present = Set(items.filter { !$0.isFolder }.map { HomeType.of($0.ext) })
        return [.all] + HomeType.allCases.filter { $0 != .all && $0 != .archive && present.contains($0) }
    }

    private var sortMenu: some View {
        Menu {
            Picker(tr("mob_sort"), selection: $sort) {
                ForEach(HomeSort.allCases) { Text($0.title(recent: !inFolder)).tag($0) }
            }
        } label: {
            KitChipLabel(title: sort.title(recent: !inFolder), symbol: inFolder ? "sortAsc" : nil, drop: true, height: inFolder ? Theme.chip : 32)
        }
        .accessibilityIdentifier("home-sort")
    }

    private var typeMenu: some View {
        Menu {
            Picker(tr("mob_kind"), selection: $type) {
                ForEach(availableTypes, id: \.self) { Text($0 == .all ? tr("mob_all_types") : $0.title).tag($0) }
            }
        } label: {
            KitChipLabel(title: type == .all ? tr("mob_all_types") : type.title, selected: type != .all, drop: true)
        }
        .accessibilityIdentifier("home-type")
    }

    private var templates: some View {
        VStack(alignment: .leading, spacing: 0) {
            SectionHeader(title: tr("mob_create")) {
                if section.hasTemplates {
                    Button(tr("mob_all_templates")) { choosingTemplate = true }
                        .font(.system(size: 14, weight: .medium)).foregroundStyle(Theme.accentText)
                        .frame(minHeight: Theme.touch)
                        .accessibilityIdentifier("from-template")
                }
            }
            .padding(.horizontal, 16)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 12) {
                    TemplateCard(title: tr("mob_blank"), section: section, template: nil) { Task { await model.create(section, in: folderURL) } }
                        .accessibilityIdentifier("new-file")
                    ForEach(FileTemplate.all(section)) { template in
                        TemplateCard(title: template.name, section: section, template: template) {
                            Task { await model.create(template: template, in: folderURL) }
                        }
                        .accessibilityIdentifier("template-\(template.id)")
                    }
                }
                .padding(.horizontal, 16)
            }
        }
    }

    @ViewBuilder
    private var listHeader: some View {
        if !inFolder {
            SectionHeader(title: scope == .pinned ? tr("mob_pinned") : tr("browser_recent")) { sortMenu }
                .padding(.horizontal, 16)
                .accessibilityIdentifier("browser-title")
        } else {
            Color.clear.frame(height: 8)
        }
    }

    @ViewBuilder
    private var content: some View {
        let shown = filtered
        if shown.isEmpty {
            Text(tr("browser_empty"))
                .foregroundStyle(Theme.sub)
                .frame(maxWidth: .infinity, minHeight: 120)
                .accessibilityIdentifier("browser-empty")
        } else if grid {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: Theme.gridSpacing)], spacing: Theme.gridSpacing) {
                ForEach(shown) { item in cell(item, grid: true) }
            }
            .padding(.horizontal, 16)
        } else {
            LazyVStack(spacing: 0) {
                ForEach(shown) { item in cell(item, grid: false) }
            }
        }
    }

    private func cell(_ item: HomeItem, grid: Bool) -> some View {
        let selected = selection.contains(item.id)
        return Button { tap(item) } label: {
            FileCard(item: item, section: section, grid: grid, selecting: selecting, selected: selected, subtitle: subtitle(of: item),
                     url: { url(of: item) }) { actions = item }
        }
        .buttonStyle(.plain)
        .simultaneousGesture(LongPressGesture(minimumDuration: 0.45).onEnded { _ in
            guard !selecting else { return }
            suppressTap = true
            selecting = true
            selection = [item.id]
            // The button's own tap after a long press may never arrive: stop swallowing taps shortly after.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { suppressTap = false }
        })
        .accessibilityIdentifier(item.entry != nil ? "recent-\(item.name)" : (item.isFolder ? "folder-\(item.name)" : "local-\(item.name)"))
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityAction(named: tr("mob_select")) { selecting = true; selection.insert(item.id) }
    }

    private func subtitle(of item: HomeItem) -> String {
        let date = item.date.map(HomeDates.format) ?? ""
        if item.isFolder { return date }
        if inFolder, let url = url(of: item) {
            return [ByteCountFormatter.string(fromByteCount: Int64(FileOps.size(url)), countStyle: .file), date].filter { !$0.isEmpty }.joined(separator: " · ")
        }
        return [item.place, date].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    @ViewBuilder
    private var fab: some View {
        if isScanner {
            #if SCANNER_EDITION
            KitFAB(symbol: "scanner", title: tr("mob_scan"), identifier: "scan-pages") { scanning = true }
            #endif
        } else if section.creation != nil {
            KitFAB(symbol: "plus", title: tr("mob_create_fab"), identifier: "new-file-fab") { Task { await model.create(section, in: folderURL) } }
        }
    }

    // MARK: Search results

    private var nameHits: [HomeItem] {
        let q = query.trimmingCharacters(in: .whitespaces)
        var seen = Set<String>()
        return (items + corpus).filter { item in
            guard item.name.range(of: q, options: [.caseInsensitive, .diacriticInsensitive]) != nil else { return false }
            let key = url(of: item)?.standardizedFileURL.path ?? item.id
            return seen.insert(key).inserted
        }
    }

    private var results: some View {
        VStack(alignment: .leading, spacing: 0) {
            let names = nameHits
            SectionHeader(title: tr("mob_in_name", names.count)) { EmptyView() }.padding(.horizontal, 16)
            ForEach(names) { item in
                Button { tap(item) } label: {
                    FileCard(item: item, section: section, grid: false, selecting: false, selected: false, subtitle: subtitle(of: item),
                             url: { url(of: item) }, highlight: query) { actions = item }
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("hit-name-\(item.name)")
            }
            SectionHeader(title: tr("mob_in_text", textHits.count)) { EmptyView() }.padding(.horizontal, 16)
            ForEach(textHits, id: \.item.id) { hit in
                Button { tap(hit.item) } label: {
                    HStack(alignment: .top, spacing: 14) {
                        KitFileType(ext: hit.item.ext)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(hit.item.name).font(.system(size: 15, weight: .medium)).foregroundStyle(Theme.text).lineLimit(1)
                            Text(Self.marked(hit.snippet, query)).font(.system(size: 14)).foregroundStyle(Theme.sub).lineSpacing(2).lineLimit(3)
                            Text(subtitle(of: hit.item)).font(.system(size: 12)).foregroundStyle(Theme.sub)
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 16).padding(.vertical, 12)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("hit-text-\(hit.item.name)")
            }
            if names.isEmpty && textHits.isEmpty {
                Text(tr("browser_no_match")).foregroundStyle(Theme.sub).frame(maxWidth: .infinity, minHeight: 120)
                    .accessibilityIdentifier("browser-empty")
            }
        }
    }

    /// The snippet with the matches on a yellow mark (as the canvas).
    static func marked(_ text: String, _ query: String) -> AttributedString {
        var result = AttributedString(text)
        let q = query.trimmingCharacters(in: .whitespaces)
        guard !q.isEmpty else { return result }
        var from = text.startIndex
        while let range = text.range(of: q, options: [.caseInsensitive, .diacriticInsensitive], range: from..<text.endIndex) {
            if let lower = AttributedString.Index(range.lowerBound, within: result), let upper = AttributedString.Index(range.upperBound, within: result) {
                result[lower..<upper].backgroundColor = Color(rgb: 0xFDE68A)
                result[lower..<upper].foregroundColor = Color(rgb: 0x1B1C1F)
            }
            from = range.upperBound
        }
        return result
    }

    // MARK: Selection

    private var chosen: [HomeItem] { filtered.filter { selection.contains($0.id) } }

    private var selectionActions: some View {
        let picked = chosen, files = picked.filter { !$0.isFolder }
        return KitActionBar(items: [
            KitAction(symbol: "share", label: tr("share"), identifier: "selection-share", enabled: !files.isEmpty) { sharing = files.compactMap { url(of: $0) } },
            KitAction(symbol: "folder", label: tr("mob_move"), identifier: "selection-move", enabled: !picked.isEmpty) { copying = false; moving = picked },
            KitAction(symbol: "copy", label: tr("mob_duplicate"), identifier: "selection-duplicate", enabled: !files.isEmpty) { duplicate(files) },
            KitAction(symbol: "archive", label: tr("mob_compress"), identifier: "selection-zip", enabled: !picked.isEmpty) { compress(picked) },
            KitAction(symbol: "trash", label: tr("mob_delete"), identifier: "selection-delete", kind: .danger, enabled: !picked.isEmpty) { deleting = picked },
        ])
    }

    // MARK: Data

    private var folderURL: URL {
        if case let .folder(url) = scope { return url }
        return FileStore.documents
    }

    private var filtered: [HomeItem] {
        guard type != .all else { return items }
        return items.filter { $0.isFolder || HomeType.of($0.ext) == type }
    }

    private func load() {
        var result: [HomeItem]
        switch scope {
        case .recent, .pinned:
            result = model.recents.entries(of: section).filter { scope == .recent || $0.pinned }.map {
                HomeItem(source: .recent($0), name: $0.name, date: $0.opened, opened: true, pinned: $0.pinned, place: $0.folder)
            }
        case let .folder(url):
            let (folders, files) = FileOps.contents(of: url, kind: section.fileKind)
            let pinned = Set(model.recents.entries.filter(\.pinned).map { $0.path })
            result = folders.map { HomeItem(source: .folder($0), name: $0.lastPathComponent, date: FileOps.modified($0), opened: false) }
                + files.map { HomeItem(source: .file($0), name: $0.lastPathComponent, date: FileOps.modified($0), opened: false, pinned: pinned.contains($0.path)) }
        }
        let sizes = sort == .size ? Dictionary(result.map { ($0.id, url(of: $0).map(FileOps.size) ?? 0) }, uniquingKeysWith: { a, _ in a }) : [:]
        result.sort { a, b in
            if a.isFolder != b.isFolder { return a.isFolder }
            if a.pinned != b.pinned { return a.pinned }
            switch sort {
            case .date: return (a.date ?? .distantPast) > (b.date ?? .distantPast)
            case .name: return a.name.localizedStandardCompare(b.name) == .orderedAscending
            case .size: return (sizes[a.id] ?? 0) > (sizes[b.id] ?? 0)
            }
        }
        items = result
        if !availableTypes.contains(type) { type = .all }
        selection = selection.filter { id in result.contains { $0.id == id } }
    }

    /// Search by name and by the text inside files: the recents and every file of this app's kind on the device (the
    /// engine reads each file's text once per version).
    private func search() async {
        let q = query.trimmingCharacters(in: .whitespaces)
        guard !q.isEmpty else { textHits = []; corpus = []; return }
        try? await Task.sleep(for: .milliseconds(250))
        guard !Task.isCancelled else { return }
        let root = inFolder ? folderURL : FileStore.documents
        let files = FileOps.allFiles(under: root, kind: section.fileKind)
        corpus = files.map { HomeItem(source: .file($0), name: $0.lastPathComponent, date: FileOps.modified($0), opened: false) }
        var candidates: [HomeItem] = (inFolder ? [] : items.filter { !$0.isFolder }) + corpus
        var seen = Set<String>()
        candidates = candidates.filter { seen.insert(url(of: $0)?.standardizedFileURL.path ?? $0.id).inserted }
        var found: [(HomeItem, String)] = []
        for item in candidates {
            guard !Task.isCancelled, let url = url(of: item) else { return }
            if url.pathExtension.lowercased() == "zip" { continue }
            let text = await TextIndex.shared.text(of: url)
            if let snippet = Self.snippet(text, q) { found.append((item, snippet)) }
        }
        textHits = found.map { (item: $0.0, snippet: $0.1) }
    }

    /// About 90 characters around the first match, with ellipses.
    static func snippet(_ text: String, _ query: String) -> String? {
        guard let range = text.range(of: query, options: [.caseInsensitive, .diacriticInsensitive]) else { return nil }
        let start = text.index(range.lowerBound, offsetBy: -40, limitedBy: text.startIndex) ?? text.startIndex
        let end = text.index(range.upperBound, offsetBy: 60, limitedBy: text.endIndex) ?? text.endIndex
        let body = text[start..<end].replacingOccurrences(of: "\n", with: " ").trimmingCharacters(in: .whitespaces)
        return (start > text.startIndex ? "…" : "") + body + (end < text.endIndex ? "…" : "")
    }

    private func url(of item: HomeItem) -> URL? {
        switch item.source {
        case let .recent(entry): return model.recents.resolve(entry)
        case let .file(url), let .folder(url): return url
        }
    }

    // MARK: Actions

    private func tap(_ item: HomeItem) {
        if suppressTap { suppressTap = false; return }
        if selecting {
            if selection.contains(item.id) { selection.remove(item.id) } else { selection.insert(item.id) }
            return
        }
        switch item.source {
        case let .recent(entry): Task { await model.open(recent: entry) }
        // A ZIP is not opened by the apps: the system share sheet offers Files (which expands it) and other apps.
        case let .file(url) where url.pathExtension.lowercased() == "zip": sharing = [url]
        case let .file(url): Task { await model.open(url: url) }
        case let .folder(url): query = ""; scope = .folder(url)
        }
    }

    private func perform(_ action: HomeItemSheet.Action, on item: HomeItem) {
        switch action {
        case .share: if let url = url(of: item) { sharing = [url] }
        case .pin:
            if let entry = item.entry { model.recents.setPinned(entry.id, !entry.pinned) }
            else if let entry = model.recents.entries.first(where: { $0.path == url(of: item)?.path }) { model.recents.setPinned(entry.id, !entry.pinned) }
            refresh += 1
        case .duplicate: duplicate([item])
        case .rename: newName = item.stem; renaming = item
        case .move: copying = false; moving = [item]
        case .copy: copying = true; moving = [item]
        case .forget: if let entry = item.entry { model.recents.remove(entry.id) }
        case .delete: deleting = [item]
        }
    }

    private func run(_ work: () throws -> Void) {
        do { try work() } catch { model.notify(error.localizedDescription, error: true) }
        refresh += 1
    }

    private func rename(_ item: HomeItem, to name: String) {
        guard let url = url(of: item) else { return }
        run {
            let target = try FileOps.rename(url, to: name)
            model.recents.moved(from: url, to: target)
        }
    }

    private func duplicate(_ items: [HomeItem]) {
        run { for item in items { if let url = url(of: item) { try FileOps.duplicate(url) } } }
        selecting = false
    }

    private func transfer(_ items: [HomeItem], into folder: URL, copy: Bool) {
        run {
            for item in items {
                guard let url = url(of: item) else { continue }
                if copy { try FileOps.duplicate(url, into: folder) } else {
                    let target = try FileOps.move(url, into: folder)
                    model.recents.moved(from: url, to: target)
                }
            }
        }
        selecting = false
    }

    private func delete(_ items: [HomeItem]) {
        run {
            for item in items {
                guard let url = url(of: item) else { continue }
                // An open file is closed first (its editor is not on screen while the home is).
                if let open = model.files.first(where: { $0.url?.standardizedFileURL == url.standardizedFileURL }) { model.close(open) }
                try FileOps.delete(url)
                model.recents.deleted(url)
            }
        }
        selecting = false
    }

    /// "Compress": a ZIP of the chosen files and folders next to them (in this folder, or the app's folder).
    private func compress(_ items: [HomeItem]) {
        let urls = items.compactMap { url(of: $0) }
        run { _ = try FileOps.zip(urls, into: folderURL) }
        selecting = false
    }

    private func makeFolder() {
        run { try FileOps.newFolder(in: folderURL, name: newName) }
    }
}

/// The navigation bar of the home: hidden on the main screen (the search pill is the header), the folder's app bar,
/// or the tinted selection bar.
private struct HomeBars: ViewModifier {
    @Environment(AppModel.self) private var model
    let section: AppSection
    @Binding var scope: HomeScope
    @Binding var selecting: Bool
    @Binding var selection: Set<String>
    let inFolder: Bool
    @Binding var searchingFolder: Bool
    let count: Int
    let folderTitle: String
    let selectAll: () -> Void
    let newFolder: () -> Void
    let startSelecting: () -> Void
    let singleSection: Bool

    func body(content: Content) -> some View {
        if selecting {
            content.kitSelectionBar(count: count, close: { selecting = false; selection = [] }, selectAll: selectAll) {
                KitMore(identifier: "selection-more", tint: Theme.onText) {
                    Button { selecting = false; selection = [] } label: { Label(tr("done"), suite: "check") }
                        .accessibilityIdentifier("selection-done")
                }
            }
        } else if inFolder && !searchingFolder {
            content.kitAppBar(folderTitle, nav: .back, navIdentifier: "folder-up", trailingCount: 2, onNav: goUp) {
                IconButton(symbol: "search", label: tr("browser_search"), identifier: "folder-search") { searchingFolder = true }
                KitMore(identifier: "folder-more") {
                    Button(action: newFolder) { Label(tr("mob_new_folder"), suite: "folder") }.accessibilityIdentifier("new-folder")
                    Button(action: startSelecting) { Label(tr("mob_select"), suite: "checkCircle") }.accessibilityIdentifier("home-select")
                }
            }
        } else {
            content
                .toolbar(singleSection || inFolder ? .hidden : .visible, for: .navigationBar)
                .navigationTitle(singleSection ? "" : section.title)
                .navigationBarTitleDisplayMode(.inline)
        }
    }

    private func goUp() {
        guard case let .folder(url) = scope else { return }
        if model.places.isRoot(url) || model.places.root(of: url) == nil { scope = .recent } else { scope = .folder(url.deletingLastPathComponent()) }
    }
}

/// A card of the template strip: the template's first page drawn by the engine, or a blank page with a plus.
private struct TemplateCard: View {
    let title: String
    let section: AppSection
    let template: FileTemplate?
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 8) {
                ZStack {
                    if let template {
                        ThumbnailView(section: section, url: { nil }, id: "template-\(template.id)",
                                      templateKey: "template-\(template.id)-\(siteLanguage())-v1",
                                      templateBytes: { try template.build() }, templateExt: template.ext)
                    } else {
                        Theme.page.overlay { KitIcon(name: "plus", side: 34).foregroundStyle(Theme.accent) }
                    }
                }
                .frame(width: 84, height: 108)
                .background(Theme.page)
                .clipped()
                .overlay(Rectangle().stroke(Theme.line, lineWidth: 1))
                Text(title).font(.system(size: 12)).foregroundStyle(Theme.text).lineLimit(1).frame(width: 84)
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
    }
}

/// A file or folder as a grid card (thumbnail with its type badge and pin, name, place and date, ⋮) or a list row 68.
private struct FileCard: View {
    let item: HomeItem
    let section: AppSection
    let grid: Bool
    let selecting: Bool
    let selected: Bool
    let subtitle: String
    let url: () -> URL?
    var highlight = ""
    let more: () -> Void

    var body: some View {
        if grid {
            VStack(spacing: 0) {
                preview.frame(height: 132)
                    .overlay(alignment: .topLeading) { badge.padding(8) }
                    .overlay(alignment: .topTrailing) { pin.padding(8) }
                HStack(spacing: 0) {
                    texts.padding(.leading, 10)
                    Spacer(minLength: 0)
                    moreButton(width: 32)
                }
                .padding(.vertical, 2)
            }
            .background(Theme.card)
            .clipShape(RoundedRectangle(cornerRadius: Theme.cardCorner, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: Theme.cardCorner, style: .continuous)
                .stroke(selected ? Theme.accent : Theme.line, lineWidth: selected ? 2 : 1))
            .contentShape(Rectangle())
        } else {
            HStack(spacing: 14) {
                if selecting { check }
                if item.isFolder { KitFolderIcon() } else { KitFileType(ext: item.ext) }
                texts
                Spacer(minLength: 0)
                moreButton(width: 44)
            }
            .padding(.leading, 16).padding(.trailing, selecting ? 16 : 4)
            .frame(minHeight: 68)
            .background(selected ? Theme.selection : .clear)
            .contentShape(Rectangle())
        }
    }

    @ViewBuilder
    private var preview: some View {
        if item.isFolder {
            ZStack { Theme.thumbBackground; KitIcon(name: "folder", side: 44).foregroundStyle(Theme.accentText) }
        } else {
            ThumbnailView(section: section, url: url, id: item.id + "\(item.date?.timeIntervalSince1970 ?? 0)")
        }
    }

    @ViewBuilder
    private var badge: some View {
        if selecting { check } else if !item.isFolder { KitFileType(ext: item.ext, side: 26) }
    }

    @ViewBuilder
    private var pin: some View {
        if item.pinned && !selecting {
            KitIcon(name: "pin", side: 15).foregroundStyle(Theme.accentText)
                .frame(width: 26, height: 26).background(Theme.card, in: Circle())
                .shadow(color: .black.opacity(0.2), radius: 1, y: 1)
                .accessibilityLabel(tr("browser_pinned"))
        }
    }

    private var check: some View {
        ZStack {
            Circle().fill(selected ? Theme.accent : Theme.card)
            Circle().stroke(selected ? .clear : Theme.line2, lineWidth: 2)
            if selected { KitIcon(name: "check", side: 16).foregroundStyle(.white) }
        }
        .frame(width: 24, height: 24)
    }

    private var texts: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(PhoneHome.marked(grid ? item.stem : item.name, highlight))
                .font(.system(size: grid ? 13 : 15, weight: grid ? .medium : .regular)).foregroundStyle(Theme.text).lineLimit(1)
            if !subtitle.isEmpty {
                Text(subtitle).font(.system(size: grid ? 12 : 13)).foregroundStyle(Theme.sub).lineLimit(1)
            }
        }
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder
    private func moreButton(width: CGFloat) -> some View {
        if !selecting {
            Button(action: more) {
                KitIcon(name: "dots", side: 20).foregroundStyle(Theme.sub).frame(width: width, height: Theme.touch).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(tr("mob_more"))
            .accessibilityIdentifier("item-more-\(item.name)")
        }
    }
}

/// The object sheet of a file or folder (FilesActions): its picture and facts, quick actions (share, pin, copy,
/// rename), then rows (move, copy to, info, remove from recents) and Delete in red last.
private struct HomeItemSheet: View {
    enum Action { case share, pin, duplicate, rename, move, copy, forget, delete }
    let item: HomeItem
    let section: AppSection
    let url: URL?
    let close: () -> Void
    let act: (Action) -> Void
    @State private var info = false
    @State private var provenance: ImageProvenance?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                HStack(spacing: 14) {
                    if item.isFolder { KitFolderIcon(side: 44) } else {
                        ThumbnailView(section: section, url: { url }, id: "sheet-" + item.id).frame(width: 44, height: 58)
                            .overlay(Rectangle().stroke(Theme.line, lineWidth: 1))
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        Text(item.name).font(.system(size: 16, weight: .semibold)).lineLimit(2)
                        Text(facts).font(.system(size: 13)).foregroundStyle(Theme.sub).lineLimit(1)
                    }
                    Spacer(minLength: 0)
                    IconButton(symbol: "close", label: tr("close"), identifier: "item-close", size: Theme.touch, action: close)
                }
                HStack(spacing: 0) {
                    if !item.isFolder { quick("share", tr("share"), "item-share") { act(.share) } }
                    if !item.isFolder { quick("star", item.pinned ? tr("browser_unpin") : tr("browser_pin"), "pin-toggle") { act(.pin) } }
                    if !item.isFolder { quick("copy", tr("mob_duplicate"), "item-duplicate") { act(.duplicate) } }
                    quick("rename", tr("mob_rename"), "item-rename") { act(.rename) }
                }
                // A picture's provenance (AI generated, by whom), read from its metadata.
                if let provenance, let text = ProvenanceText.badge(provenance) {
                    HStack(spacing: 12) {
                        Image(systemName: ProvenanceText.symbol(provenance))
                            .foregroundStyle(provenance.signature == .invalid ? Theme.danger : Theme.onText)
                            .frame(width: 36, height: 36)
                            .background(ProvenanceText.isAI(provenance) ? Theme.on : Theme.surface, in: Circle())
                        VStack(alignment: .leading, spacing: 1) {
                            Text(text).font(.system(size: 15))
                            if let signature = ProvenanceText.signature(provenance) {
                                Text(signature).font(.system(size: 12)).foregroundStyle(Theme.sub)
                            }
                        }
                        Spacer(minLength: 0)
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("item-provenance")
                }
                VStack(spacing: 0) {
                    KitSheetRow(symbol: "folder", title: tr("mob_move"), identifier: "item-move") { act(.move) }
                    if !item.isFolder {
                        KitSheetRow(symbol: "duplicate", title: tr("mob_copy_to"), identifier: "item-copy") { act(.copy) }
                    }
                    KitSheetRow(symbol: "info", title: tr("mob_info"), identifier: "item-info") { withAnimation { info.toggle() } }
                    if info { infoRows }
                    if item.entry != nil {
                        KitSheetRow(symbol: "close", title: tr("browser_remove_recent"), identifier: "item-forget") { act(.forget) }
                    }
                    KitSheetRow(symbol: "trash", title: tr("mob_delete"), danger: true, identifier: "item-delete") { act(.delete) }
                }
            }
            .padding(.horizontal, 16).padding(.top, 22).padding(.bottom, 16)
        }
        .foregroundStyle(Theme.text)
        .task {
            guard section == .images, !item.isFolder, let url else { return }
            let bytes = await Task.detached { try? FileStore.read(url) }.value
            if let bytes { provenance = await ProvenanceText.read(bytes) }
        }
    }

    private var facts: String {
        var parts: [String] = []
        if !item.isFolder { parts.append(HomeType.of(item.ext).title) }
        if let url, !item.isFolder { parts.append(ByteCountFormatter.string(fromByteCount: Int64(FileOps.size(url)), countStyle: .file)) }
        if let date = item.date { parts.append(HomeDates.format(date)) }
        return parts.joined(separator: " · ")
    }

    private var infoRows: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let url {
                fact(tr("mob_location"), url.deletingLastPathComponent().path.replacingOccurrences(of: FileStore.documents.path, with: FileLocation.device.title))
                if let modified = FileOps.modified(url) { fact(tr("mob_sort_modified"), modified.formatted(date: .abbreviated, time: .shortened)) }
                if !item.isFolder { fact(tr("mob_sort_size"), ByteCountFormatter.string(fromByteCount: Int64(FileOps.size(url)), countStyle: .file)) }
            }
        }
        .padding(.leading, 38).padding(.bottom, 8)
        .accessibilityIdentifier("item-info-rows")
    }

    private func fact(_ title: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(title).font(.system(size: 12)).foregroundStyle(Theme.sub)
            Text(value).font(.system(size: 14)).textSelection(.enabled)
        }
    }

    private func quick(_ symbol: String, _ title: String, _ id: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(spacing: 6) {
                KitIcon(name: symbol).frame(width: 52, height: 52).background(Theme.surface, in: Circle())
                Text(title).font(.system(size: 12)).lineLimit(1)
            }
            .frame(maxWidth: .infinity)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(id)
    }
}

/// The system share sheet ("Open in…", AirDrop, Mail).
struct ActivitySheet: UIViewControllerRepresentable {
    let items: [Any]
    func makeUIViewController(context: Context) -> UIActivityViewController { UIActivityViewController(activityItems: items, applicationActivities: nil) }
    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}

enum HomeDates {
    /// "14:20", "yesterday", "5 Dec", "5 Dec 2025" in the user's language.
    static func format(_ date: Date) -> String {
        let calendar = Calendar.current
        if calendar.isDateInToday(date) { return date.formatted(date: .omitted, time: .shortened) }
        if calendar.isDateInYesterday(date) {
            let relative = DateFormatter()
            relative.doesRelativeDateFormatting = true
            relative.dateStyle = .medium
            relative.timeStyle = .none
            return relative.string(from: date).lowercased()
        }
        let formatter = DateFormatter()
        formatter.setLocalizedDateFormatFromTemplate(calendar.isDate(date, equalTo: Date(), toGranularity: .year) ? "dMMM" : "dMMMyyyy")
        return formatter.string(from: date)
    }
}

/// The drawer (FilesDrawer): the app, Recent, Pinned, On iPhone; other places through the system's Files browser
/// (Downloads, iCloud Drive, other apps' storage); Settings; the device's storage.
private struct HomeDrawer: View {
    @Environment(AppModel.self) private var model
    let section: AppSection
    @Binding var scope: HomeScope
    @Binding var open: Bool
    @Binding var settings: Bool
    let addFolder: () -> Void
    /// TabHome: a permanent sidebar (no scrim, not modal) instead of the phone's sliding drawer.
    var docked = false

    private var current: URL? { if case let .folder(url) = scope { return model.places.root(of: url) } else { return nil } }

    var body: some View {
        ZStack(alignment: .leading) {
            if !docked {
                Color.black.opacity(0.32).ignoresSafeArea().onTapGesture { close() }
                    .accessibilityLabel(tr("close"))
                    .accessibilityAddTraits(.isButton)
            }
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 12) {
                    ProductIcon(section, size: 36)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(model.productName).font(.system(size: 17, weight: .bold))
                        Text(section.caption(edition: model.productName).replacingOccurrences(of: model.productName + " · ", with: ""))
                            .font(.system(size: 13)).foregroundStyle(Theme.sub)
                    }
                }
                .padding(.horizontal, 12).padding(.top, 4).padding(.bottom, 16)
                row(tr("browser_recent"), "history", count: "", on: scope == .recent, id: "drawer-recent") { scope = .recent }
                let pinned = model.recents.entries(of: section).filter(\.pinned).count
                row(tr("mob_pinned"), "star", count: pinned > 0 ? "\(pinned)" : "", on: scope == .pinned, id: "drawer-pinned") { scope = .pinned }
                row(FileLocation.device.title, "phone", count: "", on: current == FileStore.documents, id: "drawer-device") {
                    scope = .folder(FileStore.documents)
                }
                // Folders granted through the system picker, then "Add folder".
                ForEach(Array(model.places.folders.enumerated()), id: \.offset) { i, folder in
                    row(folder.lastPathComponent, "folder", count: "", on: current?.standardizedFileURL == folder.standardizedFileURL, id: "drawer-folder-\(i)") {
                        scope = .folder(folder)
                    }
                    .contextMenu {
                        Button(role: .destructive) {
                            if current?.standardizedFileURL == folder.standardizedFileURL { scope = .recent }
                            model.places.remove(folder)
                        } label: { Label(tr("mob_folder_forget"), suite: "close") }
                    }
                }
                row(tr("mob_add_folder"), "plus", count: "", on: false, id: "drawer-add-folder") { addFolder() }
                Rectangle().fill(Theme.line).frame(height: 1).padding(.horizontal, 12).padding(.vertical, 10)
                Text(tr("mob_storage")).font(.system(size: 13)).foregroundStyle(Theme.sub).padding(.horizontal, 16).padding(.bottom, 6)
                row(tr("mob_other_places"), "open", count: "", on: false, id: "drawer-browse") { model.importing = section }
                Rectangle().fill(Theme.line).frame(height: 1).padding(.horizontal, 12).padding(.vertical, 10)
                row(tr("mob_settings"), "settings", count: "", on: false, id: "drawer-settings") { settings = true }
                Spacer()
                storage
            }
            .padding(.horizontal, 12).padding(.vertical, 18)
            .frame(width: docked ? 280 : 318, alignment: .leading)
            .frame(maxHeight: .infinity, alignment: .top)
            .background(docked ? Theme.surface : Theme.sheet,
                        in: UnevenRoundedRectangle(bottomTrailingRadius: docked ? 0 : 20, topTrailingRadius: docked ? 0 : 20, style: .continuous))
            .ignoresSafeArea(edges: .bottom)
        }
        .accessibilityAddTraits(docked ? [] : .isModal)
    }

    @ViewBuilder
    private var storage: some View {
        if let values = try? FileStore.documents.resourceValues(forKeys: [.volumeTotalCapacityKey, .volumeAvailableCapacityForImportantUsageKey]),
           let total = values.volumeTotalCapacity, let free = values.volumeAvailableCapacityForImportantUsage, total > 0 {
            let used = max(Int64(total) - free, 0)
            VStack(alignment: .leading, spacing: 8) {
                Text(tr("mob_device_usage", ByteCountFormatter.string(fromByteCount: used, countStyle: .file),
                        ByteCountFormatter.string(fromByteCount: Int64(total), countStyle: .file)))
                    .font(.system(size: 13)).foregroundStyle(Theme.sub)
                GeometryReader { proxy in
                    ZStack(alignment: .leading) {
                        Capsule().fill(Theme.surface2)
                        Capsule().fill(Theme.accent).frame(width: proxy.size.width * CGFloat(used) / CGFloat(total))
                    }
                }
                .frame(height: 6)
            }
            .padding(.horizontal, 16).padding(.bottom, 24)
        }
    }

    private func row(_ title: String, _ symbol: String, count: String, on: Bool, id: String, action: @escaping () -> Void) -> some View {
        Button { action(); if !docked { close() } } label: {
            HStack(spacing: 14) {
                KitIcon(name: symbol)
                Text(title).font(.system(size: 15, weight: on ? .semibold : .regular))
                Spacer()
                Text(count).font(.system(size: 13)).foregroundStyle(Theme.sub)
            }
            .padding(.horizontal, 16)
            .frame(height: 52)
            .foregroundStyle(on ? Theme.onText : Theme.text)
            .background(on ? Theme.on : .clear, in: Capsule())
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
        .accessibilityIdentifier(id)
    }

    private func close() { withAnimation(.snappy) { open = false } }
}

/// Settings (FilesSettings): appearance, documents, Markdown and text, files, about.
private struct HomeSettings: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let section: AppSection
    @AppStorage("appearance") private var appearance = "system"
    @AppStorage("doc-open-read") private var openForReading = true
    @AppStorage("view-markup") private var markupView = ""
    @AppStorage("doc.text.wrap") private var wrap = true
    @AppStorage("files-show-hidden") private var hidden = false
    @State private var thumbnails = Thumbnails.diskSize()

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    group(tr("mob_appearance")) {
                        KitOption(title: tr("mob_theme")) {
                            Menu {
                                Picker(tr("mob_theme"), selection: $appearance) {
                                    Text(tr("mob_theme_system")).tag("system")
                                    Text(tr("mob_theme_light")).tag("light")
                                    Text(tr("mob_theme_dark")).tag("dark")
                                }
                            } label: { value(themeTitle) }
                            .accessibilityIdentifier("settings-theme")
                        }
                    }
                    group(tr("section_documents")) {
                        KitSwitch(title: tr("mob_open_read"), subtitle: tr("mob_open_read_sub"), isOn: $openForReading, identifier: "settings-open-read")
                    }
                    group(tr("mob_markdown_text")) {
                        KitOption(title: tr("mob_open_markdown")) {
                            Menu {
                                Picker(tr("mob_open_markdown"), selection: $markupView) {
                                    Text(tr("mob_preview")).tag(DocumentViewMode.continuous.rawValue)
                                    Text(tr("view_text")).tag(DocumentViewMode.text.rawValue)
                                }
                            } label: { value(markupView == DocumentViewMode.text.rawValue ? tr("view_text") : tr("mob_preview")) }
                            .accessibilityIdentifier("settings-markdown")
                        }
                        KitSwitch(title: tr("mob_wrap_lines"), isOn: $wrap, identifier: "settings-wrap")
                    }
                    group(tr("mob_files")) {
                        KitSwitch(title: tr("mob_show_hidden"), isOn: $hidden, identifier: "settings-hidden")
                        KitOption(title: tr("mob_thumbnails"), subtitle: tr("mob_thumbnails_size", ByteCountFormatter.string(fromByteCount: Int64(thumbnails), countStyle: .file))) {
                            Chip(title: tr("mob_clear"), identifier: "settings-clear-thumbnails") {
                                Task { await Thumbnails.shared.clear(); thumbnails = Thumbnails.diskSize() }
                            }
                        }
                    }
                    group(tr("about_off42").replacingOccurrences(of: "OFF42", with: model.productName)) {
                        Text(tr("developer_credit")).font(.system(size: 15)).padding(.vertical, 6)
                        Text(tr("privacy_note").replacingOccurrences(of: "OFF42", with: model.productName)).font(.system(size: 13)).foregroundStyle(Theme.sub)
                        Link("s.f.zorin@gmail.com", destination: URL(string: "mailto:s.f.zorin@gmail.com")!).font(.system(size: 15)).padding(.vertical, 8)
                    }
                }
                .padding(.bottom, 24)
            }
            .background(Theme.background)
            .kitAppBar(tr("mob_settings"), nav: .back, navIdentifier: "settings-close", trailingCount: 0, onNav: { dismiss() }) { EmptyView() }
        }
    }

    private var themeTitle: String {
        switch appearance {
        case "light": return tr("mob_theme_light")
        case "dark": return tr("mob_theme_dark")
        default: return tr("mob_theme_system")
        }
    }

    private func value(_ text: String) -> some View {
        Text(text).font(.system(size: 14)).foregroundStyle(Theme.accentText).frame(minHeight: Theme.touch)
    }

    private func group<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            SectionHeader(title: title) { EmptyView() }
            content()
        }
        .padding(.horizontal, 16)
    }
}

/// Move to / Copy to: the folders of this device's app folder.
struct FolderPicker: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    let choose: (URL) -> Void
    @State private var folders: [URL] = []

    var body: some View {
        KitSheet(title: title, closeIdentifier: "target-cancel", close: { dismiss() }) {
            VStack(spacing: 0) {
                ForEach(folders, id: \.self) { folder in
                    let depth = folder.pathComponents.count - FileStore.documents.pathComponents.count
                    Button { choose(folder) } label: {
                        HStack(spacing: 14) {
                            KitFolderIcon(side: 32)
                            Text(depth == 0 ? FileLocation.device.title : folder.lastPathComponent).font(.system(size: 15))
                            Spacer()
                        }
                        .padding(.leading, CGFloat(max(depth, 0)) * 20)
                        .frame(minHeight: 52)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("target-\(folder.lastPathComponent)")
                }
            }
        }
        .kitSheet()
        .task { folders = FileOps.folderTree() }
    }
}
