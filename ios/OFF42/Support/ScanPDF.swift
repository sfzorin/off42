import PDFKit
import UIKit
import Vision

extension AppModel {
    /// Page images chosen in Files (or by a UI test) become a scan, as pages from the camera do.
    func importScanPages(_ urls: [URL]) async {
        guard !urls.isEmpty else { return }
        busy += 1
        defer { busy -= 1 }
        do {
            let images = try await Engine.run {
                try urls.map { url -> UIImage in
                    let scoped = url.startAccessingSecurityScopedResource()
                    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                    guard let image = UIImage(data: try Data(contentsOf: url)) else { throw CocoaError(.fileReadCorruptFile) }
                    return image
                }
            }
            await addScan(images: images)
        } catch {
            notify(error.localizedDescription, error: true)
        }
    }

    /// New pages from the camera or from images: with an open scan in front they are added to its end (pages pile
    /// up, one Undo step); otherwise they become a new PDF in the app's folder, edited in place. Text on the pages
    /// is recognised on the device and laid invisibly under each page, so the PDF can be searched and copied.
    func addScan(images: [UIImage], to target: OpenedFile? = nil) async {
        guard !images.isEmpty else { return }
        busy += 1
        defer { busy -= 1 }
        do {
            let pages = try await Engine.run { try ScanPDF.make(images: images) }
            if let target, let current = files.first(where: { $0.id == target.id }) {
                let combined = try await Engine.run { try ScanPDF.append(pages, to: current.bytes) }
                try await replace(current, with: combined)
            } else {
                await create(bytes: pages, stem: ScanPDF.name(), ext: "pdf")
            }
        } catch {
            notify(error.localizedDescription, error: true)
        }
    }

    /// Kept for callers that already have a PDF of scanned pages.
    func addScan(_ bytes: Data) async {
        await create(bytes: bytes, stem: ScanPDF.name(), ext: "pdf")
    }
}

enum ScanPDF {
    /// "Scan 2026-12-08 09.41": the date and time make the name unique and sortable.
    static func name(date: Date = Date()) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd HH.mm"
        return tr("scan_name") + " " + formatter.string(from: date)
    }

    static func make(count: Int, image: (Int) throws -> UIImage?) throws -> Data {
        var images: [UIImage] = []
        for index in 0..<count {
            guard let page = try image(index) else { throw CocoaError(.fileReadCorruptFile) }
            images.append(page)
        }
        return try make(images: images)
    }

    /// One page per image, each page the image's size (at most A4 width at 150 dpi so files stay small), with the
    /// recognised text drawn in clear ink at the place of each line.
    static func make(images: [UIImage], recognise: Bool = true) throws -> Data {
        guard !images.isEmpty else { throw CocoaError(.fileReadCorruptFile) }
        let renderer = UIGraphicsPDFRenderer(bounds: .zero)
        let data = renderer.pdfData { context in
            for image in images {
                autoreleasepool {
                    let size = pageSize(image.size)
                    let bounds = CGRect(origin: .zero, size: size)
                    context.beginPage(withBounds: bounds, pageInfo: [:])
                    image.draw(in: bounds)
                    if recognise { drawText(lines(in: image), in: bounds, context: context.cgContext) }
                }
            }
        }
        guard let document = PDFDocument(data: data), document.pageCount == images.count else { throw CocoaError(.fileWriteUnknown) }
        return data
    }

    /// Adds the pages of `pages` to the end of the PDF `bytes`.
    static func append(_ pages: Data, to bytes: Data) throws -> Data {
        guard let document = PDFDocument(data: bytes), let added = PDFDocument(data: pages) else { throw CocoaError(.fileReadCorruptFile) }
        for index in 0..<added.pageCount {
            if let page = added.page(at: index) { document.insert(page, at: document.pageCount) }
        }
        guard let data = document.dataRepresentation() else { throw CocoaError(.fileWriteUnknown) }
        return data
    }

    static func pageSize(_ size: CGSize) -> CGSize {
        let width = max(size.width, 1), height = max(size.height, 1)
        // A4 at 72 points per inch is 595 × 842; scans are kept at their proportions with the longer side ≤ 842.
        let scale = min(1, 842 / max(width, height))
        return CGSize(width: (width * scale).rounded(), height: (height * scale).rounded())
    }

    /// A recognised line: its text and its box in unit coordinates with the origin at the top left.
    struct Line { let text: String; let box: CGRect }

    /// Text lines on the page, recognised on the device (Vision, accurate, automatic language).
    static func lines(in image: UIImage) -> [Line] {
        guard let cgImage = image.cgImage else { return [] }
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = true
        request.automaticallyDetectsLanguage = true
        let handler = VNImageRequestHandler(cgImage: cgImage, orientation: orientation(image.imageOrientation))
        do { try handler.perform([request]) } catch { return [] }
        return (request.results ?? []).compactMap { observation in
            guard let text = observation.topCandidates(1).first?.string, !text.isEmpty else { return nil }
            let box = observation.boundingBox
            return Line(text: text, box: CGRect(x: box.minX, y: 1 - box.maxY, width: box.width, height: box.height))
        }
    }

    /// Draws each line in clear ink, stretched to its box: invisible, but found by search and copied with the page.
    static func drawText(_ lines: [Line], in bounds: CGRect, context: CGContext) {
        for line in lines {
            let box = CGRect(x: bounds.minX + line.box.minX * bounds.width, y: bounds.minY + line.box.minY * bounds.height,
                             width: line.box.width * bounds.width, height: line.box.height * bounds.height)
            guard box.width > 1, box.height > 1 else { continue }
            let font = UIFont.systemFont(ofSize: box.height * 0.82)
            let text = NSAttributedString(string: line.text, attributes: [.font: font, .foregroundColor: UIColor.clear])
            let measured = text.size()
            guard measured.width > 0 else { continue }
            context.saveGState()
            context.translateBy(x: box.minX, y: box.minY)
            context.scaleBy(x: box.width / measured.width, y: 1)
            text.draw(at: .zero)
            context.restoreGState()
        }
    }

    private static func orientation(_ orientation: UIImage.Orientation) -> CGImagePropertyOrientation {
        switch orientation {
        case .up: return .up
        case .down: return .down
        case .left: return .left
        case .right: return .right
        case .upMirrored: return .upMirrored
        case .downMirrored: return .downMirrored
        case .leftMirrored: return .leftMirrored
        case .rightMirrored: return .rightMirrored
        @unknown default: return .up
        }
    }
}
