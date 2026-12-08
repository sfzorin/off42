//! Colour glyphs: COLR layers and gradients, sbix bitmaps read one glyph at a time, fonts a host supplies by file
//! or table by table. The faces are built outside the registry (registering fonts would change which face other
//! tests' text falls back to), except for registration tests whose fonts use only Private Use Area characters.
use super::fonts::{self, Face, FontTables};
use super::layout::{GlyphRun, Item, Layout, Page, PlacedGlyph};
use super::{colr, drawing, writer};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

static COLR_TEST: &[u8] = include_bytes!("../../../fixtures/colr-test.ttf");
static SBIX_TEST: &[u8] = include_bytes!("../../../fixtures/sbix-test.ttf");

fn glyph(face: &Face, c: char) -> u16 {
    face.glyph(c).unwrap_or_else(|| panic!("{c:?} in {}", face.family))
}

/// The pixel at (x, y) of a picture.
fn pixel(p: &super::layout::Picture, x: u32, y: u32) -> [u8; 4] {
    let k = ((y * p.width + x) * 4) as usize;
    [p.rgba[k], p.rgba[k + 1], p.rgba[k + 2], p.rgba[k + 3]]
}

fn near(a: [u8; 4], b: [u8; 4], tolerance: u8) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= tolerance)
}

#[test]
fn colr_glyphs_draw_their_layers_gradients_and_composites() {
    let face = fonts::unregistered_face(COLR_TEST, 0, None);
    assert!(face.color && !face.bitmap);
    assert!(colr::colour_glyph(face, glyph(face, 'a'), 25.0).is_none(), "a plain outline glyph");
    // 25 points: 100 pixels per em; the ink (100..900 × 0..800 units) is 80 pixels square, with a pixel of margin.
    let draw = |c: char| colr::colour_glyph(face, glyph(face, c), 25.0).unwrap_or_else(|| panic!("{c:?} drawn"));
    let (layers, left, bottom, width, height) = draw('A');
    assert_eq!((layers.width, layers.height), (82, 82));
    assert!((left - 0.09).abs() < 1e-9 && (bottom + 0.01).abs() < 1e-9 && (width - 0.82).abs() < 1e-9 && (height - 0.82).abs() < 1e-9);
    // COLRv0: the blue bar over the left half of the red square, and nothing outside the square.
    assert_eq!(pixel(&layers, 20, 40), [0, 0, 255, 255]);
    assert_eq!(pixel(&layers, 60, 40), [255, 0, 0, 255]);
    assert_eq!(pixel(&layers, 0, 0)[3], 0);
    // A linear gradient from red on the left to blue on the right.
    let (linear, ..) = draw('\u{1F600}');
    let (l, m, r) = (pixel(&linear, 2, 40), pixel(&linear, 41, 40), pixel(&linear, 79, 40));
    assert!(l[0] > 240 && l[2] < 15 && r[2] > 240 && r[0] < 15, "{l:?} {r:?}");
    assert!(near(m, [128, 0, 128, 255], 8), "half way: {m:?}");
    assert_eq!(pixel(&linear, 41, 10), m, "the colour changes across, not down");
    // A radial gradient: green in the middle, red at a radius of 400 units and beyond (the square's corners).
    let (radial, ..) = draw('\u{1F601}');
    assert!(near(pixel(&radial, 41, 41), [0, 255, 0, 255], 12), "{:?}", pixel(&radial, 41, 41));
    assert!(near(pixel(&radial, 2, 2), [255, 0, 0, 255], 2), "{:?}", pixel(&radial, 2, 2));
    // A sweep gradient: red just above the axis to the right of the centre (0°), blue just below it (360°).
    let (sweep, ..) = draw('\u{1F602}');
    let (above, below) = (pixel(&sweep, 75, 39), pixel(&sweep, 75, 42));
    assert!(above[0] > 230 && below[2] > 230, "{above:?} {below:?}");
    let opposite = pixel(&sweep, 6, 41);
    assert!(near(opposite, [128, 0, 128, 255], 10), "180°: {opposite:?}");
    // Layers: a yellow square under green "source in" a blue bar, so green on the left and yellow on the right.
    let (composite, ..) = draw('\u{1F603}');
    assert_eq!(pixel(&composite, 20, 40), [0, 255, 0, 255]);
    assert_eq!(pixel(&composite, 60, 40), [255, 255, 0, 255]);
}

fn text_item(face: &'static Face, text: &str, size: f64) -> Item {
    let mut glyphs = Vec::new();
    let mut x = 0.0;
    for (at, c) in text.char_indices() {
        let id = glyph(face, c);
        let advance = face.advance_em(id) * size;
        glyphs.push(PlacedGlyph { id, x, dy: 0.0, advance, text: at..at + c.len_utf8() });
        x += advance;
    }
    let run = GlyphRun { face, synthetic_bold: false, synthetic_italic: false, rtl: false, glyphs };
    Item::Text {
        x: 0.0,
        y: 0.0,
        width: x,
        text: text.into(),
        font: super::layout::Font { size, ..Default::default() },
        color: [0, 0, 0],
        underline: false,
        strike: false,
        link: None,
        glyphs: Some(Arc::new(run)),
    }
}

#[test]
fn colour_glyphs_print_as_pictures_over_invisible_text_and_plain_glyphs_as_text() {
    let face = fonts::unregistered_face(COLR_TEST, 0, None);
    let item = text_item(face, "A\u{1F600}a", 20.0);
    let layout = Layout { pages: vec![Page { page: crate::rich::PageSettings::default(), items: vec![item.clone()] }], outline: Vec::new() };
    let pdf = writer::pdf(&layout, &writer::Info::default()).unwrap();
    let doc = lopdf::Document::load_mem(&pdf).unwrap();
    let (_, page) = doc.get_pages().into_iter().next().unwrap();
    let content = String::from_utf8_lossy(&doc.get_page_content(page)).into_owned();
    let resources = doc.get_dictionary(page).unwrap().get(b"Resources").unwrap().as_dict().unwrap();
    let images = resources.get(b"XObject").unwrap().as_dict().unwrap().len();
    assert_eq!(images, 2, "the two colour glyphs are pictures");
    assert_eq!(content.matches(" Do Q").count(), 2, "{content}");
    // Colour glyphs are invisible text (copied text keeps them); the plain glyph after them is shown.
    let hidden = content.find("3 Tr").expect("invisible text");
    let shown = content[hidden..].find("0 Tr").expect("the plain glyph is shown");
    assert!(content[hidden + shown..].contains("Tj"), "{content}");
    let text = doc.extract_text(&[1]).unwrap();
    assert!(text.contains("A\u{1F600}a"), "{text:?}");
    // The Pages view draws the same pictures, and the plain glyph's outline.
    let drawn = drawing::text_drawing(&item).unwrap();
    assert_eq!(drawn.pictures.len(), 2);
    assert!(!drawn.outlines.is_empty());
    let (x, y, w, h, _) = &drawn.pictures[1];
    // 20 points: 80 pixels per em; the ink (0.8 em, 64 pixels) starts 0.1 em in, with a pixel of margin on each side.
    assert!((x - (20.0 + (0.1 - 1.0 / 80.0) * 20.0)).abs() < 0.01 && (w - 66.0 / 4.0).abs() < 0.01 && *y < 20.0, "{x} {y} {w} {h}");
}

#[test]
fn sbix_bitmaps_come_from_the_nearest_strike_with_dupes_and_mirrored_copies() {
    let face = fonts::unregistered_face(SBIX_TEST, 0, None);
    assert!(face.bitmap && !face.color);
    let red = glyph(face, '\u{F0000}');
    let small = face.sbix_image(red, 10).unwrap();
    let large = face.sbix_image(red, 30).unwrap();
    assert_eq!((small.ppem, large.ppem, small.y), (20, 40, -4));
    let (picture, left, bottom, width, _) = writer::bitmap(face, red, 12.0).expect("a bitmap");
    assert_eq!(pixel(&picture, 3, 3), [0, 0, 255, 255], "48 pixels per em: the 40 strike");
    assert!(left.abs() < 1e-9 && (bottom + 0.1).abs() < 1e-9 && (width - 1.0).abs() < 1e-9);
    let (same, ..) = writer::bitmap(face, glyph(face, '\u{F0001}'), 12.0).expect("a dupe");
    assert_eq!(same.rgba, picture.rgba);
    let (half, ..) = writer::bitmap(face, glyph(face, '\u{F0002}'), 12.0).unwrap();
    let (mirror, ..) = writer::bitmap(face, glyph(face, '\u{F0003}'), 12.0).unwrap();
    assert_eq!((pixel(&half, 2, 2), pixel(&half, 38, 2)[3]), ([0, 160, 0, 255], 0));
    assert_eq!((pixel(&mirror, 2, 2)[3], pixel(&mirror, 38, 2)), (0, [0, 160, 0, 255]), "flipped");
}

/// A font served table by table from its file's bytes, counting what is read.
struct Tables {
    data: &'static [u8],
    whole_sbix: AtomicUsize,
    sbix_bytes: AtomicUsize,
}

impl Tables {
    fn record(&self, tag: [u8; 4]) -> Option<(usize, usize)> {
        let count = usize::from(u16::from_be_bytes([self.data[4], self.data[5]]));
        (0..count).map(|k| &self.data[12 + 16 * k..28 + 16 * k]).find(|r| r[..4] == tag).map(|r| {
            let be = |i: usize| u32::from_be_bytes([r[i], r[i + 1], r[i + 2], r[i + 3]]) as usize;
            (be(8), be(12))
        })
    }
}

impl FontTables for Tables {
    fn table(&self, tag: [u8; 4]) -> Option<Vec<u8>> {
        if &tag == b"sbix" {
            self.whole_sbix.fetch_add(1, Ordering::Relaxed);
        }
        let (at, len) = self.record(tag)?;
        Some(self.data[at..at + len].to_vec())
    }
    fn table_range(&self, tag: [u8; 4], offset: u64, length: u64) -> Option<Vec<u8>> {
        let (at, len) = self.record(tag)?;
        let (offset, length) = (offset as usize, length as usize);
        if offset + length > len {
            return None;
        }
        if &tag == b"sbix" {
            self.sbix_bytes.fetch_add(length, Ordering::Relaxed);
        }
        Some(self.data[at + offset..at + offset + length].to_vec())
    }
}

#[test]
fn fonts_supplied_table_by_table_read_their_bitmaps_one_glyph_at_a_time() {
    let tables = Arc::new(Tables { data: SBIX_TEST, whole_sbix: AtomicUsize::new(0), sbix_bytes: AtomicUsize::new(0) });
    let face = fonts::unregistered_tables_face(tables.clone());
    assert!(face.bitmap && face.ttf.tables().sbix.is_none(), "the sbix table is not in memory");
    let (picture, ..) = writer::bitmap(face, glyph(face, '\u{F0000}'), 12.0).expect("a bitmap read from the host");
    assert_eq!(pixel(&picture, 0, 0), [0, 0, 255, 255]);
    let (sbix_at, sbix_len) = tables.record(*b"sbix").unwrap();
    let _ = sbix_at;
    let read = tables.sbix_bytes.load(Ordering::Relaxed);
    assert_eq!(tables.whole_sbix.load(Ordering::Relaxed), 0, "the bitmap table is never read whole");
    assert!(read > 0 && read < sbix_len, "{read} of {sbix_len} bytes");
    // Registered, the family resolves to a face with the same bitmaps (whichever registration of the test font
    // came first: the file registration test registers the same font).
    fonts::register_font_tables(tables).unwrap();
    assert!(fonts::family_registered("Off42 Sbix Test"));
    let (resolved, ..) = fonts::resolve("Off42 Sbix Test", false, false, false);
    assert_eq!(resolved.family, "Off42 Sbix Test");
    let (again, ..) = writer::bitmap(resolved, glyph(resolved, '\u{F0000}'), 12.0).unwrap();
    assert_eq!(again.rgba, picture.rgba);
}

#[test]
fn font_files_are_registered_by_path_without_reading_them_whole() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/sbix-test.ttf");
    let names = fonts::register_font_file(&path).unwrap();
    assert_eq!(fonts::register_font_file(&path).unwrap(), names, "registered once");
    assert!(fonts::family_registered("Off42 Sbix Test"));
    assert!(fonts::register_font_file(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).is_err());
    // The mapped file is the file.
    assert_eq!(fonts::map_file(&path).unwrap(), SBIX_TEST);
}

/// Apple Color Emoji (about 190 MB, nearly all sbix bitmaps) is mapped, not read, and its emoji print as pictures.
#[test]
fn apple_color_emoji_is_mapped_and_its_bitmaps_print() {
    let path = std::path::Path::new("/System/Library/Fonts/Apple Color Emoji.ttc");
    if !path.exists() {
        eprintln!("skipped: no Apple Color Emoji on this system");
        return;
    }
    let data = fonts::map_file(path).unwrap();
    assert!(data.len() > 64 << 20, "larger than a registered font may be");
    let face = fonts::unregistered_face(data, 0, None);
    assert!(face.bitmap, "{}", face.family);
    let (picture, _, _, width, height) = writer::bitmap(face, glyph(face, '😀'), 12.0).expect("the grinning face");
    assert!(picture.width >= 40 && width > 0.5 && height > 0.5);
    let coloured = picture.rgba.chunks_exact(4).filter(|p| p[3] > 200 && p[0] > 200 && p[1] > 150 && p[2] < 120).count();
    assert!(coloured > 100, "yellow pixels: {coloured}");
}

/// System font folders are memory-mapped (so the size limit of fonts read into memory does not keep Apple Color
/// Emoji out of the emoji chain); the provider is not added to the registry here.
#[test]
fn system_fonts_are_mapped_rather_than_read() {
    use super::fonts::FontProvider;
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let provider = fonts::SystemFonts::new(vec![fixtures]);
    let faces = provider.faces();
    let sbix = faces.iter().find(|f| f.families.iter().any(|n| n == "Off42 Sbix Test")).expect("the sbix test font is listed");
    assert_eq!(provider.map(sbix), Some(SBIX_TEST));
    let colr = faces.iter().find(|f| f.families.iter().any(|n| n == "Colr Test")).expect("the COLR test font is listed");
    assert_eq!(provider.map(colr).map(<[u8]>::len), Some(COLR_TEST.len()));
}
