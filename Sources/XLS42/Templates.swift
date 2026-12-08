import AppKit
import Shared

/// File › New from Template… (approved 2026-12-08, canvas page 4a): built-in spreadsheet templates with working
/// formulas. Each opens as a new untitled workbook; its preview is the first page of the same PDF export the File menu
/// uses. Cell text has English, Russian and Turkish versions; other interface languages get English text (names and
/// categories of the templates are translated in all languages).
enum SheetTemplates {
    static var categories: [String] { [L("Finance"), L("Work"), L("Home")] }

    struct Template {
        let name: String
        let about: String
        let category: String
        let build: () -> Workbook
    }

    static var all: [Template] {
        [
            Template(name: L("Monthly Budget"), about: L("Income, expenses, balance"), category: L("Finance"), build: budget),
            Template(name: L("Invoice"), about: L("Items and total"), category: L("Finance"), build: invoice),
            Template(name: L("Expense Tracker"), about: L("By category"), category: L("Finance"), build: expenses),
            Template(name: L("Vacation Schedule"), about: L("Employees by month"), category: L("Work"), build: vacations),
            Template(name: L("Timesheet"), about: L("Hours by day"), category: L("Work"), build: timesheet),
            Template(name: L("To-Do List"), about: L("Due dates and checkmarks"), category: L("Home"), build: todo),
        ]
    }

    static func cards() -> [WelcomeCard] {
        all.map { t in
            WelcomeCard(title: t.name, subtitle: t.about, category: t.category, load: { done in
                DispatchQueue.main.async { done(preview(t.build())) }
            }) { open(t.build()) }
        }
    }

    static func open(_ workbook: Workbook) {
        let controller = NSDocumentController.shared
        guard let type = controller.defaultType,
              let doc = try? controller.makeUntitledDocument(ofType: type) as? SheetDocument else { return }
        doc.workbook = workbook
        controller.addDocument(doc)
        doc.makeWindowControllers()
        doc.showWindows()
    }

    /// The first printed page (PDF export with gridlines), drawn as an image.
    static func preview(_ workbook: Workbook) -> NSImage? {
        let options = SheetExport.Options()
        options.pageNumbers = false
        let data = SheetExport.pdf(workbook, activeSheet: 0, selection: nil, options: options, base: NSPrintInfo.shared)
        return NSImage(data: data)
    }

    // MARK: Building blocks

    private static func t(_ en: String, _ ru: String, _ tr: String) -> String {
        switch Language.current {
        case .ru: return ru
        case .tr: return tr
        default: return en
        }
    }

    private static let green = NSColor(srgbRed: 0.18, green: 0.62, blue: 0.36, alpha: 1)
    private static let band = NSColor(srgbRed: 0.91, green: 0.96, blue: 0.92, alpha: 1)
    private static let money = "#,##0.00"

    private struct Builder {
        var sheet: Sheet

        init(_ name: String) { sheet = Sheet(name: name) }

        mutating func put(_ a1: String, _ input: String, bold: Bool = false, size: CGFloat? = nil, fill: NSColor? = nil,
                          color: NSColor? = nil, format: String? = nil, align: String? = nil) {
            guard let ref = CellRef(a1) else { return }
            var cell = sheet[ref]
            cell.input = input
            cell.value = input.hasPrefix("=") ? .empty : XLSX.constant(input, date1904: false)
            cell.style.bold = bold
            if let size { cell.style.fontSize = size }
            if let fill { cell.style.fill = fill }
            if let color { cell.style.textColor = color }
            if let format { cell.style.numberFormat = format }
            if let align { cell.style.hAlign = align }
            sheet[ref] = cell
        }

        /// A header row: bold on the light band.
        mutating func header(_ row: Int, _ titles: [String], from col: Int = 0) {
            for (i, title) in titles.enumerated() {
                put(CellRef(row: row - 1, col: col + i).a1, title, bold: true, fill: SheetTemplates.band)
            }
        }

        mutating func widths(_ points: [CGFloat]) {
            for (i, w) in points.enumerated() { sheet.columnWidths[i] = w }
        }

        func workbook() -> Workbook {
            var wb = Workbook()
            wb.sheets = [sheet]
            return Calculator.recalculate(wb)
        }
    }

    // MARK: Templates

    static func budget() -> Workbook {
        var b = Builder(t("Budget", "Бюджет", "Bütçe"))
        b.widths([170, 90, 90, 90])
        b.put("A1", t("Monthly Budget", "Бюджет на месяц", "Aylık Bütçe"), bold: true, size: 16, color: green)
        b.header(3, [t("Income", "Доходы", "Gelir"), t("Plan", "План", "Plan"), t("Actual", "Факт", "Gerçek"), t("Difference", "Разница", "Fark")])
        let income = [(t("Salary", "Зарплата", "Maaş"), "3000", "3000"), (t("Other", "Прочее", "Diğer"), "200", "150")]
        for (i, row) in income.enumerated() {
            let r = 4 + i
            b.put("A\(r)", row.0); b.put("B\(r)", row.1, format: money); b.put("C\(r)", row.2, format: money)
            b.put("D\(r)", "=C\(r)-B\(r)", format: money)
        }
        b.put("A6", t("Total income", "Итого доходы", "Toplam gelir"), bold: true)
        for c in ["B", "C", "D"] { b.put("\(c)6", "=SUM(\(c)4:\(c)5)", bold: true, format: money) }
        b.header(8, [t("Expenses", "Расходы", "Giderler"), t("Plan", "План", "Plan"), t("Actual", "Факт", "Gerçek"), t("Difference", "Разница", "Fark")])
        let costs = [(t("Housing", "Жильё", "Konut"), "1000", "1000"), (t("Food", "Еда", "Gıda"), "600", "640"),
                     (t("Transport", "Транспорт", "Ulaşım"), "200", "180"), (t("Leisure", "Отдых", "Eğlence"), "300", "260"),
                     (t("Savings", "Накопления", "Birikim"), "500", "500")]
        for (i, row) in costs.enumerated() {
            let r = 9 + i
            b.put("A\(r)", row.0); b.put("B\(r)", row.1, format: money); b.put("C\(r)", row.2, format: money)
            b.put("D\(r)", "=B\(r)-C\(r)", format: money)
        }
        b.put("A14", t("Total expenses", "Итого расходы", "Toplam gider"), bold: true)
        for c in ["B", "C", "D"] { b.put("\(c)14", "=SUM(\(c)9:\(c)13)", bold: true, format: money) }
        b.put("A16", t("Balance", "Остаток", "Bakiye"), bold: true, size: 13)
        b.put("C16", "=C6-C14", bold: true, size: 13, color: green, format: money)
        return b.workbook()
    }

    static func invoice() -> Workbook {
        var b = Builder(t("Invoice", "Счёт", "Fatura"))
        b.widths([30, 220, 60, 90, 100])
        b.put("A1", t("Invoice No. 1", "Счёт № 1", "Fatura No. 1"), bold: true, size: 16)
        b.put("D1", t("Date", "Дата", "Tarih"), color: .darkGray, align: "right")
        b.put("E1", "=TODAY()", format: "dd.mm.yyyy")
        b.put("A3", t("Seller:", "Продавец:", "Satıcı:"), bold: true); b.put("B3", t("Your company, address, tax number", "Ваша компания, адрес, ИНН", "Şirketiniz, adres, vergi no."))
        b.put("A4", t("Buyer:", "Покупатель:", "Alıcı:"), bold: true); b.put("B4", t("Client, address", "Клиент, адрес", "Müşteri, adres"))
        b.header(6, ["#", t("Item", "Наименование", "Ürün"), t("Qty", "Кол-во", "Adet"), t("Price", "Цена", "Fiyat"), t("Amount", "Сумма", "Tutar")])
        let items = [(t("Consulting", "Консультация", "Danışmanlık"), "2", "150"), (t("Design", "Дизайн", "Tasarım"), "1", "400"),
                     (t("Support, month", "Поддержка, месяц", "Destek, ay"), "3", "90")]
        for (i, item) in items.enumerated() {
            let r = 7 + i
            b.put("A\(r)", "\(i + 1)"); b.put("B\(r)", item.0); b.put("C\(r)", item.1); b.put("D\(r)", item.2, format: money)
            b.put("E\(r)", "=C\(r)*D\(r)", format: money)
        }
        b.put("D11", t("Total", "Итого", "Toplam"), bold: true, align: "right")
        b.put("E11", "=SUM(E7:E10)", bold: true, fill: band, format: money)
        return b.workbook()
    }

    static func expenses() -> Workbook {
        var b = Builder(t("Expenses", "Расходы", "Giderler"))
        b.widths([80, 170, 110, 90])
        b.put("A1", t("Expense Tracker", "Учёт расходов", "Gider Takibi"), bold: true, size: 16, color: green)
        b.header(3, [t("Date", "Дата", "Tarih"), t("What", "На что", "Ne için"), t("Category", "Категория", "Kategori"), t("Amount", "Сумма", "Tutar")])
        let food = t("Food", "Еда", "Gıda"), transport = t("Transport", "Транспорт", "Ulaşım"), home = t("Home", "Дом", "Ev")
        let rows = [("01.12.2026", t("Groceries", "Продукты", "Market"), food, "54.20"), ("02.12.2026", t("Metro card", "Проездной", "Metro kartı"), transport, "30"),
                    ("04.12.2026", t("Light bulbs", "Лампочки", "Ampuller"), home, "12.50"), ("06.12.2026", t("Groceries", "Продукты", "Market"), food, "61.80")]
        for (i, row) in rows.enumerated() {
            let r = 4 + i
            b.put("A\(r)", row.0, format: "dd.mm.yyyy"); b.put("B\(r)", row.1); b.put("C\(r)", row.2); b.put("D\(r)", row.3, format: money)
        }
        b.put("C10", t("Total", "Итого", "Toplam"), bold: true)
        b.put("D10", "=SUM(D4:D9)", bold: true, format: money)
        b.header(12, [t("Category", "Категория", "Kategori"), t("Amount", "Сумма", "Tutar")], from: 2)
        for (i, cat) in [food, transport, home].enumerated() {
            let r = 13 + i
            b.put("C\(r)", cat)
            b.put("D\(r)", "=SUMIF(C4:C9,C\(r),D4:D9)", format: money)
        }
        return b.workbook()
    }

    static func vacations() -> Workbook {
        var b = Builder(t("Vacations", "Отпуска", "İzinler"))
        let months = Calendar.current.shortStandaloneMonthSymbols
        let f = DateFormatter()
        f.locale = Locale(identifier: Language.current.rawValue)
        let names = f.shortStandaloneMonthSymbols ?? months
        b.widths([150, 60] + Array(repeating: 34, count: 12))
        b.put("A1", t("Vacation Schedule", "График отпусков", "İzin Planı"), bold: true, size: 16)
        b.header(3, [t("Employee", "Сотрудник", "Çalışan"), t("Days", "Дней", "Gün")] + names)
        let people = [(t("Employee 1", "Сотрудник 1", "Çalışan 1"), [6, 7]), (t("Employee 2", "Сотрудник 2", "Çalışan 2"), [7]),
                      (t("Employee 3", "Сотрудник 3", "Çalışan 3"), [1, 8]), (t("Employee 4", "Сотрудник 4", "Çalışan 4"), [11])]
        for (i, person) in people.enumerated() {
            let r = 4 + i
            b.put("A\(r)", person.0)
            for m in person.1 { b.put(CellRef(row: r - 1, col: 2 + m).a1, "14", fill: NSColor(srgbRed: 0.75, green: 0.87, blue: 1, alpha: 1), align: "center") }
            b.put("B\(r)", "=SUM(C\(r):N\(r))", bold: true)
        }
        return b.workbook()
    }

    static func timesheet() -> Workbook {
        var b = Builder(t("Timesheet", "Табель", "Puantaj"))
        b.widths([150] + Array(repeating: 40, count: 7) + [60])
        b.put("A1", t("Timesheet", "Табель учёта времени", "Puantaj Çizelgesi"), bold: true, size: 16)
        let f = DateFormatter()
        f.locale = Locale(identifier: Language.current.rawValue)
        var days = f.shortStandaloneWeekdaySymbols ?? ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
        days.append(days.removeFirst())   // Monday first
        b.header(3, [t("Employee", "Сотрудник", "Çalışan")] + days + [t("Total", "Итого", "Toplam")])
        for i in 0..<5 {
            let r = 4 + i
            b.put("A\(r)", t("Employee \(i + 1)", "Сотрудник \(i + 1)", "Çalışan \(i + 1)"))
            for d in 0..<5 { b.put(CellRef(row: r - 1, col: 1 + d).a1, "8", align: "center") }
            b.put("I\(r)", "=SUM(B\(r):H\(r))", bold: true, align: "center")
        }
        b.put("A9", t("Total", "Итого", "Toplam"), bold: true)
        for c in ["B", "C", "D", "E", "F", "G", "H", "I"] { b.put("\(c)9", "=SUM(\(c)4:\(c)8)", bold: true, fill: band, align: "center") }
        return b.workbook()
    }

    static func todo() -> Workbook {
        var b = Builder(t("To-Do", "Задачи", "Yapılacaklar"))
        b.widths([50, 260, 90, 90])
        b.put("A1", t("To-Do List", "Список задач", "Yapılacaklar Listesi"), bold: true, size: 16, color: green)
        b.header(3, [t("Done", "Готово", "Bitti"), t("Task", "Задача", "Görev"), t("Due", "Срок", "Tarih"), t("Who", "Кто", "Kim")])
        let tasks = [t("Pay the bills", "Оплатить счета", "Faturaları öde"), t("Book the dentist", "Записаться к стоматологу", "Diş hekimine randevu al"),
                     t("Buy a present", "Купить подарок", "Hediye al"), t("Call the bank", "Позвонить в банк", "Bankayı ara")]
        for (i, task) in tasks.enumerated() {
            let r = 4 + i
            b.put("A\(r)", i == 0 ? "1" : "", color: green, align: "center")
            b.put("B\(r)", task)
            b.put("C\(r)", "=TODAY()+\(i * 3 + 1)", format: "dd.mm.yyyy")
        }
        b.put("B10", t("Done", "Сделано", "Tamamlanan"), bold: true)
        b.put("C10", "=SUM(A4:A9)&\" / \"&COUNTA(B4:B9)", bold: true)
        return b.workbook()
    }

    /// `--selftest`: every template builds, has formulas, and none of them evaluates to an error; the budget's balance
    /// and the invoice total have their expected values.
    static func selfTest() -> Int {
        var failed = 0
        func check(_ name: String, _ ok: Bool) {
            print(ok ? "ok  " : "FAIL", name)
            if !ok { failed += 1 }
        }
        for template in all {
            let sheet = template.build().sheets[0]
            let formulas = sheet.cells.filter { $0.value.isFormula }
            let errors = formulas.filter { if case .error = $0.value.value { return true } else { return false } }
            check("template \(template.name): \(formulas.count) formulas, no errors \(errors.map { $0.key.a1 })", !formulas.isEmpty && errors.isEmpty)
        }
        let budget = budget().sheets[0], invoice = invoice().sheets[0]
        check("budget balance = 3150 - 2580", budget[CellRef("C16")!].value == .number(570))
        check("invoice total = 970", invoice[CellRef("E11")!].value == .number(970))
        return failed
    }
}
