package cc.off42.office

import cc.off42.mobile.FileKind
import cc.off42.mobile.OfficeField
import cc.off42.mobile.documentConvert
import cc.off42.mobile.officeBlank
import cc.off42.mobile.officeWrite
import cc.off42.mobile.spreadsheetConvert

/**
 * "From Template…" (approved 2026-12-08, page 4a): built-in templates for DOC42, XLS42 and PPT42, made by the engine
 * from text (Markdown → DOCX, CSV → XLSX, slides written into a blank deck). Body text exists in English, Russian
 * and Turkish, as on the Mac; names are translated in every language.
 */
data class Template(val id: String, val kind: FileKind, val name: Int, val about: Int, val extension: String)

val templates: List<Template> = listOf(
    Template("letter", FileKind.DOCUMENT, R.string.template_letter, R.string.template_letter_about, "docx"),
    Template("report", FileKind.DOCUMENT, R.string.template_report, R.string.template_report_about, "docx"),
    Template("minutes", FileKind.DOCUMENT, R.string.template_minutes, R.string.template_minutes_about, "docx"),
    Template("resume", FileKind.DOCUMENT, R.string.template_resume, R.string.template_resume_about, "docx"),
    Template("budget", FileKind.SPREADSHEET, R.string.template_budget, R.string.template_budget_about, "xlsx"),
    Template("invoice", FileKind.SPREADSHEET, R.string.template_invoice, R.string.template_invoice_about, "xlsx"),
    Template("update", FileKind.PRESENTATION, R.string.template_update, R.string.template_update_about, "pptx"),
)

fun templatesFor(kind: FileKind): List<Template> = templates.filter { it.kind == kind }

/** Body text in English, Russian or Turkish (English for other languages). */
private fun t(language: String, en: String, ru: String, tr: String) = when (language) {
    "ru" -> ru
    "tr" -> tr
    else -> en
}

/** The template's text: Markdown for documents, CSV for workbooks, (title, body) slides for decks. */
fun templateMarkdown(id: String, language: String): String = when (id) {
    "letter" -> t(language,
        "# Your Company\n\n123 Main Street, City · +1 555 0100 · hello@example.com\n\n**Date:**\n\nDear Ms. Smith,\n\nThank you for your letter. Write the purpose of your letter here, then the details in one or two short paragraphs.\n\nSincerely,\n\nYour Name",
        "# Ваша компания\n\nул. Ленина, 1, Москва · +7 495 000-00-00 · hello@example.com\n\n**Дата:**\n\nУважаемая Анна Сергеевна!\n\nБлагодарим за ваше письмо. Здесь напишите, зачем вы пишете, а затем подробности — в одном-двух коротких абзацах.\n\nС уважением,\n\nВаше имя",
        "# Şirketiniz\n\nAtatürk Cad. 1, İstanbul · +90 212 000 00 00 · merhaba@example.com\n\n**Tarih:**\n\nSayın Ayşe Hanım,\n\nMektubunuz için teşekkür ederiz. Mektubun amacını buraya, ayrıntıları bir iki kısa paragrafa yazın.\n\nSaygılarımla,\n\nAdınız")
    "report" -> t(language,
        "# Report Title\n\n*Prepared by · Date*\n\n## Summary\n\nThe main result in two or three sentences.\n\n## Results\n\n- First finding\n- Second finding\n- Third finding\n\n## Next Steps\n\n1. First step\n2. Second step",
        "# Название отчёта\n\n*Подготовил · Дата*\n\n## Кратко\n\nГлавный итог в двух-трёх предложениях.\n\n## Результаты\n\n- Первый вывод\n- Второй вывод\n- Третий вывод\n\n## Дальнейшие шаги\n\n1. Первый шаг\n2. Второй шаг",
        "# Rapor Başlığı\n\n*Hazırlayan · Tarih*\n\n## Özet\n\nAna sonuç iki üç cümlede.\n\n## Sonuçlar\n\n- Birinci bulgu\n- İkinci bulgu\n- Üçüncü bulgu\n\n## Sonraki Adımlar\n\n1. Birinci adım\n2. İkinci adım")
    "minutes" -> t(language,
        "# Meeting Minutes\n\n**Date:** · **Place:**\n\n**Attendees:**\n\n## Agenda\n\n1. First item\n2. Second item\n\n## Decisions\n\n- Decision\n\n## Action Items\n\n| Task | Owner | Due |\n| --- | --- | --- |\n| | | |",
        "# Протокол встречи\n\n**Дата:** · **Место:**\n\n**Участники:**\n\n## Повестка\n\n1. Первый вопрос\n2. Второй вопрос\n\n## Решения\n\n- Решение\n\n## Поручения\n\n| Задача | Ответственный | Срок |\n| --- | --- | --- |\n| | | |",
        "# Toplantı Tutanağı\n\n**Tarih:** · **Yer:**\n\n**Katılımcılar:**\n\n## Gündem\n\n1. Birinci madde\n2. İkinci madde\n\n## Kararlar\n\n- Karar\n\n## Görevler\n\n| Görev | Sorumlu | Tarih |\n| --- | --- | --- |\n| | | |")
    "resume" -> t(language,
        "# Your Name\n\nCity · +1 555 0100 · name@example.com\n\n## Experience\n\n**Position**, Company · 2022–now\n\n- What you achieved\n\n## Education\n\n**Degree**, University · 2018\n\n## Skills\n\n- Skill one\n- Skill two",
        "# Ваше имя\n\nГород · +7 900 000-00-00 · name@example.com\n\n## Опыт работы\n\n**Должность**, компания · 2022 — н. в.\n\n- Чего вы добились\n\n## Образование\n\n**Специальность**, университет · 2018\n\n## Навыки\n\n- Первый навык\n- Второй навык",
        "# Adınız\n\nŞehir · +90 500 000 00 00 · ad@example.com\n\n## Deneyim\n\n**Pozisyon**, Şirket · 2022–günümüz\n\n- Başarılarınız\n\n## Eğitim\n\n**Bölüm**, Üniversite · 2018\n\n## Yetenekler\n\n- Birinci yetenek\n- İkinci yetenek")
    else -> ""
}

fun templateCsv(id: String, language: String): String = when (id) {
    "budget" -> t(language,
        "Item,Plan,Actual\nRent,1200,1200\nUtilities,180,164\nFood,450,512\nTransport,120,96\nOther,200,148",
        "Статья,План,Факт\nАренда,40000,40000\nКоммунальные,6000,5480\nПродукты,25000,27310\nТранспорт,5000,4120\nПрочее,8000,6450",
        "Kalem,Plan,Gerçek\nKira,15000,15000\nFaturalar,2500,2280\nGıda,8000,8650\nUlaşım,1500,1240\nDiğer,2000,1710")
    "invoice" -> t(language,
        "Description,Quantity,Price\nConsulting (hours),10,80\nDesign,1,600\nTravel,1,120",
        "Наименование,Количество,Цена\nКонсультация (часы),10,3000\nДизайн,1,25000\nВыезд,1,4000",
        "Açıklama,Miktar,Fiyat\nDanışmanlık (saat),10,1500\nTasarım,1,12000\nYol,1,2000")
    else -> ""
}

fun templateSlides(id: String, language: String): List<Pair<String, String>> = when (id) {
    "update" -> when (language) {
        "ru" -> listOf("Ход проекта" to "Команда · дата", "Повестка" to "Что сделано\nЧто дальше\nВопросы",
            "Что сделано" to "Первый результат\nВторой результат", "Что дальше" to "Следующий шаг\nСроки")
        "tr" -> listOf("Proje Durumu" to "Ekip · tarih", "Gündem" to "Yapılanlar\nSıradakiler\nSorular",
            "Yapılanlar" to "Birinci sonuç\nİkinci sonuç", "Sıradakiler" to "Sonraki adım\nTarihler")
        else -> listOf("Project Update" to "Team · date", "Agenda" to "Done so far\nWhat's next\nQuestions",
            "Done So Far" to "First result\nSecond result", "What's Next" to "Next step\nDates")
    }
    else -> emptyList()
}

/** Builds a template's file with the engine (call from [engine]). */
fun buildTemplate(template: Template, language: String): ByteArray = when (template.kind) {
    FileKind.DOCUMENT -> documentConvert(templateMarkdown(template.id, language).toByteArray(), "md", "docx", false)
    FileKind.SPREADSHEET -> spreadsheetConvert(templateCsv(template.id, language).toByteArray(), "csv", "xlsx")
    FileKind.PRESENTATION -> {
        var bytes = officeBlank(FileKind.PRESENTATION)
        templateSlides(template.id, language).forEachIndexed { index, (title, body) ->
            // The blank deck has one slide; each next slide is written at the end (index == count adds one).
            bytes = officeWrite(bytes, "pptx", index.toUInt(), "A1", OfficeField((maxOf(1, index)).toUInt(), title, body, ""))
        }
        bytes
    }
    else -> error("No templates for ${template.kind}")
}
