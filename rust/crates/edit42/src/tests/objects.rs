use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{ImageBuffer, ImageFormat, Rgb};
use std::io::Cursor;

fn photo() -> Value {
    photo_with_red(10)
}

fn photo_with_red(red: u8) -> Value {
    let mut bytes = Cursor::new(Vec::new());
    ImageBuffer::from_pixel(60, 40, Rgb([red, 128, 200]))
        .write_to(&mut bytes, ImageFormat::Png)
        .unwrap();
    json!({
        "alt":"Antalya harbour", "mime":"image/png", "data":STANDARD.encode(bytes.into_inner()),
        "credit":"Example Photographer · CC BY 4.0", "source":"https://commons.wikimedia.org/wiki/File:Example.png"
    })
}

#[test]
fn pictures_and_tables_round_trip_in_a_docx_as_one_undo_step() {
    let mut d = sample_document();
    let before = snapshot(&d);
    let source = d.save("docx", false).unwrap();
    // Start from a reopened Word package so its existing parts also take the same-format save path.
    d = Session::open(&source, "docx").unwrap();
    let original = snapshot(&d);
    let anchor = ids(&d)[1];
    let picture = photo();
    let commands = json!([
        {"command":"insert_table", "after_id":anchor, "rows":[["Place","Season"],["Antalya","May\nJune"]]},
        {"command":"insert_image","after_id":anchor,"picture":picture}
    ]);
    let result = apply(&mut d, commands);
    let table = result[0]["id"].as_u64().unwrap();
    let id = result[1]["id"].as_u64().unwrap();
    let description = block(&d, 3);
    assert_eq!(description["runs"][1]["link"], picture["source"]);
    assert!(description["runs"][0]["text"].as_str().unwrap().contains("CC BY 4.0"));
    assert_eq!(block(&d, 2)["type"], "image");
    assert_eq!(block(&d, 4)["type"], "table");
    let cell = apply(&mut d, json!({"command":"read_table","id":table,"row":1,"col":1}));
    assert_eq!(cell["cells"][0][0]["paragraphs"][1]["text"], "June");
    let bytes = d.save("docx", false).unwrap();
    let mut reopened = Session::open(&bytes, "docx").unwrap();
    assert_eq!(block(&reopened, 2)["alt"], picture["alt"]);
    assert_eq!(block(&reopened, 3)["runs"][1]["link"], picture["source"]);
    assert_eq!(
        block(&reopened, 4)["rows"][1][1]["paragraphs"][1]["runs"][0]["text"],
        "June"
    );
    let reopened_id = block(&reopened, 2)["id"].as_u64().unwrap();
    let Session::Document(session) = &reopened else {
        unreachable!()
    };
    let (mime, bytes) = session.image(reopened_id).unwrap();
    assert_eq!(mime, "image/png");
    assert_eq!(STANDARD.encode(bytes), picture["data"].as_str().unwrap());
    apply(
        &mut reopened,
        json!({"command":"insert_image","after_id":reopened_id,"picture":photo()}),
    );
    assert!(Session::open(&reopened.save("docx", false).unwrap(), "docx").is_ok());
    assert!(d.undo());
    assert_eq!(snapshot(&d)["blocks"], original["blocks"]);
    assert_eq!(texts(&d), ["Report", "Hello brave world", "One", "Two"]);
    assert!(!d.can_undo());
    assert!(d.redo());
    assert_eq!(block(&d, 2)["id"], id);
    assert_eq!(before["blocks"].as_array().unwrap().len(), 4);
}

#[test]
fn reopened_word_picture_relationships_can_outlive_their_editor_ids() {
    let mut original = Session::blank("document").unwrap();
    let temporary = apply(
        &mut original,
        json!({"command":"insert_paragraphs","after_id":0,
        "paragraphs":vec![json!({"style":"normal","text":"Draft"});5]}),
    );
    apply(
        &mut original,
        json!({"command":"delete_paragraphs","ids":temporary["ids"]}),
    );
    apply(
        &mut original,
        json!({"command":"insert_image","after_id":0,"picture":photo()}),
    );
    let bytes = original.save("docx", false).unwrap();
    let mut reopened = Session::open(&bytes, "docx").unwrap();
    for red in [150, 200] {
        apply(
            &mut reopened,
            json!({"command":"insert_image","after_id":0,"picture":photo_with_red(red)}),
        );
    }
    let result = Session::open(&reopened.save("docx", false).unwrap(), "docx").unwrap();
    let Session::Document(doc) = &result else {
        unreachable!()
    };
    for (index, red) in [(0, 200), (2, 150), (4, 10)] {
        let id = block(&result, index)["id"].as_u64().unwrap();
        assert_eq!(
            STANDARD.encode(doc.image(id).unwrap().1),
            photo_with_red(red)["data"].as_str().unwrap()
        );
    }
}

#[test]
fn edit_existing_objects_and_refuse_invalid_picture_atomically() {
    let mut d = Session::blank("document").unwrap();
    let picture = photo();
    let table = apply(
        &mut d,
        json!({"command":"insert_table","after_id":0,"rows":[["A","B"],["C","D"]]}),
    )["id"]
        .as_u64()
        .unwrap();
    let id = apply(
        &mut d,
        json!({"command":"insert_image","after_id":table,"picture":picture}),
    )["id"]
        .as_u64()
        .unwrap();
    let before = snapshot(&d);
    apply(
        &mut d,
        json!([
            {"command":"resize_image","id":id,"width_px":120},
            {"command":"edit_table_structure","id":table,"axis":"row","operation":"insert","index":2},
            {"command":"merge_table_cells","id":table,"top":0,"left":0,"bottom":0,"right":1}
        ]),
    );
    assert_eq!(block(&d, 1)["width"], 120.);
    assert_eq!(block(&d, 1)["height"], 80.);
    assert_eq!(block(&d, 0)["rows"][0][0]["colSpan"], 2);
    assert_eq!(block(&d, 0)["rows"].as_array().unwrap().len(), 3);
    apply(&mut d, json!({"command":"split_table_cell","id":table,"row":0,"col":1}));
    assert_eq!(block(&d, 0)["rows"][0][0]["colSpan"], 1);
    assert!(d.undo() && d.undo());
    assert_eq!(snapshot(&d)["blocks"], before["blocks"]);
    let mut invalid = picture;
    invalid["data"] = "bG9yZW0=".into();
    let result = d.apply_value(json!([
        {"command":"remove_object","id":id},
        {"command":"insert_image","after_id":0,"picture":invalid}
    ]));
    assert!(result.is_err());
    assert_eq!(snapshot(&d)["blocks"], before["blocks"]);
    assert!(d
        .apply_value(json!({"command":"insert_table","after_id":0,"rows":[["A"],["A","B"]]}))
        .is_err());
}
