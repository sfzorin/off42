import CoreGraphics
import Darwin
import Foundation
import Shared
import PDFKit
import zlib

/// Makes an image-only PDF from the editor's immutable, committed snapshot. All operations
/// are synchronous so the caller can choose its worker queue and cancel obsolete previews.
enum ScannedCopy {
    enum ColorMode: Equatable { case color, grayscale }
    struct Options: Equatable {
        var dpi = 200
        var colorMode: ColorMode = .color
        var effect = 0.25
        var tiltDegrees = 0.0
        var autoDeskew = true
    }
    static let supportedDPIs = [100, 150, 200, 300, 400, 600]

    private enum Failure: LocalizedError {
        case size, original
        var errorDescription: String? {
            switch self {
            case .size: return L("This page is too large at the selected resolution. Choose a lower DPI.")
            case .original: return L("Choose a different file to preserve the original.")
            }
        }
    }
    private static func check(_ cancelled: () -> Bool) throws {
        if cancelled() { throw CancellationError() }
    }
    private static func open(_ source: Data, _ options: Options) throws -> PDFDocument {
        guard supportedDPIs.contains(options.dpi), (0...1).contains(options.effect),
            (-3...3).contains(options.tiltDegrees)
        else { throw POSIXError(.EINVAL) }
        guard let document = PDFDocument(data: source), document.pageCount > 0 else {
            throw CocoaError(.fileReadCorruptFile)
        }
        guard !document.isLocked else { throw CocoaError(.fileReadNoPermission) }
        return document
    }

    static func preview(
        source: Data, pageIndex: Int, options: Options, maxPixelDimension: Int = 1100,
        isCancelled: () -> Bool = { false }
    ) throws -> CGImage {
        try check(isCancelled)
        guard maxPixelDimension > 0 else { throw POSIXError(.EINVAL) }
        let document = try open(source, options)
        let page = try Sheet(document, pageIndex, options, isCancelled)
        let previewScale = min(1, Double(maxPixelDimension) / Double(max(page.width, page.height)))
        let previewWidth = max(1, Int((Double(page.width) * previewScale).rounded()))
        let previewHeight = max(1, Int((Double(page.height) * previewScale).rounded()))
        guard Double(previewWidth) * Double(previewHeight) <= 64_000_000 else { throw Failure.size }
        let bitmap = try page.band(
            width: previewWidth, height: previewHeight, top: 0, rows: previewHeight, options: options,
            cancelled: isCancelled)
        guard let image = bitmap.makeImage() else { throw POSIXError(.ENOMEM) }
        try check(isCancelled)
        return image
    }

    static func export(
        source: Data, sourceURL: URL?, to destination: URL, options: Options,
        isCancelled: () -> Bool = { false }, progress: (Int, Int) -> Void = { _, _ in }
    ) throws {
        try check(isCancelled)
        let document = try open(source, options)
        guard destination.isFileURL else { throw CocoaError(.fileWriteUnsupportedScheme) }
        let securityScope = destination.startAccessingSecurityScopedResource()
        defer { if securityScope { destination.stopAccessingSecurityScopedResource() } }
        let target = destination.standardizedFileURL.resolvingSymlinksInPath()
        let existing = try FileState.read(target)
        func protectOriginal() throws {
            guard let sourceURL else { return }
            let original = sourceURL.standardizedFileURL.resolvingSymlinksInPath()
            if original == target { throw Failure.original }
            if let input = try FileState.read(original), let output = try FileState.read(target),
                input.device == output.device, input.inode == output.inode
            {
                throw Failure.original
            }
        }
        try protectOriginal()
        let stage = try StagingFile.make(for: target)
        defer { stage.remove() }
        let handle = stage.handle
        let writer = ImagePDF(handle: handle)
        try writer.begin(count: document.pageCount)
        progress(0, document.pageCount)
        for i in 0..<document.pageCount {
            try check(isCancelled)
            try autoreleasepool {
                let page = try Sheet(document, i, options, isCancelled)
                try writer.page(i, sheet: page, options: options, cancelled: isCancelled)
            }
            progress(i + 1, document.pageCount)
        }
        try writer.end()
        try check(isCancelled)
        if let existing, fchmod(handle.fileDescriptor, existing.mode & 0o777) != 0 { throw osError() }
        try handle.synchronize()
        try handle.close()
        try protectOriginal()
        guard try FileState.read(target) == existing else { throw CocoaError(.fileWriteFileExists) }
        try check(isCancelled)
        if existing != nil {
            guard rename(stage.url.path, target.path) == 0 else { throw osError() }
        } else if renamex_np(stage.url.path, target.path, UInt32(RENAME_EXCL)) != 0 {
            let failure = osError()
            guard [.EPERM, .EACCES, .ENOTSUP, .EINVAL].contains(failure.code) else { throw failure }
            // link publishes the completed inode and fails if another writer has created the name.
            // Both operations require the same volume and leave the destination untouched on error.
            guard link(stage.url.path, target.path) == 0 else { throw osError() }
        }
    }

    private static func osError() -> POSIXError { POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }

    private struct StagingFile {
        let url: URL
        let handle: FileHandle
        let cleanupURL: URL

        init(in directory: URL, ownsDirectory: Bool = false) throws {
            var name = Array(directory.appendingPathComponent(".off42-scan-XXXXXX").path.utf8CString)
            let descriptor = mkstemp(&name)
            guard descriptor >= 0 else {
                let failure = osError()
                if ownsDirectory { try? FileManager.default.removeItem(at: directory) }
                throw failure
            }
            url = URL(fileURLWithPath: String(cString: name))
            handle = FileHandle(fileDescriptor: descriptor, closeOnDealloc: true)
            cleanupURL = ownsDirectory ? directory : url
        }

        func remove() { try? FileManager.default.removeItem(at: cleanupURL) }

        static func make(for target: URL) throws -> Self {
            let parent = target.deletingLastPathComponent()
            do { return try Self(in: parent) }
            catch let error as POSIXError where error.code == .EACCES || error.code == .EPERM {
                // A save-panel grant can cover only the chosen file. Ask Foundation for its
                // private replacement directory on the destination volume.
            }
            let files = FileManager.default
            do {
                // Foundation can create a placeholder when appropriateFor is a nonexistent
                // file. Its existing parent identifies the same volume without claiming the name.
                let directory = try files.url(
                    for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: parent, create: true)
                return try Self(in: directory, ownsDirectory: true)
            } catch {
                let failure = error as NSError
                let denied = failure.domain == NSCocoaErrorDomain && failure.code == NSFileWriteNoPermissionError
                let posixDenied = failure.domain == NSPOSIXErrorDomain
                    && (failure.code == Int(EACCES) || failure.code == Int(EPERM))
                guard denied || posixDenied else { throw error }
            }
            // Some volumes deny even Foundation's replacement directory. The app's own
            // temporary directory can still be used when it lives on the destination volume.
            let temporary = files.temporaryDirectory
            if let targetVolume = (try? FileState.read(parent))?.device,
                try FileState.read(temporary)?.device != targetVolume
            {
                throw POSIXError(.EXDEV)
            }
            return try Self(in: temporary)
        }
    }

    private struct FileState: Equatable {
        var device: dev_t, inode: ino_t, size: off_t, seconds: Int, nanos: Int, mode: mode_t
        static func read(_ url: URL) throws -> Self? {
            var metadata = stat()
            guard stat(url.path, &metadata) == 0 else {
                if errno == ENOENT { return nil }
                throw osError()
            }
            return Self(
                device: metadata.st_dev, inode: metadata.st_ino, size: metadata.st_size,
                seconds: metadata.st_mtimespec.tv_sec,
                nanos: metadata.st_mtimespec.tv_nsec, mode: metadata.st_mode)
        }
    }

    private struct Sheet {
        let page: PDFPage
        let crop: CGRect, paper: CGSize
        let width: Int, height: Int, rotation: Int
        let unit: CGFloat, seed: UInt32
        var clockwise = 0.0

        init(_ document: PDFDocument, _ index: Int, _ options: Options, _ cancelled: () -> Bool) throws {
            guard (0..<document.pageCount).contains(index), let page = document.page(at: index), let raw = page.pageRef
            else {
                throw CocoaError(.fileReadCorruptFile)
            }
            self.page = page
            crop = raw.getBoxRect(.cropBox).standardized.intersection(raw.getBoxRect(.mediaBox).standardized)
            rotation = ((page.rotation % 360) + 360) % 360
            var userUnit: CGPDFReal = 1
            if let dict = raw.dictionary { CGPDFDictionaryGetNumber(dict, "UserUnit", &userUnit) }
            guard !crop.isNull, crop.width > 0, crop.height > 0, userUnit.isFinite, userUnit > 0,
                [0, 90, 180, 270].contains(rotation)
            else { throw CocoaError(.fileReadCorruptFile) }
            unit = userUnit
            let sideways = rotation == 90 || rotation == 270
            paper = CGSize(
                width: (sideways ? crop.height : crop.width) * unit,
                height: (sideways ? crop.width : crop.height) * unit)
            let pixelWidth = (paper.width * CGFloat(options.dpi) / 72).rounded()
            let pixelHeight = (paper.height * CGFloat(options.dpi) / 72).rounded()
            // A0 at 600 dpi fits. Draw large pages in strips and reject sizes beyond the limit.
            guard pixelWidth.isFinite, pixelHeight.isFinite, pixelWidth <= 200_000, pixelHeight <= 200_000,
                pixelWidth * pixelHeight <= 1_000_000_000
            else { throw Failure.size }
            width = max(1, Int(pixelWidth))
            height = max(1, Int(pixelHeight))
            seed = 0x42d1_a37b ^ (UInt32(truncatingIfNeeded: index) &* 0x9e37_79b9)
            if options.autoDeskew {
                let probeScale = 840 / max(paper.width, paper.height)
                let probeWidth = max(1, Int((paper.width * probeScale).rounded()))
                let probeHeight = max(1, Int((paper.height * probeScale).rounded()))
                let probe = try draw(width: probeWidth, height: probeHeight, top: 0, rows: probeHeight, gray: true)
                clockwise = -(try Self.skew(probe, cancelled) ?? 0)
            }
            clockwise += options.tiltDegrees
        }

        func draw(width pixelWidth: Int, height pixelHeight: Int, top: Int, rows: Int, gray: Bool) throws -> CGContext {
            let space =
                gray ? CGColorSpace(name: CGColorSpace.genericGrayGamma2_2)! : CGColorSpace(name: CGColorSpace.sRGB)!
            let bitmapInfo =
                gray
                ? CGImageAlphaInfo.none.rawValue
                : CGImageAlphaInfo.noneSkipLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
            guard
                let context = CGContext(
                    data: nil, width: pixelWidth, height: rows, bitsPerComponent: 8,
                    bytesPerRow: pixelWidth * (gray ? 1 : 4),
                    space: space, bitmapInfo: bitmapInfo)
            else { throw POSIXError(.ENOMEM) }
            context.setFillColor(gray: 1, alpha: 1)
            context.fill(CGRect(x: 0, y: 0, width: pixelWidth, height: rows))
            context.interpolationQuality = .high
            context.translateBy(x: 0, y: CGFloat(top + rows - pixelHeight))
            context.scaleBy(x: CGFloat(pixelWidth) / paper.width, y: CGFloat(pixelHeight) / paper.height)
            let angle = -clockwise * .pi / 180
            let absoluteCosine = abs(cos(angle))
            let absoluteSine = abs(sin(angle))
            let fitScale = min(
                paper.width / (absoluteCosine * paper.width + absoluteSine * paper.height),
                paper.height / (absoluteSine * paper.width + absoluteCosine * paper.height))
            context.translateBy(x: paper.width / 2, y: paper.height / 2)
            context.rotate(by: angle)
            context.scaleBy(x: fitScale, y: fitScale)
            context.translateBy(x: -paper.width / 2, y: -paper.height / 2)
            context.scaleBy(x: unit, y: unit)
            switch rotation {
            case 90:
                context.translateBy(x: 0, y: crop.width)
                context.rotate(by: -.pi / 2)
            case 180:
                context.translateBy(x: crop.width, y: crop.height)
                context.rotate(by: .pi)
            case 270:
                context.translateBy(x: crop.height, y: 0)
                context.rotate(by: .pi / 2)
            default: break
            }
            context.translateBy(x: -crop.minX, y: -crop.minY)
            context.clip(to: crop)
            // PDFKit paints both the original page and its visible annotations/widgets.
            // Cancel its media-box transform because the visible crop and rotation are already in the CTM.
            context.concatenate(page.transform(for: .mediaBox).inverted())
            page.draw(with: .mediaBox, to: context)
            return context
        }

        func band(
            width renderWidth: Int, height renderHeight: Int, top: Int, rows: Int, options: Options,
            cancelled: () -> Bool
        ) throws -> CGContext {
            try check(cancelled)
            let gray = options.colorMode == .grayscale
            let bitmap = try draw(width: renderWidth, height: renderHeight, top: top, rows: rows, gray: gray)
            guard options.effect > 0 else { return bitmap }
            guard let address = bitmap.data else { throw POSIXError(.ENOMEM) }
            let bytes = address.assumingMemoryBound(to: UInt8.self)
            let channels = gray ? 1 : 4
            let strength = options.effect
            let contrast = 1 + 0.09 * strength
            let tone = (0...255).map { Int(((Double($0) - 148) * contrast + 148 - 2 * strength).rounded()) }
            let previewScale = min(1, Double(renderWidth) / Double(width))
            let edgeWidth = max(1, Int(Double(renderWidth) * 2.6 / paper.width))
            // Coordinates refer to final-resolution page pixels, independent of the strip height.
            let sourcePixelStep = (UInt64(width) << 20) / UInt64(renderWidth)
            for localY in 0..<rows {
                if localY.isMultiple(of: 32) { try check(cancelled) }
                let y = localY + top
                let sourceY = UInt32(UInt64(y) * UInt64(height) / UInt64(renderHeight))
                let rowSeed = seed ^ (sourceY &* 0x85eb_ca6b)
                let verticalEdgeDistance = min(y, renderHeight - 1 - y)
                let row = bytes.advanced(by: localY * bitmap.bytesPerRow)
                var sourceXFixed: UInt64 = 0
                for x in 0..<renderWidth {
                    var noiseHash = rowSeed ^ (UInt32(sourceXFixed >> 20) &* 0x9e37_79b9)
                    noiseHash ^= noiseHash >> 16
                    noiseHash &*= 0x7feb_352d
                    noiseHash ^= noiseHash >> 15
                    let edgeDistance = min(verticalEdgeDistance, min(x, renderWidth - 1 - x))
                    let shadow =
                        edgeDistance < edgeWidth ? 10 * Double(edgeWidth - edgeDistance) / Double(edgeWidth) : 0
                    let grain = (Double(noiseHash & 255) / 255 - 0.53) * 11 * previewScale
                    let toneOffset = Int((strength * (grain - shadow)).rounded())
                    let pixel = row.advanced(by: x * channels)
                    pixel[0] = UInt8(clamping: tone[Int(pixel[0])] + toneOffset)
                    if !gray {
                        pixel[1] = UInt8(clamping: tone[Int(pixel[1])] + toneOffset)
                        pixel[2] = UInt8(clamping: tone[Int(pixel[2])] + toneOffset)
                    }
                    sourceXFixed += sourcePixelStep
                }
            }
            return bitmap
        }

        /// Projection profiles, as used by the suite's scan processor. Repeated text lines
        /// must independently agree on both halves of the page before a correction is applied.
        private static func skew(_ bitmap: CGContext, _ cancelled: () -> Bool) throws -> Double? {
            guard let pixels = bitmap.data?.assumingMemoryBound(to: UInt8.self) else { return nil }
            let pixelWidth = bitmap.width
            let pixelHeight = bitmap.height
            guard min(pixelWidth, pixelHeight) >= 90 else { return nil }
            let insetX = pixelWidth / 24
            let insetY = pixelHeight / 24
            typealias Point = (x: Float, y: Float)
            var left: [Point] = []
            var right: [Point] = []
            for y in insetY..<(pixelHeight - insetY) {
                if y.isMultiple(of: 40) { try check(cancelled) }
                for x in insetX..<(pixelWidth - insetX) where pixels[y * bitmap.bytesPerRow + x] < 145 {
                    let point = (Float(x - pixelWidth / 2), Float(y))
                    if x < pixelWidth / 2 { left.append(point) } else { right.append(point) }
                }
            }
            let coverage = Double(left.count + right.count) / Double(pixelWidth * pixelHeight)
            guard (0.006...0.25).contains(coverage) else { return nil }
            func estimate(_ points: [Point]) throws -> Double? {
                guard points.count >= 175 else { return nil }
                let samplingStride = max(1, points.count / 9000)
                let samples = Swift.stride(from: 0, to: points.count, by: samplingStride).map { points[$0] }
                let padding = pixelWidth / 12 + 3
                var scores = [Double]()
                var histogram = [Int](repeating: 0, count: pixelHeight + 2 * padding)
                var peakRuns = [Int]()
                for angleStep in -20...20 {
                    if angleStep.isMultiple(of: 5) { try check(cancelled) }
                    for bin in histogram.indices { histogram[bin] = 0 }
                    let slope = Float(tan(Double(angleStep) * 0.2 * .pi / 180))
                    for point in samples { histogram[Int((point.y - slope * point.x).rounded()) + padding] += 1 }
                    let threshold = max(3, (histogram.max() ?? 0) / 3)
                    var score = 0.0
                    var bands = 0
                    var lastInk = -10
                    for (bin, count) in histogram.enumerated() {
                        score += Double(count * count)
                        if count >= threshold {
                            if bin - lastInk >= 4 { bands += 1 }
                            lastInk = bin
                        }
                    }
                    scores.append(score)
                    peakRuns.append(bands)
                }
                guard let best = scores.indices.max(by: { scores[$0] < scores[$1] }), (1..<40).contains(best),
                    peakRuns[best] >= 3, scores[best] > scores[20] * 1.10
                else { return nil }
                let distant = scores.indices.filter { abs(best - $0) >= 5 }.map { scores[$0] }.max() ?? 0
                guard scores[best] > distant * 1.035 else { return nil }
                return Double(best - 20) * 0.2
            }
            guard let leftAngle = try estimate(left), let rightAngle = try estimate(right),
                abs(leftAngle - rightAngle) <= 0.6, abs(leftAngle + rightAngle) > 0.55
            else { return nil }
            return (leftAngle + rightAngle) / 2
        }
    }

    /// A PDF page has exactly one image stream. Direct zlib output keeps mixed page sizes
    /// and large-format sheets bounded by one working strip, even while the file is open.
    private final class ImagePDF {
        let handle: FileHandle
        var position: Int64 = 0
        var offsets: [Int64] = [0]
        init(handle: FileHandle) { self.handle = handle }
        func write(_ data: Data) throws {
            try handle.write(contentsOf: data)
            position += Int64(data.count)
            guard position < 10_000_000_000 else { throw POSIXError(.EFBIG) }
        }
        func text(_ string: String) throws { try write(Data(string.utf8)) }
        func object(_ id: Int) throws {
            precondition(id == offsets.count)
            offsets.append(position)
            try text("\(id) 0 obj\n")
        }
        func begin(count: Int) throws {
            try text("%PDF-1.6\n%âãÏÓ\n")
            try object(1)
            try text("<< /Type /Catalog /Pages 2 0 R >>\nendobj\n")
            try object(2)
            try text("<< /Type /Pages /Count \(count) /Kids [")
            for i in 0..<count { try text("\(3 + i * 4) 0 R ") }
            try text("] >>\nendobj\n")
        }
        private func number(_ value: CGFloat) -> String {
            String(format: "%.8f", locale: Locale(identifier: "en_US_POSIX"), Double(value))
        }
        func page(_ index: Int, sheet: Sheet, options: Options, cancelled: () -> Bool) throws {
            let pageID = 3 + index * 4
            let contentID = pageID + 1
            let imageID = pageID + 2
            let lengthID = pageID + 3
            let gray = options.colorMode == .grayscale
            let unit = max(1, ceil(max(sheet.paper.width, sheet.paper.height) / 14_400))
            // Keep media-box coordinates in the PDF range; UserUnit retains the physical paper size.
            let mediaWidth = number(sheet.paper.width / unit)
            let mediaHeight = number(sheet.paper.height / unit)
            let content = "q \(mediaWidth) 0 0 \(mediaHeight) 0 0 cm /Scan Do Q\n"
            try object(pageID)
            try text(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 \(mediaWidth) \(mediaHeight)] /UserUnit \(number(unit)) /Resources << /XObject << /Scan \(imageID) 0 R >> >> /Contents \(contentID) 0 R >>\nendobj\n"
            )
            try object(contentID)
            try text("<< /Length \(content.utf8.count) >>\nstream\n\(content)endstream\nendobj\n")
            try object(imageID)
            try text(
                "<< /Type /XObject /Subtype /Image /Width \(sheet.width) /Height \(sheet.height) /ColorSpace /\(gray ? "DeviceGray" : "DeviceRGB") /BitsPerComponent 8 /Filter /FlateDecode /Length \(lengthID) 0 R >>\nstream\n"
            )
            let start = position
            var stream = z_stream()
            guard deflateInit_(&stream, Z_BEST_SPEED, ZLIB_VERSION, Int32(MemoryLayout<z_stream>.size)) == Z_OK else {
                throw POSIXError(.ENOMEM)
            }
            defer { deflateEnd(&stream) }
            var output = [UInt8](repeating: 0, count: 64 * 1024)
            func pump(finish: Bool) throws {
                try output.withUnsafeMutableBufferPointer { buffer in
                    repeat {
                        stream.next_out = buffer.baseAddress!
                        stream.avail_out = uInt(buffer.count)
                        let result = deflate(&stream, finish ? Z_FINISH : Z_NO_FLUSH)
                        guard result == Z_OK || result == Z_STREAM_END else { throw POSIXError(.EIO) }
                        let produced = buffer.count - Int(stream.avail_out)
                        if produced > 0 {
                            try write(Data(bytesNoCopy: buffer.baseAddress!, count: produced, deallocator: .none))
                        }
                        if result == Z_STREAM_END || (!finish && stream.avail_in == 0) { break }
                    } while true
                }
            }
            let stripRows = max(1, min(1024, (8 * 1024 * 1024) / (sheet.width * (gray ? 1 : 4))))
            var top = 0
            while top < sheet.height {
                let rows = min(sheet.height - top, stripRows)
                try autoreleasepool {
                    let bitmap = try sheet.band(
                        width: sheet.width, height: sheet.height, top: top, rows: rows, options: options,
                        cancelled: cancelled)
                    guard let pixels = bitmap.data?.assumingMemoryBound(to: UInt8.self) else {
                        throw POSIXError(.ENOMEM)
                    }
                    let channels = gray ? 1 : 3
                    // Quartz uses RGBX. Pack RGB in place, before releasing this strip.
                    if !gray {
                        for y in 0..<rows {
                            let sourceRow = pixels.advanced(by: y * bitmap.bytesPerRow)
                            let destinationRow = pixels.advanced(by: y * sheet.width * 3)
                            for x in 0..<sheet.width {
                                destinationRow[x * 3] = sourceRow[x * 4]
                                destinationRow[x * 3 + 1] = sourceRow[x * 4 + 1]
                                destinationRow[x * 3 + 2] = sourceRow[x * 4 + 2]
                            }
                        }
                    }
                    stream.next_in = pixels
                    stream.avail_in = uInt(rows * sheet.width * channels)
                    try withExtendedLifetime(bitmap) { try pump(finish: false) }
                    stream.next_in = nil
                }
                top += rows
            }
            try pump(finish: true)
            let size = position - start
            try text("\nendstream\nendobj\n")
            try object(lengthID)
            try text("\(size)\nendobj\n")
        }
        func end() throws {
            let xref = position
            try text("xref\n0 \(offsets.count)\n0000000000 65535 f \n")
            for offset in offsets.dropFirst() { try text(String(format: "%010lld 00000 n \n", offset)) }
            try text("trailer\n<< /Size \(offsets.count) /Root 1 0 R >>\nstartxref\n\(xref)\n%%EOF\n")
        }
    }
}
