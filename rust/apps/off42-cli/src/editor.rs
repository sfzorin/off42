//! File I/O for the portable editing operations. A failure leaves both input and destination intact.
use super::{extension, read, Result};
use serde_json::Value;
use std::{
    io::{self, Read},
    path::Path,
};
use suite42_app::office;

mod saved_ids;

pub(super) fn run(args: &[&str]) -> Result<()> {
    match args {
        ["new", out] => {
            let out = Path::new(out);
            publish(out, &office::new_file(&extension(out))?)?;
        }
        ["field", "get", input, index, cell @ ..] => {
            let input = Path::new(input);
            let (index, cell) = position(index, cell)?;
            let field = office::read_field(&read(input)?, &extension(input), index, cell)?;
            out!(
                "{}",
                serde_json::to_string(&field).map_err(|e| e.to_string())?
            );
        }
        ["field", "set", input, out, index, cell @ ..] => {
            let (index, address) = position(index, cell)?;
            let (input, out, ext) = paths(input, out)?;
            let bytes = read(input)?;
            let changes = request()?;
            let changes = changes
                .as_object()
                .ok_or("Expected an object with the fields to change")?;
            let slides = matches!(ext.as_str(), "pptx" | "odp");
            let mut field = office::read_field(&bytes, &ext, index, address)?;
            for (key, value) in changes {
                let target = match key.as_str() {
                    "text" => &mut field.text,
                    "title" if slides => &mut field.title,
                    "notes" if slides => &mut field.notes,
                    _ => return Err(format!("Unknown or read-only field: {key}")),
                };
                *target = value
                    .as_str()
                    .ok_or("Field values must be strings")?
                    .to_owned();
            }
            publish(
                out,
                &office::write_field(&bytes, &ext, index, address, field)?,
            )?;
        }
        ["edit", input, out] => {
            let (input, out, ext) = paths(input, out)?;
            let bytes = read(input)?;
            let mut session = edit42::Session::open(&bytes, &ext)?;
            let mut result = session.apply_value(request()?)?;
            let output = if session.is_dirty() {
                let output = session.save(&ext, false)?;
                if let edit42::Session::Document(doc) = &session {
                    saved_ids::rebind(&mut result, doc, &ext, &output)?;
                }
                output
            } else {
                bytes
            };
            publish(out, &output)?;
            out!("{result}");
        }
        _ => return Err("See off42 --help for new, field get/set and edit".into()),
    }
    Ok(())
}

fn paths<'a>(input: &'a str, output: &'a str) -> Result<(&'a Path, &'a Path, String)> {
    let (input, output) = (Path::new(input), Path::new(output));
    let ext = extension(input);
    if ext != extension(output) {
        return Err("Choose the same file format, or use convert".into());
    }
    Ok((input, output, ext))
}

fn position<'a>(index: &str, address: &[&'a str]) -> Result<(usize, &'a str)> {
    let index = index
        .parse::<usize>()
        .map_err(|_| "INDEX must be a zero-based integer")?;
    match address {
        [] => Ok((index, "A1")),
        [cell] => Ok((index, cell)),
        _ => Err("Expected at most one cell address".into()),
    }
}

fn publish(path: &Path, bytes: &[u8]) -> Result<()> {
    suite42_core::write_new(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    super::wrote(path)
}

fn request() -> Result<Value> {
    const LIMIT: usize = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > LIMIT {
        return Err("JSON request exceeds 16 MiB".into());
    }
    serde_json::from_slice(&bytes).map_err(|e| format!("Invalid JSON on stdin: {e}"))
}
