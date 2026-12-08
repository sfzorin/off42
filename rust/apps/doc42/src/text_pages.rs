//! Pages of a text, source or Markdown/HTML file as printed: one layout for the Pages view on both hosts, for
//! printing (scenes in points, as the Windows host prints them) and for Export as PDF. The layout and the PDF come
//! from DOC42's shared print layout (doc42-core `rich::pdf`), which also writes formatted documents as PDF: text
//! files are set in body text (Noto Sans metrics, the font embedded in the PDF), source files monospaced without
//! paragraph spacing (Courier in the PDF), Markdown/HTML through the rich importer's paragraphs, tables and pictures.
//! Text is drawn from the layout's shaped glyphs (`rich::pdf::drawing`): the outlines of the faces the PDF embeds,
//! at the PDF's glyph positions, right-to-left runs in visual order, so the Pages view shows what Export as PDF
//! writes.
use doc42_core::rich::pdf::{self as print, layout as core};
use doc42_core::rich::{PageSettings, State};
use suite42_app::{CanvasScene, PathSegment, Point, PrintGeometry, PrintPage, SceneFont, SceneItem, TextAlign, Viewport};

pub(crate) use core::{Item, Layout, Piece};

const MONO_FAMILY: &str = "Courier New";
const BODY_FAMILY: &str = "Noto Sans";

/// A plain-text or source file: one paragraph per line; source monospaced, text in body type.
pub(crate) fn text_pieces(text: &str, mono: bool) -> Vec<Piece> {
    core::text_pieces(text, mono)
}

/// A rich document's body (Markdown/HTML through the rich importer).
pub(crate) fn state_pieces(state: &State, _content_width: f64) -> Vec<Piece> {
    print::state_pieces(state)
}

/// Lay out pieces on pages of `page`.
pub(crate) fn layout(pieces: &[Piece], page: &PageSettings) -> Layout {
    core::layout_pieces(pieces.to_vec(), page)
}

pub(crate) fn geometry(page: &PageSettings) -> PrintGeometry {
    let page = core::usable(page);
    let i = |v: u32| i32::try_from(v).unwrap_or(i32::MAX);
    PrintGeometry {
        width_twips: i(page.width_twips),
        height_twips: i(page.height_twips),
        margin_left_twips: i(page.margin_left),
        margin_top_twips: i(page.margin_top),
        margin_right_twips: i(page.margin_right),
        margin_bottom_twips: i(page.margin_bottom),
    }
}

/// Pages as scenes in points from the text area's corner, for the Pages view and printing.
pub(crate) fn print_pages(layout: &Layout) -> Vec<PrintPage> {
    layout
        .pages
        .iter()
        .map(|page| PrintPage {
            geometry: geometry(&page.page),
            scene: CanvasScene { viewport: Viewport::default(), items: page_scene(&page.items) },
        })
        .collect()
}

/// The items of a page as scene items. The glyph outlines of consecutive text items on one line in one colour
/// are drawn as one path.
fn page_scene(items: &[Item]) -> Vec<SceneItem> {
    let mut out = Vec::new();
    // The line being collected: its top, colour, whether it is stroked too, and its outline.
    let mut line: Option<(f64, [u8; 3], bool, Vec<PathSegment>)> = None;
    let flush = |line: &mut Option<(f64, [u8; 3], bool, Vec<PathSegment>)>, out: &mut Vec<SceneItem>| {
        if let Some((_, color, stroked, segments)) = line.take().filter(|l| !l.3.is_empty()) {
            out.push(SceneItem::VectorPath { segments, fill: Some(color), stroke: stroked.then_some(color) });
        }
    };
    for item in items {
        let Some(drawing) = print::drawing::text_drawing(item) else {
            flush(&mut line, &mut out);
            out.extend(scene_items(item));
            continue;
        };
        let Item::Text { y, .. } = item else { continue };
        let stroked = drawing.stroke.is_some();
        if !line.as_ref().is_some_and(|(top, color, s, _)| (top - y).abs() < 0.01 && *color == drawing.color && *s == stroked) {
            flush(&mut line, &mut out);
            line = Some((*y, drawing.color, stroked, Vec::new()));
        }
        if let Some((_, _, _, segments)) = line.as_mut() {
            segments.extend(drawing.outlines.iter().map(|s| match *s {
                print::drawing::Segment::Move(x, y) => PathSegment::Move(Point { x, y }),
                print::drawing::Segment::Line(x, y) => PathSegment::Line(Point { x, y }),
                print::drawing::Segment::Cubic(a, b, c) => {
                    PathSegment::Cubic(Point { x: a.0, y: a.1 }, Point { x: b.0, y: b.1 }, Point { x: c.0, y: c.1 })
                }
                print::drawing::Segment::Close => PathSegment::Close,
            }));
        }
        for (x, y, width, height, picture) in &drawing.pictures {
            out.push(SceneItem::ImageScaled {
                x: *x,
                y: *y,
                width: *width,
                height: *height,
                pixel_width: picture.width,
                pixel_height: picture.height,
                rgba: picture.rgba.clone(),
            });
        }
        for (x, y, width, height) in &drawing.rules {
            out.push(SceneItem::Rect { x: *x, y: *y, width: *width, height: *height, fill: drawing.color, stroke: drawing.color });
        }
    }
    flush(&mut line, &mut out);
    out
}

/// A page item as scene items; text the print layout could not shape is drawn by the host in the body or
/// monospaced family.
fn scene_items(item: &Item) -> Vec<SceneItem> {
    match item {
        Item::Text { x, y, width, text, font, color, underline, strike, .. } => {
            let mut out = vec![SceneItem::TextBox {
                x: *x,
                y: *y,
                width: width + font.size,
                height: font.size * core::LEADING,
                text: text.trim_end().to_owned(),
                color: *color,
                font: SceneFont {
                    family: if font.mono { MONO_FAMILY } else { BODY_FAMILY }.into(),
                    points: font.size,
                    bold: font.bold,
                    italic: font.italic,
                    underline: *underline,
                },
                align: TextAlign::Left,
                wrap: false,
            }];
            if *strike {
                let h = (font.size * 0.06).max(0.5);
                out.push(SceneItem::Rect { x: *x, y: y + font.size * 0.62, width: *width, height: h, fill: *color, stroke: *color });
            }
            out
        }
        Item::Fill { x, y, w, h, color } => vec![SceneItem::Rect { x: *x, y: *y, width: *w, height: *h, fill: *color, stroke: *color }],
        Item::Picture { x, y, w, h, picture } => vec![SceneItem::ImageScaled {
            x: *x,
            y: *y,
            width: *w,
            height: *h,
            pixel_width: picture.width,
            pixel_height: picture.height,
            rgba: picture.rgba.clone(),
        }],
    }
}

/// The layout as a PDF (see doc42-core `rich::pdf`).
pub(crate) fn pdf(layout: &Layout, title: &str) -> Result<Vec<u8>, String> {
    print::layout_pdf(layout, &print::PdfOptions::titled(title).with_now_local()).map_err(|e| e.to_string())
}
