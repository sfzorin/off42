//! The start window on the egui host with small stand-in apps: tabs, the default tab, template cards that reach
//! the app, the Open-only layout (IMG42) and apps without a start window (SCN42).
use crate::testing::{check_start_window, harness, harness_with_recent};
use egui_kittest::kittest::Queryable;
use std::path::Path;
use suite42_app::start::{StartLayout, StartTab, TemplateCard};
use suite42_app::App;

struct Stand {
    name: &'static str,
    new: bool,
    layout: Option<StartLayout>,
    templates: Vec<(&'static str, &'static str)>,
    made: Vec<String>,
    blank: usize,
}

impl Stand {
    fn new(name: &'static str) -> Self {
        Self { name, new: true, layout: None, templates: vec![], made: vec![], blank: 0 }
    }
}

impl App for Stand {
    fn name(&self) -> &'static str {
        self.name
    }
    fn extension(&self) -> &'static str {
        "txt"
    }
    fn format_name(&self) -> &'static str {
        "Text"
    }
    fn actions(&self) -> &'static [(u16, &'static str)] {
        &[]
    }
    fn supports_new(&self) -> bool {
        self.new
    }
    fn new_document(&mut self) -> Result<(), String> {
        self.blank += 1;
        Ok(())
    }
    fn start_layout(&self) -> StartLayout {
        self.layout.unwrap_or(if self.new { StartLayout::Create } else { StartLayout::OpenOnly })
    }
    fn templates(&self) -> Vec<TemplateCard> {
        self.templates.iter().map(|(id, title)| TemplateCard { id: (*id).into(), title: (*title).into(), description: format!("About {title}") }).collect()
    }
    fn new_from_template(&mut self, id: &str) -> Result<(), String> {
        if !self.templates.iter().any(|t| t.0 == id) {
            return Err("unknown".into());
        }
        self.made.push(id.into());
        Ok(())
    }
    fn items(&self) -> Vec<String> {
        vec![]
    }
    fn text(&self) -> String {
        format!("made {:?}", self.made)
    }
    fn status(&self) -> String {
        String::new()
    }
    fn dirty(&self) -> bool {
        false
    }
    fn can_undo(&self) -> bool {
        false
    }
    fn can_redo(&self) -> bool {
        false
    }
    fn open(&mut self, _: &Path) -> Result<(), String> {
        Ok(())
    }
    fn save(&mut self, _: &Path) -> Result<(), String> {
        Ok(())
    }
    fn edit(&mut self, _: String) -> Result<(), String> {
        Ok(())
    }
    fn select(&mut self, _: usize) {}
    fn action(&mut self, _: u16) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn creating_apps_open_on_new_with_the_blank_card_then_their_templates() {
    let mut app = Stand::new("PPT42");
    app.templates = vec![("midnight", "Midnight"), ("forest", "Forest")];
    let mut h = harness(Box::new(app), None, false);
    assert!(h.state().home);
    assert_eq!(h.state().start_tab, StartTab::New, "no recent files: the New tab");
    check_start_window(&mut h, None, "templates");
    // A template card reaches the app and opens the document window.
    h.get_by_label("New").click();
    h.run_steps(3);
    h.get_by_label("Forest").click();
    h.run_steps(3);
    assert!(!h.state().is_home(), "a template opens the document window");
    assert!(h.state().app().text().contains("forest"), "{}", h.state().app().text());
}

#[test]
fn the_blank_card_and_the_primary_button_make_a_new_document() {
    let mut h = harness(Box::new(Stand::new("DOC42")), None, false);
    let before = h.state().app().text();
    h.get_by_label("Blank document").click();
    h.run_steps(3);
    assert!(!h.state().is_home());
    assert_eq!(h.state().app().text(), before, "no template was used");
    // Back home through the app mark, then the primary "New document" button.
    h.get_by_label("Home — Documents").click();
    h.run_steps(3);
    assert!(h.state().is_home());
    // The snackbar of the first New may still say "New document": click the button in the left column.
    let panel = h.get_by_label("Start panel").rect();
    let blank_before = h.state().app().text();
    h.get_all_by_label("New document").find(|n| panel.contains_rect(n.rect())).expect("primary button").click();
    h.run_steps(3);
    assert!(!h.state().is_home(), "the primary button opens a new document");
    assert_eq!(h.state().app().text(), blank_before);
}

#[test]
fn recent_files_make_the_window_open_on_recent() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Budget 2026.txt");
    std::fs::write(&file, "x").unwrap();
    let mut h = harness_with_recent(Box::new(Stand::new("DOC42")), None, false, vec![file.clone()]);
    assert_eq!(h.state().start_tab, StartTab::Recent, "recent files: the window opens on Recent");
    check_start_window(&mut h, Some(&file), "recent");
    // Clicking a row opens it.
    let mut opened = harness_with_recent(Box::new(Stand::new("DOC42")), None, false, vec![file.clone()]);
    opened.get_by_label_contains("Budget 2026.txt").click();
    opened.run_steps(3);
    assert!(!opened.state().is_home(), "a recent row opens the file");
    assert_eq!(opened.state().path.as_deref(), Some(file.as_path()));
    // The search filters by name and folder.
    h.get_by_label("Search recent files").click();
    h.run_steps(2);
    h.get_by_label("Search recent files").type_text("zzz");
    h.run_steps(3);
    assert!(h.query_all_by_label_contains("Budget 2026.txt").next().is_none(), "a search that matches nothing hides the row");
    h.get_by_label_contains("No recent files match");
}

#[test]
fn image_viewer_has_no_new_tab_and_opens_with_open() {
    let mut app = Stand::new("IMG42");
    app.new = false;
    let mut h = harness(Box::new(app), None, false);
    assert!(h.state().home);
    assert_eq!(h.state().start_tab, StartTab::Recent);
    assert!(h.query_all_by_label("New").next().is_none(), "IMG42 has no New tab");
    assert!(h.query_all_by_label("Templates").next().is_none());
    assert!(h.query_all_by_label("New document").next().is_none(), "Open… is the primary button");
    check_start_window(&mut h, None, "open only");
}

#[test]
fn apps_without_a_start_window_open_their_document_window() {
    let mut app = Stand::new("SCN42");
    app.layout = Some(StartLayout::Hidden);
    let h = harness(Box::new(app), None, false);
    assert!(!h.state().is_home());
    assert!(h.query_all_by_label("Start panel").next().is_none());
    assert_eq!(h.state().app().text(), "made []");
}

#[test]
fn start_window_draws_in_the_dark_theme() {
    let mut app = Stand::new("XLS42");
    app.templates = vec![("budget", "Budget")];
    let mut h = harness(Box::new(app), None, true);
    check_start_window(&mut h, None, "dark");
}
