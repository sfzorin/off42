//! What the LBL42 window shows under the host's tool strip, in the suite's editor frame: the canvas (one label large,
//! or the whole sheet or roll), the data table under it and the inspector on the right with the always-visible check.
use crate::canvas::{fit, mm, Canvas, Hit, Picture, Style, View, ACCENT, ACCENT_INK, ACCENT_SOFT, DESK, ERROR, ERROR_SOFT, LINE, MUTED, R, SELECT, SURFACE, TEXT};
use crate::graphics::{effective_fill, has_fill, has_outline};
use crate::words::{count, lang, tr, trf};
use crate::*;
use label42::design::{Brush, Mode, Target};
use suite42_app::TextAlign::{Center, Left, Right};

/// One page of the A4 output: the picture and, per place, what is printed there.
pub struct SheetView {
    pub pages: usize,
    pub slots: Vec<Option<usize>>,
    pub rows: Vec<Option<usize>>,
    pub problems: Vec<usize>,
    pub places: Vec<[f64; 4]>,
    pub picture: Picture,
}

impl SheetView {
    pub fn render(doc: &LabelDocument, page: usize) -> Result<Self, String> {
        let preview = output::sheet_preview(doc, page)?;
        let picture = Picture::from_png(&output::sheet_png(doc, page, 1000)?)?;
        Ok(Self { pages: preview.pages, slots: preview.slots, rows: preview.rows, problems: preview.problems, places: preview.places, picture })
    }
}

/// The canvas: the label or the sheet.
pub const CANVAS: R = [16.0, 12.0, 868.0, 464.0];
/// The data table under the canvas.
pub const TABLE: R = [16.0, 488.0, 868.0, 300.0];
/// The inspector on the right.
pub const SIDE: R = [900.0, 12.0, 324.0, 776.0];
/// Rows of the data table shown at once.
pub const VISIBLE_ROWS: usize = 8;
/// More places than any sheet has: "Clear Used Stickers" skips this many fewer.
pub const MAX_SKIP: usize = 1000;
const ROW_H: f64 = 22.0;
const SHOWN_COLUMNS: usize = 7;
const CHECK_TOP: f64 = 636.0;
/// Inspector content: left edge and width.
const IX: f64 = 914.0;
const IW: f64 = 296.0;
/// Colours offered in the inspector; More… opens the full fill form.
pub const SWATCHES: [&str; 7] = ["#000000", "#ffffff", "#c62828", "#ef6c00", "#2e7d32", "#1565c0", "#6a1b9a"];

fn short(text: &str, chars: usize) -> String {
    let one: String = text.replace('\n', " ");
    if one.chars().count() <= chars {
        one
    } else {
        format!("{}…", one.chars().take(chars.saturating_sub(1)).collect::<String>())
    }
}

fn heading(c: &mut Canvas, y: f64, title: &str) {
    c.label([IX, y, IW, 18.0], &tr(title), 10.5, true, MUTED, Left);
}

/// The selected text's size, bold and alignment, when the selection is a text.
fn text_of(e: &Element) -> Option<&Text> {
    match &e.kind {
        Kind::Text(t) => Some(t),
        _ => None,
    }
}

impl Lbl {
    pub(crate) fn paint(&self, c: &mut Canvas) {
        let Some(doc) = self.doc.as_ref() else {
            c.text([CANVAS[0], 300.0, 1208.0, 40.0], &tr("Create a label or open one to start."), 16.0, false, MUTED, Center, false);
            return;
        };
        let report = self.report();
        let problem_rows: Vec<usize> = match &report {
            Some(Ok(r)) => r.problems.iter().filter_map(|p| p.table_row).collect(),
            _ => vec![],
        };
        c.rect(CANVAS, DESK, LINE);
        match (self.view, doc.output.target) {
            (View::Label, _) => self.paint_label(c, doc),
            (View::Sheet, Target::Sheet) => self.paint_sheet(c),
            (View::Sheet, Target::Roll) => self.paint_roll(c, doc),
        }
        self.paint_table(c, doc, &problem_rows);
        c.rect(SIDE, SURFACE, LINE);
        match self.view {
            View::Label => match self.element.and_then(|i| doc.elements.get(i)) {
                Some(e) => self.paint_element(c, doc, e),
                None => self.paint_layers(c, doc),
            },
            View::Sheet => self.paint_output(c, doc),
        }
        self.paint_check(c, &report);
    }

    // ----- canvas ------------------------------------------------------------------------------------------

    /// The big label preview: where the label sits and scene units per millimetre (label view only).
    pub(crate) fn preview_frame(&self) -> Option<(R, f64)> {
        let doc = self.doc.as_ref().filter(|_| self.view == View::Label)?;
        let inner = [CANVAS[0] + 40.0, CANVAS[1] + 36.0, CANVAS[2] - 80.0, CANVAS[3] - 72.0];
        let r = fit(inner, doc.label.width, doc.label.height);
        Some((r, r[2] / doc.label.width))
    }

    pub(crate) fn preview_scale(&self) -> f64 {
        self.preview_frame().map_or(0.0, |(_, s)| s)
    }

    /// Which label the preview shows: a table row or the n-th label.
    fn shown_label(&self, doc: &LabelDocument, labels: usize) -> String {
        match (doc.batch.mode, self.row) {
            (Mode::List, Some(row)) => {
                let number = doc.data.as_ref().and_then(|d| d.row_numbers.get(row).copied()).unwrap_or(row + 2);
                trf("Row %@", &[&number.to_string()])
            }
            _ => trf("Label %@ of %@", &[&(self.label + 1).min(labels.max(1)).to_string(), &labels.to_string()]),
        }
    }

    fn paint_label(&self, c: &mut Canvas, doc: &LabelDocument) {
        if let Some(Ok(report)) = self.report() {
            c.label([CANVAS[0] + 14.0, CANVAS[1] + 8.0, 420.0, 20.0], &self.shown_label(doc, report.labels), 11.0, true, MUTED, Left);
        }
        let size = format!("{} × {} mm", mm(doc.label.width), mm(doc.label.height));
        c.label([CANVAS[0] + CANVAS[2] - 314.0, CANVAS[1] + 8.0, 300.0, 20.0], &size, 11.0, false, MUTED, Right);
        let Some((frame, s)) = self.preview_frame() else { return };
        c.rect([frame[0] + 3.0, frame[1] + 3.0, frame[2], frame[3]], [0xc9, 0xcd, 0xd3], [0xc9, 0xcd, 0xd3]);
        let pixels = (frame[2].max(frame[3]) * 2.0).clamp(64.0, 1600.0) as u32;
        self.with_label(pixels, |picture| match picture {
            Ok(p) => c.picture(frame, p),
            Err(e) => {
                c.rect(frame, SURFACE, LINE);
                c.text([frame[0] + 8.0, frame[1] + 8.0, frame[2] - 16.0, frame[3] - 16.0], e, 10.0, false, ERROR, Left, true);
            }
        });
        let selection = self.selection_ids();
        for (i, e) in doc.elements.iter().enumerate() {
            if e.hidden {
                continue;
            }
            let (w, h) = if (e.rotation.rem_euclid(180.0) - 90.0).abs() < 45.0 { (e.height, e.width) } else { (e.width, e.height) };
            let (cx, cy) = (e.x + e.width / 2.0, e.y + e.height / 2.0);
            let r = [frame[0] + (cx - w / 2.0) * s, frame[1] + (cy - h / 2.0) * s, (w * s).max(6.0), (h * s).max(6.0)];
            if self.element == Some(i) {
                c.outline([r[0] - 2.0, r[1] - 2.0, r[2] + 4.0, r[3] + 4.0], SELECT, 2.0);
            } else if selection.contains(&e.id) {
                c.outline([r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, r[3] + 2.0], SELECT, 1.0);
            }
            c.hit(r, Hit::ElementBox(i), if e.name.is_empty() { "Element" } else { &e.name });
        }
        c.text(
            [CANVAS[0] + 14.0, CANVAS[1] + CANVAS[3] - 26.0, CANVAS[2] - 28.0, 18.0],
            &tr("Drag to move; arrow keys nudge; double-click to edit."),
            9.5,
            false,
            MUTED,
            Center,
            false,
        );
    }

    /// Sheet rectangle in scene units and scene units per millimetre.
    pub(crate) fn sheet_frame() -> (R, f64) {
        let height = CANVAS[3] - 60.0;
        let scale = height / 297.0;
        let w = 210.0 * scale;
        ([CANVAS[0] + (CANVAS[2] - w) / 2.0, CANVAS[1] + 14.0, w, height], scale)
    }

    fn paint_sheet(&self, c: &mut Canvas) {
        let (frame, scale) = Self::sheet_frame();
        c.rect([frame[0] + 3.0, frame[1] + 3.0, frame[2], frame[3]], [0xd5, 0xd9, 0xdf], [0xd5, 0xd9, 0xdf]);
        let selected_row = self.row.filter(|_| self.mode() == Some(Mode::List));
        let pages = self.with_sheet(|sheet| match sheet {
            Err(e) => {
                c.rect(frame, SURFACE, LINE);
                c.text([frame[0] + 24.0, frame[1] + 40.0, frame[2] - 48.0, 120.0], e, 12.0, false, ERROR, Left, true);
                1
            }
            Ok(sheet) => {
                c.picture(frame, &sheet.picture);
                for (slot, place) in sheet.places.iter().enumerate() {
                    let r = [frame[0] + place[0] * scale, frame[1] + place[1] * scale, place[2] * scale, place[3] * scale];
                    let chosen = match selected_row {
                        Some(row) => sheet.rows[slot] == Some(row),
                        None => sheet.slots[slot] == Some(self.label),
                    };
                    if chosen {
                        c.outline([r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, r[3] + 2.0], SELECT, 2.0);
                    }
                    if sheet.problems.contains(&slot) {
                        c.outline(r, ERROR, 2.0);
                    }
                    c.hit(r, Hit::Place(slot), &format!("Place {}", slot + 1));
                }
                sheet.pages
            }
        });
        let y = frame[1] + frame[3] + 10.0;
        if pages > 1 {
            let x = frame[0];
            c.button_as([x, y, 30.0, 24.0], "◀", &tr("Previous page"), Hit::Page(-1), Style::Normal);
            c.label([x + 34.0, y, frame[2] - 68.0, 24.0], &trf("Page %@ of %@", &[&(self.page + 1).to_string(), &pages.to_string()]), 11.0, true, TEXT, Center);
            c.button_as([x + frame[2] - 30.0, y, 30.0, 24.0], "▶", &tr("Next page"), Hit::Page(1), Style::Normal);
        }
        let hint = tr("Click an empty place or double-click a label to mark it as already used.");
        let side = frame[0] + frame[2] + 24.0;
        c.text([side, frame[1] + 4.0, CANVAS[0] + CANVAS[2] - side - 16.0, 60.0], &hint, 9.5, false, MUTED, Left, true);
    }

    fn paint_roll(&self, c: &mut Canvas, doc: &LabelDocument) {
        // The roll: the current label three times, at true proportions with the chosen gap.
        let area = [CANVAS[0] + 60.0, CANVAS[1] + 20.0, CANVAS[2] - 120.0, CANVAS[3] - 60.0];
        let (w, h, gap) = (doc.label.width, doc.label.height, doc.output.roll_gap);
        let total = 3.0 * h + 2.0 * gap + 8.0;
        let s = (area[2] / (w + 8.0)).min(area[3] / total);
        let x0 = area[0] + (area[2] - (w + 8.0) * s) / 2.0;
        c.rect([x0, area[1], (w + 8.0) * s, total * s], [0xf3, 0xee, 0xe6], [0xd8, 0xd2, 0xc8]);
        let pixels = (w.max(h) * s * 2.0).clamp(64.0, 1600.0) as u32;
        self.with_label(pixels, |picture| {
            for k in 0..3 {
                let r = [x0 + 4.0 * s, area[1] + (4.0 + k as f64 * (h + gap)) * s, w * s, h * s];
                c.rect(r, SURFACE, [0xc9, 0xcd, 0xd3]);
                if let Ok(p) = picture {
                    c.picture(r, p);
                }
            }
        });
        c.text([CANVAS[0], CANVAS[1] + CANVAS[3] - 30.0, CANVAS[2], 20.0], &tr("Roll labels print one per page through the system dialog."), 9.5, false, MUTED, Center, false);
    }

    // ----- data table --------------------------------------------------------------------------------------

    /// First table row shown, kept inside the table.
    pub(crate) fn table_start(&self) -> usize {
        let rows = self.doc.as_ref().and_then(|d| d.data.as_ref()).map_or(0, |d| d.rows.len());
        self.table_top.min(rows.saturating_sub(VISIBLE_ROWS))
    }

    fn paint_table(&self, c: &mut Canvas, doc: &LabelDocument, problem_rows: &[usize]) {
        let [x, y, w, h] = TABLE;
        c.rect(TABLE, SURFACE, LINE);
        c.label([x + 12.0, y + 8.0, 56.0, 28.0], &tr("Data"), 14.0, true, TEXT, Left);
        let modes = [(Mode::Same, "All the Same"), (Mode::List, "Each Its Own"), (Mode::Numbered, "Numbered")];
        for (i, (mode, title)) in modes.iter().enumerate() {
            let style = if doc.batch.mode == *mode { Style::Selected } else { Style::Normal };
            c.button([x + 64.0 + i as f64 * 94.0, y + 8.0, 90.0, 28.0], &tr(title), Hit::Mode(*mode), style);
        }
        let tools = [("Paste from Excel", PASTE_LIST, 124.0), ("Open Table…", OPEN_LIST, 100.0), ("Add Row", ADD_ROW, 78.0), ("Numbering…", NUMBERING, 88.0), ("Copies…", COPIES, 72.0)];
        let mut tx = x + w - 12.0 - tools.iter().map(|t| t.2 + 4.0).sum::<f64>() + 4.0;
        for (title, id, width) in tools {
            c.button([tx, y + 8.0, width, 28.0], &tr(title), Hit::Command(id), Style::Normal);
            tx += width + 4.0;
        }
        let data = doc.data.as_ref().filter(|d| !d.headers.is_empty());
        // Second line: what the mode does, copies, and places to skip on a started sheet.
        let line = [x + 12.0, y + 44.0, 520.0, 24.0];
        match doc.batch.mode {
            Mode::Same => {
                let style = if doc.batch.fill_sheet { Style::Selected } else { Style::Normal };
                let mark = if doc.batch.fill_sheet { "✓ " } else { "" };
                c.button([line[0], line[1], 180.0, 24.0], &format!("{mark}{}", tr("Fill the whole sheet")), Hit::Command(FILL_SHEET), style);
                let text = if data.is_some() { tr("Every label takes the first row.") } else { tr("Every place gets the same label.") };
                let copies = if doc.batch.fill_sheet && doc.output.target == Target::Sheet { String::new() } else { format!(" · {}", trf("Copies: %@", &[&doc.batch.copies.to_string()])) };
                c.label([line[0] + 190.0, line[1], line[2] - 190.0, 24.0], &format!("{text}{copies}"), 10.5, false, MUTED, Left);
            }
            Mode::List => {
                let copies = match &doc.batch.copies_column {
                    Some(column) => trf("Copies from column “%@”", &[column]),
                    None => trf("Copies: %@", &[&doc.batch.copies.to_string()]),
                };
                let source = data.map(|d| d.source.clone()).filter(|s| !s.is_empty());
                let text = match source {
                    Some(s) => format!("{} · {copies}", short(&s, 48)),
                    None => format!("{} · {copies}", tr("One label per row.")),
                };
                c.label(line, &text, 10.5, false, MUTED, Left);
            }
            Mode::Numbered => {
                let b = &doc.batch;
                let first = b.serial.value(0).unwrap_or_default();
                let last = b.serial.value(u64::from(b.count.saturating_sub(1))).unwrap_or_default();
                c.label(line, &format!("{} · {first} … {last}", trf("Labels: %@", &[&b.count.to_string()])), 10.5, true, ACCENT_INK, Left);
            }
        }
        if doc.output.target == Target::Sheet {
            let used = doc.output.used.len();
            let sx = x + w - 12.0 - 104.0;
            c.label([sx - 200.0, y + 44.0, 196.0, 24.0], &tr("Skip on a started sheet"), 10.5, false, TEXT, Right);
            c.button_as([sx, y + 44.0, 30.0, 24.0], "−", &tr("Skip one fewer place"), Hit::Skip(-1), Style::Normal);
            c.label([sx + 32.0, y + 44.0, 40.0, 24.0], &used.to_string(), 12.0, true, TEXT, Center);
            c.button_as([sx + 74.0, y + 44.0, 30.0, 24.0], "+", &tr("Skip one more place"), Hit::Skip(1), Style::Normal);
        }
        // "+ Column" beside the table, as on the Mac.
        let plus_w = 84.0;
        c.button([x + w - 12.0 - plus_w, y + 76.0, plus_w, 24.0], &tr("+ Column"), Hit::Command(ADD_COLUMN), Style::Normal);
        let grid = [x + 12.0, y + 76.0, w - 30.0 - plus_w, h - 84.0];
        let Some(data) = data else {
            let message = match doc.batch.mode {
                Mode::Numbered => tr("Numbers go into the text with {serial}. Add a column to print a value from a table next to them."),
                _ => tr("No table yet. Paste rows, open a table or add a column to fill each label with its own values."),
            };
            c.rect(grid, [0xfb, 0xfb, 0xfc], LINE);
            c.text([grid[0] + 16.0, grid[1] + 20.0, grid[2] - 32.0, 60.0], &message, 11.0, false, MUTED, Center, true);
            return;
        };
        let bound = doc.used_columns();
        let (num_w, del_w, scroll_w) = (44.0, 26.0, 26.0);
        let shown = data.headers.len().min(SHOWN_COLUMNS);
        let col_w = (grid[2] - num_w - del_w - scroll_w) / shown.max(1) as f64;
        // Header: the column names; columns the label uses are marked.
        let hy = grid[1];
        c.rect([grid[0], hy, grid[2] - scroll_w, 24.0], DESK, LINE);
        c.label([grid[0] + 6.0, hy, num_w - 8.0, 24.0], "#", 10.0, true, MUTED, Left);
        for (k, name) in data.headers.iter().take(shown).enumerate() {
            let r = [grid[0] + num_w + k as f64 * col_w, hy, col_w, 24.0];
            let on = bound.contains(name);
            if on {
                c.rect(r, ACCENT_SOFT, ACCENT);
            }
            let caption = if on { format!("● {}", short(name, 22)) } else { short(name, 24) };
            c.label([r[0] + 6.0, r[1], r[2] - 12.0, r[3]], &caption, 10.5, true, if on { ACCENT_INK } else { TEXT }, Left);
            c.hit(r, Hit::Cell(None, k), &trf("Column %@", &[name]));
        }
        if data.headers.len() > shown {
            let more = (data.headers.len() - shown).to_string();
            c.label([grid[0], grid[1] + grid[3] - 2.0, grid[2] - scroll_w, 14.0], &trf("%@ more columns: Edit List… shows all of them.", &[&more]), 9.0, false, MUTED, Right);
        }
        let start = self.table_start();
        for (n, row) in data.rows.iter().enumerate().skip(start).take(VISIBLE_ROWS) {
            let ry = hy + 24.0 + (n - start) as f64 * ROW_H;
            let problem = problem_rows.contains(&n);
            let selected = self.row == Some(n);
            let (fill, stroke) = if selected { (ACCENT_SOFT, ACCENT) } else if problem { (ERROR_SOFT, ERROR) } else { (SURFACE, LINE) };
            c.rect([grid[0], ry, grid[2] - scroll_w, ROW_H], fill, stroke);
            let number = data.row_numbers.get(n).copied().unwrap_or(n + 2).to_string();
            let nr = [grid[0], ry, num_w, ROW_H];
            c.label([nr[0] + 6.0, ry, num_w - 8.0, ROW_H], &number, 9.5, selected, if problem { ERROR } else { MUTED }, Left);
            c.hit(nr, Hit::Row(n), &trf("Row %@", &[&number]));
            for k in 0..shown {
                let r = [grid[0] + num_w + k as f64 * col_w, ry, col_w, ROW_H];
                c.line((r[0], ry), (r[0], ry + ROW_H), LINE);
                let value = row.get(k).map(String::as_str).unwrap_or("");
                c.label([r[0] + 6.0, ry, r[2] - 12.0, ROW_H], &short(value, (col_w / 7.0) as usize), 10.5, false, TEXT, Left);
                let name = if value.trim().is_empty() { format!("{} {}", data.headers[k], number) } else { value.to_owned() };
                c.hit(r, Hit::Cell(Some(n), k), &name);
            }
            let dr = [grid[0] + grid[2] - scroll_w - del_w, ry, del_w, ROW_H];
            c.button_as(dr, "✕", &trf("Delete row %@", &[&number]), Hit::DeleteRow(n), Style::Quiet);
        }
        if data.rows.is_empty() {
            c.text([grid[0] + 16.0, hy + 34.0, grid[2] - 32.0, 40.0], &tr("No rows yet: + Row adds one, Paste… adds many."), 10.5, false, MUTED, Left, true);
        }
        // Scrolling when there are more rows than fit.
        if data.rows.len() > VISIBLE_ROWS {
            let sx = grid[0] + grid[2] - scroll_w + 2.0;
            c.button_as([sx, hy, scroll_w - 2.0, 24.0], "▲", &tr("Earlier rows"), Hit::TableScroll(-1), Style::Normal);
            let last = hy + 24.0 + (VISIBLE_ROWS - 1) as f64 * ROW_H;
            c.button_as([sx, last, scroll_w - 2.0, ROW_H], "▼", &tr("Later rows"), Hit::TableScroll(1), Style::Normal);
            let text = format!("{}–{} / {}", start + 1, (start + VISIBLE_ROWS).min(data.rows.len()), data.rows.len());
            c.label([sx - 4.0, hy + 26.0, scroll_w + 4.0, 16.0], &text, 7.5, false, MUTED, Center);
        }
    }

    // ----- inspector ---------------------------------------------------------------------------------------

    fn paint_element(&self, c: &mut Canvas, doc: &LabelDocument, e: &Element) {
        let kind = tr(kind_name(&e.kind));
        let title = if e.name.is_empty() || e.name == kind { kind.clone() } else { format!("{kind} · {}", e.name) };
        c.label([IX, 24.0, IW - 40.0, 24.0], &short(&title, 30), 14.0, true, TEXT, Left);
        c.button_as([IX + IW - 34.0, 24.0, 34.0, 24.0], "✕", &tr("Delete Element"), Hit::Command(DELETE_ELEMENT), Style::Normal);
        let mut y = 58.0;
        heading(c, y, "Content");
        y += 18.0;
        let content = match &e.kind {
            Kind::Text(t) => t.content.clone(),
            Kind::Code(code) => format!("{} · {}", code.format.name(), code.content),
            Kind::Mark { symbol } => label42::symbols().iter().find(|s| s.id == symbol).map(|s| s.name_in(lang())).unwrap_or_default(),
            _ => tr("Size, position and settings: Edit…"),
        };
        let r = [IX, y, IW, 52.0];
        c.rect(r, SURFACE, [0xc7, 0xcc, 0xd4]);
        c.text([r[0] + 8.0, r[1] + 6.0, r[2] - 16.0, r[3] - 12.0], &short(&content, 110), 11.0, false, TEXT, Left, true);
        c.hit(r, Hit::Command(EDIT_ELEMENT), &tr("Edit Element…"));
        y += 60.0;
        if matches!(e.kind, Kind::Text(_) | Kind::Code(_)) {
            heading(c, y, "Insert field");
            y += 20.0;
            let headers = doc.data.as_ref().map(|d| d.headers.clone()).unwrap_or_default();
            let serial = "serial".to_owned();
            let (mut x, top) = (IX, y);
            for column in headers.iter().chain(std::iter::once(&serial)) {
                let shown = if column == &serial { "№ serial".to_owned() } else { short(column, 22) };
                let w = (shown.chars().count() as f64 * 6.6 + 20.0).clamp(44.0, IW);
                if x + w > IX + IW {
                    x = IX;
                    y += 28.0;
                }
                if y > top + 28.0 {
                    break;
                }
                c.button([x, y, w, 24.0], &shown, Hit::Chip(column.clone()), Style::Quiet);
                c.outline([x, y, w, 24.0], ACCENT, 1.0);
                x += w + 6.0;
            }
            y = top + 62.0;
        }
        if let Some(t) = text_of(e) {
            heading(c, y, "Text");
            y += 20.0;
            let font = label42::fonts::fonts().iter().find(|f| f.id == t.font).map_or("Noto Sans", |f| f.name);
            c.button([IX, y, IW, 28.0], &trf("Font: %@", &[font]), Hit::Command(graphics::TYPE), Style::Normal);
            y += 34.0;
            c.button_as([IX, y, 30.0, 28.0], "−", &tr("Smaller text"), Hit::Grow(-1.0), Style::Normal);
            c.label([IX + 32.0, y, 54.0, 28.0], &format!("{} pt", mm(t.size)), 11.5, true, TEXT, Center);
            c.button_as([IX + 88.0, y, 30.0, 28.0], "+", &tr("Larger text"), Hit::Grow(1.0), Style::Normal);
            c.button_as([IX + 128.0, y, 32.0, 28.0], "B", &tr("Bold"), Hit::Bold, if t.bold { Style::Selected } else { Style::Normal });
            let aligns = [(Align::Left, "⇤", "Align Left"), (Align::Center, "↔", "Align Center"), (Align::Right, "⇥", "Align Right")];
            for (k, (align, shown, name)) in aligns.into_iter().enumerate() {
                let style = if t.align == align { Style::Selected } else { Style::Normal };
                c.button_as([IX + 170.0 + k as f64 * 42.0, y, 40.0, 28.0], shown, &tr(name), Hit::Align(align), style);
            }
            y += 38.0;
        }
        if has_fill(e) || matches!(e.kind, Kind::Icon { .. }) {
            heading(c, y, "Colour");
            y += 20.0;
            let current = match &e.kind {
                Kind::Icon { .. } => crate::graphics::effective_stroke(e).map(|s| s.color).unwrap_or_default(),
                _ => match effective_fill(e) {
                    Brush::Solid { color } => color,
                    _ => String::new(),
                },
            };
            for (k, hex) in SWATCHES.iter().enumerate() {
                let r = [IX + k as f64 * 34.0, y, 28.0, 28.0];
                let rgb = label42::design::parse_color(hex).map(|c| [c[0], c[1], c[2]]).unwrap_or([0, 0, 0]);
                c.rect(r, rgb, [0xb9, 0xbd, 0xc4]);
                if current.eq_ignore_ascii_case(hex) {
                    c.outline([r[0] - 3.0, r[1] - 3.0, r[2] + 6.0, r[3] + 6.0], SELECT, 2.0);
                }
                c.hit(r, Hit::Colour(hex), &trf("Colour %@", &[hex]));
            }
            let more = if matches!(e.kind, Kind::Icon { .. }) { graphics::OUTLINE } else { graphics::FILL };
            c.button([IX + 7.0 * 34.0, y, IW - 7.0 * 34.0, 28.0], &tr("More…"), Hit::Command(more), Style::Normal);
            y += 38.0;
        }
        let mut x = IX;
        if has_outline(e) && !matches!(e.kind, Kind::Icon { .. }) {
            c.button([x, y, 96.0, 28.0], &tr("Outline…"), Hit::Command(graphics::OUTLINE), Style::Normal);
            x += 100.0;
        }
        c.button([x, y, 96.0, 28.0], &tr("Appearance…"), Hit::Command(graphics::LOOK), Style::Normal);
        y += 40.0;
        heading(c, y, "Position");
        y += 20.0;
        c.label([IX, y, IW, 20.0], &format!("{} · {} mm · {} × {} mm", mm(e.x), mm(e.y), mm(e.width), mm(e.height)), 10.5, false, TEXT, Left);
        y += 24.0;
        let moves: [(&str, &str, Hit); 4] = [
            ("←", "Move left", Hit::Nudge(-0.5, 0.0)),
            ("→", "Move right", Hit::Nudge(0.5, 0.0)),
            ("↑", "Move up", Hit::Nudge(0.0, -0.5)),
            ("↓", "Move down", Hit::Nudge(0.0, 0.5)),
        ];
        for (k, (shown, name, hit)) in moves.into_iter().enumerate() {
            c.button_as([IX + k as f64 * 32.0, y, 30.0, 28.0], shown, &tr(name), hit, Style::Normal);
        }
        if text_of(e).is_none() {
            c.button_as([IX + 140.0, y, 30.0, 28.0], "−", &tr("Smaller"), Hit::Grow(-1.0), Style::Normal);
            c.button_as([IX + 172.0, y, 30.0, 28.0], "+", &tr("Larger"), Hit::Grow(1.0), Style::Normal);
        }
        c.button([IX + IW - 86.0, y, 86.0, 28.0], &tr("Edit…"), Hit::Command(EDIT_ELEMENT), Style::Normal);
        y += 34.0;
        c.button([IX, y, 146.0, 28.0], &tr("Bring to Front"), Hit::Command(graphics::FRONT), Style::Normal);
        c.button([IX + 150.0, y, 146.0, 28.0], &tr("Send to Back"), Hit::Command(graphics::BACK), Style::Normal);

    }

    fn paint_layers(&self, c: &mut Canvas, doc: &LabelDocument) {
        c.label([IX, 24.0, IW, 24.0], &tr("Label"), 14.0, true, TEXT, Left);
        let shape = format!("{} × {} mm", mm(doc.label.width), mm(doc.label.height));
        c.label([IX, 48.0, IW, 20.0], &shape, 10.5, false, MUTED, Left);
        c.button([IX, 76.0, 146.0, 28.0], &tr("Choose Sheet…"), Hit::Command(CHOOSE_SHEET), Style::Normal);
        if self.origin.as_deref() == Some("cable-flag") {
            c.button([IX + 150.0, 76.0, 146.0, 28.0], &trf("Cable: %@ mm…", &[&mm(self.diameter)]), Hit::Command(CABLE_DIAMETER), Style::Normal);
        }
        heading(c, 116.0, "Layers");
        let rows = 12;
        let start = self.element.unwrap_or(0).saturating_sub(rows - 1).min(doc.elements.len().saturating_sub(rows));
        let mut y = 136.0;
        for (i, e) in doc.elements.iter().enumerate().skip(start).take(rows) {
            let r = [IX, y, IW, 24.0];
            c.rect(r, SURFACE, LINE);
            let kind = tr(kind_name(&e.kind));
            let content = match &e.kind {
                Kind::Text(t) => t.content.clone(),
                Kind::Code(code) => format!("{} · {}", code.format.name(), code.content),
                _ => String::new(),
            };
            let name = if e.name.is_empty() { kind.clone() } else { e.name.clone() };
            c.label([r[0] + 8.0, r[1], 120.0, r[3]], &short(&name, 18), 10.5, true, TEXT, Left);
            c.label([r[0] + 130.0, r[1], r[2] - 138.0, r[3]], &short(&content, 26), 10.0, false, MUTED, Left);
            c.hit(r, Hit::Element(i), &name);
            y += 26.0;
        }
        if doc.elements.is_empty() {
            c.text([IX, y, IW, 40.0], &tr("The label is empty. Add text, a code or a picture from the tool strip."), 10.5, false, MUTED, Left, true);
        }
        let y = 470.0;
        heading(c, y, "Add");
        let adds = [("+ Mark", Hit::Command(ADD_MARK)), ("+ Frame", Hit::Command(ADD_FRAME)), ("Palette…", Hit::Command(graphics::PALETTE))];
        for (k, (title, hit)) in adds.into_iter().enumerate() {
            c.button([IX + k as f64 * 100.0, y + 20.0, 96.0, 28.0], &tr(title), hit, Style::Normal);
        }
    }

    fn paint_output(&self, c: &mut Canvas, doc: &LabelDocument) {
        heading(c, 24.0, "Print on");
        let sheet = doc.output.target == Target::Sheet;
        let pick = |on: bool| if on { Style::Selected } else { Style::Normal };
        c.button([IX, 44.0, 146.0, 32.0], &tr("A4 Sheets"), Hit::Target(Target::Sheet), pick(sheet));
        c.button([IX + 150.0, 44.0, 146.0, 32.0], &tr("Label Printer"), Hit::Target(Target::Roll), pick(!sheet));
        if sheet {
            heading(c, 90.0, "Sheet");
            match label42::batch::stock(doc) {
                Ok(s) => {
                    let name = if s.id == "custom" { format!("{} × {} mm", mm(doc.label.width), mm(doc.label.height)) } else { s.name.clone() };
                    c.text([IX, 110.0, IW, 34.0], &name, 12.0, true, TEXT, Left, true);
                    let per = (s.columns * s.rows).to_string();
                    let detail = format!("{} × {} = {} · {} × {} mm", s.columns, s.rows, trf("%@ per sheet", &[&per]), mm(s.width), mm(s.height));
                    c.label([IX, 146.0, IW, 18.0], &detail, 10.0, false, MUTED, Left);
                }
                Err(e) => c.text([IX, 110.0, IW, 40.0], &e, 10.5, false, ERROR, Left, true),
            }
            c.button([IX, 170.0, IW, 28.0], &tr("Choose Sheet…"), Hit::Command(CHOOSE_SHEET), Style::Normal);
            // Stickers already peeled off a started sheet: click places on the sheet, or count them here.
            heading(c, 210.0, "Used Stickers");
            c.text([IX, 228.0, IW, 30.0], &tr("Mark stickers already used on a started sheet; they are skipped"), 9.5, false, MUTED, Left, true);
            let used = doc.output.used.len();
            c.button_as([IX, 262.0, 30.0, 28.0], "−", &tr("Skip one fewer place"), Hit::Skip(-1), Style::Normal);
            c.label([IX + 32.0, 262.0, 40.0, 28.0], &used.to_string(), 12.0, true, TEXT, Center);
            c.button_as([IX + 74.0, 262.0, 30.0, 28.0], "+", &tr("Skip one more place"), Hit::Skip(1), Style::Normal);
            c.button([IX + 150.0, 262.0, 146.0, 28.0], &tr("Clear Used Stickers"), Hit::Skip(-(MAX_SKIP as i32)), Style::Normal);
            heading(c, 302.0, "Test Print and Adjustment");
            c.button([IX, 322.0, IW, 28.0], &tr("Test sheet"), Hit::Command(TEST_SHEET), Style::Normal);
            c.text([IX, 354.0, IW, 30.0], &tr("Print the test sheet on plain paper and hold it against the label sheet."), 9.5, false, MUTED, Left, true);
            let cal = &doc.output.calibration;
            let shift = trf("Printer shift: %@ mm across, %@ mm down", &[&mm(cal.offset_x), &mm(cal.offset_y)]);
            c.text([IX, 388.0, IW, 20.0], &shift, 10.5, false, TEXT, Left, true);
            let arrows: [(&str, &str, f64, f64); 4] = [("←", "Shift Print Left 0.5 mm", -0.5, 0.0), ("→", "Shift Print Right 0.5 mm", 0.5, 0.0), ("↑", "Shift Print Up 0.5 mm", 0.0, -0.5), ("↓", "Shift Print Down 0.5 mm", 0.0, 0.5)];
            for (k, (shown, name, dx, dy)) in arrows.into_iter().enumerate() {
                c.button_as([IX + k as f64 * 34.0, 412.0, 32.0, 28.0], shown, &tr(name), Hit::Calibrate(dx, dy), Style::Normal);
            }
            c.button([IX + 150.0, 412.0, 146.0, 28.0], &tr("Reset"), Hit::Command(SHIFT_RESET), Style::Normal);
            heading(c, 452.0, "Printing");
            c.button([IX, 472.0, 146.0, 32.0], &tr("Print…"), Hit::Command(PRINT), Style::Normal);
            c.button([IX + 150.0, 472.0, 146.0, 32.0], &tr("Save as PDF…"), Hit::Command(SAVE_PDF), Style::Normal);
        } else {
            heading(c, 90.0, "Label printer");
            let printer = label42::printers::find(&doc.output.printer).ok();
            for (i, p) in label42::printers::printers().iter().enumerate() {
                let r = [IX, 110.0 + i as f64 * 30.0, IW, 28.0];
                let chosen = printer.is_some_and(|x| x.id == p.id);
                let mark = if chosen { "● " } else { "○ " };
                c.rect(r, if chosen { ACCENT_SOFT } else { SURFACE }, if chosen { ACCENT } else { LINE });
                c.label([r[0] + 10.0, r[1], r[2] - 20.0, r[3]], &format!("{mark}{}", p.name), 11.0, chosen, TEXT, Left);
                c.hit(r, Hit::Printer(p.id), p.name);
            }
            let y = 110.0 + label42::printers::printers().len() as f64 * 30.0 + 6.0;
            c.label([IX, y, 220.0, 28.0], &trf("Gap between labels: %@ mm", &[&mm(doc.output.roll_gap)]), 11.0, false, TEXT, Left);
            c.button_as([IX + IW - 66.0, y, 32.0, 28.0], "−", &tr("Smaller gap"), Hit::Gap(-0.5), Style::Normal);
            c.button_as([IX + IW - 32.0, y, 32.0, 28.0], "+", &tr("Larger gap"), Hit::Gap(0.5), Style::Normal);
            let y = y + 44.0;
            heading(c, y, "Printing");
            c.button([IX, y + 20.0, 146.0, 32.0], &tr("Print…"), Hit::Command(PRINT), Style::Normal);
            c.button([IX + 150.0, y + 20.0, 146.0, 32.0], &tr("Save as PDF…"), Hit::Command(SAVE_PDF), Style::Normal);
            c.button([IX, y + 56.0, IW, 32.0], &tr("Save Printer File…"), Hit::Command(PRINTER_FILE), Style::Normal);
        }

    }

    /// The check: counts and problems, always visible at the bottom of the inspector.
    fn paint_check(&self, c: &mut Canvas, report: &Option<Result<label42::Report, String>>) {
        let y = CHECK_TOP;
        c.line((SIDE[0] + 1.0, y - 8.0), (SIDE[0] + SIDE[2] - 1.0, y - 8.0), LINE);
        heading(c, y, "Check");
        let Some(report) = report else { return };
        match report {
            Err(e) => {
                c.rect([IX, y + 22.0, 4.0, 40.0], ERROR, ERROR);
                c.text([IX + 12.0, y + 22.0, IW - 12.0, 60.0], e, 11.0, true, ERROR, Left, true);
            }
            Ok(r) => {
                let parts = [
                    count(r.labels, "label", "labels"),
                    count(r.pages, "sheet", "sheets"),
                    count(r.skipped, "skipped", "skipped"),
                    count(r.free, "free", "free"),
                    count(r.problems.len() + r.more_problems, "problem", "problems"),
                ];
                let text = if r.stock.id == "roll" { format!("{} · {}", parts[0], parts[4]) } else { parts.join(" · ") };
                let bar = if r.problems.is_empty() { [0x1e, 0x8e, 0x4f] } else { ERROR };
                c.rect([IX, y + 22.0, 4.0, 36.0], bar, bar);
                c.text([IX + 12.0, y + 22.0, IW - 12.0, 36.0], &text, 11.0, true, TEXT, Left, true);
                if r.problems.is_empty() {
                    c.label([IX + 12.0, y + 62.0, IW - 12.0, 20.0], &tr("No problems"), 10.5, false, MUTED, Left);
                }
                for (i, p) in r.problems.iter().take(3).enumerate() {
                    let message = match p.source_row {
                        Some(row) => trf("Row %@: %@", &[&row.to_string(), &p.message]),
                        None => p.message.clone(),
                    };
                    let area = [IX, y + 62.0 + i as f64 * 28.0, IW, 26.0];
                    c.rect(area, ERROR_SOFT, ERROR_SOFT);
                    c.label([area[0] + 8.0, area[1], area[2] - 16.0, area[3]], &short(&message, 44), 10.0, false, ERROR, Left);
                    c.hit(area, Hit::Problem(i), &message);
                }
            }
        }
    }
}
