import AppKit
import Shared
import PDFKit

/// A vector appearance and a portable recipe. PDFKit reopens stamps as PDFAnnotation;
/// the custom PDF key lets that ordinary annotation return to the same editor.
final class TechnicalElementAnnotation: PDFAnnotation {
    static let recipeKey = PDFAnnotationKey(rawValue: "/Suite42TechnicalElement")
    let element: TechnicalElement
    let vectorData: Data
    private let vectorDocument: CGPDFDocument

    init(element: TechnicalElement, pdfData: Data, bounds: CGRect) throws {
        guard let provider = CGDataProvider(data: pdfData as CFData), let vector = CGPDFDocument(provider), vector.page(at: 1) != nil else {
            throw TechnicalElementError(L("Could not render the symbol or code."))
        }
        self.element = element; vectorData = pdfData; vectorDocument = vector
        super.init(bounds: bounds, forType: .stamp, withProperties: nil)
        setValue(element.encodedDescription, forAnnotationKey: Self.recipeKey)
        contents = element.symbolID.map { id in TechnicalSymbols.all.first { $0.id == id }?.name ?? id } ?? element.value
        userName = NSFullUserName(); modificationDate = Date()
    }

    required init?(coder: NSCoder) { nil }

    override func draw(with box: PDFDisplayBox, in context: CGContext) {
        guard let page = vectorDocument.page(at: 1) else { return }
        context.saveGState(); defer { context.restoreGState() }
        context.setBlendMode(.normal)
        context.concatenate(page.getDrawingTransform(.mediaBox, rect: bounds, rotate: 0, preserveAspectRatio: false))
        context.drawPDFPage(page)
    }
}

extension PDFAnnotation {
    var technicalElement: TechnicalElement? {
        guard let description = value(forAnnotationKey: TechnicalElementAnnotation.recipeKey) as? String,
              var element = TechnicalElement.fromDescription(description) else { return nil }
        // An ordinary resize in the PDF editor remains the starting physical width on re-edit.
        element.widthMM = bounds.width * 25.4 / 72
        return element
    }
}

extension EditorWindowController {
    @objc func insertTechnicalElementAction(_ sender: Any?) {
        guard let window, let page = pdfView.currentPage, pdf?.isLocked == false else { return }
        TechnicalElementDialog.present(in: window, initialValue: pdfView.currentSelection?.string ?? "") { [weak self, weak page] element, render in
            guard let self, let page, page.document === self.pdf else { return }
            do { try self.insertTechnicalElement(element, render: render, on: page) }
            catch { self.presentError(error) }
        }
    }

    func insertTechnicalElement(_ element: TechnicalElement, render: TechnicalRender, on page: PDFPage) throws {
        let box = page.bounds(for: .cropBox)
        let bounds = CGRect(x: box.midX - render.sizePoints.width / 2, y: box.midY - render.sizePoints.height / 2,
                            width: render.sizePoints.width, height: render.sizePoints.height)
        guard box.contains(bounds) else { throw TechnicalElementError(L("The symbol or code is larger than this page. Choose a smaller width.")) }
        let annotation = try TechnicalElementAnnotation(element: element, pdfData: render.pdfData, bounds: bounds)
        add(annotation, to: page, name: L("Insert Symbol or Code"))
        setTool(.select); pdfView.selectAnnotation(annotation, on: page)
    }

    @objc func editTechnicalElementAction(_ sender: Any?) {
        guard let annotation = pdfView.selectedAnnotation, let page = pdfView.selectedPage else { return }
        editTechnicalElement(annotation, on: page)
    }

    func editTechnicalElement(_ annotation: PDFAnnotation, on page: PDFPage) {
        guard let window, let initial = annotation.technicalElement else { return }
        TechnicalElementDialog.present(in: window, initial: initial) { [weak self, weak page, weak annotation] element, render in
            guard let self, let page, let annotation, page.document === self.pdf,
                  page.annotations.contains(where: { $0 === annotation }) else { return }
            do {
                let bounds = CGRect(origin: annotation.bounds.origin, size: render.sizePoints)
                guard page.bounds(for: .cropBox).contains(bounds) else {
                    throw TechnicalElementError(L("The symbol or code does not fit at this position. Choose a smaller width or move it first."))
                }
                let replacement = try TechnicalElementAnnotation(element: element, pdfData: render.pdfData, bounds: bounds)
                replacement.userName = annotation.userName
                replacement.shouldDisplay = annotation.shouldDisplay; replacement.shouldPrint = annotation.shouldPrint
                self.replaceTechnicalElement(annotation, with: replacement, on: page)
            } catch { self.presentError(error) }
        }
    }

    /// Replacing in place retains the drawing order; one inverse replacement is one Undo entry.
    private func replaceTechnicalElement(_ old: PDFAnnotation, with new: PDFAnnotation, on page: PDFPage) {
        pdfView.selectAnnotation(nil)
        var annotations = page.annotations
        guard let index = annotations.firstIndex(where: { $0 === old }) else { return }
        annotations[index] = new
        page.annotations.forEach { page.removeAnnotation($0) }
        annotations.forEach { page.addAnnotation($0) }
        pdfView.annotationsChanged(on: page); sidebar.thumbnails.refresh(page)
        setTool(.select); pdfView.selectAnnotation(new, on: page)
        undo?.registerUndo(withTarget: self) { $0.replaceTechnicalElement(new, with: old, on: page) }
        undo?.setActionName(L("Edit Symbol or Code"))
    }
}
