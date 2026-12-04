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
}

/// The catalogue, whether or not each font is loaded yet.
static FONTS: &[FontInfo] = &[
    FontInfo { id: "noto-sans", name: "Noto Sans", category: "sans", bold: false },
    FontInfo { id: "inter", name: "Inter", category: "sans", bold: true },
    FontInfo { id: "rubik", name: "Rubik", category: "sans", bold: true },
    FontInfo { id: "comfortaa", name: "Comfortaa", category: "sans", bold: true },
    FontInfo { id: "oswald", name: "Oswald", category: "display", bold: true },
    FontInfo { id: "playfair", name: "Playfair Display", category: "serif", bold: true },
    FontInfo { id: "pt-serif", name: "PT Serif", category: "serif", bold: true },
    FontInfo { id: "caveat", name: "Caveat", category: "script", bold: true },
    FontInfo { id: "amatic", name: "Amatic SC", category: "display", bold: true },
    FontInfo { id: "lobster", name: "Lobster", category: "script", bold: false },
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
        fonts.extend([
            bundled!("inter"),
            bundled!("rubik"),
            bundled!("comfortaa"),
            bundled!("oswald"),
            bundled!("playfair"),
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
            let faces: Faces = (
                ttf_parser::Face::parse(regular, 0).expect("built-in font parses"),
                bold.map(|b| ttf_parser::Face::parse(b, 0).expect("built-in font parses")),
            );
            map.insert(id, &*Box::leak(Box::new(faces)));
        }
        RwLock::new(map)
    })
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
    if f.bold {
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
    let faces: Faces = (parse(regular)?, bold.map(parse).transpose()?);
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

    #[cfg(feature = "bundled-fonts")]
    #[test]
    fn registering_checks_the_font() {
        assert!(super::register("comic", vec![], None).is_err(), "only catalogue fonts");
        assert!(super::register("caveat", b"not a font".to_vec(), None).is_ok(), "already loaded: kept, data ignored");
        assert_eq!(super::files("caveat").unwrap(), vec!["caveat-regular.ttf", "caveat-bold.ttf"]);
        assert_eq!(super::files("lobster").unwrap(), vec!["lobster-regular.ttf"]);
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
