//! Unequal columns, the rule between columns and page-number formats: Word, OpenDocument, RTF and the print layout.
use super::*;

/// One section with three unequal columns and a rule between them, numbered in lower-case roman numerals from 4,
/// with a footer that shows the page number.
fn sample() -> State {
    let text = "Columns of their own widths fill one after the other, and a rule runs between them. ".repeat(60);
    let mut s = RichDocument::decode(text.as_bytes(), Format::Text).unwrap().state().clone();
    let footer = Paragraph { id: s.next_id, style: ParagraphStyle::default(), runs: vec![Run { text: "Page ".into(), style: TextStyle::default(), link: None }] };
    s.fields.push(Field { id: s.next_id + 1, at: Position { paragraph: footer.id, offset: 5 }, kind: FieldKind::PageNumber });
    s.next_id += 2;
    let section = &mut s.sections[0];
    section.footer = vec![footer];
    section.page.columns = 3;
    section.page.column_gap = 360;
    section.page.column_widths_twips = vec![2000, 4000, 2000];
    section.page.column_gaps_twips = vec![300, 600];
    section.page.column_rule = true;
    section.page.page_number_format = PageNumberFormat::LowerRoman;
    s.layout.section_starts.insert(0, extras::SectionStart { page_number_start: Some(4), ..Default::default() });
    validate(&s).unwrap();
    s
}

fn columns(p: &PageSettings) -> (u8, Vec<u32>, Vec<u32>, bool, PageNumberFormat) {
    (p.columns, p.column_widths_twips.clone(), p.column_gaps_twips.clone(), p.column_rule, p.page_number_format)
}

#[test]
fn page_number_formats() {
    let f = |format: PageNumberFormat, n: usize| format.format(n);
    assert_eq!(f(PageNumberFormat::LowerRoman, 4), "iv");
    assert_eq!(f(PageNumberFormat::UpperRoman, 1994), "MCMXCIV");
    assert_eq!(f(PageNumberFormat::LowerLetter, 1), "a");
    assert_eq!(f(PageNumberFormat::UpperLetter, 28), "BB");
    assert_eq!(f(PageNumberFormat::Decimal, 12), "12");
    assert_eq!(f(PageNumberFormat::LowerRoman, 0), "0");
}

#[test]
fn unequal_columns_rules_and_number_formats_survive_word_opendocument_and_rtf() {
    let s = sample();
    let expected = columns(&s.sections[0].page);
    for format in [Format::Docx, Format::Odt, Format::Rtf] {
        let bytes = RichDocument::encode_snapshot(s.clone(), format).unwrap_or_else(|e| panic!("{format:?}: {e:?}"));
        let again = RichDocument::decode(&bytes, format).unwrap_or_else(|e| panic!("{format:?}: {e:?}")).state().clone();
        assert_eq!(columns(&again.sections[0].page), expected, "{format:?}");
        if format != Format::Odt {
            // OpenDocument's unequal columns have no gap of their own beside the gaps between them.
            assert_eq!(again.sections[0].page.column_gap, 360, "{format:?}");
        }
        // The first section's restart survives every format, OpenDocument included (its first paragraph names the
        // first master page with `style:page-number`).
        assert_eq!(again.layout.section_start(0).page_number_start, Some(4), "{format:?}");
    }
    // Equal columns with a rule and upper-case letters.
    let mut equal = s.clone();
    let page = &mut equal.sections[0].page;
    page.columns = 2;
    page.column_widths_twips.clear();
    page.column_gaps_twips.clear();
    page.page_number_format = PageNumberFormat::UpperLetter;
    let expected = columns(&equal.sections[0].page);
    for format in [Format::Docx, Format::Odt, Format::Rtf] {
        let bytes = RichDocument::encode_snapshot(equal.clone(), format).unwrap();
        let again = RichDocument::decode(&bytes, format).unwrap().state().clone();
        assert_eq!(columns(&again.sections[0].page), expected, "{format:?}");
    }
}

#[test]
fn opendocument_columns_of_their_own_widths_from_another_application() {
    // LibreOffice lists every column, also equal ones, with relative widths and indents.
    let page = |columns: &str| {
        format!(
            r#"<style:page-layout-properties xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" style:num-format="I"><style:columns fo:column-count="2">{columns}</style:columns></style:page-layout-properties>"#
        )
    };
    let read = |xml: String| {
        let wrapped = format!(r#"<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"><style:page-layout style:name="pm1">{xml}</style:page-layout></office:document-styles>"#);
        let doc = roxmltree::Document::parse(&wrapped).unwrap();
        odt::sections_page_of(&doc).unwrap()
    };
    let equal = read(page(r#"<style:column-sep style:width="0.5pt"/><style:column style:rel-width="4819*" fo:start-indent="0in" fo:end-indent="0.125in"/><style:column style:rel-width="4819*" fo:start-indent="0.125in" fo:end-indent="0in"/>"#));
    assert_eq!((equal.columns, equal.column_gap, equal.column_widths_twips.len(), equal.column_rule), (2, 360, 0, true));
    assert_eq!(equal.page_number_format, PageNumberFormat::UpperRoman);
    let unequal = read(page(r#"<style:column style:rel-width="3000*" fo:start-indent="0pt" fo:end-indent="9pt"/><style:column style:rel-width="6638*" fo:start-indent="9pt" fo:end-indent="0pt"/>"#));
    assert_eq!((unequal.column_widths_twips.clone(), unequal.column_gaps_twips.clone(), unequal.column_rule), (vec![2820, 6458], vec![360], false));
}

#[test]
fn print_layout_places_unequal_columns_with_rules_and_roman_page_numbers() {
    use pdf::layout::Item;
    let s = sample();
    let layout = pdf::state_layout(&s).unwrap();
    let page = &s.sections[0].page;
    let width = f64::from(page.width_twips - page.margin_left - page.margin_right) / 20.0;
    // 8000 twips of columns and 900 of gaps scaled to the text area.
    let scale = width / (8900.0 / 20.0);
    let starts = [0.0, (2000.0 + 300.0) / 20.0 * scale, (6000.0 + 900.0) / 20.0 * scale];
    let first = &layout.pages[0].items;
    let texts: Vec<(f64, f64, f64)> = first
        .iter()
        .filter_map(|i| match i {
            Item::Text { x, y, width, text, .. } if text.contains("Columns") || text.contains("rule") => Some((*x, *y, *width)),
            _ => None,
        })
        .collect();
    for (k, start) in starts.iter().enumerate() {
        let end = start + [2000.0, 4000.0, 2000.0][k] / 20.0 * scale;
        let inside: Vec<_> = texts.iter().filter(|(x, _, w)| *x >= start - 0.5 && x + w <= end + 0.5).collect();
        assert!(inside.len() > 3, "column {k} at {start}..{end}: {texts:?}");
        // The wide column's lines are wider than any line of a narrow one.
        if k == 1 {
            let reach = inside.iter().map(|t| t.0 + t.2 - start).fold(0.0, f64::max);
            assert!(reach > (2000.0 / 20.0) * scale + 1.0, "{reach}");
        }
    }
    assert!(!texts.iter().any(|(x, _, w)| starts.iter().zip([2000.0, 4000.0, 2000.0]).all(|(s, cw)| *x < s - 0.5 || x + w > s + cw / 20.0 * scale + 0.5)), "a line outside every column: {texts:?}");
    // A rule in the middle of each gap, as tall as the text in the columns.
    let rules: Vec<(f64, f64)> = first.iter().filter_map(|i| match i {
        Item::Fill { x, w, h, .. } if (*w - 0.5).abs() < 0.01 && *h > 100.0 => Some((*x, *h)),
        _ => None,
    }).collect();
    for gap_middle in [(2000.0 + 150.0) / 20.0 * scale, (6000.0 + 300.0 + 300.0) / 20.0 * scale] {
        assert!(rules.iter().any(|(x, _)| (x + 0.25 - gap_middle).abs() < 0.5), "{gap_middle}: {rules:?} {:?} {width}", s.sections[0].page);
    }
    // The footer shows the page number in roman numerals from iv.
    let footers: Vec<String> = layout.pages.iter().flat_map(|p| p.items.iter().filter_map(|i| match i {
        Item::Text { text, .. } if text.starts_with("Page") || text.trim() == "iv" || text.trim() == "v" => Some(text.clone()),
        _ => None,
    })).collect();
    let joined = footers.join("|");
    assert!(joined.contains("iv"), "{joined}");
    if layout.pages.len() > 1 {
        assert!(joined.contains('v') && !joined.contains('5'), "{joined}");
    }
    // Without the rule there are no rules.
    let mut plain = s.clone();
    plain.sections[0].page.column_rule = false;
    let layout = pdf::state_layout(&plain).unwrap();
    assert!(!layout.pages[0].items.iter().any(|i| matches!(i, Item::Fill { w, h, .. } if (*w - 0.5).abs() < 0.01 && *h > 100.0)));
}

/// The OpenDocument writer dropped the first section's page-number restart. It now goes on the first paragraph's
/// style together with the first master page, also when the first block is a table and when later sections follow,
/// and when the document keeps the package styles of an opened ODT file.
#[test]
fn opendocument_keeps_the_first_sections_page_number_restart() {
    let mut s = sample();
    let bytes = RichDocument::encode_snapshot(s.clone(), Format::Odt).unwrap();
    let content = String::from_utf8(read_zip_part(&bytes, "content.xml")).unwrap();
    assert!(content.contains("style:master-page-name=\"Standard\"") && content.contains("style:page-number=\"4\""), "{content}");
    let again = RichDocument::decode(&bytes, Format::Odt).unwrap();
    assert_eq!(again.state().layout.section_start(0).page_number_start, Some(4));
    // Saved again from the opened file (its package styles kept), the restart stays.
    let twice = RichDocument::decode(&again.encode(Format::Odt).unwrap(), Format::Odt).unwrap();
    assert_eq!(twice.state().layout.section_start(0).page_number_start, Some(4));
    // A table first, then a second section that restarts at 1.
    let table = Block::Table(Table {
        id: s.next_id,
        rows: vec![vec![Cell {
            paragraphs: vec![Paragraph { id: s.next_id + 1, style: ParagraphStyle::default(), runs: vec![Run { text: "Cell".into(), style: TextStyle::default(), link: None }] }],
            row_span: 1,
            col_span: 1,
            border: None,
            fill: None,
        }]],
        column_widths_twips: vec![],
    });
    s.next_id += 2;
    s.blocks.insert(0, table);
    s.blocks.push(Block::Paragraph(Paragraph { id: s.next_id, style: ParagraphStyle::default(), runs: vec![Run { text: "Second".into(), style: TextStyle::default(), link: None }] }));
    s.next_id += 1;
    s.sections.push(Section { start_block: s.blocks.len() - 1, page: PageSettings::default(), header: vec![], footer: vec![] });
    s.layout.section_starts.insert(1, extras::SectionStart { page_number_start: Some(1), ..Default::default() });
    validate(&s).unwrap();
    let again = RichDocument::decode(&RichDocument::encode_snapshot(s, Format::Odt).unwrap(), Format::Odt).unwrap();
    let st = again.state();
    assert_eq!(st.sections.len(), 2);
    assert!(matches!(st.blocks[0], Block::Table(_)));
    assert_eq!(st.layout.section_start(0).page_number_start, Some(4));
    assert_eq!(st.layout.section_start(1).page_number_start, Some(1));
}

fn read_zip_part(bytes: &[u8], name: &str) -> Vec<u8> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = Vec::new();
    z.by_name(name).unwrap().read_to_end(&mut out).unwrap();
    out
}

/// A paragraph that keep-with-next moved from a wide column into a narrower one kept the lines laid out for the wide
/// column and ran past the narrow one. It is laid out again at the narrow column's width.
#[test]
fn keep_with_next_into_a_narrower_column_lays_the_paragraph_out_again() {
    use pdf::layout::Item;
    let para = |id: u64, text: &str, keep: bool| {
        Block::Paragraph(Paragraph {
            id,
            style: ParagraphStyle { keep_with_next: keep, ..Default::default() },
            runs: vec![Run { text: text.into(), style: TextStyle::default(), link: None }],
        })
    };
    let mut found = false;
    for fillers in 20..120u64 {
        let mut s = State::default();
        s.blocks = (0..fillers).map(|i| para(i + 1, "Filler", false)).collect();
        s.blocks.push(para(fillers + 1, &"kept ".repeat(60), true));
        s.blocks.push(para(fillers + 2, "Next", false));
        s.next_id = fillers + 3;
        let page = &mut s.sections[0].page;
        page.columns = 2;
        page.column_widths_twips = vec![6000, 2000];
        page.column_gaps_twips = vec![300];
        validate(&s).unwrap();
        let boxes = pdf::layout::column_boxes(&s.sections[0].page);
        let layout = pdf::state_layout(&s).unwrap();
        let kept: Vec<(f64, f64)> = layout.pages[0]
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text { x, width, text, .. } if text.contains("kept") => Some((*x, *width)),
                _ => None,
            })
            .collect();
        // Items are placed in text-area coordinates.
        let (start, width) = boxes[1];
        if kept.is_empty() || kept[0].0 < start - 0.5 {
            continue; // Still in the wide column (or on a later page).
        }
        found = true;
        assert!(kept.len() > 5, "{kept:?}");
        for (x, w) in &kept {
            assert!(*x >= start - 0.5 && x + w <= start + width + 0.5, "a line outside the narrow column {start}+{width}: {kept:?}");
        }
        break;
    }
    assert!(found, "no filler count moved the kept paragraph into the narrow column");
}

/// Field-level number formats in RTF and Word (`PAGE \* Arabic` in a roman section, `NUMPAGES \* roman`, Word's
/// own control words inside the instruction) are read, printed in their format and written back.
#[test]
fn field_number_formats_in_rtf_and_word() {
    use pdf::layout::Item;
    let body = "Text of the page. ".repeat(400);
    let rtf = format!(
        r"{{\rtf1\ansi\deff0{{\fonttbl{{\f0 Arial;}}}}\sectd\pgnlcrm\pgnrestart\pgnstarts4{{\header \pard Head {{\field{{\*\fldinst {{\rtlch\fcs1 \af0 NUMPAGES \\* roman }}}}{{\fldrslt ii}}}}\par}}{{\footer \pard Foot {{\field{{\*\fldinst PAGE \\* Arabic \\* MERGEFORMAT}}{{\fldrslt 4}}}} and {{\field{{\*\fldinst PAGE}}{{\fldrslt iv}}}}\par}}\pard {body}\par}}"
    );
    let doc = RichDocument::decode(rtf.as_bytes(), Format::Rtf).unwrap();
    let s = doc.state();
    assert_eq!(s.sections[0].page.page_number_format, PageNumberFormat::LowerRoman);
    let formats: Vec<_> = s.fields.iter().map(|f| (f.kind.clone(), s.layout.field_formats.get(&f.id).copied())).collect();
    assert!(formats.contains(&(FieldKind::PageCount, Some(PageNumberFormat::LowerRoman))), "{formats:?}");
    assert!(formats.contains(&(FieldKind::PageNumber, Some(PageNumberFormat::Decimal))), "{formats:?}");
    assert!(formats.contains(&(FieldKind::PageNumber, None)), "{formats:?}");
    let shown = |s: &State| {
        let layout = pdf::state_layout(s).unwrap();
        let count = layout.pages.len();
        let words: Vec<String> = layout.pages[0]
            .items
            .iter()
            .filter_map(|i| if let Item::Text { text, .. } = i { Some(text.clone()) } else { None })
            .collect();
        (count, words.join(" ").split_whitespace().collect::<Vec<_>>().join(" "))
    };
    let check = |s: &State, label: &str| {
        let (count, text) = shown(s);
        assert!(count >= 2, "{label}");
        // The first page is iv: the Arabic field shows 4, the plain one iv; the page count is in roman numerals.
        assert!(text.contains("Foot 4 and iv"), "{label}: {text}");
        assert!(text.contains(&format!("Head {}", PageNumberFormat::LowerRoman.format(count))), "{label}: {text}");
    };
    check(s, "RTF");
    for format in [Format::Docx, Format::Rtf, Format::Odt] {
        let bytes = doc.encode(format).unwrap();
        let again = RichDocument::decode(&bytes, format).unwrap();
        check(again.state(), &format!("{format:?}"));
    }
    // Word writes the switch in the instruction.
    let docx = doc.encode(Format::Docx).unwrap();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&docx)).unwrap();
    let mut all = String::new();
    for k in 0..z.len() {
        use std::io::Read;
        let mut f = z.by_index(k).unwrap();
        if f.name().ends_with(".xml") {
            f.read_to_string(&mut all).unwrap();
        }
    }
    assert!(all.contains(r"PAGE \* Arabic \* MERGEFORMAT") && all.contains(r"NUMPAGES \* roman \* MERGEFORMAT"), "{all}");
}
