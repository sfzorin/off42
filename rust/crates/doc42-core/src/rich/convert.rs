//! Save As into formats that hold less than the document: HTML, Markdown and plain text from any document.
//!
//! `RichDocument::encode` refuses a conversion that would lose content its target cannot carry. Save As shows the
//! user what the chosen format does not keep (the loss line) and then accepts that loss, so these conversions first
//! reduce the document to what the target holds:
//!
//! * kept: text, headings, lists, links, bold/italic/strike, tables and PNG/JPEG pictures (Markdown writes them as
//!   files in a `<name>.assets/` folder next to the `.md`, which the Markdown reader resolves again; HTML embeds them
//!   as `data:` URIs); footnotes and endnotes (HTML: superscript links to the notes listed after the body;
//!   Markdown and text: `[label]` at the reference and the notes as paragraphs at the end);
//! * dropped: page setup, headers and footers, comments, fields, bookmarks, tables of contents' field identity
//!   (their entries stay as text), tracked changes (accepted), Word/OpenDocument package parts, and formatting the
//!   target has no syntax for (Markdown: fonts, sizes, colours, underline, alignment, spacing);
//! * pictures in formats a browser cannot show (Word 97 metafiles, EMF/WMF) become their description in brackets;
//!   plain text writes every picture so.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Html,
    Markdown,
    Text,
}

/// Notes in reading order (by the position of their reference in the body, tables included) with their visible
/// labels: a custom citation, otherwise footnotes and endnotes numbered separately from 1. Notes whose reference is
/// outside the body come last. Returns indexes into `State::footnotes`.
pub(super) fn notes_in_order(s: &State) -> Vec<(usize, String)> {
    let mut order = std::collections::HashMap::new();
    for block in &s.blocks {
        match block {
            Block::Paragraph(p) => {
                let next = order.len();
                order.entry(p.id).or_insert(next);
            }
            Block::Table(t) => {
                for p in t.rows.iter().flatten().flat_map(|c| &c.paragraphs) {
                    let next = order.len();
                    order.entry(p.id).or_insert(next);
                }
            }
            _ => {}
        }
    }
    let mut raw: Vec<_> = s
        .footnotes
        .iter()
        .enumerate()
        .map(|(i, n)| (order.get(&n.at.paragraph).copied().unwrap_or(usize::MAX), n.at.offset, i))
        .collect();
    raw.sort();
    let (mut foot, mut end) = (0usize, 0usize);
    raw.into_iter()
        .map(|(_, _, i)| {
            let note = &s.footnotes[i];
            let counter = if note.endnote { &mut end } else { &mut foot };
            *counter += 1;
            let label = note.citation.clone().filter(|c| !c.trim().is_empty()).unwrap_or_else(|| counter.to_string());
            (i, label)
        })
        .collect()
}

/// The HTML preview (`RichDocument::html_preview`): the body as it reads, tracked changes accepted, with its notes.
/// Headers, footers, comments and fields are not part of the body and are left out rather than refusing the preview;
/// pictures a browser cannot show become their description. The preview is not paginated: sections follow each other
/// with their page setup left aside, and a section with columns flows through them (CSS columns, or a grid for
/// unequal widths).
pub(super) fn preview(state: &State) -> Result<Vec<u8>, Error> {
    let mut s = if state.track_changes || !state.revisions.is_empty() {
        revisions::accepted(state)?
    } else {
        state.clone()
    };
    for section in &mut s.sections {
        section.header.clear();
        section.footer.clear();
    }
    s.comments.clear();
    s.fields.clear();
    // Pictures a browser cannot show (Word 97 metafiles) appear as their description.
    for block in &mut s.blocks {
        if let Block::Image(image) = block {
            if !browser_picture(image) {
                let text = if image.alt.trim().is_empty() { String::new() } else { format!("[{}]", image.alt.trim()) };
                *block = Block::Paragraph(plain_paragraph(s.next_id, text.replace(['\r', '\n', '\0'], " ")));
                s.next_id += 1;
            }
        }
    }
    html::body_preview(&s)
}

fn browser_picture(image: &Image) -> bool {
    (image.mime == "image/png" && image.data.starts_with(b"\x89PNG\r\n\x1a\n"))
        || (image.mime == "image/jpeg" && image.data.starts_with(&[0xff, 0xd8, 0xff]))
}

fn monospace(font: &str) -> bool {
    let font = font.to_ascii_lowercase();
    ["mono", "courier", "consolas", "menlo", "monaco", "fixedsys"].iter().any(|m| font.contains(m))
}

fn plain_paragraph(id: u64, text: String) -> Paragraph {
    Paragraph {
        id,
        style: ParagraphStyle::default(),
        runs: vec![Run { text, style: TextStyle::default(), link: None }],
    }
}

fn paragraph_text(p: &Paragraph) -> String {
    p.runs.iter().map(|r| r.text.as_str()).collect()
}

/// Insert `text` at a UTF-8 offset of the paragraph, in the run that holds that position.
fn insert_text(p: &mut Paragraph, offset: usize, text: &str) {
    let mut start = 0;
    let count = p.runs.len();
    for (i, run) in p.runs.iter_mut().enumerate() {
        let end = start + run.text.len();
        if offset <= end && (offset < end || i + 1 == count) {
            let at = offset - start;
            if run.text.is_char_boundary(at) {
                run.text.insert_str(at, text);
            }
            return;
        }
        start = end;
    }
    p.runs.push(Run { text: text.to_owned(), style: TextStyle::default(), link: None });
}

/// Markdown and text have no notes: `[label]` at each reference, the notes as paragraphs after the body.
fn inline_notes(s: &mut State) {
    let order = notes_in_order(s);
    let mut marks: std::collections::HashMap<u64, Vec<(usize, String)>> = Default::default();
    for (index, label) in &order {
        let note = &s.footnotes[*index];
        marks.entry(note.at.paragraph).or_default().push((note.at.offset, format!("[{label}]")));
    }
    let mut visit = |p: &mut Paragraph| {
        if let Some(list) = marks.get_mut(&p.id) {
            // From the end, so earlier offsets stay valid.
            list.sort_by(|a, b| b.0.cmp(&a.0));
            for (offset, text) in list.iter() {
                insert_text(p, *offset, text);
            }
        }
    };
    for block in &mut s.blocks {
        match block {
            Block::Paragraph(p) => visit(p),
            Block::Table(t) => t.rows.iter_mut().flatten().flat_map(|c| &mut c.paragraphs).for_each(&mut visit),
            _ => {}
        }
    }
    for endnote in [false, true] {
        for (index, label) in order.iter().filter(|(i, _)| s.footnotes[*i].endnote == endnote) {
            let mut paragraphs = s.footnotes[*index].paragraphs.clone();
            if paragraphs.is_empty() {
                let id = s.next_id;
                s.next_id += 1;
                paragraphs.push(plain_paragraph(id, String::new()));
            }
            let first = &mut paragraphs[0];
            first.runs.insert(0, Run { text: format!("[{label}] "), style: TextStyle::default(), link: None });
            s.blocks.extend(paragraphs.into_iter().map(Block::Paragraph));
        }
    }
    s.footnotes.clear();
}

fn normalize_paragraph(p: &mut Paragraph, target: Target, in_cell: bool) {
    let style = &mut p.style;
    match target {
        Target::Html => {
            style.source_style = None;
            style.odt_extra.clear();
            style.keep_with_next = false;
            style.keep_lines = false;
            style.tabs_twips.clear();
            if let Some(list) = &mut style.list {
                // The HTML writer has flat lists: deeper levels keep their indent.
                style.left_twips = style.left_twips.saturating_add(360 * i32::from(list.level));
                list.level = 0;
            }
            style.outline_level = style.outline_level.map(|l| l.min(5));
        }
        Target::Markdown | Target::Text => {
            *style = ParagraphStyle {
                list: style.list.clone().map(|mut l| {
                    l.level = l.level.min(8);
                    l
                }),
                outline_level: style.outline_level.map(|l| l.min(5)),
                ..ParagraphStyle::default()
            };
        }
    }
    if in_cell {
        style.list = None;
        style.outline_level = None;
    }
    for run in &mut p.runs {
        let t = &mut run.style;
        t.source_style = None;
        t.theme_color = None;
        t.theme_tint = None;
        t.theme_shade = None;
        t.odt_extra.clear();
        if let Some(c) = t.color.as_mut() {
            *c &= 0xffffff;
        }
        if let Some(c) = t.highlight.as_mut() {
            *c &= 0xffffff;
        }
        if target != Target::Html {
            t.font = if monospace(&t.font) && !run.text.contains('`') { "monospace".into() } else { "Arial".into() };
            t.size_half_points = 24;
            t.color = None;
            t.highlight = None;
            t.underline = false;
            if let Some(link) = &mut run.link {
                *link = link.replace('(', "%28").replace(')', "%29").replace(['\r', '\n'], "");
            }
        }
    }
    if target != Target::Html {
        // Adjacent runs that now look the same are one run, so emphasis markers are not split; empty runs go.
        let mut runs: Vec<Run> = Vec::with_capacity(p.runs.len());
        for run in std::mem::take(&mut p.runs) {
            match runs.last_mut() {
                _ if run.text.is_empty() => {}
                Some(last) if last.style == run.style && last.link == run.link => last.text.push_str(&run.text),
                _ => runs.push(run),
            }
        }
        if runs.is_empty() {
            runs.push(Run { text: String::new(), style: TextStyle::default(), link: None });
        }
        p.runs = runs;
    }
}

/// The document reduced to what `target` holds (see the module documentation).
fn reflowable(state: &State, target: Target) -> Result<State, Error> {
    let mut s = if state.track_changes || !state.revisions.is_empty() {
        revisions::accepted(state)?
    } else {
        state.clone()
    };
    s.track_changes = false;
    s.revisions.clear();
    s.comments.clear();
    s.fields.clear();
    s.bookmarks.clear();
    s.tables_of_contents.clear();
    s.selection = Selection::default();
    s.docx_parts.clear();
    s.odt_parts.clear();
    s.odt_source_page = None;
    s.odt_source_headers = None;
    s.odt_source_header_fields = None;
    s.epub_metadata = None;
    s.sections = vec![Section { start_block: 0, page: PageSettings::default(), header: vec![], footer: vec![] }];
    // Section breaks go; in HTML the next section still starts on a new page when printed.
    let mut blocks = Vec::with_capacity(s.blocks.len());
    let mut new_page = false;
    for block in std::mem::take(&mut s.blocks) {
        match block {
            Block::SectionBreak => new_page = !blocks.is_empty(),
            Block::Paragraph(mut p) => {
                p.style.page_break_before |= std::mem::take(&mut new_page);
                blocks.push(Block::Paragraph(p));
            }
            other => {
                new_page = false;
                blocks.push(other);
            }
        }
    }
    s.blocks = blocks;
    if target != Target::Html {
        inline_notes(&mut s);
    }
    let mut next_id = s.next_id;
    for block in &mut s.blocks {
        match block {
            Block::Paragraph(p) => normalize_paragraph(p, target, false),
            Block::Table(t) => {
                for cell in t.rows.iter_mut().flatten() {
                    if cell.fill.is_some_and(|f| f > 0xffffff) || target != Target::Html {
                        cell.fill = cell.fill.filter(|f| *f <= 0xffffff);
                    }
                    if cell.border.as_ref().is_some_and(|b| b.width_twips == 0 || b.color > 0xffffff) {
                        cell.border = None;
                    }
                    for p in &mut cell.paragraphs {
                        normalize_paragraph(p, target, true);
                    }
                }
            }
            Block::Image(image) if !browser_picture(image) || target == Target::Text => {
                let text = if image.alt.trim().is_empty() { String::new() } else { format!("[{}]", image.alt.trim()) };
                let mut p = plain_paragraph(next_id, text.replace(['\r', '\n', '\0'], " "));
                next_id += 1;
                normalize_paragraph(&mut p, target, false);
                *block = Block::Paragraph(p);
            }
            _ => {}
        }
    }
    s.next_id = next_id;
    for note in &mut s.footnotes {
        for p in &mut note.paragraphs {
            normalize_paragraph(p, target, false);
        }
    }
    if target == Target::Markdown {
        // Consecutive items of the same kind are one Markdown list.
        let mut previous: Option<(u64, bool)> = None;
        for block in &mut s.blocks {
            let Block::Paragraph(p) = block else {
                previous = None;
                continue;
            };
            match &mut p.style.list {
                Some(list) => {
                    if let Some((id, numbered)) = previous.filter(|(_, n)| *n == list.numbered) {
                        list.id = id;
                        let _ = numbered;
                    }
                    previous = Some((list.id, list.numbered));
                }
                None => previous = None,
            }
        }
    }
    if s.blocks.is_empty() {
        s.blocks.push(Block::Paragraph(plain_paragraph(s.next_id, String::new())));
        s.next_id += 1;
    }
    Ok(s)
}

/// Plain text: one line per paragraph, a table row per line with its cells separated by tabs.
fn plain_text(state: &State) -> Result<State, Error> {
    let s = reflowable(state, Target::Text)?;
    let mut lines = Vec::new();
    for block in &s.blocks {
        match block {
            Block::Paragraph(p) => lines.push(paragraph_text(p)),
            Block::Table(t) => {
                for row in &t.rows {
                    lines.push(
                        row.iter()
                            .map(|c| c.paragraphs.iter().map(paragraph_text).collect::<Vec<_>>().join(" "))
                            .collect::<Vec<_>>()
                            .join("\t"),
                    );
                }
            }
            _ => {}
        }
    }
    let mut out = State::default();
    out.blocks = lines
        .into_iter()
        .enumerate()
        .map(|(i, text)| Block::Paragraph(plain_paragraph(i as u64 + 1, text)))
        .collect();
    if out.blocks.is_empty() {
        out.blocks.push(Block::Paragraph(plain_paragraph(1, String::new())));
    }
    out.next_id = out.blocks.len() as u64 + 1;
    Ok(out)
}

impl RichDocument {
    /// Encode a captured state for Save As, accepting the losses the Save As loss line describes: HTML, Markdown
    /// (without pictures; see [`Self::markdown_bundle_snapshot`]) and plain text are written from any document
    /// (see `rich::convert`). Other formats are encoded as by [`Self::encode_snapshot`] after dropping the Word or
    /// OpenDocument package parts that only their own format keeps.
    pub fn export_snapshot(state: State, format: Format) -> Result<Vec<u8>, Error> {
        validate(&state)?;
        let bytes = match format {
            Format::Html => html::body_preview(&reflowable(&state, Target::Html)?)?,
            Format::Markdown => markdown::encode(&reflowable(&state, Target::Markdown)?)?,
            Format::Text => return Self::encode_snapshot(plain_text(&state)?, Format::Text),
            _ => {
                let mut state = state;
                if !matches!(format, Format::Docx | Format::Project) {
                    state.docx_parts.clear();
                }
                if !matches!(format, Format::Odt | Format::Project) {
                    state.odt_parts.clear();
                }
                return Self::encode_snapshot(state, format);
            }
        };
        if bytes.len() > MAX_BYTES {
            return Err(Error::Limit);
        }
        Ok(bytes)
    }

    /// Markdown of a captured state for Save As to `destination`, from any document (see `rich::convert`), with its
    /// pictures as files in `<name>.assets/` next to it.
    pub fn markdown_bundle_snapshot(
        state: State,
        destination: &std::path::Path,
    ) -> Result<suite42_core::session::SaveBundle, Error> {
        validate(&state)?;
        let reduced = reflowable(&state, Target::Markdown)?;
        validate(&reduced)?;
        Self { history: SnapshotHistory::new(reduced, 0) }.markdown_bundle(destination)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21,
        196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31, 0, 5, 0, 1, 255, 137, 153, 61, 29,
        0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    fn run(text: &str, style: TextStyle) -> Run {
        Run { text: text.into(), style, link: None }
    }

    /// A Word-like document with everything the strict writers refuse: package parts, page setup, a header,
    /// styles, colours, a comment, a field, a footnote and an endnote, nested lists, a styled table, a picture.
    fn word_like() -> State {
        let fancy = TextStyle {
            font: "Calibri".into(),
            source_style: Some("Emphasis".into()),
            size_half_points: 28,
            bold: true,
            color: Some(0xff0000),
            underline: true,
            ..TextStyle::default()
        };
        let para = |id, runs, style| Block::Paragraph(Paragraph { id, style, runs });
        let mut s = State::default();
        s.blocks = vec![
            para(
                1,
                vec![run("Title", TextStyle::default())],
                ParagraphStyle { outline_level: Some(0), source_style: Some("Heading1".into()), ..Default::default() },
            ),
            para(
                2,
                vec![run("Hello ", TextStyle::default()), run("world", fancy.clone()), run(" again", TextStyle::default())],
                ParagraphStyle { alignment: Alignment::Center, keep_with_next: true, tabs_twips: vec![720], ..Default::default() },
            ),
            para(
                3,
                vec![run("Outer", TextStyle::default())],
                ParagraphStyle { list: Some(ListMarker { id: 7, level: 0, numbered: false }), ..Default::default() },
            ),
            para(
                4,
                vec![run("Inner", TextStyle::default())],
                ParagraphStyle { list: Some(ListMarker { id: 8, level: 1, numbered: false }), ..Default::default() },
            ),
            Block::Table(Table {
                id: 5,
                rows: vec![vec![
                    Cell {
                        paragraphs: vec![Paragraph { id: 6, style: ParagraphStyle::default(), runs: vec![run("A", fancy)] }],
                        row_span: 1,
                        col_span: 1,
                        border: None,
                        fill: Some(0x00ff00),
                    },
                    Cell {
                        paragraphs: vec![Paragraph { id: 9, style: ParagraphStyle::default(), runs: vec![run("B", TextStyle::default())] }],
                        row_span: 1,
                        col_span: 1,
                        border: None,
                        fill: None,
                    },
                ]],
                column_widths_twips: vec![2000, 3000],
            }),
            Block::Image(Image { id: 10, mime: "image/png".into(), data: PNG.to_vec(), width_twips: 1440, height_twips: 720, alt: "dot".into() }),
            Block::Image(Image { id: 11, mime: "image/wmf".into(), data: vec![0xd7, 0xcd, 0xc6, 0x9a, 0, 0], width_twips: 1440, height_twips: 720, alt: "chart".into() }),
            Block::SectionBreak,
            para(12, vec![run("Second section", TextStyle::default())], ParagraphStyle::default()),
        ];
        s.sections = vec![
            Section {
                start_block: 0,
                page: PageSettings { width_twips: 12240, height_twips: 15840, ..Default::default() },
                header: vec![Paragraph { id: 13, style: ParagraphStyle::default(), runs: vec![run("Header", TextStyle::default())] }],
                footer: vec![],
            },
            Section { start_block: 8, page: PageSettings::default(), header: vec![], footer: vec![] },
        ];
        s.footnotes = vec![
            Footnote {
                id: 14,
                at: Position { paragraph: 2, offset: 5 },
                paragraphs: vec![Paragraph { id: 15, style: ParagraphStyle::default(), runs: vec![run("Foot text", TextStyle::default())] }],
                endnote: false,
                citation: None,
            },
            Footnote {
                id: 16,
                at: Position { paragraph: 6, offset: 1 },
                paragraphs: vec![Paragraph { id: 17, style: ParagraphStyle::default(), runs: vec![run("End text", TextStyle::default())] }],
                endnote: true,
                citation: None,
            },
        ];
        s.comments = vec![Annotation {
            id: 18,
            start: Position { paragraph: 2, offset: 0 },
            end: Position { paragraph: 2, offset: 5 },
            author: "A".into(),
            text: "note".into(),
            resolved: false,
            date: None,
            initials: None,
        }];
        s.fields = vec![Field { id: 19, at: Position { paragraph: 13, offset: 0 }, kind: FieldKind::PageNumber }];
        s.docx_parts.insert("word/styles.xml".into(), b"<w:styles/>".to_vec());
        s.odt_parts.insert("settings.xml".into(), b"<settings/>".to_vec());
        s.next_id = 20;
        validate(&s).unwrap();
        s
    }

    #[test]
    fn strict_writers_refuse_what_save_as_converts() {
        let doc = RichDocument::decode(&RichDocument::encode_snapshot(word_like(), Format::Project).unwrap(), Format::Project).unwrap();
        for format in [Format::Html, Format::Markdown, Format::Text] {
            assert!(doc.encode(format).is_err(), "{format:?}");
        }
    }

    #[test]
    fn html_from_any_document_keeps_text_notes_tables_and_pictures() {
        let html = String::from_utf8(RichDocument::export_snapshot(word_like(), Format::Html).unwrap()).unwrap();
        for expected in ["<h1", "Title", "Hello", "world", "again", "Outer", "Inner", "<table", "background-color:#00ff00",
            "data:image/png;base64,", "[chart]", "Second section", "page-break-before:always", "Foot text", "End text",
            "href=\"#note-0\"", "id=\"note-1\""] {
            assert!(html.contains(expected), "{expected} missing from {html}");
        }
        assert!(!html.contains("Header"), "headers are not kept");
        // The reference sits after "Hello" and before "world".
        let reference = html.find("noteref-0").unwrap();
        assert!(html.find("Hello").unwrap() < reference && reference < html.find("world").unwrap());
        // DOC42 reads its own HTML again.
        let reopened = RichDocument::decode(html.as_bytes(), Format::Html).unwrap();
        let text = reopened
            .state()
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph(p) => Some(paragraph_text(p)),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("Foot text") && text.contains("Inner"), "{text}");
    }

    #[test]
    fn markdown_from_any_document_writes_pictures_beside_it() {
        let destination = std::path::Path::new("/tmp/Report.md");
        let bundle = RichDocument::markdown_bundle_snapshot(word_like(), destination).unwrap();
        let md = String::from_utf8(bundle.main.clone()).unwrap();
        assert!(md.starts_with("# Title\n"), "{md}");
        assert!(md.contains("Hello\\[1\\] **world** again"), "{md}");
        assert!(md.contains("- Outer\n  - Inner\n"), "{md}");
        assert!(md.contains("<table>") && md.contains("A[1]"), "{md}");
        assert!(md.contains("\\[1\\] Foot text") && md.contains("\\[1\\] End text"), "{md}");
        assert!(md.contains("\\[chart\\]") && !md.contains("Header"), "{md}");
        assert_eq!(bundle.sidecars.len(), 1);
        assert!(bundle.sidecars[0].relative_path.starts_with("Report.assets"));
        assert_eq!(bundle.sidecars[0].bytes, PNG);
        // The Markdown reader resolves the picture from the folder again.
        let reopened = RichDocument::decode_with_resources(&bundle.main, Format::Markdown, &|path| {
            assert!(path.starts_with("Report.assets/"), "{path}");
            Ok(PNG.to_vec())
        })
        .unwrap();
        assert!(reopened.state().blocks.iter().any(|b| matches!(b, Block::Image(i) if i.data == PNG)));
    }

    #[test]
    fn plain_text_from_any_document() {
        let bytes = RichDocument::export_snapshot(word_like(), Format::Text).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        let lines: Vec<_> = text.lines().collect();
        // Pictures leave their description.
        assert_eq!(lines[..7], ["Title", "Hello[1] world again", "Outer", "Inner", "A[1]\tB", "[dot]", "[chart]"], "{text}");
        assert_eq!(lines[7..], ["Second section", "[1] Foot text", "[1] End text"], "{text}");
        assert!(!text.contains("Header"));
    }

    #[test]
    fn other_formats_drop_only_foreign_package_parts() {
        let mut s = State::default();
        s.docx_parts.insert("word/styles.xml".into(), b"<w:styles/>".to_vec());
        assert!(RichDocument::encode_snapshot(s.clone(), Format::Rtf).is_err());
        assert!(RichDocument::export_snapshot(s.clone(), Format::Rtf).unwrap().starts_with(b"{\\rtf"));
        // Bookmarks are still refused where the strict writer refuses them.
        s.bookmarks.push(Bookmark { id: 2, name: "b".into(), start: Position { paragraph: 1, offset: 0 }, end: Position { paragraph: 1, offset: 0 } });
        s.next_id = 3;
        assert!(RichDocument::export_snapshot(s, Format::Rtf).is_err());
    }

    /// The HTML preview (documentHtml, web/mobile Continuous view) refused documents with notes.
    #[test]
    fn html_preview_shows_notes_of_an_epub_and_a_word_document() {
        let book = RichDocument::decode(include_bytes!("../../fixtures/epub3-sample.epub"), Format::Epub).unwrap();
        assert_eq!(book.state().footnotes.len(), 1);
        let html = String::from_utf8(book.html_preview().unwrap()).unwrap();
        let reference = html.find("<sup class=\"noteref\"><a id=\"noteref-0\" href=\"#note-0\"").expect(&html);
        let note = html.find("<div class=\"note\" id=\"note-0\" role=\"doc-footnote\">").expect(&html);
        assert!(reference < note && html[note..].contains("href=\"#noteref-0\""), "{html}");
        let note_text = paragraph_text(&book.state().footnotes[0].paragraphs[0]);
        assert!(html[note..].contains(note_text.trim()), "{html}");

        let mut word = word_like();
        word.sections.truncate(1);
        word.sections[0] = Section { start_block: 0, page: PageSettings::default(), header: vec![], footer: vec![] };
        word.blocks.retain(|b| !matches!(b, Block::SectionBreak));
        word.comments.clear();
        word.fields.clear();
        word.blocks.retain(|b| !matches!(b, Block::Image(_)));
        for b in &mut word.blocks {
            if let Block::Paragraph(p) = b {
                p.style = ParagraphStyle::default();
                p.runs.iter_mut().for_each(|r| r.style = TextStyle::default());
            }
            if let Block::Table(t) = b {
                t.rows.iter_mut().flatten().flat_map(|c| &mut c.paragraphs).flat_map(|p| &mut p.runs).for_each(|r| r.style = TextStyle::default());
            }
        }
        let doc = RichDocument::decode(&RichDocument::encode_snapshot(word, Format::Project).unwrap(), Format::Project).unwrap();
        // Saving HTML still refuses notes; the preview lists them, footnotes then endnotes, each linked both ways.
        assert!(doc.encode(Format::Html).is_err());
        let html = String::from_utf8(doc.html_preview().unwrap()).unwrap();
        let (foot, end) = (html.find("class=\"footnotes\"").unwrap(), html.find("class=\"endnotes\"").unwrap());
        assert!(foot < end && html[foot..end].contains("Foot text") && html[end..].contains("End text"), "{html}");
        // The endnote's reference is inside the table cell, after "A".
        assert!(html.contains(">A</span><sup class=\"noteref\"><a id=\"noteref-1\" href=\"#note-1\" role=\"doc-noteref\">1</a></sup>"), "{html}");
    }

    /// Word 97 files now bring headers, comments and fields along; the preview still shows their body and notes.
    #[test]
    fn html_preview_of_a_word97_document_with_header_notes_and_comment() {
        let doc = RichDocument::decode(include_bytes!("../../fixtures/word97-stories.doc"), Format::Doc).unwrap();
        let s = doc.state();
        assert!(!s.footnotes.is_empty() && !s.comments.is_empty());
        assert!(s.sections[0].header.iter().chain(&s.sections[0].footer).count() > 0);
        let html = String::from_utf8(doc.html_preview().unwrap()).unwrap();
        assert!(html.contains("class=\"noteref\"") && html.contains("class=\"footnotes\""), "{html}");
        assert!(!html.contains("Foot line"), "headers and footers are not part of the body");
    }


    fn columns_doc() -> State {
        let para = |id: u64, text: &str| {
            Block::Paragraph(Paragraph { id, style: ParagraphStyle::default(), runs: vec![run(text, TextStyle::default())] })
        };
        let mut s = State::default();
        s.blocks = vec![
            para(1, "Intro"),
            Block::SectionBreak,
            para(2, "Equal one"),
            para(3, "Equal two"),
            Block::SectionBreak,
            para(4, &"Wide column text ".repeat(20)),
            para(5, "Narrow column"),
            Block::SectionBreak,
            para(6, "Landscape end"),
        ];
        s.sections = vec![
            Section { start_block: 0, page: PageSettings::default(), header: vec![], footer: vec![] },
            Section {
                start_block: 2,
                page: PageSettings { columns: 2, column_gap: 360, column_rule: true, ..Default::default() },
                header: vec![],
                footer: vec![],
            },
            Section {
                start_block: 5,
                page: PageSettings {
                    columns: 2,
                    column_widths_twips: vec![6000, 2000],
                    column_gaps_twips: vec![500],
                    column_rule: true,
                    ..Default::default()
                },
                header: vec![],
                footer: vec![],
            },
            Section {
                start_block: 8,
                page: PageSettings { width_twips: 16838, height_twips: 11906, ..Default::default() },
                header: vec![Paragraph { id: 7, style: ParagraphStyle::default(), runs: vec![run("Head", TextStyle::default())] }],
                footer: vec![],
            },
        ];
        s.next_id = 8;
        validate(&s).unwrap();
        s
    }

    /// The HTML preview refused documents with several sections or columns; Continuous view now shows them.
    #[test]
    fn html_preview_renders_sections_and_columns() {
        let doc = RichDocument::decode(&RichDocument::encode_snapshot(columns_doc(), Format::Project).unwrap(), Format::Project).unwrap();
        let html = String::from_utf8(doc.html_preview().unwrap()).unwrap();
        // Sections in order.
        let at = |needle: &str| html.find(needle).unwrap_or_else(|| panic!("{needle} missing: {html}"));
        let (s0, s1, s2, s3) = (at("data-section=\"0\""), at("data-section=\"1\""), at("data-section=\"2\""), at("data-section=\"3\""));
        assert!(s0 < at("Intro") && at("Intro") < s1 && s1 < at("Equal one") && at("Equal two") < s2 && s2 < at("Wide column") && at("Narrow column") < s3 && s3 < at("Landscape end"), "{html}");
        // Equal columns: CSS multi-column with the gap and the rule.
        assert!(html.contains("data-section=\"1\" style=\"column-count:2;column-gap:18pt;column-rule:0.5pt solid currentColor;\""), "{html}");
        // Unequal columns: a grid at the columns' relative widths and gap, the rule in the gap, and the long paragraph
        // in the wide column, the short one in the narrow column.
        assert!(html.contains("grid-template-columns:minmax(0,6000fr) 25pt minmax(0,2000fr)"), "{html}");
        let columns: Vec<_> = html[s2..s3].match_indices("class=\"doc-column\"").map(|(i, _)| i + s2).collect();
        assert_eq!(columns.len(), 2, "{html}");
        assert!(columns[0] < at("Wide column") && at("Wide column") < columns[1] && columns[1] < at("Narrow column"), "{html}");
        assert!(html[s2..s3].contains("doc-column-gap\" style=\"align-self:stretch;background:"), "{html}");
        // Page setup and headers are not part of the continuous view; the single-column landscape section is plain.
        assert!(html.contains("<section class=\"doc-section\" data-section=\"3\">") && !html.contains("Head<"), "{html}");
        // Saving HTML still refuses several sections.
        assert!(doc.encode(Format::Html).is_err());
    }

    /// Unequal columns given as widths with equal values use CSS columns, and the preview of an imported multi-column
    /// document (DOCX round trip) renders.
    #[test]
    fn html_preview_of_equal_explicit_columns_and_saved_word_sections() {
        let mut s = columns_doc();
        s.sections[2].page.column_widths_twips = vec![4000, 4000];
        s.sections[2].page.column_gaps_twips = vec![600];
        s.sections[2].page.column_rule = false;
        let html = String::from_utf8(RichDocument::decode(&RichDocument::encode_snapshot(s, Format::Project).unwrap(), Format::Project).unwrap().html_preview().unwrap()).unwrap();
        assert!(html.contains("data-section=\"2\" style=\"column-count:2;column-gap:30pt;\""), "{html}");
        let mut s = columns_doc();
        s.sections[3].header.clear();
        let docx = RichDocument::encode_snapshot(s, Format::Docx).unwrap();
        let reopened = RichDocument::decode(&docx, Format::Docx).unwrap();
        assert!(reopened.state().sections.len() >= 4);
        let html = String::from_utf8(reopened.html_preview().unwrap()).unwrap();
        assert!(html.contains("column-count:2") && html.contains("grid-template-columns:") && html.contains("Landscape end"), "{html}");
    }

    #[test]
    fn notes_are_ordered_by_reference_with_separate_numbering() {
        let s = word_like();
        let order = notes_in_order(&s);
        assert_eq!(order, [(0, "1".to_owned()), (1, "1".to_owned())]);
    }
}
