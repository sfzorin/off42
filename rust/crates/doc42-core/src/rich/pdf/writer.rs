//! A laid-out document as PDF: shaped text in subsets of the faces the layout used (every font embedded, with
//! subset-prefixed names and ToUnicode maps, so copied text is the document's text in logical order), synthesised
//! bold drawn with a stroke and widened as the layout measured it, synthesised italic slanted, colour emoji as
//! images over invisible text, rules, fills and cell borders as filled rectangles, pictures as images (baseline JPEG
//! passed through), links as URI links and headings as bookmarks.
use super::colr;
use super::fonts::Face;
use super::layout::{self, GlyphRun, Heading, Item, Layout, Picture, ASCENT, BOLD_WIDTH, LEADING};
use lopdf::{dictionary, Document, Object, ObjectId, Stream, StringFormat};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::sync::Arc;
use suite42_pdf_text::glyphs::{embed_glyphs, outline_path, GlyphSet};

/// Document information for the PDF's metadata.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub title: String,
    pub author: String,
    pub subject: String,
}

fn colour(c: [u8; 3], op: &str) -> String {
    format!("{:.3} {:.3} {:.3} {op}\n", f64::from(c[0]) / 255.0, f64::from(c[1]) / 255.0, f64::from(c[2]) / 255.0)
}

/// Text for PDF metadata: PDFDocEncoding when ASCII, otherwise UTF-16BE with a byte-order mark.
fn text_string(text: &str) -> Object {
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    if clean.is_ascii() {
        Object::string_literal(clean)
    } else {
        let mut bytes = vec![0xFE, 0xFF];
        for unit in clean.encode_utf16() {
            bytes.extend(unit.to_be_bytes());
        }
        Object::String(bytes, StringFormat::Hexadecimal)
    }
}

/// Link targets a PDF viewer may open.
fn external(link: &str) -> bool {
    let lower = link.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")) && link.is_ascii() && !link.chars().any(char::is_control)
}

/// Glyph sets of the faces used, by face id.
#[derive(Default)]
struct Fonts {
    sets: BTreeMap<usize, (&'static Face, GlyphSet)>,
}

impl Fonts {
    fn code(&mut self, face: &'static Face, glyph: u16, text: &str) -> u16 {
        self.sets.entry(face.id).or_insert_with(|| (face, GlyphSet::new())).1.add(glyph, text)
    }
}

/// Glyph images (colour emoji), by face, glyph and pixels per em.
type Bitmaps = HashMap<(usize, u16, u16), Option<(Arc<Picture>, f64, f64, f64, f64)>>;

/// The picture of a colour glyph at about `size` points (sbix and CBDT bitmaps, COLR layers) and its left, bottom,
/// width and height in ems; None for glyphs drawn as outlines.
pub(super) fn bitmap(face: &Face, glyph: u16, size: f64) -> Option<(Arc<Picture>, f64, f64, f64, f64)> {
    if face.color {
        return super::colr::colour_glyph(face, glyph, size);
    }
    if !face.bitmap {
        return None;
    }
    let ppem = (size * 4.0).clamp(32.0, 256.0) as u16;
    if let Some(image) = face.sbix_image(glyph, ppem) {
        let decoded = image::load_from_memory(&image.data).ok()?.to_rgba8();
        let decoded = if image.flip { image::imageops::flip_horizontal(&decoded) } else { decoded };
        let em = f64::from(image.ppem.max(1));
        let (w, h) = (decoded.width(), decoded.height());
        let picture = Picture { width: w, height: h, rgba: decoded.into_raw(), points: (0.0, 0.0), jpeg: None };
        return Some((Arc::new(picture), f64::from(image.x) / em, f64::from(image.y) / em, f64::from(w) / em, f64::from(h) / em));
    }
    let raster = face.ttf.glyph_raster_image(ttf_parser::GlyphId(glyph), ppem)?;
    if !matches!(raster.format, ttf_parser::RasterImageFormat::PNG) {
        return None;
    }
    let decoded = image::load_from_memory_with_format(raster.data, image::ImageFormat::Png).ok()?.to_rgba8();
    let em = f64::from(raster.pixels_per_em.max(1));
    let picture = Picture { width: decoded.width(), height: decoded.height(), rgba: decoded.into_raw(), points: (0.0, 0.0), jpeg: None };
    Some((Arc::new(picture), f64::from(raster.x) / em, f64::from(raster.y) / em, f64::from(raster.width) / em, f64::from(raster.height) / em))
}

/// Glyphs of a text item; items made without them (by hosts) are shaped here.
pub(super) fn glyph_run(item: &Item) -> Option<Arc<GlyphRun>> {
    match item {
        Item::Text { glyphs: Some(run), .. } => Some(run.clone()),
        Item::Text { text, font, x, y, color, .. } => match layout::text_item(text, *font, *x, *y, *color) {
            Item::Text { glyphs, .. } => glyphs,
            _ => None,
        },
        _ => None,
    }
}

struct PageContent {
    bytes: Vec<u8>,
    xobjects: lopdf::Dictionary,
    annotations: Vec<ObjectId>,
    size: (f64, f64),
}

pub fn pdf(layout: &Layout, info: &Info) -> Result<Vec<u8>, String> {
    let mut doc = Document::with_version("1.7");
    let fonts_id = doc.new_object_id();
    let pages_id = doc.new_object_id();
    let mut fonts = Fonts::default();
    let mut bitmaps: Bitmaps = HashMap::new();
    let mut pictures: HashMap<*const Picture, (String, ObjectId)> = HashMap::new();
    let mut contents = Vec::with_capacity(layout.pages.len());
    for page in &layout.pages {
        contents.push(page_content(&mut doc, page, &mut fonts, &mut bitmaps, &mut pictures)?);
    }
    // Every face as a subset of the glyphs the pages draw.
    let mut font_dict = lopdf::Dictionary::new();
    for (id, (face, set)) in &fonts.sets {
        if set.is_empty() {
            continue;
        }
        let outlines = face.embeddable && !face.bitmap;
        let font = embed_glyphs(&mut doc, &face.ttf, set, &face.postscript, outlines)?;
        font_dict.set(format!("F{id}"), font);
    }
    doc.objects.insert(fonts_id, Object::Dictionary(font_dict));
    let mut kids = Vec::new();
    for content in contents {
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.bytes));
        let mut dict = dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), Object::Real(content.size.0 as f32), Object::Real(content.size.1 as f32)],
            "Contents" => content_id,
            "Resources" => dictionary! {"Font" => fonts_id, "XObject" => content.xobjects},
        };
        if !content.annotations.is_empty() {
            dict.set("Annots", content.annotations.into_iter().map(Object::Reference).collect::<Vec<_>>());
        }
        kids.push(doc.add_object(dict));
    }
    let count = kids.len() as i64;
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! {"Type" => "Pages", "Kids" => kids.iter().copied().map(Object::Reference).collect::<Vec<_>>(), "Count" => count}));
    let mut catalog = dictionary! {"Type" => "Catalog", "Pages" => pages_id};
    if let Some(outlines) = outline(&mut doc, layout, &kids) {
        catalog.set("Outlines", outlines);
        catalog.set("PageMode", "UseOutlines");
    }
    let catalog = doc.add_object(catalog);
    doc.trailer.set("Root", catalog);
    let mut meta = dictionary! {"Title" => text_string(&info.title), "Producer" => Object::string_literal("off42 DOC42")};
    if !info.author.trim().is_empty() {
        meta.set("Author", text_string(&info.author));
    }
    if !info.subject.trim().is_empty() {
        meta.set("Subject", text_string(&info.subject));
    }
    let meta = doc.add_object(meta);
    doc.trailer.set("Info", meta);
    doc.compress();
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Bookmarks of the layout's headings, nested by level; None without headings.
fn outline(doc: &mut Document, layout: &Layout, pages: &[ObjectId]) -> Option<ObjectId> {
    let headings: Vec<&Heading> = layout.outline.iter().filter(|h| h.page < pages.len()).collect();
    if headings.is_empty() {
        return None;
    }
    let root = doc.new_object_id();
    let ids: Vec<ObjectId> = headings.iter().map(|_| doc.new_object_id()).collect();
    // Parent of each heading: the nearest earlier heading of a lower level.
    let mut parent: Vec<Option<usize>> = vec![None; headings.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (k, h) in headings.iter().enumerate() {
        while stack.last().is_some_and(|&p| headings[p].level >= h.level) {
            stack.pop();
        }
        parent[k] = stack.last().copied();
        stack.push(k);
    }
    let children = |p: Option<usize>| -> Vec<usize> { (0..headings.len()).filter(|k| parent[*k] == p).collect() };
    let descendants = |k: usize| -> i64 {
        let mut n = 0;
        let mut todo = vec![k];
        while let Some(x) = todo.pop() {
            for c in (0..headings.len()).filter(|c| parent[*c] == Some(x)) {
                n += 1;
                todo.push(c);
            }
        }
        n
    };
    for (k, h) in headings.iter().enumerate() {
        let siblings = children(parent[k]);
        let at = siblings.iter().position(|s| *s == k).unwrap_or(0);
        let page = &layout.pages[h.page];
        let (_, page_h) = page.size_points();
        let (_, top) = page.origin_points();
        let mut dict = dictionary! {
            "Title" => text_string(&h.title),
            "Parent" => parent[k].map_or(root, |p| ids[p]),
            "Dest" => vec![Object::Reference(pages[h.page]), "XYZ".into(), Object::Null, Object::Real((page_h - top - h.y + 4.0) as f32), Object::Null],
        };
        if at > 0 {
            dict.set("Prev", ids[siblings[at - 1]]);
        }
        if let Some(next) = siblings.get(at + 1) {
            dict.set("Next", ids[*next]);
        }
        let kids = children(Some(k));
        if let (Some(first), Some(last)) = (kids.first(), kids.last()) {
            dict.set("First", ids[*first]);
            dict.set("Last", ids[*last]);
            // Open to the second level.
            let count = descendants(k);
            dict.set("Count", if h.level == 0 { count } else { -count });
        }
        doc.objects.insert(ids[k], Object::Dictionary(dict));
    }
    let top = children(None);
    let visible: i64 = top.iter().map(|k| 1 + if headings[*k].level == 0 { descendants(*k) } else { 0 }).sum();
    doc.objects.insert(
        root,
        Object::Dictionary(dictionary! {"Type" => "Outlines", "First" => ids[top[0]], "Last" => ids[*top.last().expect("a heading")], "Count" => visible}),
    );
    Some(root)
}

fn page_content(
    doc: &mut Document,
    page: &layout::Page,
    fonts: &mut Fonts,
    bitmaps: &mut Bitmaps,
    pictures: &mut HashMap<*const Picture, (String, ObjectId)>,
) -> Result<PageContent, String> {
    let (page_w, page_h) = page.size_points();
    let (left, top) = page.origin_points();
    let mut content = String::new();
    let mut xobjects = lopdf::Dictionary::new();
    let mut annotations = Vec::new();
    let fill = |content: &mut String, x: f64, y: f64, w: f64, h: f64, c: [u8; 3]| {
        content.push_str(&colour(c, "rg"));
        let _ = writeln!(content, "{:.2} {:.2} {:.2} {:.2} re f", left + x, page_h - top - y - h, w, h);
    };
    let mut image = |doc: &mut Document, xobjects: &mut lopdf::Dictionary, picture: &Arc<Picture>| -> String {
        let key = Arc::as_ptr(picture);
        let count = pictures.len();
        let (name, id) = match pictures.get(&key) {
            Some(found) => found.clone(),
            None => {
                let id = image_object(doc, picture);
                let entry = (format!("Im{count}"), id);
                pictures.insert(key, entry.clone());
                entry
            }
        };
        xobjects.set(name.clone(), id);
        name
    };
    // Fills and pictures first (highlights and cell shading sit under the text), then text, then rules.
    for item in &page.items {
        match item {
            Item::Fill { x, y, w, h, color } => fill(&mut content, *x, *y, *w, *h, *color),
            Item::Picture { x, y, w, h, picture } => {
                let name = image(doc, &mut xobjects, picture);
                let _ = writeln!(content, "q {w:.2} 0 0 {h:.2} {:.2} {:.2} cm /{name} Do Q", left + x, page_h - top - y - h);
            }
            Item::Text { .. } => {}
        }
    }
    let mut bytes = content.into_bytes();
    // Glyph outlines drawn as paths (fonts that may not be embedded, extra glyphs of a cluster) and bitmap glyphs,
    // after the text.
    let mut after = String::new();
    // One text object per line (text extractors end a line at ET); items are in logical order, and a space marks a
    // gap between items (table cells, tabs), so copied text reads as it is printed.
    let texts: Vec<(&Item, Arc<GlyphRun>)> = page.items.iter().filter_map(|i| glyph_run(i).map(|g| (i, g))).collect();
    let baseline = |i: &Item| match i {
        Item::Text { y, font, .. } => y + font.size * ASCENT,
        _ => 0.0,
    };
    let mut k = 0;
    while k < texts.len() {
        let mut end = k + 1;
        while end < texts.len() {
            let (a, b) = (texts[end - 1].0, texts[end].0);
            let size = match a {
                Item::Text { font, .. } => font.size,
                _ => 12.0,
            };
            if (baseline(a) - baseline(b)).abs() >= size {
                break;
            }
            end += 1;
        }
        bytes.extend(b"BT\n");
        for j in k..end {
            let (item, run) = &texts[j];
            let Item::Text { x, y, width, text, font, color, .. } = item else { continue };
            let face = run.face;
            let size = font.size;
            let scale = if run.synthetic_bold { BOLD_WIDTH } else { 1.0 };
            let skew = if run.synthetic_italic { 0.2 } else { 0.0 };
            let invisible = !face.embeddable || face.bitmap;
            // How visible glyphs are shown; colour glyphs (and faces that may not be embedded) show invisible text.
            let visible_mode = if run.synthetic_bold { format!("2 Tr {:.3} w {}", size * 0.03, colour(*color, "RG")) } else { "0 Tr ".to_owned() };
            let mut ops = colour(*color, "rg");
            ops.push_str(if invisible { "3 Tr " } else { &visible_mode });
            let mut hidden = invisible;
            let _ = write!(ops, "{:.2} Tz /F{} {size:.2} Tf\n", scale * 100.0, face.id);
            bytes.extend(ops.into_bytes());
            let base_y = page_h - top - y - size * ASCENT;
            // Glyphs in logical order; consecutive ones that sit where the previous one's advance ends share a Tj.
            let order: Vec<&layout::PlacedGlyph> = if run.rtl { run.glyphs.iter().rev().collect() } else { run.glyphs.iter().collect() };
            let mut open = false;
            let mut pen: Option<(f64, f64)> = None;
            let mut shown_any = false;
            for g in &order {
                let gx = left + x + g.x;
                let gy = base_y + g.dy;
                let glyph_text = text.get(g.text.clone()).unwrap_or("");
                let picture = if face.bitmap || face.color {
                    bitmaps.entry((face.id, g.id, colr::ppem(size))).or_insert_with(|| bitmap(face, g.id, size)).clone()
                } else {
                    None
                };
                if let Some((picture, bx, by, bw, bh)) = &picture {
                    let name = image(doc, &mut xobjects, picture);
                    let _ = writeln!(after, "q {:.2} 0 0 {:.2} {:.2} {:.2} cm /{name} Do Q", bw * size, bh * size, gx + bx * size, gy + by * size);
                } else if invisible || glyph_text.is_empty() {
                    if let Some(path) = outline_path(&face.ttf, g.id) {
                        let s = size / face.units_per_em;
                        after.push_str(&colour(*color, "rg"));
                        let _ = writeln!(after, "q {:.5} 0 {:.5} {:.5} {gx:.2} {gy:.2} cm {path}f Q", s * scale, s * skew, s);
                    }
                }
                if glyph_text.is_empty() {
                    continue;
                }
                // A colour glyph of a COLR face is drawn as its picture over invisible text.
                let hide = invisible || picture.is_some();
                if hide != hidden {
                    if open {
                        bytes.extend(b"> Tj\n");
                        open = false;
                    }
                    bytes.extend(if hide { "3 Tr ".to_owned() } else { visible_mode.clone() }.into_bytes());
                    hidden = hide;
                    pen = None;
                }
                let code = fonts.code(face, g.id, glyph_text);
                let joined = pen.is_some_and(|(px, py)| (px - gx).abs() < 0.01 && (py - gy).abs() < 0.01);
                if !joined {
                    if open {
                        bytes.extend(b"> Tj\n");
                    }
                    bytes.extend(format!("1 0 {skew} 1 {gx:.2} {gy:.2} Tm <").into_bytes());
                    open = true;
                }
                bytes.extend(format!("{code:04X}").into_bytes());
                shown_any = true;
                pen = Some((gx + face.advance_em(g.id) * size * scale, gy));
            }
            // A gap to the next item on the line (a tab, another cell) reads as a space.
            let next = texts.get(j + 1).filter(|_| j + 1 < end).map(|(i, _)| i);
            if let Some(Item::Text { x: nx, width: nw, text: nt, .. }) = next {
                let adjacent = (nx - (x + width)).abs() < 0.5 || (x - (nx + nw)).abs() < 0.5;
                if !adjacent && !text.ends_with(char::is_whitespace) && !nt.starts_with(char::is_whitespace) && shown_any {
                    if let Some(space) = face.glyph(' ') {
                        let code = fonts.code(face, space, " ");
                        let at = if run.rtl { left + x } else { left + x + width };
                        if open {
                            bytes.extend(b"> Tj\n");
                        }
                        bytes.extend(format!("1 0 0 1 {at:.2} {base_y:.2} Tm <{code:04X}").into_bytes());
                        open = true;
                    }
                }
            }
            if open {
                bytes.extend(b"> Tj\n");
            }
        }
        bytes.extend(b"ET\n");
        k = end;
    }
    bytes.extend(after.into_bytes());
    let mut content = String::new();
    for item in &page.items {
        if let Item::Text { x, y, width, text, font, color, underline, strike, link, glyphs } = item {
            let line = (font.size * 0.06).max(0.5);
            // Rules under the drawn text only (not a line's trailing space).
            let (a, b) = match glyphs {
                Some(run) => run.ink(text).unwrap_or((0.0, 0.0)),
                None => (0.0, *width),
            };
            let drawn = b - a;
            if *underline && drawn > 0.0 {
                fill(&mut content, x + a, y + font.size * 1.05, drawn, line, *color);
            }
            if *strike && drawn > 0.0 {
                fill(&mut content, x + a, y + font.size * 0.62, drawn, line, *color);
            }
            if let Some(link) = link.as_deref().filter(|l| external(l)) {
                let (x0, y0) = (left + x, page_h - top - y - font.size * LEADING);
                annotations.push(doc.add_object(dictionary! {
                    "Type" => "Annot", "Subtype" => "Link", "Border" => vec![0.into(), 0.into(), 0.into()],
                    "Rect" => vec![Object::Real(x0 as f32), Object::Real(y0 as f32), Object::Real((x0 + width) as f32), Object::Real((y0 + font.size * LEADING) as f32)],
                    "A" => dictionary! {"S" => "URI", "URI" => Object::string_literal(link.to_owned())},
                }));
            }
        }
    }
    bytes.extend(content.into_bytes());
    Ok(PageContent { bytes, xobjects, annotations, size: (page_w, page_h) })
}

fn image_object(doc: &mut Document, picture: &Picture) -> ObjectId {
    if let Some((data, width, height, gray)) = &picture.jpeg {
        let dict = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => i64::from(*width), "Height" => i64::from(*height),
            "ColorSpace" => if *gray { "DeviceGray" } else { "DeviceRGB" }, "BitsPerComponent" => 8, "Filter" => "DCTDecode",
        };
        return doc.add_object(Stream::new(dict, data.to_vec()).with_compression(false));
    }
    let mut rgb = Vec::with_capacity(picture.rgba.len() / 4 * 3);
    let mut alpha = Vec::with_capacity(picture.rgba.len() / 4);
    for px in picture.rgba.chunks_exact(4) {
        rgb.extend_from_slice(&px[..3]);
        alpha.push(px[3]);
    }
    let mut dict = dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "Width" => i64::from(picture.width), "Height" => i64::from(picture.height),
        "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
    };
    if alpha.iter().any(|a| *a != 255) {
        let mut mask = Stream::new(
            dictionary! {"Type" => "XObject", "Subtype" => "Image", "Width" => i64::from(picture.width), "Height" => i64::from(picture.height), "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8},
            alpha,
        );
        let _ = mask.compress();
        dict.set("SMask", doc.add_object(mask));
    }
    let mut stream = Stream::new(dict, rgb);
    let _ = stream.compress();
    doc.add_object(stream)
}
