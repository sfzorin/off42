import AppKit
import Shared
import PDFKit

enum PrintColorChecks {
    private static let paper = CGSize(width: 420, height: 595)
    private static let patches: [(name: String, rgb: [UInt8])] = [
        ("red", [255, 0, 0]), ("green", [0, 255, 0]), ("blue", [0, 0, 255]), ("annotation", [255, 0, 255])
    ]

    private static func patch(_ index: Int) -> CGRect {
        let centerX = paper.width * CGFloat(2 * index + 1) / 8
        return CGRect(x: centerX - 20, y: paper.height / 2 - 20, width: 40, height: 40)
    }

    private static func source() throws -> Data {
        var bounds = CGRect(origin: .zero, size: paper)
        let bytes = NSMutableData()
        guard let consumer = CGDataConsumer(data: bytes), let context = CGContext(consumer: consumer, mediaBox: &bounds, nil) else {
            throw CocoaError(.fileWriteUnknown)
        }
        context.beginPDFPage(nil)
        for (index, marker) in patches.prefix(3).enumerated() {
            let rgb = marker.rgb.map { CGFloat($0) / 255 }
            context.setFillColor(CGColor(srgbRed: rgb[0], green: rgb[1], blue: rgb[2], alpha: 1))
            context.fill(patch(index))
        }
        context.endPDFPage()
        context.closePDF()
        guard let document = PDFDocument(data: bytes as Data), let page = document.page(at: 0) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let annotation = PDFAnnotation(bounds: patch(3), forType: .square, withProperties: nil)
        annotation.color = NSColor(srgbRed: 1, green: 0, blue: 1, alpha: 1)
        annotation.interiorColor = annotation.color
        annotation.shouldPrint = true
        page.addAnnotation(annotation)
        guard let result = document.dataRepresentation() else { throw CocoaError(.fileWriteUnknown) }
        return result
    }

    // Render the saved PDF through Core Graphics, independently of PDFKit and the print view.
    private static func samples(in url: URL) throws -> [[UInt8]] {
        guard let document = CGPDFDocument(url as CFURL), document.numberOfPages == 1, let page = document.page(at: 1) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let box = page.getBoxRect(.mediaBox)
        let width = Int(box.width.rounded()), height = Int(box.height.rounded())
        let format = CGBitmapInfo.byteOrder32Big.rawValue | CGImageAlphaInfo.noneSkipLast.rawValue
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let bitmap = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                     bytesPerRow: width * 4, space: space, bitmapInfo: format),
              let pixels = bitmap.data?.assumingMemoryBound(to: UInt8.self) else { throw CocoaError(.fileReadUnknown) }
        let target = CGRect(x: 0, y: 0, width: width, height: height)
        bitmap.setFillColor(gray: 1, alpha: 1)
        bitmap.fill(target)
        bitmap.concatenate(page.getDrawingTransform(.mediaBox, rect: target, rotate: 0, preserveAspectRatio: true))
        bitmap.drawPDFPage(page)
        return patches.indices.map { index in
            let rect = patch(index)
            let x = Int(rect.midX / paper.width * CGFloat(width))
            let y = height - 1 - Int(rect.midY / paper.height * CGFloat(height))
            let offset = y * bitmap.bytesPerRow + x * 4
            return Array(UnsafeBufferPointer(start: pixels + offset, count: 3))
        }
    }

    static func run(in directory: URL) -> [String] {
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            let input = try source()
            try input.write(to: directory.appendingPathComponent("color-source.pdf"))
            var failures: [String] = []
            for (name, scale) in [("actual-size", 1.0), ("fit", 0.8)] {
                let url = directory.appendingPathComponent("color-print-" + name + ".pdf")
                let info = NSPrintInfo.shared.copy() as! NSPrintInfo
                info.paperSize = CGSize(width: paper.width * scale, height: paper.height * scale)
                info.scalingFactor = 1
                info.jobDisposition = .save
                info.dictionary()[NSPrintInfo.AttributeKey.jobSavingURL] = url
                let operation = try ProductionPrint.operation(pdfData: input, printInfo: info, autoFit: scale < 1)
                operation.showsPrintPanel = false
                operation.showsProgressPanel = false
                guard operation.printInfo.jobDisposition == .save,
                      operation.printInfo.dictionary()[NSPrintInfo.AttributeKey.jobSavingURL] as? URL == url,
                      operation.run() else { throw CocoaError(.fileWriteUnknown) }
                for (patch, rgb) in zip(patches, try samples(in: url)) {
                    print("Saved print \(name) \(patch.name) sRGB \(rgb)")
                    if !zip(patch.rgb, rgb).allSatisfy({ abs(Int($0) - Int($1)) <= 20 }) {
                        failures.append("Saved print \(name) \(patch.name) expected \(patch.rgb), got \(rgb)")
                    }
                }
            }
            return failures
        } catch {
            return ["Print color audit failed: \(error)"]
        }
    }
}
