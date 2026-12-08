use super::*;

const MARKDOWN: &[u8] = b"# Report\n\nHello **world** from off42.\n\n- one\n- two\n";

fn s(text: &str) -> String {
    text.to_string()
}

#[test]
fn edit_and_extract_second_pdf_page() {
    let source = include_bytes!("../../../apps/pdf42/fixtures/page-export.pdf").to_vec();
    let info = pdf_info(source.clone()).unwrap();
    assert!(info.editable && info.pages > 1);
    let edited = pdf_page_output(source.clone(), 1, false).unwrap();
    assert_ne!(source, edited);
    assert_eq!(pdf_info(edited.clone()).unwrap().pages, info.pages);
    let single = pdf_page_output(edited, 1, true).unwrap();
    assert_eq!(pdf_info(single).unwrap().pages, 1);
    assert!(pdf_page_output(source, info.pages, false).is_err());
}

#[test]
fn files_are_classified_by_extension() {
    assert_eq!(file_kind(s("Report.DOCX")), Some(FileKind::Document));
    assert_eq!(file_kind(s("notes.markdown")), Some(FileKind::Document));
    assert_eq!(file_kind(s("budget.xls")), Some(FileKind::Spreadsheet));
    assert_eq!(file_kind(s("deck.odp")), Some(FileKind::Presentation));
    assert_eq!(file_kind(s("pdf")), Some(FileKind::Pdf));
    assert_eq!(file_kind(s("photo.jpeg")), Some(FileKind::Image));
    assert_eq!(normalized_extension(s("page.HTM")), "html");
    assert_eq!(save_formats(FileKind::Spreadsheet), ["xlsx", "ods", "csv"]);
    assert!(save_formats(FileKind::Pdf).is_empty());
    assert_eq!(mime_type(s("csv")), "text/csv");
    assert_eq!(mime_type(s("x.unknown")), "application/octet-stream");
    assert!(!version().is_empty());
}

#[test]
fn documents_convert_preview_and_report_package_part_loss_as_its_own_error() {
    let docx = document_convert(MARKDOWN.to_vec(), s("md"), s("docx"), false).unwrap();
    assert!(docx.starts_with(b"PK"));
    let html = document_html(docx.clone(), s("docx")).unwrap();
    assert!(html.contains("Report") && html.contains("world"), "{html}");
    match document_convert(docx.clone(), s("docx"), s("odt"), false) {
        Err(Off42Error::PackagePartsWouldBeLost { message }) => assert!(message.contains("package parts")),
        other => panic!("expected PackagePartsWouldBeLost, got {other:?}"),
    }
    assert!(document_convert(docx, s("docx"), s("odt"), true).unwrap().starts_with(b"PK"));
    assert!(matches!(
        document_convert(MARKDOWN.to_vec(), s("md"), s("pdf"), false),
        Err(Off42Error::UnsupportedFormat { .. })
    ));
    let info = document_info(MARKDOWN.to_vec(), s("md")).unwrap();
    assert!(info.words >= 6 && info.paragraphs >= 2, "{info:?}");
    assert!(matches!(document_html(b"not a zip".to_vec(), s("docx")), Err(Off42Error::Failed { .. })));
}

#[test]
fn python_docx_single_column_edits_and_reopens() {
    let input = include_bytes!("../../doc42-core/fixtures/python-docx-single-column.docx");
    let original = input.to_vec();
    let preview = document_preview(original.clone(), s("docx")).unwrap();
    assert_eq!(preview.info.paragraphs, 2);
    assert!(preview.html.contains("External draft"));
    let html_export = document_convert(original.clone(), s("docx"), s("html"), true).unwrap_err();
    assert!(html_export.message().contains("page or review content"), "{html_export}");
    let mut field = office_read(original.clone(), s("docx"), 0, String::new()).unwrap();
    assert_eq!(field.text, "External draft");
    field.text = s("Edited on mobile");
    let saved = office_write(original, s("docx"), 0, String::new(), field).unwrap();
    for (index, expected) in ["Edited on mobile", "Unaffected paragraph"].into_iter().enumerate() {
        let field = office_read(saved.clone(), s("docx"), index as u32, String::new()).unwrap();
        assert_eq!(field.text, expected);
    }
    assert!(document_preview(saved, s("docx")).unwrap().html.contains("Edited on mobile"));
}

#[test]
fn preview_and_edit_bookmarked_docx_without_weakening_export() {
    let marked = include_bytes!("../../../../android/app/src/androidTest/assets/fixtures/bookmarked.docx").as_slice();
    let ordinary = include_bytes!("../../../../android/app/src/androidTest/assets/fixtures/sample.docx").as_slice();
    for (input, has_bookmarks) in [(marked, true), (ordinary, false)] {
        let preview = document_preview(input.to_vec(), s("docx")).unwrap();
        assert_eq!(preview.info.paragraphs, 6);
        assert!(preview.html.contains("Quarterly notes"));

        let mut paragraph = office_read(input.to_vec(), s("docx"), 1, String::new()).unwrap();
        paragraph.text = paragraph.text.replacen("Revenue", "Net revenue", 1);
        let saved = office_write(input.to_vec(), s("docx"), 1, String::new(), paragraph).unwrap();
        assert!(document_preview(saved.clone(), s("docx")).unwrap().html.contains("Net revenue"));
        let native = document_convert(saved.clone(), s("docx"), s("doc42"), false).unwrap();
        let model: serde_json::Value = serde_json::from_slice(&native).unwrap();
        let state = &model["state"];
        let anchors = state["bookmarks"].as_array().unwrap();
        if has_bookmarks {
            let start = "Net revenue ".len();
            let end = start + "grew by 12%".len();
            let expected = [("FirstHeading", 0, 0, "Quarterly notes".len()),
                            ("Growth", 1, start, end), ("BeforeCosts", 1, end, end)];
            assert_eq!(anchors.len(), expected.len());
            for (name, index, from, to) in expected {
                let anchor = anchors.iter().find(|a| a["name"] == name).unwrap();
                let paragraph = &state["blocks"][index]["Paragraph"]["id"];
                assert_eq!((&anchor["start"]["paragraph"], &anchor["end"]["paragraph"]), (paragraph, paragraph));
                assert_eq!(anchor["start"]["offset"], from);
                assert_eq!(anchor["end"]["offset"], to);
            }
            let error = document_convert(saved, s("docx"), s("html"), true).unwrap_err();
            assert!(error.message().contains("bookmark"), "{error}");
        } else {
            assert!(anchors.is_empty());
        }
    }
}

#[test]
fn spreadsheets_give_typed_cells_and_convert() {
    let csv = b"Item,Price\nTea,2\nCake,3\nTotal,=SUM(B2:B3)\n".to_vec();
    let book = spreadsheet_open(csv.clone(), s("csv"), 1000, 100).unwrap();
    assert!(!book.read_only);
    let sheet = &book.sheets[0];
    assert!(sheet.cells.contains(&Cell { row: 3, col: 1, text: s("5") }), "{:?}", sheet.cells);
    let xlsx = spreadsheet_convert(csv.clone(), s("csv"), s("xlsx")).unwrap();
    let reopened = spreadsheet_open(xlsx.clone(), s("xlsx"), 1000, 100).unwrap();
    assert!(reopened.sheets[0].cells.contains(&Cell { row: 0, col: 0, text: s("Item") }));
    let values = String::from_utf8(spreadsheet_values_csv(xlsx, s("xlsx"), 0).unwrap()).unwrap();
    assert_eq!(values.lines().nth(3), Some("Total,5"));
    assert!(spreadsheet_open(csv.clone(), s("csv"), 2, 1).unwrap().sheets[0].truncated);
    assert!(matches!(spreadsheet_values_csv(csv.clone(), s("csv"), 5), Err(Off42Error::InvalidInput { .. })));
    assert!(matches!(spreadsheet_convert(csv, s("csv"), s("xls")), Err(Off42Error::UnsupportedFormat { .. })));

    // A legacy XLS workbook (written by LibreOffice) opens read-only; its values export as CSV (the apps offer only
    // that for read-only workbooks).
    let xls = include_bytes!("../../../../android/app/src/androidTest/assets/fixtures/sample.xls").to_vec();
    let book = spreadsheet_open(xls.clone(), s("xls"), 1000, 100).unwrap();
    assert!(book.read_only);
    assert!(book.sheets[0].cells.contains(&Cell { row: 0, col: 0, text: s("Item") }), "{:?}", book.sheets[0].cells);
    assert!(String::from_utf8(spreadsheet_values_csv(xls, s("xls"), 0).unwrap()).unwrap().starts_with("Item,"));
}

#[test]
fn presentations_give_outlines_and_convert() {
    let fixture = include_bytes!("../../../../web/test/fixtures/sample.pptx").to_vec();
    let slides = presentation_outline(fixture.clone(), s("pptx")).unwrap();
    assert!(!slides.is_empty());
    let odp = presentation_convert(fixture, s("pptx"), s("odp")).unwrap();
    let again = presentation_outline(odp.clone(), s("odp")).unwrap();
    assert_eq!(again.len(), slides.len());
    assert!(presentation_convert(odp, s("odp"), s("pptx")).unwrap().starts_with(b"PK"));

    let titled = Slide { title: s("T"), body: s(""), notes: s(""), hidden: false, objects: vec![] };
    assert_eq!(slide_title_object(titled), None);
    let text = |role: Option<&str>, text: &str| SlideObject { kind: s("Text"), role: role.map(s), image: None, text: s(text), cells: vec![] };
    let placeholders = Slide {
        title: s(""),
        body: s(""),
        notes: s(""),
        hidden: false,
        objects: vec![text(Some("body"), "b"), text(Some("title"), "Title")],
    };
    assert_eq!(slide_title_object(placeholders), Some(1));
    let plain = Slide { title: s(""), body: s(""), notes: s(""), hidden: false, objects: vec![text(None, "First")] };
    assert_eq!(slide_title_object(plain), Some(0));
}

#[test]
fn labels_codes_marks_and_pdf_info() {
    assert!(barcode_png(s("qr"), s("https://off42.cc"), 30.0).unwrap().starts_with(b"\x89PNG"));
    assert!(barcode_svg(s("code128"), s("OFF42-001"), 50.0, true).unwrap().starts_with("<svg"));
    assert!(barcode_png(s("bogus"), s("x"), 30.0).is_err());
    let stocks = label_stocks().unwrap();
    assert!(stocks.len() > 100 && stocks[0].columns > 0);
    let labels = parse_label_lines(s("Box 1 | BOX-1 | 3\n\n  Plain  \nOdd | | x"));
    assert_eq!(labels.len(), 3);
    assert_eq!(labels[0], LabelEntry { text: s("Box 1"), code: Some(s("BOX-1")), copies: 3 });
    assert_eq!(labels[1], LabelEntry { text: s("Plain"), code: None, copies: 1 });
    assert_eq!(labels[2].code, None);
    let request = LabelSheetRequest {
        stock: stocks[0].id.clone(),
        width: 0.0,
        height: 0.0,
        gap_x: 0.0,
        gap_y: 0.0,
        first_slot: 1,
        code_format: Some(s("qr")),
        labels,
    };
    let pdf = label_sheet_pdf(request.clone()).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    let info = pdf_info(pdf).unwrap();
    assert!(!info.encrypted);
    assert_eq!(info.pages, 1);
    assert!(label_sheet_pdf(LabelSheetRequest { stock: s("nope"), ..request.clone() }).is_err());
    let plain = vec![LabelEntry { text: s("Hello"), code: None, copies: 1 }];
    let custom =
        LabelSheetRequest { stock: s("custom"), width: 70.0, height: 37.0, code_format: None, labels: plain, ..request };
    assert!(label_sheet_pdf(custom).unwrap().starts_with(b"%PDF"));
    assert!(pdf_info(b"%PDF-broken".to_vec()).is_err());

    let marks = product_marks(s("de")).unwrap();
    let ce = marks.iter().find(|m| m.id == "ce").expect("CE mark");
    assert!(ce.name.starts_with("CE"));
    assert!(product_mark_svg(s("ce"), 20.0).unwrap().starts_with("<svg"));
    assert!(product_mark_png(s("ce"), 20.0).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn signatures_and_stamps_are_deterministic() {
    let options = signature_options().unwrap();
    assert!(options.forms.len() >= 5 && options.pens.len() >= 4);
    assert!(options.inks.iter().any(|i| i.value == "blue"));
    let designs = signature_designs(3, 0, 12345).unwrap();
    assert_eq!(designs.len(), 3);
    assert_eq!(designs, signature_designs(3, 0, 12345).unwrap());
    let a = signature_png(s("Anna Smith"), designs[0], 7, s("blue"), 0, 130.0).unwrap();
    assert!(a.starts_with(b"\x89PNG"));
    assert_eq!(a, signature_png(s("Anna Smith"), designs[0], 7, s("blue"), 0, 130.0).unwrap());
    assert!(matches!(signature_png(s(" "), designs[0], 7, s("blue"), 0, 130.0), Err(Off42Error::InvalidInput { .. })));
    assert!(matches!(signature_png(s("A"), designs[0], 7, s("gold"), 0, 130.0), Err(Off42Error::InvalidInput { .. })));

    let templates = stamp_templates(s("en")).unwrap();
    assert!(templates.len() > 50);
    let template = &templates[0];
    let values: HashMap<String, String> =
        template.fields.iter().filter(|f| f.date).map(|f| (f.key.clone(), s("26/11/2026"))).collect();
    let stamp = stamp_png(template.id.clone(), values.clone(), s(""), 99, 1.0).unwrap();
    assert!(stamp.starts_with(b"\x89PNG"));
    assert_eq!(stamp, stamp_png(template.id.clone(), values, s(""), 99, 1.0).unwrap());
    assert!(matches!(stamp_png(s("nope"), HashMap::new(), s(""), 1, 1.0), Err(Off42Error::InvalidInput { .. })));
}

/// Writes the Android instrumented-test fixtures (one file per format the app opens, made by the engine from the
/// web app's fixtures). XLS cannot be written by the engine; android/README.md says how sample.xls was made.
/// `OFF42_FIXTURES=android/app/src/androidTest/assets/fixtures cargo test -p off42-mobile -- --ignored fixtures`
#[test]
#[ignore]
fn write_android_fixtures() {
    let dir = std::path::PathBuf::from(std::env::var("OFF42_FIXTURES").expect("OFF42_FIXTURES"));
    std::fs::create_dir_all(&dir).unwrap();
    let web = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../web/test/fixtures");
    let md = std::fs::read(web.join("sample.md")).unwrap();
    let csv = std::fs::read(web.join("sample.csv")).unwrap();
    let pptx = std::fs::read(web.join("sample.pptx")).unwrap();
    let write = |name: &str, bytes: Vec<u8>| std::fs::write(dir.join(name), bytes).unwrap();
    write("sample.md", md.clone());
    for to in ["docx", "odt", "rtf", "html"] {
        write(&format!("sample.{to}"), document_convert(md.clone(), s("md"), s(to), true).unwrap());
    }
    write("sample.txt", b"Plain text notes\n\nThe OFF42 engine opens plain text too.\n".to_vec());
    write("sample.csv", csv.clone());
    write("sample.xlsx", spreadsheet_convert(csv.clone(), s("csv"), s("xlsx")).unwrap());
    write("sample.ods", spreadsheet_convert(csv, s("csv"), s("ods")).unwrap());
    write("sample.pptx", pptx.clone());
    write("sample.odp", presentation_convert(pptx, s("pptx"), s("odp")).unwrap());
    let stock = label_stocks().unwrap()[0].id.clone();
    let labels = parse_label_lines(s("Box 1 | BOX-1 | 4\nBox 2 | BOX-2 | 4\nShelf A"));
    let request = LabelSheetRequest {
        stock,
        width: 0.0,
        height: 0.0,
        gap_x: 0.0,
        gap_y: 0.0,
        first_slot: 1,
        code_format: Some(s("qr")),
        labels,
    };
    write("sample.pdf", label_sheet_pdf(request).unwrap());
}

#[test]
fn errors_classify_core_messages() {
    assert!(matches!(Off42Error::classify(s("Unsupported document format: pdf")), Off42Error::UnsupportedFormat { .. }));
    assert!(matches!(Off42Error::classify(s("Enter a name.")), Off42Error::InvalidInput { .. }));
    assert!(matches!(Off42Error::classify(s("zip error")), Off42Error::Failed { .. }));
    assert!(matches!(Off42Error::classify(s("invalid document: bad zip")), Off42Error::Failed { .. }));
    assert!(matches!(Off42Error::classify(s("Label 1: Select a barcode format.")), Off42Error::InvalidInput { .. }));
    assert!(matches!(Off42Error::classify(s("Unknown ink: gold")), Off42Error::InvalidInput { .. }));
    assert_eq!(Off42Error::Failed { message: s("m") }.to_string(), "m");
}

#[test]
fn native_office_editors_create_edit_save_and_reopen() {
    for (kind, ext, address) in [(FileKind::Document,"docx",""),(FileKind::Spreadsheet,"xlsx","B2"),(FileKind::Presentation,"pptx","")] {
        let original = office_blank(kind).unwrap();
        let mut field = office_read(original.clone(),ext.into(),0,address.into()).unwrap();
        field.text = if ext == "xlsx" { "=2+3".into() } else { "Résumé 🧭".into() };
        if ext == "pptx" { field.title = "Привет".into(); field.notes = "Notes".into(); }
        let bytes = office_write(original,ext.into(),0,address.into(),field.clone()).unwrap();
        let reopened = office_read(bytes.clone(),ext.into(),0,address.into()).unwrap();
        assert_eq!(reopened.text,field.text,"{ext}");
        if ext == "pptx" {
            assert_eq!(reopened.title,field.title);
            assert_eq!(reopened.notes,field.notes);
            let mut changed = reopened.clone(); changed.title = "Updated".into();
            let updated = office_write(bytes,ext.into(),0,address.into(),changed).unwrap();
            assert_eq!(office_read(updated.clone(),ext.into(),0,address.into()).unwrap().title,"Updated");
            let more = office_write(updated,ext.into(),1,address.into(),field).unwrap();
            assert_eq!(office_read(more,ext.into(),1,address.into()).unwrap().count,2);
        }
    }
}

#[test]
fn image_edits_preserve_pixels_and_swap_dimensions() {
    let png = include_bytes!("../../win42/fixtures/ocr-english.png");
    let size = |bytes: &[u8]| (u32::from_be_bytes(bytes[16..20].try_into().unwrap()), u32::from_be_bytes(bytes[20..24].try_into().unwrap()));
    let (w, h) = size(png);
    assert_ne!(w,h);
    let turned = image_output(png.to_vec(), s("rotate"), s("png")).unwrap();
    assert_eq!(size(&turned), (h,w));
    let original = image_output(png.to_vec(), s("info"), s("png")).unwrap();
    assert_eq!(image_output(turned.clone(), s("rotate_left"), s("png")).unwrap(), original);
    let vertical = image_output(png.to_vec(), s("flip_vertical"), s("png")).unwrap();
    assert_ne!(vertical, original);
    assert_eq!(image_output(vertical, s("flip_vertical"), s("png")).unwrap(), original);
    for format in save_formats(FileKind::Image) {
        let encoded = image_output(turned.clone(), s("info"), format).unwrap();
        assert_eq!(size(&image_output(encoded, s("info"), s("png")).unwrap()), (h, w));
    }
    let flipped = image_output(turned.clone(), s("flip"), s("png")).unwrap();
    assert_ne!(flipped, turned);
    assert_eq!(image_output(flipped, s("flip"), s("png")).unwrap(), turned);
    assert!(image_output(turned, s("info"), s("jpeg")).unwrap().starts_with(&[255,216]));
    assert!(image_output(vec![1,2,3], s("rotate"), s("png")).is_err());
}

#[test]
fn edits_an_imported_deck_without_losing_its_picture() {
    let source = include_bytes!("../../../../web/test/fixtures/slide-picture.pptx").to_vec();
    let picture = |slides: Vec<Slide>| slides.into_iter().flat_map(|s| s.objects).find_map(|o| o.image).unwrap();
    let original = picture(presentation_outline(source.clone(), s("pptx")).unwrap());
    for ext in ["pptx", "odp"] {
        let bytes = if ext == "pptx" { source.clone() } else { presentation_convert(source.clone(), s("pptx"), s(ext)).unwrap() };
        let mut field = office_read(bytes.clone(), s(ext), 0, String::new()).unwrap();
        field.notes = s("Edited notes");
        let edited = office_write(bytes, s(ext), 0, String::new(), field).unwrap();
        let slides = presentation_outline(edited.clone(), s(ext)).unwrap();
        assert_eq!(slides[0].notes, "Edited notes");
        assert_eq!(picture(slides), original);
        let extra = OfficeField {count: 0, title: String::new(), text:s("Body only"),notes:String::new()};
        let count = office_read(edited.clone(), s(ext), 0, String::new()).unwrap().count;
        let appended = office_write(edited,s(ext),count,String::new(),extra).unwrap();
        let new = office_read(appended,s(ext),count,String::new()).unwrap();
        assert_eq!((new.title.as_str(),new.text.as_str()), ("","Body only"));
    }
}

#[test]
fn source_files_are_documents_opened_as_text() {
    for name in ["config.json", "tool.py", "main.rs", "x.yaml", "Makefile", ".bashrc", "kt", "app.log", "pom.xml"] {
        assert_eq!(file_kind(s(name)), Some(FileKind::Document), "{name}");
    }
    assert!(is_source_file(s("lib.go")) && is_source_file(s("toml")) && is_source_file(s("Dockerfile")));
    assert!(!is_source_file(s("a.md")) && !is_source_file(s("a.html")) && !is_source_file(s("a.txt")) && !is_source_file(s("a.docx")));
    assert_eq!(file_kind(s("unknown.zzz")), None);
    assert_eq!(file_kind(s("photo.png")), Some(FileKind::Image));

    let bytes = b"\xEF\xBB\xBFfn main() {\r\n\tlet x = 1;\r\n}\r\n".to_vec();
    let file = source_open(bytes.clone(), Some(s("main.rs")));
    assert_eq!((file.language.as_str(), file.indent_unit.as_str()), ("rust", "\t"));
    assert_eq!(file.settings, TextFileSettings { encoding: s("utf-8"), bom: true, line_ending: s("crlf") });
    assert_eq!(file.text, "fn main() {\n\tlet x = 1;\n}\n");
    assert_eq!(source_save(file.text.clone(), file.settings.clone()).unwrap(), bytes);
    assert!(source_save(s("x"), TextFileSettings { encoding: s("ebcdic"), bom: false, line_ending: s("lf") }).is_err());
    let tokens = source_tokens(file.text.clone(), file.language.clone());
    assert_eq!(tokens[0], SourceToken { start: 0, end: 2, kind: SourceTokenKind::Keyword });
    assert!(tokens.iter().any(|t| t.kind == SourceTokenKind::Number));
    let edit = source_newline(file.text.clone(), 11, 11, file.language.clone(), file.indent_unit.clone());
    assert_eq!((edit.text.as_str(), edit.selection_start), ("\n\t", 13));
    let edit = source_comment(s("a\nb"), 0, 3, s("python")).unwrap();
    assert_eq!((edit.from, edit.to, edit.text.as_str()), (0, 3, "# a\n# b"));
    assert!(source_comment(s("{}"), 0, 0, s("json")).is_none());
    assert_eq!(source_shift(s("  a"), 0, 0, false, s("  ")).text, "a");
    assert_eq!(source_tab(s("a"), 0, 0, s("\t")).text, "\t");
    assert_eq!(source_indent_unit(s("a\n  b"), s("yaml")), "  ");
    assert_eq!(source_detect(None, s("#!/usr/bin/env ruby")), "ruby");
    assert_eq!(source_languages()[0].id, "text");
}

#[test]
fn markup_documents_edit_their_own_text() {
    let bytes = b"\xff\xfe".iter().copied().chain("# Title\n\nSome text\n".encode_utf16().flat_map(|u| u.to_le_bytes())).collect::<Vec<u8>>();
    let doc = MarkupDocument::open(bytes.clone(), s("notes.md")).unwrap();
    assert_eq!(doc.kind(), "markdown");
    assert_eq!(doc.settings(), TextFileSettings { encoding: s("utf-16le"), bom: true, line_ending: s("lf") });
    assert_eq!(doc.text(), "Title\nSome text");
    assert!(doc.blocks_json().unwrap().contains("\"heading\""));
    assert_eq!(doc.save(), bytes);
    let change: serde_json::Value = serde_json::from_str(&doc.apply(s(r#"{"op":"toggle","span":"emphasis","from":6,"to":10}"#)).unwrap()).unwrap();
    assert!(change["blocks"].is_array());
    assert!(doc.source().contains("*Some*") || doc.source().contains("_Some_"), "{}", doc.source());
    assert!(matches!(doc.apply(s("{\"op\":\"bogus\"}")), Err(Off42Error::InvalidInput { .. })));
    doc.apply(s(r#"{"op":"link","from":0,"to":5,"href":"https://example.com"}"#)).unwrap();
    assert!(doc.source().contains("](https://example.com)"), "{}", doc.source());
    let table = doc.apply(s(r#"{"op":"table","at":6,"rows":1,"columns":2,"header":["A","B"]}"#)).unwrap();
    assert!(table.contains("\"table\"") && table.contains("\"cells\""), "{table}");
    assert!(doc.source().contains("| A"), "{}", doc.source());
    let saved = doc.save();
    assert_eq!(&saved[..2], &[0xFF, 0xFE]);
    assert_eq!(MarkupDocument::open(saved, s("md")).unwrap().source(), doc.source());
    assert!(MarkupDocument::open(vec![], s("docx")).is_err());

    // Stateless form.
    let opened = markup_open(b"<p>Hi</p>".to_vec(), s("html")).unwrap();
    assert!(opened.blocks_json.contains("Hi"));
    let applied = markup_apply(s("html"), opened.source.clone(), s(r#"{"op":"replace","from":2,"to":2,"text":"!"}"#)).unwrap();
    assert_eq!(applied.source, "<p>Hi!</p>");
    assert!(applied.change_json.contains("\"from\""));
    assert!(markup_blocks(s("html"), applied.source.clone()).unwrap().contains("Hi!"));
    assert_eq!(markup_save(applied.source, opened.settings).unwrap(), b"<p>Hi!</p>");
}

#[test]
fn documents_print_to_pdf() {
    let docx = document_convert(MARKDOWN.to_vec(), s("md"), s("docx"), false).unwrap();
    let odt = document_convert(MARKDOWN.to_vec(), s("md"), s("odt"), false).unwrap();
    let rtf = document_convert(odt.clone(), s("odt"), s("rtf"), true).unwrap();
    for (bytes, from) in [(docx, "Report.DOCX"), (odt, "odt"), (rtf, "rtf"), (MARKDOWN.to_vec(), "notes.markdown")] {
        let pdf = document_pdf(bytes, s(from), s("Отчёт")).unwrap();
        assert!(pdf.starts_with(b"%PDF-"), "{from}");
        let info = pdf_info(pdf).unwrap();
        assert_eq!(info.pages, 1, "{from}");
    }
    assert!(matches!(document_pdf(b"x".to_vec(), s("pdf"), s("")), Err(Off42Error::UnsupportedFormat { .. })));
}

#[test]
fn epub_and_word97_documents_open_and_epub_is_written() {
    let word97 = include_bytes!("../../doc42-core/fixtures/word97-basic.doc").to_vec();
    let epub = include_bytes!("../../doc42-core/fixtures/epub3-sample.epub").to_vec();
    assert_eq!(file_kind(s("Old.DOC")), Some(FileKind::Document));
    assert_eq!(file_kind(s("book.epub")), Some(FileKind::Document));
    assert!(save_formats(FileKind::Document).contains(&s("epub")) && !save_formats(FileKind::Document).contains(&s("doc")));
    assert_eq!(mime_type(s("epub")), "application/epub+zip");
    assert_eq!(mime_type(s("x.doc")), "application/msword");
    assert!(document_open_formats().contains(&s("doc")) && document_open_formats().contains(&s("epub")));
    assert!(!document_writable(s("Old.doc")) && document_writable(s("book.epub")) && document_writable(s("notes.markdown")));
    // Word 97: read, previewed and converted; never written.
    assert!(document_html(word97.clone(), s("doc")).unwrap().contains("Привет, мир"));
    let docx = document_convert(word97.clone(), s("doc"), s("docx"), false).unwrap();
    assert!(document_html(docx, s("docx")).unwrap().contains("Привет, мир"));
    assert!(document_convert(word97.clone(), s("doc"), s("doc"), false).is_err());
    assert!(document_pdf(word97, s("old.doc"), s("Old")).unwrap().starts_with(b"%PDF"));
    // EPUB: read and written; an EPUB round trip keeps the text.
    // (The sample has a footnote, which the HTML preview does not show: compare statistics instead.)
    let info = document_info(epub.clone(), s("epub")).unwrap();
    assert!(info.words > 10, "{}", info.words);
    let book = document_convert(MARKDOWN.to_vec(), s("md"), s("epub"), false).unwrap();
    assert!(book.starts_with(b"PK") && document_html(book, s("epub")).unwrap().contains("world"));
    let again = document_convert(epub.clone(), s("epub"), s("epub"), false).unwrap();
    let again = document_info(again, s("epub")).unwrap();
    assert_eq!((again.words, again.characters, again.paragraphs), (info.words, info.characters, info.paragraphs));
}

#[test]
fn spreadsheets_and_presentations_print_to_pdf() {
    let xlsx = include_bytes!("../../../../web/test/fixtures/sheets.xlsx").to_vec();
    let active = spreadsheet_pdf(xlsx.clone(), s("Budget.xlsx"), s("")).unwrap();
    assert!(active.starts_with(b"%PDF-"));
    let all = spreadsheet_pdf(xlsx.clone(), s("xlsx"), s(r#"{"allSheets": true, "charts": false}"#)).unwrap();
    assert!(pdf_info(all).unwrap().pages >= pdf_info(active).unwrap().pages);
    let csv = spreadsheet_pdf(b"a,b\n1,2\n".to_vec(), s("csv"), s("")).unwrap();
    assert_eq!(pdf_info(csv).unwrap().pages, 1);
    assert!(spreadsheet_pdf(xlsx.clone(), s("xlsx"), s(r#"{"sheet": 2}"#)).is_err(), "the workbook has two sheets");
    // One chosen sheet, by position or by name: together the two sheets print what "allSheets" prints.
    let charts_off = |o: &str| spreadsheet_pdf(xlsx.clone(), s("xlsx"), s(o)).map(|pdf| pdf_info(pdf).unwrap().pages);
    let first = charts_off(r#"{"sheet": 0, "charts": false}"#).unwrap();
    let second = charts_off(r#"{"sheet": "October", "charts": false}"#).unwrap();
    assert_eq!(second, charts_off(r#"{"sheet": 1, "charts": false}"#).unwrap());
    assert_eq!(first + second, charts_off(r#"{"allSheets": true, "charts": false}"#).unwrap());
    assert!(charts_off(r#"{"sheet": "December"}"#).is_err());

    let pptx = include_bytes!("../../../../web/test/fixtures/sample.pptx").to_vec();
    let visible = presentation_outline(pptx.clone(), s("pptx")).unwrap().iter().filter(|s| !s.hidden).count() as u32;
    let slides = presentation_pdf(pptx.clone(), s("Deck.pptx"), s("")).unwrap();
    assert_eq!(pdf_info(slides).unwrap().pages, visible);
    let handouts = presentation_pdf(pptx.clone(), s("pptx"), s(r#"{"layout": "handouts", "handouts": 9}"#)).unwrap();
    assert_eq!(pdf_info(handouts).unwrap().pages, visible.div_ceil(9));
    let notes = presentation_pdf(pptx.clone(), s("pptx"), s(r#"{"layout": "notes"}"#)).unwrap();
    assert!(pdf_info(notes).unwrap().pages >= visible);
    let odp = presentation_convert(pptx, s("pptx"), s("odp")).unwrap();
    assert_eq!(pdf_info(presentation_pdf(odp, s("odp"), s("")).unwrap()).unwrap().pages, visible);
}

/// A font served to the engine table by table, as an iOS app serves CTFontCopyTable.
struct BytesTables(&'static [u8]);

impl FontTableSource for BytesTables {
    fn table(&self, tag: String) -> Option<Vec<u8>> {
        let count = usize::from(u16::from_be_bytes([self.0[4], self.0[5]]));
        let record = (0..count).map(|k| &self.0[12 + 16 * k..28 + 16 * k]).find(|r| r[..4] == *tag.as_bytes())?;
        let be = |i: usize| u32::from_be_bytes([record[i], record[i + 1], record[i + 2], record[i + 3]]) as usize;
        Some(self.0[be(8)..be(8) + be(12)].to_vec())
    }
    fn table_range(&self, tag: String, offset: u64, length: u64) -> Option<Vec<u8>> {
        let table = self.table(tag)?;
        table.get(offset as usize..(offset + length) as usize).map(<[u8]>::to_vec)
    }
}

/// Fonts registered by path (memory-mapped) or table by table; the test font's bitmap glyph (a Supplementary Private
/// Use Area character, so other tests' text is unaffected) prints as a picture.
#[test]
fn fonts_register_by_path_and_by_tables_and_their_bitmaps_print() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../doc42-core/fixtures/sbix-test.ttf");
    let by_path = register_font_file(s(path)).unwrap();
    assert_eq!(register_font_file(s(path)).unwrap(), by_path);
    assert!(register_font_file(s("/nonexistent/font.ttf")).is_err());
    static FONT: &[u8] = include_bytes!("../../doc42-core/fixtures/sbix-test.ttf");
    register_font_tables(std::sync::Arc::new(BytesTables(FONT))).unwrap();
    assert!(doc42_core::rich::pdf::fonts::family_registered("Off42 Sbix Test"));
    let pdf = document_pdf("Bitmap \u{F0000} glyph".as_bytes().to_vec(), s("md"), s("Emoji")).unwrap();
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/Subtype /Image") || text.contains("/Subtype/Image"), "the glyph prints as a picture");
}
