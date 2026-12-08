//! OpenDocument fill and line definitions of drawn shapes: `draw:gradient`, `draw:stroke-dash` and `draw:marker`
//! (in `office:styles`), read into gradients, dash styles and arrowheads and written for them.
use super::super::extras::{Arrowhead, Gradient, LineDash};
use super::{attr, bad, color, length, Error, D, SVG};
use std::collections::{BTreeMap, HashMap};

/// A dash length: relative to the line width (a percentage) or in twips.
#[derive(Clone, Copy, Debug)]
pub(super) enum DashLength {
    Relative(f64),
    Twips(f64),
}

/// A `draw:stroke-dash`: `dots1` dashes of `length1`, `dots2` dashes of `length2`, `distance` apart.
#[derive(Clone, Copy, Debug)]
pub(super) struct Dash {
    dots1: u32,
    length1: DashLength,
    dots2: u32,
    length2: DashLength,
}

/// The fill and line definitions of a document by name.
#[derive(Clone, Debug, Default)]
pub(super) struct Definitions {
    gradients: HashMap<String, (u32, Gradient)>,
    dashes: HashMap<String, Dash>,
    markers: HashMap<String, Arrowhead>,
    /// Hatches: style, colour, distance (twips) and rotation (degrees counterclockwise).
    hatches: HashMap<String, (String, u32, i32, f64)>,
    /// Bitmap fills: the picture's path in the package.
    fill_images: HashMap<String, String>,
}

/// An ODF angle (`draw:angle`: tenths of a degree without a unit, or deg, rad or grad) in degrees.
fn angle(v: &str) -> Option<f64> {
    let v = v.trim();
    if let Some(d) = v.strip_suffix("deg") {
        d.trim().parse().ok()
    } else if let Some(r) = v.strip_suffix("grad") {
        r.trim().parse::<f64>().ok().map(|g| g * 0.9)
    } else if let Some(r) = v.strip_suffix("rad") {
        r.trim().parse::<f64>().ok().map(f64::to_degrees)
    } else {
        v.parse::<f64>().ok().map(|t| t / 10.0)
    }
}

fn dash_length(v: Option<&str>) -> DashLength {
    match v.map(str::trim) {
        Some(p) if p.ends_with('%') => DashLength::Relative(p.trim_end_matches('%').parse::<f64>().unwrap_or(100.0) / 100.0),
        Some(l) => length(l).map_or(DashLength::Relative(1.0), |t| DashLength::Twips(f64::from(t))),
        // A dash without a length is a dot as long as the line is wide.
        None => DashLength::Relative(1.0),
    }
}

/// The arrowhead a marker stands for, by its name: LibreOffice's "Circle", "Square 45", "Line Arrow" and "Arrow
/// concave", Word's imported "msArrowOvalEnd", "msArrowDiamondEnd", "msArrowOpenEnd" and "msArrowStealthEnd", and
/// DOC42's own names. Other markers (arrows, triangles) are triangles; a marker whose outline has curves is an oval.
fn marker_kind(name: &str, path: &str) -> Arrowhead {
    let n = name.replace("_20_", " ").to_ascii_lowercase();
    if ["oval", "circle", "ellipse"].iter().any(|w| n.contains(w)) {
        Arrowhead::Oval
    } else if n.contains("diamond") || n.contains("square") {
        Arrowhead::Diamond
    } else if n.contains("stealth") || n.contains("concave") {
        Arrowhead::Stealth
    } else if n.contains("open") || n.contains("line arrow") {
        Arrowhead::Open
    } else if path.contains(['c', 'C', 'a', 'A']) && !n.contains("arrow") && !n.contains("triangle") {
        Arrowhead::Oval
    } else {
        Arrowhead::Triangle
    }
}

impl Definitions {
    /// Collects the definitions of a document (styles.xml or content.xml).
    pub(super) fn read(&mut self, doc: &roxmltree::Document<'_>) {
        for n in doc.descendants().filter(|n| n.is_element() && n.tag_name().namespace() == Some(D)) {
            let Some(name) = attr(n, D, "name") else { continue };
            match n.tag_name().name() {
                "gradient" => {
                    // Linear and axial gradients run from the start colour to the end colour; radial, ellipsoid,
                    // square and rectangular ones are read as linear too.
                    let start = attr(n, D, "start-color").and_then(|c| color(c).ok()).unwrap_or(0);
                    let end = attr(n, D, "end-color").and_then(|c| color(c).ok()).unwrap_or(0xFF_FFFF);
                    // ODF angles turn counterclockwise from a gradient running top to bottom; DOC42's turn
                    // clockwise from one running left to right.
                    let a = attr(n, D, "angle").and_then(angle).unwrap_or(0.0);
                    let degrees = (90.0 - a).round().rem_euclid(360.0) as i32;
                    self.gradients.insert(name.into(), (start, Gradient { to: end, angle: degrees }));
                }
                "stroke-dash" => {
                    let count = |a: &str| attr(n, D, a).and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0);
                    self.dashes.insert(
                        name.into(),
                        Dash {
                            dots1: count("dots1"),
                            length1: dash_length(attr(n, D, "dots1-length")),
                            dots2: count("dots2"),
                            length2: dash_length(attr(n, D, "dots2-length")),
                        },
                    );
                }
                "hatch" => {
                    let style = attr(n, D, "style").unwrap_or("single").to_owned();
                    let colour = attr(n, D, "color").and_then(|c| color(c).ok()).unwrap_or(0);
                    let distance = attr(n, D, "distance").and_then(|d| length(d).ok()).unwrap_or(60);
                    let rotation = attr(n, D, "rotation").and_then(angle).unwrap_or(0.0);
                    self.hatches.insert(name.into(), (style, colour, distance, rotation));
                }
                "fill-image" => {
                    if let Some(href) = n.attributes().find(|a| a.name() == "href").map(|a| a.value()) {
                        self.fill_images.insert(name.into(), href.into());
                    }
                }
                "marker" => {
                    let label = attr(n, D, "display-name").unwrap_or(name);
                    let kind = marker_kind(&format!("{name} {label}"), attr(n, SVG, "d").unwrap_or(""));
                    self.markers.insert(name.into(), kind);
                }
                _ => {}
            }
        }
    }
    /// The start colour and gradient of a named gradient.
    pub(super) fn gradient(&self, name: &str) -> Option<(u32, Gradient)> {
        self.gradients.get(name).copied()
    }
    /// The dash style nearest to a named stroke dash on a line `width` twips wide: by the length of its dashes
    /// against the line width (up to 1.5 a dot, up to 6 a dash, longer a long dash) and its dots between them
    /// (one: dash-dot, two or more: long dash-dot-dot).
    pub(super) fn dash(&self, name: &str, width: i32) -> LineDash {
        let Some(d) = self.dashes.get(name) else { return LineDash::Dash };
        let width = f64::from(width.max(20));
        let relative = |l: DashLength| match l {
            DashLength::Relative(v) => v,
            DashLength::Twips(t) => t / width,
        };
        let parts: Vec<(u32, f64)> =
            [(d.dots1, relative(d.length1)), (d.dots2, relative(d.length2))].into_iter().filter(|(n, _)| *n > 0).collect();
        let long = parts.iter().map(|(_, l)| *l).fold(0.0, f64::max);
        let short = parts.iter().map(|(_, l)| *l).fold(f64::INFINITY, f64::min);
        if parts.is_empty() {
            return LineDash::Dash;
        }
        if parts.len() == 1 || long < short * 1.6 {
            return if long <= 1.5 {
                LineDash::Dot
            } else if long < 6.0 {
                LineDash::Dash
            } else {
                LineDash::LongDash
            };
        }
        let dots: u32 = parts.iter().filter(|(_, l)| *l < long * 0.6).map(|(n, _)| *n).sum();
        if dots >= 2 {
            LineDash::LongDashDotDot
        } else if long >= 6.0 {
            LineDash::LongDashDot
        } else {
            LineDash::DashDot
        }
    }
    /// A named hatch: its style, colour, distance in twips and rotation in degrees.
    pub(super) fn hatch(&self, name: &str) -> Option<(String, u32, i32, f64)> {
        self.hatches.get(name).cloned()
    }
    /// The package path of a named bitmap fill's picture.
    pub(super) fn fill_image(&self, name: &str) -> Option<&str> {
        self.fill_images.get(name).map(String::as_str)
    }
    /// The arrowhead of a named marker (none for an empty name).
    pub(super) fn marker(&self, name: &str) -> Arrowhead {
        if name.trim().is_empty() {
            return Arrowhead::None;
        }
        self.markers.get(name).copied().unwrap_or_else(|| marker_kind(name, ""))
    }
}

/// The name and definition of a gradient from `from` along `g`.
pub(super) fn gradient_definition(from: u32, g: Gradient) -> (String, String) {
    let angle = (90 - i64::from(g.angle)).rem_euclid(360);
    let (from, to) = (from & 0xFF_FFFF, g.to & 0xFF_FFFF);
    let name = format!("DOC42Gradient_{from:06x}_{to:06x}_{angle}");
    let xml = format!(
        "<draw:gradient xmlns:draw=\"{D}\" draw:name=\"{name}\" draw:style=\"linear\" draw:start-color=\"#{from:06x}\" draw:end-color=\"#{to:06x}\" draw:start-intensity=\"100%\" draw:end-intensity=\"100%\" draw:angle=\"{}\" draw:border=\"0%\"/>",
        angle * 10
    );
    (name, xml)
}

/// The name and definition of a hatch of a pattern's foreground colour (drawn on its background colour).
pub(super) fn hatch_definition(style: &str, angle: i32, distance: i32, colour: u32) -> (String, String) {
    let colour = colour & 0xFF_FFFF;
    let name = format!("DOC42Hatch_{style}_{angle}_{distance}_{colour:06x}");
    let xml = format!(
        "<draw:hatch xmlns:draw=\"{D}\" draw:name=\"{name}\" draw:style=\"{style}\" draw:color=\"#{colour:06x}\" draw:distance=\"{}pt\" draw:rotation=\"{}\"/>",
        f64::from(distance) / 20.0,
        angle * 10
    );
    (name, xml)
}

/// The name and definition of a bitmap fill of the picture at `path`, repeated.
pub(super) fn fill_image_definition(name: &str, path: &str) -> String {
    format!(
        "<draw:fill-image xmlns:draw=\"{D}\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" draw:name=\"{name}\" xlink:href=\"{path}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>"
    )
}

/// The name and definition of a stroke dash, in multiples of the line width (Word's presets: round dot 1:1, dash
/// 4:3, dash-dot 4:3:1:3, long dash 8:3, long dash-dot 8:3:1:3, long dash-dot-dot 8:3:1:3:1:3).
pub(super) fn dash_definition(dash: LineDash) -> Option<(String, String)> {
    let (dots1, length1, dots2, distance) = match dash {
        LineDash::Solid => return None,
        LineDash::Dot => (1, 100, 0, 100),
        LineDash::Dash => (1, 400, 0, 300),
        LineDash::DashDot => (1, 400, 1, 300),
        LineDash::LongDash => (1, 800, 0, 300),
        LineDash::LongDashDot => (1, 800, 1, 300),
        LineDash::LongDashDotDot => (1, 800, 2, 300),
    };
    let name = format!("DOC42Dash_{dash:?}");
    let second = if dots2 > 0 { format!(" draw:dots2=\"{dots2}\" draw:dots2-length=\"100%\"") } else { String::new() };
    let xml = format!(
        "<draw:stroke-dash xmlns:draw=\"{D}\" draw:name=\"{name}\" draw:style=\"rect\" draw:dots1=\"{dots1}\" draw:dots1-length=\"{length1}%\"{second} draw:distance=\"{distance}%\"/>"
    );
    Some((name, xml))
}

/// The name and definition of an arrowhead marker (pointing up, its tip at the top), and whether it is centred on
/// the line's end.
pub(super) fn marker_definition(a: Arrowhead) -> Option<(String, String, bool)> {
    let (view, path, centred) = match a {
        Arrowhead::None => return None,
        Arrowhead::Triangle => ("0 0 20 30", "M10 0l10 30h-20z", false),
        Arrowhead::Stealth => ("0 0 20 30", "M10 0l10 30l-10-8l-10 8z", false),
        Arrowhead::Open => ("0 0 20 30", "M10 0l10 28l-3 2l-7-22l-7 22l-3-2z", false),
        Arrowhead::Diamond => ("0 0 20 20", "M10 0l10 10l-10 10l-10-10z", true),
        Arrowhead::Oval => ("0 0 20 20", "M10 0C15.52 0 20 4.48 20 10C20 15.52 15.52 20 10 20C4.48 20 0 15.52 0 10C0 4.48 4.48 0 10 0z", true),
    };
    let name = format!("DOC42Arrow_{a:?}");
    let xml = format!("<draw:marker xmlns:draw=\"{D}\" xmlns:svg=\"{SVG}\" draw:name=\"{name}\" svg:viewBox=\"{view}\" svg:d=\"{path}\"/>");
    Some((name, xml, centred))
}

/// styles.xml with the definitions DOC42 writes (`defs`, by name) in its `office:styles`, replacing those an earlier
/// save left there (named DOC42…). Unchanged when there are none of either.
pub(super) fn with_definitions(styles: &str, defs: &BTreeMap<String, String>) -> Result<String, Error> {
    const O: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
    let doc = roxmltree::Document::parse(styles).map_err(bad)?;
    let root = doc.root_element();
    // Definitions the styles themselves still use (shapes of headers and footers kept from the file) stay.
    let referenced: std::collections::HashSet<&str> = doc
        .descendants()
        .filter(|n| n.is_element())
        .flat_map(|n| n.attributes())
        .filter(|a| a.namespace() == Some(D) && matches!(a.name(), "fill-gradient-name" | "fill-hatch-name" | "fill-image-name" | "stroke-dash" | "marker-start" | "marker-end"))
        .map(|a| a.value())
        .collect();
    let definitions: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().namespace() == Some(D) && matches!(n.tag_name().name(), "gradient" | "hatch" | "fill-image" | "stroke-dash" | "marker"))
        .filter(|n| attr(*n, D, "name").is_some_and(|name| name.starts_with("DOC42")))
        .collect();
    let kept: std::collections::HashSet<&str> =
        definitions.iter().filter_map(|n| attr(*n, D, "name")).filter(|name| referenced.contains(name)).collect();
    let stale: Vec<std::ops::Range<usize>> = definitions
        .iter()
        .filter(|n| !attr(**n, D, "name").is_some_and(|name| kept.contains(name)))
        .map(|n| n.range())
        .collect();
    let defs: BTreeMap<&String, &String> = defs.iter().filter(|(name, _)| !kept.contains(name.as_str())).collect();
    if defs.is_empty() && stale.is_empty() {
        return Ok(styles.to_owned());
    }
    let joined: String = defs.values().map(|v| v.as_str()).collect();
    // Edits as (position, length removed, text inserted), applied from the end.
    let mut edits: Vec<(usize, usize, String)> = stale.iter().map(|r| (r.start, r.len(), String::new())).collect();
    if !joined.is_empty() {
        if let Some(office_styles) = root.children().find(|n| n.has_tag_name((O, "styles"))) {
            let range = office_styles.range();
            let open_end = super::opening_tag_end(styles, range.start)?;
            if styles[..open_end].ends_with('/') {
                // <office:styles/> becomes <office:styles>…</office:styles>.
                let tag = &styles[range.start + 1..open_end - 1];
                let qname = tag.split(|c: char| c.is_whitespace()).next().unwrap_or("office:styles");
                edits.push((open_end - 1, 2, format!(">{joined}</{qname}>")));
            } else {
                edits.push((open_end + 1, 0, joined));
            }
        } else {
            // office:styles comes before the automatic and master styles.
            let at = root
                .children()
                .find(|n| n.has_tag_name((O, "automatic-styles")) || n.has_tag_name((O, "master-styles")))
                .map(|n| n.range().start)
                .or_else(|| styles[..root.range().end].rfind("</"))
                .ok_or_else(|| bad("ODT styles"))?;
            edits.push((at, 0, format!("<office:styles xmlns:office=\"{O}\">{joined}</office:styles>")));
        }
    }
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = styles.to_owned();
    for (at, len, text) in edits {
        out.replace_range(at..at + len, &text);
    }
    Ok(out)
}
