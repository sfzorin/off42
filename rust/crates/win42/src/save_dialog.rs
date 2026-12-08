//! The Save As dialog of the Win32 host: the Common Item Dialog (IFileSaveDialog) with one file type per save
//! format, the extension following the chosen type, and a one-line note under the file name telling what the chosen
//! format will not keep. The mapping from formats to file types, notes and names is portable and unit-tested; the
//! COM dialog is Windows-only.
use crate::FileFormat;
use std::path::{Path, PathBuf};

/// Each format's file type for the dialog: localized title and `*.ext;*.ext2` pattern.
pub fn filter_specs(formats: &[FileFormat]) -> Vec<(String, String)> {
    formats
        .iter()
        .map(|format| {
            let pattern =
                format.extensions.iter().map(|e| crate::text_editor::extension_pattern(e)).collect::<Vec<_>>().join(";");
            (crate::localization::text(format.title), pattern)
        })
        .collect()
}

/// The dialog's 1-based file type index for the format at `position` (clamped to the list).
pub fn type_index(position: usize, count: usize) -> u32 {
    position.min(count.saturating_sub(1)) as u32 + 1
}

/// The format position for the dialog's 1-based file type index (clamped to the list).
pub fn format_position(type_index: u32, count: usize) -> usize {
    (type_index as usize).saturating_sub(1).min(count.saturating_sub(1))
}

/// The note for every format, in order; blank notes count as none.
pub fn format_notes(formats: &[FileFormat], mut note: impl FnMut(&str) -> Option<String>) -> Vec<Option<String>> {
    formats.iter().map(|format| note(format.id).filter(|text| !text.trim().is_empty())).collect()
}

/// The note to show for the dialog's 1-based file type index; `None` hides the note.
pub fn label_for(notes: &[Option<String>], type_index: u32) -> Option<&str> {
    let position = (type_index as usize).checked_sub(1)?;
    notes.get(position)?.as_deref()
}

/// The extension the dialog adds for a format (none for formats of names without an extension).
pub fn default_extension(format: &FileFormat) -> Option<&'static str> {
    format.extensions.first().copied().filter(|e| !e.is_empty())
}

/// The file name to put in the dialog after the user picks `formats[position]`, or `None` to leave it.
/// An extension of another listed format (or none) is replaced by the chosen format's; an extension the chosen
/// format accepts is kept, and an unknown one ("Report v1.2") keeps its text and gets the new extension appended.
pub fn name_for_format(name: &str, formats: &[FileFormat], position: usize) -> Option<String> {
    let target = formats.get(position)?;
    let trimmed = name.trim_end();
    if trimmed.is_empty() || crate::text_editor::extension_matches(target.extensions, Path::new(trimmed)) {
        return None;
    }
    let path = Path::new(trimmed);
    let known = match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => formats.iter().any(|f| f.extensions.iter().any(|v| !v.is_empty() && v.eq_ignore_ascii_case(ext))),
        None => true,
    };
    let stem = if known && path.extension().is_some() {
        &trimmed[..trimmed.len() - path.extension().map_or(0, |e| e.len() + 1)]
    } else {
        trimmed
    };
    let renamed = match default_extension(target) {
        Some(ext) => format!("{stem}.{ext}"),
        None => stem.to_owned(),
    };
    (renamed != name).then_some(renamed)
}

/// The dialog's result with the chosen format's extension appended when the name has none.
pub fn ensure_extension(mut path: PathBuf, format: &FileFormat) -> PathBuf {
    if path.extension().is_none() {
        if let Some(ext) = default_extension(format) {
            path.set_extension(ext);
        }
    }
    path
}

/// The name the dialog suggests: the document's stem with the format's extension.
pub fn suggested_name(stem: &str, format: &FileFormat) -> String {
    match default_extension(format) {
        Some(ext) => format!("{stem}.{ext}"),
        None => stem.to_owned(),
    }
}

#[cfg(windows)]
pub use com::show;

#[cfg(windows)]
mod com {
    use super::*;
    use crate::wide;
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr::null};
    use windows::{
        core::{implement, Interface, Ref, Result, PCWSTR},
        Win32::{
            Foundation::{E_NOTIMPL, HWND},
            System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
            UI::Shell::{
                Common::COMDLG_FILTERSPEC, FileSaveDialog, IFileDialog, IFileDialogCustomize, IFileDialogEvents,
                IFileDialogEvents_Impl, IFileSaveDialog, IShellItem, CDCS_ENABLEDVISIBLE, CDCS_INACTIVE,
                FDE_OVERWRITE_RESPONSE, FDE_SHAREVIOLATION_RESPONSE, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR,
                FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH,
            },
        },
    };

    /// Id of the note under the file name.
    const NOTE: u32 = 4201;

    /// Shows the Save As dialog over `formats` with `formats[preferred]` selected and `notes[i]` shown for format
    /// `i`. `Ok(None)` is a cancel; `Err(())` means the Common Item Dialog could not be set up (use the old one).
    pub unsafe fn show(
        hwnd: windows_sys::Win32::Foundation::HWND,
        formats: &[FileFormat],
        preferred: usize,
        suggested_stem: Option<&str>,
        notes: Vec<Option<String>>,
    ) -> std::result::Result<Option<(PathBuf, usize)>, ()> {
        if formats.is_empty() || CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return Err(());
        }
        let result = run(HWND(hwnd), formats, preferred, suggested_stem, notes);
        CoUninitialize();
        result
    }

    unsafe fn run(
        hwnd: HWND,
        formats: &[FileFormat],
        preferred: usize,
        suggested_stem: Option<&str>,
        notes: Vec<Option<String>>,
    ) -> std::result::Result<Option<(PathBuf, usize)>, ()> {
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).map_err(|_| ())?;
        let preferred = format_position(type_index(preferred, formats.len()), formats.len());
        let has_notes = notes.iter().any(Option::is_some);
        let initial_note = notes.get(preferred).cloned().flatten();
        let events: IFileDialogEvents = TypeEvents { formats: formats.to_vec(), notes, has_notes }.into();
        // The host asks before replacing an existing file, so the dialog does not ask too.
        let setup = (|| -> Result<u32> {
            let options = dialog.GetOptions()?;
            dialog.SetOptions((options | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_PATHMUSTEXIST) & !FOS_OVERWRITEPROMPT)?;
            let specs = filter_specs(formats);
            let wide_specs: Vec<(Vec<u16>, Vec<u16>)> = specs.iter().map(|(t, p)| (wide(t), wide(p))).collect();
            let filters: Vec<COMDLG_FILTERSPEC> = wide_specs
                .iter()
                .map(|(t, p)| COMDLG_FILTERSPEC { pszName: PCWSTR(t.as_ptr()), pszSpec: PCWSTR(p.as_ptr()) })
                .collect();
            dialog.SetFileTypes(&filters)?;
            dialog.SetFileTypeIndex(type_index(preferred, formats.len()))?;
            if let Some(ext) = default_extension(&formats[preferred]) {
                let ext = wide(ext);
                dialog.SetDefaultExtension(PCWSTR(ext.as_ptr()))?;
            }
            if let Some(stem) = suggested_stem {
                let name = wide(&suggested_name(stem, &formats[preferred]));
                dialog.SetFileName(PCWSTR(name.as_ptr()))?;
            }
            if has_notes {
                let customize: IFileDialogCustomize = dialog.cast()?;
                let text = wide(initial_note.as_deref().unwrap_or(""));
                customize.AddText(NOTE, PCWSTR(text.as_ptr()))?;
                customize.SetControlState(NOTE, if initial_note.is_some() { CDCS_ENABLEDVISIBLE } else { CDCS_INACTIVE })?;
            }
            dialog.Advise(&events)
        })();
        let cookie = setup.map_err(|_| ())?;
        let shown = dialog.Show(Some(hwnd));
        let _ = dialog.Unadvise(cookie);
        // HRESULT_FROM_WIN32(ERROR_CANCELLED) is the user's cancel; any other failure of Show saves nothing either.
        if shown.is_err() {
            return Ok(None);
        }
        let chosen = (|| -> Result<(PathBuf, usize)> {
            let index = format_position(dialog.GetFileTypeIndex()?, formats.len());
            let item: IShellItem = dialog.GetResult()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = PathBuf::from(OsString::from_wide(name.as_wide()));
            CoTaskMemFree(Some(name.0 as *const _));
            Ok((ensure_extension(path, &formats[index]), index))
        })();
        Ok(chosen.ok())
    }

    /// Keeps the note and the file name's extension in step with the chosen file type.
    #[implement(IFileDialogEvents)]
    struct TypeEvents {
        formats: Vec<FileFormat>,
        notes: Vec<Option<String>>,
        has_notes: bool,
    }

    impl IFileDialogEvents_Impl for TypeEvents_Impl {
        fn OnFileOk(&self, _: Ref<IFileDialog>) -> Result<()> {
            Ok(())
        }
        fn OnFolderChanging(&self, _: Ref<IFileDialog>, _: Ref<IShellItem>) -> Result<()> {
            Ok(())
        }
        fn OnFolderChange(&self, _: Ref<IFileDialog>) -> Result<()> {
            Ok(())
        }
        fn OnSelectionChange(&self, _: Ref<IFileDialog>) -> Result<()> {
            Ok(())
        }
        fn OnShareViolation(&self, _: Ref<IFileDialog>, _: Ref<IShellItem>) -> Result<FDE_SHAREVIOLATION_RESPONSE> {
            Err(E_NOTIMPL.into())
        }
        fn OnTypeChange(&self, pfd: Ref<IFileDialog>) -> Result<()> {
            let dialog = pfd.ok()?;
            unsafe {
                let type_index = dialog.GetFileTypeIndex()?;
                if self.has_notes {
                    let customize: IFileDialogCustomize = dialog.cast()?;
                    let note = label_for(&self.notes, type_index);
                    let text = wide(note.unwrap_or(""));
                    customize.SetControlLabel(NOTE, PCWSTR(text.as_ptr()))?;
                    customize.SetControlState(NOTE, if note.is_some() { CDCS_ENABLEDVISIBLE } else { CDCS_INACTIVE })?;
                }
                let position = format_position(type_index, self.formats.len());
                let Some(format) = self.formats.get(position) else { return Ok(()) };
                let ext = default_extension(format).map(wide);
                dialog.SetDefaultExtension(ext.as_ref().map_or(PCWSTR(null()), |e| PCWSTR(e.as_ptr())))?;
                // The dialog swaps a default extension itself; this covers names it leaves alone.
                let current = dialog.GetFileName()?;
                if current.is_null() {
                    return Ok(());
                }
                let name = String::from_utf16_lossy(current.as_wide());
                CoTaskMemFree(Some(current.0 as *const _));
                if let Some(renamed) = name_for_format(&name, &self.formats, position) {
                    let renamed = wide(&renamed);
                    dialog.SetFileName(PCWSTR(renamed.as_ptr()))?;
                }
            }
            Ok(())
        }
        fn OnOverwrite(&self, _: Ref<IFileDialog>, _: Ref<IShellItem>) -> Result<FDE_OVERWRITE_RESPONSE> {
            Err(E_NOTIMPL.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_formats() -> Vec<FileFormat> {
        let f = |id, title, extensions| FileFormat { id, title, extensions };
        vec![
            f("docx", "Word document (supported subset)", &["docx"]),
            f("odt", "OpenDocument text", &["odt"]),
            f("rtf", "Rich Text Format (supported subset)", &["rtf"]),
            f("md", "Markdown", &["md", "markdown"]),
            f("html", "HTML", &["html", "htm"]),
            f("txt", "Plain text", &["txt"]),
            f("epub", "EPUB", &["epub"]),
            f("pdf", "PDF", &["pdf"]),
        ]
    }

    fn doc_note(id: &str) -> Option<String> {
        match id {
            "md" => Some("Markdown does not keep page layout, colors or comments.".into()),
            "txt" => Some("Plain text keeps only the text.".into()),
            "html" => Some("HTML does not keep page layout.".into()),
            "pdf" => Some("PDF is exported and cannot be edited as this document.".into()),
            "rtf" => Some("   ".into()),
            _ => None,
        }
    }

    fn position(formats: &[FileFormat], id: &str) -> usize {
        formats.iter().position(|f| f.id == id).unwrap()
    }

    #[test]
    fn filter_specs_list_every_format_with_its_patterns() {
        let specs = filter_specs(&doc_formats());
        assert_eq!(specs.len(), 8);
        assert_eq!(specs[0].1, "*.docx");
        assert_eq!(specs[3].1, "*.md;*.markdown");
        assert_eq!(specs[4].1, "*.html;*.htm");
        assert_eq!(specs[7].1, "*.pdf");
        assert!(!specs[0].0.is_empty());
        let names = filter_specs(&[FileFormat { id: "make", title: "Makefile", extensions: &[""] }]);
        assert_eq!(names[0].1, "*");
    }

    #[test]
    fn type_indices_are_one_based_and_clamped() {
        let formats = doc_formats();
        let docx = position(&formats, "docx");
        let pdf = position(&formats, "pdf");
        assert_eq!(type_index(docx, formats.len()), 1);
        assert_eq!(type_index(pdf, formats.len()), 8);
        assert_eq!(type_index(99, formats.len()), 8);
        assert_eq!(format_position(1, formats.len()), docx);
        assert_eq!(format_position(8, formats.len()), pdf);
        assert_eq!(format_position(0, formats.len()), 0);
        assert_eq!(format_position(42, formats.len()), 7);
        for i in 0..formats.len() {
            assert_eq!(format_position(type_index(i, formats.len()), formats.len()), i);
        }
    }

    #[test]
    fn notes_follow_the_chosen_type() {
        let formats = doc_formats();
        let notes = format_notes(&formats, doc_note);
        assert_eq!(notes.len(), formats.len());
        let with_notes: Vec<_> = formats.iter().zip(&notes).filter(|(_, n)| n.is_some()).map(|(f, _)| f.id).collect();
        assert_eq!(with_notes, ["md", "html", "txt", "pdf"]);
        // The preferred type is the document's current format (docx): no note, so the line is hidden.
        let current = type_index(position(&formats, "docx"), formats.len());
        assert_eq!(label_for(&notes, current), None);
        let md = type_index(position(&formats, "md"), formats.len());
        assert_eq!(label_for(&notes, md), doc_note("md").as_deref());
        let pdf = type_index(position(&formats, "pdf"), formats.len());
        assert_eq!(label_for(&notes, pdf), doc_note("pdf").as_deref());
        // A blank note (rtf) is hidden; out-of-range indices hide the line too.
        assert_eq!(label_for(&notes, type_index(position(&formats, "rtf"), formats.len())), None);
        assert_eq!(label_for(&notes, 0), None);
        assert_eq!(label_for(&notes, 9), None);
    }

    #[test]
    fn the_extension_follows_the_chosen_format() {
        let formats = doc_formats();
        let md = position(&formats, "md");
        assert_eq!(name_for_format("Report.docx", &formats, md).as_deref(), Some("Report.md"));
        assert_eq!(name_for_format("Report.DOCX", &formats, position(&formats, "pdf")).as_deref(), Some("Report.pdf"));
        assert_eq!(name_for_format("Report", &formats, md).as_deref(), Some("Report.md"));
        // Names already fitting the format stay as typed, including alternative extensions.
        assert_eq!(name_for_format("Report.md", &formats, md), None);
        assert_eq!(name_for_format("Report.markdown", &formats, md), None);
        assert_eq!(name_for_format("Page.htm", &formats, position(&formats, "html")), None);
        // An unknown extension is part of the name.
        assert_eq!(name_for_format("Report v1.2", &formats, md).as_deref(), Some("Report v1.2.md"));
        assert_eq!(name_for_format("", &formats, md), None);
        assert_eq!(name_for_format("Report.docx", &formats, 99), None);
        // Back again: md → docx.
        assert_eq!(name_for_format("Report.md", &formats, position(&formats, "docx")).as_deref(), Some("Report.docx"));
        // Formats of names without an extension drop a known one.
        let mut make = formats.clone();
        make.push(FileFormat { id: "make", title: "Makefile", extensions: &[""] });
        assert_eq!(name_for_format("Makefile.txt", &make, 8).as_deref(), Some("Makefile"));
        assert_eq!(name_for_format("Makefile", &make, 8), None);
    }

    #[test]
    fn the_result_gets_the_chosen_extension_when_it_has_none() {
        let formats = doc_formats();
        let md = &formats[position(&formats, "md")];
        assert_eq!(ensure_extension(PathBuf::from("C:/Docs/Report"), md), PathBuf::from("C:/Docs/Report.md"));
        assert_eq!(ensure_extension(PathBuf::from("C:/Docs/Report.md"), md), PathBuf::from("C:/Docs/Report.md"));
        assert_eq!(ensure_extension(PathBuf::from("C:/Docs/Report.docx"), md), PathBuf::from("C:/Docs/Report.docx"));
        assert!(!crate::text_editor::extension_matches(md.extensions, Path::new("C:/Docs/Report.docx")));
        assert_eq!(suggested_name("Report", &formats[0]), "Report.docx");
        assert_eq!(suggested_name("Makefile", &FileFormat { id: "make", title: "Makefile", extensions: &[""] }), "Makefile");
    }
}
