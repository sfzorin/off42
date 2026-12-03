import AppKit
import Shared

/// The start window: finished results to pick from, each with the sheet to buy and its analogs, a search by the
/// number printed on the pack, and two equally visible shelves: home and office, warehouse and production.
final class GalleryWindowController: NSWindowController, NSWindowDelegate {
    private let content = GalleryView()

    init() {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1060, height: 780),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.title = L("New Label")
        window.titlebarAppearsTransparent = true
        window.minSize = NSSize(width: 640, height: 480)
        window.setFrameAutosaveName("LBL42Gallery")
        window.identifier = NSUserInterfaceItemIdentifier("LBL42Gallery")
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = true
        scroll.backgroundColor = .windowBackgroundColor
        scroll.documentView = content
        scroll.contentView.postsFrameChangedNotifications = true
        window.contentView = scroll
        super.init(window: window)
        window.delegate = self
        window.center()
        NotificationCenter.default.addObserver(forName: NSView.frameDidChangeNotification, object: scroll.contentView, queue: .main) { [weak self] _ in
            self?.fit()
        }
        content.load()
        fit()
    }

    required init?(coder: NSCoder) { fatalError() }

    private func fit() {
        guard let clip = (window?.contentView as? NSScrollView)?.contentView else { return }
        content.relayout(width: clip.bounds.width)
    }

    override func showWindow(_ sender: Any?) {
        content.refreshRecent()
        super.showWindow(sender)
        fit()
        window?.makeFirstResponder(content.search)
    }
}

/// Builds a new document from a template or a bare catalogue sheet.
enum Starter {
    static func open(template id: String) {
        do {
            let model = try LabelCore.template(id, lang: LabelFile.coreLanguage)
            (NSDocumentController.shared as? LabelDocumentController)?.openUntitled(model)
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// The blank template laid out for a catalogue sheet (its shape and proportions); scaled when no layout fits.
    static func open(stock: StockInfo) {
        do {
            if let fitted = try? LabelCore.variants("blank", lang: LabelFile.coreLanguage, stock: stock.id).first?.document {
                (NSDocumentController.shared as? LabelDocumentController)?.openUntitled(fitted)
                return
            }
            var model = try LabelCore.template("blank", lang: LabelFile.coreLanguage)
            let sx = stock.width / model.label.width, sy = stock.height / model.label.height
            for i in model.elements.indices {
                model.elements[i].x = (model.elements[i].x * sx * 100).rounded() / 100
                model.elements[i].width = (model.elements[i].width * sx * 100).rounded() / 100
                model.elements[i].y = (model.elements[i].y * sy * 100).rounded() / 100
                model.elements[i].height = (model.elements[i].height * sy * 100).rounded() / 100
            }
            model.label = LabelSize(width: stock.width, height: stock.height, shape: stock.shape ?? "rectangle")
            model.output.target = "sheet"
            model.output.stock = stock.id
            (NSDocumentController.shared as? LabelDocumentController)?.openUntitled(model)
        } catch {
            NSAlert(error: error).runModal()
        }
    }
}

private final class GalleryView: NSView, NSSearchFieldDelegate {
    override var isFlipped: Bool { true }

    let search = NSSearchField()
    private let icon = NSImageView()
    private let title = NSTextField(labelWithString: "LBL42")
    private let tagline = NSTextField(labelWithString: L("Labels on A4 sheets and on label printers"))
    private let openButton = NSButton(title: L("Open…"), target: nil, action: #selector(NSDocumentController.openDocument(_:)))
    private let blankButton = NSButton(title: L("Blank Label"), target: nil, action: nil)
    private let resultsTitle = NSTextField(labelWithString: "")
    private var resultButtons: [NSButton] = []
    private var recentButtons: [NSButton] = []
    private let recentTitle = NSTextField(labelWithString: L("Recent"))
    private let homeTitle = NSTextField(labelWithString: L("Home and Office"))
    private let homeNote = NSTextField(wrappingLabelWithString: L("Jars, moving boxes, addresses, name labels, Wi-Fi cards and price tags."))
    private let proBand = ProBand()
    private let proTitle = NSTextField(labelWithString: L("Warehouse and Production"))
    private let proNote = NSTextField(wrappingLabelWithString: L("Articles with Data Matrix, bin locations, reels, cable flags, serial numbers and GS1. On A4 sheets or label printers: Zebra, TSC, Godex, Brother, SATO, Citizen."))
    private var homeCards: [TemplateCard] = []
    private var proCards: [TemplateCard] = []
    private var stocks: [StockInfo] = []

    override init(frame: NSRect) {
        super.init(frame: frame)
        icon.image = NSApp.applicationIconImage
        icon.imageScaling = .scaleProportionallyUpOrDown
        title.font = .systemFont(ofSize: 30, weight: .bold)
        tagline.font = .systemFont(ofSize: 15)
        tagline.textColor = .secondaryLabelColor
        search.placeholderString = L("Number on the pack or size, e.g. 01284 or 70x37")
        search.delegate = self
        search.sendsSearchStringImmediately = true
        search.setAccessibilityLabel(L("Find a label sheet"))
        blankButton.target = self
        blankButton.action = #selector(blank(_:))
        for b in [openButton, blankButton] { b.bezelStyle = .rounded; b.controlSize = .large }
        resultsTitle.font = .systemFont(ofSize: 13, weight: .semibold)
        recentTitle.font = .systemFont(ofSize: 13, weight: .semibold)
        recentTitle.textColor = .secondaryLabelColor
        homeTitle.font = .systemFont(ofSize: 22, weight: .bold)
        homeNote.textColor = .secondaryLabelColor
        proTitle.font = .systemFont(ofSize: 22, weight: .bold)
        proTitle.textColor = .white
        proNote.textColor = NSColor.white.withAlphaComponent(0.78)
        for v in [icon, title, tagline, search, openButton, blankButton, resultsTitle, recentTitle, homeTitle, homeNote, proBand] { addSubview(v) }
        proBand.addSubview(proTitle)
        proBand.addSubview(proNote)
    }

    required init?(coder: NSCoder) { fatalError() }

    func load() {
        let templates = (try? LabelCore.templates(lang: LabelFile.coreLanguage)) ?? []
        for info in templates {
            let card = TemplateCard(info: info, dark: info.shelf == "pro")
            if info.shelf == "pro" { proCards.append(card); proBand.addSubview(card) } else { homeCards.append(card); addSubview(card) }
        }
        refreshRecent()
    }

    func refreshRecent() {
        recentButtons.forEach { $0.removeFromSuperview() }
        recentButtons = NSDocumentController.shared.recentDocumentURLs.prefix(4).map { url in
            let b = NSButton(title: url.deletingPathExtension().lastPathComponent, target: self, action: #selector(openRecent(_:)))
            b.bezelStyle = .recessed
            b.image = Theme42.symbol("doc")
            b.imagePosition = .imageLeading
            b.identifier = NSUserInterfaceItemIdentifier(url.path)
            addSubview(b)
            return b
        }
        needsLayout = true
    }

    @objc private func openRecent(_ sender: NSButton) {
        guard let path = sender.identifier?.rawValue else { return }
        NSDocumentController.shared.openDocument(withContentsOf: URL(fileURLWithPath: path), display: true) { _, _, error in
            if let error { NSAlert(error: error).runModal() }
        }
    }

    @objc private func blank(_ sender: Any?) { Starter.open(template: "blank") }

    func controlTextDidChange(_ obj: Notification) { updateResults() }

    private func updateResults() {
        let q = search.stringValue.trimmingCharacters(in: .whitespaces)
        stocks = q.count < 2 ? [] : Array(((try? LabelCore.stocks(q)) ?? []).prefix(12))
        resultButtons.forEach { $0.removeFromSuperview() }
        resultButtons = stocks.enumerated().map { i, s in
            let b = NSButton(title: "\(s.name)  ·  " + L("%d per sheet", s.perSheet), target: self, action: #selector(pickStock(_:)))
            b.bezelStyle = .recessed
            b.alignment = .left
            b.tag = i
            b.image = Theme42.symbol(s.shape == "round" ? "circle.grid.3x3" : "square.grid.3x3")
            b.imagePosition = .imageLeading
            addSubview(b)
            return b
        }
        resultsTitle.stringValue = q.count < 2 ? "" : (stocks.isEmpty ? L("No sheets found for “%@”. Try the number from the pack or a size like 70x37.", q)
                                                                    : L("Sheets for “%@”: choose one to start with a blank label", q))
        relayout(width: bounds.width)
    }

    @objc private func pickStock(_ sender: NSButton) {
        guard stocks.indices.contains(sender.tag) else { return }
        Starter.open(stock: stocks[sender.tag])
    }

    /// Manual layout: header, search results, recent files, then the two shelves as card grids.
    func relayout(width: CGFloat) {
        let margin: CGFloat = max(24, min(56, width * 0.05))
        let inner = width - 2 * margin
        var y: CGFloat = 44
        icon.frame = NSRect(x: margin, y: y, width: 64, height: 64)
        title.frame = NSRect(x: margin + 76, y: y + 2, width: 300, height: 36)
        tagline.frame = NSRect(x: margin + 77, y: y + 40, width: max(200, inner - 360), height: 20)
        let buttonsWidth: CGFloat = 270
        if inner > 760 {
            openButton.frame = NSRect(x: width - margin - 120, y: y + 14, width: 120, height: 32)
            blankButton.frame = NSRect(x: width - margin - buttonsWidth, y: y + 14, width: 146, height: 32)
            y += 84
        } else {
            y += 76
            blankButton.frame = NSRect(x: margin, y: y, width: 146, height: 32)
            openButton.frame = NSRect(x: margin + 154, y: y, width: 120, height: 32)
            y += 44
        }
        search.frame = NSRect(x: margin, y: y, width: inner, height: 32)
        search.controlSize = .large
        y += 44
        if !resultsTitle.stringValue.isEmpty {
            resultsTitle.frame = NSRect(x: margin, y: y, width: inner, height: 18)
            y += 26
            let columns = max(1, Int(inner / 320))
            let w = (inner - CGFloat(columns - 1) * 8) / CGFloat(columns)
            for (i, b) in resultButtons.enumerated() {
                b.frame = NSRect(x: margin + CGFloat(i % columns) * (w + 8), y: y + CGFloat(i / columns) * 32, width: w, height: 26)
            }
            y += CGFloat((resultButtons.count + columns - 1) / columns) * 32 + 16
        }
        recentTitle.isHidden = recentButtons.isEmpty
        if !recentButtons.isEmpty {
            recentTitle.frame = NSRect(x: margin, y: y, width: 200, height: 18)
            var x = margin + 70
            for b in recentButtons {
                let w = min(220, b.intrinsicContentSize.width + 12)
                if x + w > width - margin { b.isHidden = true; continue }
                b.isHidden = false
                b.frame = NSRect(x: x, y: y - 3, width: w, height: 24)
                x += w + 8
            }
            y += 34
        }
        y += 8
        homeTitle.frame = NSRect(x: margin, y: y, width: inner, height: 28)
        y += 32
        homeNote.frame = NSRect(x: margin, y: y, width: inner, height: 20)
        y += 30
        y = layoutCards(homeCards, x: margin, y: y, width: inner) + 28

        let pad: CGFloat = 24
        proTitle.frame = NSRect(x: pad, y: pad, width: inner - 2 * pad, height: 28)
        let noteHeight = proNote.cell?.cellSize(forBounds: NSRect(x: 0, y: 0, width: inner - 2 * pad, height: 200)).height ?? 36
        proNote.frame = NSRect(x: pad, y: pad + 34, width: inner - 2 * pad, height: noteHeight)
        let cardsBottom = layoutCards(proCards, x: pad, y: pad + 46 + noteHeight, width: inner - 2 * pad)
        proBand.frame = NSRect(x: margin, y: y, width: inner, height: cardsBottom + pad)
        y += proBand.frame.height + 48
        setFrameSize(NSSize(width: width, height: max(y, superview?.bounds.height ?? 0)))
    }

    private func layoutCards(_ cards: [TemplateCard], x: CGFloat, y: CGFloat, width: CGFloat) -> CGFloat {
        let gap: CGFloat = 16
        let columns = max(1, Int((width + gap) / (TemplateCard.minWidth + gap)))
        let w = (width - CGFloat(columns - 1) * gap) / CGFloat(columns)
        for (i, card) in cards.enumerated() {
            card.frame = NSRect(x: x + CGFloat(i % columns) * (w + gap), y: y + CGFloat(i / columns) * (TemplateCard.height + gap),
                                width: w, height: TemplateCard.height)
        }
        let rows = (cards.count + columns - 1) / columns
        return y + CGFloat(rows) * (TemplateCard.height + gap) - gap
    }
}

/// The professional shelf: a deep band in the app's colours, so it reads as its own place, not small print.
private final class ProBand: NSView {
    override var isFlipped: Bool { true }
    override func draw(_ dirtyRect: NSRect) {
        let path = NSBezierPath(roundedRect: bounds, xRadius: 18, yRadius: 18)
        NSGradient(colors: [NSColor(srgbRed: 0.13, green: 0.12, blue: 0.16, alpha: 1), NSColor(srgbRed: 0.24, green: 0.13, blue: 0.11, alpha: 1)])?
            .draw(in: path, angle: -20)
        NSGraphicsContext.saveGraphicsState()
        path.addClip()
        let glow = NSGradient(colors: [Theme42.App.lbl.accent.withAlphaComponent(0.45), Theme42.App.lbl.accent.withAlphaComponent(0)])
        glow?.draw(fromCenter: NSPoint(x: bounds.maxX - 80, y: 30), radius: 0, toCenter: NSPoint(x: bounds.maxX - 80, y: 30), radius: 360, options: [])
        NSGraphicsContext.restoreGraphicsState()
    }
}

/// One finished result: a rendered sample, what it is for and which sheet (or printer) it needs.
private final class TemplateCard: NSView {
    static let minWidth: CGFloat = 220
    static let height: CGFloat = 264
    override var isFlipped: Bool { true }

    let info: TemplateInfo
    private let dark: Bool
    private var image: NSImage?
    private var analogs = 0
    private var hovering = false
    private static var cache: [String: NSImage] = [:]
    private static let queue = DispatchQueue(label: "lbl42.gallery", qos: .userInitiated)

    init(info: TemplateInfo, dark: Bool) {
        self.info = info
        self.dark = dark
        super.init(frame: .zero)
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel(info.title)
        setAccessibilityHelp(info.description)
        toolTip = info.description
        render()
    }

    required init?(coder: NSCoder) { fatalError() }

    private func render() {
        if let cached = Self.cache[info.id] { image = cached; return }
        let info = self.info
        Self.queue.async { [weak self] in
            guard let model = try? LabelCore.template(info.id, lang: LabelFile.coreLanguage) else { return }
            let dpi = min(440 / (model.label.width / 25.4), 250 / (model.label.height / 25.4))
            let data = try? LabelCore.bytes("labelPng", document: model, ["dpi": dpi])
            let count = info.stock == "roll" ? 0 : ((try? LabelCore.analogs(of: info.stock))?.count ?? 0)
            DispatchQueue.main.async {
                guard let self, let data, let img = NSImage(data: data) else { return }
                img.size = NSSize(width: CGFloat(model.label.width / 25.4 * dpi / 2), height: CGFloat(model.label.height / 25.4 * dpi / 2))
                Self.cache[info.id] = img
                self.image = img
                self.analogs = count
                self.needsDisplay = true
            }
        }
    }

    override func updateTrackingAreas() {
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self))
    }
    override func mouseEntered(with event: NSEvent) { hovering = true; needsDisplay = true; NSCursor.pointingHand.set() }
    override func mouseExited(with event: NSEvent) { hovering = false; needsDisplay = true; NSCursor.arrow.set() }
    override func mouseUp(with event: NSEvent) {
        if bounds.contains(convert(event.locationInWindow, from: nil)) { Starter.open(template: info.id) }
    }
    override func accessibilityPerformPress() -> Bool { Starter.open(template: info.id); return true }

    override func draw(_ dirtyRect: NSRect) {
        let card = NSBezierPath(roundedRect: bounds.insetBy(dx: 1, dy: 1), xRadius: 14, yRadius: 14)
        let surface = dark ? NSColor.white.withAlphaComponent(hovering ? 0.14 : 0.08) : NSColor.controlBackgroundColor
        surface.setFill()
        card.fill()
        (hovering ? Theme42.App.lbl.accent : (dark ? NSColor.white.withAlphaComponent(0.12) : NSColor.separatorColor)).setStroke()
        card.lineWidth = hovering ? 2 : 1
        card.stroke()

        // The sample on a paper-coloured stage.
        let stage = NSRect(x: 10, y: 10, width: bounds.width - 20, height: 140)
        let stagePath = NSBezierPath(roundedRect: stage, xRadius: 10, yRadius: 10)
        (dark ? NSColor(white: 0.93, alpha: 1) : NSColor(srgbRed: 0.965, green: 0.955, blue: 0.94, alpha: 1)).setFill()
        stagePath.fill()
        if let image {
            let fit = min((stage.width - 28) / image.size.width, (stage.height - 24) / image.size.height, 1.4)
            let size = NSSize(width: image.size.width * fit, height: image.size.height * fit)
            let r = NSRect(x: stage.midX - size.width / 2, y: stage.midY - size.height / 2, width: size.width, height: size.height)
            NSGraphicsContext.saveGraphicsState()
            let shadow = NSShadow()
            shadow.shadowColor = NSColor.black.withAlphaComponent(0.22)
            shadow.shadowBlurRadius = 6
            shadow.shadowOffset = NSSize(width: 0, height: -2)
            shadow.set()
            let outline: NSBezierPath = info.shape == "round" ? NSBezierPath(ovalIn: r)
                : info.shape == "oval" ? NSBezierPath(ovalIn: r) : NSBezierPath(roundedRect: r, xRadius: 3, yRadius: 3)
            NSColor.white.setFill()
            outline.fill()
            NSGraphicsContext.restoreGraphicsState()
            NSGraphicsContext.saveGraphicsState()
            outline.addClip()
            image.draw(in: r, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: [.interpolation: NSImageInterpolation.high])
            NSGraphicsContext.restoreGraphicsState()
        }

        let ink: NSColor = dark ? .white : .labelColor
        let soft: NSColor = dark ? NSColor.white.withAlphaComponent(0.72) : .secondaryLabelColor
        let textWidth = bounds.width - 28
        (info.title as NSString).draw(in: NSRect(x: 14, y: 160, width: textWidth, height: 20),
                                      withAttributes: [.font: NSFont.systemFont(ofSize: 14, weight: .semibold), .foregroundColor: ink])
        let p = NSMutableParagraphStyle()
        p.lineBreakMode = .byTruncatingTail
        (info.description as NSString).draw(with: NSRect(x: 14, y: 182, width: textWidth, height: 32), options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine],
                                            attributes: [.font: NSFont.systemFont(ofSize: 12), .foregroundColor: soft])
        let footer: String
        if info.stock == "roll" {
            footer = L("Label printer · %@ × %@ mm", mm(info.width), mm(info.height))
        } else {
            footer = L("Buy: %@ · %d per sheet", stockName(info.stock), info.perSheet)
        }
        (footer as NSString).draw(in: NSRect(x: 14, y: 220, width: textWidth, height: 16),
                                  withAttributes: [.font: NSFont.systemFont(ofSize: 11.5, weight: .medium), .foregroundColor: dark ? Theme42.App.lbl.colors.0 : Theme42.App.lbl.accent])
        if analogs > 0 {
            (L("Same die-cut: %d more sheets", analogs) as NSString).draw(in: NSRect(x: 14, y: 238, width: textWidth, height: 16),
                                                                         withAttributes: [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: soft])
        }
    }

    private func stockName(_ id: String) -> String {
        // "apli-01244" → "APLI 01244"
        let parts = id.split(separator: "-", maxSplits: 1)
        return parts.count == 2 ? "\(parts[0].uppercased()) \(parts[1].uppercased())" : id
    }
}
