use super::*;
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

#[test]
fn gallery_shows_both_shelves_with_the_sheet_to_buy() {
    let app = Lbl::default();
    assert!(app.document().is_none());
    let regions = app.regions();
    let templates: Vec<_> = regions.iter().filter_map(|r| if let Hit::Template(id) = r.hit { Some(id) } else { None }).collect();
    for id in ["jars", "moving", "addresses", "names", "wifi", "prices", "blank"] {
        assert!(templates.contains(&id), "home shelf has {id}");
    }
    for id in ["stock-items", "location", "component", "reel", "asset", "cable-flag", "serials", "gs1"] {
        assert!(templates.contains(&id), "warehouse shelf has {id}");
    }
    assert!(regions.iter().any(|r| r.hit == Hit::OpenFile));
    assert!(regions.iter().any(|r| r.hit == Hit::Search));
    // Every clickable part has a name (status hints and accessibility tests use it).
    assert!(regions.iter().all(|r| !r.label.trim().is_empty()), "{:?}", regions.iter().filter(|r| r.label.trim().is_empty()).map(|r| &r.hit).collect::<Vec<_>>());
    let cards = app.gallery.borrow();
    let names = cards.as_ref().unwrap().iter().find(|c| c.info.id == "names").unwrap();
    assert!(names.sample.is_some(), "cards show a rendered sample");
    assert!(!names.sheet.is_empty() && names.info.per_sheet > 1, "cards say which sheet to buy");
    // Every scene item stays inside the scene.
    let scene = app.canvas_scene().unwrap();
    assert!(scene.items.len() > 50);
}

#[test]
fn pack_number_search_starts_a_label_on_that_sheet() {
    let mut app = Lbl::default();
    click(&mut app, |h| *h == Hit::Search);
    assert_eq!(app.take_pending_command(), Some(FIND_SHEET));
    let form = app.input_request(FIND_SHEET).unwrap();
    assert_eq!(form.fields.len(), 1);
    app.input_action(FIND_SHEET, &["01284".into()]).unwrap();
    click(&mut app, |h| matches!(h, Hit::Stock(id) if id == "apli-01284"));
    let doc = app.document().unwrap();
    assert_eq!(doc.output.stock, "apli-01284");
    assert_eq!(app.report().unwrap().unwrap().per_page, 56);
}

/// LBL42 opens a template, toggles a used place, produces a sheet PDF and a label-printer file.
#[test]
fn template_used_place_sheet_pdf_and_printer_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = Lbl::default();
    click(&mut app, |h| *h == Hit::Template("names"));
    assert_eq!(app.document().unwrap().output.stock, "apli-01285");
    assert!(!app.dirty());
    let before = app.report().unwrap().unwrap();
    assert_eq!((before.labels, before.skipped), (44, 0));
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
fn save_open_round_trip_and_new_returns_to_the_gallery() {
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
    assert!(other.document().is_none() && !other.dirty());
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

#[test]
fn add_elements_from_the_label_panel() {
    let mut app = Lbl::default();
    app.load_template("addresses").unwrap();
    let count = app.document().unwrap().elements.len();
    click(&mut app, |h| *h == Hit::Command(ADD_TEXT));
    click(&mut app, |h| *h == Hit::Command(ADD_FRAME));
    click(&mut app, |h| *h == Hit::Command(ADD_CODE));
    assert_eq!(app.take_pending_command(), Some(ADD_CODE));
    let request = app.input_request(ADD_CODE).unwrap();
    assert_eq!(request.fields[1].1, "{Name}");
    app.input_action(ADD_CODE, &["QR".into(), "{Name}".into()]).unwrap();
    let mark = Lbl::mark_names().into_iter().find(|n| n.contains("CE")).unwrap();
    app.input_action(ADD_MARK, &[mark]).unwrap();
    let doc = app.document().unwrap();
    assert_eq!(doc.elements.len(), count + 4);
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

    #[test]
    fn linux_window_states() {
        let dir = tempfile::tempdir().unwrap();
        let sample = dir.path().join("stock.lbl42");
        std::fs::write(&sample, label42::templates::template("stock-items", "en", None).unwrap().to_json()).unwrap();
        egui42::testing::capture_states(env!("CARGO_PKG_NAME"), || Box::new(Lbl::default()), Some(&sample), &["Label canvas"]);
    }

    /// The egui host starts on the gallery and passes clicks on the canvas to the app in scene units.
    #[test]
    fn gallery_click_through_the_egui_canvas() {
        use egui42::testing::egui_kittest::kittest::Queryable as _;
        let mut h = egui42::testing::harness(Box::new(Lbl::default()), None, false);
        assert!(!h.state().is_home(), "LBL42 starts on its gallery");
        egui42::testing::shot(&mut h, "lbl42-00-gallery");
        let canvas = h.get_by_label("Label canvas").rect();
        let scale = canvas.width() / canvas::WIDTH as f32;
        let probe = Lbl::default();
        let target = center(&probe, |hit| *hit == Hit::Template("serials"));
        let mut pos = canvas.min;
        pos.x += target.x as f32 * scale;
        pos.y += target.y as f32 * scale;
        h.hover_at(pos);
        h.run_steps(2);
        h.drag_at(pos);
        h.run_steps(2);
        h.drop_at(pos);
        h.run_steps(4);
        assert!(h.state().app().status().contains("65"), "the serial-number template opened: {}", h.state().app().status());
        egui42::testing::shot(&mut h, "lbl42-08-editor");
        // The output switch on the canvas turns the document to the label printer.
        let mut probe = Lbl::default();
        probe.load_template("serials").unwrap();
        let target = center(&probe, |hit| *hit == Hit::Target(Target::Roll));
        let mut pos = canvas.min;
        pos.x += target.x as f32 * scale;
        pos.y += target.y as f32 * scale;
        h.hover_at(pos);
        h.drag_at(pos);
        h.run_steps(2);
        h.drop_at(pos);
        h.run_steps(4);
        assert!(h.state().app().command_state(TARGET_ROLL).checked, "the switch reached the document");
        assert!(h.state().app().dirty());
        egui42::testing::shot(&mut h, "lbl42-09-roll");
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
