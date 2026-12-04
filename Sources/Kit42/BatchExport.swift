import AppKit
import Darwin

/// Generated filenames chosen through a folder picker have no system overwrite confirmation.
/// Stage all bytes first, then publish each new file with an exclusive rename.
public enum BatchExport {
    private static func occupied(_ url: URL) -> Bool {
        var info = stat()
        return lstat(url.path, &info) == 0
    }

    private static func existsError(_ url: URL) -> NSError {
        NSError(domain: NSCocoaErrorDomain, code: NSFileWriteFileExistsError, userInfo: [NSURLErrorKey: url,
            NSLocalizedDescriptionKey: L("A file already exists at %@.", url.path)])
    }

    private struct DestinationNames {
        private var caseSensitive: [URL: Bool] = [:]
        private var names = Set<String>()

        mutating func insert(_ url: URL) -> Bool {
            let directory = url.deletingLastPathComponent().standardizedFileURL.resolvingSymlinksInPath()
            let sensitive = caseSensitive[directory] ?? (try? directory.resourceValues(forKeys: [.volumeSupportsCaseSensitiveNamesKey]).volumeSupportsCaseSensitiveNames) ?? false
            caseSensitive[directory] = sensitive
            let path = directory.appendingPathComponent(url.lastPathComponent).path.precomposedStringWithCanonicalMapping
            return names.insert(sensitive ? path : path.folding(options: .caseInsensitive, locale: Locale(identifier: "en_US_POSIX"))).inserted
        }
    }

    /// Avoid both names on disk and names already chosen for this batch.
    public static func available(_ requested: [URL], suffix: (Int) -> String = { " " + String($0) }) -> [URL] {
        var chosen = DestinationNames()
        return requested.map { original in
            var url = original, number = 2
            while occupied(url) || !chosen.insert(url) {
                let name = original.deletingPathExtension().lastPathComponent + suffix(number)
                let ext = original.pathExtension
                url = original.deletingLastPathComponent().appendingPathComponent(name + (ext.isEmpty ? "" : "." + ext))
                number += 1
            }
            return url
        }
    }

    public static func chooseDestinations(_ requested: [URL]) -> [URL]? {
        let free = available(requested)
        let changed = zip(requested, free).filter { $0 != $1 }
        guard !changed.isEmpty else { return requested }
        let alert = NSAlert()
        alert.messageText = L("Save the copies under new names?")
        let lines = changed.map { $0.lastPathComponent + " → " + $1.lastPathComponent }.joined(separator: "\n")
        if changed.count <= 8 {
            alert.informativeText = lines
        } else {
            let scroll = NSTextView.scrollableTextView()
            let names = scroll.documentView as! NSTextView
            names.string = lines
            names.isEditable = false
            names.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
            scroll.frame.size = NSSize(width: 420, height: 140)
            alert.accessoryView = scroll
        }
        alert.addButton(withTitle: L("Save"))
        alert.addButton(withTitle: L("Cancel"))
        return alert.runModal() == .alertFirstButtonReturn ? free : nil
    }

    private struct Identity: Equatable {
        var inode: ino_t
        var device: dev_t
        var size: off_t
        var seconds: Int
        var nanoseconds: Int
        var regular: Bool

        init?(_ url: URL) throws {
            var info = stat()
            if lstat(url.path, &info) != 0 {
                let code = errno
                if code == ENOENT { return nil }
                throw NSError(domain: NSPOSIXErrorDomain, code: Int(code), userInfo: [NSURLErrorKey: url])
            }
            inode = info.st_ino
            device = info.st_dev
            size = info.st_size
            seconds = info.st_mtimespec.tv_sec
            nanoseconds = info.st_mtimespec.tv_nsec
            regular = (info.st_mode & S_IFMT) == S_IFREG
        }
    }

    /// Only explicitly named files may be replaced. An atomic exchange retains the original in
    /// the staging directory until every member, including optional text output, is published.
    public static func write(_ urls: [URL], replacing: Set<URL> = [], encode: (Int) throws -> Data) throws {
        guard !urls.isEmpty else { throw CocoaError(.fileWriteInvalidFileName) }
        let fm = FileManager.default, approved = Set(replacing.map(\.standardizedFileURL))
        var names = DestinationNames(), directories: [URL: URL] = [:], retained = Set<URL>()
        var originals: [Identity?] = [], stages: [URL] = []
        defer { for stage in directories.values where !retained.contains(stage) { try? fm.removeItem(at: stage) } }
        for (index, url) in urls.enumerated() {
            let key = url.standardizedFileURL
            guard names.insert(key) else { throw existsError(url) }
            let original = try Identity(url)
            if let original, !approved.contains(key) || !original.regular { throw existsError(url) }
            originals.append(original)
            let folder = url.deletingLastPathComponent().standardizedFileURL
            if directories[folder] == nil {
                try fm.createDirectory(at: folder, withIntermediateDirectories: true)
                let stage = folder.appendingPathComponent(".off42-export-" + UUID().uuidString, isDirectory: true)
                try fm.createDirectory(at: stage, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
                directories[folder] = stage
            }
            stages.append(directories[folder]!.appendingPathComponent(String(index)))
        }
        for index in urls.indices {
            try autoreleasepool { try encode(index).write(to: stages[index]) }
        }
        var published: [(Int, Identity)] = []
        do {
            for index in urls.indices {
                let from = stages[index], to = urls[index]
                guard let new = try Identity(from) else { throw CocoaError(.fileWriteUnknown) }
                guard try Identity(to) == originals[index] else { throw existsError(to) }
                let mode = originals[index] == nil ? RENAME_EXCL : RENAME_SWAP
                guard renamex_np(from.path, to.path, UInt32(mode)) == 0 else {
                    let code = errno
                    if code == EEXIST { throw existsError(to) }
                    throw NSError(domain: NSPOSIXErrorDomain, code: Int(code), userInfo: [NSURLErrorKey: to])
                }
                published.append((index, new))
                // Another process can replace the destination between stat and exchange.
                // Restore exactly the displaced file instead of deleting it in staging.
                if let original = originals[index], try Identity(from) != original { throw existsError(to) }
            }
        } catch {
            var remaining: [String] = []
            for (index, new) in published.reversed() {
                let url = urls[index], stage = stages[index]
                let current = try? Identity(url)
                if originals[index] != nil {
                    if current != new || renamex_np(stage.path, url.path, UInt32(RENAME_SWAP)) != 0 {
                        retained.insert(stage.deletingLastPathComponent())
                        remaining.append(stage.path)
                    }
                } else if current == new && unlink(url.path) != 0 {
                    remaining.append(url.path)
                }
            }
            if !remaining.isEmpty {
                throw NSError(domain: NSCocoaErrorDomain, code: NSFileWriteUnknownError, userInfo: [
                    NSLocalizedDescriptionKey: error.localizedDescription + "\n" + remaining.joined(separator: "\n"), NSUnderlyingErrorKey: error])
            }
            throw error
        }
    }
}
