//! The Linux/macOS document window: home screen, title row with menu bar, one toolbar strip,
//! paper canvas, side strips, sheet tabs and a single snackbar. The layout and colours follow
//! the suite's web design so the web, Windows and Linux apps look alike.
use crate::files::{FileDialog, Outcome, Purpose};
use crate::icons::{self, Icon, Icons};
use crate::scene::{self, SceneTextures};
use crate::theme::{self, AppInfo, Palette};
use crate::{existing_identity, open_document, run_file_action, save_to_version, table_rows, REDO, UNDO};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Key, Layout, Margin, Modifiers,
    Pos2, Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use suite42_app::start::{self, StartLayout, StartTab};
use suite42_app::{localization, recents, App, DialogRequest, DialogResult};
use suite42_core::session::FileIdentity;

#[cfg(all(test, feature = "kittest"))]
#[path = "rejected_edit_tests.rs"]
mod rejected_edit_tests;
#[cfg(test)]
#[path = "print_tests.rs"]
mod print_tests;

fn tr(source: &str) -> String {
    localization::text(source)
}

#[cfg(any(test, feature = "kittest"))]
pub(crate) fn tr_pub(source: &str) -> String {
    tr(source)
}

/// Menu and command titles without Windows mnemonics.
fn clean(title: &str) -> String {
    let t = title.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&");
    tr(&t)
}

/// Height of the spreadsheet's sheet-tab bar at the bottom of the window.
const SHEET_TABS_HEIGHT: f32 = 40.0;
/// Height of the editor frame's status bar at the bottom of the window.
const STATUS_BAR_HEIGHT: f32 = 30.0;

struct Snack {
    pub(crate) text: String,
    error: bool,
    first_frame_time: Option<f64>,
}

struct InputForm {
    id: u16,
    title: String,
    fields: Vec<(String, String)>,
    choices: Vec<(usize, Vec<String>)>,
    multiline: Vec<usize>,
    password: bool,
    /// Settings collected for a file action; the file chooser follows.
    file_action: bool,
}

enum Dialog {
    Confirm { id: u16, title: String, text: String },
    Info { title: String, text: String },
    Choices { id: u16, values: Vec<String>, checked: Option<usize> },
    Color { id: u16, color: [u8; 3] },
    /// Family, size and style of the selection; the families offered are the installed font pack's and the
    /// selection's own.
    Font { id: u16, choice: suite42_app::FontChoice },
    /// Status of the optional font pack, with Download and Remove.
    FontPack { status: String },
}

enum DocumentAction {
    New,
    Open(PathBuf),
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Table,
    Image,
    Slides,
    /// The whole working surface is the app's canvas scene and takes pointer and key events (LBL42).
    Canvas,
}

/// Host command ID of Open, which an app may request through `take_pending_command`.
pub(crate) const OPEN: u16 = 1;

/// Apps whose window is one interactive canvas scene (LBL42's label editor).
fn interactive_canvas(app: &dyn App) -> bool {
    app.name() == "LBL42"
}

pub struct Host {
    pub(crate) app: Box<dyn App>,
    pub(crate) info: AppInfo,
    pub(crate) path: Option<PathBuf>,
    opened_version: Option<FileIdentity>,
    save_conflict: bool,
    pub(crate) home: bool,
    pub(crate) text: String,
    pub(crate) text_edited: bool,
    edited_at: Option<Instant>,
    snack: Option<Snack>,
    texture: Option<egui::TextureHandle>,
    image_stamp: u64,
    document_body: crate::document_body::Body,
    /// DOC42's text editor (Markup view, text and source files) and formatted Markdown/HTML view.
    code_editor: crate::text_views::CodeEditor,
    pub(crate) markup_body: crate::text_views::MarkupBody,
    pub(crate) pdf_thumbnails: std::collections::BTreeMap<usize, crate::pdf_page::Preview>,
    pub(crate) pdf_page: Option<crate::pdf_page::Preview>,
    icons: Icons,
    scenes: SceneTextures,
    input: Option<InputForm>,
    dialog: Option<Dialog>,
    files: Option<FileDialog>,
    pending_document: Option<DocumentAction>,
    close_approved: bool,
    /// Page/grid/image magnification; `None` fits images and slides to the window.
    zoom: Option<f32>,
    drawer: bool,
    language: bool,
    about: bool,
    search: String,
    pub(crate) recent: Vec<PathBuf>,
    /// Tab shown on the start window.
    pub(crate) start_tab: StartTab,
    /// The app's templates for the "New" tab, read once.
    templates: Option<Vec<start::TemplateCard>>,
    /// Template card pictures by template id (`None`: the app has no picture for it).
    previews: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    styled: bool,
    /// Whether the recent-documents list is read from and written to the user's data folder.
    persist: bool,
    /// The primary button went down on the interactive canvas and has not been released yet.
    canvas_pressed: bool,
    /// The print dialog of a PDF print job (CUPS).
    print: Option<crate::print::PdfPrint>,
    /// How printers are listed and jobs submitted (`lp`/`lpstat`; replaced in tests).
    pub(crate) spooler: crate::print::Spooler,
}

#[cfg(any(test, feature = "kittest"))]
impl Host {
    /// Whether the host home screen is shown (tests of apps outside this crate).
    pub fn is_home(&self) -> bool {
        self.home
    }
    pub fn app(&self) -> &dyn App {
        self.app.as_ref()
    }
    /// Run an app command as a menu item would (tests of apps outside this crate).
    pub fn run_command(&mut self, ctx: &egui::Context, id: u16) {
        self.command(ctx, id);
    }
    /// Hand the editor's draft to the model, as a command or save would (tests of apps outside this crate).
    pub fn commit_edits(&mut self) -> bool {
        self.commit_text()
    }
    /// Replace the CUPS commands so a test never reaches a real printer.
    pub fn set_spooler(&mut self, spooler: crate::print::Spooler) {
        self.spooler = spooler;
    }
    /// Pages of the open print dialog's PDF, if the dialog is shown.
    pub fn print_dialog_pages(&self) -> Option<usize> {
        self.print.as_ref().map(|p| p.pages)
    }
}

impl Host {
    pub fn new(app: Box<dyn App>, file: Option<PathBuf>) -> Self {
        Self::with_storage(app, file, true)
    }

    /// `persist: false` keeps the recent list in memory only (headless tests).
    pub fn with_storage(app: Box<dyn App>, file: Option<PathBuf>, persist: bool) -> Self {
        let recent = if persist { recents::load(app.name()) } else { Vec::new() };
        Self::with_recent(app, file, persist, recent)
    }

    /// A window whose recent list starts as `recent` (the start window opens on "Recent" when it has files).
    pub fn with_recent(app: Box<dyn App>, file: Option<PathBuf>, persist: bool, recent: Vec<PathBuf>) -> Self {
        let info = theme::app_info(app.name());
        let layout = app.start_layout();
        let start_tab = start::default_tab(layout, !recent.is_empty());
        let mut host = Host {
            app,
            info,
            path: None,
            opened_version: None,
            save_conflict: false,
            home: file.is_none() && layout != StartLayout::Hidden,
            text: String::new(),
            text_edited: false,
            edited_at: None,
            snack: None,
            texture: None,
            image_stamp: 0,
            document_body: Default::default(),
            code_editor: Default::default(),
            markup_body: Default::default(),
            pdf_page: None,
            pdf_thumbnails: Default::default(),
            icons: Icons::default(),
            scenes: SceneTextures::default(),
            input: None,
            dialog: None,
            files: None,
            pending_document: None,
            close_approved: false,
            zoom: None,
            drawer: false,
            language: false,
            about: false,
            search: String::new(),
            recent,
            start_tab,
            templates: None,
            previews: Default::default(),
            styled: false,
            persist,
            canvas_pressed: false,
            print: None,
            spooler: Default::default(),
        };
        host.zoom = host.default_zoom();
        if let Some(file) = file {
            host.open_path(&file);
        } else if host.app.supports_new() {
            let _ = host.app.new_document();
        }
        host.reload();
        host
    }

    fn default_zoom(&self) -> Option<f32> {
        if self.app.has_image() || self.app.canvas_scene().is_some() {
            None
        } else {
            Some(1.0)
        }
    }

    // ----- document state -------------------------------------------------------------

    fn notify(&mut self, text: impl Into<String>) {
        self.snack = Some(Snack { text: text.into(), error: false, first_frame_time: None });
    }

    fn report(&mut self, result: Result<(), String>, done: impl Into<String>) {
        match result {
            Ok(()) => {
                self.notify(done);
                self.reload();
            }
            Err(e) => {
                self.snack = Some(Snack { text: e, error: true, first_frame_time: None });
                self.refresh();
            }
        }
    }

    fn reload(&mut self) {
        self.text_edited = false;
        self.edited_at = None;
        self.document_body.take_edit();
        self.markup_body.clear();
        self.refresh();
    }

    fn refresh(&mut self) {
        if !self.text_edited {
            // The text editor keeps the file's own line breaks.
            self.text = if self.app.source_editor().is_some() { self.app.text() } else { suite42_app::from_native_text(&self.app.text()) };
        }
        self.document_body.invalidate_pictures();
        self.markup_body.invalidate_pictures();
        self.image_stamp += 1;
        self.texture = None;
        self.pdf_page = None;
        self.pdf_thumbnails.clear();
    }

    #[cfg_attr(not(any(test, feature = "kittest")), allow(dead_code))]
    pub(crate) fn snack_text(&self) -> Option<String> {
        self.snack.as_ref().map(|s| s.text.clone())
    }

    /// Hand typed text to the model before any command, save or selection change. A model
    /// that refuses the edit leaves the draft available for correction in the editor.
    #[must_use = "a rejected draft must stay in the current editor"]
    pub(crate) fn commit_text(&mut self) -> bool {
        if let Some((id, text)) = self.document_body.take_edit() {
            if let Err(error) = self.app.edit_paragraph(id, &text) {
                self.snack = Some(Snack { text: error, error: true, first_frame_time: None });
                self.document_body.restore_edit(id, text);
                return false;
            }
        }
        if let Some((from, to, text)) = self.markup_body.pending_edit() {
            if let Err(error) = self.app.markup_replace(from, to, &text) {
                self.snack = Some(Snack { text: error, error: true, first_frame_time: None });
                return false;
            }
            self.markup_body.clear();
            self.markup_body.invalidate_pictures();
        } else if self.markup_body.commit_requested() {
            self.markup_body.clear();
        }
        if !self.text_edited {
            return true;
        }
        self.text_edited = false;
        self.edited_at = None;
        let text = if self.app.source_editor().is_some() { self.text.clone() } else { suite42_app::to_native_text(&self.text) };
        if let Err(e) = self.app.edit(text) {
            self.snack = Some(Snack { text: e, error: true, first_frame_time: None });
            self.text_edited = true;
            return false;
        }
        true
    }

    fn kind(&self) -> Kind {
        if interactive_canvas(self.app.as_ref()) {
            Kind::Canvas
        } else if self.app.table().is_some() || self.app.sparse_table().is_some() {
            Kind::Table
        } else if self.app.has_image() {
            Kind::Image
        } else if self.app.canvas_scene().is_some() {
            Kind::Slides
        } else {
            Kind::Text
        }
    }

    fn open_path(&mut self, path: &Path) {
        self.request_document_action(DocumentAction::Open(path.to_owned()));
    }

    fn request_document_action(&mut self, action: DocumentAction) {
        if self.pending_document.is_some() {
            return;
        }
        let adds_pages = matches!(&action, DocumentAction::Open(path) if self.app.opens_as_import(path));
        let accepted = self.commit_text();
        if !adds_pages && (!accepted || self.app.dirty()) {
            self.pending_document = Some(action);
        } else if accepted {
            self.perform_document_action(action);
        }
    }

    fn perform_document_action(&mut self, action: DocumentAction) {
        match action {
            DocumentAction::New => self.create_blank(),
            DocumentAction::Open(path) => self.open_document(&path),
            DocumentAction::Close => self.close_approved = true,
        }
    }

    fn open_document(&mut self, path: &Path) {
        let import = self.app.opens_as_import(path);
        let result = open_document(self.app.as_mut(), path, true);
        if let Ok(Some(identity)) = &result {
            self.opened_version = Some(identity.clone());
        }
        let ok = result.is_ok();
        let name = display_name(path);
        self.report(result.map(|_| ()), format!("{} {name}", tr("Opened")));
        if ok {
            self.home = false;
            if !import {
                self.path = Some(path.to_path_buf());
            }
            self.zoom = self.default_zoom();
            self.remember(path);
        }
    }

    fn remember(&mut self, path: &Path) {
        if !self.persist {
            if !self.recent.iter().any(|p| p == path) {
                self.recent.insert(0, path.to_path_buf());
            }
            return;
        }
        if let Ok(absolute) = std::path::absolute(path) {
            let _ = recents::remember(self.app.name(), &absolute);
        }
        self.recent = recents::load(self.app.name());
    }

    fn save_to(&mut self, path: &Path, expected: Option<&FileIdentity>) {
        let next = self.pending_document.take();
        if !self.commit_text() {
            return;
        }
        let current = self.path.as_deref().is_some_and(|source| source == path ||
            source.canonicalize().ok().zip(path.canonicalize().ok()).is_some_and(|(a, b)| a == b));
        let identity = match save_to_version(self.app.as_mut(), path, expected, current) {
            Ok(identity) => identity,
            Err(error) => {
                self.report(Err(error), String::new());
                return;
            }
        };
        let native = identity.is_some();
        if native {
            self.path = Some(path.to_path_buf());
            self.opened_version = identity;
        }
        self.report(Ok(()), format!("{} {}", tr("Saved"), display_name(path)));
        self.remember(path);
        if let Some(action) = next.filter(|_| native && !self.app.dirty()) {
            self.perform_document_action(action);
        }
    }

    /// Save in place when the current file has a writable format, otherwise ask for a name.
    fn save(&mut self) {
        if !self.app.can_save() {
            self.pending_document = None;
            self.notify(tr("This document cannot be saved"));
            return;
        }
        let in_place = self.path.clone().filter(|_| self.app.can_save_in_place()).filter(|p| {
            let ext = ext_of(p);
            ext == self.app.extension().to_ascii_lowercase()
                || self.app.save_formats().iter().any(|f| f.extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext)))
        });
        match in_place {
            Some(path) => match existing_identity(&path) {
                Ok(version) if version.is_some() && version == self.opened_version => {
                    self.save_to(&path, version.as_ref());
                }
                Ok(_) => self.save_conflict = true,
                Err(error) => {
                    self.pending_document = None;
                    self.report(Err(error), String::new());
                }
            },
            None => {
                let ext = self.default_save_extension();
                self.choose_save(ext);
            }
        }
    }

    fn default_save_extension(&self) -> String {
        let current = self.path.as_deref().map(ext_of);
        let formats = self.app.save_formats();
        if let Some(ext) = current.filter(|e| formats.iter().any(|f| f.extensions.contains(&e.as_str()))) {
            return ext;
        }
        formats
            .first()
            .and_then(|f| f.extensions.first().map(|e| e.to_string()))
            .unwrap_or_else(|| self.app.extension().to_string())
    }

    fn start_dir(&self) -> Option<PathBuf> {
        self.path.as_deref().and_then(Path::parent).map(Path::to_path_buf)
    }

    fn stem(&self) -> String {
        self.path
            .as_deref()
            .and_then(Path::file_stem)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr("Untitled"))
    }

    fn choose_open(&mut self) {
        let extensions = pattern_extensions(&self.app.open_filter()).map(|mut extensions| {
            extensions.push(self.app.extension().to_ascii_lowercase());
            for format in self.app.open_formats() {
                extensions.extend(format.extensions.iter().map(|e| e.to_ascii_lowercase()));
            }
            extensions.sort_unstable();
            extensions.dedup();
            extensions
        }).unwrap_or_default();
        self.files = Some(FileDialog::new(Purpose::Open, tr("Open"), self.start_dir().as_deref(), String::new(), extensions));
    }

    fn choose_save(&mut self, ext: String) {
        if !self.commit_text() {
            self.pending_document = None;
            return;
        }
        let name = format!("{}.{ext}", self.stem());
        // Every format the app writes, the requested one chosen; each with what it would not keep of this document.
        let current = self.path.clone();
        let formats: Vec<crate::files::SaveChoice> = self
            .app
            .save_formats()
            .iter()
            .filter_map(|f| {
                let extension = f.extensions.first()?.to_string();
                Some(crate::files::SaveChoice { title: tr(f.title), extension, note: self.app.save_format_note(f.id, current.as_deref()) })
            })
            .collect();
        let chosen = formats.iter().position(|f| f.extension.eq_ignore_ascii_case(&ext));
        let mut dialog = FileDialog::new(Purpose::SaveAs, tr("Save as"), self.start_dir().as_deref(), name, vec![ext.to_ascii_lowercase()]);
        if let Some(chosen) = chosen {
            dialog = dialog.with_formats(formats, chosen);
        }
        self.files = Some(dialog);
    }

    fn choose_file_action(&mut self, id: u16, values: Option<Vec<String>>) {
        let Some(action) = self.app.file_actions().iter().find(|a| a.id == id).copied() else { return };
        let action = match &values {
            Some(v) => self.app.configured_file_action(id, v).unwrap_or(action),
            None => action,
        };
        let ext = action.extension.to_ascii_lowercase();
        let name = if action.save {
            let stem = self.app.suggested_export_name(id).unwrap_or_else(|| self.stem());
            format!("{stem}.{ext}")
        } else {
            String::new()
        };
        let extensions = if action.save {
            vec![ext]
        } else {
            pattern_extensions(action.pattern).unwrap_or_default()
        };
        let mut dialog = FileDialog::new(
            Purpose::Action { id, save: action.save, values },
            clean(action.title),
            self.start_dir().as_deref(),
            name,
            extensions,
        );
        dialog.filename_prefix = action.save && self.app.file_action_uses_prefix(id);
        self.files = Some(dialog);
    }

    fn file_action(&mut self, id: u16) {
        if !self.commit_text() {
            return;
        }
        if let Some(request) = self.app.file_input_request(id) {
            self.input = Some(InputForm {
                id,
                title: clean(request.title),
                fields: request.fields.into_iter().map(|(l, v)| (clean(l), v)).collect(),
                choices: self.app.input_choices(id),
                multiline: Vec::new(),
                password: false,
                file_action: true,
            });
        } else {
            self.choose_file_action(id, None);
        }
    }

    fn file_chosen(&mut self, purpose: Purpose, path: PathBuf, expected: Option<&FileIdentity>) -> Option<String> {
        match purpose {
            Purpose::Open => self.open_path(&path),
            Purpose::Folder => match self.app.folder_open_target(&path) {
                Ok(file) => self.open_path(&file),
                Err(error) => self.report(Err(error), String::new()),
            },
            Purpose::SaveAs => self.save_to(&path, expected),
            Purpose::Action { id, save, values } => {
                if !self.commit_text() {
                    return None;
                }
                let result = match values {
                    Some(values) => self.app.file_action_with_input(id, &path, &values),
                    None => run_file_action(self.app.as_mut(), id, &path),
                };
                if save {
                    if let Err(error) = result { return Some(error); }
                }
                self.report(result, format!("{} {}", tr("Done:"), display_name(&path)));
                self.home = false;
            }
        }
        None
    }

    fn new_document(&mut self) {
        self.request_document_action(DocumentAction::New);
    }

    fn create_blank(&mut self) {
        let result = self.app.new_document();
        if result.is_ok() {
            self.path = None;
            self.opened_version = None;
            self.home = false;
            self.zoom = self.default_zoom();
        }
        self.report(result, tr("New document"));
    }

    fn new_from_template(&mut self, id: &str) {
        if !self.commit_text() {
            return;
        }
        let result = self.app.new_from_template(id);
        if result.is_ok() {
            self.path = None;
            self.home = false;
            self.zoom = self.default_zoom();
        }
        self.report(result, tr("New document"));
    }

    // ----- commands -------------------------------------------------------------------

    fn is_print(&self, id: u16, title: &str) -> bool {
        self.app.default_print_command() == Some(id) || title.trim_start_matches('&').to_ascii_lowercase().starts_with("print")
    }

    /// The app's ordinary Print command (File > Print…, Ctrl+P). Every job prints through CUPS as a PDF: PDF jobs
    /// as they are, scene pages drawn into one (`suite42_app::print_pdf`).
    fn pdf_print_command(&self) -> Option<u16> {
        self.app.default_print_command()
    }

    /// Open the print dialog for a print job, made a PDF first if it is pages of scenes.
    fn start_print(&mut self, job: suite42_app::PrintJob) {
        let (pdf, fit) = match suite42_app::print_pdf::job_pdf(job) {
            Ok(pdf) => pdf,
            Err(error) => {
                self.report(Err(error), String::new());
                return;
            }
        };
        match crate::print::PdfPrint::new(pdf, fit, &self.spooler) {
            Ok(job) => self.print = Some(job),
            Err(error) => self.report(Err(error), String::new()),
        }
    }

    /// Whether the Linux host can carry out a command (no printing or Windows-only dialogs).
    fn available(&self, id: u16) -> bool {
        if let Some(request) = self.app.clipboard_request(id) {
            return matches!(
                request,
                suite42_app::ClipboardRequest::WriteText(_) | suite42_app::ClipboardRequest::WriteDataAndText { .. }
            );
        }
        match self.app.dialog_request(id) {
            None => true,
            Some(d) => matches!(
                d,
                DialogRequest::Confirmation { .. }
                    | DialogRequest::Information { .. }
                    | DialogRequest::RichTextStatistics { .. }
                    | DialogRequest::GridChoices { .. }
                    | DialogRequest::Color(_)
                    | DialogRequest::Font
            ),
        }
    }

    fn command_enabled(&self, id: u16) -> bool {
        match id {
            UNDO => self.app.can_undo(),
            REDO => self.app.can_redo(),
            _ => self.app.enabled(id) && self.app.command_state(id).enabled,
        }
    }

    pub(crate) fn command(&mut self, ctx: &egui::Context, id: u16) {
        if !self.commit_text() {
            return;
        }
        if let Some(request) = self.app.clipboard_request(id) {
            match request {
                suite42_app::ClipboardRequest::WriteText(text)
                | suite42_app::ClipboardRequest::WriteDataAndText { text, .. } => {
                    ctx.copy_text(text);
                    self.notify(tr("Copied"));
                }
                _ => self.notify(tr("Reading the clipboard from this command is not available on Linux yet")),
            }
            return;
        }
        if self.app.prints_pdf(id) {
            match self.app.print_job(id) {
                Some(job) => self.start_print(job),
                None => self.notify(tr("This document cannot be printed")),
            }
            return;
        }
        // Scene jobs (XLS42, PPT42) are ready at once; IMG42 and SCN42 render theirs in the background through
        // `action` and hand them over in `take_pending_print_job` (see `draw`).
        if let Some(job) = self.app.print_job(id) {
            self.start_print(job);
            return;
        }
        if self.app.rich_preview(id).is_some() {
            self.notify(tr("Printing is not available on Linux yet"));
            return;
        }
        if let Some(request) = self.app.dialog_request(id) {
            self.dialog = match request {
                DialogRequest::Confirmation { title, text } => Some(Dialog::Confirm { id, title: clean(title), text }),
                DialogRequest::Information { title, text } | DialogRequest::RichTextStatistics { title, text, .. } => {
                    Some(Dialog::Info { title: clean(title), text })
                }
                DialogRequest::GridChoices { values, checked } => Some(Dialog::Choices { id, values, checked }),
                DialogRequest::Color(color) => Some(Dialog::Color { id, color }),
                DialogRequest::Font => match self.app.font_choice(id) {
                    Some(choice) => Some(Dialog::Font { id, choice }),
                    None => {
                        self.notify(tr("Select text within one paragraph"));
                        None
                    }
                },
                _ => {
                    self.notify(tr("This command needs a dialog that is not available on Linux yet"));
                    None
                }
            };
            return;
        }
        if let Some(request) = self.app.input_request(id) {
            let mut multiline = self.app.input_multiline_fields(id);
            if self.app.multiline_input(id) && !multiline.contains(&0) {
                multiline.push(0);
            }
            self.input = Some(InputForm {
                id,
                title: clean(request.title),
                fields: request.fields.into_iter().map(|(l, v)| (clean(l), v)).collect(),
                choices: self.app.input_choices(id),
                multiline,
                password: self.app.password_input(id),
                file_action: false,
            });
            return;
        }
        let result = self.app.action(id);
        self.report(result, tr("Done"));
    }

    /// The toolbar's primary text button, if the app has one (LBL42's Print…).
    pub(crate) fn toolbar_primary_title(&self) -> Option<String> {
        let id = self.app.toolbar_primary()?;
        Some(self.app_commands().into_iter().find(|c| c.1 == id).map(|c| clean(&c.2)).unwrap_or_else(|| tr("Print…")))
    }

    /// App commands in menu order: (group, id, title, accelerator).
    fn app_commands(&self) -> Vec<(String, u16, String, Option<String>)> {
        let mut out: Vec<(String, u16, String, Option<String>)> = Vec::new();
        let mut push = |group: &str, id: u16, title: &str, acc: Option<&str>| {
            if id == UNDO || id == REDO {
                return;
            }
            match out.iter_mut().find(|c| c.1 == id) {
                // A menu action listed again in `command_specs` lends it its accelerator (DOC42's View > Pages, Ctrl+1).
                Some(known) => {
                    if known.3.is_none() {
                        known.3 = acc.map(str::to_string);
                    }
                }
                None => out.push((group.to_string(), id, title.to_string(), acc.map(str::to_string))),
            }
        };
        for (id, title) in self.app.actions() {
            push("Edit", *id, title, None);
        }
        for (id, title) in self.app.view_actions() {
            push("View", *id, title, None);
        }
        for spec in self.app.command_specs() {
            push(spec.group, spec.id, spec.title, spec.accelerator);
        }
        out
    }

    /// Toolbar commands: the app's toolbar set, each as an icon button. A curated set (twelve
    /// or fewer) shows every command, with the generic command glyph where the suite has none;
    /// a larger set shows only the commands that have a suite icon.
    pub(crate) fn toolbar_commands(&self) -> Vec<(u16, String, Icon, bool)> {
        let all = self.app_commands();
        let visible: Vec<_> = all
            .iter()
            .filter(|c| self.app.toolbar_command_visible(c.1) && !self.is_print(c.1, &c.2))
            .collect();
        let curated = visible.len() <= 12;
        let mut out = Vec::new();
        let mut group = None;
        for (g, id, title, _) in visible {
            let icon = match icons::for_command(&title.replace('&', "")) {
                Some(icon) => icon,
                None if curated => Icon::Command,
                None => continue,
            };
            if !self.available(*id) {
                continue;
            }
            let new_group = group.as_ref() != Some(g);
            group = Some(g.clone());
            out.push((*id, clean(title), icon, new_group));
        }
        out
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.memory(|m| m.focused().is_some()) && ctx.egui_wants_keyboard_input();
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(Modifiers::COMMAND, Key::O) {
            self.choose_open();
        }
        if pressed(Modifiers::COMMAND, Key::S) && !self.home {
            self.save();
        }
        if self.app.supports_new() && pressed(Modifiers::COMMAND, Key::N) {
            self.new_document();
        }
        if let Some(id) = self.pdf_print_command().filter(|_| !self.home) {
            if self.command_enabled(id) && pressed(Modifiers::COMMAND, Key::P) {
                self.command(ctx, id);
            }
        }
        if pressed(Modifiers::COMMAND, Key::Q) {
            self.request_document_action(DocumentAction::Close);
        }
        if self.home {
            return;
        }
        if typing {
            // Ctrl+digit means nothing to a text field: the view shortcuts (DOC42 Ctrl+1/2/3) work while editing.
            for (_, id, title, acc) in self.app_commands() {
                let Some((m, k)) = acc.as_deref().and_then(parse_accelerator) else { continue };
                let digit = matches!(k, Key::Num0 | Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 | Key::Num5 | Key::Num6 | Key::Num7 | Key::Num8 | Key::Num9);
                if digit && m.command && self.command_enabled(id) && !self.is_print(id, &title) && pressed(m, k) {
                    self.command(ctx, id);
                }
            }
            return;
        }
        if pressed(Modifiers::COMMAND, Key::Z) && self.app.can_undo() {
            self.command(ctx, UNDO);
        }
        if (pressed(Modifiers::COMMAND, Key::Y) || pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)) && self.app.can_redo() {
            self.command(ctx, REDO);
        }
        for (_, id, title, acc) in self.app_commands() {
            let Some((m, k)) = acc.as_deref().and_then(parse_accelerator) else { continue };
            if self.command_enabled(id) && !self.is_print(id, &title) && pressed(m, k) {
                self.command(ctx, id);
            }
        }
    }

    // ----- frame ----------------------------------------------------------------------

    pub fn draw(&mut self, root: &mut Ui) {
        let ctx = root.ctx().clone();
        if !self.styled {
            theme::install(&ctx);
            self.styled = true;
        }
        self.icons.load(&ctx);
        if self.app.poll_background() {
            self.refresh();
        }
        // A print job prepared in the background (IMG42, SCN42) opens the print dialog once it is ready.
        if let Some(job) = self.app.take_pending_print_job() {
            match job {
                Ok(job) => self.start_print(job),
                Err(error) => self.report(Err(error), String::new()),
            }
        }
        if let Some(path) = self.app.take_pending_open() {
            self.open_path(&path);
        }
        if let Some(id) = self.app.take_pending_command() {
            if id == OPEN {
                self.choose_open();
            } else if self.app.file_actions().iter().any(|a| a.id == id) {
                self.file_action(id);
            } else {
                self.command(&ctx, id);
            }
        }
        if self.text_edited && self.edited_at.is_some_and(|t| t.elapsed() > Duration::from_millis(900)) {
            let _ = self.commit_text(); // The idle editor stays available on rejection.
        }
        ctx.request_repaint_after(Duration::from_millis(self.app.background_poll_ms().max(50) as u64));
        let modal_open = self.files.is_some() || self.input.is_some() || self.dialog.is_some() || self.pending_document.is_some() || self.save_conflict;
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_approved {
            if !modal_open {
                self.request_document_action(DocumentAction::Close);
            }
            if !self.close_approved {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        if !modal_open && self.pending_document.is_none() && !self.close_approved {
            self.handle_shortcuts(&ctx);
        }
        let p = theme::palette(&ctx);
        if self.home {
            self.home_ui(root, &p);
        } else {
            self.document_ui(root, &p);
        }
        self.overlays(&ctx, &p);
        if self.close_approved {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.scenes.end_frame();
    }

    // ----- shared widgets -------------------------------------------------------------

    fn icon_button(&self, ui: &mut Ui, icon: Icon, label: &str, enabled: bool, checked: bool, p: &Palette) -> Response {
        let size = Vec2::splat(30.0);
        let (rect, response) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
        let label = label.to_string();
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Button, enabled, &label);
            info.selected = checked.then_some(true);
            info
        });
        let bg = if checked {
            p.toggled
        } else if enabled && response.is_pointer_button_down_on() {
            p.pressed
        } else if enabled && response.hovered() {
            p.hover
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 4.0, bg);
        let color = if !enabled {
            p.icon.gamma_multiply(0.38)
        } else if checked {
            p.toggled_text
        } else {
            p.icon
        };
        self.icons.paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(18.0)), icon, color);
        response.on_hover_text(label)
    }

    fn round_icon_button(&self, ui: &mut Ui, icon: Icon, label: &str, p: &Palette) -> Response {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
        let label = label.to_string();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        if response.hovered() {
            ui.painter().circle_filled(rect.center(), 20.0, p.hover);
        }
        self.icons.paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(20.0)), icon, p.icon);
        response.on_hover_text(label)
    }

    /// The entries of an app's toolbar menu (`App::toolbar_menu`); returns the chosen command.
    fn toolbar_menu_items(&self, ui: &mut Ui, menu: &[Option<(u16, &'static str)>]) -> Option<u16> {
        let mut picked = None;
        for entry in menu {
            match entry {
                None => {
                    ui.separator();
                }
                Some((id, title)) => {
                    if self.menu_item(ui, None, &tr(title), None, self.command_enabled(*id), false).clicked() {
                        picked = Some(*id);
                        ui.close();
                    }
                }
            }
        }
        picked
    }

    fn menu_item(&self, ui: &mut Ui, icon: Option<Icon>, title: &str, shortcut: Option<&str>, enabled: bool, checked: bool) -> Response {
        let image = if checked {
            self.icons.image(Icon::Check, 16.0)
        } else if let Some(icon) = icon {
            self.icons.image(icon, 16.0)
        } else {
            self.icons.image(Icon::Check, 16.0).tint(Color32::TRANSPARENT)
        };
        let mut button = egui::Button::new((image, title))
            .image_tint_follows_text_color(true)
            .min_size(Vec2::new(ui.available_width().max(200.0), 30.0));
        if let Some(s) = shortcut {
            button = button.shortcut_text(RichText::new(s).size(12.5));
        }
        ui.add_enabled(enabled, button)
    }

    fn separator(ui: &mut Ui, p: &Palette, vertical: bool) {
        if vertical {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(13.0, 20.0), Sense::hover());
            ui.painter().vline(rect.center().x, rect.y_range(), Stroke::new(1.0, p.separator));
        } else {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 13.0), Sense::hover());
            ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, p.line));
        }
    }

    /// An accessible landmark over a laid-out region, so tests and screen readers find it by name.
    fn landmark(ui: &Ui, rect: Rect, role: Role, name: &str) {
        let response = ui.interact(rect, ui.scope_id().with(("landmark", name)), Sense::hover());
        let name = name.to_string();
        response.widget_info(|| WidgetInfo::labeled(role, true, &name));
    }

    // ----- start window ---------------------------------------------------------------
    //
    // The suite's start window on every platform: a tinted left column (app mark, name, one line about the
    // app, the primary "New …" and a secondary "Open…", the language at the bottom) and on the right the
    // "New" tab (blank document, then the app's templates) and the "Recent" tab (search and recent files).

    fn home_ui(&mut self, root: &mut Ui, p: &Palette) {
        let layout = self.app.start_layout();
        if !layout.tabs().contains(&self.start_tab) {
            self.start_tab = start::default_tab(layout, !self.recent.is_empty());
        }
        let side = if p.dark { theme::mix(p.bg, p.surface, 0.55) } else { Color32::from_rgb(0xf1, 0xf3, 0xf6) };
        let surface = if p.dark { p.bg } else { Color32::WHITE };
        let panel = egui::Panel::left("start-side")
            .exact_size(280.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(side).inner_margin(Margin { left: 20, right: 20, top: 16, bottom: 16 }))
            .show(root, |ui| self.start_side(ui, layout, p));
        let r = panel.response.rect;
        root.painter().vline(r.right(), r.y_range(), Stroke::new(1.0, p.line));
        Self::landmark(root, r, Role::Navigation, "Start panel");
        egui::CentralPanel::default()
            .frame(Frame::new().fill(surface).inner_margin(Margin { left: 32, right: 32, top: 20, bottom: 16 }))
            .show(root, |ui| {
                self.start_tabs(ui, layout, p);
                ui.add_space(16.0);
                match self.start_tab {
                    StartTab::New => self.template_cards(ui, p),
                    StartTab::Recent => self.recent_list(ui, p),
                }
            });
        if self.drawer {
            self.drawer_ui(root.ctx(), p);
        }
    }

    fn start_side(&mut self, ui: &mut Ui, layout: StartLayout, p: &Palette) {
        let name = self.app.name();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if self.round_icon_button(ui, Icon::Menu, &tr("Main menu"), p).clicked() {
                self.drawer = true;
                self.language = false;
            }
            let (logo, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
            icons::paint_logo(ui.painter(), logo.shrink(4.0), self.info.logo, self.info.accent);
        });
        ui.add_space(14.0);
        ui.label(RichText::new(tr(start::app_title(name))).font(theme::semibold(22.0)).color(p.text));
        ui.add_space(4.0);
        ui.label(RichText::new(tr(start::tagline(name))).size(13.5).color(p.muted));
        ui.add_space(22.0);
        // The actions, as on the Mac: New first (or Open for apps without New), then Open and Open Folder.
        let (fill, ink) = (self.info.accent, Color32::WHITE);
        let full = Vec2::new(ui.available_width(), 40.0);
        let open_title = tr(start::open_title(name));
        let action = |ui: &mut Ui, icon: Icon, title: &str, primary: bool, hint: Option<&str>, icons: &Icons| {
            let button = if primary {
                egui::Button::new((icons.image(icon, 18.0).tint(ink), RichText::new(title).font(theme::semibold(14.0)).color(ink))).fill(fill).stroke(Stroke::NONE)
            } else {
                egui::Button::new((icons.image(icon, 18.0).tint(p.icon), RichText::new(title).size(14.0).color(p.text)))
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::new(1.0, p.separator))
            };
            let response = ui.add(button.corner_radius(20).min_size(full));
            let response = match hint {
                Some(keys) => response.on_hover_text(format!("{title} ({keys})")),
                None => response,
            };
            ui.add_space(8.0);
            response.clicked()
        };
        if layout == StartLayout::Create {
            let title = tr(start::new_title(name));
            if action(ui, Icon::Plus, &title, true, Some("Ctrl+N"), &self.icons) {
                self.new_document();
            }
        }
        if action(ui, Icon::Folder, &open_title, layout != StartLayout::Create, Some("Ctrl+O"), &self.icons) {
            self.choose_open();
        }
        if self.app.start_open_folder() && action(ui, Icon::Folder, &tr(start::words::OPEN_FOLDER), false, None, &self.icons) {
            self.files = Some(FileDialog::new(Purpose::Folder, tr(start::words::OPEN_FOLDER), self.start_dir().as_deref(), String::new(), Vec::new()));
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            // The version under the language, as on the Mac.
            ui.label(RichText::new(start::version_line(tr)).size(11.0).color(p.muted));
            ui.add_space(4.0);
            let current = localization::current();
            let label = tr(start::words::LANGUAGE);
            let button = egui::Button::new((self.icons.image(Icon::Globe, 18.0).tint(p.icon), RichText::new(current.name).size(13.5).color(p.text)))
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(16)
                .min_size(Vec2::new(ui.available_width(), 34.0));
            let response = ui.add(button);
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
            let anchor = response.rect;
            if response.on_hover_text(&label).clicked() {
                self.language = !self.language;
            }
            if self.language {
                self.language_popup(ui.ctx(), anchor, p);
            }
        });
    }

    fn start_tabs(&mut self, ui: &mut Ui, layout: StartLayout, p: &Palette) {
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            for &tab in layout.tabs() {
                let title = tr(match tab {
                    StartTab::New => start::words::NEW_TAB,
                    StartTab::Recent => start::words::RECENT_TAB,
                });
                let on = tab == self.start_tab;
                let galley = ui.painter().layout_no_wrap(title.clone(), theme::semibold(15.0), if on { p.text } else { p.muted });
                let (rect, response) = ui.allocate_exact_size(Vec2::new(galley.size().x + 4.0, 36.0), Sense::click());
                response.widget_info(|| {
                    let mut info = WidgetInfo::labeled(Role::Tab, true, &title);
                    info.selected = Some(on);
                    info
                });
                if response.hovered() && !on {
                    ui.painter().rect_filled(rect.expand2(Vec2::new(8.0, -2.0)), 6.0, p.menu_hover);
                }
                ui.painter().galley(Pos2::new(rect.left() + 2.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
                if on {
                    let bar = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 3.0), Pos2::new(rect.right(), rect.bottom()));
                    ui.painter().rect_filled(bar, 1.5, self.info.accent);
                }
                if response.clicked() {
                    self.start_tab = tab;
                }
            }
        });
        let r = row.response.rect;
        ui.painter().hline(Rect::from_min_max(r.min, Pos2::new(ui.max_rect().right(), r.max.y)).x_range(), r.bottom(), Stroke::new(1.0, p.line));
        Self::landmark(ui, r, Role::TabList, "Start tabs");
    }

    fn template_preview(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        if let Some(texture) = self.previews.get(id) {
            return texture.clone();
        }
        let texture = self.app.template_preview(id).filter(|p| p.rgba.len() == (p.width * p.height * 4) as usize).map(|p| {
            let image = egui::ColorImage::from_rgba_unmultiplied([p.width as usize, p.height as usize], &p.rgba);
            ctx.load_texture(format!("template-{id}"), image, egui::TextureOptions::LINEAR)
        });
        self.previews.insert(id.to_string(), texture.clone());
        texture
    }

    /// One card of the "New" tab: a preview well, the title and one or two lines of description.
    fn card(&self, ui: &mut Ui, card: &start::TemplateCard, preview: Option<&egui::TextureHandle>, blank: bool, p: &Palette) -> Response {
        let (title, description) = (card.title.as_str(), card.description.as_str());
        let (rect, response) = ui.allocate_exact_size(Vec2::new(176.0, 228.0), Sense::click());
        let border = if response.hovered() { self.info.accent } else if p.dark { p.line } else { Color32::from_rgb(0xda, 0xdc, 0xe0) };
        ui.painter().rect(rect, 8.0, p.surface, Stroke::new(1.0, border), StrokeKind::Inside);
        let well = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::new(rect.width() - 16.0, 120.0));
        ui.painter().rect_filled(well, 6.0, if p.dark { p.bg } else { Color32::from_rgb(0xee, 0xf0, 0xf3) });
        match preview {
            Some(texture) => {
                let size = texture.size_vec2();
                let scale = ((well.width() - 20.0) / size.x).min((well.height() - 20.0) / size.y);
                let shown = Rect::from_center_size(well.center(), size * scale);
                ui.painter().image(texture.id(), shown, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None if blank => {
                let page = Rect::from_center_size(well.center(), Vec2::new(64.0, 84.0));
                ui.painter().rect(page, 3.0, Color32::WHITE, Stroke::new(1.0, Color32::from_rgb(0xd5, 0xd9, 0xdf)), StrokeKind::Inside);
                self.icons.paint(ui.painter(), Rect::from_center_size(page.center(), Vec2::splat(30.0)), Icon::Plus, self.info.accent);
            }
            None => {
                self.icons.paint(ui.painter(), Rect::from_center_size(well.center(), Vec2::splat(32.0)), Icon::NewFile, p.muted);
            }
        }
        let text = Rect::from_min_max(Pos2::new(rect.left() + 10.0, well.bottom() + 8.0), Pos2::new(rect.right() - 10.0, rect.bottom() - 6.0));
        let painter = ui.painter_at(text);
        let title_galley = painter.layout(title.to_string(), theme::semibold(13.5), p.text, text.width());
        let title_h = title_galley.size().y.min(36.0);
        painter.galley(text.min, title_galley, p.text);
        let mut y = title_h + 4.0;
        if !description.is_empty() {
            let galley = painter.layout(description.to_string(), FontId::proportional(11.5), p.muted, text.width());
            y += galley.size().y.min(30.0) + 3.0;
            painter.galley(text.min + Vec2::new(0.0, title_h + 4.0), galley, p.muted);
        }
        if !card.detail.is_empty() {
            let galley = painter.layout(card.detail.clone(), FontId::proportional(10.5), self.info.accent, text.width());
            painter.galley(text.min + Vec2::new(0.0, y), galley, self.info.accent);
        }
        let label = title.to_string();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        if description.is_empty() {
            response
        } else {
            response.on_hover_text(description)
        }
    }

    /// The app's choices above the cards (LBL42: shelf, A4 sheets or label printer, printer, label size). A change
    /// asks the app for its templates and their previews again.
    fn template_filters(&mut self, ui: &mut Ui, p: &Palette) {
        let filters = self.app.template_filters();
        if filters.is_empty() {
            return;
        }
        let mut picked: Option<(String, usize)> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 8.0);
            for filter in &filters {
                if filter.segmented() {
                    let group = ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (i, option) in filter.options.iter().enumerate() {
                            let on = i == filter.selected;
                            let button = egui::Button::selectable(on, RichText::new(option).size(13.0).color(if on { p.toggled_text } else { p.text }))
                                .corner_radius(14)
                                .min_size(Vec2::new(0.0, 28.0));
                            let response = ui.add(button);
                            let label = option.clone();
                            response.widget_info(|| {
                                let mut info = WidgetInfo::labeled(Role::RadioButton, true, &label);
                                info.selected = Some(on);
                                info
                            });
                            if response.clicked() && !on {
                                picked = Some((filter.id.clone(), i));
                            }
                        }
                    });
                    Self::landmark(ui, group.response.rect, Role::RadioGroup, &filter.label);
                    ui.add_space(14.0);
                } else {
                    ui.label(RichText::new(&filter.label).size(13.0).color(p.muted));
                    let current = filter.options.get(filter.selected).cloned().unwrap_or_default();
                    let button = egui::Button::new(RichText::new(format!("{current}  ▾")).size(13.0).color(p.text)).corner_radius(14).min_size(Vec2::new(0.0, 28.0));
                    let menu = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                        for (i, option) in filter.options.iter().enumerate() {
                            if ui.selectable_label(i == filter.selected, option).clicked() {
                                if i != filter.selected {
                                    picked = Some((filter.id.clone(), i));
                                }
                                ui.close();
                            }
                        }
                    });
                    let label = filter.label.clone();
                    menu.0.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, &label));
                    ui.add_space(14.0);
                }
            }
        });
        ui.add_space(12.0);
        if let Some((id, index)) = picked {
            self.app.set_template_filter(&id, index);
            self.templates = None;
            self.previews.clear();
        }
    }

    fn template_cards(&mut self, ui: &mut Ui, p: &Palette) {
        self.template_filters(ui, p);
        let pending = self.app.templates_pending();
        if self.templates.is_none() {
            self.templates = Some(self.app.templates());
        }
        let templates = self.templates.clone().unwrap_or_default();
        let ctx = ui.ctx().clone();
        // The app is still working the cards out (LBL42's roll gallery): show what there is and ask again shortly.
        let note = if pending {
            self.templates = None;
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
            Some(tr("Preparing preview…"))
        } else {
            self.app.template_note().filter(|n| !n.trim().is_empty())
        };
        let previews: Vec<Option<egui::TextureHandle>> = templates.iter().map(|t| self.template_preview(&ctx, &t.id)).collect();
        let mut chosen: Option<Option<String>> = None;
        let start = ui.cursor().min;
        let blank = start::TemplateCard {
            title: tr(start::blank_title(self.app.name())),
            description: tr(start::words::BLANK_SUBTITLE),
            ..Default::default()
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(16.0, 16.0);
                if self.card(ui, &blank, None, true, p).clicked() {
                    chosen = Some(None);
                }
                for (template, preview) in templates.iter().zip(&previews) {
                    if self.card(ui, template, preview.as_ref(), false, p).clicked() {
                        chosen = Some(Some(template.id.clone()));
                    }
                }
            });
            if let Some(note) = &note {
                ui.add_space(12.0);
                ui.add(egui::Label::new(RichText::new(note).size(12.0).color(p.muted)).wrap());
            }
        });
        let rect = Rect::from_min_max(start, ui.max_rect().max);
        Self::landmark(ui, rect, Role::List, "Templates");
        match chosen {
            Some(None) => self.new_document(),
            Some(Some(id)) => self.new_from_template(&id),
            None => {}
        }
    }

    fn recent_list(&mut self, ui: &mut Ui, p: &Palette) {
        let start = ui.cursor().min;
        Frame::new()
            .fill(if p.dark { p.toolbar } else { Color32::from_rgb(0xee, 0xf1, 0xf5) })
            .corner_radius(20)
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width().min(560.0));
                ui.horizontal(|ui| {
                    ui.add(self.icons.image(Icon::Search, 18.0).tint(p.muted));
                    let hint = tr(start::words::SEARCH);
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .frame(egui::Frame::NONE)
                            .hint_text(hint.clone())
                            .desired_width(f32::INFINITY)
                            .font(FontId::proportional(14.5)),
                    );
                    field.widget_info(|| WidgetInfo::labeled(Role::SearchInput, true, &hint));
                });
            });
        ui.add_space(12.0);
        let rows = start::recent_rows(&self.recent, &self.search);
        let now = std::time::SystemTime::now();
        let mut open = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for row in &rows {
                let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(rect.shrink2(Vec2::new(0.0, 2.0)), 10.0, p.menu_hover);
                }
                ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, p.line));
                let label = format!("{}, {}", row.name, row.folder);
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                let mark = Rect::from_min_size(Pos2::new(rect.left() + 10.0, rect.center().y - 12.0), Vec2::new(19.0, 24.0));
                icons::paint_logo(ui.painter(), mark, self.info.logo, if row.exists() { self.info.accent } else { p.muted });
                let painter = ui.painter_at(rect);
                let date_w = 150.0;
                let x0 = rect.left() + 44.0;
                let name_color = if row.exists() { p.text } else { p.muted };
                painter.text(Pos2::new(x0, rect.top() + 17.0), Align2::LEFT_CENTER, &row.name, theme::semibold(14.0), name_color);
                let folder_rect = Rect::from_min_max(Pos2::new(x0, rect.top() + 26.0), Pos2::new(rect.right() - date_w - 16.0, rect.bottom() - 4.0));
                ui.painter_at(folder_rect).text(folder_rect.left_center(), Align2::LEFT_CENTER, &row.folder, FontId::proportional(12.0), p.muted);
                let date = match row.modified {
                    Some(t) => start::format_modified(t, now, |w| tr(w)),
                    None => tr(start::words::MISSING),
                };
                painter.text(Pos2::new(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, date, FontId::proportional(13.0), p.muted);
                if response.clicked() {
                    open = Some(row.path.clone());
                }
                response.on_hover_text(row.path.display().to_string());
            }
            if rows.is_empty() {
                ui.add_space(12.0);
                let text = if self.recent.is_empty() { tr(start::words::EMPTY) } else { tr(start::words::NO_MATCH) };
                ui.label(RichText::new(text).color(p.muted));
            }
        });
        let rect = Rect::from_min_max(start, ui.max_rect().max);
        Self::landmark(ui, rect, Role::List, "Recent files");
        if let Some(path) = open {
            self.open_path(&path);
        }
    }

    fn language_popup(&mut self, ctx: &egui::Context, anchor: Rect, p: &Palette) {
        let current = localization::current();
        let mut chosen = None;
        let area = egui::Area::new(egui::Id::unique("off42-language"))
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(Pos2::new(anchor.left(), anchor.top() - 8.0))
            .show(ctx, |ui| {
                Frame::popup(ui.style()).inner_margin(Margin::symmetric(0, 8)).show(ui, |ui| {
                    ui.set_width(248.0);
                    theme::flat(ui);
                    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        for language in localization::LANGUAGES {
                            let checked = language == current;
                            if self.menu_item(ui, None, language.name, None, true, checked).clicked() {
                                chosen = Some(language);
                            }
                        }
                    });
                    Self::separator(ui, p, false);
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        ui.label(RichText::new(tr("Applies after restart")).size(13.0).color(p.muted));
                    });
                });
            });
        if area.response.clicked_elsewhere() && !anchor.contains(ctx.input(|i| i.pointer.interact_pos().unwrap_or_default())) {
            self.language = false;
        }
        if let Some(language) = chosen {
            self.language = false;
            match localization::save(language) {
                Ok(()) if language == current => self.notify(format!("{}: {}", tr("Language"), language.name)),
                Ok(()) => self.notify(format!("{} {} — {}", tr("Language"), language.name, tr("restart to apply"))),
                Err(e) => self.snack = Some(Snack { text: e, error: true, first_frame_time: None }),
            }
        }
    }

    fn drawer_ui(&mut self, ctx: &egui::Context, p: &Palette) {
        let screen = ctx.content_rect();
        let backdrop = egui::Area::new(egui::Id::unique("off42-drawer-backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(82));
                response
            });
        if backdrop.inner.clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.drawer = false;
        }
        let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
        egui::Area::new(egui::Id::unique("off42-drawer"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                Frame::new().fill(p.surface).shadow(theme::shadow(p.dark)).show(ui, |ui| {
                    ui.set_width(300.0);
                    ui.set_height(screen.height());
                    let header = ui.horizontal(|ui| {
                        ui.set_height(64.0);
                        ui.add_space(24.0);
                        let mark = ui.label(RichText::new("off42").font(theme::semibold(22.0)).color(p.text));
                        ui.painter().text(mark.rect.right_top() + Vec2::new(1.0, 2.0), Align2::LEFT_TOP, "*", FontId::proportional(18.0), Color32::from_rgb(0xc2, 0x46, 0x2f));
                    });
                    ui.painter().hline(0.0..=300.0, header.response.rect.bottom(), Stroke::new(1.0, p.line));
                    ui.add_space(8.0);
                    let start = ui.cursor().min;
                    for app in theme::APPS {
                        let active = app.exe == self.info.exe;
                        let target = exe_dir.as_ref().and_then(|dir| sibling(dir, app.exe));
                        let (rect, response) = ui.allocate_exact_size(Vec2::new(288.0, 48.0), if target.is_some() || active { Sense::click() } else { Sense::hover() });
                        let (pill, _) = theme::pill(&app, p);
                        let fill = if active {
                            pill
                        } else if response.hovered() && target.is_some() {
                            p.menu_hover
                        } else {
                            Color32::TRANSPARENT
                        };
                        ui.painter().rect_filled(rect, CornerRadius { nw: 0, sw: 0, ne: 24, se: 24 }, fill);
                        let square = Rect::from_min_size(Pos2::new(rect.left() + 24.0, rect.center().y - 10.0), Vec2::splat(20.0));
                        ui.painter().rect_filled(square, 4.0, app.accent);
                        let color = if target.is_some() || active { p.text } else { p.muted };
                        let font = if active { theme::semibold(14.0) } else { FontId::proportional(14.0) };
                        ui.painter().text(Pos2::new(square.right() + 18.0, rect.center().y), Align2::LEFT_CENTER, tr(app.title), font, color);
                        let title = tr(app.title);
                        response.widget_info(|| {
                            let mut info = WidgetInfo::labeled(Role::Button, true, &title);
                            info.selected = Some(active);
                            info
                        });
                        if response.clicked() {
                            if active {
                                self.drawer = false;
                            } else if let Some(target) = &target {
                                match std::process::Command::new(target).spawn() {
                                    Ok(_) => self.drawer = false,
                                    Err(e) => self.snack = Some(Snack { text: e.to_string(), error: true, first_frame_time: None }),
                                }
                            }
                        }
                        if target.is_none() && !active {
                            response.on_hover_text(tr("Not installed next to this app"));
                        }
                    }
                    let list = Rect::from_min_max(start, Pos2::new(start.x + 300.0, ui.cursor().min.y));
                    Self::landmark(ui, list, Role::Navigation, "Apps");
                    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            ui.label(RichText::new(format!("off42 {} · {}", env!("CARGO_PKG_VERSION"), tr("Linux preview"))).size(12.0).color(p.muted));
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(18.0);
                            theme::flat(ui);
                            if ui.add(egui::Button::new(RichText::new(tr("About")).size(12.0).color(p.select))).clicked() {
                                self.about = true;
                                self.drawer = false;
                            }
                        });
                        let r = ui.cursor();
                        ui.painter().hline(0.0..=300.0, r.bottom() - 4.0, Stroke::new(1.0, p.line));
                    });
                });
            });
    }

    // ----- document window ------------------------------------------------------------

    fn document_ui(&mut self, root: &mut Ui, p: &Palette) {
        let ctx = root.ctx().clone();
        let kind = self.kind();
        egui::Panel::top("title")
            .frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 12, right: 16, top: 8, bottom: 0 }))
            .show_separator_line(false)
            .show(root, |ui| {
                let response = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.vertical(|ui| {
                        ui.add_space(4.0);
                        let (rect, home) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
                        let label = format!("{} — {}", tr("Home"), tr(self.info.title));
                        home.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                        if home.hovered() {
                            ui.painter().circle_filled(rect.center(), 20.0, p.hover);
                        }
                        icons::paint_logo(ui.painter(), rect.shrink(6.0), self.info.logo, self.info.accent);
                        if home.on_hover_text(tr("Home")).clicked() && self.commit_text() {
                            self.home = true;
                            if self.persist {
                                self.recent = recents::load(self.app.name());
                            }
                            self.start_tab = start::default_tab(self.app.start_layout(), !self.recent.is_empty());
                        }
                    });
                    let right_width = 132.0;
                    ui.allocate_ui_with_layout(Vec2::new(ui.available_width() - right_width, 60.0), Layout::top_down(Align::Min), |ui| {
                        self.title_line(ui, p);
                        self.menu_bar(ui, p);
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        ui.add_space(0.0);
                        ui.vertical(|ui| {
                            ui.add_space(8.0);
                            self.save_pill(ui, p);
                        });
                    });
                });
                Self::landmark(ui, response.response.rect, Role::Banner, "Title bar");
            });
        egui::Panel::top("toolbar")
            .frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 16, right: 16, top: 6, bottom: 8 }))
            .show_separator_line(false)
            .show(root, |ui| self.toolbar(ui, &ctx, kind, p));
        if self.has_status_bar() {
            self.status_bar(root, &ctx, kind, p);
        }
        match kind {
            Kind::Table => {
                self.sheet_tabs(root, p);
                self.formula_bar(root, p);
                egui::CentralPanel::default().frame(Frame::new().fill(p.grid_cell)).show(root, |ui| self.grid(ui, p));
            }
            Kind::Canvas => {
                egui::CentralPanel::default().frame(Frame::new().fill(p.bg)).show(root, |ui| self.interactive_canvas(ui, p));
            }
            Kind::Slides => {
                self.slide_strip(root, p);
                egui::CentralPanel::default().frame(Frame::new().fill(p.bg)).show(root, |ui| self.slide_canvas(ui, p));
            }
            Kind::Image => {
                self.item_list(root, p);
                egui::CentralPanel::default().frame(Frame::new().fill(p.bg)).show(root, |ui| self.image_canvas(ui, p));
            }
            Kind::Text => {
                if self.app.name() == "PDF42" {
                    self.page_strip(root, p);
                } else {
                    self.item_list(root, p);
                }
                egui::CentralPanel::default().frame(Frame::new().fill(p.bg)).show(root, |ui| self.page(ui, p));
            }
        }
    }

    fn title_line(&mut self, ui: &mut Ui, p: &Palette) {
        ui.horizontal(|ui| {
            ui.set_height(30.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(6.0);
            let name = ui.label(RichText::new(self.stem()).size(18.0).color(p.text));
            if let Some(path) = &self.path {
                name.on_hover_text(path.display().to_string());
            }
            let ext = self.path.as_deref().map(ext_of).unwrap_or_else(|| self.app.extension().to_ascii_lowercase());
            Frame::new()
                .stroke(Stroke::new(1.0, p.separator))
                .corner_radius(4)
                .inner_margin(Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.label(RichText::new(format!(".{ext}")).size(12.0).color(p.muted));
                });
            ui.add_space(6.0);
            let state = self.save_state();
            ui.add(egui::Label::new(RichText::new(&state).size(13.0).color(p.muted)).truncate());
        });
    }

    /// The human save state shown in the title row; app status details never go here.
    pub(crate) fn save_state(&self) -> String {
        if self.app.dirty() || self.text_edited || self.document_body.modified() || self.markup_body.modified() {
            tr("Edited")
        } else if self.path.is_some() {
            tr("Saved on this computer")
        } else {
            tr("Not saved yet")
        }
    }

    /// The readable part of `App::status` for the status chip: its first field (word count,
    /// page or slide position, picture size), or nothing when that field looks like debug output.
    /// Spreadsheets show the sheet and cell in the tabs and the formula bar instead.
    pub(crate) fn status_summary(&self) -> Option<String> {
        if self.home || matches!(self.kind(), Kind::Table) {
            return None;
        }
        let status = self.app.status();
        let first = status.split('|').next().unwrap_or_default().trim().to_string();
        let debug = first.is_empty() || first.contains(['[', ']', '{', '}', '=']) || first.ends_with(':');
        (!debug).then_some(first)
    }

    fn menu_bar(&mut self, ui: &mut Ui, p: &Palette) {
        let ctx = ui.ctx().clone();
        let config = egui::containers::menu::MenuConfig::new().style(|style: &mut egui::Style| {
            egui::containers::menu::menu_style(style);
            style.spacing.button_padding = Vec2::new(14.0, 6.0);
            style.spacing.item_spacing.y = 0.0;
            style.spacing.menu_margin = Margin::symmetric(0, 6);
        });
        let bar = egui::MenuBar::new().config(config).style(|style: &mut egui::Style| {
            egui::containers::menu::menu_style(style);
            style.spacing.button_padding = Vec2::new(8.0, 4.0);
            style.spacing.item_spacing.x = 0.0;
        });
        let response = bar.ui(ui, |ui| {
            ui.set_height(30.0);
            ui.menu_button(tr("File"), |ui| self.file_menu(ui, &ctx, p));
            ui.menu_button(tr("Edit"), |ui| self.edit_menu(ui, &ctx, p));
            ui.menu_button(tr("View"), |ui| self.view_menu(ui, &ctx, p));
            let commands = self.app_commands();
            let mut groups: Vec<String> = Vec::new();
            for (g, ..) in &commands {
                if g != "Edit" && g != "View" && !groups.contains(g) {
                    groups.push(g.clone());
                }
            }
            let imports: Vec<_> = self.app.file_actions().iter().filter(|a| !a.save && a.title.trim_start_matches('&').starts_with("Insert")).copied().collect();
            if !imports.is_empty() && !groups.iter().any(|g| g == "Insert") {
                groups.insert(0, "Insert".into());
            }
            for group in groups {
                ui.menu_button(tr(&group), |ui| {
                    if group == "Insert" {
                        for action in &imports {
                            if self.menu_item(ui, icons::for_command(action.title), &clean(action.title), None, true, false).clicked() {
                                self.file_action(action.id);
                                ui.close();
                            }
                        }
                    }
                    self.command_items(ui, &ctx, &commands, &group);
                });
            }
            ui.menu_button(tr("Help"), |ui| {
                if self.menu_item(ui, Some(Icon::Info), &format!("{} {}", tr("About"), self.app.name()), None, true, false).clicked() {
                    self.about = true;
                    ui.close();
                }
                if self.menu_item(ui, None, &tr("Font Pack…"), None, true, false).clicked() {
                    self.dialog = Some(Dialog::FontPack { status: font_pack_status() });
                    ui.close();
                }
            });
        });
        Self::landmark(ui, response.response.rect, Role::MenuBar, "Menu bar");
    }

    fn command_items(&mut self, ui: &mut Ui, ctx: &egui::Context, commands: &[(String, u16, String, Option<String>)], group: &str) {
        let items: Vec<_> = commands.iter().filter(|c| c.0 == group).cloned().collect();
        let scroll = items.len() > 18;
        let mut body = |ui: &mut Ui| {
            for (_, id, title, acc) in &items {
                if self.is_print(*id, title) {
                    continue;
                }
                let available = self.available(*id);
                let state = self.app.command_state(*id);
                let enabled = available && self.command_enabled(*id);
                let icon = icons::for_command(&title.replace('&', ""));
                let r = self.menu_item(ui, icon, &clean(title), acc.as_deref(), enabled, state.checked);
                let r = if available { r } else { r.on_disabled_hover_text(tr("Not available on Linux yet")) };
                if r.clicked() {
                    self.command(ctx, *id);
                    ui.close();
                }
            }
        };
        if scroll {
            egui::ScrollArea::vertical().max_height(ctx.content_rect().height() - 160.0).show(ui, |ui| body(ui));
        } else {
            body(ui);
        }
    }

    fn file_menu(&mut self, ui: &mut Ui, _ctx: &egui::Context, p: &Palette) {
        if self.app.supports_new() && self.menu_item(ui, Some(Icon::NewFile), &tr("New"), Some("Ctrl+N"), true, false).clicked() {
            self.new_document();
            ui.close();
        }
        if self.menu_item(ui, Some(Icon::Folder), &tr("Open…"), Some("Ctrl+O"), true, false).clicked() {
            self.choose_open();
            ui.close();
        }
        if !self.recent.is_empty() {
            let recent = self.recent.clone();
            ui.menu_button(tr("Open recent"), |ui| {
                for path in recent {
                    if self.menu_item(ui, None, &display_name(&path), None, path.exists(), false).on_hover_text(path.display().to_string()).clicked() {
                        self.open_path(&path);
                        ui.close();
                    }
                }
            });
        }
        Self::separator(ui, p, false);
        let save_label = format!("{} (.{})", tr("Save"), self.default_save_extension());
        if self.menu_item(ui, Some(Icon::Download), &save_label, Some("Ctrl+S"), self.app.can_save(), false).clicked() {
            self.save();
            ui.close();
        }
        let formats = self.app.save_formats();
        let exports: Vec<_> = self.app.file_actions().iter().filter(|a| a.save).copied().collect();
        ui.add_enabled_ui(self.app.can_save() || !exports.is_empty(), |ui| {
            ui.menu_button(tr("Save as"), |ui| {
                let mut native_listed = false;
                for f in &formats {
                    let ext = f.extensions.first().copied().unwrap_or_default();
                    native_listed |= ext.eq_ignore_ascii_case(self.app.extension());
                    if self.menu_item(ui, None, &tr(f.title), Some(&format!(".{ext}")), self.app.can_save(), false).clicked() {
                        self.choose_save(ext.to_string());
                        ui.close();
                    }
                }
                if !native_listed {
                    let ext = self.app.extension();
                    if self.menu_item(ui, None, &tr(self.app.format_name()), Some(&format!(".{ext}")), self.app.can_save(), false).clicked() {
                        self.choose_save(ext.to_string());
                        ui.close();
                    }
                }
                if !exports.is_empty() {
                    Self::separator(ui, p, false);
                    for action in &exports {
                        let enabled = self.app.enabled(action.id);
                        if self.menu_item(ui, None, &clean(action.title), Some(&format!(".{}", action.extension)), enabled, false).clicked() {
                            self.file_action(action.id);
                            ui.close();
                        }
                    }
                }
            });
        });
        if let Some(id) = self.pdf_print_command() {
            Self::separator(ui, p, false);
            if self.menu_item(ui, Some(Icon::Printer), &tr("Print…"), Some("Ctrl+P"), self.command_enabled(id), false).clicked() {
                self.command(_ctx, id);
                ui.close();
            }
        }
        let imports: Vec<_> = self.app.file_actions().iter().filter(|a| !a.save && !a.title.trim_start_matches('&').starts_with("Insert")).copied().collect();
        if !imports.is_empty() {
            ui.menu_button(tr("Import"), |ui| {
                for action in &imports {
                    if self.menu_item(ui, None, &clean(action.title), Some(&format!(".{}", action.extension)), self.app.enabled(action.id), false).clicked() {
                        self.file_action(action.id);
                        ui.close();
                    }
                }
            });
        }
        Self::separator(ui, p, false);
        if self.menu_item(ui, Some(Icon::Close), &tr("Close"), Some("Ctrl+Q"), true, false).clicked() {
            self.request_document_action(DocumentAction::Close);
            ui.close();
        }
    }

    fn edit_menu(&mut self, ui: &mut Ui, ctx: &egui::Context, p: &Palette) {
        if self.menu_item(ui, Some(Icon::Undo), &tr("Undo"), Some("Ctrl+Z"), self.app.can_undo(), false).clicked() {
            self.command(ctx, UNDO);
            ui.close();
        }
        if self.menu_item(ui, Some(Icon::Redo), &tr("Redo"), Some("Ctrl+Y"), self.app.can_redo(), false).clicked() {
            self.command(ctx, REDO);
            ui.close();
        }
        let commands = self.app_commands();
        if commands.iter().any(|c| c.0 == "Edit") {
            Self::separator(ui, p, false);
            self.command_items(ui, ctx, &commands, "Edit");
        }
    }

    fn view_menu(&mut self, ui: &mut Ui, ctx: &egui::Context, p: &Palette) {
        let commands = self.app_commands();
        if commands.iter().any(|c| c.0 == "View") {
            self.command_items(ui, ctx, &commands, "View");
            Self::separator(ui, p, false);
        }
        if self.menu_item(ui, Some(Icon::ZoomIn), &tr("Zoom in"), Some("Ctrl++"), true, false).clicked() {
            self.step_zoom(1);
            ui.close();
        }
        if self.menu_item(ui, Some(Icon::ZoomOut), &tr("Zoom out"), Some("Ctrl+-"), true, false).clicked() {
            self.step_zoom(-1);
            ui.close();
        }
        if self.menu_item(ui, None, &tr("Actual size"), Some("Ctrl+0"), true, self.zoom == Some(1.0)).clicked() {
            self.zoom = Some(1.0);
            ui.close();
        }
        Self::separator(ui, p, false);
        ui.menu_button(tr("Appearance"), |ui| {
            let pref = ctx.options(|o| o.theme_preference);
            for (label, value) in [("System", egui::ThemePreference::System), ("Light", egui::ThemePreference::Light), ("Dark", egui::ThemePreference::Dark)] {
                if self.menu_item(ui, None, &tr(label), None, true, pref == value).clicked() {
                    ctx.set_theme(value);
                    ui.close();
                }
            }
        });
        ui.menu_button(tr("Language"), |ui| {
            let current = localization::current();
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                for language in localization::LANGUAGES {
                    if self.menu_item(ui, None, language.name, None, true, language == current).clicked() {
                        match localization::save(language) {
                            Ok(()) => self.notify(format!("{} {} — {}", tr("Language"), language.name, tr("restart to apply"))),
                            Err(e) => self.snack = Some(Snack { text: e, error: true, first_frame_time: None }),
                        }
                        ui.close();
                    }
                }
            });
        });
    }

    fn step_zoom(&mut self, dir: i32) {
        const STEPS: [f32; 9] = [0.5, 0.67, 0.75, 0.9, 1.0, 1.25, 1.5, 2.0, 3.0];
        let current = self.zoom.unwrap_or(1.0);
        let i = STEPS.iter().position(|z| *z >= current - 0.001).unwrap_or(4) as i32;
        let next = (i + dir).clamp(0, STEPS.len() as i32 - 1) as usize;
        self.zoom = Some(STEPS[next]);
    }

    fn save_pill(&mut self, ui: &mut Ui, p: &Palette) {
        let (fill, text) = theme::pill(&self.info, p);
        let label = tr("Save");
        let galley = ui.painter().layout_no_wrap(label.clone(), theme::semibold(14.0), text);
        let size = Vec2::new(16.0 + 18.0 + 8.0 + galley.size().x + 20.0, 40.0);
        let enabled = self.app.can_save();
        let (rect, response) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &label));
        let fill = if !enabled {
            fill.gamma_multiply(0.5)
        } else if response.hovered() {
            theme::mix(fill, text, 0.08)
        } else {
            fill
        };
        ui.painter().rect_filled(rect, 20.0, fill);
        self.icons.paint(ui.painter(), Rect::from_min_size(Pos2::new(rect.left() + 16.0, rect.center().y - 9.0), Vec2::splat(18.0)), Icon::Download, text);
        ui.painter().galley(Pos2::new(rect.left() + 42.0, rect.center().y - galley.size().y / 2.0), galley, text);
        if response.on_hover_text(format!("{} (Ctrl+S)", tr("Save"))).clicked() {
            self.save();
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, ctx: &egui::Context, kind: Kind, p: &Palette) {
        let frame = Frame::new().fill(p.toolbar).corner_radius(20).inner_margin(Margin::symmetric(10, 5));
        let response = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(30.0);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                theme::flat(ui);
                let undo = self.icon_button(ui, Icon::Undo, &tr("Undo"), self.app.can_undo(), false, p);
                if undo.clicked() {
                    self.command(ctx, UNDO);
                }
                if self.icon_button(ui, Icon::Redo, &tr("Redo"), self.app.can_redo(), false, p).clicked() {
                    self.command(ctx, REDO);
                }
                Self::separator(ui, p, true);
                if !self.app.status_bar_zoom() {
                    self.zoom_combo(ui, kind, p);
                }
                let commands = self.toolbar_commands();
                // The app's primary command (LBL42's Print…) and caption sit at the right end of the strip.
                let primary = self.app.toolbar_primary().zip(self.toolbar_primary_title());
                let caption = self.app.toolbar_caption().filter(|c| !c.trim().is_empty());
                let trailing = primary.as_ref().map_or(0.0, |p| p.1.chars().count() as f32 * 8.0 + 40.0)
                    + caption.as_ref().map_or(0.0, |c| (c.chars().count() as f32 * 7.0 + 16.0).min(260.0));
                let mut width_left = ui.available_width() - 40.0 - trailing;
                let mut overflow = Vec::new();
                for (id, title, icon, new_group) in commands {
                    let w = 32.0 + if new_group { 13.0 } else { 0.0 };
                    if w > width_left || !overflow.is_empty() {
                        overflow.push((id, title, icon));
                        continue;
                    }
                    width_left -= w;
                    if new_group {
                        Self::separator(ui, p, true);
                    }
                    let enabled = self.command_enabled(id);
                    let checked = self.app.command_state(id).checked;
                    let response = self.icon_button(ui, icon, &title, enabled, checked, p);
                    match self.app.toolbar_menu(id).filter(|_| enabled) {
                        // A command with a menu (LBL42's Shape) opens it under the button.
                        Some(menu) => {
                            let mut picked = None;
                            egui::Popup::menu(&response).show(|ui| picked = self.toolbar_menu_items(ui, &menu));
                            if let Some(command) = picked {
                                self.command(ctx, command);
                            }
                        }
                        None if response.clicked() => self.command(ctx, id),
                        None => {}
                    }
                }
                if !overflow.is_empty() || primary.is_some() || caption.is_some() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some((id, title)) = &primary {
                            let enabled = self.command_enabled(*id);
                            let ink = Color32::WHITE;
                            let button = egui::Button::new(RichText::new(title).font(theme::semibold(13.5)).color(ink))
                                .fill(self.info.accent)
                                .corner_radius(15)
                                .min_size(Vec2::new(0.0, 30.0));
                            let response = ui.add_enabled(enabled, button);
                            let label = title.clone();
                            response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &label));
                            if response.clicked() {
                                self.command(ctx, *id);
                            }
                            ui.add_space(6.0);
                        }
                        if let Some(caption) = &caption {
                            let text = if caption.chars().count() > 36 { format!("{}…", caption.chars().take(35).collect::<String>()) } else { caption.clone() };
                            let response = ui.add(egui::Label::new(RichText::new(text).size(12.5).color(p.muted)).truncate());
                            let label = caption.clone();
                            response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
                            ui.add_space(4.0);
                        }
                        if overflow.is_empty() {
                            return;
                        }
                        let mut picked = None;
                        let more = egui::containers::menu::MenuButton::from_button(egui::Button::image(self.icons.image(Icon::More, 18.0).tint(p.icon))).ui(ui, |ui| {
                            for (id, title, icon) in &overflow {
                                match self.app.toolbar_menu(*id).filter(|_| self.command_enabled(*id)) {
                                    Some(menu) => {
                                        ui.menu_button(title, |ui| {
                                            if let Some(command) = self.toolbar_menu_items(ui, &menu) {
                                                picked = Some(command);
                                            }
                                        });
                                    }
                                    None => {
                                        if self.menu_item(ui, Some(*icon), title, None, self.command_enabled(*id), self.app.command_state(*id).checked).clicked() {
                                            picked = Some(*id);
                                            ui.close();
                                        }
                                    }
                                }
                            }
                        });
                        if let Some(command) = picked {
                            self.command(ctx, command);
                        }
                        more.0.widget_info(|| WidgetInfo::labeled(Role::Button, true, "More tools"));
                        more.0.on_hover_text(tr("More"));
                    });
                }
            });
        });
        Self::landmark(ui, response.response.rect, Role::Toolbar, "Toolbar");
    }

    fn zoom_combo(&mut self, ui: &mut Ui, kind: Kind, p: &Palette) {
        let label = match self.zoom {
            None => tr("Fit"),
            Some(z) => format!("{}%", (z * 100.0).round()),
        };
        let mut chosen = None;
        let icons = &self.icons;
        let combo = egui::ComboBox::from_id_salt("zoom")
            .selected_text(RichText::new(label).color(p.icon))
            .width(70.0)
            .icon(|_, _, _, _| {})
            .show_ui(ui, |ui| {
                if matches!(kind, Kind::Image | Kind::Slides | Kind::Canvas) && ui.selectable_label(self.zoom.is_none(), tr("Fit")).clicked() {
                    chosen = Some(None);
                }
                for z in [0.5f32, 0.75, 0.9, 1.0, 1.25, 1.5, 2.0] {
                    if ui.selectable_label(self.zoom == Some(z), format!("{}%", (z * 100.0).round())).clicked() {
                        chosen = Some(Some(z));
                    }
                }
            });
        // Chevron drawn with the suite's stroke icon, inset from the right edge.
        let r = combo.response.rect;
        icons.paint(ui.painter(), Rect::from_center_size(Pos2::new(r.right() - 12.0, r.center().y), Vec2::splat(14.0)), Icon::ChevronDown, p.icon);
        let z = self.zoom;
        combo.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("Zoom {}", z.map_or("fit".into(), |z| format!("{}%", (z * 100.0).round())))));
        if let Some(z) = chosen {
            self.zoom = z;
        }
    }

    // ----- canvases -------------------------------------------------------------------

    /// The text editor in place of the page: DOC42's Markup view and text/source files.
    fn source_page(&mut self, ui: &mut Ui, p: &Palette, editor: suite42_app::SourceEditor) {
        use crate::text_views::CodeAction;
        let zoom = self.zoom.unwrap_or(1.0);
        if let Some(selection) = self.app.take_source_selection() {
            self.code_editor.requested = Some(selection);
        }
        let mut out = None;
        let tint = if p.dark { Color32::from_white_alpha(10) } else { Color32::from_black_alpha(10) };
        let frame = Frame::new().fill(p.paper).inner_margin(Margin::symmetric(8, 10)).show(ui, |ui| {
            let scroll = if editor.wrap { egui::ScrollArea::vertical() } else { egui::ScrollArea::both() };
            scroll.auto_shrink([false, false]).show(ui, |ui| {
                out = Some(self.code_editor.show(ui, &mut self.text, self.app.as_ref(), &editor, zoom, p.paper_text, p.muted, tint));
            });
        });
        Self::landmark(ui, frame.response.rect, Role::Document, "Text");
        let Some(out) = out else { return };
        if out.changed {
            self.text_edited = true;
            self.edited_at = Some(Instant::now());
        }
        if out.selection_changed {
            self.app.set_source_selection(self.code_editor.selection);
        }
        let ctx = ui.ctx().clone();
        match out.action {
            Some(CodeAction::Key(key)) => {
                if self.commit_text() {
                    match self.app.source_key(key, self.code_editor.selection) {
                        Ok(Some(selection)) => {
                            self.reload();
                            self.app.take_source_selection();
                            self.code_editor.requested = Some(selection);
                        }
                        Ok(None) => {}
                        Err(e) => self.snack = Some(Snack { text: e, error: true, first_frame_time: None }),
                    }
                }
            }
            Some(CodeAction::Undo) => {
                if self.commit_text() && self.app.can_undo() {
                    self.command(&ctx, UNDO);
                }
            }
            Some(CodeAction::Redo) => {
                if self.commit_text() && self.app.can_redo() {
                    self.command(&ctx, REDO);
                }
            }
            Some(CodeAction::Command(id)) => {
                if self.command_enabled(id) {
                    self.command(&ctx, id);
                }
            }
            None => {
                if out.lost {
                    let _ = self.commit_text(); // A rejected edit stays in the editor.
                }
            }
        }
    }

    /// Read-only pages as printed (DOC42's Pages view): sheets stacked in a scroll area, each page's scene drawn
    /// from its top-left margin corner.
    fn pages_page(&mut self, ui: &mut Ui, p: &Palette, view: suite42_app::PageView) {
        let scale = 96.0 / 72.0 * f32::from(view.zoom_percent.clamp(25, 400)) / 100.0 * self.zoom.unwrap_or(1.0);
        let frame = egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(20.0);
            for page in view.pages.iter() {
                let g = page.geometry;
                let size = Vec2::new(g.width_twips as f32, g.height_twips as f32) / 20.0 * scale;
                let avail = ui.available_width();
                let (outer, _) = ui.allocate_exact_size(Vec2::new(avail.max(size.x + 32.0), size.y + 20.0), Sense::hover());
                let sheet = Rect::from_min_size(Pos2::new(outer.center().x - size.x / 2.0, outer.min.y), size);
                if ui.is_rect_visible(sheet) {
                    ui.painter().add(theme::paper_shadow(p.dark).as_shape(sheet, 0.0));
                    ui.painter().rect_filled(sheet, 0.0, Color32::WHITE);
                    let origin = sheet.min + Vec2::new(g.margin_left_twips as f32, g.margin_top_twips as f32) / 20.0 * scale;
                    scene::paint_at(ui, &mut self.scenes, &page.scene, origin, scale, sheet);
                }
            }
        });
        Self::landmark(ui, frame.inner_rect, Role::Document, "Pages");
    }

    fn page(&mut self, ui: &mut Ui, p: &Palette) {
        if let Some(view) = self.app.page_view() {
            self.pages_page(ui, p, view);
            return;
        }
        if let Some(editor) = self.app.source_editor() {
            self.source_page(ui, p, editor);
            return;
        }
        let zoom = self.zoom.unwrap_or(1.0);
        let readonly = self.app.text_readonly();
        // DOC42's Continuous view: no sheet, the text runs at the window's width with a comfortable margin.
        let continuous = self.app.continuous_layout() == Some(true);
        let mut page_w = 816.0 * zoom;
        let page_h = if continuous { ui.available_height() - 40.0 } else { 1056.0 * zoom };
        let (mut mx, my) = (96.0 * zoom, if continuous { 24.0 } else { 84.0 * zoom });
        let mut changed = false;
        let mut lost = false;
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(20.0);
            let avail = ui.available_width();
            if continuous {
                page_w = (avail - 32.0).max(240.0);
                mx = 48.0f32.min(page_w / 8.0);
            }
            let left = ((avail - page_w) / 2.0).max(16.0);
            ui.horizontal(|ui| {
                ui.add_space(left);
                if readonly && self.app.name() == "PDF42" && !self.app.items().is_empty() {
                    let preview = self.pdf_page.get_or_insert_with(|| crate::pdf_page::Preview::new(ui.ctx().clone(), self.app.pdf_page_source(), [1500, 2000]));
                    let frame = ui.vertical(|ui| preview.show(ui, page_w));
                    Self::landmark(ui, frame.response.rect, Role::Document, "Page");
                    return;
                }
                let frame = ui.vertical(|ui| {
                    // Paper grows with its text; at least one page tall.
                    let top = ui.cursor().min;
                    let paper = ui.painter().add(egui::Shape::Noop);
                    let content = ui.scope_builder(
                        egui::UiBuilder::new().max_rect(Rect::from_min_size(top + Vec2::new(mx, my), Vec2::new(page_w - 2.0 * mx, f32::INFINITY))),
                        |ui| {
                        ui.set_width(page_w - 2.0 * mx);
                        ui.set_min_height(page_h - 2.0 * my);
                        let v = ui.visuals_mut();
                        v.text_cursor.stroke = Stroke::new(1.5, p.paper_text);
                        v.selection.bg_fill = Color32::from_rgb(0xc9, 0xdc, 0xfb);
                        v.override_text_color = Some(p.paper_text);
                        if let Some(blocks) = self.app.markup_blocks() {
                            self.markup_body.show(ui, blocks, self.app.markup_folder(), zoom, p.paper_text);
                        } else if let Some(document) = self.app.document_body() {
                            self.document_body.show(ui, document, zoom, p.paper_text);
                        } else if readonly {
                            ui.add(egui::Label::new(RichText::new(&self.text).size(15.0 * zoom).color(p.paper_text)).wrap());
                        } else {
                            let edit = egui::TextEdit::multiline(&mut self.text)
                                .id_salt("document-text")
                                .frame(egui::Frame::NONE)
                                .font(FontId::proportional(15.0 * zoom))
                                .text_color(p.paper_text)
                                .desired_width(f32::INFINITY)
                                .desired_rows(((page_h - 2.0 * my) / (22.0 * zoom)) as usize)
                                .lock_focus(true);
                            let response = ui.add(edit);
                            response.widget_info(|| WidgetInfo::labeled(Role::MultilineTextInput, true, "Document text"));
                            changed = response.changed();
                            lost = response.lost_focus();
                        }
                    });
                    let bottom = (content.response.rect.bottom() + my).max(top.y + page_h);
                    let rect = Rect::from_min_max(top, Pos2::new(top.x + page_w, bottom));
                    let sheet = if continuous {
                        egui::Shape::rect_filled(rect, 6.0, p.paper)
                    } else {
                        egui::Shape::Vec(vec![theme::paper_shadow(p.dark).as_shape(rect, 0.0).into(), egui::Shape::rect_filled(rect, 0.0, p.paper)])
                    };
                    ui.painter().set(paper, sheet);
                    ui.allocate_rect(rect, Sense::hover());
                    rect
                });
                Self::landmark(ui, frame.inner, Role::Document, if continuous { "Continuous" } else { "Page" });
            });
            ui.add_space(32.0);
        });
        if changed {
            self.text_edited = true;
            self.edited_at = Some(Instant::now());
        }
        if let Some(selection) = self.markup_body.selection() {
            self.app.set_rich_selection(selection);
        }
        if lost || self.document_body.commit_requested() || self.markup_body.commit_requested() {
            let _ = self.commit_text(); // Keep the editor and any rejected draft on screen.
        }
    }

    fn image_canvas(&mut self, ui: &mut Ui, p: &Palette) {
        let ctx = ui.ctx().clone();
        if self.texture.is_none() {
            let Some((w, h, pixels)) = self.app.image() else { return };
            if pixels.len() != (w as usize) * (h as usize) * 4 {
                return;
            }
            let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &pixels);
            self.texture = Some(ctx.load_texture(format!("doc-{}", self.image_stamp), image, Default::default()));
        }
        let Some(texture) = self.texture.as_ref() else { return };
        let size = texture.size_vec2();
        let area = ui.available_size() - Vec2::splat(48.0);
        let scale = match self.zoom {
            None => (area.x / size.x).min(area.y / size.y).min(1.0),
            Some(z) => z,
        };
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            let shown = size * scale;
            let full = Vec2::new(shown.x.max(ui.available_width() - 48.0), shown.y.max(ui.available_height() - 48.0)) + Vec2::splat(48.0);
            let (outer, _) = ui.allocate_exact_size(full, Sense::hover());
            let rect = Rect::from_center_size(outer.center(), shown);
            let shadow = theme::paper_shadow(p.dark).as_shape(rect, 0.0);
            ui.painter().add(shadow);
            ui.painter().image(texture.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            Self::landmark(ui, rect, Role::Image, "Picture");
        });
    }

    /// The app's scene fitted to the window (or at the chosen zoom, scrolled), with pointer and key events in
    /// scene coordinates.
    fn interactive_canvas(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(scene) = self.app.canvas_scene() else { return };
        let size = scene::scene_size(&scene);
        let area = ui.available_size() - Vec2::splat(16.0);
        let fit = (area.x / size.x).min(area.y / size.y).max(0.1);
        let scale = self.zoom.unwrap_or(fit);
        let mut events = Vec::new();
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            let shown = size * scale;
            let full = Vec2::new(shown.x.max(ui.available_width()), shown.y.max(ui.available_height()));
            let (outer, response) = ui.allocate_exact_size(full, Sense::click_and_drag());
            let rect = Rect::from_center_size(outer.center(), shown);
            ui.painter().add(theme::paper_shadow(p.dark).as_shape(rect, 0.0));
            scene::paint(ui, &mut self.scenes, &scene, rect);
            Self::landmark(ui, rect, Role::Document, "Label canvas");
            let point = |pos: Pos2| suite42_app::Point { x: f64::from((pos.x - rect.min.x) / scale), y: f64::from((pos.y - rect.min.y) / scale) };
            let (pressed, released, position, moved) = ui.input(|i| {
                (i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.interact_pos(), i.pointer.delta() != Vec2::ZERO)
            });
            if let Some(pos) = position {
                if pressed && response.hovered() && rect.contains(pos) {
                    self.canvas_pressed = true;
                    events.push(suite42_app::CanvasEvent::PointerDown(point(pos)));
                }
                if response.double_clicked() && rect.contains(pos) {
                    events.push(suite42_app::CanvasEvent::DoubleClick(point(pos)));
                }
                if self.canvas_pressed && moved && !pressed {
                    events.push(suite42_app::CanvasEvent::PointerMove(point(pos)));
                }
                if self.canvas_pressed && released {
                    self.canvas_pressed = false;
                    events.push(suite42_app::CanvasEvent::PointerUp(point(pos)));
                }
            } else if self.canvas_pressed && released {
                self.canvas_pressed = false;
                events.push(suite42_app::CanvasEvent::Cancel);
            }
            let typing = ui.ctx().memory(|m| m.focused().is_some()) && ui.ctx().egui_wants_keyboard_input();
            if response.hovered() && !typing {
                // Windows virtual-key codes, as the Win32 host sends them.
                for (key, code) in [(Key::Delete, 0x2e), (Key::ArrowLeft, 0x25), (Key::ArrowUp, 0x26), (Key::ArrowRight, 0x27), (Key::ArrowDown, 0x28), (Key::Escape, 0x1b)] {
                    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                        events.push(suite42_app::CanvasEvent::Key { code, modifiers: 0 });
                    }
                }
            }
        });
        for event in events {
            if let Err(error) = self.app.canvas_event(event) {
                self.snack = Some(Snack { text: error, error: true, first_frame_time: None });
            }
        }
    }

    fn slide_canvas(&mut self, ui: &mut Ui, p: &Palette) {
        let notes_h = 120.0;
        let full = ui.available_rect_before_wrap();
        let canvas = Rect::from_min_max(full.min, Pos2::new(full.max.x, full.max.y - notes_h));
        if let Some(scene) = self.app.canvas_scene() {
            let size = scene::scene_size(&scene);
            let area = canvas.shrink2(Vec2::new(32.0, 20.0));
            let fit = (area.width() / size.x).min(area.height() / size.y);
            let scale = self.zoom.unwrap_or(fit);
            let rect = Rect::from_center_size(area.center(), size * scale);
            ui.painter().add(theme::paper_shadow(p.dark).as_shape(rect, 0.0));
            ui.painter().rect_filled(rect, 0.0, p.paper);
            scene::paint(ui, &mut self.scenes, &scene, rect);
            Self::landmark(ui, rect, Role::Document, "Slide");
        }
        // Slide text below the slide: first line is the title, the rest the body.
        let notes = Rect::from_min_max(Pos2::new(full.min.x, full.max.y - notes_h), full.max);
        ui.painter().rect_filled(notes, 0.0, if p.dark { p.surface } else { Color32::WHITE });
        ui.painter().hline(notes.x_range(), notes.top(), Stroke::new(1.0, p.line));
        let mut changed = false;
        let mut lost = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(notes.shrink2(Vec2::new(32.0, 12.0))), |ui| {
            ui.label(RichText::new(tr("Slide text — first line is the title")).size(12.0).color(p.muted));
            egui::ScrollArea::vertical().show(ui, |ui| {
                let response = ui.add(
                    egui::TextEdit::multiline(&mut self.text)
                        .id_salt("slide-text")
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .desired_rows(3)
                        .text_color(p.text),
                );
                response.widget_info(|| WidgetInfo::labeled(Role::MultilineTextInput, true, "Slide text"));
                changed = response.changed();
                lost = response.lost_focus();
            });
        });
        if changed {
            self.text_edited = true;
            self.edited_at = Some(Instant::now());
        }
        if lost && self.commit_text() {
            self.reload();
        }
    }

    fn slide_strip(&mut self, root: &mut Ui, p: &Palette) {
        let items = self.app.items();
        let selected = self.app.selected();
        let mut clicked = None;
        let panel = egui::Panel::left("slides")
            .exact_size(212.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 0, right: 12, top: 8, bottom: 8 }))
            .show(root, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 14.0;
                    for (i, item) in items.iter().enumerate().take(2000) {
                        let (row, response) = ui.allocate_exact_size(Vec2::new(200.0, 92.0), Sense::click());
                        let number = Pos2::new(row.left() + 22.0, row.top() + 2.0);
                        ui.painter().text(number, Align2::RIGHT_TOP, (i + 1).to_string(), FontId::proportional(12.0), p.muted);
                        let card = Rect::from_min_size(Pos2::new(row.left() + 30.0, row.top()), Vec2::new(164.0, 92.0));
                        let ring = if i == selected { Stroke::new(2.0, self.info.accent) } else { Stroke::new(1.0, if p.dark { p.line } else { Color32::from_rgb(0xda, 0xdc, 0xe0) }) };
                        ui.painter().rect_filled(card, 6.0, p.paper);
                        let preview = (card.is_positive() && ui.is_rect_visible(card)).then(|| self.app.presenter_preview(i)).flatten();
                        match preview {
                            Some(scene) => {
                                let size = scene::scene_size(&scene);
                                let s = (card.width() / size.x).min(card.height() / size.y);
                                let inner = Rect::from_center_size(card.center(), size * s);
                                let clip = ui.new_child(egui::UiBuilder::new().max_rect(card));
                                scene::paint(&clip, &mut self.scenes, &scene, inner);
                            }
                            None => {
                                let title = item.split_once(": ").map_or(item.as_str(), |(_, t)| t);
                                ui.painter().text(card.left_top() + Vec2::new(12.0, 10.0), Align2::LEFT_TOP, title, theme::semibold(9.0), p.paper_text);
                            }
                        }
                        ui.painter().rect_stroke(card, 6.0, ring, StrokeKind::Outside);
                        let label = format!("{} {}", tr("Slide"), i + 1);
                        response.widget_info(|| {
                            let mut info = WidgetInfo::labeled(Role::Button, true, &label);
                            info.selected = Some(i == selected);
                            info
                        });
                        if response.clicked() {
                            clicked = Some(i);
                        }
                    }
                });
            });
        let r = panel.response.rect;
        root.painter().vline(r.right(), r.y_range(), Stroke::new(1.0, p.line));
        Self::landmark(root, r, Role::List, "Slides");
        if let Some(i) = clicked {
            if !self.commit_text() { return; }
            self.app.select(i);
            self.reload();
        }
    }

    fn page_strip(&mut self, root: &mut Ui, p: &Palette) {
        let items = self.app.items();
        if items.is_empty() {
            return;
        }
        let selected = self.app.selected();
        let mut clicked = None;
        let panel = egui::Panel::left("pages")
            .exact_size(180.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 12, right: 12, top: 16, bottom: 12 }))
            .show(root, |ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                let mut source = None;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 150.0, items.len(), |ui, visible| {
                    self.pdf_thumbnails.retain(|i,_| *i >= visible.start.saturating_sub(4) && *i < visible.end.saturating_add(4));
                    for i in visible {
                        let item = &items[i];
                        let preview = self.pdf_thumbnails.entry(i).or_insert_with(|| {
                            let snapshot = source.get_or_insert_with(|| self.app.pdf_page_source()).clone();
                            crate::pdf_page::Preview::new(ui.ctx().clone(), snapshot.map(|s| s.map(|(bytes,_)| (bytes,i))), [192,248])
                        });
                        let (row, response) = ui.allocate_exact_size(Vec2::new(156.0, 150.0), Sense::click());
                        let center = Pos2::new(row.center().x, row.top() + 64.0);
                        let bounds = Vec2::new(132.0, 124.0);
                        let texture = preview.texture(ui);
                        let size = texture.map(|t| {
                            let size = t.size_vec2();
                            size * (bounds.x / size.x).min(bounds.y / size.y)
                        }).unwrap_or(Vec2::new(96.0,124.0));
                        let card = Rect::from_center_size(center,size);
                        ui.painter().add(theme::paper_shadow(p.dark).as_shape(card, 0.0));
                        ui.painter().rect_filled(card, 0.0, p.paper);
                        if let Some(texture) = texture {
                            ui.painter().image(texture.id(), card, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0,1.0)), Color32::WHITE);
                        }
                        if i == selected {
                            ui.painter().rect_stroke(card.expand(3.0), 4.0, Stroke::new(2.0, self.info.accent), StrokeKind::Outside);
                        }
                        let label = item.split(" — ").next().unwrap_or(item).to_string();
                        ui.painter().text(Pos2::new(row.center().x, row.bottom() - 10.0), Align2::CENTER_CENTER, &label, FontId::proportional(12.0), if i == selected { p.text } else { p.muted });
                        let name = label.clone();
                        response.widget_info(|| {
                            let mut info = WidgetInfo::labeled(Role::Button, true, &name);
                            info.selected = Some(i == selected);
                            info
                        });
                        if response.on_hover_text(item).clicked() {
                            clicked = Some(i);
                        }
                    }
                });
            });
        let r = panel.response.rect;
        root.painter().vline(r.right(), r.y_range(), Stroke::new(1.0, p.line));
        Self::landmark(root, r, Role::List, "Pages");
        if let Some(i) = clicked {
            if !self.commit_text() { return; }
            self.app.select(i);
            let thumbnails = std::mem::take(&mut self.pdf_thumbnails);
            self.reload();
            self.pdf_thumbnails = thumbnails;
        }
    }

    fn item_list(&mut self, root: &mut Ui, p: &Palette) {
        if !self.app.list_visible() {
            return;
        }
        let items = self.app.items();
        let selected = self.app.selected();
        let mut clicked = None;
        let panel = egui::Panel::left("items")
            .default_size(220.0)
            .resizable(true)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.bg).inner_margin(Margin::symmetric(8, 8)))
            .show(root, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    theme::flat(ui);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (i, item) in items.iter().enumerate().take(5000) {
                        let on = i == selected;
                        let text = RichText::new(item).color(if on { p.toggled_text } else { p.text });
                        let button = egui::Button::new(text).fill(if on { p.toggled } else { Color32::TRANSPARENT }).corner_radius(16).min_size(Vec2::new(ui.available_width(), 32.0)).truncate();
                        if ui.add(button).clicked() {
                            clicked = Some(i);
                        }
                    }
                });
            });
        let r = panel.response.rect;
        root.painter().vline(r.right(), r.y_range(), Stroke::new(1.0, p.line));
        Self::landmark(root, r, Role::List, "Side list");
        if let Some(i) = clicked {
            if !self.commit_text() { return; }
            self.app.select(i);
            self.reload();
        }
    }

    // ----- spreadsheet ----------------------------------------------------------------

    fn formula_bar(&mut self, root: &mut Ui, p: &Palette) {
        let cell = self.app.selected_cell();
        let readonly = self.app.text_readonly();
        egui::Panel::top("formula")
            .exact_size(31.0)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.grid_cell))
            .show(root, |ui| {
                let rect = ui.max_rect();
                ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, p.grid_line));
                ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, p.grid_line));
                let name_box = Rect::from_min_size(rect.min, Vec2::new(84.0, rect.height()));
                let fx = Rect::from_min_size(Pos2::new(name_box.right(), rect.top()), Vec2::new(44.0, rect.height()));
                ui.painter().vline(name_box.right(), rect.y_range(), Stroke::new(1.0, p.grid_line));
                ui.painter().vline(fx.right(), rect.y_range(), Stroke::new(1.0, p.grid_line));
                let reference = cell.map(|(r, c)| format!("{}{}", column_name(c), r + 1)).unwrap_or_default();
                ui.painter().text(Pos2::new(name_box.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, &reference, FontId::proportional(13.0), p.text);
                Self::landmark(ui, name_box, Role::Label, &format!("Cell {reference}"));
                ui.painter().text(fx.center(), Align2::CENTER_CENTER, "fx", FontId::proportional(14.0), p.muted);
                let edit_rect = Rect::from_min_max(Pos2::new(fx.right() + 10.0, rect.top() + 4.0), Pos2::new(rect.right() - 8.0, rect.bottom() - 4.0));
                let mut commit = false;
                ui.scope_builder(egui::UiBuilder::new().max_rect(edit_rect), |ui| {
                    let response = ui.add_enabled(
                        !readonly,
                        egui::TextEdit::singleline(&mut self.text)
                            .id_salt("formula")
                            .frame(egui::Frame::NONE)
                            .font(FontId::monospace(13.0))
                            .desired_width(f32::INFINITY),
                    );
                    response.widget_info(|| WidgetInfo::labeled(Role::TextInput, !readonly, "Formula bar"));
                    if response.changed() {
                        self.text_edited = true;
                    }
                    if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        commit = true;
                    }
                });
                if commit && self.text_edited && self.commit_text() {
                    self.reload();
                }
            });
    }

    fn grid(&mut self, ui: &mut Ui, p: &Palette) {
        let zoom = self.zoom.unwrap_or(1.0);
        let sparse = self.app.sparse_table();
        let dense = if sparse.is_none() { table_rows(self.app.as_ref(), 5000, 200) } else { None };
        let (data_rows, data_cols) = match (&sparse, &dense) {
            (Some(s), _) => (s.len(), s.columns()),
            (None, Some(d)) => (d.len(), d.iter().map(Vec::len).max().unwrap_or(0)),
            _ => (0, 0),
        };
        let rows = (data_rows + 50).max(100).min(100_000);
        let cols = (data_cols + 4).max(26).min(702);
        let cell = |r: usize, c: usize| -> &str {
            match (&sparse, &dense) {
                (Some(s), _) if r < s.len() && c < s.columns() => s.cell(r, c),
                (None, Some(d)) => d.get(r).and_then(|row| row.get(c)).map_or("", String::as_str),
                _ => "",
            }
        };
        let custom = self.app.uses_custom_grid();
        let widths: Vec<f32> = (0..cols)
            .map(|c| if custom { f32::from(self.app.grid_column_width(c)) } else { 100.0 } * zoom)
            .collect();
        let row_h = 24.0 * zoom;
        let head_w = 46.0;
        let selected = self.app.selected_cell();
        let range = self.app.grid_selection();
        let mut click: Option<(usize, usize, bool)> = None;
        let total_w = head_w + widths.iter().sum::<f32>();
        let font = FontId::proportional(13.0 * zoom);
        let line = Stroke::new(1.0, p.grid_line);
        let area = egui::ScrollArea::both().auto_shrink([false, false]).show_viewport(ui, |ui, viewport| {
            let (rect, response) = ui.allocate_exact_size(Vec2::new(total_w, row_h * (rows + 1) as f32), Sense::click());
            let origin = rect.min;
            let painter = ui.painter();
            let first_row = ((viewport.min.y / row_h).floor() as usize).saturating_sub(1).min(rows);
            let last_row = (((viewport.max.y / row_h).ceil() as usize) + 1).min(rows);
            // Column x positions.
            let mut xs = Vec::with_capacity(cols + 1);
            let mut x = head_w;
            for w in &widths {
                xs.push(x);
                x += w;
            }
            xs.push(x);
            let first_col = xs[1..].partition_point(|right| *right <= viewport.min.x);
            let last_col = xs.iter().position(|x| *x > viewport.max.x).unwrap_or(cols).min(cols);
            let in_range = |r: usize, c: usize| range.is_some_and(|g| r >= g.top && r <= g.bottom && c >= g.left && c <= g.right);
            for r in first_row..last_row {
                let y = origin.y + row_h * (r + 1) as f32;
                for c in (first_col..last_col).filter(|&c| widths[c] > 0.0) {
                    let cell_rect = Rect::from_min_max(Pos2::new(origin.x + xs[c], y), Pos2::new(origin.x + xs[c + 1], y + row_h));
                    if in_range(r, c) && range.is_some_and(|g| g.top != g.bottom || g.left != g.right) {
                        painter.rect_filled(cell_rect, 0.0, p.select_soft.gamma_multiply(0.6));
                    }
                    let value = cell(r, c);
                    if !value.is_empty() {
                        let numeric = value.trim().replace([' ', '\u{a0}'], "").parse::<f64>().is_ok();
                        let clip = painter.with_clip_rect(cell_rect.shrink(1.0).intersect(painter.clip_rect()));
                        let (pos, align) = if numeric {
                            (Pos2::new(cell_rect.right() - 6.0, cell_rect.center().y), Align2::RIGHT_CENTER)
                        } else {
                            (Pos2::new(cell_rect.left() + 6.0, cell_rect.center().y), Align2::LEFT_CENTER)
                        };
                        clip.text(pos, align, value, font.clone(), p.text);
                    }
                    painter.vline(cell_rect.right(), cell_rect.y_range(), line);
                }
                painter.hline(origin.x + head_w..=origin.x + xs[last_col], y + row_h, line);
            }
            // Column headers, row headers and corner stay visible while scrolling.
            let top = viewport.min.y.max(0.0) + origin.y;
            for c in (first_col..last_col).filter(|&c| widths[c] > 0.0) {
                let head = Rect::from_min_max(Pos2::new(origin.x + xs[c], top), Pos2::new(origin.x + xs[c + 1], top + row_h));
                let on = selected.is_some_and(|(_, sc)| sc == c) || in_range(usize::MAX, c) && false;
                painter.rect_filled(head, 0.0, if on { p.select_soft } else { p.grid_head });
                painter.vline(head.right(), head.y_range(), line);
                painter.hline(head.x_range(), head.bottom(), line);
                let f = if on { theme::semibold(13.0 * zoom) } else { font.clone() };
                painter.text(head.center(), Align2::CENTER_CENTER, column_name(c), f, p.icon);
            }
            let left = viewport.min.x.max(0.0) + origin.x;
            for r in first_row..last_row {
                let y = origin.y + row_h * (r + 1) as f32;
                let head = Rect::from_min_size(Pos2::new(left, y), Vec2::new(head_w, row_h));
                if head.bottom() <= top + row_h {
                    continue;
                }
                let on = selected.is_some_and(|(sr, _)| sr == r);
                painter.rect_filled(head, 0.0, if on { p.select_soft } else { p.grid_head });
                painter.vline(head.right(), head.y_range(), line);
                painter.hline(head.x_range(), head.bottom(), line);
                let f = if on { theme::semibold(12.0 * zoom) } else { FontId::proportional(12.0 * zoom) };
                painter.text(head.center(), Align2::CENTER_CENTER, self.app.grid_row_label(r), f, p.icon);
            }
            let corner = Rect::from_min_size(Pos2::new(left, top), Vec2::new(head_w, row_h));
            painter.rect_filled(corner, 0.0, p.grid_head);
            painter.vline(corner.right(), corner.y_range(), line);
            painter.hline(corner.x_range(), corner.bottom(), line);
            // Focused cell.
            if let Some((r, c)) = selected.filter(|(r, c)| *r < rows && *c < cols && widths[*c] > 0.0) {
                let y = origin.y + row_h * (r + 1) as f32;
                let focus = Rect::from_min_max(Pos2::new(origin.x + xs[c], y), Pos2::new(origin.x + xs[c + 1], y + row_h));
                if focus.top() >= top + row_h - 1.0 && focus.left() >= left + head_w - 1.0 {
                    painter.rect_stroke(focus, 0.0, Stroke::new(2.0, p.select), StrokeKind::Inside);
                }
            }
            if response.clicked() {
                if let Some(pos) = response.interact_pointer_pos() {
                    let local = pos - origin;
                    let r = (local.y / row_h).floor() as usize;
                    if r >= 1 && local.x >= head_w {
                        if let Some(c) = xs.windows(2).position(|w| local.x >= w[0] && local.x < w[1]) {
                            let shift = ui.input(|i| i.modifiers.shift);
                            click = Some((r - 1, c, shift));
                        }
                    }
                }
            }
            rect
        });
        Self::landmark(ui, area.inner_rect, Role::Grid, "Cells");
        if let Some((r, c, shift)) = click {
            if !self.commit_text() { return; }
            match (shift, selected) {
                (true, Some((sr, sc))) => self.app.select_grid_range_with_focus(
                    suite42_app::GridRange { top: sr.min(r), left: sc.min(c), bottom: sr.max(r), right: sc.max(c) },
                    (sr, sc),
                ),
                _ => self.app.select_cell(r, c),
            }
            self.reload();
        }
    }

    fn sheet_tabs(&mut self, root: &mut Ui, p: &Palette) {
        let sheets = self.app.grid_sheets();
        let add = self.app_commands().into_iter().find(|c| c.2.replace('&', "").eq_ignore_ascii_case("Add sheet")).map(|c| c.1);
        let status = self.app.status();
        let ctx = root.ctx().clone();
        let mut select = None;
        let panel = egui::Panel::bottom("sheets")
            .exact_size(SHEET_TABS_HEIGHT)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.bg).inner_margin(Margin::symmetric(8, 0)))
            .show(root, |ui| {
                let r = ui.max_rect();
                ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, p.grid_line));
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    theme::flat(ui);
                    if let Some(id) = add {
                        if self.icon_button(ui, Icon::Plus, &tr("Add sheet"), self.command_enabled(id), false, p).clicked() {
                            self.command(&ctx, id);
                        }
                    }
                    if let Some((names, current)) = &sheets {
                        let all = egui::containers::menu::MenuButton::from_button(egui::Button::image(self.icons.image(Icon::List, 18.0).tint(p.icon))).ui(ui, |ui| {
                            for (i, name) in names.iter().enumerate() {
                                if self.menu_item(ui, None, name, None, true, i == *current).clicked() {
                                    select = Some(i);
                                    ui.close();
                                }
                            }
                        });
                        all.0.widget_info(|| WidgetInfo::labeled(Role::Button, true, "All sheets"));
                        ui.add_space(8.0);
                        for (i, name) in names.iter().enumerate() {
                            let on = i == *current;
                            let font = if on { theme::semibold(14.0) } else { FontId::proportional(14.0) };
                            let galley = ui.painter().layout_no_wrap(name.clone(), font, p.text);
                            let (rect, response) = ui.allocate_exact_size(Vec2::new(galley.size().x + 28.0, 32.0), Sense::click());
                            let (fill, color) = if on {
                                (if p.dark { p.select_soft } else { Color32::from_rgb(0xe3, 0xec, 0xfb) }, if p.dark { p.select } else { Color32::from_rgb(0x0b, 0x57, 0xd0) })
                            } else if response.hovered() {
                                (p.hover, p.icon)
                            } else {
                                (Color32::TRANSPARENT, p.icon)
                            };
                            ui.painter().rect_filled(rect, CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, fill);
                            ui.painter().text(rect.center(), Align2::CENTER_CENTER, name, if on { theme::semibold(14.0) } else { FontId::proportional(14.0) }, color);
                            let label = name.clone();
                            response.widget_info(|| {
                                let mut info = WidgetInfo::labeled(Role::Tab, true, &label);
                                info.selected = Some(on);
                                info
                            });
                            if response.clicked() {
                                select = Some(i);
                            }
                        }
                    }
                    if !status.is_empty() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(8.0);
                            let chip = Frame::new().stroke(Stroke::new(1.0, p.separator)).corner_radius(4).inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
                                ui.label(RichText::new(&status).size(13.0).color(p.icon));
                            });
                            Self::landmark(ui, chip.response.rect, Role::Status, "Workbook status");
                        });
                    }
                });
            });
        Self::landmark(root, panel.response.rect, Role::TabList, "Sheets");
        if let Some(i) = select {
            if !self.commit_text() { return; }
            self.app.select_grid_sheet(i);
            self.reload();
        }
    }

    // ----- overlays -------------------------------------------------------------------

    /// Height of a bar along the window's bottom edge (the sheet tabs) that floating chips must clear.
    fn bottom_bar(&self) -> f32 {
        if !self.home && matches!(self.kind(), Kind::Table) {
            SHEET_TABS_HEIGHT
        } else if self.has_status_bar() {
            STATUS_BAR_HEIGHT
        } else {
            0.0
        }
    }

    /// The editor frame's status bar: shown when there is a status to read, view buttons or a zoom control for it
    /// (spreadsheets report in the sheet-tab bar instead).
    pub(crate) fn has_status_bar(&self) -> bool {
        !self.home
            && !matches!(self.kind(), Kind::Table)
            && (self.app.status_bar_zoom() || self.app.view_switch().is_some() || self.status_summary().is_some())
    }

    /// Icon and accessible label of a status-bar view button: the view's title and its shortcut ("Pages Ctrl+1").
    pub(crate) fn view_button(&self, id: u16, title: &str) -> (Icon, String) {
        let icon = match title {
            "Pages" => Icon::Page,
            "Continuous" => Icon::AlignLeft,
            "Text" => Icon::Code,
            _ => Icon::Command,
        };
        let shortcut = self.app_commands().into_iter().find(|c| c.1 == id).and_then(|c| c.3);
        let label = match shortcut {
            Some(shortcut) => format!("{} {shortcut}", tr(title)),
            None => tr(title),
        };
        (icon, label)
    }

    /// The status bar along the window's bottom edge, as on the Mac, Windows and the web: the document's status
    /// (its format first) on the left; on the right the view buttons (DOC42: Pages | Continuous | Text, only the
    /// views the file has) and then, for apps that keep it there, the zoom control.
    fn status_bar(&mut self, root: &mut Ui, ctx: &egui::Context, kind: Kind, p: &Palette) {
        let switch = self.app.view_switch();
        let summary = self.status_summary();
        let zoom = self.app.status_bar_zoom();
        let buttons: Vec<(u16, Icon, String, bool)> = switch
            .iter()
            .flat_map(|(views, selected)| {
                views.iter().enumerate().map(move |(i, (id, title))| (*id, title, i == *selected))
            })
            .map(|(id, title, on)| {
                let (icon, label) = self.view_button(id, title);
                (id, icon, label, on)
            })
            .collect();
        let mut chosen = None;
        let panel = egui::Panel::bottom("status")
            .exact_size(STATUS_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 16, right: 12, top: 0, bottom: 0 }))
            .show(root, |ui| {
                let r = ui.max_rect();
                ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, p.separator));
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let right = if zoom { 92.0 } else { 0.0 } + buttons.len() as f32 * 30.0 + 16.0;
                    if let Some(summary) = &summary {
                        let width = (ui.available_width() - right).max(40.0);
                        let text = ui
                            .scope(|ui| {
                                ui.set_max_width(width);
                                ui.add(egui::Label::new(RichText::new(summary).size(12.0).color(p.icon)).truncate())
                            })
                            .inner;
                        Self::landmark(ui, text.rect, Role::Status, "Document status");
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if zoom {
                            self.zoom_combo(ui, kind, p);
                            ui.add_space(6.0);
                        }
                        if !buttons.is_empty() {
                            let group = ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                theme::flat(ui);
                                // This row runs right to left: the last view is placed first.
                                for (id, icon, label, on) in buttons.iter().rev() {
                                    if self.icon_button(ui, *icon, label, true, *on, p).clicked() && !on {
                                        chosen = Some(*id);
                                    }
                                }
                            });
                            Self::landmark(ui, group.response.rect, Role::RadioGroup, "View");
                        }
                    });
                });
            });
        Self::landmark(root, panel.response.rect, Role::Footer, "Status bar");
        if let Some(id) = chosen {
            self.command(ctx, id);
        }
    }

    fn overlays(&mut self, ctx: &egui::Context, p: &Palette) {
        if let Some(mut dialog) = self.files.take() {
            match dialog.show(ctx, &self.icons, p) {
                Outcome::None => self.files = Some(dialog),
                Outcome::Cancel => self.pending_document = None,
                Outcome::Chosen(path, expected) => {
                    if let Some(error) = self.file_chosen(dialog.purpose.clone(), path, expected.as_ref()) {
                        dialog.error = Some(error);
                        self.files = Some(dialog);
                    }
                }
            }
        } else if self.save_conflict {
            let modal = egui::Modal::new(egui::Id::unique("off42-file-changed")).show(ctx, |ui| {
                ui.label(tr("The file has changed on disk."));
                if let Some(path) = &self.path { ui.label(path.display().to_string()); }
                ui.horizontal(|ui| {
                    if ui.button(tr("Cancel")).clicked() {
                        self.save_conflict = false;
                        self.pending_document = None;
                    }
                    if primary_button(ui, &tr("Save Copy…"), p).clicked() {
                        self.save_conflict = false;
                        let ext = self.default_save_extension();
                        let name = format!("{} ({}).{ext}", self.stem(), tr("Copy"));
                        self.choose_save(ext);
                        if let Some(dialog) = &mut self.files { dialog.name = name; }
                    }
                });
            });
            if modal.should_close() && self.save_conflict {
                self.save_conflict = false;
                self.pending_document = None;
            }
        } else if self.pending_document.is_some() {
            let modal = egui::Modal::new(egui::Id::unique("off42-unsaved")).show(ctx, |ui| {
                let name = self.path.as_deref().map(display_name).unwrap_or_else(|| tr("Untitled"));
                let question = tr("Save changes to “%@”?").replace("%@", &name);
                ui.label(RichText::new(question).font(theme::semibold(18.0)));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button(tr("Cancel")).clicked() {
                        self.pending_document = None;
                    }
                    if ui.button(tr("Don't Save")).clicked() {
                        if let Some(action) = self.pending_document.take() {
                            self.perform_document_action(action);
                        }
                    }
                    if primary_button(ui, &tr("Save"), p).clicked() {
                        self.save();
                    }
                });
            });
            if modal.should_close() && self.files.is_none() {
                self.pending_document = None;
            }
        }
        if let Some(job) = self.print.take() {
            self.print_dialog(ctx, job, p);
        }
        if let Some(form) = self.input.take() {
            self.input_form(ctx, form, p);
        }
        if let Some(dialog) = self.dialog.take() {
            self.dialog_ui(ctx, dialog, p);
        }
        if self.about {
            let modal = egui::Modal::new(egui::Id::unique("off42-about")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                    icons::paint_logo(ui.painter(), rect, self.info.logo, self.info.accent);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(format!("{} — {}", self.app.name(), tr(self.info.title))).font(theme::semibold(18.0)));
                        ui.label(RichText::new(format!("off42 {} · {}", env!("CARGO_PKG_VERSION"), tr("Linux preview"))).color(p.muted));
                    });
                });
                ui.add_space(12.0);
                ui.label(RichText::new(tr("Documents are processed on this computer. Interface font: Inter (SIL Open Font License).")).color(p.muted));
                if let Some((name, email)) = suite42_app::desktop_developer(self.app.name()) {
                    ui.add_space(8.0);
                    ui.label(format!("{} · {name}", tr("Author")));
                    ui.add(egui::Label::new(email).selectable(true));
                }
                ui.add_space(16.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| primary_button(ui, &tr("Close"), p).clicked()).inner
            });
            if modal.inner || modal.should_close() {
                self.about = false;
            }
        }
        if let Some(snack) = &mut self.snack {
            let life = if snack.error { 10.0 } else { 6.0 };
            // File loading and the first layout can take longer than the message's lifetime.
            let frame_time = ctx.input(|input| input.time);
            let first_frame = *snack.first_frame_time.get_or_insert(frame_time);
            if frame_time - first_frame > life {
                self.snack = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
        if let Some(snack) = &self.snack {
            let mut close = false;
            let text = snack.text.clone();
            let error = snack.error;
            let screen = ctx.content_rect();
            egui::Area::new(egui::Id::unique("off42-snackbar"))
                .order(egui::Order::Tooltip)
                .anchor(Align2::LEFT_BOTTOM, Vec2::new(24.0, -24.0 - self.bottom_bar()))
                .show(ctx, |ui| {
                    let frame = Frame::new()
                        .fill(p.snack)
                        .corner_radius(6)
                        .inner_margin(Margin { left: 16, right: 8, top: 8, bottom: 8 })
                        .shadow(egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(64) })
                        .show(ui, |ui| {
                            ui.set_max_width((screen.width() - 96.0).min(560.0));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 16.0;
                                let color = if error { theme::mix(p.snack_text, Color32::from_rgb(0xf2, 0x8b, 0x82), 0.6) } else { p.snack_text };
                                ui.add(egui::Label::new(RichText::new(&text).color(color)).wrap());
                                theme::flat(ui);
                                let dismiss = ui.add(egui::Button::new(RichText::new(tr("Dismiss")).font(theme::semibold(14.0)).color(p.snack_action)));
                                close = dismiss.clicked();
                            });
                        });
                    Self::landmark(ui, frame.response.rect, Role::Status, "Notification");
                });
            if close {
                self.snack = None;
            }
        }
    }

    fn input_form(&mut self, ctx: &egui::Context, mut form: InputForm, p: &Palette) {
        let mut result: Option<bool> = None;
        let modal = egui::Modal::new(egui::Id::unique(("off42-input", form.id))).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(RichText::new(&form.title).font(theme::semibold(18.0)));
            ui.add_space(12.0);
            for (i, (label, value)) in form.fields.iter_mut().enumerate() {
                let caption = ui.label(RichText::new(label.as_str()).color(p.muted));
                if let Some((_, choices)) = form.choices.iter().find(|(f, _)| *f == i) {
                    egui::ComboBox::from_id_salt(("choice", i))
                        .selected_text(tr(value))
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for choice in choices {
                                ui.selectable_value(value, choice.clone(), tr(choice));
                            }
                        });
                } else if form.multiline.contains(&i) {
                    ui.add(egui::TextEdit::multiline(value).desired_width(f32::INFINITY).desired_rows(5)).labelled_by(caption.id);
                } else {
                    ui.add(egui::TextEdit::singleline(value).password(form.password && i == 0).desired_width(f32::INFINITY)).labelled_by(caption.id);
                }
                ui.add_space(6.0);
            }
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary_button(ui, &tr("OK"), p).clicked() {
                    result = Some(true);
                }
                if ui.add(egui::Button::new(tr("Cancel")).corner_radius(16).min_size(Vec2::new(88.0, 32.0))).clicked() {
                    result = Some(false);
                }
            });
        });
        if modal.should_close() && result.is_none() {
            result = Some(false);
        }
        match result {
            None => self.input = Some(form),
            Some(false) => {}
            Some(true) => {
                if !self.commit_text() { return; }
                let values: Vec<String> = form.fields.iter().map(|(_, v)| v.clone()).collect();
                if form.file_action {
                    self.choose_file_action(form.id, Some(values));
                } else {
                    let result = self.app.input_action(form.id, &values);
                    self.report(result, tr("Done"));
                }
            }
        }
    }

    /// Print: printer (CUPS), copies and pages, then the PDF goes to `lp`.
    fn print_dialog(&mut self, ctx: &egui::Context, mut job: crate::print::PdfPrint, p: &Palette) {
        let mut close = false;
        let mut print = false;
        let modal = egui::Modal::new(egui::Id::unique("off42-print")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new(tr("Print")).font(theme::semibold(18.0)));
            ui.add_space(12.0);
            egui::Grid::new("off42-print-grid").num_columns(2).spacing(Vec2::new(12.0, 10.0)).show(ui, |ui| {
                ui.label(tr("Printer"));
                if job.printers.is_empty() {
                    ui.label(RichText::new(tr("No printers found. Add a printer in the system settings (CUPS).")).color(p.muted));
                } else {
                    let current = job.printers[job.printer.min(job.printers.len() - 1)].clone();
                    let combo = egui::ComboBox::from_id_salt("off42-print-printer").selected_text(current.clone()).show_ui(ui, |ui| {
                        for (i, name) in job.printers.iter().enumerate() {
                            ui.selectable_value(&mut job.printer, i, name);
                        }
                    });
                    combo.response.widget_info(|| {
                        let mut info = WidgetInfo::labeled(Role::ComboBox, true, "Printer");
                        info.current_text_value = Some(current.clone());
                        info
                    });
                }
                ui.end_row();
                ui.label(tr("Copies"));
                let copies = ui.add(egui::DragValue::new(&mut job.copies).range(1..=999));
                copies.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, "Copies"));
                ui.end_row();
                ui.label(tr("Pages"));
                ui.vertical(|ui| {
                    let all = job.range.is_none();
                    if ui.radio(all, format!("{} ({})", tr("All"), job.pages)).clicked() {
                        job.range = None;
                    }
                    ui.horizontal(|ui| {
                        if ui.radio(!all, tr("From")).clicked() && all {
                            job.range = Some((1, job.pages));
                        }
                        let (mut first, mut last) = job.range.unwrap_or((1, job.pages));
                        let pages = job.pages;
                        let a = ui.add_enabled(!all, egui::DragValue::new(&mut first).range(1..=pages));
                        a.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, "First page"));
                        ui.label(tr("to"));
                        let b = ui.add_enabled(!all, egui::DragValue::new(&mut last).range(1..=pages));
                        b.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, "Last page"));
                        if !all {
                            job.range = Some((first, last.max(first)));
                        }
                    });
                });
                ui.end_row();
            });
            if let Some(error) = &job.error {
                ui.add_space(8.0);
                ui.label(RichText::new(error).color(Color32::from_rgb(0xd9, 0x30, 0x25)));
            }
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let enabled = !job.printers.is_empty();
                let button = ui.add_enabled(enabled, egui::Button::new(RichText::new(tr("Print")).color(Color32::WHITE)).fill(self.info.accent));
                button.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, "Print"));
                if button.clicked() {
                    print = true;
                }
                if ui.button(tr("Cancel")).clicked() {
                    close = true;
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if print {
            let title = self.path.as_deref().map(display_name).unwrap_or_else(|| tr("Untitled"));
            match crate::print::submit(&job, &title, &self.spooler) {
                Ok(_) => {
                    self.notify(format!("{} {title}", tr("Sent to the printer:")));
                    return;
                }
                Err(error) => job.error = Some(error),
            }
        }
        if !close {
            self.print = Some(job);
        }
    }

    fn dialog_ui(&mut self, ctx: &egui::Context, mut dialog: Dialog, p: &Palette) {
        let mut done: Option<Option<(u16, DialogResult)>> = None;
        let modal = egui::Modal::new(egui::Id::unique("off42-dialog")).show(ctx, |ui| {
            ui.set_width(420.0);
            match &mut dialog {
                Dialog::Confirm { id, title, text } => {
                    ui.label(RichText::new(title.as_str()).font(theme::semibold(18.0)));
                    ui.add_space(8.0);
                    ui.label(text.as_str());
                    ui.add_space(16.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, &tr("Yes"), p).clicked() {
                            done = Some(Some((*id, DialogResult::Confirmed(true))));
                        }
                        if ui.add(egui::Button::new(tr("No")).corner_radius(16).min_size(Vec2::new(88.0, 32.0))).clicked() {
                            done = Some(Some((*id, DialogResult::Confirmed(false))));
                        }
                    });
                }
                Dialog::Info { title, text } => {
                    ui.label(RichText::new(title.as_str()).font(theme::semibold(18.0)));
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| ui.label(text.as_str()));
                    ui.add_space(16.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, &tr("OK"), p).clicked() {
                            done = Some(None);
                        }
                    });
                }
                Dialog::Choices { id, values, checked } => {
                    ui.label(RichText::new(tr("Choose a value")).font(theme::semibold(18.0)));
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        for (i, v) in values.iter().enumerate() {
                            if ui.selectable_label(*checked == Some(i), v).clicked() {
                                done = Some(Some((*id, DialogResult::GridChoice(v.clone()))));
                            }
                        }
                    });
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(egui::Button::new(tr("Cancel")).corner_radius(16).min_size(Vec2::new(88.0, 32.0))).clicked() {
                            done = Some(None);
                        }
                    });
                }
                Dialog::Font { id, choice } => {
                    ui.label(RichText::new(tr("Font")).font(theme::semibold(18.0)));
                    ui.add_space(8.0);
                    let mut families: Vec<String> = theme::document_fonts().iter().map(|f| f.name.clone()).collect();
                    if !families.contains(&choice.family) {
                        families.insert(0, choice.family.clone());
                    }
                    egui::ComboBox::from_label(tr("Family"))
                        .selected_text(choice.family.as_str())
                        .height(360.0)
                        .show_ui(ui, |ui| {
                            for family in &families {
                                let (font, _) = theme::document_font(family, false, false, 15.0);
                                let text = RichText::new(family.as_str()).font(font);
                                ui.selectable_value(&mut choice.family, family.clone(), text);
                            }
                        });
                    if families.len() == 1 {
                        ui.label(RichText::new(tr("Install the font pack (Help ▸ Font Pack…) for more fonts.")).color(p.muted));
                    }
                    ui.add(egui::DragValue::new(&mut choice.points).range(1.0..=400.0).speed(0.5).suffix(" pt"));
                    ui.checkbox(&mut choice.bold, tr("Bold"));
                    ui.checkbox(&mut choice.italic, tr("Italic"));
                    ui.checkbox(&mut choice.underline, tr("Underline"));
                    let (font, slant) = theme::document_font(&choice.family, choice.bold, choice.italic, 22.0);
                    let mut sample = egui::text::LayoutJob::default();
                    let mut format = egui::TextFormat::simple(font, p.text);
                    format.italics = slant;
                    sample.append("AaBbCc АаБбВв 123", 0.0, format);
                    ui.add_space(6.0);
                    ui.label(sample);
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, &tr("OK"), p).clicked() {
                            done = Some(Some((*id, DialogResult::Font(choice.clone()))));
                        }
                        if ui.add(egui::Button::new(tr("Cancel")).corner_radius(16).min_size(Vec2::new(88.0, 32.0))).clicked() {
                            done = Some(None);
                        }
                    });
                }
                Dialog::FontPack { status } => {
                    ui.label(RichText::new(tr("Font Pack")).font(theme::semibold(18.0)));
                    ui.add_space(8.0);
                    ui.label(tr("Open-source fonts (SIL Open Font License) that stand in for Calibri, Cambria, Arial, Times New Roman and Courier New with the same metrics, so documents keep their line and page breaks, plus more families for documents. About 20 MB."));
                    ui.add_space(8.0);
                    ui.label(RichText::new(status.as_str()).color(p.muted));
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, &tr("Download"), p).clicked() {
                            *status = install_font_pack(ctx);
                        }
                        if ui.add(egui::Button::new(tr("Remove")).corner_radius(16).min_size(Vec2::new(88.0, 32.0))).clicked() {
                            *status = match theme::font_pack_dir().map(|d| fonts42::pack::remove(&d)) {
                                Some(Ok(())) => {
                                    theme::install(ctx);
                                    tr("The font pack was removed.")
                                }
                                Some(Err(e)) => e,
                                None => tr("This computer has no folder for the font pack."),
                            };
                        }
                        if ui.add(egui::Button::new(tr("Close")).corner_radius(16).min_size(Vec2::new(88.0, 32.0))).clicked() {
                            done = Some(None);
                        }
                    });
                }
                Dialog::Color { id, color } => {
                    ui.label(RichText::new(tr("Color")).font(theme::semibold(18.0)));
                    ui.add_space(8.0);
                    let mut c = Color32::from_rgb(color[0], color[1], color[2]);
                    egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::Opaque);
                    *color = [c.r(), c.g(), c.b()];
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, &tr("OK"), p).clicked() {
                            done = Some(Some((*id, DialogResult::Color(*color))));
                        }
                        if ui.add(egui::Button::new(tr("Cancel")).corner_radius(16).min_size(Vec2::new(88.0, 32.0))).clicked() {
                            done = Some(None);
                        }
                    });
                }
            }
        });
        if modal.should_close() && done.is_none() {
            done = Some(None);
        }
        match done {
            None => self.dialog = Some(dialog),
            Some(None) => {}
            Some(Some((id, result))) => {
                if !self.commit_text() { return; }
                let result = self.app.dialog_result(id, result);
                self.report(result, tr("Done"));
            }
        }
    }
}

impl eframe::App for Host {
    fn ui(&mut self, root: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(root);
    }
}

fn primary_button(ui: &mut Ui, label: &str, p: &Palette) -> Response {
    let text = if p.dark { Color32::from_rgb(0x06, 0x2e, 0x6f) } else { Color32::WHITE };
    ui.add(egui::Button::new(RichText::new(label).color(text)).fill(p.select).stroke(Stroke::NONE).corner_radius(16).min_size(Vec2::new(88.0, 32.0)))
}

fn sibling(dir: &Path, exe: &str) -> Option<PathBuf> {
    [exe.to_string(), exe.to_ascii_lowercase()]
        .into_iter()
        .map(|name| dir.join(name))
        .find(|p| p.is_file())
}

pub(crate) fn display_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

fn ext_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase()
}

/// None means the chooser must list all files, including names without an extension.
fn pattern_extensions(pattern: &str) -> Option<Vec<String>> {
    let mut extensions = Vec::new();
    for glob in pattern.split(';').map(str::trim) {
        if matches!(glob, "*" | "*.*") { return None; }
        if let Some(extension) = glob.strip_prefix("*.") {
            extensions.push(extension.to_ascii_lowercase());
        }
    }
    Some(extensions)
}

#[cfg(test)]
#[test]
fn wildcard_file_filters_include_extensionless_attachments() {
    assert_eq!(pattern_extensions("*.*"), None);
    assert_eq!(pattern_extensions("*.pdf; *"), None);
    assert_eq!(pattern_extensions("*.png; *.JPEG"), Some(vec!["png".into(), "jpeg".into()]));
}

pub(crate) fn column_name(mut c: usize) -> String {
    let mut name = String::new();
    loop {
        name.insert(0, (b'A' + (c % 26) as u8) as char);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    name
}

/// "Ctrl+Shift+E", "F5", "Ctrl+=" → egui modifiers and key.
pub(crate) fn parse_accelerator(text: &str) -> Option<(Modifiers, Key)> {
    let mut modifiers = Modifiers::NONE;
    let mut key = None;
    for part in text.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "cmd" => modifiers = modifiers | Modifiers::COMMAND,
            "shift" => modifiers = modifiers | Modifiers::SHIFT,
            "alt" => modifiers = modifiers | Modifiers::ALT,
            "" => key = Key::from_name("+"),
            other => key = Key::from_name(other).or_else(|| Key::from_name(&other.to_ascii_uppercase())),
        }
    }
    key.map(|k| (modifiers, k))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn column_names_follow_spreadsheet_letters() {
        assert_eq!(column_name(0), "A");
        assert_eq!(column_name(25), "Z");
        assert_eq!(column_name(26), "AA");
        assert_eq!(column_name(701), "ZZ");
    }
    #[test]
    fn accelerators_parse() {
        assert_eq!(parse_accelerator("Ctrl+B"), Some((Modifiers::COMMAND, Key::B)));
        assert_eq!(parse_accelerator("Ctrl+Shift+E"), Some((Modifiers::COMMAND | Modifiers::SHIFT, Key::E)));
        assert_eq!(parse_accelerator("F5"), Some((Modifiers::NONE, Key::F5)));
    }
}

/// How many fonts of the pack are installed, and where.
fn font_pack_status() -> String {
    let Some(dir) = theme::font_pack_dir() else { return tr("This computer has no folder for the font pack.") };
    let faces = fonts42::pack::installed(&dir);
    if faces.is_empty() {
        return tr("The font pack is not installed.");
    }
    let families: std::collections::BTreeSet<&str> = faces.iter().map(|f| f.id.as_str()).collect();
    format!("{} {} ({})", families.len(), tr("font families installed"), dir.display())
}

/// Installs the pack (from OFF42_FONT_PACK_SOURCE, a folder laid out like fonts42/dist, when set; otherwise downloaded
/// from the web site, every file checked against the manifest) and registers it with egui.
fn install_font_pack(ctx: &egui::Context) -> String {
    let Some(dir) = theme::font_pack_dir() else { return tr("This computer has no folder for the font pack.") };
    let result = match std::env::var_os("OFF42_FONT_PACK_SOURCE") {
        Some(source) => fonts42::pack::install_from_dir(std::path::Path::new(&source), &dir),
        None => fonts42::pack::download(
            &std::env::var("OFF42_FONT_PACK_URL").unwrap_or_else(|_| fonts42::pack::DEFAULT_URL.to_string()),
            &dir,
        ),
    };
    match result {
        Ok(_) => {
            theme::install(ctx);
            font_pack_status()
        }
        Err(e) => e,
    }
}
