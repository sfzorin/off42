use super::super::{
    Alignment, Annotation, Block, Border, Cell, EpubMetadata, Error, Footnote, Format, Image,
    ListMarker, PageSettings, Paragraph, ParagraphStyle, Position, RichDocument, Run, Section,
    State, Table, TextStyle,
};
use std::io::{Cursor, Read, Write};

const EPUB3: &[u8] = include_bytes!("../../../fixtures/epub3-sample.epub");
const EPUB2: &[u8] = include_bytes!("../../../fixtures/epub2-sample.epub");

fn text(p: &Paragraph) -> String {
    p.runs.iter().map(|r| r.text.as_str()).collect()
}

fn para(b: &Block) -> &Paragraph {
    match b {
        Block::Paragraph(p) => p,
        other => panic!("expected a paragraph, got {other:?}"),
    }
}

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        let options = if *name == "mimetype" {
            zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)
        } else {
            zip::write::SimpleFileOptions::default()
        };
        z.start_file(*name, options).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

const CONTAINER: &[u8] = br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

fn opf(items: &str, spine: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier><dc:title>T</dc:title><dc:language>en</dc:language></metadata><manifest>{items}</manifest><spine>{spine}</spine></package>"#
    )
    .into_bytes()
}

/// A one-chapter book whose chapter body is `body`.
fn book(body: &str, extra: &[(&str, &[u8])]) -> Vec<u8> {
    let chapter = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>c</title></head><body>{body}</body></html>"#
    );
    let opf = opf(
        r#"<item id="c" href="text/c.xhtml" media-type="application/xhtml+xml"/>"#,
        r#"<itemref idref="c"/>"#,
    );
    let mut files: Vec<(&str, &[u8])> = vec![
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", CONTAINER),
        ("OPS/book.opf", &opf),
        ("OPS/text/c.xhtml", chapter.as_bytes()),
    ];
    files.extend_from_slice(extra);
    zip(&files)
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbImage::from_pixel(w, h, image::Rgb([0, 128, 255]))
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbImage::from_pixel(w, h, image::Rgb([10, 200, 30]))
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Jpeg)
        .unwrap();
    out
}

#[test]
fn reads_the_epub3_fixture_exactly() {
    let doc = RichDocument::decode(EPUB3, Format::Epub).unwrap();
    let s = doc.state();
    assert_eq!(
        s.epub_metadata,
        Some(EpubMetadata {
            title: "Тестовая книга".into(),
            language: "ru".into(),
            identifier: "urn:uuid:0b4b7d3e-5b0c-4f0e-9d7a-3c8f1e2a6b11".into(),
            creator: Some("Иван Петров".into()),
        })
    );
    let b = &s.blocks;
    assert_eq!(b.len(), 15, "{b:#?}");
    // Chapter 1; the navigation document in the spine is not content.
    let h = para(&b[0]);
    assert_eq!((text(h).as_str(), h.style.outline_level), ("Глава первая", Some(0)));
    assert!(!h.style.page_break_before);
    let p = para(&b[1]);
    assert_eq!(text(p), "Привет, мир! Это курсив и подчёркнутый текст.");
    let styled = |t: &str| p.runs.iter().find(|r| r.text == t).unwrap().style.clone();
    assert!(styled("мир").bold && !styled("мир").italic);
    assert!(styled("курсив").italic);
    assert!(styled("подчёркнутый").underline);
    assert!(!styled("Привет, ").bold);
    let p = para(&b[2]);
    assert_eq!(p.style.alignment, Alignment::Center);
    assert_eq!(text(p), "По центру жирно");
    assert!(p.runs.iter().any(|r| r.text == "жирно" && r.style.bold));
    let p = para(&b[3]);
    assert_eq!((text(p).as_str(), p.style.alignment), ("Справа", Alignment::Right));
    assert_eq!(p.runs[0].style.color, Some(0xff0000));
    let (one, two, first) = (para(&b[4]), para(&b[5]), para(&b[6]));
    assert_eq!((text(one).as_str(), text(two).as_str(), text(first).as_str()), ("Один", "Два", "Первый"));
    let (m1, m2, m3) = (one.style.list.clone().unwrap(), two.style.list.clone().unwrap(), first.style.list.clone().unwrap());
    assert_eq!(m1, m2);
    assert!(!m1.numbered && m3.numbered && m3.id != m1.id && m1.level == 0);
    let p = para(&b[7]);
    assert_eq!(text(p), "Ссылка: пример.");
    assert_eq!(p.runs.iter().find(|r| r.text == "пример").unwrap().link.as_deref(), Some("https://example.com/"));
    assert_eq!(text(para(&b[8])), "Строка один");
    assert_eq!(text(para(&b[9])), "строка два");
    let p = para(&b[10]);
    assert_eq!(text(p), "Неизвестный элемент");
    let element = p.runs.iter().find(|r| r.text == "элемент").unwrap();
    assert!(element.style.italic && element.style.size_half_points == 18);
    // Chapter 2 starts on a new page.
    let h = para(&b[11]);
    assert_eq!(text(h), "Глава вторая");
    assert!(h.style.page_break_before && h.style.outline_level == Some(0));
    let Block::Image(i) = &b[12] else { panic!("{:?}", b[12]) };
    assert_eq!((i.mime.as_str(), i.alt.as_str()), ("image/png", "Красная картинка"));
    assert_eq!((i.width_twips, i.height_twips), (60, 30));
    assert!(i.data.starts_with(b"\x89PNG"));
    let Block::Table(t) = &b[13] else { panic!() };
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.rows[0].len(), 2);
    assert_eq!(text(&t.rows[0][0].paragraphs[0]), "A");
    assert_eq!(text(&t.rows[0][1].paragraphs[0]), "Б");
    assert_eq!((t.rows[1][0].col_span, text(&t.rows[1][0].paragraphs[0]).as_str()), (2, "Объединено"));
    let p = para(&b[14]);
    assert_eq!(text(p), "Сноска.");
    assert_eq!(s.footnotes.len(), 1);
    let note = &s.footnotes[0];
    assert_eq!(note.at, Position { paragraph: p.id, offset: "Сноска".len() });
    assert_eq!(text(&note.paragraphs[0]), "Текст сноски");
    assert_eq!((note.endnote, note.citation.clone()), (false, None));
    // Scripts are never read as text.
    assert!(!format!("{b:?}").contains("скрипт"));
}

#[test]
fn reads_the_epub2_fixture_with_ncx_and_html_entities() {
    let doc = RichDocument::decode(EPUB2, Format::Epub).unwrap();
    let s = doc.state();
    assert_eq!(
        s.epub_metadata,
        Some(EpubMetadata {
            title: "Old Book".into(),
            language: "en".into(),
            identifier: "9780000000002".into(),
            creator: Some("Jane Doe".into()),
        })
    );
    let b = &s.blocks;
    assert_eq!(b.len(), 6, "{b:#?}");
    let h = para(&b[0]);
    assert_eq!((text(h).as_str(), h.style.outline_level), ("Chapter\u{a0}One", Some(1)));
    let p = para(&b[1]);
    assert_eq!(text(p), "It was a dark and stormy night\u{2014}the end.");
    assert_eq!(p.style.alignment, Alignment::Justify);
    assert!(p.runs.iter().any(|r| r.text == "dark" && r.style.bold));
    assert_eq!(text(para(&b[2])), "Loose text in a div");
    // The second chapter begins with a table: an empty paragraph carries the chapter break.
    let marker = para(&b[3]);
    assert!(marker.style.page_break_before && text(marker).is_empty());
    let Block::Table(t) = &b[4] else { panic!() };
    assert_eq!(text(&t.rows[0][1].paragraphs[0]), "y");
    let p = para(&b[5]);
    assert_eq!(text(p), "After table");
    assert!(p.runs.iter().any(|r| r.text == "table" && r.style.italic));
}

/// The parts of a state that EPUB must preserve, without identifiers.
fn shape(s: &State) -> Vec<String> {
    fn p(p: &Paragraph) -> String {
        let runs: Vec<String> = p
            .runs
            .iter()
            .filter(|r| !r.text.is_empty())
            .map(|r| {
                format!(
                    "{:?}[b{} i{} u{} s{} {} {} {:?} {:?} {:?}]",
                    r.text,
                    r.style.bold as u8,
                    r.style.italic as u8,
                    r.style.underline as u8,
                    r.style.strike as u8,
                    r.style.font,
                    r.style.size_half_points,
                    r.style.color,
                    r.style.highlight,
                    r.link
                )
            })
            .collect();
        let st = &p.style;
        format!(
            "P {:?} h{:?} list{:?} pb{} ind{},{},{} sp{},{} line{},{} {}",
            st.alignment,
            st.outline_level,
            st.list.as_ref().map(|l| (l.level, l.numbered)),
            st.page_break_before as u8,
            st.left_twips,
            st.right_twips,
            st.first_line_twips,
            st.before_twips,
            st.after_twips,
            st.line_twips,
            st.line_multiple_240,
            runs.join("")
        )
    }
    let mut out: Vec<String> = s
        .blocks
        .iter()
        .map(|b| match b {
            Block::Paragraph(x) => p(x),
            Block::Table(t) => format!(
                "T {:?} {}",
                t.column_widths_twips,
                t.rows
                    .iter()
                    .flatten()
                    .map(|c| format!(
                        "<{}x{} {:?} {:?} {}>",
                        c.row_span,
                        c.col_span,
                        c.fill,
                        c.border,
                        c.paragraphs.iter().map(p).collect::<Vec<_>>().join("|")
                    ))
                    .collect::<String>()
            ),
            Block::Image(i) => format!("I {} {} {}x{} {:?}", i.mime, i.data.len(), i.width_twips, i.height_twips, i.alt),
            Block::SectionBreak => "S".into(),
        })
        .collect();
    for n in &s.footnotes {
        let at = s
            .blocks
            .iter()
            .flat_map(|b| match b {
                Block::Paragraph(x) => vec![x],
                Block::Table(t) => t.rows.iter().flatten().flat_map(|c| &c.paragraphs).collect(),
                _ => vec![],
            })
            .position(|x| x.id == n.at.paragraph);
        out.push(format!(
            "N {at:?}@{} {} {:?} {}",
            n.at.offset,
            n.endnote,
            n.citation,
            n.paragraphs.iter().map(p).collect::<Vec<_>>().join("|")
        ));
    }
    out
}

fn reopen(state: &State) -> (Vec<u8>, State) {
    let bytes = RichDocument::encode_snapshot(state.clone(), Format::Epub).unwrap();
    let back = RichDocument::decode(&bytes, Format::Epub).unwrap().state().clone();
    (bytes, back)
}

#[test]
fn fixtures_round_trip_through_the_writer() {
    for fixture in [EPUB3, EPUB2] {
        let original = RichDocument::decode(fixture, Format::Epub).unwrap().state().clone();
        let (bytes, back) = reopen(&original);
        assert_eq!(shape(&back), shape(&original));
        assert_eq!(back.epub_metadata, original.epub_metadata);
        // Saving what was read back reproduces the package byte for byte.
        let (again, _) = reopen(&back);
        assert_eq!(again, bytes);
    }
}

fn run(t: &str, style: TextStyle) -> Run {
    Run { text: t.into(), style, link: None }
}

fn paragraph(id: u64, style: ParagraphStyle, runs: Vec<Run>) -> Paragraph {
    Paragraph { id, style, runs }
}

fn cell(id: u64, t: &str) -> Cell {
    Cell {
        paragraphs: vec![paragraph(id, ParagraphStyle::default(), vec![run(t, TextStyle::default())])],
        row_span: 1,
        col_span: 1,
        border: None,
        fill: None,
    }
}

/// A document exercising everything the writer maps to XHTML.
fn rich_state() -> State {
    let plain = TextStyle::default;
    let bold = TextStyle { bold: true, ..plain() };
    let fancy = TextStyle {
        italic: true,
        underline: true,
        strike: true,
        font: "Georgia".into(),
        size_half_points: 31,
        color: Some(0x123456),
        highlight: Some(0xffff00),
        ..plain()
    };
    let list = |id, level, numbered| ParagraphStyle {
        list: Some(ListMarker { id, level, numbered }),
        ..ParagraphStyle::default()
    };
    let mut merged = cell(30, "Слитно");
    merged.col_span = 2;
    merged.fill = Some(0xeeeeee);
    merged.border = Some(Border { width_twips: 20, color: 0x333333 });
    let mut blank = cell(31, "");
    blank.paragraphs[0].runs[0].text.clear();
    let blocks = vec![
        Block::Paragraph(paragraph(
            1,
            ParagraphStyle { outline_level: Some(0), ..Default::default() },
            vec![run("Заголовок <&>", plain())],
        )),
        Block::Paragraph(paragraph(
            2,
            ParagraphStyle {
                alignment: Alignment::Justify,
                left_twips: 720,
                right_twips: 360,
                first_line_twips: -240,
                before_twips: 120,
                after_twips: 60,
                line_multiple_240: 360,
                ..Default::default()
            },
            vec![
                run("Обычный  текст\tс табом, ", plain()),
                run("жирный", bold.clone()),
                run(" и ", plain()),
                run("всё сразу", fancy),
                Run { text: " ссылка".into(), style: plain(), link: Some("https://example.org/?a=1&b=2".into()) },
            ],
        )),
        Block::Paragraph(paragraph(3, list(100, 0, false), vec![run("пункт 1", plain())])),
        Block::Paragraph(paragraph(4, list(100, 1, true), vec![run("вложенный", plain())])),
        Block::Paragraph(paragraph(5, list(100, 1, true), vec![run("вложенный 2", plain())])),
        Block::Paragraph(paragraph(
            6,
            ParagraphStyle { outline_level: Some(1), ..list(100, 0, false) },
            vec![run("пункт-заголовок", plain())],
        )),
        Block::Paragraph(paragraph(7, list(200, 0, true), vec![run("другой список", plain())])),
        Block::Paragraph(paragraph(
            8,
            ParagraphStyle { page_break_before: true, line_twips: 300, alignment: Alignment::Center, ..Default::default() },
            vec![run("Вторая глава", bold)],
        )),
        Block::Image(Image { id: 9, mime: "image/png".into(), data: png(3, 2), width_twips: 1450, height_twips: 967, alt: "png \"alt\"".into() }),
        Block::Image(Image { id: 10, mime: "image/jpeg".into(), data: jpeg(8, 8), width_twips: 120, height_twips: 120, alt: String::new() }),
        Block::Paragraph(paragraph(
            11,
            ParagraphStyle { page_break_before: true, ..Default::default() },
            vec![run("", plain())],
        )),
        Block::Table(Table {
            id: 12,
            rows: vec![vec![cell(13, "A1"), cell(14, "B1")], vec![merged, blank]],
            column_widths_twips: vec![2000, 3000],
        }),
        Block::Paragraph(paragraph(15, ParagraphStyle::default(), vec![run("Со сноской и концевой", plain())])),
        Block::Paragraph(paragraph(16, ParagraphStyle::default(), vec![])),
    ];
    State {
        blocks,
        footnotes: vec![
            Footnote {
                id: 40,
                at: Position { paragraph: 15, offset: "Со сноской".len() },
                paragraphs: vec![paragraph(41, ParagraphStyle::default(), vec![run("Сноска", TextStyle { italic: true, ..plain() })])],
                endnote: false,
                citation: None,
            },
            Footnote {
                id: 42,
                at: Position { paragraph: 15, offset: "Со сноской и концевой".len() },
                paragraphs: vec![paragraph(43, ParagraphStyle::default(), vec![run("Концевая", plain())])],
                endnote: true,
                citation: Some("*".into()),
            },
        ],
        next_id: 50,
        epub_metadata: Some(EpubMetadata {
            title: "Книга & <тест>".into(),
            language: "ru".into(),
            identifier: "urn:isbn:123".into(),
            creator: Some("Автор".into()),
        }),
        ..State::default()
    }
}

#[test]
fn rich_document_round_trips() {
    let state = rich_state();
    let (_, back) = reopen(&state);
    let expected = shape(&state);
    let actual = shape(&back);
    for (e, a) in expected.iter().zip(&actual) {
        assert_eq!(e, a);
    }
    assert_eq!(expected.len(), actual.len(), "{actual:#?}");
    assert_eq!(back.epub_metadata, state.epub_metadata);
    let Block::Image(i) = &back.blocks[8] else { panic!() };
    let Block::Image(j) = &back.blocks[9] else { panic!() };
    assert_eq!(i.data, png(3, 2));
    assert_eq!((j.mime.as_str(), j.data == jpeg(8, 8)), ("image/jpeg", true));
    // Lists keep their nesting and the second list stays separate.
    let marker = |n: usize| para(&back.blocks[n]).style.list.clone().unwrap();
    assert_eq!(marker(3).id, marker(4).id);
    assert_ne!(marker(2).id, marker(3).id);
    assert_eq!(marker(2).id, marker(5).id);
    assert_ne!(marker(5).id, marker(6).id);
}

fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            (f.name().to_owned(), data)
        })
        .collect()
}

#[test]
fn written_package_is_well_formed() {
    let bytes = RichDocument::encode_snapshot(rich_state(), Format::Epub).unwrap();
    // mimetype: first, stored, no extra field.
    assert_eq!(&bytes[0..4], b"PK\x03\x04");
    assert_eq!(u16::from_le_bytes([bytes[8], bytes[9]]), 0, "stored");
    assert_eq!(u16::from_le_bytes([bytes[26], bytes[27]]), 8);
    assert_eq!(u16::from_le_bytes([bytes[28], bytes[29]]), 0, "no extra field");
    assert_eq!(&bytes[30..38], b"mimetype");
    assert_eq!(&bytes[38..58], b"application/epub+zip");
    let files = entries(&bytes);
    let get = |name: &str| {
        files
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| std::str::from_utf8(d).unwrap().to_owned())
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    let container = get("META-INF/container.xml");
    let container = roxmltree::Document::parse(&container).unwrap();
    let rootfile = container.descendants().find(|n| n.has_tag_name("rootfile")).unwrap();
    assert_eq!(rootfile.attribute("full-path"), Some("OEBPS/content.opf"));
    let opf_text = get("OEBPS/content.opf");
    let opf = roxmltree::Document::parse(&opf_text).unwrap();
    let package = opf.root_element();
    assert_eq!(package.attribute("version"), Some("3.0"));
    let uid = package.attribute("unique-identifier").unwrap();
    let identifier = opf
        .descendants()
        .find(|n| n.has_tag_name("identifier") && n.attribute("id") == Some(uid))
        .unwrap();
    assert_eq!(identifier.text(), Some("urn:isbn:123"));
    assert!(opf.descendants().any(|n| n.attribute("property") == Some("dcterms:modified")
        && n.text() == Some(super::write::MODIFIED)));
    assert_eq!(opf.descendants().find(|n| n.has_tag_name("title")).unwrap().text(), Some("Книга & <тест>"));
    let mut ids = std::collections::HashMap::new();
    let mut nav = 0;
    for item in opf.descendants().filter(|n| n.has_tag_name("item")) {
        let path = format!("OEBPS/{}", item.attribute("href").unwrap());
        assert!(files.iter().any(|(n, _)| *n == path), "manifest item {path} missing");
        let media = item.attribute("media-type").unwrap();
        if path.ends_with(".png") {
            assert_eq!(media, "image/png");
        }
        if path.ends_with(".jpg") {
            assert_eq!(media, "image/jpeg");
        }
        if item.attribute("properties") == Some("nav") {
            nav += 1;
        }
        ids.insert(item.attribute("id").unwrap().to_owned(), path);
    }
    assert_eq!(nav, 1);
    let spine: Vec<_> = opf.descendants().filter(|n| n.has_tag_name("itemref")).collect();
    assert_eq!(spine.len(), 3, "three chapters");
    for itemref in &spine {
        assert!(ids.contains_key(itemref.attribute("idref").unwrap()));
    }
    // Every part listed in the zip is in the manifest (besides the container files).
    for (name, _) in &files {
        if name != "mimetype" && !name.starts_with("META-INF/") && name != "OEBPS/content.opf" {
            assert!(ids.values().any(|p| p == name), "{name} not in manifest");
        }
    }
    // All markup parses as XML; XHTML is in the XHTML namespace.
    for (name, data) in &files {
        if name.ends_with(".xhtml") || name.ends_with(".ncx") || name.ends_with(".opf") || name.ends_with(".xml") {
            let text = std::str::from_utf8(data).unwrap();
            let doc = roxmltree::Document::parse_with_options(
                text,
                roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() },
            )
            .unwrap_or_else(|e| panic!("{name}: {e}\n{text}"));
            if name.ends_with(".xhtml") {
                assert_eq!(doc.root_element().tag_name().namespace(), Some("http://www.w3.org/1999/xhtml"));
                assert_eq!(doc.root_element().attribute("lang"), Some("ru"));
            }
        }
    }
    let nav = get("OEBPS/nav.xhtml");
    assert!(nav.contains("epub:type=\"toc\""));
    assert!(nav.contains("href=\"chapter-1.xhtml#heading-1\">Заголовок &lt;&amp;&gt;</a>"), "{nav}");
    let ncx = get("OEBPS/toc.ncx");
    assert!(ncx.contains("<meta name=\"dtb:uid\" content=\"urn:isbn:123\"/>"));
    let chapter = get("OEBPS/chapter-2.xhtml");
    assert!(chapter.contains("<img src=\"images/image-1.png\" alt=\"png &quot;alt&quot;\""), "{chapter}");
    let chapter3 = get("OEBPS/chapter-3.xhtml");
    assert!(chapter3.contains("epub:type=\"noteref\""));
    assert!(chapter3.contains("<aside epub:type=\"endnote\""));
}

#[test]
fn output_is_deterministic_and_defaults_metadata() {
    let mut state = rich_state();
    state.epub_metadata = None;
    let a = RichDocument::encode_snapshot(state.clone(), Format::Epub).unwrap();
    let b = RichDocument::encode_snapshot(state.clone(), Format::Epub).unwrap();
    assert_eq!(a, b);
    let back = RichDocument::decode(&a, Format::Epub).unwrap();
    let meta = back.state().epub_metadata.clone().unwrap();
    assert_eq!(meta.title, "Заголовок <&>");
    assert_eq!(meta.language, "en");
    assert!(meta.identifier.starts_with("urn:uuid:") && meta.identifier.len() == 45, "{}", meta.identifier);
    assert_eq!(meta.creator, None);
    // The generated identifier depends on the content.
    let Block::Paragraph(p) = &mut state.blocks[1] else { panic!() };
    p.runs[0].text.push('!');
    let c = RichDocument::encode_snapshot(state, Format::Epub).unwrap();
    let other = RichDocument::decode(&c, Format::Epub).unwrap().state().epub_metadata.clone().unwrap();
    assert_ne!(other.identifier, meta.identifier);
    // An empty document still gets a title and one chapter.
    let empty = RichDocument::encode_snapshot(State::default(), Format::Epub).unwrap();
    let empty = RichDocument::decode(&empty, Format::Epub).unwrap();
    assert_eq!(empty.state().epub_metadata.as_ref().unwrap().title, "Untitled");
    assert_eq!(empty.state().blocks.len(), 1);
}

#[test]
fn converts_docx_to_epub_and_back() {
    let mut state = rich_state();
    state.epub_metadata = None;
    state.footnotes[1].citation = None; // Word notes here are numbered automatically.
    // Page geometry, header and footer that EPUB cannot keep do not block the conversion.
    state.sections = vec![Section {
        start_block: 0,
        page: PageSettings { width_twips: 12240, height_twips: 15840, margin_left: 2000, ..PageSettings::default() },
        header: vec![paragraph(60, ParagraphStyle::default(), vec![run("Колонтитул", TextStyle::default())])],
        footer: vec![],
    }];
    state.next_id = 70;
    let docx = RichDocument::encode_snapshot(state.clone(), Format::Docx).unwrap();
    let from_docx = RichDocument::decode(&docx, Format::Docx).unwrap();
    // Hosts drop the Word package parts EPUB cannot hold when converting (edit42::encode_document).
    let mut snapshot = from_docx.snapshot();
    assert!(!snapshot.docx_parts.is_empty());
    snapshot.docx_parts.clear();
    let epub = RichDocument::encode_snapshot(snapshot, Format::Epub).unwrap();
    let book = RichDocument::decode(&epub, Format::Epub).unwrap();
    let texts = |s: &State| {
        s.blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph(p) => Some(text(p)),
                Block::Table(t) => Some(t.rows.iter().flatten().flat_map(|c| &c.paragraphs).map(text).collect::<Vec<_>>().join("/")),
                Block::Image(i) => Some(format!("[{}]", i.mime)),
                _ => None,
            })
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
    };
    assert_eq!(texts(book.state()), texts(from_docx.state()));
    assert!(!format!("{:?}", book.state().blocks).contains("Колонтитул"));
    assert_eq!(book.state().footnotes.len(), 2);

    // EPUB → DOCX keeps the text, headings and pictures.
    let original = RichDocument::decode(EPUB3, Format::Epub).unwrap();
    let docx = original.encode(Format::Docx).unwrap();
    let reopened = RichDocument::decode(&docx, Format::Docx).unwrap();
    assert_eq!(texts(reopened.state()), texts(original.state()));
    assert_eq!(reopened.state().footnotes.len(), 1);
}

#[test]
fn comments_are_refused() {
    let mut state = rich_state();
    state.comments.push(Annotation {
        id: 80,
        start: Position { paragraph: 2, offset: 0 },
        end: Position { paragraph: 2, offset: 2 },
        author: "a".into(),
        text: "c".into(),
        resolved: false,
        date: None,
        initials: None,
    });
    state.next_id = 90;
    assert!(matches!(
        RichDocument::encode_snapshot(state, Format::Epub),
        Err(Error::Unsupported(_))
    ));
}

#[test]
fn xhtml_variants_parse() {
    // Prefixed XHTML elements, self-closing non-void elements and CDATA.
    let bytes = book(
        r#"<h:p xmlns:h="http://www.w3.org/1999/xhtml">префикс</h:p><p/><div><![CDATA[a < b]]></div><p>x<br/>y<img src="missing.png" alt=""/><img src="http://example.com/a.png"/></p><pre>  two
lines</pre>"#,
        &[],
    );
    let doc = RichDocument::decode(&bytes, Format::Epub).unwrap();
    let texts: Vec<String> = doc.state().blocks.iter().map(|b| text(para(b))).collect();
    assert_eq!(texts, ["префикс", "", "a < b", "x", "y", "  two", "lines"]);
    // HTML (not XML) content falls back to the HTML parser.
    let bytes = book("<p>a &nbsp; <b>unclosed</p><p>next", &[]);
    let doc = RichDocument::decode(&bytes, Format::Epub).unwrap();
    assert_eq!(text(para(&doc.state().blocks[0])), "a \u{a0} unclosed");
}

#[test]
fn hostile_and_broken_packages_fail_cleanly() {
    let invalid = |bytes: &[u8]| {
        let result = RichDocument::decode(bytes, Format::Epub);
        assert!(result.is_err(), "accepted");
        result.err().unwrap()
    };
    invalid(b"not a zip at all");
    invalid(&[]);
    invalid(&zip(&[("mimetype", b"application/epub+zip")]));
    // Container naming a missing package.
    invalid(&zip(&[("META-INF/container.xml", CONTAINER)]));
    let with = |items: &str, spine: &str, extra: &[(&str, &[u8])]| {
        let opf = opf(items, spine);
        let mut files: Vec<(&str, &[u8])> = vec![("META-INF/container.xml", CONTAINER), ("OPS/book.opf", &opf)];
        files.extend_from_slice(extra);
        zip(&files)
    };
    let chapter: &[u8] = b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>x</p></body></html>";
    // Path traversal in a manifest href.
    invalid(&with(
        r#"<item id="c" href="../../../etc/passwd" media-type="application/xhtml+xml"/>"#,
        r#"<itemref idref="c"/>"#,
        &[],
    ));
    invalid(&with(
        r#"<item id="c" href="a/%2e%2e/%2e%2e/%2e%2e/x.xhtml" media-type="application/xhtml+xml"/>"#,
        r#"<itemref idref="c"/>"#,
        &[],
    ));
    // Spine entry not in the manifest; manifest entry not in the zip; empty spine.
    invalid(&with(r#"<item id="c" href="c.xhtml" media-type="application/xhtml+xml"/>"#, r#"<itemref idref="nope"/>"#, &[("OPS/c.xhtml", chapter)]));
    invalid(&with(r#"<item id="c" href="c.xhtml" media-type="application/xhtml+xml"/>"#, r#"<itemref idref="c"/>"#, &[]));
    invalid(&with(r#"<item id="c" href="c.xhtml" media-type="application/xhtml+xml"/>"#, "", &[("OPS/c.xhtml", chapter)]));
    // The well-formed control case is accepted.
    RichDocument::decode(
        &with(r#"<item id="c" href="c.xhtml" media-type="application/xhtml+xml"/>"#, r#"<itemref idref="c"/>"#, &[("OPS/c.xhtml", chapter)]),
        Format::Epub,
    )
    .unwrap();
    // Images and stylesheets outside the container root.
    invalid(&book(r#"<p><img src="../../../../secret.png"/></p>"#, &[]));
    // Deep nesting is refused, not a stack overflow.
    let deep = format!("{}x{}", "<div>".repeat(5000), "</div>".repeat(5000));
    assert_eq!(invalid(&book(&deep, &[])), Error::Limit);
    let deep_html = format!("{}x", "<span>".repeat(5000));
    assert_eq!(invalid(&book(&deep_html, &[])), Error::Limit);
    // A small archive that inflates beyond the limits.
    let zeros = vec![b' '; 40 * 1024 * 1024];
    let opf_bomb = opf(r#"<item id="c" href="c.xhtml" media-type="application/xhtml+xml"/>"#, r#"<itemref idref="c"/>"#);
    let bomb = zip(&[("META-INF/container.xml", CONTAINER), ("OPS/book.opf", &opf_bomb), ("OPS/c.xhtml", &zeros)]);
    assert!(bomb.len() < 1024 * 1024);
    assert_eq!(invalid(&bomb), Error::Limit);
    // DRM: encrypted content is refused; obfuscated fonts alone are fine.
    let drm = br#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#"><enc:EncryptedData><enc:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes128-cbc"/><enc:CipherData><enc:CipherReference URI="OPS/text/c.xhtml"/></enc:CipherData></enc:EncryptedData></encryption>"#;
    assert!(matches!(invalid(&book("<p>x</p>", &[("META-INF/encryption.xml", drm)])), Error::Unsupported(_)));
    let fonts = br#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#"><enc:EncryptedData><enc:EncryptionMethod Algorithm="http://www.idpf.org/2008/embedding"/><enc:CipherData><enc:CipherReference URI="OPS/f.otf"/></enc:CipherData></enc:EncryptedData></encryption>"#;
    RichDocument::decode(&book("<p>x</p>", &[("META-INF/encryption.xml", fonts)]), Format::Epub).unwrap();
    // Garbage images and unknown markup degrade instead of failing.
    let doc = RichDocument::decode(
        &book(
            r#"<p><img src="bad.png"/>a</p><video src="v.mp4">fallback</video><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href="cover.png" width="10" height="10"/></svg><table><tr></tr></table><table><tr><td rowspan="9" colspan="0">r</td><td>s</td></tr><tr><td colspan="3">t</td></tr></table>"#,
            &[("OPS/text/bad.png", b"\x89PNG\r\n\x1a\nbroken"), ("OPS/text/cover.png", &png(2, 2))],
        ),
        Format::Epub,
    )
    .unwrap();
    let s = doc.state();
    assert_eq!(text(para(&s.blocks[0])), "a");
    assert!(matches!(&s.blocks[1], Block::Image(i) if (i.width_twips, i.height_twips) == (150, 150)));
    let Block::Table(t) = &s.blocks[2] else { panic!("{:?}", s.blocks) };
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.rows[0][0].row_span, 2);
    // The re-saved table is consistent.
    RichDocument::encode_snapshot(s.clone(), Format::Epub).unwrap();
}

#[test]
fn reference_resolution() {
    use super::package::{resolve, Target};
    let local = |base: &str, r: &str| resolve(base, r).unwrap();
    assert_eq!(local("OEBPS/Text/c.xhtml", "../Images/a%20b.png#x"), Target::Local("OEBPS/Images/a b.png".into()));
    assert_eq!(local("OEBPS/c.xhtml", "./img/./x.png?v=1"), Target::Local("OEBPS/img/x.png".into()));
    assert_eq!(local("OEBPS/c.xhtml", "/root.png"), Target::Local("root.png".into()));
    assert_eq!(local("c.xhtml", "https://x/y.png"), Target::External);
    assert_eq!(local("c.xhtml", "data:image/png;base64,AAAA"), Target::External);
    assert!(resolve("OEBPS/c.xhtml", "../../x.png").is_err());
    assert!(resolve("OEBPS/c.xhtml", "%zz").is_err());
    assert!(resolve("OEBPS/c.xhtml", "#only-fragment").is_err());
}

#[test]
fn moderately_deep_markup_is_read_on_a_default_test_stack() {
    // 240 levels: under the conversion limit, so both the XML tree and the block walker recurse fully.
    let body = format!("{}deep{}", "<div><span>".repeat(120), "</span></div>".repeat(120));
    let doc = RichDocument::decode(&book(&body, &[]), Format::Epub).unwrap();
    assert_eq!(text(para(&doc.state().blocks[0])), "deep");
    let html = format!("<p>{}deep &nbsp;", "<span>".repeat(240));
    let doc = RichDocument::decode(&book(&html, &[]), Format::Epub).unwrap();
    assert_eq!(text(para(&doc.state().blocks[0])), "deep \u{a0}");
}

#[test]
fn tracked_changes_are_written_accepted() {
    let mut state = rich_state();
    state.revisions.push(super::super::Revision {
        id: 81,
        start: Position { paragraph: 15, offset: 0 },
        end: Position { paragraph: 15, offset: "Со".len() },
        author: "a".into(),
        insertion: true,
        date: None,
    });
    state.next_id = 90;
    let (_, back) = reopen(&state);
    assert!(back.revisions.is_empty());
    assert_eq!(text(para(&back.blocks[12])), "Со сноской и концевой");
}
