//! DOC42 and XLS42 templates for the Windows and Linux hosts (approved 2026-12-08, canvas page 4a): the same six of
//! each as the Mac (`Sources/DOC42/Templates.swift`, `Sources/XLS42/Templates.swift`) and the web
//! (`web/src/apps/templates.ts`). They appear in the shared templates window after the blank card, with a category
//! choice above them. Documents are styled HTML that the document core imports; workbooks are edit42 commands on a
//! new workbook (formulas work). Body text is English, Russian or Turkish (English for the other interface
//! languages); names, descriptions and categories go through the UI catalog in every language.
use chrono::Datelike;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A template card: `name`, `about` and `category` are English catalog keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub category: &'static str,
}

const fn template(id: &'static str, name: &'static str, about: &'static str, category: &'static str) -> Template {
    Template { id, name, about, category }
}

pub const DOCUMENT_CATEGORIES: [&str; 4] = ["Letters", "Contracts", "Reports", "Personal"];
pub const DOCUMENTS: [Template; 6] = [
    template("letter", "Letter", "Letterhead with your details", "Letters"),
    template("contract", "Contract", "Parties, subject, signatures", "Contracts"),
    template("resume", "Résumé", "Experience and education", "Personal"),
    template("report", "Report", "Title and sections", "Reports"),
    template("memo", "Memo", "To, from, subject", "Letters"),
    template("minutes", "Meeting Minutes", "Attendees and decisions", "Reports"),
];

pub const SHEET_CATEGORIES: [&str; 3] = ["Finance", "Work", "Home"];
pub const SHEETS: [Template; 6] = [
    template("budget", "Monthly Budget", "Income, expenses, balance", "Finance"),
    template("invoice", "Invoice", "Items and total", "Finance"),
    template("expenses", "Expense Tracker", "By category", "Finance"),
    template("vacations", "Vacation Schedule", "Employees by month", "Work"),
    template("timesheet", "Timesheet", "Hours by day", "Work"),
    template("todo", "To-Do List", "Due dates and checkmarks", "Home"),
];

/// The id of the category choice above the cards.
pub const CATEGORY_FILTER: &str = "category";
/// The chosen category (0 = all); one app runs per process, so one value serves its templates window.
static CATEGORY: AtomicUsize = AtomicUsize::new(0);

/// The category choice: All, then `categories`, translated.
pub fn category_filter(categories: &[&str]) -> crate::start::TemplateFilter {
    let tr = crate::localization::text;
    let mut options = vec![tr("All")];
    options.extend(categories.iter().map(|c| tr(c)));
    let selected = CATEGORY.load(Ordering::Relaxed).min(categories.len());
    crate::start::TemplateFilter { id: CATEGORY_FILTER.into(), label: tr("Category"), options, selected }
}

/// The person chose option `index` of the category choice.
pub fn set_category(filter: &str, index: usize) {
    if filter == CATEGORY_FILTER {
        CATEGORY.store(index, Ordering::Relaxed);
    }
}

/// The cards of the chosen category, translated.
pub fn cards(templates: &[Template], categories: &[&str]) -> Vec<crate::start::TemplateCard> {
    let tr = crate::localization::text;
    let chosen = CATEGORY.load(Ordering::Relaxed);
    let category = chosen.checked_sub(1).and_then(|i| categories.get(i).copied());
    templates
        .iter()
        .filter(|t| category.is_none_or(|c| c == t.category))
        .map(|t| crate::start::TemplateCard { id: t.id.into(), title: tr(t.name), description: tr(t.about), detail: tr(t.category) })
        .collect()
}

/// The body-text language for the interface language: "ru", "tr" or "en".
pub fn body_language(interface: &str) -> &'static str {
    match interface {
        "ru" => "ru",
        "tr" => "tr",
        _ => "en",
    }
}

/// Today's date in the body language ("8 December 2026", "8 декабря 2026 г.", "8 Aralık 2026").
pub fn long_date(date: chrono::NaiveDate, language: &str) -> String {
    const RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
    const TR: [&str; 12] = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
    const EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let month = date.month0() as usize;
    match language {
        "ru" => format!("{} {} {} г.", date.day(), RU[month], date.year()),
        "tr" => format!("{} {} {}", date.day(), TR[month], date.year()),
        _ => format!("{} {} {}", date.day(), EN[month], date.year()),
    }
}

fn months(language: &str) -> [&'static str; 12] {
    match language {
        "ru" => ["янв", "февр", "март", "апр", "май", "июнь", "июль", "авг", "сент", "окт", "нояб", "дек"],
        "tr" => ["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"],
        _ => ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    }
}

fn weekdays(language: &str) -> [&'static str; 7] {
    match language {
        "ru" => ["пн", "вт", "ср", "чт", "пт", "сб", "вс"],
        "tr" => ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"],
        _ => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    }
}

/// Picks the English, Russian or Turkish text.
#[derive(Clone, Copy)]
struct Tx(&'static str);
impl Tx {
    fn t(self, en: &str, ru: &str, tr: &str) -> String {
        match self.0 {
            "ru" => ru,
            "tr" => tr,
            _ => en,
        }
        .to_owned()
    }
}

// MARK: - Documents

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Title,
    H1,
    H2,
    H3,
    Body,
}

struct Para {
    text: String,
    kind: Kind,
    align: Option<&'static str>,
    bold: bool,
    color: Option<&'static str>,
    size: Option<u32>,
    after: Option<u32>,
    /// Bold label before a tab (the memo's header lines).
    label: Option<String>,
}

fn para(text: impl Into<String>) -> Para {
    Para { text: text.into(), kind: Kind::Body, align: None, bold: false, color: None, size: None, after: None, label: None }
}

impl Para {
    fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }
    fn align(mut self, align: &'static str) -> Self {
        self.align = Some(align);
        self
    }
    fn bold(mut self) -> Self {
        self.bold = true;
        self
    }
    fn color(mut self, color: &'static str) -> Self {
        self.color = Some(color);
        self
    }
    fn size(mut self, size: u32) -> Self {
        self.size = Some(size);
        self
    }
    fn after(mut self, after: u32) -> Self {
        self.after = Some(after);
        self
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn html(paras: &[Para]) -> String {
    let mut body = String::new();
    for p in paras {
        let mut style = Vec::new();
        if let Some(align) = p.align {
            style.push(format!("text-align:{align}"));
        }
        if let Some(color) = p.color {
            style.push(format!("color:{color}"));
        }
        if let Some(size) = p.size {
            style.push(format!("font-size:{size}pt"));
        } else if p.kind == Kind::Title {
            style.push("font-size:26pt".into());
        }
        if p.bold || p.kind == Kind::Title {
            style.push("font-weight:bold".into());
        }
        let after = p.after.unwrap_or(if p.kind == Kind::Body { 8 } else { 6 });
        style.push(format!("margin-bottom:{after}pt"));
        let tag = match p.kind {
            Kind::H1 => "h1",
            Kind::H2 => "h2",
            Kind::H3 => "h3",
            _ => "p",
        };
        let content = match &p.label {
            Some(label) => format!("<b>{}</b>\t{}", escape(label), escape(&p.text)),
            None => escape(&p.text),
        };
        body.push_str(&format!("<{tag} style=\"{}\">{content}</{tag}>", style.join(";")));
    }
    format!("<!doctype html><html><head><meta charset=\"utf-8\"></head><body>{body}</body></html>")
}

const GREY: &str = "#555555";

fn letter(x: Tx, today: &str) -> Vec<Para> {
    vec![
        para(x.t("Your Company", "Ваша компания", "Şirketiniz")).bold().color("#175AD6").size(16).after(2),
        para(x.t("Street, building · City, postcode", "Улица, дом · Город, индекс", "Cadde, bina · Şehir, posta kodu")).color(GREY).size(10).after(0),
        para(x.t("+1 000 000 00 00 · mail@example.com", "+7 000 000-00-00 · mail@example.com", "+90 000 000 00 00 · mail@example.com")).color(GREY).size(10).after(28),
        para(today).align("right").after(18),
        para(x.t("Recipient name", "Имя получателя", "Alıcının adı")).bold().after(0),
        para(x.t("Position, organisation", "Должность, организация", "Görevi, kurum")).after(0),
        para(x.t("Address", "Адрес", "Adres")).after(22),
        para(x.t("Subject: what the letter is about", "Тема: о чём письмо", "Konu: mektubun konusu")).bold().after(14),
        para(x.t("Dear Ms Smith,", "Уважаемая Анна Петровна!", "Sayın Ayşe Hanım,")).after(10),
        para(x.t(
            "Start with why you are writing. Keep the first paragraph to one or two sentences so the reader knows at once what you need.",
            "Начните с того, зачем вы пишете. Первый абзац — одно-два предложения, чтобы читатель сразу понял, что вам нужно.",
            "Neden yazdığınızla başlayın. İlk paragrafı bir iki cümlede tutun; okuyan neye ihtiyacınız olduğunu hemen anlasın.",
        )),
        para(x.t(
            "Give the details in the second paragraph: dates, amounts, references to earlier letters or contracts.",
            "Во втором абзаце — подробности: даты, суммы, ссылки на прошлые письма или договоры.",
            "İkinci paragrafta ayrıntıları verin: tarihler, tutarlar, önceki yazışmalara veya sözleşmelere atıflar.",
        )),
        para(x.t(
            "Finish with the next step you expect and how to reach you.",
            "Закончите следующим шагом, которого вы ждёте, и тем, как с вами связаться.",
            "Beklediğiniz bir sonraki adımla ve size nasıl ulaşılacağıyla bitirin.",
        ))
        .after(22),
        para(x.t("Sincerely,", "С уважением,", "Saygılarımla,")).after(30),
        para(x.t("Your Name", "Ваше Имя", "Adınız Soyadınız")).bold().after(0),
        para(x.t("Position", "Должность", "Göreviniz")),
    ]
}

fn contract(x: Tx, today: &str) -> Vec<Para> {
    let sections = [
        (
            x.t("1. Subject of the contract", "1. Предмет договора", "1. Sözleşmenin konusu"),
            x.t(
                "The Supplier delivers and the Buyer accepts and pays for the goods listed in the specification.",
                "Поставщик передаёт, а Покупатель принимает и оплачивает товар по спецификации.",
                "Tedarikçi, şartnamede belirtilen malları teslim eder; Alıcı teslim alır ve bedelini öder.",
            ),
        ),
        (
            x.t("2. Price and payment", "2. Цена и порядок расчётов", "2. Bedel ve ödeme"),
            x.t(
                "The total price is ______. Payment within 10 banking days of delivery.",
                "Общая цена договора составляет ______. Оплата в течение 10 банковских дней после поставки.",
                "Toplam bedel ______'dir. Ödeme, teslimattan sonraki 10 iş günü içinde yapılır.",
            ),
        ),
        (
            x.t("3. Term", "3. Срок действия", "3. Süre"),
            x.t(
                "The contract is valid from signing until the parties have met their obligations.",
                "Договор действует с момента подписания до полного исполнения обязательств.",
                "Sözleşme imzalandığı andan tarafların yükümlülüklerini yerine getirmesine kadar geçerlidir.",
            ),
        ),
    ];
    let mut out = vec![
        para(x.t("Contract No. ___", "Договор № ___", "Sözleşme No. ___")).kind(Kind::H1).align("center").after(4),
        para(x.t("for the supply of goods", "поставки товара", "mal tedariki hakkında")).align("center").after(18),
        para(format!("{}\t\t\t\t\t\t{today}", x.t("City", "г. Город", "Şehir"))).after(16),
        para(x.t(
            "Company A, represented by its Director, hereinafter the Supplier, and Company B, represented by its Director, hereinafter the Buyer, have agreed as follows.",
            "ООО «Компания А» в лице директора, далее — Поставщик, и ООО «Компания Б» в лице директора, далее — Покупатель, заключили настоящий договор о нижеследующем.",
            "A Şirketi, Müdürü tarafından temsil edilen, bundan böyle Tedarikçi, ve B Şirketi, Müdürü tarafından temsil edilen, bundan böyle Alıcı, aşağıdaki hususlarda anlaşmıştır.",
        )),
    ];
    for (heading, line) in sections {
        out.push(para(heading).kind(Kind::H3));
        out.push(para(line));
    }
    out.push(para(x.t("4. Signatures", "4. Подписи сторон", "4. İmzalar")).kind(Kind::H3).after(28));
    // One line per party (the Mac sets the two side by side on a tab stop; HTML import has no tab stops).
    out.push(para(format!("{}: ______________________", x.t("Supplier", "Поставщик", "Tedarikçi"))).after(18));
    out.push(para(format!("{}: ______________________", x.t("Buyer", "Покупатель", "Alıcı"))));
    out
}

fn resume(x: Tx) -> Vec<Para> {
    let job = |period: String| {
        [
            para(period).bold().after(2),
            para(x.t(
                "What you were responsible for and one result with a number.",
                "За что отвечали и один результат в цифрах.",
                "Neden sorumlu olduğunuz ve rakamla bir sonuç.",
            )),
        ]
    };
    let mut out = vec![
        para(x.t("Your Name", "Ваше Имя", "Adınız Soyadınız")).kind(Kind::Title).after(2),
        para(x.t("Position you are looking for", "Желаемая должность", "Aradığınız pozisyon")).color(GREY).size(14).after(4),
        para(format!("+1 000 000 00 00 · mail@example.com · {}", x.t("City", "Город", "Şehir"))).color(GREY).size(10).after(14),
        para(x.t("Experience", "Опыт работы", "Deneyim")).kind(Kind::H2),
    ];
    out.extend(job(x.t("Company · Position · 2022–now", "Компания · Должность · 2022 — сейчас", "Şirket · Pozisyon · 2022–günümüz")));
    out.extend(job(x.t("Company · Position · 2018–2022", "Компания · Должность · 2018–2022", "Şirket · Pozisyon · 2018–2022")));
    out.push(para(x.t("Education", "Образование", "Eğitim")).kind(Kind::H2));
    out.push(para(x.t("University · Degree · Year", "Университет · Специальность · Год", "Üniversite · Bölüm · Yıl")));
    out.push(para(x.t("Skills", "Навыки", "Beceriler")).kind(Kind::H2));
    out.push(para(x.t("Languages, software, certificates.", "Языки, программы, сертификаты.", "Diller, yazılımlar, sertifikalar.")));
    out
}

fn report(x: Tx) -> Vec<Para> {
    vec![
        para(x.t("Quarterly Report", "Отчёт за квартал", "Üç Aylık Rapor")).kind(Kind::Title).after(2),
        para(x.t("Department · Period", "Подразделение · Период", "Birim · Dönem")).color(GREY).size(14).after(18),
        para(x.t("Summary", "Кратко", "Özet")).kind(Kind::H1),
        para(x.t(
            "Three sentences: what happened, what it means and what you propose.",
            "Три предложения: что произошло, что это значит и что вы предлагаете.",
            "Üç cümle: ne oldu, ne anlama geliyor ve ne öneriyorsunuz.",
        )),
        para(x.t("Results", "Результаты", "Sonuçlar")).kind(Kind::H1),
        para(x.t(
            "Key figures compared with the previous period and the plan.",
            "Ключевые показатели в сравнении с прошлым периодом и планом.",
            "Önceki dönem ve planla karşılaştırmalı temel göstergeler.",
        )),
        para(x.t("What went well", "Что получилось", "İyi gidenler")).kind(Kind::H2),
        para(x.t("Two or three points with facts.", "Два-три пункта с фактами.", "Olgularla iki üç madde.")),
        para(x.t("What to improve", "Что улучшить", "Geliştirilecekler")).kind(Kind::H2),
        para(x.t("Two or three points with causes.", "Два-три пункта с причинами.", "Nedenleriyle iki üç madde.")),
        para(x.t("Next steps", "Следующие шаги", "Sonraki adımlar")).kind(Kind::H1),
        para(x.t("Who does what, and by when.", "Кто, что и к какому сроку делает.", "Kim, neyi, ne zamana kadar yapacak.")),
    ]
}

fn memo(x: Tx, today: &str) -> Vec<Para> {
    let rows = [
        (x.t("To:", "Кому:", "Kime:"), x.t("Name, position", "Имя, должность", "Ad, görev")),
        (x.t("From:", "От кого:", "Kimden:"), x.t("Name, position", "Имя, должность", "Ad, görev")),
        (x.t("Date:", "Дата:", "Tarih:"), today.to_owned()),
        (x.t("Subject:", "Тема:", "Konu:"), x.t("In a few words", "В нескольких словах", "Birkaç kelimeyle")),
    ];
    let mut out = vec![para(x.t("Memo", "Служебная записка", "İç Yazışma")).kind(Kind::H1).after(14)];
    for (label, value) in rows {
        let mut line = para(value).after(2);
        line.label = Some(label);
        out.push(line);
    }
    out.push(para("").after(8));
    out.push(para(x.t(
        "State the matter and what you ask for. Give background only as far as the reader needs it to decide.",
        "Изложите вопрос и свою просьбу. Предысторию давайте настолько, насколько она нужна для решения.",
        "Konuyu ve talebinizi belirtin. Arka planı yalnızca okuyanın karar vermesi için gerektiği kadar verin.",
    )));
    out
}

fn minutes(x: Tx, today: &str) -> Vec<Para> {
    vec![
        para(x.t("Meeting Minutes", "Протокол встречи", "Toplantı Tutanağı")).kind(Kind::H1).after(4),
        para(format!("{today} · {}", x.t("Room or video call", "Переговорная или видеосвязь", "Toplantı odası veya görüntülü görüşme"))).color(GREY).after(14),
        para(x.t("Attendees", "Участники", "Katılımcılar")).kind(Kind::H3),
        para(x.t("Names and roles.", "Имена и роли.", "Adlar ve roller.")),
        para(x.t("Agenda", "Повестка", "Gündem")).kind(Kind::H3),
        para(x.t("1. First question", "1. Первый вопрос", "1. Birinci konu")).after(2),
        para(x.t("2. Second question", "2. Второй вопрос", "2. İkinci konu")),
        para(x.t("Decisions", "Решения", "Kararlar")).kind(Kind::H3),
        para(x.t("What was decided on each question.", "Что решили по каждому вопросу.", "Her konuda ne karar verildi.")),
        para(x.t("Action items", "Поручения", "Görevler")).kind(Kind::H3),
        para(x.t("Task — owner — due date", "Задача — ответственный — срок", "Görev — sorumlu — tarih")),
    ]
}

/// The document template `id` as HTML for the document core, with body text in `language` (see `body_language`).
pub fn document_html(id: &str, language: &str, date: chrono::NaiveDate) -> Option<String> {
    let x = Tx(body_language(language));
    let today = long_date(date, x.0);
    let paras = match id {
        "letter" => letter(x, &today),
        "contract" => contract(x, &today),
        "resume" => resume(x),
        "report" => report(x),
        "memo" => memo(x, &today),
        "minutes" => minutes(x, &today),
        _ => return None,
    };
    Some(html(&paras))
}

// MARK: - Spreadsheets

const GREEN: &str = "#2E9E5C";
const BAND: &str = "#E8F5EB";
const MONEY: &str = "#,##0.00";

#[derive(Default, Clone, Copy)]
struct Look {
    bold: bool,
    size: Option<u32>,
    fill: Option<&'static str>,
    color: Option<&'static str>,
    format: Option<&'static str>,
    align: Option<&'static str>,
}

const PLAIN: Look = Look { bold: false, size: None, fill: None, color: None, format: None, align: None };
const BOLD: Look = Look { bold: true, ..PLAIN };
const MONEY_LOOK: Look = Look { format: Some(MONEY), ..PLAIN };
const MONEY_BOLD: Look = Look { bold: true, format: Some(MONEY), ..PLAIN };

fn col(i: usize) -> char {
    (b'A' + i as u8) as char
}

/// edit42 commands that build a one-sheet workbook.
struct Sheet {
    commands: Vec<serde_json::Value>,
}

impl Sheet {
    fn new(name: String) -> Self {
        Self { commands: vec![serde_json::json!({ "command": "rename_sheet", "sheet": 0, "name": name })] }
    }
    fn put(&mut self, a1: &str, input: &str, o: Look) {
        use serde_json::json;
        self.commands.push(json!({ "command": "set_cells", "sheet": 0, "range": a1, "values": [[input]] }));
        if o.bold {
            self.commands.push(json!({ "command": "set_text_style", "sheet": 0, "range": a1, "bold": true }));
        }
        let mut format = serde_json::Map::new();
        if let Some(size) = o.size {
            format.insert("font_size".into(), json!(size));
        }
        if let Some(color) = o.color {
            format.insert("color".into(), json!(color));
        }
        if let Some(fill) = o.fill {
            format.insert("background".into(), json!(fill));
        }
        if let Some(align) = o.align {
            format.insert("align".into(), json!(align));
        }
        if !format.is_empty() {
            format.insert("command".into(), json!("set_cell_format"));
            format.insert("sheet".into(), json!(0));
            format.insert("range".into(), json!(a1));
            self.commands.push(serde_json::Value::Object(format));
        }
        if let Some(number) = o.format {
            self.commands.push(json!({ "command": "set_number_format", "sheet": 0, "range": a1, "format": number }));
        }
    }
    fn header(&mut self, row: usize, titles: &[String], from: usize) {
        for (i, title) in titles.iter().enumerate() {
            self.put(&format!("{}{row}", col(from + i)), title, Look { bold: true, fill: Some(BAND), ..PLAIN });
        }
    }
    fn widths(&mut self, points: &[u32]) {
        for (i, w) in points.iter().enumerate() {
            self.commands.push(serde_json::json!({ "command": "set_column_width", "sheet": 0, "column": col(i).to_string(), "width": w }));
        }
    }
}

fn budget(x: Tx) -> Sheet {
    let mut b = Sheet::new(x.t("Budget", "Бюджет", "Bütçe"));
    b.widths(&[170, 90, 90, 90]);
    b.put("A1", &x.t("Monthly Budget", "Бюджет на месяц", "Aylık Bütçe"), Look { bold: true, size: Some(16), color: Some(GREEN), ..PLAIN });
    let heads = |first: String| vec![first, x.t("Plan", "План", "Plan"), x.t("Actual", "Факт", "Gerçek"), x.t("Difference", "Разница", "Fark")];
    b.header(3, &heads(x.t("Income", "Доходы", "Gelir")), 0);
    for (i, (name, plan, actual)) in [(x.t("Salary", "Зарплата", "Maaş"), "3000", "3000"), (x.t("Other", "Прочее", "Diğer"), "200", "150")].iter().enumerate() {
        let r = 4 + i;
        b.put(&format!("A{r}"), name, PLAIN);
        b.put(&format!("B{r}"), plan, MONEY_LOOK);
        b.put(&format!("C{r}"), actual, MONEY_LOOK);
        b.put(&format!("D{r}"), &format!("=C{r}-B{r}"), MONEY_LOOK);
    }
    b.put("A6", &x.t("Total income", "Итого доходы", "Toplam gelir"), BOLD);
    for c in ['B', 'C', 'D'] {
        b.put(&format!("{c}6"), &format!("=SUM({c}4:{c}5)"), MONEY_BOLD);
    }
    b.header(8, &heads(x.t("Expenses", "Расходы", "Giderler")), 0);
    let costs = [
        (x.t("Housing", "Жильё", "Konut"), "1000", "1000"),
        (x.t("Food", "Еда", "Gıda"), "600", "640"),
        (x.t("Transport", "Транспорт", "Ulaşım"), "200", "180"),
        (x.t("Leisure", "Отдых", "Eğlence"), "300", "260"),
        (x.t("Savings", "Накопления", "Birikim"), "500", "500"),
    ];
    for (i, (name, plan, actual)) in costs.iter().enumerate() {
        let r = 9 + i;
        b.put(&format!("A{r}"), name, PLAIN);
        b.put(&format!("B{r}"), plan, MONEY_LOOK);
        b.put(&format!("C{r}"), actual, MONEY_LOOK);
        b.put(&format!("D{r}"), &format!("=B{r}-C{r}"), MONEY_LOOK);
    }
    b.put("A14", &x.t("Total expenses", "Итого расходы", "Toplam gider"), BOLD);
    for c in ['B', 'C', 'D'] {
        b.put(&format!("{c}14"), &format!("=SUM({c}9:{c}13)"), MONEY_BOLD);
    }
    b.put("A16", &x.t("Balance", "Остаток", "Bakiye"), Look { bold: true, size: Some(13), ..PLAIN });
    b.put("C16", "=C6-C14", Look { bold: true, size: Some(13), color: Some(GREEN), format: Some(MONEY), ..PLAIN });
    b
}

fn invoice(x: Tx) -> Sheet {
    let mut b = Sheet::new(x.t("Invoice", "Счёт", "Fatura"));
    b.widths(&[30, 220, 60, 90, 100]);
    b.put("A1", &x.t("Invoice No. 1", "Счёт № 1", "Fatura No. 1"), Look { bold: true, size: Some(16), ..PLAIN });
    b.put("D1", &x.t("Date", "Дата", "Tarih"), Look { color: Some(GREY), align: Some("right"), ..PLAIN });
    b.put("E1", "=TODAY()", Look { format: Some("dd.mm.yyyy"), ..PLAIN });
    b.put("A3", &x.t("Seller:", "Продавец:", "Satıcı:"), BOLD);
    b.put("B3", &x.t("Your company, address, tax number", "Ваша компания, адрес, ИНН", "Şirketiniz, adres, vergi no."), PLAIN);
    b.put("A4", &x.t("Buyer:", "Покупатель:", "Alıcı:"), BOLD);
    b.put("B4", &x.t("Client, address", "Клиент, адрес", "Müşteri, adres"), PLAIN);
    b.header(
        6,
        &["#".into(), x.t("Item", "Наименование", "Ürün"), x.t("Qty", "Кол-во", "Adet"), x.t("Price", "Цена", "Fiyat"), x.t("Amount", "Сумма", "Tutar")],
        0,
    );
    let items = [
        (x.t("Consulting", "Консультация", "Danışmanlık"), "2", "150"),
        (x.t("Design", "Дизайн", "Tasarım"), "1", "400"),
        (x.t("Support, month", "Поддержка, месяц", "Destek, ay"), "3", "90"),
    ];
    for (i, (name, qty, price)) in items.iter().enumerate() {
        let r = 7 + i;
        b.put(&format!("A{r}"), &(i + 1).to_string(), PLAIN);
        b.put(&format!("B{r}"), name, PLAIN);
        b.put(&format!("C{r}"), qty, PLAIN);
        b.put(&format!("D{r}"), price, MONEY_LOOK);
        b.put(&format!("E{r}"), &format!("=C{r}*D{r}"), MONEY_LOOK);
    }
    b.put("D11", &x.t("Total", "Итого", "Toplam"), Look { bold: true, align: Some("right"), ..PLAIN });
    b.put("E11", "=SUM(E7:E10)", Look { bold: true, fill: Some(BAND), format: Some(MONEY), ..PLAIN });
    b
}

fn expenses(x: Tx) -> Sheet {
    let mut b = Sheet::new(x.t("Expenses", "Расходы", "Giderler"));
    b.widths(&[80, 170, 110, 90]);
    b.put("A1", &x.t("Expense Tracker", "Учёт расходов", "Gider Takibi"), Look { bold: true, size: Some(16), color: Some(GREEN), ..PLAIN });
    b.header(3, &[x.t("Date", "Дата", "Tarih"), x.t("What", "На что", "Ne için"), x.t("Category", "Категория", "Kategori"), x.t("Amount", "Сумма", "Tutar")], 0);
    let (food, transport, home) = (x.t("Food", "Еда", "Gıda"), x.t("Transport", "Транспорт", "Ulaşım"), x.t("Home", "Дом", "Ev"));
    let groceries = x.t("Groceries", "Продукты", "Market");
    let rows = [
        ("2026-12-01", groceries.clone(), food.clone(), "54.20"),
        ("2026-12-02", x.t("Metro card", "Проездной", "Metro kartı"), transport.clone(), "30"),
        ("2026-12-04", x.t("Light bulbs", "Лампочки", "Ampuller"), home.clone(), "12.50"),
        ("2026-12-06", groceries, food.clone(), "61.80"),
    ];
    for (i, (date, what, category, amount)) in rows.iter().enumerate() {
        let r = 4 + i;
        b.put(&format!("A{r}"), date, Look { format: Some("dd.mm.yyyy"), ..PLAIN });
        b.put(&format!("B{r}"), what, PLAIN);
        b.put(&format!("C{r}"), category, PLAIN);
        b.put(&format!("D{r}"), amount, MONEY_LOOK);
    }
    b.put("C10", &x.t("Total", "Итого", "Toplam"), BOLD);
    b.put("D10", "=SUM(D4:D9)", MONEY_BOLD);
    b.header(12, &[x.t("Category", "Категория", "Kategori"), x.t("Amount", "Сумма", "Tutar")], 2);
    for (i, category) in [food, transport, home].iter().enumerate() {
        let r = 13 + i;
        b.put(&format!("C{r}"), category, PLAIN);
        b.put(&format!("D{r}"), &format!("=SUMIF(C4:C9,C{r},D4:D9)"), MONEY_LOOK);
    }
    b
}

fn vacations(x: Tx) -> Sheet {
    let mut b = Sheet::new(x.t("Vacations", "Отпуска", "İzinler"));
    let mut widths = vec![150, 60];
    widths.extend([34; 12]);
    b.widths(&widths);
    b.put("A1", &x.t("Vacation Schedule", "График отпусков", "İzin Planı"), Look { bold: true, size: Some(16), ..PLAIN });
    let mut heads = vec![x.t("Employee", "Сотрудник", "Çalışan"), x.t("Days", "Дней", "Gün")];
    heads.extend(months(x.0).iter().map(|m| m.to_string()));
    b.header(3, &heads, 0);
    let people: [(String, &[usize]); 4] = [
        (x.t("Employee 1", "Сотрудник 1", "Çalışan 1"), &[6, 7]),
        (x.t("Employee 2", "Сотрудник 2", "Çalışan 2"), &[7]),
        (x.t("Employee 3", "Сотрудник 3", "Çalışan 3"), &[1, 8]),
        (x.t("Employee 4", "Сотрудник 4", "Çalışan 4"), &[11]),
    ];
    for (i, (name, months)) in people.iter().enumerate() {
        let r = 4 + i;
        b.put(&format!("A{r}"), name, PLAIN);
        for m in *months {
            b.put(&format!("{}{r}", col(2 + m)), "14", Look { fill: Some("#BFDEFF"), align: Some("center"), ..PLAIN });
        }
        b.put(&format!("B{r}"), &format!("=SUM(C{r}:N{r})"), BOLD);
    }
    b
}

fn timesheet(x: Tx) -> Sheet {
    let mut b = Sheet::new(x.t("Timesheet", "Табель", "Puantaj"));
    let mut widths = vec![150];
    widths.extend([40; 7]);
    widths.push(60);
    b.widths(&widths);
    b.put("A1", &x.t("Timesheet", "Табель учёта времени", "Puantaj Çizelgesi"), Look { bold: true, size: Some(16), ..PLAIN });
    let mut heads = vec![x.t("Employee", "Сотрудник", "Çalışan")];
    heads.extend(weekdays(x.0).iter().map(|d| d.to_string()));
    heads.push(x.t("Total", "Итого", "Toplam"));
    b.header(3, &heads, 0);
    let centred = Look { align: Some("center"), ..PLAIN };
    for i in 0..5 {
        let r = 4 + i;
        let n = i + 1;
        b.put(&format!("A{r}"), &x.t(&format!("Employee {n}"), &format!("Сотрудник {n}"), &format!("Çalışan {n}")), PLAIN);
        for d in 0..5 {
            b.put(&format!("{}{r}", col(1 + d)), "8", centred);
        }
        b.put(&format!("I{r}"), &format!("=SUM(B{r}:H{r})"), Look { bold: true, align: Some("center"), ..PLAIN });
    }
    b.put("A9", &x.t("Total", "Итого", "Toplam"), BOLD);
    for c in ['B', 'C', 'D', 'E', 'F', 'G', 'H', 'I'] {
        b.put(&format!("{c}9"), &format!("=SUM({c}4:{c}8)"), Look { bold: true, fill: Some(BAND), align: Some("center"), ..PLAIN });
    }
    b
}

fn todo(x: Tx) -> Sheet {
    let mut b = Sheet::new(x.t("To-Do", "Задачи", "Yapılacaklar"));
    b.widths(&[50, 260, 90, 90]);
    b.put("A1", &x.t("To-Do List", "Список задач", "Yapılacaklar Listesi"), Look { bold: true, size: Some(16), color: Some(GREEN), ..PLAIN });
    b.header(3, &[x.t("Done", "Готово", "Bitti"), x.t("Task", "Задача", "Görev"), x.t("Due", "Срок", "Tarih"), x.t("Who", "Кто", "Kim")], 0);
    let tasks = [
        x.t("Pay the bills", "Оплатить счета", "Faturaları öde"),
        x.t("Book the dentist", "Записаться к стоматологу", "Diş hekimine randevu al"),
        x.t("Buy a present", "Купить подарок", "Hediye al"),
        x.t("Call the bank", "Позвонить в банк", "Bankayı ara"),
    ];
    for (i, task) in tasks.iter().enumerate() {
        let r = 4 + i;
        if i == 0 {
            b.put(&format!("A{r}"), "1", Look { color: Some(GREEN), align: Some("center"), ..PLAIN });
        }
        b.put(&format!("B{r}"), task, PLAIN);
        b.put(&format!("C{r}"), &format!("=TODAY()+{}", i * 3 + 1), Look { format: Some("dd.mm.yyyy"), ..PLAIN });
    }
    b.put("B10", &x.t("Done", "Сделано", "Tamamlanan"), BOLD);
    b.put("C10", "=SUM(A4:A9)&\" / \"&COUNTA(B4:B9)", BOLD);
    b
}

/// The workbook template `id` as one edit42 request (a JSON array of commands on a new one-sheet workbook), with
/// body text in `language` (see `body_language`).
pub fn sheet_commands(id: &str, language: &str) -> Option<String> {
    let x = Tx(body_language(language));
    let sheet = match id {
        "budget" => budget(x),
        "invoice" => invoice(x),
        "expenses" => expenses(x),
        "vacations" => vacations(x),
        "timesheet" => timesheet(x),
        "todo" => todo(x),
        _ => return None,
    };
    serde_json::to_string(&sheet.commands).ok()
}

/// Today in the local time zone.
pub fn today() -> chrono::NaiveDate {
    chrono::Local::now().date_naive()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_builds_in_each_body_language() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        for language in ["en", "ru", "tr", "de"] {
            for t in DOCUMENTS {
                let html = document_html(t.id, language, date).unwrap();
                assert!(html.starts_with("<!doctype html>") && html.contains("</body>"), "{}", t.id);
            }
            for t in SHEETS {
                let commands: Vec<serde_json::Value> = serde_json::from_str(&sheet_commands(t.id, language).unwrap()).unwrap();
                assert_eq!(commands[0]["command"], "rename_sheet", "{}", t.id);
            }
        }
        assert!(document_html("letter", "ru", date).unwrap().contains("8 декабря 2026 г."));
        assert!(document_html("letter", "tr", date).unwrap().contains("Saygılarımla"));
        assert!(document_html("letter", "de", date).unwrap().contains("Sincerely,"), "other languages get the English body");
        assert!(document_html("nope", "en", date).is_none());
        for t in DOCUMENTS {
            assert!(DOCUMENT_CATEGORIES.contains(&t.category));
        }
        for t in SHEETS {
            assert!(SHEET_CATEGORIES.contains(&t.category));
        }
    }

    #[test]
    fn the_category_choice_filters_the_cards() {
        set_category(CATEGORY_FILTER, 0);
        assert_eq!(cards(&DOCUMENTS, &DOCUMENT_CATEGORIES).len(), 6);
        let filter = category_filter(&DOCUMENT_CATEGORIES);
        assert_eq!(filter.options.len(), 5);
        set_category(CATEGORY_FILTER, 1);
        let letters: Vec<_> = cards(&DOCUMENTS, &DOCUMENT_CATEGORIES).into_iter().map(|c| c.id).collect();
        assert_eq!(letters, ["letter", "memo"]);
        set_category("other", 3);
        assert_eq!(cards(&DOCUMENTS, &DOCUMENT_CATEGORIES).len(), 2);
        set_category(CATEGORY_FILTER, 0);
    }
}
