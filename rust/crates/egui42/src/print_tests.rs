//! Linux printing of scene jobs: XLS42/PPT42-style jobs ready at once and IMG42/SCN42-style jobs prepared in the
//! background both open the print dialog over a PDF of their pages, and that PDF goes to `lp`.
use super::*;
use crate::testing::{egui_kittest::kittest::Queryable, harness};
use std::sync::Mutex;
use suite42_app::{CanvasScene, PrintGeometry, PrintJob, PrintPage, SceneItem, Viewport};

static PRINTED: Mutex<Vec<(Vec<String>, Vec<u8>)>> = Mutex::new(Vec::new());
/// The tests share `PRINTED`; they run one at a time so each reads its own job.
static SERIAL: Mutex<()> = Mutex::new(());
fn printers() -> (Vec<String>, Option<String>) {
    (vec!["Office".into()], Some("Office".into()))
}
fn submit(args: &[String]) -> Result<String, String> {
    let bytes = std::fs::read(args.last().unwrap()).unwrap();
    PRINTED.lock().unwrap().push((args.to_vec(), bytes));
    Ok("request id is Office-1".into())
}

fn pages(count: usize) -> Vec<PrintPage> {
    (0..count)
        .map(|i| PrintPage {
            geometry: PrintGeometry {
                width_twips: 12240,
                height_twips: 15840,
                margin_left_twips: 720,
                margin_top_twips: 720,
                margin_right_twips: 720,
                margin_bottom_twips: 720,
            },
            scene: CanvasScene {
                viewport: Viewport::default(),
                items: vec![SceneItem::Text { x: 0., y: 0., text: format!("Page {}", i + 1), color: [0; 3] }],
            },
        })
        .collect()
}

/// Prints three scene pages: at once (`print_job`), or after `action` in the background.
struct Printing {
    background: bool,
    pending: Option<PrintJob>,
}

impl App for Printing {
    fn name(&self) -> &'static str {
        if self.background { "IMG42" } else { "XLS42" }
    }
    fn extension(&self) -> &'static str {
        "txt"
    }
    fn format_name(&self) -> &'static str {
        "Test document"
    }
    fn actions(&self) -> &'static [(u16, &'static str)] {
        &[]
    }
    fn items(&self) -> Vec<String> {
        Vec::new()
    }
    fn text(&self) -> String {
        String::new()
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
    fn default_print_command(&self) -> Option<u16> {
        Some(62)
    }
    fn print_job(&self, id: u16) -> Option<PrintJob> {
        (id == 62 && !self.background).then(|| PrintJob::Scenes(pages(3)))
    }
    fn action(&mut self, id: u16) -> Result<(), String> {
        assert!(id == 62 && self.background, "only the background job runs as an action");
        self.pending = Some(PrintJob::ActualSizeScenes(pages(3)));
        Ok(())
    }
    fn take_pending_print_job(&mut self) -> Option<Result<PrintJob, String>> {
        self.pending.take().map(Ok)
    }
}

fn print(background: bool) -> (Vec<String>, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sheet.txt");
    std::fs::write(&file, "x").unwrap();
    let mut window = harness(Box::new(Printing { background, pending: None }), Some(&file), false);
    window.state_mut().set_spooler(crate::print::Spooler { printers, submit });
    crate::testing::open_main_menu(&mut window);
    window.get_all_by_label_contains("Print").last().unwrap().click();
    window.run_steps(4);
    assert_eq!(window.state().print_dialog_pages(), Some(3), "the dialog shows the job's pages");
    window.get_by_role_and_label(egui::accesskit::Role::Button, "Print").click();
    window.run_steps(3);
    assert_eq!(window.state().print_dialog_pages(), None);
    let mut printed = PRINTED.lock().unwrap();
    let index = printed.iter().position(|(args, _)| args.contains(&"sheet.txt".to_string())).expect("a job went to lp");
    printed.remove(index)
}

#[test]
fn scene_jobs_print_as_pdf_through_cups() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (args, pdf) = print(false);
    assert!(args.contains(&"fit-to-page".to_string()), "pages of scenes fit the paper: {args:?}");
    let doc = lopdf::Document::load_mem(&pdf).unwrap();
    assert_eq!(doc.get_pages().len(), 3);
    assert!(doc.extract_text(&[1, 2, 3]).unwrap().contains("Page 3"));
}

#[test]
fn background_print_jobs_open_the_dialog_when_ready() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (args, pdf) = print(true);
    assert!(args.contains(&"print-scaling=none".to_string()), "actual-size scenes stay at 100 %: {args:?}");
    assert_eq!(lopdf::Document::load_mem(&pdf).unwrap().get_pages().len(), 3);
}
