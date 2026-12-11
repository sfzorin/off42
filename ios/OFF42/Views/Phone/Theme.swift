import SwiftUI
import UIKit

/// The seven apps of the suite. The accent family is the only per-app difference in the mobile kit.
enum KitApp: String, CaseIterable {
    case doc, xls, ppt, pdf, img, scn, lbl

    /// The app of a store edition or of a section of the combined app.
    static func of(product: String, section: AppSection? = nil) -> KitApp {
        switch product {
        case "XLS42": return .xls
        case "PPT42": return .ppt
        case "PDF42": return .pdf
        case "IMG42": return .img
        case "SCN42": return .scn
        case "LBL42": return .lbl
        case "DOC42": return .doc
        default:
            switch section {
            case .spreadsheets?: return .xls
            case .presentations?: return .ppt
            case .pdf?: return .pdf
            case .images?: return .img
            case .labels?: return .lbl
            default: return .doc
            }
        }
    }
}

/// Design tokens of the mobile kit (BRIEF-mobile-v3, canvas gen_core.py LIGHT/DARK and APPS). Every phone screen
/// takes its colours and sizes from here; the app accent family comes from `Theme.app`.
@MainActor
enum Theme {
    /// The app whose accent the screens use (set from the product, or the section in the combined app).
    static var app: KitApp = .doc

    // Neutral palette (light, dark).
    static let background = dynamic(0xFFFFFF, 0x131418)
    static let surface = dynamic(0xEEF1F6, 0x22252C)
    static let surface2 = dynamic(0xE4E8EF, 0x2A2D35)
    static let card = dynamic(0xFFFFFF, 0x1B1D22)
    static let line = dynamic(0xDFE3EA, 0x343842)
    static let line2 = dynamic(0xC4C8D0, 0x4A4E58)
    static let text = dynamic(0x1B1C1F, 0xE9EAEE)
    static let sub = dynamic(0x5C6170, 0xA7ACB8)
    static let dim = dynamic(0xA3A7B0, 0x6C717D)
    static let desk = dynamic(0xF2F2F5, 0x1A1A1C)
    static let bar = dynamic(0xF6F7FA, 0x1B1D22)
    static let sheet = dynamic(0xFFFFFF, 0x1E2026)
    static let handle = dynamic(0xC9CCD3, 0x4A4E58)
    static let danger = dynamic(0xC5221F, 0xF28B82)
    static let code = dynamic(0xF3F4F6, 0x22252C)
    static let toast = dynamic(0x2C2E34, 0xE9EAEE)
    static let toastText = dynamic(0xFFFFFF, 0x131418)
    static let thumbBackground = dynamic(0xEEF1F6, 0x2A2D35)
    static let mdKeyword = dynamic(0x8430CE, 0xC58AF9)
    static let mdString = dynamic(0x188038, 0x81C995)
    static let mdComment = dynamic(0x6B7280, 0x9AA0A6)
    static let mdHeading = dynamic(0x2160CF, 0x8FB4FF)
    static var secondaryText: Color { sub }

    // Accent family of the current app.
    static var accent: Color { palette.accent }
    static var accentText: Color { palette.accentText }
    /// Accent container (chips, active tools, selection bar).
    static var on: Color { palette.on }
    static var onText: Color { palette.onText }
    static var fab: Color { palette.fab }
    static var onFab: Color { palette.onFab }
    static var selection: Color { palette.sel }

    /// Pages and slides stay white in both themes.
    static let page = Color.white
    static let pageText = Color(rgb: 0x1D1D1F)

    // Sizes (pt).
    static let appBar: CGFloat = 64
    static let iconButton: CGFloat = 48
    static let touch: CGFloat = 44
    static let homeSearch: CGFloat = 52
    static let searchField: CGFloat = 48
    static let toolStrip: CGFloat = 52
    static let actionBar: CGFloat = 80
    static let pill: CGFloat = 52
    static let chip: CGFloat = 36
    static let fabHeight: CGFloat = 56
    static let corner: CGFloat = 12
    static let cardCorner: CGFloat = 12
    static let sheetCorner: CGFloat = 24
    static let gridSpacing: CGFloat = 12
    static let fabSize: CGFloat = 56

    struct Palette {
        let accent, accentText, on, onText, fab, onFab, sel: Color
    }

    static var palette: Palette { palettes[app] ?? palettes[.doc]! }

    private static let palettes: [KitApp: Palette] = [
        .doc: family((0x2B6CDF, 0x3B6FD8), (0x2160CF, 0x8FB4FF), (0xD6E3FB, 0x2C4373), (0x173B80, 0xDCE7FF), (0xD6E3FB, 0x3B6FD8), (0x173B80, 0xFFFFFF), (0xCFE0FB, 0x2C4373)),
        .xls: family((0x0E8A4A, 0x2FA866), (0x0B7A40, 0x6FD69A), (0xD4F0DE, 0x1D4430), (0x0A4D28, 0xC9F2D9), (0xD4F0DE, 0x2FA866), (0x0A4D28, 0xFFFFFF), (0xD4F0DE, 0x1D4430)),
        .ppt: family((0xE5671A, 0xE5671A), (0xB84D0E, 0xFFAD73), (0xFDE3CF, 0x4A2A14), (0x7A3208, 0xFFDCC4), (0xFDE3CF, 0xE5671A), (0x7A3208, 0xFFFFFF), (0xFDE3CF, 0x4A2A14)),
        .pdf: family((0xD81E35, 0xE04A5C), (0xB3192C, 0xFF9AA6), (0xFBD9DD, 0x4D1D24), (0x7D0F1D, 0xFFD6DB), (0xFBD9DD, 0xE04A5C), (0x7D0F1D, 0xFFFFFF), (0xFBD9DD, 0x4D1D24)),
        .img: family((0x6A2BD9, 0x8B5CF6), (0x5A22BD, 0xC4A8FF), (0xE6DCFB, 0x33245A), (0x3B1590, 0xE6DCFF), (0xE6DCFB, 0x8B5CF6), (0x3B1590, 0xFFFFFF), (0xE6DCFB, 0x33245A)),
        .scn: family((0x0B8FA6, 0x22B3C9), (0x087A8E, 0x7FDCEA), (0xD0F0F5, 0x14404A), (0x05505D, 0xC8F3F9), (0xD0F0F5, 0x22B3C9), (0x05505D, 0xFFFFFF), (0xD0F0F5, 0x14404A)),
        .lbl: family((0xF2603A, 0xF2603A), (0xC8451F, 0xFFAB91), (0xFDE0D6, 0x4D2418), (0x7D2810, 0xFFDCCF), (0xFDE0D6, 0xF2603A), (0x7D2810, 0xFFFFFF), (0xFDE0D6, 0x4D2418)),
    ]

    private typealias Pair = (UInt32, UInt32)

    private static func family(_ a: Pair, _ at: Pair, _ o: Pair, _ ot: Pair, _ f: Pair, _ of: Pair, _ s: Pair) -> Palette {
        Palette(accent: dynamic(a.0, a.1), accentText: dynamic(at.0, at.1), on: dynamic(o.0, o.1), onText: dynamic(ot.0, ot.1),
                fab: dynamic(f.0, f.1), onFab: dynamic(of.0, of.1), sel: dynamic(s.0, s.1))
    }

    nonisolated static func dynamic(_ light: UInt32, _ dark: UInt32) -> Color {
        Color(UIColor { $0.userInterfaceStyle == .dark ? UIColor(rgb: dark) : UIColor(rgb: light) })
    }

    nonisolated static func dynamic(light: UInt32, dark: UInt32) -> Color { dynamic(light, dark) }

    /// File type badge colours and letters (canvas TYPES).
    nonisolated static func fileType(_ ext: String) -> (color: Color, text: String) {
        switch ext.lowercased() {
        case "docx", "doc", "odt", "rtf", "dotx", "ott": return (Color(rgb: 0x2B6CDF), "W")
        case "epub": return (Color(rgb: 0x2B6CDF), "EPUB")
        case "md", "markdown": return (Color(rgb: 0x3A3D44), "MD")
        case "txt", "text", "log": return (Color(rgb: 0x6B7280), "TXT")
        case "html", "htm": return (Color(rgb: 0x6B7280), "HTML")
        case "xlsx", "xls", "ods", "xltx", "ots": return (Color(rgb: 0x0E8A4A), "X")
        case "csv", "tsv": return (Color(rgb: 0x0E8A4A), "CSV")
        case "pptx", "ppt", "odp", "potx", "otp": return (Color(rgb: 0xE5671A), "P")
        case "pdf": return (Color(rgb: 0xD81E35), "PDF")
        case "jpg", "jpeg", "png", "heic", "heif", "gif", "tiff", "tif", "webp", "bmp":
            return (Color(rgb: 0x6A2BD9), ext.uppercased() == "JPEG" ? "JPG" : String(ext.uppercased().prefix(4)))
        case "zip": return (Color(rgb: 0x7A7F8A), "ZIP")
        case "lbl", "label": return (Color(rgb: 0xF2603A), "L")
        default: return (Color(rgb: 0x6B7280), "{ }")
        }
    }
}

extension UIColor {
    convenience init(rgb: UInt32) {
        self.init(red: CGFloat((rgb >> 16) & 0xFF) / 255, green: CGFloat((rgb >> 8) & 0xFF) / 255, blue: CGFloat(rgb & 0xFF) / 255, alpha: 1)
    }

    /// "#RRGGBB".
    convenience init?(hex: String) {
        let digits = hex.trimmingCharacters(in: CharacterSet(charactersIn: "#"))
        guard digits.count == 6, let value = UInt32(digits, radix: 16) else { return nil }
        self.init(rgb: value)
    }

    var hex: String {
        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        getRed(&r, green: &g, blue: &b, alpha: &a)
        return String(format: "#%02X%02X%02X", Int(round(r * 255)), Int(round(g * 255)), Int(round(b * 255)))
    }
}
