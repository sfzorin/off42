//! The start window shared by the Win32 and egui hosts: a left column with the app's identity, New and Open,
//! and on the right a "New" tab (blank document, then the app's templates) and a "Recent" tab (search, rows with
//! name, folder and date). This module holds what both hosts decide the same way; each host only draws it.
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A template offered on the "New" tab after the blank document. Apps provide these from their core
/// (`App::templates`); the host passes `id` back to `App::new_from_template`.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateCard {
    pub id: String,
    pub title: String,
    pub description: String,
}

/// Small RGBA picture of a template for its card.
#[derive(Clone, Debug)]
pub struct TemplatePreview {
    pub width: u32,
    pub height: u32,
    pub rgba: std::sync::Arc<[u8]>,
}

/// Which start window an app shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartLayout {
    /// "New" and "Recent" tabs; the primary button creates a document.
    Create,
    /// Only "Recent"; the primary button is Open… (IMG42 and apps without New).
    OpenOnly,
    /// No start window: the app opens straight into its document window (SCN42's scan window).
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartTab {
    New,
    Recent,
}

impl StartLayout {
    /// Tabs on the right side, in order.
    pub fn tabs(self) -> &'static [StartTab] {
        match self {
            StartLayout::Create => &[StartTab::New, StartTab::Recent],
            StartLayout::OpenOnly => &[StartTab::Recent],
            StartLayout::Hidden => &[],
        }
    }
}

/// The tab the start window opens on: "Recent" when there are recent files (or no "New" tab), otherwise "New".
pub fn default_tab(layout: StartLayout, has_recent: bool) -> StartTab {
    if has_recent || layout != StartLayout::Create {
        StartTab::Recent
    } else {
        StartTab::New
    }
}

/// English source titles of the start window, translated by each host's catalog.
pub mod words {
    pub const NEW_TAB: &str = "New";
    pub const RECENT_TAB: &str = "Recent";
    pub const OPEN: &str = "Open…";
    pub const SEARCH: &str = "Search recent files";
    pub const EMPTY: &str = "Files you open or save appear here.";
    pub const NO_MATCH: &str = "No recent files match the search.";
    pub const MISSING: &str = "Missing";
    pub const TODAY: &str = "Today";
    pub const YESTERDAY: &str = "Yesterday";
    pub const LANGUAGE: &str = "Language";
    pub const RESTART: &str = "Applies after restart";
    pub const TEMPLATES: &str = "Templates";
}

/// The app's name on the start window (the suite's product names).
pub fn app_title(app: &str) -> &'static str {
    match app {
        "DOC42" => "Documents",
        "XLS42" => "Spreadsheets",
        "PPT42" => "Presentations",
        "PDF42" => "PDF",
        "IMG42" => "Images",
        "SCN42" => "Scans",
        "LBL42" => "Labels",
        _ => "off42",
    }
}

/// One line about the app under its name.
pub fn tagline(app: &str) -> &'static str {
    match app {
        "DOC42" => "Write and format documents",
        "XLS42" => "Tables, formulas and charts",
        "PPT42" => "Slides and slide shows",
        "PDF42" => "Read, mark up and sign PDF files",
        "IMG42" => "View and edit pictures",
        "SCN42" => "Scan paper to PDF and pictures",
        "LBL42" => "Labels on A4 sheets and label printers",
        _ => "",
    }
}

/// Title of the primary "New …" button.
pub fn new_title(app: &str) -> &'static str {
    match app {
        "XLS42" => "New spreadsheet",
        "PPT42" => "New presentation",
        "LBL42" => "New label",
        "SCN42" => "New scan",
        _ => "New document",
    }
}

/// Title of the blank-document card, the first card of the "New" tab.
pub fn blank_title(app: &str) -> &'static str {
    match app {
        "XLS42" => "Blank spreadsheet",
        "PPT42" => "Blank presentation",
        "LBL42" => "Blank label",
        _ => "Blank document",
    }
}

/// One row of the "Recent" tab.
#[derive(Clone, Debug, PartialEq)]
pub struct RecentRow {
    pub path: PathBuf,
    pub name: String,
    pub folder: String,
    pub modified: Option<SystemTime>,
}

impl RecentRow {
    pub fn new(path: &Path) -> Self {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
        let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        Self { path: path.to_path_buf(), name, folder, modified }
    }
    /// Whether the file is still there.
    pub fn exists(&self) -> bool {
        self.modified.is_some()
    }
}

/// Recent rows whose name or folder contains every word of `query`, ignoring case, in recent-list order.
pub fn recent_rows(paths: &[PathBuf], query: &str) -> Vec<RecentRow> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    paths
        .iter()
        .map(|p| RecentRow::new(p))
        .filter(|row| {
            let haystack = format!("{}\n{}", row.name, row.folder).to_lowercase();
            words.iter().all(|w| haystack.contains(w.as_str()))
        })
        .collect()
}

/// When a file was last changed, as the start window shows it: "Today, 14:05", "Yesterday, 09:30" or the date.
/// `translate` maps the English words "Today" and "Yesterday".
pub fn format_modified(modified: SystemTime, now: SystemTime, translate: impl Fn(&str) -> String) -> String {
    use chrono::{DateTime, Local};
    let (when, today): (DateTime<Local>, DateTime<Local>) = (modified.into(), now.into());
    let days = today.date_naive().signed_duration_since(when.date_naive()).num_days();
    match days {
        0 => format!("{}, {}", translate(words::TODAY), when.format("%H:%M")),
        1 => format!("{}, {}", translate(words::YESTERDAY), when.format("%H:%M")),
        _ => when.format("%Y-%m-%d").to_string(),
    }
}

/// What a click or key on the start window asks the host to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartChoice {
    /// A blank document (the primary button, Ctrl+N or the first card).
    Blank,
    /// A template by its id.
    Template(String),
    /// Show the Open dialog (Ctrl+O).
    Open,
    /// Open a recent file.
    Recent(PathBuf),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn layouts_choose_tabs_and_the_default_tab() {
        assert_eq!(StartLayout::Create.tabs(), &[StartTab::New, StartTab::Recent]);
        assert_eq!(StartLayout::OpenOnly.tabs(), &[StartTab::Recent]);
        assert!(StartLayout::Hidden.tabs().is_empty());
        assert_eq!(default_tab(StartLayout::Create, false), StartTab::New);
        assert_eq!(default_tab(StartLayout::Create, true), StartTab::Recent);
        // Without a "New" tab the window always opens on "Recent", even with nothing in it.
        assert_eq!(default_tab(StartLayout::OpenOnly, false), StartTab::Recent);
    }

    #[test]
    fn every_app_has_a_name_a_line_and_a_new_title() {
        for app in ["DOC42", "XLS42", "PPT42", "PDF42", "IMG42", "SCN42", "LBL42"] {
            assert_ne!(app_title(app), "off42", "{app}");
            assert!(!tagline(app).is_empty(), "{app}");
            assert!(new_title(app).starts_with("New "), "{app}");
            assert!(blank_title(app).starts_with("Blank "), "{app}");
        }
        assert_eq!(new_title("LBL42"), "New label");
        assert_eq!(blank_title("XLS42"), "Blank spreadsheet");
    }

    #[test]
    fn recent_rows_show_name_folder_and_date_and_filter_by_every_word() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("Quarterly report.docx");
        let notes = dir.path().join("notes.txt");
        std::fs::write(&report, b"x").unwrap();
        std::fs::write(&notes, b"y").unwrap();
        let gone = dir.path().join("gone.docx");
        let paths = vec![report.clone(), notes.clone(), gone.clone()];
        let all = recent_rows(&paths, "");
        assert_eq!(all.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Quarterly report.docx", "notes.txt", "gone.docx"]);
        assert_eq!(all[0].folder, dir.path().display().to_string());
        assert!(all[0].exists() && !all[2].exists(), "a missing file has no date");
        assert_eq!(recent_rows(&paths, "QUARTERLY rep").len(), 1);
        assert_eq!(recent_rows(&paths, "docx").len(), 2);
        // The folder counts too: every row lives in the temporary folder.
        let folder_word = dir.path().file_name().unwrap().to_string_lossy().to_lowercase();
        assert_eq!(recent_rows(&paths, &folder_word).len(), 3);
        assert!(recent_rows(&paths, "report zzz").is_empty());
    }

    #[test]
    fn modified_dates_read_today_yesterday_or_the_date() {
        use chrono::{Local, TimeZone};
        let noon = Local.with_ymd_and_hms(2026, 3, 12, 12, 0, 0).unwrap();
        let now: SystemTime = noon.into();
        let tr = |s: &str| format!("<{s}>");
        assert_eq!(format_modified(now - Duration::from_secs(3600), now, tr), "<Today>, 11:00");
        assert_eq!(format_modified(now - Duration::from_secs(86_400), now, tr), "<Yesterday>, 12:00");
        assert_eq!(format_modified(now - Duration::from_secs(5 * 86_400), now, tr), "2026-03-07");
    }
}
