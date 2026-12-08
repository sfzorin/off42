//! Importers fill `State::layout` (first-page and even headers, floating and cropped pictures, repeated table
//! rows, fields, list formats and shapes) and writers keep it on save. Fixtures: fixtures/make-layout-fixtures.py.
use super::extras::{AnchorFrom, ShapeKind, Wrap};
use super::pdf::layout::{Item, Page};
use super::*;

fn texts(page: &Page) -> String {
    page.items
        .iter()
        .filter_map(|i| match i {
            Item::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn options() -> PdfOptions {
    PdfOptions::default().with_date(2026, 12, 8).with_time(14, 30).with_file_name("layout-features.odt")
}

fn markers(s: &State) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut counters = super::pdf::flow_markers(s);
    for b in &s.blocks {
        if let Block::Paragraph(p) = b {
            if p.style.list.is_some() {
                out.push((counters.remove(0), p.runs.iter().map(|r| r.text.as_str()).collect()));
            }
        }
    }
    out
}

/// What every importer of the layout fixture must read, and every writer keep.
fn check_layout_features(s: &State, format: &str, shapes: bool) {
    let variants = s.layout.section_headers.get(&0).unwrap_or_else(|| panic!("{format}: header variants"));
    assert!(variants.title_page, "{format}");
    assert!(s.layout.even_and_odd_headers, "{format}");
    let floats: Vec<_> = s.layout.floats.iter().collect();
    assert_eq!(floats.len(), 1, "{format}: {floats:?}");
    let (id, anchor) = floats[0];
    assert_eq!(anchor.wrap, Wrap::Square, "{format}");
    assert!((anchor.x_twips - 2835).abs() <= 3 && (anchor.y_twips - 283).abs() <= 3, "{format}: {anchor:?}");
    assert_eq!((anchor.x_from, anchor.y_from), (AnchorFrom::Paragraph, AnchorFrom::Paragraph), "{format}");
    let crop = s.layout.crops.get(id).unwrap_or_else(|| panic!("{format}: crop"));
    assert!((crop.left - 33_333).abs() < 200 && crop.top == 0 && crop.right == 0, "{format}: {crop:?}");
    assert_eq!(s.layout.header_rows.values().copied().collect::<Vec<_>>(), [1], "{format}");
    let fields: Vec<String> = s.fields.iter().map(|f| format!("{:?}", f.kind)).collect();
    assert!(fields.iter().any(|f| f == "Date") && fields.iter().any(|f| f.contains("TIME")), "{format}: {fields:?}");
    if shapes {
        let kinds: Vec<ShapeKind> = s.layout.shapes.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [ShapeKind::Rectangle, ShapeKind::Line, ShapeKind::TextBox], "{format}");
        let rect = &s.layout.shapes[0];
        assert_eq!((rect.fill, rect.stroke, rect.position.wrap), (Some(0x00ff00), Some(0), Wrap::InFront), "{format}");
        assert!(s.layout.shapes[1].flip && s.layout.shapes[1].position.wrap == Wrap::Behind, "{format}");
        let text: String = s.layout.shapes[2].paragraphs[0].runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(text, "Text in a box", "{format}");
    }
}

/// The printed pages of the fixture: first, even and odd headers, the repeated table row, fields and the
/// picture.
fn check_printed(s: &State, format: &str) {
    let pages = pdf::state_layout_with(s, &options()).unwrap().pages;
    assert!(pages.len() >= 4, "{format}: {} pages", pages.len());
    let t: Vec<String> = pages.iter().map(texts).collect();
    assert!(t[0].contains("First header") && t[0].contains("First footer") && !t[0].contains("Odd header"), "{format}: {}", t[0]);
    assert!(t[1].contains("Even header") && t[1].contains("Even page 2"), "{format}: {}", t[1]);
    assert!(t[2].contains("Odd header") && t[2].contains("Page 3"), "{format}: {}", t[2]);
    assert!(t[0].contains("2026") && t[0].contains("14:30"), "{format}: DATE and TIME fields print: {}", t[0]);
    let table_pages: Vec<&String> = t.iter().filter(|p| p.contains("Row ")).collect();
    assert!(table_pages.len() >= 2 && table_pages.iter().all(|p| p.contains("Name Value")), "{format}: {table_pages:?}");
    let pictures = pages[0].items.iter().filter(|i| matches!(i, Item::Picture { .. })).count();
    assert!(pictures >= 1, "{format}");
}

#[test]
fn odt_reads_layout_features_and_keeps_them_on_save() {
    let bytes = include_bytes!("../../fixtures/layout-features.odt");
    let doc = RichDocument::decode(bytes, Format::Odt).unwrap();
    let s = doc.state();
    check_layout_features(s, "odt", true);
    check_printed(s, "odt");
    let lists = markers(s);
    assert_eq!(
        lists.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(),
        ["(c)", "(d)", "d.I.", "d.II."],
        "{lists:?}"
    );
    // Saved again as ODT (from the original package and from scratch) nothing is lost.
    let again = RichDocument::decode(&doc.encode(Format::Odt).unwrap(), Format::Odt).unwrap();
    check_layout_features(again.state(), "odt resaved", true);
    assert_eq!(markers(again.state()).iter().map(|(m, _)| m.clone()).collect::<Vec<_>>(), lists.iter().map(|(m, _)| m.clone()).collect::<Vec<_>>());
    let mut fresh = s.clone();
    fresh.odt_parts.clear();
    fresh.odt_source_page = None;
    fresh.odt_source_headers = None;
    fresh.odt_source_header_fields = None;
    let fresh = RichDocument::decode(&RichDocument::encode_snapshot(fresh, Format::Odt).unwrap(), Format::Odt).unwrap();
    check_layout_features(fresh.state(), "odt written from scratch", true);
    check_printed(fresh.state(), "odt written from scratch");
}

#[test]
fn rtf_reads_layout_features_and_keeps_them_on_save() {
    let bytes = include_bytes!("../../fixtures/layout-features.rtf");
    let doc = RichDocument::decode(bytes, Format::Rtf).unwrap();
    let s = doc.state();
    check_layout_features(s, "rtf", true);
    check_printed(s, "rtf");
    let lists: Vec<String> = markers(s).into_iter().map(|(m, _)| m).collect();
    assert_eq!(lists, ["(c)", "(d)", "d.I.", "d.II."]);
    let again = RichDocument::decode(&doc.encode(Format::Rtf).unwrap(), Format::Rtf).unwrap();
    check_layout_features(again.state(), "rtf resaved", true);
    check_printed(again.state(), "rtf resaved");
    assert_eq!(markers(again.state()).into_iter().map(|(m, _)| m).collect::<Vec<_>>(), lists);
    // The editing view (RichEdit) shows the text without drawings, and an edit keeps them. RichEdit does not edit
    // documents with fields in the body text, so the date line goes first.
    let mut plain = s.clone();
    let Block::Paragraph(date_line) = plain.blocks.remove(0) else { panic!("the date line") };
    let date_line = date_line.id;
    plain.fields.retain(|f| f.at.paragraph != date_line);
    let mut edited = RichDocument::decode(&RichDocument::encode_snapshot(plain, Format::Rtf).unwrap(), Format::Rtf).unwrap();
    let before = edited.state().layout.clone();
    assert!(!before.shapes.is_empty() && !before.floats.is_empty() && !before.section_headers.is_empty());
    let view = edited.rich_edit_projection().unwrap();
    assert!(!String::from_utf8_lossy(&view).contains("\\shp"), "RichEdit gets no drawings");
    edited.apply_rich_edit_projection(&view, (0, 0)).unwrap();
    assert_eq!(edited.state().layout, before, "an edit in RichEdit keeps the layout details");
}

#[test]
fn docx_reads_layout_features_and_keeps_them_on_save() {
    let bytes = include_bytes!("../../fixtures/layout-features.docx");
    let doc = RichDocument::decode(bytes, Format::Docx).unwrap();
    let s = doc.state();
    check_layout_features(s, "docx", true);
    check_printed(s, "docx");
    let lists: Vec<String> = markers(s).into_iter().map(|(m, _)| m).collect();
    assert_eq!(lists, ["(c)", "(d)", "d.I.", "d.II."]);
    let saved = doc.encode(Format::Docx).unwrap();
    let again = RichDocument::decode(&saved, Format::Docx).unwrap();
    check_layout_features(again.state(), "docx resaved", true);
    check_printed(again.state(), "docx resaved");
    assert_eq!(markers(again.state()).into_iter().map(|(m, _)| m).collect::<Vec<_>>(), lists);
    // Written from scratch (no Word package to start from), and converted to and from the other formats.
    let mut fresh = s.clone();
    fresh.docx_parts.clear();
    let fresh = RichDocument::decode(&RichDocument::encode_snapshot(fresh, Format::Docx).unwrap(), Format::Docx).unwrap();
    check_layout_features(fresh.state(), "docx written from scratch", true);
    check_printed(fresh.state(), "docx written from scratch");
    let rtf = RichDocument::decode(include_bytes!("../../fixtures/layout-features.rtf"), Format::Rtf).unwrap();
    let converted = RichDocument::decode(&rtf.encode(Format::Docx).unwrap(), Format::Docx).unwrap();
    check_layout_features(converted.state(), "rtf saved as docx", true);
    check_printed(converted.state(), "rtf saved as docx");
}
