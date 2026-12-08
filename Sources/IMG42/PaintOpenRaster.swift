import AppKit
import ImageIO
import Shared
import UniformTypeIdentifiers

/// Layered OpenRaster for drawings. Reading first runs `OpenRaster.read` (central-directory, mimetype, stack and
/// merged-image checks), then decodes each `<layer>`. The document background is stored as an `off42-background`
/// attribute on `<image>` and, when not transparent, as a bottom layer marked `off42-background-layer` so other
/// applications show it.
enum PaintOpenRaster {
    static let maxLayers = 256

    static func write(_ doc: PaintDocument, to url: URL) throws {
        try data(doc).write(to: url, options: .atomic)
    }

    static func data(_ doc: PaintDocument) throws -> Data {
        var zip = ZipArchive()
        zip["mimetype"] = Data(OpenRaster.mime.utf8)
        zip.storedUncompressed.insert("mimetype")
        var entries: [String] = []
        // ORA lists the topmost layer first.
        for (i, layer) in doc.layers.enumerated().reversed() {
            guard let image = layer.image() else { throw CocoaError(.fileWriteUnknown) }
            let src = "data/layer\(i).png"
            zip[src] = try png(image)
            var attrs = "name=\"\(xmlEscape(layer.name))\" src=\"\(src)\" x=\"0\" y=\"0\""
            attrs += " opacity=\"\(String(format: "%.3f", Double(layer.opacity)))\""
            attrs += " visibility=\"\(layer.visible ? "visible" : "hidden")\" composite-op=\"\(layer.blend.oraOperation)\""
            if layer.locked { attrs += " edit-locked=\"true\"" }
            entries.append("<layer \(attrs)/>")
        }
        if let color = doc.background.cgColor, let ctx = PaintColor.context(doc.width, doc.height) {
            ctx.setFillColor(color)
            ctx.fill(doc.bounds)
            guard let image = ctx.makeImage() else { throw CocoaError(.fileWriteUnknown) }
            zip["data/background.png"] = try png(image)
            entries.append("<layer name=\"\(xmlEscape(L("Background")))\" src=\"data/background.png\" x=\"0\" y=\"0\" opacity=\"1.000\" visibility=\"visible\" composite-op=\"svg:src-over\" edit-locked=\"true\" off42-background-layer=\"true\"/>")
        }
        zip["stack.xml"] = Data(("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<image version=\"0.0.5\" w=\"\(doc.width)\" h=\"\(doc.height)\" off42-background=\"\(doc.background.token)\"><stack>"
            + entries.joined() + "</stack></image>").utf8)
        guard let merged = doc.flattened() else { throw CocoaError(.fileWriteUnknown) }
        zip["mergedimage.png"] = try png(merged)
        let side = 256.0, scale = min(1, side / Double(max(doc.width, doc.height)))
        let tw = max(1, Int(Double(doc.width) * scale)), th = max(1, Int(Double(doc.height) * scale))
        if let thumb = PaintColor.context(tw, th) {
            PaintColor.draw(merged, in: CGRect(x: 0, y: 0, width: tw, height: th), of: thumb)
            if let image = thumb.makeImage() { zip["Thumbnails/thumbnail.png"] = try png(image) }
        }
        return zip.data()
    }

    static func png(_ image: CGImage) throws -> Data {
        let out = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(out, UTType.png.identifier as CFString, 1, nil) else { throw CocoaError(.fileWriteUnknown) }
        CGImageDestinationAddImage(dest, image, nil)
        guard CGImageDestinationFinalize(dest) else { throw CocoaError(.fileWriteUnknown) }
        return out as Data
    }

    struct Result {
        var width: Int, height: Int
        var layers: [PaintLayer]
        var background: PaintBackground
    }

    static func read(_ url: URL) throws -> Result {
        let merged = try OpenRaster.read(url)   // validates the archive and the stack before anything is decoded
        let zip = try ZipArchive(data: try Data(contentsOf: url))
        guard let xml = zip["stack.xml"] else { throw CocoaError(.fileReadCorruptFile) }
        let parser = XMLParser(data: xml)
        let stack = StackReader()
        parser.delegate = stack
        parser.shouldResolveExternalEntities = false
        guard parser.parse(), stack.width == merged.width, stack.height == merged.height,
              PaintDocument.validSize(stack.width, stack.height), stack.entries.count <= maxLayers else { throw CocoaError(.fileReadCorruptFile) }
        let w = stack.width, h = stack.height
        var background = stack.background.flatMap(PaintBackground.init(token:)) ?? .transparent
        var layers: [PaintLayer] = []
        // Bottom layer first in the document.
        for entry in stack.entries.reversed() {
            if entry.backgroundLayer { continue }
            guard let src = entry.src, let png = zip[src], let source = CGImageSourceCreateWithData(png as CFData, nil),
                  CGImageSourceGetType(source) as String? == UTType.png.identifier,
                  let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
                  let lw = props[kCGImagePropertyPixelWidth] as? Int, let lh = props[kCGImagePropertyPixelHeight] as? Int,
                  ImageLoader.validPixelSize(CGSize(width: lw, height: lh)),
                  let image = CGImageSourceCreateImageAtIndex(source, 0, nil),
                  let layer = PaintLayer(name: entry.name ?? L("Layer %d", layers.count + 1), width: w, height: h) else { throw CocoaError(.fileReadCorruptFile) }
            PaintColor.draw(image, in: CGRect(x: entry.x, y: entry.y, width: lw, height: lh), of: layer.context)
            layer.opacity = min(1, max(0, entry.opacity))
            layer.visible = entry.visible
            layer.locked = entry.locked
            layer.blend = PaintBlend(oraOperation: entry.op)
            layers.append(layer)
        }
        if layers.isEmpty {
            // A stack with no usable layers: keep the merged image.
            guard let layer = PaintLayer(name: L("Layer %d", 1), width: w, height: h) else { throw CocoaError(.fileReadCorruptFile) }
            PaintColor.draw(merged, in: CGRect(x: 0, y: 0, width: w, height: h), of: layer.context)
            layers = [layer]
            background = .transparent
        }
        return Result(width: w, height: h, layers: layers, background: background)
    }

    private final class StackReader: NSObject, XMLParserDelegate {
        struct Entry {
            var name: String?, src: String?
            var x = 0, y = 0
            var opacity: CGFloat = 1
            var visible = true, locked = false, backgroundLayer = false
            var op: String?
        }
        var width = 0, height = 0
        var background: String?
        var entries: [Entry] = []

        func parser(_ parser: XMLParser, didStartElement name: String, namespaceURI: String?, qualifiedName: String?, attributes a: [String: String]) {
            if name == "image" {
                width = a["w"].flatMap(Int.init) ?? 0
                height = a["h"].flatMap(Int.init) ?? 0
                background = a["off42-background"]
            } else if name == "layer" {
                guard entries.count <= PaintOpenRaster.maxLayers else { return }
                var e = Entry()
                e.name = a["name"]
                e.src = a["src"]
                e.x = a["x"].flatMap(Int.init) ?? 0
                e.y = a["y"].flatMap(Int.init) ?? 0
                e.opacity = a["opacity"].flatMap(Double.init).map { CGFloat($0) } ?? 1
                e.visible = a["visibility"] != "hidden"
                e.locked = a["edit-locked"] == "true"
                e.backgroundLayer = a["off42-background-layer"] == "true"
                e.op = a["composite-op"]
                entries.append(e)
            }
        }

        func parser(_ parser: XMLParser, resolveExternalEntityName name: String, systemID: String?) -> Data? { nil }
    }
}
