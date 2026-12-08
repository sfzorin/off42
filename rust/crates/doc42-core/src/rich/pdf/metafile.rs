//! Windows metafile pictures (EMF and WMF, as Word 97 and RTF documents carry them) drawn to RGBA pixels for the
//! print layout: lines, polylines, polygons, rectangles, rounded rectangles, ellipses, Bézier curves and paths with
//! the pen, brush and fill mode in effect, text in the font's face (or Noto Sans) and device-independent bitmaps.
//! Clipping, raster operations other than copy, gradients and EMF+ records are not drawn.
use super::fonts;

/// An RGBA picture.
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Whether `data` is an EMF or WMF metafile.
pub fn is_metafile(data: &[u8]) -> bool {
    is_emf(data) || is_wmf(data)
}

fn is_emf(data: &[u8]) -> bool {
    u32_at(data, 0) == Some(1) && data.get(40..44) == Some(b" EMF")
}

fn is_wmf(data: &[u8]) -> bool {
    u32_at(data, 0) == Some(0x9AC6_CDD7) || (matches!(u16_at(data, 0), Some(1 | 2)) && u16_at(data, 2) == Some(9))
}

fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    d.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}
fn i16_at(d: &[u8], at: usize) -> Option<i16> {
    u16_at(d, at).map(|v| v as i16)
}
fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    d.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}
fn i32_at(d: &[u8], at: usize) -> Option<i32> {
    u32_at(d, at).map(|v| v as i32)
}
fn f32_at(d: &[u8], at: usize) -> Option<f64> {
    u32_at(d, at).map(|v| f64::from(f32::from_bits(v)))
}

/// Draws a metafile `width` × `height` points large (at 2 pixels per point, at most 1600 pixels on a side).
pub fn render(data: &[u8], width: f64, height: f64) -> Option<Raster> {
    let scale = (2.0f64).min(1600.0 / width.max(height).max(1.0));
    let (w, h) = ((width * scale).round().max(1.0) as u32, (height * scale).round().max(1.0) as u32);
    let mut canvas = Canvas { width: w, height: h, rgba: vec![0; (w * h * 4) as usize] };
    if is_emf(data) {
        emf(data, &mut canvas)?;
    } else if is_wmf(data) {
        wmf(data, &mut canvas)?;
    } else {
        return None;
    }
    Some(Raster { width: w, height: h, rgba: canvas.rgba })
}

// MARK: - Canvas

struct Canvas {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

type Polygon = Vec<(f64, f64)>;

impl Canvas {
    /// Fills polygons (pixel coordinates) with anti-aliased edges, by the non-zero or even-odd rule.
    fn fill(&mut self, polygons: &[Polygon], color: [u8; 3], nonzero: bool) {
        let mut edges: Vec<(f64, f64, f64, f64, i32)> = Vec::new();
        for poly in polygons.iter().filter(|p| p.len() >= 3) {
            for k in 0..poly.len() {
                let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
                if !(a.0.is_finite() && a.1.is_finite() && b.0.is_finite() && b.1.is_finite()) || (a.1 - b.1).abs() < 1e-9 {
                    continue;
                }
                if a.1 < b.1 {
                    edges.push((a.0, a.1, b.0, b.1, 1));
                } else {
                    edges.push((b.0, b.1, a.0, a.1, -1));
                }
            }
        }
        if edges.is_empty() {
            return;
        }
        let top = edges.iter().map(|e| e.1).fold(f64::INFINITY, f64::min).floor().max(0.0) as i64;
        let bottom = edges.iter().map(|e| e.3).fold(f64::NEG_INFINITY, f64::max).ceil().min(f64::from(self.height)) as i64;
        let width = self.width as usize;
        let mut coverage = vec![0f32; width + 1];
        const SAMPLES: usize = 4;
        let mut crossings: Vec<(f64, i32)> = Vec::new();
        for row in top..bottom {
            coverage.iter_mut().for_each(|c| *c = 0.0);
            let mut any = false;
            for s in 0..SAMPLES {
                let y = row as f64 + (s as f64 + 0.5) / SAMPLES as f64;
                crossings.clear();
                for e in &edges {
                    if e.1 <= y && y < e.3 {
                        let t = (y - e.1) / (e.3 - e.1);
                        crossings.push((e.0 + (e.2 - e.0) * t, e.4));
                    }
                }
                if crossings.len() < 2 {
                    continue;
                }
                crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut winding = 0;
                for k in 0..crossings.len() - 1 {
                    winding += if nonzero { crossings[k].1 } else { 1 };
                    let inside = if nonzero { winding != 0 } else { winding % 2 == 1 };
                    if inside {
                        let (a, b) = (crossings[k].0.max(0.0), crossings[k + 1].0.min(width as f64));
                        if b > a {
                            any = true;
                            span(&mut coverage, a, b, 1.0 / SAMPLES as f32);
                        }
                    }
                }
            }
            if !any {
                continue;
            }
            let base = row as usize * width * 4;
            for (x, c) in coverage.iter().take(width).enumerate() {
                let alpha = c.min(1.0);
                if alpha <= 0.0 {
                    continue;
                }
                let px = &mut self.rgba[base + x * 4..base + x * 4 + 4];
                let a = f32::from(px[3]) / 255.0;
                let out = alpha + a * (1.0 - alpha);
                for k in 0..3 {
                    let v = (f32::from(color[k]) * alpha + f32::from(px[k]) * a * (1.0 - alpha)) / out.max(1e-6);
                    px[k] = v.round().clamp(0.0, 255.0) as u8;
                }
                px[3] = (out * 255.0).round() as u8;
            }
        }
    }
    /// Strokes polylines `width` pixels wide (segments and joins filled together).
    fn stroke(&mut self, lines: &[Polygon], closed: bool, width: f64, color: [u8; 3]) {
        let half = (width.max(1.0)) / 2.0;
        let mut shapes: Vec<Polygon> = Vec::new();
        for line in lines {
            let mut points = line.clone();
            if closed && points.len() > 2 {
                points.push(points[0]);
            }
            for pair in points.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let len = dx.hypot(dy);
                if len < 1e-9 {
                    continue;
                }
                let (nx, ny) = (-dy / len * half, dx / len * half);
                shapes.push(vec![(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)]);
            }
            if half > 1.0 {
                for p in &points {
                    shapes.push((0..8).map(|k| {
                        let t = k as f64 * std::f64::consts::PI / 4.0;
                        (p.0 + half * t.cos(), p.1 + half * t.sin())
                    }).collect());
                }
            }
        }
        self.fill(&shapes, color, true);
    }
    fn image(&mut self, x: f64, y: f64, w: f64, h: f64, image: &Raster) {
        if image.width == 0 || image.height == 0 || w.abs() < 0.5 || h.abs() < 0.5 {
            return;
        }
        let (x0, x1) = (x.min(x + w).max(0.0) as i64, x.max(x + w).min(f64::from(self.width)) as i64);
        let (y0, y1) = (y.min(y + h).max(0.0) as i64, y.max(y + h).min(f64::from(self.height)) as i64);
        for py in y0..y1 {
            let sy = (((py as f64 + 0.5 - y) / h) * f64::from(image.height)).floor().clamp(0.0, f64::from(image.height - 1)) as u32;
            for px in x0..x1 {
                let sx = (((px as f64 + 0.5 - x) / w) * f64::from(image.width)).floor().clamp(0.0, f64::from(image.width - 1)) as u32;
                let s = ((sy * image.width + sx) * 4) as usize;
                let d = ((py as u32 * self.width + px as u32) * 4) as usize;
                let alpha = f32::from(image.rgba[s + 3]) / 255.0;
                if alpha <= 0.0 {
                    continue;
                }
                for k in 0..3 {
                    self.rgba[d + k] = (f32::from(image.rgba[s + k]) * alpha + f32::from(self.rgba[d + k]) * (1.0 - alpha)).round() as u8;
                }
                self.rgba[d + 3] = self.rgba[d + 3].max(image.rgba[s + 3]);
            }
        }
    }
}

/// Adds `weight` to the pixels a horizontal span [a, b) covers, with partial pixels at its ends.
fn span(coverage: &mut [f32], a: f64, b: f64, weight: f32) {
    let (ia, ib) = (a.floor() as usize, b.floor() as usize);
    if ia == ib {
        if let Some(c) = coverage.get_mut(ia) {
            *c += (b - a) as f32 * weight;
        }
        return;
    }
    if let Some(c) = coverage.get_mut(ia) {
        *c += (1.0 - (a - a.floor())) as f32 * weight;
    }
    for c in coverage.iter_mut().take(ib).skip(ia + 1) {
        *c += weight;
    }
    if let Some(c) = coverage.get_mut(ib) {
        *c += (b - b.floor()) as f32 * weight;
    }
}

fn ellipse(l: f64, t: f64, r: f64, b: f64) -> Polygon {
    let (cx, cy, rx, ry) = ((l + r) / 2.0, (t + b) / 2.0, (r - l).abs() / 2.0, (b - t).abs() / 2.0);
    (0..72).map(|k| {
        let a = k as f64 * std::f64::consts::TAU / 72.0;
        (cx + rx * a.cos(), cy + ry * a.sin())
    }).collect()
}

fn round_rect(l: f64, t: f64, r: f64, b: f64, rx: f64, ry: f64) -> Polygon {
    let (l, r) = (l.min(r), l.max(r));
    let (t, b) = (t.min(b), t.max(b));
    let (rx, ry) = ((rx / 2.0).min((r - l) / 2.0).max(0.0), (ry / 2.0).min((b - t) / 2.0).max(0.0));
    if rx < 0.5 || ry < 0.5 {
        return vec![(l, t), (r, t), (r, b), (l, b)];
    }
    let mut out = Vec::new();
    for (cx, cy, start) in [(r - rx, t + ry, -90.0f64), (r - rx, b - ry, 0.0), (l + rx, b - ry, 90.0), (l + rx, t + ry, 180.0)] {
        for k in 0..=8 {
            let a = (start + k as f64 * 90.0 / 8.0).to_radians();
            out.push((cx + rx * a.cos(), cy + ry * a.sin()));
        }
    }
    out
}

fn bezier(p0: (f64, f64), p1: (f64, f64), p2: (f64, f64), p3: (f64, f64), out: &mut Polygon) {
    for k in 1..=16 {
        let t = k as f64 / 16.0;
        let u = 1.0 - t;
        out.push((
            u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0,
            u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1,
        ));
    }
}

// MARK: - Device context

#[derive(Clone)]
enum Object {
    Pen { color: [u8; 3], width: f64, null: bool },
    Brush { color: [u8; 3], null: bool },
    Font { height: f64, bold: bool, italic: bool, face: String, escapement: f64 },
    Other,
}

#[derive(Clone)]
struct State {
    pen: ([u8; 3], f64, bool),
    brush: ([u8; 3], bool),
    font: (f64, bool, bool, String, f64),
    text_color: [u8; 3],
    text_align: u32,
    nonzero: bool,
    window_org: (f64, f64),
    window_ext: (f64, f64),
    viewport_org: (f64, f64),
    viewport_ext: (f64, f64),
    /// EMF world transform (a, b, c, d, e, f).
    world: [f64; 6],
    position: (f64, f64),
}

impl Default for State {
    fn default() -> Self {
        State {
            pen: ([0, 0, 0], 1.0, false),
            brush: ([255, 255, 255], false),
            font: (12.0, false, false, String::new(), 0.0),
            text_color: [0, 0, 0],
            text_align: 0,
            nonzero: false,
            window_org: (0.0, 0.0),
            window_ext: (1.0, 1.0),
            viewport_org: (0.0, 0.0),
            viewport_ext: (1.0, 1.0),
            world: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            position: (0.0, 0.0),
        }
    }
}

struct Context {
    state: State,
    saved: Vec<State>,
    objects: Vec<Option<Object>>,
    /// Device space (after the window/viewport mapping) to canvas pixels: scale and offset.
    to_canvas: (f64, f64, f64, f64),
    /// Logical units map straight to device units (WMF, or an EMF without a mapping mode).
    mapped: bool,
    path: Option<Vec<(Polygon, bool)>>,
}

impl Context {
    fn new(objects: usize) -> Self {
        Context { state: State::default(), saved: Vec::new(), objects: vec![None; objects.min(65535)], to_canvas: (1.0, 1.0, 0.0, 0.0), mapped: false, path: None }
    }
    fn device(&self, x: f64, y: f64) -> (f64, f64) {
        let s = &self.state;
        let w = s.world;
        let (x, y) = (w[0] * x + w[2] * y + w[4], w[1] * x + w[3] * y + w[5]);
        if self.mapped {
            let sx = if s.window_ext.0.abs() > 1e-9 { s.viewport_ext.0 / s.window_ext.0 } else { 1.0 };
            let sy = if s.window_ext.1.abs() > 1e-9 { s.viewport_ext.1 / s.window_ext.1 } else { 1.0 };
            ((x - s.window_org.0) * sx + s.viewport_org.0, (y - s.window_org.1) * sy + s.viewport_org.1)
        } else {
            (x, y)
        }
    }
    fn pixel(&self, x: f64, y: f64) -> (f64, f64) {
        let (dx, dy) = self.device(x, y);
        let (sx, sy, ox, oy) = self.to_canvas;
        (dx * sx + ox, dy * sy + oy)
    }
    /// Length of `v` logical units in pixels along x.
    fn length(&self, v: f64) -> f64 {
        let (a, _) = self.pixel(0.0, 0.0);
        let (b, _) = self.pixel(v, 0.0);
        (b - a).abs()
    }
    fn height(&self, v: f64) -> f64 {
        let (_, a) = self.pixel(0.0, 0.0);
        let (_, b) = self.pixel(0.0, v);
        (b - a).abs()
    }
    fn select(&mut self, index: u32) {
        if index & 0x8000_0000 != 0 {
            match index & 0x7FFF_FFFF {
                0 => self.state.brush = ([255, 255, 255], false),
                1 => self.state.brush = ([192, 192, 192], false),
                2 => self.state.brush = ([128, 128, 128], false),
                3 => self.state.brush = ([64, 64, 64], false),
                4 => self.state.brush = ([0, 0, 0], false),
                5 => self.state.brush.1 = true,
                6 => self.state.pen = ([255, 255, 255], 1.0, false),
                7 => self.state.pen = ([0, 0, 0], 1.0, false),
                8 => self.state.pen.2 = true,
                _ => {}
            }
            return;
        }
        match self.objects.get(index as usize).cloned().flatten() {
            Some(Object::Pen { color, width, null }) => self.state.pen = (color, width, null),
            Some(Object::Brush { color, null }) => self.state.brush = (color, null),
            Some(Object::Font { height, bold, italic, face, escapement }) => self.state.font = (height, bold, italic, face, escapement),
            _ => {}
        }
    }
    fn store(&mut self, index: usize, object: Object) {
        if index < self.objects.len() {
            self.objects[index] = Some(object);
        }
    }
    /// The lowest free slot (WMF object table).
    fn free_slot(&self) -> usize {
        self.objects.iter().position(Option::is_none).unwrap_or(self.objects.len())
    }
    fn shape(&mut self, canvas: &mut Canvas, polys: Vec<Polygon>, closed: bool, fill: bool) {
        if let Some(path) = &mut self.path {
            path.extend(polys.into_iter().map(|p| (p, closed)));
            return;
        }
        if fill && !self.state.brush.1 {
            canvas.fill(&polys, self.state.brush.0, self.state.nonzero);
        }
        if !self.state.pen.2 {
            let width = self.length(self.state.pen.1).max(1.0);
            canvas.stroke(&polys, closed, width, self.state.pen.0);
        }
    }
    fn points(&self, list: &[(f64, f64)]) -> Polygon {
        list.iter().map(|p| self.pixel(p.0, p.1)).collect()
    }
    fn text(&mut self, canvas: &mut Canvas, x: f64, y: f64, text: &str, dx: Option<&[f64]>) {
        let (height, bold, italic, face_name, escapement) = self.state.font.clone();
        let size = self.height(height.abs()).max(1.0) * if height > 0.0 { 0.8 } else { 1.0 };
        let (face, _, _) = fonts::resolve(&face_name, bold, italic, false);
        let scale = size / face.units_per_em;
        let ascent = f64::from(face.ttf.ascender()) * scale;
        let (px, py) = self.pixel(x, y);
        let align = self.state.text_align;
        let advances: Vec<f64> = match dx {
            Some(list) if list.len() >= text.chars().count() => list.iter().map(|d| self.length(*d)).collect(),
            _ => text.chars().map(|c| face.glyph(c).map_or(size * 0.5, |g| face.advance_em(g) * size)).collect(),
        };
        let total: f64 = advances.iter().sum();
        let start_x = match align & 6 {
            6 => px - total / 2.0,
            2 => px - total,
            _ => px,
        };
        let baseline = match align & 24 {
            24 => py,
            8 => py - f64::from(face.ttf.descender()).abs() * scale,
            _ => py + ascent,
        };
        let angle = -escapement.to_radians() / 10.0;
        let (cos, sin) = (angle.cos(), angle.sin());
        let mut pen = 0.0;
        let mut polys: Vec<Polygon> = Vec::new();
        for (c, advance) in text.chars().zip(advances) {
            if let Some(glyph) = face.glyph(c) {
                let mut outline = Outline { polys: Vec::new(), scale, x: start_x + pen, y: baseline, cos, sin, origin: (start_x, baseline) };
                face.ttf.outline_glyph(ttf_parser::GlyphId(glyph), &mut outline);
                polys.extend(outline.polys);
            }
            pen += advance;
        }
        canvas.fill(&polys, self.state.text_color, true);
    }
}

/// Glyph outlines flattened into polygons in pixels.
struct Outline {
    polys: Vec<Polygon>,
    scale: f64,
    x: f64,
    y: f64,
    cos: f64,
    sin: f64,
    origin: (f64, f64),
}

impl Outline {
    fn at(&self, x: f32, y: f32) -> (f64, f64) {
        let (px, py) = (self.x + f64::from(x) * self.scale, self.y - f64::from(y) * self.scale);
        let (dx, dy) = (px - self.origin.0, py - self.origin.1);
        (self.origin.0 + dx * self.cos - dy * self.sin, self.origin.1 + dx * self.sin + dy * self.cos)
    }
    fn last(&self) -> (f64, f64) {
        self.polys.last().and_then(|p| p.last()).copied().unwrap_or((self.x, self.y))
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.polys.push(vec![p]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        if let Some(poly) = self.polys.last_mut() {
            poly.push(p);
        }
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (p0, p1, p2) = (self.last(), self.at(x1, y1), self.at(x, y));
        if let Some(poly) = self.polys.last_mut() {
            for k in 1..=8 {
                let t = k as f64 / 8.0;
                let u = 1.0 - t;
                poly.push((u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0, u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1));
            }
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (p0, p1, p2, p3) = (self.last(), self.at(x1, y1), self.at(x2, y2), self.at(x, y));
        if let Some(poly) = self.polys.last_mut() {
            bezier(p0, p1, p2, p3, poly);
        }
    }
    fn close(&mut self) {}
}

fn colorref(v: u32) -> [u8; 3] {
    [(v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8]
}

/// A device-independent bitmap (BITMAPINFOHEADER and bits; 1, 4, 8, 16, 24 or 32 bits, or embedded JPEG/PNG).
fn dib(info: &[u8], bits: &[u8]) -> Option<Raster> {
    let size = u32_at(info, 0)? as usize;
    if size < 40 {
        return None;
    }
    let width = i32_at(info, 4)?;
    let height = i32_at(info, 8)?;
    let count = u16_at(info, 14)?;
    let compression = u32_at(info, 16)?;
    if width <= 0 || height == 0 || i64::from(width) * i64::from(height.unsigned_abs()) > 40_000_000 {
        return None;
    }
    if matches!(compression, 4 | 5) {
        let decoded = image::load_from_memory(bits).ok()?.to_rgba8();
        return Some(Raster { width: decoded.width(), height: decoded.height(), rgba: decoded.into_raw() });
    }
    if !matches!(compression, 0 | 3) {
        return None;
    }
    let (w, h) = (width as usize, height.unsigned_abs() as usize);
    let used = u32_at(info, 32).unwrap_or(0) as usize;
    let colors = if count <= 8 { if used > 0 { used.min(256) } else { 1 << count } } else { 0 };
    let masks = if compression == 3 && size == 40 { 12 } else { 0 };
    let palette: Vec<[u8; 3]> = (0..colors).filter_map(|k| info.get(size + masks + k * 4..size + masks + k * 4 + 3)).map(|c| [c[2], c[1], c[0]]).collect();
    let stride = (w * usize::from(count)).div_ceil(32) * 4;
    let mut rgba = vec![255u8; w * h * 4];
    for row in 0..h {
        let src_row = if height > 0 { h - 1 - row } else { row };
        let line = bits.get(src_row * stride..src_row * stride + stride)?;
        for x in 0..w {
            let px: [u8; 3] = match count {
                1 => palette.get(usize::from((line[x / 8] >> (7 - x % 8)) & 1)).copied().unwrap_or([0, 0, 0]),
                4 => palette.get(usize::from((line[x / 2] >> if x % 2 == 0 { 4 } else { 0 }) & 15)).copied().unwrap_or([0, 0, 0]),
                8 => palette.get(usize::from(line[x])).copied().unwrap_or([0, 0, 0]),
                16 => {
                    let v = u16::from_le_bytes([line[x * 2], line[x * 2 + 1]]);
                    [((v >> 10 & 31) * 255 / 31) as u8, ((v >> 5 & 31) * 255 / 31) as u8, ((v & 31) * 255 / 31) as u8]
                }
                24 => [line[x * 3 + 2], line[x * 3 + 1], line[x * 3]],
                32 => [line[x * 4 + 2], line[x * 4 + 1], line[x * 4]],
                _ => return None,
            };
            rgba[(row * w + x) * 4..(row * w + x) * 4 + 3].copy_from_slice(&px);
        }
    }
    Some(Raster { width: w as u32, height: h as u32, rgba })
}

// MARK: - EMF

fn emf(data: &[u8], canvas: &mut Canvas) -> Option<()> {
    let bounds = [i32_at(data, 8)?, i32_at(data, 12)?, i32_at(data, 16)?, i32_at(data, 20)?].map(f64::from);
    let objects = usize::from(u16_at(data, 52)?);
    let mut ctx = Context::new(objects.max(16));
    // The picture's device bounds fill the canvas; without usable bounds, the drawn points do.
    let (bw, bh) = (bounds[2] - bounds[0] + 1.0, bounds[3] - bounds[1] + 1.0);
    let extent = if bw > 1.0 && bh > 1.0 { Some((bounds[0], bounds[1], bw, bh)) } else { measure(data, &mut ctx, true) };
    let (x, y, w, h) = extent?;
    ctx = Context::new(objects.max(16));
    ctx.to_canvas = (f64::from(canvas.width) / w, f64::from(canvas.height) / h, -x * f64::from(canvas.width) / w, -y * f64::from(canvas.height) / h);
    play_emf(data, &mut ctx, Some(canvas));
    Some(())
}

/// Bounds of the points an EMF draws, in device units (when its header gives none).
fn measure(data: &[u8], ctx: &mut Context, emf: bool) -> Option<(f64, f64, f64, f64)> {
    let mut points = Vec::new();
    if emf {
        play_emf_points(data, ctx, &mut points);
    }
    let (l, t) = points.iter().fold((f64::INFINITY, f64::INFINITY), |a, p: &(f64, f64)| (a.0.min(p.0), a.1.min(p.1)));
    let (r, b) = points.iter().fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| (a.0.max(p.0), a.1.max(p.1)));
    (r > l && b > t).then_some((l, t, r - l, b - t))
}

fn play_emf_points(data: &[u8], ctx: &mut Context, out: &mut Vec<(f64, f64)>) {
    ctx.to_canvas = (1.0, 1.0, 0.0, 0.0);
    let mut at = 0;
    while at + 8 <= data.len() {
        let (Some(kind), Some(size)) = (u32_at(data, at), u32_at(data, at + 4)) else { break };
        let size = size as usize;
        if size < 8 || at + size > data.len() || kind == 14 {
            break;
        }
        let r = &data[at..at + size];
        match kind {
            9 | 10 | 11 | 12 | 17 | 35 | 36 => state_record(kind, r, ctx),
            3 | 4 | 2 | 86 | 87 | 85 => {
                for p in emf_points(r, matches!(kind, 85..=87), 24) {
                    out.push(ctx.pixel(p.0, p.1));
                }
            }
            42 | 43 | 44 => {
                if let (Some(l), Some(t), Some(rr), Some(b)) = (i32_at(r, 8), i32_at(r, 12), i32_at(r, 16), i32_at(r, 20)) {
                    out.push(ctx.pixel(f64::from(l), f64::from(t)));
                    out.push(ctx.pixel(f64::from(rr), f64::from(b)));
                }
            }
            _ => {}
        }
        at += size;
    }
}

/// Points of a poly record: count at 24 (after the bounds), then 32- or 16-bit pairs.
fn emf_points(r: &[u8], short: bool, count_at: usize) -> Vec<(f64, f64)> {
    let n = u32_at(r, count_at).unwrap_or(0) as usize;
    let start = count_at + 4;
    (0..n.min(1 << 20))
        .map_while(|k| {
            if short {
                Some((f64::from(i16_at(r, start + k * 4)?), f64::from(i16_at(r, start + k * 4 + 2)?)))
            } else {
                Some((f64::from(i32_at(r, start + k * 8)?), f64::from(i32_at(r, start + k * 8 + 4)?)))
            }
        })
        .collect()
}

fn state_record(kind: u32, r: &[u8], ctx: &mut Context) {
    let pair = |at: usize| (f64::from(i32_at(r, at).unwrap_or(0)), f64::from(i32_at(r, at + 4).unwrap_or(0)));
    match kind {
        9 => {
            ctx.state.window_ext = pair(8);
            ctx.mapped = true;
        }
        10 => {
            ctx.state.window_org = pair(8);
            ctx.mapped = true;
        }
        11 => {
            ctx.state.viewport_ext = pair(8);
            ctx.mapped = true;
        }
        12 => {
            ctx.state.viewport_org = pair(8);
            ctx.mapped = true;
        }
        17 => {
            // MM_TEXT keeps one logical unit per device unit; the others are set by the extents.
            if u32_at(r, 8) == Some(1) {
                ctx.mapped = false;
            }
        }
        35 => {
            if let Some(m) = (0..6).map(|k| f32_at(r, 8 + k * 4)).collect::<Option<Vec<f64>>>() {
                ctx.state.world = [m[0], m[1], m[2], m[3], m[4], m[5]];
            }
        }
        36 => {
            let Some(m) = (0..6).map(|k| f32_at(r, 8 + k * 4)).collect::<Option<Vec<f64>>>() else { return };
            let w = ctx.state.world;
            match u32_at(r, 32) {
                Some(1) => ctx.state.world = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                Some(2) => {
                    ctx.state.world = [
                        m[0] * w[0] + m[1] * w[2],
                        m[0] * w[1] + m[1] * w[3],
                        m[2] * w[0] + m[3] * w[2],
                        m[2] * w[1] + m[3] * w[3],
                        m[4] * w[0] + m[5] * w[2] + w[4],
                        m[4] * w[1] + m[5] * w[3] + w[5],
                    ]
                }
                Some(3) => {
                    ctx.state.world = [
                        w[0] * m[0] + w[1] * m[2],
                        w[0] * m[1] + w[1] * m[3],
                        w[2] * m[0] + w[3] * m[2],
                        w[2] * m[1] + w[3] * m[3],
                        w[4] * m[0] + w[5] * m[2] + m[4],
                        w[4] * m[1] + w[5] * m[3] + m[5],
                    ]
                }
                Some(4) => ctx.state.world = [m[0], m[1], m[2], m[3], m[4], m[5]],
                _ => {}
            }
        }
        _ => {}
    }
}

fn play_emf(data: &[u8], ctx: &mut Context, mut canvas: Option<&mut Canvas>) {
    let mut at = 0;
    let mut records = 0;
    while at + 8 <= data.len() && records < 1_000_000 {
        records += 1;
        let (Some(kind), Some(size)) = (u32_at(data, at), u32_at(data, at + 4)) else { break };
        let size = size as usize;
        if size < 8 || at + size > data.len() || kind == 14 {
            break;
        }
        let r = &data[at..at + size];
        at += size;
        let Some(canvas) = canvas.as_deref_mut() else { continue };
        match kind {
            9 | 10 | 11 | 12 | 17 | 35 | 36 => state_record(kind, r, ctx),
            19 => ctx.state.nonzero = u32_at(r, 8) == Some(2),
            22 => ctx.state.text_align = u32_at(r, 8).unwrap_or(0),
            24 => ctx.state.text_color = colorref(u32_at(r, 8).unwrap_or(0)),
            33 => ctx.saved.push(ctx.state.clone()),
            34 => {
                if let Some(s) = ctx.saved.pop() {
                    ctx.state = s;
                }
            }
            37 => ctx.select(u32_at(r, 8).unwrap_or(u32::MAX)),
            38 => {
                // EMR_CREATEPEN: index, style, width (point), colour.
                let (index, style, width, color) = (u32_at(r, 8).unwrap_or(0), u32_at(r, 12).unwrap_or(0), i32_at(r, 16).unwrap_or(1), u32_at(r, 24).unwrap_or(0));
                ctx.store(index as usize, Object::Pen { color: colorref(color), width: f64::from(width.max(1)), null: style & 0xF == 5 });
            }
            95 => {
                // EMR_EXTCREATEPEN: index, offsets, then LOGPEN_EX style, width, brush style, colour.
                let (index, style, width, color) = (u32_at(r, 8).unwrap_or(0), u32_at(r, 24).unwrap_or(0), u32_at(r, 28).unwrap_or(1), u32_at(r, 36).unwrap_or(0));
                ctx.store(index as usize, Object::Pen { color: colorref(color), width: f64::from(width.max(1)), null: style & 0xF == 5 });
            }
            39 => {
                let (index, style, color) = (u32_at(r, 8).unwrap_or(0), u32_at(r, 12).unwrap_or(0), u32_at(r, 16).unwrap_or(0));
                ctx.store(index as usize, Object::Brush { color: colorref(color), null: style == 1 });
            }
            40 => {
                let index = u32_at(r, 8).unwrap_or(u32::MAX) as usize;
                if index < ctx.objects.len() {
                    ctx.objects[index] = None;
                }
            }
            82 => {
                // EMR_EXTCREATEFONTINDIRECTW: index, LOGFONTW.
                let index = u32_at(r, 8).unwrap_or(0) as usize;
                let height = f64::from(i32_at(r, 12).unwrap_or(-12));
                let escapement = f64::from(i32_at(r, 20).unwrap_or(0));
                let weight = i32_at(r, 28).unwrap_or(400);
                let italic = r.get(32).is_some_and(|v| *v != 0);
                let face: String = char::decode_utf16((0..32).map_while(|k| u16_at(r, 40 + k * 2)).take_while(|c| *c != 0)).filter_map(Result::ok).collect();
                ctx.store(index, Object::Font { height, bold: weight >= 600, italic, face, escapement });
            }
            27 => ctx.state.position = (f64::from(i32_at(r, 8).unwrap_or(0)), f64::from(i32_at(r, 12).unwrap_or(0))),
            54 => {
                let to = (f64::from(i32_at(r, 8).unwrap_or(0)), f64::from(i32_at(r, 12).unwrap_or(0)));
                let from = ctx.state.position;
                ctx.state.position = to;
                if let Some(path) = &mut ctx.path {
                    let line = vec![ctx_pixel(&ctx.state, ctx.to_canvas, ctx.mapped, from), ctx_pixel(&ctx.state, ctx.to_canvas, ctx.mapped, to)];
                    path.push((line, false));
                } else if !ctx.state.pen.2 {
                    let line = ctx.points(&[from, to]);
                    let width = ctx.length(ctx.state.pen.1).max(1.0);
                    canvas.stroke(&[line], false, width, ctx.state.pen.0);
                }
            }
            2 | 3 | 4 | 5 | 6 | 85 | 86 | 87 | 88 | 89 => {
                let short = kind >= 85;
                let base = if short { kind - 83 } else { kind };
                let mut pts = emf_points(r, short, 24);
                if matches!(base, 5 | 6) {
                    pts.insert(0, ctx.state.position);
                }
                if let Some(last) = pts.last() {
                    ctx.state.position = *last;
                }
                let curve = matches!(base, 2 | 5);
                let mut poly: Polygon = Vec::new();
                if curve && pts.len() >= 4 {
                    let px = ctx.points(&pts);
                    poly.push(px[0]);
                    let mut k = 1;
                    while k + 2 < px.len() {
                        bezier(*poly.last().expect("a point"), px[k], px[k + 1], px[k + 2], &mut poly);
                        k += 3;
                    }
                } else {
                    poly = ctx.points(&pts);
                }
                let closed = base == 3;
                ctx.shape(canvas, vec![poly], closed, closed);
            }
            7 | 8 | 90 | 91 => {
                let short = kind >= 90;
                let polygon = matches!(kind, 8 | 91);
                let groups = u32_at(r, 24).unwrap_or(0) as usize;
                let counts: Vec<usize> = (0..groups.min(1 << 16)).map_while(|k| u32_at(r, 32 + k * 4).map(|v| v as usize)).collect();
                let mut at = 32 + groups * 4;
                let mut polys = Vec::new();
                for n in counts {
                    let pts: Vec<(f64, f64)> = (0..n.min(1 << 20))
                        .map_while(|k| {
                            if short {
                                Some((f64::from(i16_at(r, at + k * 4)?), f64::from(i16_at(r, at + k * 4 + 2)?)))
                            } else {
                                Some((f64::from(i32_at(r, at + k * 8)?), f64::from(i32_at(r, at + k * 8 + 4)?)))
                            }
                        })
                        .collect();
                    at += n * if short { 4 } else { 8 };
                    polys.push(ctx.points(&pts));
                }
                ctx.shape(canvas, polys, polygon, polygon);
            }
            42 | 43 | 44 => {
                let v: Vec<f64> = (0..4).map(|k| f64::from(i32_at(r, 8 + k * 4).unwrap_or(0))).collect();
                let (a, b) = (ctx.pixel(v[0], v[1]), ctx.pixel(v[2], v[3]));
                let poly = match kind {
                    42 => ellipse(a.0, a.1, b.0, b.1),
                    43 => vec![(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1)],
                    _ => {
                        let (rx, ry) = (ctx.length(f64::from(i32_at(r, 24).unwrap_or(0))), ctx.height(f64::from(i32_at(r, 28).unwrap_or(0))));
                        round_rect(a.0, a.1, b.0, b.1, rx, ry)
                    }
                };
                ctx.shape(canvas, vec![poly], true, true);
            }
            59 => ctx.path = Some(Vec::new()),
            60 => {}
            61 => {
                if let Some(path) = &mut ctx.path {
                    if let Some(last) = path.last_mut() {
                        last.1 = true;
                    }
                }
            }
            62..=64 => {
                if let Some(path) = ctx.path.take() {
                    let closed = path.iter().all(|p| p.1) || kind != 64;
                    let polys: Vec<Polygon> = path.into_iter().map(|p| p.0).collect();
                    if kind != 64 && !ctx.state.brush.1 {
                        canvas.fill(&polys, ctx.state.brush.0, ctx.state.nonzero);
                    }
                    if kind != 62 && !ctx.state.pen.2 {
                        let width = ctx.length(ctx.state.pen.1).max(1.0);
                        canvas.stroke(&polys, closed, width, ctx.state.pen.0);
                    }
                }
            }
            83 | 84 => {
                // EMR_EXTTEXTOUTA/W: bounds, mode, scales, then EMRTEXT: reference point, count, string offset, options,
                // rectangle, dx offset.
                let reference = (f64::from(i32_at(r, 36).unwrap_or(0)), f64::from(i32_at(r, 40).unwrap_or(0)));
                let count = u32_at(r, 44).unwrap_or(0) as usize;
                let offset = u32_at(r, 48).unwrap_or(0) as usize;
                let dx_offset = u32_at(r, 72).unwrap_or(0) as usize;
                let text: String = if kind == 84 {
                    char::decode_utf16((0..count.min(4096)).map_while(|k| u16_at(r, offset + k * 2))).map(|c| c.unwrap_or('\u{FFFD}')).collect()
                } else {
                    r.get(offset..offset + count.min(4096)).map(|b| b.iter().map(|c| char::from(*c)).collect()).unwrap_or_default()
                };
                let dx: Vec<f64> = if dx_offset > 0 { (0..count.min(4096)).map_while(|k| i32_at(r, dx_offset + k * 4)).map(f64::from).collect() } else { Vec::new() };
                ctx.text(canvas, reference.0, reference.1, &text, (!dx.is_empty()).then_some(&dx[..]));
            }
            81 => {
                // EMR_STRETCHDIBITS: destination x, y, source rectangle, header and bits offsets, destination size.
                let (x, y) = (f64::from(i32_at(r, 24).unwrap_or(0)), f64::from(i32_at(r, 28).unwrap_or(0)));
                let (off_bmi, cb_bmi, off_bits, cb_bits) = (u32_at(r, 48).unwrap_or(0) as usize, u32_at(r, 52).unwrap_or(0) as usize, u32_at(r, 56).unwrap_or(0) as usize, u32_at(r, 60).unwrap_or(0) as usize);
                let (w, h) = (f64::from(i32_at(r, 72).unwrap_or(0)), f64::from(i32_at(r, 76).unwrap_or(0)));
                if let (Some(info), Some(bits)) = (r.get(off_bmi..off_bmi + cb_bmi), r.get(off_bits..off_bits + cb_bits)) {
                    if let Some(image) = dib(info, bits) {
                        let (a, b) = (ctx.pixel(x, y), ctx.pixel(x + w, y + h));
                        canvas.image(a.0, a.1, b.0 - a.0, b.1 - a.1, &image);
                    }
                }
            }
            76 | 77 => {
                // EMR_BITBLT / EMR_STRETCHBLT with a source bitmap.
                let (x, y, w, h) = (i32_at(r, 24), i32_at(r, 28), i32_at(r, 32), i32_at(r, 36));
                let (off_bmi, cb_bmi, off_bits, cb_bits) = (u32_at(r, 84).unwrap_or(0) as usize, u32_at(r, 88).unwrap_or(0) as usize, u32_at(r, 92).unwrap_or(0) as usize, u32_at(r, 96).unwrap_or(0) as usize);
                if let (Some(x), Some(y), Some(w), Some(h)) = (x, y, w, h) {
                    if cb_bmi > 0 {
                        if let (Some(info), Some(bits)) = (r.get(off_bmi..off_bmi + cb_bmi), r.get(off_bits..off_bits + cb_bits)) {
                            if let Some(image) = dib(info, bits) {
                                let (a, b) = (ctx.pixel(f64::from(x), f64::from(y)), ctx.pixel(f64::from(x + w), f64::from(y + h)));
                                canvas.image(a.0, a.1, b.0 - a.0, b.1 - a.1, &image);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn ctx_pixel(state: &State, to_canvas: (f64, f64, f64, f64), mapped: bool, p: (f64, f64)) -> (f64, f64) {
    let ctx = Context { state: state.clone(), saved: Vec::new(), objects: Vec::new(), to_canvas, mapped, path: None };
    ctx.pixel(p.0, p.1)
}

// MARK: - WMF

fn wmf(data: &[u8], canvas: &mut Canvas) -> Option<()> {
    let placeable = u32_at(data, 0) == Some(0x9AC6_CDD7);
    let header = if placeable { 22 } else { 0 };
    let objects = usize::from(u16_at(data, header + 10)?);
    let mut start = header + usize::from(u16_at(data, header + 2)?) * 2;
    let bbox = placeable.then(|| [i16_at(data, 6), i16_at(data, 8), i16_at(data, 10), i16_at(data, 12)]);
    // The window the picture sets, else the placeable bounds.
    let mut window: Option<(f64, f64, f64, f64)> = None;
    let mut org = (0.0, 0.0);
    let mut at = start;
    while at + 6 <= data.len() {
        let size = u32_at(data, at)? as usize * 2;
        let function = u16_at(data, at + 4)?;
        if size < 6 || function == 0 {
            break;
        }
        match function {
            0x020B => org = (f64::from(i16_at(data, at + 8)?), f64::from(i16_at(data, at + 6)?)),
            0x020C if window.is_none() => {
                let (w, h) = (f64::from(i16_at(data, at + 8)?), f64::from(i16_at(data, at + 6)?));
                window = Some((org.0, org.1, w, h));
            }
            _ => {}
        }
        at += size;
    }
    let extent = window.filter(|w| w.2.abs() > 0.0 && w.3.abs() > 0.0).or_else(|| {
        let b = bbox?;
        let (l, t, r, bt) = (f64::from(b[0]?), f64::from(b[1]?), f64::from(b[2]?), f64::from(b[3]?));
        (r > l && bt > t).then_some((l, t, r - l, bt - t))
    })?;
    let mut ctx = Context::new(objects.max(16));
    ctx.to_canvas = (f64::from(canvas.width) / extent.2, f64::from(canvas.height) / extent.3, -extent.0 * f64::from(canvas.width) / extent.2, -extent.1 * f64::from(canvas.height) / extent.3);
    let mut records = 0;
    while start + 6 <= data.len() && records < 1_000_000 {
        records += 1;
        let size = u32_at(data, start)? as usize * 2;
        let function = u16_at(data, start + 4)?;
        if size < 6 || start + size > data.len() || function == 0 {
            break;
        }
        let r = &data[start..start + size];
        start += size;
        let p = |k: usize| f64::from(i16_at(r, 6 + k * 2).unwrap_or(0));
        match function {
            0x0209 => ctx.state.text_color = colorref(u32_at(r, 6).unwrap_or(0)),
            0x0106 => ctx.state.nonzero = u16_at(r, 6) == Some(2),
            0x012E => ctx.state.text_align = u32::from(u16_at(r, 6).unwrap_or(0)),
            0x001E => ctx.saved.push(ctx.state.clone()),
            0x0127 => {
                if let Some(s) = ctx.saved.pop() {
                    ctx.state = s;
                }
            }
            0x02FA => {
                let slot = ctx.free_slot();
                let style = u16_at(r, 6).unwrap_or(0);
                ctx.store(slot, Object::Pen { color: colorref(u32_at(r, 12).unwrap_or(0)), width: p(1).max(1.0), null: style & 0xF == 5 });
            }
            0x02FC => {
                let slot = ctx.free_slot();
                ctx.store(slot, Object::Brush { color: colorref(u32_at(r, 8).unwrap_or(0)), null: u16_at(r, 6) == Some(1) });
            }
            0x02FB => {
                let slot = ctx.free_slot();
                let face: String = r.get(24..56).map(|b| b.iter().take_while(|c| **c != 0).map(|c| char::from(*c)).collect()).unwrap_or_default();
                ctx.store(slot, Object::Font { height: p(0), bold: p(4) >= 600.0, italic: r.get(16).is_some_and(|v| *v != 0), face, escapement: p(2) });
            }
            0x00F7 | 0x01F9 | 0x0142 | 0x06FF => {
                let slot = ctx.free_slot();
                ctx.store(slot, Object::Other);
            }
            0x012D => ctx.select(u32::from(u16_at(r, 6).unwrap_or(u16::MAX))),
            0x01F0 => {
                let index = usize::from(u16_at(r, 6).unwrap_or(u16::MAX));
                if index < ctx.objects.len() {
                    ctx.objects[index] = None;
                }
            }
            0x0214 => ctx.state.position = (p(1), p(0)),
            0x0213 => {
                let to = (p(1), p(0));
                let line = ctx.points(&[ctx.state.position, to]);
                ctx.state.position = to;
                if !ctx.state.pen.2 {
                    let width = ctx.length(ctx.state.pen.1).max(1.0);
                    canvas.stroke(&[line], false, width, ctx.state.pen.0);
                }
            }
            0x0324 | 0x0325 => {
                let n = usize::from(u16_at(r, 6).unwrap_or(0));
                let pts: Vec<(f64, f64)> = (0..n).map_while(|k| Some((f64::from(i16_at(r, 8 + k * 4)?), f64::from(i16_at(r, 10 + k * 4)?)))).collect();
                let polygon = function == 0x0324;
                let poly = ctx.points(&pts);
                ctx.shape(canvas, vec![poly], polygon, polygon);
            }
            0x0538 => {
                let groups = usize::from(u16_at(r, 6).unwrap_or(0));
                let counts: Vec<usize> = (0..groups).map_while(|k| u16_at(r, 8 + k * 2).map(usize::from)).collect();
                let mut at = 8 + groups * 2;
                let mut polys = Vec::new();
                for n in counts {
                    let pts: Vec<(f64, f64)> = (0..n).map_while(|k| Some((f64::from(i16_at(r, at + k * 4)?), f64::from(i16_at(r, at + k * 4 + 2)?)))).collect();
                    at += n * 4;
                    polys.push(ctx.points(&pts));
                }
                ctx.shape(canvas, polys, true, true);
            }
            0x041B | 0x0418 | 0x061C => {
                let off = if function == 0x061C { 2 } else { 0 };
                let (b, rr, t, l) = (p(off), p(off + 1), p(off + 2), p(off + 3));
                let (a, z) = (ctx.pixel(l, t), ctx.pixel(rr, b));
                let poly = match function {
                    0x0418 => ellipse(a.0, a.1, z.0, z.1),
                    0x041B => vec![(a.0, a.1), (z.0, a.1), (z.0, z.1), (a.0, z.1)],
                    _ => round_rect(a.0, a.1, z.0, z.1, ctx.length(p(1)), ctx.height(p(0))),
                };
                ctx.shape(canvas, vec![poly], true, true);
            }
            0x0521 => {
                let n = usize::from(u16_at(r, 6).unwrap_or(0));
                let text: String = r.get(8..8 + n).map(|b| b.iter().map(|c| char::from(*c)).collect()).unwrap_or_default();
                let at = 8 + n.next_multiple_of(2);
                let (y, x) = (f64::from(i16_at(r, at).unwrap_or(0)), f64::from(i16_at(r, at + 2).unwrap_or(0)));
                ctx.text(canvas, x, y, &text, None);
            }
            0x0A32 => {
                let (y, x) = (p(0), p(1));
                let n = usize::from(u16_at(r, 10).unwrap_or(0));
                let options = u16_at(r, 12).unwrap_or(0);
                let at = 14 + if options & 0x0006 != 0 { 8 } else { 0 };
                let text: String = r.get(at..at + n).map(|b| b.iter().map(|c| char::from(*c)).collect()).unwrap_or_default();
                let dx_at = at + n.next_multiple_of(2);
                let dx: Vec<f64> = (0..n).map_while(|k| i16_at(r, dx_at + k * 2)).map(f64::from).collect();
                ctx.text(canvas, x, y, &text, (dx.len() == n && n > 0).then_some(&dx[..]));
            }
            0x0F43 | 0x0B41 | 0x0940 => {
                // STRETCHDIB has a usage word before the sizes; DIBBITBLT has no source size.
                let (dib_at, (h, w, y, x)) = match function {
                    0x0F43 => (6 + 4 + 2 + 8 + 8, (p(7), p(8), p(9), p(10))),
                    0x0B41 => (6 + 4 + 8 + 8, (p(6), p(7), p(8), p(9))),
                    _ => (6 + 4 + 4 + 8, (p(4), p(5), p(6), p(7))),
                };
                if let Some(info) = r.get(dib_at..) {
                    let header = u32_at(info, 0).unwrap_or(40) as usize;
                    let count = u16_at(info, 14).unwrap_or(24);
                    let used = u32_at(info, 32).unwrap_or(0) as usize;
                    let colors = if count <= 8 { if used > 0 { used } else { 1 << count } } else { 0 };
                    let bits = info.get(header + colors * 4..).unwrap_or(&[]);
                    if let Some(image) = dib(info, bits) {
                        let (a, b) = (ctx.pixel(x, y), ctx.pixel(x + w, y + h));
                        canvas.image(a.0, a.1, b.0 - a.0, b.1 - a.1, &image);
                    }
                }
            }
            _ => {}
        }
    }
    Some(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An EMF with device bounds 0..99 × 0..49: a green rectangle on the left half.
    pub(crate) fn sample_emf() -> Vec<u8> {
        let record = |kind: u32, values: &[i32]| {
            let mut r = Vec::new();
            r.extend(kind.to_le_bytes());
            r.extend(((8 + values.len() * 4) as u32).to_le_bytes());
            for v in values {
                r.extend(v.to_le_bytes());
            }
            r
        };
        let mut body = Vec::new();
        body.extend(record(39, &[1, 0, 0x0000_C000, 0])); // CreateBrushIndirect(1): solid green
        body.extend(record(37, &[1])); // SelectObject(1)
        body.extend(record(37, &[0x8000_0008u32 as i32])); // SelectObject(NULL_PEN)
        body.extend(record(43, &[5, 5, 45, 45])); // Rectangle
        body.extend(record(14, &[0, 16, 20])); // EOF
        let mut header = record(1, &[0, 0, 99, 49, 0, 0, 2645, 1322, 0x464D_4520, 0x0001_0000, 0, 6, 2, 0, 0, 0, 1920, 1080, 508, 286]);
        let total = (header.len() + body.len()) as i32;
        header[48..52].copy_from_slice(&total.to_le_bytes());
        header.extend(body);
        header
    }

    #[test]
    fn emf_shapes_fill_the_device_bounds() {
        let data = sample_emf();
        assert!(is_metafile(&data));
        let raster = render(&data, 100.0, 50.0).unwrap();
        let px = |x: u32, y: u32| &raster.rgba[((y * raster.width + x) * 4) as usize..((y * raster.width + x) * 4 + 4) as usize];
        assert_eq!(px(50, 50), &[0, 192, 0, 255], "inside the rectangle");
        assert_eq!(px(150, 50)[3], 0, "right of it stays transparent");
    }

    /// A WMF with a placeable header: a red filled rectangle and a blue ellipse on a 100 × 50 window.
    pub(crate) fn sample_wmf() -> Vec<u8> {
        let mut records: Vec<Vec<u16>> = Vec::new();
        records.push(vec![0x020B, 0, 0]); // SetWindowOrg(0, 0)
        records.push(vec![0x020C, 50, 100]); // SetWindowExt(y=50, x=100)
        records.push(vec![0x02FC, 0, 0x00FF, 0x0000, 0]); // CreateBrushIndirect solid red
        records.push(vec![0x012D, 0]); // SelectObject(0)
        records.push(vec![0x02FA, 5, 0, 0, 0, 0]); // CreatePenIndirect null
        records.push(vec![0x012D, 1]);
        records.push(vec![0x041B, 40, 45, 10, 5]); // Rectangle(bottom 40, right 45, top 10, left 5)
        records.push(vec![0x02FC, 0, 0x0000, 0x00FF, 0]); // blue brush (slot 2)
        records.push(vec![0x012D, 2]);
        records.push(vec![0x0418, 45, 95, 5, 55]); // Ellipse
        let mut body = Vec::new();
        for r in &records {
            let size = (r.len() + 2) as u32;
            body.extend(size.to_le_bytes());
            for w in r {
                body.extend(w.to_le_bytes());
            }
        }
        body.extend(3u32.to_le_bytes());
        body.extend(0u16.to_le_bytes());
        let mut out = Vec::new();
        out.extend(0x9AC6_CDD7u32.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        for v in [0i16, 0, 100, 50] {
            out.extend(v.to_le_bytes());
        }
        out.extend(1440u16.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        let checksum = out.chunks(2).take(10).fold(0u16, |a, c| a ^ u16::from_le_bytes([c[0], c[1]]));
        out.extend(checksum.to_le_bytes());
        let words = (9 + body.len() / 2) as u32;
        for v in [1u16, 9, 0x0300] {
            out.extend(v.to_le_bytes());
        }
        out.extend(words.to_le_bytes());
        out.extend(3u16.to_le_bytes()); // objects
        out.extend(8u32.to_le_bytes()); // largest record
        out.extend(0u16.to_le_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn wmf_shapes_are_drawn_where_the_window_puts_them() {
        let data = sample_wmf();
        assert!(is_metafile(&data));
        let raster = render(&data, 100.0, 50.0).unwrap();
        assert_eq!((raster.width, raster.height), (200, 100));
        let px = |x: u32, y: u32| &raster.rgba[((y * raster.width + x) * 4) as usize..((y * raster.width + x) * 4 + 4) as usize];
        assert_eq!(px(50, 50), &[255, 0, 0, 255], "inside the rectangle");
        assert_eq!(px(150, 50), &[0, 0, 255, 255], "inside the ellipse");
        assert_eq!(px(2, 2)[3], 0, "outside every shape stays transparent");
    }
}
