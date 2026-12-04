#![cfg(feature = "kittest")]

use egui42::testing::egui_kittest::kittest::Queryable;
use std::{cell::Cell, path::Path, rc::Rc};
use suite42_app::App;

struct TestImage(Rc<Cell<usize>>);

impl App for TestImage {
    fn name(&self) -> &'static str {
        "IMG42"
    }
    fn extension(&self) -> &'static str {
        "png"
    }
    fn format_name(&self) -> &'static str {
        "PNG"
    }
    fn actions(&self) -> &'static [(u16, &'static str)] {
        &[]
    }
    fn items(&self) -> Vec<String> {
        vec![]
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
        true
    }
    fn can_redo(&self) -> bool {
        false
    }
    fn open(&mut self, _: &Path) -> Result<(), String> {
        Ok(())
    }
    fn save(&mut self, _: &Path) -> Result<(), String> {
        unreachable!()
    }
    fn edit(&mut self, _: String) -> Result<(), String> {
        unreachable!()
    }
    fn select(&mut self, _: usize) {}
    fn action(&mut self, _: u16) -> Result<(), String> {
        Ok(())
    }
    fn has_image(&self) -> bool {
        true
    }
    fn image(&self) -> Option<(u32, u32, Vec<u8>)> {
        self.0.set(self.0.get() + 1);
        Some((2, 2, vec![255; 16]))
    }
}

#[test]
fn linux_window_reuses_image_pixels_until_an_edit() {
    let reads = Rc::new(Cell::new(0));
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../win42/fixtures/ocr-english.png");
    let mut window =
        egui42::testing::harness(Box::new(TestImage(reads.clone())), Some(&fixture), false);
    assert_eq!(reads.get(), 1, "the first frame loaded its image");
    reads.set(0);
    window.run_steps(10);
    assert_eq!(
        reads.get(),
        0,
        "repainting an unchanged image requested new pixels"
    );
    window.get_by_label("Undo").click();
    window.run_steps(3);
    assert_eq!(
        reads.get(),
        1,
        "a model change must refresh the displayed image once"
    );
}
