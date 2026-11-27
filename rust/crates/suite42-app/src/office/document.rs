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

/// HTML preview of a document (the doc42 HTML encoder, without the retained package parts that only a
/// same-format save could keep). Hosts should show it without scripts.
pub fn document_html(bytes: &[u8], from: &str) -> Result<String> {
    String::from_utf8(document_convert(bytes, from, "html", true)?).map_err(|e| e.to_string())
}

/// Word, character and paragraph counts as JSON (doc42 statistics).
pub fn document_info(bytes: &[u8], from: &str) -> Result<String> {
    let document =
        RichDocument::decode(bytes, document_format(from)?).map_err(|e| e.to_string())?;
    let s = document.statistics();
    Ok(json_string(&json!({
        "words": s.words,
        "characters": s.characters,
        "charactersWithoutSpaces": s.characters_without_spaces,
        "paragraphs": s.paragraphs,
    })))
}
