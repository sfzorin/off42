//! State-level editing operations. Each one changes a [`State`] in place, so a host can run several of them inside
//! one [`RichDocument::transact`] and get one Undo step (the stage-2 command layer in `edit42` does that).
//! Offsets are UTF-8 byte offsets within a paragraph's text; positions follow the same rules as the rest of the core.
//! Text edits refuse paragraphs anchored by revisions, fields or a cached table of contents, like
//! [`RichDocument::replace_text`]; comments, bookmarks and notes move with the text around them.
use super::*;
pub use super::search::replace_all_in_paragraphs;
pub use super::table_edit::{edit_table_structure, merge_table_rectangle, split_table_cell};
pub use super::revisions::resolve_revision;

/// Links a byte range of a paragraph to `target` (a URL or `#bookmark`), or removes its link with `None`.
pub fn set_link(s: &mut State, paragraph: u64, range: std::ops::Range<usize>, target: Option<String>) -> Result<(), Error> {
    super::links::set_link_in(s, paragraph, range, target)
}

/// Whether a run is superscript (1), subscript (-1) or on the baseline (0).
pub fn text_position(style: &TextStyle) -> i8 {
    super::extras::vertical_position(style)
}

/// Makes a run superscript (1), subscript (-1) or puts it back on the baseline (0); saved as Word `w:vertAlign`,
/// RTF `\super`/`\sub` and OpenDocument `style:text-position`.
pub fn set_text_position(style: &mut TextStyle, position: i8) {
    super::extras::set_vertical_position(style, position.signum())
}

/// The paragraph's text (all runs).
pub fn text(p: &Paragraph) -> String {
    p.runs.iter().map(|r| r.text.as_str()).collect()
}

/// Body and table-cell paragraphs in reading order.
pub fn paragraphs(s: &State) -> impl Iterator<Item = &Paragraph> {
    s.blocks.iter().flat_map(|block| {
        let (body, rows) = match block {
            Block::Paragraph(p) => (Some(p), &[][..]),
            Block::Table(t) => (None, t.rows.as_slice()),
            _ => (None, &[][..]),
        };
        body.into_iter().chain(rows.iter().flatten().flat_map(|cell| &cell.paragraphs))
    })
}

/// A paragraph in the body or in a table cell.
pub fn paragraph(s: &State, id: u64) -> Option<&Paragraph> {
    paragraphs(s).find(|p| p.id == id)
}

pub fn paragraph_mut(s: &mut State, id: u64) -> Option<&mut Paragraph> {
    super::paragraph_mut(s, id)
}

/// The block index of a body paragraph (not one inside a table).
pub fn body_index(s: &State, id: u64) -> Option<usize> {
    s.blocks.iter().position(|b| matches!(b, Block::Paragraph(p) if p.id == id))
}

/// A new paragraph or list id.
pub fn allocate_id(s: &mut State) -> Result<u64, Error> {
    let id = s.next_id;
    s.next_id = s.next_id.checked_add(1).ok_or(Error::Limit)?;
    Ok(id)
}

/// Whether the text of a paragraph may be edited (no revision or field anchors, no cached TOC entry).
pub fn check_text_editable(s: &State, id: u64) -> Result<(), Error> {
    if cached_toc_paragraph(s, id) {
        return Err(Error::Unsupported(
            "update the imported TOC before editing its cached entries".into(),
        ));
    }
    if s.revisions.iter().any(|x| x.start.paragraph == id || x.end.paragraph == id)
        || s.fields.iter().any(|x| x.at.paragraph == id)
    {
        return Err(Error::Unsupported("editing revision or field anchors".into()));
    }
    Ok(())
}

fn checked_range(text: &str, range: &std::ops::Range<usize>) -> Result<(), Error> {
    if range.start > range.end
        || range.end > text.len()
        || !text.is_char_boundary(range.start)
        || !text.is_char_boundary(range.end)
    {
        return Err(Error::Invalid("range outside paragraph or inside a character".into()));
    }
    Ok(())
}

/// Joins neighbouring runs with the same style and link, drops empty runs and keeps one empty run (with the style
/// of the first run) in an empty paragraph, so typing there keeps that style.
pub fn normalize_runs(p: &mut Paragraph) {
    let fallback = p.runs.first().map(|r| r.style.clone()).unwrap_or_default();
    let mut out: Vec<Run> = Vec::with_capacity(p.runs.len());
    for run in std::mem::take(&mut p.runs) {
        if run.text.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.style == run.style && last.link == run.link => last.text.push_str(&run.text),
            _ => out.push(run),
        }
    }
    if out.is_empty() {
        out.push(Run { text: String::new(), style: fallback, link: None });
    }
    p.runs = out;
}

/// The style of the text just before `offset` (or of the first run at the start): what typed text inherits.
pub fn style_at(p: &Paragraph, offset: usize) -> TextStyle {
    let mut pos = 0;
    let mut style = p.runs.first().map(|r| r.style.clone()).unwrap_or_default();
    for run in &p.runs {
        if run.text.is_empty() {
            continue;
        }
        if pos < offset {
            style = run.style.clone();
        }
        pos += run.text.len();
    }
    style
}

/// Replaces a range of one paragraph with text (no line breaks) in `style`.
pub fn replace_text(
    s: &mut State,
    paragraph: u64,
    range: std::ops::Range<usize>,
    text: &str,
    style: TextStyle,
) -> Result<(), Error> {
    check_text_editable(s, paragraph)?;
    if text.contains(['\r', '\n', '\0']) {
        return Err(Error::Invalid("line breaks start a new paragraph".into()));
    }
    let p = paragraph_mut(s, paragraph).ok_or_else(|| Error::Invalid("paragraph not found".into()))?;
    let all = self::text(p);
    checked_range(&all, &range)?;
    let mut out = Vec::new();
    let mut pos = 0;
    for run in &p.runs {
        let end = pos + run.text.len();
        if pos < range.start {
            let n = range.start.min(end) - pos;
            if n > 0 {
                let mut r = run.clone();
                r.text = run.text[..n].into();
                out.push(r);
            }
        }
        pos = end;
    }
    let keep = style.clone();
    if !text.is_empty() {
        out.push(Run { text: text.into(), style, link: None });
    }
    pos = 0;
    for run in &p.runs {
        let end = pos + run.text.len();
        if end > range.end {
            let n = range.end.saturating_sub(pos);
            let mut r = run.clone();
            r.text = run.text[n..].into();
            out.push(r);
        }
        pos = end;
    }
    if out.iter().all(|r| r.text.is_empty()) {
        out = vec![Run { text: String::new(), style: keep, link: None }];
    }
    p.runs = out;
    normalize_runs(p);
    annotations::remap_edit(s, paragraph, range, text.len());
    Ok(())
}

/// Changes the character style of a range from each run's current style (for example bold on, the rest kept).
pub fn style_text(
    s: &mut State,
    paragraph: u64,
    range: std::ops::Range<usize>,
    patch: &dyn Fn(&TextStyle) -> TextStyle,
) -> Result<(), Error> {
    if cached_toc_paragraph(s, paragraph) {
        return Err(Error::Unsupported(
            "update the imported TOC before editing its cached entries".into(),
        ));
    }
    let p = paragraph_mut(s, paragraph).ok_or_else(|| Error::Invalid("paragraph not found".into()))?;
    checked_range(&text(p), &range)?;
    if range.is_empty() {
        return Ok(());
    }
    let mut out = Vec::new();
    let mut pos = 0;
    for run in &p.runs {
        let left = range.start.saturating_sub(pos).min(run.text.len());
        let right = range.end.saturating_sub(pos).min(run.text.len());
        if left > 0 {
            let mut part = run.clone();
            part.text = run.text[..left].into();
            out.push(part);
        }
        if right > left {
            let mut part = run.clone();
            part.text = run.text[left..right].into();
            part.style = patch(&run.style);
            out.push(part);
        }
        if right < run.text.len() {
            let mut part = run.clone();
            part.text = run.text[right..].into();
            out.push(part);
        }
        pos += run.text.len();
    }
    p.runs = out;
    normalize_runs(p);
    Ok(())
}

/// Sets a paragraph's style (alignment, list, outline level, …).
pub fn set_paragraph_style(s: &mut State, paragraph: u64, style: ParagraphStyle) -> Result<(), Error> {
    if cached_toc_paragraph(s, paragraph) {
        return Err(Error::Unsupported(
            "update the imported TOC before editing its cached entries".into(),
        ));
    }
    paragraph_mut(s, paragraph).ok_or_else(|| Error::Invalid("paragraph not found".into()))?.style = style;
    Ok(())
}

fn shift_sections_for_insert(s: &mut State, index: usize) {
    for section in s.sections.iter_mut().skip(1) {
        if section.start_block >= index {
            section.start_block += 1;
        }
    }
}

fn shift_sections_for_removal(s: &mut State, index: usize) {
    for section in s.sections.iter_mut() {
        if section.start_block > index {
            section.start_block -= 1;
        }
    }
    // A section whose only block was removed disappears; the one after it starts there.
    let len = s.blocks.len();
    let mut kept: Vec<Section> = Vec::with_capacity(s.sections.len());
    for section in std::mem::take(&mut s.sections) {
        if section.start_block >= len {
            continue;
        }
        if kept.last().is_some_and(|last| last.start_block == section.start_block) {
            kept.pop();
        }
        kept.push(section);
    }
    if let Some(first) = kept.first_mut() {
        first.start_block = 0;
    }
    s.sections = kept;
}

/// Moves every anchor in `from` paragraph at `offset >= at` (starts) or `> at` (ends) to `to`, shifted by `delta`.
fn move_anchors(s: &mut State, from: u64, at: usize, to: u64, shift: impl Fn(usize) -> usize, keep_equal: bool) {
    let mv = |p: &mut Position, start: bool| {
        if p.paragraph == from && (p.offset > at || (p.offset == at && start && !keep_equal)) {
            p.paragraph = to;
            p.offset = shift(p.offset);
        }
    };
    for c in &mut s.comments {
        mv(&mut c.start, true);
        mv(&mut c.end, false);
    }
    for b in &mut s.bookmarks {
        mv(&mut b.start, true);
        mv(&mut b.end, false);
    }
    for n in &mut s.footnotes {
        mv(&mut n.at, true);
    }
}

/// Where a paragraph lives: a body block or a paragraph of a table cell (block, row, column, paragraph index).
#[derive(Clone, Copy)]
enum Place {
    Body(usize),
    Cell(usize, usize, usize, usize),
}

fn place(s: &State, id: u64) -> Option<Place> {
    for (b, block) in s.blocks.iter().enumerate() {
        match block {
            Block::Paragraph(p) if p.id == id => return Some(Place::Body(b)),
            Block::Table(t) => {
                for (r, row) in t.rows.iter().enumerate() {
                    for (c, cell) in row.iter().enumerate() {
                        if let Some(k) = cell.paragraphs.iter().position(|p| p.id == id) {
                            return Some(Place::Cell(b, r, c, k));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn cell_mut(s: &mut State, b: usize, r: usize, c: usize) -> &mut Cell {
    let Block::Table(t) = &mut s.blocks[b] else { unreachable!() };
    &mut t.rows[r][c]
}

/// The two cell paragraphs' indexes when both are in the same table cell (`None` otherwise).
fn same_cell(s: &State, a: u64, b: u64) -> Option<(usize, usize, usize, usize, usize)> {
    match (place(s, a)?, place(s, b)?) {
        (Place::Cell(b1, r1, c1, k1), Place::Cell(b2, r2, c2, k2)) if (b1, r1, c1) == (b2, r2, c2) => {
            Some((b1, r1, c1, k1, k2))
        }
        _ => None,
    }
}

/// Splits a paragraph at `at` (body or table cell): the text after it moves into a new paragraph with the same
/// style, inserted after it (in the same cell for a cell paragraph). Returns the new paragraph's id.
pub fn split_paragraph(s: &mut State, paragraph: u64, at: usize) -> Result<u64, Error> {
    check_text_editable(s, paragraph)?;
    let where_ = place(s, paragraph).ok_or_else(|| Error::Invalid("paragraph not found".into()))?;
    let new_id = allocate_id(s)?;
    let p = match where_ {
        Place::Body(index) => {
            let Block::Paragraph(p) = &mut s.blocks[index] else { unreachable!() };
            p
        }
        Place::Cell(b, r, c, k) => &mut cell_mut(s, b, r, c).paragraphs[k],
    };
    let all = text(p);
    checked_range(&all, &(at..at))?;
    let length = all.len();
    let tail_style = style_at(p, at);
    let head_style = p.runs.first().map(|r| r.style.clone()).unwrap_or_default();
    let mut head = Vec::new();
    let mut tail = Vec::new();
    let mut pos = 0;
    for run in &p.runs {
        let cut = at.saturating_sub(pos).min(run.text.len());
        if cut > 0 {
            let mut r = run.clone();
            r.text = run.text[..cut].into();
            head.push(r);
        }
        if cut < run.text.len() {
            let mut r = run.clone();
            r.text = run.text[cut..].into();
            tail.push(r);
        }
        pos += run.text.len();
    }
    if head.is_empty() {
        head.push(Run { text: String::new(), style: head_style, link: None });
    }
    if tail.is_empty() {
        tail.push(Run { text: String::new(), style: tail_style, link: None });
    }
    let mut next = Paragraph { id: new_id, style: p.style.clone(), runs: tail };
    p.runs = head;
    normalize_runs(p);
    normalize_runs(&mut next);
    match where_ {
        Place::Body(index) => {
            s.blocks.insert(index + 1, Block::Paragraph(next));
            shift_sections_for_insert(s, index + 1);
        }
        Place::Cell(b, r, c, k) => cell_mut(s, b, r, c).paragraphs.insert(k + 1, next),
    }
    move_anchors(s, paragraph, at, new_id, |o| o - at, at >= length);
    Ok(new_id)
}

/// Inserts a new body paragraph at block `index`; returns its id.
pub fn insert_paragraph(s: &mut State, index: usize, style: ParagraphStyle, runs: Vec<Run>) -> Result<u64, Error> {
    if index > s.blocks.len() {
        return Err(Error::Invalid("insertion point outside the document".into()));
    }
    let id = allocate_id(s)?;
    let mut p = Paragraph { id, style, runs };
    if p.runs.iter().any(|r| r.text.contains(['\r', '\n', '\0'])) {
        return Err(Error::Invalid("line breaks start a new paragraph".into()));
    }
    normalize_runs(&mut p);
    insert_block(s, index, Block::Paragraph(p))?;
    Ok(id)
}

/// Insert an allocated block and keep the original section boundaries with their content.
pub fn insert_block(s: &mut State, index: usize, block: Block) -> Result<(), Error> {
    if index > s.blocks.len() {
        return Err(Error::Invalid("insertion point outside the document".into()));
    }
    s.blocks.insert(index, block);
    shift_sections_for_insert(s, index);
    Ok(())
}

fn block_paragraph_ids(block: &Block) -> Vec<u64> {
    match block {
        Block::Paragraph(p) => vec![p.id],
        Block::Table(t) => t.rows.iter().flatten().flat_map(|c| c.paragraphs.iter().map(|p| p.id)).collect(),
        _ => vec![],
    }
}

/// Removes block `index`. Comments and bookmarks anchored in it move to `to` (or are removed when `to` is None and
/// they are entirely inside); notes anchored in it are deleted with it.
pub fn remove_block(s: &mut State, index: usize, to: Option<Position>) -> Result<(), Error> {
    if index >= s.blocks.len() {
        return Err(Error::Invalid("block outside the document".into()));
    }
    if s.blocks.len() == 1 {
        return Err(Error::Invalid("a document keeps at least one paragraph".into()));
    }
    let ids = block_paragraph_ids(&s.blocks[index]);
    for id in &ids {
        check_text_editable(s, *id)?;
    }
    let inside = |p: &Position| ids.contains(&p.paragraph);
    s.footnotes.retain(|n| !inside(&n.at));
    match &to {
        Some(to) => {
            for c in &mut s.comments {
                for p in [&mut c.start, &mut c.end] {
                    if ids.contains(&p.paragraph) {
                        *p = to.clone();
                    }
                }
            }
            for b in &mut s.bookmarks {
                for p in [&mut b.start, &mut b.end] {
                    if ids.contains(&p.paragraph) {
                        *p = to.clone();
                    }
                }
            }
        }
        None => {
            s.comments.retain(|c| !(inside(&c.start) && inside(&c.end)));
            s.bookmarks.retain(|b| !(inside(&b.start) && inside(&b.end)));
            if s.comments.iter().any(|c| inside(&c.start) || inside(&c.end))
                || s.bookmarks.iter().any(|b| inside(&b.start) || inside(&b.end))
            {
                return Err(Error::Unsupported("a comment or bookmark continues outside the deleted paragraph".into()));
            }
        }
    }
    s.blocks.remove(index);
    shift_sections_for_removal(s, index);
    Ok(())
}

/// Deletes from `from` to `to` across body paragraphs (and anything between them, tables included); the rest of
/// the last paragraph joins the first.
pub fn delete_range(s: &mut State, from: &Position, to: &Position) -> Result<(), Error> {
    if from.paragraph == to.paragraph {
        let style = paragraph(s, from.paragraph).map(|p| style_at(p, from.offset)).unwrap_or_default();
        return replace_text(s, from.paragraph, from.offset..to.offset, "", style);
    }
    if let Some((b, r, c, first, last)) = same_cell(s, from.paragraph, to.paragraph) {
        return delete_in_cell(s, from, to, (b, r, c), first, last);
    }
    let first = body_index(s, from.paragraph).ok_or_else(|| Error::Invalid("body paragraph not found".into()))?;
    let last = body_index(s, to.paragraph).ok_or_else(|| Error::Invalid("body paragraph not found".into()))?;
    if first > last {
        return Err(Error::Invalid("the range ends before it starts".into()));
    }
    check_text_editable(s, from.paragraph)?;
    check_text_editable(s, to.paragraph)?;
    // Cut the end of the first paragraph and the start of the last one.
    let first_text = text(paragraph(s, from.paragraph).unwrap());
    let style = style_at(paragraph(s, from.paragraph).unwrap(), from.offset);
    replace_text(s, from.paragraph, from.offset..first_text.len(), "", style.clone())?;
    let last_style = paragraph(s, to.paragraph).map(|p| style_at(p, to.offset)).unwrap_or_default();
    replace_text(s, to.paragraph, 0..to.offset, "", last_style)?;
    // Blocks in between go; their anchors move to the join point.
    let join = Position { paragraph: from.paragraph, offset: from.offset };
    for _ in first + 1..last {
        remove_block(s, first + 1, Some(join.clone()))?;
    }
    // The rest of the last paragraph joins the first.
    let Block::Paragraph(tail) = s.blocks[first + 1].clone() else { unreachable!() };
    move_anchors(s, tail.id, 0, from.paragraph, |o| o + from.offset, false);
    for c in &mut s.comments {
        for p in [&mut c.start, &mut c.end] {
            if p.paragraph == tail.id {
                *p = join.clone();
            }
        }
    }
    for b in &mut s.bookmarks {
        for p in [&mut b.start, &mut b.end] {
            if p.paragraph == tail.id {
                *p = join.clone();
            }
        }
    }
    for n in &mut s.footnotes {
        if n.at.paragraph == tail.id {
            n.at = join.clone();
        }
    }
    let Block::Paragraph(head) = &mut s.blocks[first] else { unreachable!() };
    head.runs.extend(tail.runs);
    normalize_runs(head);
    s.blocks.remove(first + 1);
    shift_sections_for_removal(s, first + 1);
    Ok(())
}

/// `delete_range` between paragraphs of one table cell: the paragraphs between go and the rest of the last joins
/// the first. Anchors in removed text move to the join point.
fn delete_in_cell(
    s: &mut State,
    from: &Position,
    to: &Position,
    (b, r, c): (usize, usize, usize),
    first: usize,
    last: usize,
) -> Result<(), Error> {
    if first > last {
        return Err(Error::Invalid("the range ends before it starts".into()));
    }
    let ids: Vec<u64> = cell_mut(s, b, r, c).paragraphs[first..=last].iter().map(|p| p.id).collect();
    for id in &ids {
        check_text_editable(s, *id)?;
    }
    let first_text = text(paragraph(s, from.paragraph).unwrap());
    let style = style_at(paragraph(s, from.paragraph).unwrap(), from.offset);
    replace_text(s, from.paragraph, from.offset..first_text.len(), "", style)?;
    let last_style = paragraph(s, to.paragraph).map(|p| style_at(p, to.offset)).unwrap_or_default();
    replace_text(s, to.paragraph, 0..to.offset, "", last_style)?;
    let join = Position { paragraph: from.paragraph, offset: from.offset };
    let middle = &ids[1..ids.len() - 1];
    let tail = *ids.last().unwrap();
    move_anchors(s, tail, 0, from.paragraph, |o| o + from.offset, false);
    for p in s
        .comments
        .iter_mut()
        .flat_map(|c| [&mut c.start, &mut c.end])
        .chain(s.bookmarks.iter_mut().flat_map(|b| [&mut b.start, &mut b.end]))
        .chain(s.footnotes.iter_mut().map(|n| &mut n.at))
    {
        if p.paragraph == tail || middle.contains(&p.paragraph) {
            *p = join.clone();
        }
    }
    let cell = cell_mut(s, b, r, c);
    let tail_runs = cell.paragraphs[last].runs.clone();
    let head = &mut cell.paragraphs[first];
    head.runs.extend(tail_runs);
    normalize_runs(head);
    cell.paragraphs.drain(first + 1..=last);
    Ok(())
}

/// The smallest contiguous replacement between two UTF-8 strings, on character boundaries.
/// Keep runs and anchors outside this range when a platform editor submits a whole paragraph.
pub fn text_delta<'a>(before: &str, after: &'a str) -> (std::ops::Range<usize>, &'a str) {
    let start: usize = before.chars().zip(after.chars()).take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8()).sum();
    let tail: usize = before[start..].chars().rev().zip(after[start..].chars().rev())
        .take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum();
    (start..before.len() - tail, &after[start..after.len() - tail])
}

#[cfg(test)]
mod cell_and_highlight_tests {
    use super::*;

    fn run(text: &str) -> Run {
        Run { text: text.into(), style: TextStyle::default(), link: None }
    }

    fn table_doc() -> State {
        let mut s = RichDocument::new().snapshot();
        let cell = |id: u64, text: &str| Cell {
            paragraphs: vec![Paragraph { id, style: ParagraphStyle::default(), runs: vec![run(text)] }],
            row_span: 1,
            col_span: 1,
            border: None,
            fill: None,
        };
        s.blocks.push(Block::Table(Table { id: 50, rows: vec![vec![cell(51, "Hello world"), cell(52, "B")]], column_widths_twips: vec![2000, 2000] }));
        s.next_id = 100;
        s
    }

    fn cell_texts(s: &State) -> Vec<String> {
        let Some(Block::Table(t)) = s.blocks.iter().find(|b| matches!(b, Block::Table(_))) else { panic!() };
        t.rows[0][0].paragraphs.iter().map(text).collect()
    }

    #[test]
    fn cell_paragraphs_split_and_join_within_their_cell() {
        let mut s = table_doc();
        let blocks = s.blocks.len();
        let new = split_paragraph(&mut s, 51, 5).unwrap();
        assert_eq!(cell_texts(&s), ["Hello", " world"]);
        assert_eq!(s.blocks.len(), blocks);
        s.bookmarks.push(Bookmark { id: 90, name: "b".into(), start: Position { paragraph: new, offset: 3 }, end: Position { paragraph: new, offset: 6 } });
        delete_range(&mut s, &Position { paragraph: 51, offset: 5 }, &Position { paragraph: new, offset: 0 }).unwrap();
        assert_eq!(cell_texts(&s), ["Hello world"]);
        assert_eq!(s.bookmarks[0].start, Position { paragraph: 51, offset: 8 }, "anchors follow the joined text");
        // Paragraphs of different cells are not joined.
        assert!(delete_range(&mut s, &Position { paragraph: 51, offset: 0 }, &Position { paragraph: 52, offset: 0 }).is_err());
    }

    #[test]
    fn docx_keeps_named_highlights_and_shading_colours() {
        let mut d = RichDocument::new();
        d.transact(|s| {
            let Block::Paragraph(p) = &mut s.blocks[0] else { unreachable!() };
            let yellow = TextStyle { highlight: Some(0xFFFF00), ..TextStyle::default() };
            let peach = TextStyle { highlight: Some(0xFFD8B0), ..TextStyle::default() };
            p.runs = vec![
                Run { text: "named ".into(), style: yellow, link: None },
                Run { text: "shaded".into(), style: peach, link: None },
            ];
            Ok(())
        })
        .unwrap();
        let bytes = d.encode(Format::Docx).unwrap();
        let again = RichDocument::decode(&bytes, Format::Docx).unwrap();
        let Block::Paragraph(p) = &again.state().blocks[0] else { panic!() };
        let colours: Vec<Option<u32>> = p.runs.iter().map(|r| r.style.highlight).collect();
        assert_eq!(colours, [Some(0xFFFF00), Some(0xFFD8B0)]);
    }
}
