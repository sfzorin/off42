//! Syntax colouring of source files: a port of the Mac's single-regex `SourceHighlighter`.
//!
//! The Mac runs one alternation `comment | string | key | number | word` (JSON: `key | comment | string | ...`) with
//! NSRegularExpression and colours each match. This scanner tries the same alternatives in the same order at each
//! position, takes the first that matches, and continues after it, so tokens are the regex's matches. Differences
//! from ICU: `\d` is ASCII digits and `\w` is alphanumeric or `_` (combining marks are not word characters).
//!
//! Markdown and HTML/XML are coloured by `markup_tokens` (the Mac's markup highlighter); plain text gets no tokens.
use super::language::{Family, Language};
use serde::Serialize;
use std::collections::HashSet;

/// Texts this long (UTF-16 code units) or longer are not coloured, as on the Mac.
pub const MAX_HIGHLIGHT: usize = 2_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TokenKind {
    Comment = 0,
    String = 1,
    /// JSON/YAML/INI keys, INI sections, CSS properties and colours, annotations, C preprocessor lines, shell
    /// variables.
    Key = 2,
    Number = 3,
    Keyword = 4,
}

/// A coloured range. `start`/`end` are UTF-16 code units (JavaScript, Android, iOS, AppKit); `byte_start`/`byte_end`
/// are UTF-8 byte offsets into the same text (Rust hosts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Token {
    pub start: usize,
    pub end: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub kind: TokenKind,
}

#[derive(Clone, Copy)]
enum M {
    /// `P[^\n]*`
    Line(&'static str),
    /// `^[ \t]*[#;][^\n]*`
    IniComment,
    /// `open[\s\S]*?(?:close|\z)`
    Block(&'static str, &'static str),
    /// `"(?:\\.|[^"\\\n])*"?` and the `'` form.
    Quoted(char),
    /// `` `(?:\\.|[^`\\])*`? ``
    Backtick,
    /// `"""…"""|'''…'''`, unterminated to the end.
    Triple,
    /// Rust `'(?:\\.|[^'\\\n])'`
    RustChar,
    /// `^[ \t]*#[ \t]*\w+`
    Preprocessor,
    /// `@\w+`
    At,
    /// `@[\w.]+`
    PythonDecorator,
    /// `\$\{?[\w@#?*!$-]+\}?`
    ShellVariable,
    /// `^[ \t-]*[\w.\-"' ]+?(?=:(?:\s|$))`
    YamlKey,
    /// `"(?:\\.|[^"\\\n])*"(?=\s*:)`
    JsonKey,
    /// `^[ \t]*\[[^\]\n]*\]`
    IniSection,
    /// `^[ \t]*[\w.\-]+(?=[ \t]*[=:])`
    IniKey,
    /// `#[0-9A-Fa-f]{3,8}\b`
    CssColor,
    /// `[\w-]+(?=\s*:[^{]*;)`
    CssProperty,
}

struct Syntax {
    comments: Vec<M>,
    strings: Vec<M>,
    extras: Vec<M>,
    json: bool,
}

fn syntax(l: &Language) -> Option<Syntax> {
    use M::*;
    let (mut strings, mut extras) = (vec![Quoted('"'), Quoted('\'')], vec![]);
    let comments = match l.family {
        Family::Plain | Family::Markdown | Family::Html => return None,
        Family::CLike => {
            if l.id == "rust" {
                strings = vec![Quoted('"'), RustChar];
            }
            if matches!(l.id, "c" | "cpp" | "objc") {
                extras.push(Preprocessor);
            }
            extras.push(At);
            vec![Line("//"), Block("/*", "*/")]
        }
        Family::Hash => {
            match l.id {
                "yaml" => extras.push(YamlKey),
                "python" => extras.push(PythonDecorator),
                "shell" => extras.push(ShellVariable),
                _ => {}
            }
            vec![Line("#")]
        }
        Family::Sql => {
            strings = vec![Quoted('\''), Quoted('"')];
            vec![Line("--"), Block("/*", "*/")]
        }
        Family::Lua => vec![Block("--[[", "]]"), Line("--")],
        Family::Json => {
            strings = vec![Quoted('"')];
            extras.push(JsonKey);
            vec![Line("//")]
        }
        Family::Ini => {
            extras = vec![IniSection, IniKey];
            vec![IniComment]
        }
        Family::Css => {
            extras = vec![CssColor, CssProperty];
            vec![Block("/*", "*/")]
        }
    };
    if l.triple_quotes {
        strings.insert(0, Triple);
    }
    if l.backticks {
        strings.insert(0, Backtick);
    }
    Some(Syntax { comments, strings, extras, json: l.family == Family::Json })
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Characters `.` does not match and `$` stops before (ICU line terminators).
fn is_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

struct Scanner<'a> {
    c: &'a [char],
}

impl Scanner<'_> {
    fn at(&self, i: usize) -> Option<char> {
        self.c.get(i).copied()
    }

    fn starts(&self, i: usize, s: &str) -> bool {
        s.chars().enumerate().all(|(k, ch)| self.at(i + k) == Some(ch))
    }

    fn line_start(&self, i: usize) -> bool {
        i == 0 || (is_terminator(self.c[i - 1]) && !(self.c[i - 1] == '\r' && self.at(i) == Some('\n')))
    }

    fn skip(&self, mut i: usize, f: impl Fn(char) -> bool) -> usize {
        while self.at(i).is_some_and(&f) {
            i += 1;
        }
        i
    }

    fn to_line_end(&self, i: usize) -> usize {
        self.skip(i, |c| c != '\n')
    }

    fn find(&self, from: usize, s: &str) -> Option<usize> {
        (from..self.c.len()).find(|&k| self.starts(k, s))
    }

    /// The body and optional closing quote of `q…q`; `multiline`: the body may hold newlines. Returns the end and
    /// whether the closing quote is there.
    fn quoted(&self, i: usize, q: char, multiline: bool) -> Option<(usize, bool)> {
        if self.at(i) != Some(q) {
            return None;
        }
        let mut j = i + 1;
        while let Some(ch) = self.at(j) {
            if ch == '\\' {
                if self.at(j + 1).is_some_and(|n| !is_terminator(n)) {
                    j += 2;
                    continue;
                }
                break;
            }
            if ch == q || (!multiline && ch == '\n') {
                break;
            }
            j += 1;
        }
        if self.at(j) == Some(q) {
            return Some((j + 1, true));
        }
        Some((j, false))
    }

    fn word_run(&self, i: usize, extra: &[char]) -> usize {
        self.skip(i, |c| is_word(c) || extra.contains(&c))
    }

    fn matches(&self, m: M, i: usize) -> Option<usize> {
        let c = self.at(i)?;
        match m {
            M::Line(p) => self.starts(i, p).then(|| self.to_line_end(i + p.chars().count())),
            M::IniComment => {
                if !self.line_start(i) {
                    return None;
                }
                let j = self.skip(i, |c| c == ' ' || c == '\t');
                matches!(self.at(j), Some('#' | ';')).then(|| self.to_line_end(j + 1))
            }
            M::Block(open, close) => {
                if !self.starts(i, open) {
                    return None;
                }
                let from = i + open.chars().count();
                Some(self.find(from, close).map(|k| k + close.chars().count()).unwrap_or(self.c.len()))
            }
            M::Quoted(q) => self.quoted(i, q, false).map(|(end, _)| end),
            M::Backtick => self.quoted(i, '`', true).map(|(end, _)| end),
            M::Triple => {
                for t in ["\"\"\"", "'''"] {
                    if self.starts(i, t) {
                        return Some(self.find(i + 3, t).map(|k| k + 3).unwrap_or(self.c.len()));
                    }
                }
                None
            }
            M::RustChar => {
                if c != '\'' {
                    return None;
                }
                let j = match self.at(i + 1)? {
                    '\\' if self.at(i + 2).is_some_and(|n| !is_terminator(n)) => i + 3,
                    '\'' | '\\' | '\n' => return None,
                    _ => i + 2,
                };
                (self.at(j) == Some('\'')).then_some(j + 1)
            }
            M::Preprocessor => {
                if !self.line_start(i) {
                    return None;
                }
                let j = self.skip(i, |c| c == ' ' || c == '\t');
                if self.at(j) != Some('#') {
                    return None;
                }
                let k = self.skip(j + 1, |c| c == ' ' || c == '\t');
                let end = self.word_run(k, &[]);
                (end > k).then_some(end)
            }
            M::At | M::PythonDecorator => {
                if c != '@' {
                    return None;
                }
                let end = self.word_run(i + 1, if matches!(m, M::At) { &[] } else { &['.'] });
                (end > i + 1).then_some(end)
            }
            M::ShellVariable => {
                if c != '$' {
                    return None;
                }
                let class = ['@', '#', '?', '*', '!', '$', '-'];
                for brace in [true, false] {
                    let start = if brace {
                        if self.at(i + 1) != Some('{') {
                            continue;
                        }
                        i + 2
                    } else {
                        i + 1
                    };
                    let end = self.word_run(start, &class);
                    if end > start {
                        return Some(if self.at(end) == Some('}') { end + 1 } else { end });
                    }
                }
                None
            }
            M::YamlKey => {
                if !self.line_start(i) {
                    return None;
                }
                let class = |c: char| is_word(c) || matches!(c, '.' | '-' | '"' | '\'' | ' ');
                let lookahead = |j: usize| self.at(j) == Some(':') && self.at(j + 1).is_none_or(|n| n.is_whitespace());
                let prefix = self.skip(i, |c| c == ' ' || c == '\t' || c == '-');
                // Greedy prefix, then the shortest key; give prefix characters back if nothing matches.
                let mut k = prefix;
                loop {
                    let mut j = k;
                    while self.at(j).is_some_and(class) {
                        j += 1;
                        if lookahead(j) {
                            return Some(j);
                        }
                    }
                    if k == i {
                        return None;
                    }
                    k -= 1;
                }
            }
            M::JsonKey => {
                let (end, closed) = self.quoted(i, '"', false)?;
                if !closed {
                    return None;
                }
                let k = self.skip(end, char::is_whitespace);
                (self.at(k) == Some(':')).then_some(end)
            }
            M::IniSection => {
                if !self.line_start(i) {
                    return None;
                }
                let j = self.skip(i, |c| c == ' ' || c == '\t');
                if self.at(j) != Some('[') {
                    return None;
                }
                let k = self.skip(j + 1, |c| c != ']' && c != '\n');
                (self.at(k) == Some(']')).then_some(k + 1)
            }
            M::IniKey => {
                if !self.line_start(i) {
                    return None;
                }
                let j = self.skip(i, |c| c == ' ' || c == '\t');
                let end = self.word_run(j, &['.', '-']);
                if end == j {
                    return None;
                }
                let k = self.skip(end, |c| c == ' ' || c == '\t');
                matches!(self.at(k), Some('=' | ':')).then_some(end)
            }
            M::CssColor => {
                if c != '#' {
                    return None;
                }
                let end = self.skip(i + 1, |c| c.is_ascii_hexdigit());
                let n = end - i - 1;
                ((3..=8).contains(&n) && !self.at(end).is_some_and(is_word)).then_some(end)
            }
            M::CssProperty => {
                let end = self.word_run(i, &['-']);
                if end == i {
                    return None;
                }
                let k = self.skip(end, char::is_whitespace);
                if self.at(k) != Some(':') {
                    return None;
                }
                // `[^{]*;`: a semicolon before the next `{`.
                let mut j = k + 1;
                while let Some(ch) = self.at(j) {
                    match ch {
                        ';' => return Some(end),
                        '{' => return None,
                        _ => j += 1,
                    }
                }
                None
            }
        }
    }

    fn boundary_after(&self, end: usize) -> bool {
        !self.at(end).is_some_and(is_word)
    }

    /// `\b(?:0[xX][0-9A-Fa-f_]+|0[bB][01_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)\b`
    fn number(&self, i: usize) -> Option<usize> {
        if !self.at(i)?.is_ascii_digit() || (i > 0 && is_word(self.c[i - 1])) {
            return None;
        }
        if self.at(i) == Some('0') {
            let end = match self.at(i + 1) {
                Some('x' | 'X') => self.skip(i + 2, |c| c.is_ascii_hexdigit() || c == '_'),
                Some('b' | 'B') => self.skip(i + 2, |c| matches!(c, '0' | '1' | '_')),
                _ => i + 2,
            };
            if end > i + 2 && self.boundary_after(end) {
                return Some(end);
            }
        }
        let digits = |j: usize| self.skip(j, |c| c.is_ascii_digit() || c == '_');
        let int = digits(i + 1);
        let fraction = (self.at(int) == Some('.') && self.at(int + 1).is_some_and(|c| c.is_ascii_digit())).then(|| digits(int + 2));
        let exponent = |j: usize| -> Option<usize> {
            if !matches!(self.at(j), Some('e' | 'E')) {
                return None;
            }
            let k = if matches!(self.at(j + 1), Some('+' | '-')) { j + 2 } else { j + 1 };
            let end = self.skip(k, |c| c.is_ascii_digit());
            (end > k).then_some(end)
        };
        for base in fraction.into_iter().chain([int]) {
            for end in exponent(base).into_iter().chain([base]) {
                if self.boundary_after(end) {
                    return Some(end);
                }
            }
        }
        None
    }

    /// `[@#]?[A-Za-z_][\w?]*`
    fn word(&self, i: usize) -> Option<usize> {
        let letter = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        let start = if matches!(self.at(i), Some('@' | '#')) && letter(self.at(i + 1)) {
            i + 1
        } else if letter(self.at(i)) {
            i
        } else {
            return None;
        };
        Some(self.word_run(start + 1, &['?']))
    }
}

/// Coloured ranges of `text` in `language`, in order and not overlapping.
pub fn tokens(language: &Language, text: &str) -> Vec<Token> {
    if text.encode_utf16().count() >= MAX_HIGHLIGHT {
        return vec![];
    }
    match language.family {
        Family::Markdown => return super::markup_tokens::tokens(false, text),
        Family::Html => return super::markup_tokens::tokens(true, text),
        _ => {}
    }
    let Some(syntax) = syntax(language) else { return vec![] };
    let chars: Vec<char> = text.chars().collect();
    // UTF-16 and byte offset of each character index (and of the end).
    let mut u16s = Vec::with_capacity(chars.len() + 1);
    let mut bytes = Vec::with_capacity(chars.len() + 1);
    let (mut u, mut b) = (0, 0);
    for ch in &chars {
        u16s.push(u);
        bytes.push(b);
        u += ch.len_utf16();
        b += ch.len_utf8();
    }
    u16s.push(u);
    bytes.push(b);
    let keywords: HashSet<&str> = language.keywords.split(' ').filter(|k| !k.is_empty()).collect();
    let s = Scanner { c: &chars };
    let groups: Vec<(&[M], TokenKind)> = if syntax.json {
        vec![(&syntax.extras, TokenKind::Key), (&syntax.comments, TokenKind::Comment), (&syntax.strings, TokenKind::String)]
    } else {
        vec![(&syntax.comments, TokenKind::Comment), (&syntax.strings, TokenKind::String), (&syntax.extras, TokenKind::Key)]
    };
    let mut out = vec![];
    let mut push = |from: usize, to: usize, kind| {
        out.push(Token { start: u16s[from], end: u16s[to], byte_start: bytes[from], byte_end: bytes[to], kind })
    };
    let mut i = 0;
    'scan: while i < chars.len() {
        for (ms, kind) in &groups {
            for m in ms.iter() {
                if let Some(end) = s.matches(*m, i) {
                    if end > i {
                        push(i, end, *kind);
                        i = end;
                        continue 'scan;
                    }
                }
            }
        }
        if let Some(end) = s.number(i) {
            push(i, end, TokenKind::Number);
            i = end;
            continue;
        }
        if let Some(end) = s.word(i) {
            let word: String = chars[i..end].iter().collect();
            if keywords.contains(word.as_str()) {
                push(i, end, TokenKind::Keyword);
            }
            i = end;
            continue;
        }
        i += 1;
    }
    out
}
