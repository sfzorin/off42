//! Strict RTF reader for plain/styled paragraphs and page settings.
use super::*;
use std::collections::HashMap;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Destination {
    #[default]
    Body,
    Header,
    Footer,
    FirstHeader,
    FirstFooter,
    LeftHeader,
    LeftFooter,
    /// The text of a footnote or endnote (`{\footnote …}`).
    Note,
}
#[derive(Clone, Default)]
struct Group {
    destination: Destination,
    style: TextStyle,
    link: Option<String>,
    font_table: bool,
    font_id: Option<i32>,
    font_charset: Option<i32>,
    font_codepage: Option<i32>,
    /// Active `\fN`; `None` means the document default font.
    font_index: Option<i32>,
    color_table: bool,
    skip: bool,
    optional_destination: bool,
    uc: usize,
    /// `\super`: the group's text is a note's reference mark or superscript text.
    superscript: bool,
    /// Length of the paragraph's text when the group began.
    text_start: usize,
    /// `\sub`: subscript text from `sub_start` on.
    subscript: bool,
    sub_start: usize,
}
fn fail(s: &str) -> Error {
    Error::Invalid(s.into())
}
#[derive(Clone, Default)]
struct CellBorderDef {
    active: bool,
    solid: bool,
    width: Option<u16>,
    color: Option<u32>,
}
struct Reader {
    groups: Vec<Group>,
    fonts: HashMap<i32, String>,
    /// Per-font `\fcharset` and `\cpg`, used to decode `\'xx` bytes.
    font_codepages: HashMap<i32, (Option<i32>, Option<i32>)>,
    lead_byte: Option<u8>,
    font_text: Vec<u16>,
    pending: Vec<u16>,
    runs: Vec<Run>,
    blocks: Vec<Block>,
    para: ParagraphStyle,
    page: PageSettings,
    next_id: u64,
    colors: Vec<Option<u32>>,
    color: u32,
    color_set: bool,
    encoding: &'static encoding_rs::Encoding,
    fallback: usize,
    projection: bool,
    default_font: i32,
    image_pending: bool,
    lists: std::collections::BTreeMap<u64, Vec<bool>>,
    list_overrides: std::collections::BTreeMap<u64, u64>,
    list_index: Option<u64>,
    list_level: u8,
    marker_text: bool,
    in_table: bool,
    table_rows: Vec<Vec<Cell>>,
    table_widths: Vec<u32>,
    row_widths: Vec<u32>,
    cell_boundary: u32,
    table_cells: Vec<Cell>,
    table_merge_flags: Vec<u8>,
    row_vertical_flags: Vec<u8>,
    table_vertical_flags: Vec<Vec<u8>>,
    table_row_borders: Vec<Vec<[Option<Border>; 4]>>,
    next_cell_vertical: u8,
    table_fills: Vec<Option<u32>>,
    table_borders: Vec<[Option<Border>; 4]>,
    next_borders: [CellBorderDef; 4],
    border_edge: Option<usize>,
    next_cell_fill: Option<u32>,
    next_cell_merge: u8,
    cell_paragraphs: Vec<Paragraph>,
    header: Vec<Paragraph>,
    footer: Vec<Paragraph>,
    fields: Vec<Field>,
    pending_fields: Vec<(usize, FieldKind)>,
    /// `\headerf`, `\footerf`, `\headerl` and `\footerl` (first-page and left-page headers and footers).
    variants: [Option<Vec<Paragraph>>; 4],
    title_page: bool,
    facing_pages: bool,
    list_levels: std::collections::BTreeMap<u64, std::collections::BTreeMap<u8, ListLevel>>,
    /// The row being read is a header row (`\trhdr`), and how many rows at the top of the table are.
    row_header: bool,
    header_rows: u16,
    layout: LayoutExtras,
    /// Drawn shapes waiting for the paragraph they are anchored to.
    pending_shapes: Vec<Shape>,
    /// Pictures placed at a position in a table cell, header or footer, waiting for their paragraph.
    pending_pictures: Vec<(Image, super::Anchor, super::Crop)>,
    /// The document's page (`\paperw` …), which `\sectd` gives a section again.
    doc_page: PageSettings,
    /// How the current section begins (`\sbk…`) and its page-number restart (`\pgnrestart`, `\pgnstarts`).
    section_start: super::SectionStart,
    page_restart: bool,
    page_number: u32,
    /// The current section has a header or footer of its own: default header and footer, first-page header and
    /// footer, left-page header and footer.
    seen: [bool; 6],
    /// The headers and footers a section without its own takes from the sections before it.
    inherited: [Vec<Paragraph>; 6],
    /// The first block of the current section.
    section_first_block: usize,
    /// Finished sections: their first block, page, headers and footers, title page and start.
    sections: Vec<FinishedSection>,
    /// Notes being read (innermost last), with the paragraph state of the text that holds their reference.
    notes: Vec<OpenNote>,
    /// Notes read, waiting for the paragraph that holds their reference (offset in it).
    pending_notes: Vec<(usize, Footnote)>,
    footnotes: Vec<Footnote>,
    /// `\chftn` since the last text: the next note is numbered automatically.
    chftn: bool,
    /// Superscript text of the paragraph (byte ranges): a note's custom reference mark when a note follows it,
    /// otherwise raised text.
    super_text: Vec<(usize, usize)>,
    /// Subscript text of the paragraph (byte ranges).
    sub_text: Vec<(usize, usize)>,
    /// The column `\colw` and `\colsr` describe (`\colno`, from 1), and the section's column widths and spaces.
    col_no: usize,
    col_widths: Vec<u32>,
    col_spaces: Vec<Option<u32>>,
}
/// A note being read: the group depth it began at, its class, citation, reference offset, paragraphs, and the
/// paragraph state of the text that holds it.
struct OpenNote {
    depth: usize,
    endnote: bool,
    citation: Option<String>,
    offset: usize,
    paragraphs: Vec<Paragraph>,
    saved: SavedText,
}
#[derive(Default)]
struct SavedText {
    runs: Vec<Run>,
    para: ParagraphStyle,
    pending_fields: Vec<(usize, FieldKind)>,
    pending_shapes: Vec<Shape>,
    pending_pictures: Vec<(Image, super::Anchor, super::Crop)>,
    list_index: Option<u64>,
    list_level: u8,
    marker_text: bool,
    super_text: Vec<(usize, usize)>,
    sub_text: Vec<(usize, usize)>,
    /// Notes waiting for the paragraph that holds their reference (those of a note's text are its own).
    pending_notes: Vec<(usize, Footnote)>,
}
/// A section read: its first block, page, headers and footers, title page and start.
type FinishedSection = (usize, PageSettings, [Option<Vec<Paragraph>>; 6], bool, super::SectionStart);
impl Reader {
    /// Ends the current section (`\sect`, or the end of the document): its headers and footers (those it has none
    /// of are copies of the previous section's, as in Word) and properties.
    fn close_section(&mut self) -> Result<(), Error> {
        let [first_header, first_footer, left_header, left_footer] = std::mem::take(&mut self.variants);
        let raw = [
            Some(std::mem::take(&mut self.header)),
            Some(std::mem::take(&mut self.footer)),
            first_header,
            first_footer,
            left_header,
            left_footer,
        ];
        let mut resolved: [Option<Vec<Paragraph>>; 6] = Default::default();
        for (i, paras) in raw.into_iter().enumerate() {
            let paras = paras.unwrap_or_default();
            if self.seen[i] {
                self.inherited[i] = paras.clone();
                resolved[i] = Some(paras).filter(|p| !p.is_empty());
            } else if !self.inherited[i].is_empty() {
                let mut copies = Vec::new();
                for p in self.inherited[i].clone() {
                    let id = self.next_id;
                    self.next_id = self.next_id.checked_add(1).ok_or(Error::Limit)?;
                    let fields: Vec<Field> = self.fields.iter().filter(|f| f.at.paragraph == p.id).cloned().collect();
                    for mut field in fields {
                        field.id = self.next_id;
                        self.next_id = self.next_id.checked_add(1).ok_or(Error::Limit)?;
                        field.at.paragraph = id;
                        self.fields.push(field);
                    }
                    copies.push(Paragraph { id, ..p });
                }
                resolved[i] = Some(copies);
            }
        }
        // Unequal columns when every column has its width (`\colw`); the space after each but the last is its
        // `\colsr`, else the section's `\colsx`.
        let n = usize::from(self.page.columns);
        if n > 1 && self.col_widths.len() == n && self.col_widths.iter().all(|w| *w > 0) {
            self.page.column_widths_twips = std::mem::take(&mut self.col_widths);
            self.page.column_gaps_twips = (0..n - 1).map(|k| self.col_spaces.get(k).copied().flatten().unwrap_or(self.page.column_gap)).collect();
        }
        self.col_widths.clear();
        self.col_spaces.clear();
        self.col_no = 0;
        let mut start = self.section_start;
        start.page_number_start = self.page_restart.then_some(self.page_number);
        self.sections.push((self.section_first_block, self.page.clone(), resolved, self.title_page, start));
        self.section_first_block = self.blocks.len();
        self.seen = [false; 6];
        Ok(())
    }
    fn flush(&mut self) -> Result<(), Error> {
        if !self.pending.is_empty() {
            let text =
                String::from_utf16(&self.pending).map_err(|_| fail("invalid RTF Unicode"))?;
            self.pending.clear();
            self.runs.push(Run {
                text,
                style: self
                    .groups
                    .last()
                    .ok_or_else(|| fail("unbalanced RTF"))?
                    .style
                    .clone(),
                link: self.groups.last().and_then(|g| g.link.clone()),
            });
        }
        Ok(())
    }
    /// Length in bytes of the current paragraph's text.
    fn text_len(&self) -> usize {
        self.runs.iter().map(|r| r.text.len()).sum::<usize>() + String::from_utf16_lossy(&self.pending).len()
    }
    /// Removes the paragraph's text from byte `start` on (after a flush) and returns it.
    fn cut_text(&mut self, start: usize) -> String {
        let mut text = String::new();
        let mut at = 0;
        for run in &mut self.runs {
            let end = at + run.text.len();
            if end > start {
                let cut = start.saturating_sub(at);
                text.push_str(&run.text[cut..]);
                run.text.truncate(cut);
            }
            at = end;
        }
        self.runs.retain(|r| !r.text.is_empty());
        text
    }
    fn save_text(&mut self) -> SavedText {
        SavedText {
            runs: std::mem::take(&mut self.runs),
            para: std::mem::take(&mut self.para),
            pending_fields: std::mem::take(&mut self.pending_fields),
            pending_shapes: std::mem::take(&mut self.pending_shapes),
            pending_pictures: std::mem::take(&mut self.pending_pictures),
            list_index: self.list_index.take(),
            list_level: std::mem::take(&mut self.list_level),
            marker_text: std::mem::take(&mut self.marker_text),
            super_text: std::mem::take(&mut self.super_text),
            sub_text: std::mem::take(&mut self.sub_text),
            pending_notes: std::mem::take(&mut self.pending_notes),
        }
    }
    /// `\footnote`: the note's reference is where the text stands (an automatic number after `\chftn`, or the
    /// superscript mark just before it as its citation).
    fn begin_note(&mut self) -> Result<(), Error> {
        self.flush()?;
        // A note may be referenced from the body, a table cell, a header or footer, or another note's text.
        if self.groups.len() < 2 {
            return Err(Error::Unsupported("RTF note outside a group".into()));
        }
        let len = self.text_len();
        let mut citation = None;
        let mut offset = len;
        if !self.chftn {
            if let Some(k) = self.super_text.iter().position(|(_, end)| *end == len) {
                let (start, _) = self.super_text.remove(k);
                citation = Some(self.cut_text(start));
                offset = start;
            }
        }
        self.chftn = false;
        let saved = self.save_text();
        let depth = self.groups.len();
        let g = self.groups.last_mut().unwrap();
        g.destination = Destination::Note;
        g.superscript = false;
        g.text_start = 0;
        self.notes.push(OpenNote { depth, endnote: false, citation, offset, paragraphs: Vec::new(), saved });
        Ok(())
    }
    /// The end of a note's group: its last paragraph, then the text that holds its reference again.
    fn end_note(&mut self) -> Result<(), Error> {
        self.flush()?;
        if !self.runs.is_empty() || !self.pending_fields.is_empty() || !self.pending_shapes.is_empty() || !self.pending_pictures.is_empty() {
            // The last paragraph of a note may end with the group instead of `\par`.
            let destination = self.groups.last().map(|g| g.destination);
            if let Some(g) = self.groups.last_mut() {
                g.destination = Destination::Note;
            }
            self.paragraph()?;
            if let (Some(g), Some(d)) = (self.groups.last_mut(), destination) {
                g.destination = d;
            }
        }
        let note = self.notes.pop().ok_or_else(|| fail("note"))?;
        if note.paragraphs.is_empty() {
            return Err(Error::Unsupported("RTF empty note".into()));
        }
        let saved = note.saved;
        self.runs = saved.runs;
        self.para = saved.para;
        self.pending_fields = saved.pending_fields;
        self.pending_shapes = saved.pending_shapes;
        self.pending_pictures = saved.pending_pictures;
        self.list_index = saved.list_index;
        self.list_level = saved.list_level;
        self.marker_text = saved.marker_text;
        self.chftn = false;
        self.super_text = saved.super_text;
        self.sub_text = saved.sub_text;
        // Notes referenced inside this note's text were given its paragraphs; those still waiting belong to the
        // text that holds this note.
        self.pending_notes = saved.pending_notes;
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).ok_or(Error::Limit)?;
        self.pending_notes.push((
            note.offset,
            Footnote { id, at: Position { paragraph: 0, offset: note.offset }, paragraphs: note.paragraphs, endnote: note.endnote, citation: note.citation },
        ));
        Ok(())
    }
    fn emit(&mut self, u: u16) -> Result<(), Error> {
        let g = self
            .groups
            .last()
            .ok_or_else(|| fail("RTF outside group"))?;
        if g.skip {
            return Ok(());
        }
        if g.color_table {
            if u == b';' as u16 {
                self.colors.push(if self.color_set {
                    Some(self.color)
                } else {
                    None
                });
                self.color = 0;
                self.color_set = false;
            } else if !(u as u8).is_ascii_whitespace() {
                return Err(fail("invalid color table"));
            }
            return Ok(());
        }
        if g.font_table {
            if u == b';' as u16 {
                let id = g.font_id.ok_or_else(|| fail("font without id"))?;
                let name =
                    String::from_utf16(&self.font_text).map_err(|_| fail("invalid font name"))?;
                self.font_text.clear();
                self.fonts.insert(id, name);
                let g = self.groups.last_mut().unwrap();
                let codepage = (g.font_charset.take(), g.font_codepage.take());
                self.font_codepages.insert(id, codepage);
            } else {
                self.font_text.push(u);
            }
        } else {
            self.pending.push(u);
            self.chftn = false;
        }
        Ok(())
    }
    fn field(&mut self, kind: FieldKind) -> Result<(), Error> {
        let prefix: usize = self.runs.iter().map(|r| r.text.len()).sum();
        let pending =
            String::from_utf16(&self.pending).map_err(|_| fail("invalid field position"))?;
        self.pending_fields.push((prefix + pending.len(), kind));
        Ok(())
    }
    fn flush_table(&mut self) -> Result<(), Error> {
        if self.table_rows.is_empty() {
            return Ok(());
        }
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).ok_or(Error::Limit)?;
        if self.header_rows > 0 {
            self.layout.header_rows.insert(id, std::mem::take(&mut self.header_rows));
        }
        let widths = std::mem::take(&mut self.table_widths);
        let mut table = Table {
            column_widths_twips: if widths.iter().all(|w| *w == 1440) {
                Vec::new()
            } else {
                widths
            },
            id,
            rows: std::mem::take(&mut self.table_rows),
        };
        let vertical = std::mem::take(&mut self.table_vertical_flags);
        let borders = std::mem::take(&mut self.table_row_borders);
        let height = table.rows.len();
        let width = table.rows[0].len();
        if vertical.len() != height
            || borders.len() != height
            || vertical.iter().any(|r| r.len() != width)
            || borders.iter().any(|r| r.len() != width)
        {
            return Err(fail("RTF table descriptor count"));
        }
        let horizontal = table
            .rows
            .iter()
            .map(|row| super::table_edit::horizontal_spans(row))
            .collect::<Result<Vec<_>, _>>()?;
        let mut consumed = vec![vec![false; width]; height];
        for row in 0..height {
            for col in 0..width {
                let span = horizontal[row][col] as usize;
                if span == 0 {
                    continue;
                }
                let flag = vertical[row][col];
                if vertical[row][col..col + span].iter().any(|f| *f != flag) {
                    return Err(Error::Unsupported("inconsistent RTF vertical merge".into()));
                }
                if flag == 2 {
                    if !consumed[row][col] {
                        return Err(fail("vertical merge continuation without anchor"));
                    }
                    continue;
                }
                if flag == 1 {
                    let mut bottom = row + 1;
                    while bottom < height
                        && horizontal[bottom][col] as usize == span
                        && vertical[bottom][col..col + span].iter().all(|f| *f == 2)
                    {
                        let fill = table.rows[row][col].fill;
                        let cell = &mut table.rows[bottom][col];
                        if cell.fill.is_some() && cell.fill != fill
                            || cell.paragraphs.len() != 1
                            || cell.paragraphs[0].style != ParagraphStyle::default()
                            || cell.paragraphs[0].runs.iter().any(|r| {
                                !r.text.is_empty()
                                    || r.link.is_some()
                                    || r.style != TextStyle::default()
                            })
                        {
                            return Err(Error::Unsupported(
                                "nonempty or differently styled vertical merge continuation".into(),
                            ));
                        }
                        cell.fill = None;
                        cell.col_span = 1;
                        consumed[bottom][col] = true;
                        bottom += 1;
                    }
                    table.rows[row][col].row_span =
                        u16::try_from(bottom - row).map_err(|_| Error::Limit)?;
                }
            }
        }
        let layout = super::table_edit::table_layout(&table)?;
        for row in 0..height {
            for col in 0..width {
                if layout[row][col] != (row, col) {
                    continue;
                }
                let h = table.rows[row][col].row_span as usize;
                let w = table.rows[row][col].col_span as usize;
                let all = borders[row..row + h]
                    .iter()
                    .flat_map(|r| r[col..col + w].iter())
                    .flat_map(|edges| edges.iter())
                    .filter_map(|b| b.as_ref())
                    .collect::<Vec<_>>();
                if let Some(first) = all.first() {
                    if all.iter().any(|b| *b != *first)
                        || (col..col + w).any(|c| {
                            borders[row][c][0].is_none() || borders[row + h - 1][c][2].is_none()
                        })
                        || (row..row + h).any(|r| {
                            borders[r][col][1].is_none() || borders[r][col + w - 1][3].is_none()
                        })
                    {
                        return Err(Error::Unsupported("nonuniform RTF cell borders".into()));
                    }
                    table.rows[row][col].border = Some((*first).clone());
                }
            }
        }
        self.blocks.push(Block::Table(table));
        Ok(())
    }
    fn paragraph(&mut self) -> Result<(), Error> {
        self.flush()?;
        if self.image_pending {
            self.image_pending = false;
            if !self.runs.is_empty() {
                return Err(Error::Unsupported("picture mixed with text".into()));
            }
            return Ok(());
        }
        if self.marker_text && self.para.list.is_none() {
            return Err(Error::Unsupported("RTF legacy list marker".into()));
        }
        self.marker_text = false;
        // Superscript text that is no note's mark, and subscript text, are raised or lowered runs.
        for (range, position) in std::mem::take(&mut self.super_text)
            .into_iter()
            .map(|r| (r, 1))
            .chain(std::mem::take(&mut self.sub_text).into_iter().map(|r| (r, -1)))
        {
            position_runs(&mut self.runs, range, position);
        }
        self.chftn = false;
        let id = self.next_id;
        self.next_id += 1;
        // Notes referenced in this paragraph (a note's own text keeps the notes referenced outside it aside, see
        // `save_text`).
        for (_, mut note) in std::mem::take(&mut self.pending_notes) {
            note.at.paragraph = id;
            self.footnotes.push(note);
        }
        let paragraph = Paragraph {
            id,
            style: self.para.clone(),
            runs: std::mem::take(&mut self.runs),
        };
        for (offset, kind) in std::mem::take(&mut self.pending_fields) {
            let field_id = self.next_id;
            self.next_id += 1;
            self.fields.push(Field {
                id: field_id,
                at: Position {
                    paragraph: id,
                    offset,
                },
                kind,
            });
        }
        // Drawings anchored to the paragraph (in the body, a table cell, a header or a footer).
        for mut shape in std::mem::take(&mut self.pending_shapes) {
            shape.anchor = id;
            self.layout.shapes.push(shape);
        }
        for (image, position, crop) in std::mem::take(&mut self.pending_pictures) {
            self.layout.anchored_pictures.push(super::AnchoredPicture { anchor: id, image, position, crop });
        }
        match self
            .groups
            .last()
            .map(|g| g.destination)
            .unwrap_or_default()
        {
            Destination::Header => self.header.push(paragraph),
            Destination::Footer => self.footer.push(paragraph),
            Destination::FirstHeader => self.variants[0].get_or_insert_with(Vec::new).push(paragraph),
            Destination::FirstFooter => self.variants[1].get_or_insert_with(Vec::new).push(paragraph),
            Destination::LeftHeader => self.variants[2].get_or_insert_with(Vec::new).push(paragraph),
            Destination::LeftFooter => self.variants[3].get_or_insert_with(Vec::new).push(paragraph),
            Destination::Note => self.notes.last_mut().ok_or_else(|| fail("note"))?.paragraphs.push(paragraph),
            Destination::Body => {
                if self.in_table {
                    self.cell_paragraphs.push(paragraph)
                } else {
                    self.flush_table()?;
                    self.blocks.push(Block::Paragraph(paragraph))
                }
            }
        };
        Ok(())
    }
    fn update_list(&mut self) -> Result<(), Error> {
        self.para.list = if let Some(ls) = self.list_index {
            let id = *self
                .list_overrides
                .get(&ls)
                .ok_or_else(|| fail("unknown list override"))?;
            let numbered = *self
                .lists
                .get(&id)
                .and_then(|v| v.get(self.list_level as usize))
                .ok_or_else(|| fail("unknown list level"))?;
            Some(ListMarker {
                id,
                level: self.list_level,
                numbered,
            })
        } else {
            None
        };
        Ok(())
    }
    fn control(&mut self, word: &str, arg: Option<i32>) -> Result<(), Error> {
        if self.groups.last().ok_or_else(|| fail("group"))?.skip {
            return Ok(());
        }
        if self.groups.last().unwrap().optional_destination {
            if word == "shppict" {
                // Word's picture of a shape: the `{\pict}` inside is the picture.
                self.groups.last_mut().unwrap().optional_destination = false;
                return Ok(());
            }
            if matches!(word, "generator" | "info" | "xmlnstbl" | "fldinst") {
                let g = self.groups.last_mut().unwrap();
                g.skip = true;
                g.optional_destination = false;
                return Ok(());
            }
            return Err(Error::Unsupported(format!(
                "RTF optional destination {word}"
            )));
        }
        if matches!(word, "generator" | "info" | "nonshppict") {
            self.groups.last_mut().unwrap().skip = true;
            return Ok(());
        }
        if word == "colortbl" {
            self.groups.last_mut().unwrap().color_table = true;
            return Ok(());
        }
        if self.groups.last().unwrap().color_table {
            let n = u32::try_from(arg.ok_or_else(|| fail("color"))?).map_err(|_| fail("color"))?;
            if n > 255 {
                return Err(fail("color"));
            }
            match word {
                "red" => self.color = (self.color & 0x00ffff) | (n << 16),
                "green" => self.color = (self.color & 0xff00ff) | (n << 8),
                "blue" => self.color = (self.color & 0xffff00) | n,
                _ => return Err(Error::Unsupported(format!("RTF color control {word}"))),
            }
            self.color_set = true;
            return Ok(());
        }
        if word == "fonttbl" {
            self.groups
                .last_mut()
                .ok_or_else(|| fail("group"))?
                .font_table = true;
            return Ok(());
        }
        if self.groups.last().ok_or_else(|| fail("group"))?.font_table {
            if word == "f" {
                self.groups.last_mut().unwrap().font_id = arg;
            } else if word == "fcharset" {
                self.groups.last_mut().unwrap().font_charset = arg;
            } else if word == "cpg" {
                self.groups.last_mut().unwrap().font_codepage = arg;
            } else if !matches!(
                word,
                "fnil"
                    | "froman"
                    | "fswiss"
                    | "fmodern"
                    | "fscript"
                    | "fdecor"
                    | "ftech"
                    | "fbidi"
                    | "fcharset"
                    | "fprq"
                    | "cpg"
            ) {
                return Err(Error::Unsupported(format!("RTF font control {word}")));
            }
            return Ok(());
        }
        match word {
            "header" | "headerr" | "footer" | "footerr" | "headerf" | "footerf" | "headerl" | "footerl" => {
                let (destination, slot) = match word {
                    "header" | "headerr" => (Destination::Header, 0),
                    "footer" | "footerr" => (Destination::Footer, 1),
                    "headerf" => (Destination::FirstHeader, 2),
                    "footerf" => (Destination::FirstFooter, 3),
                    "headerl" => (Destination::LeftHeader, 4),
                    _ => (Destination::LeftFooter, 5),
                };
                self.groups.last_mut().unwrap().destination = destination;
                self.seen[slot] = true;
            }
            "sect" => {
                if !self.runs.is_empty() || !self.pending.is_empty() {
                    self.paragraph()?;
                }
                if self.in_table {
                    return Err(Error::Unsupported("RTF section break in a table".into()));
                }
                self.flush_table()?;
                self.close_section()?;
            }
            "sectd" => {
                self.page = self.doc_page.clone();
                self.col_widths.clear();
                self.col_spaces.clear();
                self.col_no = 0;
                self.section_start = Default::default();
                self.page_restart = false;
                self.page_number = 1;
                self.title_page = false;
            }
            "sbknone" | "sbkcol" | "sbkpage" | "sbkeven" | "sbkodd" => {
                use super::SectionBreakKind as Kind;
                self.section_start.kind = match word {
                    "sbknone" => Kind::Continuous,
                    "sbkcol" => Kind::NextColumn,
                    "sbkeven" => Kind::EvenPage,
                    "sbkodd" => Kind::OddPage,
                    _ => Kind::NextPage,
                };
            }
            "pgnrestart" => self.page_restart = true,
            "pgncont" => self.page_restart = false,
            "pgnstarts" => {
                self.page_number = u32::try_from(arg.ok_or_else(|| fail("page number"))?).map_err(|_| fail("page number"))?
            }
            "lndscpsxn" | "landscape" => {}
            "pgndec" | "pgnlcrm" | "pgnucrm" | "pgnlcltr" | "pgnucltr" => {
                self.page.page_number_format = match word {
                    "pgnlcrm" => PageNumberFormat::LowerRoman,
                    "pgnucrm" => PageNumberFormat::UpperRoman,
                    "pgnlcltr" => PageNumberFormat::LowerLetter,
                    "pgnucltr" => PageNumberFormat::UpperLetter,
                    _ => PageNumberFormat::Decimal,
                };
            }
            "cols" => {
                let n = arg.unwrap_or(1);
                if !(1..=12).contains(&n) {
                    return Err(Error::Unsupported("RTF columns".into()));
                }
                self.page.columns = n as u8;
            }
            "linebetcol" => self.page.column_rule = arg.unwrap_or(1) != 0,
            "colno" => {
                let n = usize::try_from(arg.ok_or_else(|| fail("column number"))?).map_err(|_| fail("column number"))?;
                if !(1..=12).contains(&n) {
                    return Err(Error::Unsupported("RTF columns".into()));
                }
                self.col_no = n;
            }
            "colw" | "colsr" => {
                let v = u32::try_from(arg.ok_or_else(|| fail("column width"))?).map_err(|_| fail("column width"))?;
                let k = self.col_no.checked_sub(1).ok_or_else(|| fail("column width without \\colno"))?;
                if word == "colw" {
                    if self.col_widths.len() <= k {
                        self.col_widths.resize(k + 1, 0);
                    }
                    self.col_widths[k] = v;
                } else {
                    if self.col_spaces.len() <= k {
                        self.col_spaces.resize(k + 1, None);
                    }
                    self.col_spaces[k] = Some(v);
                }
            }
            "colsx" => {
                self.page.column_gap = u32::try_from(arg.ok_or_else(|| fail("column gap"))?).map_err(|_| fail("column gap"))?
            }
            "titlepg" => self.title_page = arg.unwrap_or(1) != 0,
            "facingp" => self.facing_pages = arg.unwrap_or(1) != 0,
            "trhdr" if self.in_table => self.row_header = true,
            "chpgn" => self.field(FieldKind::PageNumber)?,
            "footnote" => self.begin_note()?,
            "ftnalt" if self.groups.last().is_some_and(|g| g.destination == Destination::Note) => {
                self.notes.last_mut().ok_or_else(|| fail("note"))?.endnote = true;
            }
            "chftn" => {
                self.flush()?;
                self.chftn = true;
            }
            "super" | "sub" | "nosupersub" => {
                self.flush()?;
                let on = arg.unwrap_or(1) != 0;
                let len = self.text_len();
                let g = self.groups.last_mut().unwrap();
                // `\super` ends subscript and `\sub` superscript; `\super0`, `\sub0` and `\nosupersub` end them.
                let (sup, sub) = match word {
                    "super" => (on, g.subscript && !on),
                    "sub" => (g.superscript && !on, on),
                    _ => (false, false),
                };
                let mut ended = (None, None);
                if g.superscript && !sup && len > g.text_start {
                    ended.0 = Some((g.text_start, len));
                }
                if g.subscript && !sub && len > g.sub_start {
                    ended.1 = Some((g.sub_start, len));
                }
                if sup && !g.superscript {
                    g.text_start = len;
                }
                if sub && !g.subscript {
                    g.sub_start = len;
                }
                g.superscript = sup;
                g.subscript = sub;
                self.super_text.extend(ended.0);
                self.sub_text.extend(ended.1);
            }
            "rtf" if arg == Some(1) => {}
            "ansi" => {}
            "field" | "fldrslt" | "flddirty" => {}
            "uc" => {
                let n = usize::try_from(arg.ok_or_else(|| fail("uc"))?).map_err(|_| fail("uc"))?;
                if n > 16 {
                    return Err(fail("uc"));
                }
                self.groups.last_mut().unwrap().uc = n;
            }
            "ansicpg" => {
                let n = arg.ok_or_else(|| fail("codepage"))?;
                let name = format!("windows-{n}");
                self.encoding = encoding_rs::Encoding::for_label(name.as_bytes())
                    .ok_or_else(|| Error::Unsupported(format!("RTF codepage {n}")))?;
            }
            "deff" => self.default_font = arg.ok_or_else(|| fail("default font"))?,
            "deflang" | "viewkind" | "viewscale" | "nouicompat" | "fet" => {}
            "lang" | "langfe" if self.projection => {}
            "trgaph"|"trpaddl"|"trpaddr" if self.projection&&matches!(arg,Some(0|10))=>{},
            "trpaddfl"|"trpaddfr" if self.projection&&arg==Some(3)=>{},
            "cf" | "highlight" => {
                self.flush()?;
                let n = usize::try_from(arg.ok_or_else(|| fail("color index"))?)
                    .map_err(|_| fail("color index"))?;
                let c = *self.colors.get(n).ok_or_else(|| fail("unknown color"))?;
                let t = &mut self.groups.last_mut().unwrap().style;
                if word == "cf" {
                    t.color = c
                } else {
                    t.highlight = c
                }
            }
            "plain" => {
                self.flush()?;
                let mut style = TextStyle::default();
                if let Some(font) = self.fonts.get(&self.default_font) {
                    style.font = font.clone();
                }
                let g = self.groups.last_mut().unwrap();
                g.style = style;
                g.font_index = None;
            }
            "f" => {
                self.flush()?;
                let n = arg.ok_or_else(|| fail("font index"))?;
                let font = self.fonts.get(&n).ok_or_else(|| fail("unknown font"))?.clone();
                let g = self.groups.last_mut().unwrap();
                g.style.font = font;
                g.font_index = Some(n);
            }
            "fs" => {
                self.flush()?;
                self.groups.last_mut().unwrap().style.size_half_points =
                    u16::try_from(arg.ok_or_else(|| fail("font size"))?)
                        .map_err(|_| fail("font size"))?;
            }
            "ulnone" => {
                // RichEdit closes underlined runs with \ulnone rather than \ul0.
                self.flush()?;
                self.groups.last_mut().unwrap().style.underline = false;
            }
            "b" | "i" | "ul" | "strike" => {
                self.flush()?;
                let on = arg.unwrap_or(1) != 0;
                let t = &mut self.groups.last_mut().unwrap().style;
                match word {
                    "b" => t.bold = on,
                    "i" => t.italic = on,
                    "ul" => t.underline = on,
                    _ => t.strike = on,
                }
            }
            "trowd" => {
                if self.in_table {
                    return Err(fail("nested table"));
                }
                self.in_table = true;
                self.row_header = false;
                self.table_cells.clear();
                self.row_widths.clear();
                self.cell_boundary = 0;
                self.table_merge_flags.clear();
                self.row_vertical_flags.clear();
                self.next_cell_vertical = 0;
                self.table_fills.clear();
                self.table_borders.clear();
                self.next_borders = Default::default();
                self.border_edge = None;
                self.next_cell_fill = None;
                self.next_cell_merge = 0;
                self.cell_paragraphs.clear();
            }
            "clbrdrt" | "clbrdrl" | "clbrdrb" | "clbrdrr" if self.in_table => {
                let index = match word {
                    "clbrdrt" => 0,
                    "clbrdrl" => 1,
                    "clbrdrb" => 2,
                    _ => 3,
                };
                if self.next_borders[index].active {
                    return Err(fail("duplicate cell border"));
                }
                self.next_borders[index].active = true;
                self.border_edge = Some(index);
            }
            "brdrs" if self.in_table && self.border_edge.is_some() => {
                self.next_borders[self.border_edge.unwrap()].solid = true
            }
            "brdrw" if self.in_table && self.border_edge.is_some() => {
                self.next_borders[self.border_edge.unwrap()].width = Some(
                    u16::try_from(arg.ok_or_else(|| fail("border width"))?)
                        .map_err(|_| fail("border width"))?,
                );
            }
            "brdrcf" if self.in_table && self.border_edge.is_some() => {
                let index = usize::try_from(arg.ok_or_else(|| fail("border color"))?)
                    .map_err(|_| fail("border color"))?;
                self.next_borders[self.border_edge.unwrap()].color = Some(
                    self.colors
                        .get(index)
                        .and_then(|v| *v)
                        .ok_or_else(|| fail("border color"))?,
                );
            }
            "clcbpat" if self.in_table => {
                let index = usize::try_from(arg.ok_or_else(|| fail("cell color index"))?)
                    .map_err(|_| fail("cell color index"))?;
                self.next_cell_fill = *self
                    .colors
                    .get(index)
                    .ok_or_else(|| fail("unknown cell color"))?;
            }
            "clshdng" if self.in_table && arg.unwrap_or(0) == 0 => {}
            "clvmgf" if self.in_table && self.next_cell_vertical == 0 => {
                self.next_cell_vertical = 1
            }
            "clvmrg" if self.in_table && self.next_cell_vertical == 0 => {
                self.next_cell_vertical = 2
            }
            "clmgf" if self.in_table && self.next_cell_merge == 0 => self.next_cell_merge = 1,
            "clmrg" if self.in_table && self.next_cell_merge == 0 => self.next_cell_merge = 2,
            "cellx" if self.in_table => {
                let boundary = u32::try_from(arg.ok_or_else(|| fail("cell boundary"))?)
                    .map_err(|_| fail("cell boundary"))?;
                let width = boundary
                    .checked_sub(self.cell_boundary)
                    .filter(|w| *w > 0 && *w <= 2_000_000)
                    .ok_or_else(|| fail("cell width"))?;
                self.row_widths.push(width);
                self.cell_boundary = boundary;
                let mut border: [Option<Border>; 4] = Default::default();
                for (i, b) in self.next_borders.iter().enumerate() {
                    if !b.active {
                        continue;
                    }
                    if !b.solid {
                        return Err(Error::Unsupported("RTF cell border style".into()));
                    }
                    let width_twips = b
                        .width
                        .filter(|v| *v > 0)
                        .ok_or_else(|| fail("border width"))?;
                    border[i] = Some(Border {
                        width_twips,
                        color: b.color.ok_or_else(|| fail("border color"))?,
                    });
                }
                self.table_borders.push(border);
                self.next_borders = Default::default();
                self.border_edge = None;
                self.table_merge_flags.push(self.next_cell_merge);
                self.row_vertical_flags.push(self.next_cell_vertical);
                self.next_cell_vertical = 0;
                self.table_fills.push(self.next_cell_fill.take());
                self.next_cell_merge = 0;
            }
            "intbl" if self.in_table => {}
            "cell" if self.in_table => {
                self.flush()?;
                if !self.runs.is_empty() || self.cell_paragraphs.is_empty() {
                    self.paragraph()?;
                }
                self.table_cells.push(Cell {
                    paragraphs: std::mem::take(&mut self.cell_paragraphs),
                    row_span: 1,
                    col_span: 1,
                    border: None,
                    fill: None,
                });
            }
            "row" if self.in_table => {
                if !self.runs.is_empty()
                    || !self.cell_paragraphs.is_empty()
                    || self.table_cells.is_empty()
                {
                    return Err(fail("incomplete table row"));
                }
                if self.table_widths.is_empty() {
                    self.table_widths = self.row_widths.clone();
                } else if self.table_widths != self.row_widths {
                    return Err(Error::Unsupported(
                        "RTF table rows with different column widths".into(),
                    ));
                }
                if self.table_merge_flags.len() != self.table_cells.len() {
                    return Err(fail("table cell definitions"));
                }
                if self.table_fills.len() != self.table_cells.len() {
                    return Err(fail("table cell colors"));
                }
                if self.table_borders.len() != self.table_cells.len() {
                    return Err(fail("table cell borders"));
                }
                for (cell, fill) in self.table_cells.iter_mut().zip(&self.table_fills) {
                    cell.fill = *fill;
                }
                let mut anchor: Option<usize> = None;
                for (i, flag) in self.table_merge_flags.iter().copied().enumerate() {
                    match flag {
                        0 => anchor = None,
                        1 => anchor = Some(i),
                        2 => {
                            let start =
                                anchor.ok_or_else(|| fail("merge continuation without anchor"))?;
                            let anchor_fill = self.table_cells[start].fill;
                            let covered = &mut self.table_cells[i];
                            if covered.fill.is_some() && covered.fill != anchor_fill {
                                return Err(Error::Unsupported(
                                    "different backgrounds within RTF merged cell".into(),
                                ));
                            }
                            covered.fill = None;
                            self.table_cells[start].col_span = self.table_cells[start]
                                .col_span
                                .checked_add(1)
                                .ok_or(Error::Limit)?;
                        }
                        _ => unreachable!(),
                    }
                }
                super::table_edit::horizontal_spans(&self.table_cells)?;
                if self.row_vertical_flags.len() != self.table_cells.len() {
                    return Err(fail("table vertical cell definitions"));
                }
                self.table_vertical_flags
                    .push(std::mem::take(&mut self.row_vertical_flags));
                self.table_row_borders
                    .push(std::mem::take(&mut self.table_borders));
                if self.row_header && usize::from(self.header_rows) == self.table_rows.len() {
                    self.header_rows += 1;
                }
                self.table_rows.push(std::mem::take(&mut self.table_cells));
                self.in_table = false;
            }
            "tab" => self.emit(9)?,
            "par" => self.paragraph()?,
            "pard" => {
                self.para = ParagraphStyle::default();
                self.list_index = None;
                self.list_level = 0;
            }
            "ls" => {
                let n = u64::try_from(arg.ok_or_else(|| fail("list index"))?)
                    .map_err(|_| fail("list index"))?;
                self.list_index = if n == 0 { None } else { Some(n) };
                self.update_list()?;
            }
            "ilvl" => {
                self.list_level = u8::try_from(arg.ok_or_else(|| fail("list level"))?)
                    .map_err(|_| fail("list level"))?;
                self.update_list()?;
            }
            "keepn" => self.para.keep_with_next = arg.unwrap_or(1) != 0,
            "keep" => self.para.keep_lines = arg.unwrap_or(1) != 0,
            "pagebb" => self.para.page_break_before = arg.unwrap_or(1) != 0,
            "outlinelevel" => {
                self.para.outline_level = Some(
                    u8::try_from(arg.ok_or_else(|| fail("outline level"))?)
                        .map_err(|_| fail("outline level"))?,
                )
            }
            "ql" => self.para.alignment = Alignment::Left,
            "qc" => self.para.alignment = Alignment::Center,
            "qr" => self.para.alignment = Alignment::Right,
            "qj" => self.para.alignment = Alignment::Justify,
            "tx" => {
                let n = arg.ok_or_else(|| fail("tab stop"))?;
                if n < 0 {
                    return Err(fail("tab stop"));
                }
                self.para.tabs_twips.push(n);
            }
            "li" => self.para.left_twips = arg.ok_or_else(|| fail("indent"))?,
            "ri" => self.para.right_twips = arg.ok_or_else(|| fail("indent"))?,
            "fi" => self.para.first_line_twips = arg.ok_or_else(|| fail("indent"))?,
            "sb" => {
                self.para.before_twips = u32::try_from(arg.ok_or_else(|| fail("spacing"))?)
                    .map_err(|_| fail("spacing"))?
            }
            "sa" => {
                self.para.after_twips = u32::try_from(arg.ok_or_else(|| fail("spacing"))?)
                    .map_err(|_| fail("spacing"))?
            }
            "sl" => {
                self.para.line_twips = arg.ok_or_else(|| fail("spacing"))?;
                self.para.line_multiple_240 = 0;
            }
            "slmult" if arg == Some(1) => {
                self.para.line_multiple_240 = self.para.line_twips.unsigned_abs();
                self.para.line_twips = 0;
            }
            "slmult" if arg == Some(0) => {}
            "paperw" | "paperh" | "margl" | "margr" | "margt" | "margb" | "headery" | "footery" | "pgwsxn"
            | "pghsxn" | "marglsxn" | "margrsxn" | "margtsxn" | "margbsxn" => {
                let n = u32::try_from(arg.ok_or_else(|| fail("page geometry"))?)
                    .map_err(|_| fail("page geometry"))?;
                // Document-wide settings are also what `\sectd` gives a section.
                let document = matches!(word, "paperw" | "paperh" | "margl" | "margr" | "margt" | "margb");
                for page in [&mut self.page, &mut self.doc_page].into_iter().take(if document { 2 } else { 1 }) {
                    match word {
                        "paperw" | "pgwsxn" => page.width_twips = n,
                        "paperh" | "pghsxn" => page.height_twips = n,
                        "margl" | "marglsxn" => page.margin_left = n,
                        "margr" | "margrsxn" => page.margin_right = n,
                        "margt" | "margtsxn" => page.margin_top = n,
                        "margb" | "margbsxn" => page.margin_bottom = n,
                        "headery" => page.header_distance_twips = n,
                        _ => page.footer_distance_twips = n,
                    }
                }
            }
            _ => return Err(Error::Unsupported(format!("RTF control {word}"))),
        }
        Ok(())
    }
}
fn codepage_encoding(codepage: i32) -> Option<&'static encoding_rs::Encoding> {
    match codepage {
        932 => Some(encoding_rs::SHIFT_JIS),
        936 => Some(encoding_rs::GBK),
        949 => Some(encoding_rs::EUC_KR),
        950 => Some(encoding_rs::BIG5),
        874 | 1250..=1258 => {
            encoding_rs::Encoding::for_label(format!("windows-{codepage}").as_bytes())
        }
        _ => None,
    }
}
impl Reader {
    /// Encoding for `\'xx` bytes under the active font. RichEdit tags typed text with
    /// the charset of the keyboard layout in use, e.g. `\fcharset204` for Russian.
    fn byte_encoding(&self) -> Result<&'static encoding_rs::Encoding, Error> {
        let font = self
            .groups
            .last()
            .and_then(|g| g.font_index)
            .unwrap_or(self.default_font);
        let codepage = match self.font_codepages.get(&font) {
            Some(&(_, Some(codepage))) => codepage,
            Some(&(Some(charset), None)) => match charset {
                0 | 1 => return Ok(self.encoding),
                128 => 932,
                129 => 949,
                134 => 936,
                136 => 950,
                161 => 1253,
                162 => 1254,
                163 => 1258,
                177 => 1255,
                178 => 1256,
                186 => 1257,
                204 => 1251,
                222 => 874,
                238 => 1250,
                other => return Err(Error::Unsupported(format!("RTF font charset {other}"))),
            },
            _ => return Ok(self.encoding),
        };
        codepage_encoding(codepage)
            .ok_or_else(|| Error::Unsupported(format!("RTF font codepage {codepage}")))
    }
    fn decode_byte(&mut self, byte: u8) -> Result<(), Error> {
        let encoding = self.byte_encoding()?;
        let data = if encoding.is_single_byte() {
            vec![byte]
        } else if let Some(lead) = self.lead_byte.take() {
            vec![lead, byte]
        } else if byte >= 0x81 {
            self.lead_byte = Some(byte);
            return Ok(());
        } else {
            vec![byte]
        };
        let (decoded, bad) = encoding.decode_without_bom_handling(&data);
        if bad {
            return Err(fail("invalid codepage byte"));
        }
        for u in decoded.encode_utf16() {
            self.emit(u)?
        }
        Ok(())
    }
}
/// Raises (`position` 1) or lowers (-1) the text of `runs` in byte range `range`, splitting runs at its ends.
fn position_runs(runs: &mut Vec<Run>, range: (usize, usize), position: i8) {
    let (start, end) = range;
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut at = 0;
    for run in runs.drain(..) {
        let (a, b) = (at, at + run.text.len());
        at = b;
        if b <= start || a >= end {
            out.push(run);
            continue;
        }
        let cut = |x: usize| x.clamp(a, b) - a;
        let (s, e) = (cut(start), cut(end));
        if !run.text.is_char_boundary(s) || !run.text.is_char_boundary(e) {
            out.push(run);
            continue;
        }
        for (k, piece) in [&run.text[..s], &run.text[s..e], &run.text[e..]].into_iter().enumerate() {
            if piece.is_empty() {
                continue;
            }
            let mut style = run.style.clone();
            if k == 1 {
                super::extras::set_vertical_position(&mut style, position);
            }
            out.push(Run { text: piece.to_owned(), style, link: run.link.clone() });
        }
    }
    *runs = out;
}
pub(super) fn decode(bytes: &[u8]) -> Result<State, Error> {
    let mut state = decode_inner(bytes, false)?;
    super::extras::settle_page_fields(&mut state);
    Ok(state)
}
pub(super) fn decode_projection(bytes: &[u8]) -> Result<State, Error> {
    let mut state = decode_inner(bytes, true)?;
    super::extras::settle_page_fields(&mut state);
    Ok(state)
}
fn decode_inner(bytes: &[u8], projection: bool) -> Result<State, Error> {
    if !bytes.starts_with(b"{\\rtf1") {
        return Err(fail("missing RTF header"));
    }
    let mut r = Reader {
        groups: vec![],
        fonts: HashMap::new(),
        font_codepages: HashMap::new(),
        lead_byte: None,
        font_text: vec![],
        pending: vec![],
        runs: vec![],
        blocks: vec![],
        para: ParagraphStyle::default(),
        page: PageSettings::default(),
        next_id: 1,
        colors: vec![],
        color: 0,
        color_set: false,
        encoding: encoding_rs::WINDOWS_1252,
        fallback: 0,
        projection,
        default_font: 0,
        image_pending: false,
        lists: Default::default(),
        list_overrides: Default::default(),
        list_index: None,
        list_level: 0,
        marker_text: false,
        in_table: false,
        table_rows: vec![],
        table_widths: vec![],
        row_widths: vec![],
        cell_boundary: 0,
        table_cells: vec![],
        table_merge_flags: vec![],
        row_vertical_flags: vec![],
        table_vertical_flags: vec![],
        table_row_borders: vec![],
        next_cell_vertical: 0,
        table_fills: vec![],
        table_borders: vec![],
        next_borders: Default::default(),
        border_edge: None,
        next_cell_fill: None,
        next_cell_merge: 0,
        cell_paragraphs: vec![],
        header: vec![],
        footer: vec![],
        fields: vec![],
        pending_fields: vec![],
        variants: Default::default(),
        title_page: false,
        facing_pages: false,
        list_levels: Default::default(),
        row_header: false,
        header_rows: 0,
        layout: LayoutExtras::default(),
        pending_shapes: vec![],
        pending_pictures: vec![],
        doc_page: PageSettings::default(),
        section_start: Default::default(),
        page_restart: false,
        page_number: 1,
        seen: [false; 6],
        inherited: Default::default(),
        section_first_block: 0,
        sections: Vec::new(),
        notes: Vec::new(),
        pending_notes: Vec::new(),
        footnotes: Vec::new(),
        chftn: false,
        super_text: Vec::new(),
        sub_text: Vec::new(),
        col_no: 0,
        col_widths: Vec::new(),
        col_spaces: Vec::new(),
    };
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        i += 1;
        match b {
            b'{' => {
                if bytes[i..].starts_with(b"\\*\\listtable") {
                    let start = i - 1;
                    let end = super::rtf_lists::group_end(bytes, start)?;
                    r.lists = super::rtf_lists::definitions(&bytes[start..end])?;
                    r.list_levels = super::rtf_lists::levels(&bytes[start..end])?;
                    i = end;
                    continue;
                }
                if bytes[i..].starts_with(b"\\*\\listoverridetable") {
                    let start = i - 1;
                    let end = super::rtf_lists::group_end(bytes, start)?;
                    r.list_overrides = super::rtf_lists::overrides(&bytes[start..end])?;
                    i = end;
                    continue;
                }
                if bytes[i..].starts_with(b"\\pntext") {
                    let start = i - 1;
                    let end = super::rtf_lists::group_end(bytes, start)?;
                    r.marker_text = true;
                    i = end;
                    continue;
                }
                if bytes[i..].starts_with(b"\\pict") {
                    r.flush()?;
                    if r.groups.last().is_some_and(|g| g.destination == Destination::Note) {
                        if r.projection {
                            return Err(Error::Unsupported("RTF inline picture in a note".into()));
                        }
                        // A picture set in a note's text: notes hold paragraphs only, so it is kept as a picture
                        // anchored to its paragraph, at the paragraph's start with the text below it.
                        let start = i - 1;
                        let end = super::rtf_picture::group_end(bytes, start)?;
                        let image = super::rtf_picture::parse(&bytes[start..end], r.next_id)?;
                        r.next_id = r.next_id.checked_add(1).ok_or(Error::Limit)?;
                        let crop = super::rtf_picture::crop(&bytes[start..end]);
                        let position = super::Anchor { wrap: super::extras::Wrap::TopBottom, ..Default::default() };
                        r.pending_pictures.push((image, position, crop));
                        i = end;
                        continue;
                    }
                    if !r.runs.is_empty() || r.image_pending {
                        return Err(Error::Unsupported("picture mixed with text".into()));
                    }
                    if !r.in_table { r.flush_table()?; }
                    let start = i - 1;
                    let end = super::rtf_picture::group_end(bytes,start)?;
                    let image = if r.projection{super::rtf_picture::parse_projection(&bytes[start..end],r.next_id)?}else{super::rtf_picture::parse(&bytes[start..end], r.next_id)?};
                    if !r.projection {
                        let crop = super::rtf_picture::crop(&bytes[start..end]);
                        if !crop.is_empty() {
                            r.layout.crops.insert(image.id, crop);
                        }
                    }
                    r.next_id += 1;
                    r.blocks.push(Block::Image(image));
                    r.image_pending = true;
                    i = end;
                    continue;
                }
                if bytes[i..].starts_with(b"\\shp") && !bytes.get(i + 4).is_some_and(u8::is_ascii_alphabetic) {
                    let start = i - 1;
                    let end = super::rtf_lists::group_end(bytes, start)?;
                    if r.projection {
                        return Err(Error::Unsupported("RTF drawing in the editing projection".into()));
                    }
                    let nested = r.in_table || r.groups.last().is_some_and(|g| g.destination != Destination::Body);
                    r.flush()?;
                    let (drawing, (inner_shapes, inner_pictures)) = super::rtf_shape::parse_nested(&bytes[start..end], &bytes[..start], &mut r.next_id)?;
                    // Drawings in a text box's paragraphs are anchored to them already.
                    r.layout.shapes.extend(inner_shapes);
                    r.layout.anchored_pictures.extend(inner_pictures);
                    match drawing {
                        super::rtf_shape::Drawing::Picture(image, anchor, crop) if nested => {
                            r.pending_pictures.push((image, anchor, crop));
                        }
                        super::rtf_shape::Drawing::Picture(image, anchor, crop) => {
                            r.flush_table()?;
                            r.layout.floats.insert(image.id, anchor);
                            if !crop.is_empty() {
                                r.layout.crops.insert(image.id, crop);
                            }
                            r.blocks.push(Block::Image(image));
                        }
                        super::rtf_shape::Drawing::Shape(shape) => r.pending_shapes.push(shape),
                    }
                    i = end;
                    continue;
                }
                if !r.groups.is_empty() {
                    r.flush()?;
                }
                let mut g = r.groups.last().cloned().unwrap_or_else(|| Group {
                    uc: 1,
                    ..Group::default()
                });
                g.text_start = r.text_len();
                if bytes[i..].starts_with(b"\\field") {
                    let start = i - 1;
                    let end = super::rtf_lists::group_end(bytes, start)?;
                    match super::rtf_field::parse(&bytes[start..end])? {
                        super::rtf_field::Parsed::Hyperlink(url) => g.link = Some(url),
                        super::rtf_field::Parsed::PageNumber => {
                            r.field(FieldKind::PageNumber)?;
                            i = end;
                            continue;
                        }
                        super::rtf_field::Parsed::PageCount => {
                            r.field(FieldKind::PageCount)?;
                            i = end;
                            continue;
                        }
                        super::rtf_field::Parsed::Other(kind) => {
                            r.field(kind)?;
                            i = end;
                            continue;
                        }
                    }
                }
                r.groups.push(g)
            }
            b'}' => {
                r.flush()?;
                // RTF permits the final body paragraph to end at the root brace.
                // Finish it while its destination and text style are still active.
                if r.groups.len() == 1 && !r.in_table
                    && (!r.runs.is_empty() || r.image_pending || r.blocks.is_empty()) {
                    r.paragraph()?;
                }
                let ended = r.groups.pop().ok_or_else(|| fail("unbalanced RTF"))?;
                if ended.superscript && !r.groups.last().is_some_and(|g| g.superscript) {
                    let end = r.text_len();
                    let own_mark = ended.destination == Destination::Note
                        && ended.text_start == 0
                        && r.notes.last().is_some_and(|n| n.paragraphs.is_empty() && n.citation.as_deref().is_some_and(|c| c.len() == end));
                    if own_mark {
                        // A note's custom mark at the start of its text: the citation, not text.
                        r.cut_text(0);
                    } else if end > ended.text_start {
                        r.super_text.push((ended.text_start, end));
                    }
                }
                if ended.subscript && !r.groups.last().is_some_and(|g| g.subscript) {
                    let end = r.text_len();
                    if end > ended.sub_start {
                        r.sub_text.push((ended.sub_start, end));
                    }
                }
                if r.notes.last().is_some_and(|n| r.groups.len() < n.depth) {
                    r.end_note()?;
                }
                if ended.font_table && r.groups.last().is_some_and(|g| !g.font_table) {
                    if let Some(font) = r.fonts.get(&r.default_font) {
                        r.groups.last_mut().unwrap().style.font = font.clone();
                    }
                }
                if r.groups.is_empty() {
                    // RichEdit's EM_STREAMOUT (and files it writes) end with a NUL.
                    if bytes[i..].iter().any(|b| !b.is_ascii_whitespace() && *b != 0) {
                        return Err(fail("trailing RTF data"));
                    }
                    break;
                }
            }
            b'\\' => {
                if i >= bytes.len() {
                    return Err(fail("truncated RTF escape"));
                }
                let c = bytes[i];
                i += 1;
                if c == b'*' {
                    r.groups
                        .last_mut()
                        .ok_or_else(|| fail("group"))?
                        .optional_destination = true;
                    continue;
                }
                if c == b'\'' {
                    if i + 2 > bytes.len() {
                        return Err(fail("hex escape"));
                    }
                    let hex =
                        std::str::from_utf8(&bytes[i..i + 2]).map_err(|_| fail("hex escape"))?;
                    let v = u8::from_str_radix(hex, 16).map_err(|_| fail("hex escape"))?;
                    i += 2;
                    if r.fallback > 0 {
                        r.fallback -= 1;
                        continue;
                    }
                    r.decode_byte(v)?;
                    continue;
                }
                if matches!(c, b'\\' | b'{' | b'}') {
                    if r.fallback > 0 {
                        r.fallback -= 1;
                    } else {
                        r.emit(c as u16)?;
                    }
                    continue;
                }
                if !c.is_ascii_alphabetic() {
                    return Err(Error::Unsupported("RTF control symbol".into()));
                }
                let start = i - 1;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1
                }
                let word = std::str::from_utf8(&bytes[start..i]).map_err(|_| fail("control"))?;
                let begin = i;
                if i < bytes.len() && bytes[i] == b'-' {
                    i += 1
                }
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1
                }
                let arg = if i > begin {
                    Some(
                        std::str::from_utf8(&bytes[begin..i])
                            .map_err(|_| fail("number"))?
                            .parse::<i32>()
                            .map_err(|_| fail("number"))?,
                    )
                } else {
                    None
                };
                if i < bytes.len() && bytes[i] == b' ' {
                    i += 1
                }
                if word == "u" {
                    let n = arg.ok_or_else(|| fail("Unicode control"))?;
                    if !(-32768..=32767).contains(&n) {
                        return Err(fail("Unicode value"));
                    }
                    r.emit(n as i16 as u16)?;
                    r.fallback = r.groups.last().ok_or_else(|| fail("group"))?.uc;
                } else {
                    r.control(word, arg)?;
                }
            }
            b'\r' | b'\n' => {}
            b => {
                if r.fallback > 0 {
                    r.fallback -= 1;
                    continue;
                }
                if b.is_ascii() && r.lead_byte.is_none() {
                    r.emit(b as u16)?
                } else {
                    r.decode_byte(b)?
                }
            }
        }
    }
    if r.in_table {
        return Err(fail("unterminated table"));
    }
    r.flush_table()?;
    if !r.groups.is_empty() {
        return Err(fail("unbalanced RTF"));
    }
    if !r.pending.is_empty() || !r.runs.is_empty() {
        return Err(Error::Unsupported("RTF unterminated paragraph".into()));
    }
    if r.blocks.is_empty() {
        return Err(fail("no paragraphs"));
    }
    if !r.pending_shapes.is_empty() || !r.pending_pictures.is_empty() {
        return Err(Error::Unsupported("RTF drawing after the last paragraph".into()));
    }
    if !r.pending_notes.is_empty() || !r.notes.is_empty() {
        return Err(Error::Unsupported("RTF note after the last paragraph".into()));
    }
    r.close_section()?;
    let mut layout = std::mem::take(&mut r.layout);
    let mut sections = Vec::new();
    for (start_block, page, slots, title_page, start) in std::mem::take(&mut r.sections) {
        if start_block >= r.blocks.len() || sections.last().is_some_and(|s: &Section| s.start_block >= start_block) {
            // A section without blocks of its own.
            continue;
        }
        let index = sections.len();
        let [header, footer, first_header, first_footer, even_header, even_footer] = slots;
        let (first_header, first_footer) = if title_page { (first_header, first_footer) } else { (None, None) };
        let variants = super::extras::HeaderVariants { title_page, first_header, first_footer, even_header, even_footer };
        if !variants.is_empty() {
            *layout.section(index) = variants;
        }
        let start = if index == 0 { super::SectionStart { kind: Default::default(), ..start } } else { start };
        if !start.is_default() {
            layout.section_starts.insert(index, start);
        }
        sections.push(Section { start_block, page, header: header.unwrap_or_default(), footer: footer.unwrap_or_default() });
    }
    if let Some(first) = sections.first_mut() {
        first.start_block = 0;
    }
    layout.even_and_odd_headers = r.facing_pages;
    for (id, levels) in r.list_levels {
        let plain = levels.iter().all(|(level, l)| {
            l.start == 1
                && (l.format == "decimal" && l.text == format!("%{}.", level + 1) || l.format == "bullet" && l.text == "\u{2022}")
        });
        if !plain && r.lists.contains_key(&id) {
            layout.list_styles.insert(id, ListStyle { name: None, levels, restart: false });
        }
    }
    Ok(State {
        blocks: r.blocks,
        sections,
        next_id: r.next_id,
        fields: r.fields,
        footnotes: r.footnotes,
        layout,
        ..State::default()
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn final_body_paragraph_does_not_require_par_control() {
        for body in [br"{\rtf1\ansi Board 0007}".as_slice(), br"{\rtf1\ansi First\par Second}", br"{\rtf1\ansi}"] {
            let doc = RichDocument::decode(body, Format::Rtf).unwrap();
            let reopened = RichDocument::decode(&doc.encode(Format::Rtf).unwrap(), Format::Rtf).unwrap();
            assert_eq!(doc.state().blocks, reopened.state().blocks);
        }
        let doc = RichDocument::decode(br"{\rtf1\ansi Board 0007}", Format::Rtf).unwrap();
        let Block::Paragraph(paragraph) = &doc.state().blocks[0] else { panic!("paragraph expected"); };
        assert_eq!(paragraph.runs.iter().map(|run| run.text.as_str()).collect::<String>(), "Board 0007");
    }
    #[test]
    fn font_charsets_decode_bytes_like_richedit_keyboard_layouts() {
        // RichEdit output after typing with Russian, English and Chinese layouts.
        let bytes = br"{\rtf1\ansi\ansicpg1252\deff0\nouicompat{\fonttbl{\f0\fnil\fcharset204 Arial;}{\f1\fnil Arial;}{\f2\fnil\fcharset134 SimSun;}}
{\*\generator Riched20 10.0.26100}\viewkind4\uc1
\pard\f0\fs24\lang1049 Hello \'cf\'f0\'e8\'e2\'e5\'f2\f1\lang1033  Caf\'e9 \f2\'d6\'d0\'ce\'c4\par
}";
        let mut bytes = bytes.to_vec();
        bytes.push(0);
        let state = decode_projection(&bytes).unwrap();
        let Block::Paragraph(p) = &state.blocks[0] else {
            panic!()
        };
        let text: String = p.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(text, "Hello \u{41f}\u{440}\u{438}\u{432}\u{435}\u{442} Caf\u{e9} \u{4e2d}\u{6587}");
        let symbol = br"{\rtf1\ansi{\fonttbl{\f0\fnil\fcharset2 Symbol;}}\f0 abc\par}";
        assert!(decode(symbol).is_ok());
        let symbol_byte = br"{\rtf1\ansi{\fonttbl{\f0\fnil\fcharset2 Symbol;}}\f0 \'b7\par}";
        assert!(matches!(decode(symbol_byte), Err(Error::Unsupported(_))));
    }
    #[test]
    fn richedit_ulnone_ends_underline() {
        let state = decode(br"{\rtf1\ansi Plain \ul under\ulnone  plain\par}").unwrap();
        let Block::Paragraph(p) = &state.blocks[0] else {
            panic!()
        };
        let parts: Vec<(&str, bool)> = p.runs.iter().map(|r| (r.text.as_str(), r.style.underline)).collect();
        assert_eq!(parts, [("Plain ", false), ("under", true), (" plain", false)]);
    }
    #[test]
    fn richedit_trailing_nul_is_accepted_but_other_trailing_data_is_not() {
        let state = decode(b"{\\rtf1\\ansi Hello\\par}\r\n\0").unwrap();
        let Block::Paragraph(p) = &state.blocks[0] else {
            panic!()
        };
        assert_eq!(p.runs[0].text, "Hello");
        assert!(decode(b"{\\rtf1\\ansi Hello\\par}\r\nx").is_err());
    }
    #[test]
    fn independently_authored_horizontal_merge_controls_are_read() {
        let bytes = br"{\rtf1\ansi\trowd\clmgf\cellx1000\clmrg\cellx2000\pard\intbl First\par\cell\pard\intbl\par\cell\row}";
        let state = decode(bytes).unwrap();
        let Block::Table(t) = &state.blocks[0] else {
            panic!()
        };
        assert_eq!(t.rows[0][0].col_span, 2);
        assert_eq!(t.rows[0][0].paragraphs[0].runs[0].text, "First");
    }
    #[test]
    fn table_rows_and_cells_round_trip() {
        let mut s = State::default();
        let p = Paragraph {
            id: 3,
            style: ParagraphStyle::default(),
            runs: vec![Run {
                text: "cell".into(),
                style: TextStyle::default(),
                link: None,
            }],
        };
        s.blocks.push(Block::Table(Table {
            column_widths_twips: Vec::new(),
            id: 2,
            rows: vec![vec![Cell {
                paragraphs: vec![p],
                row_span: 1,
                col_span: 1,
                border: None,
                fill: None,
            }]],
        }));
        s.next_id = 4;
        let bytes = super::super::rtf::rtf_export(&s).unwrap();
        let reopened = decode(&bytes).unwrap();
        let Block::Table(t) = &reopened.blocks[1] else {
            panic!()
        };
        assert_eq!(t.rows[0][0].paragraphs[0].runs[0].text, "cell");
    }
    #[test]
    fn list_table_and_override_round_trip() {
        let mut s = State::default();
        let Block::Paragraph(p) = &mut s.blocks[0] else {
            panic!()
        };
        p.runs[0].text = "item".into();
        p.style.list = Some(ListMarker {
            id: 7,
            level: 1,
            numbered: true,
        });
        let bytes = super::super::rtf::rtf_export(&s).unwrap();
        let reopened = decode(&bytes).unwrap();
        let Block::Paragraph(p) = &reopened.blocks[0] else {
            panic!()
        };
        assert_eq!(
            p.style.list,
            Some(ListMarker {
                id: 7,
                level: 1,
                numbered: true
            })
        );
    }
    #[test]
    fn picture_destination_round_trip() {
        let mut s = State::default();
        s.blocks.push(Block::Image(Image {
            id: 2,
            mime: "image/png".into(),
            data: vec![137, 80, 78, 71, 13, 10, 26, 10, 0, 0],
            width_twips: 1440,
            height_twips: 720,
            alt: String::new(),
        }));
        s.next_id = 3;
        let bytes = super::super::rtf::rtf_export(&s).unwrap();
        let reopened = decode(&bytes).unwrap();
        let Block::Image(i) = &reopened.blocks[1] else {
            panic!()
        };
        assert_eq!((i.width_twips, i.height_twips), (1440, 720));
        assert_eq!(i.data, vec![137, 80, 78, 71, 13, 10, 26, 10, 0, 0]);
    }
    #[test]
    fn a_picture_after_a_table_retains_body_order_and_guarded_text_edits(){
        let bytes=br"{\rtf1\ansi Head\par \trowd\cellx2000\cellx4000\pard\intbl Cell\cell Other\cell\row \pard{\pict\pngblip\picwgoal240\pichgoal240 89504e470d0a1a0a0000}\par After\par}";
        let mut document=RichDocument::decode(bytes,Format::Rtf).unwrap();
        assert!(matches!(&document.state().blocks[..],[Block::Paragraph(_),Block::Table(_),Block::Image(_),Block::Paragraph(_)]));
        let before=document.state().clone();
        let view=String::from_utf8(document.rich_edit_projection().unwrap()).unwrap().replace("After","After \\b typed\\b0 ");
        document.apply_rich_edit_projection(view.as_bytes(),(0,0)).unwrap();
        assert!(matches!(&document.state().blocks[..],[Block::Paragraph(_),Block::Table(_),Block::Image(_),Block::Paragraph(_)]));
        assert_eq!(document.state().blocks[1],before.blocks[1]);assert_eq!(document.state().blocks[2],before.blocks[2]);
        document.undo();assert_eq!(document.state(),&before);
    }
    #[test]
    fn actual_native_typing_retains_original_picture_bytes_table_and_history(){
        let mut document=RichDocument::decode(include_bytes!("../../fixtures/native-rich-edit-picture.doc42"),Format::Project).unwrap();
        let before=document.state().clone();
        document.apply_rich_edit_projection(include_bytes!("../../fixtures/native-rich-edit-picture.rtf"),(0,0)).unwrap();
        assert_eq!(document.state().blocks[1],before.blocks[1]);assert_eq!(document.state().blocks[2],before.blocks[2]);
        assert!(document.state().blocks.iter().any(|block|matches!(block,Block::Paragraph(p)if p.runs.iter().any(|run|run.text.contains("typed")&&run.style.bold))));
        let after=document.state().clone();document.undo();assert_eq!(document.state(),&before);document.redo();assert_eq!(document.state(),&after);
    }
    #[test]
    fn native_typing_without_outline_metadata_retains_heading_level() {
        let mut document = RichDocument::decode(
            br"{\rtf1\ansi\pard\outlinelevel1 Existing heading\par\pard Body\par}",
            Format::Rtf,
        ).unwrap();
        let before = document.state().clone();
        document.apply_rich_edit_projection(
            br"{\rtf1\ansi\pard Updated heading\par\pard Body\par}", (4, 4),
        ).unwrap();
        assert!(matches!(&document.state().blocks[..], [Block::Paragraph(heading), Block::Paragraph(body)]
            if heading.style.outline_level == Some(1) && heading.runs[0].text == "Updated heading"
                && body.style.outline_level.is_none()));
        assert!(document.undo());
        assert_eq!(document.state(), &before);
    }
    #[test]
    fn native_projection_refuses_changed_picture_samples_and_nondefault_layout_properties(){
        let source=include_bytes!("../../fixtures/native-rich-edit-picture.doc42");
        let projection=include_bytes!("../../fixtures/native-rich-edit-picture.rtf");
        for altered in[String::from_utf8_lossy(projection).replace("trgaph10","trgaph99"),String::from_utf8_lossy(projection).replace("{\\sn posv}{\\sv 1}","{\\sn posv}{\\sv 2}")]{
            let mut document=RichDocument::decode(source,Format::Project).unwrap();let before=document.state().clone();
            assert!(document.apply_rich_edit_projection(altered.as_bytes(),(0,0)).is_err());assert_eq!(document.state(),&before);assert!(!document.can_undo());
        }
        let mut parsed=decode_projection(projection).unwrap();
        let image=parsed.blocks.iter_mut().find_map(|block|match block{Block::Image(image)=>Some(image),_=>None}).unwrap();
        let mut bytes=Vec::new();use image::ImageEncoder;
        image::codecs::png::PngEncoder::new(&mut bytes).write_image(&[1,2,3,255].repeat(4),2,2,image::ExtendedColorType::Rgba8).unwrap();image.data=bytes;
        let altered=super::super::rtf::rtf_export(&parsed).unwrap();let mut document=RichDocument::decode(source,Format::Project).unwrap();let before=document.state().clone();
        assert!(document.apply_rich_edit_projection(&altered,(0,0)).is_err());assert_eq!(document.state(),&before);assert!(!document.can_undo());
    }
    #[test]
    fn windows_rtf_header_colors_and_codepage() {
        let bytes=br"{\rtf1\ansi\ansicpg1252\deff0\deflang1033{\fonttbl{\f0\fnil\fcharset0 Arial;}}{\colortbl;\red51\green102\blue153;}{\*\generator Test;}\viewkind4\uc1\pard\cf1\f0\fs24 Caf\'e9 \u1046?\par}";
        let s = decode(bytes).unwrap();
        let Block::Paragraph(p) = &s.blocks[0] else {
            panic!()
        };
        assert_eq!(
            p.runs.iter().map(|r| r.text.as_str()).collect::<String>(),
            "Café Ж"
        );
        assert_eq!(p.runs.last().unwrap().style.color, Some(0x336699));
    }
    #[test]
    fn read_own_styled_unicode_export() {
        let mut s = State::default();
        if let Block::Paragraph(p) = &mut s.blocks[0] {
            p.runs[0].text = "é 😀".into();
            p.runs[0].style.bold = true;
            p.style.alignment = Alignment::Center;
        }
        let bytes = super::super::rtf::rtf_export(&s).unwrap();
        let reopened = decode(&bytes).unwrap();
        let (Block::Paragraph(a), Block::Paragraph(b)) = (&s.blocks[0], &reopened.blocks[0]) else {
            panic!()
        };
        assert_eq!(a.runs, b.runs);
        assert_eq!(a.style, b.style);
        assert_eq!(s.sections[0].page, reopened.sections[0].page);
    }
}
#[cfg(test)]
mod note_tests {
    use super::*;

    fn text(p: &Paragraph) -> String {
        p.runs.iter().map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn word_footnotes_and_endnotes_are_read() {
        let rtf = br"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}}\pard Hello{\super\chftn}{\footnote\pard\plain{\super\chftn} Foot one\par\pard Second line}, world{\super *}{\footnote\ftnalt\pard{\super *}End note}.\par}";
        let s = decode(rtf).unwrap();
        let Block::Paragraph(body) = &s.blocks[0] else { panic!() };
        assert_eq!(text(body), "Hello, world.");
        assert_eq!(s.footnotes.len(), 2);
        let (foot, end) = (&s.footnotes[0], &s.footnotes[1]);
        assert_eq!((foot.at.paragraph, foot.at.offset, foot.endnote, foot.citation.as_deref()), (body.id, 5, false, None));
        assert_eq!(foot.paragraphs.iter().map(text).collect::<Vec<_>>(), [" Foot one", "Second line"]);
        assert_eq!((end.at.offset, end.endnote, end.citation.as_deref()), (12, true, Some("*")));
        assert_eq!(text(&end.paragraphs[0]), "End note");
        // Superscript text that is no note's mark is read as superscript text.
        let s = decode(br"{\rtf1\ansi{\fonttbl{\f0 Arial;}}\pard x{\super 2}\par}").unwrap();
        let Block::Paragraph(p) = &s.blocks[0] else { panic!("a paragraph") };
        assert_eq!(text(p), "x2");
        assert_eq!(p.runs.iter().map(|r| super::super::extras::vertical_position(&r.style)).collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn notes_round_trip_through_doc42_rtf() {
        let rtf = br"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}}\pard Hello{\super\chftn}{\footnote\pard\plain{\super\chftn}Foot {\b bold}\par}, world{\super \u8224?}{\footnote\ftnalt\pard{\super \u8224?}End {\field{\*\fldinst PAGE}{\fldrslt 1}}\par}.\par\trowd\cellx3000\pard\intbl Cell{\super\chftn}{\footnote\pard Cell note\par}\cell\row\pard End\par}";
        let s = decode(rtf).unwrap();
        assert_eq!(s.footnotes.len(), 3);
        let bytes = super::super::rtf::rtf_export(&s).unwrap();
        let written = String::from_utf8(bytes.clone()).unwrap();
        assert!(written.contains("{\\footnote") && written.contains("\\ftnalt") && written.contains("\\chftn"), "{written}");
        let again = decode(&bytes).unwrap();
        let shape = |s: &State| -> Vec<(usize, bool, Option<String>, Vec<String>)> {
            s.footnotes.iter().map(|n| (n.at.offset, n.endnote, n.citation.clone(), n.paragraphs.iter().map(text).collect())).collect()
        };
        assert_eq!(shape(&again), shape(&s));
        assert_eq!(shape(&s)[1].2.as_deref(), Some("\u{2020}"));
        // The endnote's page field and the bold run survive inside the notes.
        let end_paragraph = again.footnotes[1].paragraphs[0].id;
        assert!(again.fields.iter().any(|f| f.at.paragraph == end_paragraph && f.kind == FieldKind::PageNumber));
        assert!(again.footnotes[0].paragraphs[0].runs.iter().any(|r| r.style.bold && r.text == "bold"));
        // The third note is referenced from the table cell.
        let cell = again.blocks.iter().find_map(|b| if let Block::Table(t) = b { Some(t.rows[0][0].paragraphs[0].id) } else { None }).unwrap();
        assert_eq!(again.footnotes[2].at.paragraph, cell);
        assert_eq!(super::super::rtf::rtf_export(&again).unwrap(), bytes, "written again unchanged");
    }
}
