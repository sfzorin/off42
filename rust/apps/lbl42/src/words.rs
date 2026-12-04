//! Interface words. The suite catalogs (`suite42_app::localization`) come first; LBL42's own words fall back
//! to the Russian below until the catalogs carry them, and to English for every other language.
use suite42_app::localization;

/// Template language for the core (`label42::templates`): it writes Russian and English samples.
pub fn lang() -> &'static str {
    if localization::current().code == "ru" {
        "ru"
    } else {
        "en"
    }
}

pub fn tr(source: &str) -> String {
    let translated = localization::text(source);
    if translated != source || lang() != "ru" {
        return translated;
    }
    russian(source).map(str::to_owned).unwrap_or(translated)
}

/// `tr` with `%@` replaced in order.
pub fn trf(source: &str, values: &[&str]) -> String {
    let mut out = tr(source);
    for value in values {
        out = out.replacen("%@", value, 1);
    }
    out
}

/// "1 label", "3 labels"; Russian takes its three plural forms.
pub fn count(n: usize, one: &str, many: &str) -> String {
    if lang() == "ru" && localization::text(many) == many {
        let forms: Option<[&str; 3]> = match many {
            "labels" => Some(["этикетка", "этикетки", "этикеток"]),
            "sheets" => Some(["лист", "листа", "листов"]),
            "problems" => Some(["проблема", "проблемы", "проблем"]),
            "skipped" => Some(["пропущено", "пропущено", "пропущено"]),
            "free" => Some(["свободно", "свободно", "свободно"]),
            _ => None,
        };
        if let Some(forms) = forms {
            let form = match (n % 10, n % 100) {
                (1, h) if h != 11 => forms[0],
                (2..=4, h) if !(12..=14).contains(&h) => forms[1],
                _ => forms[2],
            };
            return format!("{n} {form}");
        }
    }
    format!("{n} {}", tr(if n == 1 { one } else { many }))
}

fn russian(source: &str) -> Option<&'static str> {
    Some(match source {
        "%@ × %@ mm" => "%@ × %@ мм",
        "A4 Sheets" => "Листы A4",
        "Label Printer" => "Принтер этикеток",
        "Buy: %@ · %@ per sheet" => "Купить: %@ · %@ на листе",
        "Clear Used Stickers" => "Снять отметки",
        "Do not fit %@ × %@ mm: %@" => "Не помещаются на %@ × %@ мм: %@",
        "Label printer · %@ × %@ mm" => "Принтер этикеток · %@ × %@ мм",
        "Label size" => "Размер этикетки",
        "Mark stickers already used on a started sheet; they are skipped" => "Отметьте наклейки, уже снятые с начатого листа: они пропускаются",
        "Printer" => "Принтер",
        "Print…" => "Печать…",
        "Save Printer File…" => "Сохранить файл для принтера…",
        "Save as PDF…" => "Сохранить как PDF…",
        "Template shelf" => "Подборка шаблонов",
        "All Templates" => "Все шаблоны",
        "Home and Office" => "Дом и офис",
        "Warehouse and Production" => "Склад и производство",
        "Used Stickers" => "Использованные наклейки",
        "Test Print and Adjustment" => "Пробная печать и подстройка",
        "All the Same" => "Все одинаковые",
        "Each Its Own" => "Каждая своя",
        "Paste from Excel" => "Вставить из Excel",
        "Open Table…" => "Открыть таблицу…",
        "Add Row" => "Добавить строку",
        "Create a label or open one to start." => "Создайте этикетку или откройте сохранённую.",
        "Label printer roll" => "Рулон для принтера этикеток",
        "%@ per sheet" => "%@ на листе",
        "Data" => "Данные",
        "All the same" => "Все одинаковые",
        "Each different" => "Каждая своя",
        "Numbered" => "С номерами",
        "Paste…" => "Вставить…",
        "Open table…" => "Открыть таблицу…",
        "+ Column" => "+ Колонка",
        "+ Row" => "+ Строка",
        "Column" => "Колонка",
        "Column %@" => "Колонка %@",
        "Every place gets the same label." => "На всех местах одна и та же этикетка.",
        "Every label takes the first row." => "Каждая этикетка берёт первую строку.",
        "One label per row." => "По этикетке на строку.",
        "Fill the whole sheet" => "Заполнить весь лист",
        "Copies: %@" => "Копий: %@",
        "Copies…" => "Копии…",
        "Copies from column “%@”" => "Копии из колонки «%@»",
        "Labels: %@" => "Этикеток: %@",
        "Numbering…" => "Нумерация…",
        "Skip on a started sheet" => "Пропустить на начатом листе",
        "Skip one fewer place" => "Пропустить на одно место меньше",
        "Skip one more place" => "Пропустить ещё одно место",
        "Numbers go into the text with {serial}. Add a column to print a value from a table next to them." => {
            "Номера попадают в текст через {serial}. Добавьте колонку, чтобы рядом печатать значение из таблицы."
        }
        "No table yet. Paste rows, open a table or add a column to fill each label with its own values." => {
            "Таблицы пока нет. Вставьте строки, откройте таблицу или добавьте колонку, чтобы у каждой этикетки были свои значения."
        }
        "%@ more columns: Edit List… shows all of them." => "Ещё колонок: %@ — все видны в «Изменить список…».",
        "No rows yet: + Row adds one, Paste… adds many." => "Строк пока нет: «+ Строка» добавит одну, «Вставить…» — много.",
        "Delete row %@" => "Удалить строку %@",
        "Earlier rows" => "Предыдущие строки",
        "Later rows" => "Следующие строки",
        "Row %@" => "Строка %@",
        "Row %@: %@" => "Строка %@: %@",
        "Sheet" => "Лист",
        "Label printer" => "Принтер этикеток",
        "A4 sheet" => "Лист A4",
        "Page %@ of %@" => "Страница %@ из %@",
        "Previous page" => "Предыдущая страница",
        "Next page" => "Следующая страница",
        "Click an empty place or double-click a label to mark it as already used." => {
            "Щёлкните пустое место или дважды щёлкните этикетку, чтобы отметить её как уже использованную."
        }
        "Drag to move; arrow keys nudge; double-click to edit." => {
            "Перетаскивайте мышью, двигайте стрелками, дважды щёлкните, чтобы изменить."
        }
        "Choose Sheet…" => "Выбрать лист…",
        "Label" => "Этикетка",
        "Label %@ of %@" => "Этикетка %@ из %@",
        "Text" => "Текст",
        "QR / barcode" => "QR / штрихкод",
        "Picture" => "Картинка",
        "Mark" => "Знак",
        "Frame" => "Рамка",
        "Line" => "Линия",
        "Ellipse" => "Эллипс",
        "Icon" => "Значок",
        "Shape" => "Фигура",
        "Edit…" => "Изменить…",
        "Delete Element" => "Удалить элемент",
        "Edit Element…" => "Изменить элемент…",
        "Content" => "Содержимое",
        "Size, position and settings: Edit…" => "Размер, положение и настройки: «Изменить…»",
        "Insert field" => "Вставить поле",
        "Font: %@" => "Шрифт: %@",
        "Smaller text" => "Мельче",
        "Larger text" => "Крупнее",
        "Bold" => "Жирный",
        "Align Left" => "По левому краю",
        "Align Center" => "По центру",
        "Align Right" => "По правому краю",
        "Colour" => "Цвет",
        "Colour %@" => "Цвет %@",
        "More…" => "Ещё…",
        "Outline…" => "Контур…",
        "Appearance…" => "Вид…",
        "Position" => "Положение",
        "Move left" => "Влево",
        "Move right" => "Вправо",
        "Move up" => "Вверх",
        "Move down" => "Вниз",
        "Smaller" => "Меньше",
        "Larger" => "Больше",
        "Bring to Front" => "На передний план",
        "Send to Back" => "На задний план",
        "Cable: %@ mm…" => "Кабель: %@ мм…",
        "Layers" => "Слои",
        "The label is empty. Add text, a code or a picture from the tool strip." => {
            "Этикетка пуста. Добавьте текст, код или картинку с панели инструментов."
        }
        "Add" => "Добавить",
        "+ Mark" => "+ Знак",
        "+ Frame" => "+ Рамка",
        "Palette…" => "Палитра…",
        "Print on" => "Печатать на",
        "Printing" => "Печать",
        "Printer shift" => "Сдвиг принтера",
        "Print" => "Печать",
        "Test sheet" => "Пробный лист",
        "Save PDF" => "Сохранить PDF",
        "Save printer file" => "Сохранить файл для принтера",
        "Printer shift: %@ mm across, %@ mm down" => "Сдвиг принтера: %@ мм вбок, %@ мм вниз",
        "Shift Print Left 0.5 mm" => "Сдвинуть печать влево на 0,5 мм",
        "Shift Print Right 0.5 mm" => "Сдвинуть печать вправо на 0,5 мм",
        "Shift Print Up 0.5 mm" => "Сдвинуть печать вверх на 0,5 мм",
        "Shift Print Down 0.5 mm" => "Сдвинуть печать вниз на 0,5 мм",
        "Reset" => "Сбросить",
        "Gap between labels: %@ mm" => "Зазор между этикетками: %@ мм",
        "Smaller gap" => "Меньше зазор",
        "Larger gap" => "Больше зазор",
        "Check" => "Проверка",
        "labels" => "этикеток",
        "sheets" => "листов",
        "skipped" => "пропущено",
        "free" => "свободно",
        "problems" => "проблем",
        "No problems" => "Проблем нет",
        "Print the test sheet on plain paper and hold it against the label sheet." => {
            "Напечатайте пробный лист на простой бумаге и приложите к листу с этикетками."
        }
        "Roll labels print one per page through the system dialog." => {
            "На рулоне — по одной этикетке на страницу через системный диалог."
        }
        "Labels" => "Этикетки",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    /// Every word the LBL42 window draws has a Russian form (the catalogs carry the rest of the suite).
    #[test]
    fn russian_covers_the_editor_frame() {
        let source = [include_str!("view.rs"), include_str!("main.rs")].concat();
        let mut missing = vec![];
        for call in ["tr(\"", "trf(\""] {
            for part in source.split(call).skip(1) {
                let word = &part[..part.find('"').unwrap_or(0)];
                if !word.is_empty() && super::russian(word).is_none() && suite42_app::localization::text(word) == word {
                    missing.push(word.to_owned());
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "no Russian for {missing:?}");
    }
}
