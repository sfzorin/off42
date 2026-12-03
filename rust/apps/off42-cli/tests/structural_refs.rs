mod common;

use serde_json::{json, Value};
use std::{fs, path::Path};

fn edit(dir: &Path, from: &str, to: &str, commands: Value) -> Value {
    serde_json::from_str(&common::success(dir, &["edit", from, to], Some(&commands))).unwrap()
}

#[test]
fn structural_edits_shift_references_to_unallocated_cells_across_reopens() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    common::success(dir, &["new", "blank.xlsx"], None);
    edit(
        dir,
        "blank.xlsx",
        "input.xlsx",
        json!([
            {"command":"rename_sheet","sheet":0,"name":"Лист"},
            {"command":"add_sheet","name":"Summary"},
            {"command":"set_cells","sheet":0,"range":"A1","values":[["=SUM($L$100:N110)","=$M$105"]]},
            {"command":"set_cells","sheet":1,"range":"A1","values":[[
                "=SUM(Лист!L100:N110)", "=L100", "='лИсТ'!M105",
                "=[external.xlsx]Лист!M105", "='[external.xlsx]Лист'!M105"
            ]]}
        ]),
    );
    let shifts = edit(
        dir,
        "input.xlsx",
        "inserted.xlsx",
        json!([
            {"command":"insert_rows","sheet":0,"row":100,"count":2},
            {"command":"insert_columns","sheet":0,"column":"L","count":2}
        ]),
    );
    assert_eq!(shifts, json!([{"changed":true},{"changed":true}]));
    let verify = json!([
        {"command":"read_cells","sheet":0,"range":"A1:B1"},
        {"command":"read_cells","sheet":1,"range":"A1:E1"}
    ]);
    let read = edit(dir, "inserted.xlsx", "read.xlsx", verify.clone());
    assert_eq!(
        read[0]["formulas"],
        json!({"A1":"=SUM($N$102:P112)","B1":"=$O$107"})
    );
    assert_eq!(
        read[1]["formulas"],
        json!({
            "A1":"=SUM(Лист!N102:P112)", "B1":"=L100", "C1":"='лИсТ'!O107",
            "D1":"=[external.xlsx]Лист!M105", "E1":"='[external.xlsx]Лист'!M105"
        })
    );

    let shifts = edit(
        dir,
        "inserted.xlsx",
        "deleted.xlsx",
        json!([
            {"command":"delete_rows","sheet":0,"row":101,"count":3},
            {"command":"delete_columns","sheet":0,"column":"O","count":2}
        ]),
    );
    assert_eq!(shifts, json!([{"changed":true},{"changed":true}]));
    let read = edit(dir, "deleted.xlsx", "verified.xlsx", verify);
    assert_eq!(
        read[0]["formulas"],
        json!({"A1":"=SUM($N$101:N109)","B1":"=#REF!"})
    );
    assert_eq!(
        read[1]["formulas"],
        json!({
            "A1":"=SUM(Лист!N101:N109)", "B1":"=L100", "C1":"='лИсТ'!#REF!",
            "D1":"=[external.xlsx]Лист!M105", "E1":"='[external.xlsx]Лист'!M105"
        })
    );

    let shifts = edit(
        dir,
        "deleted.xlsx",
        "unchanged.xlsx",
        json!([
            {"command":"insert_rows","sheet":0,"row":500,"count":2},
            {"command":"delete_columns","sheet":0,"column":"Z","count":2}
        ]),
    );
    assert_eq!(shifts, json!([{"changed":false},{"changed":false}]));
    assert_eq!(
        fs::read(dir.join("unchanged.xlsx")).unwrap(),
        fs::read(dir.join("deleted.xlsx")).unwrap()
    );
}

#[test]
fn deletion_across_the_used_boundary_shifts_references_by_the_entire_count() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    common::success(dir, &["new", "blank.xlsx"], None);
    edit(
        dir,
        "blank.xlsx",
        "input.xlsx",
        json!([
            {"command":"set_cells","range":"A1","values":[["=$Z$100"]]},
            {"command":"set_cells","range":"D4","values":[["last used cell"]]}
        ]),
    );
    edit(
        dir,
        "input.xlsx",
        "deleted.xlsx",
        json!([
            {"command":"delete_rows","row":4,"count":10},
            {"command":"delete_columns","column":"D","count":10}
        ]),
    );
    let read = edit(
        dir,
        "deleted.xlsx",
        "read.xlsx",
        json!({"command":"read_cells","range":"A1"}),
    );
    assert_eq!(read["formulas"]["A1"], "=$P$90");
}
