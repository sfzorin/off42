//! LBL42 regressions: whole documents through check, preview and every output.
use crate::design::*;
use crate::render::ProblemKind;
use crate::{api, batch, output, templates};

fn luma(png_bytes: &[u8]) -> (Vec<u8>, u32, u32) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes)).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let luma = buf[..info.buffer_size()].chunks_exact(4).map(|p| ((u32::from(p[0]) * 3 + u32::from(p[1]) * 6 + u32::from(p[2])) / 10) as u8).collect();
    (luma, info.width, info.height)
}

#[test]
fn printed_codes_decode_to_the_filled_values() {
    let wifi = templates::template("wifi", "ru", None).unwrap();
    let (pixels, w, h) = luma(&output::label_png(&wifi, 0, 300.0).unwrap());
    let qr = rxing::helpers::detect_in_luma_slice(&pixels, w, h, Some(rxing::BarcodeFormat::QR_CODE)).unwrap();
    assert_eq!(qr.getText(), "WIFI:T:WPA;S:Дача;P:solnce2026;;");
    let location = templates::template("location", "en", None).unwrap();
    let (pixels, w, h) = luma(&output::label_png(&location, 1, 300.0).unwrap());
    let code = rxing::helpers::detect_in_luma_slice(&pixels, w, h, Some(rxing::BarcodeFormat::CODE_128)).unwrap();
    assert_eq!(code.getText(), "A-01-03-3", "the second label shows the second row");
}

#[test]
fn overflow_names_the_source_row_and_field_and_leading_zeros_survive() {
    let mut doc = templates::template("stock-items", "ru", None).unwrap();
    let long = "Гайка М4 с фланцем, оцинкованная, класс прочности 8, ГОСТ ISO 4161, упаковка по 100 штук. ".repeat(4);
    let table = api::import_text(
        &format!("Артикул;Наименование;Количество\n000742;Винт;1\n000743;Шайба;1\n001518;{long};2\n"),
        true,
    )
    .unwrap();
    doc.data = Some(table);
    let report = batch::check(&doc).unwrap();
    assert_eq!(report.labels, 4);
    let p = report.problems.iter().find(|p| p.kind == ProblemKind::TextOverflow).expect("overflow reported");
    assert_eq!((p.source_row, p.table_row, p.labels), (Some(4), Some(2), 2));
    assert_eq!(doc.elements.iter().find(|e| e.id == p.element).unwrap().name, "Наименование");
    let inst = batch::plan(&doc).unwrap().instances.remove(0);
    let fill = batch::fill(&doc, &inst);
    assert_eq!(fill.resolve("{Артикул}").unwrap(), "000742");
}

#[test]
fn used_places_are_skipped_and_the_sheet_fills_the_rest() {
    let mut doc = templates::template("names", "en", None).unwrap();
    doc.output.used = vec![0, 1, 5];
    let report = batch::check(&doc).unwrap();
    assert_eq!((report.labels, report.pages, report.skipped, report.free), (41, 1, 3, 0));
    let preview = output::sheet_preview(&doc, 0).unwrap();
    assert_eq!(&preview.slots[..7], &[None, None, Some(0), Some(1), Some(2), None, Some(3)]);
    let mut list = templates::template("addresses", "en", None).unwrap();
    list.output.used = (0..20).collect();
    let report = batch::check(&list).unwrap();
    assert_eq!((report.labels, report.pages, report.free), (4, 2, 18), "21 places, 20 used: 1 + 3 on a second sheet");
    let pdf = lopdf::Document::load_mem(&output::sheet_pdf(&list, false).unwrap()).unwrap();
    assert_eq!(pdf.get_pages().len(), 2);
}

#[test]
fn test_sheet_draws_die_cuts_and_calibration_moves_labels() {
    let mut doc = templates::template("prices", "en", None).unwrap();
    let plain = output::sheet_pdf(&doc, false).unwrap();
    let test = output::sheet_pdf(&doc, true).unwrap();
    let content = |pdf: &[u8]| {
        let d = lopdf::Document::load_mem(pdf).unwrap();
        String::from_utf8(d.get_page_content(*d.get_pages().get(&1).unwrap())).unwrap()
    };
    assert!(!content(&plain).contains(" S Q"));
    assert_eq!(content(&test).matches(" S Q").count(), 56, "one outline per place");
    doc.output.calibration.offset_x = 1.0;
    let moved = content(&output::sheet_pdf(&doc, false).unwrap());
    assert_ne!(moved, content(&plain));
    assert!(moved.contains(&format!("{:.4}", 1.0 * 72.0 / 25.4)), "{moved}");
}

#[test]
fn printer_files_have_one_job_per_label() {
    let doc = templates::template("location", "en", None).unwrap();
    let (zpl, ext) = output::printer_file(&doc).unwrap();
    assert_eq!(ext, "zpl");
    let text = String::from_utf8(zpl).unwrap();
    assert_eq!(text.matches("^XA").count(), 3);
    assert!(text.contains("^PW800^LL400"));
    for printer in crate::printers::printers() {
        let mut d = doc.clone();
        d.output.printer = printer.id.into();
        if printer.id.starts_with("brother") {
            d.label.width = 58.0;
            d.label.height = 40.0;
            for e in &mut d.elements {
                e.width = e.width.min(54.0);
            }
        }
        let (bytes, _) = output::printer_file(&d).unwrap_or_else(|e| panic!("{}: {e}", printer.id));
        assert!(bytes.len() > 100, "{}", printer.id);
    }
}

#[test]
fn problems_for_columns_bounds_and_codes() {
    let mut doc = LabelDocument::new(50.0, 30.0);
    let text = |content: &str| Kind::Text(Text { content: content.into(), size: 10.0, min_size: 6.0, align: Align::Left, valign: VAlign::Top, ..Text::default() });
    let el = |id: &str, x: f64, rotation: f64, kind: Kind| Element { rotation, ..Element::new(id, x, 5.0, 40.0, 10.0, kind) };
    doc.elements.push(el("a", 5.0, 0.0, text("{Missing}")));
    doc.elements.push(el("b", 5.0, 90.0, text("tall")));
    doc.elements.push(el("c", 5.0, 0.0, Kind::Code(Code { format: crate::Format::Ean13, content: "12345".into(), caption: true })));
    doc.elements.push(el("d", 5.0, 0.0, Kind::Code(Code { format: crate::Format::Qr, content: "x".repeat(600), caption: false })));
    let kinds: Vec<(String, ProblemKind)> = batch::check(&doc).unwrap().problems.into_iter().map(|p| (p.element, p.kind)).collect();
    assert!(kinds.contains(&("a".into(), ProblemKind::MissingColumn)));
    assert!(kinds.contains(&("b".into(), ProblemKind::OutOfBounds)), "a quarter turn makes it 40 mm tall: {kinds:?}");
    assert!(kinds.contains(&("c".into(), ProblemKind::InvalidCode)));
    assert!(kinds.contains(&("d".into(), ProblemKind::CodeTooSmall)));
}

#[test]
fn copies_column_and_serials() {
    let mut doc = templates::template("stock-items", "en", None).unwrap();
    doc.data.as_mut().unwrap().rows[1][2] = "two".into();
    let report = batch::check(&doc).unwrap();
    assert_eq!(report.labels, 3 + 1 + 1);
    assert!(report.problems.iter().any(|p| p.kind == ProblemKind::BadCopies && p.source_row == Some(3)));
    let serials = templates::template("serials", "en", None).unwrap();
    let plan = batch::plan(&serials).unwrap();
    assert_eq!(plan.instances.len(), 65);
    assert_eq!(plan.instances[64].serial, "SN-000065");
    let mut list = templates::template("asset", "en", None).unwrap();
    list.batch.copies = 2;
    list.batch.rows = "3, 1".into();
    let plan = batch::plan(&list).unwrap();
    let rows: Vec<_> = plan.instances.iter().map(|i| (i.row, i.serial.clone())).collect();
    assert_eq!(rows, [(Some(2), "1".into()), (Some(2), "1".into()), (Some(0), "2".into()), (Some(0), "2".into())]);
}

#[test]
fn documents_round_trip_and_limits_hold() {
    for info in templates::templates("en") {
        let doc = templates::template(info.id, "en", None).unwrap();
        assert_eq!(LabelDocument::from_json(&doc.to_json()).unwrap(), doc, "{}", info.id);
        output::sheet_preview(&LabelDocument { output: Output { target: Target::Sheet, ..doc.output.clone() }, ..doc.clone() }, 0)
            .or_else(|e| if doc.output.stock == "custom" { Ok(output::sheet_preview(&doc, 0).unwrap_or_else(|_| panic!("{e}"))) } else { Err(e) })
            .unwrap();
    }
    let mut doc = LabelDocument::new(50.0, 30.0);
    doc.version = VERSION + 1;
    assert!(doc.validate().is_err());
    let mut doc = LabelDocument::new(50.0, 30.0);
    doc.batch.mode = Mode::Numbered;
    doc.batch.count = 6000;
    assert!(batch::plan(&doc).is_err());
}
