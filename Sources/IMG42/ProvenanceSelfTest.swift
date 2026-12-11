import AppKit
import Shared

/// Provenance badge and Info › Provenance against the shared fixtures: AI-generated C2PA (valid), the same file with one
/// pixel bit flipped (invalid), IPTC-only, Stable Diffusion PNG (prompt), camera EXIF and no metadata (no badge).
/// `IMG42_PROVENANCE_SNAPSHOTS=<folder>` also writes offscreen renderings of the badge and the Info panel in light and
/// dark appearance (no window is shown).
enum ProvenanceSelfTest {
    static func run() -> Int {
        var count = 0, failures = 0
        func check(_ condition: Bool, _ name: String) {
            count += 1
            if !condition { failures += 1 }
            print(condition ? "PASS" : "FAIL", "IMG provenance:", name)
        }
        guard ImageProvenance.engineAvailable else {
            print("SKIP IMG provenance: the image core is not linked (build with scripts/build-mac.sh)")
            return 0
        }
        func rows(_ p: ImageProvenance) -> [String: String] {
            Dictionary(p.infoRows, uniquingKeysWith: { a, _ in a })
        }
        let snapshots = ProcessInfo.processInfo.environment["IMG42_PROVENANCE_SNAPSHOTS"].map { URL(fileURLWithPath: $0) }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("IMG42-provenance-" + UUID().uuidString)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        var rendered: [(String, ImageProvenance, URL)] = []

        func file(_ name: String, _ data: Data) -> URL {
            let url = folder.appendingPathComponent(name)
            try? data.write(to: url)
            return url
        }
        func panel(_ url: URL, _ p: ImageProvenance) -> InfoPanelController {
            let info = InfoPanelController()
            info.view.frame = NSRect(x: 0, y: 0, width: 300, height: 1000)
            info.show(url: url, loaded: ImageLoader.load(url), provenance: p)
            info.view.layoutSubtreeIfNeeded()
            return info
        }
        func texts(_ view: NSView) -> [String] {
            var out: [String] = []
            func walk(_ v: NSView) {
                if let f = v as? NSTextField, !f.stringValue.isEmpty { out.append(f.stringValue) }
                v.subviews.forEach(walk)
            }
            walk(view)
            return out
        }
        func find(_ view: NSView, _ id: String) -> NSView? {
            if view.identifier?.rawValue == id { return view }
            for s in view.subviews { if let hit = find(s, id) { return hit } }
            return nil
        }

        // 1. AI-generated, Content Credentials signed with ES256: valid.
        let ai = ImageProvenance.read(ProvenanceFixtures.aiC2PA)
        check(ai != nil, "the bridge returns provenance JSON")
        if let p = ai {
            check(p.verdict == "ai_generated" && p.source == "c2pa" && p.signature == "valid", "C2PA AI image: verdict, source and valid signature")
            check(p.badgeText == L("AI-generated") + " · Example Imaging AI", "C2PA AI badge text names the organisation")
            check(p.signatureTooltip == L("Signature verified") + " · Example Imaging AI Signer", "verified signature tooltip names the signer")
            let r = rows(p)
            check(r[L("Verdict")] == L("AI-generated"), "Info verdict row")
            check(r[L("Read from")] == L("Content Credentials (C2PA)"), "Info source row")
            check(r[L("Created with")] == "Example Imaging AI 2.1 · ExampleDiffusion 3.0", "Info generator and model row")
            check(r[L("Organisation")] == "Example Imaging AI", "Info organisation row")
            check(r[L("Signed by")] == "Example Imaging AI Signer" && r[L("Certificate issuer")] == "OFF42 Test Root", "Info signer and issuer rows")
            check(r[L("Date")] == ImageProvenance.dateText("2026-11-30T10:00:00Z") && r[L("Date")] != "2026-11-30T10:00:00Z", "Info date is formatted")
            check(r[L("Actions")] == [L("created"), L("generative AI"), "ExampleDiffusion 3.0"].joined(separator: " · "), "Info actions use human names")
            check(r[L("Title")] == "Lighthouse at dusk", "Info title row")
            check(r[L("Digital signature")] == L("Verified"), "Info signature row: verified")
            check(r[L("Parent images")] == nil && p.generationRows.isEmpty, "no parent images or prompt rows when absent")
            let badge = ProvenanceBadge()
            badge.show(p)
            check(!badge.isHidden && badge.label.stringValue == p.badgeText && badge.tinted, "badge shown with the accent tint")
            check(badge.iconName == "magic" && badge.icon.image != nil, "AI badge draws the magic wand")
            check(!badge.signatureIcon.isHidden && badge.signatureIcon.toolTip == p.signatureTooltip, "badge shows the verified check")
            let url = file("ai.jpg", ProvenanceFixtures.aiC2PA)
            let info = panel(url, p)
            let shown = texts(info.view)
            check(info.provenanceHeader != nil && shown.contains("Example Imaging AI Signer"),
                  "Info panel shows the Provenance section")
            check(shown.contains(L("Verdict")) && shown.contains(L("Verified")) && shown.contains(ImageProvenance.footnote), "Info panel rows and footnote")
            check(info.fieldsGrid?.isHidden == true && info.promptGrid == nil, "All Fields starts collapsed; no prompt disclosure without a prompt")
            if let toggle = info.disclosureToggle(for: info.fieldsGrid) {
                toggle.performClick(nil)
                check(info.fieldsGrid?.isHidden == false && texts(info.fieldsGrid!).contains("C2PA"), "All Fields expands the raw fields grouped by source")
            } else { check(false, "All Fields has a disclosure button") }
            rendered.append(("ai-c2pa", p, url))
        }

        // 2. The same file with one bit of pixel data flipped: the content hash no longer matches.
        var tampered = ProvenanceFixtures.aiC2PA
        let at = tampered.count - 6
        check(tampered[at] != 0xFF, "tamper point lies in entropy-coded data")
        tampered[at] ^= 0x01
        if let p = ImageProvenance.read(tampered) {
            check(p.signature == "invalid" && p.verdict == "ai_generated", "tampered file: invalid signature, AI declaration kept")
            check(p.badgeText == L("AI-generated") + " · " + L("File changed after signing"), "tampered badge reads changed after signing")
            let value = rows(p)[L("Digital signature")] ?? ""
            check(value.hasPrefix(L("Does not match")) && value.contains("content hash mismatch"), "Info signature row: does not match, with the reason")
            let badge = ProvenanceBadge()
            badge.show(p)
            check(!badge.isHidden && !badge.signatureIcon.isHidden && badge.signatureIcon.contentTintColor == .systemRed,
                  "badge shows the warning in the danger colour")
            rendered.append(("tampered", p, file("tampered.jpg", tampered)))
        } else { check(false, "tampered file is read") }

        // 3. IPTC digital source type only (no Content Credentials).
        if let p = ImageProvenance.read(ProvenanceFixtures.iptcAI) {
            check(p.verdict == "ai_generated" && p.source == "iptc" && p.signature == "none", "IPTC-only: AI verdict without a signature")
            check(p.badgeText == L("AI-generated") + " · Made with Example AI", "IPTC badge text")
            let r = rows(p)
            check(r[L("Read from")] == L("IPTC/XMP metadata") && r[L("Created with")] == "Example Image Model", "IPTC Info rows")
            check(r[L("Digital signature")] == nil && p.signatureTooltip == nil, "no signature row or check for unsigned metadata")
            let badge = ProvenanceBadge()
            badge.show(p)
            check(!badge.isHidden && badge.signatureIcon.isHidden, "IPTC badge has no signature mark")
            rendered.append(("iptc", p, file("iptc.jpg", ProvenanceFixtures.iptcAI)))
        } else { check(false, "IPTC fixture is read") }

        // 4. Stable Diffusion WebUI parameters in PNG text: the prompt is shown collapsed, with Copy.
        if let p = ImageProvenance.read(ProvenanceFixtures.stableDiffusion) {
            check(p.verdict == "ai_generated" && p.source == "png_text", "Stable Diffusion PNG: AI verdict from generator text")
            check(p.badgeText == L("AI-generated") + " · Stable Diffusion WebUI", "Stable Diffusion badge text")
            let g = Dictionary(p.generationRows, uniquingKeysWith: { a, _ in a })
            check(g[L("Prompt")] == "a lighthouse at dusk, oil painting, \"dramatic\" sky" && g[L("Negative prompt")] == "blurry, lowres"
                  && g[L("Seed")] == "1234567890" && g[L("Sampler")] == "DPM++ 2M (Karras)", "prompt, negative prompt, seed and sampler")
            let url = file("sd.png", ProvenanceFixtures.stableDiffusion)
            let info = panel(url, p)
            check(info.promptGrid?.isHidden == true, "the prompt starts collapsed")
            if let toggle = info.disclosureToggle(for: info.promptGrid) {
                toggle.performClick(nil)
                check(info.promptGrid?.isHidden == false && texts(info.promptGrid!).contains(p.prompt), "the disclosure shows the prompt")
            } else { check(false, "the prompt has a disclosure button") }
            let board = NSPasteboard(name: NSPasteboard.Name("IMG42.selftest." + UUID().uuidString))
            info.pasteboard = board
            info.copyPrompt(nil)
            check(board.string(forType: .string) == p.prompt, "Copy Prompt copies the prompt")
            board.releaseGlobally()
            rendered.append(("stable-diffusion", p, url))
        } else { check(false, "Stable Diffusion fixture is read") }

        // 5. Camera EXIF (make, model, exposure): a neutral camera-capture badge.
        if let p = ImageProvenance.read(ProvenanceFixtures.cameraEXIF) {
            check(p.verdict == "camera_capture" && p.source == "exif" && p.signature == "none", "camera EXIF: capture verdict")
            check(p.badgeText == L("Camera capture") + " · Canon EOS R6", "camera badge names the camera")
            check(rows(p)[L("Date")] == ImageProvenance.dateText("2026-05-01 09:30:00") && rows(p)[L("Date")] != "2026-05-01 09:30:00",
                  "EXIF date is formatted")
            let badge = ProvenanceBadge()
            badge.show(p)
            check(!badge.isHidden && !badge.tinted, "camera badge is neutral")
            check(badge.iconName == "camera" && SuiteIcon.path("camera") != nil && badge.icon.image != nil,
                  "camera badge draws the suite camera icon")
            rendered.append(("camera", p, file("camera.jpg", ProvenanceFixtures.cameraEXIF)))
        } else { check(false, "camera fixture is read") }

        // 6. No metadata: no badge; Info says so and never "not AI".
        if let p = ImageProvenance.read(ProvenanceFixtures.noMetadata) {
            check(p.verdict == "unknown" && p.signature == "none" && p.isUnknown, "no metadata: unknown")
            check(p.badgeText == nil, "no metadata: no badge text")
            let badge = ProvenanceBadge()
            badge.show(p)
            check(badge.isHidden, "no metadata: the badge stays hidden")
            let url = file("none.png", ProvenanceFixtures.noMetadata)
            let info = panel(url, p)
            check(find(info.view, "IMG42.info.provenance.none").map { ($0 as? NSTextField)?.stringValue == L("No provenance information") } == true
                  && find(info.view, "IMG42.info.provenance.rows") == nil, "Info says there is no provenance information")
            check(texts(info.view).contains(ImageProvenance.footnote), "Info keeps the footnote for unknown files")
            rendered.append(("none", p, url))
        } else { check(false, "plain PNG is read") }

        // 7. The store reads off the main thread and again when the file changes (Save As / reload).
        let store = ProvenanceStore()
        let changing = file("changing.jpg", ProvenanceFixtures.aiC2PA)
        func wait(_ url: URL) -> ImageProvenance? {
            var result: ImageProvenance?
            store.request(url) { result = $0 }
            let deadline = Date().addingTimeInterval(10)
            while result == nil, Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.01)) }
            return result
        }
        check(wait(changing)?.verdict == "ai_generated", "store delivers the first file version")
        check(store.cached(changing)?.verdict == "ai_generated", "store caches the version")
        try? ProvenanceFixtures.cameraEXIF.write(to: changing)
        try? FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(5)], ofItemAtPath: changing.path)
        check(wait(changing)?.verdict == "camera_capture", "a changed file is read again")

        if let snapshots { snapshot(rendered, to: snapshots) }
        print("IMG provenance: \(count - failures)/\(count) passed")
        return failures
    }

    /// Offscreen renderings (light and dark) of the status bar with the badge and of the Info panel.
    private static func snapshot(_ cases: [(String, ImageProvenance, URL)], to folder: URL) {
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        func write(_ view: NSView, _ name: String) {
            view.layoutSubtreeIfNeeded()
            guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
            view.cacheDisplay(in: view.bounds, to: rep)
            try? rep.representation(using: .png, properties: [:])?.write(to: folder.appendingPathComponent(name + ".png"))
        }
        for (dark, suffix) in [(false, "light"), (true, "dark")] {
            let appearance = NSAppearance(named: dark ? .darkAqua : .aqua)!
            appearance.performAsCurrentDrawingAppearance {
                let bars = NSStackView()
                bars.orientation = .vertical
                bars.spacing = 0
                bars.appearance = appearance
                for (_, p, _) in cases {
                    let bar = StatusBar42(frame: NSRect(x: 0, y: 0, width: 900, height: StatusBar42.height))
                    bar.leading.addArrangedSubview(StatusValue("3 of 12 · Pictures"))
                    bar.leading.addArrangedSubview(StatusValue("1024 × 768 px · JPEG · 412 KB"))
                    let badge = ProvenanceBadge()
                    badge.show(p)
                    bar.leading.addArrangedSubview(badge)
                    bar.translatesAutoresizingMaskIntoConstraints = false
                    bar.widthAnchor.constraint(equalToConstant: 900).isActive = true
                    bar.heightAnchor.constraint(equalToConstant: StatusBar42.height).isActive = true
                    bars.addArrangedSubview(bar)
                }
                bars.frame = NSRect(x: 0, y: 0, width: 900, height: CGFloat(cases.count) * StatusBar42.height)
                write(bars, "statusbar-badges-\(suffix)")
                for (name, p, url) in cases where ["ai-c2pa", "stable-diffusion", "tampered", "none"].contains(name) {
                    let info = InfoPanelController()
                    info.view.appearance = appearance
                    info.view.frame = NSRect(x: 0, y: 0, width: 300, height: 900)
                    info.show(url: url, loaded: ImageLoader.load(url), provenance: p)
                    if name == "stable-diffusion", let t = info.disclosureToggle(for: info.promptGrid) { t.performClick(nil) }
                    info.scrollToProvenance()
                    let backdrop = NSView(frame: info.view.frame)
                    backdrop.appearance = appearance
                    backdrop.wantsLayer = true
                    backdrop.layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor
                    backdrop.addSubview(info.view)
                    write(backdrop, "info-\(name)-\(suffix)")
                }
            }
        }
        print("IMG provenance: snapshots in \(folder.path)")
    }
}
