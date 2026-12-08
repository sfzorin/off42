import CoreText
import Foundation

/// Fonts for the engine's PDF output on iOS. The engine finds system fonts by scanning font folders, which iOS apps
/// cannot list, so the fonts a document needs are taken from Core Text and registered with the engine: for each
/// script it reports missing (Arabic, Hebrew, Chinese/Japanese, Korean, Thai, emoji, ...) the face iOS itself uses for
/// that script, and the document's own font families when iOS has them. A face is registered by its file (the URL
/// Core Text gives; the engine maps it and reads only what it prints, so Apple Color Emoji's bitmaps cost what a
/// document uses) or, when the file cannot be read, table by table from Core Text (`CoreTextTables`). The engine
/// draws colour emoji fonts itself (sbix bitmaps, including the `emjc` images of Apple Color Emoji on current iOS, and
/// COLR layers) and keeps their text.
enum DeviceFonts {
    private static let lock = NSLock()
    private static var tried = Set<String>()

    /// Characters whose system font serves a script id of the engine (`document_font_needs`).
    static let samples: [String: [String]] = [
        "cjk": ["漢", "あ"], "hangul": ["한"], "arabic": ["ب"], "hebrew": ["א"], "thai": ["ก"], "lao": ["ກ"], "khmer": ["ក"],
        "myanmar": ["က"], "devanagari": ["क"], "bengali": ["ক"], "gurmukhi": ["ਕ"], "gujarati": ["ક"], "oriya": ["କ"],
        "tamil": ["க"], "telugu": ["క"], "kannada": ["ಕ"], "malayalam": ["ക"], "sinhala": ["ක"], "tibetan": ["ཀ"],
        "georgian": ["ა"], "armenian": ["Ա"], "ethiopic": ["አ"], "symbols": ["★"], "emoji": ["😀"],
    ]

    private struct Needs: Decodable {
        struct Family: Decodable { let name: String; let bold: Bool; let italic: Bool; let available: Bool }
        struct Script: Decodable { let id: String; let available: Bool }
        let families: [Family]
        let scripts: [Script]
    }

    /// The engine's emoji ranges (its "emoji" script).
    static func isEmoji(_ scalar: UInt32) -> Bool {
        (0x1F000...0x1F0FF).contains(scalar) || (0x1F200...0x1F2FF).contains(scalar) || (0x1F300...0x1FAFF).contains(scalar)
    }

    /// Registers what a document needs and the engine lacks: its scripts (emoji included) and font families. `text`
    /// is the document's text as the app holds it: its emoji are served even when the engine's report misses them.
    static func prepare(bytes: Data, from: String, text: String) {
        if text.unicodeScalars.contains(where: { isEmoji($0.value) }) { registerScript("emoji") }
        guard let json = try? documentFontNeeds(bytes: bytes, from: from),
              let needs = try? JSONDecoder().decode(Needs.self, from: Data(json.utf8)) else { return }
        for script in needs.scripts where !script.available {
            registerScript(script.id)
        }
        for family in needs.families where !family.available {
            register(key: "family:\(family.name.lowercased()):\(family.bold):\(family.italic)") {
                familyFont(family.name, bold: family.bold, italic: family.italic)
            }
        }
    }

    private static func registerScript(_ id: String) {
        for sample in samples[id] ?? [] { register(key: "script:\(sample)") { fallbackFont(for: sample) } }
    }

    /// Registers a face once per process (also when it could not be found, so that it is not looked up again).
    private static func register(key: String, font: () -> CTFont?) {
        lock.lock()
        let first = tried.insert(key).inserted
        lock.unlock()
        guard first, let face = font() else { return }
        _ = register(face)
    }

    /// Registers a face with the engine by its file, else by its tables; returns the family names the engine added.
    @discardableResult
    static func register(_ face: CTFont) -> [String] {
        if let url = CTFontCopyAttribute(face, kCTFontURLAttribute) as? URL, url.isFileURL,
           let families = try? registerFontFile(path: url.path), !families.isEmpty {
            return families
        }
        return (try? registerFontTables(source: CoreTextTables(face))) ?? []
    }

    /// The face Core Text falls back to for a character.
    static func fallbackFont(for sample: String) -> CTFont? {
        let base = CTFontCreateWithName("Helvetica" as CFString, 12, nil)
        let font = CTFontCreateForString(base, sample as CFString, CFRange(location: 0, length: (sample as NSString).length))
        let family = CTFontCopyFamilyName(font) as String
        // The last resort face draws boxes, not the script.
        return family.hasPrefix(".LastResort") || family == "LastResort" ? nil : font
    }

    /// A family's face with the style when iOS has that family.
    static func familyFont(_ name: String, bold: Bool, italic: Bool) -> CTFont? {
        var traits: [CFString: Any] = [:]
        var symbolic: CTFontSymbolicTraits = []
        if bold { symbolic.insert(.traitBold) }
        if italic { symbolic.insert(.traitItalic) }
        if !symbolic.isEmpty { traits[kCTFontSymbolicTrait] = symbolic.rawValue }
        let attributes: [CFString: Any] = [kCTFontFamilyNameAttribute: name, kCTFontTraitsAttribute: traits]
        let font = CTFontCreateWithFontDescriptor(CTFontDescriptorCreateWithAttributes(attributes as CFDictionary), 12, nil)
        let found = CTFontCopyFamilyName(font) as String
        return found.caseInsensitiveCompare(name) == .orderedSame ? font : nil
    }

    static func fourCC(_ s: String) -> UInt32 { s.utf8.reduce(0) { $0 << 8 | UInt32($1) } }
}

/// A Core Text face's tables for the engine (`register_font_tables`), for faces whose files cannot be read. The
/// engine reads every table but `sbix` once; `sbix` bitmaps are read a glyph at a time, so that table's data is kept
/// (Core Text's copy) and sliced rather than copied for each glyph.
final class CoreTextTables: FontTableSource, @unchecked Sendable {
    private let font: CTFont
    private let lock = NSLock()
    private var kept: [String: Data] = [:]

    init(_ font: CTFont) { self.font = font }

    private func copy(_ tag: String) -> Data? {
        guard tag.utf8.count == 4 else { return nil }
        return CTFontCopyTable(font, DeviceFonts.fourCC(tag), []) as Data?
    }

    func table(tag: String) -> Data? { copy(tag) }

    func tableRange(tag: String, offset: UInt64, length: UInt64) -> Data? {
        lock.lock()
        defer { lock.unlock() }
        if kept[tag] == nil { kept[tag] = copy(tag) }
        guard let data = kept[tag], offset <= UInt64(data.count) else { return nil }
        let start = data.startIndex + Int(offset)
        let end = data.startIndex + Int(min(UInt64(data.count), offset &+ length))
        return data.subdata(in: start..<end)
    }
}
