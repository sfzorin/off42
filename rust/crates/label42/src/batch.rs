//! Turning a label document into the labels that will be printed, and checking every one of them before output.
use std::collections::HashMap;

use serde::Serialize;

use crate::design::{parse_rows, LabelDocument, Mode, Target};
use crate::render::{self, Issue, Picture, ProblemKind, Values};
use crate::{Shape, Stock, MAX_LABELS};

/// One printed label: which table row fills it and its serial number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    /// Index into `data.rows`.
    pub row: Option<usize>,
    pub serial: String,
}

/// A problem found in the batch, with where it is: the table row (as the source numbers it) and the element.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    /// First affected label, 0-based in print order.
    pub label: usize,
    /// Index into `data.rows`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table_row: Option<usize>,
    /// Row number in the source (spreadsheet row or CSV line).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_row: Option<usize>,
    pub element: String,
    pub kind: ProblemKind,
    pub message: String,
    /// Labels with this problem.
    pub labels: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub labels: usize,
    /// First printed label for each data row in list mode. Filtered and zero-copy rows have no label.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub first_label_by_row: Vec<Option<usize>>,
    /// Sheets (A4 target) or roll labels.
    pub pages: usize,
    pub per_page: usize,
    /// Places already used on the first sheet.
    pub skipped: usize,
    /// Empty places left on the last sheet.
    pub free: usize,
    pub problems: Vec<Problem>,
    /// More problems than listed (the list stops at 200).
    pub more_problems: usize,
    pub stock: StockInfo,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockInfo {
    pub id: String,
    pub name: String,
    pub width: f64,
    pub height: f64,
    pub columns: usize,
    pub rows: usize,
    pub shape: Shape,
}

pub(crate) struct Plan {
    pub instances: Vec<Instance>,
    pub copy_problems: Vec<Problem>,
}

/// Labels in print order.
pub(crate) fn plan(doc: &LabelDocument) -> Result<Plan, String> {
    doc.validate()?;
    let empty = vec![];
    let rows = doc.data.as_ref().map(|d| &d.rows).unwrap_or(&empty);
    let first_row = (!rows.is_empty()).then_some(0);
    let serial = |i: usize| doc.batch.serial.value(i as u64);
    let mut instances = vec![];
    let mut copy_problems = vec![];
    let push = |instances: &mut Vec<Instance>, inst: Instance| -> Result<(), String> {
        if instances.len() >= MAX_LABELS {
            return Err(format!("A batch can have at most {MAX_LABELS} labels."));
        }
        instances.push(inst);
        Ok(())
    };
    match doc.batch.mode {
        Mode::Same => {
            let count = if doc.batch.fill_sheet && doc.output.target == Target::Sheet {
                let stock = stock(doc)?;
                let capacity = stock.columns * stock.rows;
                capacity - used_on(doc, capacity).len()
            } else {
                doc.batch.copies as usize
            };
            for i in 0..count {
                push(&mut instances, Instance { row: first_row, serial: serial(i)? })?;
            }
        }
        Mode::Numbered => {
            for i in 0..doc.batch.count as usize {
                push(&mut instances, Instance { row: first_row, serial: serial(i)? })?;
            }
        }
        Mode::List => {
            let data = doc.data.as_ref().filter(|d| !d.rows.is_empty()).ok_or("Add rows to the list first.")?;
            let selected = parse_rows(&doc.batch.rows, data.rows.len())?;
            let copies_index = match &doc.batch.copies_column {
                Some(name) => Some(
                    data.headers
                        .iter()
                        .position(|h| h.trim() == name.trim())
                        .ok_or_else(|| format!("The list has no column “{name}” for copies."))?,
                ),
                None => None,
            };
            let mut number = 0;
            for row in selected {
                let copies = match copies_index {
                    None => doc.batch.copies as usize,
                    Some(c) => {
                        let cell = data.rows[row].get(c).map(|s| s.trim()).unwrap_or("");
                        match cell.parse::<u32>() {
                            Ok(n) if n <= 1000 => n as usize,
                            _ => {
                                copy_problems.push(Problem {
                                    label: instances.len(),
                                    table_row: Some(row),
                                    source_row: source_row(doc, row),
                                    element: String::new(),
                                    kind: ProblemKind::BadCopies,
                                    message: format!("“{cell}” is not a number of copies (0–1000); this row prints once."),
                                    labels: 1,
                                });
                                1
                            }
                        }
                    }
                };
                for copy in 0..copies {
                    if copy > 0 && !doc.batch.serial.per_copy {
                        let last = instances.last().cloned().expect("copy follows its first label");
                        push(&mut instances, last)?;
                        continue;
                    }
                    push(&mut instances, Instance { row: Some(row), serial: serial(number)? })?;
                    number += 1;
                }
            }
        }
    }
    Ok(Plan { instances, copy_problems })
}

fn source_row(doc: &LabelDocument, row: usize) -> Option<usize> {
    let data = doc.data.as_ref()?;
    Some(data.row_numbers.get(row).copied().unwrap_or(row + 2))
}

/// The sheet the document prints on.
pub fn stock(doc: &LabelDocument) -> Result<Stock, String> {
    if doc.output.stock == "custom" {
        let (gx, gy) = doc.output.custom.as_ref().map(|c| (c.gap_x, c.gap_y)).unwrap_or((0.0, 0.0));
        let mut s = Stock::custom(doc.label.width.min(210.0), doc.label.height.min(297.0), gx, gy)?;
        s.shape = doc.label.shape;
        return Ok(s);
    }
    let s = Stock::catalog()?
        .iter()
        .find(|s| s.id == doc.output.stock)
        .ok_or_else(|| format!("Sheet {} is not in the catalogue.", doc.output.stock))?;
    if (s.width - doc.label.width).abs() > 0.5 || (s.height - doc.label.height).abs() > 0.5 {
        return Err(format!(
            "The label is {} × {} mm but sheet {} has {} × {} mm labels.",
            render::fmt_num(doc.label.width),
            render::fmt_num(doc.label.height),
            s.name,
            render::fmt_num(s.width),
            render::fmt_num(s.height)
        ));
    }
    Ok(s.clone())
}

pub(crate) fn used_on(doc: &LabelDocument, capacity: usize) -> Vec<usize> {
    let mut used: Vec<usize> = doc.output.used.iter().copied().filter(|u| *u < capacity).collect();
    used.sort_unstable();
    used.dedup();
    used
}

/// Where each label goes: (page, place on the page).
pub(crate) fn placements(doc: &LabelDocument, count: usize) -> Result<(Stock, Vec<(usize, usize)>), String> {
    let stock = stock(doc)?;
    let capacity = stock.columns * stock.rows;
    let used = used_on(doc, capacity);
    let mut out = Vec::with_capacity(count);
    let mut slot = 0;
    while out.len() < count {
        if slot >= capacity || used.binary_search(&slot).is_err() {
            out.push((slot / capacity, slot % capacity));
        }
        slot += 1;
    }
    Ok((stock, out))
}

pub(crate) fn fill<'a>(doc: &'a LabelDocument, inst: &'a Instance) -> Values<'a> {
    let (headers, row) = match &doc.data {
        Some(d) => (d.headers.as_slice(), inst.row.and_then(|r| d.rows.get(r)).map(Vec::as_slice)),
        None => (&[][..], None),
    };
    Values { headers, row, serial: &inst.serial }
}

/// Pictures of the given labels, drawing each distinct set of values once.
pub(crate) struct Painter<'a> {
    doc: &'a LabelDocument,
    cache: HashMap<Vec<Result<String, String>>, usize>,
    pub pictures: Vec<(Picture, Vec<Issue>)>,
}

impl<'a> Painter<'a> {
    pub fn new(doc: &'a LabelDocument) -> Self {
        Self { doc, cache: HashMap::new(), pictures: vec![] }
    }

    /// Index into `pictures`.
    pub fn paint(&mut self, inst: &Instance) -> usize {
        let fill = fill(self.doc, inst);
        let key = render::resolved_contents(self.doc, &fill);
        if let Some(i) = self.cache.get(&key) {
            return *i;
        }
        let i = self.pictures.len();
        self.pictures.push(render::picture(self.doc, &fill));
        self.cache.insert(key, i);
        i
    }
}

/// Every label checked: counts, pages and problems with their rows.
pub fn check(doc: &LabelDocument) -> Result<Report, String> {
    let plan = plan(doc)?;
    let mut first_label_by_row = if doc.batch.mode == Mode::List {
        vec![None; doc.data.as_ref().map_or(0, |data| data.rows.len())]
    } else {
        Vec::new()
    };
    let mut painter = Painter::new(doc);
    let mut problems: Vec<Problem> = plan.copy_problems.clone();
    let mut index: HashMap<(Option<usize>, String, ProblemKind), usize> = HashMap::new();
    for (label, inst) in plan.instances.iter().enumerate() {
        if let Some(first) = inst.row.and_then(|row| first_label_by_row.get_mut(row)) {
            first.get_or_insert(label);
        }
        let p = painter.paint(inst);
        for issue in &painter.pictures[p].1 {
            let key = (inst.row, issue.element.clone(), issue.kind);
            if let Some(&i) = index.get(&key) {
                problems[i].labels += 1;
                continue;
            }
            index.insert(key, problems.len());
            problems.push(Problem {
                label,
                table_row: inst.row.filter(|_| doc.batch.mode == Mode::List),
                source_row: inst.row.filter(|_| doc.batch.mode == Mode::List).and_then(|r| source_row(doc, r)),
                element: issue.element.clone(),
                kind: issue.kind,
                message: issue.message.clone(),
                labels: 1,
            });
        }
    }
    let count = plan.instances.len();
    let (stock_info, pages, per_page, skipped, free) = match doc.output.target {
        Target::Sheet => {
            let (s, places) = placements(doc, count)?;
            let capacity = s.columns * s.rows;
            let pages = places.last().map(|p| p.0 + 1).unwrap_or(0);
            let skipped = used_on(doc, capacity).len();
            let used_slots = if pages == 0 { 0 } else { places.last().unwrap().1 + 1 };
            let free = if pages == 0 { capacity - skipped } else { capacity - used_slots };
            (info(&s), pages, capacity, skipped, free)
        }
        Target::Roll => {
            let s = StockInfo {
                id: "roll".into(),
                name: "Roll".into(),
                width: doc.label.width,
                height: doc.label.height,
                columns: 1,
                rows: 1,
                shape: doc.label.shape,
            };
            (s, count, 1, 0, 0)
        }
    };
    let more = problems.len().saturating_sub(200);
    problems.truncate(200);
    Ok(Report { labels: count, first_label_by_row, pages, per_page, skipped, free, problems, more_problems: more, stock: stock_info })
}

pub(crate) fn info(s: &Stock) -> StockInfo {
    StockInfo {
        id: s.id.clone(),
        name: s.name.clone(),
        width: s.width,
        height: s.height,
        columns: s.columns,
        rows: s.rows,
        shape: s.shape,
    }
}
