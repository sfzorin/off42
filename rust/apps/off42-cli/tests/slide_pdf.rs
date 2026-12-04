mod common;
use common::{run, success};
use lopdf::{content::Content, Document};
use std::{
    fs,
    io::{Cursor, Read, Write},
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

const PICTURE: &[u8] = include_bytes!("../../../../web/test/fixtures/slide-picture.pptx");
const PPTX: &[u8] =
    include_bytes!("../../../../android/app/src/androidTest/assets/fixtures/sample.pptx");
const ODP: &[u8] =
    include_bytes!("../../../../android/app/src/androidTest/assets/fixtures/sample.odp");

fn patch_part(source: &[u8], part: &str, transform: impl Fn(Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    let mut archive = ZipArchive::new(Cursor::new(source)).unwrap();
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        if entry.name() == part {
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            writer
                .start_file(part, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(&transform(bytes)).unwrap();
        } else {
            writer.raw_copy_file(entry).unwrap();
        }
    }
    writer.finish().unwrap().into_inner()
}

fn page_size(doc: &Document, page: (u32, u16)) -> Vec<f32> {
    doc.get_object(page)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"MediaBox")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_float().unwrap())
        .collect()
}

#[test]
fn picture_and_compound_shape_keep_their_geometry_and_real_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    fs::write(dir.join("picture.pptx"), PICTURE).unwrap();
    success(dir, &["convert", "picture.pptx", "slides.pdf"], None);
    let doc = Document::load(dir.join("slides.pdf")).unwrap();
    let pages = doc.get_pages();
    assert_eq!(pages.len(), 1);
    let page = pages[&1];
    assert_eq!(page_size(&doc, page), [0., 0., 720., 405.]);
    let commands = Content::decode(&doc.get_page_content(page))
        .unwrap()
        .operations;
    let image_index = commands.iter().position(|o| o.operator == "Do").unwrap();
    let matrix = &commands[image_index - 1];
    assert_eq!(matrix.operator, "cm");
    let coords: Vec<f32> = matrix
        .operands
        .iter()
        .map(|n| n.as_float().unwrap())
        .collect();
    for (&actual, expected) in coords
        .iter()
        .zip([70.86614, 0., 0., -70.86614, 100., 190.86614])
    {
        assert!((actual - expected).abs() < 0.001);
    }
    let (resources, _) = doc.get_page_resources(page).unwrap();
    let name = commands[image_index].operands[0].as_name().unwrap();
    let reference = resources
        .unwrap()
        .get(b"XObject")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(name)
        .unwrap()
        .as_reference()
        .unwrap();
    let image = doc.get_object(reference).unwrap().as_stream().unwrap();
    assert_eq!(image.dict.get(b"Width").unwrap().as_i64().unwrap(), 609);
    assert_eq!(image.dict.get(b"Height").unwrap().as_i64().unwrap(), 609);
    let bytes = image.get_plain_content().unwrap();
    assert_eq!(bytes.len(), 609 * 609 * 3);
    assert!(bytes.chunks_exact(3).any(|p| p != &bytes[..3]));
    assert!(commands.iter().any(|op| op.operator == "c"));
    assert!(commands
        .iter()
        .any(|op| matches!(op.operator.as_str(), "f*" | "B*")));
}

#[test]
fn each_visible_slide_is_a_searchable_page_in_source_order() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    for (ext, data) in [("pptx", PPTX), ("odp", ODP)] {
        let input = format!("review.{ext}");
        let output = format!("{ext}.pdf");
        fs::write(dir.join(&input), data).unwrap();
        success(dir, &["convert", &input, &output], None);
        let doc = Document::load(dir.join(&output)).unwrap();
        let pages = doc.get_pages();
        assert_eq!(pages.len(), 2);
        assert_eq!(page_size(&doc, pages[&1]), [0., 0., 720., 405.]);
        assert!(doc.extract_text(&[1]).unwrap().contains("Quarterly review"));
        assert!(doc
            .extract_text(&[2])
            .unwrap()
            .contains("Ship the web version"));
        let extracted = success(dir, &["text", &output], None);
        assert!(extracted.contains("Revenue up 12%"));
    }
}

#[test]
fn custom_page_dimensions_and_hidden_slides_follow_the_source() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let changed = patch_part(PPTX, "ppt/presentation.xml", |b| {
        String::from_utf8(b)
            .unwrap()
            .replace("cy=\"5143500\"", "cy=\"6858000\"")
            .into_bytes()
    });
    let changed = patch_part(&changed, "ppt/slides/slide2.xml", |b| {
        String::from_utf8(b)
            .unwrap()
            .replace("<p:sld xmlns:p=", "<p:sld show=\"0\" xmlns:p=")
            .into_bytes()
    });
    fs::write(dir.join("custom.pptx"), changed).unwrap();
    success(dir, &["convert", "custom.pptx", "custom.pdf"], None);
    let doc = Document::load(dir.join("custom.pdf")).unwrap();
    let pages = doc.get_pages();
    assert_eq!(pages.len(), 1);
    assert_eq!(page_size(&doc, pages[&1]), [0., 0., 720., 540.]);
    assert!(!doc.extract_text(&[1]).unwrap().contains("Next steps"));

    let odp = patch_part(ODP, "styles.xml", |b| {
        String::from_utf8(b)
            .unwrap()
            .replace("fo:page-height=\"5.625in\"", "fo:page-height=\"7.5in\"")
            .into_bytes()
    });
    fs::write(dir.join("custom.odp"), odp).unwrap();
    success(dir, &["convert", "custom.odp", "odp.pdf"], None);
    let doc = Document::load(dir.join("odp.pdf")).unwrap();
    assert_eq!(page_size(&doc, doc.get_pages()[&1]), [0., 0., 720., 540.]);
}

#[test]
fn unsupported_or_corrupt_content_fails_before_writing_the_destination() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    for (bytes, error) in [
        (
            patch_part(PICTURE, "ppt/media/image1_2.png", |_| b"invalid".to_vec()),
            "image",
        ),
        (
            patch_part(PICTURE, "ppt/slides/slide1.xml", |b| {
                String::from_utf8(b)
                    .unwrap()
                    .replace("</p:spTree>", "<p:cxnSp/></p:spTree>")
                    .into_bytes()
            }),
            "cxnSp",
        ),
    ] {
        fs::write(dir.join("bad.pptx"), bytes).unwrap();
        fs::write(dir.join("keep.pdf"), b"previous file").unwrap();
        let result = run(dir, &["convert", "bad.pptx", "keep.pdf"], None);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains(error));
        assert_eq!(fs::read(dir.join("keep.pdf")).unwrap(), b"previous file");
    }
}
