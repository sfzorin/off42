import Foundation
import Shared
import COff42Label

/// The Rust label core: every check, preview and output goes through `off42_label_call` (label42::api).
enum LabelCore {
    struct Failure: LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    private final class Sink { var data = Data() }

    /// Raw call: request JSON in, response JSON out.
    static func call(_ name: String, _ request: Data) throws -> Data {
        let sink = Sink()
        let nameBytes = Array(name.utf8)
        let ok = withExtendedLifetime(sink) {
            request.withUnsafeBytes { raw in
                nameBytes.withUnsafeBufferPointer { n in
                    off42_label_call(n.baseAddress, n.count, raw.bindMemory(to: UInt8.self).baseAddress, raw.count,
                                     Unmanaged.passUnretained(sink).toOpaque()) { context, bytes, count in
                        guard let context else { return }
                        let sink = Unmanaged<Sink>.fromOpaque(context).takeUnretainedValue()
                        sink.data = bytes.map { Data(bytes: $0, count: count) } ?? Data()
                    }
                }
            }
        }
        guard ok else { throw Failure(message: String(decoding: sink.data, as: UTF8.self)) }
        return sink.data
    }

    static func call(_ name: String, _ request: [String: Any] = [:]) throws -> Any {
        let data = try JSONSerialization.data(withJSONObject: request)
        return try JSONSerialization.jsonObject(with: try call(name, data), options: [.fragmentsAllowed])
    }

    /// A request carrying the document plus extra fields.
    static func call(_ name: String, document: LabelModel, _ extra: [String: Any] = [:]) throws -> Any {
        var request = extra
        request["document"] = try JSONSerialization.jsonObject(with: try LabelModel.encoder.encode(document))
        return try call(name, request)
    }

    static func decode<T: Decodable>(_ type: T.Type, _ name: String, document: LabelModel? = nil, _ extra: [String: Any] = [:]) throws -> T {
        var request = extra
        if let document { request["document"] = try JSONSerialization.jsonObject(with: try LabelModel.encoder.encode(document)) }
        let data = try call(name, try JSONSerialization.data(withJSONObject: request))
        return try JSONDecoder().decode(T.self, from: data)
    }

    static func bytes(_ name: String, document: LabelModel, _ extra: [String: Any] = [:]) throws -> Data {
        guard let text = try call(name, document: document, extra) as? String, let data = Data(base64Encoded: text) else {
            throw Failure(message: L("The label core returned no data."))
        }
        return data
    }

    // MARK: - Typed requests

    static func check(_ doc: LabelModel) throws -> Report { try decode(Report.self, "check", document: doc) }
    static func preview(_ doc: LabelModel, page: Int) throws -> SheetPreview { try decode(SheetPreview.self, "sheetPreview", document: doc, ["index": page]) }
    static func templates(lang: String) throws -> [TemplateInfo] { try decode([TemplateInfo].self, "templates", ["lang": lang]) }
    static func template(_ id: String, lang: String, diameter: Double? = nil) throws -> LabelModel {
        var r: [String: Any] = ["id": id, "lang": lang]
        if let diameter { r["diameter"] = diameter }
        return try decode(LabelModel.self, "template", r)
    }
    static func stocks(_ query: String) throws -> [StockInfo] { try decode([StockInfo].self, "stocks", ["query": query]) }
    static func analogs(of id: String) throws -> [StockName] {
        struct R: Decodable { let analogs: [StockName] }
        return try decode(R.self, "stock", ["id": id]).analogs
    }
    static func printers() throws -> [PrinterInfo] { try decode([PrinterInfo].self, "printers") }
    static func symbols(lang: String) throws -> [SymbolInfo] { try decode([SymbolInfo].self, "symbols", ["lang": lang]) }
    static func importTable(name: String, data: Data) throws -> DataTable {
        try decode(DataTable.self, "import", ["name": name, "data": data.base64EncodedString(), "header": true])
    }
    static func importText(_ text: String) throws -> DataTable { try decode(DataTable.self, "import", ["text": text, "header": true]) }
    static func validate(_ doc: LabelModel) throws { _ = try call("validate", document: doc) }

    struct Variant: Decodable { let id: String; let arrangement: String; let level: Int; let `class`: String; let document: LabelModel }
    /// Layouts of a template that fit a catalogue sheet and pass every check, best first (empty: it does not fit).
    /// Every template laid out for one roll label (`gallery`): the variants that fit, empty when it does not.
    struct GalleryEntry: Decodable { let template: TemplateInfo; let variants: [Variant] }
    static func gallery(lang: String, width: Double, height: Double, printer: String) throws -> [GalleryEntry] {
        struct R: Decodable { let templates: [GalleryEntry] }
        return try decode(R.self, "gallery", ["lang": lang, "width": width, "height": height, "shape": "rectangle", "printer": printer]).templates
    }

    static func variants(_ id: String, lang: String, stock: String) throws -> [Variant] {
        struct R: Decodable { let variants: [Variant] }
        return try decode(R.self, "variants", ["id": id, "lang": lang, "stock": stock]).variants
    }

    // MARK: Graphics

    static func palettes() throws -> [PaletteInfo] { try decode([PaletteInfo].self, "palettes") }
    static func fonts() throws -> [FontInfo] { try decode([FontInfo].self, "fonts") }
    static func iconCategories(lang: String) throws -> [IconCategory] { try decode([IconCategory].self, "iconCategories", ["lang": lang]) }
    static func icons(query: String, category: String, lang: String) throws -> [IconInfo] {
        try decode([IconInfo].self, "icons", ["query": query, "category": category, "lang": lang])
    }
    static func iconSVG(_ id: String, color: String = "#000000") throws -> String {
        guard let svg = try call("iconSvg", ["id": id, "color": color]) as? String else { throw Failure(message: L("Unknown icon.")) }
        return svg
    }
    /// The design recoloured (and with the palette's fonts when `fonts`).
    static func applyPalette(_ id: String, to doc: LabelModel, fonts: Bool) throws -> LabelModel {
        try decode(LabelModel.self, "applyPalette", document: doc, ["palette": id, "fonts": fonts])
    }
    struct Arranged: Decodable { let changed: Bool; let document: LabelModel }
    /// "arrange" (with `order`: front, forward, backward, back), "group" or "ungroup" on the elements and their groups.
    static func arrange(_ request: String, _ ids: [String], in doc: LabelModel, order: String? = nil) throws -> Arranged {
        var extra: [String: Any] = ["ids": ids]
        if let order { extra["order"] = order }
        return try decode(Arranged.self, request, document: doc, extra)
    }
    /// The ids together with every element grouped with them, in drawing order.
    static func withGroups(_ ids: [String], in doc: LabelModel) throws -> [String] {
        try decode([String].self, "withGroups", document: doc, ["ids": ids])
    }
}

struct PaletteInfo: Decodable, Equatable {
    let id: String
    let en: String
    let ru: String
    /// Background, text, then accents.
    let colors: [String]
    let fonts: [String]
    var name: String { LabelFile.coreLanguage == "ru" ? ru : en }
}

struct FontInfo: Decodable, Equatable {
    let id: String
    let name: String
    let category: String
    let bold: Bool
    let loaded: Bool
}

struct IconCategory: Decodable, Equatable {
    let id: String
    let name: String
}

struct IconInfo: Decodable, Equatable {
    let id: String
    let name: String
    let categories: [String]
}

// MARK: - Responses

struct Problem: Decodable, Equatable {
    let label: Int
    let tableRow: Int?
    let sourceRow: Int?
    let element: String
    let kind: String
    let message: String
    let labels: Int
}

struct Report: Decodable, Equatable {
    let labels: Int
    let firstLabelByRow: [Int?]?
    let pages: Int
    let perPage: Int
    let skipped: Int
    let free: Int
    let problems: [Problem]
    let moreProblems: Int
    let stock: StockInfo
}

struct StockInfo: Decodable, Equatable {
    let id: String
    let name: String
    let width: Double
    let height: Double
    let columns: Int
    let rows: Int
    let shape: String?
    var perSheet: Int { columns * rows }
}

struct StockName: Decodable, Equatable {
    let id: String
    let name: String
}

struct SheetPreview: Decodable {
    let svg: String
    let pages: Int
    let slots: [Int?]
    let rows: [Int?]
    let problems: [Int]
    let places: [[Double]]
}

struct TemplateInfo: Decodable, Equatable {
    let id: String
    let shelf: String
    let title: String
    let description: String
    let stock: String
    let width: Double
    let height: Double
    let perSheet: Int
    let shape: String
}

struct PrinterInfo: Decodable, Equatable {
    let id: String
    let name: String
    let dpi: Int
    let maxWidthMm: Double
    let defaultGapMm: Double
    var language: String? = nil
    var minWidthMm: Double? = nil
}

struct SymbolInfo: Decodable, Equatable {
    let id: String
    let name: String
    let category: String
}
