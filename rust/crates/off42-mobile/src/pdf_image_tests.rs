//! Round trips for the PDF and image tools: write, save, read the result back.
use super::*;
use crate::{pdf_blank, pdf_info, pdf_place_image, scan_pdf_with_text, ScanPage, ScanTextBox};
use lopdf::{dictionary, Document, Object, Stream};

fn s(text: &str) -> String {
    text.into()
}

fn png(image: image::RgbaImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn decode(bytes: &[u8]) -> image::RgbaImage {
    image::load_from_memory(bytes).unwrap().into_rgba8()
}

/// Pages with one recognised word each (Type 0 font, invisible text), 300×150 px at 150 dpi.
fn worded_pdf(words: &[&str]) -> Vec<u8> {
    let pages = words
        .iter()
        .map(|w| ScanPage {
            image: png(image::RgbaImage::from_pixel(300, 150, image::Rgba([250, 250, 250, 255]))),
            dpi: 150,
            words: vec![ScanTextBox { text: s(w), x: 20, y: 30, width: 120, height: 20 }],
        })
        .collect();
    scan_pdf_with_text(pages, 0).unwrap()
}

fn page_words(bytes: &[u8]) -> Vec<String> {
    let doc = Document::load_mem(bytes).unwrap();
    (1..=doc.get_pages().len() as u32).map(|n| doc.extract_text(&[n]).unwrap().trim().to_string()).collect()
}

fn form_pdf() -> Vec<u8> {
    let mut d = Document::load_mem(&pdf_blank(2, s("A4")).unwrap()).unwrap();
    let pages: Vec<_> = d.get_pages().values().copied().collect();
    let on = d.add_object(Stream::new(dictionary! {}, b"0 0 1 rg 0 0 10 10 re f".to_vec()));
    let off = d.add_object(Stream::new(dictionary! {}, b"".to_vec()));
    let text = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("Name"),
        "Rect" => vec![50.into(), 700.into(), 250.into(), 720.into()], "P" => pages[0], "V" => Object::string_literal("old") });
    let check = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Btn", "T" => Object::string_literal("Agree"),
        "Rect" => vec![50.into(), 650.into(), 62.into(), 662.into()], "P" => pages[0], "V" => "Off", "AS" => "Off",
        "AP" => dictionary! { "N" => dictionary! { "Yes" => on, "Off" => off } } });
    let size = d.new_object_id();
    let small = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "Parent" => size, "P" => pages[1],
        "Rect" => vec![50.into(), 600.into(), 62.into(), 612.into()], "AS" => "Off", "AP" => dictionary! { "N" => dictionary! { "S" => on, "Off" => off } } });
    let large = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "Parent" => size, "P" => pages[1],
        "Rect" => vec![80.into(), 600.into(), 92.into(), 612.into()], "AS" => "Off", "AP" => dictionary! { "N" => dictionary! { "L" => on, "Off" => off } } });
    d.objects.insert(size, Object::Dictionary(dictionary! { "FT" => "Btn", "Ff" => 1 << 15, "T" => Object::string_literal("Size"),
        "Kids" => vec![Object::Reference(small), Object::Reference(large)] }));
    let city = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Ch", "Ff" => 1 << 17, "T" => Object::string_literal("City"),
        "Rect" => vec![50.into(), 550.into(), 250.into(), 570.into()], "P" => pages[1], "Opt" => vec![Object::string_literal("Paris"), Object::string_literal("Rome")] });
    d.get_dictionary_mut(pages[0]).unwrap().set("Annots", vec![Object::Reference(text), Object::Reference(check)]);
    d.get_dictionary_mut(pages[1]).unwrap().set("Annots", vec![Object::Reference(small), Object::Reference(large), Object::Reference(city)]);
    let form = d.add_object(dictionary! { "Fields" => vec![Object::Reference(text), Object::Reference(check), Object::Reference(size), Object::Reference(city)] });
    d.catalog_mut().unwrap().set("AcroForm", form);
    let mut out = Vec::new();
    d.save_to(&mut out).unwrap();
    out
}

#[test]
fn pdf_forms_are_listed_filled_and_read_back() {
    let pdf = form_pdf();
    let widgets = pdf_form_fields(pdf.clone()).unwrap();
    let find = |name: &str| widgets.iter().filter(|w| w.name == name).cloned().collect::<Vec<_>>();
    let name = &find("Name")[0];
    assert_eq!((name.kind.as_str(), name.page, name.value.as_str()), ("text", 0, "old"));
    assert_eq!((name.x0, name.y0, name.x1, name.y1), (50.0, 700.0, 250.0, 720.0));
    assert_eq!(find("Agree")[0].kind, "checkbox");
    assert_eq!(find("Agree")[0].options, ["Yes"]);
    let size = find("Size");
    assert_eq!(size.len(), 2, "one entry per radio button");
    assert!(size.iter().all(|w| w.kind == "radio" && w.page == 1));
    assert_eq!(size.iter().map(|w| w.options[0].as_str()).collect::<Vec<_>>(), ["S", "L"]);
    assert_eq!(find("City")[0].kind, "choice");
    assert_eq!(find("City")[0].options, ["Paris", "Rome"]);

    let filled = pdf_set_form_fields(
        pdf.clone(),
        vec![
            PdfFieldValue { name: s("Name"), value: s("Анна Smith") },
            PdfFieldValue { name: s("Agree"), value: s("Yes") },
            PdfFieldValue { name: s("Size"), value: s("L") },
            PdfFieldValue { name: s("City"), value: s("Rome") },
        ],
    )
    .unwrap();
    let values: Vec<(String, String)> = pdf_form_fields(filled.clone()).unwrap().into_iter().map(|w| (w.name, w.value)).collect();
    for (name, value) in [("Name", "Анна Smith"), ("Agree", "Yes"), ("Size", "L"), ("City", "Rome")] {
        assert!(values.contains(&(s(name), s(value))), "{name}: {values:?}");
    }
    // The saved file carries the states and a generated appearance for the text.
    let saved = Document::load_mem(&filled).unwrap();
    let states: Vec<Vec<u8>> = saved
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .filter(|d| d.get(b"Subtype").ok().and_then(|v| v.as_name().ok()) == Some(b"Widget"))
        .filter_map(|d| d.get(b"AS").ok().and_then(|v| v.as_name().ok()).map(<[u8]>::to_vec))
        .collect();
    assert!(states.contains(&b"Yes".to_vec()) && states.contains(&b"L".to_vec()) && states.contains(&b"Off".to_vec()));

    for bad in [("Nobody", "x"), ("City", "Berlin"), ("Agree", "Maybe"), ("Size", "XL")] {
        let error = pdf_set_form_fields(pdf.clone(), vec![PdfFieldValue { name: s(bad.0), value: s(bad.1) }]).unwrap_err();
        assert!(matches!(error, Off42Error::InvalidInput { .. }), "{bad:?}: {error:?}");
    }
    assert!(pdf_set_form_fields(pdf, Vec::new()).is_err());
    assert!(pdf_form_fields(b"not a pdf".to_vec()).is_err());
}

#[test]
fn pdf_search_returns_pages_rects_and_snippets() {
    let pdf = worded_pdf(&["Receipt", "Total receipt"]);
    let hits = pdf_search(pdf.clone(), s("receipt"), false).unwrap();
    assert_eq!(hits.iter().map(|h| h.page).collect::<Vec<_>>(), [0, 1]);
    // The word box is x 20..140 px, y 30..50 px from the top of a 150 px page at 150 dpi: 9.6..67.2 pt across,
    // 48..57.6 pt up.
    let r = &hits[0].rects[0];
    assert_eq!(hits[0].rects.len(), 1);
    assert!((r.x0 - 9.6).abs() < 1.0 && (r.x1 - 67.2).abs() < 2.0, "{r:?}");
    assert!(r.y0 < 57.6 && r.y1 > 48.0 && r.y1 - r.y0 < 20.0, "{r:?}");
    assert_eq!(hits[0].snippet, "Receipt");
    assert_eq!(hits[1].snippet, "Total receipt");
    assert!(hits[1].rects[0].x0 > r.x0 + 10.0, "the second page's match starts after \"Total \"");
    assert_eq!(pdf_search(pdf.clone(), s("receipt"), true).unwrap().len(), 1);
    assert!(pdf_search(pdf.clone(), s("missing"), false).unwrap().is_empty());
    assert!(matches!(pdf_search(pdf, s(" "), false), Err(Off42Error::InvalidInput { .. })));
}

#[test]
fn pdf_pages_are_reordered_deleted_and_inserted() {
    let pdf = worded_pdf(&["Alpha", "Bravo", "Charlie"]);
    let reordered = pdf_reorder_pages(pdf.clone(), vec![2, 0, 1]).unwrap();
    assert_eq!(page_words(&reordered), ["Charlie", "Alpha", "Bravo"]);
    assert_eq!(pdf_search(reordered, s("alpha"), false).unwrap()[0].page, 1);
    let deleted = pdf_delete_pages(pdf.clone(), vec![0, 2]).unwrap();
    assert_eq!(page_words(&deleted), ["Bravo"]);
    let other = worded_pdf(&["Xray", "Yankee"]);
    assert_eq!(page_words(&pdf_insert_pages(pdf.clone(), 0, other.clone()).unwrap()), ["Xray", "Yankee", "Alpha", "Bravo", "Charlie"]);
    assert_eq!(page_words(&pdf_insert_pages(pdf.clone(), 1, other.clone()).unwrap()), ["Alpha", "Xray", "Yankee", "Bravo", "Charlie"]);
    assert_eq!(page_words(&pdf_insert_pages(pdf.clone(), 3, other.clone()).unwrap()), ["Alpha", "Bravo", "Charlie", "Xray", "Yankee"]);

    for error in [
        pdf_reorder_pages(pdf.clone(), vec![0, 1]).unwrap_err(),
        pdf_reorder_pages(pdf.clone(), vec![0, 0, 1]).unwrap_err(),
        pdf_delete_pages(pdf.clone(), vec![0, 1, 2]).unwrap_err(),
        pdf_delete_pages(pdf.clone(), vec![3]).unwrap_err(),
        pdf_delete_pages(pdf.clone(), vec![]).unwrap_err(),
        pdf_insert_pages(pdf.clone(), 4, other).unwrap_err(),
    ] {
        assert!(matches!(error, Off42Error::InvalidInput { .. }), "{error:?}");
    }
    assert!(pdf_insert_pages(pdf, 0, b"not a pdf".to_vec()).is_err());
}

#[test]
fn pdf_compress_sanitize_and_encrypt_change_the_saved_file() {
    // A 1200×900 photo-like picture drawn 2 × 1.5 inches (600 dpi).
    let photo = image::RgbaImage::from_fn(1200, 900, |x, y| {
        let n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 27;
        image::Rgba([(x / 5) as u8 ^ n as u8, (y / 4) as u8, ((x + y) / 9) as u8 ^ (n as u8 * 3), 255])
    });
    let pdf = pdf_place_image(pdf_blank(1, s("A4")).unwrap(), 0, 72.0, 500.0, 144.0, 108.0, png(photo)).unwrap();
    let compressed = pdf_compress(pdf.clone(), PdfCompressionLevel::Balanced).unwrap();
    assert!(compressed.reduced && compressed.images_resampled == 1);
    assert!(compressed.bytes.len() * 3 < pdf.len(), "{} → {}", pdf.len(), compressed.bytes.len());
    let doc = Document::load_mem(&compressed.bytes).unwrap();
    let picture = doc
        .objects
        .values()
        .filter_map(|o| o.as_stream().ok())
        .find(|s| s.dict.get(b"Subtype").ok().and_then(|v| v.as_name().ok()) == Some(b"Image") && s.dict.get(b"ColorSpace").ok().and_then(|v| v.as_name().ok()) == Some(b"DeviceRGB"))
        .unwrap();
    assert_eq!(picture.dict.get(b"Width").unwrap().as_i64().unwrap(), 300, "150 dpi over 2 inches");
    assert_eq!(picture.dict.get(b"Filter").unwrap().as_name().unwrap(), b"DCTDecode");
    let again = pdf_compress(compressed.bytes.clone(), PdfCompressionLevel::Balanced).unwrap();
    assert!(!again.reduced && again.bytes == compressed.bytes);

    // Metadata and a script.
    let mut d = Document::load_mem(&pdf_blank(1, s("A4")).unwrap()).unwrap();
    let info = d.add_object(dictionary! { "Author" => Object::string_literal("Jane Roe"), "Title" => Object::string_literal("Plan") });
    d.trailer.set("Info", info);
    let script = d.add_object(dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("app.alert(1)") });
    d.catalog_mut().unwrap().set("OpenAction", script);
    let mut dirty = Vec::new();
    d.save_to(&mut dirty).unwrap();
    assert_eq!(pdf_info(dirty.clone()).unwrap().metadata.len(), 2);
    let clean = pdf_sanitize(dirty.clone(), PdfSanitizeOptions { metadata: true, javascript: true, hidden_data: true }).unwrap();
    assert!(clean.removed.contains(&s("document information")) && clean.removed.contains(&s("JavaScript")), "{:?}", clean.removed);
    assert!(pdf_info(clean.bytes.clone()).unwrap().metadata.is_empty());
    let reopened = Document::load_mem(&clean.bytes).unwrap();
    assert!(reopened.catalog().unwrap().get(b"OpenAction").is_err());
    assert!(!String::from_utf8_lossy(&clean.bytes).contains("app.alert"));
    let kept = pdf_sanitize(dirty, PdfSanitizeOptions { metadata: false, javascript: false, hidden_data: false }).unwrap();
    assert_eq!(pdf_info(kept.bytes).unwrap().metadata.len(), 2);

    // Password.
    let locked = pdf_encrypt(clean.bytes.clone(), s("s3cret pass")).unwrap();
    assert!(pdf_info(locked.clone()).unwrap().encrypted);
    let opened = pdf42_core::PdfDocument::open_with_password_bytes(&locked, "s3cret pass").unwrap();
    assert_eq!(opened.page_count(), 1);
    assert!(pdf42_core::PdfDocument::open_with_password_bytes(&locked, "wrong").is_err());
    assert!(matches!(pdf_encrypt(clean.bytes.clone(), s("")), Err(Off42Error::InvalidInput { .. })));
    assert!(matches!(pdf_encrypt(clean.bytes, s("пароль")), Err(Off42Error::InvalidInput { .. })));
    assert!(pdf_encrypt(locked.clone(), s("again")).is_err(), "already protected");
    assert!(pdf_compress(locked.clone(), PdfCompressionLevel::High).is_err());
    assert!(pdf_sanitize(locked, PdfSanitizeOptions { metadata: true, javascript: true, hidden_data: true }).is_err());
}

fn halves() -> Vec<u8> {
    png(image::RgbaImage::from_fn(100, 80, |x, _| if x < 50 { image::Rgba([220, 20, 20, 255]) } else { image::Rgba([20, 20, 220, 255]) }))
}

fn edit(bytes: &[u8], ops: &str) -> image::RgbaImage {
    decode(&image_edit(bytes.to_vec(), s(ops), s("")).unwrap())
}

#[test]
fn image_edits_change_the_pixels() {
    let source = halves();
    let cropped = edit(&source, r#"[{"op":"crop","x":50,"y":0,"width":50,"height":80}]"#);
    assert_eq!(cropped.dimensions(), (50, 80));
    assert!(cropped.pixels().all(|p| p.0 == [20, 20, 220, 255]));
    assert_eq!(edit(&source, r#"[{"op":"resize","width":50,"height":0}]"#).dimensions(), (50, 40));
    assert_eq!(edit(&source, r#"[{"op":"resize","width":0,"height":160}]"#).dimensions(), (200, 160));

    let grey = png(image::RgbaImage::from_pixel(10, 10, image::Rgba([128, 128, 128, 255])));
    assert!(edit(&grey, r#"[{"op":"adjust","brightness":50}]"#).get_pixel(5, 5)[0] > 200);
    assert!(edit(&grey, r#"[{"op":"adjust","brightness":-50}]"#).get_pixel(5, 5)[0] < 60);
    let warm = edit(&grey, r#"[{"op":"adjust","warmth":100}]"#);
    assert!(warm.get_pixel(5, 5)[0] > warm.get_pixel(5, 5)[2] + 40, "{:?}", warm.get_pixel(5, 5));
    let muted = png(image::RgbaImage::from_pixel(10, 10, image::Rgba([150, 120, 120, 255])));
    let boosted = edit(&muted, r#"[{"op":"filter","name":"color"}]"#);
    assert!(boosted.get_pixel(5, 5)[0] as i32 - boosted.get_pixel(5, 5)[1] as i32 > 30);
    let desaturated = edit(&muted, r#"[{"op":"adjust","saturation":-100}]"#);
    assert_eq!(desaturated.get_pixel(5, 5)[0], desaturated.get_pixel(5, 5)[2]);

    let gray = edit(&source, r#"[{"op":"filter","name":"gray"}]"#);
    assert!(gray.pixels().all(|p| p[0] == p[1] && p[1] == p[2] && p[3] == 255));
    // Luminance: red half 61, blue half 35.
    let bw = edit(&source, r#"[{"op":"filter","name":"bw","threshold":50}]"#);
    assert_eq!(bw.get_pixel(10, 10).0, [255, 255, 255, 255]);
    assert_eq!(bw.get_pixel(90, 10).0, [0, 0, 0, 255]);
    assert!(edit(&source, r#"[{"op":"filter","name":"bw","threshold":30}]"#).pixels().all(|p| p[0] == 255));
    assert!(edit(&source, r#"[{"op":"filter","name":"bw","threshold":200}]"#).pixels().all(|p| p[0] == 0));
    let sharp = edit(&source, r#"[{"op":"filter","name":"sharpen","amount":100}]"#);
    assert_ne!(sharp.get_pixel(49, 40), &image::Rgba([220, 20, 20, 255]), "the edge is sharpened");
    assert_eq!(sharp.get_pixel(10, 40), &image::Rgba([220, 20, 20, 255]), "flat areas stay");

    // Perspective: the red half's corners become the whole picture (SCN42 Edges).
    let corrected = edit(&source, r#"[{"op":"perspective","points":[0,0, 49,0, 49,79, 0,79]}]"#);
    assert_eq!(corrected.dimensions(), (50, 80));
    assert!(corrected.pixels().all(|p| p.0 == [220, 20, 20, 255]));
    let sized = edit(&source, r#"[{"op":"perspective","points":[10,10, 90,5, 95,70, 5,75],"width":64,"height":48}]"#);
    assert_eq!(sized.dimensions(), (64, 48));

    // Several operations in one call; JPEG output when asked.
    let jpeg = image_edit(source.clone(), s(r#"[{"op":"crop","x":0,"y":0,"width":50,"height":80},{"op":"rotate"}]"#), s("jpg")).unwrap();
    assert_eq!(image::guess_format(&jpeg).unwrap(), image::ImageFormat::Jpeg);
    assert_eq!(decode(&jpeg).dimensions(), (80, 50));

    for bad in [
        "not json",
        "[]",
        r#"[{"op":"warp"}]"#,
        r#"[{"op":"crop","x":90,"y":0,"width":50,"height":10}]"#,
        r#"[{"op":"filter","name":"sepia"}]"#,
        r#"[{"op":"adjust","brightness":300}]"#,
        r#"[{"op":"perspective","points":[0,0,10,0,10,10]}]"#,
        r#"[{"op":"perspective","points":[0,0,0,0,0,0,0,0]}]"#,
    ] {
        let error = image_edit(source.clone(), s(bad), s("")).unwrap_err();
        assert!(matches!(error, Off42Error::InvalidInput { .. }), "{bad}: {error:?}");
    }
    assert!(matches!(image_edit(source, s(r#"[{"op":"rotate"}]"#), s("tga")), Err(Off42Error::UnsupportedFormat { .. })));
    assert!(image_edit(b"nope".to_vec(), s(r#"[{"op":"rotate"}]"#), s("")).is_err());
}

#[test]
fn image_annotations_draw_shapes_text_and_blur() {
    let white = png(image::RgbaImage::from_pixel(200, 120, image::Rgba([255, 255, 255, 255])));
    let drawn = decode(
        &image_annotate(
            white.clone(),
            s(r##"[{"kind":"box","x":10,"y":10,"width":60,"height":40,"color":"#00FF00","stroke":2},
                  {"kind":"arrow","points":[100,100,180,20],"color":"#0000FF","stroke":3},
                  {"kind":"text","x":100,"y":60,"text":"Hi","size":24,"color":"#000000"}]"##),
            s("png"),
        )
        .unwrap(),
    );
    assert_eq!(drawn.get_pixel(40, 10)[1], 255);
    assert_eq!(drawn.get_pixel(40, 10)[0], 0, "box edge is green");
    assert_eq!(drawn.get_pixel(40, 30), &image::Rgba([255, 255, 255, 255]), "box inside stays");
    assert_eq!(drawn.get_pixel(140, 60).0[..3], [0, 0, 255], "arrow shaft is blue");
    assert_eq!(drawn.get_pixel(180, 20).0[..3], [0, 0, 255], "arrow tip");
    let head = (150..180).flat_map(|x| (20..50).map(move |y| (x, y))).filter(|&(x, y)| drawn.get_pixel(x, y)[2] == 255 && drawn.get_pixel(x, y)[0] == 0).count();
    assert!(head > 60, "the head adds strokes near the tip: {head}");
    let dark = (100..150).flat_map(|x| (60..100).map(move |y| (x, y))).filter(|&(x, y)| drawn.get_pixel(x, y)[0] < 100).count();
    assert!(dark > 20, "text was drawn: {dark}");

    let checker = png(image::RgbaImage::from_fn(60, 60, |x, y| if (x + y) % 2 == 0 { image::Rgba([0, 0, 0, 255]) } else { image::Rgba([255, 255, 255, 255]) }));
    let blurred = decode(&image_annotate(checker, s(r#"[{"kind":"blur","x":0,"y":0,"width":30,"height":60,"radius":4}]"#), s("")).unwrap());
    assert!((80..=175).contains(&blurred.get_pixel(15, 30)[0]), "{:?}", blurred.get_pixel(15, 30));
    assert!([0, 255].contains(&blurred.get_pixel(45, 30)[0]), "outside the region is untouched");

    for bad in ["[]", r#"[{"kind":"star"}]"#, r#"[{"kind":"text","x":1,"y":1,"text":""}]"#, r#"[{"kind":"line","points":[1,2]}]"#, r##"[{"kind":"box","x":1,"y":1,"width":5,"height":5,"color":"#12"}]"##] {
        assert!(matches!(image_annotate(white.clone(), s(bad), s("")), Err(Off42Error::InvalidInput { .. })), "{bad}");
    }
}

fn photo_with_location() -> Vec<u8> {
    use exif::{experimental::Writer, Field, In, Rational, Tag, Value};
    let ascii = |t: &str| Value::Ascii(vec![t.as_bytes().to_vec()]);
    let dms = |d, m, s| Value::Rational(vec![Rational { num: d, denom: 1 }, Rational { num: m, denom: 1 }, Rational { num: s, denom: 100 }]);
    let fields = [
        Field { tag: Tag::Make, ifd_num: In::PRIMARY, value: ascii("Acme") },
        Field { tag: Tag::Model, ifd_num: In::PRIMARY, value: ascii("Snap 9") },
        Field { tag: Tag::DateTimeOriginal, ifd_num: In::PRIMARY, value: ascii("2025:08:01 07:30:00") },
        Field { tag: Tag::GPSLatitudeRef, ifd_num: In::PRIMARY, value: ascii("S") },
        Field { tag: Tag::GPSLatitude, ifd_num: In::PRIMARY, value: dms(33, 51, 3600) },
        Field { tag: Tag::GPSLongitudeRef, ifd_num: In::PRIMARY, value: ascii("E") },
        Field { tag: Tag::GPSLongitude, ifd_num: In::PRIMARY, value: dms(151, 12, 0) },
    ];
    let mut writer = Writer::new();
    for f in &fields {
        writer.push_field(f);
    }
    let mut tiff = std::io::Cursor::new(Vec::new());
    writer.write(&mut tiff, false).unwrap();
    let mut plain = Vec::new();
    let rgb: Vec<u8> = (0..32 * 24 * 3).map(|i| (i % 255) as u8).collect();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut plain, 90).encode(&rgb, 32, 24, image::ExtendedColorType::Rgb8).unwrap();
    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend_from_slice(&tiff.into_inner());
    let mut out = plain[..2].to_vec();
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(&app1);
    out.extend_from_slice(&plain[2..]);
    out
}

#[test]
fn image_metadata_is_read_and_the_location_removed() {
    let photo = photo_with_location();
    let meta = image_metadata(photo.clone()).unwrap();
    assert_eq!((meta.width, meta.height, meta.orientation), (32, 24, 1));
    assert_eq!(meta.date_taken, "2025-08-01 07:30:00");
    assert_eq!((meta.camera_make.as_str(), meta.camera_model.as_str()), ("Acme", "Snap 9"));
    assert!((meta.latitude.unwrap() + 33.86).abs() < 1e-9, "{:?}", meta.latitude);
    assert!((meta.longitude.unwrap() - 151.2).abs() < 1e-9);
    assert_eq!(meta.altitude, None);

    let clean = image_strip_location(photo.clone()).unwrap();
    assert_eq!(clean.len(), photo.len(), "removed in place, picture not re-encoded");
    let after = image_metadata(clean.clone()).unwrap();
    assert_eq!((after.latitude, after.longitude), (None, None));
    assert_eq!(after.camera_model, "Snap 9");
    assert_eq!(after.date_taken, meta.date_taken);
    assert_eq!(decode(&clean), decode(&photo));
    assert_eq!(image_strip_location(clean.clone()).unwrap(), clean, "nothing left to remove");

    // Edits keep the camera metadata (img42 rewrites EXIF on save).
    let edited = image_edit(clean, s(r#"[{"op":"crop","x":0,"y":0,"width":16,"height":12}]"#), s("jpeg")).unwrap();
    let edited_meta = image_metadata(edited).unwrap();
    assert_eq!((edited_meta.width, edited_meta.camera_model.as_str()), (16, "Snap 9"));

    let plain = png(image::RgbaImage::from_pixel(3, 2, image::Rgba([1, 2, 3, 255])));
    let none = image_metadata(plain.clone()).unwrap();
    assert_eq!((none.width, none.height, none.date_taken.as_str(), none.latitude), (3, 2, "", None));
    assert_eq!(image_strip_location(plain.clone()).unwrap(), plain);
    assert!(image_metadata(b"nope".to_vec()).is_err());
    assert!(image_strip_location(b"nope".to_vec()).is_err());
}
