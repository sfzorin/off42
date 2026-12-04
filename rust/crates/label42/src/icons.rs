//! The icon library: line pictograms on a 24-unit grid, grouped by real use (kitchen, moving, garden, workshop…)
//! with English and Russian names and search words.
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::geometry::{self, Seg};

#[derive(Debug, Deserialize)]
struct Library {
    categories: Vec<Category>,
    icons: Vec<Icon>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Category {
    pub id: String,
    pub en: String,
    pub ru: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Icon {
    pub id: String,
    /// Sets the icon appears in (kitchen, moving, warehouse…); the first is its home.
    pub categories: Vec<String>,
    pub en: String,
    pub ru: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    /// SVG path data on the 24 × 24 grid.
    pub paths: Vec<String>,
    /// "lucide" (ISC licence) or "lbl42" (drawn for LBL42).
    pub source: String,
}

struct Parsed {
    library: Library,
    segs: Vec<Vec<Seg>>,
}

fn parsed() -> &'static Parsed {
    static DATA: OnceLock<Parsed> = OnceLock::new();
    DATA.get_or_init(|| {
        let library: Library = serde_json::from_str(include_str!("../resources/icons.json")).expect("icon library parses");
        let segs = library
            .icons
            .iter()
            .map(|i| i.paths.iter().flat_map(|d| geometry::parse_path(d).expect("icon path parses")).collect())
            .collect();
        Parsed { library, segs }
    })
}

pub fn categories() -> &'static [Category] {
    &parsed().library.categories
}

pub(crate) fn find(id: &str) -> Option<&'static Icon> {
    parsed().library.icons.iter().find(|i| i.id == id)
}

/// The icon's lines on its 24-unit grid.
pub(crate) fn segments(id: &str) -> Option<&'static [Seg]> {
    let p = parsed();
    p.library.icons.iter().position(|i| i.id == id).map(|i| p.segs[i].as_slice())
}

/// Icons whose name, id or search words contain every word of `query` (any case), in library order.
pub fn search(query: &str, category: Option<&str>) -> Vec<&'static Icon> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    parsed()
        .library
        .icons
        .iter()
        .filter(|i| category.is_none_or(|c| i.categories.iter().any(|x| x == c)))
        .filter(|i| {
            let hay = format!("{} {} {} {}", i.id, i.en, i.ru, i.keywords.join(" ")).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}

/// A preview of the icon as a standalone SVG.
pub fn svg(id: &str, color: &str) -> Option<String> {
    let icon = find(id)?;
    let paths: String = icon.paths.iter().map(|d| format!("<path d=\"{d}\"/>")).collect();
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"{color}\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{paths}</svg>"
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn library_parses_ids_are_unique_and_search_finds_russian_words() {
        let icons = &super::parsed().library.icons;
        let mut ids = std::collections::HashSet::new();
        for i in icons {
            assert!(ids.insert(i.id.as_str()), "duplicate {}", i.id);
            assert!(!i.categories.is_empty() && i.categories.iter().all(|c| super::categories().iter().any(|k| &k.id == c)), "{} has an unknown set", i.id);
            assert!(!i.ru.is_empty() && !i.en.is_empty());
            let (x, y, w, h) = crate::geometry::extent(super::segments(&i.id).unwrap()).unwrap();
            assert!(x >= -0.5 && y >= -0.5 && x + w <= 24.5 && y + h <= 24.5, "{} leaves the grid", i.id);
        }
        assert!(super::search("варенье", None).iter().any(|i| i.id == "jar"));
        assert!(super::search("FROZEN", None).iter().any(|i| i.id == "snowflake"));
        assert!(icons.len() >= 400, "{} icons", icons.len());
        // Home sets hold no data-centre hardware; that lives on the professional shelf.
        let home = ["pantry", "kitchen", "moving", "kids", "health", "cables", "garden", "garage", "gifts", "pets"];
        for i in icons.iter().filter(|i| ["server", "database", "cpu", "microchip", "circuit-board"].contains(&i.id.as_str())) {
            assert!(i.categories.iter().all(|c| !home.contains(&c.as_str())), "{} is in a home set", i.id);
        }
        assert_eq!(super::search("", Some("kitchen")).first().map(|i| i.id.as_str()), Some("refrigerator"));
    }
}
