//! The print layout of DOC42: paragraphs, tables, pictures and notes set on pages of a section's page setup, with
//! headers and footers. Text is shaped with the faces the PDF embeds (the document's fonts, a fallback face per
//! script, Noto Sans as the last resort; see [`super::fonts`]), right-to-left text is reordered with the Unicode
//! bidirectional algorithm and lines break at UAX #14 opportunities, so a page drawn by a host from these items and
//! the PDF written from them break lines and pages at the same places.
//!
//! Coordinates are points from the top-left corner of a page's text area (inside its margins); headers sit above it
//! (negative y), footers below it.
use super::fonts::Face;
use super::shape::{self, Shaped};
use crate::rich::{Alignment, PageNumberFormat, PageSettings, SectionBreakKind};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

/// Single line height as a multiple of the font size.
pub const LEADING: f64 = 1.25;
/// Baseline below the top of a run's line box, as a multiple of its font size.
pub const ASCENT: f64 = 0.93;
/// Advance of a monospaced character, in ems, when no monospaced face is available.
pub const MONO_ADVANCE: f64 = 0.6;
/// Padding inside a table cell.
pub const CELL_PAD: f64 = 4.0;
/// Stands for the current page number in a span's text until the page is known.
pub const PAGE_NUMBER: char = '\u{E000}';
/// Stands for the number of pages in a span's text until the layout is complete.
pub const PAGE_COUNT: char = '\u{E001}';
/// Stand for the current page number written in a number format of its own (a field's `\\* roman`, `\\* ALPHABETIC`,
/// `\\* Arabic` …), in the order of [`page_field_formats`].
pub const PAGE_NUMBER_AS: [char; 5] = ['\u{E010}', '\u{E011}', '\u{E012}', '\u{E013}', '\u{E014}'];
/// Stand for the number of pages written in a number format of its own.
pub const PAGE_COUNT_AS: [char; 5] = ['\u{E018}', '\u{E019}', '\u{E01A}', '\u{E01B}', '\u{E01C}'];
/// The number formats of [`PAGE_NUMBER_AS`] and [`PAGE_COUNT_AS`].
pub fn page_field_formats() -> [PageNumberFormat; 5] {
    [
        PageNumberFormat::Decimal,
        PageNumberFormat::LowerRoman,
        PageNumberFormat::UpperRoman,
        PageNumberFormat::LowerLetter,
        PageNumberFormat::UpperLetter,
    ]
}
/// The stand-in of a page field: the page number (or with `count` the number of pages), in the section's format
/// (`None`) or a format of its own.
pub fn page_field(count: bool, format: Option<PageNumberFormat>) -> char {
    match format {
        None => if count { PAGE_COUNT } else { PAGE_NUMBER },
        Some(f) => {
            let k = page_field_formats().iter().position(|x| *x == f).unwrap_or(0);
            if count { PAGE_COUNT_AS[k] } else { PAGE_NUMBER_AS[k] }
        }
    }
}
/// Whether `c` stands for a page field until the page is known.
pub fn is_page_field(c: char) -> bool {
    matches!(c, PAGE_NUMBER | PAGE_COUNT) || PAGE_NUMBER_AS.contains(&c) || PAGE_COUNT_AS.contains(&c)
}
/// `text` with its page fields filled in: the page number in the section's format `section` (or the field's own),
/// the number of pages in decimal (or the field's own format).
pub fn fill_page_fields(text: &str, number: usize, section: PageNumberFormat, count: usize) -> String {
    if !text.chars().any(is_page_field) {
        return text.to_owned();
    }
    let formats = page_field_formats();
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if c == PAGE_NUMBER {
            out.push_str(&section.format(number));
        } else if c == PAGE_COUNT {
            out.push_str(&count.to_string());
        } else if let Some(k) = PAGE_NUMBER_AS.iter().position(|x| *x == c) {
            out.push_str(&formats[k].format(number));
        } else if let Some(k) = PAGE_COUNT_AS.iter().position(|x| *x == c) {
            out.push_str(&formats[k].format(count));
        } else {
            out.push(c);
        }
    }
    out
}
/// Synthesised bold is drawn this much wider than the regular face (the PDF scales it horizontally to match).
pub const BOLD_WIDTH: f64 = 1.04;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub mono: bool,
    pub bold: bool,
    pub italic: bool,
    pub size: f64,
    /// The family the document names ([`super::fonts::family_id`]; 0 for the default face).
    pub family: u32,
}

impl Default for Font {
    fn default() -> Self {
        Font { mono: false, bold: false, italic: false, size: 12.0, family: 0 }
    }
}

impl Font {
    /// The family the document names (empty for the default face).
    pub fn family_name(&self) -> String {
        super::fonts::family_name(self.family)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub font: Font,
    pub color: [u8; 3],
    pub underline: bool,
    pub strike: bool,
    pub highlight: Option<[u8; 3]>,
    /// Target of a hyperlink (http, https or mailto become PDF links).
    pub link: Option<String>,
    /// Baseline raised by this many points (note references).
    pub rise: f64,
    /// Index of the footnote this span references; the note is set at the foot of the same page.
    pub note: Option<usize>,
}

/// Line spacing of a paragraph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineSpacing {
    /// A multiple of single spacing.
    Multiple(f64),
    /// An exact line height in points.
    Exact(f64),
}

impl Default for LineSpacing {
    fn default() -> Self {
        LineSpacing::Multiple(1.0)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Para {
    pub spans: Vec<Span>,
    pub align: Alignment,
    /// Left indent (the start side's indent in a right-to-left paragraph).
    pub indent: f64,
    /// Right indent.
    pub right: f64,
    /// First-line indent relative to `indent` (negative: hanging).
    pub first_line: f64,
    pub before: f64,
    pub after: f64,
    /// List marker set in the indent ("•", "3.").
    pub marker: Option<String>,
    /// Where the marker starts (from the text area's left edge); by default just left of the text.
    pub marker_at: Option<f64>,
    pub page_break_before: bool,
    /// Font size of an empty paragraph's line.
    pub size: f64,
    pub mono: bool,
    pub spacing: LineSpacing,
    /// Tab stops in points from the text area's left edge.
    pub tabs: Vec<f64>,
    pub keep_lines: bool,
    pub keep_with_next: bool,
    /// A page break follows the paragraph (OpenDocument `fo:break-after`).
    pub page_break_after: bool,
    /// Neither the first nor the last line of the paragraph is left alone on a page.
    pub widow_control: bool,
    /// Heading level (0 = Heading 1) for the PDF's bookmarks.
    pub outline_level: Option<u8>,
    /// Pictures, shapes and text boxes anchored to the paragraph where text does not flow around them (in table
    /// cells, headers, footers and notes): drawn with its first line.
    pub drawings: Drawings,
}

/// A drawing anchored to a paragraph that text does not flow around: a picture (also a drawn shape), or the text of
/// a text box (its frame is a picture). Positions are as in [`Float`]: from the paragraph's left edge and its first
/// line's top, or from the text area's top-left corner when `from_page`.
#[derive(Clone, Debug)]
pub enum Drawing {
    Picture(Float),
    Text { x: f64, y: f64, w: f64, from_page: bool, paras: Vec<Para> },
}

/// The drawings anchored to a paragraph.
#[derive(Clone, Debug, Default)]
pub struct Drawings(pub Vec<Drawing>);

impl PartialEq for Drawings {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self.0.iter().zip(&other.0).all(|pair| match pair {
                (Drawing::Picture(a), Drawing::Picture(b)) => {
                    Arc::ptr_eq(&a.picture, &b.picture) && (a.x, a.y, a.w, a.h, a.from_page) == (b.x, b.y, b.w, b.h, b.from_page)
                }
                (Drawing::Text { x, y, w, from_page, paras }, Drawing::Text { x: x2, y: y2, w: w2, from_page: f2, paras: p2 }) => {
                    (x, y, w, from_page) == (x2, y2, w2, f2) && paras == p2
                }
                _ => false,
            })
    }
}

/// Inner margins of a text box (Word's defaults: 0.1 inch at the sides, 0.05 inch at the top and bottom).
pub const TEXT_BOX_PAD: (f64, f64) = (7.2, 3.6);

/// The items of a laid-out line at (`dx`, `dy`), with the drawings it carries; drawings placed from the text area are
/// moved by `fixed_dy` (so that a later shift of the whole stack puts them where they belong).
fn line_items(line: &Line, dx: f64, dy: f64, fixed_dy: f64) -> Vec<Item> {
    let mut items = Vec::new();
    for d in &line.drawings {
        drawing_items(d, dx, dy, fixed_dy, &mut items);
    }
    items.extend(line.items.iter().map(|i| i.shifted(dx, dy)));
    items
}

pub(crate) fn drawing_items(d: &Drawing, dx: f64, dy: f64, fixed_dy: f64, out: &mut Vec<Item>) {
    let at = |x: f64, y: f64, from_page: bool| if from_page { (x, y + fixed_dy) } else { (dx + x, dy + y) };
    match d {
        Drawing::Picture(f) => {
            let (x, y) = at(f.x, f.y, f.from_page);
            out.push(Item::Picture { x, y, w: f.w, h: f.h, picture: cropped(&f.picture, f.crop) });
        }
        Drawing::Text { x, y, w, from_page, paras } => {
            let (x, mut y) = at(*x, *y, *from_page);
            let width = (w - 2.0 * TEXT_BOX_PAD.0).max(12.0);
            y += TEXT_BOX_PAD.1;
            for (k, p) in paras.iter().enumerate() {
                if k > 0 {
                    y += p.before;
                }
                for line in lines_beside(p, width, &|_| (0.0, 0.0)) {
                    out.extend(line_items(&line, x + TEXT_BOX_PAD.0, y, fixed_dy));
                    y += line.height;
                }
                y += p.after;
            }
        }
    }
}

/// A picture decoded to RGBA (at most 1600 pixels on a side) and its size on the page in points. A baseline JPEG in
/// RGB or grey is also kept as it came, so the PDF carries the original image data.
#[derive(Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub points: (f64, f64),
    /// The original JPEG data, its pixel size and whether it is greyscale.
    pub jpeg: Option<(Arc<[u8]>, u32, u32, bool)>,
}

/// A table cell that owns its grid area (merged cells span rows and columns).
#[derive(Clone, Debug, Default)]
pub struct CellPiece {
    pub row: usize,
    pub col: usize,
    pub rows: usize,
    pub cols: usize,
    pub paras: Vec<Para>,
    pub fill: Option<[u8; 3]>,
    /// Border width in points and colour; cells without one get a thin grey rule.
    pub border: Option<(f64, [u8; 3])>,
}

#[derive(Clone, Debug, Default)]
pub struct TablePiece {
    pub widths: Vec<f64>,
    pub rows: usize,
    pub cells: Vec<CellPiece>,
    /// Rows at the top repeated on every page the table continues on.
    pub header_rows: usize,
}

/// Page setup, headers and footers of a section. The first page of the section and even pages may have their own.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub page: PageSettings,
    pub header: Vec<Para>,
    pub footer: Vec<Para>,
    pub first_header: Option<Vec<Para>>,
    pub first_footer: Option<Vec<Para>>,
    pub even_header: Option<Vec<Para>>,
    pub even_footer: Option<Vec<Para>>,
    /// How the section begins: on a new page (by default), below the previous section, in the next column, or on
    /// the next even or odd page.
    pub start: SectionBreakKind,
    /// The number of the section's first page when its numbering starts again.
    pub page_number_start: Option<u32>,
}

impl Frame {
    /// Header and footer of a page: `first` for the section's first page, `number` the page number.
    pub fn decoration(&self, first: bool, number: usize) -> (&[Para], &[Para]) {
        let header = match (&self.first_header, &self.even_header) {
            (Some(h), _) if first => h,
            (_, Some(h)) if number % 2 == 0 => h,
            _ => &self.header,
        };
        let footer = match (&self.first_footer, &self.even_footer) {
            (Some(f), _) if first => f,
            (_, Some(f)) if number % 2 == 0 => f,
            _ => &self.footer,
        };
        (header, footer)
    }
}

/// A footnote or endnote: its label (the reference mark) and paragraphs.
#[derive(Clone, Debug, Default)]
pub struct Note {
    pub label: String,
    pub paras: Vec<Para>,
    pub endnote: bool,
}

/// How text flows around a floating picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wrap {
    /// Text continues below the picture.
    #[default]
    TopBottom,
    /// Text runs beside the picture on the wider side.
    Square,
    /// The picture is drawn over or behind the text.
    None,
}

/// A picture placed at a position rather than in the text: `x` from the text area's left edge, `y` from the top of
/// the paragraph that follows it (its anchor), or from the text area's top when `from_page`.
#[derive(Clone, Debug)]
pub struct Float {
    pub picture: Arc<Picture>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub wrap: Wrap,
    pub from_page: bool,
    /// Visible part of the picture as fractions cut from its left, top, right and bottom edges.
    pub crop: [f64; 4],
}

#[derive(Clone)]
pub enum Piece {
    Para(Para),
    Table(TablePiece),
    Picture(Arc<Picture>),
    /// A placeholder frame for a picture that could not be decoded, in points.
    MissingPicture(f64, f64),
    PageBreak,
    /// A new section: it starts on a new page with its own page setup, header and footer.
    Section(Box<Frame>),
    /// A floating picture anchored at the next paragraph.
    Float(Float),
}

/// Everything to lay out: the first section's frame, the body and the notes its spans reference.
#[derive(Default)]
pub struct Flow {
    pub frame: Frame,
    pub pieces: Vec<Piece>,
    pub notes: Vec<Note>,
}

/// A glyph of a laid-out text item: `x` from the item's left edge (visual order), `dy` raised, and the range of the
/// item's text it stands for (empty for the second and later glyphs of a cluster).
#[derive(Clone, Debug)]
pub struct PlacedGlyph {
    pub id: u16,
    pub x: f64,
    pub dy: f64,
    pub advance: f64,
    pub text: Range<usize>,
}

/// The shaped glyphs of a text item in one face, in visual order.
#[derive(Clone, Debug)]
pub struct GlyphRun {
    pub face: &'static Face,
    pub synthetic_bold: bool,
    pub synthetic_italic: bool,
    pub rtl: bool,
    pub glyphs: Vec<PlacedGlyph>,
}

impl GlyphRun {
    /// Left and right edges of the glyphs that are not white space, from the item's left edge.
    pub fn ink(&self, text: &str) -> Option<(f64, f64)> {
        let mut out: Option<(f64, f64)> = None;
        for g in &self.glyphs {
            let blank = text.get(g.text.clone()).is_some_and(|t| !t.is_empty() && t.chars().all(char::is_whitespace));
            if !blank {
                let (a, b) = (g.x, g.x + g.advance);
                out = Some(out.map_or((a, b), |(l, r)| (l.min(a), r.max(b))));
            }
        }
        out
    }
}

/// What is drawn on a page, in points from the top-left corner of its text area.
#[derive(Clone, Debug)]
pub enum Item {
    /// A run of text in one face and style, in logical order within its line. `glyphs` holds the shaped glyphs the
    /// PDF draws; hosts may draw `text` with `font` instead.
    Text {
        x: f64,
        y: f64,
        width: f64,
        text: String,
        font: Font,
        color: [u8; 3],
        underline: bool,
        strike: bool,
        link: Option<String>,
        glyphs: Option<Arc<GlyphRun>>,
    },
    Fill { x: f64, y: f64, w: f64, h: f64, color: [u8; 3] },
    Picture { x: f64, y: f64, w: f64, h: f64, picture: Arc<Picture> },
}

impl Item {
    fn shifted(&self, dx: f64, dy: f64) -> Item {
        let mut item = self.clone();
        match &mut item {
            Item::Text { x, y, .. } | Item::Fill { x, y, .. } | Item::Picture { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
        }
        item
    }
    /// The family of the face a text item is drawn with (for hosts that draw text themselves).
    pub fn face_family(&self) -> Option<&str> {
        match self {
            Item::Text { glyphs: Some(run), .. } => Some(run.face.family.as_str()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Page {
    /// The page setup this page was laid out with (always valid).
    pub page: PageSettings,
    pub items: Vec<Item>,
}

impl Page {
    pub fn size_points(&self) -> (f64, f64) {
        (f64::from(self.page.width_twips) / 20.0, f64::from(self.page.height_twips) / 20.0)
    }
    /// Top-left corner of the text area from the page's top-left corner.
    pub fn origin_points(&self) -> (f64, f64) {
        (f64::from(self.page.margin_left) / 20.0, f64::from(self.page.margin_top) / 20.0)
    }
}

/// A heading for the PDF's bookmarks: its level (0 = Heading 1), text, page index and top in points from the text
/// area's top.
#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    pub level: u8,
    pub title: String,
    pub page: usize,
    pub y: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub pages: Vec<Page>,
    /// Headings in reading order.
    pub outline: Vec<Heading>,
}

// MARK: - Metrics

/// Text measure with the faces the PDF embeds (shaped as the layout shapes it).
pub struct Metrics {
    _private: (),
}

impl Metrics {
    pub fn shared() -> &'static Metrics {
        static METRICS: OnceLock<Metrics> = OnceLock::new();
        METRICS.get_or_init(|| Metrics { _private: () })
    }
    /// Whether the default face (Noto Sans) draws `c`.
    pub fn has(&self, c: char) -> bool {
        super::fonts::bundled().has(c)
    }
    /// Advance of `c` in ems of the default face (two digits for a page field).
    pub fn body_em(&self, c: char) -> f64 {
        let face = super::fonts::bundled();
        match c {
            c if is_page_field(c) => 2.0 * face.glyph('0').map_or(0.57, |g| face.advance_em(g)),
            _ => face.glyph(c).or_else(|| face.glyph(' ')).map_or(0.26, |g| face.advance_em(g)),
        }
    }
    pub fn char(&self, c: char, font: Font) -> f64 {
        self.text(&c.to_string(), font)
    }
    /// Width of `text` set in `font`, shaped (kerning, ligatures, fallback faces).
    pub fn text(&self, text: &str, font: Font) -> f64 {
        let shaped = shape::single(text, font);
        shaped.width(0..shaped.text.len())
    }
}

// MARK: - Lines

/// One laid-out line: items relative to the paragraph's text area left edge and the line's top.
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub height: f64,
    pub items: Vec<Item>,
    /// Footnotes referenced on this line.
    pub notes: Vec<usize>,
    /// A page break follows this line.
    pub page_break_after: bool,
    /// Drawings anchored to the paragraph (on its first line).
    pub drawings: Vec<Drawing>,
}

/// A piece of a line before it is placed: a byte range of the paragraph's text in one run.
struct Pending {
    run: usize,
    range: Range<usize>,
    width: f64,
    /// Logical pen position where it was pushed (from the line's start).
    pen: f64,
    /// Tab-separated part of the line.
    chunk: usize,
}

struct Builder<'a> {
    p: &'a Para,
    s: &'a Shaped,
    width: f64,
    out: Vec<Line>,
    items: Vec<Pending>,
    x: f64,
    tallest: f64,
    notes: Vec<usize>,
    chunk: usize,
    /// Space taken by floating pictures beside the line: (left, right) in points, by line top.
    beside: &'a dyn Fn(f64) -> (f64, f64),
    top: f64,
}

impl Builder<'_> {
    fn first(&self) -> bool {
        self.out.is_empty()
    }
    fn excluded(&self) -> (f64, f64) {
        (self.beside)(self.top)
    }
    /// Start indent of the current line (from the text area's start edge).
    fn start(&self) -> f64 {
        let first = if self.first() && self.p.marker_at.is_none() { self.p.first_line } else { 0.0 };
        (self.p.indent + first).max(0.0)
    }
    /// Left edge of the current line's text from the paragraph's left edge (the text area).
    fn left(&self) -> f64 {
        let (l, _) = self.excluded();
        if self.s.rtl {
            self.p.right.max(0.0) + l
        } else {
            self.start() + l
        }
    }
    fn avail(&self) -> f64 {
        let (l, r) = self.excluded();
        (self.width - self.start() - self.p.right.max(0.0) - l - r).max(24.0)
    }
    fn push(&mut self, range: Range<usize>) {
        let mut at = range.start;
        while at < range.end {
            let Some(run) = self.s.run_at(at) else {
                at += self.s.text[at..].chars().next().map_or(1, char::len_utf8);
                continue;
            };
            let end = self.s.runs[run].range.end.min(range.end);
            let width = self.s.width(at..end);
            let span = &self.p.spans[self.s.runs[run].span];
            if let Some(note) = span.note {
                if !self.notes.contains(&note) {
                    self.notes.push(note);
                }
            }
            // A raised reference does not make its line taller.
            if span.rise == 0.0 {
                self.tallest = self.tallest.max(span.font.size);
            }
            self.items.push(Pending { run, range: at..end, width, pen: self.x, chunk: self.chunk });
            self.x += width;
            at = end;
        }
    }
    /// A break-opportunity segment (a word and the spaces after it).
    fn word(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        let core = self.s.width(range.start..self.s.trailing_space(range.clone()));
        if self.x > 0.0 && self.x + core > self.avail() {
            self.finish(true, false);
        }
        if core <= self.avail() {
            self.push(range);
            return;
        }
        // A word longer than the line breaks between clusters.
        let bounds = self.s.cluster_bounds(range.clone());
        let mut from = range.start;
        let mut used = 0.0;
        for pair in bounds.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let w = self.s.width(a..b);
            if self.x + used + w > self.avail() && (self.x > 0.0 || a > from) {
                if a > from {
                    self.push(from..a);
                }
                self.finish(true, false);
                from = a;
                used = 0.0;
            }
            used += w;
        }
        if from < range.end {
            self.push(from..range.end);
        }
    }
    fn tab(&mut self, span: usize) {
        let left = self.start();
        let at = left + self.x;
        let p = self.p;
        let implicit = (self.first() && p.first_line < 0.0 && p.indent > at + 0.5).then_some(p.indent);
        let explicit = p.tabs.iter().copied().filter(|t| *t > at + 0.5).fold(f64::INFINITY, f64::min);
        let default = ((at / 36.0).floor() + 1.0) * 36.0;
        let stop = implicit.unwrap_or(if explicit.is_finite() { explicit } else { default });
        if stop - left > self.avail() {
            self.finish(true, false);
        } else {
            self.x = stop - left;
            self.chunk += 1;
        }
        self.tallest = self.tallest.max(p.spans.get(span).map_or(p.size, |s| s.font.size));
    }
    /// Close the current line; `wrapped` when it ends because the next word did not fit (justified lines stretch).
    fn finish(&mut self, wrapped: bool, page_break: bool) {
        let size = if self.tallest > 0.0 { self.tallest } else { self.p.size };
        let natural = size * LEADING;
        let height = match self.p.spacing {
            LineSpacing::Multiple(k) => natural * k,
            LineSpacing::Exact(h) => h,
        };
        // Extra leading goes above the text, as word processors place it.
        let baseline = (height - natural) + size * ASCENT;
        let avail = self.avail();
        let left = self.left();
        let items = std::mem::take(&mut self.items);
        let s = self.s;
        // White space at the logical end of the line takes no room.
        let trail_start = items.last().map(|i| s.trailing_space(i.range.clone()));
        let trail = match (items.last(), trail_start) {
            (Some(i), Some(t)) => s.width(t..i.range.end),
            _ => 0.0,
        };
        let used = (self.x - trail).max(0.0);
        // Spaces that a justified line widens (not those at its end).
        let stretchable = |k: usize, i: &Pending| -> usize {
            let end = if k + 1 == items.len() { trail_start.unwrap_or(i.range.end) } else { i.range.end };
            s.text[i.range.start..end.max(i.range.start)].matches(' ').count()
        };
        let spaces: usize = items.iter().enumerate().map(|(k, i)| stretchable(k, i)).sum();
        let align = match (self.p.align, s.rtl) {
            (Alignment::Left, true) => Alignment::Right,
            (Alignment::Right, true) => Alignment::Left,
            (a, _) => a,
        };
        let one_chunk = items.iter().all(|i| i.chunk == 0);
        let (shift, stretch) = match align {
            Alignment::Center if one_chunk => (((avail - used) / 2.0).max(0.0), 0.0),
            Alignment::Right if one_chunk => ((avail - used).max(0.0), 0.0),
            Alignment::Justify if wrapped && spaces > 0 && used < avail && one_chunk => (0.0, (avail - used) / spaces as f64),
            _ => (0.0, 0.0),
        };
        // Visual order within each tab-separated chunk: runs reversed by embedding level (UAX #9 rule L2).
        let mut order: Vec<usize> = Vec::with_capacity(items.len());
        let mut k = 0;
        while k < items.len() {
            let chunk = items[k].chunk;
            let mut end = k;
            while end < items.len() && items[end].chunk == chunk {
                end += 1;
            }
            let levels: Vec<u8> = items[k..end].iter().map(|i| s.runs[i.run].level).collect();
            let mut idx: Vec<usize> = (k..end).collect();
            if let Some(&max) = levels.iter().max() {
                let min_odd = levels.iter().copied().filter(|l| l % 2 == 1).min().unwrap_or(max + 1);
                let mut level = max;
                while level >= min_odd && level > 0 {
                    let mut a = 0;
                    while a < idx.len() {
                        if levels[idx[a] - k] >= level {
                            let mut b = a;
                            while b < idx.len() && levels[idx[b] - k] >= level {
                                b += 1;
                            }
                            idx[a..b].reverse();
                            a = b;
                        } else {
                            a += 1;
                        }
                    }
                    level -= 1;
                }
            }
            order.extend(idx);
            k = end;
        }
        // Positions in visual order; a right-to-left line's trailing spaces are at its left.
        let mut xs = vec![0.0; items.len()];
        let mut widths = vec![0.0; items.len()];
        let mut pen = 0.0;
        let mut chunk = usize::MAX;
        for &k in &order {
            let i = &items[k];
            if i.chunk != chunk {
                chunk = i.chunk;
                pen = items.iter().filter(|j| j.chunk == chunk).map(|j| j.pen).fold(f64::INFINITY, f64::min);
            }
            widths[k] = i.width + stretch * stretchable(k, i) as f64;
            xs[k] = pen;
            pen += widths[k];
        }
        let content_left = if s.rtl && one_chunk { trail } else { 0.0 };
        let offset = left + shift - content_left;
        let mut placed = Vec::with_capacity(items.len());
        for (k, i) in items.iter().enumerate() {
            let run = &s.runs[i.run];
            let span = &self.p.spans[run.span];
            let x = offset + xs[k];
            let y = baseline - span.font.size * ASCENT - span.rise;
            if let Some(color) = span.highlight {
                placed.push(Item::Fill { x, y: height - natural, w: widths[k], h: natural, color });
            }
            let line_end = if k + 1 == items.len() { trail_start.unwrap_or(i.range.end) } else { i.range.end };
            let glyphs = place_glyphs(s, run, i.range.clone(), stretch, line_end);
            placed.push(Item::Text {
                x,
                y,
                width: widths[k],
                text: s.text[i.range.clone()].to_owned(),
                font: span.font,
                color: span.color,
                underline: span.underline,
                strike: span.strike,
                link: span.link.clone(),
                glyphs: Some(Arc::new(glyphs)),
            });
        }
        self.top += height;
        self.out.push(Line { height, items: placed, notes: std::mem::take(&mut self.notes), page_break_after: page_break, drawings: Vec::new() });
        self.tallest = 0.0;
        self.x = 0.0;
        self.chunk = 0;
    }
}

/// Glyphs of `range` of a run in visual order, with spaces before `stretch_end` widened by `stretch`.
fn place_glyphs(s: &Shaped, run: &shape::Run, range: Range<usize>, stretch: f64, stretch_end: usize) -> GlyphRun {
    let mut logical: Vec<&shape::Glyph> = run.glyphs.iter().filter(|g| range.contains(&g.cluster)).collect();
    // The text each glyph stands for: its cluster up to the next cluster; later glyphs of a cluster none.
    let mut clusters: Vec<usize> = logical.iter().map(|g| g.cluster).collect();
    clusters.sort_unstable();
    clusters.dedup();
    let next = |c: usize| clusters.iter().copied().find(|x| *x > c).unwrap_or(range.end);
    let mut seen = std::collections::HashSet::new();
    let mut texts: Vec<Range<usize>> = Vec::with_capacity(logical.len());
    for g in &logical {
        if seen.insert(g.cluster) {
            texts.push(g.cluster - range.start..next(g.cluster) - range.start);
        } else {
            texts.push(g.cluster - range.start..g.cluster - range.start);
        }
    }
    let mut pairs: Vec<(&shape::Glyph, Range<usize>)> = logical.drain(..).zip(texts).collect();
    if run.rtl() {
        pairs.reverse();
    }
    let mut x = 0.0;
    let mut glyphs = Vec::with_capacity(pairs.len());
    for (g, text) in pairs {
        let widen = if stretch > 0.0 && g.cluster < stretch_end && s.text[g.cluster..].starts_with(' ') && !text.is_empty() { stretch } else { 0.0 };
        glyphs.push(PlacedGlyph { id: g.id, x: x + g.dx, dy: g.dy, advance: g.advance + widen, text });
        x += g.advance + widen;
    }
    GlyphRun { face: run.face, synthetic_bold: run.synthetic_bold, synthetic_italic: run.synthetic_italic, rtl: run.rtl(), glyphs }
}

/// A text item of one string in one font at (x, y), shaped (list markers, substituted page numbers).
pub fn text_item(text: &str, font: Font, x: f64, y: f64, color: [u8; 3]) -> Item {
    let s = shape::single(text, font);
    let mut glyphs: Vec<PlacedGlyph> = Vec::new();
    let mut face = super::fonts::bundled();
    let (mut bold, mut italic, mut rtl) = (false, false, s.rtl);
    let mut pen = 0.0;
    for run in &s.runs {
        let g = place_glyphs(&s, run, run.range.clone(), 0.0, 0);
        if glyphs.is_empty() {
            face = g.face;
            bold = g.synthetic_bold;
            italic = g.synthetic_italic;
            rtl = g.rtl;
        }
        if g.face.id != face.id {
            continue;
        }
        let width: f64 = g.glyphs.iter().map(|x| x.advance).sum();
        glyphs.extend(g.glyphs.into_iter().map(|mut x| {
            x.x += pen;
            x.text = x.text.start + run.range.start..x.text.end + run.range.start;
            x
        }));
        pen += width;
    }
    let width = s.width(0..s.text.len());
    Item::Text {
        x,
        y,
        width,
        text: s.text.clone(),
        font,
        color,
        underline: false,
        strike: false,
        link: None,
        glyphs: Some(Arc::new(GlyphRun { face, synthetic_bold: bold, synthetic_italic: italic, rtl, glyphs })),
    }
}

/// Lines of one paragraph `width` points wide (the text area or a table cell).
pub fn lines(p: &Para, width: f64, _m: &Metrics) -> Vec<Line> {
    lines_beside(p, width, &|_| (0.0, 0.0))
}

/// Lines of a paragraph next to floating pictures: `beside(top)` is the room they take on the left and right of a
/// line whose top is `top` points below the paragraph's first line.
pub fn lines_beside(p: &Para, width: f64, beside: &dyn Fn(f64) -> (f64, f64)) -> Vec<Line> {
    let s = shape::paragraph(&p.spans);
    let mut b = Builder { p, s: &s, width, out: Vec::new(), items: Vec::new(), x: 0.0, tallest: 0.0, notes: Vec::new(), chunk: 0, beside, top: 0.0 };
    let mut start = 0;
    for &end in &s.breaks {
        let last = s.text[start..end].chars().next_back();
        let special = last.filter(|c| *c == '\t' || shape::forced_break(*c));
        let word_end = special.map_or(end, |c| end - c.len_utf8());
        b.word(start..word_end);
        match special {
            Some('\t') => b.tab(s.span_at(word_end)),
            Some(c) => {
                let span = s.span_at(word_end);
                b.tallest = b.tallest.max(p.spans.get(span).map_or(0.0, |s| if s.rise == 0.0 { s.font.size } else { 0.0 }));
                b.finish(false, c == '\u{0C}')
            }
            None => {}
        }
        start = end;
    }
    b.finish(false, false);
    let mut out = b.out;
    if let (Some(marker), Some(first)) = (&p.marker, out.first_mut()) {
        let font = p.spans.iter().find(|s| s.rise == 0.0).map_or(Font { size: p.size, ..Font::default() }, |s| Font { bold: false, italic: false, ..s.font });
        let w = Metrics::shared().text(marker, font);
        let x = if s.rtl {
            let at = p.marker_at.map_or(width - p.indent + 6.0, |m| width - m - w);
            at.min(width - w).max(0.0)
        } else {
            p.marker_at.unwrap_or(p.indent - w - 6.0).max(0.0)
        };
        let y = first.items.iter().find_map(|i| match i {
            Item::Text { y, font: f, .. } => Some(y + (f.size - font.size) * ASCENT),
            _ => None,
        });
        let y = y.unwrap_or_else(|| first.height - p.size * LEADING + (p.size - font.size) * ASCENT);
        first.items.insert(0, text_item(marker, font, x, y, [0, 0, 0]));
    }
    if let Some(first) = out.first_mut() {
        first.drawings = p.drawings.0.clone();
    }
    out
}

// MARK: - Pages

/// Page setup with usable geometry: the document's own when it leaves room for text, otherwise A4.
pub fn usable(page: &PageSettings) -> PageSettings {
    let ok = page.width_twips >= 1440
        && page.height_twips >= 1440
        && page.width_twips <= 20 * 14400
        && page.height_twips <= 20 * 14400
        && u64::from(page.margin_left) + u64::from(page.margin_right) + 720 <= u64::from(page.width_twips)
        && u64::from(page.margin_top) + u64::from(page.margin_bottom) + 720 <= u64::from(page.height_twips);
    if ok {
        page.clone()
    } else {
        PageSettings::default()
    }
}

fn content_size(page: &PageSettings) -> (f64, f64) {
    (
        f64::from(page.width_twips - page.margin_left - page.margin_right) / 20.0,
        f64::from(page.height_twips - page.margin_top - page.margin_bottom) / 20.0,
    )
}

/// Column count, the first column's width and the gap after it.
fn columns(page: &PageSettings) -> (usize, f64, f64) {
    let boxes = column_boxes(page);
    let gap = boxes.get(1).map_or(0.0, |b| b.0 - boxes[0].0 - boxes[0].1);
    (boxes.len(), boxes[0].1, gap)
}

/// Left edge and width of each column of a frame in the text area: equal columns with `column_gap` between them,
/// or the section's unequal widths and gaps scaled to the text area. Columns narrower than 48 points (24 for
/// unequal ones) leave one column.
pub fn column_boxes(page: &PageSettings) -> Vec<(f64, f64)> {
    let (width, _) = content_size(page);
    let n = usize::from(page.columns.clamp(1, 12));
    if n > 1 && page.column_widths_twips.len() == n {
        let gaps: Vec<f64> = (0..n - 1)
            .map(|k| f64::from(page.column_gaps_twips.get(k).copied().unwrap_or(page.column_gap)) / 20.0)
            .collect();
        let widths: Vec<f64> = page.column_widths_twips.iter().map(|w| f64::from(*w) / 20.0).collect();
        let total: f64 = widths.iter().sum::<f64>() + gaps.iter().sum::<f64>();
        if total > 0.0 {
            let scale = width / total;
            if widths.iter().all(|w| w * scale >= 24.0) {
                let mut x = 0.0;
                let mut out = Vec::with_capacity(n);
                for (k, w) in widths.iter().enumerate() {
                    out.push((x, w * scale));
                    x += w * scale + gaps.get(k).copied().unwrap_or(0.0) * scale;
                }
                return out;
            }
        }
    }
    let gap = f64::from(page.column_gap) / 20.0;
    let w = (width - gap * (n as f64 - 1.0)) / n as f64;
    if n == 1 || w < 48.0 {
        vec![(0.0, width)]
    } else {
        (0..n).map(|k| (k as f64 * (w + gap), w)).collect()
    }
}

const PAGE_LIMIT: usize = 10_000;
const NOTE_SEPARATOR: f64 = 10.0;
/// Space between a header or footer and the body text it pushes away.
const DECORATION_GAP: f64 = 6.0;

/// A laid-out page before headers, footers and page numbers: its frame, items, footnotes, whether it is its
/// section's first page and its page number.
struct Sheet {
    frame: usize,
    items: Vec<Item>,
    notes: Vec<usize>,
    first: bool,
    number: usize,
}

/// A floating picture on the current page: its box in text-area coordinates and how text wraps around it.
#[derive(Clone, Copy)]
struct Placed {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    wrap: Wrap,
}

struct Pager<'a> {
    m: &'a Metrics,
    notes: &'a [Vec<Line>],
    frames: Vec<Frame>,
    pages: Vec<Sheet>,
    frame: usize,
    col: usize,
    y: f64,
    /// Nothing has been placed on the current page.
    fresh: bool,
    /// Height of the footnotes reserved at the current page's foot.
    reserved: f64,
    /// Body text starts this far down (a tall header) and ends this far up (a tall footer).
    head_push: f64,
    foot_push: f64,
    /// Where columns start on the current page: below the header, or below a section that began on this page.
    top: f64,
    /// The next page starts a section.
    section_start: bool,
    floats: Vec<Placed>,
    outline: Vec<Heading>,
    /// A heading whose first line is placed next.
    heading: Option<(u8, String)>,
    /// Where the paragraph whose first line is placed next begins (page index and y), so that the drawings anchored
    /// to it stay there when its first line moves below a float or onto the next page.
    anchor_top: Option<(usize, f64)>,
    /// The columns placed since the page or section began on this page: their frame, top and how far down
    /// anything reaches (for the rule between columns).
    region: (usize, f64, f64),
}

impl Pager<'_> {
    fn page(&self) -> &PageSettings {
        &self.frames[self.frame].page
    }
    fn height(&self) -> f64 {
        content_size(self.page()).1
    }
    fn bottom(&self) -> f64 {
        self.height() - self.reserved - self.foot_push
    }
    fn column(&self) -> (f64, f64) {
        let boxes = column_boxes(self.page());
        boxes[self.col.min(boxes.len() - 1)]
    }
    /// The rules between the columns placed since the region began, if its section asks for them.
    fn close_region(&mut self) {
        let (frame, top, bottom) = self.region;
        let page = &self.frames[frame].page;
        if page.column_rule && bottom > top + 0.5 {
            let boxes = column_boxes(page);
            let rules: Vec<Item> = boxes
                .windows(2)
                .map(|b| Item::Fill { x: (b[0].0 + b[0].1 + b[1].0) / 2.0 - 0.25, y: top, w: 0.5, h: bottom - top, color: [0, 0, 0] })
                .collect();
            if let Some(sheet) = self.pages.last_mut() {
                sheet.items.extend(rules);
            }
        }
        self.region = (self.frame, self.y, self.y);
    }
    /// How far a header or footer reaches into the text area on a page of the current frame.
    fn pushes(&self, first: bool) -> (f64, f64) {
        let frame = &self.frames[self.frame];
        let page = &frame.page;
        let number = self.pages.last().map_or(1, |p| p.number);
        let (header, footer) = frame.decoration(first, number);
        let (width, _) = content_size(page);
        let top = f64::from(page.margin_top) / 20.0;
        let bottom = f64::from(page.margin_bottom) / 20.0;
        let head = if header.is_empty() { 0.0 } else { stack(header, width, self.m, 0.0).1 };
        let foot = if footer.is_empty() { 0.0 } else { stack(footer, width, self.m, 0.0).1 };
        let head_push = (f64::from(page.header_distance_twips) / 20.0 + head + DECORATION_GAP - top).max(0.0);
        let foot_push = (f64::from(page.footer_distance_twips) / 20.0 + foot + DECORATION_GAP - bottom).max(0.0);
        let limit = self.height() / 2.0;
        (head_push.min(limit), foot_push.min(limit))
    }
    /// The number of the next page: the section's restart number on its first page, otherwise one more than the
    /// page before.
    fn next_number(&self, first: bool) -> usize {
        let restart = self.frames[self.frame].page_number_start.filter(|_| first);
        match restart {
            Some(n) => n as usize,
            None => self.pages.last().map_or(1, |p| p.number + 1),
        }
    }
    fn new_page(&mut self) {
        self.close_region();
        let first = std::mem::take(&mut self.section_start) || self.pages.is_empty();
        let number = self.next_number(first);
        if self.pages.len() < PAGE_LIMIT {
            self.pages.push(Sheet { frame: self.frame, items: Vec::new(), notes: Vec::new(), first, number });
        }
        (self.head_push, self.foot_push) = self.pushes(first);
        self.col = 0;
        self.y = self.head_push;
        self.top = self.head_push;
        self.fresh = true;
        self.reserved = 0.0;
        self.floats.clear();
        self.region = (self.frame, self.top, self.top);
    }
    /// Continue in the next column, or on a new page after the last one.
    fn advance(&mut self) {
        let (n, _, _) = columns(self.page());
        if self.col + 1 < n {
            self.col += 1;
            self.y = self.top;
        } else {
            self.new_page();
        }
    }
    fn at_top(&self) -> bool {
        self.y <= self.top + 0.001
    }
    fn place(&mut self, items: impl IntoIterator<Item = Item>) {
        let page = &mut self.pages.last_mut().expect("a page").items;
        let before = page.len();
        page.extend(items);
        let reach = page[before..]
            .iter()
            .map(|i| match i {
                Item::Text { y, font, .. } => y + font.size * LEADING,
                Item::Fill { y, h, .. } | Item::Picture { y, h, .. } => y + h,
            })
            .fold(self.region.2, f64::max);
        self.region.2 = reach.min(self.bottom().max(self.region.1));
        self.fresh = false;
    }
    fn note_height(&self, notes: &[usize], on_page: &[usize]) -> f64 {
        let new: Vec<usize> = notes.iter().copied().filter(|n| !on_page.contains(n)).collect();
        if new.is_empty() {
            return 0.0;
        }
        let lines: f64 = new.iter().filter_map(|n| self.notes.get(*n)).flatten().map(|l| l.height).sum();
        lines + if on_page.is_empty() { NOTE_SEPARATOR } else { 0.0 }
    }
    /// Skip past top-and-bottom floats that cover the current position.
    fn clear_floats(&mut self) {
        let (cx, cw) = self.column();
        loop {
            let y = self.y;
            let blocking = self.floats.iter().filter(|f| f.wrap == Wrap::TopBottom && f.y <= y + 0.01 && f.y + f.h > y && f.x < cx + cw && f.x + f.w > cx).map(|f| f.y + f.h + 6.0).fold(f64::NAN, f64::max);
            if blocking.is_nan() {
                break;
            }
            self.y = blocking;
        }
    }
    fn line(&mut self, line: &Line, x: f64) {
        self.clear_floats();
        let on_page = self.pages.last().map(|p| p.notes.clone()).unwrap_or_default();
        let notes = self.note_height(&line.notes, &on_page);
        if self.y + line.height + notes > self.bottom() && !self.at_top() {
            self.advance();
        }
        let on_page = self.pages.last().map(|p| p.notes.clone()).unwrap_or_default();
        let notes = self.note_height(&line.notes, &on_page);
        self.reserved += notes;
        let page = self.pages.last_mut().expect("a page");
        for n in &line.notes {
            if !page.notes.contains(n) {
                page.notes.push(*n);
            }
        }
        let (cx, _) = self.column();
        let y = self.y;
        if let Some((level, title)) = self.heading.take() {
            self.outline.push(Heading { level, title, page: self.pages.len().saturating_sub(1), y });
        }
        let anchored;
        let line = match self.anchor_top.take() {
            Some((page, top)) if page == self.pages.len() && (top - y).abs() > 0.001 && !line.drawings.is_empty() => {
                let mut moved = line.clone();
                for d in &mut moved.drawings {
                    match d {
                        Drawing::Picture(f) if !f.from_page => f.y += top - y,
                        Drawing::Text { y: dy, from_page: false, .. } => *dy += top - y,
                        _ => {}
                    }
                }
                anchored = moved;
                &anchored
            }
            _ => line,
        };
        self.place(line_items(line, cx + x, y, 0.0));
        self.y += line.height;
        if line.page_break_after {
            self.new_page();
        }
    }
    /// Room square-wrapped floats take beside a line at `top` (text-area coordinates), on the column's left and right.
    fn beside(&self, top: f64, height: f64) -> (f64, f64) {
        let (cx, cw) = self.column();
        beside_boxes(&self.floats, cx, cw, top, height)
    }
    /// The paragraph laid out again where it starts now, when the prepared lines do not fit there: beside a
    /// square-wrapped float, at the width left next to it; with unequal columns, at the widest column's width less
    /// what each line's column lacks (the lines that go on in the next columns and pages take those columns'
    /// widths). None when the prepared lines fit.
    fn fitted(&self, p: &Para) -> Option<Vec<Line>> {
        let (_, cw) = self.column();
        let boxes = column_boxes(self.page());
        let uneven = boxes.iter().any(|b| (b.1 - cw).abs() > 0.01) || (cw - boxes[0].1).abs() > 0.01;
        let floats = self.floats.iter().any(|f| f.wrap == Wrap::Square && f.y + f.h > self.y);
        if !(floats || uneven) {
            return None;
        }
        let widest = boxes.iter().map(|b| b.1).fold(cw, f64::max);
        let top = self.y;
        let size = p.size * LEADING;
        let here = (self.bottom() - top).max(0.0);
        let full = (self.bottom() - self.top).max(size);
        let (col, n) = (self.col, boxes.len());
        Some(lines_beside(p, widest, &|t| {
            if t + size <= here {
                let (left, right) = if floats { self.beside(top + t, size) } else { (0.0, 0.0) };
                (left, right + widest - cw)
            } else {
                let k = (col + 1 + ((t - here) / full) as usize) % n;
                (0.0, widest - boxes[k].1)
            }
        }))
    }
    fn para(&mut self, p: &Para, lines: &[Line], next_first: f64) {
        if p.page_break_before && !self.fresh {
            self.new_page();
        }
        self.anchor_top = (!p.drawings.0.is_empty()).then_some((self.pages.len(), self.y));
        if !self.at_top() {
            self.y += p.before;
        }
        self.clear_floats();
        // A paragraph that keep-with-next, keep-lines or widow control moves into the next column is laid out again
        // there: an unequal column may be narrower (or wider) than the one it was laid out for.
        let mut own = self.fitted(p);
        let total: f64 = own.as_deref().unwrap_or(lines).iter().map(|l| l.height).sum();
        let need = if p.keep_with_next { total + next_first } else if p.keep_lines { total } else { 0.0 };
        if need > 0.0 && self.y + need > self.bottom() && !self.at_top() && need <= self.height() {
            self.advance();
            self.clear_floats();
            own = self.fitted(p);
        }
        // Widow and orphan control: never one line of the paragraph alone at the foot or the head of a page.
        let mut force_break = None;
        let mut moved = false;
        {
            let lines = own.as_deref().unwrap_or(lines);
            if p.widow_control && lines.len() >= 2 && !p.keep_lines {
                let mut y = self.y;
                let mut fit = 0;
                for l in lines {
                    if y + l.height > self.bottom() {
                        break;
                    }
                    y += l.height;
                    fit += 1;
                }
                if fit < lines.len() {
                    if fit == 1 && !self.at_top() {
                        self.advance();
                        moved = true;
                    } else if lines.len() - fit == 1 && fit >= 2 && lines.len() >= 3 {
                        force_break = Some(fit - 1);
                    }
                }
            }
        }
        if moved {
            self.clear_floats();
            own = self.fitted(p);
        }
        let lines = own.as_deref().unwrap_or(lines);
        if let Some(level) = p.outline_level {
            let title: String = p.spans.iter().filter(|s| s.note.is_none()).map(|s| s.text.as_str()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
            if !title.is_empty() {
                self.heading = Some((level.min(8), title));
            }
        }
        for (k, line) in lines.iter().enumerate() {
            if force_break == Some(k) && !self.at_top() {
                self.advance();
            }
            self.line(line, 0.0);
        }
        self.y += p.after;
        if p.page_break_after {
            self.section_like_break();
        }
    }
    /// Begin the section of frame `index` as it asks: below the previous one on the same page, in the next column,
    /// or on a new (even or odd) page.
    fn section(&mut self, index: usize) {
        let previous = self.frame;
        self.frame = index;
        let start = self.frames[index].start;
        let same_page = |a: &PageSettings, b: &PageSettings| {
            a.width_twips == b.width_twips
                && a.height_twips == b.height_twips
                && a.margin_left == b.margin_left
                && a.margin_right == b.margin_right
                && a.margin_top == b.margin_top
                && a.margin_bottom == b.margin_bottom
        };
        let continues = !self.fresh && same_page(&self.frames[previous].page, &self.frames[index].page);
        match start {
            SectionBreakKind::Continuous if continues => {
                // The new section's columns start below what is on the page (columns are not balanced).
                self.frame = previous;
                self.close_region();
                self.frame = index;
                if let Some(page) = self.pages.last_mut() {
                    page.frame = index;
                }
                self.col = 0;
                self.top = self.y;
                self.region = (index, self.y, self.y);
                return;
            }
            SectionBreakKind::NextColumn if continues && self.col + 1 < columns(&self.frames[previous].page).0 => {
                if let Some(page) = self.pages.last_mut() {
                    page.frame = index;
                }
                self.col += 1;
                self.y = self.top;
                return;
            }
            _ => {}
        }
        if self.fresh {
            // Nothing is on the current page yet: it becomes the section's first page.
            let first_page = self.pages.len() <= 1;
            let number = match self.frames[index].page_number_start {
                Some(n) => n as usize,
                None if first_page => 1,
                None => {
                    let k = self.pages.len();
                    self.pages.get(k.wrapping_sub(2)).map_or(1, |p| p.number + 1)
                }
            };
            if let Some(page) = self.pages.last_mut() {
                page.frame = index;
                page.first = true;
                page.number = number;
            }
            (self.head_push, self.foot_push) = self.pushes(true);
            self.y = self.head_push;
            self.top = self.head_push;
            self.col = 0;
            self.region = (index, self.top, self.top);
        } else {
            self.frame = previous;
            self.close_region();
            self.frame = index;
            self.section_start = true;
            self.new_page();
        }
        // An even- or odd-page section leaves a blank page when the next page has the wrong parity.
        let wanted = match start {
            SectionBreakKind::EvenPage => 0,
            SectionBreakKind::OddPage => 1,
            _ => return,
        };
        let number = self.pages.last().map_or(1, |p| p.number);
        if number % 2 != wanted && self.pages.len() < PAGE_LIMIT {
            let len = self.pages.len();
            let blank = len.checked_sub(2).and_then(|k| self.pages.get(k)).map(|p| p.number + 1);
            if let Some(page) = self.pages.last_mut() {
                page.first = false;
                page.number = blank.unwrap_or(page.number);
            }
            self.section_start = true;
            self.new_page();
        }
    }
    /// A page break after content: the next piece starts a new page.
    fn section_like_break(&mut self) {
        self.new_page();
    }
    fn picture(&mut self, w: f64, h: f64, item: impl Fn(f64, f64, f64, f64) -> Vec<Item>) {
        self.clear_floats();
        let (_, cw) = self.column();
        let scale = (cw / w).min((self.height() - self.head_push - self.foot_push).max(24.0) / h).min(1.0);
        let (w, h) = (w * scale, h * scale);
        if self.y + h > self.bottom() && !self.at_top() {
            self.advance();
        }
        let (cx, _) = self.column();
        let items = item(cx, self.y, w, h);
        self.place(items);
        self.y += h + 6.0;
    }
    /// A floating picture: placed relative to the current position (or the text area), within the page.
    fn float(&mut self, f: &Float) {
        let (cx, _) = self.column();
        let (width, height) = content_size(self.page());
        let scale = (width / f.w.max(1.0)).min(height / f.h.max(1.0)).min(1.0);
        let (w, h) = (f.w * scale, f.h * scale);
        let mut y = if f.from_page { f.y } else { self.y + f.y };
        if !f.from_page && y + h > self.bottom() && !self.at_top() && f.wrap != Wrap::None {
            self.advance();
            y = self.y + f.y.max(0.0);
        }
        let y = y.clamp(-f64::from(self.page().margin_top) / 20.0, (height - h).max(0.0));
        let x = (if f.from_page { f.x } else { cx + f.x }).clamp(-f64::from(self.page().margin_left) / 20.0, (width - w).max(0.0));
        let picture = f.picture.clone();
        let crop = f.crop;
        self.place(vec![Item::Picture { x, y, w, h, picture: cropped(&picture, crop) }]);
        self.floats.push(Placed { x, y, w, h, wrap: f.wrap });
    }
    fn table(&mut self, t: &TablePiece) {
        self.clear_floats();
        let (_, cw) = self.column();
        let given: f64 = t.widths.iter().sum();
        let scale = if given > cw && given > 0.0 { cw / given } else { 1.0 };
        let widths: Vec<f64> = t.widths.iter().map(|w| w * scale).collect();
        let x_of = |col: usize| widths.iter().take(col).sum::<f64>();
        let span_width = |c: &CellPiece| widths.iter().skip(c.col).take(c.cols).sum::<f64>();
        let cell_lines: Vec<Vec<Line>> = t
            .cells
            .iter()
            .map(|c| {
                let w = (span_width(c) - 2.0 * CELL_PAD).max(12.0);
                if let Some(flowed) = flowed_lines(&c.paras, w, self.m, None) {
                    return flowed;
                }
                let mut out = Vec::new();
                for (k, p) in c.paras.iter().enumerate() {
                    let mut ls = lines(p, w, self.m);
                    if k > 0 {
                        if let Some(first) = ls.first_mut() {
                            first.height += p.before;
                            for i in &mut first.items {
                                *i = i.shifted(0.0, p.before);
                            }
                            for d in &mut first.drawings {
                                match d {
                                    Drawing::Picture(f) if !f.from_page => f.y += p.before,
                                    Drawing::Text { y, from_page: false, .. } => *y += p.before,
                                    _ => {}
                                }
                            }
                        }
                    }
                    if let Some(last) = ls.last_mut() {
                        if k + 1 < c.paras.len() {
                            last.height += p.after;
                        }
                    }
                    out.extend(ls);
                }
                out
            })
            .collect();
        let content = |k: usize| cell_lines[k].iter().map(|l| l.height).sum::<f64>() + 2.0 * CELL_PAD;
        let mut heights = vec![2.0 * CELL_PAD; t.rows];
        for (k, c) in t.cells.iter().enumerate() {
            if c.rows == 1 && c.row < t.rows {
                heights[c.row] = heights[c.row].max(content(k));
            }
        }
        for (k, c) in t.cells.iter().enumerate() {
            if c.rows > 1 && c.row < t.rows {
                let last = (c.row + c.rows - 1).min(t.rows - 1);
                let have: f64 = heights[c.row..=last].iter().sum();
                if content(k) > have {
                    heights[last] += content(k) - have;
                }
            }
        }
        // Header rows repeat on later pages when they leave room for the body.
        let header_rows = t.header_rows.min(t.rows);
        let header_height: f64 = heights[..header_rows].iter().sum();
        let repeat = header_rows > 0 && header_rows < t.rows && header_height < (self.height() - self.head_push - self.foot_push) / 3.0;
        let place_rows = |pager: &mut Pager, from: usize, to: usize| {
            let (cx, _) = pager.column();
            let top = pager.y;
            let mut items = Vec::new();
            for (k, c) in t.cells.iter().enumerate().filter(|(_, c)| c.row >= from && c.row <= to) {
                let y = top + heights[from..c.row].iter().sum::<f64>();
                let h: f64 = heights[c.row..(c.row + c.rows).min(t.rows)].iter().sum();
                let x = cx + x_of(c.col);
                items.extend(cell_box(c, x, y, span_width(c), h, true, true));
                let mut cy = y + CELL_PAD;
                for line in &cell_lines[k] {
                    items.extend(line_items(line, x + CELL_PAD, cy, 0.0));
                    cy += line.height;
                }
            }
            pager.place(items);
            pager.y += heights[from..=to].iter().sum::<f64>();
        };
        // Bands: runs of rows that merged cells tie together; a band is kept on one page.
        let mut row = 0;
        if !self.at_top() {
            self.y += 2.0;
        }
        let mut at = (self.pages.len(), self.col);
        while row < t.rows {
            let mut end = row;
            let mut k = row;
            while k <= end {
                for c in t.cells.iter().filter(|c| c.row == k) {
                    end = end.max(c.row + c.rows - 1).min(t.rows - 1);
                }
                k += 1;
            }
            let band: f64 = heights[row..=end].iter().sum();
            if self.y + band > self.bottom() && !self.at_top() {
                self.advance();
            }
            if repeat && row >= header_rows && (self.pages.len(), self.col) != at {
                place_rows(self, 0, header_rows - 1);
            }
            let tall = band > self.bottom() - self.y;
            if tall && row == end {
                self.split_row(t, row, &cell_lines, &x_of, &span_width, repeat.then_some(header_rows), &place_rows);
            } else if tall {
                self.split_band(t, row, end, &heights, &cell_lines, &x_of, &span_width);
            } else {
                place_rows(self, row, end);
            }
            at = (self.pages.len(), self.col);
            row = end + 1;
        }
        self.y += 6.0;
    }
    /// A single row taller than the space left: its cells continue on the following pages (after the repeated
    /// header rows).
    #[allow(clippy::too_many_arguments)]
    fn split_row(
        &mut self,
        t: &TablePiece,
        row: usize,
        cell_lines: &[Vec<Line>],
        x_of: &dyn Fn(usize) -> f64,
        span_width: &dyn Fn(&CellPiece) -> f64,
        header: Option<usize>,
        place_rows: &dyn Fn(&mut Pager, usize, usize),
    ) {
        let cells: Vec<usize> = (0..t.cells.len()).filter(|k| t.cells[*k].row == row).collect();
        let mut next: Vec<usize> = vec![0; t.cells.len()];
        let mut first = true;
        loop {
            let room = self.bottom() - self.y;
            let (cx, _) = self.column();
            let top = self.y;
            let mut used: f64 = 2.0 * CELL_PAD;
            let mut segment: Vec<(usize, usize, usize)> = Vec::new();
            for &k in &cells {
                let mut h = 2.0 * CELL_PAD;
                let start = next[k];
                let mut end = start;
                while end < cell_lines[k].len() && (h + cell_lines[k][end].height <= room || end == start && self.at_top()) {
                    h += cell_lines[k][end].height;
                    end += 1;
                }
                used = used.max(h);
                segment.push((k, start, end));
            }
            let done = segment.iter().all(|(k, _, end)| *end >= cell_lines[*k].len());
            let h = if done { used } else { room.max(used) };
            let mut items = Vec::new();
            for &(k, start, end) in &segment {
                let c = &t.cells[k];
                let x = cx + x_of(c.col);
                items.extend(cell_box(c, x, top, span_width(c), h, first, done));
                let mut cy = top + CELL_PAD;
                for line in &cell_lines[k][start..end] {
                    items.extend(line_items(line, x + CELL_PAD, cy, 0.0));
                    cy += line.height;
                }
                next[k] = end;
            }
            self.place(items);
            self.y += h;
            if done || self.pages.len() >= PAGE_LIMIT {
                break;
            }
            first = false;
            self.advance();
            if let Some(rows) = header.filter(|r| *r > 0 && row >= *r) {
                place_rows(self, 0, rows - 1);
            }
        }
    }
    /// Rows tied by vertically merged cells that are taller than a page: each row is placed on its own, and a merged
    /// cell's lines continue in the rows it spans, so the band breaks between rows instead of running off the page.
    #[allow(clippy::too_many_arguments)]
    fn split_band(
        &mut self,
        t: &TablePiece,
        from: usize,
        to: usize,
        heights: &[f64],
        cell_lines: &[Vec<Line>],
        x_of: &dyn Fn(usize) -> f64,
        span_width: &dyn Fn(&CellPiece) -> f64,
    ) {
        let mut next: Vec<usize> = vec![0; t.cells.len()];
        for row in from..=to {
            let h = heights[row];
            if self.y + h > self.bottom() && !self.at_top() {
                self.advance();
            }
            let (cx, _) = self.column();
            let top = self.y;
            let mut items = Vec::new();
            for (k, c) in t.cells.iter().enumerate().filter(|(_, c)| c.row <= row && row < c.row + c.rows) {
                let x = cx + x_of(c.col);
                let first = row == c.row;
                let last = row + 1 == (c.row + c.rows).min(t.rows) || row == to;
                items.extend(cell_box(c, x, top, span_width(c), h, first, last));
                let mut cy = top + if first { CELL_PAD } else { 0.0 };
                let limit = top + h - if last { CELL_PAD } else { 0.0 };
                while next[k] < cell_lines[k].len() && (cy + cell_lines[k][next[k]].height <= limit + 0.01 || last) {
                    let line = &cell_lines[k][next[k]];
                    items.extend(line_items(line, x + CELL_PAD, cy, 0.0));
                    cy += line.height;
                    next[k] += 1;
                }
            }
            self.place(items);
            self.y += h;
        }
    }
}

/// Room square-wrapped boxes take beside a line from `top` to `top + height` in a column from `cx`, `cw` wide, on
/// its left and right: text takes the wider side of each box, 9 points from it.
fn beside_boxes(boxes: &[Placed], cx: f64, cw: f64, top: f64, height: f64) -> (f64, f64) {
    let (mut left, mut right) = (0.0f64, 0.0f64);
    for f in boxes.iter().filter(|f| f.wrap == Wrap::Square && f.y < top + height && f.y + f.h > top) {
        let (a, b) = (f.x - cx, f.x + f.w - cx);
        if b <= 0.0 || a >= cw {
            continue;
        }
        if a > cw - b {
            right = right.max(cw - a + 9.0);
        } else {
            left = left.max(b + 9.0);
        }
    }
    (left, right)
}

/// The box of a drawing that text wraps around, in the coordinates of a stack of paragraphs whose current one starts
/// at `top`; drawings placed from the text area need `origin`, where the stack's top is in the text area.
fn wrap_box(d: &Drawing, top: f64, origin: Option<f64>) -> Option<Placed> {
    let Drawing::Picture(f) = d else { return None };
    if f.wrap == Wrap::None {
        return None;
    }
    let y = if f.from_page { f.y - origin? } else { top + f.y };
    Some(Placed { x: f.x, y, w: f.w, h: f.h, wrap: f.wrap })
}

/// Lines of paragraphs one below the other in a box `width` wide (a header, a footer, a table cell), flowing around
/// the drawings anchored to them that text wraps around: beside square-wrapped ones and below top-and-bottom ones.
/// The spacing between paragraphs and the room skipped below a drawing are lines without items (a skipped line's
/// drawings move to the space before it, so they stay where their paragraph begins). `origin` is where the box's
/// top is in the text area (None when unknown: drawings placed from the text area are not wrapped around). None
/// when no drawing asks for wrapping.
fn flowed_lines(paras: &[Para], width: f64, m: &Metrics, origin: Option<f64>) -> Option<Vec<Line>> {
    if !paras.iter().flat_map(|p| &p.drawings.0).any(|d| wrap_box(d, 0.0, origin).is_some()) {
        return None;
    }
    let spacer = |height: f64| Line { height, ..Line::default() };
    let mut out = Vec::new();
    let mut boxes: Vec<Placed> = Vec::new();
    let mut y = 0.0;
    for (k, p) in paras.iter().enumerate() {
        if k > 0 && p.before > 0.0 {
            out.push(spacer(p.before));
            y += p.before;
        }
        boxes.extend(p.drawings.0.iter().filter_map(|d| wrap_box(d, y, origin)));
        let top = y;
        let size = p.size * LEADING;
        let laid = if boxes.iter().any(|b| b.wrap == Wrap::Square && b.y + b.h > top) {
            lines_beside(p, width, &|t| beside_boxes(&boxes, 0.0, width, top + t, size))
        } else {
            lines(p, width, m)
        };
        for mut line in laid {
            loop {
                let below = boxes
                    .iter()
                    .filter(|b| b.wrap == Wrap::TopBottom && b.y < y + line.height && b.y + b.h > y && b.x < width && b.x + b.w > 0.0)
                    .map(|b| b.y + b.h + 6.0)
                    .fold(f64::NAN, f64::max);
                if below.is_nan() || below <= y {
                    break;
                }
                out.push(Line { height: below - y, drawings: std::mem::take(&mut line.drawings), ..Line::default() });
                y = below;
            }
            y += line.height;
            out.push(line);
        }
        if k + 1 < paras.len() && p.after > 0.0 {
            out.push(spacer(p.after));
            y += p.after;
        }
    }
    Some(out)
}

/// A picture with fractions cut from its edges (left, top, right, bottom).
pub(crate) fn cropped(picture: &Arc<Picture>, crop: [f64; 4]) -> Arc<Picture> {
    if crop.iter().all(|c| *c <= 0.0) || picture.width == 0 || picture.height == 0 {
        return picture.clone();
    }
    let c = crop.map(|v| v.clamp(0.0, 0.95));
    let (w, h) = (picture.width as f64, picture.height as f64);
    let x0 = (c[0] * w).round() as u32;
    let y0 = (c[1] * h).round() as u32;
    let x1 = ((1.0 - c[2]) * w).round().max(f64::from(x0 + 1)) as u32;
    let y1 = ((1.0 - c[3]) * h).round().max(f64::from(y0 + 1)) as u32;
    let (x1, y1) = (x1.min(picture.width), y1.min(picture.height));
    let mut rgba = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
    for y in y0..y1 {
        let row = (y * picture.width * 4) as usize;
        rgba.extend_from_slice(&picture.rgba[row + (x0 * 4) as usize..row + (x1 * 4) as usize]);
    }
    Arc::new(Picture { width: x1 - x0, height: y1 - y0, rgba, points: picture.points, jpeg: None })
}

/// Fill and borders of a cell; `top`/`bottom` draw those edges (a row split over pages leaves them open).
fn cell_box(c: &CellPiece, x: f64, y: f64, w: f64, h: f64, top: bool, bottom: bool) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(fill) = c.fill {
        items.push(Item::Fill { x, y, w, h, color: fill });
    }
    let (t, color) = c.border.unwrap_or((0.5, [160, 160, 160]));
    if top {
        items.push(Item::Fill { x, y, w, h: t, color });
    }
    if bottom {
        items.push(Item::Fill { x, y: y + h - t / 2.0, w, h: t, color });
    }
    items.push(Item::Fill { x, y, w: t, h, color });
    items.push(Item::Fill { x: x + w - t / 2.0, y, w: t, h, color });
    items
}

fn substitute(paras: &[Para], number: usize, format: PageNumberFormat, count: usize) -> Vec<Para> {
    paras
        .iter()
        .map(|p| {
            let mut p = p.clone();
            for s in &mut p.spans {
                if s.text.chars().any(is_page_field) {
                    s.text = fill_page_fields(&s.text, number, format, count);
                }
            }
            p
        })
        .collect()
}

/// The items of paragraphs one below the other, and their height; `origin` is where the stack goes in the text
/// area (drawings placed from the text area stay where they are).
fn stack(paras: &[Para], width: f64, m: &Metrics, origin: f64) -> (Vec<Item>, f64) {
    let mut items = Vec::new();
    let mut y = 0.0;
    if let Some(flowed) = flowed_lines(paras, width, m, Some(origin)) {
        for line in &flowed {
            items.extend(line_items(line, 0.0, y, -origin));
            y += line.height;
        }
        return (items, y);
    }
    for (k, p) in paras.iter().enumerate() {
        if k > 0 {
            y += p.before;
        }
        for line in lines(p, width, m) {
            items.extend(line_items(&line, 0.0, y, -origin));
            y += line.height;
        }
        if k + 1 < paras.len() {
            y += p.after;
        }
    }
    (items, y)
}

fn note_paras(note: &Note) -> Vec<Para> {
    let mut paras = note.paras.clone();
    if paras.is_empty() {
        paras.push(Para { size: 10.0, ..Para::default() });
    }
    let first = &mut paras[0];
    let size = first.spans.first().map_or(10.0, |s| s.font.size);
    first.spans.insert(
        0,
        Span { text: format!("{} ", note.label), font: Font { size: size * 0.6, ..Font::default() }, rise: size * 0.35, ..Span::default() },
    );
    paras
}

/// Lay out a flow on pages.
pub fn layout(flow: &Flow) -> Layout {
    let m = Metrics::shared();
    let first = Frame { page: usable(&flow.frame.page), ..flow.frame.clone() };
    let note_width = content_size(&first.page).0;
    let note_lines: Vec<Vec<Line>> = flow
        .notes
        .iter()
        .map(|n| if n.endnote { Vec::new() } else { note_paras(n).iter().flat_map(|p| lines(p, note_width, m)).collect() })
        .collect();
    let mut pager = Pager {
        m,
        notes: &note_lines,
        frames: vec![first],
        pages: Vec::new(),
        frame: 0,
        col: 0,
        y: 0.0,
        fresh: true,
        reserved: 0.0,
        head_push: 0.0,
        foot_push: 0.0,
        top: 0.0,
        section_start: true,
        floats: Vec::new(),
        outline: Vec::new(),
        heading: None,
        anchor_top: None,
        region: (0, 0.0, 0.0),
    };
    // Lines of every paragraph at its section's column width, and the first line height of the next paragraph.
    let mut frame_of = Vec::with_capacity(flow.pieces.len());
    let mut current = 0usize;
    let mut frames = vec![pager.frames[0].clone()];
    for piece in &flow.pieces {
        if let Piece::Section(f) = piece {
            frames.push(Frame { page: usable(&f.page), ..(**f).clone() });
            current = frames.len() - 1;
        }
        frame_of.push(current);
    }
    let para_lines: Vec<Option<Vec<Line>>> = flow
        .pieces
        .iter()
        .zip(&frame_of)
        .map(|(piece, f)| match piece {
            Piece::Para(p) => Some(lines(p, columns(&frames[*f].page).1, m)),
            _ => None,
        })
        .collect();
    pager.frames = frames;
    pager.new_page();
    for (k, piece) in flow.pieces.iter().enumerate() {
        match piece {
            Piece::PageBreak => pager.new_page(),
            Piece::Section(_) => pager.section(frame_of[k]),
            Piece::Para(p) => {
                let next_first = para_lines.get(k + 1).and_then(|l| l.as_ref()).and_then(|l| l.first()).map_or(0.0, |l| l.height);
                pager.para(p, para_lines[k].as_deref().unwrap_or_default(), next_first);
            }
            Piece::Table(t) => pager.table(t),
            Piece::Picture(picture) => {
                let (w, h) = picture.points;
                pager.picture(w.max(1.0), h.max(1.0), |x, y, w, h| vec![Item::Picture { x, y, w, h, picture: picture.clone() }]);
            }
            Piece::MissingPicture(w, h) => {
                pager.picture(w.max(1.0), h.max(1.0), |x, y, w, h| {
                    let c = [190, 190, 190];
                    vec![
                        Item::Fill { x, y, w, h: 0.5, color: c },
                        Item::Fill { x, y: y + h - 0.5, w, h: 0.5, color: c },
                        Item::Fill { x, y, w: 0.5, h, color: c },
                        Item::Fill { x: x + w - 0.5, y, w: 0.5, h, color: c },
                    ]
                });
            }
            Piece::Float(f) => pager.float(f),
        }
        if pager.pages.len() >= PAGE_LIMIT {
            break;
        }
    }
    // Endnotes follow the body.
    let endnotes: Vec<&Note> = flow.notes.iter().filter(|n| n.endnote).collect();
    if !endnotes.is_empty() && pager.pages.len() < PAGE_LIMIT {
        let (_, cw) = pager.column();
        if !pager.at_top() {
            pager.y += 12.0;
        }
        if pager.y + 24.0 > pager.bottom() {
            pager.advance();
        }
        let (cx, _) = pager.column();
        let y = pager.y;
        pager.place([Item::Fill { x: cx, y, w: (cw / 3.0).min(144.0), h: 0.5, color: [0, 0, 0] }]);
        pager.y += 6.0;
        for note in endnotes {
            for p in note_paras(note) {
                let ls = lines(&p, cw, m);
                pager.para(&p, &ls, 0.0);
            }
        }
    }
    pager.close_region();
    finish(pager, &note_lines, m)
}

/// Replaces page fields in a text item and shapes it again.
fn fill_fields(item: &mut Item, number: usize, format: PageNumberFormat, count: usize) {
    if let Item::Text { x, y, text, font, color, underline, strike, link, .. } = item {
        if !text.chars().any(is_page_field) {
            return;
        }
        let filled = fill_page_fields(text, number, format, count);
        let mut fresh = text_item(&filled, *font, *x, *y, *color);
        if let Item::Text { underline: u, strike: s, link: l, .. } = &mut fresh {
            *u = *underline;
            *s = *strike;
            *l = link.take();
        }
        *item = fresh;
    }
}

fn finish(pager: Pager, note_lines: &[Vec<Line>], m: &Metrics) -> Layout {
    let count = pager.pages.len();
    let mut pages = Vec::with_capacity(count);
    for sheet in pager.pages {
        let Sheet { frame: frame_index, mut items, notes, first, number } = sheet;
        let frame = &pager.frames[frame_index];
        let page = frame.page.clone();
        let (width, height) = content_size(&page);
        // Page fields in the body, in the section's number format.
        let format = page.page_number_format;
        for item in &mut items {
            fill_fields(item, number, format, count);
        }
        // Footnotes at the foot of the page.
        if !notes.is_empty() {
            let total: f64 = notes.iter().filter_map(|n| note_lines.get(*n)).flatten().map(|l| l.height).sum();
            let mut y = height - total - NOTE_SEPARATOR;
            items.push(Item::Fill { x: 0.0, y: y + 3.0, w: (width / 3.0).min(144.0), h: 0.5, color: [0, 0, 0] });
            y += NOTE_SEPARATOR;
            for line in notes.iter().filter_map(|n| note_lines.get(*n)).flatten() {
                items.extend(line_items(line, 0.0, y, 0.0));
                y += line.height;
            }
        }
        // Header from the header distance down; footer up from the footer distance.
        let (header, footer) = frame.decoration(first, number);
        let top = f64::from(page.margin_top) / 20.0;
        if !header.is_empty() {
            let y = f64::from(page.header_distance_twips) / 20.0 - top;
            let (header, _) = stack(&substitute(header, number, format, count), width, m, y);
            items.extend(header.iter().map(|i| i.shifted(0.0, y)));
        }
        if !footer.is_empty() {
            let paras = substitute(footer, number, format, count);
            let h = stack(&paras, width, m, 0.0).1;
            let y = f64::from(page.height_twips) / 20.0 - f64::from(page.footer_distance_twips) / 20.0 - h - top;
            let (footer, _) = stack(&paras, width, m, y);
            items.extend(footer.iter().map(|i| i.shifted(0.0, y)));
        }
        pages.push(Page { page, items });
    }
    Layout { pages, outline: pager.outline }
}

/// Lay out pieces on pages of `page` (no header, footer or notes).
pub fn layout_pieces(pieces: Vec<Piece>, page: &PageSettings) -> Layout {
    layout(&Flow { frame: Frame { page: page.clone(), ..Frame::default() }, pieces, notes: Vec::new() })
}

/// A plain-text or source file: one paragraph per line; source monospaced, text in body type.
pub fn text_pieces(text: &str, mono: bool) -> Vec<Piece> {
    let size = if mono { 9.5 } else { 11.0 };
    let font = Font { mono, bold: false, italic: false, size, family: 0 };
    text.strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .map(|line| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let page_break_before = line.contains('\u{c}');
            let line = line.replace('\u{c}', " ");
            let text = if mono { expand_tabs(&line) } else { line.replace('\t', "    ") };
            Piece::Para(Para {
                spans: vec![Span { text, font, ..Span::default() }],
                after: if mono { 0.0 } else { 2.0 },
                page_break_before,
                size,
                mono,
                ..Para::default()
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
