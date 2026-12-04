import AppKit
import PDFKit

/// PDFView stretches a screen-resolution bitmap of a stamp even when its PDF appearance contains
/// the full image. Redraw the paper and overlapping annotations within the stamp at the current zoom.
final class StampPreview: NSView {
    private weak var page: PDFPage?
    private weak var pdfView: PDFView?
    private var stampBounds: [CGRect] = []

    init(page: PDFPage, pdfView: PDFView) {
        self.page = page
        self.pdfView = pdfView
        super.init(frame: .zero)
        setAccessibilityElement(false)
        refresh()
    }

    required init?(coder: NSCoder) { nil }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func refresh() {
        stampBounds = page?.annotations.compactMap { annotation in
            guard annotation.shouldDisplay, annotation.isKind(.stamp), !(annotation is PageOverlay),
                  annotation is ImageStampAnnotation || annotation.hasAppearanceStream else { return nil }
            return annotation.bounds
        } ?? []
        isHidden = stampBounds.isEmpty
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let page, page.displaysAnnotations, let pdfView, let context = NSGraphicsContext.current?.cgContext else { return }
        // PDFKit positions and rotates this view with the page. Its local origin is the display box's origin.
        let box = page.bounds(for: pdfView.displayBox)
        let dirty = dirtyRect.offsetBy(dx: box.minX, dy: box.minY)
        let areas = stampBounds.filter { $0.intersects(dirty) }
        guard !areas.isEmpty else { return }
        context.saveGState()
        defer { context.restoreGState() }
        context.translateBy(x: -box.minX, y: -box.minY)
        context.clip(to: areas)
        context.setFillColor(NSColor.white.cgColor)
        context.fill(dirty)
        // Draw in the original media-box coordinates even when the visible page is cropped.
        context.concatenate(page.transform(for: .mediaBox).inverted())
        page.draw(with: .mediaBox, to: context)
        for hit in pdfView.highlightedSelections ?? [] where areas.contains(where: { $0.intersects(hit.bounds(for: page)) }) {
            hit.draw(for: page, with: .mediaBox, active: false)
        }
        pdfView.currentSelection?.draw(for: page, with: .mediaBox, active: window?.isKeyWindow == true)
    }
}
