import AppKit
import PDFKit
import UniformTypeIdentifiers

/// Continuity Camera and file import: what comes from an iPhone ("Take Photo" gives an image,
/// "Scan Documents" a PDF already cropped by the phone) or from Finder becomes raw pages.
enum ContinuityImport {
    static let imageTypes: [NSPasteboard.PasteboardType] = [.tiff, .png, NSPasteboard.PasteboardType(UTType.jpeg.identifier), NSPasteboard.PasteboardType(UTType.heic.identifier)]
    static let returnTypes: [NSPasteboard.PasteboardType] = [.pdf] + imageTypes

    static func accepts(_ type: NSPasteboard.PasteboardType) -> Bool {
        returnTypes.contains(type) || (UTType(type.rawValue)?.conforms(to: .image) ?? false)
    }

    enum Source {
        case file(URL)
        case clipboard(Data, isPDF: Bool)
    }

    /// Obtain the pasteboard bytes on the main thread. Image decoding runs with ordinary file imports.
    static func source(_ pboard: NSPasteboard) -> Source? {
        if let data = pboard.data(forType: .pdf) { return .clipboard(data, isPDF: true) }
        for type in imageTypes + (pboard.types ?? []) where accepts(type) {
            if let data = pboard.data(forType: type) { return .clipboard(data, isPDF: false) }
        }
        return nil
    }

    /// UI import is bounded to 6000 pixels per side; preserve physical size when reducing a large page.
    static func imagePages(_ source: CGImageSource, check: () throws -> Void, visit: (RawScan) throws -> Void) throws {
        let type = CGImageSourceGetType(source) as String?
        let count = type == UTType.tiff.identifier ? CGImageSourceGetCount(source) : min(1, CGImageSourceGetCount(source))
        guard (1...2000).contains(count) else { throw CocoaError(.fileReadCorruptFile) }
        for index in 0..<count {
            try check()
            defer { CGImageSourceRemoveCacheAtIndex(source, index) }
            try autoreleasepool {
                let props = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any]
                let width = (props?[kCGImagePropertyPixelWidth] as? NSNumber)?.doubleValue ?? 0
                let height = (props?[kCGImagePropertyPixelHeight] as? NSNumber)?.doubleValue ?? 0
                guard width.isFinite, height.isFinite, width > 0, height > 0 else { throw CocoaError(.fileReadCorruptFile) }
                let orientation = (props?[kCGImagePropertyOrientation] as? NSNumber)?.intValue ?? 1
                let decoded: CGImage?
                if max(width, height) <= 6000 && orientation == 1 {
                    // The source already has the required geometry. Leave its pixels backed by
                    // ImageIO until this page is processed, without creating a full-sized thumbnail.
                    decoded = CGImageSourceCreateImageAtIndex(source, index, [kCGImageSourceShouldCache: false] as CFDictionary)
                } else {
                    let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                        kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceThumbnailMaxPixelSize: 6000]
                    decoded = CGImageSourceCreateThumbnailAtIndex(source, index, options as CFDictionary)
                }
                guard let image = decoded else { throw CocoaError(.fileReadCorruptFile) }
                let metadataDPI = (props?[kCGImagePropertyDPIWidth] as? NSNumber)?.doubleValue
                let scale = min(1, Double(max(image.width, image.height)) / max(width, height))
                let dpi = metadataDPI.flatMap { $0.isFinite && $0 > 72.5 && $0 <= 100_000 ? $0 * scale : nil } ?? estimatedDPI(image)
                try visit(RawScan(image: image, dpi: dpi))
            }
        }
    }

    /// Photos have no real resolution: assume the long side is an A4 page's height.
    static func estimatedDPI(_ image: CGImage) -> Double {
        max(72, min(600, Double(max(image.width, image.height)) / 11.69))
    }

    static func pdfPages(_ doc: PDFDocument, dpi: Double = 250, check: () throws -> Void, visit: (RawScan) throws -> Void) throws {
        guard !doc.isLocked, (1...2000).contains(doc.pageCount), dpi.isFinite, dpi > 0, dpi <= 4800 else { throw CocoaError(.fileReadCorruptFile) }
        for i in 0..<doc.pageCount {
            try check()
            try autoreleasepool {
                guard let page = doc.page(at: i) else { throw CocoaError(.fileReadCorruptFile) }
                let box = page.bounds(for: .mediaBox)
                guard box.width.isFinite, box.height.isFinite, box.width > 0, box.height > 0 else { throw CocoaError(.fileReadCorruptFile) }
                let rotated = abs(page.rotation % 180) == 90
                let points = rotated ? CGSize(width: box.height, height: box.width) : box.size
                let requested = CGSize(width: points.width * dpi / 72, height: points.height * dpi / 72)
                guard requested.width.isFinite, requested.height.isFinite else { throw CocoaError(.fileReadCorruptFile) }
                let scale = min(1, 6000 / max(requested.width, requested.height))
                let size = CGSize(width: max(1, requested.width * scale), height: max(1, requested.height * scale))
                let ns = page.thumbnail(of: size, for: .mediaBox)
                var r = CGRect(origin: .zero, size: ns.size)
                guard let cg = ns.cgImage(forProposedRect: &r, context: nil, hints: nil) else { throw CocoaError(.fileReadCorruptFile) }
                try visit(RawScan(image: cg, dpi: Double(cg.width) / (points.width / 72)))
            }
        }
    }

    /// The caller consumes one raster before the next is allocated.
    static func forEachPage(in sources: [Source], check: () throws -> Void = {}, visit: (RawScan, Bool) throws -> Void) throws {
        for source in sources {
            try check()
            try autoreleasepool {
                switch source {
                case .file(let url):
                    if UTType(filenameExtension: url.pathExtension)?.conforms(to: .pdf) == true {
                        guard let doc = PDFDocument(url: url) else { throw CocoaError(.fileReadCorruptFile, userInfo: [NSURLErrorKey: url]) }
                        try pdfPages(doc, check: check) { try visit($0, true) }
                    } else {
                        guard let image = CGImageSourceCreateWithURL(url as CFURL, [kCGImageSourceShouldCache: false] as CFDictionary) else { throw CocoaError(.fileReadCorruptFile, userInfo: [NSURLErrorKey: url]) }
                        try imagePages(image, check: check) { try visit($0, false) }
                    }
                case .clipboard(let bytes, true):
                    guard let doc = PDFDocument(data: bytes) else { throw CocoaError(.fileReadCorruptFile) }
                    try pdfPages(doc, check: check) { try visit($0, true) }
                case .clipboard(let bytes, false):
                    guard let image = CGImageSourceCreateWithData(bytes as CFData, [kCGImageSourceShouldCache: false] as CFDictionary) else { throw CocoaError(.fileReadCorruptFile) }
                    try imagePages(image, check: check) { try visit($0, false) }
                }
            }
        }
    }
}
