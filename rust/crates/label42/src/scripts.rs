//! Label text in scripts the label fonts lack (CJK, Hangul, Arabic, Hebrew, Thai, Indic and others).
//!
//! The label fonts cover Latin, Greek and Cyrillic. Other letters come from a fallback face per script: on the
//! desktop the system's fonts are searched on first use; the browser build has no file system and registers fonts
//! it fetched with `register` (`registerScriptFont` in the JSON API), guided by `needed`. Runs that need shaping
//! (Arabic joining, Indic and Thai marks) and right-to-left runs are shaped with rustybuzz and reordered with the
//! Unicode bidirectional algorithm.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock, RwLock};

/// A writing system with the font files that usually cover it.
pub struct Script {
    pub id: &'static str,
    pub name: &'static str,
    /// A letter of the script a covering font must have.
    pub sample: char,
    ranges: &'static [(u32, u32)],
    /// System font file names to try, best first (macOS, Windows, Linux).
    system: &'static [&'static str],
    /// The Noto file the browser can fetch for it.
    pub web: &'static str,
    /// Letters that only render right with shaping.
    complex: bool,
}

macro_rules! script {
    ($id:literal, $name:literal, $sample:literal, $ranges:expr, $complex:literal, $web:literal, [$($f:literal),* $(,)?]) => {
        Script { id: $id, name: $name, sample: $sample, ranges: $ranges, complex: $complex, web: $web, system: &[$($f),*] }
    };
}

pub static SCRIPTS: &[Script] = &[
    script!("cjk", "Chinese and Japanese", '漢',
        &[(0x2E80, 0x2FDF), (0x3000, 0x303F), (0x3040, 0x30FF), (0x3100, 0x312F), (0x31A0, 0x31FF), (0x3200, 0x33FF),
          (0x3400, 0x4DBF), (0x4E00, 0x9FFF), (0xF900, 0xFAFF), (0xFE30, 0xFE4F), (0xFF00, 0xFFEF), (0x20000, 0x3134F)],
        false, "NotoSansSC-Regular.ttf",
        ["Hiragino Sans GB.ttc", "ヒラギノ角ゴシック W3.ttc", "STHeiti Light.ttc", "Songti.ttc", "Arial Unicode.ttf",
         "msyh.ttc", "YuGothR.ttc", "msgothic.ttc", "simsun.ttc",
         "NotoSansCJK-Regular.ttc", "NotoSansCJKsc-Regular.otf", "NotoSansSC-Regular.otf", "NotoSansJP-Regular.otf",
         "wqy-microhei.ttc", "wqy-zenhei.ttc", "DroidSansFallbackFull.ttf"]),
    script!("hangul", "Korean", '한',
        &[(0x1100, 0x11FF), (0x3130, 0x318F), (0xA960, 0xA97F), (0xAC00, 0xD7AF), (0xD7B0, 0xD7FF)],
        false, "NotoSansKR-Regular.ttf",
        ["AppleSDGothicNeo.ttc", "AppleGothic.ttf", "malgun.ttf", "gulim.ttc",
         "NotoSansCJK-Regular.ttc", "NotoSansKR-Regular.otf", "NanumGothic.ttf"]),
    script!("arabic", "Arabic", 'ب',
        &[(0x0600, 0x06FF), (0x0750, 0x077F), (0x0870, 0x08FF), (0xFB50, 0xFDFF), (0xFE70, 0xFEFF)],
        true, "NotoSansArabic-Regular.ttf",
        ["GeezaPro.ttc", "SFArabic.ttf", "Baghdad.ttc", "segoeui.ttf", "arial.ttf", "tahoma.ttf",
         "NotoSansArabic-Regular.ttf", "NotoNaskhArabic-Regular.ttf", "NotoSansArabicUI-Regular.ttf", "DejaVuSans.ttf"]),
    script!("hebrew", "Hebrew", 'א', &[(0x0590, 0x05FF), (0xFB1D, 0xFB4F)],
        true, "NotoSansHebrew-Regular.ttf",
        ["SFHebrew.ttf", "ArialHB.ttc", "Raanana.ttc", "segoeui.ttf", "arial.ttf",
         "NotoSansHebrew-Regular.ttf", "DejaVuSans.ttf"]),
    script!("thai", "Thai", 'ก', &[(0x0E00, 0x0E7F)],
        true, "NotoSansThai-Regular.ttf",
        ["ThonburiUI.ttc", "Thonburi.ttc", "Silom.ttf", "LeelawUI.ttf", "tahoma.ttf",
         "NotoSansThai-Regular.ttf", "NotoSansThaiUI-Regular.ttf", "Loma.ttf", "Garuda.ttf"]),
    script!("lao", "Lao", 'ກ', &[(0x0E80, 0x0EFF)],
        true, "NotoSansLao-Regular.ttf",
        ["Lao Sangam MN.ttf", "Lao MN.ttc", "LeelawUI.ttf", "NotoSansLao-Regular.ttf"]),
    script!("khmer", "Khmer", 'ក', &[(0x1780, 0x17FF), (0x19E0, 0x19FF)],
        true, "NotoSansKhmer-Regular.ttf",
        ["Khmer Sangam MN.ttf", "Khmer MN.ttc", "LeelawUI.ttf", "NotoSansKhmer-Regular.ttf"]),
    script!("myanmar", "Myanmar", 'က', &[(0x1000, 0x109F), (0xAA60, 0xAA7F)],
        true, "NotoSansMyanmar-Regular.ttf",
        ["NotoSansMyanmar.ttc", "Myanmar Sangam MN.ttc", "Myanmar MN.ttc", "mmrtext.ttf", "NotoSansMyanmar-Regular.ttf"]),
    script!("devanagari", "Devanagari", 'क', &[(0x0900, 0x097F), (0xA8E0, 0xA8FF)],
        true, "NotoSansDevanagari-Regular.ttf",
        ["Kohinoor.ttc", "Devanagari Sangam MN.ttc", "ITFDevanagari.ttc", "Nirmala.ttf", "mangal.ttf",
         "NotoSansDevanagari-Regular.ttf", "Lohit-Devanagari.ttf"]),
    script!("bengali", "Bengali", 'ক', &[(0x0980, 0x09FF)],
        true, "NotoSansBengali-Regular.ttf",
        ["KohinoorBangla.ttc", "Bangla Sangam MN.ttc", "Nirmala.ttf", "NotoSansBengali-Regular.ttf"]),
    script!("gurmukhi", "Gurmukhi", 'ਕ', &[(0x0A00, 0x0A7F)],
        true, "NotoSansGurmukhi-Regular.ttf",
        ["Gurmukhi Sangam MN.ttc", "Gurmukhi MN.ttc", "Nirmala.ttf", "NotoSansGurmukhi-Regular.ttf"]),
    script!("gujarati", "Gujarati", 'ક', &[(0x0A80, 0x0AFF)],
        true, "NotoSansGujarati-Regular.ttf",
        ["KohinoorGujarati.ttc", "Gujarati Sangam MN.ttc", "Nirmala.ttf", "NotoSansGujarati-Regular.ttf"]),
    script!("oriya", "Odia", 'କ', &[(0x0B00, 0x0B7F)],
        true, "NotoSansOriya-Regular.ttf",
        ["NotoSansOriya.ttc", "Oriya Sangam MN.ttc", "Nirmala.ttf", "NotoSansOriya-Regular.ttf"]),
    script!("tamil", "Tamil", 'க', &[(0x0B80, 0x0BFF)],
        true, "NotoSansTamil-Regular.ttf",
        ["Tamil Sangam MN.ttc", "Tamil MN.ttc", "Nirmala.ttf", "NotoSansTamil-Regular.ttf"]),
    script!("telugu", "Telugu", 'క', &[(0x0C00, 0x0C7F)],
        true, "NotoSansTelugu-Regular.ttf",
        ["KohinoorTelugu.ttc", "Telugu Sangam MN.ttc", "Nirmala.ttf", "NotoSansTelugu-Regular.ttf"]),
    script!("kannada", "Kannada", 'ಕ', &[(0x0C80, 0x0CFF)],
        true, "NotoSansKannada-Regular.ttf",
        ["NotoSansKannada.ttc", "Kannada Sangam MN.ttc", "Nirmala.ttf", "NotoSansKannada-Regular.ttf"]),
    script!("malayalam", "Malayalam", 'ക', &[(0x0D00, 0x0D7F)],
        true, "NotoSansMalayalam-Regular.ttf",
        ["Malayalam Sangam MN.ttc", "Malayalam MN.ttc", "Nirmala.ttf", "NotoSansMalayalam-Regular.ttf"]),
    script!("sinhala", "Sinhala", 'ක', &[(0x0D80, 0x0DFF)],
        true, "NotoSansSinhala-Regular.ttf",
        ["Sinhala Sangam MN.ttc", "Sinhala MN.ttc", "Nirmala.ttf", "NotoSansSinhala-Regular.ttf"]),
    script!("tibetan", "Tibetan", 'ཀ', &[(0x0F00, 0x0FFF)],
        true, "NotoSerifTibetan-Regular.ttf",
        ["Kailasa.ttc", "himalaya.ttf", "NotoSerifTibetan-Regular.ttf"]),
    script!("georgian", "Georgian", 'ა', &[(0x10A0, 0x10FF), (0x1C90, 0x1CBF), (0x2D00, 0x2D2F)],
        false, "NotoSansGeorgian-Regular.ttf",
        ["SFGeorgian.ttf", "sylfaen.ttf", "segoeui.ttf", "NotoSansGeorgian-Regular.ttf", "DejaVuSans.ttf"]),
    script!("armenian", "Armenian", 'Ա', &[(0x0530, 0x058F), (0xFB13, 0xFB17)],
        false, "NotoSansArmenian-Regular.ttf",
        ["SFArmenian.ttf", "NotoSansArmenian.ttc", "Mshtakan.ttc", "sylfaen.ttf", "segoeui.ttf",
         "NotoSansArmenian-Regular.ttf", "DejaVuSans.ttf"]),
    script!("ethiopic", "Ethiopic", 'አ', &[(0x1200, 0x139F), (0x2D80, 0x2DDF)],
        true, "NotoSansEthiopic-Regular.ttf",
        ["KefaIII.ttf", "Kefa.ttc", "ebrima.ttf", "NotoSansEthiopic-Regular.ttf"]),
    script!("symbols", "Symbols", '★',
        &[(0x2000, 0x2BFF), (0x1F100, 0x1F1FF)],
        false, "NotoSansSymbols2-Regular.ttf",
        ["Apple Symbols.ttf", "Arial Unicode.ttf", "seguisym.ttf", "DejaVuSans.ttf", "NotoSansSymbols2-Regular.ttf"]),
];

/// The script of `c` among those the label fonts may lack.
pub fn script_of(c: char) -> Option<&'static Script> {
    let u = u32::from(c);
    SCRIPTS.iter().find(|s| s.ranges.iter().any(|&(a, b)| (a..=b).contains(&u)))
}

pub fn find(id: &str) -> Option<&'static Script> {
    SCRIPTS.iter().find(|s| s.id == id)
}

/// A face that covers a script.
pub(crate) struct Fallback {
    pub script: &'static str,
    pub face: ttf_parser::Face<'static>,
    pub shaper: rustybuzz::Face<'static>,
}

fn fallbacks() -> &'static RwLock<Vec<&'static Fallback>> {
    static FALLBACKS: OnceLock<RwLock<Vec<&'static Fallback>>> = OnceLock::new();
    FALLBACKS.get_or_init(|| RwLock::new(vec![]))
}

/// The face index of a font file (a collection holds several) that has `sample`.
fn parse(data: &'static [u8], sample: char) -> Option<ttf_parser::Face<'static>> {
    let count = ttf_parser::fonts_in_collection(data).unwrap_or(1).clamp(1, 64);
    (0..count).filter_map(|i| ttf_parser::Face::parse(data, i).ok()).find(|f| f.glyph_index(sample).is_some())
}

fn add(script: &'static Script, face: ttf_parser::Face<'static>) {
    let shaper = rustybuzz::Face::from_face(face.clone());
    let entry: &'static Fallback = Box::leak(Box::new(Fallback { script: script.id, face, shaper }));
    fallbacks().write().expect("fallback registry").push(entry);
}

/// Adds a font for `script` that the page fetched. A collection is searched for a face with the script's letters.
pub fn register(script: &str, data: Vec<u8>) -> Result<(), String> {
    let script = find(script).ok_or_else(|| format!("LBL42 has no script “{script}”."))?;
    if is_available(script) {
        return Ok(());
    }
    if data.len() > 48 * 1024 * 1024 {
        return Err("The font file is too large.".into());
    }
    let data: &'static [u8] = Box::leak(data.into_boxed_slice());
    let face = parse(data, script.sample).ok_or_else(|| format!("The font has no {} letters.", script.name))?;
    add(script, face);
    Ok(())
}

/// Whether text in `script` can be drawn (a fallback is loaded or the system has one).
pub fn is_available(script: &Script) -> bool {
    lookup(script.sample).is_some()
}

/// Scripts in the document's text that no loaded or system font covers: the browser fetches `web` for each and
/// registers it.
pub fn needed(doc: &crate::design::LabelDocument) -> Vec<&'static Script> {
    let mut out: Vec<&'static Script> = vec![];
    for e in &doc.elements {
        if let crate::design::Kind::Text(t) = &e.kind {
            // The face the text is drawn with (render.rs `Font::new`), not Noto Sans: Noto Sans has Devanagari, the
            // template fonts do not.
            let face = crate::fonts::face(if t.font.is_empty() { crate::fonts::DEFAULT } else { &t.font }, t.bold).0;
            for c in t.content.chars() {
                if let Some(s) = script_of(c) {
                    if !out.iter().any(|o| o.id == s.id) && face.glyph_index(c).is_none() && lookup(c).is_none() {
                        out.push(s);
                    }
                }
            }
        }
    }
    out
}

/// A fallback face with a glyph for `c`, loading system fonts for its script on first use.
pub(crate) fn lookup(c: char) -> Option<&'static Fallback> {
    let script = script_of(c);
    let pick = |list: &[&'static Fallback]| {
        let has = |f: &&&'static Fallback| f.face.glyph_index(c).is_some();
        script.and_then(|s| list.iter().filter(|f| f.script == s.id).find(has)).or_else(|| list.iter().find(has)).copied()
    };
    if let Some(f) = pick(&fallbacks().read().expect("fallback registry")) {
        return Some(f);
    }
    // Another thread may have loaded the script meanwhile, so look again whatever `load` did.
    system::load(script?);
    pick(&fallbacks().read().expect("fallback registry"))
}

mod system {
    use super::*;

    /// Searches the system fonts for `script` once (other threads wait for the search). Returns whether a face was
    /// added.
    pub(super) fn load(script: &'static Script) -> bool {
        static TRIED: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
        let mut tried = TRIED.get_or_init(|| Mutex::new(HashSet::new())).lock().expect("system fonts");
        if !tried.insert(script.id) {
            return false;
        }
        for name in script.system {
            let Some(path) = index().get(&name.to_lowercase()) else { continue };
            let Ok(data) = std::fs::read(path) else { continue };
            let data: &'static [u8] = Box::leak(data.into_boxed_slice());
            if let Some(face) = parse(data, script.sample) {
                add(script, face);
                return true;
            }
        }
        false
    }

    /// Font files of the system by lower-case file name.
    #[cfg(not(target_arch = "wasm32"))]
    fn index() -> &'static HashMap<String, std::path::PathBuf> {
        static INDEX: OnceLock<HashMap<String, std::path::PathBuf>> = OnceLock::new();
        INDEX.get_or_init(|| {
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
            let mut dirs: Vec<std::path::PathBuf> = vec![];
            if cfg!(target_os = "macos") {
                dirs.extend(["/System/Library/Fonts", "/Library/Fonts"].map(Into::into));
                dirs.extend(home.iter().map(|h| h.join("Library/Fonts")));
            } else if cfg!(windows) {
                let windir = std::env::var_os("WINDIR").map_or_else(|| "C:\\Windows".into(), std::path::PathBuf::from);
                dirs.push(windir.join("Fonts"));
                dirs.extend(std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("Microsoft\\Windows\\Fonts")));
            } else {
                dirs.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(Into::into));
                dirs.extend(home.iter().flat_map(|h| [h.join(".local/share/fonts"), h.join(".fonts")]));
            }
            let mut index = HashMap::new();
            for dir in dirs {
                walk(&dir, 5, &mut index);
            }
            index
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn walk(dir: &std::path::Path, depth: u32, index: &mut HashMap<String, std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth > 0 {
                    walk(&path, depth - 1, index);
                }
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                index.entry(name.to_lowercase()).or_insert(path);
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn index() -> &'static HashMap<String, std::path::PathBuf> {
        static EMPTY: OnceLock<HashMap<String, std::path::PathBuf>> = OnceLock::new();
        EMPTY.get_or_init(HashMap::new)
    }
}

/// A positioned glyph of a laid-out line, in ems of the label font size.
pub(crate) struct Glyph {
    pub face: &'static ttf_parser::Face<'static>,
    pub id: ttf_parser::GlyphId,
    /// Scale from font units to ems.
    pub unit: f64,
    pub advance: f64,
    pub dx: f64,
    pub dy: f64,
}

fn needs_bidi(c: char) -> bool {
    use unicode_bidi::BidiClass::*;
    matches!(unicode_bidi::bidi_class(c), R | AL | AN | RLE | RLO | RLI)
}

/// Glyphs of one line in visual order, using `primary` where it has the letters, and the first character no face
/// covers. Lines in the label fonts' own scripts keep one glyph per character.
pub(crate) fn line_glyphs(primary: &'static ttf_parser::Face<'static>, line: &str) -> (Vec<Glyph>, Option<char>) {
    let plain = |face: &'static ttf_parser::Face<'static>, c: char| {
        let id = face.glyph_index(c).unwrap_or(ttf_parser::GlyphId(0));
        let unit = 1.0 / f64::from(face.units_per_em());
        Glyph { face, id, unit, advance: f64::from(face.glyph_hor_advance(id).unwrap_or(0)) * unit, dx: 0.0, dy: 0.0 }
    };
    if line.chars().all(|c| primary.glyph_index(c).is_some() || c.is_whitespace() || c.is_control()) {
        return (line.chars().map(|c| plain(primary, c)).collect(), None);
    }
    let mut missing = None;
    // Visual runs of one direction (byte ranges, already in display order).
    let runs: Vec<(std::ops::Range<usize>, bool)> = if line.chars().any(needs_bidi) {
        let info = unicode_bidi::ParagraphBidiInfo::new(line, None);
        let (levels, runs) = info.visual_runs(0..line.len());
        runs.into_iter().map(|r| { let rtl = levels[r.start].is_rtl(); (r, rtl) }).collect()
    } else {
        vec![(0..line.len(), false)]
    };
    let mut out = vec![];
    for (range, rtl) in runs {
        // Split the run where the face changes; spaces, marks and punctuation stay with the face before them.
        let mut pieces: Vec<(std::ops::Range<usize>, Option<&'static Fallback>)> = vec![];
        for (i, c) in line[range.clone()].char_indices() {
            let at = range.start + i;
            let face = if primary.glyph_index(c).is_some() {
                None
            } else if c.is_whitespace() || c.is_control() {
                pieces.last().and_then(|p| p.1)
            } else {
                match pieces.last().and_then(|p| p.1).filter(|f| f.face.glyph_index(c).is_some()) {
                    Some(f) => Some(f),
                    None => lookup(c).or_else(|| {
                        missing.get_or_insert(c);
                        None
                    }),
                }
            };
            let joins = pieces.last().is_some_and(|p| p.1.map(|f| f as *const Fallback) == face.map(|f| f as *const Fallback));
            match pieces.last_mut() {
                Some(p) if joins => p.0.end = at + c.len_utf8(),
                _ => pieces.push((at..at + c.len_utf8(), face)),
            }
        }
        if rtl {
            pieces.reverse();
        }
        for (piece, face) in pieces {
            let text = &line[piece];
            match face {
                Some(f) if rtl || text.chars().any(|c| script_of(c).is_some_and(|s| s.complex)) => {
                    let mut buffer = rustybuzz::UnicodeBuffer::new();
                    buffer.push_str(text);
                    buffer.set_direction(if rtl { rustybuzz::Direction::RightToLeft } else { rustybuzz::Direction::LeftToRight });
                    buffer.guess_segment_properties();
                    let shaped = rustybuzz::shape(&f.shaper, &[], buffer);
                    let unit = 1.0 / f64::from(f.face.units_per_em());
                    for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                        out.push(Glyph {
                            face: &f.face,
                            id: ttf_parser::GlyphId(info.glyph_id as u16),
                            unit,
                            advance: f64::from(pos.x_advance) * unit,
                            dx: f64::from(pos.x_offset) * unit,
                            dy: f64::from(pos.y_offset) * unit,
                        });
                    }
                }
                _ => {
                    let face = face.map_or(primary, |f| &f.face);
                    let glyphs = text.chars().map(|c| plain(face, c));
                    if rtl {
                        out.extend(glyphs.collect::<Vec<_>>().into_iter().rev());
                    } else {
                        out.extend(glyphs);
                    }
                }
            }
        }
    }
    (out, missing)
}

/// Whether a line may break before `c` after `prev` without a space: between Chinese or Japanese characters, but
/// not before closing punctuation.
pub(crate) fn breaks_between(prev: char, c: char) -> bool {
    let ideographic = |c: char| {
        let u = u32::from(c);
        (0x3040..=0x30FF).contains(&u) || (0x3400..=0x4DBF).contains(&u) || (0x4E00..=0x9FFF).contains(&u) || (0xF900..=0xFAFF).contains(&u)
            || (0x20000..=0x3134F).contains(&u)
    };
    let closing = "、。，．・：；？！）〕］｝〉》」』】〙〗ー々ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ";
    (ideographic(prev) || ideographic(c)) && !closing.contains(c) && !prev.is_whitespace() && !c.is_whitespace()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::{Element, Kind, LabelDocument, Text};
    use crate::render::{self, Draw, ProblemKind};

    const SAMPLES: &[(&str, &str)] = &[
        ("cjk", "绿茶 抹茶ラテ"),
        ("hangul", "녹차 라떼"),
        ("arabic", "شاي أخضر"),
        ("thai", "ชาเขียว น้ำ"),
    ];

    /// Whether the fallback for `id` must exist here: the system fonts of macOS have all of them.
    fn required(id: &str) -> bool {
        let found = is_available(find(id).unwrap());
        assert!(found || !cfg!(target_os = "macos"), "macOS has a {id} font");
        found
    }

    /// Regression (web LBL42, 2026-12-04): `needed` checked letters against Noto Sans, which has Devanagari, while the
    /// text is drawn in the template font, which does not; the page never fetched the fallback and the label reported
    /// "No font for Devanagari text". The answer must follow the element's font.
    #[test]
    fn needed_scripts_follow_the_font_the_text_is_drawn_in() {
        let mut doc = LabelDocument::new(60.0, 20.0);
        let t = Text { content: "हिन्दी".into(), font: "inter".into(), size: 12.0, min_size: 6.0, ..Text::default() };
        doc.elements.push(Element::new("t", 2.0, 2.0, 56.0, 16.0, Kind::Text(t)));
        assert!(crate::fonts::face("inter", false).0.glyph_index('ह').is_none(), "Inter has no Devanagari");
        let listed = needed(&doc).iter().any(|s| s.id == "devanagari");
        // Where the system has a Devanagari font (macOS) nothing needs fetching; elsewhere the script is listed.
        assert_eq!(listed, lookup('ह').is_none());
        let (_, issues) = render::picture(&doc, &render::Values { headers: &[], row: None, serial: "" });
        assert_eq!(issues.iter().any(|i| i.kind == ProblemKind::MissingGlyph), listed, "{issues:?}");
    }

    #[test]
    fn labels_in_cjk_arabic_and_thai_render_glyph_outlines() {
        for (id, text) in SAMPLES {
            if !required(id) {
                eprintln!("skipped {id}: no system font");
                continue;
            }
            let mut doc = LabelDocument::new(60.0, 20.0);
            let t = Text { content: (*text).into(), size: 12.0, min_size: 6.0, ..Text::default() };
            doc.elements.push(Element::new("t", 2.0, 2.0, 56.0, 16.0, Kind::Text(t)));
            let (picture, issues) = render::picture(&doc, &render::Values { headers: &[], row: None, serial: "" });
            assert!(issues.iter().all(|i| i.kind != ProblemKind::MissingGlyph), "{id}: {issues:?}");
            let segs: usize = picture.groups.iter().flat_map(|g| &g.items).map(|d| if let Draw::Path { segs, .. } = d { segs.len() } else { 0 }).sum();
            assert!(segs > 20 * text.chars().filter(|c| !c.is_whitespace()).count() / 2, "{id}: {segs} outline segments");
            // Every letter has a real glyph, not the empty one the label font would give.
            let primary = crate::fonts::face(crate::fonts::DEFAULT, false).0;
            let (glyphs, missing) = line_glyphs(primary, text);
            assert_eq!(missing, None, "{id}");
            assert!(glyphs.iter().all(|g| g.id.0 != 0), "{id}: a letter has no glyph");
        }
    }

    #[test]
    fn arabic_is_joined_right_to_left_and_thai_marks_stack() {
        let primary = crate::fonts::face(crate::fonts::DEFAULT, false).0;
        if required("arabic") {
            // سلام: joined forms differ from the isolated letters, and the first letter is drawn rightmost.
            let text = "سلام";
            let (glyphs, _) = line_glyphs(primary, text);
            let f = lookup('س').unwrap();
            let isolated: Vec<u16> = text.chars().map(|c| f.face.glyph_index(c).unwrap().0).collect();
            let shaped: Vec<u16> = glyphs.iter().map(|g| g.id.0).collect();
            assert_ne!(shaped, isolated, "letters are joined");
            // In display order the final م comes first and the initial س last.
            let last = rustybuzz_single(f, text);
            assert_eq!(shaped, last, "glyphs are in right-to-left display order");
            // A Latin word inside Arabic keeps its own order.
            let (mixed, _) = line_glyphs(primary, "شاي ABC");
            let latin: Vec<u16> = mixed.iter().filter(|g| std::ptr::eq(g.face, primary)).map(|g| g.id.0).collect();
            let abc: Vec<u16> = "ABC".chars().map(|c| primary.glyph_index(c).unwrap().0).collect();
            assert!(latin.windows(3).any(|w| w == abc.as_slice()), "{latin:?}");
            assert!(std::ptr::eq(mixed[0].face, primary), "the Arabic paragraph puts ABC on the left");
        }
        if required("thai") {
            // น้ำ: the tone mark and SARA AM sit over the consonant instead of taking their own space.
            let (glyphs, _) = line_glyphs(primary, "น้ำ");
            assert!(glyphs.iter().any(|g| g.advance == 0.0 || g.dx != 0.0 || g.dy != 0.0), "a mark is positioned over its base");
        }
    }

    /// Glyphs of `text` shaped right to left in one run, as HarfBuzz orders them for display.
    fn rustybuzz_single(f: &Fallback, text: &str) -> Vec<u16> {
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.set_direction(rustybuzz::Direction::RightToLeft);
        buffer.guess_segment_properties();
        let shaped = rustybuzz::shape(&f.shaper, &[], buffer);
        shaped.glyph_infos().iter().map(|i| i.glyph_id as u16).collect()
    }

    #[test]
    fn chinese_wraps_between_characters() {
        assert!(breaks_between('绿', '茶'));
        assert!(!breaks_between('茶', '。'));
        assert!(!breaks_between('a', 'b'));
        if !required("cjk") {
            return;
        }
        let fit = render::fit_text("绿茶抹茶拿铁绿茶抹茶拿铁绿茶抹茶拿铁", 12.0, 12.0, 30.0, 40.0, true);
        assert!(fit.lines.len() > 1, "{:?}", fit.lines);
        assert!(fit.fits, "{:?}", fit.lines);
    }

    #[test]
    fn registered_script_fonts_are_checked() {
        assert!(register("klingon", vec![1, 2, 3]).is_err());
        // Noto Sans has no Thai: registering it for Thai is refused (unless a Thai font is already in place).
        let noto = crate::fonts::face(crate::fonts::DEFAULT, false).0.raw_face().data.to_vec();
        if !is_available(find("thai").unwrap()) {
            assert!(register("thai", noto).is_err(), "a font without Thai letters is refused");
        }
        let mut doc = LabelDocument::new(40.0, 20.0);
        doc.elements.push(Element::new("t", 0.0, 0.0, 40.0, 20.0, Kind::Text(Text { content: "Hello Привет".into(), ..Text::default() })));
        assert!(needed(&doc).is_empty());
    }
}
