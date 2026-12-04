//! Static slide pages in source order, using the same shapes and rich text as the editor.
use super::scene;
use crate::{office::DeckSource, PathSegment, SceneItem, SceneParagraph, SceneRun, TextAlign};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use ppt42_core::Presentation;
use std::fmt::Write;
use suite42_pdf_text::PdfFont;

mod text;

pub fn export(deck: &Presentation, source: Option<&DeckSource>) -> Result<Vec<u8>, String> {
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
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let mut kids = Vec::new();
    let mut typesetter = None;
    for (index, slide) in deck.slides().iter().enumerate().filter(|(_, s)| !s.hidden) {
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
        let mut items = scene::background_and_text(slide, deck.theme(), source);
        // ODP stores its object geometry directly in points. PPTX normalizes geometry to 720 × 405.
        let (sx, sy) = if matches!(source, Some(DeckSource::Odp(_))) {
            (1., 1.)
        } else {
            (size.0 / 720., size.1 / 405.)
        };
        let mut page = Page::new(&mut doc, (sx, sy));
        // The first item is the editor's background and border. The exported paper has no editor border.
        if let Some(SceneItem::Rect { fill, .. }) = items.first() {
            page.paint(*fill, "rg");
            writeln!(page.ops, "0 0 {:.6} {:.6} re f", size.0, size.1).unwrap();
        }
        writeln!(page.ops, "{sx:.8} 0 0 {:.8} 0 {:.6} cm", -sy, size.1).unwrap();
        for item in items.drain(1..) {
            page.draw(&item, &mut typesetter)?;
        }
        items.clear();
        for object in scene::decorations(source, slide)
            .iter()
            .chain(&slide.objects)
        {
            scene::draw_object(&mut items, object, false, false)
                .map_err(|e| format!("Slide {}: {e}", index + 1))?;
            for item in items.drain(..) {
                page.draw(&item, &mut typesetter)?;
            }
        }
        let id = page.finish(pages, size)?;
        kids.push(Object::Reference(id));
    }
    if kids.is_empty() {
        return Err("The presentation has no visible slides".into());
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

struct Page<'a> {
    doc: &'a mut Document,
    ops: String,
    images: Dictionary,
    scene_scale: (f64, f64),
    // Invisible, selectable Unicode text. The visible glyph outlines follow the shaped slide text.
    searchable: Vec<text::SearchLine>,
}

impl<'a> Page<'a> {
    fn new(doc: &'a mut Document, scene_scale: (f64, f64)) -> Self {
        Self {
            doc,
            ops: String::new(),
            images: Dictionary::new(),
            scene_scale,
            searchable: Vec::new(),
        }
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
    fn draw(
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
            SceneItem::Text { .. }
            | SceneItem::ClippedOffset { .. }
            | SceneItem::OpacityLayer { .. } => {
                return Err("Unsupported static slide drawing operation".into())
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
    fn finish(mut self, parent: ObjectId, (w, h): (f64, f64)) -> Result<ObjectId, String> {
        let mut resources = dictionary! {"XObject"=>self.images.clone()};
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
