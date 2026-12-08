//! Save As PDF of formatted documents (Word, OpenDocument, RTF, DOC42 projects and new documents) through the `App`
//! surface both hosts use: PDF is offered for every format, the PDF holds the edited document as laid out for
//! printing, and the window stays on its own file with its unsaved changes.
use super::*;
use doc42_core::rich::{Block, Image, Run};

fn png() -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::from_pixel(8, 4, image::Rgba([20, 120, 220, 255]))
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// A Letter-size document with styled Cyrillic text, a picture and enough paragraphs for two pages.
fn source_document() -> RichDocument {
    let mut doc = RichDocument::new();
    doc.transact(|s| {
        let first = match &mut s.blocks[0] {
            Block::Paragraph(p) => p,
            _ => unreachable!(),
        };
        first.runs = vec![Run { text: "Отчёт за квартал: bold start".into(), style: TextStyle { bold: true, ..TextStyle::default() }, link: None }];
        let mut id = 10;
        s.blocks.push(Block::Image(Image { id, mime: "image/png".into(), data: png(), width_twips: 1600, height_twips: 800, alt: String::new() }));
        for k in 1..=70 {
            id += 1;
            s.blocks.push(Block::Paragraph(Paragraph {
                id,
                style: Default::default(),
                runs: vec![Run { text: format!("Line {k} of the report."), style: TextStyle::default(), link: None }],
            }));
        }
        s.next_id = id + 1;
        let page = &mut s.sections[0].page;
        (page.width_twips, page.height_twips) = (12240, 15840);
        Ok(())
    })
    .unwrap();
    doc
}

fn pdf_text(pdf: &lopdf::Document, page: u32) -> String {
    pdf.extract_text(&[page]).unwrap().split_whitespace().collect()
}

/// Save As PDF the way both hosts do it: the format is offered with a note, the bytes are written, and the host
/// does not mark the revision saved (`save_writes_copy`).
fn save_pdf(doc: &mut Doc, original: Option<&Path>, target: &Path) -> lopdf::Document {
    let format = doc.save_formats().into_iter().find(|f| f.id == "pdf").expect("Save As offers PDF");
    assert_eq!(format.extensions, ["pdf"]);
    assert!(doc.save_writes_copy("pdf"), "PDF is written as a copy");
    let note = doc.save_format_note("pdf", original).expect("Save As explains that the window stays");
    assert!(note.contains("PDF can't be edited"), "{note}");
    assert!(!doc.open_formats().iter().any(|f| f.id == "pdf"), "DOC42 does not open PDF");
    let (_, bundle) = doc.save_bundle_to("pdf", target, false).unwrap().unwrap();
    std::fs::write(target, &bundle.main).unwrap();
    lopdf::Document::load_mem(&bundle.main).expect("a valid PDF")
}

#[test]
fn word_opendocument_rtf_and_project_files_save_as_pdf_and_stay_open() {
    let dir = tempfile::tempdir().unwrap();
    let source = source_document();
    for (ext, format) in [("docx", Format::Docx), ("odt", Format::Odt), ("rtf", Format::Rtf), ("doc42", Format::Project)] {
        let path = dir.path().join(format!("report.{ext}"));
        std::fs::write(&path, source.encode(format).unwrap()).unwrap();
        let mut doc = Doc::new();
        doc.open(&path).unwrap();
        assert!(doc.is_rich(), "{ext} opens as a formatted document");
        // An unsaved edit is in the PDF and stays unsaved in the window.
        doc.doc
            .transact(|s| {
                if let Block::Paragraph(p) = &mut s.blocks[0] {
                    p.runs.push(Run { text: " edited".into(), style: TextStyle::default(), link: None });
                }
                Ok(())
            })
            .unwrap();
        let before = doc.doc.snapshot();
        let target = dir.path().join(format!("report-{ext}.pdf"));
        let pdf = save_pdf(&mut doc, Some(&path), &target);
        let expected = doc.doc.page_count().unwrap();
        assert!(expected >= 2, "{ext}: {expected} pages");
        assert_eq!(pdf.get_pages().len(), expected, "{ext}: PDF pages = print layout pages");
        let page = pdf.get_dictionary(pdf.get_pages()[&1]).unwrap();
        let media: Vec<f32> = page.get(b"MediaBox").unwrap().as_array().unwrap().iter().map(|v| v.as_float().unwrap()).collect();
        assert_eq!(media, [0.0, 0.0, 612.0, 792.0], "{ext}: the document's page size");
        let first = pdf_text(&pdf, 1);
        assert!(first.starts_with("Отчётзаквартал:boldstartedited"), "{ext}: {first}");
        assert!(pdf_text(&pdf, expected as u32).contains("Line70ofthereport."), "{ext}");
        assert!(pdf.objects.values().filter_map(|o| o.as_stream().ok()).any(|s| s.dict.get(b"Subtype").and_then(|v| v.as_name()).ok() == Some(b"Image".as_slice())), "{ext}: picture");
        // The window keeps its file: same document, still dirty, the edit not marked saved.
        assert!(doc.is_rich() && doc.dirty(), "{ext}: the edit stays unsaved");
        assert_eq!(doc.doc.snapshot(), before);
    }
}

#[test]
fn a_new_document_saves_as_pdf_and_stays_untitled() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = Doc::new();
    doc.edit("Новый документ".into()).unwrap();
    assert!(doc.dirty());
    let pdf = save_pdf(&mut doc, None, &dir.path().join("new.pdf"));
    assert_eq!(pdf.get_pages().len(), 1);
    assert!(pdf_text(&pdf, 1).contains("Новыйдокумент"));
    assert!(doc.is_rich() && doc.dirty());
}

/// The Linux host's own Save As: writing a PDF leaves the window on the original file and its unsaved state.
#[cfg(not(windows))]
#[test]
fn the_linux_host_writes_the_pdf_as_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("report.docx");
    let original = source_document().encode(Format::Docx).unwrap();
    std::fs::write(&path, &original).unwrap();
    let mut doc = Doc::new();
    doc.open(&path).unwrap();
    doc.edit_rich_marker();
    let target = dir.path().join("report.pdf");
    egui42::save_as(&mut doc, &target).unwrap();
    let pdf = lopdf::Document::load(&target).unwrap();
    assert_eq!(pdf.get_pages().len(), doc.doc.page_count().unwrap());
    assert!(doc.dirty(), "the copy does not mark the document saved");
    assert_eq!(std::fs::read(&path).unwrap(), original, "the original is untouched");
}

impl Doc {
    fn edit_rich_marker(&mut self) {
        self.doc
            .transact(|s| {
                if let Block::Paragraph(p) = &mut s.blocks[0] {
                    p.runs.push(Run { text: " marker".into(), style: TextStyle::default(), link: None });
                }
                Ok(())
            })
            .unwrap();
    }
}
