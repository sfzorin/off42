//! The app status badge and app inspector sections (`App::status_badge`, `App::info_sections`) on the egui host,
//! with a stand-in app: the badge shows after the status text, a click tells the app and opens the inspector's
//! Document tab at the named section, and groups start collapsed or expanded as the app asks.
use crate::testing::{harness, shot};
use egui_kittest::kittest::{NodeT as _, Queryable};
use std::cell::Cell;
use std::path::Path;
use suite42_app::{App, BadgeTint, InfoGroup, InfoSection, StatusBadge};

#[derive(Default)]
struct Stand {
    clicks: Cell<u32>,
    reveals: bool,
}

impl App for Stand {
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
    fn status_badge(&self) -> Option<StatusBadge> {
        Some(StatusBadge {
            text: "AI generated · Midjourney".into(),
            icon: "magic",
            tint: BadgeTint::Accent,
            tooltip: "Show provenance in Info".into(),
            trailing: Some(("seal", BadgeTint::Neutral)),
            trailing_text: "Signature verified".into(),
            reveals: self.reveals.then_some("provenance"),
        })
    }
    fn status_badge_clicked(&mut self) {
        self.clicks.set(self.clicks.get() + 1);
    }
    fn info_sections(&self) -> Vec<InfoSection> {
        vec![InfoSection {
            id: "provenance",
            title: "Provenance".into(),
            rows: vec![("Verdict".into(), "AI generated".into())],
            groups: vec![
                InfoGroup { id: "prompt", title: "Prompt".into(), rows: vec![("Prompt".into(), "a red fox".into())], copy: Some(("a red fox".into(), "Copy Prompt".into())), expanded: false },
                InfoGroup { id: "fields", title: "All Fields".into(), rows: vec![("exif.make".into(), "Canon".into())], copy: None, expanded: true },
            ],
            footnote: Some("Read from the file's metadata.".into()),
        }]
    }
    fn items(&self) -> Vec<String> {
        vec![]
    }
    fn text(&self) -> String {
        String::new()
    }
    fn status(&self) -> String {
        "1024 × 768 pixels".into()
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

fn document() -> tempfile::NamedTempFile {
    let file = tempfile::Builder::new().suffix(".png").tempfile().unwrap();
    std::fs::write(file.path(), b"stand-in").unwrap();
    file
}

#[test]
fn clicking_the_badge_opens_the_inspector_at_the_section() {
    let file = document();
    let app = Stand { reveals: true, ..Default::default() };
    let mut h = harness(Box::new(app), Some(file.path()), false);
    h.state_mut().inspector = false;
    h.run_steps(2);
    assert!(h.query_by_label("Provenance").is_none(), "the inspector starts closed");
    h.get_by_label("AI generated · Midjourney · Signature verified").click();
    h.run_steps(4);
    assert!(h.state().inspector, "the badge opens the inspector");
    assert_eq!(h.state().inspector_tab, crate::ui::InspectorTab::Document);
    assert_eq!(h.state().reveal_section, None, "the section was scrolled into view");
    h.get_by_label("Inspector section provenance");
    h.get_by_label("Verdict");
    // All Fields starts expanded, the prompt collapsed until opened.
    h.get_by_label("Canon");
    assert!(h.query_by_label("a red fox").is_none(), "the prompt starts collapsed");
    assert!(h.query_by_label("Copy Prompt").is_none());
    h.get_by_label("Prompt").click();
    h.run_steps(4);
    h.get_by_label("a red fox");
    shot(&mut h, "badge-inspector-light");
    h.get_by_label("Copy Prompt").click();
    h.run_steps(2);
    h.get_by_label("Read from the file's metadata.");
}

#[test]
fn a_badge_without_a_section_is_a_label() {
    let file = document();
    let mut h = harness(Box::new(Stand::default()), Some(file.path()), false);
    h.state_mut().inspector = false;
    h.run_steps(2);
    let badge = h.get_by_label("AI generated · Midjourney · Signature verified");
    assert_eq!(badge.accesskit_node().role(), eframe::egui::accesskit::Role::Label);
    h.get_by_label("1024 × 768 pixels");
    shot(&mut h, "badge-status-light");
}

#[test]
fn badge_in_dark_mode() {
    let file = document();
    let mut h = harness(Box::new(Stand { reveals: true, ..Default::default() }), Some(file.path()), true);
    h.get_by_label("AI generated · Midjourney · Signature verified").click();
    h.run_steps(4);
    h.get_by_label("Inspector section provenance");
    shot(&mut h, "badge-inspector-dark");
}
