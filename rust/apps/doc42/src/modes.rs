//! DOC42's Markdown/HTML and text-file modes on the `App` surface: routing on open, commands, views, saving and
//! the projections both hosts draw. The rich-document paths in main.rs call in here first.
use crate::text_modes::{self, MarkupDoc, TextDoc};
use crate::Doc;
use doc42_core::markup::{Command, Kind, SpanKind};
use doc42_core::rich::{Format, RichDocument};
use doc42_core::source;
use std::path::{Path, PathBuf};
use suite42_app::{CommandSpec, CommandState, FileFormat, InputRequest, SourceEditor, SourceKey};

pub(crate) enum Mode {
    Rich,
    Markup(Box<MarkupDoc>),
    Text(Box<TextDoc>),
}

/// What a published save revision holds: the file's own text, or a conversion that becomes the document.
pub(crate) enum SavedSource {
    Own(String),
    Converted(Box<RichDocument>),
    /// Saved as Markdown, HTML or plain text: the window reopens the written file in its own text mode.
    Text(PathBuf, Vec<u8>),
}

/// Save As formats the window then edits as their own text.
pub(crate) fn text_target(format: &str) -> bool {
    matches!(format, "md" | "html" | "txt")
}

pub(crate) const STRIKE: u16 = 380;
pub(crate) const CODE: u16 = 381;
pub(crate) const HEADING_1: u16 = 382;
pub(crate) const HEADING_3: u16 = 384;
pub(crate) const QUOTE: u16 = 385;
pub(crate) const BODY: u16 = 386;
pub(crate) const MARKUP_VIEW: u16 = 390;
pub(crate) const WRAP_LINES: u16 = 391;
pub(crate) const GO_TO_LINE: u16 = 392;
pub(crate) const TOGGLE_COMMENT: u16 = 393;
pub(crate) const SHIFT_RIGHT: u16 = 394;
pub(crate) const SHIFT_LEFT: u16 = 395;
pub(crate) const FORMATTED: u16 = 396;
pub(crate) const MARKUP: u16 = 397;
/// The text laid out as printed pages, read-only (the Mac's "Pages" segment).
pub(crate) const PAGES: u16 = 398;
/// Back from the pages to the text editor ("Text" or "Code").
pub(crate) const SOURCE_VIEW: u16 = 399;
/// The three views, each offered only where it fits the file (`Doc::views`): paginated layout, the formatted
/// document without page breaks at the window's width, and the file's own text.
pub(crate) const VIEW_PAGES: u16 = 403;
pub(crate) const VIEW_CONTINUOUS: u16 = 404;
pub(crate) const VIEW_TEXT: u16 = 405;
const PRINT: u16 = 315;
const PRINT_PREVIEW: u16 = 316;

const LINK: u16 = 350;
const REMOVE_LINK: u16 = 351;
const INSERT_IMAGE: u16 = 310;
const INSERT_TABLE: u16 = 313;

/// Commands of the text editor and the formatted Markdown/HTML view (titles are the Mac's string keys).
pub(crate) fn command_specs() -> Vec<CommandSpec> {
    [
        (STRIKE, "Strikethrough", None),
        (CODE, "Code", None),
        (HEADING_1, "Heading 1", None),
        (383, "Heading 2", None),
        (HEADING_3, "Heading 3", None),
        (QUOTE, "Quote", None),
        (BODY, "Body", None),
        (REMOVE_LINK, "Remove Link", None),
        (GO_TO_LINE, "Go to Line…", Some("Ctrl+G")),
        (TOGGLE_COMMENT, "Toggle Comment", Some("Ctrl+/")),
        (SHIFT_RIGHT, "Shift Right", Some("Ctrl+]")),
        (SHIFT_LEFT, "Shift Left", Some("Ctrl+[")),
    ]
    .into_iter()
    .map(|(id, title, accelerator)| CommandSpec { id, title, accelerator, group: "Format" })
    .chain(view_specs())
    .collect()
}

/// View > Pages / Continuous / Text with their shortcuts (Cmd+1/2/3 on the Mac); the hosts show them in the View
/// menu (`view_actions`) and label the status-bar buttons with these accelerators.
pub(crate) fn view_specs() -> [CommandSpec; 3] {
    [(VIEW_PAGES, "Pages", "Ctrl+1"), (VIEW_CONTINUOUS, "Continuous", "Ctrl+2"), (VIEW_TEXT, "Text", "Ctrl+3")]
        .map(|(id, title, accelerator)| CommandSpec { id, title, accelerator: Some(accelerator), group: "View" })
}

pub(crate) fn view_title(id: u16) -> &'static str {
    match id {
        VIEW_PAGES => "Pages",
        VIEW_CONTINUOUS => "Continuous",
        _ => "Text",
    }
}

/// The view last chosen for paginated documents ("continuous") and for Markdown/HTML ("text"), kept between
/// sessions like Wrap Lines (not read or written by unit tests).
fn view_file(kind: &str) -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    suite42_app::storage::local_data().map(|d| d.join("DOC42").join(format!("view-{kind}")))
}
pub(crate) fn view_preference(kind: &str) -> Option<String> {
    view_file(kind).and_then(|p| std::fs::read_to_string(p).ok()).map(|v| v.trim().to_owned())
}
fn save_view_preference(kind: &str, value: &str) {
    if let Some(path) = view_file(kind) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, value);
    }
}

/// Richer formatting than the target format holds; `None` when nothing is lost.
pub(crate) fn loss_note(source: SourceKind, target: &str, current: Option<&Path>) -> Option<String> {
    let t = suite42_app::localization::text;
    match target {
        "pdf" => {
            let name = current.and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| t("Untitled"));
            Some(t("PDF can't be edited. This window stays with %@; the PDF is saved alongside.").replacen("%@", &name, 1))
        }
        "md" if matches!(source, SourceKind::Document | SourceKind::Html) => Some(t(
            "Markdown keeps headings, emphasis, lists, links, images and tables; colour, alignment, fonts and page setup are not saved.",
        )),
        "txt" if source != SourceKind::Plain => Some(t("Plain text keeps only the text; all formatting is dropped.")),
        "html" if source == SourceKind::Document => Some(t("HTML does not keep page setup, headers or footers.")),
        "epub" if source == SourceKind::Document => Some(t("EPUB does not keep page setup, headers or footers.")),
        _ => None,
    }
}

/// How much formatting the open file can hold, for the Save As loss line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceKind {
    /// Text and source files.
    Plain,
    Markdown,
    Html,
    /// DOC42 projects, Word, OpenDocument and RTF documents.
    Document,
}

/// Text files the text editor opens: source and configuration files, and .txt/.log/.text.
pub(crate) fn is_text_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let ext = Path::new(&lower).extension().and_then(|e| e.to_str()).unwrap_or("");
    if Kind::from_extension(ext).is_some() || suite42_app::office::document_format(ext).is_ok() && !matches!(ext, "txt" | "text") {
        return false;
    }
    matches!(ext, "txt" | "log" | "text")
        || source::language_for_file_name(name).is_some()
        || (!ext.is_empty() && source::language_for_file_name(&format!("x.{ext}")).is_some())
}

/// Extensions for the Open dialog's text-file filter.
pub(crate) const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "log", "text", "json", "xml", "yaml", "yml", "toml", "ini", "cfg", "conf", "csv", "tsv", "py", "rs", "js",
    "ts", "jsx", "tsx", "css", "scss", "c", "h", "cpp", "hpp", "cc", "cs", "java", "kt", "swift", "m", "mm", "go",
    "rb", "php", "pl", "lua", "sh", "bash", "zsh", "ps1", "bat", "sql", "r", "dart", "scala", "gradle", "properties",
    "svg",
];

/// A `'static` copy of a short string (file extensions, formatted labels), kept once.
pub(crate) fn intern(value: &str) -> &'static str {
    use std::sync::Mutex;
    static STORE: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut store = STORE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = store.iter().find(|s| **s == value) {
        return found;
    }
    let leaked: &'static str = Box::leak(value.to_owned().into_boxed_str());
    store.push(leaked);
    leaked
}

/// A one-element `'static` extension list, kept once per extension.
pub(crate) fn extension_list(ext: &str) -> &'static [&'static str] {
    use std::sync::Mutex;
    static LISTS: Mutex<Vec<&'static [&'static str]>> = Mutex::new(Vec::new());
    let ext = intern(ext);
    let mut lists = LISTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = lists.iter().find(|l| l[0] == ext) {
        return found;
    }
    let list: &'static [&'static str] = Box::leak(Box::new([ext]));
    lists.push(list);
    list
}

/// Wrap Lines is remembered between sessions (the Mac's "doc.text.wrap").
fn wrap_file() -> Option<PathBuf> {
    suite42_app::storage::local_data().map(|d| d.join("DOC42").join("text-wrap-lines"))
}
pub(crate) fn wrap_preference() -> bool {
    wrap_file().and_then(|p| std::fs::read_to_string(p).ok()).is_none_or(|v| v.trim() != "0")
}
fn save_wrap_preference(wrap: bool) {
    if let Some(path) = wrap_file() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, if wrap { "1" } else { "0" });
    }
}

/// A picture next to the file is referenced by its relative path; others by their file URL (as on the Mac).
pub(crate) fn picture_address(folder: Option<&Path>, picture: &Path) -> String {
    let normal = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let target = normal(picture);
    if let Some(base) = folder.map(normal) {
        let t: Vec<_> = target.components().collect();
        let f: Vec<_> = base.components().collect();
        let common = t.iter().zip(&f).take_while(|(a, b)| a == b).count();
        if common > 1 {
            let mut parts: Vec<String> = vec!["..".into(); f.len() - common];
            parts.extend(t[common..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
            return parts.join("/");
        }
    }
    let path = target.to_string_lossy().replace('\\', "/");
    let path = path.replace(' ', "%20");
    if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    }
}

impl Doc {
    pub(crate) fn markup(&self) -> Option<&MarkupDoc> {
        match &self.mode {
            Mode::Markup(m) => Some(m),
            _ => None,
        }
    }
    fn markup_mut(&mut self) -> Option<&mut MarkupDoc> {
        match &mut self.mode {
            Mode::Markup(m) => Some(m),
            _ => None,
        }
    }
    pub(crate) fn is_rich(&self) -> bool {
        matches!(self.mode, Mode::Rich)
    }
    /// The text editor is shown: a text file, or a Markdown/HTML file in the Markup view.
    pub(crate) fn editor_shown(&self) -> bool {
        match &self.mode {
            Mode::Rich => false,
            Mode::Markup(m) => m.markup_view,
            Mode::Text(_) => true,
        }
    }

    /// Open Markdown/HTML as a markup session and text files in the text editor; `false` leaves the file to the
    /// rich-document path.
    pub(crate) fn open_text_modes(&mut self, path: &Path, data: &[u8], ext: &str) -> bool {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let mode = if let Some(kind) = Kind::from_extension(ext) {
            Mode::Markup(Box::new(MarkupDoc::open(data, kind, path.parent().map(Path::to_path_buf), ext)))
        } else if is_text_file(name) {
            Mode::Text(Box::new(TextDoc::open(data, name)))
        } else {
            return false;
        };
        self.mode = mode;
        self.pages_view = false;
        *self.pages_cache.borrow_mut() = None;
        self.doc = RichDocument::new();
        self.selection = (0, 0);
        self.snapshots.clear();
        self.source_saves.clear();
        self.reload_editor = false;
        self.requested_selection = None;
        true
    }

    // ----- Views -----------------------------------------------------------------------------------------------

    pub(crate) fn mode_text(&self) -> Option<String> {
        match &self.mode {
            Mode::Rich => None,
            Mode::Markup(m) if m.markup_view => Some(m.editor_text()),
            Mode::Markup(m) => Some(m.rendered_text()),
            Mode::Text(t) => Some(t.editor().to_owned()),
        }
    }
    pub(crate) fn source_editor_view(&self) -> Option<SourceEditor> {
        let language = match &self.mode {
            Mode::Markup(m) if m.markup_view => m.language(),
            Mode::Text(t) => t.language,
            _ => return None,
        };
        Some(SourceEditor { language: language.id, wrap: self.wrap_lines })
    }
    fn editor_language(&self) -> Option<&'static source::Language> {
        match &self.mode {
            Mode::Markup(m) if m.markup_view => Some(m.language()),
            Mode::Text(t) => Some(t.language),
            _ => None,
        }
    }
    pub(crate) fn mode_tokens(&self, text: &str) -> Vec<suite42_app::SourceToken> {
        self.editor_language().map(|l| text_modes::tokens(l, text)).unwrap_or_default()
    }
    pub(crate) fn mode_rich_text(&self) -> Option<Vec<u8>> {
        match &self.mode {
            Mode::Rich => None,
            Mode::Markup(m) if m.markup_view => Some(text_modes::source_rtf(&m.editor_text(), m.language(), self.zoom_percent)),
            Mode::Markup(m) => Some(m.rtf(self.zoom_percent)),
            Mode::Text(t) => Some(text_modes::source_rtf(t.editor(), t.language, self.zoom_percent)),
        }
    }
    /// The Windows rich editor's text after an edit: one replacement of the formatted text (a markup command, mapped
    /// through the projection's table) or of the editor text.
    pub(crate) fn mode_edit_native(&mut self, native: &[u16], selection: (usize, usize)) -> Result<(), String> {
        let formatted = matches!(&self.mode, Mode::Markup(m) if !m.markup_view);
        let edit = if let Some(m) = self.markup().filter(|_| formatted) {
            m.projection().edit(native)
        } else {
            let text = self.mode_text().unwrap_or_default();
            let old: Vec<u16> = text.replace('\n', "\r").encode_utf16().collect();
            Ok(text_modes::diff_units(&old, native).map(|(from, to, units)| (from, to, text_modes::from_native(&units))))
        };
        // Reformat (or recolour) the editor in any case: a refused edit is taken back.
        self.reload_editor = true;
        let Some((from, to, inserted)) = edit? else {
            self.reload_editor = false;
            self.set_host_selection(selection);
            return Ok(());
        };
        let result = if formatted {
            self.mode_markup_replace(from, to, &inserted)
        } else {
            let text = self.mode_text().unwrap_or_default();
            let (a, b) = (text_modes::byte_at(&text, from), text_modes::byte_at(&text, to));
            let new = format!("{}{}{}", &text[..a], inserted, &text[b..]);
            self.mode_edit(&new, true)
        };
        if result.is_ok() {
            // The caret where the command put it (formatted view) or where the typing left it.
            let at = if formatted { self.markup().map_or(0, |m| m.selection.1) } else { selection.1 };
            self.set_mode_selection((at, at));
            self.set_mode_requested((at, at));
        }
        result
    }
    /// The Windows editor's text after the projection was loaded (see `MarkupDoc::native_loaded`).
    pub(crate) fn mode_native_loaded(&mut self, raw: &[u16]) {
        if let Some(m) = self.markup_mut().filter(|m| !m.markup_view) {
            if m.native_loaded(raw) {
                self.reload_editor = true;
            }
        }
    }
    pub(crate) fn mode_markup_replace(&mut self, from: usize, to: usize, text: &str) -> Result<(), String> {
        let m = self.markup_mut().ok_or("Formatted editing unavailable")?;
        if m.markup_view {
            return Err("Switch to the formatted view to edit it".into());
        }
        m.apply(&Command::Replace { from, to, text: text.to_owned() }, true).map(|_| ())
    }
    /// The formatted view's positions differ from the Windows editor's where tables are Rich Edit tables: the
    /// host-facing selection methods map them (the egui host and the tests use rendered positions).
    fn native_formatted(&self) -> Option<text_modes::Projection> {
        self.markup().filter(|m| self.native_selection && !m.markup_view).map(|m| m.projection())
    }
    pub(crate) fn set_host_selection(&mut self, selection: (usize, usize)) {
        let selection = match self.native_formatted() {
            Some(p) => (p.rendered_of(selection.0), p.rendered_of(selection.1)),
            None => selection,
        };
        self.set_mode_selection(selection);
    }
    pub(crate) fn host_selection(&self) -> Option<(usize, usize)> {
        let s = self.mode_selection()?;
        Some(match self.native_formatted() {
            Some(p) => (p.native_of(s.0), p.native_of(s.1)),
            None => s,
        })
    }
    pub(crate) fn take_host_requested(&mut self) -> Option<(usize, usize)> {
        let s = self.take_mode_requested()?;
        Some(match self.native_formatted() {
            Some(p) => (p.native_of(s.0), p.native_of(s.1)),
            None => s,
        })
    }
    pub(crate) fn set_mode_selection(&mut self, selection: (usize, usize)) {
        match &mut self.mode {
            Mode::Rich => {}
            // Typing runs coalesce only when contiguous (History::record), so a caret report between keystrokes
            // (the Windows editor reports the selection before the change) does not split them.
            Mode::Markup(m) => m.selection = selection,
            Mode::Text(t) => t.selection = selection,
        }
    }
    fn set_mode_requested(&mut self, selection: (usize, usize)) {
        match &mut self.mode {
            Mode::Rich => {}
            Mode::Markup(m) => m.requested = Some(selection),
            Mode::Text(t) => t.requested = Some(selection),
        }
    }
    pub(crate) fn mode_selection(&self) -> Option<(usize, usize)> {
        match &self.mode {
            Mode::Rich => None,
            Mode::Markup(m) => Some(m.selection),
            Mode::Text(t) => Some(t.selection),
        }
    }
    pub(crate) fn take_mode_requested(&mut self) -> Option<(usize, usize)> {
        match &mut self.mode {
            Mode::Rich => None,
            Mode::Markup(m) => m.requested.take(),
            Mode::Text(t) => t.requested.take(),
        }
    }

    /// An edit of the editor text: a text file, or the markup in the Markup view (formatted text cannot be
    /// replaced wholesale).
    pub(crate) fn mode_edit(&mut self, text: &str, typing: bool) -> Result<(), String> {
        match &mut self.mode {
            Mode::Rich => Err("Not a text file".into()),
            Mode::Markup(m) if m.markup_view => m.set_editor_text(text, typing),
            Mode::Markup(m) => {
                let old = m.rendered_text();
                match text_modes::diff(&old, text) {
                    Some((from, to, with)) => m.apply(&Command::Replace { from, to, text: with }, typing).map(|_| ()),
                    None => Ok(()),
                }
            }
            Mode::Text(t) => {
                t.set_text(text, typing);
                Ok(())
            }
        }
    }
    pub(crate) fn mode_source_key(&mut self, key: SourceKey, selection: (usize, usize)) -> Result<Option<(usize, usize)>, String> {
        let result = match &mut self.mode {
            Mode::Markup(m) if m.markup_view => m.source_key(key, selection)?,
            Mode::Text(t) => t.source_key(key, selection),
            _ => return Ok(None),
        };
        if let Some(s) = result {
            self.reload_editor = true;
            self.set_mode_requested(s);
        }
        Ok(result)
    }

    pub(crate) fn mode_status(&self) -> Option<String> {
        let t = suite42_app::localization::text;
        if self.pages_view {
            let pages = match self.mode_pages_result() {
                Some(Err(error)) => return Some(error),
                Some(Ok(p)) => p.len(),
                None => 0,
            };
            let language = match &self.mode {
                Mode::Markup(m) => m.language().name.to_owned(),
                Mode::Text(d) if d.language.id == "text" => t("Plain Text"),
                Mode::Text(d) => d.language.name.to_owned(),
                Mode::Rich => return None,
            };
            return Some(format!("{} · {language} · {}%", t("%d pages").replacen("%d", &pages.to_string(), 1), self.zoom_percent));
        }
        Some(match &self.mode {
            Mode::Rich => return None,
            Mode::Markup(m) if m.markup_view => {
                text_modes::editor_status(&m.editor_text(), m.session.source(), m.selection, m.language(), &m.meta)
            }
            Mode::Markup(m) => {
                let words = m.rendered_text().split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count();
                format!("{} {} · {} · {}%", words, t("words"), m.language().name, self.zoom_percent)
            }
            Mode::Text(d) => text_modes::editor_status(d.editor(), &d.text, d.selection, d.language, &d.meta),
        })
    }
    /// The views this file has, in button order: Pages and Continuous for documents, Continuous and Text for
    /// Markdown/HTML, only Text for text and source files.
    pub(crate) fn views(&self) -> &'static [u16] {
        match &self.mode {
            // EPUB is reflowable: it has no pages to show.
            Mode::Rich if self.rich_ext == "epub" => &[VIEW_CONTINUOUS],
            Mode::Rich => &[VIEW_PAGES, VIEW_CONTINUOUS],
            Mode::Markup(_) => &[VIEW_CONTINUOUS, VIEW_TEXT],
            Mode::Text(_) => &[VIEW_TEXT],
        }
    }
    /// The view shown; `None` while Print layout preview shows a text file's pages.
    pub(crate) fn current_view(&self) -> Option<u16> {
        match &self.mode {
            Mode::Rich if self.print_preview => None,
            Mode::Rich => Some(if self.continuous || self.rich_ext == "epub" { VIEW_CONTINUOUS } else { VIEW_PAGES }),
            _ if self.pages_view => None,
            Mode::Markup(m) => Some(if m.markup_view { VIEW_TEXT } else { VIEW_CONTINUOUS }),
            Mode::Text(_) => Some(VIEW_TEXT),
        }
    }
    /// The status-bar view buttons: only when the file has more than one view.
    pub(crate) fn mode_view_switch(&self) -> Option<(Vec<(u16, &'static str)>, usize)> {
        let views = self.views();
        if views.len() < 2 {
            return None;
        }
        let current = self.current_view();
        let buttons: Vec<(u16, &'static str)> = views.iter().map(|id| (*id, view_title(*id))).collect();
        let selected = buttons.iter().position(|(id, _)| Some(*id) == current).unwrap_or(buttons.len());
        Some((buttons, selected))
    }
    pub(crate) fn view_state(&self, id: u16) -> CommandState {
        CommandState { enabled: self.views().contains(&id), checked: self.current_view() == Some(id) }
    }
    /// Pages, Continuous or Text: never converts or rewrites the file.
    pub(crate) fn view_action(&mut self, id: u16) -> Result<(), String> {
        if !self.views().contains(&id) {
            return Err("Not available for this file".into());
        }
        match &mut self.mode {
            Mode::Rich => {
                self.continuous = id == VIEW_CONTINUOUS;
                save_view_preference("paged", if self.continuous { "continuous" } else { "pages" });
                Ok(())
            }
            Mode::Markup(_) => {
                let text = id == VIEW_TEXT;
                save_view_preference("markup", if text { "text" } else { "continuous" });
                self.mode_action(if text { MARKUP } else { FORMATTED }).unwrap_or(Ok(()))
            }
            Mode::Text(_) => {
                self.pages_view = false;
                self.reload_editor = true;
                Ok(())
            }
        }
    }
    /// Save As in `format` would drop formatting this file has (or, for PDF, write a copy).
    pub(crate) fn save_note(&self, format: &str, current: Option<&Path>) -> Option<String> {
        let source = match &self.mode {
            Mode::Rich => SourceKind::Document,
            Mode::Markup(m) if m.kind() == Kind::Html => SourceKind::Html,
            Mode::Markup(_) => SourceKind::Markdown,
            Mode::Text(_) => SourceKind::Plain,
        };
        // The file's own format keeps everything.
        if self.own_format(format) {
            return None;
        }
        if self.is_rich() && self.rich_ext == "doc" && format == "docx" {
            return Some(suite42_app::localization::text("Word 97 files are saved as .docx"));
        }
        loss_note(source, format, current)
    }

    // ----- Pages, printing and PDF -----------------------------------------------------------------------------

    /// The current text laid out as printed: text files in body type, source files monospaced, Markdown/HTML
    /// through the rich importer (pictures from the file's folder or file URLs).
    pub(crate) fn text_layout(&self) -> Result<crate::text_pages::Layout, String> {
        use crate::text_pages;
        match &self.mode {
            Mode::Rich => Err("Not a text file".into()),
            Mode::Text(t) => {
                let page = doc42_core::rich::PageSettings::default();
                Ok(text_pages::layout(&text_pages::text_pieces(t.editor(), t.language.is_code()), &page))
            }
            Mode::Markup(m) => {
                let folder = m.folder.clone();
                let resolve = |reference: &str| match text_modes::picture_path(folder.as_deref(), reference) {
                    Some(path) if reference.starts_with("file:") => {
                        let len = std::fs::metadata(&path).map_err(|e| doc42_core::rich::Error::Invalid(e.to_string()))?.len();
                        if len > 16 * 1024 * 1024 {
                            return Err(doc42_core::rich::Error::Invalid("Image exceeds size limit".into()));
                        }
                        std::fs::read(&path).map_err(|e| doc42_core::rich::Error::Invalid(e.to_string()))
                    }
                    _ => crate::resolve_local_image(folder.as_deref().unwrap_or(Path::new(".")), reference),
                };
                let format = if m.kind() == Kind::Html { Format::Html } else { Format::Markdown };
                let doc = RichDocument::decode_with_resources(m.session.source().as_bytes(), format, &resolve).map_err(|e| e.to_string())?;
                let state = doc.state();
                let page = state.sections.first().map(|s| s.page.clone()).unwrap_or_default();
                let width = f64::from(page.width_twips.saturating_sub(page.margin_left + page.margin_right)) / 20.0;
                Ok(text_pages::layout(&text_pages::state_pieces(state, width), &page))
            }
        }
    }
    fn text_revision(&self) -> Option<u64> {
        match &self.mode {
            Mode::Rich => None,
            Mode::Markup(m) => Some(m.history.revision * 2),
            Mode::Text(t) => Some(t.history.revision * 2 + 1),
        }
    }
    /// The laid-out pages, kept until the text changes.
    pub(crate) fn mode_pages(&self) -> Option<std::sync::Arc<Vec<suite42_app::PrintPage>>> {
        self.mode_pages_result()?.ok()
    }
    /// The laid-out pages or why the file could not be laid out; a failure is also kept until the text changes,
    /// so a file the converter rejects is not converted again on every frame.
    fn mode_pages_result(&self) -> Option<Result<std::sync::Arc<Vec<suite42_app::PrintPage>>, String>> {
        let revision = self.text_revision()?;
        if let Some((r, pages)) = self.pages_cache.borrow().as_ref() {
            if *r == revision {
                return Some(pages.clone());
            }
        }
        let pages = self.text_layout().map(|layout| std::sync::Arc::new(crate::text_pages::print_pages(&layout)));
        *self.pages_cache.borrow_mut() = Some((revision, pages.clone()));
        Some(pages)
    }
    pub(crate) fn mode_page_view(&self) -> Option<suite42_app::PageView> {
        if !self.pages_view || self.is_rich() {
            return None;
        }
        Some(suite42_app::PageView { pages: self.mode_pages()?, zoom_percent: self.zoom_percent })
    }
    pub(crate) fn mode_print_job(&self, id: u16) -> Option<suite42_app::PrintJob> {
        if id != PRINT || self.is_rich() {
            return None;
        }
        self.mode_pages().map(|p| suite42_app::PrintJob::Scenes((*p).clone()))
    }
    pub(crate) fn mode_pdf(&self) -> Result<Vec<u8>, String> {
        crate::text_pages::pdf(&self.text_layout()?, "DOC42")
    }
    /// Ctrl+L is Go to Line while the text editor has the focus (Align Left does not apply there).
    pub(crate) fn mode_source_shortcut(&self, key: char) -> Option<u16> {
        (key == 'L' && self.editor_shown() && !self.pages_view).then_some(GO_TO_LINE)
    }

    // ----- History ---------------------------------------------------------------------------------------------

    pub(crate) fn mode_dirty(&self) -> Option<bool> {
        match &self.mode {
            Mode::Rich => None,
            Mode::Markup(m) => Some(m.dirty()),
            Mode::Text(t) => Some(t.dirty()),
        }
    }
    pub(crate) fn mode_can_undo(&self) -> Option<bool> {
        match &self.mode {
            Mode::Rich => None,
            Mode::Markup(m) => Some(m.history.can_undo()),
            Mode::Text(t) => Some(t.history.can_undo()),
        }
    }
    pub(crate) fn mode_can_redo(&self) -> Option<bool> {
        match &self.mode {
            Mode::Rich => None,
            Mode::Markup(m) => Some(m.history.can_redo()),
            Mode::Text(t) => Some(t.history.can_redo()),
        }
    }

    // ----- Commands --------------------------------------------------------------------------------------------

    pub(crate) fn mode_command_state(&self, id: u16) -> Option<CommandState> {
        if matches!(id, VIEW_PAGES..=VIEW_TEXT) {
            return Some(self.view_state(id));
        }
        let state = |enabled: bool, checked: bool| Some(CommandState { enabled, checked });
        let pages = self.pages_view;
        match &self.mode {
            Mode::Rich => match id {
                STRIKE..=BODY | MARKUP_VIEW..=SOURCE_VIEW => state(false, false),
                _ => None,
            },
            Mode::Text(t) => match id {
                4 => state(t.history.can_undo(), false),
                5 => state(t.history.can_redo(), false),
                PAGES => state(true, pages),
                SOURCE_VIEW => state(true, !pages),
                PRINT | PRINT_PREVIEW => state(true, false),
                WRAP_LINES => state(true, self.wrap_lines),
                GO_TO_LINE | SHIFT_RIGHT | SHIFT_LEFT => state(!pages, false),
                TOGGLE_COMMENT => state(!pages && t.language.is_code(), false),
                317 => state(self.zoom_percent < 200, false),
                318 => state(self.zoom_percent > 25, false),
                _ => state(false, false),
            },
            Mode::Markup(m) => {
                let at = m.selection.0.min(m.selection.1);
                match id {
                    4 => state(m.history.can_undo(), false),
                    5 => state(m.history.can_redo(), false),
                    PAGES => state(true, pages),
                    MARKUP_VIEW => state(true, m.markup_view && !pages),
                    FORMATTED => state(true, !m.markup_view && !pages),
                    MARKUP => state(true, m.markup_view && !pages),
                    PRINT | PRINT_PREVIEW => state(true, false),
                    WRAP_LINES => state(true, self.wrap_lines),
                    GO_TO_LINE | SHIFT_RIGHT | SHIFT_LEFT | TOGGLE_COMMENT => state(m.markup_view && !pages, false),
                    317 => state(self.zoom_percent < 200, false),
                    318 => state(self.zoom_percent > 25, false),
                    _ if m.markup_view || pages => state(false, false),
                    300 => state(true, m.span_at(at, SpanKind::Strong).is_some()),
                    301 => state(true, m.span_at(at, SpanKind::Emphasis).is_some()),
                    302 => state(m.kind() == Kind::Html, m.span_at(at, SpanKind::Underline).is_some()),
                    STRIKE => state(true, m.span_at(at, SpanKind::Strike).is_some()),
                    CODE => state(true, m.span_at(at, SpanKind::Code).is_some()),
                    HEADING_1..=HEADING_3 => {
                        let level = (id - HEADING_1 + 1) as u8;
                        state(true, m.block_at(at).is_some_and(|b| b.style == doc42_core::markup::Style::Heading && b.level == level))
                    }
                    QUOTE => state(true, m.block_at(at).is_some_and(|b| b.quote > 0)),
                    BODY => state(true, m.block_at(at).is_some_and(|b| b.style == doc42_core::markup::Style::Paragraph && b.quote == 0)),
                    311 | 312 => state(true, m.block_at(at).and_then(|b| b.lists.last()).is_some_and(|l| l.ordered == (id == 312))),
                    LINK | INSERT_TABLE | INSERT_IMAGE => state(true, false),
                    REMOVE_LINK => state(m.span_at(at, SpanKind::Link).is_some(), false),
                    _ => state(false, false),
                }
            }
        }
    }

    pub(crate) fn mode_input_request(&self, id: u16) -> Option<Option<InputRequest>> {
        if self.is_rich() {
            return None;
        }
        Some(match id {
            GO_TO_LINE if self.editor_shown() => {
                let text = self.mode_text().unwrap_or_default();
                let lines = text.matches('\n').count() + 1;
                let (line, _) = text_modes::line_column(&text, self.mode_selection().map_or(0, |s| s.1));
                let label = suite42_app::localization::text("Line number (1–%d):").replacen("%d", &lines.to_string(), 1);
                Some(InputRequest { title: "Go to Line", fields: vec![(intern(&label), line.to_string())] })
            }
            LINK => {
                let m = self.markup()?;
                let at = m.selection.0.min(m.selection.1);
                let existing = m.span_at(at, SpanKind::Link).and_then(|(s, _)| s.href.clone());
                let mut fields = Vec::new();
                if existing.is_none() && m.selection.0 == m.selection.1 {
                    fields.push(("Text:", String::new()));
                }
                fields.push(("Address:", existing.clone().unwrap_or_default()));
                Some(InputRequest { title: if existing.is_some() { "Edit Link" } else { "Insert Link" }, fields })
            }
            INSERT_TABLE if self.markup().is_some() => {
                Some(InputRequest { title: "Insert Table", fields: vec![("Rows:", "3".into()), ("Columns:", "3".into())] })
            }
            _ => None,
        })
    }

    pub(crate) fn mode_input_action(&mut self, id: u16, values: &[String]) -> Option<Result<(), String>> {
        if self.is_rich() {
            return None;
        }
        Some((|| match id {
            GO_TO_LINE => {
                let text = self.mode_text().unwrap_or_default();
                let lines = text.matches('\n').count() + 1;
                let line: usize = values.first().and_then(|v| v.trim().parse().ok()).filter(|n| (1..=lines).contains(n)).ok_or_else(|| {
                    suite42_app::localization::text("Line number (1–%d):").replacen("%d", &lines.to_string(), 1)
                })?;
                let at = text_modes::line_start(&text, line);
                self.set_mode_selection((at, at));
                self.set_mode_requested((at, at));
                Ok(())
            }
            LINK => {
                let m = self.markup_mut().ok_or("Links need a Markdown or HTML file")?;
                let mut address = values.last().map(|v| v.trim().to_owned()).unwrap_or_default();
                if address.is_empty() {
                    return Ok(());
                }
                if !address.starts_with('#') && !address.contains(':') && !address.contains('/') && !address.contains('.') && address.contains('@') {
                    address = format!("mailto:{address}");
                } else if !address.starts_with('#') && !address.contains(':') && address.starts_with("www.") {
                    address = format!("https://{address}");
                }
                let (mut from, mut to) = (m.selection.0.min(m.selection.1), m.selection.0.max(m.selection.1));
                if let Some((span, start)) = m.span_at(from, SpanKind::Link) {
                    (from, to) = (start + span.content[0], start + span.content[1]);
                }
                let text = (values.len() > 1).then(|| values[0].clone()).filter(|t| !t.is_empty());
                m.apply(&Command::Link { from, to, href: address, text }, false).map(|_| ())
            }
            REMOVE_LINK => self.mode_action(REMOVE_LINK).unwrap_or(Ok(())),
            INSERT_TABLE => {
                let m = self.markup_mut().ok_or("Tables need a Markdown or HTML file")?;
                let number = |i: usize| -> Result<usize, String> {
                    values.get(i).and_then(|v| v.trim().parse().ok()).filter(|n| (1..=100).contains(n)).ok_or_else(|| "Enter 1 to 100 rows and columns".into())
                };
                let (rows, columns) = (number(0)?, number(1)?);
                let at = m.selection.1;
                m.apply(&Command::Table { at, rows, columns, header: Vec::new() }, false).map(|_| ())
            }
            _ => Err("Not available for this file".into()),
        })())
    }

    /// Commands in the Markdown/HTML and text modes; `None` for a rich document.
    pub(crate) fn mode_action(&mut self, id: u16) -> Option<Result<(), String>> {
        if matches!(id, VIEW_PAGES..=VIEW_TEXT) {
            return Some(self.view_action(id));
        }
        if self.is_rich() {
            return match id {
                STRIKE..=BODY | MARKUP_VIEW..=SOURCE_VIEW => Some(Err("Not available for this document".into())),
                _ => None,
            };
        }
        if !self.mode_command_state(id).is_some_and(|s| s.enabled) && !matches!(id, 4 | 5) {
            return Some(Err("Not available for this file".into()));
        }
        let zoom = self.zoom_percent;
        let result = (|| -> Result<(), String> {
            match id {
                317 | 318 => {
                    self.zoom_percent = if id == 317 { (zoom + 10).min(200) } else { zoom.saturating_sub(10).max(25) };
                    Ok(())
                }
                WRAP_LINES => {
                    self.wrap_lines = !self.wrap_lines;
                    save_wrap_preference(self.wrap_lines);
                    Ok(())
                }
                GO_TO_LINE => Err("Go to Line needs a line number".into()),
                PAGES | PRINT_PREVIEW => {
                    let show = id == PRINT_PREVIEW || !self.pages_view;
                    if show {
                        // Leaving the editor folds Markup view edits as switching back does.
                        if let Mode::Markup(m) = &mut self.mode {
                            m.fold_view_edits();
                        }
                    }
                    self.pages_view = show;
                    Ok(())
                }
                SOURCE_VIEW => {
                    self.pages_view = false;
                    Ok(())
                }
                TOGGLE_COMMENT | SHIFT_RIGHT | SHIFT_LEFT => {
                    let key = match id {
                        TOGGLE_COMMENT => SourceKey::ToggleComment,
                        SHIFT_RIGHT => SourceKey::ShiftRight,
                        _ => SourceKey::ShiftLeft,
                    };
                    let selection = self.mode_selection().unwrap_or_default();
                    self.mode_source_key(key, selection).map(|_| ())
                }
                _ => match &mut self.mode {
                    Mode::Rich => unreachable!(),
                    Mode::Text(t) => {
                        match id {
                            4 => t.undo(),
                            5 => t.redo(),
                            _ => return Err("Not available for this file".into()),
                        }
                        Ok(())
                    }
                    Mode::Markup(m) => {
                        if matches!(id, MARKUP_VIEW | FORMATTED | MARKUP) {
                            self.pages_view = false;
                        }
                        markup_action(m, id)
                    }
                },
            }
        })();
        self.reload_editor = true;
        Some(result)
    }

    /// A picture chosen for Insert Image: referenced from the markup, relative to the file when it can be.
    pub(crate) fn mode_file_action(&mut self, id: u16, path: &Path) -> Option<Result<(), String>> {
        if self.is_rich() {
            return None;
        }
        Some((|| {
            let m = self.markup_mut().filter(|m| !m.markup_view && id == INSERT_IMAGE).ok_or("Not available for this file")?;
            let src = picture_address(m.folder.as_deref(), path);
            let alt = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_owned();
            let at = m.selection.1;
            m.apply(&Command::Image { at, src, alt }, false).map(|_| ())
        })())
    }

    pub(crate) fn mode_replace_all(&mut self, search: &suite42_core::text_search::Search, with: &str) -> Option<Result<usize, String>> {
        let result = match &mut self.mode {
            Mode::Rich => return None,
            Mode::Markup(m) => m.replace_all(search, with),
            Mode::Text(t) => t.replace_all(search, with),
        };
        self.reload_editor = true;
        Some(result)
    }

    // ----- Files -----------------------------------------------------------------------------------------------

    /// The file's own save format: its Markdown/HTML or text written back as it came.
    fn own_format(&self, format: &str) -> bool {
        match &self.mode {
            Mode::Rich => !self.rich_ext.is_empty() && format == self.rich_ext,
            Mode::Markup(m) => format == "source" || format == m.extension(),
            Mode::Text(_) => format == "source" || format == "txt",
        }
    }
    /// The file's own format, after the rich formats (whose menu positions stay as they are).
    /// Then PDF: the pages as printed, written as a copy (the window stays on its file).
    pub(crate) fn mode_save_formats(&self) -> Vec<FileFormat> {
        let (title, ext) = match &self.mode {
            // Documents: PDF of the printed pages (doc42-core rich::pdf), after the editable formats.
            Mode::Rich => return vec![FileFormat { id: "pdf", title: "PDF", extensions: &["pdf"] }],
            Mode::Markup(m) => (if m.kind() == Kind::Html { "HTML" } else { "Markdown" }, m.file_extension),
            Mode::Text(t) => ("Text", t.extension),
        };
        vec![FileFormat { id: "source", title, extensions: extension_list(ext) }, FileFormat { id: "pdf", title: "PDF", extensions: &["pdf"] }]
    }
    pub(crate) fn mode_open_format() -> FileFormat {
        FileFormat { id: "text", title: "Text", extensions: TEXT_EXTENSIONS }
    }
    fn source_text(&self) -> String {
        match &self.mode {
            Mode::Rich => String::new(),
            Mode::Markup(m) => m.session.source().to_owned(),
            Mode::Text(t) => t.text.clone(),
        }
    }
    fn own_bytes(&self) -> Vec<u8> {
        match &self.mode {
            Mode::Rich => Vec::new(),
            Mode::Markup(m) => m.bytes(),
            Mode::Text(t) => t.bytes(),
        }
    }
    /// The text converted through the rich-document path (Save As another format).
    fn converted(&self) -> Result<RichDocument, String> {
        let text = self.source_text();
        match &self.mode {
            Mode::Markup(m) => {
                let folder = m.folder.clone().unwrap_or_else(|| PathBuf::from("."));
                let resolve = |reference: &str| crate::resolve_local_image(&folder, reference);
                let format = if m.kind() == Kind::Html { Format::Html } else { Format::Markdown };
                RichDocument::decode_with_resources(text.as_bytes(), format, &resolve).map_err(|e| e.to_string())
            }
            _ => RichDocument::decode(text.as_bytes(), Format::Text).map_err(|e| e.to_string()),
        }
    }
    fn next_revision(&mut self) -> Result<u64, String> {
        let revision = self.next_revision;
        self.next_revision = self.next_revision.checked_add(1).ok_or("Revision overflow")?;
        Ok(revision)
    }
    /// Bytes for a save in `format` to `path`: the file's own bytes, or a conversion that becomes the document once
    /// it is published.
    pub(crate) fn mode_save_bundle(&mut self, format: &str, path: Option<&Path>) -> Option<Result<(u64, suite42_core::session::SaveBundle), String>> {
        if self.is_rich() {
            return None;
        }
        if let Mode::Markup(m) = &mut self.mode {
            m.fold_view_edits();
        }
        Some((|| {
            self.source_saves.clear();
            let revision = self.next_revision()?;
            if self.own_format(format) {
                let bytes = self.own_bytes();
                self.source_saves.insert(revision, SavedSource::Own(self.source_text()));
                return Ok((revision, suite42_core::session::SaveBundle { main: bytes, sidecars: Vec::new() }));
            }
            if format == "pdf" {
                // A copy: nothing is recorded, the host does not mark this revision saved.
                return Ok((revision, suite42_core::session::SaveBundle { main: self.mode_pdf()?, sidecars: Vec::new() }));
            }
            let target = suite42_app::office::document_format(format)?;
            let doc = self.converted()?;
            // HTML, Markdown and text are written from any converted file, dropping what they cannot hold (the Save As
            // loss line says what; doc42-core `rich::convert`).
            let bundle = match (target, path) {
                (Format::Markdown, Some(path)) => RichDocument::markdown_bundle_snapshot(doc.snapshot(), path).map_err(|e| e.to_string())?,
                _ if text_target(format) => suite42_core::session::SaveBundle {
                    main: RichDocument::export_snapshot(doc.snapshot(), target).map_err(|e| e.to_string())?,
                    sidecars: Vec::new(),
                },
                _ => suite42_core::session::SaveBundle { main: doc.encode(target).map_err(|e| e.to_string())?, sidecars: Vec::new() },
            };
            let saved = match path.filter(|_| text_target(format)) {
                Some(path) => SavedSource::Text(path.to_path_buf(), bundle.main.clone()),
                None => SavedSource::Converted(Box::new(doc)),
            };
            self.source_saves.insert(revision, saved);
            Ok((revision, bundle))
        })())
    }
    /// Mark a published revision saved; a conversion turns the window into an ordinary document.
    pub(crate) fn mode_saved(&mut self, revision: u64) -> bool {
        if let Some(SavedSource::Text(..)) = self.source_saves.get(&revision) {
            if let Some(SavedSource::Text(path, bytes)) = self.source_saves.remove(&revision) {
                self.reopen_as_text(&path, &bytes);
            }
            self.source_saves.retain(|id, _| *id > revision);
            return true;
        }
        if self.is_rich() {
            return false;
        }
        match self.source_saves.remove(&revision) {
            Some(SavedSource::Own(text)) => match &mut self.mode {
                Mode::Markup(m) => m.mark_saved(text),
                Mode::Text(t) => t.mark_saved(text),
                Mode::Rich => {}
            },
            Some(SavedSource::Converted(doc)) => {
                let mut doc = *doc;
                doc.mark_saved();
                self.doc = doc;
                self.mode = Mode::Rich;
                self.selection = (0, 0);
                self.reload_editor = true;
            }
            Some(SavedSource::Text(..)) | None => {}
        }
        self.source_saves.retain(|id, _| *id > revision);
        true
    }
    /// After Save As Markdown, HTML or text: the window edits the written file as its own text, like opening it.
    fn reopen_as_text(&mut self, path: &Path, bytes: &[u8]) {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let zoom = self.zoom_percent;
        if self.open_text_modes(path, bytes, &ext) {
            self.apply_markup_view_preference();
            self.zoom_percent = zoom;
            self.reload_editor = true;
        }
    }
    /// Markdown/HTML open in the view last chosen for them (Continuous by default).
    pub(crate) fn apply_markup_view_preference(&mut self) {
        if view_preference("markup").as_deref() == Some("text") {
            if let Mode::Markup(m) = &mut self.mode {
                m.show_markup(true);
            }
        }
    }
    pub(crate) fn mode_recovery(&self) -> Option<suite42_app::recovery::Snapshot> {
        let ext = match &self.mode {
            Mode::Rich => return None,
            Mode::Markup(m) => m.extension(),
            Mode::Text(t) if t.extension.is_empty() => "txt",
            Mode::Text(t) => t.extension,
        };
        Some(suite42_app::recovery::Snapshot::new(ext, self.own_bytes()))
    }
}

fn markup_action(m: &mut MarkupDoc, id: u16) -> Result<(), String> {
    let (from, to) = (m.selection.0.min(m.selection.1), m.selection.0.max(m.selection.1));
    let style = |style: &str, level: u8| -> Result<Command, String> {
        serde_json::from_value(serde_json::json!({"op": "style", "style": style, "level": level, "from": from, "to": to}))
            .map_err(|e| e.to_string())
    };
    let command = match id {
        4 => return m.undo(),
        5 => return m.redo(),
        MARKUP_VIEW | FORMATTED | MARKUP => {
            let show = match id {
                FORMATTED => false,
                MARKUP => true,
                _ => !m.markup_view,
            };
            m.show_markup(show);
            return Ok(());
        }
        300 => Command::Toggle { span: SpanKind::Strong, from, to },
        301 => Command::Toggle { span: SpanKind::Emphasis, from, to },
        302 => Command::Toggle { span: SpanKind::Underline, from, to },
        STRIKE => Command::Toggle { span: SpanKind::Strike, from, to },
        CODE => Command::Toggle { span: SpanKind::Code, from, to },
        HEADING_1..=HEADING_3 => style("heading", (id - HEADING_1 + 1) as u8)?,
        QUOTE => style("quote", 0)?,
        BODY => style("paragraph", 0)?,
        311 | 312 => Command::List { ordered: id == 312, from, to },
        REMOVE_LINK => {
            let (span, start) = m.span_at(from, SpanKind::Link).ok_or("No link here")?;
            Command::Link { from: start + span.content[0], to: start + span.content[1], href: String::new(), text: None }
        }
        _ => return Err("Not available for this file".into()),
    };
    let keep = m.selection;
    let change = m.apply(&command, false)?;
    // Formatting keeps the selection; the caret goes where the command put it when nothing was selected.
    if keep.0 != keep.1 && matches!(id, 300..=302 | STRIKE | CODE | HEADING_1..=BODY | 311 | 312) {
        m.selection = keep;
        m.requested = Some(keep);
    } else {
        m.requested = Some((change.caret, change.caret));
    }
    Ok(())
}
