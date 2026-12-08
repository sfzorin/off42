//! Pictures and shapes anchored to paragraphs outside the body text: table cells, headers, footers and notes.
//!
//! Reading: [`read_paragraph`](super::read_paragraph) hands the anchored runs of such a paragraph to [`capture`]
//! while a part is being read ([`Part`]); [`finish`] turns them into `LayoutExtras::shapes` and
//! `LayoutExtras::anchored_pictures` once the ids of the body are given out. Writing: [`prepare`] renders their runs,
//! which `write_paragraph` puts after the paragraph properties, and [`add_relationships`] gives each part that holds a
//! picture its relationship and the media file.
use super::super::extras::AnchoredPicture;
use super::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};

const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DRAWING_NAMESPACES: &str = concat!(
    " xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"",
    " xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"",
    " xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"",
    " xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\"",
    " xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\""
);

thread_local! {
    /// The relationships part of the part being read, while its paragraphs may hold anchored drawings.
    static PART: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Anchored runs read so far: paragraph id, relationships part, the runs (wrapped with their namespaces).
    static CAPTURED: RefCell<Vec<(u64, String, String)>> = const { RefCell::new(Vec::new()) };
    /// Rendered drawing runs by paragraph id, while a document is written.
    static RUNS: RefCell<BTreeMap<u64, String>> = const { RefCell::new(BTreeMap::new()) };
}

/// Lets the paragraphs read while it lives keep anchored drawings, whose pictures resolve through `rels`.
pub(super) struct Part(Option<String>);
impl Part {
    pub(super) fn new(rels: &str) -> Self {
        Part(PART.with(|p| p.replace(Some(rels.to_owned()))))
    }
}
impl Drop for Part {
    fn drop(&mut self) {
        let previous = self.0.take();
        PART.with(|p| *p.borrow_mut() = previous);
    }
}

/// Clears what a previous, failed read left.
pub(super) fn start_reading() {
    CAPTURED.with(|c| c.borrow_mut().clear());
    PART.with(|p| *p.borrow_mut() = None);
}

/// Keeps an anchored run of paragraph `paragraph`; false when the part being read cannot hold one.
pub(super) fn capture(r: roxmltree::Node<'_, '_>, paragraph: u64) -> bool {
    let Some(rels) = PART.with(|p| p.borrow().clone()) else {
        return false;
    };
    let mut wrapper = String::from("<DOC42Runs");
    for ns in r.namespaces() {
        match ns.name() {
            Some(name) => wrapper.push_str(&format!(" xmlns:{name}=\"{}\"", esc(ns.uri()))),
            None => wrapper.push_str(&format!(" xmlns=\"{}\"", esc(ns.uri()))),
        }
    }
    wrapper.push('>');
    wrapper.push_str(&r.document().input_text()[r.range()]);
    wrapper.push_str("</DOC42Runs>");
    CAPTURED.with(|c| c.borrow_mut().push((paragraph, rels, wrapper)));
    true
}

/// A paragraph copied with a new id (an inherited header) takes copies of its drawings.
pub(super) fn duplicate(from: u64, to: u64) {
    CAPTURED.with(|c| {
        let mut c = c.borrow_mut();
        let copies: Vec<_> = c.iter().filter(|e| e.0 == from).map(|e| (to, e.1.clone(), e.2.clone())).collect();
        c.extend(copies);
    });
}

fn paragraph_ids(s: &State) -> HashSet<u64> {
    let mut ids = HashSet::new();
    for b in &s.blocks {
        match b {
            Block::Paragraph(p) => {
                ids.insert(p.id);
            }
            Block::Table(t) => ids.extend(t.rows.iter().flatten().flat_map(|c| c.paragraphs.iter().map(|p| p.id))),
            _ => {}
        }
    }
    ids.extend(s.sections.iter().flat_map(|sec| sec.header.iter().chain(&sec.footer)).map(|p| p.id));
    ids.extend(s.footnotes.iter().flat_map(|n| &n.paragraphs).map(|p| p.id));
    ids.extend(s.layout.section_headers.values().flat_map(super::super::HeaderVariants::paragraphs).map(|p| p.id));
    ids
}

/// Turns the captured runs whose paragraphs the document kept into shapes and anchored pictures.
pub(super) fn finish(
    s: &mut State,
    styles: &styles::Styles,
    numbering: &numbering::Numbering,
    markers: &mut Vec<(u64, usize, FieldKind)>,
) -> Result<(), Error> {
    // Text boxes read here may hold drawings of their own: those are captured again and read in the next round.
    for _ in 0..16 {
        let captured = CAPTURED.with(|c| std::mem::take(&mut *c.borrow_mut()));
        if captured.is_empty() {
            return Ok(());
        }
        finish_round(s, styles, numbering, markers, captured)?;
    }
    Ok(())
}

fn finish_round(
    s: &mut State,
    styles: &styles::Styles,
    numbering: &numbering::Numbering,
    markers: &mut Vec<(u64, usize, FieldKind)>,
    captured: Vec<(u64, String, String)>,
) -> Result<(), Error> {
    let mut kept = paragraph_ids(s);
    kept.extend(s.layout.shapes.iter().flat_map(|shape| shape.paragraphs.iter().map(|p| p.id)));
    for (paragraph, rels, xml) in captured {
        if !kept.contains(&paragraph) {
            continue;
        }
        let _part = Part::new(&rels);
        let doc = roxmltree::Document::parse(&xml).map_err(bad)?;
        for anchor in layout::anchored(doc.root_element()) {
            let id = s.next_id;
            s.next_id = s.next_id.checked_add(1).ok_or(Error::Limit)?;
            if layout::is_picture(anchor) {
                let image = images::read_container_in(anchor, id, &s.docx_parts, &rels)?;
                let position = layout::position(anchor)?;
                s.layout.anchored_pictures.push(AnchoredPicture { anchor: paragraph, image, position, crop: layout::crop(anchor) });
            } else {
                let next_id = &mut s.next_id;
                let shape = layout::shape(anchor, id, paragraph, |content| {
                    allowed(content, &["p"])?;
                    let mut paragraphs = Vec::new();
                    for p in content.children().filter(|n| n.is_element()) {
                        let text_id = *next_id;
                        *next_id = next_id.checked_add(1).ok_or(Error::Limit)?;
                        let (mut comments, mut notes) = (Vec::new(), Vec::new());
                        paragraphs.push(read_paragraph(p, text_id, styles, numbering, markers, &mut comments, &mut notes)?);
                        if !comments.is_empty() || !notes.is_empty() {
                            return Err(Error::Unsupported("DOCX comments or notes in a text box".into()));
                        }
                    }
                    Ok(paragraphs)
                })?;
                s.layout.shapes.push(shape);
            }
        }
    }
    Ok(())
}

fn picture_relationship(id: u64) -> String {
    format!("rIdDOC42Anchor{id}")
}

/// The paragraphs of text boxes (and of shapes holding text), each with how deep it is nested: 1 in a text box
/// anchored outside text boxes, 2 in a text box anchored in such a paragraph, and so on.
fn text_box_depths(s: &State) -> BTreeMap<u64, usize> {
    let mut depth: BTreeMap<u64, usize> = BTreeMap::new();
    // Shapes anchored in text boxes may come before the text box itself: repeat until nothing changes.
    for _ in 0..=s.layout.shapes.len().min(64) {
        let mut changed = false;
        for shape in &s.layout.shapes {
            let d = depth.get(&shape.anchor).copied().unwrap_or(0) + 1;
            for p in &shape.paragraphs {
                if depth.get(&p.id).is_none_or(|old| *old < d) && d <= 64 {
                    depth.insert(p.id, d);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    depth
}

/// Renders the drawings anchored outside the body for `write_paragraph`; refuses anchors DOCX cannot hold. Drawings
/// anchored in a text box's paragraphs are rendered before the text box, so its paragraphs carry them.
pub(super) fn prepare(
    s: &State,
    paragraph: impl Fn(&mut String, &Paragraph) -> Result<(), Error>,
) -> Result<Writing, Error> {
    let top_level: HashSet<u64> =
        s.blocks.iter().filter_map(|b| if let Block::Paragraph(p) = b { Some(p.id) } else { None }).collect();
    let depths = text_box_depths(s);
    let mut nested: HashSet<u64> = paragraph_ids(s).difference(&top_level).copied().collect();
    nested.extend(depths.keys().copied());
    let depth = |anchor: u64| depths.get(&anchor).copied().unwrap_or(0);
    let mut order: Vec<(usize, bool, usize)> = s
        .layout
        .shapes
        .iter()
        .enumerate()
        .filter(|(_, shape)| !top_level.contains(&shape.anchor))
        .map(|(k, shape)| (depth(shape.anchor), true, k))
        .chain(s.layout.anchored_pictures.iter().enumerate().map(|(k, picture)| (depth(picture.anchor), false, k)))
        .collect();
    // Deepest first, in document order within a depth.
    order.sort_by_key(|(d, shape, k)| (std::cmp::Reverse(*d), !*shape, *k));
    RUNS.with(|r| r.borrow_mut().clear());
    let writing = Writing;
    for (_, is_shape, k) in order {
        let (anchor, run) = if is_shape {
            let shape = &s.layout.shapes[k];
            if !nested.contains(&shape.anchor) {
                return Err(Error::Unsupported("DOCX drawing anchored to a paragraph the document does not hold".into()));
            }
            (shape.anchor, layout::shape_run(shape, &paragraph)?)
        } else {
            let picture = &s.layout.anchored_pictures[k];
            if !nested.contains(&picture.anchor) {
                return Err(Error::Unsupported("DOCX drawing anchored to a paragraph the document does not hold".into()));
            }
            let crop = Some(&picture.crop).filter(|c| !c.is_empty());
            let run = layout::picture_run(&picture.image, 0, &picture.position, crop)?
                .replace("r:embed=\"rIdDOC42Image0\"", &format!("r:embed=\"{}\"", picture_relationship(picture.image.id)));
            (picture.anchor, run)
        };
        RUNS.with(|r| r.borrow_mut().entry(anchor).or_default().push_str(&with_namespaces(&run)));
    }
    Ok(writing)
}

fn with_namespaces(run: &str) -> String {
    run.replacen("<w:drawing>", &format!("<w:drawing{DRAWING_NAMESPACES}>"), 1)
}

/// Forgets the rendered drawings when the document is written (or writing fails).
pub(super) struct Writing;
impl Drop for Writing {
    fn drop(&mut self) {
        RUNS.with(|r| r.borrow_mut().clear());
    }
}

/// The drawing runs anchored to paragraph `id` outside the body.
pub(super) fn runs(id: u64) -> Option<String> {
    RUNS.with(|r| r.borrow().get(&id).cloned())
}

fn add_before_end(xml: &mut String, addition: &str) -> Result<(), Error> {
    let i = xml.rfind("</").ok_or_else(|| bad("invalid DOCX package XML"))?;
    xml.insert_str(i, addition);
    Ok(())
}

/// Gives every part that shows an anchored picture outside the body its relationship and adds the media files.
pub(super) fn add_relationships(parts: &mut BTreeMap<String, Vec<u8>>, s: &State) -> Result<(), Error> {
    if s.layout.anchored_pictures.is_empty() {
        return Ok(());
    }
    let xml_parts: Vec<String> = parts
        .keys()
        .filter(|k| k.starts_with("word/") && !k[5..].contains('/') && k.ends_with(".xml"))
        .cloned()
        .collect();
    let mut types = String::from_utf8(parts.get("[Content_Types].xml").cloned().ok_or_else(|| bad("missing content types"))?)
        .map_err(bad)?;
    for picture in &s.layout.anchored_pictures {
        let image = &picture.image;
        let ext = images::extension(&image.mime)?;
        let rid = picture_relationship(image.id);
        let target = format!("media/imageDOC42Anchor{}.{ext}", image.id);
        let needle = format!("r:embed=\"{rid}\"");
        let mut used = false;
        for part in &xml_parts {
            if !parts[part].windows(needle.len()).any(|w| w == needle.as_bytes()) {
                continue;
            }
            used = true;
            let rels_path = format!("word/_rels/{}.rels", &part[5..]);
            let mut rels = String::from_utf8(parts.get(&rels_path).cloned().unwrap_or_else(|| {
                b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>".to_vec()
            }))
            .map_err(bad)?;
            // A relationship of this id from an earlier save is replaced.
            if let Some(start) = rels.find(&format!("Id=\"{rid}\"")) {
                let open = rels[..start].rfind('<').ok_or_else(|| bad("DOCX relationships"))?;
                let close = rels[start..].find("/>").ok_or_else(|| bad("DOCX relationships"))? + start + 2;
                rels.replace_range(open..close, "");
            }
            add_before_end(&mut rels, &format!("<Relationship Id=\"{rid}\" Type=\"{R}/image\" Target=\"{target}\"/>"))?;
            parts.insert(rels_path, rels.into_bytes());
        }
        if used {
            parts.insert(format!("word/{target}"), image.data.clone());
            if !types.contains(&format!("Extension=\"{ext}\"")) {
                add_before_end(
                    &mut types,
                    &format!("<Default Extension=\"{ext}\" ContentType=\"{}\"/>", images::content_type(&image.mime)),
                )?;
            }
        }
    }
    parts.insert("[Content_Types].xml".into(), types.into_bytes());
    Ok(())
}
