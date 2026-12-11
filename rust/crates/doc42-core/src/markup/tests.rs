use super::*;

fn md(text: &str) -> Session {
    Session::new(Kind::Markdown, text)
}

fn html(text: &str) -> Session {
    Session::new(Kind::Html, text)
}

fn at(s: &Session, needle: &str) -> usize {
    let text = s.text();
    let byte = text.find(needle).unwrap_or_else(|| panic!("{needle:?} not in {text:?}"));
    u16_len(&text[..byte])
}

fn replace(s: &mut Session, word: &str, with: &str) -> Change {
    let from = at(s, word);
    s.apply(&Command::Replace { from, to: from + u16_len(word), text: with.into() }).expect("replace")
}

const NOTE: &str = "# Title\n\nFirst paragraph with _emphasis_ and snake_case.\n\n* one\n* two\n\n<!-- note -->\n\nLast   line.\n\n[ref]: https://example.com\n";
const PAGE: &str = "<!DOCTYPE html>\n<html>\n<head><meta charset=\"utf-8\"><style>p.x { color: red; }</style></head>\n<body>\n  <p class=\"x\">Alpha <b>beta</b> gamma &amp; more.</p>\n  <ul>\n    <li>One</li>\n    <li>Two</li>\n  </ul>\n</body>\n</html>\n";

#[test]
fn markdown_renders_blocks() {
    let s = md(NOTE);
    let texts: Vec<&str> = s.blocks().iter().map(|b| b.text.as_str()).collect();
    assert_eq!(texts, ["Title", "First paragraph with emphasis and snake_case.", "\t•\tone", "\t•\ttwo", "Last   line."]);
    assert_eq!(s.blocks()[0].style, Style::Heading);
    assert!(s.blocks()[1].spans.iter().any(|sp| sp.kind == SpanKind::Emphasis));
}

#[test]
fn markdown_word_edit_changes_only_that_word() {
    let mut s = md(NOTE);
    let change = replace(&mut s, "First", "Opening");
    assert_eq!(s.source(), NOTE.replace("First", "Opening"));
    assert_eq!(change.text, "Opening");
    replace(&mut s, "two", "three");
    replace(&mut s, "Last", "Final");
    assert_eq!(s.source(), NOTE.replace("First", "Opening").replace("* two", "* three").replace("Last", "Final"));
}

#[test]
fn markdown_typing_escapes_only_what_needs_it() {
    let mut s = md("Text.\n");
    let end = at(&s, ".");
    s.apply(&Command::Replace { from: end, to: end, text: " a*b snake_case [x]".into() }).unwrap();
    assert_eq!(s.source(), "Text \\a\\*b snake_case \\[x\\].\n".replace("Text \\a", "Text a"));
    assert_eq!(s.text(), "Text a*b snake_case [x].");
}

#[test]
fn markdown_typing_at_end_of_bold_stays_bold() {
    let mut s = md("A **bold** word.\n");
    let end = at(&s, " word");
    s.apply(&Command::Replace { from: end, to: end, text: "er".into() }).unwrap();
    assert_eq!(s.source(), "A **bolder** word.\n");
}

#[test]
fn markdown_delete_keeps_neighbours() {
    let mut s = md("Keep *this* and that.\n");
    replace(&mut s, "this", "");
    assert_eq!(s.source(), "Keep  and that.\n");
}

#[test]
fn markdown_enter_splits_paragraph_and_list() {
    let mut s = md("Hello world.\n");
    let pos = at(&s, " world");
    s.apply(&Command::Replace { from: pos, to: pos + 1, text: "\n".into() }).unwrap();
    assert_eq!(s.source(), "Hello\n\nworld.\n");
    let mut l = md("- one\n- two\n");
    let pos = at(&l, "ne") + 2;
    let change = l.apply(&Command::Replace { from: pos, to: pos, text: "\n".into() }).unwrap();
    assert_eq!(l.blocks()[1].text, "\t•\t");
    let pos = change.caret;
    l.apply(&Command::Replace { from: pos, to: pos, text: "mid".into() }).unwrap();
    assert_eq!(l.source(), "- one\n- mid\n- two\n");
}

#[test]
fn markdown_enter_at_end_waits_for_text() {
    let mut s = md("# Title\n\nBody.\n");
    let end = at(&s, "Title") + 5;
    let change = s.apply(&Command::Replace { from: end, to: end, text: "\n".into() }).unwrap();
    assert_eq!(s.source(), "# Title\n\nBody.\n", "an empty paragraph is not written");
    assert_eq!(s.blocks().len(), 3);
    assert_eq!(change.caret, end + 1);
    s.apply(&Command::Replace { from: end + 1, to: end + 1, text: "New".into() }).unwrap();
    assert_eq!(s.source(), "# Title\n\nNew\n\nBody.\n");
}

#[test]
fn markdown_backspace_merges_paragraphs() {
    let mut s = md("One.\n\nTwo.\n");
    let pos = at(&s, "Two");
    s.apply(&Command::Replace { from: pos - 1, to: pos, text: String::new() }).unwrap();
    assert_eq!(s.source(), "One.Two.\n");
}

#[test]
fn markdown_toggle_bold() {
    let mut s = md("First paragraph here.\n");
    let from = at(&s, "paragraph");
    s.apply(&Command::Toggle { span: SpanKind::Strong, from, to: from + 9 }).unwrap();
    assert_eq!(s.source(), "First **paragraph** here.\n");
    s.apply(&Command::Toggle { span: SpanKind::Strong, from, to: from + 9 }).unwrap();
    assert_eq!(s.source(), "First paragraph here.\n");
}

#[test]
fn markdown_style_and_list() {
    let mut s = md("Intro.\n\nBody.\n");
    s.apply(&Command::Style { style: edit::ParagraphStyle::Heading, level: 2, from: 0, to: 0 }).unwrap();
    assert_eq!(s.source(), "## Intro.\n\nBody.\n");
    s.apply(&Command::Style { style: edit::ParagraphStyle::Paragraph, level: 0, from: 0, to: 0 }).unwrap();
    assert_eq!(s.source(), "Intro.\n\nBody.\n");
    let pos = at(&s, "Body");
    s.apply(&Command::List { ordered: false, from: pos, to: pos }).unwrap();
    assert_eq!(s.source(), "Intro.\n\n- Body.\n");
}

#[test]
fn html_renders_and_edits_in_place() {
    let mut s = html(PAGE);
    let texts: Vec<&str> = s.blocks().iter().map(|b| b.text.as_str()).collect();
    assert_eq!(texts, ["Alpha beta gamma & more.", "\t•\tOne", "\t•\tTwo"]);
    replace(&mut s, "gamma", "delta");
    replace(&mut s, "One", "Uno & <b>");
    assert_eq!(s.source(), PAGE.replace("gamma", "delta").replace(">One<", ">Uno &amp; &lt;b&gt;<"));
}

#[test]
fn html_enter_copies_tag() {
    let mut s = html("<p class=\"x\">Hello world</p>\n");
    let pos = at(&s, " world");
    s.apply(&Command::Replace { from: pos, to: pos + 1, text: "\n".into() }).unwrap();
    assert_eq!(s.source(), "<p class=\"x\">Hello</p>\n<p class=\"x\">world</p>\n");
}

#[test]
fn html_toggle_and_style() {
    let mut s = html("<p>Some words</p>\n");
    let from = at(&s, "words");
    s.apply(&Command::Toggle { span: SpanKind::Emphasis, from, to: from + 5 }).unwrap();
    assert_eq!(s.source(), "<p>Some <em>words</em></p>\n");
    s.apply(&Command::Style { style: edit::ParagraphStyle::Heading, level: 1, from: 0, to: 0 }).unwrap();
    assert_eq!(s.source(), "<h1>Some <em>words</em></h1>\n");
}

#[test]
fn source_edit_and_undo_restore_bytes() {
    let mut s = md(NOTE);
    let change = replace(&mut s, "First", "Opening");
    s.apply(&Command::Source { from: change.from, to: change.from + u16_len(&change.text), text: change.old.clone() }).unwrap();
    assert_eq!(s.source(), NOTE);
}

#[test]
fn replace_all_counts() {
    let mut s = md("a cat, a Cat\n\nCAT.\n");
    let change = s.apply(&Command::ReplaceAll { find: "cat".into(), with: "dog".into(), match_case: false }).unwrap();
    assert_eq!(change.count, Some(3));
    assert_eq!(s.source(), "a dog, a dog\n\ndog.\n");
}

#[test]
fn encodings_round_trip() {
    for bytes in [b"\xEF\xBB\xBF# A\n".to_vec(), "# Привет\n".as_bytes().to_vec()] {
        let (text, enc) = decode(&bytes);
        assert_eq!(encode(&text, enc), bytes);
    }
}

/// Every position of real-world files: typing, deleting, Enter and formatting never panic, and an edit that
/// succeeds leaves the text before its first changed character untouched.
#[test]
fn edits_everywhere_keep_the_rest() {
    let files = [
        (Kind::Markdown, NOTE),
        (Kind::Markdown, "> quoted *text*\n> more\n\n1. a\n2. b\n   - nested `code`\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n```\nfn x() {}\n```\n\nSetext\n======\n\n---\n\n![img](a.png) end\\\nbreak &amp; [link](http://x)\n"),
        (Kind::Html, PAGE),
        (Kind::Html, "<div>loose <i>text</i><p>para</p><blockquote>q</blockquote><ol start=\"3\"><li>x<li>y</ol><table><tr><td>c</td></tr></table><pre>a\nb</pre><hr>tail</div>"),
    ];
    for (kind, file) in files {
        let len = Session::new(kind, file).text().encode_utf16().count();
        for pos in 0..=len {
            let commands = [
                Command::Replace { from: pos, to: pos, text: "x".into() },
                Command::Replace { from: pos, to: pos, text: "\n".into() },
                Command::Replace { from: pos, to: (pos + 1).min(len), text: String::new() },
                Command::Replace { from: pos.saturating_sub(1), to: pos, text: String::new() },
                Command::Replace { from: pos, to: (pos + 7).min(len), text: "y\nz".into() },
                Command::Toggle { span: SpanKind::Strong, from: pos, to: (pos + 4).min(len) },
                Command::Style { style: edit::ParagraphStyle::Heading, level: 2, from: pos, to: pos },
                Command::List { ordered: true, from: pos, to: pos },
            ];
            for c in commands {
                let mut s = Session::new(kind, file);
                if let Ok(change) = s.apply(&c) {
                    let new = s.source().encode_utf16().collect::<Vec<_>>();
                    let old = file.encode_utf16().collect::<Vec<_>>();
                    assert_eq!(new[..change.from], old[..change.from], "{c:?} in {file:?}");
                    let blocks = s.blocks().len();
                    assert!(change.first + change.blocks.len() <= blocks, "{c:?} block diff out of range in {file:?}");
                    assert!(change.caret <= s.text().encode_utf16().count(), "{c:?} caret out of range");
                }
            }
        }
    }
}

#[test]
fn markdown_task_items_report_and_toggle_their_state_in_the_source() {
    let mut s = Session::new(Kind::Markdown, "# Plan\n\n- [ ] Buy milk\n- [x] Call Анна\n- plain\n");
    let tasks = s.tasks();
    assert_eq!(tasks.iter().map(|t| t.checked).collect::<Vec<_>>(), vec![false, true]);
    let text: Vec<u16> = s.text().encode_utf16().collect();
    assert_eq!(text[tasks[0].rendered], 0x2610);
    assert_eq!(text[tasks[1].rendered], 0x2611);
    s.set_task(0, None).unwrap();
    assert_eq!(s.source(), "# Plan\n\n- [x] Buy milk\n- [x] Call Анна\n- plain\n");
    s.set_task(1, Some(false)).unwrap();
    assert_eq!(s.source(), "# Plan\n\n- [x] Buy milk\n- [ ] Call Анна\n- plain\n");
    s.set_task(1, Some(false)).unwrap();
    assert_eq!(s.source(), "# Plan\n\n- [x] Buy milk\n- [ ] Call Анна\n- plain\n");
    assert!(s.set_task(2, None).is_err());
    assert!(Session::new(Kind::Html, "<ul><li>[ ] x</li></ul>").tasks().is_empty());
}
