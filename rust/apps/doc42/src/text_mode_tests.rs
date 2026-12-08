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
    // Documents have Pages and Continuous, no Text view.
    assert_eq!(doc.view_switch().unwrap().0, vec![(modes::VIEW_PAGES, "Pages"), (modes::VIEW_CONTINUOUS, "Continuous")]);
    assert!(!doc.command_state(modes::VIEW_TEXT).enabled && doc.action(modes::VIEW_TEXT).is_err());
    assert!(doc.source_editor().is_none() && doc.markup_blocks().is_none());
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

use crate::modes::{PAGES, VIEW_CONTINUOUS, VIEW_PAGES, VIEW_TEXT};

/// Save As PDF the way both hosts do it: the bytes are published, the window keeps its file and dirty state.
fn save_pdf(doc: &mut Doc, path: &Path) -> Vec<u8> {
    assert!(doc.save_formats().iter().any(|f| f.id == "pdf" && f.extensions == ["pdf"]), "Save As offers PDF");
    assert!(doc.save_writes_copy("pdf"));
    let (_, bundle) = doc.save_bundle_to("pdf", path, false).unwrap().unwrap();
    std::fs::write(path, &bundle.main).unwrap();
    bundle.main
}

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

/// The words of a page as laid out for printing, with the face each is drawn in (its family, and whether it is
/// monospaced). The Pages view draws exactly these: every word's glyph outlines as paths, no text left to the host.
fn page_texts(doc: &Doc, index: usize) -> Vec<(String, String, bool)> {
    let layout = doc.text_layout().unwrap();
    let view = doc.page_view().expect("pages");
    let scene = &view.pages[index].scene.items;
    assert!(!scene.iter().any(|i| matches!(i, suite42_app::SceneItem::TextBox { .. })), "text is drawn from its glyphs");
    let items = &layout.pages[index].items;
    let words: Vec<(String, String, bool)> = items
        .iter()
        .filter_map(|i| match i {
            crate::text_pages::Item::Text { text, glyphs, .. } if !text.trim().is_empty() => {
                let run = glyphs.as_ref().expect("shaped like the PDF");
                Some((text.trim_end().to_owned(), i.face_family().unwrap().to_owned(), run.face.mono))
            }
            _ => None,
        })
        .collect();
    // One path per line of text: as many paths as lines, each over its line.
    let mut lines: Vec<f64> = items
        .iter()
        .filter_map(|i| match i {
            crate::text_pages::Item::Text { y, text, .. } if !text.trim().is_empty() => Some(*y),
            _ => None,
        })
        .collect();
    lines.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let paths = scene.iter().filter(|i| matches!(i, suite42_app::SceneItem::VectorPath { fill: Some(_), .. })).count();
    assert!(paths >= lines.len() && !words.is_empty(), "{paths} paths for {} lines", lines.len());
    words
}

#[test]
fn pages_view_print_and_pdf_of_text_and_source_files() {
    let body = (1..=150).map(|i| format!("Line number {i} of the notes.")).collect::<Vec<_>>().join("\n");
    let (mut doc, dir, _path) = open("notes.txt", body.as_bytes());
    // Text files have only the Text view: no buttons, View > Pages and Continuous disabled.
    assert!(doc.view_switch().is_none());
    assert!(doc.command_state(VIEW_TEXT).enabled && doc.command_state(VIEW_TEXT).checked);
    assert!(!doc.command_state(VIEW_PAGES).enabled && !doc.command_state(VIEW_CONTINUOUS).enabled);
    assert!(doc.page_view().is_none() && !doc.text_readonly());
    // Print layout preview still lays the text out as printed pages.
    doc.action(316).unwrap();
    assert!(doc.view_switch().is_none() && !doc.command_state(VIEW_TEXT).checked);
    let view = doc.page_view().expect("pages");
    assert!(view.pages.len() >= 3, "150 lines take several pages: {}", view.pages.len());
    assert!(doc.text_readonly() && doc.command_state(PAGES).checked);
    assert!(!doc.command_state(GO_TO_LINE).enabled && !doc.command_state(SHIFT_RIGHT).enabled);
    let first = page_texts(&doc, 0);
    assert_eq!(first[0], ("Line".into(), "Noto Sans".into(), false), "text files are set in body type");
    assert!(doc.status().contains(&view.pages.len().to_string()), "{}", doc.status());
    // Printing prints these pages; Save As PDF writes them.
    // Windows prints the pages as scenes; Linux prints the same pages' PDF through CUPS.
    match doc.print_job(315) {
        Some(suite42_app::PrintJob::Scenes(pages)) if cfg!(windows) => assert_eq!(pages.len(), view.pages.len()),
        Some(suite42_app::PrintJob::ActualSizePdf(pdf)) if cfg!(not(windows)) => {
            assert_eq!(lopdf::Document::load_mem(&pdf).unwrap().get_pages().len(), view.pages.len())
        }
        _ => panic!("text files print their pages"),
    }
    assert!(doc.file_actions().iter().all(|a| !a.save), "no Export commands");
    let pdf = dir.path().join("notes.pdf");
    save_pdf(&mut doc, &pdf);
    let written = lopdf::Document::load(&pdf).unwrap();
    assert_eq!(written.get_pages().len(), view.pages.len());
    let words = written.extract_text(&[1]).unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.starts_with("Line number 1 of the notes. Line number 2"), "{words}");
    save_pdf(&mut doc, &pdf);
    // Edits show in the pages; View > Text returns to the editor.
    doc.action(VIEW_TEXT).unwrap();
    assert!(doc.page_view().is_none() && doc.source_editor().is_some());
    doc.edit(format!("Changed\n{body}")).unwrap();
    doc.action(316).unwrap();
    assert_eq!(page_texts(&doc, 0)[0].0, "Changed", "Print layout preview shows the pages");

    // Source files are monospaced, without paragraph spacing; they too have only the Text view.
    let (mut code, dir2, _p) = open("tool.py", b"def f():\n\treturn 1\n");
    assert!(code.view_switch().is_none());
    code.action(316).unwrap();
    let texts = page_texts(&code, 0);
    assert!(texts.iter().all(|(_, _, mono)| *mono), "set in a monospaced face: {texts:?}");
    assert!(texts.iter().any(|(t, _, _)| t == "return"), "tabs become spaces: {texts:?}");
    let pdf = dir2.path().join("tool.pdf");
    let bytes = save_pdf(&mut code, &pdf);
    assert!(bytes.starts_with(b"%PDF"));
    let written = lopdf::Document::load_mem(&bytes).unwrap();
    let words = written.extract_text(&[1]).unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains("def f(): return 1"), "{words}");

    // Formatted documents keep their own Pages view; Save As PDF writes their print layout (see pdf_tests.rs).
    let rich = Doc::new();
    assert!(rich.save_formats().iter().any(|f| f.id == "pdf") && rich.save_writes_copy("pdf") && rich.page_view().is_none());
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
    assert_eq!(doc.view_switch().unwrap().1, 0, "Continuous | Text");
    doc.action(316).unwrap();
    assert_eq!(doc.view_switch().unwrap().1, 2, "neither view while Print layout preview shows the pages");
    assert!(doc.markup_blocks().is_none() && doc.text_readonly());
    let pages = doc.page_view().unwrap().pages;
    let items = &pages[0].scene.items;
    let texts = page_texts(&doc, 0);
    assert!(texts.iter().any(|(t, _, _)| t == "Report"));
    assert!(texts.iter().any(|(t, _, _)| t == "one") && texts.iter().any(|(t, _, _)| t == "two"), "{texts:?}");
    assert!(items.iter().any(|i| matches!(i, suite42_app::SceneItem::ImageScaled { pixel_width: 4, .. })), "the picture is on the page");
    assert!(items.iter().filter(|i| matches!(i, suite42_app::SceneItem::Rect { .. })).count() >= 8, "cell borders");
    let layout = doc.text_layout().unwrap();
    let heading = layout.pages[0].items.iter().find_map(|i| match i {
        crate::text_pages::Item::Text { text, font, glyphs, .. } if text.trim_end() == "Report" => Some((*font, glyphs.clone())),
        _ => None,
    });
    let (font, run) = heading.expect("the heading");
    assert!(font.bold && font.size > 14.0, "{font:?}");
    let run = run.expect("shaped");
    assert!(run.face.bold || run.synthetic_bold, "drawn bold: {}", run.face.family);
    let pdf = dir.path().join("doc.pdf");
    let bytes = save_pdf(&mut doc, &pdf);
    let written = lopdf::Document::load_mem(&bytes).unwrap();
    assert!(written.objects.values().any(|o| o.as_stream().is_ok_and(|s| s.dict.get(b"Subtype").and_then(|v| v.as_name()).is_ok_and(|n| n == b"Image"))));
    assert!(written.extract_text(&[1]).unwrap().contains("Report"));
    // Continuous returns to editing.
    doc.action(VIEW_CONTINUOUS).unwrap();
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

/// Undo inside the Markup view below the point where it opened, then two separate edits: folding them used to
/// record a step against the source from before the Undo, and the second Undo corrupted the file.
#[test]
fn markup_view_undo_below_its_start_keeps_history_consistent() {
    let (mut doc, _dir, _path) = open("note.md", b"# Title\n\nBody text.\n");
    doc.action(MARKUP).unwrap();
    doc.edit("# Title!\n\nBody text.\n".into()).unwrap();
    doc.action(FORMATTED).unwrap();
    doc.action(MARKUP).unwrap();
    doc.action(4).unwrap();
    assert_eq!(doc.text(), "# Title\n\nBody text.\n");
    doc.edit("# Title\n\nBody text, longer.\n".into()).unwrap();
    doc.source_key(SourceKey::Newline, (7, 7)).unwrap();
    let edited = doc.text();
    doc.action(FORMATTED).unwrap();
    assert_eq!(source(&doc), edited);
    doc.action(4).unwrap();
    assert_eq!(source(&doc), "# Title\n\nBody text.\n");
    doc.action(4).unwrap();
    assert_eq!(source(&doc), "# Title\n\nBody text.\n", "nothing older to undo");
    doc.action(5).unwrap();
    assert_eq!(source(&doc), edited);
}

// ----- Views adapt to the format; no Export; Save As converts ---------------------------------------------------

/// The status-bar view buttons per format: documents Pages | Continuous, Markdown/HTML Continuous | Text, text
/// and source files none (Text only).
#[test]
fn view_buttons_follow_the_format() {
    let docx = {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.docx");
        let mut doc = Doc::new();
        let bytes = doc.doc.encode(Format::Docx).unwrap();
        std::fs::write(&path, bytes).unwrap();
        doc.open(&path).unwrap();
        assert!(doc.is_rich());
        doc.view_switch()
    };
    let titles = |switch: Option<(Vec<(u16, &'static str)>, usize)>| switch.map(|(views, selected)| (views.into_iter().map(|v| v.1).collect::<Vec<_>>(), selected));
    assert_eq!(titles(docx), Some((vec!["Pages", "Continuous"], 0)), "docx opens in Pages");
    assert_eq!(titles(Doc::new().view_switch()), Some((vec!["Pages", "Continuous"], 0)), "a new document");
    let (rtf, _d, _p) = open("a.rtf", b"{\\rtf1\\ansi hello}");
    assert_eq!(titles(rtf.view_switch()), Some((vec!["Pages", "Continuous"], 0)), "rtf has no Text view");
    let (md, _d, _p) = open("a.md", b"# Hi\n");
    assert_eq!(titles(md.view_switch()), Some((vec!["Continuous", "Text"], 0)), "md opens in Continuous");
    let (html, _d, _p) = open("a.html", b"<p>Hi</p>");
    assert_eq!(titles(html.view_switch()), Some((vec!["Continuous", "Text"], 0)), "html");
    for name in ["a.txt", "a.rs", "Makefile"] {
        let (doc, _d, _p) = open(name, b"x\n");
        assert!(doc.view_switch().is_none(), "{name}: only the Text view, no buttons");
        assert!(doc.source_editor().is_some() && doc.page_view().is_none(), "{name} opens straight in the text editor");
    }
    // EPUB is not a format this platform opens (doc42-core has no EPUB codec): it is refused, not shown.
    let (dir, mut doc) = (tempfile::tempdir().unwrap(), Doc::new());
    std::fs::write(dir.path().join("b.epub"), b"PK").unwrap();
    assert!(doc.open(&dir.path().join("b.epub")).is_err());
}

#[test]
fn view_menu_shortcuts_and_switching() {
    let doc = Doc::new();
    let specs = doc.command_specs();
    for (id, title, key) in [(VIEW_PAGES, "Pages", "Ctrl+1"), (VIEW_CONTINUOUS, "Continuous", "Ctrl+2"), (VIEW_TEXT, "Text", "Ctrl+3")] {
        let spec = specs.iter().find(|s| s.id == id).unwrap();
        assert_eq!((spec.title, spec.accelerator, spec.group), (title, Some(key), "View"));
        assert!(doc.view_actions().contains(&(id, title)), "View > {title}");
        assert_eq!(specs.iter().filter(|s| s.accelerator == Some(key)).count(), 1, "{key} belongs only to {title}");
    }
    assert!(!doc.view_actions().iter().any(|(_, t)| *t == "Markup View"), "the old toggle is gone from the menu");

    // Documents: Pages <-> Continuous, radio-checked, nothing converted.
    let mut doc = Doc::new();
    doc.edit("Hello".into()).unwrap();
    assert_eq!(doc.continuous_layout(), Some(false));
    assert!(doc.command_state(VIEW_PAGES).checked && !doc.command_state(VIEW_CONTINUOUS).checked);
    doc.action(VIEW_CONTINUOUS).unwrap();
    assert_eq!(doc.continuous_layout(), Some(true));
    assert_eq!(doc.view_switch().unwrap().1, 1);
    assert!(doc.command_state(VIEW_CONTINUOUS).checked && !doc.command_state(VIEW_PAGES).checked);
    assert!(doc.is_rich() && doc.visible_text().contains("Hello"));
    doc.set_continuous_layout(false);
    assert!(doc.command_state(VIEW_PAGES).checked, "the Windows Print Layout item keeps the view in step");

    // Markdown: Continuous <-> Text, edits flow both ways with one history.
    let (mut md, _d, _p) = open("note.md", b"# Title\n");
    assert_eq!(md.continuous_layout(), Some(true), "the formatted view is not paginated");
    md.action(VIEW_TEXT).unwrap();
    assert!(md.source_editor().is_some() && md.command_state(VIEW_TEXT).checked && md.continuous_layout().is_none());
    md.edit("# Title!\n".into()).unwrap();
    md.action(VIEW_CONTINUOUS).unwrap();
    assert!(md.markup_blocks().is_some() && md.command_state(VIEW_CONTINUOUS).checked);
    assert_eq!(source(&md), "# Title!\n");
    md.action(4).unwrap();
    assert_eq!(source(&md), "# Title\n");
    assert!(md.action(VIEW_PAGES).is_err() && !md.command_state(VIEW_PAGES).enabled);
}

#[test]
fn save_as_converts_and_the_window_follows_the_new_file() {
    // Text -> Markdown: the window now edits the Markdown file (Continuous | Text).
    let (mut doc, dir, _path) = open("notes.txt", b"Plain words\n");
    assert!(doc.file_actions().iter().all(|a| !a.save), "no Export commands");
    let ids: Vec<_> = doc.save_formats().iter().map(|f| f.id).collect();
    for id in ["doc42", "docx", "rtf", "odt", "html", "md", "txt", "source", "pdf"] {
        assert!(ids.contains(&id), "Save As offers {id}: {ids:?}");
    }
    let target = dir.path().join("notes.md");
    let (revision, bundle) = doc.save_bundle_to("md", &target, false).unwrap().unwrap();
    std::fs::write(&target, &bundle.main).unwrap();
    doc.saved_snapshot(revision);
    assert!(doc.markup().is_some_and(|m| m.kind() == doc42_core::markup::Kind::Markdown), "now a Markdown window");
    assert!(doc.view_switch().is_some() && !doc.dirty());
    assert!(source(&doc).contains("Plain words"));

    // Document -> HTML: the window edits the HTML file.
    let mut rich = Doc::new();
    rich.edit("Rich body".into()).unwrap();
    let html = dir.path().join("rich.html");
    let (revision, bundle) = rich.save_bundle_to("html", &html, false).unwrap().unwrap();
    rich.saved_snapshot(revision);
    assert!(rich.markup().is_some_and(|m| m.kind() == doc42_core::markup::Kind::Html), "now an HTML window");
    assert!(String::from_utf8(bundle.main).unwrap().contains("Rich body"));
    assert!(!rich.dirty());

    // Document -> docx stays a document.
    let mut word = Doc::new();
    word.edit("Word body".into()).unwrap();
    let (revision, _) = word.save_bundle_to("docx", &dir.path().join("w.docx"), false).unwrap().unwrap();
    word.saved_snapshot(revision);
    assert!(word.is_rich() && !word.dirty());
}

#[test]
fn save_as_pdf_keeps_the_window_on_its_file() {
    let (mut doc, dir, _path) = open("note.md", b"# Title\n\nBody.\n");
    doc.action(VIEW_TEXT).unwrap();
    doc.edit("# Title\n\nBody changed.\n".into()).unwrap();
    doc.action(VIEW_CONTINUOUS).unwrap();
    assert!(doc.dirty());
    let pdf = dir.path().join("note.pdf");
    let bytes = save_pdf(&mut doc, &pdf);
    assert!(bytes.starts_with(b"%PDF"));
    // A host does not mark the copy saved: the Markdown window and its unsaved change stay.
    assert!(doc.markup().is_some() && doc.dirty());
    assert_eq!(source(&doc), "# Title\n\nBody changed.\n");
}

#[test]
fn save_as_shows_what_the_format_drops() {
    let here = Path::new("/docs/note.md");
    let (md, _d, _p) = open("note.md", b"# Title\n");
    assert_eq!(md.save_format_note("source", Some(here)), None, "md -> md keeps everything");
    assert_eq!(md.save_format_note("md", Some(here)), None);
    assert_eq!(md.save_format_note("docx", Some(here)), None);
    assert_eq!(md.save_format_note("html", Some(here)), None);
    assert_eq!(md.save_format_note("txt", Some(here)).unwrap(), "Plain text keeps only the text; all formatting is dropped.");
    assert_eq!(
        md.save_format_note("pdf", Some(here)).unwrap(),
        "PDF can't be edited. This window stays with note.md; the PDF is saved alongside."
    );
    let (txt, _d, _p) = open("a.txt", b"x\n");
    for format in ["md", "html", "docx", "txt", "source"] {
        assert_eq!(txt.save_format_note(format, None), None, "txt -> {format}");
    }
    let (html, _d, _p) = open("a.html", b"<p>x</p>");
    assert!(html.save_format_note("md", None).unwrap().starts_with("Markdown keeps headings"));
    let rich = Doc::new();
    assert!(rich.save_format_note("md", None).unwrap().ends_with("page setup are not saved."));
    assert_eq!(rich.save_format_note("html", None).unwrap(), "HTML does not keep page setup, headers or footers.");
    assert_eq!(rich.save_format_note("odt", None), None);
}
