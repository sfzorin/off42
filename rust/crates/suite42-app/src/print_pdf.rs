//! Print jobs as PDF, for hosts that print only PDF (Linux and other non-Windows systems hand the PDF to CUPS).
//!
//! Scene pages (XLS42, PPT42, IMG42, SCN42, PDF42's rendered pages, DOC42's text pages) are drawn with the
//! same scene renderer as PPT42's slide PDF (`slides::pdf::Page`): each page is the job's paper size, and its
//! scene, in points from the top-left corner of the margins, is clipped to the area inside them, as the
//! Windows host prints it.
use crate::slides::pdf::{text::Typesetter, Page};
use crate::{PrintJob, PrintPage};
use lopdf::{dictionary, Document, Object};
use std::fmt::Write;
use std::sync::Arc;

/// The pages of a scene print job as a PDF.
pub fn scenes_pdf(pages: &[PrintPage]) -> Result<Vec<u8>, String> {
    if pages.is_empty() {
        return Err("There is nothing to print".into());
    }
    let mut doc = Document::with_version("1.7");
    let parent = doc.new_object_id();
    let mut kids = Vec::new();
    let mut typesetter = Some(Typesetter::lenient());
    for page in pages {
        let g = page.geometry;
        if !g.valid() {
            return Err("Invalid print page geometry".into());
        }
        let points = |twips: i32| f64::from(twips) / 20.;
        let (width, height) = (points(g.width_twips), points(g.height_twips));
        let content = (
            points(g.width_twips - g.margin_left_twips - g.margin_right_twips),
            points(g.height_twips - g.margin_top_twips - g.margin_bottom_twips),
        );
        let mut pdf = Page::new(&mut doc, (1., 1.));
        let mut origin = String::new();
        writeln!(
            origin,
            "1 0 0 -1 {:.5} {:.5} cm 0 0 {:.5} {:.5} re W n",
            points(g.margin_left_twips),
            height - points(g.margin_top_twips),
            content.0,
            content.1
        )
        .unwrap();
        pdf.push_ops(&origin);
        for item in &page.scene.items {
            pdf.draw(item, &mut typesetter)?;
        }
        kids.push(Object::Reference(pdf.finish(parent, (width, height))?));
    }
    doc.objects.insert(
        parent,
        dictionary! {"Type"=>"Pages","Count"=>kids.len() as i64,"Kids"=>kids}.into(),
    );
    let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>parent});
    doc.trailer.set("Root", catalog);
    let mut output = Vec::new();
    doc.save_to(&mut output).map_err(|e| e.to_string())?;
    Ok(output)
}

/// Any print job as a PDF and whether it is shrunk to the paper (`true`) or printed at actual size. Scene jobs
/// keep their scaling: `Scenes` fit the paper, `ActualSizeScenes` print at 100 %. RichEdit jobs (DOC42 on
/// Windows only) have no PDF form.
pub fn job_pdf(job: PrintJob) -> Result<(Arc<[u8]>, bool), String> {
    Ok(match job {
        PrintJob::ActualSizePdf(pdf) => (pdf, false),
        PrintJob::FitPdf(pdf) => (pdf, true),
        PrintJob::Scenes(pages) => (scenes_pdf(&pages)?.into(), true),
        PrintJob::ActualSizeScenes(pages) => (scenes_pdf(&pages)?.into(), false),
        PrintJob::RichText(_) => return Err("This document prints only on Windows; save it as PDF to print it".into()),
    })
}

/// The pages XLS42 prints for a workbook: the active sheet (or every sheet with `all_sheets`) with its page setup,
/// print area, repeated titles and fit-to-page scaling, followed by one page per chart (when `charts`).
pub fn workbook_pages(book: &mut xls42_core::Workbook, all_sheets: bool, charts: bool) -> Result<Vec<PrintPage>, String> {
    let scope = if all_sheets { SheetScope::All } else { SheetScope::Active };
    workbook_scope_pages(book, &scope, charts)
}

/// Which sheets [`workbook_scope_pages`] prints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetScope {
    /// The active sheet (what the desktop prints).
    Active,
    /// Every sheet, in order.
    All,
    /// One sheet by its 0-based position among the workbook's sheets.
    Index(usize),
    /// One sheet by its name (exact, then ignoring case).
    Name(String),
}

/// The pages XLS42 prints for the sheets of `scope`, followed by one page per chart of the active sheet (or of the
/// chosen sheet) when `charts`. The workbook's active sheet is unchanged afterwards.
pub fn workbook_scope_pages(book: &mut xls42_core::Workbook, scope: &SheetScope, charts: bool) -> Result<Vec<PrintPage>, String> {
    let active = book.active_sheet();
    let all = book.sheets();
    let sheets: Vec<_> = match scope {
        SheetScope::Active => vec![active],
        SheetScope::All => all.iter().map(|(id, _)| *id).collect(),
        SheetScope::Index(k) => vec![all.get(*k).map(|(id, _)| *id).ok_or_else(|| format!("The workbook has no sheet {k} (it has {})", all.len()))?],
        SheetScope::Name(name) => vec![all
            .iter()
            .find(|(_, n)| n == name)
            .or_else(|| all.iter().find(|(_, n)| n.to_lowercase() == name.to_lowercase()))
            .map(|(id, _)| *id)
            .ok_or_else(|| format!("The workbook has no sheet named {name:?}"))?],
    };
    let several = *scope == SheetScope::All;
    let mut pages = Vec::new();
    for id in &sheets {
        book.select_sheet(*id).map_err(|e| e.to_string())?;
        let result = crate::sheet::print::pages(book, &book.visible_rows());
        match result {
            Ok(p) => pages.extend(p),
            // An empty sheet among several prints nothing; a lone empty sheet is reported below.
            Err(_) if several => {}
            Err(e) => {
                let _ = book.select_sheet(active);
                return Err(e);
            }
        }
    }
    // Charts of the chosen sheet (of the active sheet otherwise).
    let chart_sheet = if several { active } else { sheets[0] };
    book.select_sheet(chart_sheet).map_err(|e| e.to_string())?;
    if charts {
        let p = book.print_settings();
        let geometry = crate::PrintGeometry {
            width_twips: p.paper_width_twips,
            height_twips: p.paper_height_twips,
            margin_left_twips: p.margin_left_twips,
            margin_top_twips: p.margin_top_twips,
            margin_right_twips: p.margin_right_twips,
            margin_bottom_twips: p.margin_bottom_twips,
        };
        let width = f64::from(p.paper_width_twips - p.margin_left_twips - p.margin_right_twips) / 20.0;
        let height = f64::from(p.paper_height_twips - p.margin_top_twips - p.margin_bottom_twips) / 20.0;
        for chart in book.charts().to_vec() {
            if let Ok(data) = book.chart_data(chart.id) {
                pages.push(PrintPage { geometry, scene: crate::sheet::charts::print_scene(&data, width, height) });
            }
        }
    }
    book.select_sheet(active).map_err(|e| e.to_string())?;
    Ok(pages)
}

/// A sheet chosen by position or by name in the options JSON.
#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
enum SheetChoice {
    Index(usize),
    Name(String),
}

/// Options of [`spreadsheet_pdf`] as JSON: `{"allSheets": false, "sheet": 0 | "Name", "charts": true}` (all
/// optional; `sheet` and `allSheets` exclude each other).
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct SheetPdfOptions {
    all_sheets: bool,
    sheet: Option<SheetChoice>,
    charts: Option<bool>,
}

/// A workbook as the PDF XLS42 prints (see [`workbook_scope_pages`]). `options` is JSON: `{"allSheets": bool,
/// "sheet": index | "name", "charts": bool}`, empty for the defaults: the active sheet and its charts, as the desktop
/// prints. `sheet` prints one sheet (0-based position or name) with its charts.
pub fn workbook_pdf(book: &mut xls42_core::Workbook, options: &str) -> Result<Vec<u8>, String> {
    let options: SheetPdfOptions =
        if options.trim().is_empty() { SheetPdfOptions::default() } else { serde_json::from_str(options).map_err(|e| e.to_string())? };
    let scope = match (options.sheet, options.all_sheets) {
        (Some(_), true) => return Err("\"sheet\" and \"allSheets\" cannot be combined".into()),
        (Some(SheetChoice::Index(k)), false) => SheetScope::Index(k),
        (Some(SheetChoice::Name(n)), false) => SheetScope::Name(n),
        (None, true) => SheetScope::All,
        (None, false) => SheetScope::Active,
    };
    scenes_pdf(&workbook_scope_pages(book, &scope, options.charts.unwrap_or(true))?)
}

/// A spreadsheet file (xlsx, ods, xls, csv) as the PDF XLS42 prints; see [`workbook_pdf`] for `options`.
pub fn spreadsheet_pdf(bytes: &[u8], from: &str, options: &str) -> Result<Vec<u8>, String> {
    let mut book = crate::office::spreadsheet_open(bytes, from)?;
    workbook_pdf(&mut book, options)
}

/// Options of [`presentation_pdf`] as JSON: `{"layout": "slides" | "notes" | "handouts", "handouts": 6,
/// "hidden": false}` (all optional).
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct DeckPdfOptions {
    layout: Option<String>,
    handouts: Option<usize>,
    hidden: bool,
}

/// Parses the options JSON of [`presentation_pdf`].
pub fn slide_pdf_options(options: &str) -> Result<crate::slides::pdf::SlidePdfOptions, String> {
    use crate::slides::pdf::{SlidePdfLayout, SlidePdfOptions};
    let o: DeckPdfOptions =
        if options.trim().is_empty() { DeckPdfOptions::default() } else { serde_json::from_str(options).map_err(|e| e.to_string())? };
    let layout = match o.layout.as_deref().unwrap_or("slides") {
        "slides" => SlidePdfLayout::Slides,
        "notes" => SlidePdfLayout::Notes,
        "handouts" => SlidePdfLayout::Handouts(o.handouts.unwrap_or(6)),
        other => return Err(format!("Unknown slide PDF layout {other:?}")),
    };
    if let SlidePdfLayout::Handouts(n) = layout {
        if ![1, 2, 3, 4, 6, 9].contains(&n) {
            return Err("Invalid handout count".into());
        }
    }
    Ok(SlidePdfOptions { layout, hidden: o.hidden })
}

/// A presentation file (pptx, odp) as a PDF: one page per slide, notes pages or handouts. `options` is JSON
/// (`{"layout": "slides" | "notes" | "handouts", "handouts": 1 | 2 | 3 | 4 | 6 | 9, "hidden": bool}`, empty for
/// one page per visible slide).
pub fn presentation_pdf(bytes: &[u8], from: &str, options: &str) -> Result<Vec<u8>, String> {
    let options = slide_pdf_options(options)?;
    let (deck, source) = crate::office::presentation_open(bytes, from)?;
    crate::slides::pdf::export_with(&deck, Some(&source), options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CanvasRect, CanvasScene, Point, PrintGeometry, SceneFont, SceneItem, TextAlign, Viewport};

    fn page(width_twips: i32, height_twips: i32, margin: i32, items: Vec<SceneItem>) -> PrintPage {
        PrintPage {
            geometry: PrintGeometry {
                width_twips,
                height_twips,
                margin_left_twips: margin,
                margin_top_twips: margin,
                margin_right_twips: margin,
                margin_bottom_twips: margin,
            },
            scene: CanvasScene { viewport: Viewport::default(), items },
        }
    }

    fn text_of(pdf: &[u8]) -> String {
        let doc = Document::load_mem(pdf).unwrap();
        let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
        doc.extract_text(&pages).unwrap()
    }

    #[test]
    fn scene_pages_become_pdf_pages_of_the_paper_size_with_their_content() {
        let box_text = SceneItem::TextBox {
            x: 10.,
            y: 10.,
            width: 300.,
            height: 20.,
            text: "Quarterly totals".into(),
            color: [0, 0, 0],
            font: SceneFont { family: "Noto Sans".into(), points: 11., bold: true, italic: false, underline: false },
            align: TextAlign::Left,
            wrap: false,
        };
        let pages = vec![
            page(11906, 16838, 1134, vec![
                SceneItem::Rect { x: 0., y: 0., width: 100., height: 20., fill: [240, 240, 240], stroke: [0, 0, 0] },
                box_text,
                SceneItem::Text { x: 10., y: 40., text: "Sheet1".into(), color: [40, 40, 40] },
            ]),
            page(16838, 11906, 0, vec![
                SceneItem::ClippedOffset {
                    clip: CanvasRect { x: 0., y: 0., width: 200., height: 100. },
                    offset: Point { x: 5., y: 5. },
                    items: vec![SceneItem::OpacityLayer {
                        bounds: CanvasRect { x: 0., y: 0., width: 50., height: 50. },
                        opacity: 128,
                        items: vec![SceneItem::Image { x: 0., y: 0., width: 2, height: 1, rgba: vec![255, 0, 0, 255, 0, 0, 255, 128].into() }],
                    }],
                },
            ]),
        ];
        let pdf = scenes_pdf(&pages).unwrap();
        let doc = Document::load_mem(&pdf).unwrap();
        let ids: Vec<_> = doc.get_pages().values().copied().collect();
        assert_eq!(ids.len(), 2);
        let media = |id| -> Vec<f32> {
            doc.get_dictionary(id).unwrap().get(b"MediaBox").unwrap().as_array().unwrap().iter().map(|v| v.as_float().unwrap()).collect()
        };
        assert_eq!(media(ids[0]), [0., 0., 595.3, 841.9]);
        assert_eq!(media(ids[1]), [0., 0., 841.9, 595.3]);
        // The first page starts at its margins and clips to them.
        let first = String::from_utf8(doc.get_page_content(ids[0])).unwrap();
        assert!(first.starts_with("1 0 0 -1 56.70000 785.20000 cm 0 0 481.90000 728.50000 re W n"), "{}", &first[..80]);
        assert!(first.contains(" re B*"), "the cell rectangle is drawn");
        let text = text_of(&pdf);
        assert!(text.contains("Quarterly totals") && text.contains("Sheet1"), "{text}");
        // The second page clips, offsets, and draws its picture at half opacity.
        let second = String::from_utf8(doc.get_page_content(ids[1])).unwrap();
        assert!(second.contains("0.00000 0.00000 200.00000 100.00000 re W n 1 0 0 1 5.00000 5.00000 cm"), "{second}");
        assert!(second.contains("/GS0 gs") && second.contains(" Do Q"), "{second}");
        let resources = doc.get_dictionary(ids[1]).unwrap().get(b"Resources").unwrap().as_dict().unwrap();
        let state = resources.get(b"ExtGState").unwrap().as_dict().unwrap().get(b"GS0").unwrap().as_dict().unwrap();
        assert!((state.get(b"ca").unwrap().as_float().unwrap() - 128. / 255.).abs() < 1e-3);
    }

    #[test]
    fn jobs_keep_their_scaling_and_refuse_what_has_no_pdf_form() {
        let pages = vec![page(12240, 15840, 720, vec![SceneItem::Text { x: 0., y: 0., text: "x".into(), color: [0; 3] }])];
        let (pdf, fit) = job_pdf(PrintJob::Scenes(pages.clone())).unwrap();
        assert!(fit);
        assert_eq!(Document::load_mem(&pdf).unwrap().get_pages().len(), 1);
        assert!(!job_pdf(PrintJob::ActualSizeScenes(pages)).unwrap().1);
        let bytes: Arc<[u8]> = pdf.clone();
        assert!(!job_pdf(PrintJob::ActualSizePdf(bytes.clone())).unwrap().1);
        assert!(job_pdf(PrintJob::FitPdf(bytes)).unwrap().1);
        assert!(scenes_pdf(&[]).is_err());
        let mut invalid = page(100, 100, 0, vec![]);
        invalid.geometry.margin_left_twips = 200;
        assert!(scenes_pdf(&[invalid]).is_err());
    }

    fn page_count(pdf: &[u8]) -> usize {
        Document::load_mem(pdf).unwrap().get_pages().len()
    }

    fn workbook(rows: usize) -> xls42_core::Workbook {
        let mut book = xls42_core::Workbook::new(rows + 10, 6).unwrap();
        for r in 0..rows {
            book.set_cell(r, 0, format!("Row {}", r + 1)).unwrap();
            book.set_cell(r, 1, (r * 3).to_string()).unwrap();
        }
        book
    }

    /// The PDF has exactly the pages the desktop prints (`sheet::print::pages` and one page per chart), and the
    /// print area, row breaks and the saved file's page setup decide how many there are.
    #[test]
    fn spreadsheets_print_their_print_area_as_the_desktop_does() {
        let mut book = workbook(300);
        let desktop = crate::sheet::print::pages(&book, &book.visible_rows()).unwrap();
        assert!(desktop.len() >= 3, "{} pages", desktop.len());
        let whole = workbook_pdf(&mut book, "").unwrap();
        assert_eq!(page_count(&whole), desktop.len());
        assert!(text_of(&whole).contains("Row 300"));

        let mut settings = book.print_settings().clone();
        settings.area = Some(xls42_core::Range { top: 0, left: 0, bottom: 19, right: 1 });
        book.set_print_settings(settings.clone()).unwrap();
        let area = workbook_pdf(&mut book, "{}").unwrap();
        assert_eq!(page_count(&area), 1);
        let text = text_of(&area);
        assert!(text.contains("Row 20") && !text.contains("Row 21"), "{text}");

        settings.row_breaks = vec![10];
        book.set_print_settings(settings).unwrap();
        assert_eq!(page_count(&workbook_pdf(&mut book, "").unwrap()), 2);

        // The page setup survives saving, so a file prints as the open workbook does.
        let xlsx = edit42::encode_workbook(&book, "xlsx").unwrap();
        let from_file = spreadsheet_pdf(&xlsx, "xlsx", "").unwrap();
        assert_eq!(page_count(&from_file), 2);
        assert!(spreadsheet_pdf(&xlsx, "xlsx", "{\"sheets\": 1}").is_err(), "unknown options are refused");
    }

    #[test]
    fn every_sheet_prints_when_asked() {
        let mut book = workbook(10);
        let first = book.active_sheet();
        let second = book.add_sheet("Second").unwrap();
        book.select_sheet(second).unwrap();
        book.set_cell(0, 0, "On the second sheet".into()).unwrap();
        book.select_sheet(first).unwrap();
        let active = workbook_pdf(&mut book, "").unwrap();
        let all = workbook_pdf(&mut book, "{\"allSheets\": true}").unwrap();
        assert_eq!(page_count(&active), 1);
        assert_eq!(page_count(&all), 2);
        assert!(text_of(&all).contains("On the second sheet") && !text_of(&active).contains("On the second sheet"));
        assert_eq!(book.active_sheet(), first, "printing every sheet keeps the active one");
    }

    #[test]
    fn a_chosen_sheet_prints_by_position_or_name() {
        let mut book = workbook(10);
        let first = book.active_sheet();
        let second = book.add_sheet("Second").unwrap();
        book.select_sheet(second).unwrap();
        book.set_cell(0, 0, "On the second sheet".into()).unwrap();
        book.select_sheet(first).unwrap();
        for options in [r#"{"sheet": 1}"#, r#"{"sheet": "Second"}"#, r#"{"sheet": "second", "charts": false}"#] {
            let pdf = workbook_pdf(&mut book, options).unwrap();
            assert_eq!(page_count(&pdf), 1, "{options}");
            let text = text_of(&pdf);
            assert!(text.contains("On the second sheet") && !text.contains("Row 1"), "{options}: {text}");
            assert_eq!(book.active_sheet(), first, "printing another sheet keeps the active one");
        }
        let pdf = workbook_pdf(&mut book, r#"{"sheet": 0}"#).unwrap();
        assert!(text_of(&pdf).contains("Row 10") && !text_of(&pdf).contains("On the second sheet"));
        assert!(workbook_pdf(&mut book, r#"{"sheet": 2}"#).is_err(), "no third sheet");
        assert!(workbook_pdf(&mut book, r#"{"sheet": "Missing"}"#).is_err());
        assert!(workbook_pdf(&mut book, r#"{"sheet": 1, "allSheets": true}"#).is_err());
        assert_eq!(book.active_sheet(), first);
        // From a file: the saved workbook's second sheet.
        let xlsx = edit42::encode_workbook(&book, "xlsx").unwrap();
        assert!(text_of(&spreadsheet_pdf(&xlsx, "xlsx", r#"{"sheet": "Second"}"#).unwrap()).contains("On the second sheet"));
    }

    fn deck(notes: &str) -> Vec<u8> {
        let slides = serde_json::json!([
            {"title": "First slide", "body": "Alpha", "notes": notes},
            {"title": "Second slide", "body": "Beta", "notes": ""},
            {"title": "Third slide", "body": "Gamma", "notes": "Short note"},
        ]);
        crate::office::presentation_create(&slides.to_string(), "pptx").unwrap()
    }

    #[test]
    fn presentations_print_slides_notes_pages_and_handouts() {
        let pptx = deck("Speaker note for the first slide");
        let slides = presentation_pdf(&pptx, "pptx", "").unwrap();
        assert_eq!(page_count(&slides), 3);
        let first = Document::load_mem(&slides).unwrap();
        let (_, id) = first.get_pages().into_iter().next().unwrap();
        let media = first.get_dictionary(id).unwrap().get(b"MediaBox").unwrap().as_array().unwrap().clone();
        assert!((media[2].as_float().unwrap() - 720.0).abs() < 1.0, "a slide page is the slide's size: {media:?}");
        assert!(text_of(&slides).contains("Second slide"));

        let notes = presentation_pdf(&pptx, "pptx", r#"{"layout": "notes"}"#).unwrap();
        assert_eq!(page_count(&notes), 3);
        let text = text_of(&notes);
        assert!(text.contains("Speaker note for the first slide") && text.contains("Short note"), "{text}");

        assert_eq!(page_count(&presentation_pdf(&pptx, "pptx", r#"{"layout": "handouts", "handouts": 6}"#).unwrap()), 1);
        assert_eq!(page_count(&presentation_pdf(&pptx, "pptx", r#"{"layout": "handouts", "handouts": 2}"#).unwrap()), 2);
        assert!(text_of(&presentation_pdf(&pptx, "pptx", r#"{"layout": "handouts", "handouts": 3}"#).unwrap()).contains("Third slide"));
        assert!(presentation_pdf(&pptx, "pptx", r#"{"layout": "handouts", "handouts": 5}"#).is_err());
        assert!(presentation_pdf(&pptx, "pptx", r#"{"layout": "outline"}"#).is_err());
    }

    #[test]
    fn long_notes_continue_on_further_pages_and_hidden_slides_are_optional() {
        let long: String = (1..=120).map(|n| format!("Note line {n}\n")).collect();
        let pptx = deck(&long);
        let notes = presentation_pdf(&pptx, "pptx", r#"{"layout": "notes"}"#).unwrap();
        assert!(page_count(&notes) >= 5, "{} pages", page_count(&notes));
        let text = text_of(&notes);
        assert!(text.contains("Note line 1") && text.contains("Note line 120"));

        let (mut deck, source) = crate::office::presentation_open(&pptx, "pptx").unwrap();
        deck.select(1).unwrap();
        deck.set_hidden(true).unwrap();
        let shown = crate::slides::pdf::export_with(&deck, Some(&source), slide_pdf_options("").unwrap()).unwrap();
        let all = crate::slides::pdf::export_with(&deck, Some(&source), slide_pdf_options(r#"{"hidden": true}"#).unwrap()).unwrap();
        assert_eq!((page_count(&shown), page_count(&all)), (2, 3));
    }
}
