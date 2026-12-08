use super::*;
use marks42::signature::SignatureForm;
use serde_json::Value;
use ppt42_core::{pptx, Presentation};

const MARKDOWN: &[u8] = b"# Report\n\nHello **world** from off42.\n\n- one\n- two\n";

#[test]
fn documents_convert_between_formats_and_preview_as_html() {
    let docx = document_convert(MARKDOWN, "md", "docx", false).unwrap();
    assert!(docx.starts_with(b"PK"));
    let html = document_html(&docx, "docx").unwrap();
    assert!(html.contains("Report") && html.contains("world"), "{html}");
    assert!(document_convert(&docx, "docx", "odt", false).is_err(), "the core keeps Word parts it cannot convert");
    assert!(document_convert(&docx, "docx", "odt", true).unwrap().starts_with(b"PK"));
    let odt = document_convert(MARKDOWN, "md", "odt", false).unwrap();
    let rtf = document_convert(&odt, "odt", "rtf", true).unwrap();
    assert!(rtf.starts_with(b"{\\rtf"));
    let text = String::from_utf8(document_convert(b"Hello world from off42.", "txt", "txt", false).unwrap()).unwrap();
    assert!(text.contains("Hello world from off42."), "{text}");
    let info: Value = serde_json::from_str(&document_info(MARKDOWN, "md").unwrap()).unwrap();
    assert!(info["words"].as_u64().unwrap() >= 6);
    assert!(document_convert(MARKDOWN, "md", "pdf", false).is_err());
}

#[test]
fn spreadsheets_show_calculated_values_and_convert() {
    let csv = b"Item,Price\nTea,2\nCake,3\nTotal,=SUM(B2:B3)\n";
    let shown: Value = serde_json::from_str(&spreadsheet_json(csv, "csv", 1000, 100).unwrap()).unwrap();
    let cells = shown["sheets"][0]["cells"].as_array().unwrap();
    assert!(cells.iter().any(|c| c[0] == 3 && c[1] == 1 && c[2] == "5"), "{cells:?}");
    let xlsx = spreadsheet_convert(csv, "csv", "xlsx").unwrap();
    let reopened: Value = serde_json::from_str(&spreadsheet_json(&xlsx, "xlsx", 1000, 100).unwrap()).unwrap();
    let cells = reopened["sheets"][0]["cells"].as_array().unwrap();
    assert!(cells.iter().any(|c| c[0] == 3 && c[1] == 1 && c[2] == "5"), "{cells:?}");
    let values = String::from_utf8(spreadsheet_values_csv(&xlsx, "xlsx", 0).unwrap()).unwrap();
    assert_eq!(values.lines().nth(3), Some("Total,5"));
    let ods = spreadsheet_convert(csv, "csv", "ods").unwrap();
    assert!(ods.starts_with(b"PK"));
    assert_eq!(spreadsheet_convert(csv, "csv", "csv").unwrap(), b"Item,Price\nTea,2\nCake,3\nTotal,=SUM(B2:B3)\n");
    let small: Value = serde_json::from_str(&spreadsheet_json(csv, "csv", 2, 1).unwrap()).unwrap();
    assert_eq!(small["sheets"][0]["truncated"], true);
}

#[test]
fn presentations_give_outlines_and_convert() {
    let mut deck = Presentation::new();
    deck.edit("Quarterly review".into(), "Revenue up\nCosts down".into()).unwrap();
    let pptx_bytes = pptx::export_new(&deck).unwrap();
    let outline: Value = serde_json::from_str(&presentation_outline(&pptx_bytes, "pptx").unwrap()).unwrap();
    assert!(outline.to_string().contains("Quarterly review"), "{outline}");
    let odp_bytes = presentation_convert(&pptx_bytes, "pptx", "odp").unwrap();
    let outline: Value = serde_json::from_str(&presentation_outline(&odp_bytes, "odp").unwrap()).unwrap();
    assert!(outline.to_string().contains("Quarterly review"), "{outline}");
    assert!(presentation_convert(&odp_bytes, "odp", "pptx").unwrap().starts_with(b"PK"));
}

#[test]
fn codes_labels_and_marks() {
    assert!(barcode_png("qr", "https://off42.cc", 30.0).unwrap().starts_with(b"\x89PNG"));
    assert!(barcode_svg("code128", "OFF42-001", 50.0, true).unwrap().starts_with("<svg"));
    let stocks: Value = serde_json::from_str(&label_stocks().unwrap()).unwrap();
    let id = stocks[0]["id"].as_str().unwrap();
    assert!(label_sheet_pdf(&json!({"stock": id, "firstSlot": 0, "labels": [{"text": "x"}]}).to_string()).is_err());
    let request = json!({"stock": id, "codeFormat": "qr", "labels": [{"text": "Box 1", "code": "BOX-1", "copies": 3}]});
    let pdf = label_sheet_pdf(&request.to_string()).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    let info: Value = serde_json::from_str(&pdf_info(&pdf).unwrap()).unwrap();
    assert_eq!(info["pages"], 1);
    let custom = json!({"stock": "custom", "width": 70, "height": 37, "labels": [{"text": "Hello"}]});
    assert!(label_sheet_pdf(&custom.to_string()).unwrap().starts_with(b"%PDF"));
    let marks: Value = serde_json::from_str(&product_marks("en").unwrap()).unwrap();
    let ce = marks.as_array().unwrap().iter().find(|m| m["id"] == "ce").expect("CE mark");
    assert!(ce["name"].as_str().unwrap().starts_with("CE"));
    assert!(product_mark_svg("ce", 20.0).unwrap().starts_with("<svg"));
    assert!(product_mark_png("ce", 20.0).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn signatures_and_stamps_render_deterministically() {
    let options: Value = serde_json::from_str(&signature_options()).unwrap();
    assert_eq!(options["forms"].as_array().unwrap().len(), SignatureForm::ALL.len());
    let designs: Vec<String> = serde_json::from_str(&signature_designs(3, 0, "12345").unwrap()).unwrap();
    assert_eq!(designs.len(), 3);
    let a = signature_png("Anna Smith", &designs[0], "7", "blue", 0, 130.0).unwrap();
    let b = signature_png("Anna Smith", &designs[0], "7", "blue", 0, 130.0).unwrap();
    assert!(a.starts_with(b"\x89PNG"));
    assert_eq!(a, b);
    let templates: Value = serde_json::from_str(&stamp_templates("en")).unwrap();
    let russian: Value = serde_json::from_str(&stamp_templates("ru")).unwrap();
    assert_ne!(templates[0]["title"], russian[0]["title"], "template titles follow the language");
    let fallback: Value = serde_json::from_str(&stamp_templates("ja")).unwrap();
    assert_eq!(templates[0]["title"], fallback[0]["title"], "English for languages marks42 has no titles in");
    let template = &templates[0];
    let mut values = serde_json::Map::new();
    for field in template["fields"].as_array().unwrap() {
        if field["date"] == true {
            values.insert(field["key"].as_str().unwrap().into(), "26/11/2026".into());
        }
    }
    let id = template["id"].as_str().unwrap();
    let stamp = stamp_png(id, &Value::Object(values).to_string(), "", "99", 1.0).unwrap();
    assert!(stamp.starts_with(b"\x89PNG"));
}

#[test]
fn edit_sessions_create_edit_undo_and_save() {
    let doc = edit_new("document").unwrap();
    let snap: Value = serde_json::from_str(&edit_snapshot(doc, "{}").unwrap()).unwrap();
    let first = snap["blocks"][0]["id"].as_u64().unwrap();
    let request = json!([
        { "command": "insert_text", "at": { "id": first, "offset": 0 }, "text": "Title\nBody" },
        { "command": "set_paragraph_style", "ids": [first], "style": "heading1" },
    ]);
    edit_apply(doc, &request.to_string()).unwrap();
    let docx = edit_save(doc, "docx", false).unwrap();
    let html = document_html(&docx, "docx").unwrap();
    assert!(html.contains("<h1") && html.contains("Title") && html.contains("Body"), "{html}");
    let status: Value = serde_json::from_str(&edit_undo(doc).unwrap()).unwrap();
    assert_eq!(status, json!({ "changed": true, "canUndo": false, "canRedo": true, "dirty": false }));
    let status: Value = serde_json::from_str(&edit_redo(doc).unwrap()).unwrap();
    assert_eq!(status["dirty"], true);
    edit_mark_saved(doc).unwrap();
    let snap: Value = serde_json::from_str(&edit_snapshot(doc, "").unwrap()).unwrap();
    assert_eq!(snap["dirty"], false);
    assert!(edit_apply(doc, "{\"command\":\"bogus\"}").is_err());
    edit_close(doc);
    assert!(edit_snapshot(doc, "{}").is_err(), "closed");

    let book = edit_new("spreadsheet").unwrap();
    edit_apply(book, &json!({ "command": "set_cells", "range": "A1", "values": [[2], [3], ["=SUM(A1:A2)"]] }).to_string()).unwrap();
    edit_apply(book, &json!({ "command": "insert_rows", "row": 1, "count": 1 }).to_string()).unwrap();
    let xlsx = edit_save(book, "xlsx", false).unwrap();
    let shown: Value = serde_json::from_str(&spreadsheet_json(&xlsx, "xlsx", 100, 10).unwrap()).unwrap();
    let cells = shown["sheets"][0]["cells"].as_array().unwrap();
    assert!(cells.iter().any(|c| c[0] == 3 && c[1] == 0 && c[2] == "5"), "{cells:?}");
    let opened = edit_open(&xlsx, "xlsx").unwrap();
    let snap: Value = serde_json::from_str(&edit_snapshot(opened, "{\"sheet\":0}").unwrap()).unwrap();
    assert!(snap["sheet"]["inputs"].as_array().unwrap().iter().any(|c| c[2] == "=SUM(A2:A3)"));
    assert!(edit_image(opened, 1).is_err());
    edit_close(book);
    edit_close(opened);
    assert!(edit_new("drawing").is_err());
    assert!(edit_open(b"", "pdf").is_err());
}

#[test]
fn markup_sessions_edit_the_source_and_save_in_the_file_encoding() {
    let bytes = b"\xEF\xBB\xBF# Title\r\n\r\nHello world\r\n";
    let id = markup_open(bytes, "md").unwrap();
    let info: Value = serde_json::from_str(&markup_info(id).unwrap()).unwrap();
    assert_eq!(info, serde_json::json!({"kind": "markdown", "encoding": "utf-8", "bom": true, "lineEnding": "lf"}));
    let blocks: Value = serde_json::from_str(&markup_blocks(id).unwrap()).unwrap();
    assert_eq!(blocks[0]["style"], "heading");
    assert_eq!(markup_text(id).unwrap(), "Title\nHello world");
    assert_eq!(markup_save(id).unwrap(), bytes, "unedited file saves byte-exact");
    // Bold "world": rendered 12..17.
    let change: Value = serde_json::from_str(&markup_apply(id, r#"{"op":"toggle","span":"strong","from":12,"to":17}"#).unwrap()).unwrap();
    assert!(markup_source(id).unwrap().contains("**world**"));
    // Undo as the Mac does it: a source edit back to the old text.
    let (from, text) = (change["from"].as_u64().unwrap(), change["text"].as_str().unwrap());
    let undo = serde_json::json!({"op": "source", "from": from, "to": from + text.encode_utf16().count() as u64, "text": change["old"]});
    markup_apply(id, &undo.to_string()).unwrap();
    assert_eq!(markup_save(id).unwrap(), bytes);
    assert!(markup_apply(id, "{\"op\":\"nope\"}").is_err());
    // Link on "Hello" (rendered 6..11) and a table after the paragraph.
    markup_apply(id, r#"{"op":"link","from":6,"to":11,"href":"https://example.com"}"#).unwrap();
    assert!(markup_source(id).unwrap().contains("[Hello](https://example.com)"), "{}", markup_source(id).unwrap());
    let table: Value = serde_json::from_str(&markup_apply(id, r#"{"op":"table","at":6,"rows":2,"columns":2,"header":["A","B"]}"#).unwrap()).unwrap();
    assert!(table["blocks"].as_array().unwrap().iter().any(|b| b["style"] == "table" && b["cells"].as_array().is_some_and(|c| !c.is_empty())));
    assert!(markup_source(id).unwrap().contains("| A"), "{}", markup_source(id).unwrap());
    markup_close(id);
    assert!(markup_source(id).is_err());
    assert!(markup_open(b"x", "docx").is_err());
    let html = markup_open(b"<p>a</p>", "page.HTM").unwrap();
    markup_apply(html, r#"{"op":"replace","from":1,"to":1,"text":"b"}"#).unwrap();
    assert_eq!(markup_source(html).unwrap(), "<p>ab</p>");
    markup_close(html);
}

#[test]
fn source_files_open_edit_and_save() {
    let bytes = b"def f():\r\n    return 1\r\n";
    let opened: Value = serde_json::from_str(&source_open(bytes, Some("tool.py")).unwrap()).unwrap();
    assert_eq!(opened["text"], "def f():\n    return 1\n");
    assert_eq!((opened["language"].as_str(), opened["lineEnding"].as_str()), (Some("python"), Some("crlf")));
    assert_eq!(opened["indentUnit"], "    ");
    assert_eq!(source_save(opened["text"].as_str().unwrap(), &opened.to_string()).unwrap(), bytes);
    assert!(source_save("x", "{}").is_err());
    let tokens: Value = serde_json::from_str(&source_tokens("x = 1 # c", "python")).unwrap();
    assert_eq!(tokens, serde_json::json!([4, 5, 3, 6, 9, 0]));
    let edit: Value = serde_json::from_str(&source_newline("if x:", 5, 5, "python", "  ")).unwrap();
    assert_eq!(edit, serde_json::json!({"from": 5, "to": 5, "text": "\n  ", "selection": [8, 8]}));
    let edit: Value = serde_json::from_str(&source_shift("a\nb", 0, 3, true, "\t")).unwrap();
    assert_eq!(edit["text"], "\ta\n\tb");
    let edit: Value = serde_json::from_str(&source_tab("ab", 1, 1, "  ")).unwrap();
    assert_eq!(edit["selection"], serde_json::json!([3, 3]));
    let edit: Value = serde_json::from_str(&source_comment("x", 0, 0, "rust")).unwrap();
    assert_eq!(edit["text"], "// x");
    assert_eq!(source_comment("{}", 0, 0, "json"), "null");
    assert_eq!(source_indent_unit("a\n\tb", "c"), "\t");
    assert_eq!(source_detect(None, "#!/bin/sh\n"), "shell");
    assert!(source_is_source_file("a.json") && source_is_source_file("yml") && source_is_source_file("Makefile"));
    assert!(!source_is_source_file("a.md") && !source_is_source_file("x.htm") && !source_is_source_file("a.txt") && !source_is_source_file("a.docx"));
    let languages: Value = serde_json::from_str(&source_languages()).unwrap();
    assert_eq!(languages[0]["id"], "text");
    assert!(languages.as_array().unwrap().iter().any(|l| l["id"] == "css" && l["blockComment"] == serde_json::json!(["/*", "*/"])));
}

#[test]
fn documents_and_edit_sessions_print_to_pdf() {
    let docx = document_convert(MARKDOWN, "md", "docx", false).unwrap();
    let odt = document_convert(MARKDOWN, "md", "odt", false).unwrap();
    let rtf = document_convert(&odt, "odt", "rtf", true).unwrap();
    for (bytes, from) in [(&docx, "docx"), (&odt, "odt"), (&rtf, "rtf"), (&MARKDOWN.to_vec(), "md")] {
        let pdf = lopdf::Document::load_mem(&document_pdf(bytes, from, "Report").unwrap()).unwrap();
        assert_eq!(pdf.get_pages().len(), 1, "{from}");
        let text: String = pdf.extract_text(&[1]).unwrap().split_whitespace().collect();
        assert!(text.contains("Report") && text.contains("Helloworldfromoff42."), "{from}: {text}");
    }
    assert!(document_pdf(b"x", "pdf", "").is_err());
    // The edited state of a session, without saving it.
    let doc = edit_new("document").unwrap();
    let snap: Value = serde_json::from_str(&edit_snapshot(doc, "{}").unwrap()).unwrap();
    let first = snap["blocks"][0]["id"].as_u64().unwrap();
    edit_apply(doc, &json!({ "command": "insert_text", "at": { "id": first, "offset": 0 }, "text": "Привет из сессии" }).to_string()).unwrap();
    let pdf = lopdf::Document::load_mem(&edit_pdf(doc, "Черновик").unwrap()).unwrap();
    let text: String = pdf.extract_text(&[1]).unwrap().split_whitespace().collect();
    assert!(text.contains("Приветизсессии"), "{text}");
    let status: Value = serde_json::from_str(&edit_snapshot(doc, "{}").unwrap()).unwrap();
    assert_eq!(status["dirty"], true, "printing does not mark the session saved");
    let book = edit_new("spreadsheet").unwrap();
    assert!(edit_pdf(book, "").is_err());
    edit_close(doc);
    edit_close(book);
}

#[test]
fn epub_and_word97_documents_open_convert_and_edit() {
    let word97 = include_bytes!("../../doc42-core/fixtures/word97-basic.doc");
    let epub = include_bytes!("../../doc42-core/fixtures/epub3-sample.epub");
    assert!(DOCUMENT_OPEN_FORMATS.contains(&"doc") && DOCUMENT_OPEN_FORMATS.contains(&"epub"));
    assert!(DOCUMENT_SAVE_FORMATS.contains(&"epub") && !DOCUMENT_SAVE_FORMATS.contains(&"doc"));
    assert!(!document_writable("doc") && document_writable(".EPUB"));
    assert!(document_html(word97, "doc").unwrap().contains("Привет, мир"));
    let docx = document_convert(word97, "doc", "docx", false).unwrap();
    assert!(document_convert(word97, "doc", "doc", false).is_err(), "Word 97 is read only");
    assert!(document_pdf(word97, "doc", "Old").unwrap().starts_with(b"%PDF"));
    // An EPUB opens in an edit session and saves back as EPUB; a Word 97 session saves as .docx.
    let id = edit_open(epub, "epub").unwrap();
    let saved = edit_save(id, "epub", false).unwrap();
    assert_eq!(document_info(&saved, "epub").unwrap(), document_info(epub, "epub").unwrap());
    edit_close(id);
    let id = edit_open(word97, "doc").unwrap();
    assert!(edit_save(id, "doc", false).is_err());
    let saved = edit_save(id, "docx", false).unwrap();
    assert_eq!(document_html(&saved, "docx").unwrap(), document_html(&docx, "docx").unwrap());
    edit_close(id);
    let book = document_convert(MARKDOWN, "md", "epub", false).unwrap();
    assert!(document_html(&book, "epub").unwrap().contains("world"));
}

#[test]
fn spreadsheets_and_presentations_print_to_pdf() {
    let pages = |pdf: &[u8]| lopdf::Document::load_mem(pdf).unwrap().get_pages().len();
    let xlsx = include_bytes!("../../../../web/test/fixtures/sheets.xlsx");
    let active = spreadsheet_pdf(xlsx, "xlsx", "").unwrap();
    let all = spreadsheet_pdf(xlsx, "xlsx", r#"{"allSheets": true}"#).unwrap();
    assert!(pages(&all) >= pages(&active) && pages(&active) >= 1);
    assert!(spreadsheet_pdf(xlsx, "xlsx", r#"{"area": "A1"}"#).is_err());
    // One chosen sheet by position or name (the fixture's sheets are November and October).
    let one = |o: &str| spreadsheet_pdf(xlsx, "xlsx", o).map(|pdf| pages(&pdf));
    let october = one(r#"{"sheet": "October", "charts": false}"#).unwrap();
    assert_eq!(october, one(r#"{"sheet": 1, "charts": false}"#).unwrap());
    assert_eq!(one(r#"{"sheet": 0, "charts": false}"#).unwrap() + october, one(r#"{"allSheets": true, "charts": false}"#).unwrap());
    assert!(one(r#"{"sheet": 2}"#).is_err());
    // An edit session prints its unsaved workbook.
    let book = edit_new("spreadsheet").unwrap();
    edit_apply(book, &json!({ "command": "set_cells", "range": "A1", "values": [["Unsaved total"]] }).to_string()).unwrap();
    let pdf = edit_pdf_with(book, "").unwrap();
    let doc = lopdf::Document::load_mem(&pdf).unwrap();
    assert!(doc.extract_text(&[1]).unwrap().contains("Unsaved total"));
    edit_close(book);

    let pptx = include_bytes!("../../../../web/test/fixtures/sample.pptx");
    let slides = pages(&presentation_pdf(pptx, "pptx", "").unwrap());
    assert!(slides >= 1);
    assert_eq!(pages(&presentation_pdf(pptx, "pptx", r#"{"layout": "handouts", "handouts": 9}"#).unwrap()), slides.div_ceil(9));
    assert!(pages(&presentation_pdf(pptx, "pptx", r#"{"layout": "notes"}"#).unwrap()) >= slides);
    // An open deck prints its edited slides.
    let id = presentation::deck_open(pptx, "pptx").unwrap();
    assert_eq!(pages(&presentation::deck_pdf(id, "").unwrap()), slides);
    assert_eq!(pages(&presentation::deck_pdf(id, r#"{"layout": "handouts", "handouts": 1}"#).unwrap()), slides);
    presentation::deck_close(id);
}

#[test]
fn font_needs_ignore_markdown_pictures() {
    let md = b"# Report\n\n![Chart](images/chart.png)\n\nText.\n";
    let needs: Value = serde_json::from_str(&document_font_needs(md, "md").unwrap()).unwrap();
    assert!(needs["scripts"].is_array());
}
