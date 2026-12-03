//! Ready labels for the gallery. Home templates print on A4 sheets sold in stationery shops; "warehouse and production"
//! templates cover codes, serial numbers, reels and cables, on sheets or a label printer.
use serde::Serialize;

use crate::design::*;
use crate::showcase::{self, Art, Backdrop, Badge, Content, Frame, Look, Names, Ornament, Silhouette, Variant};
use crate::{Format, Shape, Stock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Shelf {
    Home,
    Pro,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateInfo {
    pub id: &'static str,
    pub shelf: Shelf,
    pub title: String,
    pub description: String,
    /// Sheet stock id, or "roll" for a label printer.
    pub stock: String,
    pub width: f64,
    pub height: f64,
    pub per_sheet: usize,
    pub shape: Shape,
}

const IDS: [(&str, Shelf); 15] = [
    ("jars", Shelf::Home),
    ("moving", Shelf::Home),
    ("addresses", Shelf::Home),
    ("names", Shelf::Home),
    ("wifi", Shelf::Home),
    ("prices", Shelf::Home),
    ("blank", Shelf::Home),
    ("stock-items", Shelf::Pro),
    ("location", Shelf::Pro),
    ("component", Shelf::Pro),
    ("reel", Shelf::Pro),
    ("asset", Shelf::Pro),
    ("cable-flag", Shelf::Pro),
    ("serials", Shelf::Pro),
    ("gs1", Shelf::Pro),
];

pub fn templates(lang: &str) -> Vec<TemplateInfo> {
    IDS.iter()
        .map(|(id, shelf)| {
            let doc = template(id, lang, None).expect("built-in templates are valid");
            let (title, description) = words(id, ru(lang));
            let per_sheet = if doc.output.target == Target::Roll {
                1
            } else {
                crate::batch::stock(&doc).map(|s| s.columns * s.rows).unwrap_or(1)
            };
            TemplateInfo {
                id,
                shelf: *shelf,
                title: title.into(),
                description: description.into(),
                stock: if doc.output.target == Target::Roll { "roll".into() } else { doc.output.stock.clone() },
                width: doc.label.width,
                height: doc.label.height,
                per_sheet,
                shape: doc.label.shape,
            }
        })
        .collect()
}

fn ru(lang: &str) -> bool {
    lang.to_ascii_lowercase().starts_with("ru")
}

fn words(id: &str, ru: bool) -> (&'static str, &'static str) {
    match (id, ru) {
        ("jars", true) => ("Банки и специи", "Крупное название и дата на круглых наклейках"),
        ("jars", false) => ("Jars and spices", "A large name and a date on round stickers"),
        ("moving", true) => ("Коробки для переезда", "Комната, номер коробки и «хрупкое»"),
        ("moving", false) => ("Moving boxes", "Room, box number and a fragile mark"),
        ("addresses", true) => ("Адреса на конверты", "Список адресов, по одному на наклейку"),
        ("addresses", false) => ("Envelope addresses", "A list of addresses, one per sticker"),
        ("names", true) => ("Имена на тетради", "Одно имя на весь лист"),
        ("names", false) => ("Name stickers", "One name across the whole sheet"),
        ("wifi", true) => ("Wi-Fi для гостей", "QR-код подключает телефон сразу"),
        ("wifi", false) => ("Guest Wi-Fi", "A QR code that joins the network at once"),
        ("prices", true) => ("Ценники", "Название и цена из списка"),
        ("prices", false) => ("Price tags", "Name and price from a list"),
        ("blank", true) => ("Пустая этикетка", "Начать с чистого листа"),
        ("blank", false) => ("Blank label", "Start from an empty sheet"),
        ("stock-items", true) => ("Склад: артикул и Data Matrix", "Таблица из XLS42 или Excel, копии из колонки"),
        ("stock-items", false) => ("Stock items with Data Matrix", "A table from XLS42 or Excel, copies from a column"),
        ("location", true) => ("Адрес ячейки склада", "Code 128 крупно, читается с расстояния"),
        ("location", false) => ("Warehouse location", "Large Code 128, readable from a distance"),
        ("component", true) => ("Приёмка компонентов", "MPN, производитель, партия и количество"),
        ("component", false) => ("Incoming components", "MPN, manufacturer, lot and quantity"),
        ("reel", true) => ("Катушка или коробка", "Data Matrix и резервный линейный код"),
        ("reel", false) => ("Reel or box", "Data Matrix with a backup linear code"),
        ("asset", true) => ("Инвентарные номера", "QR и номер на технику и мебель"),
        ("asset", false) => ("Asset tags", "QR and number for equipment and furniture"),
        ("cable-flag", true) => ("Кабельный флажок", "Две стороны и зазор под диаметр кабеля"),
        ("cable-flag", false) => ("Cable flag", "Two faces and a gap for the cable diameter"),
        ("serials", true) => ("Серийные номера", "SN-000001… с префиксом, шагом и нулями"),
        ("serials", false) => ("Serial numbers", "SN-000001… with prefix, step and leading zeros"),
        ("gs1", true) => ("Товар GS1-128", "GTIN, партия и срок годности"),
        ("gs1", false) => ("GS1-128 product", "GTIN, lot and expiry date"),
        _ => ("", ""),
    }
}

/// A document without elements: label size, sample table, how it is filled and where it prints.
struct B {
    doc: LabelDocument,
}

impl B {
    fn new(width: f64, height: f64) -> Self {
        Self { doc: LabelDocument::new(width, height) }
    }
    fn sheet(mut self, stock: &str) -> Self {
        let s = Stock::catalog().expect("catalogue").iter().find(|s| s.id == stock).expect("template stock exists");
        self.doc.label.width = s.width;
        self.doc.label.height = s.height;
        self.doc.label.shape = s.shape;
        self.doc.output.stock = stock.into();
        self
    }
    /// Colour that runs past the die cut so a slightly shifted sheet leaves no white rim.
    fn bleed(mut self, mm: f64) -> Self {
        self.doc.label.bleed = mm;
        self
    }
    fn roll(mut self, printer: &str) -> Self {
        self.doc.output.target = Target::Roll;
        self.doc.output.printer = printer.into();
        self.doc.output.stock = "custom".into();
        self
    }
    fn data(mut self, headers: &[&str], rows: &[&[&str]]) -> Self {
        self.doc.data = Some(DataTable {
            headers: headers.iter().map(|s| s.to_string()).collect(),
            rows: rows.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect(),
            row_numbers: (2..rows.len() + 2).collect(),
            source: String::new(),
        });
        self
    }
    fn mode(mut self, mode: Mode) -> Self {
        self.doc.batch.mode = mode;
        self
    }
}

// ---------------------------------------------------------------- looks

const PANTRY: Look = Look {
    backdrop: Backdrop::Radial(&["#f7ecd6", "#ead6ae"]),
    silhouette: Silhouette::Label,
    frame: Frame::Scallop("#8a5a2b", 0.35),
    ornament: Ornament::Texture(Pattern::Dots, "#8a5a2b", 2.2, 0.12),
    ink: "#3b2a1a",
    soft: "#8a5a2b",
    accent: "#c8553d",
    on_accent: "#fff8ec",
    art: "#6b8f71",
    disc: None,
    title_font: "caveat",
    body_font: "rubik",
    kicker_font: "rubik",
    title_bold: true,
    title_caps: false,
    band: false,
    badge: Badge::Pill,
};

const MOVING: Look = Look {
    backdrop: Backdrop::Solid("#fbf3e2"),
    silhouette: Silhouette::Label,
    frame: Frame::None,
    ornament: Ornament::Texture(Pattern::Stripes, "#d9822b", 4.0, 0.1),
    ink: "#40301f",
    soft: "#a33b20",
    accent: "#d9822b",
    on_accent: "#ffffff",
    art: "#40301f",
    disc: None,
    title_font: "oswald",
    body_font: "rubik",
    kicker_font: "rubik",
    title_bold: true,
    title_caps: true,
    band: true,
    badge: Badge::Pill,
};

const AIRMAIL: Look = Look {
    backdrop: Backdrop::Pattern(Pattern::Stripes, "#d0393e", "#2d5aa8", 5.0, 45.0),
    silhouette: Silhouette::Label,
    frame: Frame::Card("#fffdf7"),
    ornament: Ornament::None,
    ink: "#1f2a44",
    soft: "#2d5aa8",
    accent: "#d0393e",
    on_accent: "#ffffff",
    art: "#d0393e",
    disc: None,
    title_font: "rubik",
    body_font: "inter",
    kicker_font: "rubik",
    title_bold: true,
    title_caps: false,
    band: false,
    badge: Badge::Outline,
};

const KIDS: Look = Look {
    backdrop: Backdrop::Solid("#fff8ec"),
    silhouette: Silhouette::Label,
    frame: Frame::Line("#2f6bff", 0.45, &[0.01, 1.0], 0.0),
    ornament: Ornament::Texture(Pattern::Dots, "#ff5c8a", 2.6, 0.3),
    ink: "#2f6bff",
    soft: "#ff5c8a",
    accent: "#ff5c8a",
    on_accent: "#ffffff",
    art: "#1d1d1b",
    disc: Some("#ffc93c"),
    title_font: "rubik",
    body_font: "rubik",
    kicker_font: "rubik",
    title_bold: true,
    title_caps: false,
    band: false,
    badge: Badge::Pill,
};

const NIGHT_WIFI: Look = Look {
    backdrop: Backdrop::Linear(&["#0b3c5d", "#1d6fa3", "#328cc1"], 60.0),
    silhouette: Silhouette::Label,
    frame: Frame::Line("#9fd3f0", 0.25, &[], 0.0),
    ornament: Ornament::Texture(Pattern::Waves, "#ffffff", 4.0, 0.08),
    ink: "#ffffff",
    soft: "#d9b310",
    accent: "#d9b310",
    on_accent: "#0b3c5d",
    art: "#d9b310",
    disc: None,
    title_font: "rubik",
    body_font: "inter",
    kicker_font: "rubik",
    title_bold: true,
    title_caps: false,
    band: false,
    badge: Badge::Pill,
};

const PRICE_TAG: Look = Look {
    backdrop: Backdrop::Solid("#fff4ec"),
    silhouette: Silhouette::Tag,
    frame: Frame::None,
    ornament: Ornament::Texture(Pattern::Grid, "#f3c6d1", 2.5, 0.5),
    ink: "#5a1a2c",
    soft: "#c81d4e",
    accent: "#c81d4e",
    on_accent: "#ffffff",
    art: "#3a7d44",
    disc: None,
    title_font: "oswald",
    body_font: "rubik",
    kicker_font: "rubik",
    title_bold: true,
    title_caps: false,
    band: false,
    badge: Badge::Burst,
};

const PASTEL: Look = Look {
    backdrop: Backdrop::Solid("#fdf6f9"),
    silhouette: Silhouette::Label,
    frame: Frame::Scallop("#e98aa8", 0.4),
    ornament: Ornament::Texture(Pattern::Dots, "#bfe0f2", 3.0, 0.6),
    ink: "#4a4a4a",
    soft: "#e98aa8",
    accent: "#e98aa8",
    on_accent: "#ffffff",
    art: "#4a4a4a",
    disc: None,
    title_font: "caveat",
    body_font: "rubik",
    kicker_font: "rubik",
    title_bold: true,
    title_caps: false,
    band: false,
    badge: Badge::Pill,
};

const WAREHOUSE: Look = Look {
    backdrop: Backdrop::None,
    silhouette: Silhouette::Label,
    frame: Frame::None,
    ornament: Ornament::Bar("#ffd400"),
    ink: "#111111",
    soft: "#6b6b6b",
    accent: "#111111",
    on_accent: "#ffd400",
    art: "#111111",
    disc: None,
    title_font: "oswald",
    body_font: "inter",
    kicker_font: "inter",
    title_bold: true,
    title_caps: false,
    band: false,
    badge: Badge::Pill,
};

const ASSET: Look = Look {
    backdrop: Backdrop::None,
    silhouette: Silhouette::Label,
    frame: Frame::None,
    ornament: Ornament::None,
    ink: "#0b3c5d",
    soft: "#328cc1",
    accent: "#0b3c5d",
    on_accent: "#ffffff",
    art: "#0b3c5d",
    disc: None,
    title_font: "oswald",
    body_font: "inter",
    kicker_font: "inter",
    title_bold: true,
    title_caps: false,
    band: true,
    badge: Badge::Outline,
};

const GRAPHITE: Look = Look {
    backdrop: Backdrop::Linear(&["#2e3a3f", "#1c2427"], 90.0),
    silhouette: Silhouette::Label,
    frame: Frame::None,
    ornament: Ornament::Bar("#ffd400"),
    ink: "#ffffff",
    soft: "#ffd400",
    accent: "#ffd400",
    on_accent: "#1c2427",
    art: "#ffd400",
    disc: None,
    title_font: "oswald",
    body_font: "inter",
    kicker_font: "inter",
    title_bold: true,
    title_caps: false,
    band: false,
    badge: Badge::Pill,
};

/// Label printers print black only: reversed bands, outlines and bold type instead of colour.
const THERMAL: Look = Look {
    backdrop: Backdrop::None,
    silhouette: Silhouette::Label,
    frame: Frame::Line("#000000", 0.5, &[], 0.0),
    ornament: Ornament::None,
    ink: "#000000",
    soft: "#000000",
    accent: "#000000",
    on_accent: "#ffffff",
    art: "#000000",
    disc: None,
    title_font: "oswald",
    body_font: "inter",
    kicker_font: "inter",
    title_bold: true,
    title_caps: false,
    band: true,
    badge: Badge::Outline,
};

const THERMAL_TECH: Look = Look { title_font: "inter", frame: Frame::None, ..THERMAL };

// ---------------------------------------------------------------- designs

pub(crate) struct Design {
    pub look: Look,
    pub content: Content,
    pub names: Names,
    /// Default size, sample table, filling and output.
    pub base: LabelDocument,
}

fn slot(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_owned(), value.into())
}

fn art(name: &str, a: Art) -> (String, Art) {
    (name.to_owned(), a)
}

pub(crate) fn design(id: &str, lang: &str) -> Result<Design, String> {
    let r = ru(lang);
    let t = |a: &'static str, b: &'static str| if r { a } else { b };
    let col = |name: &str| format!("{{{name}}}");
    let (look, content, base) = match id {
        "jars" => {
            let (name, date) = (t("Название", "Name"), t("Дата", "Date"));
            let rows: &[&[&str]] = if r {
                &[&["Гречка", "март 2026"], &["Рис", "март 2026"], &["Овсянка", "апрель 2026"], &["Чечевица", "апрель 2026"], &["Паприка", "май 2026"]]
            } else {
                &[&["Buckwheat", "March 2026"], &["Rice", "March 2026"], &["Oats", "April 2026"], &["Lentils", "April 2026"], &["Paprika", "May 2026"]]
            };
            let content = Content {
                kicker: Some(slot(t("Заголовок", "Heading"), t("Кладовая", "Pantry"))),
                title: slot(name, col(name)),
                detail: Some(slot(date, col(date))),
                art: Some(art(t("Колос", "Wheat"), Art::Icon("wheat"))),
                ..Content::default()
            };
            (PANTRY, content, B::new(60.0, 60.0).sheet("apli-01244").bleed(1.0).data(&[name, date], rows).mode(Mode::List))
        }
        "moving" => {
            let room = t("Комната", "Room");
            let content = Content {
                kicker: Some(slot(t("Заголовок", "Heading"), t("Переезд · комната", "Moving · room"))),
                title: slot(room, col(room)),
                badge: Some(slot(t("Номер", "Number"), t("Коробка № {serial}", "Box {serial}"))),
                corner: Some(art(t("Хрупкое", "Fragile"), Art::Mark("fragile"))),
                ..Content::default()
            };
            let mut b = B::new(99.1, 67.7).sheet("apli-02420").bleed(1.0).data(&[room], &[&[t("Кухня", "Kitchen")]]).mode(Mode::Numbered);
            b.doc.batch.serial.digits = 2;
            b.doc.batch.count = 8;
            (MOVING, content, b)
        }
        "addresses" => {
            let (who, street, city) = (t("Кому", "Name"), t("Адрес", "Street"), t("Город", "City"));
            let rows: &[&[&str]] = if r {
                &[
                    &["Анна Петрова", "ул. Лесная, 4, кв. 12", "420111 Казань"],
                    &["ООО «Ромашка»", "пр. Мира, 18", "129090 Москва"],
                    &["Иван Соколов", "ул. Садовая, 7", "170100 Тверь"],
                    &["Студия «Свет»", "наб. Невы, 2", "191186 Санкт-Петербург"],
                ]
            } else {
                &[
                    &["Anna Peters", "4 Forest Lane, Apt 12", "Springfield 01101"],
                    &["Daisy Ltd", "18 Peace Avenue", "Riverton 84065"],
                    &["John Miller", "7 Garden Street", "Fairview 37062"],
                    &["Light Studio", "2 Quay Road", "Harbor City 90710"],
                ]
            };
            let content = Content {
                title: slot(who, col(who)),
                detail: Some(slot(street, format!("{}\n{}", col(street), col(city)))),
                corner: Some(art(t("Конверт", "Envelope"), Art::Icon("mail"))),
                ..Content::default()
            };
            (AIRMAIL, content, B::new(63.5, 38.1).sheet("apli-01992").bleed(0.5).data(&[who, street, city], rows).mode(Mode::List))
        }
        "names" => {
            let name = t("Имя", "Name");
            let content = Content {
                title: slot(name, col(name)),
                art: Some(art(t("Карандаш", "Pencil"), Art::Icon("pencil"))),
                ..Content::default()
            };
            let b = B::new(48.5, 25.4).sheet("apli-01285").bleed(0.5).data(&[name], &[&[t("Маша Иванова, 3 «Б»", "Mary Smith, Class 3B")]]);
            (KIDS, content, b.mode(Mode::Same))
        }
        "wifi" => {
            let (net, pass) = (t("Сеть", "Network"), t("Пароль", "Password"));
            let content = Content {
                kicker: Some(slot(t("Заголовок", "Heading"), t("Гостевой Wi-Fi", "Guest Wi-Fi"))),
                title: slot(net, col(net)),
                detail: Some(slot(pass, format!("{} {}", t("Пароль:", "Password:"), col(pass)))),
                art: Some(art("QR", Art::Code(Format::Qr, format!("WIFI:T:WPA;S:{{{net}}};P:{{{pass}}};;")))),
                corner: Some(art("Wi-Fi", Art::Icon("wifi"))),
                ..Content::default()
            };
            let b = B::new(105.0, 74.09).sheet("apli-01279").bleed(1.0).data(&[net, pass], &[&[t("Дача", "Guests"), "solnce2026"]]);
            (NIGHT_WIFI, content, b.mode(Mode::Same))
        }
        "prices" => {
            let (item, price) = (t("Товар", "Item"), t("Цена", "Price"));
            let rows: &[&[&str]] = if r {
                &[&["Яблоки, 1 кг", "149 ₽"], &["Хлеб ржаной", "62 ₽"], &["Молоко 3,2 %", "95 ₽"], &["Сыр российский", "389 ₽"]]
            } else {
                &[&["Apples, 1 kg", "$2.49"], &["Rye bread", "$1.89"], &["Milk 3.2 %", "$1.29"], &["Cheddar", "$4.99"]]
            };
            let content = Content { title: slot(item, col(item)), badge: Some(slot(price, col(price))), ..Content::default() };
            (PRICE_TAG, content, B::new(52.5, 21.17).sheet("apli-01284").data(&[item, price], rows).mode(Mode::List))
        }
        "blank" => {
            let content = Content { title: slot(t("Текст", "Text"), t("Ваш текст", "Your text")), ..Content::default() };
            (PASTEL, content, B::new(70.0, 37.03).sheet("apli-01212").bleed(0.5).mode(Mode::Same))
        }
        "stock-items" => {
            let (sku, title, qty) = (t("Артикул", "SKU"), t("Наименование", "Description"), t("Количество", "Quantity"));
            let rows: &[&[&str]] = if r {
                &[&["000742", "Винт М4×12 оцинкованный", "3"], &["000743", "Шайба плоская 4 мм", "2"], &["001518", "Гайка М4 с фланцем", "1"]]
            } else {
                &[&["000742", "Screw M4×12, zinc plated", "3"], &["000743", "Flat washer 4 mm", "2"], &["001518", "Flange nut M4", "1"]]
            };
            let content = Content {
                kicker: Some(slot(t("Заголовок", "Heading"), t("Артикул", "Item no."))),
                title: slot(sku, col(sku)),
                detail: Some(slot(title, col(title))),
                art: Some(art("Data Matrix", Art::Code(Format::DataMatrix, col(sku)))),
                corner: Some(art(t("Упаковка", "Package"), Art::Icon("package"))),
                ..Content::default()
            };
            let mut b = B::new(70.0, 37.03).sheet("apli-01212").data(&[sku, title, qty], rows).mode(Mode::List);
            b.doc.batch.copies_column = Some(qty.into());
            (WAREHOUSE, content, b)
        }
        "location" => {
            let cell = t("Ячейка", "Location");
            let content = Content {
                kicker: Some(slot(t("Заголовок", "Heading"), t("Ячейка склада", "Storage location"))),
                title: slot(cell, col(cell)),
                art: Some(art("Code 128", Art::Code(Format::Code128, col(cell)))),
                compact: Some(art("Data Matrix", Art::Code(Format::DataMatrix, col(cell)))),
                corner: Some(art(t("Стрелка", "Arrow"), Art::Icon("arrow-down"))),
                ..Content::default()
            };
            let b = B::new(100.0, 50.0).roll("zebra-zd421-203").data(&[cell], &[&["A-01-03-2"], &["A-01-03-3"], &["A-01-04-1"]]);
            (THERMAL, content, b.mode(Mode::List))
        }
        "component" => {
            let h = ["MPN", t("Производитель", "Manufacturer"), t("Партия", "Lot"), t("Количество", "Quantity")];
            let content = Content {
                kicker: Some(slot(h[1], col(h[1]))),
                title: slot("MPN", "{MPN}"),
                detail: Some(slot(t("Сведения", "Details"), format!("{} {}\n{} {}", t("Партия", "Lot"), col(h[2]), t("Кол-во", "Qty"), col(h[3])))),
                art: Some(art("Data Matrix", Art::Code(Format::DataMatrix, format!("{{MPN}}|{}|{}", col(h[2]), col(h[3]))))),
                corner: Some(art("ESD", Art::Mark("esd"))),
                ..Content::default()
            };
            let b = B::new(70.0, 40.0)
                .roll("zebra-zd421-203")
                .data(&h, &[&["STM32F103C8T6", "STMicroelectronics", "L24A17", "250"], &["SN74LVC1G08DBVR", "Texas Instruments", "L24B02", "3000"]]);
            (THERMAL_TECH, content, b.mode(Mode::List))
        }
        "reel" => {
            let h = [t("Тара", "Container"), "MPN", t("Количество", "Quantity"), t("Партия", "Lot"), t("Дата", "Date")];
            let content = Content {
                kicker: Some(slot(h[0], col(h[0]))),
                title: slot("MPN", "{MPN}"),
                detail: Some(slot(
                    t("Сведения", "Details"),
                    format!("{} {}   {} {}\n{} {}", t("Кол-во", "Qty"), col(h[2]), t("Партия", "Lot"), col(h[3]), t("Дата", "Date"), col(h[4])),
                )),
                art: Some(art("Data Matrix", Art::Code(Format::DataMatrix, format!("{}|{{MPN}}|{}|{}", col(h[0]), col(h[2]), col(h[3]))))),
                backup: Some((t("Резервный код", "Backup code").into(), (Format::Code128, col(h[0])))),
                corner: Some(art(t("Катушка", "Reel"), Art::Icon("disc"))),
                ..Content::default()
            };
            let b = B::new(100.0, 70.0).roll("zebra-zd421-203").data(&h, &[&["REEL-0001842", "SN74LVC1G08DBVR", "2500", "L24A17", "2026-08"]]);
            (THERMAL_TECH, content, b.mode(Mode::List))
        }
        "asset" => {
            let (num, name) = (t("Номер", "Number"), t("Название", "Name"));
            let rows: &[&[&str]] = if r {
                &[&["AST-004218", "Ноутбук, бухгалтерия"], &["AST-004219", "Монитор 27\""], &["AST-004220", "Кресло офисное"]]
            } else {
                &[&["AST-004218", "Laptop, accounting"], &["AST-004219", "Monitor 27\""], &["AST-004220", "Office chair"]]
            };
            let content = Content {
                kicker: Some(slot(t("Заголовок", "Heading"), t("Инвентарный номер", "Asset tag"))),
                title: slot(num, col(num)),
                detail: Some(slot(name, col(name))),
                art: Some(art("QR", Art::Code(Format::Qr, col(num)))),
                ..Content::default()
            };
            (ASSET, content, B::new(48.5, 25.4).sheet("apli-01285").data(&[num, name], rows).mode(Mode::List))
        }
        "cable-flag" => {
            let (id, from, to) = (t("Кабель", "Cable"), t("Откуда", "From"), t("Куда", "To"));
            let content = Content {
                title: slot(id, col(id)),
                detail: Some(slot(from, format!("{} → {}", col(from), col(to)))),
                art: Some(art("Data Matrix", Art::Code(Format::DataMatrix, col(id)))),
                corner: Some(art(t("Разъём", "Plug"), Art::Icon("plug"))),
                ..Content::default()
            };
            let b = B::new(70.0, 30.0).roll("zebra-zd421-203").data(&[id, from, to], FLAG_ROWS);
            (THERMAL_TECH, content, b.mode(Mode::List))
        }
        "serials" => {
            let content = Content {
                kicker: Some(slot(t("Заголовок", "Heading"), "S/N")),
                title: slot(t("Номер", "Number"), "{serial}"),
                art: Some(art("Data Matrix", Art::Code(Format::DataMatrix, "{serial}".into()))),
                ..Content::default()
            };
            let mut b = B::new(38.0, 21.2).sheet("apli-01209").bleed(0.5).mode(Mode::Numbered);
            b.doc.batch.serial = Serial { prefix: "SN-".into(), start: 1, step: 1, digits: 6, suffix: String::new(), per_copy: false };
            b.doc.batch.count = 65;
            (GRAPHITE, content, b)
        }
        "gs1" => {
            let h = ["GTIN", t("Партия", "Lot"), t("Годен до", "Expiry"), t("Товар", "Product")];
            let content = Content {
                kicker: Some(slot(t("Заголовок", "Heading"), "GTIN {GTIN}")),
                title: slot(h[3], col(h[3])),
                art: Some(art("GS1-128", Art::Code(Format::Gs1_128, format!("(01){{GTIN}}(10){}(17){}", col(h[1]), col(h[2]))))),
                corner: Some(art(t("Упаковка", "Package"), Art::Icon("package"))),
                ..Content::default()
            };
            let b = B::new(100.0, 50.0).roll("zebra-zd421-203").data(&h, &[&["04607012345677", "L2408", "270831", t("Масло подсолнечное 1 л", "Sunflower oil 1 l")]]);
            (THERMAL, content, b.mode(Mode::List))
        }
        _ => return Err(format!("There is no template {id}.")),
    };
    Ok(Design { look, content, names: Names::new(r), base: base.doc })
}

const FLAG_ROWS: &[&[&str]] = &[&["CBL-0001842", "J3 / pin 4", "MTR-A / U"], &["CBL-0001843", "J3 / pin 5", "MTR-A / V"]];

/// A ready document. `diameter` (mm) sizes the cable flag's loop; other templates ignore it.
pub fn template(id: &str, lang: &str, diameter: Option<f64>) -> Result<LabelDocument, String> {
    if id == "cable-flag" {
        return cable_flag(lang, diameter.unwrap_or(4.0));
    }
    let d = design(id, lang)?;
    let doc = showcase::variants(&d.look, &d.content, d.names, &d.base)
        .into_iter()
        .next()
        .map(|v| v.document)
        .ok_or_else(|| format!("The template {id} does not fit its own label."))?;
    doc.validate()?;
    Ok(doc)
}

/// Where a template should be laid out: a catalogue sheet, or a label of a given size on a label printer.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    #[serde(default)]
    pub stock: Option<String>,
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub height: Option<f64>,
    #[serde(default)]
    pub shape: Option<Shape>,
    /// Label printer profile; a roll label when set (or when only a size is given).
    #[serde(default)]
    pub printer: Option<String>,
}

/// Layouts of a template for a sheet or label size, best first; only layouts that pass every check (text inside the
/// sticker and clear of art, codes large enough) are returned. Empty when nothing fits.
pub fn variants(id: &str, lang: &str, target: &Placement) -> Result<Vec<Variant>, String> {
    let d = design(id, lang)?;
    let mut base = d.base.clone();
    if let Some(stock) = target.stock.as_deref().filter(|s| *s != "custom" && *s != "roll") {
        let s = Stock::catalog()?.iter().find(|s| s.id == stock).ok_or("This sheet is not in the catalogue.")?;
        base.label.width = s.width;
        base.label.height = s.height;
        base.label.shape = s.shape;
        base.output.target = Target::Sheet;
        base.output.stock = s.id.clone();
        base.output.used.clear();
    } else {
        let (w, h) = (target.width.ok_or("Which label size?")?, target.height.ok_or("Which label size?")?);
        base.label.width = w;
        base.label.height = h;
        base.label.shape = target.shape.unwrap_or(Shape::Rectangle);
        base.output.target = Target::Roll;
        base.output.stock = "custom".into();
        base.output.used.clear();
        if let Some(p) = &target.printer {
            base.output.printer = p.clone();
        }
    }
    if base.output.target == Target::Roll {
        // Roll printers cut at the edge: no bleed.
        base.label.bleed = 0.0;
    }
    base.validate()?;
    let mut out = showcase::variants(&d.look, &d.content, d.names, &base);
    // The cable flag's own two-faced layout, when the label is long enough to wrap.
    if id == "cable-flag" && base.output.target == Target::Roll && base.label.shape == Shape::Rectangle {
        if let Ok(mut flag) = cable_flag_sized(lang, 4.0, base.label.width, base.label.height) {
            flag.output.printer = base.output.printer.clone();
            if showcase::passes(&flag) {
                let class = showcase::Class::of(flag.label.width, flag.label.height, flag.label.shape);
                out.insert(0, Variant { id: "flag-0".into(), arrangement: showcase::Arrangement::Side, level: 0, class, document: flag });
            }
        }
    }
    Ok(out)
}

/// A flag wrapped around a cable: two equal faces either side of a loop of π·d + 3 mm.
pub fn cable_flag(lang: &str, diameter: f64) -> Result<LabelDocument, String> {
    cable_flag_sized(lang, diameter, 70.0, 30.0)
}

fn cable_flag_sized(lang: &str, diameter: f64, w: f64, h: f64) -> Result<LabelDocument, String> {
    if !(0.5..=10.0).contains(&diameter) {
        return Err("Cable diameter must be 0.5–10 mm.".into());
    }
    let r = ru(lang);
    let t = |a: &'static str, b: &'static str| if r { a } else { b };
    let margin = 1.5;
    let gap = std::f64::consts::PI * diameter + 3.0;
    let face = (w - 2.0 * margin - gap) / 2.0;
    if face < 14.0 || h < 14.0 {
        return Err("The cable is too thick for this flag.".into());
    }
    let (id, from, to) = (t("Кабель", "Cable"), t("Откуда", "From"), t("Куда", "To"));
    let mut doc = B::new(w, h).roll("zebra-zd421-203").data(&[id, from, to], FLAG_ROWS).mode(Mode::List).doc;
    let mut els: Vec<Element> = vec![];
    let mut add = |name: &str, x: f64, y: f64, ew: f64, eh: f64, kind: Kind, style: Style| {
        let q = |v: f64| (v * 100.0).round() / 100.0;
        let mut e = Element::new(format!("e{}", els.len() + 1), q(x), q(y), q(ew), q(eh), kind);
        e.name = name.into();
        e.style = style;
        els.push(e);
    };
    let white = Style { fill: Some(Brush::solid("#ffffff")), ..Style::default() };
    let black = Style { fill: Some(Brush::solid("#000000")), ..Style::default() };
    let band_h = (h * 0.27).min(9.0);
    let body = h - band_h - margin;
    let code = (body - 2.0 * margin).min(face * 0.45);
    for left in [margin, margin + face + gap] {
        // The cable id reversed on a black band, the code below it, and where the cable runs.
        add(t("Полоса", "Band"), left, 0.0, face, band_h, Kind::Rect { stroke: 0.0, fill: false, radius: 0.0 }, black.clone());
        add(
            id,
            left + 1.0,
            band_h * 0.15,
            face - 2.0,
            band_h * 0.7,
            Kind::Text(Text {
                content: format!("{{{id}}}"),
                size: (band_h * 0.7 / (1.2 * 25.4 / 72.0)).floor(),
                min_size: 5.0,
                bold: true,
                align: Align::Center,
                valign: VAlign::Middle,
                font: "oswald".into(),
                tracking: 40.0,
                ..Text::default()
            }),
            white.clone(),
        );
        let y = band_h + margin;
        add("Data Matrix", left, y, code, code, Kind::Code(Code { format: Format::DataMatrix, content: format!("{{{id}}}"), caption: true }), Style::default());
        add(
            from,
            left + code + 1.2,
            y,
            face - code - 1.2,
            body - margin,
            Kind::Text(Text {
                content: format!("{{{from}}}\n→ {{{to}}}"),
                size: 8.0,
                min_size: 4.5,
                font: "inter".into(),
                valign: VAlign::Middle,
                ..Text::default()
            }),
            black.clone(),
        );
    }
    // Fold guides at both ends of the loop, dashed so they read as "fold here".
    let guide = Style { stroke: Some(Stroke { color: "#000000".into(), width: 0.15, dash: vec![1.0, 1.0], round: false, double: 0.0 }), ..Style::default() };
    for x in [margin + face + 0.5, margin + face + gap - 0.5] {
        add(t("Сгиб", "Fold"), x, 0.0, 0.0, h, Kind::Line { stroke: 0.15 }, guide.clone());
    }
    doc.elements = els;
    doc.output.roll_gap = 3.0;
    doc.validate()?;
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_checks_clean_in_both_languages() {
        for lang in ["ru", "en"] {
            for info in templates(lang) {
                let doc = template(info.id, lang, None).unwrap();
                let report = crate::batch::check(&doc).unwrap_or_else(|e| panic!("{}: {e}", info.id));
                assert!(report.labels > 0, "{}", info.id);
                // The browser build draws fonts that are still loading in Noto Sans and says so.
                let problems: Vec<_> = report.problems.iter().filter(|p| p.kind != crate::ProblemKind::FontNotLoaded).collect();
                assert!(problems.is_empty(), "{} {lang}: {:?}", info.id, problems);
                assert!(!info.title.is_empty());
            }
        }
    }

    /// Showcase looks: colour, a font of their own, and art or ornament — no plain black-on-white Noto labels.
    #[test]
    fn templates_are_designed() {
        for info in templates("en") {
            let doc = template(info.id, "en", None).unwrap();
            let fonts: std::collections::BTreeSet<_> =
                doc.elements.iter().filter_map(|e| if let Kind::Text(t) = &e.kind { Some(t.font.as_str()) } else { None }).collect();
            assert!(fonts.iter().any(|f| !f.is_empty()), "{} uses only Noto Sans", info.id);
            let colours: std::collections::BTreeSet<String> = doc
                .elements
                .iter()
                .flat_map(|e| [e.style.fill.as_ref().map(|b| format!("{b:?}")), e.style.stroke.as_ref().map(|s| s.color.clone())])
                .flatten()
                .collect();
            assert!(colours.len() >= 2, "{} has a single colour: {colours:?}", info.id);
            let decorated = doc.elements.iter().any(|e| {
                matches!(e.kind, Kind::Icon { .. } | Kind::Mark { .. } | Kind::Star { .. } | Kind::Scallop { .. } | Kind::Tag { .. })
                    || e.style.fill.as_ref().is_some_and(|f| !matches!(f, Brush::Solid { .. } | Brush::None))
                    || matches!(&e.kind, Kind::Rect { .. } if e.style.fill.is_some())
            });
            assert!(decorated, "{} has no art, band or ornament", info.id);
        }
    }

    /// Every template lays out on every kind of sticker in the catalogue (strips, rectangles, squares, round, tall):
    /// for each class, the sheet of median size — or, for designs built around a long barcode, the largest sheet of
    /// the class — gets at least one layout that passes every check. Each returned layout is checked again here.
    #[test]
    fn every_template_has_a_layout_for_every_class_of_sticker() {
        use crate::showcase::Class;
        let mut sizes: Vec<&Stock> = vec![];
        for s in Stock::catalog().unwrap() {
            if !sizes.iter().any(|o| (o.width - s.width).abs() < 0.3 && (o.height - s.height).abs() < 0.3 && o.shape == s.shape) {
                sizes.push(s);
            }
        }
        for class in Class::ALL {
            let mut of_class: Vec<&Stock> = sizes.iter().copied().filter(|s| Class::of(s.width, s.height, s.shape) == class).collect();
            of_class.sort_by(|a, b| (a.width * a.height).total_cmp(&(b.width * b.height)));
            assert!(!of_class.is_empty(), "{class:?}");
            let median = of_class[of_class.len() / 2];
            let largest = *of_class.last().unwrap();
            for info in templates("ru") {
                let stock = if info.id == "gs1" { largest } else { median };
                for lang in ["ru", "en"] {
                    let v = variants(info.id, lang, &Placement { stock: Some(stock.id.clone()), ..Placement::default() }).unwrap();
                    assert!(!v.is_empty(), "{} {lang} has no layout for {class:?} {} ({} × {})", info.id, stock.id, stock.width, stock.height);
                    for variant in &v {
                        assert_eq!(variant.class, class);
                        assert!(showcase::passes(&variant.document), "{} {}", info.id, variant.id);
                    }
                }
            }
        }
    }

    #[test]
    fn variants_follow_the_label_and_drop_detail_when_small() {
        let big = variants("jars", "en", &Placement { stock: Some("apli-01244".into()), ..Placement::default() }).unwrap();
        assert_eq!(big[0].id, "ring-0", "{:?}", big.iter().map(|v| &v.id).collect::<Vec<_>>());
        assert!(big[0].document.elements.iter().any(|e| matches!(&e.kind, Kind::Text(t) if t.arc > 0.0)), "heading curved over the top");
        let tiny = variants("jars", "en", &Placement { width: Some(25.4), height: Some(10.0), ..Placement::default() }).unwrap();
        assert!(tiny[0].level >= 2, "a 25 × 10 mm strip keeps only the essentials: {}", tiny[0].id);
        assert_eq!(tiny[0].document.output.target, Target::Roll);
        assert!(variants("gs1", "en", &Placement { width: Some(20.0), height: Some(10.0), ..Placement::default() }).unwrap().is_empty());
        // Round edge: text inside the square of a round label can still cross the curve.
        let mut round = template("jars", "en", None).unwrap();
        let title = round.elements.iter_mut().find(|e| e.name == "Name").unwrap();
        title.x = 0.5;
        title.y = 0.5;
        if let Kind::Text(t) = &mut title.kind {
            t.align = Align::Left;
            t.valign = VAlign::Top;
        }
        let problems = crate::batch::check(&round).unwrap().problems;
        assert!(problems.iter().any(|p| p.kind == crate::ProblemKind::OutOfBounds), "{problems:?}");
    }

    #[test]
    fn cable_flag_gap_follows_diameter() {
        let thin = cable_flag("en", 2.0).unwrap();
        let thick = cable_flag("en", 8.0).unwrap();
        let second_face = |d: &LabelDocument| d.elements.iter().filter(|e| e.name == "Cable").nth(1).unwrap().x;
        let delta = second_face(&thick) - second_face(&thin);
        assert!((delta - (std::f64::consts::PI * 6.0) / 2.0).abs() < 0.02, "{delta}");
        assert!(cable_flag("en", 11.0).is_err());
    }
}
