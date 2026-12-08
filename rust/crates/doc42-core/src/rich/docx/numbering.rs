//! The Word numbering relationship maps list instances to abstract level definitions.
use super::*;
use std::collections::{BTreeMap, HashMap};
#[derive(Default)]
pub(super) struct Numbering {
    items: HashMap<(u64, u8), bool>,
    abstracts: std::collections::HashSet<u64>,
    /// Number formats of each list instance (`w:num`): its abstract levels with the instance's level overrides.
    styles: BTreeMap<u64, ListStyle>,
}
/// Word's number formats that list styles carry (others are written as decimal).
const FORMATS: [&str; 8] = ["decimal", "decimalZero", "lowerLetter", "upperLetter", "lowerRoman", "upperRoman", "bullet", "none"];
/// The default format of a level of a numbered or bullet list.
fn default_level(level: u8, numbered: bool) -> ListLevel {
    if numbered {
        ListLevel { format: "decimal".into(), text: format!("%{}.", level + 1), start: 1 }
    } else {
        ListLevel { format: "bullet".into(), text: "•".into(), start: 1 }
    }
}
/// The number format of a `w:lvl` (missing parts take Word's defaults).
fn read_level(lvl: roxmltree::Node<'_, '_>, level: u8) -> ListLevel {
    let child = |name: &str| lvl.children().find(|n| n.has_tag_name((W, name))).and_then(|n| val(n, "val"));
    let format = child("numFmt").unwrap_or("decimal");
    let mut l = default_level(level, format != "bullet");
    l.format = format.into();
    if let Some(text) = child("lvlText") {
        l.text = text.into();
    }
    if let Some(start) = child("start").and_then(|v| v.trim().parse().ok()) {
        l.start = start;
    }
    l
}
impl Numbering {
    pub(super) fn read(parts: &BTreeMap<String, Vec<u8>>) -> Result<Self, Error> {
        let Some(bytes) = parts.get("word/numbering.xml") else {
            return Ok(Self::default());
        };
        let text = std::str::from_utf8(bytes).map_err(bad)?;
        let doc = roxmltree::Document::parse(text).map_err(bad)?;
        let mut abstracts: HashMap<u64, Vec<(u8, bool)>> = HashMap::new();
        let mut formats: HashMap<u64, BTreeMap<u8, ListLevel>> = HashMap::new();
        for a in doc
            .descendants()
            .filter(|n| n.has_tag_name((W, "abstractNum")))
        {
            let id = num(a, "abstractNumId", 0u64)?;
            let mut levels = Vec::new();
            let mut format = BTreeMap::new();
            for lvl in a.children().filter(|n| n.has_tag_name((W, "lvl"))) {
                let level = num(lvl, "ilvl", 0u8)?;
                let fmt = lvl
                    .children()
                    .find(|n| n.has_tag_name((W, "numFmt")))
                    .and_then(|n| val(n, "val"))
                    .unwrap_or("decimal");
                levels.push((level, fmt != "bullet"));
                if level < 9 {
                    format.insert(level, read_level(lvl, level));
                }
            }
            abstracts.insert(id, levels);
            formats.insert(id, format);
        }
        let mut result = Self::default();
        result.abstracts.extend(abstracts.keys().copied());
        for n in doc.descendants().filter(|n| n.has_tag_name((W, "num"))) {
            let id = num(n, "numId", 0u64)?;
            let abstract_id = n
                .children()
                .find(|x| x.has_tag_name((W, "abstractNumId")))
                .ok_or_else(|| bad("numbering missing abstract id"))?;
            let aid = num(abstract_id, "val", 0u64)?;
            let levels = abstracts
                .get(&aid)
                .ok_or_else(|| bad("missing abstract numbering"))?;
            for &(level, numbered) in levels {
                result.items.insert((id, level), numbered);
            }
            // Number formats with the instance's overrides: a whole level (w:lvl) or its first number
            // (w:startOverride). Unreadable overrides are left out rather than refusing the document.
            let mut style = formats.get(&aid).cloned().unwrap_or_default();
            let mut overridden = false;
            for o in n.children().filter(|c| c.has_tag_name((W, "lvlOverride"))) {
                let Some(level) = val(o, "ilvl").and_then(|v| v.trim().parse::<u8>().ok()).filter(|l| *l < 9) else { continue };
                if let Some(lvl) = o.children().find(|c| c.has_tag_name((W, "lvl"))) {
                    style.insert(level, read_level(lvl, level));
                    overridden = true;
                }
                if let Some(start) = o
                    .children()
                    .find(|c| c.has_tag_name((W, "startOverride")))
                    .and_then(|c| val(c, "val"))
                    .and_then(|v| v.trim().parse::<u32>().ok())
                {
                    style.entry(level).or_insert_with(|| default_level(level, true)).start = start;
                    overridden = true;
                }
            }
            if !style.is_empty() {
                // Instances of one abstract numbering count on together in Word; an instance with overrides starts
                // its own count (it restarts the list), so it gets a name of its own.
                let name = if overridden { format!("DOCX{aid}_{id}") } else { format!("DOCX{aid}") };
                result.styles.insert(id, ListStyle { name: Some(name), levels: style, restart: false });
            }
        }
        Ok(result)
    }
    pub(super) fn marker(&self, id: u64, level: u8) -> Result<ListMarker, Error> {
        let numbered = *self
            .items
            .get(&(id, level))
            .ok_or_else(|| Error::Unsupported(format!("missing DOCX list {id}:{level}")))?;
        Ok(ListMarker {
            id,
            level,
            numbered,
        })
    }
    /// Keep the number formats of the Word lists `s` uses in `s.layout.list_styles`, for saving in other formats.
    pub(super) fn fill_list_styles(&self, s: &mut State) {
        let used: std::collections::BTreeSet<u64> = paragraphs(s).filter_map(|p| p.style.list.as_ref().map(|l| l.id)).collect();
        for id in used {
            if let Some(style) = self.styles.get(&id) {
                s.layout.list_styles.insert(id, style.clone());
            }
        }
    }
}
/// Every paragraph of a document that can be a list item: the body, table cells, headers and footers, notes and
/// text boxes.
fn paragraphs(s: &State) -> impl Iterator<Item = &Paragraph> {
    super::super::ops::paragraphs(s)
        .chain(s.sections.iter().flat_map(|section| section.header.iter().chain(&section.footer)))
        .chain(s.layout.paragraphs())
        .chain(s.footnotes.iter().flat_map(|n| n.paragraphs.iter()))
}
fn add_before_end(xml: &mut String, addition: &str) -> Result<(), Error> {
    let i = xml
        .rfind("</")
        .ok_or_else(|| bad("invalid package relationship XML"))?;
    xml.insert_str(i, addition);
    Ok(())
}
/// The `w:lvl` of a list level.
fn level_xml(level: u8, l: &ListLevel) -> String {
    let format = if FORMATS.contains(&l.format.as_str()) { l.format.as_str() } else { "decimal" };
    // Bullets from the Symbol font's private-use range need that font; others show in the paragraph's font.
    let font = if format == "bullet" && l.text.chars().next().is_some_and(|c| ('\u{F000}'..='\u{F0FF}').contains(&c)) {
        "<w:rPr><w:rFonts w:ascii=\"Symbol\" w:hAnsi=\"Symbol\" w:hint=\"default\"/></w:rPr>"
    } else {
        ""
    };
    format!(
        "<w:lvl w:ilvl=\"{level}\"><w:start w:val=\"{}\"/><w:numFmt w:val=\"{format}\"/><w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr>{font}</w:lvl>",
        l.start,
        esc(&l.text),
        720 * (u32::from(level) + 1)
    )
}
/// Add `word/numbering.xml` entries for the lists of `s` it lacks, with their number formats from
/// `s.layout.list_styles` where given. Lists that continue an earlier one of the same style name (OpenDocument
/// nested and continued lists) share its abstract numbering, so Word counts them on together.
pub(super) fn add_parts(parts: &mut BTreeMap<String, Vec<u8>>, s: &State) -> Result<(), Error> {
    let mut lists = BTreeMap::<u64, BTreeMap<u8, bool>>::new();
    let mut order = Vec::new();
    for p in paragraphs(s) {
        if let Some(list) = &p.style.list {
            if list.id == 0 || list.id > u32::MAX as u64 || list.level > 8 {
                return Err(Error::Invalid("invalid DOCX list ID or level".into()));
            }
            if !lists.contains_key(&list.id) {
                order.push(list.id);
            }
            if lists
                .entry(list.id)
                .or_default()
                .insert(list.level, list.numbered)
                .is_some_and(|n| n != list.numbered)
            {
                return Err(Error::Unsupported(
                    "conflicting numbering for list level".into(),
                ));
            }
        }
    }
    if lists.is_empty() {
        return Ok(());
    }
    let existing = Numbering::read(parts)?;
    let had_numbering = parts.contains_key("word/numbering.xml");
    let mut missing = Vec::new();
    for id in order {
        let levels = lists.remove(&id).unwrap_or_default();
        if existing.items.keys().any(|(n, _)| *n == id) {
            for (level, numbered) in levels {
                if existing.items.get(&(id, level)) != Some(&numbered) {
                    return Err(Error::Unsupported("conflicting existing list level".into()));
                }
            }
        } else {
            missing.push((id, levels));
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    let mut next_abstract = existing
        .abstracts
        .iter()
        .copied()
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or(Error::Limit)?;
    let mut fragments = String::new();
    let mut nums = String::new();
    // The abstract numbering last written for a style name, with the kinds (numbered or bullet) of its levels.
    let mut by_name: HashMap<&str, (u64, [bool; 9])> = HashMap::new();
    for (id, levels) in missing {
        let style = s.layout.list_styles.get(&id);
        let joined = style.filter(|st| !st.restart).and_then(|st| st.name.as_deref()).and_then(|name| by_name.get(name)).filter(|(_, kinds)| levels.iter().all(|(l, n)| kinds[usize::from(*l)] == *n)).map(|(a, _)| *a);
        let abstract_id = match joined {
            Some(a) => a,
            None => {
                let abstract_id = next_abstract;
                next_abstract = next_abstract.checked_add(1).ok_or(Error::Limit)?;
                fragments.push_str(&format!("<w:abstractNum w:abstractNumId=\"{abstract_id}\"><w:multiLevelType w:val=\"multilevel\"/>"));
                let fallback = levels.values().next().copied().unwrap_or(true);
                let mut kinds = [true; 9];
                for level in 0..9u8 {
                    let given = style.and_then(|st| st.levels.get(&level));
                    let l = match (levels.get(&level), given) {
                        // A level the list uses keeps its kind; a format of the other kind is not used.
                        (Some(&numbered), Some(g)) if (g.format != "bullet") == numbered => g.clone(),
                        (Some(&numbered), _) => default_level(level, numbered),
                        (None, Some(g)) => g.clone(),
                        (None, None) => default_level(level, fallback),
                    };
                    kinds[usize::from(level)] = l.format != "bullet";
                    fragments.push_str(&level_xml(level, &l));
                }
                fragments.push_str("</w:abstractNum>");
                if let Some(name) = style.and_then(|st| st.name.as_deref()) {
                    by_name.insert(name, (abstract_id, kinds));
                }
                abstract_id
            }
        };
        nums.push_str(&format!("<w:num w:numId=\"{id}\"><w:abstractNumId w:val=\"{abstract_id}\"/></w:num>"));
    }
    let mut xml = if let Some(bytes) = parts.get("word/numbering.xml") {
        String::from_utf8(bytes.clone()).map_err(bad)?
    } else {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:numbering xmlns:w=\"{W}\"></w:numbering>"
        )
    };
    // Every abstractNum comes before the first num (the schema's order).
    match ["<w:num ", "<w:num>"].iter().filter_map(|tag| xml.find(tag)).min() {
        Some(at) => xml.insert_str(at, &fragments),
        None => nums.insert_str(0, &fragments),
    }
    add_before_end(&mut xml, &nums)?;
    parts.insert("word/numbering.xml".into(), xml.into_bytes());
    if had_numbering {
        return Ok(());
    }
    let rel=parts.entry("word/_rels/document.xml.rels".into()).or_insert_with(||b"<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>".to_vec());
    let mut relxml = String::from_utf8(rel.clone()).map_err(bad)?;
    let relid = "rIdDOC42Numbering";
    if relxml.contains(relid) {
        return Err(bad("duplicate relationship"));
    }
    add_before_end(&mut relxml,&format!("<Relationship Id=\"{relid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>"))?;
    *rel = relxml.into_bytes();
    let ct = parts
        .get_mut("[Content_Types].xml")
        .ok_or_else(|| bad("missing content types"))?;
    let mut ctxml = String::from_utf8(ct.clone()).map_err(bad)?;
    add_before_end(&mut ctxml,"<Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/>")?;
    *ct = ctxml.into_bytes();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich::{pdf::flow_markers, Format, RichDocument};

    fn base() -> Paragraph {
        match &State::default().blocks[0] {
            Block::Paragraph(p) => p.clone(),
            _ => unreachable!(),
        }
    }
    /// A document of paragraphs: (paragraph id, list id or 0, level, numbered, text).
    fn document(items: &[(u64, u64, u8, bool, &str)]) -> State {
        let mut s = State::default();
        s.blocks = items
            .iter()
            .map(|&(id, list, level, numbered, text)| {
                let mut p = base();
                p.id = id;
                p.runs[0].text = text.into();
                p.style.list = (list != 0).then_some(ListMarker { id: list, level, numbered });
                Block::Paragraph(p)
            })
            .collect();
        s.next_id = 1000;
        s
    }
    fn level(format: &str, text: &str, start: u32) -> ListLevel {
        ListLevel { format: format.into(), text: text.into(), start }
    }
    fn convert(s: &State, format: Format) -> State {
        let bytes = RichDocument::export_snapshot(s.clone(), format).unwrap();
        RichDocument::decode(&bytes, format).unwrap().snapshot()
    }
    fn numbering_xml(s: &State) -> String {
        String::from_utf8(s.docx_parts["word/numbering.xml"].clone()).unwrap()
    }
    /// An OpenDocument-style outline: a list restarting at C with nested lists of the same style name, a second
    /// list of that name that continues it, and a bullet list with its own character.
    fn outline() -> State {
        let mut s = document(&[
            (100, 5, 0, true, "C"),
            (101, 5, 0, true, "D"),
            (102, 6, 1, true, "D i"),
            (103, 6, 1, true, "D ii"),
            (104, 5, 0, true, "E"),
            (105, 0, 0, false, "Between"),
            (106, 7, 0, true, "F"),
            (107, 8, 0, false, "Dash"),
            (108, 8, 1, false, "Square"),
        ]);
        let mut levels = BTreeMap::new();
        levels.insert(0, level("upperLetter", "%1)", 3));
        levels.insert(1, level("lowerRoman", "%1.%2)", 1));
        let named = |restart| ListStyle { name: Some("Outline".into()), levels: levels.clone(), restart };
        s.layout.list_styles.insert(5, named(true));
        s.layout.list_styles.insert(6, named(false));
        s.layout.list_styles.insert(7, named(false));
        let mut bullets = BTreeMap::new();
        bullets.insert(0, level("bullet", "–", 1));
        bullets.insert(1, level("bullet", "\u{F0B7}", 1));
        s.layout.list_styles.insert(8, ListStyle { name: None, levels: bullets, restart: false });
        s
    }
    // The print layout shows a Symbol-font bullet as a plain bullet.
    const OUTLINE: [&str; 8] = ["C)", "D)", "D.i)", "D.ii)", "E)", "F)", "–", "•"];

    #[test]
    fn list_formats_are_written_to_word_numbering() {
        let s = outline();
        assert_eq!(flow_markers(&s), OUTLINE);
        let docx = convert(&s, Format::Docx);
        let xml = numbering_xml(&docx);
        for part in [
            "<w:start w:val=\"3\"/><w:numFmt w:val=\"upperLetter\"/><w:lvlText w:val=\"%1)\"/>",
            "<w:numFmt w:val=\"lowerRoman\"/><w:lvlText w:val=\"%1.%2)\"/>",
            "<w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"–\"/>",
            "<w:lvlText w:val=\"\u{F0B7}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"1440\" w:hanging=\"360\"/></w:pPr><w:rPr><w:rFonts w:ascii=\"Symbol\"",
        ] {
            assert!(xml.contains(part), "{part} in {xml}");
        }
        // The nested and continuing lists share the outline's abstract numbering; the bullets have their own.
        assert_eq!(xml.matches("<w:abstractNum ").count(), 2, "{xml}");
        assert!(xml.find("<w:num ").unwrap() > xml.rfind("</w:abstractNum>").unwrap());
        assert_eq!(flow_markers(&docx), OUTLINE);
        // Reading keeps the formats for other formats; saving again leaves Word's numbering as it is.
        assert_eq!(docx.layout.list_styles[&5].levels[&1], level("lowerRoman", "%1.%2)", 1));
        let again = convert(&docx, Format::Docx);
        assert_eq!(numbering_xml(&again), xml);
        assert_eq!(again.layout.list_styles, docx.layout.list_styles);
    }

    #[test]
    fn odt_and_rtf_list_formats_reach_word() {
        let odt = convert(&outline(), Format::Odt);
        assert_eq!(flow_markers(&odt), OUTLINE);
        assert_eq!(flow_markers(&convert(&odt, Format::Docx)), OUTLINE);
        let rtf = convert(&outline(), Format::Rtf);
        assert_eq!(flow_markers(&rtf), OUTLINE);
        assert_eq!(flow_markers(&convert(&rtf, Format::Docx)), OUTLINE);
    }

    /// A Word numbering part with an instance that restarts the list at 5 and elements DOC42 does not use.
    const WORD_NUMBERING: &str = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">",
        "<w:abstractNum w:abstractNumId=\"3\"><w:nsid w:val=\"1A2B3C4D\"/><w:multiLevelType w:val=\"hybridMultilevel\"/><w:tmpl w:val=\"0409000F\"/>",
        "<w:lvl w:ilvl=\"0\" w:tplc=\"0409000F\"><w:start w:val=\"1\"/><w:numFmt w:val=\"upperRoman\"/><w:lvlText w:val=\"%1.\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"720\" w:hanging=\"360\"/></w:pPr></w:lvl>",
        "<w:lvl w:ilvl=\"1\"><w:start w:val=\"2\"/><w:numFmt w:val=\"lowerLetter\"/><w:lvlText w:val=\"(%2)\"/><w:lvlJc w:val=\"left\"/></w:lvl>",
        "<w:lvl w:ilvl=\"2\"><w:start w:val=\"1\"/><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"»\"/></w:lvl>",
        "</w:abstractNum>",
        "<w:num w:numId=\"7\"><w:abstractNumId w:val=\"3\"/></w:num>",
        "<w:num w:numId=\"9\"><w:abstractNumId w:val=\"3\"/><w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"5\"/></w:lvlOverride></w:num>",
        "<w:numIdMacAtCleanup w:val=\"2\"/></w:numbering>"
    );
    const WORD_MARKERS: [&str; 7] = ["I.", "(b)", "»", "II.", "(b)", "V.", "VI."];

    fn word_document() -> State {
        let s = document(&[
            (100, 7, 0, true, "One"),
            (101, 7, 1, true, "One b"),
            (102, 7, 2, false, "Arrow"),
            (103, 0, 0, false, "Between"),
            (104, 7, 0, true, "Two"),
            (105, 7, 1, true, "Two b"),
            (106, 9, 0, true, "Five"),
            (107, 9, 0, true, "Six"),
        ]);
        let mut docx = convert(&s, Format::Docx);
        docx.docx_parts.insert("word/numbering.xml".into(), WORD_NUMBERING.as_bytes().to_vec());
        convert(&docx, Format::Docx)
    }

    #[test]
    fn word_list_formats_are_read() {
        let docx = word_document();
        assert_eq!(numbering_xml(&docx), WORD_NUMBERING, "lists Word numbers are not rewritten");
        assert_eq!(flow_markers(&docx), WORD_MARKERS);
        let styles = &docx.layout.list_styles;
        assert_eq!(styles[&7].name.as_deref(), Some("DOCX3"));
        assert_eq!(styles[&7].levels[&1], level("lowerLetter", "(%2)", 2));
        assert_eq!(styles[&7].levels[&2], level("bullet", "»", 1));
        assert_eq!(styles[&9].levels[&0], level("upperRoman", "%1.", 5));
        assert_ne!(styles[&9].name, styles[&7].name, "a restarted instance counts on its own");
    }

    #[test]
    fn word_list_formats_reach_odt_and_rtf() {
        let docx = word_document();
        for format in [Format::Odt, Format::Rtf] {
            let other = convert(&docx, format);
            assert_eq!(flow_markers(&other), WORD_MARKERS, "{format:?}");
            // And back to Word.
            assert_eq!(flow_markers(&convert(&other, Format::Docx)), WORD_MARKERS, "{format:?} to DOCX");
        }
    }

    /// The list formats of the layout fixture ((c), (d), d.I., d.II.) survive saving it in each other format.
    #[test]
    fn fixture_list_formats_survive_conversion() {
        let fixtures: [(&[u8], Format); 3] = [
            (include_bytes!("../../../fixtures/layout-features.docx"), Format::Docx),
            (include_bytes!("../../../fixtures/layout-features.odt"), Format::Odt),
            (include_bytes!("../../../fixtures/layout-features.rtf"), Format::Rtf),
        ];
        let lists = |s: &State| -> Vec<String> { flow_markers(s).into_iter().filter(|m| m.contains('(') || m.contains('.')).collect() };
        for (bytes, source) in fixtures {
            let s = RichDocument::decode(bytes, source).unwrap().snapshot();
            assert_eq!(lists(&s), ["(c)", "(d)", "d.I.", "d.II."], "{source:?}");
            // Only the lists and their formats (the fixture's other layout features are not saved by every format).
            let mut s = State { blocks: s.blocks.into_iter().filter(|b| matches!(b, Block::Paragraph(p) if p.style.list.is_some())).collect(), layout: crate::rich::extras::LayoutExtras { list_styles: s.layout.list_styles, ..Default::default() }, next_id: s.next_id, ..State::default() };
            s.sections[0].start_block = 0;
            assert_eq!(lists(&s), ["(c)", "(d)", "d.I.", "d.II."], "{source:?} without its package");
            for target in [Format::Docx, Format::Odt, Format::Rtf] {
                assert_eq!(lists(&convert(&s, target)), ["(c)", "(d)", "d.I.", "d.II."], "{source:?} to {target:?}");
            }
        }
    }

    #[test]
    fn lists_outside_the_body_are_numbered() {
        let mut s = document(&[(100, 5, 0, true, "Body")]);
        let mut header = base();
        header.id = 200;
        header.style.list = Some(ListMarker { id: 11, level: 0, numbered: false });
        s.sections[0].header = vec![header];
        let docx = convert(&s, Format::Docx);
        assert_eq!(docx.sections[0].header[0].style.list, Some(ListMarker { id: 11, level: 0, numbered: false }));
        assert!(numbering_xml(&docx).contains("<w:num w:numId=\"11\">"));
    }
}
