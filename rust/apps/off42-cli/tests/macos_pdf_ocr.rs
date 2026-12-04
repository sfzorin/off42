mod common;

#[cfg(target_os = "macos")]
mod macos {
    use super::common::{run, success};
    use lopdf::{content::Content, dictionary, Document, Object};
    use std::{fs, path::Path};

    const PRINTED_TEXT: &[u8] = include_bytes!("../../../crates/win42/fixtures/ocr-english.png");

    // lopdf reads a page's own text. Also read the text from each Form the page actually paints.
    fn searchable_text(doc: &Document, number: u32) -> String {
        let id = doc.get_pages()[&number];
        let mut text = doc.extract_text(&[number]).unwrap();
        let page = doc.get_dictionary(id).unwrap();
        let rotation = page.get(b"Rotate").and_then(Object::as_i64).unwrap_or(0);
        let resources = doc.get_dict_in_dict(page, b"Resources").unwrap();
        let objects = doc.get_dict_in_dict(resources, b"XObject").unwrap();
        for op in Content::decode(&doc.get_page_content(id))
            .unwrap()
            .operations
        {
            if op.operator != "Do" {
                continue;
            }
            let name = op.operands[0].as_name().unwrap();
            let form = objects.get(name).unwrap().as_reference().unwrap();
            let stream = doc.get_object(form).unwrap().as_stream().unwrap();
            if stream.dict.get(b"Subtype").unwrap().as_name().unwrap() != b"Form" {
                continue;
            }
            let mut text_mode = 0;
            let mut text_direction = (1.0, 0.0);
            for op in Content::decode(&stream.get_plain_content().unwrap())
                .unwrap()
                .operations
            {
                match op.operator.as_str() {
                    "Tr" => text_mode = op.operands[0].as_i64().unwrap(),
                    "Tm" => {
                        text_direction = (
                            op.operands[0].as_float().unwrap(),
                            op.operands[1].as_float().unwrap(),
                        );
                    }
                    "Tj" | "TJ" => {
                        assert_eq!(text_mode, 3, "OCR text must be invisible");
                        // The quarter-turned sample reads left to right in the viewer, upward in raw page coordinates.
                        if rotation == 90 {
                            assert!(
                                text_direction.0.abs() < 0.001 && text_direction.1 > 0.0,
                                "OCR glyphs advance in the wrong direction: {text_direction:?}"
                            );
                        }
                    }
                    _ => (),
                }
            }
            let mut projected = doc.clone();
            let page = projected.get_dictionary_mut(id).unwrap();
            page.set("Contents", form);
            page.set("Resources", stream.dict.get(b"Resources").unwrap().clone());
            text.push_str(&projected.extract_text(&[number]).unwrap());
        }
        text.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    }

    fn assert_scan_preserved(before: &Document, after: &Document, number: u32) {
        let src = before.get_pages()[&number];
        let dst = after.get_pages()[&number];
        assert_eq!(
            before
                .get_dictionary(src)
                .unwrap()
                .get(b"MediaBox")
                .unwrap(),
            after.get_dictionary(dst).unwrap().get(b"MediaBox").unwrap()
        );
        let original = before.get_page_content(src);
        let updated = after.get_page_content(dst);
        assert!(
            updated
                .windows(original.len())
                .any(|bytes| bytes == original),
            "page {number} lost the original image placement"
        );
        let images = before.get_page_images(src).unwrap();
        let copied = after.get_page_images(dst).unwrap();
        assert_eq!((images.len(), copied.len()), (1, 1));
        let samples = |doc: &Document, id| {
            doc.get_object(id)
                .unwrap()
                .as_stream()
                .unwrap()
                .get_plain_content()
                .unwrap()
        };
        assert_eq!(
            (images[0].width, images[0].height),
            (copied[0].width, copied[0].height)
        );
        assert!(
            samples(before, images[0].id) == samples(after, copied[0].id),
            "page {number} changed pixels"
        );
    }

    #[test]
    fn selected_scan_becomes_searchable_with_its_original_image_and_geometry() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::write(dir.join("scan.png"), PRINTED_TEXT).unwrap();
        image::GrayImage::from_pixel(640, 320, image::Luma([255]))
            .save(dir.join("blank.png"))
            .unwrap();
        success(
            dir,
            &[
                "pdf",
                "from-images",
                "scans.pdf",
                "scan.png",
                "scan.png",
                "blank.png",
            ],
            None,
        );
        let before = fs::read(dir.join("scans.pdf")).unwrap();
        let original = Document::load_mem(&before).unwrap();
        assert!((1..=3).all(|p| searchable_text(&original, p).is_empty()));
        success(
            dir,
            &["pdf", "ocr", "scans.pdf", "selection.pdf", "--pages", "2-3"],
            None,
        );
        let selection = fs::read(dir.join("selection.pdf")).unwrap();
        let result = Document::load_mem(&selection).unwrap();
        assert_eq!(result.get_pages().len(), 3);
        assert!(searchable_text(&result, 1).is_empty());
        let text = searchable_text(&result, 2);
        assert!(
            text.contains("offline text recognition") && text.contains("1234567890"),
            "{text:?}"
        );
        assert!(searchable_text(&result, 3).is_empty());
        let plain = success(dir, &["text", "selection.pdf"], None);
        assert!(plain.contains("offline text recognition"), "{plain:?}");
        assert!(plain.contains("Invoice number 1234567890"), "{plain:?}");
        for number in 1..=3 {
            assert_scan_preserved(&original, &result, number);
        }
        success(
            dir,
            &["pdf", "ocr", "selection.pdf", "repeat.pdf", "--pages", "2"],
            None,
        );
        assert!(
            fs::read(dir.join("repeat.pdf")).unwrap() == selection,
            "already searchable page was rewritten"
        );
        assert!(
            fs::read(dir.join("scans.pdf")).unwrap() == before,
            "source PDF changed"
        );
    }

    #[test]
    fn cropped_redacted_and_rotated_scans_index_only_the_displayed_text() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::write(dir.join("scan.png"), PRINTED_TEXT).unwrap();
        // The raw pixels turn counterclockwise, so /Rotate 90 displays the words upright.
        image::load_from_memory(PRINTED_TEXT)
            .unwrap()
            .rotate270()
            .save(dir.join("sideways.png"))
            .unwrap();
        success(
            dir,
            &[
                "pdf",
                "from-images",
                "raw.pdf",
                "scan.png",
                "scan.png",
                "sideways.png",
            ],
            None,
        );
        let mut input = Document::load(dir.join("raw.pdf")).unwrap();
        let pages = input.get_pages();
        // On this A4 scan the first text line is at y=305..352 and the second at y=250..287.
        let crop = vec![0.into(), 295.into(), 842.into(), 595.into()];
        input
            .get_dictionary_mut(pages[&1])
            .unwrap()
            .set("CropBox", crop.clone());
        let redact = input.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Redact", "F" => 32,
            "Rect" => vec![0.into(), 300.into(), 842.into(), 366.into()],
        });
        input
            .get_dictionary_mut(pages[&2])
            .unwrap()
            .set("Annots", vec![Object::Reference(redact)]);
        input
            .get_dictionary_mut(pages[&3])
            .unwrap()
            .set("Rotate", 90);
        input.save(dir.join("views.pdf")).unwrap();
        success(dir, &["pdf", "ocr", "views.pdf", "searchable.pdf"], None);
        let result = Document::load(dir.join("searchable.pdf")).unwrap();
        let pages = result.get_pages();
        let cropped = searchable_text(&result, 1);
        assert!(cropped.contains("offline text recognition"), "{cropped:?}");
        assert!(
            !cropped.contains("invoice") && !cropped.contains("1234567890"),
            "{cropped:?}"
        );
        let masked = searchable_text(&result, 2);
        assert!(masked.contains("invoice number 1234567890"), "{masked:?}");
        assert!(
            !masked.contains("offline") && !masked.contains("recognition"),
            "{masked:?}"
        );
        let rotated = searchable_text(&result, 3);
        assert!(
            rotated.contains("offline text recognition") && rotated.contains("1234567890"),
            "{rotated:?}"
        );
        let plain = success(dir, &["text", "searchable.pdf"], None);
        let rotated_plain = plain.split('\u{c}').nth(2).unwrap();
        assert!(
            rotated_plain.contains("offline text recognition")
                && rotated_plain.contains("Invoice number 1234567890"),
            "{rotated_plain:?}"
        );
        assert_eq!(
            result
                .get_dictionary(pages[&1])
                .unwrap()
                .get(b"CropBox")
                .unwrap()
                .as_array()
                .unwrap(),
            &crop
        );
        assert_eq!(
            result
                .get_dictionary(pages[&3])
                .unwrap()
                .get(b"Rotate")
                .unwrap()
                .as_i64()
                .unwrap(),
            90
        );
    }

    fn assert_error(dir: &Path, args: &[&str]) {
        let result = run(dir, args, None);
        assert!(!result.status.success(), "{args:?}");
        assert!(result.stdout.is_empty(), "{args:?}");
        assert!(!result.stderr.is_empty(), "{args:?}");
    }

    #[test]
    fn text_pdf_copies_exactly_and_invalid_requests_preserve_files() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::write(dir.join("note.txt"), "Already searchable text").unwrap();
        success(dir, &["convert", "note.txt", "note.pdf"], None);
        let original = fs::read(dir.join("note.pdf")).unwrap();
        success(dir, &["pdf", "ocr", "note.pdf", "copy.pdf"], None);
        assert!(fs::read(dir.join("copy.pdf")).unwrap() == original);
        assert_error(dir, &["pdf", "ocr", "note.pdf", "note.pdf"]);
        fs::write(dir.join("existing.pdf"), b"older contents").unwrap();
        assert_error(dir, &["pdf", "ocr", "note.pdf", "existing.pdf"]);
        assert_eq!(
            fs::read(dir.join("existing.pdf")).unwrap(),
            b"older contents"
        );
        fs::write(dir.join("broken.pdf"), b"%PDF-1.7\ntruncated").unwrap();
        assert_error(dir, &["pdf", "ocr", "broken.pdf", "partial.pdf"]);
        assert!(!dir.join("partial.pdf").exists());
        for range in ["0", "2", "1-two"] {
            assert_error(
                dir,
                &["pdf", "ocr", "note.pdf", "partial.pdf", "--pages", range],
            );
            assert!(!dir.join("partial.pdf").exists());
        }
        assert!(fs::read(dir.join("note.pdf")).unwrap() == original);
    }
}

#[cfg(not(target_os = "macos"))]
#[test]
fn pdf_ocr_reports_the_macos_requirement() {
    use std::fs;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("note.txt"), "A valid PDF input").unwrap();
    common::success(dir, &["convert", "note.txt", "note.pdf"], None);
    let result = common::run(dir, &["pdf", "ocr", "note.pdf", "out.pdf"], None);
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(error.contains("requires macOS"), "{error:?}");
    assert!(!dir.join("out.pdf").exists());
}
