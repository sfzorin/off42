//! Shared formula point-mode editing and reference highlighting for spreadsheet UIs.
//!
//! Covers Excel-style point mode: detecting when a click/arrow at the caret should insert or
//! replace a reference, formatting cell/range/row/column/cross-sheet references, and finding
//! active references in a formula draft so the grid can outline them in matching colours.

/// Reference highlight palette (RGB), matching the suite's formula reference colours.
pub const REFERENCE_COLORS: [[u8; 3]; 8] = [
    [0x16, 0x59, 0xD6], // blue
    [0xD3, 0x3A, 0x2C], // red
    [0x84, 0x30, 0xCE], // purple
    [0x18, 0x80, 0x38], // green
    [0xE8, 0x71, 0x0A], // orange
    [0x0B, 0x8F, 0xA6], // teal
    [0xC2, 0x18, 0x5B], // pink
    [0x79, 0x55, 0x48], // brown
];

/// A cell block, whole-row span or whole-column span pointed at on a worksheet (zero-based, inclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointTarget {
    Cells {
        top: usize,
        left: usize,
        bottom: usize,
        right: usize,
    },
    Rows {
        first: usize,
        last: usize,
    },
    Columns {
        first: usize,
        last: usize,
    },
}

impl PointTarget {
    pub fn cell(row: usize, col: usize) -> Self {
        Self::Cells {
            top: row,
            left: col,
            bottom: row,
            right: col,
        }
    }

    pub fn cells(r0: usize, c0: usize, r1: usize, c1: usize) -> Self {
        Self::Cells {
            top: r0.min(r1),
            left: c0.min(c1),
            bottom: r0.max(r1),
            right: c0.max(c1),
        }
    }

    pub fn rows(a: usize, b: usize) -> Self {
        Self::Rows {
            first: a.min(b),
            last: a.max(b),
        }
    }

    pub fn columns(a: usize, b: usize) -> Self {
        Self::Columns {
            first: a.min(b),
            last: a.max(b),
        }
    }
}

/// Zero-based column index → Excel column letters (`0` → `"A"`, `26` → `"AA"`).
pub fn column_name(mut index: usize) -> String {
    let mut chars = Vec::new();
    loop {
        chars.push(char::from(b'A' + (index % 26) as u8));
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    chars.into_iter().rev().collect()
}

/// Excel column letters (`"A"`..`"XFD"`) → zero-based column index.
pub fn parse_column(letters: &str) -> Option<usize> {
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let mut value = 0usize;
    for b in letters.bytes() {
        if !b.is_ascii_alphabetic() {
            return None;
        }
        value = value
            .checked_mul(26)?
            .checked_add(usize::from(b.to_ascii_uppercase() - b'A') + 1)?;
    }
    let col = value.checked_sub(1)?;
    (col < 16_384).then_some(col)
}

fn looks_like_cell_ref(name: &str) -> bool {
    let letters_end = name
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    if letters_end == 0 || letters_end > 3 || letters_end == name.len() {
        return false;
    }
    let digits = &name[letters_end..];
    digits.len() <= 7
        && digits.bytes().all(|b| b.is_ascii_digit())
        && parse_column(&name[..letters_end]).is_some()
        && digits.parse::<usize>().is_ok_and(|r| (1..=1_048_576).contains(&r))
}

/// Formats an optional sheet qualifier (`Sheet2!` or `'Лист 2'!`).
/// Quotes non-ASCII names, spaces, punctuation, leading digits, booleans and cell-like names (`A1`)
/// so both `xls42-core` and Swift/Excel parse the qualifier identically.
pub fn sheet_prefix(sheet: Option<&str>) -> String {
    let Some(name) = sheet.filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let plain = name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !name.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && !name.eq_ignore_ascii_case("TRUE")
        && !name.eq_ignore_ascii_case("FALSE")
        && !looks_like_cell_ref(name);
    if plain {
        format!("{name}!")
    } else {
        format!("'{}'!", name.replace('\'', "''"))
    }
}

/// Formats a pointed cell, range, whole-row span (`3:3`, `3:7`) or whole-column span (`B:B`, `B:D`).
pub fn format_reference(sheet: Option<&str>, target: PointTarget) -> String {
    let prefix = sheet_prefix(sheet);
    match target {
        PointTarget::Cells {
            top,
            left,
            bottom,
            right,
        } => {
            let (r0, r1) = (top.min(bottom), top.max(bottom));
            let (c0, c1) = (left.min(right), left.max(right));
            if r0 == r1 && c0 == c1 {
                format!("{prefix}{}{}", column_name(c0), r0 + 1)
            } else {
                format!(
                    "{prefix}{}{}:{}{}",
                    column_name(c0),
                    r0 + 1,
                    column_name(c1),
                    r1 + 1
                )
            }
        }
        PointTarget::Rows { first, last } => {
            let (r0, r1) = (first.min(last), first.max(last));
            format!("{prefix}{}:{}", r0 + 1, r1 + 1)
        }
        PointTarget::Columns { first, last } => {
            let (c0, c1) = (first.min(last), first.max(last));
            format!("{prefix}{}:{}", column_name(c0), column_name(c1))
        }
    }
}

fn clamp_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// True when `prefix` ends inside an unclosed `"..."` string literal or `'...'` quoted sheet name.
fn inside_literal(prefix: &str) -> bool {
    let bytes = prefix.as_bytes();
    let mut i = 0;
    let mut in_double = false;
    let mut in_single = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_double {
            if b == b'"' {
                if bytes.get(i + 1) == Some(&b'"') {
                    i += 2;
                    continue;
                }
                in_double = false;
            }
        } else if in_single {
            if b == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
        } else if b == b'"' {
            in_double = true;
        } else if b == b'\'' {
            in_single = true;
        }
        i += 1;
    }
    in_double || in_single
}

/// Whether clicking/tapping/arrow-pointing on the grid should insert or replace a formula reference
/// at `caret` (byte offset into `text`).
///
/// `pointed` is the byte span `(start, end)` of the reference most recently inserted by pointing
/// during the current edit session, allowing a subsequent click or drag to replace it until the user
/// types another operator.
pub fn can_insert_reference(text: &str, caret: usize, pointed: Option<(usize, usize)>) -> bool {
    if !text.starts_with('=') {
        return false;
    }
    let caret = clamp_char_boundary(text, caret);
    if caret == 0 || inside_literal(&text[..caret]) {
        return false;
    }
    if let Some((start, end)) = pointed {
        if start <= end && end == caret && end <= text.len() {
            return true;
        }
    }
    let Some(prev) = text[..caret].chars().rev().find(|c| !c.is_whitespace()) else {
        return false;
    };
    matches!(
        prev,
        '=' | '(' | ',' | ';' | '+' | '-' | '*' | '/' | '^' | '&' | '<' | '>' | ':'
    )
}

/// Inserts or replaces a pointed reference in `text`.
/// Returns `(new_text, pointed_span, new_caret_byte)`.
pub fn insert_reference(
    text: &str,
    selection: (usize, usize),
    pointed: Option<(usize, usize)>,
    sheet: Option<&str>,
    target: PointTarget,
    replace_pointed: bool,
) -> (String, (usize, usize), usize) {
    let sel_start = clamp_char_boundary(text, selection.0.min(selection.1));
    let sel_end = clamp_char_boundary(text, selection.0.max(selection.1));
    let (start, end) = match pointed {
        Some((ps, pe))
            if ps <= pe
                && pe <= text.len()
                && text.is_char_boundary(ps)
                && text.is_char_boundary(pe)
                && (replace_pointed || (sel_start == pe && sel_end == pe)) =>
        {
            (ps, pe)
        }
        _ => (sel_start, sel_end),
    };
    let formatted = format_reference(sheet, target);
    let mut out = String::with_capacity(text.len() - (end - start) + formatted.len());
    out.push_str(&text[..start]);
    out.push_str(&formatted);
    out.push_str(&text[end..]);
    let new_end = start + formatted.len();
    (out, (start, new_end), new_end)
}

/// A parsed reference inside a formula draft, with its byte span and assigned highlight colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormulaReference {
    /// Byte span of the full reference (including `Sheet!` if present) in the formula string.
    pub span: (usize, usize),
    /// Byte span of the cell/axis part (after `!`).
    pub cell_span: (usize, usize),
    pub sheet: Option<String>,
    pub target: PointTarget,
    pub color: [u8; 3],
}

fn parse_endpoint(token: &str) -> Option<(Option<usize>, Option<usize>)> {
    let s = token.strip_prefix('$').unwrap_or(token);
    if s.is_empty() {
        return None;
    }
    let letters_len = s.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
    if letters_len == 0 {
        // Whole-row endpoint: `3` or `$3`
        if !s.bytes().all(|b| b.is_ascii_digit()) || s.len() > 7 {
            return None;
        }
        let row = s.parse::<usize>().ok()?;
        if !(1..=1_048_576).contains(&row) {
            return None;
        }
        return Some((Some(row - 1), None));
    }
    let col = parse_column(&s[..letters_len])?;
    let rest = &s[letters_len..];
    if rest.is_empty() {
        // Whole-column endpoint: `B` or `$B`
        return Some((None, Some(col)));
    }
    let digits = rest.strip_prefix('$').unwrap_or(rest);
    if digits.is_empty() || digits.len() > 7 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let row = digits.parse::<usize>().ok()?;
    if !(1..=1_048_576).contains(&row) {
        return None;
    }
    Some((Some(row - 1), Some(col)))
}

fn parse_target_token(token: &str) -> Option<PointTarget> {
    if let Some((a, b)) = token.split_once(':') {
        let (r0, c0) = parse_endpoint(a)?;
        let (r1, c1) = parse_endpoint(b)?;
        match ((r0, c0), (r1, c1)) {
            ((Some(r0), Some(c0)), (Some(r1), Some(c1))) => {
                Some(PointTarget::cells(r0, c0, r1, c1))
            }
            ((Some(r0), None), (Some(r1), None)) => Some(PointTarget::rows(r0, r1)),
            ((None, Some(c0)), (None, Some(c1))) => Some(PointTarget::columns(c0, c1)),
            _ => None,
        }
    } else {
        let (r, c) = parse_endpoint(token)?;
        Some(PointTarget::cell(r?, c?))
    }
}

fn is_ident_continue(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.')
}

/// Finds all cell, range, whole-row and whole-column references outside string literals in `text`.
/// Repeated occurrences of the same reference share the same colour.
pub fn find_references(text: &str) -> Vec<FormulaReference> {
    if !text.starts_with('=') {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut color_map: Vec<(String, [u8; 3])> = Vec::new();
    let mut i = 1usize;
    let mut in_string = false;

    while i < bytes.len() {
        if in_string {
            if bytes[i] == b'"' {
                if bytes.get(i + 1) == Some(&b'"') {
                    i += 2;
                    continue;
                }
                in_string = false;
            }
            i += 1;
            continue;
        }
        if bytes[i] == b'"' {
            in_string = true;
            i += 1;
            continue;
        }

        // Check boundary before a candidate token.
        let prev_char = text[..i].chars().next_back();
        if prev_char.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '$' | '!')) {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }

        let token_start = i;
        let mut sheet: Option<String> = None;
        let mut cell_start = i;

        // Optional quoted sheet prefix: `'Sheet Name'!`
        if bytes[i] == b'\'' {
            let mut j = i + 1;
            let mut name = String::new();
            let mut closed = false;
            while j < bytes.len() {
                if bytes[j] == b'\'' {
                    if bytes.get(j + 1) == Some(&b'\'') {
                        name.push('\'');
                        j += 2;
                        continue;
                    }
                    j += 1;
                    closed = true;
                    break;
                }
                let ch = text[j..].chars().next().unwrap();
                name.push(ch);
                j += ch.len_utf8();
            }
            if closed && bytes.get(j) == Some(&b'!') && !name.is_empty() {
                sheet = Some(name);
                cell_start = j + 1;
            } else {
                i = j.max(i + 1);
                continue;
            }
        } else {
            // Optional unquoted sheet prefix: `Sheet2!`
            let mut j = i;
            while j < bytes.len() {
                let ch = text[j..].chars().next().unwrap();
                if ch.is_alphanumeric() || matches!(ch, '_' | '.') {
                    j += ch.len_utf8();
                } else {
                    break;
                }
            }
            if j > i && bytes.get(j) == Some(&b'!') {
                sheet = Some(text[i..j].to_string());
                cell_start = j + 1;
            }
        }

        // Read candidate reference body: `[ $ ] [A-Za-z0-9]+ [ $ [0-9]+ ] [ : [ $ ] [A-Za-z0-9$]+ ]`
        let mut end = cell_start;
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'$' | b':'))
        {
            end += 1;
        }
        if end > cell_start {
            let next_char = text[end..].chars().next();
            let boundary_ok = !next_char.is_some_and(|c| is_ident_continue(c) || c == '(');
            if boundary_ok {
                if let Some(target) = parse_target_token(&text[cell_start..end]) {
                    let key = format!(
                        "{}!{}",
                        sheet.as_deref().unwrap_or("").to_lowercase(),
                        format_reference(None, target)
                    );
                    let color = if let Some((_, c)) = color_map.iter().find(|(k, _)| k == &key) {
                        *c
                    } else {
                        let c = REFERENCE_COLORS[color_map.len() % REFERENCE_COLORS.len()];
                        color_map.push((key, c));
                        c
                    };
                    out.push(FormulaReference {
                        span: (token_start, end),
                        cell_span: (cell_start, end),
                        sheet,
                        target,
                        color,
                    });
                    i = end;
                    continue;
                }
            }
        }

        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_mode_detects_operators_whitespace_and_literals() {
        assert!(can_insert_reference("=", 1, None));
        assert!(can_insert_reference("= ", 2, None));
        assert!(can_insert_reference("=SUM(", 5, None));
        assert!(can_insert_reference("=SUM(A1, ", 9, None));
        assert!(can_insert_reference("=SUM(A1; ", 9, None));
        assert!(can_insert_reference("=A1 + ", 6, None));
        assert!(!can_insert_reference("A1", 2, None));
        assert!(!can_insert_reference("=A1", 3, None));
        assert!(can_insert_reference("=A1", 3, Some((1, 3))));
        assert!(!can_insert_reference("=\"=", 3, None));
        assert!(can_insert_reference("=\"=\"+", 5, None));
    }

    #[test]
    fn formats_cells_rows_columns_and_sheets() {
        assert_eq!(format_reference(None, PointTarget::cell(2, 1)), "B3");
        assert_eq!(
            format_reference(None, PointTarget::cells(4, 3, 1, 1)),
            "B2:D5"
        );
        assert_eq!(format_reference(None, PointTarget::rows(2, 2)), "3:3");
        assert_eq!(format_reference(None, PointTarget::rows(6, 2)), "3:7");
        assert_eq!(format_reference(None, PointTarget::columns(1, 1)), "B:B");
        assert_eq!(format_reference(None, PointTarget::columns(3, 1)), "B:D");
        assert_eq!(
            format_reference(Some("Sheet2"), PointTarget::cell(0, 0)),
            "Sheet2!A1"
        );
        assert_eq!(
            format_reference(Some("Лист 2"), PointTarget::rows(0, 3)),
            "'Лист 2'!1:4"
        );
        assert_eq!(
            format_reference(Some("A1"), PointTarget::cell(0, 0)),
            "'A1'!A1"
        );
    }

    #[test]
    fn replaces_pointed_span_until_operator_is_typed() {
        let (t1, p1, c1) =
            insert_reference("=SUM(", (5, 5), None, None, PointTarget::cell(1, 1), false);
        assert_eq!(t1, "=SUM(B2");
        assert_eq!(p1, (5, 7));
        assert_eq!(c1, 7);

        // Dragging or clicking another cell while still on the pointed span replaces B2.
        let (t2, p2, c2) = insert_reference(
            &t1,
            (c1, c1),
            Some(p1),
            None,
            PointTarget::cells(1, 1, 4, 1),
            true,
        );
        assert_eq!(t2, "=SUM(B2:B5");
        assert_eq!(p2, (5, 10));
        assert_eq!(c2, 10);

        // After typing `+`, clicking inserts a second reference without overwriting the first.
        let t3 = format!("{t2})+");
        let (t4, _, _) = insert_reference(
            &t3,
            (t3.len(), t3.len()),
            None,
            Some("Лист2"),
            PointTarget::rows(2, 2),
            false,
        );
        assert_eq!(t4, "=SUM(B2:B5)+'Лист2'!3:3");
    }

    #[test]
    fn finds_cell_row_column_and_sheet_references_with_stable_colors() {
        let refs = find_references("=SUM(B2:B5, 3:4, C:D) + 'Лист 2'!A1 + B2:B5 + \"A1\"");
        assert_eq!(refs.len(), 5);
        assert_eq!(refs[0].target, PointTarget::cells(1, 1, 4, 1));
        assert_eq!(refs[1].target, PointTarget::rows(2, 3));
        assert_eq!(refs[2].target, PointTarget::columns(2, 3));
        assert_eq!(refs[3].sheet.as_deref(), Some("Лист 2"));
        assert_eq!(refs[3].target, PointTarget::cell(0, 0));
        // Repeated B2:B5 reuses the first colour.
        assert_eq!(refs[0].color, refs[4].color);
    }
}
