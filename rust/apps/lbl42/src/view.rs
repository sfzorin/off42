//! What the LBL42 window shows: the gallery of finished labels, or the document on its real sheet with the fill list,
//! the label being edited, the print switch and the always-visible summary.
use crate::canvas::{fit, mm, Canvas, Hit, Picture, Style, ACCENT, ACCENT_INK, ACCENT_SOFT, DESK, ERROR, ERROR_SOFT, HEIGHT, LINE, MUTED, PRO, PRO_SOFT, R, SELECT, SURFACE, TEXT, WIDTH};
use crate::words::{count, lang, tr, trf};
use crate::*;
use label42::design::{Mode, Target};
use label42::templates::{Shelf, TemplateInfo};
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

/// A gallery card: the finished sample and which sheet to buy for it.
pub struct Card {
    pub info: TemplateInfo,
    pub sample: Option<Picture>,
    pub sheet: String,
    pub analogs: Vec<String>,
}

fn cards() -> Vec<Card> {
    label42::templates::templates(lang())
        .into_iter()
        .map(|info| {
            let sample = label42::templates::template(info.id, lang(), None).ok().and_then(|doc| {
                let dpi = (240.0 * 25.4 / doc.label.width.max(doc.label.height)).clamp(36.0, 600.0);
                output::label_png(&doc, 0, dpi).ok().and_then(|png| Picture::from_png(&png).ok())
            });
            let stock = Stock::catalog().ok().and_then(|c| c.iter().find(|s| s.id == info.stock));
            let sheet = stock.map(|s| s.name.clone()).unwrap_or_default();
            let analogs = stock
                .and_then(|s| label42::api::analogs(s).ok())
                .unwrap_or_default()
                .iter()
                .filter_map(|a| a["name"].as_str().map(str::to_owned))
                .take(2)
                .collect();
            Card { info, sample, sheet, analogs }
        })
        .collect()
}

const LEFT: f64 = 16.0;
const LEFT_W: f64 = 260.0;
const MID: f64 = 292.0;
const MID_W: f64 = 466.0;
const RIGHT: f64 = 774.0;
const RIGHT_W: f64 = 450.0;
const SHEET_TOP: f64 = 62.0;
const SHEET_H: f64 = 646.0;
const SUMMARY: R = [16.0, 756.0, 1208.0, 36.0];
const PREVIEW: R = [RIGHT, 38.0, RIGHT_W, 222.0];

fn header(c: &mut Canvas, x: f64, y: f64, number: &str, title: &str) {
    c.rect([x, y + 1.0, 20.0, 20.0], ACCENT, ACCENT);
    c.label([x, y + 1.0, 20.0, 20.0], number, 11.0, true, SURFACE, Center);
    c.label([x + 28.0, y, 300.0, 22.0], title, 14.0, true, TEXT, Left);
}

fn short(text: &str, chars: usize) -> String {
    let one: String = text.replace('\n', " ");
    if one.chars().count() <= chars {
        one
    } else {
        format!("{}…", one.chars().take(chars.saturating_sub(1)).collect::<String>())
    }
}

impl Lbl {
    pub(crate) fn paint(&self, c: &mut Canvas) {
        if self.doc.is_some() {
            self.paint_editor(c);
        } else {
            self.paint_gallery(c);
        }
    }

    fn paint_gallery(&self, c: &mut Canvas) {
        c.text([24.0, 16.0, 640.0, 36.0], &tr("What are you labelling?"), 24.0, true, TEXT, Left, false);
        c.text(
            [24.0, 54.0, 640.0, 40.0],
            &tr("Pick a finished label, type your text and print. Each card says which sheet to buy."),
            12.5,
            false,
            MUTED,
            Left,
            true,
        );
        // Pack-number search: the form asks, the matches appear right under the box.
        let search = [700.0, 18.0, 516.0, 40.0];
        let prompt = tr("Already have a sheet? Type the number from the pack");
        c.rect(search, SURFACE, [0xc7, 0xcc, 0xd4]);
        c.rect([search[0], search[1], 4.0, search[3]], ACCENT, ACCENT);
        let shown = if self.query.is_empty() { prompt.clone() } else { self.query.clone() };
        c.label([search[0] + 16.0, search[1], search[2] - 24.0, search[3]], &shown, 13.0, !self.query.is_empty(), if self.query.is_empty() { MUTED } else { TEXT }, Left);
        c.hit(search, Hit::Search, &prompt);
        if !self.query.is_empty() {
            let found = label42::api::stocks(&self.query).unwrap_or_default();
            if found.is_empty() {
                c.label([700.0, 64.0, 516.0, 24.0], &trf("No sheet matches “%@”.", &[&self.query]), 11.0, false, ERROR, Left);
            } else {
                c.label([700.0, 62.0, 516.0, 18.0], &trf("Sheets for “%@”:", &[&self.query]), 10.0, false, MUTED, Left);
                for (i, s) in found.iter().take(3).enumerate() {
                    let r = [700.0 + i as f64 * 174.0, 82.0, 168.0, 32.0];
                    let name = s["name"].as_str().unwrap_or("");
                    let per = s["perSheet"].as_u64().unwrap_or(0).to_string();
                    let label = format!("{} · {}", short(name, 16), trf("%@ per sheet", &[&per]));
                    c.button(r, &label, Hit::Stock(s["id"].as_str().unwrap_or("").into()), Style::Normal);
                }
            }
        }
        if self.gallery.borrow().is_none() {
            *self.gallery.borrow_mut() = Some(cards());
        }
        let gallery = self.gallery.borrow();
        let cards = gallery.as_ref().unwrap();
        let home: Vec<&Card> = cards.iter().filter(|k| k.info.shelf == Shelf::Home).collect();
        let pro: Vec<&Card> = cards.iter().filter(|k| k.info.shelf == Shelf::Pro).collect();
        self.shelf(c, LEFT, &tr("Home"), &tr("Stickers from any stationery shop"), false, &home);
        self.shelf(c, 628.0, &tr("Warehouse and production"), &tr("Codes, serial numbers, label printers"), true, &pro);
    }

    fn shelf(&self, c: &mut Canvas, x: f64, title: &str, caption: &str, pro: bool, cards: &[&Card]) {
        let width = 596.0;
        let (band, ink, sub) = if pro { (PRO, SURFACE, [0xc9, 0xd0, 0xda]) } else { (ACCENT_SOFT, ACCENT_INK, ACCENT_INK) };
        c.rect([x, 126.0, width, 46.0], band, band);
        c.rect([x, 168.0, width, 4.0], ACCENT, ACCENT);
        c.label([x + 16.0, 126.0, 280.0, 42.0], title, 17.0, true, ink, Left);
        c.label([x + 290.0, 126.0, width - 306.0, 42.0], caption, 11.0, false, sub, Right);
        let (cw, ch, gap) = (140.0, 288.0, 12.0);
        for slot in 0..8 {
            let r = [x + (slot % 4) as f64 * (cw + gap), 184.0 + (slot / 4) as f64 * (ch + gap), cw, ch];
            match cards.get(slot) {
                Some(card) => self.card(c, r, card, pro),
                None if !pro && slot == cards.len() => {
                    let label = tr("Open a saved label…");
                    c.rect(r, [0xfb, 0xfb, 0xfc], [0xc7, 0xcc, 0xd4]);
                    c.label([r[0], r[1] + 96.0, r[2], 40.0], "+", 34.0, false, ACCENT, Center);
                    c.text([r[0] + 10.0, r[1] + 150.0, r[2] - 20.0, 48.0], &label, 12.0, true, TEXT, Center, true);
                    c.text([r[0] + 10.0, r[1] + 196.0, r[2] - 20.0, 30.0], ".lbl42", 10.0, false, MUTED, Center, false);
                    c.hit(r, Hit::OpenFile, &label);
                }
                None => {}
            }
        }
    }

    fn card(&self, c: &mut Canvas, r: R, card: &Card, pro: bool) {
        let info = &card.info;
        c.rect(r, SURFACE, LINE);
        let well = [r[0] + 6.0, r[1] + 6.0, r[2] - 12.0, 108.0];
        c.rect(well, if pro { PRO_SOFT } else { DESK }, if pro { PRO_SOFT } else { DESK });
        if let Some(sample) = &card.sample {
            let at = fit([well[0] + 8.0, well[1] + 8.0, well[2] - 16.0, well[3] - 16.0], f64::from(sample.width), f64::from(sample.height));
            c.rect([at[0] + 2.0, at[1] + 2.0, at[2], at[3]], [0xc9, 0xcd, 0xd3], [0xc9, 0xcd, 0xd3]);
            c.picture(at, sample);
            c.outline(at, [0xb9, 0xb5, 0xae], 1.0);
        }
        c.text([r[0] + 8.0, r[1] + 120.0, r[2] - 16.0, 34.0], &info.title, 12.0, true, TEXT, Left, true);
        c.text([r[0] + 8.0, r[1] + 154.0, r[2] - 16.0, 44.0], &info.description, 9.5, false, MUTED, Left, true);
        c.line((r[0] + 8.0, r[1] + 202.0), (r[0] + r[2] - 8.0, r[1] + 202.0), LINE);
        let ink = if pro { PRO } else { ACCENT_INK };
        let size = format!("{} × {} mm", mm(info.width), mm(info.height));
        if info.stock == "roll" {
            c.text([r[0] + 8.0, r[1] + 208.0, r[2] - 16.0, 30.0], &tr("Label printer roll"), 10.0, true, ink, Left, true);
            c.text([r[0] + 8.0, r[1] + 240.0, r[2] - 16.0, 14.0], &size, 9.5, false, TEXT, Left, false);
        } else {
            c.text([r[0] + 8.0, r[1] + 206.0, r[2] - 16.0, 14.0], &tr("Buy:"), 9.0, false, MUTED, Left, false);
            c.text([r[0] + 8.0, r[1] + 220.0, r[2] - 16.0, 28.0], &card.sheet, 10.0, true, ink, Left, true);
            let per = info.per_sheet.to_string();
            c.text([r[0] + 8.0, r[1] + 248.0, r[2] - 16.0, 14.0], &format!("{} · {size}", trf("%@ per sheet", &[&per])), 9.0, false, TEXT, Left, false);
            if !card.analogs.is_empty() {
                c.text([r[0] + 8.0, r[1] + 262.0, r[2] - 16.0, 24.0], &trf("Also fits: %@", &[&card.analogs.join(", ")]), 8.5, false, MUTED, Left, true);
            }
        }
        c.hit(r, Hit::Template(info.id), &info.title);
    }

    // ----- document window ---------------------------------------------------------------------------------

    fn paint_editor(&self, c: &mut Canvas) {
        let doc = self.doc.as_ref().unwrap();
        let report = self.report();
        let problem_rows: Vec<usize> = match &report {
            Some(Ok(r)) => r.problems.iter().filter_map(|p| p.table_row).collect(),
            _ => vec![],
        };
        self.paint_fill(c, doc, &problem_rows);
        match doc.output.target {
            Target::Sheet => self.paint_sheet(c, doc),
            Target::Roll => self.paint_roll(c, doc),
        }
        self.paint_label(c, doc);
        self.paint_output(c, doc);
        self.paint_summary(c, &report);
    }

    fn paint_fill(&self, c: &mut Canvas, doc: &LabelDocument, problem_rows: &[usize]) {
        header(c, LEFT, 12.0, "1", &tr("Fill"));
        let modes = [(Mode::Same, "All the same"), (Mode::List, "Each different"), (Mode::Numbered, "Numbered")];
        for (i, (mode, title)) in modes.iter().enumerate() {
            let r = [LEFT + i as f64 * 88.0, 40.0, 84.0, 30.0];
            let style = if doc.batch.mode == *mode { Style::Selected } else { Style::Normal };
            c.button(r, &tr(title), Hit::Mode(*mode), style);
        }
        let mut y = 82.0;
        match doc.batch.mode {
            Mode::Same => {
                c.text([LEFT, y, LEFT_W, 20.0], &tr("Every place gets the same label."), 11.0, false, MUTED, Left, true);
                y += 26.0;
                let style = if doc.batch.fill_sheet { Style::Selected } else { Style::Normal };
                let mark = if doc.batch.fill_sheet { "✓ " } else { "" };
                c.button([LEFT, y, LEFT_W, 30.0], &format!("{mark}{}", tr("Fill the whole sheet")), Hit::Command(FILL_SHEET), style);
                y += 38.0;
                if !doc.batch.fill_sheet || doc.output.target == Target::Roll {
                    c.label([LEFT, y, 160.0, 26.0], &trf("Copies: %@", &[&doc.batch.copies.to_string()]), 12.0, false, TEXT, Left);
                    c.button([LEFT + 168.0, y, 92.0, 26.0], &tr("Copies…"), Hit::Command(COPIES), Style::Normal);
                }
            }
            Mode::List => self.paint_list(c, doc, problem_rows),
            Mode::Numbered => {
                let b = &doc.batch;
                c.label([LEFT, y, LEFT_W, 22.0], &trf("Labels: %@", &[&b.count.to_string()]), 13.0, true, TEXT, Left);
                y += 26.0;
                let first = b.serial.value(0).unwrap_or_default();
                let last = b.serial.value(u64::from(b.count.saturating_sub(1))).unwrap_or_default();
                c.rect([LEFT, y, LEFT_W, 30.0], SURFACE, LINE);
                c.label([LEFT + 10.0, y, LEFT_W - 20.0, 30.0], &format!("{first}  …  {last}"), 12.0, false, ACCENT_INK, Left);
                y += 38.0;
                c.button([LEFT, y, LEFT_W, 30.0], &tr("Numbering…"), Hit::Command(NUMBERING), Style::Normal);
            }
        }
        // Columns as chips that insert {Column}.
        let headers = doc.data.as_ref().map(|d| d.headers.clone()).unwrap_or_default();
        let mut x = LEFT;
        let mut y = 520.0;
        c.text([LEFT, y, LEFT_W, 30.0], &tr("Columns: click to insert into the selected text"), 10.0, false, MUTED, Left, true);
        y += 32.0;
        let serial = "serial".to_owned();
        for column in headers.iter().chain(std::iter::once(&serial)) {
            let shown = if column == &serial { "№ serial".to_owned() } else { short(column, 26) };
            let w = (shown.chars().count() as f64 * 6.6 + 20.0).clamp(44.0, LEFT_W);
            if x + w > LEFT + LEFT_W {
                x = LEFT;
                y += 30.0;
            }
            if y > 716.0 {
                break;
            }
            c.button([x, y, w, 24.0], &shown, Hit::Chip(column.clone()), Style::Quiet);
            c.outline([x, y, w, 24.0], ACCENT, 1.0);
            x += w + 6.0;
        }
    }

    fn paint_list(&self, c: &mut Canvas, doc: &LabelDocument, problem_rows: &[usize]) {
        let y = 82.0;
        let data = doc.data.as_ref().filter(|d| !d.rows.is_empty());
        match data {
            None => {
                c.rect([LEFT, y, LEFT_W, 60.0], ERROR_SOFT, ERROR_SOFT);
                c.text([LEFT + 10.0, y + 10.0, LEFT_W - 20.0, 44.0], &tr("The list is empty. Paste rows or open a table."), 11.0, false, ERROR, Left, true);
            }
            Some(data) => {
                if !data.source.is_empty() {
                    c.label([LEFT, y - 2.0, LEFT_W, 16.0], &short(&data.source, 44), 9.5, false, MUTED, Left);
                }
                let visible = 13;
                let start = self.row.unwrap_or(0).saturating_sub(visible - 3).min(data.rows.len().saturating_sub(visible));
                for (n, row) in data.rows.iter().enumerate().skip(start).take(visible) {
                    let r = [LEFT, y + 16.0 + (n - start) as f64 * 24.0, LEFT_W, 22.0];
                    let problem = problem_rows.contains(&n);
                    let selected = self.row == Some(n);
                    let (fill, stroke) = if selected { (ACCENT_SOFT, ACCENT) } else if problem { (ERROR_SOFT, ERROR) } else { (SURFACE, LINE) };
                    c.rect(r, fill, stroke);
                    let number = data.row_numbers.get(n).copied().unwrap_or(n + 2).to_string();
                    c.label([r[0] + 6.0, r[1], 34.0, r[3]], &number, 9.5, false, if problem { ERROR } else { MUTED }, Left);
                    let text = row.iter().filter(|v| !v.trim().is_empty()).take(3).cloned().collect::<Vec<_>>().join(" · ");
                    c.label([r[0] + 40.0, r[1], r[2] - 46.0, r[3]], &short(&text, 36), 10.5, selected, TEXT, Left);
                    c.hit(r, Hit::Row(n), &format!("{number} {text}"));
                }
                let more = data.rows.len().saturating_sub(start + visible);
                if more > 0 {
                    c.label([LEFT, y + 16.0 + visible as f64 * 24.0, LEFT_W, 16.0], &trf("%@ more rows", &[&more.to_string()]), 9.5, false, MUTED, Left);
                }
            }
        }
        let y = 420.0;
        c.button([LEFT, y, 127.0, 28.0], &tr("Edit List…"), Hit::Command(EDIT_LIST), Style::Normal);
        c.button([LEFT + 133.0, y, 127.0, 28.0], &tr("Paste List…"), Hit::Command(PASTE_LIST), Style::Normal);
        c.button([LEFT, y + 34.0, LEFT_W, 28.0], &tr("Open CSV or XLSX…"), Hit::Command(OPEN_LIST), Style::Normal);
        let copies = match &doc.batch.copies_column {
            Some(column) => trf("Copies from column “%@”", &[column]),
            None => trf("Copies: %@", &[&doc.batch.copies.to_string()]),
        };
        c.label([LEFT, y + 68.0, 166.0, 26.0], &short(&copies, 30), 10.5, false, TEXT, Left);
        c.button([LEFT + 168.0, y + 68.0, 92.0, 26.0], &tr("Copies…"), Hit::Command(COPIES), Style::Normal);
    }

    /// Sheet rectangle in scene units and scene units per millimetre.
    fn sheet_frame() -> (R, f64) {
        let scale = SHEET_H / 297.0;
        let w = 210.0 * scale;
        ([MID + (MID_W - w) / 2.0, SHEET_TOP, w, SHEET_H], scale)
    }

    fn paint_sheet(&self, c: &mut Canvas, doc: &LabelDocument) {
        let stock = label42::batch::stock(doc);
        let title = match &stock {
            Ok(s) if s.id == "custom" => format!("{}: {} × {} mm", tr("Sheet"), mm(doc.label.width), mm(doc.label.height)),
            Ok(s) => format!("{}: {}", tr("Sheet"), s.name),
            Err(_) => tr("Sheet"),
        };
        header(c, MID, 12.0, "2", &short(&title, 44));
        if let Ok(s) = &stock {
            let per = (s.columns * s.rows).to_string();
            let detail = format!("{} × {} = {} · {} × {} mm", s.columns, s.rows, trf("%@ per sheet", &[&per]), mm(s.width), mm(s.height));
            c.label([MID + 28.0, 34.0, 320.0, 22.0], &detail, 10.5, false, MUTED, Left);
        }
        c.button([MID + MID_W - 112.0, 34.0, 112.0, 24.0], &tr("Choose Sheet…"), Hit::Command(CHOOSE_SHEET), Style::Normal);
        let (frame, scale) = Self::sheet_frame();
        c.rect([frame[0] + 3.0, frame[1] + 3.0, frame[2], frame[3]], [0xd5, 0xd9, 0xdf], [0xd5, 0xd9, 0xdf]);
        let selected_row = self.row.filter(|_| doc.batch.mode == Mode::List);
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
                    let problem = sheet.problems.contains(&slot);
                    let chosen = match selected_row {
                        Some(row) => sheet.rows[slot] == Some(row),
                        None => sheet.slots[slot] == Some(self.label),
                    };
                    if chosen {
                        c.outline([r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, r[3] + 2.0], SELECT, 2.0);
                    }
                    if problem {
                        c.outline(r, ERROR, 2.0);
                    }
                    c.hit(r, Hit::Place(slot), &format!("Place {}", slot + 1));
                }
                sheet.pages
            }
        });
        let y = frame[1] + frame[3] + 8.0;
        if pages > 1 {
            c.button([MID, y, 30.0, 24.0], "◀", Hit::Page(-1), Style::Normal);
            c.label([MID + 34.0, y, MID_W - 68.0, 24.0], &trf("Page %@ of %@", &[&(self.page + 1).to_string(), &pages.to_string()]), 11.0, true, TEXT, Center);
            c.button([MID + MID_W - 30.0, y, 30.0, 24.0], "▶", Hit::Page(1), Style::Normal);
        }
        let hint = tr("Click an empty place or double-click a label to mark it as already used.");
        let hint_y = if pages > 1 { y + 26.0 } else { y + 4.0 };
        c.text([MID, hint_y, MID_W, 30.0], &hint, 9.5, false, MUTED, Center, true);
    }

    fn paint_roll(&self, c: &mut Canvas, doc: &LabelDocument) {
        let printer = label42::printers::find(&doc.output.printer).ok();
        header(c, MID, 12.0, "2", &tr("Label printer"));
        for (i, p) in label42::printers::printers().iter().enumerate() {
            let r = [MID, 42.0 + i as f64 * 34.0, MID_W, 30.0];
            let chosen = printer.is_some_and(|x| x.id == p.id);
            let mark = if chosen { "● " } else { "○ " };
            c.rect(r, if chosen { ACCENT_SOFT } else { SURFACE }, if chosen { ACCENT } else { LINE });
            c.label([r[0] + 12.0, r[1], r[2] - 24.0, r[3]], &format!("{mark}{}", p.name), 12.0, chosen, TEXT, Left);
            c.hit(r, Hit::Printer(p.id), p.name);
        }
        let y = 42.0 + 6.0 * 34.0 + 8.0;
        c.label([MID, y, 300.0, 28.0], &trf("Gap between labels: %@ mm", &[&mm(doc.output.roll_gap)]), 12.0, false, TEXT, Left);
        c.button([MID + MID_W - 70.0, y, 32.0, 28.0], "−", Hit::Gap(-0.5), Style::Normal);
        c.button([MID + MID_W - 32.0, y, 32.0, 28.0], "+", Hit::Gap(0.5), Style::Normal);
        // The roll: the current label three times, at true proportions with the chosen gap.
        let area = [MID + 60.0, y + 44.0, MID_W - 120.0, 760.0 - (y + 44.0) - 36.0];
        let (w, h, gap) = (doc.label.width, doc.label.height, doc.output.roll_gap);
        let total = 3.0 * h + 2.0 * gap + 8.0;
        let s = (area[2] / (w + 8.0)).min(area[3] / total);
        let x0 = area[0] + (area[2] - (w + 8.0) * s) / 2.0;
        c.rect([x0, area[1], (w + 8.0) * s, total * s], [0xf3, 0xee, 0xe6], [0xd8, 0xd2, 0xc8]);
        let pixels = ((w.max(h)) * s * 2.0).clamp(64.0, 1600.0) as u32;
        self.with_label(pixels, |picture| {
            for k in 0..3 {
                let r = [x0 + 4.0 * s, area[1] + (4.0 + k as f64 * (h + gap)) * s, w * s, h * s];
                c.rect(r, SURFACE, [0xc9, 0xcd, 0xd3]);
                if let Ok(p) = picture {
                    c.picture(r, p);
                }
            }
        });
        c.text([MID, 724.0, MID_W, 28.0], &tr("Roll labels print one per page through the system dialog."), 9.5, false, MUTED, Center, true);
    }

    /// The big label preview: where the label sits and scene units per millimetre.
    pub(crate) fn preview_frame(&self) -> Option<(R, f64)> {
        let doc = self.doc.as_ref()?;
        let inner = [PREVIEW[0] + 14.0, PREVIEW[1] + 12.0, PREVIEW[2] - 28.0, PREVIEW[3] - 24.0];
        let r = fit(inner, doc.label.width, doc.label.height);
        Some((r, r[2] / doc.label.width))
    }

    pub(crate) fn preview_scale(&self) -> f64 {
        self.preview_frame().map_or(0.0, |(_, s)| s)
    }

    fn paint_label(&self, c: &mut Canvas, doc: &LabelDocument) {
        header(c, RIGHT, 12.0, "3", &tr("Label"));
        if let Some(Ok(report)) = self.report() {
            let mut info = match (doc.batch.mode, self.row) {
                (Mode::List, Some(row)) => {
                    let number = doc.data.as_ref().and_then(|d| d.row_numbers.get(row).copied()).unwrap_or(row + 2);
                    trf("row %@", &[&number.to_string()])
                }
                _ => trf("Label %@ of %@", &[&(self.label + 1).min(report.labels.max(1)).to_string(), &report.labels.to_string()]),
            };
            if doc.batch.mode == Mode::List && self.row.is_none() {
                info = trf("Label %@ of %@", &[&(self.label + 1).to_string(), &report.labels.to_string()]);
            }
            c.label([RIGHT + 130.0, 12.0, RIGHT_W - 130.0, 22.0], &info, 10.5, false, MUTED, Right);
        }
        c.rect(PREVIEW, DESK, DESK);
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
        for (i, e) in doc.elements.iter().enumerate() {
            if e.hidden {
                continue;
            }
            let (w, h) = if (e.rotation.rem_euclid(180.0) - 90.0).abs() < 45.0 { (e.height, e.width) } else { (e.width, e.height) };
            let (cx, cy) = (e.x + e.width / 2.0, e.y + e.height / 2.0);
            let r = [frame[0] + (cx - w / 2.0) * s, frame[1] + (cy - h / 2.0) * s, (w * s).max(6.0), (h * s).max(6.0)];
            if self.element == Some(i) {
                c.outline([r[0] - 2.0, r[1] - 2.0, r[2] + 4.0, r[3] + 4.0], SELECT, 2.0);
            }
            c.hit(r, Hit::ElementBox(i), if e.name.is_empty() { "Element" } else { &e.name });
        }
        let mut y = PREVIEW[1] + PREVIEW[3] + 6.0;
        if self.origin.as_deref() == Some("cable-flag") {
            c.button([RIGHT, y, 200.0, 24.0], &trf("Cable diameter: %@ mm…", &[&mm(self.diameter)]), Hit::Command(CABLE_DIAMETER), Style::Normal);
            y += 28.0;
        }
        // Elements, newest last; the selected one gets its controls below.
        let rows = if self.origin.as_deref() == Some("cable-flag") { 4 } else { 5 };
        let start = self.element.unwrap_or(0).saturating_sub(rows - 1).min(doc.elements.len().saturating_sub(rows));
        for (i, e) in doc.elements.iter().enumerate().skip(start).take(rows) {
            let r = [RIGHT, y, RIGHT_W, 22.0];
            let selected = self.element == Some(i);
            c.rect(r, if selected { ACCENT_SOFT } else { SURFACE }, if selected { ACCENT } else { LINE });
            let kind = tr(kind_name(&e.kind));
            let content = match &e.kind {
                Kind::Text(t) => t.content.clone(),
                Kind::Code(code) => format!("{} · {}", code.format.name(), code.content),
                Kind::Mark { symbol } => label42::symbols().iter().find(|s| s.id == symbol).map(|s| s.name_in(lang())).unwrap_or_default(),
                _ => String::new(),
            };
            let name = if e.name.is_empty() { kind.clone() } else { e.name.clone() };
            c.label([r[0] + 8.0, r[1], 150.0, r[3]], &short(&name, 22), 10.5, true, TEXT, Left);
            c.label([r[0] + 160.0, r[1], r[2] - 168.0, r[3]], &short(&content, 46), 10.0, false, MUTED, Left);
            c.hit(r, Hit::Element(i), &name);
            y += 24.0;
        }
        let y = 410.0;
        if let Some(e) = self.element.and_then(|i| doc.elements.get(i)) {
            c.label([RIGHT, y, 190.0, 24.0], &format!("{} · {} · {} × {} mm", mm(e.x), mm(e.y), mm(e.width), mm(e.height)), 10.0, false, MUTED, Left);
            let buttons: [(&str, Hit); 6] = [
                ("←", Hit::Nudge(-0.5, 0.0)),
                ("→", Hit::Nudge(0.5, 0.0)),
                ("↑", Hit::Nudge(0.0, -0.5)),
                ("↓", Hit::Nudge(0.0, 0.5)),
                ("−", Hit::Grow(-1.0)),
                ("+", Hit::Grow(1.0)),
            ];
            for (k, (label, hit)) in buttons.into_iter().enumerate() {
                c.button([RIGHT + 192.0 + k as f64 * 28.0, y, 26.0, 24.0], label, hit, Style::Normal);
            }
            c.button([RIGHT + 362.0, y, 44.0, 24.0], &tr("Edit…"), Hit::Command(EDIT_ELEMENT), Style::Normal);
            c.button([RIGHT + 408.0, y, 42.0, 24.0], "✕", Hit::Command(DELETE_ELEMENT), Style::Normal);
        }
        let y = 442.0;
        c.label([RIGHT, y, 50.0, 28.0], &tr("Add"), 11.0, true, MUTED, Left);
        let adds = [("Text", ADD_TEXT), ("QR / barcode", ADD_CODE), ("Picture", ADD_PICTURE), ("Mark", ADD_MARK), ("Frame", ADD_FRAME)];
        let widths = [66.0, 104.0, 78.0, 66.0, 70.0];
        let mut x = RIGHT + 50.0;
        for ((title, id), w) in adds.iter().zip(widths) {
            c.button([x, y, w, 28.0], &format!("+ {}", tr(title)), Hit::Command(*id), Style::Normal);
            x += w + 4.0;
        }
    }

    fn paint_output(&self, c: &mut Canvas, doc: &LabelDocument) {
        let y = 490.0;
        header(c, RIGHT, y, "4", &tr("Print"));
        let sheet = doc.output.target == Target::Sheet;
        let pick = |on: bool| if on { Style::Selected } else { Style::Normal };
        c.button([RIGHT, y + 28.0, 222.0, 34.0], &tr("A4 sheet"), Hit::Target(Target::Sheet), pick(sheet));
        c.button([RIGHT + 228.0, y + 28.0, 222.0, 34.0], &tr("Label printer"), Hit::Target(Target::Roll), pick(!sheet));
        let y = y + 72.0;
        if sheet {
            c.button([RIGHT, y, 146.0, 36.0], &tr("Test sheet"), Hit::Command(TEST_SHEET), Style::Normal);
            c.button([RIGHT + 152.0, y, 146.0, 36.0], &tr("Print"), Hit::Command(PRINT), Style::Primary);
            c.button([RIGHT + 304.0, y, 146.0, 36.0], &tr("Save PDF"), Hit::Command(SAVE_PDF), Style::Normal);
            c.text([RIGHT, y + 42.0, RIGHT_W, 30.0], &tr("Print the test sheet on plain paper and hold it against the label sheet."), 9.5, false, MUTED, Left, true);
            let cal = &doc.output.calibration;
            let shift = trf("Printer shift: %@ mm across, %@ mm down", &[&mm(cal.offset_x), &mm(cal.offset_y)]);
            c.text([RIGHT, y + 76.0, 250.0, 36.0], &shift, 10.5, false, TEXT, Left, true);
            let arrows: [(&str, f64, f64); 4] = [("←", -0.5, 0.0), ("→", 0.5, 0.0), ("↑", 0.0, -0.5), ("↓", 0.0, 0.5)];
            for (k, (label, dx, dy)) in arrows.into_iter().enumerate() {
                c.button([RIGHT + 256.0 + k as f64 * 32.0, y + 78.0, 30.0, 26.0], label, Hit::Calibrate(dx, dy), Style::Normal);
            }
            c.button([RIGHT + 386.0, y + 78.0, 64.0, 26.0], &tr("Reset"), Hit::Command(SHIFT_RESET), Style::Normal);
        } else {
            c.button([RIGHT, y, 222.0, 36.0], &tr("Save printer file"), Hit::Command(PRINTER_FILE), Style::Primary);
            c.button([RIGHT + 228.0, y, 108.0, 36.0], &tr("Print"), Hit::Command(PRINT), Style::Normal);
            c.button([RIGHT + 342.0, y, 108.0, 36.0], &tr("Save PDF"), Hit::Command(SAVE_PDF), Style::Normal);
            let name = label42::printers::find(&doc.output.printer).map(|p| p.name).unwrap_or("");
            c.text([RIGHT, y + 42.0, RIGHT_W, 30.0], name, 10.5, true, TEXT, Left, true);
        }
    }

    fn paint_summary(&self, c: &mut Canvas, report: &Option<Result<label42::Report, String>>) {
        c.rect(SUMMARY, SURFACE, LINE);
        let Some(report) = report else { return };
        match report {
            Err(e) => {
                c.rect([SUMMARY[0], SUMMARY[1], 4.0, SUMMARY[3]], ERROR, ERROR);
                c.label([SUMMARY[0] + 16.0, SUMMARY[1], SUMMARY[2] - 32.0, SUMMARY[3]], e, 12.0, true, ERROR, Left);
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
                c.rect([SUMMARY[0], SUMMARY[1], 4.0, SUMMARY[3]], bar, bar);
                c.label([SUMMARY[0] + 16.0, SUMMARY[1], 520.0, SUMMARY[3]], &text, 12.5, true, TEXT, Left);
                match r.problems.first() {
                    Some(p) => {
                        let message = match p.source_row {
                            Some(row) => trf("Row %@: %@", &[&row.to_string(), &p.message]),
                            None => p.message.clone(),
                        };
                        let area = [SUMMARY[0] + 540.0, SUMMARY[1], SUMMARY[2] - 556.0, SUMMARY[3]];
                        c.label(area, &short(&message, 96), 11.5, false, ERROR, Right);
                        c.hit(area, Hit::Problem(0), &message);
                    }
                    None => c.label([SUMMARY[0] + 540.0, SUMMARY[1], SUMMARY[2] - 556.0, SUMMARY[3]], &tr("No problems"), 11.5, false, MUTED, Right),
                }
            }
        }
        let _ = (WIDTH, HEIGHT);
    }
}
