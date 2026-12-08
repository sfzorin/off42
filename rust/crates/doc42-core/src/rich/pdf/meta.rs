//! What a printed document takes from outside its text: its metadata and print date for fields, its locale for
//! dates, the colours of its Word theme, the number formats of its Word lists, and the fonts it needs (so the browser
//! can fetch them before printing).
use super::fonts;
use super::PdfOptions;
use crate::rich::{Block, ListMarker, Paragraph, State, TextStyle};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// The value of a field instruction.
pub(crate) enum FieldValue {
    Page,
    Pages,
    Text(String),
}

/// Number format of a list level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NumberFormat {
    Decimal,
    DecimalZero,
    LowerLetter,
    UpperLetter,
    LowerRoman,
    UpperRoman,
    Bullet,
    None,
}

impl NumberFormat {
    /// The format of a Word `numFmt` name (also used for OpenDocument and RTF lists).
    fn named(name: &str) -> NumberFormat {
        match name {
            "bullet" => NumberFormat::Bullet,
            "lowerLetter" => NumberFormat::LowerLetter,
            "upperLetter" => NumberFormat::UpperLetter,
            "lowerRoman" => NumberFormat::LowerRoman,
            "upperRoman" => NumberFormat::UpperRoman,
            "decimalZero" => NumberFormat::DecimalZero,
            "none" => NumberFormat::None,
            _ => NumberFormat::Decimal,
        }
    }
}

#[derive(Clone, Debug)]
struct Level {
    format: NumberFormat,
    /// Word's lvlText: "%1.%2." or the bullet character.
    text: String,
    start: usize,
    /// The level after which this one restarts (Word's lvlRestart, 1-based; None: after any higher level).
    restart: Option<u8>,
}

#[derive(Clone, Debug, Default)]
struct WordList {
    abstract_id: u64,
    levels: HashMap<u8, Level>,
    /// lvlOverride/startOverride of this list instance.
    starts: HashMap<u8, usize>,
}

/// Everything the layout needs from outside the text.
pub(crate) struct Meta {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub file_name: String,
    /// Year, month, day.
    pub date: (i32, u8, u8),
    /// Hour, minute.
    pub time: (u8, u8),
    /// Language tag of the document ("en-US", "ru-RU", "de").
    pub language: String,
    theme: HashMap<String, u32>,
    lists: HashMap<u64, WordList>,
}

fn xml(state: &State, name: &str) -> Option<String> {
    let bytes = state.docx_parts.get(name).or_else(|| state.odt_parts.get(name))?;
    String::from_utf8(bytes.clone()).ok()
}

fn text_of(doc: &roxmltree::Document, name: &str) -> Option<String> {
    doc.descendants().find(|n| n.tag_name().name() == name).and_then(|n| n.text()).map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

fn hex(v: &str) -> Option<u32> {
    u32::from_str_radix(v.trim(), 16).ok().filter(|_| v.trim().len() == 6)
}

/// Today's date and time from the system clock (UTC shifted by `offset_minutes`); the epoch where there is none
/// (the browser passes its date).
fn now(offset_minutes: i32) -> ((i32, u8, u8), (u8, u8)) {
    #[cfg(not(target_arch = "wasm32"))]
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    #[cfg(target_arch = "wasm32")]
    let secs = 0i64;
    clock(secs + i64::from(offset_minutes) * 60)
}

/// Date and time of a count of seconds since 1970-01-01T00:00.
fn clock(secs: i64) -> ((i32, u8, u8), (u8, u8)) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    (civil(days), ((rem / 3600) as u8, (rem % 3600 / 60) as u8))
}

/// Year, month and day of a day count since 1970-01-01 (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y as i32, m, d)
}

impl Meta {
    pub fn new(state: &State, options: &PdfOptions) -> Meta {
        let (today, time) = now(options.utc_offset_minutes.unwrap_or(0));
        let mut meta = Meta {
            title: String::new(),
            author: String::new(),
            subject: String::new(),
            file_name: options.file_name.clone().unwrap_or_default(),
            date: options.date.unwrap_or(today),
            time: options.time.unwrap_or(if options.date.is_some() { (0, 0) } else { time }),
            language: String::new(),
            theme: HashMap::new(),
            lists: HashMap::new(),
        };
        // Title, author and subject: Word core properties, OpenDocument meta.xml, EPUB package metadata.
        for part in ["docProps/core.xml", "meta.xml"] {
            if let Some(text) = xml(state, part) {
                if let Ok(doc) = roxmltree::Document::parse(&text) {
                    meta.title = text_of(&doc, "title").unwrap_or_default();
                    meta.subject = text_of(&doc, "subject").unwrap_or_default();
                    meta.author = text_of(&doc, "creator").or_else(|| text_of(&doc, "initial-creator")).unwrap_or_default();
                    if let Some(language) = text_of(&doc, "language") {
                        meta.language = language;
                    }
                }
            }
        }
        if let Some(epub) = &state.epub_metadata {
            meta.title = epub.title.clone();
            meta.author = epub.creator.clone().unwrap_or_default();
            meta.language = epub.language.clone();
        }
        if meta.title.is_empty() {
            meta.title = options.title.clone().unwrap_or_default();
        }
        if let Some(author) = &options.author {
            meta.author = author.clone();
        }
        if meta.file_name.is_empty() {
            meta.file_name = options.title.clone().unwrap_or_default();
        }
        meta.read_language(state);
        meta.read_theme(state);
        meta.read_numbering(state);
        meta.read_list_styles(state);
        meta
    }

    fn read_language(&mut self, state: &State) {
        if let Some(text) = xml(state, "word/styles.xml") {
            if let Ok(doc) = roxmltree::Document::parse(&text) {
                let lang = doc
                    .descendants()
                    .find(|n| n.has_tag_name((W, "rPrDefault")))
                    .and_then(|d| d.descendants().find(|n| n.has_tag_name((W, "lang"))))
                    .and_then(|n| n.attribute((W, "val")));
                if let Some(lang) = lang {
                    self.language = lang.to_owned();
                }
            }
        }
        if self.language.is_empty() {
            if let Some(text) = xml(state, "styles.xml") {
                if let Ok(doc) = roxmltree::Document::parse(&text) {
                    let props = doc.descendants().find(|n| n.tag_name().name() == "default-style" && n.attribute(("urn:oasis:names:tc:opendocument:xmlns:style:1.0", "family")) == Some("paragraph"));
                    let attr = |name: &str| {
                        props
                            .and_then(|p| p.descendants().find(|n| n.tag_name().name() == "text-properties"))
                            .and_then(|t| t.attribute(("urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0", name)))
                            .filter(|v| *v != "none")
                    };
                    if let Some(language) = attr("language") {
                        self.language = match attr("country") {
                            Some(country) => format!("{language}-{country}"),
                            None => language.to_owned(),
                        };
                    }
                }
            }
        }
    }

    fn read_theme(&mut self, state: &State) {
        let Some(name) = state.docx_parts.keys().find(|k| k.starts_with("word/theme/") && k.ends_with(".xml")).cloned() else { return };
        let Some(text) = xml(state, &name) else { return };
        let Ok(doc) = roxmltree::Document::parse(&text) else { return };
        let Some(scheme) = doc.descendants().find(|n| n.has_tag_name((A, "clrScheme"))) else { return };
        for slot in scheme.children().filter(|n| n.is_element()) {
            let value = slot.children().filter(|n| n.is_element()).find_map(|c| match c.tag_name().name() {
                "srgbClr" => c.attribute("val").and_then(hex),
                "sysClr" => c.attribute("lastClr").and_then(hex),
                _ => None,
            });
            if let Some(value) = value {
                self.theme.insert(slot.tag_name().name().to_owned(), value);
            }
        }
    }

    /// The colour of a run: its Word theme colour with tint or shade when the theme defines it, else its own.
    pub fn colour(&self, style: &TextStyle) -> Option<u32> {
        let theme = style.theme_color.as_deref().and_then(|name| {
            let slot = match name {
                "dark1" | "text1" | "tx1" => "dk1",
                "light1" | "background1" | "bg1" => "lt1",
                "dark2" | "text2" | "tx2" => "dk2",
                "light2" | "background2" | "bg2" => "lt2",
                "hyperlink" => "hlink",
                "followedHyperlink" => "folHlink",
                other => other,
            };
            self.theme.get(slot).copied()
        });
        let Some(base) = theme else { return style.color };
        let factor = |v: &Option<String>| v.as_deref().and_then(|v| u8::from_str_radix(v.trim(), 16).ok()).map(|v| f64::from(v) / 255.0);
        let channel = |shift: u32| {
            let mut c = f64::from((base >> shift) & 0xFF);
            if let Some(t) = factor(&style.theme_tint) {
                c = c * t + 255.0 * (1.0 - t);
            }
            if let Some(s) = factor(&style.theme_shade) {
                c *= s;
            }
            (c.round().clamp(0.0, 255.0) as u32) << shift
        };
        Some(channel(16) | channel(8) | channel(0))
    }

    fn read_numbering(&mut self, state: &State) {
        let Some(text) = xml(state, "word/numbering.xml") else { return };
        let Ok(doc) = roxmltree::Document::parse(&text) else { return };
        let val = |n: roxmltree::Node, name: &str| n.children().find(|c| c.has_tag_name((W, name))).and_then(|c| c.attribute((W, "val")).map(str::to_owned));
        let mut abstracts: HashMap<u64, HashMap<u8, Level>> = HashMap::new();
        for a in doc.descendants().filter(|n| n.has_tag_name((W, "abstractNum"))) {
            let Some(id) = a.attribute((W, "abstractNumId")).and_then(|v| v.parse().ok()) else { continue };
            let mut levels = HashMap::new();
            for lvl in a.children().filter(|n| n.has_tag_name((W, "lvl"))) {
                let Some(level) = lvl.attribute((W, "ilvl")).and_then(|v| v.parse::<u8>().ok()) else { continue };
                let format = NumberFormat::named(val(lvl, "numFmt").as_deref().unwrap_or("decimal"));
                let text = val(lvl, "lvlText").unwrap_or_else(|| if format == NumberFormat::Bullet { "•".into() } else { format!("%{}.", level + 1) });
                let start = val(lvl, "start").and_then(|v| v.parse().ok()).unwrap_or(1);
                let restart = val(lvl, "lvlRestart").and_then(|v| v.parse().ok());
                levels.insert(level, Level { format, text, start, restart });
            }
            abstracts.insert(id, levels);
        }
        for n in doc.descendants().filter(|n| n.has_tag_name((W, "num"))) {
            let Some(id) = n.attribute((W, "numId")).and_then(|v| v.parse().ok()) else { continue };
            let Some(abstract_id) = val(n, "abstractNumId").and_then(|v| v.parse().ok()) else { continue };
            let mut list = WordList { abstract_id, levels: abstracts.get(&abstract_id).cloned().unwrap_or_default(), starts: HashMap::new() };
            for o in n.children().filter(|c| c.has_tag_name((W, "lvlOverride"))) {
                let Some(level) = o.attribute((W, "ilvl")).and_then(|v| v.parse::<u8>().ok()) else { continue };
                if let Some(start) = val(o, "startOverride").and_then(|v| v.parse().ok()) {
                    list.starts.insert(level, start);
                }
            }
            self.lists.insert(id, list);
        }
    }

    /// List formats of OpenDocument list styles and RTF list tables (`State::layout.list_styles`); Word lists keep
    /// those of `word/numbering.xml`.
    fn read_list_styles(&mut self, state: &State) {
        for (id, style) in &state.layout.list_styles {
            if self.lists.contains_key(id) {
                continue;
            }
            let levels = style
                .levels
                .iter()
                .map(|(level, l)| {
                    let format = NumberFormat::named(&l.format);
                    (*level, Level { format, text: l.text.clone(), start: l.start as usize, restart: None })
                })
                .collect();
            // Lists of one name count on together, others on their own; a bit Word abstract numbering ids never
            // have keeps the counters apart from Word lists.
            let group = style.name.as_deref().map_or(*id, |name| {
                name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)) & !(3 << 62)
            });
            let starts = if style.restart { style.levels.iter().map(|(l, v)| (*l, v.start as usize)).collect() } else { HashMap::new() };
            self.lists.insert(*id, WordList { abstract_id: group | 1 << 62, levels, starts });
        }
    }

    /// The text of a DATE or TIME field with an optional Word picture (`\@ "dd.MM.yyyy"`).
    pub fn date_text(&self, instruction: &str) -> String {
        let picture = instruction.split_once("\\@").map(|(_, p)| p.trim().trim_matches('"').to_owned());
        let time = instruction.trim_start().to_ascii_uppercase().starts_with("TIME");
        let picture = picture.unwrap_or_else(|| if time { self.time_picture() } else { self.date_picture() }.to_owned());
        self.format_date(&picture)
    }

    fn lang(&self) -> String {
        self.language.to_ascii_lowercase().replace('_', "-")
    }

    /// The short date of the document's language.
    fn date_picture(&self) -> &'static str {
        let lang = self.lang();
        let primary = lang.split('-').next().unwrap_or("");
        match primary {
            "" => "yyyy-MM-dd",
            "en" if lang == "en-us" || lang == "en" => "M/d/yyyy",
            "en" => "dd/MM/yyyy",
            "ru" | "de" | "uk" | "pl" | "cs" | "fi" | "nb" | "no" | "da" | "tr" | "ro" | "sk" | "be" | "kk" => "dd.MM.yyyy",
            "fr" | "es" | "it" | "pt" | "el" | "vi" | "id" | "ms" | "ar" | "he" | "th" => "dd/MM/yyyy",
            "nl" => "d-M-yyyy",
            "hu" => "yyyy. MM. dd.",
            "ja" | "zh" => "yyyy/MM/dd",
            "ko" => "yyyy. M. d.",
            "sv" | "lt" => "yyyy-MM-dd",
            _ => "yyyy-MM-dd",
        }
    }

    fn time_picture(&self) -> &'static str {
        let lang = self.lang();
        if lang == "en-us" || lang == "en" {
            "h:mm am/pm"
        } else {
            "HH:mm"
        }
    }

    fn format_date(&self, picture: &str) -> String {
        const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
        let (y, m, d) = self.date;
        let (hour, minute) = self.time;
        let chars: Vec<char> = picture.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '\'' {
                // Quoted literal text.
                i += 1;
                while i < chars.len() && chars[i] != '\'' {
                    out.push(chars[i]);
                    i += 1;
                }
                i += 1;
                continue;
            }
            let rest: String = chars[i..].iter().collect();
            if rest.to_ascii_lowercase().starts_with("am/pm") {
                out.push_str(if hour < 12 { "AM" } else { "PM" });
                i += 5;
                continue;
            }
            let run = chars[i..].iter().take_while(|x| **x == c).count();
            let field = match c {
                'y' | 'Y' => Some(if run <= 2 { format!("{:02}", y.rem_euclid(100)) } else { format!("{y:04}") }),
                'M' => Some(match run {
                    1 => m.to_string(),
                    2 => format!("{m:02}"),
                    3 => MONTHS[usize::from(m.clamp(1, 12)) - 1][..3].to_owned(),
                    _ => MONTHS[usize::from(m.clamp(1, 12)) - 1].to_owned(),
                }),
                'd' | 'D' => Some(if run == 1 { d.to_string() } else { format!("{d:02}") }),
                'H' => Some(if run == 1 { hour.to_string() } else { format!("{hour:02}") }),
                'h' => {
                    let h = if hour % 12 == 0 { 12 } else { hour % 12 };
                    Some(if run == 1 { h.to_string() } else { format!("{h:02}") })
                }
                'm' => Some(if run == 1 { minute.to_string() } else { format!("{minute:02}") }),
                _ => None,
            };
            match field {
                Some(text) => {
                    out.push_str(&text);
                    i += run;
                }
                None => {
                    out.push(c);
                    i += 1;
                }
            }
        }
        out
    }

    /// The value of a Word field instruction ("TITLE", "AUTHOR", "FILENAME", "DATE \@ …", "PAGE").
    pub fn field(&self, instruction: &str) -> Option<FieldValue> {
        let name = instruction.split_whitespace().next()?.to_ascii_uppercase();
        Some(match name.as_str() {
            "PAGE" => FieldValue::Page,
            "NUMPAGES" | "SECTIONPAGES" => FieldValue::Pages,
            "TITLE" => FieldValue::Text(self.title.clone()),
            "AUTHOR" | "USERNAME" | "LASTSAVEDBY" => FieldValue::Text(self.author.clone()),
            "SUBJECT" => FieldValue::Text(self.subject.clone()),
            "FILENAME" => {
                let path = instruction.to_ascii_lowercase().contains("\\p");
                let name = if path { self.file_name.clone() } else { self.file_name.rsplit(['/', '\\']).next().unwrap_or("").to_owned() };
                FieldValue::Text(name)
            }
            "DATE" | "TIME" | "PRINTDATE" | "CREATEDATE" | "SAVEDATE" => FieldValue::Text(self.date_text(instruction)),
            _ => return None,
        })
    }
}

// MARK: - Lists

fn roman(mut n: usize) -> String {
    if n == 0 || n >= 4000 {
        return n.to_string();
    }
    let table = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
    let mut out = String::new();
    for (v, s) in table {
        while n >= v {
            out.push_str(s);
            n -= v;
        }
    }
    out
}

/// a … z, aa … zz, aaa … (Word's letter numbering repeats the letter).
fn letters(n: usize) -> String {
    if n == 0 {
        return "0".into();
    }
    let letter = (b'a' + ((n - 1) % 26) as u8) as char;
    std::iter::repeat_n(letter, (n - 1) / 26 + 1).collect()
}

fn number(format: NumberFormat, n: usize) -> String {
    match format {
        NumberFormat::Decimal => n.to_string(),
        NumberFormat::DecimalZero => format!("{n:02}"),
        NumberFormat::LowerLetter => letters(n),
        NumberFormat::UpperLetter => letters(n).to_uppercase(),
        NumberFormat::LowerRoman => roman(n),
        NumberFormat::UpperRoman => roman(n).to_uppercase(),
        NumberFormat::Bullet | NumberFormat::None => String::new(),
    }
}

/// Word's symbol-font bullets in the Private Use Area, as the Unicode characters they show.
fn bullet_char(text: &str) -> String {
    let mapped: String = text
        .chars()
        .map(|c| match c as u32 {
            0xF0B7 | 0xF06C => '•',
            0xF0A7 | 0xF06E => '▪',
            0xF0D8 => '➢',
            0xF0FC => '✓',
            0xF076 => '❖',
            0xF0A8 => '□',
            _ if c == 'o' => '◦',
            _ => c,
        })
        .collect();
    let mapped = mapped.trim().to_owned();
    if mapped.is_empty() || !mapped.chars().all(printable) {
        "•".into()
    } else {
        mapped
    }
}

/// Whether some font (the bundled one, a registered one or a system fallback) draws `c`.
pub(crate) fn printable(c: char) -> bool {
    fonts::covered(c) || fonts::fallback(c, fonts::Han::Chinese).is_some()
}

fn default_bullet(level: u8) -> String {
    let mark = ['•', '◦', '▪'][usize::from(level % 3)];
    if printable(mark) { mark } else { '•' }.to_string()
}

/// List counters of one flow (the body, notes or a header).
#[derive(Default)]
pub(crate) struct ListCounters {
    /// Counters by (counter key, level); Word lists count by abstract numbering so list instances that share one
    /// continue each other.
    counts: HashMap<(u64, u8), usize>,
    /// Word list instances seen (their start overrides apply on first use).
    seen: BTreeSet<u64>,
}

impl ListCounters {
    /// The marker of the next item of a list: "3.", "b)", "1.2.", "iv." or a bullet.
    pub fn marker(&mut self, meta: &Meta, list: &ListMarker) -> String {
        if let Some(word) = meta.lists.get(&list.id) {
            return self.word_marker(word, list);
        }
        if list.numbered {
            let key = (list.id, list.level);
            self.counts.retain(|(id, l), _| *id != list.id || *l <= list.level);
            let n = self.counts.entry(key).or_default();
            *n += 1;
            format!("{n}.")
        } else {
            self.counts.retain(|(id, l), _| *id != list.id || *l <= list.level);
            default_bullet(list.level)
        }
    }

    fn word_marker(&mut self, word: &WordList, list: &ListMarker) -> String {
        // Counters are shared by every instance of the abstract list; the high bit keeps them apart from other ids.
        let key = word.abstract_id | 1 << 63;
        let level = list.level;
        let start_of = |l: u8| word.starts.get(&l).copied().or_else(|| word.levels.get(&l).map(|v| v.start)).unwrap_or(1);
        if self.seen.insert(list.id) && !word.starts.is_empty() {
            // A restarted instance: its overridden levels begin again.
            for (l, _) in &word.starts {
                self.counts.remove(&(key, *l));
            }
        }
        // Deeper levels restart after this one (unless their lvlRestart says otherwise).
        let deeper: Vec<u8> = self.counts.keys().filter(|(k, l)| *k == key && *l > level).map(|(_, l)| *l).collect();
        for l in deeper {
            let restart = word.levels.get(&l).and_then(|v| v.restart);
            if restart != Some(0) && restart.is_none_or(|r| level < r) {
                self.counts.remove(&(key, l));
            }
        }
        let Some(spec) = word.levels.get(&level).cloned() else {
            return if list.numbered { format!("{}.", self.bump(key, level, 1)) } else { default_bullet(level) };
        };
        if spec.format == NumberFormat::Bullet {
            return bullet_char(&spec.text);
        }
        let n = self.bump(key, level, start_of(level));
        let mut out = String::new();
        let mut chars = spec.text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '%' {
                if let Some(d) = chars.peek().and_then(|d| d.to_digit(10)) {
                    chars.next();
                    let l = (d as u8).saturating_sub(1);
                    let value = if l == level { n } else { self.counts.get(&(key, l)).copied().unwrap_or_else(|| start_of(l)) };
                    let format = word.levels.get(&l).map_or(NumberFormat::Decimal, |v| v.format);
                    // A bullet level inside a multi-level number shows as a decimal.
                    let format = if format == NumberFormat::Bullet { NumberFormat::Decimal } else { format };
                    out.push_str(&number(if l == level { spec.format } else { format }, value));
                    continue;
                }
            }
            out.push(c);
        }
        out
    }

    fn bump(&mut self, key: u64, level: u8, start: usize) -> usize {
        let n = self.counts.entry((key, level)).or_insert(start.saturating_sub(1));
        *n += 1;
        *n
    }
}

// MARK: - Font needs

/// A font family a document uses.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FamilyNeed {
    /// The name the document gives.
    pub name: String,
    /// The library font that stands in for it (fonts42 catalogue id), if any.
    pub substitute: Option<String>,
    /// The library font's display name.
    pub substitute_name: Option<String>,
    pub bold: bool,
    pub italic: bool,
    /// The family (or its substitute) is already registered or installed.
    pub available: bool,
}

/// A writing system a document uses whose letters no registered font covers.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScriptNeed {
    /// Script id as in LBL42 (`arabic`, `cjk`, `hebrew`, `emoji`, …).
    pub id: String,
    pub name: String,
    /// The file in the web app's `fonts/scripts/` folder that covers it (empty when none is published).
    pub web: String,
    pub available: bool,
}

/// The fonts a document needs to print as written.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FontNeeds {
    pub families: Vec<FamilyNeed>,
    pub scripts: Vec<ScriptNeed>,
}

fn paragraphs(blocks: &[Block], out: &mut Vec<Paragraph>) {
    for block in blocks {
        match block {
            Block::Paragraph(p) => out.push(p.clone()),
            Block::Table(t) => {
                for row in &t.rows {
                    for cell in row {
                        out.extend(cell.paragraphs.iter().cloned());
                    }
                }
            }
            _ => {}
        }
    }
}

/// The families and scripts a document state uses and whether fonts for them are registered. On the web, fetch the
/// missing ones from the app's own font folders and pass them to [`fonts::register_font`] before printing.
pub fn font_needs(state: &State) -> FontNeeds {
    let mut paras = Vec::new();
    paragraphs(&state.blocks, &mut paras);
    for section in &state.sections {
        paras.extend(section.header.iter().cloned());
        paras.extend(section.footer.iter().cloned());
    }
    for note in &state.footnotes {
        paras.extend(note.paragraphs.iter().cloned());
    }
    paras.extend(state.layout.paragraphs().cloned());
    let mut families: BTreeMap<String, (bool, bool)> = BTreeMap::new();
    let mut chars = BTreeSet::new();
    for p in &paras {
        for r in &p.runs {
            let entry = families.entry(r.style.font.trim().to_owned()).or_default();
            entry.0 |= r.style.bold;
            entry.1 |= r.style.italic;
            chars.extend(r.text.chars().filter(|c| !c.is_whitespace() && !c.is_control()));
        }
    }
    let mut needs = FontNeeds::default();
    for (name, (bold, italic)) in families {
        if name.is_empty() {
            continue;
        }
        let substitute = fonts42::resolve(&name).map(|(f, _)| f);
        let available = if cfg!(target_arch = "wasm32") { fonts::family_registered(&name) } else { fonts::family_available(&name, false, false) };
        needs.families.push(FamilyNeed {
            name,
            substitute: substitute.map(|f| f.id.clone()),
            substitute_name: substitute.map(|f| f.name.clone()),
            bold,
            italic,
            available,
        });
    }
    let mut scripts: BTreeMap<&'static str, (&'static fonts::Script, bool)> = BTreeMap::new();
    for c in chars {
        let Some(script) = fonts::script_of(c) else { continue };
        let covered = if cfg!(target_arch = "wasm32") { fonts::covered_without_system(c) } else { fonts::covered(c) || fonts::fallback(c, fonts::Han::Chinese).is_some() };
        let entry = scripts.entry(script.id).or_insert((script, true));
        entry.1 &= covered;
    }
    let mut list: Vec<_> = scripts.into_values().collect();
    list.sort_by_key(|(s, _)| fonts::SCRIPTS.iter().position(|x| x.id == s.id));
    needs.scripts = list.into_iter().map(|(s, available)| ScriptNeed { id: s.id.into(), name: s.name.into(), web: s.web.into(), available }).collect();
    needs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_times_shift_by_the_local_zone() {
        assert_eq!(clock(0), ((1970, 1, 1), (0, 0)));
        // 2026-12-31T23:30Z is already the new year an hour east of UTC, and still 2026 five hours west of it.
        let secs = 1_798_759_800;
        assert_eq!(clock(secs), ((2026, 12, 31), (23, 30)));
        assert_eq!(clock(secs + 60 * 60), ((2027, 1, 1), (0, 30)));
        assert_eq!(clock(secs - 5 * 60 * 60), ((2026, 12, 31), (18, 30)));
        // Fields without a given time use the system clock in the given zone.
        let utc = Meta::new(&State::default(), &PdfOptions::default().with_utc_offset(0));
        let east = Meta::new(&State::default(), &PdfOptions::default().with_utc_offset(10 * 60));
        let minutes = |t: (u8, u8)| i32::from(t.0) * 60 + i32::from(t.1);
        let shift = (minutes(east.time) - minutes(utc.time)).rem_euclid(24 * 60);
        assert!((599..=601).contains(&shift), "{:?} {:?}", utc.time, east.time);
    }

    #[test]
    fn local_now_comes_from_the_operating_system() {
        use chrono::{Datelike, Offset, Timelike};
        let options = PdfOptions::default().with_now_local();
        let now = chrono::Local::now();
        let (y, m, d) = options.date.expect("a date");
        let (hour, minute) = options.time.expect("a time");
        assert_eq!(options.utc_offset_minutes, Some(now.offset().fix().local_minus_utc() / 60));
        let given = chrono::NaiveDate::from_ymd_opt(y, m.into(), d.into()).unwrap().and_hms_opt(hour.into(), minute.into(), 0).unwrap();
        let drift = (now.naive_local() - given).num_seconds();
        assert!((0..=120).contains(&drift), "{given} vs {now}");
        let _ = (now.year(), now.hour());
        let meta = Meta::new(&State::default(), &options);
        assert_eq!((meta.date, meta.time), ((y, m, d), (hour, minute)));
    }

    #[test]
    fn dates_follow_the_language_and_pictures() {
        let mut meta = Meta::new(&State::default(), &PdfOptions::default().with_date(2026, 3, 7));
        meta.language = "ru-RU".into();
        assert_eq!(meta.date_text("DATE"), "07.03.2026");
        meta.language = "en-US".into();
        assert_eq!(meta.date_text("DATE"), "3/7/2026");
        assert_eq!(meta.date_text("DATE \\@ \"d MMMM yyyy\""), "7 March 2026");
        meta.language = "ja-JP".into();
        assert_eq!(meta.date_text("DATE"), "2026/03/07");
        assert_eq!(civil(20_000), (2024, 10, 4));
    }

    #[test]
    fn numbers_in_every_format() {
        assert_eq!(roman(1994), "mcmxciv");
        assert_eq!(letters(27), "aa");
        assert_eq!(number(NumberFormat::UpperRoman, 4), "IV");
        assert_eq!(number(NumberFormat::UpperLetter, 3), "C");
    }
}
