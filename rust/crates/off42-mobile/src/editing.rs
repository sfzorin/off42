use crate::{api, core, invalid, FileKind, Result};
use edit42::Session;
use serde_json::{json, Value};

/// The edit sheet works on one paragraph, cell or slide at a time. Its index is zero-based.
#[derive(uniffi::Record, Clone, Debug)]
pub struct OfficeField {
    pub count: u32,
    pub title: String,
    pub text: String,
    pub notes: String,
}

#[uniffi::export]
pub fn office_blank(kind: FileKind) -> Result<Vec<u8>> {
    match kind {
        FileKind::Document => core(core(Session::blank("document"))?.save("docx", false)),
        FileKind::Spreadsheet => core(core(Session::blank("spreadsheet"))?.save("xlsx", false)),
        FileKind::Presentation => core(api::media::presentation_create(
            r#"[{"title":"","body":"","notes":""}]"#,
            "pptx",
        )),
        FileKind::Image | FileKind::Pdf => Err(invalid("Choose an existing file")),
    }
}

fn paragraphs(doc: &Session) -> Result<Vec<(u64, String)>> {
    let snapshot: Value = crate::parse(&core(doc.snapshot(""))?)?;
    if snapshot["editable"] != true {
        return Err(invalid("This document is read-only"));
    }
    let blocks = snapshot["blocks"]
        .as_array()
        .ok_or_else(|| invalid("Missing document blocks"))?;
    Ok(blocks
        .iter()
        .filter(|b| b["type"] == "paragraph")
        .map(|b| {
            let text = b["runs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|r| r["text"].as_str())
                .collect();
            (b["id"].as_u64().expect("paragraph ID"), text)
        })
        .collect())
}

#[uniffi::export]
pub fn office_read(
    bytes: Vec<u8>,
    ext: String,
    index: u32,
    address: String,
) -> Result<OfficeField> {
    let i = index as usize;
    let mut field = OfficeField {
        count: 0,
        title: String::new(),
        text: String::new(),
        notes: String::new(),
    };
    match crate::file_kind(ext.clone()) {
        Some(FileKind::Document) => {
            let paragraphs = paragraphs(&core(Session::open(&bytes, &ext))?)?;
            field.count = paragraphs.len() as u32;
            field.text = paragraphs
                .get(i)
                .ok_or_else(|| invalid("No editable paragraph"))?
                .1
                .clone();
        }
        Some(FileKind::Spreadsheet) if ext != "xls" => {
            let mut book = core(api::spreadsheet_open(&bytes, &ext))?;
            let sheets = book.sheets();
            let (sheet, name) = sheets.get(i).ok_or_else(|| invalid("No such sheet"))?;
            core(book.select_sheet(*sheet).map_err(|e| e.to_string()))?;
            let (row, col) = core(edit42::cell_ref(&address))?;
            field.count = sheets.len() as u32;
            field.title = name.clone();
            field.text = book.cell(row, col).unwrap_or_default().into();
        }
        Some(FileKind::Presentation) => {
            let (count, v) = core(api::media::presentation_fields(&bytes, &ext, i))?;
            field = OfficeField {
                count: count as u32,
                title: v.title,
                text: v.body,
                notes: v.notes,
            };
        }
        _ => return Err(invalid("This file is read-only")),
    }
    Ok(field)
}

#[uniffi::export]
pub fn office_write(
    bytes: Vec<u8>,
    ext: String,
    index: u32,
    address: String,
    field: OfficeField,
) -> Result<Vec<u8>> {
    let mut doc = match crate::file_kind(ext.clone()) {
        Some(FileKind::Presentation) => {
            return core(api::media::presentation_write(
                &bytes,
                &ext,
                index as usize,
                api::media::SlideFields {
                    title: field.title,
                    body: field.text,
                    notes: field.notes,
                },
            ))
        }
        Some(FileKind::Document | FileKind::Spreadsheet) if ext != "xls" => {
            core(Session::open(&bytes, &ext))?
        }
        _ => return Err(invalid("This file is read-only")),
    };
    let command = match &doc {
        Session::Document(_) => {
            let paragraphs = paragraphs(&doc)?;
            let (id, before) = paragraphs
                .get(index as usize)
                .ok_or_else(|| invalid("No such paragraph"))?;
            if before == &field.text {
                return Ok(bytes);
            }
            // Keep formatting on runs outside the actual replacement. Positions count Unicode scalar values.
            let prefix = before
                .chars()
                .zip(field.text.chars())
                .take_while(|(a, b)| a == b)
                .count();
            let old: Vec<_> = before.chars().skip(prefix).collect();
            let new: Vec<_> = field.text.chars().skip(prefix).collect();
            let suffix = old
                .iter()
                .rev()
                .zip(new.iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            let text: String = new[..new.len() - suffix].iter().collect();
            json!({"command":"insert_text","at":{"id":id,"offset":prefix},
                "to":{"id":id,"offset":prefix+old.len()-suffix},"text":text})
        }
        Session::Spreadsheet(_) => {
            core(edit42::cell_ref(&address))?;
            json!({"command":"set_cells","sheet":index,"range":address,"values":[[field.text]]})
        }
    };
    core(doc.apply_value(command))?;
    core(doc.save(&ext, false))
}
