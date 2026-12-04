//! Workbook commands for the web spreadsheet editor: formatting, borders, merges, sizes, panes, AutoFill,
//! Replace All, filters, conditional formats and charts, each one Undo step and saved to XLSX/ODS.
use crate::Session;
use serde_json::{json, Value};

fn apply(session: &mut Session, request: Value) -> Value {
    session.apply_value(request.clone()).unwrap_or_else(|e| panic!("{request}: {e}"))
}

fn sheet(session: &Session) -> Value {
    let snap: Value = serde_json::from_str(&session.snapshot("{}").unwrap()).unwrap();
    snap["sheet"].clone()
}

fn shown(session: &Session, cell: &str) -> String {
    let (row, col) = super::cell_ref(cell).unwrap();
    sheet(session)["cells"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c[0] == row && c[1] == col)
        .map_or(String::new(), |c| c[2].as_str().unwrap().to_owned())
}

fn style(session: &Session, cell: &str) -> Value {
    let (row, col) = super::cell_ref(cell).unwrap();
    sheet(session)["styles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c[0] == row && c[1] == col)
        .map_or(Value::Null, |c| c[2].clone())
}

fn book(rows: &[&[&str]]) -> Session {
    let mut s = Session::blank("spreadsheet").unwrap();
    let values: Vec<Vec<Value>> = rows.iter().map(|r| r.iter().map(|v| json!(v)).collect()).collect();
    apply(&mut s, json!({ "command": "set_cells", "range": "A1", "values": values }));
    s
}

fn reopen(session: &Session, format: &str) -> Session {
    Session::open(&session.save(format, false).unwrap(), format).unwrap()
}

#[test]
fn cell_format_sets_font_colours_alignment_and_wrap_in_one_undo_step() {
    let mut s = book(&[&["Title", "2"], &["x", "3"]]);
    apply(&mut s, json!({ "command": "set_cell_format", "range": "A1:B1", "font": "Georgia", "font_size": 14,
        "color": "#D81E35", "background": "#FAE29A", "align": "center", "valign": "middle", "wrap": true }));
    let a1 = style(&s, "A1");
    assert_eq!((a1["font"].as_str(), a1["size"].as_u64()), (Some("Georgia"), Some(14)));
    assert_eq!((a1["color"].as_str(), a1["background"].as_str()), (Some("#D81E35"), Some("#FAE29A")));
    assert_eq!((a1["align"].as_str(), a1["valign"].as_str(), a1["wrap"].as_bool()), (Some("center"), Some("middle"), Some(true)));
    assert_eq!(style(&s, "B1")["align"], "center");
    // Removing a colour, keeping the rest.
    apply(&mut s, json!({ "command": "set_cell_format", "range": "A1", "background": "" }));
    assert!(style(&s, "A1")["background"].is_null());
    assert_eq!(style(&s, "A1")["color"], "#D81E35");
    for format in ["xlsx", "ods"] {
        let r = reopen(&s, format);
        let b1 = style(&r, "B1");
        assert_eq!((b1["font"].as_str(), b1["size"].as_u64(), b1["align"].as_str(), b1["wrap"].as_bool()),
            (Some("Georgia"), Some(14), Some("center"), Some(true)), "{format}");
        assert_eq!(b1["background"], "#FAE29A", "{format}");
    }
    assert!(s.undo());
    assert_eq!(style(&s, "A1")["background"], "#FAE29A", "Undo brings the fill back");
    assert!(s.undo());
    assert!(style(&s, "A1").is_null(), "one request, one Undo step");
    assert!(s.apply_value(json!({ "command": "set_cell_format", "range": "A1", "align": "sideways" })).is_err());
    assert!(s.apply_value(json!({ "command": "set_cell_format", "range": "A1" })).is_err());
}

#[test]
fn borders_draw_outline_inside_and_single_edges() {
    let mut s = book(&[&["1", "2", "3"], &["4", "5", "6"], &["7", "8", "9"]]);
    apply(&mut s, json!({ "command": "set_borders", "range": "A1:C3", "borders": "outline" }));
    let bits = |s: &Session, c: &str| style(s, c)["borders"].as_u64().unwrap_or(0);
    assert_eq!(bits(&s, "A1"), 1 | 8, "top and left");
    assert_eq!(bits(&s, "B2"), 0, "inner cell has no edges");
    assert_eq!(bits(&s, "C3"), 2 | 4, "right and bottom");
    apply(&mut s, json!({ "command": "set_borders", "range": "A1:C3", "borders": "inside" }));
    assert_eq!(bits(&s, "B2"), 15);
    assert_eq!(bits(&s, "A1"), 15, "inside adds the inner edges of the corner cell");
    apply(&mut s, json!({ "command": "set_borders", "range": "A1:C3", "borders": "none" }));
    assert_eq!(bits(&s, "B2"), 0);
    apply(&mut s, json!({ "command": "set_borders", "range": "A3:C3", "borders": "bottom" }));
    assert_eq!((bits(&s, "A3"), bits(&s, "B2")), (4, 0));
    apply(&mut s, json!({ "command": "set_borders", "range": "B2", "borders": "all" }));
    for format in ["xlsx", "ods"] {
        let r = reopen(&s, format);
        assert_eq!((bits(&r, "B2"), bits(&r, "C3")), (15, 4), "{format}");
    }
    assert!(s.undo());
    assert_eq!(bits(&s, "B2"), 0);
}

#[test]
fn merges_sizes_panes_and_hidden_rows_round_trip() {
    let mut s = book(&[&["Merged", ""], &["1", "2"], &["3", "4"]]);
    apply(&mut s, json!({ "command": "merge_cells", "range": "A1:B1" }));
    apply(&mut s, json!({ "command": "set_column_width", "column": "B", "count": 2, "width": 120 }));
    apply(&mut s, json!({ "command": "set_row_height", "row": 2, "height": 40 }));
    assert!(s.apply_value(json!({ "command": "set_freeze", "rows": 1, "columns": 1 })).unwrap_err().contains("merged"),
        "a frozen pane never splits a merge");
    apply(&mut s, json!({ "command": "set_freeze", "rows": 1, "columns": 2 }));
    apply(&mut s, json!({ "command": "hide_rows", "row": 3, "hidden": true }));
    apply(&mut s, json!({ "command": "hide_columns", "column": "D", "hidden": true }));
    let check = |s: &Session, what: &str| {
        let sh = sheet(s);
        assert_eq!(sh["merges"], json!([[0, 0, 0, 1]]), "{what}");
        assert!(sh["widths"].as_array().unwrap().contains(&json!([1, 120])), "{what}: {}", sh["widths"]);
        assert!(sh["widths"].as_array().unwrap().contains(&json!([2, 120])), "{what}");
        assert!(sh["heights"].as_array().unwrap().contains(&json!([1, 40])), "{what}: {}", sh["heights"]);
        assert_eq!(sh["frozen"], json!([1, 2]), "{what}");
        assert_eq!(sh["hiddenRows"], json!([2]), "{what}");
        assert_eq!(sh["hiddenCols"], json!([3]), "{what}");
    };
    check(&s, "session");
    check(&reopen(&s, "xlsx"), "xlsx");
    check(&reopen(&s, "ods"), "ods");
    apply(&mut s, json!({ "command": "hide_rows", "row": 3, "hidden": false }));
    apply(&mut s, json!({ "command": "unmerge_cells", "range": "B1" }));
    assert_eq!(sheet(&s)["merges"], json!([]));
    assert_eq!(sheet(&s)["hiddenRows"], json!([]));
    for _ in 0..2 {
        assert!(s.undo());
    }
    check(&s, "after Undo");
    assert!(s.apply_value(json!({ "command": "merge_cells", "range": "A2:B2" })).is_err(), "a merge never hides data");
}

#[test]
fn autofill_continues_series_and_repeats_formulas() {
    let mut s = book(&[
        &["1", "Item 1", "2024-01-30", "=A1*2", "x"],
        &["3", "Item 2", "", "", ""],
    ]);
    // Two numbers continue their step; one number would repeat.
    apply(&mut s, json!({ "command": "autofill", "source": "A1:A2", "destination": "A1:A5" }));
    assert_eq!((shown(&s, "A3"), shown(&s, "A5")), ("5".into(), "9".into()));
    apply(&mut s, json!({ "command": "autofill", "source": "B1:B2", "destination": "B1:B4" }));
    assert_eq!(shown(&s, "B4"), "Item 4");
    apply(&mut s, json!({ "command": "autofill", "source": "C1", "destination": "C1:C3" }));
    let c3 = sheet(&s)["inputs"].as_array().unwrap().iter().chain(sheet(&s)["cells"].as_array().unwrap()).find(|c| c[0] == 2 && c[1] == 2).map(|c| c[2].clone());
    assert!(c3.is_some_and(|v| v.as_str().unwrap().contains("2024-02-01") || v.as_str().unwrap().contains("45323")), "dates continue by day");
    apply(&mut s, json!({ "command": "autofill", "source": "D1", "destination": "D1:D3" }));
    assert_eq!(shown(&s, "D3"), "10", "=A3*2 with A3 = 5");
    apply(&mut s, json!({ "command": "autofill", "source": "E1", "destination": "E1:G1" }));
    assert_eq!(shown(&s, "G1"), "x");
    // Upwards and leftwards fills continue backwards.
    apply(&mut s, json!({ "command": "set_cells", "range": "J5", "values": [["10"], ["20"]] }));
    apply(&mut s, json!({ "command": "autofill", "source": "J5:J6", "destination": "J3:J6" }));
    assert_eq!((shown(&s, "J4"), shown(&s, "J3")), ("0".into(), "-10".into()));
    assert!(s.undo());
    assert_eq!(shown(&s, "J3"), "");
    assert!(s.apply_value(json!({ "command": "autofill", "source": "A1:A2", "destination": "B1:B3" })).is_err());
}

#[test]
fn replace_all_in_values_formulas_and_workbook() {
    let mut s = book(&[&["Apple pie", "apple", "=LEN(\"apple\")"]]);
    apply(&mut s, json!({ "command": "add_sheet", "name": "Two" }));
    apply(&mut s, json!({ "command": "set_cells", "sheet": 1, "range": "A1", "values": [["APPLE"]] }));
    let r = apply(&mut s, json!({ "command": "replace_all", "sheet": 0, "find": "apple", "replace": "Pear" }));
    assert_eq!(r["replaced"], 2, "values only, case-insensitive");
    assert_eq!((shown(&s, "A1"), shown(&s, "B1"), shown(&s, "C1")), ("Pear pie".into(), "Pear".into(), "5".into()));
    let r = apply(&mut s, json!({ "command": "replace_all", "sheet": 0, "find": "apple", "replace": "fig", "formulas": true }));
    assert_eq!(r["replaced"], 1);
    assert_eq!(shown(&s, "C1"), "3");
    let r = apply(&mut s, json!({ "command": "replace_all", "sheet": 0, "find": "APPLE", "replace": "Kiwi", "match_case": true, "whole_cell": true, "scope": "workbook" }));
    assert_eq!(r["replaced"], 1);
    assert!(s.undo());
    assert!(s.undo());
    assert_eq!(shown(&s, "C1"), "5", "each Replace All is one Undo step");
}

#[test]
fn filters_and_conditional_formats_show_and_save() {
    let mut s = book(&[&["Fruit", "Qty"], &["apple", "5"], &["pear", "12"], &["apple pie", "30"]]);
    apply(&mut s, json!({ "command": "set_filter", "range": "A1:B4", "column": "A", "contains": "apple" }));
    assert_eq!(sheet(&s)["filter"]["hidden"], json!([2]));
    apply(&mut s, json!({ "command": "add_conditional_format", "range": "B2:B4", "rule": "greater", "value": "10",
        "background": "#F4A3AD", "bold": true }));
    let rendered = sheet(&s)["rendered"].clone();
    let at = |r: usize| rendered.as_array().unwrap().iter().find(|c| c[0] == r && c[1] == 1).map(|c| c[2].clone());
    assert!(at(1).is_none(), "5 is not over 10");
    assert_eq!(at(2).unwrap()["background"], "#F4A3AD");
    assert_eq!(at(3).unwrap()["bold"], true);
    assert_eq!(sheet(&s)["conditional"][0]["rule"], "greater");
    let x = reopen(&s, "xlsx");
    assert_eq!(sheet(&x)["conditional"].as_array().unwrap().len(), 1);
    assert_eq!(sheet(&x)["filter"]["contains"], "apple");
    apply(&mut s, json!({ "command": "clear_conditional_formats", "range": "B3" }));
    apply(&mut s, json!({ "command": "clear_filter" }));
    assert_eq!(sheet(&s)["conditional"], json!([]));
    assert!(sheet(&s)["filter"].is_null());
    assert!(s.undo());
    assert_eq!(sheet(&s)["filter"]["column"], "A");
}

#[test]
fn charts_are_added_edited_drawn_and_saved() {
    let mut s = book(&[&["Month", "Sales", "Costs"], &["Jan", "10", "4"], &["Feb", "20", "6"], &["Mar", "15", "9"]]);
    let r = apply(&mut s, json!({ "command": "add_chart", "kind": "bar", "range": "A1:C4", "title": "Q1", "anchor": "E2" }));
    let id = r["id"].as_u64().unwrap();
    let chart = &sheet(&s)["charts"][0];
    assert_eq!((chart["kind"].as_str(), chart["title"].as_str()), (Some("bar"), Some("Q1")));
    assert_eq!(chart["anchor"], json!([1, 4]));
    assert_eq!(chart["range"], "A1:C4");
    assert_eq!(chart["series"][1]["name"], "Costs");
    assert_eq!(chart["series"][0]["points"][1], json!(["Feb", 20.0]));
    apply(&mut s, json!({ "command": "set_cells", "range": "B3", "values": [["25"]] }));
    assert_eq!(sheet(&s)["charts"][0]["series"][0]["points"][1], json!(["Feb", 25.0]), "charts follow their data");
    apply(&mut s, json!({ "command": "update_chart", "id": id, "kind": "pie", "title": "Sales", "anchor": "F8" }));
    let chart = &sheet(&s)["charts"][0];
    assert_eq!((chart["kind"].as_str(), chart["series"].as_array().unwrap().len()), (Some("pie"), 1));
    assert_eq!(chart["anchor"], json!([7, 5]));
    let x = reopen(&s, "xlsx");
    assert_eq!(sheet(&x)["charts"][0]["kind"], "pie");
    apply(&mut s, json!({ "command": "delete_chart", "id": id }));
    assert_eq!(sheet(&s)["charts"], json!([]));
    assert!(s.undo());
    assert_eq!(sheet(&s)["charts"][0]["title"], "Sales");
    assert!(s.apply_value(json!({ "command": "add_chart", "kind": "bar", "range": "A1:A4" })).is_err());
}

#[test]
fn opened_office_files_detach_for_structural_edits() {
    let mut s = book(&[&["x"], &["y"]]);
    // Without the embedded OFF42 project the file is an external Office file that saves by patching.
    let xlsx = {
        use std::io::{Read, Write};
        let bytes = s.save("xlsx", false).unwrap();
        let mut zip = zip_reader(&bytes);
        let mut out = Vec::new();
        {
            let mut writer = zip_writer(&mut out);
            for i in 0..zip.len() {
                let mut file = zip.by_index(i).unwrap();
                if file.name().starts_with("xls42/") {
                    continue;
                }
                let mut data = Vec::new();
                file.read_to_end(&mut data).unwrap();
                writer.start_file(file.name(), zip::write::SimpleFileOptions::default()).unwrap();
                writer.write_all(&data).unwrap();
            }
            writer.finish().unwrap();
        }
        out
    };
    s = Session::open(&xlsx, "xlsx").unwrap();
    let snap: Value = serde_json::from_str(&s.snapshot("{}").unwrap()).unwrap();
    assert_eq!(snap["external"], true);
    apply(&mut s, json!({ "command": "set_cell_format", "range": "A1", "align": "right" }));
    let refused = s.apply_value(json!({ "command": "autofill", "source": "A1:A2", "destination": "A1:A4" }));
    assert!(refused.unwrap_err().contains("cannot yet be updated safely"));
    assert_eq!(apply(&mut s, json!({ "command": "detach_original" }))["detached"], true);
    apply(&mut s, json!({ "command": "autofill", "source": "A1:A2", "destination": "A1:A4" }));
    assert_eq!(shown(&s, "A4"), "y");
    let snap: Value = serde_json::from_str(&s.snapshot("{}").unwrap()).unwrap();
    assert_eq!(snap["external"], false);
    assert_eq!(style(&reopen(&s, "xlsx"), "A1")["align"], "right");
}

fn zip_reader(bytes: &[u8]) -> zip::ZipArchive<std::io::Cursor<&[u8]>> {
    zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap()
}

fn zip_writer(out: &mut Vec<u8>) -> zip::ZipWriter<std::io::Cursor<&mut Vec<u8>>> {
    zip::ZipWriter::new(std::io::Cursor::new(out))
}
