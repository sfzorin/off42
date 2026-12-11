//! Comments, links, superscript and subscript, page breaks, paragraph spacing, checklists and table cell text.
//! Each function changes a [`State`] inside the session's transaction (one Undo step per request).
use super::*;
use doc42_core::rich::Annotation;

/// Superscript, subscript or baseline text (`position` in `apply_text_style` and in `insert_text` marks).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum TextPosition {
    Superscript,
    Subscript,
    Baseline,
}

impl TextPosition {
    pub(super) fn value(self) -> i8 {
        match self {
            Self::Superscript => 1,
            Self::Subscript => -1,
            Self::Baseline => 0,
        }
    }
}

pub(super) fn position_name(style: &TextStyle) -> Option<&'static str> {
    match ops::text_position(style) {
        1 => Some("superscript"),
        -1 => Some("subscript"),
        _ => None,
    }
}

// MARK: - Comments

const MAX_COMMENT: usize = 32_768;

fn comment_text(text: &str) -> Result<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if text.trim().is_empty() {
        return Err("Enter the comment text".into());
    }
    if text.len() > MAX_COMMENT || text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t')) {
        return Err("A comment has at most 32768 bytes of printable text".into());
    }
    Ok(text)
}

fn author(author: &Option<String>) -> Result<String> {
    let author = author.as_deref().unwrap_or("").trim();
    if author.chars().count() > 255 || author.chars().any(char::is_control) {
        return Err("An author name has at most 255 printable characters".into());
    }
    Ok(author.to_owned())
}

/// The comment a reply answers: the first comment over exactly the same text. Replies are stored as comments on
/// the same range (as Word before 2013 keeps them), so a thread survives every format that keeps comments.
fn thread_root(s: &State, index: usize) -> usize {
    let c = &s.comments[index];
    s.comments.iter().position(|o| o.start == c.start && o.end == c.end).unwrap_or(index)
}

fn comment_index(s: &State, id: u64) -> Result<usize> {
    s.comments.iter().position(|c| c.id == id).ok_or_else(|| format!("No comment {id}"))
}

pub(super) fn add_comment(s: &mut State, from: &Pos, to: &Pos, text: &str, who: &Option<String>) -> Result<Value> {
    let (from, to) = ordered(s, from, to)?;
    if from.id != to.id {
        return Err("A comment covers text in one paragraph".into());
    }
    let text = comment_text(text)?;
    let (start, end) = (to_position(s, &from)?, to_position(s, &to)?);
    let id = ops::allocate_id(s).map_err(failed)?;
    s.comments.push(Annotation {
        id,
        start,
        end,
        author: author(who)?,
        text,
        resolved: false,
        date: Some(doc42_core::rich::now_iso8601()),
        initials: None,
    });
    Ok(json!({ "comment": id }))
}

pub(super) fn reply_comment(s: &mut State, id: u64, text: &str, who: &Option<String>) -> Result<Value> {
    let index = comment_index(s, id)?;
    let root = &s.comments[thread_root(s, index)];
    let (start, end) = (root.start.clone(), root.end.clone());
    let text = comment_text(text)?;
    let reply = ops::allocate_id(s).map_err(failed)?;
    s.comments.push(Annotation {
        id: reply,
        start,
        end,
        author: author(who)?,
        text,
        resolved: false,
        date: Some(doc42_core::rich::now_iso8601()),
        initials: None,
    });
    Ok(json!({ "comment": reply, "replyTo": s.comments[thread_root(s, s.comments.len() - 1)].id }))
}

pub(super) fn edit_comment(s: &mut State, id: u64, text: &Option<String>, resolved: Option<bool>) -> Result<Value> {
    if text.is_none() && resolved.is_none() {
        return Err("Give text or resolved".into());
    }
    let index = comment_index(s, id)?;
    if let Some(text) = text {
        s.comments[index].text = comment_text(text)?;
    }
    if let Some(done) = resolved {
        // Resolving a comment resolves its thread.
        let c = s.comments[index].clone();
        for other in s.comments.iter_mut().filter(|o| o.start == c.start && o.end == c.end) {
            other.resolved = done;
        }
    }
    Ok(json!({ "comment": id }))
}

pub(super) fn delete_comment(s: &mut State, id: u64) -> Result<Value> {
    let index = comment_index(s, id)?;
    let c = s.comments[index].clone();
    let before = s.comments.len();
    if thread_root(s, index) == index {
        // Deleting the first comment of a thread deletes its replies.
        s.comments.retain(|o| !(o.start == c.start && o.end == c.end));
    } else {
        s.comments.remove(index);
    }
    Ok(json!({ "deleted": before - s.comments.len() }))
}

/// Comments in reading order: `{id, author, date, text, resolved, start, end, quote, replyTo}`.
pub(super) fn comments_json(s: &State) -> Value {
    let order: std::collections::HashMap<u64, usize> = ops::paragraphs(s).enumerate().map(|(i, p)| (p.id, i)).collect();
    let mut items: Vec<((usize, usize, usize), Value)> = s
        .comments
        .iter()
        .enumerate()
        .map(|(index, c)| {
            let root = thread_root(s, index);
            let quote = ops::paragraph(s, c.start.paragraph)
                .filter(|_| c.start.paragraph == c.end.paragraph)
                .map(ops::text)
                .and_then(|t| t.get(c.start.offset..c.end.offset).map(|q| q.chars().take(200).collect::<String>()))
                .unwrap_or_default();
            let key = (order.get(&c.start.paragraph).copied().unwrap_or(usize::MAX), c.start.offset, index);
            (key, json!({
                "id": c.id,
                "author": c.author,
                "date": c.date,
                "text": c.text,
                "resolved": c.resolved,
                "start": from_position(s, &c.start),
                "end": from_position(s, &c.end),
                "quote": quote,
                "replyTo": (root != index).then(|| s.comments[root].id),
            }))
        })
        .collect();
    items.sort_by_key(|(key, _)| *key);
    Value::Array(items.into_iter().map(|(_, v)| v).collect())
}

// MARK: - Links

fn link_target(url: &Option<String>) -> Result<Option<String>> {
    let Some(url) = url.as_deref().map(str::trim).filter(|u| !u.is_empty()) else { return Ok(None) };
    let lower = url.to_ascii_lowercase();
    let scheme = ["http://", "https://", "mailto:", "tel:"].iter().any(|p| lower.starts_with(p)) || url.starts_with('#');
    if !scheme || url.len() > 2048 || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("A link is an http, https, mailto or tel address, or #bookmark, without spaces".into());
    }
    Ok(Some(url.to_owned()))
}

/// Links (or, without `url`, unlinks) the text from `from` to `to`.
pub(super) fn set_link(s: &mut State, from: &Pos, to: &Pos, url: &Option<String>) -> Result<Value> {
    let target = link_target(url)?;
    let (from, to) = ordered(s, from, to)?;
    if from == to {
        return Err("Select the text to link".into());
    }
    let (a, b) = (reading_index(s, from.id)?, reading_index(s, to.id)?);
    let mut spans = Vec::new();
    for (index, p) in ops::paragraphs(s).enumerate().take(b + 1).skip(a) {
        let text = ops::text(p);
        let start = if index == a { byte_offset(&text, from.offset)? } else { 0 };
        let end = if index == b { byte_offset(&text, to.offset)? } else { text.len() };
        if start < end {
            spans.push((p.id, start..end));
        }
    }
    let count = spans.len();
    for (id, range) in spans {
        ops::set_link(s, id, range, target.clone()).map_err(failed)?;
    }
    Ok(json!({ "spans": count }))
}

// MARK: - Page breaks and spacing

/// A page break at the caret: the text after it starts a new page. At the start of a paragraph that paragraph
/// starts the page.
pub(super) fn insert_page_break(s: &mut State, at: &Pos) -> Result<(Value, Option<Pos>)> {
    let position = to_position(s, at)?;
    if ops::body_index(s, at.id).is_none() {
        return Err("Page breaks go between body paragraphs, not inside tables".into());
    }
    let id = if position.offset == 0 { at.id } else { ops::split_paragraph(s, at.id, position.offset).map_err(failed)? };
    set_page_break(s, &[id], true)?;
    let caret = Pos { id, offset: 0 };
    Ok((json!({ "caret": caret, "paragraph": id }), Some(caret)))
}

pub(super) fn set_page_break(s: &mut State, ids: &[u64], on: bool) -> Result<()> {
    for id in ids {
        let mut style = ops::paragraph(s, *id).ok_or_else(|| format!("No paragraph {id}"))?.style.clone();
        style.page_break_before = on;
        ops::set_paragraph_style(s, *id, style).map_err(failed)?;
    }
    Ok(())
}

/// Space before and after (points) and line spacing: a multiple of single spacing or an exact height in points.
pub(super) fn set_spacing(
    s: &mut State,
    ids: &[u64],
    before: Option<f64>,
    after: Option<f64>,
    line: Option<f64>,
    exact: Option<f64>,
) -> Result<()> {
    if before.is_none() && after.is_none() && line.is_none() && exact.is_none() {
        return Err("Give before_pt, after_pt, line or line_exact_pt".into());
    }
    if line.is_some() && exact.is_some() {
        return Err("Give either line (a multiple) or line_exact_pt".into());
    }
    let before = before.map(|v| twips(v, 0.0, 1584.0, "Space before")).transpose()?;
    let after = after.map(|v| twips(v, 0.0, 1584.0, "Space after")).transpose()?;
    if line.is_some_and(|v| !v.is_finite() || !(0.5..=5.0).contains(&v)) {
        return Err("Line spacing must be 0.5 to 5 lines".into());
    }
    let exact = exact.map(|v| twips(v, 1.0, 1584.0, "An exact line height")).transpose()?;
    for id in ids {
        let mut style = ops::paragraph(s, *id).ok_or_else(|| format!("No paragraph {id}"))?.style.clone();
        if let Some(v) = before {
            style.before_twips = v as u32;
        }
        if let Some(v) = after {
            style.after_twips = v as u32;
        }
        if let Some(v) = line {
            style.line_multiple_240 = (v * 240.0).round() as u32;
            style.line_twips = 0;
        }
        if let Some(v) = exact {
            style.line_twips = v;
            style.line_multiple_240 = 0;
        }
        ops::set_paragraph_style(s, *id, style).map_err(failed)?;
    }
    Ok(())
}

/// Line spacing of a paragraph for the snapshot: `{before, after, line?, exact?}` in points and lines.
pub(super) fn spacing_json(p: &Paragraph) -> Value {
    let st = &p.style;
    let mut v = json!({ "before": f64::from(st.before_twips) / 20.0, "after": f64::from(st.after_twips) / 20.0 });
    if st.line_multiple_240 != 0 {
        v["line"] = (f64::from(st.line_multiple_240) / 240.0).into();
    } else if st.line_twips != 0 {
        v["exact"] = (f64::from(st.line_twips) / 20.0).into();
    }
    v
}

// MARK: - Checklists

/// Checklist items start with a ballot box and a space: ☐ open, ☒ done (the characters Word's check box content
/// control shows), so the state is kept by every format as text.
const OPEN: char = '\u{2610}';
const DONE: char = '\u{2612}';

pub(super) fn check_state(p: &Paragraph) -> Option<bool> {
    let text = ops::text(p);
    let mut chars = text.chars();
    let mark = chars.next()?;
    (chars.next() == Some(' ') && matches!(mark, OPEN | DONE | '\u{2611}')).then_some(mark != OPEN)
}

/// Makes paragraphs checklist items (unchecked) or plain paragraphs again.
pub(super) fn set_checklist(s: &mut State, ids: &[u64], on: bool) -> Result<()> {
    for id in ids {
        let p = ops::paragraph(s, *id).ok_or_else(|| format!("No paragraph {id}"))?;
        let style = ops::style_at(p, 0);
        match (check_state(p), on) {
            (None, true) => {
                if p.style.list.is_some() {
                    set_style(s, &[*id], StyleName::Normal)?;
                }
                ops::replace_text(s, *id, 0..0, &format!("{OPEN} "), style).map_err(failed)?
            }
            (Some(_), false) => {
                let mark = ops::text(ops::paragraph(s, *id).unwrap()).chars().next().map_or(0, char::len_utf8);
                ops::replace_text(s, *id, 0..mark + 1, "", style).map_err(failed)?
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn set_checked(s: &mut State, id: u64, checked: Option<bool>) -> Result<Value> {
    let p = ops::paragraph(s, id).ok_or_else(|| format!("No paragraph {id}"))?;
    let current = check_state(p).ok_or("This paragraph is not a checklist item")?;
    let next = checked.unwrap_or(!current);
    let mark = ops::text(p).chars().next().map_or(0, char::len_utf8);
    let style = ops::style_at(p, 0);
    if next != current {
        ops::replace_text(s, id, 0..mark, &(if next { DONE } else { OPEN }).to_string(), style).map_err(failed)?;
    }
    Ok(json!({ "checked": next }))
}

// MARK: - Table cells

/// Replaces the text of one table cell; line breaks start new paragraphs in the cell.
pub(super) fn set_cell_text(s: &mut State, table: u64, row: usize, col: usize, text: &str) -> Result<(Value, Option<Pos>)> {
    let ids: Vec<u64> = s
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Table(t) if t.id == table => Some(t),
            _ => None,
        })
        .ok_or_else(|| format!("No table {table}"))?
        .rows
        .get(row)
        .and_then(|r| r.get(col))
        .ok_or_else(|| format!("The table has no cell at row {row}, column {col}"))?
        .paragraphs
        .iter()
        .map(|p| p.id)
        .collect();
    let (first, last) = (*ids.first().ok_or("This cell has no paragraph")?, *ids.last().unwrap());
    let end = paragraph_text(s, last)?.chars().count();
    let from = Pos { id: first, offset: 0 };
    let to = Pos { id: last, offset: end };
    let command = Command::InsertText { at: from, to: Some(to), text: text.to_owned(), marks: None, typing: false };
    let (_, caret) = run(s, &command)?;
    Ok((json!({ "caret": caret }), caret))
}
