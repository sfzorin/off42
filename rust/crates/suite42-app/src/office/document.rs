use super::json_string;
use super::Result;
use doc42_core::rich::RichDocument;
use serde_json::json;

pub use edit42::document_format;

/// Converts a document between doc42 formats. The core refuses conversions that would lose content the target
/// cannot carry (bookmarks, tables of contents, plain text from formatted documents, and the opaque Word or
/// OpenDocument package parts it keeps for same-format saves). With `drop_package_parts` the caller accepts
/// losing only those opaque package parts (unknown styles, settings, embedded extras); every other check stays.
pub fn document_convert(
    bytes: &[u8],
    from: &str,
    to: &str,
    drop_package_parts: bool,
) -> Result<Vec<u8>> {
    let document =
        RichDocument::decode(bytes, document_format(from)?).map_err(|e| e.to_string())?;
    edit42::encode_document(&document, document_format(to)?, drop_package_parts)
}

fn read(bytes: &[u8], from: &str) -> Result<RichDocument> {
    RichDocument::decode(bytes, document_format(from)?).map_err(|e| e.to_string())
}

fn preview(document: &RichDocument) -> Result<String> {
    let html = document.html_preview().map_err(|e| e.to_string())?;
    String::from_utf8(html).map_err(|e| e.to_string())
}

/// A read-only HTML rendering. Strict export rules still apply to document_convert.
pub fn document_html(bytes: &[u8], from: &str) -> Result<String> {
    preview(&read(bytes, from)?)
}

/// Compute both values from the same decoded document for mobile viewers.
pub fn document_preview(bytes: &[u8], from: &str) -> Result<(String, String)> {
    let document = read(bytes, from)?;
    Ok((preview(&document)?, statistics(&document)))
}

pub fn document_info(bytes: &[u8], from: &str) -> Result<String> {
    Ok(statistics(&read(bytes, from)?))
}

fn statistics(document: &RichDocument) -> String {
    let s = document.statistics();
    json_string(&json!({
        "words": s.words,
        "characters": s.characters,
        "charactersWithoutSpaces": s.characters_without_spaces,
        "paragraphs": s.paragraphs,
    }))
}
