import AppKit

/// Hands a spreadsheet range over to LBL42, which makes labels and label sheets for the whole suite: XLS42's
/// Create Labels… sends the selected range (column names, displayed values, source row numbers) and LBL42 opens it as
/// a new untitled label with one label per row. The range travels as a `.lbl42` file in a hand-off folder; LBL42
/// removes the file once it has read it.
public enum LabelHandoff {
    public static let bundleIdentifier = "com.sfzorin.lbl42"
    static let folderName = "LBL42 Handoff"

    public enum Failure: LocalizedError {
        case empty, notInstalled, write(String)
        public var errorDescription: String? {
            switch self {
            case .empty: return L("Select the cells to put on labels.")
            case .notInstalled: return L("LBL42 is not installed. Install LBL42 to make labels and label sheets.")
            case .write(let message): return message
            }
        }
    }

    /// The hand-off folder (shared app-group container in the App Store build, the user's temporary folder otherwise).
    public static var folder: URL {
        #if APP_STORE
        return AppStoreEdition.sharedSupportDirectory.appendingPathComponent(folderName, isDirectory: true)
        #endif
        return FileManager.default.temporaryDirectory.appendingPathComponent(folderName, isDirectory: true)
    }

    public static func isHandoff(_ url: URL) -> Bool {
        url.deletingLastPathComponent().lastPathComponent == folderName && url.pathExtension == "lbl42"
    }

    /// A table: one label per row. `rowNumbers` are the source rows shown in problems ("row 14 of Sheet1").
    public static func send(headers: [String], rows: [[String]], rowNumbers: [Int] = [], source: String) throws {
        let rows = rows.filter { $0.contains { !$0.trimmingCharacters(in: .whitespaces).isEmpty } }
        guard !headers.isEmpty, !rows.isEmpty else { throw Failure.empty }
        let document: [String: Any] = [
            "version": 1,
            "label": ["width": 70, "height": 37],
            "elements": [Any](),
            "data": ["headers": headers, "rows": rows, "rowNumbers": rowNumbers.count == rows.count ? rowNumbers : [], "source": source],
            "batch": ["mode": "list"],
        ]
        try open(document)
    }

    static func open(_ document: [String: Any]) throws {
        guard let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleIdentifier) else { throw Failure.notInstalled }
        let url: URL
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            url = folder.appendingPathComponent("\(UUID().uuidString).lbl42")
            try JSONSerialization.data(withJSONObject: document, options: [.sortedKeys]).write(to: url, options: .atomic)
        } catch {
            throw Failure.write(error.localizedDescription)
        }
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        NSWorkspace.shared.open([url], withApplicationAt: app, configuration: configuration)
    }
}
