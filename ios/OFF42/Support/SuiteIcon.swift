import SwiftUI
import UIKit

/// The suite's own icon set (design/icons/suite-icons.json, approved 2026-12-08): thin strokes on a
/// 24-unit grid, the same drawings as the desktop, Android and web apps. Code still names icons by the
/// SF Symbol it used before; `SuiteIconData.sfSymbols` maps those names to suite icons, and a suite
/// icon name works directly too. A name the set does not cover falls back to the SF Symbol.
enum SuiteIcon {
    /// The suite icon for an SF Symbol or suite name, or nil when the set has no counterpart.
    static func name(for symbol: String) -> String? {
        if SuiteIconData.icons[symbol] != nil || SuiteIconData.aliases[symbol] != nil { return symbol }
        return SuiteIconData.sfSymbols[symbol]
    }

    /// The icon's path on the 24-unit grid (y down), and whether it is filled rather than stroked.
    static func path(_ name: String) -> (filled: Bool, path: CGPath)? {
        let key = SuiteIconData.aliases[name] ?? name
        guard let entry = SuiteIconData.icons[key] else { return nil }
        return (entry.filled, build(entry.segments))
    }

    /// A template image `side` points square (scaled with Dynamic Type for the body style). SF names ending
    /// in ".fill" give the solid variant: closed outlines filled, marks inside them knocked out.
    static func image(_ symbol: String, side: CGFloat = 22, scaled: Bool = true) -> UIImage? {
        guard let name = name(for: symbol), let (filled, path) = path(name) else { return nil }
        let solid = symbol.hasSuffix(".fill")
        let side = scaled ? UIFontMetrics(forTextStyle: .body).scaledValue(for: side) : side
        let format = UIGraphicsImageRendererFormat.preferred()
        let image = UIGraphicsImageRenderer(size: CGSize(width: side, height: side), format: format).image { context in
            let ctx = context.cgContext
            let scale = side / 24
            ctx.scaleBy(x: scale, y: scale)
            ctx.setFillColor(UIColor.black.cgColor)
            ctx.setStrokeColor(UIColor.black.cgColor)
            ctx.setLineWidth(max(SuiteIconData.stroke, 1 / (scale * format.scale)))
            ctx.setLineCap(.round)
            ctx.setLineJoin(.round)
            if filled {
                ctx.addPath(path)
                ctx.fillPath(using: .evenOdd)
            } else if solid {
                let (closed, open) = split(path)
                ctx.addPath(closed)
                ctx.drawPath(using: .fillStroke)
                ctx.setBlendMode(.xor)
                ctx.addPath(open)
                ctx.strokePath()
            } else {
                ctx.addPath(path)
                ctx.strokePath()
            }
        }
        return image.withRenderingMode(.alwaysTemplate)
    }

    private static func build(_ s: [Float]) -> CGPath {
        let p = CGMutablePath()
        var i = 0
        func v(_ k: Int) -> CGFloat { CGFloat(s[i + k]) }
        while i < s.count {
            switch Int(s[i]) {
            case 0: p.move(to: CGPoint(x: v(1), y: v(2))); i += 3
            case 1: p.addLine(to: CGPoint(x: v(1), y: v(2))); i += 3
            case 2:
                p.addCurve(to: CGPoint(x: v(5), y: v(6)), control1: CGPoint(x: v(1), y: v(2)), control2: CGPoint(x: v(3), y: v(4)))
                i += 7
            default: p.closeSubpath(); i += 1
            }
        }
        return p
    }

    private static func split(_ path: CGPath) -> (CGPath, CGPath) {
        let closed = CGMutablePath(), open = CGMutablePath()
        var current = CGMutablePath()
        func finish(_ isClosed: Bool) {
            if !current.isEmpty { (isClosed ? closed : open).addPath(current) }
            current = CGMutablePath()
        }
        path.applyWithBlock { el in
            let e = el.pointee
            switch e.type {
            case .moveToPoint: finish(false); current.move(to: e.points[0])
            case .addLineToPoint: current.addLine(to: e.points[0])
            case .addQuadCurveToPoint: current.addQuadCurve(to: e.points[1], control: e.points[0])
            case .addCurveToPoint: current.addCurve(to: e.points[2], control1: e.points[0], control2: e.points[1])
            case .closeSubpath: current.closeSubpath(); finish(true)
            @unknown default: break
            }
        }
        finish(false)
        return (closed, open)
    }
}

extension UIImage {
    /// The suite icon for an SF Symbol or suite name (see `SuiteIcon`); the SF Symbol for an unknown name.
    static func suite(_ symbol: String, side: CGFloat = 22) -> UIImage? {
        SuiteIcon.image(symbol, side: side) ?? UIImage(systemName: symbol)
    }
}

extension Image {
    /// The suite icon for an SF Symbol or suite name, tinted by the foreground style like a symbol.
    init(suite symbol: String, side: CGFloat = 22) {
        if let image = SuiteIcon.image(symbol, side: side) {
            self.init(uiImage: image)
        } else {
            self.init(systemName: symbol)
        }
    }
}

extension Label where Title == Text, Icon == Image {
    /// `Label(title, systemImage:)` drawn with the suite icon.
    init<S: StringProtocol>(_ title: S, suite symbol: String) {
        self.init { Text(title) } icon: { Image(suite: symbol) }
    }
}
