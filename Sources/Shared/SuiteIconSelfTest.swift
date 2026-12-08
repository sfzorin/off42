import AppKit

/// --selftest checks for the suite icon set: every icon builds a path inside the 24-unit grid, every
/// SF Symbol name the code uses resolves to a suite icon, and rendered images carry ink.
public enum SuiteIconSelfTest {
    public static func run() -> Int32 {
        var checks = 0, failures = 0
        func expect(_ ok: Bool, _ message: @autoclosure () -> String) {
            checks += 1
            if !ok { failures += 1; print("FAIL SuiteIcon: \(message())") }
        }
        for name in SuiteIconData.icons.keys.sorted() {
            guard let (_, path) = SuiteIcon.path(name) else { expect(false, "\(name) has no path"); continue }
            let box = path.boundingBoxOfPath
            expect(!path.isEmpty && box.minX >= 0 && box.minY >= 0 && box.maxX <= 24 && box.maxY <= 24,
                   "\(name) outside the 24-unit grid: \(box)")
        }
        for (symbol, target) in SuiteIconData.sfSymbols {
            expect(SuiteIconData.icons[target] != nil, "\(symbol) maps to missing icon \(target)")
        }
        for alias in SuiteIconData.aliases.keys {
            expect(SuiteIcon.path(alias) != nil, "alias \(alias) does not resolve")
        }
        // A stroked, a filled and a solid (".fill") icon must all put ink on an 18-point image.
        for (symbol, label) in [("arrow.uturn.backward", "undo"), ("play.fill", "play"), ("checkmark.circle.fill", "solid check")] {
            let image = NSImage.suite(symbol, label)
            expect(image?.isTemplate == true && image?.size == NSSize(width: 18, height: 18), "\(label) is not an 18 pt template")
            expect(ink(image) > 0.04, "\(label) renders blank")
        }
        expect(ink(NSImage.suite("checkmark.circle.fill")) > ink(NSImage.suite("checkmark.circle")) * 1.5,
               "solid variant is not filled")
        print("Suite icons: \(checks - failures)/\(checks) passed (\(SuiteIconData.icons.count) icons, \(SuiteIconData.sfSymbols.count) SF names)")
        return failures == 0 ? 0 : 1
    }

    /// Share of covered pixels in a 36×36 rendering.
    private static func ink(_ image: NSImage?) -> Double {
        guard let image, let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 36, pixelsHigh: 36, bitsPerSample: 8,
                                                    samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                                    colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else { return 0 }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        image.draw(in: NSRect(x: 0, y: 0, width: 36, height: 36))
        NSGraphicsContext.restoreGraphicsState()
        var covered = 0
        for y in 0..<36 { for x in 0..<36 where (rep.colorAt(x: x, y: y)?.alphaComponent ?? 0) > 0.3 { covered += 1 } }
        return Double(covered) / (36 * 36)
    }
}
