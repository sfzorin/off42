//! The layout of what importers keep in `State::layout`: first-page and even headers, floating and cropped
//! pictures, repeated table rows, list formats and drawn shapes.
use super::layout::{self, Item};
use super::*;
use crate::rich::extras::{Anchor, AnchorFrom, Crop, HeaderVariants, ListLevel, ListStyle, Shape, ShapeKind, Wrap};
use crate::rich::{Cell, ListMarker, ParagraphStyle, Run, Table, TextStyle};

fn paragraph(id: u64, text: &str) -> Paragraph {
    Paragraph { id, style: ParagraphStyle::default(), runs: vec![Run { text: text.into(), style: TextStyle::default(), link: None }] }
}

fn texts(page: &layout::Page) -> String {
    page.items
        .iter()
        .filter_map(|i| match i {
            Item::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::from_fn(width, height, |x, _| if x < width / 2 { image::Rgba([200, 0, 0, 255]) } else { image::Rgba([0, 0, 200, 255]) })
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn pages_of_text(count: usize) -> State {
    let mut s = State::default();
    s.blocks = (0..count)
        .map(|k| {
            let mut p = paragraph(10 + k as u64, &format!("Body page {}", k + 1));
            p.style.page_break_before = k > 0;
            Block::Paragraph(p)
        })
        .collect();
    s.sections[0].header = vec![paragraph(2, "Odd header")];
    s.sections[0].footer = vec![paragraph(3, "Odd footer")];
    s.next_id = 100;
    s
}

#[test]
fn first_page_and_even_pages_have_their_own_headers() {
    let mut s = pages_of_text(4);
    s.layout.section_headers.insert(
        0,
        HeaderVariants {
            title_page: true,
            first_header: Some(vec![paragraph(4, "First header")]),
            first_footer: None,
            even_header: Some(vec![paragraph(5, "Even header")]),
            even_footer: Some(vec![paragraph(6, "Even footer")]),
        },
    );
    s.layout.even_and_odd_headers = true;
    s.fields.push(crate::rich::Field { id: 7, at: crate::rich::Position { paragraph: 6, offset: 11 }, kind: FieldKind::PageNumber });
    let pages = state_layout(&s).unwrap().pages;
    assert_eq!(pages.len(), 4);
    let t: Vec<String> = pages.iter().map(texts).collect();
    // The first page has its own header and, with title_page and no first footer, an empty footer.
    assert!(t[0].contains("First header") && !t[0].contains("Odd") && !t[0].contains("Even"), "{}", t[0]);
    assert!(t[1].contains("Even header") && t[1].contains("Even footer 2"), "{}", t[1]);
    assert!(t[2].contains("Odd header") && t[2].contains("Odd footer"), "{}", t[2]);
    assert!(t[3].contains("Even footer 4"), "{}", t[3]);
    // Without Word's evenAndOddHeaders setting the even header is not used.
    s.layout.even_and_odd_headers = false;
    let t1 = texts(&state_layout(&s).unwrap().pages[1]);
    assert!(t1.contains("Odd header"), "{t1}");
}

#[test]
fn even_headers_need_the_even_and_odd_setting() {
    let mut s = pages_of_text(2);
    s.layout.section(0).even_header = Some(vec![paragraph(5, "Even header")]);
    s.layout.even_and_odd_headers = true;
    let pages = state_layout(&s).unwrap().pages;
    assert!(texts(&pages[0]).contains("Odd header") && texts(&pages[1]).contains("Even header"));
}

fn picture_items(page: &layout::Page) -> Vec<(f64, f64, f64, f64, u32)> {
    page.items
        .iter()
        .filter_map(|i| match i {
            Item::Picture { x, y, w, h, picture } => Some((*x, *y, *w, *h, picture.width)),
            _ => None,
        })
        .collect()
}

#[test]
fn floating_pictures_sit_at_their_position_and_text_wraps_beside_them() {
    let mut s = State::default();
    let long = "Words that wrap beside the picture on the left side of the column. ".repeat(12);
    s.blocks = vec![
        Block::Image(crate::rich::Image { id: 20, mime: "image/png".into(), data: png(40, 40), width_twips: 2880, height_twips: 2880, alt: String::new() }),
        Block::Paragraph(paragraph(21, &long)),
    ];
    s.next_id = 30;
    s.layout.floats.insert(20, Anchor { x_twips: 4000, y_twips: 200, x_from: AnchorFrom::Margin, y_from: AnchorFrom::Paragraph, wrap: Wrap::Square });
    let page = &state_layout(&s).unwrap().pages[0];
    let pictures = picture_items(page);
    assert_eq!(pictures.len(), 1);
    let (x, y, w, h, _) = pictures[0];
    assert!((x - 200.0).abs() < 0.01 && (y - 10.0).abs() < 0.01 && (w - 144.0).abs() < 0.01 && (h - 144.0).abs() < 0.01, "{pictures:?}");
    // Lines beside the picture stop before it or start after it; none runs across it.
    for item in &page.items {
        if let Item::Text { x: tx, y: ty, width, .. } = item {
            if *ty > y && *ty < y + h {
                assert!(tx + width <= x + 0.5 || *tx >= x + w - 0.5, "text at {tx}..{} crosses the picture", tx + width);
            }
        }
    }
    // Measured from the page edge, the margin is taken off.
    s.layout.floats.insert(20, Anchor { x_twips: 1440 + 400, y_twips: 1440 + 600, x_from: AnchorFrom::Page, y_from: AnchorFrom::Page, wrap: Wrap::Behind });
    let (x, y, ..) = picture_items(&state_layout(&s).unwrap().pages[0])[0];
    assert!((x - 20.0).abs() < 0.01 && (y - 30.0).abs() < 0.01, "{x} {y}");
}

#[test]
fn cropped_pictures_show_only_their_visible_part() {
    let mut s = State::default();
    s.blocks = vec![
        Block::Image(crate::rich::Image { id: 20, mime: "image/png".into(), data: png(100, 50), width_twips: 1000, height_twips: 1000, alt: String::new() }),
        Block::Paragraph(paragraph(21, "After")),
    ];
    s.next_id = 30;
    let whole = picture_items(&state_layout(&s).unwrap().pages[0])[0].4;
    s.layout.crops.insert(20, Crop { left: 50_000, ..Crop::default() });
    let page = state_layout(&s).unwrap();
    let Item::Picture { picture, .. } = page.pages[0].items.iter().find(|i| matches!(i, Item::Picture { .. })).unwrap() else { unreachable!() };
    assert_eq!((whole, picture.width), (100, 50));
    // Only the right (blue) half is left.
    assert_eq!(&picture.rgba[..4], &[0, 0, 200, 255]);
}

#[test]
fn header_rows_repeat_on_every_page_of_a_table() {
    let mut s = State::default();
    let mut id = 100;
    let mut cell = |text: String| {
        id += 1;
        Cell { paragraphs: vec![paragraph(id, &text)], row_span: 1, col_span: 1, border: None, fill: None }
    };
    let rows: Vec<Vec<Cell>> = (0..90).map(|r| vec![cell(if r == 0 { "Heading row".into() } else { format!("Row {r}") })]).collect();
    s.blocks = vec![Block::Table(Table { id: 50, rows, column_widths_twips: vec![4000] })];
    s.next_id = 1000;
    let without = state_layout(&s).unwrap().pages;
    assert!(without.len() >= 2 && !texts(&without[1]).contains("Heading row"));
    s.layout.header_rows.insert(50, 1);
    let with = state_layout(&s).unwrap().pages;
    assert!(with.len() >= 2);
    for page in &with {
        assert!(texts(page).starts_with("Heading row"), "{}", texts(page));
    }
}

#[test]
fn list_styles_number_lists_in_their_own_format() {
    let mut s = State::default();
    let item = |id: u64, level: u8, text: &str| {
        let mut p = paragraph(id, text);
        p.style.list = Some(ListMarker { id: 7, level, numbered: true });
        p.style.left_twips = 720 * (i32::from(level) + 1);
        p.style.first_line_twips = -360;
        Block::Paragraph(p)
    };
    s.blocks = vec![item(10, 0, "One"), item(11, 0, "Two"), item(12, 1, "Two a"), item(13, 1, "Two b"), item(14, 0, "Three")];
    s.next_id = 20;
    let markers = |s: &State| -> Vec<String> {
        flow(s).unwrap().pieces.iter().filter_map(|p| match p {
            layout::Piece::Para(p) => p.marker.clone(),
            _ => None,
        }).collect()
    };
    assert_eq!(markers(&s), ["1.", "2.", "1.", "2.", "3."]);
    let mut style = ListStyle::default();
    style.levels.insert(0, ListLevel { format: "upperRoman".into(), text: "(%1)".into(), start: 3 });
    style.levels.insert(1, ListLevel { format: "lowerLetter".into(), text: "%1.%2".into(), start: 1 });
    s.layout.list_styles.insert(7, style);
    assert_eq!(markers(&s), ["(III)", "(IV)", "IV.a", "IV.b", "(V)"]);
}

#[test]
fn shapes_are_drawn_at_their_anchor() {
    let mut s = State::default();
    s.blocks = vec![Block::Paragraph(paragraph(10, "Anchor paragraph")), Block::Paragraph(paragraph(11, "Second"))];
    s.next_id = 40;
    s.layout.shapes.push(Shape {
        id: 30,
        anchor: 10,
        kind: ShapeKind::Rectangle,
        position: Anchor { x_twips: 2000, y_twips: 0, wrap: Wrap::InFront, ..Anchor::default() },
        width_twips: 1440,
        height_twips: 720,
        fill: Some(0x00FF00),
        stroke: Some(0x000000),
        stroke_twips: 20,
        ..Shape::default()
    });
    s.layout.shapes.push(Shape {
        id: 31,
        anchor: 11,
        kind: ShapeKind::TextBox,
        width_twips: 2880,
        height_twips: 1440,
        stroke: Some(0xFF0000),
        stroke_twips: 20,
        paragraphs: vec![paragraph(32, "Inside the box")],
        ..Shape::default()
    });
    let page = &state_layout(&s).unwrap().pages[0];
    let pictures = picture_items(page);
    // The rectangle and the text box's frame (a text box prints as a frame of its own, not as a table).
    assert_eq!(pictures.len(), 2, "{pictures:?}");
    let (x, _, w, h, _) = pictures[0];
    assert!((x - 99.5).abs() < 0.6 && (w - 73.0).abs() < 0.6 && (h - 37.0).abs() < 0.6, "{pictures:?}");
    let Item::Picture { picture, .. } = page.items.iter().find(|i| matches!(i, Item::Picture { .. })).unwrap() else { unreachable!() };
    let centre = ((picture.height / 2 * picture.width + picture.width / 2) * 4) as usize;
    assert_eq!(&picture.rgba[centre..centre + 4], &[0, 255, 0, 255], "filled inside");
    assert_eq!(picture.rgba[((picture.width + 1) * 4 + 3) as usize], 255, "outlined corner");
    let t = texts(page);
    assert!(t.contains("Inside the box") && t.contains("Second"), "{t}");
    // The text box has its red frame, and its text is inside it.
    let frames: Vec<_> = page.items.iter().filter_map(|i| if let Item::Picture { x, y, w, h, picture } = i { Some((*x, *y, *w, *h, picture.clone())) } else { None }).collect();
    let (fx, fy, fw, fh, frame) = frames.iter().find(|f| (f.2 - 145.0).abs() < 0.6).cloned().expect("the text box frame");
    let edge = ((frame.height / 2 * frame.width + 1) * 4) as usize;
    assert_eq!(&frame.rgba[edge..edge + 4], &[255, 0, 0, 255], "red frame");
    assert!(!page.items.iter().any(|i| matches!(i, Item::Fill { color: [255, 0, 0], .. })), "no table borders");
    let (tx, ty) = page.items.iter().find_map(|i| match i {
        Item::Text { x, y, text, .. } if text.contains("Inside") => Some((*x, *y)),
        _ => None,
    }).expect("text box text");
    assert!(tx > fx && tx < fx + fw && ty > fy && ty < fy + fh, "{tx},{ty} in {fx},{fy} {fw}x{fh}");
    // Lines are drawn too, from corner to corner.
    s.layout.shapes[0].kind = ShapeKind::Line;
    s.layout.shapes[0].fill = None;
    let page = &state_layout(&s).unwrap().pages[0];
    let Item::Picture { picture, .. } = page.items.iter().find(|i| matches!(i, Item::Picture { .. })).unwrap() else { unreachable!() };
    let at = |x: u32, y: u32| picture.rgba[((y * picture.width + x) * 4 + 3) as usize];
    assert!(at(picture.width / 2, picture.height / 2) > 0 && at(picture.width - 2, 1) == 0);
}

#[test]
fn layout_extras_survive_the_project_format() {
    let mut s = pages_of_text(1);
    s.layout.section(0).title_page = true;
    s.layout.header_rows.insert(9, 2);
    let bytes = RichDocument::encode_snapshot(s.clone(), Format::Project).unwrap();
    let back = RichDocument::decode(&bytes, Format::Project).unwrap();
    assert_eq!(back.state().layout, s.layout);
    // Duplicate paragraph ids in the extras are refused like any other.
    let mut bad = s;
    bad.layout.section(0).first_header = Some(vec![paragraph(2, "Clash")]);
    assert!(RichDocument::encode_snapshot(bad, Format::Project).is_err());
}

/// The colour and alpha of a drawn shape's picture at a point (in points from the picture's top-left corner).
fn shape_pixel(picture: &layout::Picture, x: f64, y: f64) -> [u8; 4] {
    let (sx, sy) = (f64::from(picture.width) / picture.points.0, f64::from(picture.height) / picture.points.1);
    let (px, py) = (((x * sx) as u32).min(picture.width - 1), ((y * sy) as u32).min(picture.height - 1));
    let i = ((py * picture.width + px) * 4) as usize;
    [picture.rgba[i], picture.rgba[i + 1], picture.rgba[i + 2], picture.rgba[i + 3]]
}

fn drawn(kind: ShapeKind, width_twips: u32, height_twips: u32) -> Shape {
    Shape { id: 1, anchor: 2, kind, width_twips, height_twips, stroke: Some(0), stroke_twips: 20, ..Shape::default() }
}

#[test]
fn gradient_fills_run_from_the_fill_colour_to_the_end_colour_along_their_angle() {
    use crate::rich::extras::Gradient;
    let mut shape = drawn(ShapeKind::Rectangle, 1440, 720);
    shape.stroke = None;
    shape.fill = Some(0xFF0000);
    shape.gradient = Some(Gradient { to: 0x0000FF, angle: 0 });
    let picture = shape_picture(&shape);
    let (left, middle, right) = (shape_pixel(&picture, 1.0, 18.0), shape_pixel(&picture, 36.0, 18.0), shape_pixel(&picture, 71.0, 18.0));
    assert!(left[0] > 240 && left[2] < 15 && left[3] == 255, "{left:?}");
    assert!(right[2] > 240 && right[0] < 15 && right[3] == 255, "{right:?}");
    assert!((100..156).contains(&middle[0]) && (100..156).contains(&middle[2]), "half way: {middle:?}");
    // At 90 degrees the gradient runs from top to bottom; the same row has one colour.
    shape.gradient = Some(Gradient { to: 0x0000FF, angle: 90 });
    let picture = shape_picture(&shape);
    let (top, bottom) = (shape_pixel(&picture, 36.0, 0.5), shape_pixel(&picture, 36.0, 35.5));
    assert!(top[0] > 240 && bottom[2] > 240, "{top:?} {bottom:?}");
    assert_eq!(shape_pixel(&picture, 2.0, 10.0), shape_pixel(&picture, 70.0, 10.0));
    // Without a fill there is no gradient.
    shape.fill = None;
    assert_eq!(shape_pixel(&shape_picture(&shape), 36.0, 18.0)[3], 0);
}

#[test]
fn dashed_outlines_have_gaps_scaled_by_the_line_width() {
    use crate::rich::extras::LineDash;
    // An ellipse without fill, with a 2-point outline, sampled along its outline.
    let mut shape = drawn(ShapeKind::Ellipse, 2880, 1440);
    shape.stroke_twips = 40;
    let outline = |shape: &Shape| -> (usize, usize) {
        let picture = shape_picture(shape);
        let pad = 1.0;
        let (rx, ry) = (72.0, 36.0);
        let mut drawn = 0;
        let mut gaps = 0;
        for k in 0..720 {
            let t = f64::from(k) / 720.0 * std::f64::consts::TAU;
            let alpha = shape_pixel(&picture, pad + rx + rx * t.cos(), pad + ry + ry * t.sin())[3];
            if alpha > 200 {
                drawn += 1;
            } else if alpha == 0 {
                gaps += 1;
            }
        }
        (drawn, gaps)
    };
    let (solid, none) = outline(&shape);
    assert!(solid > 700 && none == 0, "a solid outline is drawn all round: {solid} {none}");
    assert_eq!(shape_pixel(&shape_picture(&shape), 73.0, 37.0)[3], 0, "not filled");
    shape.dash = LineDash::Dash;
    let (dashes, gaps) = outline(&shape);
    // Dashes of 4 widths and gaps of 3: about 4/7 drawn.
    assert!(dashes > 300 && gaps > 200, "dashed: {dashes} drawn, {gaps} gaps");
    shape.dash = LineDash::Dot;
    let (dots, dot_gaps) = outline(&shape);
    assert!(dots > 200 && dot_gaps > 200, "dotted: {dots} drawn, {dot_gaps} gaps");
    // A dashed rectangle has gaps along its sides too.
    let mut rect = drawn(ShapeKind::Rectangle, 2880, 1440);
    rect.stroke_twips = 40;
    rect.dash = LineDash::LongDash;
    let picture = shape_picture(&rect);
    let top: Vec<u8> = (0..140).map(|k| shape_pixel(&picture, 3.0 + f64::from(k), 1.0)[3]).collect();
    assert!(top.iter().filter(|a| **a > 200).count() > 50 && top.iter().filter(|a| **a == 0).count() > 20, "{top:?}");
}

#[test]
fn arrowheads_are_drawn_at_the_ends_of_lines() {
    use crate::rich::extras::Arrowhead;
    // A horizontal line, 72 points long and 1 point wide.
    let mut line = drawn(ShapeKind::Line, 1440, 0);
    line.head = Arrowhead::Oval;
    let no_tail = shape_picture(&line);
    line.tail = Arrowhead::Triangle;
    let arrows = shape_picture(&line);
    // The picture leaves room for the arrowheads (4.5 points for a 1-point line) around the line.
    let pad = arrow_size(1.0);
    assert!((pad - 4.5).abs() < 1e-9 && (arrows.points.0 - (72.0 + 2.0 * pad)).abs() < 1e-9, "{:?}", arrows.points);
    let at = |p: &layout::Picture, x: f64, y: f64| shape_pixel(p, x, y);
    // Beside the line near its end, inside the triangle (but outside the line itself).
    let (x, y) = (pad + 72.0 - 3.0, pad + 1.0);
    assert_eq!(at(&arrows, x, y)[3], 255, "triangle at the end");
    assert_eq!(at(&no_tail, x, y)[3], 0, "no arrowhead without one");
    // Beyond the tip nothing is drawn.
    assert_eq!(at(&arrows, pad + 72.0 + 1.0, pad)[3], 0, "nothing past the tip");
    // The oval is centred on the start.
    assert_eq!(at(&arrows, pad - 1.0, pad + 1.5)[3], 255, "oval at the start");
    assert_eq!(at(&arrows, pad + 36.0, pad + 1.5)[3], 0, "the line is still thin in the middle");
    // Open arrowheads are two strokes: the space between them is empty.
    line.tail = Arrowhead::Open;
    let open = shape_picture(&line);
    assert_eq!(at(&open, pad + 72.0 - 4.0, pad + 1.0)[3], 0, "open between its strokes");
    assert!(at(&open, pad + 72.0 - 4.4, pad + 2.2)[3] > 0, "open arrowhead stroke");
    // A shape's picture is placed so that its box (not its padding) is at the anchor.
    let mut s = State::default();
    s.blocks = vec![Block::Paragraph(paragraph(2, "Anchor"))];
    s.next_id = 10;
    line.position = Anchor { x_twips: 2000, y_twips: 400, wrap: Wrap::InFront, ..Anchor::default() };
    s.layout.shapes.push(line);
    let pictures = picture_items(&state_layout(&s).unwrap().pages[0]);
    assert!((pictures[0].0 - (100.0 - pad)).abs() < 0.01, "{pictures:?}");
}

#[test]
fn pattern_fills_draw_their_cells_in_the_foreground_and_background_colours() {
    use crate::rich::extras::FillPattern;
    let mut shape = drawn(ShapeKind::Rectangle, 1440, 720);
    shape.stroke = None;
    // Vertical lines one cell wide, every other cell.
    let pattern = FillPattern { cells: [0xAA; 8], fore: 0xFF0000, back: 0x0000FF };
    shape.fill = Some(pattern.average());
    shape.pattern = Some(pattern);
    let picture = shape_picture(&shape);
    // Cells are 0.75 point wide: the first column is foreground, the next background.
    let (first, second, third) = (shape_pixel(&picture, 0.375, 10.0), shape_pixel(&picture, 1.125, 10.0), shape_pixel(&picture, 1.875, 10.0));
    assert_eq!(first, [255, 0, 0, 255]);
    assert_eq!(second, [0, 0, 255, 255]);
    assert_eq!(third, [255, 0, 0, 255]);
    // Not the averaged colour anywhere inside.
    let purple = (0..picture.width * picture.height).filter(|k| picture.rgba[(*k * 4) as usize] == 128 && picture.rgba[(*k * 4 + 2) as usize] == 128).count();
    assert_eq!(purple, 0);
}

#[test]
fn word_art_warps_bend_the_text_inside_its_box() {
    use crate::rich::extras::TextWarp;
    let art = |warp: Option<TextWarp>| {
        let mut s = State::default();
        s.blocks = vec![Block::Paragraph(paragraph(10, "Anchor"))];
        s.next_id = 40;
        let mut text = paragraph(32, "WWWWWWWWWW");
        text.runs[0].style.color = Some(0x008000);
        s.layout.shapes.push(Shape {
            id: 31,
            anchor: 10,
            kind: ShapeKind::TextBox,
            position: Anchor { x_twips: 0, y_twips: 400, wrap: Wrap::InFront, ..Anchor::default() },
            width_twips: 5760,
            height_twips: 1440,
            paragraphs: vec![text],
            warp,
            ..Shape::default()
        });
        state_layout(&s).unwrap().pages.remove(0)
    };
    // Plain: the text box's text is text.
    let plain = art(None);
    assert!(texts(&plain).contains("WWWWWWWWWW"));
    for warp in [TextWarp::ArchUp, TextWarp::ArchDown, TextWarp::SlantUp, TextWarp::Wave, TextWarp::Inflate] {
        let page = art(Some(warp));
        assert!(!texts(&page).contains("WWWW"), "{warp:?}: drawn as outlines, not text");
        let picture = page
            .items
            .iter()
            .find_map(|i| match i {
                // The box's own frame is transparent: the warped text is the picture with ink.
                Item::Picture { w, h, picture, .. } if (*w - 288.0).abs() < 0.5 && (*h - 72.0).abs() < 0.5 && picture.rgba.chunks(4).any(|p| p[3] > 0) => {
                    Some(picture.clone())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{warp:?}: the warped text's picture"));
        // The topmost green pixel of a column near the left edge, in the middle and near the right edge.
        // (over the columns 6 points either side).
        let top = |x: f64| {
            let column = |x: f64| ((x.clamp(0.0, 288.0) / 288.0 * f64::from(picture.width)) as u32).min(picture.width - 1);
            (column(x - 6.0)..=column(x + 6.0))
                .filter_map(|px| {
                    (0..picture.height).find(|y| {
                        let i = ((y * picture.width + px) * 4) as usize;
                        picture.rgba[i + 3] > 128 && picture.rgba[i + 1] > 60 && picture.rgba[i] < 60
                    })
                })
                .min()
        };
        let (left, middle, right) = (top(6.0).expect("ink at the left"), top(144.0).expect("ink in the middle"), top(282.0).expect("ink at the right"));
        let slack = picture.height / 10;
        match warp {
            TextWarp::ArchUp => assert!(middle + slack < left && middle + slack < right, "{warp:?} {left} {middle} {right}"),
            TextWarp::ArchDown => assert!(middle > left + slack && middle > right + slack, "{warp:?} {left} {middle} {right}"),
            TextWarp::SlantUp => assert!(right + slack < left, "{warp:?} {left} {middle} {right}"),
            TextWarp::Inflate => assert!(middle + slack < left, "{warp:?} {left} {middle} {right}"),
            _ => assert!(left.abs_diff(right) + middle.abs_diff(left) > 0, "{warp:?}"),
        }
    }
}
