import PDFKit
import UIKit

extension AppModel {
    func importScanPages(_ urls: [URL]) async {
        guard !urls.isEmpty else { return }
        busy += 1
        defer { busy -= 1 }
        do {
            let pdf = try await Engine.run {
                try ScanPDF.make(count: urls.count) { index in
                    let url = urls[index]
                    let scoped = url.startAccessingSecurityScopedResource()
                    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                    return try UIImage(data: Data(contentsOf: url))
                }
            }
            await addScan(pdf)
        } catch {
            notify(error.localizedDescription, error: true)
        }
    }
}

enum ScanPDF {
    static func make(count: Int, image: (Int) throws -> UIImage?) throws -> Data {
        let pdf = PDFDocument()
        for index in 0..<count {
            try autoreleasepool {
                guard let image = try image(index), let page = PDFPage(image: image) else {
                    throw CocoaError(.fileReadCorruptFile)
                }
                pdf.insert(page, at: index)
            }
        }
        guard pdf.pageCount > 0, let data = pdf.dataRepresentation() else { throw CocoaError(.fileWriteUnknown) }
        return data
    }
}
