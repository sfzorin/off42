//! Colour glyphs of `COLR` fonts (version 0 layers and version 1 paint graphs, such as Android's Noto Color Emoji)
//! drawn to pictures: each layer's outline filled with its solid colour, linear, radial or sweep gradient under the
//! paint graph's transforms, clips and composite modes. The PDF draws the picture over the glyph's invisible text,
//! the Pages view draws it as the PDF does ([`super::drawing`]).
//!
//! Hue, saturation, colour and luminosity composites are drawn as source-over; variable fonts are drawn at their
//! default instance.
use super::fonts::Face;
use super::layout::Picture;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use ttf_parser::colr::{ClipBox, CompositeMode, GradientExtend, Paint, Painter};
use ttf_parser::{GlyphId, RgbaColor};

/// A colour glyph's picture and its left, bottom, width and height in ems (y up from the baseline), as
/// [`super::writer::bitmap`] gives them.
pub type ColourGlyph = (Arc<Picture>, f64, f64, f64, f64);

/// Pixels per em of a colour glyph drawn at `size` points.
pub fn ppem(size: f64) -> u16 {
    (size * 4.0).clamp(32.0, 256.0) as u16
}

/// The picture of glyph `glyph` of a `COLR` face at about `size` points (None: not a colour glyph, or nothing to draw).
pub fn colour_glyph(face: &Face, glyph: u16, size: f64) -> Option<ColourGlyph> {
    if !face.color || !face.ttf.is_color_glyph(GlyphId(glyph)) {
        return None;
    }
    let ppem = ppem(size);
    type Cache = Mutex<HashMap<(usize, u16, u16), Option<ColourGlyph>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(found) = cache.lock().ok().and_then(|c| c.get(&(face.id, glyph, ppem)).cloned()) {
        return found;
    }
    let drawn = draw(&face.ttf, glyph, ppem);
    if let Ok(mut c) = cache.lock() {
        if c.len() > 4096 {
            c.clear();
        }
        c.insert((face.id, glyph, ppem), drawn.clone());
    }
    drawn
}

/// Draws a colour glyph at `ppem` pixels per em.
pub(crate) fn draw(ttf: &ttf_parser::Face<'_>, glyph: u16, ppem: u16) -> Option<ColourGlyph> {
    let upem = f64::from(ttf.units_per_em().max(16));
    let black = RgbaColor::new(0, 0, 0, 255);
    // The ink's extent: the outlines the paint graph fills, under its transforms (and within its clip box).
    let mut bounds = Bounds { ttf, stack: vec![M::IDENTITY], ink: None, clip: None, depth: 0 };
    ttf.paint_color_glyph(GlyphId(glyph), 0, black, &mut bounds)?;
    let (mut x0, mut y0, mut x1, mut y1) = bounds.ink?;
    if let Some((cx0, cy0, cx1, cy1)) = bounds.clip {
        (x0, y0, x1, y1) = (x0.max(cx0), y0.max(cy0), x1.min(cx1), y1.min(cy1));
    }
    if !(x1 > x0 && y1 > y0) {
        return None;
    }
    let scale = f64::from(ppem) / upem;
    let pad = 1.0;
    let width = ((x1 - x0) * scale + 2.0 * pad).ceil().clamp(1.0, 2048.0) as usize;
    let height = ((y1 - y0) * scale + 2.0 * pad).ceil().clamp(1.0, 2048.0) as usize;
    // Font units (y up) to pixels (y down).
    let device = M { a: scale, b: 0.0, c: 0.0, d: -scale, e: pad - x0 * scale, f: pad + y1 * scale };
    let mut canvas = Canvas {
        ttf,
        width,
        height,
        device,
        stack: vec![M::IDENTITY],
        outline: None,
        clips: Vec::new(),
        layers: vec![(vec![[0.0; 4]; width * height], CompositeMode::SourceOver)],
    };
    ttf.paint_color_glyph(GlyphId(glyph), 0, black, &mut canvas)?;
    let pixels = canvas.layers.swap_remove(0).0;
    let mut rgba = Vec::with_capacity(width * height * 4);
    for p in &pixels {
        let a = p[3].clamp(0.0, 1.0);
        let un = |c: f32| if a > 0.0 { ((c / a).clamp(0.0, 1.0) * 255.0).round() as u8 } else { 0 };
        rgba.extend([un(p[0]), un(p[1]), un(p[2]), (a * 255.0).round() as u8]);
    }
    if rgba.iter().skip(3).step_by(4).all(|a| *a == 0) {
        return None;
    }
    let em = f64::from(ppem);
    let picture = Picture { width: width as u32, height: height as u32, rgba, points: (0.0, 0.0), jpeg: None };
    let left = x0 / upem - pad / em;
    let bottom = y1 / upem + pad / em - height as f64 / em;
    Some((Arc::new(picture), left, bottom, width as f64 / em, height as f64 / em))
}

// MARK: - Transforms

/// An affine transform: x' = a·x + c·y + e, y' = b·x + d·y + f.
#[derive(Clone, Copy, Debug, PartialEq)]
struct M {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl M {
    const IDENTITY: M = M { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
    /// `self` after `o` (o is applied first).
    fn then(self, o: M) -> M {
        M {
            a: self.a * o.a + self.c * o.b,
            b: self.b * o.a + self.d * o.b,
            c: self.a * o.c + self.c * o.d,
            d: self.b * o.c + self.d * o.d,
            e: self.a * o.e + self.c * o.f + self.e,
            f: self.b * o.e + self.d * o.f + self.f,
        }
    }
    fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }
    fn invert(&self) -> Option<M> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-12 {
            return None;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(M { a, b, c, d, e: -(a * self.e + c * self.f), f: -(b * self.e + d * self.f) })
    }
}

/// The transforms of the paint graph's callbacks (angles are in half turns, as COLR stores them).
fn translate(x: f32, y: f32) -> M {
    M { e: f64::from(x), f: f64::from(y), ..M::IDENTITY }
}
fn scale(x: f32, y: f32) -> M {
    M { a: f64::from(x), d: f64::from(y), ..M::IDENTITY }
}
fn rotate(angle: f32) -> M {
    let (s, c) = (f64::from(angle) * std::f64::consts::PI).sin_cos();
    M { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 }
}
fn skew(x: f32, y: f32) -> M {
    let pi = std::f64::consts::PI;
    M { a: 1.0, b: (f64::from(y) * pi).tan(), c: (-f64::from(x) * pi).tan(), d: 1.0, e: 0.0, f: 0.0 }
}
fn matrix(t: ttf_parser::Transform) -> M {
    M { a: f64::from(t.a), b: f64::from(t.b), c: f64::from(t.c), d: f64::from(t.d), e: f64::from(t.e), f: f64::from(t.f) }
}

// MARK: - Bounds

/// Measures the ink of a paint graph: the outlines it fills, under their transforms, in font units.
struct Bounds<'a, 'b> {
    ttf: &'b ttf_parser::Face<'a>,
    stack: Vec<M>,
    ink: Option<(f64, f64, f64, f64)>,
    clip: Option<(f64, f64, f64, f64)>,
    depth: usize,
}

impl Bounds<'_, '_> {
    fn top(&self) -> M {
        *self.stack.last().unwrap_or(&M::IDENTITY)
    }
    fn push(&mut self, m: M) {
        let t = self.top().then(m);
        self.stack.push(t);
    }
}

fn corners(m: M, x0: f64, y0: f64, x1: f64, y1: f64) -> (f64, f64, f64, f64) {
    let points = [m.apply(x0, y0), m.apply(x1, y0), m.apply(x0, y1), m.apply(x1, y1)];
    points.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |(a, b, c, d), (x, y)| (a.min(*x), b.min(*y), c.max(*x), d.max(*y)))
}

impl<'a> Painter<'a> for Bounds<'a, '_> {
    fn outline_glyph(&mut self, glyph_id: GlyphId) {
        if let Some(r) = self.ttf.glyph_bounding_box(glyph_id) {
            let (x0, y0, x1, y1) = corners(self.top(), f64::from(r.x_min), f64::from(r.y_min), f64::from(r.x_max), f64::from(r.y_max));
            self.ink = Some(match self.ink {
                Some((a, b, c, d)) => (a.min(x0), b.min(y0), c.max(x1), d.max(y1)),
                None => (x0, y0, x1, y1),
            });
        }
    }
    fn paint(&mut self, _: Paint<'a>) {}
    fn push_clip(&mut self) {
        self.depth += 1;
    }
    fn push_clip_box(&mut self, clipbox: ClipBox) {
        // The base glyph's clip box limits everything it draws.
        if self.depth == 0 && self.clip.is_none() {
            self.clip = Some(corners(self.top(), f64::from(clipbox.x_min), f64::from(clipbox.y_min), f64::from(clipbox.x_max), f64::from(clipbox.y_max)));
        }
        self.depth += 1;
    }
    fn pop_clip(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }
    fn push_layer(&mut self, _: CompositeMode) {}
    fn pop_layer(&mut self) {}
    fn push_translate(&mut self, tx: f32, ty: f32) {
        self.push(translate(tx, ty));
    }
    fn push_scale(&mut self, sx: f32, sy: f32) {
        self.push(scale(sx, sy));
    }
    fn push_rotate(&mut self, angle: f32) {
        self.push(rotate(angle));
    }
    fn push_skew(&mut self, skew_x: f32, skew_y: f32) {
        self.push(skew(skew_x, skew_y));
    }
    fn push_transform(&mut self, transform: ttf_parser::Transform) {
        self.push(matrix(transform));
    }
    fn pop_transform(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }
}

// MARK: - Rasterising

/// Line segments in pixels.
type Lines = Vec<(f32, f32, f32, f32)>;

/// Collects a glyph outline as line segments in pixels (curves flattened).
struct Flatten {
    m: M,
    lines: Lines,
    start: (f64, f64),
    at: (f64, f64),
}

impl Flatten {
    fn line(&mut self, to: (f64, f64)) {
        let (a, b) = self.m.apply(self.at.0, self.at.1);
        let (c, d) = self.m.apply(to.0, to.1);
        self.lines.push((a as f32, b as f32, c as f32, d as f32));
        self.at = to;
    }
    fn steps(&self, points: &[(f64, f64)]) -> usize {
        let mut length = 0.0;
        for w in points.windows(2) {
            let (a, b) = self.m.apply(w[0].0, w[0].1);
            let (c, d) = self.m.apply(w[1].0, w[1].1);
            length += ((c - a).powi(2) + (d - b).powi(2)).sqrt();
        }
        ((length / 3.0).ceil() as usize).clamp(1, 64)
    }
}

impl ttf_parser::OutlineBuilder for Flatten {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.at != self.start {
            self.line(self.start);
        }
        self.start = (f64::from(x), f64::from(y));
        self.at = self.start;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.line((f64::from(x), f64::from(y)));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let p0 = self.at;
        let (p1, p2) = ((f64::from(x1), f64::from(y1)), (f64::from(x), f64::from(y)));
        let n = self.steps(&[p0, p1, p2]);
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let u = 1.0 - t;
            self.line((u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0, u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1));
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p0 = self.at;
        let (p1, p2, p3) = ((f64::from(x1), f64::from(y1)), (f64::from(x2), f64::from(y2)), (f64::from(x), f64::from(y)));
        let n = self.steps(&[p0, p1, p2, p3]);
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.line((a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0, a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1));
        }
    }
    fn close(&mut self) {
        if self.at != self.start {
            self.line(self.start);
        }
    }
}

/// Coverage (0–1) of the non-zero fill of closed line segments on a `width` × `height` grid, by signed area
/// accumulation.
fn coverage(lines: &[(f32, f32, f32, f32)], width: usize, height: usize) -> Vec<f32> {
    let mut acc = vec![0.0f32; width * height + 2];
    let right = width as f32 - 0.001;
    for &(x0, y0, x1, y1) in lines {
        let (x0, x1) = (x0.clamp(0.0, right), x1.clamp(0.0, right));
        draw_line(&mut acc, width, height, (x0, y0), (x1, y1));
    }
    let mut sum = 0.0;
    let mut out = Vec::with_capacity(width * height);
    for a in acc.iter().take(width * height) {
        sum += a;
        out.push(sum.abs().min(1.0));
    }
    out
}

fn draw_line(acc: &mut [f32], width: usize, height: usize, p0: (f32, f32), p1: (f32, f32)) {
    if (p0.1 - p1.1).abs() <= f32::EPSILON {
        return;
    }
    let (dir, p0, p1) = if p0.1 < p1.1 { (1.0, p0, p1) } else { (-1.0, p1, p0) };
    let dxdy = (p1.0 - p0.0) / (p1.1 - p0.1);
    let mut x = p0.0;
    if p0.1 < 0.0 {
        x -= p0.1 * dxdy;
    }
    let top = p0.1.max(0.0) as usize;
    let bottom = (p1.1.ceil().max(0.0) as usize).min(height);
    for y in top..bottom {
        let row = y * width;
        let dy = ((y + 1) as f32).min(p1.1) - (y as f32).max(p0.1);
        let next = x + dxdy * dy;
        let d = dy * dir;
        let (a, b) = if x < next { (x, next) } else { (next, x) };
        let a_floor = a.floor();
        let ai = a_floor as usize;
        let b_ceil = b.ceil();
        let bi = b_ceil as usize;
        let mut add = |i: usize, v: f32| {
            if let Some(cell) = acc.get_mut(row + i) {
                *cell += v;
            }
        };
        if bi <= ai + 1 {
            let mid = 0.5 * (x + next) - a_floor;
            add(ai, d - d * mid);
            add(ai + 1, d * mid);
        } else {
            let s = (b - a).recip();
            let af = a - a_floor;
            let a0 = 0.5 * s * (1.0 - af) * (1.0 - af);
            let bf = b - b_ceil + 1.0;
            let am = 0.5 * s * bf * bf;
            add(ai, d * a0);
            if bi == ai + 2 {
                add(ai + 1, d * (1.0 - a0 - am));
            } else {
                let a1 = s * (1.5 - af);
                add(ai + 1, d * (a1 - a0));
                for xi in ai + 2..bi - 1 {
                    add(xi, d * s);
                }
                let a2 = a1 + (bi - ai - 3) as f32 * s;
                add(bi - 1, d * (1.0 - a2 - am));
            }
            add(bi, d * am);
        }
        x = next;
    }
}

// MARK: - Painting

/// Premultiplied RGBA in 0–1.
type Px = [f32; 4];

fn premultiplied(c: RgbaColor) -> Px {
    let a = f32::from(c.alpha) / 255.0;
    [f32::from(c.red) / 255.0 * a, f32::from(c.green) / 255.0 * a, f32::from(c.blue) / 255.0 * a, a]
}

/// A gradient's colour line: stops by offset, premultiplied.
struct ColorLine {
    stops: Vec<(f32, Px)>,
    extend: GradientExtend,
}

impl ColorLine {
    fn new(stops: impl Iterator<Item = ttf_parser::colr::ColorStop>, extend: GradientExtend) -> ColorLine {
        let mut stops: Vec<(f32, Px)> = stops.map(|s| (s.stop_offset, premultiplied(s.color))).collect();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        ColorLine { stops, extend }
    }
    fn at(&self, t: f64) -> Px {
        let (Some(first), Some(last)) = (self.stops.first(), self.stops.last()) else { return [0.0; 4] };
        let (a, b) = (f64::from(first.0), f64::from(last.0));
        let t = if b > a {
            let u = (t - a) / (b - a);
            let u = match self.extend {
                GradientExtend::Pad => u.clamp(0.0, 1.0),
                GradientExtend::Repeat => u - u.floor(),
                GradientExtend::Reflect => {
                    let r = u.rem_euclid(2.0);
                    if r > 1.0 {
                        2.0 - r
                    } else {
                        r
                    }
                }
            };
            (a + u * (b - a)) as f32
        } else {
            first.0
        };
        if t <= first.0 {
            return first.1;
        }
        for w in self.stops.windows(2) {
            let ((o0, c0), (o1, c1)) = (w[0], w[1]);
            if t <= o1 {
                let k = if o1 > o0 { (t - o0) / (o1 - o0) } else { 1.0 };
                return [0, 1, 2, 3].map(|i| c0[i] + (c1[i] - c0[i]) * k);
            }
        }
        last.1
    }
}

/// How a paint colours a point in glyph space.
enum Fill {
    Solid(Px),
    /// Linear: from p0 along `dir` (scaled so that t = 1 at the end).
    Linear { p0: (f64, f64), dir: (f64, f64), line: ColorLine },
    Radial { c0: (f64, f64), r0: f64, c1: (f64, f64), r1: f64, line: ColorLine },
    Sweep { c: (f64, f64), start: f64, end: f64, line: ColorLine },
}

impl Fill {
    fn new(paint: &Paint<'_>) -> Fill {
        match paint {
            Paint::Solid(c) => Fill::Solid(premultiplied(*c)),
            Paint::LinearGradient(g) => {
                let line = ColorLine::new(g.stops(0, &[]), g.extend);
                let (x0, y0) = (f64::from(g.x0), f64::from(g.y0));
                let (v1x, v1y) = (f64::from(g.x1) - x0, f64::from(g.y1) - y0);
                let (v2x, v2y) = (f64::from(g.x2) - x0, f64::from(g.y2) - y0);
                // The colour line runs from p0 to p1 projected onto the normal of p0→p2.
                let (nx, ny) = (v2y, -v2x);
                let n2 = nx * nx + ny * ny;
                let (dx, dy) = if n2 > 1e-9 {
                    let k = (v1x * nx + v1y * ny) / n2;
                    (nx * k, ny * k)
                } else {
                    (v1x, v1y)
                };
                let len2 = dx * dx + dy * dy;
                let dir = if len2 > 1e-9 { (dx / len2, dy / len2) } else { (0.0, 0.0) };
                Fill::Linear { p0: (x0, y0), dir, line }
            }
            Paint::RadialGradient(g) => Fill::Radial {
                line: ColorLine::new(g.stops(0, &[]), g.extend),
                c0: (f64::from(g.x0), f64::from(g.y0)),
                r0: f64::from(g.r0),
                c1: (f64::from(g.x1), f64::from(g.y1)),
                r1: f64::from(g.r1),
            },
            Paint::SweepGradient(g) => Fill::Sweep {
                line: ColorLine::new(g.stops(0, &[]), g.extend),
                c: (f64::from(g.center_x), f64::from(g.center_y)),
                // Sweep angles are stored with a bias of one half turn (so that 360° fits an F2DOT14).
                start: (f64::from(g.start_angle) + 1.0) * 180.0,
                end: (f64::from(g.end_angle) + 1.0) * 180.0,
            },
        }
    }
    fn at(&self, x: f64, y: f64) -> Px {
        match self {
            Fill::Solid(c) => *c,
            Fill::Linear { p0, dir, line } => line.at((x - p0.0) * dir.0 + (y - p0.1) * dir.1),
            Fill::Radial { c0, r0, c1, r1, line } => {
                // The largest t whose circle (centre and radius interpolated) passes through the point.
                let (cdx, cdy, dr) = (c1.0 - c0.0, c1.1 - c0.1, r1 - r0);
                let (pdx, pdy) = (x - c0.0, y - c0.1);
                let a = cdx * cdx + cdy * cdy - dr * dr;
                let b = pdx * cdx + pdy * cdy + r0 * dr;
                let c = pdx * pdx + pdy * pdy - r0 * r0;
                let t = if a.abs() < 1e-9 {
                    if b.abs() < 1e-9 {
                        return [0.0; 4];
                    }
                    c / (2.0 * b)
                } else {
                    let disc = b * b - a * c;
                    if disc < 0.0 {
                        return [0.0; 4];
                    }
                    let root = disc.sqrt();
                    let (t1, t2) = ((b + root) / a, (b - root) / a);
                    let (hi, lo) = if t1 > t2 { (t1, t2) } else { (t2, t1) };
                    if r0 + hi * dr >= 0.0 {
                        hi
                    } else if r0 + lo * dr >= 0.0 {
                        lo
                    } else {
                        return [0.0; 4];
                    }
                };
                line.at(t)
            }
            Fill::Sweep { c, start, end, line } => {
                let angle = (y - c.1).atan2(x - c.0).to_degrees().rem_euclid(360.0);
                if (end - start).abs() < 1e-9 {
                    return line.at(if angle < *start { 0.0 } else { 1.0 });
                }
                line.at((angle - start) / (end - start))
            }
        }
    }
}

fn blend(mode: CompositeMode, s: f32, d: f32) -> f32 {
    use CompositeMode::*;
    match mode {
        Multiply => s * d,
        Screen => s + d - s * d,
        Overlay => blend(HardLight, d, s),
        Darken => s.min(d),
        Lighten => s.max(d),
        ColorDodge => {
            if d <= 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (d / (1.0 - s)).min(1.0)
            }
        }
        ColorBurn => {
            if d >= 1.0 {
                1.0
            } else if s <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - d) / s).min(1.0)
            }
        }
        HardLight => {
            if s <= 0.5 {
                2.0 * s * d
            } else {
                1.0 - 2.0 * (1.0 - s) * (1.0 - d)
            }
        }
        SoftLight => {
            if s <= 0.5 {
                d - (1.0 - 2.0 * s) * d * (1.0 - d)
            } else {
                let g = if d <= 0.25 { ((16.0 * d - 12.0) * d + 4.0) * d } else { d.sqrt() };
                d + (2.0 * s - 1.0) * (g - d)
            }
        }
        Difference => (s - d).abs(),
        Exclusion => s + d - 2.0 * s * d,
        _ => s,
    }
}

/// `src` composited onto `dst` (premultiplied).
fn composite(mode: CompositeMode, d: Px, s: Px) -> Px {
    use CompositeMode::*;
    let (sa, da) = (s[3], d[3]);
    let porter = |fs: f32, fd: f32| [0, 1, 2, 3].map(|i| s[i] * fs + d[i] * fd);
    match mode {
        Clear => [0.0; 4],
        Source => s,
        Destination => d,
        SourceOver | Hue | Saturation | Color | Luminosity => porter(1.0, 1.0 - sa),
        DestinationOver => porter(1.0 - da, 1.0),
        SourceIn => porter(da, 0.0),
        DestinationIn => porter(0.0, sa),
        SourceOut => porter(1.0 - da, 0.0),
        DestinationOut => porter(0.0, 1.0 - sa),
        SourceAtop => porter(da, 1.0 - sa),
        DestinationAtop => porter(1.0 - da, sa),
        Xor => porter(1.0 - da, 1.0 - sa),
        Plus => [0, 1, 2, 3].map(|i| (s[i] + d[i]).min(1.0)),
        _ => {
            // Separable blend modes on unpremultiplied colours.
            let mut out = [0.0; 4];
            for i in 0..3 {
                let cs = if sa > 0.0 { s[i] / sa } else { 0.0 };
                let cd = if da > 0.0 { d[i] / da } else { 0.0 };
                out[i] = s[i] * (1.0 - da) + d[i] * (1.0 - sa) + sa * da * blend(mode, cs, cd);
            }
            out[3] = sa + da - sa * da;
            out
        }
    }
}

/// Paints a colour glyph's graph on a pixel grid.
struct Canvas<'a, 'b> {
    ttf: &'b ttf_parser::Face<'a>,
    width: usize,
    height: usize,
    /// Font units to pixels.
    device: M,
    /// Transforms of the graph (glyph space to font units).
    stack: Vec<M>,
    /// The outline last named, in pixels, until a paint or a clip uses it.
    outline: Option<Lines>,
    /// Coverage of the clips in force (each one intersected with those under it).
    clips: Vec<Vec<f32>>,
    /// Layers being painted and how each one is composited onto the one under it.
    layers: Vec<(Vec<Px>, CompositeMode)>,
}

impl Canvas<'_, '_> {
    fn top(&self) -> M {
        *self.stack.last().unwrap_or(&M::IDENTITY)
    }
    fn push(&mut self, m: M) {
        let t = self.top().then(m);
        self.stack.push(t);
    }
    fn to_pixels(&self) -> M {
        self.device.then(self.top())
    }
    /// A coverage intersected with the clip in force.
    fn clipped(&self, mut cover: Vec<f32>) -> Vec<f32> {
        if let Some(clip) = self.clips.last() {
            for (c, k) in cover.iter_mut().zip(clip) {
                *c *= k;
            }
        }
        cover
    }
    fn push_cover(&mut self, lines: &[(f32, f32, f32, f32)]) {
        let cover = self.clipped(coverage(lines, self.width, self.height));
        self.clips.push(cover);
    }
}

impl<'a> Painter<'a> for Canvas<'a, '_> {
    fn outline_glyph(&mut self, glyph_id: GlyphId) {
        let mut flatten = Flatten { m: self.to_pixels(), lines: Vec::new(), start: (0.0, 0.0), at: (0.0, 0.0) };
        self.outline = self.ttf.outline_glyph(glyph_id, &mut flatten).map(|_| {
            ttf_parser::OutlineBuilder::close(&mut flatten);
            flatten.lines
        });
        if self.outline.is_none() {
            self.outline = Some(Vec::new());
        }
    }
    fn paint(&mut self, paint: Paint<'a>) {
        let cover = match self.outline.take() {
            Some(lines) => self.clipped(coverage(&lines, self.width, self.height)),
            None => self.clips.last().cloned().unwrap_or_else(|| vec![1.0; self.width * self.height]),
        };
        let fill = Fill::new(&paint);
        let Some(inverse) = self.to_pixels().invert() else { return };
        let width = self.width;
        let Some((layer, _)) = self.layers.last_mut() else { return };
        for (k, cov) in cover.iter().enumerate() {
            if *cov <= 0.0 {
                continue;
            }
            let (px, py) = ((k % width) as f64 + 0.5, (k / width) as f64 + 0.5);
            let (x, y) = inverse.apply(px, py);
            let c = fill.at(x, y);
            let s = c.map(|v| v * cov);
            layer[k] = composite(CompositeMode::SourceOver, layer[k], s);
        }
    }
    fn push_clip(&mut self) {
        let lines = self.outline.take().unwrap_or_default();
        self.push_cover(&lines);
    }
    fn push_clip_box(&mut self, clipbox: ClipBox) {
        let m = self.to_pixels();
        let (x0, y0, x1, y1) = (f64::from(clipbox.x_min), f64::from(clipbox.y_min), f64::from(clipbox.x_max), f64::from(clipbox.y_max));
        let corners = [m.apply(x0, y0), m.apply(x1, y0), m.apply(x1, y1), m.apply(x0, y1)];
        let lines: Lines = (0..4)
            .map(|i| {
                let (a, b) = (corners[i], corners[(i + 1) % 4]);
                (a.0 as f32, a.1 as f32, b.0 as f32, b.1 as f32)
            })
            .collect();
        self.push_cover(&lines);
    }
    fn pop_clip(&mut self) {
        self.clips.pop();
    }
    fn push_layer(&mut self, mode: CompositeMode) {
        self.layers.push((vec![[0.0; 4]; self.width * self.height], mode));
    }
    fn pop_layer(&mut self) {
        if self.layers.len() < 2 {
            return;
        }
        let Some((top, mode)) = self.layers.pop() else { return };
        if let Some((under, _)) = self.layers.last_mut() {
            for (d, s) in under.iter_mut().zip(top) {
                *d = composite(mode, *d, s);
            }
        }
    }
    fn push_translate(&mut self, tx: f32, ty: f32) {
        self.push(translate(tx, ty));
    }
    fn push_scale(&mut self, sx: f32, sy: f32) {
        self.push(scale(sx, sy));
    }
    fn push_rotate(&mut self, angle: f32) {
        self.push(rotate(angle));
    }
    fn push_skew(&mut self, skew_x: f32, skew_y: f32) {
        self.push(skew(skew_x, skew_y));
    }
    fn push_transform(&mut self, transform: ttf_parser::Transform) {
        self.push(matrix(transform));
    }
    fn pop_transform(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_fills_squares_with_antialiased_edges_and_holes() {
        // A 4×4 square from (1, 1), and a 2×2 hole drawn the other way round.
        let square = |x: f32, y: f32, s: f32, ccw: bool| -> Lines {
            let p = [(x, y), (x + s, y), (x + s, y + s), (x, y + s)];
            let p: Vec<_> = if ccw { p.iter().rev().copied().collect() } else { p.to_vec() };
            (0..4).map(|i| (p[i].0, p[i].1, p[(i + 1) % 4].0, p[(i + 1) % 4].1)).collect()
        };
        let cover = coverage(&square(1.0, 1.0, 4.0, false), 6, 6);
        assert_eq!(cover[0], 0.0);
        assert!((cover[6 + 1] - 1.0).abs() < 1e-5 && (cover[4 * 6 + 4] - 1.0).abs() < 1e-5);
        assert_eq!(cover[5 * 6 + 5], 0.0);
        let mut ring = square(0.0, 0.0, 6.0, false);
        ring.extend(square(2.0, 2.0, 2.0, true));
        let cover = coverage(&ring, 6, 6);
        assert!(cover[2 * 6 + 2] < 1e-5 && (cover[6 + 1] - 1.0).abs() < 1e-5);
        // Half a pixel covered.
        let cover = coverage(&square(0.5, 0.0, 2.0, false), 3, 3);
        assert!((cover[0] - 0.5).abs() < 1e-5 && (cover[2] - 0.5).abs() < 1e-5, "{cover:?}");
    }

    #[test]
    fn colour_lines_extend_and_composites_mix() {
        let stop = |o: f32, c: Px| (o, c);
        let line = |extend| ColorLine { stops: vec![stop(0.0, [1.0, 0.0, 0.0, 1.0]), stop(1.0, [0.0, 0.0, 1.0, 1.0])], extend };
        assert_eq!(line(GradientExtend::Pad).at(2.0), [0.0, 0.0, 1.0, 1.0]);
        assert!((line(GradientExtend::Repeat).at(1.25)[0] - 0.75).abs() < 1e-5);
        assert!((line(GradientExtend::Reflect).at(1.25)[0] - 0.25).abs() < 1e-5);
        let red = [1.0, 0.0, 0.0, 1.0];
        let half_blue = [0.0, 0.0, 0.5, 0.5];
        assert_eq!(composite(CompositeMode::SourceOver, red, half_blue), [0.5, 0.0, 0.5, 1.0]);
        assert_eq!(composite(CompositeMode::DestinationIn, red, half_blue), [0.5, 0.0, 0.0, 0.5]);
        assert_eq!(composite(CompositeMode::Multiply, [1.0, 1.0, 1.0, 1.0], [0.5, 0.25, 0.0, 1.0]), [0.5, 0.25, 0.0, 1.0]);
        let m = rotate(0.5).then(translate(10.0, 0.0));
        let (x, y) = m.apply(0.0, 0.0);
        assert!(x.abs() < 1e-9 && (y - 10.0).abs() < 1e-9, "a quarter turn of (10, 0)");
        let back = m.invert().unwrap().apply(x, y);
        assert!(back.0.abs() < 1e-9 && back.1.abs() < 1e-9);
    }
}
