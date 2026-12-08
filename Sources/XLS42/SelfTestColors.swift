import AppKit

/// Self-test of light / dark colour resolution for cells and sheet chrome.
extension SelfTest {
    static func colors() -> Int {
        var failed = 0
        func check(_ name: String, _ ok: Bool, _ detail: @autoclosure () -> String = "") {
            print(ok ? "ok  " : "FAIL", name, ok ? "" : detail())
            if !ok { failed += 1 }
        }
        func rgb(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat) -> NSColor { NSColor(srgbRed: r, green: g, blue: b, alpha: 1) }
        func same(_ a: NSColor, _ b: NSColor) -> Bool {
            guard let x = a.usingColorSpace(.sRGB), let y = b.usingColorSpace(.sRGB) else { return false }
            return abs(x.redComponent - y.redComponent) < 0.01 && abs(x.greenComponent - y.greenComponent) < 0.01 && abs(x.blueComponent - y.blueComponent) < 0.01
        }
        let light = SheetPalette.light, dark = SheetPalette.darkMode
        let yellow = rgb(1, 1, 0), navy = rgb(0.13, 0.22, 0.39), blue = rgb(0.12, 0.25, 0.75), red = rgb(1, 0, 0)

        // Light mode keeps the file's colours exactly.
        check("light: default text black on white", same(light.textColor(nil, fill: nil), .black) && same(light.background, .white))
        check("light: explicit colours kept", same(light.textColor(blue, fill: nil), blue) && same(light.textColor(.black, fill: navy), .black)
              && same(light.borderColor(.black), .black))
        check("appearance resolves palette", SheetPalette.current(NSAppearance(named: .darkAqua)) == dark && SheetPalette.current(NSAppearance(named: .aqua)) == light)

        // Dark appearance (approved 2026-12-08): the sheet stays white like paper and keeps the file's colours;
        // only the headers around it are dark.
        check("dark: sheet white, default text black", same(dark.background, .white) && same(dark.textColor(nil, fill: nil), .black))
        check("dark: explicit colours kept exactly", same(dark.textColor(blue, fill: nil), blue) && same(dark.textColor(red, fill: nil), red)
              && same(dark.textColor(.black, fill: navy), .black) && same(dark.textColor(nil, fill: yellow), .black))
        check("dark: borders and gridlines as on paper", same(dark.borderColor(.black), .black) && same(dark.grid, light.grid) && same(dark.chartFill, light.chartFill))
        check("dark: header chrome differs from light", !same(dark.headerFill, light.headerFill) && !same(dark.headerText, light.headerText))

        // Grid views: printing is always light, the window follows its appearance.
        let grid = GridView(frame: NSRect(x: 0, y: 0, width: 100, height: 100))
        grid.appearance = NSAppearance(named: .darkAqua)
        check("grid view uses dark palette in dark appearance", grid.palette == dark)
        grid.printMode = true
        check("printing uses light palette", grid.palette == light)
        return failed
    }
}
