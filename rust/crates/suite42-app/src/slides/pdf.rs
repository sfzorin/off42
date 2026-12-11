//! Static slide pages in source order, using the same shapes and rich text as the editor.
use super::scene;
use crate::{office::DeckSource, PathSegment, SceneFont, SceneItem, SceneParagraph, SceneRun, TextAlign};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use ppt42_core::Presentation;
use std::fmt::Write;
use suite42_pdf_text::PdfFont;

pub(crate) mod text;

/// Which pages a presentation PDF has: one page per slide, A4 notes pages (the slide above its speaker notes, which
/// continue on further pages) or A4 handouts with 1, 2, 3, 4, 6 or 9 framed slides per page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SlidePdfLayout {
    #[default]
    Slides,
    Notes,
    Handouts(usize),
}

/// Options of [`export_with`]: the page layout and whether hidden slides are included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlidePdfOptions {
    pub layout: SlidePdfLayout,
    pub hidden: bool,
}

const A4: (f64, f64) = (595.0, 842.0);
const NOTES_MARGIN: f64 = 54.0;
const NOTES_SIZE: f64 = 12.0;
const NOTES_LINE: f64 = 16.0;

pub fn export(deck: &Presentation, source: Option<&DeckSource>) -> Result<Vec<u8>, String> {
    export_with(deck, source, SlidePdfOptions::default())
}

/// The slide size in points and the scale from slide coordinates to points (PPTX geometry is normalized to
/// 720 × 405; ODP geometry is in points).
fn slide_geometry(source: Option<&DeckSource>) -> Result<((f64, f64), (f64, f64)), String> {
    let size = match source {
        Some(DeckSource::Pptx(s)) => s.size_points(),
        Some(DeckSource::Odp(s)) => s
            .size_points()
            .ok_or("The ODP page size is missing or unsupported")?,
        None => (720., 405.),
    };
    if ![size.0, size.1]
        .into_iter()
        .all(|v| v.is_finite() && v > 0. && v <= 14400.)
    {
        return Err("Unsupported PDF slide dimensions".into());
    }
    let scale = if matches!(source, Some(DeckSource::Odp(_))) {
        (1., 1.)
    } else {
        (size.0 / 720., size.1 / 405.)
    };
    Ok((size, scale))
}

/// Draws a slide with its top-left corner at `at` (PDF points from the page's bottom-left corner, so `at.1` is the
/// slide's top edge) scaled by `fit`. At (0, height) and fit 1 it fills a page of the slide's size.
#[allow(clippy::too_many_arguments)]
fn draw_slide(
    page: &mut Page<'_>,
    deck: &Presentation,
    index: usize,
    slide: &ppt42_core::Slide,
    source: Option<&DeckSource>,
    (size, (sx, sy)): ((f64, f64), (f64, f64)),
    at: (f64, f64),
    fit: f64,
    typesetter: &mut Option<text::Typesetter>,
) -> Result<(), String> {
    if let Some(source) = source {
        let problem = match source {
            DeckSource::Pptx(s) => s.unsupported_visual(slide.source_identity()),
            DeckSource::Odp(s) => s.unsupported_visual(slide.source_identity()),
        };
        if let Some(reason) = problem {
            return Err(format!(
                "Slide {} contains unsupported visual content: {reason}",
                index + 1
            ));
        }
    }
    let whole = at == (0., size.1) && fit == 1.;
    let mut items = scene::background_and_text(slide, deck.theme(), source);
    if !whole {
        writeln!(page.ops, "q").unwrap();
    }
    // The first item is the editor's background and border. The exported paper has no editor border.
    if let Some(SceneItem::Rect { fill, .. }) = items.first() {
        page.paint(*fill, "rg");
        writeln!(page.ops, "{:.6} {:.6} {:.6} {:.6} re f", at.0, at.1 - size.1 * fit, size.0 * fit, size.1 * fit).unwrap();
    }
    if whole {
        writeln!(page.ops, "{sx:.8} 0 0 {:.8} 0 {:.6} cm", -sy, size.1).unwrap();
    } else {
        writeln!(page.ops, "{:.8} 0 0 {:.8} {:.6} {:.6} cm", sx * fit, -sy * fit, at.0, at.1).unwrap();
        writeln!(page.ops, "0 0 {:.6} {:.6} re W n", size.0 / sx, size.1 / sy).unwrap();
    }
    for item in items.drain(1..) {
        page.draw(&item, typesetter)?;
    }
    items.clear();
    let pptx = source.and_then(DeckSource::pptx);
    for (object, own) in scene::decorations(source, slide)
        .iter()
        .map(|o| (o, false))
        .chain(slide.objects.iter().map(|o| (o, true)))
    {
        // Pictures of the source file draw the part of the image their PPTX crop shows.
        let crop = pptx.filter(|_| own).and_then(|s| s.picture_crop(slide.source_identity(), object.id));
        scene::draw_object_cropped(&mut items, object, false, false, crop)
            .map_err(|e| format!("Slide {}: {e}", index + 1))?;
        for item in items.drain(..) {
            page.draw(&item, typesetter)?;
        }
    }
    if !whole {
        writeln!(page.ops, "Q").unwrap();
    }
    Ok(())
}

/// A thin grey frame around a slide placed by [`draw_slide`].
fn frame(page: &mut Page<'_>, at: (f64, f64), size: (f64, f64)) {
    writeln!(page.ops, "q 0.6 G 0.5 w {:.4} {:.4} {:.4} {:.4} re S Q", at.0, at.1 - size.1, size.0, size.1).unwrap();
}

/// The presentation as a PDF in the chosen layout (see [`SlidePdfLayout`]); slides are drawn as vectors with the
/// same shapes and text as the editor.
pub fn export_with(deck: &Presentation, source: Option<&DeckSource>, options: SlidePdfOptions) -> Result<Vec<u8>, String> {
    let geometry = slide_geometry(source)?;
    let (size, scale) = geometry;
    let slides: Vec<(usize, &ppt42_core::Slide)> =
        deck.slides().iter().enumerate().filter(|(_, s)| options.hidden || !s.hidden).collect();
    if slides.is_empty() {
        return Err("The presentation has no visible slides".into());
    }
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let mut kids = Vec::new();
    let mut typesetter = None;
    match options.layout {
        SlidePdfLayout::Slides => {
            for (index, slide) in slides {
                let mut page = Page::new(&mut doc, scale);
                draw_slide(&mut page, deck, index, slide, source, geometry, (0., size.1), 1., &mut typesetter)?;
                kids.push(Object::Reference(page.finish(pages, size)?));
            }
        }
        SlidePdfLayout::Handouts(count) => {
            let columns: usize = match count {
                1 | 2 => 1,
                3 | 4 | 6 => 2,
                9 => 3,
                _ => return Err("Invalid handout count".into()),
            };
            let rows = count.div_ceil(columns);
            let (margin, gap) = (40.0, 24.0);
            let cell_width = (A4.0 - 2.0 * margin - (columns - 1) as f64 * gap) / columns as f64;
            let cell_height = (A4.1 - 2.0 * margin - (rows - 1) as f64 * gap) / rows as f64;
            let fit = (cell_width / size.0).min(cell_height / size.1);
            let (width, height) = (size.0 * fit, size.1 * fit);
            for group in slides.chunks(count) {
                let mut page = Page::new(&mut doc, scale);
                for (slot, (index, slide)) in group.iter().enumerate() {
                    let x = margin + (slot % columns) as f64 * (cell_width + gap) + (cell_width - width) / 2.0;
                    let top = A4.1 - margin - (slot / columns) as f64 * (cell_height + gap) - (cell_height - height) / 2.0;
                    draw_slide(&mut page, deck, *index, slide, source, geometry, (x, top), fit, &mut typesetter)?;
                    frame(&mut page, (x, top), (width, height));
                }
                kids.push(Object::Reference(page.finish(pages, A4)?));
            }
        }
        SlidePdfLayout::Notes => {
            let note_width = A4.0 - 2.0 * NOTES_MARGIN;
            let fit = (note_width / size.0).min((A4.1 * 0.42) / size.1);
            let (width, height) = (size.0 * fit, size.1 * fit);
            let font = SceneFont { family: "Noto Sans".into(), points: NOTES_SIZE, bold: false, italic: false, underline: false };
            for (index, slide) in slides {
                let lines = typesetter.get_or_insert_with(text::Typesetter::new).wrap_lines(&slide.notes, &font, note_width);
                let mut remaining = lines.as_slice();
                let mut first = true;
                loop {
                    let mut page = Page::new(&mut doc, scale);
                    let top = if first {
                        let at = ((A4.0 - width) / 2.0, A4.1 - NOTES_MARGIN);
                        draw_slide(&mut page, deck, index, slide, source, geometry, at, fit, &mut typesetter)?;
                        frame(&mut page, at, (width, height));
                        NOTES_MARGIN + height + 28.0
                    } else {
                        NOTES_MARGIN
                    };
                    let capacity = (((A4.1 - NOTES_MARGIN - top) / NOTES_LINE) as usize).max(1);
                    let (shown, rest) = remaining.split_at(remaining.len().min(capacity));
                    // Notes and the slide number are set in page points from the top-left corner.
                    page.scene_scale = (1., 1.);
                    writeln!(page.ops, "q 1 0 0 -1 0 {:.4} cm", A4.1).unwrap();
                    for (k, line) in shown.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
                        page.draw(
                            &SceneItem::TextBox {
                                x: NOTES_MARGIN,
                                y: top + k as f64 * NOTES_LINE,
                                width: note_width,
                                height: NOTES_LINE * 1.5,
                                text: line.clone(),
                                color: [0, 0, 0],
                                font: font.clone(),
                                align: TextAlign::Left,
                                wrap: false,
                            },
                            &mut typesetter,
                        )?;
                    }
                    page.draw(
                        &SceneItem::TextBox {
                            x: NOTES_MARGIN,
                            y: A4.1 - 36.0,
                            width: note_width,
                            height: NOTES_LINE * 1.5,
                            text: (index + 1).to_string(),
                            color: [96, 96, 96],
                            font: SceneFont { points: 10.0, ..font.clone() },
                            align: TextAlign::Right,
                            wrap: false,
                        },
                        &mut typesetter,
                    )?;
                    writeln!(page.ops, "Q").unwrap();
                    kids.push(Object::Reference(page.finish(pages, A4)?));
                    if rest.is_empty() {
                        break;
                    }
                    first = false;
                    remaining = rest;
                }
            }
        }
    }
    doc.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages","Count"=>kids.len() as i64,"Kids"=>kids}.into(),
    );
    let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    doc.trailer.set("Root", catalog);
    let mut output = Vec::new();
    doc.save_to(&mut output).map_err(|e| e.to_string())?;
    Ok(output)
}

/// One PDF page drawn from scene items (slides here, print jobs in `crate::print_pdf`).
pub(crate) struct Page<'a> {
    doc: &'a mut Document,
    ops: String,
    images: Dictionary,
    /// Constant-opacity graphics states of `SceneItem::OpacityLayer`s, and the opacity in effect.
    states: Dictionary,
    opacity: f64,
    scene_scale: (f64, f64),
    // Invisible, selectable Unicode text. The visible glyph outlines follow the shaped slide text.
    searchable: Vec<text::SearchLine>,
}

impl<'a> Page<'a> {
    pub(crate) fn new(doc: &'a mut Document, scene_scale: (f64, f64)) -> Self {
        Self {
            doc,
            ops: String::new(),
            images: Dictionary::new(),
            states: Dictionary::new(),
            opacity: 1.,
            scene_scale,
            searchable: Vec::new(),
        }
    }
    /// Raw content-stream operators (a print page's origin and clip).
    pub(crate) fn push_ops(&mut self, ops: &str) {
        self.ops.push_str(ops);
    }
    fn paint(&mut self, rgb: [u8; 3], operator: &str) {
        let [r, g, b] = rgb.map(|v| f64::from(v) / 255.);
        writeln!(self.ops, "{r:.4} {g:.4} {b:.4} {operator}").unwrap();
    }
    fn style(&mut self, fill: Option<[u8; 3]>, stroke: Option<[u8; 3]>) -> &'static str {
        if let Some(color) = fill {
            self.paint(color, "rg");
        }
        if let Some(color) = stroke {
            self.paint(color, "RG");
        }
        match (fill, stroke) {
            (Some(_), Some(_)) => "B*",
            (Some(_), None) => "f*",
            (None, Some(_)) => "S",
            _ => "n",
        }
    }
    pub(crate) fn draw(
        &mut self,
        item: &SceneItem,
        typesetter: &mut Option<text::Typesetter>,
    ) -> Result<(), String> {
        let out = &mut self.ops;
        match item {
            SceneItem::Rect {
                x,
                y,
                width,
                height,
                fill,
                stroke,
            } => {
                let op = self.style(Some(*fill), Some(*stroke));
                writeln!(self.ops, "{x:.5} {y:.5} {width:.5} {height:.5} re {op}").unwrap();
            }
            SceneItem::Ellipse {
                x,
                y,
                width,
                height,
                fill,
                stroke,
            } => {
                let op = self.style(*fill, *stroke);
                let (rx, ry) = (width / 2., height / 2.);
                let (cx, cy) = (x + rx, y + ry);
                self.ops.push_str("q\n");
                writeln!(self.ops, "{:.5} {:.5} m", cx + rx, cy).unwrap();
                // Four cubic segments keep the line width independent of the ellipse dimensions.
                let k = 0.552284749831;
                for (a, b, c, d, e, f) in [
                    (1., k, k, 1., 0., 1.),
                    (-k, 1., -1., k, -1., 0.),
                    (-1., -k, -k, -1., 0., -1.),
                    (k, -1., 1., -k, 1., 0.),
                ] {
                    writeln!(
                        self.ops,
                        "{:.5} {:.5} {:.5} {:.5} {:.5} {:.5} c",
                        cx + a * rx,
                        cy + b * ry,
                        cx + c * rx,
                        cy + d * ry,
                        cx + e * rx,
                        cy + f * ry
                    )
                    .unwrap();
                }
                writeln!(self.ops, "h {op} Q").unwrap();
            }
            SceneItem::VectorPath {
                segments,
                fill,
                stroke,
            } => {
                let op = self.style(*fill, *stroke);
                for segment in segments {
                    match segment {
                        PathSegment::Move(p) => writeln!(self.ops, "{:.5} {:.5} m", p.x, p.y),
                        PathSegment::Line(p) => writeln!(self.ops, "{:.5} {:.5} l", p.x, p.y),
                        PathSegment::Cubic(a, b, c) => writeln!(
                            self.ops,
                            "{:.5} {:.5} {:.5} {:.5} {:.5} {:.5} c",
                            a.x, a.y, b.x, b.y, c.x, c.y
                        ),
                        PathSegment::Close => writeln!(self.ops, "h"),
                    }
                    .unwrap();
                }
                writeln!(self.ops, "{op}").unwrap();
            }
            SceneItem::Path {
                points,
                color,
                closed,
            } => {
                self.paint(*color, "RG");
                for (i, p) in points.iter().enumerate() {
                    writeln!(
                        self.ops,
                        "{:.5} {:.5} {}",
                        p.x,
                        p.y,
                        if i == 0 { "m" } else { "l" }
                    )
                    .unwrap();
                }
                self.ops.push_str(if *closed { "h S\n" } else { "S\n" });
            }
            SceneItem::Transform {
                center,
                degrees,
                items,
            } => {
                let (s, c) = degrees.to_radians().sin_cos();
                let (x, y) = (center.x, center.y);
                writeln!(
                    out,
                    "q {c:.8} {s:.8} {:.8} {c:.8} {:.8} {:.8} cm",
                    -s,
                    x - c * x + s * y,
                    y - s * x - c * y
                )
                .unwrap();
                for i in items {
                    self.draw(i, typesetter)?;
                }
                self.ops.push_str("Q\n");
            }
            SceneItem::ImageScaled {
                x,
                y,
                width,
                height,
                pixel_width,
                pixel_height,
                rgba,
            } => self.image(
                (*x, *y, *width, *height),
                (*pixel_width, *pixel_height),
                rgba,
            )?,
            SceneItem::Image {
                x,
                y,
                width,
                height,
                rgba,
            } => self.image(
                (*x, *y, f64::from(*width), f64::from(*height)),
                (*width, *height),
                rgba,
            )?,
            SceneItem::TextBox {
                x,
                y,
                width,
                height,
                text,
                font,
                color,
                align,
                wrap,
            } => {
                if !text.is_empty() {
                    let paragraphs = [SceneParagraph {
                        runs: vec![SceneRun {
                            text: text.clone(),
                            font: font.clone(),
                            color: *color,
                        }],
                        align: *align,
                        bullet: false,
                    }];
                    typesetter.get_or_insert_with(text::Typesetter::new).draw(
                        self,
                        (*x, *y, *width, *height),
                        &paragraphs,
                        *wrap,
                    )?;
                }
            }
            SceneItem::RichText {
                x,
                y,
                width,
                height,
                paragraphs,
            } => {
                typesetter.get_or_insert_with(text::Typesetter::new).draw(
                    self,
                    (*x, *y, *width, *height),
                    paragraphs,
                    true,
                )?;
            }
            // A label at its top-left corner in the hosts' 12-point interface type, on one line.
            SceneItem::Text { x, y, text, color } => {
                if !text.is_empty() {
                    let paragraphs = [SceneParagraph {
                        runs: vec![SceneRun {
                            text: text.clone(),
                            font: SceneFont {
                                family: "Noto Sans".into(),
                                points: 12.,
                                bold: false,
                                italic: false,
                                underline: false,
                            },
                            color: *color,
                        }],
                        align: TextAlign::Left,
                        bullet: false,
                    }];
                    typesetter.get_or_insert_with(text::Typesetter::new).draw(
                        self,
                        (*x, *y, 14_400., 18.),
                        &paragraphs,
                        false,
                    )?;
                }
            }
            SceneItem::ClippedOffset { clip, offset, items } => {
                writeln!(
                    self.ops,
                    "q {:.5} {:.5} {:.5} {:.5} re W n 1 0 0 1 {:.5} {:.5} cm",
                    clip.x, clip.y, clip.width, clip.height, offset.x, offset.y
                )
                .unwrap();
                for i in items {
                    self.draw(i, typesetter)?;
                }
                self.ops.push_str("Q\n");
            }
            SceneItem::OpacityLayer { opacity, items, .. } => {
                let outer = self.opacity;
                self.opacity = outer * f64::from(*opacity) / 255.;
                let name = format!("GS{}", self.states.len());
                let alpha = Object::Real(self.opacity as f32);
                self.states.set(
                    name.as_bytes(),
                    dictionary! {"Type"=>"ExtGState","ca"=>alpha.clone(),"CA"=>alpha},
                );
                writeln!(self.ops, "q /{name} gs").unwrap();
                let drawn = items.iter().try_for_each(|i| self.draw(i, typesetter));
                self.ops.push_str("Q\n");
                self.opacity = outer;
                drawn?;
            }
        }
        Ok(())
    }
    fn image(
        &mut self,
        rect: (f64, f64, f64, f64),
        pixels: (u32, u32),
        rgba: &[u8],
    ) -> Result<(), String> {
        let (w, h) = pixels;
        let mut dict = dictionary! {"Type"=>"XObject","Subtype"=>"Image","Width"=>i64::from(w),"Height"=>i64::from(h),"BitsPerComponent"=>8,"ColorSpace"=>"DeviceRGB"};
        let mut rgb = Vec::new();
        let mut alpha = Vec::new();
        for p in rgba.chunks_exact(4) {
            rgb.extend_from_slice(&p[..3]);
            alpha.push(p[3]);
        }
        if alpha.iter().any(|a| *a != 255) {
            let mut mask = dict.clone();
            mask.set("ColorSpace", "DeviceGray");
            dict.set("SMask", self.stream(mask, alpha));
        }
        let id = self.stream(dict, rgb);
        let name = format!("Im{}", self.images.len());
        self.images.set(name.as_bytes(), id);
        let (x, y, width, height) = rect;
        writeln!(
            self.ops,
            "q {width:.5} 0 0 {:.5} {x:.5} {:.5} cm /{name} Do Q",
            -height,
            y + height
        )
        .unwrap();
        Ok(())
    }
    fn stream(&mut self, dict: Dictionary, bytes: Vec<u8>) -> ObjectId {
        let mut stream = Stream::new(dict, bytes);
        let _ = stream.compress();
        self.doc.add_object(stream)
    }
    pub(crate) fn finish(mut self, parent: ObjectId, (w, h): (f64, f64)) -> Result<ObjectId, String> {
        let mut resources = dictionary! {"XObject"=>self.images.clone()};
        if !self.states.is_empty() {
            resources.set("ExtGState", self.states.clone());
        }
        if !self.searchable.is_empty() {
            let chars: String = self.searchable.iter().map(|l| l.text.as_str()).collect();
            let f = PdfFont::embed_invisible_subset(self.doc, &chars)?;
            resources.set("Font", dictionary! {"F0"=>f.id});
            let mut encoded = String::with_capacity(self.ops.len());
            let mut previous = 0;
            for line in &self.searchable {
                encoded.push_str(&self.ops[previous..line.offset]);
                previous = line.offset;
                let natural: f32 = line
                    .text
                    .chars()
                    .map(|c| f.chars[&c].2 as f32 * line.size / 1000.)
                    .sum();
                let scale = if natural > 0. {
                    line.width / natural * 100.
                } else {
                    100.
                };
                writeln!(
                    encoded,
                    "BT /F0 {:.5} Tf 3 Tr {scale:.5} Tz 1 0 0 -1 {:.5} {:.5} Tm <{}> Tj ET",
                    line.size,
                    line.x,
                    line.y,
                    f.encode(&line.text)?
                )
                .unwrap();
            }
            encoded.push_str(&self.ops[previous..]);
            self.ops = encoded;
        }
        let content = std::mem::take(&mut self.ops).into_bytes();
        let stream = self.stream(Dictionary::new(), content);
        Ok(self.doc.add_object(dictionary!{"Type"=>"Page","Parent"=>parent,"MediaBox"=>vec![0.into(),0.into(),Object::Real(w as f32),Object::Real(h as f32)],"Resources"=>resources,"Contents"=>stream}))
    }
}
