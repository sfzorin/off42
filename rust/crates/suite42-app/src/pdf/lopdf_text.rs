//! `PdfText` through lopdf, for shells without PDFium (Linux and macOS previews, the `off42` CLI).
//!
//! Limits compared with PDFium: plain text in lopdf's content-stream order, no character styles, and no glyph boxes,
//! so comparisons list changed words but cannot highlight them on the page.
#[path = "lopdf_forms.rs"]
mod forms;

use crate::pdf::{comparison::PageText, text_export::TextBuilder};
use crate::platform::PdfText;
use doc42_core::rich::{RichDocument, TextStyle};
use lopdf::{Document, ObjectId};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub struct Lopdf;
pub static LOPDF: Lopdf = Lopdf;

fn open(bytes: &[u8]) -> Result<(Document, Vec<ObjectId>), String> {
    let document = Document::load_mem(bytes).map_err(|e| format!("Could not read the PDF: {e}"))?;
    let pages = document.get_pages().into_values().collect();
    Ok((document, pages))
}

/// Text of the zero-based page `index`, without the trailing line break lopdf adds.
fn page_text(document: &mut Document, index: usize, pages: &[ObjectId]) -> Result<String, String> {
    let id = *pages.get(index).ok_or("Page numbers must be within the current document")?;
    let number = index as u32 + 1;
    let read_error = |e| format!("Could not read the text of page {number}: {e}");
    let mut text = document.extract_text(&[number]).map_err(read_error)?;
    text.truncate(text.trim_end_matches(['\n', '\r']).len());
    let recognized = pdf42_core::ocr::saved_text(document, id).map_err(read_error)?;
    if text.trim().is_empty() && recognized.is_empty() {
        let form_text = forms::extract(document, id, number).map_err(read_error)?;
        if !form_text.is_empty() {
            return Ok(form_text.trim_end_matches(['\n', '\r']).to_owned());
        }
    }
    if !recognized.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&recognized);
    }
    Ok(text)
}

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("PDF text extraction cancelled".into())
    } else {
        Ok(())
    }
}

impl PdfText for Lopdf {
    fn rich_text(
        &self,
        bytes: &[u8],
        pages: &[usize],
        progress: &AtomicUsize,
        cancel: &AtomicBool,
    ) -> Result<RichDocument, String> {
        let (mut document, page_ids) = open(bytes)?;
        let mut builder = TextBuilder::new();
        for (position, &index) in pages.iter().enumerate() {
            check(cancel)?;
            if position > 0 {
                builder.page_break()?;
            }
            for character in page_text(&mut document, index, &page_ids)?.chars() {
                builder.push(character, TextStyle::default())?;
            }
            progress.store(position + 1, Ordering::Relaxed);
        }
        builder.finish()
    }

    fn positioned(
        &self,
        bytes: &[u8],
        page_count: usize,
        progress: &AtomicUsize,
        cancel: &AtomicBool,
    ) -> Result<Vec<PageText>, String> {
        let (mut document, page_ids) = open(bytes)?;
        (0..page_count.min(page_ids.len()))
            .map(|index| {
                check(cancel)?;
                let text = page_text(&mut document, index, &page_ids)?;
                progress.fetch_add(1, Ordering::Relaxed);
                Ok(PageText { text, glyphs: vec![] })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{comparison, text_export};

    fn pdf(pages: &[&str]) -> Vec<u8> {
        suite42_pdf_text::plain_text_pdf("test", &pages.join("\u{c}"), 11.0).unwrap()
    }

    #[test]
    fn reads_only_the_painted_ocr_layer_in_its_own_font_scope() {
        use pdf42_core::{ocr::{Page, Text}, PdfDocument};
        let mut pdf = PdfDocument::open_bytes(&pdf(&["original", "untouched"])).unwrap();
        let capture = pdf.capture_ocr(&[0]).unwrap();
        pdf.apply_ocr(&capture.source, vec![Page {
            index: 0,
            language: "auto".into(),
            words: vec![
                Text { text: "Номер".into(), rect: [30., 100., 120., 120.] },
                Text { text: "42".into(), rect: [125., 101., 160., 120.] },
                Text { text: "第二行".into(), rect: [30., 60., 160., 80.] },
            ],
        }]).unwrap();
        let (mut document, pages) = open(&pdf.save_snapshot().unwrap().0).unwrap();
        let expected = "original\nНомер 42\n第二行";
        assert_eq!(page_text(&mut document, 0, &pages).unwrap(), expected);
        assert_eq!(page_text(&mut document, 1, &pages).unwrap(), "untouched");

        // The resource still exists, but its page no longer paints it.
        let id = document.get_page_contents(pages[0]).pop().unwrap();
        document.get_object_mut(id).unwrap().as_stream_mut().unwrap().set_plain_content(b"Q\n".to_vec());
        assert_eq!(page_text(&mut document, 0, &pages).unwrap(), "original");
    }

    #[test]
    fn exports_page_text_in_the_chosen_order_and_compares_words() {
        let bytes = pdf(&["First page words", "Second page words"]);
        let (progress, cancel) = (AtomicUsize::new(0), AtomicBool::new(false));
        let document = LOPDF.rich_text(&bytes, &[1, 0], &progress, &cancel).unwrap();
        let text = String::from_utf8(text_export::encode(&document, text_export::Output::Text).unwrap()).unwrap();
        assert_eq!(text, "Second page words\u{c}First page words");
        assert_eq!(progress.load(Ordering::Relaxed), 2);
        assert!(LOPDF.rich_text(&bytes, &[2], &progress, &cancel).is_err());

        let changed = pdf(&["First page words", "Second sheet words"]);
        let a = LOPDF.positioned(&bytes, 2, &progress, &cancel).unwrap();
        let b = LOPDF.positioned(&changed, 2, &progress, &cancel).unwrap();
        let changes = comparison::compare(&a, &b, &cancel).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!((changes[0].page, changes[0].removed_text(), changes[0].added_text()), (1, "page".into(), "sheet".into()));
        assert!(LOPDF.rich_text(&bytes, &[0], &progress, &AtomicBool::new(true)).is_err());
    }
}
