import PDFKit
import UIKit

/// PDF42's markup tools (approved 2026-12-08, canvas pages 8 and 12), along the bottom on iPhone as in the Mac's
/// markup strip: pen, text, rectangle, signature and select.
enum PDFTool: String, CaseIterable, Identifiable {
    case pen, text, rectangle, signature, select
    var id: String { rawValue }

    var symbol: String {
        switch self {
        case .pen: return "pen"
        case .text: return "text"
        case .rectangle: return "square"
        case .signature: return "sign"
        case .select: return "pointer"
        }
    }

    var titleKey: String {
        switch self {
        case .pen: return "pdf_tool_pen"
        case .text: return "pdf_tool_text"
        case .rectangle: return "pdf_tool_rectangle"
        case .signature: return "sig_title"
        case .select: return "pdf_tool_select"
        }
    }

    /// Tools that draw by dragging on the page (the page does not scroll under them).
    var drags: Bool { self == .pen || self == .rectangle }
}

/// Changes to a PDF's bytes, each one Undo step of the open file. Run off the main thread.
enum PDFEdit {
    static let ink = UIColor(red: 0.13, green: 0.31, blue: 0.74, alpha: 1)

    enum Failure: Error { case unreadable, unwritable }

    private static func open(_ bytes: Data) throws -> PDFDocument {
        guard let document = PDFDocument(data: bytes) else { throw Failure.unreadable }
        return document
    }

    private static func data(_ document: PDFDocument) throws -> Data {
        guard let data = document.dataRepresentation() else { throw Failure.unwritable }
        return data
    }

    /// A freehand line (page coordinates).
    static func addInk(_ bytes: Data, page index: Int, points: [CGPoint], width: CGFloat = 2) throws -> Data {
        let document = try open(bytes)
        guard let page = document.page(at: index), points.count > 1 else { return bytes }
        let xs = points.map(\.x), ys = points.map(\.y)
        let bounds = CGRect(x: xs.min()!, y: ys.min()!, width: xs.max()! - xs.min()!, height: ys.max()! - ys.min()!)
            .insetBy(dx: -width * 2, dy: -width * 2)
        let annotation = PDFAnnotation(bounds: bounds, forType: .ink, withProperties: nil)
        let path = UIBezierPath()
        path.move(to: CGPoint(x: points[0].x - bounds.minX, y: points[0].y - bounds.minY))
        for point in points.dropFirst() { path.addLine(to: CGPoint(x: point.x - bounds.minX, y: point.y - bounds.minY)) }
        annotation.add(path)
        annotation.color = ink
        let border = PDFBorder()
        border.lineWidth = width
        annotation.border = border
        page.addAnnotation(annotation)
        return try data(document)
    }

    /// A rectangle outline (page coordinates).
    static func addRectangle(_ bytes: Data, page index: Int, rect: CGRect) throws -> Data {
        let document = try open(bytes)
        guard let page = document.page(at: index), rect.width > 4, rect.height > 4 else { return bytes }
        let annotation = PDFAnnotation(bounds: rect, forType: .square, withProperties: nil)
        annotation.color = ink
        let border = PDFBorder()
        border.lineWidth = 2
        annotation.border = border
        page.addAnnotation(annotation)
        return try data(document)
    }

    /// A text box at a point (its top left), in the page's own sans-serif at 14 pt.
    static func addText(_ bytes: Data, page index: Int, at point: CGPoint, text: String) throws -> Data {
        let document = try open(bytes)
        guard let page = document.page(at: index), !text.isEmpty else { return bytes }
        let font = UIFont.systemFont(ofSize: 14)
        let size = (text as NSString).boundingRect(with: CGSize(width: 320, height: 2000), options: [.usesLineFragmentOrigin],
                                                    attributes: [.font: font], context: nil).size
        let rect = CGRect(x: point.x, y: point.y - size.height - 6, width: ceil(size.width) + 12, height: ceil(size.height) + 6)
        let annotation = PDFAnnotation(bounds: rect, forType: .freeText, withProperties: nil)
        annotation.contents = text
        annotation.font = font
        annotation.fontColor = .black
        annotation.color = .clear
        page.addAnnotation(annotation)
        return try data(document)
    }

    /// The signature written into the page itself (approved: "the signature is in the PDF itself, not a picture"):
    /// the engine draws the picture into the page's own content stream (an image with its transparency), centred on
    /// `point` and `width` points wide. The page's annotations and form fields stay as they were; password-protected
    /// and digitally signed PDFs are refused (writing into them would break the existing signature).
    static func placeSignature(_ bytes: Data, page index: Int, at point: CGPoint, image: UIImage, width: CGFloat = 160) throws -> Data {
        guard image.size.width > 0, let png = image.pngData() else { return bytes }
        let height = width * image.size.height / image.size.width
        return try pdfPlaceImage(bytes: bytes, page: UInt32(index), x: Double(point.x - width / 2), y: Double(point.y - height / 2),
                                 width: Double(width), height: Double(height), image: png)
    }

    /// Removes the annotation under a point (page coordinates), if any. Links and form fields are not removed.
    static func removeAnnotation(_ bytes: Data, page index: Int, at point: CGPoint) throws -> Data? {
        let document = try open(bytes)
        guard let page = document.page(at: index) else { return nil }
        guard let annotation = page.annotations.last(where: { annotation in
            annotation.bounds.insetBy(dx: -6, dy: -6).contains(point)
                && ![PDFAnnotationSubtype.link.rawValue, PDFAnnotationSubtype.widget.rawValue].contains(annotation.type ?? "")
        }) else { return nil }
        page.removeAnnotation(annotation)
        return try data(document)
    }
}

/// The user's signature, drawn once and kept on the device (Application Support) for the next document.
enum SavedSignature {
    static var url: URL? {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?.appendingPathComponent("signature.png")
    }

    static func load() -> UIImage? { url.flatMap { try? Data(contentsOf: $0) }.flatMap(UIImage.init(data:)) }

    static func save(_ image: UIImage) {
        guard let url, let png = image.pngData() else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? png.write(to: url, options: .atomic)
    }
}
