//! JavaScript exports (wasm32 only). Byte arrays are `Uint8Array`; JSON results are strings; errors throw.

use wasm_bindgen::prelude::*;

type JsResult<T> = std::result::Result<T, JsError>;

fn js<T>(result: crate::Result<T>) -> JsResult<T> {
    result.map_err(|e| JsError::new(&e))
}

#[wasm_bindgen(js_name = version)]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").into()
}

/// Document formats the engine opens: docx, doc (Word 97–2003, read only), odt, rtf, epub, md, html, txt, doc42.
#[wasm_bindgen(js_name = documentOpenFormats)]
pub fn document_open_formats() -> Vec<String> {
    crate::DOCUMENT_OPEN_FORMATS.iter().map(|f| f.to_string()).collect()
}

/// Document formats the engine writes: docx, odt, rtf, epub, md, html, txt, doc42 (and PDF via `documentPdf`).
#[wasm_bindgen(js_name = documentSaveFormats)]
pub fn document_save_formats() -> Vec<String> {
    crate::DOCUMENT_SAVE_FORMATS.iter().map(|f| f.to_string()).collect()
}

/// Whether a document can be saved in its own format ("doc" cannot: save it as "docx").
#[wasm_bindgen(js_name = documentWritable)]
pub fn document_writable(format: &str) -> bool {
    crate::document_writable(format)
}

#[wasm_bindgen(js_name = documentConvert)]
pub fn document_convert(bytes: &[u8], from: &str, to: &str, drop_package_parts: bool) -> JsResult<Vec<u8>> {
    js(crate::document_convert(bytes, from, to, drop_package_parts))
}

/// A document (docx, odt, rtf, doc42, md, html, txt) as a paginated PDF laid out as DOC42 prints it.
#[wasm_bindgen(js_name = documentPdf)]
pub fn document_pdf(bytes: &[u8], from: &str, title: &str) -> JsResult<Vec<u8>> {
    js(crate::document_pdf(bytes, from, title))
}

#[wasm_bindgen(js_name = documentHtml)]
pub fn document_html(bytes: &[u8], from: &str) -> JsResult<String> {
    js(crate::document_html(bytes, from))
}

#[wasm_bindgen(js_name = documentInfo)]
pub fn document_info(bytes: &[u8], from: &str) -> JsResult<String> {
    js(crate::document_info(bytes, from))
}

#[wasm_bindgen(js_name = spreadsheetJson)]
pub fn spreadsheet_json(bytes: &[u8], kind: &str, max_rows: usize, max_cols: usize) -> JsResult<String> {
    js(crate::spreadsheet_json(bytes, kind, max_rows, max_cols))
}

#[wasm_bindgen(js_name = spreadsheetConvert)]
pub fn spreadsheet_convert(bytes: &[u8], from: &str, to: &str) -> JsResult<Vec<u8>> {
    js(crate::spreadsheet_convert(bytes, from, to))
}

#[wasm_bindgen(js_name = spreadsheetValuesCsv)]
pub fn spreadsheet_values_csv(bytes: &[u8], from: &str, sheet: usize) -> JsResult<Vec<u8>> {
    js(crate::spreadsheet_values_csv(bytes, from, sheet))
}

#[wasm_bindgen(js_name = editNew)]
pub fn edit_new(kind: &str) -> JsResult<u32> {
    js(crate::edit_new(kind))
}

#[wasm_bindgen(js_name = editOpen)]
pub fn edit_open(bytes: &[u8], format: &str) -> JsResult<u32> {
    js(crate::edit_open(bytes, format))
}

#[wasm_bindgen(js_name = editApply)]
pub fn edit_apply(id: u32, request: &str) -> JsResult<String> {
    js(crate::edit_apply(id, request))
}

#[wasm_bindgen(js_name = editUndo)]
pub fn edit_undo(id: u32) -> JsResult<String> {
    js(crate::edit_undo(id))
}

#[wasm_bindgen(js_name = editRedo)]
pub fn edit_redo(id: u32) -> JsResult<String> {
    js(crate::edit_redo(id))
}

#[wasm_bindgen(js_name = editSnapshot)]
pub fn edit_snapshot(id: u32, options: &str) -> JsResult<String> {
    js(crate::edit_snapshot(id, options))
}

#[wasm_bindgen(js_name = editSave)]
pub fn edit_save(id: u32, format: &str, drop_package_parts: bool) -> JsResult<Vec<u8>> {
    js(crate::edit_save(id, format, drop_package_parts))
}

/// The edited document of a session as a paginated PDF (the session is not marked saved).
#[wasm_bindgen(js_name = editPdf)]
pub fn edit_pdf(id: u32, title: &str) -> JsResult<Vec<u8>> {
    js(crate::edit_pdf(id, title))
}

/// The fonts a document needs to print as written, as JSON: `{"families": [{"name", "substitute", "substituteName",
/// "bold", "italic", "available"}], "scripts": [{"id", "name", "web", "available"}]}`. Fetch what is missing from
/// the app's own `fonts/suite/` (by `substitute`) and `fonts/scripts/` (by `web`) and pass it to `registerFont`.
#[wasm_bindgen(js_name = documentFontNeeds)]
pub fn document_font_needs(bytes: &[u8], from: &str) -> JsResult<String> {
    js(crate::document_font_needs(bytes, from))
}

/// The fonts the edited document of a session needs to print (JSON as `documentFontNeeds`).
#[wasm_bindgen(js_name = editFontNeeds)]
pub fn edit_font_needs(id: u32) -> JsResult<String> {
    js(crate::edit_font_needs(id))
}

/// Adds a TrueType/OpenType font (or collection) for PDF export; returns its family names.
#[wasm_bindgen(js_name = registerFont)]
pub fn register_font(bytes: Vec<u8>) -> JsResult<Vec<String>> {
    js(crate::register_font(bytes))
}

/// Families of the fonts added with `registerFont`.
#[wasm_bindgen(js_name = registeredFonts)]
pub fn registered_fonts() -> Vec<String> {
    crate::registered_fonts()
}

/// Adds a picture that Markdown and HTML documents use by relative path, for the next `documentPdfWith`.
#[wasm_bindgen(js_name = addPdfResource)]
pub fn add_pdf_resource(path: &str, bytes: Vec<u8>) {
    crate::add_pdf_resource(path, bytes)
}

#[wasm_bindgen(js_name = clearPdfResources)]
pub fn clear_pdf_resources() {
    crate::clear_pdf_resources()
}

/// A document as a paginated PDF with options JSON (`title`, `author`, `fileName`, `date` "YYYY-MM-DD", `time`
/// "HH:MM"; DATE fields print `date`) and the pictures added with `addPdfResource`.
#[wasm_bindgen(js_name = documentPdfWith)]
pub fn document_pdf_with(bytes: &[u8], from: &str, options: &str) -> JsResult<Vec<u8>> {
    js(crate::document_pdf_with_options(bytes, from, options))
}

/// The edited document of a session as a paginated PDF with options JSON (see `documentPdfWith`).
#[wasm_bindgen(js_name = editPdfWith)]
pub fn edit_pdf_with(id: u32, options: &str) -> JsResult<Vec<u8>> {
    js(crate::edit_pdf_with(id, options))
}

/// A workbook (xlsx, ods, xls, csv) as the PDF XLS42 prints (page setup, print area, fit to page, charts).
/// `options` is JSON `{"allSheets": bool, "sheet": index | "name", "charts": bool}` or empty (`sheet`: one sheet by
/// 0-based position or name; also accepted by `editPdfWith` for spreadsheet sessions).
#[wasm_bindgen(js_name = spreadsheetPdf)]
pub fn spreadsheet_pdf(bytes: &[u8], from: &str, options: &str) -> JsResult<Vec<u8>> {
    js(crate::spreadsheet_pdf(bytes, from, options))
}

/// A presentation (pptx, odp) as a PDF. `options` is JSON `{"layout": "slides" | "notes" | "handouts",
/// "handouts": 1 | 2 | 3 | 4 | 6 | 9, "hidden": bool}` or empty.
#[wasm_bindgen(js_name = presentationPdf)]
pub fn presentation_pdf(bytes: &[u8], from: &str, options: &str) -> JsResult<Vec<u8>> {
    js(crate::presentation_pdf(bytes, from, options))
}

#[wasm_bindgen(js_name = editMarkSaved)]
pub fn edit_mark_saved(id: u32) -> JsResult<()> {
    js(crate::edit_mark_saved(id))
}

/// Image ids are passed as numbers (paragraph and image ids stay far below 2^53).
#[wasm_bindgen(js_name = editImage)]
pub fn edit_image(id: u32, image: f64) -> JsResult<Vec<u8>> {
    js(crate::edit_image(id, image as u64))
}

#[wasm_bindgen(js_name = editClose)]
pub fn edit_close(id: u32) {
    crate::edit_close(id)
}

#[wasm_bindgen(js_name = presentationOutline)]
pub fn presentation_outline(bytes: &[u8], from: &str) -> JsResult<String> {
    js(crate::presentation_outline(bytes, from))
}

#[wasm_bindgen(js_name = presentationFields)]
pub fn presentation_fields(bytes: &[u8], format: &str, index: usize) -> JsResult<String> {
    js(crate::media::presentation_fields(bytes, format, index).and_then(|(_, fields)|
        serde_json::to_string(&fields).map_err(|e| e.to_string())))
}

#[wasm_bindgen(js_name = presentationWrite)]
pub fn presentation_write(bytes: &[u8], format: &str, index: usize, fields: &str) -> JsResult<Vec<u8>> {
    js(serde_json::from_str(fields).map_err(|e| e.to_string()).and_then(|value|
        crate::media::presentation_write(bytes, format, index, value)))
}

#[wasm_bindgen(js_name = presentationConvert)]
pub fn presentation_convert(bytes: &[u8], from: &str, to: &str) -> JsResult<Vec<u8>> {
    js(crate::presentation_convert(bytes, from, to))
}

#[wasm_bindgen(js_name = pdfInfo)]
pub fn pdf_info(bytes: &[u8]) -> JsResult<String> {
    js(crate::pdf_info(bytes))
}


#[wasm_bindgen(js_name = barcodePng)]
pub fn barcode_png(format: &str, value: &str, width_mm: f64) -> JsResult<Vec<u8>> {
    js(crate::barcode_png(format, value, width_mm))
}

#[wasm_bindgen(js_name = barcodeSvg)]
pub fn barcode_svg(format: &str, value: &str, width_mm: f64, caption: bool) -> JsResult<String> {
    js(crate::barcode_svg(format, value, width_mm, caption))
}

#[wasm_bindgen(js_name = labelStocks)]
pub fn label_stocks() -> JsResult<String> {
    js(crate::label_stocks())
}

#[wasm_bindgen(js_name = labelSheetPdf)]
pub fn label_sheet_pdf(request: &str) -> JsResult<Vec<u8>> {
    js(crate::label_sheet_pdf(request))
}

#[wasm_bindgen(js_name = productMarks)]
pub fn product_marks(language: &str) -> JsResult<String> {
    js(crate::product_marks(language))
}

#[wasm_bindgen(js_name = productMarkSvg)]
pub fn product_mark_svg(id: &str, width_mm: f64) -> JsResult<String> {
    js(crate::product_mark_svg(id, width_mm))
}

#[wasm_bindgen(js_name = productMarkPng)]
pub fn product_mark_png(id: &str, width_mm: f64) -> JsResult<Vec<u8>> {
    js(crate::product_mark_png(id, width_mm))
}

#[wasm_bindgen(js_name = signatureOptions)]
pub fn signature_options() -> String {
    crate::signature_options()
}

#[wasm_bindgen(js_name = signatureDesigns)]
pub fn signature_designs(count: usize, form: u8, seed: &str) -> JsResult<String> {
    js(crate::signature_designs(count, form, seed))
}

#[wasm_bindgen(js_name = signaturePng)]
pub fn signature_png(name: &str, design: &str, impression: &str, ink: &str, pen: u8, pixel_height: f64) -> JsResult<Vec<u8>> {
    js(crate::signature_png(name, design, impression, ink, pen, pixel_height))
}

#[wasm_bindgen(js_name = stampTemplates)]
pub fn stamp_templates(language: &str) -> String {
    crate::stamp_templates(language)
}

#[wasm_bindgen(js_name = stampPng)]
pub fn stamp_png(template: &str, values: &str, ink: &str, impression: &str, pixel_scale: f64) -> JsResult<Vec<u8>> {
    js(crate::stamp_png(template, values, ink, impression, pixel_scale))
}

#[wasm_bindgen(js_name = presentationCreate)]
pub fn presentation_create(slides: &str, format: &str) -> JsResult<Vec<u8>> {
    js(crate::media::presentation_create(slides, format))
}
#[wasm_bindgen(js_name = imageSaveFormats)]
pub fn image_save_formats() -> Vec<String> {
    suite42_app::office::RASTER_SAVE_FORMATS.iter().map(|s| s.to_string()).collect()
}
#[wasm_bindgen(js_name = imageOpen)]
pub fn image_open(bytes: &[u8]) -> JsResult<u32> { js(crate::media::image_open(bytes)) }
#[wasm_bindgen(js_name = imageEdit)]
pub fn image_edit(id: u32, action: &str) -> JsResult<String> { js(crate::media::image_edit(id, action)) }
#[wasm_bindgen(js_name = imageSave)]
pub fn image_save(id: u32, format: &str, mark: bool) -> JsResult<Vec<u8>> { js(crate::media::image_save(id, format, mark)) }
#[wasm_bindgen(js_name = imageClose)]
pub fn image_close(id: u32) { crate::media::image_close(id); }

#[wasm_bindgen(js_name = editFork)]
pub fn edit_fork(id: u32) -> JsResult<u32> { js(crate::edit_fork(id)) }

/// Hands a fetched LBL42 font to the engine (`labelCall("neededFonts")` says which files a label needs).
#[wasm_bindgen(js_name = labelRegisterFont)]
pub fn label_register_font(id: &str, regular: Vec<u8>, bold: Option<Vec<u8>>) -> JsResult<bool> {
    js(label42::fonts::register(id, regular, bold).map(|_| true))
}

/// Hands a fetched Noto file for a script the label fonts lack (`labelCall("neededScripts")` names script and file).
#[wasm_bindgen(js_name = labelRegisterScriptFont)]
pub fn label_register_script_font(script: &str, data: Vec<u8>) -> JsResult<bool> {
    js(label42::scripts::register(script, data).map(|_| true))
}

#[wasm_bindgen(js_name = labelCall)]
pub fn label_call(name: &str, request: &str) -> JsResult<String> {
    js(crate::label_call(name, request))
}

// Text files: Markdown/HTML edited as their own text, plain text and source code. Positions are UTF-16.

#[wasm_bindgen(js_name = markupOpen)]
pub fn markup_open(bytes: &[u8], kind: &str) -> JsResult<u32> { js(crate::markup_open(bytes, kind)) }
#[wasm_bindgen(js_name = markupInfo)]
pub fn markup_info(id: u32) -> JsResult<String> { js(crate::markup_info(id)) }
#[wasm_bindgen(js_name = markupBlocks)]
pub fn markup_blocks(id: u32) -> JsResult<String> { js(crate::markup_blocks(id)) }
#[wasm_bindgen(js_name = markupText)]
pub fn markup_text(id: u32) -> JsResult<String> { js(crate::markup_text(id)) }
#[wasm_bindgen(js_name = markupSource)]
pub fn markup_source(id: u32) -> JsResult<String> { js(crate::markup_source(id)) }
#[wasm_bindgen(js_name = markupApply)]
pub fn markup_apply(id: u32, command: &str) -> JsResult<String> { js(crate::markup_apply(id, command)) }
#[wasm_bindgen(js_name = markupSave)]
pub fn markup_save(id: u32) -> JsResult<Vec<u8>> { js(crate::markup_save(id)) }
#[wasm_bindgen(js_name = markupClose)]
pub fn markup_close(id: u32) { crate::markup_close(id) }

#[wasm_bindgen(js_name = sourceOpen)]
pub fn source_open(bytes: &[u8], file_name: Option<String>) -> JsResult<String> { js(crate::source_open(bytes, file_name.as_deref())) }
#[wasm_bindgen(js_name = sourceSave)]
pub fn source_save(text: &str, meta: &str) -> JsResult<Vec<u8>> { js(crate::source_save(text, meta)) }
#[wasm_bindgen(js_name = sourceIsSourceFile)]
pub fn source_is_source_file(name: &str) -> bool { crate::source_is_source_file(name) }
#[wasm_bindgen(js_name = sourceDetect)]
pub fn source_detect(file_name: Option<String>, text: &str) -> String { crate::source_detect(file_name.as_deref(), text) }
#[wasm_bindgen(js_name = sourceLanguages)]
pub fn source_languages() -> String { crate::source_languages() }
#[wasm_bindgen(js_name = sourceTokens)]
pub fn source_tokens(text: &str, language: &str) -> String { crate::source_tokens(text, language) }
#[wasm_bindgen(js_name = sourceNewline)]
pub fn source_newline(text: &str, from: usize, to: usize, language: &str, indent_unit: &str) -> String {
    crate::source_newline(text, from, to, language, indent_unit)
}
#[wasm_bindgen(js_name = sourceShift)]
pub fn source_shift(text: &str, from: usize, to: usize, right: bool, indent_unit: &str) -> String {
    crate::source_shift(text, from, to, right, indent_unit)
}
#[wasm_bindgen(js_name = sourceTab)]
pub fn source_tab(text: &str, from: usize, to: usize, indent_unit: &str) -> String { crate::source_tab(text, from, to, indent_unit) }
#[wasm_bindgen(js_name = sourceComment)]
pub fn source_comment(text: &str, from: usize, to: usize, language: &str) -> String { crate::source_comment(text, from, to, language) }
#[wasm_bindgen(js_name = sourceIndentUnit)]
pub fn source_indent_unit(text: &str, language: &str) -> String { crate::source_indent_unit(text, language) }
