import Foundation

/// From Template… (approved 2026-12-08, canvas pages 4a and 12): the built-in templates of DOC42, XLS42 and PPT42,
/// the same set as the Mac apps. Each is built by the engine as a real file of the app's own format and opens as a
/// new file in the app's folder. Body text has English and Russian versions; other languages get the English text
/// (names and categories are translated in all twenty).
struct FileTemplate: Identifiable, Hashable {
    let id: String
    let section: AppSection
    let nameKey: String
    let categoryKey: String

    var name: String { tr(nameKey) }
    var category: String { tr(categoryKey) }
    var ext: String {
        switch section {
        case .spreadsheets: return "xlsx"
        case .presentations: return "pptx"
        default: return "docx"
        }
    }

    static func all(_ section: AppSection) -> [FileTemplate] {
        switch section {
        case .documents:
            return [
                .init(id: "letter", section: section, nameKey: "tmpl_letter", categoryKey: "tmpl_cat_letters"),
                .init(id: "contract", section: section, nameKey: "tmpl_contract", categoryKey: "tmpl_cat_contracts"),
                .init(id: "resume", section: section, nameKey: "tmpl_resume", categoryKey: "tmpl_cat_personal"),
                .init(id: "report", section: section, nameKey: "tmpl_report", categoryKey: "tmpl_cat_reports"),
                .init(id: "memo", section: section, nameKey: "tmpl_memo", categoryKey: "tmpl_cat_letters"),
                .init(id: "minutes", section: section, nameKey: "tmpl_minutes", categoryKey: "tmpl_cat_reports"),
            ]
        case .spreadsheets:
            return [
                .init(id: "budget", section: section, nameKey: "tmpl_budget", categoryKey: "tmpl_cat_finance"),
                .init(id: "invoice", section: section, nameKey: "tmpl_invoice", categoryKey: "tmpl_cat_finance"),
                .init(id: "expenses", section: section, nameKey: "tmpl_expenses", categoryKey: "tmpl_cat_finance"),
                .init(id: "timesheet", section: section, nameKey: "tmpl_timesheet", categoryKey: "tmpl_cat_work"),
                .init(id: "todo", section: section, nameKey: "tmpl_todo", categoryKey: "tmpl_cat_home"),
            ]
        case .presentations:
            return [
                .init(id: "deck-report", section: section, nameKey: "tmpl_report", categoryKey: "tmpl_cat_work"),
                .init(id: "deck-minutes", section: section, nameKey: "tmpl_minutes", categoryKey: "tmpl_cat_work"),
            ]
        default: return []
        }
    }

    private static var russian: Bool { siteLanguage() == "ru" }
    private static func t(_ en: String, _ ru: String) -> String { russian ? ru : en }

    // MARK: Building (call off the main thread)

    /// The template as a file of its app's format.
    func build() throws -> Data {
        switch section {
        case .spreadsheets: return try Self.workbook(cells: cells())
        case .presentations: return try Self.deck(slides: slides())
        default: return try documentConvert(bytes: Data(markdown().utf8), from: "md", to: "docx", dropPackageParts: true)
        }
    }

    func markdown() -> String {
        let t = Self.t
        switch id {
        case "letter":
            return t("""
            **Your Name**
            Street, City · phone · email

            City, date

            **Recipient**
            Company
            Address

            Dear Recipient,

            Write the body of your letter here.

            Kind regards,

            Your Name
            """, """
            **Ваше имя**
            Улица, город · телефон · почта

            Город, дата

            **Получатель**
            Организация
            Адрес

            Уважаемый получатель!

            Здесь — текст письма.

            С уважением,

            Ваше имя
            """)
        case "contract":
            return t("""
            # Contract No. ___

            City · date

            **Party A**, represented by ______, and **Party B**, represented by ______, agree as follows.

            ## 1. Subject
            Describe the work or goods.

            ## 2. Price and payment
            The price is ______. Payment within ___ days.

            ## 3. Term
            From ______ to ______.

            ## 4. Signatures

            Party A ______________ Party B ______________
            """, """
            # Договор № ___

            Город · дата

            **Сторона А** в лице ______ и **Сторона Б** в лице ______ договорились о следующем.

            ## 1. Предмет договора
            Опишите работы или товар.

            ## 2. Цена и оплата
            Цена — ______. Оплата в течение ___ дней.

            ## 3. Срок
            С ______ по ______.

            ## 4. Подписи

            Сторона А ______________ Сторона Б ______________
            """)
        case "resume":
            return t("""
            # Your Name
            City · phone · email

            ## Experience
            **Position**, Company — 2022–now
            - Achievement with a number

            ## Education
            **Degree**, University — 2018

            ## Skills
            - Skill
            """, """
            # Ваше имя
            Город · телефон · почта

            ## Опыт
            **Должность**, компания — 2022 – н. в.
            - Достижение с цифрой

            ## Образование
            **Специальность**, университет — 2018

            ## Навыки
            - Навык
            """)
        case "report":
            return t("""
            # Report Title
            Author · date

            ## Summary
            The main result in two sentences.

            ## Details
            What was done and what it showed.

            ## Next steps
            1. First step
            2. Second step
            """, """
            # Название отчёта
            Автор · дата

            ## Кратко
            Главный результат в двух предложениях.

            ## Подробности
            Что сделано и что это показало.

            ## Дальнейшие шаги
            1. Первый шаг
            2. Второй шаг
            """)
        case "memo":
            return t("""
            # Memo

            **To:** ______
            **From:** ______
            **Date:** ______
            **Subject:** ______

            Write the memo here.
            """, """
            # Служебная записка

            **Кому:** ______
            **От кого:** ______
            **Дата:** ______
            **Тема:** ______

            Текст записки.
            """)
        default: // minutes
            return t("""
            # Meeting Minutes
            Date · place

            **Attendees:** ______

            ## Agenda
            1. Item

            ## Decisions
            - Decision — owner — due date

            ## Next meeting
            Date and time
            """, """
            # Протокол встречи
            Дата · место

            **Участники:** ______

            ## Повестка
            1. Вопрос

            ## Решения
            - Решение — ответственный — срок

            ## Следующая встреча
            Дата и время
            """)
        }
    }

    /// Cells of a spreadsheet template, row by row from A1 (formulas start with =).
    func cells() -> [[String]] {
        let t = Self.t
        switch id {
        case "budget":
            return [[t("Monthly Budget", "Бюджет на месяц")],
                    [t("Item", "Статья"), t("Planned", "План"), t("Actual", "Факт"), t("Difference", "Разница")],
                    [t("Salary", "Зарплата"), "3000", "3000", "=C3-B3"],
                    [t("Rent", "Аренда"), "-1000", "-1000", "=C4-B4"],
                    [t("Food", "Продукты"), "-500", "-560", "=C5-B5"],
                    [t("Transport", "Транспорт"), "-150", "-120", "=C6-B6"],
                    [t("Balance", "Остаток"), "=SUM(B3:B6)", "=SUM(C3:C6)", "=C7-B7"]]
        case "invoice":
            return [[t("Invoice No. 1", "Счёт № 1")],
                    [t("Item", "Позиция"), t("Quantity", "Количество"), t("Price", "Цена"), t("Amount", "Сумма")],
                    [t("Service", "Услуга"), "1", "100", "=B3*C3"],
                    [t("Goods", "Товар"), "2", "25", "=B4*C4"],
                    ["", "", t("Total", "Итого"), "=SUM(D3:D4)"]]
        case "expenses":
            return [[t("Expense Tracker", "Учёт расходов")],
                    [t("Date", "Дата"), t("Category", "Категория"), t("Amount", "Сумма")],
                    ["2026-12-01", t("Food", "Продукты"), "45"],
                    ["2026-12-02", t("Transport", "Транспорт"), "12"],
                    ["", t("Total", "Итого"), "=SUM(C3:C4)"]]
        case "timesheet":
            return [[t("Timesheet", "Табель")],
                    [t("Day", "День"), t("Start", "Начало"), t("End", "Конец"), t("Hours", "Часы")],
                    [t("Monday", "Понедельник"), "9", "18", "=C3-B3"],
                    [t("Tuesday", "Вторник"), "9", "18", "=C4-B4"],
                    [t("Wednesday", "Среда"), "9", "17", "=C5-B5"],
                    ["", "", t("Total", "Итого"), "=SUM(D3:D5)"]]
        default: // todo
            return [[t("To-Do List", "Список дел")],
                    [t("Task", "Задача"), t("Due", "Срок"), t("Done", "Готово")],
                    [t("First task", "Первая задача"), "2026-12-10", ""],
                    [t("Second task", "Вторая задача"), "2026-12-15", ""]]
        }
    }

    /// Title, body and notes of each slide of a presentation template.
    func slides() -> [(String, String, String)] {
        let t = Self.t
        if id == "deck-minutes" {
            return [(t("Team Meeting", "Встреча команды"), t("Date · place", "Дата · место"), ""),
                    (t("Agenda", "Повестка"), t("Results of the week\nPlans\nQuestions", "Итоги недели\nПланы\nВопросы"), ""),
                    (t("Decisions", "Решения"), t("Decision — owner — due date", "Решение — ответственный — срок"), ""),
                    (t("Next steps", "Дальнейшие шаги"), t("First step\nSecond step", "Первый шаг\nВторой шаг"), "")]
        }
        return [(t("Report Title", "Название отчёта"), t("Author · date", "Автор · дата"), ""),
                (t("Summary", "Кратко"), t("The main result\nWhat it means", "Главный результат\nЧто он значит"), ""),
                (t("Details", "Подробности"), t("What was done\nWhat it showed", "Что сделано\nЧто это показало"), ""),
                (t("Next steps", "Дальнейшие шаги"), t("First step\nSecond step", "Первый шаг\nВторой шаг"), "")]
    }

    static func workbook(cells: [[String]]) throws -> Data {
        var bytes = try officeBlank(kind: .spreadsheet)
        for (r, row) in cells.enumerated() {
            for (c, value) in row.enumerated() where !value.isEmpty {
                let field = OfficeField(count: 0, title: "", text: value, notes: "")
                bytes = try officeWrite(bytes: bytes, ext: "xlsx", index: 0, address: Sheets.columnName(c) + String(r + 1), field: field)
            }
        }
        return bytes
    }

    static func deck(slides: [(String, String, String)]) throws -> Data {
        var bytes = try officeBlank(kind: .presentation)
        for (i, slide) in slides.enumerated() {
            let field = OfficeField(count: UInt32(max(1, i)), title: slide.0, text: slide.1, notes: slide.2)
            bytes = try officeWrite(bytes: bytes, ext: "pptx", index: UInt32(i), address: "", field: field)
        }
        return bytes
    }
}

extension AppModel {
    /// Creates a file from a template in the app's folder and opens it.
    func create(template: FileTemplate, in folder: URL? = nil) async {
        busy += 1
        defer { busy -= 1 }
        do {
            let bytes = try await Engine.run { try template.build() }
            await create(bytes: bytes, stem: template.name, ext: template.ext, in: folder)
        } catch {
            notify(error.engineMessage, error: true)
        }
    }
}
