//! Colour palettes for the editor: a few colours that work together, from the showcase styles (pantry kraft,
//! noir spices, riso kids, berry jam, vintage seeds, warehouse…), with fonts that suit them.
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Palette {
    pub id: &'static str,
    pub en: &'static str,
    pub ru: &'static str,
    /// Background first, then main text, then accents.
    pub colors: &'static [&'static str],
    /// Font ids that suit the style, best first (only fonts LBL42 has).
    pub fonts: &'static [&'static str],
}

pub static PALETTES: &[Palette] = &[
    Palette { id: "kraft", en: "Kraft pantry", ru: "Крафт-кладовая", colors: &["#f1e2c4", "#3b2a1a", "#8a5a2b", "#c8553d", "#6b8f71"], fonts: &["caveat", "pt-serif", "rubik"] },
    Palette { id: "noir", en: "Noir spices", ru: "Нуар-специи", colors: &["#161514", "#ece4d4", "#c9a227", "#8c2f1c", "#5d6b4f"], fonts: &["playfair", "oswald", "inter"] },
    Palette { id: "riso", en: "Riso kids", ru: "Ризо для детей", colors: &["#fff8ec", "#1d1d1b", "#ff5c8a", "#2f6bff", "#ffc93c"], fonts: &["rubik", "comfortaa", "amatic"] },
    Palette { id: "berry", en: "Berry jam", ru: "Ягодное варенье", colors: &["#fff4ec", "#5a1a2c", "#c81d4e", "#f3c6d1", "#3a7d44"], fonts: &["lobster", "caveat", "playfair"] },
    Palette { id: "seeds", en: "Vintage seeds", ru: "Винтажные семена", colors: &["#efe6cf", "#2f3b2a", "#6d8b3a", "#b5562f", "#d9b44a"], fonts: &["pt-serif", "amatic", "oswald"] },
    Palette { id: "harvest", en: "Harvest", ru: "Урожай", colors: &["#fbf3e2", "#40301f", "#d9822b", "#a33b20", "#7a9a3a"], fonts: &["amatic", "caveat", "rubik"] },
    Palette { id: "sea", en: "Seaside", ru: "Морской", colors: &["#f4f6f6", "#0b3c5d", "#328cc1", "#d9b310", "#1d2731"], fonts: &["oswald", "rubik", "pt-serif"] },
    Palette { id: "pastel", en: "Pastel", ru: "Пастель", colors: &["#fdf6f9", "#4a4a4a", "#f6bcd0", "#bfe0f2", "#cdeac0"], fonts: &["comfortaa", "caveat", "rubik"] },
    Palette { id: "nordic", en: "Nordic", ru: "Сканди", colors: &["#f5f1ea", "#2e3a3f", "#b9c4c9", "#d98f6b", "#8a9a7b"], fonts: &["inter", "playfair", "rubik"] },
    Palette { id: "warehouse", en: "Warehouse", ru: "Склад", colors: &["#ffffff", "#111111", "#ffd400", "#e53935", "#1e88e5"], fonts: &["oswald", "inter", "noto-sans"] },
    Palette { id: "mono", en: "Black and white", ru: "Чёрно-белая", colors: &["#ffffff", "#000000", "#555555", "#9a9a9a", "#d6d6d6"], fonts: &["noto-sans", "inter", "oswald"] },
];

pub fn find(id: &str) -> Option<&'static Palette> {
    PALETTES.iter().find(|p| p.id == id)
}

fn key(c: &str) -> String {
    match crate::design::parse_color(c) {
        Some([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}"),
        None => c.to_ascii_lowercase(),
    }
}

fn lightness(c: &str) -> f64 {
    crate::design::parse_color(c).map_or(0.0, |[r, g, b]| 0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b))
}

/// Recolours a design with a palette and sets its fonts. The colour of the largest filled shape that covers most
/// of the label becomes the palette's background, the main text colour its text colour and the other colours its
/// accents (in order of first use). Then every text, icon and code is checked against what lies under it: text and
/// icons take the palette colour that reads best there, codes stay dark on a light card. White cards stay white,
/// pictures and marks keep their colours. With `fonts`, the largest text gets the palette's first font and other
/// text the second.
pub fn apply(doc: &mut crate::LabelDocument, palette: &Palette, fonts: bool) {
    use crate::design::{Brush, Kind};
    let colors = palette.colors;
    let label_area = doc.label.width * doc.label.height;
    let area = |e: &crate::design::Element| e.width * e.height;
    // Roles from the current design: a background only when a shape covers most of the label (otherwise the
    // paper is the background and cannot be recoloured).
    let background = doc
        .elements
        .iter()
        .filter(|e| e.kind.is_shape() && !e.hidden && area(e) >= label_area * 0.5)
        .filter_map(|e| e.style.fill.as_ref().and_then(first_color).map(|c| (area(e), key(&c))))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, c)| c);
    let mut text_counts: Vec<(String, usize)> = vec![];
    for e in &doc.elements {
        if let Kind::Text(_) = e.kind {
            let c = e.style.fill.as_ref().and_then(first_color).map_or("#000000".into(), |c| key(&c));
            match text_counts.iter_mut().find(|(k, _)| *k == c) {
                Some((_, n)) => *n += 1,
                None => text_counts.push((c, 1)),
            }
        }
    }
    let text = text_counts.iter().max_by_key(|(_, n)| *n).map(|(c, _)| c.clone());
    let mut map: Vec<(String, &'static str)> = vec![];
    if let Some(b) = &background {
        map.push((b.clone(), colors[0]));
    }
    if let Some(t) = &text {
        if !map.iter().any(|(k, _)| k == t) {
            // On white paper a light palette text colour would vanish: take the darkest palette colour instead.
            let ink = if background.is_none() && lightness(colors[1]) > 150.0 { darkest(colors) } else { colors[1] };
            map.push((t.clone(), ink));
        }
    }
    let accents: Vec<&'static str> = if colors.len() > 2 { colors[2..].to_vec() } else { vec![colors[1]] };
    let mut next = 0;
    let mut recolor = |c: &mut String, map: &mut Vec<(String, &'static str)>| {
        let k = key(c);
        if let Some((_, to)) = map.iter().find(|(from, _)| *from == k) {
            *c = (*to).into();
            return;
        }
        // White cards (under codes) and black hairlines keep their meaning.
        if lightness(&k) > 235.0 || k == "#000000" {
            return;
        }
        let to = accents[next % accents.len()];
        next += 1;
        map.push((k, to));
        *c = to.into();
    };
    // Light cards right under codes keep their fill: scanners need the light quiet zone.
    let cards: Vec<usize> = (0..doc.elements.len())
        .filter_map(|ci| {
            let c = &doc.elements[ci];
            if !matches!(c.kind, Kind::Code(_)) {
                return None;
            }
            (0..ci).rev().find(|&i| {
                let b = &doc.elements[i];
                b.kind.is_shape()
                    && is_ground(b)
                    && b.x <= c.x + 0.01
                    && b.y <= c.y + 0.01
                    && c.x + c.width <= b.x + b.width + 0.01
                    && c.y + c.height <= b.y + b.height + 0.01
            })
        })
        .filter(|&i| doc.elements[i].style.fill.as_ref().and_then(mean_lightness).is_some_and(|l| l >= 200.0))
        .collect();
    for (i, e) in doc.elements.iter_mut().enumerate() {
        if matches!(e.kind, Kind::Image(_) | Kind::Mark { .. } | Kind::Code(_)) {
            continue;
        }
        if cards.contains(&i) {
            if let Some(stroke) = &mut e.style.stroke {
                recolor(&mut stroke.color, &mut map);
            }
            continue;
        }
        if let Some(fill) = &mut e.style.fill {
            for c in brush_colors(fill) {
                recolor(c, &mut map);
            }
        }
        if let Some(stroke) = &mut e.style.stroke {
            recolor(&mut stroke.color, &mut map);
        }
    }
    // Contrast, in drawing order: what lies under each text, icon and code.
    let under = |doc: &crate::LabelDocument, i: usize| -> f64 {
        let e = &doc.elements[i];
        let (cx, cy) = (e.x + e.width / 2.0, e.y + e.height / 2.0);
        doc.elements[..i]
            .iter()
            .rev()
            .filter(|b| b.kind.is_shape() && !b.hidden && b.x <= cx && cx <= b.x + b.width && b.y <= cy && cy <= b.y + b.height)
            .filter(|b| is_ground(b))
            .find_map(|b| b.style.fill.as_ref().and_then(mean_lightness))
            .unwrap_or(255.0)
    };
    for i in 0..doc.elements.len() {
        let below = under(doc, i);
        let e = &mut doc.elements[i];
        match &e.kind {
            Kind::Code(_) => {
                let ink = darkest(colors);
                e.style.fill = Some(Brush::solid(if lightness(ink) < 110.0 { ink } else { "#000000" }));
            }
            Kind::Text(_) => {
                let current = e.style.fill.as_ref().and_then(mean_lightness).unwrap_or(0.0);
                if (current - below).abs() < 110.0 {
                    e.style.fill = Some(Brush::solid(readable(colors, below)));
                }
            }
            Kind::Icon { .. } => {
                let current = e.style.stroke.as_ref().map_or(0.0, |s| lightness(&s.color));
                if (current - below).abs() < 110.0 {
                    let mut s = e.style.stroke.clone().unwrap_or_default();
                    s.color = readable(colors, below).into();
                    e.style.stroke = Some(s);
                }
            }
            _ => {}
        }
    }
    if fonts && !palette.fonts.is_empty() {
        let biggest = doc
            .elements
            .iter()
            .filter_map(|e| if let Kind::Text(t) = &e.kind { Some(t.size) } else { None })
            .fold(0.0, f64::max);
        let second = palette.fonts.get(1).copied().unwrap_or(palette.fonts[0]);
        for e in &mut doc.elements {
            if let Kind::Text(t) = &mut e.kind {
                t.font = if t.size >= biggest { palette.fonts[0] } else { second }.into();
            }
        }
    }
}

/// A shape that hides what is under it (not a see-through texture laid over the background).
fn is_ground(e: &crate::design::Element) -> bool {
    use crate::design::Brush;
    e.style.opacity() >= 0.6 && !matches!(e.style.fill, Some(Brush::Pattern { background: None, .. }) | Some(Brush::None) | None)
}

fn darkest(colors: &[&'static str]) -> &'static str {
    colors.iter().copied().min_by(|a, b| lightness(a).total_cmp(&lightness(b))).unwrap_or("#000000")
}

/// The palette colour that reads best on a background of lightness `below`: the text colour, then the
/// background colour, then the accents, the first far enough away; else the farthest; else black or white.
fn readable(colors: &[&'static str], below: f64) -> &'static str {
    let mut order: Vec<&'static str> = vec![];
    for i in [1, 0].into_iter().chain(2..colors.len()) {
        if let Some(c) = colors.get(i) {
            order.push(c);
        }
    }
    if let Some(c) = order.iter().find(|c| (lightness(c) - below).abs() >= 110.0) {
        return c;
    }
    let best = order.iter().copied().max_by(|a, b| (lightness(a) - below).abs().total_cmp(&(lightness(b) - below).abs())).unwrap_or("#000000");
    if (lightness(best) - below).abs() >= 80.0 {
        best
    } else if below > 128.0 {
        "#000000"
    } else {
        "#ffffff"
    }
}

fn mean_lightness(b: &crate::design::Brush) -> Option<f64> {
    use crate::design::Brush;
    let all: Vec<f64> = match b {
        Brush::None => return None,
        Brush::Solid { color } => vec![lightness(color)],
        Brush::Linear { stops, .. } | Brush::Radial { stops } => stops.iter().map(|s| lightness(&s.color)).collect(),
        // A pattern reads mostly as its background.
        Brush::Pattern { background, color, .. } => vec![lightness(background.as_deref().unwrap_or(color))],
    };
    (!all.is_empty()).then(|| all.iter().sum::<f64>() / all.len() as f64)
}

fn first_color(b: &crate::design::Brush) -> Option<String> {
    use crate::design::Brush;
    match b {
        Brush::None => None,
        Brush::Solid { color } => Some(color.clone()),
        Brush::Linear { stops, .. } | Brush::Radial { stops } => stops.first().map(|s| s.color.clone()),
        Brush::Pattern { background, color, .. } => Some(background.clone().unwrap_or_else(|| color.clone())),
    }
}

fn brush_colors(b: &mut crate::design::Brush) -> Vec<&mut String> {
    use crate::design::Brush;
    match b {
        Brush::None => vec![],
        Brush::Solid { color } => vec![color],
        Brush::Linear { stops, .. } | Brush::Radial { stops } => stops.iter_mut().map(|s| &mut s.color).collect(),
        Brush::Pattern { color, background, .. } => {
            let mut v = vec![color];
            if let Some(b) = background {
                v.push(b);
            }
            v
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn palettes_use_valid_colours_and_fonts() {
        for p in super::PALETTES {
            assert!(p.colors.len() >= 3);
            assert!(p.colors.iter().all(|c| crate::design::parse_color(c).is_some()), "{}", p.id);
            assert!(p.fonts.iter().all(|f| crate::fonts::find(f).is_some()), "{}", p.id);
        }
    }

    #[test]
    fn applying_a_palette_recolours_roles_and_keeps_codes_dark() {
        use crate::design::{Brush, Kind};
        for info in crate::templates::templates("en") {
            let id = info.id;
            let mut doc = crate::templates::template(id, "en", None).unwrap();
            let p = super::find("noir").unwrap();
            super::apply(&mut doc, p, true);
            for e in &doc.elements {
                if let Kind::Code(_) = e.kind {
                    let Some(Brush::Solid { color }) = &e.style.fill else { panic!("{id}: code without ink") };
                    assert!(super::lightness(color) < 110.0, "{id}: light code");
                }
                if let Kind::Text(t) = &e.kind {
                    assert!(p.fonts.contains(&t.font.as_str()), "{id}: font {}", t.font);
                }
            }
            // Text stays readable on whatever lies under it.
            for (i, e) in doc.elements.iter().enumerate() {
                if let Kind::Text(_) = e.kind {
                    let (cx, cy) = (e.x + e.width / 2.0, e.y + e.height / 2.0);
                    let below = doc.elements[..i]
                        .iter()
                        .rev()
                        .filter(|b| b.kind.is_shape() && b.x <= cx && cx <= b.x + b.width && b.y <= cy && cy <= b.y + b.height && super::is_ground(b))
                        .find_map(|b| b.style.fill.as_ref().and_then(super::mean_lightness))
                        .unwrap_or(255.0);
                    let ink = e.style.fill.as_ref().and_then(super::mean_lightness).unwrap();
                    assert!((ink - below).abs() >= 80.0, "{id}: text {} on {below}", e.id);
                }
            }
            doc.validate().unwrap();
        }
    }
}
