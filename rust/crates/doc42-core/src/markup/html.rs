//! HTML blocks with exact source positions: a tokenizer and tree builder that keep every tag's range, and a
//! renderer that collapses white space as CSS does while remembering which source characters each rendered one
//! came from.
use super::{u16_len, Block, Cell, Index, ListLevel, Piece, PieceKind, Range, Span, SpanKind, Style, Syntax};

pub(crate) const VOID: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
const RAW: &[&str] = &["script", "style", "textarea", "title", "template", "noscript", "xmp"];
const HIDDEN: &[&str] = &["head", "script", "style", "template", "noscript", "title", "meta", "link", "base"];
const BLOCK: &[&str] = &[
    "p", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "li", "div", "section", "article", "main", "header", "footer", "nav", "aside",
    "blockquote", "pre", "table", "figure", "figcaption", "form", "hr", "dl", "dt", "dd", "address", "fieldset", "details", "summary",
    "center", "hgroup", "body", "html", "caption", "thead", "tbody", "tfoot", "tr", "td", "th", "legend", "menu", "search",
];
/// Elements a new start tag of the same kind (or a block start, for <p>) closes implicitly.
const SELF_CLOSING_SIBLINGS: &[&str] = &["li", "p", "td", "th", "tr", "dt", "dd", "option"];

#[derive(Debug, Clone)]
pub(crate) struct Node {
    /// Lower-case element name; empty for text, "!" for comments and declarations.
    pub name: String,
    /// Whole node (start tag to end tag) in bytes.
    pub outer: std::ops::Range<usize>,
    pub open: std::ops::Range<usize>,
    /// End tag; empty range at the content end when implied.
    pub close: std::ops::Range<usize>,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Node {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    fn is_text(&self) -> bool {
        self.name.is_empty()
    }
}

fn is_block(name: &str) -> bool {
    BLOCK.contains(&name)
}

/// Start or end tag at `at` (`<` there): (name, closing, self-closing, end offset, attributes).
fn tag(s: &[u8], at: usize) -> Option<(String, bool, bool, usize, Vec<(String, String)>)> {
    let mut i = at + 1;
    let closing = s.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let name_start = i;
    while i < s.len() && (s[i].is_ascii_alphanumeric() || s[i] == b'-' || s[i] == b':') {
        i += 1;
    }
    if i == name_start || !s[name_start].is_ascii_alphabetic() {
        return None;
    }
    let name = String::from_utf8_lossy(&s[name_start..i]).to_ascii_lowercase();
    let mut attrs = vec![];
    loop {
        while i < s.len() && s[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= s.len() {
            return None;
        }
        if s[i] == b'>' {
            let self_closing = i > at && s[i - 1] == b'/';
            return Some((name, closing, self_closing, i + 1, attrs));
        }
        if s[i] == b'/' {
            i += 1;
            continue;
        }
        let k0 = i;
        while i < s.len() && !s[i].is_ascii_whitespace() && s[i] != b'=' && s[i] != b'>' && !(s[i] == b'/' && s.get(i + 1) == Some(&b'>')) {
            i += 1;
        }
        let key = String::from_utf8_lossy(&s[k0..i]).to_ascii_lowercase();
        while i < s.len() && s[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if s.get(i) == Some(&b'=') {
            i += 1;
            while i < s.len() && s[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < s.len() && (s[i] == b'"' || s[i] == b'\'') {
                let q = s[i];
                let v0 = i + 1;
                i = v0;
                while i < s.len() && s[i] != q {
                    i += 1;
                }
                value = decode_entities(&String::from_utf8_lossy(&s[v0..i.min(s.len())]));
                i += 1;
            } else {
                let v0 = i;
                while i < s.len() && !s[i].is_ascii_whitespace() && s[i] != b'>' {
                    i += 1;
                }
                value = decode_entities(&String::from_utf8_lossy(&s[v0..i]));
            }
        }
        if !key.is_empty() {
            attrs.push((key, value));
        }
    }
}

fn find(s: &[u8], from: usize, needle: &[u8], fold: bool) -> Option<usize> {
    if needle.is_empty() || from >= s.len() {
        return None;
    }
    (from..=s.len().saturating_sub(needle.len())).find(|&i| {
        s[i..i + needle.len()].iter().zip(needle).all(|(a, b)| if fold { a.to_ascii_lowercase() == *b } else { a == b })
    })
}

pub(crate) fn tree(src: &str) -> Vec<Node> {
    let s = src.as_bytes();
    let mut root: Vec<Node> = vec![];
    let mut stack: Vec<Node> = vec![];
    fn add(stack: &mut [Node], root: &mut Vec<Node>, n: Node) {
        match stack.last_mut() {
            Some(top) => top.children.push(n),
            None => root.push(n),
        }
    }
    fn close(stack: &mut Vec<Node>, root: &mut Vec<Node>, close: std::ops::Range<usize>) {
        let mut n = stack.pop().unwrap();
        n.outer.end = close.end;
        n.close = close;
        add(stack, root, n);
    }
    let text = |a: usize, b: usize| Node { name: String::new(), outer: a..b, open: a..a, close: b..b, attrs: vec![], children: vec![] };
    let mut i = 0;
    let mut text_start: Option<usize> = None;
    while i < s.len() {
        if s[i] == b'<' {
            let flush = |stack: &mut Vec<Node>, root: &mut Vec<Node>, ts: &mut Option<usize>, end: usize| {
                if let Some(t) = ts.take() {
                    if end > t {
                        add(stack, root, text(t, end));
                    }
                }
            };
            if s[i..].starts_with(b"<!--") {
                flush(&mut stack, &mut root, &mut text_start, i);
                let end = find(s, i + 4, b"-->", false).map(|k| k + 3).unwrap_or(s.len());
                add(&mut stack, &mut root, Node { name: "!".into(), outer: i..end, open: i..end, close: end..end, attrs: vec![], children: vec![] });
                i = end;
                continue;
            }
            if matches!(s.get(i + 1), Some(b'!') | Some(b'?')) {
                flush(&mut stack, &mut root, &mut text_start, i);
                let end = find(s, i, b">", false).map(|k| k + 1).unwrap_or(s.len());
                add(&mut stack, &mut root, Node { name: "!".into(), outer: i..end, open: i..end, close: end..end, attrs: vec![], children: vec![] });
                i = end;
                continue;
            }
            if let Some((name, closing, self_closing, end, attrs)) = tag(s, i) {
                flush(&mut stack, &mut root, &mut text_start, i);
                if closing {
                    if let Some(k) = stack.iter().rposition(|n| n.name == name) {
                        while stack.len() - 1 > k {
                            let at = i;
                            close(&mut stack, &mut root, at..at);
                        }
                        close(&mut stack, &mut root, i..end);
                    }
                    i = end;
                    continue;
                }
                // Implied end tags.
                if let Some(top) = stack.last() {
                    let implied = (SELF_CLOSING_SIBLINGS.contains(&name.as_str()) && top.name == name)
                        || (top.name == "p" && is_block(&name))
                        || (name == "li" && top.name == "p")
                        || ((name == "td" || name == "th") && (top.name == "td" || top.name == "th"))
                        || ((name == "dt" || name == "dd") && (top.name == "dt" || top.name == "dd"));
                    if implied {
                        close(&mut stack, &mut root, i..i);
                    }
                }
                if name == "tr" {
                    while stack.last().is_some_and(|n| n.name == "td" || n.name == "th" || n.name == "tr") {
                        close(&mut stack, &mut root, i..i);
                    }
                }
                if name == "li" {
                    while stack.last().is_some_and(|n| n.name == "li" || n.name == "p") {
                        close(&mut stack, &mut root, i..i);
                    }
                }
                let node = Node { name: name.clone(), outer: i..end, open: i..end, close: end..end, attrs, children: vec![] };
                if VOID.contains(&name.as_str()) || self_closing {
                    add(&mut stack, &mut root, node);
                    i = end;
                    continue;
                }
                if RAW.contains(&name.as_str()) {
                    let close_tag = format!("</{name}");
                    let stop = find(s, end, close_tag.as_bytes(), true).unwrap_or(s.len());
                    let close_end = find(s, stop, b">", false).map(|k| k + 1).unwrap_or(s.len());
                    let mut n = node;
                    if stop > end {
                        n.children.push(text(end, stop));
                    }
                    n.close = stop..close_end;
                    n.outer.end = close_end;
                    add(&mut stack, &mut root, n);
                    i = close_end;
                    continue;
                }
                stack.push(node);
                i = end;
                continue;
            }
        }
        if text_start.is_none() {
            text_start = Some(i);
        }
        i += 1;
    }
    if let Some(t) = text_start {
        add(&mut stack, &mut root, text(t, s.len()));
    }
    while !stack.is_empty() {
        close(&mut stack, &mut root, s.len()..s.len());
    }
    root
}

const ENTITIES: &[(&str, &str)] = &[
    ("amp", "&"), ("lt", "<"), ("gt", ">"), ("quot", "\""), ("apos", "'"), ("nbsp", "\u{A0}"), ("mdash", "\u{2014}"), ("ndash", "\u{2013}"),
    ("laquo", "\u{AB}"), ("raquo", "\u{BB}"), ("copy", "\u{A9}"), ("reg", "\u{AE}"), ("trade", "\u{2122}"), ("hellip", "\u{2026}"),
    ("rsquo", "\u{2019}"), ("lsquo", "\u{2018}"), ("rdquo", "\u{201D}"), ("ldquo", "\u{201C}"), ("bull", "\u{2022}"), ("middot", "\u{B7}"),
    ("times", "\u{D7}"), ("deg", "\u{B0}"), ("euro", "\u{20AC}"), ("shy", "\u{AD}"), ("thinsp", "\u{2009}"), ("ensp", "\u{2002}"), ("emsp", "\u{2003}"),
];

/// Entity at `at` (`&` there): decoded text and length in bytes.
fn entity(s: &str, at: usize) -> Option<(String, usize)> {
    let rest = &s[at + 1..];
    let semi = rest.bytes().take(32).position(|c| c == b';')?;
    let name = &rest[..semi];
    let value = if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
        char::from_u32(u32::from_str_radix(hex, 16).ok()?)?.to_string()
    } else if let Some(dec) = name.strip_prefix('#') {
        char::from_u32(dec.parse().ok()?)?.to_string()
    } else {
        ENTITIES.iter().find(|(k, _)| *k == name)?.1.to_string()
    };
    Some((value, semi + 2))
}

pub(crate) fn decode_entities(s: &str) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        if s.as_bytes()[i] == b'&' {
            if let Some((v, n)) = entity(s, i) {
                out.push_str(&v);
                i += n;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

struct Ctx {
    quote: u8,
    lists: Vec<(ListLevel, Range, Range)>,
    item: Option<(Range, Range)>,
    item_first: bool,
    pre: bool,
    quote_element: Option<(Range, Range)>,
}

struct Renderer<'a> {
    src: &'a str,
    idx: &'a Index,
    blocks: Vec<Block>,
}

pub(crate) fn parse(src: &str, idx: &Index) -> Vec<Block> {
    let nodes = tree(src);
    let mut r = Renderer { src, idx, blocks: vec![] };
    let ctx = Ctx { quote: 0, lists: vec![], item: None, item_first: false, pre: false, quote_element: None };
    r.children(&nodes, &ctx);
    r.blocks
}

fn span_kind(name: &str) -> Option<SpanKind> {
    Some(match name {
        "b" | "strong" => SpanKind::Strong,
        "i" | "em" | "cite" | "dfn" | "var" => SpanKind::Emphasis,
        "u" | "ins" => SpanKind::Underline,
        "s" | "strike" | "del" => SpanKind::Strike,
        "code" | "kbd" | "samp" | "tt" => SpanKind::Code,
        "a" => SpanKind::Link,
        "sup" => SpanKind::Superscript,
        "sub" => SpanKind::Subscript,
        "mark" => SpanKind::Mark,
        _ => return None,
    })
}

/// Inline content of one block being rendered.
struct Inline {
    block: Block,
    /// The last rendered character is a (collapsible) space.
    space: bool,
}

impl<'a> Renderer<'a> {
    fn r(&self, b: &std::ops::Range<usize>) -> Range {
        self.idx.range(b.clone())
    }

    fn hidden(&self, n: &Node) -> bool {
        n.name == "!" || HIDDEN.contains(&n.name.as_str())
            || (n.name == "input" && n.attr("type").is_some_and(|t| t.eq_ignore_ascii_case("hidden")))
            || n.attr("hidden").is_some()
    }

    fn blank(&self, n: &Node) -> bool {
        n.is_text() && self.src[n.outer.clone()].bytes().all(|c| c.is_ascii_whitespace())
    }

    fn inline_only(&self, n: &Node) -> bool {
        n.children.iter().all(|c| c.is_text() || self.hidden(c) || !is_block(&c.name))
    }

    /// Block-level children: runs of inline content become anonymous blocks.
    fn children(&mut self, nodes: &[Node], ctx: &Ctx) {
        let mut run: Vec<&Node> = vec![];
        for n in nodes {
            if self.hidden(n) {
                continue;
            }
            if n.is_text() || !is_block(&n.name) {
                run.push(n);
                continue;
            }
            self.anonymous(&run, ctx);
            run.clear();
            self.element(n, ctx);
        }
        self.anonymous(&run, ctx);
    }

    fn anonymous(&mut self, run: &[&Node], ctx: &Ctx) {
        if run.iter().all(|n| self.blank(n)) {
            return;
        }
        let style = if ctx.pre { Style::Code } else { Style::Paragraph };
        let mut inline = self.begin(style, 0, ctx);
        for n in run {
            self.inline(n, &mut inline, ctx.pre);
        }
        let start = run.iter().find(|n| !self.blank(n)).map(|n| n.outer.start).unwrap_or(0);
        let end = run.iter().rev().find(|n| !self.blank(n)).map(|n| n.outer.end).unwrap_or(start);
        self.finish(inline, self.r(&(start..end)), None, None, String::new());
    }

    fn begin(&mut self, style: Style, level: u8, ctx: &Ctx) -> Inline {
        let mut block = Block {
            style,
            level,
            quote: ctx.quote,
            lists: ctx.lists.iter().map(|l| l.0.clone()).collect(),
            marker: false,
            source: [0, 0],
            content: [0, 0],
            text: String::new(),
            pieces: vec![],
            spans: vec![],
            cells: vec![],
            syntax: Syntax { item: ctx.item, list_element: ctx.lists.last().map(|l| (l.1, l.2)), quote_element: ctx.quote_element, ..Default::default() },
        };
        if ctx.item_first && !ctx.lists.is_empty() {
            let depth = ctx.lists.len();
            let level = &ctx.lists[depth - 1].0;
            let label = if level.ordered { format!("{}.", level.number) } else { super::markdown::BULLETS[(depth - 1) % 3].to_string() };
            let anchor = ctx.item.map(|i| [i.0[1], i.0[1]]).unwrap_or([0, 0]);
            let text = format!("\t{label}\t");
            let end = u16_len(&text);
            block.text = text;
            block.marker = true;
            block.pieces.push(Piece { kind: PieceKind::Generated, rendered: [0, end], source: anchor, src: None });
        }
        Inline { block, space: true }
    }

    fn element(&mut self, n: &Node, ctx: &Ctx) {
        let name = n.name.as_str();
        match name {
            "hr" => {
                let mut inline = self.begin(Style::Rule, 0, ctx);
                inline.block.text.push('\u{2E3B}');
                let r = self.r(&n.outer);
                let at = u16_len(&inline.block.text);
                inline.block.pieces.push(Piece { kind: PieceKind::Atom, rendered: [at - 1, at], source: r, src: None });
                self.finish(inline, r, None, None, "hr".into());
            }
            "table" => self.table(n, ctx),
            "ul" | "ol" | "menu" => {
                let start = n.attr("start").and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(1);
                let mut number = start;
                let mut c = Ctx { quote: ctx.quote, lists: ctx.lists.clone(), item: None, item_first: false, pre: ctx.pre, quote_element: None };
                for child in &n.children {
                    if child.name == "li" {
                        if let Some(v) = child.attr("value").and_then(|v| v.trim().parse::<u64>().ok()) {
                            number = v;
                        }
                        let mut lists = ctx.lists.clone();
                        lists.push((ListLevel { ordered: name == "ol", number }, self.r(&n.open), self.r(&n.close)));
                        c.lists = lists;
                        c.item = Some((self.r(&child.open), self.r(&child.close)));
                        c.item_first = true;
                        self.item(child, &c);
                        number += 1;
                    } else if !self.hidden(child) && !self.blank(child) {
                        c.lists = ctx.lists.clone();
                        c.item = None;
                        c.item_first = false;
                        self.children(std::slice::from_ref(child), &c);
                    }
                }
            }
            "blockquote" => {
                let kids: Vec<&Node> = n.children.iter().filter(|c| !self.blank(c) && !self.hidden(c)).collect();
                let only = kids.len() == 1 || self.inline_only(n);
                let c = Ctx {
                    quote: ctx.quote + 1,
                    lists: ctx.lists.clone(),
                    item: ctx.item,
                    item_first: ctx.item_first,
                    pre: ctx.pre,
                    quote_element: only.then(|| (self.r(&n.open), self.r(&n.close))),
                };
                if self.inline_only(n) {
                    self.leaf(n, Style::Paragraph, 0, &c, false);
                } else {
                    self.children(&n.children, &c);
                }
            }
            _ => {
                let (style, level) = match name {
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => (Style::Heading, name[1..].parse().unwrap_or(1)),
                    "pre" => (Style::Code, 0),
                    _ => (Style::Paragraph, 0),
                };
                if self.inline_only(n) {
                    self.leaf(n, style, level, ctx, true);
                } else {
                    let c = Ctx { pre: ctx.pre || name == "pre", ..clone_ctx(ctx) };
                    self.children(&n.children, &c);
                }
            }
        }
    }

    fn item(&mut self, li: &Node, ctx: &Ctx) {
        if self.inline_only(li) {
            self.leaf(li, Style::Paragraph, 0, ctx, true);
            return;
        }
        // Mixed item: its first paragraph shows the marker, nested blocks follow.
        let mut first = true;
        let mut run: Vec<&Node> = vec![];
        let mut c = clone_ctx(ctx);
        for n in &li.children {
            if self.hidden(n) {
                continue;
            }
            if n.is_text() || !is_block(&n.name) {
                run.push(n);
                continue;
            }
            if !run.iter().all(|r| self.blank(r)) {
                c.item_first = first;
                self.anonymous(&run, &c);
                first = false;
            }
            run.clear();
            c.item_first = first && n.name != "ul" && n.name != "ol";
            self.element(n, &c);
            if c.item_first {
                first = false;
            }
        }
        c.item_first = first;
        self.anonymous(&run, &c);
    }

    fn leaf(&mut self, n: &Node, style: Style, level: u8, ctx: &Ctx, own: bool) {
        let pre = ctx.pre || n.name == "pre";
        let mut inline = self.begin(style, level, ctx);
        let mut skip_newline = pre;
        for c in &n.children {
            if skip_newline && c.is_text() && self.src[c.outer.clone()].starts_with('\n') {
                // The line break right after <pre> is not content.
                let t = Node { outer: c.outer.start + 1..c.outer.end, ..c.clone() };
                self.inline(&t, &mut inline, pre);
            } else {
                self.inline(c, &mut inline, pre);
            }
            skip_newline = false;
        }
        let source = self.r(&n.outer);
        let open = own.then(|| self.r(&n.open));
        let close = own.then(|| self.r(&n.close));
        self.finish(inline, source, open, close, if own { n.name.clone() } else { String::new() });
    }

    fn push(&self, inline: &mut Inline, kind: PieceKind, text: &str, source: Range, src: Option<String>) {
        let start = u16_len(&inline.block.text);
        inline.block.text.push_str(text);
        let end = u16_len(&inline.block.text);
        inline.block.pieces.push(Piece { kind, rendered: [start, end], source, src });
        inline.space = text.ends_with(' ');
    }

    fn inline(&mut self, n: &Node, inline: &mut Inline, pre: bool) {
        if self.hidden(n) {
            return;
        }
        if n.is_text() {
            self.text(n.outer.clone(), inline, pre);
            return;
        }
        match n.name.as_str() {
            "br" => {
                let r = self.r(&n.outer);
                self.push(inline, PieceKind::Atom, "\u{2028}", r, None);
                inline.space = true;
                return;
            }
            "img" => {
                let r = self.r(&n.outer);
                let src = n.attr("src").map(str::to_owned);
                self.push(inline, PieceKind::Atom, "\u{FFFC}", r, src);
                return;
            }
            _ => {}
        }
        let start = u16_len(&inline.block.text);
        for c in &n.children {
            self.inline(c, inline, pre || n.name == "pre");
        }
        let end = u16_len(&inline.block.text);
        let kind = span_kind(&n.name).unwrap_or(SpanKind::Other);
        let href = (kind == SpanKind::Link).then(|| n.attr("href").unwrap_or("").to_owned());
        inline.block.spans.push(Span { kind, href, open: self.r(&n.open), close: self.r(&n.close), content: [start, end] });
    }

    /// Text with entities decoded and white space collapsed: single spaces map one to one, other white space runs
    /// render as one space (an atom), and spaces after a space or at the block start render as nothing.
    fn text(&mut self, range: std::ops::Range<usize>, inline: &mut Inline, pre: bool) {
        let s = self.src;
        let bytes = s.as_bytes();
        let mut i = range.start;
        let mut run_start = i;
        let flush = |r: &mut Self, inline: &mut Inline, a: usize, b: usize| {
            if b > a {
                let t = &s[a..b];
                let src = r.r(&(a..b));
                r.push(inline, PieceKind::Text, t, src, None);
            }
        };
        while i < range.end {
            let c = bytes[i];
            if c == b'&' {
                if let Some((v, len)) = entity(s, i) {
                    flush(self, inline, run_start, i);
                    let src = self.r(&(i..i + len));
                    self.push(inline, PieceKind::Atom, &v, src, None);
                    i += len;
                    run_start = i;
                    continue;
                }
            }
            if pre && c == b'\n' {
                flush(self, inline, run_start, i);
                let src = self.r(&(i..i + 1));
                self.push(inline, PieceKind::Atom, "\u{2028}", src, None);
                i += 1;
                run_start = i;
                continue;
            }
            if !pre && c.is_ascii_whitespace() {
                flush(self, inline, run_start, i);
                let ws = i;
                while i < range.end && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if !inline.space {
                    let src = self.r(&(ws..i));
                    let kind = if i - ws == 1 && bytes[ws] == b' ' { PieceKind::Text } else { PieceKind::Atom };
                    self.push(inline, kind, " ", src, None);
                }
                run_start = i;
                continue;
            }
            inline.space = false;
            i += s[i..].chars().next().map(char::len_utf8).unwrap_or(1);
        }
        flush(self, inline, run_start, i);
        if let Some(last) = inline.block.pieces.last() {
            if last.kind != PieceKind::Generated {
                inline.space = inline.block.text.ends_with(' ') || inline.block.text.ends_with('\u{2028}');
            }
        }
    }

    fn finish(&mut self, mut inline: Inline, source: Range, open: Option<Range>, close: Option<Range>, tag: String) {
        // A trailing collapsed space does not render.
        while inline.block.text.ends_with(' ') {
            let Some(last) = inline.block.pieces.last() else { break };
            if last.kind == PieceKind::Generated || last.rendered[1] - last.rendered[0] != 1 {
                break;
            }
            inline.block.pieces.pop();
            inline.block.text.pop();
            let end = u16_len(&inline.block.text);
            for sp in &mut inline.block.spans {
                sp.content[1] = sp.content[1].min(end);
                sp.content[0] = sp.content[0].min(end);
            }
        }
        let b = &mut inline.block;
        b.source = source;
        b.content = match (open, close) {
            (Some(o), Some(c)) => [o[1], c[0].max(o[1])],
            _ => source,
        };
        b.syntax.own_open = open;
        b.syntax.own_close = close;
        b.syntax.tag = tag;
        self.blocks.push(inline.block);
    }

    fn table(&mut self, n: &Node, ctx: &Ctx) {
        let mut inline = self.begin(Style::Table, 0, ctx);
        let mut rows: Vec<&Node> = vec![];
        fn collect<'n>(n: &'n Node, rows: &mut Vec<&'n Node>) {
            for c in &n.children {
                match c.name.as_str() {
                    "tr" => rows.push(c),
                    "thead" | "tbody" | "tfoot" => collect(c, rows),
                    _ => {}
                }
            }
        }
        collect(n, &mut rows);
        let mut first = true;
        for (row, tr) in rows.iter().enumerate() {
            let mut column = 0;
            for cell in tr.children.iter().filter(|c| c.name == "td" || c.name == "th") {
                if !first {
                    let at = self.r(&(cell.outer.start..cell.outer.start));
                    self.push(&mut inline, PieceKind::Generated, "\n", at, None);
                }
                first = false;
                inline.space = true;
                let start = u16_len(&inline.block.text);
                for c in &cell.children {
                    self.inline(c, &mut inline, false);
                }
                while inline.block.text.ends_with(' ') && inline.block.pieces.last().is_some_and(|p| p.rendered[1] - p.rendered[0] == 1 && p.kind != PieceKind::Generated) {
                    inline.block.pieces.pop();
                    inline.block.text.pop();
                }
                let end = u16_len(&inline.block.text);
                if end == start {
                    // An empty cell: a caret position right after its start tag, so typing goes into it.
                    let at = self.r(&(cell.open.end..cell.open.end));
                    inline.block.pieces.push(Piece { kind: PieceKind::Text, rendered: [end, end], source: at, src: None });
                }
                inline.block.cells.push(Cell { row, column, header: cell.name == "th", rendered: [start, end] });
                column += 1;
            }
        }
        let source = self.r(&n.outer);
        self.finish(inline, source, None, None, "table".into());
    }
}

fn clone_ctx(c: &Ctx) -> Ctx {
    Ctx { quote: c.quote, lists: c.lists.clone(), item: c.item, item_first: c.item_first, pre: c.pre, quote_element: c.quote_element }
}
