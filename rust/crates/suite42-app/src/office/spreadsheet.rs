use super::json_string;
use super::Result;
use serde_json::{json, Value};

pub use edit42::open_workbook as spreadsheet_open;

/// Cells beyond `max_rows` × `max_cols` are left out and the sheet is marked `truncated`.
pub fn spreadsheet_json(
    bytes: &[u8],
    kind: &str,
    max_rows: usize,
    max_cols: usize,
) -> Result<String> {
    let mut book = spreadsheet_open(bytes, kind)?;
    let mut sheets = Vec::new();
    for (id, name) in book.sheets() {
        book.select_sheet(id).map_err(|e| e.to_string())?;
        let mut truncated = false;
        let cells: Vec<Value> = book
            .display_cells()
            .into_iter()
            .filter(|((row, col), _)| {
                let inside = *row < max_rows && *col < max_cols;
                truncated |= !inside;
                inside
            })
            .map(|((row, col), text)| json!([row, col, text]))
            .collect();
        sheets.push(json!({
            "name": name,
            "rows": book.rows(),
            "cols": book.cols(),
            "truncated": truncated,
            "cells": cells,
        }));
    }
    Ok(json_string(
        &json!({ "readOnly": book.is_read_only(), "sheets": sheets }),
    ))
}

/// Saves a workbook as XLSX, ODS or CSV through the xls42 writers (which refuse conversions that would lose
/// content they cannot carry, e.g. CSV from a formatted workbook).
pub fn spreadsheet_convert(bytes: &[u8], from: &str, to: &str) -> Result<Vec<u8>> {
    let book = spreadsheet_open(bytes, from)?;
    edit42::encode_workbook(&book, to)
}

/// The displayed values of one sheet (0-based index) as CSV, for any workbook xls42 can open.
pub fn spreadsheet_values_csv(bytes: &[u8], from: &str, sheet: usize) -> Result<Vec<u8>> {
    let mut book = spreadsheet_open(bytes, from)?;
    let (id, _) = *book.sheets().get(sheet).ok_or("No such sheet")?;
    book.select_sheet(id).map_err(|e| e.to_string())?;
    let cells = book.display_cells();
    let rows = cells.keys().map(|(r, _)| r + 1).max().unwrap_or(0);
    let cols = cells.keys().map(|(_, c)| c + 1).max().unwrap_or(0);
    let mut out = String::new();
    for row in 0..rows {
        for col in 0..cols {
            if col > 0 {
                out.push(',');
            }
            let text = cells.get(&(row, col)).map(String::as_str).unwrap_or("");
            if text.contains([',', '"', '\n', '\r']) {
                out.push('"');
                out.push_str(&text.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(text);
            }
        }
        out.push_str("\r\n");
    }
    Ok(out.into_bytes())
}
