//! Word layout details kept in `State::layout`: anchored pictures (`wp:anchor`) with their position, wrapping and
//! crop (`a:srcRect`), drawn shapes (`wps:wsp` rectangles, ellipses, lines and text boxes), DATE/TIME and document
//! fields, and the `evenAndOddHeaders` setting.
use super::super::extras::{Anchor, AnchorFrom, ArrowSize, Arrowhead, Crop, Gradient, LineDash, Shape, ShapeKind, Wrap};
use super::*;
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const WPS: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
pub(super) const SHAPE_NAMESPACE: &str = WPS;

/// The field kind of a DATE, TIME or document-property field instruction (its switches, such as a date format,
/// are not kept: DOC42 prints dates in the reader's locale).
pub(super) fn field(instruction: &str) -> Option<FieldKind> {
    let word = instruction.split_whitespace().next()?.to_ascii_uppercase();
    match word.as_str() {
        "DATE" => Some(FieldKind::Date),
        "TIME" | "TITLE" | "SUBJECT" | "AUTHOR" | "FILENAME" => Some(FieldKind::Custom(word)),
        _ => None,
    }
}
/// The instruction DOC42 writes for a field (None for fields Word files cannot hold).
pub(super) fn instruction(kind: &FieldKind) -> Option<String> {
    match kind {
        FieldKind::PageNumber => Some("PAGE".into()),
        FieldKind::PageCount => Some("NUMPAGES".into()),
        FieldKind::Date => Some("DATE".into()),
        // A page field with a number format of its own keeps its instruction.
        FieldKind::Custom(text) if crate::rich::extras::page_field_instruction(text).is_some() => Some(text.clone()),
        FieldKind::Custom(text) => match field(text)? {
            FieldKind::Custom(word) => Some(word),
            _ => Some("DATE".into()),
        },
    }
}

/// The `w:drawing` of a run, looking into `mc:AlternateContent` (its first choice).
fn drawing_of<'a, 'input>(child: roxmltree::Node<'a, 'input>) -> Option<roxmltree::Node<'a, 'input>> {
    if child.has_tag_name((W, "drawing")) {
        return Some(child);
    }
    if child.has_tag_name((MC, "AlternateContent")) {
        let choice = child.children().find(|n| n.has_tag_name((MC, "Choice")))?;
        return choice.descendants().find(|n| n.has_tag_name((W, "drawing")));
    }
    None
}
/// The `wp:anchor` of an anchored drawing.
fn anchor_of<'a, 'input>(drawing: roxmltree::Node<'a, 'input>) -> Option<roxmltree::Node<'a, 'input>> {
    drawing.children().find(|n| n.has_tag_name((WP, "anchor")))
}
/// A run that holds only anchored drawings (and its properties).
pub(super) fn anchored_run(r: roxmltree::Node<'_, '_>) -> bool {
    let mut any = false;
    for child in r.children().filter(|n| n.is_element() && !n.has_tag_name((W, "rPr"))) {
        match drawing_of(child).and_then(anchor_of) {
            Some(_) => any = true,
            None => return false,
        }
    }
    any
}
/// The anchored drawings of a paragraph, in order.
pub(super) fn anchored<'a, 'input>(p: roxmltree::Node<'a, 'input>) -> Vec<roxmltree::Node<'a, 'input>> {
    p.children()
        .filter(|r| r.has_tag_name((W, "r")) && anchored_run(*r))
        .flat_map(|r| r.children().filter_map(drawing_of).filter_map(anchor_of).collect::<Vec<_>>())
        .collect()
}
/// Whether a paragraph has content besides anchored drawings and its properties.
pub(super) fn has_content(p: roxmltree::Node<'_, '_>) -> bool {
    p.children()
        .filter(|n| n.is_element() && !n.has_tag_name((W, "pPr")))
        .any(|n| !(n.has_tag_name((W, "r")) && anchored_run(n)))
}

fn twips(emu: &str) -> Result<i32, Error> {
    let v = emu.trim().parse::<i64>().map_err(bad)?;
    Ok(((v + v.signum() * 317) / 635).clamp(-2_000_000, 2_000_000) as i32)
}
/// Position and wrapping of a `wp:anchor`.
pub(super) fn position(anchor: roxmltree::Node<'_, '_>) -> Result<Anchor, Error> {
    let mut out = Anchor::default();
    for (name, horizontal) in [("positionH", true), ("positionV", false)] {
        let Some(node) = anchor.children().find(|n| n.has_tag_name((WP, name))) else { continue };
        let from = match node.attribute("relativeFrom").unwrap_or("") {
            "page" => AnchorFrom::Page,
            "margin" | "topMargin" | "bottomMargin" | "leftMargin" | "rightMargin" | "insideMargin" | "outsideMargin" => {
                AnchorFrom::Margin
            }
            _ => AnchorFrom::Paragraph,
        };
        let offset = node
            .children()
            .find(|n| n.has_tag_name((WP, "posOffset")))
            .and_then(|n| n.text())
            .map(twips)
            .transpose()?
            .unwrap_or(0);
        if horizontal {
            out.x_twips = offset;
            out.x_from = from;
        } else {
            out.y_twips = offset;
            out.y_from = from;
        }
    }
    let behind = matches!(anchor.attribute("behindDoc"), Some("1" | "true" | "on"));
    out.wrap = anchor
        .children()
        .filter(|n| n.is_element())
        .find_map(|n| match n.tag_name().name() {
            "wrapTopAndBottom" => Some(Wrap::TopBottom),
            "wrapSquare" | "wrapTight" | "wrapThrough" => Some(Wrap::Square),
            "wrapNone" => Some(if behind { Wrap::Behind } else { Wrap::InFront }),
            _ => None,
        })
        .unwrap_or(Wrap::InFront);
    Ok(out)
}
/// The size (twips) of a drawing's `wp:extent`.
pub(super) fn extent(container: roxmltree::Node<'_, '_>) -> Result<(u32, u32), Error> {
    let extent = container.children().find(|n| n.has_tag_name((WP, "extent"))).ok_or_else(|| bad("drawing extent"))?;
    let size = |name: &str| -> Result<u32, Error> {
        let v = extent.attribute(name).ok_or_else(|| bad("drawing extent"))?.parse::<u64>().map_err(bad)?;
        u32::try_from((v + 317) / 635).map_err(|_| Error::Limit)
    };
    Ok((size("cx")?, size("cy")?))
}
/// The `a:srcRect` crop of a picture.
pub(super) fn crop(container: roxmltree::Node<'_, '_>) -> Crop {
    let Some(rect) = container.descendants().find(|n| n.has_tag_name((A, "srcRect"))) else { return Crop::default() };
    let v = |name: &str| rect.attribute(name).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0).clamp(0, 99_000);
    Crop { left: v("l"), top: v("t"), right: v("r"), bottom: v("b") }
}
/// Whether an anchored drawing is a picture (rather than a shape).
pub(super) fn is_picture(anchor: roxmltree::Node<'_, '_>) -> bool {
    // A picture in a text box's paragraphs belongs to that paragraph, not to the anchor.
    anchor
        .descendants()
        .filter(|n| n.has_tag_name((A, "blip")))
        .any(|b| !b.ancestors().take_while(|a| *a != anchor).any(|a| a.has_tag_name((WPS, "txbx"))))
}
fn color(node: Option<roxmltree::Node<'_, '_>>) -> Option<Option<u32>> {
    let node = node?;
    if node.children().any(|n| n.has_tag_name((A, "noFill"))) {
        return Some(None);
    }
    let fill = node.children().find(|n| n.has_tag_name((A, "solidFill")))?;
    let rgb = fill.children().find(|n| n.has_tag_name((A, "srgbClr")))?;
    Some(rgb.attribute("val").and_then(|v| u32::from_str_radix(v, 16).ok()))
}
/// The colour of a DrawingML colour element's parent (`a:srgbClr`, or a system colour's `lastClr`).
fn color_value(node: roxmltree::Node<'_, '_>) -> Option<u32> {
    let c = node.children().find(|n| n.has_tag_name((A, "srgbClr")) || n.has_tag_name((A, "sysClr")))?;
    let v = if c.has_tag_name((A, "sysClr")) { c.attribute("lastClr") } else { c.attribute("val") };
    v.and_then(|v| u32::from_str_radix(v, 16).ok())
}
/// A `a:gradFill`: its first and last stops, and the angle of `a:lin` (a path gradient is read as a linear one).
fn gradient(properties: roxmltree::Node<'_, '_>) -> Option<(u32, Gradient)> {
    let fill = properties.children().find(|n| n.has_tag_name((A, "gradFill")))?;
    let list = fill.children().find(|n| n.has_tag_name((A, "gsLst")))?;
    let mut stops: Vec<(i64, u32)> = list
        .children()
        .filter(|n| n.has_tag_name((A, "gs")))
        .filter_map(|gs| Some((gs.attribute("pos").and_then(|p| p.parse().ok()).unwrap_or(0), color_value(gs)?)))
        .collect();
    stops.sort_by_key(|(pos, _)| *pos);
    let (first, last) = (stops.first()?.1, stops.last()?.1);
    let angle = fill
        .children()
        .find(|n| n.has_tag_name((A, "lin")))
        .and_then(|l| l.attribute("ang"))
        .and_then(|a| a.parse::<i64>().ok())
        .map_or(0, |a| (a / 60_000).rem_euclid(360) as i32);
    Some((first, Gradient { to: last, angle }))
}
/// DrawingML preset dashes as DOC42 dash styles: Word's square dot (`sysDash`) is read as a dot, and its dash-dot-dot
/// presets as the long dash-dot-dot.
fn dash(value: &str) -> LineDash {
    match value {
        "dot" | "sysDot" | "sysDash" => LineDash::Dot,
        "dash" => LineDash::Dash,
        "dashDot" | "sysDashDot" => LineDash::DashDot,
        "lgDash" => LineDash::LongDash,
        "lgDashDot" => LineDash::LongDashDot,
        "lgDashDotDot" | "sysDashDotDot" => LineDash::LongDashDotDot,
        _ => LineDash::Solid,
    }
}
/// The DrawingML preset of a dash style: dots are Word's round dots (`sysDot`).
fn dash_preset(dash: LineDash) -> &'static str {
    match dash {
        LineDash::Solid => "solid",
        LineDash::Dot => "sysDot",
        LineDash::Dash => "dash",
        LineDash::DashDot => "dashDot",
        LineDash::LongDash => "lgDash",
        LineDash::LongDashDot => "lgDashDot",
        LineDash::LongDashDotDot => "lgDashDotDot",
    }
}
/// The arrowhead of an `a:headEnd` or `a:tailEnd` type (`arrow` is the open arrowhead).
fn arrowhead(value: Option<&str>) -> Arrowhead {
    match value {
        Some("triangle") => Arrowhead::Triangle,
        Some("stealth") => Arrowhead::Stealth,
        Some("arrow") => Arrowhead::Open,
        Some("diamond") => Arrowhead::Diamond,
        Some("oval") => Arrowhead::Oval,
        _ => Arrowhead::None,
    }
}
fn arrowhead_type(a: Arrowhead) -> &'static str {
    match a {
        Arrowhead::None => "none",
        Arrowhead::Triangle => "triangle",
        Arrowhead::Stealth => "stealth",
        Arrowhead::Open => "arrow",
        Arrowhead::Diamond => "diamond",
        Arrowhead::Oval => "oval",
    }
}
/// A `wps:wsp` shape; `paragraphs` reads the paragraphs of a text box.
pub(super) fn shape(
    anchor: roxmltree::Node<'_, '_>,
    id: u64,
    paragraph: u64,
    mut paragraphs: impl FnMut(roxmltree::Node<'_, '_>) -> Result<Vec<Paragraph>, Error>,
) -> Result<Shape, Error> {
    let wsp = anchor
        .descendants()
        .find(|n| n.has_tag_name((WPS, "wsp")))
        .ok_or_else(|| Error::Unsupported("DOCX drawing other than a picture or shape".into()))?;
    let (width_twips, height_twips) = extent(anchor)?;
    let properties = wsp.children().find(|n| n.has_tag_name((WPS, "spPr")));
    let geometry = properties
        .and_then(|p| p.children().find(|n| n.has_tag_name((A, "prstGeom"))))
        .and_then(|g| g.attribute("prst"))
        .unwrap_or("rect");
    let text = wsp
        .children()
        .find(|n| n.has_tag_name((WPS, "txbx")))
        .and_then(|t| t.children().find(|n| n.has_tag_name((W, "txbxContent"))));
    let kind = match geometry {
        "ellipse" => ShapeKind::Ellipse,
        "line" | "straightConnector1" => ShapeKind::Line,
        preset if ShapeKind::from_drawingml_preset(preset).is_some() => ShapeKind::from_drawingml_preset(preset).unwrap_or_default(),
        _ if text.is_some() => ShapeKind::TextBox,
        _ => ShapeKind::Rectangle,
    };
    let xfrm = properties.and_then(|p| p.children().find(|n| n.has_tag_name((A, "xfrm"))));
    let on = |name: &str| xfrm.and_then(|x| x.attribute(name)).is_some_and(|v| matches!(v, "1" | "true"));
    let line = properties.and_then(|p| p.children().find(|n| n.has_tag_name((A, "ln"))));
    let stroke = color(line).unwrap_or(Some(0));
    let stroke_twips = line
        .and_then(|l| l.attribute("w"))
        .and_then(|w| w.parse::<u64>().ok())
        .map_or(20, |emu| ((emu + 317) / 635).min(2_000) as u32);
    let gradient = properties.filter(|_| kind != ShapeKind::Line).and_then(gradient);
    // A pattern fill (`a:pattFill`): its preset's cells in the foreground colour (black by default) on the
    // background colour (white by default).
    let pattern = properties
        .filter(|_| kind != ShapeKind::Line)
        .and_then(|p| p.children().find(|n| n.has_tag_name((A, "pattFill"))))
        .map(|f| {
            let cells = f.attribute("prst").and_then(super::super::fill::preset).or_else(|| super::super::fill::preset("pct50")).unwrap_or_default();
            let colour = |name: &str| f.children().find(|n| n.has_tag_name((A, name))).and_then(color_value);
            super::super::fill::pattern(cells, colour("fgClr").unwrap_or(0), colour("bgClr").unwrap_or(0xFF_FFFF))
        });
    let fill = if kind == ShapeKind::Line {
        None
    } else {
        gradient.map(|(from, _)| from).or_else(|| pattern.map(|p| p.average())).or_else(|| color(properties).flatten())
    };
    // WordArt: the text box's text bent by a preset warp.
    let warp = wsp
        .children()
        .find(|n| n.has_tag_name((WPS, "bodyPr")))
        .and_then(|b| b.children().find(|n| n.has_tag_name((A, "prstTxWarp"))))
        .and_then(|w| w.attribute("prst"))
        .and_then(super::super::extras::TextWarp::from_drawingml);
    let dash = line
        .and_then(|l| l.children().find(|n| n.has_tag_name((A, "prstDash"))))
        .and_then(|d| d.attribute("val"))
        .map_or(LineDash::Solid, dash);
    let end = |name: &str| arrowhead(line.and_then(|l| l.children().find(|n| n.has_tag_name((A, name)))).and_then(|e| e.attribute("type")));
    // The line runs from its start (`a:headEnd`) to its end; mirrored horizontally it starts at the right, where the
    // DOC42 line ends.
    let (mut head, mut tail) = if kind == ShapeKind::Line { (end("headEnd"), end("tailEnd")) } else { (Arrowhead::None, Arrowhead::None) };
    let size = |name: &str, attribute: &str| {
        line.and_then(|l| l.children().find(|n| n.has_tag_name((A, name))))
            .and_then(|e| e.attribute(attribute))
            .map_or(ArrowSize::Medium, ArrowSize::from_drawingml)
    };
    let (mut head_size, mut tail_size) = ((size("headEnd", "w"), size("headEnd", "len")), (size("tailEnd", "w"), size("tailEnd", "len")));
    if on("flipH") {
        std::mem::swap(&mut head, &mut tail);
        std::mem::swap(&mut head_size, &mut tail_size);
    }
    Ok(Shape {
        id,
        anchor: paragraph,
        kind,
        position: position(anchor)?,
        width_twips,
        height_twips,
        fill,
        stroke,
        stroke_twips,
        flip: kind == ShapeKind::Line && on("flipV") != on("flipH"),
        paragraphs: text.map(&mut paragraphs).transpose()?.unwrap_or_default(),
        gradient: gradient.map(|(_, g)| g),
        dash: if stroke.is_some() { dash } else { LineDash::Solid },
        head,
        tail,
        head_width: head_size.0,
        head_length: head_size.1,
        tail_width: tail_size.0,
        tail_length: tail_size.1,
        pattern,
        warp,
    })
}

/// The opening of a `wp:anchor` (position, size and wrapping) up to its `a:graphic`.
fn anchor_head(anchor: &Anchor, width: u32, height: u32, id: u64) -> String {
    let horizontal = match anchor.x_from {
        AnchorFrom::Paragraph => "column",
        AnchorFrom::Margin => "margin",
        AnchorFrom::Page => "page",
    };
    let vertical = match anchor.y_from {
        AnchorFrom::Paragraph => "paragraph",
        AnchorFrom::Margin => "margin",
        AnchorFrom::Page => "page",
    };
    let wrap = match anchor.wrap {
        Wrap::TopBottom => "<wp:wrapTopAndBottom/>",
        Wrap::Square => "<wp:wrapSquare wrapText=\"bothSides\"/>",
        Wrap::InFront | Wrap::Behind => "<wp:wrapNone/>",
    };
    let behind = u8::from(anchor.wrap == Wrap::Behind);
    let (cx, cy) = (u64::from(width) * 635, u64::from(height) * 635);
    format!(
        "<wp:anchor distT=\"0\" distB=\"0\" distL=\"114300\" distR=\"114300\" simplePos=\"0\" relativeHeight=\"{}\" behindDoc=\"{behind}\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\"><wp:simplePos x=\"0\" y=\"0\"/><wp:positionH relativeFrom=\"{horizontal}\"><wp:posOffset>{}</wp:posOffset></wp:positionH><wp:positionV relativeFrom=\"{vertical}\"><wp:posOffset>{}</wp:posOffset></wp:positionV><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>{wrap}<wp:docPr id=\"{id}\" name=\"DOC42 Drawing {id}\"/><wp:cNvGraphicFramePr/>",
        251_658_240 + (id % 1_000_000),
        i64::from(anchor.x_twips) * 635,
        i64::from(anchor.y_twips) * 635,
    )
}
/// A run holding a floating picture.
pub(super) fn picture_run(image: &Image, slot: u64, anchor: &Anchor, crop: Option<&Crop>) -> Result<String, Error> {
    Ok(format!(
        "<w:r><w:drawing>{}{}</wp:anchor></w:drawing></w:r>",
        anchor_head(anchor, image.width_twips, image.height_twips, image.id),
        images::graphic(image, slot, crop)?
    ))
}
fn hex(color: u32) -> String {
    format!("{:06X}", color & 0xFF_FFFF)
}
/// A run holding a drawn shape; `paragraph` writes the paragraphs of a text box.
pub(super) fn shape_run(shape: &Shape, mut paragraph: impl FnMut(&mut String, &Paragraph) -> Result<(), Error>) -> Result<String, Error> {
    let geometry = match shape.kind {
        ShapeKind::Rectangle | ShapeKind::TextBox => "rect",
        ShapeKind::Ellipse => "ellipse",
        ShapeKind::Line => "line",
        preset => preset.drawingml_preset().unwrap_or("rect"),
    };
    let (cx, cy) = (u64::from(shape.width_twips) * 635, u64::from(shape.height_twips) * 635);
    let flip = if shape.flip { " flipV=\"1\"" } else { "" };
    let fill = match (shape.fill, shape.gradient) {
        _ if shape.kind == ShapeKind::Line => "<a:noFill/>".into(),
        (Some(_), None) if shape.pattern.is_some() => {
            let p = shape.pattern.unwrap_or_default();
            format!(
                "<a:pattFill prst=\"{}\"><a:fgClr><a:srgbClr val=\"{}\"/></a:fgClr><a:bgClr><a:srgbClr val=\"{}\"/></a:bgClr></a:pattFill>",
                super::super::fill::preset_name(&p.cells),
                hex(p.fore),
                hex(p.back)
            )
        }
        (Some(c), Some(g)) => format!(
            "<a:gradFill rotWithShape=\"1\"><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"{}\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"{}\"/></a:gs></a:gsLst><a:lin ang=\"{}\" scaled=\"0\"/></a:gradFill>",
            hex(c),
            hex(g.to),
            i64::from(g.angle).rem_euclid(360) * 60_000
        ),
        (Some(c), None) => format!("<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>", hex(c)),
        (None, _) => "<a:noFill/>".into(),
    };
    let line = match shape.stroke {
        Some(c) => {
            let dash = if shape.dash == LineDash::Solid { String::new() } else { format!("<a:prstDash val=\"{}\"/>", dash_preset(shape.dash)) };
            // A line starts at its left end; mirrored vertically (flip) it still does.
            let mut ends = String::new();
            if shape.kind == ShapeKind::Line {
                let ends_of = [("headEnd", shape.head, shape.head_width, shape.head_length), ("tailEnd", shape.tail, shape.tail_width, shape.tail_length)];
                for (name, a, w, len) in ends_of {
                    if a != Arrowhead::None {
                        let mut sizes = String::new();
                        if (w, len) != (ArrowSize::Medium, ArrowSize::Medium) {
                            sizes = format!(" w=\"{}\" len=\"{}\"", w.drawingml(), len.drawingml());
                        }
                        ends.push_str(&format!("<a:{name} type=\"{}\"{sizes}/>", arrowhead_type(a)));
                    }
                }
            }
            format!(
                "<a:ln w=\"{}\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>{dash}{ends}</a:ln>",
                u64::from(shape.stroke_twips) * 635,
                hex(c)
            )
        }
        None => "<a:ln><a:noFill/></a:ln>".into(),
    };
    let mut text = String::new();
    if !shape.paragraphs.is_empty() {
        text.push_str("<wps:txbx><w:txbxContent>");
        for p in &shape.paragraphs {
            paragraph(&mut text, p)?;
        }
        text.push_str("</w:txbxContent></wps:txbx>");
    }
    let box_kind = if shape.kind == ShapeKind::TextBox { " txBox=\"1\"" } else { "" };
    let body = match shape.warp {
        Some(w) => format!("<wps:bodyPr><a:prstTxWarp prst=\"{}\"><a:avLst/></a:prstTxWarp></wps:bodyPr>", w.drawingml()),
        None => "<wps:bodyPr/>".into(),
    };
    Ok(format!(
        "<w:r><w:drawing>{}<a:graphic><a:graphicData uri=\"{WPS}\"><wps:wsp><wps:cNvSpPr{box_kind}/><wps:spPr><a:xfrm{flip}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"{geometry}\"><a:avLst/></a:prstGeom>{fill}{line}</wps:spPr>{text}{body}</wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>",
        anchor_head(&shape.position, shape.width_twips, shape.height_twips, shape.id),
    ))
}

/// Whether word/settings.xml turns on `evenAndOddHeaders`.
pub(super) fn even_and_odd_headers(parts: &std::collections::BTreeMap<String, Vec<u8>>) -> Result<bool, Error> {
    let Some(bytes) = parts.get("word/settings.xml") else { return Ok(false) };
    let xml = std::str::from_utf8(bytes).map_err(bad)?;
    let doc = roxmltree::Document::parse(xml).map_err(bad)?;
    Ok(doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name((W, "evenAndOddHeaders")))
        .is_some_and(|n| !matches!(val(n, "val"), Some("0" | "false" | "off"))))
}
/// The settings that come before `evenAndOddHeaders` in word/settings.xml.
pub(super) const BEFORE_EVEN_AND_ODD: &[&str] = &[
    "writeProtection", "view", "zoom", "removePersonalInformation", "removeDateAndTime", "doNotDisplayPageBoundaries",
    "displayBackgroundShape", "printPostScriptOverText", "printFractionalCharacterWidth", "printFormsData",
    "embedTrueTypeFonts", "embedSystemFonts", "saveSubsetFonts", "saveFormsData", "mirrorMargins",
    "alignBordersAndEdges", "bordersDoNotSurroundHeader", "bordersDoNotSurroundFooter", "gutterAtTop",
    "hideSpellingErrors", "hideGrammaticalErrors", "activeWritingStyle", "proofState", "formsDesign",
    "attachedTemplate", "linkStyles", "stylePaneFormatFilter", "stylePaneSortMethod", "documentType", "mailMerge",
    "revisionView", "trackRevisions", "doNotTrackMoves", "doNotTrackFormatting", "documentProtection",
    "autoFormatOverride", "styleLockTheme", "styleLockQFSet", "defaultTabStop", "autoHyphenation",
    "consecutiveHyphenLimit", "hyphenationZone", "doNotHyphenateCaps", "showEnvelope", "summaryLength",
    "clickAndTypeStyle", "defaultTableStyle",
];
