//! Editing commands of the text editor (the Mac's `CodeTextView`): Return with indentation, Tab/Shift-Tab on lines,
//! Toggle Comment, and the file's indentation step.
//!
//! Each command takes the whole text and the selection and returns one replacement for the host to apply as one
//! Undo step. Positions are UTF-16 code units; a position inside a surrogate pair moves to the pair's start.
//! Lines end at `\n`; with CRLF line breaks throughout the text (Markdown/HTML keep their own line breaks) the
//! commands work on CRLF lines.
use super::language::Language;
use crate::markup::{Index, Range};
use serde::Serialize;

/// Replace UTF-16 range `from..to` of the old text with `text`, then select `selection` (new text coordinates).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Edit {
    pub from: usize,
    pub to: usize,
    pub text: String,
    pub selection: Range,
}

fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Spaces and tabs (Foundation's `.whitespaces`: tab and space separators, not line breaks).
fn is_blank(c: char) -> bool {
    c == '\t' || (c.is_whitespace() && !matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}

fn leading(s: &str) -> &str {
    &s[..s.len() - s.trim_start_matches([' ', '\t']).len()]
}

/// The line break Return types: `\r\n` when the text uses CRLF and no lone LF, else `\n`.
pub fn line_break(text: &str) -> &'static str {
    if text.contains("\r\n") && !text.replace("\r\n", "").contains('\n') {
        "\r\n"
    } else {
        "\n"
    }
}

/// Byte range of a UTF-16 selection, ordered and clamped to the text.
fn bytes(text: &str, index: &Index, sel: Range) -> (usize, usize) {
    let (a, b) = (index.byte(sel[0].min(sel[1])), index.byte(sel[0].max(sel[1])));
    (a.min(text.len()), b.min(text.len()))
}

fn line_start(text: &str, byte: usize) -> usize {
    text[..byte].rfind('\n').map_or(0, |k| k + 1)
}

/// Whole lines covered by a selection, with the last line's break; a selection ending just after a line break does
/// not take the next line (NSString.lineRange after the Mac's adjustment).
fn selected_lines(text: &str, (a, mut b): (usize, usize)) -> (usize, usize) {
    if b > a && text.as_bytes()[b - 1] == b'\n' {
        b -= 1;
    }
    let anchor = if b > a { text[..b].char_indices().next_back().map_or(a, |(k, _)| k) } else { a };
    let end = text[anchor..].find('\n').map_or(text.len(), |k| anchor + k + 1);
    (line_start(text, a), end.max(line_start(text, a)))
}

/// Splits whole lines into lines without breaks, and whether they ended with a break.
fn split_lines<'a>(lines: &'a str, brk: &str) -> (Vec<&'a str>, bool) {
    let mut parts: Vec<&str> = lines.split(brk).collect();
    let trailing = parts.len() > 1 && parts.last() == Some(&"");
    if trailing {
        parts.pop();
    }
    (parts, trailing)
}

/// Return: keeps the line's indentation and adds a step after a line ending with `{ [ (` (Python/YAML also `:`);
/// between a bracket and its closing partner the closing one moves to its own line. Plain text inserts only the
/// line break.
pub fn newline(text: &str, sel: Range, language: &Language, indent_unit: &str) -> Edit {
    let index = Index::new(text);
    let (a, b) = bytes(text, &index, sel);
    let brk = line_break(text);
    let from = index.u16(a);
    let edit = |insert: String, caret: usize| Edit { from, to: index.u16(b), selection: [caret, caret], text: insert };
    if !language.is_code() {
        return edit(brk.to_owned(), from + len16(brk));
    }
    let before = &text[line_start(text, a)..a];
    let mut indent = leading(before).to_owned();
    let last = before.trim_matches(is_blank).chars().next_back();
    if let Some(last) = last.filter(|c| language.opens_block().contains(c)) {
        let base = indent.clone();
        indent.push_str(indent_unit);
        let close = match last {
            '{' => Some('}'),
            '[' => Some(']'),
            '(' => Some(')'),
            _ => None,
        };
        if close.is_some() && text[b..].chars().next() == close {
            let caret = from + len16(brk) + len16(&indent);
            return edit(format!("{brk}{indent}{brk}{base}"), caret);
        }
    }
    let insert = format!("{brk}{indent}");
    let caret = from + len16(&insert);
    edit(insert, caret)
}

/// Indents (`right`) or outdents every selected line by one step. Indenting skips blank lines; outdenting removes a
/// tab or up to one step of spaces (4 when the step is a tab).
pub fn shift_lines(text: &str, sel: Range, right: bool, indent_unit: &str) -> Edit {
    let index = Index::new(text);
    let (start, end) = selected_lines(text, bytes(text, &index, sel));
    let brk = line_break(text);
    let (parts, trailing) = split_lines(&text[start..end], brk);
    let width = if indent_unit == "\t" { 4 } else { indent_unit.chars().count() };
    let parts: Vec<String> = parts
        .into_iter()
        .map(|line| {
            if right {
                if line.trim_matches(is_blank).is_empty() { line.to_owned() } else { format!("{indent_unit}{line}") }
            } else if let Some(rest) = line.strip_prefix('\t') {
                rest.to_owned()
            } else {
                let spaces = line.len() - line.trim_start_matches(' ').len();
                line[spaces.min(width)..].to_owned()
            }
        })
        .collect();
    let body = parts.join(brk);
    let from = index.u16(start);
    let length = len16(&body);
    Edit { from, to: index.u16(end), text: if trailing { format!("{body}{brk}") } else { body }, selection: [from, from + length] }
}

/// Tab: shifts the lines right when the selection spans lines, else types one indentation step over the selection.
pub fn tab(text: &str, sel: Range, indent_unit: &str) -> Edit {
    let index = Index::new(text);
    let (a, b) = bytes(text, &index, sel);
    if text[a..b].contains('\n') {
        return shift_lines(text, sel, true, indent_unit);
    }
    let from = index.u16(a);
    let caret = from + len16(indent_unit);
    Edit { from, to: index.u16(b), text: indent_unit.to_owned(), selection: [caret, caret] }
}

/// Comments the selected lines out with the language's line comment, or back in when every non-blank line already
/// is one; languages with block comments only (Markdown, HTML, CSS) wrap or unwrap the lines as one block. `None`
/// when the language has no comments (plain text, JSON).
pub fn toggle_comment(text: &str, sel: Range, language: &Language) -> Option<Edit> {
    let index = Index::new(text);
    let (start, end) = selected_lines(text, bytes(text, &index, sel));
    let brk = line_break(text);
    let (parts, trailing) = split_lines(&text[start..end], brk);
    let result = if let Some(prefix) = language.line_comment() {
        let content: Vec<&str> = parts.iter().copied().filter(|l| !l.trim_matches(is_blank).is_empty()).collect();
        let commented = !content.is_empty() && content.iter().all(|l| l.trim_matches(is_blank).starts_with(prefix));
        let indent = content.iter().map(|l| leading(l).len()).min().unwrap_or(0);
        parts
            .iter()
            .map(|line| {
                if line.trim_matches(is_blank).is_empty() {
                    return line.to_string();
                }
                if commented {
                    let Some(at) = line.find(prefix) else { return line.to_string() };
                    let rest = &line[at + prefix.len()..];
                    return format!("{}{}", &line[..at], rest.strip_prefix(' ').unwrap_or(rest));
                }
                format!("{}{prefix} {}", &line[..indent], &line[indent..])
            })
            .collect::<Vec<_>>()
            .join(brk)
    } else if let Some((open, close)) = language.block_comment() {
        let body = parts.join(brk);
        let trimmed = body.trim_matches(is_blank);
        if trimmed.starts_with(open) && trimmed.ends_with(close) && trimmed.len() >= open.len() + close.len() {
            let inner = &trimmed[open.len()..trimmed.len() - close.len()];
            let inner = inner.strip_prefix(' ').unwrap_or(inner);
            let inner = inner.strip_suffix(' ').unwrap_or(inner);
            format!("{}{inner}", leading(&body))
        } else {
            format!("{open} {body} {close}")
        }
    } else {
        return None;
    };
    let from = index.u16(start);
    let length = len16(&result);
    Some(Edit { from, to: index.u16(end), text: if trailing { format!("{result}{brk}") } else { result }, selection: [from, from + length] })
}

/// Indentation step of a file: a tab when most indented lines start with one (and for Go and Makefiles without
/// indentation), else the smallest space indent as 2, 3 or 4 spaces; four spaces for unindented code, a tab for
/// unindented plain text. Looks at the first 2000 non-empty lines.
pub fn indent_unit(text: &str, language: &Language) -> String {
    let (mut tabs, mut spaces, mut smallest) = (0, 0, usize::MAX);
    for line in text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).filter(|l| !l.is_empty()).take(2000) {
        if line.starts_with('\t') {
            tabs += 1;
            continue;
        }
        let n = line.len() - line.trim_start_matches(' ').len();
        if n > 0 && n < line.chars().count() {
            spaces += 1;
            smallest = smallest.min(n);
        }
    }
    if tabs > spaces || (tabs == 0 && spaces == 0 && matches!(language.id, "go" | "makefile")) {
        return "\t".into();
    }
    if spaces == 0 {
        return if language.is_code() { "    ".into() } else { "\t".into() };
    }
    " ".repeat(if smallest >= 4 { 4 } else { smallest.max(2) })
}
