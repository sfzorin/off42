import AppKit
import CoreImage
import Shared
import Vision

/// Object tool (approved 2026-12-08): a click selects the object under the pointer with Vision's foreground
/// instances, darkens the rest and opens a popover beside it: Remove Background, Copy, Select Background, Refine.
extension ImageWindowController {
    func objectClicked(at p: CGPoint) {
        guard let image = base else { return }
        let generation = editGeneration
        canvas.markup.dimsOutsideSelection = false
        window?.subtitle = L("Finding the object…")
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let mask = Self.objectMask(in: image, at: p)
            DispatchQueue.main.async {
                guard let self, self.base === image, self.editGeneration == generation else { return }
                self.updateSubtitle()
                guard let mask, let selection = Self.selection(from: mask) else {
                    self.banner.show(.info, L("No object found here. Try clicking the middle of the object."))
                    return
                }
                self.canvas.markup.pixelSelection = selection
                self.canvas.markup.dimsOutsideSelection = true
                self.showObjectPopover(for: selection)
            }
        }
    }

    /// Mask (white = object) of the foreground instance under `p` (top-left pixel coordinates), image size.
    static func objectMask(in image: CGImage, at p: CGPoint) -> CGImage? {
        let request = VNGenerateForegroundInstanceMaskRequest()
        let handler = VNImageRequestHandler(cgImage: image)
        guard (try? handler.perform([request])) != nil, let result = request.results?.first, !result.allInstances.isEmpty else { return nil }
        // The instance label under the point (the label map is smaller than the image).
        let labels = result.instanceMask
        CVPixelBufferLockBaseAddress(labels, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(labels, .readOnly) }
        let lw = CVPixelBufferGetWidth(labels), lh = CVPixelBufferGetHeight(labels)
        let x = min(lw - 1, max(0, Int(p.x / CGFloat(image.width) * CGFloat(lw))))
        let y = min(lh - 1, max(0, Int(p.y / CGFloat(image.height) * CGFloat(lh))))
        guard let row = CVPixelBufferGetBaseAddress(labels)?.advanced(by: y * CVPixelBufferGetBytesPerRow(labels)) else { return nil }
        let label = Int(row.assumingMemoryBound(to: UInt8.self)[x])
        guard label != 0, result.allInstances.contains(label),
              let buffer = try? result.generateScaledMaskForImage(forInstances: IndexSet(integer: label), from: handler) else { return nil }
        let ci = CIImage(cvPixelBuffer: buffer)
        return Adjustments.context.createCGImage(ci, from: ci.extent, format: .L8, colorSpace: CGColorSpaceCreateDeviceGray())
    }

    /// A pixel selection from a grey mask: bounds of the pixels over half-white (top-left coordinates).
    static func selection(from mask: CGImage) -> PixelSelection? {
        let size = CGSize(width: mask.width, height: mask.height)
        guard let ctx = PixelSelection.grayContext(size), let data = ctx.data else { return nil }
        ctx.draw(mask, in: CGRect(origin: .zero, size: size))
        let bytes = data.assumingMemoryBound(to: UInt8.self), stride = ctx.bytesPerRow
        var minX = Int.max, minY = Int.max, maxX = -1, maxY = -1
        for y in 0..<mask.height {
            let row = bytes + y * stride
            for x in 0..<mask.width where row[x] > 127 {
                minX = min(minX, x); maxX = max(maxX, x); minY = min(minY, y); maxY = max(maxY, y)
            }
        }
        guard maxX >= minX, maxY >= minY, let normalized = ctx.makeImage() else { return nil }
        // Bitmap rows run from the top: the bounds are already in top-left coordinates.
        return PixelSelection(mask: normalized, outline: nil, bounds: CGRect(x: minX, y: minY, width: maxX - minX + 1, height: maxY - minY + 1))
    }

    func showObjectPopover(for selection: PixelSelection) {
        let vc = NSViewController()
        func button(_ title: String, _ symbol: String, _ id: String, _ action: @escaping () -> Void) -> NSButton {
            let b = ActionButton(symbol: symbol, toolTip: title, handler: action)
            b.title = title
            b.imagePosition = .imageLeading
            b.contentTintColor = .labelColor
            b.alignment = .left
            b.isBordered = false
            b.identifier = NSUserInterfaceItemIdentifier("IMG42.object.\(id)")
            return b
        }
        let popover = NSPopover()
        popover.behavior = .transient
        let close = { [weak popover] in popover?.performClose(nil) }
        let stack = NSStackView(views: [
            button(L("Remove Background"), "person.and.background.dotted", "removeBackground") { [weak self] in close(); self?.removeObjectBackground() },
            button(L("Copy"), "doc.on.doc", "copy") { [weak self] in close(); self?.copy(nil) },
            button(L("Select Background"), "rectangle.dashed", "selectBackground") { [weak self] in
                close(); self?.invertSelectionAction(nil)
            },
            button(L("Refine with Brush"), "lasso", "refine") { [weak self] in
                close(); self?.canvas.markup.dimsOutsideSelection = false; self?.markupBar.setTool(.smartLasso)
            },
        ])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 4
        stack.edgeInsets = NSEdgeInsets(top: 10, left: 12, bottom: 10, right: 12)
        vc.view = stack
        popover.contentViewController = vc
        let visible = canvas.markup.visibleRect
        let r = selection.bounds.intersection(visible)
        popover.show(relativeTo: r.isNull || r.isEmpty ? visible : r, of: canvas.markup, preferredEdge: .maxX)
    }

    /// Keeps the selected object on a transparent background (one Undo step).
    func removeObjectBackground() {
        guard let image = base, let selection = canvas.markup.pixelSelection,
              let out = ImageLoader.render(size: CGSize(width: image.width, height: image.height), colorSpace: image.colorSpace.flatMap { $0.model == .rgb ? $0 : nil }, { ctx in
                  let r = CGRect(x: 0, y: 0, width: image.width, height: image.height)
                  ctx.clip(to: r, mask: selection.mask)
                  ctx.draw(image, in: r)
              }) else { return }
        canvas.markup.dimsOutsideSelection = false
        replaceBase(out, transform: nil, name: L("Remove Background"))
    }
}
