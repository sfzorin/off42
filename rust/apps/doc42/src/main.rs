#![cfg_attr(windows, windows_subsystem = "windows")]
use suite42_app::document::navigator;
use doc42_core::rich::{
    Alignment, Block, Cell, Field, FieldKind, Format, Image, ListMarker, Paragraph, ParagraphStyle,
    Position, RichDocument, Run, Selection, State, Table, TextStyle,
};
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::Path,
};
use suite42_app::{App, CommandSpec, CommandState, DialogRequest, DialogResult, FileFormat};
const NAVIGATOR: u16 = 361;
mod modes;
mod text_modes;
mod text_pages;
#[cfg(test)]
mod text_mode_tests;
#[cfg(test)]
mod pdf_tests;
use modes::Mode;
struct Doc {
    doc: RichDocument,
    /// Markdown/HTML and text files are edited as their own text; `doc` is unused then.
    mode: Mode,
    source_saves: HashMap<u64, modes::SavedSource>,
    wrap_lines: bool,
    /// Text and Markdown/HTML files shown as read-only pages (Print layout preview).
    pages_view: bool,
    /// Documents in the Continuous view (no page breaks) instead of Pages.
    continuous: bool,
    /// Pages laid out for the current text: (text revision, pages).
    pages_cache: std::cell::RefCell<Option<(u64, Result<std::sync::Arc<Vec<suite42_app::PrintPage>>, String>)>>,
    /// Host selections of the formatted view are Windows editor positions (mapped through the projection).
    native_selection: bool,
    pending_word:Option<doc42_core::rich::PreparedWordEdit>,
    selection: (usize, usize),
    requested_selection: Option<(usize, usize)>,
    external_url: Option<String>,
    zoom_percent: u16,
    next_revision: u64,
    snapshots: HashMap<u64, State>,
    navigator_open: bool,
    navigator_rows: std::cell::RefCell<Vec<navigator::Entry>>,
    reload_editor: bool,
    /// Extension of the formatted document's file ("docx", "epub", "doc", …; empty for a new document): its
    /// views, status-bar format name and Save behaviour (Word 97 files are saved as .docx).
    rich_ext: String,
    /// Save As revisions and the format each writes, so a published conversion updates `rich_ext`.
    save_targets: HashMap<u64, String>,
    /// Windows Print layout preview of a formatted document: its printed pages (the shared doc42-core layout, as
    /// printed and saved as PDF) shown read-only until the next command.
    print_preview: bool,
    /// The previewed pages and the document state they were laid out from (by address).
    preview_pages: std::cell::RefCell<Option<(usize, std::sync::Arc<Vec<suite42_app::PrintPage>>)>>,
}
impl Doc {
    fn new() -> Self {
        Self {
            doc: RichDocument::new(),
            mode: Mode::Rich,
            source_saves: HashMap::new(),
            wrap_lines: modes::wrap_preference(),
            pages_view: false,
            continuous: modes::view_preference("paged").as_deref() == Some("continuous"),
            pages_cache: Default::default(),
            native_selection: cfg!(windows),
            pending_word:None,
            selection: (0, 0),
            requested_selection: None,
            external_url: None,
            zoom_percent: 100,
            next_revision: 1,
            snapshots: HashMap::new(),
            navigator_open: false,
            navigator_rows: Default::default(),
            reload_editor: false,
            rich_ext: String::new(),
            save_targets: HashMap::new(),
            print_preview: false,
            preview_pages: Default::default(),
        }
    }
    fn table_anchor(
        &self,
        index: usize,
        row: usize,
        col: usize,
    ) -> Result<(u64, usize, usize), String> {
        let id = self
            .doc
            .state()
            .blocks
            .iter()
            .filter_map(|b| {
                if let Block::Table(t) = b {
                    Some(t.id)
                } else {
                    None
                }
            })
            .nth(index)
            .ok_or("Table not found")?;
        let (row, col) = self
            .doc
            .table_cell_anchor(id, row, col)
            .map_err(|e| e.to_string())?;
        Ok((id, row, col))
    }
    fn selection_style(
        &self,
    ) -> Result<(u64, std::ops::Range<usize>, TextStyle, Selection), String> {
        let start = self
            .doc
            .position_from_utf16(self.selection.0.min(self.selection.1))
            .map_err(|e| e.to_string())?;
        let end = self
            .doc
            .position_from_utf16(self.selection.0.max(self.selection.1))
            .map_err(|e| e.to_string())?;
        if start.paragraph != end.paragraph || start.offset == end.offset {
            return Err("Select text within one paragraph".into());
        }
        let p = self
            .doc
            .state()
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::Paragraph(p) if p.id == start.paragraph => Some(p),
                _ => None,
            })
            .ok_or("Paragraph missing")?;
        let mut offset = 0;
        let mut style = TextStyle::default();
        for run in &p.runs {
            if start.offset < offset + run.text.len() {
                style = run.style.clone();
                break;
            }
            offset += run.text.len();
        }
        let selection = Selection {
            anchor: Some(start.clone()),
            focus: Some(end.clone()),
        };
        Ok((start.paragraph, start.offset..end.offset, style, selection))
    }
    fn apply_style(&mut self, style: TextStyle) -> Result<(), String> {
        let (p, r, _, s) = self.selection_style()?;
        self.doc
            .apply_text_style(p, r, style, s)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    fn ruler_context(&self) -> (usize, Option<(u64, ParagraphStyle, Selection)>) {
        let a = self.doc.position_from_utf16(self.selection.0).ok();
        let b = self.doc.position_from_utf16(self.selection.1).ok();
        if let Some(pos) = a {
            if let Some((index, p)) =
                self.doc
                    .state()
                    .blocks
                    .iter()
                    .enumerate()
                    .find_map(|(i, block)| match block {
                        Block::Paragraph(p) if p.id == pos.paragraph => Some((i, p)),
                        _ => None,
                    })
            {
                let section = self
                    .doc
                    .state()
                    .sections
                    .iter()
                    .rposition(|s| s.start_block <= index)
                    .unwrap_or(0);
                let selection = Selection {
                    anchor: Some(pos),
                    focus: b,
                };
                return (section, Some((p.id, p.style.clone(), selection)));
            }
        }
        (0, None)
    }
    fn header_input(&self, footer: bool) -> Result<String, String> {
        let (section, _) = self.ruler_context();
        let sec = &self.doc.state().sections[section];
        let paras = if footer { &sec.footer } else { &sec.header };
        if paras.len() > 1 {
            return Err("This header has multiple paragraphs".into());
        }
        let Some(p) = paras.first() else {
            return Ok(String::new());
        };
        if p.runs.iter().any(|r| r.link.is_some())
            || p.runs.windows(2).any(|w| w[0].style != w[1].style)
        {
            return Err("This header has mixed formatting".into());
        }
        let text: String = p.runs.iter().map(|r| r.text.as_str()).collect();
        let mut fields = self
            .doc
            .state()
            .fields
            .iter()
            .filter(|f| f.at.paragraph == p.id)
            .collect::<Vec<_>>();
        fields.sort_by_key(|f| f.at.offset);
        let mut result = String::new();
        let mut at = 0;
        for field in fields {
            let part = text
                .get(at..field.at.offset)
                .ok_or("Invalid header field")?;
            result.push_str(&part.replace('{', "{{").replace('}', "}}"));
            result.push_str(match field.kind {
                FieldKind::PageNumber => "{PAGE}",
                FieldKind::PageCount => "{PAGES}",
                _ => return Err("Unsupported header field".into()),
            });
            at = field.at.offset;
        }
        result.push_str(&text[at..].replace('{', "{{").replace('}', "}}"));
        Ok(result)
    }
    fn set_header_input(&mut self, footer: bool, input: &str) -> Result<(), String> {
        if input.len() > 4096 || input.contains(['\r', '\n', '\0']) {
            return Err("Header/footer must be a single line up to 4096 bytes".into());
        }
        self.header_input(footer)?;
        let (section, _) = self.ruler_context();
        let mut text = String::new();
        let mut fields = Vec::new();
        let mut rest = input;
        while !rest.is_empty() {
            if let Some(next) = rest.strip_prefix("{PAGES}") {
                fields.push((text.len(), FieldKind::PageCount));
                rest = next;
            } else if let Some(next) = rest.strip_prefix("{PAGE}") {
                fields.push((text.len(), FieldKind::PageNumber));
                rest = next;
            } else if let Some(next) = rest.strip_prefix("{{") {
                text.push('{');
                rest = next;
            } else if let Some(next) = rest.strip_prefix("}}") {
                text.push('}');
                rest = next;
            } else {
                let c = rest.chars().next().unwrap();
                text.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        self.doc
            .transact(|s| {
                let old = if footer {
                    s.sections[section].footer.clone()
                } else {
                    s.sections[section].header.clone()
                };
                let previous = old.first();
                let prior_id = previous.map(|p| p.id);
                if let Some(id) = prior_id {
                    if s.comments
                        .iter()
                        .any(|a| a.start.paragraph == id || a.end.paragraph == id)
                        || s.revisions
                            .iter()
                            .any(|a| a.start.paragraph == id || a.end.paragraph == id)
                        || s.footnotes.iter().any(|a| a.at.paragraph == id)
                    {
                        return Err(doc42_core::rich::Error::Unsupported(
                            "header contains anchored review content".into(),
                        ));
                    }
                    s.fields.retain(|f| f.at.paragraph != id);
                }
                let mut result = Vec::new();
                if !text.is_empty() || !fields.is_empty() {
                    let id = if let Some(id) = prior_id {
                        id
                    } else {
                        let id = s.next_id;
                        s.next_id = s
                            .next_id
                            .checked_add(1)
                            .ok_or(doc42_core::rich::Error::Limit)?;
                        id
                    };
                    let style = previous.map(|p| p.style.clone()).unwrap_or_default();
                    let run_style = previous
                        .and_then(|p| p.runs.first())
                        .map(|r| r.style.clone())
                        .unwrap_or_default();
                    result.push(Paragraph {
                        id,
                        style,
                        runs: vec![Run {
                            text,
                            style: run_style,
                            link: None,
                        }],
                    });
                    for (offset, kind) in fields {
                        let field_id = s.next_id;
                        s.next_id = s
                            .next_id
                            .checked_add(1)
                            .ok_or(doc42_core::rich::Error::Limit)?;
                        s.fields.push(Field {
                            id: field_id,
                            at: Position {
                                paragraph: id,
                                offset,
                            },
                            kind,
                        });
                    }
                }
                if footer {
                    s.sections[section].footer = result
                } else {
                    s.sections[section].header = result
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    fn print_decoration(&self, paragraphs: &[Paragraph]) -> Option<Vec<suite42_app::PrintParagraph>> {
        fn font(style: &TextStyle) -> suite42_app::SceneFont {
            suite42_app::SceneFont {
                family: style.font.clone(),
                points: style.size_half_points as f64 / 2.0,
                bold: style.bold,
                italic: style.italic,
                underline: style.underline,
            }
        }
        fn fragment(text: suite42_app::PrintText, style: &TextStyle) -> suite42_app::PrintFragment {
            let c = style.color.unwrap_or(0);
            suite42_app::PrintFragment {
                text,
                font: font(style),
                color: [(c >> 16) as u8, (c >> 8) as u8, c as u8],
            }
        }
        let mut output = Vec::new();
        for p in paragraphs {
            let text: String = p.runs.iter().map(|r| r.text.as_str()).collect();
            let mut fields = self
                .doc
                .state()
                .fields
                .iter()
                .filter(|f| f.at.paragraph == p.id)
                .collect::<Vec<_>>();
            fields.sort_by_key(|f| f.at.offset);
            let mut fragments = Vec::new();
            let mut cursor = 0usize;
            let add_range = |from: usize,
                             to: usize,
                             out: &mut Vec<suite42_app::PrintFragment>|
             -> Option<()> {
                let mut base = 0;
                for run in &p.runs {
                    let end = base + run.text.len();
                    let a = from.max(base);
                    let b = to.min(end);
                    if a < b {
                        out.push(fragment(
                            suite42_app::PrintText::Literal(run.text.get(a - base..b - base)?.to_owned()),
                            &run.style,
                        ));
                    }
                    base = end;
                }
                Some(())
            };
            for field in fields {
                if field.at.offset < cursor || field.at.offset > text.len() {
                    return None;
                }
                add_range(cursor, field.at.offset, &mut fragments)?;
                let mut n = 0;
                let style = p
                    .runs
                    .iter()
                    .find_map(|r| {
                        let end = n + r.text.len();
                        let found = field.at.offset <= end;
                        n = end;
                        found.then_some(&r.style)
                    })
                    .or_else(|| p.runs.last().map(|r| &r.style))
                    .cloned()
                    .unwrap_or_default();
                let value = match field.kind {
                    FieldKind::PageNumber => suite42_app::PrintText::PageNumber,
                    FieldKind::PageCount => suite42_app::PrintText::PageCount,
                    _ => return None,
                };
                fragments.push(fragment(value, &style));
                cursor = field.at.offset;
            }
            add_range(cursor, text.len(), &mut fragments)?;
            let align = match p.style.alignment {
                Alignment::Left => suite42_app::TextAlign::Left,
                Alignment::Center => suite42_app::TextAlign::Center,
                Alignment::Right => suite42_app::TextAlign::Right,
                Alignment::Justify => return None,
            };
            output.push(suite42_app::PrintParagraph { align, fragments });
        }
        Some(output)
    }
    fn note_layout_supported(&self) -> bool {
        self.doc
            .state()
            .footnotes
            .iter()
            .flat_map(|n| &n.paragraphs)
            .all(|p| {
                let s = &p.style;
                s.left_twips == 0
                    && s.right_twips == 0
                    && s.first_line_twips == 0
                    && s.before_twips == 0
                    && s.after_twips == 0
                    && s.line_twips == 0 && s.line_multiple_240 == 0
                    && s.tabs_twips.is_empty()
                    && !s.keep_lines
                    && !s.keep_with_next
                    && !s.page_break_before
                    && s.list.is_none()
                    && s.outline_level.is_none()
                    && p.runs
                        .iter()
                        .all(|r| !r.style.strike && r.style.highlight.is_none())
            })
    }
    /// The edited document as a paginated PDF (Save As PDF): a copy under a fresh revision that is never recorded as
    /// saved, so the window stays on its file with its unsaved changes.
    fn rich_pdf(&mut self, title: &str) -> Result<(u64, Vec<u8>), String> {
        let bytes = doc42_core::rich::pdf::state_pdf(self.doc.state(), &doc42_core::rich::PdfOptions::titled(title).with_now_local())
            .map_err(|e| e.to_string())?;
        let revision = self.next_revision;
        self.next_revision = self.next_revision.checked_add(1).ok_or("Revision overflow")?;
        Ok((revision, bytes))
    }
    fn rich_print(&self) -> Option<suite42_app::RichPrint> {
        let s = self.doc.state();
        if s.sections.len() != 1
            || (!s.footnotes.is_empty() && !self.note_layout_supported())
            || self.doc.rich_edit_projection().is_err()
        {
            return None;
        }
        let section = &s.sections[0];
        let p = &section.page;
        let geometry = suite42_app::PrintGeometry {
            width_twips: p.width_twips.try_into().ok()?,
            height_twips: p.height_twips.try_into().ok()?,
            margin_left_twips: p.margin_left.try_into().ok()?,
            margin_top_twips: p.margin_top.try_into().ok()?,
            margin_right_twips: p.margin_right.try_into().ok()?,
            margin_bottom_twips: p.margin_bottom.try_into().ok()?,
        };
        if !geometry.valid() {
            return None;
        }
        let (body_rtf, notes) = if s.footnotes.is_empty() {
            (None, Vec::new())
        } else {
            let (rtf, projected) = self.doc.note_print_projection().ok()?;
            let mut notes = Vec::new();
            for note in projected {
                notes.push(suite42_app::RichPrintNote {
                    marker: note.marker,
                    label: note.label,
                    endnote: note.endnote,
                    paragraphs: self.print_decoration(&note.paragraphs)?,
                });
            }
            (Some(rtf), notes)
        };
        Some(suite42_app::RichPrint {
            geometry,
            header_distance_twips: p.header_distance_twips.try_into().ok()?,
            footer_distance_twips: p.footer_distance_twips.try_into().ok()?,
            header: self.print_decoration(&section.header)?,
            footer: self.print_decoration(&section.footer)?,
            body_rtf,
            notes,
        })
    }
    /// Target of a review command: the change at the caret for Accept/Reject,
    /// otherwise the next or previous change in document order (wrapping).
    fn revision_target(&self, id: u16) -> Option<(u64, bool, Option<(usize, usize)>)> {
        let ranges = self.doc.revision_ranges();
        let (from, to) = (self.selection.0.min(self.selection.1), self.selection.0.max(self.selection.1));
        let start = |r: &(u64, bool, Option<(usize, usize)>)| r.2.map_or(usize::MAX, |n| n.0);
        match id {
            372 => ranges
                .iter()
                .rev()
                .find(|r| start(r) < from)
                .or(ranges.last())
                .copied(),
            371 => ranges
                .iter()
                .find(|r| start(r) > from || (start(r) == from && from == to && r.2.is_some_and(|n| n.1 > to)))
                .or(ranges.first())
                .copied(),
            _ => ranges
                .iter()
                .find(|r| r.2.is_some_and(|(a, b)| a <= from && to <= b))
                .or_else(|| ranges.iter().find(|r| start(r) >= from))
                .or(ranges.first())
                .copied(),
        }
    }
    fn visible_text(&self) -> String {
        self.doc.editor_text().unwrap_or_default()
    }
}

/// Author recorded on tracked changes: the signed-in Windows user.
/// A relative local picture of a Markdown/HTML file, read with the size limits of the rich import.
fn resolve_local_image(base: &Path, reference: &str) -> Result<Vec<u8>, doc42_core::rich::Error> {
            if reference.contains(':')
                || reference.starts_with('/')
                || reference.starts_with('\\')
                || reference.contains(['?', '#'])
            {
                return Err(doc42_core::rich::Error::Unsupported(
                    "Only local relative images are supported".into(),
                ));
            }
            let input = reference.as_bytes();
            let mut decoded = Vec::new();
            let mut i = 0;
            while i < input.len() {
                if input[i] == b'%' {
                    if i + 2 >= input.len() {
                        return Err(doc42_core::rich::Error::Invalid(
                            "Invalid image path encoding".into(),
                        ));
                    }
                    let hex = std::str::from_utf8(&input[i + 1..i + 3])
                        .map_err(|e| doc42_core::rich::Error::Invalid(e.to_string()))?;
                    decoded.push(
                        u8::from_str_radix(hex, 16)
                            .map_err(|e| doc42_core::rich::Error::Invalid(e.to_string()))?,
                    );
                    i += 3
                } else {
                    decoded.push(input[i]);
                    i += 1
                }
            }
            let name = std::str::from_utf8(&decoded)
                .map_err(|e| doc42_core::rich::Error::Invalid(e.to_string()))?;
            if name.contains('\0') || name.contains(':') || Path::new(name).is_absolute() {
                return Err(doc42_core::rich::Error::Invalid(
                    "Invalid image path".into(),
                ));
            }
            let mut image = Vec::new();
            std::fs::File::open(base.join(name))
                .map_err(|e| doc42_core::rich::Error::Invalid(e.to_string()))?
                .take(8 * 1024 * 1024 + 1)
                .read_to_end(&mut image)
                .map_err(|e| doc42_core::rich::Error::Invalid(e.to_string()))?;
            if image.len() > 8 * 1024 * 1024 {
                return Err(doc42_core::rich::Error::Limit);
            }
            Ok(image)
        }
impl Doc {
    /// Read a file through the rich-document importers (DOCX, ODT, RTF, project; Markdown/HTML conversions).
    /// Print layout preview of a formatted document: the pages of the shared layout (doc42-core `rich::pdf`), the
    /// same pages as printing, Save As PDF and Linux's Pages view.
    fn open_print_preview(&mut self) -> Result<(), String> {
        self.print_preview = true;
        if self.preview_pages().is_none() {
            self.print_preview = false;
            return Err("This document cannot be laid out for printing".into());
        }
        Ok(())
    }
    /// The previewed pages, laid out again when the document has changed.
    fn preview_pages(&self) -> Option<std::sync::Arc<Vec<suite42_app::PrintPage>>> {
        if !self.print_preview || !self.is_rich() {
            return None;
        }
        let key = self.doc.state() as *const State as usize;
        if let Some((k, pages)) = self.preview_pages.borrow().as_ref() {
            if *k == key {
                return Some(pages.clone());
            }
        }
        let layout = doc42_core::rich::pdf::state_layout(self.doc.state()).ok()?;
        let pages = std::sync::Arc::new(text_pages::print_pages(&layout));
        *self.preview_pages.borrow_mut() = Some((key, pages.clone()));
        Some(pages)
    }
    fn open_rich_data(&mut self, p: &Path, data: &[u8], ext: &str) -> Result<(), String> {
        let base = p.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
        let resolve = |reference: &str| resolve_local_image(&base, reference);
        let doc = RichDocument::decode_with_resources(data, suite42_app::office::document_format(ext)?, &resolve)
            .map_err(|e| e.to_string())?;
        doc.rich_edit_projection()
            .map_err(|e| format!("Cannot safely display this document: {e}"))?;
        self.doc = doc;
        self.mode = Mode::Rich;
        self.print_preview = false;
        self.rich_ext = ext.to_owned();
        self.selection = (0, 0);
        self.snapshots.clear();
        Ok(())
    }
    /// The printed pages of the formatted document as a PDF (doc42-core `rich::pdf`), the same pages as the
    /// Pages view and Save As PDF. A4 documents print at actual size on A4; other sizes are fitted to the paper.
    fn document_print_job(&self) -> Option<suite42_app::PrintJob> {
        let state = self.doc.state();
        let pdf = doc42_core::rich::pdf::state_pdf(state, &doc42_core::rich::PdfOptions::titled("DOC42").with_now_local()).ok()?;
        let a4 = state.sections.iter().all(|s| s.page.width_twips == 11906 && s.page.height_twips == 16838);
        Some(if a4 { suite42_app::PrintJob::ActualSizePdf(pdf.into()) } else { suite42_app::PrintJob::FitPdf(pdf.into()) })
    }
    /// The status bar's name for the formatted document's file format (empty for a new document).
    fn rich_format_label(&self) -> &'static str {
        match self.rich_ext.as_str() {
            "docx" => "Word",
            "doc" => "Word 97",
            "odt" => "OpenDocument",
            "rtf" => "RTF",
            "epub" => "EPUB",
            "doc42" => "DOC42",
            _ => "",
        }
    }
    #[cfg(test)]
    fn open_rich(&mut self, p: &Path) -> Result<(), String> {
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        let data = std::fs::read(p).map_err(|e| e.to_string())?;
        self.open_rich_data(p, &data, &ext)
    }
}
fn review_author() -> String {
    ["USERNAME", "USER"]
        .iter()
        .find_map(|key| std::env::var(key).ok().filter(|v| !v.trim().is_empty()))
        .unwrap_or_else(|| "DOC42".into())
}
fn statistics_text(stats: doc42_core::rich::TextStatistics) -> String {
    let label = suite42_app::localization::text;
    format!(
        "{}: {}\n{}: {}\n{}: {}\n{}: {}",
        label("Words"), stats.words,
        label("Characters (with spaces)"), stats.characters,
        label("Characters (no spaces)"), stats.characters_without_spaces,
        label("Paragraphs"), stats.paragraphs,
    )
}

impl Doc {
    fn save_bundle_in(
        &mut self,
        format: &str,
        path: &Path,
        is_current: bool,
    ) -> Result<Option<(u64, suite42_core::session::SaveBundle)>, String> {
        if let Some(result) = self.mode_save_bundle(format, Some(path)) {
            return result.map(Some);
        }
        if format == "pdf" {
            let title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "DOC42".into());
            let (revision, main) = self.rich_pdf(&title)?;
            return Ok(Some((revision, suite42_core::session::SaveBundle { main, sidecars: Vec::new() })));
        }
        if suite42_app::office::document_format(format)? != Format::Markdown {
            let saved = self.save_snapshot_to(format, path, is_current)?;
            if let Some((revision, main)) = saved.as_ref().filter(|_| modes::text_target(format) && !is_current) {
                // Saved as HTML or text: the window then edits that file as its own text.
                self.source_saves.insert(*revision, modes::SavedSource::Text(path.to_path_buf(), main.clone()));
            }
            return Ok(saved.map(|(revision, main)| {
                (
                    revision,
                    suite42_core::session::SaveBundle {
                        main,
                        sidecars: Vec::new(),
                    },
                )
            }));
        }
        let snapshot = self.doc.snapshot();
        // Markdown from any document: what it cannot hold is dropped (the Save As loss line says what), pictures are
        // written as files in `<name>.assets/` next to it.
        let bundle = RichDocument::markdown_bundle_snapshot(snapshot.clone(), path).map_err(|e| e.to_string())?;
        self.snapshots.clear();
        let revision = self.next_revision;
        self.next_revision = self
            .next_revision
            .checked_add(1)
            .ok_or("Revision overflow")?;
        self.snapshots.insert(revision, snapshot);
        if !is_current {
            // Save As Markdown: the window then edits that file as its own text.
            self.source_saves.insert(revision, modes::SavedSource::Text(path.to_path_buf(), bundle.main.clone()));
        }
        Ok(Some((revision, bundle)))
    }
    fn saved_revision(&mut self, revision: u64) {
        if self.mode_saved(revision) {
            self.snapshots.retain(|id, _| *id > revision);
            return;
        }
        if let Some(snapshot) = self.snapshots.remove(&revision) {
            let _ = self.doc.mark_saved_snapshot(snapshot);
        }
        self.snapshots.retain(|id, _| *id > revision);
    }
}
impl App for Doc {
    fn supports_technical_elements(&self) -> bool {
        true
    }
    fn technical_targets(&self) -> Vec<suite42_app::TechnicalTarget> {
        if !self.is_rich() {
            return Vec::new();
        }
        self.doc
            .state()
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Image(image) => {
                    suite42_app::TechnicalElement::from_png(&image.data).map(|mut element| {
                        element.width_mm = f64::from(image.width_twips) * 25.4 / 1440.0;
                        suite42_app::TechnicalTarget::new(image.id, element)
                    })
                }
                _ => None,
            })
            .collect()
    }
    fn apply_technical_element(
        &mut self,
        target: Option<u64>,
        raster: suite42_app::TechnicalRaster,
    ) -> Result<(), String> {
        if !self.is_rich() {
            return Err("Not available for this file".into());
        }
        let paragraph = self
            .doc
            .position_from_utf16(self.selection.1)
            .ok()
            .map(|p| p.paragraph);
        self.doc
            .transact(|state| {
                let width = (raster.width_points * 20.0).round() as u32;
                let height = (raster.height_points * 20.0).round() as u32;
                if let Some(id) = target {
                    let image = state
                        .blocks
                        .iter_mut()
                        .find_map(|block| match block {
                            Block::Image(image) if image.id == id => Some(image),
                            _ => None,
                        })
                        .ok_or(doc42_core::rich::Error::Invalid(
                            "The technical object no longer exists".into(),
                        ))?;
                    if suite42_app::TechnicalElement::from_png(&image.data).is_none() {
                        return Err(doc42_core::rich::Error::Invalid(
                            "Choose a technical object".into(),
                        ));
                    }
                    image.data = raster.png;
                    image.mime = "image/png".into();
                    image.width_twips = width;
                    image.height_twips = height;
                } else {
                    let index = state
                        .blocks
                        .iter()
                        .position(
                            |block| matches!(block, Block::Paragraph(p) if Some(p.id) == paragraph),
                        )
                        .map_or(state.blocks.len(), |index| index + 1);
                    let id = state.next_id;
                    state.next_id = id.checked_add(1).ok_or(doc42_core::rich::Error::Limit)?;
                    state.blocks.insert(
                        index,
                        Block::Image(Image {
                            id,
                            mime: "image/png".into(),
                            data: raster.png,
                            width_twips: width,
                            height_twips: height,
                            alt: String::new(),
                        }),
                    );
                    for section in &mut state.sections {
                        if section.start_block >= index && section.start_block != 0 {
                            section.start_block += 1;
                        }
                    }
                    state.selection = Selection::default();
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    fn supports_production(&self) -> bool {
        true
    }
    fn default_print_command(&self)->Option<u16>{Some(315)}
    fn prints_pdf(&self, id: u16) -> bool {
        // Documents always print their PDF; text files do off Windows (see `print_job`).
        id == 315 && (self.is_rich() || cfg!(not(windows)))
    }
    fn toolbar_command_visible(&self,id:u16)->bool{matches!(id,300..=303|305|306|313)}
    fn rich_format_command(&self,id:u16)->Option<suite42_app::RichFormatCommand>{
        if !self.is_rich() { return None; }
        use suite42_app::RichFormatCommand::*;
        Some(match id{300=>Bold,301=>Italic,302=>Underline,303=>Font,304=>Color,305=>AlignLeft,306=>AlignCenter,307=>AlignRight,308=>Justify,_=>return None})
    }
    fn name(&self) -> &'static str {
        "DOC42"
    }
    fn extension(&self) -> &'static str {
        "doc42"
    }
    fn format_name(&self) -> &'static str {
        "DOC42 project"
    }
    fn actions(&self) -> &'static [(u16, &'static str)] {
        &[]
    }
    fn mark_file_action(&self) -> Option<u16> {
        Some(310)
    }
    fn file_actions(&self) -> &'static [suite42_app::FileAction] {
        &[
            suite42_app::FileAction {
                id: 310,
                title: "Insert image…",
                save: false,
                extension: "png",
                format: "PNG or JPEG image",
                pattern: "*.png;*.jpg;*.jpeg",
            },
        ]
    }
    fn file_action(&mut self, id: u16, path: &Path) -> Result<(), String> {
        if let Some(result) = self.mode_file_action(id, path) {
            return result;
        }
        if id != 310 {
            return Err("Unknown file action".into());
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(16 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 16 * 1024 * 1024 {
            return Err("Image exceeds size limit".into());
        }
        let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            "image/jpeg"
        } else {
            return Err("Choose a PNG or JPEG image".into());
        };
        let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let (width, height) = reader.into_dimensions().map_err(|e| e.to_string())?;
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 100_000_000 {
            return Err("Image dimensions exceed limit".into());
        }
        let scale = (8640.0 / (f64::from(width) * 15.0))
            .min(11520.0 / (f64::from(height) * 15.0))
            .min(1.0);
        let w = (f64::from(width) * 15.0 * scale).round().max(1.0) as u32;
        let h = (f64::from(height) * 15.0 * scale).round().max(1.0) as u32;
        let paragraph = self
            .doc
            .position_from_utf16(self.selection.1)
            .ok()
            .map(|p| p.paragraph);
        self.doc
            .transact(|s| {
                let index = s
                    .blocks
                    .iter()
                    .position(|b| matches!(b,Block::Paragraph(p) if Some(p.id)==paragraph))
                    .map_or(s.blocks.len(), |i| i + 1);
                let id = s.next_id;
                s.next_id = s
                    .next_id
                    .checked_add(1)
                    .ok_or(doc42_core::rich::Error::Limit)?;
                s.blocks.insert(
                    index,
                    Block::Image(Image {
                        id,
                        mime: mime.into(),
                        data: bytes,
                        width_twips: w,
                        height_twips: h,
                        alt: String::new(),
                    }),
                );
                for section in &mut s.sections {
                    if section.start_block >= index && section.start_block != 0 {
                        section.start_block += 1;
                    }
                }
                s.selection = Selection::default();
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    fn supports_new(&self) -> bool {
        true
    }
    fn new_document(&mut self) -> Result<(), String> {
        self.doc = RichDocument::new();
        self.mode = Mode::Rich;
        self.rich_ext.clear();
        self.source_saves.clear();
        self.selection = (0, 0);
        self.snapshots.clear();
        Ok(())
    }
    /// File › New from Template…: the Mac's six document templates (`suite42_app::templates`).
    fn templates(&self) -> Vec<suite42_app::start::TemplateCard> {
        use suite42_app::templates::{cards, DOCUMENTS, DOCUMENT_CATEGORIES};
        cards(&DOCUMENTS, &DOCUMENT_CATEGORIES)
    }
    fn template_filters(&self) -> Vec<suite42_app::start::TemplateFilter> {
        vec![suite42_app::templates::category_filter(&suite42_app::templates::DOCUMENT_CATEGORIES)]
    }
    fn set_template_filter(&mut self, id: &str, index: usize) {
        suite42_app::templates::set_category(id, index);
    }
    /// A new untitled formatted document with the template's text (body in English, Russian or Turkish).
    fn new_from_template(&mut self, id: &str) -> Result<(), String> {
        let language = suite42_app::localization::current().code;
        let html = suite42_app::templates::document_html(id, language, suite42_app::templates::today()).ok_or("Choose a template")?;
        let doc = RichDocument::decode(html.as_bytes(), suite42_app::office::document_format("html")?).map_err(|e| e.to_string())?;
        doc.rich_edit_projection().map_err(|e| format!("Cannot safely display this document: {e}"))?;
        self.new_document()?;
        self.doc = doc;
        Ok(())
    }
    fn rich_ruler(&self) -> Option<suite42_app::RichRuler> {
        if !self.is_rich() {
            return None;
        }
        let (section, context) = self.ruler_context();
        let p = &self.doc.state().sections.get(section)?.page;
        let page = suite42_app::PrintGeometry {
            width_twips: p.width_twips.try_into().ok()?,
            height_twips: p.height_twips.try_into().ok()?,
            margin_left_twips: p.margin_left.try_into().ok()?,
            margin_top_twips: p.margin_top.try_into().ok()?,
            margin_right_twips: p.margin_right.try_into().ok()?,
            margin_bottom_twips: p.margin_bottom.try_into().ok()?,
        };
        let paragraph = context.map(|(_, p, _)| suite42_app::ParagraphRuler {
            left_twips: p.left_twips,
            right_twips: p.right_twips,
            first_line_twips: p.first_line_twips,
            tabs_twips: p.tabs_twips,
        });
        Some(suite42_app::RichRuler {
            page,
            zoom_percent: self.zoom_percent,
            paragraph,
        })
    }
    fn rich_ruler_action(&mut self, action: suite42_app::RichRulerAction) -> Result<(), String> {
        if !self.is_rich() {
            return Err("Ruler action unavailable".into());
        }
        use suite42_app::RichRulerAction::*;
        let (section, context) = self.ruler_context();
        let page = self.doc.state().sections[section].page.clone();
        match action {
            LeftMargin(v) | RightMargin(v) | TopMargin(v) | BottomMargin(v) => {
                let value = u32::try_from(v).map_err(|_| "Margin cannot be negative")?;
                let mut next = page.clone();
                match action {
                    LeftMargin(_) => next.margin_left = value,
                    RightMargin(_) => next.margin_right = value,
                    TopMargin(_) => next.margin_top = value,
                    BottomMargin(_) => next.margin_bottom = value,
                    _ => unreachable!(),
                };
                let horizontal = u64::from(next.margin_left)
                    + u64::from(next.margin_right)
                    + u64::from(next.column_gap) * u64::from(next.columns.saturating_sub(1))
                    + 720 * u64::from(next.columns);
                if horizontal > u64::from(next.width_twips)
                    || u64::from(next.margin_top) + u64::from(next.margin_bottom) + 720
                        > u64::from(next.height_twips)
                {
                    return Err("Margins must leave at least 36 points of usable space".into());
                }
                let selection = context.map(|(_, _, s)| s).unwrap_or_default();
                self.doc
                    .transact(|s| {
                        s.sections[section].page = next;
                        s.selection = selection;
                        Ok(())
                    })
                    .map_err(|e| e.to_string())?;
            }
            LeftIndent(v)
            | RightIndent(v)
            | FirstIndent(v)
            | AddTab(v)
            | MoveTab { to: v, .. }
            | RemoveTab(v) => {
                let (id, mut style, selection) = context.ok_or("Place the caret in a paragraph")?;
                let body = i64::from(page.width_twips)
                    - i64::from(page.margin_left)
                    - i64::from(page.margin_right)
                    - i64::from(page.column_gap) * i64::from(page.columns.saturating_sub(1));
                let body = body / i64::from(page.columns.max(1));
                match action {
                    LeftIndent(_) => style.left_twips = v,
                    RightIndent(_) => style.right_twips = v,
                    FirstIndent(_) => style.first_line_twips = v,
                    AddTab(_) => {
                        if i64::from(v) < 0 || i64::from(v) > body {
                            return Err("Tab stop is outside the text area".into());
                        }
                        style.tabs_twips.push(v);
                    }
                    MoveTab { from, .. } => {
                        if i64::from(v) < 0 || i64::from(v) > body {
                            return Err("Tab stop is outside the text area".into());
                        }
                        let index = style
                            .tabs_twips
                            .iter()
                            .position(|n| *n == from)
                            .ok_or("Tab stop no longer exists")?;
                        style.tabs_twips[index] = v;
                    }
                    RemoveTab(_) => {
                        style.tabs_twips.retain(|n| *n != v);
                    }
                    _ => unreachable!(),
                }
                if i64::from(style.left_twips) < -i64::from(page.margin_left)
                    || i64::from(style.right_twips) < -i64::from(page.margin_right)
                    || body - i64::from(style.left_twips) - i64::from(style.right_twips) < 720
                    || i64::from(style.left_twips) + i64::from(style.first_line_twips)
                        < -i64::from(page.margin_left)
                    || i64::from(style.left_twips) + i64::from(style.first_line_twips)
                        > body - i64::from(style.right_twips) - 720
                {
                    return Err("Indents must leave at least 36 points of text width".into());
                }
                style.tabs_twips.sort_unstable();
                style.tabs_twips.dedup();
                if style.tabs_twips.len() > 64 {
                    return Err("Too many tab stops".into());
                }
                self.doc
                    .set_paragraph_style(id, style, selection)
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
    fn uses_rich_edit(&self) -> bool {
        true
    }
    fn rich_text(&self) -> Option<Vec<u8>> {
        if !self.is_rich() {
            return self.mode_rich_text();
        }
        self.doc.rich_edit_projection().ok()
    }
    fn edit_rich_text(&mut self, bytes: &[u8], selection: (usize, usize)) -> Result<(), String> {
        if !self.is_rich() {
            return Err("This file is edited as text".into());
        }
        let removal = if win42::forward_delete_pressed() {
            doc42_core::rich::Removal::Forward
        } else {
            doc42_core::rich::Removal::Backward
        };
        let result = self
            .doc
            .apply_rich_edit_projection_tracked(bytes, selection, &review_author(), removal);
        if let Ok((_, true)) = result {
            self.reload_editor = true;
            let state = self.doc.state();
            let at = state
                .selection
                .focus
                .as_ref()
                .and_then(|p| self.doc.native_offset(p));
            if let Some(at) = at {
                self.requested_selection = Some((at, at));
                self.selection = (at, at);
                return Ok(());
            }
        }
        if let Err(error)=result{
            if let Some(directory)=std::env::var_os("OFF42_AUDIT_OUTPUT"){
                let directory=std::path::PathBuf::from(directory);
                let _=std::fs::write(directory.join("DOC42-rejected-projection.rtf"),bytes);
                if let Ok(source)=self.doc.encode(Format::Project){let _=std::fs::write(directory.join("DOC42-rejected-source.doc42"),source);}
            }
            return Err(error.to_string());
        }
        self.selection = selection;
        Ok(())
    }
    fn document_body(&self) -> Option<&State> {
        (self.is_rich() && !self.doc.can_edit_plain()).then(|| self.doc.state())
    }

    fn edit_paragraph(&mut self, id: u64, text: &str) -> Result<(), String> {
        if !self.is_rich() {
            return Err("No editable paragraph".into());
        }
        use doc42_core::rich::ops;
        let state = self.doc.state();
        if state.track_changes { return Err("Tracked text needs the review editor".into()); }
        let p = ops::paragraph(state, id).ok_or("Paragraph no longer exists")?;
        let before = ops::text(p);
        if before == text { return Ok(()); }
        let (range, replacement) = ops::text_delta(&before, text);
        let style = ops::style_at(p, range.start);
        self.doc.transact(|state| ops::replace_text(state, id, range, replacement, style)).map(|_| ()).map_err(|e| e.to_string())
    }

    fn prepare_rich_word(&mut self,native:&[u16],range:(usize,usize),replacement:&str)->Result<Vec<u8>,String>{
        if !self.is_rich(){return Err("Word correction unavailable".into());}
        self.pending_word=None;
        let word=native.get(range.0..range.1).and_then(|v|String::from_utf16(v).ok()).ok_or("Invalid word range")?;
        let edit=self.doc.prepare_word_edit(native,range,&word,replacement).map_err(|e|e.to_string())?;
        let projection=edit.projection().to_vec();self.pending_word=Some(edit);Ok(projection)
    }
    fn finish_rich_word(&mut self,commit:bool)->Result<(),String>{
        let edit=self.pending_word.take().ok_or("Word correction unavailable")?;
        if commit{self.doc.commit_word_edit(edit).map_err(|e|e.to_string())?;}Ok(())
    }
    fn take_rich_reload(&mut self) -> bool {
        std::mem::take(&mut self.reload_editor)
    }
    fn take_requested_rich_selection(&mut self) -> Option<(usize, usize)> {
        if !self.is_rich() {
            return self.take_host_requested();
        }
        self.requested_selection.take()
    }
    fn rich_selection_to_restore(&self) -> Option<(usize, usize)> {
        if !self.is_rich() {
            return self.host_selection();
        }
        let selection = &self.doc.state().selection;
        Some((
            self.doc
                .position_to_utf16(selection.anchor.as_ref()?)
                .ok()?,
            self.doc.position_to_utf16(selection.focus.as_ref()?).ok()?,
        ))
    }
    fn set_rich_selection(&mut self, s: (usize, usize)) {
        if !self.is_rich() {
            return self.set_host_selection(s);
        }
        self.selection = s;
    }
    fn open_formats(&self) -> Vec<FileFormat> {
        let mut formats = self.save_formats();
        // PDF is written as a copy; DOC42 does not open PDF files.
        formats.retain(|f| f.id != "source" && f.id != "pdf");
        // Word 97–2003 documents are read only; Save writes them as .docx.
        let at = formats.iter().position(|f| f.id == "docx").map_or(formats.len(), |i| i + 1);
        formats.insert(at, FileFormat { id: "doc", title: "Word 97–2003 document", extensions: &["doc"] });
        formats.push(Self::mode_open_format());
        formats
    }
    fn supports_recovery(&self)->bool{true}
    fn recovery_snapshot(&self)->Result<Option<suite42_app::recovery::Snapshot>,String>{
        if let Some(snapshot) = self.mode_recovery() {
            return Ok(Some(snapshot));
        }
        Ok(Some(suite42_app::recovery::Snapshot::new("doc42",self.doc.encode(Format::Project).map_err(|e|e.to_string())?)))
    }
    fn save_formats(&self) -> Vec<FileFormat> {
        vec![
            FileFormat {
                id: "doc42",
                title: "DOC42 project",
                extensions: &["doc42"],
            },
            FileFormat {
                id: "docx",
                title: "Word document (supported subset)",
                extensions: &["docx"],
            },
            FileFormat {
                id: "rtf",
                title: "Rich Text Format (supported subset)",
                extensions: &["rtf"],
            },
            FileFormat {
                id: "odt",
                title: "OpenDocument text",
                extensions: &["odt"],
            },
            FileFormat {
                id: "html",
                title: "HTML",
                extensions: &["html", "htm"],
            },
            FileFormat {
                id: "md",
                title: "Markdown",
                extensions: &["md", "markdown"],
            },
            FileFormat {
                id: "txt",
                title: "UTF-8 text",
                extensions: &["txt"],
            },
            FileFormat {
                id: "epub",
                title: "EPUB e-book",
                extensions: &["epub"],
            },
        ]
        .into_iter()
        .chain(self.mode_save_formats())
        .collect::<Vec<_>>()
        .into_iter()
        // An opened Word 97 file is saved as .docx: that format comes first, so Save As opens on it.
        .fold(Vec::new(), |mut formats, f| {
            if self.rich_ext == "doc" && self.is_rich() && f.id == "docx" {
                formats.insert(0, f);
            } else {
                formats.push(f);
            }
            formats
        })
    }
    fn can_save_in_place(&self) -> bool {
        // DOC42 does not write Word 97 files: Save goes through Save As (.docx).
        !(self.is_rich() && self.rich_ext == "doc")
    }
    fn save_writes_copy(&self, format: &str) -> bool {
        format == "pdf"
    }
    fn save_format_note(&self, format: &str, current: Option<&Path>) -> Option<String> {
        self.save_note(format, current)
    }
    fn continuous_layout(&self) -> Option<bool> {
        match &self.mode {
            Mode::Rich => Some(self.continuous || self.rich_ext == "epub"),
            // Markdown/HTML's formatted view is the Continuous view.
            Mode::Markup(m) if !m.markup_view && !self.pages_view => Some(true),
            _ => None,
        }
    }
    fn set_continuous_layout(&mut self, continuous: bool) {
        if self.is_rich() && continuous != self.continuous {
            let _ = self.view_action(if continuous { modes::VIEW_CONTINUOUS } else { modes::VIEW_PAGES });
        }
    }
    fn save_snapshot(&mut self, format: &str) -> Result<Option<(u64, Vec<u8>)>, String> {
        if let Some(result) = self.mode_save_bundle(format, None) {
            return result.map(|(revision, bundle)| Some((revision, bundle.main)));
        }
        if format == "pdf" {
            return self.rich_pdf("DOC42").map(Some);
        }
        let snapshot = self.doc.snapshot();
        let target = suite42_app::office::document_format(format)?;
        let bytes = if format == "epub" || modes::text_target(format) {
            // An e-book, HTML, Markdown or plain text has no place for a Word or OpenDocument package's own parts
            // (styles, settings, page setup) or for what else the format cannot hold (doc42-core `rich::convert`);
            // Save As shows that loss line before saving.
            RichDocument::export_snapshot(snapshot.clone(), target)
        } else {
            RichDocument::encode_snapshot(snapshot.clone(), target)
        }
        .map_err(|e| e.to_string())?;
        // The native host publishes synchronously; discard abandoned attempts.
        self.snapshots.clear();
        let revision = self.next_revision;
        self.next_revision = self
            .next_revision
            .checked_add(1)
            .ok_or("Revision overflow")?;
        self.snapshots.insert(revision, snapshot);
        Ok(Some((revision, bytes)))
    }
    fn save_bundle_to(
        &mut self,
        format: &str,
        path: &Path,
        is_current: bool,
    ) -> Result<Option<(u64, suite42_core::session::SaveBundle)>, String> {
        let saved = self.save_bundle_in(format, path, is_current)?;
        if let Some((revision, _)) = saved.as_ref().filter(|_| format != "pdf") {
            self.save_targets.insert(*revision, format.to_owned());
        }
        Ok(saved)
    }
    fn saved_snapshot(&mut self, revision: u64) {
        let target = self.save_targets.remove(&revision);
        self.save_targets.retain(|id, _| *id > revision);
        self.saved_revision(revision);
        if let Some(format) = target.filter(|_| self.is_rich()) {
            // Saved as another formatted format: the window now edits that file.
            self.rich_ext = format;
            if self.rich_ext == "epub" {
                self.continuous = true;
            }
        }
    }
    fn command_specs(&self) -> Vec<CommandSpec> {
        [
            (300, "Bold", Some("Ctrl+B")),
            (301, "Italic", Some("Ctrl+I")),
            (302, "Underline", Some("Ctrl+U")),
            (303, "Font…", None),
            (304, "Text color…", None),
            (305, "Align left", Some("Ctrl+L")),
            (306, "Center", Some("Ctrl+E")),
            (307, "Align right", Some("Ctrl+R")),
            (308, "Justify", Some("Ctrl+J")),
            (309, "Page setup…", None),
            (311, "Bulleted list", None),
            (312, "Numbered list", None),
            (313, "Insert table…", None),
            (314, "Paragraph spacing…", None),
            (315, "Print…", Some("Ctrl+P")),
            (316, "Print layout preview…", None),
            (317, "Zoom in", None),
            (318, "Zoom out", None),
            (319, "Edit header…", None),
            (320, "Edit footer…", None),
            (321, "Add table row…", None),
            (322, "Add table column…", None),
            (323, "Image size and description…", None),
            (324, "Delete table row…", None),
            (325, "Delete table column…", None),
            (326, "Heading level…", None),
            (327, "Table cell alignment…", None),
            (328, "Delete table…", None),
            (329, "Merge cells across row…", None),
            (330, "Split merged cell…", None),
            (331, "Table cell background…", None),
            (332, "Table cell border…", None),
            (333, "Table column width…", None),
            (334, "Merge rectangular cells…", None),
            (335, "Add comment…", None),
            (336, "Edit comment…", None),
            (337, "Delete comment…", None),
            (338, "List comments…", None),
            (339, "Go to comment…", None),
            (340, "Insert footnote…", None),
            (341, "Insert endnote…", None),
            (342, "Edit note…", None),
            (343, "Delete note…", None),
            (344, "List notes…", None),
            (345, "Go to note…", None),
            (346, "Insert table of contents", None),
            (347, "Update table of contents", None),
            (348, "Remove table of contents", None),
            (349, "Go to TOC heading", None),
            (350, "Insert or edit link…", None),
            (351, "Remove link", None),
            (352, "Add bookmark…", None),
            (353, "Go to bookmark…", None),
            (354, "Follow link", None),
            (355, "Delete bookmark…", None),
            (360, "Statistics…", None),
        ]
        .into_iter()
        .map(|(id, title, accelerator)| CommandSpec {
            id,
            title,
            accelerator,
            group: "Format",
        })
        .chain(
            [
                (370, "Track changes", Some("Ctrl+Shift+E")),
                (371, "Next change", None),
                (372, "Previous change", None),
                (373, "Accept change", None),
                (374, "Reject change", None),
                (375, "Accept all changes", None),
                (376, "Reject all changes", None),
            ]
            .into_iter()
            .map(|(id, title, accelerator)| CommandSpec {
                id,
                title,
                accelerator,
                group: "Review",
            }),
        )
        .chain(modes::command_specs())
        .collect()
    }
    fn command_state(&self, id: u16) -> CommandState {
        if let Some(state) = self.mode_command_state(id) {
            return state;
        }
        if (370..=376).contains(&id) {
            let any = !self.doc.state().revisions.is_empty();
            return CommandState {
                enabled: id == 370
                    || (any && (id >= 375 || self.revision_target(id).is_some())),
                checked: id == 370 && self.doc.state().track_changes,
            };
        }
        if id == NAVIGATOR {
            return CommandState { enabled: true, checked: self.navigator_open };
        }
        if id == 4 || id == 5 {
            return CommandState {
                enabled: if id == 4 {
                    self.doc.can_undo()
                } else {
                    self.doc.can_redo()
                },
                checked: false,
            };
        }
        if (346..=349).contains(&id) {
            let at = self.doc.position_from_utf16(self.selection.0).ok();
            return CommandState {
                enabled: match id {
                    346 => self.doc.state().blocks.iter().any(
                        |b| matches!(b, Block::Paragraph(p) if p.style.outline_level.is_some()),
                    ),
                    349 => at
                        .as_ref()
                        .and_then(|p| self.doc.toc_target(p.paragraph))
                        .is_some(),
                    _ => !self.doc.state().tables_of_contents.is_empty(),
                },
                checked: false,
            };
        }
        if (340..=345).contains(&id) {
            return CommandState {
                enabled: id == 340 || id == 341 || !self.doc.state().footnotes.is_empty(),
                checked: false,
            };
        }
        if (335..=339).contains(&id) {
            return CommandState {
                enabled: id == 335 || !self.doc.state().comments.is_empty(),
                checked: false,
            };
        }
        if id == 319 || id == 320 {
            return CommandState {
                enabled: self.header_input(id == 320).is_ok(),
                checked: false,
            };
        }
        if id == 317 || id == 318 {
            return CommandState {
                enabled: if id == 317 {
                    self.zoom_percent < 200
                } else {
                    self.zoom_percent > 25
                },
                checked: false,
            };
        }
        if id == 315 || id == 316 {
            // Printing and its preview go through the PDF layout, which takes every document.
            return CommandState {
                enabled: true,
                checked: id == 316 && self.print_preview && self.is_rich(),
            };
        }
        if id == 309
            || id == 310
            || id == 313
            || (321..=325).contains(&id)
            || id == 327
            || id == 328
        {
            return CommandState {
                enabled: true,
                checked: false,
            };
        }
        let style = self.selection_style().ok().map(|x| x.2);
        let paragraph = self
            .doc
            .position_from_utf16(self.selection.0)
            .ok()
            .and_then(|pos| {
                self.doc.state().blocks.iter().find_map(|b| match b {
                    Block::Paragraph(p) if p.id == pos.paragraph => Some(p),
                    _ => None,
                })
            });
        if id == 314 || id == 326 {
            return CommandState {
                enabled: paragraph.is_some(),
                checked: false,
            };
        }
        if (311..=312).contains(&id) {
            return CommandState {
                enabled: paragraph.is_some(),
                checked: paragraph
                    .and_then(|p| p.style.list.as_ref())
                    .is_some_and(|l| l.numbered == (id == 312)),
            };
        }
        if (305..=308).contains(&id) {
            return CommandState {
                enabled: paragraph.is_some(),
                checked: paragraph.is_some_and(|p| {
                    p.style.alignment
                        == match id {
                            305 => Alignment::Left,
                            306 => Alignment::Center,
                            307 => Alignment::Right,
                            _ => Alignment::Justify,
                        }
                }),
            };
        }
        CommandState {
            enabled: !(300..=304).contains(&id) || style.is_some(),
            checked: style.is_some_and(|s| match id {
                300 => s.bold,
                301 => s.italic,
                302 => s.underline,
                _ => false,
            }),
        }
    }
    fn multiline_input(&self, id: u16) -> bool {
        matches!(id, 335 | 336 | 338 | 340 | 341 | 342 | 344)
    }
    fn input_request(&self, id: u16) -> Option<suite42_app::InputRequest> {
        if let Some(request) = self.mode_input_request(id) {
            return request;
        }
        if id == 350 {
            return Some(suite42_app::InputRequest {
                title: "Insert or edit link",
                fields: vec![(
                    "Address (https://, http://, mailto:, or #bookmark)",
                    String::new(),
                )],
            });
        }
        if matches!(id, 352 | 353 | 355) {
            return Some(suite42_app::InputRequest {
                title: match id {
                    352 => "Add bookmark",
                    353 => "Go to bookmark",
                    _ => "Delete bookmark",
                },
                fields: vec![("Bookmark name", String::new())],
            });
        }
        if id == 340 || id == 341 {
            return Some(suite42_app::InputRequest {
                title: if id == 340 {
                    "Insert footnote"
                } else {
                    "Insert endnote"
                },
                fields: vec![("Note text", String::new())],
            });
        }
        if id == 342 {
            let first = self.doc.state().footnotes.first()?;
            let text = first
                .paragraphs
                .iter()
                .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>())
                .collect::<Vec<_>>()
                .join("\r\n");
            return Some(suite42_app::InputRequest {
                title: "Edit note",
                fields: vec![("Note text", text), ("Note number", "1".into())],
            });
        }
        if id == 343 || id == 345 {
            return Some(suite42_app::InputRequest {
                title: if id == 343 {
                    "Delete note"
                } else {
                    "Go to note anchor"
                },
                fields: vec![("Note number", "1".into())],
            });
        }
        if id == 344 {
            let list = self
                .doc
                .state()
                .footnotes
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    format!(
                        "{}: {} — {}",
                        i + 1,
                        if n.endnote { "Endnote" } else { "Footnote" },
                        n.paragraphs
                            .iter()
                            .flat_map(|p| p.runs.iter().map(|r| r.text.as_str()))
                            .collect::<String>()
                    )
                })
                .collect::<Vec<_>>()
                .join("\r\n");
            return Some(suite42_app::InputRequest {
                title: "Notes",
                fields: vec![("Notes", list)],
            });
        }
        if id == 335 {
            return Some(suite42_app::InputRequest {
                title: "Add comment to selection",
                fields: vec![("Comment", String::new()), ("Author", String::new())],
            });
        }
        if id == 336 {
            let first = self.doc.state().comments.first()?;
            return Some(suite42_app::InputRequest {
                title: "Edit comment",
                fields: vec![
                    ("Text", first.text.clone()),
                    ("Comment number", "1".into()),
                    (
                        "Resolved (yes/no)",
                        if first.resolved { "yes" } else { "no" }.into(),
                    ),
                ],
            });
        }
        if id == 337 || id == 339 {
            return Some(suite42_app::InputRequest {
                title: if id == 337 {
                    "Delete comment"
                } else {
                    "Go to comment"
                },
                fields: vec![("Comment number", "1".into())],
            });
        }
        if id == 338 {
            let list = self
                .doc
                .state()
                .comments
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    format!(
                        "{}: {} — {}{}",
                        i + 1,
                        c.author,
                        c.text.replace(['\r', '\n'], " "),
                        if c.resolved { " (resolved)" } else { "" }
                    )
                })
                .collect::<Vec<_>>()
                .join("\r\n");
            return Some(suite42_app::InputRequest {
                title: "Comments",
                fields: vec![("Comments", list)],
            });
        }
        if id == 319 || id == 320 {
            Some(suite42_app::InputRequest {
                title: if id == 319 {
                    "Header ({PAGE}, {PAGES})"
                } else {
                    "Footer ({PAGE}, {PAGES})"
                },
                fields: vec![("Text", self.header_input(id == 320).ok()?)],
            })
        } else if (321..=322).contains(&id) || (324..=325).contains(&id) {
            Some(suite42_app::InputRequest {
                title: match id {
                    321 => "Add table row",
                    322 => "Add table column",
                    324 => "Delete table row",
                    _ => "Delete table column",
                },
                fields: vec![
                    ("Table number", "1".into()),
                    ("Position (starts at 1)", "1".into()),
                ],
            })
        } else if id == 323 {
            Some(suite42_app::InputRequest {
                title: "Image size (points)",
                fields: vec![
                    ("Image number", "1".into()),
                    ("Width", "144".into()),
                    ("Height", "144".into()),
                    ("Description", String::new()),
                ],
            })
        } else if id == 313 {
            Some(suite42_app::InputRequest {
                title: "Insert table",
                fields: vec![("Rows", "2".into()), ("Columns", "2".into())],
            })
        } else if id == 334 {
            Some(suite42_app::InputRequest {
                title: "Merge cells (uses top-left cell style)",
                fields: vec![
                    ("Table number", "1".into()),
                    ("First row", "1".into()),
                    ("First column", "1".into()),
                    ("Last row", "2".into()),
                    ("Last column", "2".into()),
                ],
            })
        } else if id == 333 {
            Some(suite42_app::InputRequest {
                title: "Table column width (points)",
                fields: vec![
                    ("Table number", "1".into()),
                    ("Column", "1".into()),
                    ("Width", "72".into()),
                ],
            })
        } else if id == 332 {
            Some(suite42_app::InputRequest {
                title: "Cell border (0 removes; width in points)",
                fields: vec![
                    ("Table number", "1".into()),
                    ("Row", "1".into()),
                    ("Column", "1".into()),
                    ("Width (0.25 pt steps)", "1".into()),
                    ("Color (#RRGGBB)", "#000000".into()),
                ],
            })
        } else if id == 331 {
            Some(suite42_app::InputRequest {
                title: "Cell background (#RRGGBB or none)",
                fields: vec![
                    ("Table number", "1".into()),
                    ("Row", "1".into()),
                    ("Column", "1".into()),
                    ("Color", "#ffffff".into()),
                ],
            })
        } else if id == 329 || id == 330 {
            let mut fields = vec![
                ("Table number", "1".into()),
                ("Row", "1".into()),
                (
                    if id == 329 {
                        "First column"
                    } else {
                        "Merged cell column"
                    },
                    "1".into(),
                ),
            ];
            if id == 329 {
                fields.push(("Last column", "2".into()));
            }
            Some(suite42_app::InputRequest {
                title: if id == 329 {
                    "Merge cells (uses first cell's background and border)"
                } else {
                    "Split merged cell"
                },
                fields,
            })
        } else if id == 328 {
            Some(suite42_app::InputRequest {
                title: "Delete table",
                fields: vec![("Table number", "1".into())],
            })
        } else if id == 327 {
            Some(suite42_app::InputRequest {
                title: "Cell alignment (left, center, right, justify)",
                fields: vec![
                    ("Table number", "1".into()),
                    ("Row", "1".into()),
                    ("Column", "1".into()),
                    ("Alignment", "left".into()),
                ],
            })
        } else if id == 326 {
            let pos = self.doc.position_from_utf16(self.selection.0).ok()?;
            let p = self.doc.state().blocks.iter().find_map(|b| match b {
                Block::Paragraph(p) if p.id == pos.paragraph => Some(p),
                _ => None,
            })?;
            Some(suite42_app::InputRequest {
                title: "Heading level (0 = body, 1–9 = heading)",
                fields: vec![(
                    "Level",
                    p.style.outline_level.map_or(0, |n| n + 1).to_string(),
                )],
            })
        } else if id == 314 {
            let pos = self.doc.position_from_utf16(self.selection.0).ok()?;
            let p = self.doc.state().blocks.iter().find_map(|b| match b {
                Block::Paragraph(p) if p.id == pos.paragraph => Some(p),
                _ => None,
            })?;
            Some(suite42_app::InputRequest {
                title: "Paragraph spacing (points)",
                fields: vec![
                    ("Before", format!("{}", p.style.before_twips as f64 / 20.0)),
                    ("After", format!("{}", p.style.after_twips as f64 / 20.0)),
                    ("Line", if p.style.line_multiple_240 == 0 {
                        (f64::from(p.style.line_twips) / 20.0).to_string()
                    } else {
                        format!("{}%", f64::from(p.style.line_multiple_240) / 2.4)
                    }),
                ],
            })
        } else {
            None
        }
    }
    fn input_action(&mut self, id: u16, values: &[String]) -> Result<(), String> {
        if let Some(result) = self.mode_input_action(id, values) {
            return result;
        }
        if id == 350 {
            let target = values.first().ok_or("Missing link target")?.trim();
            if !target.is_ascii() {
                return Err("Use an ASCII or percent-encoded link address".into());
            }
            if target.len() > 4096
                || target.chars().any(|c| c.is_control() || c.is_whitespace())
                || !(target.starts_with("https://")
                    || target.starts_with("http://")
                    || target.starts_with("mailto:")
                    || target.starts_with('#'))
            {
                return Err("Use an http, https, mailto, or #bookmark address".into());
            }
            let (p, range, _, selection) = self.selection_style()?;
            self.doc
                .set_link(p, range, Some(target.into()), selection)
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if matches!(id, 352 | 353 | 355) {
            let name = values.first().ok_or("Missing bookmark name")?.trim();
            if name.is_empty() {
                return Err("Enter a bookmark name".into());
            }
            if id == 352 {
                let start = self
                    .doc
                    .position_from_utf16(self.selection.0.min(self.selection.1))
                    .map_err(|e| e.to_string())?;
                let end = self
                    .doc
                    .position_from_utf16(self.selection.0.max(self.selection.1))
                    .map_err(|e| e.to_string())?;
                self.doc
                    .add_bookmark(name.into(), start, end)
                    .map_err(|e| e.to_string())?;
            } else if id == 355 {
                self.doc.remove_bookmark(name).map_err(|e| e.to_string())?;
            } else {
                let bookmark = self
                    .doc
                    .state()
                    .bookmarks
                    .iter()
                    .find(|b| b.name == name)
                    .ok_or("Bookmark not found")?;
                let offset = self
                    .doc
                    .position_to_utf16(&bookmark.start)
                    .map_err(|e| e.to_string())?;
                self.selection = (offset, offset);
                self.requested_selection = Some((offset, offset));
            }
            return Ok(());
        }
        if id == 340 || id == 341 {
            if values.len() != 1 {
                return Err("Invalid note".into());
            }
            let at = self
                .doc
                .position_from_utf16(self.selection.0.min(self.selection.1))
                .map_err(|e| e.to_string())?;
            self.doc
                .add_note(at, values[0].clone(), id == 341)
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if id == 344 {
            return Ok(());
        }
        if matches!(id, 342 | 343 | 345) {
            let expected = if id == 342 { 2 } else { 1 };
            if values.len() != expected {
                return Err("Invalid note selection".into());
            }
            let index = values[if id == 342 { 1 } else { 0 }]
                .parse::<usize>()
                .map_err(|_| "Invalid note number")?
                .checked_sub(1)
                .ok_or("Numbers start at 1")?;
            let note = self
                .doc
                .state()
                .footnotes
                .get(index)
                .cloned()
                .ok_or("Note not found")?;
            match id {
                342 => {
                    self.doc
                        .edit_note(note.id, values[0].clone())
                        .map_err(|e| e.to_string())?;
                }
                343 => {
                    self.doc.delete_note(note.id).map_err(|e| e.to_string())?;
                }
                _ => {
                    let pos = self
                        .doc
                        .position_to_utf16(&note.at)
                        .map_err(|e| e.to_string())?;
                    self.selection = (pos, pos);
                    self.requested_selection = Some((pos, pos));
                }
            }
            return Ok(());
        }
        if id == 335 {
            if values.len() != 2 {
                return Err("Invalid comment".into());
            }
            let first = self.selection.0.min(self.selection.1);
            let last = self.selection.0.max(self.selection.1);
            let start = self
                .doc
                .position_from_utf16(first)
                .map_err(|e| e.to_string())?;
            let end = self
                .doc
                .position_from_utf16(last)
                .map_err(|e| e.to_string())?;
            self.doc
                .add_comment(start, end, values[1].clone(), values[0].clone())
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if id == 338 {
            return Ok(());
        }
        if matches!(id, 336 | 337 | 339) {
            let required = if id == 336 { 3 } else { 1 };
            if values.len() != required {
                return Err("Invalid comment selection".into());
            }
            let index = values[if id == 336 { 1 } else { 0 }]
                .parse::<usize>()
                .map_err(|_| "Invalid comment number")?
                .checked_sub(1)
                .ok_or("Numbers start at 1")?;
            let comment = self
                .doc
                .state()
                .comments
                .get(index)
                .cloned()
                .ok_or("Comment not found")?;
            match id {
                336 => {
                    let resolved = match values[2].trim().to_ascii_lowercase().as_str() {
                        "yes" => true,
                        "no" => false,
                        _ => return Err("Enter yes or no".into()),
                    };
                    self.doc
                        .edit_comment(comment.id, values[0].clone(), resolved)
                        .map_err(|e| e.to_string())?;
                }
                337 => {
                    self.doc
                        .delete_comment(comment.id)
                        .map_err(|e| e.to_string())?;
                }
                _ => {
                    let start = self
                        .doc
                        .position_to_utf16(&comment.start)
                        .map_err(|e| e.to_string())?;
                    let end = self
                        .doc
                        .position_to_utf16(&comment.end)
                        .map_err(|e| e.to_string())?;
                    self.selection = (start, end);
                    self.requested_selection = Some((start, end));
                }
            }
            return Ok(());
        }
        if id == 319 || id == 320 {
            if values.len() != 1 {
                return Err("Invalid header/footer input".into());
            }
            return self.set_header_input(id == 320, &values[0]);
        }
        if id == 323 {
            if values.len() != 4 {
                return Err("Invalid image size".into());
            }
            let n = values[0]
                .parse::<usize>()
                .map_err(|_| "Invalid image number")?;
            let parse = |v: &str| -> Result<u32, String> {
                let x = v.parse::<f64>().map_err(|_| "Invalid image size")?;
                if !x.is_finite() || !(1.0..=10000.0).contains(&x) {
                    return Err("Image size must be 1–10000 points".into());
                }
                Ok((x * 20.0).round() as u32)
            };
            let (width, height) = (parse(&values[1])?, parse(&values[2])?);
            if n == 0 {
                return Err("Image numbers start at 1".into());
            }
            self.doc
                .transact(|s| {
                    let image = s
                        .blocks
                        .iter_mut()
                        .filter_map(|b| {
                            if let Block::Image(i) = b {
                                Some(i)
                            } else {
                                None
                            }
                        })
                        .nth(n - 1)
                        .ok_or(doc42_core::rich::Error::Invalid("Image not found".into()))?;
                    image.width_twips = width;
                    image.height_twips = height;
                    image.alt = values[3].clone();
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if (321..=322).contains(&id) || (324..=325).contains(&id) {
            if values.len() != 2 {
                return Err("Invalid table position".into());
            }
            let parse = |value: &str| -> Result<usize, String> {
                value
                    .parse::<usize>()
                    .map_err(|_| "Invalid table position")?
                    .checked_sub(1)
                    .ok_or_else(|| "Numbers start at 1".into())
            };
            let (table, position) = (parse(&values[0])?, parse(&values[1])?);
            let table_id = self
                .doc
                .state()
                .blocks
                .iter()
                .filter_map(|b| {
                    if let Block::Table(t) = b {
                        Some(t.id)
                    } else {
                        None
                    }
                })
                .nth(table)
                .ok_or("Table not found")?;
            self.doc
                .edit_table_structure(
                    table_id,
                    id == 321 || id == 324,
                    id == 321 || id == 322,
                    position,
                )
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if id == 334 {
            if values.len() != 5 {
                return Err("Invalid merge selection".into());
            }
            let parse = |value: &str| -> Result<usize, String> {
                value
                    .parse::<usize>()
                    .map_err(|_| "Invalid table position")?
                    .checked_sub(1)
                    .ok_or_else(|| "Numbers start at 1".into())
            };
            let index = parse(&values[0])?;
            let id = self
                .doc
                .state()
                .blocks
                .iter()
                .filter_map(|b| {
                    if let Block::Table(t) = b {
                        Some(t.id)
                    } else {
                        None
                    }
                })
                .nth(index)
                .ok_or("Table not found")?;
            self.doc
                .merge_table_rectangle(
                    id,
                    parse(&values[1])?,
                    parse(&values[2])?,
                    parse(&values[3])?,
                    parse(&values[4])?,
                )
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if id == 333 {
            if values.len() != 3 {
                return Err("Invalid column width".into());
            }
            let parse = |value: &str| -> Result<usize, String> {
                value
                    .parse::<usize>()
                    .map_err(|_| "Invalid table position")?
                    .checked_sub(1)
                    .ok_or_else(|| "Numbers start at 1".into())
            };
            let (table, col) = (parse(&values[0])?, parse(&values[1])?);
            let width = values[2]
                .parse::<f64>()
                .map_err(|_| "Invalid column width")?;
            if !width.is_finite() || !(1.0..=10000.0).contains(&width) {
                return Err("Width must be 1–10000 points".into());
            }
            self.doc
                .transact(|s| {
                    let t = s
                        .blocks
                        .iter_mut()
                        .filter_map(|b| {
                            if let Block::Table(t) = b {
                                Some(t)
                            } else {
                                None
                            }
                        })
                        .nth(table)
                        .ok_or(doc42_core::rich::Error::Invalid("Table not found".into()))?;
                    let count = t.rows.first().map_or(0, Vec::len);
                    if col >= count {
                        return Err(doc42_core::rich::Error::Invalid(
                            "Table column not found".into(),
                        ));
                    }
                    if t.column_widths_twips.is_empty() {
                        t.column_widths_twips = vec![1440; count];
                    }
                    t.column_widths_twips[col] = (width * 20.0).round() as u32;
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if id == 332 {
            if values.len() != 5 {
                return Err("Invalid cell border".into());
            }
            let parse = |value: &str| -> Result<usize, String> {
                value
                    .parse::<usize>()
                    .map_err(|_| "Invalid table position")?
                    .checked_sub(1)
                    .ok_or_else(|| "Numbers start at 1".into())
            };
            let (table, row, col) = (parse(&values[0])?, parse(&values[1])?, parse(&values[2])?);
            let width = values[3]
                .parse::<f64>()
                .map_err(|_| "Invalid border width")?;
            if !width.is_finite()
                || !(0.0..=3276.75).contains(&width)
                || (width * 4.0).fract().abs() > 0.000001
            {
                return Err("Use a width in 0.25 point steps".into());
            }
            let raw = values[4].trim().strip_prefix('#').ok_or("Use #RRGGBB")?;
            if raw.len() != 6 {
                return Err("Use #RRGGBB".into());
            }
            let color = u32::from_str_radix(raw, 16).map_err(|_| "Use #RRGGBB")?;
            let border = if width == 0.0 {
                None
            } else {
                Some(doc42_core::rich::Border {
                    width_twips: (width * 20.0).round() as u16,
                    color,
                })
            };
            let (table_id, row, col) = self.table_anchor(table, row, col)?;
            self.doc
                .transact(|s| {
                    let target = s
                        .blocks
                        .iter_mut()
                        .find_map(|b| match b {
                            Block::Table(t) if t.id == table_id => Some(&mut t.rows[row][col]),
                            _ => None,
                        })
                        .ok_or(doc42_core::rich::Error::Invalid("Table not found".into()))?;
                    target.border = border;
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if id == 331 {
            if values.len() != 4 {
                return Err("Invalid cell background".into());
            }
            let parse = |value: &str| -> Result<usize, String> {
                value
                    .parse::<usize>()
                    .map_err(|_| "Invalid table position")?
                    .checked_sub(1)
                    .ok_or_else(|| "Numbers start at 1".into())
            };
            let (table, row, col) = (parse(&values[0])?, parse(&values[1])?, parse(&values[2])?);
            let value = values[3].trim();
            let fill = if value.eq_ignore_ascii_case("none") {
                None
            } else {
                let hex = value.strip_prefix('#').ok_or("Use #RRGGBB or none")?;
                if hex.len() != 6 {
                    return Err("Use #RRGGBB or none".into());
                }
                Some(u32::from_str_radix(hex, 16).map_err(|_| "Use #RRGGBB or none")?)
            };
            let (table_id, row, col) = self.table_anchor(table, row, col)?;
            self.doc
                .transact(|s| {
                    let target = s
                        .blocks
                        .iter_mut()
                        .find_map(|b| match b {
                            Block::Table(t) if t.id == table_id => Some(&mut t.rows[row][col]),
                            _ => None,
                        })
                        .ok_or(doc42_core::rich::Error::Invalid("Table not found".into()))?;
                    target.fill = fill;
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if id == 329 || id == 330 {
            if values.len() != if id == 329 { 4 } else { 3 } {
                return Err("Invalid merge selection".into());
            }
            let parse = |value: &str| -> Result<usize, String> {
                value
                    .parse::<usize>()
                    .map_err(|_| "Invalid table position")?
                    .checked_sub(1)
                    .ok_or_else(|| "Numbers start at 1".into())
            };
            let (index, row, col) = (parse(&values[0])?, parse(&values[1])?, parse(&values[2])?);
            let id_table = self
                .doc
                .state()
                .blocks
                .iter()
                .filter_map(|b| {
                    if let Block::Table(t) = b {
                        Some(t.id)
                    } else {
                        None
                    }
                })
                .nth(index)
                .ok_or("Table not found")?;
            if id == 329 {
                self.doc
                    .merge_table_cells(id_table, row, col, parse(&values[3])?)
                    .map_err(|e| e.to_string())?;
            } else {
                self.doc
                    .split_table_cell(id_table, row, col)
                    .map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        if id == 328 {
            if values.len() != 1 {
                return Err("Invalid table number".into());
            }
            let n = values[0]
                .parse::<usize>()
                .map_err(|_| "Invalid table number")?;
            if n == 0 {
                return Err("Table numbers start at 1".into());
            }
            self.doc
                .transact(|s| {
                    let index = s
                        .blocks
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| matches!(b, Block::Table(_)))
                        .nth(n - 1)
                        .map(|(i, _)| i)
                        .ok_or(doc42_core::rich::Error::Invalid("Table not found".into()))?;
                    if s.blocks.len() == 1
                        || s.sections.iter().any(|section| {
                            section.start_block == index
                                && index != 0
                                && index + 1 == s.blocks.len()
                        })
                    {
                        return Err(doc42_core::rich::Error::Unsupported(
                            "Cannot delete the only block in a section".into(),
                        ));
                    }
                    s.blocks.remove(index);
                    for section in &mut s.sections {
                        if section.start_block > index {
                            section.start_block -= 1;
                        }
                    }
                    s.selection = Selection::default();
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if id == 327 {
            if values.len() != 4 {
                return Err("Invalid cell alignment".into());
            }
            let parse = |value: &str| -> Result<usize, String> {
                let n = value
                    .parse::<usize>()
                    .map_err(|_| "Invalid table position")?;
                n.checked_sub(1).ok_or_else(|| "Numbers start at 1".into())
            };
            let (table, row, col) = (parse(&values[0])?, parse(&values[1])?, parse(&values[2])?);
            let alignment = match values[3].trim().to_ascii_lowercase().as_str() {
                "left" => Alignment::Left,
                "center" => Alignment::Center,
                "right" => Alignment::Right,
                "justify" => Alignment::Justify,
                _ => return Err("Choose left, center, right or justify".into()),
            };
            let (table_id, row, col) = self.table_anchor(table, row, col)?;
            self.doc
                .transact(|s| {
                    let cell = s
                        .blocks
                        .iter_mut()
                        .find_map(|b| match b {
                            Block::Table(t) if t.id == table_id => Some(&mut t.rows[row][col]),
                            _ => None,
                        })
                        .ok_or(doc42_core::rich::Error::Invalid("Table not found".into()))?;
                    for p in &mut cell.paragraphs {
                        p.style.alignment = alignment;
                    }
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if id == 326 {
            if values.len() != 1 {
                return Err("Invalid heading level".into());
            }
            let level = values[0]
                .parse::<u8>()
                .map_err(|_| "Invalid heading level")?;
            if level > 9 {
                return Err("Choose a level from 0 to 9".into());
            }
            let anchor = self
                .doc
                .position_from_utf16(self.selection.0)
                .map_err(|e| e.to_string())?;
            let focus = self
                .doc
                .position_from_utf16(self.selection.1)
                .map_err(|e| e.to_string())?;
            let mut style = self
                .doc
                .state()
                .blocks
                .iter()
                .find_map(|b| match b {
                    Block::Paragraph(p) if p.id == anchor.paragraph => Some(p.style.clone()),
                    _ => None,
                })
                .ok_or("Paragraph not found")?;
            style.outline_level = level.checked_sub(1);
            self.doc
                .set_paragraph_style(
                    anchor.paragraph,
                    style,
                    Selection {
                        anchor: Some(anchor),
                        focus: Some(focus),
                    },
                )
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if id == 314 {
            if values.len() != 3 {
                return Err("Invalid spacing".into());
            }
            let points = |value: &str| -> Result<u32, String> {
                let n = value.trim().parse::<f64>().map_err(|_| "Invalid spacing")?;
                if !n.is_finite() || !(0.0..=10000.0).contains(&n) {
                    return Err("Spacing must be 0–10000 points".into());
                }
                Ok((n * 20.0).round() as u32)
            };
            let before = points(&values[0])?;
            let after = points(&values[1])?;
            let (line, multiple) = if let Some(percent) = values[2].trim().strip_suffix('%') {
                let units = (percent.trim().parse::<f64>().map_err(|_| "Invalid spacing")? * 2.4).round();
                if !(1.0..=f64::from(i32::MAX)).contains(&units) {
                    return Err("Invalid relative line height".into());
                }
                (0, units as u32)
            } else {
                (points(&values[2])? as i32, 0)
            };
            let pos = self
                .doc
                .position_from_utf16(self.selection.0)
                .map_err(|e| e.to_string())?;
            let focus = self
                .doc
                .position_from_utf16(self.selection.1)
                .map_err(|e| e.to_string())?;
            let mut style = self
                .doc
                .state()
                .blocks
                .iter()
                .find_map(|b| match b {
                    Block::Paragraph(p) if p.id == pos.paragraph => Some(p.style.clone()),
                    _ => None,
                })
                .ok_or("Paragraph not found")?;
            style.before_twips = before;
            style.after_twips = after;
            if (style.line_twips, style.line_multiple_240) != (line, multiple) {
                style.line_twips = line;
                style.line_multiple_240 = multiple;
                style.odt_extra.remove("fo:line-height");
            }
            self.doc
                .set_paragraph_style(
                    pos.paragraph,
                    style,
                    Selection {
                        anchor: Some(pos),
                        focus: Some(focus),
                    },
                )
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if id != 313 || values.len() != 2 {
            return Err("Invalid table input".into());
        }
        let rows = values[0].parse::<usize>().map_err(|_| "Invalid rows")?;
        let cols = values[1].parse::<usize>().map_err(|_| "Invalid columns")?;
        if !(1..=50).contains(&rows) || !(1..=20).contains(&cols) {
            return Err("Choose 1–50 rows and 1–20 columns".into());
        }
        let paragraph = self
            .doc
            .position_from_utf16(self.selection.1)
            .ok()
            .map(|p| p.paragraph);
        self.doc
            .transact(|s| {
                let index = s
                    .blocks
                    .iter()
                    .position(|b| matches!(b,Block::Paragraph(p) if Some(p.id)==paragraph))
                    .map_or(s.blocks.len(), |i| i + 1);
                let table_id = s.next_id;
                s.next_id = s
                    .next_id
                    .checked_add(1)
                    .ok_or(doc42_core::rich::Error::Limit)?;
                let mut table_rows = Vec::new();
                for _ in 0..rows {
                    let mut cells = Vec::new();
                    for _ in 0..cols {
                        let id = s.next_id;
                        s.next_id = s
                            .next_id
                            .checked_add(1)
                            .ok_or(doc42_core::rich::Error::Limit)?;
                        cells.push(Cell {
                            paragraphs: vec![Paragraph {
                                id,
                                style: ParagraphStyle::default(),
                                runs: vec![Run {
                                    text: String::new(),
                                    style: TextStyle::default(),
                                    link: None,
                                }],
                            }],
                            row_span: 1,
                            col_span: 1,
                            border: None,
                            fill: None,
                        });
                    }
                    table_rows.push(cells);
                }
                s.blocks.insert(
                    index,
                    Block::Table(Table {
                        column_widths_twips: Vec::new(),
                        id: table_id,
                        rows: table_rows,
                    }),
                );
                for section in &mut s.sections {
                    if section.start_block >= index && section.start_block != 0 {
                        section.start_block += 1;
                    }
                }
                s.selection = Selection::default();
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    fn page_layout(&self) -> Option<suite42_app::RichPrint> {
        if !self.is_rich() {
            return None;
        }
        self.rich_print()
    }
    /// Documents print the shared doc42-core layout as a PDF on every host, so the sheets match the Pages view and
    /// Save As PDF. Text and Markdown/HTML files print their laid-out pages: as scenes on Windows, as the same pages'
    /// PDF on Linux (whose host prints PDF through CUPS).
    fn print_job(&self, id: u16) -> Option<suite42_app::PrintJob> {
        if !self.is_rich() {
            if cfg!(not(windows)) && id == 315 {
                return self.mode_pdf().ok().map(|pdf| suite42_app::PrintJob::ActualSizePdf(pdf.into()));
            }
            return self.mode_print_job(id);
        }
        if id == 315 {
            self.document_print_job()
        } else {
            None
        }
    }
    fn font_choice(&self, id: u16) -> Option<suite42_app::FontChoice> {
        if id != 303 || !self.is_rich() {
            return None;
        }
        let (_, _, style, _) = self.selection_style().ok()?;
        let c = style.color.unwrap_or(0);
        Some(suite42_app::FontChoice {
            family: style.font.clone(),
            points: f64::from(style.size_half_points) / 2.0,
            bold: style.bold,
            italic: style.italic,
            underline: style.underline,
            color: [(c >> 16) as u8, (c >> 8) as u8, c as u8],
        })
    }
    fn dialog_request(&self, id: u16) -> Option<DialogRequest> {
        if !self.is_rich() {
            return None;
        }
        match id {
            360 => Some(DialogRequest::RichTextStatistics {
                title: "Statistics",
                text: format!("{}\n{}", suite42_app::localization::text("Document"), statistics_text(self.doc.statistics())),
                describe: |units| {
                    let stats = doc42_core::rich::TextStatistics::from_native_selection(units)?;
                    Some(format!("{}\n{}", suite42_app::localization::text("Selection"), statistics_text(stats)))
                },
            }),
            303 => Some(DialogRequest::Font),
            304 => Some(DialogRequest::Color([0, 0, 0])),
            309 => {
                let p = &self.doc.state().sections[0].page;
                let hmm = |v: u32| -> i32 {
                    ((u64::from(v) * 127 + 36) / 72).min(i32::MAX as u64) as i32
                };
                Some(DialogRequest::PageSetup(suite42_app::PageMargins {
                    left: hmm(p.margin_left),
                    top: hmm(p.margin_top),
                    right: hmm(p.margin_right),
                    bottom: hmm(p.margin_bottom),
                    paper_width: hmm(p.width_twips),
                    paper_height: hmm(p.height_twips),
                }))
            }
            _ => None,
        }
    }
    fn dialog_result(&mut self, id: u16, result: DialogResult) -> Result<(), String> {
        if !self.is_rich() {
            return Err("Not available for this file".into());
        }
        if let (309, DialogResult::PageSetup(p)) = (id, &result) {
            let twips = |v: i32| -> Result<u32, String> {
                if v < 0 {
                    return Err("Negative page setting".into());
                }
                Ok(((v as u64 * 72 + 63) / 127) as u32)
            };
            let (w, h, l, r, t, b) = (
                twips(p.paper_width)?,
                twips(p.paper_height)?,
                twips(p.left)?,
                twips(p.right)?,
                twips(p.top)?,
                twips(p.bottom)?,
            );
            self.doc
                .transact(|s| {
                    let page = &mut s.sections[0].page;
                    page.width_twips = w;
                    page.height_twips = h;
                    page.margin_left = l;
                    page.margin_right = r;
                    page.margin_top = t;
                    page.margin_bottom = b;
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        let (_, _, mut style, _) = self.selection_style()?;
        match (id, result) {
            (303, DialogResult::Font(f)) => {
                if !f.points.is_finite() || !(1.0..=32767.0).contains(&(f.points * 2.0)) {
                    return Err("Invalid font size".into());
                }
                style.font = f.family;
                style.size_half_points = (f.points * 2.0).round() as u16;
                style.bold = f.bold;
                style.italic = f.italic;
                style.underline = f.underline;
                style.theme_color = None;
                style.theme_tint = None;
                style.theme_shade = None;
                style.color = Some(
                    (u32::from(f.color[0]) << 16)
                        | (u32::from(f.color[1]) << 8)
                        | u32::from(f.color[2]),
                );
            }
            (304, DialogResult::Color(c)) => {
                style.theme_color = None;
                style.theme_tint = None;
                style.theme_shade = None;
                style.color =
                    Some((u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]))
            }
            _ => return Err("Invalid dialog response".into()),
        };
        self.apply_style(style)
    }
    fn view_actions(&self) -> &'static [(u16, &'static str)] {
        // The same list for every file: the Windows menu bar is built once per window.
        // Pages / Continuous / Text take their shortcuts from `command_specs`; a file's other views are disabled.
        &[
            (modes::VIEW_PAGES, "Pages"),
            (modes::VIEW_CONTINUOUS, "Continuous"),
            (modes::VIEW_TEXT, "Text"),
            (NAVIGATOR, "Navigator"),
            (modes::WRAP_LINES, "Wrap Lines"),
        ]
    }
    fn live_rich_sidebar(&self) -> bool {
        self.navigator_open && self.is_rich()
    }
    fn rich_sidebar_selection(&self, index: usize, native: &[u16]) -> Result<Option<(usize, usize)>, String> {
        let rows = self.navigator_rows.borrow();
        let Some(target) = rows.get(index).and_then(|entry| entry.target.as_ref()) else {
            return Ok(None);
        };
        match target {
            navigator::Target::Text(start, end) => self.doc.native_text_range(native, start, end),
            navigator::Target::Image(image) => self.doc.native_image_range(native, *image),
        }.map(Some).map_err(|error| error.to_string())
    }
    fn items(&self) -> Vec<String> {
        let entries = if self.navigator_open && self.is_rich() { navigator::entries(self.doc.state()) } else { Vec::new() };
        let labels = entries.iter().map(|entry| entry.label.clone()).collect();
        self.navigator_rows.replace(entries);
        labels
    }
    fn selected(&self) -> usize {
        usize::MAX
    }
    fn list_visible(&self) -> bool {
        self.navigator_open && self.is_rich()
    }
    fn text(&self) -> String {
        if let Some(text) = self.mode_text() {
            // The text editor keeps the file's own line breaks; the formatted view is shown from its blocks.
            return text;
        }
        suite42_app::to_native_text(&self.visible_text())
    }
    fn status(&self) -> String {
        if let Some(status) = self.mode_status() {
            return status;
        }
        let headers = self
            .doc
            .state()
            .sections
            .iter()
            .any(|s| !s.header.is_empty() || !s.footer.is_empty());
        let review = match (self.doc.state().track_changes, self.doc.state().revisions.len()) {
            (false, 0) => String::new(),
            (on, count) => format!(
                "{}{}",
                if on { " · Track changes" } else { "" },
                if count > 0 { format!(" · {count} changes") } else { String::new() }
            ),
        };
        let label = self.rich_format_label();
        format!(
            // The zoom is the status bar's own control; it is not repeated here.
            "{}{} words{review}{}{}{}",
            if label.is_empty() { String::new() } else { format!("{label} · ") },
            self.doc.statistics().words,
            if headers {
                " · header/footer stored; body view"
            } else {
                ""
            },
            if self.doc.state().footnotes.is_empty() {
                String::new()
            } else if !self.note_layout_supported() {
                format!(
                    " · {} notes (printing unavailable for this layout)",
                    self.doc.state().footnotes.len()
                )
            } else {
                format!(
                    " · {} notes (markers shown in print)",
                    self.doc.state().footnotes.len()
                )
            },
            if self
                .doc
                .state()
                .tables_of_contents
                .iter()
                .any(|t| t.docx_cached.is_some()
                    || t.odt_cached
                        .as_ref()
                        .is_some_and(|c| c.has_pages && !c.needs_refresh))
            {
                " · TOC page numbers are imported cache"
            } else {
                ""
            }
        )
    }
    fn dirty(&self) -> bool {
        self.mode_dirty().unwrap_or_else(|| self.doc.is_dirty())
    }
    fn can_undo(&self) -> bool {
        self.mode_can_undo().unwrap_or_else(|| self.doc.can_undo())
    }
    fn can_redo(&self) -> bool {
        self.mode_can_redo().unwrap_or_else(|| self.doc.can_redo())
    }
    fn open(&mut self, p: &Path) -> Result<(), String> {
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut data = Vec::new();
        std::fs::File::open(p)
            .map_err(|e| e.to_string())?
            .take(16 * 1024 * 1024 + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() > 16 * 1024 * 1024 {
            return Err("The file exceeds the 16 MB limit".into());
        }
        if self.open_text_modes(p, &data, &ext) {
            self.apply_markup_view_preference();
            return Ok(());
        }
        self.open_rich_data(p, &data, &ext)
    }
    fn save(&mut self, p: &Path) -> Result<(), String> {
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !self.is_rich() {
            let format = self
                .save_formats()
                .into_iter()
                .find(|f| f.extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext)))
                .ok_or_else(|| format!("DOC42 cannot save .{ext} files"))?;
            let (revision, bundle) = self.mode_save_bundle(format.id, Some(p)).ok_or("Not a text file")??;
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(p).map_err(|e| e.to_string())?;
            f.write_all(&bundle.main).map_err(|e| e.to_string())?;
            self.mode_saved(revision);
            return Ok(());
        }
        let bytes = self
            .doc
            .encode(suite42_app::office::document_format(&ext)?)
            .map_err(|e| e.to_string())?;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)
            .map_err(|e| e.to_string())?;
        f.write_all(&bytes).map_err(|e| e.to_string())?;
        self.doc.mark_saved();
        Ok(())
    }
    fn edit(&mut self, s: String) -> Result<(), String> {
        if !self.is_rich() {
            return self.mode_edit(&s, true);
        }
        self.doc
            .set_plain_editor_text(&suite42_app::from_native_text(&s))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    fn select(&mut self, _: usize) {}
    fn take_external_url(&mut self) -> Option<String> {
        self.external_url.take()
    }
    fn action(&mut self, id: u16) -> Result<(), String> {
        if !matches!(id, 316..=318) {
            // Any other command (a view, Undo, an edit) leaves Print layout preview.
            self.print_preview = false;
        }
        if let Some(result) = self.mode_action(id) {
            return result;
        }
        if id == 316 {
            if cfg!(windows) {
                // Windows: the printed pages, read-only (they were RichEdit's own pagination before, which differed
                // from what is printed).
                return self.open_print_preview();
            }
            // Linux: the preview is the Pages view, laid out as printed.
            return self.view_action(modes::VIEW_PAGES);
        }
        match id {
            370 => {
                let on = !self.doc.state().track_changes;
                self.doc.set_track_changes(on).map_err(|e| e.to_string())?;
            }
            371..=374 => {
                let (revision, insertion, native) =
                    self.revision_target(id).ok_or("No tracked change")?;
                match id {
                    371 | 372 => {
                        let (start, end) = native.ok_or("This change is not in body text")?;
                        self.selection = (start, end);
                        self.requested_selection = Some((start, end));
                    }
                    _ => {
                        if id == 373 {
                            self.doc.accept_revision(revision)
                        } else {
                            self.doc.reject_revision(revision)
                        }
                        .map_err(|e| e.to_string())?;
                        let removed = (id == 373) != insertion;
                        if let Some((start, end)) = native {
                            let at = if removed { start } else { end };
                            self.selection = (at, at);
                            self.requested_selection = Some((at, at));
                        }
                    }
                }
            }
            375 | 376 => {
                self.doc
                    .resolve_all_revisions(id == 375)
                    .map_err(|e| e.to_string())?;
            }
            NAVIGATOR => {
                self.navigator_open = !self.navigator_open;
            }
            351 => {
                let (p, range, _, selection) = self.selection_style()?;
                self.doc
                    .set_link(p, range, None, selection)
                    .map_err(|e| e.to_string())?;
            }
            354 => {
                let position = self
                    .doc
                    .position_from_utf16(self.selection.0)
                    .map_err(|e| e.to_string())?;
                let paragraph = self
                    .doc
                    .state()
                    .blocks
                    .iter()
                    .find_map(|b| match b {
                        Block::Paragraph(p) if p.id == position.paragraph => Some(p),
                        _ => None,
                    })
                    .ok_or("Place the caret in a link")?;
                let mut offset = 0;
                let target = paragraph
                    .runs
                    .iter()
                    .find_map(|r| {
                        let start = offset;
                        offset += r.text.len();
                        (position.offset >= start && position.offset < offset)
                            .then_some(r.link.as_deref())
                            .flatten()
                    })
                    .ok_or("Place the caret in a link")?
                    .to_owned();
                if let Some(name) = target.strip_prefix('#') {
                    let bookmark = self
                        .doc
                        .state()
                        .bookmarks
                        .iter()
                        .find(|b| b.name == name)
                        .map(|b| b.start.clone())
                        .or_else(|| self.doc.toc_target(position.paragraph))
                        .ok_or("Bookmark not found")?;
                    let at = self
                        .doc
                        .position_to_utf16(&bookmark)
                        .map_err(|e| e.to_string())?;
                    self.selection = (at, at);
                    self.requested_selection = Some((at, at));
                } else if target.starts_with("https://")
                    || target.starts_with("http://")
                    || target.starts_with("mailto:")
                {
                    self.external_url = Some(target);
                } else {
                    return Err("This link uses an unsupported scheme".into());
                }
            }
            346 => {
                let at = self
                    .doc
                    .position_from_utf16(self.selection.0)
                    .map_err(|e| e.to_string())?;
                self.doc
                    .insert_toc(at.paragraph)
                    .map_err(|e| e.to_string())?;
            }
            347 | 348 => {
                let at = self.doc.position_from_utf16(self.selection.0).ok();
                let toc = self
                    .doc
                    .state()
                    .tables_of_contents
                    .iter()
                    .find(|t| {
                        at.as_ref()
                            .is_some_and(|p| t.entries.iter().any(|e| e.paragraph == p.paragraph))
                    })
                    .or_else(|| self.doc.state().tables_of_contents.first())
                    .ok_or("No table of contents")?
                    .id;
                if id == 347 {
                    self.doc.update_toc(toc)
                } else {
                    self.doc.remove_toc(toc)
                }
                .map_err(|e| e.to_string())?;
            }
            349 => {
                let at = self
                    .doc
                    .position_from_utf16(self.selection.0)
                    .map_err(|e| e.to_string())?;
                let target = self
                    .doc
                    .toc_target(at.paragraph)
                    .ok_or("Place the caret in a table-of-contents entry")?;
                let offset = self
                    .doc
                    .position_to_utf16(&target)
                    .map_err(|e| e.to_string())?;
                self.selection = (offset, offset);
                self.requested_selection = Some((offset, offset));
            }
            4 => {
                self.doc.undo();
            }
            5 => {
                self.doc.redo();
            }
            300..=302 => {
                let (_, _, mut s, _) = self.selection_style()?;
                match id {
                    300 => s.bold = !s.bold,
                    301 => s.italic = !s.italic,
                    _ => s.underline = !s.underline,
                };
                self.apply_style(s)?;
            }
            317 | 318 => {
                let levels = [25u16, 50, 75, 100, 125, 150, 200];
                let index = levels
                    .iter()
                    .position(|v| *v == self.zoom_percent)
                    .unwrap_or(3);
                self.zoom_percent = if id == 317 {
                    levels[(index + 1).min(levels.len() - 1)]
                } else {
                    levels[index.saturating_sub(1)]
                };
            }
            311..=312 => {
                let pos = self
                    .doc
                    .position_from_utf16(self.selection.0)
                    .map_err(|e| e.to_string())?;
                let focus = self
                    .doc
                    .position_from_utf16(self.selection.1)
                    .map_err(|e| e.to_string())?;
                let numbered = id == 312;
                self.doc
                    .transact(|s| {
                        let index = s
                            .blocks
                            .iter()
                            .position(|b| matches!(b,Block::Paragraph(p) if p.id==pos.paragraph))
                            .ok_or_else(|| {
                                doc42_core::rich::Error::Invalid("paragraph not found".into())
                            })?;
                        let prior = index
                            .checked_sub(1)
                            .and_then(|i| match &s.blocks[i] {
                                Block::Paragraph(p) => p.style.list.clone(),
                                _ => None,
                            })
                            .filter(|l| l.numbered == numbered);
                        let Block::Paragraph(p) = &mut s.blocks[index] else {
                            unreachable!()
                        };
                        if p.style
                            .list
                            .as_ref()
                            .is_some_and(|l| l.numbered == numbered)
                        {
                            p.style.list = None;
                        } else if let Some(list) = prior {
                            p.style.list = Some(list);
                        } else {
                            let id = s.next_id;
                            s.next_id = s
                                .next_id
                                .checked_add(1)
                                .ok_or(doc42_core::rich::Error::Limit)?;
                            p.style.list = Some(ListMarker {
                                id,
                                level: 0,
                                numbered,
                            });
                        }
                        s.selection = Selection {
                            anchor: Some(pos),
                            focus: Some(focus),
                        };
                        Ok(())
                    })
                    .map_err(|e| e.to_string())?;
            }
            305..=308 => {
                let pos = self
                    .doc
                    .position_from_utf16(self.selection.0)
                    .map_err(|e| e.to_string())?;
                let mut style = self
                    .doc
                    .state()
                    .blocks
                    .iter()
                    .find_map(|b| match b {
                        Block::Paragraph(p) if p.id == pos.paragraph => Some(p.style.clone()),
                        _ => None,
                    })
                    .ok_or("Paragraph not found")?;
                style.alignment = match id {
                    305 => Alignment::Left,
                    306 => Alignment::Center,
                    307 => Alignment::Right,
                    _ => Alignment::Justify,
                };
                let focus = self
                    .doc
                    .position_from_utf16(self.selection.1)
                    .map_err(|e| e.to_string())?;
                self.doc
                    .set_paragraph_style(
                        pos.paragraph,
                        style,
                        Selection {
                            anchor: Some(pos),
                            focus: Some(focus),
                        },
                    )
                    .map_err(|e| e.to_string())?;
            }
            _ => {}
        }
        Ok(())
    }
    fn supports_find_replace(&self) -> bool {
        true
    }
    fn replace_all(
        &mut self,
        search: &suite42_core::text_search::Search,
        replacement: &str,
    ) -> Result<usize, String> {
        if let Some(result) = self.mode_replace_all(search, replacement) {
            return result;
        }
        self.doc.replace_matches(search, replacement).map_err(|e| e.to_string())
    }
    fn source_editor(&self) -> Option<suite42_app::SourceEditor> {
        self.source_editor_view()
    }
    fn source_tokens(&self, text: &str) -> Vec<suite42_app::SourceToken> {
        self.mode_tokens(text)
    }
    fn source_key(&mut self, key: suite42_app::SourceKey, selection: (usize, usize)) -> Result<Option<(usize, usize)>, String> {
        self.mode_source_key(key, selection)
    }
    fn set_source_selection(&mut self, selection: (usize, usize)) {
        self.set_mode_selection(selection);
    }
    fn take_source_selection(&mut self) -> Option<(usize, usize)> {
        self.take_mode_requested()
    }
    fn markup_blocks(&self) -> Option<&[doc42_core::markup::Block]> {
        self.markup().filter(|m| !m.markup_view && !self.pages_view).map(|m| m.session.blocks())
    }
    fn markup_folder(&self) -> Option<&Path> {
        self.markup().and_then(|m| m.folder.as_deref())
    }
    fn markup_replace(&mut self, from: usize, to: usize, text: &str) -> Result<(), String> {
        self.mode_markup_replace(from, to, text)
    }
    fn native_text_edits(&self) -> bool {
        !self.is_rich()
    }
    fn edit_native_text(&mut self, native: &[u16], selection: (usize, usize)) -> Result<(), String> {
        self.mode_edit_native(native, selection)
    }
    fn view_switch(&self) -> Option<(Vec<(u16, &'static str)>, usize)> {
        self.mode_view_switch()
    }
    fn status_bar_zoom(&self) -> bool {
        true
    }
    fn zoom_level(&self) -> Option<f64> {
        Some(f64::from(self.zoom_percent) / 100.0)
    }
    fn set_zoom_level(&mut self, zoom: f64) -> bool {
        self.zoom_percent = ((zoom * 100.0).round() as u16).clamp(25, 200);
        true
    }
    fn native_text_loaded(&mut self, raw: &[u16]) {
        self.mode_native_loaded(raw);
    }
    fn source_shortcut(&self, key: char) -> Option<u16> {
        self.mode_source_shortcut(key)
    }
    fn page_view(&self) -> Option<suite42_app::PageView> {
        self.mode_page_view().or_else(|| {
            self.preview_pages().map(|pages| suite42_app::PageView { pages, zoom_percent: self.zoom_percent })
        })
    }
    fn text_readonly(&self) -> bool {
        (self.pages_view && !self.is_rich()) || (self.print_preview && self.is_rich())
    }
}
/// Win32 host on Windows; the experimental egui host elsewhere.
#[cfg(windows)]
use win42::run as run_host;
#[cfg(not(windows))]
use egui42::run as run_host;
fn main() {
    run_host(Box::new(Doc::new()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn link_and_bookmark_commands_follow_only_on_explicit_action() {
        let mut app = Doc::new();
        app.doc.set_plain_editor_text("Hello target").unwrap();
        app.selection = (6, 12);
        app.input_action(352, &["target".into()]).unwrap();
        app.selection = (0, 5);
        app.input_action(350, &["#target".into()]).unwrap();
        app.selection = (1, 1);
        app.action(354).unwrap();
        assert_eq!(app.selection, (6, 6));
        app.selection = (0, 5);
        app.input_action(350, &["https://example.com".into()])
            .unwrap();
        assert!(app.take_external_url().is_none());
        app.selection = (1, 1);
        app.action(354).unwrap();
        assert_eq!(
            app.take_external_url().as_deref(),
            Some("https://example.com")
        );
        assert!(app
            .input_action(350, &["file:///tmp/example".into()])
            .is_err());
    }
    #[test]
    fn toc_commands_insert_navigate_refresh_remove_and_undo() {
        let mut app = Doc::new();
        app.doc.set_plain_editor_text("Heading\nBody").unwrap();
        app.doc
            .transact(|s| {
                let Block::Paragraph(p) = &mut s.blocks[0] else {
                    panic!()
                };
                p.style.outline_level = Some(0);
                Ok(())
            })
            .unwrap();
        app.selection = (9, 9);
        app.action(346).unwrap();
        let entry = app.doc.state().tables_of_contents[0].entries[0].clone();
        let position = app
            .doc
            .position_to_utf16(&doc42_core::rich::Position {
                paragraph: entry.paragraph,
                offset: 0,
            })
            .unwrap();
        app.selection = (position, position);
        app.action(349).unwrap();
        assert_eq!(
            app.selection.0,
            app.doc
                .position_to_utf16(&doc42_core::rich::Position {
                    paragraph: entry.heading,
                    offset: 0
                })
                .unwrap()
        );
        app.action(347).unwrap();
        app.action(348).unwrap();
        assert!(app.doc.state().tables_of_contents.is_empty());
        app.action(4).unwrap();
        assert_eq!(app.doc.state().tables_of_contents.len(), 1);
    }
    #[test]
    fn header_footer_page_fields_roundtrip_and_undo() {
        let mut app = Doc::new();
        app.set_header_input(false, "Page {PAGE} of {PAGES}")
            .unwrap();
        app.set_header_input(true, "Confidential").unwrap();
        assert_eq!(app.header_input(false).unwrap(), "Page {PAGE} of {PAGES}");
        let snapshot = app.doc.snapshot();
        let bytes = app.doc.encode(Format::Project).unwrap();
        assert_eq!(
            RichDocument::decode(&bytes, Format::Project)
                .unwrap()
                .state(),
            &snapshot
        );
        let rtf = app.doc.encode(Format::Rtf).unwrap();
        let reopened = RichDocument::decode(&rtf, Format::Rtf).unwrap();
        assert_eq!(reopened.state().sections[0].header.len(), 1);
        assert_eq!(reopened.state().fields.len(), 2);
        let docx = app.doc.encode(Format::Docx).unwrap();
        let reopened = RichDocument::decode(&docx, Format::Docx).unwrap();
        assert_eq!(reopened.state().sections[0].header.len(), 1);
        assert_eq!(reopened.state().sections[0].footer.len(), 1);
        assert_eq!(reopened.state().fields.len(), 2);
        let odt = app.doc.encode(Format::Odt).unwrap();
        let reopened = RichDocument::decode(&odt, Format::Odt).unwrap();
        assert_eq!(reopened.state().sections[0].header.len(), 1);
        assert_eq!(reopened.state().fields.len(), 2);
        let view = app.doc.rich_edit_projection().unwrap();
        app.doc.apply_rich_edit_projection(&view, (0, 0)).unwrap();
        assert_eq!(app.doc.state().fields.len(), 2);
        app.action(4).unwrap();
        assert!(app.doc.state().sections[0].footer.is_empty());
        app.action(5).unwrap();
        assert_eq!(app.doc.state(), &snapshot);
        let print = app.rich_print().unwrap();
        assert_eq!(print.header.len(), 1);
        assert!(print.header[0]
            .fragments
            .iter()
            .any(|f| matches!(f.text, suite42_app::PrintText::PageCount)));
    }
    #[test]
    fn templates_open_as_new_formatted_documents() {
        let mut app = Doc::new();
        let cards = app.templates();
        assert_eq!(cards.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["letter", "contract", "resume", "report", "memo", "minutes"]);
        for card in cards {
            app.new_from_template(&card.id).unwrap();
            assert!(app.is_rich(), "{}", card.id);
            assert!(app.doc.statistics().words > 10, "{} has its text", card.id);
            assert!(!app.can_undo(), "{} starts without Undo history", card.id);
        }
        app.new_from_template("report").unwrap();
        let text = String::from_utf8(app.doc.encode(Format::Html).unwrap()).unwrap();
        assert!(text.contains("Quarterly Report") && text.contains("Next steps"), "{text}");
        assert!(app.new_from_template("missing").is_err());
    }
    #[test]
    fn spacing_dialog_preserves_relative_height_when_changing_margins() {
        let mut app = Doc::new();
        app.edit("Text".into()).unwrap();
        app.input_action(314, &["0".into(), "0".into(), "150%".into()]).unwrap();
        let mut fields: Vec<_> = app.input_request(314).unwrap().fields.into_iter().map(|(_, v)| v).collect();
        assert_eq!(fields[2], "150%");
        fields[1] = "12".into();
        app.input_action(314, &fields).unwrap();
        let bytes = app.doc.encode(Format::Docx).unwrap();
        let doc = RichDocument::decode(&bytes, Format::Docx).unwrap();
        let Block::Paragraph(p) = &doc.state().blocks[0] else { panic!() };
        assert_eq!((p.style.after_twips, p.style.line_multiple_240), (240, 360));
    }
    #[test]
    fn heading_level_survives_formats_and_undo() {
        let mut app = Doc::new();
        app.edit("Heading".into()).unwrap();
        app.input_action(326, &["2".into()]).unwrap();
        for format in [Format::Project, Format::Rtf, Format::Docx, Format::Odt] {
            let bytes = app.doc.encode(format).unwrap();
            let reopened = RichDocument::decode(&bytes, format).unwrap();
            let Block::Paragraph(p) = &reopened.state().blocks[0] else {
                panic!()
            };
            assert_eq!(p.style.outline_level, Some(1), "{format:?}");
        }
        app.action(4).unwrap();
        let Block::Paragraph(p) = &app.doc.state().blocks[0] else {
            panic!()
        };
        assert_eq!(p.style.outline_level, None);
    }
    #[test]
    fn imported_odt_page_and_headers_can_be_edited() {
        let mut original = Doc::new();
        original.edit("body".into()).unwrap();
        original.set_header_input(false, "Old {PAGE}").unwrap();
        let bytes = original.doc.encode(Format::Odt).unwrap();
        let mut imported = Doc::new();
        imported.doc = RichDocument::decode(&bytes, Format::Odt).unwrap();
        imported.set_header_input(false, "New {PAGES}").unwrap();
        imported
            .rich_ruler_action(suite42_app::RichRulerAction::LeftMargin(1200))
            .unwrap();
        let updated = imported.doc.encode(Format::Odt).unwrap();
        let mut reopened = Doc::new();
        reopened.doc = RichDocument::decode(&updated, Format::Odt).unwrap();
        assert_eq!(reopened.header_input(false).unwrap(), "New {PAGES}");
        assert_eq!(reopened.doc.state().sections[0].page.margin_left, 1200);
    }
    #[test]
    fn notes_commands_save_project_office_and_create_print_plan() {
        let mut app = Doc::new();
        app.edit("Hello world".into()).unwrap();
        app.set_rich_selection((5, 5));
        app.input_action(340, &["Footnote text".into()]).unwrap();
        app.set_rich_selection((11, 11));
        app.input_action(341, &["Endnote text".into()]).unwrap();
        let print = app.rich_print().unwrap();
        assert!(print.body_rtf.is_some());
        assert_eq!(print.notes.len(), 2);
        assert!(!print.notes[0].endnote);
        assert!(print.notes[1].endnote);
        for format in [Format::Project, Format::Docx, Format::Odt] {
            let reopened = RichDocument::decode(&app.doc.encode(format).unwrap(), format).unwrap();
            assert_eq!(reopened.state().footnotes.len(), 2, "{format:?}");
            assert_eq!(
                (
                    reopened.state().footnotes[0].at.offset,
                    reopened.state().footnotes[1].at.offset
                ),
                (5, 11)
            );
        }
        app.input_action(342, &["Changed".into(), "1".into()])
            .unwrap();
        app.input_action(343, &["1".into()]).unwrap();
        assert_eq!(app.doc.state().footnotes.len(), 1);
        app.action(4).unwrap();
        assert_eq!(
            app.doc.state().footnotes[0].paragraphs[0].runs[0].text,
            "Changed"
        );
        app.action(4).unwrap();
        assert_eq!(
            app.doc.state().footnotes[0].paragraphs[0].runs[0].text,
            "Footnote text"
        );
    }
    #[test]
    fn comment_commands_project_and_docx_roundtrip() {
        let mut app = Doc::new();
        app.edit("Hello world".into()).unwrap();
        app.set_rich_selection((6, 11));
        app.input_action(335, &["Review this".into(), "Editor".into()])
            .unwrap();
        assert_eq!(app.doc.state().comments.len(), 1);
        let view = app.rich_text().unwrap();
        app.edit_rich_text(&view, (0, 0)).unwrap();
        app.input_action(339, &["1".into()]).unwrap();
        assert_eq!(app.take_requested_rich_selection(), Some((6, 11)));
        for format in [Format::Project, Format::Docx, Format::Odt] {
            let reopened = RichDocument::decode(&app.doc.encode(format).unwrap(), format).unwrap();
            let saved_again =
                RichDocument::decode(&reopened.encode(format).unwrap(), format).unwrap();
            assert_eq!(saved_again.state().comments[0].text, "Review this");
            assert_eq!(reopened.state().comments[0].text, "Review this");
            assert_eq!(
                (
                    reopened.state().comments[0].start.offset,
                    reopened.state().comments[0].end.offset
                ),
                (6, 11)
            );
        }
        app.input_action(336, &["Revised".into(), "1".into(), "no".into()])
            .unwrap();
        app.input_action(337, &["1".into()]).unwrap();
        assert!(app.doc.state().comments.is_empty());
        app.action(4).unwrap();
        assert_eq!(app.doc.state().comments[0].text, "Revised");
        app.action(4).unwrap();
        assert_eq!(app.doc.state().comments[0].text, "Review this");
    }
    #[test]
    fn insert_delete_around_and_through_merged_cells_preserves_content_and_undo() {
        let mut app = Doc::new();
        app.input_action(313, &["3".into(), "3".into()]).unwrap();
        app.doc
            .transact(|s| {
                let Block::Table(t) = &mut s.blocks[1] else {
                    panic!()
                };
                for (cell, text) in t
                    .rows
                    .iter_mut()
                    .flatten()
                    .zip(["a", "b", "c", "d", "e", "f", "g", "h", "i"])
                {
                    cell.paragraphs[0].runs[0].text = text.into();
                }
                Ok(())
            })
            .unwrap();
        app.input_action(
            334,
            &["1".into(), "1".into(), "1".into(), "2".into(), "2".into()],
        )
        .unwrap();
        app.input_action(331, &["1".into(), "1".into(), "1".into(), "#12ABEF".into()])
            .unwrap();
        app.input_action(
            332,
            &[
                "1".into(),
                "1".into(),
                "1".into(),
                "1".into(),
                "#334455".into(),
            ],
        )
        .unwrap();
        app.input_action(333, &["1".into(), "2".into(), "100.25".into()])
            .unwrap();
        let before = app.doc.snapshot();
        app.input_action(321, &["1".into(), "3".into()]).unwrap(); // disjoint below merged header
        app.input_action(321, &["1".into(), "2".into()]).unwrap(); // expand vertical span
        app.input_action(322, &["1".into(), "2".into()]).unwrap(); // expand horizontal span
        app.input_action(324, &["1".into(), "1".into()]).unwrap(); // promote deleted anchor row
        app.input_action(325, &["1".into(), "1".into()]).unwrap(); // promote deleted anchor column
        let view = app.rich_text().unwrap();
        app.edit_rich_text(&view, (0, 0)).unwrap();
        for format in [
            Format::Project,
            Format::Rtf,
            Format::Docx,
            Format::Odt,
            Format::Html,
            Format::Markdown,
        ] {
            let reopened = RichDocument::decode(&app.doc.encode(format).unwrap(), format).unwrap();
            let Block::Table(t) = &reopened.state().blocks[1] else {
                panic!()
            };
            assert_eq!(
                (t.rows[0][0].row_span, t.rows[0][0].col_span),
                (2, 2),
                "{format:?}"
            );
            assert_eq!(t.rows[0][0].fill, Some(0x12abef), "{format:?}");
            assert_eq!(
                t.rows[0][0].border,
                Some(doc42_core::rich::Border {
                    width_twips: 20,
                    color: 0x334455
                }),
                "{format:?}"
            );
            assert_eq!(
                t.rows[0][0]
                    .paragraphs
                    .iter()
                    .map(|p| p.runs[0].text.as_str())
                    .collect::<Vec<_>>(),
                ["a", "b", "d", "e"]
            );
            assert_eq!(t.column_widths_twips, [1440, 2005, 1440], "{format:?}");
        }
        for _ in 0..5 {
            app.action(4).unwrap();
        }
        assert_eq!(app.doc.state(), &before);
    }
    #[test]
    fn rectangular_merge_keeps_content_styles_widths_and_undo() {
        let mut app = Doc::new();
        app.input_action(313, &["2".into(), "2".into()]).unwrap();
        app.doc
            .transact(|s| {
                let Block::Table(t) = &mut s.blocks[1] else {
                    panic!()
                };
                for (cell, text) in t
                    .rows
                    .iter_mut()
                    .flatten()
                    .zip(["one", "two", "three", "four"])
                {
                    cell.paragraphs[0].runs[0].text = text.into();
                }
                Ok(())
            })
            .unwrap();
        app.input_action(
            334,
            &["1".into(), "1".into(), "1".into(), "2".into(), "2".into()],
        )
        .unwrap();
        app.input_action(331, &["1".into(), "2".into(), "2".into(), "#12ABEF".into()])
            .unwrap();
        app.input_action(
            332,
            &[
                "1".into(),
                "2".into(),
                "2".into(),
                "1".into(),
                "#334455".into(),
            ],
        )
        .unwrap();
        app.input_action(333, &["1".into(), "2".into(), "100.25".into()])
            .unwrap();
        let view = app.rich_text().unwrap();
        app.edit_rich_text(&view, (0, 0)).unwrap();
        for format in [
            Format::Project,
            Format::Rtf,
            Format::Docx,
            Format::Odt,
            Format::Html,
            Format::Markdown,
        ] {
            let reopened = RichDocument::decode(&app.doc.encode(format).unwrap(), format).unwrap();
            let Block::Table(t) = &reopened.state().blocks[1] else {
                panic!()
            };
            assert_eq!(
                (t.rows[0][0].row_span, t.rows[0][0].col_span),
                (2, 2),
                "{format:?}"
            );
            assert_eq!(t.column_widths_twips, vec![1440, 2005], "{format:?}");
            assert_eq!(t.rows[0][0].fill, Some(0x12abef), "{format:?}");
            assert_eq!(
                t.rows[0][0].border,
                Some(doc42_core::rich::Border {
                    width_twips: 20,
                    color: 0x334455
                }),
                "{format:?}"
            );
            assert_eq!(
                t.rows[0][0]
                    .paragraphs
                    .iter()
                    .map(|p| p.runs[0].text.as_str())
                    .collect::<Vec<_>>(),
                ["one", "two", "three", "four"]
            );
        }
        app.input_action(330, &["1".into(), "2".into(), "2".into()])
            .unwrap();
        let Block::Table(t) = &app.doc.state().blocks[1] else {
            panic!()
        };
        assert!(t
            .rows
            .iter()
            .flatten()
            .all(|c| c.fill == Some(0x12abef) && c.border.is_some()));
        app.action(4).unwrap();
        let Block::Table(t) = &app.doc.state().blocks[1] else {
            panic!()
        };
        assert_eq!(t.rows[0][0].row_span, 2);
    }
    #[test]
    fn merge_and_split_table_cells_preserve_text_and_history() {
        let mut app = Doc::new();
        app.input_action(313, &["1".into(), "3".into()]).unwrap();
        app.doc
            .transact(|s| {
                let Block::Table(t) = &mut s.blocks[1] else {
                    panic!()
                };
                for (cell, text) in t.rows[0].iter_mut().zip(["one", "two", "three"]) {
                    cell.paragraphs[0].runs[0].text = text.into();
                }
                Ok(())
            })
            .unwrap();
        app.input_action(329, &["1".into(), "1".into(), "1".into(), "3".into()])
            .unwrap();
        app.input_action(331, &["1".into(), "1".into(), "2".into(), "#12ABEF".into()])
            .unwrap();
        app.input_action(
            332,
            &[
                "1".into(),
                "1".into(),
                "3".into(),
                "1".into(),
                "#334455".into(),
            ],
        )
        .unwrap();
        app.input_action(333, &["1".into(), "2".into(), "100.25".into()])
            .unwrap();
        let projection = app.rich_text().unwrap();
        app.edit_rich_text(&projection, (0, 0)).unwrap();
        for format in [
            Format::Project,
            Format::Rtf,
            Format::Docx,
            Format::Odt,
            Format::Html,
            Format::Markdown,
        ] {
            let bytes = app.doc.encode(format).unwrap();
            let reopened = RichDocument::decode(&bytes, format).unwrap();
            let Block::Table(t) = &reopened.state().blocks[1] else {
                panic!()
            };
            assert_eq!(t.rows[0][0].col_span, 3, "{format:?}");
            assert_eq!(t.column_widths_twips, vec![1440, 2005, 1440], "{format:?}");
            assert_eq!(t.rows[0][0].fill, Some(0x12abef), "{format:?}");
            assert_eq!(
                t.rows[0][0].border,
                Some(doc42_core::rich::Border {
                    width_twips: 20,
                    color: 0x334455
                }),
                "{format:?}"
            );
            assert_eq!(
                t.rows[0][0]
                    .paragraphs
                    .iter()
                    .map(|p| p.runs[0].text.as_str())
                    .collect::<Vec<_>>(),
                ["one", "two", "three"]
            );
        }
        app.input_action(330, &["1".into(), "1".into(), "1".into()])
            .unwrap();
        let Block::Table(t) = &app.doc.state().blocks[1] else {
            panic!()
        };
        assert!(t.rows[0].iter().all(|cell| cell.fill == Some(0x12abef)));
        assert!(t.rows[0].iter().all(|cell| cell.border
            == Some(doc42_core::rich::Border {
                width_twips: 20,
                color: 0x334455
            })));
        app.action(4).unwrap();
        let Block::Table(t) = &app.doc.state().blocks[1] else {
            panic!()
        };
        assert_eq!(t.rows[0][0].col_span, 3);
    }
    #[test]
    fn deleting_annotated_table_cells_is_rejected_without_losing_data() {
        let mut app = Doc::new();
        app.input_action(313, &["2".into(), "2".into()]).unwrap();
        app.doc
            .transact(|s| {
                let Block::Table(t) = &mut s.blocks[1] else {
                    panic!()
                };
                t.rows[1][0].paragraphs[0].runs[0].text = "protected".into();
                let paragraph = t.rows[1][0].paragraphs[0].id;
                let id = s.next_id;
                s.next_id += 1;
                s.comments.push(doc42_core::rich::Annotation {
                    id,
                    start: doc42_core::rich::Position {
                        paragraph,
                        offset: 0,
                    },
                    end: doc42_core::rich::Position {
                        paragraph,
                        offset: 9,
                    },
                    author: "author".into(),
                    text: "comment".into(),
                    resolved: false,
                    date: None,
                    initials: None,
                });
                Ok(())
            })
            .unwrap();
        let before = app.doc.snapshot();
        assert!(app.input_action(324, &["1".into(), "2".into()]).is_err());
        assert!(app.input_action(328, &["1".into()]).is_err());
        assert_eq!(app.doc.state(), &before);
    }
    #[test]
    fn table_cell_background_is_undoable_and_roundtrips() {
        let mut app = Doc::new();
        app.input_action(313, &["2".into(), "2".into()]).unwrap();
        app.input_action(331, &["1".into(), "2".into(), "1".into(), "#12ABEF".into()])
            .unwrap();
        let projection = app.rich_text().unwrap();
        app.edit_rich_text(&projection, (0, 0)).unwrap();
        for format in [Format::Project, Format::Rtf, Format::Docx, Format::Odt] {
            let bytes = app.doc.encode(format).unwrap();
            let reopened = RichDocument::decode(&bytes, format).unwrap();
            let Block::Table(t) = &reopened.state().blocks[1] else {
                panic!()
            };
            assert_eq!(t.rows[1][0].fill, Some(0x12abef), "{format:?}");
        }
        app.action(4).unwrap();
        let Block::Table(t) = &app.doc.state().blocks[1] else {
            panic!()
        };
        assert_eq!(t.rows[1][0].fill, None);
    }
    #[test]
    fn table_cell_alignment_survives_formats_and_undo() {
        let mut app = Doc::new();
        app.input_action(313, &["2".into(), "2".into()]).unwrap();
        app.input_action(327, &["1".into(), "2".into(), "1".into(), "center".into()])
            .unwrap();
        for format in [Format::Project, Format::Rtf, Format::Docx, Format::Odt] {
            let bytes = app.doc.encode(format).unwrap();
            let reopened = RichDocument::decode(&bytes, format).unwrap();
            let Block::Table(t) = &reopened.state().blocks[1] else {
                panic!()
            };
            assert_eq!(
                t.rows[1][0].paragraphs[0].style.alignment,
                Alignment::Center,
                "{format:?}"
            );
        }
        app.action(4).unwrap();
        let Block::Table(t) = &app.doc.state().blocks[1] else {
            panic!()
        };
        assert_eq!(t.rows[1][0].paragraphs[0].style.alignment, Alignment::Left);
    }
    #[test]
    fn table_growth_is_undoable() {
        let mut app = Doc::new();
        app.input_action(313, &["2".into(), "2".into()]).unwrap();
        app.input_action(321, &["1".into(), "2".into()]).unwrap();
        app.input_action(322, &["1".into(), "3".into()]).unwrap();
        let Block::Table(t) = &app.doc.state().blocks[1] else {
            panic!()
        };
        assert_eq!((t.rows.len(), t.rows[0].len()), (3, 3));
        app.action(4).unwrap();
        let Block::Table(t) = &app.doc.state().blocks[1] else {
            panic!()
        };
        assert_eq!(t.rows[0].len(), 2);
        app.action(5).unwrap();
        app.doc
            .transact(|s| {
                let Block::Table(t) = &mut s.blocks[1] else {
                    panic!()
                };
                t.rows[1][1].paragraphs[0].runs[0].text = "restored cell".into();
                Ok(())
            })
            .unwrap();
        app.input_action(324, &["1".into(), "2".into()]).unwrap();
        app.input_action(325, &["1".into(), "2".into()]).unwrap();
        let Block::Table(t) = &app.doc.state().blocks[1] else {
            panic!()
        };
        assert_eq!((t.rows.len(), t.rows[0].len()), (2, 2));
        app.action(4).unwrap();
        app.action(4).unwrap();
        let bytes = app.doc.encode(Format::Docx).unwrap();
        let reopened = RichDocument::decode(&bytes, Format::Docx).unwrap();
        let Block::Table(t) = &reopened.state().blocks[1] else {
            panic!()
        };
        assert_eq!((t.rows.len(), t.rows[0].len()), (3, 3));
        assert_eq!(t.rows[1][1].paragraphs[0].runs[0].text, "restored cell");
        app.input_action(328, &["1".into()]).unwrap();
        assert!(!app
            .doc
            .state()
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Table(_))));
        app.action(4).unwrap();
        let Block::Table(t) = &app.doc.state().blocks[1] else {
            panic!()
        };
        assert_eq!(t.rows[1][1].paragraphs[0].runs[0].text, "restored cell");
    }
    #[test]
    fn ruler_geometry_indents_and_tabs_survive_history_and_formats() {
        use suite42_app::RichRulerAction::*;
        let mut app = Doc::new();
        app.edit("one\ttwo".into()).unwrap();
        app.rich_ruler_action(LeftMargin(1200)).unwrap();
        app.rich_ruler_action(LeftIndent(300)).unwrap();
        app.rich_ruler_action(FirstIndent(-140)).unwrap();
        app.rich_ruler_action(AddTab(1800)).unwrap();
        let snapshot = app.doc.snapshot();
        app.action(4).unwrap();
        let Block::Paragraph(p) = &app.doc.state().blocks[0] else {
            panic!()
        };
        assert!(p.style.tabs_twips.is_empty());
        app.action(5).unwrap();
        assert_eq!(app.doc.state(), &snapshot);
        for format in [Format::Project, Format::Rtf, Format::Docx, Format::Odt] {
            let bytes = app.doc.encode(format).unwrap();
            let copy = RichDocument::decode(&bytes, format).unwrap();
            let Block::Paragraph(p) = &copy.state().blocks[0] else {
                panic!()
            };
            assert_eq!(copy.state().sections[0].page.margin_left, 1200);
            assert_eq!((p.style.left_twips, p.style.first_line_twips), (300, -140));
            assert_eq!(p.style.tabs_twips, vec![1800]);
        }
        assert!(app.rich_ruler_action(RightMargin(99999)).is_err());
        assert_eq!(app.doc.state(), &snapshot);
    }
    #[test]
    fn markdown_opens_local_relative_image() {
        let dir = std::env::temp_dir().join(format!("doc42-mdimage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207,
            192, 240, 31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66,
            96, 130,
        ];
        std::fs::write(dir.join("picture 1.png"), png).unwrap();
        let md = dir.join("x.md");
        std::fs::write(&md, b"![alt](picture%201.png)\n").unwrap();
        let mut app = Doc::new();
        // Markdown opens as its own text now; the rich importer still converts it (Save As, older documents).
        app.open_rich(&md).unwrap();
        assert!(matches!(&app.doc.state().blocks[0],Block::Image(i) if i.alt=="alt"));
        assert!(app.rich_text().is_some());
        assert!(app.save_snapshot("md").is_err()); // A path is required to name sidecars.
        let destination = dir.join("result file.md");
        let (revision, bundle) = app
            .save_bundle_to("md", &destination, false)
            .unwrap()
            .unwrap();
        assert_eq!(bundle.sidecars.len(), 1);
        let identity = suite42_core::session::publish_bundle(&destination, &bundle, None).unwrap();
        app.saved_snapshot(revision);
        assert!(!app.dirty());
        // Save As Markdown turned the window into the Markdown file; its pictures resolve next to it.
        assert!(app.markup().is_some() && !app.is_rich());
        // In-place saves of a document keep it a document: reopen the Markdown through the rich importer.
        app.open_rich(&destination).unwrap();
        assert!(!app.dirty());
        let (older_revision, older_bundle) = app
            .save_bundle_to("md", &destination, true)
            .unwrap()
            .unwrap();
        app.doc
            .transact(|s| {
                let Block::Image(image) = &mut s.blocks[0] else {
                    panic!()
                };
                image.alt = "newer".into();
                Ok(())
            })
            .unwrap();
        suite42_core::session::publish_bundle(&destination, &older_bundle, Some(&identity))
            .unwrap();
        app.saved_snapshot(older_revision);
        assert!(app.dirty());
        let mut reopened = Doc::new();
        reopened.open_rich(&destination).unwrap();
        assert!(
            matches!(&reopened.doc.state().blocks[0], Block::Image(i) if i.alt == "alt" && i.data == png)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn html_markdown_and_odt_open_as_rich_documents() {
        let dir = std::env::temp_dir().join(format!("doc42-formats-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let html = dir.join("x.html");
        std::fs::write(
            &html,
            b"<p>Hello <a href=\"https://example.com\">world</a></p>",
        )
        .unwrap();
        let mut app = Doc::new();
        app.open(&html).unwrap();
        assert!(app.rich_text().is_some());
        assert!(app.save_snapshot("html").unwrap().is_some());
        let md = dir.join("x.md");
        std::fs::write(&md, b"Hello **world**.\n").unwrap();
        app.open(&md).unwrap();
        assert!(app.save_snapshot("md").unwrap().is_some());
        let mut state = RichDocument::new();
        state.set_plain_editor_text("ODT text").unwrap();
        let odt = dir.join("x.odt");
        std::fs::write(&odt, state.encode(Format::Odt).unwrap()).unwrap();
        app.open(&odt).unwrap();
        assert!(app.save_snapshot("odt").unwrap().is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn insert_table_projects_and_undoes() {
        let mut app = Doc::new();
        app.input_action(313, &["2".into(), "2".into()]).unwrap();
        let data = app.rich_text().unwrap();
        let decoded = RichDocument::decode(&data, Format::Rtf).unwrap();
        let Block::Table(t) = &decoded.state().blocks[1] else {
            panic!()
        };
        assert_eq!((t.rows.len(), t.rows[0].len()), (2, 2));
        app.edit_rich_text(&data, (0, 0)).unwrap();
        app.action(4).unwrap();
        assert_eq!(app.doc.state().blocks.len(), 1);
    }
    #[test]
    fn list_command_projects_and_undoes() {
        let mut app = Doc::new();
        app.edit("item".into()).unwrap();
        app.action(312).unwrap();
        let rtf = app.rich_text().unwrap();
        let reopened = RichDocument::decode(&rtf, Format::Rtf).unwrap();
        assert!(
            matches!(&reopened.state().blocks[0],Block::Paragraph(p) if p.style.list.as_ref().is_some_and(|l|l.numbered))
        );
        app.action(4).unwrap();
        assert!(matches!(&app.doc.state().blocks[0],Block::Paragraph(p) if p.style.list.is_none()));
    }
    #[test]
    fn insert_png_creates_picture_and_undoes() {
        let bytes = [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207,
            192, 240, 31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66,
            96, 130,
        ];
        let path = std::env::temp_dir().join(format!("doc42-image-{}.png", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let mut app = Doc::new();
        app.file_action(310, &path).unwrap();
        assert!(matches!(app.doc.state().blocks[1], Block::Image(_)));
        assert!(app.rich_text().is_some());
        app.action(4).unwrap();
        assert_eq!(app.doc.state().blocks.len(), 1);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn windows_stream_preserves_project_metadata() {
        let mut app = Doc::new();
        app.doc
            .transact(|s| {
                s.sections[0].page.margin_top = 1200;
                Ok(())
            })
            .unwrap();
        let rtf=br"{\rtf1\ansi\ansicpg1252\deff0\deflang1033{\fonttbl{\f0\fnil\fcharset0 Arial;}}{\colortbl;\red255\green0\blue0;}{\*\generator Test;}\viewkind4\uc1\pard\lang1033\cf1\f0\fs24 Caf\'e9 \u1046?\par}";
        app.edit_rich_text(rtf, (0, 2)).unwrap();
        assert_eq!(app.doc.state().sections[0].page.margin_top, 1200);
        assert_eq!(app.visible_text(), "Café Ж");
        assert!(app.doc.can_undo());
    }
    #[test]
    fn native_project_and_rich_edit_roundtrip() {
        let mut app = Doc::new();
        app.edit("one\r\ntwo".into()).unwrap();
        let bytes = app.rich_text().unwrap();
        app.edit_rich_text(&bytes, (0, 3)).unwrap();
        app.selection = (0, 3);
        app.action(300).unwrap();
        assert!(app
            .doc
            .state()
            .blocks
            .iter()
            .any(|b| matches!(b,Block::Paragraph(p) if p.runs.iter().any(|r|r.style.bold))));
        let (_, bytes) = app.save_snapshot("doc42").unwrap().unwrap();
        assert!(RichDocument::decode(&bytes, Format::Project).is_ok());
    }
}

#[cfg(test)]
mod original_tests {
    use super::*;
    use suite42_app::App;
    #[test]
    fn editor_preserves_crlf_during_edit_and_save() {
        let d = RichDocument::decode(b"one\r\ntwo", Format::Text).unwrap();
        let mut app = Doc {
            doc: d,
            ..Doc::new()
        };
        assert_eq!(app.text(), "one\r\ntwo");
        app.edit("one".into()).unwrap();
        app.edit("one\r\nthree".into()).unwrap();
        let path = std::env::temp_dir().join(format!("doc42-ui-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        app.save(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"one\r\nthree");
        assert_eq!(
            RichDocument::decode(&std::fs::read(&path).unwrap(), Format::Text)
                .unwrap()
                .editor_text()
                .unwrap(),
            "one\r\nthree"
        );
        std::fs::remove_file(path).unwrap();
    }
}
#[cfg(test)]
mod policy_regression {
    use super::*;
    use suite42_app::App;
    #[test]
    fn rejection_undo_and_branch_keep_core_policy() {
        let d = RichDocument::decode(b"a\r\nb", Format::Text).unwrap();
        let mut a = Doc {
            doc: d,
            ..Doc::new()
        };
        a.edit("single".into()).unwrap();
        assert!(a.edit("x".repeat(4 * 1024 * 1024 + 1)).is_err());
        a.action(4).unwrap();
        assert_eq!(a.doc.editor_text().unwrap(), "a\r\nb");
        a.edit("branch".into()).unwrap();
        assert!(!a.can_redo());
        a.edit("branch\r\nend".into()).unwrap();
        assert_eq!(a.doc.editor_text().unwrap(), "branch\r\nend");
    }
}

#[cfg(test)]
mod technical_regression {
    use super::*;
    fn element(value: &str, width: f64) -> suite42_app::TechnicalElement {
        suite42_app::TechnicalElement {
            symbol_id: None,
            code_type: suite42_app::BarcodeFormat::Qr,
            value: value.into(),
            width_mm: width,
            caption: false,
        }
    }
    #[test]
    fn technical_insert_edit_undo_and_word_round_trip() {
        let mut app = Doc::new();
        let first = element("PCB-0007", 20.0);
        app.apply_technical_element(None, suite42_app::TechnicalRaster::render(first.clone()).unwrap())
            .unwrap();
        let id = app.technical_targets()[0].id;
        let second = element("PCB-0008", 25.0);
        app.apply_technical_element(
            Some(id),
            suite42_app::TechnicalRaster::render(second.clone()).unwrap(),
        )
        .unwrap();
        assert_eq!(app.technical_targets()[0].element.value, "PCB-0008");
        app.action(4).unwrap();
        assert_eq!(app.technical_targets()[0].element.value, "PCB-0007");
        app.action(5).unwrap();
        for format in [Format::Project, Format::Docx, Format::Odt, Format::Rtf] {
            let bytes = app.doc.encode(format).unwrap();
            let restored = RichDocument::decode(&bytes, format).unwrap();
            let image = restored
                .state()
                .blocks
                .iter()
                .find_map(|block| {
                    if let Block::Image(image) = block {
                        Some(image)
                    } else {
                        None
                    }
                })
                .unwrap();
            assert_eq!(
                suite42_app::TechnicalElement::from_png(&image.data),
                Some(second.clone())
            );
            assert!((f64::from(image.width_twips) * 25.4 / 1440.0 - 25.0).abs() < 0.02);
        }
    }
}

#[cfg(test)]
mod command_dispatch_regression {
    use super::*;
    #[test]
    fn collapsed_caret_does_not_disable_history_or_table_commands() {
        let mut app = Doc::new();
        let first = suite42_app::TechnicalElement {
            symbol_id: None,
            code_type: suite42_app::BarcodeFormat::Qr,
            value: "PCB-0007".into(),
            width_mm: 20.0,
            caption: false,
        };
        app.apply_technical_element(None, suite42_app::TechnicalRaster::render(first.clone()).unwrap())
            .unwrap();
        let id = app.technical_targets()[0].id;
        let mut second = first.clone();
        second.value = "PCB-0008".into();
        app.apply_technical_element(Some(id), suite42_app::TechnicalRaster::render(second).unwrap())
            .unwrap();
        let (revision, _) = app.save_snapshot("doc42").unwrap().unwrap();
        app.saved_snapshot(revision);
        assert_eq!(app.selection.0, app.selection.1);
        assert!(app.command_state(4).enabled);
        app.action(4).unwrap();
        assert_eq!(app.technical_targets()[0].element.value, "PCB-0007");
        assert!(app.command_state(5).enabled);
        app.action(5).unwrap();
        assert_eq!(app.technical_targets()[0].element.value, "PCB-0008");
        assert!(!app.command_state(300).enabled);
        assert!(app.command_state(329).enabled);
        assert!(app.command_state(353).enabled);
    }
}

#[cfg(test)]
mod statistics_tests {
    use super::*;
    #[test]
    fn word_count_is_read_only_and_available_without_a_plain_text_projection() {
        let mut app = Doc::new();
        app.doc=RichDocument::decode(br"{\rtf1\ansi Before TARGET\par\trowd\cellx2000\cellx4000\pard\intbl Table TARGET\cell Other cell\cell\row\pard After TARGET\par}",Format::Rtf).unwrap();
        app.selection = (usize::MAX, usize::MAX);
        assert!(app.doc.editor_text().is_err());
        let before = app.doc.encode(Format::Project).unwrap();
        assert!(app.command_state(360).enabled);
        let Some(DialogRequest::RichTextStatistics { title, text, .. }) = app.dialog_request(360) else {
            panic!("Expected read-only statistics")
        };
        assert_eq!(title, "Statistics");
        assert!(text.contains("Words: 8"));
        assert!(app.status().starts_with("8 words"));
        assert_eq!(app.doc.encode(Format::Project).unwrap(), before);
        assert!(!app.doc.can_undo());
    }
}

#[cfg(test)]mod recovery_tests{
    use super::*;
    #[test]fn recovery_keeps_latest_rich_content_and_does_not_mark_a_pending_revision_saved(){
        let mut app=Doc::new();app.edit("BEFORE".into()).unwrap();
        let(revision,_)=app.save_snapshot("doc42").unwrap().unwrap();app.edit("AFTER 😀".into()).unwrap();
        let before=app.doc.snapshot();let snapshot=app.recovery_snapshot().unwrap().unwrap();
        assert_eq!(snapshot.extension,"doc42");let restored=RichDocument::decode(&snapshot.bytes,Format::Project).unwrap();
        assert_eq!(restored.state(),&before);assert_eq!(app.doc.state(),&before);
        app.saved_snapshot(revision);assert!(app.dirty());app.doc.undo();assert!(!app.dirty());
    }
}

#[cfg(test)]
mod word_edit_regression {
    use super::*;
    #[test]
    fn prepared_word_cancel_commit_and_stale_keep_the_authoritative_formatting(){
        let mut app=Doc::new();app.edit("😀 speling world".into()).unwrap();let original=app.doc.state().clone();let native:Vec<_>="😀 speling world\r".encode_utf16().collect();
        app.prepare_rich_word(&native,(3,10),"spelling").unwrap();assert_eq!(app.doc.state(),&original);app.finish_rich_word(false).unwrap();assert_eq!(app.doc.state(),&original);
        app.prepare_rich_word(&native,(3,10),"spelling").unwrap();app.finish_rich_word(true).unwrap();let mut expected=original.clone();let Block::Paragraph(p)=&mut expected.blocks[0]else{panic!()};p.runs[0].text="😀 spelling world".into();assert_eq!(app.doc.state(),&expected);app.action(4).unwrap();assert_eq!(app.doc.state(),&original);app.action(5).unwrap();assert_eq!(app.doc.state(),&expected);
        app.action(4).unwrap();app.prepare_rich_word(&native,(3,10),"spelling").unwrap();app.doc.transact(|s|{s.sections[0].page.margin_left+=1;Ok(())}).unwrap();let changed=app.doc.state().clone();assert!(app.finish_rich_word(true).is_err());assert_eq!(app.doc.state(),&changed);
    }
}

#[cfg(test)]
mod portable_body_tests {
    use super::*;

    #[test]
    fn edit_formatted_text_keeps_other_runs_and_round_trips() {
        let folder = tempfile::tempdir().unwrap();
        let input = folder.path().join("Report.md");
        let output = folder.path().join("Edited.docx");
        std::fs::write(&input, "# Report\n\nСтоимость **123** рублей").unwrap();
        let mut app = Doc::new();
        // Through the rich importer: Markdown itself opens as its own text (text_mode_tests).
        app.open_rich(&input).unwrap();
        let id = app.document_body().unwrap().blocks.iter().find_map(|b| match b {
            Block::Paragraph(p) if p.runs.iter().any(|r| r.text.contains("рублей")) => Some(p.id),
            _ => None,
        }).unwrap();
        app.edit_paragraph(id, "Итого 123 рублей").unwrap();
        assert!(app.dirty());
        app.save(&output).unwrap();
        let mut reopened = Doc::new();
        reopened.open(&output).unwrap();
        let p = reopened.document_body().unwrap().blocks.iter().find_map(|b| match b {
            Block::Paragraph(p) if p.runs.iter().any(|r| r.text.contains("Итого")) => Some(p),
            _ => None,
        }).unwrap();
        assert_eq!(doc42_core::rich::ops::text(p), "Итого 123 рублей");
        assert!(p.runs.iter().any(|r| r.text == "123" && r.style.bold));
    }
}

#[cfg(all(test, not(windows)))]
mod linux_window {
    use egui42::testing::{egui, egui_kittest::kittest::{NodeT, Queryable}};
    use suite42_app::App;

    #[test]
    fn linux_text_editor_keys_reach_the_model_as_undoable_edits() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tool.py");
        std::fs::write(&file, "def f():").unwrap();
        let mut window = egui42::testing::harness(Box::new(super::Doc::new()), Some(&file), false);
        assert!(window.state().app().source_editor().is_some(), "a source file opens in the text editor");
        window.get_by_label("Document text").focus();
        window.run_steps(2);
        window.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::End);
        window.run_steps(2);
        window.key_press(egui::Key::Enter);
        window.run_steps(3);
        assert_eq!(window.state().app().text(), "def f():\n    ", "Return indents after a colon in Python");
        window.get_by_label("Document text").type_text("pass");
        window.run_steps(2);
        assert!(window.state_mut().commit_edits());
        assert_eq!(window.state().app().text(), "def f():\n    pass");
        window.get_by_label("Document text").focus();
        window.run_steps(2);
        window.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        window.run_steps(3);
        assert_eq!(window.state().app().text(), "def f():\n    ", "Ctrl+Z in the editor undoes through the document history");
        assert!(window.state().app().status().starts_with("Line "), "{}", window.state().app().status());
    }

    #[test]
    fn linux_ctrl_l_goes_to_line_and_text_files_have_no_view_buttons() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, "first line\nsecond line\n").unwrap();
        let mut window = egui42::testing::harness(Box::new(super::Doc::new()), Some(&file), false);
        window.get_by_label("Document text").focus();
        window.run_steps(2);
        window.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
        window.run_steps(3);
        assert!(window.query_by_label_contains("Line number (1–3):").is_some(), "Ctrl+L asks for a line in the text editor");
        window.key_press(egui::Key::Escape);
        window.run_steps(3);
        // Only the Text view: no buttons in the status chip, the file's format leads it.
        assert!(window.query_by_role_and_label(egui::accesskit::Role::RadioGroup, "View").is_none());
        assert!(window.query_by_label_contains("Pages Ctrl+1").is_none() && window.query_by_label_contains("Text Ctrl+3").is_none());
        assert!(window.state().app().status().contains("Plain Text") || window.state().app().status().starts_with("Line "), "{}", window.state().app().status());
        // Print layout preview still shows the pages; View > Text (Ctrl+3) returns to the editor.
        let ctx = window.ctx.clone();
        window.state_mut().run_command(&ctx, 316);
        window.run_steps(3);
        assert!(window.state().app().page_view().is_some_and(|v| v.pages.len() == 1));
        assert!(window.query_by_label("Document text").is_none(), "the editor gives way to the pages");
        assert!(window.query_by_role_and_label(egui::accesskit::Role::Document, "Pages").is_some(), "the sheets are the Pages landmark");
        window.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num3);
        window.run_steps(3);
        assert!(window.state().app().page_view().is_none());
        assert!(window.query_by_label("Document text").is_some());
    }

    #[test]
    fn linux_markdown_continuous_edit_and_text_view() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("note.md");
        std::fs::write(&file, "# Title\n\nFirst *word* here.\n").unwrap();
        let mut window = egui42::testing::harness(Box::new(super::Doc::new()), Some(&file), false);
        assert!(window.state().app().markup_blocks().is_some());
        // The view buttons sit in the status bar along the bottom edge, after the document's status, with their
        // shortcuts; the zoom control follows them at the right end (not on the toolbar).
        let group = window.get_by_role_and_label(egui::accesskit::Role::RadioGroup, "View").rect();
        let status = window.get_by_role_and_label(egui::accesskit::Role::Status, "Document status").rect();
        let continuous = window.get_by_label("Continuous Ctrl+2").rect();
        let text = window.get_by_label("Text Ctrl+3").rect();
        assert!(status.max.x <= continuous.min.x && continuous.max.x <= text.min.x, "status, then Continuous, then Text: {status:?} {continuous:?} {text:?}");
        assert!(group.contains(continuous.center()) && group.contains(text.center()));
        let bar = window.get_by_role_and_label(egui::accesskit::Role::Footer, "Status bar").rect();
        let zoom = window.get_by_label("Zoom 100%").rect();
        assert!(bar.contains(status.center()) && bar.contains(group.center()) && bar.contains(zoom.center()));
        assert!(text.max.x <= zoom.min.x, "the zoom control follows the view buttons: {text:?} {zoom:?}");
        assert!(bar.max.y >= 799.0 && bar.height() <= 32.0, "a bar along the bottom edge: {bar:?}");
        let toolbar = window.get_by_label("Toolbar").rect();
        assert!(!toolbar.contains(zoom.center()), "zoom left the toolbar");
        assert!(window.query_by_label_contains("Pages Ctrl+1").is_none(), "Markdown has no Pages view");
        assert!(window.query_by_role_and_label(egui::accesskit::Role::Document, "Continuous").is_some());
        window.get_by_label("First word here.").click();
        window.run_steps(3);
        window.get_by_label("Formatted text").focus();
        window.run_steps(2);
        window.key_press(egui::Key::End);
        window.run_steps(2);
        window.get_by_label("Formatted text").type_text(" Now");
        window.run_steps(2);
        assert!(window.state_mut().commit_edits());
        window.run_steps(2);
        let source = std::fs::read_to_string(&file).unwrap();
        assert_eq!(source, "# Title\n\nFirst *word* here.\n", "nothing is written before saving");
        // The Text view shows the edited source in the text editor.
        window.get_by_label("Text Ctrl+3").click();
        window.run_steps(3);
        assert!(window.state().app().source_editor().is_some(), "the Text button shows the source");
        let shown = window.get_by_label("Document text").accesskit_node().value().unwrap_or_default();
        assert_eq!(shown, "# Title\n\nFirst *word* here. Now\n");
        // Ctrl+2 while the editor has the keyboard returns to Continuous.
        window.get_by_label("Document text").focus();
        window.run_steps(2);
        window.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num2);
        window.run_steps(3);
        assert!(window.state().app().markup_blocks().is_some());
    }

    #[test]
    fn linux_documents_switch_pages_and_continuous() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("letter.docx");
        let mut doc = super::Doc::new();
        doc.edit("Dear reader".into()).unwrap();
        std::fs::write(&file, doc.doc.encode(doc42_core::rich::Format::Docx).unwrap()).unwrap();
        let mut window = egui42::testing::harness(Box::new(super::Doc::new()), Some(&file), false);
        assert!(window.query_by_role_and_label(egui::accesskit::Role::Document, "Page").is_some(), "documents open in Pages");
        assert!(window.query_by_label_contains("Text Ctrl+3").is_none(), "documents have no Text view");
        window.get_by_label("Continuous Ctrl+2").click();
        window.run_steps(3);
        assert_eq!(window.state().app().continuous_layout(), Some(true));
        assert!(window.query_by_role_and_label(egui::accesskit::Role::Document, "Continuous").is_some());
        window.get_by_label("Pages Ctrl+1").click();
        window.run_steps(3);
        assert!(window.query_by_role_and_label(egui::accesskit::Role::Document, "Page").is_some());
    }

    static PRINTED: std::sync::Mutex<Vec<(Vec<String>, Vec<u8>)>> = std::sync::Mutex::new(Vec::new());
    fn fake_printers() -> (Vec<String>, Option<String>) {
        (vec!["Office".into(), "Draft".into()], Some("Draft".into()))
    }
    fn fake_submit(args: &[String]) -> Result<String, String> {
        let bytes = std::fs::read(args.last().unwrap()).unwrap();
        PRINTED.lock().unwrap().push((args.to_vec(), bytes));
        Ok("request id is Draft-1".into())
    }

    #[test]
    fn linux_prints_documents_through_cups_with_the_pdf_layout() {
        use doc42_core::rich::{Block, Format, RichDocument};
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("long.docx");
        let mut doc = RichDocument::new();
        doc.transact(|s| {
            let Block::Paragraph(first) = s.blocks[0].clone() else { unreachable!() };
            s.blocks = (1..=120u64)
                .map(|i| {
                    let mut p = first.clone();
                    p.id = i;
                    p.runs[0].text = format!("Paragraph {i} of a document long enough for several printed pages.");
                    Block::Paragraph(p)
                })
                .collect();
            s.next_id = 121;
            Ok(())
        })
        .unwrap();
        std::fs::write(&file, doc.encode(Format::Docx).unwrap()).unwrap();
        let reopened = RichDocument::decode(&std::fs::read(&file).unwrap(), Format::Docx).unwrap();
        let expected = doc42_core::rich::pdf::state_layout(reopened.state()).unwrap().pages.len();
        assert!(expected >= 3, "{expected}");
        let mut window = egui42::testing::harness(Box::new(super::Doc::new()), Some(&file), false);
        window.state_mut().set_spooler(egui42::Spooler { printers: fake_printers, submit: fake_submit });
        assert!(window.state().app().status().starts_with("Word · "), "{}", window.state().app().status());
        // Main menu › Print… (Ctrl+P) opens the print dialog over the PDF pages, which are the Pages view's layout.
        egui42::testing::open_main_menu(&mut window);
        window.get_all_by_label_contains("Print").last().unwrap().click();
        window.run_steps(3);
        assert_eq!(window.state().print_dialog_pages(), Some(expected));
        let printer = window.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Printer").accesskit_node().value();
        assert_eq!(printer.as_deref(), Some("Draft"), "the default printer is chosen");
        window.get_by_role_and_label(egui::accesskit::Role::Button, "Print").click();
        window.run_steps(3);
        assert_eq!(window.state().print_dialog_pages(), None, "the dialog closes once the job is accepted");
        let (args, pdf) = PRINTED.lock().unwrap().pop().expect("a job went to lp");
        assert_eq!(&args[..6], ["-t", "long.docx", "-n", "1", "-d", "Draft"]);
        assert!(args.contains(&"print-scaling=none".to_string()), "A4 documents print at actual size: {args:?}");
        assert_eq!(lopdf::Document::load_mem(&pdf).unwrap().get_pages().len(), expected, "print == PDF == Pages layout");
        // Ctrl+P works while the page has the keyboard too.
        window.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::P);
        window.run_steps(3);
        assert_eq!(window.state().print_dialog_pages(), Some(expected));
        window.get_by_label("Cancel").click();
        window.run_steps(3);
        assert_eq!(window.state().print_dialog_pages(), None);
    }

    #[test]
    fn linux_epub_has_continuous_only_and_word97_saves_as_docx() {
        let dir = tempfile::tempdir().unwrap();
        let epub = dir.path().join("book.epub");
        std::fs::write(&epub, include_bytes!("../../../crates/doc42-core/fixtures/epub3-sample.epub")).unwrap();
        let window = egui42::testing::harness(Box::new(super::Doc::new()), Some(&epub), false);
        assert_eq!(window.state().app().continuous_layout(), Some(true));
        assert!(window.query_by_role_and_label(egui::accesskit::Role::RadioGroup, "View").is_none(), "EPUB: no view buttons");
        assert!(window.query_by_role_and_label(egui::accesskit::Role::Document, "Continuous").is_some());
        assert!(window.state().app().status().starts_with("EPUB · "), "{}", window.state().app().status());
        assert!(window.query_by_label("Zoom 100%").is_some(), "the status bar keeps the zoom control");

        let doc = dir.path().join("old.doc");
        std::fs::write(&doc, include_bytes!("../../../crates/doc42-core/fixtures/word97-basic.doc")).unwrap();
        let mut window = egui42::testing::harness(Box::new(super::Doc::new()), Some(&doc), false);
        assert!(window.query_by_label("Pages Ctrl+1").is_some() && window.query_by_label("Continuous Ctrl+2").is_some());
        assert!(window.state().app().status().starts_with("Word 97 · "), "{}", window.state().app().status());
        // Save never overwrites the .doc: it asks for a name, offering Word (.docx) with the explanation.
        window.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::COMMAND, egui::Key::S);
        window.run_steps(3);
        assert!(window.query_by_label_contains("Word 97 files are saved as .docx").is_some());
        window.get_all_by_label("Save").last().unwrap().click();
        window.run_steps(4);
        let saved = dir.path().join("old.docx");
        assert!(saved.exists(), "saved as old.docx");
        assert!(window.state().app().status().starts_with("Word · "), "the window now edits the .docx: {}", window.state().app().status());
        assert_eq!(std::fs::read(&doc).unwrap(), include_bytes!("../../../crates/doc42-core/fixtures/word97-basic.doc"));
    }

    #[test]
    fn linux_window_open_and_cancel_save_as() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("first.txt");
        let other = dir.path().join("second.txt");
        std::fs::write(&file, "First").unwrap();
        std::fs::write(&other, "Second").unwrap();
        let mut window = egui42::testing::harness(Box::new(super::Doc::new()), Some(&file), false);
        let shortcut = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
        window.get_by_label("Document text").focus();
        window.run_steps(2);
        window.get_by_label("Document text").type_text("unsaved");
        window.run_steps(2);
        window.key_press_modifiers(shortcut, egui::Key::O);
        window.run_steps(3);
        window.get_by_label("second.txt").click();
        window.run_steps(2);
        window.get_all_by_label("Open").last().unwrap().click();
        window.run_steps(3);
        window.get_by_label("Don't Save").click();
        window.run_steps(3);
        assert!(window.get_by_label("Document text").accesskit_node().value().unwrap().contains("Second"));
        assert_eq!(std::fs::read_to_string(file).unwrap(), "First");

        window.key_press_modifiers(shortcut, egui::Key::N);
        window.run_steps(3);
        window.get_by_label("Document text").focus();
        window.run_steps(2);
        window.get_by_label("Document text").type_text("new draft");
        window.run_steps(2);
        window.key_press_modifiers(shortcut, egui::Key::Q);
        window.run_steps(3);
        window.get_all_by_label("Save").last().unwrap().click();
        window.run_steps(3);
        window.get_by_label("Cancel").click();
        window.run_steps(3);
        assert!(window.get_by_label("Document text").accesskit_node().value().unwrap().contains("new draft"));
    }

    #[test]
    fn linux_save_protects_external_changes_and_rechecks_confirmed_replacements() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.txt");
        let neighbour = dir.path().join("neighbour.txt");
        std::fs::write(&source, "Original").unwrap();
        std::fs::write(&neighbour, "Other document").unwrap();
        let mut window = egui42::testing::harness(Box::new(super::Doc::new()), Some(&source), false);
        let shortcut = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
        window.get_by_label("Document text").focus();
        window.run_steps(2);
        window.get_by_label("Document text").type_text("DRAFT");
        window.run_steps(2);
        std::fs::write(&source, "Externally edited").unwrap();
        window.key_press_modifiers(shortcut, egui::Key::S);
        window.run_steps(3);
        window.get_by_label("Cancel").click();
        window.run_steps(3);
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "Externally edited");
        assert!(window.get_by_label("Document text").accesskit_node().value().unwrap().contains("DRAFT"));

        window.key_press_modifiers(shortcut, egui::Key::S);
        window.run_steps(3);
        window.get_by_label("Save Copy…").click();
        window.run_steps(3);
        window.get_all_by_label("Save").last().unwrap().click();
        window.run_steps(3);
        let copy = dir.path().join("source (Copy).txt");
        assert!(std::fs::read_to_string(&copy).unwrap().contains("DRAFT"));
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "Externally edited");

        for attempt in 0..2 {
            // Save As converts: the format is chosen in the Save As window.
            egui42::testing::save_as(&mut window, "UTF-8 text");
            window.get_by_label("neighbour.txt").click();
            window.run_steps(3);
            window.get_all_by_label("Save").last().unwrap().click();
            window.run_steps(3);
            if attempt == 0 {
                assert_eq!(std::fs::read_to_string(&neighbour).unwrap(), "Other document");
                window.get_by_label("Cancel").click();
                window.run_steps(3);
                window.get_all_by_label("Save").last().unwrap().click();
                window.run_steps(3);
                std::fs::write(&neighbour, "Changed during confirmation").unwrap();
            }
            window.get_by_label("Replace").click();
            window.run_steps(4);
            if attempt == 0 {
                assert_eq!(std::fs::read_to_string(&neighbour).unwrap(), "Changed during confirmation");
            }
        }
        assert_eq!(std::fs::read(&neighbour).unwrap(), std::fs::read(&copy).unwrap());
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "Externally edited");
    }

    #[test]
    fn linux_window_reviews_unsaved_text() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("original.txt");
        std::fs::write(&file, "Original").unwrap();
        let mut window = egui42::testing::harness(Box::new(super::Doc::new()), Some(&file), false);
        let shortcut = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
        window.get_by_label("Document text").focus();
        window.run_steps(2);
        window.get_by_label("Document text").type_text("DRAFT");
        window.run_steps(2);
        window.key_press_modifiers(shortcut, egui::Key::N);
        window.run_steps(3);
        window.get_by_label("Cancel").click();
        window.run_steps(3);
        assert!(window.get_by_label("Document text").accesskit_node().value().unwrap().contains("DRAFT"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Original");

        // The title-bar close uses the same review. An unwritable destination keeps the draft open.
        window.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
        window.step();
        assert!(window.output().viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::CancelClose));
        window.run_steps(3);
        let backup = dir.path().join("original-backup.txt");
        std::fs::rename(&file, &backup).unwrap();
        std::fs::create_dir(&file).unwrap();
        window.get_all_by_label("Save").last().unwrap().click();
        window.run_steps(3);
        assert!(window.get_by_label("Document text").accesskit_node().value().unwrap().contains("DRAFT"));
        assert!(file.is_dir());

        std::fs::remove_dir(&file).unwrap();
        std::fs::rename(backup, &file).unwrap();
        window.key_press_modifiers(shortcut, egui::Key::N);
        window.run_steps(3);
        window.get_all_by_label("Save").last().unwrap().click();
        window.run_steps(3);
        let mut reopened = super::Doc::new();
        reopened.open(&file).unwrap();
        assert!(reopened.text().contains("DRAFT"));
        assert!(!window.get_by_label("Document text").accesskit_node().value().unwrap_or_default().contains("DRAFT"));
    }

    #[test]
    fn linux_window_states() {
        let dir = std::env::temp_dir().join(format!("off42-ui-{}-{}", env!("CARGO_PKG_NAME"), std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        #[allow(unused_variables)]
        let sample: Option<std::path::PathBuf> = { let p = dir.join("Quarterly report.md");
            std::fs::write(&p, "# Quarterly report\n\nRevenue grew by **12%** while costs stayed flat.\n\n## Next steps\n\n- Hire two engineers\n- Ship the browser version\n").unwrap();
            Some(p) };
        // Markdown opens in the Continuous view (no sheet).
        egui42::testing::capture_states(env!("CARGO_PKG_NAME"), || Box::new(super::Doc::new()), sample.as_deref(), &["Continuous", "Quarterly report"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod epub_and_word97 {
    use super::*;
    use modes::{VIEW_CONTINUOUS, VIEW_PAGES, VIEW_TEXT};

    fn opened(dir: &Path, name: &str, bytes: &[u8]) -> Doc {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let mut doc = Doc::new();
        doc.open(&path).unwrap();
        doc
    }

    fn pdf_pages(job: Option<suite42_app::PrintJob>) -> (usize, bool) {
        match job {
            Some(suite42_app::PrintJob::ActualSizePdf(pdf)) => (lopdf::Document::load_mem(&pdf).unwrap().get_pages().len(), false),
            Some(suite42_app::PrintJob::FitPdf(pdf)) => (lopdf::Document::load_mem(&pdf).unwrap().get_pages().len(), true),
            _ => panic!("documents print a PDF"),
        }
    }

    #[test]
    fn views_print_and_save_follow_epub_and_word97() {
        let dir = tempfile::tempdir().unwrap();
        let epub = opened(dir.path(), "book.epub", include_bytes!("../../../crates/doc42-core/fixtures/epub3-sample.epub"));
        assert_eq!(epub.views(), [VIEW_CONTINUOUS], "EPUB is reflowable: Continuous only");
        assert!(epub.view_switch().is_none(), "one view: no buttons");
        assert_eq!(epub.continuous_layout(), Some(true));
        assert!(epub.command_state(VIEW_CONTINUOUS).checked && !epub.command_state(VIEW_PAGES).enabled && !epub.command_state(VIEW_TEXT).enabled);
        assert!(epub.can_save_in_place(), "an EPUB is edited and saved as EPUB");
        assert!(epub.save_format_note("epub", None).is_none(), "its own format keeps everything");
        assert!(epub.status().starts_with("EPUB · "), "{}", epub.status());

        let word97 = opened(dir.path(), "old.doc", include_bytes!("../../../crates/doc42-core/fixtures/word97-basic.doc"));
        assert_eq!(word97.views(), [VIEW_PAGES, VIEW_CONTINUOUS]);
        assert_eq!(word97.view_switch().unwrap().0.iter().map(|v| v.1).collect::<Vec<_>>(), ["Pages", "Continuous"]);
        assert!(!word97.can_save_in_place(), "Word 97 files are never overwritten");
        assert_eq!(word97.save_formats()[0].id, "docx", "Save As opens on Word (.docx)");
        assert_eq!(word97.save_format_note("docx", None).as_deref(), Some("Word 97 files are saved as .docx"));
        assert!(word97.open_formats().iter().any(|f| f.id == "doc" && f.extensions == ["doc"]));
        assert!(!word97.save_formats().iter().any(|f| f.id == "doc"), "DOC42 never writes .doc");
        // Printed pages are the shared layout's: the same count as the PDF writer and the Pages view lay out.
        let expected = doc42_core::rich::pdf::state_layout(word97.doc.state()).unwrap().pages.len();
        let (pages, fit) = pdf_pages(word97.print_job(315));
        assert_eq!(pages, expected);
        assert!(fit, "a US Letter document is fitted to the printer's paper");
        assert!(word97.prints_pdf(315) && word97.command_state(315).enabled);

        // Saving the Word 97 document as .docx converts it: the window then edits the .docx.
        let mut word97 = word97;
        let target = dir.path().join("old.docx");
        let (revision, bundle) = word97.save_bundle_to("docx", &target, false).unwrap().unwrap();
        std::fs::write(&target, &bundle.main).unwrap();
        word97.saved_snapshot(revision);
        assert!(word97.can_save_in_place() && word97.status().starts_with("Word · "), "{}", word97.status());
        let reopened = RichDocument::decode(&bundle.main, Format::Docx).unwrap();
        assert!(reopened.editor_text().unwrap_or_default().contains("Привет, мир"));

        // A Word document saved as EPUB becomes an EPUB window (Continuous only), with the loss line first.
        let docx = opened(dir.path(), "again.docx", &bundle.main);
        assert_eq!(docx.save_format_note("epub", None).as_deref(), Some("EPUB does not keep page setup, headers or footers."));
        let mut docx = docx;
        let book = dir.path().join("again.epub");
        let (revision, bundle) = docx.save_bundle_to("epub", &book, false).unwrap().unwrap();
        word97_round(&bundle.main);
        docx.saved_snapshot(revision);
        assert_eq!(docx.views(), [VIEW_CONTINUOUS]);
        assert_eq!(docx.continuous_layout(), Some(true));
    }

    /// Save As HTML, Markdown or text from an opened Word document was refused ("conversion would discard retained
    /// Word package parts"). Now any document converts, pictures included, and the window follows the new file.
    #[test]
    fn word_documents_save_as_html_markdown_and_text() {
        let dir = tempfile::tempdir().unwrap();
        let fixture = include_bytes!("../../../crates/doc42-core/fixtures/python-docx-single-column.docx");
        for format in ["html", "md", "txt"] {
            let mut doc = opened(dir.path(), "word.docx", fixture);
            assert!(!doc.doc.state().docx_parts.is_empty(), "the fixture keeps Word package parts");
            let strict = doc.doc.encode(suite42_app::office::document_format(format).unwrap());
            assert!(strict.is_err(), "{format}: the core's own export still refuses the loss");
            assert!(doc.save_format_note(format, None).is_some(), "{format}: the loss line is shown first");
            let target = dir.path().join(format!("word.{format}"));
            let (revision, bundle) = doc.save_bundle_to(format, &target, false).unwrap().unwrap();
            assert!(!bundle.main.is_empty());
            std::fs::write(&target, &bundle.main).unwrap();
            doc.saved_snapshot(revision);
            assert!(!doc.is_rich(), "{format}: the window now edits the saved file as text");
            let reopened = RichDocument::decode(&bundle.main, suite42_app::office::document_format(format).unwrap()).unwrap();
            let words = reopened.statistics().words;
            assert!(words > 0 && words == RichDocument::decode(fixture, Format::Docx).unwrap().statistics().words, "{format}");
        }

        // A Word 97 picture is written next to the Markdown file and read from there again.
        let mut word97 = opened(dir.path(), "picture.doc", include_bytes!("../../../crates/doc42-core/fixtures/word97-picture.doc"));
        let picture = word97.doc.state().blocks.iter().find_map(|b| match b {
            Block::Image(i) => Some(i.data.clone()),
            _ => None,
        }).expect("the fixture has a picture");
        let target = dir.path().join("picture.md");
        let (revision, bundle) = word97.save_bundle_to("md", &target, false).unwrap().unwrap();
        assert_eq!(bundle.sidecars.len(), 1);
        assert!(bundle.sidecars[0].relative_path.starts_with("picture.assets"), "{:?}", bundle.sidecars[0].relative_path);
        assert_eq!(bundle.sidecars[0].bytes, picture);
        std::fs::write(&target, &bundle.main).unwrap();
        std::fs::create_dir_all(dir.path().join("picture.assets")).unwrap();
        std::fs::write(dir.path().join(&bundle.sidecars[0].relative_path), &bundle.sidecars[0].bytes).unwrap();
        word97.saved_snapshot(revision);
        assert!(!word97.is_rich());
        let base = dir.path().to_path_buf();
        let reopened = RichDocument::decode_with_resources(&bundle.main, Format::Markdown, &|r| resolve_local_image(&base, r)).unwrap();
        assert!(reopened.state().blocks.iter().any(|b| matches!(b, Block::Image(i) if i.data == picture)));
    }

    /// Windows Print layout preview (316) used RichEdit's pagination, whose page breaks differed from the printed
    /// PDF. It now shows the shared layout's pages, the same as printing, for documents and text files alike.
    #[test]
    fn print_preview_shows_the_printed_pages() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = opened(dir.path(), "table.doc", include_bytes!("../../../crates/doc42-core/fixtures/word97-table.doc"));
        assert!(doc.rich_preview(316).is_none(), "no host previews through RichEdit");
        assert!(doc.command_state(316).enabled);
        doc.open_print_preview().unwrap();
        let view = doc.page_view().expect("the preview shows pages");
        let expected = doc42_core::rich::pdf::state_layout(doc.doc.state()).unwrap();
        assert_eq!(view.pages.len(), expected.pages.len());
        let printed = pdf_pages(doc.print_job(315)).0;
        assert_eq!(view.pages.len(), printed, "the preview has the printed pages");
        assert_eq!(view.pages[0].geometry, text_pages::geometry(&expected.pages[0].page));
        assert!(!view.pages[0].scene.items.is_empty());
        assert!(doc.text_readonly() && doc.command_state(316).checked && doc.current_view().is_none());
        assert!(std::sync::Arc::ptr_eq(&view.pages, &doc.page_view().unwrap().pages), "laid out once while unchanged");
        // Any other command returns to the editor.
        doc.action(modes::VIEW_PAGES).unwrap();
        assert!(doc.page_view().is_none() && !doc.text_readonly());

        // Text files preview the pages they print on every host.
        let mut text = opened(dir.path(), "notes.txt", b"One\nTwo\n");
        text.action(316).unwrap();
        assert_eq!(text.page_view().unwrap().pages.len(), 1);
    }

    fn word97_round(epub: &[u8]) {
        let book = RichDocument::decode(epub, Format::Epub).unwrap();
        let text: String = book.state().blocks.iter().filter_map(|b| match b {
            Block::Paragraph(p) => Some(p.runs.iter().map(|r| r.text.as_str()).collect::<String>()),
            _ => None,
        }).collect::<Vec<_>>().join("\n");
        assert!(text.contains("Привет, мир"), "{text}");
    }

    #[test]
    fn formatted_documents_print_the_pdf_on_every_host() {
        let mut doc = Doc::new();
        doc.edit("Printed through the shared layout".into()).unwrap();
        let expected = doc42_core::rich::pdf::state_layout(doc.doc.state()).unwrap().pages.len();
        let (pages, fit) = pdf_pages(doc.print_job(315));
        assert_eq!((pages, fit), (expected, false), "A4 prints at actual size");
        assert!(doc.print_job(316).is_none());
    }
}
