//! RTF list and override tables for decimal and bullet lists.
use super::*;
use std::collections::BTreeMap;
/// The list and override tables, with the number formats of `styles` (by list id) where given.
pub(super) fn tables_with(blocks: &[Block], styles: &BTreeMap<u64, ListStyle>) -> Result<String, Error> {
    let mut lists = BTreeMap::<u64, BTreeMap<u8, bool>>::new();
    let mut order = Vec::new();
    for p in blocks.iter().flat_map(|b| match b {
        Block::Paragraph(p) => vec![p],
        Block::Table(t) => t
            .rows
            .iter()
            .flat_map(|r| r.iter().flat_map(|c| c.paragraphs.iter()))
            .collect(),
        _ => vec![],
    }) {
        if let Some(l) = &p.style.list {
            if l.id == 0 || l.id > i32::MAX as u64 || l.level > 8 {
                return Err(Error::Invalid("invalid RTF list ID".into()));
            }
            if !lists.contains_key(&l.id) {
                order.push(l.id);
            }
            if lists
                .entry(l.id)
                .or_default()
                .insert(l.level, l.numbered)
                .is_some_and(|v| v != l.numbered)
            {
                return Err(Error::Unsupported("conflicting RTF list level".into()));
            }
        }
    }
    if lists.is_empty() {
        return Ok(String::new());
    }
    let mut table = String::from("{\\*\\listtable");
    let mut overrides = String::from("{\\*\\listoverridetable");
    // Lists that continue an earlier list of the same style name (OpenDocument nested and continued lists, Word
    // list instances of one abstract numbering) become overrides of its RTF list, so they count on together.
    let mut by_name: std::collections::HashMap<&str, (u64, [bool; 9])> = std::collections::HashMap::new();
    for id in order {
        let levels = &lists[&id];
        let style = styles.get(&id);
        let joined = style
            .filter(|s| !s.restart)
            .and_then(|s| s.name.as_deref())
            .and_then(|name| by_name.get(name))
            .filter(|(_, kinds)| levels.iter().all(|(l, n)| kinds[usize::from(*l)] == *n))
            .map(|(list, _)| *list);
        let list = match joined {
            Some(list) => list,
            None => {
                let fallback = levels.values().next().copied().unwrap_or(true);
                let mut kinds = [true; 9];
                table.push_str(&format!("{{\\list\\listtemplateid{id}"));
                for level in 0..9u8 {
                    let given = style.and_then(|s| s.levels.get(&level));
                    let (given, numbered) = match (levels.get(&level), given) {
                        // A level the list uses keeps its kind; a format of the other kind is not used.
                        (Some(&numbered), Some(g)) if (g.format != "bullet") == numbered => (Some(g), numbered),
                        (Some(&numbered), _) => (None, numbered),
                        (None, Some(g)) => (Some(g), g.format != "bullet"),
                        (None, None) => (None, fallback),
                    };
                    kinds[usize::from(level)] = numbered;
                    table.push_str(&level_group_text(level, given, numbered));
                }
                table.push_str(&format!("\\listid{id}}}"));
                if let Some(name) = style.and_then(|s| s.name.as_deref()) {
                    by_name.insert(name, (id, kinds));
                }
                id
            }
        };
        overrides.push_str(&format!(
            "{{\\listoverride\\listid{list}\\listoverridecount0\\ls{id}}}"
        ));
    }
    table.push('}');
    overrides.push('}');
    table.push_str(&overrides);
    Ok(table)
}
/// Extract one balanced RTF group, accounting for escaped braces.
pub(super) fn group_end(bytes: &[u8], start: usize) -> Result<usize, Error> {
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| Error::Invalid("list group".into()))?;
                if depth == 0 {
                    return Ok(i + 1);
                }
            }
            b'\\' if i + 1 < bytes.len() && matches!(bytes[i + 1], b'{' | b'}' | b'\\') => i += 1,
            _ => {}
        }
        i += 1
    }
    Err(Error::Invalid("unterminated list table".into()))
}
fn number(data: &[u8], key: &[u8]) -> Option<i64> {
    let i = data.windows(key.len()).position(|x| x == key)? + key.len();
    let mut end = i;
    if data.get(end) == Some(&b'-') {
        end += 1
    }
    while data.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1
    }
    std::str::from_utf8(&data[i..end]).ok()?.parse().ok()
}
fn groups<'a>(data: &'a [u8], prefix: &[u8]) -> Result<Vec<&'a [u8]>, Error> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + prefix.len() <= data.len() {
        if &data[i..i + prefix.len()] == prefix {
            let end = group_end(data, i)?;
            out.push(&data[i..end]);
            i = end
        } else {
            i += 1
        }
    }
    Ok(out)
}
pub(super) fn definitions(data: &[u8]) -> Result<BTreeMap<u64, Vec<bool>>, Error> {
    let mut out = BTreeMap::new();
    for list in groups(data, b"{\\list\\")? {
        let id = u64::try_from(
            number(list, b"\\listid").ok_or_else(|| Error::Invalid("RTF list id".into()))?,
        )
        .map_err(|_| Error::Invalid("RTF list id".into()))?;
        let mut levels = Vec::new();
        for level in groups(list, b"{\\listlevel\\")? {
            let n = number(level, b"\\levelnfc")
                .ok_or_else(|| Error::Invalid("RTF level format".into()))?;
            levels.push(n != 23)
        }
        if levels.is_empty() {
            return Err(Error::Invalid("RTF list levels".into()));
        }
        out.insert(id, levels);
    }
    Ok(out)
}
pub(super) fn overrides(data: &[u8]) -> Result<BTreeMap<u64, u64>, Error> {
    let mut out = BTreeMap::new();
    for item in groups(data, b"{\\listoverride\\")? {
        if number(item, b"\\listoverridecount").unwrap_or(0) != 0 {
            return Err(Error::Unsupported("RTF list overrides".into()));
        }
        let id = u64::try_from(
            number(item, b"\\listid").ok_or_else(|| Error::Invalid("RTF list id".into()))?,
        )
        .map_err(|_| Error::Invalid("RTF list id".into()))?;
        let ls = u64::try_from(
            number(item, b"\\ls").ok_or_else(|| Error::Invalid("RTF list index".into()))?,
        )
        .map_err(|_| Error::Invalid("RTF list index".into()))?;
        out.insert(ls, id);
    }
    Ok(out)
}

/// Word's name of an RTF `\levelnfc` number format.
fn format_name(nfc: i64) -> &'static str {
    match nfc {
        1 => "upperRoman",
        2 => "lowerRoman",
        3 => "upperLetter",
        4 => "lowerLetter",
        22 => "decimalZero",
        23 => "bullet",
        255 => "none",
        _ => "decimal",
    }
}
fn format_nfc(name: &str) -> u8 {
    match name {
        "upperRoman" => 1,
        "lowerRoman" => 2,
        "upperLetter" => 3,
        "lowerLetter" => 4,
        "decimalZero" => 22,
        "bullet" => 23,
        "none" => 255,
        _ => 0,
    }
}
/// The bytes of a `{\leveltext ...}` or `{\levelnumbers ...}` group: `\'hh` escapes, `\uN ?` characters and
/// plain characters, up to the closing `;`.
fn level_group(level: &[u8], name: &[u8]) -> Option<Vec<u32>> {
    let start = level.windows(name.len()).position(|w| w == name)? + name.len();
    let mut out = Vec::new();
    let mut i = start;
    // Skip control words that follow the destination name (\leveltemplateid12345).
    while level.get(i) == Some(&b'\\') && level.get(i + 1).is_some_and(u8::is_ascii_alphabetic) && level.get(i + 1) != Some(&b'u') {
        i += 1;
        while level.get(i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'-') {
            i += 1;
        }
        if level.get(i) == Some(&b' ') {
            i += 1;
        }
    }
    while let Some(&c) = level.get(i) {
        match c {
            b'}' | b';' => break,
            b' ' if out.is_empty() => i += 1,
            b'\\' if level.get(i + 1) == Some(&b'\'') => {
                let hex = std::str::from_utf8(level.get(i + 2..i + 4)?).ok()?;
                out.push(u32::from_str_radix(hex, 16).ok()?);
                i += 4;
            }
            b'\\' if level.get(i + 1) == Some(&b'u') => {
                let mut end = i + 2;
                if level.get(end) == Some(&b'-') {
                    end += 1;
                }
                while level.get(end).is_some_and(u8::is_ascii_digit) {
                    end += 1;
                }
                let n: i32 = std::str::from_utf8(&level[i + 2..end]).ok()?.parse().ok()?;
                out.push(u32::from(n as i16 as u16));
                i = end;
                if level.get(i) == Some(&b' ') {
                    i += 1;
                }
                // The fallback character.
                if level.get(i).is_some_and(|c| *c != b';' && *c != b'}') {
                    i += if level.get(i) == Some(&b'\\') { 4 } else { 1 };
                }
            }
            b'\\' => {
                i += 1;
                while level.get(i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'-') {
                    i += 1;
                }
                if level.get(i) == Some(&b' ') {
                    i += 1;
                }
            }
            _ => {
                out.push(u32::from(c));
                i += 1;
            }
        }
    }
    Some(out)
}
/// The number formats of the lists of an RTF list table, by list id: `\levelnfc`, `\levelstartat` and the marker
/// template of `\leveltext` with the level placeholders `\levelnumbers` points at.
pub(super) fn levels(data: &[u8]) -> Result<BTreeMap<u64, BTreeMap<u8, ListLevel>>, Error> {
    let mut out = BTreeMap::new();
    for list in groups(data, b"{\\list\\")? {
        let Some(id) = number(list, b"\\listid").and_then(|n| u64::try_from(n).ok()) else { continue };
        let mut levels = BTreeMap::new();
        for (index, level) in groups(list, b"{\\listlevel\\")?.into_iter().enumerate().take(9) {
            let format = format_name(number(level, b"\\levelnfc").unwrap_or(0));
            let start = number(level, b"\\levelstartat").and_then(|n| u32::try_from(n).ok()).unwrap_or(1);
            let text = level_group(level, b"{\\leveltext").unwrap_or_default();
            let positions: Vec<usize> = level_group(level, b"{\\levelnumbers").unwrap_or_default().into_iter().map(|p| p as usize).collect();
            // The first code is the length; placeholders are the level numbers (0-based) at the given positions.
            let body: Vec<u32> = text.iter().skip(1).copied().collect();
            let mut template = String::new();
            for (k, code) in body.iter().enumerate() {
                if positions.contains(&(k + 1)) && *code < 9 {
                    template.push_str(&format!("%{}", code + 1));
                } else if let Some(c) = char::from_u32(*code) {
                    template.push(c);
                }
            }
            if format == "bullet" && template.trim().is_empty() {
                template = "•".into();
            }
            levels.insert(index as u8, ListLevel { format: format.into(), text: template, start });
        }
        out.insert(id, levels);
    }
    Ok(out)
}
/// The `\listlevel` group of a list level format.
fn level_group_text(level: u8, given: Option<&ListLevel>, numbered: bool) -> String {
    let fallback;
    let l = match given {
        Some(l) => l,
        None => {
            fallback = if numbered {
                ListLevel { format: "decimal".into(), text: format!("%{}.", level + 1), start: 1 }
            } else {
                ListLevel { format: "bullet".into(), text: "•".into(), start: 1 }
            };
            &fallback
        }
    };
    let mut codes = String::new();
    let mut numbers = String::new();
    let mut count = 0usize;
    let mut chars = l.text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            if let Some(d) = chars.peek().and_then(|d| d.to_digit(10)).filter(|d| (1..=9).contains(d)) {
                chars.next();
                count += 1;
                codes.push_str(&format!("\\'{:02x}", d - 1));
                numbers.push_str(&format!("\\'{count:02x}"));
                continue;
            }
        }
        count += 1;
        match c {
            '\\' | '{' | '}' | ';' => codes.push_str(&format!("\\'{:02x}", c as u32)),
            c if c.is_ascii() && !c.is_ascii_control() => codes.push(c),
            c => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    codes.push_str(&format!("\\u{} ?", *unit as i16));
                }
            }
        }
    }
    format!(
        "{{\\listlevel\\levelnfc{}\\levelstartat{}{{\\leveltext\\'{count:02x}{codes};}}{{\\levelnumbers{numbers};}}}}",
        format_nfc(&l.format),
        l.start
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich::{pdf::flow_markers, Format, RichDocument};

    fn convert(s: &State, format: Format) -> State {
        let bytes = RichDocument::export_snapshot(s.clone(), format).unwrap();
        RichDocument::decode(&bytes, format).unwrap().snapshot()
    }
    fn level(format: &str, text: &str, start: u32) -> ListLevel {
        ListLevel { format: format.into(), text: text.into(), start }
    }
    /// Two top-level lists of one OpenDocument style (the second starts again), each with a nested list, and a
    /// bullet list.
    fn outline() -> State {
        let mut s = State::default();
        let Block::Paragraph(base) = s.blocks[0].clone() else { unreachable!() };
        let items: [(u64, u64, u8, bool); 8] =
            [(100, 5, 0, true), (101, 6, 1, true), (102, 6, 1, true), (103, 5, 0, true), (104, 7, 0, true), (105, 8, 1, true), (106, 9, 0, false), (107, 9, 0, false)];
        s.blocks = items
            .iter()
            .map(|&(id, list, level, numbered)| {
                let mut p = base.clone();
                p.id = id;
                p.runs[0].text = format!("Item {id}");
                p.style.list = Some(ListMarker { id: list, level, numbered });
                Block::Paragraph(p)
            })
            .collect();
        s.next_id = 1000;
        let mut levels = BTreeMap::new();
        levels.insert(0, level("upperRoman", "Part %1", 2));
        levels.insert(1, level("lowerLetter", "%1.%2)", 1));
        for (id, restart) in [(5, true), (6, false), (7, true), (8, false)] {
            s.layout.list_styles.insert(id, ListStyle { name: Some("Parts".into()), levels: levels.clone(), restart });
        }
        let mut bullets = BTreeMap::new();
        bullets.insert(0, level("bullet", "»", 1));
        s.layout.list_styles.insert(9, ListStyle { name: Some("Checks".into()), levels: bullets, restart: true });
        s
    }
    const MARKERS: [&str; 8] = ["Part II", "II.a)", "II.b)", "Part III", "Part II", "II.a)", "»", "»"];

    #[test]
    fn continued_lists_share_one_rtf_list() {
        let s = outline();
        assert_eq!(flow_markers(&s), MARKERS);
        let rtf = String::from_utf8(RichDocument::export_snapshot(s, Format::Rtf).unwrap()).unwrap();
        // The nested lists are overrides of their outer list; the restarted list and the bullets have their own.
        assert_eq!(rtf.matches("{\\list\\listtemplateid").count(), 3, "{rtf}");
        for part in ["\\listid5\\listoverridecount0\\ls6}", "\\listid7\\listoverridecount0\\ls8}", "\\levelnfc1\\levelstartat2{\\leveltext\\'06Part \\'00;}{\\levelnumbers\\'06;}"] {
            assert!(rtf.contains(part), "{part} in {rtf}");
        }
    }

    #[test]
    fn odt_list_formats_survive_rtf_and_back() {
        let odt = convert(&outline(), Format::Odt);
        assert_eq!(flow_markers(&odt), MARKERS);
        let rtf = convert(&odt, Format::Rtf);
        assert_eq!(flow_markers(&rtf), MARKERS);
        assert_eq!(rtf.layout.list_styles.values().next().unwrap().levels[&1], level("lowerLetter", "%1.%2)", 1));
        let back = convert(&rtf, Format::Odt);
        assert_eq!(flow_markers(&back), MARKERS);
        assert_eq!(flow_markers(&convert(&back, Format::Rtf)), MARKERS);
    }
}
