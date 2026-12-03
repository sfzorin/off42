//! Commands the web Documents editor uses beyond typing: text size/highlight/strike, find and replace, page setup,
//! review of tracked changes, pictures without captions and editing inside table cells. Each scenario checks the
//! value, Undo/Redo and a saved and reopened DOCX where the change is stored in the file.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use doc42_core::rich::Revision;
use image::{ImageBuffer, ImageFormat, Rgba};
use std::io::Cursor;

fn reopen(d: &Session) -> Session {
    Session::open(&d.save("docx", false).unwrap(), "docx").unwrap()
}

fn runs(d: &Session, index: usize) -> Vec<Value> {
    block(d, index)["runs"].as_array().unwrap().clone()
}

fn png(width: u32, height: u32) -> String {
    let mut bytes = Cursor::new(Vec::new());
    ImageBuffer::from_pixel(width, height, Rgba([20u8, 40, 200, 255])).write_to(&mut bytes, ImageFormat::Png).unwrap();
    STANDARD.encode(bytes.into_inner())
}

#[test]
fn size_highlight_and_strike_apply_undo_and_survive_docx() {
    let mut d = sample_document();
    let body = ids(&d)[1];
    let range = json!({ "command": "apply_text_style", "from": { "id": body, "offset": 6 }, "to": { "id": body, "offset": 11 },
        "size": 18, "highlight": "#ffff00", "strike": true });
    apply(&mut d, range);
    let styled = runs(&d, 1);
    assert_eq!(styled.len(), 3);
    assert_eq!(styled[1]["text"], "brave");
    assert_eq!(styled[1]["size"], 18.0);
    assert_eq!(styled[1]["highlight"], "#ffff00");
    assert_eq!(styled[1]["strike"], true);
    assert!(styled[0].get("size").is_none() && styled[2].get("highlight").is_none());
    d.undo();
    assert_eq!(runs(&d, 1).len(), 1);
    d.redo();
    assert_eq!(runs(&d, 1)[1]["size"], 18.0);
    // Saved and reopened.
    let mut again = reopen(&d);
    let brave = runs(&again, 1).into_iter().find(|r| r["text"] == "brave").unwrap();
    assert_eq!((brave["size"].clone(), brave["highlight"].clone(), brave["strike"].clone()), (json!(18.0), json!("#ffff00"), json!(true)));
    // "none" removes the highlight; sizes outside 1–400 pt are refused.
    let body = ids(&again)[1];
    apply(&mut again, json!({ "command": "apply_text_style", "ids": [body], "highlight": "none" }));
    assert!(runs(&again, 1).iter().all(|r| r.get("highlight").is_none()));
    apply(&mut again, json!({ "command": "apply_text_style", "ids": [body], "color": "#c00000" }));
    assert!(runs(&again, 1).iter().all(|r| r["color"] == "#c00000"));
    apply(&mut again, json!({ "command": "apply_text_style", "ids": [body], "color": "none" }));
    assert!(runs(&again, 1).iter().all(|r| r.get("color").is_none()), "none returns to the automatic colour");
    assert!(again.apply_value(json!({ "command": "apply_text_style", "ids": [body], "size": 0.5 })).is_err());
    assert!(again.apply_value(json!({ "command": "apply_text_style", "ids": [body], "highlight": "yellow" })).is_err());
    // Typing with pending marks carries size and highlight.
    let last = ids(&again)[3];
    apply(&mut again, json!({ "command": "insert_text", "at": { "id": last, "offset": 3 }, "text": "!",
        "marks": { "size": 9, "highlight": "#00ff00" } }));
    let typed = runs(&again, 3).into_iter().find(|r| r["text"] == "!").unwrap();
    assert_eq!((typed["size"].clone(), typed["highlight"].clone()), (json!(9.0), json!("#00ff00")));
}

#[test]
fn find_and_replace_with_and_without_case_one_match_and_all() {
    let mut d = sample_document();
    let [title, body, ..] = ids(&d)[..] else { panic!() };
    apply(&mut d, json!({ "command": "apply_text_style", "from": { "id": body, "offset": 0 }, "to": { "id": body, "offset": 5 }, "bold": true }));
    let found = apply(&mut d, json!({ "command": "find", "text": "O", "match_case": false, "limit": 2 }));
    assert_eq!(found["matches"].as_array().unwrap().len(), 2, "limit caps the matches");
    assert_eq!(found["matches"][0]["length"], 1);
    // One match: the replacement takes the style of the replaced text and the caret ends after it.
    let result = apply(&mut d, json!({ "command": "replace_range", "id": body, "offset": 0, "length": 5, "text": "Howdy" }));
    assert_eq!(result["caret"], json!({ "id": body, "offset": 5 }));
    assert_eq!(runs(&d, 1)[0], json!({ "text": "Howdy", "bold": true, "font": "Arial" }));
    assert!(d.apply_value(json!({ "command": "replace_range", "id": body, "offset": 30, "length": 1, "text": "x" })).is_err());
    // All, ignoring case (the default compares case).
    apply(&mut d, json!({ "command": "replace_text", "find": "report", "replace": "Memo" }));
    assert_eq!(texts(&d)[0], "Report");
    let all = apply(&mut d, json!({ "command": "replace_text", "find": "o", "replace": "0", "match_case": false }));
    assert_eq!(all["replaced"], 5);
    assert_eq!(texts(&d), ["Rep0rt", "H0wdy brave w0rld", "0ne", "Tw0"]);
    let o = texts(&d);
    d.undo();
    assert_eq!(texts(&d), ["Report", "Howdy brave world", "One", "Two"], "replace all is one Undo step");
    d.redo();
    assert_eq!(texts(&d), o);
    assert_eq!(texts(&reopen(&d)), o);
    let _ = title;
}

#[test]
fn page_setup_changes_size_orientation_and_margins_with_undo_and_docx() {
    let mut d = sample_document();
    assert_eq!(snapshot(&d)["page"]["widthMm"], 210.0);
    let landscape = json!({ "command": "set_page_setup", "width_mm": 297, "height_mm": 210,
        "margin_top_mm": 15, "margin_right_mm": 20, "margin_bottom_mm": 15, "margin_left_mm": 30 });
    apply(&mut d, landscape);
    let page = snapshot(&d)["page"].clone();
    assert_eq!(page, json!({ "widthMm": 297.0, "heightMm": 210.0, "marginTopMm": 15.0, "marginRightMm": 20.0,
        "marginBottomMm": 15.0, "marginLeftMm": 30.0 }));
    d.undo();
    assert_eq!(snapshot(&d)["page"]["widthMm"], 210.0);
    d.redo();
    assert_eq!(snapshot(&reopen(&d))["page"], page);
    for bad in [
        json!({ "command": "set_page_setup", "width_mm": 10, "height_mm": 210, "margin_top_mm": 0, "margin_right_mm": 0, "margin_bottom_mm": 0, "margin_left_mm": 0 }),
        json!({ "command": "set_page_setup", "width_mm": 100, "height_mm": 100, "margin_top_mm": 10, "margin_right_mm": 50, "margin_bottom_mm": 10, "margin_left_mm": 45 }),
        json!({ "command": "set_page_setup", "width_mm": 100, "height_mm": 100, "margin_top_mm": -1, "margin_right_mm": 0, "margin_bottom_mm": 0, "margin_left_mm": 0 }),
    ] {
        assert!(d.apply_value(bad).is_err());
    }
    assert_eq!(snapshot(&d)["page"], page);
}

fn with_revisions() -> Session {
    let mut d = sample_document();
    let [_, body, one, _] = ids(&d)[..] else { panic!() };
    let Session::Document(session) = &mut d else { panic!() };
    session
        .doc
        .transact(|s| {
            s.track_changes = true;
            // "brave " deleted; "One" inserted.
            s.revisions.push(Revision { id: 900, start: Position { paragraph: body, offset: 6 }, end: Position { paragraph: body, offset: 12 },
                author: "Ada".into(), insertion: false, date: Some("2026-12-01T10:00:00Z".into()) });
            s.revisions.push(Revision { id: 901, start: Position { paragraph: one, offset: 0 }, end: Position { paragraph: one, offset: 3 },
                author: "Ben".into(), insertion: true, date: None });
            s.next_id = s.next_id.max(1000);
            Ok(())
        })
        .unwrap();
    d
}

#[test]
fn tracked_changes_are_shown_reviewed_one_by_one_and_then_editable() {
    let mut d = reopen(&with_revisions());
    let snap = snapshot(&d);
    assert_eq!(snap["editable"], false);
    assert_eq!(snap["trackChanges"], true);
    let revisions = snap["revisions"].as_array().unwrap().clone();
    assert_eq!(revisions.len(), 2, "{revisions:?}");
    assert_eq!((revisions[0]["insertion"].clone(), revisions[0]["text"].clone(), revisions[0]["author"].clone()), (json!(false), json!("brave "), json!("Ada")));
    assert_eq!((revisions[1]["insertion"].clone(), revisions[1]["text"].clone()), (json!(true), json!("One")));
    // Runs carry the marks.
    let body = runs(&d, 1);
    let deleted = body.iter().find(|r| r["deleted"] == true).unwrap();
    assert_eq!(deleted["text"], "brave ");
    assert_eq!(deleted["revision"], revisions[0]["id"]);
    assert_eq!(runs(&d, 2)[0]["inserted"], true);
    // Editing is refused until the review is done; review commands are not.
    let first = ids(&d)[0];
    assert!(d.apply_value(json!({ "command": "insert_text", "at": { "id": first, "offset": 0 }, "text": "x" })).is_err());
    apply(&mut d, json!({ "command": "accept_revision", "id": revisions[0]["id"] }));
    assert_eq!(texts(&d)[1], "Hello world");
    apply(&mut d, json!({ "command": "reject_revision", "id": revisions[1]["id"] }));
    assert_eq!(texts(&d), ["Report", "Hello world", "", "Two"]);
    assert_eq!(snapshot(&d)["editable"], false, "Track Changes is still on");
    apply(&mut d, json!({ "command": "set_track_changes", "on": false }));
    assert_eq!(snapshot(&d)["editable"], true);
    apply(&mut d, json!({ "command": "insert_text", "at": { "id": first, "offset": 0 }, "text": "x" }));
    // Undo walks back through the review.
    d.undo();
    d.undo();
    d.undo();
    assert_eq!(texts(&d)[2], "One");
    assert_eq!(snapshot(&d)["revisions"].as_array().unwrap().len(), 1);
    d.redo();
    d.redo();
    d.redo();
    let saved = reopen(&d);
    assert_eq!(texts(&saved), ["xReport", "Hello world", "", "Two"]);
    assert_eq!(snapshot(&saved)["revisions"], json!([]));
    assert_eq!(snapshot(&saved)["editable"], true);
}

#[test]
fn accept_or_reject_all_in_one_step() {
    let mut d = with_revisions();
    apply(&mut d, json!({ "command": "resolve_all_revisions", "accept": false }));
    assert_eq!(texts(&d), ["Report", "Hello brave world", "", "Two"]);
    d.undo();
    assert_eq!(snapshot(&d)["revisions"].as_array().unwrap().len(), 2);
    apply(&mut d, json!([{ "command": "resolve_all_revisions", "accept": true }, { "command": "set_track_changes", "on": false }]));
    assert_eq!(texts(&d), ["Report", "Hello world", "One", "Two"]);
    assert_eq!(snapshot(&d)["editable"], true);
}

#[test]
fn pictures_from_the_computer_insert_without_a_caption_at_a_chosen_width() {
    let mut d = sample_document();
    let body = ids(&d)[1];
    let result = apply(&mut d, json!({ "command": "insert_image", "after_id": body, "picture": { "mime": "image/png", "data": png(200, 100),
        "alt": "Signature", "width_pt": 72 } }));
    assert_eq!((result["width_pt"].clone(), result["height_pt"].clone()), (json!(72.0), json!(36.0)));
    let snap = snapshot(&d);
    let types: Vec<&str> = snap["blocks"].as_array().unwrap().iter().map(|b| b["type"].as_str().unwrap()).collect();
    assert_eq!(types, ["paragraph", "paragraph", "image", "paragraph", "paragraph"], "no caption paragraph");
    assert_eq!(snap["blocks"][2]["width"], 96.0);
    // Natural size: 96 pixels per inch, fitted to the text width.
    let wide = apply(&mut d, json!({ "command": "insert_image", "after_id": 0, "picture": { "mime": "image/png", "data": png(3000, 300) } }));
    assert_eq!(wide["width_pt"], 451.3);
    d.undo();
    assert_eq!(snapshot(&d)["blocks"][0]["type"], "paragraph");
    d.redo();
    let again = reopen(&d);
    let images: Vec<Value> = snapshot(&again)["blocks"].as_array().unwrap().iter().filter(|b| b["type"] == "image").cloned().collect();
    assert_eq!(images.len(), 2);
    assert!(images.iter().any(|i| i["alt"] == "Signature" && i["width"] == 96.0));
    for bad in [
        json!({ "mime": "image/gif", "data": png(2, 2) }),
        json!({ "mime": "image/png", "data": "bm90IGFuIGltYWdl" }),
        json!({ "mime": "image/png", "data": png(2, 2), "credit": "Someone" }),
        json!({ "mime": "image/png", "data": png(2, 2), "width_pt": 0.5 }),
    ] {
        assert!(d.apply_value(json!({ "command": "insert_image", "after_id": body, "picture": bad })).is_err());
    }
}

#[test]
fn table_cells_take_typing_enter_backspace_styles_and_structure_edits() {
    let mut d = sample_document();
    let body = ids(&d)[1];
    let table = apply(&mut d, json!({ "command": "insert_table", "after_id": body, "rows": [["", ""], ["", ""]] }))["id"].as_u64().unwrap();
    let cell = |d: &Session, r: usize, c: usize| block(d, 2)["rows"][r][c]["paragraphs"].as_array().unwrap().clone();
    let a1 = cell(&d, 0, 0)[0]["id"].as_u64().unwrap();
    apply(&mut d, json!({ "command": "insert_text", "at": { "id": a1, "offset": 0 }, "text": "Name", "typing": true }));
    apply(&mut d, json!({ "command": "insert_text", "at": { "id": a1, "offset": 4 }, "text": "s", "typing": true }));
    assert_eq!(cell(&d, 0, 0)[0]["runs"][0]["text"], "Names");
    // Enter splits inside the cell; Backspace at the start of the new paragraph joins them again.
    let split = apply(&mut d, json!({ "command": "split_paragraph", "at": { "id": a1, "offset": 4 } }));
    let second = split["caret"]["id"].as_u64().unwrap();
    assert_eq!(cell(&d, 0, 0).len(), 2);
    assert_eq!(cell(&d, 0, 0)[1]["runs"][0]["text"], "s");
    assert_eq!(snapshot(&d)["blocks"].as_array().unwrap().len(), 5, "body blocks unchanged");
    apply(&mut d, json!({ "command": "delete", "from": { "id": a1, "offset": 4 }, "to": { "id": second, "offset": 0 } }));
    assert_eq!(cell(&d, 0, 0).len(), 1);
    assert_eq!(cell(&d, 0, 0)[0]["runs"][0]["text"], "Names");
    // Styles and lists in a cell.
    apply(&mut d, json!({ "command": "apply_text_style", "from": { "id": a1, "offset": 0 }, "to": { "id": a1, "offset": 4 }, "bold": true, "size": 14 }));
    assert_eq!(cell(&d, 0, 0)[0]["runs"][0], json!({ "text": "Name", "bold": true, "size": 14.0, "font": "Arial" }));
    apply(&mut d, json!({ "command": "set_paragraph_style", "ids": [a1], "style": "bullet_list" }));
    assert_eq!(cell(&d, 0, 0)[0]["style"], "bullet_list");
    apply(&mut d, json!({ "command": "set_alignment", "ids": [a1], "alignment": "center" }));
    assert_eq!(cell(&d, 0, 0)[0]["align"], "center");
    // Rows, columns and merging.
    apply(&mut d, json!({ "command": "edit_table_structure", "id": table, "axis": "row", "operation": "insert", "index": 2 }));
    apply(&mut d, json!({ "command": "edit_table_structure", "id": table, "axis": "column", "operation": "insert", "index": 2 }));
    assert_eq!((block(&d, 2)["rows"].as_array().unwrap().len(), block(&d, 2)["rows"][0].as_array().unwrap().len()), (3, 3));
    apply(&mut d, json!({ "command": "merge_table_cells", "id": table, "top": 1, "left": 0, "bottom": 1, "right": 2 }));
    assert_eq!(block(&d, 2)["rows"][1][0]["colSpan"], 3);
    apply(&mut d, json!({ "command": "edit_table_structure", "id": table, "axis": "column", "operation": "delete", "index": 2 }));
    apply(&mut d, json!({ "command": "edit_table_structure", "id": table, "axis": "row", "operation": "delete", "index": 2 }));
    assert_eq!((block(&d, 2)["rows"].as_array().unwrap().len(), block(&d, 2)["rows"][0].as_array().unwrap().len()), (2, 2));
    let shown = block(&d, 2);
    d.undo();
    assert_ne!(block(&d, 2), shown);
    d.redo();
    assert_eq!(block(&d, 2), shown);
    let again = reopen(&d);
    let saved = block(&again, 2);
    assert_eq!(saved["rows"][0][0]["paragraphs"][0]["runs"][0]["text"], "Name");
    assert_eq!(saved["rows"][0][0]["paragraphs"][0]["runs"][0]["bold"], true);
    assert_eq!(saved["rows"][1][0]["colSpan"], 2);
}

/// The web UI test's Word file (`web/test/fixtures/review.docx`): tracked insertions and deletions, a highlight, a
/// table and Track Changes on, reviewed to an editable document and saved.
#[test]
fn the_web_review_fixture_opens_with_its_changes_and_reviews_to_an_editable_docx() {
    let mut d = Session::open(include_bytes!("../../../../../web/test/fixtures/review.docx"), "docx").unwrap();
    let snap = snapshot(&d);
    assert_eq!((snap["editable"].clone(), snap["trackChanges"].clone()), (json!(false), json!(true)));
    let kinds: Vec<(bool, String)> = snap["revisions"].as_array().unwrap().iter()
        .map(|r| (r["insertion"].as_bool().unwrap(), r["text"].as_str().unwrap().to_owned())).collect();
    assert_eq!(kinds, [(false, "forty".to_owned()), (true, "fifty".to_owned()), (true, " and discounts".to_owned())]);
    assert_eq!(runs(&d, 2)[0]["highlight"], "#ffff00");
    assert_eq!(snap["blocks"][4]["type"], "table");
    apply(&mut d, json!([{ "command": "resolve_all_revisions", "accept": true }, { "command": "set_track_changes", "on": false }]));
    let again = reopen(&d);
    let snap = snapshot(&again);
    assert_eq!((snap["editable"].clone(), snap["revisions"].clone()), (json!(true), json!([])));
    assert_eq!(runs(&again, 1).iter().map(|r| r["text"].as_str().unwrap()).collect::<String>(), "The supplier delivers fifty units every month.");
}
