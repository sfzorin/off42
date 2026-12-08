//! Shaping of a paragraph for the print layout: its spans' text with each span's face (and a fallback face per
//! script for characters the face lacks), the Unicode bidirectional algorithm for right-to-left text, complex-script
//! shaping and kerning with rustybuzz, and the line-break opportunities of UAX #14 (spaces, hyphens, and between
//! Chinese and Japanese characters).
use super::fonts::{self, Face, Han};
use super::layout::{Font, Span, BOLD_WIDTH, MONO_ADVANCE};
use std::ops::Range;
use unicode_script::{Script, UnicodeScript};

/// A shaped glyph: its id in the run's face, the byte offset of the text it stands for (in the paragraph's text),
/// advance and offsets in points.
#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    pub id: u16,
    pub cluster: usize,
    pub advance: f64,
    pub dx: f64,
    pub dy: f64,
}

/// Text of one span, one direction, one script and one face, shaped. Glyphs are in logical order.
#[derive(Clone, Debug)]
pub struct Run {
    pub range: Range<usize>,
    pub span: usize,
    pub level: u8,
    pub face: &'static Face,
    pub synthetic_bold: bool,
    pub synthetic_italic: bool,
    pub glyphs: Vec<Glyph>,
}

impl Run {
    pub fn rtl(&self) -> bool {
        self.level % 2 == 1
    }
}

/// A shaped paragraph.
#[derive(Clone, Debug, Default)]
pub struct Shaped {
    /// The spans' text with control characters other than tabs and line, column and page breaks as spaces.
    pub text: String,
    /// Span of every byte.
    span_of: Vec<u32>,
    /// The paragraph's base direction is right to left.
    pub rtl: bool,
    pub runs: Vec<Run>,
    /// Ends of break-opportunity segments (UAX #14), the last at the text's end.
    pub breaks: Vec<usize>,
    /// Advance before each byte (glyph advances counted at their cluster's first byte).
    cum: Vec<f64>,
}

/// Line, column and page breaks inside a paragraph's text.
pub fn forced_break(c: char) -> bool {
    matches!(c, '\n' | '\u{2028}' | '\u{0B}' | '\u{0C}')
}

fn special(c: char) -> bool {
    c == '\t' || forced_break(c)
}

/// Characters that take the face of the character before them (marks, joiners, variation selectors).
fn joins_previous(c: char) -> bool {
    matches!(c.script(), Script::Inherited) || matches!(c as u32, 0x200C | 0x200D | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F)
}

fn strong_rtl(c: char) -> bool {
    use unicode_bidi::BidiClass::*;
    matches!(unicode_bidi::bidi_class(c), R | AL | AN | RLE | RLO | RLI)
}

/// Han variant of a text: kana make it Japanese, Hangul Korean.
pub fn han_hint(text: &str) -> Han {
    if text.chars().any(|c| matches!(c as u32, 0x3040..=0x30FF | 0x31F0..=0x31FF)) {
        Han::Japanese
    } else if text.chars().any(|c| matches!(c as u32, 0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F)) {
        Han::Korean
    } else {
        Han::Chinese
    }
}

/// The face a span's font is set in.
pub fn face_of(font: &Font) -> (&'static Face, bool, bool) {
    let family = if font.family == 0 { String::new() } else { fonts::family_name(font.family) };
    fonts::resolve(&family, font.bold, font.italic, font.mono)
}

impl Shaped {
    pub fn span_at(&self, byte: usize) -> usize {
        self.span_of.get(byte).copied().unwrap_or(0) as usize
    }
    /// Width of a byte range of the text in points.
    pub fn width(&self, range: Range<usize>) -> f64 {
        let end = range.end.min(self.cum.len() - 1);
        let start = range.start.min(end);
        self.cum[end] - self.cum[start]
    }
    /// Start of the white space that ends `range`.
    pub fn trailing_space(&self, range: Range<usize>) -> usize {
        let text = &self.text[range.clone()];
        range.start + text.trim_end_matches([' ', '\u{3000}']).len()
    }
    /// Starts of the clusters (shaped units that cannot be split) within `range`, then its end.
    pub fn cluster_bounds(&self, range: Range<usize>) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .runs
            .iter()
            .filter(|r| r.range.start < range.end && r.range.end > range.start)
            .flat_map(|r| r.glyphs.iter().map(|g| g.cluster))
            .filter(|c| (range.start..range.end).contains(c))
            .collect();
        out.push(range.start);
        out.sort_unstable();
        out.dedup();
        // A cluster never splits a character.
        out.retain(|c| self.text.is_char_boundary(*c));
        out.push(range.end);
        out
    }
    /// Index of the run that holds byte `at`.
    pub fn run_at(&self, at: usize) -> Option<usize> {
        self.runs.iter().position(|r| r.range.contains(&at))
    }
}

/// Shapes the spans of a paragraph.
pub fn paragraph(spans: &[Span]) -> Shaped {
    let mut text = String::new();
    let mut span_of = Vec::new();
    for (k, span) in spans.iter().enumerate() {
        for c in span.text.chars() {
            let c = if c.is_control() && !special(c) { ' ' } else { c };
            text.push(c);
            span_of.extend(std::iter::repeat_n(k as u32, c.len_utf8()));
        }
    }
    shape_text(text, span_of, spans)
}

/// Shapes one string in one font (list markers, page numbers).
pub fn single(text: &str, font: Font) -> Shaped {
    paragraph(&[Span { text: text.to_owned(), font, ..Span::default() }])
}

fn shape_text(text: String, span_of: Vec<u32>, spans: &[Span]) -> Shaped {
    let n = text.len();
    // Embedding levels (all zero for text without right-to-left characters).
    let (levels, rtl) = if text.chars().any(strong_rtl) {
        let bidi_text: String = text.chars().map(|c| if forced_break(c) && c.len_utf8() == 1 { ' ' } else { c }).collect();
        let info = unicode_bidi::BidiInfo::new(&bidi_text, None);
        let base = info.paragraphs.first().map(|p| p.level.is_rtl()).unwrap_or(false);
        (info.levels.iter().map(|l| l.number()).collect::<Vec<u8>>(), base)
    } else {
        (vec![0u8; n], false)
    };
    let han = han_hint(&text);
    // Faces of the spans.
    let primary: Vec<(&'static Face, bool, bool)> = spans.iter().map(|s| face_of(&s.font)).collect();
    // Itemise: span, level, script, face; tabs and breaks stand alone without glyphs.
    struct Item {
        start: usize,
        span: usize,
        level: u8,
        script: Script,
        face: Option<&'static Face>,
    }
    let mut items: Vec<Item> = Vec::new();
    let mut script = Script::Common;
    for (at, c) in text.char_indices() {
        let span = span_of[at] as usize;
        let level = levels[at];
        let (main, _, _) = primary[span];
        let face = if special(c) {
            None
        } else {
            let previous = items.last().filter(|i| i.span == span).and_then(|i| i.face);
            Some(if super::layout::is_page_field(c) {
                main
            } else if joins_previous(c) && previous.is_some_and(|f| f.has(c) || !main.has(c)) {
                previous.unwrap_or(main)
            } else if main.has(c) {
                main
            } else if c == ' ' || c == '\u{a0}' {
                previous.filter(|f| f.has(c)).unwrap_or(main)
            } else {
                fonts::fallback(c, han).unwrap_or(main)
            })
        };
        let s = c.script();
        if !matches!(s, Script::Common | Script::Inherited | Script::Unknown) {
            script = s;
        }
        let same = items.last().is_some_and(|i| {
            i.span == span && i.level == level && i.face.map(|f| f.id) == face.map(|f| f.id) && face.is_some() && (i.script == script || matches!(s, Script::Common | Script::Inherited | Script::Unknown))
        });
        if !same {
            items.push(Item { start: at, span, level, script, face });
        }
    }
    let mut runs = Vec::new();
    for (k, item) in items.iter().enumerate() {
        let end = items.get(k + 1).map_or(n, |i| i.start);
        let Some(face) = item.face else { continue };
        let font = spans[item.span].font;
        let (main, synthetic_bold, synthetic_italic) = primary[item.span];
        let (synthetic_bold, synthetic_italic) =
            if face.id == main.id { (synthetic_bold, synthetic_italic) } else { (font.bold && !face.bold, font.italic && !face.italic) };
        let glyphs = shape_run(&text[item.start..end], item.start, item.level, face, font, synthetic_bold);
        runs.push(Run { range: item.start..end, span: item.span, level: item.level, face, synthetic_bold, synthetic_italic, glyphs });
    }
    let mut cum = vec![0.0; n + 1];
    let mut at_byte = vec![0.0; n + 1];
    for run in &runs {
        for g in &run.glyphs {
            at_byte[g.cluster.min(n)] += g.advance;
        }
    }
    for k in 0..n {
        cum[k + 1] = cum[k] + at_byte[k];
    }
    let mut breaks: Vec<usize> = unicode_linebreak::linebreaks(&text).map(|(at, _)| at).filter(|at| *at > 0).collect();
    if breaks.last() != Some(&n) {
        breaks.push(n);
    }
    Shaped { text, span_of, rtl, runs, breaks, cum }
}

fn shape_run(text: &str, base: usize, level: u8, face: &'static Face, font: Font, synthetic_bold: bool) -> Vec<Glyph> {
    let size = font.size;
    let scale = size / face.units_per_em;
    let pitch = (font.mono && !face.mono).then_some(MONO_ADVANCE * size);
    let mut buffer = rustybuzz::UnicodeBuffer::new();
    for (i, c) in text.char_indices() {
        let cluster = (base + i) as u32;
        if super::layout::is_page_field(c) {
            // Measured as two digits until the page is known.
            buffer.add('0', cluster);
            buffer.add('0', cluster);
        } else {
            buffer.add(c, cluster);
        }
    }
    buffer.guess_segment_properties();
    buffer.set_direction(if level % 2 == 1 { rustybuzz::Direction::RightToLeft } else { rustybuzz::Direction::LeftToRight });
    let features: Vec<rustybuzz::Feature> = if pitch.is_some() {
        ["liga", "kern", "calt"].iter().map(|t| rustybuzz::Feature::new(rustybuzz::ttf_parser::Tag::from_bytes(&t.as_bytes().try_into().expect("four bytes")), 0, ..)).collect()
    } else {
        Vec::new()
    };
    let shaped = rustybuzz::shape(&face.shaper, &features, buffer);
    let widen = if synthetic_bold { BOLD_WIDTH } else { 1.0 };
    let mut glyphs: Vec<Glyph> = shaped
        .glyph_infos()
        .iter()
        .zip(shaped.glyph_positions())
        .map(|(info, pos)| Glyph {
            id: u16::try_from(info.glyph_id).unwrap_or(0),
            cluster: info.cluster as usize,
            advance: f64::from(pos.x_advance) * scale * widen,
            dx: f64::from(pos.x_offset) * scale,
            dy: f64::from(pos.y_offset) * scale,
        })
        .collect();
    if level % 2 == 1 {
        glyphs.reverse();
    }
    if let Some(pitch) = pitch {
        // A monospaced span without a monospaced face: every character on the grid.
        let mut last = usize::MAX;
        for g in &mut glyphs {
            g.advance = if g.cluster != last { pitch } else { 0.0 };
            last = g.cluster;
        }
    }
    glyphs
}
