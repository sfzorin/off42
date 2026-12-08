//! Header/footer parts and their standard WordprocessingML relationships.
use super::*;
use std::collections::BTreeMap;
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
fn append(xml: &mut String, text: &str) -> Result<(), Error> {
    let i = xml
        .rfind("</")
        .ok_or_else(|| bad("invalid DOCX package XML"))?;
    xml.insert_str(i, text);
    Ok(())
}
pub(super) fn write(
    parts: &mut BTreeMap<String, Vec<u8>>,
    section: &Section,
    variants: Option<&super::super::HeaderVariants>,
    fields: &[Field],
    previous: [bool; 6],
) -> Result<String, Error> {
    let none = Vec::new();
    fn variant(p: Option<&Option<Vec<Paragraph>>>) -> Option<&Vec<Paragraph>> {
        p.and_then(|v| v.as_ref())
    }
    // A first-page header that is empty (titlePg without one) is written as an empty part, so the first page
    // shows no header rather than the default one.
    let title = variants.is_some_and(|v| v.title_page);
    let first_header = variant(variants.map(|v| &v.first_header)).or(title.then_some(&none));
    let first_footer = variant(variants.map(|v| &v.first_footer)).or(title.then_some(&none));
    // A slot the previous section has is written even when empty, so that Word does not carry it over.
    let list: Vec<(&str, &str, &Vec<Paragraph>, bool)> = [
        ("header", "default", Some(&section.header), false),
        ("footer", "default", Some(&section.footer), false),
        ("header", "first", first_header, true),
        ("footer", "first", first_footer, true),
        ("header", "even", variant(variants.map(|v| &v.even_header)), true),
        ("footer", "even", variant(variants.map(|v| &v.even_footer)), true),
    ]
    .into_iter()
    .zip(previous)
    .filter_map(|((kind, type_, paras, keep_empty), inherited)| {
        let paras = paras.or(inherited.then_some(&none));
        paras.filter(|p| keep_empty || inherited || !p.is_empty()).map(|p| (kind, type_, p, keep_empty))
    })
    .collect();
    if list.is_empty() {
        return Ok(String::new());
    }
    let mut ct=String::from_utf8(parts.get("[Content_Types].xml").cloned().unwrap_or_else(||b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>".to_vec())).map_err(bad)?;
    let mut rels=String::from_utf8(parts.get("word/_rels/document.xml.rels").cloned().unwrap_or_else(||b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>".to_vec())).map_err(bad)?;
    let mut refs = String::new();
    for (kind, type_, paras, _) in list {
        let mut n = 0u64;
        let (name, rid) = loop {
            let file = format!("word/{kind}DOC42{n}.xml");
            let rid = format!("rIdDOC42{kind}{n}");
            if !parts.contains_key(&file) && !rels.contains(&format!("Id=\"{rid}\"")) {
                break (file, rid);
            }
            n = n.checked_add(1).ok_or(Error::Limit)?
        };
        let root = if kind == "header" { "hdr" } else { "ftr" };
        let mut xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:{root} xmlns:w=\"{W}\" xmlns:r=\"{R}\">"
        );
        for p in paras {
            write_paragraph(&mut xml, p, fields, &[], &[], &[])?;
        }
        if paras.is_empty() {
            xml.push_str("<w:p/>");
        }
        xml.push_str(&format!("</w:{root}>"));
        parts.insert(name.clone(), xml.into_bytes());
        append(
            &mut rels,
            &format!(
                "<Relationship Id=\"{rid}\" Type=\"{R}/{kind}\" Target=\"{}\"/>",
                name.trim_start_matches("word/")
            ),
        )?;
        append(&mut ct,&format!("<Override PartName=\"/{name}\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml\"/>"))?;
        refs.push_str(&format!(
            "<w:{kind}Reference w:type=\"{type_}\" r:id=\"{rid}\"/>"
        ));
    }
    parts.insert("word/_rels/document.xml.rels".into(), rels.into_bytes());
    parts.insert("[Content_Types].xml".into(), ct.into_bytes());
    Ok(refs)
}
pub(super) fn read(
    parts: &BTreeMap<String, Vec<u8>>,
    id: &str,
    footer: bool,
) -> Result<(String, Vec<u8>), Error> {
    let bytes = parts
        .get("word/_rels/document.xml.rels")
        .ok_or_else(|| bad("missing header relationships"))?;
    let text = std::str::from_utf8(bytes).map_err(bad)?;
    let rels = roxmltree::Document::parse(text).map_err(bad)?;
    let rel = rels
        .descendants()
        .find(|n| {
            n.is_element() && n.tag_name().name() == "Relationship" && n.attribute("Id") == Some(id)
        })
        .ok_or_else(|| bad("missing header relation"))?;
    let kind = if footer { "/footer" } else { "/header" };
    if !rel.attribute("Type").is_some_and(|t| t.ends_with(kind))
        || rel.attribute("TargetMode").is_some()
    {
        return Err(Error::Unsupported("DOCX header relation".into()));
    }
    let target = rel
        .attribute("Target")
        .ok_or_else(|| bad("missing header target"))?;
    if target.contains("..") || target.starts_with('/') || target.contains(':') {
        return Err(Error::Unsupported("DOCX header target".into()));
    }
    let bytes = parts
        .get(&format!("word/{target}"))
        .cloned()
        .ok_or_else(|| bad("missing header part"))?;
    Ok((format!("word/_rels/{target}.rels"), bytes))
}
