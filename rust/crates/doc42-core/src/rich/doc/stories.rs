//! The stories after the main text ([MS-DOC] 2.3): footnotes, headers and footers, comments, endnotes and text
//! boxes. Each is read with the main text's formatting rules into paragraphs; references into the main text
//! become events that the main story resolves to positions (`Tag`), text boxes it places (`Event::Frame`) or
//! floating pictures and shapes it anchors (`Event::Draw`). Text boxes whose OfficeArt shape is found become text-box
//! shapes; the others framed tables.
use super::sprm::{i16_at, u16_at, u32_at};
use super::drawing::{self, Art, Drawn};
use super::{
    bad, slice, story, Builder, Char, Event, Fib, Reader, Tag, GRP_XST_ATN_OWNERS, PLCFAND_REF, PLCFAND_TXT,
    PLCFEND_REF, PLCFEND_TXT, PLCFFND_REF, PLCFFND_TXT, PLCFTXBX_TXT, PLCF_ATN_BKF, PLCF_ATN_BKL, PLCF_HDD,
    PLCF_HDRTXBX_TXT, PLCF_TXBX_BKD, PLCF_TXBX_HDR_BKD, PLC_SPA_HDR, PLC_SPA_MOM, STTBF_ATN_BKMK,
};
use crate::rich::{
    Annotation, Block, Error, Field, FieldKind, Footnote, HeaderVariants, PageSettings, Paragraph, ParagraphStyle,
    Position, Run, State, TextStyle,
};

/// A story's paragraphs and the marks placed in them.
type StoryText = (Vec<Paragraph>, Vec<(Tag, Position)>);
/// The `Event::Draw` events of a header story and the drawings they name.
type HeaderDrawings<'a> = (&'a [(u32, Event)], &'a [Drawn]);

/// Notes, comments or text boxes read at most of each kind.
const MAX_ENTRIES: usize = 100_000;

struct Note {
    paragraphs: Vec<Paragraph>,
    endnote: bool,
    citation: Option<String>,
}

struct Comment {
    author: String,
    initials: Option<String>,
    text: String,
}

pub(super) struct Stories {
    /// The next free block, paragraph or annotation ID.
    pub next_id: u64,
    /// Events of the main text, sorted by character position.
    pub events: Vec<(u32, Event)>,
    /// Text boxes (paragraphs and width) until the main text places them.
    pub frames: Vec<Option<(Vec<Paragraph>, u32)>>,
    /// Floating pictures and shapes of the main and header documents, by `Event::Draw` index.
    pub drawings: Vec<Drawn>,
    /// Pictures and shapes placed in header and footer paragraphs, by anchor paragraph.
    pub drawn: Vec<(u64, Drawn)>,
    /// `Event::Draw` events of the header document, at text-stream positions.
    header_events: Vec<(u32, Event)>,
    /// Each section's default header and footer and its first-page and even-page ones.
    headers: Vec<(Vec<Paragraph>, Vec<Paragraph>, HeaderVariants)>,
    header_fields: Vec<(Tag, Position)>,
    notes: Vec<Note>,
    comments: Vec<Comment>,
}

/// A PLC with `size`-byte data elements: n + 1 character positions and n elements.
pub(super) fn plc(table: &[u8], pair: (u32, u32), size: usize) -> Option<(Vec<u32>, &[u8])> {
    let plc = slice(table, pair).filter(|p| p.len() >= 4)?;
    let n = ((plc.len() - 4) / (4 + size)).min(MAX_ENTRIES);
    let cps = (0..=n).map(|i| u32_at(plc, i * 4)).collect::<Option<Vec<_>>>()?;
    Some((cps, plc.get(4 * (n + 1)..4 * (n + 1) + n * size)?))
}

/// A text box story: the shape id its FTXBXS names and the paragraphs of each linked box it runs through (None once
/// a shape took them, or for a reusable slot).
struct BoxStory {
    lid: u32,
    parts: Vec<Option<Vec<Paragraph>>>,
}

/// The paragraphs of the text box the shape `spid` with text id `txid` shows: the story lTxid names (its high
/// word is the 1-based story index; its low word the box's place in a chain of linked boxes) or the one whose
/// FTXBXS names the shape.
fn take_box(list: &mut [BoxStory], spid: u32, txid: Option<u32>) -> Option<Vec<Paragraph>> {
    let part = txid.map_or(0, |t| (t & 0xFFFF) as usize);
    let index = match txid {
        Some(t) => Some((t >> 16) as usize).filter(|i| *i > 0).map(|i| i - 1),
        None => None,
    }
    .filter(|i| list.get(*i).is_some_and(|b| b.parts.get(part).is_some_and(Option::is_some)))
    .or_else(|| list.iter().position(|b| part == 0 && b.lid == spid && b.parts[0].is_some()))?;
    list[index].parts.get_mut(part)?.take()
}

/// Character positions only (PlcffndTxt, PlcfandTxt, PlcfHdd, PlcfAtnBkl).
fn positions(table: &[u8], pair: (u32, u32)) -> Vec<u32> {
    let Some(plc) = slice(table, pair) else { return Vec::new() };
    (0..(plc.len() / 4).min(MAX_ENTRIES + 2)).filter_map(|i| u32_at(plc, i * 4)).collect()
}

/// An Xst (a 16-bit count, then UTF-16 units) at `at`, and the offset after it.
fn xst(bytes: &[u8], at: usize) -> Option<(String, usize)> {
    let count = u16_at(bytes, at)? as usize;
    let units = (0..count).map(|i| u16_at(bytes, at + 2 + i * 2)).collect::<Option<Vec<_>>>()?;
    let text: String = char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')).filter(|c| !c.is_control()).collect();
    Some((text, at + 2 + count * 2))
}

fn paragraph_text(p: &Paragraph) -> String {
    p.runs.iter().map(|r| r.text.as_str()).collect()
}

impl Stories {
    /// Paragraphs of the text-stream range `start..end` (tables become their cells' paragraphs; inline pictures
    /// are dropped) and the marks placed in them. `drawings` are the events and drawings of a header story; the
    /// pictures and shapes they anchor go to `self.drawn`.
    fn paragraphs(
        &mut self,
        r: &mut Reader,
        chars: &[Char],
        (start, end): (u32, u32),
        header_fields: bool,
        drawings: Option<HeaderDrawings>,
    ) -> Result<StoryText, Error> {
        let Some(range) = chars.get(start as usize..end as usize).filter(|c| !c.is_empty()) else {
            return Ok((Vec::new(), Vec::new()));
        };
        let mut b = Builder::new(self.next_id);
        let (events, drawings) = drawings.unwrap_or((&[], &[]));
        story(r, &mut b, range, start, events, &mut [], drawings, header_fields)?;
        self.next_id = b.next_id;
        self.drawn.append(&mut b.drawn);
        let mut out = Vec::new();
        for block in b.blocks {
            match block {
                Block::Paragraph(p) => out.push(p),
                Block::Table(t) => out.extend(t.rows.into_iter().flatten().flat_map(|c| c.paragraphs)),
                Block::Image(_) | Block::SectionBreak => {}
            }
        }
        Ok((out, b.placed))
    }

    fn empty_paragraph(&mut self) -> Paragraph {
        let id = self.next_id;
        self.next_id += 1;
        Paragraph {
            id,
            style: ParagraphStyle::default(),
            runs: vec![Run { text: String::new(), style: TextStyle::default(), link: None }],
        }
    }

    pub(super) fn read(
        r: &mut Reader,
        chars: &[Char],
        table: &[u8],
        fib: &Fib,
        sections: &[super::SectionInfo],
        art: Option<&Art>,
    ) -> Result<Self, Error> {
        let page = &sections[0].page;
        let mut s = Self {
            next_id: 1,
            events: Vec::new(),
            frames: Vec::new(),
            drawings: Vec::new(),
            drawn: Vec::new(),
            header_events: Vec::new(),
            headers: Vec::new(),
            header_fields: Vec::new(),
            notes: Vec::new(),
            comments: Vec::new(),
        };
        // A story `from..to` of story kind `kind`, as text-stream positions, when it lies within that story.
        let range = |kind: usize, from: u32, to: u32| {
            (from < to && to <= fib.ccp[kind]).then(|| (fib.story_start(kind) + from, fib.story_start(kind) + to))
        };
        // Drawings first: the headers read next place theirs.
        s.read_drawings(r, chars, table, fib, page, &range, art)?;
        s.read_headers(r, chars, table, fib, sections, &range)?;
        s.read_notes(r, chars, table, fib, &range)?;
        s.read_comments(r, chars, table, fib, &range)?;
        s.events.sort_by_key(|e| e.0);
        Ok(s)
    }

    /// PlcfHdd: six note separator stories, then six stories per section (even and odd header, even and odd
    /// footer, first-page header and footer). A section without one of its own takes the previous section's. The
    /// default header is the odd-page one, or the even-page one when that is all a section has.
    fn read_headers(
        &mut self,
        r: &mut Reader,
        chars: &[Char],
        table: &[u8],
        fib: &Fib,
        sections: &[super::SectionInfo],
        range: &dyn Fn(usize, u32, u32) -> Option<(u32, u32)>,
    ) -> Result<(), Error> {
        let hdd = positions(table, fib.get(PLCF_HDD));
        let events = std::mem::take(&mut self.header_events);
        let drawings = std::mem::take(&mut self.drawings);
        let story = |k: usize| range(1, *hdd.get(k)?, *hdd.get(k + 1)?);
        // The story each of the six kinds uses in the section being read (inherited when the section has none).
        let mut current: [Option<(u32, u32)>; 6] = [None; 6];
        for (index, section) in sections.iter().enumerate() {
            for (kind, slot) in current.iter_mut().enumerate() {
                if let Some(span) = story(6 + 6 * index + kind) {
                    *slot = Some(span);
                }
            }
            let mut read = |span: Option<(u32, u32)>| -> Result<Option<Vec<Paragraph>>, Error> {
                let Some(span) = span else { return Ok(None) };
                let (paragraphs, marks) = self.paragraphs(r, chars, span, true, Some((&events, &drawings)))?;
                let fields: Vec<_> =
                    marks.into_iter().filter(|(t, _)| matches!(t, Tag::Page(_) | Tag::Pages(_) | Tag::Field(..))).collect();
                if fields.is_empty() && paragraphs.iter().all(|p| paragraph_text(p).trim().is_empty()) {
                    return Ok(None);
                }
                self.header_fields.extend(fields);
                Ok(Some(paragraphs))
            };
            let [even_header, odd_header, even_footer, odd_footer, first_header, first_footer] = current;
            let header = read(odd_header.or(even_header))?.unwrap_or_default();
            let footer = read(odd_footer.or(even_footer))?.unwrap_or_default();
            let mut variants = HeaderVariants { title_page: section.title_page, ..HeaderVariants::default() };
            if section.title_page {
                variants.first_header = read(first_header)?;
                variants.first_footer = read(first_footer)?;
            }
            if odd_header.is_some() {
                variants.even_header = read(even_header)?;
            }
            if odd_footer.is_some() {
                variants.even_footer = read(even_footer)?;
            }
            self.headers.push((header, footer, variants));
        }
        self.drawings = drawings;
        Ok(())
    }

    /// PlcffndRef/PlcfendRef give each note's reference in the main text, PlcffndTxt/PlcfendTxt its text.
    fn read_notes(
        &mut self,
        r: &mut Reader,
        chars: &[Char],
        table: &[u8],
        fib: &Fib,
        range: &dyn Fn(usize, u32, u32) -> Option<(u32, u32)>,
    ) -> Result<(), Error> {
        for (endnote, refs, texts, kind) in [(false, PLCFFND_REF, PLCFFND_TXT, 0), (true, PLCFEND_REF, PLCFEND_TXT, 4)] {
            let Some((cps, _)) = plc(table, fib.get(refs), 2) else { continue };
            let texts = positions(table, fib.get(texts));
            for (i, &cp) in cps.iter().take(cps.len() - 1).enumerate() {
                let Some(reference) = chars.get(cp as usize).filter(|_| cp < fib.ccp_text) else { continue };
                let mut paragraphs = match (texts.get(i), texts.get(i + 1)) {
                    (Some(&from), Some(&to)) => match range(kind, from, to) {
                        Some(span) => self.paragraphs(r, chars, span, false, None)?.0,
                        None => Vec::new(),
                    },
                    _ => Vec::new(),
                };
                if paragraphs.is_empty() {
                    paragraphs.push(self.empty_paragraph());
                }
                // An automatically numbered note's reference is the 0x02 character; any other is its own mark.
                let citation = (reference.unit != 0x02)
                    .then(|| char::from_u32(u32::from(reference.unit)).filter(|c| !c.is_control()).map(String::from))
                    .flatten();
                if citation.is_some() {
                    self.events.push((cp, Event::Skip));
                }
                self.events.push((cp, Event::Mark(Tag::Note(self.notes.len()))));
                self.notes.push(Note { paragraphs, endnote, citation });
            }
        }
        Ok(())
    }

    /// PlcfandRef (ATRDPre10: initials, author index, range bookmark tag), PlcfandTxt, the authors
    /// (GrpXstAtnOwners) and the commented ranges (SttbfAtnBkmk, PlcfAtnBkf, PlcfAtnBkl).
    fn read_comments(
        &mut self,
        r: &mut Reader,
        chars: &[Char],
        table: &[u8],
        fib: &Fib,
        range: &dyn Fn(usize, u32, u32) -> Option<(u32, u32)>,
    ) -> Result<(), Error> {
        let Some((cps, records)) = plc(table, fib.get(PLCFAND_REF), 30) else { return Ok(()) };
        let texts = positions(table, fib.get(PLCFAND_TXT));
        let mut owners = Vec::new();
        if let Some(group) = slice(table, fib.get(GRP_XST_ATN_OWNERS)) {
            let mut at = 0;
            while at < group.len() && owners.len() < MAX_ENTRIES {
                let Some((name, next)) = xst(group, at) else { break };
                owners.push(name);
                at = next;
            }
        }
        // Range bookmarks: the tag of each (ATNBE extra data) and its start and end positions.
        let mut tags = Vec::new();
        if let Some(sttb) = slice(table, fib.get(STTBF_ATN_BKMK)).filter(|t| u16_at(t, 0) == Some(0xFFFF)) {
            let count = u16_at(sttb, 2).unwrap_or(0) as usize;
            let extra = u16_at(sttb, 4).unwrap_or(0) as usize;
            let mut at = 6;
            for _ in 0..count {
                let Some(cch) = u16_at(sttb, at) else { break };
                at += 2 + cch as usize * 2;
                tags.push(if extra >= 6 { u32_at(sttb, at + 2) } else { None });
                at += extra;
            }
        }
        let (starts, firsts) = plc(table, fib.get(PLCF_ATN_BKF), 4).unwrap_or_default();
        let ends = positions(table, fib.get(PLCF_ATN_BKL));
        let bookmark = |tag: i32| -> Option<(u32, u32)> {
            let j = tags.iter().position(|t| *t == Some(tag as u32))?;
            let start = *starts.get(j).filter(|_| j + 1 < starts.len())?;
            let end = *ends.get(u16_at(firsts, j * 4)? as usize)?;
            (start <= end && end <= fib.ccp_text).then_some((start, end))
        };
        for (i, &cp) in cps.iter().take(cps.len() - 1).enumerate() {
            if cp >= fib.ccp_text || cp as usize >= chars.len() {
                continue;
            }
            let record = &records[i * 30..i * 30 + 30];
            let initials = xst(record, 0).map(|(t, _)| t).filter(|t| !t.is_empty() && t.chars().count() <= 9);
            let author = i16_at(record, 20)
                .and_then(|n| owners.get(usize::try_from(n).ok()?))
                .cloned()
                .unwrap_or_default();
            let tag = i32::from_le_bytes(record[26..30].try_into().unwrap());
            let text = match (texts.get(i), texts.get(i + 1)) {
                (Some(&from), Some(&to)) => match range(3, from, to) {
                    Some(span) => self.paragraphs(r, chars, span, false, None)?.0.iter().map(paragraph_text).collect::<Vec<_>>(),
                    None => Vec::new(),
                },
                _ => Vec::new(),
            };
            let n = self.comments.len();
            let (start, end) = (tag != -1).then(|| bookmark(tag)).flatten().unwrap_or((cp, cp));
            self.events.push((start, Event::Mark(Tag::CommentStart(n))));
            self.events.push((end, Event::Mark(Tag::CommentEnd(n))));
            self.comments.push(Comment { author, initials, text: text.join("\n").trim_end_matches('\n').to_owned() });
        }
        Ok(())
    }

    /// The floating pictures and shapes of the main document (PlcSpaMom) and the header document (PlcSpaHdr), and
    /// the text boxes (PlcftxbxTxt, PlcfHdrtxbxTxt; FTXBXS: the shape ID of each). A text box is the text of the
    /// shape whose lTxid names it (or whose id the FTXBXS gives); a main-document text box without one follows its
    /// anchor paragraph as a framed table as wide as its FSPA.
    #[allow(clippy::too_many_arguments)]
    fn read_drawings(
        &mut self,
        r: &mut Reader,
        chars: &[Char],
        table: &[u8],
        fib: &Fib,
        page: &PageSettings,
        range: &dyn Fn(usize, u32, u32) -> Option<(u32, u32)>,
        art: Option<&Art>,
    ) -> Result<(), Error> {
        // Each text box story, split among its linked boxes at the break descriptors (PlcfTxbxBkd,
        // PlcfTxbxHdrBkd: one Tbkd per piece, whose first field is the story's index).
        let mut boxes: [Vec<BoxStory>; 2] = [Vec::new(), Vec::new()];
        let lists = [(PLCFTXBX_TXT, PLCF_TXBX_BKD, 5), (PLCF_HDRTXBX_TXT, PLCF_TXBX_HDR_BKD, 6)];
        for (list, (pair, breaks, kind)) in boxes.iter_mut().zip(lists) {
            let Some((cps, records)) = plc(table, fib.get(pair), 22) else { continue };
            let breaks = plc(table, fib.get(breaks), 6);
            for i in 0..cps.len() - 1 {
                let record = &records[i * 22..i * 22 + 22];
                let lid = u32_at(record, 14).unwrap_or(0);
                // A reusable (deleted) text box has no text.
                if u16_at(record, 8) != Some(0) {
                    list.push(BoxStory { lid, parts: vec![None] });
                    continue;
                }
                let (start, end) = (cps[i], cps[i + 1]);
                let mut pieces: Vec<(u32, u32)> = match &breaks {
                    Some((at, tbkd)) => (0..at.len() - 1)
                        .filter(|k| i16_at(tbkd, k * 6).is_some_and(|n| n as usize == i))
                        .map(|k| (at[k].clamp(start, end), at[k + 1].clamp(start, end)))
                        .filter(|(a, b)| a < b)
                        .collect(),
                    None => Vec::new(),
                };
                if pieces.len() < 2 {
                    pieces = vec![(start, end)];
                }
                let mut parts = Vec::with_capacity(pieces.len());
                for (a, b) in pieces {
                    parts.push(match range(kind, a, b) {
                        Some(span) => Some(self.paragraphs(r, chars, span, false, None)?.0),
                        None => None,
                    });
                }
                list.push(BoxStory { lid, parts });
            }
        }
        let main = drawing::anchors(table, fib.get(PLC_SPA_MOM));
        if let Some(art) = art {
            let header = drawing::anchors(table, fib.get(PLC_SPA_HDR));
            for (anchors, story, list) in [(&main, 0, 0), (&header, 1, 1)] {
                let (base, length) = if story == 0 { (0, fib.ccp_text) } else { (fib.story_start(1), fib.ccp[1]) };
                for fspa in anchors.iter().filter(|f| f.cp < length) {
                    if self.drawings.len() >= MAX_ENTRIES {
                        break;
                    }
                    let mut text = |spid: u32, txid: Option<u32>| take_box(&mut boxes[list], spid, txid);
                    for mut drawn in art.drawn(fspa, &mut text) {
                        // WordArt makes its own paragraph.
                        if let Drawn::Shape(shape) = &mut drawn {
                            for p in shape.paragraphs.iter_mut().filter(|p| p.id == 0) {
                                p.id = self.next_id;
                                self.next_id += 1;
                            }
                        }
                        let event = (base + fspa.cp, Event::Draw(self.drawings.len()));
                        if story == 0 {
                            self.events.push(event);
                        } else {
                            self.header_events.push(event);
                        }
                        self.drawings.push(drawn);
                    }
                }
            }
            self.header_events.sort_by_key(|e| e.0);
        }
        let content = page.width_twips.saturating_sub(page.margin_left + page.margin_right).max(720);
        for BoxStory { lid, parts } in std::mem::take(&mut boxes[0]) {
            // Pieces no linked box took stay with the first.
            let Some(mut paragraphs) = parts[0].clone() else { continue };
            parts.into_iter().skip(1).flatten().for_each(|p| paragraphs.extend(p));
            let Some(fspa) = main.iter().find(|f| f.spid == lid) else { continue };
            if fspa.cp >= fib.ccp_text || paragraphs.iter().all(|p| paragraph_text(p).trim().is_empty()) {
                continue;
            }
            let width = u32::try_from(fspa.width()).ok().filter(|w| *w > 0).unwrap_or(content);
            self.events.push((fspa.cp, Event::Frame(self.frames.len())));
            self.frames.push(Some((paragraphs, width.clamp(720, content))));
        }
        Ok(())
    }

    /// Puts the stories into the decoded document once the main text has placed its marks.
    /// `order` names the section of the file each section of `state` is.
    pub(super) fn finish(self, state: &mut State, placed: Vec<(Tag, Position)>, order: &[usize]) -> Result<(), Error> {
        let mut at = std::collections::HashMap::new();
        let mut body_fields = Vec::new();
        for (tag, position) in placed {
            if let Tag::Field(kind, _) = tag {
                body_fields.push((super::field_kind(kind), position));
                continue;
            }
            at.entry(tag).or_insert(position);
        }
        let mut id = || {
            let id = state.next_id;
            state.next_id += 1;
            id
        };
        let mut fields = Vec::new();
        for (tag, position) in self.header_fields {
            let kind = match tag {
                Tag::Pages(format) => super::page_kind(true, format),
                Tag::Page(format) => super::page_kind(false, format),
                Tag::Field(kind, _) => super::field_kind(kind),
                _ => FieldKind::PageNumber,
            };
            fields.push(Field { id: id(), at: position, kind });
        }
        for (kind, position) in body_fields {
            fields.push(Field { id: id(), at: position, kind });
        }
        let mut notes = Vec::new();
        for (n, note) in self.notes.into_iter().enumerate() {
            if let Some(position) = at.get(&Tag::Note(n)) {
                notes.push(Footnote {
                    id: id(),
                    at: position.clone(),
                    paragraphs: note.paragraphs,
                    endnote: note.endnote,
                    citation: note.citation,
                });
            }
        }
        let mut comments = Vec::new();
        for (n, comment) in self.comments.into_iter().enumerate() {
            let Some(end) = at.get(&Tag::CommentEnd(n)) else { continue };
            let start = at.get(&Tag::CommentStart(n)).unwrap_or(end);
            comments.push(Annotation {
                id: id(),
                start: start.clone(),
                end: end.clone(),
                author: comment.author,
                text: comment.text,
                resolved: false,
                date: None,
                initials: comment.initials,
            });
        }
        if state.next_id == 0 {
            return Err(bad("identifier overflow"));
        }
        let mut headers: Vec<Option<_>> = self.headers.into_iter().map(Some).collect();
        let mut used = std::collections::HashSet::new();
        for (k, source) in order.iter().enumerate() {
            let Some((header, footer, variants)) = headers.get_mut(*source).and_then(Option::take) else { continue };
            used.insert(*source);
            state.sections[k].header = header;
            state.sections[k].footer = footer;
            if !variants.is_empty() {
                state.layout.section_headers.insert(k, variants);
            }
        }
        // Headers of sections that hold no blocks are not kept, nor their fields.
        let kept: std::collections::HashSet<u64> = state
            .sections
            .iter()
            .flat_map(|s| s.header.iter().chain(&s.footer))
            .chain(state.layout.paragraphs())
            .map(|p| p.id)
            .collect();
        let body: std::collections::HashSet<u64> = state
            .blocks
            .iter()
            .flat_map(|b| match b {
                Block::Paragraph(p) => vec![p.id],
                Block::Table(t) => t.rows.iter().flatten().flat_map(|c| c.paragraphs.iter().map(|p| p.id)).collect(),
                _ => vec![],
            })
            .collect();
        fields.retain(|f| kept.contains(&f.at.paragraph) || body.contains(&f.at.paragraph));
        state.fields = fields;
        state.footnotes = notes;
        state.comments = comments;
        Ok(())
    }
}
