import AppKit
import Shared
import ImageIO
import PDFKit

/// Converts page 1 of a PDF (or a PDF-compatible Illustrator file) into vector objects by walking its content stream
/// with CGPDFScanner. Paths, fills, strokes, colours, line widths, the CTM and Form XObjects are kept; images in
/// JPEG or 8-bit RGB/grey become embedded images; text comes from PDFKit's text layer as editable text objects
/// (positions and fonts approximate). Clipping, shadings, patterns and blend modes are not reproduced.
enum VectorPDF {
    struct Result {
        var document: VDocument
        var skippedImages = 0
        var clipped = false
    }

    static func importPDF(_ data: Data) -> Result? {
        guard let provider = CGDataProvider(data: data as CFData), let pdf = CGPDFDocument(provider), !pdf.isEncrypted || pdf.unlockWithPassword(""),
              pdf.numberOfPages > 0, let page = pdf.page(at: 1) else { return nil }
        let box = page.getBoxRect(.cropBox)
        let state = ScanState(box: box)
        state.table = makeTable()
        let stream = CGPDFContentStreamCreateWithPage(page)
        let scanner = CGPDFScannerCreate(stream, state.table, Unmanaged.passUnretained(state).toOpaque())
        CGPDFScannerScan(scanner)
        CGPDFScannerRelease(scanner)
        CGPDFContentStreamRelease(stream)

        var objects = state.objects
        objects += texts(data, box: box)
        let artboard = CGRect(origin: .zero, size: box.size)
        var doc = VDocument(artboard: artboard, layers: [.group(L("Layer %d", 1), objects)])
        if objects.isEmpty { doc.layers = [.group(L("Layer %d", 1))] }
        return Result(document: doc, skippedImages: state.skippedImages, clipped: state.clipped)
    }

    /// Text lines from PDFKit's text layer.
    static func texts(_ data: Data, box: CGRect) -> [VObject] {
        guard let doc = PDFDocument(data: data), let page = doc.page(at: 0),
              let all = page.selection(for: page.bounds(for: .cropBox)) else { return [] }
        var out: [VObject] = []
        for line in all.selectionsByLine() {
            let string = (line.string ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            guard !string.isEmpty else { continue }
            let bounds = line.bounds(for: page)
            let attrs = line.attributedString?.length ?? 0 > 0 ? line.attributedString?.attributes(at: 0, effectiveRange: nil) ?? [:] : [:]
            let font = attrs[.font] as? NSFont ?? NSFont.systemFont(ofSize: max(4, bounds.height * 0.8))
            let colour = (attrs[.foregroundColor] as? NSColor).map(VColor.init) ?? .black
            let baseline = bounds.minY - font.descender
            var t = VText(string: string, origin: CGPoint(x: bounds.minX - box.minX, y: box.maxY - baseline))
            t.fontFamily = font.familyName ?? "Helvetica"
            t.fontSize = font.pointSize
            let traits = NSFontManager.shared.traits(of: font)
            t.bold = traits.contains(.boldFontMask)
            t.italic = traits.contains(.italicFontMask)
            out.append(VObject(name: String(string.prefix(32)), shape: .text(t), fill: colour))
        }
        return out
    }

    struct GState {
        var ctm = CGAffineTransform.identity
        var fill = VColor.black
        var stroke = VColor.black
        var fillAlpha: CGFloat = 1
        var strokeAlpha: CGFloat = 1
        var lineWidth: CGFloat = 1
        var cap = CGLineCap.butt
        var join = CGLineJoin.miter
        var dash: [CGFloat] = []
        var fillSpace = ColourSpace.gray
        var strokeSpace = ColourSpace.gray
    }

    enum ColourSpace {
        case gray, rgb, cmyk, tint(Int), pattern, indexed
        var components: Int {
            switch self {
            case .gray, .indexed: return 1
            case .rgb: return 3
            case .cmyk: return 4
            case .tint(let n): return n
            case .pattern: return 0
            }
        }
    }

    final class ScanState {
        let flip: CGAffineTransform
        var gs = GState()
        var stack: [GState] = []
        var path: [VSubpath] = []
        var current = CGPoint.zero
        var objects: [VObject] = []
        var counters: [VKind: Int] = [:]
        var skippedImages = 0
        var clipped = false
        var table: CGPDFOperatorTableRef!
        var depth = 0
        var streams: [CGPDFContentStreamRef] = []

        init(box: CGRect) {
            flip = CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: -box.minX, ty: box.maxY)
        }

        var device: CGAffineTransform { gs.ctm.concatenating(flip) }

        func map(_ p: CGPoint) -> CGPoint { p.applying(device) }

        func name(_ kind: VKind) -> String {
            counters[kind, default: 0] += 1
            return VectorSVG.defaultName(kind, counters[kind]!)
        }

        func move(_ p: CGPoint) { current = p; path.append(VSubpath(nodes: [VNode(map(p))], closed: false)) }

        func ensure() { if path.isEmpty || path[path.count - 1].closed { path.append(VSubpath(nodes: [VNode(map(current))], closed: false)) } }

        func line(_ p: CGPoint) { ensure(); current = p; path[path.count - 1].nodes.append(VNode(map(p))) }

        func curve(_ c1: CGPoint, _ c2: CGPoint, _ p: CGPoint) {
            ensure()
            let k = path.count - 1
            path[k].nodes[path[k].nodes.count - 1].outHandle = map(c1)
            path[k].nodes.append(VNode(map(p), in: map(c2), out: map(p), smooth: false))
            current = p
        }

        func close() {
            guard !path.isEmpty, !path[path.count - 1].closed else { return }
            let k = path.count - 1
            var s = path[k]
            if s.nodes.count > 1, let last = s.nodes.last, last.point.near(s.nodes[0].point, 1e-4) {
                s.nodes[0].inHandle = last.inHandle
                s.nodes.removeLast()
            }
            s.closed = true
            path[k] = s
            if let first = path[k].nodes.first { current = first.point.applying(device.inverted()) }
        }

        func paint(fill: Bool, stroke: Bool, evenOdd: Bool) {
            defer { path = [] }
            let subs = path.filter { !$0.nodes.isEmpty }.map(VGeometry.markSmooth)
            guard !subs.isEmpty, fill || stroke else { return }
            var f = gs.fill; f.a *= gs.fillAlpha
            var s = gs.stroke; s.a *= gs.strokeAlpha
            let width = max(gs.lineWidth, 0) * device.scale
            var o = VObject(name: name(.path), shape: .path(subs), fill: fill ? f : nil, stroke: stroke ? s : nil,
                            strokeWidth: width > 0 ? width : (stroke ? 0.5 : 1))
            o.evenOdd = evenOdd
            o.lineCap = gs.cap
            o.lineJoin = gs.join
            o.dash = gs.dash.map { $0 * device.scale }
            // A single closed four-node polygon aligned with the axes is kept as a rectangle.
            if subs.count == 1, subs[0].closed, subs[0].nodes.count == 4, subs[0].nodes.allSatisfy({ $0.inHandle.near($0.point) && $0.outHandle.near($0.point) }) {
                let p = subs[0].nodes.map(\.point)
                let axis = (abs(p[0].x - p[1].x) < 1e-3 && abs(p[1].y - p[2].y) < 1e-3 && abs(p[2].x - p[3].x) < 1e-3 && abs(p[3].y - p[0].y) < 1e-3)
                    || (abs(p[0].y - p[1].y) < 1e-3 && abs(p[1].x - p[2].x) < 1e-3 && abs(p[2].y - p[3].y) < 1e-3 && abs(p[3].x - p[0].x) < 1e-3)
                if axis {
                    let r = p.reduce(CGRect.null) { $0.union(CGRect(origin: $1, size: .zero)) }
                    o.shape = .rect(r, radius: .zero)
                    counters[.path, default: 1] -= 1
                    o.name = name(.rect)
                }
            }
            objects.append(o)
        }

        func colour(_ values: [CGFloat], _ space: ColourSpace) -> VColor {
            switch space {
            case .gray, .indexed: return VColor(values.first ?? 0, values.first ?? 0, values.first ?? 0)
            case .rgb where values.count >= 3: return VColor(values[0], values[1], values[2])
            case .cmyk where values.count >= 4:
                let k = values[3]
                return VColor((1 - values[0]) * (1 - k), (1 - values[1]) * (1 - k), (1 - values[2]) * (1 - k))
            case .tint:
                let t = values.reduce(0, +) / CGFloat(max(1, values.count))
                return VColor(1 - t, 1 - t, 1 - t)
            default: return VColor(0.5, 0.5, 0.5)
            }
        }
    }

    // MARK: - Operator callbacks

    static func state(_ info: UnsafeMutableRawPointer?) -> ScanState { Unmanaged<ScanState>.fromOpaque(info!).takeUnretainedValue() }

    static func pop(_ s: CGPDFScannerRef) -> CGFloat? {
        var v: CGPDFReal = 0
        return CGPDFScannerPopNumber(s, &v) ? CGFloat(v) : nil
    }

    static func pops(_ s: CGPDFScannerRef, _ n: Int) -> [CGFloat]? {
        var out: [CGFloat] = []
        for _ in 0..<n { guard let v = pop(s) else { return nil }; out.insert(v, at: 0) }
        return out
    }

    /// All operands of a colour operator (numbers in order) and whether one was a pattern name.
    static func operands(_ s: CGPDFScannerRef) -> ([CGFloat], Bool) {
        var values: [CGFloat] = [], pattern = false
        var obj: CGPDFObjectRef?
        while CGPDFScannerPopObject(s, &obj), let o = obj {
            var r: CGPDFReal = 0
            if CGPDFObjectGetValue(o, .real, &r) { values.insert(CGFloat(r), at: 0) }
            else if CGPDFObjectGetType(o) == .name { pattern = true }
        }
        return (values, pattern)
    }

    static func popName(_ s: CGPDFScannerRef) -> String? {
        var p: UnsafePointer<CChar>?
        guard CGPDFScannerPopName(s, &p), let p else { return nil }
        return String(cString: p)
    }

    static func space(named name: String, scanner: CGPDFScannerRef) -> ColourSpace {
        switch name {
        case "DeviceGray", "G", "CalGray": return .gray
        case "DeviceRGB", "RGB", "CalRGB": return .rgb
        case "DeviceCMYK", "CMYK": return .cmyk
        case "Pattern": return .pattern
        default: break
        }
        let cs = CGPDFScannerGetContentStream(scanner)
        guard let obj = CGPDFContentStreamGetResource(cs, "ColorSpace", name) else { return .gray }
        var array: CGPDFArrayRef?
        guard CGPDFObjectGetValue(obj, .array, &array), let array else {
            var n: UnsafePointer<CChar>?
            if CGPDFObjectGetValue(obj, .name, &n), let n { return space(named: String(cString: n), scanner: scanner) }
            return .gray
        }
        var family: UnsafePointer<CChar>?
        guard CGPDFArrayGetName(array, 0, &family), let family else { return .gray }
        switch String(cString: family) {
        case "ICCBased":
            var stream: CGPDFStreamRef?
            if CGPDFArrayGetStream(array, 1, &stream), let stream, let dict = CGPDFStreamGetDictionary(stream) {
                var n: CGPDFInteger = 3
                CGPDFDictionaryGetInteger(dict, "N", &n)
                return n == 1 ? .gray : n == 4 ? .cmyk : .rgb
            }
            return .rgb
        case "CalRGB", "Lab": return .rgb
        case "CalGray": return .gray
        case "Separation": return .tint(1)
        case "DeviceN":
            var names: CGPDFArrayRef?
            if CGPDFArrayGetArray(array, 1, &names), let names { return .tint(max(1, CGPDFArrayGetCount(names))) }
            return .tint(1)
        case "Indexed": return .indexed
        case "Pattern": return .pattern
        default: return .gray
        }
    }

    // Swift closures passed as C callbacks cannot capture context; the scanner's info pointer carries the state.
    static func makeTable() -> CGPDFOperatorTableRef {
        let t = CGPDFOperatorTableCreate()!
        CGPDFOperatorTableSetCallback(t, "q") { _, info in let st = VectorPDF.state(info); st.stack.append(st.gs) }
        CGPDFOperatorTableSetCallback(t, "Q") { _, info in let st = VectorPDF.state(info); if let g = st.stack.popLast() { st.gs = g } }
        CGPDFOperatorTableSetCallback(t, "cm") { s, info in
            guard let v = VectorPDF.pops(s, 6) else { return }
            let st = VectorPDF.state(info)
            st.gs.ctm = CGAffineTransform(a: v[0], b: v[1], c: v[2], d: v[3], tx: v[4], ty: v[5]).concatenating(st.gs.ctm)
        }
        CGPDFOperatorTableSetCallback(t, "w") { s, info in if let v = VectorPDF.pop(s) { VectorPDF.state(info).gs.lineWidth = v } }
        CGPDFOperatorTableSetCallback(t, "J") { s, info in
            if let v = VectorPDF.pop(s) { VectorPDF.state(info).gs.cap = v == 1 ? .round : v == 2 ? .square : .butt }
        }
        CGPDFOperatorTableSetCallback(t, "j") { s, info in
            if let v = VectorPDF.pop(s) { VectorPDF.state(info).gs.join = v == 1 ? .round : v == 2 ? .bevel : .miter }
        }
        CGPDFOperatorTableSetCallback(t, "d") { s, info in
            _ = VectorPDF.pop(s)
            var array: CGPDFArrayRef?
            guard CGPDFScannerPopArray(s, &array), let array else { return }
            var dash: [CGFloat] = []
            for i in 0..<CGPDFArrayGetCount(array) { var v: CGPDFReal = 0; if CGPDFArrayGetNumber(array, i, &v) { dash.append(CGFloat(v)) } }
            VectorPDF.state(info).gs.dash = dash.allSatisfy { $0 == 0 } ? [] : dash
        }
        CGPDFOperatorTableSetCallback(t, "m") { s, info in if let v = VectorPDF.pops(s, 2) { VectorPDF.state(info).move(CGPoint(x: v[0], y: v[1])) } }
        CGPDFOperatorTableSetCallback(t, "l") { s, info in if let v = VectorPDF.pops(s, 2) { VectorPDF.state(info).line(CGPoint(x: v[0], y: v[1])) } }
        CGPDFOperatorTableSetCallback(t, "c") { s, info in
            guard let v = VectorPDF.pops(s, 6) else { return }
            VectorPDF.state(info).curve(CGPoint(x: v[0], y: v[1]), CGPoint(x: v[2], y: v[3]), CGPoint(x: v[4], y: v[5]))
        }
        CGPDFOperatorTableSetCallback(t, "v") { s, info in
            guard let v = VectorPDF.pops(s, 4) else { return }
            let st = VectorPDF.state(info)
            st.curve(st.current, CGPoint(x: v[0], y: v[1]), CGPoint(x: v[2], y: v[3]))
        }
        CGPDFOperatorTableSetCallback(t, "y") { s, info in
            guard let v = VectorPDF.pops(s, 4) else { return }
            let p = CGPoint(x: v[2], y: v[3])
            VectorPDF.state(info).curve(CGPoint(x: v[0], y: v[1]), p, p)
        }
        CGPDFOperatorTableSetCallback(t, "h") { _, info in VectorPDF.state(info).close() }
        CGPDFOperatorTableSetCallback(t, "re") { s, info in
            guard let v = VectorPDF.pops(s, 4) else { return }
            let st = VectorPDF.state(info)
            st.move(CGPoint(x: v[0], y: v[1]))
            st.line(CGPoint(x: v[0] + v[2], y: v[1]))
            st.line(CGPoint(x: v[0] + v[2], y: v[1] + v[3]))
            st.line(CGPoint(x: v[0], y: v[1] + v[3]))
            st.close()
        }
        CGPDFOperatorTableSetCallback(t, "f") { _, info in VectorPDF.state(info).paint(fill: true, stroke: false, evenOdd: false) }
        CGPDFOperatorTableSetCallback(t, "F") { _, info in VectorPDF.state(info).paint(fill: true, stroke: false, evenOdd: false) }
        CGPDFOperatorTableSetCallback(t, "f*") { _, info in VectorPDF.state(info).paint(fill: true, stroke: false, evenOdd: true) }
        CGPDFOperatorTableSetCallback(t, "S") { _, info in VectorPDF.state(info).paint(fill: false, stroke: true, evenOdd: false) }
        CGPDFOperatorTableSetCallback(t, "s") { _, info in let st = VectorPDF.state(info); st.close(); st.paint(fill: false, stroke: true, evenOdd: false) }
        CGPDFOperatorTableSetCallback(t, "B") { _, info in VectorPDF.state(info).paint(fill: true, stroke: true, evenOdd: false) }
        CGPDFOperatorTableSetCallback(t, "B*") { _, info in VectorPDF.state(info).paint(fill: true, stroke: true, evenOdd: true) }
        CGPDFOperatorTableSetCallback(t, "b") { _, info in let st = VectorPDF.state(info); st.close(); st.paint(fill: true, stroke: true, evenOdd: false) }
        CGPDFOperatorTableSetCallback(t, "b*") { _, info in let st = VectorPDF.state(info); st.close(); st.paint(fill: true, stroke: true, evenOdd: true) }
        CGPDFOperatorTableSetCallback(t, "n") { _, info in VectorPDF.state(info).path = [] }
        CGPDFOperatorTableSetCallback(t, "W") { _, info in VectorPDF.state(info).clipped = true }
        CGPDFOperatorTableSetCallback(t, "W*") { _, info in VectorPDF.state(info).clipped = true }
        CGPDFOperatorTableSetCallback(t, "g") { s, info in if let v = VectorPDF.pops(s, 1) { let st = VectorPDF.state(info); st.gs.fillSpace = .gray; st.gs.fill = st.colour(v, .gray) } }
        CGPDFOperatorTableSetCallback(t, "G") { s, info in if let v = VectorPDF.pops(s, 1) { let st = VectorPDF.state(info); st.gs.strokeSpace = .gray; st.gs.stroke = st.colour(v, .gray) } }
        CGPDFOperatorTableSetCallback(t, "rg") { s, info in if let v = VectorPDF.pops(s, 3) { let st = VectorPDF.state(info); st.gs.fillSpace = .rgb; st.gs.fill = st.colour(v, .rgb) } }
        CGPDFOperatorTableSetCallback(t, "RG") { s, info in if let v = VectorPDF.pops(s, 3) { let st = VectorPDF.state(info); st.gs.strokeSpace = .rgb; st.gs.stroke = st.colour(v, .rgb) } }
        CGPDFOperatorTableSetCallback(t, "k") { s, info in if let v = VectorPDF.pops(s, 4) { let st = VectorPDF.state(info); st.gs.fillSpace = .cmyk; st.gs.fill = st.colour(v, .cmyk) } }
        CGPDFOperatorTableSetCallback(t, "K") { s, info in if let v = VectorPDF.pops(s, 4) { let st = VectorPDF.state(info); st.gs.strokeSpace = .cmyk; st.gs.stroke = st.colour(v, .cmyk) } }
        CGPDFOperatorTableSetCallback(t, "cs") { s, info in
            guard let n = VectorPDF.popName(s) else { return }
            let st = VectorPDF.state(info)
            st.gs.fillSpace = VectorPDF.space(named: n, scanner: s)
            st.gs.fill = st.colour(Array(repeating: 0, count: st.gs.fillSpace.components), st.gs.fillSpace)
        }
        CGPDFOperatorTableSetCallback(t, "CS") { s, info in
            guard let n = VectorPDF.popName(s) else { return }
            let st = VectorPDF.state(info)
            st.gs.strokeSpace = VectorPDF.space(named: n, scanner: s)
            st.gs.stroke = st.colour(Array(repeating: 0, count: st.gs.strokeSpace.components), st.gs.strokeSpace)
        }
        let fillColour: CGPDFOperatorCallback = { s, info in
            let st = VectorPDF.state(info)
            let (v, pattern) = VectorPDF.operands(s)
            st.gs.fill = pattern ? VColor(0.5, 0.5, 0.5) : st.colour(v, st.gs.fillSpace)
        }
        let strokeColour: CGPDFOperatorCallback = { s, info in
            let st = VectorPDF.state(info)
            let (v, pattern) = VectorPDF.operands(s)
            st.gs.stroke = pattern ? VColor(0.5, 0.5, 0.5) : st.colour(v, st.gs.strokeSpace)
        }
        CGPDFOperatorTableSetCallback(t, "sc", fillColour)
        CGPDFOperatorTableSetCallback(t, "scn", fillColour)
        CGPDFOperatorTableSetCallback(t, "SC", strokeColour)
        CGPDFOperatorTableSetCallback(t, "SCN", strokeColour)
        CGPDFOperatorTableSetCallback(t, "gs") { s, info in
            guard let n = VectorPDF.popName(s), let obj = CGPDFContentStreamGetResource(CGPDFScannerGetContentStream(s), "ExtGState", n) else { return }
            var dict: CGPDFDictionaryRef?
            guard CGPDFObjectGetValue(obj, .dictionary, &dict), let dict else { return }
            let st = VectorPDF.state(info)
            var v: CGPDFReal = 0
            if CGPDFDictionaryGetNumber(dict, "ca", &v) { st.gs.fillAlpha = CGFloat(v) }
            if CGPDFDictionaryGetNumber(dict, "CA", &v) { st.gs.strokeAlpha = CGFloat(v) }
            if CGPDFDictionaryGetNumber(dict, "LW", &v) { st.gs.lineWidth = CGFloat(v) }
        }
        CGPDFOperatorTableSetCallback(t, "Do") { s, info in
            guard let n = VectorPDF.popName(s), let obj = CGPDFContentStreamGetResource(CGPDFScannerGetContentStream(s), "XObject", n) else { return }
            VectorPDF.xobject(obj, scanner: s, state: VectorPDF.state(info))
        }
        return t
    }

    static func xobject(_ obj: CGPDFObjectRef, scanner: CGPDFScannerRef, state st: ScanState) {
        var stream: CGPDFStreamRef?
        guard CGPDFObjectGetValue(obj, .stream, &stream), let stream, let dict = CGPDFStreamGetDictionary(stream) else { return }
        var subtype: UnsafePointer<CChar>?
        CGPDFDictionaryGetName(dict, "Subtype", &subtype)
        let kind = subtype.map { String(cString: $0) } ?? ""
        if kind == "Form" {
            guard st.depth < 8 else { return }
            st.depth += 1
            st.stack.append(st.gs)
            var matrix: CGPDFArrayRef?
            if CGPDFDictionaryGetArray(dict, "Matrix", &matrix), let matrix, CGPDFArrayGetCount(matrix) == 6 {
                var m: [CGFloat] = []
                for i in 0..<6 { var v: CGPDFReal = 0; CGPDFArrayGetNumber(matrix, i, &v); m.append(CGFloat(v)) }
                st.gs.ctm = CGAffineTransform(a: m[0], b: m[1], c: m[2], d: m[3], tx: m[4], ty: m[5]).concatenating(st.gs.ctm)
            }
            var resources: CGPDFDictionaryRef?
            CGPDFDictionaryGetDictionary(dict, "Resources", &resources)
            let parent = CGPDFScannerGetContentStream(scanner)
            let inner = CGPDFContentStreamCreateWithStream(stream, resources ?? dict, parent)
            let sub = CGPDFScannerCreate(inner, st.table, Unmanaged.passUnretained(st).toOpaque())
            CGPDFScannerScan(sub)
            CGPDFScannerRelease(sub)
            CGPDFContentStreamRelease(inner)
            if let g = st.stack.popLast() { st.gs = g }
            st.depth -= 1
            return
        }
        guard kind == "Image" else { return }
        guard let image = decodeImage(stream, dict: dict), let data = VImageData(image: image) else { st.skippedImages += 1; return }
        let w = CGFloat(image.width), h = CGFloat(image.height)
        // Image space: unit square, first row at the top. Local: pixels, y down.
        let local = CGAffineTransform(a: 1 / w, b: 0, c: 0, d: -1 / h, tx: 0, ty: 1)
        var o = VObject(name: st.name(.image), shape: .image(data, CGRect(x: 0, y: 0, width: w, height: h)))
        o.transform = local.concatenating(st.device)
        o.opacity = st.gs.fillAlpha
        st.objects.append(o)
    }

    static func decodeImage(_ stream: CGPDFStreamRef, dict: CGPDFDictionaryRef) -> CGImage? {
        var format = CGPDFDataFormat.raw
        guard let data = CGPDFStreamCopyData(stream, &format) as Data? else { return nil }
        if format == .jpegEncoded || format == .JPEG2000 {
            guard let src = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
            return CGImageSourceCreateImageAtIndex(src, 0, nil)
        }
        var w: CGPDFInteger = 0, h: CGPDFInteger = 0, bpc: CGPDFInteger = 8
        guard CGPDFDictionaryGetInteger(dict, "Width", &w), CGPDFDictionaryGetInteger(dict, "Height", &h), w > 0, h > 0, w * h < 100_000_000 else { return nil }
        CGPDFDictionaryGetInteger(dict, "BitsPerComponent", &bpc)
        guard bpc == 8 else { return nil }
        var components = 0
        var name: UnsafePointer<CChar>?
        var array: CGPDFArrayRef?
        if CGPDFDictionaryGetName(dict, "ColorSpace", &name), let name {
            switch String(cString: name) {
            case "DeviceGray", "CalGray": components = 1
            case "DeviceRGB", "CalRGB": components = 3
            default: components = 0
            }
        } else if CGPDFDictionaryGetArray(dict, "ColorSpace", &array), let array {
            var family: UnsafePointer<CChar>?
            if CGPDFArrayGetName(array, 0, &family), let family, String(cString: family) == "ICCBased" {
                var s: CGPDFStreamRef?
                if CGPDFArrayGetStream(array, 1, &s), let s, let d = CGPDFStreamGetDictionary(s) {
                    var n: CGPDFInteger = 3
                    CGPDFDictionaryGetInteger(d, "N", &n)
                    components = n == 1 || n == 3 ? n : 0
                }
            }
        }
        guard components > 0, data.count >= w * h * components, let provider = CGDataProvider(data: data as CFData) else { return nil }
        let space = components == 1 ? CGColorSpaceCreateDeviceGray() : CGColorSpace(name: CGColorSpace.sRGB)!
        return CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 8 * components, bytesPerRow: w * components, space: space,
                       bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.none.rawValue), provider: provider, decode: nil,
                       shouldInterpolate: true, intent: .defaultIntent)
    }

    // MARK: - Illustrator and EPS

    /// Whether data looks like a PDF (a PDF-compatible Illustrator file starts with or contains `%PDF`).
    static func pdfData(fromIllustrator data: Data) -> Data? {
        let head = data.prefix(1024)
        if let r = head.range(of: Data("%PDF".utf8)) {
            let pdf = data.subdata(in: r.lowerBound..<data.endIndex)
            if let provider = CGDataProvider(data: pdf as CFData), CGPDFDocument(provider)?.numberOfPages ?? 0 > 0 { return pdf }
        }
        return nil
    }

    /// The TIFF preview of an EPS with a DOS binary header (C5 D0 D3 C6), if any.
    static func epsPreview(_ data: Data) -> CGImage? {
        let bytes = [UInt8](data.prefix(30))
        guard bytes.count >= 30, bytes[0] == 0xC5, bytes[1] == 0xD0, bytes[2] == 0xD3, bytes[3] == 0xC6 else { return nil }
        func u32(_ i: Int) -> Int { Int(bytes[i]) | Int(bytes[i + 1]) << 8 | Int(bytes[i + 2]) << 16 | Int(bytes[i + 3]) << 24 }
        let offset = u32(20), length = u32(24)
        guard length > 0, offset >= 30, offset + length <= data.count else { return nil }
        let tiff = data.subdata(in: data.startIndex + offset..<data.startIndex + offset + length)
        guard let src = CGImageSourceCreateWithData(tiff as CFData, nil) else { return nil }
        return CGImageSourceCreateImageAtIndex(src, 0, nil)
    }
}
