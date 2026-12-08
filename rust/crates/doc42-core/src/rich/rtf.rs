use super::*;

thread_local! {
    /// Drawing groups by paragraph id for paragraphs outside the body flow (table cells, headers, footers), while a
    /// document is written.
    static NESTED_DRAWINGS: std::cell::RefCell<std::collections::HashMap<u64, String>> = Default::default();
    /// Footnotes and endnotes by the paragraph that holds their reference: offset and the note's RTF (`\footnote`
    /// group with its reference mark), while a document is written.
    static NOTES: std::cell::RefCell<std::collections::HashMap<u64, Vec<(usize, String)>>> = Default::default();
}

/// Export the explicitly supported RTF subset; reject data that would be lost.
pub(super) fn rtf_export(s: &State) -> Result<Vec<u8>, Error> {
    use std::fmt::Write;
    // Page fields with a number format of their own are written with their switch (`PAGE \\* roman`).
    let with_switches;
    let s = if s.layout.field_formats.is_empty() {
        s
    } else {
        with_switches = super::extras::unsettle_page_fields(s);
        &with_switches
    };
    if !s.docx_parts.is_empty()
        || !s.comments.is_empty()
        || !s.revisions.is_empty()
        || s.blocks
            .iter()
            .enumerate()
            .any(|(index, b)| match b {
                // A section break is written where a section begins after it (`\sect`).
                Block::SectionBreak => !s.sections.iter().any(|sec| sec.start_block == index + 1),
                _ => false,
            })
    {
        return Err(Error::Unsupported(
            "RTF export does not yet support tables, images, sections or annotations".into(),
        ));
    }
    let extras = &s.layout;
    if extras.section_headers.keys().any(|k| *k >= s.sections.len()) {
        return Err(Error::Unsupported("RTF section headers".into()));
    }
    let section_paragraphs: Vec<&Paragraph> = s
        .sections
        .iter()
        .flat_map(|sec| sec.header.iter().chain(&sec.footer))
        .chain(extras.section_headers.values().flat_map(|v| v.paragraphs()))
        .collect();
    let written: std::collections::HashSet<_> = s
        .blocks
        .iter()
        .flat_map(|b| match b {
            Block::Paragraph(p) => vec![p],
            Block::Table(t) => t.rows.iter().flat_map(|r| r.iter().flat_map(|c| c.paragraphs.iter())).collect(),
            _ => vec![],
        })
        .chain(section_paragraphs.iter().copied())
        .chain(s.footnotes.iter().flat_map(|n| n.paragraphs.iter()))
        .map(|p| p.id)
        .collect();
    // Notes are referenced from body paragraphs, table cells, headers and footers, and other notes' text (a note
    // written inside the note that references it, so a note cannot reference itself or a note that holds it).
    if s.footnotes.iter().any(|n| {
        n.paragraphs.is_empty()
            || !written.contains(&n.at.paragraph)
            || n.citation.as_deref().is_some_and(|c| c.is_empty() || c.chars().any(char::is_control))
    }) {
        return Err(Error::Unsupported("RTF note outside the body".into()));
    }
    let note_depths = note_depths(s).ok_or_else(|| Error::Unsupported("RTF note referenced from itself".into()))?;
    if s.fields.iter().any(|f| !written.contains(&f.at.paragraph) || rtf_field_instruction(&f.kind).is_none()) {
        return Err(Error::Unsupported("RTF fields other than page, date, time and document fields".into()));
    }
    let body_ids: std::collections::HashSet<_> =
        s.blocks.iter().filter_map(|b| if let Block::Paragraph(p) = b { Some(p.id) } else { None }).collect();
    // Drawings anchored in table cells, headers and footers go into their paragraphs (see `write_paragraph`).
    let mut nested_ids: std::collections::HashSet<u64> = written.difference(&body_ids).copied().collect();
    // Text box paragraphs hold drawings too: each with how deep it is nested, so inner drawings are written first.
    let mut box_depth: std::collections::HashMap<u64, usize> = Default::default();
    for _ in 0..=extras.shapes.len().min(64) {
        let mut changed = false;
        for shape in &extras.shapes {
            let d = box_depth.get(&shape.anchor).copied().unwrap_or(0) + 1;
            for p in &shape.paragraphs {
                if box_depth.get(&p.id).is_none_or(|old| *old < d) && d <= 64 {
                    box_depth.insert(p.id, d);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    nested_ids.extend(box_depth.keys().copied());
    if extras.shapes.iter().map(|x| x.anchor).chain(extras.anchored_pictures.iter().map(|x| x.anchor)).any(|a| !body_ids.contains(&a) && !nested_ids.contains(&a)) {
        return Err(Error::Unsupported("RTF drawing anchored to a paragraph the document does not hold".into()));
    }
    let mut fonts = Vec::<String>::new();
    let mut colors = Vec::<u32>::new();
    for p in s
        .blocks
        .iter()
        .flat_map(|b| match b {
            Block::Paragraph(p) => vec![p],
            Block::Table(t) => t
                .rows
                .iter()
                .flat_map(|r| r.iter().flat_map(|c| c.paragraphs.iter()))
                .collect(),
            _ => vec![],
        })
        .chain(section_paragraphs.iter().copied())
        .chain(s.footnotes.iter().flat_map(|n| n.paragraphs.iter()))
    {
        if p.style.source_style.is_some() || !p.style.odt_extra.is_empty() {
            return Err(Error::Unsupported("RTF named paragraph styles".into()));
        }
        for r in &p.runs {
            if r.style.source_style.is_some()
                || r.style.theme_color.is_some()
                || !super::extras::only_text_position(&r.style)
            {
                return Err(Error::Unsupported("RTF named character styles".into()));
            }
            if r.link.as_ref().is_some_and(|link| {
                link.is_empty()
                    || !link.is_ascii()
                    || link
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '\\' | '{' | '}' | '"'))
            }) {
                return Err(Error::Unsupported("RTF hyperlink target".into()));
            }
            for color in [r.style.color, r.style.highlight].into_iter().flatten() {
                if color > 0xffffff {
                    return Err(Error::Invalid("invalid color".into()));
                }
                if !colors.contains(&color) {
                    colors.push(color);
                }
            }
            if r.style.font.contains(';') || r.style.font.chars().any(char::is_control) {
                return Err(Error::Unsupported("RTF font name".into()));
            }
            if !fonts.contains(&r.style.font) {
                fonts.push(r.style.font.clone());
            }
        }
    }
    // Fonts and colours of text box text (written with its formatting inside the shapes).
    for r in extras.shapes.iter().flat_map(|shape| shape.paragraphs.iter()).flat_map(|p| p.runs.iter()) {
        if r.link.as_ref().is_some_and(|link| link.is_empty() || !link.is_ascii() || link.chars().any(|c| c.is_control() || matches!(c, '\\' | '{' | '}' | '"'))) {
            return Err(Error::Unsupported("RTF hyperlink target".into()));
        }
        for color in [r.style.color, r.style.highlight].into_iter().flatten() {
            if color > 0xffffff {
                return Err(Error::Invalid("invalid color".into()));
            }
            if !colors.contains(&color) {
                colors.push(color);
            }
        }
        if r.style.font.contains(';') || r.style.font.chars().any(char::is_control) {
            return Err(Error::Unsupported("RTF font name".into()));
        }
        if !fonts.contains(&r.style.font) {
            fonts.push(r.style.font.clone());
        }
    }
    for color in s
        .blocks
        .iter()
        .filter_map(|b| {
            if let Block::Table(t) = b {
                Some(t)
            } else {
                None
            }
        })
        .flat_map(|t| t.rows.iter().flatten().filter_map(|c| c.fill))
    {
        if color > 0xffffff {
            return Err(Error::Invalid("invalid cell color".into()));
        }
        if !colors.contains(&color) {
            colors.push(color);
        }
    }
    for border in s
        .blocks
        .iter()
        .filter_map(|b| {
            if let Block::Table(t) = b {
                Some(t)
            } else {
                None
            }
        })
        .flat_map(|t| t.rows.iter().flatten().filter_map(|c| c.border.as_ref()))
    {
        if border.color > 0xffffff || border.width_twips == 0 {
            return Err(Error::Invalid("invalid cell border".into()));
        }
        if !colors.contains(&border.color) {
            colors.push(border.color);
        }
    }
    let mut out = String::from("{\\rtf1\\ansi\\deff0\\uc1{\\fonttbl");
    for (i, font) in fonts.iter().enumerate() {
        write!(out, "{{\\f{i} ").unwrap();
        rtf_text(&mut out, font);
        out.push_str(";}");
    }
    out.push('}');
    {
        out.push_str("{\\colortbl;");
        for c in &colors {
            write!(
                out,
                "\\red{}\\green{}\\blue{};",
                (c >> 16) & 255,
                (c >> 8) & 255,
                c & 255
            )
            .unwrap();
        }
        out.push('}');
    }
    out.push_str(&super::rtf_lists::tables_with(&s.blocks, &extras.list_styles)?);
    let page = &s.sections[0].page;
    write!(
        out,
        "\\paperw{}\\paperh{}\\margl{}\\margr{}\\margt{}\\margb{}",
        page.width_twips, page.height_twips, page.margin_left, page.margin_right, page.margin_top, page.margin_bottom,
    )
    .unwrap();
    if extras.even_and_odd_headers {
        out.push_str("\\facingp");
    }
    let none = Vec::new();
    // Drawings anchored in table cells, headers and footers, which `write_paragraph` puts into their paragraphs.
    struct ClearDrawings;
    impl Drop for ClearDrawings {
        fn drop(&mut self) {
            NESTED_DRAWINGS.with(|n| n.borrow_mut().clear());
            NOTES.with(|n| n.borrow_mut().clear());
        }
    }
    NESTED_DRAWINGS.with(|n| n.borrow_mut().clear());
    NOTES.with(|n| n.borrow_mut().clear());
    let _clear_drawings = ClearDrawings;
    // Deepest first: a text box's paragraphs are written with the drawings anchored in them already rendered.
    let depth = |anchor: u64| box_depth.get(&anchor).copied().unwrap_or(0);
    let mut order: Vec<(usize, bool, usize)> = extras
        .shapes
        .iter()
        .enumerate()
        .filter(|(_, x)| nested_ids.contains(&x.anchor))
        .map(|(k, x)| (depth(x.anchor), true, k))
        .chain(extras.anchored_pictures.iter().enumerate().map(|(k, x)| (depth(x.anchor), false, k)))
        .collect();
    order.sort_by_key(|(d, shape, k)| (std::cmp::Reverse(*d), !*shape, *k));
    for (_, is_shape, k) in order {
        let (anchor, group) = if is_shape {
            let shape = &extras.shapes[k];
            (shape.anchor, super::rtf_shape::write_shape(shape, |out, p| write_paragraph(out, p, &fonts, &colors, false, &s.fields))?)
        } else {
            let picture = &extras.anchored_pictures[k];
            let crop = Some(&picture.crop).filter(|c| !c.is_empty());
            (picture.anchor, super::rtf_shape::write_picture(&picture.image, &picture.position, crop)?)
        };
        NESTED_DRAWINGS.with(|n| n.borrow_mut().entry(anchor).or_default().push_str(&group));
    }
    // Each note as `{\super\chftn}{\footnote{\super\chftn}…}` (`\ftnalt` for an endnote); a custom citation is the
    // mark in place of `\chftn`. Drawings anchored in the note's paragraphs are written inside them.
    // Notes inside notes are written first, so the note that references one writes it in its text.
    NOTES.with(|n| n.borrow_mut().clear());
    let mut order: Vec<usize> = (0..s.footnotes.len()).collect();
    order.sort_by_key(|k| std::cmp::Reverse(note_depths[*k]));
    for note in order.iter().map(|k| &s.footnotes[*k]) {
        let mark = match &note.citation {
            Some(c) => {
                let mut t = String::new();
                rtf_text(&mut t, c);
                t
            }
            None => "\\chftn".into(),
        };
        let mut group = format!("{{\\super {mark}}}{{\\footnote{}", if note.endnote { "\\ftnalt" } else { "" });
        for (k, p) in note.paragraphs.iter().enumerate() {
            let mut text = String::new();
            write_paragraph(&mut text, p, &fonts, &colors, false, &s.fields)?;
            if k == 0 {
                // The note's own mark starts its first paragraph, after the paragraph properties.
                let at = text.find(' ').map_or(0, |i| i + 1);
                text.insert_str(at, &format!("{{\\super {mark}}}"));
            }
            group.push_str(&text);
        }
        group.push('}');
        NOTES.with(|n| n.borrow_mut().entry(note.at.paragraph).or_default().push((note.at.offset, group)));
    }
    // Each section: `\sectd` with its page, columns, start and headers; `\sect` ends all but the last.
    let section_head = |out: &mut String, index: usize| -> Result<(), Error> {
        let section = &s.sections[index];
        let page = &section.page;
        if !(1..=12).contains(&page.columns) {
            return Err(Error::Unsupported("RTF columns".into()));
        }
        write!(
            out,
            "\\sectd\\pgwsxn{}\\pghsxn{}\\marglsxn{}\\margrsxn{}\\margtsxn{}\\margbsxn{}\\headery{}\\footery{}",
            page.width_twips,
            page.height_twips,
            page.margin_left,
            page.margin_right,
            page.margin_top,
            page.margin_bottom,
            page.header_distance_twips,
            page.footer_distance_twips
        )
        .unwrap();
        if page.width_twips > page.height_twips {
            out.push_str("\\lndscpsxn");
        }
        if page.columns > 1 {
            write!(out, "\\cols{}\\colsx{}", page.columns, page.column_gap).unwrap();
            if page.column_rule {
                out.push_str("\\linebetcol");
            }
            if page.column_widths_twips.len() == usize::from(page.columns) {
                for (k, w) in page.column_widths_twips.iter().enumerate() {
                    write!(out, "\\colno{}\\colw{w}", k + 1).unwrap();
                    if k + 1 < page.column_widths_twips.len() {
                        write!(out, "\\colsr{}", page.column_gaps_twips.get(k).copied().unwrap_or(page.column_gap)).unwrap();
                    }
                }
            }
        }
        out.push_str(match page.page_number_format {
            PageNumberFormat::Decimal => "",
            PageNumberFormat::LowerRoman => "\\pgnlcrm",
            PageNumberFormat::UpperRoman => "\\pgnucrm",
            PageNumberFormat::LowerLetter => "\\pgnlcltr",
            PageNumberFormat::UpperLetter => "\\pgnucltr",
        });
        let start = extras.section_start(index);
        if index > 0 {
            out.push_str(match start.kind {
                super::SectionBreakKind::NextPage => "\\sbkpage",
                super::SectionBreakKind::Continuous => "\\sbknone",
                super::SectionBreakKind::EvenPage => "\\sbkeven",
                super::SectionBreakKind::OddPage => "\\sbkodd",
                super::SectionBreakKind::NextColumn => "\\sbkcol",
            });
        }
        if let Some(n) = start.page_number_start {
            write!(out, "\\pgnrestart\\pgnstarts{n}").unwrap();
        }
        let empty = super::extras::HeaderVariants::default();
        let variants = extras.section_headers.get(&index).unwrap_or(&empty);
        if variants.title_page {
            out.push_str("\\titlepg");
        }
        let slots = |k: usize| {
            let v = extras.section_headers.get(&k).unwrap_or(&empty);
            [
                &s.sections[k].header,
                &s.sections[k].footer,
                v.first_header.as_ref().unwrap_or(&none),
                v.first_footer.as_ref().unwrap_or(&none),
                v.even_header.as_ref().unwrap_or(&none),
                v.even_footer.as_ref().unwrap_or(&none),
            ]
        };
        let previous = index.checked_sub(1).map(slots);
        for (slot, (name, paras)) in ["header", "footer", "headerf", "footerf", "headerl", "footerl"].into_iter().zip(slots(index)).enumerate() {
            // An empty header the previous section has is written empty, so it is not carried over.
            if !paras.is_empty() || previous.is_some_and(|p| !p[slot].is_empty()) {
                write!(out, "{{\\{name} ").unwrap();
                for p in paras {
                    if p.style.list.is_some() {
                        return Err(Error::Unsupported("RTF list in header/footer".into()));
                    }
                    write_paragraph(out, p, &fonts, &colors, false, &s.fields)?;
                }
                out.push('}');
            }
        }
        out.push('\n');
        Ok(())
    };
    section_head(&mut out, 0)?;
    for (index, b) in s.blocks.iter().enumerate() {
        if let Some(k) = s.sections.iter().position(|sec| sec.start_block == index).filter(|k| *k > 0) {
            out.push_str("\\sect\n");
            section_head(&mut out, k)?;
        }
        match b {
            Block::Image(image) if extras.floats.contains_key(&image.id) => {
                out.push_str(&super::rtf_shape::write_picture(image, &extras.floats[&image.id], extras.crops.get(&image.id))?);
                out.push('\n');
            }
            Block::Image(image) => {
                out.push_str("\\pard ");
                match extras.crops.get(&image.id).filter(|c| !c.is_empty()) {
                    Some(crop) => out.push_str(&super::rtf_picture::write_cropped(image, crop)?),
                    None => out.push_str(&super::rtf_picture::write(image)?),
                }
                out.push_str("\\par\n");
            }
            Block::Paragraph(p) => {
                for shape in extras.shapes.iter().filter(|shape| shape.anchor == p.id) {
                    out.push_str(&super::rtf_shape::write_shape(shape, |out, p| write_paragraph(out, p, &fonts, &colors, false, &s.fields))?);
                    out.push('\n');
                }
                write_paragraph(&mut out, p, &fonts, &colors, false, &s.fields)?
            }
            Block::Table(t) => {
                let widths = super::table_edit::column_widths(t);
                let layout = super::table_edit::table_layout(t)?;
                let header_rows = usize::from(extras.header_rows.get(&t.id).copied().unwrap_or(0));
                for (row_index, row) in t.rows.iter().enumerate() {
                    out.push_str("\\trowd");
                    if row_index < header_rows {
                        out.push_str("\\trhdr");
                    }
                    let mut boundary = 0u32;
                    for (i, cell) in row.iter().enumerate() {
                        let (owner_row, anchor) = layout[row_index][i];
                        let visual = &t.rows[owner_row][anchor];
                        if cell.paragraphs.is_empty() {
                            return Err(Error::Unsupported(
                                "RTF merged or styled table cells".into(),
                            ));
                        }
                        if let Some(border) = &visual.border {
                            let index = colors
                                .iter()
                                .position(|v| *v == border.color)
                                .ok_or_else(|| Error::Invalid("missing border color".into()))?
                                + 1;
                            let end = anchor + visual.col_span as usize - 1;
                            let bottom = owner_row + visual.row_span as usize - 1;
                            for edge in ["t", "l", "b", "r"] {
                                if edge == "l" && i != anchor
                                    || edge == "r" && i != end
                                    || edge == "t" && row_index != owner_row
                                    || edge == "b" && row_index != bottom
                                {
                                    continue;
                                }
                                write!(
                                    out,
                                    "\\clbrdr{edge}\\brdrs\\brdrw{}\\brdrcf{index}",
                                    border.width_twips
                                )
                                .unwrap();
                            }
                        }
                        if let Some(fill) = visual.fill {
                            let index = colors
                                .iter()
                                .position(|v| *v == fill)
                                .ok_or_else(|| Error::Invalid("missing cell color".into()))?
                                + 1;
                            write!(out, "\\clcbpat{index}").unwrap();
                        }
                        if visual.col_span > 1 {
                            out.push_str(if i == anchor { "\\clmgf" } else { "\\clmrg" });
                        }
                        if visual.row_span > 1 {
                            out.push_str(if row_index == owner_row {
                                "\\clvmgf"
                            } else {
                                "\\clvmrg"
                            });
                        }
                        boundary = boundary
                            .checked_add(*widths.get(i).ok_or_else(|| {
                                Error::Invalid("missing table column width".into())
                            })?)
                            .ok_or(Error::Limit)?;
                        if boundary > i32::MAX as u32 {
                            return Err(Error::Limit);
                        }
                        write!(out, "\\cellx{boundary}").unwrap();
                    }
                    out.push(' ');
                    for cell in row {
                        for p in &cell.paragraphs {
                            write_paragraph(&mut out, p, &fonts, &colors, true, &s.fields)?;
                        }
                        out.push_str("\\cell ");
                    }
                    out.push_str("\\row\n");
                }
            }
            Block::SectionBreak => {}
        }
    }
    out.push('}');
    Ok(out.into_bytes())
}
/// How deep each note is nested in other notes (0: referenced outside notes); None when notes reference each other
/// in a circle.
fn note_depths(s: &State) -> Option<Vec<usize>> {
    let holder: std::collections::HashMap<u64, usize> =
        s.footnotes.iter().enumerate().flat_map(|(k, n)| n.paragraphs.iter().map(move |p| (p.id, k))).collect();
    let mut depths = Vec::with_capacity(s.footnotes.len());
    for k in 0..s.footnotes.len() {
        let (mut depth, mut at) = (0, k);
        while let Some(parent) = holder.get(&s.footnotes[at].at.paragraph).copied() {
            depth += 1;
            if depth > s.footnotes.len() {
                return None;
            }
            at = parent;
        }
        depths.push(depth);
    }
    Some(depths)
}
fn write_paragraph(
    out: &mut String,
    p: &Paragraph,
    fonts: &[String],
    colors: &[u32],
    in_table: bool,
    fields: &[Field],
) -> Result<(), Error> {
    use std::fmt::Write;
    let a = match p.style.alignment {
        Alignment::Left => "ql",
        Alignment::Center => "qc",
        Alignment::Right => "qr",
        Alignment::Justify => "qj",
    };
    write!(
        out,
        "\\pard\\{a}\\li{}\\ri{}\\fi{}\\sb{}\\sa{}\\sl{} ",
        p.style.left_twips,
        p.style.right_twips,
        p.style.first_line_twips,
        p.style.before_twips,
        p.style.after_twips,
        if p.style.line_multiple_240 > 0 { i64::from(p.style.line_multiple_240) } else { i64::from(p.style.line_twips) }
    )
    .unwrap();
    if p.style.line_multiple_240 > 0 { out.push_str("\\slmult1 "); }
    for tab in &p.style.tabs_twips {
        write!(out, "\\tx{tab} ").unwrap();
    }
    if p.style.keep_with_next {
        out.push_str("\\keepn ");
    }
    if p.style.keep_lines {
        out.push_str("\\keep ");
    }
    if p.style.page_break_before {
        out.push_str("\\pagebb ");
    }
    if let Some(level) = p.style.outline_level {
        write!(out, "\\outlinelevel{level} ").unwrap();
    }
    if in_table {
        out.push_str("\\intbl ");
    }
    if let Some(list) = &p.style.list {
        write!(out, "\\ls{}\\ilvl{} ", list.id, list.level).unwrap();
    }
    if let Some(drawings) = NESTED_DRAWINGS.with(|n| n.borrow().get(&p.id).cloned()) {
        out.push_str(&drawings);
    }
    // Fields and note references, by offset (a field before a note at the same place).
    enum Marker<'a> {
        Field(&'a FieldKind),
        Note(String),
    }
    let mut markers: Vec<(usize, Marker)> =
        fields.iter().filter(|f| f.at.paragraph == p.id).map(|f| (f.at.offset, Marker::Field(&f.kind))).collect();
    markers.extend(NOTES.with(|n| n.borrow().get(&p.id).cloned()).unwrap_or_default().into_iter().map(|(at, rtf)| (at, Marker::Note(rtf))));
    markers.sort_by_key(|(at, m)| (*at, matches!(m, Marker::Note(_))));
    let write_marker = |out: &mut String, marker: &Marker| -> Result<(), Error> {
        match marker {
            Marker::Field(kind) => write_field(out, kind),
            Marker::Note(rtf) => {
                out.push_str(rtf);
                Ok(())
            }
        }
    };
    let mut marker_index = 0;
    let mut base = 0usize;
    for r in &p.runs {
        let end = base + r.text.len();
        let mut cursor = base;
        while marker_index < markers.len() && markers[marker_index].0 <= end {
            let (at, marker) = &markers[marker_index];
            if *at < cursor {
                return Err(Error::Invalid("field ordering".into()));
            }
            let piece = r
                .text
                .get(cursor - base..at - base)
                .ok_or_else(|| Error::Invalid("field text boundary".into()))?;
            write_run(out, r, piece, fonts, colors);
            write_marker(out, marker)?;
            cursor = *at;
            marker_index += 1;
        }
        let piece = r
            .text
            .get(cursor - base..)
            .ok_or_else(|| Error::Invalid("field text boundary".into()))?;
        write_run(out, r, piece, fonts, colors);
        base = end;
    }
    while marker_index < markers.len() {
        if markers[marker_index].0 != base {
            return Err(Error::Invalid("field outside paragraph".into()));
        }
        write_marker(out, &markers[marker_index].1)?;
        marker_index += 1;
    }
    out.push_str("\\par\n");
    Ok(())
}
/// The RTF field instruction of a field (None for fields RTF does not keep).
fn rtf_field_instruction(kind: &FieldKind) -> Option<String> {
    match kind {
        FieldKind::PageNumber => Some("PAGE".into()),
        FieldKind::PageCount => Some("NUMPAGES".into()),
        FieldKind::Date => Some("DATE".into()),
        FieldKind::Custom(instruction) if super::extras::page_field_instruction(instruction).is_some() => Some(instruction.clone()),
        FieldKind::Custom(instruction) => {
            let word = instruction.split_whitespace().next()?.to_ascii_uppercase();
            matches!(word.as_str(), "DATE" | "TIME" | "TITLE" | "SUBJECT" | "AUTHOR" | "FILENAME").then_some(word)
        }
    }
}
fn write_field(out: &mut String, kind: &FieldKind) -> Result<(), Error> {
    match kind {
        FieldKind::PageNumber => out.push_str("\\chpgn "),
        FieldKind::PageCount => out.push_str("{\\field{\\*\\fldinst NUMPAGES}{\\fldrslt 1}}"),
        FieldKind::Custom(instruction) if super::extras::page_field_instruction(instruction).is_some() => {
            // A page field with its own number format: the switch's backslashes are escaped in the instruction.
            let shown = super::extras::page_field_instruction(instruction).and_then(|(_, f)| f).unwrap_or_default().format(1);
            let escaped = instruction.replace('\\', "\\\\");
            out.push_str(&format!("{{\\field{{\\*\\fldinst {escaped}}}{{\\fldrslt {shown}}}}}"));
        }
        kind => {
            let word = rtf_field_instruction(kind).ok_or_else(|| Error::Unsupported("RTF field".into()))?;
            out.push_str(&format!("{{\\field{{\\*\\fldinst {word}}}{{\\fldrslt }}}}"));
        }
    }
    Ok(())
}
fn write_run(out: &mut String, r: &Run, text: &str, fonts: &[String], colors: &[u32]) {
    use std::fmt::Write;
    if text.is_empty() {
        return;
    }
    if let Some(link) = &r.link {
        write!(
            out,
            "{{\\field{{\\*\\fldinst HYPERLINK \"{link}\"}}{{\\fldrslt "
        )
        .unwrap();
    }
    let f = fonts.iter().position(|x| *x == r.style.font).unwrap();
    let t = &r.style;
    write!(
        out,
        "{{\\f{f}\\fs{}\\b{}\\i{}\\ul{}\\strike{}\\cf{}\\highlight{} ",
        t.size_half_points,
        u8::from(t.bold),
        u8::from(t.italic),
        u8::from(t.underline),
        u8::from(t.strike),
        t.color
            .map(|c| colors.iter().position(|x| *x == c).unwrap() + 1)
            .unwrap_or(0),
        t.highlight
            .map(|c| colors.iter().position(|x| *x == c).unwrap() + 1)
            .unwrap_or(0)
    )
    .unwrap();
    // Superscript and subscript text (a text position).
    match super::extras::vertical_position(t) {
        1 => out.push_str("\\super "),
        -1 => out.push_str("\\sub "),
        _ => {}
    }
    rtf_text(out, text);
    out.push('}');
    if r.link.is_some() {
        out.push_str("}}");
    }
}
pub(super) fn rtf_text(out: &mut String, text: &str) {
    use std::fmt::Write;
    for ch in text.chars() {
        match ch {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(ch);
            }
            '\t' => out.push_str("\\tab "),
            ' '..='~' => out.push(ch),
            _ => {
                let mut units = [0u16; 2];
                for u in ch.encode_utf16(&mut units) {
                    write!(out, "\\u{}?", *u as i16).unwrap();
                }
            }
        }
    }
}
