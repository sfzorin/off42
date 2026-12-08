//! Colouring of Markdown and HTML/XML source (the Mac's `MarkupHighlighter`), in the same five token kinds:
//! HTML tag names and Markdown headings are keywords, attributes and list markers keys, attribute values, code and
//! link targets strings, entities numbers, comments, quotes, front matter and emphasis delimiters comments.
use super::highlight::{Token, TokenKind};

struct Out<'a> {
    u16s: &'a [usize],
    bytes: &'a [usize],
    tokens: Vec<Token>,
}

impl Out<'_> {
    fn push(&mut self, from: usize, to: usize, kind: TokenKind) {
        if to > from {
            self.tokens.push(Token { start: self.u16s[from], end: self.u16s[to], byte_start: self.bytes[from], byte_end: self.bytes[to], kind });
        }
    }
}

fn starts(c: &[char], i: usize, s: &str) -> bool {
    let mut k = i;
    for ch in s.chars() {
        if c.get(k) != Some(&ch) {
            return false;
        }
        k += 1;
    }
    true
}

fn find(c: &[char], from: usize, s: &str) -> Option<usize> {
    (from..c.len()).find(|&k| starts(c, k, s))
}

pub(super) fn tokens(html: bool, text: &str) -> Vec<Token> {
    let c: Vec<char> = text.chars().collect();
    let (mut u16s, mut bytes) = (Vec::with_capacity(c.len() + 1), Vec::with_capacity(c.len() + 1));
    let (mut u, mut b) = (0, 0);
    for ch in &c {
        u16s.push(u);
        bytes.push(b);
        u += ch.len_utf16();
        b += ch.len_utf8();
    }
    u16s.push(u);
    bytes.push(b);
    let mut out = Out { u16s: &u16s, bytes: &bytes, tokens: vec![] };
    if html { scan_html(&c, &mut out) } else { scan_markdown(&c, &mut out) }
    out.tokens.sort_by_key(|t| t.start);
    out.tokens
}

fn scan_html(c: &[char], out: &mut Out) {
    let mut i = 0;
    while i < c.len() {
        if starts(c, i, "<!--") {
            let end = find(c, i + 4, "-->").map(|k| k + 3).unwrap_or(c.len());
            out.push(i, end, TokenKind::Comment);
            i = end;
        } else if c[i] == '<' && c.get(i + 1).is_some_and(|n| n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?')) {
            let mut k = i + 1;
            while k < c.len() && matches!(c[k], '/' | '!' | '?') {
                k += 1;
            }
            let name = k;
            while k < c.len() && (c[k].is_alphanumeric() || matches!(c[k], ':' | '-' | '_')) {
                k += 1;
            }
            out.push(name, k, TokenKind::Keyword);
            while k < c.len() && c[k] != '>' && c[k] != '<' {
                if c[k] == '"' || c[k] == '\'' {
                    let q = c[k];
                    let end = (k + 1..c.len()).find(|&j| c[j] == q).map(|j| j + 1).unwrap_or(c.len());
                    out.push(k, end, TokenKind::String);
                    k = end;
                } else if c[k].is_alphabetic() || matches!(c[k], '_' | ':' | '@') {
                    let a = k;
                    while k < c.len() && (c[k].is_alphanumeric() || matches!(c[k], '-' | '_' | ':' | '.' | '@')) {
                        k += 1;
                    }
                    out.push(a, k, TokenKind::Key);
                } else {
                    k += 1;
                }
            }
            i = if k < c.len() && c[k] == '>' { k + 1 } else { k };
        } else if c[i] == '&' {
            let mut k = i + 1;
            if c.get(k) == Some(&'#') {
                k += 1;
            }
            let a = k;
            while k < c.len() && c[k].is_ascii_alphanumeric() {
                k += 1;
            }
            if k > a && c.get(k) == Some(&';') {
                out.push(i, k + 1, TokenKind::Number);
                i = k + 1;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
}

fn scan_markdown(c: &[char], out: &mut Out) {
    let mut i = 0;
    // Front matter.
    if starts(c, 0, "---\n") {
        let mut k = 4;
        while k < c.len() {
            let line_end = (k..c.len()).find(|&j| c[j] == '\n').unwrap_or(c.len());
            let line: String = c[k..line_end].iter().collect();
            if line.trim_end() == "---" || line.trim_end() == "..." {
                out.push(0, line_end, TokenKind::Comment);
                i = line_end;
                break;
            }
            k = line_end + 1;
        }
    }
    let mut fence: Option<String> = None;
    let mut fence_start = 0;
    while i < c.len() {
        let line_end = (i..c.len()).find(|&j| c[j] == '\n').unwrap_or(c.len());
        let line = &c[i..line_end];
        let indent = line.iter().take_while(|ch| **ch == ' ').count();
        let rest: String = line[indent.min(line.len())..].iter().collect();
        if let Some(f) = &fence {
            if indent <= 3 && rest.trim_end().starts_with(f.as_str()) && rest.trim_end().chars().all(|ch| ch == f.chars().next().unwrap()) {
                out.push(fence_start, line_end, TokenKind::String);
                fence = None;
            }
            i = line_end + 1;
            continue;
        }
        if indent <= 3 && (rest.starts_with("```") || rest.starts_with("~~~")) {
            fence = Some(rest[..3].to_owned());
            fence_start = i;
            i = line_end + 1;
            if i > c.len() {
                out.push(fence_start, c.len(), TokenKind::String);
            }
            continue;
        }
        let hashes = rest.chars().take_while(|ch| *ch == '#').count();
        if indent <= 3 && (1..=6).contains(&hashes) && rest[hashes..].chars().next().is_none_or(char::is_whitespace) {
            out.push(i, line_end, TokenKind::Keyword);
            i = line_end + 1;
            continue;
        }
        let mut k = i;
        if indent <= 3 && rest.starts_with('>') {
            k = i + indent;
            while k < line_end && matches!(c[k], '>' | ' ') {
                k += 1;
            }
            out.push(i, k, TokenKind::Comment);
        }
        // List marker.
        let lead = (k..line_end).take_while(|&j| c[j] == ' ' || c[j] == '\t').count();
        let m = k + lead;
        if m < line_end && matches!(c[m], '-' | '*' | '+') && c.get(m + 1).is_some_and(|n| *n == ' ' || *n == '\t') {
            out.push(m, m + 1, TokenKind::Key);
            k = m + 1;
        } else {
            let digits = (m..line_end).take_while(|&j| c[j].is_ascii_digit()).count();
            if digits > 0 && c.get(m + digits).is_some_and(|n| *n == '.' || *n == ')') && c.get(m + digits + 1).is_some_and(|n| *n == ' ' || *n == '\t') {
                out.push(m, m + digits + 1, TokenKind::Key);
                k = m + digits + 1;
            }
        }
        inline(c, k, line_end, out);
        i = line_end + 1;
    }
    if fence.is_some() {
        out.push(fence_start, c.len(), TokenKind::String);
    }
}

fn inline(c: &[char], from: usize, to: usize, out: &mut Out) {
    let mut k = from;
    while k < to {
        let ch = c[k];
        if ch == '\\' {
            k += 2;
        } else if ch == '`' {
            let end = (k + 1..to).find(|&j| c[j] == '`').map(|j| j + 1);
            match end {
                Some(e) => {
                    out.push(k, e, TokenKind::String);
                    k = e;
                }
                None => k += 1,
            }
        } else if starts(c, k, "<!--") {
            let end = find(c, k + 4, "-->").map(|j| j + 3).unwrap_or(c.len());
            out.push(k, end, TokenKind::Comment);
            k = end;
        } else if starts(c, k, "](") {
            let end = (k + 2..to).find(|&j| c[j] == ')').unwrap_or(to);
            out.push(k + 2, end, TokenKind::String);
            k = end;
        } else if starts(c, k, "**") || starts(c, k, "__") || starts(c, k, "~~") {
            out.push(k, k + 2, TokenKind::Comment);
            k += 2;
        } else if ch == '*' && (k + 1 < to && !c[k + 1].is_whitespace() || k > from && !c[k - 1].is_whitespace()) {
            out.push(k, k + 1, TokenKind::Comment);
            k += 1;
        } else {
            k += 1;
        }
    }
}
