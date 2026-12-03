//! Spreadsheets: engine calls for the web editor that go beyond the shared office conversions. Logic lives in plain functions
//! (tested natively in this module); the JavaScript exports sit in the `js` submodule, which only builds for wasm32.
//! Each web app stream owns its module so parallel work does not touch `bindings.rs` or `lib.rs`.
//!
//! The web editor drives workbooks through edit42 sessions (`edit_apply` with the commands in
//! `edit42::spreadsheet`), so nothing here is needed at run time yet. The Insert ▸ Function list
//! (`web/src/apps/spreadsheet-functions/*.json`, generated from the macOS XLS42 catalogue) is checked against the
//! formula engine below, so the browser never offers a function the engine cannot calculate.

#[cfg(target_arch = "wasm32")]
mod js {
    #[allow(unused_imports)]
    use wasm_bindgen::prelude::*;
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    /// Every function of the web function list is known to the engine. A name the engine does not know shows #ERROR!
    /// (or #NAME?) whatever its arguments; a known one gives some other result for at least one argument count.
    #[test]
    fn web_function_list_matches_the_engine() {
        let catalogue: Value =
            serde_json::from_str(include_str!("../../../../web/src/apps/spreadsheet-functions/en.json")).unwrap();
        let mut names: Vec<&str> = catalogue["functions"].as_array().unwrap().iter().map(|f| f[0].as_str().unwrap()).collect();
        assert!(names.len() >= 380, "{} functions", names.len());
        names.push("NOSUCHFUNCTION42");
        let arguments = ["", "1", "1,1", "1,1,1", "1,1,1,1", "A1:A2", "1,1,1,1,1", "A1:A2,1", "A1:A2,1,1"];
        let mut session = edit42::Session::blank("spreadsheet").unwrap();
        let values: Vec<Vec<Value>> = names
            .iter()
            .map(|name| arguments.iter().map(|a| json!(format!("={name}({a})"))).collect())
            .collect();
        session.apply_value(json!({ "command": "set_cells", "range": "B1", "values": values })).unwrap();
        let snapshot: Value =
            serde_json::from_str(&session.snapshot(&json!({ "maxRows": 1000 }).to_string()).unwrap()).unwrap();
        let mut known = vec![false; names.len()];
        for cell in snapshot["sheet"]["cells"].as_array().unwrap() {
            if cell[2] != "#ERROR!" && cell[2] != "#NAME?" {
                known[cell[0].as_u64().unwrap() as usize] = true;
            }
        }
        let unknown: Vec<&str> = names.iter().zip(known).filter(|(_, k)| !k).map(|(n, _)| *n).collect();
        assert_eq!(unknown, ["NOSUCHFUNCTION42"], "the engine does not know these functions");
    }
}
