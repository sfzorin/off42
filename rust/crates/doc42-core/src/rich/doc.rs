//! Word 97–2003 binary documents (.doc, [MS-DOC]): read only.
//!
//! The main document text comes from the piece table; character and paragraph properties from the CHPX/PAPX
//! FKPs over the stylesheet; tables from cell/row marks; inline PNG/JPEG and EMF/WMF pictures from the Data
//! stream; the page from the first section. The other stories of the text stream are read too (`stories`): the
//! sections with their pages and their default, first-page and even-page headers and footers (a section without
//! its own takes the previous section's), PAGE/NUMPAGES and DATE/TIME/document-property fields, footnotes and
//! endnotes, comments with their authors and ranges, and repeated table header rows (sprmTTableHeader). Floating
//! pictures and drawn shapes come from the OfficeArt drawings (`drawing`) through their anchors in the main and
//! header documents: a picture anchored in the body becomes an image block before its paragraph with its position,
//! wrapping and crop in `State::layout`; one anchored elsewhere an anchored picture; rectangles, ellipses, lines and
//! text boxes (with their paragraphs) become layout shapes with their fill, gradient, outline, dash and arrowheads.
//! A text box whose shape cannot be found becomes a framed one-cell table after the paragraph that anchors it.
//! Other preset shapes (rounded rectangles, triangles, polygons, stars, block arrows…) keep their geometry; WordArt
//! becomes a text box with its styled text; pattern, texture and picture fills become their average colour; linked
//! text boxes split their story at the break descriptors (PlcfTxbxBkd). An embedded OLE object (sprmCFOle2) shows the
//! preview picture its ObjectPool storage keeps. Header text boxes without a shape are not read.
mod cfb;
mod drawing;
mod picture;
mod props;
mod sprm;
mod stories;
#[cfg(test)]
mod tests;

use super::{
    Alignment, Block, Border, Cell, Error, Image, ListMarker, PageSettings, Paragraph, ParagraphStyle, Position, Run,
    State, Table, TextStyle, MAX_BLOCKS,
};
use props::{Chp, Lists, Pap, Styles};
use sprm::{u16_at, u32_at};

/// Characters of main document text read at most (each also needs at least one byte of the file).
const MAX_CHARS: u32 = 4_000_000;
/// Formatting runs read from all FKPs together.
const MAX_RUNS: usize = 1_000_000;
/// Paragraphs and text runs built in all (body and table cells); far more would exceed the document size limit.
const MAX_ITEMS: usize = 500_000;

fn bad(what: &str) -> Error {
    Error::Invalid(format!("Word document: {what}"))
}

struct Fib {
    ccp_text: u32,
    /// Lengths of the stories after the main text, in text-stream order: footnotes, headers, macros, comments,
    /// endnotes, text boxes and header text boxes.
    ccp: [u32; 7],
    fc_lcb: Vec<(u32, u32)>,
    table_name: &'static str,
}

impl Fib {
    fn read(word: &[u8]) -> Result<Self, Error> {
        let ident = u16_at(word, 0);
        let n_fib = u16_at(word, 2).ok_or_else(|| bad("FIB"))?;
        // Word 6 and Word 95 write 0xA5DC; Word 97 and later 0xA5EC with nFib 0x00C1 (0x00C0 in some betas).
        if ident == Some(0xA5DC) || (ident == Some(0xA5EC) && n_fib < 0x00C0) {
            return Err(Error::Unsupported("Word 6/95 documents are not supported".into()));
        }
        if ident != Some(0xA5EC) {
            return Err(bad("missing Word signature"));
        }
        let flags = u16_at(word, 10).ok_or_else(|| bad("FIB"))?;
        if flags & 0x0100 != 0 {
            return Err(Error::Unsupported("encrypted Word document".into()));
        }
        let csw = u16_at(word, 32).ok_or_else(|| bad("FIB"))? as usize;
        let lw_count_at = 34 + csw * 2;
        let cslw = u16_at(word, lw_count_at).ok_or_else(|| bad("FIB"))? as usize;
        let lw = lw_count_at + 2;
        if cslw < 4 {
            return Err(bad("FIB"));
        }
        let ccp_text = u32_at(word, lw + 12).ok_or_else(|| bad("FIB"))?;
        let mut ccp = [0u32; 7];
        for (i, value) in ccp.iter_mut().enumerate() {
            if cslw > 4 + i {
                *value = u32_at(word, lw + 16 + i * 4).unwrap_or(0);
            }
        }
        // Stories that cannot all be read are ignored; the main text is still read (or refused) on its own.
        if u64::from(ccp_text) + ccp.iter().map(|v| u64::from(*v)).sum::<u64>() + 1 > u64::from(MAX_CHARS) {
            ccp = [0; 7];
        }
        let fc_count_at = lw + cslw * 4;
        let count = u16_at(word, fc_count_at).ok_or_else(|| bad("FIB"))? as usize;
        let fc_lcb = (0..count)
            .map_while(|i| {
                let at = fc_count_at + 2 + i * 8;
                Some((u32_at(word, at)?, u32_at(word, at + 4)?))
            })
            .collect();
        Ok(Self {
            ccp_text,
            ccp,
            fc_lcb,
            table_name: if flags & 0x0200 != 0 { "1Table" } else { "0Table" },
        })
    }
    /// First character position of story `story` (an index into `ccp`) in the text stream.
    fn story_start(&self, story: usize) -> u32 {
        self.ccp_text + self.ccp[..story].iter().sum::<u32>()
    }
    /// All characters of the text stream: the stories, and a final paragraph mark when there is more than the main
    /// text.
    fn total(&self) -> u32 {
        let others: u32 = self.ccp.iter().sum();
        self.ccp_text + others + u32::from(others > 0)
    }
    /// FibRgFcLcb97 pair `index`; (0, 0) when the FIB is shorter.
    fn get(&self, index: usize) -> (u32, u32) {
        self.fc_lcb.get(index).copied().unwrap_or((0, 0))
    }
}

const STSHF: usize = 1;
const PLCFFND_REF: usize = 2;
const PLCFFND_TXT: usize = 3;
const PLCFAND_REF: usize = 4;
const PLCFAND_TXT: usize = 5;
const PLCF_SED: usize = 6;
const PLCF_HDD: usize = 11;
const DOP: usize = 31;
const GRP_XST_ATN_OWNERS: usize = 36;
const STTBF_ATN_BKMK: usize = 37;
const PLC_SPA_MOM: usize = 40;
const PLC_SPA_HDR: usize = 41;
const DGG_INFO: usize = 50;
const PLCF_TXBX_BKD: usize = 57;
const PLCF_HDRTXBX_TXT: usize = 58;
const PLCF_TXBX_HDR_BKD: usize = 59;
const PLCF_ATN_BKF: usize = 42;
const PLCF_ATN_BKL: usize = 43;
const PLCFEND_REF: usize = 46;
const PLCFEND_TXT: usize = 47;
const PLCFTXBX_TXT: usize = 56;
const PLCF_BTE_CHPX: usize = 12;
const PLCF_BTE_PAPX: usize = 13;
const STTBF_FFN: usize = 15;
const CLX: usize = 33;
const PLF_LST: usize = 73;
const PLF_LFO: usize = 74;

fn slice(stream: &[u8], (fc, lcb): (u32, u32)) -> Option<&[u8]> {
    stream.get(fc as usize..(fc as usize).checked_add(lcb as usize)?)
}

/// One character of main document text with the file position its properties are indexed by.
#[derive(Clone, Copy)]
struct Char {
    unit: u16,
    fc: u32,
}

fn text(word: &[u8], table: &[u8], fib: &Fib) -> Result<Vec<Char>, Error> {
    if fib.ccp_text > MAX_CHARS {
        return Err(Error::Limit);
    }
    let total = fib.total();
    let clx = slice(table, fib.get(CLX)).filter(|c| !c.is_empty()).ok_or_else(|| bad("missing piece table"))?;
    let mut at = 0usize;
    let plc = loop {
        match clx.get(at) {
            Some(1) => {
                let cb = sprm::i16_at(clx, at + 1).ok_or_else(|| bad("Clx"))?;
                at += 3 + usize::try_from(cb).map_err(|_| bad("Clx"))?;
            }
            Some(2) => {
                let lcb = u32_at(clx, at + 1).ok_or_else(|| bad("Clx"))? as usize;
                break clx.get(at + 5..(at + 5).saturating_add(lcb)).ok_or_else(|| bad("piece table"))?;
            }
            _ => return Err(bad("Clx")),
        }
    };
    if plc.len() < 16 || (plc.len() - 4) % 12 != 0 {
        return Err(bad("piece table size"));
    }
    let pieces = (plc.len() - 4) / 12;
    let mut out = Vec::with_capacity(total.min(word.len() as u32) as usize);
    for i in 0..pieces {
        let start = u32_at(plc, i * 4).ok_or_else(|| bad("piece table"))?;
        let end = u32_at(plc, i * 4 + 4).ok_or_else(|| bad("piece table"))?;
        if end < start {
            return Err(bad("piece table order"));
        }
        let end = end.min(total);
        if start >= end {
            continue;
        }
        if start as usize != out.len() {
            return Err(bad("piece table gap"));
        }
        let raw = u32_at(plc, 4 * (pieces + 1) + i * 8 + 2).ok_or_else(|| bad("piece descriptor"))?;
        let compressed = raw & 0x4000_0000 != 0;
        let count = (end - start) as usize;
        if compressed {
            let fc = (raw & 0x3FFF_FFFF) / 2;
            let bytes = word.get(fc as usize..fc as usize + count).ok_or_else(|| bad("piece beyond text"))?;
            for (k, b) in bytes.iter().enumerate() {
                let unit = match *b {
                    0x80..=0x9F => {
                        let (s, _, _) = encoding_rs::WINDOWS_1252.decode(std::slice::from_ref(b));
                        s.encode_utf16().next().unwrap_or(0xFFFD)
                    }
                    b => u16::from(b),
                };
                out.push(Char { unit, fc: fc + k as u32 });
            }
        } else {
            let fc = raw & 0x3FFF_FFFF;
            let bytes = word
                .get(fc as usize..(fc as usize).saturating_add(count * 2))
                .filter(|b| b.len() == count * 2)
                .ok_or_else(|| bad("piece beyond text"))?;
            for (k, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
                out.push(Char { unit: u16::from_le_bytes([pair[0], pair[1]]), fc: fc + 2 * k as u32 });
            }
        }
    }
    Ok(out)
}

/// Formatting runs of the FKPs referenced by a bin table: file position range and grpprl.
struct RunTable<'a> {
    runs: Vec<(u32, u32, &'a [u8])>,
}

impl<'a> RunTable<'a> {
    fn read(word: &'a [u8], table: &[u8], plc: (u32, u32), paragraphs: bool) -> Result<Self, Error> {
        let mut runs = Vec::new();
        let Some(plc) = slice(table, plc).filter(|p| p.len() >= 12) else {
            return Ok(Self { runs });
        };
        let n = (plc.len() - 4) / 8;
        for i in 0..n {
            let pn = u32_at(plc, 4 * (n + 1) + i * 4).ok_or_else(|| bad("bin table"))? & 0x003F_FFFF;
            let start = pn as usize * 512;
            let Some(page) = word.get(start..start + 512) else {
                return Err(bad("FKP beyond file"));
            };
            let count = page[511] as usize;
            for k in 0..count {
                let (Some(from), Some(to)) = (u32_at(page, k * 4), u32_at(page, k * 4 + 4)) else { break };
                let grpprl: &[u8] = if paragraphs {
                    // BX: a word offset and a 12-byte PHE; PapxInFkp is cb (or 0, cb') words of istd + grpprl.
                    let offset = page.get(4 * (count + 1) + k * 13).copied().unwrap_or(0) as usize * 2;
                    match page.get(offset).copied() {
                        _ if offset == 0 => &[],
                        Some(0) => {
                            let len = page.get(offset + 1).copied().unwrap_or(0) as usize * 2;
                            page.get(offset + 2..offset + 2 + len).unwrap_or(&[])
                        }
                        Some(cb) => page.get(offset + 1..offset + 2 * cb as usize).unwrap_or(&[]),
                        None => &[],
                    }
                } else {
                    let offset = page.get(4 * (count + 1) + k).copied().unwrap_or(0) as usize * 2;
                    if offset == 0 {
                        &[]
                    } else {
                        let len = page.get(offset).copied().unwrap_or(0) as usize;
                        page.get(offset + 1..offset + 1 + len).unwrap_or(&[])
                    }
                };
                if from < to {
                    runs.push((from, to, grpprl));
                    if runs.len() > MAX_RUNS {
                        return Err(Error::Limit);
                    }
                }
            }
        }
        runs.sort_by_key(|r| r.0);
        Ok(Self { runs })
    }
    fn find(&self, fc: u32) -> Option<usize> {
        let i = self.runs.partition_point(|r| r.0 <= fc).checked_sub(1)?;
        (self.runs[i].1 > fc).then_some(i)
    }
}

/// A section of the main text: where it ends, its page and whether its first page has its own header
/// (sprmSFTitlePage).
pub(super) struct SectionInfo {
    pub end: u32,
    pub page: PageSettings,
    pub title_page: bool,
    /// How the section begins (sprmSBkc) and its page-number restart (sprmSFPgnRestart, sprmSPgnStart).
    pub start: super::SectionStart,
}

/// Sections read at most.
const MAX_SECTIONS: usize = 1_000;

/// The sections of the main text (PlcfSed); one with Word's default page when the document records none.
fn sections(word: &[u8], table: &[u8], fib: &Fib) -> Vec<SectionInfo> {
    let mut out = Vec::new();
    if let Some(plc) = slice(table, fib.get(PLCF_SED)).filter(|p| p.len() >= 16) {
        let n = ((plc.len() - 4) / 16).min(MAX_SECTIONS);
        for i in 0..n {
            let (Some(end), Some(fc)) = (u32_at(plc, (i + 1) * 4), u32_at(plc, 4 * (n + 1) + 12 * i + 2)) else { break };
            let sepx = Some(fc).filter(|fc| *fc != u32::MAX).and_then(|fc| {
                let cb = sprm::i16_at(word, fc as usize)?;
                word.get(fc as usize + 2..fc as usize + 2 + usize::try_from(cb).ok()?)
            });
            let (page, title_page) = page(sepx);
            out.push(SectionInfo { end, page, title_page, start: section_start(sepx) });
        }
    }
    if out.is_empty() {
        out.push(SectionInfo { end: fib.ccp_text, page: page(None).0, title_page: false, start: Default::default() });
    }
    out
}

/// Whether the document gives even pages their own headers (the DOP's fFacingPages).
fn facing_pages(table: &[u8], fib: &Fib) -> bool {
    slice(table, fib.get(DOP)).and_then(|dop| dop.first()).is_some_and(|flags| flags & 1 != 0)
}

/// How a section begins and whether its page numbers start again, from its SEPX.
fn section_start(sepx: Option<&[u8]>) -> super::SectionStart {
    use super::SectionBreakKind as Kind;
    let mut start = super::SectionStart::default();
    let (mut restart, mut first) = (false, 1u32);
    for (code, op) in sepx.map(sprm::parse).unwrap_or_default() {
        match code {
            // sprmSBkc: 0 continuous, 1 new column, 2 new page, 3 even page, 4 odd page.
            0x3009 => {
                start.kind = match op.first() {
                    Some(0) => Kind::Continuous,
                    Some(1) => Kind::NextColumn,
                    Some(3) => Kind::EvenPage,
                    Some(4) => Kind::OddPage,
                    _ => Kind::NextPage,
                }
            }
            0x3011 => restart = op.first().is_some_and(|b| *b != 0),
            0x501C => first = u32::from(u16_at(op, 0).unwrap_or(1)),
            _ => {}
        }
    }
    if restart {
        start.page_number_start = Some(first);
    }
    start
}

/// The page of a section's SEPX (Word's defaults when it records none) and its title-page setting.
fn page(sepx: Option<&[u8]>) -> (PageSettings, bool) {
    let mut title_page = false;
    let mut page = PageSettings {
        width_twips: 12240,
        height_twips: 15840,
        margin_left: 1800,
        margin_right: 1800,
        ..PageSettings::default()
    };
    let (mut widths, mut spaces): (Vec<u32>, Vec<u32>) = Default::default();
    if let Some(sepx) = sepx {
        for (code, op) in sprm::parse(sepx) {
            let v = u16_at(op, 0).unwrap_or(0);
            // Negative top/bottom margins are exact (text may not grow into them); the distance is the same.
            let signed = u32::from((v as i16).unsigned_abs());
            match code {
                0xB01F if v > 0 => page.width_twips = u32::from(v),
                0xB020 if v > 0 => page.height_twips = u32::from(v),
                0xB021 => page.margin_left = u32::from(v),
                0xB022 => page.margin_right = u32::from(v),
                0x9023 => page.margin_top = signed,
                0x9024 => page.margin_bottom = signed,
                0xB017 => page.header_distance_twips = u32::from(v),
                0xB018 => page.footer_distance_twips = u32::from(v),
                0x500B => page.columns = (v.min(11) + 1) as u8,
                0x900C => page.column_gap = u32::from(v),
                // sprmSLBetween, sprmSNfcPgn, and the widths and spaces of unequal columns (sprmSDxaColWidth,
                // sprmSDxaColSpacing: the column's index, then twips).
                0x3019 => page.column_rule = op.first().is_some_and(|b| *b != 0),
                0x300E => {
                    page.page_number_format = match op.first() {
                        Some(1) => crate::rich::PageNumberFormat::UpperRoman,
                        Some(2) => crate::rich::PageNumberFormat::LowerRoman,
                        Some(3) => crate::rich::PageNumberFormat::UpperLetter,
                        Some(4) => crate::rich::PageNumberFormat::LowerLetter,
                        _ => crate::rich::PageNumberFormat::Decimal,
                    }
                }
                0xF203 | 0xF204 => {
                    if let (Some(k), Some(w)) = (op.first().map(|k| usize::from(*k)), u16_at(op, 1)) {
                        let list = if code == 0xF203 { &mut widths } else { &mut spaces };
                        if k < 12 {
                            if list.len() <= k {
                                list.resize(k + 1, 0);
                            }
                            list[k] = u32::from(w);
                        }
                    }
                }
                0x300A => title_page = op.first().is_some_and(|b| *b != 0),
                _ => {}
            }
        }
    }
    let n = usize::from(page.columns);
    // Unequal columns when the section gives every column a width (Word records them only for unequal columns).
    if n > 1 && widths.len() == n && widths.iter().all(|w| *w > 0) && !widths.iter().all(|w| *w == widths[0]) {
        page.column_widths_twips = widths;
        page.column_gaps_twips = (0..n - 1).map(|k| spaces.get(k).copied().filter(|s| *s > 0).unwrap_or(page.column_gap)).collect();
    }
    if n <= 1 {
        page.column_rule = false;
    }
    let valid = page.margin_left.saturating_add(page.margin_right) < page.width_twips
        && page.margin_top.saturating_add(page.margin_bottom) < page.height_twips;
    if valid {
        (page, title_page)
    } else {
        (PageSettings::default(), title_page)
    }
}

struct Field {
    code: String,
    result: bool,
    link: Option<String>,
    /// A PAGE or NUMPAGES field read as a document field: its cached result is not text.
    replaced: bool,
}

/// A PAGE or NUMPAGES field code (any switches), in headers and footers.
fn page_field(code: &str) -> Option<Tag> {
    // A number format switch (`PAGE \* roman`): 1 + its index in `page_field_formats`, 0 for none.
    let format = super::extras::page_field_instruction(code)
        .and_then(|(_, f)| f)
        .and_then(|f| super::pdf::layout::page_field_formats().iter().position(|x| *x == f))
        .map_or(0, |k| k as u8 + 1);
    match code.split_whitespace().next()?.to_ascii_uppercase().as_str() {
        "PAGE" => Some(Tag::Page(format)),
        "NUMPAGES" => Some(Tag::Pages(format)),
        "DATE" => Some(Tag::Field(0, 0)),
        "TIME" => Some(Tag::Field(1, 0)),
        "TITLE" => Some(Tag::Field(2, 0)),
        "SUBJECT" => Some(Tag::Field(3, 0)),
        "AUTHOR" => Some(Tag::Field(4, 0)),
        "FILENAME" => Some(Tag::Field(5, 0)),
        _ => None,
    }
}

/// A text position the reader resolves once its paragraph exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tag {
    /// The reference of note `n` (footnotes first, then endnotes).
    Note(usize),
    CommentStart(usize),
    CommentEnd(usize),
    /// A PAGE or NUMPAGES field with its number format (0: none, otherwise 1 + its index in
    /// `pdf::layout::page_field_formats`).
    Page(u8),
    Pages(u8),
    /// A DATE (0), TIME (1), TITLE (2), SUBJECT (3), AUTHOR (4) or FILENAME (5) field at a text position.
    Field(u8, u32),
}

/// The field kind of a PAGE (`count` false) or NUMPAGES field with number format `format` of a `Tag::Page` or
/// `Tag::Pages`; a field with a format of its own is settled after reading (`extras::settle_page_fields`).
fn page_kind(count: bool, format: u8) -> super::FieldKind {
    let format = usize::from(format).checked_sub(1).and_then(|k| super::pdf::layout::page_field_formats().get(k).copied());
    match format {
        Some(f) => super::FieldKind::Custom(super::extras::page_instruction(count, Some(f))),
        None if count => super::FieldKind::PageCount,
        None => super::FieldKind::PageNumber,
    }
}

/// The field kind of a `Tag::Field`.
fn field_kind(kind: u8) -> super::FieldKind {
    match kind {
        0 => super::FieldKind::Date,
        k => super::FieldKind::Custom(["TIME", "TITLE", "SUBJECT", "AUTHOR", "FILENAME"][usize::from(k - 1).min(4)].into()),
    }
}

/// Something that happens at a character position of a story.
#[derive(Clone, Copy, Debug)]
enum Event {
    Mark(Tag),
    /// Text box `n` is anchored here: it follows the paragraph.
    Frame(usize),
    /// Floating picture or shape `n` is anchored to this paragraph.
    Draw(usize),
    /// The character is a note's custom reference mark (the note shows its citation instead).
    Skip,
}

/// The target of a HYPERLINK field code (`HYPERLINK "url"` or `HYPERLINK \l "bookmark"`).
fn hyperlink(code: &str) -> Option<String> {
    let rest = code.trim_start().strip_prefix("HYPERLINK")?;
    let mut anchor = false;
    let mut words = rest.split('"');
    let mut url = None;
    let first = words.next()?;
    if first.contains("\\l") {
        anchor = true;
    }
    if let Some(quoted) = words.next() {
        url = Some(quoted.to_owned());
    }
    if let Some(after) = words.next() {
        anchor |= after.contains("\\l");
        if anchor {
            if let Some(mark) = words.next() {
                url = Some(match url {
                    Some(u) if !u.is_empty() && !after.trim_start().starts_with("\\l") => u,
                    Some(u) => format!("{u}#{mark}"),
                    None => format!("#{mark}"),
                });
            }
        }
    }
    let url = url?.trim().to_owned();
    if url.is_empty() {
        return None;
    }
    Some(if anchor && !url.contains('#') && !url.contains(':') { format!("#{url}") } else { url })
}

struct Builder {
    blocks: Vec<Block>,
    next_id: u64,
    runs: Vec<Run>,
    pending_high: Option<u16>,
    page_break: bool,
    break_in_paragraph: bool,
    image_in_paragraph: bool,
    rows: Vec<Vec<Cell>>,
    cells: Vec<Cell>,
    cell_paragraphs: Vec<Paragraph>,
    row_centers: Vec<Option<Vec<i16>>>,
    items: usize,
    /// Marks waiting for their paragraph, with their byte offset in its text so far.
    marks: Vec<(Tag, usize)>,
    /// Marks with their final positions.
    placed: Vec<(Tag, Position)>,
    /// Text boxes (paragraphs and width) waiting for the end of their anchor paragraph.
    frames: Vec<(Vec<Paragraph>, u32)>,
    /// Whether each row read so far repeats as a header (sprmTTableHeader).
    row_headers: Vec<bool>,
    /// Repeated header rows of the tables read, by table id.
    header_rows: Vec<(u64, u16)>,
    /// Text positions just after each section's last character (main text only).
    section_ends: Vec<u32>,
    /// The first block of each section after the first.
    section_starts: Vec<usize>,
    /// Pictures and shapes waiting for their anchor paragraph.
    pending_drawings: Vec<drawing::Drawn>,
    /// Pictures and shapes with ids, by the id of their anchor paragraph.
    drawn: Vec<(u64, drawing::Drawn)>,
    /// The builder reads the main text: pictures anchored to its paragraphs become image blocks before them.
    body: bool,
    /// Floating image blocks: id, position and crop.
    floats: Vec<(u64, super::Anchor, super::Crop)>,
}

impl Builder {
    fn new(next_id: u64) -> Self {
        Self {
            blocks: Vec::new(),
            next_id,
            runs: Vec::new(),
            pending_high: None,
            page_break: false,
            break_in_paragraph: false,
            image_in_paragraph: false,
            rows: Vec::new(),
            cells: Vec::new(),
            cell_paragraphs: Vec::new(),
            row_centers: Vec::new(),
            items: 0,
            marks: Vec::new(),
            placed: Vec::new(),
            frames: Vec::new(),
            row_headers: Vec::new(),
            header_rows: Vec::new(),
            section_ends: Vec::new(),
            section_starts: Vec::new(),
            pending_drawings: Vec::new(),
            drawn: Vec::new(),
            body: false,
            floats: Vec::new(),
        }
    }

    /// Gives the drawings waiting for a paragraph their ids and anchors them to paragraph `paragraph`. The
    /// paragraphs of a text box get new ids (a header story's drawings are placed again for each section).
    fn anchor_drawings(&mut self, paragraph: u64) {
        for drawn in std::mem::take(&mut self.pending_drawings) {
            let drawn = match drawn {
                drawing::Drawn::Picture { mut image, position, crop } => {
                    image.id = self.id();
                    drawing::Drawn::Picture { image, position, crop }
                }
                drawing::Drawn::Shape(mut shape) => {
                    shape.id = self.id();
                    shape.anchor = paragraph;
                    for p in &mut shape.paragraphs {
                        p.id = self.id();
                    }
                    drawing::Drawn::Shape(shape)
                }
            };
            self.drawn.push((paragraph, drawn));
        }
    }

    /// The pictures anchored to body paragraph `paragraph` as floating image blocks (before it).
    fn push_floats(&mut self, paragraph: u64) -> Result<(), Error> {
        let start = self.drawn.iter().rposition(|d| d.0 != paragraph).map_or(0, |i| i + 1);
        let mut rest = Vec::new();
        for (anchor, drawn) in self.drawn.split_off(start) {
            match drawn {
                drawing::Drawn::Picture { image, position, crop } => {
                    self.floats.push((image.id, position, crop));
                    self.push_block(Block::Image(image))?;
                }
                shape => rest.push((anchor, shape)),
            }
        }
        self.drawn.extend(rest);
        Ok(())
    }

    fn mark(&mut self, tag: Tag) {
        let at = self.runs.iter().map(|r| r.text.len()).sum();
        self.marks.push((tag, at));
    }

    /// Text that never becomes a paragraph is dropped; marks inside it move to the start of the next one.
    fn clear_runs(&mut self) {
        self.runs.clear();
        self.marks.iter_mut().for_each(|m| m.1 = 0);
    }

    /// Each waiting text box as a framed one-cell table, `width` wide.
    fn push_frames(&mut self) -> Result<(), Error> {
        for (paragraphs, width) in std::mem::take(&mut self.frames) {
            let id = self.id();
            let cell = Cell {
                paragraphs,
                row_span: 1,
                col_span: 1,
                border: Some(Border { width_twips: 10, color: 0 }),
                fill: None,
            };
            self.push_block(Block::Table(Table { id, rows: vec![vec![cell]], column_widths_twips: vec![width] }))?;
        }
        Ok(())
    }

    fn id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn push_char(&mut self, c: char, style: &TextStyle, link: &Option<String>) {
        if let Some(last) = self.runs.last_mut() {
            if &last.style == style && &last.link == link {
                last.text.push(c);
                return;
            }
        }
        self.items += 1;
        self.runs.push(Run { text: c.to_string(), style: style.clone(), link: link.clone() });
    }

    fn push_unit(&mut self, unit: u16, style: &TextStyle, link: &Option<String>) {
        if let Some(high) = self.pending_high.take() {
            if (0xDC00..0xE000).contains(&unit) {
                let c = char::decode_utf16([high, unit]).next().and_then(Result::ok).unwrap_or('\u{FFFD}');
                self.push_char(c, style, link);
                return;
            }
            self.push_char('\u{FFFD}', style, link);
        }
        if (0xD800..0xDC00).contains(&unit) {
            self.pending_high = Some(unit);
            return;
        }
        let c = char::from_u32(u32::from(unit)).unwrap_or('\u{FFFD}');
        self.push_char(c, style, link);
    }

    fn paragraph(&mut self, pap: &Pap, mark: &TextStyle, lists: &Lists) -> Result<Paragraph, Error> {
        self.pending_high = None;
        let mut runs = std::mem::take(&mut self.runs);
        if runs.is_empty() {
            runs.push(Run { text: String::new(), style: mark.clone(), link: None });
        }
        let mut style = paragraph_style(pap, lists);
        style.page_break_before |= std::mem::take(&mut self.page_break);
        self.break_in_paragraph = false;
        self.image_in_paragraph = false;
        self.items += 1;
        let id = self.id();
        if !self.pending_drawings.is_empty() {
            self.anchor_drawings(id);
        }
        if !self.marks.is_empty() {
            let text: String = runs.iter().map(|r| r.text.as_str()).collect();
            for (tag, at) in std::mem::take(&mut self.marks) {
                let mut offset = at.min(text.len());
                while !text.is_char_boundary(offset) {
                    offset -= 1;
                }
                self.placed.push((tag, Position { paragraph: id, offset }));
            }
        }
        Ok(Paragraph { id, style, runs })
    }

    fn push_block(&mut self, block: Block) -> Result<(), Error> {
        if self.blocks.len() >= MAX_BLOCKS {
            return Err(Error::Limit);
        }
        self.blocks.push(block);
        Ok(())
    }

    /// A paragraph mark: the paragraph goes to the current cell or the body.
    fn end_paragraph(&mut self, pap: &Pap, mark: &TextStyle, lists: &Lists) -> Result<(), Error> {
        if pap.inner_ttp {
            // The end of a nested table row holds no text.
            self.clear_runs();
            return Ok(());
        }
        if self.runs.is_empty() && (self.break_in_paragraph || self.image_in_paragraph) && !pap.in_table {
            // A paragraph that only held a break or a picture: the break moves to the next paragraph.
            self.break_in_paragraph = false;
            self.image_in_paragraph = false;
            return Ok(());
        }
        let paragraph = self.paragraph(pap, mark, lists)?;
        if pap.in_table {
            self.cell_paragraphs.push(paragraph);
            self.frames_in_cell();
        } else {
            self.flush_table()?;
            if self.body && self.drawn.last().is_some_and(|d| d.0 == paragraph.id) {
                self.push_floats(paragraph.id)?;
            }
            self.push_block(Block::Paragraph(paragraph))?;
            self.push_frames()?;
        }
        Ok(())
    }

    /// A table cell cannot hold a table: text boxes anchored in a cell follow their paragraph as paragraphs.
    fn frames_in_cell(&mut self) {
        for (paragraphs, _) in std::mem::take(&mut self.frames) {
            self.cell_paragraphs.extend(paragraphs);
        }
    }

    fn end_cell(&mut self, pap: &Pap, mark: &TextStyle, lists: &Lists) -> Result<(), Error> {
        let paragraph = self.paragraph(pap, mark, lists)?;
        self.cell_paragraphs.push(paragraph);
        self.frames_in_cell();
        self.push_cell()
    }

    fn push_cell(&mut self) -> Result<(), Error> {
        if self.cells.len() >= 63 {
            return Err(Error::Unsupported("Word table row with more than 63 cells".into()));
        }
        self.cells.push(Cell {
            paragraphs: std::mem::take(&mut self.cell_paragraphs),
            row_span: 1,
            col_span: 1,
            border: None,
            fill: None,
        });
        Ok(())
    }

    fn end_row(&mut self, pap: &Pap) -> Result<(), Error> {
        self.clear_runs();
        if !self.cell_paragraphs.is_empty() {
            self.push_cell()?;
        }
        if self.cells.is_empty() {
            return Ok(());
        }
        if self.rows.len() >= MAX_BLOCKS {
            return Err(Error::Limit);
        }
        self.rows.push(std::mem::take(&mut self.cells));
        self.row_centers.push(pap.centers.clone());
        self.row_headers.push(pap.table_header);
        Ok(())
    }

    fn flush_table(&mut self) -> Result<(), Error> {
        if !self.cell_paragraphs.is_empty() {
            self.push_cell()?;
        }
        if !self.cells.is_empty() {
            self.rows.push(std::mem::take(&mut self.cells));
            self.row_centers.push(None);
            self.row_headers.push(false);
        }
        let headers = std::mem::take(&mut self.row_headers);
        if self.rows.is_empty() {
            return Ok(());
        }
        let header_rows = headers.iter().take_while(|h| **h).count();
        let mut rows = std::mem::take(&mut self.rows);
        let centers = std::mem::take(&mut self.row_centers);
        let width = rows.iter().map(Vec::len).max().unwrap_or(1);
        let uniform = rows.iter().all(|r| r.len() == width);
        let widths: Vec<u32> = centers
            .first()
            .cloned()
            .flatten()
            .filter(|c| uniform && c.len() == width + 1)
            .map(|c| c.windows(2).map(|w| (i32::from(w[1]) - i32::from(w[0])).max(0) as u32).collect())
            .filter(|w: &Vec<u32>| w.iter().all(|v| *v > 0))
            .unwrap_or_default();
        for row in &mut rows {
            while row.len() < width {
                let paragraph = Paragraph {
                    id: self.id(),
                    style: ParagraphStyle::default(),
                    runs: vec![Run { text: String::new(), style: TextStyle::default(), link: None }],
                };
                row.push(Cell { paragraphs: vec![paragraph], row_span: 1, col_span: 1, border: None, fill: None });
            }
        }
        let id = self.id();
        if header_rows > 0 {
            self.header_rows.push((id, u16::try_from(header_rows).unwrap_or(u16::MAX)));
        }
        self.push_block(Block::Table(Table { id, rows, column_widths_twips: widths }))
    }
}

fn paragraph_style(pap: &Pap, lists: &Lists) -> ParagraphStyle {
    let mut style = ParagraphStyle {
        alignment: match pap.jc {
            0 => Alignment::Left,
            1 => Alignment::Center,
            2 => Alignment::Right,
            _ => Alignment::Justify,
        },
        left_twips: pap.left,
        right_twips: pap.right,
        first_line_twips: pap.first,
        before_twips: pap.before,
        after_twips: pap.after,
        keep_lines: pap.keep,
        keep_with_next: pap.keep_next,
        page_break_before: pap.page_break,
        outline_level: pap.outline,
        ..ParagraphStyle::default()
    };
    match pap.line {
        Some((line, true)) if line > 0 && line != 240 => style.line_multiple_240 = line as u32,
        Some((line, false)) if line != 0 => style.line_twips = i32::from(line),
        _ => {}
    }
    if pap.ilfo > 0 && pap.ilfo < 0x07FF {
        style.list = Some(ListMarker {
            id: u64::from(pap.ilfo),
            level: pap.ilvl,
            numbered: lists.numbered(pap.ilfo, pap.ilvl).unwrap_or(false),
        });
    }
    style
}

fn text_style(chp: &Chp, fonts: &[String]) -> TextStyle {
    let font = fonts
        .get(chp.ftc as usize)
        .filter(|f| !f.trim().is_empty() && !f.chars().any(|c| c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}')))
        .cloned()
        .unwrap_or_else(|| "Times New Roman".into());
    TextStyle {
        font,
        size_half_points: chp.hps.max(2),
        bold: chp.bold,
        italic: chp.italic,
        underline: chp.underline,
        strike: chp.strike,
        color: chp.color,
        highlight: chp.highlight,
        ..TextStyle::default()
    }
}

/// A paragraph's and a character's properties and the text style they give.
type Resolved = (Pap, Chp, TextStyle);

/// Formatting of the text stream, resolved per character from the FKPs and the stylesheet.
struct Reader<'a> {
    chpx: RunTable<'a>,
    papx: RunTable<'a>,
    styles: Styles,
    fonts: Vec<String>,
    lists: Lists,
    data: Vec<u8>,
    /// The preview pictures of the embedded OLE objects, by ObjectPool storage number.
    objects: std::collections::HashMap<u32, picture::Picture>,
    /// Properties are cached per (CHPX run, PAPX run).
    cache: std::collections::HashMap<(Option<usize>, Option<usize>), Resolved>,
}

impl Reader<'_> {
    fn properties(&mut self, fc: u32) -> (Pap, Chp, TextStyle) {
        let key = (self.chpx.find(fc), self.papx.find(fc));
        if let Some(found) = self.cache.get(&key) {
            return found.clone();
        }
        let papx_grpprl = key.1.map(|i| self.papx.runs[i].2).unwrap_or(&[]);
        let istd = u16_at(papx_grpprl, 0).unwrap_or(0);
        let (mut pap, style_chp) = self.styles.paragraph(istd);
        props::apply_pap(&mut pap, papx_grpprl.get(2..).unwrap_or(&[]));
        let mut chp = style_chp.clone();
        let grpprl = key.0.map(|i| self.chpx.runs[i].2).unwrap_or(&[]);
        if let Some(istd) = sprm::parse(grpprl).iter().rev().find(|(s, _)| *s == 0x4A30).and_then(|(_, op)| u16_at(op, 0)) {
            self.styles.apply_character(&mut chp, istd);
        }
        let base = chp.clone();
        props::apply_chp(&mut chp, grpprl, &base);
        let style = text_style(&chp, &self.fonts);
        if self.cache.len() > 65_536 {
            self.cache.clear();
        }
        self.cache.insert(key, (pap.clone(), chp.clone(), style.clone()));
        (pap, chp, style)
    }
}

/// Builds the characters of one story, which start at text-stream position `first_cp`. `events` are sorted by
/// position; text boxes are taken from `frames` when their anchor is reached, and the pictures and shapes anchored
/// to the paragraph from `drawings`. With `header_fields` PAGE and NUMPAGES become document fields.
#[allow(clippy::too_many_arguments)]
fn story(
    r: &mut Reader,
    b: &mut Builder,
    chars: &[Char],
    first_cp: u32,
    events: &[(u32, Event)],
    frames: &mut [Option<(Vec<Paragraph>, u32)>],
    drawings: &[drawing::Drawn],
    header_fields: bool,
) -> Result<(), Error> {
    let mut fields: Vec<Field> = Vec::new();
    let mut last_pap = Pap::default();
    let mut last_style = TextStyle::default();
    let mut next_event = events.partition_point(|e| e.0 < first_cp);
    for (i, ch) in chars.iter().enumerate() {
        if b.items > MAX_ITEMS {
            return Err(Error::Limit);
        }
        let cp = first_cp + i as u32;
        let mut skip = false;
        while let Some(&(at, event)) = events.get(next_event).filter(|e| e.0 <= cp) {
            next_event += 1;
            if at != cp {
                continue;
            }
            match event {
                Event::Mark(tag) => b.mark(tag),
                Event::Frame(n) => {
                    if let Some(frame) = frames.get_mut(n).and_then(Option::take) {
                        b.frames.push(frame);
                    }
                }
                Event::Draw(n) => {
                    if let Some(drawn) = drawings.get(n) {
                        b.pending_drawings.push(drawn.clone());
                    }
                }
                Event::Skip => skip = true,
            }
        }
        let (pap, chp, style) = r.properties(ch.fc);
        match ch.unit {
            0x13 => {
                fields.push(Field { code: String::new(), result: false, link: None, replaced: false });
                continue;
            }
            0x14 => {
                if let Some(field) = fields.last_mut() {
                    field.result = true;
                    field.link = hyperlink(&field.code);
                    // DATE, TIME and document fields are fields everywhere, PAGE and NUMPAGES in headers and footers.
                    let tag = match page_field(&field.code) {
                        Some(Tag::Field(kind, _)) => Some(Tag::Field(kind, cp)),
                        tag => tag.filter(|_| header_fields),
                    };
                    if let Some(tag) = tag {
                        field.replaced = true;
                        b.mark(tag);
                    }
                }
                continue;
            }
            0x15 => {
                fields.pop();
                continue;
            }
            _ => {}
        }
        let structural = matches!(ch.unit, 0x0D | 0x07 | 0x0C);
        if fields.iter().any(|f| !f.result) && !structural {
            if let Some(field) = fields.last_mut().filter(|f| !f.result) {
                if field.code.len() < 4096 {
                    field.code.push(char::from_u32(u32::from(ch.unit)).unwrap_or(' '));
                }
            }
            continue;
        }
        if (skip || chp.vanish || chp.deleted || fields.iter().any(|f| f.replaced)) && !structural {
            continue;
        }
        let link = fields.iter().rev().find_map(|f| f.link.clone());
        match ch.unit {
            0x0D => b.end_paragraph(&pap, &style, &r.lists)?,
            0x07 if pap.in_table && pap.ttp => b.end_row(&pap)?,
            0x07 if pap.in_table => b.end_cell(&pap, &style, &r.lists)?,
            0x07 => b.end_paragraph(&pap, &style, &r.lists)?,
            0x0C if b.section_ends.contains(&(cp + 1)) => {
                // A section mark: the next section starts on a new page of its own.
                if !b.runs.is_empty() {
                    b.end_paragraph(&pap, &style, &r.lists)?;
                }
                b.flush_table()?;
                b.section_starts.push(b.blocks.len());
            }
            0x0C => {
                if !b.runs.is_empty() {
                    b.end_paragraph(&pap, &style, &r.lists)?;
                }
                b.page_break = true;
                b.break_in_paragraph = true;
            }
            0x0B => b.push_char('\u{2028}', &style, &link),
            0x09 => b.push_char('\t', &style, &link),
            0x1E => b.push_char('\u{2011}', &style, &link),
            0x1F => b.push_char('\u{00AD}', &style, &link),
            0x01 if chp.special => {
                // An OLE object shows its preview; its location names its ObjectPool storage.
                let object = chp.pic_location.filter(|_| chp.ole2).and_then(|id| r.objects.get(&id).cloned());
                let picture = object.or_else(|| chp.pic_location.and_then(|at| picture::read(&r.data, at)));
                if let (Some(picture), false) = (picture, pap.in_table) {
                    if !b.runs.is_empty() {
                        b.end_paragraph(&pap, &style, &r.lists)?;
                    }
                    let id = b.id();
                    b.flush_table()?;
                    b.push_block(Block::Image(Image {
                        id,
                        mime: picture.mime.into(),
                        data: picture.data,
                        width_twips: picture.width_twips,
                        height_twips: picture.height_twips,
                        alt: String::new(),
                    }))?;
                    b.image_in_paragraph = true;
                    b.page_break = false;
                }
            }
            // Other controls (note, comment and drawing anchors among them), C1 controls and the XML-excluded
            // noncharacters.
            0x00..=0x1F | 0x7F..=0x9F | 0xFFFE | 0xFFFF => {}
            unit if chp.caps => {
                // All caps is a display property in Word; the text is stored in its typed case.
                match char::from_u32(u32::from(unit)) {
                    Some(c) => c.to_uppercase().for_each(|c| b.push_char(c, &style, &link)),
                    None => b.push_unit(unit, &style, &link),
                }
            }
            unit => b.push_unit(unit, &style, &link),
        }
        last_pap = pap;
        last_style = style;
    }
    if !b.runs.is_empty() {
        last_pap.in_table = false;
        b.end_paragraph(&last_pap, &last_style, &r.lists)?;
    }
    b.flush_table()?;
    b.push_frames()
}

/// Embedded OLE objects read at most.
const MAX_OBJECTS: usize = 1024;

/// The preview pictures of the embedded objects in the ObjectPool storage (storages named _ and a number).
fn ole_objects(compound: &cfb::Compound) -> Result<std::collections::HashMap<u32, picture::Picture>, Error> {
    let mut objects = std::collections::HashMap::new();
    for name in compound.storages(&["ObjectPool"], MAX_OBJECTS)? {
        let Some(id) = name.strip_prefix('_').and_then(|n| n.parse::<u32>().ok()) else { continue };
        let stream = |s: &str| compound.stream_at(&["ObjectPool", &name, s]).ok().flatten();
        if let Some(picture) = picture::ole_preview(&stream) {
            objects.insert(id, picture);
        }
    }
    Ok(objects)
}

pub(super) fn decode(bytes: &[u8]) -> Result<State, Error> {
    if !cfb::is_compound(bytes) {
        return Err(bad("not a Word 97–2003 document"));
    }
    let compound = cfb::Compound::open(bytes)?;
    let word = compound.stream("WordDocument")?.ok_or_else(|| bad("missing WordDocument stream"))?;
    let fib = Fib::read(&word)?;
    let table = compound.stream(fib.table_name)?.ok_or_else(|| bad("missing table stream"))?;
    let chars = text(&word, &table, &fib)?;
    let mut r = Reader {
        chpx: RunTable::read(&word, &table, fib.get(PLCF_BTE_CHPX), false)?,
        papx: RunTable::read(&word, &table, fib.get(PLCF_BTE_PAPX), true)?,
        styles: Styles::read(&table, fib.get(STSHF).0, fib.get(STSHF).1),
        fonts: props::fonts(&table, fib.get(STTBF_FFN).0, fib.get(STTBF_FFN).1),
        lists: Lists::read(&table, fib.get(PLF_LST), fib.get(PLF_LFO)),
        data: compound.stream("Data")?.unwrap_or_default(),
        objects: ole_objects(&compound)?,
        cache: Default::default(),
    };
    let sections = sections(&word, &table, &fib);
    let page = sections[0].page.clone();
    let art = drawing::Art::read(&table, &word, fib.get(DGG_INFO));
    let mut doc = stories::Stories::read(&mut r, &chars, &table, &fib, &sections, art.as_ref())?;
    let main = &chars[..(fib.ccp_text as usize).min(chars.len())];
    let mut b = Builder::new(doc.next_id);
    b.section_ends = sections.iter().map(|s| s.end).collect();
    b.body = true;
    story(&mut r, &mut b, main, 0, &doc.events, &mut doc.frames, &doc.drawings, false)?;
    if b.blocks.is_empty() {
        let id = b.id();
        b.blocks.push(Block::Paragraph(Paragraph {
            id,
            style: ParagraphStyle::default(),
            runs: vec![Run { text: String::new(), style: TextStyle::default(), link: None }],
        }));
    }
    let mut state = State { blocks: std::mem::take(&mut b.blocks), ..State::default() };
    state.next_id = b.next_id;
    state.sections[0].page = page;
    let mut previous = 0;
    for (index, start) in b.section_starts.iter().copied().enumerate() {
        let Some(info) = sections.get(index + 1) else { break };
        if start <= previous || start >= state.blocks.len() {
            continue;
        }
        previous = start;
        state.sections.push(super::Section { start_block: start, page: info.page.clone(), header: Vec::new(), footer: Vec::new() });
    }
    // Section k of the state is the section of the file that starts at its first block.
    let mut order = vec![0];
    let mut last = 0;
    for (index, start) in b.section_starts.iter().copied().enumerate() {
        if index + 1 < sections.len() && start > last && start < state.blocks.len() {
            order.push(index + 1);
            last = start;
        }
    }
    for (k, file_index) in order.iter().enumerate() {
        let mut start = sections[*file_index].start;
        if k == 0 {
            start.kind = super::SectionBreakKind::NextPage;
        }
        if !start.is_default() {
            state.layout.section_starts.insert(k, start);
        }
    }
    for (table, rows) in std::mem::take(&mut b.header_rows) {
        state.layout.header_rows.insert(table, rows);
    }
    state.layout.even_and_odd_headers = facing_pages(&table, &fib);
    for (id, position, crop) in std::mem::take(&mut b.floats) {
        state.layout.floats.insert(id, position);
        if !crop.is_empty() {
            state.layout.crops.insert(id, crop);
        }
    }
    for (anchor, drawn) in std::mem::take(&mut b.drawn).into_iter().chain(std::mem::take(&mut doc.drawn)) {
        match drawn {
            drawing::Drawn::Picture { image, position, crop } => {
                state.layout.anchored_pictures.push(super::AnchoredPicture { anchor, image, position, crop })
            }
            drawing::Drawn::Shape(shape) => state.layout.shapes.push(shape),
        }
    }
    doc.finish(&mut state, std::mem::take(&mut b.placed), &order)?;
    keep_anchored(&mut state);
    super::extras::settle_page_fields(&mut state);
    Ok(state)
}

/// Drops the pictures and shapes whose anchor paragraph is not in the document (that of a header no section kept).
fn keep_anchored(state: &mut State) {
    if state.layout.shapes.is_empty() && state.layout.anchored_pictures.is_empty() {
        return;
    }
    let mut ids = std::collections::HashSet::new();
    for block in &state.blocks {
        match block {
            Block::Paragraph(p) => {
                ids.insert(p.id);
            }
            Block::Table(t) => ids.extend(t.rows.iter().flatten().flat_map(|c| c.paragraphs.iter().map(|p| p.id))),
            _ => {}
        }
    }
    for section in &state.sections {
        ids.extend(section.header.iter().chain(&section.footer).map(|p| p.id));
    }
    ids.extend(state.layout.section_headers.values().flat_map(|v| v.paragraphs().map(|p| p.id)));
    ids.extend(state.footnotes.iter().flat_map(|n| n.paragraphs.iter().map(|p| p.id)));
    state.layout.shapes.retain(|s| ids.contains(&s.anchor));
    state.layout.anchored_pictures.retain(|p| ids.contains(&p.anchor));
}
