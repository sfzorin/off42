//! Cell alignment and wrapping through native and patched XLSX/ODS saves; detaching an opened Office file.
use super::*;
fn cell(r: usize, c: usize) -> Range {
    Range { top: r, left: c, bottom: r, right: c }
}
fn aligned(book: &mut Workbook) {
    book.update_style(cell(0, 0), |s| CellStyle { align: 2, valign: 1, wrap: true, ..s.clone() }).unwrap();
    book.update_style(cell(1, 0), |s| CellStyle { align: 3, valign: 2, ..s.clone() }).unwrap();
}
fn check(book: &Workbook) {
    let a = book.style(0, 0).unwrap();
    assert_eq!((a.align, a.valign, a.wrap), (2, 1, true));
    let b = book.style(1, 0).unwrap();
    assert_eq!((b.align, b.valign, b.wrap), (3, 2, false));
}
/// The saved file as another program would write it: without the embedded OFF42 project, so it opens as an
/// external Office file that saves by patching its parts.
fn foreign(bytes: Vec<u8>) -> Vec<u8> {
    use std::io::{Read, Write};
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        if file.name() == "xls42/project.json" {
            continue;
        }
        let mut data = Vec::new();
        file.read_to_end(&mut data).unwrap();
        let options = zip::write::SimpleFileOptions::default().compression_method(if file.name() == "mimetype" {
            zip::CompressionMethod::Stored
        } else {
            zip::CompressionMethod::Deflated
        });
        out.start_file(file.name(), options).unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}
fn native() -> Workbook {
    let mut b = Workbook::new(3, 2).unwrap();
    b.set_cell(0, 0, "Title over two lines".into()).unwrap();
    b.set_cell(1, 0, "42".into()).unwrap();
    b
}
#[test]
fn alignment_round_trips_through_native_xlsx_and_ods() {
    let mut b = native();
    aligned(&mut b);
    check(&b);
    let xlsx = b.xlsx_bytes().unwrap();
    check(&Workbook::from_office_bytes(&xlsx, "xlsx").unwrap());
    let ods = b.ods_bytes().unwrap();
    check(&Workbook::from_office_bytes(&ods, "ods").unwrap());
    assert!(b.undo());
    assert_eq!(b.style(1, 0).map_or(0, |s| s.align), 0, "Undo restores the previous alignment");
}
#[test]
fn alignment_patches_opened_files_and_keeps_other_alignment_attributes() {
    for kind in ["xlsx", "ods"] {
        let source = foreign(if kind == "xlsx" { native().xlsx_bytes().unwrap() } else { native().ods_bytes().unwrap() });
        let mut opened = Workbook::from_office_bytes(&source, kind).unwrap();
        assert!(opened.has_external_source());
        aligned(&mut opened);
        let saved = if kind == "xlsx" { opened.xlsx_bytes().unwrap() } else { opened.ods_bytes().unwrap() };
        let reopened = Workbook::from_office_bytes(&saved, kind).unwrap();
        check(&reopened);
        assert_eq!(reopened.display_cells()[&(0, 0)], "Title over two lines", "{kind}");
    }
    // An indent written by another program stays when only the horizontal alignment changes.
    let styles = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font/></fonts><fills count="1"><fill/></fills><borders count="1"><border/></borders><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"><alignment indent="2"/><protection locked="0"/></xf></cellXfs></styleSheet>"#;
    let old = CellStyle::default();
    let new = CellStyle { align: 1, wrap: true, ..CellStyle::default() };
    let (doc, index) = xlsx_styles::clone_style(styles, 0, &old, &new).unwrap();
    assert_eq!(index, 1);
    assert!(doc.contains(r#"<alignment indent="2" horizontal="left" wrapText="1"/><protection locked="0"/>"#), "{doc}");
    let bare = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font/></fonts><fills count="1"><fill/></fills><borders count="1"><border/></borders><cellXfs count="1"><xf numFmtId="0" fontId="0"/></cellXfs></styleSheet>"#;
    let (doc, _) = xlsx_styles::clone_style(bare, 0, &old, &CellStyle { valign: 2, ..CellStyle::default() }).unwrap();
    assert!(doc.contains(r#"<alignment vertical="center"/></xf>"#), "{doc}");
}
#[test]
fn detaching_an_opened_file_allows_structural_edits_and_saves_from_the_model() {
    let mut b = native();
    b.set_cell(0, 1, "1".into()).unwrap();
    let mut opened = Workbook::from_office_bytes(&foreign(b.xlsx_bytes().unwrap()), "xlsx").unwrap();
    let source = cell(0, 1);
    let destination = Range { top: 1, left: 1, bottom: 2, right: 1 };
    assert!(opened.fill_range(source, destination).is_err(), "patching mode refuses structural edits");
    assert!(opened.detach_external_source().unwrap());
    assert!(!opened.has_external_source());
    assert!(!opened.detach_external_source().unwrap(), "detaching twice changes nothing");
    assert!(opened.fill_range(source, destination).unwrap());
    let reopened = Workbook::from_office_bytes(&opened.xlsx_bytes().unwrap(), "xlsx").unwrap();
    assert_eq!(reopened.display_cells()[&(2, 1)], "1");
    assert_eq!(reopened.display_cells()[&(0, 0)], "Title over two lines");
}
#[test]
fn ods_export_ignores_number_formats_no_cell_uses_any_more() {
    let mut b = Workbook::new(4, 4).unwrap();
    b.set_cell(0, 0, "46000".into()).unwrap();
    b.update_style(cell(0, 0), |s| CellStyle { number_format: "m/d/yyyy".into(), ..s.clone() }).unwrap();
    assert!(b.ods_bytes().is_err(), "a date format in use still refuses ODS export");
    b.update_style(cell(0, 0), |s| CellStyle { number_format: "General".into(), ..s.clone() }).unwrap();
    let reopened = Workbook::from_office_bytes(&b.ods_bytes().unwrap(), "ods").unwrap();
    assert_eq!(reopened.display_grid()[0][0], "46000");
}
