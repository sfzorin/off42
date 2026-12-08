//! Pictures and shapes anchored outside the body text (table cells, headers, footers and notes): Word, OpenDocument
//! and RTF keep them, and the print layout draws them.
use super::extras::{Anchor, AnchorFrom, AnchoredPicture, ArrowSize, Arrowhead, Crop, Gradient, LineDash, Shape, ShapeKind, Wrap};
use super::*;

const RTF: &str = r"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}}{\header \pard Header line\par}\pard Body text\par\trowd\cellx4000\cellx8000\pard\intbl Cell one\cell\pard\intbl Cell two\cell\row\pard End\par}";

fn png() -> Vec<u8> {
    let picture = image::RgbaImage::from_pixel(40, 30, image::Rgba([200, 30, 30, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn text(p: &Paragraph) -> String {
    p.runs.iter().map(|r| r.text.as_str()).collect()
}

fn cells(s: &State) -> Vec<&Paragraph> {
    s.blocks
        .iter()
        .flat_map(|b| match b {
            Block::Table(t) => t.rows.iter().flatten().flat_map(|c| c.paragraphs.iter()).collect(),
            _ => vec![],
        })
        .collect()
}

fn anchor(x: i32, y: i32, from: AnchorFrom, wrap: Wrap) -> Anchor {
    Anchor { x_twips: x, y_twips: y, x_from: from, y_from: from, wrap }
}

/// A document with drawings in its header, both table cells and (with `note`) a footnote.
fn sample(note: bool) -> State {
    let mut s = RichDocument::decode(RTF.as_bytes(), Format::Rtf).unwrap().state().clone();
    let mut next = || {
        let id = s.next_id;
        s.next_id += 1;
        id
    };
    let ids: Vec<u64> = (0..12).map(|_| next()).collect();
    let header = s.sections[0].header[0].id;
    let cell = cells(&s).iter().map(|p| p.id).collect::<Vec<_>>();
    let body = s.blocks.iter().find_map(|b| if let Block::Paragraph(p) = b { Some(p.clone()) } else { None }).unwrap();
    let data = png();
    s.layout.anchored_pictures.push(AnchoredPicture {
        anchor: header,
        image: Image { id: ids[0], mime: "image/png".into(), data: data.clone(), width_twips: 1440, height_twips: 720, alt: String::new() },
        position: anchor(720, 360, AnchorFrom::Page, Wrap::InFront),
        // An eighth: RTF keeps crops in 1/65536ths.
        crop: Crop { left: 12_500, ..Crop::default() },
    });
    s.layout.shapes.push(Shape {
        id: ids[1],
        anchor: header,
        kind: ShapeKind::Rectangle,
        position: anchor(4000, 0, AnchorFrom::Paragraph, Wrap::InFront),
        width_twips: 1200,
        height_twips: 400,
        fill: Some(0xFF0000),
        gradient: Some(Gradient { to: 0x0000FF, angle: 90 }),
        stroke: Some(0x008000),
        stroke_twips: 40,
        dash: LineDash::Dash,
        ..Shape::default()
    });
    let mut boxed = body.clone();
    boxed.id = ids[2];
    boxed.runs.truncate(1);
    boxed.runs[0].text = "Boxed".into();
    boxed.runs[0].style.bold = true;
    s.layout.shapes.push(Shape {
        id: ids[3],
        anchor: cell[0],
        kind: ShapeKind::TextBox,
        position: anchor(100, 60, AnchorFrom::Paragraph, Wrap::InFront),
        width_twips: 2000,
        height_twips: 800,
        fill: Some(0xFFFFCC),
        stroke: Some(0),
        stroke_twips: 20,
        paragraphs: vec![boxed],
        ..Shape::default()
    });
    s.layout.anchored_pictures.push(AnchoredPicture {
        anchor: cell[1],
        image: Image { id: ids[4], mime: "image/png".into(), data, width_twips: 720, height_twips: 540, alt: String::new() },
        position: anchor(0, 0, AnchorFrom::Paragraph, Wrap::InFront),
        crop: Crop::default(),
    });
    s.layout.shapes.push(Shape {
        id: ids[5],
        anchor: cell[1],
        kind: ShapeKind::Line,
        position: anchor(800, 100, AnchorFrom::Paragraph, Wrap::InFront),
        width_twips: 1000,
        height_twips: 400,
        stroke: Some(0x0000FF),
        stroke_twips: 20,
        flip: true,
        dash: LineDash::Dot,
        tail: Arrowhead::Triangle,
        ..Shape::default()
    });
    if note {
        let mut paragraph = body.clone();
        paragraph.id = ids[6];
        paragraph.runs.truncate(1);
        paragraph.runs[0].text = "Note text".into();
        s.footnotes.push(Footnote { id: ids[7], at: Position { paragraph: body.id, offset: 4 }, paragraphs: vec![paragraph], endnote: false, citation: None });
        s.layout.shapes.push(Shape {
            id: ids[8],
            anchor: ids[6],
            kind: ShapeKind::Ellipse,
            position: anchor(200, 0, AnchorFrom::Paragraph, Wrap::InFront),
            width_twips: 400,
            height_twips: 400,
            fill: Some(0x00FF00),
            stroke: Some(0),
            stroke_twips: 20,
            ..Shape::default()
        });
    }
    s
}

/// Where each drawing is anchored (by the text of its paragraph) and what it is, in a stable order.
fn summary(s: &State) -> Vec<String> {
    let mut places: std::collections::HashMap<u64, String> = Default::default();
    for p in s.sections.iter().flat_map(|sec| sec.header.iter().chain(&sec.footer)) {
        places.insert(p.id, format!("header {}", text(p)));
    }
    for p in cells(s) {
        places.insert(p.id, format!("cell {}", text(p)));
    }
    for p in s.footnotes.iter().flat_map(|n| &n.paragraphs) {
        places.insert(p.id, format!("note {}", text(p).trim()));
    }
    let place = |id: u64| places.get(&id).cloned().unwrap_or_else(|| format!("elsewhere {id}"));
    let mut out: Vec<String> = s
        .layout
        .anchored_pictures
        .iter()
        .map(|p| {
            format!(
                "{} picture {:?} {}x{} {:?} {} bytes",
                place(p.anchor),
                p.position,
                p.image.width_twips,
                p.image.height_twips,
                p.crop,
                p.image.data.len()
            )
        })
        .chain(s.layout.shapes.iter().map(|sh| {
            let paragraphs: Vec<_> = sh.paragraphs.iter().map(|p| p.runs.iter().map(|r| (r.text.clone(), r.style.bold)).collect::<Vec<_>>()).collect();
            format!(
                "{} {:?} {:?} {}x{} fill {:?} {:?} stroke {:?} {} {:?} {:?}/{:?} flip {} {:?}",
                place(sh.anchor),
                sh.kind,
                sh.position,
                sh.width_twips,
                sh.height_twips,
                sh.fill,
                sh.gradient,
                sh.stroke,
                sh.stroke_twips,
                sh.dash,
                sh.head,
                sh.tail,
                sh.flip,
                paragraphs
            )
        }))
        .collect();
    out.sort();
    out
}

fn reopen(s: &State, format: Format) -> State {
    let bytes = RichDocument::export_snapshot(s.clone(), format).unwrap_or_else(|e| panic!("{format:?}: {e:?}"));
    RichDocument::decode(&bytes, format).unwrap_or_else(|e| panic!("{format:?}: {e:?}")).state().clone()
}

#[test]
fn drawings_in_cells_headers_and_notes_survive_word_and_opendocument() {
    let s = sample(true);
    let expected = summary(&s);
    assert_eq!(expected.len(), 6, "{expected:#?}");
    assert!(expected.iter().all(|line| !line.starts_with("elsewhere")), "{expected:#?}");
    for format in [Format::Docx, Format::Odt] {
        let again = reopen(&s, format);
        assert_eq!(summary(&again), expected, "{format:?}");
        // The pictures keep their data, and saving again gives the same drawings.
        let data: Vec<_> = again.layout.anchored_pictures.iter().map(|p| p.image.data.clone()).collect();
        assert!(data.iter().all(|d| *d == png()), "{format:?}");
        assert_eq!(summary(&reopen(&again, format)), expected, "{format:?} again");
    }
    // Word and OpenDocument convert into each other.
    assert_eq!(summary(&reopen(&reopen(&s, Format::Odt), Format::Docx)), expected, "ODT to DOCX");
    assert_eq!(summary(&reopen(&reopen(&s, Format::Docx), Format::Odt)), expected, "DOCX to ODT");
}

#[test]
fn drawings_in_cells_and_headers_survive_rtf() {
    // The header's and the cells' drawings are kept (drawings in notes: `drawings_in_notes_survive_rtf`).
    let s = sample(false);
    let expected = summary(&s);
    assert_eq!(expected.len(), 5, "{expected:#?}");
    let again = reopen(&s, Format::Rtf);
    assert_eq!(summary(&again), expected);
    assert_eq!(summary(&reopen(&again, Format::Docx)), expected, "RTF to DOCX");
    assert_eq!(summary(&reopen(&reopen(&s, Format::Docx), Format::Rtf)), expected, "DOCX to RTF");
}

#[test]
fn print_layout_draws_drawings_of_cells_headers_and_notes() {
    use pdf::layout::Item;
    let s = sample(true);
    let page = &s.sections[0].page;
    let (left, top) = (f64::from(page.margin_left) / 20.0, f64::from(page.margin_top) / 20.0);
    let layout = pdf::state_layout(&s).unwrap();
    assert_eq!(layout.pages.len(), 1);
    let items = &layout.pages[0].items;
    let pictures: Vec<(f64, f64, f64, f64)> =
        items.iter().filter_map(|i| if let Item::Picture { x, y, w, h, .. } = i { Some((*x, *y, *w, *h)) } else { None }).collect();
    let near = |a: f64, b: f64| (a - b).abs() < 1.5;
    let text_at = |needle: &str| {
        items.iter().find_map(|i| match i {
            Item::Text { x, y, text, .. } if text.contains(needle) => Some((*x, *y)),
            _ => None,
        })
    };
    // The header's picture at 36 x 18 points from the page's corner, 72 x 36 points.
    assert!(pictures.iter().any(|p| near(p.0, 36.0 - left) && near(p.1, 18.0 - top) && near(p.2, 72.0) && near(p.3, 36.0)), "{pictures:?}");
    // The header's rectangle 200 points right of the header paragraph, above the text area.
    assert!(pictures.iter().any(|p| near(p.0, 200.0) && p.1 < 0.0 && near(p.2, 62.0)), "{pictures:?}");
    // The second cell's picture at its paragraph's top-left corner (36 x 27 points), beside "Cell two".
    let cell_words: Vec<(f64, f64)> = items
        .iter()
        .filter_map(|i| match i {
            Item::Text { x, y, text, .. } if text.contains("Cell") => Some((*x, *y)),
            _ => None,
        })
        .collect();
    let (cell_x, cell_y) = cell_words.iter().copied().fold((f64::MIN, 0.0), |a, b| if b.0 > a.0 { b } else { a });
    assert!(pictures.iter().any(|p| near(p.2, 36.0) && near(p.3, 27.0) && (p.0 - cell_x).abs() < 3.0 && (p.1 - cell_y).abs() < 15.0), "{pictures:?} {cell_x} {cell_y}");
    // The text box of the first cell: its frame and its text, inside the box.
    let (box_x, box_y) = text_at("Boxed").expect("text box text");
    let (one_x, one_y) = cell_words.iter().copied().fold((f64::MAX, 0.0), |a, b| if b.0 < a.0 { b } else { a });
    assert!(box_x > one_x + 5.0 && box_x < one_x + 20.0 && box_y > one_y, "{box_x},{box_y} vs {one_x},{one_y}");
    assert!(pictures.iter().any(|p| near(p.2, 101.0) && p.0 < box_x && p.1 < box_y), "{pictures:?}");
    // The footnote's ellipse, at the foot of the page by the note's text.
    let (_, note_y) = text_at("Note").expect("note text");
    assert!(pictures.iter().any(|p| near(p.2, 21.0) && (p.1 - note_y).abs() < 15.0), "{pictures:?} {note_y}");
}

/// A document whose body paragraph anchors a text box; `inner` drawings are anchored to the text box's paragraph.
fn boxed_drawings() -> State {
    let mut s = RichDocument::decode(br"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}}\pard Body text\par}", Format::Rtf).unwrap().state().clone();
    let body = s.blocks.iter().find_map(|b| if let Block::Paragraph(p) = b { Some(p.clone()) } else { None }).unwrap();
    let ids: Vec<u64> = (0..6).map(|k| s.next_id + k).collect();
    s.next_id += 6;
    let mut inside = body.clone();
    inside.id = ids[0];
    inside.runs.truncate(1);
    inside.runs[0].text = "In the box".into();
    s.layout.shapes.push(Shape {
        id: ids[1],
        anchor: body.id,
        kind: ShapeKind::TextBox,
        position: anchor(0, 0, AnchorFrom::Paragraph, Wrap::Square),
        width_twips: 4000,
        height_twips: 2000,
        fill: Some(0xFFFFCC),
        stroke: Some(0),
        stroke_twips: 20,
        paragraphs: vec![inside],
        ..Shape::default()
    });
    s.layout.shapes.push(Shape {
        id: ids[2],
        anchor: ids[0],
        kind: ShapeKind::Ellipse,
        position: anchor(200, 100, AnchorFrom::Paragraph, Wrap::InFront),
        width_twips: 600,
        height_twips: 400,
        fill: Some(0x00FF00),
        stroke: Some(0),
        stroke_twips: 20,
        ..Shape::default()
    });
    s.layout.anchored_pictures.push(AnchoredPicture {
        anchor: ids[0],
        image: Image { id: ids[3], mime: "image/png".into(), data: png(), width_twips: 720, height_twips: 540, alt: String::new() },
        position: anchor(1000, 0, AnchorFrom::Paragraph, Wrap::InFront),
        crop: Crop::default(),
    });
    s
}

#[test]
fn drawings_in_text_boxes_survive_word_and_rtf() {
    let s = boxed_drawings();
    let expected = summary(&s);
    assert_eq!(expected.len(), 3, "{expected:#?}");
    // The drawings in the text box stay anchored to its paragraph.
    let in_box = |s: &State| {
        let paragraph = s.layout.shapes.iter().find(|x| x.kind == ShapeKind::TextBox).unwrap().paragraphs[0].id;
        (
            s.layout.shapes.iter().filter(|x| x.anchor == paragraph && x.kind == ShapeKind::Ellipse).count(),
            s.layout.anchored_pictures.iter().filter(|p| p.anchor == paragraph && p.image.data == png()).count(),
        )
    };
    assert_eq!(in_box(&s), (1, 1));
    for format in [Format::Docx, Format::Rtf, Format::Odt] {
        let again = reopen(&s, format);
        assert_eq!(summary(&again).len(), 3, "{format:?} {:#?}", summary(&again));
        assert_eq!(in_box(&again), (1, 1), "{format:?}");
        assert_eq!(in_box(&reopen(&again, format)), (1, 1), "{format:?} again");
    }
    assert_eq!(in_box(&reopen(&reopen(&s, Format::Rtf), Format::Docx)), (1, 1), "RTF to DOCX");
    assert_eq!(in_box(&reopen(&reopen(&s, Format::Docx), Format::Rtf)), (1, 1), "DOCX to RTF");
}

#[test]
fn body_text_boxes_print_as_frames_with_their_drawings_and_text_flows_around_them() {
    use pdf::layout::Item;
    let mut s = boxed_drawings();
    // Enough text to run past the text box.
    let body = s.blocks.iter_mut().find_map(|b| if let Block::Paragraph(p) = b { Some(p) } else { None }).unwrap();
    body.runs[0].text = "Body text that flows beside the text box. ".repeat(12);
    s.layout.shapes[0].gradient = Some(Gradient { to: 0x0000FF, angle: 0 });
    s.layout.shapes[0].fill = Some(0xFF0000);
    s.layout.shapes[0].dash = LineDash::Dash;
    let layout = pdf::state_layout(&s).unwrap();
    let items = &layout.pages[0].items;
    let pictures: Vec<_> = items.iter().filter_map(|i| if let Item::Picture { x, y, w, h, picture } = i { Some((*x, *y, *w, *h, picture.clone())) } else { None }).collect();
    // The frame (200 x 100 points and its outline), the ellipse and the picture in it.
    let (fx, fy, fw, fh, frame) = pictures.iter().find(|p| (p.2 - 201.0).abs() < 0.6).cloned().expect("frame");
    assert!(pictures.iter().any(|p| (p.2 - 31.0).abs() < 0.6), "ellipse {pictures:?}");
    assert!(pictures.iter().any(|p| (p.2 - 36.0).abs() < 0.6 && (p.3 - 27.0).abs() < 0.6), "picture");
    // The gradient runs from red at the left to blue at the right.
    let pixel = |x: u32, y: u32| {
        let i = ((y * frame.width + x) * 4) as usize;
        [frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2], frame.rgba[i + 3]]
    };
    let (left, right) = (pixel(10, frame.height / 2), pixel(frame.width - 10, frame.height / 2));
    assert!(left[0] > 200 && left[2] < 60 && right[2] > 200 && right[0] < 60, "{left:?} {right:?}");
    // A dashed outline leaves gaps along the top edge.
    let top: Vec<u8> = (2..frame.width - 2).map(|x| pixel(x, 1)[0]).collect();
    assert!(top.iter().any(|v| *v < 100) && top.iter().any(|v| *v > 200) && (2..frame.width - 2).any(|x| pixel(x, 1)[2] < 60 && pixel(x, 1)[0] < 60), "dashes");
    // The text box's text is inside the frame; no table borders are drawn.
    let texts: Vec<(f64, f64, String)> = items.iter().filter_map(|i| if let Item::Text { x, y, text, .. } = i { Some((*x, *y, text.clone())) } else { None }).collect();
    let (bx, by, _) = texts.iter().find(|t| t.2.starts_with("In")).expect("box text");
    assert!(*bx > fx && *bx < fx + fw && *by > fy && *by < fy + fh, "{bx},{by}");
    // Body lines beside the frame start right of it (square wrapping); lines below it start at the margin.
    let body: Vec<_> = texts.iter().filter(|t| t.2.contains("Body") || t.2.contains("flows")).collect();
    assert!(body.iter().filter(|t| t.1 < fy + fh - 5.0).all(|t| t.0 > fx + fw), "{body:?}");
    assert!(body.iter().any(|t| t.1 > fy + fh && t.0 < 5.0), "{body:?}");
}

#[test]
fn text_wraps_around_drawings_in_headers_and_cells() {
    use pdf::layout::Item;
    let mut s = sample(false);
    let header = &mut s.sections[0].header[0];
    header.runs[0].text = "Header words that run long enough to wrap beside the logo. ".repeat(8);
    // The header's picture: square wrapping at the header paragraph's top-left corner, 72 x 36 points.
    s.layout.anchored_pictures[0].position = anchor(0, 0, AnchorFrom::Paragraph, Wrap::Square);
    s.layout.anchored_pictures[0].crop = Crop::default();
    // The second cell's picture takes its room above the cell's text.
    s.layout.anchored_pictures[1].position = anchor(0, 0, AnchorFrom::Paragraph, Wrap::TopBottom);
    let layout = pdf::state_layout(&s).unwrap();
    let items = &layout.pages[0].items;
    let pictures: Vec<(f64, f64, f64, f64)> =
        items.iter().filter_map(|i| if let Item::Picture { x, y, w, h, .. } = i { Some((*x, *y, *w, *h)) } else { None }).collect();
    let texts: Vec<(f64, f64, String)> = items.iter().filter_map(|i| if let Item::Text { x, y, text, .. } = i { Some((*x, *y, text.clone())) } else { None }).collect();
    let logo = pictures.iter().find(|p| (p.2 - 72.0).abs() < 0.6 && (p.3 - 36.0).abs() < 0.6).copied().expect("logo");
    // The header's own words; its lines run below the top margin once it wraps beside the logo.
    let vocabulary = ["Header ", "words ", "run ", "long ", "enough ", "wrap ", "beside ", "logo. "];
    let header_words: Vec<_> = texts.iter().filter(|t| vocabulary.contains(&t.2.as_str())).collect();
    assert!(header_words.len() > 2, "{texts:?}");
    // Beside the logo the header's lines start right of it; below it they start at the margin.
    assert!(header_words.iter().filter(|t| t.1 < logo.1 + logo.3 - 4.0).all(|t| t.0 >= logo.0 + logo.2 + 8.0), "{header_words:?} {logo:?}");
    assert!(header_words.iter().any(|t| t.1 >= logo.1 + logo.3 && t.0 < logo.0 + 1.0), "{header_words:?} {logo:?}");
    // The cell's text is below its top-and-bottom picture.
    let cell_picture = pictures.iter().find(|p| (p.2 - 36.0).abs() < 0.6 && (p.3 - 27.0).abs() < 0.6).copied().expect("cell picture");
    let (_, two_y, _) = texts.iter().find(|t| t.2.contains("two")).expect("cell two");
    assert!(*two_y >= cell_picture.1 + cell_picture.3, "{two_y} {cell_picture:?}");
}

#[test]
fn arrowhead_sizes_survive_and_change_the_drawing() {
    use pdf::layout::Item;
    let mut s = sample(false);
    let line = s.layout.shapes.iter_mut().find(|x| x.kind == ShapeKind::Line).unwrap();
    line.head = Arrowhead::Oval;
    line.head_width = ArrowSize::Small;
    line.head_length = ArrowSize::Large;
    line.tail_width = ArrowSize::Large;
    line.tail_length = ArrowSize::Large;
    let sizes = |s: &State| {
        let l = s.layout.shapes.iter().find(|x| x.kind == ShapeKind::Line).unwrap();
        (l.head, l.head_width, l.head_length, l.tail, l.tail_width, l.tail_length)
    };
    let expected = sizes(&s);
    for format in [Format::Docx, Format::Rtf] {
        assert_eq!(sizes(&reopen(&s, format)), expected, "{format:?}");
    }
    // OpenDocument has one marker width: the arrowheads keep their widths.
    let odt = sizes(&reopen(&s, Format::Odt));
    assert_eq!((odt.0, odt.3, odt.4), (Arrowhead::Oval, Arrowhead::Triangle, ArrowSize::Large), "{odt:?}");
    // Large arrowheads take more room around the line than small ones.
    let width = |s: &State| {
        let layout = pdf::state_layout(s).unwrap();
        layout.pages[0].items.iter().filter_map(|i| if let Item::Picture { w, h, .. } = i { Some((*w, *h)) } else { None }).find(|(w, _)| *w > 50.0 && *w < 70.0).map(|(w, _)| w)
    };
    let large = width(&s).expect("line picture");
    let line = s.layout.shapes.iter_mut().find(|x| x.kind == ShapeKind::Line).unwrap();
    (line.head_width, line.head_length, line.tail_width, line.tail_length) = (ArrowSize::Small, ArrowSize::Small, ArrowSize::Small, ArrowSize::Small);
    let small = width(&s).expect("line picture");
    assert!(large > small + 2.0, "{large} {small}");
}

#[test]
fn preset_shapes_survive_and_are_drawn() {
    use pdf::layout::Item;
    let presets = [
        ShapeKind::RoundRectangle, ShapeKind::Triangle, ShapeKind::RightTriangle, ShapeKind::Diamond, ShapeKind::Parallelogram,
        ShapeKind::Trapezoid, ShapeKind::Pentagon, ShapeKind::Hexagon, ShapeKind::Octagon, ShapeKind::Plus, ShapeKind::Star,
        ShapeKind::RightArrow, ShapeKind::LeftArrow, ShapeKind::UpArrow, ShapeKind::DownArrow,
    ];
    let mut s = RichDocument::decode(br"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}}\pard Body text\par}", Format::Rtf).unwrap().state().clone();
    let body = s.blocks.iter().find_map(|b| if let Block::Paragraph(p) = b { Some(p.id) } else { None }).unwrap();
    for (k, kind) in presets.iter().enumerate() {
        let id = s.next_id;
        s.next_id += 1;
        s.layout.shapes.push(Shape {
            id,
            anchor: body,
            kind: *kind,
            position: anchor(1200 * (k as i32 % 6), 1200 * (k as i32 / 6), AnchorFrom::Paragraph, Wrap::InFront),
            width_twips: 1000,
            height_twips: 1000,
            fill: Some(0xFF0000),
            ..Shape::default()
        });
    }
    let kinds = |s: &State| s.layout.shapes.iter().map(|x| x.kind).collect::<Vec<_>>();
    for format in [Format::Docx, Format::Odt, Format::Rtf] {
        assert_eq!(kinds(&reopen(&s, format)), presets, "{format:?}");
    }
    // Each is drawn by its outline: the triangle's top corners are empty and its base is filled; the plus leaves its
    // corners empty and fills its centre.
    let layout = pdf::state_layout(&s).unwrap();
    let pictures: Vec<_> = layout.pages[0].items.iter().filter_map(|i| if let Item::Picture { picture, .. } = i { Some(picture.clone()) } else { None }).collect();
    assert_eq!(pictures.len(), presets.len());
    let alpha = |k: usize, fx: f64, fy: f64| {
        let p = &pictures[k];
        let (x, y) = (((p.width - 1) as f64 * fx) as u32, ((p.height - 1) as f64 * fy) as u32);
        p.rgba[((y * p.width + x) * 4 + 3) as usize]
    };
    let at = |kind: ShapeKind| presets.iter().position(|p| *p == kind).unwrap();
    let triangle = at(ShapeKind::Triangle);
    assert!(alpha(triangle, 0.05, 0.05) == 0 && alpha(triangle, 0.95, 0.05) == 0 && alpha(triangle, 0.5, 0.95) == 255);
    let plus = at(ShapeKind::Plus);
    assert!(alpha(plus, 0.05, 0.05) == 0 && alpha(plus, 0.5, 0.5) == 255 && alpha(plus, 0.5, 0.05) == 255);
    let arrow = at(ShapeKind::RightArrow);
    assert!(alpha(arrow, 0.05, 0.05) == 0 && alpha(arrow, 0.05, 0.5) == 255 && alpha(arrow, 0.97, 0.5) == 255);
    let rounded = at(ShapeKind::RoundRectangle);
    assert!(alpha(rounded, 0.0, 0.0) == 0 && alpha(rounded, 0.5, 0.02) == 255);
}

#[test]
fn drawings_in_notes_survive_rtf() {
    // The footnote and the ellipse in its paragraph are written as `\footnote` with the drawing inside it.
    let s = sample(true);
    let expected = summary(&s);
    assert_eq!(expected.len(), 6, "{expected:#?}");
    let again = reopen(&s, Format::Rtf);
    assert_eq!(summary(&again), expected);
    assert_eq!(again.footnotes.len(), 1);
    assert_eq!(again.footnotes[0].at.offset, 4);
    assert_eq!(text(&again.footnotes[0].paragraphs[0]), "Note text");
    assert_eq!(summary(&reopen(&again, Format::Docx)), expected, "RTF to DOCX");
    assert_eq!(summary(&reopen(&reopen(&s, Format::Docx), Format::Rtf)), expected, "DOCX to RTF");
}

fn odt_package(content: &str, picture: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let styles = r#"<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"><office:automatic-styles><style:page-layout style:name="P"><style:page-layout-properties/></style:page-layout></office:automatic-styles><office:master-styles><style:master-page style:name="Standard" style:page-layout-name="P"/></office:master-styles></office:document-styles>"#;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, data) in [
        ("mimetype", b"application/vnd.oasis.opendocument.text".as_slice()),
        ("content.xml", content.as_bytes()),
        ("styles.xml", styles.as_bytes()),
        ("Pictures/a.png", picture),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// OpenDocument text boxes holding drawings were refused. A text box keeps the drawings directly in it (anchored to
/// the frame, as LibreOffice writes them), set as characters in its paragraphs, a custom shape and a text box inside
/// the text box; they are anchored to the box's paragraphs, saved back to ODT, DOCX and RTF and drawn.
#[test]
fn opendocument_text_boxes_holding_drawings_are_read_written_and_drawn() {
    let content = r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink"><office:body><office:text><text:p>Body<draw:frame text:anchor-type="paragraph" svg:x="0pt" svg:y="0pt" svg:width="200pt" svg:height="120pt"><draw:text-box><draw:custom-shape text:anchor-type="frame" svg:x="10pt" svg:y="10pt" svg:width="40pt" svg:height="30pt"><draw:enhanced-geometry draw:type="star5"/></draw:custom-shape><text:p>Inside<draw:frame text:anchor-type="as-char" svg:width="20pt" svg:height="15pt"><draw:image xlink:href="Pictures/a.png"/></draw:frame></text:p><text:p>Second<draw:frame text:anchor-type="paragraph" svg:x="60pt" svg:y="5pt" svg:width="80pt" svg:height="40pt"><draw:text-box><text:p>Nested box</text:p></draw:text-box></draw:frame></text:p></draw:text-box></draw:frame></text:p></office:text></office:body></office:document-content>"#;
    let data = png();
    let doc = RichDocument::decode(&odt_package(content, &data), Format::Odt).unwrap();
    let check = |s: &State, label: &str| {
        let outer = s.layout.shapes.iter().find(|x| x.kind == ShapeKind::TextBox && x.paragraphs.iter().any(|p| text(p) == "Inside")).unwrap_or_else(|| panic!("{label}: {:#?}", s.layout.shapes));
        let (first, second) = (outer.paragraphs[0].id, outer.paragraphs[1].id);
        let star = s.layout.shapes.iter().find(|x| x.kind == ShapeKind::Star).unwrap_or_else(|| panic!("{label}"));
        assert_eq!((star.anchor, star.width_twips, star.height_twips), (first, 800, 600), "{label}");
        assert_eq!((star.position.x_twips, star.position.y_twips), (200, 200), "{label}");
        let picture = s.layout.anchored_pictures.iter().find(|p| p.image.data == data).unwrap_or_else(|| panic!("{label}"));
        assert_eq!((picture.anchor, picture.image.width_twips), (first, 400), "{label}");
        let nested = s.layout.shapes.iter().find(|x| x.kind == ShapeKind::TextBox && x.paragraphs.iter().any(|p| text(p) == "Nested box")).unwrap_or_else(|| panic!("{label}"));
        assert_eq!((nested.anchor, nested.position.x_twips, nested.width_twips), (second, 1200, 1600), "{label}");
    };
    check(doc.state(), "read");
    for format in [Format::Odt, Format::Docx, Format::Rtf] {
        let again = reopen(doc.state(), format);
        check(&again, &format!("{format:?}"));
        check(&reopen(&again, format), &format!("{format:?} twice"));
    }
    // The print layout draws the star, the picture and the nested box's text inside the outer box.
    let layout = pdf::state_layout(doc.state()).unwrap();
    let items = &layout.pages[0].items;
    assert!(items.iter().any(|i| matches!(i, pdf::layout::Item::Picture { .. })), "{items:?}");
    assert!(items.iter().any(|i| matches!(i, pdf::layout::Item::Text { text, .. } if text.contains("Nested"))), "{items:?}");
}

/// RTF notes referenced from a header and from another note, a picture set directly in a note's text and superscript
/// text that is no note mark were refused. They are read, written back to RTF (Word keeps the superscript and the
/// note picture too) and printed: the nested note after the note that references it, the header's note with the
/// endnotes, the raised text above the line.
#[test]
fn rtf_notes_in_headers_and_notes_pictures_in_notes_and_superscript_text() {
    let hex: String = png().iter().map(|b| format!("{b:02x}")).collect();
    let rtf = format!(
        r"{{\rtf1\ansi\deff0{{\fonttbl{{\f0 Arial;}}}}{{\header \pard Head{{\super\chftn}}{{\footnote\pard{{\super\chftn}} Header note\par}}\par}}\pard E = mc{{\super 2}} and H{{\sub 2}}O, body{{\super\chftn}}{{\footnote\pard{{\super\chftn}} Outer{{\super\chftn}}{{\footnote\pard{{\super\chftn}} Inner note\par}} text\par}} and a picture{{\super\chftn}}{{\footnote\pard{{\super\chftn}} Pic {{\pict\pngblip\picwgoal600\pichgoal450 {hex}}}after\par}}.\par}}"
    );
    let doc = RichDocument::decode(rtf.as_bytes(), Format::Rtf).unwrap();
    let check = |s: &State, label: &str, pictures: bool| {
        let header = &s.sections[0].header[0];
        assert_eq!(text(header), "Head", "{label}");
        let note_text = |n: &Footnote| n.paragraphs.iter().map(text).collect::<Vec<_>>().join("|");
        let find = |t: &str| s.footnotes.iter().find(|n| note_text(n).contains(t)).unwrap_or_else(|| panic!("{label}: {t}: {:#?}", s.footnotes));
        let (head, outer, inner, pic) = (find("Header note"), find("Outer"), find("Inner note"), find("Pic"));
        assert_eq!((head.at.paragraph, head.at.offset), (header.id, 4), "{label}");
        assert_eq!(note_text(outer).trim(), "Outer text", "{label}");
        assert_eq!((inner.at.paragraph, inner.at.offset), (outer.paragraphs[0].id, " Outer".len()), "{label}");
        let body = s.blocks.iter().find_map(|b| if let Block::Paragraph(p) = b { Some(p) } else { None }).unwrap();
        assert!(outer.at.paragraph == body.id && pic.at.paragraph == body.id, "{label}");
        assert_eq!(note_text(pic).trim(), "Pic after", "{label}");
        if pictures {
            let picture = s.layout.anchored_pictures.iter().find(|p| p.anchor == pic.paragraphs[0].id).unwrap_or_else(|| panic!("{label}"));
            assert_eq!((picture.image.width_twips, picture.image.height_twips), (600, 450), "{label}");
        }
        // Raised and lowered text.
        assert_eq!(text(body), "E = mc2 and H2O, body and a picture.", "{label}");
        let position = |t: &str| body.runs.iter().find(|r| r.text == t).map(|r| extras::vertical_position(&r.style));
        let raised: Vec<_> = body.runs.iter().filter(|r| extras::vertical_position(&r.style) != 0).map(|r| (r.text.clone(), extras::vertical_position(&r.style))).collect();
        assert_eq!(raised, [("2".to_owned(), 1), ("2".to_owned(), -1)], "{label}");
        assert_eq!(position("E = mc"), Some(0), "{label}");
    };
    check(doc.state(), "read", true);
    let again = reopen(doc.state(), Format::Rtf);
    check(&again, "RTF", true);
    check(&reopen(&again, Format::Rtf), "RTF twice", true);
    // Word holds the superscript and subscript text (w:vertAlign).
    let mut plain = doc.state().clone();
    plain.footnotes.clear();
    plain.sections[0].header.clear();
    plain.layout.anchored_pictures.clear();
    let word = reopen(&plain, Format::Docx);
    let body = word.blocks.iter().find_map(|b| if let Block::Paragraph(p) = b { Some(p) } else { None }).unwrap();
    let raised: Vec<_> = body.runs.iter().filter(|r| extras::vertical_position(&r.style) != 0).map(|r| (r.text.clone(), extras::vertical_position(&r.style))).collect();
    assert_eq!(raised, [("2".to_owned(), 1), ("2".to_owned(), -1)]);
    // Printed: the inner note's text follows the outer note's, the header note is printed with the endnotes, the
    // superscript sits above the baseline of its line.
    use pdf::layout::Item;
    let layout = pdf::state_layout(doc.state()).unwrap();
    let all: Vec<(String, f64, f64)> = layout
        .pages
        .iter()
        .flat_map(|p| p.items.iter())
        .filter_map(|i| if let Item::Text { text, y, font, .. } = i { Some((text.clone(), *y, font.size)) } else { None })
        .collect();
    let at = |t: &str| all.iter().position(|(x, _, _)| x.contains(t)).unwrap_or_else(|| panic!("{t}: {all:?}"));
    assert!(at("Outer") < at("Inner"), "{all:?}");
    assert!(all.iter().any(|(x, _, _)| x.contains("Header")) && all.iter().filter(|(x, _, _)| x.contains("note")).count() >= 2, "{all:?}");
    let mc = &all[at("mc")];
    let two = all.iter().find(|(x, y, _)| x == "2" && (y - mc.1).abs() < 12.0).unwrap_or_else(|| panic!("{all:?}"));
    assert!(two.2 < mc.2, "{two:?} {mc:?}");
    assert!(layout.pages.iter().flat_map(|p| p.items.iter()).any(|i| matches!(i, Item::Picture { .. })));
    // Word and OpenDocument have no notes in headers or notes: their strict writers refuse them.
    assert!(matches!(doc.encode(Format::Docx), Err(Error::Unsupported(_))));
    assert!(matches!(doc.encode(Format::Odt), Err(Error::Unsupported(_))));
    // The HTML preview shows the raised and lowered text.
    let html = String::from_utf8(doc.html_preview().unwrap()).unwrap();
    assert!(html.contains("vertical-align:super\">2<") && html.contains("vertical-align:sub\">2<"), "{html}");
}

/// Pattern fills (a DrawingML preset, a hatch and a bitmap that is neither) and WordArt warps through Word,
/// OpenDocument and RTF.
#[test]
fn pattern_fills_and_word_art_warps_survive_word_opendocument_and_rtf() {
    use super::extras::{FillPattern, TextWarp};
    let mut s = RichDocument::decode(b"{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Arial;}}\\pard Body\\par}", Format::Rtf).unwrap().state().clone();
    let body = s.blocks.iter().find_map(|b| if let Block::Paragraph(p) = b { Some(p.id) } else { None }).unwrap();
    let patterns = [
        // diagCross: a double hatch at 45 degrees in OpenDocument.
        FillPattern { cells: fill::preset("diagCross").unwrap(), fore: 0x003366, back: 0xFFEECC },
        // pct5: a bitmap fill in OpenDocument.
        FillPattern { cells: fill::preset("pct5").unwrap(), fore: 0x000000, back: 0xFFFFFF },
        FillPattern { cells: fill::preset("horz").unwrap(), fore: 0x800000, back: 0xFFFF00 },
    ];
    for (k, p) in patterns.iter().enumerate() {
        let id = 500 + k as u64;
        s.layout.shapes.push(Shape {
            id,
            anchor: body,
            kind: ShapeKind::Rectangle,
            position: anchor(720 * k as i32, 0, AnchorFrom::Paragraph, Wrap::InFront),
            width_twips: 720,
            height_twips: 720,
            fill: Some(p.average()),
            stroke: Some(0),
            stroke_twips: 20,
            pattern: Some(*p),
            ..Shape::default()
        });
    }
    let warps = [TextWarp::ArchUp, TextWarp::Wave, TextWarp::SlantDown, TextWarp::Deflate];
    for (k, warp) in warps.iter().enumerate() {
        let mut text = Paragraph {
            id: 600 + k as u64,
            style: ParagraphStyle { alignment: Alignment::Center, ..ParagraphStyle::default() },
            runs: vec![Run { text: format!("Art {k}"), style: TextStyle::default(), link: None }],
        };
        text.runs[0].style.color = Some(0x0000C0);
        s.layout.shapes.push(Shape {
            id: 610 + k as u64,
            anchor: body,
            kind: ShapeKind::TextBox,
            position: anchor(0, 1440 * (k as i32 + 1), AnchorFrom::Paragraph, Wrap::InFront),
            width_twips: 2880,
            height_twips: 720,
            stroke_twips: 0,
            paragraphs: vec![text],
            warp: Some(*warp),
            ..Shape::default()
        });
    }
    s.next_id = 700;
    for format in [Format::Docx, Format::Odt, Format::Rtf] {
        let bytes = RichDocument::encode_snapshot(s.clone(), format).unwrap();
        let back = RichDocument::decode(&bytes, format).unwrap().state().clone();
        let found: Vec<Option<FillPattern>> = back.layout.shapes.iter().filter(|x| x.pattern.is_some()).map(|x| x.pattern).collect();
        assert_eq!(found, patterns.iter().copied().map(Some).collect::<Vec<_>>(), "{format:?}");
        for x in back.layout.shapes.iter().filter(|x| x.pattern.is_some()) {
            assert_eq!(x.fill, x.pattern.map(|p| p.average()), "{format:?}: the average colour for viewers without patterns");
        }
        let art: Vec<(Option<TextWarp>, String, Option<u32>)> = back
            .layout
            .shapes
            .iter()
            .filter(|x| x.warp.is_some())
            .map(|x| (x.warp, x.paragraphs.iter().map(text).collect::<String>(), x.paragraphs[0].runs[0].style.color))
            .collect();
        let expected: Vec<_> = warps.iter().enumerate().map(|(k, w)| (Some(*w), format!("Art {k}"), Some(0x0000C0))).collect();
        assert_eq!(art, expected, "{format:?}");
        assert!(back.layout.shapes.iter().filter(|x| x.warp.is_some()).all(|x| x.kind == ShapeKind::TextBox && x.fill.is_none() && x.stroke.is_none()), "{format:?}");
    }
    // Word's own RTF WordArt: a geometry text shape with its text in gtextUNICODE and its colour in fillColor.
    let rtf = br"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}}{\shp{\*\shpinst\shpleft0\shptop0\shpright2880\shpbottom720\shpbxcolumn\shpbypara\shpwr3{\sp{\sn shapeType}{\sv 144}}{\sp{\sn gtextUNICODE}{\sv Arched}}{\sp{\sn gtextFont}{\sv Impact}}{\sp{\sn fillColor}{\sv 255}}}}\pard Body\par}";
    let back = RichDocument::decode(rtf, Format::Rtf).unwrap().state().clone();
    let art = &back.layout.shapes[0];
    assert_eq!((art.warp, art.kind, art.fill, art.stroke), (Some(TextWarp::ArchUp), ShapeKind::TextBox, None, None));
    let run = &art.paragraphs[0].runs[0];
    assert_eq!((run.text.as_str(), run.style.font.as_str(), run.style.color), ("Arched", "Impact", Some(0xFF0000)));
    // An OpenDocument hatch's distance snaps to 2, 4 or 8 cells of 15 twips.
    assert_eq!(fill::hatch("single", 0.0, 60), fill::preset("horz").unwrap());
    assert_eq!(fill::hatch("single", 0.0, 28), fill::preset("ltHorz").unwrap());
}
