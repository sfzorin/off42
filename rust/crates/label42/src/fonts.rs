//! Fonts LBL42 draws text with. Text becomes glyph outlines, so a label looks the same on every computer and
//! printer. Every font is under the SIL Open Font License and covers Latin and Cyrillic.
//!
//! Noto Sans is always built in. The other fonts are built in on the desktop (feature
//! `bundled-fonts`, on by default); the browser build leaves them out and loads each one only when a label uses it:
//! `needed()` lists what a document needs, the page fetches those files (`files()`) and hands them to `register()`.
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FontInfo {
    pub id: &'static str,
    pub name: &'static str,
    /// "sans", "serif", "script" or "display" (for grouping in the font menu).
    pub category: &'static str,
    /// Has a real bold face; otherwise bold is drawn by thickening the outlines.
    pub bold: bool,
    /// The bold face is a separate file; otherwise it is the regular file's weight axis at 700 (a variable original
    /// kept unmodified because its licence reserves the font name, see scripts/build-fonts.py).
    #[serde(skip)]
    bold_file: bool,
}

/// The catalogue, whether or not each font is loaded yet.
static FONTS: &[FontInfo] = &[
    FontInfo { id: "noto-sans", name: "Noto Sans", category: "sans", bold: false, bold_file: false },
    FontInfo { id: "inter", name: "Inter", category: "sans", bold: true, bold_file: true },
    FontInfo { id: "rubik", name: "Rubik", category: "sans", bold: true, bold_file: true },
    FontInfo { id: "comfortaa", name: "Comfortaa", category: "sans", bold: true, bold_file: false },
    FontInfo { id: "oswald", name: "Oswald", category: "display", bold: true, bold_file: true },
    FontInfo { id: "playfair", name: "Playfair Display", category: "serif", bold: true, bold_file: false },
    FontInfo { id: "pt-serif", name: "PT Serif", category: "serif", bold: true, bold_file: true },
    FontInfo { id: "caveat", name: "Caveat", category: "script", bold: true, bold_file: true },
    FontInfo { id: "amatic", name: "Amatic SC", category: "display", bold: true, bold_file: true },
    FontInfo { id: "lobster", name: "Lobster", category: "script", bold: false, bold_file: false },
];

pub(crate) const DEFAULT: &str = "noto-sans";

const NOTO_SANS: &[u8] = include_bytes!("../../doc42-layout-probe/fixtures/NotoSans.ttf");

/// Font files built into this binary: (id, regular, bold).
fn built_in() -> Vec<(&'static str, &'static [u8], Option<&'static [u8]>)> {
    #[allow(unused_mut)]
    let mut fonts: Vec<(&'static str, &'static [u8], Option<&'static [u8]>)> =
        vec![("noto-sans", NOTO_SANS, None)];
    #[cfg(feature = "bundled-fonts")]
    {
        macro_rules! bundled {
            ($id:literal) => {
                (
                    $id,
                    include_bytes!(concat!("../fonts/", $id, "-regular.ttf")).as_slice(),
                    Some(include_bytes!(concat!("../fonts/", $id, "-bold.ttf")).as_slice()),
                )
            };
        }
        macro_rules! variable {
            ($id:literal) => {
                ($id, include_bytes!(concat!("../fonts/", $id, "-regular.ttf")).as_slice(), None)
            };
        }
        fonts.extend([
            bundled!("inter"),
            bundled!("rubik"),
            variable!("comfortaa"),
            bundled!("oswald"),
            variable!("playfair"),
            bundled!("pt-serif"),
            bundled!("caveat"),
            bundled!("amatic"),
            ("lobster", include_bytes!("../fonts/lobster-regular.ttf").as_slice(), None),
        ]);
    }
    fonts
}

type Faces = (ttf_parser::Face<'static>, Option<ttf_parser::Face<'static>>);

fn loaded() -> &'static RwLock<HashMap<&'static str, &'static Faces>> {
    static LOADED: OnceLock<RwLock<HashMap<&'static str, &'static Faces>>> = OnceLock::new();
    LOADED.get_or_init(|| {
        let mut map = HashMap::new();
        for (id, regular, bold) in built_in() {
            let face = ttf_parser::Face::parse(regular, 0).expect("built-in font parses");
            let bold = match bold {
                Some(b) => Some(ttf_parser::Face::parse(b, 0).expect("built-in font parses")),
                None => axis_bold(regular),
            };
            let faces: Faces = (face, bold);
            map.insert(id, &*Box::leak(Box::new(faces)));
        }
        RwLock::new(map)
    })
}

/// Bold from a variable font's weight axis (wght 700), when the font has that axis and reaches 700.
fn axis_bold(data: &'static [u8]) -> Option<ttf_parser::Face<'static>> {
    let mut face = ttf_parser::Face::parse(data, 0).ok()?;
    let wght = ttf_parser::Tag::from_bytes(b"wght");
    let axis = face.variation_axes().into_iter().find(|a| a.tag == wght)?;
    if axis.max_value < 700.0 {
        return None;
    }
    face.set_variation(wght, 700.0)?;
    Some(face)
}

pub fn fonts() -> &'static [FontInfo] {
    FONTS
}

pub(crate) fn find(id: &str) -> Option<&'static FontInfo> {
    FONTS.iter().find(|f| f.id == id)
}

pub fn is_loaded(id: &str) -> bool {
    loaded().read().expect("font registry").contains_key(id)
}

/// File names the browser fetches for a font (from the `fonts/` folder of the label core).
pub fn files(id: &str) -> Option<Vec<String>> {
    let f = find(id)?;
    let mut files = vec![format!("{id}-regular.ttf")];
    if f.bold_file {
        files.push(format!("{id}-bold.ttf"));
    }
    Some(files)
}

/// Adds a font the page fetched. Fonts already loaded are kept; the data must be a TrueType/OpenType font with
/// Latin and Cyrillic letters.
pub fn register(id: &str, regular: Vec<u8>, bold: Option<Vec<u8>>) -> Result<(), String> {
    let info = find(id).ok_or_else(|| format!("LBL42 has no font “{id}”."))?;
    if is_loaded(id) {
        return Ok(());
    }
    if regular.len() > 4 * 1024 * 1024 || bold.as_ref().is_some_and(|b| b.len() > 4 * 1024 * 1024) {
        return Err("The font file is too large.".into());
    }
    let parse = |data: Vec<u8>| -> Result<ttf_parser::Face<'static>, String> {
        let data: &'static [u8] = Box::leak(data.into_boxed_slice());
        let face = ttf_parser::Face::parse(data, 0).map_err(|_| format!("The {} file is not a font.", info.name))?;
        if face.glyph_index('Ж').is_none() || face.glyph_index('A').is_none() {
            return Err(format!("The {} file lacks Latin or Cyrillic letters.", info.name));
        }
        Ok(face)
    };
    let regular = parse(regular)?;
    let bold = match bold {
        Some(b) => Some(parse(b)?),
        None if info.bold => axis_bold(regular.raw_face().data),
        None => None,
    };
    let faces: Faces = (regular, bold);
    let mut map = loaded().write().expect("font registry");
    map.entry(info.id).or_insert_with(|| &*Box::leak(Box::new(faces)));
    Ok(())
}

/// Fonts the document uses that are not loaded yet.
pub fn needed(doc: &crate::design::LabelDocument) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = vec![];
    for e in &doc.elements {
        if let crate::design::Kind::Text(t) = &e.kind {
            if let Some(f) = find(&t.font) {
                if !is_loaded(f.id) && !out.contains(&f.id) {
                    out.push(f.id);
                }
            }
        }
    }
    out
}

/// The face for `id` (empty, unknown or not loaded: Noto Sans) and whether bold must be simulated.
pub(crate) fn face(id: &str, bold: bool) -> (&'static ttf_parser::Face<'static>, bool) {
    let map = loaded().read().expect("font registry");
    let faces = map.get(id).or_else(|| map.get(DEFAULT)).copied().expect("Noto Sans is built in");
    match (bold, &faces.1) {
        (true, Some(b)) => (b, false),
        (true, None) => (&faces.0, true),
        (false, _) => (&faces.0, false),
    }
}

/// Tests of the browser build load fonts from the crate's `fonts/` folder, as the page would fetch them.
#[cfg(test)]
pub(crate) fn load_from_disk(id: &str) {
    if is_loaded(id) {
        return;
    }
    let read = |name: &str| std::fs::read(format!("{}/fonts/{name}", env!("CARGO_MANIFEST_DIR"))).expect("font file");
    let files = files(id).expect("catalogue font");
    register(id, read(&files[0]), files.get(1).map(|f| read(f))).expect("font registers");
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "bundled-fonts")]
    #[test]
    fn every_font_has_latin_and_cyrillic() {
        for f in super::fonts() {
            assert!(super::is_loaded(f.id), "{} is built into desktop builds", f.id);
            for bold in [false, true] {
                let (face, _) = super::face(f.id, bold);
                for c in "AaZz09ЖжЯяЁё€№".chars() {
                    assert!(face.glyph_index(c).is_some(), "{} lacks {c}", f.id);
                }
            }
        }
    }

    /// OFL section 3: a Modified Version may not use a Reserved Font Name. Fonts whose licence reserves their name ship
    /// as the unmodified google/fonts files (ea38d571), byte for byte (regression: they were subset and instanced).
    #[test]
    fn fonts_with_reserved_names_ship_unmodified() {
        use sha2::{Digest, Sha256};
        const ORIGINALS: &[(&str, &str)] = &[
            ("comfortaa-regular.ttf", "0fc3f45dc48b614db9c39181502544b37217ecbf8bee2fb35886992bc96c5bd3"),
            ("lobster-regular.ttf", "d6568e697fd50cedc0be04d8aae4127fe95add607e7bff954ca88604be80c205"),
            ("playfair-regular.ttf", "c40f2293766a503bc70cce9e512ef844a4ccb7cbcde792fe2ea31d191917d8d6"),
            ("pt-serif-bold.ttf", "038ba7336bd7ea14f12ad155bed51a4345cac5153275d521dec3ba04021c526e"),
            ("pt-serif-regular.ttf", "a4951fade06ff8f09b7673aa81ffb65a8cd409e24d3289a6dc670bc4dda2557a"),
        ];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts");
        let mut checked = vec![];
        for f in super::fonts().iter().filter(|f| f.id != super::DEFAULT) {
            let licence = std::fs::read_to_string(dir.join(format!("{}-OFL.txt", f.id))).unwrap();
            if !licence[..licence.len().min(2000)].contains("with Reserved Font Name") {
                continue;
            }
            for file in super::files(f.id).unwrap() {
                let digest = format!("{:x}", Sha256::digest(std::fs::read(dir.join(&file)).unwrap()));
                let expected = ORIGINALS.iter().find(|(name, _)| *name == file).map(|(_, h)| *h);
                assert_eq!(Some(digest.as_str()), expected, "{file} is not the original file");
                checked.push(file);
            }
            assert!(!dir.join(format!("{}-bold.ttf", f.id)).exists() || super::files(f.id).unwrap().len() == 2, "{}: stray bold file", f.id);
        }
        checked.sort();
        assert_eq!(checked, ORIGINALS.iter().map(|(n, _)| n.to_string()).collect::<Vec<_>>());
    }

    /// Comfortaa and Playfair Display ship as variable originals: bold is their weight axis at 700, not thickened
    /// outlines, so bold letters are wider than regular ones.
    #[cfg(feature = "bundled-fonts")]
    #[test]
    fn variable_originals_draw_bold_from_the_weight_axis() {
        for id in ["comfortaa", "playfair"] {
            let (regular, _) = super::face(id, false);
            let (bold, fake) = super::face(id, true);
            assert!(!fake, "{id}: real bold");
            let w = |face: &ttf_parser::Face, c| face.glyph_hor_advance(face.glyph_index(c).unwrap()).unwrap();
            assert!(w(bold, 'W') > w(regular, 'W') || w(bold, 'Ж') > w(regular, 'Ж'), "{id}: bold is wider");
            let bounds = |face: &ttf_parser::Face| {
                struct Sink;
                impl ttf_parser::OutlineBuilder for Sink {
                    fn move_to(&mut self, _: f32, _: f32) {}
                    fn line_to(&mut self, _: f32, _: f32) {}
                    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
                    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
                    fn close(&mut self) {}
                }
                face.outline_glyph(face.glyph_index('l').unwrap(), &mut Sink).unwrap()
            };
            assert!(bounds(bold).width() > bounds(regular).width(), "{id}: bold stems are thicker");
        }
    }

    #[cfg(feature = "bundled-fonts")]
    #[test]
    fn registering_checks_the_font() {
        assert!(super::register("comic", vec![], None).is_err(), "only catalogue fonts");
        assert!(super::register("caveat", b"not a font".to_vec(), None).is_ok(), "already loaded: kept, data ignored");
        assert_eq!(super::files("caveat").unwrap(), vec!["caveat-regular.ttf", "caveat-bold.ttf"]);
        assert_eq!(super::files("lobster").unwrap(), vec!["lobster-regular.ttf"]);
        assert_eq!(super::files("comfortaa").unwrap(), vec!["comfortaa-regular.ttf"], "bold comes from the weight axis");
    }

    /// The browser build: a label using Caveat asks for it, draws in Noto Sans with a notice until it arrives,
    /// refuses a file that is not a font, then uses the registered font.
    #[cfg(not(feature = "bundled-fonts"))]
    #[test]
    fn fonts_load_on_demand() {
        use crate::design::*;
        let mut doc = LabelDocument::new(50.0, 20.0);
        doc.elements.push(Element::new("t", 2.0, 2.0, 46.0, 16.0, Kind::Text(Text { content: "Варенье".into(), font: "caveat".into(), ..Text::default() })));
        assert_eq!(super::needed(&doc), vec!["caveat"]);
        let problems = crate::batch::check(&doc).unwrap().problems;
        assert_eq!(problems.iter().map(|p| p.kind).collect::<Vec<_>>(), vec![crate::ProblemKind::FontNotLoaded]);
        assert!(super::register("caveat", b"not a font".to_vec(), None).is_err());
        let file = |name: &str| std::fs::read(format!("{}/fonts/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        super::register("caveat", file("caveat-regular.ttf"), Some(file("caveat-bold.ttf"))).unwrap();
        assert!(super::needed(&doc).is_empty());
        assert!(crate::batch::check(&doc).unwrap().problems.is_empty());
        assert!(super::is_loaded("caveat") && !super::is_loaded("lobster"));
    }
}
