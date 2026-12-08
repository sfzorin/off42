//! Fixtures: word97-basic.doc and word97-table.doc were written by macOS `textutil -convert doc` from the HTML
//! files beside them; word97-picture.doc by make-word97-picture.py (textutil writes no pictures or fields);
//! word97-stories.doc (notes, header/footer, comment, text box, EMF and WMF pictures) by make-word97-stories.py;
//! word97-layout.doc (sections, first/even headers, DATE/TIME fields, a repeated table row) by
//! make-word97-layout.py; word97-drawing.doc (OfficeArt floating picture, shapes, text box, group, header shape) by
//! make-word97-drawing.py; word97-shapes.doc (WordArt, a pattern fill, preset shapes, arrowhead sizes, linked text
//! boxes, OLE object previews) by make-word97-shapes.py.
use super::super::{pdf, Alignment, Block, FieldKind, Format, Paragraph, RichDocument, State};

const BASIC: &[u8] = include_bytes!("../../../fixtures/word97-basic.doc");
const TABLE: &[u8] = include_bytes!("../../../fixtures/word97-table.doc");
const PICTURE: &[u8] = include_bytes!("../../../fixtures/word97-picture.doc");
const STORIES: &[u8] = include_bytes!("../../../fixtures/word97-stories.doc");
const LAYOUT: &[u8] = include_bytes!("../../../fixtures/word97-layout.doc");
const DRAWING: &[u8] = include_bytes!("../../../fixtures/word97-drawing.doc");
const SHAPES: &[u8] = include_bytes!("../../../fixtures/word97-shapes.doc");

fn decode(bytes: &[u8]) -> RichDocument {
    RichDocument::decode(bytes, Format::Doc).unwrap()
}

fn paragraphs(s: &State) -> Vec<&Paragraph> {
    s.blocks
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) => Some(p),
            _ => None,
        })
        .collect()
}

fn text(p: &Paragraph) -> String {
    p.runs.iter().map(|r| r.text.as_str()).collect()
}

/// The decoded document saves as DOCX, reopens, and renders to PDF.
fn converts(document: &RichDocument) {
    let docx = document.encode(Format::Docx).unwrap();
    RichDocument::decode(&docx, Format::Docx).unwrap();
    let pdf = pdf::state_pdf(document.state(), &Default::default()).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
}

#[test]
fn basic_text_and_formatting() {
    let document = decode(BASIC);
    let s = document.state();
    let p = paragraphs(s);
    assert_eq!(p.len(), 5);
    assert_eq!(s.blocks.len(), 5);
    assert_eq!(text(p[0]), "Hello bold italic under end.");
    let run = |i: usize, t: &str| p[i].runs.iter().find(|r| r.text == t).unwrap_or_else(|| panic!("run {t}"));
    assert!(run(0, "bold").style.bold && !run(0, "bold").style.italic);
    assert!(run(0, "italic").style.italic && !run(0, "italic").style.bold);
    assert!(run(0, "under").style.underline);
    assert!(!run(0, "Hello ").style.bold && !run(0, "Hello ").style.underline);
    assert_eq!(run(0, "Hello ").style.font, "Times");
    assert_eq!(run(0, "Hello ").style.size_half_points, 24);
    assert_eq!(text(p[1]), "Привет, мир");
    assert_eq!(text(p[2]), "Big centered");
    assert_eq!(p[2].style.alignment, Alignment::Center);
    // textutil writes CSS 24pt as 32-point text (\fs64 in its own RTF export of the file).
    assert_eq!(p[2].runs[0].style.size_half_points, 64);
    assert_eq!(text(p[3]), "Right aligned");
    assert_eq!(p[3].style.alignment, Alignment::Right);
    assert_eq!(p[0].style.alignment, Alignment::Left);
    assert_eq!(p[0].style.after_twips, 240);
    assert_eq!(text(p[4]), "gone red link");
    assert!(run(4, "gone").style.strike);
    assert_eq!(run(4, "red").style.color, Some(0xFB0007));
    assert!(run(4, "link").style.underline);
    let page = &s.sections[0].page;
    assert_eq!((page.width_twips, page.height_twips), (12240, 15840));
    assert_eq!((page.margin_left, page.margin_top), (1800, 1440));
    converts(&document);
}

#[test]
fn table_cells() {
    let document = decode(TABLE);
    let s = document.state();
    assert_eq!(s.blocks.len(), 3);
    let Block::Paragraph(before) = &s.blocks[0] else { panic!("paragraph before") };
    assert_eq!(text(before), "Before");
    let Block::Table(t) = &s.blocks[1] else { panic!("table") };
    assert_eq!(t.rows.len(), 2);
    assert!(t.rows.iter().all(|r| r.len() == 2));
    let cell = |r: usize, c: usize| t.rows[r][c].paragraphs.iter().map(text).collect::<Vec<_>>();
    assert_eq!(cell(0, 0), ["A1"]);
    assert_eq!(cell(0, 1), ["B1"]);
    assert_eq!(cell(1, 0), ["A2"]);
    assert_eq!(cell(1, 1), ["Б2"]);
    assert!(t.rows[1][1].paragraphs[0].runs[0].style.bold);
    assert!(!t.rows[0][0].paragraphs[0].runs[0].style.bold);
    assert_eq!(t.column_widths_twips, [4320, 4320]);
    let Block::Paragraph(after) = &s.blocks[2] else { panic!("paragraph after") };
    assert_eq!(text(after), "After");
    converts(&document);
}

#[test]
fn picture_field_and_breaks() {
    let document = decode(PICTURE);
    let s = document.state();
    assert_eq!(s.blocks.len(), 4);
    let Block::Paragraph(first) = &s.blocks[0] else { panic!() };
    assert_eq!(text(first), "Picture:");
    assert_eq!(first.runs[0].style.size_half_points, 20);
    assert_eq!(first.runs[0].style.font, "Times New Roman");
    let Block::Image(image) = &s.blocks[1] else { panic!("image") };
    assert_eq!(image.mime, "image/png");
    assert!(image.data.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!((image.width_twips, image.height_twips), (1440, 1080));
    let Block::Paragraph(link) = &s.blocks[2] else { panic!() };
    assert_eq!(text(link), "See site now\u{2028}next line");
    let site = link.runs.iter().find(|r| r.text == "site").unwrap();
    assert_eq!(site.link.as_deref(), Some("https://example.com/doc"));
    assert!(site.style.bold);
    assert!(link.runs.iter().filter(|r| r.text != "site").all(|r| r.link.is_none() && !r.style.bold));
    let Block::Paragraph(last) = &s.blocks[3] else { panic!() };
    assert_eq!(text(last), "После разрыва");
    assert!(last.style.page_break_before && !link.style.page_break_before);
    assert!(last.runs[0].style.italic);
    converts(&document);
}

#[test]
fn notes_header_footer_comment_and_text_box() {
    let document = decode(STORIES);
    let s = document.state();
    let body = paragraphs(s);
    assert_eq!(text(body[0]), "Body with note and endnote here.");
    assert_eq!(text(body[1]), "Commented text end.");
    assert_eq!(text(body[2]), "Anchor paragraph.");
    // Footnote and endnote references sit where Word's reference characters were (removed from the text).
    assert_eq!(s.footnotes.len(), 2);
    let (foot, end) = (&s.footnotes[0], &s.footnotes[1]);
    assert!(!foot.endnote && end.endnote);
    assert_eq!((foot.at.paragraph, foot.at.offset), (body[0].id, "Body with note".len()));
    assert_eq!((end.at.paragraph, end.at.offset), (body[0].id, "Body with note and endnote".len()));
    assert_eq!(foot.paragraphs.iter().map(text).collect::<Vec<_>>(), [" Foot text"]);
    assert_eq!(end.paragraphs.iter().map(text).collect::<Vec<_>>(), [" End text"]);
    assert!(foot.citation.is_none() && end.citation.is_none());
    // Header with a PAGE field (its cached "1" is not text) and the footer.
    let section = &s.sections[0];
    assert_eq!(section.header.iter().map(text).collect::<Vec<_>>(), ["Head "]);
    assert_eq!(section.footer.iter().map(text).collect::<Vec<_>>(), ["Foot line"]);
    assert_eq!(s.fields.len(), 1);
    assert_eq!(s.fields[0].kind, FieldKind::PageNumber);
    assert_eq!((s.fields[0].at.paragraph, s.fields[0].at.offset), (section.header[0].id, "Head ".len()));
    // The comment covers its bookmarked range and names its author.
    assert_eq!(s.comments.len(), 1);
    let comment = &s.comments[0];
    assert_eq!(comment.author, "Alice");
    assert_eq!(comment.initials.as_deref(), Some("AB"));
    assert_eq!(comment.text, "Reviewer note");
    assert_eq!((comment.start.paragraph, comment.start.offset), (body[1].id, 0));
    assert_eq!((comment.end.paragraph, comment.end.offset), (body[1].id, "Commented text".len()));
    // The text box follows its anchor paragraph as a framed one-cell table as wide as its shape.
    let anchor = s.blocks.iter().position(|b| matches!(b, Block::Paragraph(p) if p.id == body[2].id)).unwrap();
    let Block::Table(frame) = &s.blocks[anchor + 1] else { panic!("text box frame") };
    assert_eq!(frame.rows.len(), 1);
    assert_eq!(frame.rows[0].len(), 1);
    assert_eq!(frame.rows[0][0].paragraphs.iter().map(text).collect::<Vec<_>>(), ["Box text"]);
    assert!(frame.rows[0][0].border.is_some());
    assert_eq!(frame.column_widths_twips, [2880]);
    // The document stays valid through the project format and renders to PDF.
    let project = document.encode(Format::Project).unwrap();
    assert_eq!(RichDocument::decode(&project, Format::Project).unwrap().state(), s);
    assert!(pdf::state_pdf(s, &Default::default()).unwrap().starts_with(b"%PDF"));
    // Without its metafile pictures (the DOCX writer stores PNG and JPEG only) it saves as .docx with its notes,
    // comment, header field and footer, and reopens with them.
    let mut pictureless = s.clone();
    pictureless.blocks.retain(|b| !matches!(b, Block::Image(_)));
    let docx = RichDocument::encode_snapshot(pictureless, Format::Docx).unwrap();
    let reopened = RichDocument::decode(&docx, Format::Docx).unwrap();
    let r = reopened.state();
    assert_eq!((r.footnotes.len(), r.comments.len(), r.fields.len()), (2, 1, 1));
    assert_eq!(r.comments[0].author, "Alice");
    assert_eq!(r.sections[0].footer.iter().map(text).collect::<Vec<_>>(), ["Foot line"]);
}

#[test]
fn metafile_pictures_pass_through() {
    let document = decode(STORIES);
    let s = document.state();
    let images: Vec<_> = s
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Image(i) => Some(i),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 2);
    // The EMF BLIP was deflate-compressed: the picture is the inflated metafile, starting with its header record.
    let emf = images[0];
    assert_eq!(emf.mime, "image/emf");
    assert_eq!(&emf.data[0..4], &1u32.to_le_bytes());
    assert_eq!(&emf.data[40..44], b" EMF");
    assert_eq!(emf.data.len(), 108);
    assert_eq!((emf.width_twips, emf.height_twips), (2880, 1440));
    // The WMF gains a placeable header from its window extent (1000 x 500 units for 1 x 0.5 inch).
    let wmf = images[1];
    assert_eq!(wmf.mime, "image/wmf");
    assert_eq!(&wmf.data[0..4], &0x9AC6_CDD7u32.to_le_bytes());
    let word = |i: usize| u16::from_le_bytes([wmf.data[i * 2], wmf.data[i * 2 + 1]]);
    assert_eq!([word(3), word(4), word(5), word(6), word(7)], [0, 0, 1000, 500, 1000]);
    assert_eq!((0..10).fold(0, |a, i| a ^ word(i)), word(10));
    assert_eq!((word(11), word(12)), (1, 9));
    assert_eq!((wmf.width_twips, wmf.height_twips), (1440, 720));
}

#[test]
fn placeable_header_without_window_extent() {
    // A WMF without SetWindowExt: the box is the picture size in twips at 1440 units per inch.
    let wmf: Vec<u8> = [1u16, 9, 0x0300, 12, 0, 0, 0, 3, 0, 0, 3, 0, 0]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect();
    let out = super::picture::placeable_for_tests(wmf.clone(), (2000, 1000));
    assert_eq!(&out[22..], &wmf[..]);
    let word = |i: usize| u16::from_le_bytes([out[i * 2], out[i * 2 + 1]]);
    assert_eq!([word(5), word(6), word(7)], [2000, 1000, 1440]);
}

#[test]
fn hyperlink_field_codes() {
    assert_eq!(super::hyperlink(" HYPERLINK \"https://a.example/\" "), Some("https://a.example/".into()));
    assert_eq!(super::hyperlink("HYPERLINK \\l \"_Toc1\""), Some("#_Toc1".into()));
    assert_eq!(super::hyperlink("HYPERLINK \"doc.htm\" \\l \"part\""), Some("doc.htm#part".into()));
    assert_eq!(super::hyperlink(" PAGE "), None);
    assert_eq!(super::hyperlink("HYPERLINK \"\""), None);
}

#[test]
fn rejects_other_input() {
    for bytes in [&b""[..], b"plain text", b"{\\rtf1 x}", b"PK\x03\x04 not a docx", &[0xD0, 0xCF, 0x11, 0xE0][..]] {
        assert!(matches!(RichDocument::decode(bytes, Format::Doc), Err(super::Error::Invalid(_))));
    }
    // A compound file whose WordDocument stream is something else.
    let mut other = BASIC.to_vec();
    let name: Vec<u8> = "WordDocument".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let at = other.windows(name.len()).position(|w| w == name.as_slice()).unwrap();
    other[at] = b'X';
    assert!(RichDocument::decode(&other, Format::Doc).is_err());
}

/// The FIB of a .doc fixture: the first sector of its WordDocument stream (stored in regular sectors).
fn fib_offset(bytes: &[u8]) -> usize {
    bytes.windows(2).enumerate().skip(512).step_by(512).find(|(_, w)| *w == [0xEC, 0xA5]).unwrap().0
}

#[test]
fn rejects_encrypted_and_old_versions() {
    let at = fib_offset(BASIC);
    let mut encrypted = BASIC.to_vec();
    encrypted[at + 11] |= 0x01;
    assert_eq!(
        RichDocument::decode(&encrypted, Format::Doc).err(),
        Some(super::Error::Unsupported("encrypted Word document".into()))
    );
    let mut word6 = BASIC.to_vec();
    word6[at..at + 4].copy_from_slice(&[0xDC, 0xA5, 0x65, 0x00]);
    assert_eq!(
        RichDocument::decode(&word6, Format::Doc).err(),
        Some(super::Error::Unsupported("Word 6/95 documents are not supported".into()))
    );
}

#[test]
fn truncated_and_damaged_input_fails_cleanly() {
    for fixture in [BASIC, TABLE, PICTURE, STORIES, DRAWING] {
        for len in (0..fixture.len()).step_by(97) {
            let _ = RichDocument::decode(&fixture[..len], Format::Doc);
        }
        // Deterministic byte damage: every result must be an error or a valid document, never a panic.
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        for _ in 0..1500 {
            let mut damaged = fixture.to_vec();
            for _ in 0..1 + (seed % 4) as usize {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let at = (seed % damaged.len() as u64) as usize;
                damaged[at] = (seed >> 32) as u8;
            }
            if let Ok(document) = RichDocument::decode(&damaged, Format::Doc) {
                assert!(!document.state().blocks.is_empty());
            }
        }
    }
}

#[test]
fn sector_chain_cycle_is_an_error() {
    // Point the first FAT entry of the directory's sector at itself.
    let mut looped = PICTURE.to_vec();
    let fat = 512;
    let dir = u32::from_le_bytes(looped[48..52].try_into().unwrap()) as usize;
    looped[fat + dir * 4..fat + dir * 4 + 4].copy_from_slice(&(dir as u32).to_le_bytes());
    assert!(matches!(RichDocument::decode(&looped, Format::Doc), Err(super::Error::Invalid(_))));
    // A FAT sector count far beyond the file.
    let mut huge = PICTURE.to_vec();
    huge[44..48].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(RichDocument::decode(&huge, Format::Doc).is_err());
}

/// Decodes every path listed in the file `DOC42_SURVEY` and prints only counts (no document text).
#[test]
#[ignore]
fn survey() {
    let list = std::fs::read_to_string(std::env::var("DOC42_SURVEY").unwrap()).unwrap();
    for (n, path) in list.lines().enumerate() {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let started = std::time::Instant::now();
        let result = std::panic::catch_unwind(|| RichDocument::decode(&bytes, Format::Doc));
        let ms = started.elapsed().as_millis();
        match result {
            Err(_) => println!("{n}: PANIC"),
            Ok(Err(e)) => println!("{n}: ERR {e}"),
            Ok(Ok(d)) => {
                let s = d.state();
                let count = |f: fn(&Block) -> bool| s.blocks.iter().filter(|b| f(b)).count();
                let chars: usize = s.blocks.iter().map(|b| match b {
                    Block::Paragraph(p) => p.runs.iter().map(|r| r.text.chars().count()).sum(),
                    _ => 0,
                }).sum();
                let docx = d.encode(Format::Docx).map(|_| "ok").unwrap_or("docx-fail");
                let pdf = super::super::pdf::state_pdf(s, &Default::default()).map(|_| "ok").unwrap_or("pdf-fail");
                let lists = s.blocks.iter().filter(|b| matches!(b, Block::Paragraph(p) if p.style.list.is_some())).count();
                let numbered = s.blocks.iter().filter(|b| matches!(b, Block::Paragraph(p) if p.style.list.as_ref().is_some_and(|l| l.numbered))).count();
                let headings = s.blocks.iter().filter(|b| matches!(b, Block::Paragraph(p) if p.style.outline_level.is_some())).count();
                let links: usize = s.blocks.iter().map(|b| match b { Block::Paragraph(p) => p.runs.iter().filter(|r| r.link.is_some()).count(), _ => 0 }).sum();
                println!(
                    "{n}: paras {} tables {} images {} chars {chars} {ms}ms docx {docx} pdf {pdf} lists {lists} numbered {numbered} headings {headings} links {links}",
                    count(|b| matches!(b, Block::Paragraph(_))),
                    count(|b| matches!(b, Block::Table(_))),
                    count(|b| matches!(b, Block::Image(_))),
                );
            }
        }
    }
}

#[test]
fn sections_header_variants_fields_and_repeated_rows() {
    let document = decode(LAYOUT);
    let s = document.state();
    // Two sections: the second starts with its own page and its own odd header; the rest it takes from the first.
    assert_eq!(s.sections.len(), 2, "{:?}", s.sections.iter().map(|x| x.start_block).collect::<Vec<_>>());
    assert_eq!((s.sections[0].page.width_twips, s.sections[0].page.height_twips), (11906, 16838));
    let joined = |p: &[Paragraph]| p.iter().map(text).collect::<Vec<_>>().join("|");
    assert_eq!(joined(&s.sections[0].header), "Odd head");
    assert_eq!(joined(&s.sections[1].header), "Second head");
    assert_eq!(joined(&s.sections[1].footer), "Page ");
    let first = &s.layout.section_headers[&0];
    assert!(first.title_page);
    assert_eq!(joined(first.first_header.as_ref().unwrap()), "First head");
    assert_eq!(joined(first.first_footer.as_ref().unwrap()), "First foot ");
    assert_eq!(joined(first.even_header.as_ref().unwrap()), "Even head");
    assert!(s.layout.even_and_odd_headers, "the DOP's fFacingPages");
    let second = &s.layout.section_headers[&1];
    assert!(!second.title_page && joined(second.even_header.as_ref().unwrap()) == "Even head");
    // DATE and TIME in the body and the first footer are fields; their cached results are not text.
    let body = paragraphs(s);
    assert_eq!(text(body[0]), "Printed  at .");
    let kinds: Vec<String> = s.fields.iter().map(|f| format!("{:?}", f.kind)).collect();
    assert!(kinds.contains(&"Date".to_string()) && kinds.iter().any(|k| k.contains("TIME")), "{kinds:?}");
    assert_eq!(s.fields.iter().filter(|f| f.kind == FieldKind::Date).count(), 2, "{kinds:?}");
    // The first row repeats on every page the table continues on.
    let table = s.blocks.iter().find_map(|b| if let Block::Table(t) = b { Some(t) } else { None }).unwrap();
    assert_eq!(table.rows.len(), 31);
    assert_eq!(s.layout.header_rows.get(&table.id), Some(&1));
    let options = pdf::PdfOptions::default().with_date(2026, 12, 8).with_time(14, 30);
    let pages = pdf::state_layout_with(s, &options).unwrap().pages;
    let page_text = |page: &pdf::layout::Page| {
        page.items
            .iter()
            .filter_map(|i| if let pdf::layout::Item::Text { text, .. } = i { Some(text.as_str()) } else { None })
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let texts: Vec<String> = pages.iter().map(page_text).collect();
    assert!(texts[0].contains("First head") && texts[0].contains("2026") && texts[0].contains("14:30"), "{}", texts[0]);
    assert!(texts[1].contains("Even head") && texts[1].contains("Even foot"), "{}", texts[1]);
    let table_pages: Vec<&String> = texts.iter().filter(|t| t.contains("Row ")).collect();
    assert!(table_pages.len() >= 2 && table_pages.iter().all(|t| t.contains("Name") && t.contains("Value")), "{table_pages:?}");
    let last = texts.last().unwrap();
    assert!(last.contains("Section two text") && (last.contains("Second head") || last.contains("Even head")), "{last}");
    // The DOC42 project format keeps both sections and their headers (DOCX, ODT and RTF are written with one).
    let project = RichDocument::decode(&document.encode(Format::Project).unwrap(), Format::Project).unwrap();
    assert_eq!(project.state().sections, s.sections);
    assert_eq!(project.state().layout, s.layout);
}

#[test]
fn floating_pictures_and_drawn_shapes() {
    use crate::rich::extras::{Anchor, AnchorFrom, Arrowhead, Crop, Gradient, LineDash, Shape, ShapeKind, Wrap};
    let document = decode(DRAWING);
    let s = document.state();
    let body = paragraphs(s);
    let texts: Vec<String> = body.iter().map(|p| text(p)).collect();
    assert_eq!(texts, ["Floating picture anchors here.", "Shapes anchor here.", "Text box and group anchor.", "End"]);
    // The floating picture is an image block before its anchor paragraph, placed from the page with square wrapping;
    // its PNG was delay-loaded from the WordDocument stream and an eighth is cut from its left side.
    assert_eq!(s.blocks.len(), 5, "no framed table for the text box: {:?}", s.blocks.iter().map(std::mem::discriminant).collect::<Vec<_>>());
    let Block::Image(image) = &s.blocks[0] else { panic!("floating image block first") };
    assert!(matches!(&s.blocks[1], Block::Paragraph(p) if p.id == body[0].id));
    assert_eq!(image.mime, "image/png");
    assert!(image.data.starts_with(b"\x89PNG\r\n\x1a\n") && image.data.ends_with(b"IEND\xaeB`\x82"));
    assert!(DRAWING.windows(image.data.len()).any(|w| w == image.data.as_slice()), "the stored PNG, unchanged");
    let decoded = image::load_from_memory(&image.data).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (4, 3));
    assert_eq!((image.width_twips, image.height_twips), (1440, 1080));
    let page = |x, y, wrap| Anchor { x_twips: x, y_twips: y, x_from: AnchorFrom::Page, y_from: AnchorFrom::Page, wrap };
    let para = |x, y, wrap| Anchor { x_twips: x, y_twips: y, x_from: AnchorFrom::Paragraph, y_from: AnchorFrom::Paragraph, wrap };
    assert_eq!(s.layout.floats.len(), 1);
    assert_eq!(s.layout.floats[&image.id], page(1440, 2160, Wrap::Square));
    assert_eq!(s.layout.crops.get(&image.id), Some(&Crop { left: 12_500, ..Crop::default() }));
    assert!(s.layout.anchored_pictures.is_empty());
    // Six shapes: five anchored in the body (one of them a group member) and an ellipse in the header.
    assert_eq!(s.layout.shapes.len(), 6, "{:#?}", s.layout.shapes);
    let find = |anchor: u64, kind: ShapeKind, x: i32| -> &Shape {
        s.layout
            .shapes
            .iter()
            .find(|sh| sh.anchor == anchor && sh.kind == kind && sh.position.x_twips == x)
            .unwrap_or_else(|| panic!("{kind:?} at {x} on {anchor}: {:#?}", s.layout.shapes))
    };
    let rect = find(body[1].id, ShapeKind::Rectangle, 360);
    assert_eq!(rect.position, para(360, 120, Wrap::InFront));
    assert_eq!((rect.width_twips, rect.height_twips), (2880, 1440));
    assert_eq!(rect.fill, Some(0xFF0000));
    assert_eq!(rect.gradient, Some(Gradient { to: 0x0000FF, angle: 180 }));
    assert_eq!((rect.stroke, rect.stroke_twips, rect.dash), (Some(0x008000), 40, LineDash::Dash));
    assert_eq!((rect.head, rect.tail, rect.flip), (Arrowhead::None, Arrowhead::None, false));
    let ellipse = find(body[1].id, ShapeKind::Ellipse, 720);
    assert_eq!(
        ellipse.position,
        Anchor { x_twips: 720, y_twips: 0, x_from: AnchorFrom::Margin, y_from: AnchorFrom::Margin, wrap: Wrap::TopBottom }
    );
    assert_eq!((ellipse.width_twips, ellipse.height_twips), (1440, 1080));
    assert_eq!((ellipse.fill, ellipse.gradient, ellipse.stroke, ellipse.stroke_twips), (None, None, Some(0), 15));
    assert_eq!(ellipse.dash, LineDash::Solid);
    let line = find(body[1].id, ShapeKind::Line, 0);
    assert_eq!(line.position, para(0, 240, Wrap::Behind));
    assert_eq!((line.width_twips, line.height_twips), (2880, 720));
    assert_eq!((line.fill, line.stroke, line.stroke_twips, line.flip), (None, Some(0), 20, true));
    assert_eq!((line.head, line.tail), (Arrowhead::Stealth, Arrowhead::Triangle));
    let text_box = find(body[2].id, ShapeKind::TextBox, 4320);
    assert_eq!(text_box.position, para(4320, 0, Wrap::Square));
    assert_eq!((text_box.width_twips, text_box.height_twips), (2880, 1440));
    assert_eq!((text_box.fill, text_box.stroke), (Some(0xFFFFCC), Some(0)));
    assert_eq!(text_box.paragraphs.iter().map(text).collect::<Vec<_>>(), ["Bold box text"]);
    let runs = &text_box.paragraphs[0].runs;
    assert_eq!(runs.iter().map(|r| (r.text.as_str(), r.style.bold)).collect::<Vec<_>>(), [("Bold", true), (" box text", false)]);
    // The group member: its child anchor (500, 0)-(1000, 500) of the group's 1000 x 1000 space, mapped onto the
    // group's 2000 x 1000 twips at (2880, 0).
    let member = find(body[2].id, ShapeKind::Rectangle, 3880);
    assert_eq!(member.position, para(3880, 0, Wrap::InFront));
    assert_eq!((member.width_twips, member.height_twips), (1000, 500));
    assert_eq!((member.fill, member.stroke, member.stroke_twips), (Some(0xFFFFFF), Some(0), 15));
    // The header's ellipse is anchored to the header paragraph.
    let header = &s.sections[0].header;
    assert_eq!(header.iter().map(text).collect::<Vec<_>>(), ["Header text"]);
    let in_header = find(header[0].id, ShapeKind::Ellipse, 0);
    assert_eq!(in_header.position, page(0, 0, Wrap::InFront));
    assert_eq!((in_header.width_twips, in_header.height_twips, in_header.fill), (720, 720, Some(0x00FF00)));
    // Ids are fresh and unique; the document stays valid through the project format.
    let mut ids: Vec<u64> = s.layout.shapes.iter().map(|sh| sh.id).chain(text_box.paragraphs.iter().map(|p| p.id)).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 7);
    assert!(ids.iter().all(|id| *id > 0 && *id < s.next_id));
    let project = document.encode(Format::Project).unwrap();
    assert_eq!(RichDocument::decode(&project, Format::Project).unwrap().state(), s);

    // The print layout draws the picture at its page position (offsets are from the text area: margins of 1800
    // and 1440 twips), the shapes, and the text box's text.
    let pages = pdf::state_layout(s).unwrap().pages;
    let items = &pages[0].items;
    let pictures: Vec<(f64, f64, f64, f64)> = items
        .iter()
        .filter_map(|i| if let pdf::layout::Item::Picture { x, y, w, h, .. } = i { Some((*x, *y, *w, *h)) } else { None })
        .collect();
    let near = |a: f64, b: f64| (a - b).abs() < 1.0;
    assert!(pictures.iter().any(|p| near(p.0, -18.0) && near(p.1, 36.0) && near(p.2, 72.0) && near(p.3, 54.0)), "{pictures:?}");
    // The rectangle (144 x 72 points), the ellipse (72 x 54), the line and the group member are drawn as pictures.
    assert!(pictures.iter().any(|p| near(p.2, 144.0 + 2.0) || near(p.2, 144.0)), "{pictures:?}");
    assert!(pictures.len() >= 5, "{pictures:?}");
    let page_text: String = items
        .iter()
        .filter_map(|i| if let pdf::layout::Item::Text { text, .. } = i { Some(text.as_str()) } else { None })
        .collect::<Vec<_>>()
        .join(" ");
    assert!(page_text.contains("Bold") && page_text.contains("box") && page_text.contains("Header"), "{page_text}");
    // The header's ellipse is drawn at the page's top-left corner (the text area starts 90 and 72 points in).
    assert!(pictures.iter().any(|p| p.0 < -80.0 && p.1 < -60.0 && p.2 >= 36.0 && p.2 < 40.0), "{pictures:?}");

    // Saved as .docx and reopened, the floating picture and the shapes (the header's too) keep their kinds,
    // positions and sizes.
    let saved = s.clone();
    let docx = RichDocument::encode_snapshot(saved.clone(), Format::Docx).unwrap();
    let reopened = RichDocument::decode(&docx, Format::Docx).unwrap();
    let r = reopened.state();
    let images: Vec<_> = r.blocks.iter().filter_map(|b| if let Block::Image(i) = b { Some(i) } else { None }).collect();
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].data, image.data);
    assert_eq!((images[0].width_twips, images[0].height_twips), (1440, 1080));
    assert_eq!(r.layout.floats.get(&images[0].id), Some(&page(1440, 2160, Wrap::Square)));
    assert_eq!(r.layout.crops.get(&images[0].id), Some(&Crop { left: 12_500, ..Crop::default() }));
    let key = |sh: &Shape| (format!("{:?}", sh.kind), sh.position, sh.width_twips, sh.height_twips, sh.fill, sh.stroke);
    let mut before: Vec<_> = saved.layout.shapes.iter().map(key).collect();
    let mut after: Vec<_> = r.layout.shapes.iter().map(key).collect();
    before.sort_by_key(|k| format!("{k:?}"));
    after.sort_by_key(|k| format!("{k:?}"));
    assert_eq!(after, before);
    let reopened_box = r.layout.shapes.iter().find(|sh| sh.kind == ShapeKind::TextBox).unwrap();
    assert_eq!(reopened_box.paragraphs[0].runs[0].text, "Bold");
    assert!(reopened_box.paragraphs[0].runs[0].style.bold);
    let reopened_line = r.layout.shapes.iter().find(|sh| sh.kind == ShapeKind::Line).unwrap();
    assert!(reopened_line.flip);
    // The gradient, the dash pattern and the arrowheads survive too.
    let reopened_rect = r.layout.shapes.iter().find(|sh| sh.kind == ShapeKind::Rectangle && sh.position.x_twips == 360).unwrap();
    assert_eq!((reopened_rect.gradient, reopened_rect.dash), (Some(Gradient { to: 0x0000FF, angle: 180 }), LineDash::Dash));
    assert_eq!((reopened_rect.stroke_twips, reopened_line.stroke_twips), (40, 20));
    assert_eq!((reopened_line.head, reopened_line.tail), (Arrowhead::Stealth, Arrowhead::Triangle));
    let reopened_header = &r.sections[0].header;
    assert!(
        r.layout.shapes.iter().any(|sh| sh.anchor == reopened_header[0].id && sh.kind == ShapeKind::Ellipse && sh.fill == Some(0x00FF00)),
        "{:#?}",
        r.layout.shapes
    );
}

#[test]
fn dib_blips_become_png() {
    // A 3 x 2 24-bit bottom-up DIB (rows padded to 12 bytes): bottom row blue, top row red.
    let mut dib = Vec::new();
    for v in [40u32, 3, 2] {
        dib.extend(v.to_le_bytes());
    }
    dib.extend(1u16.to_le_bytes());
    dib.extend(24u16.to_le_bytes());
    dib.extend([0u8; 24]);
    for (b, g, r) in [(255u8, 0u8, 0u8), (0, 0, 255)] {
        for _ in 0..3 {
            dib.extend([b, g, r]);
        }
        dib.extend([0u8; 3]);
    }
    let mut body = vec![0u8; 16];
    body.push(0xFF);
    body.extend(&dib);
    let mut record = vec![0x80, 0x7A, 0x1F, 0xF0];
    record.extend((body.len() as u32).to_le_bytes());
    record.extend(&body);
    let picture = super::picture::blip(&record, (300, 200)).unwrap();
    assert_eq!((picture.mime, picture.width_twips, picture.height_twips), ("image/png", 300, 200));
    let image = image::load_from_memory(&picture.data).unwrap().to_rgb8();
    assert_eq!(image.dimensions(), (3, 2));
    assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0]);
    assert_eq!(image.get_pixel(2, 1).0, [0, 0, 255]);
    // A truncated bitmap is not a picture.
    let short = &record[..record.len() - 4];
    let mut short = short.to_vec();
    short[4..8].copy_from_slice(&((body.len() - 4) as u32).to_le_bytes());
    assert!(super::picture::blip(&short, (300, 200)).is_none());
}

#[test]
fn word_art_fills_presets_linked_boxes_and_ole_previews() {
    use crate::rich::extras::{Arrowhead, ArrowSize, Shape, ShapeKind};
    let document = decode(SHAPES);
    let s = document.state();
    let body = paragraphs(s);
    let texts: Vec<String> = body.iter().map(|p| text(p)).collect();
    // An inline picture is an image block of its own, between the text before and after it.
    assert_eq!(texts, ["WordArt and pattern here.", "Shapes and line.", "Linked boxes.", "Object ", " shown.", "Meta ", " too.", "End"]);
    let at = |x: i32, y: i32| -> &Shape {
        s.layout
            .shapes
            .iter()
            .find(|sh| sh.position.x_twips == x && sh.position.y_twips == y)
            .unwrap_or_else(|| panic!("shape at {x},{y}: {:#?}", s.layout.shapes))
    };
    assert_eq!(s.layout.shapes.len(), 8, "{:#?}", s.layout.shapes);
    // WordArt: a text box without fill or outline holding its styled, centred text.
    let art = at(0, 0);
    assert_eq!((art.kind, art.anchor, art.fill, art.stroke_twips), (ShapeKind::TextBox, body[0].id, None, 0));
    assert_eq!(art.paragraphs.len(), 1);
    let run = &art.paragraphs[0].runs[0];
    assert_eq!(run.text, "Hello Art");
    assert_eq!((run.style.font.as_str(), run.style.size_half_points, run.style.bold, run.style.italic), ("Arial", 40, true, false));
    assert_eq!(run.style.color, Some(0xFF0000));
    assert_eq!(art.paragraphs[0].style.alignment, Alignment::Center);
    // The pattern's dark quarter is red, the rest blue.
    assert_eq!(at(3000, 0).fill, Some(0x4000BF));
    // And it is kept as a pattern: the 2 x 2 bitmap tiles the 8 x 8 cells, its dark cell red.
    let cells = [0xAA, 0x00, 0xAA, 0x00, 0xAA, 0x00, 0xAA, 0x00];
    assert_eq!(at(3000, 0).pattern, Some(crate::rich::FillPattern { cells, fore: 0xFF0000, back: 0x0000FF }));
    assert_eq!(art.warp, None, "plain-text WordArt (type 136) is not bent");
    assert_eq!(at(0, 1600).kind, ShapeKind::Triangle);
    assert_eq!(at(1600, 1600).kind, ShapeKind::Star);
    assert_eq!((at(3200, 1600).kind, at(3200, 1600).fill), (ShapeKind::RightArrow, Some(0x0000FF)));
    let line = at(0, 3200);
    assert_eq!((line.kind, line.head, line.tail), (ShapeKind::Line, Arrowhead::Triangle, Arrowhead::Stealth));
    assert_eq!((line.head_width, line.head_length, line.tail_width, line.tail_length), (ArrowSize::Small, ArrowSize::Small, ArrowSize::Large, ArrowSize::Large));
    // The linked boxes each show their own piece of the story.
    let box_text = |sh: &Shape| sh.paragraphs.iter().map(text).collect::<Vec<_>>().join("|");
    assert_eq!(box_text(at(0, 3400)), "First box");
    assert!(box_text(at(3000, 3400)).starts_with("Second box"), "{}", box_text(at(3000, 3400)));
    // Paragraph ids stay unique across the body and the shapes.
    let mut ids: Vec<u64> = body.iter().map(|p| p.id).chain(s.layout.shapes.iter().flat_map(|sh| sh.paragraphs.iter().map(|p| p.id))).collect();
    let count = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), count);
    // The OLE objects show their previews: a DIB from the presentation stream and a WMF from the METAFILEPICT.
    let images: Vec<_> = s.blocks.iter().filter_map(|b| if let Block::Image(i) = b { Some(i) } else { None }).collect();
    assert_eq!(images.len(), 2);
    assert_eq!((images[0].mime.as_str(), images[0].width_twips, images[0].height_twips), ("image/png", 1440, 720));
    let decoded = image::load_from_memory(&images[0].data).unwrap().to_rgb8();
    assert_eq!((decoded.width(), decoded.height(), decoded.get_pixel(1, 1).0), (2, 2, [0, 255, 0]));
    assert_eq!((images[1].mime.as_str(), images[1].width_twips, images[1].height_twips), ("image/wmf", 720, 1440));
    assert_eq!(&images[1].data[..4], &[0xD7, 0xCD, 0xC6, 0x9A]);
    // Each preview stands where its object is.
    let between = |a: u64, b: u64| {
        s.blocks.windows(3).any(|w| matches!(w, [Block::Paragraph(p), Block::Image(_), Block::Paragraph(q)] if p.id == a && q.id == b))
    };
    assert!(between(body[3].id, body[4].id) && between(body[5].id, body[6].id));
    converts(&document);
    let layout = pdf::state_layout(s).unwrap();
    assert!(!layout.pages.is_empty());
}

/// Field-level number formats were not read (the section's format applied). The even footer's `PAGE \* roman` and
/// `NUMPAGES \* ALPHABETIC` keep their formats, print in them, and are written back to Word, RTF and OpenDocument.
#[test]
fn field_number_formats_of_page_fields() {
    use super::super::PageNumberFormat;
    let document = decode(LAYOUT);
    let s = document.state();
    let even = s.layout.section_headers[&0].even_footer.as_ref().unwrap();
    assert_eq!(text(&even[0]), "Even foot  of ");
    let formats: Vec<(FieldKind, Option<PageNumberFormat>)> = s
        .fields
        .iter()
        .filter(|f| f.at.paragraph == even[0].id)
        .map(|f| (f.kind.clone(), s.layout.field_formats.get(&f.id).copied()))
        .collect();
    assert_eq!(
        formats,
        [(FieldKind::PageNumber, Some(PageNumberFormat::LowerRoman)), (FieldKind::PageCount, Some(PageNumberFormat::UpperLetter))]
    );
    let page_text = |page: &pdf::layout::Page| {
        page.items
            .iter()
            .filter_map(|i| if let pdf::layout::Item::Text { text, .. } = i { Some(text.as_str()) } else { None })
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let pages = pdf::state_layout(s).unwrap().pages;
    let count = pages.len();
    let letters = PageNumberFormat::UpperLetter.format(count);
    let second = page_text(&pages[1]);
    assert!(second.contains(&format!("Even foot ii of {letters}")), "{second}");
    // The odd footer's PAGE field has no format of its own: decimal, the section's format.
    let third = page_text(&pages[2]);
    assert!(third.contains("Page 3"), "{third}");
    for format in [Format::Docx, Format::Rtf, Format::Odt] {
        let again = RichDocument::decode(&document.encode(format).unwrap(), format).unwrap();
        let mut found: Vec<PageNumberFormat> = again.state().layout.field_formats.values().copied().collect();
        found.sort_by_key(|f| *f as u8);
        // The second section's inherited even footer may be written as its own copy.
        found.dedup();
        assert_eq!(found, [PageNumberFormat::LowerRoman, PageNumberFormat::UpperLetter], "{format:?}");
        // The fields are page fields again, not instructions.
        assert!(again.state().fields.iter().all(|f| !matches!(&f.kind, FieldKind::Custom(i) if i.starts_with("PAGE") || i.starts_with("NUMPAGES"))), "{format:?}");
        let pages = pdf::state_layout(again.state()).unwrap().pages;
        let texts: Vec<String> = pages.iter().map(page_text).collect();
        assert!(texts.iter().any(|t| t.contains(&format!("ii of {}", PageNumberFormat::UpperLetter.format(pages.len())))), "{format:?}: {texts:?}");
    }
}
