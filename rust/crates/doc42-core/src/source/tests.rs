use super::*;

fn lang(id: &str) -> &'static Language {
    let l = Language::named(id);
    assert_eq!(l.id, id, "unknown language {id}");
    l
}

/// Applies an edit (UTF-16 positions) to a text.
fn apply(text: &str, e: &Edit) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut out = String::from_utf16(&units[..e.from]).unwrap();
    out.push_str(&e.text);
    out.push_str(&String::from_utf16(&units[e.to..]).unwrap());
    out
}

fn kinds(l: &Language, text: &str) -> Vec<(String, TokenKind)> {
    tokens(l, text).into_iter().map(|t| (text[t.byte_start..t.byte_end].to_owned(), t.kind)).collect()
}

fn has(l: &Language, text: &str, piece: &str, kind: TokenKind) -> bool {
    kinds(l, text).iter().any(|(s, k)| s == piece && *k == kind)
}

// MARK: Languages

#[test]
fn languages_match_the_mac_table() {
    assert_eq!(Language::all().len(), 33);
    assert_eq!(Language::all()[0].id, "text");
    assert_eq!(Language::named("nope").id, "text");
    assert_eq!(lang("cpp").name, "C++");
    assert!(lang("cpp").is_keyword("#include") && lang("cpp").is_keyword("namespace") && !lang("c").is_keyword("namespace"));
    assert_eq!(lang("ini").line_comment(), Some(";"));
    assert_eq!(lang("toml").line_comment(), Some("#"));
    assert_eq!(lang("css").block_comment(), Some(("/*", "*/")));
    assert_eq!(lang("json").line_comment(), None);
    assert!(lang("python").opens_block().contains(&':') && !lang("ruby").opens_block().contains(&':'));
    let ids: std::collections::HashSet<_> = Language::all().iter().map(|l| l.id).collect();
    assert_eq!(ids.len(), 33);
}

#[test]
fn detection_by_name_then_shebang() {
    let d = |name: Option<&str>, text: &str| detect(name, text).id;
    assert_eq!(d(Some("main.RS"), ""), "rust");
    assert_eq!(d(Some("/src/App.tsx"), ""), "typescript");
    assert_eq!(d(Some("C:\\proj\\x.h"), ""), "c");
    assert_eq!(d(Some("Info.plist"), ""), "xml");
    assert_eq!(d(Some("README.md"), ""), "markdown");
    assert_eq!(d(Some("Makefile"), ""), "makefile");
    assert_eq!(d(Some("Dockerfile.dev"), ""), "dockerfile");
    assert_eq!(d(Some(".gitignore"), ""), "ini");
    assert_eq!(d(Some(".env.local"), ""), "ini");
    assert_eq!(d(Some(".bashrc"), ""), "shell");
    // ".editorconfig" has no extension for NSString either, and is not a listed name.
    assert_eq!(d(Some(".editorconfig"), ""), "text");
    assert_eq!(d(Some("script"), "#!/usr/bin/env python3\nprint()"), "python");
    assert_eq!(d(Some("notes.txt"), "#!/usr/bin/env node\n"), "javascript");
    assert_eq!(d(None, "#!/bin/bash\n"), "shell");
    assert_eq!(d(None, "plain words"), "text");
    assert!(language_for_file_name("x.json").is_some() && language_for_file_name("x.txt").is_none());
}

// MARK: Highlighting

#[test]
fn tokens_for_c_like_languages() {
    let rust = lang("rust");
    let text = "// note\nfn main() { let s = \"a\\\"b\"; let c = 'x'; let n = 0x1F + 1.5e3; } /* end";
    let k = kinds(rust, text);
    assert_eq!(k[0], ("// note".into(), TokenKind::Comment));
    assert!(k.contains(&("fn".into(), TokenKind::Keyword)));
    assert!(k.contains(&("\"a\\\"b\"".into(), TokenKind::String)));
    assert!(k.contains(&("'x'".into(), TokenKind::String)));
    assert!(k.contains(&("0x1F".into(), TokenKind::Number)));
    assert!(k.contains(&("1.5e3".into(), TokenKind::Number)));
    assert_eq!(k.last().unwrap(), &("/* end".into(), TokenKind::Comment));
    assert!(!k.iter().any(|(s, _)| s == "main"));
    // Lifetimes are not char literals; numbers need word boundaries.
    assert!(!has(rust, "fn f<'a>(x: &'a str)", "'a>(x: &'", TokenKind::String));
    assert!(!kinds(rust, "x1 abc2").iter().any(|(_, k)| *k == TokenKind::Number));
    assert!(has(rust, "v.1.5x", "1", TokenKind::Number));
    assert!(has(lang("c"), "  #include <a.h>\n", "  #include", TokenKind::Key));
    assert!(has(lang("swift"), "@objc func f()", "@objc", TokenKind::Key));
    assert!(has(lang("swift"), "let s = \"\"\"\nmulti\n\"\"\"", "\"\"\"\nmulti\n\"\"\"", TokenKind::String));
    assert!(has(lang("javascript"), "x = `a\nb`;", "`a\nb`", TokenKind::String));
}

#[test]
fn tokens_for_other_families() {
    let py = lang("python");
    assert!(has(py, "@app.route\ndef f(): # hi\n  return None", "@app.route", TokenKind::Key));
    assert!(has(py, "def f(): # hi", "# hi", TokenKind::Comment));
    assert!(has(py, "x = None", "None", TokenKind::Keyword));
    let yaml = lang("yaml");
    assert!(has(yaml, "- name: test\nkey:\n", "- name", TokenKind::Key));
    assert!(has(yaml, "- name: test\nkey:\n", "key", TokenKind::Key));
    assert!(!kinds(yaml, "url: http://x").iter().any(|(s, _)| s.contains("http")));
    let json = lang("json");
    let k = kinds(json, "{\"a\" : \"b\", \"n\": -1.5, \"t\": true}");
    assert_eq!(k[0], ("\"a\"".into(), TokenKind::Key));
    assert_eq!(k[1], ("\"b\"".into(), TokenKind::String));
    assert!(k.contains(&("1.5".into(), TokenKind::Number)) && k.contains(&("true".into(), TokenKind::Keyword)));
    let ini = lang("ini");
    assert!(has(ini, "[core]\n  name = x ; not a comment\n; comment", "[core]", TokenKind::Key));
    assert!(has(ini, "[core]\n  name = x\n; comment", "  name", TokenKind::Key));
    assert!(has(ini, "[core]\n  name = x\n; comment", "; comment", TokenKind::Comment));
    let css = lang("css");
    assert!(has(css, "a { color: #fff; }", "color", TokenKind::Key));
    assert!(has(css, "a { color: #fff; }", "#fff", TokenKind::Key));
    assert!(!has(css, "a:hover { x: y; }", "a", TokenKind::Key));
    assert!(has(lang("shell"), "echo ${HOME} $1", "${HOME}", TokenKind::Key));
    assert!(has(lang("sql"), "SELECT 1 -- c", "-- c", TokenKind::Comment));
    assert!(has(lang("lua"), "--[[ a\nb ]] x", "--[[ a\nb ]]", TokenKind::Comment));
    assert!(tokens(lang("text"), "if 1").is_empty());
    assert!(has(lang("markdown"), "# x", "# x", TokenKind::Keyword));
}

#[test]
fn token_offsets_are_utf16_and_bytes() {
    let text = "😀 // é";
    let t = tokens(lang("c"), text);
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].start, t[0].end), (3, 7));
    assert_eq!(&text[t[0].byte_start..t[0].byte_end], "// é");
    // Deterministic: same input, same tokens.
    assert_eq!(tokens(lang("c"), text), t);
}

// MARK: Editing

#[test]
fn newline_keeps_and_deepens_indentation() {
    let swift = lang("swift");
    let text = "    if x {}";
    let e = newline(text, [10, 10], swift, "    ");
    assert_eq!(apply(text, &e), "    if x {\n        \n    }");
    assert_eq!(e.selection, [19, 19]);
    let e = newline("  a", [3, 3], swift, "  ");
    assert_eq!((e.text.as_str(), e.selection), ("\n  ", [6, 6]));
    let py = lang("python");
    assert_eq!(apply("def f():", &newline("def f():", [8, 8], py, "    ")), "def f():\n    ");
    assert_eq!(apply("x = {", &newline("x = {", [5, 5], lang("ruby"), "  ")), "x = {\n  ");
    // A colon opens a block only in Python and YAML.
    assert_eq!(newline("a:", [2, 2], lang("ruby"), "  ").text, "\n");
    // Plain text: only the line break; CRLF files keep CRLF.
    assert_eq!(newline("  a", [3, 3], lang("text"), "\t").text, "\n");
    assert_eq!(newline("a\r\n  b", [6, 6], lang("c"), "  ").text, "\r\n  ");
    // A selection is replaced.
    let e = newline("ab", [0, 2], lang("c"), "\t");
    assert_eq!((e.from, e.to, e.text.as_str()), (0, 2, "\n"));
}

#[test]
fn shift_lines_and_tab() {
    let text = "a\n  b\n\nc\n";
    let e = shift_lines(text, [0, 8], true, "  ");
    assert_eq!(apply(text, &e), "  a\n    b\n\n  c\n");
    assert_eq!(e.selection, [0, 14]);
    let back = shift_lines(&apply(text, &e), e.selection, false, "  ");
    assert_eq!(apply(&apply(text, &e), &back), text);
    // Outdent removes a tab or up to one step (4 for tabs) of spaces.
    assert_eq!(apply("\tx\n      y", &shift_lines("\tx\n      y", [0, 9], false, "\t")), "x\n  y");
    // A selection ending at a line start does not take that line.
    let e = shift_lines("a\nb", [0, 2], true, "\t");
    assert_eq!(apply("a\nb", &e), "\ta\nb");
    // Tab: one step at the caret, lines when the selection spans them.
    let e = tab("ab", [1, 1], "    ");
    assert_eq!((apply("ab", &e), e.selection), ("a    b".into(), [5, 5]));
    assert_eq!(apply("a\nb", &tab("a\nb", [0, 3], "\t")), "\ta\n\tb");
    // CRLF text keeps CRLF.
    assert_eq!(apply("a\r\nb\r\n", &shift_lines("a\r\nb\r\n", [0, 4], true, " ")), " a\r\n b\r\n");
}

#[test]
fn toggle_comment_lines_and_blocks() {
    let py = lang("python");
    let text = "  a\n\n    b\n";
    let e = toggle_comment(text, [0, 10], py).unwrap();
    let commented = apply(text, &e);
    assert_eq!(commented, "  # a\n\n  #   b\n");
    assert_eq!(e.selection, [0, 14]);
    let back = toggle_comment(&commented, e.selection, py).unwrap();
    assert_eq!(apply(&commented, &back), text);
    assert_eq!(apply("x", &toggle_comment("x", [0, 0], lang("sql")).unwrap()), "-- x");
    assert_eq!(apply("x", &toggle_comment("x", [0, 0], lang("ini")).unwrap()), "; x");
    let html = lang("html");
    let e = toggle_comment("  <p>x</p>\n", [0, 0], html).unwrap();
    assert_eq!(apply("  <p>x</p>\n", &e), "<!--   <p>x</p> -->\n");
    let wrapped = apply("  <p>x</p>\n", &e);
    assert_eq!(apply(&wrapped, &toggle_comment(&wrapped, [0, 0], html).unwrap()), "  <p>x</p>\n");
    assert_eq!(apply("a{}", &toggle_comment("a{}", [0, 3], lang("css")).unwrap()), "/* a{} */");
    assert!(toggle_comment("{}", [0, 0], lang("json")).is_none());
    assert!(toggle_comment("x", [0, 0], lang("text")).is_none());
}

#[test]
fn indent_unit_from_the_file() {
    assert_eq!(indent_unit("a\n\tb\n\tc\n  d", lang("c")), "\t");
    assert_eq!(indent_unit("a\n    b\n        c", lang("c")), "    ");
    assert_eq!(indent_unit("a\n  b\n    c", lang("c")), "  ");
    assert_eq!(indent_unit("a\n   b", lang("c")), "   ");
    assert_eq!(indent_unit("a\n b", lang("c")), "  ");
    assert_eq!(indent_unit("a\nb", lang("go")), "\t");
    assert_eq!(indent_unit("a\nb", lang("rust")), "    ");
    assert_eq!(indent_unit("a\nb", lang("text")), "\t");
    assert_eq!(indent_unit("a\r\n  b\r\n", lang("c")), "  ");
}

// MARK: Files

fn round_trip(bytes: &[u8]) -> TextFile {
    let f = TextFile::open(bytes);
    assert_eq!(f.save(), bytes, "{:?}", f.meta);
    f
}

#[test]
fn files_round_trip_byte_exact() {
    let f = round_trip(b"\xEF\xBB\xBFline 1\r\nline 2\r\n");
    assert_eq!(f.text, "line 1\nline 2\n");
    assert_eq!(f.meta, FileMeta { encoding: Encoding::Utf8, bom: true, line_ending: LineEnding::Crlf });

    let cp1251 = b"\xcf\xf0\xe8\xe2\xe5\xf2\r\n\xec\xe8\xf0";
    let f = round_trip(cp1251);
    assert_eq!((f.text.as_str(), f.meta.encoding), ("Привет\nмир", Encoding::Windows1251));

    let latin = b"caf\xe9 \x98";
    assert_eq!(round_trip(latin).meta.encoding, Encoding::Latin1);

    let mixed = b"a\r\nb\nc\rd";
    let f = round_trip(mixed);
    assert_eq!((f.text.as_str(), f.meta.line_ending), ("a\r\nb\nc\rd", LineEnding::Lf));

    let mut le = vec![0xFF, 0xFE];
    le.extend("Hi ё\r\n".encode_utf16().flat_map(|u| u.to_le_bytes()));
    let f = round_trip(&le);
    assert_eq!((f.text.as_str(), f.meta.encoding, f.meta.bom), ("Hi ё\n", Encoding::Utf16Le, true));

    let be: Vec<u8> = "plain ascii text".encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
    let f = round_trip(&be);
    assert_eq!((f.text.as_str(), f.meta.encoding, f.meta.bom), ("plain ascii text", Encoding::Utf16Be, false));

    let nobom_le: Vec<u8> = "abcd".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    assert_eq!(round_trip(&nobom_le).meta.encoding, Encoding::Utf16Le);

    assert_eq!(round_trip(b"").meta, FileMeta::default());
    round_trip("ünïcode\n".as_bytes());
}

#[test]
fn edited_files_keep_their_form() {
    let f = TextFile::open(b"a\r\nb");
    assert_eq!(save("a\nb\nc", &f.meta), b"a\r\nb\r\nc");
    // Pasted CRLF is not doubled.
    assert_eq!(save("a\r\nb", &f.meta), b"a\r\nb");
    // Characters Windows-1251 cannot hold switch the file to UTF-8.
    let f = TextFile::open(b"\xcf\xf0\xe8");
    assert_eq!(save("При 😀", &f.meta), "При 😀".as_bytes());
    assert_eq!(save("Прив", &f.meta), b"\xcf\xf0\xe8\xe2");
    // Raw reading keeps line breaks for markup.
    let raw = TextFile::open_raw(b"# a\r\n");
    assert_eq!((raw.text.as_str(), raw.meta.line_ending), ("# a\r\n", LineEnding::Lf));
    let json = serde_json::to_value(TextFile::open(b"\xEF\xBB\xBFx\r\n")).unwrap();
    assert_eq!(json, serde_json::json!({"text": "x\n", "encoding": "utf-8", "bom": true, "lineEnding": "crlf"}));
    let meta: FileMeta = serde_json::from_str(r#"{"encoding":"windows-1251"}"#).unwrap();
    assert_eq!(meta, FileMeta { encoding: Encoding::Windows1251, bom: false, line_ending: LineEnding::Lf });
}

#[test]
fn markup_source_is_coloured() {
    let md = Language::named("markdown");
    let text = "# Title\n\n* item with **bold** and `code` [x](https://e.com)\n> quote\n<!-- c -->\n";
    let kinds: Vec<(String, TokenKind)> = tokens(md, text).iter().map(|t| (text.encode_utf16().collect::<Vec<u16>>()[t.start..t.end].iter().map(|&u| char::from_u32(u as u32).unwrap()).collect(), t.kind)).collect();
    assert!(kinds.contains(&("# Title".into(), TokenKind::Keyword)), "{kinds:?}");
    assert!(kinds.contains(&("*".into(), TokenKind::Key)));
    assert!(kinds.contains(&("**".into(), TokenKind::Comment)));
    assert!(kinds.contains(&("`code`".into(), TokenKind::String)));
    assert!(kinds.contains(&("https://e.com".into(), TokenKind::String)));
    assert!(kinds.contains(&("<!-- c -->".into(), TokenKind::Comment)));
    let html = Language::named("html");
    let page = "<p class=\"x\">A &amp; B<!-- n --></p>";
    let kinds: Vec<(&str, TokenKind)> = tokens(html, page).iter().map(|t| (&page[t.byte_start..t.byte_end], t.kind)).collect();
    assert_eq!(kinds, [("p", TokenKind::Keyword), ("class", TokenKind::Key), ("\"x\"", TokenKind::String), ("&amp;", TokenKind::Number), ("<!-- n -->", TokenKind::Comment), ("p", TokenKind::Keyword)]);
}

/// A byte order mark followed by bytes invalid in its encoding saved replacement characters (EF BB BF FF became
/// EF BB BF EF BF BD); such files now keep their bytes.
#[test]
fn invalid_bytes_after_a_mark_survive_unedited() {
    round_trip(b"\xEF\xBB\xBF\xFF");
    round_trip(b"\xEF\xBB\xBFok \xC3(\n");
    round_trip(b"\xFF\xFEA\x00B");
    round_trip(b"\xFE\xFF\x00A\x00");
}
