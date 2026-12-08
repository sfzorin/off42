//! OOXML inline picture relationships and DrawingML geometry.
use super::*;
use std::collections::BTreeMap;
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
fn add_before_end(xml: &mut String, addition: &str) -> Result<(), Error> {
    let i = xml.rfind("</").ok_or_else(|| bad("invalid package XML"))?;
    xml.insert_str(i, addition);
    Ok(())
}
pub(super) fn extension(mime: &str) -> Result<&'static str, Error> {
    match mime {
        "image/png" => Ok("png"),
        "image/jpeg" => Ok("jpg"),
        // Metafiles read from Word 97 documents (rich/doc) are stored as Word stores them.
        "image/emf" => Ok("emf"),
        "image/wmf" => Ok("wmf"),
        _ => Err(Error::Unsupported(format!("DOCX picture type {mime}"))),
    }
}
/// The package content type of a picture part (OOXML names metafiles image/x-emf and image/x-wmf).
pub(super) fn content_type(mime: &str) -> &str {
    match mime {
        "image/emf" => "image/x-emf",
        "image/wmf" => "image/x-wmf",
        other => other,
    }
}
/// An Enhanced Metafile: an EMR_HEADER record whose signature is " EMF" at offset 40.
pub(super) fn is_emf(data: &[u8]) -> bool {
    data.len() >= 88 && data[..4] == [1, 0, 0, 0] && data.get(40..44) == Some(b" EMF")
}
/// A Windows Metafile with its placeable (Aldus) header.
pub(super) fn is_placeable_wmf(data: &[u8]) -> bool {
    data.len() >= 40 && data[..4] == [0xd7, 0xcd, 0xc6, 0x9a]
}
pub(super) fn paragraph(image: &Image, slot: u64, crop: Option<&super::super::Crop>) -> Result<String, Error> {
    let cx = u64::from(image.width_twips) * 635;
    let cy = u64::from(image.height_twips) * 635;
    let id = image.id;
    let alt = esc(&image.alt);
    Ok(format!("<w:p><w:r><w:drawing><wp:inline><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{id}\" name=\"DOC42 Picture {id}\" descr=\"{alt}\"/>{}</wp:inline></w:drawing></w:r></w:p>", graphic(image, slot, crop)?))
}
/// The `a:graphic` of a picture, with its crop.
pub(super) fn graphic(image: &Image, slot: u64, crop: Option<&super::super::Crop>) -> Result<String, Error> {
    let ext = extension(&image.mime)?;
    let cx = u64::from(image.width_twips) * 635;
    let cy = u64::from(image.height_twips) * 635;
    let id = image.id;
    let source = match crop.filter(|c| !c.is_empty()) {
        Some(c) => format!("<a:srcRect l=\"{}\" t=\"{}\" r=\"{}\" b=\"{}\"/>", c.left, c.top, c.right, c.bottom),
        None => String::new(),
    };
    Ok(format!("<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"0\" name=\"image{id}.{ext}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"rIdDOC42Image{slot}\"/>{source}<a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>"))
}
/// Model ids are assigned afresh when Word files reopen. An old relationship may still own
/// that number. Pick a free package name, or reuse the original relationship when its bytes match.
pub(super) fn media_slots(s: &State) -> Result<BTreeMap<u64, u64>, Error> {
    let mut slots = BTreeMap::new();
    let pictures: Vec<_> = s.blocks.iter().filter_map(|b| match b {
        Block::Image(i) => Some(i),
        _ => None,
    }).collect();
    let Some(mut spare) = pictures.iter().map(|i| i.id).max() else { return Ok(slots) };
    let raw = s.docx_parts.get("word/_rels/document.xml.rels").map(|bytes| std::str::from_utf8(bytes)).transpose().map_err(bad)?;
    let xml = raw.map(roxmltree::Document::parse).transpose().map_err(bad)?;
    let relationships: BTreeMap<_, _> = xml.iter().flat_map(|doc| doc.descendants())
        .filter(|n| n.is_element() && n.tag_name().name() == "Relationship")
        .filter_map(|n| n.attribute("Id").map(|id| (id, n))).collect();
    let image_relation = format!("{R}/image");
    for image in pictures {
        let ext = extension(&image.mime)?;
        let mut slot = image.id;
        loop {
            let rid = format!("rIdDOC42Image{slot}");
            let target = format!("media/imageDOC42{slot}.{ext}");
            let existing = s.docx_parts.get(&format!("word/{target}"));
            let available = match relationships.get(rid.as_str()) {
                None => existing.is_none(),
                Some(r) => r.attribute("TargetMode").is_none() && r.attribute("Type") == Some(image_relation.as_str())
                    && r.attribute("Target") == Some(target.as_str()) && existing == Some(&image.data),
            };
            if available { break; }
            spare = spare.checked_add(1).ok_or(Error::Limit)?;
            slot = spare;
        }
        slots.insert(image.id, slot);
    }
    Ok(slots)
}

pub(super) fn add_parts(
    parts: &mut BTreeMap<String, Vec<u8>>,
    blocks: &[Block],
    slots: &BTreeMap<u64, u64>,
) -> Result<(), Error> {
    let pictures: Vec<_> = blocks
        .iter()
        .filter_map(|b| {
            if let Block::Image(i) = b {
                Some(i)
            } else {
                None
            }
        })
        .collect();
    if pictures.is_empty() {
        return Ok(());
    }
    let mut rels=String::from_utf8(parts.get("word/_rels/document.xml.rels").cloned().unwrap_or_else(||b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>".to_vec())).map_err(bad)?;
    let mut ct = String::from_utf8(
        parts
            .get("[Content_Types].xml")
            .cloned()
            .ok_or_else(|| bad("missing content types"))?,
    )
    .map_err(bad)?;
    let mut added = std::collections::HashSet::new();
    for image in pictures {
        let ext = extension(&image.mime)?;
        let slot = slots[&image.id];
        let file = format!("word/media/imageDOC42{slot}.{ext}");
        if parts.contains_key(&file) { continue; } // media_slots verified the relationship and contents
        add_before_end(&mut rels,&format!("<Relationship Id=\"rIdDOC42Image{slot}\" Type=\"{R}/image\" Target=\"media/imageDOC42{slot}.{ext}\"/>"))?;
        parts.insert(file, image.data.clone());
        if added.insert(ext) && !ct.contains(&format!("Extension=\"{ext}\"")) {
            add_before_end(
                &mut ct,
                &format!(
                    "<Default Extension=\"{ext}\" ContentType=\"{}\"/>",
                    content_type(&image.mime)
                ),
            )?;
        }
    }
    parts.insert("word/_rels/document.xml.rels".into(), rels.into_bytes());
    parts.insert("[Content_Types].xml".into(), ct.into_bytes());
    Ok(())
}
pub(super) fn read(
    p: roxmltree::Node<'_, '_>,
    id: u64,
    parts: &BTreeMap<String, Vec<u8>>,
) -> Result<Image, Error> {
    if p.descendants().any(|n| n.has_tag_name((W, "t"))) {
        return Err(Error::Unsupported("inline picture mixed with text".into()));
    }
    let drawing = p
        .descendants()
        .find(|n| n.has_tag_name((W, "drawing")))
        .ok_or_else(|| bad("missing drawing"))?;
    let inline = drawing
        .children()
        .find(|n| n.has_tag_name((WP, "inline")))
        .ok_or_else(|| Error::Unsupported("floating DOCX picture".into()))?;
    read_container(inline, id, parts)
}
/// The picture of a `wp:inline` or `wp:anchor` drawing.
pub(super) fn read_container(
    inline: roxmltree::Node<'_, '_>,
    id: u64,
    parts: &BTreeMap<String, Vec<u8>>,
) -> Result<Image, Error> {
    read_container_in(inline, id, parts, "word/_rels/document.xml.rels")
}
/// The picture of a drawing in the part whose relationships are `rels` (a header, footer or note part).
pub(super) fn read_container_in(
    inline: roxmltree::Node<'_, '_>,
    id: u64,
    parts: &BTreeMap<String, Vec<u8>>,
    rels_path: &str,
) -> Result<Image, Error> {
    let extent = inline
        .children()
        .find(|n| n.has_tag_name((WP, "extent")))
        .ok_or_else(|| bad("picture extent"))?;
    let dimension = |name: &str| -> Result<u32, Error> {
        let v = extent
            .attribute(name)
            .ok_or_else(|| bad("picture extent"))?
            .parse::<u64>()
            .map_err(bad)?;
        u32::try_from((v + 317) / 635).map_err(|_| Error::Limit)
    };
    let blip = inline
        .descendants()
        .find(|n| n.has_tag_name((A, "blip")))
        .ok_or_else(|| bad("picture blip"))?;
    let rid = blip
        .attribute((R, "embed"))
        .ok_or_else(|| Error::Unsupported("linked DOCX picture".into()))?;
    let rels = parts
        .get(rels_path)
        .ok_or_else(|| bad("missing picture relationship"))?;
    let rels = std::str::from_utf8(rels).map_err(bad)?;
    let rels = roxmltree::Document::parse(rels).map_err(bad)?;
    let rel = rels
        .descendants()
        .find(|n| {
            n.is_element()
                && n.tag_name().name() == "Relationship"
                && n.attribute("Id") == Some(rid)
        })
        .ok_or_else(|| bad("missing picture relationship"))?;
    if rel.attribute("TargetMode").is_some() {
        return Err(Error::Unsupported("external image".into()));
    }
    let target = rel
        .attribute("Target")
        .ok_or_else(|| bad("picture target"))?;
    if !target.starts_with("media/") || target.contains("..") {
        return Err(Error::Unsupported("picture target".into()));
    }
    let path = format!("word/{target}");
    let data = parts
        .get(&path)
        .ok_or_else(|| bad("missing picture data"))?
        .clone();
    let mime = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
        "image/jpeg"
    } else if is_emf(&data) {
        "image/emf"
    } else if is_placeable_wmf(&data) {
        "image/wmf"
    } else {
        return Err(Error::Unsupported("picture encoding".into()));
    };
    let alt = inline
        .children()
        .find(|n| n.has_tag_name((WP, "docPr")))
        .and_then(|n| n.attribute("descr"))
        .unwrap_or("")
        .to_owned();
    Ok(Image {
        id,
        mime: mime.into(),
        data,
        width_twips: dimension("cx")?,
        height_twips: dimension("cy")?,
        alt,
    })
}
