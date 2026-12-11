//! In-window file chooser for Open, Save as, import and export (no system dialog dependency).
use crate::icons::{Icon, Icons};
use crate::theme::Palette;
use eframe::egui::{self, Align, Layout, RichText, Vec2};
use std::path::{Path, PathBuf};
use suite42_app::localization::text as tr;
use suite42_core::session::FileIdentity;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    Open,
    /// Choose a folder (IMG42's "Open Folder…"): the current folder is the answer.
    Folder,
    SaveAs,
    /// Run a file action (import or export) with the given ID and collected settings.
    Action { id: u16, save: bool, values: Option<Vec<String>> },
}

/// A format offered by Save As: its title, extension and the line about what it does not keep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveChoice {
    pub title: String,
    pub extension: String,
    pub note: Option<String>,
    /// A file action that writes this format (formerly an Export… item; Save As converts, there is no Export).
    pub action: Option<u16>,
    /// The action writes numbered files from the chosen stem (`stem-001.pdf`, …).
    pub prefix: bool,
    /// Settings the action asks for, shown in the dialog under the format: (label, value, choices).
    pub fields: Vec<(String, String, Vec<String>)>,
    /// The name the app suggests for this format's file (PDF42's "report-1" for the current page).
    pub stem: Option<String>,
}

impl SaveChoice {
    pub fn format(title: String, extension: String, note: Option<String>) -> Self {
        SaveChoice { title, extension, note, action: None, prefix: false, fields: Vec::new(), stem: None }
    }
}

pub struct FileDialog {
    /// The name's stem before any format with its own suggested name was chosen.
    base_stem: Option<String>,
    pub purpose: Purpose,
    pub title: String,
    pub dir: PathBuf,
    pub dir_input: String,
    pub name: String,
    /// Lower-case extensions shown in the list; empty shows every file.
    pub extensions: Vec<String>,
    pub selected: Option<PathBuf>,
    entries: Vec<(bool, String)>,
    pub(crate) error: Option<String>,
    pub(crate) filename_prefix: bool,
    replace: Option<(PathBuf, FileIdentity)>,
    /// Save As: every format the app writes, with the chosen one; choosing another changes the name's extension.
    pub(crate) formats: Vec<SaveChoice>,
    pub(crate) format: usize,
}

pub enum Outcome {
    None,
    Cancel,
    Chosen(PathBuf, Option<FileIdentity>),
}

impl FileDialog {
    pub fn new(purpose: Purpose, title: String, start: Option<&Path>, name: String, extensions: Vec<String>) -> Self {
        let dir = start
            .filter(|d| d.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("/"));
        let mut dialog = FileDialog {
            base_stem: None,
            purpose,
            title,
            dir_input: dir.display().to_string(),
            dir,
            name,
            extensions,
            selected: None,
            entries: Vec::new(),
            error: None,
            filename_prefix: false,
            replace: None,
            formats: Vec::new(),
            format: 0,
        };
        dialog.refresh();
        dialog
    }

    /// Offer `formats` with the one at `chosen` selected.
    pub fn with_formats(mut self, formats: Vec<SaveChoice>, chosen: usize) -> Self {
        self.format = chosen.min(formats.len().saturating_sub(1));
        self.formats = formats;
        self
    }

    /// Choose the format at `index`: the list shows its files and the name takes its extension.
    pub fn choose_format(&mut self, index: usize) {
        let Some(choice) = self.formats.get(index) else { return };
        self.format = index;
        self.filename_prefix = choice.prefix;
        let ext = choice.extension.to_ascii_lowercase();
        let name = self.name.trim();
        if !name.is_empty() {
            // A name the person has not changed follows the format's suggested name; a typed name is kept.
            let current = Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let suggested = self.formats.iter().filter_map(|f| f.stem.clone()).any(|s| s == current);
            let base = self.base_stem.get_or_insert_with(|| current.clone()).clone();
            let stem = match &choice.stem {
                Some(stem) if current == base || suggested => stem.clone(),
                None if suggested => base,
                _ => current,
            };
            self.name = format!("{stem}.{ext}");
        }
        self.extensions = vec![ext];
        self.selected = None;
        self.refresh();
    }

    /// The chosen format's line about what it does not keep.
    pub fn note(&self) -> Option<&str> {
        self.formats.get(self.format).and_then(|f| f.note.as_deref())
    }

    /// The chosen format's file action and its settings, when the format is written by one.
    pub fn chosen_action(&self) -> Option<(u16, Vec<String>, bool)> {
        let choice = self.formats.get(self.format)?;
        let values = choice.fields.iter().map(|f| f.1.clone()).collect();
        choice.action.map(|id| (id, values, !choice.fields.is_empty()))
    }

    pub fn saving(&self) -> bool {
        matches!(self.purpose, Purpose::SaveAs | Purpose::Action { save: true, .. })
    }

    fn refresh(&mut self) {
        self.entries.clear();
        self.error = None;
        match std::fs::read_dir(&self.dir) {
            Ok(read) => {
                for entry in read.flatten().take(5000) {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') {
                        continue;
                    }
                    let is_dir = entry.path().is_dir();
                    let ext = Path::new(&name)
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let wanted = if self.purpose == Purpose::Folder { is_dir } else { is_dir || self.extensions.is_empty() || self.extensions.contains(&ext) };
                    if wanted {
                        self.entries.push((is_dir, name));
                    }
                }
                self.entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        self.dir_input = self.dir.display().to_string();
    }

    fn enter(&mut self, dir: PathBuf) {
        self.dir = dir;
        self.selected = None;
        self.refresh();
    }

    fn target(&self) -> Option<PathBuf> {
        if self.saving() {
            let name = self.name.trim();
            if name.is_empty() {
                return None;
            }
            let mut path = self.dir.join(name);
            if let Some(ext) = self.extensions.first() {
                let has = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext));
                if !has {
                    path.set_extension(ext);
                }
            }
            Some(path)
        } else if self.purpose == Purpose::Folder {
            Some(self.dir.clone())
        } else {
            self.selected.clone()
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, icons: &Icons, p: &Palette) -> Outcome {
        if let Some((path, identity)) = &self.replace {
            let mut replace = false;
            let mut cancel = false;
            let modal = egui::Modal::new(egui::Id::unique("off42-replace-file")).show(ctx, |ui| {
                ui.label(tr("Replace the existing file?"));
                ui.label(path.display().to_string());
                ui.horizontal(|ui| {
                    cancel = ui.button(tr("Cancel")).clicked();
                    replace = ui.button(tr("Replace")).clicked();
                });
            });
            if replace {
                return Outcome::Chosen(path.clone(), Some(identity.clone()));
            }
            if cancel || modal.should_close() {
                self.replace = None;
            }
            return Outcome::None;
        }
        let mut outcome = Outcome::None;
        let modal = egui::Modal::new(egui::Id::unique("off42-file-dialog"))
            .backdrop_color(egui::Color32::from_black_alpha(80))
            .show(ctx, |ui| {
                ui.set_width(620.0);
                ui.label(RichText::new(&self.title).font(crate::theme::semibold(18.0)));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let up = ui
                        .add(egui::Button::new(icons.image(Icon::ChevronRight, 16.0).rotate(-std::f32::consts::FRAC_PI_2, Vec2::splat(0.5))).min_size(Vec2::splat(30.0)))
                        .on_hover_text(tr("Parent folder"));
                    if up.clicked() {
                        if let Some(parent) = self.dir.parent().map(Path::to_path_buf) {
                            self.enter(parent);
                        }
                    }
                    let folder_label = tr("Folder");
                    let edit = ui.add(egui::TextEdit::singleline(&mut self.dir_input).desired_width(f32::INFINITY).hint_text(&folder_label));
                    ui.ctx().accesskit_node_builder(edit.id, |node| node.set_label(folder_label));
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let dir = PathBuf::from(self.dir_input.trim());
                        if dir.is_dir() {
                            self.enter(dir);
                        } else {
                            self.error = Some(tr("Folder not found"));
                        }
                    }
                });
                ui.add_space(6.0);
                let mut enter = None;
                let mut chosen = None;
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(egui::Stroke::new(1.0, p.line))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(300.0).min_scrolled_height(300.0).auto_shrink([false, false]).show(ui, |ui| {
                            crate::theme::flat(ui);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if let Some(error) = &self.error {
                                ui.colored_label(p.error, error);
                            }
                            for (is_dir, name) in &self.entries {
                                let path = self.dir.join(name);
                                let selected = self.selected.as_ref() == Some(&path);
                                let icon = if *is_dir { Icon::Folder } else { Icon::Page };
                                let row = ui.add_sized(
                                    [ui.available_width(), 30.0],
                                    egui::Button::selectable(selected, (icons.image(icon, 16.0), name.as_str()))
                                        .image_tint_follows_text_color(true),
                                );
                                if row.clicked() {
                                    if *is_dir {
                                        enter = Some(path.clone());
                                    } else {
                                        self.selected = Some(path.clone());
                                        if self.saving() {
                                            self.name = name.clone();
                                        }
                                    }
                                }
                                if row.double_clicked() && !*is_dir {
                                    chosen = Some(path);
                                }
                            }
                            if self.entries.is_empty() && self.error.is_none() {
                                ui.add_space(8.0);
                                ui.label(RichText::new(tr("No matching files in this folder")).color(p.muted));
                            }
                        });
                    });
                if let Some(dir) = enter {
                    self.enter(dir);
                }
                if self.saving() {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let label = ui.label(tr("File Name"));
                        ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY)).labelled_by(label.id);
                    });
                    if !self.formats.is_empty() {
                        ui.add_space(6.0);
                        let mut pick = None;
                        ui.horizontal(|ui| {
                            let label = ui.label(tr("Format"));
                            let current = self.formats[self.format].title.clone();
                            let combo = egui::ComboBox::from_id_salt("off42-save-format").selected_text(current).width(320.0).show_ui(ui, |ui| {
                                for (i, choice) in self.formats.iter().enumerate() {
                                    let text = format!("{} (.{})", choice.title, choice.extension);
                                    if ui.selectable_label(i == self.format, text).clicked() {
                                        pick = Some(i);
                                    }
                                }
                            });
                            combo.response.labelled_by(label.id);
                        });
                        if let Some(i) = pick.filter(|i| *i != self.format) {
                            self.choose_format(i);
                        }
                        if let Some(note) = self.note() {
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(RichText::new(note).size(12.5).color(p.muted)).wrap());
                        }
                        // The format's own settings (quality, pages, …) belong to the dialog, not to a form before it.
                        let format = self.format;
                        if let Some(choice) = self.formats.get_mut(format) {
                            for (i, (label, value, choices)) in choice.fields.iter_mut().enumerate() {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    let caption = ui.label(label.as_str());
                                    if choices.is_empty() {
                                        ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY)).labelled_by(caption.id);
                                    } else {
                                        let combo = egui::ComboBox::from_id_salt(("off42-save-setting", format, i)).selected_text(tr(value)).width(320.0).show_ui(ui, |ui| {
                                            for c in choices.iter() {
                                                ui.selectable_value(value, c.clone(), tr(c));
                                            }
                                        });
                                        combo.response.labelled_by(caption.id);
                                    }
                                });
                            }
                        }
                    }
                }
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if self.saving() { "Save" } else if self.purpose == Purpose::Folder { "Choose Folder" } else { "Open" };
                    let target = self.target();
                    let primary = ui.add_enabled(
                        target.is_some(),
                        egui::Button::new(RichText::new(tr(label)).color(egui::Color32::WHITE))
                            .fill(p.select)
                            .corner_radius(16)
                            .min_size(Vec2::new(88.0, 32.0)),
                    );
                    if primary.clicked() {
                        chosen = target;
                    }
                    if ui.add(egui::Button::new(tr("Cancel")).corner_radius(16).min_size(Vec2::new(88.0, 32.0))).clicked() {
                        outcome = Outcome::Cancel;
                    }
                    if let Some(ext) = self.extensions.first().filter(|_| self.saving()) {
                        let pattern = if self.filename_prefix {
                            let stem = Path::new(self.name.trim()).file_stem().unwrap_or_default().to_string_lossy();
                            format!("{stem}-###.{ext}")
                        } else {
                            format!(".{ext}")
                        };
                        ui.label(RichText::new(pattern).color(p.muted));
                    }
                });
                chosen
            });
        if modal.should_close() && matches!(outcome, Outcome::None) {
            outcome = Outcome::Cancel;
        }
        if let Some(path) = modal.inner {
            let action = self.chosen_action().is_some();
            if self.purpose == Purpose::SaveAs && action && self.filename_prefix {
                outcome = Outcome::Chosen(path, None);
            } else if self.purpose == Purpose::SaveAs && action {
                match std::fs::symlink_metadata(&path) {
                    Ok(_) => self.error = Some(tr("A file already exists at %@.").replace("%@", &path.display().to_string())),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => outcome = Outcome::Chosen(path, None),
                    Err(error) => self.error = Some(error.to_string()),
                }
            } else if self.purpose == Purpose::SaveAs {
                match crate::existing_identity(&path) {
                    Ok(Some(identity)) => self.replace = Some((path, identity)),
                    Ok(None) => outcome = Outcome::Chosen(path, None),
                    Err(error) => self.error = Some(error),
                }
            } else if matches!(self.purpose, Purpose::Action { save: true, .. }) && !self.filename_prefix {
                match std::fs::symlink_metadata(&path) {
                    Ok(_) => self.error = Some(tr("A file already exists at %@.").replace("%@", &path.display().to_string())),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => outcome = Outcome::Chosen(path, None),
                    Err(error) => self.error = Some(error.to_string()),
                }
            } else {
                outcome = Outcome::Chosen(path, None);
            }
        }
        outcome
    }
}

#[cfg(all(test, feature = "kittest"))]
mod tests {
    use super::*;
    use egui_kittest::{kittest::{NodeT, Queryable}, Harness};

    #[test]
    fn chooser_names_controls_and_keeps_the_folder_value() {
        let parent = Path::new(env!("CARGO_MANIFEST_DIR"));
        let start = parent.join("src");
        for purpose in [Purpose::Open, Purpose::SaveAs] {
            let save = purpose == Purpose::SaveAs;
            let mut dialog = FileDialog::new(purpose, String::new(), Some(&start), "note.txt".into(), vec!["txt".into()]);
            let mut icons = Icons::default();
            let mut window = Harness::builder()
                .with_size([900.0, 700.0])
                .with_context_setup(crate::theme::install)
                .build_ui(|ui| {
                    icons.load(ui.ctx());
                    dialog.show(ui.ctx(), &icons, &crate::theme::palette(ui.ctx()));
                });
            window.run_steps(3);
            window.get_by_role_and_label(egui::Role::Button, &tr("Cancel"));
            window.get_by_role_and_label(egui::Role::Button, &tr(if save { "Save" } else { "Open" }));
            let folder_label = tr("Folder");
            let folder = window.get_by_role_and_label(egui::Role::TextInput, &folder_label);
            assert_eq!(folder.accesskit_node().value().as_deref(), start.to_str());
            let filename_label = tr("File Name");
            let filename = window.query_by_role_and_label(egui::Role::TextInput, &filename_label);
            assert_eq!(filename.and_then(|field| field.accesskit_node().value()).as_deref(), save.then_some("note.txt"));
            window.get_by_role_and_label(egui::Role::Button, &tr("Parent folder")).click();
            window.run_steps(3);
            let folder = window.get_by_role_and_label(egui::Role::TextInput, &folder_label);
            assert_eq!(folder.accesskit_node().value().as_deref(), parent.to_str());
        }
    }

    /// Save As offers every format; choosing one renames the file's extension and shows what it drops, inside
    /// the dialog before saving.
    #[test]
    fn save_as_format_choice_changes_extension_and_shows_the_loss_line() {
        let start = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let choice = |title: &str, extension: &str, note: Option<&str>| SaveChoice::format(title.into(), extension.into(), note.map(str::to_owned));
        let formats = vec![
            choice("Markdown", "md", None),
            choice("UTF-8 text", "txt", Some("Plain text keeps only the text; all formatting is dropped.")),
            choice("PDF", "pdf", Some("PDF can't be edited.")),
        ];
        let mut dialog = FileDialog::new(Purpose::SaveAs, String::new(), Some(&start), "note.md".into(), vec!["md".into()]).with_formats(formats, 0);
        assert_eq!(dialog.note(), None, "the current format keeps everything");
        dialog.choose_format(1);
        assert_eq!((dialog.name.as_str(), dialog.extensions.as_slice(), dialog.note()), ("note.txt", &["txt".to_string()][..], Some("Plain text keeps only the text; all formatting is dropped.")));
        assert_eq!(dialog.target(), Some(start.join("note.txt")));
        let mut icons = Icons::default();
        let mut window = Harness::builder()
            .with_size([900.0, 700.0])
            .with_context_setup(crate::theme::install)
            .build_ui(|ui| {
                icons.load(ui.ctx());
                dialog.show(ui.ctx(), &icons, &crate::theme::palette(ui.ctx()));
            });
        window.run_steps(3);
        window.get_by_label("Plain text keeps only the text; all formatting is dropped.");
        window.get_by_label(&tr("Format"));
    }
}
