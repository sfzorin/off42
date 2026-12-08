use super::layout::{self, Item, Para, Piece, Span};
use super::*;
use crate::rich::{
    Alignment, Cell, Field, FieldKind, Footnote, ListMarker, PageSettings, ParagraphStyle, Position, Run, Section, Table, TextStyle,
};

fn run(text: &str) -> Run {
    Run { text: text.into(), style: TextStyle::default(), link: None }
}

fn styled(text: &str, f: impl FnOnce(&mut TextStyle)) -> Run {
    let mut r = run(text);
    f(&mut r.style);
    r
}

fn paragraph(id: u64, runs: Vec<Run>) -> Paragraph {
    Paragraph { id, style: ParagraphStyle::default(), runs }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

const LETTER: (u32, u32) = (12240, 15840);

/// A Letter-size report with a header, a "Page N of M" footer, a heading, styled and Cyrillic text, lists, a shaded
/// table, a picture and enough paragraphs for several pages; the last paragraph starts a new page.
fn report() -> State {
    let mut s = State::default();
    let mut id = 100u64;
    let mut next = || {
        id += 1;
        id
    };
    let mut blocks = Vec::new();
    let mut heading = paragraph(next(), vec![styled("Quarterly report", |t| {
        t.bold = true;
        t.size_half_points = 32;
    })]);
    heading.style.outline_level = Some(0);
    blocks.push(Block::Paragraph(heading));
    blocks.push(Block::Paragraph(paragraph(
        next(),
        vec![
            run("Plain text, "),
            styled("bold", |t| t.bold = true),
            run(", "),
            styled("italic", |t| t.italic = true),
            run(", "),
            styled("underlined", |t| t.underline = true),
            run(" and "),
            styled("red", |t| t.color = Some(0xCC0000)),
            run(". Привет, мир: русский текст."),
        ],
    )));
    for (k, text) in ["First bullet", "Second bullet"].iter().enumerate() {
        let mut p = paragraph(next(), vec![run(text)]);
        p.style.list = Some(ListMarker { id: 7, level: 0, numbered: false });
        let _ = k;
        blocks.push(Block::Paragraph(p));
    }
    for text in ["Step one", "Step two", "Step three"] {
        let mut p = paragraph(next(), vec![run(text)]);
        p.style.list = Some(ListMarker { id: 8, level: 0, numbered: true });
        blocks.push(Block::Paragraph(p));
    }
    let cell = |id: u64, text: &str, fill: Option<u32>| Cell {
        paragraphs: vec![paragraph(id, vec![run(text)])],
        row_span: 1,
        col_span: 1,
        border: None,
        fill,
    };
    blocks.push(Block::Table(Table {
        id: next(),
        rows: vec![
            vec![cell(next(), "Region", Some(0xDDEEFF)), cell(next(), "Sales", Some(0xDDEEFF))],
            vec![cell(next(), "North", None), cell(next(), "Север 42", None)],
        ],
        column_widths_twips: vec![2880, 2880],
    }));
    blocks.push(Block::Image(crate::rich::Image {
        id: next(),
        mime: "image/png".into(),
        data: png(40, 20),
        width_twips: 2400,
        height_twips: 1200,
        alt: String::new(),
    }));
    for k in 1..=60 {
        blocks.push(Block::Paragraph(paragraph(
            next(),
            vec![run(&format!("Body paragraph {k} carries enough words to wrap across the measure of a Letter page."))],
        )));
    }
    let mut last = paragraph(next(), vec![run("Closing page")]);
    last.style.page_break_before = true;
    blocks.push(Block::Paragraph(last));
    s.blocks = blocks;
    let header_id = next();
    let footer_id = next();
    let mut footer = paragraph(footer_id, vec![run("Page  of ")]);
    footer.style.alignment = Alignment::Center;
    s.fields = vec![
        Field { id: next(), at: Position { paragraph: footer_id, offset: 5 }, kind: FieldKind::PageNumber },
        Field { id: next(), at: Position { paragraph: footer_id, offset: 9 }, kind: FieldKind::PageCount },
    ];
    s.sections = vec![Section {
        start_block: 0,
        page: PageSettings {
            width_twips: LETTER.0,
            height_twips: LETTER.1,
            margin_left: 1080,
            margin_right: 1080,
            margin_top: 1440,
            margin_bottom: 1440,
            ..PageSettings::default()
        },
        header: vec![paragraph(header_id, vec![run("Report header")])],
        footer: vec![footer],
    }];
    s.next_id = next();
    s
}

fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Text without white space: extractors insert spaces between separately drawn runs.
fn squash(text: &str) -> String {
    text.split_whitespace().collect()
}

struct Written {
    doc: lopdf::Document,
}

impl Written {
    fn new(bytes: &[u8]) -> Written {
        assert!(bytes.starts_with(b"%PDF-"));
        Written { doc: lopdf::Document::load_mem(bytes).expect("a parsable PDF") }
    }
    fn pages(&self) -> usize {
        self.doc.get_pages().len()
    }
    fn text(&self, page: u32) -> String {
        words(&self.doc.extract_text(&[page]).unwrap())
    }
    fn media_box(&self, page: u32) -> Vec<f32> {
        let id = self.doc.get_pages()[&page];
        let dict = self.doc.get_dictionary(id).unwrap();
        dict.get(b"MediaBox").unwrap().as_array().unwrap().iter().map(|v| v.as_float().unwrap()).collect()
    }
    fn embedded_font_programs(&self) -> usize {
        self.doc
            .objects
            .values()
            .filter_map(|o| o.as_dict().ok())
            .filter(|d| d.get(b"Type").and_then(|t| t.as_name()).ok() == Some(b"FontDescriptor".as_slice()))
            .filter(|d| d.get(b"FontFile2").is_ok())
            .count()
    }
    /// Picture XObjects, not counting the transparency masks of pictures with alpha.
    fn images(&self) -> usize {
        let images: Vec<_> = self
            .doc
            .objects
            .iter()
            .filter_map(|(id, o)| o.as_stream().ok().map(|s| (*id, s)))
            .filter(|(_, s)| s.dict.get(b"Subtype").and_then(|t| t.as_name()).ok() == Some(b"Image".as_slice()))
            .collect();
        let masks: Vec<_> = images.iter().filter_map(|(_, s)| s.dict.get(b"SMask").and_then(|m| m.as_reference()).ok()).collect();
        images.iter().filter(|(id, _)| !masks.contains(id)).count()
    }
}

fn check_report(bytes: &[u8], format: Format) {
    let decoded = RichDocument::decode(bytes, format).unwrap();
    let expected = decoded.page_count().unwrap();
    let pdf = Written::new(&decoded.pdf(&PdfOptions::titled("Отчёт")).unwrap());
    assert_eq!(pdf.pages(), expected, "{format:?}: PDF pages = print layout pages");
    assert!(expected >= 3, "{format:?}: {expected} pages");
    for page in 1..=expected as u32 {
        assert_eq!(pdf.media_box(page), vec![0.0, 0.0, 612.0, 792.0], "{format:?}: Letter page setup");
    }
    // Copied text reads as printed: one line per text object, spaces between runs and table cells.
    let spaced = pdf.text(1);
    for phrase in ["Plain text, bold, italic, underlined and red. Привет, мир: русский текст.", "Region Sales", "North Север 42", &format!("Page 1 of {expected}")] {
        assert!(spaced.contains(phrase), "{format:?}: {phrase:?} in {spaced}");
    }
    let first = squash(&pdf.text(1));
    let order = ["Quarterly report", "Plain text, bold, italic, underlined and red.", "Привет, мир: русский текст.", "First bullet", "Step one", "Region", "Север 42", "Body paragraph 1 "];
    let mut at = 0;
    for needle in order.map(squash) {
        let found = first[at..].find(&needle).unwrap_or_else(|| panic!("{format:?}: {needle:?} after {at} in {first}"));
        at += found + needle.len();
    }
    assert!(first.contains("Reportheader"), "{format:?} header: {first}");
    assert!(first.contains(&format!("Page1of{expected}")), "{format:?} footer: {first}");
    // Every body paragraph is printed once, in order, across the pages.
    let all: String = (1..=expected as u32).map(|p| squash(&pdf.text(p))).collect();
    let mut at = 0;
    for k in 1..=60 {
        let needle = format!("Bodyparagraph{k}carries");
        let found = all[at..].find(&needle).unwrap_or_else(|| panic!("{format:?}: paragraph {k}"));
        at += found + needle.len();
    }
    let last = squash(&pdf.text(expected as u32));
    assert!(last.contains("Closingpage") && !last.contains("Bodyparagraph"), "{format:?}: page break before: {last}");
    assert!(last.contains(&format!("Page{expected}of{expected}")), "{format:?}: {last}");
    assert!(pdf.embedded_font_programs() >= 1, "{format:?}: the body font is embedded");
    assert!(pdf.images() >= 1, "{format:?}: the picture is in the PDF");
    let info = pdf.doc.trailer.get(b"Info").and_then(|r| r.as_reference()).unwrap();
    let title = pdf.doc.get_dictionary(info).unwrap().get(b"Title").unwrap().as_str().unwrap().to_vec();
    assert_eq!(&title[..2], &[0xFE, 0xFF], "a Unicode title");
}

#[test]
fn word_opendocument_rtf_and_project_files_print_to_pdf() {
    let state = report();
    for format in [Format::Docx, Format::Odt, Format::Rtf, Format::Project] {
        let bytes = RichDocument::encode_snapshot(state.clone(), format).unwrap_or_else(|e| panic!("{format:?}: {e}"));
        check_report(&bytes, format);
        // The bytes-in entry point gives the same pages.
        let direct = Written::new(&document_pdf(&bytes, format, &PdfOptions::default()).unwrap());
        assert_eq!(direct.pages(), RichDocument::decode(&bytes, format).unwrap().page_count().unwrap());
    }
}

#[test]
fn the_edited_state_prints_without_saving() {
    let mut doc = RichDocument::new();
    doc.transact(|s| {
        *s = report();
        Ok(())
    })
    .unwrap();
    let before = doc.page_count().unwrap();
    doc.transact(|s| {
        if let Block::Paragraph(p) = &mut s.blocks[1] {
            p.runs.push(run(" Edited sentence."));
        }
        Ok(())
    })
    .unwrap();
    let pdf = Written::new(&doc.pdf(&PdfOptions::default()).unwrap());
    assert_eq!(pdf.pages(), before);
    assert!(pdf.text(1).contains("русский текст. Edited sentence."), "{}", pdf.text(1));
    assert!(doc.is_dirty(), "printing does not save");
}

#[test]
fn a_new_document_prints_one_blank_a4_page() {
    let doc = RichDocument::new();
    let pdf = Written::new(&doc.pdf(&PdfOptions::default()).unwrap());
    assert_eq!(pdf.pages(), 1);
    let mb = pdf.media_box(1);
    assert!((mb[2] - 595.3).abs() < 0.1 && (mb[3] - 841.9).abs() < 0.1, "{mb:?}");
}

#[test]
fn real_word_and_rtf_fixtures_print() {
    let docx = include_bytes!("../../../fixtures/python-docx-single-column.docx");
    let doc = RichDocument::decode(docx, Format::Docx).unwrap();
    let page = doc.state().sections[0].page.clone();
    let pdf = Written::new(&doc.pdf(&PdfOptions::default()).unwrap());
    assert_eq!(pdf.pages(), doc.page_count().unwrap());
    let mb = pdf.media_box(1);
    assert!((f64::from(mb[2]) - f64::from(page.width_twips) / 20.0).abs() < 0.01, "{mb:?} vs {page:?}");
    assert!((f64::from(mb[3]) - f64::from(page.height_twips) / 20.0).abs() < 0.01, "{mb:?} vs {page:?}");
    let text = words(&doc.editor_text().unwrap());
    let printed: String = (1..=pdf.pages() as u32).map(|p| pdf.text(p)).collect::<Vec<_>>().join(" ");
    let probe: String = text.split(' ').take(4).collect::<Vec<_>>().join(" ");
    assert!(printed.contains(&probe), "{probe:?} in {printed}");

    // DOC42's own format with a picture, and the same document as Word, OpenDocument and RTF files.
    let project = include_bytes!("../../../fixtures/native-rich-edit-picture.doc42");
    let doc = RichDocument::decode(project, Format::Project).unwrap();
    assert!(doc.state().blocks.iter().any(|b| matches!(b, Block::Image(_))), "the fixture has a picture");
    let pdf = Written::new(&doc.pdf(&PdfOptions::default()).unwrap());
    assert_eq!(pdf.pages(), doc.page_count().unwrap());
    assert!(pdf.images() >= 1);
    for format in [Format::Docx, Format::Odt, Format::Rtf] {
        let bytes = doc.encode(format).unwrap_or_else(|e| panic!("{format:?}: {e}"));
        let pdf = Written::new(&document_pdf(&bytes, format, &PdfOptions::default()).unwrap());
        assert!(pdf.images() >= 1, "{format:?} keeps the picture in the PDF");
    }
}

#[test]
fn notes_print_at_the_foot_of_their_page_and_endnotes_after_the_body() {
    let mut s = report();
    let target = match &s.blocks[1] {
        Block::Paragraph(p) => p.id,
        _ => unreachable!(),
    };
    s.footnotes = vec![
        Footnote { id: 900, at: Position { paragraph: target, offset: 5 }, paragraphs: vec![paragraph(901, vec![run("A footnote text.")])], endnote: false, citation: None },
        Footnote { id: 902, at: Position { paragraph: target, offset: 10 }, paragraphs: vec![paragraph(903, vec![run("An endnote text.")])], endnote: true, citation: None },
    ];
    let layout = state_layout(&s).unwrap();
    let texts = |page: &layout::Page| page.items.iter().filter_map(|i| if let Item::Text { text, y, .. } = i { Some((text.clone(), *y)) } else { None }).collect::<Vec<_>>();
    let first = texts(&layout.pages[0]);
    let note = first.iter().find(|(t, _)| t.starts_with("footnote")).expect("the footnote is on the page of its reference");
    let body_bottom = first.iter().filter(|(t, _)| t.starts_with("paragraph")).map(|(_, y)| *y).fold(0.0, f64::max);
    assert!(note.1 > body_bottom, "the note sits below the body text");
    let last = texts(layout.pages.last().unwrap());
    assert!(last.iter().any(|(t, _)| t.starts_with("endnote")), "{last:?}");
    let pdf = Written::new(&state_pdf(&s, &PdfOptions::default()).unwrap());
    let squashed: String = pdf.text(1).split_whitespace().collect();
    assert!(squashed.contains("Plain1text1,bold"), "the reference marks follow their words: {squashed}");
}

#[test]
fn tracked_insertions_print_as_accepted() {
    let mut doc = RichDocument::new();
    doc.transact(|s| {
        *s = report();
        s.track_changes = true;
        Ok(())
    })
    .unwrap();
    let pdf = Written::new(&doc.pdf(&PdfOptions::default()).unwrap());
    assert!(pdf.text(1).contains("Quarterly report"));
}

fn para(text: &str) -> Para {
    Para { spans: vec![Span { text: text.into(), ..Span::default() }], size: 12.0, ..Para::default() }
}

fn text_items(page: &layout::Page) -> Vec<(String, f64, f64)> {
    page.items.iter().filter_map(|i| if let Item::Text { text, x, y, .. } = i { Some((text.clone(), *x, *y)) } else { None }).collect()
}

#[test]
fn justified_lines_fill_the_measure_except_the_last() {
    let mut p = para(&"word ".repeat(60));
    p.align = Alignment::Justify;
    let page = PageSettings::default();
    let layout = layout::layout_pieces(vec![Piece::Para(p)], &page);
    let width = f64::from(page.width_twips - page.margin_left - page.margin_right) / 20.0;
    let items = text_items(&layout.pages[0]);
    let m = layout::Metrics::shared();
    let first_line_y = items[0].2;
    let last_on_first = items.iter().filter(|i| (i.2 - first_line_y).abs() < 0.01).last().unwrap();
    let right = last_on_first.1 + m.text(last_on_first.0.trim_end(), layout::Font::default());
    assert!((right - width).abs() < 0.05, "justified to {right} of {width}");
    let last_y = items.last().unwrap().2;
    let last_line: Vec<_> = items.iter().filter(|i| (i.2 - last_y).abs() < 0.01).collect();
    let gap = last_line[1].1 - last_line[0].1;
    assert!((gap - m.text("word ", layout::Font::default())).abs() < 0.01, "the last line keeps normal spacing");
}

#[test]
fn page_setup_columns_tables_and_breaks_follow_the_document() {
    // Two columns: the second column starts at the column width plus the gap.
    let page = PageSettings { columns: 2, column_gap: 720, ..PageSettings::default() };
    let pieces = (0..120).map(|k| Piece::Para(para(&format!("Line {k}")))).collect();
    let layout = layout::layout_pieces(pieces, &page);
    let width = f64::from(page.width_twips - page.margin_left - page.margin_right) / 20.0;
    let column = (width - 36.0) / 2.0;
    let xs: Vec<f64> = text_items(&layout.pages[0]).iter().map(|i| i.1).collect();
    assert!(xs.iter().any(|x| (x - (column + 36.0)).abs() < 0.01), "{xs:?}");
    // A table row taller than a page continues on the next pages instead of running off the sheet.
    let tall = (0..200).map(|k| format!("Cell line {k}\n")).collect::<String>();
    let table = layout::TablePiece {
        widths: vec![200.0, 200.0],
        rows: 1,
        cells: vec![
            layout::CellPiece { row: 0, col: 0, rows: 1, cols: 1, paras: vec![para(&tall)], ..Default::default() },
            layout::CellPiece { row: 0, col: 1, rows: 1, cols: 1, paras: vec![para("Short")], ..Default::default() },
        ],
        header_rows: 0,
    };
    let layout = layout::layout_pieces(vec![Piece::Table(table)], &PageSettings::default());
    assert!(layout.pages.len() >= 3, "{}", layout.pages.len());
    let height = f64::from(PageSettings::default().height_twips - 2880) / 20.0;
    for page in &layout.pages {
        for (_, _, y) in text_items(page) {
            assert!(y < height, "text stays inside the text area");
        }
    }
    // Explicit breaks: form feed in a run and page-break-before.
    let mut next = para("After");
    next.page_break_before = true;
    let layout = layout::layout_pieces(vec![Piece::Para(para("A\u{c}B")), Piece::Para(next)], &PageSettings::default());
    assert_eq!(layout.pages.len(), 3);
}

#[test]
fn keep_with_next_moves_a_heading_to_the_page_of_its_text() {
    let page = PageSettings::default();
    let mut pieces: Vec<Piece> = (0..45).map(|k| Piece::Para(para(&format!("Filler {k}")))).collect();
    let mut heading = para("Heading");
    heading.keep_with_next = true;
    pieces.push(Piece::Para(heading));
    pieces.push(Piece::Para(para("Text under the heading")));
    let layout = layout::layout_pieces(pieces, &page);
    let page_of = |needle: &str| layout.pages.iter().position(|p| text_items(p).iter().any(|i| i.0.starts_with(needle))).unwrap();
    assert_eq!(page_of("Heading"), page_of("Text"), "{} pages", layout.pages.len());
}

/// Writes the report as PDF for a visual check: `DOC42_PDF_SAMPLE=/path/report.pdf cargo test -p doc42-core sample`.
#[test]
fn sample_pdf_for_visual_check() {
    if let Some(path) = std::env::var_os("DOC42_PDF_SAMPLE") {
        let mut s = report();
        let target = match &s.blocks[1] {
            Block::Paragraph(p) => p.id,
            _ => unreachable!(),
        };
        s.footnotes = vec![Footnote { id: 900, at: Position { paragraph: target, offset: 5 }, paragraphs: vec![paragraph(901, vec![run("A footnote text.")])], endnote: false, citation: None }];
        if let Block::Paragraph(p) = &mut s.blocks[9] {
            p.style.alignment = Alignment::Justify;
        }
        std::fs::write(path, state_pdf(&s, &PdfOptions::titled("Sample")).unwrap()).unwrap();
    }
}

// MARK: - Fonts, scripts and direction

/// The repository's subset fonts for Arabic, Hebrew, Chinese/Japanese and a test emoji face (fixtures/fonts).
fn register_fixture_fonts() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        for data in [
            include_bytes!("../../../fixtures/fonts/NotoSansArabic-Subset.ttf").as_slice(),
            include_bytes!("../../../fixtures/fonts/NotoSansHebrew-Subset.ttf").as_slice(),
            include_bytes!("../../../fixtures/fonts/NotoSansSC-Subset.ttf").as_slice(),
            include_bytes!("../../../fixtures/fonts/Off42TestEmoji.otf").as_slice(),
        ] {
            fonts::register_font(data.to_vec()).expect("a fixture font");
        }
    });
}

const ARABIC: &str = "مرحبا بالعالم، هذا نص عربي";
const HEBREW: &str = "שלום עולם, זה טקסט בעברית";
const CHINESE: &str = "你好世界，这是中文。";
const JAPANESE: &str = "こんにちは世界、日本語のテキストです。";

fn type0_fonts(pdf: &Written) -> Vec<(String, bool)> {
    pdf.doc
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .filter(|d| d.get(b"Subtype").and_then(|t| t.as_name()).ok() == Some(b"Type0".as_slice()))
        .map(|d| (String::from_utf8_lossy(d.get(b"BaseFont").unwrap().as_name().unwrap()).into_owned(), d.get(b"ToUnicode").is_ok()))
        .collect()
}

#[test]
fn every_script_is_embedded_and_copies_in_logical_order() {
    register_fixture_fonts();
    let mut s = State::default();
    let texts = ["Привет, мир: Ελληνικά.", ARABIC, HEBREW, CHINESE, JAPANESE, "Smile 😀 and 👍 done.", "Mixed: English עברית and العربية end."];
    // A family no system has: the text is set in the bundled Noto Sans and every other script in a fallback face.
    s.blocks = texts.iter().enumerate().map(|(k, t)| Block::Paragraph(paragraph(10 + k as u64, vec![styled(t, |s| s.font = "Off42 Unknown Sans".into())]))).collect();
    let pdf = Written::new(&state_pdf(&s, &PdfOptions::titled("Scripts")).unwrap());
    let printed = squash(&pdf.text(1));
    let mut at = 0;
    for text in texts {
        let needle = squash(text);
        let found = printed[at..].find(&needle).unwrap_or_else(|| panic!("{text:?} after {at} in {printed}"));
        at += found + needle.len();
    }
    let fonts = type0_fonts(&pdf);
    assert!(fonts.len() >= 5, "body, Arabic, Hebrew, CJK and emoji faces: {fonts:?}");
    for (name, unicode) in &fonts {
        let (tag, rest) = name.split_once('+').unwrap_or_else(|| panic!("{name} has a subset tag"));
        assert!(tag.len() == 6 && tag.chars().all(|c| c.is_ascii_uppercase()) && !rest.is_empty(), "{name}");
        assert!(unicode, "{name} has a ToUnicode map");
    }
    for family in ["NotoSansArabic", "NotoSansHebrew", "NotoSansSC"] {
        assert!(fonts.iter().any(|(n, _)| n.contains(family)), "{family} in {fonts:?}");
    }
    // Registered fonts are process-wide: when the web's Noto Emoji has been registered by another test, it is the
    // emoji face (both are embedded outline faces); either way an emoji face must be embedded.
    assert!(fonts.iter().any(|(n, _)| n.contains("Off42TestEmoji") || n.contains("NotoEmoji")), "emoji face in {fonts:?}");
    assert_eq!(pdf.embedded_font_programs(), fonts.len(), "every font's program is embedded");
}

#[test]
fn right_to_left_paragraphs_start_at_the_right_edge() {
    register_fixture_fonts();
    let page = PageSettings::default();
    let width = f64::from(page.width_twips - page.margin_left - page.margin_right) / 20.0;
    let p = Para { spans: vec![Span { text: HEBREW.into(), ..Span::default() }], size: 12.0, ..Para::default() };
    let layout = layout::layout_pieces(vec![Piece::Para(p)], &page);
    let items: Vec<_> = layout.pages[0].items.iter().filter_map(|i| if let Item::Text { x, width, glyphs, .. } = i { Some((*x, *width, glyphs.clone())) } else { None }).collect();
    let right = items.iter().map(|(x, w, _)| x + w).fold(0.0, f64::max);
    let left = items.iter().map(|(x, _, _)| *x).fold(f64::MAX, f64::min);
    assert!((right - width).abs() < 0.5, "ends at the right margin: {right} of {width}");
    assert!(left > width / 2.0, "a short line leaves the left side empty: {left}");
    let hebrew: Vec<_> = layout.pages[0].items.iter().filter_map(|i| if let Item::Text { text, glyphs, .. } = i { text.chars().any(|c| ('\u{5D0}'..='\u{5EA}').contains(&c)).then(|| glyphs.clone()) } else { None }).collect();
    assert!(!hebrew.is_empty() && hebrew.iter().all(|g| g.as_ref().is_some_and(|g| g.rtl && g.face.family.contains("Hebrew"))), "shaped right to left in the Hebrew face");
    // Centred and justified paragraphs keep their alignment; an explicit right alignment of an RTL paragraph is its start (left).
    let mut p = Para { spans: vec![Span { text: ARABIC.into(), ..Span::default() }], size: 12.0, ..Para::default() };
    p.align = Alignment::Right;
    let layout = layout::layout_pieces(vec![Piece::Para(p)], &page);
    let left = layout.pages[0].items.iter().filter_map(|i| if let Item::Text { x, .. } = i { Some(*x) } else { None }).fold(f64::MAX, f64::min);
    assert!(left.abs() < 0.5, "{left}");
}

// MARK: - Lists, headers, tables, pictures

fn numbering_xml() -> Vec<u8> {
    let level = |ilvl: u8, fmt: &str, text: &str| format!(r#"<w:lvl w:ilvl="{ilvl}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{text}"/></w:lvl>"#);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0">{}{}{}{}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/></w:lvlOverride></w:num></w:numbering>"#,
        level(0, "upperRoman", "%1."),
        level(1, "lowerLetter", "%2)"),
        level(2, "decimal", "%1.%2.%3"),
        level(3, "bullet", "\u{F0A7}"),
    )
    .into_bytes()
}

fn markers(layout: &layout::Layout) -> Vec<String> {
    layout.pages.iter().flat_map(|p| text_items(p)).map(|i| i.0).filter(|t| !t.starts_with("item")).collect()
}

#[test]
fn word_list_formats_multi_level_numbers_and_restarts() {
    let mut s = State::default();
    s.docx_parts.insert("word/numbering.xml".into(), numbering_xml());
    let items = [(1, 0), (1, 0), (1, 1), (1, 1), (1, 2), (1, 3), (1, 0), (1, 1), (2, 0), (2, 0)];
    s.blocks = items
        .iter()
        .enumerate()
        .map(|(k, &(id, level))| {
            let mut p = paragraph(10 + k as u64, vec![run(&format!("item{k}"))]);
            p.style.list = Some(ListMarker { id, level, numbered: level != 3 });
            Block::Paragraph(p)
        })
        .collect();
    let layout = state_layout(&s).unwrap();
    // Word's Wingdings square shows as "▪" where a font has it.
    let square = if meta::printable('▪') { "▪" } else { "•" };
    assert_eq!(markers(&layout), ["I.", "II.", "a)", "b)", "II.b.1", square, "III.", "a)", "V.", "VI."]);
}

#[test]
fn lists_without_word_numbering_count_and_cycle_bullets() {
    let mut s = State::default();
    s.blocks = [(0, true), (0, true), (1, false), (2, false), (0, true)]
        .iter()
        .enumerate()
        .map(|(k, &(level, numbered))| {
            let mut p = paragraph(10 + k as u64, vec![run(&format!("item{k}"))]);
            p.style.list = Some(ListMarker { id: 7, level, numbered });
            Block::Paragraph(p)
        })
        .collect();
    let m = markers(&state_layout(&s).unwrap());
    assert_eq!(m[..2], ["1.", "2."]);
    assert_eq!(m[4], "3.");
    assert_eq!(m[2], if meta::printable('◦') { "◦" } else { "•" }, "the second level's bullet: {m:?}");
}

/// A page's text without spaces (lines are drawn word by word).
fn page_texts(page: &layout::Page) -> String {
    squash(&text_items(page).into_iter().map(|i| i.0).collect::<String>())
}

#[test]
fn first_and_even_pages_have_their_own_headers_and_tall_headers_push_the_body() {
    let tall: Vec<Para> = (0..12).map(|k| para(&format!("Odd header line {k}"))).collect();
    let frame = layout::Frame {
        page: PageSettings::default(),
        header: tall,
        footer: vec![para("Odd footer")],
        first_header: Some(vec![para("First header")]),
        first_footer: Some(vec![para("First footer")]),
        even_header: Some(vec![para("Even header")]),
        even_footer: Some(vec![para("Even footer")]),
        ..layout::Frame::default()
    };
    let pieces = (0..200).map(|k| Piece::Para(para(&format!("Body {k}")))).collect();
    let layout = layout::layout(&Flow { frame, pieces, notes: Vec::new() });
    assert!(layout.pages.len() >= 3);
    let (one, two, three) = (page_texts(&layout.pages[0]), page_texts(&layout.pages[1]), page_texts(&layout.pages[2]));
    assert!(one.contains("Firstheader") && one.contains("Firstfooter") && !one.contains("Oddheader"), "{one}");
    assert!(two.contains("Evenheader") && two.contains("Evenfooter") && !two.contains("Oddheader"), "{two}");
    assert!(three.contains("Oddheaderline11") && three.contains("Oddfooter"), "{three}");
    // The twelve-line header is taller than the top margin: the body starts below it.
    let items = text_items(&layout.pages[2]);
    let header_bottom = items.iter().filter(|i| i.0.starts_with("Odd") && i.2 < 300.0).map(|i| i.2).fold(f64::MIN, f64::max);
    let body_top = items.iter().filter(|i| i.0.starts_with("Body")).map(|i| i.2).fold(f64::MAX, f64::min);
    assert!(body_top > header_bottom, "body {body_top} below header {header_bottom}");
    let body_per_page = |p: &layout::Page| text_items(p).iter().filter(|i| i.0.starts_with("Body")).count();
    assert!(body_per_page(&layout.pages[2]) < body_per_page(&layout.pages[1]), "fewer body lines under the tall header");
}

#[test]
fn table_header_rows_repeat_on_every_page() {
    let mut cells = Vec::new();
    for row in 0..120 {
        for col in 0..2 {
            let text = if row == 0 { format!("Head{col}") } else { format!("Row{row}c{col}") };
            cells.push(layout::CellPiece { row, col, rows: 1, cols: 1, paras: vec![para(&text)], ..Default::default() });
        }
    }
    let table = layout::TablePiece { widths: vec![200.0, 200.0], rows: 120, cells, header_rows: 1 };
    let layout = layout::layout_pieces(vec![Piece::Table(table)], &PageSettings::default());
    assert!(layout.pages.len() >= 3);
    for page in &layout.pages {
        let items = text_items(page);
        let head = items.iter().find(|i| i.0 == "Head0").expect("the header row on every page");
        let first_row = items.iter().filter(|i| i.0.starts_with("Row")).map(|i| i.2).fold(f64::MAX, f64::min);
        assert!(head.2 < first_row, "the header row comes first");
    }
    // Every body row is printed once.
    let rows: usize = layout.pages.iter().map(|p| text_items(p).iter().filter(|i| i.0.starts_with("Row") && i.0.ends_with("c0")).count()).sum();
    assert_eq!(rows, 119);
}

#[test]
fn floating_pictures_sit_where_anchored_and_text_wraps_beside_them() {
    let picture = Arc::new(Picture { width: 40, height: 40, rgba: vec![255; 40 * 40 * 4], points: (100.0, 100.0), jpeg: None });
    let float = layout::Float { picture, x: 250.0, y: 20.0, w: 100.0, h: 100.0, wrap: layout::Wrap::Square, from_page: false, crop: [0.25, 0.0, 0.0, 0.0] };
    let pieces = vec![Piece::Para(para("Before")), Piece::Float(float), Piece::Para(para(&"wrapping words ".repeat(80)))];
    let layout = layout::layout_pieces(pieces, &PageSettings::default());
    let page = &layout.pages[0];
    let (x, y, w, h, cropped) = page.items.iter().find_map(|i| if let Item::Picture { x, y, w, h, picture } = i { Some((*x, *y, *w, *h, picture.clone())) } else { None }).expect("the float");
    let anchor = text_items(page).iter().find(|i| i.0.starts_with("wrapping")).map(|i| i.2).unwrap();
    assert!((x - 250.0).abs() < 0.01 && (w - 100.0).abs() < 0.01 && (h - 100.0).abs() < 0.01, "{x} {w} {h}");
    assert!(y >= anchor - 1.0 && y < anchor + 30.0, "20 pt below its anchor paragraph's top: {y} vs {anchor}");
    assert_eq!(cropped.width, 30, "a quarter is cut from the left");
    for (text, tx, ty) in text_items(page) {
        let width = layout::Metrics::shared().text(text.trim_end(), layout::Font::default());
        // Lines (their tops at `ty`, 15 pt high) beside the picture end before it.
        if ty < y + h && ty + 15.0 > y {
            assert!(tx + width <= x + 0.5, "{text:?} at {tx}..{} runs into the picture", tx + width);
        }
    }
}

fn gif(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::from_pixel(width, height, image::Rgba([30, 30, 200, 255]))
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Gif)
        .unwrap();
    out
}

#[test]
fn gif_and_windows_metafile_pictures_print() {
    let mut s = State::default();
    let picture = |id: u64, mime: &str, data: Vec<u8>| Block::Image(crate::rich::Image { id, mime: mime.into(), data, width_twips: 2000, height_twips: 1000, alt: String::new() });
    s.blocks.push(picture(50, "image/gif", gif(20, 10)));
    s.blocks.push(picture(51, "image/x-wmf", super::metafile::tests::sample_wmf()));
    s.blocks.push(picture(52, "image/x-emf", super::metafile::tests::sample_emf()));
    let layout = state_layout(&s).unwrap();
    let pictures: Vec<_> = layout.pages[0].items.iter().filter_map(|i| if let Item::Picture { picture, .. } = i { Some(picture.clone()) } else { None }).collect();
    assert_eq!(pictures.len(), 3, "no grey placeholder frames");
    assert_eq!(&pictures[0].rgba[..4], &[30, 30, 200, 255], "the GIF's pixels");
    let red = pictures[1].rgba.chunks(4).filter(|p| p == &[255, 0, 0, 255]).count();
    let green = pictures[2].rgba.chunks(4).filter(|p| p == &[0, 192, 0, 255]).count();
    assert!(red > 100 && green > 100, "the metafiles' shapes are drawn: {red} {green}");
    let pdf = Written::new(&state_pdf(&s, &PdfOptions::default()).unwrap());
    assert_eq!(pdf.images(), 3);
}

// MARK: - Bookmarks, fields, theme colours, paragraph flow

fn outline_titles(pdf: &Written) -> Vec<String> {
    let catalog = pdf.doc.catalog().unwrap();
    let outlines = pdf.doc.get_dictionary(catalog.get(b"Outlines").unwrap().as_reference().unwrap()).unwrap();
    let mut out = Vec::new();
    let mut stack = vec![outlines.get(b"First").unwrap().as_reference().unwrap()];
    while let Some(id) = stack.pop() {
        let item = pdf.doc.get_dictionary(id).unwrap();
        let title = item.get(b"Title").unwrap().as_str().unwrap();
        let title = if title.starts_with(&[0xFE, 0xFF]) {
            String::from_utf16_lossy(&title[2..].chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<u16>>())
        } else {
            title.iter().map(|b| char::from(*b)).collect()
        };
        let depth = { let mut d = 0; let mut p = item.get(b"Parent").ok().and_then(|p| p.as_reference().ok()); while let Some(parent) = p { d += 1; p = pdf.doc.get_dictionary(parent).ok().and_then(|x| x.get(b"Parent").ok()).and_then(|p| p.as_reference().ok()); } d };
        out.push(format!("{}{}", "  ".repeat(depth - 1), title));
        assert!(item.get(b"Dest").is_ok(), "a destination");
        if let Ok(next) = item.get(b"Next").and_then(|n| n.as_reference()) {
            stack.push(next);
        }
        if let Ok(first) = item.get(b"First").and_then(|n| n.as_reference()) {
            stack.push(first);
        }
    }
    out
}

#[test]
fn headings_become_pdf_bookmarks() {
    let mut s = report();
    let mut sub = paragraph(990, vec![run("Детали")]);
    sub.style.outline_level = Some(1);
    s.blocks.insert(3, Block::Paragraph(sub));
    let mut last = paragraph(991, vec![run("Appendix")]);
    last.style.outline_level = Some(0);
    s.blocks.push(Block::Paragraph(last));
    let pdf = Written::new(&state_pdf(&s, &PdfOptions::default()).unwrap());
    assert_eq!(outline_titles(&pdf), ["Quarterly report", "  Детали", "Appendix"]);
    let catalog = pdf.doc.catalog().unwrap();
    assert_eq!(catalog.get(b"PageMode").unwrap().as_name().unwrap(), b"UseOutlines");
}

#[test]
fn title_author_file_name_and_date_fields_print_their_values() {
    let mut s = State::default();
    s.docx_parts.insert(
        "docProps/core.xml".into(),
        br#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Annual plan</dc:title><dc:creator>Ann Author</dc:creator></cp:coreProperties>"#.to_vec(),
    );
    s.docx_parts.insert(
        "word/styles.xml".into(),
        br#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:lang w:val="de-DE"/></w:rPr></w:rPrDefault></w:docDefaults></w:styles>"#.to_vec(),
    );
    s.blocks = vec![Block::Paragraph(paragraph(5, vec![run("T: ; A: ; F: ; D: ; X: .")]))];
    let field = |id: u64, offset: usize, kind: FieldKind| Field { id, at: Position { paragraph: 5, offset }, kind };
    s.fields = vec![
        field(20, 3, FieldKind::Custom("TITLE".into())),
        field(21, 8, FieldKind::Custom("AUTHOR".into())),
        field(22, 13, FieldKind::Custom("FILENAME".into())),
        field(23, 18, FieldKind::Date),
        field(24, 23, FieldKind::Custom("DATE \\@ \"d MMMM yyyy\"".into())),
    ];
    let options = PdfOptions::titled("Plan").with_file_name("/tmp/plan.docx").with_date(2026, 12, 8);
    let pdf = Written::new(&state_pdf(&s, &options).unwrap());
    assert_eq!(pdf.text(1), "T: Annual plan; A: Ann Author; F: plan.docx; D: 08.12.2026; X: 8 December 2026.");
    let info = pdf.doc.trailer.get(b"Info").and_then(|r| r.as_reference()).unwrap();
    assert!(pdf.doc.get_dictionary(info).unwrap().get(b"Author").is_ok());
}

#[test]
fn word_theme_colours_with_tint_and_shade() {
    let mut s = State::default();
    s.docx_parts.insert(
        "word/theme/theme1.xml".into(),
        br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme name="x"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:accent1><a:srgbClr val="4472C4"/></a:accent1></a:clrScheme></a:themeElements></a:theme>"#.to_vec(),
    );
    let meta = meta::Meta::new(&s, &PdfOptions::default());
    let style = |color: &str, tint: Option<&str>, shade: Option<&str>| TextStyle { theme_color: Some(color.into()), theme_tint: tint.map(Into::into), theme_shade: shade.map(Into::into), color: Some(0x123456), ..TextStyle::default() };
    assert_eq!(meta.colour(&style("accent1", None, None)), Some(0x4472C4));
    assert_eq!(meta.colour(&style("accent1", None, Some("80"))), Some(0x223962));
    assert_eq!(meta.colour(&style("text1", Some("80"), None)), Some(0x7F7F7F));
    assert_eq!(meta.colour(&style("accent6", None, None)), Some(0x123456), "a slot the theme lacks keeps the run's colour");
}

#[test]
fn widows_and_orphans_are_never_left_alone() {
    let page = PageSettings::default();
    let long = "A paragraph of several lines that wraps across the measure of the page. ".repeat(6);
    for filler in 40..52 {
        let mut pieces: Vec<Piece> = (0..filler).map(|k| Piece::Para(para(&format!("Filler {k}")))).collect();
        let mut p = para(&format!("Start {long} End"));
        p.widow_control = true;
        pieces.push(Piece::Para(p));
        let layout = layout::layout_pieces(pieces, &page);
        let per_page: Vec<usize> = layout
            .pages
            .iter()
            .map(|p| {
                let items = text_items(p);
                let filler: std::collections::BTreeSet<i64> = items.iter().filter(|i| i.0.starts_with("Filler")).map(|i| (i.2 * 100.0) as i64).collect();
                items.iter().map(|i| (i.2 * 100.0) as i64).filter(|y| !filler.contains(y)).collect::<std::collections::BTreeSet<_>>().len()
            })
            .collect();
        assert!(per_page.iter().all(|n| *n == 0 || *n >= 2), "{filler} fillers: lines per page {per_page:?}");
    }
    // A paragraph that asks for a page break after it.
    let mut first = para("A");
    first.page_break_after = true;
    let layout = layout::layout_pieces(vec![Piece::Para(first), Piece::Para(para("B"))], &page);
    assert_eq!(layout.pages.len(), 2);
}

// MARK: - Markdown and HTML pictures

#[test]
fn markdown_and_html_pictures_print_from_data_and_supplied_files_remote_ones_as_links() {
    use base64::Engine;
    let data_png = base64::engine::general_purpose::STANDARD.encode(png(8, 8));
    let markdown = format!("# Pictures\n\nLocal ![Local](img/a.gif) inline.\n\n![Data](data:image/png;base64,{data_png})\n\n![Remote picture](https://example.com/x.png)\n\n![Missing](img/missing.png)\n");
    let resources = HashMap::from([("img/a.gif".to_owned(), gif(12, 6))]);
    let pdf = Written::new(&document_pdf_with_resources(markdown.as_bytes(), Format::Markdown, &PdfOptions::default(), &resources).unwrap());
    assert_eq!(pdf.images(), 2, "the supplied GIF and the data picture");
    let text = pdf.text(1);
    assert!(text.contains("Local") && text.contains("inline.") && text.contains("Remote picture") && text.contains("Missing"), "{text}");
    let uris: Vec<String> = pdf
        .doc
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .filter_map(|d| d.get(b"A").and_then(|a| a.as_dict()).ok())
        .filter_map(|a| a.get(b"URI").ok().and_then(|u| u.as_str().ok()).map(|u| String::from_utf8_lossy(u).into_owned()))
        .collect();
    assert!(uris.contains(&"https://example.com/x.png".to_owned()), "{uris:?}");
    let html = format!(r#"<html><body><p>Intro</p><img src="./img/a.gif" alt="A"><img src="data:image/gif;base64,{}" alt="B"><img src="http://example.com/y.png" alt="Y"></body></html>"#, base64::engine::general_purpose::STANDARD.encode(gif(4, 4)));
    let pdf = Written::new(&document_pdf_with_resources(html.as_bytes(), Format::Html, &PdfOptions::default(), &resources).unwrap());
    assert_eq!(pdf.images(), 2);
    assert!(pdf.text(1).contains('Y'));
}

/// The browser loads emoji from web/public/fonts/scripts like the other scripts: Noto Emoji (monochrome outlines,
/// SIL OFL). When that file is present, a registered copy is what the PDF embeds for emoji.
#[test]
fn emoji_have_a_web_font_that_the_pdf_embeds() {
    let emoji = fonts::script_of('😀').expect("emoji script");
    assert_eq!(emoji.web, "NotoEmoji-Regular.ttf");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../web/public/fonts/scripts").join(emoji.web);
    let Ok(data) = std::fs::read(&path) else {
        eprintln!("{} is not in the repository yet; the embedding half of this test did not run", path.display());
        return;
    };
    assert!(fonts::register_font(data).unwrap().iter().any(|f| f == "Noto Emoji"));
    let mut s = State::default();
    s.blocks = vec![Block::Paragraph(paragraph(10, vec![run("Smile 😀 🚀 👍")]))];
    let pdf = Written::new(&state_pdf(&s, &PdfOptions::titled("Emoji")).unwrap());
    let faces = type0_fonts(&pdf);
    assert!(faces.iter().any(|(n, _)| n.contains("NotoEmoji")) || faces.iter().any(|(n, _)| n.contains("Off42TestEmoji")), "{faces:?}");
    assert!(squash(&pdf.text(1)).contains(&squash("Smile 😀 🚀 👍")));
}

// MARK: - Drawing text items as the PDF draws them

fn outline_bounds(segments: &[drawing::Segment]) -> (f64, f64, f64, f64) {
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut add = |(x, y): (f64, f64)| b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
    for s in segments {
        match *s {
            drawing::Segment::Move(x, y) | drawing::Segment::Line(x, y) => add((x, y)),
            drawing::Segment::Cubic(p, q, r) => [p, q, r].into_iter().for_each(&mut add),
            drawing::Segment::Close => {}
        }
    }
    b
}

#[test]
fn text_items_draw_the_pdf_glyphs_in_visual_order() {
    register_fixture_fonts();
    let page = PageSettings::default();
    let p = Para { spans: vec![Span { text: "Hello world".into(), underline: true, ..Span::default() }], size: 12.0, ..Para::default() };
    let layout = layout::layout_pieces(vec![Piece::Para(p)], &page);
    let item = layout.pages[0].items.iter().find(|i| matches!(i, Item::Text { text, .. } if text.starts_with("Hello"))).unwrap();
    let Item::Text { x, y, width, font, glyphs, text, .. } = item else { unreachable!() };
    let d = drawing::text_drawing(item).unwrap();
    let (left, top, right, bottom) = outline_bounds(&d.outlines);
    assert!(left >= x - 0.5 && right <= x + width + 0.5, "glyphs within the item: {left}..{right} of {x}+{width}");
    assert!(top >= *y && bottom <= y + font.size * layout::LEADING, "glyphs within the line: {top}..{bottom}");
    let moves = d.outlines.iter().filter(|s| matches!(s, drawing::Segment::Move(..))).count();
    let letters = text.chars().filter(|c| !c.is_whitespace()).count();
    assert!(moves >= letters && letters >= 5, "a contour per letter at least: {moves} for {text:?}");
    assert_eq!(d.rules.len(), 1, "the underline");
    assert_eq!(item.face_family(), Some(glyphs.as_ref().unwrap().face.family.as_str()));
    // Right to left: the glyph of the first letter is drawn at the right end, in the Hebrew face.
    let p = Para { spans: vec![Span { text: HEBREW.into(), ..Span::default() }], size: 12.0, ..Para::default() };
    let layout = layout::layout_pieces(vec![Piece::Para(p)], &page);
    let item = layout.pages[0]
        .items
        .iter()
        .find(|i| matches!(i, Item::Text { text, .. } if text.starts_with('ש')))
        .expect("the first Hebrew word");
    let Item::Text { x, glyphs: Some(run), .. } = item else { panic!("shaped") };
    assert!(run.rtl && run.face.family.contains("Hebrew"));
    let d = drawing::text_drawing(item).unwrap();
    let (_, _, right, _) = outline_bounds(&d.outlines);
    let first = run.glyphs.iter().find(|g| g.text.start == 0).unwrap();
    let last_x = run.glyphs.iter().map(|g| g.x).fold(f64::MIN, f64::max);
    assert_eq!(first.x, last_x, "the first letter is the rightmost glyph");
    assert!(right > x + first.x && right <= x + first.x + first.advance + 0.5, "{right} in the first letter's cell at {}", x + first.x);
}
