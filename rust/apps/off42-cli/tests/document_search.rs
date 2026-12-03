mod common;

use doc42_core::rich::{Block, Format, RichDocument};
use serde_json::{json, Value};
use std::fs;

#[test]
fn search_style_and_replace_include_table_cells_after_saving() {
    let files = tempfile::tempdir().unwrap();
    let dir = files.path();
    // A body paragraph on either side of a table, with an adjacent cell that must stay intact.
    fs::write(dir.join("source.rtf"), br"{\rtf1\ansi Before TARGET\par\trowd\cellx2000\cellx4000\pard\intbl Cell TARGET\cell Other cell\cell\row\pard After TARGET\par}").unwrap();
    for (ext, format) in [("docx", Format::Docx), ("odt", Format::Odt)] {
        let input = format!("before.{ext}");
        let output = format!("after.{ext}");
        common::success(dir, &["convert", "source.rtf", &input], None);
        let requests = json!([
            {"command":"find","text":"TARGET"},
            {"command":"apply_text_style","find":"TARGET","bold":true},
            {"command":"replace_text","find":"TARGET","replace":"UPDATED"}
        ]);
        let result: Value = serde_json::from_str(&common::success(
            dir,
            &["edit", &input, &output],
            Some(&requests),
        ))
        .unwrap();
        assert_eq!(result[0]["matches"].as_array().unwrap().len(), 3, "{ext}");
        assert_eq!(result[1]["spans"], 3, "{ext}");
        assert_eq!(result[2]["replaced"], 3, "{ext}");

        let reopened = RichDocument::decode(&fs::read(dir.join(&output)).unwrap(), format).unwrap();
        let [Block::Paragraph(before), Block::Table(table), Block::Paragraph(after)] =
            reopened.state().blocks.as_slice()
        else {
            panic!("Expected two paragraphs and a table in the saved {ext}");
        };
        for (paragraph, prefix) in [
            (before, "Before "),
            (&table.rows[0][0].paragraphs[0], "Cell "),
            (after, "After "),
        ] {
            let text = doc42_core::rich::ops::text(paragraph);
            assert_eq!(text, format!("{prefix}UPDATED"));
            assert!(paragraph
                .runs
                .iter()
                .any(|r| r.text == "UPDATED" && r.style.bold));
        }
        assert_eq!(
            doc42_core::rich::ops::text(&table.rows[0][1].paragraphs[0]),
            "Other cell"
        );
    }
}
