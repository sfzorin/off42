import AppKit
import Shared

extension DocWindowController {
    /// The PNG owns the recipe, so it survives standard DOCX image round trips.
    var selectedTechnicalElement: (index: Int, element: TechnicalElement)? {
        let view = activeTextView
        guard let storage = view.textStorage, storage.length > 0 else { return nil }
        let selected = view.selectedRange()
        var indices = [selected.location]
        if selected.length == 0, selected.location > 0 { indices.append(selected.location - 1) }
        if headerEditor == nil, let index = selectedImageIndex { indices.insert(index, at: 0) }
        for index in indices where index >= 0 && index < storage.length {
            guard let attachment = storage.attribute(.attachment, at: index, effectiveRange: nil) as? NSTextAttachment,
                  let data = attachment.fileWrapper?.regularFileContents,
                  var element = TechnicalElement.fromPNG(data) else { continue }
            if attachment.bounds.width > 0 { element.widthMM = attachment.bounds.width * 25.4 / 72 }
            return (index, element)
        }
        return nil
    }

    @objc func insertTechnicalElementAction(_ sender: Any?) {
        guard let window else { return }
        let view = activeTextView
        let range = view.selectedRange()
        let value = view.textStorage.flatMap { storage -> String? in
            guard range.location != NSNotFound, NSMaxRange(range) <= storage.length else { return nil }
            return (storage.string as NSString).substring(with: range)
        } ?? ""
        TechnicalElementDialog.present(in: window, initialValue: value) { [weak self, weak view] element, render in
            guard let self, let view else { return }
            self.applyTechnicalElement(element, render: render, in: view, range: range, replacing: false)
        }
    }

    @objc func editTechnicalElementAction(_ sender: Any?) {
        guard let window, let selected = selectedTechnicalElement else { return }
        let view = activeTextView
        let range = NSRange(location: selected.index, length: 1)
        let original = view.textStorage?.attribute(.attachment, at: selected.index, effectiveRange: nil) as? NSTextAttachment
        TechnicalElementDialog.present(in: window, initial: selected.element) { [weak self, weak view] element, render in
            guard let self, let view, let storage = view.textStorage, NSMaxRange(range) <= storage.length,
                  storage.attribute(.attachment, at: range.location, effectiveRange: nil) as? NSTextAttachment === original else { return }
            self.applyTechnicalElement(element, render: render, in: view, range: range, replacing: true)
        }
    }

    /// Shared native command path for the dialog and behavioral regression scenarios.
    @discardableResult
    func applyTechnicalElement(_ element: TechnicalElement, render: TechnicalRender, in view: NSTextView,
                               range: NSRange, replacing: Bool) -> Bool {
        guard let storage = view.textStorage, range.location != NSNotFound, range.location >= 0,
              range.length >= 0, range.location <= storage.length, range.length <= storage.length - range.location,
              let image = NSImage(data: render.pngData) else { return false }
        let attachment = NSTextAttachment()
        attachment.fileWrapper = FileWrapper(regularFileWithContents: render.pngData)
        attachment.fileWrapper?.preferredFilename = "technical.png"
        attachment.attachmentCell = ImageCell(imageCell: image)
        attachment.bounds = NSRect(origin: .zero, size: render.sizePoints)
        let result = NSMutableAttributedString(attachment: attachment)
        var attrs = view.typingAttributes.filter { $0.key == .paragraphStyle }
        var props = DocImage()
        if replacing, range.length == 1, range.location < storage.length {
            attrs = storage.attributes(at: range.location, effectiveRange: nil)
            attrs.removeValue(forKey: .attachment)
            attrs.removeValue(forKey: .docField)
            if let old = attrs[.docImage] as? DocImage { props = old.duplicate() }
        }
        props.ink = false
        attrs[.docImage] = props
        result.addAttributes(attrs, range: NSRange(location: 0, length: result.length))
        guard view.shouldChangeText(in: range, replacementString: result.string) else { return false }
        view.breakUndoCoalescing()
        storage.replaceCharacters(in: range, with: result)
        view.didChangeText()
        view.setSelectedRange(NSRange(location: range.location, length: 1))
        view.undoManager?.setActionName(replacing ? L("Edit Symbol or Code") : L("Insert Symbol or Code"))
        if headerEditor == nil {
            paged.layoutAll()
            selectImage(range.location)
        }
        window?.makeFirstResponder(view)
        return true
    }

    /// Keep the command discoverable on selected inline objects without a permanent panel.
    func textView(_ view: NSTextView, menu: NSMenu, for event: NSEvent, at charIndex: Int) -> NSMenu? {
        if let storage = view.textStorage, charIndex >= 0, charIndex < storage.length,
           let attachment = storage.attribute(.attachment, at: charIndex, effectiveRange: nil) as? NSTextAttachment,
           let data = attachment.fileWrapper?.regularFileContents, TechnicalElement.fromPNG(data) != nil {
            view.setSelectedRange(NSRange(location: charIndex, length: 1))
            if headerEditor == nil { selectImage(charIndex) }
            let item = NSMenuItem(title: L("Edit Symbol or Code…"), action: #selector(editTechnicalElementAction(_:)), keyEquivalent: "")
            item.target = self
            menu.insertItem(item, at: 0)
            menu.insertItem(.separator(), at: 1)
        }
        return menu
    }
}
