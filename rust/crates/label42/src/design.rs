//! The LBL42 label document: one label design, the table it is filled from, and how it is printed.
//!
//! Geometry is in millimetres with the origin at the label's top-left corner. Text and code contents are templates:
//! `{Column}` takes the cell of the current row, `{serial}` the row's serial number, `{{` and `}}` are literal braces.
//! Cells are kept as the text the user saw (XLS42 sends displayed values), so `000742` stays `000742`.
use serde::{Deserialize, Serialize};

use crate::{Format, Shape};

pub const VERSION: u32 = 2;
pub const MAX_ELEMENTS: usize = 500;
pub const MAX_ROWS: usize = 5000;
pub const MAX_COLUMNS: usize = 200;
pub const MAX_CELL: usize = 4096;
pub const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_PATH: usize = 64 * 1024;
const MAX_LABELS_PER_SHEET: usize = crate::MAX_LABELS;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelDocument {
    #[serde(default = "version")]
    pub version: u32,
    pub label: LabelSize,
    #[serde(default)]
    pub elements: Vec<Element>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<DataTable>,
    #[serde(default)]
    pub batch: Batch,
    #[serde(default)]
    pub output: Output,
}

fn version() -> u32 {
    VERSION
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelSize {
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub shape: Shape,
    /// Corner radius of a rectangular label (drawn as the outline in previews only).
    #[serde(default)]
    pub corner_radius: f64,
    /// Bleed in mm (0–3): artwork may run this far past the edge, so a slightly shifted die cut leaves no white rim.
    /// Sheet outputs print it into the gaps between stickers; roll printers and previews cut at the edge.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bleed: f64,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    /// Stable id within the document (problems and the editor refer to it).
    pub id: String,
    /// Name shown in the layer list ("Article code").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Degrees clockwise around the box centre (any angle; −360…360).
    #[serde(default)]
    pub rotation: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Elements with the same group id move, resize and select together in the editor.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    /// Id of a shape element whose outline clips this element (a photo inside a scalloped badge).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub clip: String,
    /// Colours, line and transparency. Absent fields keep each kind's classic look (black text, thin black lines).
    #[serde(default, skip_serializing_if = "Style::is_plain")]
    pub style: Style,
    #[serde(flatten)]
    pub kind: Kind,
}

impl Element {
    /// An element with no rotation, style, group or clip.
    pub fn new(id: impl Into<String>, x: f64, y: f64, width: f64, height: f64, kind: Kind) -> Self {
        Self {
            id: id.into(),
            name: String::new(),
            x,
            y,
            width,
            height,
            rotation: 0.0,
            locked: false,
            hidden: false,
            group: String::new(),
            clip: String::new(),
            style: Style::default(),
            kind,
        }
    }
}

// ---------------------------------------------------------------- graphics

/// "#rrggbb".
pub type Color = String;

/// Parses "#rrggbb" or "#rgb".
pub fn parse_color(c: &str) -> Option<[u8; 3]> {
    let hex = c.strip_prefix('#')?;
    let digits: Vec<u8> = hex.chars().map(|ch| ch.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    match digits.len() {
        6 => Some([digits[0] * 16 + digits[1], digits[2] * 16 + digits[3], digits[4] * 16 + digits[5]]),
        3 => Some([digits[0] * 17, digits[1] * 17, digits[2] * 17]),
        _ => None,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    /// Inside of shapes, text and codes. `None` keeps the kind's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Brush>,
    /// Outline of shapes; the colour of icons. `None` keeps the kind's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    /// 0 (invisible) … 1; absent is 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
    #[serde(default, skip_serializing_if = "Blend::is_normal")]
    pub blend: Blend,
}

impl Style {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
    pub fn opacity(&self) -> f64 {
        self.opacity.unwrap_or(1.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Blend {
    #[default]
    Normal,
    /// Colours darken what lies below, like ink overprinting (stamps, riso).
    Multiply,
}

impl Blend {
    fn is_normal(&self) -> bool {
        *self == Blend::Normal
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Brush {
    /// Explicitly empty (a shape with only an outline).
    None,
    Solid { color: Color },
    /// Colours along a direction: `angle` 0 runs left → right, 90 top → bottom.
    Linear {
        stops: Vec<Stop>,
        #[serde(default)]
        angle: f64,
    },
    /// Colours from the centre outwards.
    Radial { stops: Vec<Stop> },
    /// A repeating print: dots, stripes, grid, checks or waves in `color` over `background`.
    Pattern {
        pattern: Pattern,
        color: Color,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        background: Option<Color>,
        /// Repeat distance in mm (0.8–20).
        #[serde(default = "pattern_size")]
        size: f64,
        #[serde(default)]
        angle: f64,
    },
}

fn pattern_size() -> f64 {
    3.0
}

impl Brush {
    pub fn solid(color: &str) -> Self {
        Brush::Solid { color: color.into() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    /// 0 … 1 along the gradient.
    pub offset: f64,
    pub color: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pattern {
    Dots,
    Stripes,
    Grid,
    Checks,
    Waves,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stroke {
    #[serde(default = "black")]
    pub color: Color,
    /// Line width in mm; 0 draws no outline.
    #[serde(default = "stroke")]
    pub width: f64,
    /// Dash and gap lengths in mm ([2, 1] dashes; [0, 1] with `round` dots); empty is a solid line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dash: Vec<f64>,
    /// Round line ends and joins (dotted lines, soft hand-drawn looks).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub round: bool,
    /// A second line this many mm inside the first (a double frame); 0 is a single line.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub double: f64,
}

fn black() -> Color {
    "#000000".into()
}

impl Default for Stroke {
    fn default() -> Self {
        Self { color: black(), width: stroke(), dash: vec![], round: false, double: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Kind {
    Text(Text),
    Code(Code),
    /// A picture embedded in the document (PNG, JPEG or SVG, base64).
    Image(Image),
    /// A product mark from the shared catalogue (`symbols()`), by id.
    Mark { symbol: String },
    /// From the box's top-left to its bottom-right corner (a horizontal line has height 0).
    Line {
        #[serde(default = "stroke")]
        stroke: f64,
    },
    Rect {
        #[serde(default = "stroke")]
        stroke: f64,
        #[serde(default)]
        fill: bool,
        #[serde(default)]
        radius: f64,
    },
    Ellipse {
        #[serde(default = "stroke")]
        stroke: f64,
        #[serde(default)]
        fill: bool,
    },
    /// A regular polygon with `sides` corners (3–12), point up, filling the box.
    Polygon {
        #[serde(default = "six")]
        sides: u8,
    },
    /// A star with `points` (3–40) and inner radius `inner` (0.1–0.95 of the outer); many short points make a
    /// sunburst seal.
    Star {
        #[serde(default = "five")]
        points: u8,
        #[serde(default = "half")]
        inner: f64,
    },
    /// An oval with a wavy (scalloped) edge of `bumps` (6–60) bumps `depth` (0.02–0.3 of the radius) deep.
    Scallop {
        #[serde(default = "twenty")]
        bumps: u8,
        #[serde(default = "tenth")]
        depth: f64,
    },
    /// A luggage tag: left corners cut off by `notch` mm, with a round hole of `hole` mm (0 for none).
    Tag {
        #[serde(default = "four")]
        notch: f64,
        #[serde(default)]
        hole: f64,
    },
    /// A free shape drawn with the pen: SVG path data in a `view` [width, height] space stretched to the box.
    Path { d: String, view: [f64; 2] },
    /// A pictogram from the icon library (`icons()`), drawn as lines in the stroke colour.
    Icon {
        icon: String,
        /// Line weight on the icon's 24-unit grid (Lucide uses 2).
        #[serde(default = "two")]
        weight: f64,
    },
}

fn six() -> u8 {
    6
}
fn five() -> u8 {
    5
}
fn twenty() -> u8 {
    20
}
fn half() -> f64 {
    0.5
}
fn tenth() -> f64 {
    0.1
}
fn four() -> f64 {
    4.0
}
fn two() -> f64 {
    2.0
}

impl Kind {
    /// Shapes whose outline can clip other elements.
    pub fn is_shape(&self) -> bool {
        matches!(
            self,
            Kind::Rect { .. } | Kind::Ellipse { .. } | Kind::Polygon { .. } | Kind::Star { .. } | Kind::Scallop { .. } | Kind::Tag { .. } | Kind::Path { .. }
        )
    }
}

fn stroke() -> f64 {
    0.3
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Text {
    pub content: String,
    /// Font size in points; the text shrinks down to `min_size` when it does not fit.
    #[serde(default = "text_size")]
    pub size: f64,
    #[serde(default = "min_size")]
    pub min_size: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default)]
    pub align: Align,
    #[serde(default)]
    pub valign: VAlign,
    /// Break long lines at spaces to fit the box width.
    #[serde(default = "yes")]
    pub wrap: bool,
    /// Font id from `fonts()`; empty is Noto Sans.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub font: String,
    /// Extra space between letters in thousandths of an em (−100…800).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tracking: f64,
    /// Line distance in ems (0.7–3); absent is 1.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    /// Show the text in capitals.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub caps: bool,
    /// Text along a circle of this radius in mm: positive arches up (over a jar lid), negative curves down; 0 is
    /// straight. Curved text is one line.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub arc: f64,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            content: String::new(),
            size: text_size(),
            min_size: min_size(),
            bold: false,
            align: Align::Left,
            valign: VAlign::Top,
            wrap: true,
            font: String::new(),
            tracking: 0.0,
            line_height: None,
            caps: false,
            arc: 0.0,
        }
    }
}

fn text_size() -> f64 {
    10.0
}
fn min_size() -> f64 {
    6.0
}
fn yes() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Code {
    pub format: Format,
    pub content: String,
    /// Human-readable text under linear codes (EAN/UPC/GS1 always show it unless turned off).
    #[serde(default = "yes")]
    pub caption: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    /// "image/png", "image/jpeg" or "image/svg+xml".
    pub mime: String,
    /// Base64 of the file bytes.
    pub data: String,
}

/// The table rows fill labels from. Headers are the column names templates use.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataTable {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Row numbers in the source (spreadsheet rows or CSV lines), shown in problems; 1-based.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub row_numbers: Vec<usize>,
    /// Where the rows came from ("Parts.xlsx — Sheet1!A1:D40").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

/// How the sheet is filled: the three choices the window offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// One design, repeated: `copies` labels, or every free place of one sheet when `fill_sheet` is set.
    #[default]
    Same,
    /// One label per table row (× copies or the copies column).
    List,
    /// `count` labels numbered with `{serial}`.
    Numbered,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    #[serde(default)]
    pub mode: Mode,
    /// Same: fill the free places of the first sheet (or one roll label) instead of `copies`.
    #[serde(default = "yes")]
    pub fill_sheet: bool,
    /// Copies of each label (Same without `fill_sheet`; List when no copies column is set).
    #[serde(default = "one")]
    pub copies: u32,
    /// Column with the number of copies per row ("Quantity").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies_column: Option<String>,
    /// Rows to print, 1-based in table order, e.g. "1-5, 8"; empty for all.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rows: String,
    /// Numbered: how many labels.
    #[serde(default = "ten")]
    pub count: u32,
    #[serde(default)]
    pub serial: Serial,
}

impl Default for Batch {
    fn default() -> Self {
        Self {
            mode: Mode::Same,
            fill_sheet: true,
            copies: 1,
            copies_column: None,
            rows: String::new(),
            count: 10,
            serial: Serial::default(),
        }
    }
}

fn one() -> u32 {
    1
}
fn ten() -> u32 {
    10
}

/// `{serial}`: prefix + (start + index × step), zero-padded, + suffix. In List mode copies of one row share its
/// number unless `per_copy` is set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Serial {
    #[serde(default)]
    pub prefix: String,
    #[serde(default = "one_u64")]
    pub start: u64,
    #[serde(default = "one_u64")]
    pub step: u64,
    #[serde(default)]
    pub digits: u8,
    #[serde(default)]
    pub suffix: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub per_copy: bool,
}

impl Default for Serial {
    fn default() -> Self {
        Self { prefix: String::new(), start: 1, step: 1, digits: 0, suffix: String::new(), per_copy: false }
    }
}

fn one_u64() -> u64 {
    1
}

impl Serial {
    pub fn value(&self, index: u64) -> Result<String, String> {
        let n = index
            .checked_mul(self.step)
            .and_then(|v| v.checked_add(self.start))
            .ok_or("The serial number range is too large.")?;
        Ok(format!("{}{:0width$}{}", self.prefix, n, self.suffix, width = usize::from(self.digits.min(32))))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    #[serde(default)]
    pub target: Target,
    /// Sheet stock id from the catalogue, or "custom" (a sheet computed from the label size and `custom` gaps).
    #[serde(default = "default_stock")]
    pub stock: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<CustomSheet>,
    /// Places on the first sheet that are already used (peeled off), 0-based row by row. They are skipped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used: Vec<usize>,
    #[serde(default)]
    pub calibration: Calibration,
    /// Roll printer profile id (`printers()`).
    #[serde(default = "default_printer")]
    pub printer: String,
    /// Gap between labels on the roll in mm; 0 is continuous media.
    #[serde(default = "default_roll_gap")]
    pub roll_gap: f64,
    /// Brother DK media ("DK-22205", "62x29", "62x100") for Brother QL printers.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub media: String,
    /// Label printers print black dots only: shade colours and gradients with a dot pattern instead of a
    /// light/dark cut-off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dither: bool,
    /// Roll printers: print darkness in the printer's own scale (see `Printer::darkness_max`); the printer's
    /// setting when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub darkness: Option<u8>,
    /// Roll printers with a cutter: cut after each label.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

impl Default for Output {
    fn default() -> Self {
        Self {
            target: Target::Sheet,
            stock: default_stock(),
            custom: None,
            used: vec![],
            calibration: Calibration::default(),
            printer: default_printer(),
            roll_gap: default_roll_gap(),
            media: String::new(),
            dither: false,
            darkness: None,
            cut: false,
        }
    }
}

fn default_stock() -> String {
    "custom".into()
}
fn default_printer() -> String {
    "zebra-zd421-203".into()
}
fn default_roll_gap() -> f64 {
    3.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    /// A4 sheets of labels (PDF or system printing).
    #[default]
    Sheet,
    /// A roll in a label printer (one label per page, or a printer command file).
    Roll,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomSheet {
    #[serde(default)]
    pub gap_x: f64,
    #[serde(default)]
    pub gap_y: f64,
}

/// Printer correction for A4 sheets: shift in mm and scale (1.0 = none), measured with the calibration sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Calibration {
    #[serde(default)]
    pub offset_x: f64,
    #[serde(default)]
    pub offset_y: f64,
    #[serde(default = "unit")]
    pub scale_x: f64,
    #[serde(default = "unit")]
    pub scale_y: f64,
}

impl Default for Calibration {
    fn default() -> Self {
        Self { offset_x: 0.0, offset_y: 0.0, scale_x: 1.0, scale_y: 1.0 }
    }
}

fn unit() -> f64 {
    1.0
}

impl LabelDocument {
    pub fn new(width: f64, height: f64) -> Self {
        Self {
            version: VERSION,
            label: LabelSize { width, height, shape: Shape::Rectangle, corner_radius: 0.0, bleed: 0.0 },
            elements: vec![],
            data: None,
            batch: Batch::default(),
            output: Output::default(),
        }
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let doc: Self = serde_json::from_str(json).map_err(|e| format!("This is not an LBL42 label: {e}"))?;
        doc.validate()?;
        Ok(doc)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("documents serialize")
    }

    /// Limits that keep every output bounded; content problems (a value that does not fit) are batch problems.
    pub fn validate(&self) -> Result<(), String> {
        if self.version > VERSION {
            return Err("This label was made by a newer LBL42.".into());
        }
        let l = &self.label;
        if !(5.0..=500.0).contains(&l.width) || !(5.0..=500.0).contains(&l.height) || !l.corner_radius.is_finite() {
            return Err("The label size must be between 5 and 500 mm.".into());
        }
        if self.elements.len() > MAX_ELEMENTS {
            return Err(format!("A label can have at most {MAX_ELEMENTS} elements."));
        }
        let mut ids = std::collections::HashSet::new();
        for e in &self.elements {
            if !ids.insert(e.id.as_str()) || e.id.is_empty() || e.id.len() > 64 {
                return Err("Every element needs its own id.".into());
            }
            let values = [e.x, e.y, e.width, e.height];
            if values.iter().any(|v| !v.is_finite() || v.abs() > 1000.0) || e.width < 0.0 || e.height < 0.0 {
                return Err(format!("Element {} has an invalid position or size.", e.id));
            }
            if !e.rotation.is_finite() || e.rotation.abs() > 360.0 {
                return Err(format!("Element {} has an invalid rotation.", e.id));
            }
            if e.group.len() > 64 {
                return Err(format!("Element {} has an invalid group.", e.id));
            }
            validate_style(&e.style).map_err(|m| format!("Element {}: {m}", e.id))?;
            match &e.kind {
                Kind::Text(t) => {
                    if !(1.0..=400.0).contains(&t.size) || !(1.0..=400.0).contains(&t.min_size) || t.content.len() > MAX_CELL {
                        return Err(format!("Text {} has an invalid size or is too long.", e.id));
                    }
                    if !t.font.is_empty() && crate::fonts::find(&t.font).is_none() {
                        return Err(format!("Text {} uses the font “{}”, which LBL42 does not have.", e.id, t.font));
                    }
                    if !(-100.0..=800.0).contains(&t.tracking) || t.line_height.is_some_and(|l| !(0.7..=3.0).contains(&l)) {
                        return Err(format!("Text {} has invalid letter or line spacing.", e.id));
                    }
                    if !t.arc.is_finite() || (t.arc != 0.0 && !(3.0..=2000.0).contains(&t.arc.abs())) {
                        return Err(format!("Curved text {} needs a radius of 3–2000 mm.", e.id));
                    }
                }
                Kind::Code(c) => {
                    if c.content.len() > MAX_CELL {
                        return Err(format!("Code {} is too long.", e.id));
                    }
                }
                Kind::Image(i) => {
                    if i.data.len() > MAX_IMAGE_BYTES * 4 / 3 + 4
                        || !matches!(i.mime.as_str(), "image/png" | "image/jpeg" | "image/svg+xml")
                    {
                        return Err(format!("Picture {} must be a PNG, JPEG or SVG up to 8 MB.", e.id));
                    }
                }
                Kind::Mark { symbol } => {
                    if !crate::symbols().iter().any(|s| s.id == symbol) {
                        return Err(format!("Mark {symbol} is not in the catalogue."));
                    }
                }
                Kind::Line { stroke } | Kind::Rect { stroke, .. } | Kind::Ellipse { stroke, .. } => {
                    if !stroke.is_finite() || !(0.0..=20.0).contains(stroke) {
                        return Err(format!("Element {} has an invalid line width.", e.id));
                    }
                    if let Kind::Rect { radius, .. } = &e.kind {
                        if !radius.is_finite() || !(0.0..=500.0).contains(radius) {
                            return Err(format!("Element {} has an invalid corner radius.", e.id));
                        }
                    }
                }
                Kind::Polygon { sides } => {
                    if !(3..=12).contains(sides) {
                        return Err(format!("Polygon {} needs 3–12 sides.", e.id));
                    }
                }
                Kind::Star { points, inner } => {
                    if !(3..=40).contains(points) || !(0.1..=0.95).contains(inner) {
                        return Err(format!("Star {} needs 3–40 points and an inner size of 10–95 %.", e.id));
                    }
                }
                Kind::Scallop { bumps, depth } => {
                    if !(6..=60).contains(bumps) || !(0.02..=0.3).contains(depth) {
                        return Err(format!("Wavy shape {} needs 6–60 waves of 2–30 % depth.", e.id));
                    }
                }
                Kind::Tag { notch, hole } => {
                    if !notch.is_finite() || !hole.is_finite() || *notch < 0.0 || *hole < 0.0 || *notch > e.width.min(e.height) / 2.0 + 1e-9
                        || *hole > e.height
                    {
                        return Err(format!("Tag {} has an invalid notch or hole.", e.id));
                    }
                }
                Kind::Path { d, view } => {
                    if d.len() > MAX_PATH || !view.iter().all(|v| v.is_finite() && *v > 0.0 && *v < 100_000.0) {
                        return Err(format!("Shape {} is too complex or has no size.", e.id));
                    }
                    crate::geometry::parse_path(d).map_err(|m| format!("Shape {}: {m}", e.id))?;
                }
                Kind::Icon { icon, weight } => {
                    if crate::icons::find(icon).is_none() {
                        return Err(format!("The icon “{icon}” is not in the library."));
                    }
                    if !(0.25..=6.0).contains(weight) {
                        return Err(format!("Icon {} has an invalid line weight.", e.id));
                    }
                }
            }
        }
        for e in &self.elements {
            if e.clip.is_empty() {
                continue;
            }
            let target = self.elements.iter().find(|t| t.id == e.clip);
            if e.clip == e.id || !target.is_some_and(|t| t.kind.is_shape()) {
                return Err(format!("Element {} can only be clipped by another shape.", e.id));
            }
        }
        if !(0.0..=3.0).contains(&l.bleed) {
            return Err("The bleed must be 0–3 mm.".into());
        }
        if let Some(data) = &self.data {
            if data.headers.len() > MAX_COLUMNS || data.rows.len() > MAX_ROWS {
                return Err(format!("Use at most {MAX_ROWS} rows and {MAX_COLUMNS} columns."));
            }
            if data.rows.iter().flatten().chain(&data.headers).any(|c| c.len() > MAX_CELL) {
                return Err("A table cell is longer than 4096 bytes.".into());
            }
            if !data.row_numbers.is_empty() && data.row_numbers.len() != data.rows.len() {
                return Err("Row numbers do not match the rows.".into());
            }
        }
        if !(1..=1000).contains(&self.batch.copies) {
            return Err("Choose 1–1000 copies.".into());
        }
        let c = &self.output.calibration;
        if !(-10.0..=10.0).contains(&c.offset_x)
            || !(-10.0..=10.0).contains(&c.offset_y)
            || !(0.9..=1.1).contains(&c.scale_x)
            || !(0.9..=1.1).contains(&c.scale_y)
        {
            return Err("Printer correction is limited to ±10 mm and ±10 %.".into());
        }
        if !(0.0..=50.0).contains(&self.output.roll_gap) {
            return Err("The roll gap must be 0–50 mm.".into());
        }
        if !(1..=MAX_ROWS as u32).contains(&self.batch.count) {
            return Err(format!("Number 1–{MAX_ROWS} labels."));
        }
        if self.output.used.len() > MAX_LABELS_PER_SHEET || self.output.used.iter().any(|u| *u >= MAX_LABELS_PER_SHEET) {
            return Err("Used places do not match the sheet.".into());
        }
        Ok(())
    }

    /// Columns the design uses, in order of first use.
    pub fn used_columns(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for e in &self.elements {
            let content = match &e.kind {
                Kind::Text(t) => &t.content,
                Kind::Code(c) => &c.content,
                _ => continue,
            };
            for part in parse_template(content) {
                if let Part::Column(name) = part {
                    if !out.contains(&name) {
                        out.push(name);
                    }
                }
            }
        }
        if let Some(c) = &self.batch.copies_column {
            if !out.contains(c) {
                out.push(c.clone());
            }
        }
        out
    }
}

fn validate_style(style: &Style) -> Result<(), String> {
    let color = |c: &str| parse_color(c).map(|_| ()).ok_or_else(|| format!("“{c}” is not a colour (use #rrggbb)."));
    if let Some(fill) = &style.fill {
        match fill {
            Brush::None => {}
            Brush::Solid { color: c } => color(c)?,
            Brush::Linear { stops, angle } => {
                if !angle.is_finite() {
                    return Err("The gradient direction is invalid.".into());
                }
                validate_stops(stops, &color)?
            }
            Brush::Radial { stops } => validate_stops(stops, &color)?,
            Brush::Pattern { color: c, background, size, angle, .. } => {
                color(c)?;
                if let Some(b) = background {
                    color(b)?;
                }
                if !(0.8..=20.0).contains(size) || !angle.is_finite() {
                    return Err("A pattern repeats every 0.8–20 mm.".into());
                }
            }
        }
    }
    if let Some(s) = &style.stroke {
        color(&s.color)?;
        if !(0.0..=20.0).contains(&s.width) || !(0.0..=20.0).contains(&s.double) {
            return Err("The line width must be 0–20 mm.".into());
        }
        if s.dash.len() > 8 || s.dash.iter().any(|d| !(0.0..=50.0).contains(d)) || (!s.dash.is_empty() && s.dash.iter().sum::<f64>() <= 0.0) {
            return Err("Dashes are up to 8 lengths of 0–50 mm.".into());
        }
    }
    if style.opacity.is_some_and(|o| !(0.0..=1.0).contains(&o)) {
        return Err("Transparency must be 0–100 %.".into());
    }
    Ok(())
}

fn validate_stops(stops: &[Stop], color: &dyn Fn(&str) -> Result<(), String>) -> Result<(), String> {
    if !(2..=8).contains(&stops.len()) {
        return Err("A gradient needs 2–8 colours.".into());
    }
    let mut last = 0.0;
    for s in stops {
        color(&s.color)?;
        if !(0.0..=1.0).contains(&s.offset) || s.offset < last {
            return Err("Gradient colours must be placed in order from 0 to 1.".into());
        }
        last = s.offset;
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
pub(crate) enum Part {
    Literal(String),
    Column(String),
    Serial,
}

/// `Lot {Lot} — {serial}` → parts; an unclosed brace is literal text.
pub(crate) fn parse_template(template: &str) -> Vec<Part> {
    let mut parts = vec![];
    let mut literal = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                literal.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                literal.push('}');
            }
            '{' => {
                let rest: String = chars.clone().collect();
                match rest.find('}') {
                    Some(end) if end > 0 && !rest[..end].contains('{') => {
                        if !literal.is_empty() {
                            parts.push(Part::Literal(std::mem::take(&mut literal)));
                        }
                        let name = rest[..end].trim().to_owned();
                        parts.push(if name.eq_ignore_ascii_case("serial") { Part::Serial } else { Part::Column(name) });
                        for _ in 0..=rest[..end].chars().count() {
                            chars.next();
                        }
                    }
                    _ => literal.push('{'),
                }
            }
            _ => literal.push(c),
        }
    }
    if !literal.is_empty() {
        parts.push(Part::Literal(literal));
    }
    parts
}

/// "1-5, 8" → zero-based indices in order (duplicates kept: printing a row twice is allowed).
pub fn parse_rows(spec: &str, count: usize) -> Result<Vec<usize>, String> {
    if spec.trim().is_empty() {
        return Ok((0..count).collect());
    }
    let mut out = vec![];
    for part in spec.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = match part.split_once(['-', '–']) {
            Some((a, b)) => (a.trim(), b.trim()),
            None => (part, part),
        };
        let a: usize = a.parse().map_err(|_| format!("\"{part}\" is not a row or range."))?;
        let b: usize = if b.is_empty() { count } else { b.parse().map_err(|_| format!("\"{part}\" is not a row or range."))? };
        if a == 0 || b == 0 || a > count || b > count {
            return Err(format!("Rows go from 1 to {count}."));
        }
        if a <= b {
            out.extend(a - 1..b);
        } else {
            out.extend((b - 1..a).rev());
        }
        if out.len() > MAX_ROWS {
            return Err(format!("Choose at most {MAX_ROWS} rows."));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_parse_columns_serial_and_literal_braces() {
        assert_eq!(
            parse_template("Lot {Lot} #{serial} {{x}} {open"),
            vec![
                Part::Literal("Lot ".into()),
                Part::Column("Lot".into()),
                Part::Literal(" #".into()),
                Part::Serial,
                Part::Literal(" {x} {open".into()),
            ]
        );
    }

    #[test]
    fn rows_ranges_and_serials() {
        assert_eq!(parse_rows("1-3, 5, 4-3", 6).unwrap(), vec![0, 1, 2, 4, 3, 2]);
        assert!(parse_rows("0", 3).is_err());
        assert_eq!(parse_rows("", 2).unwrap(), vec![0, 1]);
        let s = Serial { prefix: "SN-".into(), start: 7, step: 2, digits: 6, suffix: "/A".into(), per_copy: false };
        assert_eq!(s.value(2).unwrap(), "SN-000011/A");
    }
}
