use super::Result;
use label42::{Format as CodeFormat, Label, Stock, TechnicalElement};
use serde::{Deserialize, Serialize};

fn code_element(
    format: &str,
    value: &str,
    width_mm: f64,
    caption: bool,
) -> Result<TechnicalElement> {
    Ok(TechnicalElement {
        symbol_id: None,
        code_type: CodeFormat::parse(format)?,
        value: value.to_owned(),
        width_mm,
        caption,
    })
}

/// QR, Data Matrix, Code 128 or Aztec as a 300 dpi PNG.
pub fn barcode_png(format: &str, value: &str, width_mm: f64) -> Result<Vec<u8>> {
    label42::barcode_png(CodeFormat::parse(format)?, value, width_mm)
}

/// The same code as SVG (millimetre size), optionally with the value printed underneath.
pub fn barcode_svg(format: &str, value: &str, width_mm: f64, caption: bool) -> Result<String> {
    code_element(format, value, width_mm, caption)?.svg()
}

/// The built-in A4 label stocks as JSON.
pub fn label_stocks() -> Result<String> {
    serde_json::to_string(Stock::catalog()?).map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SheetRequest {
    /// A catalogue stock id, or "custom" with the custom dimensions below (mm).
    stock: String,
    #[serde(default)]
    width: f64,
    #[serde(default)]
    height: f64,
    #[serde(default)]
    gap_x: f64,
    #[serde(default)]
    gap_y: f64,
    #[serde(default)]
    first_slot: Option<usize>,
    /// "qr", "datamatrix", "code128", "aztec", or absent for text-only labels.
    #[serde(default)]
    code_format: Option<String>,
    labels: Vec<LabelRequest>,
}

#[derive(Deserialize)]
struct LabelRequest {
    text: String,
    #[serde(default)]
    code: Option<String>,
    #[serde(default = "one")]
    copies: usize,
}

fn one() -> usize {
    1
}

/// An A4 label sheet PDF. `request` is JSON: `{stock, width?, height?, gapX?, gapY?, firstSlot? (1-based), codeFormat?,
/// labels: [{text, code?, copies?}]}`.
pub fn label_sheet_pdf(request: &str) -> Result<Vec<u8>> {
    let request: SheetRequest = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let stock = if request.stock == "custom" {
        Stock::custom(request.width, request.height, request.gap_x, request.gap_y)?
    } else {
        Stock::catalog()?
            .iter()
            .find(|s| s.id == request.stock)
            .cloned()
            .ok_or_else(|| format!("Unknown label stock: {}", request.stock))?
    };
    let format = request
        .code_format
        .as_deref()
        .filter(|f| !f.is_empty())
        .map(CodeFormat::parse)
        .transpose()?;
    let labels: Vec<Label> = request
        .labels
        .into_iter()
        .map(|l| Label {
            text: l.text,
            code: l.code.filter(|c| !c.is_empty()),
            copies: l.copies,
        })
        .collect();
    label42::sheet_pdf_stock(&stock, request.first_slot.unwrap_or(1), format, &labels)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MarkInfo {
    id: &'static str,
    name: String,
    category: String,
    purpose: String,
    warning: Option<String>,
    raster: bool,
    unverified: bool,
    needs_number: bool,
}

/// The product mark catalogue (conformity, safety, environmental, ... marks) in a language (English fallback).
pub fn product_marks(language: &str) -> Result<String> {
    let marks: Vec<MarkInfo> = label42::symbols()
        .iter()
        .map(|s| MarkInfo {
            id: s.id,
            name: s.name_in(language),
            category: s.category_in(language),
            purpose: s.purpose_in(language),
            warning: s.warning_in(language),
            raster: s.raster,
            unverified: s.unverified,
            needs_number: s.needs_number,
        })
        .collect();
    serde_json::to_string(&marks).map_err(|e| e.to_string())
}

fn mark_element(id: &str, width_mm: f64) -> TechnicalElement {
    TechnicalElement {
        symbol_id: Some(id.into()),
        code_type: CodeFormat::Qr,
        value: String::new(),
        width_mm,
        caption: false,
    }
}

/// A product mark as SVG at the given width.
pub fn product_mark_svg(id: &str, width_mm: f64) -> Result<String> {
    mark_element(id, width_mm).svg()
}

/// A product mark as a 600 dpi PNG at the given width.
pub fn product_mark_png(id: &str, width_mm: f64) -> Result<Vec<u8>> {
    mark_element(id, width_mm).png()
}
