//! Document blocks → an EPUB 3 package (with an EPUB 2 NCX). The output is deterministic: the same
//! state always produces the same bytes.
use super::super::{Alignment, Block, EpubMetadata, Error, Footnote, Paragraph, Run, State, Table};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::io::{Cursor, Write};
use zip::{write::SimpleFileOptions, CompressionMethod, DateTime, ZipWriter};

/// Recorded as `dcterms:modified`; a fixed value keeps repeated saves byte-identical.
pub(super) const MODIFIED: &str = "2000-01-01T00:00:00Z";

pub(super) const STYLESHEET: &str = "\
body { margin: 0 4%; }
p, li, h1, h2, h3, h4, h5, h6 { white-space: pre-wrap; }
p { margin: 0; }
table { border-collapse: collapse; margin: 0.5em 0; }
td { border: 1px solid #999999; padding: 0.2em 0.4em; vertical-align: top; }
div.figure { margin: 0.5em 0; text-align: center; }
img { max-width: 100%; }
";

fn valid_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

/// Escape text and attribute values; characters XML 1.0 cannot carry are dropped.
pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().filter(|c| valid_xml_char(*c)) {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn pt(twips: f64) -> String {
    format!("{}pt", twips / 20.0)
}

fn paragraph_text(p: &Paragraph) -> String {
    p.runs.iter().map(|r| r.text.as_str()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn paragraph_css(p: &Paragraph) -> String {
    let s = &p.style;
    let mut css = Vec::new();
    match s.alignment {
        Alignment::Left => {}
        Alignment::Center => css.push("text-align:center".to_owned()),
        Alignment::Right => css.push("text-align:right".to_owned()),
        Alignment::Justify => css.push("text-align:justify".to_owned()),
    }
    for (name, value) in [
        ("margin-left", f64::from(s.left_twips)),
        ("margin-right", f64::from(s.right_twips)),
        ("text-indent", f64::from(s.first_line_twips)),
        ("margin-top", f64::from(s.before_twips)),
        ("margin-bottom", f64::from(s.after_twips)),
    ] {
        if value != 0.0 {
            css.push(format!("{name}:{}", pt(value)));
        }
    }
    if s.line_multiple_240 > 0 {
        css.push(format!("line-height:{}", f64::from(s.line_multiple_240) / 240.0));
    } else if s.line_twips > 0 {
        css.push(format!("line-height:{}", pt(f64::from(s.line_twips))));
    }
    if css.is_empty() {
        String::new()
    } else {
        format!(" style=\"{}\"", escape(&css.join(";")))
    }
}

fn safe_font(name: &str) -> bool {
    !name.is_empty() && !name.contains([';', '\'', '"', '{', '}', '\\', ',', '<', '>', '&'])
}

fn run_markup(run: &Run, text: &str) -> String {
    let style = &run.style;
    let mut out = escape(text);
    for (on, tag) in [
        (style.strike, "s"),
        (style.underline, "u"),
        (style.italic, "i"),
        (style.bold, "b"),
    ] {
        if on {
            out = format!("<{tag}>{out}</{tag}>");
        }
    }
    let mut css = Vec::new();
    if style.font != "Arial" && safe_font(&style.font) {
        css.push(format!("font-family:'{}'", style.font));
    }
    if style.size_half_points != 24 {
        css.push(format!("font-size:{}pt", f64::from(style.size_half_points) / 2.0));
    }
    if let Some(c) = style.color {
        css.push(format!("color:#{:06x}", c & 0xffffff));
    }
    if let Some(c) = style.highlight {
        css.push(format!("background-color:#{:06x}", c & 0xffffff));
    }
    if !css.is_empty() {
        out = format!("<span style=\"{}\">{out}</span>", escape(&css.join(";")));
    }
    if let Some(link) = &run.link {
        let scheme = link.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
        if scheme != "javascript" && scheme != "vbscript" {
            out = format!("<a href=\"{}\">{out}</a>", escape(link));
        }
    }
    out
}

struct ImageFile {
    path: String,
    mime: &'static str,
    data: Vec<u8>,
}

struct TocEntry {
    level: u8,
    title: String,
    href: String,
}

struct Writer<'a> {
    notes: BTreeMap<u64, Vec<&'a Footnote>>,
    images: Vec<ImageFile>,
    toc: Vec<TocEntry>,
    headings: usize,
    note_number: usize,
    /// Notes referenced in the chapter being written: (number, note).
    chapter_notes: Vec<(usize, &'a Footnote)>,
    chapter_file: String,
}

/// Open `<ul>`/`<ol>` elements: whether each is numbered and whether its last `<li>` is still open.
#[derive(Default)]
struct Lists {
    open: Vec<(bool, bool)>,
    root: Option<u64>,
}

impl Lists {
    fn close_to(&mut self, depth: usize, out: &mut String) {
        while self.open.len() > depth {
            let (numbered, li) = self.open.pop().unwrap_or_default();
            if li {
                out.push_str("</li>");
            }
            out.push_str(if numbered { "</ol>" } else { "</ul>" });
        }
        if self.open.is_empty() && self.root.take().is_some() {
            out.push('\n');
        }
    }

    /// Open the `<li>` for a list paragraph, nesting or closing lists as its level requires.
    fn item(&mut self, id: u64, level: u8, numbered: bool, out: &mut String) {
        if level == 0 && self.root.is_some_and(|r| r != id) {
            self.close_to(0, out);
        }
        let depth = usize::from(level).min(self.open.len());
        if self.open.len() > depth + 1 {
            self.close_to(depth + 1, out);
        }
        if self.open.len() == depth + 1 && self.open[depth].0 != numbered {
            self.close_to(depth, out);
        }
        if self.open.len() == depth + 1 {
            if self.open[depth].1 {
                out.push_str("</li>");
            }
        } else {
            if self.open.is_empty() {
                self.root = Some(id);
            }
            out.push_str(if numbered { "<ol>" } else { "<ul>" });
            self.open.push((numbered, false));
        }
        out.push_str("<li");
        self.open[depth].1 = true;
    }
}

impl<'a> Writer<'a> {
    fn inline(&mut self, p: &'a Paragraph) -> String {
        let notes: Vec<&'a Footnote> = self.notes.remove(&p.id).unwrap_or_default();
        let mut notes = notes.into_iter().peekable();
        let mut out = String::new();
        let mut start = 0usize;
        for run in &p.runs {
            let end = start + run.text.len();
            let mut cursor = start;
            while let Some(note) = notes.next_if(|n| n.at.offset <= end) {
                let at = note.at.offset.max(cursor);
                if at > cursor {
                    out.push_str(&run_markup(run, &run.text[cursor - start..at - start]));
                }
                cursor = at;
                out.push_str(&self.note_reference(note));
            }
            if end > cursor {
                out.push_str(&run_markup(run, &run.text[cursor - start..]));
            }
            start = end;
        }
        for note in notes {
            out.push_str(&self.note_reference(note));
        }
        out
    }

    fn note_reference(&mut self, note: &'a Footnote) -> String {
        self.note_number += 1;
        let n = self.note_number;
        self.chapter_notes.push((n, note));
        let mark = note.citation.clone().unwrap_or_else(|| n.to_string());
        format!(
            "<sup><a epub:type=\"noteref\" href=\"#note-{n}\" id=\"noteref-{n}\">{}</a></sup>",
            escape(&mark)
        )
    }

    fn paragraph(&mut self, p: &'a Paragraph, in_list: bool, body: bool, out: &mut String) {
        let content = self.inline(p);
        let style = paragraph_css(p);
        match p.style.outline_level {
            Some(level) => {
                let n = level.min(5) + 1;
                let mut id = String::new();
                if body && level <= 1 {
                    self.headings += 1;
                    let anchor = format!("heading-{}", self.headings);
                    let title = paragraph_text(p);
                    if !title.is_empty() {
                        self.toc.push(TocEntry {
                            level,
                            title,
                            href: format!("{}#{anchor}", self.chapter_file),
                        });
                    }
                    id = format!(" id=\"{anchor}\"");
                }
                if in_list {
                    out.push('>');
                }
                out.push_str(&format!("<h{n}{id}{style}>{content}</h{n}>"));
            }
            None if in_list => out.push_str(&format!("{style}>{content}")),
            None => out.push_str(&format!("<p{style}>{content}</p>")),
        }
        if !in_list {
            out.push('\n');
        }
    }

    /// Paragraphs of a cell or a note, lists included.
    fn flow(&mut self, paragraphs: &'a [Paragraph], out: &mut String) {
        let mut lists = Lists::default();
        for p in paragraphs {
            self.list_aware(p, &mut lists, false, out);
        }
        lists.close_to(0, out);
    }

    fn list_aware(&mut self, p: &'a Paragraph, lists: &mut Lists, body: bool, out: &mut String) {
        match &p.style.list {
            Some(marker) => {
                lists.item(marker.id, marker.level, marker.numbered, out);
                self.paragraph(p, true, body, out);
            }
            None => {
                lists.close_to(0, out);
                self.paragraph(p, false, body, out);
            }
        }
    }

    fn table(&mut self, t: &'a Table, out: &mut String) -> Result<(), Error> {
        let layout = super::super::table_edit::table_layout(t)?;
        out.push_str("<table>");
        if !t.column_widths_twips.is_empty() {
            out.push_str("<colgroup>");
            for w in &t.column_widths_twips {
                out.push_str(&format!("<col style=\"width:{}\"/>", pt(f64::from(*w))));
            }
            out.push_str("</colgroup>");
        }
        out.push_str("<tbody>");
        for (r, row) in t.rows.iter().enumerate() {
            out.push_str("<tr>");
            for (c, cell) in row.iter().enumerate() {
                if layout[r][c] != (r, c) {
                    continue;
                }
                let mut attrs = String::new();
                if cell.col_span > 1 {
                    attrs.push_str(&format!(" colspan=\"{}\"", cell.col_span));
                }
                if cell.row_span > 1 {
                    attrs.push_str(&format!(" rowspan=\"{}\"", cell.row_span));
                }
                let mut css = Vec::new();
                if let Some(fill) = cell.fill {
                    css.push(format!("background-color:#{:06x}", fill & 0xffffff));
                }
                if let Some(b) = &cell.border {
                    css.push(format!("border:{} solid #{:06x}", pt(f64::from(b.width_twips)), b.color & 0xffffff));
                }
                if !css.is_empty() {
                    attrs.push_str(&format!(" style=\"{}\"", css.join(";")));
                }
                out.push_str(&format!("<td{attrs}>"));
                let mut inner = String::new();
                self.flow(&cell.paragraphs, &mut inner);
                out.push_str(&inner.replace('\n', ""));
                out.push_str("</td>");
            }
            out.push_str("</tr>");
        }
        out.push_str("</tbody></table>\n");
        Ok(())
    }

    fn image(&mut self, i: &super::super::Image, out: &mut String) -> Result<(), Error> {
        let (mime, extension) = match i.mime.as_str() {
            "image/png" if i.data.starts_with(b"\x89PNG\r\n\x1a\n") => ("image/png", "png"),
            "image/jpeg" if i.data.starts_with(&[0xff, 0xd8, 0xff]) => ("image/jpeg", "jpg"),
            other => return Err(Error::Unsupported(format!("EPUB picture type {other}"))),
        };
        let path = format!("images/image-{}.{extension}", self.images.len() + 1);
        out.push_str(&format!(
            "<div class=\"figure\"><img src=\"{path}\" alt=\"{}\" style=\"width:{};height:{}\"/></div>\n",
            escape(&i.alt),
            pt(f64::from(i.width_twips)),
            pt(f64::from(i.height_twips))
        ));
        self.images.push(ImageFile {
            path,
            mime,
            data: i.data.clone(),
        });
        Ok(())
    }

    fn notes_section(&mut self, out: &mut String) {
        if self.chapter_notes.is_empty() {
            return;
        }
        out.push_str("<section epub:type=\"footnotes\">\n");
        for (n, note) in std::mem::take(&mut self.chapter_notes) {
            let kind = if note.endnote { "endnote" } else { "footnote" };
            out.push_str(&format!("<aside epub:type=\"{kind}\" id=\"note-{n}\">"));
            let mut inner = String::new();
            self.flow(&note.paragraphs, &mut inner);
            out.push_str(&inner.replace('\n', ""));
            out.push_str("</aside>\n");
        }
        out.push_str("</section>\n");
    }
}

fn xhtml(language: &str, title: &str, body: &str) -> String {
    let l = escape(language);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" lang=\"{l}\" xml:lang=\"{l}\">\n\
         <head>\n<meta charset=\"utf-8\"/>\n<title>{}</title>\n<link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/>\n</head>\n\
         <body>\n{body}</body>\n</html>\n",
        escape(title)
    )
}

fn is_empty_paragraph(block: &Block) -> bool {
    matches!(block, Block::Paragraph(p) if p.runs.iter().all(|r| r.text.is_empty()))
}

/// Chapters start at a paragraph with a page break before it, at a section break and at a new section.
/// A chapter that the reader began with a table or picture carries an empty page-break paragraph,
/// which is dropped again here.
pub(super) fn chapters(s: &State) -> Vec<Vec<&Block>> {
    let section_starts: HashSet<usize> = s.sections.iter().skip(1).map(|x| x.start_block).collect();
    let mut chapters: Vec<Vec<&Block>> = Vec::new();
    let mut current: Vec<&Block> = Vec::new();
    for (i, block) in s.blocks.iter().enumerate() {
        if matches!(block, Block::SectionBreak) {
            if !current.is_empty() {
                chapters.push(std::mem::take(&mut current));
            }
            continue;
        }
        let starts = i > 0
            && (section_starts.contains(&i)
                || matches!(block, Block::Paragraph(p) if p.style.page_break_before));
        if starts && !current.is_empty() {
            chapters.push(std::mem::take(&mut current));
        }
        current.push(block);
    }
    if !current.is_empty() {
        chapters.push(current);
    }
    for chapter in chapters.iter_mut().skip(1) {
        if chapter.len() > 1
            && is_empty_paragraph(chapter[0])
            && matches!(chapter[0], Block::Paragraph(p) if p.style.page_break_before)
            && !matches!(chapter[1], Block::Paragraph(_))
        {
            chapter.remove(0);
        }
    }
    chapters
}

fn uuid_from(hash: &[u8]) -> String {
    let mut b = [0u8; 16];
    b.copy_from_slice(&hash[..16]);
    b[6] = (b[6] & 0x0f) | 0x50; // name-based (SHA) version
    b[8] = (b[8] & 0x3f) | 0x80; // RFC 4122 variant
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("urn:uuid:{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

fn nav_list(entries: &[TocEntry], ncx: bool, play: &mut usize) -> String {
    // Level-1 headings (h2) nest under the preceding level-0 heading (h1).
    let mut out = String::new();
    let mut i = 0;
    while i < entries.len() {
        let e = &entries[i];
        let mut j = i + 1;
        if e.level == 0 {
            while j < entries.len() && entries[j].level > 0 {
                j += 1;
            }
        }
        let children = &entries[i + 1..j];
        if ncx {
            *play += 1;
            out.push_str(&format!(
                "<navPoint id=\"navpoint-{p}\" playOrder=\"{p}\"><navLabel><text>{}</text></navLabel><content src=\"{}\"/>",
                escape(&e.title),
                escape(&e.href),
                p = *play
            ));
            for c in children {
                *play += 1;
                out.push_str(&format!(
                    "<navPoint id=\"navpoint-{p}\" playOrder=\"{p}\"><navLabel><text>{}</text></navLabel><content src=\"{}\"/></navPoint>",
                    escape(&c.title),
                    escape(&c.href),
                    p = *play
                ));
            }
            out.push_str("</navPoint>\n");
        } else {
            out.push_str(&format!("<li><a href=\"{}\">{}</a>", escape(&e.href), escape(&e.title)));
            if !children.is_empty() {
                out.push_str("<ol>");
                for c in children {
                    out.push_str(&format!("<li><a href=\"{}\">{}</a></li>", escape(&c.href), escape(&c.title)));
                }
                out.push_str("</ol>");
            }
            out.push_str("</li>\n");
        }
        i = j;
    }
    out
}

pub(super) fn encode(s: &State) -> Result<Vec<u8>, Error> {
    if !s.comments.is_empty() {
        return Err(Error::Unsupported("EPUB cannot keep comments".into()));
    }
    let mut notes: BTreeMap<u64, Vec<&Footnote>> = BTreeMap::new();
    for note in &s.footnotes {
        notes.entry(note.at.paragraph).or_default().push(note);
    }
    for list in notes.values_mut() {
        list.sort_by_key(|n| n.at.offset);
    }
    let mut w = Writer {
        notes,
        images: Vec::new(),
        toc: Vec::new(),
        headings: 0,
        note_number: 0,
        chapter_notes: Vec::new(),
        chapter_file: String::new(),
    };
    let mut bodies = Vec::new();
    let mut chapter_titles = Vec::new();
    let mut chapter_list = chapters(s);
    if chapter_list.is_empty() {
        chapter_list.push(Vec::new());
    }
    for (index, chapter) in chapter_list.iter().enumerate() {
        w.chapter_file = format!("chapter-{}.xhtml", index + 1);
        let mut body = String::new();
        let mut lists = Lists::default();
        for block in chapter {
            match block {
                Block::Paragraph(p) => w.list_aware(p, &mut lists, true, &mut body),
                Block::Table(t) => {
                    lists.close_to(0, &mut body);
                    w.table(t, &mut body)?;
                }
                Block::Image(i) => {
                    lists.close_to(0, &mut body);
                    w.image(i, &mut body)?;
                }
                Block::SectionBreak => {}
            }
        }
        lists.close_to(0, &mut body);
        if body.is_empty() {
            body.push_str("<p></p>\n");
        }
        w.notes_section(&mut body);
        let heading = chapter.iter().find_map(|b| match b {
            Block::Paragraph(p) if p.style.outline_level.is_some() => {
                Some(paragraph_text(p)).filter(|t| !t.is_empty())
            }
            _ => None,
        });
        let first_text = chapter.iter().find_map(|b| match b {
            Block::Paragraph(p) => Some(paragraph_text(p)).filter(|t| !t.is_empty()),
            _ => None,
        });
        chapter_titles.push((heading, first_text));
        bodies.push(body);
    }
    let truncate = |t: &str, n: usize| -> String {
        let mut out: String = t.chars().take(n).collect();
        if t.chars().count() > n {
            out.push('…');
        }
        out
    };
    let given = s.epub_metadata.clone().unwrap_or_default();
    let title = Some(given.title.trim().to_owned())
        .filter(|t| !t.is_empty())
        .or_else(|| chapter_titles.iter().find_map(|(h, _)| h.clone()))
        .or_else(|| chapter_titles.iter().find_map(|(_, t)| t.clone()))
        .map(|t| truncate(&t, 200))
        .unwrap_or_else(|| "Untitled".to_owned());
    let language = Some(given.language.trim().to_owned())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| "en".to_owned());
    let identifier = Some(given.identifier.trim().to_owned())
        .filter(|i| !i.is_empty())
        .unwrap_or_else(|| {
            let mut hash = Sha256::new();
            hash.update(title.as_bytes());
            for body in &bodies {
                hash.update([0]);
                hash.update(body.as_bytes());
            }
            for image in &w.images {
                hash.update([1]);
                hash.update(&image.data);
            }
            uuid_from(&hash.finalize())
        });
    let creator = given.creator.as_deref().map(str::trim).filter(|c| !c.is_empty());
    let metadata = EpubMetadata {
        title,
        language,
        identifier,
        creator: creator.map(str::to_owned),
    };
    if w.toc.is_empty() {
        for (index, (heading, text)) in chapter_titles.iter().enumerate() {
            let title = heading
                .clone()
                .or_else(|| text.clone())
                .map(|t| truncate(&t, 80))
                .unwrap_or_else(|| format!("{} {}", metadata.title, index + 1));
            w.toc.push(TocEntry {
                level: 0,
                title,
                href: format!("chapter-{}.xhtml", index + 1),
            });
        }
    }

    let chapter_docs: Vec<String> = bodies
        .iter()
        .zip(&chapter_titles)
        .map(|(body, (heading, _))| {
            xhtml(&metadata.language, heading.as_deref().unwrap_or(&metadata.title), body)
        })
        .collect();
    let mut play = 0;
    let nav = xhtml(
        &metadata.language,
        &metadata.title,
        &format!(
            "<nav epub:type=\"toc\" id=\"toc\">\n<h1>{}</h1>\n<ol>\n{}</ol>\n</nav>\n",
            escape(&metadata.title),
            nav_list(&w.toc, false, &mut play)
        ),
    )
    .replace(
        "<link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/>\n",
        "",
    );
    let depth = if w.toc.iter().any(|e| e.level > 0) { 2 } else { 1 };
    let ncx = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\" xml:lang=\"{lang}\">\n\
         <head>\n<meta name=\"dtb:uid\" content=\"{id}\"/>\n<meta name=\"dtb:depth\" content=\"{depth}\"/>\n\
         <meta name=\"dtb:totalPageCount\" content=\"0\"/>\n<meta name=\"dtb:maxPageNumber\" content=\"0\"/>\n</head>\n\
         <docTitle><text>{title}</text></docTitle>\n<navMap>\n{points}</navMap>\n</ncx>\n",
        lang = escape(&metadata.language),
        id = escape(&metadata.identifier),
        title = escape(&metadata.title),
        points = nav_list(&w.toc, true, &mut 0),
    );

    let mut manifest = String::from(
        "<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n\
         <item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n\
         <item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n",
    );
    let mut spine = String::new();
    for index in 1..=chapter_docs.len() {
        manifest.push_str(&format!(
            "<item id=\"chapter-{index}\" href=\"chapter-{index}.xhtml\" media-type=\"application/xhtml+xml\"/>\n"
        ));
        spine.push_str(&format!("<itemref idref=\"chapter-{index}\"/>\n"));
    }
    for (index, image) in w.images.iter().enumerate() {
        manifest.push_str(&format!(
            "<item id=\"image-{}\" href=\"{}\" media-type=\"{}\"/>\n",
            index + 1,
            image.path,
            image.mime
        ));
    }
    let creator = metadata
        .creator
        .as_deref()
        .map(|c| format!("<dc:creator>{}</dc:creator>\n", escape(c)))
        .unwrap_or_default();
    let opf = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"book-id\" xml:lang=\"{lang}\">\n\
         <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n\
         <dc:identifier id=\"book-id\">{id}</dc:identifier>\n<dc:title>{title}</dc:title>\n<dc:language>{lang}</dc:language>\n{creator}\
         <meta property=\"dcterms:modified\">{MODIFIED}</meta>\n</metadata>\n\
         <manifest>\n{manifest}</manifest>\n<spine toc=\"ncx\">\n{spine}</spine>\n</package>\n",
        lang = escape(&metadata.language),
        id = escape(&metadata.identifier),
        title = escape(&metadata.title),
    );
    let container = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
        <container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n\
        <rootfiles>\n<rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>\n</rootfiles>\n</container>\n";

    let bad = |e: zip::result::ZipError| Error::Invalid(format!("EPUB: {e}"));
    let io = |e: std::io::Error| Error::Invalid(format!("EPUB: {e}"));
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let fixed = SimpleFileOptions::default().last_modified_time(DateTime::default());
    zip.start_file("mimetype", fixed.compression_method(CompressionMethod::Stored))
        .map_err(bad)?;
    zip.write_all(b"application/epub+zip").map_err(io)?;
    let deflated = fixed.compression_method(CompressionMethod::Deflated);
    let mut parts: Vec<(String, Vec<u8>)> = vec![
        ("META-INF/container.xml".into(), container.as_bytes().to_vec()),
        ("OEBPS/content.opf".into(), opf.into_bytes()),
        ("OEBPS/nav.xhtml".into(), nav.into_bytes()),
        ("OEBPS/toc.ncx".into(), ncx.into_bytes()),
        ("OEBPS/style.css".into(), STYLESHEET.as_bytes().to_vec()),
    ];
    for (index, doc) in chapter_docs.into_iter().enumerate() {
        parts.push((format!("OEBPS/chapter-{}.xhtml", index + 1), doc.into_bytes()));
    }
    for image in w.images {
        parts.push((format!("OEBPS/{}", image.path), image.data));
    }
    for (name, data) in parts {
        zip.start_file(name, deflated).map_err(bad)?;
        zip.write_all(&data).map_err(io)?;
    }
    Ok(zip.finish().map_err(bad)?.into_inner())
}
