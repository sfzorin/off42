//! Pattern fills and WordArt warps shared by the readers, writers and the layout: DOC42's 8x8 bitmaps of the
//! DrawingML pattern presets, OpenDocument hatches and small two-colour pictures as patterns, and the names and
//! envelopes of the basic warps in each format.
use super::extras::{FillPattern, TextWarp};

/// DOC42's 8x8 bitmaps of the DrawingML pattern presets (`a:pattFill prst`), which Word also offers as the pattern
/// fills of OfficeArt shapes. Rows from the top, the high bit at the left.
const PRESETS: &[(&str, [u8; 8])] = &[
    ("pct5", [0x80, 0x00, 0x08, 0x00, 0x80, 0x00, 0x08, 0x00]),
    ("pct10", [0x88, 0x00, 0x22, 0x00, 0x88, 0x00, 0x22, 0x00]),
    ("pct20", [0x88, 0x10, 0x22, 0x01, 0x88, 0x10, 0x22, 0x01]),
    ("pct25", [0x88, 0x22, 0x88, 0x22, 0x88, 0x22, 0x88, 0x22]),
    ("pct30", [0xAA, 0x44, 0xAA, 0x11, 0xAA, 0x44, 0xAA, 0x11]),
    ("pct40", [0xAA, 0x55, 0xAA, 0x11, 0xAA, 0x55, 0xAA, 0x11]),
    ("pct50", [0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55]),
    ("pct60", [0x55, 0xAA, 0x55, 0xEE, 0x55, 0xAA, 0x55, 0xEE]),
    ("pct70", [0x55, 0xBB, 0x55, 0xEE, 0x55, 0xBB, 0x55, 0xEE]),
    ("pct75", [0x77, 0xDD, 0x77, 0xDD, 0x77, 0xDD, 0x77, 0xDD]),
    ("pct80", [0x77, 0xEF, 0xDD, 0xFE, 0x77, 0xEF, 0xDD, 0xFE]),
    ("pct90", [0x77, 0xFF, 0xDD, 0xFF, 0x77, 0xFF, 0xDD, 0xFF]),
    ("horz", [0xFF, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00]),
    ("ltHorz", [0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00]),
    ("dkHorz", [0xFF, 0xFF, 0x00, 0x00, 0xFF, 0xFF, 0x00, 0x00]),
    ("narHorz", [0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]),
    ("vert", [0x88; 8]),
    ("ltVert", [0xAA; 8]),
    ("dkVert", [0xCC; 8]),
    ("narVert", [0x80; 8]),
    ("dnDiag", [0x88, 0x44, 0x22, 0x11, 0x88, 0x44, 0x22, 0x11]),
    ("ltDnDiag", [0x80, 0x40, 0x20, 0x10, 0x08, 0x04, 0x02, 0x01]),
    ("dkDnDiag", [0xCC, 0x66, 0x33, 0x99, 0xCC, 0x66, 0x33, 0x99]),
    ("wdDnDiag", [0xC1, 0xE0, 0x70, 0x38, 0x1C, 0x0E, 0x07, 0x83]),
    ("upDiag", [0x11, 0x22, 0x44, 0x88, 0x11, 0x22, 0x44, 0x88]),
    ("ltUpDiag", [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80]),
    ("dkUpDiag", [0x33, 0x66, 0xCC, 0x99, 0x33, 0x66, 0xCC, 0x99]),
    ("wdUpDiag", [0x83, 0x07, 0x0E, 0x1C, 0x38, 0x70, 0xE0, 0xC1]),
    ("smGrid", [0xFF, 0x88, 0x88, 0x88, 0xFF, 0x88, 0x88, 0x88]),
    ("cross", [0xFF, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80]),
    ("diagCross", [0x81, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0x81]),
    ("smCheck", [0x99, 0x66, 0x66, 0x99, 0x99, 0x66, 0x66, 0x99]),
    ("lgCheck", [0xF0, 0xF0, 0xF0, 0xF0, 0x0F, 0x0F, 0x0F, 0x0F]),
    ("solidDmnd", [0x10, 0x38, 0x7C, 0xFE, 0x7C, 0x38, 0x10, 0x00]),
    ("openDmnd", [0x80, 0x41, 0x22, 0x14, 0x08, 0x14, 0x22, 0x41]),
    ("dotGrid", [0xAA, 0x00, 0x80, 0x00, 0x80, 0x00, 0x80, 0x00]),
    ("dotDmnd", [0x80, 0x00, 0x22, 0x00, 0x08, 0x00, 0x22, 0x00]),
    ("dashHorz", [0xF0, 0x00, 0x00, 0x00, 0x0F, 0x00, 0x00, 0x00]),
    ("dashVert", [0x80, 0x80, 0x80, 0x80, 0x08, 0x08, 0x08, 0x08]),
    ("dashDnDiag", [0x88, 0x44, 0x22, 0x11, 0x00, 0x00, 0x00, 0x00]),
    ("dashUpDiag", [0x11, 0x22, 0x44, 0x88, 0x00, 0x00, 0x00, 0x00]),
    ("horzBrick", [0xFF, 0x80, 0x80, 0x80, 0xFF, 0x08, 0x08, 0x08]),
    ("diagBrick", [0x80, 0x40, 0x20, 0x10, 0x18, 0x24, 0x42, 0x81]),
    ("plaid", [0xAA, 0x55, 0xAA, 0x55, 0xF0, 0xF0, 0xF0, 0xF0]),
    ("divot", [0x00, 0x08, 0x04, 0x08, 0x00, 0x80, 0x40, 0x80]),
    ("trellis", [0xFF, 0x66, 0xFF, 0x99, 0xFF, 0x66, 0xFF, 0x99]),
    ("weave", [0x88, 0x54, 0x22, 0x45, 0x88, 0x14, 0x22, 0x51]),
    ("zigZag", [0x81, 0x42, 0x24, 0x18, 0x81, 0x42, 0x24, 0x18]),
    ("wave", [0x00, 0x18, 0xA4, 0x03, 0x00, 0x18, 0xA4, 0x03]),
    ("sphere", [0x77, 0x89, 0x8F, 0x8F, 0x77, 0x98, 0xF8, 0xF8]),
    ("shingle", [0x03, 0x84, 0x48, 0x30, 0x0C, 0x02, 0x01, 0x01]),
    ("smConfetti", [0x80, 0x04, 0x40, 0x02, 0x20, 0x01, 0x10, 0x08]),
    ("lgConfetti", [0xC0, 0xC6, 0x06, 0x30, 0x36, 0x86, 0x80, 0x18]),
];

/// The bitmap of a DrawingML pattern preset.
pub(crate) fn preset(name: &str) -> Option<[u8; 8]> {
    PRESETS.iter().find(|(n, _)| *n == name).map(|(_, cells)| *cells)
}

/// The DrawingML preset of a bitmap: the one with the same cells, else the nearest.
pub(crate) fn preset_name(cells: &[u8; 8]) -> &'static str {
    let distance = |other: &[u8; 8]| cells.iter().zip(other).map(|(a, b)| (a ^ b).count_ones()).sum::<u32>();
    PRESETS.iter().min_by_key(|(_, c)| distance(c)).map_or("pct50", |(n, _)| n)
}

/// A pattern from a small picture of two colours (an OfficeArt pattern bitmap or an OpenDocument bitmap fill): a
/// square of 8 cells on a side, each one colour. Returns the cells (set where the darker colour is) and the darker
/// and the lighter colour; None when the picture is not such a pattern.
pub(crate) fn from_picture(data: &[u8]) -> Option<([u8; 8], u32, u32)> {
    let decoded = image::load_from_memory(data).ok()?.to_rgb8();
    let (w, h) = (decoded.width() as usize, decoded.height() as usize);
    // 8, 16, ... 64 pixels: cells of one or more pixels; 1, 2 or 4 pixels: a tile repeated.
    if w != h || w == 0 || w % 8 != 0 && 8 % w != 0 || w > 64 {
        return None;
    }
    let k = (w / 8).max(1);
    let mut colours: Vec<[u8; 3]> = Vec::new();
    let mut grid = [[0usize; 8]; 8];
    for (row, cells) in grid.iter_mut().enumerate() {
        for (column, cell) in cells.iter_mut().enumerate() {
            let (x, y) = ((column * k) % w, (row * k) % w);
            let first = decoded.get_pixel(x as u32, y as u32).0;
            // Each cell is one colour.
            for dy in 0..k {
                for dx in 0..k {
                    if decoded.get_pixel(((x + dx) % w) as u32, ((y + dy) % w) as u32).0 != first {
                        return None;
                    }
                }
            }
            *cell = match colours.iter().position(|c| *c == first) {
                Some(i) => i,
                None if colours.len() < 2 => {
                    colours.push(first);
                    colours.len() - 1
                }
                None => return None,
            };
        }
    }
    if colours.len() != 2 {
        return None;
    }
    let luma = |c: [u8; 3]| 299 * u32::from(c[0]) + 587 * u32::from(c[1]) + 114 * u32::from(c[2]);
    let dark = usize::from(luma(colours[1]) < luma(colours[0]));
    let mut cells = [0u8; 8];
    for (row, line) in grid.iter().enumerate() {
        for (column, c) in line.iter().enumerate() {
            if *c == dark {
                cells[row] |= 0x80 >> column;
            }
        }
    }
    let rgb = |c: [u8; 3]| (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]);
    Some((cells, rgb(colours[dark]), rgb(colours[1 - dark])))
}

/// An 8x8 PNG of a pattern in the given colours.
pub(crate) fn png(cells: &[u8; 8], fore: u32, back: u32) -> Vec<u8> {
    let rgb = |c: u32| image::Rgb([(c >> 16) as u8, (c >> 8) as u8, c as u8]);
    let picture = image::RgbImage::from_fn(8, 8, |x, y| if cells[y as usize] & (0x80 >> x) != 0 { rgb(fore) } else { rgb(back) });
    let mut out = std::io::Cursor::new(Vec::new());
    // Encoding an in-memory 8x8 picture cannot fail.
    let _ = picture.write_to(&mut out, image::ImageFormat::Png);
    out.into_inner()
}

/// The cells of parallel lines `period` cells apart at 0, 45, 90 or 135 degrees (counterclockwise from
/// horizontal).
fn lines(angle: i32, period: usize) -> [u8; 8] {
    let mut cells = [0u8; 8];
    for (row, line) in cells.iter_mut().enumerate() {
        for column in 0..8 {
            let on = match angle.rem_euclid(180) {
                0 => row % period == 0,
                90 => column % period == 0,
                45 => (row + column) % period == period - 1,
                _ => (column + 8 - row) % period == 0,
            };
            if on {
                *line |= 0x80 >> column;
            }
        }
    }
    cells
}

/// The cells of a hatch: `style` single, double (crossed) or triple (crossed and diagonal) lines at `rotation`
/// degrees (counterclockwise; snapped to 45-degree steps) `distance` twips apart (2, 4 or 8 cells of 15 twips).
pub(crate) fn hatch(style: &str, rotation: f64, distance: i32) -> [u8; 8] {
    let angle = ((rotation / 45.0).round() as i32 * 45).rem_euclid(180);
    let cells = f64::from(distance.max(1)) / 15.0;
    let period = [2usize, 4, 8].into_iter().min_by(|a, b| (*a as f64 - cells).abs().total_cmp(&(*b as f64 - cells).abs())).unwrap_or(4);
    let mut out = lines(angle, period);
    let mut add = |a: i32| {
        for (o, l) in out.iter_mut().zip(lines(a, period)) {
            *o |= l;
        }
    };
    if matches!(style, "double" | "triple") {
        add(angle + 90);
    }
    if style == "triple" {
        add(angle + 45);
    }
    out
}

/// The hatch (style, rotation in degrees, distance in twips) whose cells are `cells`, if there is one.
pub(crate) fn as_hatch(cells: &[u8; 8]) -> Option<(&'static str, i32, i32)> {
    for style in ["single", "double", "triple"] {
        for angle in [0, 45, 90, 135] {
            for period in [2, 4, 8] {
                let distance = period * 15;
                if hatch(style, f64::from(angle), distance) == *cells {
                    return Some((style, angle, distance));
                }
            }
        }
    }
    None
}

impl TextWarp {
    /// The DrawingML preset (`a:prstTxWarp prst`).
    pub(crate) fn drawingml(self) -> &'static str {
        match self {
            TextWarp::ArchUp => "textArchUp",
            TextWarp::ArchDown => "textArchDown",
            TextWarp::Wave => "textWave1",
            TextWarp::DoubleWave => "textDoubleWave1",
            TextWarp::SlantUp => "textSlantUp",
            TextWarp::SlantDown => "textSlantDown",
            TextWarp::Inflate => "textInflate",
            TextWarp::Deflate => "textDeflate",
        }
    }
    /// The warp of a DrawingML preset: arches, curves and pours as arches, waves, slants and cascades, inflates and
    /// deflates (None for plain text and the other presets).
    pub(crate) fn from_drawingml(name: &str) -> Option<TextWarp> {
        Some(match name {
            "textArchUp" | "textArchUpPour" | "textCurveUp" => TextWarp::ArchUp,
            "textArchDown" | "textArchDownPour" | "textCurveDown" => TextWarp::ArchDown,
            "textWave1" | "textWave2" => TextWarp::Wave,
            "textDoubleWave1" | "textWave4" => TextWarp::DoubleWave,
            "textSlantUp" | "textCascadeUp" => TextWarp::SlantUp,
            "textSlantDown" | "textCascadeDown" => TextWarp::SlantDown,
            "textInflate" | "textInflateTop" | "textInflateBottom" => TextWarp::Inflate,
            "textDeflate" | "textDeflateTop" | "textDeflateBottom" => TextWarp::Deflate,
            _ => return None,
        })
    }
    /// The OfficeArt geometry text shape type (Word's WordArt in .doc and RTF).
    pub(crate) fn office_art(self) -> u16 {
        match self {
            TextWarp::ArchUp => 144,
            TextWarp::ArchDown => 145,
            TextWarp::Wave => 156,
            TextWarp::DoubleWave => 157,
            TextWarp::Inflate => 160,
            TextWarp::Deflate => 161,
            TextWarp::SlantUp => 172,
            TextWarp::SlantDown => 173,
        }
    }
    pub(crate) fn from_office_art(kind: u16) -> Option<TextWarp> {
        Some(match kind {
            144 | 148 | 152 => TextWarp::ArchUp,
            145 | 149 | 153 => TextWarp::ArchDown,
            156 | 158 => TextWarp::Wave,
            157 | 159 => TextWarp::DoubleWave,
            160 | 162 | 164 => TextWarp::Inflate,
            161 | 163 | 165 => TextWarp::Deflate,
            154 | 172 => TextWarp::SlantUp,
            155 | 173 => TextWarp::SlantDown,
            _ => return None,
        })
    }
    /// The OpenDocument fontwork type (`draw:enhanced-geometry draw:type`).
    pub(crate) fn odf(self) -> &'static str {
        match self {
            TextWarp::ArchUp => "fontwork-arch-up-curve",
            TextWarp::ArchDown => "fontwork-arch-down-curve",
            TextWarp::Wave => "fontwork-wave",
            TextWarp::DoubleWave => "mso-spt157",
            TextWarp::SlantUp => "fontwork-slant-up",
            TextWarp::SlantDown => "fontwork-slant-down",
            TextWarp::Inflate => "fontwork-inflate",
            TextWarp::Deflate => "mso-spt161",
        }
    }
    pub(crate) fn from_odf(name: &str) -> Option<TextWarp> {
        if let Some(n) = name.strip_prefix("mso-spt").and_then(|n| n.parse::<u16>().ok()) {
            return TextWarp::from_office_art(n);
        }
        Some(match name {
            "fontwork-arch-up-curve" | "fontwork-arch-up-pour" | "fontwork-curve-up" => TextWarp::ArchUp,
            "fontwork-arch-down-curve" | "fontwork-arch-down-pour" | "fontwork-curve-down" => TextWarp::ArchDown,
            "fontwork-wave" => TextWarp::Wave,
            "fontwork-slant-up" => TextWarp::SlantUp,
            "fontwork-slant-down" => TextWarp::SlantDown,
            "fontwork-inflate" => TextWarp::Inflate,
            _ => return None,
        })
    }
    /// The top and bottom of the bent text at `u` (0 at the box's left edge, 1 at its right), as fractions of the
    /// box's height from its top.
    pub(crate) fn envelope(self, u: f64) -> (f64, f64) {
        use std::f64::consts::PI;
        const BEND: f64 = 0.3;
        let u = u.clamp(0.0, 1.0);
        // Arches, waves and slants move a band of the box's height less the bend; inflates and deflates move the
        // top and bottom apart or together.
        let band = |offset: f64| (offset, offset + 1.0 - BEND);
        match self {
            TextWarp::ArchUp => band(BEND * (1.0 - (PI * u).sin())),
            TextWarp::ArchDown => band(BEND * (PI * u).sin()),
            TextWarp::Wave => band(BEND * 0.5 * (1.0 - (2.0 * PI * u).sin())),
            TextWarp::DoubleWave => band(BEND * 0.5 * (1.0 - (4.0 * PI * u).sin())),
            TextWarp::SlantUp => band(BEND * (1.0 - u)),
            TextWarp::SlantDown => band(BEND * u),
            TextWarp::Inflate => {
                let pinch = BEND * (1.0 - (PI * u).sin());
                (pinch, 1.0 - pinch)
            }
            TextWarp::Deflate => {
                let pinch = BEND * (PI * u).sin();
                (pinch, 1.0 - pinch)
            }
        }
    }
}

/// The colour WordArt's glyphs are filled with: its first coloured run's (black when none is coloured).
pub(crate) fn text_colour(shape: &super::extras::Shape) -> u32 {
    shape.paragraphs.iter().flat_map(|p| &p.runs).find_map(|r| r.style.color).unwrap_or(0) & 0xFF_FFFF
}

/// A pattern of cells in the given colours.
pub(crate) fn pattern(cells: [u8; 8], fore: u32, back: u32) -> FillPattern {
    FillPattern { cells, fore: fore & 0xFF_FFFF, back: back & 0xFF_FFFF }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_hatches_and_pictures_map_to_cells_and_back() {
        for (name, cells) in PRESETS {
            assert_eq!(preset_name(cells), *name, "{name}");
        }
        assert_eq!(preset("ltUpDiag"), Some(hatch("single", 45.0, 120)));
        assert_eq!(preset("cross"), Some(hatch("double", 0.0, 120)));
        assert_eq!(as_hatch(&hatch("double", 45.0, 60)), Some(("double", 45, 60)));
        assert_eq!(as_hatch(&preset("pct50").unwrap()), Some(("single", 135, 30)));
        assert_eq!(as_hatch(&preset("pct5").unwrap()), None);
        let cells = preset("diagCross").unwrap();
        assert_eq!(from_picture(&png(&cells, 0x00_3366, 0xFF_EECC)), Some((cells, 0x00_3366, 0xFF_EECC)));
        // Lighter foregrounds come back inverted: the same picture.
        let (inverted, fore, back) = from_picture(&png(&cells, 0xFF_FFFF, 0)).unwrap();
        assert_eq!((inverted.map(|r| !r), fore, back), (cells, 0, 0xFF_FFFF));
        assert_eq!(pattern(cells, 0, 0xFF_FFFF).average(), {
            let set = f64::from(cells.iter().map(|r| r.count_ones()).sum::<u32>()) / 64.0;
            let v = (255.0 * (1.0 - set)).round() as u32;
            (v << 16) | (v << 8) | v
        });
    }

    #[test]
    fn warps_have_names_in_each_format_and_envelopes_inside_the_box() {
        let all = [
            TextWarp::ArchUp,
            TextWarp::ArchDown,
            TextWarp::Wave,
            TextWarp::DoubleWave,
            TextWarp::SlantUp,
            TextWarp::SlantDown,
            TextWarp::Inflate,
            TextWarp::Deflate,
        ];
        for w in all {
            assert_eq!(TextWarp::from_drawingml(w.drawingml()), Some(w));
            assert_eq!(TextWarp::from_office_art(w.office_art()), Some(w));
            assert_eq!(TextWarp::from_odf(w.odf()), Some(w));
            for k in 0..=10 {
                let (top, bottom) = w.envelope(f64::from(k) / 10.0);
                assert!((0.0..=1.0).contains(&top) && (0.0..=1.0).contains(&bottom) && bottom - top > 0.3, "{w:?} {k}");
            }
        }
        // An arch up is highest in the middle; a slant up is higher on the right.
        assert!(TextWarp::ArchUp.envelope(0.5).0 < TextWarp::ArchUp.envelope(0.0).0);
        assert!(TextWarp::SlantUp.envelope(1.0).0 < TextWarp::SlantUp.envelope(0.0).0);
    }
}
