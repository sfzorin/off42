#![cfg_attr(windows, windows_subsystem = "windows")]
//! LBL42: labels on A4 sheets and label printers. The suite start window offers the finished labels as templates;
//! the editor frame shows the label (or the whole sheet), the data table under it and an inspector. The document
//! model, checks and every output come from `label42`.
mod canvas;
mod graphics;
mod view;
mod words;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use canvas::{Canvas, Hit, Picture, View};
use label42::design::{Align, Code, DataTable, Element, Kind, LabelDocument, Mode, Target, Text, VAlign};
use label42::{output, Format, Stock};
use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::path::{Path, PathBuf};
use suite42_app::start::{TemplateCard, TemplatePreview};
use suite42_app::{App as _, CanvasEvent, CanvasScene, CommandSpec, FileAction, InputRequest, PrintJob};
use words::{count, lang, tr, trf};

const UNDO: u16 = 4;
const REDO: u16 = 5;

pub const ADD_TEXT: u16 = 10;
pub const ADD_CODE: u16 = 11;
pub const ADD_PICTURE: u16 = 12;
pub const ADD_MARK: u16 = 13;
pub const ADD_FRAME: u16 = 14;
pub const EDIT_ELEMENT: u16 = 15;
pub const DELETE_ELEMENT: u16 = 16;
pub const CABLE_DIAMETER: u16 = 19;
pub const MODE_SAME: u16 = 20;
pub const MODE_LIST: u16 = 21;
pub const MODE_NUMBERED: u16 = 22;
pub const EDIT_LIST: u16 = 23;
pub const PASTE_LIST: u16 = 24;
pub const OPEN_LIST: u16 = 25;
pub const NUMBERING: u16 = 26;
pub const COPIES: u16 = 27;
pub const CHOOSE_SHEET: u16 = 28;
pub const FILL_SHEET: u16 = 29;
pub const TARGET_SHEET: u16 = 30;
pub const TARGET_ROLL: u16 = 31;
pub const TEST_SHEET: u16 = 32;
pub const PRINT: u16 = 33;
pub const SAVE_PDF: u16 = 34;
pub const PRINTER_FILE: u16 = 35;
pub const SHIFT_LEFT: u16 = 36;
pub const SHIFT_RIGHT: u16 = 37;
pub const SHIFT_UP: u16 = 38;
pub const SHIFT_DOWN: u16 = 39;
pub const SHIFT_RESET: u16 = 40;
pub const CHOOSE_PRINTER: u16 = 41;
pub const ROLL_GAP: u16 = 42;
pub const VIEW_LABEL: u16 = 43;
pub const VIEW_SHEET: u16 = 44;
/// The data-table cell or column header chosen last (`Lbl::cell`): its value or the column's name.
pub const EDIT_CELL: u16 = 45;
pub const ADD_COLUMN: u16 = 46;
pub const ADD_ROW: u16 = 47;
pub const DELETE_ROW: u16 = 48;

const VK_ESCAPE: u32 = 0x1b;
const VK_LEFT: u32 = 0x25;
const VK_UP: u32 = 0x26;
const VK_RIGHT: u32 = 0x27;
const VK_DOWN: u32 = 0x28;
const VK_DELETE: u32 = 0x2e;

const fn file_action(id: u16, title: &'static str, save: bool, extension: &'static str, format: &'static str, pattern: &'static str) -> FileAction {
    FileAction { id, title, save, extension, format, pattern }
}

const FILE_ACTIONS: [FileAction; 5] = [
    file_action(OPEN_LIST, "Open CSV or XLSX…", false, "csv", "Table for labels", "*.csv;*.tsv;*.txt;*.xlsx;*.xlsm;*.xls;*.ods"),
    file_action(ADD_PICTURE, "Add Picture…", false, "png", "Picture", "*.png;*.jpg;*.jpeg;*.svg"),
    file_action(TEST_SHEET, "Test Sheet…", true, "pdf", "PDF test sheet for plain paper", "*.pdf"),
    file_action(SAVE_PDF, "Save PDF…", true, "pdf", "PDF ready to print at 100 %", "*.pdf"),
    file_action(PRINTER_FILE, "Save Printer File…", true, "zpl", "Label printer file", "*.zpl"),
];

/// "Save printer file" with the extension of each printer language.
const PRINTER_ACTIONS: [FileAction; 5] = [
    file_action(PRINTER_FILE, "Save Printer File…", true, "zpl", "ZPL printer file", "*.zpl"),
    file_action(PRINTER_FILE, "Save Printer File…", true, "ezpl", "EZPL printer file", "*.ezpl"),
    file_action(PRINTER_FILE, "Save Printer File…", true, "tspl", "TSPL printer file", "*.tspl"),
    file_action(PRINTER_FILE, "Save Printer File…", true, "bin", "Brother raster printer file", "*.bin"),
    file_action(PRINTER_FILE, "Save Printer File…", true, "sbpl", "SBPL printer file", "*.sbpl"),
];

/// Roll label sizes the start window offers for a label printer, as on the Mac ("62x29": width × height in mm).
pub const ROLL_SIZES: [&str; 6] = ["62x29", "62x100", "50x30", "58x40", "100x50", "100x150"];

/// The start window's New tab: shelf, print target and (for a label printer) printer and label size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartChoice {
    /// 0 all templates, 1 home and office, 2 warehouse and production.
    pub shelf: usize,
    pub roll: bool,
    pub printer: usize,
    pub size: usize,
}

impl StartChoice {
    fn printer(&self) -> &'static label42::printers::Printer {
        let all = label42::printers::printers();
        &all[self.printer.min(all.len() - 1)]
    }

    /// The roll label size: width, height and the size id.
    fn size(&self) -> Option<(f64, f64, &'static str)> {
        let sizes = roll_sizes(self.printer());
        sizes.get(self.size.min(sizes.len().saturating_sub(1))).copied()
    }

    /// The Mac's `LBL42.home.target/shelf/printer/size`, by id so a new catalogue order keeps the choice.
    fn to_json(&self) -> String {
        serde_json::json!({
            "target": if self.roll { "roll" } else { "sheet" },
            "shelf": (["all", "home", "pro"][self.shelf.min(2)]),
            "printer": self.printer().id,
            "size": self.size().map(|s| s.2).unwrap_or(""),
        })
        .to_string()
    }

    fn from_json(raw: &str) -> Self {
        let value: serde_json::Value = serde_json::from_str(raw).unwrap_or_default();
        let text = |key: &str| value.get(key).and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let mut choice = StartChoice { roll: text("target") == "roll", shelf: ["all", "home", "pro"].iter().position(|s| *s == text("shelf")).unwrap_or(0), ..Default::default() };
        if let Some(i) = label42::printers::printers().iter().position(|p| p.id == text("printer")) {
            choice.printer = i;
        }
        choice.size = roll_sizes(choice.printer()).iter().position(|s| s.2 == text("size")).unwrap_or(0);
        choice
    }
}

/// Where the start window's choices are kept between launches.
fn home_path() -> Option<PathBuf> {
    suite42_app::storage::local_data().map(|dir| dir.join("LBL42").join("home.json"))
}

/// A template laid out for the chosen printer and roll size, or `None` when no layout fits it.
fn roll_layout(id: &str, choice: StartChoice) -> Option<LabelDocument> {
    let printer = choice.printer();
    let (w, h, size) = choice.size()?;
    let placement = label42::templates::Placement { width: Some(w), height: Some(h), printer: Some(printer.id.into()), ..Default::default() };
    let mut doc = label42::templates::variants(id, lang(), &placement).ok()?.into_iter().next()?.document;
    doc.output.target = Target::Roll;
    doc.output.printer = printer.id.into();
    doc.output.media = if printer.language == label42::printers::Language::BrotherRaster { size.into() } else { String::new() };
    Some(doc)
}

/// Templates on a shelf (0 all, 1 home and office, 2 warehouse and production), without the blank label.
fn shelf_templates(shelf: usize) -> Vec<label42::templates::TemplateInfo> {
    use label42::templates::Shelf;
    label42::templates::templates(lang())
        .into_iter()
        .filter(|t| t.id != "blank")
        .filter(|t| match shelf {
            1 => t.shelf == Shelf::Home,
            2 => t.shelf == Shelf::Pro,
            _ => true,
        })
        .collect()
}

type GalleryEntry = (&'static str, String, Option<LabelDocument>);

/// Every template on the shelf laid out for one roll label, worked out on a background thread as the Mac's
/// LabelChooser does: a newer choice raises `generation`, and a finished older job is dropped.
#[derive(Default)]
struct RollGallery {
    generation: u64,
    key: Option<StartChoice>,
    list: Option<Vec<GalleryEntry>>,
}

/// Roll sizes a printer can take: Brother QL its DK media, the others what fits between their width limits.
pub fn roll_sizes(printer: &label42::printers::Printer) -> Vec<(f64, f64, &'static str)> {
    let parse = |s: &'static str| {
        let (w, h) = s.split_once('x').unwrap_or(("0", "0"));
        (w.parse().unwrap_or(0.0), h.parse().unwrap_or(0.0), s)
    };
    ROLL_SIZES
        .iter()
        .map(|s| parse(s))
        .filter(|(w, _, id)| match printer.language {
            label42::printers::Language::BrotherRaster => matches!(*id, "62x29" | "62x100"),
            _ => *w <= printer.max_width_mm && *w >= printer.min_width_mm,
        })
        .collect()
}

/// Folder XLS42 writes its "Create Labels…" documents to. Saving such a document asks for a real name.
pub fn handoff_folder() -> PathBuf {
    std::env::temp_dir().join("off42-labels")
}

/// Renders kept between frames; `key` is the document revision and page they were made for.
#[derive(Default)]
struct Cache {
    key: Option<(u64, usize)>,
    report: Option<Result<label42::Report, String>>,
    sheet: Option<Result<view::SheetView, String>>,
    label_key: Option<(u64, Option<usize>, usize, u32)>,
    label: Option<Result<Picture, String>>,
}

struct Drag {
    element: usize,
    /// Other selected elements and their starting positions.
    others: Vec<(usize, (f64, f64))>,
    start: suite42_app::Point,
    origin: (f64, f64),
    scale: f64,
    before: String,
    revision: u64,
    moved: bool,
}

pub struct Lbl {
    /// `None` until the start window makes or opens a label.
    doc: Option<LabelDocument>,
    /// Template the document started from (the cable flag can be resized by diameter).
    origin: Option<String>,
    undo: Vec<(String, u64)>,
    redo: Vec<(String, u64)>,
    revision: u64,
    next_revision: u64,
    saved_revision: u64,
    from_handoff: bool,
    element: Option<usize>,
    /// Ids selected along with `element` (Ctrl/Shift-click or Group With…); they move together.
    also: Vec<String>,
    row: Option<usize>,
    label: usize,
    page: usize,
    /// The canvas shows one label large or the whole sheet.
    view: View,
    /// First data-table row shown.
    table_top: usize,
    /// The table cell `EDIT_CELL` edits: row (`None`: the column header) and column.
    cell: Option<(Option<usize>, usize)>,
    /// Cable flag loop diameter in mm (the cable-flag template only).
    diameter: f64,
    pending_command: Option<u16>,
    drag: Option<Drag>,
    cache: RefCell<Cache>,
    /// The start window's choices and, for a roll label, each template laid out for it (`None`: does not fit).
    start: StartChoice,
    roll_gallery: Arc<Mutex<RollGallery>>,
    /// The file the start window's choices are saved to (`None`: not kept, as in tests).
    home: Option<PathBuf>,
}

impl Default for Lbl {
    fn default() -> Self {
        Self {
            doc: None,
            origin: None,
            undo: vec![],
            redo: vec![],
            revision: 0,
            next_revision: 1,
            saved_revision: 0,
            from_handoff: false,
            element: None,
            also: vec![],
            row: None,
            label: 0,
            page: 0,
            view: View::Label,
            table_top: 0,
            cell: None,
            diameter: 4.0,
            pending_command: None,
            drag: None,
            cache: RefCell::default(),
            start: StartChoice::default(),
            roll_gallery: Arc::default(),
            home: None,
        }
    }
}

fn number(value: &str, what: &str) -> Result<f64, String> {
    let v: f64 = value.trim().replace(',', ".").parse().map_err(|_| format!("{what}: enter a number."))?;
    if !v.is_finite() {
        return Err(format!("{what}: enter a number."));
    }
    Ok(v)
}

fn whole(value: &str, what: &str) -> Result<u64, String> {
    value.trim().parse().map_err(|_| format!("{what}: enter a whole number."))
}

/// A name for lists of elements: its own name, the start of its text or its kind, with the id to keep it unique.
pub(crate) fn kind_title(e: &Element) -> String {
    let base = if !e.name.trim().is_empty() {
        e.name.clone()
    } else if let Kind::Text(t) = &e.kind {
        t.content.chars().take(24).collect()
    } else {
        tr(kind_name(&e.kind))
    };
    format!("{} · {}", base.replace('\n', " "), e.id)
}

fn kind_name(kind: &Kind) -> &'static str {
    match kind {
        Kind::Text(_) => "Text",
        Kind::Code(_) => "QR / barcode",
        Kind::Image(_) => "Picture",
        Kind::Mark { .. } => "Mark",
        Kind::Line { .. } => "Line",
        Kind::Rect { .. } => "Frame",
        Kind::Ellipse { .. } => "Ellipse",
        Kind::Icon { .. } => "Icon",
        Kind::Polygon { .. } => "Polygon",
        Kind::Star { .. } => "Star",
        Kind::Scallop { .. } => "Wavy shape",
        Kind::Tag { .. } => "Tag",
        _ => "Shape",
    }
}

const YES_NO: [&str; 2] = ["Yes", "No"];
const ALIGNS: [&str; 3] = ["Left", "Center", "Right"];
const NO_COLUMN: &str = "(none)";

/// A first design for a table without one: the first column large, the next three below it.
pub fn starter_elements(doc: &mut LabelDocument) {
    let Some(data) = &doc.data else { return };
    let columns: Vec<String> = data.headers.iter().take(4).cloned().collect();
    if columns.is_empty() {
        return;
    }
    let (w, h) = (doc.label.width, doc.label.height);
    let m = (w.min(h) * 0.08).clamp(1.5, 4.0);
    let inner = h - 2.0 * m;
    let r = |v: f64| (v * 100.0).round() / 100.0;
    let first = if columns.len() == 1 { inner } else { inner * 0.45 };
    let mut elements = vec![Element {
        id: "e1".into(),
        name: columns[0].clone(),
        x: r(m),
        y: r(m),
        width: r(w - 2.0 * m),
        height: r(first),
        rotation: 0.0,
        locked: false,
        hidden: false,
        group: String::new(),
        clip: String::new(),
        style: Default::default(),
        kind: Kind::Text(Text {
            content: format!("{{{}}}", columns[0]),
            size: (first / 0.6).clamp(8.0, 22.0).round(),
            min_size: 6.0,
            bold: true,
            align: Align::Left,
            valign: if columns.len() == 1 { VAlign::Middle } else { VAlign::Top },
            wrap: true,
            ..Text::default()
        }),
    }];
    let rest = &columns[1..];
    for (i, column) in rest.iter().enumerate() {
        let line = (inner - first) / rest.len() as f64;
        elements.push(Element {
            id: format!("e{}", i + 2),
            name: column.clone(),
            x: r(m),
            y: r(m + first + i as f64 * line),
            width: r(w - 2.0 * m),
            height: r(line),
            rotation: 0.0,
            locked: false,
            hidden: false,
            group: String::new(),
            clip: String::new(),
            style: Default::default(),
            kind: Kind::Text(Text {
                content: format!("{{{column}}}"),
                size: (line / 0.5).clamp(6.0, 10.0).round(),
                min_size: 5.0,
                bold: false,
                align: Align::Left,
                valign: VAlign::Top,
                wrap: true,
                ..Text::default()
            }),
        });
    }
    doc.elements = elements;
}

impl Lbl {
    pub fn document(&self) -> Option<&LabelDocument> {
        self.doc.as_ref()
    }

    fn fresh_revision(&mut self) -> u64 {
        self.next_revision += 1;
        self.next_revision
    }

    fn invalidate(&self) {
        *self.cache.borrow_mut() = Cache::default();
    }

    /// Replace the whole document (template, Open, import): history starts again and it counts as saved.
    fn install(&mut self, doc: LabelDocument, origin: Option<String>) {
        self.doc = Some(doc);
        self.origin = origin;
        self.undo.clear();
        self.redo.clear();
        self.revision = self.fresh_revision();
        self.saved_revision = self.revision;
        self.element = None;
        self.row = None;
        self.label = 0;
        self.page = 0;
        self.table_top = 0;
        self.cell = None;
        self.view = View::Label;
        self.drag = None;
        self.invalidate();
    }

    /// One undoable step: `f` edits a copy, which replaces the document only when it is valid and different.
    pub fn change(&mut self, f: impl FnOnce(&mut LabelDocument) -> Result<(), String>) -> Result<(), String> {
        let doc = self.doc.as_ref().ok_or("Create or open a label first.")?;
        let mut next = doc.clone();
        f(&mut next)?;
        next.validate()?;
        if &next == doc {
            return Ok(());
        }
        let before = doc.to_json();
        self.undo.push((before, self.revision));
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.doc = Some(next);
        self.revision = self.fresh_revision();
        self.settle();
        Ok(())
    }

    /// Keep selections inside the document after a change.
    fn settle(&mut self) {
        if let Some(doc) = &self.doc {
            if self.element.is_some_and(|e| e >= doc.elements.len()) {
                self.element = None;
            }
            let rows = doc.data.as_ref().map_or(0, |d| d.rows.len());
            if self.row.is_some_and(|r| r >= rows) {
                self.row = None;
            }
        }
        self.invalidate();
    }

    fn step(&mut self, back: bool) -> Result<(), String> {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some((json, revision)) = from.pop() else { return Ok(()) };
        let doc = self.doc.as_ref().ok_or("Nothing to undo.")?;
        to.push((doc.to_json(), self.revision));
        self.doc = Some(LabelDocument::from_json(&json)?);
        self.revision = revision;
        self.drag = None;
        self.settle();
        Ok(())
    }

    fn start_printer(&self) -> &'static label42::printers::Printer {
        self.start.printer()
    }

    /// The roll label size chosen on the start window: width, height and the size id.
    fn start_size(&self) -> Option<(f64, f64, &'static str)> {
        self.start.size()
    }

    /// Keeps the start window's choices in `path` between launches and restores the saved ones.
    pub fn remember_start(&mut self, path: Option<PathBuf>) {
        if let Some(raw) = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()) {
            self.start = StartChoice::from_json(&raw);
        }
        self.home = path;
    }

    fn save_start(&self) {
        if let Some(path) = &self.home {
            // A preference that cannot be written only means the next launch starts from the defaults.
            let _ = path.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(path, self.start.to_json());
        }
    }

    /// Templates on the chosen shelf, without the blank label (the start window's blank card).
    fn shelf_templates(&self) -> Vec<label42::templates::TemplateInfo> {
        shelf_templates(self.start.shelf)
    }

    /// A template laid out for the chosen printer and roll size, or `None` when no layout fits it.
    fn for_roll(&self, id: &str) -> Option<LabelDocument> {
        roll_layout(id, self.start)
    }

    /// Starts laying the shelf out for the chosen roll label in the background unless that is done or under way.
    fn ensure_roll_gallery(&self) {
        let mut gallery = self.roll_gallery.lock().unwrap_or_else(|e| e.into_inner());
        if gallery.key == Some(self.start) {
            return;
        }
        gallery.generation += 1;
        gallery.key = Some(self.start);
        gallery.list = None;
        let (generation, choice, shared) = (gallery.generation, self.start, Arc::clone(&self.roll_gallery));
        drop(gallery);
        std::thread::spawn(move || {
            let shelf: Vec<(&'static str, String)> = shelf_templates(choice.shelf).into_iter().map(|t| (t.id, t.title)).collect();
            let mut list = Vec::with_capacity(shelf.len());
            for (id, title) in shelf {
                // A newer choice makes this job pointless: stop early.
                if shared.lock().map(|g| g.generation != generation).unwrap_or(true) {
                    return;
                }
                list.push((id, title, roll_layout(id, choice)));
            }
            if let Ok(mut gallery) = shared.lock() {
                if gallery.generation == generation {
                    gallery.list = Some(list);
                }
            }
        });
    }

    /// `f` on the finished roll gallery for the current choice, or `None` while it is being worked out.
    fn with_roll_gallery<T>(&self, f: impl FnOnce(&[GalleryEntry]) -> T) -> Option<T> {
        self.ensure_roll_gallery();
        let gallery = self.roll_gallery.lock().unwrap_or_else(|e| e.into_inner());
        gallery.list.as_deref().filter(|_| gallery.key == Some(self.start)).map(f)
    }

    /// Waits for the background roll gallery (tests and callers that need the full list now).
    #[cfg(test)]
    pub fn finish_roll_gallery(&self) {
        while self.templates_pending() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    pub fn load_template(&mut self, id: &str) -> Result<(), String> {
        let doc = label42::templates::template(id, lang(), None)?;
        self.install(doc, Some(id.into()));
        self.diameter = 4.0;
        Ok(())
    }

    fn new_id(doc: &LabelDocument) -> String {
        (1..).map(|n| format!("e{n}")).find(|id| !doc.elements.iter().any(|e| &e.id == id)).expect("free id")
    }

    fn add_element(&mut self, name: String, kind: Kind, size: (f64, f64)) -> Result<(), String> {
        self.change(|doc| {
            let (w, h) = (size.0.min(doc.label.width), size.1.min(doc.label.height));
            let r = |v: f64| (v * 100.0).round() / 100.0;
            doc.elements.push(Element {
                id: Self::new_id(doc),
                name,
                x: r((doc.label.width - w) / 2.0),
                y: r((doc.label.height - h) / 2.0),
                width: r(w),
                height: r(h),
                rotation: 0.0,
                locked: false,
                hidden: false,
                group: String::new(),
                clip: String::new(),
                style: Default::default(),
                kind,
            });
            Ok(())
        })?;
        self.element = self.doc.as_ref().map(|d| d.elements.len() - 1);
        Ok(())
    }

    fn first_column(&self) -> Option<String> {
        self.doc.as_ref()?.data.as_ref()?.headers.first().cloned()
    }

    /// `{Column}` into the selected text or code, or a new text element when none is selected.
    pub fn insert_column(&mut self, column: &str) -> Result<(), String> {
        let token = format!("{{{column}}}");
        let target = self.element.filter(|&i| {
            self.doc.as_ref().is_some_and(|d| matches!(d.elements[i].kind, Kind::Text(_) | Kind::Code(_)))
        });
        match target {
            Some(i) => self.change(|doc| {
                let content = match &mut doc.elements[i].kind {
                    Kind::Text(t) => &mut t.content,
                    Kind::Code(c) => &mut c.content,
                    _ => unreachable!(),
                };
                if !content.is_empty() && !content.ends_with([' ', '\n']) {
                    content.push(' ');
                }
                content.push_str(&token);
                Ok(())
            }),
            None => {
                let (w, h) = self.doc.as_ref().map(|d| (d.label.width * 0.8, (d.label.height * 0.3).max(5.0))).unwrap_or((40.0, 8.0));
                self.add_element(
                    column.into(),
                    Kind::Text(Text { content: token, size: 11.0, min_size: 6.0, bold: false, align: Align::Center, valign: VAlign::Middle, wrap: true, ..Text::default() }),
                    (w, h),
                )
            }
        }
    }

    /// Click on a place of the sheet: an empty or already-used place toggles "used" (first sheet only); a filled place
    /// selects the label and its row.
    pub fn click_place(&mut self, slot: usize, double: bool) -> Result<(), String> {
        let (label, row) = self.sheet_slot(slot);
        let used = self.doc.as_ref().is_some_and(|d| d.output.used.contains(&slot));
        if self.page == 0 && (label.is_none() || used || double) {
            return self.change(|doc| {
                if let Some(i) = doc.output.used.iter().position(|u| *u == slot) {
                    doc.output.used.remove(i);
                } else {
                    doc.output.used.push(slot);
                    doc.output.used.sort_unstable();
                }
                Ok(())
            });
        }
        if let Some(label) = label {
            self.label = label;
            self.row = row;
            self.invalidate_label();
        }
        Ok(())
    }

    fn invalidate_label(&self) {
        let mut cache = self.cache.borrow_mut();
        cache.label_key = None;
        cache.label = None;
    }

    pub fn select_row(&mut self, row: usize) {
        self.row = Some(row);
        let start = self.table_start();
        if row < start {
            self.table_top = row;
        } else if row >= start + view::VISIBLE_ROWS {
            self.table_top = row + 1 - view::VISIBLE_ROWS;
        }
        self.invalidate_label();
    }

    /// One table cell, or (row `None`) a column's name; a new name also renames its `{Column}` fields.
    pub fn set_cell(&mut self, row: Option<usize>, col: usize, value: &str) -> Result<(), String> {
        let value = value.trim_end_matches(['\r', '\n']).to_owned();
        match row {
            None => {
                let name = value.trim().to_owned();
                if name.is_empty() {
                    return Err("A column needs a name.".into());
                }
                self.change(|doc| {
                    let data = doc.data.as_mut().ok_or("There is no table yet.")?;
                    let old = data.headers.get(col).cloned().ok_or("There is no such column.")?;
                    if old == name {
                        return Ok(());
                    }
                    if data.headers.contains(&name) {
                        return Err(format!("There is already a column “{name}”."));
                    }
                    data.headers[col] = name.clone();
                    let (from, to) = (format!("{{{old}}}"), format!("{{{name}}}"));
                    for e in &mut doc.elements {
                        match &mut e.kind {
                            Kind::Text(t) => t.content = t.content.replace(&from, &to),
                            Kind::Code(c) => c.content = c.content.replace(&from, &to),
                            _ => {}
                        }
                    }
                    if doc.batch.copies_column.as_deref() == Some(old.as_str()) {
                        doc.batch.copies_column = Some(name);
                    }
                    Ok(())
                })
            }
            Some(r) => self.change(|doc| {
                let data = doc.data.as_mut().ok_or("There is no table yet.")?;
                let columns = data.headers.len();
                let cells = data.rows.get_mut(r).ok_or("There is no such row.")?;
                if col >= columns {
                    return Err("There is no such column.".into());
                }
                if cells.len() < columns {
                    cells.resize(columns, String::new());
                }
                cells[col] = value;
                Ok(())
            }),
        }
    }

    /// Several rows fill different labels; no rows leave one label for every place.
    fn fit_mode(doc: &mut LabelDocument) {
        let rows = doc.data.as_ref().map_or(0, |d| d.rows.len());
        if rows > 1 && doc.batch.mode == Mode::Same {
            doc.batch.mode = Mode::List;
        }
        if rows == 0 && doc.batch.mode == Mode::List {
            doc.batch.mode = Mode::Same;
        }
    }

    fn default_column(&self) -> String {
        let n = self.doc.as_ref().and_then(|d| d.data.as_ref()).map_or(0, |d| d.headers.len()) + 1;
        format!("{} {n}", tr("Column"))
    }

    pub fn add_column(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err("A column needs a name.".into());
        }
        self.change(|doc| {
            let data = doc.data.get_or_insert_with(DataTable::default);
            if data.headers.contains(&name) {
                return Err(format!("There is already a column “{name}”."));
            }
            data.headers.push(name);
            let columns = data.headers.len();
            for row in &mut data.rows {
                row.resize(columns, String::new());
            }
            Ok(())
        })
    }

    /// An empty row at the end of the table (a first column is made when there is none).
    pub fn add_row(&mut self) -> Result<(), String> {
        let first = format!("{} 1", tr("Column"));
        self.change(|doc| {
            let data = doc.data.get_or_insert_with(DataTable::default);
            if data.headers.is_empty() {
                data.headers.push(first);
            }
            if !data.row_numbers.is_empty() {
                let next = data.row_numbers.last().copied().unwrap_or(1) + 1;
                data.row_numbers.push(next);
            }
            data.rows.push(vec![String::new(); data.headers.len()]);
            Self::fit_mode(doc);
            Ok(())
        })?;
        let last = self.doc.as_ref().and_then(|d| d.data.as_ref()).map_or(0, |d| d.rows.len().saturating_sub(1));
        self.select_row(last);
        Ok(())
    }

    pub fn delete_row(&mut self, row: usize) -> Result<(), String> {
        self.change(|doc| {
            let data = doc.data.as_mut().ok_or("There is no table yet.")?;
            if row >= data.rows.len() {
                return Err("There is no such row.".into());
            }
            data.rows.remove(row);
            if row < data.row_numbers.len() {
                data.row_numbers.remove(row);
            }
            Self::fit_mode(doc);
            Ok(())
        })?;
        if self.row == Some(row) {
            self.row = None;
            self.invalidate_label();
        }
        Ok(())
    }

    /// Places already peeled off a started sheet: the first `n` places are skipped.
    pub fn skip(&mut self, delta: i32) -> Result<(), String> {
        let per_page = match self.report() {
            Some(Ok(r)) => r.per_page,
            _ => return Ok(()),
        };
        self.change(|doc| {
            let n = (doc.output.used.len() as i64 + i64::from(delta)).clamp(0, per_page.saturating_sub(1) as i64) as usize;
            doc.output.used = (0..n).collect();
            Ok(())
        })
    }

    fn edit_text(&mut self, f: impl FnOnce(&mut Text)) -> Result<(), String> {
        let i = self.element.ok_or("Select an element on the label first.")?;
        self.change(|doc| match &mut doc.elements[i].kind {
            Kind::Text(t) => {
                f(t);
                Ok(())
            }
            _ => Err("Select a text first.".into()),
        })
    }

    /// A swatch from the inspector: the fill of texts and shapes, the line colour of icons.
    pub fn set_colour(&mut self, hex: &str) -> Result<(), String> {
        let i = self.element.ok_or("Select an element on the label first.")?;
        self.change(|doc| {
            let e = &mut doc.elements[i];
            if matches!(e.kind, Kind::Icon { .. }) {
                e.style.stroke = Some(label42::design::Stroke { color: hex.into(), ..e.style.stroke.clone().unwrap_or_default() });
            } else if graphics::has_fill(e) {
                e.style.fill = Some(label42::design::Brush::solid(hex));
            } else {
                return Err("This element has no colour to set.".into());
            }
            Ok(())
        })
    }

    fn sheet_slot(&self, slot: usize) -> (Option<usize>, Option<usize>) {
        self.with_sheet(|s| match s {
            Ok(s) => (s.slots.get(slot).copied().flatten(), s.rows.get(slot).copied().flatten()),
            Err(_) => (None, None),
        })
    }

    fn nudge(&mut self, dx: f64, dy: f64) -> Result<(), String> {
        if self.element.is_none() {
            return Ok(());
        }
        let ids = self.selection_ids();
        self.change(|doc| {
            for e in doc.elements.iter_mut().filter(|e| ids.contains(&e.id) && !e.locked) {
                e.x = ((e.x + dx) * 100.0).round() / 100.0;
                e.y = ((e.y + dy) * 100.0).round() / 100.0;
            }
            Ok(())
        })
    }

    fn grow(&mut self, d: f64) -> Result<(), String> {
        let Some(i) = self.element else { return Ok(()) };
        self.change(|doc| {
            let e = &mut doc.elements[i];
            match &mut e.kind {
                Kind::Text(t) => {
                    t.size = (t.size + d).clamp(1.0, 400.0);
                    t.min_size = t.min_size.min(t.size);
                }
                _ => {
                    let (w, h) = ((e.width + d).max(0.5), (e.height + if e.height > 0.0 { d } else { 0.0 }).max(0.0));
                    e.x -= (w - e.width) / 2.0;
                    e.y -= (h - e.height) / 2.0;
                    e.width = w;
                    e.height = h;
                }
            }
            Ok(())
        })
    }

    fn calibrate(&mut self, dx: f64, dy: f64) -> Result<(), String> {
        self.change(|doc| {
            let c = &mut doc.output.calibration;
            c.offset_x = ((c.offset_x + dx) * 10.0).round() / 10.0;
            c.offset_y = ((c.offset_y + dy) * 10.0).round() / 10.0;
            if c.offset_x.abs() > 10.0 || c.offset_y.abs() > 10.0 {
                return Err("Printer correction is limited to ±10 mm.".into());
            }
            Ok(())
        })
    }

    fn set_list(&mut self, table: DataTable) -> Result<(), String> {
        self.change(|doc| {
            let had_elements = !doc.elements.is_empty();
            doc.data = Some(table);
            if doc.batch.mode != Mode::List {
                doc.batch.mode = Mode::List;
            }
            if let Some(c) = &doc.batch.copies_column {
                if !doc.data.as_ref().is_some_and(|d| d.headers.contains(c)) {
                    doc.batch.copies_column = None;
                }
            }
            doc.batch.rows.clear();
            if !had_elements {
                starter_elements(doc);
            }
            Ok(())
        })?;
        self.row = None;
        self.page = 0;
        Ok(())
    }

    /// Pasted or typed text: tab-, semicolon- or comma-separated, first row names the columns.
    pub fn import_list_text(&mut self, text: &str) -> Result<(), String> {
        let table = label42::api::import_text(text, true)?;
        self.set_list(table)
    }

    pub fn import_list_file(&mut self, path: &Path) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let table = label42::api::import_file(&name, &bytes, true)?;
        self.set_list(table)
    }

    fn list_text(&self) -> String {
        let Some(data) = self.doc.as_ref().and_then(|d| d.data.as_ref()) else { return String::new() };
        let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        let mut out = data.headers.iter().map(|h| clean(h)).collect::<Vec<_>>().join("\t");
        for row in &data.rows {
            out.push('\n');
            out.push_str(&row.iter().map(|c| clean(c)).collect::<Vec<_>>().join("\t"));
        }
        out
    }

    /// The best catalogue sheet for a pack number or size; a size nobody sells becomes a custom sheet.
    pub fn choose_sheet(&mut self, query: &str) -> Result<(), String> {
        let found = label42::api::stocks(query)?;
        let q: String = query.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
        let best = found
            .iter()
            .find(|s| {
                let id: String = s["id"].as_str().unwrap_or("").to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
                !q.is_empty() && id.ends_with(&q)
            })
            .or_else(|| found.first());
        if query.trim().is_empty() {
            return Err("Type the number from the pack or a size such as 70x37.".into());
        }
        match best {
            Some(s) => {
                let id = s["id"].as_str().unwrap_or("").to_owned();
                let stock = Stock::catalog()?.iter().find(|x| x.id == id).ok_or("This sheet is not in the catalogue.")?.clone();
                self.change(|doc| {
                    let (sx, sy) = (stock.width / doc.label.width, stock.height / doc.label.height);
                    if (sx - 1.0).abs() > 0.005 || (sy - 1.0).abs() > 0.005 {
                        for e in &mut doc.elements {
                            e.x *= sx;
                            e.width *= sx;
                            e.y *= sy;
                            e.height *= sy;
                        }
                    }
                    doc.label.width = stock.width;
                    doc.label.height = stock.height;
                    doc.label.shape = stock.shape;
                    doc.output.stock = stock.id.clone();
                    doc.output.target = Target::Sheet;
                    doc.output.used.clear();
                    Ok(())
                })
            }
            None => {
                let text = query.replace(['×', 'х', '*', 'X'], "x").replace(',', ".");
                let (a, b) = text.split_once('x').ok_or_else(|| format!("No sheet matches “{query}”."))?;
                let w = number(a.trim().trim_end_matches("mm"), "Width")?;
                let h = number(b.trim().trim_end_matches("mm"), "Height")?;
                Stock::custom(w, h, 0.0, 0.0)?;
                self.change(|doc| {
                    doc.label.width = w;
                    doc.label.height = h;
                    doc.output.stock = "custom".into();
                    doc.output.used.clear();
                    Ok(())
                })
            }
        }
    }

    fn sheet_pdf(&self, test: bool) -> Result<Vec<u8>, String> {
        let doc = self.doc.as_ref().ok_or("Choose a label first.")?;
        match doc.output.target {
            Target::Sheet => output::sheet_pdf(doc, test),
            Target::Roll => output::roll_pdf(doc),
        }
    }

    pub fn printer_file(&self) -> Result<(Vec<u8>, &'static str), String> {
        output::printer_file(self.doc.as_ref().ok_or("Choose a label first.")?)
    }

    fn write_export(path: &Path, bytes: &[u8]) -> Result<(), String> {
        suite42_core::write_new(path, bytes).map_err(|e| format!("Could not save {}: {e}", path.display()))
    }

    fn mode(&self) -> Option<Mode> {
        self.doc.as_ref().map(|d| d.batch.mode)
    }

    /// Label shown large: the selected row's first label in a list, otherwise the selected label.
    fn preview_doc(&self) -> Option<(LabelDocument, usize)> {
        let doc = self.doc.as_ref()?;
        if let (Mode::List, Some(row)) = (doc.batch.mode, self.row) {
            let mut one = doc.clone();
            one.batch.rows = (row + 1).to_string();
            one.batch.copies_column = None;
            one.batch.copies = 1;
            return Some((one, 0));
        }
        Some((doc.clone(), self.label))
    }

    pub fn report(&self) -> Option<Result<label42::Report, String>> {
        let doc = self.doc.as_ref()?;
        self.fresh_cache();
        let mut cache = self.cache.borrow_mut();
        Some(cache.report.get_or_insert_with(|| label42::check(doc)).clone())
    }

    fn fresh_cache(&self) {
        let key = (self.revision, self.page);
        let mut cache = self.cache.borrow_mut();
        if cache.key != Some(key) {
            let label = (cache.label_key.take(), cache.label.take());
            *cache = Cache { key: Some(key), ..Cache::default() };
            if label.0.is_some_and(|k| k.0 == self.revision) {
                cache.label_key = label.0;
                cache.label = label.1;
            }
        }
    }

    pub(crate) fn with_sheet<T>(&self, f: impl FnOnce(&Result<view::SheetView, String>) -> T) -> T {
        self.fresh_cache();
        let mut cache = self.cache.borrow_mut();
        let page = self.page;
        let sheet = cache.sheet.get_or_insert_with(|| match &self.doc {
            Some(doc) => view::SheetView::render(doc, page),
            None => Err("No label".into()),
        });
        f(sheet)
    }

    pub(crate) fn with_label<T>(&self, pixels: u32, f: impl FnOnce(&Result<Picture, String>) -> T) -> T {
        self.fresh_cache();
        let key = (self.revision, self.row, self.label, pixels);
        let mut cache = self.cache.borrow_mut();
        if cache.label_key != Some(key) {
            cache.label = Some(match self.preview_doc() {
                Some((doc, index)) => {
                    let dpi = (f64::from(pixels) * 25.4 / doc.label.width.max(doc.label.height)).clamp(36.0, 1200.0);
                    output::label_png(&doc, index, dpi).and_then(|png| Picture::from_png(&png))
                }
                None => Err("No label".into()),
            });
            cache.label_key = Some(key);
        }
        f(cache.label.as_ref().unwrap())
    }

    pub(crate) fn regions(&self) -> Vec<canvas::Region> {
        let mut c = Canvas::new(false);
        self.paint(&mut c);
        c.regions
    }

    /// What a click on `hit` does. Commands with a form or a file dialog go back to the host.
    pub fn activate(&mut self, hit: Hit) -> Result<(), String> {
        match hit {
            Hit::Command(id) => {
                if self.input_request(id).is_some() || self.file_input_request(id).is_some() || FILE_ACTIONS.iter().any(|a| a.id == id) || id == PRINT {
                    self.pending_command = Some(id);
                    Ok(())
                } else {
                    suite42_app::App::action(self, id)
                }
            }
            Hit::Mode(mode) => self.change(|d| {
                d.batch.mode = mode;
                Ok(())
            }),
            Hit::Target(target) => {
                self.page = 0;
                self.change(|d| {
                    d.output.target = target;
                    Ok(())
                })
            }
            Hit::View(view) => {
                self.view = view;
                self.drag = None;
                Ok(())
            }
            Hit::Row(row) => {
                self.select_row(row);
                Ok(())
            }
            Hit::Cell(row, col) => {
                if let Some(r) = row {
                    self.select_row(r);
                }
                self.cell = Some((row, col));
                self.pending_command = Some(EDIT_CELL);
                Ok(())
            }
            Hit::TableScroll(delta) => {
                let rows = self.doc.as_ref().and_then(|d| d.data.as_ref()).map_or(0, |d| d.rows.len());
                let step = (view::VISIBLE_ROWS - 1) as i64 * i64::from(delta);
                self.table_top = (self.table_start() as i64 + step).clamp(0, rows.saturating_sub(view::VISIBLE_ROWS) as i64) as usize;
                Ok(())
            }
            Hit::DeleteRow(row) => self.delete_row(row),
            Hit::Skip(delta) => self.skip(delta),
            Hit::Bold => self.edit_text(|t| t.bold = !t.bold),
            Hit::Align(align) => self.edit_text(|t| t.align = align),
            Hit::Colour(hex) => self.set_colour(hex),
            Hit::Chip(column) => self.insert_column(&column),
            Hit::Place(slot) => self.click_place(slot, false),
            Hit::Page(delta) => {
                let pages = self.with_sheet(|s| s.as_ref().map_or(1, |s| s.pages));
                self.page = (self.page as i64 + i64::from(delta)).clamp(0, pages.saturating_sub(1) as i64) as usize;
                Ok(())
            }
            Hit::Element(i) | Hit::ElementBox(i) => {
                if self.element != Some(i) {
                    self.also.clear();
                }
                self.element = Some(i);
                Ok(())
            }
            Hit::Printer(id) => self.change(|d| {
                d.output.printer = id.into();
                if id.starts_with("brother") && d.output.media.is_empty() {
                    d.output.media = "DK-22205".into();
                }
                Ok(())
            }),
            Hit::Gap(delta) => self.change(|d| {
                d.output.roll_gap = ((d.output.roll_gap + delta).clamp(0.0, 50.0) * 10.0).round() / 10.0;
                Ok(())
            }),
            Hit::Calibrate(dx, dy) => self.calibrate(dx, dy),
            Hit::Nudge(dx, dy) => self.nudge(dx, dy),
            Hit::Grow(d) => self.grow(d),
            Hit::Problem(i) => {
                let Some(Ok(report)) = self.report() else { return Ok(()) };
                if let Some(p) = report.problems.get(i) {
                    if let Some(row) = p.table_row {
                        self.select_row(row);
                    } else {
                        self.label = p.label;
                        self.invalidate_label();
                    }
                    self.element = self.doc.as_ref().and_then(|d| d.elements.iter().position(|e| e.id == p.element));
                }
                Ok(())
            }
        }
    }

    fn element_request(&self) -> Option<InputRequest> {
        let doc = self.doc.as_ref()?;
        let e = doc.elements.get(self.element?)?;
        let geometry = |fields: &mut Vec<(&'static str, String)>| {
            fields.push(("Left, mm", canvas::mm(e.x)));
            fields.push(("Top, mm", canvas::mm(e.y)));
            fields.push(("Width, mm", canvas::mm(e.width)));
            fields.push(("Height, mm", canvas::mm(e.height)));
        };
        let mut fields = vec![];
        let title = match &e.kind {
            Kind::Text(t) => {
                fields.push(("Text ({Column} takes the value from the list)", t.content.clone()));
                geometry(&mut fields);
                fields.push(("Font size, pt", canvas::mm(t.size)));
                fields.push(("Bold", if t.bold { "Yes" } else { "No" }.into()));
                fields.push((
                    "Alignment",
                    match t.align {
                        Align::Left => "Left",
                        Align::Center => "Center",
                        Align::Right => "Right",
                    }
                    .into(),
                ));
                "Edit Text"
            }
            Kind::Code(c) => {
                fields.push(("Content ({Column} takes the value from the list)", c.content.clone()));
                fields.push(("Kind", c.format.name().into()));
                geometry(&mut fields);
                "Edit Code"
            }
            Kind::Mark { symbol } => {
                let name = label42::symbols().iter().find(|s| s.id == symbol).map(|s| s.name_in(lang())).unwrap_or_default();
                fields.push(("Mark", name));
                geometry(&mut fields);
                "Edit Mark"
            }
            Kind::Image(_) => {
                geometry(&mut fields);
                "Edit Picture"
            }
            Kind::Line { stroke } | Kind::Rect { stroke, .. } | Kind::Ellipse { stroke, .. } => {
                geometry(&mut fields);
                fields.push(("Line width, mm", canvas::mm(*stroke)));
                "Edit Shape"
            }
            Kind::Polygon { sides } => {
                geometry(&mut fields);
                fields.push(("Sides (3–12)", sides.to_string()));
                "Edit Shape"
            }
            Kind::Star { points, inner } => {
                geometry(&mut fields);
                fields.push(("Points (3–40)", points.to_string()));
                fields.push(("Inner size, % of the outer", canvas::mm((inner * 100.0).round())));
                "Edit Shape"
            }
            Kind::Scallop { bumps, depth } => {
                geometry(&mut fields);
                fields.push(("Waves (6–60)", bumps.to_string()));
                fields.push(("Wave depth, %", canvas::mm((depth * 100.0).round())));
                "Edit Shape"
            }
            Kind::Tag { notch, hole } => {
                geometry(&mut fields);
                fields.push(("Corner cut, mm", canvas::mm(*notch)));
                fields.push(("Hole, mm (0: none)", canvas::mm(*hole)));
                "Edit Shape"
            }
            Kind::Icon { weight, .. } => {
                geometry(&mut fields);
                fields.push(("Line weight (0.25–6)", canvas::mm(*weight)));
                "Edit Icon"
            }
            _ => {
                geometry(&mut fields);
                "Edit Shape"
            }
        };
        Some(InputRequest { title, fields })
    }

    fn apply_element(&mut self, values: &[String]) -> Result<(), String> {
        let i = self.element.ok_or("Select an element on the label first.")?;
        let geometry = |e: &mut Element, v: &[String]| -> Result<(), String> {
            e.x = number(&v[0], "Left")?;
            e.y = number(&v[1], "Top")?;
            e.width = number(&v[2], "Width")?;
            e.height = number(&v[3], "Height")?;
            Ok(())
        };
        let field = |n: usize| values.get(n).cloned().ok_or_else(|| "The form is incomplete.".to_string());
        self.change(|doc| {
            let e = &mut doc.elements[i];
            match &mut e.kind {
                Kind::Text(t) => {
                    t.content = suite42_app::from_native_text(&field(0)?);
                    let size = number(&field(5)?, "Font size")?;
                    t.size = size;
                    t.min_size = t.min_size.min(size);
                    t.bold = field(6)? == "Yes";
                    t.align = match field(7)?.as_str() {
                        "Center" => Align::Center,
                        "Right" => Align::Right,
                        _ => Align::Left,
                    };
                    geometry(e, &values[1..5])
                }
                Kind::Code(c) => {
                    c.content = field(0)?;
                    let name = field(1)?;
                    c.format = Format::ALL.iter().copied().find(|f| f.name() == name).map(Ok).unwrap_or_else(|| Format::parse(&name))?;
                    geometry(e, &values[2..6])
                }
                Kind::Mark { symbol } => {
                    let name = field(0)?;
                    *symbol = label42::symbols().iter().find(|s| s.name_in(lang()) == name || s.id == name).ok_or("Choose a mark from the list.")?.id.into();
                    geometry(e, &values[1..5])
                }
                Kind::Image(_) => geometry(e, &values[0..4]),
                Kind::Line { stroke } | Kind::Rect { stroke, .. } | Kind::Ellipse { stroke, .. } => {
                    *stroke = number(&field(4)?, "Line width")?;
                    geometry(e, &values[0..4])
                }
                Kind::Polygon { sides } => {
                    *sides = whole(&field(4)?, "Sides")?.clamp(3, 12) as u8;
                    geometry(e, &values[0..4])
                }
                Kind::Star { points, inner } => {
                    *points = whole(&field(4)?, "Points")?.clamp(3, 40) as u8;
                    *inner = (number(&field(5)?, "Inner size")? / 100.0).clamp(0.1, 0.95);
                    geometry(e, &values[0..4])
                }
                Kind::Scallop { bumps, depth } => {
                    *bumps = whole(&field(4)?, "Waves")?.clamp(6, 60) as u8;
                    *depth = (number(&field(5)?, "Wave depth")? / 100.0).clamp(0.02, 0.3);
                    geometry(e, &values[0..4])
                }
                Kind::Tag { .. } => {
                    let (n, h) = (number(&field(4)?, "Corner cut")?, number(&field(5)?, "Hole")?);
                    geometry(e, &values[0..4])?;
                    let (w, ht) = (e.width, e.height);
                    if let Kind::Tag { notch, hole } = &mut e.kind {
                        *notch = n.clamp(0.0, w.min(ht) / 2.0);
                        *hole = h.clamp(0.0, ht);
                    }
                    Ok(())
                }
                Kind::Icon { weight, .. } => {
                    *weight = number(&field(4)?, "Line weight")?.clamp(0.25, 6.0);
                    geometry(e, &values[0..4])
                }
                _ => geometry(e, &values[0..4]),
            }
        })
    }

    fn mark_names() -> Vec<String> {
        label42::symbols().iter().map(|s| s.name_in(lang())).collect()
    }

    fn summary_text(&self) -> String {
        let Some(doc) = &self.doc else { return tr("Create a label or open one to start.") };
        let mut out = format!("{} × {} mm", canvas::mm(doc.label.width), canvas::mm(doc.label.height));
        match self.report() {
            Some(Ok(r)) => {
                out.push_str(&format!("\n{}, {}, {}", count(r.labels, "label", "labels"), count(r.pages, "sheet", "sheets"), count(r.problems.len(), "problem", "problems")));
                out.push_str(&format!("\n{}", r.stock.name));
                for p in &r.problems {
                    out.push_str(&format!("\n{}", p.message));
                }
            }
            Some(Err(e)) => out.push_str(&format!("\n{e}")),
            None => {}
        }
        for e in &doc.elements {
            let content = match &e.kind {
                Kind::Text(t) => t.content.clone(),
                Kind::Code(c) => format!("{}: {}", c.format.name(), c.content),
                Kind::Mark { symbol } => symbol.clone(),
                other => kind_name(other).into(),
            };
            out.push_str(&format!("\n{}\t{content}", if e.name.is_empty() { kind_name(&e.kind) } else { &e.name }));
        }
        let list = self.list_text();
        if !list.is_empty() {
            out.push('\n');
            out.push_str(&list);
        }
        out
    }
}

impl suite42_app::App for Lbl {
    fn name(&self) -> &'static str {
        "LBL42"
    }
    fn extension(&self) -> &'static str {
        "lbl42"
    }
    fn format_name(&self) -> &'static str {
        "LBL42 label"
    }
    fn open_filter(&self) -> String {
        "*.lbl42".into()
    }
    fn open_formats(&self) -> Vec<suite42_app::FileFormat> {
        vec![
            suite42_app::FileFormat { id: "lbl42", title: "LBL42 label", extensions: &["lbl42"] },
            suite42_app::FileFormat { id: "table", title: "Table for labels", extensions: &["csv", "tsv", "xlsx", "xls", "ods"] },
        ]
    }
    fn save_formats(&self) -> Vec<suite42_app::FileFormat> {
        vec![suite42_app::FileFormat { id: "lbl42", title: "LBL42 label", extensions: &["lbl42"] }]
    }
    fn opens_as_import(&self, path: &Path) -> bool {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        matches!(ext.as_str(), "csv" | "tsv" | "txt" | "xlsx" | "xlsm" | "xls" | "ods")
    }
    /// A table opened directly becomes a list of labels on a 70 × 37 mm sheet with a first design.
    fn import_open(&mut self, path: &Path) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let table = label42::api::import_file(&name, &bytes, true)?;
        let stock = Stock::catalog()?.iter().find(|s| s.id == "apli-01212").cloned();
        let mut doc = match &stock {
            Some(s) => {
                let mut d = LabelDocument::new(s.width, s.height);
                d.output.stock = s.id.clone();
                d
            }
            None => LabelDocument::new(70.0, 37.0),
        };
        doc.data = Some(table);
        doc.batch.mode = Mode::List;
        starter_elements(&mut doc);
        doc.validate()?;
        self.install(doc, None);
        self.saved_revision = 0;
        Ok(())
    }
    fn supports_new(&self) -> bool {
        true
    }
    /// A blank label for the start window's choice: on an A4 sheet, or laid out for the chosen roll label.
    fn new_document(&mut self) -> Result<(), String> {
        if self.start.roll {
            let doc = match self.for_roll("blank") {
                Some(doc) => doc,
                None => {
                    let (w, h, _) = self.start_size().ok_or("Choose a label size.")?;
                    let mut doc = label42::templates::template("blank", lang(), None)?;
                    let (sx, sy) = (w / doc.label.width, h / doc.label.height);
                    for e in &mut doc.elements {
                        e.x *= sx;
                        e.width *= sx;
                        e.y *= sy;
                        e.height *= sy;
                    }
                    doc.label.width = w;
                    doc.label.height = h;
                    doc.output.target = Target::Roll;
                    doc.output.stock = "custom".into();
                    doc.output.printer = self.start_printer().id.into();
                    doc
                }
            };
            doc.validate()?;
            self.install(doc, Some("blank".into()));
            self.diameter = 4.0;
        } else {
            self.load_template("blank")?;
        }
        self.from_handoff = false;
        Ok(())
    }
    fn template_filters(&self) -> Vec<suite42_app::start::TemplateFilter> {
        use suite42_app::start::TemplateFilter;
        let strings = |list: &[&str]| list.iter().map(|s| tr(s)).collect::<Vec<_>>();
        let mut out = vec![
            TemplateFilter { id: "shelf".into(), label: tr("Template shelf"), options: strings(&["All Templates", "Home and Office", "Warehouse and Production"]), selected: self.start.shelf },
            TemplateFilter { id: "target".into(), label: tr("Print on"), options: strings(&["A4 Sheets", "Label Printer"]), selected: usize::from(self.start.roll) },
        ];
        if self.start.roll {
            let printers = label42::printers::printers().iter().map(|p| p.name.to_owned()).collect();
            out.push(TemplateFilter { id: "printer".into(), label: tr("Printer"), options: printers, selected: self.start.printer });
            let sizes = roll_sizes(self.start_printer()).iter().map(|(w, h, _)| trf("%@ × %@ mm", &[&canvas::mm(*w), &canvas::mm(*h)])).collect::<Vec<_>>();
            let selected = self.start.size.min(sizes.len().saturating_sub(1));
            out.push(TemplateFilter { id: "size".into(), label: tr("Label size"), options: sizes, selected });
        }
        out
    }
    fn set_template_filter(&mut self, id: &str, index: usize) {
        match id {
            "shelf" => self.start.shelf = index.min(2),
            "target" => self.start.roll = index == 1,
            "printer" => {
                // Keep the label size when the new printer takes it.
                let size = self.start_size().map(|s| s.2);
                self.start.printer = index.min(label42::printers::printers().len() - 1);
                let sizes = roll_sizes(self.start_printer());
                self.start.size = size.and_then(|s| sizes.iter().position(|x| x.2 == s)).unwrap_or(0);
            }
            "size" => self.start.size = index,
            _ => {}
        }
        self.save_start();
    }
    /// The toolbar's Shape button opens the Mac's Shape menu: Frame, Line | the six shapes | Mark.
    fn toolbar_menu(&self, id: u16) -> Option<Vec<Option<(u16, &'static str)>>> {
        use graphics::*;
        (id == ADD_SHAPE).then(|| {
            let mut menu = vec![Some((ADD_FRAME, "Frame")), Some((ADD_LINE, "Line")), None];
            menu.extend(SHAPE_COMMANDS.iter().zip(SHAPES).map(|(id, name)| Some((*id, name))));
            menu.extend([None, Some((ADD_MARK, "Mark…"))]);
            menu
        })
    }
    fn templates_pending(&self) -> bool {
        self.start.roll && self.start_size().is_some() && self.with_roll_gallery(|_| ()).is_none()
    }
    fn template_note(&self) -> Option<String> {
        if !self.start.roll {
            return None;
        }
        let (w, h, _) = self.start_size()?;
        let misses: Vec<String> = self.with_roll_gallery(|list| list.iter().filter(|e| e.2.is_none()).map(|e| e.1.clone()).collect())?;
        (!misses.is_empty()).then(|| trf("Do not fit %@ × %@ mm: %@", &[&canvas::mm(w), &canvas::mm(h), &misses.join(", ")]))
    }
    fn templates(&self) -> Vec<TemplateCard> {
        if self.start.roll {
            let Some((w, h, _)) = self.start_size() else { return vec![] };
            let detail = trf("Label printer · %@ × %@ mm", &[&canvas::mm(w), &canvas::mm(h)]);
            let infos = self.shelf_templates();
            return self.with_roll_gallery(|list| {
                list.iter()
                    .filter(|e| e.2.is_some())
                    .filter_map(|e| infos.iter().find(|t| t.id == e.0))
                    .map(|t| TemplateCard { id: t.id.into(), title: t.title.clone(), description: t.description.clone(), detail: detail.clone() })
                    .collect()
            })
            .unwrap_or_default();
        }
        let catalog = Stock::catalog().ok();
        self.shelf_templates()
            .into_iter()
            .map(|t| {
                let detail = if t.stock == "roll" {
                    trf("Label printer · %@ × %@ mm", &[&canvas::mm(t.width), &canvas::mm(t.height)])
                } else {
                    let name = catalog.and_then(|c| c.iter().find(|s| s.id == t.stock)).map(|s| s.name.clone()).unwrap_or_else(|| t.stock.clone());
                    trf("Buy: %@ · %@ per sheet", &[&name, &t.per_sheet.to_string()])
                };
                TemplateCard { id: t.id.into(), title: t.title, description: t.description, detail }
            })
            .collect()
    }
    fn template_preview(&self, id: &str) -> Option<TemplatePreview> {
        let rolled = if self.start.roll { self.with_roll_gallery(|list| list.iter().find(|e| e.0 == id).and_then(|e| e.2.clone())).flatten().or_else(|| self.for_roll(id)) } else { None };
        let doc = match rolled {
            Some(doc) => doc,
            None => label42::templates::template(id, lang(), None).ok()?,
        };
        let dpi = (320.0 * 25.4 / doc.label.width.max(doc.label.height)).clamp(36.0, 600.0);
        let picture = Picture::from_png(&output::label_png(&doc, 0, dpi).ok()?).ok()?;
        Some(TemplatePreview { width: picture.width, height: picture.height, rgba: picture.rgba.into() })
    }
    fn new_from_template(&mut self, id: &str) -> Result<(), String> {
        if self.start.roll {
            let doc = self.with_roll_gallery(|list| list.iter().find(|e| e.0 == id).and_then(|e| e.2.clone())).flatten().or_else(|| self.for_roll(id));
            let doc = doc.ok_or("This template does not fit the chosen label size.")?;
            self.install(doc, Some(id.into()));
            self.diameter = 4.0;
        } else {
            self.load_template(id)?;
        }
        self.from_handoff = false;
        Ok(())
    }
    /// The sheet or label printer the document prints on, beside the Print button.
    fn toolbar_caption(&self) -> Option<String> {
        let doc = self.doc.as_ref()?;
        Some(match doc.output.target {
            Target::Roll => label42::printers::find(&doc.output.printer).map(|p| p.name.to_owned()).unwrap_or_else(|_| tr("Label printer")),
            Target::Sheet => match label42::batch::stock(doc) {
                Ok(s) if s.id != "custom" => s.name,
                _ => format!("{} × {} mm", canvas::mm(doc.label.width), canvas::mm(doc.label.height)),
            },
        })
    }
    /// The selected element's properties apply live in the inspector.
    fn input_live(&self, id: u16) -> bool {
        id == EDIT_ELEMENT
    }
    fn toolbar_primary(&self) -> Option<u16> {
        self.doc.as_ref().map(|_| PRINT)
    }
    fn open(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
        let mut doc = LabelDocument::from_json(&text)?;
        if doc.elements.is_empty() && doc.data.as_ref().is_some_and(|d| !d.headers.is_empty()) {
            starter_elements(&mut doc);
        }
        self.install(doc, None);
        self.from_handoff = path.parent().is_some_and(|p| p == handoff_folder());
        Ok(())
    }
    fn save(&mut self, path: &Path) -> Result<(), String> {
        let doc = self.doc.as_ref().ok_or("Create or open a label first.")?;
        std::fs::write(path, doc.to_json()).map_err(|e| format!("Could not save {}: {e}", path.display()))?;
        self.saved_revision = self.revision;
        self.from_handoff = false;
        Ok(())
    }
    fn can_save(&self) -> bool {
        self.doc.is_some()
    }
    fn can_save_in_place(&self) -> bool {
        !self.from_handoff
    }
    fn dirty(&self) -> bool {
        self.doc.is_some() && self.revision != self.saved_revision
    }
    fn can_undo(&self) -> bool {
        self.doc.is_some() && !self.undo.is_empty()
    }
    fn can_redo(&self) -> bool {
        self.doc.is_some() && !self.redo.is_empty()
    }
    fn items(&self) -> Vec<String> {
        self.doc
            .as_ref()
            .map(|d| d.elements.iter().map(|e| if e.name.is_empty() { tr(kind_name(&e.kind)) } else { e.name.clone() }).collect())
            .unwrap_or_default()
    }
    fn list_visible(&self) -> bool {
        false
    }
    fn selected(&self) -> usize {
        self.element.unwrap_or(0)
    }
    fn select(&mut self, index: usize) {
        if self.doc.as_ref().is_some_and(|d| index < d.elements.len()) {
            self.element = Some(index);
        }
    }
    fn text(&self) -> String {
        self.summary_text()
    }
    fn text_readonly(&self) -> bool {
        true
    }
    fn edit(&mut self, _text: String) -> Result<(), String> {
        Err("Edit the label on the canvas.".into())
    }
    fn status(&self) -> String {
        match self.report() {
            None => tr("Create a label or open one to start."),
            Some(Err(e)) => e,
            Some(Ok(r)) => {
                let (labels, problems) = (count(r.labels, "label", "labels"), count(r.problems.len(), "problem", "problems"));
                if r.stock.id == "roll" {
                    format!("{labels} · {problems} | {}", tr("Label printer"))
                } else {
                    format!("{labels} · {} · {problems} | {}", count(r.pages, "sheet", "sheets"), r.stock.name)
                }
            }
        }
    }
    fn canvas_pointer_modifiers(&self) -> bool {
        true
    }
    fn canvas_scene(&self) -> Option<CanvasScene> {
        let mut c = Canvas::new(true);
        self.paint(&mut c);
        Some(CanvasScene { viewport: suite42_app::Viewport::default(), items: c.items })
    }
    fn canvas_event(&mut self, event: CanvasEvent) -> Result<(), String> {
        match event {
            CanvasEvent::PointerDown(p) | CanvasEvent::PointerDownModified { point: p, .. } => {
                let regions = self.regions();
                let Some(region) = Canvas::find(&regions, p).cloned() else { return Ok(()) };
                if let (CanvasEvent::PointerDownModified { modifiers, .. }, Hit::ElementBox(i) | Hit::Element(i)) = (&event, &region.hit) {
                    if *modifiers != 0 && self.element.is_some() {
                        self.extend_selection(*i);
                        return Ok(());
                    }
                }
                if let Hit::ElementBox(i) = region.hit {
                    // A click on one of several selected elements keeps the others selected.
                    let keep = self.doc.as_ref().is_some_and(|d| self.selection_ids().contains(&d.elements[i].id));
                    let others_ids: Vec<String> = if keep { self.selection_ids() } else { vec![] };
                    if let Some(doc) = &self.doc {
                        let e = &doc.elements[i];
                        let scale = self.preview_scale();
                        let mate_ids = if keep { others_ids.clone() } else { label42::arrange::with_groups(doc, &[e.id.clone()]) };
                        let others = doc.elements.iter().enumerate().filter(|(j, x)| *j != i && !x.locked && mate_ids.contains(&x.id)).map(|(j, x)| (j, (x.x, x.y))).collect();
                        if !e.locked && scale > 0.0 {
                            self.drag = Some(Drag { element: i, others, start: p, origin: (e.x, e.y), scale, before: doc.to_json(), revision: self.revision, moved: false });
                        }
                    }
                    if keep {
                        let id = self.doc.as_ref().map(|d| d.elements[i].id.clone()).unwrap_or_default();
                        self.also = others_ids.into_iter().filter(|x| *x != id).collect();
                        self.element = Some(i);
                        return Ok(());
                    }
                }
                self.activate(region.hit)
            }
            CanvasEvent::DoubleClick(p) => {
                let regions = self.regions();
                match Canvas::find(&regions, p).map(|r| r.hit.clone()) {
                    Some(Hit::Place(slot)) => self.click_place(slot, true),
                    Some(Hit::ElementBox(i)) | Some(Hit::Element(i)) => {
                        self.element = Some(i);
                        self.pending_command = Some(EDIT_ELEMENT);
                        Ok(())
                    }
                    _ => Ok(()),
                }
            }
            CanvasEvent::PointerMove(p) => {
                let Some(drag) = &mut self.drag else { return Ok(()) };
                let (dx, dy) = ((p.x - drag.start.x) / drag.scale, (p.y - drag.start.y) / drag.scale);
                if !drag.moved && dx.hypot(dy) * drag.scale < 3.0 {
                    return Ok(());
                }
                drag.moved = true;
                let (i, (x, y)) = (drag.element, drag.origin);
                let others = drag.others.clone();
                let r = |v: f64| (v * 10.0).round() / 10.0;
                if let Some(e) = self.doc.as_mut().and_then(|d| d.elements.get_mut(i)) {
                    let (nx, ny) = (r(x + dx), r(y + dy));
                    let (sx, sy) = (nx - x, ny - y);
                    e.x = nx;
                    e.y = ny;
                    for (j, (ox, oy)) in others {
                        if let Some(o) = self.doc.as_mut().and_then(|d| d.elements.get_mut(j)) {
                            o.x = ((ox + sx) * 100.0).round() / 100.0;
                            o.y = ((oy + sy) * 100.0).round() / 100.0;
                        }
                    }
                }
                self.revision = self.fresh_revision();
                self.invalidate();
                Ok(())
            }
            CanvasEvent::PointerUp(_) | CanvasEvent::Cancel => {
                if let Some(drag) = self.drag.take() {
                    if drag.moved {
                        if matches!(event, CanvasEvent::Cancel) {
                            self.doc = Some(LabelDocument::from_json(&drag.before)?);
                            self.revision = drag.revision;
                        } else {
                            self.undo.push((drag.before, drag.revision));
                            self.redo.clear();
                        }
                        self.settle();
                    }
                }
                Ok(())
            }
            CanvasEvent::Key { code, .. } => match code {
                VK_DELETE if self.element.is_some() => suite42_app::App::action(self, DELETE_ELEMENT),
                VK_LEFT => self.nudge(-0.5, 0.0),
                VK_RIGHT => self.nudge(0.5, 0.0),
                VK_UP => self.nudge(0.0, -0.5),
                VK_DOWN => self.nudge(0.0, 0.5),
                VK_ESCAPE => {
                    self.element = None;
                    Ok(())
                }
                _ => Ok(()),
            },
        }
    }
    fn take_pending_command(&mut self) -> Option<u16> {
        self.pending_command.take()
    }
    fn actions(&self) -> &'static [(u16, &'static str)] {
        &[]
    }
    fn command_specs(&self) -> Vec<CommandSpec> {
        let spec = |id, title, accelerator, group| CommandSpec { id, title, accelerator, group };
        vec![
            spec(VIEW_LABEL, "Label View", None, "View"),
            spec(VIEW_SHEET, "Sheet View", None, "View"),
            spec(ADD_TEXT, "Add Text", None, "Label"),
            spec(ADD_CODE, "Add QR or Barcode…", None, "Label"),
            spec(ADD_PICTURE, "Add Picture…", None, "Label"),
            spec(ADD_MARK, "Add Mark…", None, "Label"),
            spec(ADD_FRAME, "Add Frame", None, "Label"),
            spec(EDIT_ELEMENT, "Edit Element…", Some("F2"), "Label"),
            spec(DELETE_ELEMENT, "Delete Element", None, "Label"),
            spec(graphics::ADD_ICON, "Add Icon…", None, "Label"),
            spec(graphics::ADD_SHAPE, "Add Shape…", None, "Label"),
            spec(graphics::ADD_LINE, "Line", None, "Label"),
            spec(graphics::ADD_ELLIPSE, "Ellipse", None, "Label"),
            spec(graphics::ADD_POLYGON, "Polygon", None, "Label"),
            spec(graphics::ADD_STAR, "Star", None, "Label"),
            spec(graphics::ADD_SEAL, "Seal", None, "Label"),
            spec(graphics::ADD_WAVY, "Wavy shape", None, "Label"),
            spec(graphics::ADD_TAG, "Tag", None, "Label"),
            spec(graphics::FILL, "Fill…", None, "Graphics"),
            spec(graphics::OUTLINE, "Outline…", None, "Graphics"),
            spec(graphics::TYPE, "Type…", None, "Graphics"),
            spec(graphics::LOOK, "Appearance…", None, "Graphics"),
            spec(graphics::PALETTE, "Apply Palette…", None, "Graphics"),
            spec(graphics::FRONT, "Bring to Front", None, "Graphics"),
            spec(graphics::FORWARD, "Bring Forward", None, "Graphics"),
            spec(graphics::BACKWARD, "Send Backward", None, "Graphics"),
            spec(graphics::BACK, "Send to Back", None, "Graphics"),
            spec(graphics::GROUP, "Group With…", None, "Graphics"),
            spec(graphics::UNGROUP, "Ungroup", None, "Graphics"),
            spec(CHOOSE_SHEET, "Choose Sheet…", None, "Label"),
            spec(CABLE_DIAMETER, "Cable Diameter…", None, "Label"),
            spec(MODE_SAME, "All the Same", None, "Fill"),
            spec(MODE_LIST, "Each Different", None, "Fill"),
            spec(MODE_NUMBERED, "Numbered", None, "Fill"),
            spec(EDIT_LIST, "Edit List…", None, "Fill"),
            spec(PASTE_LIST, "Paste List…", None, "Fill"),
            spec(OPEN_LIST, "Open CSV or XLSX…", None, "Fill"),
            spec(FILL_SHEET, "Fill the Whole Sheet", None, "Fill"),
            spec(NUMBERING, "Numbering…", None, "Fill"),
            spec(COPIES, "Copies…", None, "Fill"),
            spec(ADD_COLUMN, "Add Column…", None, "Fill"),
            spec(ADD_ROW, "Add Row", None, "Fill"),
            spec(DELETE_ROW, "Delete Row", None, "Fill"),
            spec(TARGET_SHEET, "A4 Sheet", None, "Output"),
            spec(TARGET_ROLL, "Label Printer", None, "Output"),
            spec(TEST_SHEET, "Test Sheet…", None, "Output"),
            spec(PRINT, "Print…", Some("Ctrl+P"), "Output"),
            spec(SAVE_PDF, "Save PDF…", None, "Output"),
            spec(PRINTER_FILE, "Save Printer File…", None, "Output"),
            spec(SHIFT_LEFT, "Shift Print Left 0.5 mm", None, "Output"),
            spec(SHIFT_RIGHT, "Shift Print Right 0.5 mm", None, "Output"),
            spec(SHIFT_UP, "Shift Print Up 0.5 mm", None, "Output"),
            spec(SHIFT_DOWN, "Shift Print Down 0.5 mm", None, "Output"),
            spec(SHIFT_RESET, "Reset Print Shift", None, "Output"),
            spec(CHOOSE_PRINTER, "Choose Label Printer…", None, "Output"),
            spec(ROLL_GAP, "Gap Between Labels…", None, "Output"),
        ]
    }
    fn toolbar_command_visible(&self, id: u16) -> bool {
        matches!(id, VIEW_LABEL | VIEW_SHEET | ADD_TEXT | graphics::ADD_SHAPE | graphics::ADD_ICON | ADD_CODE | ADD_PICTURE)
    }
    fn command_state(&self, id: u16) -> suite42_app::CommandState {
        let doc = self.doc.as_ref();
        let checked = match id {
            MODE_SAME => doc.is_some_and(|d| d.batch.mode == Mode::Same),
            MODE_LIST => doc.is_some_and(|d| d.batch.mode == Mode::List),
            MODE_NUMBERED => doc.is_some_and(|d| d.batch.mode == Mode::Numbered),
            TARGET_SHEET => doc.is_some_and(|d| d.output.target == Target::Sheet),
            TARGET_ROLL => doc.is_some_and(|d| d.output.target == Target::Roll),
            FILL_SHEET => doc.is_some_and(|d| d.batch.fill_sheet),
            VIEW_LABEL => doc.is_some() && self.view == View::Label,
            VIEW_SHEET => doc.is_some() && self.view == View::Sheet,
            _ => false,
        };
        suite42_app::CommandState { enabled: self.enabled(id), checked }
    }
    fn enabled(&self, id: u16) -> bool {
        let Some(doc) = &self.doc else { return false };
        let sheet = doc.output.target == Target::Sheet;
        match id {
            UNDO => self.can_undo(),
            REDO => self.can_redo(),
            EDIT_ELEMENT | DELETE_ELEMENT | graphics::LOOK | graphics::FRONT | graphics::FORWARD | graphics::BACKWARD | graphics::BACK => self.element.is_some(),
            graphics::FILL | graphics::OUTLINE | graphics::TYPE | graphics::GROUP => self.graphics_request(id).is_some(),
            graphics::UNGROUP => self.selection_ids().iter().any(|i| doc.elements.iter().any(|e| &e.id == i && !e.group.is_empty())),
            graphics::PALETTE => !doc.elements.is_empty(),
            CABLE_DIAMETER => self.origin.as_deref() == Some("cable-flag"),
            TEST_SHEET | SHIFT_LEFT | SHIFT_RIGHT | SHIFT_UP | SHIFT_DOWN | SHIFT_RESET => sheet,
            PRINTER_FILE | CHOOSE_PRINTER | ROLL_GAP => !sheet,
            DELETE_ROW => self.row.is_some_and(|r| doc.data.as_ref().is_some_and(|d| r < d.rows.len())),
            EDIT_CELL => self.cell.is_some(),
            _ => true,
        }
    }
    fn default_print_command(&self) -> Option<u16> {
        Some(PRINT)
    }
    fn print_job(&self, id: u16) -> Option<PrintJob> {
        (id == PRINT).then(|| self.sheet_pdf(false).ok().map(|pdf| PrintJob::ActualSizePdf(pdf.into()))).flatten()
    }
    fn file_actions(&self) -> &'static [FileAction] {
        &FILE_ACTIONS
    }
    fn file_input_request(&self, id: u16) -> Option<InputRequest> {
        let doc = self.doc.as_ref()?;
        (id == PRINTER_FILE).then(|| InputRequest {
            title: "Save Printer File",
            fields: vec![
                ("Label printer", label42::printers::find(&doc.output.printer).map(|p| p.name.to_owned()).unwrap_or_default()),
                ("Gap between labels, mm", canvas::mm(doc.output.roll_gap)),
            ],
        })
    }
    fn configured_file_action(&self, id: u16, values: &[String]) -> Result<FileAction, String> {
        if id != PRINTER_FILE {
            return FILE_ACTIONS.iter().find(|a| a.id == id).copied().ok_or_else(|| "Unknown command".into());
        }
        let name = values.first().map(String::as_str).unwrap_or("");
        let printer = label42::printers::printers().iter().find(|p| p.name == name).ok_or("Choose a label printer from the list.")?;
        Ok(PRINTER_ACTIONS.iter().find(|a| a.extension == printer.extension()).copied().unwrap_or(PRINTER_ACTIONS[0]))
    }
    fn suggested_export_name(&self, id: u16) -> Option<String> {
        match id {
            TEST_SHEET => Some(tr("Test sheet")),
            SAVE_PDF | PRINTER_FILE => Some(tr("Labels")),
            _ => None,
        }
    }
    fn file_action_with_input(&mut self, id: u16, path: &Path, values: &[String]) -> Result<(), String> {
        if id == PRINTER_FILE {
            let name = values.first().cloned().unwrap_or_default();
            let printer = label42::printers::printers().iter().find(|p| p.name == name).ok_or("Choose a label printer from the list.")?;
            let gap = number(values.get(1).map(String::as_str).unwrap_or("3"), "Gap")?;
            self.change(|d| {
                d.output.printer = printer.id.into();
                d.output.roll_gap = gap;
                d.output.target = Target::Roll;
                if printer.id.starts_with("brother") && d.output.media.is_empty() {
                    d.output.media = "DK-22205".into();
                }
                Ok(())
            })?;
        }
        self.file_action(id, path)
    }
    fn file_action(&mut self, id: u16, path: &Path) -> Result<(), String> {
        match id {
            OPEN_LIST => self.import_list_file(path),
            ADD_PICTURE => {
                let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                let mime = match ext.as_str() {
                    "png" => "image/png",
                    "jpg" | "jpeg" => "image/jpeg",
                    "svg" => "image/svg+xml",
                    _ => return Err("Choose a PNG, JPEG or SVG picture.".into()),
                };
                let (w, h) = match image::image_dimensions(path) {
                    Ok((w, h)) if w > 0 && h > 0 => (f64::from(w), f64::from(h)),
                    _ => (1.0, 1.0),
                };
                let doc = self.doc.as_ref().ok_or("Choose a label first.")?;
                let box_w = doc.label.width * 0.4;
                let box_h = (box_w * h / w).min(doc.label.height * 0.8);
                let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| tr("Picture"));
                self.add_element(name, Kind::Image(label42::design::Image { mime: mime.into(), data: STANDARD.encode(bytes) }), (box_w, box_h))
            }
            TEST_SHEET => Self::write_export(path, &self.sheet_pdf(true)?),
            SAVE_PDF => Self::write_export(path, &self.sheet_pdf(false)?),
            PRINTER_FILE => Self::write_export(path, &self.printer_file()?.0),
            _ => Err("Unknown command".into()),
        }
    }
    fn input_request(&self, id: u16) -> Option<InputRequest> {
        if (graphics::ADD_SHAPE..=graphics::UNGROUP).contains(&id) {
            return self.doc.as_ref().and_then(|_| self.graphics_request(id));
        }
        let doc = self.doc.as_ref();
        let request = |title, fields| Some(InputRequest { title, fields });
        match id {
            _ if doc.is_none() => None,
            EDIT_CELL => {
                let (row, col) = self.cell?;
                let data = doc?.data.as_ref()?;
                let name = data.headers.get(col)?.clone();
                match row {
                    None => request("Rename Column", vec![("Column name", name)]),
                    Some(r) => request("Edit Cell", vec![("Value", data.rows.get(r)?.get(col).cloned().unwrap_or_default())]),
                }
            }
            ADD_COLUMN => request("Add Column", vec![("Column name", self.default_column())]),
            EDIT_ELEMENT => self.element_request(),
            ADD_CODE => request(
                "Add QR or Barcode",
                vec![
                    ("Kind", Format::Qr.name().into()),
                    ("Content ({Column} takes the value from the list)", self.first_column().map(|c| format!("{{{c}}}")).unwrap_or_else(|| "https://".into())),
                ],
            ),
            ADD_MARK => request("Add Mark", vec![("Mark", Self::mark_names().into_iter().next().unwrap_or_default())]),
            EDIT_LIST => request("Edit List", vec![("One label per line; columns separated by tabs; the first line names the columns", self.list_text())]),
            PASTE_LIST => request("Paste List", vec![("Paste rows from a spreadsheet; the first row names the columns", String::new())]),
            NUMBERING => {
                let b = &doc?.batch;
                request(
                    "Numbering",
                    vec![
                        ("How many labels", b.count.to_string()),
                        ("Prefix", b.serial.prefix.clone()),
                        ("First number", b.serial.start.to_string()),
                        ("Step", b.serial.step.to_string()),
                        ("Digits (with leading zeros)", b.serial.digits.to_string()),
                        ("Suffix", b.serial.suffix.clone()),
                    ],
                )
            }
            COPIES => {
                let b = &doc?.batch;
                match b.mode {
                    Mode::List => request(
                        "Copies",
                        vec![
                            ("Copies of each row", b.copies.to_string()),
                            ("Copies from column", b.copies_column.clone().unwrap_or_else(|| NO_COLUMN.into())),
                            ("Rows to print, such as 1-5, 8 (empty for all)", b.rows.clone()),
                        ],
                    ),
                    _ => request(
                        "Copies",
                        vec![("Fill the whole sheet", if b.fill_sheet { "Yes" } else { "No" }.into()), ("Copies", b.copies.to_string())],
                    ),
                }
            }
            CHOOSE_SHEET => {
                let current = doc.and_then(|d| Stock::catalog().ok()?.iter().find(|s| s.id == d.output.stock).map(|s| s.name.clone())).unwrap_or_default();
                request("Choose Sheet", vec![("Number from the pack, or a size such as 70x37", current)])
            }
            CABLE_DIAMETER if self.origin.as_deref() == Some("cable-flag") => request("Cable Diameter", vec![("Cable diameter, mm", canvas::mm(self.diameter))]),
            CHOOSE_PRINTER => request(
                "Label Printer",
                vec![("Label printer", label42::printers::find(&doc?.output.printer).map(|p| p.name.to_owned()).unwrap_or_default())],
            ),
            ROLL_GAP => request("Gap Between Labels", vec![("Gap between labels, mm", canvas::mm(doc?.output.roll_gap))]),
            _ => None,
        }
    }
    fn input_choices(&self, id: u16) -> Vec<(usize, Vec<String>)> {
        if (graphics::ADD_SHAPE..=graphics::UNGROUP).contains(&id) {
            return self.graphics_choices(id);
        }
        let strings = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let printers = || label42::printers::printers().iter().map(|p| p.name.to_owned()).collect::<Vec<_>>();
        let formats = || Format::ALL.iter().map(|f| f.name().to_owned()).collect::<Vec<_>>();
        match id {
            ADD_CODE => vec![(0, formats())],
            ADD_MARK => vec![(0, Self::mark_names())],
            PRINTER_FILE | CHOOSE_PRINTER => vec![(0, printers())],
            COPIES => match self.mode() {
                Some(Mode::List) => {
                    let mut columns = vec![NO_COLUMN.to_owned()];
                    columns.extend(self.doc.as_ref().and_then(|d| d.data.as_ref()).map(|d| d.headers.clone()).unwrap_or_default());
                    vec![(1, columns)]
                }
                _ => vec![(0, strings(&YES_NO))],
            },
            EDIT_ELEMENT => match self.doc.as_ref().and_then(|d| d.elements.get(self.element?)).map(|e| &e.kind) {
                Some(Kind::Text(_)) => vec![(6, strings(&YES_NO)), (7, strings(&ALIGNS))],
                Some(Kind::Code(_)) => vec![(1, formats())],
                Some(Kind::Mark { .. }) => vec![(0, Self::mark_names())],
                _ => vec![],
            },
            _ => vec![],
        }
    }
    fn input_multiline_fields(&self, id: u16) -> Vec<usize> {
        match id {
            EDIT_LIST | PASTE_LIST => vec![0],
            EDIT_ELEMENT if self.doc.as_ref().and_then(|d| d.elements.get(self.element?)).is_some_and(|e| matches!(e.kind, Kind::Text(_))) => vec![0],
            _ => vec![],
        }
    }
    fn multiline_input(&self, id: u16) -> bool {
        matches!(id, EDIT_LIST | PASTE_LIST)
    }
    fn input_action(&mut self, id: u16, values: &[String]) -> Result<(), String> {
        if (graphics::ADD_SHAPE..=graphics::UNGROUP).contains(&id) {
            return self.graphics_input(id, values);
        }
        let value = |n: usize| values.get(n).map(String::as_str).unwrap_or("");
        match id {
            EDIT_CELL => {
                let (row, col) = self.cell.ok_or("Choose a cell in the table first.")?;
                self.set_cell(row, col, &suite42_app::from_native_text(value(0)))
            }
            ADD_COLUMN => self.add_column(value(0)),
            EDIT_ELEMENT => self.apply_element(values),
            ADD_CODE => {
                let format = Format::ALL.iter().copied().find(|f| f.name() == value(0)).map(Ok).unwrap_or_else(|| Format::parse(value(0)))?;
                let side = self.doc.as_ref().map_or(20.0, |d| d.label.height.min(d.label.width) * 0.7);
                let size = if format.is_linear() { (side * 2.2, side * 0.6) } else { (side, side) };
                self.add_element(format.name().into(), Kind::Code(Code { format, content: value(1).into(), caption: true }), size)
            }
            ADD_MARK => {
                let symbol = label42::symbols().iter().find(|s| s.name_in(lang()) == value(0) || s.id == value(0)).ok_or("Choose a mark from the list.")?;
                let side = self.doc.as_ref().map_or(10.0, |d| d.label.height.min(d.label.width) * 0.35);
                self.add_element(symbol.name_in(lang()), Kind::Mark { symbol: symbol.id.into() }, (side, side))
            }
            EDIT_LIST | PASTE_LIST => self.import_list_text(&suite42_app::from_native_text(value(0))),
            NUMBERING => {
                let count = whole(value(0), "How many labels")? as u32;
                let start = whole(value(2), "First number")?;
                let step = whole(value(3), "Step")?;
                let digits = whole(value(4), "Digits")?.min(32) as u8;
                let (prefix, suffix) = (value(1).to_owned(), value(5).to_owned());
                self.change(|d| {
                    d.batch.mode = Mode::Numbered;
                    d.batch.count = count;
                    d.batch.serial.prefix = prefix;
                    d.batch.serial.start = start;
                    d.batch.serial.step = step;
                    d.batch.serial.digits = digits;
                    d.batch.serial.suffix = suffix;
                    if !d.elements.iter().any(|e| match &e.kind {
                        Kind::Text(t) => t.content.to_lowercase().contains("{serial}"),
                        Kind::Code(c) => c.content.to_lowercase().contains("{serial}"),
                        _ => false,
                    }) {
                        // Numbers need somewhere to go: the first text gets the serial number.
                        if let Some(Kind::Text(t)) = d.elements.iter_mut().map(|e| &mut e.kind).find(|k| matches!(k, Kind::Text(_))) {
                            t.content.push_str(if t.content.is_empty() { "{serial}" } else { " {serial}" });
                        }
                    }
                    Ok(())
                })
            }
            COPIES => match self.mode() {
                Some(Mode::List) => {
                    let copies = whole(value(0), "Copies")? as u32;
                    let column = (value(1) != NO_COLUMN && !value(1).is_empty()).then(|| value(1).to_owned());
                    let rows = value(2).trim().to_owned();
                    self.change(|d| {
                        d.batch.copies = copies;
                        d.batch.copies_column = column;
                        d.batch.rows = rows;
                        Ok(())
                    })
                }
                _ => {
                    let fill = value(0) != "No";
                    let copies = whole(value(1), "Copies")? as u32;
                    self.change(|d| {
                        d.batch.fill_sheet = fill;
                        d.batch.copies = copies;
                        Ok(())
                    })
                }
            },
            CHOOSE_SHEET => self.choose_sheet(value(0)),
            CABLE_DIAMETER => {
                let diameter = number(value(0), "Cable diameter")?;
                let flag = label42::templates::cable_flag(lang(), diameter)?;
                self.diameter = diameter;
                self.change(|d| {
                    // The flag is drawn again for the new loop; the person's list and fill settings stay.
                    let (data, batch) = (d.data.take(), d.batch.clone());
                    *d = flag;
                    if data.is_some() {
                        d.data = data;
                        d.batch = batch;
                    }
                    Ok(())
                })
            }
            CHOOSE_PRINTER => {
                let printer = label42::printers::printers().iter().find(|p| p.name == value(0)).ok_or("Choose a label printer from the list.")?;
                self.activate(Hit::Printer(printer.id))
            }
            ROLL_GAP => {
                let gap = number(value(0), "Gap")?;
                self.change(|d| {
                    d.output.roll_gap = gap;
                    Ok(())
                })
            }
            _ => Err("Unknown command".into()),
        }
    }
    fn action(&mut self, id: u16) -> Result<(), String> {
        if (graphics::FRONT..=graphics::UNGROUP).contains(&id) || (graphics::ADD_LINE..=graphics::ADD_TAG).contains(&id) {
            return self.graphics_action(id);
        }
        match id {
            UNDO => self.step(true),
            REDO => self.step(false),
            VIEW_LABEL => self.activate(Hit::View(View::Label)),
            VIEW_SHEET => self.activate(Hit::View(View::Sheet)),
            ADD_ROW => self.add_row(),
            DELETE_ROW => self.delete_row(self.row.ok_or("Select a row in the table first.")?),
            ADD_TEXT => {
                let (w, h) = self.doc.as_ref().map(|d| (d.label.width * 0.8, (d.label.height * 0.3).max(5.0))).ok_or("Choose a label first.")?;
                let content = if lang() == "ru" { "Текст" } else { "Text" };
                self.add_element(
                    tr("Text"),
                    Kind::Text(Text { content: content.into(), size: 12.0, min_size: 6.0, bold: false, align: Align::Center, valign: VAlign::Middle, wrap: true, ..Text::default() }),
                    (w, h),
                )
            }
            ADD_FRAME => {
                let (w, h) = self.doc.as_ref().map(|d| (d.label.width - 3.0, d.label.height - 3.0)).ok_or("Choose a label first.")?;
                self.add_element(tr("Frame"), Kind::Rect { stroke: 0.4, fill: false, radius: 1.5 }, (w.max(1.0), h.max(1.0)))
            }
            DELETE_ELEMENT => {
                let i = self.element.ok_or("Select an element on the label first.")?;
                self.change(|d| {
                    d.elements.remove(i);
                    Ok(())
                })?;
                self.element = None;
                Ok(())
            }
            MODE_SAME | MODE_LIST | MODE_NUMBERED => {
                let mode = match id {
                    MODE_SAME => Mode::Same,
                    MODE_LIST => Mode::List,
                    _ => Mode::Numbered,
                };
                self.activate(Hit::Mode(mode))
            }
            FILL_SHEET => self.change(|d| {
                d.batch.fill_sheet = !d.batch.fill_sheet;
                Ok(())
            }),
            TARGET_SHEET => self.activate(Hit::Target(Target::Sheet)),
            TARGET_ROLL => self.activate(Hit::Target(Target::Roll)),
            SHIFT_LEFT => self.calibrate(-0.5, 0.0),
            SHIFT_RIGHT => self.calibrate(0.5, 0.0),
            SHIFT_UP => self.calibrate(0.0, -0.5),
            SHIFT_DOWN => self.calibrate(0.0, 0.5),
            SHIFT_RESET => self.change(|d| {
                d.output.calibration.offset_x = 0.0;
                d.output.calibration.offset_y = 0.0;
                Ok(())
            }),
            // Reached when the host cannot print or the PDF could not be made: say why.
            PRINT => self.sheet_pdf(false).map(|_| ()).and(Err("Printing is not available here; use Save PDF and print it at 100 %.".into())),
            _ => Err("Command unavailable".into()),
        }
    }
}

/// Win32 host on Windows; the egui host elsewhere.
#[cfg(windows)]
use win42::run as run_host;
#[cfg(not(windows))]
use egui42::run as run_host;
fn main() {
    let mut app = Lbl::default();
    app.remember_start(home_path());
    run_host(Box::new(app))
}

#[cfg(test)]
mod tests;
