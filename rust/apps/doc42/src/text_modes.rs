//! Markdown/HTML edited as their own text, and plain-text/source files (the Mac's MarkupCore/CodeEditor).
//!
//! `MarkupDoc` holds a doc42-core markup `Session`: the formatted view is its blocks, every edit is a markup command
//! and saving writes the session source with the file's encoding. `TextDoc` holds a text file decoded by
//! `source::TextFile`. Both keep Undo/Redo as source replacements (typing runs coalesce into one step) and give the
//! hosts the views they draw: blocks for the egui formatted view, an RTF projection whose plain text equals the
//! rendered text one for one for the Win32 rich editor, and the editor text with colouring for the text editor.
use doc42_core::markup::{self, Block, Change, Command, Kind, PieceKind, Session, SpanKind};
use doc42_core::source::{self, FileMeta, Language, TextFile, TokenKind};
use std::path::{Path, PathBuf};
use suite42_app::{SourceKey, SourceToken};

pub(crate) fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

/// UTF-8 byte offset of a UTF-16 offset (clamped; inside a surrogate pair goes to the pair's start).
pub(crate) fn byte_at(s: &str, u: usize) -> usize {
    let mut units = 0;
    for (b, ch) in s.char_indices() {
        if units + ch.len_utf16() > u {
            return b;
        }
        units += ch.len_utf16();
    }
    s.len()
}

/// The smallest replacement turning `old` into `new`: UTF-16 `from..to` of `old` and the new text.
pub(crate) fn diff(old: &str, new: &str) -> Option<(usize, usize, String)> {
    if old == new {
        return None;
    }
    let prefix: usize = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
    let (a, b) = (&old[prefix..], &new[prefix..]);
    let suffix: usize = a.chars().rev().zip(b.chars().rev()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    let suffix = suffix.min(a.len()).min(b.len());
    let from = len16(&old[..prefix]);
    Some((from, from + len16(&a[..a.len() - suffix]), b[..b.len() - suffix].to_owned()))
}

/// One Undo step: UTF-16 `from`, the text that was there and the text that replaced it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Step {
    pub from: usize,
    pub old: String,
    pub text: String,
    pub typing: bool,
}

#[derive(Default)]
pub(crate) struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    coalesce: bool,
    /// Bumped by every change of the text (record, Undo, Redo): keys caches of laid-out pages.
    pub revision: u64,
}

impl History {
    fn record(&mut self, step: Step) {
        self.revision += 1;
        self.redo.clear();
        let typing = step.typing;
        if typing && self.coalesce {
            if let Some(last) = self.undo.last_mut() {
                let insert = last.old.is_empty() && step.old.is_empty() && !step.text.contains('\n') && step.from == last.from + len16(&last.text);
                let backspace = last.text.is_empty() && step.text.is_empty() && step.from + len16(&step.old) == last.from;
                let forward = last.text.is_empty() && step.text.is_empty() && step.from == last.from;
                if insert {
                    last.text.push_str(&step.text);
                    return;
                } else if backspace {
                    last.from = step.from;
                    last.old.insert_str(0, &step.old);
                    return;
                } else if forward {
                    last.old.push_str(&step.old);
                    return;
                }
            }
        }
        self.undo.push(step);
        self.coalesce = typing;
    }
    /// The next typing starts a new step (a command, a caret jump, a view switch).
    pub(crate) fn break_run(&mut self) {
        self.coalesce = false;
    }
    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

/// Text with one replacement applied (UTF-16 positions).
fn splice(text: &str, from: usize, to: usize, with: &str) -> String {
    let (a, b) = (byte_at(text, from), byte_at(text, to.max(from)));
    format!("{}{}{}", &text[..a], with, &text[b..])
}

/// Line ("Line n, Column n") of a UTF-16 position.
pub(crate) fn line_column(text: &str, at: usize) -> (usize, usize) {
    let b = byte_at(text, at);
    let before = &text[..b];
    let line = before.matches('\n').count() + 1;
    let start = before.rfind('\n').map_or(0, |k| k + 1);
    (line, len16(&before[start..]) + 1)
}

/// UTF-16 start of a 1-based line.
pub(crate) fn line_start(text: &str, line: usize) -> usize {
    if line <= 1 {
        return 0;
    }
    let mut seen = 1;
    for (b, ch) in text.char_indices() {
        if ch == '\n' {
            seen += 1;
            if seen == line {
                return len16(&text[..b + 1]);
            }
        }
    }
    len16(text)
}

/// Line breaks of a file as the text editor shows them: CRLF and lone CR are one "\n" each, so every line break
/// is one UTF-16 unit in the editor (and one CR in the Windows editor's projection) whatever the file holds. Mixed
/// and classic-Mac files keep their own breaks in the file; text typed in the editor gets the file's usual break.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LineMap {
    /// Editor positions of the breaks that are CRLF in the file (two units there, one in the editor).
    crlf: Vec<usize>,
    /// The break typed text gets: the file's most frequent one ("\n" when none or tied).
    pub newline: &'static str,
}

impl LineMap {
    /// The editor text of `raw` and the map back to it; `None` when the file has no CR (nothing to map).
    pub(crate) fn of(raw: &str) -> Option<(String, LineMap)> {
        if !raw.contains('\r') {
            return None;
        }
        let mut text = String::with_capacity(raw.len());
        let mut crlf = Vec::new();
        let (mut lf, mut cr, mut at) = (0usize, 0usize, 0usize);
        let mut chars = raw.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\r' if chars.peek() == Some(&'\n') => {
                    chars.next();
                    crlf.push(at);
                    text.push('\n');
                }
                '\r' => {
                    cr += 1;
                    text.push('\n');
                }
                '\n' => {
                    lf += 1;
                    text.push('\n');
                }
                c => text.push(c),
            }
            at += if c == '\r' || c == '\n' { 1 } else { c.len_utf16() };
        }
        let newline = if crlf.len() > lf.max(cr) {
            "\r\n"
        } else if cr > lf.max(crlf.len()) {
            "\r"
        } else {
            "\n"
        };
        Some((text, LineMap { crlf, newline }))
    }
    /// File position of an editor position.
    pub(crate) fn raw(&self, editor: usize) -> usize {
        editor + self.crlf.partition_point(|&p| p < editor)
    }
    /// Editor position of a file position (inside a CRLF: the break's start).
    pub(crate) fn editor(&self, raw: usize) -> usize {
        // Break k starts at file position crlf[k] + k; every break whose second unit is at or before `raw` is one
        // unit shorter in the editor.
        let mut lo = 0;
        let mut hi = self.crlf.len();
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.crlf[mid] + mid < raw {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        raw - lo
    }
    /// An editor replacement as a replacement of the file text: its range there and the text with the file's break.
    pub(crate) fn edit(&self, from: usize, to: usize, text: &str) -> (usize, usize, String) {
        let text = if self.newline == "\n" { text.to_owned() } else { text.replace('\n', self.newline) };
        (self.raw(from), self.raw(to), text)
    }
}

fn apply_key(text: &str, key: SourceKey, sel: (usize, usize), language: &Language, indent: &str) -> Option<source::Edit> {
    let range = [sel.0.min(sel.1), sel.0.max(sel.1)];
    Some(match key {
        SourceKey::Newline => source::newline(text, range, language, indent),
        SourceKey::Tab => source::tab(text, range, indent),
        SourceKey::ShiftRight => source::shift_lines(text, range, true, indent),
        SourceKey::ShiftLeft => source::shift_lines(text, range, false, indent),
        SourceKey::ToggleComment => source::toggle_comment(text, range, language)?,
    })
}

pub(crate) fn tokens(language: &Language, text: &str) -> Vec<SourceToken> {
    source::tokens(language, text)
        .into_iter()
        .map(|t| SourceToken { start: t.byte_start, end: t.byte_end, kind: t.kind as u8 })
        .collect()
}

/// Replace all search matches in `text` as one replacement (UTF-16 range of the old text and its new text).
pub(crate) fn replace_matches(
    text: &str,
    search: &suite42_core::text_search::Search,
    with: &str,
) -> Result<(usize, Option<String>), String> {
    let mut budget = suite42_core::text_search::Budget::default();
    let found = search.replacements(text, with, &mut budget).map_err(|e| e.to_string())?;
    if found.is_empty() {
        return Ok((0, None));
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for r in &found {
        out.push_str(&text[at..r.range.start]);
        out.push_str(&r.text);
        at = r.range.end;
    }
    out.push_str(&text[at..]);
    Ok((found.len(), Some(out)))
}

// MARK: - Markdown and HTML

pub(crate) struct MarkupDoc {
    pub session: Session,
    pub meta: FileMeta,
    pub folder: Option<PathBuf>,
    /// The file name's own extension ("md", "markdown", "htm").
    pub file_extension: &'static str,
    /// The Markup view (the source in the text editor) is shown instead of the formatted view.
    pub markup_view: bool,
    pub history: History,
    saved: String,
    /// Formatted view: rendered UTF-16 selection; Markup view: editor selection.
    pub selection: (usize, usize),
    pub requested: Option<(usize, usize)>,
    /// The source and Undo depth when the Markup view was shown (its edits fold into one step on leaving).
    view_base: Option<(String, usize)>,
    /// How the formatted view goes into the Windows rich editor (adjusted to what the editor reports back).
    pub native: NativeOptions,
    pictures: std::cell::RefCell<std::collections::HashMap<String, Option<std::rc::Rc<RtfPicture>>>>,
}

impl MarkupDoc {
    pub(crate) fn open(bytes: &[u8], kind: Kind, folder: Option<PathBuf>, extension: &str) -> Self {
        let file = TextFile::open_raw(bytes);
        MarkupDoc {
            session: Session::new(kind, &file.text),
            meta: file.meta,
            folder,
            file_extension: crate::modes::intern(extension),
            markup_view: false,
            history: History::default(),
            saved: file.text,
            selection: (0, 0),
            requested: None,
            view_base: None,
            native: NativeOptions::default(),
            pictures: Default::default(),
        }
    }
    pub(crate) fn kind(&self) -> Kind {
        self.session.kind()
    }
    pub(crate) fn extension(&self) -> &'static str {
        match self.kind() {
            Kind::Markdown => "md",
            Kind::Html => "html",
        }
    }
    pub(crate) fn language(&self) -> &'static Language {
        Language::named(match self.kind() {
            Kind::Markdown => "markdown",
            Kind::Html => "html",
        })
    }
    pub(crate) fn bytes(&self) -> Vec<u8> {
        source::save(self.session.source(), &self.meta)
    }
    pub(crate) fn dirty(&self) -> bool {
        self.session.source() != self.saved
    }
    pub(crate) fn mark_saved(&mut self, source: String) {
        self.saved = source;
    }

    /// Run a markup command as one Undo step (typing runs coalesce).
    pub(crate) fn apply(&mut self, command: &Command, typing: bool) -> Result<Change, String> {
        if !typing {
            self.history.break_run();
        }
        let change = self.session.apply(command).map_err(|e| e.to_string())?;
        if change.old != change.text {
            self.history.record(Step { from: change.from, old: change.old.clone(), text: change.text.clone(), typing });
        }
        if !self.markup_view {
            self.selection = (change.caret, change.caret);
        }
        Ok(change)
    }

    pub(crate) fn undo(&mut self) -> Result<(), String> {
        let Some(step) = self.history.undo.pop() else { return Ok(()) };
        self.history.break_run();
        self.history.revision += 1;
        let to = step.from + len16(&step.text);
        self.session.apply(&Command::Source { from: step.from, to, text: step.old.clone() }).map_err(|e| e.to_string())?;
        self.after_history(step.from + len16(&step.old));
        self.history.redo.push(step);
        // Undone below the point where the Markup view opened: later view edits fold against this source.
        if self.view_base.as_ref().is_some_and(|(_, len)| self.history.undo.len() < *len) {
            self.view_base = Some((self.session.source().to_owned(), self.history.undo.len()));
        }
        Ok(())
    }

    pub(crate) fn redo(&mut self) -> Result<(), String> {
        let Some(step) = self.history.redo.pop() else { return Ok(()) };
        self.history.break_run();
        self.history.revision += 1;
        let to = step.from + len16(&step.old);
        self.session.apply(&Command::Source { from: step.from, to, text: step.text.clone() }).map_err(|e| e.to_string())?;
        self.after_history(step.from + len16(&step.text));
        self.history.undo.push(step);
        Ok(())
    }

    fn after_history(&mut self, source_end: usize) {
        let at = if self.markup_view { self.editor_position(source_end) } else { self.session.rendered_at(source_end) };
        self.selection = (at, at);
        self.requested = Some((at, at));
    }

    /// The Markup view shows every line break as "\n" (CRLF files with LF; mixed and lone-CR breaks too) and maps
    /// edits back to the file's own breaks.
    pub(crate) fn editor_text(&self) -> String {
        LineMap::of(self.session.source()).map_or_else(|| self.session.source().to_owned(), |v| v.0)
    }
    fn editor_position(&self, source_pos: usize) -> usize {
        LineMap::of(self.session.source()).map_or(source_pos, |v| v.1.editor(source_pos))
    }
    /// A Markup view edit: the editor's whole text, applied as a source replacement.
    pub(crate) fn set_editor_text(&mut self, text: &str, typing: bool) -> Result<(), String> {
        let view = LineMap::of(self.session.source());
        let editor = view.as_ref().map_or(self.session.source(), |v| v.0.as_str());
        let Some((from, to, with)) = diff(editor, text) else { return Ok(()) };
        let (from, to, text) = match &view {
            Some((_, map)) => map.edit(from, to, &with),
            None => (from, to, with),
        };
        self.apply(&Command::Source { from, to, text }, typing).map(|_| ())
    }

    /// Show or hide the Markup view. Edits made in it become one Undo step when it is left (and when the file is
    /// saved while it is shown), as one `source` command.
    pub(crate) fn show_markup(&mut self, show: bool) {
        if show == self.markup_view {
            return;
        }
        self.history.break_run();
        if show {
            self.markup_view = true;
            self.view_base = Some((self.session.source().to_owned(), self.history.undo.len()));
        } else {
            self.fold_view_edits();
            self.markup_view = false;
        }
        self.selection = (0, 0);
        self.requested = Some((0, 0));
    }
    /// Fold the Markup view's edits so far into one step; while the view stays shown, later edits fold again.
    pub(crate) fn fold_view_edits(&mut self) {
        let Some((base, len)) = self.view_base.take() else { return };
        if self.history.undo.len() > len {
            self.history.undo.truncate(len);
            if let Some((from, to, text)) = diff(&base, self.session.source()) {
                let (a, b) = (byte_at(&base, from), byte_at(&base, to));
                self.history.record(Step { from, old: base[a..b].to_owned(), text, typing: false });
            }
            self.history.break_run();
        }
        if self.markup_view {
            self.view_base = Some((self.session.source().to_owned(), self.history.undo.len()));
        }
    }

    pub(crate) fn source_key(&mut self, key: SourceKey, sel: (usize, usize)) -> Result<Option<(usize, usize)>, String> {
        let text = self.editor_text();
        let language = self.language();
        let indent = source::indent_unit(&text, language);
        let Some(edit) = apply_key(&text, key, sel, language, &indent) else { return Ok(None) };
        let new = splice(&text, edit.from, edit.to, &edit.text);
        self.history.break_run();
        self.set_editor_text(&new, false)?;
        self.history.break_run();
        let selection = (edit.selection[0], edit.selection[1]);
        self.selection = selection;
        Ok(Some(selection))
    }

    pub(crate) fn rendered_text(&self) -> String {
        self.session.text()
    }

    /// The span of `kind` covering rendered position `at`, with its block's rendered start.
    pub(crate) fn span_at(&self, at: usize, kind: SpanKind) -> Option<(&markup::Span, usize)> {
        let starts = self.session.starts();
        let i = match starts.binary_search(&at) {
            Ok(i) => i,
            Err(i) => i.checked_sub(1)?,
        };
        let block = self.session.blocks().get(i)?;
        let rel = at - starts[i];
        block
            .spans
            .iter()
            .find(|s| s.kind == kind && s.content[0] <= rel && rel <= s.content[1] && (s.content[0] < s.content[1] || rel == s.content[0]))
            .map(|s| (s, starts[i]))
    }

    pub(crate) fn block_at(&self, at: usize) -> Option<&Block> {
        let starts = self.session.starts();
        let i = match starts.binary_search(&at) {
            Ok(i) => i,
            Err(i) => i.checked_sub(1)?,
        };
        self.session.blocks().get(i)
    }

    /// Replace All in the formatted text (rendered matches), as one Undo step.
    pub(crate) fn replace_all(&mut self, search: &suite42_core::text_search::Search, with: &str) -> Result<usize, String> {
        if self.markup_view {
            let text = self.editor_text();
            let (count, new) = replace_matches(&text, search, with)?;
            if let Some(new) = new {
                self.history.break_run();
                self.set_editor_text(&new, false)?;
            }
            return Ok(count);
        }
        let text = self.rendered_text();
        let mut budget = suite42_core::text_search::Budget::default();
        let found = search.replacements(&text, with, &mut budget).map_err(|e| e.to_string())?;
        if found.is_empty() {
            return Ok(0);
        }
        let before = self.session.source().to_owned();
        let undo_len = self.history.undo.len();
        self.history.break_run();
        // From the last match back, so earlier rendered positions stay valid.
        for r in found.iter().rev() {
            let from = len16(&text[..r.range.start]);
            let to = from + len16(&text[r.range.clone()]);
            if let Err(e) = self.session.apply(&Command::Replace { from, to, text: r.text.clone() }) {
                let current = self.session.source().to_owned();
                if let Some((f, t, x)) = diff(&current, &before) {
                    let _ = self.session.apply(&Command::Source { from: f, to: t, text: x });
                }
                return Err(e.to_string());
            }
        }
        let after = self.session.source().to_owned();
        self.history.undo.truncate(undo_len);
        if let Some((from, to, text)) = diff(&before, &after) {
            let old = {
                let (a, b) = (byte_at(&before, from), byte_at(&before, to));
                before[a..b].to_owned()
            };
            self.history.record(Step { from, old, text, typing: false });
        }
        self.history.break_run();
        Ok(found.len())
    }

    // ----- Win32 projection ------------------------------------------------------------------------------------

    /// The rich editor's raw text for the formatted view and where each of its units sits in the rendered text
    /// (see `Projection`).
    pub(crate) fn projection(&self) -> Projection {
        Projection::build(&self.session, self.native, &|src| self.picture(src).is_some())
    }

    pub(crate) fn rtf(&self, zoom_percent: u16) -> Vec<u8> {
        formatted_rtf(self.session.blocks(), zoom_percent, self.native, &|src| self.picture(src))
    }

    /// A picture of the file (relative path or file URL), read once and kept for the editor's RTF.
    fn picture(&self, src: &str) -> Option<std::rc::Rc<RtfPicture>> {
        if let Some(found) = self.pictures.borrow().get(src) {
            return found.clone();
        }
        let loaded = picture_path(self.folder.as_deref(), src).and_then(|p| RtfPicture::load(&p)).map(std::rc::Rc::new);
        self.pictures.borrow_mut().insert(src.to_owned(), loaded.clone());
        loaded
    }

    /// The Windows editor's text right after loading the RTF. When it is not the expected projection (a Rich Edit
    /// that holds tables or pictures differently), the projection falls back to one paragraph per cell and
    /// picture stand-ins, so positions stay one for one. Returns whether the editor must be loaded again.
    pub(crate) fn native_loaded(&mut self, raw: &[u16]) -> bool {
        let expected = self.projection().units;
        if raw == expected.as_slice() {
            return false;
        }
        if !self.native.tail_cr && raw.len() == expected.len() + 1 && raw.last() == Some(&0x0D) && raw.starts_with(&expected) {
            self.native.tail_cr = true;
            return false;
        }
        if self.native.tables {
            self.native.tables = false;
            self.native.tail_cr = false;
            return true;
        }
        if self.native.pictures {
            self.native.pictures = false;
            self.native.tail_cr = false;
            return true;
        }
        false
    }
}

/// How the formatted view is projected into the Windows rich editor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NativeOptions {
    /// Tables as Rich Edit tables (rows and cells) rather than one paragraph per cell.
    pub tables: bool,
    /// Pictures embedded (U+FFFC in the editor) rather than a stand-in character.
    pub pictures: bool,
    /// The editor ends with a paragraph mark of its own (after a final table).
    pub tail_cr: bool,
}

impl Default for NativeOptions {
    fn default() -> Self {
        NativeOptions { tables: true, pictures: true, tail_cr: false }
    }
}

const PICTURE_STAND_IN: char = '\u{25A3}';
/// Rich Edit's table row start and end marks and its cell mark, in the editor's raw text.
const ROW_START: u16 = 0xFFF9;
const ROW_END: u16 = 0xFFFB;
const CELL_END: u16 = 0x0007;
const OBJECT: u16 = 0xFFFC;

/// The formatted view in the Windows rich editor. Paragraph text maps one for one (paragraph marks are CR, line
/// breaks VT, pictures U+FFFC or a stand-in); a table is Rich Edit rows: U+FFF9 CR, each cell's text then U+0007,
/// U+FFFB CR. The row and cell marks are structural: they stand for the rendered cell and row separators and the
/// paragraph mark after the table, and an edit that touches them is refused. `at[i]` is the rendered position
/// before unit `i` (for a structural unit, the end of the cell text before it), `at[len]` the rendered length.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Projection {
    pub units: Vec<u16>,
    pub at: Vec<usize>,
    pub structural: Vec<bool>,
}

impl Projection {
    fn push(&mut self, unit: u16, at: usize, structural: bool) {
        self.units.push(unit);
        self.at.push(at);
        self.structural.push(structural);
    }
    fn text(&mut self, block: &Block, start: usize, from: usize, to: usize, pictures: &dyn Fn(&str) -> bool) {
        let mut rel = 0;
        for c in block.text.chars() {
            let n = c.len_utf16();
            if rel >= from && rel < to {
                let shown = match c {
                    '\n' => '\r',
                    '\u{2028}' => '\u{0B}',
                    '\u{FFFC}' => {
                        let src = block.pieces.iter().find(|p| p.rendered[0] == rel).and_then(|p| p.src.as_deref());
                        if src.is_some_and(pictures) { '\u{FFFC}' } else { PICTURE_STAND_IN }
                    }
                    c => c,
                };
                let mut buf = [0u16; 2];
                for (k, u) in shown.encode_utf16(&mut buf).iter().enumerate() {
                    self.push(*u, start + rel + k, false);
                }
            }
            rel += n;
        }
    }

    pub(crate) fn build(session: &Session, options: NativeOptions, pictures: &dyn Fn(&str) -> bool) -> Projection {
        let mut p = Projection { units: Vec::new(), at: Vec::new(), structural: Vec::new() };
        let pictures = |src: &str| options.pictures && pictures(src);
        let starts = session.starts();
        let mut after_table = false;
        let mut end = 0;
        for (i, block) in session.blocks().iter().enumerate() {
            let start = starts[i];
            if i > 0 && !after_table {
                p.push(0x0D, start - 1, false);
            }
            let rows = table_rows(block);
            if options.tables && !rows.is_empty() {
                for row in &rows {
                    let first = row[0].rendered[0];
                    p.push(ROW_START, start + first, true);
                    p.push(0x0D, start + first, true);
                    for cell in row {
                        p.text(block, start, cell.rendered[0], cell.rendered[1], &pictures);
                        p.push(CELL_END, start + cell.rendered[1], true);
                    }
                    let last = row[row.len() - 1].rendered[1];
                    p.push(ROW_END, start + last, true);
                    p.push(0x0D, start + last, true);
                }
                after_table = true;
            } else {
                p.text(block, start, 0, usize::MAX, &pictures);
                after_table = false;
            }
            end = start + len16(&block.text);
        }
        if options.tail_cr {
            p.push(0x0D, end, true);
        }
        p.at.push(end);
        p
    }

    /// Rendered position of an editor position.
    pub(crate) fn rendered_of(&self, native: usize) -> usize {
        self.at[native.min(self.units.len())]
    }
    /// Editor position of a rendered position: after the text before it, before the text at it, or in an empty
    /// cell before its cell mark.
    pub(crate) fn native_of(&self, rendered: usize) -> usize {
        let len = self.units.len();
        let i = self.at[..len].partition_point(|&a| a < rendered);
        if i > 0 && !self.structural[i - 1] && self.at[i - 1] + 1 == rendered {
            return i;
        }
        let mut j = i;
        while j < len && self.at[j] == rendered {
            if !self.structural[j] || self.units[j] == CELL_END {
                return j;
            }
            j += 1;
        }
        i
    }

    /// An edit of the editor (its text before and after) as a replacement of the rendered text, or `None` when
    /// nothing changed. Edits of table structure and inserted objects are refused.
    pub(crate) fn edit(&self, native: &[u16]) -> Result<Option<(usize, usize, String)>, String> {
        let Some((from, to, units)) = diff_units(&self.units, native) else { return Ok(None) };
        if self.structural[from..to].iter().any(|s| *s) {
            return Err("Edit table rows and cells with the table commands or in the Markup view".into());
        }
        if units.iter().any(|u| matches!(*u, ROW_START | ROW_END | CELL_END | OBJECT)) {
            return Err("Insert tables and pictures with the Insert commands".into());
        }
        Ok(Some((self.at[from], self.at[to], from_native(&units))))
    }
}

/// A table block's cells by row (rows in order, cells by column); empty for other blocks.
fn table_rows(block: &Block) -> Vec<Vec<&markup::Cell>> {
    if block.style != markup::Style::Table || block.cells.is_empty() {
        return Vec::new();
    }
    let mut cells: Vec<&markup::Cell> = block.cells.iter().collect();
    cells.sort_by_key(|c| (c.row, c.column));
    let mut rows: Vec<Vec<&markup::Cell>> = Vec::new();
    for cell in cells {
        match rows.last_mut() {
            Some(row) if row[0].row == cell.row => row.push(cell),
            _ => rows.push(vec![cell]),
        }
    }
    rows
}

/// A picture file referenced by a Markdown/HTML image: a path relative to the file's folder or a file URL.
pub(crate) fn picture_path(folder: Option<&Path>, src: &str) -> Option<PathBuf> {
    let decoded = percent_decode(src);
    if let Some(rest) = decoded.strip_prefix("file://") {
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        // file:///C:/x → C:/x on Windows.
        let rest = rest.strip_prefix('/').filter(|r| r.get(1..2) == Some(":")).unwrap_or(rest);
        return Some(PathBuf::from(rest));
    }
    if decoded.contains("://") || decoded.starts_with("data:") || decoded.is_empty() {
        return None;
    }
    Some(folder?.join(decoded.split(['?', '#']).next().unwrap_or("")))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(v) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A picture as the RTF `\pict` group holds it: PNG or JPEG bytes in hex and their pixel size.
#[derive(Debug)]
pub(crate) struct RtfPicture {
    blip: &'static str,
    hex: String,
    width: u32,
    height: u32,
}

impl RtfPicture {
    fn load(path: &Path) -> Option<RtfPicture> {
        const LIMIT: u64 = 16 * 1024 * 1024;
        if std::fs::metadata(path).ok()?.len() > LIMIT {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        let format = image::guess_format(&bytes).ok()?;
        let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format).into_dimensions().ok()?;
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 40_000_000 {
            return None;
        }
        let (blip, data) = match format {
            image::ImageFormat::Png => ("pngblip", bytes),
            image::ImageFormat::Jpeg => ("jpegblip", bytes),
            _ => {
                let decoded = image::load_from_memory(&bytes).ok()?;
                let mut png = Vec::new();
                decoded.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
                ("pngblip", png)
            }
        };
        let mut hex = String::with_capacity(data.len() * 2 + data.len() / 64);
        for (i, b) in data.iter().enumerate() {
            if i > 0 && i % 64 == 0 {
                hex.push('\n');
            }
            hex.push_str(&format!("{b:02x}"));
        }
        Some(RtfPicture { blip, hex, width, height })
    }
    /// The `\pict` group, at most `max_twips` wide (pictures keep their aspect ratio).
    fn rtf(&self, out: &mut String, max_twips: u32, zoom: u16) {
        let mut w = self.width * 15;
        let mut h = self.height * 15;
        if w > max_twips {
            h = (u64::from(h) * u64::from(max_twips) / u64::from(w)) as u32;
            w = max_twips;
        }
        let z = |v: u32| (u64::from(v) * u64::from(zoom.clamp(25, 400)) / 100).max(15) as u32;
        out.push_str(&format!(
            "{{\\pict\\{}\\picw{}\\pich{}\\picwgoal{}\\pichgoal{}\n{}}}",
            self.blip, self.width, self.height, z(w), z(h.max(15)), self.hex
        ));
    }
}

/// Native editor text back to model text.
pub(crate) fn from_native(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
        .chars()
        .map(|c| match c {
            '\r' => '\n',
            '\u{0B}' => '\u{2028}',
            c => c,
        })
        .collect()
}

/// UTF-16 range of `old` that differs from `new`, and the replacement units (surrogate pairs kept whole).
pub(crate) fn diff_units(old: &[u16], new: &[u16]) -> Option<(usize, usize, Vec<u16>)> {
    if old == new {
        return None;
    }
    let mut p = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if p > 0 && p <= old.len() && (0xD800..0xDC00).contains(&old[p - 1]) {
        p -= 1;
    }
    let mut s = old[p..].iter().rev().zip(new[p..].iter().rev()).take_while(|(a, b)| a == b).count();
    if s > 0 && (0xDC00..0xE000).contains(&old[old.len() - s]) {
        s -= 1;
    }
    Some((p, old.len() - s, new[p..new.len() - s].to_vec()))
}

fn rtf_escape(out: &mut String, c: char) {
    match c {
        '\\' => out.push_str("\\\\"),
        '{' => out.push_str("\\{"),
        '}' => out.push_str("\\}"),
        '\t' => out.push_str("\\tab "),
        '\n' => out.push_str("\\par\n"),
        '\u{2028}' => out.push_str("\\line "),
        '\u{FFFC}' => rtf_escape(out, PICTURE_STAND_IN),
        c if (c as u32) < 0x80 && c >= ' ' => out.push(c),
        c => {
            let mut buf = [0u16; 2];
            for u in c.encode_utf16(&mut buf) {
                out.push_str(&format!("\\u{}?", *u as i16));
            }
        }
    }
}

const RTF_HEADER: &str = "{\\rtf1\\ansi\\ansicpg1252\\deff0\\uc1{\\fonttbl{\\f0\\fswiss Segoe UI;}{\\f1\\fmodern Consolas;}}\
{\\colortbl;\\red0\\green0\\blue0;\\red0\\green102\\blue204;\\red110\\green110\\blue110;\\red0\\green128\\blue0;\
\\red163\\green21\\blue21;\\red128\\green0\\blue128;\\red9\\green105\\blue218;\\red175\\green0\\blue219;\\red242\\green242\\blue242;}\n";

fn scaled(half_points: u32, zoom_percent: u16) -> u32 {
    (half_points * u32::from(zoom_percent.clamp(25, 400)) / 100).max(8)
}

/// Text width of the formatted view's tables and pictures, in twips.
const TEXT_TWIPS: u32 = 9360;

/// RTF of the formatted view: one paragraph per block, tables as Rich Edit tables and pictures embedded (or one
/// paragraph per cell and stand-ins, per `options`), with the rendered text exactly as `Projection` maps it.
fn formatted_rtf(blocks: &[Block], zoom: u16, options: NativeOptions, pictures: &dyn Fn(&str) -> Option<std::rc::Rc<RtfPicture>>) -> Vec<u8> {
    let mut out = String::from(RTF_HEADER);
    let mut after_table = false;
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 && !after_table {
            out.push_str("\\par\n");
        }
        let size = match (block.style, block.level) {
            (markup::Style::Heading, 1) => 40,
            (markup::Style::Heading, 2) => 32,
            (markup::Style::Heading, 3) => 28,
            (markup::Style::Heading, _) => 24,
            (markup::Style::Code | markup::Style::Raw, _) => 20,
            _ => 22,
        };
        let rows = table_rows(block);
        if options.tables && !rows.is_empty() {
            let columns = rows.iter().map(Vec::len).max().unwrap_or(1).max(1) as u32;
            for row in &rows {
                out.push_str("\\trowd\\trgaph100\\trleft0");
                for k in 1..=row.len() as u32 {
                    out.push_str("\\clbrdrt\\brdrs\\brdrw10\\clbrdrl\\brdrs\\brdrw10\\clbrdrb\\brdrs\\brdrw10\\clbrdrr\\brdrs\\brdrw10");
                    out.push_str(&format!("\\cellx{}", TEXT_TWIPS * k / columns));
                }
                out.push_str(&format!("\n\\pard\\plain\\intbl\\f0\\fs{} ", scaled(size, zoom)));
                for cell in row {
                    block_runs(&mut out, block, cell.rendered[0], cell.rendered[1], zoom, options, pictures);
                    out.push_str("\\cell ");
                }
                out.push_str("\\row\n");
            }
            out.push_str("\\pard\\plain ");
            after_table = true;
            continue;
        }
        after_table = false;
        let indent = 360 * (block.lists.len() as u32 + u32::from(block.quote));
        out.push_str(&format!("\\pard\\plain\\sa120\\li{indent}\\f0\\fs{}", scaled(size, zoom)));
        if block.quote > 0 {
            out.push_str("\\cf3");
        }
        if block.style == markup::Style::Rule {
            out.push_str("\\brdrb\\brdrs\\brdrw10\\brsp20");
        }
        out.push(' ');
        block_runs(&mut out, block, 0, usize::MAX, zoom, options, pictures);
    }
    out.push('}');
    out.into_bytes()
}

/// The block's rendered text in `from..to` with its spans as RTF runs.
fn block_runs(
    out: &mut String,
    block: &Block,
    from: usize,
    to: usize,
    zoom: u16,
    options: NativeOptions,
    pictures: &dyn Fn(&str) -> Option<std::rc::Rc<RtfPicture>>,
) {
    let code_block = matches!(block.style, markup::Style::Code | markup::Style::Raw);
    let heading = block.style == markup::Style::Heading;
    let header_cells: Vec<[usize; 2]> = block.cells.iter().filter(|c| c.header).map(|c| c.rendered).collect();
    let mut previous = String::new();
    let mut at = 0usize;
    for c in block.text.chars() {
        if at < from || at >= to {
            at += c.len_utf16();
            continue;
        }
        let span = |k: SpanKind| block.spans.iter().any(|s| s.kind == k && s.content[0] <= at && at < s.content[1]);
        let generated = block.pieces.iter().any(|p| p.kind == PieceKind::Generated && p.rendered[0] <= at && at < p.rendered[1]);
        let mut f = String::new();
        if heading || span(SpanKind::Strong) || header_cells.iter().any(|r| r[0] <= at && at < r[1]) {
            f.push_str("\\b");
        }
        if span(SpanKind::Emphasis) {
            f.push_str("\\i");
        }
        if span(SpanKind::Underline) || span(SpanKind::Link) {
            f.push_str("\\ul");
        }
        if span(SpanKind::Strike) {
            f.push_str("\\strike");
        }
        if span(SpanKind::Superscript) {
            f.push_str("\\super");
        }
        if span(SpanKind::Subscript) {
            f.push_str("\\sub");
        }
        if code_block || span(SpanKind::Code) {
            f.push_str("\\f1");
        }
        if span(SpanKind::Link) {
            f.push_str("\\cf2");
        } else if generated {
            f.push_str("\\cf3");
        }
        if span(SpanKind::Mark) {
            f.push_str("\\highlight9");
        }
        if f != previous {
            // Close the previous run's group and open the next one.
            if !previous.is_empty() {
                out.push('}');
            }
            if !f.is_empty() {
                out.push('{');
                out.push_str(&f);
                out.push(' ');
            }
            previous = f;
        }
        let picture = (c == '\u{FFFC}' && options.pictures)
            .then(|| block.pieces.iter().find(|p| p.rendered[0] == at).and_then(|p| p.src.as_deref()).and_then(pictures))
            .flatten();
        match picture {
            Some(picture) => picture.rtf(out, TEXT_TWIPS, zoom),
            None => rtf_escape(out, c),
        }
        at += c.len_utf16();
    }
    if !previous.is_empty() {
        out.push('}');
    }
}

/// RTF of the text editor: monospaced, coloured by tokens, line breaks as paragraphs.
pub(crate) fn source_rtf(text: &str, language: &Language, zoom: u16) -> Vec<u8> {
    let mut out = String::from(RTF_HEADER);
    out.push_str(&format!("\\pard\\plain\\f1\\fs{} ", scaled(20, zoom)));
    let colour = |k: TokenKind| match k {
        TokenKind::Comment => 4,
        TokenKind::String => 5,
        TokenKind::Key => 6,
        TokenKind::Number => 7,
        TokenKind::Keyword => 8,
    };
    let mut at = 0;
    for t in source::tokens(language, text) {
        if t.byte_start < at {
            continue;
        }
        for c in text[at..t.byte_start].chars() {
            rtf_escape(&mut out, c);
        }
        out.push_str(&format!("{{\\cf{} ", colour(t.kind)));
        for c in text[t.byte_start..t.byte_end].chars() {
            rtf_escape(&mut out, c);
        }
        out.push('}');
        at = t.byte_end;
    }
    for c in text[at..].chars() {
        rtf_escape(&mut out, c);
    }
    out.push('}');
    out.into_bytes()
}

// MARK: - Plain text and source files

pub(crate) struct TextDoc {
    /// The file's text as decoded (saved back as it is): CRLF used throughout is held as LF already; mixed and
    /// lone-CR breaks stay.
    pub text: String,
    /// The editor text and its map to `text` when the file has CR breaks left.
    view: Option<(String, LineMap)>,
    pub meta: FileMeta,
    pub language: &'static Language,
    pub extension: &'static str,
    pub history: History,
    saved: String,
    /// Editor positions.
    pub selection: (usize, usize),
    pub requested: Option<(usize, usize)>,
}

impl TextDoc {
    pub(crate) fn open(bytes: &[u8], file_name: &str) -> Self {
        let file = TextFile::open(bytes);
        let language = source::detect(Some(file_name), &file.text);
        // Files without an extension (Makefile, .bashrc) save under their own name.
        let ext = Path::new(file_name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        TextDoc {
            saved: file.text.clone(),
            view: LineMap::of(&file.text),
            text: file.text,
            meta: file.meta,
            language,
            extension: crate::modes::intern(&ext),
            history: History::default(),
            selection: (0, 0),
            requested: None,
        }
    }
    /// The text as the editor shows it: every line break one "\n".
    pub(crate) fn editor(&self) -> &str {
        self.view.as_ref().map_or(&self.text, |v| &v.0)
    }
    fn editor_of(&self, raw: usize) -> usize {
        self.view.as_ref().map_or(raw, |v| v.1.editor(raw))
    }
    fn set_raw(&mut self, text: String) {
        self.view = LineMap::of(&text);
        self.text = text;
    }
    pub(crate) fn bytes(&self) -> Vec<u8> {
        source::save(&self.text, &self.meta)
    }
    pub(crate) fn dirty(&self) -> bool {
        self.text != self.saved
    }
    pub(crate) fn mark_saved(&mut self, text: String) {
        self.saved = text;
    }
    /// The editor's whole text after an edit, recorded as one replacement of the file text.
    pub(crate) fn set_text(&mut self, new: &str, typing: bool) {
        if !typing {
            self.history.break_run();
        }
        let Some((from, to, text)) = diff(self.editor(), new) else { return };
        let (from, to, text) = match &self.view {
            Some((_, map)) => map.edit(from, to, &text),
            None => (from, to, text),
        };
        let old = {
            let (a, b) = (byte_at(&self.text, from), byte_at(&self.text, to));
            self.text[a..b].to_owned()
        };
        let raw = splice(&self.text, from, to, &text);
        self.set_raw(raw);
        self.history.record(Step { from, old, text, typing });
    }
    fn step(&mut self, undo: bool) {
        let step = if undo { self.history.undo.pop() } else { self.history.redo.pop() };
        let Some(step) = step else { return };
        self.history.break_run();
        self.history.revision += 1;
        let (gone, put) = if undo { (&step.text, &step.old) } else { (&step.old, &step.text) };
        let raw = splice(&self.text, step.from, step.from + len16(gone), put);
        let end = step.from + len16(put);
        self.set_raw(raw);
        let at = self.editor_of(end);
        self.selection = (at, at);
        self.requested = Some((at, at));
        if undo {
            self.history.redo.push(step);
        } else {
            self.history.undo.push(step);
        }
    }
    pub(crate) fn undo(&mut self) {
        self.step(true);
    }
    pub(crate) fn redo(&mut self) {
        self.step(false);
    }
    pub(crate) fn source_key(&mut self, key: SourceKey, sel: (usize, usize)) -> Option<(usize, usize)> {
        let text = self.editor().to_owned();
        let indent = source::indent_unit(&text, self.language);
        let edit = apply_key(&text, key, sel, self.language, &indent)?;
        let new = splice(&text, edit.from, edit.to, &edit.text);
        self.set_text(&new, false);
        self.history.break_run();
        self.selection = (edit.selection[0], edit.selection[1]);
        Some(self.selection)
    }
    pub(crate) fn replace_all(&mut self, search: &suite42_core::text_search::Search, with: &str) -> Result<usize, String> {
        let (count, new) = replace_matches(self.editor(), search, with)?;
        if let Some(new) = new {
            self.set_text(&new, false);
        }
        Ok(count)
    }
}

/// Status of the text editor: "Line n, Column n · Language · Encoding · LF".
pub(crate) fn editor_status(text: &str, raw: &str, selection: (usize, usize), language: &Language, meta: &FileMeta) -> String {
    let t = suite42_app::localization::text;
    let (line, column) = line_column(text, selection.1.min(selection.0.max(selection.1)));
    let mut status = t("Line %d, Column %d").replacen("%d", &line.to_string(), 1).replacen("%d", &column.to_string(), 1);
    let selected = selection.0.abs_diff(selection.1);
    if selected > 0 {
        status.push_str(" · ");
        status.push_str(&t("%d selected").replacen("%d", &selected.to_string(), 1));
    }
    let encoding = match meta.encoding {
        source::Encoding::Utf8 => "UTF-8",
        source::Encoding::Utf16Le => "UTF-16 LE",
        source::Encoding::Utf16Be => "UTF-16 BE",
        source::Encoding::Windows1251 => "Windows-1251",
        source::Encoding::Latin1 => "ISO Latin 1",
    };
    // The file's own breaks: CRLF held as LF, or the most frequent break of a file that keeps CRs.
    let ending = match LineMap::of(raw).map(|v| v.1.newline) {
        _ if meta.line_ending == source::LineEnding::Crlf => "CRLF",
        Some("\r\n") => "CRLF",
        Some("\r") => "CR",
        _ => "LF",
    };
    format!(
        "{status} · {} · {encoding}{} · {ending}",
        if language.id == "text" { t("Plain Text") } else { language.name.to_owned() },
        if meta.bom { " BOM" } else { "" }
    )
}
