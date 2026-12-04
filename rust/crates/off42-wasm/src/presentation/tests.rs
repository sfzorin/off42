use super::*;
use serde_json::Value;

const SAMPLE: &[u8] = include_bytes!("../../../../../web/test/fixtures/sample.pptx");
const PICTURE: &[u8] = include_bytes!("../../../../../web/test/fixtures/slide-picture.pptx");

fn apply(d: &mut Deck, request: Value) -> Value {
    serde_json::from_str(&d.apply(&request.to_string(), &[]).unwrap()).unwrap()
}

fn slide(d: &Deck, index: usize) -> Value {
    render::slide(d, index, r#"{"objects":true}"#).unwrap()
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn a_new_deck_can_start_in_a_built_in_theme_with_nothing_to_undo() {
    let d = Deck::blank_themed("Midnight").unwrap();
    assert!(!d.is_dirty() && !d.can_undo());
    assert_eq!(d.state()["theme"], "Midnight");
    assert!(slide(&d, 0)["svg"].as_str().unwrap().contains("fill=\"#141b2d\""));
    let saved = d.save("pptx").unwrap();
    // The saved file keeps the theme's colours.
    assert!(slide(&Deck::open(&saved, "pptx").unwrap(), 0)["svg"].as_str().unwrap().contains("fill=\"#141b2d\""));
    assert!(Deck::blank_themed("").unwrap().state()["theme"].is_null());
    assert!(Deck::blank_themed("Nonexistent").is_err());
}

#[test]
fn a_new_deck_takes_layouts_objects_formatting_and_round_trips_through_pptx_and_odp() {
    let mut d = Deck::blank();
    assert!(!d.is_dirty() && !d.can_undo());
    apply(&mut d, json!({"command":"add_slide","layout":"title-content","title":"Plan","body":"One\nTwo","notes":"Say hello"}));
    assert_eq!(d.deck.slides().len(), 2);
    let state = d.state();
    assert_eq!(state["slides"][1]["title"], "Plan");
    assert_eq!(state["slides"][1]["body"], "One\nTwo");
    assert_eq!(state["slides"][1]["notes"], "Say hello");
    let shown = slide(&d, 1);
    let svg = shown["svg"].as_str().unwrap();
    assert!(svg.starts_with("<svg") && svg.contains(">Plan</span>") && svg.matches("role=\"heading\"").count() == 1 && svg.contains("class=\"sb\""), "{svg}");
    let objects = shown["objects"].as_array().unwrap();
    assert_eq!(objects.len(), 2);
    let body = objects[1]["id"].as_u64().unwrap();
    assert_eq!(objects[1]["paragraphs"][0]["bullet"], true);

    // One request, one Undo step: shape, text with mixed formatting, geometry and stacking.
    let result = apply(&mut d, json!([
        {"command":"insert","slide":1,"kind":"shape","preset":"star5","x":500,"y":40,"width":80,"height":80},
        {"command":"set_text","slide":1,"object":body,"paragraphs":[
            {"align":"center","runs":[{"text":"Bold ","bold":true},{"text":"red","color":"#cc0000","points":30}]},
            {"bullet":true,"runs":[{"text":"Next"}]}]},
        {"command":"update","slide":1,"objects":[{"id":body,"x":40,"rotation":15}]},
    ]));
    let star = result["result"][0]["object"].as_u64().unwrap();
    assert_eq!(result["status"]["canUndo"], true);
    let o = d.deck.slides()[1].objects.iter().find(|o| o.id == body).unwrap();
    assert_eq!(o.text, "Bold red\nNext");
    assert!(o.paragraphs[0].runs[0].style.bold && o.paragraphs[0].runs[1].style.color == [0xcc, 0, 0]);
    assert_eq!(o.rotation_degrees, 15.0);
    apply(&mut d, json!({"command":"arrange","slide":1,"objects":[star],"to":"back"}));
    assert_eq!(d.deck.slides()[1].objects[0].id, star);
    apply(&mut d, json!({"command":"format","slide":1,"objects":[body],"italic":true,"align":"right"}));
    assert!(d.deck.slides()[1].objects.iter().find(|o| o.id == body).unwrap().paragraphs.iter().all(|p| p.align == ppt42_core::TextAlign::Right && p.runs.iter().all(|r| r.style.italic)));

    // Undo walks back each request; Redo restores them; a failing request changes nothing.
    assert!(d.undo() && d.undo());
    assert_eq!(d.deck.slides()[1].objects[0].id, body - 1, "arrange is undone");
    assert!(d.undo());
    assert_eq!(d.deck.slides()[1].objects.len(), 2, "the batch is one step");
    assert!(d.redo() && d.redo() && d.redo());
    assert!(!d.redo());
    assert_eq!(d.deck.slides()[1].objects.len(), 3);
    let before = d.deck.slides().to_vec();
    assert!(d.apply(&json!([{"command":"delete_objects","slide":1,"objects":[star]},{"command":"nope","slide":1}]).to_string(), &[]).is_err());
    assert_eq!(d.deck.slides(), before.as_slice());

    // Pictures travel beside the request and are drawn by key.
    let bytes = png(40, 20);
    let r: Value = serde_json::from_str(&d.apply(&json!({"command":"insert","slide":1,"kind":"picture","width":200,"height":100}).to_string(), &bytes).unwrap()).unwrap();
    assert!(r["result"]["object"].as_u64().is_some());
    let shown = slide(&d, 1);
    let key = shown["media"][0].as_str().unwrap();
    assert!(shown["svg"].as_str().unwrap().contains(&format!("off42-media:{key}")));
    assert_eq!(render::media(&d, key).unwrap(), bytes);
    assert!(render::media(&d, "o9-0000").is_err());

    // Slides: duplicate, hide, reorder, delete, theme.
    apply(&mut d, json!({"command":"duplicate_slide","slide":1}));
    apply(&mut d, json!({"command":"set_hidden","slide":2,"hidden":true}));
    apply(&mut d, json!({"command":"move_slide","from":2,"to":0}));
    assert!(d.deck.slides()[0].hidden);
    apply(&mut d, json!({"command":"delete_slide","slide":0}));
    apply(&mut d, json!({"command":"set_theme","name":"Midnight"}));
    assert_eq!(d.deck.slides().len(), 2);
    assert!(slide(&d, 0)["svg"].as_str().unwrap().contains("fill=\"#141b2d\""));
    // Layout text drawn in the old theme's colour and fonts follows the new theme; the red run keeps its colour.
    let midnight = ppt42_core::theme::Theme::built_in("Midnight").unwrap();
    let plan = d.deck.slides()[1].objects.iter().find(|o| o.text == "Plan").unwrap();
    assert_eq!((plan.text_style.color, plan.text_style.family.as_str()), (midnight.text(), midnight.major_font.as_str()));
    let runs: Vec<_> = d.deck.slides()[1].objects.iter().find(|o| o.id == body).unwrap().paragraphs.iter().flat_map(|p| p.runs.clone()).collect();
    assert_eq!((runs[0].style.color, runs[0].style.family.as_str()), (midnight.text(), midnight.minor_font.as_str()));
    assert_eq!(runs[1].style.color, [0xcc, 0, 0]);
    assert!(d.undo());
    assert_eq!(d.deck.slides()[1].objects.iter().find(|o| o.text == "Plan").unwrap().text_style.color, [0, 0, 0], "one Undo step");
    assert!(d.redo());
    assert!(d.is_dirty());

    for format in ["pptx", "odp"] {
        let saved = d.save(format).unwrap();
        let reopened = Deck::open(&saved, format).unwrap();
        let state = reopened.state();
        assert_eq!(state["slides"].as_array().unwrap().len(), 2, "{format}");
        assert_eq!(state["slides"][1]["title"], "Plan", "{format}");
        assert_eq!(state["slides"][1]["notes"], "Say hello", "{format}");
        // Importers read the theme's colours as the slide background, not as a deck theme to switch.
        assert!(slide(&reopened, 1)["svg"].as_str().unwrap().contains("fill=\"#141b2d\""), "{format}");
        let objects = &reopened.deck.slides()[1].objects;
        assert!(objects.iter().any(|o| o.text == "Bold red\nNext"), "{format}: {objects:?}");
        assert!(objects.iter().any(|o| o.kind == ppt42_core::ObjectKind::Picture), "{format}");
        assert!(objects.iter().any(|o| o.preset.as_ref().is_some_and(|p| p.name == "star5")), "{format}");
    }
    d.mark_saved();
    assert!(!d.is_dirty());
    assert!(d.undo());
    assert!(d.is_dirty());
    assert!(d.redo());
    assert!(!d.is_dirty());
}

#[test]
fn imported_decks_keep_their_package_and_edit_text_tables_and_notes() {
    let mut d = Deck::open(SAMPLE, "pptx").unwrap();
    let state = d.state();
    assert_eq!(state["slides"][0]["title"], "Quarterly review");
    let shown = slide(&d, 0);
    assert!(shown["svg"].as_str().unwrap().contains("Quarterly review"));
    apply(&mut d, json!({"command":"edit_slide","slide":0,"title":"Annual review","notes":"New notes"}));
    apply(&mut d, json!({"command":"insert","slide":1,"kind":"table","rows":2,"columns":2}));
    let table = d.deck.slides()[1].objects.iter().find(|o| o.kind == ppt42_core::ObjectKind::Table).unwrap().id;
    apply(&mut d, json!({"command":"table","slide":1,"object":table,"action":"addRow","index":2}));
    apply(&mut d, json!({"command":"set_cells","slide":1,"object":table,"cells":[["A","B"],["1","2"],["3","4"]]}));
    let saved = d.save("pptx").unwrap();
    let reopened = Deck::open(&saved, "pptx").unwrap();
    let state = reopened.state();
    assert_eq!(state["slides"][0]["title"], "Annual review");
    assert_eq!(state["slides"][0]["notes"], "New notes");
    let cells = &reopened.deck.slides()[1].objects.iter().find(|o| o.kind == ppt42_core::ObjectKind::Table).unwrap().cells;
    assert_eq!(cells[2], ["3", "4"]);

    let d = Deck::open(PICTURE, "pptx").unwrap();
    let shown = slide(&d, 0);
    let key = shown["media"][0].as_str().expect("the imported picture is drawn");
    assert!(!render::media(&d, key).unwrap().is_empty());
}

#[test]
fn slide_pictures_make_a_pdf_with_one_page_each() {
    let jpeg = {
        let image = image::RgbImage::from_pixel(4, 3, image::Rgb([10, 20, 30]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    };
    assert!(images_pdf(720.0, 405.0, &jpeg, &json!([{"length":jpeg.len(),"width":4,"height":3}]).to_string()).is_err(), "only JPEG pages");
    let fake = [&[0xFF, 0xD8, 0xFF, 0xE0][..], &[0; 16]].concat();
    let data = [fake.clone(), fake.clone()].concat();
    let pdf = images_pdf(720.0, 405.0, &data, &json!([{"length":20,"width":4,"height":3},{"length":20,"width":4,"height":3}]).to_string()).unwrap();
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.starts_with("%PDF-1.7") && text.contains("/Count 2") && text.ends_with("%%EOF\n"));
    let parsed = lopdf::Document::load_mem(&pdf).unwrap();
    assert_eq!(parsed.get_pages().len(), 2);
}

