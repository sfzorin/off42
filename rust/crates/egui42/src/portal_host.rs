//! The host's use of the XDG portal (Linux): file choosers go to the system dialog on a worker thread and the
//! answer is picked up on a later frame; if the portal does not answer, the host's own dialog opens instead.
//! Save As offers one file type per format, the former exports included; a converted format with settings asks for
//! them in the inspector afterwards.
use super::*;
use crate::files::{FileDialog, Purpose};
use crate::portal::{Chosen, Filter};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

/// A print job in the system print dialog: the PDF and its scaling stay for the host's own dialog as a fallback.
pub(crate) struct PrintJob {
    pdf: std::sync::Arc<[u8]>,
    fit: bool,
    file: std::path::PathBuf,
    answer: Receiver<Result<bool, String>>,
}

pub(crate) struct PortalJob {
    dialog: FileDialog,
    answer: Receiver<Result<Option<Chosen>, String>>,
}

fn filters(dialog: &FileDialog) -> (Vec<Filter>, usize) {
    if !dialog.formats.is_empty() {
        let list = dialog
            .formats
            .iter()
            .map(|f| Filter { name: format!("{} (.{})", f.title, f.extension), patterns: vec![format!("*.{}", f.extension)] })
            .collect();
        return (list, dialog.format);
    }
    if dialog.extensions.is_empty() {
        return (Vec::new(), 0);
    }
    let patterns: Vec<String> = dialog.extensions.iter().map(|e| format!("*.{e}")).collect();
    let mut list = vec![Filter { name: tr("Supported files"), patterns }];
    if !dialog.saving() {
        list.push(Filter { name: tr("All files"), patterns: vec!["*".into()] });
    }
    (list, 0)
}

impl Host {
    /// Hand a newly opened file dialog to the system chooser.
    pub(crate) fn start_portal(&mut self, dialog: FileDialog, ctx: &egui::Context) {
        let (list, current) = filters(&dialog);
        let title = dialog.title.clone();
        let name = dialog.name.clone();
        let folder = Some(dialog.dir.clone());
        let saving = dialog.saving();
        let directory = matches!(dialog.purpose, Purpose::Folder);
        let (send, answer) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = if saving {
                crate::portal::save_file(&title, &name, folder.as_deref(), &list, current)
            } else {
                crate::portal::open_file(&title, &list, folder.as_deref(), directory)
            };
            let _ = send.send(result);
            ctx.request_repaint();
        });
        self.portal = Some(PortalJob { dialog, answer });
    }

    /// Print through the system print dialog (with its preview). False when the portal is not used here.
    pub(crate) fn start_print_portal(&mut self, pdf: std::sync::Arc<[u8]>, fit: bool) -> bool {
        if self.portal_off || !self.spawn_windows || !crate::portal::enabled() {
            return false;
        }
        let dir = std::env::temp_dir().join(format!("off42-print-{}", std::process::id()));
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let file = dir.join(format!("{stamp}.pdf"));
        if std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, &pdf)).is_err() {
            return false;
        }
        let title = self.path.as_deref().map(display_name).unwrap_or_else(|| tr("Untitled"));
        let (send, answer) = channel();
        let path = file.clone();
        // The answer is polled each frame (`poll_print_portal` keeps asking for a repaint while it waits).
        std::thread::spawn(move || {
            let _ = send.send(crate::portal::print_pdf(&title, &path));
        });
        self.print_portal = Some(PrintJob { pdf, fit, file, answer });
        true
    }

    /// Pick up the print dialog's answer; falls back to the host's own print dialog when the portal failed.
    pub(crate) fn poll_print_portal(&mut self, ctx: &egui::Context) {
        let Some(job) = self.print_portal.take() else { return };
        let result = match job.answer.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
                self.print_portal = Some(job);
                return;
            }
            Err(TryRecvError::Disconnected) => Err("the portal thread stopped".into()),
        };
        let _ = std::fs::remove_file(&job.file);
        match result {
            Ok(true) => self.notify(tr("Sent to the printer:") + " " + &self.path.as_deref().map(display_name).unwrap_or_else(|| tr("Untitled"))),
            Ok(false) => {}
            Err(_) => {
                self.portal_off = true;
                match crate::print::PdfPrint::new(job.pdf, job.fit, &self.spooler) {
                    Ok(dialog) => self.print = Some(dialog),
                    Err(error) => self.report(Err(error), String::new()),
                }
            }
        }
    }

    /// Pick up the chooser's answer. Returns true while a chooser is open.
    pub(crate) fn poll_portal(&mut self, ctx: &egui::Context) -> bool {
        let Some(job) = self.portal.take() else { return false };
        let result = match job.answer.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
                self.portal = Some(job);
                return true;
            }
            Err(TryRecvError::Disconnected) => Err("the portal thread stopped".into()),
        };
        let mut dialog = job.dialog;
        match result {
            // No portal: the host's own dialog, for this and later choosers.
            Err(_) => {
                self.portal_off = true;
                self.files = Some(dialog);
            }
            Ok(None) => self.pending_document = None,
            Ok(Some(chosen)) => {
                if let Some(index) = chosen.filter.filter(|_| !dialog.formats.is_empty()) {
                    dialog.choose_format(index);
                }
                let mut path = chosen.path;
                if dialog.saving() {
                    let ext = dialog.extensions.first().cloned().unwrap_or_default();
                    let matches = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(&ext));
                    if !ext.is_empty() && !matches {
                        let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
                        name.push(format!(".{ext}"));
                        path.set_file_name(name);
                    }
                }
                let action = dialog.chosen_action();
                match action {
                    // A converted format with settings: they are asked in the inspector, for this file.
                    Some((id, _, true)) if matches!(dialog.purpose, Purpose::SaveAs) => {
                        if let Some(request) = self.app.file_input_request(id) {
                            self.show_form(InputForm {
                                id,
                                title: clean(request.title),
                                fields: request.fields.into_iter().map(|(l, v)| (clean(l), v)).collect(),
                                choices: self.app.input_choices(id),
                                multiline: Vec::new(),
                                password: false,
                                file_action: true,
                                live: false,
                                applied: None,
                                initial: None,
                                path: Some(path),
                            });
                        }
                    }
                    _ => {
                        if let Some(error) = self.file_chosen(dialog.purpose.clone(), path, None, action) {
                            self.notify(error);
                        }
                    }
                }
            }
        }
        false
    }
}
