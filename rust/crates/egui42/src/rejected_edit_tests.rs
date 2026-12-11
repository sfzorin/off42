use super::*;
use crate::testing::{egui_kittest::kittest::Queryable, egui_kittest::Harness, harness};
use doc42_core::rich::{Block, State};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Default)]
enum Content {
    #[default]
    Text,
    Grid,
    Slides,
    Rich(Box<State>),
}

#[derive(Default)]
struct RejectingDocument {
    text: String,
    content: Content,
    update: Rc<Cell<bool>>,
}

impl App for RejectingDocument {
    fn name(&self) -> &'static str {
        match self.content {
            Content::Grid => "XLS42",
            Content::Slides => "PPT42",
            _ => "DOC42",
        }
    }
    fn extension(&self) -> &'static str {
        "rs"
    }
    fn format_name(&self) -> &'static str {
        "Test document"
    }
    fn actions(&self) -> &'static [(u16, &'static str)] {
        &[]
    }
    fn items(&self) -> Vec<String> {
        if matches!(self.content, Content::Slides) {
            vec!["One".into(), "Two".into()]
        } else {
            Vec::new()
        }
    }
    fn text(&self) -> String {
        self.text.clone()
    }
    fn status(&self) -> String {
        String::new()
    }
    fn dirty(&self) -> bool {
        false
    }
    fn can_undo(&self) -> bool {
        true
    }
    fn can_redo(&self) -> bool {
        false
    }
    fn supports_new(&self) -> bool {
        true
    }
    fn open(&mut self, path: &Path) -> Result<(), String> {
        self.text = display_name(path);
        Ok(())
    }
    fn new_document(&mut self) -> Result<(), String> {
        self.text.clear();
        Ok(())
    }
    fn save(&mut self, _: &Path) -> Result<(), String> {
        panic!("saved a rejected edit")
    }
    fn edit(&mut self, _: String) -> Result<(), String> {
        Err("Invalid text".into())
    }
    fn edit_paragraph(&mut self, _: u64, _: &str) -> Result<(), String> {
        Err("Invalid paragraph".into())
    }
    fn document_body(&self) -> Option<&State> {
        if let Content::Rich(state) = &self.content {
            Some(state)
        } else {
            None
        }
    }
    fn canvas_scene(&self) -> Option<suite42_app::CanvasScene> {
        matches!(self.content, Content::Slides).then(Default::default)
    }
    fn action(&mut self, _: u16) -> Result<(), String> {
        panic!("ran a command with a rejected edit")
    }
    fn select(&mut self, _: usize) {
        panic!("left the rejected edit")
    }
    fn poll_background(&mut self) -> bool {
        self.update.replace(false)
    }
    fn table(&self) -> Option<Vec<Vec<String>>> {
        matches!(self.content, Content::Grid).then(|| vec![vec![self.text()]])
    }
    fn selected_cell(&self) -> Option<(usize, usize)> {
        matches!(self.content, Content::Grid).then_some((0, 0))
    }
    fn grid_sheets(&self) -> Option<(Vec<String>, usize)> {
        matches!(self.content, Content::Grid)
            .then(|| (vec!["First sheet".into(), "Second sheet".into()], 0))
    }
    fn select_cell(&mut self, _: usize, _: usize) {
        panic!("switched cell after rejection")
    }
    fn select_grid_sheet(&mut self, _: usize) {
        panic!("switched sheet after rejection")
    }
    fn file_actions(&self) -> &'static [suite42_app::FileAction] {
        &[suite42_app::FileAction {
            id: 100,
            title: "Insert image",
            save: false,
            extension: "png",
            format: "PNG",
            pattern: "*.png",
        }]
    }
    fn file_action(&mut self, _: u16, _: &Path) -> Result<(), String> {
        panic!("inserted into the old model")
    }
}

fn source(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(name)
}

fn shortcut(window: &mut Harness<'static, Host>, key: Key) {
    window.key_press_modifiers(Modifiers::CTRL | Modifiers::COMMAND, key);
    window.run_steps(3);
}

fn type_draft(window: &mut Harness<'static, Host>, field: &str) {
    window.get_by_label(field).focus();
    window.run_steps(2);
    window.get_by_label(field).type_text("rejected");
    window.run_steps(2);
}

fn assert_draft(window: &Harness<'static, Host>) {
    assert!(window.state().text_edited);
    assert!(window.state().text.contains("rejected"));
    assert_eq!(window.state().app.text(), "ui.rs");
}

#[test]
fn rejected_text_survives_commands_background_cancel_and_failed_save() {
    let app = RejectingDocument::default();
    let update = app.update.clone();
    let mut window = harness(Box::new(app), Some(&source("ui.rs")), false);
    type_draft(&mut window, "Document text");
    update.set(true);
    window.get_by_label("Undo").click();
    window.run_steps(3);
    assert_draft(&window);
    assert_eq!(window.state().snack_text().as_deref(), Some("Invalid text"));

    window.state_mut().file_action(100);
    assert!(window.state().files.is_none());
    window.state_mut().file_chosen(
        Purpose::Action {
            id: 100,
            save: false,
            values: None,
        },
        source("x.png"),
        None,
        None,
    );
    assert_draft(&window);

    shortcut(&mut window, Key::N);
    window.get_by_label("Cancel").click();
    window.run_steps(3);
    assert_draft(&window);
    shortcut(&mut window, Key::Q);
    window.get_all_by_label("Save").last().unwrap().click();
    window.run_steps(3);
    assert_draft(&window);
    assert!(!window.state().close_approved);
    assert!(window.state().pending_document.is_none());

    window
        .state_mut()
        .file_chosen(Purpose::Open, source("missing-document.rs"), None, None);
    window.run_steps(3);
    window.get_by_label("Don't Save").click();
    window.run_steps(3);
    assert_draft(&window);

    shortcut(&mut window, Key::O);
    window.get_by_label("files.rs").click();
    window.run_steps(2);
    window.get_all_by_label("Open").last().unwrap().click();
    window.run_steps(3);
    window.get_by_label("Don't Save").click();
    window.run_steps(3);
    assert_eq!(window.state().text, "files.rs");

    type_draft(&mut window, "Document text");
    shortcut(&mut window, Key::N);
    window.get_by_label("Don't Save").click();
    window.run_steps(3);
    assert!(window.state().text.is_empty());
    type_draft(&mut window, "Document text");
    shortcut(&mut window, Key::Q);
    window.get_all_by_label("Save").last().unwrap().click();
    window.run_steps(3);
    assert!(
        window.state().files.is_none(),
        "invalid draft in an untitled document"
    );
    assert!(window.state().text.contains("rejected"));
    shortcut(&mut window, Key::Q);
    window.get_by_label("Don't Save").click();
    window.run_steps(3);
    assert!(window.state().close_approved);
}

#[test]
fn rejected_formula_survives_enter_cell_click_and_sheet_change() {
    let app = RejectingDocument {
        content: Content::Grid,
        ..Default::default()
    };
    let mut window = harness(Box::new(app), Some(&source("ui.rs")), false);
    type_draft(&mut window, "Formula bar");
    window.key_press(Key::Enter);
    window.run_steps(2);
    assert_draft(&window);
    window.get_by_label("Cells").click();
    window.run_steps(3);
    assert_draft(&window);
    window.get_by_label("Second sheet").click();
    window.run_steps(3);
    assert_draft(&window);
}

#[derive(Default)]
struct FormulaGridApp {
    sheet: usize,
    selected: (usize, usize),
    cells: std::collections::BTreeMap<(usize, usize, usize), String>,
}

impl App for FormulaGridApp {
    fn name(&self) -> &'static str { "XLS42" }
    fn extension(&self) -> &'static str { "xlsx" }
    fn format_name(&self) -> &'static str { "Spreadsheet" }
    fn actions(&self) -> &'static [(u16, &'static str)] { &[] }
    fn items(&self) -> Vec<String> { Vec::new() }
    fn text(&self) -> String {
        self.cells.get(&(self.sheet, self.selected.0, self.selected.1)).cloned().unwrap_or_default()
    }
    fn status(&self) -> String { String::new() }
    fn dirty(&self) -> bool { false }
    fn can_undo(&self) -> bool { false }
    fn can_redo(&self) -> bool { false }
    fn supports_new(&self) -> bool { true }
    fn open(&mut self, _: &Path) -> Result<(), String> { Ok(()) }
    fn new_document(&mut self) -> Result<(), String> { Ok(()) }
    fn save(&mut self, _: &Path) -> Result<(), String> { Ok(()) }
    fn edit(&mut self, s: String) -> Result<(), String> {
        self.cells.insert((self.sheet, self.selected.0, self.selected.1), s);
        Ok(())
    }
    fn action(&mut self, _: u16) -> Result<(), String> { Ok(()) }
    fn select(&mut self, _: usize) {}
    fn table(&self) -> Option<Vec<Vec<String>>> {
        Some((0..4).map(|r| (0..4).map(|c| self.cells.get(&(self.sheet, r, c)).cloned().unwrap_or_default()).collect()).collect())
    }
    fn selected_cell(&self) -> Option<(usize, usize)> { Some(self.selected) }
    fn select_cell(&mut self, row: usize, column: usize) { self.selected = (row, column); }
    fn grid_sheets(&self) -> Option<(Vec<String>, usize)> {
        Some((vec!["Main".into(), "Лист 2".into()], self.sheet))
    }
    fn select_grid_sheet(&mut self, sheet: usize) { self.sheet = sheet; }
}

#[test]
fn rejected_formula_point_mode_enters_on_equals_arrows_and_cross_sheet() {
    let mut app = FormulaGridApp::default();
    app.cells.insert((0, 0, 1), "10".into());
    app.cells.insert((1, 2, 2), "25".into());
    let mut window = harness(Box::new(app), Some(&source("ui.rs")), false);

    // Pressing '=' directly on the grid (without clicking the formula bar) enters formula point mode.
    window.event(egui::Event::Text("=".into()));
    window.run_steps(3);
    assert_eq!(window.state().text, "=");
    assert!(window.state().text_edited);

    // ArrowRight points to B1 on the current sheet.
    window.key_press(Key::ArrowRight);
    window.run_steps(2);
    assert_eq!(window.state().text, "=B1");

    // Typing '+' on the keyboard (without re-clicking the formula bar!) appends '+' and re-arms point mode.
    window.event(egui::Event::Text("+".into()));
    window.run_steps(2);
    assert_eq!(window.state().text, "=B1+");

    // Clicking a row header ("нажать на строчки") inserts a whole-row reference 3:3, and clicking a column header replaces it with C:C.
    let grid_min = window.get_by_label("Cells").rect().min;
    let click_at = |w: &mut egui_kittest::Harness<'_, Host>, pos: egui::Pos2| {
        w.input_mut().events.push(egui::Event::PointerMoved(pos));
        w.step();
        w.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        w.step();
        w.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        w.run_steps(2);
    };
    click_at(&mut window, grid_min + egui::Vec2::new(20.0, 24.0 * 3.0 + 12.0));
    assert_eq!(window.state().text, "=B1+3:3");
    click_at(&mut window, grid_min + egui::Vec2::new(46.0 + 250.0, 12.0));
    assert_eq!(window.state().text, "=B1+C:C");

    window.event(egui::Event::Text("+".into()));
    window.run_steps(2);
    assert_eq!(window.state().text, "=B1+C:C+");

    window.get_by_label("Лист 2").click();
    window.run_steps(3);
    assert_eq!(window.state().text, "=B1+C:C+");
    assert_eq!(window.state().app.grid_sheets().unwrap().1, 1);

    // Clicking cell C3 on 'Лист 2' inserts a quoted cross-sheet reference, and Enter commits back to Main!A1.
    click_at(&mut window, grid_min + egui::Vec2::new(46.0 + 250.0, 24.0 * 3.0 + 12.0));
    assert_eq!(window.state().text, "=B1+C:C+'Лист 2'!C3");
    window.key_press(Key::Enter);
    window.run_steps(3);
    assert!(!window.state().text_edited);
    assert_eq!(window.state().app.grid_sheets().unwrap().1, 0);
    assert_eq!(window.state().app.selected_cell(), Some((1, 0)));
    window.state_mut().app.select_cell(0, 0);
    assert_eq!(window.state().app.text(), "=B1+C:C+'Лист 2'!C3");
}

#[test]
fn rejected_slide_text_survives_blur_and_thumbnail_selection() {
    let app = RejectingDocument {
        content: Content::Slides,
        ..Default::default()
    };
    let mut window = harness(Box::new(app), Some(&source("ui.rs")), false);
    type_draft(&mut window, "Slide text");
    window.get_by_label("Slide 2").click();
    window.run_steps(3);
    assert_draft(&window);
    assert_eq!(window.state().snack_text().as_deref(), Some("Invalid text"));
}

#[test]
fn escape_cancels_review_and_preserves_rejected_paragraph() {
    let mut rich = State::default();
    let Block::Paragraph(paragraph) = &mut rich.blocks[0] else {
        unreachable!()
    };
    paragraph.runs[0].text = "Original paragraph".into();
    let app = RejectingDocument {
        content: Content::Rich(Box::new(rich)),
        ..Default::default()
    };
    let update = app.update.clone();
    let mut window = harness(Box::new(app), Some(&source("ui.rs")), false);
    window.get_by_label("Original paragraph").click();
    window.run_steps(3);
    window.event(egui::Event::Text("rejected".into()));
    window.run_steps(2);
    assert!(window.state().modified(), "the draft marks the document modified");
    shortcut(&mut window, Key::N);
    window.get_by_label("Don't Save");
    update.set(true);
    window.key_press(Key::Escape);
    window.run_steps(3);
    assert!(window.state().pending_document.is_none());
    assert!(window.state().modified(), "the draft marks the document modified");
    let (id, draft) = window
        .state_mut()
        .document_body
        .take_edit()
        .expect("retained paragraph");
    assert_eq!(id, 1);
    assert!(draft.contains("rejected"));
}
