import AppKit
import Shared

/// Dialogs for digital signatures: choose certificate, import/create, show verification results.
enum SignDialog {
    /// A certificate offered for signing: from the Keychain, the Secure Enclave (Get a Certificate…),
    /// CryptoPro CSP (GOST) or a remote signing service (CSC).
    enum Choice {
        case keychain(SigningIdentity)
        case secureEnclave(StoredKey)
        case gost(CryptoPro.Certificate)
        case remote(CSCSigner)
        /// A certificate on a smart card (PKCS#11, e.g. a Turkish e-imza card).
        case card(PKCS11Token, PKCS11Certificate)

        var title: String {
            switch self {
            case .keychain(let id): return id.displayName
            case .secureEnclave(let key): return "\(key.displayName) — \(L("Secure Enclave"))"
            case .gost(let c): return L("GOST: %@", c.displayName)
            case .remote(let r): return "☁︎ " + r.credential.label
            case .card(_, let c): return "▣ " + c.displayName + (TurkishESign.isQualified(c.der) ? " · " + L("qualified") : "")
            }
        }
    }

    /// Certificates offered for signing: Keychain identities valid today for document signatures (the last used
    /// first), the Secure Enclave and CryptoPro.
    static func choices() -> [Choice] {
        let gost = CryptoPro.isInstalled ? ((try? CryptoPro.certificates()) ?? []) : []
        return CertificateStore.signingIdentities().map(Choice.keychain) + KeyVault.enclaveIdentities().map(Choice.secureEnclave)
            + gost.map(Choice.gost)
    }

    /// Modal form (scripted checks and the Sign Multiple Files flow).
    static func run(stampSelected: Bool) -> (options: PDFSigner.Options, visible: Bool, attachments: [EmbeddedFile])? {
        let form = SignForm(stampSelected: stampSelected)
        let alert = NSAlert.form(L("Sign Document"), info: SignForm.help, ok: L("Sign…"), rows: form.allRows)
        alert.icon = Theme42.symbol("checkmark.seal.fill", size: 40)
        form.signButton = alert.buttons.first
        form.fill()
        while true {
            guard alert.runModal() == .alertFirstButtonReturn else { return nil }
            if let result = form.resolve() { return result }
        }
    }

    /// Picks an МЧД XML; its signature (`name.xml.sig`, `name.sig`, `.p7s`) is taken along when present.
    static func choosePowerOfAttorney() -> [EmbeddedFile]? {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.xml]
        panel.message = L("Choose the machine-readable power of attorney (МЧД, XML)")
        guard panel.runModal() == .OK, let url = panel.url, let data = try? Data(contentsOf: url) else { return nil }
        guard PowerOfAttorney(xml: data) != nil else {
            let a = NSAlert()
            a.messageText = L("This XML file is not a machine-readable power of attorney")
            a.runModal()
            return nil
        }
        var files = [EmbeddedFile(name: url.lastPathComponent, data: data, desc: L("Power of attorney (МЧД)"), modified: Date(), mime: "application/xml")]
        if let sig = PowerOfAttorney.signatureFile(next: url), let sd = try? Data(contentsOf: sig) {
            files.append(EmbeddedFile(name: sig.lastPathComponent, data: sd, desc: L("Signature of the power of attorney"), modified: Date(), mime: "application/pkcs7-signature"))
        }
        return files
    }

    /// CryptoPro status: install instructions, or key containers whose certificates can be installed.
    /// Returns true when certificates may have changed.
    @discardableResult
    static func showCryptoPro() -> Bool {
        let alert = NSAlert()
        alert.icon = Theme42.symbol("key.fill", size: 40)
        #if APP_STORE
        AppStoreEdition.showCryptoProUnavailable()
        return false
        #else
        guard CryptoPro.isInstalled else {
            alert.messageText = L("CryptoPro CSP is not installed")
            alert.informativeText = CryptoPro.installHelp
            alert.addButton(withTitle: L("Open cryptopro.ru"))
            alert.addButton(withTitle: L("Test CA"))
            alert.addButton(withTitle: L("Close"))
            switch alert.runModal() {
            case .alertFirstButtonReturn: NSWorkspace.shared.open(CryptoPro.downloadURL)
            case .alertSecondButtonReturn: NSWorkspace.shared.open(CryptoPro.testCAURL)
            default: break
            }
            return false
        }
        let certs = (try? CryptoPro.certificates()) ?? []
        let containers = (try? CryptoPro.containers()) ?? []
        alert.messageText = L("CryptoPro CSP %@", CryptoPro.versionInfo() ?? "")
        var info = L("Certificates with a key: %d. Key containers: %d.", certs.count, containers.count)
        if let license = CryptoPro.licenseInfo() { info += "\n" + license }
        info += "\n" + L("To use a key container whose certificate is not listed, choose it and install its certificate.")
        alert.informativeText = info
        let popup = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 360, height: 26), pullsDown: false)
        popup.addItems(withTitles: containers.isEmpty ? [L("No key containers (insert the token)")] : containers)
        popup.isEnabled = !containers.isEmpty
        alert.accessoryView = popup
        alert.addButton(withTitle: L("Install Certificate"))
        alert.addButton(withTitle: L("Close"))
        guard alert.runModal() == .alertFirstButtonReturn, !containers.isEmpty else { return false }
        do {
            try CryptoPro.installCertificate(container: containers[popup.indexOfSelectedItem], pin: nil)
            return true
        } catch {
            NSApp.presentError(error)
            return false
        }
        #endif
    }

    /// Connects to a Cloud Signature Consortium (API v2) service and picks a credential.
    static func connectRemote() -> CSCSigner? {
        let d = UserDefaults.standard
        let url = NSTextField(string: d.string(forKey: "csc.url") ?? "")
        url.placeholderString = "https://provider.example/csc/v2"
        let clientID = NSTextField(string: d.string(forKey: "csc.clientID") ?? "")
        clientID.placeholderString = L("OAuth client ID")
        let secret = NSSecureTextField()
        secret.placeholderString = L("Optional")
        let port = NSTextField(string: d.string(forKey: "csc.port") ?? "8765")
        let token = NSSecureTextField()
        token.placeholderString = L("Optional: an access token instead of OAuth")
        let alert = NSAlert.form(L("Remote Signing (CSC API)"),
                                 info: L("Signs with a certificate held by a trust service provider. Only the document hash is sent; you sign in at the provider in your browser (redirect http://127.0.0.1:PORT/callback)."),
                                 ok: L("Connect"),
                                 rows: [(L("Service URL:"), url), (L("Client ID:"), clientID), (L("Client secret:"), secret),
                                        (L("Redirect port:"), port), (L("Access token:"), token)])
        guard alert.runModal() == .alertFirstButtonReturn, let base = URL(string: url.stringValue.trimmingCharacters(in: .whitespaces)) else { return nil }
        d.set(url.stringValue, forKey: "csc.url")
        d.set(clientID.stringValue, forKey: "csc.clientID")
        d.set(port.stringValue, forKey: "csc.port")
        var config = CSCClient.Config(baseURL: base)
        config.accessToken = token.stringValue.isEmpty ? nil : token.stringValue
        config.clientID = clientID.stringValue.isEmpty ? nil : clientID.stringValue
        config.clientSecret = secret.stringValue.isEmpty ? nil : secret.stringValue
        config.redirectPort = UInt16(port.stringValue) ?? 8765
        let client = CSCClient(config)
        do {
            let credentials = try client.listCredentials().filter { !$0.chain.isEmpty }
            guard !credentials.isEmpty else { throw CSCError.service(L("no credentials with certificates")) }
            var chosen = credentials[0]
            if credentials.count > 1 {
                let list = NSPopUpButton(frame: .zero, pullsDown: false)
                list.addItems(withTitles: credentials.map(\.label))
                let pick = NSAlert.form(L("Choose a Certificate"), ok: L("Choose"), rows: [(L("Certificate:"), list)])
                guard pick.runModal() == .alertFirstButtonReturn else { return nil }
                chosen = credentials[list.indexOfSelectedItem]
            }
            return CSCSigner(client: client, credential: chosen, authData: askAuthData)
        } catch {
            NSApp.presentError(error)
            return nil
        }
    }

    /// PIN and/or one-time password for an explicitly authorized remote credential.
    static func askAuthData(_ credential: CSCClient.Credential) throws -> (pin: String?, otp: String?) {
        let pin = NSSecureTextField(), otp = NSTextField()
        var rows: [(String, NSView)] = []
        if credential.needsPIN || !credential.needsOTP { rows.append((L("PIN:"), pin)) }
        if credential.needsOTP { rows.append((L("One-time code:"), otp)) }
        let alert = NSAlert.form(L("Authorize Signature"), info: credential.label, ok: L("Sign"), rows: rows)
        alert.window.initialFirstResponder = rows[0].1
        guard alert.runModal() == .alertFirstButtonReturn else { throw CSCError.service(L("authorization was cancelled")) }
        return (rows.contains { $0.1 === pin } ? pin.stringValue : nil, credential.needsOTP ? otp.stringValue : nil)
    }

    static func importCertificate() -> SigningIdentity? {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.init(filenameExtension: "p12")!, .init(filenameExtension: "pfx")!]
        panel.message = L("Choose a certificate file with a private key (.p12 / .pfx)")
        guard panel.runModal() == .OK, let url = panel.url, let data = try? Data(contentsOf: url) else { return nil }
        let field = NSSecureTextField()
        let alert = NSAlert.form(L("Certificate Password"), info: url.lastPathComponent, ok: L("Import"), rows: [(L("Password:"), field)])
        alert.window.initialFirstResponder = field
        guard alert.runModal() == .alertFirstButtonReturn else { return nil }
        do {
            return try CertificateStore.importPKCS12(data, password: field.stringValue, toKeychain: true)
        } catch {
            NSApp.presentError(error)
            return nil
        }
    }

    static func createCertificate() -> SigningIdentity? {
        let name = NSTextField(string: NSFullUserName())
        let email = NSTextField(string: "")
        email.placeholderString = "name@example.com"
        let org = NSTextField(string: "")
        org.placeholderString = L("Optional")
        let alert = NSAlert.form(L("New Signing Certificate"),
                                 info: L("A self-signed certificate valid for 5 years. Fine for internal documents; a legally binding signature needs a certificate from a certification authority."),
                                 ok: L("Create"), rows: [(L("Name:"), name), ("Email:", email), (L("Organisation:"), org)])
        guard alert.runModal() == .alertFirstButtonReturn, !name.stringValue.isEmpty else { return nil }
        do {
            return try CertificateStore.createSelfSigned(name: name.stringValue, email: email.stringValue, organization: org.stringValue)
        } catch {
            NSApp.presentError(error)
            return nil
        }
    }

    static func showResults(_ signatures: [SignatureInfo], window: NSWindow?) {
        let alert = NSAlert()
        alert.messageText = signatures.isEmpty ? L("This document has no digital signatures") : L("Digital signatures: %d", signatures.count)
        alert.icon = Theme42.symbol(signatures.isEmpty ? "seal" : "checkmark.seal.fill", size: 40)
        if !signatures.isEmpty {
            let stack = NSStackView(views: signatures.enumerated().map { card($0.element, index: $0.offset + 1) })
            stack.orientation = .vertical
            stack.alignment = .leading
            stack.spacing = 10
            stack.frame.size = stack.fittingSize
            alert.accessoryView = stack
        }
        if let window { alert.beginSheetModal(for: window) } else { alert.runModal() }
    }

    static func card(_ s: SignatureInfo, index: Int) -> NSView {
        let poaError = s.powerOfAttorney.contains { $0.level == .error }
        let style: BannerView.Style = poaError ? .error : s.status == .valid ? (s.coversWholeFile ? .success : .info)
            : s.status == .untrusted || s.status == .notChecked ? .warning : .error
        let color: NSColor = style == .success ? .systemGreen : style == .info ? .systemBlue : style == .warning ? .systemOrange : .systemRed
        let symbol = style == .success ? "checkmark.seal.fill" : style == .error ? "xmark.seal.fill" : "exclamationmark.triangle.fill"
        let icon = NSImageView(image: Theme42.symbol(symbol, size: 20, weight: .semibold) ?? NSImage())
        icon.contentTintColor = color

        let title = NSTextField(labelWithString: s.email.map { "\(s.signer) · \($0)" } ?? s.signer)
        title.font = .systemFont(ofSize: 13, weight: .semibold)
        var lines = [s.summary]
        if let d = s.date { lines.append(L("Signed: %@", d.formatted(date: .long, time: .shortened))) }
        if let t = s.timestamp { lines.append(L("Trusted timestamp: %@", t.formatted(date: .long, time: .standard))) }
        if let level = s.level { lines.append(L("Format: %@", level)) }
        if let ltv = s.ltvSummary { lines.append(ltv) }
        if let r = s.reason { lines.append(L("Reason: %@", r)) }
        if let l = s.location { lines.append(L("Location: %@", l)) }
        lines += s.details
        if s.status == .untrusted || s.status == .notChecked, let t = s.trustMessage { lines.append(t) }
        if !s.powerOfAttorney.isEmpty {
            lines.append(L("Power of attorney (МЧД):"))
            for f in s.powerOfAttorney {
                let mark = f.level == .ok ? "✓" : f.level == .error ? "✗" : f.level == .warning ? "!" : "·"
                lines.append("\(mark) \(f.text)")
            }
        }
        let body = NSTextField(wrappingLabelWithString: lines.joined(separator: "\n"))
        body.font = .systemFont(ofSize: 12)
        body.textColor = .secondaryLabelColor
        body.preferredMaxLayoutWidth = 360

        let text = NSStackView(views: [title, body])
        text.orientation = .vertical
        text.alignment = .leading
        text.spacing = 3
        let row = NSStackView(views: [icon, text])
        row.alignment = .top
        row.spacing = 10
        return row
    }
}

/// Small horizontal row of push buttons with closure actions (used inside alerts).
final class ButtonRow: NSStackView {
    private var handlers: [() -> Void] = []

    func add(_ title: String, _ handler: @escaping () -> Void) {
        let b = NSButton(title: title, target: self, action: #selector(tap(_:)))
        b.bezelStyle = .push
        b.controlSize = .small
        b.tag = handlers.count
        handlers.append(handler)
        addArrangedSubview(b)
    }

    @objc private func tap(_ sender: NSButton) { handlers[sender.tag]() }
}

/// The digital signature form, shared by the popover at Sign ▾ (certificate, reason, location; the rest under
/// More) and the modal form. The certificate list holds only certificates that can sign documents now, the last used
/// selected; with none, the form says where to get one.
final class SignForm: NSObject {
    static let help = L("The signature is added to a copy of the document. Certificates come from the macOS Keychain, the Secure Enclave (Get a Certificate…), a smart card (PKCS#11, e.g. e-imza), a remote signing service (CSC) or, for GOST signatures, CryptoPro CSP. Long-term levels (B-T and above) need the timestamp server.")

    let stampSelected: Bool
    var choices = SignDialog.choices()
    let popup = NSPopUpButton(frame: .zero, pullsDown: false)
    let pin = NSSecureTextField()
    let reason: NSTextField
    let location: NSTextField
    let actions = ButtonRow()
    let poaLabel = NSTextField(labelWithString: L("None"))
    let poaRow = ButtonRow()
    let visible: NSButton
    let handwriting: NSPopUpButton
    let handwritingChoices: [HandwrittenSignature.Choice]
    let timestamp = NSButton(checkboxWithTitle: L("Add a trusted timestamp (needs internet)"), target: nil, action: nil)
    let tsa: NSTextField
    let format = NSPopUpButton(frame: .zero, pullsDown: false)
    let empty = NSTextField(wrappingLabelWithString: L("No certificate for signing documents. Import a .p12 file, insert a smart card or get a certificate from a certification authority."))
    var attachments: [EmbeddedFile] = []
    weak var signButton: NSButton?
    /// Called when the dialog should close to run another window (Get a Certificate…).
    var dismiss: (() -> Void)?

    init(stampSelected: Bool) {
        self.stampSelected = stampSelected
        let d = UserDefaults.standard
        reason = NSTextField(string: d.string(forKey: "sign.reason") ?? L("I agree with the content of this document"))
        location = NSTextField(string: d.string(forKey: "sign.location") ?? "")
        location.placeholderString = L("City (optional)")
        visible = NSButton(checkboxWithTitle: stampSelected ? L("Visible signature (in place of the selected image)") : L("Visible signature (bottom right of the current page)"),
                           target: nil, action: nil)
        visible.state = stampSelected || d.bool(forKey: "sign.visible") ? .on : .off
        (handwriting, handwritingChoices) = HandwrittenSignature.popup(selecting: HandwrittenSignature.selected)
        handwriting.isEnabled = !stampSelected
        timestamp.state = d.object(forKey: "sign.tsa") == nil || d.bool(forKey: "sign.tsa") ? .on : .off
        tsa = NSTextField(string: d.string(forKey: "sign.tsaURL") ?? "http://timestamp.digicert.com")
        format.addItems(withTitles: PAdESLevel.allCases.map(\.title))
        format.selectItem(at: d.object(forKey: "sign.level") == nil ? PAdESLevel.baselineLTA.rawValue : d.integer(forKey: "sign.level"))
        super.init()
        pin.placeholderString = L("Container PIN (if it has one)")
        popup.target = self
        popup.action = #selector(popupChanged)
        popup.identifier = NSUserInterfaceItemIdentifier("PDF42.sign.certificate")
        reason.identifier = NSUserInterfaceItemIdentifier("PDF42.sign.reason")
        location.identifier = NSUserInterfaceItemIdentifier("PDF42.sign.location")
        empty.textColor = .secondaryLabelColor
        empty.preferredMaxLayoutWidth = 300
        poaLabel.lineBreakMode = .byTruncatingMiddle
        actions.add(L("Import .p12…")) { [weak self] in
            if let id = SignDialog.importCertificate() { self?.reload(select: SignDialog.Choice.keychain(id).title) }
        }
        actions.add(L("Create…")) { [weak self] in
            if let id = SignDialog.createCertificate() { self?.reload(select: SignDialog.Choice.keychain(id).title) }
        }
        actions.add(L("Get a Certificate…")) { [weak self] in
            // Closes this form: the wizard is a normal window and the certificate takes days to arrive.
            if let dismiss = self?.dismiss { dismiss() } else { NSApp.stopModal() }
            DispatchQueue.main.async { CertificateWizard.show() }
        }
        actions.add(L("Remote (CSC)…")) { [weak self] in
            guard let self, let signer = SignDialog.connectRemote() else { return }
            self.choices.append(.remote(signer))
            self.fill(select: SignDialog.Choice.remote(signer).title)
        }
        actions.add(L("Smart Card…")) { [weak self] in
            // e-imza and other PKCS#11 cards; the qualified (non-repudiation) certificate first.
            guard let self else { return }
            let cards = DocumentSigningUI.readSmartCards().sorted { $0.1.keyUsage.nonRepudiation && !$1.1.keyUsage.nonRepudiation }
            guard !cards.isEmpty else { return }
            self.choices.removeAll { if case .card = $0 { return true } else { return false } }
            self.choices += cards.map { SignDialog.Choice.card($0.0, $0.1) }
            self.fill(select: SignDialog.Choice.card(cards[0].0, cards[0].1).title)
        }
        actions.add(L("CryptoPro (GOST)…")) { [weak self] in
            if SignDialog.showCryptoPro() { self?.reload() }
        }
        poaRow.add(L("Choose МЧД…")) { [weak self] in
            guard let self, let files = SignDialog.choosePowerOfAttorney() else { return }
            self.attachments = files
            self.poaLabel.stringValue = files.map(\.name).joined(separator: ", ")
        }
        poaRow.add(L("Remove")) { [weak self] in self?.attachments = []; self?.poaLabel.stringValue = L("None") }
        poaRow.addArrangedSubview(poaLabel)
        fill()
    }

    /// The three fields of the popover.
    var basicRows: [(String, NSView)] { [(L("Certificate:"), popup), (L("Reason:"), reason), (L("Location:"), location)] }
    /// Under More: timestamp, appearance and PAdES level, the other certificate sources, PIN and power of attorney.
    var moreRows: [(String, NSView)] {
        [("", timestamp), (L("TSA server:"), tsa), ("", visible), (L("Handwritten:"), handwriting), (L("Format:"), format),
         (L("PIN:"), pin), (L("Power of attorney:"), poaRow), ("", actions)]
    }
    var allRows: [(String, NSView)] { [(L("Certificate:"), popup), ("", actions), (L("PIN:"), pin), (L("Reason:"), reason), (L("Location:"), location),
                                       (L("Power of attorney:"), poaRow), ("", visible), (L("Handwritten:"), handwriting), (L("Format:"), format),
                                       ("", timestamp), (L("TSA server:"), tsa)] }

    var selected: SignDialog.Choice? {
        let i = popup.indexOfSelectedItem
        return i >= 0 && i < choices.count ? choices[i] : nil
    }

    func reload(select title: String? = nil) {
        choices = SignDialog.choices()
        fill(select: title)
    }

    func fill(select title: String? = nil) {
        popup.removeAllItems()
        popup.addItems(withTitles: choices.map(\.title))
        if choices.isEmpty { popup.addItem(withTitle: L("No certificates")) }
        if let title, let i = choices.firstIndex(where: { $0.title == title }) { popup.selectItem(at: i) }
        else if let last = UserDefaults.standard.string(forKey: "sign.certificate"), let i = choices.firstIndex(where: { $0.title == last }) { popup.selectItem(at: i) }
        popup.isEnabled = !choices.isEmpty
        empty.isHidden = !choices.isEmpty
        signButton?.isEnabled = !choices.isEmpty
        popupChanged()
    }

    @objc func popupChanged() {
        if case .gost? = selected { pin.isEnabled = true } else { pin.isEnabled = false }
    }

    /// Reads the form; nil after telling the user what is missing (or when they cancel a follow-up question).
    func resolve() -> (options: PDFSigner.Options, visible: Bool, attachments: [EmbeddedFile])? {
        guard let choice = selected else { NSSound.beep(); return nil }
        let d = UserDefaults.standard
        let timestampURL: URL?
        if timestamp.state == .on {
            let value = tsa.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            guard let url = URL(string: value), ["http", "https"].contains(url.scheme?.lowercased() ?? ""),
                  url.host?.isEmpty == false else {
                let error = NSAlert(); error.messageText = L("Enter a valid HTTP or HTTPS timestamp URL.")
                error.runModal(); return nil
            }
            timestampURL = url
        } else { timestampURL = nil }
        d.set(reason.stringValue, forKey: "sign.reason")
        d.set(location.stringValue, forKey: "sign.location")
        d.set(visible.state == .on, forKey: "sign.visible")
        d.set(timestamp.state == .on, forKey: "sign.tsa")
        d.set(tsa.stringValue, forKey: "sign.tsaURL")
        d.set(choice.title, forKey: "sign.certificate")
        d.set(format.indexOfSelectedItem, forKey: "sign.level")
        if !stampSelected {
            let i = handwriting.indexOfSelectedItem - 1
            HandwrittenSignature.selected = i >= 0 && i < handwritingChoices.count ? handwritingChoices[i].url : nil
        }
        let signer: PDFSigner.Signer
        switch choice {
        case .keychain(let id): signer = .keychain(id)
        case .secureEnclave(let key): signer = .secureEnclave(key)
        case .gost(let c):
            signer = .cryptoPro(c, CryptoPro.SignOptions(thumbprint: c.thumbprint, pin: pin.stringValue.isEmpty ? nil : pin.stringValue))
        case .remote(let r): signer = .remote(r)
        case .card(let token, let cert):
            guard let cardPIN = DocumentSigningUI.askPIN(token: token, certificate: cert) else { return nil }
            do {
                signer = .smartCard(try PKCS11CMSSigner(token: token, certificate: cert, pin: cardPIN))
            } catch {
                NSApp.presentError(error)
                return nil
            }
        }
        var o = PDFSigner.Options(signer: signer, reason: reason.stringValue, location: location.stringValue)
        // GOST signatures keep CryptoPro's format; the PAdES level applies to Keychain and CSC signers.
        o.level = signer.isGOST ? .legacy : PAdESLevel(rawValue: format.indexOfSelectedItem) ?? .baselineB
        o.timestampURL = timestampURL
        if !signer.isGOST, o.level >= .baselineT, o.timestampURL == nil {
            let ask = NSAlert()
            ask.messageText = L("%@ needs a trusted timestamp", o.level.title)
            ask.informativeText = L("Turn on the timestamp, or the document is signed as PAdES B-B.")
            ask.addButton(withTitle: L("Sign as B-B"))
            ask.addButton(withTitle: L("Cancel"))
            guard ask.runModal() == .alertFirstButtonReturn else { return nil }
            o.level = .baselineB
        }
        return (o, visible.state == .on, attachments)
    }
}

/// Sign ▾ › Sign Digitally: a popover at the button with three fields (certificate, reason, location), the rest
/// under More, and Sign. Esc or a click outside closes it; there is no Cancel.
final class SignPopoverController: NSViewController {
    let form: SignForm
    var onSign: (((options: PDFSigner.Options, visible: Bool, attachments: [EmbeddedFile])) -> Void)?
    weak var popover: NSPopover?
    private var moreGrid: NSGridView!
    private let moreButton = NSButton()

    init(stampSelected: Bool) {
        form = SignForm(stampSelected: stampSelected)
        super.init(nibName: nil, bundle: nil)
        form.dismiss = { [weak self] in self?.popover?.close() }
    }

    required init?(coder: NSCoder) { fatalError("not supported") }

    override func loadView() {
        func grid(_ rows: [(String, NSView)]) -> NSGridView {
            let g = NSGridView(views: rows.map { [$0.0.isEmpty ? NSGridCell.emptyContentView : NSTextField(labelWithString: $0.0), $0.1] })
            g.rowSpacing = 8
            g.columnSpacing = 8
            g.column(at: 0).xPlacement = .trailing
            g.rowAlignment = .firstBaseline
            return g
        }
        for f in [form.reason, form.location, form.tsa] { f.widthAnchor.constraint(greaterThanOrEqualToConstant: 260).isActive = true }
        let basic = grid(form.basicRows)
        moreGrid = grid(form.moreRows)
        moreGrid.isHidden = true
        moreButton.title = L("More")
        moreButton.bezelStyle = .disclosure
        moreButton.setButtonType(.pushOnPushOff)
        moreButton.target = self
        moreButton.action = #selector(toggleMore)
        moreButton.identifier = NSUserInterfaceItemIdentifier("PDF42.sign.more")
        let moreLabel = NSTextField(labelWithString: L("More"))
        let moreRow = NSStackView(views: [moreButton, moreLabel])
        moreRow.spacing = 4
        let sign = NSButton(title: L("Sign…"), target: self, action: #selector(signClicked))
        sign.keyEquivalent = "\r"
        sign.bezelStyle = .push
        sign.identifier = NSUserInterfaceItemIdentifier("PDF42.sign.button")
        form.signButton = sign
        let bottom = NSStackView(views: [moreRow, NSView(), sign])
        let title = NSTextField(labelWithString: L("Sign Digitally"))
        title.font = .systemFont(ofSize: 13, weight: .semibold)
        let stack = NSStackView(views: [title, basic, form.empty, moreGrid, bottom])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.edgeInsets = NSEdgeInsets(top: 16, left: 18, bottom: 16, right: 18)
        stack.setHuggingPriority(.required, for: .vertical)
        bottom.widthAnchor.constraint(equalTo: basic.widthAnchor).isActive = true
        view = stack
        form.fill()
        resize()
    }

    private func resize() {
        view.layoutSubtreeIfNeeded()
        preferredContentSize = view.fittingSize
    }

    @objc private func toggleMore() {
        moreGrid.isHidden = moreButton.state != .on
        resize()
    }

    @objc private func signClicked() {
        guard let result = form.resolve() else { return }
        popover?.close()
        onSign?(result)
    }
}
