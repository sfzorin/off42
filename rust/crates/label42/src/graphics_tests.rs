//! The graphics editor model: colours, gradients, patterns, lines, transparency, shapes, pen paths, icons, fonts,
//! curved text, clipping, bleed and printing colour on black-only printers.
use crate::batch;
use crate::design::*;
use crate::output;
use crate::render::{self, ProblemKind};

fn el(id: &str, x: f64, y: f64, w: f64, h: f64, kind: Kind) -> Element {
    Element::new(id, x, y, w, h, kind)
}

fn styled(mut e: Element, style: Style) -> Element {
    e.style = style;
    e
}

fn text(content: &str, size: f64) -> Text {
    Text { content: content.into(), size, min_size: 4.0, align: Align::Center, valign: VAlign::Middle, ..Text::default() }
}

fn stops(colors: &[(f64, &str)]) -> Vec<Stop> {
    colors.iter().map(|(o, c)| Stop { offset: *o, color: (*c).into() }).collect()
}

/// A jam-jar label drawn only with the editor's tools (the showcase design).
fn jam() -> LabelDocument {
    crate::fonts::load_from_disk("inter");
    let mut doc = LabelDocument::new(60.0, 60.0);
    doc.label.shape = crate::Shape::Round;
    doc.label.bleed = 1.0;
    doc.elements = vec![
        styled(
            el("badge", 1.0, 1.0, 58.0, 58.0, Kind::Scallop { bumps: 24, depth: 0.06 }),
            Style { fill: Some(Brush::Radial { stops: stops(&[(0.0, "#fff4ec"), (1.0, "#f3c6d1")]) }), ..Style::default() },
        ),
        styled(
            el("ring", 6.0, 6.0, 48.0, 48.0, Kind::Ellipse { stroke: 0.3, fill: false }),
            Style {
                stroke: Some(Stroke { color: "#c81d4e".into(), width: 0.4, dash: vec![1.2, 0.8], round: true, double: 0.8 }),
                fill: Some(Brush::None),
                ..Style::default()
            },
        ),
        styled(
            el("dots", 18.0, 40.0, 24.0, 8.0, Kind::Rect { stroke: 0.0, fill: true, radius: 4.0 }),
            Style {
                fill: Some(Brush::Pattern { pattern: Pattern::Dots, color: "#c81d4e".into(), background: Some("#ffffff".into()), size: 1.6, angle: 0.0 }),
                opacity: Some(0.8),
                blend: Blend::Multiply,
                ..Style::default()
            },
        ),
        styled(
            el("berry", 24.0, 9.0, 11.0, 11.0, Kind::Path { d: "M12 4 C17 4 21 8 20 13 C19 19 14 22 12 22 C10 22 5 19 4 13 C3 8 7 4 12 4 Z".into(), view: [24.0, 24.0] }),
            Style { fill: Some(Brush::Linear { stops: stops(&[(0.0, "#e8345f"), (0.6, "#c81d4e"), (1.0, "#8e1236")]), angle: 90.0 }), ..Style::default() },
        ),
        styled(el("leaf", 35.0, 13.0, 6.0, 6.0, Kind::Icon { icon: "leaf".into(), weight: 2.0 }), Style { stroke: Some(Stroke { color: "#3a7d44".into(), ..Stroke::default() }), ..Style::default() }),
        styled(
            el("arc", 6.0, 3.5, 48.0, 20.0, Kind::Text(Text { arc: 21.0, caps: true, tracking: 120.0, bold: true, font: "inter".into(), ..text("Урожай 2026", 8.0) })),
            Style { fill: Some(Brush::solid("#5a1a2c")), ..Style::default() },
        ),
        styled(
            el("name", 8.0, 23.0, 44.0, 12.0, Kind::Text(text("Клубничное", 14.0))),
            Style { fill: Some(Brush::solid("#c81d4e")), ..Style::default() },
        ),
        el("star", 44.0, 40.0, 9.0, 9.0, Kind::Star { points: 12, inner: 0.75 }),
        el("tag", 4.0, 26.0, 4.0, 3.0, Kind::Tag { notch: 1.0, hole: 0.0 }),
        el("hex", 52.0, 26.0, 4.0, 4.0, Kind::Polygon { sides: 6 }),
    ];
    doc.elements[9].rotation = 15.0;
    // The dotted band sits inside the scalloped badge.
    doc.elements[2].clip = "badge".into();
    doc
}

#[test]
fn a_designed_label_round_trips_validates_and_has_no_problems() {
    let doc = jam();
    doc.validate().unwrap();
    let json = doc.to_json();
    let back = LabelDocument::from_json(&json).unwrap();
    assert_eq!(back, doc, "every graphics field survives JSON");
    let report = batch::check(&doc).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    // Classic documents (version 1, quarter-turn integers, no styles) still read and keep their look.
    let old = r#"{"version":1,"label":{"width":50,"height":30},"elements":[{"id":"a","x":5,"y":5,"width":20,"height":10,"rotation":90,"type":"rect","stroke":0.3}]}"#;
    let old = LabelDocument::from_json(old).unwrap();
    assert_eq!(old.elements[0].rotation, 90.0);
    assert!(output::label_svg(&old, 0).unwrap().contains("stroke=\"#000000\" stroke-width=\"0.300\""));
}

#[test]
fn svg_pdf_and_pixels_carry_the_graphics() {
    let doc = jam();
    let svg = output::label_svg(&doc, 0).unwrap();
    for needle in ["radialGradient", "linearGradient", "stroke-dasharray=\"1.200 0.800\"", "mix-blend-mode:multiply", "opacity=\"0.800\"", "fill=\"#c81d4e\"", "stroke-linecap=\"round\""] {
        assert!(svg.contains(needle), "SVG lacks {needle}");
    }
    let pdf = output::label_pdf(&doc, 0).unwrap();
    let parsed = lopdf::Document::load_mem(&pdf).unwrap();
    let shadings = parsed.objects.values().filter(|o| o.as_dict().is_ok_and(|d| d.get(b"ShadingType").is_ok())).count();
    let multiply = pdf.windows(12).any(|w| w == b"/BM/Multiply" || w.starts_with(b"/BM /Multiply"));
    assert_eq!(shadings, 2, "radial and linear gradients are PDF shadings");
    assert!(multiply, "multiply blending reaches the PDF");

    // A red square prints red; a half-transparent black one prints mid grey.
    let mut doc = LabelDocument::new(20.0, 10.0);
    doc.elements.push(styled(el("r", 0.0, 0.0, 10.0, 10.0, Kind::Rect { stroke: 0.0, fill: true, radius: 0.0 }), Style { fill: Some(Brush::solid("#ff0000")), ..Style::default() }));
    doc.elements.push(styled(el("g", 10.0, 0.0, 10.0, 10.0, Kind::Rect { stroke: 0.0, fill: true, radius: 0.0 }), Style { opacity: Some(0.5), ..Style::default() }));
    let png = output::label_png(&doc, 0, 100.0).unwrap();
    let decoder = png::Decoder::new(std::io::Cursor::new(png));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let px = |x: u32, y: u32| {
        let i = ((y * info.width + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2]]
    };
    assert_eq!(px(info.width / 4, info.height / 2), [255, 0, 0]);
    let grey = px(info.width * 3 / 4, info.height / 2);
    assert!((120..=135).contains(&grey[0]), "{grey:?}");
}

#[test]
fn curved_text_stays_in_its_box_both_ways() {
    for arc in [18.0, -18.0, 400.0] {
        let mut doc = LabelDocument::new(50.0, 30.0);
        doc.elements.push(el("t", 5.0, 5.0, 40.0, 20.0, Kind::Text(Text { arc, ..text("Домашние заготовки", 9.0) })));
        let (picture, issues) = render::picture(&doc, &render::Values { headers: &[], row: None, serial: "" });
        assert!(issues.is_empty(), "{arc}: {issues:?}");
        let render::Draw::Path { segs, .. } = &picture.groups[0].items[0] else { panic!() };
        let (x, y, w, h) = crate::geometry::extent(segs).unwrap();
        assert!(x >= -0.01 && y >= -0.01 && x + w <= 40.01 && y + h <= 20.01, "{arc}: {x} {y} {w} {h}");
        if arc.abs() < 100.0 {
            assert!(h > 4.0, "{arc}: the line bends ({h} mm tall)");
        }
    }
    // Text far too long for a small arc is reported, not silently cut.
    let mut doc = LabelDocument::new(30.0, 20.0);
    doc.elements.push(el("t", 0.0, 0.0, 30.0, 20.0, Kind::Text(Text { arc: 5.0, min_size: 8.0, ..text(&"длинная надпись ".repeat(6), 12.0) })));
    let report = batch::check(&doc).unwrap();
    assert!(report.problems.iter().any(|p| p.kind == ProblemKind::TextOverflow));
}

#[test]
fn text_must_keep_clear_of_pictures_and_codes() {
    let mut doc = LabelDocument::new(60.0, 30.0);
    doc.elements.push(el("icon", 2.0, 2.0, 12.0, 12.0, Kind::Icon { icon: "jar".into(), weight: 2.0 }));
    doc.elements.push(el("t", 6.0, 4.0, 40.0, 8.0, Kind::Text(Text { align: Align::Left, ..text("Мёд липовый", 12.0) })));
    let problems = batch::check(&doc).unwrap().problems;
    assert!(problems.iter().any(|p| p.kind == ProblemKind::Overlap && p.element == "t"), "{problems:?}");
    doc.elements[1].x = 16.0;
    assert!(batch::check(&doc).unwrap().problems.is_empty());
    // A background picture filling the label does not count; a light code does.
    doc.elements.push(el("bg", 0.0, 0.0, 60.0, 30.0, Kind::Icon { icon: "sun".into(), weight: 0.5 }));
    doc.elements.push(styled(
        el("qr", 44.0, 14.0, 14.0, 14.0, Kind::Code(Code { format: crate::Format::Qr, content: "x".into(), caption: false })),
        Style { fill: Some(Brush::solid("#f3c6d1")), ..Style::default() },
    ));
    let problems = batch::check(&doc).unwrap().problems;
    assert_eq!(problems.iter().map(|p| p.kind).collect::<Vec<_>>(), vec![ProblemKind::LowContrast], "{problems:?}");
}

#[test]
fn invalid_graphics_are_refused() {
    let base = jam();
    let refuse = |change: &dyn Fn(&mut LabelDocument), what: &str| {
        let mut d = base.clone();
        change(&mut d);
        assert!(d.validate().is_err(), "{what} should be refused");
    };
    refuse(&|d| d.elements[6].style.fill = Some(Brush::solid("red")), "a colour name");
    refuse(&|d| d.elements[3].style.fill = Some(Brush::Linear { stops: stops(&[(0.8, "#000000"), (0.2, "#ffffff")]), angle: 0.0 }), "stops out of order");
    refuse(&|d| d.elements[3].style.fill = Some(Brush::Radial { stops: stops(&[(0.0, "#000000")]) }), "one stop");
    refuse(&|d| d.elements[6].clip = "name".into(), "clipping by itself");
    refuse(&|d| d.elements[6].clip = "leaf".into(), "clipping by an icon");
    refuse(&|d| d.elements[4].kind = Kind::Icon { icon: "nope".into(), weight: 2.0 }, "an unknown icon");
    refuse(&|d| d.elements[6].kind = Kind::Text(Text { font: "comic".into(), ..text("x", 9.0) }), "an unknown font");
    refuse(&|d| d.elements[6].kind = Kind::Text(Text { arc: 1.0, ..text("x", 9.0) }), "a tiny arc");
    refuse(&|d| d.elements[3].kind = Kind::Path { d: "Q 1".into(), view: [24.0, 24.0] }, "broken path data");
    refuse(&|d| d.elements[1].style.stroke = Some(Stroke { dash: vec![1.0; 9], ..Stroke::default() }), "too many dashes");
    refuse(&|d| d.elements[1].style.opacity = Some(1.5), "opacity over 100 %");
    refuse(&|d| d.label.bleed = 5.0, "a 5 mm bleed");
    refuse(&|d| d.elements[7].kind = Kind::Star { points: 2, inner: 0.5 }, "a two-point star");
}

#[test]
fn bleed_reaches_sheets_but_not_previews() {
    let mut doc = LabelDocument::new(63.5, 38.1);
    doc.label.bleed = 1.0;
    doc.output.stock = "custom".into();
    doc.elements.push(styled(el("bg", -1.0, -1.0, 65.5, 40.1, Kind::Rect { stroke: 0.0, fill: true, radius: 0.0 }), Style { fill: Some(Brush::solid("#f1e2c4")), ..Style::default() }));
    assert!(batch::check(&doc).unwrap().problems.is_empty(), "a background past the edge is not a problem");
    let pdf = lopdf::Document::load_mem(&output::sheet_pdf(&doc, false).unwrap()).unwrap();
    let bbox = pdf
        .objects
        .values()
        .filter_map(|o| o.as_stream().ok())
        .find_map(|s| s.dict.get(b"BBox").ok().and_then(|b| b.as_array().ok()).cloned())
        .unwrap();
    assert_eq!(bbox[0].as_float().unwrap(), -1.0, "the sheet form reaches 1 mm past the label");
    let preview = output::label_svg(&doc, 0).unwrap();
    assert!(preview.contains("<clipPath id=\"label\"><path d=\"M0.000 0.000"), "the preview cuts at the edge");
}

#[test]
fn colour_shades_survive_a_black_only_printer_when_dithered() {
    let mut doc = LabelDocument::new(20.0, 20.0);
    doc.elements.push(styled(el("tint", 0.0, 0.0, 20.0, 20.0, Kind::Rect { stroke: 0.0, fill: true, radius: 0.0 }), Style { fill: Some(Brush::solid("#bbbbbb")), ..Style::default() }));
    let printer = crate::printers::find("zebra-zd421-203").unwrap();
    let (wd, hd) = printer.dots(20.0, 20.0);
    let picture = output_picture(&doc);
    let count = |dither: bool| -> u32 { output::raster(&picture, printer, wd, hd, dither).unwrap().data.iter().map(|b| b.count_ones()).sum() };
    let total = (wd * hd) as f64;
    assert_eq!(count(false), 0, "a light tint vanishes with a plain cut-off");
    let share = f64::from(count(true)) / total;
    assert!((0.2..0.35).contains(&share), "about a quarter of the dots print: {share}");
}

fn output_picture(doc: &LabelDocument) -> render::Picture {
    render::picture(doc, &render::Values { headers: &[], row: None, serial: "" }).0
}

#[test]
fn api_lists_fonts_palettes_and_icons() {
    let fonts: serde_json::Value = serde_json::from_str(&crate::api::call("fonts", "{}").unwrap()).unwrap();
    assert!(fonts.as_array().unwrap().iter().any(|f| f["id"] == "inter" && f["bold"] == true));
    let palettes: serde_json::Value = serde_json::from_str(&crate::api::call("palettes", "{}").unwrap()).unwrap();
    assert!(palettes.as_array().unwrap().len() >= 10);
    let icons: serde_json::Value = serde_json::from_str(&crate::api::call("icons", r#"{"query":"заморозка","lang":"ru"}"#).unwrap()).unwrap();
    assert_eq!(icons[0]["id"], "snowflake");
    assert_eq!(icons[0]["name"], "Снежинка");
    let svg: String = serde_json::from_str(&crate::api::call("iconSvg", r##"{"id":"jar","color":"#c81d4e"}"##).unwrap()).unwrap();
    assert!(svg.contains("stroke=\"#c81d4e\""));
}

/// `LBL42_DUMP=/dir cargo test -p label42 dump_showcase -- --ignored` writes the designed label as PNG for a look.
#[test]
#[ignore]
fn dump_showcase() {
    let dir = std::env::var("LBL42_DUMP").expect("LBL42_DUMP");
    std::fs::write(format!("{dir}/jam.png"), output::label_png(&jam(), 0, 600.0).unwrap()).unwrap();
}
