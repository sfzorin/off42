//! Drawing primitives for LBL42's window. The working surface under the host's tool strip (canvas, data table and
//! inspector) is one portable `CanvasScene`, so the Win32 and egui hosts show the same thing; every clickable part
//! is also a `Region`, which is how pointer events find what was clicked.
use label42::design::{Align, Mode, Target};
use suite42_app::{Point, SceneFont, SceneItem, TextAlign};

pub type Rgb = [u8; 3];
/// x, y, width, height in scene units.
pub type R = [f64; 4];

pub const WIDTH: f64 = 1240.0;
pub const HEIGHT: f64 = 800.0;

pub const BG: Rgb = [0xf8, 0xf9, 0xfb];
pub const SURFACE: Rgb = [0xff, 0xff, 0xff];
pub const LINE: Rgb = [0xe1, 0xe3, 0xe6];
pub const TEXT: Rgb = [0x1f, 0x1f, 0x1f];
pub const MUTED: Rgb = [0x5b, 0x5f, 0x66];
/// LBL42's suite colour (coral), the same as `win42::chrome::accent("LBL42")`.
pub const ACCENT: Rgb = [0xf2, 0x60, 0x3a];
pub const ACCENT_SOFT: Rgb = [0xfc, 0xdf, 0xd8];
pub const ACCENT_INK: Rgb = [0x7a, 0x22, 0x0c];
pub const ERROR: Rgb = [0xb3, 0x26, 0x1e];
pub const ERROR_SOFT: Rgb = [0xfb, 0xe4, 0xe2];
pub const DESK: Rgb = [0xee, 0xf0, 0xf3];
pub const SELECT: Rgb = [0x1a, 0x73, 0xe8];

/// What the canvas shows: one label large for editing, or the whole sheet (or roll) as it prints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Label,
    Sheet,
}

/// What a click on a region does.
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Command(u16),
    View(View),
    Mode(Mode),
    Target(Target),
    /// The row number in the data table: selects the row (the label shows it).
    Row(usize),
    /// A table cell: `None` is the column header (rename), `Some(row)` a value.
    Cell(Option<usize>, usize),
    TableScroll(i32),
    DeleteRow(usize),
    /// Places already used on a started sheet, one more or one fewer.
    Skip(i32),
    Chip(String),
    Place(usize),
    Page(i32),
    Element(usize),
    /// An element's box on the big label preview: selects it and starts a drag.
    ElementBox(usize),
    Printer(&'static str),
    Gap(f64),
    Calibrate(f64, f64),
    Nudge(f64, f64),
    Grow(f64),
    Bold,
    Align(Align),
    Colour(&'static str),
    Problem(usize),
}

#[derive(Clone, Debug)]
pub struct Region {
    pub rect: R,
    pub hit: Hit,
    /// The part's name; tests check that every clickable part has one.
    #[cfg_attr(not(test), allow(dead_code))]
    pub label: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Normal,
    Selected,
    Quiet,
}

pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn from_png(bytes: &[u8]) -> Result<Self, String> {
        let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).map_err(|e| e.to_string())?.to_rgba8();
        Ok(Self { width: image.width(), height: image.height(), rgba: image.into_raw() })
    }
}

pub struct Canvas {
    pub items: Vec<SceneItem>,
    pub regions: Vec<Region>,
    /// Regions only (pointer events): skip building scene items and copying pictures.
    pub draw: bool,
}

pub fn font(size: f64, bold: bool) -> SceneFont {
    SceneFont { family: "Segoe UI".into(), points: size, bold, italic: false, underline: false }
}

impl Canvas {
    pub fn new(draw: bool) -> Self {
        let mut c = Self { items: vec![], regions: vec![], draw };
        // The first full-size rectangle at the origin is the scene's size for hosts that fit scenes.
        c.rect([0.0, 0.0, WIDTH, HEIGHT], BG, BG);
        c
    }

    pub fn rect(&mut self, r: R, fill: Rgb, stroke: Rgb) {
        if self.draw {
            self.items.push(SceneItem::Rect { x: r[0], y: r[1], width: r[2], height: r[3], fill, stroke });
        }
    }

    pub fn outline(&mut self, r: R, color: Rgb, width: f64) {
        if !self.draw {
            return;
        }
        // Concentric outlines make a thicker line on hosts that draw paths one pixel wide.
        let mut inset = 0.0;
        while inset < width.max(1.0) - 0.01 {
            let (x, y, w, h) = (r[0] + inset, r[1] + inset, r[2] - 2.0 * inset, r[3] - 2.0 * inset);
            self.items.push(SceneItem::Path {
                points: vec![Point { x, y }, Point { x: x + w, y }, Point { x: x + w, y: y + h }, Point { x, y: y + h }],
                color,
                closed: true,
            });
            inset += 1.0;
        }
    }

    pub fn line(&mut self, a: (f64, f64), b: (f64, f64), color: Rgb) {
        if self.draw {
            self.items.push(SceneItem::Path { points: vec![Point { x: a.0, y: a.1 }, Point { x: b.0, y: b.1 }], color, closed: false });
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, r: R, text: &str, size: f64, bold: bool, color: Rgb, align: TextAlign, wrap: bool) {
        if self.draw && !text.is_empty() {
            self.items.push(SceneItem::TextBox {
                x: r[0],
                y: r[1],
                width: r[2],
                height: r[3],
                text: text.into(),
                color,
                font: font(size, bold),
                align,
                wrap,
            });
        }
    }

    /// One line of text centred vertically in `r`.
    pub fn label(&mut self, r: R, text: &str, size: f64, bold: bool, color: Rgb, align: TextAlign) {
        let line = size * 1.35;
        self.text([r[0], r[1] + ((r[3] - line) / 2.0).max(0.0), r[2], line], text, size, bold, color, align, false);
    }

    pub fn picture(&mut self, r: R, picture: &Picture) {
        if self.draw && picture.width > 0 && picture.height > 0 {
            self.items.push(SceneItem::ImageScaled {
                x: r[0],
                y: r[1],
                width: r[2],
                height: r[3],
                pixel_width: picture.width,
                pixel_height: picture.height,
                rgba: picture.rgba.clone(),
            });
        }
    }

    pub fn hit(&mut self, r: R, hit: Hit, label: &str) {
        self.regions.push(Region { rect: r, hit, label: label.into() });
    }

    pub fn button(&mut self, r: R, label: &str, hit: Hit, style: Style) {
        self.button_as(r, label, label, hit, style);
    }

    /// A button that shows `shown` (a symbol) and is named `name` for pointer hints and accessibility.
    pub fn button_as(&mut self, r: R, shown: &str, name: &str, hit: Hit, style: Style) {
        let (fill, stroke, ink) = match style {
            Style::Normal => (SURFACE, [0xc7, 0xcc, 0xd4], TEXT),
            Style::Selected => (ACCENT_SOFT, ACCENT, ACCENT_INK),
            Style::Quiet => (BG, BG, ACCENT_INK),
        };
        self.rect(r, fill, stroke);
        self.label([r[0] + 4.0, r[1], r[2] - 8.0, r[3]], shown, 12.0, style != Style::Quiet, ink, TextAlign::Center);
        self.hit(r, hit, name);
    }

    /// The region under `p`, topmost (last drawn) first.
    pub fn find(regions: &[Region], p: Point) -> Option<&Region> {
        regions.iter().rev().find(|r| p.x >= r.rect[0] && p.x <= r.rect[0] + r.rect[2] && p.y >= r.rect[1] && p.y <= r.rect[1] + r.rect[3])
    }
}

/// A picture `pw`×`ph` fitted and centred in `r`.
pub fn fit(r: R, pw: f64, ph: f64) -> R {
    if pw <= 0.0 || ph <= 0.0 {
        return r;
    }
    let s = (r[2] / pw).min(r[3] / ph);
    let (w, h) = (pw * s, ph * s);
    [r[0] + (r[2] - w) / 2.0, r[1] + (r[3] - h) / 2.0, w, h]
}

/// Millimetres for people: "70", "37.03", "0.5".
pub fn mm(v: f64) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}
