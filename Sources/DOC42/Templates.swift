import AppKit
import Shared

/// File › New from Template… (approved 2026-12-08, canvas page 4a): built-in document templates. Each is built as
/// styled text with the editor's own paragraph styles, opens as a new untitled document, and its preview is the first
/// page laid out by the same page renderer the editor and PDF export use. Body text has English, Russian and Turkish
/// versions; other interface languages get the English text (template names and categories are translated in all).
enum DocTemplates {
    static var categories: [String] { [L("Letters"), L("Contracts"), L("Reports"), L("Personal")] }

    struct Template {
        let name: String
        let about: String
        let category: String
        let build: () -> NSAttributedString
    }

    static var all: [Template] {
        [
            Template(name: L("Letter"), about: L("Letterhead with your details"), category: L("Letters"), build: letter),
            Template(name: L("Contract"), about: L("Parties, subject, signatures"), category: L("Contracts"), build: contract),
            Template(name: L("Résumé"), about: L("Experience and education"), category: L("Personal"), build: resume),
            Template(name: L("Report"), about: L("Title and sections"), category: L("Reports"), build: report),
            Template(name: L("Memo"), about: L("To, from, subject"), category: L("Letters"), build: memo),
            Template(name: L("Meeting Minutes"), about: L("Attendees and decisions"), category: L("Reports"), build: minutes),
        ]
    }

    static func cards() -> [WelcomeCard] {
        all.map { t in
            WelcomeCard(title: t.name, subtitle: t.about, category: t.category, load: { done in
                DispatchQueue.main.async { done(preview(t.build())) }
            }) { open(t.build()) }
        }
    }

    /// A new untitled document with the template's text.
    static func open(_ text: NSAttributedString) {
        let controller = NSDocumentController.shared
        guard let type = controller.defaultType,
              let doc = try? controller.makeUntitledDocument(ofType: type) as? TextDocument else { return }
        doc.storage.setAttributedString(text)
        controller.addDocument(doc)
        doc.makeWindowControllers()
        doc.showWindows()
    }

    /// The first page as the editor lays it out (A4 with the default margins).
    static func preview(_ text: NSAttributedString) -> NSImage? {
        let doc = TextDocument()
        doc.storage.setAttributedString(text)
        let view = doc.offscreenPages()
        defer { view.detach() }
        guard let card = view.cards.first else { return nil }
        let image = NSImage(data: card.dataWithPDF(inside: card.bounds))
        image?.size = card.bounds.size
        return image
    }

    // MARK: Building blocks

    /// Body text in the interface language: English, Russian or Turkish (English for the other languages).
    private static func t(_ en: String, _ ru: String, _ tr: String) -> String {
        switch Language.current {
        case .ru: return ru
        case .tr: return tr
        default: return en
        }
    }

    private static func style(_ i: Int) -> Styles { Styles.all[i] }
    private static let title = 0, h1 = 1, h2 = 2, h3 = 3, body = 4

    private final class Builder {
        let text = NSMutableAttributedString()

        func add(_ s: String, _ styleIndex: Int = DocTemplates.body, align: NSTextAlignment = .natural, bold: Bool = false,
                 color: NSColor? = nil, after: CGFloat? = nil, size: CGFloat? = nil) {
            let st = DocTemplates.style(styleIndex)
            var attrs = st.attributes
            let p = (st.paragraph.mutableCopy() as? NSMutableParagraphStyle) ?? NSMutableParagraphStyle()
            p.alignment = align
            if let after { p.paragraphSpacing = after }
            attrs[.paragraphStyle] = p
            var font = st.font
            if let size { font = NSFontManager.shared.convert(font, toSize: size) }
            if bold { font = NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask) }
            attrs[.font] = font
            if let color { attrs[.foregroundColor] = color }
            if styleIndex != DocTemplates.body, let id = Styles.wordIds[styleIndex] { attrs[Styles.styleKey] = id }
            text.append(NSAttributedString(string: s + "\n", attributes: attrs))
        }

        /// Two signature lines side by side, written as one tab-separated line.
        func signatures(_ left: String, _ right: String) {
            let st = DocTemplates.style(DocTemplates.body)
            let p = (st.paragraph.mutableCopy() as? NSMutableParagraphStyle) ?? NSMutableParagraphStyle()
            p.tabStops = [NSTextTab(textAlignment: .left, location: 260)]
            p.paragraphSpacingBefore = 28
            var attrs = st.attributes
            attrs[.paragraphStyle] = p
            text.append(NSAttributedString(string: "______________________\t______________________\n", attributes: attrs))
            p.paragraphSpacingBefore = 0
            attrs[.foregroundColor] = NSColor(white: 0.4, alpha: 1)
            attrs[.font] = NSFontManager.shared.convert(st.font, toSize: 10)
            text.append(NSAttributedString(string: "\(left)\t\(right)\n", attributes: attrs))
        }
    }

    private static var today: String {
        let f = DateFormatter()
        f.locale = Locale(identifier: Language.current.rawValue)
        f.dateStyle = .long
        return f.string(from: Date())
    }

    // MARK: Templates

    static func letter() -> NSAttributedString {
        let b = Builder()
        let accent = NSColor(srgbRed: 0.09, green: 0.35, blue: 0.84, alpha: 1)
        b.add(t("Your Company", "Ваша компания", "Şirketiniz"), body, bold: true, color: accent, after: 2, size: 16)
        b.add(t("Street, building · City, postcode", "Улица, дом · Город, индекс", "Cadde, bina · Şehir, posta kodu"), body, color: .darkGray, after: 0, size: 10)
        b.add(t("+1 000 000 00 00 · mail@example.com", "+7 000 000-00-00 · mail@example.com", "+90 000 000 00 00 · mail@example.com"), body, color: .darkGray, after: 28, size: 10)
        b.add(today, body, align: .right, after: 18)
        b.add(t("Recipient name", "Имя получателя", "Alıcının adı"), body, bold: true, after: 0)
        b.add(t("Position, organisation", "Должность, организация", "Görevi, kurum"), body, after: 0)
        b.add(t("Address", "Адрес", "Adres"), body, after: 22)
        b.add(t("Subject: what the letter is about", "Тема: о чём письмо", "Konu: mektubun konusu"), body, bold: true, after: 14)
        b.add(t("Dear Ms Smith,", "Уважаемая Анна Петровна!", "Sayın Ayşe Hanım,"), body, after: 10)
        b.add(t("Start with why you are writing. Keep the first paragraph to one or two sentences so the reader knows at once what you need.",
                "Начните с того, зачем вы пишете. Первый абзац — одно-два предложения, чтобы читатель сразу понял, что вам нужно.",
                "Neden yazdığınızla başlayın. İlk paragrafı bir iki cümlede tutun; okuyan neye ihtiyacınız olduğunu hemen anlasın."))
        b.add(t("Give the details in the second paragraph: dates, amounts, references to earlier letters or contracts.",
                "Во втором абзаце — подробности: даты, суммы, ссылки на прошлые письма или договоры.",
                "İkinci paragrafta ayrıntıları verin: tarihler, tutarlar, önceki yazışmalara veya sözleşmelere atıflar."))
        b.add(t("Finish with the next step you expect and how to reach you.",
                "Закончите следующим шагом, которого вы ждёте, и тем, как с вами связаться.",
                "Beklediğiniz bir sonraki adımla ve size nasıl ulaşılacağıyla bitirin."), body, after: 22)
        b.add(t("Sincerely,", "С уважением,", "Saygılarımla,"), body, after: 30)
        b.add(t("Your Name", "Ваше Имя", "Adınız Soyadınız"), body, bold: true, after: 0)
        b.add(t("Position", "Должность", "Göreviniz"))
        return b.text
    }

    static func contract() -> NSAttributedString {
        let b = Builder()
        b.add(t("Contract No. ___", "Договор № ___", "Sözleşme No. ___"), h1, align: .center, after: 4)
        b.add(t("for the supply of goods", "поставки товара", "mal tedariki hakkında"), body, align: .center, after: 18)
        b.add(t("City\t\t\t\t\t\t\(today)", "г. Город\t\t\t\t\t\t\(today)", "Şehir\t\t\t\t\t\t\(today)"), body, after: 16)
        b.add(t("Company A, represented by its Director, hereinafter the Supplier, and Company B, represented by its Director, hereinafter the Buyer, have agreed as follows.",
                "ООО «Компания А» в лице директора, далее — Поставщик, и ООО «Компания Б» в лице директора, далее — Покупатель, заключили настоящий договор о нижеследующем.",
                "A Şirketi, Müdürü tarafından temsil edilen, bundan böyle Tedarikçi, ve B Şirketi, Müdürü tarafından temsil edilen, bundan böyle Alıcı, aşağıdaki hususlarda anlaşmıştır."))
        for (heading, line) in [
            (t("1. Subject of the contract", "1. Предмет договора", "1. Sözleşmenin konusu"),
             t("The Supplier delivers and the Buyer accepts and pays for the goods listed in the specification.",
               "Поставщик передаёт, а Покупатель принимает и оплачивает товар по спецификации.",
               "Tedarikçi, şartnamede belirtilen malları teslim eder; Alıcı teslim alır ve bedelini öder.")),
            (t("2. Price and payment", "2. Цена и порядок расчётов", "2. Bedel ve ödeme"),
             t("The total price is ______. Payment within 10 banking days of delivery.",
               "Общая цена договора составляет ______. Оплата в течение 10 банковских дней после поставки.",
               "Toplam bedel ______'dir. Ödeme, teslimattan sonraki 10 iş günü içinde yapılır.")),
            (t("3. Term", "3. Срок действия", "3. Süre"),
             t("The contract is valid from signing until the parties have met their obligations.",
               "Договор действует с момента подписания до полного исполнения обязательств.",
               "Sözleşme imzalandığı andan tarafların yükümlülüklerini yerine getirmesine kadar geçerlidir.")),
        ] {
            b.add(heading, h3)
            b.add(line)
        }
        b.add(t("4. Signatures", "4. Подписи сторон", "4. İmzalar"), h3)
        b.signatures(t("Supplier", "Поставщик", "Tedarikçi"), t("Buyer", "Покупатель", "Alıcı"))
        return b.text
    }

    static func resume() -> NSAttributedString {
        let b = Builder()
        b.add(t("Your Name", "Ваше Имя", "Adınız Soyadınız"), title, after: 2)
        b.add(t("Position you are looking for", "Желаемая должность", "Aradığınız pozisyon"), body, color: .darkGray, after: 4, size: 14)
        b.add("+1 000 000 00 00 · mail@example.com · " + t("City", "Город", "Şehir"), body, color: .darkGray, after: 14, size: 10)
        b.add(t("Experience", "Опыт работы", "Deneyim"), h2)
        b.add(t("Company · Position · 2022–now", "Компания · Должность · 2022 — сейчас", "Şirket · Pozisyon · 2022–günümüz"), body, bold: true, after: 2)
        b.add(t("What you were responsible for and one result with a number.", "За что отвечали и один результат в цифрах.", "Neden sorumlu olduğunuz ve rakamla bir sonuç."))
        b.add(t("Company · Position · 2018–2022", "Компания · Должность · 2018–2022", "Şirket · Pozisyon · 2018–2022"), body, bold: true, after: 2)
        b.add(t("What you were responsible for and one result with a number.", "За что отвечали и один результат в цифрах.", "Neden sorumlu olduğunuz ve rakamla bir sonuç."))
        b.add(t("Education", "Образование", "Eğitim"), h2)
        b.add(t("University · Degree · Year", "Университет · Специальность · Год", "Üniversite · Bölüm · Yıl"))
        b.add(t("Skills", "Навыки", "Beceriler"), h2)
        b.add(t("Languages, software, certificates.", "Языки, программы, сертификаты.", "Diller, yazılımlar, sertifikalar."))
        return b.text
    }

    static func report() -> NSAttributedString {
        let b = Builder()
        b.add(t("Quarterly Report", "Отчёт за квартал", "Üç Aylık Rapor"), title, after: 2)
        b.add(t("Department · Period", "Подразделение · Период", "Birim · Dönem"), body, color: .darkGray, after: 18, size: 14)
        b.add(t("Summary", "Кратко", "Özet"), h1)
        b.add(t("Three sentences: what happened, what it means and what you propose.",
                "Три предложения: что произошло, что это значит и что вы предлагаете.",
                "Üç cümle: ne oldu, ne anlama geliyor ve ne öneriyorsunuz."))
        b.add(t("Results", "Результаты", "Sonuçlar"), h1)
        b.add(t("Key figures compared with the previous period and the plan.",
                "Ключевые показатели в сравнении с прошлым периодом и планом.",
                "Önceki dönem ve planla karşılaştırmalı temel göstergeler."))
        b.add(t("What went well", "Что получилось", "İyi gidenler"), h2)
        b.add(t("Two or three points with facts.", "Два-три пункта с фактами.", "Olgularla iki üç madde."))
        b.add(t("What to improve", "Что улучшить", "Geliştirilecekler"), h2)
        b.add(t("Two or three points with causes.", "Два-три пункта с причинами.", "Nedenleriyle iki üç madde."))
        b.add(t("Next steps", "Следующие шаги", "Sonraki adımlar"), h1)
        b.add(t("Who does what, and by when.", "Кто, что и к какому сроку делает.", "Kim, neyi, ne zamana kadar yapacak."))
        return b.text
    }

    static func memo() -> NSAttributedString {
        let b = Builder()
        b.add(t("Memo", "Служебная записка", "İç Yazışma"), h1, after: 14)
        for (k, v) in [(t("To:", "Кому:", "Kime:"), t("Name, position", "Имя, должность", "Ad, görev")),
                       (t("From:", "От кого:", "Kimden:"), t("Name, position", "Имя, должность", "Ad, görev")),
                       (t("Date:", "Дата:", "Tarih:"), today),
                       (t("Subject:", "Тема:", "Konu:"), t("In a few words", "В нескольких словах", "Birkaç kelimeyle"))] {
            let line = NSMutableAttributedString(attributedString: plain("\(k)\t\(v)\n", tab: 80))
            line.addAttribute(.font, value: NSFontManager.shared.convert(style(body).font, toHaveTrait: .boldFontMask),
                              range: NSRange(location: 0, length: (k as NSString).length))
            b.text.append(line)
        }
        b.add("", body, after: 8)
        b.add(t("State the matter and what you ask for. Give background only as far as the reader needs it to decide.",
                "Изложите вопрос и свою просьбу. Предысторию давайте настолько, насколько она нужна для решения.",
                "Konuyu ve talebinizi belirtin. Arka planı yalnızca okuyanın karar vermesi için gerektiği kadar verin."))
        return b.text
    }

    static func minutes() -> NSAttributedString {
        let b = Builder()
        b.add(t("Meeting Minutes", "Протокол встречи", "Toplantı Tutanağı"), h1, after: 4)
        b.add(today + " · " + t("Room or video call", "Переговорная или видеосвязь", "Toplantı odası veya görüntülü görüşme"), body, color: .darkGray, after: 14)
        b.add(t("Attendees", "Участники", "Katılımcılar"), h3)
        b.add(t("Names and roles.", "Имена и роли.", "Adlar ve roller."))
        b.add(t("Agenda", "Повестка", "Gündem"), h3)
        b.add(t("1. First question\n2. Second question", "1. Первый вопрос\n2. Второй вопрос", "1. Birinci konu\n2. İkinci konu"))
        b.add(t("Decisions", "Решения", "Kararlar"), h3)
        b.add(t("What was decided on each question.", "Что решили по каждому вопросу.", "Her konuda ne karar verildi."))
        b.add(t("Action items", "Поручения", "Görevler"), h3)
        b.add(t("Task — owner — due date", "Задача — ответственный — срок", "Görev — sorumlu — tarih"))
        return b.text
    }

    private static func plain(_ s: String, tab: CGFloat) -> NSAttributedString {
        let st = style(body)
        let p = (st.paragraph.mutableCopy() as? NSMutableParagraphStyle) ?? NSMutableParagraphStyle()
        p.tabStops = [NSTextTab(textAlignment: .left, location: tab)]
        p.paragraphSpacing = 2
        var attrs = st.attributes
        attrs[.paragraphStyle] = p
        return NSAttributedString(string: s, attributes: attrs)
    }
}
