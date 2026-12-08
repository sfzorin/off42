//! Fonts of the print layout: the document's own font families resolved to real font files, with a fallback chain
//! per script, so a PDF and a printed page show the document's typefaces and every script it is written in.
//!
//! Faces come from three places, best first:
//!
//! - fonts a host registers ([`register_font`], [`register_font_file`], [`register_font_dir`],
//!   [`register_font_tables`]): the browser hands over font bytes it fetched from the app's own static files (see
//!   [`needs`]), the iPad/iPhone app the system fonts CoreText names (by file path, or table by table), desktop hosts
//!   the off42 font pack. Files are memory-mapped, so only the parts a document uses are read (Apple Color Emoji is
//!   about 190 MB, almost all of it bitmaps of other emoji);
//! - [`FontProvider`]s: on macOS, Windows, Linux and Android the system's font folders ([`SystemFonts`], scanned on
//!   first use; `OFF42_FONT_DIRS` replaces the folder list, "none" turns them off); hosts may add their own;
//! - the bundled Noto Sans, the last resort for Latin, Greek and Cyrillic and the face of documents that name no font
//!   (or one that neither the computer nor the font library has).
//!
//! A family the document names resolves to the same family, then to the off42 font library's substitute for it
//! (Calibri → Carlito, Arial → Liberation Sans; [`fonts42::resolve`]), then to a generic face of its kind
//! (monospaced, serif) and finally to Noto Sans. A character the chosen face lacks comes from the first face of its
//! script's chain (Arabic, Hebrew, Chinese/Japanese, Korean, Thai, Devanagari, emoji and others) that has it.
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// A loaded face: the font program and what the layout and the PDF need to know about it.
pub struct Face {
    /// Stable within the process; faces are never unloaded.
    pub id: usize,
    /// The family name (typographic family if the font has one).
    pub family: String,
    /// PostScript name (or a name made from the family) for the PDF.
    pub postscript: String,
    keys: Vec<String>,
    pub bold: bool,
    pub italic: bool,
    pub weight: u16,
    pub mono: bool,
    pub ttf: ttf_parser::Face<'static>,
    pub(crate) shaper: rustybuzz::Face<'static>,
    pub units_per_em: f64,
    /// Whether the licence allows embedding the outlines (otherwise the PDF draws them as paths).
    pub embeddable: bool,
    /// Glyphs are bitmaps (sbix, CBDT: colour emoji) rather than outlines.
    pub bitmap: bool,
    /// Glyphs may be colour layers (a `COLR` table with its `CPAL` palette: Noto Color Emoji on Android); see
    /// [`super::colr`].
    pub color: bool,
    /// The `sbix` bitmaps (Apple Color Emoji), read one glyph at a time.
    sbix: Option<Sbix>,
    /// Where it came from: "bundled", "registered" or the file it was read from.
    pub source: String,
}

impl std::fmt::Debug for Face {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Face").field("id", &self.id).field("family", &self.family).field("bold", &self.bold).field("italic", &self.italic).finish()
    }
}

impl Face {
    /// Glyph of `c`, if the face has one.
    pub fn glyph(&self, c: char) -> Option<u16> {
        self.ttf.glyph_index(c).map(|g| g.0)
    }
    pub fn has(&self, c: char) -> bool {
        self.ttf.glyph_index(c).is_some()
    }
    /// Advance of a glyph in ems.
    pub fn advance_em(&self, glyph: u16) -> f64 {
        f64::from(self.ttf.glyph_hor_advance(ttf_parser::GlyphId(glyph)).unwrap_or(0)) / self.units_per_em
    }
    /// The `sbix` image of a glyph from the strike nearest `ppem` (the smallest at least as large): its PNG or JPEG
    /// data, its origin offset in pixels, the strike's pixels per em and whether it is mirrored.
    pub(crate) fn sbix_image(&self, glyph: u16, ppem: u16) -> Option<SbixImage> {
        self.sbix.as_ref()?.image(glyph, ppem)
    }
}

// MARK: - sbix

/// A host's font, table by table (see [`register_font_tables`]).
pub trait FontTables: Send + Sync {
    /// The whole table with this tag, or None if the font has none.
    fn table(&self, tag: [u8; 4]) -> Option<Vec<u8>>;
    /// `length` bytes of a table from `offset` (None past its end). Bitmap tables (`sbix`) are read this way, one
    /// glyph at a time; the default reads the whole table.
    fn table_range(&self, tag: [u8; 4], offset: u64, length: u64) -> Option<Vec<u8>> {
        let table = self.table(tag)?;
        let start = usize::try_from(offset).ok()?;
        let end = start.checked_add(usize::try_from(length).ok()?)?;
        table.get(start..end).map(<[u8]>::to_vec)
    }
}

/// Where a face's `sbix` table is read from.
#[derive(Clone)]
enum SbixData {
    /// In memory or memory-mapped.
    Slice(&'static [u8]),
    /// Read in ranges from the host.
    Source(Arc<dyn FontTables>),
}

/// A glyph image of an `sbix` strike.
pub(crate) struct SbixImage {
    pub data: Vec<u8>,
    pub x: i16,
    pub y: i16,
    pub ppem: u16,
    pub flip: bool,
}

/// The strikes of an `sbix` table; glyph images are read when they are drawn.
#[derive(Clone)]
struct Sbix {
    data: SbixData,
    glyphs: u16,
    /// Pixels per em and offset of each strike.
    strikes: Vec<(u16, u64)>,
}

impl Sbix {
    fn read(&self, offset: u64, len: usize) -> Option<Cow<'static, [u8]>> {
        match &self.data {
            SbixData::Slice(d) => {
                let start = usize::try_from(offset).ok()?;
                d.get(start..start.checked_add(len)?).map(Cow::Borrowed)
            }
            SbixData::Source(s) => s.table_range(*b"sbix", offset, len as u64).filter(|v| v.len() == len).map(Cow::Owned),
        }
    }
    fn parse(data: SbixData, glyphs: u16) -> Option<Sbix> {
        let mut sbix = Sbix { data, glyphs, strikes: Vec::new() };
        let head = sbix.read(0, 8)?;
        let count = u32::from_be_bytes([head[4], head[5], head[6], head[7]]).min(64) as usize;
        let offsets = sbix.read(8, count * 4)?;
        for k in 0..count {
            let offset = u64::from(u32::from_be_bytes([offsets[k * 4], offsets[k * 4 + 1], offsets[k * 4 + 2], offsets[k * 4 + 3]]));
            if let Some(strike) = sbix.read(offset, 2) {
                sbix.strikes.push((u16::from_be_bytes([strike[0], strike[1]]), offset));
            }
        }
        sbix.strikes.sort_unstable();
        (!sbix.strikes.is_empty()).then_some(sbix)
    }
    fn image(&self, glyph: u16, ppem: u16) -> Option<SbixImage> {
        let strike = self.strikes.iter().find(|s| s.0 >= ppem).or_else(|| self.strikes.last())?;
        let mut glyph = glyph;
        let mut flip = false;
        // `dupe` (and Apple's `flip`, a mirrored copy) name another glyph's image.
        for _ in 0..4 {
            if glyph >= self.glyphs {
                return None;
            }
            let at = self.read(strike.1 + 4 + u64::from(glyph) * 4, 8)?;
            let start = u64::from(u32::from_be_bytes([at[0], at[1], at[2], at[3]]));
            let end = u64::from(u32::from_be_bytes([at[4], at[5], at[6], at[7]]));
            if end < start + 8 || end - start > 16 << 20 {
                return None;
            }
            let record = self.read(strike.1 + start, (end - start) as usize)?;
            let x = i16::from_be_bytes([record[0], record[1]]);
            let y = i16::from_be_bytes([record[2], record[3]]);
            match &record[4..8] {
                b"dupe" | b"flip" if record.len() >= 10 => {
                    flip ^= &record[4..8] == b"flip";
                    glyph = u16::from_be_bytes([record[8], record[9]]);
                }
                b"png " | b"jpg " => return Some(SbixImage { data: record[8..].to_vec(), x, y, ppem: strike.0, flip }),
                // Apple's compressed images (Apple Color Emoji on iOS 27), decoded to PNG.
                b"emjc" => return super::emjc::png(&record[8..]).map(|data| SbixImage { data, x, y, ppem: strike.0, flip }),
                _ => return None,
            }
        }
        None
    }
}
/// A face's description from a [`FontProvider`], before it is loaded.
#[derive(Clone, Debug, Default)]
pub struct FaceInfo {
    /// Family names (typographic and legacy) as the font states them.
    pub families: Vec<String>,
    pub bold: bool,
    pub italic: bool,
    pub weight: u16,
    pub mono: bool,
    /// Ids of the [`SCRIPTS`] the font says it covers (OS/2 Unicode ranges), a hint for fallback.
    pub scripts: Vec<&'static str>,
    /// The font file's name, lower case (script chains also name files).
    pub file_name: String,
    /// Identifies the face for [`FontProvider::load`] (for example "path#index").
    pub key: String,
}

/// A source of fonts the layout may load on demand.
pub trait FontProvider: Send + Sync {
    /// The faces on offer (called once, when a face is first needed).
    fn faces(&self) -> Vec<FaceInfo>;
    /// The face as a standalone font file (or a collection; the face whose families match is used).
    fn load(&self, face: &FaceInfo) -> Option<Vec<u8>>;
    /// The face's file (or collection) mapped into memory for the life of the process, read only where the layout
    /// needs it; providers that cannot map files return None and are asked to [`load`](Self::load) the face.
    fn map(&self, _face: &FaceInfo) -> Option<&'static [u8]> {
        None
    }
}

/// Text and colour emoji bitmaps of a face may be large; files beyond this are not read into memory (they are
/// memory-mapped instead, see [`FontProvider::map`]).
#[cfg(not(target_arch = "wasm32"))]
const MAX_FONT_FILE: u64 = 320 * 1024 * 1024;
/// Bytes a host may register in one call ([`register_font`]); files ([`register_font_file`]) are memory-mapped and
/// tables ([`register_font_tables`]) read on demand, so they may be larger.
const MAX_REGISTERED: usize = 64 * 1024 * 1024;
/// A font file or collection that is memory-mapped (and only partly read).
#[cfg(not(target_arch = "wasm32"))]
const MAX_MAPPED: u64 = 4 << 30;
/// Tables other than `sbix` that [`register_font_tables`] reads whole, in all.
const MAX_TABLES: usize = 256 * 1024 * 1024;

fn normalise(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Weight words some fonts keep in their legacy family name ("Noto Sans SC Thin", "Arial Black").
const WEIGHT_WORDS: [&str; 14] =
    ["thin", "extralight", "ultralight", "light", "semilight", "regular", "book", "medium", "semibold", "demibold", "bold", "extrabold", "black", "heavy"];

fn keys_of(families: &[String]) -> Vec<String> {
    let mut keys = Vec::new();
    for f in families {
        let k = normalise(f);
        if k.is_empty() {
            continue;
        }
        if let Some(stripped) = WEIGHT_WORDS.iter().find_map(|w| k.strip_suffix(w)).filter(|s| !s.is_empty()) {
            keys.push(stripped.to_owned());
        }
        keys.push(k);
    }
    keys.sort();
    keys.dedup();
    keys
}

// MARK: - Scripts

/// A writing system with the fonts that usually cover it. Ids and web file names are those of LBL42
/// (`label42::scripts`), so the browser fetches the same files from `fonts/scripts/`.
pub struct Script {
    pub id: &'static str,
    pub name: &'static str,
    /// A letter a covering font must have.
    pub sample: char,
    ranges: &'static [(u32, u32)],
    /// Family names to try, best first.
    families: &'static [&'static str],
    /// System font file names to try after the families (macOS, Windows, Linux, Android).
    files: &'static [&'static str],
    /// The Noto file the browser fetches for it (empty: none is published).
    pub web: &'static str,
}

macro_rules! script {
    ($id:literal, $name:literal, $sample:literal, $ranges:expr, $web:literal, [$($f:literal),* $(,)?], [$($file:literal),* $(,)?]) => {
        Script { id: $id, name: $name, sample: $sample, ranges: $ranges, web: $web, families: &[$($f),*], files: &[$($file),*] }
    };
}

pub static SCRIPTS: &[Script] = &[
    script!("emoji", "Emoji", '😀', &[(0x1F000, 0x1F0FF), (0x1F200, 0x1F2FF), (0x1F300, 0x1FAFF)], "NotoEmoji-Regular.ttf",
        ["Noto Color Emoji", "Apple Color Emoji", "Segoe UI Emoji", "Noto Emoji", "Twemoji Mozilla", "EmojiOne Color", "Segoe UI Symbol"],
        ["NotoColorEmoji.ttf", "Apple Color Emoji.ttc", "seguiemj.ttf", "NotoEmoji-Regular.ttf"]),
    script!("cjk", "Chinese and Japanese", '漢',
        &[(0x2E80, 0x2FDF), (0x3000, 0x303F), (0x3040, 0x30FF), (0x3100, 0x312F), (0x31A0, 0x31FF), (0x3200, 0x33FF),
          (0x3400, 0x4DBF), (0x4E00, 0x9FFF), (0xF900, 0xFAFF), (0xFE30, 0xFE4F), (0xFF00, 0xFFEF), (0x20000, 0x3134F)],
        "NotoSansSC-Regular.ttf",
        ["Noto Sans SC", "Noto Sans CJK SC", "Source Han Sans SC", "PingFang SC", "Microsoft YaHei", "Hiragino Sans GB",
         "Noto Sans JP", "Noto Sans CJK JP", "Hiragino Sans", "Hiragino Kaku Gothic ProN", "Yu Gothic", "Meiryo",
         "Noto Sans TC", "Noto Sans CJK TC", "PingFang TC", "Microsoft JhengHei", "SimSun", "MS Gothic", "Droid Sans Fallback"],
        ["Hiragino Sans GB.ttc", "ヒラギノ角ゴシック W3.ttc", "STHeiti Light.ttc", "Songti.ttc", "Arial Unicode.ttf", "msyh.ttc",
         "YuGothR.ttc", "msgothic.ttc", "simsun.ttc", "NotoSansCJK-Regular.ttc", "NotoSansCJKsc-Regular.otf", "NotoSansSC-Regular.otf",
         "NotoSansJP-Regular.otf", "wqy-microhei.ttc", "wqy-zenhei.ttc", "DroidSansFallbackFull.ttf", "NotoSansCJK-Regular.ttc"]),
    script!("hangul", "Korean", '한', &[(0x1100, 0x11FF), (0x3130, 0x318F), (0xA960, 0xA97F), (0xAC00, 0xD7AF), (0xD7B0, 0xD7FF)],
        "NotoSansKR-Regular.ttf",
        ["Noto Sans KR", "Noto Sans CJK KR", "Apple SD Gothic Neo", "Malgun Gothic", "Gulim", "NanumGothic"],
        ["AppleSDGothicNeo.ttc", "AppleGothic.ttf", "malgun.ttf", "gulim.ttc", "NotoSansCJK-Regular.ttc", "NotoSansKR-Regular.otf", "NanumGothic.ttf"]),
    script!("arabic", "Arabic", 'ب', &[(0x0600, 0x06FF), (0x0750, 0x077F), (0x0870, 0x08FF), (0xFB50, 0xFDFF), (0xFE70, 0xFEFF)],
        "NotoSansArabic-Regular.ttf",
        ["Noto Sans Arabic", "Noto Naskh Arabic", "Geeza Pro", "Arial", "Segoe UI", "Tahoma", "DejaVu Sans"],
        ["GeezaPro.ttc", "SFArabic.ttf", "Baghdad.ttc", "segoeui.ttf", "arial.ttf", "tahoma.ttf", "NotoSansArabic-Regular.ttf",
         "NotoNaskhArabic-Regular.ttf", "NotoSansArabicUI-Regular.ttf", "DejaVuSans.ttf"]),
    script!("hebrew", "Hebrew", 'א', &[(0x0590, 0x05FF), (0xFB1D, 0xFB4F)], "NotoSansHebrew-Regular.ttf",
        ["Noto Sans Hebrew", "Arial Hebrew", "Arial", "Segoe UI", "David", "DejaVu Sans"],
        ["SFHebrew.ttf", "ArialHB.ttc", "Raanana.ttc", "segoeui.ttf", "arial.ttf", "NotoSansHebrew-Regular.ttf", "DejaVuSans.ttf"]),
    script!("thai", "Thai", 'ก', &[(0x0E00, 0x0E7F)], "NotoSansThai-Regular.ttf",
        ["Noto Sans Thai", "Thonburi", "Tahoma", "Leelawadee UI", "Leelawadee"],
        ["ThonburiUI.ttc", "Thonburi.ttc", "Silom.ttf", "LeelawUI.ttf", "tahoma.ttf", "NotoSansThai-Regular.ttf", "Loma.ttf", "Garuda.ttf"]),
    script!("lao", "Lao", 'ກ', &[(0x0E80, 0x0EFF)], "NotoSansLao-Regular.ttf", ["Noto Sans Lao", "Lao Sangam MN"],
        ["Lao Sangam MN.ttf", "Lao MN.ttc", "LeelawUI.ttf", "NotoSansLao-Regular.ttf"]),
    script!("khmer", "Khmer", 'ក', &[(0x1780, 0x17FF), (0x19E0, 0x19FF)], "NotoSansKhmer-Regular.ttf", ["Noto Sans Khmer", "Khmer Sangam MN"],
        ["Khmer Sangam MN.ttf", "Khmer MN.ttc", "LeelawUI.ttf", "NotoSansKhmer-Regular.ttf"]),
    script!("myanmar", "Myanmar", 'က', &[(0x1000, 0x109F), (0xAA60, 0xAA7F)], "NotoSansMyanmar-Regular.ttf", ["Noto Sans Myanmar", "Myanmar Text"],
        ["NotoSansMyanmar.ttc", "Myanmar Sangam MN.ttc", "Myanmar MN.ttc", "mmrtext.ttf", "NotoSansMyanmar-Regular.ttf"]),
    script!("devanagari", "Devanagari", 'क', &[(0x0900, 0x097F), (0xA8E0, 0xA8FF)], "NotoSansDevanagari-Regular.ttf",
        ["Noto Sans Devanagari", "Kohinoor Devanagari", "Devanagari Sangam MN", "Nirmala UI", "Mangal"],
        ["Kohinoor.ttc", "Devanagari Sangam MN.ttc", "ITFDevanagari.ttc", "Nirmala.ttf", "mangal.ttf", "NotoSansDevanagari-Regular.ttf", "Lohit-Devanagari.ttf"]),
    script!("bengali", "Bengali", 'ক', &[(0x0980, 0x09FF)], "NotoSansBengali-Regular.ttf", ["Noto Sans Bengali", "Kohinoor Bangla", "Nirmala UI"],
        ["KohinoorBangla.ttc", "Bangla Sangam MN.ttc", "Nirmala.ttf", "NotoSansBengali-Regular.ttf"]),
    script!("gurmukhi", "Gurmukhi", 'ਕ', &[(0x0A00, 0x0A7F)], "NotoSansGurmukhi-Regular.ttf", ["Noto Sans Gurmukhi", "Nirmala UI"],
        ["Gurmukhi Sangam MN.ttc", "Gurmukhi MN.ttc", "Nirmala.ttf", "NotoSansGurmukhi-Regular.ttf"]),
    script!("gujarati", "Gujarati", 'ક', &[(0x0A80, 0x0AFF)], "NotoSansGujarati-Regular.ttf", ["Noto Sans Gujarati", "Kohinoor Gujarati", "Nirmala UI"],
        ["KohinoorGujarati.ttc", "Gujarati Sangam MN.ttc", "Nirmala.ttf", "NotoSansGujarati-Regular.ttf"]),
    script!("oriya", "Odia", 'କ', &[(0x0B00, 0x0B7F)], "NotoSansOriya-Regular.ttf", ["Noto Sans Oriya", "Nirmala UI"],
        ["NotoSansOriya.ttc", "Oriya Sangam MN.ttc", "Nirmala.ttf", "NotoSansOriya-Regular.ttf"]),
    script!("tamil", "Tamil", 'க', &[(0x0B80, 0x0BFF)], "NotoSansTamil-Regular.ttf", ["Noto Sans Tamil", "Tamil Sangam MN", "Nirmala UI"],
        ["Tamil Sangam MN.ttc", "Tamil MN.ttc", "Nirmala.ttf", "NotoSansTamil-Regular.ttf"]),
    script!("telugu", "Telugu", 'క', &[(0x0C00, 0x0C7F)], "NotoSansTelugu-Regular.ttf", ["Noto Sans Telugu", "Kohinoor Telugu", "Nirmala UI"],
        ["KohinoorTelugu.ttc", "Telugu Sangam MN.ttc", "Nirmala.ttf", "NotoSansTelugu-Regular.ttf"]),
    script!("kannada", "Kannada", 'ಕ', &[(0x0C80, 0x0CFF)], "NotoSansKannada-Regular.ttf", ["Noto Sans Kannada", "Nirmala UI"],
        ["NotoSansKannada.ttc", "Kannada Sangam MN.ttc", "Nirmala.ttf", "NotoSansKannada-Regular.ttf"]),
    script!("malayalam", "Malayalam", 'ക', &[(0x0D00, 0x0D7F)], "NotoSansMalayalam-Regular.ttf", ["Noto Sans Malayalam", "Nirmala UI"],
        ["Malayalam Sangam MN.ttc", "Malayalam MN.ttc", "Nirmala.ttf", "NotoSansMalayalam-Regular.ttf"]),
    script!("sinhala", "Sinhala", 'ක', &[(0x0D80, 0x0DFF)], "NotoSansSinhala-Regular.ttf", ["Noto Sans Sinhala", "Nirmala UI"],
        ["Sinhala Sangam MN.ttc", "Sinhala MN.ttc", "Nirmala.ttf", "NotoSansSinhala-Regular.ttf"]),
    script!("tibetan", "Tibetan", 'ཀ', &[(0x0F00, 0x0FFF)], "NotoSerifTibetan-Regular.ttf", ["Noto Serif Tibetan", "Kailasa", "Microsoft Himalaya"],
        ["Kailasa.ttc", "himalaya.ttf", "NotoSerifTibetan-Regular.ttf"]),
    script!("georgian", "Georgian", 'ა', &[(0x10A0, 0x10FF), (0x1C90, 0x1CBF), (0x2D00, 0x2D2F)], "NotoSansGeorgian-Regular.ttf",
        ["Noto Sans Georgian", "Sylfaen", "Segoe UI", "DejaVu Sans"],
        ["SFGeorgian.ttf", "sylfaen.ttf", "segoeui.ttf", "NotoSansGeorgian-Regular.ttf", "DejaVuSans.ttf"]),
    script!("armenian", "Armenian", 'Ա', &[(0x0530, 0x058F), (0xFB13, 0xFB17)], "NotoSansArmenian-Regular.ttf",
        ["Noto Sans Armenian", "Mshtakan", "Sylfaen", "Segoe UI", "DejaVu Sans"],
        ["SFArmenian.ttf", "NotoSansArmenian.ttc", "Mshtakan.ttc", "sylfaen.ttf", "segoeui.ttf", "NotoSansArmenian-Regular.ttf", "DejaVuSans.ttf"]),
    script!("ethiopic", "Ethiopic", 'አ', &[(0x1200, 0x139F), (0x2D80, 0x2DDF)], "NotoSansEthiopic-Regular.ttf", ["Noto Sans Ethiopic", "Kefa", "Ebrima"],
        ["KefaIII.ttf", "Kefa.ttc", "ebrima.ttf", "NotoSansEthiopic-Regular.ttf"]),
    script!("symbols", "Symbols", '★', &[(0x2000, 0x2BFF), (0x1F100, 0x1F1FF)], "NotoSansSymbols2-Regular.ttf",
        ["Noto Sans Symbols 2", "Noto Sans Symbols", "Apple Symbols", "Segoe UI Symbol", "DejaVu Sans", "Arial Unicode MS"],
        ["Apple Symbols.ttf", "Arial Unicode.ttf", "seguisym.ttf", "DejaVuSans.ttf", "NotoSansSymbols2-Regular.ttf"]),
];

/// The script of `c` among those the bundled font lacks (Latin, Greek and Cyrillic have none).
pub fn script_of(c: char) -> Option<&'static Script> {
    let u = u32::from(c);
    SCRIPTS.iter().find(|s| s.ranges.iter().any(|&(a, b)| (a..=b).contains(&u)))
}

/// Which national variant Han characters take: the layout passes the paragraph's hint (kana make it Japanese,
/// Hangul Korean), so a Chinese character among Japanese text uses a Japanese face when the system has both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Han {
    #[default]
    Chinese,
    Japanese,
    Korean,
}

const JAPANESE_FIRST: [&str; 7] = ["Noto Sans JP", "Noto Sans CJK JP", "Hiragino Sans", "Hiragino Kaku Gothic ProN", "Yu Gothic", "Meiryo", "MS Gothic"];
const KOREAN_FIRST: [&str; 4] = ["Noto Sans KR", "Noto Sans CJK KR", "Apple SD Gothic Neo", "Malgun Gothic"];

/// Faces of monospaced text when the document's font is missing.
const MONO: [&str; 13] = [
    "Courier New", "Liberation Mono", "Cousine", "Menlo", "Consolas", "DejaVu Sans Mono", "Noto Sans Mono", "Droid Sans Mono",
    "SF Mono", "Monaco", "IBM Plex Mono", "Roboto Mono", "Courier",
];
/// Faces of serif text when the document's font is missing.
const SERIF: [&str; 7] = ["Times New Roman", "Liberation Serif", "Tinos", "Times", "Noto Serif", "DejaVu Serif", "Georgia"];

// MARK: - Registry

struct Listed {
    provider: Box<dyn FontProvider>,
    faces: Option<Vec<FaceInfo>>,
}

#[derive(Default)]
struct Registry {
    faces: Vec<&'static Face>,
    /// Ids of faces hosts registered (searched before providers).
    registered: Vec<usize>,
    providers: Vec<Listed>,
    /// Provider face key → loaded face id (None: it failed to load).
    loaded: HashMap<String, Option<usize>>,
    families: HashMap<(String, bool, bool), Option<(usize, bool, bool)>>,
    fallbacks: HashMap<(char, Han), Option<usize>>,
    /// Whether the system provider was added (lazily, so registering fonts does not scan the disk).
    system_added: bool,
    /// Files registered by path and the families they added (a file registered again is not mapped again).
    #[cfg(not(target_arch = "wasm32"))]
    files: HashMap<String, Vec<String>>,
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut r = Registry::default();
        let data = suite42_pdf_text::noto_sans();
        let face = build_face(0, data, 0, "bundled".into(), None).expect("the bundled Noto Sans parses");
        r.faces.push(Box::leak(Box::new(face)));
        Mutex::new(r)
    })
}

fn lock() -> std::sync::MutexGuard<'static, Registry> {
    let mut r = registry().lock().unwrap_or_else(|e| e.into_inner());
    if !r.system_added {
        r.system_added = true;
        #[cfg(not(target_arch = "wasm32"))]
        r.providers.push(Listed { provider: Box::new(SystemFonts::from_env()), faces: None });
    }
    r
}

fn name_strings(face: &ttf_parser::Face<'_>, id: u16) -> Vec<String> {
    names_of(face.names(), id)
}

/// The strings of a naming table's records with this id: its Unicode records, or, when it has none (Apple's own
/// fonts such as Apple Color Emoji and Menlo), its Macintosh Roman records.
fn names_of(names: ttf_parser::name::Names<'_>, id: u16) -> Vec<String> {
    let mut unicode: Vec<String> = Vec::new();
    let mut roman: Vec<String> = Vec::new();
    for n in names.into_iter().filter(|n| n.name_id == id) {
        if n.is_unicode() {
            unicode.extend(n.to_string());
        } else if n.platform_id == ttf_parser::PlatformId::Macintosh && n.encoding_id == 0 {
            roman.push(mac_roman(n.name));
        }
    }
    let mut out = if unicode.iter().any(|s| !s.trim().is_empty()) { unicode } else { roman };
    out.retain(|s| !s.trim().is_empty());
    out.dedup();
    out
}

/// Text in the Mac OS Roman encoding.
fn mac_roman(bytes: &[u8]) -> String {
    const HIGH: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{A0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{F8FF}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";
    let high: Vec<char> = HIGH.chars().collect();
    bytes.iter().map(|b| if *b < 0x80 { char::from(*b) } else { high.get(usize::from(b - 0x80)).copied().unwrap_or('\u{FFFD}') }).collect()
}

/// A face of a font file; `tables`, for a font a host supplies table by table, is where its `sbix` bitmaps are.
fn build_face(id: usize, data: &'static [u8], index: u32, source: String, tables: Option<Arc<dyn FontTables>>) -> Option<Face> {
    let ttf = ttf_parser::Face::parse(data, index).ok()?;
    let glyphs = ttf.number_of_glyphs();
    let sbix = match tables {
        Some(t) => Sbix::parse(SbixData::Source(t), glyphs),
        None => ttf.raw_face().table(ttf_parser::Tag::from_bytes(b"sbix")).and_then(|d| Sbix::parse(SbixData::Slice(d), glyphs)),
    };
    let mut families = name_strings(&ttf, ttf_parser::name_id::TYPOGRAPHIC_FAMILY);
    families.extend(name_strings(&ttf, ttf_parser::name_id::FAMILY));
    families.dedup();
    let family = families.first().cloned().unwrap_or_else(|| "Unnamed".into());
    let postscript = name_strings(&ttf, ttf_parser::name_id::POST_SCRIPT_NAME)
        .into_iter()
        .find(|n| n.is_ascii())
        .unwrap_or_else(|| family.chars().filter(char::is_ascii_alphanumeric).collect());
    let weight = ttf.weight().to_number();
    // Apple Color Emoji has a `glyf` table of empty outlines besides its bitmaps.
    let bitmap = sbix.is_some() || (ttf.tables().cbdt.is_some() && ttf.tables().glyf.is_none() && ttf.tables().cff.is_none());
    let color = ttf.tables().colr.is_some() && !bitmap;
    let embeddable = suite42_pdf_text::glyphs::outlines_embeddable(&ttf);
    let shaper = rustybuzz::Face::from_face(ttf.clone());
    Some(Face {
        id,
        keys: keys_of(&families),
        family,
        postscript,
        bold: weight >= 600 || ttf.is_bold(),
        italic: ttf.is_italic() || ttf.is_oblique(),
        weight,
        mono: ttf.is_monospaced(),
        units_per_em: f64::from(ttf.units_per_em().max(16)),
        ttf,
        shaper,
        embeddable,
        bitmap,
        color,
        sbix,
        source,
    })
}

/// The bundled Noto Sans.
pub fn bundled() -> &'static Face {
    registry().lock().unwrap_or_else(|e| e.into_inner()).faces[0]
}

/// Faces of a font file or collection, added to the registry.
fn add_faces(r: &mut Registry, data: &'static [u8], source: &str, registered: bool, tables: Option<Arc<dyn FontTables>>) -> Vec<usize> {
    let count = ttf_parser::fonts_in_collection(data).unwrap_or(1).clamp(1, 256);
    let mut ids = Vec::new();
    for index in 0..count {
        let id = r.faces.len();
        if let Some(face) = build_face(id, data, index, source.to_owned(), tables.clone()) {
            // A face already registered with the same names and style is kept.
            if registered && r.registered.iter().any(|k| {
                let f = r.faces[*k];
                f.postscript == face.postscript && f.bold == face.bold && f.italic == face.italic && f.ttf.number_of_glyphs() == face.ttf.number_of_glyphs()
            }) {
                continue;
            }
            r.faces.push(Box::leak(Box::new(face)));
            if registered {
                r.registered.push(id);
            }
            ids.push(id);
        }
    }
    if !ids.is_empty() {
        r.families.clear();
        r.fallbacks.clear();
    }
    ids
}

/// Registers a font (TrueType/OpenType file or collection) for layout and PDF output: the browser and mobile hosts
/// call this with fonts they fetched or read. Returns the family names it added; a font registered again is kept
/// once. Registered fonts take precedence over system fonts.
pub fn register_font(data: Vec<u8>) -> Result<Vec<String>, String> {
    if data.len() > MAX_REGISTERED {
        return Err("The font file is too large.".into());
    }
    if ttf_parser::Face::parse(&data, 0).is_err() {
        return Err("The file is not a TrueType or OpenType font.".into());
    }
    let data: &'static [u8] = Box::leak(data.into_boxed_slice());
    Ok(register_data(data, "registered", None))
}

fn register_data(data: &'static [u8], source: &str, tables: Option<Arc<dyn FontTables>>) -> Vec<String> {
    let mut r = registry().lock().unwrap_or_else(|e| e.into_inner());
    let ids = add_faces(&mut r, data, source, true, tables);
    let mut names: Vec<String> = ids.iter().map(|id| r.faces[*id].family.clone()).collect();
    names.dedup();
    names
}

/// A font file mapped into memory for the life of the process: pages are read from disk when the layout touches
/// them, so a large collection costs only what a document uses.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn map_file(path: &std::path::Path) -> Result<&'static [u8], String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    if len > MAX_MAPPED {
        return Err("The font file is too large.".into());
    }
    if len < 12 {
        return Err("The file is not a TrueType or OpenType font.".into());
    }
    // SAFETY: the mapping is read only and font files are not rewritten while an app runs; like a font the system
    // maps for its own text, a file replaced underneath would show its new bytes, not corrupt memory safety of
    // the parsers, which bounds-check every read.
    let map = unsafe { memmap2::Mmap::map(&file) }.map_err(|e| e.to_string())?;
    let map: &'static memmap2::Mmap = Box::leak(Box::new(map));
    Ok(&map[..])
}

/// Registers a font file from disk (see [`register_font`]), for example a system font's file that CoreText names on
/// iOS. The file is memory-mapped and read only where the layout needs it, so large collections such as Apple Color
/// Emoji (about 190 MB of bitmaps) cost what a document uses. Registering the same path again returns its families
/// without mapping it again.
#[cfg(not(target_arch = "wasm32"))]
pub fn register_font_file(path: &std::path::Path) -> Result<Vec<String>, String> {
    let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned();
    if let Some(names) = registry().lock().unwrap_or_else(|e| e.into_inner()).files.get(&key) {
        return Ok(names.clone());
    }
    let data = map_file(path)?;
    if ttf_parser::Face::parse(data, 0).is_err() {
        return Err("The file is not a TrueType or OpenType font.".into());
    }
    let names = register_data(data, &key, None);
    registry().lock().unwrap_or_else(|e| e.into_inner()).files.insert(key, names.clone());
    Ok(names)
}

/// Tables [`register_font_tables`] reads whole (`sbix` bitmaps are read one glyph at a time).
const TABLES: [&[u8; 4]; 40] = [
    b"head", b"hhea", b"maxp", b"hmtx", b"cmap", b"name", b"OS/2", b"post", b"glyf", b"loca", b"CFF ", b"CFF2", b"kern",
    b"GDEF", b"GSUB", b"GPOS", b"BASE", b"JSTF", b"MATH", b"morx", b"kerx", b"trak", b"ankr", b"feat", b"vhea", b"vmtx",
    b"VORG", b"fvar", b"avar", b"gvar", b"HVAR", b"VVAR", b"MVAR", b"STAT", b"COLR", b"CPAL", b"CBDT", b"CBLC", b"meta",
    b"cvt ",
];

/// Registers a font a host supplies table by table (see [`FontTables`]): on iOS, the tables CoreText gives for a
/// system font (`CTFontCopyTable`) whether or not its file can be read. Every table but `sbix` is read now; `sbix`
/// bitmaps (Apple Color Emoji) are read one glyph at a time when they are drawn. Returns the family names added.
pub fn register_font_tables(source: Arc<dyn FontTables>) -> Result<Vec<String>, String> {
    let (data, has_sbix) = tables_font(source.as_ref())?;
    Ok(register_data(data, "registered", has_sbix.then_some(source)))
}

/// A font file made of a host's tables (all but `sbix`), and whether the font has `sbix` bitmaps.
fn tables_font(source: &dyn FontTables) -> Result<(&'static [u8], bool), String> {
    let mut tables = std::collections::BTreeMap::new();
    let mut total = 0usize;
    for tag in TABLES {
        if let Some(data) = source.table(*tag).filter(|d| !d.is_empty()) {
            total += data.len();
            if total > MAX_TABLES {
                return Err("The font is too large.".into());
            }
            tables.insert(*tag, data);
        }
    }
    if !(tables.contains_key(b"head") && tables.contains_key(b"hhea") && tables.contains_key(b"maxp")) {
        return Err("The tables are not a TrueType or OpenType font.".into());
    }
    let cff = tables.contains_key(b"CFF ") || tables.contains_key(b"CFF2");
    let mut data = suite42_pdf_text::glyphs::sfnt(&tables);
    if cff {
        data[..4].copy_from_slice(b"OTTO");
    }
    if ttf_parser::Face::parse(&data, 0).is_err() {
        return Err("The tables are not a TrueType or OpenType font.".into());
    }
    let has_sbix = source.table_range(*b"sbix", 0, 8).is_some_and(|h| h.len() == 8);
    Ok((Box::leak(data.into_boxed_slice()), has_sbix))
}

/// A face outside the registry, for tests: registering fonts changes which face other tests' text falls back to.
#[cfg(test)]
pub(crate) fn unregistered_face(data: &'static [u8], index: u32, tables: Option<Arc<dyn FontTables>>) -> &'static Face {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(1 << 20);
    let face = build_face(NEXT.fetch_add(1, Ordering::Relaxed), data, index, "test".into(), tables).expect("a font");
    Box::leak(Box::new(face))
}

/// A face of a host's tables outside the registry, for tests.
#[cfg(test)]
pub(crate) fn unregistered_tables_face(source: Arc<dyn FontTables>) -> &'static Face {
    let (data, has_sbix) = tables_font(source.as_ref()).expect("font tables");
    unregistered_face(data, 0, has_sbix.then_some(source))
}

/// Registers every font file in a folder (for example the off42 font pack); returns how many families were added.
#[cfg(not(target_arch = "wasm32"))]
pub fn register_font_dir(dir: &std::path::Path) -> usize {
    let mut files = Vec::new();
    system::walk(dir, 3, &mut files);
    files.sort();
    files.iter().filter_map(|f| register_font_file(f).ok()).map(|names| names.len()).sum()
}

/// Adds a source of fonts searched after registered fonts (and before the system's).
pub fn add_provider(provider: Box<dyn FontProvider>) {
    let mut r = lock();
    let at = r.providers.len().saturating_sub(1);
    r.providers.insert(at, Listed { provider, faces: None });
    r.families.clear();
    r.fallbacks.clear();
}

/// Families of the fonts hosts registered, sorted.
pub fn registered_families() -> Vec<String> {
    let r = registry().lock().unwrap_or_else(|e| e.into_inner());
    let mut names: Vec<String> = r.registered.iter().map(|id| r.faces[*id].family.clone()).collect();
    names.sort();
    names.dedup();
    names
}

/// Loads the provider face `info` of provider `p`.
fn load_listed(r: &mut Registry, p: usize, info: &FaceInfo) -> Option<usize> {
    if let Some(found) = r.loaded.get(&info.key) {
        return *found;
    }
    let mapped = r.providers[p].provider.map(info);
    let data = mapped.or_else(|| r.providers[p].provider.load(info).map(|data| &*Box::leak(data.into_boxed_slice())));
    let id = data.and_then(|data| {
        let count = ttf_parser::fonts_in_collection(data).unwrap_or(1).clamp(1, 256);
        let wanted = keys_of(&info.families);
        // A mapped collection: the face its key names ("path#index"); otherwise the face whose names and style
        // match the description.
        let keyed = mapped.and(info.key.rsplit_once('#')).and_then(|(_, i)| i.parse::<u32>().ok()).filter(|i| *i < count);
        let index = keyed.or_else(|| (0..count)
            .find(|i| {
                ttf_parser::Face::parse(data, *i).ok().is_some_and(|f| {
                    let mut names = name_strings(&f, ttf_parser::name_id::TYPOGRAPHIC_FAMILY);
                    names.extend(name_strings(&f, ttf_parser::name_id::FAMILY));
                    keys_of(&names).iter().any(|k| wanted.contains(k)) && f.is_italic() == info.italic && (f.weight().to_number() >= 600) == info.bold
                })
            }))
            .unwrap_or(0);
        let id = r.faces.len();
        let face = build_face(id, data, index, info.key.clone(), None)?;
        r.faces.push(Box::leak(Box::new(face)));
        Some(id)
    });
    r.loaded.insert(info.key.clone(), id);
    id
}

fn listed(r: &mut Registry, p: usize) -> Vec<FaceInfo> {
    if r.providers[p].faces.is_none() {
        let faces = r.providers[p].provider.faces();
        r.providers[p].faces = Some(faces);
    }
    r.providers[p].faces.clone().unwrap_or_default()
}

/// Style distance of a face from the wanted bold/italic (lower is better).
fn distance(bold: bool, italic: bool, weight: u16, want_bold: bool, want_italic: bool) -> u32 {
    let target: i32 = if want_bold { 700 } else { 400 };
    let w = (i32::from(weight) - target).unsigned_abs();
    let w = if bold != want_bold { w + 1000 } else { w };
    w + if italic != want_italic { 2000 } else { 0 }
}

/// The face of a family (by any of its names), best style match, from registered fonts, then providers.
fn family_face(r: &mut Registry, family: &str, bold: bool, italic: bool) -> Option<usize> {
    let key = normalise(family);
    if key.is_empty() {
        return None;
    }
    let loaded = r
        .faces
        .iter()
        .filter(|f| f.keys.contains(&key))
        .min_by_key(|f| (distance(f.bold, f.italic, f.weight, bold, italic), !r.registered.contains(&f.id)))
        .map(|f| (f.id, distance(f.bold, f.italic, f.weight, bold, italic)));
    if loaded.is_some_and(|(_, d)| d == 0) {
        return loaded.map(|(id, _)| id);
    }
    // A provider may have a closer style.
    for p in 0..r.providers.len() {
        let faces = listed(r, p);
        let best = faces
            .iter()
            .filter(|f| keys_of(&f.families).contains(&key))
            .min_by_key(|f| distance(f.bold, f.italic, f.weight, bold, italic));
        if let Some(info) = best {
            let d = distance(info.bold, info.italic, info.weight, bold, italic);
            if loaded.is_none_or(|(_, have)| d < have) {
                if let Some(id) = load_listed(r, p, info) {
                    return Some(id);
                }
            }
        }
    }
    loaded.map(|(id, _)| id)
}

/// The face a span with `family` (empty: the default) and this style is set in, and whether bold and italic must
/// be synthesised. Monospaced text whose family is missing uses a monospaced face, serif text a serif face; the rest
/// Noto Sans.
pub fn resolve(family: &str, bold: bool, italic: bool, mono: bool) -> (&'static Face, bool, bool) {
    let mut r = lock();
    let cache = (format!("{}{}", if mono { "\u{1}" } else { "" }, normalise(family)), bold, italic);
    let found = match r.families.get(&cache) {
        Some(found) => *found,
        None => {
            let mut names: Vec<String> = Vec::new();
            if !family.trim().is_empty() {
                names.push(family.to_owned());
                if let Some((info, _)) = fonts42::resolve(family) {
                    names.push(info.name.clone());
                }
            }
            let lower = family.to_ascii_lowercase();
            if mono {
                names.extend(MONO.iter().map(|s| s.to_string()));
            } else if ["times", "serif", "georgia", "garamond", "cambria", "book", "roman", "minion", "palatino"].iter().any(|w| lower.contains(w))
                && !lower.contains("sans")
            {
                names.extend(SERIF.iter().map(|s| s.to_string()));
            }
            let id = names.iter().find_map(|n| family_face(&mut r, n, bold, italic));
            let found = id.map(|id| {
                let f = r.faces[id];
                (id, bold && !f.bold, italic && !f.italic)
            });
            r.families.insert(cache, found);
            found
        }
    };
    match found {
        Some((id, b, i)) => (r.faces[id], b, i),
        None => (r.faces[0], bold, italic),
    }
}

/// A face with a glyph for `c` when the span's face lacks it: registered fonts first, then the script's chain of
/// families and files, then any face that has it, then Noto Sans.
pub fn fallback(c: char, han: Han) -> Option<&'static Face> {
    let mut r = lock();
    if let Some(found) = r.fallbacks.get(&(c, han)) {
        return found.map(|id| r.faces[id]);
    }
    let found = find_fallback(&mut r, c, han);
    r.fallbacks.insert((c, han), found);
    found.map(|id| r.faces[id])
}

fn find_fallback(r: &mut Registry, c: char, han: Han) -> Option<usize> {
    let script = script_of(c);
    let has = |r: &Registry, id: usize| r.faces[id].has(c);
    let mut families: Vec<&str> = Vec::new();
    if let Some(s) = script {
        if s.id == "cjk" {
            match han {
                Han::Japanese => families.extend(JAPANESE_FIRST),
                Han::Korean => families.extend(KOREAN_FIRST),
                Han::Chinese => {}
            }
        }
        families.extend(s.families.iter().copied());
    }
    // Registered fonts: the script's families first, then any registered face that has the character.
    for name in &families {
        let key = normalise(name);
        if let Some(id) = r.registered.iter().copied().find(|id| r.faces[*id].keys.contains(&key) && has(r, *id)) {
            return Some(id);
        }
    }
    if let Some(id) = r.registered.iter().copied().find(|id| has(r, *id)) {
        return Some(id);
    }
    // Faces already loaded from providers.
    for name in &families {
        let key = normalise(name);
        if let Some(id) = (1..r.faces.len()).find(|id| r.faces[*id].keys.contains(&key) && has(r, *id)) {
            return Some(id);
        }
    }
    // The script's chain among the providers' faces, by family, then by file name.
    for p in 0..r.providers.len() {
        let faces = listed(r, p);
        for name in &families {
            let key = normalise(name);
            let Some(info) = faces.iter().filter(|f| keys_of(&f.families).contains(&key)).min_by_key(|f| distance(f.bold, f.italic, f.weight, false, false)) else {
                continue;
            };
            if let Some(id) = load_listed(r, p, info).filter(|id| has(r, *id)) {
                return Some(id);
            }
        }
        for file in script.map_or(&[][..], |s| s.files) {
            let file = file.to_lowercase();
            for info in faces.iter().filter(|f| f.file_name == file) {
                if let Some(id) = load_listed(r, p, info).filter(|id| has(r, *id)) {
                    return Some(id);
                }
            }
        }
    }
    if has(r, 0) {
        return Some(0);
    }
    if let Some(id) = (1..r.faces.len()).find(|id| has(r, *id)) {
        return Some(id);
    }
    // Any provider face whose Unicode ranges claim the character (a few at most are loaded).
    for p in 0..r.providers.len() {
        let faces = listed(r, p);
        let mut tried = 0;
        let Some(script) = script else { break };
        for info in faces.iter().filter(|f| f.scripts.contains(&script.id) && !f.bold && !f.italic) {
            if tried >= 4 {
                break;
            }
            if r.loaded.contains_key(&info.key) {
                continue;
            }
            tried += 1;
            if let Some(id) = load_listed(r, p, info).filter(|id| has(r, *id)) {
                return Some(id);
            }
        }
    }
    None
}

/// Whether a registered, loaded or provider face covers `c` without loading anything new (for [`needs`]).
pub fn covered(c: char) -> bool {
    let r = lock();
    r.faces.iter().any(|f| f.has(c))
}

/// Whether some font that a host registered (or the bundled one) covers `c`; system fonts are not consulted.
pub fn covered_without_system(c: char) -> bool {
    let r = registry().lock().unwrap_or_else(|e| e.into_inner());
    r.faces[0].has(c) || r.registered.iter().any(|id| r.faces[*id].has(c))
}

/// Whether a family (or its library substitute) is among the fonts hosts registered.
pub fn family_registered(family: &str) -> bool {
    let r = registry().lock().unwrap_or_else(|e| e.into_inner());
    let mut keys = vec![normalise(family)];
    if let Some((info, _)) = fonts42::resolve(family) {
        keys.push(normalise(&info.name));
    }
    r.registered.iter().any(|id| r.faces[*id].keys.iter().any(|k| keys.contains(k))) || keys.iter().any(|k| r.faces[0].keys.contains(k))
}

/// Whether a family resolves to a real face (registered, loaded or from a provider) rather than the default.
pub fn family_available(family: &str, bold: bool, italic: bool) -> bool {
    let mut r = lock();
    let mut names = vec![family.to_owned()];
    if let Some((info, _)) = fonts42::resolve(family) {
        names.push(info.name.clone());
    }
    names.iter().any(|n| family_face(&mut r, n, bold, italic).is_some())
}

// MARK: - Family ids

/// Interned family names, so layout fonts stay `Copy`.
fn families() -> &'static Mutex<(Vec<String>, HashMap<String, u32>)> {
    static FAMILIES: OnceLock<Mutex<(Vec<String>, HashMap<String, u32>)>> = OnceLock::new();
    FAMILIES.get_or_init(|| Mutex::new((vec![String::new()], HashMap::from([(String::new(), 0)]))))
}

/// The id of a family name (0 is the default family).
pub fn family_id(name: &str) -> u32 {
    let name = name.trim();
    let mut f = families().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(id) = f.1.get(name) {
        return *id;
    }
    let id = f.0.len() as u32;
    f.0.push(name.to_owned());
    f.1.insert(name.to_owned(), id);
    id
}

/// The family name of an id from [`family_id`].
pub fn family_name(id: u32) -> String {
    families().lock().unwrap_or_else(|e| e.into_inner()).0.get(id as usize).cloned().unwrap_or_default()
}

// MARK: - System fonts

/// The system's font folders (macOS, Windows, Linux, Android), indexed by reading each font's naming tables on first
/// use; a face is read when the layout needs it.
#[cfg(not(target_arch = "wasm32"))]
pub struct SystemFonts {
    dirs: Vec<std::path::PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
impl SystemFonts {
    /// The platform's font folders, or those `OFF42_FONT_DIRS` lists (separated by the platform's path separator;
    /// "none" for no system fonts).
    pub fn from_env() -> Self {
        if let Some(list) = std::env::var_os("OFF42_FONT_DIRS") {
            if list == "none" || list.is_empty() {
                return SystemFonts { dirs: Vec::new() };
            }
            return SystemFonts { dirs: std::env::split_paths(&list).collect() };
        }
        // This crate's own tests use only the bundled and registered fonts unless OFF42_FONT_DIRS names folders, so
        // their output does not depend on the machine.
        if cfg!(test) {
            return SystemFonts { dirs: Vec::new() };
        }
        SystemFonts { dirs: system::default_dirs() }
    }
    pub fn new(dirs: Vec<std::path::PathBuf>) -> Self {
        SystemFonts { dirs }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl FontProvider for SystemFonts {
    fn faces(&self) -> Vec<FaceInfo> {
        let mut files = Vec::new();
        for dir in &self.dirs {
            system::walk(dir, 5, &mut files);
        }
        files.sort();
        files.dedup();
        files.iter().flat_map(|f| system::describe(f)).collect()
    }
    fn load(&self, face: &FaceInfo) -> Option<Vec<u8>> {
        let (path, index) = face.key.rsplit_once('#')?;
        system::load(std::path::Path::new(path), index.parse().ok()?)
    }
    fn map(&self, face: &FaceInfo) -> Option<&'static [u8]> {
        let (path, _) = face.key.rsplit_once('#')?;
        map_file(std::path::Path::new(path)).ok()
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod system {
    use super::*;
    use std::io::{Read, Seek, SeekFrom};
    use std::path::{Path, PathBuf};

    pub fn default_dirs() -> Vec<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut dirs: Vec<PathBuf> = Vec::new();
        if cfg!(target_os = "macos") {
            dirs.extend(["/System/Library/Fonts", "/Library/Fonts"].map(PathBuf::from));
            dirs.extend(home.iter().map(|h| h.join("Library/Fonts")));
        } else if cfg!(windows) {
            let windir = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
            dirs.push(windir.join("Fonts"));
            dirs.extend(std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Microsoft\\Windows\\Fonts")));
        } else if cfg!(target_os = "android") {
            dirs.extend(["/system/fonts", "/product/fonts", "/system/font"].map(PathBuf::from));
        } else if cfg!(target_os = "ios") {
            // Where the system can be listed (the simulator, some releases); otherwise the host registers the fonts
            // CoreText names (register_font_file, register_font_tables).
            dirs.push(PathBuf::from("/System/Library/Fonts"));
        } else {
            dirs.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from));
            dirs.extend(home.iter().flat_map(|h| [h.join(".local/share/fonts"), h.join(".fonts")]));
        }
        dirs
    }

    pub fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth > 0 {
                    walk(&path, depth - 1, out);
                }
            } else if path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc" | "otc")) {
                out.push(path);
            }
        }
    }

    fn read_at(file: &mut std::fs::File, offset: u64, len: usize) -> Option<Vec<u8>> {
        if len > 64 * 1024 * 1024 {
            return None;
        }
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut buf = vec![0u8; len];
        file.read_exact(&mut buf).ok()?;
        Some(buf)
    }

    fn be32(d: &[u8], at: usize) -> Option<u32> {
        d.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn be16(d: &[u8], at: usize) -> Option<u16> {
        d.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }

    /// Offsets of the faces of a font file (one for a plain font, several for a collection).
    fn face_offsets(file: &mut std::fs::File) -> Option<Vec<u64>> {
        let head = read_at(file, 0, 12)?;
        if &head[..4] == b"ttcf" {
            let count = be32(&head, 8)?.min(256) as usize;
            let table = read_at(file, 12, count * 4)?;
            Some((0..count).filter_map(|k| be32(&table, k * 4)).map(u64::from).collect())
        } else {
            Some(vec![0])
        }
    }

    /// Table records (tag, offset, length) of the face at `offset`.
    fn tables(file: &mut std::fs::File, offset: u64) -> Option<Vec<([u8; 4], u64, usize)>> {
        let dir = read_at(file, offset, 12)?;
        let count = usize::from(be16(&dir, 4)?).min(512);
        let records = read_at(file, offset + 12, count * 16)?;
        Some(
            (0..count)
                .filter_map(|k| {
                    let r = &records[k * 16..k * 16 + 16];
                    Some(([r[0], r[1], r[2], r[3]], u64::from(be32(r, 8)?), be32(r, 12)? as usize))
                })
                .collect(),
        )
    }

    /// The faces of a font file, from their naming, OS/2, post and head tables only.
    pub fn describe(path: &Path) -> Vec<FaceInfo> {
        let Ok(mut file) = std::fs::File::open(path) else { return Vec::new() };
        let Some(offsets) = face_offsets(&mut file) else { return Vec::new() };
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
        let mut out = Vec::new();
        for (index, offset) in offsets.into_iter().enumerate() {
            let Some(records) = tables(&mut file, offset) else { continue };
            let table = |file: &mut std::fs::File, tag: &[u8; 4], max: usize| {
                records.iter().find(|r| &r.0 == tag).and_then(|r| read_at(file, r.1, r.2.min(max)))
            };
            let Some(name) = table(&mut file, b"name", 1 << 20) else { continue };
            let Some(names) = ttf_parser::name::Table::parse(&name) else { continue };
            let strings = |id: u16| -> Vec<String> { names_of(names.names, id) };
            let mut families = strings(ttf_parser::name_id::TYPOGRAPHIC_FAMILY);
            families.extend(strings(ttf_parser::name_id::FAMILY));
            families.dedup();
            if families.is_empty() {
                continue;
            }
            let os2 = table(&mut file, b"OS/2", 512);
            let os2 = os2.as_deref().and_then(ttf_parser::os2::Table::parse);
            let head = table(&mut file, b"head", 54);
            let mac_style = head.as_deref().and_then(|h| be16(h, 44)).unwrap_or(0);
            let post = table(&mut file, b"post", 32);
            let mono = post.as_deref().and_then(|p| be32(p, 12)).is_some_and(|v| v != 0);
            let weight = os2.map_or(if mac_style & 1 != 0 { 700 } else { 400 }, |t| t.weight().to_number());
            let italic = os2.map_or(mac_style & 2 != 0, |t| matches!(t.style(), ttf_parser::Style::Italic | ttf_parser::Style::Oblique));
            out.push(FaceInfo {
                families,
                bold: weight >= 600,
                italic,
                weight,
                mono,
                scripts: os2.map_or_else(Vec::new, |t| {
                    let ranges = t.unicode_ranges();
                    SCRIPTS.iter().filter(|s| ranges.contains_char(s.sample)).map(|s| s.id).collect()
                }),
                file_name: file_name.clone(),
                key: format!("{}#{index}", path.display()),
            });
        }
        out
    }

    /// A face as a standalone font: the whole file for a plain font, the face's tables for a collection.
    pub fn load(path: &Path, index: usize) -> Option<Vec<u8>> {
        let mut file = std::fs::File::open(path).ok()?;
        if file.metadata().ok()?.len() > MAX_FONT_FILE {
            return None;
        }
        let offsets = face_offsets(&mut file)?;
        if offsets == [0] {
            let mut data = Vec::new();
            file.seek(SeekFrom::Start(0)).ok()?;
            file.read_to_end(&mut data).ok()?;
            return Some(data);
        }
        let records = tables(&mut file, *offsets.get(index)?)?;
        let mut out = std::collections::BTreeMap::new();
        for (tag, offset, len) in records {
            out.insert(tag, read_at(&mut file, offset, len)?);
        }
        let mut data = suite42_pdf_text::glyphs::sfnt(&out);
        // CFF-flavoured faces keep their signature.
        if out.contains_key(b"CFF ") || out.contains_key(b"CFF2") {
            data[..4].copy_from_slice(b"OTTO");
        }
        Some(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_roman_names_are_read_when_a_font_has_no_unicode_names() {
        // A naming table with Macintosh Roman records only (as Apple Color Emoji and Menlo have), then with a
        // Unicode one too.
        let table = |records: &[(u16, u16, u16, &[u8])]| {
            let mut head = vec![0, 0];
            head.extend((records.len() as u16).to_be_bytes());
            head.extend((6 + 12 * records.len() as u16).to_be_bytes());
            let mut strings = Vec::new();
            for (platform, encoding, id, text) in records {
                for v in [*platform, *encoding, 0, *id, text.len() as u16, strings.len() as u16] {
                    head.extend(v.to_be_bytes());
                }
                strings.extend_from_slice(text);
            }
            head.extend(strings);
            head
        };
        let roman = table(&[(1, 0, 1, b"Apple Color Emoji"), (1, 0, 4, b"Caf\x8E \xA5")]);
        let names = ttf_parser::name::Table::parse(&roman).unwrap().names;
        assert_eq!(names_of(names, 1), ["Apple Color Emoji"]);
        assert_eq!(names_of(names, 4), ["Café •"]);
        let mixed = table(&[(1, 0, 1, b"Old Name"), (3, 1, 1, b"\0M\0e\0n\0l\0o")]);
        assert_eq!(names_of(ttf_parser::name::Table::parse(&mixed).unwrap().names, 1), ["Menlo"]);
        assert_eq!(mac_roman(&(0x80..=0xFFu8).collect::<Vec<_>>()).chars().count(), 128);
        assert_eq!(mac_roman(&[0xCA, 0xDB, 0xF0]), "\u{A0}€\u{F8FF}");
    }

    #[test]
    fn emjc_glyph_images_of_sbix_strikes_are_decoded() {
        // An sbix table with one strike (40 ppem) of two glyphs: an emjc image and a PNG.
        let (w, h) = (6usize, 5usize);
        let rgba: Vec<u8> = (0..w * h).flat_map(|i| [(i * 40 % 256) as u8, 200, 30, 255]).collect();
        let emjc = super::super::emjc::tests::encode(w, h, &rgba, &[0, 2, 4]);
        let png = super::super::emjc::png(&emjc).unwrap();
        let glyph = |tag: &[u8; 4], data: &[u8]| [&[0u8, 2, 0, 3][..], tag, data].concat();
        let records = [glyph(b"emjc", &emjc), glyph(b"png ", &png)];
        let mut strike = vec![0, 40, 0, 72];
        let mut at = 4 + 4 * 3;
        for r in &records {
            strike.extend((at as u32).to_be_bytes());
            at += r.len();
        }
        strike.extend((at as u32).to_be_bytes());
        records.iter().for_each(|r| strike.extend(r));
        let mut table = vec![0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0, 12];
        table.extend(strike);
        let sbix = Sbix::parse(SbixData::Slice(Box::leak(table.into_boxed_slice())), 2).unwrap();
        let image = sbix.image(0, 40).unwrap();
        assert_eq!((image.x, image.y, image.ppem), (2, 3, 40));
        assert_eq!(image::load_from_memory(&image.data).unwrap().to_rgba8().into_raw(), rgba);
        assert_eq!(sbix.image(1, 40).unwrap().data, png);
    }

    #[test]
    fn families_resolve_with_weight_words_and_substitutes() {
        assert_eq!(keys_of(&["Noto Sans SC Thin".into()]), vec!["notosanssc".to_string(), "notosansscthin".to_string()]);
        let (face, fake_bold, fake_italic) = resolve("", true, true, false);
        assert_eq!(face.id, 0, "no family: Noto Sans");
        assert!(fake_bold && fake_italic, "Noto Sans has only a regular face here");
        assert_eq!(family_name(family_id("Calibri")), "Calibri");
        assert_eq!(family_id(""), 0);
    }

    #[test]
    fn scripts_have_samples_in_their_ranges() {
        for s in SCRIPTS {
            assert_eq!(script_of(s.sample).map(|x| x.id), Some(s.id), "{}", s.id);
        }
        assert!(script_of('Ж').is_none() && script_of('A').is_none());
    }
}
