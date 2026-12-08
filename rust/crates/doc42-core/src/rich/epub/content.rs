//! XHTML content documents → document blocks. Unlike the strict HTML importer this reader degrades:
//! unknown elements contribute their text, unknown CSS is ignored, scripts/media are skipped.
use super::css::{declarations, Stylesheet};
use super::package::{bad, resolve, Archive, Target};
use super::super::{
    html, Alignment, Block, Cell, Border, Error, Footnote, Image, ListMarker, Paragraph,
    ParagraphStyle, Position, Run, Table, TextStyle,
};
use std::collections::{HashMap, HashSet};

/// Deepest element nesting converted; deeper markup is refused rather than risking the stack.
const MAX_DEPTH: usize = 256;
const MAX_IMAGE: usize = 8 * 1024 * 1024;
/// Widest image placed at its natural size: the text width of an A4 page with 1-inch margins.
const MAX_NATURAL_WIDTH: u32 = 11906 - 2 * 1440;
const MAX_COLUMNS: usize = 1000;
pub(super) const OPS_NS: &str = "http://www.idpf.org/2007/ops";

#[derive(Debug, Clone)]
pub(super) enum Node {
    Element(Element),
    Text(String),
}

#[derive(Debug, Clone)]
pub(super) struct Element {
    pub(super) name: String,
    pub(super) attrs: Vec<(String, String)>,
    pub(super) children: Vec<Node>,
}

impl Element {
    pub(super) fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    fn text(&self) -> String {
        let mut out = String::new();
        fn collect(e: &Element, out: &mut String) {
            for c in &e.children {
                match c {
                    Node::Text(t) => out.push_str(t),
                    Node::Element(e) => collect(e, out),
                }
            }
        }
        collect(self, &mut out);
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn epub_type(&self) -> impl Iterator<Item = &str> {
        self.attr("epub:type").unwrap_or("").split_whitespace()
    }
}

fn attribute_name(namespace: Option<&str>, local: &str) -> String {
    match namespace {
        Some(OPS_NS) => format!("epub:{local}"),
        Some("http://www.w3.org/1999/xlink") => format!("xlink:{local}"),
        Some("http://www.w3.org/XML/1998/namespace") => format!("xml:{local}"),
        _ => local.to_ascii_lowercase(),
    }
}

fn from_xml(node: roxmltree::Node, depth: usize) -> Result<Element, Error> {
    if depth > MAX_DEPTH {
        return Err(Error::Limit);
    }
    let mut children = Vec::new();
    for child in node.children() {
        if child.is_element() {
            children.push(Node::Element(from_xml(child, depth + 1)?));
        } else if child.is_text() {
            children.push(Node::Text(child.text().unwrap_or("").to_owned()));
        }
    }
    Ok(Element {
        name: node.tag_name().name().to_ascii_lowercase(),
        attrs: node
            .attributes()
            .map(|a| (attribute_name(a.namespace(), a.name()), a.value().to_owned()))
            .collect(),
        children,
    })
}

fn from_html(node: &markup5ever_rcdom::Handle, depth: usize) -> Result<Option<Node>, Error> {
    use markup5ever_rcdom::NodeData;
    if depth > MAX_DEPTH {
        return Err(Error::Limit);
    }
    Ok(match &node.data {
        NodeData::Text { contents } => Some(Node::Text(contents.borrow().to_string())),
        NodeData::Element { name, attrs, .. } => {
            let mut children = Vec::new();
            for c in node.children.borrow().iter() {
                if let Some(n) = from_html(c, depth + 1)? {
                    children.push(n);
                }
            }
            Some(Node::Element(Element {
                name: name.local.to_string().to_ascii_lowercase(),
                attrs: attrs
                    .borrow()
                    .iter()
                    .map(|a| {
                        let ns: &str = &a.name.ns;
                        (attribute_name((!ns.is_empty()).then_some(ns), &a.name.local), a.value.to_string())
                    })
                    .collect(),
                children,
            }))
        }
        _ => None,
    })
}

/// Parse a content document as XML (XHTML proper); a document that is not well-formed XML, or that
/// uses HTML entities from an external DTD, is parsed by the HTML5 parser instead.
pub(super) fn parse(text: &str) -> Result<Element, Error> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: 2_000_000,
    };
    // roxmltree is not safe against arbitrarily deep markup; such documents go to the HTML parser,
    // whose tree is converted with a depth limit.
    if super::package::markup_depth(text) <= MAX_DEPTH {
        if let Ok(doc) = roxmltree::Document::parse_with_options(text, options) {
            return from_xml(doc.root_element(), 0);
        }
    }
    use html5ever::tendril::TendrilSink;
    let dom = html5ever::parse_document(markup5ever_rcdom::RcDom::default(), Default::default()).one(text);
    let root = dom.document.children.borrow().iter().find_map(|c| match from_html(c, 0) {
        Ok(Some(Node::Element(e))) => Some(Ok(e)),
        Err(e) => Some(Err(e)),
        _ => None,
    });
    root.unwrap_or_else(|| Err(bad("content document has no root element")))
}

/// Twips for a CSS length; relative units resolve against a 12-point em.
fn length_twips(value: &str) -> Option<f64> {
    let v = value.trim().to_ascii_lowercase();
    let units: [(&str, f64); 8] = [
        ("pt", 20.0),
        ("px", 15.0),
        ("in", 1440.0),
        ("cm", 1440.0 / 2.54),
        ("mm", 144.0 / 2.54),
        ("pc", 240.0),
        ("rem", 240.0),
        ("em", 240.0),
    ];
    let (number, scale) = units
        .iter()
        .find_map(|(unit, scale)| v.strip_suffix(unit).map(|n| (n, *scale)))
        .unwrap_or((v.as_str(), 15.0));
    let n = number.trim().parse::<f64>().ok()?;
    let twips = n * scale;
    (twips.is_finite() && twips.abs() <= 2_000_000.0).then_some(twips)
}

#[derive(Clone)]
struct Ctx {
    text: TextStyle,
    /// Style of anonymous paragraphs (text not inside a nested block) at this point.
    anon: ParagraphStyle,
    /// Alignment inherited by blocks nested here.
    align: Alignment,
    link: Option<String>,
    preserve: bool,
}

impl Default for Ctx {
    fn default() -> Self {
        Self {
            text: TextStyle::default(),
            anon: ParagraphStyle::default(),
            align: Alignment::Left,
            link: None,
            preserve: false,
        }
    }
}

/// Apply declarations leniently: what the importer cannot represent is ignored.
fn apply(decls: &[(String, String)], text: &mut TextStyle, para: &mut ParagraphStyle, preserve: &mut bool, hidden: &mut bool) {
    for (name, value) in decls {
        let v = value.to_ascii_lowercase();
        match name.as_str() {
            "display" => *hidden = v == "none",
            "white-space" => *preserve = matches!(v.as_str(), "pre" | "pre-wrap" | "break-spaces"),
            "font-weight" => match v.as_str() {
                "bold" | "bolder" => text.bold = true,
                "normal" | "lighter" => text.bold = false,
                n => {
                    if let Ok(n) = n.parse::<u32>() {
                        text.bold = n >= 600
                    }
                }
            },
            "font-style" => text.italic = v.starts_with("italic") || v.starts_with("oblique"),
            "font-family" => {
                let first = value.split(',').next().unwrap_or("").trim().trim_matches(['\'', '"']).trim();
                if !first.is_empty() {
                    text.font = first.to_owned();
                }
            }
            "text-decoration" | "text-decoration-line" => {
                let words: Vec<&str> = v.split_whitespace().collect();
                if words.contains(&"none") {
                    text.underline = false;
                    text.strike = false;
                }
                if words.contains(&"underline") {
                    text.underline = true;
                }
                if words.contains(&"line-through") {
                    text.strike = true;
                }
            }
            "font-size" => {
                let current = f64::from(text.size_half_points);
                let half_points = if let Some(p) = v.strip_suffix('%') {
                    p.trim().parse::<f64>().ok().map(|p| current * p / 100.0)
                } else if let Some(e) = v.strip_suffix("em").filter(|e| !e.ends_with('r')) {
                    e.trim().parse::<f64>().ok().map(|e| current * e)
                } else {
                    match v.as_str() {
                        "xx-small" => Some(18.0),
                        "x-small" => Some(20.0),
                        "small" => Some(26.0),
                        "medium" => Some(24.0),
                        "large" => Some(36.0),
                        "x-large" => Some(48.0),
                        "xx-large" => Some(64.0),
                        "smaller" => Some(current / 1.2),
                        "larger" => Some(current * 1.2),
                        _ => length_twips(&v).map(|t| t / 10.0),
                    }
                };
                if let Some(h) = half_points.map(f64::round).filter(|h| (1.0..=65535.0).contains(h)) {
                    text.size_half_points = h as u16;
                }
            }
            "margin-left" | "margin-right" | "text-indent" | "margin-top" | "margin-bottom" => {
                if let Some(t) = length_twips(&v) {
                    let _ = html::css(&format!("{name}:{}pt", t / 20.0), text, para);
                }
            }
            _ => {
                // Colours, alignment, line height and page breaks as the HTML importer reads them.
                let mut t = text.clone();
                let mut p = para.clone();
                if html::css(&format!("{name}:{value}"), &mut t, &mut p).is_ok() {
                    *text = t;
                    *para = p;
                }
            }
        }
    }
}

#[derive(Default)]
struct Pending {
    style: ParagraphStyle,
    runs: Vec<Run>,
    id: Option<u64>,
    /// The text ends with a collapsible space that a following word keeps and the paragraph end drops.
    soft_space: bool,
}

impl Pending {
    fn len(&self) -> usize {
        self.runs.iter().map(|r| r.text.len()).sum()
    }

    fn push(&mut self, text: &str, ctx: &Ctx) {
        if text.is_empty() {
            return;
        }
        if let Some(last) = self.runs.last_mut() {
            if last.style == ctx.text && last.link == ctx.link {
                last.text.push_str(text);
                return;
            }
        }
        self.runs.push(Run {
            text: text.to_owned(),
            style: ctx.text.clone(),
            link: ctx.link.clone(),
        });
    }
}

struct Note {
    element: Element,
    endnote: bool,
}

pub(super) struct Reader<'a> {
    archive: &'a Archive<'a>,
    pub(super) blocks: Vec<Block>,
    pub(super) footnotes: Vec<Footnote>,
    pub(super) next: u64,
    pending: Pending,
    lists: Vec<(u64, bool)>,
    emitted: usize,
    base: String,
    sheet: Stylesheet,
    sheets: HashMap<String, String>,
    notes: HashMap<String, Note>,
    note_ids: HashSet<String>,
}

fn blank_cell(id: u64) -> Cell {
    Cell {
        paragraphs: vec![Paragraph {
            id,
            style: ParagraphStyle::default(),
            runs: vec![Run {
                text: String::new(),
                style: TextStyle::default(),
                link: None,
            }],
        }],
        row_span: 1,
        col_span: 1,
        border: None,
        fill: None,
    }
}

fn is_whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

impl<'a> Reader<'a> {
    pub(super) fn new(archive: &'a Archive<'a>) -> Self {
        Self {
            archive,
            blocks: Vec::new(),
            footnotes: Vec::new(),
            next: 1,
            pending: Pending::default(),
            lists: Vec::new(),
            emitted: 0,
            base: String::new(),
            sheet: Stylesheet::default(),
            sheets: HashMap::new(),
            notes: HashMap::new(),
            note_ids: HashSet::new(),
        }
    }

    fn id(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        id
    }

    /// Read one content document (`path` is its zip entry name) and append its blocks.
    pub(super) fn chapter(&mut self, path: &str, root: &Element) -> Result<(), Error> {
        self.base = path.to_owned();
        self.sheet = Stylesheet::default();
        self.notes.clear();
        self.note_ids.clear();
        self.pending = Pending::default();
        self.lists.clear();
        if let Some(head) = root.elements().find(|e| e.name == "head") {
            for e in head.elements() {
                match e.name.as_str() {
                    "link" if e
                        .attr("rel")
                        .is_some_and(|r| r.split_whitespace().any(|r| r.eq_ignore_ascii_case("stylesheet"))) =>
                    {
                        let Some(href) = e.attr("href") else { continue };
                        let Target::Local(name) = resolve(path, href)? else { continue };
                        if !self.sheets.contains_key(&name) {
                            let text = if self.archive.contains(&name) {
                                self.archive.read_text(&name, 4 * 1024 * 1024)?
                            } else {
                                String::new()
                            };
                            self.sheets.insert(name.clone(), text);
                        }
                        let text = self.sheets[&name].clone();
                        self.sheet.add(&text);
                    }
                    "style" => self.sheet.add(&e.text_raw()),
                    _ => {}
                }
            }
        }
        self.collect_notes(root);
        let body = root.elements().find(|e| e.name == "body").unwrap_or(root);
        let ctx = Ctx::default();
        self.element(body, &ctx)?;
        self.flush(false);
        Ok(())
    }

    /// Footnotes in the EPUB 3 pattern: a `noteref` link to an `aside` (or other element) typed as a note.
    fn collect_notes(&mut self, root: &Element) {
        let mut refs = HashSet::new();
        let mut stack = vec![root];
        let mut candidates = Vec::new();
        while let Some(e) = stack.pop() {
            if e.name == "a" && e.epub_type().any(|t| t == "noteref") {
                if let Some(id) = e.attr("href").and_then(|h| h.strip_prefix('#')) {
                    refs.insert(id.to_owned());
                }
            }
            if let Some(id) = e.attr("id") {
                if e.epub_type().any(|t| matches!(t, "footnote" | "endnote" | "rearnote" | "note")) {
                    candidates.push((id.to_owned(), e));
                    continue;
                }
            }
            stack.extend(e.elements());
        }
        for (id, e) in candidates {
            if refs.contains(&id) {
                let endnote = e.epub_type().any(|t| matches!(t, "endnote" | "rearnote"));
                self.note_ids.insert(id.clone());
                self.notes.insert(id, Note { element: e.clone(), endnote });
            }
        }
    }

    fn block_style(&self, ctx: &Ctx, level: Option<u8>) -> ParagraphStyle {
        ParagraphStyle {
            alignment: ctx.align,
            outline_level: level,
            list: self.lists.last().map(|(id, numbered)| ListMarker {
                id: *id,
                numbered: *numbered,
                level: (self.lists.len() - 1) as u8,
            }),
            ..ParagraphStyle::default()
        }
    }

    /// Close the paragraph being collected; `force` keeps it even without text (an explicit empty `<p>`).
    fn flush(&mut self, force: bool) {
        if self.pending.soft_space {
            if let Some(last) = self.pending.runs.last_mut() {
                last.text.pop();
            }
            self.pending.soft_space = false;
        }
        self.pending.runs.retain(|r| !r.text.is_empty());
        if self.pending.runs.is_empty() && !force && self.pending.id.is_none() {
            return;
        }
        let id = match self.pending.id.take() {
            Some(id) => id,
            None => self.id(),
        };
        let mut runs = std::mem::take(&mut self.pending.runs);
        if runs.is_empty() {
            runs.push(Run {
                text: String::new(),
                style: TextStyle::default(),
                link: None,
            });
        }
        self.blocks.push(Block::Paragraph(Paragraph {
            id,
            style: self.pending.style.clone(),
            runs,
        }));
        self.emitted += 1;
        // A line break continues the paragraph's style but not its page break.
        self.pending.style.page_break_before = false;
    }

    fn push_block(&mut self, block: Block) {
        self.flush(false);
        self.blocks.push(block);
        self.emitted += 1;
    }

    fn text(&mut self, text: &str, ctx: &Ctx) {
        let text: String = text
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r'))
            .collect();
        if ctx.preserve {
            if text.chars().all(is_whitespace) && text.contains('\n') && self.pending.len() == 0 {
                return; // Indentation between block elements.
            }
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            for (i, line) in text.split('\n').enumerate() {
                if i > 0 {
                    self.flush(true);
                }
                self.pending.soft_space = false;
                self.pending.push(line, ctx);
            }
            return;
        }
        let mut out = String::new();
        let mut has_text = self.pending.len() > 0;
        for c in text.chars() {
            if is_whitespace(c) {
                if has_text && !self.pending.soft_space {
                    out.push(' ');
                    self.pending.soft_space = true;
                }
            } else {
                out.push(c);
                has_text = true;
                self.pending.soft_space = false;
            }
        }
        self.pending.push(&out, ctx);
    }

    fn children(&mut self, e: &Element, ctx: &Ctx) -> Result<(), Error> {
        for child in &e.children {
            match child {
                Node::Text(t) => self.text(t, ctx),
                Node::Element(c) => self.element(c, ctx)?,
            }
        }
        Ok(())
    }

    /// Walk `e` collecting into a separate block list (a table cell or a note), returning its paragraphs.
    fn isolated(&mut self, e: &Element, ctx: &Ctx) -> Result<Vec<Paragraph>, Error> {
        let blocks = std::mem::take(&mut self.blocks);
        let pending = std::mem::take(&mut self.pending);
        let lists = std::mem::take(&mut self.lists);
        let emitted = self.emitted;
        self.pending.style = ctx.anon.clone();
        let result = self.children(e, ctx);
        self.flush(false);
        let inner = std::mem::replace(&mut self.blocks, blocks);
        self.pending = pending;
        self.lists = lists;
        self.emitted = emitted;
        result?;
        let mut paragraphs = Vec::new();
        for block in inner {
            match block {
                Block::Paragraph(p) => paragraphs.push(p),
                // Nested tables are flattened; pictures inside cells and notes are not kept.
                Block::Table(t) => {
                    for row in t.rows {
                        for cell in row {
                            paragraphs.extend(cell.paragraphs.into_iter().filter(|p| p.runs.iter().any(|r| !r.text.is_empty())));
                        }
                    }
                }
                _ => {}
            }
        }
        if paragraphs.is_empty() {
            let id = self.id();
            paragraphs.push(Paragraph {
                id,
                style: ParagraphStyle {
                    alignment: ctx.anon.alignment,
                    ..ParagraphStyle::default()
                },
                runs: vec![Run {
                    text: String::new(),
                    style: TextStyle::default(),
                    link: None,
                }],
            });
        }
        Ok(paragraphs)
    }

    fn element(&mut self, e: &Element, parent: &Ctx) -> Result<(), Error> {
        let tag = e.name.as_str();
        if matches!(
            tag,
            "head" | "script" | "style" | "noscript" | "template" | "title" | "meta" | "link" | "audio"
                | "video" | "object" | "embed" | "iframe" | "canvas" | "math" | "input" | "button"
                | "select" | "textarea" | "map" | "area" | "track" | "source" | "rt" | "rp" | "wbr"
        ) {
            return Ok(());
        }
        if e.attr("id").is_some_and(|id| self.note_ids.contains(id)) {
            return Ok(());
        }
        let mut decls = self.sheet.matching(tag, e.attr("class"));
        if let Some(style) = e.attr("style") {
            decls.extend(declarations(style));
        }
        let mut ctx = parent.clone();
        match tag {
            "b" | "strong" => ctx.text.bold = true,
            "i" | "em" | "cite" | "dfn" | "var" => ctx.text.italic = true,
            "u" | "ins" => ctx.text.underline = true,
            "s" | "strike" | "del" => ctx.text.strike = true,
            "code" | "kbd" | "samp" | "tt" | "pre" => ctx.text.font = "monospace".into(),
            "mark" => ctx.text.highlight = Some(0xffff00),
            "font" => {
                if let Some(face) = e.attr("face") {
                    decls.insert(0, ("font-family".into(), face.into()));
                }
                if let Some(color) = e.attr("color") {
                    decls.insert(0, ("color".into(), color.into()));
                }
            }
            _ => {}
        }
        if tag == "pre" {
            ctx.preserve = true;
        }
        let heading = match tag {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Some(tag.as_bytes()[1] - b'1'),
            _ => None,
        };
        let paragraph_like = heading.is_some()
            || matches!(tag, "p" | "li" | "pre" | "dt" | "dd" | "figcaption" | "caption" | "summary" | "legend");
        let container = matches!(
            tag,
            "html" | "body" | "div" | "section" | "article" | "main" | "header" | "footer" | "aside" | "nav"
                | "figure" | "blockquote" | "center" | "address" | "details" | "hgroup" | "dl" | "form"
                | "fieldset" | "ul" | "ol" | "menu" | "table" | "tr" | "td" | "th"
        );
        let mut para = if paragraph_like {
            self.block_style(parent, heading)
        } else {
            ParagraphStyle {
                alignment: parent.align,
                ..ParagraphStyle::default()
            }
        };
        if tag == "center" {
            para.alignment = Alignment::Center;
        }
        let mut hidden = false;
        apply(&decls, &mut ctx.text, &mut para, &mut ctx.preserve, &mut hidden);
        if hidden {
            return Ok(());
        }
        match tag {
            "br" => {
                self.flush(false);
                return Ok(());
            }
            "hr" => {
                self.flush(false);
                return Ok(());
            }
            "img" | "image" => return self.image(e, &decls),
            "svg" => {
                // A cover page usually wraps its picture in SVG: keep the first image.
                let mut stack = vec![e];
                while let Some(n) = stack.pop() {
                    if n.name == "image" {
                        return self.image(n, &[]);
                    }
                    stack.extend(n.elements());
                }
                return Ok(());
            }
            "ul" | "ol" | "menu" => {
                self.flush(false);
                let id = self.id();
                let pushed = self.lists.len() < 9;
                if pushed {
                    self.lists.push((id, tag == "ol"));
                }
                ctx.align = para.alignment;
                let result = self.children(e, &ctx);
                if pushed {
                    self.lists.pop();
                }
                result?;
                self.flush(false);
                self.pending.style = parent.anon.clone();
                return Ok(());
            }
            "table" => {
                self.flush(false);
                ctx.align = para.alignment;
                return self.table(e, &ctx);
            }
            "a" => {
                let noteref = e.epub_type().any(|t| t == "noteref");
                if let Some(id) = e.attr("href").and_then(|h| h.strip_prefix('#')) {
                    if noteref {
                        if let Some(note) = self.notes.remove(id) {
                            return self.note(e, note);
                        }
                    }
                }
                if let Some(href) = e.attr("href") {
                    ctx.link = Some(href.to_owned());
                }
                return self.children(e, &ctx);
            }
            _ => {}
        }
        if paragraph_like {
            self.flush(false);
            let mark = self.emitted;
            ctx.anon = para.clone();
            if tag != "li" {
                ctx.align = para.alignment;
            }
            self.pending.style = para;
            self.children(e, &ctx)?;
            let force = self.emitted == mark;
            self.flush(force);
            self.pending.style = parent.anon.clone();
            Ok(())
        } else if container {
            self.flush(false);
            ctx.align = para.alignment;
            ctx.anon = self.block_style(&ctx, None);
            self.pending.style = ctx.anon.clone();
            self.children(e, &ctx)?;
            self.flush(false);
            self.pending.style = parent.anon.clone();
            Ok(())
        } else {
            // Inline: character formatting only; paragraph properties of inline elements are ignored.
            self.children(e, &ctx)
        }
    }

    fn note(&mut self, reference: &Element, note: Note) -> Result<(), Error> {
        let paragraph = match self.pending.id {
            Some(id) => id,
            None => {
                let id = self.id();
                self.pending.id = Some(id);
                id
            }
        };
        let offset = self.pending.len();
        let paragraphs = self.isolated(&note.element, &Ctx::default())?;
        let mark = reference.text();
        let number = (self.footnotes.len() + 1).to_string();
        let id = self.id();
        self.footnotes.push(Footnote {
            id,
            at: Position { paragraph, offset },
            paragraphs,
            endnote: note.endnote,
            citation: (!mark.is_empty() && mark != number).then_some(mark),
        });
        Ok(())
    }

    fn image(&mut self, e: &Element, decls: &[(String, String)]) -> Result<(), Error> {
        let Some(src) = e
            .attr("src")
            .or_else(|| e.attr("xlink:href"))
            .or_else(|| e.attr("href"))
        else {
            return Ok(());
        };
        let data = if let Some(rest) = src.trim().strip_prefix("data:") {
            let Some((_, payload)) = rest.split_once(";base64,") else { return Ok(()) };
            use base64::Engine;
            match base64::engine::general_purpose::STANDARD.decode(payload.trim()) {
                Ok(d) if d.len() <= MAX_IMAGE => d,
                _ => return Ok(()),
            }
        } else {
            let Target::Local(name) = resolve(&self.base, src)? else {
                return Ok(()); // Remote pictures are never fetched.
            };
            if !self.archive.contains(&name) {
                return Ok(());
            }
            match self.archive.read(&name, MAX_IMAGE) {
                Ok(d) => d,
                Err(Error::Limit) => return Ok(()),
                Err(e) => return Err(e),
            }
        };
        let mime = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
            "image/jpeg"
        } else {
            return Ok(()); // GIF, SVG and WebP pictures are not kept.
        };
        let Ok((w, h)) = image::ImageReader::new(std::io::Cursor::new(&data))
            .with_guessed_format()
            .map_err(|_| ())
            .and_then(|r| r.into_dimensions().map_err(|_| ()))
        else {
            return Ok(());
        };
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 100_000_000 {
            return Ok(());
        }
        let attr = |name: &str| {
            e.attr(name)
                .filter(|v| !v.contains('%'))
                .and_then(length_twips)
        };
        let (mut width, mut height) = (attr("width"), attr("height"));
        for (name, value) in decls {
            match name.as_str() {
                "width" => width = length_twips(value).or(width),
                "height" => height = length_twips(value).or(height),
                _ => {}
            }
        }
        let clamp = |v: f64| v.round().clamp(1.0, 31_680.0 * 20.0) as u32;
        let (w, h) = (f64::from(w), f64::from(h));
        let (width, height) = match (width.filter(|v| *v >= 1.0), height.filter(|v| *v >= 1.0)) {
            (Some(x), Some(y)) => (clamp(x), clamp(y)),
            (Some(x), None) => (clamp(x), clamp(x * h / w)),
            (None, Some(y)) => (clamp(y * w / h), clamp(y)),
            (None, None) => {
                let (x, y) = (w * 15.0, h * 15.0);
                if x > f64::from(MAX_NATURAL_WIDTH) {
                    let scale = f64::from(MAX_NATURAL_WIDTH) / x;
                    (clamp(x * scale), clamp(y * scale))
                } else {
                    (clamp(x), clamp(y))
                }
            }
        };
        let id = self.id();
        self.push_block(Block::Image(Image {
            id,
            mime: mime.into(),
            data,
            width_twips: width,
            height_twips: height,
            alt: e.attr("alt").unwrap_or("").to_owned(),
        }));
        Ok(())
    }

    fn table(&mut self, e: &Element, ctx: &Ctx) -> Result<(), Error> {
        let mut rows: Vec<&Element> = Vec::new();
        let mut widths = Vec::new();
        for child in e.elements() {
            match child.name.as_str() {
                "tr" => rows.push(child),
                "thead" | "tbody" | "tfoot" => rows.extend(child.elements().filter(|r| r.name == "tr")),
                "caption" => self.element(child, ctx)?,
                "colgroup" => {
                    for col in child.elements().filter(|c| c.name == "col") {
                        let width = declarations(col.attr("style").unwrap_or(""))
                            .into_iter()
                            .rev()
                            .find(|(k, _)| k == "width")
                            .and_then(|(_, v)| length_twips(&v))
                            .or_else(|| col.attr("width").filter(|v| !v.contains('%')).and_then(length_twips));
                        widths.push(width.map(|w| w.round()).filter(|w| (1.0..=2_000_000.0).contains(w)));
                    }
                }
                "col" => widths.push(None),
                _ => {}
            }
        }
        self.flush(false);
        let height = rows.len();
        let mut grid: Vec<Vec<Option<Cell>>> = vec![Vec::new(); height];
        let mut occupied: Vec<Vec<bool>> = vec![Vec::new(); height];
        let taken = |occupied: &Vec<Vec<bool>>, r: usize, c: usize| occupied[r].get(c).copied().unwrap_or(false);
        let mut cell_ctx = ctx.clone();
        cell_ctx.link = None;
        for (r, row) in rows.iter().enumerate() {
            let mut c = 0usize;
            for cell in row.elements().filter(|c| matches!(c.name.as_str(), "td" | "th")) {
                while taken(&occupied, r, c) {
                    c += 1;
                }
                let span = |name: &str| {
                    cell.attr(name)
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .filter(|v| (1..=256).contains(v))
                        .unwrap_or(1)
                };
                let mut cols = span("colspan");
                let rows_spanned = span("rowspan").min(height - r);
                // Shrink a span that would overlap a cell spanning down from an earlier row.
                if let Some(blocked) = (c..c + cols).find(|&x| taken(&occupied, r, x)) {
                    cols = blocked - c;
                }
                if c + cols > MAX_COLUMNS {
                    return Err(Error::Limit);
                }
                let mut fill = None;
                let mut border = None;
                let decls = declarations(cell.attr("style").unwrap_or(""));
                for (name, value) in &decls {
                    match name.as_str() {
                        "background-color" | "background" => {
                            let mut t = TextStyle::default();
                            let mut p = ParagraphStyle::default();
                            if html::css(&format!("background-color:{value}"), &mut t, &mut p).is_ok() {
                                fill = t.highlight;
                            }
                        }
                        "border" => {
                            let parts: Vec<&str> = value.split_whitespace().collect();
                            if let [w, _, colour] = parts.as_slice() {
                                let mut t = TextStyle::default();
                                let mut p = ParagraphStyle::default();
                                let width = length_twips(w).map(f64::round).filter(|w| (1.0..=65535.0).contains(w));
                                if let (Some(width), Ok(())) = (width, html::css(&format!("color:{colour}"), &mut t, &mut p)) {
                                    border = Some(Border {
                                        width_twips: width as u16,
                                        color: t.color.unwrap_or(0),
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                }
                let mut text = TextStyle::default();
                let mut para = ParagraphStyle {
                    alignment: ctx.align,
                    ..ParagraphStyle::default()
                };
                let (mut preserve, mut hidden) = (false, false);
                let mut matching = self.sheet.matching(&cell.name, cell.attr("class"));
                matching.extend(decls);
                // Cell shading and borders belong to the cell, not to its text.
                matching.retain(|(k, _)| !matches!(k.as_str(), "background" | "background-color" | "border"));
                apply(&matching, &mut text, &mut para, &mut preserve, &mut hidden);
                let inner = Ctx {
                    text,
                    anon: ParagraphStyle {
                        alignment: para.alignment,
                        ..ParagraphStyle::default()
                    },
                    align: para.alignment,
                    link: None,
                    preserve,
                };
                let paragraphs = self.isolated(cell, &inner)?;
                for row in occupied.iter_mut().skip(r).take(rows_spanned) {
                    if row.len() < c + cols {
                        row.resize(c + cols, false);
                    }
                    row[c..c + cols].iter_mut().for_each(|x| *x = true);
                }
                if grid[r].len() < c + 1 {
                    grid[r].resize_with(c + 1, || None);
                }
                grid[r][c] = Some(Cell {
                    paragraphs,
                    row_span: rows_spanned as u16,
                    col_span: cols as u16,
                    border,
                    fill,
                });
                c += cols;
            }
        }
        let width = occupied.iter().map(Vec::len).max().unwrap_or(0);
        if width == 0 {
            return Ok(());
        }
        let mut table_rows = Vec::new();
        for mut row in grid {
            row.resize_with(width, || None);
            let mut cells = Vec::with_capacity(width);
            for cell in row {
                cells.push(match cell {
                    Some(cell) => cell,
                    None => {
                        let id = self.id();
                        blank_cell(id)
                    }
                });
            }
            table_rows.push(cells);
        }
        let widths: Vec<u32> = if widths.len() == width && widths.iter().all(Option::is_some) {
            widths.into_iter().map(|w| w.unwrap_or(1.0) as u32).collect()
        } else {
            Vec::new()
        };
        let id = self.id();
        self.push_block(Block::Table(Table {
            id,
            rows: table_rows,
            column_widths_twips: widths,
        }));
        Ok(())
    }
}

impl Element {
    /// Text content without whitespace collapsing (for `<style>`).
    fn text_raw(&self) -> String {
        self.children
            .iter()
            .filter_map(|n| match n {
                Node::Text(t) => Some(t.as_str()),
                Node::Element(_) => None,
            })
            .collect()
    }
}
