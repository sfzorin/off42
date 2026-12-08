//! Floating pictures and drawn shapes ([MS-DOC] 2.9.10 OfficeArtContent, [MS-ODRAW]): the drawing group of the
//! table stream (DggInfo) with its BLIP store, whose BLIPs are embedded or delay-loaded from the WordDocument
//! stream, the shapes of the main-document and header drawings (FSP type and flags, OPT properties, group
//! coordinates), and the anchors of the main and header documents (PlcSpaMom, PlcSpaHdr: FSPA). Each anchored shape
//! becomes a picture or a model `Shape` (rectangles, ellipses, lines, text boxes and the common preset outlines:
//! rounded rectangles, triangles, diamonds, polygons, crosses, stars and block arrows); shapes in groups are placed
//! through their group's coordinate space. WordArt (the geometry-text shapes) becomes a text box holding its text in
//! its font, size, style and fill colour; pattern, texture and picture fills become a solid fill of the pattern's
//! (or picture's) average colour. Other preset geometries are drawn as rectangles.
use super::picture;
use super::sprm::{u16_at, u32_at};
use crate::rich::extras::{Anchor, AnchorFrom, ArrowSize, Arrowhead, Crop, Gradient, LineDash, Shape, ShapeKind, TextWarp, Wrap};
use crate::rich::{Alignment, Image, Paragraph, ParagraphStyle, Run, TextStyle};
use std::collections::HashMap;

/// Container nesting read at most.
const MAX_DEPTH: usize = 16;
/// Shapes, BLIPs and records visited at most.
const MAX_SHAPES: usize = 20_000;
const MAX_BLIPS: usize = 10_000;
const MAX_VISITS: usize = 500_000;
/// Coordinates beyond this many twips are clamped.
const MAX_TWIPS: i64 = 2_000_000;
/// Picture data read in all (a BLIP may be placed many times).
const MAX_PICTURE_BYTES: usize = 512 * 1024 * 1024;
/// WordArt's text (gtextUNICODE) and font name (gtextFont), complex properties; longer ones are not read.
const GTEXT_UNICODE: u16 = 0x00C0;
const GTEXT_FONT: u16 = 0x00C5;
const MAX_COMPLEX: usize = 64 * 1024;

/// A floating picture or a drawn shape, before the main text gives it ids and its anchor paragraph.
#[derive(Clone, Debug)]
pub(super) enum Drawn {
    Picture { image: Image, position: Anchor, crop: Crop },
    Shape(Shape),
}

/// An FSPA: a shape's anchor character position, its rectangle in twips and how it is placed.
pub(super) struct Fspa {
    pub cp: u32,
    pub spid: u32,
    rect: [i32; 4],
    flags: u16,
}

impl Fspa {
    /// The width of its rectangle (negative when the file has its sides the wrong way round).
    pub fn width(&self) -> i64 {
        i64::from(self.rect[2]) - i64::from(self.rect[0])
    }
}

/// The FSPAs of PlcSpaMom or PlcSpaHdr.
pub(super) fn anchors(table: &[u8], pair: (u32, u32)) -> Vec<Fspa> {
    let Some((cps, records)) = super::stories::plc(table, pair, 26) else { return Vec::new() };
    let mut out = Vec::new();
    for (i, cp) in cps.iter().take(cps.len().saturating_sub(1)).enumerate() {
        let Some(r) = records.get(i * 26..i * 26 + 26) else { break };
        let int = |at: usize| u32_at(r, at).map(|v| v as i32);
        let (Some(spid), Some(l), Some(t), Some(right), Some(b), Some(flags)) =
            (u32_at(r, 0), int(4), int(8), int(12), int(16), u16_at(r, 20))
        else {
            continue;
        };
        out.push(Fspa { cp: *cp, spid, rect: [l, t, right, b], flags });
    }
    out
}

/// One OfficeArt record: its instance, type, body (cut at the end of the data) and the whole record.
struct Record<'a> {
    inst: u16,
    kind: u16,
    body: &'a [u8],
    whole: &'a [u8],
}

/// The records of `bytes`, in order, until one's header does not fit.
fn records(mut bytes: &[u8]) -> impl Iterator<Item = Record<'_>> {
    std::iter::from_fn(move || {
        let ver_inst = u16_at(bytes, 0)?;
        let kind = u16_at(bytes, 2)?;
        let len = u32_at(bytes, 4)? as usize;
        let end = 8usize.saturating_add(len).min(bytes.len());
        let record = Record { inst: ver_inst >> 4, kind, body: &bytes[8..end], whole: &bytes[..end] };
        bytes = &bytes[end..];
        Some(record)
    })
}

#[derive(Default)]
struct Sp {
    kind: u16,
    flags: u32,
    /// Simple OPT properties (property id without its flags), the later OPT records overriding the earlier.
    props: HashMap<u16, u32>,
    /// The complex properties read: WordArt's text and font name (UTF-16).
    complex: HashMap<u16, Vec<u8>>,
    /// The child anchor of a shape in a group, in the group's coordinates.
    child: Option<[i32; 4]>,
    /// The coordinate space of a group (FSPGR) and its members.
    group: Option<[i32; 4]>,
    children: Vec<u32>,
}

/// The OfficeArt content of a document: its BLIP store and the shapes of all its drawings by shape id.
pub(super) struct Art<'a> {
    blips: Vec<Option<&'a [u8]>>,
    shapes: HashMap<u32, Sp>,
    /// Records read and shapes placed so far, against `MAX_VISITS`.
    visits: usize,
    steps: std::cell::Cell<usize>,
    /// Bytes of picture data produced so far, against `MAX_PICTURE_BYTES`.
    bytes: std::cell::Cell<usize>,
}

fn rect(bytes: &[u8]) -> Option<[i32; 4]> {
    let v = |i: usize| u32_at(bytes, i * 4).map(|v| v as i32);
    Some([v(0)?, v(1)?, v(2)?, v(3)?])
}

impl<'a> Art<'a> {
    /// OfficeArtContent at `pair` in the table stream; `word` holds delay-loaded BLIPs. None when there is none.
    pub(super) fn read(table: &'a [u8], word: &'a [u8], pair: (u32, u32)) -> Option<Self> {
        let content = super::slice(table, pair).filter(|c| c.len() >= 8)?;
        let mut art = Self { blips: Vec::new(), shapes: HashMap::new(), visits: 0, steps: Default::default(), bytes: Default::default() };
        let mut rest = content;
        let first = records(rest).next()?;
        if first.kind != 0xF000 {
            return None;
        }
        art.group_store(first.body, word);
        rest = &rest[first.whole.len()..];
        // Each drawing: a byte saying whether it is the main document's (0) or the header document's (1), then an
        // OfficeArtDgContainer.
        for _ in 0..16 {
            let Some(record) = rest.get(1..).and_then(|r| records(r).next()) else { break };
            if record.kind == 0xF002 {
                art.drawing(record.body);
            }
            rest = &rest[1 + record.whole.len()..];
        }
        Some(art)
    }

    /// The drawing group: the FBSEs (or bare BLIPs) of its BLIP store.
    fn group_store(&mut self, dgg: &'a [u8], word: &'a [u8]) {
        for record in records(dgg).take(64) {
            if record.kind != 0xF001 {
                continue;
            }
            for entry in records(record.body).take(MAX_BLIPS) {
                let blip = match entry.kind {
                    0xF007 => {
                        // FBSE: 36 fixed bytes (size at 20, foDelay at 28, cbName at 33), the name, then the BLIP
                        // unless it is delay-loaded from the WordDocument stream.
                        let name = entry.body.get(33).copied().unwrap_or(0) as usize;
                        let embedded = entry.body.get(36 + name..).filter(|b| b.len() >= 8);
                        embedded.or_else(|| {
                            let size = u32_at(entry.body, 20)? as usize;
                            let at = u32_at(entry.body, 28).filter(|v| *v != u32::MAX)? as usize;
                            let record = word.get(at..)?;
                            let len = u32_at(record, 4)? as usize;
                            record.get(..8usize.checked_add(len)?.min(size.max(8)).min(record.len()))
                        })
                    }
                    0xF018..=0xF117 => Some(entry.whole),
                    _ => None,
                };
                self.blips.push(blip);
            }
        }
    }

    /// A drawing: its group of shapes.
    fn drawing(&mut self, dg: &[u8]) {
        for record in records(dg).take(64) {
            if record.kind == 0xF003 {
                self.group(record.body, 0);
            }
        }
    }

    /// A group (OfficeArtSpgrContainer): its first shape is the group itself, the others and the nested groups its
    /// members. Returns the group's shape id.
    fn group(&mut self, body: &[u8], depth: usize) -> Option<u32> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut me = None;
        let mut children = Vec::new();
        for record in records(body) {
            self.visits += 1;
            if self.visits > MAX_VISITS || self.shapes.len() >= MAX_SHAPES {
                break;
            }
            let spid = match record.kind {
                0xF004 => self.shape(record.body),
                0xF003 => self.group(record.body, depth + 1),
                _ => None,
            };
            match (spid, me) {
                (Some(spid), None) if record.kind == 0xF004 => me = Some(spid),
                (Some(spid), Some(_)) => children.push(spid),
                _ => {}
            }
        }
        let me = me?;
        let shape = self.shapes.get_mut(&me)?;
        if shape.group.is_some() {
            shape.children = children;
        }
        Some(me)
    }

    /// A shape (OfficeArtSpContainer): FSPGR, FSP, OPT records and its child anchor.
    fn shape(&mut self, body: &[u8]) -> Option<u32> {
        let mut sp = Sp::default();
        let mut spid = None;
        for record in records(body).take(64) {
            match record.kind {
                0xF009 => sp.group = rect(record.body),
                0xF00A => {
                    sp.kind = record.inst;
                    spid = u32_at(record.body, 0);
                    sp.flags = u32_at(record.body, 4).unwrap_or(0);
                }
                0xF00B | 0xF121 | 0xF122 => {
                    // Complex properties keep their data after the table, in the order of the table.
                    let mut data = usize::from(record.inst) * 6;
                    for k in 0..usize::from(record.inst) {
                        let (Some(id), Some(value)) = (u16_at(record.body, k * 6), u32_at(record.body, k * 6 + 2)) else {
                            break;
                        };
                        if id & 0x8000 == 0 {
                            sp.props.insert(id & 0x3FFF, value);
                        } else {
                            let len = value as usize;
                            if matches!(id & 0x3FFF, GTEXT_UNICODE | GTEXT_FONT) && len <= MAX_COMPLEX {
                                if let Some(bytes) = record.body.get(data..data.saturating_add(len)) {
                                    sp.complex.insert(id & 0x3FFF, bytes.to_vec());
                                }
                            }
                            data = data.saturating_add(len);
                        }
                    }
                }
                0xF00F => sp.child = rect(record.body),
                _ => {}
            }
        }
        let spid = spid?;
        if sp.flags & 0x1 == 0 {
            sp.group = None;
        }
        // A shape id seen before keeps its first shape (and so no group can contain itself).
        self.shapes.entry(spid).or_insert(sp);
        Some(spid)
    }

    /// The pictures and shapes of the anchor `fspa`; `text` gives the paragraphs of a text box (by shape id and
    /// lTxid).
    pub(super) fn drawn(&self, fspa: &Fspa, text: &mut dyn FnMut(u32, Option<u32>) -> Option<Vec<Paragraph>>) -> Vec<Drawn> {
        let clamp = |v: i32| i64::from(v).clamp(-MAX_TWIPS, MAX_TWIPS);
        let [l, t, r, b] = fspa.rect.map(clamp);
        let mut out = Vec::new();
        self.place(fspa.spid, [l.min(r), t.min(b), l.max(r), t.max(b)], fspa.flags, text, &mut out, 0);
        out
    }

    /// Shape `spid` at `at` (twips): a group places its members in its own coordinates mapped onto `at`.
    fn place(
        &self,
        spid: u32,
        at: [i64; 4],
        flags: u16,
        text: &mut dyn FnMut(u32, Option<u32>) -> Option<Vec<Paragraph>>,
        out: &mut Vec<Drawn>,
        depth: usize,
    ) {
        // Groups that (through repeated shape ids) contain each other end at the depth and step limits.
        self.steps.set(self.steps.get() + 1);
        let Some(sp) = self.shapes.get(&spid) else { return };
        if depth > MAX_DEPTH || self.steps.get() > MAX_VISITS || out.len() >= MAX_SHAPES || sp.flags & 0x408 != 0 {
            return; // deleted or background shapes
        }
        let Some(space) = sp.group else {
            out.extend(self.convert(spid, sp, at, flags, text));
            return;
        };
        let space = space.map(i64::from);
        let map = |v: i64, axis: usize| {
            let (from, to) = (space[axis], space[axis + 2]);
            let (a, b) = (at[axis], at[axis + 2]);
            if to == from {
                a
            } else {
                (a + (v - from) * (b - a) / (to - from)).clamp(-MAX_TWIPS, MAX_TWIPS)
            }
        };
        for child in &sp.children {
            let Some(member) = self.shapes.get(child) else { continue };
            let c = member.child.map_or(space, |c| c.map(i64::from));
            let (l, r) = (map(c[0], 0), map(c[2], 0));
            let (t, b) = (map(c[1], 1), map(c[3], 1));
            self.place(*child, [l.min(r), t.min(b), l.max(r), t.max(b)], flags, text, out, depth + 1);
        }
    }

    /// One shape as a picture or a model shape; None for other shapes.
    fn convert(
        &self,
        spid: u32,
        sp: &Sp,
        at: [i64; 4],
        flags: u16,
        text: &mut dyn FnMut(u32, Option<u32>) -> Option<Vec<Paragraph>>,
    ) -> Option<Drawn> {
        let p = |id: u16| sp.props.get(&id).copied();
        let width = (at[2] - at[0]).clamp(0, MAX_TWIPS) as u32;
        let height = (at[3] - at[1]).clamp(0, MAX_TWIPS) as u32;
        let mut position = position(flags, at[0] as i32, at[1] as i32);
        if position.wrap == Wrap::InFront && boolean(&sp.props, 0x03BF, 0x20, 0x20_0000, false) {
            position.wrap = Wrap::Behind;
        }
        if let Some(pib) = p(0x0104).filter(|v| *v > 0) {
            if width == 0 || height == 0 {
                return None;
            }
            let record = (*self.blips.get(pib as usize - 1)?)?;
            let picture = picture::blip(record, (width, height))?;
            self.bytes.set(self.bytes.get().saturating_add(picture.data.len()));
            if self.bytes.get() > MAX_PICTURE_BYTES {
                return None;
            }
            // Crops are 16.16 fractions of the picture's side.
            let cut = |id: u16| {
                let v = i64::from(p(id).unwrap_or(0) as i32);
                (v * 100_000 / 65_536).clamp(0, 99_000) as i32
            };
            let crop = Crop { left: cut(0x0102), top: cut(0x0100), right: cut(0x0103), bottom: cut(0x0101) };
            let image = Image {
                id: 0,
                mime: picture.mime.into(),
                data: picture.data,
                width_twips: picture.width_twips,
                height_twips: picture.height_twips,
                alt: String::new(),
            };
            return Some(Drawn::Picture { image, position, crop });
        }
        if let Some(shape) = self.word_art(sp, position, (width, height)) {
            return Some(Drawn::Shape(shape));
        }
        let txid = p(0x0080);
        let preset = ShapeKind::from_office_art_type(sp.kind);
        let kind = match sp.kind {
            20 | 32 => ShapeKind::Line,
            _ if preset.is_some() => preset.unwrap_or_default(),
            _ if txid.is_some() => ShapeKind::TextBox,
            1 => ShapeKind::Rectangle,
            3 => ShapeKind::Ellipse,
            202 => ShapeKind::TextBox,
            _ => return None,
        };
        let line = kind == ShapeKind::Line;
        let filled = !line && boolean(&sp.props, 0x01BF, 0x10, 0x10_0000, true);
        let fore = p(0x0181).and_then(color).unwrap_or(0xFF_FFFF);
        // Pattern (1), texture (2) and picture (3) fills: the average colour of what they show.
        let back = p(0x0183).and_then(color).unwrap_or(0xFF_FFFF);
        // A pattern's bitmap (fillBlip) is drawn with its dark cells in the fill colour and the others in the back
        // colour.
        let pattern = (filled && p(0x0180) == Some(1))
            .then(|| self.blip_data(p(0x0186)).and_then(|data| crate::rich::fill::from_picture(&data)))
            .flatten()
            .map(|(cells, _, _)| crate::rich::fill::pattern(cells, fore, back));
        let fill = filled.then(|| match p(0x0180) {
            _ if pattern.is_some() => pattern.map_or(fore, |p| p.average()),
            Some(kind @ 1..=3) => self.fill_average(kind, fore, back, p(0x0186)),
            _ => fore,
        });
        let gradient = (filled && matches!(p(0x0180), Some(4..=8))).then(|| {
            // fillAngle is 16.16 degrees counter-clockwise from a vector pointing up; fillFocus is where along it
            // the fill colour lies (0 its start, so the gradient runs from the far end).
            let angle = i64::from(p(0x018B).unwrap_or(0) as i32);
            let degrees = ((angle + angle.signum() * 32_768) / 65_536) as i32;
            let focus = p(0x018C).unwrap_or(0) as i32;
            let base = if focus >= 50 { 270 } else { 90 };
            Gradient { to: p(0x0183).and_then(color).unwrap_or(0xFF_FFFF), angle: (base - degrees).rem_euclid(360) }
        });
        let stroke = boolean(&sp.props, 0x01FF, 0x08, 0x8_0000, true).then(|| p(0x01C0).and_then(color).unwrap_or(0));
        let stroke_twips = ((u64::from(p(0x01CB).unwrap_or(9525)) + 317) / 635).min(2_000) as u32;
        let dash = match p(0x01CE).unwrap_or(0) {
            1 | 6 => LineDash::Dash,
            2 | 5 => LineDash::Dot,
            3 | 8 => LineDash::DashDot,
            4 | 10 => LineDash::LongDashDotDot,
            7 => LineDash::LongDash,
            9 => LineDash::LongDashDot,
            _ => LineDash::Solid,
        };
        let arrow = |id: u16| match p(id).unwrap_or(0) {
            _ if !line => Arrowhead::None,
            1 => Arrowhead::Triangle,
            2 => Arrowhead::Stealth,
            3 => Arrowhead::Diamond,
            4 => Arrowhead::Oval,
            5..=7 => Arrowhead::Open,
            _ => Arrowhead::None,
        };
        let (flip_h, flip_v) = (sp.flags & 0x40 != 0, sp.flags & 0x80 != 0);
        // A horizontally flipped line runs the other way: its first end is on the right.
        let (mut head, mut tail) = (arrow(0x01D0), arrow(0x01D1));
        let size = |id: u16| p(id).map_or(ArrowSize::Medium, |v| ArrowSize::from_office_art(i64::from(v)));
        let (mut head_size, mut tail_size) = ((size(0x01D2), size(0x01D3)), (size(0x01D4), size(0x01D5)));
        if line && flip_h {
            std::mem::swap(&mut head, &mut tail);
            std::mem::swap(&mut head_size, &mut tail_size);
        }
        let paragraphs = if kind == ShapeKind::TextBox || txid.is_some() && kind.is_preset() { text(spid, txid).unwrap_or_default() } else { Vec::new() };
        Some(Drawn::Shape(Shape {
            id: 0,
            anchor: 0,
            kind,
            position,
            width_twips: width,
            height_twips: height,
            fill,
            stroke,
            stroke_twips,
            flip: line && flip_h != flip_v,
            paragraphs,
            gradient,
            dash,
            head,
            tail,
            head_width: head_size.0,
            head_length: head_size.1,
            tail_width: tail_size.0,
            tail_length: tail_size.1,
            pattern,
            warp: None,
        }))
    }

    /// The picture data of a blip by its 1-based index.
    fn blip_data(&self, blip: Option<u32>) -> Option<Vec<u8>> {
        let b = blip.filter(|b| *b > 0)?;
        let record = (*self.blips.get(b as usize - 1)?)?;
        picture::blip(record, (1440, 1440)).map(|picture| picture.data)
    }

    /// The average colour of a pattern, texture or picture fill (`kind` 1, 2 or 3): a pattern's foreground share
    /// of the cells of its bitmap (half when it cannot be read) mixes `fore` and `back`; a texture or picture is
    /// its pixels' average (`fore` when it cannot be read).
    fn fill_average(&self, kind: u32, fore: u32, back: u32, blip: Option<u32>) -> u32 {
        let pixels = blip
            .filter(|b| *b > 0)
            .and_then(|b| *self.blips.get(b as usize - 1)?)
            .and_then(|record| picture::blip(record, (1440, 1440)))
            .and_then(|picture| image::load_from_memory(&picture.data).ok())
            // Large pictures are sampled; small patterns keep their cells (a thumbnail would enlarge and blur them).
            .map(|decoded| if decoded.width() > 64 || decoded.height() > 64 { decoded.thumbnail(64, 64) } else { decoded }.to_rgb8());
        let channel = |c: u32, shift: u32| f64::from((c >> shift) & 0xFF);
        if kind == 1 {
            // The pattern's dark cells are the foreground.
            let share = pixels
                .filter(|p| p.width() > 0 && p.height() > 0)
                .map(|p| p.pixels().filter(|px| u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2]) < 384).count() as f64 / f64::from(p.width() * p.height()))
                .unwrap_or(0.5);
            let mix = |shift: u32| (channel(fore, shift) * share + channel(back, shift) * (1.0 - share)).round() as u32;
            return (mix(16) << 16) | (mix(8) << 8) | mix(0);
        }
        let Some(p) = pixels.filter(|p| p.width() > 0 && p.height() > 0) else { return fore };
        let n = f64::from(p.width() * p.height());
        let sum = |k: usize| (p.pixels().map(|px| f64::from(px[k])).sum::<f64>() / n).round() as u32;
        (sum(0) << 16) | (sum(1) << 8) | sum(2)
    }

    /// A WordArt shape (geometry text: shape types 24 to 27 and 136 to 175, or any shape with gtextUNICODE) as a
    /// text box without fill or outline holding its text centred, in its font (gtextFont), size (gtextSize, at most
    /// the box's height), bold and italic (geometry text booleans) and fill colour.
    fn word_art(&self, sp: &Sp, position: Anchor, (width, height): (u32, u32)) -> Option<Shape> {
        let utf16 = |bytes: &[u8]| -> String {
            let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|u| *u != 0).collect();
            String::from_utf16_lossy(&units)
        };
        let geometry_text = matches!(sp.kind, 24..=27 | 136..=175);
        let text = sp.complex.get(&GTEXT_UNICODE).map(|b| utf16(b))?;
        if !geometry_text && text.trim().is_empty() {
            return None;
        }
        let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let text = text.trim().to_owned();
        if text.is_empty() {
            return None;
        }
        let p = |id: u16| sp.props.get(&id).copied();
        // gtextSize is 16.16 points; WordArt stretches its text to the box, so it is never taller than the box.
        let mut points = p(0x00C3).map_or(36.0, |v| f64::from(v) / 65_536.0).clamp(1.0, 1_000.0);
        if height > 0 {
            points = points.min(f64::from(height) / 20.0 * 0.8).max(1.0);
        }
        let bits = p(0x00FF).unwrap_or(0);
        // A bit counts when its "use" bit is set, or when the writer set no use bits at all.
        let flag = |bit: u32| bits & bit != 0 && (bits & 0xFFFF_0000 == 0 || bits & (bit << 16) != 0);
        let colour = boolean(&sp.props, 0x01BF, 0x10, 0x10_0000, true).then(|| p(0x0181).and_then(color)).flatten();
        let style = TextStyle {
            font: sp.complex.get(&GTEXT_FONT).map(|b| utf16(b)).unwrap_or_default().trim().to_owned(),
            size_half_points: (points * 2.0).round().clamp(2.0, 3276.0) as u16,
            bold: flag(0x20),
            italic: flag(0x10),
            underline: flag(0x08),
            strike: flag(0x01),
            color: colour,
            ..TextStyle::default()
        };
        let paragraph = Paragraph {
            id: 0,
            style: ParagraphStyle { alignment: Alignment::Center, ..ParagraphStyle::default() },
            runs: vec![Run { text, style, link: None }],
        };
        Some(Shape {
            kind: ShapeKind::TextBox,
            position,
            width_twips: width,
            height_twips: height,
            stroke_twips: 0,
            paragraphs: vec![paragraph],
            warp: TextWarp::from_office_art(sp.kind),
            ..Shape::default()
        })
    }
}

/// An OfficeArt boolean property bit: the value when its "use" bit is set (or the writer set no use bits at all),
/// otherwise `default`.
fn boolean(props: &HashMap<u16, u32>, id: u16, bit: u32, used: u32, default: bool) -> bool {
    match props.get(&id) {
        Some(v) if v & used != 0 || v & 0xFFFF_0000 == 0 => v & bit != 0,
        _ => default,
    }
}

/// An OfficeArtCOLORREF (0x00BBGGRR) as 0xRRGGBB; None for palette, scheme and system colours.
fn color(v: u32) -> Option<u32> {
    if (v >> 24) & 0x19 != 0 {
        return None;
    }
    Some(((v & 0xFF) << 16) | (v & 0xFF00) | ((v >> 16) & 0xFF))
}

/// Where an FSPA places its shape: bx and by say what x and y are measured from, wr and fBelowText how text wraps.
fn position(flags: u16, x: i32, y: i32) -> Anchor {
    let from = |v: u16| match v {
        0 => AnchorFrom::Margin,
        1 => AnchorFrom::Page,
        _ => AnchorFrom::Paragraph,
    };
    let wrap = match (flags >> 5) & 0xF {
        1 => Wrap::TopBottom,
        3 if flags & 0x4000 != 0 => Wrap::Behind,
        3 => Wrap::InFront,
        _ => Wrap::Square,
    };
    Anchor { x_twips: x, y_twips: y, x_from: from((flags >> 1) & 3), y_from: from((flags >> 3) & 3), wrap }
}
