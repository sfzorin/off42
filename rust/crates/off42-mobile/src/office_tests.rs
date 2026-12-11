use super::*;
use crate::FileKind;
use serde_json::{json, Value};
use std::io::{Read, Write};

fn png(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let image = image::RgbImage::from_fn(width, height, |x, y| image::Rgb(color(x, y)));
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn value(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn zip_entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut file = zip.by_index(i).unwrap();
            let mut data = Vec::new();
            file.read_to_end(&mut data).unwrap();
            (file.name().to_owned(), data)
        })
        .collect()
}

fn entry(bytes: &[u8], name: &str) -> String {
    String::from_utf8(zip_entries(bytes).into_iter().find(|e| e.0 == name).unwrap_or_else(|| panic!("no {name}")).1).unwrap()
}

fn rezip(entries: Vec<(String, Vec<u8>)>) -> Vec<u8> {
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in entries {
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// Image XObjects of a PDF as (width, height, first pixel RGB).
fn pdf_images(pdf: &[u8]) -> Vec<(i64, i64, Vec<u8>)> {
    let doc = lopdf::Document::load_mem(pdf).unwrap();
    doc.objects
        .values()
        .filter_map(|o| o.as_stream().ok())
        .filter(|s| s.dict.get(b"Subtype").and_then(|t| t.as_name()).ok() == Some(b"Image".as_slice()))
        .filter(|s| s.dict.get(b"ColorSpace").and_then(|c| c.as_name()).ok() == Some(b"DeviceRGB".as_slice()))
        .map(|s| {
            let w = s.dict.get(b"Width").unwrap().as_i64().unwrap();
            let h = s.dict.get(b"Height").unwrap().as_i64().unwrap();
            let data = s.decompressed_content().unwrap_or_else(|_| s.content.clone());
            (w, h, data[..3].to_vec())
        })
        .collect()
}

// MARK: - Presentations

#[test]
fn presentation_session_slide_commands_survive_pptx_and_undo() {
    let deck = PresentationSession::blank(String::new()).unwrap();
    let apply = |command: Value| value(&deck.apply(command.to_string(), Vec::new()).unwrap());
    apply(json!({"command":"add_slide","layout":"two-content","title":"Plan","body":"One\nTwo"}));
    apply(json!({"command":"add_slide","layout":"title-only","title":"Third"}));
    apply(json!({"command":"duplicate_slide","slide":1}));
    apply(json!({"command":"set_hidden","slide":3,"hidden":true}));
    apply(json!({"command":"move_slide","from":2,"to":0}));
    apply(json!({"command":"delete_slide","slide":1}));
    let state = value(&deck.state());
    let titles: Vec<&str> = state["slides"].as_array().unwrap().iter().map(|s| s["title"].as_str().unwrap()).collect();
    // Duplicate of "Plan" moved first, the blank title slide deleted, the hidden "Third" last.
    assert_eq!(titles, ["Plan", "Plan", "Third"]);
    assert_eq!(state["slides"][2]["hidden"], true);

    // Objects on slide 1: a shape, a picture, a chart; geometry; run formatting; another layout.
    let shape = apply(json!({"command":"insert","slide":1,"kind":"shape","preset":"star5","x":10,"y":20,"width":100,"height":80}))["result"]["object"].as_u64().unwrap();
    let picture = png(8, 4, |_, _| [200, 30, 30]);
    let pic = value(&deck.apply(json!({"command":"insert","slide":1,"kind":"picture","width":80,"height":40}).to_string(), picture).unwrap())["result"]["object"].as_u64().unwrap();
    let chart = apply(json!({"command":"insert","slide":1,"kind":"chart","chartType":"Pie","grid":"\tSales\nNorth\t3\nSouth\t5","title":"Regions"}))["result"]["object"].as_u64().unwrap();
    apply(json!({"command":"update","slide":1,"objects":[{"id":pic,"x":300,"y":200,"width":120,"height":60,"rotation":0}]}));
    let objects = value(&deck.slide(1, r#"{"objects":true}"#.into()).unwrap())["objects"].clone();
    let text_box = objects.as_array().unwrap().iter().find(|o| o["text"] == "Plan").unwrap()["id"].as_u64().unwrap();
    apply(json!({"command":"format_runs","slide":1,"object":text_box,"paragraph":0,"from":1,"to":3,"bold":true,"color":"#ff0000"}));
    apply(json!({"command":"set_theme","name":"Midnight"}));
    assert!(deck.status().can_undo && deck.status().dirty);

    let saved = deck.save("pptx".into()).unwrap();
    let reopened = PresentationSession::open(saved.clone(), "Deck.pptx".into()).unwrap();
    let state = value(&reopened.state());
    assert_eq!(state["slides"].as_array().unwrap().len(), 3);
    assert_eq!(state["slides"][2]["hidden"], true);
    // The theme's colours are written into the file (its name is not).
    assert!(value(&reopened.slide(0, String::new()).unwrap())["svg"].as_str().unwrap().contains("fill=\"#141b2d\""));
    let slide = value(&reopened.slide(1, r#"{"objects":true}"#.into()).unwrap());
    let objects = slide["objects"].as_array().unwrap();
    assert_eq!(objects.iter().filter(|o| o["kind"] == "Picture").count(), 1);
    let pic = objects.iter().find(|o| o["kind"] == "Picture").unwrap();
    assert!((pic["x"].as_f64().unwrap() - 300.0).abs() < 0.5 && (pic["width"].as_f64().unwrap() - 120.0).abs() < 0.5, "{pic}");
    assert!(objects.iter().any(|o| o["kind"] == "Chart"), "{slide}");
    assert!(objects.iter().any(|o| o["preset"].is_string() || o["shape"].is_string() || o["kind"] == "Rectangle"));
    let title = objects.iter().find(|o| o["text"] == "Plan").expect("title box");
    let runs: Vec<(&str, &str)> = title["paragraphs"][0]["runs"].as_array().unwrap().iter()
        .map(|r| (r["text"].as_str().unwrap(), r["color"].as_str().unwrap())).collect();
    assert_eq!(runs.len(), 3, "{title}");
    assert_eq!(runs[1], ("la", "#ff0000"), "characters 1..3 keep their own colour after saving");
    assert_ne!(runs[0].1, "#ff0000");
    let charts: Vec<String> = zip_entries(&saved).into_iter().map(|e| e.0).filter(|n| n.starts_with("ppt/charts/chart")).collect();
    assert_eq!(charts.len(), 1);
    assert!(entry(&saved, &charts[0]).contains("pieChart"));
    let _ = (shape, chart);

    // Layout change keeps the outline text.
    apply(json!({"command":"set_layout","slide":0,"layout":"section"}));
    let state = value(&deck.state());
    assert_eq!(state["slides"][0]["title"], "Plan");

    // Errors change nothing.
    let before = deck.state();
    assert!(deck.apply(json!({"command":"set_layout","slide":0,"layout":"nonsense"}).to_string(), vec![]).is_err());
    assert!(deck.apply(json!({"command":"format_runs","slide":1,"object":text_box,"paragraph":0,"from":2,"to":99,"bold":true}).to_string(), vec![]).is_err());
    assert!(deck.apply(json!({"command":"insert","slide":1,"kind":"chart","grid":"no tabs"}).to_string(), vec![]).is_err());
    assert!(deck.apply(json!({"command":"insert","slide":1,"kind":"picture","width":10,"height":10}).to_string(), vec![]).is_err());
    assert_eq!(deck.state(), before);

    // Undo walks back to the first state.
    while deck.undo() {}
    assert_eq!(value(&deck.state())["slides"].as_array().unwrap().len(), 1);
    assert!(deck.redo());
    assert!(matches!(PresentationSession::open(b"nope".to_vec(), "pptx".into()), Err(_)));
    assert_eq!(deck.slide_pdf(0).map(|p| p.starts_with(b"%PDF")).ok(), Some(true));
    assert!(deck.slide_pdf(9).is_err());
    assert!(presentation_layouts().contains(&"two-content".to_string()));
    assert!(presentation_shapes().len() > 20);
    assert!(presentation_chart_types().contains(&"Pie".to_string()));
}

#[test]
fn cropped_pictures_draw_only_their_srcrect() {
    // A picture whose left half is red and right half blue, cropped to its right half.
    let deck = PresentationSession::blank(String::new()).unwrap();
    let picture = png(40, 20, |x, _| if x < 20 { [255, 0, 0] } else { [0, 0, 255] });
    deck.apply(json!({"command":"insert","slide":0,"kind":"picture","width":200,"height":100}).to_string(), picture).unwrap();
    let saved = deck.save("pptx".into()).unwrap();
    let mut entries = zip_entries(&saved);
    let slide = entries.iter_mut().find(|e| e.0 == "ppt/slides/slide1.xml").unwrap();
    let xml = String::from_utf8(slide.1.clone()).unwrap();
    assert!(xml.contains("<a:stretch>"));
    slide.1 = xml.replacen("<a:stretch>", "<a:srcRect l=\"50000\"/><a:stretch>", 1).into_bytes();
    let cropped = rezip(entries);

    let pdf = crate::presentation_pdf(cropped.clone(), "pptx".into(), String::new()).unwrap();
    let images = pdf_images(&pdf);
    assert_eq!(images.len(), 1, "{images:?}");
    assert_eq!((images[0].0, images[0].1), (20, 20));
    assert_eq!(images[0].2, vec![0, 0, 255], "only the blue half is drawn");
    // The uncropped file draws the whole picture.
    let whole = pdf_images(&crate::presentation_pdf(saved, "pptx".into(), String::new()).unwrap());
    assert_eq!((whole[0].0, whole[0].2.clone()), (40, vec![255, 0, 0]));
    // Editing the cropped deck keeps the crop in the file.
    let session = PresentationSession::open(cropped, "pptx".into()).unwrap();
    let objects = value(&session.slide(0, r#"{"objects":true}"#.into()).unwrap())["objects"].clone();
    let id = objects.as_array().unwrap().iter().find(|o| o["kind"] == "Picture").unwrap()["id"].as_u64().unwrap();
    session.apply(json!({"command":"update","slide":0,"objects":[{"id":id,"x":5}]}).to_string(), vec![]).unwrap();
    let moved = session.save("pptx".into()).unwrap();
    assert!(entry(&moved, "ppt/slides/slide1.xml").contains("srcRect l=\"50000\""));
    assert_eq!(pdf_images(&session.slide_pdf(0).unwrap())[0].0, 20);
    // A crop that leaves nothing is still refused as unsupported content.
    let mut entries = zip_entries(&moved);
    let slide = entries.iter_mut().find(|e| e.0 == "ppt/slides/slide1.xml").unwrap();
    slide.1 = String::from_utf8(slide.1.clone()).unwrap().replace("l=\"50000\"", "l=\"60000\" r=\"60000\"").into_bytes();
    assert!(crate::presentation_pdf(rezip(entries), "pptx".into(), String::new()).is_err());
}

// MARK: - Documents

fn first_id(session: &EditSession) -> u64 {
    value(&session.snapshot(String::new()).unwrap())["blocks"][0]["id"].as_u64().unwrap()
}

fn paragraphs(snapshot: &Value) -> Vec<Value> {
    snapshot["blocks"].as_array().unwrap().iter().filter(|b| b["type"] == "paragraph").cloned().collect()
}

#[test]
fn document_review_formatting_and_layout_commands_survive_docx() {
    let doc = EditSession::blank(FileKind::Document).unwrap();
    let p = first_id(&doc);
    let at = |id: u64, offset: usize| json!({"id": id, "offset": offset});
    doc.apply(json!({"command":"insert_text","at":at(p,0),"text":"E=mc2 see site\nTasks\nMilk\nNext page"}).to_string()).unwrap();
    let ids: Vec<u64> = paragraphs(&value(&doc.snapshot(String::new()).unwrap())).iter().map(|b| b["id"].as_u64().unwrap()).collect();
    assert_eq!(ids.len(), 4);
    let commands = json!([
        {"command":"apply_text_style","from":at(ids[0],4),"to":at(ids[0],5),"position":"superscript"},
        {"command":"set_link","from":at(ids[0],10),"to":at(ids[0],14),"url":"https://off42.cc"},
        {"command":"set_spacing","ids":[ids[1]],"before_pt":12,"after_pt":6,"line":1.5},
        {"command":"set_spacing","ids":[ids[2]],"line_exact_pt":18},
        {"command":"set_checklist","ids":[ids[1],ids[2]],"on":true},
        {"command":"set_checked","id":ids[2]},
        {"command":"insert_page_break","at":at(ids[3],0)},
        {"command":"add_comment","from":at(ids[0],0),"to":at(ids[0],5),"text":"Check units","author":"Ann"}
    ]);
    doc.apply(commands.to_string()).unwrap();
    let comment = doc.comments().unwrap()[0].id;
    doc.apply(json!({"command":"reply_comment","id":comment,"text":"Fine","author":"Bob"}).to_string()).unwrap();
    doc.apply(json!({"command":"add_comment","from":at(ids[3],0),"to":at(ids[3],4),"text":"Open"}).to_string()).unwrap();
    doc.apply(json!({"command":"edit_comment","id":comment,"resolved":true}).to_string()).unwrap();
    assert_eq!(doc.page_count().unwrap(), 2);

    let check = |snapshot: &Value, comments: &[DocComment]| {
        let ps = paragraphs(snapshot);
        let runs = ps[0]["runs"].as_array().unwrap();
        assert!(runs.iter().any(|r| r["text"] == "2" && r["position"] == "superscript"), "{runs:?}");
        assert!(runs.iter().any(|r| r["text"] == "site" && r["link"] == "https://off42.cc"), "{runs:?}");
        assert_eq!(ps[1]["spacing"], json!({"before": 12.0, "after": 6.0, "line": 1.5}));
        assert_eq!(ps[2]["spacing"]["exact"], 18.0);
        assert_eq!((ps[1]["checked"].clone(), ps[2]["checked"].clone(), ps[0]["checked"].clone()), (json!(false), json!(true), Value::Null));
        assert_eq!(ps[1]["runs"][0]["text"].as_str().unwrap().chars().next(), Some('\u{2610}'));
        assert_eq!(ps[3]["pageBreakBefore"], true);
        assert_eq!(comments.len(), 3);
        let thread: Vec<&DocComment> = comments.iter().filter(|c| c.quote == "E=mc2").collect();
        assert_eq!(thread.len(), 2);
        assert!(thread.iter().all(|c| c.resolved), "{comments:?}");
        assert_eq!(thread[1].reply_to, Some(thread[0].id));
        assert_eq!((thread[1].author.as_str(), thread[1].text.as_str()), ("Bob", "Fine"));
        assert!(!comments.iter().find(|c| c.text == "Open").unwrap().resolved);
    };
    check(&value(&doc.snapshot(String::new()).unwrap()), &doc.comments().unwrap());
    let docx = doc.save("docx".into(), false).unwrap();
    assert!(entry(&docx, "word/commentsExtendedDOC42.xml").contains("w15:done=\"1\""));
    let reopened = EditSession::open(docx.clone(), "docx".into()).unwrap();
    check(&value(&reopened.snapshot(String::new()).unwrap()), &reopened.comments().unwrap());
    assert_eq!(reopened.page_count().unwrap(), 2);
    // Saving the reopened file again keeps the states.
    let again = EditSession::open(reopened.save("docx".into(), false).unwrap(), "docx".into()).unwrap();
    assert_eq!(again.comments().unwrap().iter().filter(|c| c.resolved).count(), 2);

    // The PDF has the pages and embeds every font it uses.
    let pdf = reopened.pdf(r#"{"title":"Review"}"#.into()).unwrap();
    let parsed = lopdf::Document::load_mem(&pdf).unwrap();
    assert_eq!(parsed.get_pages().len(), 2);
    let descriptors: Vec<&lopdf::Dictionary> = parsed
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .filter(|d| d.get(b"Type").and_then(|t| t.as_name()).ok() == Some(b"FontDescriptor".as_slice()))
        .collect();
    assert!(!descriptors.is_empty() && descriptors.iter().all(|d| d.get(b"FontFile2").is_ok() || d.get(b"FontFile3").is_ok()));

    // Undo takes back one request; bad requests fail and change nothing.
    assert!(doc.undo());
    assert!(doc.comments().unwrap().iter().all(|c| !c.resolved));
    for bad in [
        json!({"command":"set_link","from":at(ids[0],0),"to":at(ids[0],2),"url":"javascript:alert(1)"}),
        json!({"command":"apply_text_style","from":at(ids[0],0),"to":at(ids[0],2),"position":"sideways"}),
        json!({"command":"set_spacing","ids":[ids[0]],"line":9}),
        json!({"command":"set_checked","id":ids[0]}),
        json!({"command":"add_comment","from":at(ids[0],0),"to":at(ids[1],1),"text":"Across"}),
        json!({"command":"reply_comment","id":9999,"text":"x"}),
    ] {
        let before = doc.snapshot(String::new()).unwrap();
        assert!(doc.apply(bad.to_string()).is_err(), "{bad}");
        assert_eq!(doc.snapshot(String::new()).unwrap(), before);
    }
    let sheet = EditSession::blank(FileKind::Spreadsheet).unwrap();
    assert!(matches!(sheet.page_count(), Err(Off42Error::InvalidInput { .. })));
}

#[test]
fn document_table_cells_and_find_replace_across_runs() {
    let doc = EditSession::blank(FileKind::Document).unwrap();
    let p = first_id(&doc);
    doc.apply(json!({"command":"insert_text","at":{"id":p,"offset":0},"text":"Hello world"}).to_string()).unwrap();
    doc.apply(json!({"command":"apply_text_style","from":{"id":p,"offset":3},"to":{"id":p,"offset":8},"bold":true}).to_string()).unwrap();
    let r = value(&doc.apply(json!({"command":"replace_text","find":"lo wo","replace":"p, Wo"}).to_string()).unwrap());
    assert_eq!(r["replaced"], 1);
    doc.apply(json!({"command":"insert_table","after_id":p,"rows":[["a","b"],["c","d"]]}).to_string()).unwrap();
    let table = value(&doc.snapshot(String::new()).unwrap())["blocks"].as_array().unwrap().iter().find(|b| b["type"] == "table").unwrap()["id"].as_u64().unwrap();
    doc.apply(json!({"command":"set_cell_text","id":table,"row":1,"col":0,"text":"Total\nnet"}).to_string()).unwrap();
    assert!(doc.apply(json!({"command":"set_cell_text","id":table,"row":5,"col":0,"text":"x"}).to_string()).is_err());
    let reopened = EditSession::open(doc.save("docx".into(), false).unwrap(), "docx".into()).unwrap();
    let snapshot = value(&reopened.snapshot(String::new()).unwrap());
    let text: String = snapshot["blocks"][0]["runs"].as_array().unwrap().iter().map(|r| r["text"].as_str().unwrap()).collect();
    assert_eq!(text, "Help, World");
    let table = snapshot["blocks"].as_array().unwrap().iter().find(|b| b["type"] == "table").unwrap();
    let cell: Vec<String> = table["rows"][1][0]["paragraphs"].as_array().unwrap().iter()
        .map(|p| p["runs"].as_array().unwrap().iter().map(|r| r["text"].as_str().unwrap()).collect()).collect();
    assert_eq!(cell, ["Total", "net"]);
    assert_eq!(table["rows"][0][1]["paragraphs"][0]["runs"][0]["text"], "b");
}

// MARK: - Spreadsheets

#[test]
fn duplicating_a_sheet_with_a_chart_copies_the_chart() {
    let book = EditSession::blank(FileKind::Spreadsheet).unwrap();
    book.apply(json!([
        {"command":"set_cells","sheet":0,"range":"A1:B3","values":[["Region","Sales"],["North",3],["South",5]]},
        {"command":"add_chart","sheet":0,"kind":"bar","range":"A1:B3","title":"Sales","anchor":"D2"},
        {"command":"duplicate_sheet","sheet":0,"name":"Copy"}
    ]).to_string()).unwrap();
    let xlsx = book.save("xlsx".into(), false).unwrap();
    let names: Vec<String> = zip_entries(&xlsx).into_iter().map(|e| e.0).filter(|n| n.starts_with("xl/charts/chart")).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    let all: String = names.iter().map(|n| entry(&xlsx, n)).collect();
    assert!(all.contains("Copy!$B$2:$B$3") || all.contains("'Copy'!$B$2:$B$3"), "{all}");
    assert!(book.undo());
    assert_eq!(value(&book.snapshot(String::new()).unwrap())["sheets"].as_array().unwrap().len(), 1);
}

// MARK: - Markdown tasks and encodings

#[test]
fn markdown_task_items_toggle_in_the_source() {
    let doc = crate::MarkupDocument::open(b"- [ ] Milk\n- [x] Bread\n".to_vec(), "md".into()).unwrap();
    let tasks = markup_tasks(doc.clone());
    assert_eq!(tasks.iter().map(|t| t.checked).collect::<Vec<_>>(), [false, true]);
    markup_set_task(doc.clone(), 0, None).unwrap();
    markup_set_task(doc.clone(), 1, Some(false)).unwrap();
    assert_eq!(doc.source(), "- [x] Milk\n- [ ] Bread\n");
    assert_eq!(doc.save(), b"- [x] Milk\n- [ ] Bread\n");
    assert!(matches!(markup_set_task(doc.clone(), 5, None), Err(Off42Error::InvalidInput { .. })));
    assert_eq!(markup_tasks_of("* [X] done".into())[0].checked, true);
}

#[test]
fn text_reads_and_writes_chosen_encodings_and_line_endings() {
    let koi8 = text_encode("Привет\nмир".into(), "koi8-r".into(), false, "crlf".into()).unwrap();
    assert_eq!(koi8, [0xF0, 0xD2, 0xC9, 0xD7, 0xC5, 0xD4, b'\r', b'\n', 0xCD, 0xC9, 0xD2]);
    assert_eq!(text_decode(koi8, "koi8-r".into()).unwrap(), "Привет\r\nмир");
    let cp1252 = text_encode("€ café".into(), "windows-1252".into(), false, "lf".into()).unwrap();
    assert_eq!(cp1252, [0x80, b' ', b'c', b'a', b'f', 0xE9]);
    assert_eq!(text_decode(cp1252.clone(), "windows-1252".into()).unwrap(), "€ café");
    assert_eq!(text_decode(cp1252.clone(), "windows-1251".into()).unwrap(), "Ђ cafй");
    assert_eq!(text_decode(cp1252, "iso-8859-1".into()).unwrap(), "\u{80} café");
    let utf16 = text_encode("Aé\r\nB".into(), "utf-16be".into(), true, "lf".into()).unwrap();
    assert_eq!(utf16, [0xFE, 0xFF, 0, b'A', 0, 0xE9, 0, b'\n', 0, b'B']);
    assert_eq!(text_decode(utf16, "utf-16be".into()).unwrap(), "Aé\nB");
    assert_eq!(text_encode("x".into(), "utf-8".into(), true, "lf".into()).unwrap(), [0xEF, 0xBB, 0xBF, b'x']);
    assert!(matches!(text_encode("€".into(), "koi8-r".into(), false, "lf".into()), Err(Off42Error::InvalidInput { .. })));
    assert!(text_encode("Ā".into(), "iso-8859-1".into(), false, "lf".into()).is_err());
    assert!(text_decode(vec![0xFF, 0xFE, 0x41], "utf-8".into()).is_err());
    assert!(text_decode(vec![0x41], "utf-16le".into()).is_err());
    assert!(text_encode("x".into(), "ebcdic".into(), false, "lf".into()).is_err());
    assert!(text_encode("x".into(), "utf-8".into(), false, "cr".into()).is_err());
    assert_eq!(text_encodings().len(), 7);
}

// MARK: - Labels

#[test]
fn labels_bind_columns_check_barcodes_render_rows_and_write_printer_files() {
    let csv = "Name;EAN\nBolt;400638133393\nNut;4006381333931\n";
    let table = label_import("parts.csv".into(), csv.as_bytes().to_vec(), true).unwrap();
    assert_eq!(table.headers, ["Name", "EAN"]);
    assert_eq!(table.rows.len(), 2);
    // XLSX rows come from the first sheet's displayed values.
    let book = EditSession::blank(FileKind::Spreadsheet).unwrap();
    book.apply(json!({"command":"set_cells","sheet":0,"range":"A1:B2","values":[["Name","Qty"],["Washer","000742"]]}).to_string()).unwrap();
    let xlsx = label_import("stock.xlsx".into(), book.save("xlsx".into(), false).unwrap(), true).unwrap();
    assert_eq!(xlsx.headers, ["Name", "Qty"]);
    assert_eq!(xlsx.rows[0][0], "Washer");

    let doc = label_new(50.0, 30.0).unwrap();
    let doc = label_set_data(doc, table).unwrap();
    let doc = label_add_field(doc, "Name".into(), String::new(), 2.0, 2.0, 46.0, 8.0).unwrap();
    let doc = label_add_field(doc, "EAN".into(), "ean13".into(), 2.0, 11.0, 46.0, 17.0).unwrap();
    assert_eq!(label_used_columns(doc.clone()).unwrap(), ["Name", "EAN"]);
    assert!(matches!(label_add_field(doc.clone(), "Price".into(), String::new(), 0.0, 0.0, 10.0, 5.0), Err(Off42Error::InvalidInput { .. })));

    assert_eq!(barcode_check("ean13".into(), "400638133393".into()).unwrap().encoded, "4006381333931");
    let wrong = barcode_check("ean13".into(), "4006381333932".into()).unwrap_err();
    assert!(matches!(&wrong, Off42Error::InvalidInput { message } if message.contains("should be 1")), "{wrong:?}");
    assert!(barcode_check("code128".into(), "ABC-123".into()).is_ok());
    assert!(barcode_check("qr".into(), "https://off42.cc".into()).is_ok());
    assert!(barcode_check("datamatrix".into(), "LOT 42".into()).is_ok());
    assert!(barcode_check("nonsense".into(), "1".into()).is_err());

    let row0 = image::load_from_memory(&label_row_png(doc.clone(), 0, 203.0).unwrap()).unwrap();
    let row1 = image::load_from_memory(&label_row_png(doc.clone(), 1, 203.0).unwrap()).unwrap();
    assert_eq!((row0.width(), row0.height()), (400, 240));
    assert_ne!(row0.to_rgba8().into_raw(), row1.to_rgba8().into_raw(), "rows draw their own values");
    assert!(matches!(label_row_png(doc.clone(), 2, 203.0), Err(Off42Error::InvalidInput { .. })));

    let printers = label_printers();
    let zebra = printers.iter().find(|p| p.language == "zpl").unwrap();
    assert_eq!((zebra.darkness_max, zebra.cutter), (30, true));
    let mut output = label_output(doc.clone()).unwrap();
    output.target = "roll".into();
    output.printer = zebra.id.clone();
    output.darkness = Some(20);
    output.cut = true;
    let roll = label_set_output(doc.clone(), output.clone()).unwrap();
    let file = label_printer_file(roll.clone()).unwrap();
    assert_eq!(file.extension, "zpl");
    let text = String::from_utf8(file.data).unwrap();
    assert!(text.starts_with("~SD20^XA^MMC"), "{}", &text[..40]);
    assert_eq!(text.matches("^XA").count(), 2, "one label per data row");
    assert_eq!(label_output(roll).unwrap().darkness, Some(20));
    output.printer = printers.iter().find(|p| p.language == "ezpl").unwrap().id.clone();
    assert!(matches!(label_set_output(doc.clone(), output), Err(Off42Error::InvalidInput { .. })));
    assert!(label_call("formats".into(), String::new()).unwrap().contains("ean13"));
    assert!(label_set_data("{}".into(), LabelTable { headers: vec![], rows: vec![], source: String::new() }).is_err());
}
