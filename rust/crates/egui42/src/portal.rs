//! XDG desktop portal client (Linux): the system file chooser (`org.freedesktop.portal.FileChooser`) and the
//! system print dialog with preview (`org.freedesktop.portal.Print`). Calls block, so the host runs them on a
//! worker thread and polls for the answer each frame. When no portal answers (no session bus, no
//! xdg-desktop-portal, or `OFF42_NO_PORTAL` set) the host falls back to its own dialogs.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const OBJECT: &str = "/org/freedesktop/portal/desktop";

/// A file type in the chooser: its name and glob patterns (`*.pdf`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub name: String,
    pub patterns: Vec<String>,
}

/// What the chooser returned: the path and the index of the file type the person chose, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub path: PathBuf,
    pub filter: Option<usize>,
}

/// Whether the portal is to be tried at all.
pub fn enabled() -> bool {
    std::env::var_os("OFF42_NO_PORTAL").is_none() && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
}

fn token() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(1);
    format!("off42_{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// The request object the portal will answer on: `/org/freedesktop/portal/desktop/request/SENDER/TOKEN`.
fn request_path(connection: &Connection, token: &str) -> Result<OwnedObjectPath, String> {
    let sender = connection.unique_name().ok_or("no unique bus name")?.as_str().trim_start_matches(':').replace('.', "_");
    OwnedObjectPath::try_from(format!("{OBJECT}/request/{sender}/{token}")).map_err(|e| e.to_string())
}

/// Call a portal method that answers through a Request object and wait for its Response.
/// `None` when the person cancelled.
fn request(
    connection: &Connection,
    interface: &str,
    method: &str,
    body: &(impl zbus::export::serde::Serialize + zbus::zvariant::DynamicType),
    token: &str,
) -> Result<Option<HashMap<String, OwnedValue>>, String> {
    let path = request_path(connection, token)?;
    // Subscribe before calling so a fast answer is not missed.
    let proxy = Proxy::new(connection, DESTINATION, path, "org.freedesktop.portal.Request").map_err(|e| e.to_string())?;
    let mut responses = proxy.receive_signal("Response").map_err(|e| e.to_string())?;
    connection.call_method(Some(DESTINATION), OBJECT, Some(interface), method, body).map_err(|e| e.to_string())?;
    let message = responses.next().ok_or("the portal closed the request")?;
    let (code, results): (u32, HashMap<String, OwnedValue>) = message.body().deserialize().map_err(|e| e.to_string())?;
    match code {
        0 => Ok(Some(results)),
        1 => Ok(None),
        _ => Err("the portal could not complete the request".into()),
    }
}

fn filter_value(filter: &Filter) -> (String, Vec<(u32, String)>) {
    (filter.name.clone(), filter.patterns.iter().map(|p| (0u32, p.clone())).collect())
}

/// Decode a `file://` URI into a path.
pub fn uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.find('/').map(|i| &rest[i..])?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

fn chosen(results: &HashMap<String, OwnedValue>, filters: &[Filter]) -> Option<Chosen> {
    let uris: Vec<String> = results.get("uris").and_then(|v| Vec::<String>::try_from(v.try_clone().ok()?).ok())?;
    let path = uri_path(uris.first()?)?;
    let filter = results
        .get("current_filter")
        .and_then(|v| <(String, Vec<(u32, String)>)>::try_from(v.try_clone().ok()?).ok())
        .and_then(|(name, _)| filters.iter().position(|f| f.name == name));
    Some(Chosen { path, filter })
}

fn folder_bytes(folder: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    let mut bytes = folder.as_os_str().as_bytes().to_vec();
    bytes.push(0);
    bytes
}

/// The system "Open" chooser. `directory` picks a folder instead of a file.
pub fn open_file(title: &str, filters: &[Filter], folder: Option<&Path>, directory: bool) -> Result<Option<Chosen>, String> {
    let connection = Connection::session().map_err(|e| e.to_string())?;
    let token = token();
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(token.clone()));
    options.insert("modal", Value::from(true));
    if directory {
        options.insert("directory", Value::from(true));
    }
    if !filters.is_empty() {
        options.insert("filters", Value::from(filters.iter().map(filter_value).collect::<Vec<_>>()));
    }
    if let Some(folder) = folder {
        options.insert("current_folder", Value::from(folder_bytes(folder)));
    }
    let results = request(&connection, "org.freedesktop.portal.FileChooser", "OpenFile", &("", title, options), &token)?;
    Ok(results.and_then(|r| chosen(&r, filters)))
}

/// The system "Save" chooser with one file type per format; `current` is the format chosen first.
pub fn save_file(title: &str, name: &str, folder: Option<&Path>, filters: &[Filter], current: usize) -> Result<Option<Chosen>, String> {
    let connection = Connection::session().map_err(|e| e.to_string())?;
    let token = token();
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(token.clone()));
    options.insert("modal", Value::from(true));
    options.insert("current_name", Value::from(name.to_string()));
    if !filters.is_empty() {
        options.insert("filters", Value::from(filters.iter().map(filter_value).collect::<Vec<_>>()));
        if let Some(filter) = filters.get(current) {
            options.insert("current_filter", Value::from(filter_value(filter)));
        }
    }
    if let Some(folder) = folder {
        options.insert("current_folder", Value::from(folder_bytes(folder)));
    }
    let results = request(&connection, "org.freedesktop.portal.FileChooser", "SaveFile", &("", title, options), &token)?;
    Ok(results.and_then(|r| chosen(&r, filters)))
}

/// The system print dialog (with its preview) for a finished PDF; `Ok(false)` when the person cancelled.
pub fn print_pdf(title: &str, pdf: &Path) -> Result<bool, String> {
    let connection = Connection::session().map_err(|e| e.to_string())?;
    let token = token();
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(token.clone()));
    options.insert("modal", Value::from(true));
    let empty: HashMap<&str, Value> = HashMap::new();
    let Some(prepared) =
        request(&connection, "org.freedesktop.portal.Print", "PreparePrint", &("", title, empty.clone(), empty.clone(), options), &token)?
    else {
        return Ok(false);
    };
    let print_token: u32 = prepared.get("token").and_then(|v| u32::try_from(v).ok()).ok_or("the print dialog returned no token")?;
    let file = std::fs::File::open(pdf).map_err(|e| e.to_string())?;
    let token = self::token();
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(token.clone()));
    options.insert("token", Value::from(print_token));
    let fd = zbus::zvariant::Fd::from(&file);
    Ok(request(&connection, "org.freedesktop.portal.Print", "Print", &("", title, fd, options), &token)?.is_some())
}

#[cfg(test)]
mod tests {
    #[test]
    fn file_uris_become_paths() {
        assert_eq!(super::uri_path("file:///home/a/My%20Report.pdf").unwrap(), std::path::PathBuf::from("/home/a/My Report.pdf"));
        assert_eq!(super::uri_path("file://localhost/tmp/x.txt").unwrap(), std::path::PathBuf::from("/tmp/x.txt"));
        assert!(super::uri_path("https://x").is_none());
    }
}
