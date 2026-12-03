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
        "What are you labelling?" => "Что подписываем?",
        "Pick a finished label, type your text and print. Each card says which sheet to buy." => {
            "Выберите готовую этикетку, впишите свой текст и печатайте. На карточке сказано, какой лист купить."
        }
        "Already have a sheet? Type the number from the pack" => "Уже есть лист? Введите номер с упаковки",
        "Home" => "Дом",
        "Stickers from any stationery shop" => "Наклейки из любого канцелярского магазина",
        "Warehouse and production" => "Склад и производство",
        "Codes, serial numbers, label printers" => "Коды, серийные номера, принтеры этикеток",
        "Open a saved label…" => "Открыть сохранённую этикетку…",
        "Buy:" => "Купить:",
        "Label printer roll" => "Рулон для принтера этикеток",
        "%@ per sheet" => "%@ на листе",
        "Also fits: %@" => "Подойдёт и: %@",
        "No sheet matches “%@”." => "Нет листа «%@».",
        "Sheets for “%@”:" => "Листы для «%@»:",
        "Fill" => "Заполнение",
        "All the same" => "Все одинаковые",
        "Each different" => "Каждая своя",
        "Numbered" => "С номерами",
        "Every place gets the same label." => "На всех местах одна и та же этикетка.",
        "Fill the whole sheet" => "Заполнить весь лист",
        "Copies: %@" => "Копий: %@",
        "Copies…" => "Копии…",
        "Edit List…" => "Изменить список…",
        "Paste List…" => "Вставить список…",
        "Open CSV or XLSX…" => "Открыть CSV или XLSX…",
        "The list is empty. Paste rows or open a table." => "Список пуст. Вставьте строки или откройте таблицу.",
        "Copies from column “%@”" => "Копии из колонки «%@»",
        "%@ more rows" => "ещё строк: %@",
        "Labels: %@" => "Этикеток: %@",
        "Numbering…" => "Нумерация…",
        "Columns: click to insert into the selected text" => "Колонки: щёлкните, чтобы вставить в выбранный текст",
        "Sheet" => "Лист",
        "Label printer" => "Принтер этикеток",
        "A4 sheet" => "Лист A4",
        "Page %@ of %@" => "Страница %@ из %@",
        "Click an empty place or double-click a label to mark it as already used." => {
            "Щёлкните пустое место или дважды щёлкните этикетку, чтобы отметить её как уже использованную."
        }
        "Choose Sheet…" => "Выбрать лист…",
        "Label" => "Этикетка",
        "Label %@ of %@" => "Этикетка %@ из %@",
        "row %@" => "строка %@",
        "Text" => "Текст",
        "QR / barcode" => "QR / штрихкод",
        "Picture" => "Картинка",
        "Mark" => "Знак",
        "Frame" => "Рамка",
        "Edit…" => "Изменить…",
        "Delete" => "Удалить",
        "Line" => "Линия",
        "Ellipse" => "Эллипс",
        "Print" => "Печать",
        "Test sheet" => "Пробный лист",
        "Save PDF" => "Сохранить PDF",
        "Save printer file" => "Сохранить файл для принтера",
        "Printer shift: %@ mm across, %@ mm down" => "Сдвиг принтера: %@ мм вбок, %@ мм вниз",
        "Reset" => "Сбросить",
        "Gap between labels: %@ mm" => "Зазор между этикетками: %@ мм",
        "labels" => "этикеток",
        "sheets" => "листов",
        "skipped" => "пропущено",
        "free" => "свободно",
        "problems" => "проблем",
        "No problems" => "Проблем нет",
        "Row %@: %@" => "Строка %@: %@",
        "Cable diameter: %@ mm…" => "Диаметр кабеля: %@ мм…",
        "Add" => "Добавить",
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
