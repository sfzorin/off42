#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod common;

use std::fs;

const PRINTED_TEXT: &[u8] = include_bytes!("../../../crates/win42/fixtures/ocr-english.png");

#[cfg(target_os = "macos")]
#[test]
fn vision_reads_printed_text_and_a_blank_page() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let image = image::load_from_memory(PRINTED_TEXT).unwrap();
    for name in [
        "printed words.png",
        "printed words.jpg",
        "printed words.tiff",
        "printed words.bmp",
    ] {
        let path = dir.join(name);
        image.save(&path).unwrap();
        let before = fs::read(&path).unwrap();
        let text = common::success(dir, &["ocr", name], None);
        // Vision can wrap and capitalize the lines differently across macOS versions.
        let words = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        assert!(
            words.contains("offline text recognition"),
            "{name}: {text:?}"
        );
        assert!(words.contains("1234567890"), "{name}: {text:?}");
        assert_eq!(fs::read(path).unwrap(), before);
    }

    let blank = dir.join("blank.png");
    image::GrayImage::from_pixel(640, 320, image::Luma([255]))
        .save(&blank)
        .unwrap();
    let before = fs::read(&blank).unwrap();
    assert_eq!(common::success(dir, &["ocr", "blank.png"], None), "");
    assert_eq!(fs::read(blank).unwrap(), before);
}

#[cfg(target_os = "macos")]
#[test]
fn missing_and_truncated_inputs_report_errors_on_stderr() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let truncated = &PRINTED_TEXT[..24];
    fs::write(dir.join("truncated.png"), truncated).unwrap();
    let missing_iend_crc = &PRINTED_TEXT[..PRINTED_TEXT.len() - 2];
    fs::write(dir.join("incomplete-end.png"), missing_iend_crc).unwrap();
    let jpeg = dir.join("missing-eoi.jpg");
    image::load_from_memory(PRINTED_TEXT)
        .unwrap()
        .save(&jpeg)
        .unwrap();
    let mut missing_eoi = fs::read(&jpeg).unwrap();
    assert!(missing_eoi.ends_with(&[0xff, 0xd9]));
    missing_eoi.truncate(missing_eoi.len() - 2);
    fs::write(&jpeg, &missing_eoi).unwrap();
    for name in [
        "missing.jpeg",
        "truncated.png",
        "incomplete-end.png",
        "missing-eoi.jpg",
    ] {
        let result = common::run(dir, &["ocr", name], None);
        assert!(!result.status.success(), "{name}");
        assert!(result.stdout.is_empty(), "{name}: {:?}", result.stdout);
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(error.contains(name), "{name}: {error:?}");
    }
    assert!(!dir.join("missing.jpeg").exists());
    assert_eq!(fs::read(dir.join("truncated.png")).unwrap(), truncated);
    assert_eq!(
        fs::read(dir.join("incomplete-end.png")).unwrap(),
        missing_iend_crc
    );
    assert_eq!(fs::read(jpeg).unwrap(), missing_eoi);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn ocr_reports_the_macos_requirement_on_stderr() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = dir.join("printed words.png");
    fs::write(&path, PRINTED_TEXT).unwrap();
    let result = common::run(dir, &["ocr", "printed words.png"], None);
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(error.contains("requires macOS"), "{error:?}");
    assert_eq!(fs::read(path).unwrap(), PRINTED_TEXT);
}
