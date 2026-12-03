//! Showcase designs that adapt to any sticker. A design is a look (colours, fonts, background, frame, ornament)
//! plus content slots (kicker, title, badge, details, art, backup code, corner art). `compose` lays the slots out
//! for a label size in one of three arrangements — art beside the text (strips and wide rectangles), art above the
//! text (squares and tall labels) or text curved around a round sticker — at a detail level from 0 (everything) to
//! 4 (only the essentials). Slots never share space, so text keeps clear of art and of the edge; `variants` keeps
//! the arrangements whose richest level passes the core's checks.
use serde::Serialize;

use crate::design::*;
use crate::{Format, Shape};

const PT: f64 = 25.4 / 72.0;
const LINE: f64 = 1.2;

/// Proportion class of a label: which arrangements suit it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    /// At least 2.4 times wider than tall.
    Strip,
    Rectangle,
    Square,
    /// Round or oval stickers.
    Round,
    Tall,
}

impl Class {
    pub const ALL: [Class; 5] = [Class::Strip, Class::Rectangle, Class::Square, Class::Round, Class::Tall];

    pub fn of(width: f64, height: f64, shape: Shape) -> Class {
        if shape != Shape::Rectangle {
            return Class::Round;
        }
        let a = width / height;
        if a >= 2.4 {
            Class::Strip
        } else if a >= 1.25 {
            Class::Rectangle
        } else if a > 0.8 {
            Class::Square
        } else {
            Class::Tall
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Arrangement {
    /// Art at the left, text beside it; linear codes along the bottom.
    Side,
    /// Art on top, centred text below.
    Stack,
    /// Round stickers: heading curved along the top, details along the bottom, the rest in the middle.
    Ring,
}

impl Arrangement {
    pub fn id(self) -> &'static str {
        match self {
            Arrangement::Side => "side",
            Arrangement::Stack => "stack",
            Arrangement::Ring => "ring",
        }
    }

    /// Arrangements to try for a label, best first.
    pub fn for_label(width: f64, height: f64, shape: Shape) -> &'static [Arrangement] {
        match Class::of(width, height, shape) {
            Class::Round if (width - height).abs() < 0.5 => &[Arrangement::Ring, Arrangement::Stack],
            Class::Round | Class::Tall => &[Arrangement::Stack],
            Class::Strip => &[Arrangement::Side],
            Class::Rectangle => &[Arrangement::Side, Arrangement::Stack],
            Class::Square => &[Arrangement::Stack, Arrangement::Side],
        }
    }
}

pub const LEVELS: u8 = 5;

// ---------------------------------------------------------------- looks

#[derive(Clone, Copy)]
pub(crate) enum Backdrop {
    None,
    Solid(&'static str),
    Linear(&'static [&'static str], f64),
    Radial(&'static [&'static str]),
    /// Pattern, colour, background, repeat (mm), angle.
    Pattern(Pattern, &'static str, &'static str, f64, f64),
}

impl Backdrop {
    fn brush(self) -> Option<Brush> {
        let stops = |colors: &[&str]| -> Vec<Stop> {
            let n = (colors.len() - 1).max(1) as f64;
            colors.iter().enumerate().map(|(i, c)| Stop { offset: i as f64 / n, color: (*c).into() }).collect()
        };
        Some(match self {
            Backdrop::None => return None,
            Backdrop::Solid(c) => Brush::solid(c),
            Backdrop::Linear(colors, angle) => Brush::Linear { stops: stops(colors), angle },
            Backdrop::Radial(colors) => Brush::Radial { stops: stops(colors) },
            Backdrop::Pattern(pattern, color, background, size, angle) => {
                Brush::Pattern { pattern, color: color.into(), background: Some(background.into()), size, angle }
            }
        })
    }

    /// A light background, where codes need no white card behind them.
    fn is_white(self) -> bool {
        match self {
            Backdrop::None => true,
            Backdrop::Solid(c) => parse_color(c).is_some_and(|[r, g, b]| r > 240 && g > 240 && b > 240),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Silhouette {
    /// The background fills the label.
    Label,
    /// A luggage tag with a hole at the left, outlined in the accent colour.
    Tag,
}

#[derive(Clone, Copy)]
pub(crate) enum Frame {
    None,
    /// A line inside the edge: colour, width, dash, double gap.
    Line(&'static str, f64, &'static [f64], f64),
    /// A panel in this colour inside a patterned or coloured border.
    Card(&'static str),
    /// A wavy outline on round and square labels (a dashed line elsewhere): colour, width.
    Scallop(&'static str, f64),
}

#[derive(Clone, Copy)]
pub(crate) enum Ornament {
    None,
    /// A print over the background: pattern, colour, repeat (mm), opacity.
    Texture(Pattern, &'static str, f64, f64),
    /// A coloured bar along the left edge.
    Bar(&'static str),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Badge {
    /// Rounded pill in the accent colour.
    Pill,
    /// A sunburst seal in the accent colour.
    Burst,
    /// An accent outline.
    Outline,
}

#[derive(Clone, Copy)]
pub(crate) struct Look {
    pub backdrop: Backdrop,
    pub silhouette: Silhouette,
    pub frame: Frame,
    pub ornament: Ornament,
    pub ink: &'static str,
    pub soft: &'static str,
    pub accent: &'static str,
    pub on_accent: &'static str,
    /// Icon colour.
    pub art: &'static str,
    /// Icons sit in a disc of this colour.
    pub disc: Option<&'static str>,
    pub title_font: &'static str,
    pub body_font: &'static str,
    pub kicker_font: &'static str,
    pub title_bold: bool,
    pub title_caps: bool,
    /// The kicker is printed on an accent band across the top.
    pub band: bool,
    pub badge: Badge,
}

// ---------------------------------------------------------------- content

#[derive(Clone)]
pub(crate) enum Art {
    Code(Format, String),
    Icon(&'static str),
    Mark(&'static str),
}

/// A slot: the element name (layer list, problem messages) and its content.
pub(crate) type Slot<T> = (String, T);

#[derive(Clone, Default)]
pub(crate) struct Content {
    pub kicker: Option<Slot<String>>,
    pub title: Slot<String>,
    pub badge: Option<Slot<String>>,
    pub detail: Option<Slot<String>>,
    pub art: Option<Slot<Art>>,
    /// A linear code under everything (a reel's backup Code 128).
    pub backup: Option<Slot<(Format, String)>>,
    /// Small art at the end of the last text row (a fragile mark, a Wi-Fi sign).
    pub corner: Option<Slot<Art>>,
    /// Replaces a linear main code from level 3 on, where its bars do not fit (a Data Matrix of the same value).
    pub compact: Option<Slot<Art>>,
}

/// Names of the decorative layers, in the document's language.
#[derive(Clone, Copy)]
pub(crate) struct Names {
    pub background: &'static str,
    pub frame: &'static str,
    pub ornament: &'static str,
    pub band: &'static str,
    pub card: &'static str,
}

impl Names {
    pub fn new(ru: bool) -> Self {
        if ru {
            Names { background: "Фон", frame: "Рамка", ornament: "Узор", band: "Полоса", card: "Подложка" }
        } else {
            Names { background: "Background", frame: "Frame", ornament: "Pattern", band: "Band", card: "Card" }
        }
    }
}

// ---------------------------------------------------------------- layout

#[derive(Clone, Copy, Debug)]
struct R {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl R {
    fn inset(self, d: f64) -> R {
        R { x: self.x + d, y: self.y + d, w: (self.w - 2.0 * d).max(0.0), h: (self.h - 2.0 * d).max(0.0) }
    }
    fn bottom(self) -> f64 {
        self.y + self.h
    }
    fn right(self) -> f64 {
        self.x + self.w
    }
    /// Splits off `h` from the top; the rest starts `gap` below.
    fn top(self, h: f64, gap: f64) -> (R, R) {
        let h = h.min(self.h);
        (R { h, ..self }, R { y: self.y + h + gap, h: (self.h - h - gap).max(0.0), ..self })
    }
    fn bottom_cut(self, h: f64, gap: f64) -> (R, R) {
        let h = h.min(self.h);
        (R { y: self.bottom() - h, h, ..self }, R { h: (self.h - h - gap).max(0.0), ..self })
    }
    fn left_cut(self, w: f64, gap: f64) -> (R, R) {
        let w = w.min(self.w);
        (R { w, ..self }, R { x: self.x + w + gap, w: (self.w - w - gap).max(0.0), ..self })
    }
    fn right_cut(self, w: f64, gap: f64) -> (R, R) {
        let w = w.min(self.w);
        (R { x: self.right() - w, w, ..self }, R { w: (self.w - w - gap).max(0.0), ..self })
    }
    fn centered_square(self, s: f64) -> R {
        R { x: self.x + (self.w - s) / 2.0, y: self.y + (self.h - s) / 2.0, w: s, h: s }
    }
}

struct Out {
    elements: Vec<Element>,
}

impl Out {
    fn add(&mut self, name: &str, r: R, kind: Kind, style: Style) -> &mut Element {
        // Hundredths of a millimetre: what the inspector shows, and exact through JSON.
        let q = |v: f64| (v * 100.0).round() / 100.0;
        let id = format!("e{}", self.elements.len() + 1);
        let mut e = Element::new(id, q(r.x), q(r.y), q(r.w).max(0.01), q(r.h).max(0.01), kind);
        e.name = name.into();
        e.style = style;
        self.elements.push(tidy(e));
        self.elements.last_mut().unwrap()
    }
}

/// Every measure rounded to thousandths, so documents survive a trip through JSON unchanged.
fn tidy(e: Element) -> Element {
    fn walk(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Number(n) if n.is_f64() => {
                let x = (n.as_f64().unwrap() * 1000.0).round() / 1000.0;
                if let Some(r) = serde_json::Number::from_f64(x) {
                    *n = r;
                }
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(walk),
            serde_json::Value::Object(o) => o.values_mut().for_each(walk),
            _ => {}
        }
    }
    let mut v = serde_json::to_value(&e).expect("elements serialize");
    walk(&mut v);
    serde_json::from_value(v).unwrap_or(e)
}

fn fill(brush: Brush) -> Style {
    Style { fill: Some(brush), ..Style::default() }
}

fn color(c: &str) -> Style {
    fill(Brush::solid(c))
}

fn line(c: &str, width: f64, dash: &[f64], double: f64) -> Style {
    Style {
        fill: Some(Brush::None),
        stroke: Some(Stroke { color: c.into(), width, dash: dash.to_vec(), round: !dash.is_empty(), double }),
        ..Style::default()
    }
}

/// Font size (pt) whose lines fill `height` mm.
fn pt(height: f64, lines: f64) -> f64 {
    (height / (lines * LINE * PT)).clamp(3.0, 120.0)
}

struct TextSpec<'a> {
    content: &'a str,
    font: &'a str,
    size: f64,
    min: f64,
    bold: bool,
    caps: bool,
    tracking: f64,
    align: Align,
    valign: VAlign,
    arc: f64,
}

fn text_kind(t: TextSpec) -> Kind {
    let font = if t.font == crate::fonts::DEFAULT { String::new() } else { t.font.to_owned() };
    Kind::Text(Text {
        content: t.content.into(),
        size: (t.size * 2.0).round() / 2.0,
        min_size: t.min.min(t.size),
        bold: t.bold,
        align: t.align,
        valign: t.valign,
        wrap: t.arc == 0.0,
        font,
        tracking: t.tracking,
        line_height: None,
        caps: t.caps,
        arc: (t.arc * 100.0).round() / 100.0,
    })
}

/// Lays the design out on a label. `level` 0 keeps every slot and ornament; each level drops more (1: ornament;
/// 2: frame and heading; 3: icons, marks, details and backup codes; 4: badge shapes and room for text).
pub(crate) fn compose(look: &Look, c: &Content, names: Names, label: &LabelSize, arrangement: Arrangement, level: u8) -> Vec<Element> {
    let (w, h) = (label.width, label.height);
    let round = label.shape != Shape::Rectangle;
    let small = w.min(h);
    let m = (small * 0.065).clamp(1.0, 4.0);
    let gap = (small * 0.045).clamp(0.6, 3.0);
    let b = label.bleed;
    let mut o = Out { elements: vec![] };
    let full = R { x: -b, y: -b, w: w + 2.0 * b, h: h + 2.0 * b };
    // A luggage tag only reads as one on a wide label.
    let tag = look.silhouette == Silhouette::Tag && !round && w >= h * 1.4;

    // Background.
    let mut left_pad = 0.0;
    if let Some(brush) = look.backdrop.brush() {
        if round {
            o.add(names.background, full, Kind::Ellipse { stroke: 0.0, fill: false }, fill(brush));
        } else if tag {
            let notch = (h * 0.32).min(w * 0.2);
            let hole = (h * 0.16).clamp(1.2, 6.0);
            let r = R { x: 0.3, y: 0.3, w: w - 0.6, h: h - 0.6 };
            let mut style = fill(brush);
            style.stroke = Some(Stroke { color: look.accent.into(), width: 0.4, ..Stroke::default() });
            o.add(names.background, r, Kind::Tag { notch, hole }, style);
            // Keep text right of the hole: hole centre + radius + a gap, less the usual margin.
            let n = notch.min(r.w / 2.0).min(r.h / 2.0);
            left_pad = (0.3 + n.max(hole / 2.0) + hole + 0.15 * r.h.min(r.w) + gap - m).max(0.0);
        } else {
            let radius = if label.corner_radius > 0.0 { label.corner_radius + b } else { 0.0 };
            o.add(names.background, full, Kind::Rect { stroke: 0.0, fill: false, radius }, fill(brush));
        }
    }

    // Ornament.
    if level == 0 {
        match look.ornament {
            Ornament::None => {}
            Ornament::Texture(pattern, c, size, opacity) => {
                let kind = if round { Kind::Ellipse { stroke: 0.0, fill: false } } else { Kind::Rect { stroke: 0.0, fill: false, radius: 0.0 } };
                let size = size.min(small / 4.0).max(0.8);
                let mut style = fill(Brush::Pattern { pattern, color: c.into(), background: None, size, angle: 0.0 });
                style.opacity = Some(opacity);
                let area = if tag { R { x: w * 0.25, ..full } } else { full };
                o.add(names.ornament, area, kind, style);
            }
            Ornament::Bar(c) if !round => {
                o.add(names.ornament, R { w: m * 0.9 + b, ..full }, Kind::Rect { stroke: 0.0, fill: false, radius: 0.0 }, color(c));
            }
            Ornament::Bar(_) => {}
        }
    }

    // Band with the heading across the top.
    let mut top = 0.0;
    let use_kicker = level < 2 && c.kicker.is_some();
    let mut kicker_done = false;
    if use_kicker && look.band && !round && arrangement != Arrangement::Ring {
        let band_h = (h * 0.2).clamp(3.0, 12.0);
        let band = R { x: -b, y: -b, w: w + 2.0 * b, h: band_h + b };
        o.add(names.band, band, Kind::Rect { stroke: 0.0, fill: false, radius: 0.0 }, color(look.accent));
        let (name, content) = c.kicker.as_ref().unwrap();
        let r = R { x: m + left_pad, y: band_h * 0.14, w: w - 2.0 * m - left_pad, h: band_h * 0.72 };
        o.add(
            name,
            r,
            text_kind(TextSpec {
                content,
                font: look.kicker_font,
                size: pt(r.h, 1.0),
                min: 4.0,
                bold: true,
                caps: true,
                tracking: 120.0,
                align: if arrangement == Arrangement::Side { Align::Left } else { Align::Center },
                valign: VAlign::Middle,
                arc: 0.0,
            }),
            color(look.on_accent),
        );
        top = band_h;
        kicker_done = true;
    }

    // Frame.
    let mut inset = m;
    let mut oval_area = None;
    if level >= 2 {
        if let Frame::Card(c) = look.frame {
            // The card is what text is read on: smaller labels lose the patterned border, never the card.
            let kind = if round { Kind::Ellipse { stroke: 0.0, fill: false } } else { Kind::Rect { stroke: 0.0, fill: false, radius: label.corner_radius } };
            o.add(names.card, R { x: 0.0, y: top, w, h: h - top }, kind, color(c));
        }
    }
    if level < 2 {
        let fi = m * 0.45;
        let frame_r = R { x: fi, y: top + fi, w: w - 2.0 * fi, h: h - top - 2.0 * fi };
        let radius = if round { 0.0 } else { (label.corner_radius - fi).max(small * 0.05) };
        match look.frame {
            Frame::None => {}
            Frame::Line(c, width, dash, double) => {
                let kind = if round { Kind::Ellipse { stroke: 0.0, fill: false } } else { Kind::Rect { stroke: 0.0, fill: false, radius } };
                o.add(names.frame, frame_r, kind, line(c, width, dash, double));
                inset = fi + width * 2.0 + double + m * 0.5;
            }
            Frame::Card(c) => {
                let fi = (m * 0.7).max(1.0);
                let frame_r = R { x: fi, y: top + fi, w: w - 2.0 * fi, h: h - top - 2.0 * fi };
                let kind = if round { Kind::Ellipse { stroke: 0.0, fill: false } } else { Kind::Rect { stroke: 0.0, fill: false, radius } };
                o.add(names.card, frame_r, kind, color(c));
                inset = fi + m * 0.6;
            }
            Frame::Scallop(c, width) => {
                let squarish = (w / h - 1.0).abs() < 0.25;
                if round || squarish {
                    let bumps = ((frame_r.w + frame_r.h) / 4.5).clamp(12.0, 48.0) as u8;
                    o.add(names.frame, frame_r, Kind::Scallop { bumps, depth: 0.06 }, line(c, width, &[], 0.0));
                    inset = fi + frame_r.w.min(frame_r.h) * 0.07 + width + m * 0.5;
                    if !round {
                        // Inside the wavy oval: the rectangle inscribed in it.
                        let (a, bb) = (w / 2.0 - inset, (h - top) / 2.0 - inset);
                        let (iw, ih) = (a * std::f64::consts::SQRT_2, bb * std::f64::consts::SQRT_2);
                        oval_area = Some(R { x: w / 2.0 - iw / 2.0, y: top + (h - top) / 2.0 - ih / 2.0, w: iw, h: ih });
                    }
                } else {
                    let kind = Kind::Rect { stroke: 0.0, fill: false, radius };
                    o.add(names.frame, frame_r, kind, line(c, width, &[1.4, 1.0], 0.0));
                    inset = fi + width * 2.0 + m * 0.5;
                }
            }
        }
    }
    if tag {
        inset = inset.max(m + 0.4);
    }

    let area = R { x: inset + left_pad, y: top + inset * if top > 0.0 { 0.6 } else { 1.0 }, w: 0.0, h: 0.0 };
    let area = oval_area.unwrap_or(R { w: w - area.x - inset, h: h - area.y - inset, ..area });

    let compacted;
    let c = if level >= 3 && c.compact.is_some() {
        compacted = Content { art: c.compact.clone(), ..c.clone() };
        &compacted
    } else {
        c
    };
    let ctx = Ctx { look, names, level, gap };
    if round {
        // Round and oval stickers: the usable middle is the rectangle inscribed in the inner ellipse.
        let (a, bb) = (w / 2.0 - inset, h / 2.0 - inset);
        let ring = arrangement == Arrangement::Ring;
        let mut ring_t = 0.0;
        let mut detail_done = false;
        if ring {
            let t = (a.min(bb) * 0.22).clamp(2.4, 9.0);
            let r_box = R { x: inset, y: inset, w: w - 2.0 * inset, h: h / 2.0 - inset };
            if use_kicker {
                let (name, content) = c.kicker.as_ref().unwrap();
                let size = pt(t, 1.0) * 0.82;
                let font = crate::render::Font::new(look.kicker_font, true, 160.0);
                let radius = h / 2.0 - inset - font.ascent() * size * PT;
                if radius >= 3.0 {
                    o.add(
                        name,
                        r_box,
                        text_kind(TextSpec {
                            content,
                            font: look.kicker_font,
                            size,
                            min: 4.0,
                            bold: true,
                            caps: true,
                            tracking: 160.0,
                            align: Align::Center,
                            valign: VAlign::Top,
                            arc: radius,
                        }),
                        color(look.soft),
                    );
                    ring_t = t;
                    kicker_done = true;
                }
            }
            if level < 3 {
                if let Some((name, content)) = c.detail.as_ref().filter(|d| !d.1.contains('\n')) {
                    let size = pt(t, 1.0) * 0.78;
                    let font = crate::render::Font::new(look.body_font, true, 60.0);
                    let radius = h / 2.0 - inset + font.descent() * size * PT;
                    if radius >= 3.0 {
                        let r = R { x: inset, y: h / 2.0, w: w - 2.0 * inset, h: h / 2.0 - inset };
                        o.add(
                            name,
                            r,
                            text_kind(TextSpec {
                                content,
                                font: look.body_font,
                                size,
                                min: 4.0,
                                bold: true,
                                caps: false,
                                tracking: 60.0,
                                align: Align::Center,
                                valign: VAlign::Bottom,
                                arc: -radius,
                            }),
                            color(look.accent),
                        );
                        ring_t = t;
                        detail_done = true;
                    }
                }
            }
        }
        let (ia, ib) = (a - ring_t - if ring_t > 0.0 { gap } else { 0.0 }, bb - ring_t - if ring_t > 0.0 { gap } else { 0.0 });
        let (iw, ih) = (ia * std::f64::consts::SQRT_2, ib * std::f64::consts::SQRT_2);
        let middle = R { x: w / 2.0 - iw / 2.0, y: h / 2.0 - ih / 2.0, w: iw, h: ih };
        ctx.stack(&mut o, c, middle, !kicker_done && use_kicker, !detail_done);
    } else {
        match arrangement {
            Arrangement::Side => ctx.side(&mut o, c, area, use_kicker && !kicker_done),
            _ => ctx.stack(&mut o, c, area, use_kicker && !kicker_done, true),
        }
    }
    o.elements
}

struct Ctx<'a> {
    look: &'a Look,
    names: Names,
    level: u8,
    gap: f64,
}

impl Ctx<'_> {
    fn title_min(&self) -> f64 {
        if self.level >= 4 {
            4.5
        } else {
            6.0
        }
    }

    fn kicker(&self, o: &mut Out, c: &Content, r: R, align: Align) {
        let (name, content) = c.kicker.as_ref().unwrap();
        o.add(
            name,
            r,
            text_kind(TextSpec {
                content,
                font: self.look.kicker_font,
                size: pt(r.h, 1.0),
                min: 4.0,
                bold: true,
                caps: true,
                tracking: 140.0,
                align,
                valign: VAlign::Middle,
                arc: 0.0,
            }),
            color(self.look.soft),
        );
    }

    fn title(&self, o: &mut Out, c: &Content, r: R, align: Align) {
        let lines = if r.h > 14.0 { 1.5 } else { 1.0 };
        o.add(
            &c.title.0,
            r,
            text_kind(TextSpec {
                content: &c.title.1,
                font: self.look.title_font,
                size: pt(r.h, lines).min(r.w / PT * 0.5),
                min: self.title_min(),
                bold: self.look.title_bold,
                caps: self.look.title_caps,
                tracking: if self.look.title_caps { 30.0 } else { 0.0 },
                align,
                valign: VAlign::Middle,
                arc: 0.0,
            }),
            color(self.look.ink),
        );
    }

    fn detail(&self, o: &mut Out, c: &Content, r: R, align: Align) {
        let (name, content) = c.detail.as_ref().unwrap();
        let lines = content.lines().count().max(1) as f64;
        o.add(
            name,
            r,
            text_kind(TextSpec {
                content,
                font: self.look.body_font,
                size: pt(r.h, lines).min(11.0),
                min: 4.5,
                bold: false,
                caps: false,
                tracking: 0.0,
                align,
                valign: VAlign::Middle,
                arc: 0.0,
            }),
            color(self.look.ink),
        );
    }

    fn badge(&self, o: &mut Out, c: &Content, r: R) {
        let (name, content) = c.badge.as_ref().unwrap();
        let shaped = self.level < 4;
        let (text_r, ink) = if !shaped {
            (r, self.look.ink)
        } else {
            match self.look.badge {
                Badge::Burst => {
                    let s = r.w.min(r.h);
                    let seal = r.centered_square(s);
                    o.add(&format!("{name} ✱"), seal, Kind::Star { points: 18, inner: 0.84 }, color(self.look.accent));
                    (seal.centered_square(s * 0.64), self.look.on_accent)
                }
                Badge::Pill => {
                    o.add(&format!("{name} ▭"), r, Kind::Rect { stroke: 0.0, fill: false, radius: r.h / 2.0 }, color(self.look.accent));
                    (R { x: r.x + r.h * 0.4, y: r.y + r.h * 0.12, w: r.w - r.h * 0.8, h: r.h * 0.76 }, self.look.on_accent)
                }
                Badge::Outline => {
                    let mut style = line(self.look.accent, (r.h * 0.05).clamp(0.25, 0.6), &[], 0.0);
                    style.fill = Some(Brush::None);
                    o.add(&format!("{name} ▭"), r, Kind::Rect { stroke: 0.0, fill: false, radius: r.h * 0.2 }, style);
                    (R { x: r.x + r.h * 0.25, y: r.y + r.h * 0.12, w: r.w - r.h * 0.5, h: r.h * 0.76 }, self.look.accent)
                }
            }
        };
        o.add(
            name,
            text_r,
            text_kind(TextSpec {
                content,
                font: self.look.title_font,
                size: pt(text_r.h, 1.0),
                min: 4.5,
                bold: true,
                caps: false,
                tracking: 0.0,
                align: Align::Center,
                valign: VAlign::Middle,
                arc: 0.0,
            }),
            color(ink),
        );
    }

    /// Art in a square: a code (on a white card over colour), an icon (in a disc when the look has one) or a mark.
    fn art(&self, o: &mut Out, name: &str, art: &Art, r: R) {
        match art {
            Art::Code(format, content) => {
                let r = if self.look.backdrop.is_white() {
                    r
                } else {
                    o.add(self.names.card, r, Kind::Rect { stroke: 0.0, fill: false, radius: r.w.min(r.h) * 0.08 }, color("#ffffff"));
                    r.inset(r.w.min(r.h) * 0.05)
                };
                let e = o.add(name, r, Kind::Code(Code { format: *format, content: content.clone(), caption: true }), Style::default());
                e.style = color("#111111");
            }
            Art::Icon(id) => {
                let s = r.w.min(r.h);
                let sq = r.centered_square(s);
                let inner = if let Some(disc) = self.look.disc {
                    o.add(&format!("{name} ●"), sq, Kind::Ellipse { stroke: 0.0, fill: false }, color(disc));
                    sq.centered_square(s * 0.6)
                } else {
                    sq
                };
                let style = Style { stroke: Some(Stroke { color: self.look.art.into(), ..Stroke::default() }), ..Style::default() };
                o.add(name, inner, Kind::Icon { icon: (*id).into(), weight: 2.0 }, style);
            }
            Art::Mark(id) => {
                let s = r.w.min(r.h);
                o.add(name, r.centered_square(s), Kind::Mark { symbol: (*id).into() }, Style::default());
            }
        }
    }

    fn linear(&self, o: &mut Out, name: &str, format: Format, content: &str, r: R) {
        self.art(o, name, &Art::Code(format, content.into()), r);
    }

    fn keeps_icon(&self, art: &Art) -> bool {
        !matches!(art, Art::Icon(_) | Art::Mark(_)) || self.level < 3
    }

    /// Text rows of a column: kicker, title (with the badge beside it when wide), badge, details; corner art at
    /// the end of the last row.
    fn rows(&self, o: &mut Out, c: &Content, mut t: R, kicker: bool, detail: bool, align: Align) {
        let g = self.gap * 0.6;
        if kicker {
            let kh = (t.h * 0.17).clamp(2.2, 7.0);
            let (k, rest) = t.top(kh, g);
            self.kicker(o, c, k, align);
            t = rest;
        }
        let detail = detail && self.level < 3 && c.detail.is_some();
        let corner = c.corner.as_ref().filter(|(_, a)| self.keeps_icon(a));
        let mut detail_r = None;
        if detail {
            let lines = c.detail.as_ref().unwrap().1.lines().count().max(1) as f64;
            let dh = (t.h * (0.2 * lines).min(0.42)).clamp(2.4, 14.0 * lines);
            let (d, rest) = t.bottom_cut(dh, g);
            detail_r = Some(d);
            t = rest;
        }
        let mut badge_r = None;
        if c.badge.is_some() {
            let burst = self.look.badge == Badge::Burst && self.level < 4;
            let wide = t.w >= t.h * if burst { 1.5 } else { 2.3 };
            if wide {
                let bw = (t.w * 0.4).min(if burst { t.h } else { t.w });
                let (bdg, rest) = t.right_cut(bw, g);
                badge_r = Some(bdg);
                t = rest;
            } else {
                let bh = (t.h * 0.3).clamp(2.6, 12.0);
                let (bdg, rest) = t.bottom_cut(bh, g);
                badge_r = Some(bdg);
                t = rest;
            }
        }
        // Corner art takes the right end of the last row.
        if let Some((name, art)) = corner {
            let row = detail_r.or(badge_r.filter(|r| r.y > t.y)).unwrap_or(t);
            let s = row.h.min(row.w * 0.3).min(12.0);
            if s >= 2.0 {
                let (sq, rest) = row.right_cut(s, g);
                self.art(o, name, art, R { y: row.y + (row.h - s) / 2.0, h: s, ..sq });
                if detail_r.is_some() {
                    detail_r = Some(rest);
                } else if badge_r.is_some_and(|r| r.y > t.y) {
                    badge_r = Some(R { x: rest.x, w: rest.w, ..badge_r.unwrap() });
                } else {
                    t = rest;
                }
            }
        }
        self.title(o, c, t, align);
        if let Some(r) = badge_r {
            let r = if self.look.badge == Badge::Pill && self.level < 4 {
                // A pill hugs its text: no wider than four times its height.
                let pw = r.w.min(r.h * 4.5);
                let x = match align {
                    Align::Left => r.x,
                    Align::Center => r.x + (r.w - pw) / 2.0,
                    Align::Right => r.right() - pw,
                };
                R { x, w: pw, ..r }
            } else {
                r
            };
            self.badge(o, c, r);
        }
        if let Some(r) = detail_r {
            self.detail(o, c, r, align);
        }
    }

    fn codes_bottom(&self, o: &mut Out, c: &Content, r: R) -> R {
        let mut r = r;
        let main_linear = matches!(&c.art, Some((_, Art::Code(f, _))) if f.is_linear());
        if main_linear {
            let (name, art) = c.art.as_ref().unwrap();
            let lh = (r.h * 0.45).clamp(7.0, 26.0);
            let (strip, rest) = r.bottom_cut(lh, self.gap);
            self.art(o, name, art, strip);
            r = rest;
        }
        if let Some((name, (format, content))) = c.backup.as_ref().filter(|_| self.level < 3) {
            let lh = (r.h * 0.36).clamp(7.0, 22.0);
            let (strip, rest) = r.bottom_cut(lh, self.gap);
            self.linear(o, name, *format, content, strip);
            r = rest;
        }
        r
    }

    fn square_art<'c>(&self, c: &'c Content) -> Option<&'c Slot<Art>> {
        c.art.as_ref().filter(|(_, a)| !matches!(a, Art::Code(f, _) if f.is_linear())).filter(|(_, a)| self.keeps_icon(a))
    }

    fn side(&self, o: &mut Out, c: &Content, area: R, kicker: bool) {
        let head = self.codes_bottom(o, c, area);
        let mut t = head;
        if let Some((name, art)) = self.square_art(c) {
            let share = if matches!(art, Art::Code(..)) { 0.45 } else { 0.36 };
            let s = head.h.min(head.w * share);
            let (a, rest) = head.left_cut(s, self.gap);
            self.art(o, name, art, R { y: head.y + (head.h - s) / 2.0, h: s, ..a });
            t = rest;
        }
        self.rows(o, c, t, kicker, true, Align::Left);
    }

    fn stack(&self, o: &mut Out, c: &Content, area: R, kicker: bool, detail: bool) {
        let mut t = self.codes_bottom(o, c, area);
        if kicker {
            let kh = (t.h * 0.15).clamp(2.2, 7.0);
            let (k, rest) = t.top(kh, self.gap * 0.6);
            self.kicker(o, c, k, Align::Center);
            t = rest;
        }
        if let Some((name, art)) = self.square_art(c) {
            let code = matches!(art, Art::Code(..));
            let s = (t.w * if code { 0.7 } else { 0.5 }).min(t.h * if code { 0.55 } else { 0.4 });
            let (a, rest) = t.top(s, self.gap);
            self.art(o, name, art, a.centered_square(s));
            t = rest;
        }
        self.rows(o, c, t, false, detail, Align::Center);
    }
}

// ---------------------------------------------------------------- variants

/// One way to lay a template out on a label.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Variant {
    /// "side-0": arrangement and detail level.
    pub id: String,
    pub arrangement: Arrangement,
    pub level: u8,
    pub class: Class,
    pub document: LabelDocument,
}

/// Problems that rule a layout out (a font still loading only changes how the preview looks for a moment).
pub(crate) fn passes(doc: &LabelDocument) -> bool {
    // Checking a few labels is enough: every label has the same layout, and long lists repeat their lengths.
    let mut probe = doc.clone();
    probe.batch.count = probe.batch.count.min(12);
    if let Some(data) = &mut probe.data {
        let mut longest: Vec<usize> = (0..data.rows.len()).collect();
        longest.sort_by_key(|&i| std::cmp::Reverse(data.rows[i].iter().map(|c| c.chars().count()).sum::<usize>()));
        let keep: std::collections::BTreeSet<usize> = longest.into_iter().take(24).collect();
        data.rows = keep.iter().map(|&i| data.rows[i].clone()).collect();
        if !data.row_numbers.is_empty() {
            data.row_numbers = keep.iter().map(|&i| data.row_numbers[i]).collect();
        }
        probe.batch.rows.clear();
    }
    probe.batch.copies_column = None;
    match crate::batch::check(&probe) {
        Ok(report) => report.problems.iter().all(|p| p.kind == crate::ProblemKind::FontNotLoaded),
        Err(_) => false,
    }
}

/// For each arrangement that suits the label, the richest level that passes the checks.
pub(crate) fn variants(look: &Look, content: &Content, names: Names, base: &LabelDocument) -> Vec<Variant> {
    let l = &base.label;
    let class = Class::of(l.width, l.height, l.shape);
    let mut out = vec![];
    for &arrangement in Arrangement::for_label(l.width, l.height, l.shape) {
        for level in 0..LEVELS {
            let mut doc = base.clone();
            doc.elements = compose(look, content, names, l, arrangement, level);
            if doc.validate().is_ok() && passes(&doc) {
                out.push(Variant { id: format!("{}-{level}", arrangement.id()), arrangement, level, class, document: doc });
                break;
            }
        }
    }
    out
}
