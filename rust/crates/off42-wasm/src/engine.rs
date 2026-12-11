//! Engine calls the web editors share with the mobile apps (off42-mobile `engine.rs`): the complete format of a
//! cell in an edit session, pictures drawn into PDF page content (not annotations), new blank PDFs and images, and
//! searchable PDFs from scans whose text the host recognised. Plain functions are tested natively; the JavaScript
//! exports sit in `js`, which only builds for wasm32.

use crate::{with_session, Result};
use serde::Deserialize;
use serde_json::Value;

/// The format of one cell of an open workbook session as JSON (edit42 `CellFormat`: `numberFormat`, `decimals`,
/// `thousands`, `negativeRed`, `bold`, `italic`, `underline`, `font`, `fontSize`, `color`, `fill`, `borderTop`,
/// `borderRight`, `borderBottom`, `borderLeft`, `align`, `valign`, `wrap`). `sheet` is 0-based; negative for the
/// active sheet.
pub fn edit_cell_format(id: u32, sheet: i32, address: &str) -> Result<String> {
    with_session(id, |s| match s {
        edit42::Session::Spreadsheet(book) => {
            let format = book.cell_format(usize::try_from(sheet).ok(), address)?;
            serde_json::to_string(&format).map_err(|e| e.to_string())
        }
        edit42::Session::Document(_) => Err("Cell formats are for workbooks".into()),
    })
}

/// Gives every cell of `range` exactly the format (JSON as `edit_cell_format` returns; missing keys take their
/// defaults) as one Undo step; returns whether anything changed.
pub fn edit_set_cell_format(id: u32, sheet: i32, range: &str, format: &str) -> Result<bool> {
    let format: edit42::CellFormat = serde_json::from_str(format).map_err(|e| format!("Invalid cell format: {e}"))?;
    with_session(id, |s| match s {
        edit42::Session::Spreadsheet(book) => book.set_cell_format(usize::try_from(sheet).ok(), range, &format),
        edit42::Session::Document(_) => Err("Cell formats are for workbooks".into()),
    })
}

/// The number format code a cell format writes: `code` with decimals, thousands separator and red negatives.
pub fn number_format_code(code: &str, decimals: u8, thousands: bool, negative_red: bool) -> String {
    edit42::compose_number_format(code, decimals, thousands, negative_red)
}

/// A new PDF of `pages` empty pages; `size` "A4", "Letter", "A5 landscape", ... or "WIDTHxHEIGHT" in points.
pub fn pdf_blank(pages: u32, size: &str) -> Result<Vec<u8>> {
    let (w, h) = pdf42_core::paper_size(size).ok_or_else(|| format!("Unknown page size {size}"))?;
    pdf42_core::blank_pdf(pages as usize, w, h)
}

fn rgba(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    use image::ImageDecoder;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| format!("Invalid image: {e}"))?;
    let mut decoder = reader.into_decoder().map_err(|e| format!("Invalid image: {e}"))?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder).map_err(|e| format!("Invalid image: {e}"))?;
    picture.apply_orientation(orientation);
    let picture = picture.into_rgba8();
    Ok((picture.width(), picture.height(), picture.into_raw()))
}

/// Draws a PNG or JPEG picture into the content of page `page` (0-based) at `x`, `y` (bottom left) sized
/// `width` × `height` PDF points of the unrotated page; it reads upright on rotated pages. The bytes come from
/// `pdfSave`; open the result again to keep editing.
pub fn pdf_place_image(pdf: &[u8], page: u32, x: f64, y: f64, width: f64, height: f64, picture: &[u8]) -> Result<Vec<u8>> {
    let (w, h, pixels) = rgba(picture)?;
    pdf42_core::place_image(pdf, page as usize, [x, y, x + width, y + height], w, h, &pixels)
}

/// A PNG of `width` × `height` filled with `background` ("#RRGGBB", "" for white, "transparent").
pub fn image_blank(width: u32, height: u32, background: &str) -> Result<Vec<u8>> {
    if !(1..=16384).contains(&width) || !(1..=16384).contains(&height) || u64::from(width) * u64::from(height) > 100_000_000 {
        return Err("Enter an image size of 1 to 16,384 pixels per side".into());
    }
    let background = background.trim();
    let fill = if background.eq_ignore_ascii_case("transparent") {
        [0, 0, 0, 0]
    } else if background.is_empty() {
        [255; 4]
    } else {
        let hex = background.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok());
        let n = hex.ok_or_else(|| format!("Invalid colour {background}: use #RRGGBB"))?;
        [(n >> 16) as u8, (n >> 8) as u8, n as u8, 255]
    };
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(width, height, image::Rgba(fill))
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScanWord {
    text: String,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScanPage {
    /// Length in bytes of this page's PNG/JPEG inside `data` (pages follow one another).
    length: usize,
    #[serde(default)]
    dpi: u32,
    #[serde(default)]
    words: Vec<ScanWord>,
}

/// A searchable PDF from page images and recognised words. `request` is JSON
/// `{"pages": [{"length": bytes, "dpi": 150, "words": [{"text", "x", "y", "width", "height"}]}], "jpegQuality": 0}`
/// (pixel boxes, origin top left; quality 1–100 stores JPEG pages, 0 lossless); `data` is the page images one after
/// another.
pub fn scan_pdf_with_text(request: &str, data: &[u8]) -> Result<Vec<u8>> {
    let request: Value = serde_json::from_str(request).map_err(|e| format!("Invalid scan request: {e}"))?;
    let pages: Vec<ScanPage> = serde_json::from_value(request.get("pages").cloned().unwrap_or(Value::Null))
        .map_err(|e| format!("Invalid scan pages: {e}"))?;
    if pages.is_empty() {
        return Err("Select a page to save".into());
    }
    let quality = request.get("jpegQuality").and_then(Value::as_u64).unwrap_or(0).min(100) as u8;
    let mut at = 0usize;
    let mut converted = Vec::with_capacity(pages.len());
    for (i, page) in pages.into_iter().enumerate() {
        let end = at.checked_add(page.length).filter(|e| *e <= data.len()).ok_or("Scan page lengths exceed the data")?;
        let (width, height, pixels) = rgba(&data[at..end])?;
        at = end;
        let dpi = if page.dpi == 0 { 150 } else { page.dpi };
        converted.push(scn42_core::Page {
            id: i as u64 + 1,
            ocr_language: "und".into(),
            width,
            height,
            dpi_x: dpi,
            dpi_y: dpi,
            pixels: pixels.into(),
            words: page
                .words
                .into_iter()
                .map(|w| scn42_core::OcrWord { text: w.text, x: w.x, y: w.y, width: w.width, height: w.height })
                .collect::<Vec<_>>()
                .into(),
        });
    }
    let raster = if quality == 0 { scn42_core::PdfRaster::Lossless } else { scn42_core::PdfRaster::Jpeg { dpi: 300, quality } };
    scn42_core::searchable_pdf(&converted, scn42_core::PdfExportOptions { raster, searchable: true, compress_streams: true })
}

#[cfg(target_arch = "wasm32")]
mod js {
    use wasm_bindgen::prelude::*;
    type JsResult<T> = std::result::Result<T, JsError>;
    fn js<T>(r: crate::Result<T>) -> JsResult<T> {
        r.map_err(|e| JsError::new(&e))
    }

    #[wasm_bindgen(js_name = editCellFormat)]
    pub fn edit_cell_format(id: u32, sheet: i32, address: &str) -> JsResult<String> {
        js(super::edit_cell_format(id, sheet, address))
    }
    #[wasm_bindgen(js_name = editSetCellFormat)]
    pub fn edit_set_cell_format(id: u32, sheet: i32, range: &str, format: &str) -> JsResult<bool> {
        js(super::edit_set_cell_format(id, sheet, range, format))
    }
    #[wasm_bindgen(js_name = numberFormatCode)]
    pub fn number_format_code(code: &str, decimals: u8, thousands: bool, negative_red: bool) -> String {
        super::number_format_code(code, decimals, thousands, negative_red)
    }
    #[wasm_bindgen(js_name = pdfBlank)]
    pub fn pdf_blank(pages: u32, size: &str) -> JsResult<Vec<u8>> {
        js(super::pdf_blank(pages, size))
    }
    #[wasm_bindgen(js_name = pdfPlaceImage)]
    pub fn pdf_place_image(pdf: &[u8], page: u32, x: f64, y: f64, width: f64, height: f64, picture: &[u8]) -> JsResult<Vec<u8>> {
        js(super::pdf_place_image(pdf, page, x, y, width, height, picture))
    }
    #[wasm_bindgen(js_name = imageBlank)]
    pub fn image_blank(width: u32, height: u32, background: &str) -> JsResult<Vec<u8>> {
        js(super::image_blank(width, height, background))
    }
    #[wasm_bindgen(js_name = scanPdfWithText)]
    pub fn scan_pdf_with_text(request: &str, data: &[u8]) -> JsResult<Vec<u8>> {
        js(super::scan_pdf_with_text(request, data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        image_blank(w, h, "#202020").unwrap()
    }

    #[test]
    fn cell_formats_in_web_sessions_round_trip() {
        let id = crate::edit_new("spreadsheet").unwrap();
        let mut format: Value = serde_json::from_str(&edit_cell_format(id, -1, "B2").unwrap()).unwrap();
        assert_eq!(format["bold"], false);
        format["bold"] = true.into();
        format["thousands"] = true.into();
        format["decimals"] = 1.into();
        format["borderBottom"] = true.into();
        assert!(edit_set_cell_format(id, 0, "A1:B2", &format.to_string()).unwrap());
        let saved = crate::edit_save(id, "xlsx", false).unwrap();
        let reopened = crate::edit_open(&saved, "xlsx").unwrap();
        let read: Value = serde_json::from_str(&edit_cell_format(reopened, 0, "B2").unwrap()).unwrap();
        assert_eq!((read["bold"].clone(), read["numberFormat"].clone(), read["borderBottom"].clone()), (true.into(), "#,##0.0".into(), true.into()));
        assert!(edit_set_cell_format(id, 0, "A1", r#"{"align":"diagonal"}"#).is_err());
        assert_eq!(number_format_code("", 2, false, false), "0.00");
        crate::edit_close(id);
        crate::edit_close(reopened);
        let doc = crate::edit_new("document").unwrap();
        assert!(edit_cell_format(doc, 0, "A1").is_err());
        crate::edit_close(doc);
    }

    #[test]
    fn blank_files_pictures_in_page_content_and_scans() {
        let pdf = pdf_blank(1, "A4").unwrap();
        let placed = pdf_place_image(&pdf, 0, 50.0, 60.0, 100.0, 40.0, &png(10, 4)).unwrap();
        let doc = lopdf::Document::load_mem(&placed).unwrap();
        let content = String::from_utf8(doc.get_page_content(doc.get_pages()[&1])).unwrap();
        assert!(content.contains("100.0000 0.0000 0.0000 40.0000 50.0000 60.0000 cm"), "{content}");
        assert!(pdf_blank(1, "nope").is_err());
        assert_eq!(image::load_from_memory(&image_blank(3, 2, "").unwrap()).unwrap().into_rgba8().get_pixel(2, 1).0, [255; 4]);

        let (a, b) = (png(200, 100), png(100, 100));
        let mut data = a.clone();
        data.extend_from_slice(&b);
        let request = serde_json::json!({ "pages": [
            { "length": a.len(), "dpi": 100, "words": [{ "text": "Hello", "x": 10, "y": 10, "width": 50, "height": 10 }] },
            { "length": b.len() },
        ] });
        let scan = scan_pdf_with_text(&request.to_string(), &data).unwrap();
        let doc = lopdf::Document::load_mem(&scan).unwrap();
        assert_eq!(doc.get_pages().len(), 2);
        assert!(doc.extract_text(&[1]).unwrap().contains("Hello"));
        assert!(scan_pdf_with_text(&request.to_string(), &a).is_err(), "lengths beyond the data");
    }
}
