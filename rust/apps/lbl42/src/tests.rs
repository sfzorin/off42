use super::*;
use crate::words::tr;
use label42::design::Align;
use suite42_app::{App, Point};

fn center(app: &Lbl, wanted: impl Fn(&Hit) -> bool) -> Point {
    let regions = app.regions();
    let r = regions.iter().find(|r| wanted(&r.hit)).unwrap_or_else(|| panic!("no such region among {:?}", regions.iter().map(|r| &r.hit).collect::<Vec<_>>()));
    Point { x: r.rect[0] + r.rect[2] / 2.0, y: r.rect[1] + r.rect[3] / 2.0 }
}

/// The label's first text (the blank template has a background, a pattern and a frame under it).
fn text_index(app: &Lbl) -> usize {
    app.document().unwrap().elements.iter().position(|e| matches!(e.kind, Kind::Text(_))).expect("a text")
}

fn click(app: &mut Lbl, wanted: impl Fn(&Hit) -> bool) {
    let p = center(app, wanted);
    app.canvas_event(CanvasEvent::PointerDown(p)).unwrap();
    app.canvas_event(CanvasEvent::PointerUp(p)).unwrap();
}

/// The finished labels are the start window's templates: every one of them (not the blank label, which is the
/// blank card), named, described with the sheet to buy, with a rendered preview, and each opens as a saved label.
#[test]
fn start_window_templates_are_the_finished_labels() {
    let app = Lbl::default();
    assert!(app.document().is_none());
    let cards = app.templates();
    let ids: Vec<&str> = cards.iter().map(|c| c.id.as_str()).collect();
    for id in ["jars", "moving", "addresses", "names", "wifi", "prices"] {
        assert!(ids.contains(&id), "home template {id}: {ids:?}");
    }
    for id in ["stock-items", "location", "component", "reel", "asset", "cable-flag", "serials", "gs1"] {
        assert!(ids.contains(&id), "warehouse template {id}: {ids:?}");
    }
    assert!(!ids.contains(&"blank"), "the blank label is the start window's blank card");
    assert_eq!(cards.len(), label42::templates::templates("en").len() - 1);
    assert!(cards.iter().all(|c| !c.title.trim().is_empty() && !c.description.trim().is_empty()));
    // Cards say which sheet to buy.
    let names = cards.iter().find(|c| c.id == "names").unwrap();
    let sheet = &Stock::catalog().unwrap().iter().find(|s| s.id == "apli-01285").unwrap().name;
    assert_eq!(names.detail, format!("Buy: {sheet} · 44 per sheet"), "the card says which sheet to buy");
    // A rendered sample for each card.
    let preview = app.template_preview("names").expect("a preview");
    assert!(preview.width > 40 && preview.height > 20);
    assert_eq!(preview.rgba.len(), (preview.width * preview.height * 4) as usize);
    assert!(preview.rgba.chunks(4).any(|p| p[0] < 128), "the sample has ink on it");
    assert!(app.template_preview("no-such-label").is_none());
    // A card opens its label, unchanged and with nothing to undo.
    let mut app = Lbl::default();
    app.new_from_template("names").unwrap();
    assert_eq!(app.document().unwrap().output.stock, "apli-01285");
    assert!(!app.dirty() && !app.can_undo());
    assert!(app.new_from_template("no-such-label").is_err());
    // Every clickable part has a name (status hints and accessibility tests use it), in both views and with an
    // element selected.
    let ti = text_index(&app);
    for (view, element) in [(VIEW_LABEL, None), (VIEW_LABEL, Some(ti)), (VIEW_SHEET, None)] {
        app.action(view).unwrap();
        app.element = element;
        let regions = app.regions();
        assert!(regions.len() > 20, "{view}: {} regions", regions.len());
        assert!(regions.iter().all(|r| !r.label.trim().is_empty()), "{:?}", regions.iter().filter(|r| r.label.trim().is_empty()).map(|r| &r.hit).collect::<Vec<_>>());
        assert!(app.canvas_scene().unwrap().items.len() > 50);
    }
}

/// The New tab's choices, as on the Mac: the shelf, A4 sheets or a label printer, and for a printer its model and
/// label size. Cards follow the choice; templates that cannot be laid out on the chosen roll label are named in the
/// note under the grid; a card opens the template laid out for that printer and label.
#[test]
fn start_window_chooser_shelves_target_printer_and_label_size() {
    use label42::templates::Shelf;
    let mut app = Lbl::default();
    let filters = app.template_filters();
    assert_eq!(filters.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["shelf", "target"], "A4 sheets: no printer row");
    assert_eq!(filters[0].options, ["All Templates", "Home and Office", "Warehouse and Production"]);
    assert_eq!(filters[1].options, ["A4 Sheets", "Label Printer"]);
    assert!(app.template_note().is_none());
    let all = app.templates().len();
    app.set_template_filter("shelf", 1);
    let home: Vec<String> = app.templates().into_iter().map(|c| c.id).collect();
    let info = label42::templates::templates("en");
    assert!(!home.is_empty() && home.len() < all);
    assert!(home.iter().all(|id| info.iter().any(|t| t.id == id && t.shelf == Shelf::Home)), "{home:?}");
    app.set_template_filter("shelf", 2);
    assert!(app.templates().iter().all(|c| info.iter().any(|t| t.id == c.id && t.shelf == Shelf::Pro)));
    app.set_template_filter("shelf", 0);
    assert_eq!(app.templates().len(), all);

    // A label printer: printer and label size appear; Brother QL takes its DK sizes.
    app.set_template_filter("target", 1);
    let filters = app.template_filters();
    assert_eq!(filters.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["shelf", "target", "printer", "size"]);
    let brother = label42::printers::printers().iter().position(|p| p.id == "brother-ql800-300").unwrap();
    app.set_template_filter("printer", brother);
    let size = app.template_filters().into_iter().find(|f| f.id == "size").unwrap();
    assert_eq!(size.options, ["62 × 29 mm", "62 × 100 mm"]);
    app.set_template_filter("size", 1);
    app.finish_roll_gallery();
    let cards = app.templates();
    assert!(!cards.is_empty(), "some templates fit 62 × 100 mm");
    assert!(cards.iter().all(|c| c.detail == "Label printer · 62 × 100 mm"));
    let missing = all - cards.len();
    match app.template_note() {
        Some(note) => {
            assert!(missing > 0 && note.starts_with("Do not fit 62 × 100 mm: "), "{note}");
            assert_eq!(note.matches(", ").count() + 1, missing, "{note}");
        }
        None => assert_eq!(missing, 0),
    }
    // A card opens its layout for that printer and label, unchanged.
    let first = cards[0].id.clone();
    assert!(app.template_preview(&first).is_some());
    app.new_from_template(&first).unwrap();
    let doc = app.document().unwrap();
    assert_eq!((doc.label.width, doc.label.height), (62.0, 100.0));
    assert_eq!((doc.output.target, doc.output.printer.as_str(), doc.output.media.as_str()), (Target::Roll, "brother-ql800-300", "62x100"));
    assert!(!app.dirty() && !app.can_undo());
    assert!(app.report().unwrap().unwrap().problems.is_empty(), "the layout passes the check");
    // The blank card and New make a blank label of that size too.
    app.new_document().unwrap();
    let doc = app.document().unwrap();
    assert_eq!((doc.label.width, doc.label.height, doc.output.target), (62.0, 100.0, Target::Roll));
    // Another printer keeps the label size when it takes it, otherwise starts at its first size.
    let zebra = label42::printers::printers().iter().position(|p| p.id == "zebra-zd421-203").unwrap();
    app.set_template_filter("printer", zebra);
    let size = app.template_filters().into_iter().find(|f| f.id == "size").unwrap();
    assert_eq!(size.options[size.selected], "62 × 100 mm");
    app.set_template_filter("target", 0);
    app.new_document().unwrap();
    assert_eq!(app.document().unwrap().output.target, Target::Sheet);
}

/// New makes the blank label at once: the editor frame opens without a gallery step.
#[test]
fn new_is_the_blank_label() {
    let mut app = Lbl::default();
    app.new_document().unwrap();
    let blank = label42::templates::template("blank", lang(), None).unwrap();
    assert_eq!(app.document(), Some(&blank));
    assert!(!app.dirty() && !app.can_undo());
    assert_eq!(app.view, View::Label);
    assert!(app.command_state(VIEW_LABEL).checked && !app.command_state(VIEW_SHEET).checked);
}

#[test]
fn choose_sheet_by_pack_number_from_the_inspector() {
    let mut app = Lbl::default();
    app.new_document().unwrap();
    click(&mut app, |h| *h == Hit::Command(CHOOSE_SHEET));
    assert_eq!(app.take_pending_command(), Some(CHOOSE_SHEET), "the host asks for the pack number");
    let form = app.input_request(CHOOSE_SHEET).unwrap();
    assert_eq!(form.fields.len(), 1);
    let doc = step(&mut app, "choose sheet", |a| a.input_action(CHOOSE_SHEET, &["01284".into()]).unwrap());
    assert_eq!(doc.output.stock, "apli-01284");
    assert_eq!(app.report().unwrap().unwrap().per_page, 56);
    assert_eq!(app.toolbar_caption().as_deref(), Some(Stock::catalog().unwrap().iter().find(|s| s.id == "apli-01284").unwrap().name.as_str()));
}

/// The tool strip switches between the label and the whole sheet; the switch is not an edit.
#[test]
fn view_switch_shows_the_label_or_the_sheet() {
    let mut app = Lbl::default();
    app.new_from_template("names").unwrap();
    for id in [VIEW_LABEL, VIEW_SHEET, ADD_TEXT, graphics::ADD_SHAPE, graphics::ADD_ICON, ADD_CODE, ADD_PICTURE] {
        assert!(app.toolbar_command_visible(id), "tool strip has {id}");
    }
    for id in [DELETE_ELEMENT, TEST_SHEET, SAVE_PDF, PRINTER_FILE, PRINT, ADD_MARK, ADD_FRAME] {
        assert!(!app.toolbar_command_visible(id), "{id} is in the inspector or menus, not the tool strip");
    }
    assert_eq!(app.toolbar_primary(), Some(PRINT), "Print… is the strip's primary button");
    let stock = label42::batch::stock(app.document().unwrap()).unwrap().name;
    assert_eq!(app.toolbar_caption(), Some(stock));
    let has = |app: &Lbl, wanted: fn(&Hit) -> bool| app.regions().iter().any(|r| wanted(&r.hit));
    // Label view: the label large with draggable elements, its layers in the inspector.
    assert!(has(&app, |h| matches!(h, Hit::ElementBox(_))));
    assert!(has(&app, |h| matches!(h, Hit::Element(_))));
    assert!(!has(&app, |h| matches!(h, Hit::Place(_))));
    assert!(!has(&app, |h| matches!(h, Hit::Target(_))));
    assert!(app.preview_scale() > 0.0);
    // Sheet view: the places of the real sheet, the output and print settings in the inspector.
    app.action(VIEW_SHEET).unwrap();
    assert!(app.command_state(VIEW_SHEET).checked && !app.command_state(VIEW_LABEL).checked);
    let places = app.regions().iter().filter(|r| matches!(r.hit, Hit::Place(_))).count();
    assert_eq!(places, 44, "every place of the sheet");
    assert!(has(&app, |h| *h == Hit::Target(Target::Roll)));
    assert!(has(&app, |h| *h == Hit::Command(TEST_SHEET)));
    assert!(!has(&app, |h| matches!(h, Hit::ElementBox(_))));
    assert_eq!(app.preview_scale(), 0.0, "nothing to drag on the sheet");
    // The data table is under the canvas in both views.
    assert!(has(&app, |h| *h == Hit::Command(ADD_ROW)));
    assert!(!app.dirty() && !app.can_undo(), "switching views is not an edit");
    // On a label printer the caption names the printer and the canvas shows the roll.
    click(&mut app, |h| *h == Hit::Target(Target::Roll));
    assert_eq!(app.toolbar_caption().as_deref(), label42::printers::find(&app.document().unwrap().output.printer).ok().map(|p| p.name));
    assert!(has(&app, |h| matches!(h, Hit::Printer(_))));
    assert!(!has(&app, |h| matches!(h, Hit::Skip(_))), "nothing to skip on a roll");
}

/// The data table under the canvas: columns, rows, cells, renaming, deleting and skipping used places, each one
/// undo step that Undo restores exactly.
#[test]
fn data_table_edits_are_one_undo_step_each() {
    let mut app = Lbl::default();
    app.new_document().unwrap();
    assert!(app.document().unwrap().data.is_none());
    click(&mut app, |h| *h == Hit::Command(ADD_COLUMN));
    assert_eq!(app.take_pending_command(), Some(ADD_COLUMN), "+ Column asks for a name");
    assert_eq!(app.input_request(ADD_COLUMN).unwrap().fields[0].1, format!("{} 1", tr("Column")));
    let doc = step(&mut app, "add column", |a| a.input_action(ADD_COLUMN, &["SKU".into()]).unwrap());
    assert_eq!(doc.data.as_ref().unwrap().headers, vec!["SKU"]);
    assert!(app.input_action(ADD_COLUMN, &["SKU".into()]).is_err(), "column names are unique");
    // + Row: one row keeps one label for every place; a second row makes each label different.
    let doc = step(&mut app, "first row", |a| click(a, |h| *h == Hit::Command(ADD_ROW)));
    assert_eq!((doc.data.as_ref().unwrap().rows.len(), doc.batch.mode), (1, Mode::Same));
    let doc = step(&mut app, "second row", |a| a.action(ADD_ROW).unwrap());
    assert_eq!((doc.data.as_ref().unwrap().rows.len(), doc.batch.mode), (2, Mode::List), "rows and mode in one step");
    app.action(UNDO).unwrap();
    app.action(ADD_ROW).unwrap();
    assert_eq!(app.document(), Some(&doc));
    assert_eq!(app.row, Some(1), "the new row is selected");
    // A cell: the click selects its row and asks for the value.
    click(&mut app, |h| *h == Hit::Cell(Some(0), 0));
    assert_eq!((app.row, app.take_pending_command()), (Some(0), Some(EDIT_CELL)));
    assert_eq!(app.input_request(EDIT_CELL).unwrap().fields[0].1, "");
    let doc = step(&mut app, "cell", |a| a.input_action(EDIT_CELL, &["000742".into()]).unwrap());
    assert_eq!(doc.data.as_ref().unwrap().rows[0], vec!["000742"]);
    app.cell = Some((Some(1), 0));
    step(&mut app, "second cell", |a| a.input_action(EDIT_CELL, &["000743".into()]).unwrap());
    // The column goes into the text; the header shows it is used.
    let ti = text_index(&app);
    click(&mut app, |h| *h == Hit::Element(ti));
    step(&mut app, "insert field", |a| click(a, |h| *h == Hit::Chip("SKU".into())));
    assert!(app.document().unwrap().used_columns().contains(&"SKU".to_owned()));
    assert_eq!(app.report().unwrap().unwrap().labels, 2);
    // Renaming the column renames its field in the text, in the same step.
    click(&mut app, |h| *h == Hit::Cell(None, 0));
    assert_eq!(app.take_pending_command(), Some(EDIT_CELL));
    assert_eq!(app.input_request(EDIT_CELL).unwrap().fields[0].1, "SKU");
    let doc = step(&mut app, "rename column", |a| a.input_action(EDIT_CELL, &["Article".into()]).unwrap());
    let Kind::Text(t) = &doc.elements[ti].kind else { panic!("text") };
    assert!(t.content.contains("{Article}") && !t.content.contains("{SKU}"), "{}", t.content);
    assert_eq!(doc.data.as_ref().unwrap().headers, vec!["Article"]);
    assert!(app.input_action(EDIT_CELL, &["  ".into()]).is_err(), "a column needs a name");
    // Skipping places on a started sheet.
    let doc = step(&mut app, "skip", |a| click(a, |h| *h == Hit::Skip(1)));
    assert_eq!(doc.output.used, vec![0]);
    click(&mut app, |h| *h == Hit::Skip(1));
    assert_eq!(app.document().unwrap().output.used, vec![0, 1]);
    assert_eq!(app.report().unwrap().unwrap().skipped, 2);
    let doc = step(&mut app, "skip fewer", |a| click(a, |h| *h == Hit::Skip(-1)));
    assert_eq!(doc.output.used, vec![0]);
    // Deleting a row; one row left is one label for every place again.
    let doc = step(&mut app, "delete row", |a| click(a, |h| *h == Hit::DeleteRow(1)));
    assert_eq!(doc.data.as_ref().unwrap().rows, vec![vec!["000742".to_owned()]]);
    assert_eq!(doc.batch.mode, Mode::List, "deleting keeps a list of one row");
    app.select_row(0);
    let doc = step(&mut app, "delete the last row", |a| a.action(DELETE_ROW).unwrap());
    assert!(doc.data.as_ref().unwrap().rows.is_empty());
    assert_eq!(doc.batch.mode, Mode::Same, "no rows: one label for every place");
    assert!(!app.enabled(DELETE_ROW), "no row selected");
}

/// More rows than the table shows: the arrows scroll, and selecting a row keeps it in view.
#[test]
fn data_table_scrolls_to_the_selected_row() {
    let mut app = Lbl::default();
    app.new_document().unwrap();
    let rows: Vec<String> = (1..=30).map(|n| format!("Item {n}")).collect();
    app.input_action(PASTE_LIST, &[format!("Name\n{}", rows.join("\n"))]).unwrap();
    let shown = |app: &Lbl| app.regions().iter().filter_map(|r| if let Hit::Row(n) = r.hit { Some(n) } else { None }).collect::<Vec<_>>();
    assert_eq!(shown(&app), (0..view::VISIBLE_ROWS).collect::<Vec<_>>());
    click(&mut app, |h| *h == Hit::TableScroll(1));
    assert_eq!(shown(&app)[0], view::VISIBLE_ROWS - 1);
    click(&mut app, |h| *h == Hit::TableScroll(-1));
    assert_eq!(shown(&app)[0], 0);
    app.select_row(25);
    assert!(shown(&app).contains(&25));
    assert!(!app.dirty() || app.can_undo());
}

/// The inspector edits the selected text directly; each control is one undo step.
#[test]
fn inspector_text_controls_are_one_undo_step_each() {
    use label42::design::Brush;
    let mut app = Lbl::default();
    app.new_document().unwrap();
    let ti = text_index(&app);
    click(&mut app, |h| *h == Hit::Element(ti));
    assert_eq!(app.element, Some(ti));
    let text = |doc: &LabelDocument| match &doc.elements[ti].kind {
        Kind::Text(t) => t.clone(),
        _ => panic!("text"),
    };
    let bold = text(app.document().unwrap()).bold;
    let doc = step(&mut app, "bold", |a| click(a, |h| *h == Hit::Bold));
    assert_eq!(text(&doc).bold, !bold);
    let doc = step(&mut app, "align right", |a| click(a, |h| *h == Hit::Align(Align::Right)));
    assert_eq!(text(&doc).align, Align::Right);
    let size = text(&doc).size;
    let doc = step(&mut app, "larger", |a| click(a, |h| *h == Hit::Grow(1.0)));
    assert_eq!(text(&doc).size, size + 1.0);
    let doc = step(&mut app, "colour", |a| click(a, |h| *h == Hit::Colour("#c62828")));
    assert_eq!(doc.elements[ti].style.fill, Some(Brush::solid("#c62828")));
    let doc = step(&mut app, "nudge", |a| click(a, |h| *h == Hit::Nudge(0.5, 0.0)));
    assert!(doc.elements[ti].x > 0.0);
    // Font and the full fill form go through the host's form.
    click(&mut app, |h| *h == Hit::Command(graphics::TYPE));
    assert_eq!(app.take_pending_command(), Some(graphics::TYPE));
    click(&mut app, |h| *h == Hit::Command(graphics::FILL));
    assert_eq!(app.take_pending_command(), Some(graphics::FILL));
    click(&mut app, |h| *h == Hit::Command(EDIT_ELEMENT));
    assert_eq!(app.take_pending_command(), Some(EDIT_ELEMENT));
    // Deleting from the inspector.
    let count = app.document().unwrap().elements.len();
    let doc = step(&mut app, "delete", |a| click(a, |h| *h == Hit::Command(DELETE_ELEMENT)));
    assert_eq!(doc.elements.len(), count - 1);
}

/// LBL42 opens a template, toggles a used place, produces a sheet PDF and a label-printer file.
#[test]
fn template_used_place_sheet_pdf_and_printer_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = Lbl::default();
    app.new_from_template("names").unwrap();
    assert_eq!(app.document().unwrap().output.stock, "apli-01285");
    assert!(!app.dirty());
    let before = app.report().unwrap().unwrap();
    assert_eq!((before.labels, before.skipped), (44, 0));
    app.action(VIEW_SHEET).unwrap();
    // Same mode fills the sheet, so a place is marked used with a double click.
    let place = center(&app, |h| *h == Hit::Place(5));
    app.canvas_event(CanvasEvent::PointerDown(place)).unwrap();
    app.canvas_event(CanvasEvent::PointerUp(place)).unwrap();
    app.canvas_event(CanvasEvent::DoubleClick(place)).unwrap();
    assert_eq!(app.document().unwrap().output.used, vec![5]);
    let after = app.report().unwrap().unwrap();
    assert_eq!((after.labels, after.skipped), (43, 1));
    assert!(app.dirty() && app.can_undo());
    // A used place is shown and toggles back with one click.
    app.canvas_event(CanvasEvent::PointerDown(place)).unwrap();
    assert!(app.document().unwrap().output.used.is_empty());
    app.action(UNDO).unwrap();
    assert_eq!(app.document().unwrap().output.used, vec![5]);
    app.action(UNDO).unwrap();
    assert!(app.document().unwrap().output.used.is_empty() && !app.dirty(), "undo returns to the saved state");
    app.action(REDO).unwrap();
    assert_eq!(app.document().unwrap().output.used, vec![5]);

    // Sheet PDF and test sheet through the file actions the hosts run.
    let pdf = dir.path().join("labels.pdf");
    app.file_action(SAVE_PDF, &pdf).unwrap();
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF"));
    assert_eq!(lopdf::Document::load_mem(&bytes).unwrap().get_pages().len(), 1);
    assert!(app.file_action(SAVE_PDF, &pdf).is_err(), "exports never replace a file");
    let test = dir.path().join("test.pdf");
    app.file_action(TEST_SHEET, &test).unwrap();
    assert!(std::fs::read(&test).unwrap().starts_with(b"%PDF"));
    // Calibration nudges move the printed labels by 0.5 mm.
    click(&mut app, |h| *h == Hit::Calibrate(0.5, 0.0));
    assert_eq!(app.document().unwrap().output.calibration.offset_x, 0.5);

    // Label printer: the switch, a printer and its command file.
    click(&mut app, |h| *h == Hit::Target(Target::Roll));
    assert_eq!(app.document().unwrap().output.target, Target::Roll);
    click(&mut app, |h| *h == Hit::Printer("tsc-te200-203"));
    click(&mut app, |h| *h == Hit::Command(PRINTER_FILE));
    assert_eq!(app.take_pending_command(), Some(PRINTER_FILE), "the host asks for the printer and a file name");
    let request = app.file_input_request(PRINTER_FILE).unwrap();
    assert_eq!(request.fields[0].1, "TSC TE200 (203 dpi)");
    let zebra = vec!["Zebra ZD421 (203 dpi)".to_owned(), "2.5".to_owned()];
    assert_eq!(app.configured_file_action(PRINTER_FILE, &zebra).unwrap().extension, "zpl");
    let file = dir.path().join("labels.zpl");
    app.file_action_with_input(PRINTER_FILE, &file, &zebra).unwrap();
    let zpl = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
    assert!(zpl.contains("^XA") && zpl.contains("^GF"), "ZPL with a graphic field");
    assert_eq!(app.document().unwrap().output.roll_gap, 2.5);
    assert_eq!(app.document().unwrap().output.printer, "zebra-zd421-203");
}

#[test]
fn save_open_round_trip_and_new_makes_a_blank_label() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = Lbl::default();
    app.load_template("stock-items").unwrap();
    app.activate(Hit::Calibrate(0.0, -0.5)).unwrap();
    assert!(app.dirty());
    let path = dir.path().join("parts.lbl42");
    app.save(&path).unwrap();
    assert!(!app.dirty());
    let mut other = Lbl::default();
    other.open(&path).unwrap();
    assert_eq!(other.document(), app.document());
    assert!(other.can_save_in_place());
    other.new_document().unwrap();
    assert_eq!(other.document(), Some(&label42::templates::template("blank", lang(), None).unwrap()));
    assert!(!other.dirty() && !other.can_undo());
}

#[test]
fn each_different_list_paste_rows_chips_and_problems_in_place() {
    let mut app = Lbl::default();
    app.load_template("blank").unwrap();
    app.input_action(PASTE_LIST, &["SKU\tName\n000742\tScrew M4\n000743\tWasher\n001518\tFlange nut".into()]).unwrap();
    let doc = app.document().unwrap();
    assert_eq!(doc.batch.mode, Mode::List);
    let data = doc.data.as_ref().unwrap();
    assert_eq!(data.rows[0][0], "000742", "leading zeros stay");
    assert_eq!(data.row_numbers, vec![2, 3, 4]);
    // The table under the canvas shows every row with its source row number.
    let rows: Vec<usize> = app.regions().iter().filter_map(|r| if let Hit::Row(n) = r.hit { Some(n) } else { None }).collect();
    assert_eq!(rows, vec![0, 1, 2]);
    // Select the text and insert a column through its chip.
    let ti = text_index(&app);
    click(&mut app, |h| *h == Hit::Element(ti));
    click(&mut app, |h| *h == Hit::Chip("SKU".into()));
    let Kind::Text(t) = &app.document().unwrap().elements[ti].kind else { panic!("text") };
    assert!(t.content.ends_with("{SKU}"), "{}", t.content);
    assert_eq!(app.report().unwrap().unwrap().labels, 3);
    click(&mut app, |h| *h == Hit::Row(2));
    assert_eq!(app.row, Some(2));
    // A value that cannot fit is marked on its place and named by its row.
    let long = "Flange nut M4, zinc plated, strength class 8, ISO 4161, box of 100 pieces. ".repeat(6);
    let list = format!("SKU\tName\n000742\tScrew\n001518\t{long}");
    app.input_action(EDIT_LIST, &[list]).unwrap();
    app.input_action(EDIT_ELEMENT, &["{Name}".into(), "4".into(), "4".into(), "62".into(), "10".into(), "16".into(), "Yes".into(), "Left".into()]).unwrap();
    let report = app.report().unwrap().unwrap();
    let problem = report.problems.first().expect("overflow reported");
    assert_eq!(problem.source_row, Some(3));
    let problems = app.with_sheet(|s| s.as_ref().unwrap().problems.clone());
    assert_eq!(problems, vec![1], "the second place is outlined");
    // The check in the inspector names the problem; clicking it selects the row and the element.
    app.element = None;
    click(&mut app, |h| *h == Hit::Problem(0));
    assert_eq!((app.row, app.element), (Some(1), Some(ti)));
}

#[test]
fn numbered_mode_and_element_drag_with_undo() {
    let mut app = Lbl::default();
    app.load_template("blank").unwrap();
    app.input_action(NUMBERING, &["30".into(), "SN-".into(), "7".into(), "2".into(), "4".into(), String::new()]).unwrap();
    let doc = app.document().unwrap();
    assert_eq!(doc.batch.mode, Mode::Numbered);
    let ti = text_index(&app);
    let Kind::Text(t) = &doc.elements[ti].kind else { panic!("text") };
    assert!(t.content.contains("{serial}"), "numbers go into the text");
    assert_eq!(app.report().unwrap().unwrap().labels, 30);
    let x0 = app.document().unwrap().elements[ti].x;
    let count = app.document().unwrap().elements.len();
    let start = center(&app, |h| *h == Hit::ElementBox(ti));
    app.canvas_event(CanvasEvent::PointerDown(start)).unwrap();
    let scale = app.preview_scale();
    app.canvas_event(CanvasEvent::PointerMove(Point { x: start.x + 10.0 * scale, y: start.y })).unwrap();
    app.canvas_event(CanvasEvent::PointerUp(Point { x: start.x + 10.0 * scale, y: start.y })).unwrap();
    let x1 = app.document().unwrap().elements[ti].x;
    assert!((x1 - x0 - 10.0).abs() < 0.11, "dragged 10 mm: {x0} → {x1}");
    app.action(UNDO).unwrap();
    assert_eq!(app.document().unwrap().elements[ti].x, x0);
    // Keys nudge the selected element; Delete removes it.
    app.canvas_event(CanvasEvent::Key { code: VK_RIGHT, modifiers: 0 }).unwrap();
    assert_eq!(app.document().unwrap().elements[ti].x, x0 + 0.5);
    app.canvas_event(CanvasEvent::Key { code: VK_DELETE, modifiers: 0 }).unwrap();
    let doc = app.document().unwrap();
    assert_eq!(doc.elements.len(), count - 1);
    assert!(!doc.elements.iter().any(|e| matches!(e.kind, Kind::Text(_))), "the text is gone");
}

/// Text, codes, pictures, shapes and icons come from the tool strip; marks and frames from the inspector.
#[test]
fn add_elements_from_the_tool_strip_and_the_inspector() {
    let mut app = Lbl::default();
    app.load_template("addresses").unwrap();
    let count = app.document().unwrap().elements.len();
    app.action(ADD_TEXT).unwrap();
    assert_eq!(app.element, Some(count), "the new text is selected");
    app.canvas_event(CanvasEvent::Key { code: VK_ESCAPE, modifiers: 0 }).unwrap();
    click(&mut app, |h| *h == Hit::Command(ADD_FRAME));
    app.element = None;
    click(&mut app, |h| *h == Hit::Command(ADD_MARK));
    assert_eq!(app.take_pending_command(), Some(ADD_MARK), "the host asks which mark");
    let request = app.input_request(ADD_CODE).unwrap();
    assert_eq!(request.fields[1].1, "{Name}");
    app.input_action(ADD_CODE, &["QR".into(), "{Name}".into()]).unwrap();
    let mark = Lbl::mark_names().into_iter().find(|n| n.contains("CE")).unwrap();
    app.input_action(ADD_MARK, &[mark]).unwrap();
    let doc = app.document().unwrap();
    assert_eq!(doc.elements.len(), count + 4);
    assert!(matches!(doc.elements[count + 1].kind, Kind::Rect { .. }));
    assert!(matches!(doc.elements[count + 2].kind, Kind::Code(Code { format: Format::Qr, .. })));
    assert!(app.report().unwrap().is_ok());
}

/// The file XLS42 hands over (no design yet, a list from a sheet) opens with a first design and must be saved
/// under a real name.
#[test]
fn handoff_from_xls42_gets_a_first_design() {
    let folder = handoff_folder();
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("test-{}.lbl42", std::process::id()));
    let mut doc = LabelDocument::new(70.0, 37.03);
    doc.output.stock = "apli-01212".into();
    doc.batch.mode = Mode::List;
    doc.data = Some(DataTable {
        headers: vec!["SKU".into(), "Name".into()],
        rows: vec![vec!["000742".into(), "Screw".into()], vec!["000743".into(), "Washer".into()]],
        row_numbers: vec![5, 6],
        source: "Parts.xlsx — Sheet1!A4:B6".into(),
    });
    std::fs::write(&path, doc.to_json()).unwrap();
    let mut app = Lbl::default();
    app.open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let doc = app.document().unwrap();
    assert_eq!(doc.elements.len(), 2);
    assert!(!app.can_save_in_place(), "saving asks for a name instead of writing to the temporary folder");
    let report = app.report().unwrap().unwrap();
    assert_eq!(report.labels, 2);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
}

#[test]
fn csv_opens_as_a_list_of_labels() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("people.csv");
    std::fs::write(&path, "Name;City\nAnna;Kazan\nIvan;Tver\n").unwrap();
    let mut app = Lbl::default();
    assert!(app.opens_as_import(&path));
    app.import_open(&path).unwrap();
    assert_eq!(app.report().unwrap().unwrap().labels, 2);
}

#[cfg(not(windows))]
mod linux_window {
    use super::*;
    use egui42::testing::egui_kittest::kittest::Queryable as _;

    #[test]
    fn linux_window_states() {
        let dir = tempfile::tempdir().unwrap();
        let sample = dir.path().join("stock.lbl42");
        std::fs::write(&sample, label42::templates::template("stock-items", "en", None).unwrap().to_json()).unwrap();
        egui42::testing::capture_states(env!("CARGO_PKG_NAME"), || Box::new(Lbl::default()), Some(&sample), &["Label canvas"]);
    }

    /// Clicks a canvas region of `probe`'s layout through the egui canvas, in scene units.
    fn click_canvas(h: &mut egui42::testing::AppHarness, probe: &Lbl, wanted: impl Fn(&Hit) -> bool) {
        let canvas = h.get_by_label("Label canvas").rect();
        let scale = canvas.width() / canvas::WIDTH as f32;
        let target = center(probe, wanted);
        let mut pos = canvas.min;
        pos.x += target.x as f32 * scale;
        pos.y += target.y as f32 * scale;
        h.hover_at(pos);
        h.run_steps(2);
        h.drag_at(pos);
        h.run_steps(2);
        h.drop_at(pos);
        h.run_steps(4);
    }

    /// The egui host starts on the suite start window with LBL42's finished labels as template cards; a card opens
    /// the editor frame, the tool strip switches to the sheet and clicks on the canvas reach the app in scene units.
    #[test]
    fn start_window_template_opens_the_editor_frame() {
        let mut h = egui42::testing::harness(Box::new(Lbl::default()), None, false);
        assert!(h.state().is_home(), "LBL42 starts on the start window");
        egui42::testing::check_start_window(&mut h, None, "lbl42 start");
        // New from Template… opens the separate templates window; a card is chosen, then Create.
        let panel = h.get_by_label("Start panel").rect();
        let from_template = egui42::testing::tr("New from Template…");
        h.query_all_by_label(&from_template).find(|n| panel.contains_rect(n.rect())).expect("New from Template…").click();
        h.run_steps(4);
        assert!(h.state().templates_window_open(), "the templates window opens");
        // The first finished label (the cards further down are scrolled out of the window).
        let first = Lbl::default().templates().remove(0);
        let mut probe = Lbl::default();
        probe.new_from_template(&first.id).unwrap();
        assert_eq!(probe.document().unwrap().output.target, Target::Sheet);
        h.get_by_label(&first.title).click();
        h.run_steps(3);
        h.get_by_label(&egui42::testing::tr("Create")).click();
        h.run_steps(4);
        assert!(!h.state().is_home(), "a template card opens the editor frame");
        assert_eq!(h.state().app().status(), probe.status(), "the {} template opened", first.id);
        assert_eq!(h.state().app().text(), probe.text());
        assert!(!h.state().app().dirty());
        egui42::testing::shot(&mut h, "lbl42-08-editor");
        // Toolbar C on Linux: the primary Print… button sits in the header bar; the tool strip keeps the view
        // switch with the sheet named beside it.
        let header = h.get_by_label("Title bar").rect();
        let print = egui42::testing::tr("Print…");
        assert!(h.query_all_by_label(&print).any(|n| header.contains_rect(n.rect())), "Print… is the header bar's primary button");
        let bar = h.get_by_label("Toolbar").rect();
        let caption = h.state().app().toolbar_caption().unwrap();
        assert!(h.query_all_by_label(&caption).any(|n| bar.contains_rect(n.rect())), "the strip names {caption}");
        let sheet_view = egui42::testing::tr("Sheet View");
        h.query_all_by_label(&sheet_view).find(|n| bar.contains_rect(n.rect())).expect("Sheet View on the tool strip").click();
        h.run_steps(4);
        assert!(h.state().app().command_state(VIEW_SHEET).checked, "the strip switched the canvas to the sheet");
        egui42::testing::shot(&mut h, "lbl42-09-sheet");
        // The output switch in the inspector turns the document to the label printer.
        probe.action(VIEW_SHEET).unwrap();
        click_canvas(&mut h, &probe, |hit| *hit == Hit::Target(Target::Roll));
        assert!(h.state().app().command_state(TARGET_ROLL).checked, "the switch reached the document");
        assert!(h.state().app().dirty());
        egui42::testing::shot(&mut h, "lbl42-10-roll");
    }

    /// The tool strip's Shape button opens the Mac's Shape menu as a drop-down; an entry adds that shape.
    #[test]
    fn toolbar_shape_button_opens_the_shape_menu() {
        let mut h = egui42::testing::harness(Box::new(Lbl::default()), None, false);
        // The primary New Label action (the blank card has the same name).
        h.query_all_by_label(&egui42::testing::tr(suite42_app::start::new_title("LBL42"))).next().unwrap().click();
        h.run_steps(4);
        assert!(!h.state().is_home());
        assert!(!h.state().app().can_undo(), "a fresh blank label");
        let bar = h.get_by_label("Toolbar").rect();
        let shape = egui42::testing::tr("Add Shape…");
        h.query_all_by_label(&shape).find(|n| bar.contains_rect(n.rect())).expect("Shape on the tool strip").click();
        h.run_steps(3);
        for entry in ["Frame", "Line", "Ellipse", "Polygon", "Star", "Seal", "Wavy shape", "Tag", "Mark…"] {
            assert!(h.query_all_by_label(&egui42::testing::tr(entry)).next().is_some(), "the menu lists {entry}");
        }
        h.get_by_label(&egui42::testing::tr("Star")).click();
        h.run_steps(4);
        assert!(h.state().app().can_undo() && h.state().app().dirty(), "a menu entry ran its command and added the star");
        assert!(h.query_all_by_label(&egui42::testing::tr("Seal")).next().is_none(), "the menu closed");
    }
}

/// The Shape menu is the Mac's: Frame, Line | Ellipse, Polygon, Star, Seal, Wavy shape, Tag | Mark…; each entry adds
/// its shape in one undo step, and every title is translated.
#[test]
fn shape_menu_matches_the_mac_and_adds_each_shape() {
    use crate::graphics::*;
    let mut app = Lbl::default();
    app.load_template("blank").unwrap();
    let menu = app.toolbar_menu(ADD_SHAPE).expect("Shape has a menu");
    let titles: Vec<&str> = menu.iter().map(|e| e.map_or("|", |e| e.1)).collect();
    assert_eq!(titles, ["Frame", "Line", "|", "Ellipse", "Polygon", "Star", "Seal", "Wavy shape", "Tag", "|", "Mark…"]);
    assert!(app.toolbar_menu(ADD_TEXT).is_none(), "other buttons run their command");
    for (id, title) in menu.iter().flatten().filter(|e| e.0 != ADD_MARK) {
        let doc = step(&mut app, title, |a| a.action(*id).unwrap());
        let e = doc.elements.last().unwrap();
        let fits = match *title {
            "Frame" => matches!(e.kind, Kind::Rect { .. }),
            "Line" => matches!(e.kind, Kind::Line { .. }) && e.height == 0.0 && e.width > 0.0,
            "Ellipse" => matches!(e.kind, Kind::Ellipse { .. }),
            "Polygon" => matches!(e.kind, Kind::Polygon { .. }),
            "Star" => matches!(e.kind, Kind::Star { points: 5, .. }),
            "Seal" => matches!(e.kind, Kind::Star { points: 24, .. }),
            "Wavy shape" => matches!(e.kind, Kind::Scallop { .. }),
            _ => matches!(e.kind, Kind::Tag { .. }),
        };
        assert!(fits, "{title} added {:?}", e.kind);
        assert!(doc.validate().is_ok(), "{title}");
    }
    assert!(app.input_request(ADD_MARK).is_some(), "Mark… opens the mark picker");
    for language in suite42_app::localization::LANGUAGES.iter().filter(|l| l.code != "en") {
        for (_, title) in menu.iter().flatten() {
            let shown = suite42_app::localization::translate_in(*language, title);
            assert!(!shown.is_empty(), "{}: {title}", language.code);
        }
        let changed = menu.iter().flatten().filter(|e| suite42_app::localization::translate_in(*language, e.1) != e.1).count();
        assert!(changed >= 6, "{}: the Shape menu is translated ({changed} of 9 differ from English)", language.code);
    }
}

/// Runs one editing command and checks that it changed the label, that Undo restores the label exactly and that
/// Redo brings the change back.
fn step(app: &mut Lbl, what: &str, run: impl FnOnce(&mut Lbl)) -> LabelDocument {
    let before = app.document().unwrap().clone();
    run(app);
    let after = app.document().unwrap().clone();
    assert_ne!(after, before, "{what} changes the label");
    app.action(UNDO).unwrap();
    assert_eq!(app.document().unwrap(), &before, "{what} undoes");
    app.action(REDO).unwrap();
    assert_eq!(app.document().unwrap(), &after, "{what} redoes");
    after
}

fn values(app: &Lbl, id: u16, changes: &[(usize, &str)]) -> Vec<String> {
    let mut v: Vec<String> = app.input_request(id).unwrap_or_else(|| panic!("form {id}")).fields.into_iter().map(|f| f.1).collect();
    for (i, value) in changes {
        v[*i] = (*value).to_owned();
    }
    v
}

#[test]
fn graphics_editor_shapes_icons_fill_outline_type_order_groups_and_palettes() {
    use crate::graphics::*;
    use label42::design::{Blend, Brush, Pattern};
    let mut app = Lbl::default();
    app.load_template("blank").unwrap();
    let text = app.document().unwrap().elements.iter().position(|e| matches!(e.kind, Kind::Text(_))).unwrap();

    // Every shape from the shape form, each with a fill, valid and drawn.
    assert_eq!(app.input_choices(ADD_SHAPE)[0].1.len(), SHAPES.len());
    for shape in SHAPES {
        let doc = step(&mut app, shape, |a| a.input_action(ADD_SHAPE, &[shape.into()]).unwrap());
        let e = doc.elements.last().unwrap();
        assert!(matches!(e.style.fill, Some(Brush::Solid { .. })), "{shape} filled");
        doc.validate().unwrap();
    }
    let star = app.document().unwrap().elements.iter().position(|e| matches!(e.kind, Kind::Star { points: 5, .. })).unwrap();
    app.element = Some(star);
    // Shape settings in the element form.
    let v = values(&app, EDIT_ELEMENT, &[(4, "7"), (5, "40")]);
    let doc = step(&mut app, "star points", |a| a.input_action(EDIT_ELEMENT, &v).unwrap());
    assert!(matches!(doc.elements[star].kind, Kind::Star { points: 7, inner } if (inner - 0.4).abs() < 1e-9));

    // Icons: by search word, by set and by name.
    let n = app.document().unwrap().elements.len();
    let doc = step(&mut app, "icon by search", |a| a.input_action(ADD_ICON, &["leaf".into(), "All sets".into(), "(search above)".into()]).unwrap());
    assert!(matches!(&doc.elements[n].kind, Kind::Icon { icon, .. } if icon == "leaf"));
    let choices = app.input_choices(ADD_ICON);
    let set = choices[0].1[1].clone();
    let doc = step(&mut app, "icon by set", |a| a.input_action(ADD_ICON, &[String::new(), set.clone(), "(search above)".into()]).unwrap());
    let Kind::Icon { icon, .. } = &doc.elements.last().unwrap().kind else { panic!("icon") };
    let set_id = &label42::icons::categories()[0].id;
    assert!(label42::icons::search("", Some(set_id)).iter().any(|i| &i.id == icon), "first icon of the set");
    let name = choices[1].1[5].clone();
    let doc = step(&mut app, "icon by name", |a| a.input_action(ADD_ICON, &[String::new(), "All sets".into(), name.clone()]).unwrap());
    assert!(matches!(doc.elements.last().unwrap().kind, Kind::Icon { .. }));
    assert!(app.input_action(ADD_ICON, &["zzzzqqq".into(), "All sets".into(), "(search above)".into()]).is_err());
    let icon = doc.elements.len() - 1;
    app.element = Some(icon);
    let doc = step(&mut app, "icon colour", |a| a.input_action(OUTLINE, &["#3a7d44".into()]).unwrap());
    assert_eq!(doc.elements[icon].style.stroke.as_ref().unwrap().color, "#3a7d44");

    // Fill: gradient, then a pattern.
    app.element = Some(star);
    let v = values(&app, FILL, &[(0, "Gradient"), (1, "#ff0000"), (2, "#0000ff"), (3, "45")]);
    let doc = step(&mut app, "gradient", |a| a.input_action(FILL, &v).unwrap());
    assert!(matches!(&doc.elements[star].style.fill, Some(Brush::Linear { stops, angle }) if stops[0].color == "#ff0000" && *angle == 45.0));
    let v = values(&app, FILL, &[(0, "Pattern"), (4, "Stripes"), (5, "2")]);
    let doc = step(&mut app, "pattern", |a| a.input_action(FILL, &v).unwrap());
    assert!(matches!(&doc.elements[star].style.fill, Some(Brush::Pattern { pattern: Pattern::Stripes, size, .. }) if *size == 2.0));
    assert!(app.input_action(FILL, &values(&app, FILL, &[(1, "red")])).is_err(), "colours are checked");

    // Outline: dotted double line.
    let v = values(&app, OUTLINE, &[(0, "Yes"), (1, "#222222"), (2, "0.5"), (3, "Dotted"), (5, "0.8")]);
    let doc = step(&mut app, "outline", |a| a.input_action(OUTLINE, &v).unwrap());
    let s = doc.elements[star].style.stroke.clone().unwrap();
    assert!(s.width == 0.5 && s.round && s.dash[0] == 0.0 && s.double == 0.8);

    // Opacity and blending.
    let doc = step(&mut app, "appearance", |a| a.input_action(LOOK, &["60".into(), "Multiply (like ink)".into()]).unwrap());
    assert_eq!(doc.elements[star].style.opacity, Some(0.6));
    assert_eq!(doc.elements[star].style.blend, Blend::Multiply);

    // Type: font, spacing, capitals, line height, curve.
    app.element = Some(text);
    assert!(app.input_choices(TYPE)[0].1.iter().any(|f| f == "Oswald"));
    let doc = step(&mut app, "type", |a| a.input_action(TYPE, &["Oswald".into(), "120".into(), "Yes".into(), "1.1".into(), "30".into()]).unwrap());
    let Kind::Text(t) = &doc.elements[text].kind else { panic!("text") };
    assert!(t.font == "oswald" && t.tracking == 120.0 && t.caps && t.line_height == Some(1.1) && t.arc == 30.0 && !t.wrap);
    let doc = step(&mut app, "text colour", |a| a.input_action(FILL, &values(a, FILL, &[(0, "Solid"), (1, "#5a1a2c")])).unwrap());
    assert!(matches!(&doc.elements[text].style.fill, Some(Brush::Solid { color }) if color == "#5a1a2c"));

    // Stacking order keeps the selection on the moved element.
    app.element = Some(star);
    let star_id = app.document().unwrap().elements[star].id.clone();
    let doc = step(&mut app, "to back", |a| a.action(BACK).unwrap());
    assert_eq!(doc.elements[0].id, star_id);
    assert_eq!(app.element, Some(0));
    assert!(app.action(BACK).is_err(), "already at the back");
    let doc = step(&mut app, "forward", |a| a.action(FORWARD).unwrap());
    assert_eq!(doc.elements[1].id, star_id);
    let doc = step(&mut app, "to front", |a| a.action(FRONT).unwrap());
    assert_eq!(doc.elements.last().unwrap().id, star_id);

    // Groups: Group With…, then dragging one drags both, then Ungroup.
    let star = app.element.unwrap();
    let other = crate::kind_title(&app.document().unwrap().elements[0]);
    assert!(app.input_choices(GROUP)[0].1.contains(&other));
    let doc = step(&mut app, "group", |a| a.input_action(GROUP, &[other.clone()]).unwrap());
    let gid = doc.elements[star].group.clone();
    assert!(!gid.is_empty() && doc.elements[0].group == gid);
    let (x0, y0) = (doc.elements[0].x, doc.elements[0].y);
    let (sx0, sy0) = (doc.elements[star].x, doc.elements[star].y);
    let start = center(&app, |h| *h == Hit::ElementBox(star));
    let scale = app.preview_scale();
    app.canvas_event(CanvasEvent::PointerDown(start)).unwrap();
    app.canvas_event(CanvasEvent::PointerMove(Point { x: start.x + 5.0 * scale, y: start.y })).unwrap();
    app.canvas_event(CanvasEvent::PointerUp(Point { x: start.x + 5.0 * scale, y: start.y })).unwrap();
    let (moved, lead) = (&app.document().unwrap().elements[0], &app.document().unwrap().elements[star]);
    assert!((moved.x - x0 - 5.0).abs() < 0.11, "group member dragged along: {x0} → {}", moved.x);
    assert!((moved.x - x0 - (lead.x - sx0)).abs() < 1e-6 && (moved.y - y0 - (lead.y - sy0)).abs() < 1e-6, "the group moves rigidly");
    app.action(UNDO).unwrap();
    assert_eq!(app.document().unwrap().elements[0].x, x0);
    let doc = step(&mut app, "ungroup", |a| a.action(UNGROUP).unwrap());
    assert!(doc.elements.iter().all(|e| e.group.is_empty()));

    // Ctrl/Shift-click adds to the selection; arrow keys move all of it.
    app.element = Some(star);
    app.also.clear();
    // A corner of the label: only the background layers are there, not the centred shapes.
    let regions = app.regions();
    let r = regions.iter().find(|r| r.hit == Hit::ElementBox(0)).unwrap().rect;
    let p = Point { x: r[0] + 2.0, y: r[1] + 2.0 };
    let Some(Hit::ElementBox(j)) = Canvas::find(&regions, p).map(|r| r.hit.clone()) else { panic!("an element at the corner") };
    assert_ne!(j, star);
    app.canvas_event(CanvasEvent::PointerDownModified { point: p, modifiers: 2 }).unwrap();
    app.canvas_event(CanvasEvent::PointerUp(p)).unwrap();
    assert_eq!(app.selection_ids().len(), 2);
    let (x, sx) = (app.document().unwrap().elements[j].x, app.document().unwrap().elements[star].x);
    app.canvas_event(CanvasEvent::Key { code: VK_RIGHT, modifiers: 0 }).unwrap();
    assert_eq!(app.document().unwrap().elements[j].x, ((x + 0.5) * 100.0).round() / 100.0);
    assert_eq!(app.document().unwrap().elements[star].x, ((sx + 0.5) * 100.0).round() / 100.0);
    let doc = step(&mut app, "group the selection", |a| a.action(GROUP).unwrap());
    assert!(!doc.elements[j].group.is_empty() && doc.elements[j].group == doc.elements[star].group);

    // A palette recolours and sets fonts in one step.
    let doc = step(&mut app, "palette", |a| a.input_action(PALETTE, &["Seaside".into(), "Yes".into()]).unwrap());
    let Kind::Text(t) = &doc.elements.iter().find(|e| matches!(e.kind, Kind::Text(_))).unwrap().kind else { panic!() };
    assert!(["oswald", "rubik"].contains(&t.font.as_str()));
    doc.validate().unwrap();
    assert!(app.report().unwrap().is_ok());
}

/// The roll gallery is worked out off the UI thread: right after a choice the host gets no cards and
/// `templates_pending`, the finished list follows, and a job for an older choice never replaces a newer one.
#[test]
fn roll_gallery_is_computed_in_the_background_for_the_latest_choice() {
    let mut app = Lbl::default();
    app.set_template_filter("target", 1);
    let brother = label42::printers::printers().iter().position(|p| p.id == "brother-ql800-300").unwrap();
    app.set_template_filter("printer", brother);
    assert!(app.templates_pending(), "the roll gallery starts in the background");
    assert!(app.templates().is_empty() && app.template_note().is_none(), "nothing half-done is shown");
    // Change the size before the first job ends: only the newest choice's cards arrive.
    app.set_template_filter("size", 1);
    let started = std::time::Instant::now();
    assert!(app.templates_pending());
    let asked = started.elapsed();
    app.finish_roll_gallery();
    let finished = started.elapsed();
    assert!(asked * 3 < finished, "asking ({asked:?}) returns long before the gallery is laid out ({finished:?})");
    let cards = app.templates();
    assert!(!cards.is_empty());
    assert!(cards.iter().all(|c| c.detail == "Label printer · 62 × 100 mm"), "{:?}", cards.iter().map(|c| &c.detail).collect::<Vec<_>>());
    app.set_template_filter("size", 0);
    app.finish_roll_gallery();
    assert!(app.templates().iter().all(|c| c.detail == "Label printer · 62 × 29 mm"));
    // A card opens even when asked before its gallery is ready (laid out on demand).
    let id = app.templates()[0].id.clone();
    app.set_template_filter("size", 1);
    app.new_from_template(&id).unwrap();
    assert_eq!((app.document().unwrap().label.width, app.document().unwrap().label.height), (62.0, 100.0));
}

/// The New tab's choices are kept between launches, as the Mac keeps LBL42.home.target/shelf/printer/size.
#[test]
fn start_window_choices_are_kept_between_launches() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("LBL42").join("home.json");
    let mut app = Lbl::default();
    app.remember_start(Some(path.clone()));
    assert_eq!(app.template_filters().iter().map(|f| f.selected).collect::<Vec<_>>(), [0, 0], "defaults on the first launch");
    let zebra = label42::printers::printers().iter().position(|p| p.id == "zebra-zd421-203").unwrap();
    app.set_template_filter("shelf", 2);
    app.set_template_filter("target", 1);
    app.set_template_filter("printer", zebra);
    app.set_template_filter("size", 2);
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["target"], "roll");
    assert_eq!(saved["shelf"], "pro");
    assert_eq!(saved["printer"], "zebra-zd421-203");
    let chosen = app.template_filters();
    let mut next = Lbl::default();
    next.remember_start(Some(path.clone()));
    assert_eq!(next.template_filters(), chosen, "the next launch shows the same choices");
    // A damaged file starts from the defaults.
    std::fs::write(&path, "not json").unwrap();
    let mut damaged = Lbl::default();
    damaged.remember_start(Some(path));
    assert_eq!(damaged.template_filters().iter().map(|f| f.selected).collect::<Vec<_>>(), [0, 0]);
}
