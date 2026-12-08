//! Hyperlink field instruction parsing; other field types are not reduced to text.
use super::*;
pub(super) enum Parsed {
    Hyperlink(String),
    PageNumber,
    PageCount,
    /// DATE, TIME, TITLE, SUBJECT, AUTHOR and FILENAME, shown with their current value.
    Other(FieldKind),
}
pub(super) fn parse(bytes: &[u8]) -> Result<Parsed, Error> {
    let text = std::str::from_utf8(bytes).map_err(|e| Error::Invalid(e.to_string()))?;
    let upper = text.to_ascii_uppercase();
    if upper.contains("HYPERLINK") {
        return target(bytes).map(Parsed::Hyperlink);
    }
    let inst = upper
        .find("\\FLDINST")
        .ok_or_else(|| Error::Unsupported("RTF field instruction".into()))?;
    let instruction = instruction_text(&text[inst + 8..]);
    let word = instruction.split_whitespace().next().unwrap_or("").to_ascii_uppercase();
    match word.as_str() {
        // A number format switch (`PAGE \\* roman`) stays with the field (`extras::settle_page_fields`).
        "PAGE" | "NUMPAGES" => match super::extras::page_field_instruction(&instruction) {
            Some((count, Some(format))) => Ok(Parsed::Other(FieldKind::Custom(super::extras::page_instruction(count, Some(format))))),
            _ if word == "PAGE" => Ok(Parsed::PageNumber),
            _ => Ok(Parsed::PageCount),
        },
        "DATE" => Ok(Parsed::Other(FieldKind::Date)),
        "TIME" | "TITLE" | "SUBJECT" | "AUTHOR" | "FILENAME" => Ok(Parsed::Other(FieldKind::Custom(word))),
        _ => Err(Error::Unsupported("RTF non-page field".into())),
    }
}
/// The text of a field instruction group that starts after `\\fldinst`: control words and groups' braces are
/// left out, `\\\\`, `\\{` and `\\}` are the characters they escape. It ends where the instruction group ends.
fn instruction_text(rest: &str) -> String {
    let mut out = String::new();
    let mut depth = 0i32;
    let mut chars = rest.chars().peekable();
    // The control word `\fldinst` may be followed by its delimiting space.
    if chars.peek() == Some(&' ') {
        chars.next();
    }
    while let Some(c) = chars.next() {
        match c {
            '{' => depth += 1,
            '}' => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            '\\' => match chars.peek().copied() {
                Some(e @ ('\\' | '{' | '}')) => {
                    out.push(e);
                    chars.next();
                }
                Some(a) if a.is_ascii_alphabetic() => {
                    while chars.peek().is_some_and(char::is_ascii_alphabetic) {
                        chars.next();
                    }
                    if chars.peek() == Some(&'-') {
                        chars.next();
                    }
                    while chars.peek().is_some_and(char::is_ascii_digit) {
                        chars.next();
                    }
                    if chars.peek() == Some(&' ') {
                        chars.next();
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            },
            '\r' | '\n' => {}
            c => out.push(c),
        }
    }
    out.trim().to_owned()
}
pub(super) fn target(bytes: &[u8]) -> Result<String, Error> {
    let input = std::str::from_utf8(bytes).map_err(|e| Error::Invalid(e.to_string()))?;
    let upper = input.to_ascii_uppercase();
    let start = upper
        .find("HYPERLINK")
        .ok_or_else(|| Error::Unsupported("RTF non-hyperlink field".into()))?
        + "HYPERLINK".len();
    let tail = &input[start..];
    let first = tail
        .find('"')
        .ok_or_else(|| Error::Unsupported("RTF hyperlink target".into()))?;
    let prefix = tail[..first].trim();
    let internal = matches!(prefix, "\\l" | "\\\\l");
    if !prefix.is_empty() && !internal {
        return Err(Error::Unsupported("RTF hyperlink switches".into()));
    }
    let after = &tail[first + 1..];
    let end = after
        .find('"')
        .ok_or_else(|| Error::Invalid("unterminated RTF hyperlink".into()))?;
    let url = &after[..end];
    if url.is_empty()
        || !url.is_ascii()
        || url
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | '{' | '}'))
    {
        return Err(Error::Unsupported("RTF hyperlink target".into()));
    }
    Ok(if internal {
        format!("#{url}")
    } else {
        url.to_owned()
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn internal_hyperlink_switch_is_retained() {
        assert_eq!(
            target(br#"{\*\fldinst HYPERLINK \\l "Target"}"#).unwrap(),
            "#Target"
        );
    }
    #[test]
    fn hyperlink_field_survives_edit_projection() {
        let mut d = RichDocument::new();
        d.transact(|s| {
            let Block::Paragraph(p) = &mut s.blocks[0] else {
                panic!()
            };
            p.runs[0].text = "link".into();
            p.runs[0].link = Some("https://example.com/a".into());
            Ok(())
        })
        .unwrap();
        let rtf = d.rich_edit_projection().unwrap();
        let reopened = RichDocument::decode(&rtf, Format::Rtf).unwrap();
        let Block::Paragraph(p) = &reopened.state().blocks[0] else {
            panic!()
        };
        assert_eq!(p.runs[0].link.as_deref(), Some("https://example.com/a"));
        d.apply_rich_edit_projection(&rtf, (0, 0)).unwrap();
    }
}
