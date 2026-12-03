//! Shapes as path segments in millimetres: regular polygons, stars, scalloped ovals, tags, pen paths (SVG path
//! data), repeating patterns and affine transforms. Every output backend draws these same segments.
use std::f64::consts::{PI, TAU};

use crate::design::Pattern;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Seg {
    M(f64, f64),
    L(f64, f64),
    C(f64, f64, f64, f64, f64, f64),
    Z,
}

/// a b c d e f: x' = a·x + c·y + e, y' = b·x + d·y + f.
pub(crate) type Matrix = [f64; 6];

pub(crate) fn apply(m: &Matrix, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// `outer` after `inner`: first `inner`, then `outer`.
#[cfg(test)]
pub(crate) fn multiply(outer: &Matrix, inner: &Matrix) -> Matrix {
    [
        outer[0] * inner[0] + outer[2] * inner[1],
        outer[1] * inner[0] + outer[3] * inner[1],
        outer[0] * inner[2] + outer[2] * inner[3],
        outer[1] * inner[2] + outer[3] * inner[3],
        outer[0] * inner[4] + outer[2] * inner[5] + outer[4],
        outer[1] * inner[4] + outer[3] * inner[5] + outer[5],
    ]
}

#[cfg(test)]
pub(crate) fn invert(m: &Matrix) -> Option<Matrix> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-12 {
        return None;
    }
    let (a, b, c, d) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}

/// Rotation by `degrees` clockwise (y down) around (cx, cy).
pub(crate) fn rotation(degrees: f64, cx: f64, cy: f64) -> Matrix {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [cos, sin, -sin, cos, cx - cos * cx + sin * cy, cy - sin * cx - cos * cy]
}

pub(crate) fn transform(segs: &[Seg], m: &Matrix) -> Vec<Seg> {
    segs.iter()
        .map(|s| match *s {
            Seg::M(x, y) => {
                let (x, y) = apply(m, x, y);
                Seg::M(x, y)
            }
            Seg::L(x, y) => {
                let (x, y) = apply(m, x, y);
                Seg::L(x, y)
            }
            Seg::C(a, b, c, d, x, y) => {
                let (a, b) = apply(m, a, b);
                let (c, d) = apply(m, c, d);
                let (x, y) = apply(m, x, y);
                Seg::C(a, b, c, d, x, y)
            }
            Seg::Z => Seg::Z,
        })
        .collect()
}

/// Bounding box of the points (control points included): (x, y, w, h).
pub(crate) fn extent(segs: &[Seg]) -> Option<(f64, f64, f64, f64)> {
    let mut b = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut add = |x: f64, y: f64| {
        b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
    };
    for s in segs {
        match *s {
            Seg::M(x, y) | Seg::L(x, y) => add(x, y),
            Seg::C(a, c, d, e, x, y) => {
                add(a, c);
                add(d, e);
                add(x, y);
            }
            Seg::Z => {}
        }
    }
    b.0.is_finite().then_some((b.0, b.1, b.2 - b.0, b.3 - b.1))
}

const K: f64 = 0.552_284_75;

pub(crate) fn rect(x: f64, y: f64, w: f64, h: f64) -> [Seg; 5] {
    [Seg::M(x, y), Seg::L(x + w, y), Seg::L(x + w, y + h), Seg::L(x, y + h), Seg::Z]
}

pub(crate) fn ellipse(x: f64, y: f64, w: f64, h: f64) -> Vec<Seg> {
    let (rx, ry) = (w / 2.0, h / 2.0);
    let (cx, cy) = (x + rx, y + ry);
    let (ox, oy) = (rx * K, ry * K);
    vec![
        Seg::M(cx + rx, cy),
        Seg::C(cx + rx, cy + oy, cx + ox, cy + ry, cx, cy + ry),
        Seg::C(cx - ox, cy + ry, cx - rx, cy + oy, cx - rx, cy),
        Seg::C(cx - rx, cy - oy, cx - ox, cy - ry, cx, cy - ry),
        Seg::C(cx + ox, cy - ry, cx + rx, cy - oy, cx + rx, cy),
        Seg::Z,
    ]
}

pub(crate) fn rounded_rect(x: f64, y: f64, w: f64, h: f64, radius: f64) -> Vec<Seg> {
    let r = radius.max(0.0).min(w / 2.0).min(h / 2.0);
    if r < 0.01 {
        return rect(x, y, w, h).to_vec();
    }
    let o = r * (1.0 - K);
    vec![
        Seg::M(x + r, y),
        Seg::L(x + w - r, y),
        Seg::C(x + w - o, y, x + w, y + o, x + w, y + r),
        Seg::L(x + w, y + h - r),
        Seg::C(x + w, y + h - o, x + w - o, y + h, x + w - r, y + h),
        Seg::L(x + r, y + h),
        Seg::C(x + o, y + h, x, y + h - o, x, y + h - r),
        Seg::L(x, y + r),
        Seg::C(x, y + o, x + o, y, x + r, y),
        Seg::Z,
    ]
}

fn closed(points: &[(f64, f64)]) -> Vec<Seg> {
    let mut out = Vec::with_capacity(points.len() + 1);
    for (i, (x, y)) in points.iter().enumerate() {
        out.push(if i == 0 { Seg::M(*x, *y) } else { Seg::L(*x, *y) });
    }
    out.push(Seg::Z);
    out
}

/// A regular polygon, first corner straight up, stretched to the box.
pub(crate) fn polygon(x: f64, y: f64, w: f64, h: f64, sides: u8) -> Vec<Seg> {
    let n = usize::from(sides.max(3));
    let (cx, cy, rx, ry) = (x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0);
    let points: Vec<_> = (0..n)
        .map(|i| {
            let a = -PI / 2.0 + TAU * i as f64 / n as f64;
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect();
    closed(&points)
}

pub(crate) fn star(x: f64, y: f64, w: f64, h: f64, points: u8, inner: f64) -> Vec<Seg> {
    let n = usize::from(points.max(3)) * 2;
    let (cx, cy, rx, ry) = (x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0);
    let pts: Vec<_> = (0..n)
        .map(|i| {
            let a = -PI / 2.0 + TAU * i as f64 / n as f64;
            let k = if i % 2 == 0 { 1.0 } else { inner };
            (cx + rx * k * a.cos(), cy + ry * k * a.sin())
        })
        .collect();
    closed(&pts)
}

/// An oval whose edge is `bumps` outward arcs; the valleys sit `depth` of the radius inside the box.
pub(crate) fn scallop(x: f64, y: f64, w: f64, h: f64, bumps: u8, depth: f64) -> Vec<Seg> {
    let n = usize::from(bumps.max(3));
    let (cx, cy, rx, ry) = (x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0);
    let valley = 1.0 - depth;
    let point = |a: f64, k: f64| (cx + rx * k * a.cos(), cy + ry * k * a.sin());
    let mut out = vec![];
    for i in 0..n {
        let a0 = -PI / 2.0 + TAU * i as f64 / n as f64;
        let a1 = a0 + TAU / n as f64;
        let mid = (a0 + a1) / 2.0;
        let p0 = point(a0, valley);
        let p1 = point(a1, valley);
        // Control points pulled out beyond the box edge so the bump's top touches it.
        let reach = 1.0 + depth * 0.33;
        let c0 = point(a0 + (mid - a0) * 0.25, reach);
        let c1 = point(a1 - (a1 - mid) * 0.25, reach);
        if i == 0 {
            out.push(Seg::M(p0.0, p0.1));
        }
        out.push(Seg::C(c0.0, c0.1, c1.0, c1.1, p1.0, p1.1));
    }
    out.push(Seg::Z);
    out
}

/// A luggage tag pointing left: the left corners cut by `notch`, and a hole `hole` mm wide near the point.
pub(crate) fn tag(x: f64, y: f64, w: f64, h: f64, notch: f64, hole: f64) -> Vec<Seg> {
    let n = notch.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut out = closed(&[(x + n, y), (x + w, y), (x + w, y + h), (x + n, y + h), (x, y + h - n), (x, y + n)]);
    if hole > 0.0 {
        let r = hole / 2.0;
        let hx = x + n.max(r) + r + 0.15 * h.min(w);
        // Drawn the other way round so non-zero filling leaves it empty.
        let hole = ellipse(hx - r, y + h / 2.0 - r, 2.0 * r, 2.0 * r);
        out.extend(reverse(&hole));
    }
    out
}

/// The same closed subpaths traced in the opposite direction.
pub(crate) fn reverse(segs: &[Seg]) -> Vec<Seg> {
    let mut out = vec![];
    let mut sub: Vec<Seg> = vec![];
    let flush = |sub: &mut Vec<Seg>, out: &mut Vec<Seg>| {
        if sub.is_empty() {
            return;
        }
        let mut points = vec![];
        let mut start = (0.0, 0.0);
        let mut last = (0.0, 0.0);
        for s in sub.iter() {
            match *s {
                Seg::M(x, y) => {
                    start = (x, y);
                    last = start;
                }
                Seg::L(x, y) => {
                    points.push((last, None, (x, y)));
                    last = (x, y);
                }
                Seg::C(a, b, c, d, x, y) => {
                    points.push((last, Some((a, b, c, d)), (x, y)));
                    last = (x, y);
                }
                Seg::Z => {}
            }
        }
        if last != start {
            points.push((last, None, start));
        }
        out.push(Seg::M(start.0, start.1));
        for (from, controls, _) in points.iter().rev() {
            match controls {
                Some((a, b, c, d)) => out.push(Seg::C(*c, *d, *a, *b, from.0, from.1)),
                None => out.push(Seg::L(from.0, from.1)),
            }
        }
        out.push(Seg::Z);
        sub.clear();
    };
    for s in segs {
        if matches!(s, Seg::M(..)) {
            flush(&mut sub, &mut out);
        }
        sub.push(*s);
    }
    flush(&mut sub, &mut out);
    out
}

// ---------------------------------------------------------------- SVG path data

/// Parses SVG path data (M L H V C S Q T A Z, absolute and relative) into segments.
pub(crate) fn parse_path(d: &str) -> Result<Vec<Seg>, String> {
    let mut p = PathParser { s: d.as_bytes(), i: 0 };
    let mut out = vec![];
    let (mut cx, mut cy) = (0.0, 0.0);
    let (mut sx, mut sy) = (0.0, 0.0);
    // Last control point for S and T.
    let mut last_cubic: Option<(f64, f64)> = None;
    let mut last_quad: Option<(f64, f64)> = None;
    let mut cmd = 0u8;
    loop {
        p.skip();
        if p.i >= p.s.len() {
            break;
        }
        let c = p.s[p.i];
        if c.is_ascii_alphabetic() {
            cmd = c;
            p.i += 1;
        } else if cmd == 0 {
            return Err("The shape data must start with a command such as M.".into());
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
        let upper = cmd.to_ascii_uppercase();
        let mut cubic = None;
        let mut quad = None;
        match upper {
            b'M' => {
                let (x, y) = (p.num()? + ox, p.num()? + oy);
                out.push(Seg::M(x, y));
                (cx, cy, sx, sy) = (x, y, x, y);
                // Further pairs after M are lines.
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' => {
                let (x, y) = (p.num()? + ox, p.num()? + oy);
                out.push(Seg::L(x, y));
                (cx, cy) = (x, y);
            }
            b'H' => {
                let x = p.num()? + ox;
                out.push(Seg::L(x, cy));
                cx = x;
            }
            b'V' => {
                let y = p.num()? + oy;
                out.push(Seg::L(cx, y));
                cy = y;
            }
            b'C' => {
                let v = [p.num()? + ox, p.num()? + oy, p.num()? + ox, p.num()? + oy, p.num()? + ox, p.num()? + oy];
                out.push(Seg::C(v[0], v[1], v[2], v[3], v[4], v[5]));
                cubic = Some((v[2], v[3]));
                (cx, cy) = (v[4], v[5]);
            }
            b'S' => {
                let (a, b) = last_cubic.map_or((cx, cy), |(x, y)| (2.0 * cx - x, 2.0 * cy - y));
                let v = [p.num()? + ox, p.num()? + oy, p.num()? + ox, p.num()? + oy];
                out.push(Seg::C(a, b, v[0], v[1], v[2], v[3]));
                cubic = Some((v[0], v[1]));
                (cx, cy) = (v[2], v[3]);
            }
            b'Q' | b'T' => {
                let (qx, qy) = if upper == b'Q' {
                    (p.num()? + ox, p.num()? + oy)
                } else {
                    last_quad.map_or((cx, cy), |(x, y)| (2.0 * cx - x, 2.0 * cy - y))
                };
                let (x, y) = (p.num()? + ox, p.num()? + oy);
                out.push(Seg::C(cx + (qx - cx) * 2.0 / 3.0, cy + (qy - cy) * 2.0 / 3.0, x + (qx - x) * 2.0 / 3.0, y + (qy - y) * 2.0 / 3.0, x, y));
                quad = Some((qx, qy));
                (cx, cy) = (x, y);
            }
            b'A' => {
                let (rx, ry, rot) = (p.num()?, p.num()?, p.num()?);
                let (large, sweep) = (p.flag()?, p.flag()?);
                let (x, y) = (p.num()? + ox, p.num()? + oy);
                arc_to(&mut out, (cx, cy), rx, ry, rot, large, sweep, (x, y));
                (cx, cy) = (x, y);
            }
            b'Z' => {
                out.push(Seg::Z);
                (cx, cy) = (sx, sy);
            }
            _ => return Err(format!("Unknown shape command “{}”.", cmd as char)),
        }
        last_cubic = cubic;
        last_quad = quad;
        if out.len() > 100_000 {
            return Err("The shape has too many points.".into());
        }
        if !cx.is_finite() || !cy.is_finite() {
            return Err("The shape has an invalid number.".into());
        }
    }
    if out.is_empty() {
        return Err("The shape is empty.".into());
    }
    if !matches!(out[0], Seg::M(..)) {
        return Err("The shape data must start with M.".into());
    }
    Ok(out)
}

struct PathParser<'a> {
    s: &'a [u8],
    i: usize,
}

impl PathParser<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',') {
            self.i += 1;
        }
    }
    fn num(&mut self) -> Result<f64, String> {
        self.skip();
        let start = self.i;
        let s = self.s;
        if self.i < s.len() && (s[self.i] == b'-' || s[self.i] == b'+') {
            self.i += 1;
        }
        let mut dot = false;
        while self.i < s.len() && (s[self.i].is_ascii_digit() || (s[self.i] == b'.' && !dot)) {
            dot |= s[self.i] == b'.';
            self.i += 1;
        }
        if self.i < s.len() && (s[self.i] == b'e' || s[self.i] == b'E') {
            self.i += 1;
            if self.i < s.len() && (s[self.i] == b'-' || s[self.i] == b'+') {
                self.i += 1;
            }
            while self.i < s.len() && s[self.i].is_ascii_digit() {
                self.i += 1;
            }
        }
        std::str::from_utf8(&s[start..self.i])
            .ok()
            .and_then(|t| t.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .ok_or_else(|| "The shape data has a missing or invalid number.".to_string())
    }
    fn flag(&mut self) -> Result<bool, String> {
        self.skip();
        match self.s.get(self.i) {
            Some(b'0') => {
                self.i += 1;
                Ok(false)
            }
            Some(b'1') => {
                self.i += 1;
                Ok(true)
            }
            _ => Err("An arc flag must be 0 or 1.".into()),
        }
    }
}

/// SVG elliptical arc → cubic curves (SVG 1.1 implementation notes F.6).
#[allow(clippy::too_many_arguments)]
fn arc_to(out: &mut Vec<Seg>, from: (f64, f64), rx: f64, ry: f64, rotation: f64, large: bool, sweep: bool, to: (f64, f64)) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-9 || ry < 1e-9 || from == to {
        out.push(Seg::L(to.0, to.1));
        return;
    }
    let (sin, cos) = rotation.to_radians().sin_cos();
    let dx = (from.0 - to.0) / 2.0;
    let dy = (from.1 - to.1) / 2.0;
    let x1 = cos * dx + sin * dy;
    let y1 = -sin * dx + cos * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = (num / den).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let cxp = k * rx * y1 / ry;
    let cyp = -k * ry * x1 / rx;
    let cx = cos * cxp - sin * cyp + (from.0 + to.0) / 2.0;
    let cy = sin * cxp + cos * cyp + (from.1 + to.1) / 2.0;
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let theta = angle(1.0, 0.0, (x1 - cxp) / rx, (y1 - cyp) / ry);
    let mut delta = angle((x1 - cxp) / rx, (y1 - cyp) / ry, (-x1 - cxp) / rx, (-y1 - cyp) / ry);
    if !sweep && delta > 0.0 {
        delta -= TAU;
    } else if sweep && delta < 0.0 {
        delta += TAU;
    }
    let parts = (delta.abs() / (PI / 2.0)).ceil().max(1.0) as usize;
    let step = delta / parts as f64;
    let t = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |a: f64| {
        let (s, c) = a.sin_cos();
        (cx + rx * c * cos - ry * s * sin, cy + rx * c * sin + ry * s * cos)
    };
    let deriv = |a: f64| {
        let (s, c) = a.sin_cos();
        (-rx * s * cos - ry * c * sin, -rx * s * sin + ry * c * cos)
    };
    for i in 0..parts {
        let a0 = theta + step * i as f64;
        let a1 = a0 + step;
        let p0 = point(a0);
        let p1 = if i + 1 == parts { to } else { point(a1) };
        let d0 = deriv(a0);
        let d1 = deriv(a1);
        out.push(Seg::C(p0.0 + t * d0.0, p0.1 + t * d0.1, p1.0 - t * d1.0, p1.1 - t * d1.1, p1.0, p1.1));
    }
}

// ---------------------------------------------------------------- patterns

/// Pattern geometry covering the box (x, y, w, h), repeated every `size` mm and turned by `angle` degrees. Lines
/// come back as (segments, stroke width); filled marks with width 0.
pub(crate) fn pattern(kind: Pattern, x: f64, y: f64, w: f64, h: f64, size: f64, angle: f64) -> (Vec<Seg>, f64) {
    let size = size.clamp(0.8, 20.0);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    // Cover the rotated box: a square around the centre as wide as the diagonal.
    let r = (w * w + h * h).sqrt() / 2.0 + size;
    let count = (2.0 * r / size).ceil() as i64;
    // Keep outputs bounded: at most ~40 000 marks.
    if count * count > 40_000 {
        return (vec![], 0.0);
    }
    let start = -(count as f64) * size / 2.0;
    let mut segs = vec![];
    let mut width = 0.0;
    match kind {
        Pattern::Dots => {
            let d = size * 0.36;
            for i in 0..=count {
                for j in 0..=count {
                    let shift = if j % 2 == 0 { 0.0 } else { size / 2.0 };
                    let px = cx + start + i as f64 * size + shift;
                    let py = cy + start + j as f64 * size * 0.866;
                    segs.extend(ellipse(px - d / 2.0, py - d / 2.0, d, d));
                }
            }
        }
        Pattern::Stripes => {
            for i in 0..=count {
                let px = cx + start + i as f64 * size;
                segs.extend(rect(px, cy - r, size / 2.0, 2.0 * r));
            }
        }
        Pattern::Checks => {
            for i in 0..=count {
                for j in 0..=count {
                    if (i + j) % 2 == 0 {
                        segs.extend(rect(cx + start + i as f64 * size, cy + start + j as f64 * size, size, size));
                    }
                }
            }
        }
        Pattern::Grid => {
            width = (size * 0.08).max(0.1);
            for i in 0..=count {
                let p = start + i as f64 * size;
                segs.extend([Seg::M(cx + p, cy - r), Seg::L(cx + p, cy + r), Seg::M(cx - r, cy + p), Seg::L(cx + r, cy + p)]);
            }
        }
        Pattern::Waves => {
            width = (size * 0.12).max(0.12);
            let amp = size * 0.18;
            for j in 0..=count {
                let py = cy + start + j as f64 * size * 0.6;
                let mut px = cx - r;
                segs.push(Seg::M(px, py));
                let half = size / 2.0;
                let mut up = true;
                while px < cx + r {
                    let dy = if up { -amp } else { amp };
                    segs.push(Seg::C(px + half * 0.36, py + dy * 1.33, px + half * 0.64, py + dy * 1.33, px + half, py));
                    px += half;
                    up = !up;
                }
            }
        }
    }
    let segs = if angle.rem_euclid(360.0).abs() > 1e-9 { transform(&segs, &rotation(angle, cx, cy)) } else { segs };
    (segs, width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_data_parses_commands_and_relative_moves() {
        let segs = parse_path("M10 10 h5 v5 l-5 0 z m20 0 c1 1 2 2 3 3 s4 4 5 5 q1 1 2 2 t2 2 A5 5 0 0 1 40 40").unwrap();
        assert_eq!(segs[0], Seg::M(10.0, 10.0));
        assert_eq!(segs[1], Seg::L(15.0, 10.0));
        assert_eq!(segs[2], Seg::L(15.0, 15.0));
        assert_eq!(segs[4], Seg::Z);
        assert_eq!(segs[5], Seg::M(30.0, 10.0));
        assert!(matches!(segs.last(), Some(Seg::C(.., x, y)) if (*x - 40.0).abs() < 1e-9 && (*y - 40.0).abs() < 1e-9));
        assert!(parse_path("10 10").is_err());
        assert!(parse_path("M 1").is_err());
        assert!(parse_path("M1 1 X 2").is_err());
        // Numbers packed the SVG way: "M.5-1.5" and implicit lines after M.
        assert_eq!(parse_path("M.5-1.5 2 3").unwrap(), vec![Seg::M(0.5, -1.5), Seg::L(2.0, 3.0)]);
    }

    #[test]
    fn shapes_fill_their_box() {
        for segs in [polygon(0.0, 0.0, 20.0, 10.0, 6), star(0.0, 0.0, 20.0, 20.0, 5, 0.5), scallop(0.0, 0.0, 30.0, 20.0, 18, 0.1), tag(0.0, 0.0, 40.0, 20.0, 5.0, 4.0)] {
            let (x, y, w, h) = extent(&segs).unwrap();
            assert!(x >= -0.5 && y >= -0.5 && x + w <= 40.5 && y + h <= 20.5, "{x} {y} {w} {h}");
        }
        let m = rotation(90.0, 5.0, 5.0);
        let (x, y) = apply(&m, 10.0, 5.0);
        assert!((x - 5.0).abs() < 1e-9 && (y - 10.0).abs() < 1e-9, "clockwise with y down");
        let inv = invert(&m).unwrap();
        let (a, b) = apply(&multiply(&inv, &m), 3.0, 4.0);
        assert!((a - 3.0).abs() < 1e-9 && (b - 4.0).abs() < 1e-9);
    }
}
