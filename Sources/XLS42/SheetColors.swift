import AppKit

/// Colours of the sheet chrome and of cells without explicit colours. The sheet itself is white in both
/// appearances, as it prints (approved 2026-12-08): cells, gridlines, charts and buttons on the grid keep the
/// file's colours exactly; only the chrome around it (column/row headers, outline gutters) follows dark mode.
/// `readable(_:on:minimum:)` stays for chrome text that must stand out on a dark header.
struct SheetPalette: Equatable {
    let dark: Bool

    static let light = SheetPalette(dark: false)
    static let darkMode = SheetPalette(dark: true)

    static func current(_ appearance: NSAppearance?) -> SheetPalette {
        appearance?.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? .darkMode : .light
    }

    /// For a view: printing always light.
    static func `for`(_ view: NSView, print: Bool = false) -> SheetPalette { print ? .light : current(view.effectiveAppearance) }

    private static func rgb(_ v: CGFloat) -> NSColor { NSColor(srgbRed: v, green: v, blue: v, alpha: 1) }

    var background: NSColor { .white }
    var text: NSColor { .black }
    var grid: NSColor { Self.rgb(0.886) }
    var headerFill: NSColor { dark ? Self.rgb(0.17) : Self.rgb(0.965) }
    var headerLine: NSColor { dark ? Self.rgb(0.30) : Self.rgb(0.82) }
    var headerText: NSColor { dark ? Self.rgb(0.68) : Self.rgb(0.35) }
    var frozenLine: NSColor { dark ? Self.rgb(0.50) : Self.rgb(0.55) }
    var gutterFill: NSColor { dark ? Self.rgb(0.15) : Self.rgb(0.955) }
    var gutterLine: NSColor { dark ? Self.rgb(0.55) : Self.rgb(0.45) }
    var buttonFill: NSColor { .white }
    var buttonStroke: NSColor { Self.rgb(0.6) }
    var buttonGlyph: NSColor { Self.rgb(0.25) }
    var cornerGlyph: NSColor { dark ? Self.rgb(0.40) : Self.rgb(0.75) }
    var hintFill: NSColor { NSColor(srgbRed: 1, green: 0.99, blue: 0.88, alpha: 1) }
    var chartFill: NSColor { .white }
    var chartFrame: NSColor { Self.rgb(0.82) }
    var chartLabel: NSColor { Self.rgb(0.35) }
    var chartTitle: NSColor { Self.rgb(0.2) }
    var chartGrid: NSColor { Self.rgb(0.9) }
    var chartAxis: NSColor { Self.rgb(0.6) }

    // MARK: - Cell colours

    /// WCAG relative luminance (0 black … 1 white).
    static func luminance(_ c: NSColor) -> CGFloat {
        guard let s = c.usingColorSpace(.sRGB) else { return 0.5 }
        func lin(_ v: CGFloat) -> CGFloat { v <= 0.03928 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4) }
        return 0.2126 * lin(s.redComponent) + 0.7152 * lin(s.greenComponent) + 0.0722 * lin(s.blueComponent)
    }

    static func contrast(_ a: NSColor, _ b: NSColor) -> CGFloat {
        let la = luminance(a), lb = luminance(b)
        return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)
    }

    /// Background under a cell: its fill, else the sheet background.
    func cellBackground(_ fill: NSColor?) -> NSColor { fill ?? background }

    /// Text colour of a cell: an explicit colour (style or number format) or the default; on a fill the
    /// default is black or white by the fill's lightness; in dark mode, unreadable colours on the
    /// sheet background are lightened.
    func textColor(_ explicit: NSColor?, fill: NSColor?) -> NSColor {
        if fill != nil { return explicit ?? .black }
        return explicit ?? text
    }

    /// Border colour on the sheet: the file's colour (the sheet is white in both appearances).
    func borderColor(_ c: NSColor) -> NSColor { c }

    /// `c` lightened just enough to reach the contrast ratio against `bg` (greys become the default text grey).
    func readable(_ c: NSColor, on bg: NSColor, minimum: CGFloat) -> NSColor {
        guard Self.contrast(c, bg) < minimum, let s = c.usingColorSpace(.sRGB) else { return c }
        let spread = max(s.redComponent, s.greenComponent, s.blueComponent) - min(s.redComponent, s.greenComponent, s.blueComponent)
        if spread < 0.12 { return minimum >= 3 ? text : Self.rgb(0.62).withAlphaComponent(s.alphaComponent) }
        var t: CGFloat = 0.1
        var out = c
        while t <= 1 {
            out = NSColor(srgbRed: s.redComponent + (1 - s.redComponent) * t, green: s.greenComponent + (1 - s.greenComponent) * t,
                          blue: s.blueComponent + (1 - s.blueComponent) * t, alpha: s.alphaComponent)
            if Self.contrast(out, bg) >= minimum { break }
            t += 0.1
        }
        return out
    }
}
