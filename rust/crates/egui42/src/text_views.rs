//! DOC42's text editor (Markup view, text and source files) and the formatted Markdown/HTML view.
//!
//! The text editor is a monospaced `TextEdit` with a line-number gutter, the caret line tinted and colouring from
//! `App::source_tokens`; Return, Tab, Shift-Tab, Ctrl+/ and Ctrl+]/[ go to `App::source_key`, Undo/Redo to the
//! app's history. The formatted view draws doc42-core markup blocks; a click edits one paragraph (or table cell)
//! as plain text, and the change goes back as one `App::markup_replace` of the rendered text.
use doc42_core::markup::{Block, PieceKind, SpanKind, Style};
use eframe::egui::{
    self, text::LayoutJob, Color32, FontId, Key, Modifiers, Rect, Sense, Stroke, TextFormat, Ui, Vec2,
};
use std::collections::HashMap;
use std::path::Path;
use suite42_app::{App, SourceEditor, SourceKey, SourceToken};

fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

/// UTF-16 offset of a character index.
pub(crate) fn utf16_of_char(s: &str, chars: usize) -> usize {
    s.chars().take(chars).map(char::len_utf16).sum()
}

/// Character index of a UTF-16 offset.
pub(crate) fn char_of_utf16(s: &str, units: usize) -> usize {
    let mut u = 0;
    for (i, c) in s.chars().enumerate() {
        if u >= units {
            return i;
        }
        u += c.len_utf16();
    }
    s.chars().count()
}

/// Text of a UTF-16 range.
fn slice16(s: &str, from: usize, to: usize) -> &str {
    let byte = |u: usize| {
        let mut units = 0;
        for (b, c) in s.char_indices() {
            if units >= u {
                return b;
            }
            units += c.len_utf16();
        }
        s.len()
    };
    let (a, b) = (byte(from), byte(to.max(from)));
    &s[a..b]
}

pub(crate) enum CodeAction {
    Key(SourceKey),
    Undo,
    Redo,
    /// An app command for a Ctrl+letter shortcut of the editor (`App::source_shortcut`).
    Command(u16),
}

#[derive(Default)]
pub(crate) struct CodeEditor {
    tokens: Option<(u64, Vec<SourceToken>)>,
    pub(crate) selection: (usize, usize),
    /// A selection to show at the next frame (after an editing key or Undo).
    pub(crate) requested: Option<(usize, usize)>,
}

pub(crate) struct CodeOutput {
    pub changed: bool,
    pub lost: bool,
    pub action: Option<CodeAction>,
    pub selection_changed: bool,
}

pub(crate) const EDITOR_ID: &str = "off42-source-editor";

fn token_colour(kind: u8, dark: bool) -> Color32 {
    match (kind, dark) {
        (0, false) => Color32::from_rgb(0x00, 0x80, 0x00),
        (0, true) => Color32::from_rgb(0x6a, 0x99, 0x55),
        (1, false) => Color32::from_rgb(0xa3, 0x15, 0x15),
        (1, true) => Color32::from_rgb(0xce, 0x91, 0x78),
        (2, false) => Color32::from_rgb(0x80, 0x00, 0x80),
        (2, true) => Color32::from_rgb(0x9c, 0xdc, 0xfe),
        (3, false) => Color32::from_rgb(0x09, 0x69, 0xda),
        (3, true) => Color32::from_rgb(0xb5, 0xce, 0xa8),
        (_, false) => Color32::from_rgb(0xaf, 0x00, 0xdb),
        (_, true) => Color32::from_rgb(0xc5, 0x86, 0xc0),
    }
}

impl CodeEditor {
    fn tokens_for(cache: &mut Option<(u64, Vec<SourceToken>)>, app: &dyn App, text: &str) -> Vec<SourceToken> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        let key = h.finish();
        if cache.as_ref().is_none_or(|(k, _)| *k != key) {
            *cache = Some((key, app.source_tokens(text)));
        }
        cache.as_ref().map(|(_, t)| t.clone()).unwrap_or_default()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        text: &mut String,
        app: &dyn App,
        editor: &SourceEditor,
        zoom: f32,
        ink: Color32,
        muted: Color32,
        tint: Color32,
    ) -> CodeOutput {
        let id = egui::Id::unique(EDITOR_ID);
        let mut action = None;
        if ui.memory(|m| m.has_focus(id)) {
            ui.input_mut(|i| {
                action = if i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || i.consume_key(Modifiers::COMMAND, Key::Y) {
                    Some(CodeAction::Redo)
                } else if i.consume_key(Modifiers::COMMAND, Key::Z) {
                    Some(CodeAction::Undo)
                } else if i.consume_key(Modifiers::SHIFT, Key::Tab) {
                    Some(CodeAction::Key(SourceKey::ShiftLeft))
                } else if i.consume_key(Modifiers::NONE, Key::Tab) {
                    Some(CodeAction::Key(SourceKey::Tab))
                } else if i.consume_key(Modifiers::NONE, Key::Enter) {
                    Some(CodeAction::Key(SourceKey::Newline))
                } else if i.consume_key(Modifiers::COMMAND, Key::Slash) {
                    Some(CodeAction::Key(SourceKey::ToggleComment))
                } else if i.consume_key(Modifiers::COMMAND, Key::CloseBracket) {
                    Some(CodeAction::Key(SourceKey::ShiftRight))
                } else if i.consume_key(Modifiers::COMMAND, Key::OpenBracket) {
                    Some(CodeAction::Key(SourceKey::ShiftLeft))
                } else {
                    app.source_shortcut('L').filter(|_| i.consume_key(Modifiers::COMMAND, Key::L)).map(CodeAction::Command)
                };
            });
        }
        if let Some((a, b)) = self.requested.take() {
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let range = egui::text::CCursorRange::two(
                egui::text::CCursor::new(char_of_utf16(text, a)),
                egui::text::CCursor::new(char_of_utf16(text, b)),
            );
            state.cursor.set_char_range(Some(range));
            egui::TextEdit::store_state(ui.ctx(), id, state);
            ui.memory_mut(|m| m.request_focus(id));
        }
        let font = FontId::monospace(13.0 * zoom);
        let dark = ui.visuals().dark_mode;
        let wrap = editor.wrap;
        let lines = text.matches('\n').count() + 1;
        let digit = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let gutter = digit * (lines.to_string().len().max(2) as f32) + 16.0 * zoom;
        let cache = &mut self.tokens;
        let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
            let s = buf.as_str();
            let tokens = Self::tokens_for(cache, app, s);
            let plain = TextFormat::simple(font.clone(), ink);
            let mut job = LayoutJob::default();
            let mut at = 0;
            for t in tokens {
                if t.start < at || t.end > s.len() {
                    continue;
                }
                job.append(&s[at..t.start], 0.0, plain.clone());
                job.append(&s[t.start..t.end], 0.0, TextFormat::simple(font.clone(), token_colour(t.kind, dark)));
                at = t.end;
            }
            job.append(&s[at..], 0.0, plain);
            job.wrap.max_width = if wrap { wrap_width } else { f32::INFINITY };
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let mut output = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (gutter_rect, _) = ui.allocate_exact_size(Vec2::new(gutter, 1.0), Sense::hover());
            let tint_shape = ui.painter().add(egui::Shape::Noop);
            let edit = egui::TextEdit::multiline(text)
                .id(id)
                .font(font.clone())
                .frame(egui::Frame::NONE)
                .desired_width(if wrap { ui.available_width() } else { f32::INFINITY })
                .desired_rows(30)
                .lock_focus(true)
                .layouter(&mut layouter);
            let shown = edit.show(ui);
            shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, "Document text"));
            // Line numbers on the first row of each line; the caret's line tinted.
            let galley = &shown.galley;
            let caret = shown.cursor_range.map(|r| r.primary.index.0);
            let mut chars = 0;
            let mut line = 1;
            let painter = ui.painter();
            for (i, row) in galley.rows.iter().enumerate() {
                let starts_line = i == 0 || galley.rows[i - 1].ends_with_newline;
                let y = shown.galley_pos.y + row.pos.y;
                let count = row.char_count_including_newline().0;
                if starts_line {
                    painter.text(
                        egui::pos2(gutter_rect.right() - 8.0 * zoom, y),
                        egui::Align2::RIGHT_TOP,
                        line.to_string(),
                        font.clone(),
                        muted,
                    );
                    line += 1;
                }
                if let Some(c) = caret {
                    let last = i + 1 == galley.rows.len();
                    if c >= chars && (c < chars + count || last) {
                        let rect = Rect::from_min_size(
                            egui::pos2(gutter_rect.left(), y),
                            Vec2::new(ui.max_rect().width().max(shown.response.rect.right() - gutter_rect.left()), row.size.y),
                        );
                        painter.set(tint_shape, egui::Shape::rect_filled(rect, 0.0, tint));
                    }
                }
                chars += count;
            }
            output = Some(shown);
        });
        let shown = output.expect("editor shown");
        let mut selection_changed = false;
        if let Some(range) = shown.cursor_range {
            let [a, b] = range.sorted_cursors();
            let selection = (utf16_of_char(text, a.index.0), utf16_of_char(text, b.index.0));
            if selection != self.selection {
                self.selection = selection;
                selection_changed = true;
            }
        }
        CodeOutput { changed: shown.response.changed(), lost: shown.response.lost_focus(), action, selection_changed }
    }
}

// MARK: - Formatted Markdown/HTML

struct Draft {
    /// Block and table cell being edited.
    key: (usize, usize),
    /// Rendered start of the edited text.
    from: usize,
    original: String,
    text: String,
    single_line: bool,
    /// Caret (characters) to place when the editor first shows.
    caret: Option<usize>,
}

#[derive(Default)]
pub(crate) struct MarkupBody {
    draft: Option<Draft>,
    pictures: HashMap<String, Option<egui::TextureHandle>>,
    commit: bool,
    modified: bool,
    selection: Option<(usize, usize)>,
}

/// Rendered start of each block (blocks joined with one `\n`).
pub(crate) fn starts(blocks: &[Block]) -> Vec<usize> {
    let mut at = 0;
    blocks
        .iter()
        .map(|b| {
            let s = at;
            at += b.len() + 1;
            s
        })
        .collect()
}

/// End of the block's leading generated text (its list marker).
fn marker_end(block: &Block) -> usize {
    let mut end = 0;
    let mut pieces: Vec<_> = block.pieces.iter().filter(|p| p.kind == PieceKind::Generated).collect();
    pieces.sort_by_key(|p| p.rendered[0]);
    for p in pieces {
        if p.rendered[0] == end {
            end = p.rendered[1];
        }
    }
    end
}

impl MarkupBody {
    pub(crate) fn invalidate_pictures(&mut self) {
        self.pictures.clear();
    }
    /// The draft's replacement of the rendered text: `from..to` and the new text.
    pub(crate) fn pending_edit(&self) -> Option<(usize, usize, String)> {
        let d = self.draft.as_ref()?;
        if d.original == d.text {
            return None;
        }
        let prefix: usize = d.original.chars().zip(d.text.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
        let (a, b) = (&d.original[prefix..], &d.text[prefix..]);
        let suffix: usize = a.chars().rev().zip(b.chars().rev()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
        let suffix = suffix.min(a.len()).min(b.len());
        let from = d.from + len16(&d.original[..prefix]);
        Some((from, from + len16(&a[..a.len() - suffix]), b[..b.len() - suffix].to_owned()))
    }
    pub(crate) fn clear(&mut self) {
        self.draft = None;
        self.commit = false;
        self.modified = false;
    }
    pub(crate) fn commit_requested(&self) -> bool {
        self.commit
    }
    pub(crate) fn modified(&self) -> bool {
        self.modified
    }
    /// Rendered selection in the paragraph being edited.
    pub(crate) fn selection(&self) -> Option<(usize, usize)> {
        self.selection
    }

    pub(crate) fn show(&mut self, ui: &mut Ui, blocks: &[Block], folder: Option<&Path>, zoom: f32, ink: Color32) {
        let starts = starts(blocks);
        let link = if ui.visuals().dark_mode { Color32::from_rgb(0x8a, 0xb4, 0xf8) } else { Color32::from_rgb(0x1a, 0x5f, 0xb4) };
        let soft = ink.gamma_multiply(0.6);
        for (i, block) in blocks.iter().enumerate() {
            let start = starts[i];
            match block.style {
                Style::Rule => {
                    ui.add_space(6.0 * zoom);
                    ui.separator();
                    ui.add_space(6.0 * zoom);
                    continue;
                }
                Style::Table => {
                    self.table(ui, i, block, start, zoom, ink);
                    ui.add_space(8.0 * zoom);
                    continue;
                }
                _ => {}
            }
            let indent = 24.0 * zoom * (block.lists.len() as f32 + f32::from(block.quote));
            let mut rect = ui.available_rect_before_wrap();
            rect.min.x += indent;
            let quote = block.quote > 0;
            let inner = ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
                self.paragraph(ui, i, block, start, zoom, if quote { soft } else { ink }, link);
                self.pictures_of(ui, block, folder, zoom);
            });
            if quote {
                let r = inner.response.rect;
                ui.painter().vline(r.left() - 10.0 * zoom, r.y_range(), Stroke::new(3.0 * zoom, soft.gamma_multiply(0.5)));
            }
            ui.add_space(if block.style == Style::Heading { 6.0 } else { 8.0 } * zoom);
        }
    }

    fn base_font(block: &Block, zoom: f32) -> FontId {
        match block.style {
            Style::Heading => crate::theme::semibold(
                match block.level {
                    1 => 28.0,
                    2 => 23.0,
                    3 => 19.0,
                    _ => 17.0,
                } * zoom,
            ),
            Style::Code | Style::Raw => FontId::monospace(14.0 * zoom),
            _ => FontId::proportional(16.0 * zoom),
        }
    }

    /// Layout of the block's rendered text `lo..hi` (UTF-16, block-relative) with its inline formatting.
    fn layout(block: &Block, lo: usize, hi: usize, zoom: f32, ink: Color32, link: Color32) -> LayoutJob {
        let base = Self::base_font(block, zoom);
        let mut job = LayoutJob::default();
        let mut at = 0usize;
        for c in block.text.chars() {
            let here = at;
            at += c.len_utf16();
            if here < lo || here >= hi {
                continue;
            }
            let span = |k: SpanKind| block.spans.iter().any(|s| s.kind == k && s.content[0] <= here && here < s.content[1]);
            let bold = span(SpanKind::Strong) || block.cells.iter().any(|cell| cell.header && cell.rendered[0] <= here && here < cell.rendered[1]);
            let size = base.size;
            let font = if span(SpanKind::Code) {
                FontId::monospace(size * 0.92)
            } else if bold && block.style != Style::Heading {
                crate::theme::semibold(size)
            } else {
                base.clone()
            };
            let is_link = span(SpanKind::Link);
            let colour = if is_link { link } else { ink };
            let mut format = TextFormat::simple(font, colour);
            format.italics = span(SpanKind::Emphasis);
            if span(SpanKind::Underline) || is_link {
                format.underline = Stroke::new(1.0, colour);
            }
            if span(SpanKind::Strike) {
                format.strikethrough = Stroke::new(1.0, colour);
            }
            if span(SpanKind::Mark) {
                format.background = Color32::from_rgba_unmultiplied(0xff, 0xe0, 0x66, 0x90);
            }
            let shown = match c {
                '\u{FFFC}' => '\u{25A3}',
                '\u{2028}' => '\n',
                c => c,
            };
            let mut buf = [0u8; 4];
            job.append(shown.encode_utf8(&mut buf), 0.0, format);
        }
        job
    }

    fn start_draft(&mut self, key: (usize, usize), from: usize, original: &str, single_line: bool, caret: Option<usize>) {
        self.draft = Some(Draft { key, from, original: original.to_owned(), text: original.to_owned(), single_line, caret });
        self.commit = false;
        self.modified = false;
    }

    /// The draft editor for `key`, if that block or cell is being edited. Returns whether it was shown.
    fn draft_editor(&mut self, ui: &mut Ui, key: (usize, usize), font: FontId) -> bool {
        let Some(draft) = self.draft.as_mut().filter(|d| d.key == key) else { return false };
        let id = egui::Id::unique(("off42-markup-draft", key));
        if let Some(caret) = draft.caret.take() {
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(caret))));
            egui::TextEdit::store_state(ui.ctx(), id, state);
            ui.memory_mut(|m| m.request_focus(id));
        }
        let edit = if draft.single_line { egui::TextEdit::singleline(&mut draft.text) } else { egui::TextEdit::multiline(&mut draft.text).desired_rows(1) };
        let shown = edit.id(id).font(font).desired_width(f32::INFINITY).show(ui);
        shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, "Formatted text"));
        self.modified |= shown.response.changed();
        if let Some(range) = shown.cursor_range {
            let [a, b] = range.sorted_cursors();
            self.selection = Some((draft.from + utf16_of_char(&draft.text, a.index.0), draft.from + utf16_of_char(&draft.text, b.index.0)));
        }
        if ui.memory(|m| m.is_above_modal_layer(ui.layer_id())) && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.clear();
        } else if shown.response.lost_focus() {
            self.commit = true;
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn paragraph(&mut self, ui: &mut Ui, index: usize, block: &Block, start: usize, zoom: f32, ink: Color32, link: Color32) {
        let marker = marker_end(block);
        let font = Self::base_font(block, zoom);
        if self.draft.as_ref().is_some_and(|d| d.key == (index, usize::MAX)) {
            if marker > 0 {
                let text = slice16(&block.text, 0, marker).trim().to_owned();
                ui.label(egui::RichText::new(text).font(font.clone()).color(ink));
            }
            self.draft_editor(ui, (index, usize::MAX), font);
            return;
        }
        let mut job = LayoutJob::default();
        if marker > 0 {
            let text = format!("{}  ", slice16(&block.text, 0, marker).trim());
            job.append(&text, 0.0, TextFormat::simple(font.clone(), ink));
        }
        let marker_chars = job.text.chars().count();
        let body = Self::layout(block, marker, block.len(), zoom, ink, link);
        for section in &body.sections {
            job.append(&body.text[section.byte_range.start.0..section.byte_range.end.0], 0.0, section.format.clone());
        }
        if job.text.is_empty() {
            job.append(" ", 0.0, TextFormat::simple(font.clone(), ink));
        }
        let code = matches!(block.style, Style::Code | Style::Raw);
        let frame = if code { egui::Frame::new().fill(ink.gamma_multiply(0.06)).inner_margin(6.0 * zoom) } else { egui::Frame::NONE };
        frame.show(ui, |ui| {
            let (pos, galley, response) = egui::Label::new(job).wrap().sense(Sense::click()).layout_in_ui(ui);
            ui.painter().galley(pos, galley.clone(), ink);
            let label = galley.text().to_owned();
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
            if response.clicked() && self.draft.is_none() {
                let caret = response.interact_pointer_pos().map(|p| galley.cursor_from_pos(p - pos).index.0.saturating_sub(marker_chars));
                // Enter in the editor types "\n", which the markup turns into a new paragraph.
                let original = slice16(&block.text, marker, block.len()).to_owned();
                self.start_draft((index, usize::MAX), start + marker, &original, false, caret);
            }
        });
    }

    fn table(&mut self, ui: &mut Ui, index: usize, block: &Block, start: usize, zoom: f32, ink: Color32) {
        let rows = block.cells.iter().map(|c| c.row).max().map_or(0, |r| r + 1);
        let columns = block.cells.iter().map(|c| c.column).max().map_or(1, |c| c + 1).max(1);
        let width = (ui.available_width() / columns as f32 - 10.0).max(40.0);
        let font = FontId::proportional(15.0 * zoom);
        egui::Grid::new(("markup-table", index)).spacing([0.0, 0.0]).show(ui, |ui| {
            for row in 0..rows {
                for column in 0..columns {
                    let cell = block.cells.iter().position(|c| c.row == row && c.column == column);
                    egui::Frame::new().stroke(Stroke::new(1.0, ink.gamma_multiply(0.3))).inner_margin(4.0 * zoom).show(ui, |ui| {
                        ui.set_width(width);
                        let Some(k) = cell else { return };
                        let c = &block.cells[k];
                        if self.draft_editor(ui, (index, k), font.clone()) {
                            return;
                        }
                        let job = Self::layout(block, c.rendered[0], c.rendered[1], zoom * 0.94, ink, ink);
                        let mut job = job;
                        if job.text.is_empty() {
                            job.append(" ", 0.0, TextFormat::simple(font.clone(), ink));
                        }
                        let (pos, galley, response) = egui::Label::new(job).wrap().sense(Sense::click()).layout_in_ui(ui);
                        ui.painter().galley(pos, galley.clone(), ink);
                        let label = galley.text().to_owned();
                        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Cell, true, &label));
                        if response.clicked() && self.draft.is_none() {
                            let caret = response.interact_pointer_pos().map(|p| galley.cursor_from_pos(p - pos).index.0);
                            let text = slice16(&block.text, c.rendered[0], c.rendered[1]).to_owned();
                            self.start_draft((index, k), start + c.rendered[0], &text, true, caret);
                        }
                    });
                }
                ui.end_row();
            }
        });
    }

    fn pictures_of(&mut self, ui: &mut Ui, block: &Block, folder: Option<&Path>, zoom: f32) {
        for piece in block.pieces.iter().filter(|p| p.kind == PieceKind::Atom) {
            let Some(src) = piece.src.as_deref() else { continue };
            let key = src.to_owned();
            let texture = self.pictures.entry(key.clone()).or_insert_with(|| load_picture(ui.ctx(), folder, src)).clone();
            match texture {
                Some(texture) => {
                    let size = texture.size_vec2() * zoom * 0.75;
                    let scale = (ui.available_width() / size.x).min(1.0);
                    ui.add(egui::Image::new((texture.id(), size * scale)).alt_text(src));
                }
                None => {
                    ui.label(egui::RichText::new(format!("\u{25A3} {src}")).italics().size(13.0 * zoom));
                }
            }
        }
    }
}

/// A picture the markup refers to: relative to the file's folder, or a file URL.
fn load_picture(ctx: &egui::Context, folder: Option<&Path>, src: &str) -> Option<egui::TextureHandle> {
    let decoded = percent_decode(src);
    let path = if let Some(rest) = decoded.strip_prefix("file://") {
        let rest = rest.strip_prefix('/').filter(|r| r.get(1..2) == Some(":")).unwrap_or(rest);
        std::path::PathBuf::from(rest)
    } else if decoded.contains("://") || decoded.starts_with("data:") {
        return None;
    } else {
        folder?.join(decoded.split(['?', '#']).next().unwrap_or(""))
    };
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() > 32 * 1024 * 1024 {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let decoded = image::load_from_memory(&bytes).ok()?;
    let pixels = if decoded.width().max(decoded.height()) > 1600 { decoded.thumbnail(1600, 1600) } else { decoded }.to_rgba8();
    let size = [pixels.width() as usize, pixels.height() as usize];
    Some(ctx.load_texture(format!("markup-picture-{}", path.display()), egui::ColorImage::from_rgba_unmultiplied(size, &pixels), egui::TextureOptions::LINEAR))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_and_char_offsets_round_trip() {
        let s = "a😀b";
        assert_eq!(utf16_of_char(s, 2), 3);
        assert_eq!(char_of_utf16(s, 3), 2);
        assert_eq!(slice16(s, 1, 3), "😀");
        assert_eq!(percent_decode("picture%201.png"), "picture 1.png");
    }

    #[test]
    fn a_draft_becomes_one_rendered_replacement() {
        let mut body = MarkupBody::default();
        body.start_draft((1, usize::MAX), 10, "First word", false, None);
        body.draft.as_mut().unwrap().text = "First new word".into();
        assert_eq!(body.pending_edit(), Some((16, 16, "new ".into())));
        body.draft.as_mut().unwrap().text = "First word\nNext".into();
        assert_eq!(body.pending_edit(), Some((20, 20, "\nNext".into())));
        body.clear();
        assert_eq!(body.pending_edit(), None);
    }

    #[test]
    fn list_markers_are_not_edited() {
        let session = doc42_core::markup::Session::new(doc42_core::markup::Kind::Markdown, "- one\n- two\n");
        let blocks = session.blocks();
        assert_eq!(marker_end(&blocks[0]), 3);
        assert_eq!(slice16(&blocks[0].text, marker_end(&blocks[0]), blocks[0].len()), "one");
        assert_eq!(starts(blocks), vec![0, 7]);
    }
}
