//! The start window on the egui host with small stand-in apps: the approved single window (buttons on the left, one
//! flat recent list with pins on the right), the separate templates window, the Open-only layout (IMG42) and apps
//! without a start window.
use crate::testing::{check_start_window, harness, harness_with_recent};
use egui_kittest::kittest::{NodeT as _, Queryable};
use std::path::Path;
use suite42_app::start::{StartLayout, TemplateCard, TemplateFilter};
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

/// Open the templates window from the start window's "New from Template…" button.
fn open_templates(h: &mut egui_kittest::Harness<'static, crate::Host>) {
    let panel = h.get_by_label("Start panel").rect();
    h.get_all_by_label(&crate::testing::tr("New from Template…")).find(|n| panel.contains_rect(n.rect())).expect("From Template button").click();
    h.run_steps(4);
    assert!(h.state().templates_window, "the templates window opens");
}

#[test]
fn from_template_opens_the_templates_window_with_the_blank_card_then_the_templates() {
    let mut app = Stand::new("PPT42");
    app.templates = vec![("midnight", "Midnight"), ("forest", "Forest")];
    let mut h = harness(Box::new(app), None, false);
    assert!(h.state().home);
    check_start_window(&mut h, None, "templates");
    open_templates(&mut h);
    let area = h.get_by_role_and_label(eframe::egui::accesskit::Role::List, "Templates").rect();
    let cards: Vec<String> = h
        .root()
        .children_recursive()
        .filter(|n| n.accesskit_node().role() == eframe::egui::accesskit::Role::Button && area.expand(1.0).contains_rect(n.rect()))
        .filter_map(|n| n.accesskit_node().label())
        .collect();
    assert_eq!(cards, ["New Presentation", "Midnight", "Forest"], "the blank card first, then the app's templates");
    // Choose a card, then Create.
    h.get_by_label("Forest").click();
    h.run_steps(3);
    h.get_by_label("Create").click();
    h.run_steps(4);
    assert!(!h.state().templates_window, "Create closes the templates window");
    assert!(!h.state().is_home(), "a template opens the document window");
    assert!(h.state().app().text().contains("forest"), "{}", h.state().app().text());
}

#[test]
fn cancel_leaves_the_start_window_and_ctrl_shift_n_opens_templates() {
    let mut app = Stand::new("DOC42");
    app.templates = vec![("letter", "Letter")];
    let mut h = harness(Box::new(app), None, false);
    h.key_press_modifiers(eframe::egui::Modifiers::COMMAND | eframe::egui::Modifiers::SHIFT, eframe::egui::Key::N);
    h.run_steps(4);
    assert!(h.state().templates_window, "Ctrl+Shift+N opens the templates window");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(!h.state().templates_window && h.state().is_home(), "Cancel returns to the start window");
    assert_eq!(h.state().app().text(), "made []");
}

#[test]
fn new_creates_a_document_at_once() {
    let mut h = harness(Box::new(Stand::new("DOC42")), None, false);
    let panel = h.get_by_label("Start panel").rect();
    h.get_all_by_label("New Document").find(|n| panel.contains_rect(n.rect())).expect("primary button").click();
    h.run_steps(3);
    assert!(!h.state().is_home(), "the primary button opens a new document without a picker");
    assert_eq!(h.state().app().text(), "made []", "no template was used");
    // Ctrl+N on the start window does the same.
    let mut k = harness(Box::new(Stand::new("XLS42")), None, false);
    k.key_press_modifiers(eframe::egui::Modifiers::COMMAND, eframe::egui::Key::N);
    k.run_steps(3);
    assert!(!k.state().is_home());
}

#[test]
fn recent_files_are_one_flat_list_with_pins_first_and_search() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Budget 2026.txt");
    let other = dir.path().join("Notes.txt");
    std::fs::write(&file, "x").unwrap();
    std::fs::write(&other, "y").unwrap();
    let mut h = harness_with_recent(Box::new(Stand::new("DOC42")), None, false, vec![file.clone(), other.clone()]);
    check_start_window(&mut h, Some(&file), "recent");
    // Pin the second row: it moves to the top and shows as pinned.
    let pin = crate::testing::tr("Pin");
    assert_eq!(h.get_all_by_label(&pin).count(), 2, "every row offers a pin");
    h.get_all_by_label(&pin).nth(1).unwrap().click();
    h.run_steps(3);
    assert_eq!(h.state().pinned, [other.clone()]);
    let order: Vec<f32> = ["Notes.txt", "Budget 2026.txt"].iter().map(|n| h.get_by_label_contains(n).rect().top()).collect();
    assert!(order[0] < order[1], "the pinned file is listed first");
    h.get_by_label(&crate::testing::tr("Unpin"));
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
fn image_viewer_starts_with_open_and_no_new() {
    let mut app = Stand::new("IMG42");
    app.new = false;
    let mut h = harness(Box::new(app), None, false);
    assert!(h.state().home);
    assert!(h.query_all_by_label("New Document").next().is_none(), "Open… is the primary button");
    assert!(h.query_all_by_label_contains("Template").next().is_none());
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
    open_templates(&mut h);
    assert!(h.query_all_by_label("Jars").next().is_some());
    let home = h.get_by_label("Home");
    assert_eq!(home.accesskit_node().toggled(), Some(eframe::egui::accesskit::Toggled::True), "the chosen shelf is shown as selected");
    h.get_by_label("Work").click();
    h.run_steps(4);
    assert!(h.query_all_by_label("Jars").next().is_none(), "the other shelf's cards");
    assert!(h.query_all_by_label("Moving boxes").next().is_some());
    // The size list is a drop-down; a size the cards do not fit names them under the grid.
    h.get_by_role_and_label(eframe::egui::accesskit::Role::ComboBox, "Label size").click();
    h.run_steps(3);
    h.get_by_label("30 mm").click();
    h.run_steps(4);
    h.get_by_label_contains("Do not fit 30 mm");
    // A double click creates from the card at once. The harness runs one 0.25 s frame per queued event, so both
    // clicks go into one frame's raw input to land inside the double-click delay.
    let pos = h.get_by_label("Moving boxes").rect().center();
    h.input_mut().events.push(eframe::egui::Event::PointerMoved(pos));
    for pressed in [true, false, true, false] {
        let event = eframe::egui::Event::PointerButton { pos, button: eframe::egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        h.input_mut().events.push(event);
    }
    h.run_steps(4);
    assert!(!h.state().templates_window, "a double click closes the templates window");
    assert!(h.state().app().text().contains("moving"), "a filtered card opens its template: {}", h.state().app().text());
}

/// Cards an app works out in the background (LBL42's roll gallery): the templates window says it is preparing them,
/// keeps asking, and shows the cards when they are ready.
#[test]
fn pending_templates_appear_when_ready() {
    let mut app = Stand::new("LBL42");
    app.templates = vec![("jars", "Jars")];
    app.pending.set(40);
    let mut h = harness(Box::new(app), None, false);
    open_templates(&mut h);
    assert!(h.query_all_by_label_contains("Preparing preview").next().is_some(), "the window says the cards are coming");
    assert!(h.query_all_by_label("Jars").next().is_none());
    h.run_steps(60);
    assert!(h.query_all_by_label("Jars").next().is_some(), "the cards arrive without a click");
    assert!(h.query_all_by_label_contains("Preparing preview").next().is_none());
}
