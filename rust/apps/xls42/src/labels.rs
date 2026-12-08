//! Production › Create Labels…: the selected range becomes an LBL42 document (column names from the first selected
//! row, the displayed values below it, spreadsheet row numbers for problems) and LBL42 opens it.
use crate::Xls;
use label42::design::{DataTable, LabelDocument, Mode, MAX_CELL, MAX_COLUMNS, MAX_ROWS};
use std::path::{Path, PathBuf};

/// Where hand-over documents go; LBL42 asks for a real name when such a document is saved.
fn handoff_folder() -> PathBuf {
    std::env::temp_dir().join("off42-labels")
}

/// Spreadsheet column letters: 0 → A, 26 → AA.
fn column_letters(mut c: usize) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, (b'A' + (c % 26) as u8) as char);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    out
}

/// The selection as a label list, in the values the person sees (`000742` stays `000742`).
pub(crate) fn document(app: &Xls) -> Result<LabelDocument, String> {
    let range = app.selection_range();
    let hidden_columns = &app.book.sheet_view().hidden_columns;
    let columns: Vec<usize> = (range.left..=range.right).filter(|c| !hidden_columns.contains(c)).collect();
    if columns.is_empty() {
        return Err("Select visible cells to create labels.".into());
    }
    if columns.len() > MAX_COLUMNS || range.bottom - range.top > MAX_ROWS {
        return Err(format!("Select up to {MAX_ROWS} rows and {MAX_COLUMNS} columns."));
    }
    let cells = app.book.display_cells();
    let rows: Vec<usize> = app.book.visible_rows_from_cells(&cells).into_iter().filter(|r| (range.top..=range.bottom).contains(r)).collect();
    let value = |row: usize, col: usize| cells.get(&(row, col)).cloned().unwrap_or_default();
    let Some((&first, rest)) = rows.split_first() else { return Err("Select visible cells to create labels.".into()) };
    let mut seen = std::collections::HashSet::new();
    let headers: Vec<String> = columns
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let h = value(first, c).trim().replace(['{', '}'], "").replace(['\n', '\r', '\t'], " ");
            let mut name = if h.is_empty() { format!("Column {}", i + 1) } else { h };
            while !seen.insert(name.clone()) {
                name.push('′');
            }
            name
        })
        .collect();
    let mut table: Vec<(usize, Vec<String>)> = rest.iter().map(|&r| (r + 1, columns.iter().map(|&c| value(r, c)).collect())).collect();
    while table.last().is_some_and(|(_, row)| row.iter().all(|v| v.trim().is_empty())) {
        table.pop();
    }
    if table.is_empty() {
        return Err("Select a row of column names and at least one row of values below it.".into());
    }
    if table.iter().flat_map(|(_, row)| row).chain(&headers).any(|v| v.len() > MAX_CELL) {
        return Err("A selected cell is longer than 4096 bytes.".into());
    }
    let file = app
        .source
        .as_deref()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "XLS42".into());
    let sheet = app.book.sheets().into_iter().find(|s| s.0 == app.book.active_sheet()).map(|s| s.1).unwrap_or_default();
    let source = format!(
        "{file} — {sheet}!{}{}:{}{}",
        column_letters(range.left),
        range.top + 1,
        column_letters(range.right),
        range.bottom + 1
    );
    // A common 70 × 37 mm A4 sheet (24 per sheet); LBL42 draws a first design from the columns.
    let stock = label42::Stock::catalog()?.iter().find(|s| s.id == "apli-01212").cloned();
    let mut doc = match &stock {
        Some(s) => {
            let mut d = LabelDocument::new(s.width, s.height);
            d.output.stock = s.id.clone();
            d
        }
        None => LabelDocument::new(70.0, 37.0),
    };
    doc.batch.mode = Mode::List;
    doc.data = Some(DataTable {
        headers,
        row_numbers: table.iter().map(|(n, _)| *n).collect(),
        rows: table.into_iter().map(|(_, row)| row).collect(),
        source,
    });
    doc.validate()?;
    Ok(doc)
}

fn lbl42_executable() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let names: &[&str] = if cfg!(windows) { &["LBL42.exe", "lbl42.exe"] } else { &["LBL42", "lbl42"] };
    // Portable suite archives put both executables together. Independent packages
    // extracted into the same location keep each editor in its own directory.
    let mut directories = vec![dir.clone()];
    if dir.file_name().is_some_and(|name| name.eq_ignore_ascii_case("XLS42")) {
        if let Some(parent) = dir.parent() {
            directories.push(parent.join("LBL42"));
        }
    }
    directories.iter().flat_map(|folder| names.iter().map(move |name| folder.join(name))).find(|p| p.is_file())
}

/// Write the hand-over document and open it in LBL42.
pub(crate) fn create(app: &Xls) -> Result<(), String> {
    let doc = document(app)?;
    let folder = handoff_folder();
    std::fs::create_dir_all(&folder).map_err(|e| format!("Cannot prepare the labels: {e}"))?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let path = folder.join(format!("labels-{}-{stamp}.lbl42", std::process::id()));
    {
        use std::io::Write as _;
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| format!("Cannot prepare the labels: {e}"))?;
        file.write_all(doc.to_json().as_bytes()).map_err(|e| format!("Cannot prepare the labels: {e}"))?;
    }
    let Some(exe) = lbl42_executable() else {
        return Err(format!("LBL42 is not installed next to XLS42. The labels were saved to {}; open that file in LBL42.", path.display()));
    };
    std::process::Command::new(exe).arg(&path).spawn().map_err(|e| format!("Cannot start LBL42: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use suite42_app::App;

    /// XLS42 range → .lbl42 keeps leading zeros, uses the first row as column names and numbers rows as the sheet does.
    #[test]
    fn selected_range_becomes_a_label_list() {
        let dir = std::env::temp_dir().join(format!("xls42-labels-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("Parts.csv");
        std::fs::write(&csv, "Note\nSKU,Name,Qty\n\"000742\",Screw M4,3\n\"000743\",Washer,2\n,,\n").unwrap();
        let mut app = crate::new_xls();
        app.open(&csv).unwrap();
        // XLS42 serial numbers are text with leading zeros (CSV import reads digits as numbers, as spreadsheets do).
        app.book.fill_serials(&[2, 3], 0, "", 742, 1, 6).unwrap();
        app.select_grid_range(suite42_app::GridRange { top: 1, left: 0, bottom: 4, right: 2 });
        let doc = document(&app).unwrap();
        let data = doc.data.as_ref().unwrap();
        assert_eq!(data.headers, ["SKU", "Name", "Qty"]);
        assert_eq!(data.rows, vec![vec!["000742", "Screw M4", "3"], vec!["000743", "Washer", "2"]], "displayed text, trailing empty row dropped");
        assert_eq!(data.row_numbers, vec![3, 4], "spreadsheet row numbers");
        assert!(data.source.starts_with("Parts.csv — ") && data.source.ends_with("!A2:C5"), "{}", data.source);
        assert_eq!(doc.batch.mode, Mode::List);
        // The written file is a valid LBL42 document that still keeps the zeros.
        let path = dir.join("handoff.lbl42");
        std::fs::write(&path, doc.to_json()).unwrap();
        let reopened = LabelDocument::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(reopened.data.as_ref().unwrap().rows[0][0], "000742");
        assert_eq!(label42::check(&reopened).unwrap().labels, 2);
        // A header row alone is not a list.
        app.select_grid_range(suite42_app::GridRange { top: 1, left: 0, bottom: 1, right: 2 });
        assert!(document(&app).is_err());
        assert_eq!(column_letters(0), "A");
        assert_eq!(column_letters(27), "AB");
        assert_eq!(column_letters(701), "ZZ");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_labels_is_a_production_command() {
        let app = crate::new_xls();
        let spec = app.command_specs().into_iter().find(|s| s.id == crate::CREATE_LABELS).unwrap();
        assert_eq!((spec.title, spec.group), ("Create Labels…", "Production"));
    }
}
