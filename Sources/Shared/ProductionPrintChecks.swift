import AppKit
import PDFKit

/// Print calibration through native save-to-file printing (production42audit). No check submits a physical print job
/// or changes a user's saved profile. Label sheets themselves are made and checked by LBL42.
public enum ProductionPrintChecks {
    public static func run(outputDirectory: URL) -> [String] {
        var failures: [String] = []
        func check(_ condition: Bool, _ name: String) { if !condition { failures.append(name) } }
        do {
            let mm = 72.0 / 25.4
            let correction = PrintCorrection(offsetX: 2, offsetY: 3, scaleX: 1.02, scaleY: 0.98)
            check(correction.isValid && !PrintCorrection(scaleX: .nan).isValid, "Calibration bounds")
            let measured = try PrintCorrection.measured(horizontal: 99, vertical: 101)
            check(abs(measured.scaleX - 100 / 99.0) < 0.000001 && abs(measured.scaleY - 100 / 101.0) < 0.000001, "Measured 100 mm correction")
            do { _ = try PrintCorrection.measured(horizontal: 1, vertical: 1); failures.append("Extreme measured correction accepted") } catch { }
            let info = NSPrintInfo.shared.copy() as! NSPrintInfo
            info.paperSize = CGSize(width: 210 * mm, height: 297 * mm); info.scalingFactor = 1
            ProductionPrint.setCorrection(correction, in: info)
            let accessory = PrintCalibrationAccessory(info: info)
            _ = accessory.view
            check(accessory.enabled && abs(accessory.offsetX - 2) < 0.000001 && abs(accessory.scaleX - 102) < 0.000001,
                  "Print accessory restores the active correction")
            check(ProductionPrint.correction(in: info) == correction, "Opening accessory preserves print correction")
            accessory.enabled = false
            check(ProductionPrint.correction(in: info) == nil, "Disabling correction takes effect")
            accessory.enabled = true
            check(ProductionPrint.correction(in: info) == correction, "Re-enabling restores correction")
            for flipped in [false, true] {
                let context = CGContext(data: nil, width: 20, height: 20, bitsPerComponent: 8, bytesPerRow: 80,
                                        space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
                let page = CGRect(x: 10, y: 20, width: 300, height: 400), point = CGPoint(x: 110, y: 220)
                ProductionPrint.apply(correction, in: context, pageRect: page, flipped: flipped)
                let actual = point.applying(context.ctm), originY = flipped ? page.minY : page.maxY
                let expected = CGPoint(x: page.minX + (point.x - page.minX) * correction.scaleX + correction.offsetX * mm,
                                       y: originY + (point.y - originY) * correction.scaleY + (flipped ? 1 : -1) * correction.offsetY * mm)
                check(abs(actual.x - expected.x) < 0.000001 && abs(actual.y - expected.y) < 0.000001, "Calibration top-origin transform, flipped=\(flipped)")
            }
            try FileManager.default.createDirectory(at: outputDirectory, withIntermediateDirectories: true)
            let source = artwork(pages: 2)
            try source.write(to: outputDirectory.appendingPathComponent("print-source.pdf"))
            let originalInfo = NSPrintInfo.shared.copy() as! NSPrintInfo
            originalInfo.paperSize = CGSize(width: 210 * mm, height: 297 * mm); originalInfo.scalingFactor = 1
            originalInfo.leftMargin = 19; originalInfo.topMargin = 23
            let unchangedMargins = (originalInfo.leftMargin, originalInfo.topMargin)
            var printed: [PDFDocument] = []
            for (name, adjustment) in [("identity", Optional<PrintCorrection>.none), ("translated", PrintCorrection(offsetX: 2, offsetY: 3)), ("scaled", correction)] {
                let local = originalInfo.copy() as! NSPrintInfo
                ProductionPrint.setCorrection(adjustment, in: local)
                let op = try ProductionPrint.operation(pdfData: source, printInfo: local)
                let url = outputDirectory.appendingPathComponent("print-\(name).pdf")
                op.printInfo.jobDisposition = .save
                op.printInfo.dictionary()[NSPrintInfo.AttributeKey.jobSavingURL] = url
                op.showsPrintPanel = false; op.showsProgressPanel = false
                check(op.run(), "Native save-to-file print \(name)")
                guard let pdf = PDFDocument(url: url) else { failures.append("Missing saved print \(name)"); continue }
                printed.append(pdf)
                check(pdf.pageCount == 2 && (pdf.string ?? "").contains("VECTOR-ART-1") && (pdf.string ?? "").contains("VECTOR-ART-2"),
                      "Printed \(name) retains both complete pages")
            }
            check(originalInfo.leftMargin == unchangedMargins.0 && originalInfo.topMargin == unchangedMargins.1 && ProductionPrint.correction(in: originalInfo) == nil,
                  "Print preparation preserves caller margins and correction state")
            if let identity = printed.first, let saved = selectionBounds(identity, "VECTOR-ART-1"), let original = selectionBounds(PDFDocument(data: source)!, "VECTOR-ART-1") {
                check(abs(saved.minX - original.minX) < 0.1 && abs(saved.minY - original.minY) < 0.1 && abs(saved.width - original.width) < 0.1,
                      "Disabled calibration preserves absolute paper coordinates (saved \(saved), source \(original))")
            } else { failures.append("Identity print geometry missing") }
            if printed.count == 3, let a = selectionBounds(printed[0], "VECTOR-ART-1"),
               let b = selectionBounds(printed[1], "VECTOR-ART-1"), let c = selectionBounds(printed[2], "VECTOR-ART-1") {
                check(abs((b.minX - a.minX) - 2 * mm) < 0.8 && abs((b.minY - a.minY) + 3 * mm) < 0.8,
                      "Saved print contains actual translation")
                check(abs(c.width / a.width - 1.02) < 0.01 && abs(c.height / a.height - 0.98) < 0.03,
                      "Saved print contains actual independent scales")
            } else { failures.append("Saved print text geometry missing") }
            // Annotation appearances must survive printing, including hidden-but-printable items.
            let annotated = PDFDocument(data: artwork())!
            let annotatedPage = annotated.page(at: 0)!
            for (i, name) in ["PRINT-ANNOTATION", "DO-NOT-PRINT", "HIDDEN-PRINT"].enumerated() {
                let annotation = PDFAnnotation(bounds: CGRect(x: 100, y: 300 - i * 40, width: 250, height: 30), forType: .freeText, withProperties: nil)
                annotation.contents = name; annotation.font = .systemFont(ofSize: 14); annotation.fontColor = .black
                annotation.color = .clear; annotation.shouldDisplay = i != 2; annotation.shouldPrint = i != 1
                annotatedPage.addAnnotation(annotation)
            }
            let annotatedBytes = annotated.dataRepresentation()!
            let annotationURL = outputDirectory.appendingPathComponent("print-annotations.pdf")
            let annotationOperation = try ProductionPrint.operation(pdfData: annotatedBytes, printInfo: originalInfo)
            annotationOperation.printInfo.jobDisposition = .save
            annotationOperation.printInfo.dictionary()[NSPrintInfo.AttributeKey.jobSavingURL] = annotationURL
            annotationOperation.showsPrintPanel = false; annotationOperation.showsProgressPanel = false
            check(annotationOperation.run(), "Native annotation print saves")
            let annotationText = PDFDocument(url: annotationURL)?.string ?? ""
            check(annotationText.contains("PRINT-ANNOTATION") && annotationText.contains("HIDDEN-PRINT") && !annotationText.contains("DO-NOT-PRINT"),
                  "Saved print honors annotation appearance and print visibility")
            check(annotatedPage.annotations[2].shouldDisplay == false && annotatedPage.annotations[1].shouldPrint == false,
                  "Print visibility changes do not affect source annotations")

            let rotated = PDFDocument(data: artwork())!, rotatedPage = PDFDocument(data: artwork())!.page(at: 0)!
            rotatedPage.setBounds(CGRect(x: 50, y: 50, width: 400, height: 600), for: .cropBox); rotatedPage.rotation = 90
            rotated.removePage(at: 0); rotated.insert(rotatedPage, at: 0)
            let rotatedBytes = rotated.dataRepresentation()!, rotatedURL = outputDirectory.appendingPathComponent("print-rotated-crop.pdf")
            let rotationOperation = try ProductionPrint.operation(pdfData: rotatedBytes, printInfo: originalInfo)
            rotationOperation.printInfo.jobDisposition = .save; rotationOperation.printInfo.dictionary()[NSPrintInfo.AttributeKey.jobSavingURL] = rotatedURL
            rotationOperation.showsPrintPanel = false; rotationOperation.showsProgressPanel = false
            check(rotationOperation.run(), "Native rotated crop print saves")
            let rotationOutput = PDFDocument(url: rotatedURL)
            check(rotationOutput?.pageCount == 1 && (rotationOutput?.string ?? "").contains("VECTOR-ART-1"), "Rotated cropped page retains complete content")
            if let output = rotationOutput, let actual = selectionBounds(output, "VECTOR-ART-1"),
               let original = selectionBounds(PDFDocument(data: artwork())!, "VECTOR-ART-1"),
               let ref = CGPDFDocument(CGDataProvider(data: rotatedBytes as CFData)!)?.page(at: 1) {
                let pageSize = originalInfo.paperSize, target = CGRect(x: (pageSize.width - 600) / 2, y: (pageSize.height - 400) / 2, width: 600, height: 400)
                let expected = original.applying(ref.getDrawingTransform(.cropBox, rect: target, rotate: 0, preserveAspectRatio: true))
                check(abs(actual.midX - expected.midX) < 1 && abs(actual.midY - expected.midY) < 1 && abs(actual.width - expected.width) < 1,
                      "Saved print preserves rotation and nonzero crop origin")
            } else { failures.append("Rotated cropped print geometry missing") }
            let calibration = try ProductionPrint.calibrationPDF()
            try calibration.write(to: outputDirectory.appendingPathComponent("calibration.pdf"))
            check(PDFDocument(data: calibration)?.pageCount == 1 && (PDFDocument(data: calibration)?.string ?? "").contains("100 mm"), "Calibration test sheet is readable PDF")
        } catch { failures.append("Print calibration: \(error)") }
        return failures
    }

    private static func selectionBounds(_ document: PDFDocument, _ text: String) -> CGRect? {
        guard let selection = document.findString(text, withOptions: []).first, let page = selection.pages.first else { return nil }
        return selection.bounds(for: page)
    }
    private static func artwork(pages: Int = 1) -> Data {
        let data = NSMutableData(); var box = CGRect(x: 0, y: 0, width: 210 * 72 / 25.4, height: 297 * 72 / 25.4)
        let consumer = CGDataConsumer(data: data)!, context = CGContext(consumer: consumer, mediaBox: &box, nil)!
        for page in 1...pages {
            context.beginPDFPage(nil)
            context.setFillColor(NSColor.black.cgColor); context.fill(CGRect(x: 100, y: 500, width: 50, height: 30))
            NSGraphicsContext.saveGraphicsState(); NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
            ("VECTOR-ART-\(page)" as NSString).draw(at: CGPoint(x: 100, y: 450), withAttributes: [.font: NSFont.systemFont(ofSize: 16), .foregroundColor: NSColor.black])
            NSGraphicsContext.restoreGraphicsState(); context.endPDFPage()
        }
        context.closePDF(); return data as Data
    }
}
