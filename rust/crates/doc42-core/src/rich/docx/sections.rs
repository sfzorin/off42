//! Sections of a Word document: `w:sectPr` in the last paragraph of each section (and the body's own for the last
//! section) with the page size and orientation, margins, columns, how the section begins, page-number restarts and
//! the section's headers and footers. A section without a header or footer reference of a kind takes the previous
//! section's, as Word does; DOC42 keeps every section's own and writes each section's references in full.
use super::super::extras::{HeaderVariants, SectionBreakKind, SectionStart};
use super::*;

/// The `w:sectPr` of section `index`, writing its header and footer parts into `parts`.
pub(super) fn write(parts: &mut std::collections::BTreeMap<String, Vec<u8>>, s: &State, index: usize) -> Result<String, Error> {
    let section = &s.sections[index];
    let p = &section.page;
    if !(1..=12).contains(&p.columns) {
        return Err(Error::Unsupported("DOCX columns".into()));
    }
    let variants = s.layout.section_headers.get(&index);
    // A slot left out would take the previous section's header or footer in Word: write it empty instead.
    let previous = index.checked_sub(1).map(|k| {
        let empty = HeaderVariants::default();
        let v = s.layout.section_headers.get(&k).unwrap_or(&empty);
        let has = |o: &Option<Vec<Paragraph>>| o.as_ref().is_some_and(|p| !p.is_empty());
        [
            !s.sections[k].header.is_empty(),
            !s.sections[k].footer.is_empty(),
            has(&v.first_header) || v.title_page,
            has(&v.first_footer) || v.title_page,
            has(&v.even_header),
            has(&v.even_footer),
        ]
    });
    let refs = headers::write(parts, section, variants, &s.fields, previous.unwrap_or_default())?;
    let start = s.layout.section_start(index);
    let mut out = format!("<w:sectPr>{refs}");
    let kind = match start.kind {
        SectionBreakKind::NextPage => None,
        SectionBreakKind::Continuous => Some("continuous"),
        SectionBreakKind::EvenPage => Some("evenPage"),
        SectionBreakKind::OddPage => Some("oddPage"),
        SectionBreakKind::NextColumn => Some("nextColumn"),
    };
    if let Some(kind) = kind.filter(|_| index > 0) {
        out.push_str(&format!("<w:type w:val=\"{kind}\"/>"));
    }
    let orient = if p.width_twips > p.height_twips { " w:orient=\"landscape\"" } else { "" };
    out.push_str(&format!(
        "<w:pgSz w:w=\"{}\" w:h=\"{}\"{orient}/><w:pgMar w:left=\"{}\" w:right=\"{}\" w:top=\"{}\" w:bottom=\"{}\" w:header=\"{}\" w:footer=\"{}\" w:gutter=\"0\"/>",
        p.width_twips, p.height_twips, p.margin_left, p.margin_right, p.margin_top, p.margin_bottom,
        p.header_distance_twips, p.footer_distance_twips
    ));
    let format = match p.page_number_format {
        PageNumberFormat::Decimal => None,
        PageNumberFormat::LowerRoman => Some("lowerRoman"),
        PageNumberFormat::UpperRoman => Some("upperRoman"),
        PageNumberFormat::LowerLetter => Some("lowerLetter"),
        PageNumberFormat::UpperLetter => Some("upperLetter"),
    };
    if start.page_number_start.is_some() || format.is_some() {
        out.push_str("<w:pgNumType");
        if let Some(f) = format {
            out.push_str(&format!(" w:fmt=\"{f}\""));
        }
        if let Some(n) = start.page_number_start {
            out.push_str(&format!(" w:start=\"{n}\""));
        }
        out.push_str("/>");
    }
    let sep = if p.column_rule && p.columns > 1 { " w:sep=\"1\"" } else { "" };
    if p.columns > 1 && p.column_widths_twips.len() == usize::from(p.columns) {
        // Unequal columns: each column's width and the space after it.
        out.push_str(&format!("<w:cols w:num=\"{}\" w:space=\"{}\"{sep} w:equalWidth=\"0\">", p.columns, p.column_gap));
        for (k, w) in p.column_widths_twips.iter().enumerate() {
            match (k + 1 < p.column_widths_twips.len()).then(|| p.column_gaps_twips.get(k).copied().unwrap_or(p.column_gap)) {
                Some(space) => out.push_str(&format!("<w:col w:w=\"{w}\" w:space=\"{space}\"/>")),
                None => out.push_str(&format!("<w:col w:w=\"{w}\"/>")),
            }
        }
        out.push_str("</w:cols>");
    } else if p.columns > 1 {
        out.push_str(&format!("<w:cols w:num=\"{}\" w:space=\"{}\"{sep}/>", p.columns, p.column_gap));
    } else if p.docx_explicit_columns || p.column_gap != PageSettings::default().column_gap {
        out.push_str(&format!("<w:cols w:space=\"{}\"/>", p.column_gap));
    }
    if variants.is_some_and(|v| v.title_page) {
        out.push_str("<w:titlePg/>");
    }
    if let Some(pitch) = p.docx_inactive_grid_pitch {
        out.push_str(&format!("<w:docGrid w:linePitch=\"{pitch}\"/>"));
    }
    out.push_str("</w:sectPr>");
    Ok(out)
}

/// The header and footer slots of a section as read: default header and footer, first-page header and footer,
/// even-page header and footer. None: the section has no reference of that kind.
type Slots = [Option<Vec<Paragraph>>; 6];

/// Read the sections the body's `w:sectPr` elements describe: `ends` holds each one with the number of blocks
/// read when it ended (the last is the body's own).
pub(super) fn read_all(
    s: &mut State,
    ends: &[(roxmltree::Node<'_, '_>, usize)],
    styles: &styles::Styles,
    numbering: &numbering::Numbering,
    markers: &mut Vec<(u64, usize, FieldKind)>,
) -> Result<(), Error> {
    let mut sections: Vec<Section> = Vec::new();
    let mut variants: Vec<HeaderVariants> = Vec::new();
    let mut starts: Vec<SectionStart> = Vec::new();
    let mut inherited: [Vec<Paragraph>; 6] = Default::default();
    let mut begin = 0usize;
    for (k, (node, end)) in ends.iter().enumerate() {
        let (page, start, title_page, slots) = read_one(s, *node, styles, numbering, markers)?;
        // Slots without a reference take the previous section's (copies with their own ids and fields).
        let mut resolved: [Option<Vec<Paragraph>>; 6] = Default::default();
        for (i, slot) in slots.into_iter().enumerate() {
            match slot {
                Some(paras) => {
                    inherited[i] = paras.clone();
                    resolved[i] = Some(paras);
                }
                None if !inherited[i].is_empty() => resolved[i] = Some(copy(s, &inherited[i], markers)?),
                None => {}
            }
        }
        let last = k + 1 == ends.len();
        if *end <= begin && !(last && sections.is_empty()) {
            // A section without blocks of its own (Word writes none; DOC42 skips it).
            continue;
        }
        let [header, footer, mut first_header, mut first_footer, even_header, even_footer] = resolved;
        if !title_page {
            // Without a title page the first-page header and footer are not used.
            (first_header, first_footer) = (None, None);
        }
        sections.push(Section { start_block: begin, page, header: header.unwrap_or_default(), footer: footer.unwrap_or_default() });
        variants.push(HeaderVariants { title_page, first_header, first_footer, even_header, even_footer });
        starts.push(start);
        begin = *end;
    }
    if sections.is_empty() {
        return Ok(());
    }
    sections[0].start_block = 0;
    s.sections = sections;
    s.layout.section_headers.clear();
    s.layout.section_starts.clear();
    for (index, (v, start)) in variants.into_iter().zip(starts).enumerate() {
        if !v.is_empty() {
            s.layout.section_headers.insert(index, v);
        }
        let start = if index == 0 { SectionStart { kind: SectionBreakKind::NextPage, ..start } } else { start };
        if !start.is_default() {
            s.layout.section_starts.insert(index, start);
        }
    }
    Ok(())
}

/// Copies of header paragraphs with fresh ids, and their fields.
fn copy(s: &mut State, paras: &[Paragraph], markers: &mut Vec<(u64, usize, FieldKind)>) -> Result<Vec<Paragraph>, Error> {
    let mut out = Vec::with_capacity(paras.len());
    for p in paras {
        let id = s.next_id;
        s.next_id = s.next_id.checked_add(1).ok_or(Error::Limit)?;
        let fields: Vec<_> = markers.iter().filter(|m| m.0 == p.id).map(|m| (id, m.1, m.2.clone())).collect();
        markers.extend(fields);
        nested::duplicate(p.id, id);
        out.push(Paragraph { id, ..p.clone() });
    }
    Ok(out)
}

#[allow(clippy::type_complexity)]
fn read_one(
    s: &mut State,
    sec: roxmltree::Node<'_, '_>,
    styles: &styles::Styles,
    numbering: &numbering::Numbering,
    markers: &mut Vec<(u64, usize, FieldKind)>,
) -> Result<(PageSettings, SectionStart, bool, Slots), Error> {
    allowed(
        sec,
        &["pgSz", "pgMar", "cols", "docGrid", "headerReference", "footerReference", "titlePg", "type", "pgNumType"],
    )?;
    let mut p = PageSettings::default();
    let mut start = SectionStart::default();
    let mut title_page = false;
    for x in sec.children().filter(|n| n.is_element()) {
        match x.tag_name().name() {
            "pgSz" => {
                p.width_twips = num(x, "w", p.width_twips)?;
                p.height_twips = num(x, "h", p.height_twips)?;
                if !matches!(val(x, "orient"), None | Some("portrait" | "landscape")) {
                    return Err(Error::Unsupported("DOCX page orientation".into()));
                }
            }
            "pgMar" => {
                p.margin_left = num(x, "left", p.margin_left)?;
                p.margin_right = num(x, "right", p.margin_right)?;
                p.margin_top = num(x, "top", p.margin_top)?;
                p.margin_bottom = num(x, "bottom", p.margin_bottom)?;
                p.header_distance_twips = num(x, "header", p.header_distance_twips)?;
                p.footer_distance_twips = num(x, "footer", p.footer_distance_twips)?
            }
            "cols" => {
                allowed(x, &["col"])?;
                let unequal = matches!(val(x, "equalWidth"), Some("0" | "false" | "off"));
                let cols: Vec<_> = x.children().filter(|c| c.is_element()).collect();
                let n = if unequal { cols.len() as u32 } else { num(x, "num", 1u32)? };
                if !(1..=12).contains(&n) || (unequal && n < 2) || (!unequal && !cols.is_empty()) {
                    return Err(Error::Unsupported("DOCX columns".into()));
                }
                p.columns = n as u8;
                p.docx_explicit_columns = n == 1;
                p.column_gap = num(x, "space", p.column_gap)?;
                p.column_rule = n > 1 && matches!(val(x, "sep"), Some("1" | "true" | "on"));
                if unequal {
                    for (k, col) in cols.iter().enumerate() {
                        let w: u32 = num(*col, "w", 0)?;
                        if w == 0 {
                            return Err(Error::Unsupported("DOCX columns".into()));
                        }
                        p.column_widths_twips.push(w);
                        if k + 1 < cols.len() {
                            p.column_gaps_twips.push(num(*col, "space", p.column_gap)?);
                        }
                    }
                }
            }
            "docGrid" => {
                allowed(x, &[])?;
                if !matches!(val(x, "type"), None | Some("default")) {
                    return Err(Error::Unsupported("DOCX document grid".into()));
                }
                p.docx_inactive_grid_pitch = val(x, "linePitch").map(str::parse).transpose().map_err(bad)?;
            }
            "type" => {
                allowed(x, &[])?;
                start.kind = match val(x, "val") {
                    None | Some("nextPage") => SectionBreakKind::NextPage,
                    Some("continuous") => SectionBreakKind::Continuous,
                    Some("evenPage") => SectionBreakKind::EvenPage,
                    Some("oddPage") => SectionBreakKind::OddPage,
                    Some("nextColumn") => SectionBreakKind::NextColumn,
                    Some(_) => return Err(Error::Unsupported("DOCX section type".into())),
                };
            }
            "pgNumType" => {
                allowed(x, &[])?;
                if val(x, "chapStyle").is_some() {
                    return Err(Error::Unsupported("DOCX page number format".into()));
                }
                p.page_number_format = match val(x, "fmt") {
                    None | Some("decimal") => PageNumberFormat::Decimal,
                    Some("lowerRoman") => PageNumberFormat::LowerRoman,
                    Some("upperRoman") => PageNumberFormat::UpperRoman,
                    Some("lowerLetter") => PageNumberFormat::LowerLetter,
                    Some("upperLetter") => PageNumberFormat::UpperLetter,
                    Some(_) => return Err(Error::Unsupported("DOCX page number format".into())),
                };
                start.page_number_start = val(x, "start").map(str::parse).transpose().map_err(bad)?;
            }
            "titlePg" => {
                allowed(x, &[])?;
                title_page = !matches!(val(x, "val"), Some("0" | "false" | "off"));
            }
            _ => {}
        }
    }
    let mut slots: Slots = Default::default();
    for reference in sec
        .children()
        .filter(|n| n.has_tag_name((W, "headerReference")) || n.has_tag_name((W, "footerReference")))
    {
        let footer = reference.has_tag_name((W, "footerReference"));
        let slot = match val(reference, "type") {
            Some("default") => 0,
            Some("first") => 2,
            Some("even") => 4,
            _ => return Err(Error::Unsupported("DOCX alternate header/footer".into())),
        } + usize::from(footer);
        let rid = reference
            .attribute(("http://schemas.openxmlformats.org/officeDocument/2006/relationships", "id"))
            .ok_or_else(|| bad("missing header relation"))?;
        let (rels, bytes) = headers::read(&s.docx_parts, rid, footer)?;
        let _part = nested::Part::new(&rels);
        let text = std::str::from_utf8(&bytes).map_err(bad)?;
        let hdr = roxmltree::Document::parse(text).map_err(bad)?;
        let root = hdr.root_element();
        let name = if footer { "ftr" } else { "hdr" };
        if !root.has_tag_name((W, name)) {
            return Err(bad("invalid header/footer part"));
        }
        allowed(root, &["p"])?;
        let mut paras = Vec::new();
        for p in root.children().filter(|n| n.is_element()) {
            let id = s.next_id;
            s.next_id += 1;
            let mut header_comments = Vec::new();
            let mut header_notes = Vec::new();
            paras.push(read_paragraph(p, id, styles, numbering, markers, &mut header_comments, &mut header_notes)?);
            if !header_comments.is_empty() || !header_notes.is_empty() {
                return Err(Error::Unsupported("DOCX header comments or notes".into()));
            }
        }
        slots[slot] = Some(paras);
    }
    Ok((p, start, title_page, slots))
}

#[cfg(test)]
mod tests {
    use crate::rich::pdf::layout::Item;
    use crate::rich::{Block, Format, PageSettings, RichDocument, SectionBreakKind, SectionStart, State};

    const DOCX: &[u8] = include_bytes!("../../../fixtures/sections-orientation.docx");
    const DOC: &[u8] = include_bytes!("../../../fixtures/word97-sections.doc");

    fn text(paras: &[crate::rich::Paragraph]) -> String {
        paras.iter().map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("|")
    }

    /// What the sections of a document say: page size, margins and columns, the text of their first block, how they
    /// begin, their headers and footers (with the number of fields in them).
    pub(crate) fn summary(s: &State) -> Vec<String> {
        s.sections
            .iter()
            .enumerate()
            .map(|(k, sec)| {
                let p = &sec.page;
                let first = match &s.blocks[sec.start_block] {
                    Block::Paragraph(p) => text(std::slice::from_ref(p)),
                    other => format!("{other:?}").chars().take(20).collect(),
                };
                let v = s.layout.section_headers.get(&k).cloned().unwrap_or_default();
                let fields = |paras: &[crate::rich::Paragraph]| {
                    s.fields.iter().filter(|f| paras.iter().any(|p| p.id == f.at.paragraph)).count()
                };
                format!(
                    "{}x{} m{},{} c{} gap{} [{first}] {:?} h[{}] f[{}]({}) title{} first[{}] ",
                    p.width_twips,
                    p.height_twips,
                    p.margin_left,
                    p.margin_right,
                    p.columns,
                    if p.columns > 1 { p.column_gap } else { 0 },
                    s.layout.section_start(k),
                    text(&sec.header),
                    text(&sec.footer),
                    fields(&sec.footer),
                    v.title_page,
                    v.first_header.as_deref().map(text).unwrap_or_default(),
                )
            })
            .collect()
    }

    fn expected() -> Vec<String> {
        vec![
            "11906x16838 m1440,1440 c1 gap0 [Portrait section one.] SectionStart { kind: NextPage, page_number_start: None } h[Portrait header] f[Page ](1) titletrue first[Title page header] ".to_owned(),
            "16838x11906 m1080,1080 c2 gap567 [Landscape section two.] SectionStart { kind: NextPage, page_number_start: Some(1) } h[Landscape header] f[Page ](1) titlefalse first[] ".to_owned(),
            "11906x16838 m1440,1440 c1 gap0 [Portrait section three.] SectionStart { kind: OddPage, page_number_start: None } h[Landscape header] f[Page ](1) titlefalse first[] ".to_owned(),
        ]
    }

    fn reopen(s: &State, format: Format) -> State {
        let bytes = RichDocument::export_snapshot(s.clone(), format).unwrap_or_else(|e| panic!("{format:?}: {e:?}"));
        RichDocument::decode(&bytes, format).unwrap_or_else(|e| panic!("{format:?}: {e:?}")).state().clone()
    }

    #[test]
    fn word_sections_keep_orientation_columns_breaks_restarts_and_headers() {
        let s = RichDocument::decode(DOCX, Format::Docx).unwrap().state().clone();
        assert_eq!(summary(&s), expected());
        // Section 3 has no references of its own: its header and footer are copies with their own ids.
        assert_ne!(s.sections[2].header[0].id, s.sections[1].header[0].id);
        let again = reopen(&s, Format::Docx);
        assert_eq!(summary(&again), expected());
        assert_eq!(again.blocks.len(), s.blocks.len());
        // The written document holds a w:sectPr in the last paragraph of the first two sections.
        let bytes = RichDocument::export_snapshot(s.clone(), Format::Docx).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut xml).unwrap();
        assert_eq!(xml.matches("<w:sectPr>").count(), 3, "{xml}");
        assert!(xml.contains("w:orient=\"landscape\"") && xml.contains("<w:type w:val=\"oddPage\"/>"), "{xml}");
        assert!(xml.contains("<w:pgNumType w:start=\"1\"/>") && xml.contains("<w:cols w:num=\"2\" w:space=\"567\"/>"), "{xml}");
    }

    #[test]
    fn word_sections_convert_to_opendocument_and_rtf() {
        let s = RichDocument::decode(DOCX, Format::Docx).unwrap().state().clone();
        for format in [Format::Odt, Format::Rtf] {
            let other = reopen(&s, format);
            assert_eq!(summary(&other), expected(), "{format:?}");
            assert_eq!(summary(&reopen(&other, Format::Docx)), expected(), "{format:?} to DOCX");
            assert_eq!(summary(&reopen(&other, format)), expected(), "{format:?} again");
        }
    }

    #[test]
    fn word97_sections_convert_to_word() {
        let s = RichDocument::decode(DOC, Format::Doc).unwrap().state().clone();
        let pages: Vec<_> = s.sections.iter().map(|x| (x.page.width_twips, x.page.height_twips, x.page.columns)).collect();
        assert_eq!(pages, [(11906, 16838, 1), (16838, 11906, 2), (11906, 16838, 1)]);
        assert_eq!(s.layout.section_start(1), SectionStart { kind: SectionBreakKind::NextPage, page_number_start: Some(1) });
        assert_eq!(s.layout.section_start(2).kind, SectionBreakKind::OddPage);
        let docx = reopen(&s, Format::Docx);
        assert_eq!(summary(&docx), summary(&s));
        for format in [Format::Odt, Format::Rtf] {
            assert_eq!(summary(&reopen(&s, format)), summary(&s), "{format:?}");
        }
    }

    fn page_text(page: &crate::rich::pdf::layout::Page) -> String {
        let joined = page.items.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join(" ");
        joined.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn print_layout_gives_each_section_its_page_size_breaks_and_numbers() {
        let s = RichDocument::decode(DOCX, Format::Docx).unwrap().state().clone();
        let layout = crate::rich::pdf::state_layout(&s).unwrap();
        let sizes: Vec<_> = layout.pages.iter().map(|p| (p.page.width_twips, p.page.height_twips)).collect();
        // Portrait, landscape (numbered from 1 again), a blank page so that section 3 starts on an odd page.
        assert_eq!(sizes, [(11906, 16838), (16838, 11906), (11906, 16838), (11906, 16838)], "{sizes:?}");
        let texts: Vec<_> = layout.pages.iter().map(page_text).collect();
        // The title page has the first-page header and, with no first-page footer, no footer.
        assert!(texts[0].contains("Title page header") && !texts[0].contains("Page") && texts[0].contains("Portrait section one."), "{texts:?}");
        assert!(texts[1].contains("Landscape header") && texts[1].contains("Page 1") && texts[1].contains("Landscape section two."), "{texts:?}");
        assert!(!texts[2].contains("section") && texts[2].contains("Page 2"), "the blank page: {texts:?}");
        assert!(texts[3].contains("Portrait section three.") && texts[3].contains("Page 3"), "{texts:?}");
        // The PDF has the same page sizes.
        let pdf = crate::rich::pdf::state_pdf(&s, &Default::default()).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/MediaBox [0 0 841.9 595.3]") || text.contains("841.9"), "landscape page in the PDF");
    }

    #[test]
    fn continuous_and_column_sections_stay_on_the_page() {
        let mut s = RichDocument::decode(DOCX, Format::Docx).unwrap().state().clone();
        let portrait = s.sections[0].page.clone();
        s.sections[1].page = PageSettings { columns: 2, ..portrait.clone() };
        s.sections[2].page = portrait;
        s.layout.section_starts.insert(1, SectionStart { kind: SectionBreakKind::Continuous, page_number_start: None });
        s.layout.section_starts.insert(2, SectionStart { kind: SectionBreakKind::NextColumn, page_number_start: None });
        let layout = crate::rich::pdf::state_layout(&s).unwrap();
        assert_eq!(layout.pages.len(), 1, "{:?}", layout.pages.iter().map(page_text).collect::<Vec<_>>());
        let again = reopen(&s, Format::Docx);
        assert_eq!(summary(&again), summary(&s));
        assert_eq!(summary(&reopen(&s, Format::Rtf)), summary(&s), "RTF");
        // OpenDocument continues on the same page only with the same headers (a text:section): sections whose
        // headers differ get a master page of their own and so start a new page.
        let odt = reopen(&s, Format::Odt);
        assert_eq!(odt.layout.section_start(1).kind, SectionBreakKind::NextPage);
        assert_eq!(odt.layout.section_start(2).kind, SectionBreakKind::NextColumn);
        // With the first section's headers, both continue on the page in OpenDocument too.
        for k in 1..3 {
            let copy = |paras: &[crate::rich::Paragraph], s: &mut State| -> Vec<crate::rich::Paragraph> {
                paras
                    .iter()
                    .map(|p| {
                        let id = s.next_id;
                        s.next_id += 1;
                        let fields: Vec<_> = s.fields.iter().filter(|f| f.at.paragraph == p.id).cloned().collect();
                        for mut f in fields {
                            f.id = s.next_id;
                            s.next_id += 1;
                            f.at.paragraph = id;
                            s.fields.push(f);
                        }
                        crate::rich::Paragraph { id, ..p.clone() }
                    })
                    .collect()
            };
            let (header, footer) = (s.sections[0].header.clone(), s.sections[0].footer.clone());
            let first = s.layout.section_headers[&0].first_header.clone().unwrap();
            // Drop the fields of the headers being replaced, so no field refers to a removed paragraph.
            let old: Vec<u64> = s.sections[k].header.iter().chain(&s.sections[k].footer).map(|p| p.id).collect();
            s.fields.retain(|f| !old.contains(&f.at.paragraph));
            s.sections[k].header = copy(&header, &mut s);
            s.sections[k].footer = copy(&footer, &mut s);
            let first = Some(copy(&first, &mut s));
            s.layout.section_headers.insert(k, crate::rich::HeaderVariants { title_page: true, first_header: first, ..Default::default() });
        }
        let odt = reopen(&s, Format::Odt);
        assert_eq!(summary(&odt), summary(&s));
        assert_eq!(crate::rich::pdf::state_layout(&odt).unwrap().pages.len(), 1);
        assert_eq!(summary(&reopen(&odt, Format::Odt)), summary(&s), "ODT again");
    }
}
