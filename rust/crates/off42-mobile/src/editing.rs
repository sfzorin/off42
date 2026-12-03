use crate::{api, core, invalid, FileKind, Result};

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
    let format = match kind {
        FileKind::Document => "docx",
        FileKind::Spreadsheet => "xlsx",
        FileKind::Presentation => "pptx",
        _ => return Err(invalid("Choose an existing file")),
    };
    core(api::new_file(format))
}

#[uniffi::export]
pub fn office_read(
    bytes: Vec<u8>,
    ext: String,
    index: u32,
    address: String,
) -> Result<OfficeField> {
    let f = core(api::read_field(
        &bytes,
        &crate::extension_of(&ext),
        index as usize,
        &address,
    ))?;
    Ok(OfficeField {
        count: f.count,
        title: f.title,
        text: f.text,
        notes: f.notes,
    })
}

#[uniffi::export]
pub fn office_write(
    bytes: Vec<u8>,
    ext: String,
    index: u32,
    address: String,
    field: OfficeField,
) -> Result<Vec<u8>> {
    core(api::write_field(
        &bytes,
        &crate::extension_of(&ext),
        index as usize,
        &address,
        api::OfficeField {
            count: field.count,
            title: field.title,
            text: field.text,
            notes: field.notes,
        },
    ))
}
