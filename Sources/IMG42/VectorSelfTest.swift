import AppKit
import Shared
import ImageIO
import UniformTypeIdentifiers

/// Deterministic checks of the vector editor's model: SVG round trip, PDF content-stream import, Illustrator/EPS
/// detection, export, arrangement and undo of a pen path driven through the canvas.
enum VectorSelfTest {
    static let sampleSVG = """
    <?xml version="1.0"?>
    <svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="400" height="300" viewBox="0 0 400 300">
      <style>.warm { fill: #f80; stroke: rgb(0, 0, 255); stroke-width: 4 } #named { fill: teal }</style>
      <defs><linearGradient id="grad"><stop offset="0" stop-color="#123456"/><stop offset="1" stop-color="white"/></linearGradient>
        <rect id="proto" width="10" height="10" fill="purple"/></defs>
      <g id="Background">
        <rect x="10" y="20" width="100" height="50" rx="8" fill="#0f0" opacity="0.5"/>
        <circle id="named" cx="200" cy="150" r="40"/>
        <ellipse cx="300" cy="80" rx="30" ry="20" fill="none" stroke="red" stroke-width="2"/>
        <line x1="0" y1="0" x2="50" y2="50" stroke="black"/>
        <polygon points="10,290 60,240 110,290" class="warm"/>
        <polyline points="150,290 170,250 190,290" fill="none" stroke="#333"/>
      </g>
      <g data-name="Art" transform="translate(50 10) rotate(90) scale(2)" style="fill: rgb(10%, 20%, 30%); fill-opacity: 0.5">
        <path id="curvy" d="M10 50 A 40 40 0 1 1 90 50 a40,40 0 1,1 -80,0 Z m 0 100 c 10 -20 30 -20 40 0 s 30 20 40 0 q 10 -20 20 0 t 20 0 h 10 v 10 H 10 L 10 150 z"/>
        <path d="M0 0L5 5 10 0Z" fill="url(#grad)" fill-rule="evenodd"/>
        <use xlink:href="#proto" x="5" y="7"/>
        <text x="20" y="40" font-family="Helvetica" font-size="24" font-weight="bold" fill="navy">Hello <tspan>world &amp; more</tspan></text>
      </g>
      <image x="300" y="200" width="20" height="10" xlink:href="data:image/png;base64,PNGDATA"/>
    </svg>
    """

    static func run() -> Int {
        var count = 0, failures = 0
        func check(_ condition: Bool, _ name: String) {
            count += 1
            if !condition { failures += 1 }
            print(condition ? "PASS" : "FAIL", "IMG vector:", name)
        }
        func near(_ a: CGFloat, _ b: CGFloat, _ eps: CGFloat = 0.01) -> Bool { abs(a - b) <= eps }
        func near(_ a: CGRect, _ b: CGRect, _ eps: CGFloat = 0.05) -> Bool {
            near(a.minX, b.minX, eps) && near(a.minY, b.minY, eps) && near(a.width, b.width, eps) && near(a.height, b.height, eps)
        }

        // MARK: SVG parsing
        let png = pngBase64(width: 4, height: 2)
        let svgText = sampleSVG.replacingOccurrences(of: "PNGDATA", with: png)
        guard let doc = try? VectorSVG.read(Data(svgText.utf8)) else { check(false, "sample SVG parses"); return 1 }
        check(doc.artboard == CGRect(x: 0, y: 0, width: 400, height: 300), "viewBox becomes the artboard")
        check(doc.layers.count == 3 && doc.layers[0].name == "Background" && doc.layers[1].name == "Art",
              "top-level groups become layers, loose elements a layer of their own")
        let bg = doc.layers[0].children
        check(bg.map(\.kind) == [.rect, .ellipse, .ellipse, .line, .path, .path], "basic shapes map to model kinds")
        if case .rect(let r, let radius) = bg[0].shape { check(r == CGRect(x: 10, y: 20, width: 100, height: 50) && radius.width == 8, "rect geometry and corner radius") }
        check(bg[0].fill?.close(to: VColor(0, 1, 0)) == true && near(bg[0].opacity, 0.5), "short hex colour and opacity")
        check(bg[1].fill?.close(to: VColor(0, 128.0 / 255, 128.0 / 255)) == true, "CSS id rule with a named colour")
        check(bg[2].fill == nil && bg[2].stroke?.close(to: VColor(1, 0, 0)) == true && bg[2].strokeWidth == 2, "fill none, named stroke, width")
        check(bg[3].fill == nil && bg[3].stroke != nil, "a line is stroke-only")
        check(bg[4].fill?.close(to: VColor(1, 136.0 / 255, 0)) == true && bg[4].stroke?.close(to: VColor(0, 0, 1)) == true && bg[4].strokeWidth == 4,
              "CSS class rule with hex and rgb() colours")
        if case .path(let subs) = bg[4].shape { check(subs.count == 1 && subs[0].closed && subs[0].nodes.count == 3, "polygon is a closed path") }
        if case .path(let subs) = bg[5].shape { check(subs.count == 1 && !subs[0].closed && subs[0].nodes.count == 3, "polyline is an open path") }

        let art = doc.layers[1]
        let expected = CGAffineTransform(translationX: 50, y: 10).concatenating(.identity)
        _ = expected
        let t = art.transform
        // translate(50 10) rotate(90) scale(2): point (1, 0) → scale (2, 0) → rotate (0, 2) → translate (50, 12).
        let mapped = CGPoint(x: 1, y: 0).applying(t)
        check(near(mapped.x, 50) && near(mapped.y, 12), "transform list composes right to left")
        let curvy = art.children[0]
        check(curvy.fill?.close(to: VColor(0.1, 0.2, 0.3, 0.5), tolerance: 0.01) == true, "inherited style attribute: rgb() percentages and fill-opacity")
        if case .path(let subs) = curvy.shape {
            check(subs.count == 2, "path data with two subpaths")
            let circle = VGeometry.cgPath([subs[0]]).boundingBoxOfPath
            check(near(circle, CGRect(x: 10, y: 10, width: 80, height: 80), 0.05), "absolute and relative arcs convert to a circle of cubics")
            check(subs[0].closed && subs[0].nodes.allSatisfy(\.smooth), "arc nodes are smooth and the path is closed")
            check(subs[1].closed && subs[1].nodes.count >= 8, "c/s/q/t/h/v/H/L commands parsed")
        } else { check(false, "curvy path parsed as path") }
        check(art.children[1].evenOdd && art.children[1].fill?.close(to: VColor(0x12 / 255.0, 0x34 / 255.0, 0x56 / 255.0, 0.5)) == true,
              "gradient fill falls back to its first stop; evenodd rule kept")
        let use = art.children[2]
        check(use.isGroup && use.transform.tx == 5 && use.transform.ty == 7 && use.children.first?.kind == .rect, "use element instantiates its target")
        if case .text(let text) = art.children[3].shape {
            check(text.string == "Hello world & more" && text.bold && text.fontSize == 24 && text.origin == CGPoint(x: 20, y: 40),
                  "text with tspan, entity, weight and size")
            check(art.children[3].fill?.close(to: VColor(0, 0, 128.0 / 255, 0.5)) == true, "text fill colour with inherited fill-opacity")
        } else { check(false, "text parsed") }
        let image = doc.layers[2].children.first
        if case .image(let data, let r)? = image?.shape {
            check(data.image?.width == 4 && r == CGRect(x: 300, y: 200, width: 20, height: 10), "embedded data-URI image decoded")
        } else { check(false, "image parsed") }

        // MARK: SVG round trip
        let written = VectorSVG.write(doc)
        if let again = try? VectorSVG.read(written) {
            check(signature(again) == signature(doc), "write → read keeps structure, kinds, names, colours and geometry")
            check(VectorSVG.write(again) == written, "a second write is byte-identical")
            check(near(again.layers[1].children[0].boundsInParent, doc.layers[1].children[0].boundsInParent, 0.01), "path geometry survives")
            let ws = again.layers[1].transform
            check(near(ws.a, t.a, 1e-3) && near(ws.b, t.b, 1e-3) && near(ws.tx, t.tx, 1e-3), "transform written as a matrix")
        } else { check(false, "written SVG reads back") }
        check(String(decoding: written, as: UTF8.self).contains("width=\"400\" height=\"300\" viewBox=\"0 0 400 300\""), "root size and viewBox written")
        check((try? VectorSVG.read(Data("<html/>".utf8))) == nil, "non-SVG XML is rejected")
        let units = try? VectorSVG.read(Data("<svg xmlns='http://www.w3.org/2000/svg' width='10mm' height='1in'><rect width='5' height='5'/></svg>".utf8))
        check(units.map { near($0.artboard.width, 37.795, 0.01) && near($0.artboard.height, 96) } == true, "physical units without a viewBox")
        if let units { check(String(decoding: VectorSVG.write(units), as: UTF8.self).contains("width=\"10mm\""), "original physical size kept on save") }

        // MARK: PDF import
        let pdf = samplePDF()
        if let result = VectorPDF.importPDF(pdf) {
            let objects = result.document.layers.flatMap(\.children)
            let shapes = objects.filter { $0.kind != .text }
            check(result.document.artboard.size == CGSize(width: 300, height: 200), "page size becomes the artboard")
            check(shapes.count == 4, "content stream yields rectangle, curve, ellipse and image (\(shapes.count))")
            if shapes.count == 4 {
                check(shapes[0].kind == .rect && near(shapes[0].boundsInParent, CGRect(x: 10, y: 140, width: 100, height: 50)), "rectangle flipped to top-left origin")
                check(shapes[0].fill?.close(to: VColor(1, 0, 0)) == true && shapes[0].stroke == nil, "rg fill colour")
                check(shapes[1].fill == nil && shapes[1].stroke?.close(to: VColor(0, 0, 1)) == true && near(shapes[1].strokeWidth, 6), "stroke colour and CTM-scaled width")
                if case .path(let subs) = shapes[1].shape { check(subs.first?.nodes.count == 2 && !(subs.first?.nodes[0].outHandle.near(subs[0].nodes[0].point) ?? true), "curve keeps its handles") }
                check(near(shapes[2].boundsInParent, CGRect(x: 150, y: 20, width: 100, height: 60), 0.1), "ellipse from four cubics")
                check(shapes[2].fill.map { $0.close(to: VColor(0, 0.5, 0, 0.5), tolerance: 0.02) } == true, "ExtGState alpha on fill colour")
                check(shapes[3].kind == .image && near(shapes[3].boundsInParent, CGRect(x: 200, y: 120, width: 40, height: 20), 0.1), "image placed by its CTM")
            }
            check(objects.contains { if case .text(let t) = $0.shape { return t.string.contains("Vector") }; return false }, "text recovered from the text layer")
            let svg = VectorSVG.write(result.document)
            check((try? VectorSVG.read(svg)).map { $0.allObjects.count == result.document.allObjects.count } == true, "imported PDF saves as SVG")
        } else { check(false, "generated PDF imports") }
        check(VectorPDF.pdfData(fromIllustrator: pdf) != nil, "PDF-compatible Illustrator data recognised")
        check(VectorPDF.pdfData(fromIllustrator: Data("%!PS-Adobe-3.0\n%%Creator: Adobe Illustrator\n".utf8)) == nil, "PostScript-only Illustrator data refused")
        if case .failure = VectorWindowController.load(Data("%!PS-Adobe-3.0\n".utf8), extension: "ai") { check(true, "AI without PDF compatibility explains itself") }
        else { check(false, "AI without PDF compatibility explains itself") }

        // MARK: EPS preview
        let tiff = tiffData(width: 6, height: 3)
        var eps = Data([0xC5, 0xD0, 0xD3, 0xC6])
        func le(_ v: Int) -> [UInt8] { [UInt8(v & 0xFF), UInt8(v >> 8 & 0xFF), UInt8(v >> 16 & 0xFF), UInt8(v >> 24 & 0xFF)] }
        let ps = Data("%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 6 3\n".utf8)
        eps.append(contentsOf: le(30) + le(ps.count) + le(0) + le(0) + le(30 + ps.count) + le(tiff.count) + [0xFF, 0xFF])
        eps.append(ps); eps.append(tiff)
        check(VectorPDF.epsPreview(eps)?.width == 6, "EPS DOS header TIFF preview extracted")
        check(VectorPDF.epsPreview(ps) == nil, "EPS without preview has none")
        if case .failure = VectorWindowController.load(ps, extension: "eps") { check(true, "EPS without preview explains itself") } else { check(false, "EPS without preview explains itself") }
        if case .success(let l) = VectorWindowController.load(eps, extension: "eps") { check(l.readOnly && l.document.artboard.size == CGSize(width: 6, height: 3), "EPS preview opens read-only") }
        else { check(false, "EPS preview opens read-only") }

        // MARK: Export
        var red = VDocument.blank(size: CGSize(width: 40, height: 20))
        red.layers[0].children = [VObject(name: "r", shape: .rect(CGRect(x: 0, y: 0, width: 20, height: 20), radius: .zero), fill: VColor(1, 0, 0))]
        if let image = VRender.raster(red, scale: 2, transparent: true) {
            check(image.width == 80 && image.height == 40, "raster export honours scale")
            check(ImageFileSelfTest.sample(image, x: 10, y: 10) == [255, 0, 0, 255] && ImageFileSelfTest.sample(image, x: 70, y: 10)[3] == 0,
                  "raster export: left half red, right half transparent")
        } else { check(false, "raster export") }
        if let opaque = VRender.raster(red, scale: 1, transparent: false) { check(ImageFileSelfTest.sample(opaque, x: 30, y: 10) == [255, 255, 255, 255], "opaque export on white") }
        if let data = VRender.pdfData(red), let back = VectorPDF.importPDF(data) {
            let o = back.document.layers.flatMap(\.children)
            check(o.count == 1 && near(o[0].boundsInParent, CGRect(x: 0, y: 0, width: 20, height: 20)), "PDF export re-imports with the same geometry")
        } else { check(false, "PDF export") }
        check(VRender.raster(VDocument.blank(size: CGSize(width: 50_000, height: 50_000)), scale: 3, transparent: true) == nil, "oversized raster refused")
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("IMG42-vector-" + UUID().uuidString)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        for format in VectorWindowController.SaveFormat.available {
            let url = folder.appendingPathComponent("out." + (format.type.preferredFilenameExtension ?? "bin"))
            do {
                try VectorWindowController.export(red, format: format, scale: 2, transparent: true, to: url)
                check(((try? Data(contentsOf: url))?.count ?? 0) > 0, "Save As \(format.title) writes a file")
            } catch { check(false, "Save As \(format.title) writes a file") }
        }
        let svgURL = folder.appendingPathComponent("doc.svg")
        try? VectorSVG.write(doc).write(to: svgURL)
        if case .success(let l) = VectorWindowController.load(svgURL) { check(!l.readOnly && signature(l.document) == signature(doc), "SVG file opens editable") }
        else { check(false, "SVG file opens editable") }
        check(VectorWindowController.canEdit(URL(fileURLWithPath: "/x/a.AI")) && !VectorWindowController.canEdit(URL(fileURLWithPath: "/x/a.png")), "canEdit by extension")

        // MARK: Controller: pen, undo, arrange
        _ = NSApplication.shared
        let undo = UndoManager()
        undo.groupsByEvent = false
        let c = VectorWindowController(document: .blank(), url: nil, readOnly: false, undoManager: undo)
        let original = c.doc
        c.setTool(.pen)
        let canvas = c.canvas
        canvas.begin(at: CGPoint(x: 100, y: 100)); canvas.ended(at: CGPoint(x: 100, y: 100))
        canvas.begin(at: CGPoint(x: 200, y: 100)); canvas.dragged(to: CGPoint(x: 250, y: 150)); canvas.ended(at: CGPoint(x: 250, y: 150))
        canvas.begin(at: CGPoint(x: 200, y: 200)); canvas.ended(at: CGPoint(x: 200, y: 200))
        canvas.begin(at: CGPoint(x: 101, y: 101)); canvas.ended(at: CGPoint(x: 101, y: 101))
        let penDoc = c.doc
        let pen = penDoc.layers[0].children.first
        if case .path(let subs)? = pen?.shape {
            check(subs.count == 1 && subs[0].nodes.count == 3 && subs[0].closed, "pen: three clicks and a click on the first node close the path")
            check(subs[0].nodes[1].smooth && subs[0].nodes[1].outHandle == CGPoint(x: 250, y: 150) && subs[0].nodes[1].inHandle == CGPoint(x: 150, y: 50),
                  "pen: dragging makes a smooth node with mirrored handles")
            check(!subs[0].nodes[0].smooth && !subs[0].nodes[2].smooth, "pen: clicks make corner nodes")
        } else { check(false, "pen creates a path") }
        check(canvas.penObject == nil, "closing ends the pen path")
        var steps = 0
        while undo.canUndo, steps < 20 { undo.undo(); steps += 1 }
        check(steps == 4 && c.doc == original, "undo removes the pen path step by step (\(steps) steps)")
        while undo.canRedo { undo.redo() }
        check(c.doc == penDoc, "redo restores the closed pen path")
        // Return finishes an open path; a lone node is discarded.
        canvas.begin(at: CGPoint(x: 400, y: 400)); canvas.ended(at: CGPoint(x: 400, y: 400))
        canvas.finishPen()
        check(c.doc == penDoc, "a single pen click leaves nothing behind")

        // Shapes, move with the select tool, group/ungroup keep positions.
        c.setTool(.rect)
        canvas.begin(at: CGPoint(x: 500, y: 500)); canvas.dragged(to: CGPoint(x: 600, y: 560)); canvas.ended(at: CGPoint(x: 600, y: 560))
        c.setTool(.ellipse)
        canvas.begin(at: CGPoint(x: 700, y: 500), shift: true); canvas.dragged(to: CGPoint(x: 760, y: 530), shift: true); canvas.ended(at: CGPoint(x: 760, y: 530))
        let shapes = c.doc.layers[0].children
        check(shapes.count == 3 && shapes[1].kind == .rect && near(shapes[1].boundsInParent, CGRect(x: 500, y: 500, width: 100, height: 60)), "rectangle tool draws its rectangle")
        check(shapes.count == 3 && near(shapes[2].boundsInParent, CGRect(x: 700, y: 500, width: 60, height: 60)), "⇧ constrains the ellipse to a circle")
        c.setTool(.select)
        canvas.begin(at: CGPoint(x: 550, y: 530)); canvas.dragged(to: CGPoint(x: 560, y: 540)); canvas.ended(at: CGPoint(x: 560, y: 540))
        check(near(c.doc.worldBounds(at: [0, 1]), CGRect(x: 510, y: 510, width: 100, height: 60)), "select tool moves the object under the pointer")
        // Resize from the bottom-right handle with ⇧ (uniform).
        canvas.begin(at: CGPoint(x: 610, y: 570)); canvas.dragged(to: CGPoint(x: 710, y: 570), shift: true); canvas.ended(at: CGPoint(x: 710, y: 570))
        check(near(c.doc.worldBounds(at: [0, 1]), CGRect(x: 510, y: 510, width: 200, height: 120), 0.1), "⇧ resize scales uniformly from the opposite corner")
        c.selectAll(nil)
        let before = c.doc.layers[0].children.indices.map { c.doc.worldBounds(at: [0, $0]) }
        c.group()
        check(c.doc.layers[0].children.count == 1 && c.doc.layers[0].children[0].children.count == 3, "group collects the selection")
        c.selection = [c.doc.layers[0].children[0].id]
        c.arrange(1)
        c.ungroup()
        let after = c.doc.layers[0].children.indices.map { c.doc.worldBounds(at: [0, $0]) }
        check(after.count == 3 && zip(before, after).allSatisfy { near($0, $1, 0.01) }, "ungroup restores members in place")
        c.selection = [c.doc.layers[0].children[0].id]
        c.arrange(1)
        check(c.doc.layers[0].children[1].kind == .path, "bring forward swaps with the next sibling")
        c.deleteSelection()
        check(c.doc.layers[0].children.count == 2, "delete removes the selection")
        // Direct selection: add a node to the rectangle (converting it to a path) and toggle smooth.
        c.setTool(.direct)
        c.selection = [c.doc.layers[0].children[0].id]
        c.nodeSelection = [NodeRef(sub: 0, index: 0)]
        c.addNode()
        if case .path(let subs) = c.doc.layers[0].children[0].shape { check(subs[0].nodes.count == 5, "add node splits a segment of a rectangle") }
        else { check(false, "add node converts the shape to a path") }
        c.setNodesSmooth(true)
        if case .path(let subs) = c.doc.layers[0].children[0].shape { check(subs[0].nodes[1].smooth && !subs[0].nodes[1].inHandle.near(subs[0].nodes[1].point), "smooth node gets handles") }
        c.deleteNodes()
        if case .path(let subs) = c.doc.layers[0].children[0].shape { check(subs[0].nodes.count == 4, "delete node removes it") }
        // Layer reorder by drag (outline move) and moving an object into another layer.
        c.newLayerAction(nil)
        let firstLayer = c.doc.layers[0].id, moved = c.doc.layers[0].children[0].id
        check(c.move(moved, toParent: c.doc.layers[1].id, displayIndex: 0) && c.doc.layers[1].children.first?.id == moved, "drag moves an object into another layer")
        check(c.move(firstLayer, toParent: nil, displayIndex: 0) && c.doc.layers.last?.id == firstLayer, "drag reorders layers (topmost first)")
        check(!c.move(moved, toParent: nil, displayIndex: 0), "objects cannot be dropped outside a layer")
        // Undo everything back to the empty document.
        while undo.canUndo { undo.undo() }
        check(c.doc == original, "every edit undoes back to the original document")
        c.window?.close()

        if let dir = ProcessInfo.processInfo.environment["K42_VECTOR_SNAPSHOT"] { snapshot(doc: doc, pdf: pdf, to: URL(fileURLWithPath: dir)) }

        print("IMG vector: \(count - failures)/\(count) passed")
        return failures
    }

    /// Structure summary used to compare documents across a round trip.
    static func signature(_ doc: VDocument) -> String {
        func c(_ v: VColor?) -> String { v.map { "\($0.hex)/\(VectorSVG.num($0.a))" } ?? "none" }
        func s(_ o: VObject) -> String {
            let b = o.localBounds
            let box = b.isNull ? "null" : "\(VectorSVG.num(b.minX)),\(VectorSVG.num(b.minY)),\(VectorSVG.num(b.width)),\(VectorSVG.num(b.height))"
            var text = ""
            if case .text(let t) = o.shape { text = "'\(t.string)'\(t.fontSize)\(t.bold)" }
            if case .path(let subs) = o.shape { text = subs.map { "\($0.nodes.count)\($0.closed)\($0.nodes.filter(\.smooth).count)" }.joined(separator: ";") }
            return "\(o.kind.rawValue)[\(o.name)|\(c(o.fill))|\(c(o.stroke))|\(VectorSVG.num(o.strokeWidth))|\(VectorSVG.num(o.opacity))|\(box)|\(text)|\(o.visible)\(o.locked)\(o.evenOdd)]{\(o.children.map(s).joined(separator: ","))}"
        }
        return "\(doc.artboard)" + doc.layers.map(s).joined(separator: "\n")
    }

    static func pngBase64(width: Int, height: Int) -> String {
        let image = ImageFileSelfTest.fixture(width: width, height: height)
        return VImageData(image: image)?.data.base64EncodedString() ?? ""
    }

    static func tiffData(width: Int, height: Int) -> Data {
        let out = NSMutableData()
        let dest = CGImageDestinationCreateWithData(out, UTType.tiff.identifier as CFString, 1, nil)!
        CGImageDestinationAddImage(dest, ImageFileSelfTest.fixture(width: width, height: height), nil)
        CGImageDestinationFinalize(dest)
        return out as Data
    }

    /// A 300 × 200 pt page: red rectangle, blue curve (scaled CTM), half-transparent green ellipse, an image and text.
    static func samplePDF() -> Data {
        let out = NSMutableData()
        var box = CGRect(x: 0, y: 0, width: 300, height: 200)
        let ctx = CGContext(consumer: CGDataConsumer(data: out)!, mediaBox: &box, nil)!
        ctx.beginPDFPage(nil)
        ctx.setFillColor(CGColor(srgbRed: 1, green: 0, blue: 0, alpha: 1))
        ctx.fill(CGRect(x: 10, y: 10, width: 100, height: 50))
        ctx.saveGState()
        ctx.scaleBy(x: 2, y: 2)
        ctx.setStrokeColor(CGColor(srgbRed: 0, green: 0, blue: 1, alpha: 1))
        ctx.setLineWidth(3)
        ctx.move(to: CGPoint(x: 10, y: 50))
        ctx.addCurve(to: CGPoint(x: 60, y: 50), control1: CGPoint(x: 20, y: 80), control2: CGPoint(x: 50, y: 80))
        ctx.strokePath()
        ctx.restoreGState()
        ctx.setFillColor(CGColor(srgbRed: 0, green: 0.5, blue: 0, alpha: 0.5))
        ctx.fillEllipse(in: CGRect(x: 150, y: 120, width: 100, height: 60))
        ctx.draw(ImageFileSelfTest.fixture(width: 8, height: 4), in: CGRect(x: 200, y: 60, width: 40, height: 20))
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: "Vector text", attributes: [.font: NSFont(name: "Helvetica", size: 14)!]))
        ctx.textPosition = CGPoint(x: 20, y: 100)
        CTLineDraw(line, ctx)
        ctx.endPDFPage()
        ctx.closePDF()
        return out as Data
    }

    /// K42_VECTOR_SNAPSHOT=<dir>: renders the editor window off screen (never shown) to PNG files for review.
    static func snapshot(doc: VDocument, pdf: Data, to dir: URL) {
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        for (name, d, appearance) in [("vector-svg-light", doc, NSAppearance.Name.aqua), ("vector-svg-dark", doc, .darkAqua),
                                      ("vector-pdf-light", VectorPDF.importPDF(pdf)?.document ?? doc, .aqua)] {
            let c = VectorWindowController(document: d, url: URL(fileURLWithPath: "/tmp/\(name).svg"), readOnly: name.contains("pdf"))
            if name.contains("pdf") { c.notice = L("Opened as a copy: use Save As to keep your changes as SVG or PDF.") }
            guard let window = c.window, let content = window.contentView else { continue }
            window.appearance = NSAppearance(named: appearance)
            window.setContentSize(NSSize(width: 1240, height: 800))
            c.selection = [d.layers[min(1, d.layers.count - 1)].children.first?.id ?? UUID()]
            c.refreshNow()
            content.layoutSubtreeIfNeeded()
            c.splitController.fitInspector(c.splitController.splitViewItems[2])
            c.zoomToFitAction(nil)
            content.layoutSubtreeIfNeeded()
            let frame = window.frame
            let root = content.superview ?? content
            guard let rep = root.bitmapImageRepForCachingDisplay(in: root.bounds) else { continue }
            NSAppearance(named: appearance)?.performAsCurrentDrawingAppearance { root.cacheDisplay(in: root.bounds, to: rep) }
            _ = frame
            try? rep.representation(using: .png, properties: [:])?.write(to: dir.appendingPathComponent(name + ".png"))
            window.close()
        }
    }
}
