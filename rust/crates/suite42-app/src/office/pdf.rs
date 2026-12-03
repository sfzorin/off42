use super::json_string;
use super::Result;
use pdf42_core::{PdfDocument, PdfOpenProbe};
use serde_json::{json, Value};

pub fn pdf_page_output(bytes: &[u8], index: usize, extract: bool) -> Result<Vec<u8>> {
    let mut doc = PdfDocument::open_bytes(bytes)?;
    if !doc.allows_changes() {
        return Err("This PDF is read-only".into());
    }
    if index >= doc.page_count() {
        return Err("No such PDF page".into());
    }
    if extract {
        return doc.prepare_page_extraction()?.extract(&[index]);
    }
    doc.rotate(index, 90)?;
    Ok(doc.save_snapshot()?.0)
}

/// What pdf42 reads from a PDF, as JSON: page count, metadata, bookmarks, attachments and form fields.
/// Encrypted PDFs report `{encrypted: true}` only.
pub fn pdf_info(bytes: &[u8]) -> Result<String> {
    let doc: PdfDocument = match PdfDocument::probe_open_bytes(bytes)? {
        PdfOpenProbe::Ready(doc) => doc,
        PdfOpenProbe::PasswordRequired => return Ok(json_string(&json!({ "encrypted": true }))),
    };
    let mut metadata = serde_json::Map::new();
    for key in [
        "Title", "Author", "Subject", "Keywords", "Creator", "Producer",
    ] {
        if let Some(value) = doc.metadata(key)? {
            metadata.insert(key.into(), value.into());
        }
    }
    let fields: Vec<Value> = doc
        .form_fields()
        .into_iter()
        .map(|(name, kind, value)| json!({"name": name, "kind": kind, "value": value}))
        .collect();
    Ok(json_string(&json!({
        "encrypted": false,
        "editable": doc.allows_changes(),
        "pages": doc.page_count(),
        "metadata": metadata,
        "bookmarks": doc.bookmarks().unwrap_or_default(),
        "attachments": doc.attachments().unwrap_or_default(),
        "formFields": fields,
    })))
}
