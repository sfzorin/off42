import AppKit
import Shared

/// SVG ⇄ vector model. Reads paths (all commands, arcs as cubics), basic shapes, groups, `use`, transforms,
/// presentation attributes, `style` and simple CSS class rules, colours (hex/rgb/named/none; gradients use their
/// first stop), opacity, text and data-URI images. Writes the model back as plain SVG 1.1.
enum VectorSVG {
    enum Failure: Error { case notSVG }

    // MARK: - Reading

    static func read(_ data: Data) throws -> VDocument {
        guard let xml = try? XMLDocument(data: data, options: [.nodeLoadExternalEntitiesNever]), let root = xml.rootElement(),
              local(root.name) == "svg" else { throw Failure.notSVG }
        var reader = Reader(root: root)
        return reader.document()
    }

    static func local(_ name: String?) -> String {
        guard let name else { return "" }
        if let i = name.lastIndex(of: ":") { return String(name[name.index(after: i)...]) }
        return name
    }

    struct Style {
        var fill: VColor? = .black
        var stroke: VColor?
        var strokeWidth: CGFloat = 1
        var fillOpacity: CGFloat = 1
        var strokeOpacity: CGFloat = 1
        var evenOdd = false
        var lineCap = CGLineCap.butt
        var lineJoin = CGLineJoin.miter
        var dash: [CGFloat] = []
        var fontFamily = "Helvetica"
        var fontSize: CGFloat = 16
        var bold = false
        var italic = false
        var anchor = VTextAnchor.start
        var visible = true
        var color = VColor.black
    }

    struct Reader {
        let root: XMLElement
        var ids: [String: XMLElement] = [:]
        var css: [(selector: String, decls: [String: String])] = []
        var viewBox = CGRect.zero
        var counter: [VKind: Int] = [:]
        var useDepth = 0

        init(root: XMLElement) {
            self.root = root
            index(root)
            for styleEl in all(root, "style") { parseCSS(styleEl.stringValue ?? "") }
        }

        mutating func index(_ e: XMLElement) {
            if let id = e.attribute(forName: "id")?.stringValue { ids[id] = e }
            for c in e.children ?? [] { if let ce = c as? XMLElement { index(ce) } }
        }

        func all(_ e: XMLElement, _ name: String) -> [XMLElement] {
            var out: [XMLElement] = []
            if VectorSVG.local(e.name) == name { out.append(e) }
            for c in e.children ?? [] { if let ce = c as? XMLElement { out += all(ce, name) } }
            return out
        }

        mutating func parseCSS(_ text: String) {
            var s = text
            while let a = s.range(of: "/*"), let b = s.range(of: "*/", range: a.upperBound..<s.endIndex) { s.removeSubrange(a.lowerBound..<b.upperBound) }
            for block in s.components(separatedBy: "}") {
                let parts = block.components(separatedBy: "{")
                guard parts.count == 2 else { continue }
                let decls = VectorSVG.declarations(parts[1])
                for sel in parts[0].components(separatedBy: ",") {
                    let t = sel.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !t.isEmpty { css.append((t, decls)) }
                }
            }
        }

        func attr(_ e: XMLElement, _ name: String) -> String? {
            if let v = e.attribute(forName: name)?.stringValue { return v }
            // Namespaced attributes such as xlink:href.
            for a in e.attributes ?? [] where VectorSVG.local(a.name) == name { return a.stringValue }
            return nil
        }

        /// Presentation attributes, then matching CSS rules, then the `style` attribute.
        func properties(_ e: XMLElement) -> [String: String] {
            var p: [String: String] = [:]
            for a in e.attributes ?? [] { if let n = a.name, let v = a.stringValue { p[VectorSVG.local(n)] = v } }
            let classes = Set((attr(e, "class") ?? "").split(separator: " ").map(String.init))
            let tag = VectorSVG.local(e.name), id = attr(e, "id")
            for rule in css {
                let sel = rule.selector
                let match = (sel.hasPrefix(".") && classes.contains(String(sel.dropFirst())))
                    || (sel.hasPrefix("#") && id == String(sel.dropFirst())) || sel == tag || sel == "*"
                if match { p.merge(rule.decls) { $1 } }
            }
            if let style = attr(e, "style") { p.merge(VectorSVG.declarations(style)) { $1 } }
            return p
        }

        func colour(_ value: String, current: VColor) -> VColor?? {
            let v = value.trimmingCharacters(in: .whitespaces)
            if v.hasPrefix("url(") {
                let id = v.dropFirst(4).prefix { $0 != ")" }.trimmingCharacters(in: CharacterSet(charactersIn: "#'\" "))
                return .some(gradientColour(id))
            }
            if v == "currentColor" { return .some(current) }
            if v == "inherit" { return nil }
            return VectorSVG.parseColor(v).map { Optional.some($0) } ?? (v == "none" ? .some(nil) : nil)
        }

        func gradientColour(_ id: String, depth: Int = 0) -> VColor? {
            guard let g = ids[id], depth < 4 else { return .black }
            let stops = (g.children ?? []).compactMap { $0 as? XMLElement }.filter { VectorSVG.local($0.name) == "stop" }
            if stops.isEmpty, let href = attr(g, "href"), href.hasPrefix("#") { return gradientColour(String(href.dropFirst()), depth: depth + 1) }
            guard let s = stops.first else { return .black }
            let p = properties(s)
            var c = VectorSVG.parseColor(p["stop-color"] ?? "black") ?? .black
            c.a *= CGFloat(Double(p["stop-opacity"] ?? "1") ?? 1)
            return c
        }

        func apply(_ p: [String: String], to s: inout Style) {
            if let v = p["color"], let c = VectorSVG.parseColor(v) { s.color = c }
            if let v = p["fill"], let c = colour(v, current: s.color) { s.fill = c }
            if let v = p["stroke"], let c = colour(v, current: s.color) { s.stroke = c }
            if let v = p["stroke-width"], let n = length(v) { s.strokeWidth = n }
            if let v = p["fill-opacity"], let n = Double(v.trimmingCharacters(in: .whitespaces)) { s.fillOpacity = CGFloat(n) }
            if let v = p["stroke-opacity"], let n = Double(v.trimmingCharacters(in: .whitespaces)) { s.strokeOpacity = CGFloat(n) }
            if let v = p["fill-rule"] { s.evenOdd = v.trimmingCharacters(in: .whitespaces) == "evenodd" }
            if let v = p["stroke-linecap"] { s.lineCap = v == "round" ? .round : v == "square" ? .square : .butt }
            if let v = p["stroke-linejoin"] { s.lineJoin = v == "round" ? .round : v == "bevel" ? .bevel : .miter }
            if let v = p["stroke-dasharray"] { s.dash = v == "none" ? [] : VectorSVG.numbers(v) }
            if let v = p["font-family"] {
                s.fontFamily = v.components(separatedBy: ",").first?.trimmingCharacters(in: CharacterSet(charactersIn: " '\"")) ?? s.fontFamily
                if s.fontFamily == "sans-serif" { s.fontFamily = "Helvetica" } else if s.fontFamily == "serif" { s.fontFamily = "Times New Roman" }
                else if s.fontFamily == "monospace" { s.fontFamily = "Menlo" }
            }
            if let v = p["font-size"], let n = length(v) { s.fontSize = n }
            if let v = p["font-weight"] { s.bold = v == "bold" || v == "bolder" || (Int(v) ?? 400) >= 600 }
            if let v = p["font-style"] { s.italic = v == "italic" || v == "oblique" }
            if let v = p["text-anchor"] { s.anchor = VTextAnchor(rawValue: v.trimmingCharacters(in: .whitespaces)) ?? .start }
            if let v = p["visibility"] { s.visible = v != "hidden" && v != "collapse" }
            if let font = p["font"] {
                // Shorthand: "[style] [weight] size[/line] family"
                for part in font.split(separator: " ") {
                    let t = String(part)
                    if t == "bold" || (Int(t) ?? 0) >= 600 { s.bold = true }
                    if t == "italic" { s.italic = true }
                    if let n = length(t.components(separatedBy: "/")[0]), t.first?.isNumber == true { s.fontSize = n }
                }
            }
        }

        func length(_ v: String, relativeTo ref: CGFloat? = nil) -> CGFloat? {
            VectorSVG.length(v, relativeTo: ref ?? hypot(viewBox.width, viewBox.height) / sqrt(2))
        }

        func number(_ e: XMLElement, _ name: String, ref: CGFloat? = nil) -> CGFloat {
            attr(e, name).flatMap { length($0, relativeTo: ref) } ?? 0
        }

        mutating func name(_ e: XMLElement, kind: VKind) -> String {
            if let n = attr(e, "label") ?? attr(e, "data-name") ?? attr(e, "id"), !n.isEmpty { return n }
            counter[kind, default: 0] += 1
            return VectorSVG.defaultName(kind, counter[kind]!)
        }

        mutating func document() -> VDocument {
            let w = attr(root, "width"), h = attr(root, "height")
            var vb = CGRect.zero
            if let v = attr(root, "viewBox") {
                let n = VectorSVG.numbers(v)
                if n.count == 4, n[2] > 0, n[3] > 0 { vb = CGRect(x: n[0], y: n[1], width: n[2], height: n[3]) }
            }
            let pw = w.flatMap { $0.hasSuffix("%") ? nil : VectorSVG.length($0, relativeTo: 0) }
            let ph = h.flatMap { $0.hasSuffix("%") ? nil : VectorSVG.length($0, relativeTo: 0) }
            if vb == .zero { vb = CGRect(x: 0, y: 0, width: pw ?? 300, height: ph ?? 150) }
            viewBox = vb
            var doc = VDocument(artboard: vb, layers: [])
            if let w, let h, !w.hasSuffix("%"), !h.hasSuffix("%") { doc.svgSize = (w, h, vb) }
            var base = Style()
            apply(properties(root).filter { !["width", "height", "x", "y", "opacity", "transform"].contains($0.key) }, to: &base)
            var loose: [VObject] = []
            func flushLoose() {
                if !loose.isEmpty { doc.layers.append(.group(L("Layer %d", doc.layers.count + 1), loose)); loose = [] }
            }
            for c in root.children ?? [] {
                guard let ce = c as? XMLElement else { continue }
                if VectorSVG.local(ce.name) == "g" {
                    flushLoose()
                    if let o = convert(ce, base) { doc.layers.append(o) }
                } else if let o = convert(ce, base) { loose.append(o) }
            }
            flushLoose()
            if doc.layers.isEmpty { doc.layers = [.group(L("Layer %d", 1))] }
            return doc
        }

        mutating func convert(_ e: XMLElement, _ inherited: Style) -> VObject? {
            let tag = VectorSVG.local(e.name)
            guard !["defs", "style", "title", "desc", "metadata", "linearGradient", "radialGradient", "clipPath", "mask",
                    "pattern", "symbol", "marker", "filter", "script", "namedview"].contains(tag) else { return nil }
            let p = properties(e)
            if p["display"] == "none" && tag != "g" { return nil }
            var s = inherited
            apply(p, to: &s)
            var fill = s.fill.map { c -> VColor in var c = c; c.a *= s.fillOpacity; return c }
            var stroke = s.stroke.map { c -> VColor in var c = c; c.a *= s.strokeOpacity; return c }
            var transform = attr(e, "transform").map(VectorSVG.parseTransform) ?? .identity
            var shape: VShape
            var kind: VKind
            switch tag {
            case "g", "svg", "a", "switch":
                var children: [VObject] = []
                for c in e.children ?? [] { if let ce = c as? XMLElement, let o = convert(ce, s) { children.append(o) } }
                if tag == "svg" {
                    // Nested viewport: position it, ignore its own viewBox scaling beyond a translation.
                    transform = transform.translatedBy(x: number(e, "x"), y: number(e, "y"))
                }
                shape = .group(children); kind = .group
                fill = nil; stroke = nil
            case "use":
                guard useDepth < 8, let href = attr(e, "href"), href.hasPrefix("#"), let target = ids[String(href.dropFirst())] else { return nil }
                useDepth += 1
                defer { useDepth -= 1 }
                guard let inner = convert(target, s) else { return nil }
                transform = CGAffineTransform(translationX: number(e, "x"), y: number(e, "y")).concatenating(transform)
                shape = .group([inner]); kind = .group
                fill = nil; stroke = nil
            case "path":
                let path = VectorSVG.parsePathData(attr(e, "d") ?? "")
                shape = .path(VGeometry.subpaths(from: path)); kind = .path
            case "rect":
                let r = CGRect(x: number(e, "x", ref: viewBox.width), y: number(e, "y", ref: viewBox.height),
                               width: number(e, "width", ref: viewBox.width), height: number(e, "height", ref: viewBox.height))
                guard r.width > 0, r.height > 0 else { return nil }
                var rx = attr(e, "rx").flatMap { length($0) }, ry = attr(e, "ry").flatMap { length($0) }
                if rx == nil { rx = ry }; if ry == nil { ry = rx }
                shape = .rect(r, radius: CGSize(width: rx ?? 0, height: ry ?? 0)); kind = .rect
            case "circle", "ellipse":
                let cx = number(e, "cx", ref: viewBox.width), cy = number(e, "cy", ref: viewBox.height)
                let rx = tag == "circle" ? number(e, "r") : number(e, "rx", ref: viewBox.width)
                let ry = tag == "circle" ? rx : number(e, "ry", ref: viewBox.height)
                guard rx > 0, ry > 0 else { return nil }
                shape = .ellipse(CGRect(x: cx - rx, y: cy - ry, width: 2 * rx, height: 2 * ry)); kind = .ellipse
            case "line":
                shape = .line(CGPoint(x: number(e, "x1", ref: viewBox.width), y: number(e, "y1", ref: viewBox.height)),
                              CGPoint(x: number(e, "x2", ref: viewBox.width), y: number(e, "y2", ref: viewBox.height)))
                kind = .line
            case "polyline", "polygon":
                let n = VectorSVG.numbers(attr(e, "points") ?? "")
                guard n.count >= 4 else { return nil }
                let nodes = stride(from: 0, to: n.count - 1, by: 2).map { VNode(CGPoint(x: n[$0], y: n[$0 + 1])) }
                shape = .path([VSubpath(nodes: nodes, closed: tag == "polygon")]); kind = .path
            case "text":
                var str = ""
                var x = attr(e, "x").flatMap { VectorSVG.numbers($0).first } ?? 0
                var y = attr(e, "y").flatMap { VectorSVG.numbers($0).first } ?? 0
                var first = true
                func collect(_ node: XMLNode) {
                    if node.kind == .text { str += node.stringValue ?? ""; return }
                    guard let el = node as? XMLElement else { return }
                    if VectorSVG.local(el.name) == "tspan" {
                        if first, let tx = attr(el, "x").flatMap({ VectorSVG.numbers($0).first }), str.isEmpty { x = tx }
                        if first, let ty = attr(el, "y").flatMap({ VectorSVG.numbers($0).first }), str.isEmpty { y = ty }
                        if !str.isEmpty, attr(el, "y") != nil || attr(el, "dy") != nil { str += "\n" }
                        first = false
                    }
                    for c in el.children ?? [] { collect(c) }
                }
                for c in e.children ?? [] { collect(c) }
                // Font properties of the first tspan apply to the whole text object.
                if let firstSpan = (e.children ?? []).compactMap({ $0 as? XMLElement }).first(where: { VectorSVG.local($0.name) == "tspan" }) {
                    var ts = s; apply(properties(firstSpan), to: &ts); s.fontFamily = ts.fontFamily; s.fontSize = ts.fontSize
                    s.bold = ts.bold; s.italic = ts.italic
                    if let f = ts.fill { var c = f; c.a *= ts.fillOpacity; fill = c }
                }
                let collapsed = str.components(separatedBy: "\n").map {
                    $0.replacingOccurrences(of: "\\s+", with: " ", options: .regularExpression).trimmingCharacters(in: .whitespaces)
                }.joined(separator: "\n")
                guard !collapsed.isEmpty else { return nil }
                shape = .text(VText(string: collapsed, origin: CGPoint(x: x, y: y), fontFamily: s.fontFamily, fontSize: s.fontSize,
                                    bold: s.bold, italic: s.italic, anchor: s.anchor))
                kind = .text
            case "image":
                guard let href = attr(e, "href"), let img = VectorSVG.dataURI(href) else { return nil }
                var r = CGRect(x: number(e, "x"), y: number(e, "y"), width: number(e, "width"), height: number(e, "height"))
                if r.width <= 0 || r.height <= 0, let cg = img.image { r.size = CGSize(width: cg.width, height: cg.height) }
                shape = .image(img, r); kind = .image
                fill = nil; stroke = nil
            default:
                return nil
            }
            var o = VObject(name: name(e, kind: kind), shape: shape, fill: fill, stroke: stroke, strokeWidth: s.strokeWidth)
            if kind == .line { o.fill = nil }
            o.transform = transform
            o.opacity = CGFloat(Double(p["opacity"]?.trimmingCharacters(in: .whitespaces) ?? "1") ?? 1)
            o.visible = s.visible && p["display"] != "none"
            o.locked = attr(e, "data-locked") == "true" || attr(e, "insensitive") == "true"
            o.evenOdd = s.evenOdd
            o.lineCap = s.lineCap
            o.lineJoin = s.lineJoin
            o.dash = s.dash
            return o
        }
    }

    static func defaultName(_ kind: VKind, _ n: Int) -> String {
        switch kind {
        case .group: return L("Group %d", n)
        case .path: return L("Path %d", n)
        case .rect: return L("Rectangle %d", n)
        case .ellipse: return L("Ellipse %d", n)
        case .line: return L("Line %d", n)
        case .text: return L("Text %d", n)
        case .image: return L("Image %d", n)
        }
    }

    static func declarations(_ text: String) -> [String: String] {
        var d: [String: String] = [:]
        for part in text.components(separatedBy: ";") {
            guard let colon = part.firstIndex(of: ":") else { continue }
            let k = part[..<colon].trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            let v = part[part.index(after: colon)...].replacingOccurrences(of: "!important", with: "").trimmingCharacters(in: .whitespacesAndNewlines)
            if !k.isEmpty { d[k] = v }
        }
        return d
    }

    static func length(_ v: String, relativeTo ref: CGFloat) -> CGFloat? {
        let t = v.trimmingCharacters(in: .whitespaces)
        let units: [(String, CGFloat)] = [("px", 1), ("pt", 96.0 / 72), ("pc", 16), ("mm", 96 / 25.4), ("cm", 96 / 2.54), ("in", 96), ("em", 16), ("ex", 8)]
        if t.hasSuffix("%") { return Double(t.dropLast()).map { CGFloat($0) / 100 * ref } }
        for (u, f) in units where t.hasSuffix(u) { return Double(t.dropLast(u.count).trimmingCharacters(in: .whitespaces)).map { CGFloat($0) * f } }
        return Double(t).map { CGFloat($0) }
    }

    static func numbers(_ s: String) -> [CGFloat] {
        var scanner = NumberScanner(s)
        var out: [CGFloat] = []
        while let n = scanner.number() { out.append(n) }
        return out
    }

    static func dataURI(_ href: String) -> VImageData? {
        guard href.hasPrefix("data:"), let comma = href.firstIndex(of: ",") else { return nil }
        let header = href[href.index(href.startIndex, offsetBy: 5)..<comma]
        let mime = header.components(separatedBy: ";").first ?? "image/png"
        let payload = String(href[href.index(after: comma)...])
        let data: Data?
        if header.contains("base64") {
            data = Data(base64Encoded: payload.components(separatedBy: .whitespacesAndNewlines).joined())
        } else {
            data = payload.removingPercentEncoding.map { Data($0.utf8) }
        }
        guard let data, !data.isEmpty else { return nil }
        let image = VImageData(data: data, mimeType: mime)
        return image.image == nil ? nil : image
    }

    // MARK: Colours

    static func parseColor(_ value: String) -> VColor? {
        let v = value.trimmingCharacters(in: .whitespaces).lowercased()
        if v.hasPrefix("#") {
            let h = Array(v.dropFirst())
            func hex(_ s: [Character]) -> CGFloat? { Int(String(s), radix: 16).map { CGFloat($0) / CGFloat(s.count == 1 ? 15 : 255) } }
            switch h.count {
            case 3, 4:
                guard let r = hex([h[0]]), let g = hex([h[1]]), let b = hex([h[2]]) else { return nil }
                return VColor(r, g, b, h.count == 4 ? hex([h[3]]) ?? 1 : 1)
            case 6, 8:
                guard let r = hex(Array(h[0...1])), let g = hex(Array(h[2...3])), let b = hex(Array(h[4...5])) else { return nil }
                return VColor(r, g, b, h.count == 8 ? hex(Array(h[6...7])) ?? 1 : 1)
            default: return nil
            }
        }
        if v.hasPrefix("rgb") || v.hasPrefix("hsl"), let open = v.firstIndex(of: "("), let close = v.lastIndex(of: ")") {
            let inner = v[v.index(after: open)..<close].replacingOccurrences(of: "/", with: " ")
            let parts = inner.split(whereSeparator: { $0 == "," || $0 == " " }).map(String.init)
            guard parts.count >= 3 else { return nil }
            func comp(_ s: String, _ scale: CGFloat) -> CGFloat {
                s.hasSuffix("%") ? CGFloat(Double(s.dropLast()) ?? 0) / 100 : CGFloat(Double(s) ?? 0) / scale
            }
            let alpha = parts.count > 3 ? comp(parts[3], 1) : 1
            if v.hasPrefix("hsl") {
                let hue = CGFloat(Double(parts[0].replacingOccurrences(of: "deg", with: "")) ?? 0) / 360
                let c = NSColor(hue: hue.truncatingRemainder(dividingBy: 1), saturation: 1, brightness: 1, alpha: 1)
                let sat = comp(parts[1], 100), light = comp(parts[2], 100)
                // HSL → RGB via the pure hue.
                let rgb = VColor(c)
                func f(_ x: CGFloat) -> CGFloat { let cc = (1 - abs(2 * light - 1)) * sat; return light - cc / 2 + x * cc }
                return VColor(f(rgb.r), f(rgb.g), f(rgb.b), alpha)
            }
            return VColor(min(1, comp(parts[0], 255)), min(1, comp(parts[1], 255)), min(1, comp(parts[2], 255)), min(1, alpha))
        }
        if v == "transparent" { return VColor(0, 0, 0, 0) }
        if let n = namedColors[v] { return VColor(CGFloat(n >> 16 & 0xFF) / 255, CGFloat(n >> 8 & 0xFF) / 255, CGFloat(n & 0xFF) / 255) }
        return nil
    }

    static let namedColors: [String: Int] = [
        "black": 0x000000, "white": 0xFFFFFF, "red": 0xFF0000, "green": 0x008000, "blue": 0x0000FF, "yellow": 0xFFFF00,
        "cyan": 0x00FFFF, "aqua": 0x00FFFF, "magenta": 0xFF00FF, "fuchsia": 0xFF00FF, "gray": 0x808080, "grey": 0x808080,
        "silver": 0xC0C0C0, "maroon": 0x800000, "olive": 0x808000, "lime": 0x00FF00, "teal": 0x008080, "navy": 0x000080,
        "purple": 0x800080, "orange": 0xFFA500, "pink": 0xFFC0CB, "brown": 0xA52A2A, "gold": 0xFFD700, "indigo": 0x4B0082,
        "violet": 0xEE82EE, "darkgray": 0xA9A9A9, "darkgrey": 0xA9A9A9, "lightgray": 0xD3D3D3, "lightgrey": 0xD3D3D3,
        "dimgray": 0x696969, "darkred": 0x8B0000, "darkgreen": 0x006400, "darkblue": 0x00008B, "lightblue": 0xADD8E6,
        "skyblue": 0x87CEEB, "steelblue": 0x4682B4, "royalblue": 0x4169E1, "tomato": 0xFF6347, "coral": 0xFF7F50,
        "salmon": 0xFA8072, "crimson": 0xDC143C, "khaki": 0xF0E68C, "beige": 0xF5F5DC, "tan": 0xD2B48C, "chocolate": 0xD2691E,
        "orchid": 0xDA70D6, "plum": 0xDDA0DD, "turquoise": 0x40E0D0, "lightgreen": 0x90EE90, "forestgreen": 0x228B22,
        "seagreen": 0x2E8B57, "darkorange": 0xFF8C00, "hotpink": 0xFF69B4, "whitesmoke": 0xF5F5F5, "gainsboro": 0xDCDCDC,
        "ivory": 0xFFFFF0, "lavender": 0xE6E6FA, "slategray": 0x708090, "darkslategray": 0x2F4F4F, "midnightblue": 0x191970,
        "firebrick": 0xB22222, "goldenrod": 0xDAA520, "limegreen": 0x32CD32, "yellowgreen": 0x9ACD32, "deepskyblue": 0x00BFFF,
        "dodgerblue": 0x1E90FF, "cornflowerblue": 0x6495ED, "slateblue": 0x6A5ACD, "darkviolet": 0x9400D3, "sienna": 0xA0522D,
    ]

    // MARK: Transforms

    static func parseTransform(_ s: String) -> CGAffineTransform {
        var t = CGAffineTransform.identity
        var rest = Substring(s)
        while let open = rest.firstIndex(of: "("), let close = rest[open...].firstIndex(of: ")") {
            let name = rest[..<open].trimmingCharacters(in: CharacterSet(charactersIn: " ,\n\t")).lowercased()
            let n = numbers(String(rest[rest.index(after: open)..<close]))
            var m = CGAffineTransform.identity
            switch name {
            case "matrix" where n.count == 6: m = CGAffineTransform(a: n[0], b: n[1], c: n[2], d: n[3], tx: n[4], ty: n[5])
            case "translate" where !n.isEmpty: m = CGAffineTransform(translationX: n[0], y: n.count > 1 ? n[1] : 0)
            case "scale" where !n.isEmpty: m = CGAffineTransform(scaleX: n[0], y: n.count > 1 ? n[1] : n[0])
            case "rotate" where !n.isEmpty:
                let a = n[0] * .pi / 180
                if n.count >= 3 {
                    m = CGAffineTransform(translationX: -n[1], y: -n[2]).concatenating(CGAffineTransform(rotationAngle: a))
                        .concatenating(CGAffineTransform(translationX: n[1], y: n[2]))
                } else { m = CGAffineTransform(rotationAngle: a) }
            case "skewx" where !n.isEmpty: m = CGAffineTransform(a: 1, b: 0, c: tan(n[0] * .pi / 180), d: 1, tx: 0, ty: 0)
            case "skewy" where !n.isEmpty: m = CGAffineTransform(a: 1, b: tan(n[0] * .pi / 180), c: 0, d: 1, tx: 0, ty: 0)
            default: break
            }
            // "A B" means apply B first, then A: the rightmost transform is innermost.
            t = m.concatenating(t)
            rest = rest[rest.index(after: close)...]
        }
        return t
    }

    // MARK: Path data

    struct NumberScanner {
        let chars: [Character]
        var i = 0
        init(_ s: String) { chars = Array(s) }

        mutating func skipSeparators() {
            while i < chars.count, chars[i] == " " || chars[i] == "," || chars[i] == "\n" || chars[i] == "\t" || chars[i] == "\r" { i += 1 }
        }

        mutating func number() -> CGFloat? {
            skipSeparators()
            let start = i
            if i < chars.count, chars[i] == "+" || chars[i] == "-" { i += 1 }
            var digits = false, dot = false
            while i < chars.count {
                let c = chars[i]
                if c.isASCII, c.isNumber { digits = true; i += 1 }
                else if c == ".", !dot { dot = true; i += 1 }
                else { break }
            }
            if digits, i < chars.count, chars[i] == "e" || chars[i] == "E" {
                var j = i + 1
                if j < chars.count, chars[j] == "+" || chars[j] == "-" { j += 1 }
                if j < chars.count, chars[j].isASCII, chars[j].isNumber {
                    i = j
                    while i < chars.count, chars[i].isASCII, chars[i].isNumber { i += 1 }
                }
            }
            guard digits else { i = start; return nil }
            return Double(String(chars[start..<i])).map { CGFloat($0) }
        }

        /// Arc flags may be written without separators ("a10 10 0 01 5 5").
        mutating func flag() -> Bool? {
            skipSeparators()
            guard i < chars.count, chars[i] == "0" || chars[i] == "1" else { return nil }
            defer { i += 1 }
            return chars[i] == "1"
        }

        mutating func command() -> Character? {
            skipSeparators()
            guard i < chars.count, chars[i].isLetter, chars[i] != "e", chars[i] != "E" else { return nil }
            defer { i += 1 }
            return chars[i]
        }

        var atEnd: Bool { mutating get { skipSeparators(); return i >= chars.count } }
    }

    static func parsePathData(_ d: String) -> CGMutablePath {
        let path = CGMutablePath()
        var s = NumberScanner(d)
        var current = CGPoint.zero, start = CGPoint.zero
        var lastControl: CGPoint?, lastQuad: CGPoint?
        var cmd: Character = "M"
        var hasPoint = false
        while !s.atEnd {
            if let c = s.command() { cmd = c } else if !hasPoint { break }
            let rel = cmd.isLowercase
            func pt() -> CGPoint? {
                guard let x = s.number(), let y = s.number() else { return nil }
                return rel ? CGPoint(x: current.x + x, y: current.y + y) : CGPoint(x: x, y: y)
            }
            var prevControl: CGPoint?, prevQuad: CGPoint?
            switch cmd.uppercased().first! {
            case "M":
                guard let p = pt() else { return path }
                path.move(to: p); current = p; start = p; hasPoint = true
                cmd = rel ? "l" : "L"  // further pairs are implicit line-tos
            case "L":
                guard let p = pt() else { return path }
                path.addLine(to: p); current = p
            case "H":
                guard let x = s.number() else { return path }
                current = CGPoint(x: rel ? current.x + x : x, y: current.y); path.addLine(to: current)
            case "V":
                guard let y = s.number() else { return path }
                current = CGPoint(x: current.x, y: rel ? current.y + y : y); path.addLine(to: current)
            case "C":
                guard let c1 = pt(), let c2 = pt(), let p = pt() else { return path }
                path.addCurve(to: p, control1: c1, control2: c2); current = p; prevControl = c2
            case "S":
                guard let c2 = pt(), let p = pt() else { return path }
                let c1 = lastControl.map { current * 2 - $0 } ?? current
                path.addCurve(to: p, control1: c1, control2: c2); current = p; prevControl = c2
            case "Q":
                guard let q = pt(), let p = pt() else { return path }
                path.addQuadCurve(to: p, control: q); current = p; prevQuad = q
            case "T":
                guard let p = pt() else { return path }
                let q = lastQuad.map { current * 2 - $0 } ?? current
                path.addQuadCurve(to: p, control: q); current = p; prevQuad = q
            case "A":
                guard let rx = s.number(), let ry = s.number(), let rot = s.number(), let large = s.flag(), let sweep = s.flag(), let p = pt()
                else { return path }
                VGeometry.addArc(path, from: current, rx: rx, ry: ry, rotation: rot, largeArc: large, sweep: sweep, to: p)
                current = p
            case "Z":
                path.closeSubpath(); current = start
                // A command letter must follow Z.
                if s.atEnd { return path }
                guard let next = s.command() else { return path }
                cmd = next
                lastControl = nil; lastQuad = nil
                // Re-run the loop body for `next` without consuming another letter.
                s.i -= 1
                continue
            default:
                return path
            }
            lastControl = prevControl; lastQuad = prevQuad
        }
        return path
    }

    // MARK: - Writing

    static func write(_ doc: VDocument) -> Data {
        var out = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"
        let ab = doc.artboard
        var w = num(ab.width), h = num(ab.height)
        if let size = doc.svgSize, size.viewBox == ab { w = escape(size.width); h = escape(size.height) }
        out += "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" version=\"1.1\" "
        out += "width=\"\(w)\" height=\"\(h)\" viewBox=\"\(num(ab.minX)) \(num(ab.minY)) \(num(ab.width)) \(num(ab.height))\">\n"
        for layer in doc.layers { element(layer, depth: 1, into: &out) }
        out += "</svg>\n"
        return Data(out.utf8)
    }

    static func num(_ v: CGFloat) -> String {
        guard v.isFinite else { return "0" }
        var s = String(format: "%.3f", Double(v))
        while s.contains("."), s.hasSuffix("0") { s.removeLast() }
        if s.hasSuffix(".") { s.removeLast() }
        return s == "-0" ? "0" : s
    }

    static func escape(_ s: String) -> String {
        s.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;").replacingOccurrences(of: "\"", with: "&quot;")
    }

    static func pathData(_ subs: [VSubpath]) -> String {
        var d: [String] = []
        func p(_ q: CGPoint) -> String { "\(num(q.x)) \(num(q.y))" }
        for s in subs where !s.nodes.isEmpty {
            d.append("M\(p(s.nodes[0].point))")
            func seg(_ a: VNode, _ b: VNode) {
                if a.outHandle.near(a.point) && b.inHandle.near(b.point) { d.append("L\(p(b.point))") }
                else { d.append("C\(p(a.outHandle)) \(p(b.inHandle)) \(p(b.point))") }
            }
            for i in s.nodes.indices.dropFirst() { seg(s.nodes[i - 1], s.nodes[i]) }
            if s.closed {
                if s.nodes.count > 1, let last = s.nodes.last, !(last.outHandle.near(last.point) && s.nodes[0].inHandle.near(s.nodes[0].point)) {
                    seg(last, s.nodes[0])
                }
                d.append("Z")
            }
        }
        return d.joined(separator: " ")
    }

    static func element(_ o: VObject, depth: Int, into out: inout String) {
        let pad = String(repeating: "  ", count: depth)
        var a: [String] = ["data-name=\"\(escape(o.name))\""]
        if o.transform != .identity {
            let t = o.transform
            a.append("transform=\"matrix(\(num(t.a)) \(num(t.b)) \(num(t.c)) \(num(t.d)) \(num(t.tx)) \(num(t.ty)))\"")
        }
        if !o.visible { a.append("display=\"none\"") }
        if o.locked { a.append("data-locked=\"true\"") }
        if o.opacity < 1 { a.append("opacity=\"\(num(o.opacity))\"") }
        func paint() {
            if o.kind == .line { a.append("fill=\"none\"") }
            else if let f = o.fill {
                a.append("fill=\"\(f.hex)\"")
                if f.a < 1 { a.append("fill-opacity=\"\(num(f.a))\"") }
            } else { a.append("fill=\"none\"") }
            if let s = o.stroke {
                a.append("stroke=\"\(s.hex)\"")
                if s.a < 1 { a.append("stroke-opacity=\"\(num(s.a))\"") }
                a.append("stroke-width=\"\(num(o.strokeWidth))\"")
                if o.lineCap != .butt { a.append("stroke-linecap=\"\(o.lineCap == .round ? "round" : "square")\"") }
                if o.lineJoin != .miter { a.append("stroke-linejoin=\"\(o.lineJoin == .round ? "round" : "bevel")\"") }
                if !o.dash.isEmpty { a.append("stroke-dasharray=\"\(o.dash.map(num).joined(separator: " "))\"") }
            }
            if o.evenOdd { a.append("fill-rule=\"evenodd\"") }
        }
        switch o.shape {
        case .group(let children):
            out += "\(pad)<g \(a.joined(separator: " "))>\n"
            for c in children { element(c, depth: depth + 1, into: &out) }
            out += "\(pad)</g>\n"
            return
        case .path(let subs):
            a.insert("d=\"\(pathData(subs))\"", at: 1); paint()
            out += "\(pad)<path \(a.joined(separator: " "))/>\n"
        case .rect(let r, let radius):
            a.insert("x=\"\(num(r.minX))\" y=\"\(num(r.minY))\" width=\"\(num(r.width))\" height=\"\(num(r.height))\"", at: 1)
            if radius.width > 0 || radius.height > 0 { a.insert("rx=\"\(num(radius.width))\" ry=\"\(num(radius.height))\"", at: 2) }
            paint()
            out += "\(pad)<rect \(a.joined(separator: " "))/>\n"
        case .ellipse(let r):
            a.insert("cx=\"\(num(r.midX))\" cy=\"\(num(r.midY))\" rx=\"\(num(r.width / 2))\" ry=\"\(num(r.height / 2))\"", at: 1); paint()
            out += "\(pad)<ellipse \(a.joined(separator: " "))/>\n"
        case .line(let p, let q):
            a.insert("x1=\"\(num(p.x))\" y1=\"\(num(p.y))\" x2=\"\(num(q.x))\" y2=\"\(num(q.y))\"", at: 1); paint()
            out += "\(pad)<line \(a.joined(separator: " "))/>\n"
        case .text(let t):
            a.insert("x=\"\(num(t.origin.x))\" y=\"\(num(t.origin.y))\"", at: 1)
            a.append("font-family=\"\(escape(t.fontFamily))\" font-size=\"\(num(t.fontSize))\"")
            if t.bold { a.append("font-weight=\"bold\"") }
            if t.italic { a.append("font-style=\"italic\"") }
            if t.anchor != .start { a.append("text-anchor=\"\(t.anchor.rawValue)\"") }
            paint()
            let lines = t.string.components(separatedBy: "\n")
            if lines.count == 1 {
                out += "\(pad)<text \(a.joined(separator: " "))>\(escape(t.string))</text>\n"
            } else {
                out += "\(pad)<text \(a.joined(separator: " "))>"
                for (i, line) in lines.enumerated() {
                    out += "<tspan x=\"\(num(t.origin.x))\" y=\"\(num(t.origin.y + CGFloat(i) * t.fontSize * 1.2))\">\(escape(line))</tspan>"
                }
                out += "</text>\n"
            }
        case .image(let img, let r):
            a.insert("x=\"\(num(r.minX))\" y=\"\(num(r.minY))\" width=\"\(num(r.width))\" height=\"\(num(r.height))\"", at: 1)
            a.append("preserveAspectRatio=\"none\"")
            a.append("xlink:href=\"data:\(img.mimeType);base64,\(img.data.base64EncodedString())\"")
            out += "\(pad)<image \(a.joined(separator: " "))/>\n"
        }
    }
}
