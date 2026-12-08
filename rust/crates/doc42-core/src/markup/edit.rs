//! Edits of the formatted view, made in the source.
//!
//! Every command works on the parse: a rendered range maps to source ranges through the pieces, and inline
//! formatting is changed through its delimiters. The command's source edits are applied together, the text is
//! parsed again, and the session reports one change (one Undo step for the host).
use super::{u16_len, Block, Change, Error, Kind, PieceKind, Range, Session, SpanKind, Style, Syntax};
use serde::Deserialize;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParagraphStyle {
    Paragraph,
    Heading,
    Quote,
}

/// A command from the formatted view (rendered positions) or from the markup view (`source`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Command {
    /// Typing, deleting, pasting: `\n` in `text` starts a new paragraph, U+2028 a line break.
    Replace { from: usize, to: usize, text: String },
    /// Bold, italic, strikethrough, underline (HTML), code; an empty range applies to the word at the caret.
    Toggle { span: SpanKind, from: usize, to: usize },
    /// Paragraph, Heading 1–6 or Quote for the paragraphs in the range.
    Style {
        style: ParagraphStyle,
        #[serde(default)]
        level: u8,
        from: usize,
        to: usize,
    },
    /// Bulleted or numbered list on or off for the paragraphs in the range.
    List { ordered: bool, from: usize, to: usize },
    /// An edit of the source text itself (markup view, Undo, Redo).
    Source { from: usize, to: usize, text: String },
    /// Replace every match in the formatted text.
    ReplaceAll {
        find: String,
        with: String,
        #[serde(default, rename = "matchCase")]
        match_case: bool,
    },
    /// Link on the range, or a new link `text` at the caret; an existing link there gets the new address,
    /// an empty `href` removes it (the text stays).
    Link {
        from: usize,
        to: usize,
        href: String,
        #[serde(default)]
        text: Option<String>,
    },
    /// A picture as its own paragraph after the paragraph at `at`.
    Image {
        at: usize,
        src: String,
        #[serde(default)]
        alt: String,
    },
    /// A table after the paragraph at `at`; `header` names its columns (Markdown tables always have a header row).
    Table {
        at: usize,
        rows: usize,
        columns: usize,
        #[serde(default)]
        header: Vec<String>,
    },
}

/// The empty paragraph Markdown cannot store, shown after Enter until it is typed into: typing inserts
/// `before + text + after` at `at`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pending {
    pub block: usize,
    pub at: usize,
    pub before: String,
    pub after: String,
    pub quote: u8,
    pub lists: Vec<super::ListLevel>,
}

pub(crate) fn pending_block(p: &Pending) -> Block {
    let label = p.lists.last().map(|l| {
        if l.ordered { format!("\t{}.\t", l.number) } else { format!("\t{}\t", super::markdown::BULLETS[(p.lists.len() - 1) % 3]) }
    });
    let pieces = label.iter().map(|t| super::Piece { kind: PieceKind::Generated, rendered: [0, u16_len(t)], source: [p.at, p.at], src: None }).collect();
    Block {
        style: Style::Paragraph,
        level: 0,
        quote: p.quote,
        lists: p.lists.clone(),
        marker: label.is_some(),
        source: [p.at, p.at],
        content: [p.at, p.at],
        text: label.clone().unwrap_or_default(),
        pieces,
        spans: vec![],
        cells: vec![],
        syntax: Syntax { tag: "pending".into(), ..Default::default() },
    }
}

fn is_pending(b: &Block) -> bool {
    b.syntax.tag == "pending" && b.source[0] == b.source[1] && b.pieces.iter().all(|p| p.kind == PieceKind::Generated)
}

pub(super) type Edits = Vec<(Range, String)>;

/// Applies non-overlapping source edits (overlapping deletions merge) and maps a caret through them;
/// an insertion exactly at the caret goes before it when `after` is set.
pub(super) fn apply_edits(s: &Session, mut edits: Edits, caret: usize, after: bool) -> (String, usize) {
    edits.sort_by(|a, b| (a.0[0], a.0[1]).cmp(&(b.0[0], b.0[1])));
    let mut merged: Edits = vec![];
    for (r, t) in edits {
        if let Some(last) = merged.last_mut() {
            if r[0] < last.0[1] || (r[0] == last.0[1] && r[0] != r[1] && last.0[0] != last.0[1] && t.is_empty() && last.1.is_empty()) {
                last.0[1] = last.0[1].max(r[1]);
                last.1.push_str(&t);
                continue;
            }
        }
        merged.push((r, t));
    }
    let mut out = String::with_capacity(s.source().len() + 16);
    let mut at = 0;
    let mut new_caret = caret as isize;
    let mut shift: isize = 0;
    for (r, t) in &merged {
        out.push_str(s.slice([at, r[0]]));
        out.push_str(t);
        let len = u16_len(t) as isize;
        if caret > r[0] && caret >= r[1] || (caret == r[0] && r[0] == r[1] && after) {
            if caret >= r[1] {
                new_caret = caret as isize + shift + len - (r[1] - r[0]) as isize;
            }
        } else if caret > r[0] && caret < r[1] {
            new_caret = r[0] as isize + shift;
        } else if caret == r[0] && r[0] != r[1] {
            new_caret = r[0] as isize + shift;
        }
        shift += len - (r[1] - r[0]) as isize;
        at = r[1];
    }
    out.push_str(s.slice([at, s.len16()]));
    if !merged.iter().any(|(r, _)| r[0] <= caret) {
        new_caret = caret as isize;
    }
    (out, new_caret.max(0) as usize)
}

pub(crate) fn apply(s: &mut Session, command: &Command) -> Result<Change, Error> {
    let old_source = s.source().to_owned();
    let old_blocks = s.blocks().to_vec();
    let old_pending = s.pending().cloned();
    let result = run(s, command);
    match result {
        Ok((caret_source, caret, count)) => {
            let mut change = s.diff(&old_source, &old_blocks, caret_source, caret);
            change.count = count;
            Ok(change)
        }
        Err(e) => {
            s.reparse(old_source, old_pending);
            Err(e)
        }
    }
}

/// Runs a command; returns the caret (as a source position, or rendered when given directly) and a count.
fn run(s: &mut Session, command: &Command) -> Result<(Option<usize>, Option<usize>, Option<usize>), Error> {
    match command {
        Command::Source { from, to, text } => {
            let (from, to) = (*from.min(&s.len16()), *to.min(&s.len16()));
            if from > to {
                return Err(Error::OutOfRange);
            }
            let (new, caret) = apply_edits(s, vec![([from, to], text.clone())], to, true);
            s.reparse(new, None);
            Ok((Some(caret), None, None))
        }
        Command::Replace { from, to, text } => {
            let caret = replace(s, *from, *to, text)?;
            Ok((None, Some(caret), None))
        }
        Command::Toggle { span, from, to } => {
            toggle(s, *span, *from, *to)?;
            Ok((None, Some(*to), None))
        }
        Command::Style { style, level, from, to } => {
            set_style(s, *style, (*level).clamp(1, 6), *from, *to)?;
            Ok((None, Some(*to), None))
        }
        Command::List { ordered, from, to } => {
            list(s, *ordered, *from, *to)?;
            Ok((None, Some(*to), None))
        }
        Command::ReplaceAll { find, with, match_case } => {
            let count = replace_all(s, find, with, *match_case)?;
            Ok((None, Some(0), Some(count)))
        }
        Command::Link { from, to, href, text } => {
            let caret = super::insert::link(s, *from, *to, href, text.as_deref())?;
            Ok((Some(caret), None, None))
        }
        Command::Image { at, src, alt } => {
            let caret = super::insert::image(s, *at, src, alt)?;
            Ok((Some(caret), None, None))
        }
        Command::Table { at, rows, columns, header } => {
            let caret = super::insert::table(s, *at, *rows, *columns, header)?;
            Ok((Some(caret), None, None))
        }
    }
}

// MARK: - Positions

impl Session {
    pub(super) fn block(&self, i: usize) -> &Block {
        &self.blocks()[i]
    }

    /// Source position for typing at a rendered position inside block `i`: after the previous character, so text
    /// typed at the end of bold stays bold; at a block start, before the first character.
    pub(crate) fn insertion_point(&self, i: usize, rel: usize) -> usize {
        let b = self.block(i);
        if rel > 0 {
            if let Some(p) = b.pieces.iter().rev().find(|p| p.kind != PieceKind::Generated && p.rendered[0] < rel && p.rendered[1] >= rel) {
                return match p.kind {
                    PieceKind::Text => p.source[0] + (rel - p.rendered[0]),
                    _ => p.source[1],
                };
            }
        }
        self.source_right(i, rel)
    }

    /// Source position of the rendered character at `rel` (or of the block end).
    pub(crate) fn source_right(&self, i: usize, rel: usize) -> usize {
        let b = self.block(i);
        for p in b.pieces.iter().filter(|p| p.kind != PieceKind::Generated) {
            if p.rendered[1] > rel || (p.rendered[0] == rel && p.rendered[0] == p.rendered[1]) {
                if p.rendered[0] <= rel {
                    return match p.kind {
                        PieceKind::Text => p.source[0] + (rel - p.rendered[0]),
                        _ => p.source[0],
                    };
                }
                return p.source[0];
            }
        }
        if b.pieces.iter().any(|p| p.kind != PieceKind::Generated) {
            b.pieces.iter().rev().find(|p| p.kind != PieceKind::Generated).map(|p| p.source[1]).unwrap()
        } else {
            b.content[0]
        }
    }

    /// Source position just after the rendered character before `rel`.
    pub(super) fn source_left(&self, i: usize, rel: usize) -> usize {
        let b = self.block(i);
        if let Some(p) = b.pieces.iter().rev().find(|p| p.kind != PieceKind::Generated && p.rendered[0] < rel) {
            return match p.kind {
                PieceKind::Text if p.rendered[1] >= rel => p.source[0] + (rel - p.rendered[0]),
                _ => p.source[1],
            };
        }
        self.source_right(i, rel)
    }

    /// Prefix of the line the block starts on, before its own syntax ("> ", "  - ", indentation).
    fn line_prefix(&self, b: &Block) -> (usize, usize) {
        let own = b.syntax.own_open.map(|r| r[0]).unwrap_or(b.content[0]).min(b.source[0].max(b.content[0]));
        let own = match self.kind() {
            Kind::Markdown => b.syntax.list_marker.map(|m| m[0]).unwrap_or(own).min(own),
            Kind::Html => b.source[0],
        };
        let start = self.line_start(own);
        let end = b.syntax.list_marker.map(|m| m[1].max(own)).unwrap_or(own);
        (start, if self.kind() == Kind::Markdown { end } else { own })
    }

    /// Markdown container prefixes for further lines of this block ("> ", spaces for a list item).
    pub(super) fn continuation(&self, b: &Block) -> String {
        let (start, end) = self.line_prefix(b);
        let mut prefix: String = self.slice([start, end]).to_owned();
        if let Some(m) = b.syntax.list_marker {
            let a = m[0] - start;
            let marker_len = m[1] - m[0];
            let chars: Vec<u16> = prefix.encode_utf16().collect();
            let mut out: Vec<u16> = chars[..a.min(chars.len())].to_vec();
            out.extend(std::iter::repeat(b' ' as u16).take(marker_len));
            out.extend_from_slice(&chars[(a + marker_len).min(chars.len())..]);
            prefix = String::from_utf16_lossy(&out);
        }
        prefix.chars().map(|c| if c == '>' || c == ' ' || c == '\t' { c } else { ' ' }).collect()
    }
}

fn blank_line(prefix: &str) -> String {
    prefix.trim_end().to_owned()
}

fn mergeable(b: &Block) -> bool {
    matches!(b.style, Style::Paragraph | Style::Heading) && !is_pending(b)
}

// MARK: - Escaping

pub(super) fn escape_markdown(text: &str, prev: Option<char>, next: Option<char>, line_start: bool, table: bool, strong: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for (k, &c) in chars.iter().enumerate() {
        let before = if k == 0 { prev } else { Some(chars[k - 1]) };
        let after = chars.get(k + 1).copied().or(next);
        let escape = if strong {
            c.is_ascii_punctuation()
        } else {
            match c {
                '\\' | '`' | '*' | '[' | ']' | '<' | '~' => true,
                '_' => !(before.is_some_and(char::is_alphanumeric) && after.is_some_and(char::is_alphanumeric)),
                '&' => after.is_some_and(|a| a.is_alphanumeric() || a == '#'),
                '|' => table,
                '#' | '>' => k == 0 && line_start,
                '-' | '+' | '=' => k == 0 && line_start && after.map_or(true, char::is_whitespace),
                '.' | ')' => {
                    // "1." at a line start would begin a numbered list.
                    let digits = chars[..k].iter().all(char::is_ascii_digit) && k > 0;
                    line_start && digits && after.map_or(true, char::is_whitespace)
                }
                '!' => after == Some('['),
                _ => false,
            }
        };
        if escape {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub(super) fn escape_html(text: &str, prev_space: bool, next_space: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut space_before = prev_space;
    for (k, &c) in chars.iter().enumerate() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{A0}' => out.push_str("&nbsp;"),
            ' ' | '\t' => {
                let last = k + 1 == chars.len();
                // Collapsible white space after a space, or before one, needs to be a no-break space to show.
                if space_before || (last && next_space) {
                    out.push_str("&nbsp;");
                } else {
                    out.push(' ');
                }
            }
            _ => out.push(c),
        }
        space_before = c == ' ' || c == '\t';
    }
    out
}

/// Inserts plain text (no paragraph breaks) at a source position, escaped for its context; the rendered result is
/// checked, and if the light escaping changed the text's meaning, everything is escaped.
fn insert(s: &mut Session, at: usize, text: &str, expected: Option<(usize, usize, &str)>) -> usize {
    if text.is_empty() {
        return at;
    }
    let pieces: Vec<&str> = text.split('\u{2028}').collect();
    let mut caret = at;
    for (k, piece) in pieces.iter().enumerate() {
        if k > 0 {
            caret = line_break(s, caret);
        }
        if piece.is_empty() {
            continue;
        }
        let snapshot = (s.source().to_owned(), s.pending().cloned());
        for strong in [false, true] {
            let escaped = escape_at(s, caret, piece, strong);
            let (new, c) = apply_edits(s, vec![([caret, caret], escaped)], caret, true);
            s.reparse(new, snapshot.1.clone());
            let ok = match expected {
                Some((from, _, _)) if pieces.len() == 1 => {
                    let rendered = s.rendered_at(c);
                    rendered == from + u16_len(piece) && rendered_slice(s, from, rendered) == *piece
                }
                _ => true,
            };
            if ok || strong {
                caret = c;
                break;
            }
            s.reparse(snapshot.0.clone(), snapshot.1.clone());
        }
    }
    caret
}

fn rendered_slice(s: &Session, from: usize, to: usize) -> String {
    let text: Vec<u16> = s.text().encode_utf16().collect();
    String::from_utf16_lossy(&text[from.min(text.len())..to.min(text.len())])
}

fn escape_at(s: &Session, at: usize, text: &str, strong: bool) -> String {
    let prev = s.char_before(at);
    let next = s.char_after(at);
    match s.kind() {
        Kind::Markdown => {
            let line_start = s.slice([s.line_start(at), at]).chars().all(|c| c == ' ' || c == '\t' || c == '>');
            let table = s.blocks().iter().any(|b| b.style == Style::Table && at >= b.source[0] && at <= b.source[1]);
            escape_markdown(text, prev, next, line_start, table, strong)
        }
        Kind::Html => {
            let prev_space = prev.map_or(true, |c| c.is_whitespace() || c == '>');
            let next_space = next.map_or(true, |c| c.is_whitespace() || c == '<');
            escape_html(text, prev_space, next_space)
        }
    }
}

fn line_break(s: &mut Session, at: usize) -> usize {
    let text = match s.kind() {
        Kind::Markdown => {
            let b = s.blocks().iter().find(|b| at >= b.source[0] && at <= b.source[1].max(b.content[1]));
            let prefix = b.map(|b| s.continuation(b)).unwrap_or_default();
            format!("\\\n{prefix}")
        }
        Kind::Html => "<br>".to_owned(),
    };
    let pending = s.pending().cloned();
    let (new, c) = apply_edits(s, vec![([at, at], text)], at, true);
    s.reparse(new, pending);
    c
}

// MARK: - Replace

pub(super) fn replace(s: &mut Session, from: usize, to: usize, text: &str) -> Result<usize, Error> {
    let total = s.text().encode_utf16().count();
    if from > to || to > total {
        return Err(Error::OutOfRange);
    }
    let text = text.replace("\r\n", "\n").replace('\r', "\n").replace('\u{2029}', "\n").replace('\u{FFFC}', "");
    let lines: Vec<&str> = text.split('\n').collect();
    // Typing into the pending empty paragraph creates it.
    if let Some(p) = s.pending().cloned() {
        let (i, _) = s.locate(from).ok_or(Error::OutOfRange)?;
        if from == to && is_pending(s.block(i)) && !lines[0].is_empty() {
            let escaped = escape_at(s, p.at, lines[0], false);
            let inserted = format!("{}{}{}", p.before, escaped, p.after);
            let caret_in = p.at + u16_len(&p.before) + u16_len(&escaped);
            let (new, _) = apply_edits(s, vec![([p.at, p.at], inserted)], p.at, false);
            s.reparse(new, None);
            let mut caret = s.rendered_at(caret_in);
            for line in &lines[1..] {
                caret = split(s, caret)?;
                if !line.is_empty() {
                    caret = type_at(s, caret, line)?;
                }
            }
            return Ok(caret);
        }
    }
    // A replacement inside one run of plain text is one source edit (the common case: retyping a word).
    if from < to && lines.len() == 1 {
        if let Some(caret) = replace_in_text(s, from, to, lines[0]) {
            return Ok(caret);
        }
    }
    let mut caret = if from < to { delete(s, from, to, !lines[0].is_empty())? } else {
        if s.pending().is_some() {
            let keep = s.locate(from).map(|(i, _)| is_pending(s.block(i))).unwrap_or(false);
            if !keep || lines.len() > 1 {
                let source = s.source().to_owned();
                let p = s.pending().cloned();
                // Leaving the pending paragraph drops it; Enter on it keeps it.
                if !(keep && lines.len() > 1 && lines[0].is_empty()) {
                    let before = s.blocks().iter().take_while(|b| !is_pending(b)).count();
                    let at = from - if p.is_some() && s.starts().get(before).is_some_and(|&st| st < from) { 1 } else { 0 };
                    s.reparse(source, None);
                    at
                } else {
                    return Ok(from);
                }
            } else {
                from
            }
        } else {
            from
        }
    };
    if !lines[0].is_empty() {
        caret = type_at(s, caret, lines[0])?;
    }
    for line in &lines[1..] {
        caret = split(s, caret)?;
        if !line.is_empty() {
            caret = type_at(s, caret, line)?;
        }
    }
    Ok(caret)
}

fn replace_in_text(s: &mut Session, from: usize, to: usize, text: &str) -> Option<usize> {
    let (i, a) = s.locate(from)?;
    let (j, e) = s.locate(to)?;
    if i != j || s.pending().is_some() {
        return None;
    }
    let b = s.block(i);
    let table = b.style == Style::Table;
    let p = b.pieces.iter().find(|p| p.kind == PieceKind::Text && p.rendered[0] <= a && e <= p.rendered[1])?;
    let range = [p.source[0] + a - p.rendered[0], p.source[0] + e - p.rendered[0]];
    let old_text: Vec<u16> = s.text().encode_utf16().collect();
    let mut expected: Vec<u16> = old_text[..from].to_vec();
    expected.extend(text.encode_utf16());
    expected.extend_from_slice(&old_text[to..]);
    let snapshot = s.source().to_owned();
    for strong in [false, true] {
        let escaped = {
            // Escape in the context the text will have once the range is gone.
            let prev = s.char_before(range[0]);
            let next = s.char_after(range[1]);
            match s.kind() {
                Kind::Markdown => {
                    let line_start = s.slice([s.line_start(range[0]), range[0]]).chars().all(|c| c == ' ' || c == '\t' || c == '>');
                    escape_markdown(text, prev, next, line_start, table, strong)
                }
                Kind::Html => escape_html(
                    text,
                    prev.map_or(true, |c| c.is_whitespace() || c == '>'),
                    next.map_or(true, |c| c.is_whitespace() || c == '<'),
                ),
            }
        };
        let (new, caret) = apply_edits(s, vec![(range, escaped)], range[1], true);
        s.reparse(new, None);
        if s.text().encode_utf16().eq(expected.iter().copied()) {
            return Some(s.rendered_at(caret));
        }
        s.reparse(snapshot.clone(), None);
    }
    None
}

fn type_at(s: &mut Session, pos: usize, text: &str) -> Result<usize, Error> {
    if let Some((i, _)) = s.locate(pos) {
        if is_pending(s.block(i)) {
            return replace(s, pos, pos, text);
        }
    }
    let (i, rel) = s.locate(pos).ok_or(Error::OutOfRange)?;
    if matches!(s.block(i).style, Style::Rule) {
        return Err(Error::Unsupported("typing into a horizontal rule"));
    }
    let at = s.insertion_point(i, rel);
    let source_caret = insert(s, at, text, Some((pos, pos, text)));
    Ok(s.rendered_at(source_caret))
}

/// Deletes a rendered range; returns the rendered caret. `replacing`: text follows, so formatting that starts at the
/// range start is kept for it.
fn delete(s: &mut Session, from: usize, to: usize, replacing: bool) -> Result<usize, Error> {
    let (bi, ri) = s.locate(from).ok_or(Error::OutOfRange)?;
    let (bj, rj) = s.locate(to).ok_or(Error::OutOfRange)?;
    // The pending empty paragraph: deleting it (or the break before it) drops it.
    if s.pending().is_some() && (is_pending(s.block(bi)) || is_pending(s.block(bj))) {
        let source = s.source().to_owned();
        s.reparse(source, None);
        return Ok(from.min(s.text().encode_utf16().count()));
    }
    let mut edits: Edits = vec![];
    let caret_source;
    if bi == bj {
        caret_source = s.source_right(bi, ri);
        let unlist = delete_in_block(s, bi, ri, rj, replacing, &mut edits);
        if unlist {
            edits.extend(unlist_edits(s, bi));
        }
        let (new, c) = apply_edits(s, edits, caret_source, false);
        s.reparse(new, None);
        return Ok(s.rendered_at(c));
    }
    let a = s.block(bi).clone();
    let b = s.block(bj).clone();
    let full_a = ri == 0;
    // Backspace after a horizontal rule removes the rule.
    if a.style == Style::Rule && ri == a.len() && rj == 0 {
        edits.extend(whole_block(s, bi));
        let pos = s.rendered_at(a.source[0]);
        let (new, _) = apply_edits(s, edits, a.source[0], false);
        s.reparse(new, None);
        return Ok(pos.min(s.text().encode_utf16().count()));
    }
    if full_a || !mergeable(&a) || !mergeable(&b) {
        let start = if full_a { bi } else { bi + 1 };
        if !full_a {
            delete_in_block(s, bi, ri, a.len(), replacing, &mut edits);
        }
        for k in start..bj {
            edits.extend(whole_block(s, k));
        }
        let mut caret = if full_a { b.content[0] } else { s.source_right(bi, ri) };
        if rj > 0 {
            let first = s.source_right(bj, rj);
            delete_in_block(s, bj, 0, rj, replacing && full_a, &mut edits);
            if full_a {
                caret = first;
            }
        } else if full_a {
            caret = s.source_right(bj, 0);
        }
        let (new, c) = apply_edits(s, edits, caret, false);
        s.reparse(new, None);
        return Ok(s.rendered_at(c));
    }
    // Merge: delete the selected text, then join the two paragraphs (the first one's style wins).
    let caret = s.source_right(bi, ri);
    delete_in_block(s, bi, ri, a.len(), replacing, &mut edits);
    for k in bi + 1..bj {
        edits.extend(whole_block(s, k));
    }
    delete_in_block(s, bj, 0, rj, false, &mut edits);
    let (new, c) = apply_edits(s, edits, caret, false);
    s.reparse(new, None);
    let rendered = s.rendered_at(c);
    let (i, _) = s.locate(rendered).ok_or(Error::OutOfRange)?;
    if i + 1 < s.blocks().len() && rj < b.len() {
        merge_next(s, i, c)?;
    }
    Ok(s.rendered_at(c))
}

/// Deletes rendered `a..e` inside block `i`: the characters, and the delimiters of formatting left empty.
/// Returns true when the list marker was deleted (the paragraph leaves its list).
fn delete_in_block(s: &Session, i: usize, a: usize, e: usize, replacing: bool, edits: &mut Edits) -> bool {
    let b = s.block(i);
    let mut unlist = false;
    for (k, p) in b.pieces.iter().enumerate() {
        let lo = a.max(p.rendered[0]);
        let hi = e.min(p.rendered[1]);
        if lo >= hi {
            continue;
        }
        match p.kind {
            PieceKind::Text => edits.push(([p.source[0] + lo - p.rendered[0], p.source[0] + hi - p.rendered[0]], String::new())),
            PieceKind::Atom => edits.push((p.source, String::new())),
            PieceKind::Generated => {
                if k == 0 && b.marker {
                    unlist = true;
                }
            }
        }
    }
    for sp in &b.spans {
        let [c0, c1] = sp.content;
        if c1 > c0 && a <= c0 && c1 <= e && !(replacing && c0 == a) {
            edits.push((sp.open, String::new()));
            edits.push((sp.close, String::new()));
        }
    }
    unlist
}

/// Source edits that delete a whole block with its line(s) or element.
fn whole_block(s: &Session, i: usize) -> Edits {
    let b = s.block(i);
    match s.kind() {
        Kind::Markdown => {
            let start = s.line_start(s.line_prefix(b).0.min(b.source[0]));
            let next = s.blocks().get(i + 1).filter(|n| !is_pending(n)).map(|n| s.line_start(s.line_prefix(n).0.min(n.source[0])));
            let end = next.unwrap_or_else(|| {
                let e = s.line_end(b.source[1].max(b.content[1]));
                (e + 1).min(s.len16())
            });
            vec![([start, end.max(start)], String::new())]
        }
        Kind::Html => {
            let mut start = b.source[0];
            let ls = s.line_start(start);
            if s.slice([ls, start]).chars().all(char::is_whitespace) {
                start = ls;
            }
            let mut end = b.source[1];
            let le = s.line_end(end);
            if s.slice([end, le]).chars().all(char::is_whitespace) && start == ls {
                end = (le + 1).min(s.len16());
            }
            vec![([start, end], String::new())]
        }
    }
}

/// Joins block `i + 1` into block `i`.
fn merge_next(s: &mut Session, i: usize, caret: usize) -> Result<(), Error> {
    let a = s.block(i).clone();
    let b = s.block(i + 1).clone();
    if !mergeable(&a) || !mergeable(&b) {
        return Ok(());
    }
    let mut edits: Edits = vec![];
    match s.kind() {
        Kind::Markdown => {
            let a_end = a.content[1];
            let b_start = b.syntax.own_open.map(|r| r[1]).unwrap_or(b.content[0]).max(b.content[0]);
            edits.push(([a_end, b_start.max(a_end)], String::new()));
            if let Some(close) = b.syntax.own_close {
                edits.push((close, String::new()));
            }
            if let Some(close) = a.syntax.own_close {
                let text = s.slice(close).to_owned();
                edits.push(([b.content[1], b.content[1]], text));
            }
        }
        Kind::Html => {
            let content = s.slice(b.content).to_owned();
            edits.push(([a.content[1], a.content[1]], content));
            edits.extend(whole_block(s, i + 1));
        }
    }
    let (new, _) = apply_edits(s, edits, caret, false);
    s.reparse(new, None);
    Ok(())
}

/// Markdown/HTML edits that take a list item's paragraph out of its list.
fn unlist_edits(s: &Session, i: usize) -> Edits {
    let b = s.block(i);
    match s.kind() {
        Kind::Markdown => {
            let Some(m) = b.syntax.list_marker else { return vec![] };
            let mut edits = vec![(m, String::new())];
            // Keep it apart from neighbouring items, or it would continue the previous item's text.
            let (line, _) = s.line_prefix(b);
            let blank = blank_line(&s.continuation(b)[..0.max(0)]);
            if line > 0 && !s.slice([s.line_start(line - 1), line - 1]).trim().is_empty() {
                edits.push(([line, line], format!("{blank}\n")));
            }
            let end = s.line_end(b.source[1].max(b.content[1]));
            if end < s.len16() {
                let next_end = s.line_end(end + 1);
                if !s.slice([end + 1, next_end]).trim().is_empty() {
                    edits.push(([end, end], "\n".to_owned()));
                }
            }
            edits
        }
        Kind::Html => html_unlist(s, i),
    }
}

fn html_unlist(s: &Session, i: usize) -> Edits {
    let b = s.block(i);
    let (Some(item), Some((lo, lc))) = (b.syntax.item, b.syntax.list_element) else { return vec![] };
    let content = s.slice([item.0[1], item.1[0].max(item.0[1])]).trim().to_owned();
    let paragraph = format!("<p>{content}</p>");
    let first = s.slice([lo[1], item.0[0]]).trim().is_empty();
    let last = s.slice([item.1[1], lc[0].max(item.1[1])]).trim().is_empty();
    let indent = {
        let ls = s.line_start(lo[0]);
        s.slice([ls, lo[0]]).chars().take_while(|c| c.is_whitespace()).collect::<String>()
    };
    let item_range = [item.0[0], item.1[1].max(item.0[1])];
    if first && last {
        return vec![([lo[0], lc[1].max(lo[1])], paragraph)];
    }
    let open = s.slice(lo).to_owned();
    let close = s.slice(lc).to_owned();
    let close = if close.is_empty() { format!("</{}>", if open.to_ascii_lowercase().starts_with("<ol") { "ol" } else { "ul" }) } else { close };
    let mut whole = item_range;
    let ls = s.line_start(whole[0]);
    if s.slice([ls, whole[0]]).trim().is_empty() {
        whole[0] = ls;
        let le = s.line_end(whole[1]);
        if s.slice([whole[1], le]).trim().is_empty() {
            whole[1] = (le + 1).min(s.len16());
        }
    }
    if first {
        vec![(whole, String::new()), ([lo[0], lo[0]], format!("{paragraph}\n{indent}"))]
    } else if last {
        vec![(whole, String::new()), ([lc[1], lc[1]], format!("\n{indent}{paragraph}"))]
    } else {
        vec![(item_range, format!("{close}\n{indent}{paragraph}\n{indent}{open}"))]
    }
}

// MARK: - Enter

/// A new paragraph at a rendered position; returns the rendered caret in it.
fn split(s: &mut Session, pos: usize) -> Result<usize, Error> {
    let (i, rel) = s.locate(pos).ok_or(Error::OutOfRange)?;
    let b = s.block(i).clone();
    if is_pending(&b) {
        return Ok(pos);
    }
    match b.style {
        Style::Table => {
            let at = s.insertion_point(i, rel);
            let c = super::insert::table_row(s, &b, at)?;
            return Ok(s.rendered_at(c));
        }
        Style::Rule => return Err(Error::Unsupported("a new paragraph inside a horizontal rule")),
        Style::Code | Style::Raw => {
            let at = s.insertion_point(i, rel);
            let text = match s.kind() {
                Kind::Markdown => format!("\n{}", s.continuation(&b)),
                Kind::Html => "\n".to_owned(),
            };
            let (new, c) = apply_edits(s, vec![([at, at], text)], at, true);
            s.reparse(new, None);
            return Ok(s.rendered_at(c));
        }
        _ => {}
    }
    let marker_len = if b.marker { b.pieces[0].rendered[1] } else { 0 };
    let rel = rel.max(marker_len);
    let content_len = b.len() - marker_len;
    // Enter in an empty list item ends the list.
    if b.marker && content_len == 0 {
        let edits = unlist_edits(s, i);
        let at = b.content[0];
        let (new, c) = apply_edits(s, edits, at, false);
        s.reparse(new, None);
        return Ok(s.rendered_at(c));
    }
    let at_end = rel == b.len();
    let at_start = rel == marker_len;
    // Formatting open at the split point is closed before it and opened again after it.
    let mut point = if at_start { s.source_right(i, rel) } else { s.insertion_point(i, rel) };
    let mut inside: Vec<usize> = vec![];
    for (k, sp) in b.spans.iter().enumerate() {
        if sp.content[0] < rel && rel < sp.content[1] {
            inside.push(k);
        }
    }
    loop {
        let mut moved = false;
        for sp in &b.spans {
            if sp.content[0] == rel && sp.content[1] > rel && sp.open[1] == point {
                point = sp.open[0];
                moved = true;
            }
            if sp.content[1] == rel && sp.content[0] < rel && sp.close[0] == point {
                point = sp.close[1];
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    inside.sort_by_key(|&k| std::cmp::Reverse(b.spans[k].open[0]));
    let closers: String = inside.iter().map(|&k| s.slice(b.spans[k].close).to_owned()).collect();
    let openers: String = inside.iter().rev().map(|&k| s.slice(b.spans[k].open).to_owned()).collect();
    match s.kind() {
        Kind::Markdown => split_markdown(s, i, &b, point, at_start, at_end, &closers, &openers),
        Kind::Html => split_html(s, &b, point, at_end, &closers, &openers),
    }
}

fn next_marker(marker: &str) -> String {
    let trimmed = marker.trim_end();
    let spaces = &marker[trimmed.len()..];
    let digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return marker.to_owned();
    }
    let n: u64 = digits.parse().unwrap_or(0);
    let rest = &trimmed[digits.len()..];
    format!("{}{rest}{}", n + 1, if spaces.is_empty() { " " } else { spaces })
}

#[allow(clippy::too_many_arguments)]
fn split_markdown(s: &mut Session, i: usize, b: &Block, point: usize, at_start: bool, at_end: bool, closers: &str, openers: &str) -> Result<usize, Error> {
    let cont = s.continuation(b);
    let blank = blank_line(&cont);
    let (line, _) = s.line_prefix(b);
    let (item_prefix, separator) = if let Some(m) = b.syntax.list_marker {
        let before = s.slice([line, m[0]]).to_owned();
        let marker = s.slice(m).to_owned();
        let sep = if b.syntax.loose { format!("\n{blank}\n") } else { "\n".to_owned() };
        (Some((before, marker)), sep)
    } else {
        (None, format!("\n{blank}\n"))
    };
    let new_prefix = match &item_prefix {
        Some((before, marker)) => format!("{before}{}", next_marker(marker)),
        None => cont.clone(),
    };
    let quote = b.quote;
    let lists = b.lists.clone();
    if at_end {
        // Markdown has no empty paragraph: the new one waits until it is typed into.
        let at = b.syntax.own_close.map(|r| r[1]).unwrap_or(b.content[1]).max(b.content[1]);
        let mut lists = lists.clone();
        if let (Some(last), Some(_)) = (lists.last_mut(), &item_prefix) {
            last.number += 1;
        }
        let pending = Pending { block: i + 1, at, before: format!("{separator}{new_prefix}"), after: String::new(), quote, lists: if item_prefix.is_some() { lists } else { b.lists.clone() } };
        let source = s.source().to_owned();
        s.reparse(source, Some(pending));
        return Ok(s.starts()[i + 1] + s.block(i + 1).len());
    }
    if at_start {
        let at = b.syntax.list_marker.map(|m| m[0]).unwrap_or(b.syntax.own_open.map(|r| r[0]).unwrap_or(b.content[0]));
        let (before, after) = match &item_prefix {
            Some((before_marker, marker)) => (marker.clone(), format!("{separator}{before_marker}")),
            None => (String::new(), format!("{separator}{cont}")),
        };
        let pending = Pending { block: i, at, before, after, quote, lists };
        let source = s.source().to_owned();
        s.reparse(source, Some(pending));
        return Ok(s.starts()[i] + s.block(i).len());
    }
    let heading = match (b.syntax.own_open, b.syntax.own_close) {
        (Some(open), _) => s.slice(open).to_owned(),
        _ => String::new(),
    };
    let setext = if b.syntax.own_open.is_none() { b.syntax.own_close.map(|c| s.slice(c).to_owned()) } else { None };
    let text = match setext {
        Some(underline) => format!("{closers}{underline}{separator}{new_prefix}{openers}"),
        None => format!("{closers}{separator}{new_prefix}{heading}{openers}"),
    };
    let caret_in = point + u16_len(&text);
    let (new, _) = apply_edits(s, vec![([point, point], text)], point, false);
    s.reparse(new, None);
    Ok(s.rendered_at(caret_in))
}

fn split_html(s: &mut Session, b: &Block, point: usize, at_end: bool, closers: &str, openers: &str) -> Result<usize, Error> {
    let indent: String = {
        let ls = s.line_start(b.source[0]);
        let t = s.slice([ls, b.source[0]]);
        if t.chars().all(char::is_whitespace) { t.to_owned() } else { String::new() }
    };
    if b.syntax.tag.is_empty() || b.syntax.tag == "pending" {
        // Text directly inside a container: both parts become paragraphs.
        let edits = vec![
            ([b.content[0], b.content[0]], "<p>".to_owned()),
            ([point, point], format!("{closers}</p>\n{indent}<p>{openers}")),
            ([b.content[1], b.content[1]], "</p>".to_owned()),
        ];
        let caret_in = point + u16_len(&format!("{closers}</p>\n{indent}<p>{openers}")) + 3;
        let (new, _) = apply_edits(s, edits, point, false);
        s.reparse(new, None);
        return Ok(s.rendered_at(caret_in));
    }
    let open = s.slice(b.syntax.own_open.unwrap_or([0, 0])).to_owned();
    let close = s.slice(b.syntax.own_close.unwrap_or([0, 0])).to_owned();
    if at_end {
        let heading = b.style == Style::Heading;
        let (new_open, new_close) = if heading { ("<p>".to_owned(), "</p>".to_owned()) } else { (open.clone(), close.clone()) };
        let at = b.syntax.own_close.map(|c| c[1]).unwrap_or(b.content[1]);
        let text = format!("\n{indent}{new_open}{new_close}");
        let caret_in = at + 1 + u16_len(&indent) + u16_len(&new_open);
        let (new, _) = apply_edits(s, vec![([at, at], text)], at, false);
        s.reparse(new, None);
        return Ok(s.rendered_at(caret_in));
    }
    let text = format!("{closers}{close}\n{indent}{open}{openers}");
    let caret_in = point + u16_len(&text);
    let (new, _) = apply_edits(s, vec![([point, point], text)], point, false);
    s.reparse(new, None);
    Ok(s.rendered_at(caret_in))
}

// MARK: - Formatting

fn delimiters(kind: Kind, span: SpanKind) -> Result<(&'static str, &'static str), Error> {
    Ok(match (kind, span) {
        (Kind::Markdown, SpanKind::Strong) => ("**", "**"),
        (Kind::Markdown, SpanKind::Emphasis) => ("*", "*"),
        (Kind::Markdown, SpanKind::Strike) => ("~~", "~~"),
        (Kind::Markdown, SpanKind::Code) => ("`", "`"),
        (Kind::Markdown, _) => return Err(Error::Unsupported("this formatting in Markdown")),
        (Kind::Html, SpanKind::Strong) => ("<strong>", "</strong>"),
        (Kind::Html, SpanKind::Emphasis) => ("<em>", "</em>"),
        (Kind::Html, SpanKind::Underline) => ("<u>", "</u>"),
        (Kind::Html, SpanKind::Strike) => ("<s>", "</s>"),
        (Kind::Html, SpanKind::Code) => ("<code>", "</code>"),
        (Kind::Html, SpanKind::Superscript) => ("<sup>", "</sup>"),
        (Kind::Html, SpanKind::Subscript) => ("<sub>", "</sub>"),
        (Kind::Html, SpanKind::Mark) => ("<mark>", "</mark>"),
        (Kind::Html, _) => return Err(Error::Unsupported("this formatting")),
    })
}

/// Rendered ranges per block covered by `from..to` (relative to each block).
pub(super) fn ranges(s: &Session, from: usize, to: usize) -> Result<Vec<(usize, usize, usize)>, Error> {
    let (bi, ri) = s.locate(from).ok_or(Error::OutOfRange)?;
    let (bj, rj) = s.locate(to).ok_or(Error::OutOfRange)?;
    Ok((bi..=bj)
        .map(|k| (k, if k == bi { ri } else { 0 }, if k == bj { rj } else { s.block(k).len() }))
        .filter(|&(k, a, e)| e > a && !is_pending(s.block(k)))
        .collect())
}

fn word_at(s: &Session, pos: usize) -> Option<(usize, usize)> {
    let (i, rel) = s.locate(pos)?;
    let text: Vec<u16> = s.block(i).text.encode_utf16().collect();
    let string = String::from_utf16_lossy(&text);
    let mut at = 0;
    for (byte, word) in string.split_word_bound_indices() {
        let len = u16_len(word);
        let start = u16_len(&string[..byte]);
        let _ = at;
        at = start + len;
        if start <= rel && rel <= start + len && word.chars().any(char::is_alphanumeric) {
            return Some((s.starts()[i] + start, s.starts()[i] + start + len));
        }
    }
    None
}

fn covered(b: &Block, kind: SpanKind, k: usize) -> bool {
    b.spans.iter().any(|sp| sp.kind == kind && sp.content[0] <= k && k < sp.content[1])
}

fn toggle(s: &mut Session, kind: SpanKind, from: usize, to: usize) -> Result<(), Error> {
    let (from, to) = if from == to { word_at(s, from).ok_or(Error::Unsupported("formatting without a selection"))? } else { (from, to) };
    let (open_d, close_d) = delimiters(s.kind(), kind)?;
    let parts = ranges(s, from, to)?;
    let on = parts.iter().all(|&(i, a, e)| {
        let b = s.block(i);
        let text: Vec<u16> = b.text.encode_utf16().collect();
        (a..e).all(|k| {
            let ch = text[k];
            let generated = b.pieces.iter().any(|p| p.kind == PieceKind::Generated && p.rendered[0] <= k && k < p.rendered[1]);
            generated || ch == b' ' as u16 || ch == b'\t' as u16 || covered(b, kind, k)
        })
    });
    let mut edits: Edits = vec![];
    let md = s.kind() == Kind::Markdown;
    for &(i, a, e) in &parts {
        let b = s.block(i).clone();
        if matches!(b.style, Style::Rule | Style::Code | Style::Raw) {
            continue;
        }
        let text: Vec<u16> = b.text.encode_utf16().collect();
        let is_space = |k: usize| text.get(k).is_some_and(|&c| c == b' ' as u16 || c == b'\t' as u16 || c == 0x2028);
        if on {
            for sp in b.spans.iter().filter(|sp| sp.kind == kind && sp.content[1] > a && sp.content[0] < e) {
                let (c0, c1) = (sp.content[0], sp.content[1]);
                let (mut a2, mut e2) = (a.max(c0), e.min(c1));
                if a2 <= c0 && e2 >= c1 {
                    edits.push((sp.open, String::new()));
                    edits.push((sp.close, String::new()));
                    continue;
                }
                let original_open = s.slice(sp.open).to_owned();
                let original_close = s.slice(sp.close).to_owned();
                let (reopen, reclose) = if md && original_open.contains('_') { (open_d.to_owned(), close_d.to_owned()) } else { (original_open, original_close) };
                if a2 > c0 {
                    while md && a2 > c0 && is_space(a2 - 1) {
                        a2 -= 1;
                    }
                    let at = s.source_left(i, a2);
                    edits.push(([at, at], reclose.clone()));
                } else {
                    edits.push((sp.open, String::new()));
                }
                if e2 < c1 {
                    while md && e2 < c1 && is_space(e2) {
                        e2 += 1;
                    }
                    let at = s.source_right(i, e2);
                    edits.push(([at, at], reopen.clone()));
                } else {
                    edits.push((sp.close, String::new()));
                }
            }
        } else {
            // Wrap each run of text that has the same enclosing formatting, so delimiters nest properly.
            let enclosing = |k: usize| -> Vec<usize> {
                b.spans.iter().enumerate().filter(|(_, sp)| sp.content[0] <= k && k < sp.content[1] && sp.kind != kind).map(|(n, _)| n).collect()
            };
            let mut k = a;
            while k < e {
                let generated = |k: usize| b.pieces.iter().any(|p| p.kind == PieceKind::Generated && p.rendered[0] <= k && k < p.rendered[1]);
                if generated(k) {
                    k += 1;
                    continue;
                }
                let set = enclosing(k);
                let mut end = k + 1;
                while end < e && !generated(end) && enclosing(end) == set {
                    end += 1;
                }
                let (mut ra, mut rb) = (k, end);
                while ra < rb && is_space(ra) {
                    ra += 1;
                }
                while rb > ra && is_space(rb - 1) {
                    rb -= 1;
                }
                if rb > ra {
                    for sp in b.spans.iter().filter(|sp| sp.kind == kind && sp.content[0] >= ra && sp.content[1] <= rb) {
                        edits.push((sp.open, String::new()));
                        edits.push((sp.close, String::new()));
                    }
                    let open_at = s.source_right(i, ra);
                    let close_at = s.source_left(i, rb);
                    edits.push(([open_at, open_at], open_d.to_owned()));
                    edits.push(([close_at, close_at], close_d.to_owned()));
                }
                k = end;
            }
        }
    }
    if edits.is_empty() {
        return Err(Error::Unsupported("formatting here"));
    }
    let (new, _) = apply_edits(s, edits, 0, false);
    s.reparse(new, None);
    Ok(())
}

/// Blocks touched by a rendered range (the caret's block for an empty range).
fn touched(s: &Session, from: usize, to: usize) -> Result<Vec<usize>, Error> {
    let (bi, _) = s.locate(from).ok_or(Error::OutOfRange)?;
    let (bj, rj) = s.locate(to).ok_or(Error::OutOfRange)?;
    let bj = if bj > bi && rj == 0 { bj - 1 } else { bj };
    Ok((bi..=bj).filter(|&k| mergeable(s.block(k))).collect())
}

fn set_style(s: &mut Session, style: ParagraphStyle, level: u8, from: usize, to: usize) -> Result<(), Error> {
    let blocks = touched(s, from, to)?;
    if blocks.is_empty() {
        return Err(Error::Unsupported("a paragraph style here"));
    }
    let mut edits: Edits = vec![];
    for &i in &blocks {
        let b = s.block(i).clone();
        match s.kind() {
            Kind::Markdown => style_markdown(s, &b, style, level, &mut edits),
            Kind::Html => style_html(s, &b, style, level, &mut edits),
        }
    }
    let (new, _) = apply_edits(s, edits, 0, false);
    s.reparse(new, None);
    Ok(())
}

/// Line starts (after container prefixes) of a Markdown block's lines after the first.
fn soft_breaks(b: &Block) -> Vec<(Range, usize)> {
    let mut out = vec![];
    for (k, p) in b.pieces.iter().enumerate() {
        if p.kind == PieceKind::Atom && p.rendered[1] - p.rendered[0] == 1 {
            if let Some(next) = b.pieces[k + 1..].iter().find(|n| n.kind != PieceKind::Generated) {
                if next.source[0] > p.source[1] || p.source[1] - p.source[0] == 1 {
                    out.push((p.source, next.source[0]));
                }
            }
        }
    }
    out
}

fn style_markdown(s: &Session, b: &Block, style: ParagraphStyle, level: u8, edits: &mut Edits) {
    let lines_after_first: Vec<usize> = soft_breaks(b)
        .into_iter()
        .filter(|(r, _)| s.slice(*r).contains('\n'))
        .map(|(r, next)| {
            let line = s.line_start(next.max(r[1]));
            line
        })
        .collect();
    // Remove the heading syntax.
    if let Some(open) = b.syntax.own_open {
        edits.push((open, String::new()));
    }
    if let Some(close) = b.syntax.own_close {
        edits.push((close, String::new()));
    }
    let start = b.syntax.own_open.map(|r| r[0]).unwrap_or(b.content[0]);
    let quoted = b.quote > 0;
    let remove_quote = |edits: &mut Edits, line: usize| {
        let text: Vec<u16> = s.slice([line, s.line_end(line)]).encode_utf16().collect();
        if let Some(k) = text.iter().position(|&c| c == b'>' as u16) {
            if text[..k].iter().all(|&c| c == b' ' as u16) {
                let len = if text.get(k + 1) == Some(&(b' ' as u16)) { 2 } else { 1 };
                edits.push(([line + k, line + k + len], String::new()));
            }
        }
    };
    match style {
        ParagraphStyle::Heading => {
            if quoted {
                remove_quote(edits, s.line_start(start));
            }
            // A heading is one line: soft line breaks become spaces.
            for (r, next) in soft_breaks(b) {
                if s.slice(r).contains('\n') {
                    edits.push(([r[0], next], " ".to_owned()));
                }
            }
            edits.push(([start, start], format!("{} ", "#".repeat(level as usize))));
        }
        ParagraphStyle::Paragraph => {
            if quoted {
                remove_quote(edits, s.line_start(start));
                for line in &lines_after_first {
                    remove_quote(edits, *line);
                }
            }
        }
        ParagraphStyle::Quote => {
            if !quoted {
                edits.push(([start, start], "> ".to_owned()));
                for (r, next) in soft_breaks(b) {
                    if s.slice(r).contains('\n') {
                        edits.push(([next, next], "> ".to_owned()));
                    }
                }
            }
        }
    }
}

fn rename_tag(s: &Session, open: Range, close: Range, new: &str, edits: &mut Edits) {
    let open_text = s.slice(open);
    let name_len = open_text[1..].chars().take_while(|c| c.is_ascii_alphanumeric()).count();
    edits.push(([open[0] + 1, open[0] + 1 + name_len], new.to_owned()));
    if close[1] > close[0] {
        let close_text = s.slice(close);
        let name_len = close_text[2..].chars().take_while(|c| c.is_ascii_alphanumeric()).count();
        edits.push(([close[0] + 2, close[0] + 2 + name_len], new.to_owned()));
    } else {
        edits.push(([close[0], close[0]], format!("</{new}>")));
    }
}

fn style_html(s: &Session, b: &Block, style: ParagraphStyle, level: u8, edits: &mut Edits) {
    let target = match style {
        ParagraphStyle::Heading => format!("h{level}"),
        _ => "p".to_owned(),
    };
    let own = !b.syntax.tag.is_empty() && b.syntax.tag != "pending";
    let renamable = own && matches!(b.syntax.tag.as_str(), "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "div" | "blockquote" | "pre" | "address");
    if renamable {
        if b.syntax.tag != target && !(b.syntax.tag == "div" && target == "p") {
            rename_tag(s, b.syntax.own_open.unwrap(), b.syntax.own_close.unwrap(), &target, edits);
        }
    } else if own && b.syntax.tag == "li" {
        if style == ParagraphStyle::Heading {
            edits.push(([b.content[0], b.content[0]], format!("<{target}>")));
            edits.push(([b.content[1], b.content[1]], format!("</{target}>")));
        }
    } else if !own {
        edits.push(([b.content[0], b.content[0]], format!("<{target}>")));
        edits.push(([b.content[1], b.content[1]], format!("</{target}>")));
    }
    match style {
        ParagraphStyle::Quote if b.quote == 0 => {
            edits.push(([b.source[0], b.source[0]], "<blockquote>".to_owned()));
            edits.push(([b.source[1], b.source[1]], "</blockquote>".to_owned()));
        }
        ParagraphStyle::Paragraph | ParagraphStyle::Heading if b.quote > 0 => {
            if let Some((o, c)) = b.syntax.quote_element {
                edits.push((o, String::new()));
                edits.push((c, String::new()));
            }
        }
        _ => {}
    }
}

fn list(s: &mut Session, ordered: bool, from: usize, to: usize) -> Result<(), Error> {
    let blocks = touched(s, from, to)?;
    if blocks.is_empty() {
        return Err(Error::Unsupported("a list here"));
    }
    let all_same = blocks.iter().all(|&i| {
        let b = s.block(i);
        b.lists.last().is_some_and(|l| l.ordered == ordered) && (b.marker || b.syntax.item.is_some())
    });
    if all_same {
        // Off: one item at a time (block indices stay valid: each item stays one paragraph).
        for &i in blocks.iter().rev() {
            let edits = unlist_edits(s, i);
            let (new, _) = apply_edits(s, edits, 0, false);
            s.reparse(new, None);
        }
        return Ok(());
    }
    let mut edits: Edits = vec![];
    match s.kind() {
        Kind::Markdown => {
            let mut number = 1;
            for &i in &blocks {
                let b = s.block(i).clone();
                let marker = if ordered { format!("{number}. ") } else { "- ".to_owned() };
                number += 1;
                if let Some(m) = b.syntax.list_marker {
                    edits.push((m, marker));
                } else if b.lists.is_empty() {
                    let at = b.syntax.own_open.map(|r| r[0]).unwrap_or(b.content[0]);
                    edits.push(([at, at], marker));
                }
            }
        }
        Kind::Html => {
            let tag = if ordered { "ol" } else { "ul" };
            let mut lists_done: Vec<Range> = vec![];
            let mut wrap: Vec<usize> = vec![];
            for &i in &blocks {
                let b = s.block(i).clone();
                if let Some((lo, lc)) = b.syntax.list_element {
                    if b.syntax.item.is_some() && !lists_done.contains(&lo) {
                        lists_done.push(lo);
                        rename_tag(s, lo, lc, tag, &mut edits);
                    }
                } else {
                    wrap.push(i);
                }
            }
            if let (Some(&first), Some(&last)) = (wrap.first(), wrap.last()) {
                let indent = {
                    let b = s.block(first);
                    let ls = s.line_start(b.source[0]);
                    let t = s.slice([ls, b.source[0]]);
                    if t.chars().all(char::is_whitespace) { t.to_owned() } else { String::new() }
                };
                for &i in &wrap {
                    let b = s.block(i).clone();
                    let content = s.slice(b.content).to_owned();
                    edits.push((b.source, format!("<li>{content}</li>")));
                }
                let (a, z) = (s.block(first).source[0], s.block(last).source[1]);
                edits.push(([a, a], format!("<{tag}>\n{indent}")));
                edits.push(([z, z], format!("\n{indent}</{tag}>")));
            }
        }
    }
    if edits.is_empty() {
        return Err(Error::Unsupported("a list here"));
    }
    let (new, _) = apply_edits(s, edits, 0, false);
    s.reparse(new, None);
    Ok(())
}

// MARK: - Replace all

fn replace_all(s: &mut Session, find: &str, with: &str, match_case: bool) -> Result<usize, Error> {
    if find.is_empty() {
        return Ok(0);
    }
    let needle: Vec<u16> = if match_case { find.encode_utf16().collect() } else { find.to_lowercase().encode_utf16().collect() };
    let text = s.text();
    let hay: Vec<u16> = if match_case { text.encode_utf16().collect() } else {
        let lower = text.to_lowercase();
        if u16_len(&lower) == u16_len(&text) { lower.encode_utf16().collect() } else { text.encode_utf16().collect() }
    };
    let mut matches = vec![];
    let mut k = 0;
    while k + needle.len() <= hay.len() {
        if hay[k..k + needle.len()] == needle[..] {
            matches.push(k);
            k += needle.len();
        } else {
            k += 1;
        }
    }
    for &m in matches.iter().rev() {
        replace(s, m, m + needle.len(), with)?;
    }
    Ok(matches.len())
}
