import Observation
import SwiftUI
import UniformTypeIdentifiers

/// Bytes waiting for the user to pick a destination in the system save dialog.
struct PendingExport: Identifiable {
    let id = UUID()
    let name: String
    let bytes: Data
    let source: OpenedFile?
    var ext: String { (name as NSString).pathExtension.lowercased() }
}

/// A document conversion that would drop package parts, waiting for the user's consent.
struct ConversionQuestion: Identifiable {
    let id = UUID()
    let fileID: Int
    let format: String
    let message: String
}

struct Notice: Identifiable, Equatable {
    let id = UUID()
    let text: String
    let isError: Bool
}

/// The app's state: open files, navigation, pending saves and messages. Engine work runs off the main thread;
/// everything here is changed on the main actor. Open files live only in memory for the session.
@MainActor
@Observable
final class AppModel {
    let labelSheet = LabelSheetDraft()
    let productName: String
    let sections: [AppSection]
    var section: AppSection?
    var files: [OpenedFile] = []
    var selectedFile: [AppSection: Int] = [:]
    var selectedTool: [AppSection: Tool] = [:]
    var columnVisibility: NavigationSplitViewVisibility = .all
    var compactColumn: NavigationSplitViewColumn = .sidebar
    var busy = 0
    var notice: Notice?
    var question: ConversionQuestion?
    var pendingExport: PendingExport?
    private var exportInFlight: PendingExport?
    private var savedBytes: [Int: Data] = [:]
    var closing: OpenedFile?
    var editIndex = 0
    var editAddress = "A1"
    var importing: AppSection?

    var editingID: Int?
    var previous: [Int: OpenedFile] = [:]
    var following: [Int: OpenedFile] = [:]

    func beginEdit(_ file: OpenedFile, index: Int = 0, address: String = "A1") {
        editIndex = index
        editAddress = address
        editingID = file.id
    }

    func requestClose(_ file: OpenedFile) {
        let file = syncText(file)
        if savedBytes[file.id] != file.bytes { closing = file } else { close(file) }
    }

    /// Takes the current bytes of an edited text or markup file into the open file (before saving or closing).
    @discardableResult
    func syncText(_ file: OpenedFile) -> OpenedFile {
        guard let i = files.firstIndex(where: { $0.id == file.id }) else { return file }
        let current = files[i]
        do {
            guard let bytes = try current.content?.editedBytes(), bytes != current.bytes else { return current }
            files[i] = current.with(bytes: bytes)
            return files[i]
        } catch {
            notify(error.engineMessage, error: true)
            return current
        }
    }

    func create(_ section: AppSection) async {
        guard let kind = section.fileKind, let creation = section.creation else { return }
        do {
            let bytes = try await Engine.run { try officeBlank(kind: kind) }
            if let file = await openBytes(name: tr(creation.name) + "." + creation.ext, type: nil, bytes: bytes) {
                beginEdit(file)
            }
        } catch { notify(error.engineMessage, error: true) }
    }

    func addScan(_ bytes: Data) async {
        if let file = await openBytes(name: tr("scan_name") + ".pdf", type: .pdf, bytes: bytes) {
            savedBytes[file.id] = nil
        }
    }

    func replace(_ source: OpenedFile, with bytes: Data, asPNG: Bool = false) async throws {
        let edited = try await Engine.run {
            OpenedFile.load(id: source.id, name: asPNG ? source.stem + ".png" : source.name, ext: asPNG ? "png" : source.ext, kind: source.kind,
                            bytes: bytes, folder: source.folder)
        }
        if let error = edited.error { throw NSError(domain: "OFF42", code: 1, userInfo: [NSLocalizedDescriptionKey: error]) }
        guard let i = files.firstIndex(where: { $0.id == source.id && $0.bytes == source.bytes }) else {
            throw CancellationError()
        }
        previous[source.id] = source
        following[source.id] = nil
        files[i] = edited
    }

    func history(_ file: OpenedFile, undo: Bool) {
        guard let i = files.firstIndex(where: { $0.id == file.id }),
              let saved = undo ? previous[file.id] : following[file.id] else { return }
        if undo { following[file.id] = files[i]; previous[file.id] = nil }
        else { previous[file.id] = files[i]; following[file.id] = nil }
        files[i] = saved
    }

    private var nextID = 1

    /// UI tests write saved files here instead of showing the system save dialog (OFF42_UITEST_EXPORT_DIR).
    let testExportDirectory: URL?

    init(environment: [String: String] = ProcessInfo.processInfo.environment, bundle: Bundle = .main) {
        productName = bundle.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String ?? "OFF42"
        let names = bundle.object(forInfoDictionaryKey: "OFF42Sections") as? [String]
        sections = names?.compactMap(AppSection.init(rawValue:)) ?? AppSection.allCases
        testExportDirectory = environment["OFF42_UITEST_EXPORT_DIR"].map { URL(fileURLWithPath: $0, isDirectory: true) }
        if names != nil {
            section = sections.first
            compactColumn = sections.count == 1 ? .sidebar : .content
        }
    }

    func files(of section: AppSection) -> [OpenedFile] {
        files.filter { AppSection.of($0.kind) == section }
    }

    func file(in section: AppSection) -> OpenedFile? {
        guard let id = selectedFile[section] else { return nil }
        return files.first { $0.id == id }
    }

    func close(_ file: OpenedFile) {
        savedBytes[file.id] = nil
        previous[file.id] = nil
        following[file.id] = nil
        if editingID == file.id { editingID = nil }
        files.removeAll { $0.id == file.id }
        let section = AppSection.of(file.kind)
        if selectedFile[section] == file.id { selectedFile[section] = nil }
    }

    func notify(_ text: String, error: Bool = false) {
        notice = Notice(text: text, isError: error)
    }

    func show(_ section: AppSection, tool: Tool? = nil) {
        guard sections.contains(section) else { return }
        self.section = section
        if let tool { selectedTool[section] = tool }
        compactColumn = tool != nil ? .detail : (sections.count == 1 ? .sidebar : .content)
    }

    // MARK: - Opening

    /// Opens a file from the document picker, "Open in"/share (onOpenURL) or a UI test.
    func open(url: URL) async {
        busy += 1
        defer { busy -= 1 }
        do {
            let (name, type, bytes) = try await Engine.run { () -> (String, UTType?, Data) in
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                let values = try? url.resourceValues(forKeys: [.contentTypeKey, .localizedNameKey])
                let data = try Data(contentsOf: url)
                return (url.lastPathComponent.isEmpty ? (values?.localizedName ?? "file") : url.lastPathComponent,
                        values?.contentType, data)
            }
            let inbox = removeInboxCopy(url)
            await openBytes(name: name, type: type, bytes: bytes, folder: inbox ? nil : url.deletingLastPathComponent())
        } catch {
            notify(tr("file_unreadable") + " " + error.localizedDescription, error: true)
        }
    }

    /// "Open in" from another app copies the file into Documents/Inbox; the bytes are kept in memory only.
    @discardableResult
    private func removeInboxCopy(_ url: URL) -> Bool {
        let inbox = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first?
            .appendingPathComponent("Inbox", isDirectory: true).standardizedFileURL.path
        if let inbox, url.standardizedFileURL.path.hasPrefix(inbox + "/") {
            try? FileManager.default.removeItem(at: url)
            return true
        }
        return false
    }

    @discardableResult
    func openBytes(name: String, type: UTType?, bytes: Data, folder: URL? = nil) async -> OpenedFile? {
        let ext = Files.engineExtension(name: name, type: type)
        guard let kind = fileKind(name: ext), sections.contains(AppSection.of(kind)) else {
            notify(tr("file_unsupported", ext), error: true)
            return nil
        }
        busy += 1
        defer { busy -= 1 }
        let id = nextID
        nextID += 1
        guard let file = try? await Engine.run({ OpenedFile.load(id: id, name: name, ext: ext, kind: kind, bytes: bytes, folder: folder) }) else {
            return nil
        }
        savedBytes[id] = bytes
        files.append(file)
        let section = AppSection.of(kind)
        selectedFile[section] = id
        self.section = section
        compactColumn = .detail
        return file
    }

    // MARK: - Saving

    /// Converts an opened file and asks for a destination.
    func saveAs(_ file: OpenedFile, to format: String, dropPackageParts: Bool = false) async {
        busy += 1
        defer { busy -= 1 }
        // Markdown, HTML and text files save their edited source; other formats convert it through the rich path.
        let file = syncText(file)
        let from = file.isTextEditor && !TextFiles.richFormats.contains(file.ext) ? "txt" : file.ext
        do {
            let bytes = try await Engine.run { () -> Data in
                if file.ext == format { return file.bytes }
                switch file.kind {
                case .document:
                    return try documentConvert(bytes: file.bytes, from: from, to: format, dropPackageParts: dropPackageParts)
                case .spreadsheet: return try spreadsheetConvert(bytes: file.bytes, from: file.ext, to: format)
                case .presentation: return try presentationConvert(bytes: file.bytes, from: file.ext, to: format)
                case .image: return file.ext == format ? file.bytes : try imageOutput(bytes: file.bytes, action: "info", format: format)
                case .pdf: return file.bytes
                }
            }
            output(name: "\(file.stem).\(format)", bytes: bytes, source: format == file.ext ? file : nil)
        } catch let Off42Error.PackagePartsWouldBeLost(message) {
            question = ConversionQuestion(fileID: file.id, format: format, message: message)
        } catch {
            notify(error.engineMessage, error: true)
        }
    }

    func answer(_ question: ConversionQuestion, convert: Bool) async {
        self.question = nil
        guard convert, let file = files.first(where: { $0.id == question.fileID }) else { return }
        await saveAs(file, to: question.format, dropPackageParts: true)
    }

    func saveSheetValues(_ file: OpenedFile, sheet: Int, sheetName: String) async {
        busy += 1
        defer { busy -= 1 }
        do {
            let bytes = try await Engine.run { try spreadsheetValuesCsv(bytes: file.bytes, from: file.ext, sheet: UInt32(sheet)) }
            output(name: "\(file.stem) - \(sheetName).csv", bytes: bytes)
        } catch {
            notify(error.engineMessage, error: true)
        }
    }

    /// Asks for a destination for bytes (the system save dialog through fileExporter).
    func output(name: String, bytes: Data, source: OpenedFile? = nil) {
        let name = Files.safeName(name)
        if let directory = testExportDirectory {
            do {
                try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
                try bytes.write(to: directory.appendingPathComponent(name), options: .atomic)
                if let source { savedBytes[source.id] = source.bytes }
                notify(tr("saved", name))
            } catch {
                notify(tr("file_unwritable") + " " + error.localizedDescription, error: true)
            }
            return
        }
        let item = PendingExport(name: name, bytes: bytes, source: source)
        exportInFlight = item
        pendingExport = item
    }

    func exportFinished(_ result: Result<URL, Error>, name: String) {
        defer { exportInFlight = nil }
        switch result {
        case let .success(url):
            if let source = exportInFlight?.source, files.contains(where: { $0.id == source.id }) { savedBytes[source.id] = source.bytes }
            notify(tr("saved", url.lastPathComponent))
        case let .failure(error):
            if (error as NSError).code != NSUserCancelledError { notify(error.localizedDescription, error: true) }
        }
    }
}
