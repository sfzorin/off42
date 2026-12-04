mod common;

use serde_json::{json, Value};
use std::path::Path;

fn edit(dir: &Path, input: &str, output: &str, request: Value) -> Value {
    let stdout = common::success(dir, &["edit", input, output], Some(&request));
    serde_json::from_str(&stdout).unwrap()
}

#[test]
fn returned_paragraph_ids_address_the_saved_version_across_invocations() {
    for ext in ["docx", "odt", "doc42"] {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let file = |name: &str| format!("{name}.{ext}");
        common::success(dir, &["new", &file("blank")], None);
        common::success(
            dir,
            &["field", "set", &file("blank"), &file("original"), "0"],
            Some(&json!({"text":"Original clause"})),
        );
        let result = edit(
            dir,
            &file("original"),
            &file("inserted"),
            json!([
                {"command":"get_outline"},
                {"command":"insert_paragraphs","after_id":0,"paragraphs":[{"style":"normal","text":"Inserted clause"}]}
            ]),
        );
        let original = result[0]["paragraphs"][0]["id"].as_u64().unwrap();
        let inserted = result[1]["ids"][0].as_u64().unwrap();
        let result = edit(
            dir,
            &file("inserted"),
            &file("corrected"),
            json!([
                {"command":"read_range","ids":[original]},
                {"command":"replace_text","id":inserted,"replace":"Corrected clause"}
            ]),
        );
        assert_eq!(
            result[0]["paragraphs"][0]["text"], "Original clause",
            "{ext}"
        );
        assert_eq!(result[1]["replaced"], 1, "{ext}");
        assert_eq!(
            common::success(dir, &["text", &file("corrected")], None).trim_end(),
            "Corrected clause\nOriginal clause",
            "{ext}"
        );
    }
}

#[test]
fn picture_caption_table_and_cell_ids_address_the_saved_objects() {
    for ext in ["docx", "odt"] {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let file = |name: &str| format!("{name}.{ext}");
        common::success(dir, &["new", &file("blank")], None);
        let table = edit(
            dir,
            &file("blank"),
            &file("table"),
            json!({"command":"insert_table","after_id":0,"rows":[["First","Second"]]}),
        );
        let picture = json!({
            "mime":"image/png","alt":"Black pixel","credit":"Test","source":"https://example.org/pixel.png",
            "data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYGAAAAAEAAH2FzhVAAAAAElFTkSuQmCC"
        });
        let result = edit(
            dir,
            &file("table"),
            &file("picture"),
            json!([
                {"command":"read_table","id":table["id"]},
                {"command":"insert_image","after_id":0,"picture":picture}
            ]),
        );
        let table = &result[0];
        let cell = &table["cells"][0][1]["paragraphs"][0]["id"];
        let picture = &result[1];
        let verified = edit(
            dir,
            &file("picture"),
            &file("verified"),
            json!([
                {"command":"read_range","ids":[cell, picture["caption_id"]]},
                {"command":"resize_image","id":picture["id"],"width_px":2},
                {"command":"read_table","id":table["id"]}
            ]),
        );
        assert_eq!(verified[0]["paragraphs"][0]["text"], "Second", "{ext}");
        assert!(verified[0]["paragraphs"][1]["text"]
            .as_str()
            .unwrap()
            .contains("https://example.org/pixel.png"));
        assert_eq!(
            verified[2]["cells"][0][0]["paragraphs"][0]["text"], "First",
            "{ext}"
        );
    }
}

#[test]
fn address_of_a_paragraph_removed_later_in_a_batch_becomes_null() {
    for ext in ["docx", "odt"] {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let file = |name: &str| format!("{name}.{ext}");
        common::success(dir, &["new", &file("blank")], None);
        let added = edit(
            dir,
            &file("blank"),
            &file("two"),
            json!({
                "command":"insert_paragraphs","after_id":0,"paragraphs":[{"style":"normal","text":"Remove this"}]
            }),
        );
        let result = edit(
            dir,
            &file("two"),
            &file("one"),
            json!([
                {"command":"find","text":"Remove this","match_case":true},
                {"command":"delete_paragraphs","ids":[added["ids"][0]]}
            ]),
        );
        assert_eq!(result[0]["matches"][0]["id"], Value::Null, "{ext}");
        assert_eq!(result[1]["deleted"], 1, "{ext}");
    }
}
