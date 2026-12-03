import AppKit
import PDFKit

extension PDFFilesAudit {
    static func checkScannedCopies(in folder: URL, check: (String, Bool) -> Void) throws {
        let document = PDFDocument(data: fixture(["Front", "Back"], media: "0 0 216 288",
            content: "BT /F1 15 Tf 20 90 Td (Selectable text) Tj ET"))!
        let front = document.page(at: 0)!, back = document.page(at: 1)!
        let mark = PDFAnnotation(bounds: CGRect(x: 28, y: 150, width: 50, height: 35), forType: .square, withProperties: nil)
        mark.interiorColor = .red
        mark.color = .red
        front.addAnnotation(mark)
        back.setBounds(CGRect(x: 36, y: 36, width: 144, height: 216), for: .cropBox)
        back.rotation = 90
        let original = folder.appendingPathComponent("original scan source.pdf")
        let source = try PDFSelfTest.unwrap(document.dataRepresentation())
        try source.write(to: original)
        let output = folder.appendingPathComponent("scanned.pdf")
        var options = ScannedCopy.Options()
        options.effect = 0
        options.autoDeskew = false
        for dpi in ScannedCopy.supportedDPIs {
            options.dpi = dpi
            try ScannedCopy.export(source: source, sourceURL: original, to: output, options: options)
            guard let copy = PDFDocument(url: output), copy.pageCount == 2,
                  let a = copy.page(at: 0), let b = copy.page(at: 1) else {
                throw CocoaError(.fileReadCorruptFile)
            }
            check("scan at \(dpi) DPI keeps physical crop and orientation",
                  a.bounds(for: .mediaBox).size == CGSize(width: 216, height: 288) &&
                  b.bounds(for: .mediaBox).size == CGSize(width: 216, height: 144))
            check("scan at \(dpi) DPI contains one correctly sized raster per page",
                  imageSizes(a) == [CGSize(width: 3 * dpi, height: 4 * dpi)] &&
                  imageSizes(b) == [CGSize(width: 3 * dpi, height: 2 * dpi)])
            check("scan at \(dpi) DPI flattens text and annotation",
                  a.annotations.isEmpty && b.annotations.isEmpty && !((copy.string ?? "").contains("Selectable text")))
            if dpi == 150 {
                let image = a.pageRef.flatMap { CompletionCertificate.rasterize($0, scale: 1) }
                let rep = image.map { NSBitmapImageRep(cgImage: $0) }
                var redSamples = 0
                if let rep {
                    for y in stride(from: 0, to: rep.pixelsHigh, by: 8) {
                        for x in stride(from: 0, to: rep.pixelsWide, by: 8) {
                            if let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB),
                               c.redComponent > 0.8, c.greenComponent < 0.2, c.blueComponent < 0.2 {
                                redSamples += 1
                            }
                        }
                    }
                }
                check("visible annotation ink remains on the saved raster page", redSamples >= 6)
            }
        }
        check("scan preserves source bytes and original editable annotation",
              (try Data(contentsOf: original)) == source && front.annotations.contains(mark))

        options.dpi = 150
        let previous = try Data(contentsOf: output)
        var completed = 0
        do {
            try ScannedCopy.export(source: source, sourceURL: original, to: output, options: options,
                isCancelled: { completed > 0 }, progress: { n, _ in completed = n })
            check("cancelling a scan interrupts export", false)
        } catch is CancellationError {
            check("cancelling after one page preserves the previous output", completed == 1 && (try? Data(contentsOf: output)) == previous)
        }
        let alias = folder.appendingPathComponent("alias of original.pdf")
        try FileManager.default.createSymbolicLink(at: alias, withDestinationURL: original)
        do {
            try ScannedCopy.export(source: source, sourceURL: original, to: alias, options: options)
            check("scan refuses an alias of the source", false)
        } catch {
            check("refusing a source alias preserves both source and link",
                  (try? Data(contentsOf: original)) == source && (try? FileManager.default.destinationOfSymbolicLink(atPath: alias.path)) != nil)
        }
    }

    private static func imageSizes(_ page: PDFPage) -> [CGSize] {
        guard let dict = page.pageRef?.dictionary,
              let objects = CGPDF.dict(CGPDF.inherited(dict, "Resources"), "XObject") else { return [] }
        var sizes: [CGSize] = []
        CGPDFDictionaryApplyBlock(objects, { _, object, _ in
            var stream: CGPDFStreamRef?
            if CGPDFObjectGetValue(object, .stream, &stream), let stream,
               let dict = CGPDFStreamGetDictionary(stream), CGPDF.name(dict, "Subtype") == "Image",
               let w = CGPDF.number(dict, "Width"), let h = CGPDF.number(dict, "Height") {
                sizes.append(CGSize(width: w, height: h))
            }
            return true
        }, nil)
        return sizes
    }
}
