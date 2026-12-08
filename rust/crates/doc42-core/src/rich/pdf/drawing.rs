//! A text item drawn exactly as the PDF draws it, for hosts that draw printed pages themselves (the Pages view on
//! Linux and Windows): the outlines of its shaped glyphs in the face the PDF uses, at the glyphs' positions (right-
//! to-left runs in visual order), synthetic italic slanted and synthetic bold widened as in the PDF, colour glyphs
//! (sbix and CBDT bitmaps, COLR layers and gradients) as pictures, and the underline and strikethrough rules under the drawn glyphs.
use super::fonts::Face;
use super::layout::{Item, Picture, ASCENT, BOLD_WIDTH};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// A segment of a glyph outline in points from the text area's top-left corner (y grows downwards).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Move(f64, f64),
    Line(f64, f64),
    Cubic((f64, f64), (f64, f64), (f64, f64)),
    Close,
}

/// How a text item is drawn: its glyph outlines (one compound path filled with `color`; overlapping contours use
/// the non-zero rule in the PDF), colour glyphs as pictures, and rules as filled rectangles.
#[derive(Clone, Debug, Default)]
pub struct TextDrawing {
    pub color: [u8; 3],
    /// Outlines of every glyph, in visual order.
    pub outlines: Vec<Segment>,
    /// The PDF also strokes the outlines (synthetic bold), with this width in points.
    pub stroke: Option<f64>,
    /// Colour glyphs: x, y, width and height in points, and the picture.
    pub pictures: Vec<(f64, f64, f64, f64, Arc<Picture>)>,
    /// Underline and strikethrough: x, y, width and height in points.
    pub rules: Vec<(f64, f64, f64, f64)>,
}

/// A glyph's outline in font units (y up), cached by face and glyph.
fn outline(face: &'static Face, glyph: u16) -> Arc<Vec<Segment>> {
    static CACHE: OnceLock<Mutex<HashMap<(usize, u16), Arc<Vec<Segment>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(found) = cache.lock().ok().and_then(|c| c.get(&(face.id, glyph)).cloned()) {
        return found;
    }
    struct Builder(Vec<Segment>, (f64, f64));
    impl ttf_parser::OutlineBuilder for Builder {
        fn move_to(&mut self, x: f32, y: f32) {
            self.1 = (f64::from(x), f64::from(y));
            self.0.push(Segment::Move(self.1 .0, self.1 .1));
        }
        fn line_to(&mut self, x: f32, y: f32) {
            self.1 = (f64::from(x), f64::from(y));
            self.0.push(Segment::Line(self.1 .0, self.1 .1));
        }
        fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
            let (a, b) = self.1;
            let (x1, y1, x, y) = (f64::from(x1), f64::from(y1), f64::from(x), f64::from(y));
            let c1 = (a + (x1 - a) * 2.0 / 3.0, b + (y1 - b) * 2.0 / 3.0);
            let c2 = (x + (x1 - x) * 2.0 / 3.0, y + (y1 - y) * 2.0 / 3.0);
            self.0.push(Segment::Cubic(c1, c2, (x, y)));
            self.1 = (x, y);
        }
        fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
            let p = |x: f32, y: f32| (f64::from(x), f64::from(y));
            self.0.push(Segment::Cubic(p(x1, y1), p(x2, y2), p(x, y)));
            self.1 = p(x, y);
        }
        fn close(&mut self) {
            self.0.push(Segment::Close);
        }
    }
    let mut builder = Builder(Vec::new(), (0.0, 0.0));
    let shape = face.ttf.outline_glyph(ttf_parser::GlyphId(glyph), &mut builder).map(|_| builder.0).unwrap_or_default();
    let shape = Arc::new(shape);
    if let Ok(mut c) = cache.lock() {
        if c.len() > 65_536 {
            c.clear();
        }
        c.insert((face.id, glyph), shape.clone());
    }
    shape
}

/// The drawing of a text item (None for other items). Items made without glyphs are shaped as the PDF shapes them.
pub fn text_drawing(item: &Item) -> Option<TextDrawing> {
    let Item::Text { x, y, width, text, font, color, underline, strike, glyphs, .. } = item else { return None };
    let run = super::writer::glyph_run(item)?;
    let face = run.face;
    let size = font.size;
    let scale = if run.synthetic_bold { BOLD_WIDTH } else { 1.0 };
    let skew = if run.synthetic_italic { 0.2 } else { 0.0 };
    let s = size / face.units_per_em;
    let baseline = y + size * ASCENT;
    let mut out = TextDrawing { color: *color, stroke: run.synthetic_bold.then_some(size * 0.03), ..TextDrawing::default() };
    for g in &run.glyphs {
        let (gx, gy) = (x + g.x, baseline - g.dy);
        // Colour glyphs (sbix and CBDT bitmaps, COLR layers) as pictures, as the PDF draws them.
        if face.bitmap || face.color {
            if let Some((picture, bx, by, bw, bh)) = super::writer::bitmap(face, g.id, size) {
                out.pictures.push((gx + bx * size, gy - (by + bh) * size, bw * size, bh * size, picture));
                continue;
            }
        }
        let map = |(ux, uy): (f64, f64)| (gx + ux * s * scale + uy * s * skew, gy - uy * s);
        for segment in outline(face, g.id).iter() {
            out.outlines.push(match *segment {
                Segment::Move(a, b) => {
                    let (a, b) = map((a, b));
                    Segment::Move(a, b)
                }
                Segment::Line(a, b) => {
                    let (a, b) = map((a, b));
                    Segment::Line(a, b)
                }
                Segment::Cubic(p, q, r) => Segment::Cubic(map(p), map(q), map(r)),
                Segment::Close => Segment::Close,
            });
        }
    }
    let line = (size * 0.06).max(0.5);
    let (a, b) = match glyphs {
        Some(run) => run.ink(text).unwrap_or((0.0, 0.0)),
        None => (0.0, *width),
    };
    if b > a {
        if *underline {
            out.rules.push((x + a, y + size * 1.05, b - a, line));
        }
        if *strike {
            out.rules.push((x + a, y + size * 0.62, b - a, line));
        }
    }
    Some(out)
}
