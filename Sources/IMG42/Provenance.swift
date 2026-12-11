import AppKit
import Shared
#if OFF42_MAC_IMAGE_CORE
import COff42Image
#endif

/// What an image file says about its origin (AI generation, Content Credentials, IPTC/XMP, generator text, EXIF),
/// read by the Rust image core (`off42_image_provenance`). Without the core (a plain `swift build`) nothing is shown.
struct ImageProvenance: Decodable, Equatable {
    struct Action: Decodable, Equatable {
        var action = "", digitalSourceType = "", softwareAgent = "", when = "", description = ""
    }
    struct Field: Decodable, Equatable {
        var group = "", key = "", label = "", value = ""
    }
    var verdict = "unknown", source = "none", digitalSourceType = "", generator = "", organisation = ""
    var signer = "", issuer = "", model = "", when = "", title = ""
    var actions: [Action] = []
    var ingredients = 0
    var prompt = "", negativePrompt = "", seed = "", sampler = ""
    var signature = "none", signatureDetail = ""
    var fields: [Field] = []

    /// The engine's own input limit.
    static let maxBytes = 128 << 20

    static var engineAvailable: Bool {
        #if OFF42_MAC_IMAGE_CORE
        return true
        #else
        return false
        #endif
    }

    /// Never fails for readable input: `nil` only without the engine or for empty/oversized input.
    static func read(_ data: Data) -> ImageProvenance? {
        #if OFF42_MAC_IMAGE_CORE
        guard !data.isEmpty, data.count <= maxBytes else { return nil }
        let json = NSMutableData()
        let context = Unmanaged.passUnretained(json).toOpaque()
        let ok = data.withUnsafeBytes { raw in
            off42_image_provenance(raw.bindMemory(to: UInt8.self).baseAddress, raw.count, context) { context, bytes, count in
                guard let context, let bytes else { return }
                Unmanaged<NSMutableData>.fromOpaque(context).takeUnretainedValue().append(bytes, length: count)
            }
        }
        guard ok else { return nil }
        return try? JSONDecoder().decode(ImageProvenance.self, from: json as Data)
        #else
        return nil
        #endif
    }

    static func read(url: URL) -> ImageProvenance? {
        guard let size = (try? FileManager.default.attributesOfItem(atPath: url.path))?[.size] as? NSNumber,
              size.intValue > 0, size.intValue <= maxBytes,
              let data = try? Data(contentsOf: url, options: .mappedIfSafe) else { return nil }
        return read(data)
    }

    // MARK: - Presentation

    var isAI: Bool { ["ai_generated", "ai_edited", "composite_with_ai"].contains(verdict) }
    var isUnknown: Bool { verdict == "unknown" && signature == "none" }

    var verdictLabel: String? {
        switch verdict {
        case "ai_generated": return L("AI-generated")
        case "ai_edited": return L("Edited with AI")
        case "composite_with_ai": return L("Contains AI elements")
        case "camera_capture": return L("Camera capture")
        case "edited": return L("Edited in app")
        default: return nil
        }
    }

    var sourceLabel: String? {
        switch source {
        case "c2pa": return L("Content Credentials (C2PA)")
        case "iptc": return L("IPTC/XMP metadata")
        case "png_text": return L("Generator text in PNG")
        case "exif": return L("EXIF metadata")
        default: return nil
        }
    }

    func field(_ key: String) -> String? {
        fields.first { $0.key == key && !$0.value.isEmpty }?.value
    }

    /// One line of at most 40 characters for the status bar.
    static func short(_ text: String) -> String {
        let line = text.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        return line.count > 40 ? String(line.prefix(39)) + "…" : line
    }

    /// Camera "make model" (the model alone when it already names the make), from EXIF or XMP.
    var cameraName: String {
        let make = (field("exif.make") ?? field("xmp.tiff:Make") ?? "").trimmingCharacters(in: .whitespaces)
        let model = (field("exif.model") ?? field("xmp.tiff:Model") ?? "").trimmingCharacters(in: .whitespaces)
        if model.lowercased().hasPrefix(make.lowercased()) { return model }
        return "\(make) \(model)".trimmingCharacters(in: .whitespaces)
    }

    /// Who made it, as the badge names it: the organisation or generator for AI, the camera, or the editing app.
    var badgeName: String {
        let name: String
        switch verdict {
        case "camera_capture": name = [cameraName, organisation, generator].first { !$0.isEmpty } ?? ""
        case "edited": name = generator.isEmpty ? organisation : generator
        default: name = [organisation, generator, model].first { !$0.isEmpty } ?? ""
        }
        return Self.short(name)
    }

    /// Status-bar text; nil shows no badge. Credentials altered after signing are always reported, keeping an AI
    /// declaration visible.
    var badgeText: String? {
        if signature == "invalid" {
            let changed = L("File changed after signing")
            if isAI, let label = verdictLabel { return label + " · " + changed }
            return changed
        }
        guard let label = verdictLabel else { return nil }
        let name = badgeName
        return name.isEmpty ? label : label + " · " + name
    }

    /// The check mark's tooltip and accessibility text (valid signatures only).
    var signatureTooltip: String? {
        guard signature == "valid" else { return nil }
        return signer.isEmpty ? L("Signature verified") : L("Signature verified") + " · " + signer
    }

    /// The Info row; the engine's reason (English) follows an unverified or mismatched signature.
    var signatureValue: String? {
        let reason = signatureDetail.isEmpty ? "" : " (\(signatureDetail))"
        switch signature {
        case "valid": return L("Verified")
        case "unverified": return L("Not verified") + reason
        case "invalid": return L("Does not match") + reason
        default: return nil
        }
    }

    static func actionName(_ action: String) -> String {
        let names: [String: String] = [
            "c2pa.created": "created", "c2pa.edited": "edited", "c2pa.opened": "opened", "c2pa.placed": "placed",
            "c2pa.cropped": "cropped", "c2pa.color_adjustments": "colour adjusted", "c2pa.resized": "resized",
            "c2pa.filtered": "filtered", "c2pa.drawing": "drawn on", "c2pa.converted": "converted",
            "c2pa.published": "published", "c2pa.orientation": "rotated or flipped", "c2pa.edited.metadata": "metadata edited",
            "c2pa.repackaged": "repackaged", "c2pa.transcoded": "transcoded", "c2pa.redacted": "redacted",
            "c2pa.watermarked": "watermarked", "c2pa.removed": "content removed",
        ]
        if let key = names[action] { return L(key) }
        let bare = action.hasPrefix("c2pa.") ? String(action.dropFirst(5)) : action
        return bare.replacingOccurrences(of: "_", with: " ")
    }

    static let aiSourceTypes: Set<String> = ["trainedAlgorithmicMedia", "compositeWithTrainedAlgorithmicMedia", "compositeSynthetic"]

    /// One line per action: human name, generative-AI marker, software agent, description.
    var actionLines: [String] {
        actions.map { a in
            var parts = [Self.actionName(a.action)]
            if Self.aiSourceTypes.contains(a.digitalSourceType) { parts.append(L("generative AI")) }
            if !a.softwareAgent.isEmpty { parts.append(a.softwareAgent) }
            if !a.description.isEmpty { parts.append(a.description) }
            return parts.joined(separator: " · ")
        }
    }

    /// ISO 8601 or EXIF date shown in the user's format; text that is not a date is shown as written.
    static func dateText(_ text: String) -> String {
        let iso = ISO8601DateFormatter()
        for options: ISO8601DateFormatter.Options in [[.withInternetDateTime], [.withInternetDateTime, .withFractionalSeconds]] {
            iso.formatOptions = options
            if let date = iso.date(from: text) {
                let f = DateFormatter(); f.dateStyle = .medium; f.timeStyle = .short
                return f.string(from: date)
            }
        }
        // Without a zone (EXIF, XMP local time) the wall-clock time is shown unchanged.
        let local = DateFormatter()
        local.locale = Locale(identifier: "en_US_POSIX")
        local.timeZone = TimeZone(identifier: "UTC")
        for format in ["yyyy:MM:dd HH:mm:ss", "yyyy-MM-dd HH:mm:ss", "yyyy-MM-dd'T'HH:mm:ss", "yyyy-MM-dd"] {
            local.dateFormat = format
            if let date = local.date(from: text) {
                let f = DateFormatter(); f.timeZone = local.timeZone
                f.dateStyle = .medium; f.timeStyle = format == "yyyy-MM-dd" ? .none : .short
                return f.string(from: date)
            }
        }
        return text
    }

    /// The Provenance section's rows (empty values left out).
    var infoRows: [(String, String)] {
        var rows: [(String, String)] = []
        func add(_ label: String, _ value: String?) {
            if let value, !value.isEmpty { rows.append((label, value)) }
        }
        add(L("Verdict"), verdictLabel)
        add(L("Read from"), sourceLabel)
        add(L("Created with"), [generator, model].filter { !$0.isEmpty }.reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }
            .joined(separator: " · "))
        add(L("Organisation"), organisation)
        add(L("Signed by"), signer)
        add(L("Certificate issuer"), issuer)
        add(L("Date"), when.isEmpty ? nil : Self.dateText(when))
        add(L("Actions"), actionLines.joined(separator: "\n"))
        add(L("Parent images"), ingredients > 0 ? "\(ingredients)" : nil)
        add(L("Title"), title)
        add(L("Digital signature"), signatureValue)
        return rows
    }

    /// Prompt and generation settings, shown collapsed.
    var generationRows: [(String, String)] {
        [(L("Prompt"), prompt), (L("Negative prompt"), negativePrompt), (L("Seed"), seed), (L("Sampler"), sampler)]
            .filter { !$0.1.isEmpty }
    }

    static var footnote: String {
        L("Information comes from the file’s metadata. Invisible watermarks (such as SynthID) are not checked; if the metadata has been removed, the origin is unknown.")
    }
}

/// Provenance per file version (path, size, modification date): read once off the main thread.
final class ProvenanceStore {
    struct Key: Hashable { let url: URL; let size: Int; let modified: Date? }
    private var cache: [Key: ImageProvenance] = [:]
    private var order: [Key] = []
    private let queue = DispatchQueue(label: "com.sfzorin.img42.provenance", qos: .utility)

    /// Read from the file system each time: URL resource values are cached per URL and would miss a save in place.
    static func key(_ url: URL) -> Key? {
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: url.path) else { return nil }
        return Key(url: url.standardizedFileURL, size: (attributes[.size] as? NSNumber)?.intValue ?? 0,
                   modified: attributes[.modificationDate] as? Date)
    }

    func cached(_ url: URL) -> ImageProvenance? { Self.key(url).flatMap { cache[$0] } }

    /// Calls `completion` on the main queue with the file's provenance (unknown when unreadable); nothing without
    /// the engine.
    func request(_ url: URL, completion: @escaping (ImageProvenance) -> Void) {
        guard ImageProvenance.engineAvailable, let key = Self.key(url) else { return }
        if let hit = cache[key] { completion(hit); return }
        queue.async { [weak self] in
            let result = ImageProvenance.read(url: url) ?? ImageProvenance()
            DispatchQueue.main.async {
                guard let self else { return }
                if self.cache[key] == nil {
                    self.cache[key] = result
                    self.order.append(key)
                    if self.order.count > 64 { self.cache[self.order.removeFirst()] = nil }
                }
                completion(result)
            }
        }
    }
}

/// Status-bar badge: icon, "AI-generated · OpenAI", a check for a verified signature or a warning when the file
/// changed after signing. AI verdicts carry the accent tint; capture and edited are neutral. A click opens Info.
final class ProvenanceBadge: NSView {
    let icon = NSImageView()
    /// Suite icon name of the leading icon (magic wand, camera, pen or warning).
    private(set) var iconName = ""
    let label = NSTextField(labelWithString: "")
    let signatureIcon = NSImageView()
    var onClick: (() -> Void)?
    private(set) var provenance: ImageProvenance?
    private(set) var tinted = false
    private var stack: NSStackView!

    override init(frame: NSRect) {
        super.init(frame: frame)
        identifier = NSUserInterfaceItemIdentifier("IMG42.provenanceBadge")
        wantsLayer = true
        layer?.cornerRadius = 9
        label.font = .systemFont(ofSize: 11, weight: .medium)
        label.lineBreakMode = .byTruncatingTail
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        for v in [icon, signatureIcon] {
            v.imageScaling = .scaleProportionallyDown
            v.widthAnchor.constraint(equalToConstant: 14).isActive = true
            v.heightAnchor.constraint(equalToConstant: 14).isActive = true
        }
        stack = NSStackView(views: [icon, label, signatureIcon])
        stack.spacing = 4
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 7),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
            heightAnchor.constraint(equalToConstant: 18),
        ])
        setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        toolTip = L("Show provenance in Info")
        isHidden = true
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    /// Shows the file's badge, or hides it when the file states nothing.
    func show(_ p: ImageProvenance?) {
        provenance = p
        guard let p, let text = p.badgeText else { isHidden = true; return }
        isHidden = false
        label.stringValue = text
        tinted = p.isAI
        let accent = NSColor.controlAccentColor
        let invalid = p.signature == "invalid"
        iconName = p.isAI ? "magic" : p.verdict == "camera_capture" ? "camera" : invalid ? "warn" : "pen"
        icon.image = NSImage.suite(iconName, nil, pointSize: 10)
        icon.contentTintColor = p.isAI ? accent : .secondaryLabelColor
        label.textColor = p.isAI ? accent : .secondaryLabelColor
        if invalid {
            signatureIcon.image = NSImage.suite("warn", L("File changed after signing"), pointSize: 10)
            signatureIcon.contentTintColor = .systemRed
            signatureIcon.toolTip = L("File changed after signing")
            signatureIcon.isHidden = false
        } else if let tip = p.signatureTooltip {
            signatureIcon.image = NSImage.suite("checkmark.seal", tip, pointSize: 10)
            signatureIcon.contentTintColor = p.isAI ? accent : .secondaryLabelColor
            signatureIcon.toolTip = tip
            signatureIcon.isHidden = false
        } else {
            signatureIcon.image = nil
            signatureIcon.toolTip = nil
            signatureIcon.isHidden = true
        }
        if invalid && !p.isAI { icon.isHidden = true } else { icon.isHidden = false }
        var spoken = text
        if !signatureIcon.isHidden, let tip = signatureIcon.toolTip { spoken += ", " + tip }
        setAccessibilityLabel(spoken)
        setAccessibilityHelp(L("Show provenance in Info"))
        needsDisplay = true
    }

    override var wantsUpdateLayer: Bool { true }

    override func updateLayer() {
        effectiveAppearance.performAsCurrentDrawingAppearance {
            layer?.backgroundColor = (tinted ? NSColor.controlAccentColor.withAlphaComponent(0.16)
                                             : NSColor.labelColor.withAlphaComponent(0.07)).cgColor
        }
    }

    override func resetCursorRects() { addCursorRect(bounds, cursor: .pointingHand) }
    override func mouseDown(with event: NSEvent) {}
    override func mouseUp(with event: NSEvent) {
        if bounds.contains(convert(event.locationInWindow, from: nil)) { onClick?() }
    }
    override func accessibilityPerformPress() -> Bool { onClick?(); return onClick != nil }
}
