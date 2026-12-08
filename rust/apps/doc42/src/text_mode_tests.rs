//! Markdown/HTML and text files through the `App` surface both hosts use (regressions for the cross-platform
//! "edited as their own text" contract).
use super::*;
use crate::modes::{BODY, FORMATTED, GO_TO_LINE, HEADING_1, MARKUP, MARKUP_VIEW, SHIFT_RIGHT, TOGGLE_COMMENT};
use suite42_app::SourceKey;

fn open(name: &str, bytes: &[u8]) -> (Doc, tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    let mut doc = Doc::new();
    doc.open(&path).unwrap();
    (doc, dir, path)
}

/// Bytes a host would write for an in-place save (format chosen by the file's extension, as both hosts do).
fn save_in_place(doc: &mut Doc, path: &Path) -> Vec<u8> {
    let ext = path.extension().unwrap().to_str().unwrap().to_ascii_lowercase();
    let format = doc.save_formats().into_iter().find(|f| f.extensions.contains(&ext.as_str())).unwrap();
    let (revision, bundle) = doc.save_bundle_to(format.id, path, true).unwrap().unwrap();
    doc.saved_snapshot(revision);
    bundle.main
}

fn source(doc: &Doc) -> String {
    doc.markup().unwrap().session.source().to_owned()
}

fn rendered(doc: &Doc, needle: &str) -> usize {
    let text = doc.markup().unwrap().rendered_text();
    text_modes::len16(&text[..text.find(needle).unwrap()])
}

const NOTE: &str = "# Title\r\n\r\nFirst *word* here.\r\n\r\n- one\r\n- two\r\n";

#[test]
fn markdown_opens_as_markup_and_saves_byte_exact() {
    let bytes = [b"\xEF\xBB\xBF".as_slice(), NOTE.as_bytes()].concat();
    let (mut doc, _dir, path) = open("note.md", &bytes);
    assert!(doc.markup().is_some() && doc.document_body().is_none());
    let blocks = doc.markup_blocks().unwrap();
    assert_eq!(blocks[0].style, doc42_core::markup::Style::Heading);
    assert_eq!(blocks.len(), 4);
    assert!(!doc.dirty());
    assert_eq!(save_in_place(&mut doc, &path), bytes, "unedited Markdown is written back unchanged");
}

#[test]
fn formatted_typing_changes_only_the_source_there_and_undoes_as_one_step() {
    let (mut doc, _dir, path) = open("note.md", NOTE.as_bytes());
    let at = rendered(&doc, "here");
    for (i, c) in ["n", "o", "w", " "].iter().enumerate() {
        doc.markup_replace(at + i, at + i, c).unwrap();
    }
    assert_eq!(source(&doc), NOTE.replace("here", "now here"));
    assert!(doc.dirty());
    assert_eq!(save_in_place(&mut doc, &path), NOTE.replace("here", "now here").into_bytes());
    assert!(!doc.dirty());
    doc.action(4).unwrap();
    assert_eq!(source(&doc), NOTE, "typing coalesces into one Undo step");
    assert!(doc.dirty());
    doc.action(5).unwrap();
    assert_eq!(source(&doc), NOTE.replace("here", "now here"));
    assert!(!doc.dirty(), "Redo back to the saved text is clean");
}

#[test]
fn formatted_commands_edit_markup_and_undo() {
    let (mut doc, _dir, _path) = open("page.html", b"<p>Alpha beta gamma.</p>\n");
    let at = rendered(&doc, "beta");
    doc.set_rich_selection((at, at + 4));
    assert!(doc.command_state(300).enabled && doc.command_state(302).enabled);
    doc.action(300).unwrap();
    let bold = source(&doc);
    assert!(bold.contains(">beta</") && bold.len() > 26, "{bold}");
    assert!(doc.command_state(300).checked);
    doc.action(HEADING_1).unwrap();
    assert!(source(&doc).contains("<h1>"), "{}", source(&doc));
    doc.action(BODY).unwrap();
    assert!(!source(&doc).contains("<h1>"));
    doc.action(4).unwrap();
    doc.action(4).unwrap();
    doc.action(4).unwrap();
    assert_eq!(source(&doc), "<p>Alpha beta gamma.</p>\n");
    // Commands Markdown/HTML cannot express stay off.
    for id in [303, 304, 305, 309, 314, 335, 340, 370] {
        assert!(!doc.command_state(id).enabled, "command {id}");
    }
    // Underline exists only in HTML.
    let (md, _d, _p) = open("x.md", b"Text\n");
    assert!(!md.command_state(302).enabled);
}

#[test]
fn links_tables_and_replace_all_in_markdown() {
    let (mut doc, _dir, _path) = open("x.md", b"See the docs now.\n");
    let at = rendered(&doc, "docs");
    doc.set_rich_selection((at, at + 4));
    assert_eq!(doc.input_request(350).unwrap().title, "Insert Link");
    doc.input_action(350, &["https://example.com".into()]).unwrap();
    assert_eq!(source(&doc), "See the [docs](https://example.com) now.\n");
    doc.set_rich_selection((at + 1, at + 1));
    assert_eq!(doc.input_request(350).unwrap().title, "Edit Link");
    assert!(doc.command_state(351).enabled);
    doc.action(351).unwrap();
    assert_eq!(source(&doc), "See the docs now.\n");
    let search = suite42_core::text_search::Search::new("now", Default::default()).unwrap().unwrap();
    assert_eq!(doc.replace_all(&search, "today").unwrap(), 1);
    assert_eq!(source(&doc), "See the docs today.\n");
    doc.action(4).unwrap();
    assert_eq!(source(&doc), "See the docs now.\n");
    doc.input_action(313, &["2".into(), "2".into()]).unwrap();
    assert!(source(&doc).contains('|'), "{}", source(&doc));
}

#[test]
fn markup_view_edits_the_source_and_switches_back() {
    let (mut doc, _dir, path) = open("note.md", NOTE.as_bytes());
    assert_eq!(doc.view_switch().unwrap().1, 0);
    assert!(doc.source_editor().is_none());
    doc.action(MARKUP).unwrap();
    assert!(doc.command_state(MARKUP_VIEW).checked);
    assert_eq!(doc.source_editor().unwrap().language, "markdown");
    assert!(doc.markup_blocks().is_none());
    // The Markup view shows CRLF files with LF and writes CRLF back.
    let text = doc.text();
    assert_eq!(text, NOTE.replace("\r\n", "\n"));
    doc.edit(text.replace("# Title", "## Heading")).unwrap();
    assert_eq!(source(&doc), NOTE.replace("# Title", "## Heading"));
    assert!(!doc.command_state(300).enabled, "formatting is off while the markup is shown");
    doc.action(FORMATTED).unwrap();
    let blocks = doc.markup_blocks().unwrap();
    assert_eq!((blocks[0].level, blocks[0].text.as_str()), (2, "Heading"));
    doc.action(4).unwrap();
    assert_eq!(source(&doc), NOTE);
    doc.action(5).unwrap();
    assert_eq!(save_in_place(&mut doc, &path), NOTE.replace("# Title", "## Heading").into_bytes());
}

#[test]
fn text_files_keep_encoding_bom_and_crlf() {
    let bytes = b"\xEF\xBB\xBFone\r\ntwo\r\n".to_vec();
    let (mut doc, _dir, path) = open("notes.txt", &bytes);
    assert_eq!(doc.source_editor().unwrap().language, "text");
    assert_eq!(doc.text(), "one\ntwo\n");
    assert!(doc.status().contains("UTF-8 BOM") && doc.status().contains("CRLF"), "{}", doc.status());
    assert_eq!(save_in_place(&mut doc, &path), bytes);
    doc.edit("one\nthree\n".into()).unwrap();
    assert_eq!(save_in_place(&mut doc, &path), b"\xEF\xBB\xBFone\r\nthree\r\n".to_vec());
    doc.action(4).unwrap();
    assert_eq!(doc.text(), "one\ntwo\n");
    assert!(doc.dirty());
}

#[test]
fn source_files_get_language_keys_and_comments() {
    let (mut doc, _dir, path) = open("data.json", b"{\n  \"a\": 1\n}\n");
    assert_eq!(doc.source_editor().unwrap().language, "json");
    assert!(!doc.source_tokens(&doc.text()).is_empty());
    // Return after "{" deepens the indentation in the file's own unit.
    let after_brace = 1;
    let selection = doc.source_key(SourceKey::Newline, (after_brace, after_brace)).unwrap().unwrap();
    assert_eq!(doc.text(), "{\n  \n  \"a\": 1\n}\n");
    assert_eq!(selection, (4, 4));
    doc.action(4).unwrap();
    assert_eq!(doc.text(), "{\n  \"a\": 1\n}\n");
    assert_eq!(save_in_place(&mut doc, &path), b"{\n  \"a\": 1\n}\n".to_vec());

    let (mut py, _d, _p) = open("tool.py", b"x = 1\ny = 2\n");
    assert_eq!(py.source_editor().unwrap().language, "python");
    py.set_source_selection((0, 9));
    py.action(TOGGLE_COMMENT).unwrap();
    assert_eq!(py.text(), "# x = 1\n# y = 2\n");
    py.action(4).unwrap();
    py.set_source_selection((0, 9));
    py.action(SHIFT_RIGHT).unwrap();
    assert!(py.text().starts_with("    x = 1\n    y = 2"), "{:?}", py.text());
    assert_eq!(py.take_source_selection().map(|s| s.0 <= s.1), Some(true));
}

#[test]
fn go_to_line_and_status() {
    let (mut doc, _dir, _path) = open("a.log", b"one\ntwo\nthree\n");
    assert!(doc.input_request(GO_TO_LINE).is_some());
    doc.input_action(GO_TO_LINE, &["3".into()]).unwrap();
    assert_eq!(doc.take_source_selection(), Some((8, 8)));
    assert!(doc.status().starts_with("Line 3, Column 1"), "{}", doc.status());
    assert!(doc.input_action(GO_TO_LINE, &["9".into()]).is_err());
}

#[test]
fn windows_native_text_edits_map_to_exact_markup() {
    let (mut doc, _dir, _path) = open("note.md", NOTE.as_bytes());
    assert!(doc.native_text_edits());
    let rtf = doc.rich_text().unwrap();
    assert!(rtf.starts_with(b"{\\rtf1"));
    // The rich editor shows the rendered text: paragraphs end with CR.
    let shown: String = doc.markup().unwrap().rendered_text().replace('\n', "\r");
    let typed = shown.replace("First", "Fir st");
    let at = rendered(&doc, "st ") + 3;
    doc.edit_native_text(&typed.encode_utf16().collect::<Vec<_>>(), (at, at)).unwrap();
    assert_eq!(source(&doc), NOTE.replace("First", "Fir st"));
    assert!(doc.take_rich_reload());
    // Enter splits the paragraph through the markup command.
    let shown: String = doc.markup().unwrap().rendered_text().replace('\n', "\r");
    let split = shown.replacen("Fir st", "Fir\rst", 1);
    doc.edit_native_text(&split.encode_utf16().collect::<Vec<_>>(), (0, 0)).unwrap();
    assert!(source(&doc).contains("Fir\r\n\r\nst") || source(&doc).contains("Fir\n\nst"), "{:?}", source(&doc));
    // The text editor's projection is its text with CR line breaks.
    let (mut text, _d, _p) = open("a.txt", b"ab\ncd\n");
    let native: Vec<u16> = "ab\rcXd\r".encode_utf16().collect();
    text.edit_native_text(&native, (5, 5)).unwrap();
    assert_eq!(text.text(), "ab\ncXd\n");
}

#[test]
fn save_as_another_format_turns_the_file_into_a_document() {
    let (mut doc, dir, _path) = open("note.md", b"# Title\n\nBody *text*.\n");
    let target = dir.path().join("note.docx");
    let (revision, bundle) = doc.save_bundle_to("docx", &target, false).unwrap().unwrap();
    assert!(bundle.main.starts_with(b"PK"));
    assert!(doc.markup().is_some(), "nothing changes until the copy is published");
    doc.saved_snapshot(revision);
    assert!(doc.is_rich() && doc.document_body().is_some() || doc.is_rich());
    assert!(!doc.dirty());
    assert!(doc.visible_text().contains("Title"));
}

#[test]
fn routing_by_extension() {
    for (name, markup, text) in [
        ("a.md", true, false),
        ("a.markdown", true, false),
        ("a.htm", true, false),
        ("a.txt", false, true),
        ("a.log", false, true),
        ("a.rs", false, true),
        ("Makefile", false, true),
        ("a.rtf", false, false),
    ] {
        let bytes: &[u8] = if name.ends_with(".rtf") { b"{\\rtf1\\ansi hello}" } else { b"hello\n" };
        let (doc, _dir, _path) = open(name, bytes);
        assert_eq!(doc.markup().is_some(), markup, "{name}");
        assert_eq!(doc.source_editor().is_some(), text, "{name}");
    }
    // The open dialog offers text and source files.
    let doc = Doc::new();
    assert!(doc.open_formats().iter().any(|f| f.extensions.contains(&"py")));
}

#[test]
fn rich_documents_disable_text_commands() {
    let mut doc = Doc::new();
    for id in [MARKUP_VIEW, MARKUP, GO_TO_LINE, TOGGLE_COMMENT, modes::STRIKE] {
        assert!(!doc.command_state(id).enabled, "{id}");
        assert!(doc.action(id).is_err());
    }
    assert!(doc.view_switch().is_none() && doc.source_editor().is_none() && doc.markup_blocks().is_none());
}

#[test]
fn windows_typing_with_caret_reports_between_keys_is_one_undo_step() {
    let (mut doc, _dir, _path) = open("note.md", NOTE.as_bytes());
    let at = rendered(&doc, " here");
    for (i, c) in ["!", "?"].iter().enumerate() {
        // Rich Edit reports the new caret before the change notification.
        doc.set_rich_selection((at + i + 1, at + i + 1));
        let shown = doc.markup().unwrap().rendered_text();
        let b = text_modes::byte_at(&shown, at + i);
        let typed = format!("{}{}{}", &shown[..b], c, &shown[b..]).replace('\n', "\r");
        doc.edit_native_text(&typed.encode_utf16().collect::<Vec<_>>(), (at + i + 1, at + i + 1)).unwrap();
    }
    // Typing at the end of emphasis continues it (doc42-core markup semantics).
    assert_eq!(source(&doc), NOTE.replace("word* here", "word!?* here"));
    doc.action(4).unwrap();
    assert_eq!(source(&doc), NOTE);
}

// ----- Round 2: line endings, Markup view folding, files without extension, Ctrl+L, Pages/print/PDF, Windows
// tables and pictures ----------------------------------------------------------------------------------------

use crate::modes::{EXPORT_PDF, PAGES, SOURCE_VIEW};

/// In-place save the way both hosts pick the format (an empty extension stands for names without one).
fn save_matching(doc: &mut Doc, path: &Path) -> Vec<u8> {
    let format = doc.save_formats().into_iter().find(|f| win42::text_editor::extension_matches(f.extensions, path)).expect("a format for the name");
    let (revision, bundle) = doc.save_bundle_to(format.id, path, true).unwrap().unwrap();
    doc.saved_snapshot(revision);
    bundle.main
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[test]
fn mixed_and_lone_cr_line_breaks_show_as_lines_and_save_back_unchanged() {
    let raw = "one\r\ntwo\nthree\rfour";
    let (mut doc, _dir, path) = open("mixed.txt", raw.as_bytes());
    assert_eq!(doc.text(), "one\ntwo\nthree\nfour", "every break is one line in the editor");
    assert_eq!(save_matching(&mut doc, &path), raw.as_bytes(), "unedited, the file is written back as it was");
    // A Windows editor edit in line 3 (its projection has one CR per break).
    let typed = units("one\rtwo\rthrXee\rfour");
    doc.edit_native_text(&typed, (12, 12)).unwrap();
    assert_eq!(doc.text(), "one\ntwo\nthrXee\nfour");
    assert_eq!(save_matching(&mut doc, &path), b"one\r\ntwo\nthrXee\rfour".to_vec(), "the other breaks stay as they were");
    // Deleting the CRLF joins lines 1 and 2 (two units of the file, one of the editor).
    doc.edit("onetwo\nthrXee\nfour".into()).unwrap();
    assert_eq!(save_matching(&mut doc, &path), b"onetwo\nthrXee\rfour".to_vec());
    doc.action(4).unwrap();
    assert_eq!(save_matching(&mut doc, &path), b"one\r\ntwo\nthrXee\rfour".to_vec(), "Undo puts the CRLF back");
    // Go to Line counts editor lines.
    doc.input_action(GO_TO_LINE, &["4".into()]).unwrap();
    assert_eq!(doc.take_source_selection(), Some((15, 15)));
    assert!(doc.status().starts_with("Line 4, Column 1"), "{}", doc.status());

    // A classic Mac file: Return types its CR, the status says so.
    let (mut mac, _d, mac_path) = open("old.txt", b"a\rb\r");
    assert_eq!(mac.text(), "a\nb\n");
    assert!(mac.status().ends_with("CR"), "{}", mac.status());
    mac.source_key(SourceKey::Newline, (1, 1)).unwrap();
    assert_eq!(mac.text(), "a\n\nb\n");
    assert_eq!(save_matching(&mut mac, &mac_path), b"a\r\rb\r".to_vec());

    // The Markup view of a mixed Markdown file maps the same way.
    let source = "# T\r\n\nBody\rmore\n";
    let (mut md, _d2, md_path) = open("mixed.md", source.as_bytes());
    md.action(MARKUP).unwrap();
    assert_eq!(md.text(), "# T\n\nBody\nmore\n");
    md.edit("# T\n\nBody!\nmore\n".into()).unwrap();
    assert_eq!(save_matching(&mut md, &md_path), b"# T\r\n\nBody!\rmore\n".to_vec());
}

#[test]
fn markup_view_edits_are_one_undo_step_when_switching_back_or_saving() {
    let (mut doc, _dir, path) = open("note.md", b"# Title\n\nBody text.\n");
    doc.action(MARKUP).unwrap();
    // Three separate edits (not one typing run).
    doc.edit("# Title!\n\nBody text.\n".into()).unwrap();
    doc.source_key(SourceKey::Newline, (8, 8)).unwrap();
    let now = doc.text();
    doc.edit(now.replace("Body", "New body")).unwrap();
    // Undo inside the Markup view still goes step by step.
    doc.action(4).unwrap();
    assert!(doc.text().contains("Body text."));
    doc.action(5).unwrap();
    doc.action(FORMATTED).unwrap();
    assert!(source(&doc).contains("New body"));
    doc.action(4).unwrap();
    assert_eq!(source(&doc), "# Title\n\nBody text.\n", "switching back made the Markup view's edits one step");
    assert!(!doc.can_undo());
    doc.action(5).unwrap();
    assert!(source(&doc).contains("New body"));

    // Saving while the Markup view is shown folds what was edited so far.
    doc.action(MARKUP).unwrap();
    doc.edit(doc.text().replace("Title!", "Title?")).unwrap();
    doc.edit(doc.text().replace("New body", "Newer body")).unwrap();
    save_matching(&mut doc, &path);
    doc.edit(doc.text().replace("Newer", "Newest")).unwrap();
    doc.action(FORMATTED).unwrap();
    doc.action(4).unwrap();
    assert!(source(&doc).contains("Title?") && source(&doc).contains("Newer body"), "{}", source(&doc));
    doc.action(4).unwrap();
    assert!(source(&doc).contains("Title!") && source(&doc).contains("New body"), "the edits before saving are one step");
}

#[test]
fn files_without_an_extension_open_and_save_in_place() {
    for (name, language) in [("Makefile", "makefile"), ("Dockerfile", "dockerfile"), (".gitignore", "ini")] {
        let (mut doc, _dir, path) = open(name, b"all:\n\techo hi\n");
        assert_eq!(doc.source_editor().unwrap().language, language, "{name}");
        let own = doc.save_formats().into_iter().find(|f| f.id == "source").unwrap();
        assert_eq!(own.extensions, &[""], "{name}: the own format has no extension");
        assert!(win42::text_editor::extension_matches(own.extensions, &path));
        doc.edit("all:\n\techo bye\n".into()).unwrap();
        assert_eq!(save_matching(&mut doc, &path), b"all:\n\techo bye\n".to_vec(), "{name}");
        assert!(!doc.dirty());
    }
}

#[test]
fn ctrl_l_is_go_to_line_in_the_text_editor_only() {
    let (mut text, _d, _p) = open("a.txt", b"one\ntwo\n");
    assert_eq!(text.source_shortcut('L'), Some(GO_TO_LINE));
    assert_eq!(text.source_shortcut('B'), None);
    text.action(PAGES).unwrap();
    assert_eq!(text.source_shortcut('L'), None, "no editor in the Pages view");
    let (mut md, _d2, _p2) = open("a.md", b"Text\n");
    assert_eq!(md.source_shortcut('L'), None, "the formatted view keeps its own shortcuts");
    md.action(MARKUP).unwrap();
    assert_eq!(md.source_shortcut('L'), Some(GO_TO_LINE));
    assert_eq!(Doc::new().source_shortcut('L'), None);
}

fn page_texts(page: &suite42_app::PrintPage) -> Vec<(String, String)> {
    page.scene
        .items
        .iter()
        .filter_map(|i| match i {
            suite42_app::SceneItem::TextBox { text, font, .. } => Some((text.clone(), font.family.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn pages_view_print_and_pdf_of_text_and_source_files() {
    let body = (1..=150).map(|i| format!("Line number {i} of the notes.")).collect::<Vec<_>>().join("\n");
    let (mut doc, dir, _path) = open("notes.txt", body.as_bytes());
    assert_eq!(doc.view_switch().unwrap(), (vec![(PAGES, "Pages"), (SOURCE_VIEW, "Text")], 1));
    assert!(doc.page_view().is_none() && !doc.text_readonly());
    doc.action(PAGES).unwrap();
    assert_eq!(doc.view_switch().unwrap().1, 0);
    let view = doc.page_view().expect("pages");
    assert!(view.pages.len() >= 3, "150 lines take several pages: {}", view.pages.len());
    assert!(doc.text_readonly() && doc.command_state(PAGES).checked);
    assert!(!doc.command_state(GO_TO_LINE).enabled && !doc.command_state(SHIFT_RIGHT).enabled);
    let first = page_texts(&view.pages[0]);
    assert_eq!(first[0], ("Line".into(), "Noto Sans".into()), "text files are set in body type");
    assert!(doc.status().contains(&view.pages.len().to_string()), "{}", doc.status());
    // Printing prints these pages; Export as PDF writes them.
    match doc.print_job(315) {
        Some(suite42_app::PrintJob::Scenes(pages)) => assert_eq!(pages.len(), view.pages.len()),
        _ => panic!("text files print their pages"),
    }
    assert!(doc.enabled(EXPORT_PDF) && doc.command_state(EXPORT_PDF).enabled);
    let pdf = dir.path().join("notes.pdf");
    doc.file_action(EXPORT_PDF, &pdf).unwrap();
    let written = lopdf::Document::load(&pdf).unwrap();
    assert_eq!(written.get_pages().len(), view.pages.len());
    let words = written.extract_text(&[1]).unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.starts_with("Line number 1 of the notes. Line number 2"), "{words}");
    doc.file_action(EXPORT_PDF, &pdf).unwrap();
    // Edits show in the pages; the Text segment returns to the editor.
    doc.action(SOURCE_VIEW).unwrap();
    assert!(doc.page_view().is_none() && doc.source_editor().is_some());
    doc.edit(format!("Changed\n{body}")).unwrap();
    doc.action(316).unwrap();
    assert_eq!(page_texts(&doc.page_view().unwrap().pages[0])[0].0, "Changed", "Print layout preview shows the pages");

    // Source files are monospaced, without paragraph spacing; their switch says Code.
    let (mut code, dir2, _p) = open("tool.py", b"def f():\n\treturn 1\n");
    assert_eq!(code.view_switch().unwrap().0[1], (SOURCE_VIEW, "Code"));
    code.action(PAGES).unwrap();
    let pages = code.page_view().unwrap().pages;
    let texts = page_texts(&pages[0]);
    assert!(texts.iter().all(|(_, family)| family == "Courier New"), "{texts:?}");
    assert!(texts.iter().any(|(t, _)| t == "return"), "tabs become spaces: {texts:?}");
    let pdf = dir2.path().join("tool.pdf");
    code.file_action(EXPORT_PDF, &pdf).unwrap();
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF"));
    let written = lopdf::Document::load_mem(&bytes).unwrap();
    let words = written.extract_text(&[1]).unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains("def f(): return 1"), "{words}");

    // Rich documents keep their own print path and no PDF export.
    let rich = Doc::new();
    assert!(!rich.enabled(EXPORT_PDF) && rich.page_view().is_none());
}

fn png(dir: &Path, name: &str) {
    image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 30, 30, 255])).save(dir.join(name)).unwrap();
}

#[test]
fn markdown_pages_hold_headings_tables_and_pictures() {
    let dir = tempfile::tempdir().unwrap();
    png(dir.path(), "dot.png");
    let path = dir.path().join("doc.md");
    std::fs::write(&path, "# Report\n\nIntro **bold** text.\n\n| A | B |\n|---|---|\n| one | two |\n\n![dot](dot.png)\n").unwrap();
    let mut doc = Doc::new();
    doc.open(&path).unwrap();
    assert_eq!(doc.view_switch().unwrap().1, 0, "Formatted | Markup");
    doc.action(PAGES).unwrap();
    assert_eq!(doc.view_switch().unwrap().1, 2, "neither segment while the pages are shown");
    assert!(doc.markup_blocks().is_none() && doc.text_readonly());
    let pages = doc.page_view().unwrap().pages;
    let items = &pages[0].scene.items;
    let texts = page_texts(&pages[0]);
    assert!(texts.iter().any(|(t, _)| t == "Report"));
    assert!(texts.iter().any(|(t, _)| t == "one") && texts.iter().any(|(t, _)| t == "two"), "{texts:?}");
    assert!(items.iter().any(|i| matches!(i, suite42_app::SceneItem::ImageScaled { pixel_width: 4, .. })), "the picture is on the page");
    assert!(items.iter().filter(|i| matches!(i, suite42_app::SceneItem::Rect { .. })).count() >= 8, "cell borders");
    let heading = items.iter().find_map(|i| match i {
        suite42_app::SceneItem::TextBox { text, font, .. } if text == "Report" => Some(font.clone()),
        _ => None,
    });
    assert!(heading.as_ref().is_some_and(|f| f.bold && f.points > 14.0), "{heading:?}");
    let pdf = dir.path().join("doc.pdf");
    doc.file_action(EXPORT_PDF, &pdf).unwrap();
    let bytes = std::fs::read(&pdf).unwrap();
    let written = lopdf::Document::load_mem(&bytes).unwrap();
    assert!(written.objects.values().any(|o| o.as_stream().is_ok_and(|s| s.dict.get(b"Subtype").and_then(|v| v.as_name()).is_ok_and(|n| n == b"Image"))));
    assert!(written.extract_text(&[1]).unwrap().contains("Report"));
    // Formatted returns to editing.
    doc.action(FORMATTED).unwrap();
    assert!(doc.page_view().is_none() && doc.markup_blocks().is_some());
}

#[test]
fn windows_formatted_view_has_real_tables_and_pictures_with_mapped_positions() {
    let dir = tempfile::tempdir().unwrap();
    png(dir.path(), "dot.png");
    let path = dir.path().join("t.md");
    let source = "Intro\n\n| A | B |\n|---|---|\n| one | two |\n\nAfter ![dot](dot.png) end\n";
    std::fs::write(&path, source).unwrap();
    let mut doc = Doc::new();
    doc.native_selection = true;
    doc.open(&path).unwrap();
    let rtf = String::from_utf8(doc.rich_text().unwrap()).unwrap();
    assert!(rtf.contains("\\trowd") && rtf.matches("\\cell ").count() == 4 && rtf.contains("\\row"), "{rtf}");
    assert!(rtf.contains("\\pict\\pngblip\\picw4\\pich3"), "the picture is embedded");
    let projection = doc.markup().unwrap().projection();
    let shown = String::from_utf16(&projection.units).unwrap();
    assert_eq!(shown, "Intro\r\u{FFF9}\rA\u{7}B\u{7}\u{FFFB}\r\u{FFF9}\rone\u{7}two\u{7}\u{FFFB}\rAfter \u{FFFC} end");
    // The editor reports what it holds: as projected, nothing to reload.
    doc.native_text_loaded(&projection.units);
    assert!(!doc.take_rich_reload());
    // Typing in a cell edits that cell's markup.
    let typed = shown.replace("one\u{7}", "oneX\u{7}");
    let caret = shown[..shown.find("one").unwrap()].encode_utf16().count() + 4;
    doc.edit_native_text(&units(&typed), (caret, caret)).unwrap();
    assert!(source_of(&doc).contains("| oneX | two |"), "{}", source_of(&doc));
    // The caret comes back in the editor's units, after the typed X.
    assert_eq!(doc.take_requested_rich_selection(), Some((caret, caret)));
    doc.set_rich_selection((caret, caret));
    assert_eq!(doc.rich_selection_to_restore(), Some((caret, caret)));
    // Deleting a cell mark is refused and the editor is reloaded unchanged.
    let shown = String::from_utf16(&doc.markup().unwrap().projection().units).unwrap();
    let broken = shown.replacen("\u{7}", "", 1);
    assert!(doc.edit_native_text(&units(&broken), (0, 0)).is_err());
    assert!(doc.take_rich_reload());
    assert!(source_of(&doc).contains("| oneX | two |"));
    // Typing after the picture keeps it.
    let shown = String::from_utf16(&doc.markup().unwrap().projection().units).unwrap();
    doc.edit_native_text(&units(&shown.replace(" end", " the end")), (0, 0)).unwrap();
    assert!(source_of(&doc).contains("![dot](dot.png) the end"), "{}", source_of(&doc));

    doc.take_rich_reload();
    // An editor that ends with a paragraph mark of its own is accepted as is.
    let mut tail = doc.markup().unwrap().projection().units;
    tail.push(0x0D);
    doc.native_text_loaded(&tail);
    assert!(!doc.take_rich_reload());
    assert_eq!(doc.markup().unwrap().projection().units, tail);
    // An editor that holds tables differently gets one paragraph per cell, then picture stand-ins.
    doc.native_text_loaded(&units("something else"));
    assert!(doc.take_rich_reload());
    let rtf = String::from_utf8(doc.rich_text().unwrap()).unwrap();
    assert!(!rtf.contains("\\trowd"));
    let flat = String::from_utf16(&doc.markup().unwrap().projection().units).unwrap();
    assert!(flat.contains("A\rB\roneX\rtwo"), "{flat:?}");
    doc.native_text_loaded(&units("still different"));
    assert!(doc.take_rich_reload());
    assert!(String::from_utf16(&doc.markup().unwrap().projection().units).unwrap().contains('\u{25A3}'));
}

fn source_of(doc: &Doc) -> String {
    doc.markup().unwrap().session.source().to_owned()
}
