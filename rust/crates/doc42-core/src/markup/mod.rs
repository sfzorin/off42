//! Markdown and HTML edited as their own text.
//!
//! The file text is the document. Parsing gives the formatted view as blocks of rendered text, and every rendered
//! character knows the exact source range it comes from (`Piece`). Inline formatting knows its delimiters (`Span`).
//! An edit in the formatted view becomes an edit of the source at those positions, after which the text is parsed
//! again. Saving writes the source, so nothing the user did not touch can change.
//!
//! All positions are UTF-16 code units, as in AppKit, Win32 and JavaScript strings. Rendered positions address the
//! formatted text: the blocks' `text` joined with one `\n` between blocks.
mod edit;
mod html;
mod insert;
mod markdown;
#[cfg(feature = "mac-bridge")]
mod mac_bridge;

pub use edit::Command;
use serde::{Deserialize, Serialize};

pub type Range = [usize; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Markdown,
    Html,
}

impl Kind {
    /// The markup kind for a file name extension, if it is one.
    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "md" | "markdown" | "mdown" | "mkd" => Some(Self::Markdown),
            "html" | "htm" | "xhtml" => Some(Self::Html),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    Paragraph,
    Heading,
    Code,
    Rule,
    Raw,
    Table,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PieceKind {
    /// Rendered characters equal to the source characters, one for one.
    Text,
    /// One indivisible rendering of a source range (entity, escape, line break, picture, collapsed spaces).
    Atom,
    /// Rendered only (list marker, table cell separator); `source` is an anchor of length zero or the marker.
    Generated,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Piece {
    pub kind: PieceKind,
    /// Relative to the block's rendered start.
    pub rendered: Range,
    pub source: Range,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub src: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpanKind {
    Strong,
    Emphasis,
    Strike,
    Underline,
    Code,
    Link,
    Superscript,
    Subscript,
    Mark,
    Other,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Span {
    pub kind: SpanKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
    /// Source of the opening and closing delimiter or tag (a closing tag may be missing: length zero).
    pub open: Range,
    pub close: Range,
    /// Rendered content, relative to the block.
    pub content: Range,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListLevel {
    pub ordered: bool,
    pub number: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    pub row: usize,
    pub column: usize,
    pub header: bool,
    pub rendered: Range,
}

/// A Markdown task list item (see [`Session::tasks`]). Positions are UTF-16 code units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub block: usize,
    /// Position of the box in the formatted text.
    pub rendered: usize,
    /// The `[ ]` or `[x]` marker in the source.
    pub source: Range,
    pub checked: bool,
}

/// One paragraph of the formatted view (a table is one block of cells).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub style: Style,
    #[serde(skip_serializing_if = "is_zero")]
    pub level: u8,
    #[serde(skip_serializing_if = "is_zero")]
    pub quote: u8,
    /// Enclosing lists, outermost first; the last one numbers this item.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lists: Vec<ListLevel>,
    /// The block shows its list item's marker (first paragraph of the item).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub marker: bool,
    pub source: Range,
    pub content: Range,
    pub text: String,
    pub pieces: Vec<Piece>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<Span>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<Cell>,
    #[serde(skip)]
    pub(crate) syntax: Syntax,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

/// What edits need to know about a block's own markup.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Syntax {
    /// Markdown: the block's own leading syntax ("## "); HTML: the element's start tag.
    pub own_open: Option<Range>,
    /// Markdown: setext underline or closing hashes; HTML: the element's end tag (length zero when implied).
    pub own_close: Option<Range>,
    /// HTML element name of the block (empty for text directly inside a container).
    pub tag: String,
    /// Markdown: the list marker of the item's first paragraph ("- ", "2. ").
    pub list_marker: Option<Range>,
    /// Markdown: the list is loose (paragraphs separated by blank lines).
    pub loose: bool,
    /// HTML: the enclosing list element (start tag, end tag) and item element.
    pub list_element: Option<(Range, Range)>,
    pub item: Option<(Range, Range)>,
    /// HTML: enclosing blockquote (start tag, end tag) when the block is its only child.
    pub quote_element: Option<(Range, Range)>,
}

impl Block {
    pub fn len(&self) -> usize {
        u16_len(&self.text)
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn shifted(&self, delta: isize) -> Block {
        let s = |r: Range| [(r[0] as isize + delta) as usize, (r[1] as isize + delta) as usize];
        let mut b = self.clone();
        b.source = s(b.source);
        b.content = s(b.content);
        for p in &mut b.pieces {
            p.source = s(p.source);
        }
        for sp in &mut b.spans {
            sp.open = s(sp.open);
            sp.close = s(sp.close);
        }
        let so = |r: &mut Option<Range>| {
            if let Some(v) = r {
                *v = s(*v)
            }
        };
        so(&mut b.syntax.own_open);
        so(&mut b.syntax.own_close);
        so(&mut b.syntax.list_marker);
        for pair in [&mut b.syntax.list_element, &mut b.syntax.item, &mut b.syntax.quote_element] {
            if let Some((a, c)) = pair {
                *a = s(*a);
                *c = s(*c);
            }
        }
        b
    }
}

pub(crate) fn u16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Byte ↔ UTF-16 offsets of a text.
pub(crate) struct Index {
    to_u16: Vec<usize>,
    to_byte: Vec<usize>,
}

impl Index {
    pub fn new(s: &str) -> Self {
        let mut to_u16 = vec![0; s.len() + 1];
        let mut to_byte = Vec::with_capacity(s.len() + 1);
        let mut u = 0;
        for (b, ch) in s.char_indices() {
            for k in 0..ch.len_utf8() {
                to_u16[b + k] = u;
            }
            for _ in 0..ch.len_utf16() {
                to_byte.push(b);
            }
            u += ch.len_utf16();
        }
        to_u16[s.len()] = u;
        to_byte.push(s.len());
        Index { to_u16, to_byte }
    }

    pub fn u16(&self, byte: usize) -> usize {
        self.to_u16[byte.min(self.to_u16.len() - 1)]
    }

    pub fn byte(&self, u: usize) -> usize {
        self.to_byte[u.min(self.to_byte.len() - 1)]
    }

    pub fn range(&self, r: std::ops::Range<usize>) -> Range {
        [self.u16(r.start), self.u16(r.end)]
    }
}

/// A source replacement and how the formatted view changed: blocks `first..first + removed` were replaced by `blocks`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    /// Source range replaced (old coordinates), the text it had and the new text.
    pub from: usize,
    pub to: usize,
    pub old: String,
    pub text: String,
    /// Rendered caret after the change.
    pub caret: usize,
    pub first: usize,
    pub removed: usize,
    pub blocks: Vec<Block>,
    /// Replacements made by `replaceAll`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The command cannot be expressed here (for example Enter inside a table cell).
    Unsupported(&'static str),
    OutOfRange,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unsupported(what) => write!(f, "not available here: {what}"),
            Error::OutOfRange => write!(f, "position outside the text"),
        }
    }
}

impl std::error::Error for Error {}

/// An open markup file: its text and the formatted view parsed from it.
pub struct Session {
    kind: Kind,
    source: String,
    index: Index,
    blocks: Vec<Block>,
    starts: Vec<usize>,
    /// Markdown cannot hold an empty paragraph: after Enter the new empty one exists only here until typed into.
    pending: Option<edit::Pending>,
}

impl Session {
    pub fn new(kind: Kind, source: &str) -> Self {
        let mut s = Session { kind, source: source.to_owned(), index: Index::new(source), blocks: vec![], starts: vec![], pending: None };
        s.blocks = s.parse_source();
        s.reindex();
        s
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// Blocks of the formatted view, including a pending empty paragraph.
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The formatted text: block texts joined by `\n`.
    pub fn text(&self) -> String {
        self.blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    /// Rendered start of each block.
    pub fn starts(&self) -> &[usize] {
        &self.starts
    }

    fn parse_source(&self) -> Vec<Block> {
        let mut blocks = match self.kind {
            Kind::Markdown => markdown::parse(&self.source, &self.index),
            Kind::Html => html::parse(&self.source, &self.index),
        };
        if let Some(p) = &self.pending {
            blocks.insert(p.block.min(blocks.len()), edit::pending_block(p));
        }
        blocks
    }

    fn reindex(&mut self) {
        self.starts.clear();
        let mut at = 0;
        for b in &self.blocks {
            self.starts.push(at);
            at += b.len() + 1;
        }
    }

    pub fn apply(&mut self, command: &Command) -> Result<Change, Error> {
        edit::apply(self, command)
    }

    /// Task list items of a Markdown file (`- [ ] ...`, `- [x] ...`), in order: the block, the rendered position of
    /// the box (☐ or ☑ in the formatted text) and the source range of the `[ ]` marker.
    pub fn tasks(&self) -> Vec<Task> {
        if self.kind != Kind::Markdown {
            return Vec::new();
        }
        let mut found = Vec::new();
        for (index, block) in self.blocks.iter().enumerate() {
            let units: Vec<u16> = block.text.encode_utf16().collect();
            for piece in block.pieces.iter().filter(|p| p.kind == PieceKind::Atom) {
                let rendered = units.get(piece.rendered[0]).copied();
                let marker = self.source.get(self.index.byte(piece.source[0])..self.index.byte(piece.source[1])).unwrap_or("");
                let checked = match (rendered, marker) {
                    (Some(0x2610), "[ ]") => false,
                    (Some(0x2611), "[x]" | "[X]") => true,
                    _ => continue,
                };
                let at = self.starts.get(index).copied().unwrap_or(0) + piece.rendered[0];
                found.push(Task { block: index, rendered: at, source: piece.source, checked });
            }
        }
        found
    }

    /// Ticks or clears task `index` of [`Session::tasks`] (toggles it without `checked`) by rewriting its marker to
    /// `[x]` or `[ ]` as one source edit; nothing else in the file changes.
    pub fn set_task(&mut self, index: usize, checked: Option<bool>) -> Result<Change, Error> {
        let task = self.tasks().into_iter().nth(index).ok_or(Error::OutOfRange)?;
        let next = checked.unwrap_or(!task.checked);
        let mark = if next { "x" } else { " " };
        self.apply(&Command::Source { from: task.source[0] + 1, to: task.source[0] + 2, text: mark.into() })
    }

    /// Replace the source text and parse again.
    pub(crate) fn reparse(&mut self, new: String, pending: Option<edit::Pending>) {
        self.source = new;
        self.index = Index::new(&self.source);
        self.pending = pending;
        self.blocks = self.parse_source();
        self.reindex();
    }

    /// How the source and the formatted view changed since `old_source` / `old_blocks`.
    pub(crate) fn diff(&self, old_source: &str, old_blocks: &[Block], caret_source: Option<usize>, caret: Option<usize>) -> Change {
        let a: Vec<u16> = old_source.encode_utf16().collect();
        let b: Vec<u16> = self.source.encode_utf16().collect();
        let mut prefix = 0;
        while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
            prefix += 1;
        }
        let mut suffix = 0;
        while suffix < a.len() - prefix && suffix < b.len() - prefix && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix] {
            suffix += 1;
        }
        let delta = b.len() as isize - a.len() as isize;
        let new_blocks = &self.blocks;
        let mut first = 0;
        while first < old_blocks.len() && first < new_blocks.len() && old_blocks[first] == new_blocks[first] {
            first += 1;
        }
        let mut tail = 0;
        while tail < old_blocks.len() - first
            && tail < new_blocks.len() - first
            && old_blocks[old_blocks.len() - 1 - tail].shifted(delta) == new_blocks[new_blocks.len() - 1 - tail]
        {
            tail += 1;
        }
        let caret = caret.or_else(|| caret_source.map(|p| self.rendered_at(p))).unwrap_or(0);
        Change {
            from: prefix,
            to: a.len() - suffix,
            old: String::from_utf16_lossy(&a[prefix..a.len() - suffix]),
            text: String::from_utf16_lossy(&b[prefix..b.len() - suffix]),
            caret,
            first,
            removed: old_blocks.len() - first - tail,
            blocks: new_blocks[first..new_blocks.len() - tail].to_vec(),
            count: None,
        }
    }

    pub(crate) fn pending(&self) -> Option<&edit::Pending> {
        self.pending.as_ref()
    }

    /// Source text of a range.
    pub(crate) fn slice(&self, r: Range) -> &str {
        &self.source[self.index.byte(r[0])..self.index.byte(r[1].max(r[0]))]
    }

    pub(crate) fn len16(&self) -> usize {
        self.index.u16(self.source.len())
    }

    pub(crate) fn char_before(&self, pos: usize) -> Option<char> {
        self.source[..self.index.byte(pos)].chars().next_back()
    }

    pub(crate) fn char_after(&self, pos: usize) -> Option<char> {
        self.source[self.index.byte(pos)..].chars().next()
    }

    /// Start of the line holding a source position.
    pub(crate) fn line_start(&self, pos: usize) -> usize {
        let b = self.index.byte(pos);
        self.source[..b].rfind('\n').map(|k| self.index.u16(k + 1)).unwrap_or(0)
    }

    /// End of the line holding a source position (before its line break).
    pub(crate) fn line_end(&self, pos: usize) -> usize {
        let b = self.index.byte(pos);
        self.source[b..].find('\n').map(|k| self.index.u16(b + k)).unwrap_or_else(|| self.len16())
    }

    /// The block holding a rendered position and the position inside it (a block's end belongs to the block).
    pub(crate) fn locate(&self, pos: usize) -> Option<(usize, usize)> {
        if self.blocks.is_empty() {
            return None;
        }
        let i = match self.starts.binary_search(&pos) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let rel = pos.checked_sub(self.starts[i])?;
        if rel > self.blocks[i].len() {
            return None;
        }
        Some((i, rel))
    }

    /// Rendered position of a source position (caret placement after an edit). A position inside markup goes to the
    /// next rendered character of the same block; one between blocks goes to the end of the previous block.
    pub fn rendered_at(&self, pos: usize) -> usize {
        let mut previous_end = 0;
        for (i, b) in self.blocks.iter().enumerate() {
            let start = self.starts[i];
            let mut first_piece = true;
            for p in b.pieces.iter().filter(|p| p.kind != PieceKind::Generated) {
                if pos >= p.source[0] && pos <= p.source[1] {
                    return start
                        + match p.kind {
                            PieceKind::Text => p.rendered[0] + (pos - p.source[0]),
                            _ if pos == p.source[0] => p.rendered[0],
                            _ => p.rendered[1],
                        };
                }
                if p.source[0] > pos {
                    if !first_piece || pos >= b.source[0] {
                        return start + p.rendered[0];
                    }
                    return previous_end;
                }
                previous_end = start + p.rendered[1];
                first_piece = false;
            }
            if b.pieces.iter().all(|p| p.kind == PieceKind::Generated) && pos >= b.source[0] && pos <= b.source[1].max(b.content[1]) {
                return start + b.len();
            }
            if first_piece && b.source[0] > pos {
                return if i == 0 { start } else { previous_end };
            }
            if !first_piece {
                previous_end = previous_end.max(start + b.len());
            }
        }
        previous_end
    }
}

// MARK: - Files

/// How a text file was encoded, so that saving writes it back the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextEncoding {
    Utf8 { bom: bool },
    Utf16Le,
    Utf16Be,
    Windows1251,
}

/// Decode a text file: UTF-8 (with or without BOM), UTF-16 with BOM, else Windows-1251.
pub fn decode(bytes: &[u8]) -> (String, TextEncoding) {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (String::from_utf8_lossy(rest).into_owned(), TextEncoding::Utf8 { bom: true });
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (text, _) = encoding_rs::UTF_16LE.decode_without_bom_handling(&bytes[2..]);
        return (text.into_owned(), TextEncoding::Utf16Le);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (text, _) = encoding_rs::UTF_16BE.decode_without_bom_handling(&bytes[2..]);
        return (text.into_owned(), TextEncoding::Utf16Be);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_owned(), TextEncoding::Utf8 { bom: false }),
        Err(_) => {
            let (text, _, _) = encoding_rs::WINDOWS_1251.decode(bytes);
            (text.into_owned(), TextEncoding::Windows1251)
        }
    }
}

/// Encode text the way it was read; characters a legacy encoding cannot hold switch the file to UTF-8.
pub fn encode(text: &str, encoding: TextEncoding) -> Vec<u8> {
    match encoding {
        TextEncoding::Utf8 { bom } => {
            let mut out = if bom { vec![0xEF, 0xBB, 0xBF] } else { vec![] };
            out.extend_from_slice(text.as_bytes());
            out
        }
        TextEncoding::Utf16Le => [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(|u| u.to_le_bytes())).collect(),
        TextEncoding::Utf16Be => [0xFE, 0xFF].into_iter().chain(text.encode_utf16().flat_map(|u| u.to_be_bytes())).collect(),
        TextEncoding::Windows1251 => {
            let (bytes, _, unmappable) = encoding_rs::WINDOWS_1251.encode(text);
            if unmappable {
                text.as_bytes().to_vec()
            } else {
                bytes.into_owned()
            }
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod insert_tests;
