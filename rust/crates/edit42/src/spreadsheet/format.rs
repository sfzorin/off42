//! The complete format of one cell for inspectors (mobile and web): read it from a cell and write it to a range as
//! one Undo step. Number formats are Excel codes; `decimals`, `thousands` and `negative_red` are read from the code
//! and, when written, rewrite the code's number placeholders (dates, times and text formats are kept as they are).

use super::{failed, layout, range_ref, within, Result, SpreadsheetSession};
use serde::{Deserialize, Serialize};
use serde_json::json;
use xls42_core::CellStyle;

/// Everything the cell inspector shows. Colours are "#RRGGBB" or "" (automatic text colour, no fill).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CellFormat {
    /// Excel number format code; "" is General.
    pub number_format: String,
    /// Decimal places of the number format (0–15).
    pub decimals: u8,
    /// Thousands separator in the number format.
    pub thousands: bool,
    /// Negative numbers in red (a second `[Red]` section).
    pub negative_red: bool,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Font family; "" is the workbook default.
    pub font: String,
    /// Font size in points; 0 is the default.
    pub font_size: u16,
    pub color: String,
    pub fill: String,
    pub border_top: bool,
    pub border_right: bool,
    pub border_bottom: bool,
    pub border_left: bool,
    /// "general", "left", "center" or "right".
    pub align: String,
    /// "bottom", "middle" or "top".
    pub valign: String,
    pub wrap: bool,
}

const TOP: u8 = 1;
const RIGHT: u8 = 2;
const BOTTOM: u8 = 4;
const LEFT: u8 = 8;

fn hex(rgb: Option<u32>) -> String {
    rgb.map_or(String::new(), |rgb| format!("#{rgb:06X}"))
}

impl CellFormat {
    pub fn from_style(style: &CellStyle) -> Self {
        let (decimals, thousands, negative_red) = number_format_parts(&style.number_format);
        Self {
            number_format: style.number_format.clone(),
            decimals,
            thousands,
            negative_red,
            bold: style.bold,
            italic: style.italic,
            underline: style.underline,
            font: style.font.clone(),
            font_size: style.font_size,
            color: hex(style.foreground),
            fill: hex(style.background),
            border_top: style.borders & TOP != 0,
            border_right: style.borders & RIGHT != 0,
            border_bottom: style.borders & BOTTOM != 0,
            border_left: style.borders & LEFT != 0,
            align: ["general", "left", "center", "right"].get(usize::from(style.align)).unwrap_or(&"general").to_string(),
            valign: ["bottom", "top", "middle"].get(usize::from(style.valign)).unwrap_or(&"bottom").to_string(),
            wrap: style.wrap,
        }
    }

    /// The number format code written for this format: `number_format` with its placeholders rewritten for
    /// `decimals`, `thousands` and `negative_red`.
    pub fn number_format_code(&self) -> String {
        compose_number_format(&self.number_format, self.decimals, self.thousands, self.negative_red)
    }

    fn borders(&self) -> u8 {
        (if self.border_top { TOP } else { 0 })
            | (if self.border_right { RIGHT } else { 0 })
            | (if self.border_bottom { BOTTOM } else { 0 })
            | (if self.border_left { LEFT } else { 0 })
    }
}

/// Splits a format code into its `;` sections, ignoring separators inside quotes, brackets and escapes.
fn sections(code: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut quoted, mut bracket, mut escaped) = (0, false, false, false);
    for (i, c) in code.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if !quoted => escaped = true,
            '"' if !bracket => quoted = !quoted,
            '[' if !quoted => bracket = true,
            ']' if !quoted => bracket = false,
            ';' if !quoted && !bracket => {
                out.push(&code[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&code[start..]);
    out
}

/// Byte offsets of the characters that are format placeholders (outside quotes, brackets and escapes).
fn literal_free(section: &str) -> Vec<(usize, char)> {
    let mut out = Vec::new();
    let (mut quoted, mut bracket, mut escaped) = (false, false, false);
    for (i, c) in section.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if !quoted => escaped = true,
            '"' if !bracket => quoted = !quoted,
            '[' if !quoted => bracket = true,
            ']' if !quoted && bracket => bracket = false,
            _ if quoted || bracket => {}
            _ => out.push((i, c)),
        }
    }
    out
}

/// Dates, times, text (`@`) and scientific codes have no decimals/thousands controls here.
fn is_number_code(code: &str) -> bool {
    !literal_free(code).iter().any(|(_, c)| matches!(c.to_ascii_lowercase(), 'y' | 'm' | 'd' | 'h' | 's' | '@' | 'e'))
}

/// The first run of number placeholders in a section: (start, end) byte offsets.
fn number_run(section: &str) -> Option<(usize, usize)> {
    let chars = literal_free(section);
    let first = chars.iter().position(|(_, c)| matches!(c, '0' | '#'))?;
    let mut end = chars[first].0 + 1;
    for (i, c) in &chars[first + 1..] {
        if *i != end || !matches!(c, '0' | '#' | ',' | '.') {
            break;
        }
        end = i + 1;
    }
    Some((chars[first].0, end))
}

/// Decimal places, thousands separator and red negatives of a number format code.
pub fn number_format_parts(code: &str) -> (u8, bool, bool) {
    let code = code.trim();
    if code.is_empty() || code.eq_ignore_ascii_case("general") || !is_number_code(code) {
        return (0, false, false);
    }
    let all = sections(code);
    let red = all.get(1).is_some_and(|s| s.to_ascii_lowercase().contains("[red]"));
    let Some((start, end)) = number_run(all[0]) else { return (0, false, red) };
    let number = &all[0][start..end];
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    (fraction.len().min(15) as u8, whole.contains(','), red)
}

fn rewrite_number(section: &str, decimals: u8, thousands: bool) -> String {
    let Some((start, end)) = number_run(section) else { return section.into() };
    let number = &section[start..end];
    let whole = number.split_once('.').map_or(number, |(w, _)| w);
    let whole = if whole.contains(',') == thousands {
        whole.to_owned()
    } else if thousands {
        "#,##0".to_owned()
    } else {
        "0".to_owned()
    };
    let fraction = if decimals == 0 { String::new() } else { format!(".{}", "0".repeat(usize::from(decimals.min(15)))) };
    format!("{}{whole}{fraction}{}", &section[..start], &section[end..])
}

/// `code` with its number placeholders rewritten for the given decimals, thousands separator and red negatives.
/// General becomes "0…" when any of them is set; date, time and text codes are returned unchanged.
pub fn compose_number_format(code: &str, decimals: u8, thousands: bool, negative_red: bool) -> String {
    let code = code.trim();
    let general = code.is_empty() || code.eq_ignore_ascii_case("general");
    if general && decimals == 0 && !thousands && !negative_red {
        return String::new();
    }
    if !general && !is_number_code(code) {
        return code.into();
    }
    if !general && number_format_parts(code) == (decimals.min(15), thousands, negative_red) {
        return code.into();
    }
    let base = if general { "0" } else { code };
    let mut parts: Vec<String> = sections(base).into_iter().map(|s| rewrite_number(s, decimals, thousands)).collect();
    let positive = parts[0].clone();
    if negative_red {
        match parts.get_mut(1) {
            Some(negative) if !negative.to_ascii_lowercase().contains("[red]") => negative.insert_str(0, "[Red]"),
            Some(_) => {}
            None => parts.push(format!("[Red]-{positive}")),
        }
    } else if let Some(negative) = parts.get_mut(1) {
        if let Some(at) = negative.to_ascii_lowercase().find("[red]") {
            negative.replace_range(at..at + 5, "");
        }
        if parts.len() == 2 && parts[1] == format!("-{positive}") {
            parts.truncate(1);
        }
    }
    parts.join(";")
}

impl SpreadsheetSession {
    /// The format of one cell (`address` in A1 notation) of a sheet (0-based; `None` for the active sheet).
    pub fn cell_format(&self, sheet: Option<usize>, address: &str) -> Result<CellFormat> {
        let (row, col) = super::cell_ref(address)?;
        let id = self.sheet_id(sheet)?;
        self.book
            .with_sheet(id, |w| w.style(row, col).map(CellFormat::from_style).unwrap_or_else(|| CellFormat::from_style(&CellStyle::default())))
            .map_err(failed)
    }

    /// Gives every cell of `range` exactly this format (number format, font, colours, borders, alignment,
    /// wrapping) as one Undo step. Returns whether anything changed.
    pub fn set_cell_format(&mut self, sheet: Option<usize>, range: &str, format: &CellFormat) -> Result<bool> {
        if self.book.is_signed() {
            return Err("The signed workbook is read-only to preserve its digital signature.".into());
        }
        if self.book.is_read_only() {
            return Err("XLS workbooks are read-only: save the values as CSV or open an XLSX or ODS copy.".into());
        }
        let r = range_ref(range)?;
        if super::cells(r) > 100_000 {
            return Err("At most 100,000 cells at a time".into());
        }
        let id = self.sheet_id(sheet)?;
        let some = |s: &str, default: &str| Some(if s.trim().is_empty() { default.to_owned() } else { s.trim().to_owned() });
        let patch = layout::FormatPatch::new(
            &Some(format.font.clone()),
            Some(format.font_size),
            &Some(format.color.clone()),
            &Some(format.fill.clone()),
            &some(&format.align, "general"),
            &some(&format.valign, "bottom"),
            Some(format.wrap),
        )?;
        let code = format.number_format_code();
        let code = if code.trim().eq_ignore_ascii_case("general") { String::new() } else { code };
        let borders = format.borders();
        let active = self.book.active_sheet();
        let mut error = None;
        let outcome = self.book.batch(|w| {
            if w.active_sheet() != id {
                w.select_sheet(id)?;
            }
            let changed = within(w, r, |w| {
                w.update_style(r, |s| CellStyle {
                    bold: format.bold,
                    italic: format.italic,
                    underline: format.underline,
                    number_format: code.clone(),
                    borders: (s.borders & !15) | borders,
                    ..patch.apply(s)
                })
                .map(|changed| json!(changed))
                .map_err(failed)
            });
            if w.active_sheet() != active {
                w.select_sheet(active)?;
            }
            changed.map_err(|e| {
                error = Some(e);
                xls42_core::Error::Invalid("")
            })
        });
        if let Some(e) = error {
            return Err(e);
        }
        outcome.map(|v| v.as_bool().unwrap_or(false)).map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_format_codes_round_trip() {
        assert_eq!(compose_number_format("", 0, false, false), "");
        assert_eq!(compose_number_format("General", 2, true, false), "#,##0.00");
        assert_eq!(compose_number_format("", 0, false, true), "0;[Red]-0");
        assert_eq!(compose_number_format("0.00%", 1, false, false), "0.0%");
        assert_eq!(compose_number_format("\"€\"#,##0.00", 0, true, false), "\"€\"#,##0");
        assert_eq!(compose_number_format("[$€-407]#,##0.00", 3, false, false), "[$€-407]0.000");
        assert_eq!(compose_number_format("#,##0.00;[Red]-#,##0.00", 2, true, false), "#,##0.00");
        assert_eq!(compose_number_format("0.00;(0.00)", 1, false, true), "0.0;[Red](0.0)");
        assert_eq!(compose_number_format("yyyy-mm-dd", 2, true, true), "yyyy-mm-dd");
        assert_eq!(number_format_parts("[$€-407]#,##0.00"), (2, true, false));
        assert_eq!(number_format_parts("0;[Red]-0"), (0, false, true));
        assert_eq!(number_format_parts("yyyy-mm-dd"), (0, false, false));
        for code in ["#,##0.00", "0.0%", "0;[Red]-0", "\"€\"#,##0", "#,##0.000;[Red]-#,##0.000"] {
            let (d, t, r) = number_format_parts(code);
            assert_eq!(compose_number_format(code, d, t, r), code);
        }
    }

    fn sample() -> CellFormat {
        CellFormat {
            number_format: "0.00".into(),
            decimals: 1,
            thousands: true,
            negative_red: true,
            bold: true,
            italic: true,
            underline: false,
            font: "Arial".into(),
            font_size: 14,
            color: "#C00000".into(),
            fill: "#FFFF00".into(),
            border_top: true,
            border_right: false,
            border_bottom: true,
            border_left: true,
            align: "center".into(),
            valign: "middle".into(),
            wrap: true,
        }
    }

    #[test]
    fn cell_format_writes_a_range_in_one_undo_step_and_survives_saving() {
        let mut session = crate::Session::open(&crate::Session::blank("spreadsheet").unwrap().save("xlsx", false).unwrap(), "xlsx").unwrap();
        session.apply(r#"{"command":"set_cells","range":"B2","values":[[-1234.5]]}"#).unwrap();
        let crate::Session::Spreadsheet(sheet) = &mut session else { unreachable!() };
        assert_eq!(sheet.cell_format(None, "B2").unwrap(), CellFormat::from_style(&CellStyle::default()));
        assert!(sheet.set_cell_format(Some(0), "B2:C3", &sample()).unwrap());
        let expected = CellFormat { number_format: "#,##0.0;[Red]-#,##0.0".into(), ..sample() };
        assert_eq!(sheet.cell_format(Some(0), "C3").unwrap(), expected);
        assert_eq!(sheet.cell_format(None, "B2").unwrap(), expected);
        assert!(!sheet.set_cell_format(Some(0), "B2:C3", &sample()).unwrap(), "same format changes nothing");
        // The grid formats single-section codes; a red-negatives section is kept for Excel and LibreOffice.
        let crate::Session::Spreadsheet(sheet2) = &mut session else { unreachable!() };
        sheet2.set_cell_format(None, "D5", &CellFormat { negative_red: false, ..sample() }).unwrap();
        session.apply(r#"{"command":"set_cells","range":"D5","values":[[-1234.5]]}"#).unwrap();
        let snapshot: serde_json::Value = serde_json::from_str(&session.snapshot("{}").unwrap()).unwrap();
        let shown = snapshot["sheet"]["cells"].as_array().unwrap().iter().find(|c| c[0] == 4 && c[1] == 3).unwrap()[2].clone();
        assert_eq!(shown, "-1,234.5");
        session.undo();
        session.undo();

        let reopened = crate::Session::open(&session.save("xlsx", false).unwrap(), "xlsx").unwrap();
        let crate::Session::Spreadsheet(reopened) = reopened else { unreachable!() };
        assert_eq!(reopened.cell_format(Some(0), "B2").unwrap(), expected);
        assert!(!reopened.cell_format(Some(0), "D4").unwrap().bold);
        // ODS writes single-section number formats (no red negatives section).
        let mut ods = crate::Session::open(&crate::Session::blank("spreadsheet").unwrap().save("ods", false).unwrap(), "ods").unwrap();
        let crate::Session::Spreadsheet(sheet3) = &mut ods else { unreachable!() };
        let plain = CellFormat { negative_red: false, ..sample() };
        sheet3.set_cell_format(None, "A1", &plain).unwrap();
        let reopened = crate::Session::open(&ods.save("ods", false).unwrap(), "ods").unwrap();
        let crate::Session::Spreadsheet(reopened) = reopened else { unreachable!() };
        assert_eq!(reopened.cell_format(None, "A1").unwrap(), CellFormat { number_format: "#,##0.0".into(), ..plain });

        assert!(session.undo());
        let crate::Session::Spreadsheet(sheet) = &session else { unreachable!() };
        assert_eq!(sheet.cell_format(None, "C3").unwrap(), CellFormat::from_style(&CellStyle::default()));
        assert!(sheet.cell_format(None, "Z1").is_ok());
        assert!(sheet.cell_format(Some(3), "A1").is_err());
    }
}
