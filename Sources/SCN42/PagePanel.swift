import AppKit
import Shared

/// Inspector › Page (approved 2026-12-08): the selected page's clean-up, colour and rotation, Delete, Rescan This
/// Page and the recognised text. Several selected pages are changed together.
final class PagePanelController: NSViewController {
    weak var owner: ScanWindowController?
    private let pageTitle = NSTextField(labelWithString: "")
    private let enhancement = NSPopUpButton()
    private let color = NSPopUpButton()
    private let textView = NSTextView()
    private let textScroll = NSScrollView()
    private let recognize = NSButton(title: L("Recognize Text"), target: nil, action: #selector(ScanWindowController.recognizeTextAction(_:)))
    private let empty = NSTextField(wrappingLabelWithString: L("Select a page in the list to see its settings."))
    private var content: NSStackView!

    override func loadView() {
        pageTitle.font = .systemFont(ofSize: 13, weight: .semibold)
        for e in Enhancement.allCases { enhancement.addItem(withTitle: e.title); enhancement.lastItem?.tag = e.rawValue + 1 }
        for c in ColorMode.allCases { color.addItem(withTitle: c.title); color.lastItem?.tag = c.rawValue + 1 }
        for p in [enhancement, color] {
            p.controlSize = .small
            p.target = self
        }
        enhancement.action = #selector(enhancementChosen)
        color.action = #selector(colorChosen)
        enhancement.identifier = NSUserInterfaceItemIdentifier("SCN42.page.cleanup")
        color.identifier = NSUserInterfaceItemIdentifier("SCN42.page.colour")
        let grid = NSGridView(views: [[label(L("Clean-up:")), enhancement], [label(L("Colour:")), color]])
        grid.column(at: 0).xPlacement = .trailing
        grid.rowAlignment = .firstBaseline
        grid.rowSpacing = 8

        func icon(_ c: Command) -> NSButton {
            let b = NSButton(image: NSImage.suite(c.symbol ?? "circle", c.shortLabel) ?? NSImage(), target: nil, action: c.action)
            b.bezelStyle = .texturedRounded
            b.toolTip = c.fullToolTip
            b.identifier = NSUserInterfaceItemIdentifier("SCN42.page.\(c.id)")
            return b
        }
        let actions = NSStackView(views: [icon(Cmd.rotateLeft), icon(Cmd.rotateRight), icon(Cmd.straighten), NSView(), icon(Cmd.deletePage)])
        actions.spacing = 6
        let rescan = NSButton(title: L("Rescan This Page"), target: nil, action: #selector(ScanWindowController.rescanPageAction(_:)))
        rescan.bezelStyle = .push
        rescan.identifier = NSUserInterfaceItemIdentifier("SCN42.page.rescan")

        textView.isEditable = false
        textView.isRichText = false
        textView.font = .systemFont(ofSize: 12)
        textView.textContainerInset = NSSize(width: 4, height: 6)
        textView.isVerticallyResizable = true
        textView.autoresizingMask = [.width]
        textView.setAccessibilityLabel(L("Recognised text"))
        textScroll.documentView = textView
        textScroll.hasVerticalScroller = true
        textScroll.borderType = .bezelBorder
        textScroll.translatesAutoresizingMaskIntoConstraints = false
        textScroll.heightAnchor.constraint(greaterThanOrEqualToConstant: 140).isActive = true
        recognize.bezelStyle = .push
        recognize.controlSize = .small

        content = NSStackView(views: [pageTitle, grid, actions, rescan, Inspector42.header(L("Text")), textScroll, recognize])
        content.orientation = .vertical
        content.alignment = .leading
        content.spacing = 10
        for v in [actions, textScroll] { v.widthAnchor.constraint(equalTo: content.widthAnchor, constant: -32).isActive = true }
        content.edgeInsets = NSEdgeInsets(top: 12, left: 16, bottom: 16, right: 16)
        empty.textColor = .secondaryLabelColor
        empty.alignment = .center
        let root = NSStackView(views: [content, empty])
        root.orientation = .vertical
        root.alignment = .centerX
        root.detachesHiddenViews = true
        root.edgeInsets = NSEdgeInsets(top: 0, left: 0, bottom: 0, right: 0)
        content.widthAnchor.constraint(equalTo: root.widthAnchor).isActive = true
        empty.widthAnchor.constraint(lessThanOrEqualTo: root.widthAnchor, constant: -40).isActive = true
        let scroll = NSScrollView()
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        let flipped = FlippedView()
        flipped.translatesAutoresizingMaskIntoConstraints = false
        root.translatesAutoresizingMaskIntoConstraints = false
        flipped.addSubview(root)
        scroll.documentView = flipped
        NSLayoutConstraint.activate([
            root.leadingAnchor.constraint(equalTo: flipped.leadingAnchor), root.trailingAnchor.constraint(equalTo: flipped.trailingAnchor),
            root.topAnchor.constraint(equalTo: flipped.topAnchor), root.bottomAnchor.constraint(equalTo: flipped.bottomAnchor),
            flipped.widthAnchor.constraint(equalTo: scroll.contentView.widthAnchor),
        ])
        view = scroll
        update()
    }

    private func label(_ s: String) -> NSTextField {
        let t = NSTextField(labelWithString: s)
        t.textColor = .secondaryLabelColor
        return t
    }

    /// Shows the target pages (the selection, else the page on screen).
    func update() {
        guard isViewLoaded, let owner else { return }
        let targets = owner.targetPages
        content.isHidden = targets.isEmpty
        empty.isHidden = !targets.isEmpty
        guard let first = targets.first else { return }
        let index = (owner.pages.firstIndex { $0 === first } ?? 0) + 1
        pageTitle.stringValue = targets.count == 1 ? L("Page %d of %d", index, owner.pages.count) : pagesText(targets.count)
        let enh = Set(targets.map(\.options.enhancement)), col = Set(targets.map(\.options.colorMode))
        enhancement.selectItem(withTag: enh.count == 1 ? enh.first!.rawValue + 1 : -1)
        color.selectItem(withTag: col.count == 1 ? col.first!.rawValue + 1 : -1)
        let lines = targets.count == 1 ? first.text : nil
        textView.string = lines.map { $0.map(\.text).joined(separator: "\n") } ?? ""
        textScroll.isHidden = lines == nil
        recognize.isHidden = lines != nil
    }

    @objc private func enhancementChosen() { owner?.enhancementAction(enhancement.selectedItem) }
    @objc private func colorChosen() { owner?.pageColorAction(color.selectedItem) }
}
