//! Pages of a text, source or Markdown/HTML file as printed: one layout for the Pages view on both hosts, for
//! printing (scenes in points, as the Windows host prints them) and for Export as PDF. Text files are set in body
//! text (Noto Sans metrics, the font embedded in the PDF), source files monospaced without paragraph spacing
//! (Courier in the PDF), Markdown/HTML through the rich importer's paragraphs, tables and pictures.
use doc42_core::rich::{Alignment, Block, PageSettings, Paragraph, State};
use lopdf::{dictionary, Document, Object, Stream};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use suite42_app::{CanvasScene, PrintGeometry, PrintPage, SceneFont, SceneItem, TextAlign, Viewport};

/// Leading as a multiple of the font size.
const LEADING: f64 = 1.25;
/// Baseline below a line's top, as a multiple of the font size (PDF).
const ASCENT: f64 = 0.93;
const MONO_ADVANCE: f64 = 0.6;
const CELL_PAD: f64 = 4.0;
const MONO_FAMILY: &str = "Courier New";
const BODY_FAMILY: &str = "Noto Sans";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Font {
    pub mono: bool,
    pub bold: bool,
    pub italic: bool,
    pub size: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Span {
    pub text: String,
    pub font: Font,
    pub color: [u8; 3],
    pub underline: bool,
    pub strike: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Para {
    pub spans: Vec<Span>,
    pub align: Alignment,
    pub indent: f64,
    pub before: f64,
    pub after: f64,
    /// List marker set in the indent ("•", "3.").
    pub marker: Option<String>,
    pub page_break_before: bool,
    /// Font size of an empty paragraph's line.
    pub size: f64,
    pub mono: bool,
}

/// A picture decoded to RGBA (at most 1600 pixels on a side) and its size on the page in points.
#[derive(Debug)]
pub(crate) struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub points: (f64, f64),
}

pub(crate) enum Piece {
    Para(Para),
    Table { rows: Vec<Vec<Vec<Para>>>, widths: Vec<f64>, fills: Vec<Vec<Option<[u8; 3]>>> },
    Picture(Arc<Picture>),
    PageBreak,
}

/// What is drawn on a page, in points from the top-left corner of the text area.
#[derive(Clone, Debug)]
pub(crate) enum Item {
    Text { x: f64, y: f64, width: f64, text: String, font: Font, color: [u8; 3], underline: bool, strike: bool },
    Fill { x: f64, y: f64, w: f64, h: f64, color: [u8; 3] },
    Picture { x: f64, y: f64, w: f64, h: f64, picture: Arc<Picture> },
}

pub(crate) struct Layout {
    pub geometry: PrintGeometry,
    pub pages: Vec<Vec<Item>>,
}

/// Advance widths of the body font (Noto Sans, as embedded in the PDF), in ems.
struct Metrics {
    widths: BTreeMap<char, f64>,
}

impl Metrics {
    fn new(chars: &BTreeSet<char>) -> Metrics {
        let text: String = chars.iter().collect();
        let mut doc = Document::with_version("1.7");
        let widths = suite42_pdf_text::PdfFont::embed_invisible_subset(&mut doc, if text.is_empty() { " " } else { &text })
            .map(|f| f.chars.iter().map(|(c, v)| (*c, f64::from(v.2) / 1000.0)).collect())
            .unwrap_or_default();
        Metrics { widths }
    }
    fn char(&self, c: char, font: Font) -> f64 {
        let em = if font.mono {
            MONO_ADVANCE
        } else if c == '\t' {
            self.widths.get(&' ').copied().unwrap_or(0.26) * 4.0
        } else {
            self.widths.get(&c).copied().unwrap_or(0.55)
        };
        // The PDF thickens bold strokes; hosts use bold faces, a little wider.
        em * font.size * if font.bold && !font.mono { 1.04 } else { 1.0 }
    }
    fn text(&self, text: &str, font: Font) -> f64 {
        text.chars().map(|c| self.char(c, font)).sum()
    }
}

fn geometry(page: &PageSettings) -> PrintGeometry {
    let i = |v: u32| i32::try_from(v).unwrap_or(i32::MAX);
    let g = PrintGeometry {
        width_twips: i(page.width_twips),
        height_twips: i(page.height_twips),
        margin_left_twips: i(page.margin_left),
        margin_top_twips: i(page.margin_top),
        margin_right_twips: i(page.margin_right),
        margin_bottom_twips: i(page.margin_bottom),
    };
    if g.valid() {
        g
    } else {
        geometry(&PageSettings::default())
    }
}

fn content_size(g: PrintGeometry) -> (f64, f64) {
    (
        f64::from(g.width_twips - g.margin_left_twips - g.margin_right_twips) / 20.0,
        f64::from(g.height_twips - g.margin_top_twips - g.margin_bottom_twips) / 20.0,
    )
}

// MARK: - Input

/// A plain-text or source file: one paragraph per line; source monospaced, text in body type.
pub(crate) fn text_pieces(text: &str, mono: bool) -> Vec<Piece> {
    let size = if mono { 9.5 } else { 11.0 };
    let font = Font { mono, bold: false, italic: false, size };
    text.strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .map(|line| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let text = if mono { expand_tabs(line) } else { line.to_owned() };
            Piece::Para(Para {
                spans: vec![Span { text, font, color: [0, 0, 0], underline: false, strike: false }],
                align: Alignment::Left,
                indent: 0.0,
                before: 0.0,
                after: if mono { 0.0 } else { 2.0 },
                marker: None,
                page_break_before: line.contains('\u{c}'),
                size,
                mono,
            })
        })
        .collect()
}

fn expand_tabs(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut column = 0;
    for c in line.chars() {
        if c == '\t' {
            let n = 4 - column % 4;
            out.extend(std::iter::repeat_n(' ', n));
            column += n;
        } else {
            out.push(c);
            column += 1;
        }
    }
    out
}

fn is_mono(font: &str) -> bool {
    let f = font.to_ascii_lowercase();
    ["courier", "consolas", "mono", "menlo", "monaco", "code"].iter().any(|m| f.contains(m))
}

fn rgb(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

fn para(p: &Paragraph, numbers: &mut HashMap<(u64, u8), usize>) -> Para {
    let heading = p.style.outline_level.is_some();
    // Imported headings carry only their level: size them as the formatted view does (20/16/14/12 pt).
    let heading_size = p.style.outline_level.map(|level| match level {
        0 => 20.0,
        1 => 16.0,
        2 => 14.0,
        _ => 12.0,
    });
    let spans: Vec<Span> = p
        .runs
        .iter()
        .map(|r| Span {
            text: r.text.clone(),
            font: Font {
                mono: is_mono(&r.style.font),
                bold: r.style.bold || heading,
                italic: r.style.italic,
                size: match heading_size {
                    Some(points) if r.style.size_half_points <= 24 => points,
                    _ => (f64::from(r.style.size_half_points) / 2.0).clamp(4.0, 96.0),
                },
            },
            color: r.style.color.map(rgb).unwrap_or(if r.link.is_some() { [0, 102, 204] } else { [0, 0, 0] }),
            underline: r.style.underline || r.link.is_some(),
            strike: r.style.strike,
        })
        .collect();
    let size = spans.first().map_or(12.0, |s| s.font.size);
    let mut indent = f64::from(p.style.left_twips.max(0)) / 20.0;
    let marker = p.style.list.as_ref().map(|list| {
        if p.style.left_twips == 0 {
            indent = 18.0 * f64::from(list.level + 1);
        }
        if list.numbered {
            let n = numbers.entry((list.id, list.level)).or_default();
            *n += 1;
            format!("{n}.")
        } else {
            "•".into()
        }
    });
    Para {
        mono: !spans.is_empty() && spans.iter().all(|s| s.font.mono),
        spans,
        align: p.style.alignment,
        indent,
        before: (f64::from(p.style.before_twips) / 20.0).min(36.0),
        after: (f64::from(p.style.after_twips) / 20.0).min(36.0),
        marker,
        page_break_before: p.style.page_break_before,
        size,
    }
}

fn picture(image: &doc42_core::rich::Image) -> Option<Arc<Picture>> {
    let decoded = image::load_from_memory(&image.data).ok()?;
    let decoded = if decoded.width().max(decoded.height()) > 1600 { decoded.thumbnail(1600, 1600) } else { decoded };
    let rgba = decoded.to_rgba8();
    let points = if image.width_twips > 0 && image.height_twips > 0 {
        (f64::from(image.width_twips) / 20.0, f64::from(image.height_twips) / 20.0)
    } else {
        (f64::from(rgba.width()) * 0.75, f64::from(rgba.height()) * 0.75)
    };
    Some(Arc::new(Picture { width: rgba.width(), height: rgba.height(), points, rgba: rgba.into_raw() }))
}

/// A rich document's first section (Markdown/HTML through the rich importer).
pub(crate) fn state_pieces(state: &State, content_width: f64) -> Vec<Piece> {
    let mut numbers = HashMap::new();
    let mut out = Vec::new();
    for block in &state.blocks {
        match block {
            Block::Paragraph(p) => out.push(Piece::Para(para(p, &mut numbers))),
            Block::Table(t) => {
                let columns = t.rows.iter().map(Vec::len).max().unwrap_or(0);
                if columns == 0 {
                    continue;
                }
                let given: f64 = t.column_widths_twips.iter().map(|w| f64::from(*w) / 20.0).sum();
                let widths = if t.column_widths_twips.len() == columns && given > 0.0 {
                    let scale = (content_width / given).min(1.0);
                    t.column_widths_twips.iter().map(|w| f64::from(*w) / 20.0 * scale).collect()
                } else {
                    vec![content_width / columns as f64; columns]
                };
                let rows = t.rows.iter().map(|row| row.iter().map(|c| c.paragraphs.iter().map(|p| para(p, &mut numbers)).collect()).collect()).collect();
                let fills = t.rows.iter().map(|row| row.iter().map(|c| c.fill.map(rgb)).collect()).collect();
                out.push(Piece::Table { rows, widths, fills });
            }
            Block::Image(image) => {
                if let Some(p) = picture(image) {
                    out.push(Piece::Picture(p));
                }
            }
            Block::SectionBreak => out.push(Piece::PageBreak),
        }
    }
    out
}

// MARK: - Layout

struct Line {
    height: f64,
    items: Vec<Item>,
}

/// Lines of one paragraph `width` points wide, items relative to the paragraph's left edge and each line's top.
fn lines(p: &Para, width: f64, m: &Metrics) -> Vec<Line> {
    let avail = (width - p.indent).max(24.0);
    let mut out = Vec::new();
    let mut items: Vec<Item> = Vec::new();
    let mut x = 0.0;
    let mut tallest: f64 = 0.0;
    let finish = |items: &mut Vec<Item>, x: f64, tallest: &mut f64, out: &mut Vec<Line>| {
        let size = if *tallest > 0.0 { *tallest } else { p.size };
        let height = size * LEADING;
        let shift = match p.align {
            Alignment::Center => ((avail - x) / 2.0).max(0.0),
            Alignment::Right => (avail - x).max(0.0),
            _ => 0.0,
        };
        let mut placed = std::mem::take(items);
        for item in &mut placed {
            if let Item::Text { x, y, font, .. } = item {
                *x += p.indent + shift;
                // Smaller text sits on the line's baseline.
                *y = (size - font.size) * ASCENT;
            }
        }
        out.push(Line { height, items: placed });
        *tallest = 0.0;
    };
    let push = |items: &mut Vec<Item>, x: &mut f64, tallest: &mut f64, text: &str, s: &Span| {
        let w = m.text(text, s.font);
        items.push(Item::Text { x: *x, y: 0.0, width: w, text: text.to_owned(), font: s.font, color: s.color, underline: s.underline, strike: s.strike });
        *x += w;
        *tallest = tallest.max(s.font.size);
    };
    for span in &p.spans {
        for (k, segment) in span.text.split(['\n', '\u{2028}', '\u{0B}']).enumerate() {
            if k > 0 {
                finish(&mut items, x, &mut tallest, &mut out);
                x = 0.0;
            }
            let clean: String = segment.chars().map(|c| if c.is_control() && c != '\t' { ' ' } else { c }).collect();
            for word in clean.split_inclusive(' ') {
                let w = m.text(word.trim_end(), span.font);
                if x > 0.0 && x + w > avail {
                    finish(&mut items, x, &mut tallest, &mut out);
                    x = 0.0;
                }
                if w <= avail {
                    push(&mut items, &mut x, &mut tallest, word, span);
                    continue;
                }
                // A word longer than the line breaks anywhere.
                let mut chunk = String::new();
                let mut cw = 0.0;
                for c in word.chars() {
                    let a = m.char(c, span.font);
                    if x + cw + a > avail && (x > 0.0 || !chunk.is_empty()) {
                        if !chunk.is_empty() {
                            push(&mut items, &mut x, &mut tallest, &chunk, span);
                        }
                        finish(&mut items, x, &mut tallest, &mut out);
                        x = 0.0;
                        chunk.clear();
                        cw = 0.0;
                    }
                    chunk.push(c);
                    cw += a;
                }
                if !chunk.is_empty() {
                    push(&mut items, &mut x, &mut tallest, &chunk, span);
                }
            }
        }
    }
    finish(&mut items, x, &mut tallest, &mut out);
    if let (Some(marker), Some(first)) = (&p.marker, out.first_mut()) {
        let font = p.spans.first().map_or(Font { mono: false, bold: false, italic: false, size: p.size }, |s| Font { bold: false, italic: false, ..s.font });
        let w = m.text(marker, font);
        first.items.insert(0, Item::Text { x: (p.indent - w - 6.0).max(0.0), y: 0.0, width: w, text: marker.clone(), font, color: [0, 0, 0], underline: false, strike: false });
    }
    out
}

fn offset(item: &Item, dx: f64, dy: f64) -> Item {
    let mut item = item.clone();
    match &mut item {
        Item::Text { x, y, .. } | Item::Fill { x, y, .. } | Item::Picture { x, y, .. } => {
            *x += dx;
            *y += dy;
        }
    }
    item
}

/// Lay out pieces on pages of `page`.
pub(crate) fn layout(pieces: &[Piece], page: &PageSettings) -> Layout {
    let geometry = geometry(page);
    let (width, height) = content_size(geometry);
    let mut chars = BTreeSet::new();
    chars.insert(' ');
    let mut add = |p: &Para| {
        for s in p.spans.iter().filter(|s| !s.font.mono) {
            chars.extend(s.text.chars().filter(|c| !c.is_control()));
        }
        if let Some(m) = &p.marker {
            chars.extend(m.chars());
        }
    };
    for piece in pieces {
        match piece {
            Piece::Para(p) => add(p),
            Piece::Table { rows, .. } => rows.iter().flatten().flatten().for_each(&mut add),
            _ => {}
        }
    }
    let m = Metrics::new(&chars);
    let mut pages: Vec<Vec<Item>> = vec![Vec::new()];
    let mut y = 0.0;
    let new_page = |pages: &mut Vec<Vec<Item>>, y: &mut f64| {
        pages.push(Vec::new());
        *y = 0.0;
    };
    for piece in pieces {
        match piece {
            Piece::PageBreak => new_page(&mut pages, &mut y),
            Piece::Para(p) => {
                if p.page_break_before && y > 0.0 {
                    new_page(&mut pages, &mut y);
                }
                if y > 0.0 {
                    y += p.before;
                }
                for line in lines(p, width, &m) {
                    if y + line.height > height && y > 0.0 {
                        new_page(&mut pages, &mut y);
                    }
                    let page = pages.last_mut().expect("a page");
                    page.extend(line.items.iter().map(|i| offset(i, 0.0, y)));
                    y += line.height;
                }
                y += p.after;
            }
            Piece::Table { rows, widths, fills } => {
                y += 4.0;
                for (r, row) in rows.iter().enumerate() {
                    let cells: Vec<(f64, Vec<Line>)> = row
                        .iter()
                        .enumerate()
                        .map(|(c, paragraphs)| {
                            let w = widths.get(c).copied().unwrap_or(72.0);
                            let lines: Vec<Line> = paragraphs.iter().flat_map(|p| lines(p, w - 2.0 * CELL_PAD, &m)).collect();
                            (w, lines)
                        })
                        .collect();
                    let row_height = cells.iter().map(|(_, l)| l.iter().map(|l| l.height).sum::<f64>()).fold(0.0, f64::max) + 2.0 * CELL_PAD;
                    if y + row_height > height && y > 0.0 {
                        new_page(&mut pages, &mut y);
                    }
                    let page = pages.last_mut().expect("a page");
                    let mut x = 0.0;
                    for (c, (w, cell_lines)) in cells.iter().enumerate() {
                        if let Some(Some(fill)) = fills.get(r).and_then(|f| f.get(c)) {
                            page.push(Item::Fill { x, y, w: *w, h: row_height, color: *fill });
                        }
                        let border = [160, 160, 160];
                        for (bx, by, bw, bh) in [(x, y, *w, 0.5), (x, y + row_height, *w, 0.5), (x, y, 0.5, row_height), (x + w, y, 0.5, row_height + 0.5)] {
                            page.push(Item::Fill { x: bx, y: by, w: bw, h: bh, color: border });
                        }
                        let mut cy = y + CELL_PAD;
                        for line in cell_lines {
                            page.extend(line.items.iter().map(|i| offset(i, x + CELL_PAD, cy)));
                            cy += line.height;
                        }
                        x += w;
                    }
                    y += row_height;
                }
                y += 6.0;
            }
            Piece::Picture(picture) => {
                let (mut w, mut h) = picture.points;
                let scale = (width / w).min(height / h).min(1.0);
                w *= scale;
                h *= scale;
                if y + h > height && y > 0.0 {
                    new_page(&mut pages, &mut y);
                }
                pages.last_mut().expect("a page").push(Item::Picture { x: 0.0, y, w, h, picture: picture.clone() });
                y += h + 6.0;
            }
        }
    }
    Layout { geometry, pages }
}

// MARK: - Output

/// Pages as scenes in points from the text area's corner, for the Pages view and printing.
pub(crate) fn print_pages(layout: &Layout) -> Vec<PrintPage> {
    layout
        .pages
        .iter()
        .map(|items| PrintPage {
            geometry: layout.geometry,
            scene: CanvasScene { viewport: Viewport::default(), items: items.iter().flat_map(scene_items).collect() },
        })
        .collect()
}

fn scene_items(item: &Item) -> Vec<SceneItem> {
    match item {
        Item::Text { x, y, width, text, font, color, underline, strike } => {
            let mut out = vec![SceneItem::TextBox {
                x: *x,
                y: *y,
                width: width + font.size,
                height: font.size * LEADING,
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

/// Characters the PDF's standard Courier (WinAnsi) can show.
fn courier(c: char) -> bool {
    matches!(c as u32, 0x20..=0x7E | 0xA0..=0xFF)
}

fn literal(text: &str) -> Vec<u8> {
    let mut out = vec![b'('];
    for c in text.chars() {
        let b = c as u32 as u8;
        if matches!(b, b'(' | b')' | b'\\') {
            out.push(b'\\');
        }
        out.push(b);
    }
    out.push(b')');
    out
}

/// The layout as a PDF: body text in embedded Noto Sans (bold drawn thicker, italic slanted), monospaced text in
/// the standard Courier faces, rules and cell borders as fills, pictures as images.
pub(crate) fn pdf(layout: &Layout, title: &str) -> Result<Vec<u8>, String> {
    let g = layout.geometry;
    let (page_w, page_h) = (f64::from(g.width_twips) / 20.0, f64::from(g.height_twips) / 20.0);
    let (left, top) = (f64::from(g.margin_left_twips) / 20.0, f64::from(g.margin_top_twips) / 20.0);
    let uses_courier = |text: &str, font: &Font| font.mono && text.chars().all(courier);
    let mut body = BTreeSet::new();
    body.insert(' ');
    for item in layout.pages.iter().flatten() {
        if let Item::Text { text, font, .. } = item {
            if !uses_courier(text, font) {
                body.extend(text.chars().filter(|c| !c.is_control()));
            }
        }
    }
    let mut doc = Document::with_version("1.7");
    let glyphs: String = body.iter().collect();
    let noto = suite42_pdf_text::PdfFont::embed_invisible_subset(&mut doc, &glyphs)?;
    let courier_font = |name: &str| dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => name.to_owned(), "Encoding" => "WinAnsiEncoding"};
    let mut fonts = dictionary! {"F1" => noto.id};
    for (key, name) in [("C0", "Courier"), ("C1", "Courier-Bold"), ("C2", "Courier-Oblique"), ("C3", "Courier-BoldOblique")] {
        let id = doc.add_object(courier_font(name));
        fonts.set(key, id);
    }
    let fonts_id = doc.add_object(fonts);
    let pages_id = doc.new_object_id();
    let mut kids = Vec::new();
    let mut pictures: HashMap<*const Picture, (String, lopdf::ObjectId)> = HashMap::new();
    for items in &layout.pages {
        let mut content = String::new();
        let mut xobjects = lopdf::Dictionary::new();
        let colour = |c: [u8; 3]| format!("{:.3} {:.3} {:.3} rg\n", f64::from(c[0]) / 255.0, f64::from(c[1]) / 255.0, f64::from(c[2]) / 255.0);
        let fill = |content: &mut String, x: f64, y: f64, w: f64, h: f64, c: [u8; 3]| {
            content.push_str(&colour(c));
            content.push_str(&format!("{:.2} {:.2} {:.2} {:.2} re f\n", left + x, page_h - top - y - h, w, h));
        };
        for item in items {
            match item {
                Item::Fill { x, y, w, h, color } => fill(&mut content, *x, *y, *w, *h, *color),
                Item::Text { x, y, width, text, font, color, underline, strike } => {
                    let shown = text.trim_end();
                    if !shown.is_empty() {
                        let (px, py) = (left + x, page_h - top - y - font.size * ASCENT);
                        content.push_str(&colour(*color));
                        let mut ops = String::from("BT\n");
                        let mut bytes: Vec<u8>;
                        if uses_courier(shown, font) {
                            let key = ["C0", "C1", "C2", "C3"][usize::from(font.bold) + 2 * usize::from(font.italic)];
                            ops.push_str(&format!("0 Tr /{key} {:.2} Tf {px:.2} {py:.2} Td ", font.size));
                            bytes = ops.into_bytes();
                            bytes.extend(literal(shown));
                        } else {
                            // Text rendering mode is graphics state: set it for every run.
                            if font.bold {
                                ops.push_str(&format!("2 Tr {:.3} w {} ", font.size * 0.03, colour(*color).replace(" rg", " RG").trim_end()));
                            } else {
                                ops.push_str("0 Tr ");
                            }
                            let skew = if font.italic { 0.2 } else { 0.0 };
                            ops.push_str(&format!("/F1 {:.2} Tf 1 0 {skew} 1 {px:.2} {py:.2} Tm ", font.size));
                            bytes = ops.into_bytes();
                            bytes.push(b'<');
                            let visible: String = shown.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
                            bytes.extend(noto.encode(&visible)?.into_bytes());
                            bytes.push(b'>');
                        }
                        bytes.extend(b" Tj\nET\n");
                        content.push_str(&String::from_utf8_lossy(&bytes));
                    }
                    let line = (font.size * 0.06).max(0.5);
                    if *underline {
                        fill(&mut content, *x, y + font.size * 1.05, *width, line, *color);
                    }
                    if *strike {
                        fill(&mut content, *x, y + font.size * 0.62, *width, line, *color);
                    }
                }
                Item::Picture { x, y, w, h, picture } => {
                    let key = Arc::as_ptr(picture);
                    let count = pictures.len();
                    let (name, id) = match pictures.get(&key) {
                        Some(found) => found.clone(),
                        None => {
                            let id = image_object(&mut doc, picture);
                            let entry = (format!("Im{count}"), id);
                            pictures.insert(key, entry.clone());
                            entry
                        }
                    };
                    xobjects.set(name.clone(), id);
                    content.push_str(&format!("q {w:.2} 0 0 {h:.2} {:.2} {:.2} cm /{name} Do Q\n", left + x, page_h - top - y - h));
                }
            }
        }
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), Object::Real(page_w as f32), Object::Real(page_h as f32)],
            "Contents" => content_id,
            "Resources" => dictionary! {"Font" => fonts_id, "XObject" => xobjects},
        });
        kids.push(Object::Reference(page));
    }
    let count = kids.len() as i64;
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! {"Type" => "Pages", "Kids" => kids, "Count" => count}));
    let catalog = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages_id});
    doc.trailer.set("Root", catalog);
    let title: String = title.chars().filter(|c| c.is_ascii() && !c.is_control()).collect();
    let info = doc.add_object(dictionary! {"Title" => Object::string_literal(title), "Producer" => Object::string_literal("off42 DOC42")});
    doc.trailer.set("Info", info);
    doc.compress();
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

fn image_object(doc: &mut Document, picture: &Picture) -> lopdf::ObjectId {
    let mut rgb = Vec::with_capacity(picture.rgba.len() / 4 * 3);
    let mut alpha = Vec::with_capacity(picture.rgba.len() / 4);
    for [r, g, b, a] in picture.rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&[*r, *g, *b]);
        alpha.push(*a);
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
