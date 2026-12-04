//! The start window on the egui host with small stand-in apps: tabs, the default tab, template cards that reach
//! the app, the Open-only layout (IMG42) and apps without a start window (SCN42).
use crate::testing::{check_start_window, harness, harness_with_recent};
use egui_kittest::kittest::{NodeT as _, Queryable};
use std::path::Path;
use suite42_app::start::{StartLayout, StartTab, TemplateCard, TemplateFilter};
use suite42_app::App;

struct Stand {
    name: &'static str,
    new: bool,
    layout: Option<StartLayout>,
    templates: Vec<(&'static str, &'static str)>,
    made: Vec<String>,
    blank: usize,
    /// A two-way shelf filter (index into the shelves) and a long size list, like LBL42's.
    filters: bool,
    shelf: usize,
    size: usize,
    /// Cards worked out in the background: shown as pending for this many more questions.
    pending: std::cell::Cell<u32>,
}

impl Stand {
    fn new(name: &'static str) -> Self {
        Self { name, new: true, layout: None, templates: vec![], made: vec![], blank: 0, filters: false, shelf: 0, size: 0, pending: Default::default() }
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
    fn template_filters(&self) -> Vec<TemplateFilter> {
        if !self.filters {
            return vec![];
        }
        vec![
            TemplateFilter { id: "shelf".into(), label: "Shelf".into(), options: vec!["Home".into(), "Work".into()], selected: self.shelf },
            TemplateFilter { id: "size".into(), label: "Label size".into(), options: (1..=6).map(|n| format!("{n}0 mm")).collect(), selected: self.size },
        ]
    }
    fn set_template_filter(&mut self, id: &str, index: usize) {
        match id {
            "shelf" => self.shelf = index,
            _ => self.size = index,
        }
    }
    fn template_note(&self) -> Option<String> {
        (self.filters && self.size > 0).then(|| format!("Do not fit {}0 mm: Jars", self.size + 1))
    }
    fn templates_pending(&self) -> bool {
        let left = self.pending.get();
        self.pending.set(left.saturating_sub(1));
        left > 0
    }
    fn templates(&self) -> Vec<TemplateCard> {
        if self.pending.get() > 0 {
            return vec![];
        }
        self.templates.iter().skip(if self.filters { self.shelf } else { 0 }).map(|(id, title)| TemplateCard { id: (*id).into(), title: (*title).into(), description: format!("About {title}"), detail: String::new() }).collect()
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
    // The blank card in the New tab carries the primary action's name, as on the Mac.
    let cards = h.get_by_label("Templates").rect();
    h.get_all_by_label("New Document").find(|n| cards.contains_rect(n.rect())).expect("the blank card").click();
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
    h.get_all_by_label("New Document").find(|n| panel.contains_rect(n.rect())).expect("primary button").click();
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
    h.get_by_label_contains("Nothing found");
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
    assert!(h.query_all_by_label("New Document").next().is_none(), "Open… is the primary button");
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

/// Filters above the cards (LBL42's shelf, print target, printer and label size): segmented choices and drop-downs
/// that reach the app, change the cards and show the app's note under them.
#[test]
fn template_filters_change_the_cards_and_show_the_note() {
    let mut app = Stand::new("LBL42");
    app.templates = vec![("jars", "Jars"), ("moving", "Moving boxes")];
    app.filters = true;
    let mut h = harness(Box::new(app), None, false);
    check_start_window(&mut h, None, "filters");
    h.get_by_label("New").click();
    h.run_steps(3);
    assert!(h.query_all_by_label("Jars").next().is_some());
    let home = h.get_by_label("Home");
    assert_eq!(home.accesskit_node().toggled(), Some(eframe::egui::accesskit::Toggled::True), "the chosen shelf is shown as selected");
    h.get_by_label("Work").click();
    h.run_steps(4);
    assert!(h.query_all_by_label("Jars").next().is_none(), "the other shelf's cards");
    assert!(h.query_all_by_label("Moving boxes").next().is_some());
    check_start_window(&mut h, None, "filtered");
    // The size list is a drop-down; a size the cards do not fit names them under the grid.
    h.get_by_label("New").click();
    h.run_steps(3);
    h.get_by_role_and_label(eframe::egui::accesskit::Role::ComboBox, "Label size").click();
    h.run_steps(3);
    h.get_by_label("30 mm").click();
    h.run_steps(4);
    h.get_by_label_contains("Do not fit 30 mm");
    h.get_by_label("Moving boxes").click();
    h.run_steps(3);
    assert!(h.state().app().text().contains("moving"), "a filtered card opens its template: {}", h.state().app().text());
}

/// Cards an app works out in the background (LBL42's roll gallery): the New tab says it is preparing them, keeps
/// asking, and shows the cards when they are ready.
#[test]
fn pending_templates_appear_when_ready() {
    let mut app = Stand::new("LBL42");
    app.templates = vec![("jars", "Jars")];
    app.pending.set(40);
    let mut h = harness(Box::new(app), None, false);
    h.get_by_label("New").click();
    h.run_steps(1);
    assert!(h.query_all_by_label_contains("Preparing preview").next().is_some(), "the tab says the cards are coming");
    assert!(h.query_all_by_label("Jars").next().is_none());
    h.run_steps(60);
    assert!(h.query_all_by_label("Jars").next().is_some(), "the cards arrive without a click");
    assert!(h.query_all_by_label_contains("Preparing preview").next().is_none());
}
