//! A deliberately small CSS reader for EPUB stylesheets: rules whose selectors are a type, a class or a
//! type with classes (`p`, `.note`, `p.note.first`, `*`). Combinators, pseudo-classes, attribute
//! selectors and at-rules are skipped; declarations are kept as raw `name: value` pairs.

/// One simple selector: an optional element name and the classes it requires.
#[derive(Debug, Clone, PartialEq)]
struct Selector {
    tag: Option<String>,
    classes: Vec<String>,
}

impl Selector {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty()
            || text.contains(|c: char| c.is_whitespace() || matches!(c, '>' | '+' | '~' | ':' | '[' | '#' | '(' | '|'))
        {
            return None;
        }
        let mut parts = text.split('.');
        let head = parts.next()?;
        let tag = match head {
            "" | "*" => None,
            tag if tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => {
                Some(tag.to_ascii_lowercase())
            }
            _ => return None,
        };
        let mut classes = Vec::new();
        for class in parts {
            if class.is_empty() || !class.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
                return None;
            }
            classes.push(class.to_owned());
        }
        Some(Self { tag, classes })
    }

    fn specificity(&self) -> usize {
        usize::from(self.tag.is_some()) + 10 * self.classes.len()
    }

    fn matches(&self, tag: &str, classes: &[&str]) -> bool {
        self.tag.as_deref().is_none_or(|t| t == tag)
            && self.classes.iter().all(|c| classes.contains(&c.as_str()))
    }
}

#[derive(Debug, Clone)]
struct Rule {
    selector: Selector,
    declarations: Vec<(String, String)>,
}

/// The simple rules of every stylesheet a content document links or embeds, in cascade order.
#[derive(Debug, Clone, Default)]
pub(super) struct Stylesheet {
    rules: Vec<Rule>,
}

const MAX_RULES: usize = 20_000;

/// Split `a: b; c: d` into lower-case property names and trimmed values; `!important` is dropped.
pub(super) fn declarations(text: &str) -> Vec<(String, String)> {
    text.split(';')
        .filter_map(|item| {
            let (name, value) = item.split_once(':')?;
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim();
            let value = value.strip_suffix("!important").unwrap_or(value).trim();
            (!name.is_empty() && !value.is_empty()).then(|| (name, value.to_owned()))
        })
        .collect()
}

fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        match rest[start + 2..].find("*/") {
            Some(end) => rest = &rest[start + 2 + end + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

impl Stylesheet {
    /// Append the rules of one stylesheet; unparseable rules are ignored rather than refused.
    pub(super) fn add(&mut self, text: &str) {
        let text = strip_comments(text);
        let bytes = text.as_bytes();
        let mut i = 0;
        let mut prelude_start = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'{' => {
                    // Find the matching close brace, counting nested blocks (@media and friends).
                    let mut depth = 1usize;
                    let mut j = i + 1;
                    while j < bytes.len() && depth > 0 {
                        match bytes[j] {
                            b'{' => depth += 1,
                            b'}' => depth -= 1,
                            _ => {}
                        }
                        j += 1;
                    }
                    let prelude = text[prelude_start..i].trim();
                    let body_end = if depth == 0 { j - 1 } else { j };
                    let body = &text[i + 1..body_end];
                    if !prelude.starts_with('@') && !body.contains('{') {
                        let declarations = declarations(body);
                        for selector in prelude.split(',').filter_map(Selector::parse) {
                            if self.rules.len() >= MAX_RULES {
                                return;
                            }
                            self.rules.push(Rule {
                                selector,
                                declarations: declarations.clone(),
                            });
                        }
                    }
                    i = j;
                    prelude_start = j;
                }
                b';' if text[prelude_start..i].trim_start().starts_with('@') => {
                    // A statement at-rule such as @import or @charset.
                    i += 1;
                    prelude_start = i;
                }
                _ => i += 1,
            }
        }
    }

    /// Declarations that apply to an element, lowest precedence first (inline style is applied after).
    pub(super) fn matching(&self, tag: &str, class: Option<&str>) -> Vec<(String, String)> {
        let classes: Vec<&str> = class.map(|c| c.split_whitespace().collect()).unwrap_or_default();
        let mut found: Vec<(usize, usize, &Rule)> = self
            .rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.selector.matches(tag, &classes))
            .map(|(order, rule)| (rule.selector.specificity(), order, rule))
            .collect();
        found.sort_by_key(|(specificity, order, _)| (*specificity, *order));
        found
            .into_iter()
            .flat_map(|(_, _, rule)| rule.declarations.iter().cloned())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_rules_cascade_by_specificity_and_skip_complex_selectors() {
        let mut sheet = Stylesheet::default();
        sheet.add(
            "/* c */ @charset \"utf-8\"; @media print { p { color: red } }\n\
             p.lead { font-weight: bold } p { font-weight: normal; text-align: center }\n\
             div p { font-style: italic } .x, h1 { text-decoration: underline !important }\n\
             @font-face { font-family: X; src: url(x.otf) }",
        );
        let p = sheet.matching("p", Some("lead other"));
        assert_eq!(
            p,
            vec![
                ("font-weight".to_owned(), "normal".to_owned()),
                ("text-align".to_owned(), "center".to_owned()),
                ("font-weight".to_owned(), "bold".to_owned()),
            ]
        );
        assert_eq!(sheet.matching("h1", None), vec![("text-decoration".into(), "underline".into())]);
        assert_eq!(sheet.matching("span", Some("x")).len(), 1);
        assert!(sheet.matching("em", None).is_empty());
    }
}
