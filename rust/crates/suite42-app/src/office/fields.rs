//! Address a paragraph, a sheet cell or a slide in a file. Indexes are zero-based.
use super::{presentation_create, presentation_fields, presentation_write, Result, SlideFields};
use doc42_core::rich::{ops, Block, Paragraph};
use edit42::{DocumentSession, Session};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OfficeField {
    #[serde(default)]
    pub count: u32,
    pub title: String,
    pub text: String,
    pub notes: String,
}

pub fn new_file(format: &str) -> Result<Vec<u8>> {
    match format {
        "pptx" | "odp" => presentation_create(r#"[{"title":"","body":"","notes":""}]"#, format),
        "xlsx" | "ods" | "csv" => Session::blank("spreadsheet")?.save(format, false),
        _ => Session::blank("document")?.save(format, false),
    }
}

fn paragraphs(doc: &DocumentSession) -> Result<impl Iterator<Item = &Paragraph>> {
    if let Some(reason) = doc.read_only_reason() {
        return Err(reason.into());
    }
    Ok(doc
        .document()
        .state()
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Paragraph(p) => Some(p),
            _ => None,
        }))
}

pub fn read_field(bytes: &[u8], format: &str, index: usize, address: &str) -> Result<OfficeField> {
    if matches!(format, "pptx" | "odp") {
        let (count, fields) = presentation_fields(bytes, format, index)?;
        return Ok(OfficeField {
            count: count as u32,
            title: fields.title,
            text: fields.body,
            notes: fields.notes,
        });
    }
    let mut field = OfficeField::default();
    match Session::open(bytes, format)? {
        Session::Document(doc) => {
            let mut found = false;
            for (i, p) in paragraphs(&doc)?.enumerate() {
                field.count += 1;
                if i == index {
                    field.text = ops::text(p);
                    found = true;
                }
            }
            if !found {
                return Err("No editable paragraph".into());
            }
        }
        Session::Spreadsheet(_) if format == "xls" => return Err("This file is read-only".into()),
        Session::Spreadsheet(book) => {
            let (count, title, text) = book.cell_input(index, address)?;
            field.count = count as u32;
            field.title = title;
            field.text = text;
        }
    }
    Ok(field)
}

pub fn write_field(
    bytes: &[u8],
    format: &str,
    index: usize,
    address: &str,
    field: OfficeField,
) -> Result<Vec<u8>> {
    if matches!(format, "pptx" | "odp") {
        return presentation_write(
            bytes,
            format,
            index,
            SlideFields {
                title: field.title,
                body: field.text,
                notes: field.notes,
            },
        );
    }
    let mut session = Session::open(bytes, format)?;
    let command = match &session {
        Session::Document(doc) => {
            let p = paragraphs(doc)?.nth(index).ok_or("No such paragraph")?;
            let before = ops::text(p);
            if before == field.text {
                return Ok(bytes.to_vec());
            }
            let (range, replacement) = ops::text_delta(&before, &field.text);
            json!({"command":"insert_text","at":{"id":p.id,"offset":before[..range.start].chars().count()},
                "to":{"id":p.id,"offset":before[..range.end].chars().count()},"text":replacement})
        }
        Session::Spreadsheet(_) => {
            json!({"command":"set_cells","sheet":index,"range":address,"values":[[field.text]]})
        }
    };
    session.apply_value(command)?;
    session.save(format, false)
}
