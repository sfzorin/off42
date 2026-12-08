//! Print-layout details of a document that DOC42 keeps but does not edit directly: the first-page and even-page
//! headers and footers of sections, pictures placed at a position with text wrapping around them, cropped pictures,
//! table rows repeated on every page, list number formats of OpenDocument and RTF lists, and drawn shapes
//! (rectangles, ellipses, lines and text boxes). Importers fill them in, writers save them back where the format can
//! hold them, and the print layout ([`super::pdf`]) draws them.
//!
//! Everything is keyed by the id of what it belongs to (a section's index, an image, a table, a list or a
//! paragraph), so a [`super::State`] without them reads and edits exactly as before.
use super::{FieldKind, Image, PageNumberFormat, Paragraph, State, TextStyle};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Layout details of a document (see the module documentation). Empty for documents without them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LayoutExtras {
    /// First-page and even-page headers and footers, by section index.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub section_headers: BTreeMap<usize, HeaderVariants>,
    /// Even pages use the even header and footer of their section (Word's `evenAndOddHeaders` setting). OpenDocument
    /// and RTF give each section's left pages their own header, which sets this too.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub even_and_odd_headers: bool,
    /// Pictures placed at a position rather than in the line of text, by image block id. The image block stands
    /// before the paragraph it is anchored to.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub floats: BTreeMap<u64, Anchor>,
    /// The visible part of pictures, by image block id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub crops: BTreeMap<u64, Crop>,
    /// Rows at the top of a table that repeat on every page it continues on, by table id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub header_rows: BTreeMap<u64, u16>,
    /// Number formats of lists, by [`super::ListMarker::id`]. Word lists keep theirs in `word/numbering.xml`;
    /// OpenDocument list styles and RTF list tables are read into these.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub list_styles: BTreeMap<u64, ListStyle>,
    /// Drawn shapes, each anchored to a paragraph: a body paragraph, a paragraph of a table cell, a header or
    /// footer (of [`super::Section`] or [`HeaderVariants`]) or a note.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<Shape>,
    /// How sections begin and number their pages, by section index. A section without an entry starts on a new
    /// page and continues the page numbers of the one before; the first section's `kind` is not used.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub section_starts: BTreeMap<usize, SectionStart>,
    /// Pictures placed at a position whose anchor paragraph is not a body paragraph: in a table cell, a header or
    /// footer, a note or a text box. (A floating picture of the body is an image block with an entry in `floats`.)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub anchored_pictures: Vec<AnchoredPicture>,
    /// Page-number and page-count fields that write their number in a format of their own, by field id (Word's
    /// `PAGE \* roman`, `NUMPAGES \* ALPHABETIC`, `PAGE \* Arabic`; OpenDocument's `style:num-format` of
    /// `text:page-number`). A field without an entry writes the page number in its section's format and the page
    /// count in decimal.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub field_formats: BTreeMap<u64, PageNumberFormat>,
}

impl LayoutExtras {
    pub fn is_empty(&self) -> bool {
        *self == LayoutExtras::default()
    }
    /// Every paragraph the extras hold (headers, footers and text boxes), for id checks and searches.
    pub fn paragraphs(&self) -> impl Iterator<Item = &Paragraph> {
        self.section_headers
            .values()
            .flat_map(HeaderVariants::paragraphs)
            .chain(self.shapes.iter().flat_map(|s| s.paragraphs.iter()))
    }
    /// How section `index` begins and numbers its pages.
    pub fn section_start(&self, index: usize) -> SectionStart {
        self.section_starts.get(&index).copied().unwrap_or_default()
    }
    /// The first-page and even-page headers of a section, created when missing.
    pub fn section(&mut self, index: usize) -> &mut HeaderVariants {
        self.section_headers.entry(index).or_default()
    }
}

/// First-page and even-page headers and footers of a section. `title_page` gives the first page its own header and
/// footer (Word's `titlePg`): when it is set and `first_header` is None, the first page has an empty header.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HeaderVariants {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub title_page: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_header: Option<Vec<Paragraph>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_footer: Option<Vec<Paragraph>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub even_header: Option<Vec<Paragraph>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub even_footer: Option<Vec<Paragraph>>,
}

impl HeaderVariants {
    pub fn paragraphs(&self) -> impl Iterator<Item = &Paragraph> {
        [&self.first_header, &self.first_footer, &self.even_header, &self.even_footer].into_iter().flatten().flatten()
    }
    pub fn is_empty(&self) -> bool {
        *self == HeaderVariants::default()
    }
}

/// How text flows around a floating picture or shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wrap {
    /// Text continues above and below it (Word's top-and-bottom, OpenDocument `none` wrapping).
    #[default]
    TopBottom,
    /// Text runs beside it (square, tight and through wrapping, OpenDocument parallel/left/right/dynamic).
    Square,
    /// It is drawn in front of the text, which ignores it.
    InFront,
    /// It is drawn behind the text, which ignores it.
    Behind,
}

/// What a floating object's position is measured from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnchorFrom {
    /// Horizontally the column (text area), vertically the top of the anchor paragraph.
    #[default]
    Paragraph,
    /// The page's text area (inside the margins).
    Margin,
    /// The edge of the page.
    Page,
}

/// Where a floating picture is: an offset in twips from what `from` names, and how text wraps around it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Anchor {
    pub x_twips: i32,
    pub y_twips: i32,
    /// What `x_twips` is measured from.
    pub x_from: AnchorFrom,
    /// What `y_twips` is measured from.
    pub y_from: AnchorFrom,
    pub wrap: Wrap,
}

/// The visible part of a picture: what is cut from each edge, in thousandths of a percent of its size (100 000 is
/// the whole side; DrawingML's `srcRect` unit).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Crop {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Crop {
    pub fn is_empty(&self) -> bool {
        *self == Crop::default()
    }
    /// The fractions cut from the left, top, right and bottom edges.
    pub fn fractions(&self) -> [f64; 4] {
        [self.left, self.top, self.right, self.bottom].map(|v| f64::from(v.clamp(0, 99_000)) / 100_000.0)
    }
}

/// Number format of a list level, as Word names them (`decimal`, `decimalZero`, `lowerLetter`, `upperLetter`,
/// `lowerRoman`, `upperRoman`, `bullet`, `none`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ListLevel {
    pub format: String,
    /// The marker template: `%1` … `%9` stand for the numbers of levels 1 … 9 (Word's `lvlText`, RTF's
    /// `\leveltext`), for example "%1.%2)". For bullets, the bullet character.
    pub text: String,
    /// The number of the first item.
    pub start: u32,
}

impl Default for ListLevel {
    fn default() -> Self {
        ListLevel { format: "decimal".into(), text: "%1.".into(), start: 1 }
    }
}

/// The levels of a list style (level 0 is the outermost).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ListStyle {
    /// A name the source format gives the list style (an OpenDocument list style name), kept for saving.
    /// Lists with the same name count on together (an OpenDocument list nested in another continues its style's
    /// numbering); lists without one count on their own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub levels: BTreeMap<u8, ListLevel>,
    /// This list starts its numbering again at each level's start (a new top-level OpenDocument list) instead of
    /// continuing an earlier list of the same name.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub restart: bool,
}

/// What a drawn shape is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeKind {
    #[default]
    Rectangle,
    Ellipse,
    /// A straight line from the top-left to the bottom-right corner of its box (or, with `flip`, from the
    /// bottom-left to the top-right corner).
    Line,
    /// A rectangle holding paragraphs.
    TextBox,
    /// Preset outlines of Word's and OpenDocument's shapes (DrawingML `roundRect`, `triangle`, `rtTriangle`,
    /// `diamond`, `parallelogram`, `trapezoid`, `pentagon`, `hexagon`, `octagon`, `plus`, `star5` and the block
    /// arrows), drawn in their box; any of them may hold paragraphs like a text box.
    RoundRectangle,
    Triangle,
    RightTriangle,
    Diamond,
    Parallelogram,
    Trapezoid,
    Pentagon,
    Hexagon,
    Octagon,
    Plus,
    Star,
    RightArrow,
    LeftArrow,
    UpArrow,
    DownArrow,
}

/// The preset shapes beyond rectangles, ellipses, lines and text boxes, with their DrawingML preset, OfficeArt shape
/// type (RTF `shapeType`, Word 97 FSP) and OpenDocument `draw:enhanced-geometry` type.
const PRESETS: [(ShapeKind, &str, u16, &str); 15] = [
    (ShapeKind::RoundRectangle, "roundRect", 2, "round-rectangle"),
    (ShapeKind::Triangle, "triangle", 5, "isosceles-triangle"),
    (ShapeKind::RightTriangle, "rtTriangle", 6, "right-triangle"),
    (ShapeKind::Diamond, "diamond", 4, "diamond"),
    (ShapeKind::Parallelogram, "parallelogram", 7, "parallelogram"),
    (ShapeKind::Trapezoid, "trapezoid", 8, "trapezoid"),
    (ShapeKind::Pentagon, "pentagon", 56, "pentagon"),
    (ShapeKind::Hexagon, "hexagon", 9, "hexagon"),
    (ShapeKind::Octagon, "octagon", 10, "octagon"),
    (ShapeKind::Plus, "plus", 11, "cross"),
    (ShapeKind::Star, "star5", 12, "star5"),
    (ShapeKind::RightArrow, "rightArrow", 13, "right-arrow"),
    (ShapeKind::LeftArrow, "leftArrow", 66, "left-arrow"),
    (ShapeKind::UpArrow, "upArrow", 68, "up-arrow"),
    (ShapeKind::DownArrow, "downArrow", 67, "down-arrow"),
];

impl ShapeKind {
    /// Whether it is one of the preset outlines (not a rectangle, ellipse, line or text box).
    pub fn is_preset(self) -> bool {
        PRESETS.iter().any(|p| p.0 == self)
    }
    /// The DrawingML preset geometry (`a:prstGeom prst`) of a preset outline.
    pub fn drawingml_preset(self) -> Option<&'static str> {
        PRESETS.iter().find(|p| p.0 == self).map(|p| p.1)
    }
    pub fn from_drawingml_preset(name: &str) -> Option<ShapeKind> {
        PRESETS.iter().find(|p| p.1 == name).map(|p| p.0)
    }
    /// The OfficeArt shape type (MSOSPT) of a preset outline.
    pub fn office_art_type(self) -> Option<u16> {
        PRESETS.iter().find(|p| p.0 == self).map(|p| p.2)
    }
    pub fn from_office_art_type(spt: u16) -> Option<ShapeKind> {
        PRESETS.iter().find(|p| p.2 == spt).map(|p| p.0)
    }
    /// The OpenDocument `draw:type` of a preset outline.
    pub fn odf_type(self) -> Option<&'static str> {
        PRESETS.iter().find(|p| p.0 == self).map(|p| p.3)
    }
    pub fn from_odf_type(name: &str) -> Option<ShapeKind> {
        PRESETS.iter().find(|p| p.3 == name).map(|p| p.0)
    }
}

/// A drawn shape anchored to a paragraph: rectangles, ellipses and lines, and text boxes with their paragraphs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shape {
    pub id: u64,
    /// The paragraph it is anchored to (it is laid out where that paragraph starts).
    pub anchor: u64,
    pub kind: ShapeKind,
    pub position: Anchor,
    pub width_twips: u32,
    pub height_twips: u32,
    /// Fill colour (0xRRGGBB); None for no fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<u32>,
    /// Outline colour (0xRRGGBB); None for no outline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<u32>,
    /// Outline width in twips.
    pub stroke_twips: u32,
    /// A line runs from the bottom-left to the top-right corner.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    /// Text of a text box.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub paragraphs: Vec<Paragraph>,
    /// A gradient fill from `fill` (None: a solid or no fill).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Gradient>,
    /// The outline's dash pattern.
    #[serde(skip_serializing_if = "is_solid")]
    pub dash: LineDash,
    /// Arrowheads at the start and the end of a line.
    #[serde(skip_serializing_if = "is_no_arrow")]
    pub head: Arrowhead,
    #[serde(skip_serializing_if = "is_no_arrow")]
    pub tail: Arrowhead,
    /// Width and length of the arrowheads at the start and the end (Word's `w`/`len`, RTF's
    /// `lineStartArrowWidth`/`lineStartArrowLength`).
    #[serde(skip_serializing_if = "is_medium")]
    pub head_width: ArrowSize,
    #[serde(skip_serializing_if = "is_medium")]
    pub head_length: ArrowSize,
    #[serde(skip_serializing_if = "is_medium")]
    pub tail_width: ArrowSize,
    #[serde(skip_serializing_if = "is_medium")]
    pub tail_length: ArrowSize,
    /// A two-colour 8x8 pattern fill (`fill` then holds its average colour, for readers and views without
    /// patterns).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pattern: Option<FillPattern>,
    /// WordArt: the text box's text is drawn bent to this shape and stretched to the box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warp: Option<TextWarp>,
}

/// A pattern fill: an 8x8 bitmap whose set cells are drawn in `fore` and the others in `back` (Word's pattern
/// fills, DrawingML `a:pattFill` presets, OpenDocument hatches and small two-colour bitmap fills).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FillPattern {
    /// Rows from the top; the high bit of a row is its left cell.
    pub cells: [u8; 8],
    /// Colours as 0xRRGGBB.
    pub fore: u32,
    pub back: u32,
}

impl FillPattern {
    /// The colour a viewer without patterns shows: `fore` and `back` mixed by the share of set cells.
    pub fn average(&self) -> u32 {
        let share = f64::from(self.cells.iter().map(|r| r.count_ones()).sum::<u32>()) / 64.0;
        let mix = |shift: u32| {
            let (f, b) = (f64::from((self.fore >> shift) & 0xFF), f64::from((self.back >> shift) & 0xFF));
            ((f * share + b * (1.0 - share)).round() as u32) << shift
        };
        mix(16) | mix(8) | mix(0)
    }
    /// Whether the cell in `row` and `column` (both 0 to 7) is drawn in the foreground colour.
    pub fn is_set(&self, row: usize, column: usize) -> bool {
        self.cells[row % 8] & (0x80 >> (column % 8)) != 0
    }
}

/// The basic WordArt warps: text bent along an arch, a wave, slanted, or bulging out or pinched in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextWarp {
    ArchUp,
    ArchDown,
    Wave,
    DoubleWave,
    SlantUp,
    SlantDown,
    Inflate,
    Deflate,
}

fn is_medium(a: &ArrowSize) -> bool {
    *a == ArrowSize::Medium
}

/// The width or length of an arrowhead: Word's small, medium and large (`sm`, `med`, `lg`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArrowSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl ArrowSize {
    /// Multiple of the line width (Word draws small, medium and large arrowheads two, three and five line widths
    /// wide or long).
    pub fn factor(self) -> f64 {
        match self {
            ArrowSize::Small => 2.0,
            ArrowSize::Medium => 3.0,
            ArrowSize::Large => 5.0,
        }
    }
    /// OfficeArt/RTF values: 0 narrow or short, 1 medium, 2 wide or long.
    pub fn from_office_art(v: i64) -> ArrowSize {
        match v {
            0 => ArrowSize::Small,
            2 => ArrowSize::Large,
            _ => ArrowSize::Medium,
        }
    }
    pub fn office_art(self) -> i64 {
        match self {
            ArrowSize::Small => 0,
            ArrowSize::Medium => 1,
            ArrowSize::Large => 2,
        }
    }
    /// DrawingML `w`/`len` values.
    pub fn from_drawingml(v: &str) -> ArrowSize {
        match v {
            "sm" => ArrowSize::Small,
            "lg" => ArrowSize::Large,
            _ => ArrowSize::Medium,
        }
    }
    pub fn drawingml(self) -> &'static str {
        match self {
            ArrowSize::Small => "sm",
            ArrowSize::Medium => "med",
            ArrowSize::Large => "lg",
        }
    }
}

fn is_solid(d: &LineDash) -> bool {
    *d == LineDash::Solid
}
fn is_no_arrow(a: &Arrowhead) -> bool {
    *a == Arrowhead::None
}

/// How a section begins (Word's `w:type` of a section, RTF's `\sbk…`, a page break with a new OpenDocument master
/// page).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SectionBreakKind {
    /// On a new page.
    #[default]
    NextPage,
    /// On the same page, below the previous section (page size and orientation cannot change there).
    Continuous,
    /// On the next even page (a blank page comes between when needed).
    EvenPage,
    /// On the next odd page.
    OddPage,
    /// In the next column (on the same page when the previous section has columns left).
    NextColumn,
}

/// How a section begins and whether its page numbers start again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SectionStart {
    pub kind: SectionBreakKind,
    /// The number of the section's first page, when its numbering starts again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_number_start: Option<u32>,
}

impl SectionStart {
    pub fn is_default(&self) -> bool {
        *self == SectionStart::default()
    }
}

/// A picture placed at a position inside a table cell, header, footer, note or text box: the paragraph it is
/// anchored to, the picture, where it is and how text wraps around it, and its visible part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchoredPicture {
    pub anchor: u64,
    pub image: Image,
    #[serde(default)]
    pub position: Anchor,
    #[serde(default, skip_serializing_if = "Crop::is_empty")]
    pub crop: Crop,
}

/// A linear gradient fill: from the shape's `fill` colour to `to`, along `angle` degrees (0 runs left to right,
/// 90 top to bottom).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Gradient {
    pub to: u32,
    pub angle: i32,
}

/// The dash pattern of a shape's outline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineDash {
    #[default]
    Solid,
    Dot,
    Dash,
    DashDot,
    LongDash,
    LongDashDot,
    LongDashDotDot,
}

/// The end of a line: none or an arrowhead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Arrowhead {
    #[default]
    None,
    /// A filled triangle.
    Triangle,
    /// A filled, notched (stealth) arrowhead.
    Stealth,
    /// An open arrowhead (two strokes).
    Open,
    Diamond,
    Oval,
}

/// The number format of a Word field's `\* format` switch: `Arabic`, `roman`/`ROMAN`, `alphabetic`/`ALPHABETIC`
/// (an upper-case first letter selects upper-case numerals and letters, as Word reads `Roman`). `Some(None)`: no
/// format switch (`\* MERGEFORMAT` and `\* CHARFORMAT` only keep the result's formatting). None: a switch DOC42
/// does not apply (another format such as `Ordinal`, a picture `\#` or another switch).
pub(crate) fn field_number_switch(instruction: &str) -> Option<Option<PageNumberFormat>> {
    let mut words = instruction.split_whitespace().skip(1);
    let mut format = None;
    while let Some(switch) = words.next() {
        if switch != "\\*" {
            return None;
        }
        let value = words.next()?;
        let upper = value.chars().next().is_some_and(char::is_uppercase);
        match value.to_ascii_lowercase().as_str() {
            "mergeformat" | "charformat" => {}
            "arabic" => format = Some(PageNumberFormat::Decimal),
            "roman" => format = Some(if upper { PageNumberFormat::UpperRoman } else { PageNumberFormat::LowerRoman }),
            "alphabetic" => format = Some(if upper { PageNumberFormat::UpperLetter } else { PageNumberFormat::LowerLetter }),
            _ => return None,
        }
    }
    Some(format)
}

/// A page field's instruction: whether it counts pages (NUMPAGES) or is the page number (PAGE), and the
/// format its switch gives it. None for other fields and for switches DOC42 does not apply.
pub(crate) fn page_field_instruction(instruction: &str) -> Option<(bool, Option<PageNumberFormat>)> {
    let count = match instruction.split_whitespace().next()?.to_ascii_uppercase().as_str() {
        "PAGE" => false,
        "NUMPAGES" => true,
        _ => return None,
    };
    Some((count, field_number_switch(instruction)?))
}

/// The `\* format` switch Word writes for a number format.
pub(crate) fn number_switch(format: PageNumberFormat) -> &'static str {
    match format {
        PageNumberFormat::Decimal => "Arabic",
        PageNumberFormat::LowerRoman => "roman",
        PageNumberFormat::UpperRoman => "ROMAN",
        PageNumberFormat::LowerLetter => "alphabetic",
        PageNumberFormat::UpperLetter => "ALPHABETIC",
    }
}

/// The instruction of a page field as Word writes it, with the field's own number format.
pub(crate) fn page_instruction(count: bool, format: Option<PageNumberFormat>) -> String {
    let word = if count { "NUMPAGES" } else { "PAGE" };
    match format {
        Some(f) => format!("{word} \\* {} \\* MERGEFORMAT", number_switch(f)),
        None => word.to_owned(),
    }
}

/// Readers give a page field with a format switch as `FieldKind::Custom` with its instruction; this makes it a
/// page-number or page-count field with its format in [`LayoutExtras::field_formats`].
pub(crate) fn settle_page_fields(state: &mut State) {
    for field in &mut state.fields {
        let FieldKind::Custom(instruction) = &field.kind else { continue };
        let Some((count, format)) = page_field_instruction(instruction) else { continue };
        field.kind = if count { FieldKind::PageCount } else { FieldKind::PageNumber };
        if let Some(format) = format {
            state.layout.field_formats.insert(field.id, format);
        }
    }
}

/// The number format of field `field` of `state` (None: the section's format for page numbers, decimal for counts).
pub(crate) fn field_format(state: &State, field: &super::Field) -> Option<PageNumberFormat> {
    match &field.kind {
        FieldKind::PageNumber | FieldKind::PageCount => state.layout.field_formats.get(&field.id).copied(),
        FieldKind::Custom(instruction) => page_field_instruction(instruction).and_then(|(_, f)| f),
        _ => None,
    }
}

/// `state` with its page fields that have a format of their own given as `FieldKind::Custom` with their Word
/// instruction (`PAGE \* roman \* MERGEFORMAT`), for writers that write instructions; the inverse of
/// [`settle_page_fields`].
pub(crate) fn unsettle_page_fields(state: &State) -> State {
    let mut out = state.clone();
    for field in &mut out.fields {
        let count = match field.kind {
            FieldKind::PageNumber => false,
            FieldKind::PageCount => true,
            _ => continue,
        };
        if let Some(format) = state.layout.field_formats.get(&field.id) {
            field.kind = FieldKind::Custom(page_instruction(count, Some(*format)));
        }
    }
    out.layout.field_formats.clear();
    out
}

/// The run property that raises or lowers text (OpenDocument's `style:text-position`, kept in
/// [`TextStyle::odt_extra`]): RTF's `\super`/`\sub` and Word's `w:vertAlign` are read into it and written from it.
pub(crate) const TEXT_POSITION: &str = "style:text-position";

/// Whether a run is raised (1), lowered (-1) or on the baseline (0) by its text position.
pub(crate) fn vertical_position(style: &TextStyle) -> i8 {
    let Some(value) = style.odt_extra.get(TEXT_POSITION) else { return 0 };
    match value.split_whitespace().next() {
        Some("super") => 1,
        Some("sub") => -1,
        Some(v) => v.strip_suffix('%').and_then(|n| n.trim().parse::<f64>().ok()).map_or(0, |n| if n > 0.0 { 1 } else if n < 0.0 { -1 } else { 0 }),
        None => 0,
    }
}

/// Whether the only OpenDocument property of a run is its text position (which Word and RTF can hold).
pub(crate) fn only_text_position(style: &TextStyle) -> bool {
    style.odt_extra.keys().all(|k| k == TEXT_POSITION)
}

/// Raises (1), lowers (-1) or resets (0) a run as superscript or subscript text.
pub(crate) fn set_vertical_position(style: &mut TextStyle, position: i8) {
    match position {
        0 => {
            style.odt_extra.remove(TEXT_POSITION);
        }
        p => {
            style.odt_extra.insert(TEXT_POSITION.into(), if p > 0 { "super 58%".into() } else { "sub 58%".into() });
        }
    }
}
