//! The off42 font library shared by DOC42, XLS42, PPT42, IMG42 and LBL42 on every platform.
//!
//! - [`catalogue`]: the open-source fonts of the library (`catalogue.json`, SIL OFL 1.1), grouped by category.
//! - [`resolve`]: which library font stands in for a font a document names (Calibri → Carlito with the same metrics,
//!   Segoe UI → Noto Sans by look). Documents keep the name they were written with; only drawing uses the substitute.
//! - [`pack`]: the optional desktop font pack in the user's data folder: what is installed, installing it from a
//!   folder or from the web site, with every file checked against the manifest's SHA-256.
//! - [`faces`] (feature `faces`): parsed faces registered at run time, for renderers that draw outlines themselves.
//!
//! The browser does not use this crate: the page reads the same `manifest.json` and loads fonts on demand
//! (`web/src/fonts.ts`), so no font data is built into the WebAssembly module.
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

pub mod pack;
#[cfg(feature = "faces")]
pub mod faces;

/// One family of the library.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FontInfo {
    pub id: String,
    /// The family name shown in font menus and stored in documents.
    pub name: String,
    /// "sans", "serif", "mono", "display" or "script".
    pub category: String,
    pub licence: String,
    /// Fonts this one replaces with the same advance widths, so line and page breaks stay where they were.
    #[serde(default)]
    pub metric: Vec<String>,
    /// Fonts this one resembles without matching their metrics.
    #[serde(default)]
    pub similar: Vec<String>,
    /// Faces the family has, by [`Style::key`].
    pub faces: std::collections::BTreeMap<String, serde_json::Value>,
    /// False only for the Latin-only fonts kept as metric matches (Caladea).
    #[serde(default = "yes")]
    pub cyrillic: bool,
}

fn yes() -> bool {
    true
}

impl FontInfo {
    pub fn has(&self, style: Style) -> bool {
        self.faces.contains_key(style.key())
    }

    /// The face to draw `style` with and whether bold or italic must be synthesised because the family lacks it.
    pub fn face_for(&self, style: Style) -> (Style, bool, bool) {
        if self.has(style) {
            return (style, false, false);
        }
        let (bold, italic) = (style.bold(), style.italic());
        for (candidate, fake_bold, fake_italic) in [
            (Style::from_flags(bold, false), false, italic),
            (Style::from_flags(false, italic), bold, false),
            (Style::Regular, bold, italic),
        ] {
            if self.has(candidate) {
                return (candidate, fake_bold, fake_italic);
            }
        }
        (Style::Regular, bold, italic)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Style {
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

impl Style {
    pub const ALL: [Style; 4] = [Style::Regular, Style::Bold, Style::Italic, Style::BoldItalic];

    pub fn from_flags(bold: bool, italic: bool) -> Self {
        match (bold, italic) {
            (false, false) => Self::Regular,
            (true, false) => Self::Bold,
            (false, true) => Self::Italic,
            (true, true) => Self::BoldItalic,
        }
    }
    pub fn bold(self) -> bool {
        matches!(self, Self::Bold | Self::BoldItalic)
    }
    pub fn italic(self) -> bool {
        matches!(self, Self::Italic | Self::BoldItalic)
    }
    /// The key in the catalogue and manifest (`regular`, `bold`, `italic`, `boldItalic`).
    pub fn key(self) -> &'static str {
        match self {
            Self::Regular => "regular",
            Self::Bold => "bold",
            Self::Italic => "italic",
            Self::BoldItalic => "boldItalic",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }
}

#[derive(Deserialize)]
struct Catalogue {
    fonts: Vec<FontInfo>,
}

/// Every font of the library, in menu order (categories in the order of [`CATEGORIES`]).
pub fn catalogue() -> &'static [FontInfo] {
    static FONTS: OnceLock<Vec<FontInfo>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut fonts = serde_json::from_str::<Catalogue>(include_str!("../catalogue.json"))
            .expect("catalogue.json parses")
            .fonts;
        fonts.sort_by_key(|f| CATEGORIES.iter().position(|c| *c == f.category).unwrap_or(CATEGORIES.len()));
        fonts
    })
}

pub const CATEGORIES: [&str; 5] = ["sans", "serif", "mono", "display", "script"];

pub fn find(id: &str) -> Option<&'static FontInfo> {
    catalogue().iter().find(|f| f.id == id)
}

/// How a library font stands in for the font a document names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    /// The document names the library font itself.
    Exact,
    /// Same advance widths: text breaks into the same lines.
    Metric,
    /// Looks alike; lines may break differently.
    Similar,
}

/// The library font to draw `family` with, if the library has it or a substitute for it. Names are compared
/// without case, spaces or hyphens ("Times New Roman" = "TimesNewRoman"), and a trailing weight word
/// ("Calibri Light", "Arial Bold") is tried without it.
pub fn resolve(family: &str) -> Option<(&'static FontInfo, Match)> {
    let key = normalise(family);
    if key.is_empty() {
        return None;
    }
    let lookup = |key: &str| {
        let fonts = catalogue();
        fonts
            .iter()
            .find(|f| normalise(&f.name) == key || normalise(&f.id) == key)
            .map(|f| (f, Match::Exact))
            .or_else(|| fonts.iter().find(|f| f.metric.iter().any(|n| normalise(n) == key)).map(|f| (f, Match::Metric)))
            .or_else(|| fonts.iter().find(|f| f.similar.iter().any(|n| normalise(n) == key)).map(|f| (f, Match::Similar)))
    };
    lookup(&key).or_else(|| {
        const WEIGHTS: [&str; 10] =
            ["light", "semilight", "semibold", "bold", "black", "medium", "regular", "condensed", "narrow", "thin"];
        WEIGHTS.iter().find_map(|w| key.strip_suffix(w).filter(|k| !k.is_empty()).and_then(lookup))
    })
}

fn normalise(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_is_consistent() {
        let fonts = catalogue();
        assert!(fonts.len() >= 20);
        let mut ids = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for f in fonts {
            assert!(ids.insert(&f.id), "duplicate id {}", f.id);
            assert!(CATEGORIES.contains(&f.category.as_str()), "{} has category {}", f.id, f.category);
            assert!(f.has(Style::Regular), "{} has a regular face", f.id);
            assert!(f.faces.keys().all(|k| Style::from_key(k).is_some()), "{} face keys", f.id);
            assert_eq!(f.licence, "OFL-1.1");
            for n in f.metric.iter().chain(&f.similar).chain([&f.name]) {
                assert!(names.insert(normalise(n)), "{n} is claimed twice");
            }
        }
        for category in CATEGORIES {
            assert!(fonts.iter().any(|f| f.category == category), "no {category} font");
        }
        assert!(fonts.iter().filter(|f| !f.cyrillic).map(|f| f.id.as_str()).eq(["caladea"]));
    }

    #[test]
    fn office_fonts_resolve_to_metric_substitutes() {
        for (office, library, how) in [
            ("Calibri", "carlito", Match::Metric),
            ("Calibri Light", "carlito", Match::Metric),
            ("calibri", "carlito", Match::Metric),
            ("Cambria", "caladea", Match::Metric),
            ("Arial", "liberation-sans", Match::Metric),
            ("Arial Bold", "liberation-sans", Match::Metric),
            ("Times New Roman", "liberation-serif", Match::Metric),
            ("TimesNewRoman", "liberation-serif", Match::Metric),
            ("Courier New", "liberation-mono", Match::Metric),
            ("Segoe UI", "noto-sans", Match::Similar),
            ("Segoe UI Semibold", "noto-sans", Match::Similar),
            ("Consolas", "ibm-plex-mono", Match::Similar),
            ("Garamond", "eb-garamond", Match::Similar),
            ("PT Serif", "pt-serif", Match::Exact),
            ("Liberation Sans", "liberation-sans", Match::Exact),
            ("noto-sans", "noto-sans", Match::Exact),
        ] {
            let (font, m) = resolve(office).unwrap_or_else(|| panic!("{office} resolves"));
            assert_eq!((font.id.as_str(), m), (library, how), "{office}");
        }
        assert!(resolve("Wingdings").is_none());
        assert!(resolve("").is_none());
        assert!(resolve("Bold").is_none(), "a weight word alone is no family");
    }

    #[test]
    fn missing_faces_are_synthesised_from_the_nearest() {
        let oswald = find("oswald").unwrap();
        assert_eq!(oswald.face_for(Style::BoldItalic), (Style::Bold, false, true));
        let lobster = find("lobster").unwrap();
        assert_eq!(lobster.face_for(Style::Bold), (Style::Regular, true, false));
        assert_eq!(find("carlito").unwrap().face_for(Style::Italic), (Style::Italic, false, false));
    }
}
