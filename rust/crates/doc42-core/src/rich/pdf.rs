//! Paginated PDF of a rich document, laid out as DOC42 prints it: each section's page size and margins, columns,
//! headers and footers with page numbers, styled runs (bold, italic, underline, strikethrough, colour,
//! highlighting, links), alignment and justification, indents, tabs, line and paragraph spacing, page breaks,
//! keep-together rules, lists, tables with merged, shaded and bordered cells, pictures, footnotes at the foot of
//! their page and endnotes after the body. Tracked changes print as accepted; comments are not printed.
//!
//! The same [`layout`] drives the PDF ([`state_pdf`], [`document_pdf`], [`RichDocument::pdf`]) and hosts that draw
//! printed pages from its items, so a PDF and a print of the same document have the same pages.
pub mod drawing;
mod emjc;
pub mod fonts;
pub mod layout;
mod metafile;
mod meta;
mod resources;
mod shape;
mod writer;
pub mod colr;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod extras_tests;
#[cfg(test)]
mod colour_tests;

pub use self::meta::{font_needs, FamilyNeed, FontNeeds, ScriptNeed};
pub use self::resources::document_pdf_with_resources;
use self::layout::{CellPiece, Drawing, Drawings, Flow, Float, Font, Frame, LineSpacing, Note, Para, Piece, Picture, Span, TablePiece};
use self::meta::Meta;
use super::extras::{AnchorFrom, ShapeKind, Wrap as ExtraWrap};
use super::{Block, Error, FieldKind, Format, Image, Paragraph, RichDocument, State};
use std::collections::HashMap;
use std::sync::Arc;

/// Options of a PDF export.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct PdfOptions {
    /// Document title for the PDF's metadata (for example the file name without its extension); also the TITLE
    /// field's text when the document has no title of its own.
    pub title: Option<String>,
    /// Author for the PDF's metadata and AUTHOR fields (the document's own author is used when this is None).
    pub author: Option<String>,
    /// File name for FILENAME fields.
    pub file_name: Option<String>,
    /// The day the document is printed, as year, month and day, for DATE fields (the system's date when None; the
    /// browser has none and passes it).
    pub date: Option<(i32, u8, u8)>,
    /// The time of day for TIME fields, as hour and minute (the system's UTC time when None and no date is given).
    pub time: Option<(u8, u8)>,
    /// The local time zone as minutes east of UTC. When `date` or `time` is None the system clock is shifted by it,
    /// so a host that knows only its zone (a browser passes `-new Date().getTimezoneOffset()`) prints local time.
    pub utc_offset_minutes: Option<i32>,
}

impl PdfOptions {
    pub fn titled(title: impl Into<String>) -> Self {
        PdfOptions { title: Some(title.into()), ..PdfOptions::default() }
    }
    /// With the file name FILENAME fields show.
    pub fn with_file_name(mut self, name: impl Into<String>) -> Self {
        self.file_name = Some(name.into());
        self
    }
    /// With the author for metadata and AUTHOR fields.
    pub fn with_author(mut self, author: impl Into<String>) -> Self {
        self.author = Some(author.into());
        self
    }
    /// With the print date of DATE fields.
    pub fn with_date(mut self, year: i32, month: u8, day: u8) -> Self {
        self.date = Some((year, month, day));
        self
    }
    /// With the print time of TIME fields.
    pub fn with_time(mut self, hour: u8, minute: u8) -> Self {
        self.time = Some((hour, minute));
        self
    }
    /// With the local time zone (minutes east of UTC) for fields that use the system clock.
    pub fn with_utc_offset(mut self, minutes: i32) -> Self {
        self.utc_offset_minutes = Some(minutes.clamp(-18 * 60, 18 * 60));
        self
    }
    /// With the operating system's local date, time and time zone for DATE and TIME fields (desktop and mobile
    /// hosts). WebAssembly in a browser has no system clock or zone: there the options are left unchanged and the
    /// page passes its date, time and offset.
    pub fn with_now_local(self) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use chrono::{Datelike, Timelike};
            let now = chrono::Local::now();
            self.with_date(now.year(), now.month() as u8, now.day() as u8)
                .with_time(now.hour() as u8, now.minute() as u8)
                .with_utc_offset(now.offset().local_minus_utc() / 60)
        }
        #[cfg(target_arch = "wasm32")]
        self
    }
}

/// A document file (any format [`RichDocument::decode`] reads) as a paginated PDF.
pub fn document_pdf(bytes: &[u8], format: Format, options: &PdfOptions) -> Result<Vec<u8>, Error> {
    RichDocument::decode(bytes, format)?.pdf(options)
}

/// A document state (for example the one being edited) as a paginated PDF.
pub fn state_pdf(state: &State, options: &PdfOptions) -> Result<Vec<u8>, Error> {
    let meta = Meta::new(state, options);
    let layout = layout::layout(&flow_with(state, &meta)?);
    let info = writer::Info { title: options.title.clone().unwrap_or_default(), author: meta.author.clone(), subject: String::new() };
    writer::pdf(&layout, &info).map_err(Error::Invalid)
}

/// Writes pages laid out by [`layout::layout`] (for hosts that lay out other content, such as text files).
pub fn layout_pdf(layout: &layout::Layout, options: &PdfOptions) -> Result<Vec<u8>, Error> {
    let info = writer::Info { title: options.title.clone().unwrap_or_default(), author: options.author.clone().unwrap_or_default(), subject: String::new() };
    writer::pdf(layout, &info).map_err(Error::Invalid)
}

/// The printed pages of a document state.
pub fn state_layout(state: &State) -> Result<layout::Layout, Error> {
    state_layout_with(state, &PdfOptions::default())
}

/// The printed pages of a document state with the field values of `options` (title, author, file name, date).
pub fn state_layout_with(state: &State, options: &PdfOptions) -> Result<layout::Layout, Error> {
    Ok(layout::layout(&flow_with(state, &Meta::new(state, options))?))
}

impl RichDocument {
    /// The document as a paginated PDF, laid out as printed.
    pub fn pdf(&self, options: &PdfOptions) -> Result<Vec<u8>, Error> {
        state_pdf(self.state(), options)
    }
    /// Number of printed pages (the pages of [`RichDocument::pdf`]).
    pub fn page_count(&self) -> Result<usize, Error> {
        Ok(state_layout(self.state())?.pages.len())
    }
}

// MARK: - Document to flow

fn rgb(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

pub(crate) fn is_mono(font: &str) -> bool {
    let f = font.to_ascii_lowercase();
    ["courier", "consolas", "mono", "menlo", "monaco", "code", "fixed"].iter().any(|m| f.contains(m))
}

/// What is inserted at a position of a paragraph: a page field, a field's text or a note reference.
enum Insert {
    Field(char),
    Text(String),
    Note(usize, String),
}

struct Context<'a> {
    /// Paragraph id → insertions sorted by byte offset.
    inserts: HashMap<u64, Vec<(usize, Insert)>>,
    meta: &'a Meta,
    lists: meta::ListCounters,
    /// Drawings anchored to paragraphs that text does not flow around (cells, headers, footers, notes), by
    /// paragraph id.
    drawings: std::rc::Rc<HashMap<u64, Vec<Drawing>>>,
}

impl<'a> Context<'a> {
    fn new(meta: &'a Meta) -> Self {
        Context { inserts: HashMap::new(), meta, lists: meta::ListCounters::default(), drawings: Default::default() }
    }
}

fn para(p: &Paragraph, ctx: &mut Context) -> Para {
    let heading = p.style.outline_level;
    // Headings imported from Markdown/HTML carry only their level: size them as the formatted view does.
    let boost = heading.filter(|_| p.style.source_style.is_none()).map(|level| match level {
        0 => 20.0,
        1 => 16.0,
        2 => 14.0,
        _ => 12.0,
    });
    let span = |text: &str, r: &super::Run| {
        let size = (f64::from(r.style.size_half_points) / 2.0).clamp(1.0, 400.0);
        let boosted = boost.filter(|_| r.style.size_half_points <= 24);
        let (rise, scale) = text_position(r.style.odt_extra.get("style:text-position").map(String::as_str), boosted.unwrap_or(size));
        Span {
            text: text.to_owned(),
            rise,
            font: Font {
                mono: is_mono(&r.style.font),
                bold: r.style.bold || boosted.is_some(),
                italic: r.style.italic,
                size: boosted.unwrap_or(size) * scale,
                family: fonts::family_id(&r.style.font),
            },
            color: ctx.meta.colour(&r.style).map(rgb).unwrap_or(if r.link.is_some() { [0, 70, 180] } else { [0, 0, 0] }),
            underline: r.style.underline || r.link.is_some(),
            strike: r.style.strike,
            highlight: r.style.highlight.map(rgb),
            link: r.link.clone(),
            ..Span::default()
        }
    };
    let inserts = ctx.inserts.remove(&p.id).unwrap_or_default();
    let mut spans: Vec<Span> = Vec::new();
    let mut base = 0usize;
    let mut next = inserts.into_iter().peekable();
    let place = |spans: &mut Vec<Span>, insert: Insert, like: &super::Run| {
        let s = span("", like);
        match insert {
            Insert::Field(c) => spans.push(Span { text: c.to_string(), ..s }),
            Insert::Text(text) => spans.push(Span { text, ..s }),
            Insert::Note(index, label) => spans.push(Span {
                text: label,
                font: Font { size: s.font.size * 0.6, ..s.font },
                rise: s.font.size * 0.35,
                note: Some(index),
                underline: false,
                link: None,
                ..s
            }),
        }
    };
    for (k, r) in p.runs.iter().enumerate() {
        let end = base + r.text.len();
        let last = k + 1 == p.runs.len();
        let mut cursor = base;
        // An insertion between two runs takes the style of the run after it; at the very end, of the last run.
        while let Some((at, _)) = next.peek() {
            if *at > end || (*at == end && !last) {
                break;
            }
            let (at, insert) = next.next().expect("peeked");
            let mut at = at.clamp(cursor, end);
            while at > cursor && !r.text.is_char_boundary(at - base) {
                at -= 1;
            }
            if let Some(text) = r.text.get(cursor - base..at - base).filter(|t| !t.is_empty()) {
                spans.push(span(text, r));
            }
            cursor = at;
            place(&mut spans, insert, r);
        }
        if let Some(text) = r.text.get(cursor - base..).filter(|t| !t.is_empty()) {
            spans.push(span(text, r));
        }
        base = end;
    }
    // Insertions past the text (or in an empty paragraph) take the default style.
    let fallback = p.runs.last().cloned().unwrap_or(super::Run { text: String::new(), style: Default::default(), link: None });
    for (_, insert) in next {
        place(&mut spans, insert, &fallback);
    }
    let size = spans.iter().find(|s| s.rise == 0.0).map_or_else(|| (f64::from(fallback.style.size_half_points) / 2.0).clamp(1.0, 400.0), |s| s.font.size);
    let s = &p.style;
    let mut indent = f64::from(s.left_twips.max(0)) / 20.0;
    let mut first_line = f64::from(s.first_line_twips) / 20.0;
    let mut marker_at = None;
    let marker = s.list.as_ref().map(|list| {
        if s.left_twips <= 0 {
            indent = 18.0 * f64::from(list.level + 1);
            first_line = 0.0;
        } else if first_line < 0.0 {
            marker_at = Some((indent + first_line).max(0.0));
        }
        ctx.lists.marker(ctx.meta, list)
    });
    let spacing = if s.line_multiple_240 > 0 {
        LineSpacing::Multiple((f64::from(s.line_multiple_240) / 240.0).clamp(0.5, 6.0))
    } else if s.line_twips != 0 {
        LineSpacing::Exact((f64::from(s.line_twips.unsigned_abs()) / 20.0).clamp(1.0, 1000.0))
    } else {
        LineSpacing::Multiple(1.0)
    };
    Para {
        mono: !spans.is_empty() && spans.iter().all(|s| s.font.mono),
        spans,
        align: s.alignment,
        indent,
        right: f64::from(s.right_twips.max(0)) / 20.0,
        first_line,
        before: (f64::from(s.before_twips) / 20.0).min(720.0),
        after: (f64::from(s.after_twips) / 20.0).min(720.0),
        marker,
        marker_at,
        page_break_before: s.page_break_before || s.odt_extra.get("fo:break-before").is_some_and(|v| v == "page"),
        size,
        spacing,
        tabs: s.tabs_twips.iter().map(|t| f64::from(*t) / 20.0).collect(),
        keep_lines: s.keep_lines,
        keep_with_next: s.keep_with_next,
        page_break_after: s.odt_extra.get("fo:break-after").is_some_and(|v| v == "page"),
        widow_control: !s.odt_extra.get("fo:widows").is_some_and(|v| v.trim() == "0"),
        outline_level: s.outline_level,
        drawings: Drawings(ctx.drawings.get(&p.id).cloned().unwrap_or_default()),
    }
}

/// Raise in points and size factor of an OpenDocument `style:text-position` ("super 58%", "-33% 58%", "sub").
fn text_position(value: Option<&str>, size: f64) -> (f64, f64) {
    let Some(value) = value else { return (0.0, 1.0) };
    let mut parts = value.split_whitespace();
    let percent = |v: &str| v.strip_suffix('%').and_then(|n| n.trim().parse::<f64>().ok()).map(|n| n / 100.0);
    let raise = match parts.next() {
        Some("super") => 0.33,
        Some("sub") => -0.2,
        Some(v) => percent(v).unwrap_or(0.0).clamp(-1.0, 1.0),
        None => 0.0,
    };
    if raise == 0.0 {
        return (0.0, 1.0);
    }
    let scale = parts.next().and_then(percent).unwrap_or(0.58).clamp(0.2, 1.0);
    (raise * size, scale)
}

/// Start of every JPEG scan frame: its pixel size and number of components.
fn jpeg_frame(data: &[u8]) -> Option<(u32, u32, u8)> {
    if data.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut i = 2;
    while i + 4 <= data.len() {
        if data[i] != 0xFF {
            return None;
        }
        let marker = data[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        let len = usize::from(u16::from_be_bytes([data[i + 2], data[i + 3]]));
        // Baseline and progressive Huffman frames; arithmetic coding and lossless JPEG are not passed through.
        if matches!(marker, 0xC0..=0xC2) {
            let f = data.get(i + 4..i + 10)?;
            let height = u32::from(u16::from_be_bytes([f[1], f[2]]));
            let width = u32::from(u16::from_be_bytes([f[3], f[4]]));
            return Some((width, height, f[5]));
        }
        if matches!(marker, 0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF | 0xDA) {
            return None;
        }
        i += 2 + len;
    }
    None
}

fn picture(image: &Image) -> Option<Arc<Picture>> {
    let points = |w: u32, h: u32| {
        if image.width_twips > 0 && image.height_twips > 0 {
            (f64::from(image.width_twips) / 20.0, f64::from(image.height_twips) / 20.0)
        } else {
            (f64::from(w) * 0.75, f64::from(h) * 0.75)
        }
    };
    // Windows metafiles (Word 97, RTF) are drawn to pixels.
    if metafile::is_metafile(&image.data) {
        let (w, h) = points(400, 300);
        let raster = metafile::render(&image.data, w, h)?;
        return Some(Arc::new(Picture { width: raster.width, height: raster.height, points: (w, h), rgba: raster.rgba, jpeg: None }));
    }
    let reader = image::ImageReader::new(std::io::Cursor::new(&image.data)).with_guessed_format().ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if u64::from(w) * u64::from(h) > 40_000_000 {
        return None;
    }
    let decoded = image::load_from_memory(&image.data).ok()?;
    let jpeg = jpeg_frame(&image.data)
        .filter(|(fw, fh, components)| (*fw, *fh) == (w, h) && matches!(components, 1 | 3))
        .map(|(fw, fh, components)| (Arc::<[u8]>::from(image.data.as_slice()), fw, fh, components == 1));
    let decoded = if decoded.width().max(decoded.height()) > 1600 { decoded.thumbnail(1600, 1600) } else { decoded };
    let rgba = decoded.to_rgba8();
    Some(Arc::new(Picture { width: rgba.width(), height: rgba.height(), points: points(w, h), rgba: rgba.into_raw(), jpeg }))
}

fn image_piece(image: &Image) -> Piece {
    match picture(image) {
        Some(p) => Piece::Picture(p),
        None => Piece::MissingPicture(
            if image.width_twips > 0 { f64::from(image.width_twips) / 20.0 } else { 72.0 },
            if image.height_twips > 0 { f64::from(image.height_twips) / 20.0 } else { 72.0 },
        ),
    }
}

fn table(t: &super::Table, ctx: &mut Context, width: f64, header_rows: usize) -> Option<Piece> {
    let owners = super::table_edit::table_layout(t).ok();
    let columns = t.rows.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return None;
    }
    let given: f64 = t.column_widths_twips.iter().map(|w| f64::from(*w) / 20.0).sum();
    let widths = if t.column_widths_twips.len() == columns && given > 0.0 {
        t.column_widths_twips.iter().map(|w| f64::from(*w) / 20.0).collect()
    } else {
        vec![width / columns as f64; columns]
    };
    let mut cells = Vec::new();
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            let (rows, cols) = match &owners {
                Some(owners) if owners[r][c] != (r, c) => continue,
                Some(_) => (usize::from(cell.row_span.max(1)), usize::from(cell.col_span.max(1))),
                None => (1, 1),
            };
            cells.push(CellPiece {
                row: r,
                col: c,
                rows,
                cols,
                paras: cell.paragraphs.iter().map(|p| para(p, ctx)).collect(),
                fill: cell.fill.filter(|f| *f <= 0xFF_FFFF).map(rgb),
                border: cell.border.as_ref().map(|b| ((f64::from(b.width_twips) / 20.0).clamp(0.25, 12.0), rgb(b.color))),
            });
        }
    }
    // Repeated rows must leave room for the rest of the table on a page.
    let header_rows = if header_rows < t.rows.len() { header_rows } else { 0 };
    Some(Piece::Table(TablePiece { widths, rows: t.rows.len(), cells, header_rows }))
}

/// A grey placeholder for a floating picture that could not be decoded.
fn missing_picture(image: &Image) -> Arc<Picture> {
    let points = (f64::from(image.width_twips.max(20)) / 20.0, f64::from(image.height_twips.max(20)) / 20.0);
    Arc::new(Picture { width: 1, height: 1, rgba: vec![220, 220, 220, 255], points, jpeg: None })
}

/// A floating object at its anchor's position (see [`Float`]: x from the column, y from the anchor paragraph, or
/// both from the text area when the vertical position is not measured from the paragraph).
fn placed(anchor: &super::Anchor, page: &super::PageSettings, picture: Arc<Picture>, (w, h): (f64, f64), crop: [f64; 4]) -> Float {
    let page = layout::usable(page);
    let from_page = anchor.y_from != AnchorFrom::Paragraph;
    let mut x = f64::from(anchor.x_twips) / 20.0;
    if anchor.x_from == AnchorFrom::Page {
        x -= f64::from(page.margin_left) / 20.0;
    }
    let mut y = f64::from(anchor.y_twips) / 20.0;
    if anchor.y_from == AnchorFrom::Page {
        y -= f64::from(page.margin_top) / 20.0;
    }
    let wrap = match anchor.wrap {
        ExtraWrap::TopBottom => layout::Wrap::TopBottom,
        ExtraWrap::Square => layout::Wrap::Square,
        ExtraWrap::InFront | ExtraWrap::Behind => layout::Wrap::None,
    };
    Float { picture, x, y, w, h, wrap, from_page, crop }
}

/// Pixels per point of drawn shapes.
const SHAPE_SCALE: f64 = 3.0;
/// The side of a pattern fill's cell in points.
const PATTERN_CELL: f64 = 0.75;

/// The length and width (points) of an arrowhead at the end of a line `w` points wide: three times the line width
/// and at least 4.5 points, about the size of Word's medium arrowheads.
pub(crate) fn arrow_size(w: f64) -> f64 {
    (w * 3.0).max(4.5)
}

/// The dash pattern of an outline in multiples of its width: on, off, on, off ... (Word's presets: round dot 1:1,
/// dash 4:3, dash-dot 4:3:1:3, long dash 8:3, long dash-dot 8:3:1:3, long dash-dot-dot 8:3:1:3:1:3). None for a
/// solid line.
fn dash_pattern(dash: super::LineDash) -> Option<&'static [f64]> {
    use super::LineDash;
    match dash {
        LineDash::Solid => None,
        LineDash::Dot => Some(&[1.0, 1.0]),
        LineDash::Dash => Some(&[4.0, 3.0]),
        LineDash::DashDot => Some(&[4.0, 3.0, 1.0, 3.0]),
        LineDash::LongDash => Some(&[8.0, 3.0]),
        LineDash::LongDashDot => Some(&[8.0, 3.0, 1.0, 3.0]),
        LineDash::LongDashDotDot => Some(&[8.0, 3.0, 1.0, 3.0, 1.0, 3.0]),
    }
}

/// Whether a dashed outline is drawn `s` points along it (`unit` is the line width the pattern is scaled by).
fn dash_on(pattern: Option<&[f64]>, unit: f64, s: f64) -> bool {
    let Some(pattern) = pattern else { return true };
    let period: f64 = pattern.iter().sum::<f64>() * unit;
    let mut at = s.rem_euclid(period.max(1e-9));
    for (k, len) in pattern.iter().enumerate() {
        let len = len * unit;
        if at < len {
            return k % 2 == 0;
        }
        at -= len;
    }
    true
}

/// The width (points) a line is drawn with: its outline, or a thin line when it has none.
fn line_width(shape: &super::Shape) -> f64 {
    shape.stroke.map_or(1.0, |_| (f64::from(shape.stroke_twips) / 20.0).max(0.25))
}

/// The length and width (points) of an arrowhead of these sizes at the end of a line `w` points wide: Word's
/// small, medium and large arrowheads are two, three and five line widths (and at least 3, 4.5 and 7.5 points).
pub(crate) fn arrow_dims(w: f64, width: super::ArrowSize, length: super::ArrowSize) -> (f64, f64) {
    let side = |s: super::ArrowSize| (w * s.factor()).max(1.5 * s.factor());
    (side(length), side(width))
}

/// The room (points) a shape's picture leaves around its box for half the outline and for arrowheads.
fn shape_pad(shape: &super::Shape) -> f64 {
    use super::Arrowhead;
    let pad = shape.stroke.map_or(0.0, |_| line_width(shape) / 2.0);
    if shape.kind == ShapeKind::Line && (shape.head != Arrowhead::None || shape.tail != Arrowhead::None) {
        let w = line_width(shape);
        let (hl, hw) = arrow_dims(w, shape.head_width, shape.head_length);
        let (tl, tw) = arrow_dims(w, shape.tail_width, shape.tail_length);
        pad.max(arrow_size(w)).max(hl.max(hw).max(tl).max(tw))
    } else {
        pad
    }
}

/// Whether point `p` is covered by an arrowhead whose tip is at `tip` pointing along the unit vector `u`, `l`
/// points long and `width` wide, on a line `w` points wide. Diamonds and ovals are centred on the line's end, like
/// Word's; an open arrowhead is two strokes of the line's width.
fn arrow_covers(kind: super::Arrowhead, tip: (f64, f64), u: (f64, f64), (l, width): (f64, f64), w: f64, p: (f64, f64)) -> bool {
    use super::Arrowhead;
    let (dx, dy) = (p.0 - tip.0, p.1 - tip.1);
    let a = dx * u.0 + dy * u.1;
    let b = (-dx * u.1 + dy * u.0).abs();
    let half = width / 2.0;
    match kind {
        Arrowhead::None => false,
        Arrowhead::Triangle => a <= 0.0 && a >= -l && b <= half * (-a) / l,
        Arrowhead::Stealth => a <= 0.0 && b <= half * (-a) / l && a >= -0.6 * l - 0.4 * l * (b / half),
        Arrowhead::Diamond => a.abs() / (l / 2.0) + b / half <= 1.0,
        Arrowhead::Oval => (a / (l / 2.0)).powi(2) + (b / half).powi(2) <= 1.0,
        Arrowhead::Open => {
            // Distance to the stroke from the tip to (-l, half) (the other side is its mirror image).
            let (ex, ey) = (-l, half);
            let len2 = ex * ex + ey * ey;
            let t = ((a * ex + b * ey) / len2).clamp(0.0, 1.0);
            ((a - t * ex).powi(2) + (b - t * ey).powi(2)).sqrt() <= w.max(0.5) / 2.0
        }
    }
}

/// The outline of a preset shape in its box (points), clockwise; None for rectangles, ellipses, lines and text
/// boxes. Adjustments are DrawingML's defaults.
fn preset_outline(kind: ShapeKind, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> Option<Vec<(f64, f64)>> {
    use std::f64::consts::PI;
    let (w, h) = (x1 - x0, y1 - y0);
    let (cx, cy) = (x0 + w / 2.0, y0 + h / 2.0);
    let ss = w.min(h);
    // A block arrow along an axis: `along` maps (distance from the tail, offset across from the centre line).
    let arrow = |length: f64, across: f64, along: &dyn Fn(f64, f64) -> (f64, f64)| {
        let head = (ss * 0.5).min(length);
        let shaft = across / 4.0;
        let half = across / 2.0;
        [(0.0, -shaft), (length - head, -shaft), (length - head, -half), (length, 0.0), (length - head, half), (length - head, shaft), (0.0, shaft)]
            .iter()
            .map(|&(a, b)| along(a, b))
            .collect::<Vec<_>>()
    };
    let ring = |n: usize, start: f64, radius: &dyn Fn(usize) -> f64| {
        (0..n)
            .map(|k| {
                let t = start + k as f64 * 2.0 * PI / n as f64;
                let r = radius(k);
                (cx + w / 2.0 * r * t.cos(), cy + h / 2.0 * r * t.sin())
            })
            .collect::<Vec<_>>()
    };
    Some(match kind {
        ShapeKind::RoundRectangle => {
            let r = ss * 0.16667;
            let mut out = Vec::new();
            for (k, (ox, oy)) in [(x1 - r, y0 + r), (x1 - r, y1 - r), (x0 + r, y1 - r), (x0 + r, y0 + r)].iter().enumerate() {
                for step in 0..=8 {
                    let t = -PI / 2.0 + (k as f64 + step as f64 / 8.0) * PI / 2.0;
                    out.push((ox + r * t.cos(), oy + r * t.sin()));
                }
            }
            out
        }
        ShapeKind::Triangle => vec![(cx, y0), (x1, y1), (x0, y1)],
        ShapeKind::RightTriangle => vec![(x0, y0), (x1, y1), (x0, y1)],
        ShapeKind::Diamond => vec![(cx, y0), (x1, cy), (cx, y1), (x0, cy)],
        ShapeKind::Parallelogram => {
            let o = ss * 0.25;
            vec![(x0 + o, y0), (x1, y0), (x1 - o, y1), (x0, y1)]
        }
        ShapeKind::Trapezoid => {
            let o = ss * 0.25;
            vec![(x0 + o, y0), (x1 - o, y0), (x1, y1), (x0, y1)]
        }
        ShapeKind::Pentagon => ring(5, -PI / 2.0, &|_| 1.0),
        ShapeKind::Hexagon => {
            let o = ss * 0.25;
            vec![(x0 + o, y0), (x1 - o, y0), (x1, cy), (x1 - o, y1), (x0 + o, y1), (x0, cy)]
        }
        ShapeKind::Octagon => {
            let o = ss * 0.29289;
            vec![(x0 + o, y0), (x1 - o, y0), (x1, y0 + o), (x1, y1 - o), (x1 - o, y1), (x0 + o, y1), (x0, y1 - o), (x0, y0 + o)]
        }
        ShapeKind::Plus => {
            let o = ss * 0.25;
            vec![
                (x0 + o, y0), (x1 - o, y0), (x1 - o, y0 + o), (x1, y0 + o), (x1, y1 - o), (x1 - o, y1 - o),
                (x1 - o, y1), (x0 + o, y1), (x0 + o, y1 - o), (x0, y1 - o), (x0, y0 + o), (x0 + o, y0 + o),
            ]
        }
        ShapeKind::Star => ring(10, -PI / 2.0, &|k| if k % 2 == 0 { 1.0 } else { 0.382 }),
        ShapeKind::RightArrow => arrow(w, h, &|a, b| (x0 + a, cy + b)),
        ShapeKind::LeftArrow => arrow(w, h, &|a, b| (x1 - a, cy - b)),
        ShapeKind::DownArrow => arrow(h, w, &|a, b| (cx - b, y0 + a)),
        ShapeKind::UpArrow => arrow(h, w, &|a, b| (cx + b, y1 - a)),
        ShapeKind::Rectangle | ShapeKind::Ellipse | ShapeKind::Line | ShapeKind::TextBox => return None,
    })
}

/// Inside a polygon (non-zero winding), distance to its outline and how far along the outline the nearest point
/// is; `lengths` are the outline's lengths before each vertex.
fn polygon_probe(points: &[(f64, f64)], lengths: &[f64], (x, y): (f64, f64)) -> (bool, f64, f64) {
    let mut winding = 0i32;
    let (mut best, mut along) = (f64::INFINITY, 0.0);
    for k in 0..points.len() {
        let (a, b) = (points[k], points[(k + 1) % points.len()]);
        if (a.1 <= y) != (b.1 <= y) {
            let t = (y - a.1) / (b.1 - a.1);
            if x < a.0 + t * (b.0 - a.0) {
                winding += if b.1 > a.1 { 1 } else { -1 };
            }
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = (dx * dx + dy * dy).max(1e-12);
        let t = (((x - a.0) * dx + (y - a.1) * dy) / len2).clamp(0.0, 1.0);
        let d = ((x - a.0 - t * dx).powi(2) + (y - a.1 - t * dy).powi(2)).sqrt();
        if d < best {
            best = d;
            along = lengths[k] + t * len2.sqrt();
        }
    }
    (winding != 0, best, along)
}

/// How far a line's end is cut back under its arrowhead, so a wide line does not show beside a pointed tip.
fn arrow_trim(kind: super::Arrowhead, size: f64) -> f64 {
    match kind {
        super::Arrowhead::Triangle | super::Arrowhead::Stealth => size * 0.5,
        _ => 0.0,
    }
}

/// A rectangle, ellipse, line or preset outline drawn to pixels (transparent outside the shape): solid or gradient
/// fills, solid or
/// dashed outlines, and arrowheads at the ends of lines. The picture extends [`shape_pad`] beyond the shape's box
/// on every side.
fn shape_picture(shape: &super::Shape) -> Arc<Picture> {
    let (pw, ph) = (f64::from(shape.width_twips) / 20.0, f64::from(shape.height_twips) / 20.0);
    let stroke = shape.stroke.map(|c| (rgb(c), (f64::from(shape.stroke_twips) / 20.0).max(0.25)));
    let pad = shape_pad(shape);
    let (bw, bh) = (pw + 2.0 * pad, ph + 2.0 * pad);
    // A pattern's cells are three pixels on a side.
    let base = if shape.pattern.is_some() { 3.0 / PATTERN_CELL } else { SHAPE_SCALE };
    let scale = base.min(1600.0 / bw.max(bh).max(1.0));
    let (width, height) = (((bw * scale).ceil() as u32).max(1), ((bh * scale).ceil() as u32).max(1));
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let fill = shape.fill.map(rgb);
    let (x0, y0, x1, y1) = (pad, pad, pad + pw, pad + ph);
    // A gradient runs from the fill colour to its end colour across the box along its angle.
    let gradient = shape.gradient.filter(|_| shape.fill.is_some()).map(|g| {
        let angle = f64::from(g.angle).to_radians();
        let (ux, uy) = (angle.cos(), angle.sin());
        let along = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| x * ux + y * uy);
        let low = along.iter().copied().fold(f64::INFINITY, f64::min);
        let high = along.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (rgb(g.to), (ux, uy), low, (high - low).max(1e-9))
    });
    let lw = line_width(shape);
    let pattern = dash_pattern(shape.dash);
    let unit = stroke.map_or(1.0, |(_, w)| w).max(0.5);
    // A line from its start to its end, cut back under pointed arrowheads.
    let (ax, ay, bx, by) = if shape.flip { (x0, y1, x1, y0) } else { (x0, y0, x1, y1) };
    let line_length = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
    let u = if line_length > 1e-9 { ((bx - ax) / line_length, (by - ay) / line_length) } else { (1.0, 0.0) };
    let (head_size, tail_size) = (arrow_dims(lw, shape.head_width, shape.head_length), arrow_dims(lw, shape.tail_width, shape.tail_length));
    let (trim_a, trim_b) = if line_length > 1e-9 {
        let (ta, tb) = (arrow_trim(shape.head, head_size.0), arrow_trim(shape.tail, tail_size.0));
        let k = if ta + tb > line_length { line_length / (ta + tb) } else { 1.0 };
        (ta * k, tb * k)
    } else {
        (0.0, 0.0)
    };
    let (sa, sb) = ((ax + u.0 * trim_a, ay + u.1 * trim_a), (bx - u.0 * trim_b, by - u.1 * trim_b));
    // Arc length of the ellipse by parametric angle, for dashes along it.
    const STEPS: usize = 256;
    let (rx, ry) = (pw / 2.0, ph / 2.0);
    let arc: Vec<f64> = if shape.kind == ShapeKind::Ellipse && pattern.is_some() {
        let point = |k: usize| {
            let t = k as f64 / STEPS as f64 * std::f64::consts::TAU;
            (rx * t.cos(), ry * t.sin())
        };
        let mut out = vec![0.0; STEPS + 1];
        for k in 1..=STEPS {
            let (p, q) = (point(k - 1), point(k));
            out[k] = out[k - 1] + ((q.0 - p.0).powi(2) + (q.1 - p.1).powi(2)).sqrt();
        }
        out
    } else {
        Vec::new()
    };
    let polygon = preset_outline(shape.kind, (x0, y0, x1, y1)).unwrap_or_default();
    let mut lengths = vec![0.0; polygon.len()];
    for k in 1..polygon.len() {
        let (a, b) = (polygon[k - 1], polygon[k]);
        lengths[k] = lengths[k - 1] + ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    }
    for py in 0..height {
        for px in 0..width {
            // Four samples per pixel smooth the edges.
            let mut cover_fill = 0.0;
            let mut cover_stroke = 0.0;
            for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let (x, y) = ((f64::from(px) + sx) / scale, (f64::from(py) + sy) / scale);
                // Inside the shape, distance to its outline, and how far along the outline that is.
                let (inside, edge, along) = match shape.kind {
                    ShapeKind::Line => {
                        let (dx, dy) = (sb.0 - sa.0, sb.1 - sa.1);
                        let len2 = (dx * dx + dy * dy).max(1e-9);
                        let t = (((x - sa.0) * dx + (y - sa.1) * dy) / len2).clamp(0.0, 1.0);
                        let d = ((x - sa.0 - t * dx).powi(2) + (y - sa.1 - t * dy).powi(2)).sqrt();
                        (false, d, (x - ax) * u.0 + (y - ay) * u.1)
                    }
                    ShapeKind::Ellipse => {
                        let (cx, cy) = (x0 + rx, y0 + ry);
                        let n = (((x - cx) / rx.max(1e-9)).powi(2) + ((y - cy) / ry.max(1e-9)).powi(2)).sqrt();
                        let along = if arc.is_empty() {
                            0.0
                        } else {
                            let t = ((y - cy) / ry.max(1e-9)).atan2((x - cx) / rx.max(1e-9)).rem_euclid(std::f64::consts::TAU);
                            let f = t / std::f64::consts::TAU * STEPS as f64;
                            let k = (f.floor() as usize).min(STEPS - 1);
                            arc[k] + (arc[k + 1] - arc[k]) * (f - k as f64)
                        };
                        (n <= 1.0, (n - 1.0).abs() * rx.min(ry), along)
                    }
                    ShapeKind::Rectangle | ShapeKind::TextBox => {
                        let inside = x >= x0 && x <= x1 && y >= y0 && y <= y1;
                        let d = if inside {
                            (x - x0).min(x1 - x).min(y - y0).min(y1 - y)
                        } else {
                            let dx = (x0 - x).max(x - x1).max(0.0);
                            let dy = (y0 - y).max(y - y1).max(0.0);
                            (dx * dx + dy * dy).sqrt()
                        };
                        // Clockwise from the top-left corner, along the nearest side.
                        let sides = [(y - y0).abs(), (x - x1).abs(), (y - y1).abs(), (x - x0).abs()];
                        let nearest = (0..4).min_by(|a, b| sides[*a].total_cmp(&sides[*b])).unwrap_or(0);
                        let along = match nearest {
                            0 => (x - x0).clamp(0.0, pw),
                            1 => pw + (y - y0).clamp(0.0, ph),
                            2 => pw + ph + (x1 - x).clamp(0.0, pw),
                            _ => 2.0 * pw + ph + (y1 - y).clamp(0.0, ph),
                        };
                        (inside, d, along)
                    }
                    _ => polygon_probe(&polygon, &lengths, (x, y)),
                };
                if inside {
                    cover_fill += 0.25;
                }
                let half = stroke.map_or(0.0, |(_, w)| w / 2.0);
                let half = if shape.kind == ShapeKind::Line && stroke.is_none() { 0.5 } else { half };
                let arrow = shape.kind == ShapeKind::Line
                    && line_length > 1e-9
                    && (arrow_covers(shape.head, (ax, ay), (-u.0, -u.1), head_size, lw, (x, y))
                        || arrow_covers(shape.tail, (bx, by), u, tail_size, lw, (x, y)));
                if arrow || edge <= half && dash_on(pattern, unit, along) {
                    cover_stroke += 0.25;
                }
            }
            let i = ((py * width + px) * 4) as usize;
            let line = if shape.kind == ShapeKind::Line { Some(stroke.map_or([0, 0, 0], |(c, _)| c)) } else { stroke.map(|(c, _)| c) };
            let mut colour = [0.0f64; 3];
            let mut alpha = 0.0;
            if let Some(f) = fill.filter(|_| shape.kind != ShapeKind::Line) {
                alpha = cover_fill;
                colour = f.map(f64::from);
                // A pattern's cells are 0.75 point (a pixel of Word's screen) on a side, from the box's corner.
                if let Some(p) = shape.pattern.filter(|_| gradient.is_none()) {
                    let (x, y) = ((f64::from(px) + 0.5) / scale - x0, (f64::from(py) + 0.5) / scale - y0);
                    let (column, row) = ((x / PATTERN_CELL).floor().rem_euclid(8.0) as usize, (y / PATTERN_CELL).floor().rem_euclid(8.0) as usize);
                    colour = rgb(if p.is_set(row, column) { p.fore } else { p.back }).map(f64::from);
                }
                if let Some((to, (ux, uy), low, span)) = gradient {
                    let (x, y) = ((f64::from(px) + 0.5) / scale, (f64::from(py) + 0.5) / scale);
                    let t = ((x * ux + y * uy - low) / span).clamp(0.0, 1.0);
                    for k in 0..3 {
                        colour[k] = colour[k] * (1.0 - t) + f64::from(to[k]) * t;
                    }
                }
            }
            if let Some(l) = line {
                let a = cover_stroke;
                for k in 0..3 {
                    colour[k] = colour[k] * (1.0 - a) + f64::from(l[k]) * a;
                }
                alpha = a + alpha * (1.0 - a);
                if alpha > 0.0 && a > 0.0 && fill.is_none() {
                    colour = l.map(f64::from);
                }
            }
            if alpha > 0.0 {
                for k in 0..3 {
                    rgba[i + k] = colour[k].round().clamp(0.0, 255.0) as u8;
                }
                rgba[i + 3] = (alpha * 255.0).round() as u8;
            }
        }
    }
    Arc::new(Picture { width, height, rgba, points: (bw, bh), jpeg: None })
}

/// The pieces of a drawn shape in the body: a floating picture of its outline, fill and frame (text flows around it
/// as its wrapping asks), and, for a text box or a shape with text, the text drawn inside its frame, returned to be
/// anchored to the paragraph the shape belongs to.
fn shape_piece(shape: &super::Shape, page: &super::PageSettings, ctx: &mut Context) -> (Vec<Piece>, Option<Drawing>) {
    let float = shape_float(shape, page);
    let text = shape_text(shape, float.as_ref(), ctx);
    (float.map(Piece::Float).into_iter().collect(), text)
}

/// The text of a text box (or of a shape holding paragraphs) at the shape's box, for its anchor paragraph.
fn shape_text(shape: &super::Shape, float: Option<&Float>, ctx: &mut Context) -> Option<Drawing> {
    if shape.paragraphs.is_empty() || shape.kind == ShapeKind::Line {
        return None;
    }
    let float = float?;
    let pad = shape_pad(shape);
    let paras = shape.paragraphs.iter().map(|p| para(p, ctx)).collect();
    let text = Drawing::Text { x: float.x + pad, y: float.y + pad, w: f64::from(shape.width_twips) / 20.0, from_page: float.from_page, paras };
    match shape.warp {
        Some(warp) => warped_text(&text, warp, (f64::from(shape.width_twips) / 20.0, f64::from(shape.height_twips) / 20.0)).or(Some(text)),
        None => Some(text),
    }
}

/// WordArt: the glyph outlines (and rules) of a text box's text stretched to its box and bent by its warp, drawn as a
/// picture over the box (None when the text draws nothing).
fn warped_text(text: &Drawing, warp: super::extras::TextWarp, (w, h): (f64, f64)) -> Option<Drawing> {
    use self::drawing::Segment;
    let Drawing::Text { x, y, w: box_w, paras, .. } = text else { return None };
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let mut items = Vec::new();
    layout::drawing_items(&Drawing::Text { x: 0.0, y: 0.0, w: *box_w, from_page: false, paras: paras.clone() }, 0.0, 0.0, 0.0, &mut items);
    // Closed polygons of each colour, in points of the laid-out text.
    let mut shapes: Vec<([u8; 3], Vec<Vec<(f64, f64)>>)> = Vec::new();
    for item in &items {
        let Some(d) = drawing::text_drawing(item) else { continue };
        let mut polygons: Vec<Vec<(f64, f64)>> = Vec::new();
        let mut at = (0.0, 0.0);
        for segment in &d.outlines {
            match *segment {
                Segment::Move(a, b) => {
                    polygons.push(vec![(a, b)]);
                    at = (a, b);
                }
                Segment::Line(a, b) => {
                    if let Some(p) = polygons.last_mut() {
                        p.push((a, b));
                    }
                    at = (a, b);
                }
                Segment::Cubic(c1, c2, end) => {
                    if let Some(p) = polygons.last_mut() {
                        for k in 1..=8 {
                            let t = f64::from(k) / 8.0;
                            let m = 1.0 - t;
                            let f = |a: f64, b: f64, c: f64, d: f64| m * m * m * a + 3.0 * m * m * t * b + 3.0 * m * t * t * c + t * t * t * d;
                            p.push((f(at.0, c1.0, c2.0, end.0), f(at.1, c1.1, c2.1, end.1)));
                        }
                    }
                    at = end;
                }
                Segment::Close => {}
            }
        }
        for (rx, ry, rw, rh) in d.rules {
            // Rules are split along their length so that they bend with the text.
            let mut p: Vec<(f64, f64)> = (0..=16).map(|k| (rx + rw * f64::from(k) / 16.0, ry)).collect();
            p.extend((0..=16).rev().map(|k| (rx + rw * f64::from(k) / 16.0, ry + rh)));
            polygons.push(p);
        }
        polygons.retain(|p| p.len() > 2);
        if polygons.is_empty() {
            continue;
        }
        match shapes.iter_mut().find(|(c, _)| *c == d.color) {
            Some((_, list)) => list.extend(polygons),
            None => shapes.push((d.color, polygons)),
        }
    }
    let points = || shapes.iter().flat_map(|(_, list)| list.iter().flatten());
    let (left, right) = points().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.0), b.max(p.0)));
    let (top, bottom) = points().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.1), b.max(p.1)));
    if !(right > left && bottom > top) {
        return None;
    }
    let scale = SHAPE_SCALE.min(1600.0 / w.max(h));
    let (width, height) = (((w * scale).ceil() as u32).max(1), ((h * scale).ceil() as u32).max(1));
    // The text's bounding box fills the box; each point moves within the warp's band at its place across.
    let bend = |(px, py): (f64, f64)| {
        let (u, v) = ((px - left) / (right - left), (py - top) / (bottom - top));
        let (upper, lower) = warp.envelope(u);
        (u * w * scale, (upper + v * (lower - upper)) * h * scale)
    };
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for (colour, polygons) in &shapes {
        let edges: Vec<((f64, f64), (f64, f64))> = polygons
            .iter()
            .flat_map(|p| {
                let mapped: Vec<(f64, f64)> = p.iter().copied().map(bend).collect();
                (0..mapped.len()).map(move |k| (mapped[k], mapped[(k + 1) % mapped.len()])).collect::<Vec<_>>()
            })
            .filter(|(a, b)| a.1 != b.1)
            .collect();
        let mut coverage = vec![0.0f64; width as usize];
        for py in 0..height {
            coverage.iter_mut().for_each(|c| *c = 0.0);
            for sub in 0..4 {
                let sy = f64::from(py) + (f64::from(sub) + 0.5) / 4.0;
                // Crossings with their winding direction; filled where the winding is not zero.
                let mut crossings: Vec<(f64, i32)> = edges
                    .iter()
                    .filter(|(a, b)| (a.1 <= sy) != (b.1 <= sy))
                    .map(|(a, b)| (a.0 + (sy - a.1) / (b.1 - a.1) * (b.0 - a.0), if b.1 > a.1 { 1 } else { -1 }))
                    .collect();
                crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut winding = 0;
                for k in 0..crossings.len() {
                    winding += crossings[k].1;
                    if winding == 0 || k + 1 == crossings.len() {
                        continue;
                    }
                    let (a, b) = (crossings[k].0.max(0.0), crossings[k + 1].0.min(f64::from(width)));
                    let mut x = a.floor();
                    while x < b {
                        let overlap = (b.min(x + 1.0) - a.max(x)).max(0.0);
                        coverage[x as usize] += overlap / 4.0;
                        x += 1.0;
                    }
                }
            }
            for (px, c) in coverage.iter().enumerate() {
                let a = c.min(1.0);
                if a <= 0.0 {
                    continue;
                }
                let i = (py as usize * width as usize + px) * 4;
                let old = f64::from(rgba[i + 3]) / 255.0;
                let out = a + old * (1.0 - a);
                for k in 0..3 {
                    let mixed = (f64::from(colour[k]) * a + f64::from(rgba[i + k]) * old * (1.0 - a)) / out;
                    rgba[i + k] = mixed.round().clamp(0.0, 255.0) as u8;
                }
                rgba[i + 3] = (out * 255.0).round() as u8;
            }
        }
    }
    let picture = Arc::new(Picture { width, height, rgba, points: (w, h), jpeg: None });
    Some(Drawing::Picture(Float {
        picture,
        x: *x,
        y: *y,
        w,
        h,
        wrap: layout::Wrap::None,
        from_page: matches!(text, Drawing::Text { from_page: true, .. }),
        crop: [0.0; 4],
    }))
}

/// The picture of a drawn shape (a text box's frame) placed at its position.
fn shape_float(shape: &super::Shape, page: &super::PageSettings) -> Option<Float> {
    let (w, h) = (f64::from(shape.width_twips) / 20.0, f64::from(shape.height_twips) / 20.0);
    if w <= 0.0 && h <= 0.0 {
        return None;
    }
    let picture = shape_picture(shape);
    let size = picture.points;
    // The picture reaches beyond the shape's box by the outline and arrowheads around it.
    let mut float = placed(&shape.position, page, picture, size, [0.0; 4]);
    let pad = shape_pad(shape);
    float.x -= pad;
    float.y -= pad;
    Some(float)
}

/// Pictures and shapes anchored where text does not flow around them (table cells, headers, footers, notes), by
/// paragraph id; each placed on the page of the section it belongs to.
fn nested_drawings(state: &State, meta: &Meta) -> HashMap<u64, Vec<Drawing>> {
    let mut out: HashMap<u64, Vec<Drawing>> = HashMap::new();
    let body: std::collections::HashSet<u64> =
        state.blocks.iter().filter_map(|b| if let Block::Paragraph(p) = b { Some(p.id) } else { None }).collect();
    let shapes: Vec<_> = state.layout.shapes.iter().filter(|s| !body.contains(&s.anchor)).collect();
    if shapes.is_empty() && state.layout.anchored_pictures.is_empty() {
        return out;
    }
    // The page each paragraph is laid out on: its section's.
    let first_page = state.sections.first().map(|s| s.page.clone()).unwrap_or_default();
    let mut page_of: HashMap<u64, &super::PageSettings> = HashMap::new();
    for (k, section) in state.sections.iter().enumerate() {
        let variants = state.layout.section_headers.get(&k);
        for p in section.header.iter().chain(&section.footer).chain(variants.into_iter().flat_map(|v| v.paragraphs())) {
            page_of.insert(p.id, &section.page);
        }
        let end = state.sections.get(k + 1).map_or(state.blocks.len(), |s| s.start_block);
        for block in state.blocks.get(section.start_block..end).unwrap_or_default() {
            if let Block::Table(t) = block {
                for p in t.rows.iter().flatten().flat_map(|c| &c.paragraphs) {
                    page_of.insert(p.id, &section.page);
                }
            }
        }
    }
    let page = |id: u64| page_of.get(&id).copied().unwrap_or(&first_page);
    for picture in &state.layout.anchored_pictures {
        let image = &picture.image;
        let drawn = self::picture(image).unwrap_or_else(|| missing_picture(image));
        let size = (f64::from(image.width_twips) / 20.0, f64::from(image.height_twips) / 20.0);
        let float = placed(&picture.position, page(picture.anchor), drawn, size, picture.crop.fractions());
        out.entry(picture.anchor).or_default().push(Drawing::Picture(float));
    }
    for shape in shapes {
        let Some(float) = shape_float(shape, page(shape.anchor)) else { continue };
        let mut ctx = Context::new(meta);
        let text = shape_text(shape, Some(&float), &mut ctx);
        let list = out.entry(shape.anchor).or_default();
        // A text box without fill or outline still takes its room in the wrapping of the text around it.
        if shape.kind != ShapeKind::TextBox || shape.fill.is_some() || shape.stroke.is_some() || float.wrap != layout::Wrap::None {
            list.push(Drawing::Picture(float));
        }
        list.extend(text);
    }
    out
}

/// Body paragraphs in reading order (tables cell by cell), for numbering notes as they appear.
fn reading_order(blocks: &[Block]) -> Vec<u64> {
    let mut out = Vec::new();
    for block in blocks {
        match block {
            Block::Paragraph(p) => out.push(p.id),
            Block::Table(t) => out.extend(t.rows.iter().flatten().flat_map(|c| &c.paragraphs).map(|p| p.id)),
            _ => {}
        }
    }
    out
}

/// The footnote and endnote numbers given so far.
struct NoteCounters<'a> {
    foot: &'a mut usize,
    end: &'a mut usize,
}

/// The visible mark of the next note: its citation, else the next footnote or endnote number.
fn note_label(note: &super::Footnote, counters: &mut NoteCounters) -> String {
    let number = if note.endnote {
        *counters.end += 1;
        *counters.end
    } else {
        *counters.foot += 1;
        *counters.foot
    };
    note.citation.clone().filter(|c| !c.trim().is_empty()).unwrap_or_else(|| number.to_string())
}

/// The paragraphs of note `k` (the note printed as `index`), followed by the notes referenced in its text (RTF
/// allows notes inside notes): each marked in the text where it is referenced and printed after it with its mark,
/// numbered after the note that references it. `seen` guards against notes that reference each other.
fn note_paras_with_nested(state: &State, k: usize, index: usize, ctx: &mut Context, counters: &mut NoteCounters, seen: &mut Vec<usize>) -> Vec<Para> {
    let note = &state.footnotes[k];
    let position: HashMap<u64, usize> = note.paragraphs.iter().enumerate().map(|(i, p)| (p.id, i)).collect();
    let mut children: Vec<usize> = (0..state.footnotes.len())
        .filter(|c| !seen.contains(c) && position.contains_key(&state.footnotes[*c].at.paragraph))
        .collect();
    children.sort_by_key(|c| (position[&state.footnotes[*c].at.paragraph], state.footnotes[*c].at.offset, *c));
    let mut labelled = Vec::new();
    for c in children {
        let child = &state.footnotes[c];
        let label = note_label(child, counters);
        let list = ctx.inserts.entry(child.at.paragraph).or_default();
        list.push((child.at.offset, Insert::Note(index, label.clone())));
        list.sort_by_key(|(offset, _)| *offset);
        labelled.push((c, label));
    }
    let mut out: Vec<Para> = note.paragraphs.iter().map(|p| para(p, ctx)).collect();
    for (c, label) in labelled {
        seen.push(c);
        let mut paras = note_paras_with_nested(state, c, index, ctx, counters, seen);
        if paras.is_empty() {
            paras.push(Para { size: 10.0, ..Para::default() });
        }
        let size = paras[0].spans.first().map_or(10.0, |s| s.font.size);
        paras[0].spans.insert(
            0,
            Span { text: format!("{label} "), font: Font { size: size * 0.6, ..Font::default() }, rise: size * 0.35, ..Span::default() },
        );
        out.extend(paras);
    }
    out
}

/// A document state as a flow of pieces with its sections, notes and fields.
pub(crate) fn flow(state: &State) -> Result<Flow, Error> {
    flow_with(state, &Meta::new(state, &PdfOptions::default()))
}

fn flow_with(state: &State, meta: &Meta) -> Result<Flow, Error> {
    let accepted;
    let state = if state.track_changes || !state.revisions.is_empty() {
        accepted = super::revisions::accepted(state)?;
        &accepted
    } else {
        state
    };
    let mut inserts: HashMap<u64, Vec<(usize, Insert)>> = HashMap::new();
    for field in &state.fields {
        let insert = match &field.kind {
            // A page field in a number format of its own (`PAGE \* roman`) or in its section's.
            FieldKind::PageNumber => Insert::Field(layout::page_field(false, super::extras::field_format(state, field))),
            FieldKind::PageCount => Insert::Field(layout::page_field(true, super::extras::field_format(state, field))),
            FieldKind::Date => Insert::Text(meta.date_text("DATE")),
            FieldKind::Custom(instruction) => match meta.field(instruction) {
                Some(meta::FieldValue::Page) => Insert::Field(layout::page_field(false, super::extras::field_format(state, field))),
                Some(meta::FieldValue::Pages) => Insert::Field(layout::page_field(true, super::extras::field_format(state, field))),
                Some(meta::FieldValue::Text(text)) => Insert::Text(text),
                None => continue,
            },
        };
        inserts.entry(field.at.paragraph).or_default().push((field.at.offset, insert));
    }
    // Notes are numbered in reading order, footnotes and endnotes separately; a citation replaces the number.
    let drawings = std::rc::Rc::new(nested_drawings(state, meta));
    let order: HashMap<u64, usize> = reading_order(&state.blocks).into_iter().enumerate().map(|(k, id)| (id, k)).collect();
    let mut anchored: Vec<usize> = (0..state.footnotes.len()).filter(|k| order.contains_key(&state.footnotes[*k].at.paragraph)).collect();
    anchored.sort_by_key(|k| (order[&state.footnotes[*k].at.paragraph], state.footnotes[*k].at.offset, *k));
    // Notes referenced from a header or footer (RTF allows them): the mark in the header, the text printed with the
    // endnotes after the body (a header repeats on every page, so its note has no page of its own).
    let decoration: std::collections::HashSet<u64> = state
        .sections
        .iter()
        .flat_map(|sec| sec.header.iter().chain(&sec.footer))
        .chain(state.layout.section_headers.values().flat_map(|v| v.paragraphs()))
        .map(|p| p.id)
        .collect();
    let mut in_headers: Vec<usize> = (0..state.footnotes.len()).filter(|k| decoration.contains(&state.footnotes[*k].at.paragraph)).collect();
    in_headers.sort_by_key(|k| (state.footnotes[*k].at.paragraph, state.footnotes[*k].at.offset, *k));
    let (mut foot, mut end) = (0, 0);
    let mut notes = Vec::new();
    let mut note_ctx = Context::new(meta);
    note_ctx.drawings = drawings.clone();
    let mut counters = NoteCounters { foot: &mut foot, end: &mut end };
    for (k, from_header) in anchored.into_iter().map(|k| (k, false)).chain(in_headers.into_iter().map(|k| (k, true))) {
        let note = &state.footnotes[k];
        let label = note_label(note, &mut counters);
        inserts.entry(note.at.paragraph).or_default().push((note.at.offset, Insert::Note(notes.len(), label.clone())));
        let index = notes.len();
        let mut seen = vec![k];
        let paras = note_paras_with_nested(state, k, index, &mut note_ctx, &mut counters, &mut seen);
        notes.push(Note { label, paras, endnote: note.endnote || from_header });
    }
    for list in inserts.values_mut() {
        list.sort_by_key(|(offset, _)| *offset);
    }
    let mut ctx = Context { inserts, meta, lists: meta::ListCounters::default(), drawings: drawings.clone() };
    let frame = |section: &super::Section, index: usize, ctx: &mut Context| {
        let mut decoration = Context::new(meta);
        decoration.drawings = drawings.clone();
        let mut take = |paras: &[Paragraph]| {
            paras
                .iter()
                .map(|p| {
                    if let Some(found) = ctx.inserts.remove(&p.id) {
                        decoration.inserts.insert(p.id, found);
                    }
                    para(p, &mut decoration)
                })
                .collect()
        };
        let header = take(&section.header);
        let footer = take(&section.footer);
        let empty = super::extras::HeaderVariants::default();
        let variants = state.layout.section_headers.get(&index).unwrap_or(&empty);
        let mut variant = |own: &Option<Vec<Paragraph>>, used: bool| used.then(|| take(own.as_deref().unwrap_or_default()));
        let first_header = variant(&variants.first_header, variants.title_page);
        let first_footer = variant(&variants.first_footer, variants.title_page);
        let even = state.layout.even_and_odd_headers;
        let even_header = variant(&variants.even_header, even);
        let even_footer = variant(&variants.even_footer, even);
        let start = state.layout.section_start(index);
        Frame {
            page: section.page.clone(),
            header,
            footer,
            first_header,
            first_footer,
            even_header,
            even_footer,
            start: start.kind,
            page_number_start: start.page_number_start,
        }
    };
    let first = state.sections.first().cloned().unwrap_or_else(|| super::Section {
        start_block: 0,
        page: Default::default(),
        header: Vec::new(),
        footer: Vec::new(),
    });
    let mut flow = Flow { frame: frame(&first, 0, &mut ctx), pieces: Vec::new(), notes };
    let width_of = |page: &super::PageSettings| {
        let page = layout::usable(page);
        f64::from(page.width_twips - page.margin_left - page.margin_right) / 20.0
    };
    let mut width = width_of(&first.page);
    let mut page = first.page.clone();
    let mut shapes: HashMap<u64, Vec<&super::Shape>> = HashMap::new();
    for shape in &state.layout.shapes {
        shapes.entry(shape.anchor).or_default().push(shape);
    }
    let mut next_section = 1;
    for (index, block) in state.blocks.iter().enumerate() {
        while let Some(section) = state.sections.get(next_section).filter(|s| s.start_block <= index) {
            flow.pieces.push(Piece::Section(Box::new(frame(section, next_section, &mut ctx))));
            width = width_of(&section.page);
            page = section.page.clone();
            next_section += 1;
        }
        match block {
            Block::Paragraph(p) => {
                let mut texts = Vec::new();
                for shape in shapes.remove(&p.id).unwrap_or_default() {
                    let (pieces, text) = shape_piece(shape, &page, &mut ctx);
                    flow.pieces.extend(pieces);
                    texts.extend(text);
                }
                let mut p = para(p, &mut ctx);
                p.drawings.0.extend(texts);
                flow.pieces.push(Piece::Para(p));
            }
            Block::Table(t) => {
                let header_rows = state.layout.header_rows.get(&t.id).map_or(0, |n| usize::from(*n));
                if let Some(piece) = table(t, &mut ctx, width, header_rows) {
                    flow.pieces.push(piece);
                }
            }
            Block::Image(image) => {
                let crop = state.layout.crops.get(&image.id).map_or([0.0; 4], |c| c.fractions());
                match state.layout.floats.get(&image.id) {
                    Some(anchor) => {
                        let picture = picture(image).unwrap_or_else(|| missing_picture(image));
                        let (w, h) = picture.points;
                        flow.pieces.push(Piece::Float(placed(anchor, &page, picture, (w, h), crop)));
                    }
                    None => flow.pieces.push(match image_piece(image) {
                        Piece::Picture(p) if crop.iter().any(|c| *c > 0.0) => Piece::Picture(layout::cropped(&p, crop)),
                        other => other,
                    }),
                }
            }
            Block::SectionBreak => {
                // The next section starts a new page itself.
                if !state.sections.get(next_section).is_some_and(|s| s.start_block == index + 1) {
                    flow.pieces.push(Piece::PageBreak);
                }
            }
        }
    }
    Ok(flow)
}

/// The list markers of the body's paragraphs in order (for tests of list formats).
#[cfg(test)]
pub(crate) fn flow_markers(state: &State) -> Vec<String> {
    flow(state).map(|f| f.pieces.into_iter().filter_map(|p| if let Piece::Para(p) = p { p.marker } else { None }).collect()).unwrap_or_default()
}

/// Body pieces of a Markdown or HTML document (its pictures resolved by the caller), for hosts that lay out text
/// files with [`layout::layout_pieces`].
pub fn state_pieces(state: &State) -> Vec<Piece> {
    flow(state).map(|f| f.pieces).unwrap_or_default()
}
