//! The graphics editor: shapes and icons, fill, outline, transparency, type, palettes, stacking order and groups.
//! Each command is one form (the host's input dialog) and one undo step.
use crate::words::{lang, tr};
use crate::{number, Lbl};
use label42::arrange::{self, Order};
use label42::design::{Blend, Brush, Element, Kind, Pattern, Stop, Stroke};
use suite42_app::InputRequest;

pub const ADD_SHAPE: u16 = 50;
pub const ADD_ICON: u16 = 51;
pub const FILL: u16 = 52;
pub const OUTLINE: u16 = 53;
pub const LOOK: u16 = 54;
pub const TYPE: u16 = 55;
pub const PALETTE: u16 = 56;
pub const FRONT: u16 = 57;
pub const FORWARD: u16 = 58;
pub const BACKWARD: u16 = 59;
pub const BACK: u16 = 60;
pub const GROUP: u16 = 61;
pub const UNGROUP: u16 = 62;
/// One command per shape, for the toolbar's Shape menu (as on the Mac).
pub const ADD_LINE: u16 = 63;
pub const ADD_ELLIPSE: u16 = 64;
pub const ADD_POLYGON: u16 = 65;
pub const ADD_STAR: u16 = 66;
pub const ADD_SEAL: u16 = 67;
pub const ADD_WAVY: u16 = 68;
pub const ADD_TAG: u16 = 69;
/// The shape commands in `SHAPES` order.
pub const SHAPE_COMMANDS: [u16; 6] = [ADD_ELLIPSE, ADD_POLYGON, ADD_STAR, ADD_SEAL, ADD_WAVY, ADD_TAG];

pub const SHAPES: [&str; 6] = ["Ellipse", "Polygon", "Star", "Seal", "Wavy shape", "Tag"];
const FILLS: [&str; 5] = ["None", "Solid", "Gradient", "Radial gradient", "Pattern"];
const PATTERNS: [&str; 5] = ["Dots", "Stripes", "Grid", "Checks", "Waves"];
const DASHES: [&str; 3] = ["Solid", "Dashed", "Dotted"];
const BLENDS: [&str; 2] = ["Normal", "Multiply (like ink)"];
const ALL_SETS: &str = "All sets";
const ANY_ICON: &str = "(search above)";

fn yes(v: &str) -> bool {
    v == "Yes"
}

fn yes_no(b: bool) -> String {
    if b { "Yes" } else { "No" }.into()
}

fn color(v: &str, what: &str) -> Result<String, String> {
    let v = v.trim();
    let hex = if v.starts_with('#') { v.to_owned() } else { format!("#{v}") };
    label42::design::parse_color(&hex).map(|_| hex.to_lowercase()).ok_or_else(|| format!("{what}: enter a colour such as #2f6bff."))
}

fn pattern_name(p: Pattern) -> &'static str {
    PATTERNS[match p {
        Pattern::Dots => 0,
        Pattern::Stripes => 1,
        Pattern::Grid => 2,
        Pattern::Checks => 3,
        Pattern::Waves => 4,
    }]
}

fn pattern_of(name: &str) -> Pattern {
    match name {
        "Stripes" => Pattern::Stripes,
        "Grid" => Pattern::Grid,
        "Checks" => Pattern::Checks,
        "Waves" => Pattern::Waves,
        _ => Pattern::Dots,
    }
}

/// The fill as drawn: text and codes are black, classic filled frames black, other shapes empty.
pub fn effective_fill(e: &Element) -> Brush {
    if let Some(f) = &e.style.fill {
        return f.clone();
    }
    match e.kind {
        Kind::Text(_) | Kind::Code(_) => Brush::solid("#000000"),
        Kind::Rect { fill: true, .. } | Kind::Ellipse { fill: true, .. } => Brush::solid("#000000"),
        _ => Brush::None,
    }
}

/// The outline as drawn, if any.
pub fn effective_stroke(e: &Element) -> Option<Stroke> {
    if let Some(s) = &e.style.stroke {
        return Some(s.clone());
    }
    let line = |width: f64| Stroke { width, ..Stroke::default() };
    match e.kind {
        Kind::Line { stroke } if stroke > 0.0 => Some(line(stroke)),
        Kind::Rect { stroke, fill: false, .. } | Kind::Ellipse { stroke, fill: false } if stroke > 0.0 => Some(line(stroke)),
        Kind::Polygon { .. } | Kind::Star { .. } | Kind::Scallop { .. } | Kind::Tag { .. } | Kind::Path { .. } if e.style.fill.is_none() => Some(line(0.3)),
        _ => None,
    }
}

pub(crate) fn has_fill(e: &Element) -> bool {
    matches!(e.kind, Kind::Text(_) | Kind::Rect { .. } | Kind::Ellipse { .. } | Kind::Polygon { .. } | Kind::Star { .. } | Kind::Scallop { .. } | Kind::Tag { .. } | Kind::Path { .. })
}

pub(crate) fn has_outline(e: &Element) -> bool {
    matches!(e.kind, Kind::Line { .. } | Kind::Rect { .. } | Kind::Ellipse { .. } | Kind::Polygon { .. } | Kind::Star { .. } | Kind::Scallop { .. } | Kind::Tag { .. } | Kind::Path { .. } | Kind::Icon { .. })
}

fn brush_colors(b: &Brush) -> (String, String) {
    match b {
        Brush::None => ("#000000".into(), "#ffffff".into()),
        Brush::Solid { color } => (color.clone(), "#ffffff".into()),
        Brush::Linear { stops, .. } | Brush::Radial { stops } => (
            stops.first().map_or("#000000".into(), |s| s.color.clone()),
            stops.last().map_or("#ffffff".into(), |s| s.color.clone()),
        ),
        Brush::Pattern { color, background, .. } => (color.clone(), background.clone().unwrap_or_else(|| "#ffffff".into())),
    }
}

impl Lbl {
    fn selected(&self) -> Result<&Element, String> {
        let doc = self.doc.as_ref().ok_or("Create or open a label first.")?;
        self.element.and_then(|i| doc.elements.get(i)).ok_or_else(|| "Select an element on the label first.".into())
    }

    /// Ids of the selected element, the elements added to it (Ctrl/Shift-click) and their groups.
    pub fn selection_ids(&self) -> Vec<String> {
        let Some(doc) = &self.doc else { return vec![] };
        let Some(e) = self.element.and_then(|i| doc.elements.get(i)) else { return vec![] };
        let mut ids = vec![e.id.clone()];
        ids.extend(self.also.iter().filter(|id| doc.elements.iter().any(|x| &x.id == *id)).cloned());
        arrange::with_groups(doc, &ids)
    }

    /// Ctrl/Shift-click: adds an element to the selection or takes it out.
    pub fn extend_selection(&mut self, i: usize) {
        let Some(doc) = &self.doc else { return };
        let Some(id) = doc.elements.get(i).map(|e| e.id.clone()) else { return };
        match self.element {
            None => self.element = Some(i),
            Some(primary) if primary == i => {}
            Some(_) => {
                if let Some(at) = self.also.iter().position(|x| *x == id) {
                    self.also.remove(at);
                } else {
                    self.also.push(id);
                }
            }
        }
    }

    pub fn graphics_request(&self, id: u16) -> Option<InputRequest> {
        let request = |title: &'static str, fields: Vec<(&'static str, String)>| Some(InputRequest { title, fields });
        let e = self.selected().ok();
        match id {
            ADD_SHAPE => request("Add Shape", vec![("Shape", SHAPES[2].into())]),
            ADD_ICON => request("Add Icon", vec![("Search (name or word, any language)", String::new()), ("Set", ALL_SETS.into()), ("Icon", ANY_ICON.into())]),
            PALETTE => request("Apply Palette", vec![("Palette", label42::palettes::PALETTES[0].en.into()), ("Fonts too", "Yes".into())]),
            FILL => {
                let e = e.filter(|e| has_fill(e))?;
                let b = effective_fill(e);
                let (a, z) = brush_colors(&b);
                let (kind, angle, pattern, size) = match &b {
                    Brush::None => (FILLS[0], 0.0, Pattern::Dots, 3.0),
                    Brush::Solid { .. } => (FILLS[1], 0.0, Pattern::Dots, 3.0),
                    Brush::Linear { angle, .. } => (FILLS[2], *angle, Pattern::Dots, 3.0),
                    Brush::Radial { .. } => (FILLS[3], 0.0, Pattern::Dots, 3.0),
                    Brush::Pattern { pattern, size, angle, .. } => (FILLS[4], *angle, *pattern, *size),
                };
                request(
                    "Fill",
                    vec![
                        ("Kind", kind.into()),
                        ("Colour (#rrggbb)", a),
                        ("Second colour: gradient end or pattern background", z),
                        ("Direction or pattern angle, °", crate::canvas::mm(angle)),
                        ("Pattern", pattern_name(pattern).into()),
                        ("Pattern repeat, mm", crate::canvas::mm(size)),
                    ],
                )
            }
            OUTLINE => {
                let e = e.filter(|e| has_outline(e))?;
                let s = effective_stroke(e);
                let on = s.as_ref().is_some_and(|s| s.width > 0.0);
                let s = s.unwrap_or_default();
                let dash = if s.dash.is_empty() { DASHES[0] } else if s.dash[0] == 0.0 { DASHES[2] } else { DASHES[1] };
                let mut fields = vec![];
                if !matches!(e.kind, Kind::Icon { .. }) {
                    fields.push(("Outline", yes_no(on)));
                }
                fields.push(("Colour (#rrggbb)", s.color.clone()));
                if !matches!(e.kind, Kind::Icon { .. }) {
                    fields.push(("Width, mm", crate::canvas::mm(if on { s.width } else { 0.4 })));
                    fields.push(("Style", dash.into()));
                    fields.push(("Round ends", yes_no(s.round)));
                    fields.push(("Second line inside, mm apart (0: single)", crate::canvas::mm(s.double)));
                }
                request("Outline", fields)
            }
            LOOK => {
                let e = e?;
                request(
                    "Appearance",
                    vec![
                        ("Opacity, %", crate::canvas::mm((e.style.opacity() * 100.0).round())),
                        ("Blending", if e.style.blend == Blend::Multiply { BLENDS[1] } else { BLENDS[0] }.into()),
                    ],
                )
            }
            TYPE => {
                let Kind::Text(t) = &e?.kind else { return None };
                let font = label42::fonts::fonts().iter().find(|f| f.id == t.font).map_or("Noto Sans", |f| f.name);
                request(
                    "Type",
                    vec![
                        ("Font", font.into()),
                        ("Letter spacing, thousandths of an em", crate::canvas::mm(t.tracking)),
                        ("Capitals", yes_no(t.caps)),
                        ("Line height, em (empty: automatic)", t.line_height.map(crate::canvas::mm).unwrap_or_default()),
                        ("Curve radius, mm: + arches up, − curves down, 0 straight", crate::canvas::mm(t.arc)),
                    ],
                )
            }
            GROUP => {
                let doc = self.doc.as_ref()?;
                let mine = self.selection_ids();
                let first = doc.elements.iter().find(|x| !mine.contains(&x.id))?;
                request("Group", vec![("Group the selected element with", crate::kind_title(first))])
            }
            _ => None,
        }
    }

    pub fn graphics_choices(&self, id: u16) -> Vec<(usize, Vec<String>)> {
        let strings = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let yes_no = || strings(&["Yes", "No"]);
        match id {
            ADD_SHAPE => vec![(0, strings(&SHAPES))],
            ADD_ICON => {
                let ru = lang() == "ru";
                let mut sets = vec![ALL_SETS.to_owned()];
                sets.extend(label42::icons::categories().iter().map(|c| if ru { c.ru.clone() } else { c.en.clone() }));
                let mut icons = vec![ANY_ICON.to_owned()];
                icons.extend(label42::icons::search("", None).iter().map(|i| if ru { i.ru.clone() } else { i.en.clone() }));
                vec![(1, sets), (2, icons)]
            }
            PALETTE => vec![(0, label42::palettes::PALETTES.iter().map(|p| if lang() == "ru" { p.ru } else { p.en }.to_owned()).collect()), (1, yes_no())],
            FILL => vec![(0, strings(&FILLS)), (4, strings(&PATTERNS))],
            OUTLINE => match self.selected().map(|e| &e.kind) {
                Ok(Kind::Icon { .. }) => vec![],
                _ => vec![(0, yes_no()), (3, strings(&DASHES)), (4, yes_no())],
            },
            LOOK => vec![(1, strings(&BLENDS))],
            TYPE => vec![(0, label42::fonts::fonts().iter().map(|f| f.name.to_owned()).collect()), (2, yes_no())],
            GROUP => {
                let Some(doc) = &self.doc else { return vec![] };
                let mine = self.selection_ids();
                vec![(0, doc.elements.iter().filter(|x| !mine.contains(&x.id)).map(crate::kind_title).collect())]
            }
            _ => vec![],
        }
    }

    pub fn graphics_input(&mut self, id: u16, values: &[String]) -> Result<(), String> {
        let field = |n: usize| values.get(n).map(String::as_str).ok_or_else(|| "The form is incomplete.".to_string());
        match id {
            ADD_SHAPE => self.add_shape(field(0)?),
            ADD_ICON => {
                let ru = lang() == "ru";
                let set = label42::icons::categories().iter().find(|c| c.en == field(1).unwrap_or("") || c.ru == field(1).unwrap_or("")).map(|c| c.id.clone());
                let query = field(0)?.trim();
                let icon = if !query.is_empty() || field(2)? == ANY_ICON {
                    label42::icons::search(query, set.as_deref()).first().map(|i| i.id.clone())
                } else {
                    label42::icons::search("", None).iter().find(|i| if ru { i.ru == field(2).unwrap_or("") } else { i.en == field(2).unwrap_or("") }).map(|i| i.id.clone())
                };
                let icon = icon.ok_or("No icon matches; try another word or set.")?;
                self.add_icon(&icon)
            }
            PALETTE => {
                let name = field(0)?;
                let p = label42::palettes::PALETTES.iter().find(|p| p.en == name || p.ru == name || p.id == name).ok_or("Choose a palette from the list.")?;
                let fonts = yes(field(1)?);
                self.change(|d| {
                    label42::palettes::apply(d, p, fonts);
                    Ok(())
                })
            }
            FILL => {
                let i = self.element.ok_or("Select an element on the label first.")?;
                let a = color(field(1)?, "Colour")?;
                let z = color(field(2)?, "Second colour")?;
                let angle = number(field(3)?, "Angle")? % 360.0;
                let stops = |a: &str, z: &str| vec![Stop { offset: 0.0, color: a.into() }, Stop { offset: 1.0, color: z.into() }];
                let brush = match field(0)? {
                    "None" => Brush::None,
                    "Gradient" => Brush::Linear { stops: stops(&a, &z), angle },
                    "Radial gradient" => Brush::Radial { stops: stops(&a, &z) },
                    "Pattern" => Brush::Pattern {
                        pattern: pattern_of(field(4)?),
                        color: a,
                        background: Some(z),
                        size: number(field(5)?, "Pattern repeat")?.clamp(0.8, 20.0),
                        angle,
                    },
                    _ => Brush::Solid { color: a },
                };
                if brush == Brush::None && matches!(self.selected()?.kind, Kind::Text(_)) {
                    return Err("Text needs a colour.".into());
                }
                self.change(|d| {
                    d.elements[i].style.fill = Some(brush);
                    Ok(())
                })
            }
            OUTLINE => {
                let i = self.element.ok_or("Select an element on the label first.")?;
                if matches!(self.selected()?.kind, Kind::Icon { .. }) {
                    let c = color(field(0)?, "Colour")?;
                    return self.change(|d| {
                        let e = &mut d.elements[i];
                        e.style.stroke = Some(Stroke { color: c, ..e.style.stroke.clone().unwrap_or_default() });
                        Ok(())
                    });
                }
                let on = yes(field(0)?);
                let width = if on { number(field(2)?, "Width")?.clamp(0.05, 20.0) } else { 0.0 };
                let mut s = Stroke { color: color(field(1)?, "Colour")?, width, ..Stroke::default() };
                match field(3)? {
                    "Dashed" => s.dash = vec![(width * 4.0).max(1.0), (width * 2.5).max(0.6)],
                    "Dotted" => {
                        s.dash = vec![0.0, (width * 2.5).max(0.6)];
                        s.round = true;
                    }
                    _ => {}
                }
                s.round |= yes(field(4)?);
                s.double = number(field(5)?, "Second line")?.clamp(0.0, 20.0);
                self.change(|d| {
                    let e = &mut d.elements[i];
                    match &mut e.kind {
                        Kind::Line { stroke } => *stroke = width.max(0.05),
                        Kind::Rect { stroke, .. } | Kind::Ellipse { stroke, .. } => *stroke = width,
                        _ => {}
                    }
                    e.style.stroke = Some(s);
                    Ok(())
                })
            }
            LOOK => {
                let i = self.element.ok_or("Select an element on the label first.")?;
                let opacity = (number(field(0)?, "Opacity")? / 100.0).clamp(0.0, 1.0);
                let blend = if field(1)? == BLENDS[1] { Blend::Multiply } else { Blend::Normal };
                self.change(|d| {
                    let e = &mut d.elements[i];
                    e.style.opacity = (opacity < 0.999).then_some((opacity * 100.0).round() / 100.0);
                    e.style.blend = blend;
                    Ok(())
                })
            }
            TYPE => {
                let i = self.element.ok_or("Select an element on the label first.")?;
                let name = field(0)?;
                let font = label42::fonts::fonts().iter().find(|f| f.name == name || f.id == name).ok_or("Choose a font from the list.")?.id;
                let tracking = number(field(1)?, "Letter spacing")?.clamp(-100.0, 800.0);
                let caps = yes(field(2)?);
                let leading = field(3)?.trim();
                let line_height = if leading.is_empty() { None } else { Some(number(leading, "Line height")?.clamp(0.7, 3.0)) };
                let arc = number(field(4)?, "Curve radius")?;
                let arc = if arc == 0.0 { 0.0 } else { arc.signum() * arc.abs().clamp(3.0, 2000.0) };
                self.change(|d| {
                    let Kind::Text(t) = &mut d.elements[i].kind else { return Err("Select a text first.".into()) };
                    t.font = if font == "noto-sans" { String::new() } else { font.into() };
                    t.tracking = tracking;
                    t.caps = caps;
                    t.line_height = line_height;
                    t.arc = arc;
                    if arc != 0.0 {
                        t.wrap = false;
                    }
                    Ok(())
                })
            }
            GROUP => {
                let doc = self.doc.as_ref().ok_or("Create or open a label first.")?;
                let name = field(0)?;
                let other = doc.elements.iter().find(|x| crate::kind_title(x) == name).map(|x| x.id.clone()).ok_or("Choose an element from the list.")?;
                self.also.push(other);
                self.group_selection()
            }
            _ => Err("Unknown command".into()),
        }
    }

    pub fn graphics_action(&mut self, id: u16) -> Result<(), String> {
        if let Some(i) = SHAPE_COMMANDS.iter().position(|c| *c == id) {
            return self.add_shape(SHAPES[i]);
        }
        match id {
            ADD_LINE => {
                let w = self.doc.as_ref().map(|d| d.label.width * 0.8).ok_or("Choose a label first.")?;
                self.add_element(tr("Line"), Kind::Line { stroke: 0.4 }, (w, 0.0))
            }
            FRONT | FORWARD | BACKWARD | BACK => {
                let order = match id {
                    FRONT => Order::Front,
                    FORWARD => Order::Forward,
                    BACKWARD => Order::Backward,
                    _ => Order::Back,
                };
                let ids = self.selection_ids();
                let primary = self.selected()?.id.clone();
                let mut moved = false;
                self.change(|d| {
                    moved = arrange::reorder(d, &ids, order);
                    Ok(())
                })?;
                self.element = self.doc.as_ref().and_then(|d| d.elements.iter().position(|e| e.id == primary));
                if moved {
                    Ok(())
                } else {
                    Err("The element is already there.".into())
                }
            }
            GROUP => self.group_selection(),
            UNGROUP => {
                let ids = self.selection_ids();
                let mut changed = false;
                self.change(|d| {
                    changed = arrange::ungroup(d, &ids);
                    Ok(())
                })?;
                self.also.clear();
                if changed {
                    Ok(())
                } else {
                    Err("The element is not in a group.".into())
                }
            }
            _ => Err("Unknown command".into()),
        }
    }

    fn group_selection(&mut self) -> Result<(), String> {
        let ids = self.selection_ids();
        let mut grouped = None;
        self.change(|d| {
            grouped = arrange::group(d, &ids);
            Ok(())
        })?;
        self.also.clear();
        grouped.map(|_| ()).ok_or_else(|| "Select two or more elements to group (Ctrl-click or Group With…).".into())
    }

    fn add_shape(&mut self, name: &str) -> Result<(), String> {
        let (w, h) = self.doc.as_ref().map(|d| (d.label.width, d.label.height)).ok_or("Choose a label first.")?;
        let side = w.min(h) * 0.5;
        let (kind, fill, size) = match name {
            "Ellipse" => (Kind::Ellipse { stroke: 0.0, fill: false }, "#2f6bff", (side, side)),
            "Polygon" => (Kind::Polygon { sides: 6 }, "#6b8f71", (side, side)),
            "Seal" => (Kind::Star { points: 24, inner: 0.82 }, "#c8553d", (side, side)),
            "Wavy shape" => (Kind::Scallop { bumps: 18, depth: 0.08 }, "#ff5c8a", (side, side)),
            "Tag" => {
                let th = (h * 0.5).min(h - 2.0).max(2.0);
                let r = |v: f64| (v * 10.0).round() / 10.0;
                (Kind::Tag { notch: r(th / 3.0), hole: r(th / 5.0) }, "#f1e2c4", ((w * 0.6).min(w - 2.0), th))
            }
            _ => (Kind::Star { points: 5, inner: 0.5 }, "#ffc93c", (side, side)),
        };
        self.add_element(tr(name), kind, size)?;
        let i = self.element.ok_or("The shape was not added.")?;
        // The fill joins the same undo step as the insertion.
        if let Some(e) = self.doc.as_mut().and_then(|d| d.elements.get_mut(i)) {
            e.style.fill = Some(Brush::solid(fill));
        }
        self.invalidate();
        Ok(())
    }

    fn add_icon(&mut self, id: &str) -> Result<(), String> {
        let side = self.doc.as_ref().map(|d| d.label.width.min(d.label.height) * 0.4).ok_or("Choose a label first.")?;
        let name = label42::icons::search("", None).iter().find(|i| i.id == id).map(|i| if lang() == "ru" { i.ru.clone() } else { i.en.clone() }).unwrap_or_default();
        self.add_element(name, Kind::Icon { icon: id.into(), weight: 2.0 }, (side, side))
    }
}
