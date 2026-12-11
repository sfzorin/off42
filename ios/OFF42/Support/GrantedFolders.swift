import Foundation

/// Folders outside the app that the user granted through the system folder picker ("On this device" › Add folder),
/// and the folder Save As writes to last. Kept as security-scoped bookmarks; each granted folder stays accessible
/// while the app runs. UI tests keep them in memory.
@MainActor
@Observable
final class GrantedFolders {
    private(set) var folders: [URL] = []
    /// The folder the Save As sheet shows and writes to: the last one used, the app's Documents at first.
    private(set) var saveFolder: URL
    private let defaults: UserDefaults?
    private static let listKey = "granted-folders"
    private static let saveKey = "save-folder"

    init(persistent: Bool, defaultSaveFolder: URL) {
        defaults = persistent ? .standard : nil
        saveFolder = defaultSaveFolder
        let stored = defaults?.array(forKey: Self.listKey) as? [Data] ?? []
        folders = stored.compactMap(Self.resolve)
        if let data = defaults?.data(forKey: Self.saveKey), let url = Self.resolve(data) { saveFolder = url }
    }

    /// Adds a folder the picker returned (its access is kept for the app's lifetime).
    func add(_ url: URL) {
        _ = url.startAccessingSecurityScopedResource()
        guard !folders.contains(where: { $0.standardizedFileURL == url.standardizedFileURL }) else { return }
        folders.append(url)
        store()
    }

    /// Forgets a granted folder; its files stay where they are.
    func remove(_ url: URL) {
        folders.removeAll { $0.standardizedFileURL == url.standardizedFileURL }
        url.stopAccessingSecurityScopedResource()
        store()
    }

    func useForSaving(_ url: URL) {
        _ = url.startAccessingSecurityScopedResource()
        saveFolder = url
        if let data = try? url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil) {
            defaults?.set(data, forKey: Self.saveKey)
        }
    }

    /// The granted folder (or the app's Documents) that contains a URL: where "up" stops.
    func root(of url: URL) -> URL? {
        let path = url.standardizedFileURL.path
        return ([FileStore.documents] + folders).first { root in
            let rootPath = root.standardizedFileURL.path
            return path == rootPath || path.hasPrefix(rootPath + "/")
        }
    }

    func isRoot(_ url: URL) -> Bool {
        ([FileStore.documents] + folders).contains { $0.standardizedFileURL == url.standardizedFileURL }
    }

    /// The name a folder is shown under: "On iPhone" for the app's Documents.
    static func title(_ url: URL) -> String {
        url.standardizedFileURL == FileStore.documents.standardizedFileURL ? FileLocation.device.title : url.lastPathComponent
    }

    private func store() {
        let data = folders.compactMap { try? $0.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil) }
        defaults?.set(data, forKey: Self.listKey)
    }

    private static func resolve(_ data: Data) -> URL? {
        var stale = false
        guard let url = try? URL(resolvingBookmarkData: data, options: [], relativeTo: nil, bookmarkDataIsStale: &stale) else { return nil }
        _ = url.startAccessingSecurityScopedResource()
        return url
    }
}
