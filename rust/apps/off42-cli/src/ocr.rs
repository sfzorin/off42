#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod pdf;

#[cfg(target_os = "macos")]
pub(super) use macos::recognize;
#[cfg(target_os = "macos")]
pub(super) use pdf::recognize_pdf;

#[cfg(target_os = "macos")]
fn read_input(path: &std::path::Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    use std::{fs, io::Read};
    let fail = |error| format!("{}: {error}", path.display());
    let regular_file = || format!("{}: expected a regular file", path.display());
    if !fs::metadata(path).map_err(fail)?.is_file() {
        return Err(regular_file());
    }
    let file = fs::File::open(path).map_err(fail)?;
    let metadata = file.metadata().map_err(fail)?;
    let too_large = || {
        format!(
            "{}: OCR input exceeds {} MiB",
            path.display(),
            max_bytes / (1024 * 1024)
        )
    };
    if !metadata.is_file() {
        return Err(regular_file());
    }
    if metadata.len() > max_bytes {
        return Err(too_large());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    if bytes.len() as u64 > max_bytes {
        return Err(too_large());
    }
    Ok(bytes)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn recognize(_: &std::path::Path) -> Result<String, String> {
    Err("Image OCR requires macOS and Apple Vision".into())
}

#[cfg(not(target_os = "macos"))]
pub(super) fn recognize_pdf(
    _: &std::path::Path,
    _: &std::path::Path,
    _: Option<&str>,
) -> Result<(), String> {
    Err("PDF OCR requires macOS and Apple Vision".into())
}
