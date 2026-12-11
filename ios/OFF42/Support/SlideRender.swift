import PDFKit
import SwiftUI
import UIKit

/// The deck an editor shows, for drawing its slides as PPT42 prints them (pictures, shapes, tables and fonts).
struct SlideSource: Equatable {
    let bytes: Data
    let ext: String
}

extension EnvironmentValues {
    @Entry var slideSource: SlideSource? = nil
}

/// Slides drawn by the engine: the deck is laid out once per version of its bytes (presentationPdf with hidden
/// slides, so page n is slide n) and each page is drawn at the size asked for. Pictures are kept for the open deck.
actor SlideRenderer {
    static let shared = SlideRenderer()

    private var key: Int?
    private var document: PDFDocument?
    private var loading: Task<PDFDocument?, Never>?
    private var images: [String: UIImage] = [:]

    private func deck(_ source: SlideSource) async -> PDFDocument? {
        let key = source.bytes.hashValue
        if key == self.key, let loading { return await loading.value }
        self.key = key
        images = [:]
        let task = Task.detached(priority: .userInitiated) { () -> PDFDocument? in
            guard let pdf = try? presentationPdf(bytes: source.bytes, from: source.ext, options: #"{"hidden":true}"#) else { return nil }
            return PDFDocument(data: pdf)
        }
        loading = task
        let document = await task.value
        if self.key == key { self.document = document }
        return document
    }

    /// Slide `index` as a picture `width` points wide (at the screen's scale), or nil when the engine cannot draw it.
    func image(_ source: SlideSource, index: Int, width: CGFloat, scale: CGFloat) async -> UIImage? {
        let name = "\(source.bytes.hashValue)/\(index)/\(Int(width * scale))"
        if let image = images[name] { return image }
        guard let document = await deck(source), let page = document.page(at: index) else { return nil }
        let bounds = page.bounds(for: .mediaBox)
        guard bounds.width > 0 else { return nil }
        let pixels = CGSize(width: width * scale, height: width * scale * bounds.height / bounds.width)
        let image = page.thumbnail(of: pixels, for: .mediaBox)
        images[name] = image
        return image
    }
}

/// The engine's drawing of a slide over the outline card (which stays for VoiceOver and while it is drawn).
struct RenderedSlide: ViewModifier {
    @Environment(\.slideSource) private var source
    @Environment(\.displayScale) private var scale
    let index: Int
    let width: CGFloat
    @State private var image: UIImage?

    func body(content: Content) -> some View {
        ZStack(alignment: .top) {
            content.opacity(image == nil ? 1 : 0)
            if let image {
                Image(uiImage: image)
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    .frame(width: width)
                    .accessibilityHidden(true)
            }
        }
        .frame(height: image.map { width * $0.size.height / max($0.size.width, 1) }, alignment: .top)
        .clipped()
        .task(id: "\(source?.bytes.hashValue ?? 0)/\(index)/\(Int(width))") {
            guard let source else { image = nil; return }
            let drawn = await SlideRenderer.shared.image(source, index: index, width: width, scale: scale)
            if !Task.isCancelled { image = drawn }
        }
    }
}
