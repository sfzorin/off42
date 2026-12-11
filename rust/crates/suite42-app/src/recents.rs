//! Local recent document paths. No document content or cloud synchronization.
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::{Path, PathBuf},
};
pub const LIMIT: usize = 10;
const MAX_BYTES: u64 = 512 * 1024;
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recent {
    version: u8,
    paths: Vec<PathBuf>,
}
fn location(app: &str) -> Option<PathBuf> {
    if app.is_empty() || app.len() > 32 || !app.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    Some(
        crate::storage::local_data()?
            .join("Recent Documents")
            .join(format!("{app}.json")),
    )
}
fn valid(path: &Path) -> bool {
    path.is_absolute()
        && path.as_os_str().len() <= 32767
        && !path.to_string_lossy().contains(['\0', '\r', '\n', '\t'])
}
fn read_at(location: &Path) -> Vec<PathBuf> {
    let data = (|| -> Option<Recent> {
        let file = std::fs::File::open(location).ok()?;
        let mut data = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut data).ok()?;
        if data.len() as u64 > MAX_BYTES {
            return None;
        }
        serde_json::from_slice(&data).ok()
    })();
    let Some(data) = data.filter(|d| d.version == 1 && d.paths.len() <= LIMIT) else {
        return vec![];
    };
    if !data.paths.iter().all(|p| valid(p)) {
        return vec![];
    }
    data.paths
}
pub fn load(app: &str) -> Vec<PathBuf> {
    location(app).map(|p| read_at(&p)).unwrap_or_default()
}
fn write_at(location: &Path, paths: Vec<PathBuf>) -> Result<(), String> {
    std::fs::create_dir_all(location.parent().ok_or("Invalid recent documents path")?)
        .map_err(|e| e.to_string())?;
    let identity = if location.exists() {
        Some(suite42_core::session::FileIdentity::read(location).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let main = serde_json::to_vec(&Recent { version: 1, paths }).map_err(|e| e.to_string())?;
    suite42_core::session::publish_bundle(
        location,
        &suite42_core::session::SaveBundle {
            main,
            sidecars: vec![],
        },
        identity.as_ref(),
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}
fn remember_at(location: &Path, path: &Path) -> Result<(), String> {
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(path)
    };
    if !valid(&path) {
        return Err("Invalid recent document path".into());
    }
    let mut paths = read_at(location);
    paths.retain(|previous| {
        #[cfg(windows)]
        {
            !previous
                .to_string_lossy()
                .eq_ignore_ascii_case(&path.to_string_lossy())
        }
        #[cfg(not(windows))]
        {
            previous != &path
        }
    });
    paths.insert(0, path);
    paths.truncate(LIMIT);
    write_at(location, paths)
}
pub fn remember(app: &str, path: &Path) -> Result<(), String> {
    remember_at(
        &location(app).ok_or("Recent documents directory unavailable")?,
        path,
    )
}
pub fn clear(app: &str) -> Result<(), String> {
    write_at(
        &location(app).ok_or("Recent documents directory unavailable")?,
        vec![],
    )
}
/// Pinned documents of the start window, kept apart from the recent list (whose stored format stays as it is) and
/// listed first. Pins survive the recent list's limit.
pub const PIN_LIMIT: usize = 50;
fn pins_location(app: &str) -> Option<PathBuf> {
    location(app).map(|recent| recent.with_file_name(format!("{app}.pinned.json")))
}
fn read_pins_at(location: &Path) -> Vec<PathBuf> {
    let mut pins = read_at_limit(location, PIN_LIMIT);
    pins.truncate(PIN_LIMIT);
    pins
}
fn read_at_limit(location: &Path, limit: usize) -> Vec<PathBuf> {
    let data = (|| -> Option<Recent> {
        let file = std::fs::File::open(location).ok()?;
        let mut data = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut data).ok()?;
        if data.len() as u64 > MAX_BYTES {
            return None;
        }
        serde_json::from_slice(&data).ok()
    })();
    match data.filter(|d| d.version == 1 && d.paths.len() <= limit) {
        Some(d) if d.paths.iter().all(|p| valid(p)) => d.paths,
        _ => vec![],
    }
}
/// The app's pinned documents, most recently pinned first.
pub fn load_pinned(app: &str) -> Vec<PathBuf> {
    pins_location(app).map(|p| read_pins_at(&p)).unwrap_or_default()
}
fn set_pinned_at(location: &Path, path: &Path, pinned: bool) -> Result<Vec<PathBuf>, String> {
    if !valid(path) {
        return Err("Invalid recent document path".into());
    }
    let mut pins = read_pins_at(location);
    pins.retain(|p| p != path);
    if pinned {
        pins.insert(0, path.to_owned());
        pins.truncate(PIN_LIMIT);
    }
    write_at(location, pins.clone())?;
    Ok(pins)
}
/// Pin or unpin a document; returns the new pinned list.
pub fn set_pinned(app: &str, path: &Path, pinned: bool) -> Result<Vec<PathBuf>, String> {
    set_pinned_at(&pins_location(app).ok_or("Recent documents directory unavailable")?, path, pinned)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stored_recent_documents_format_is_pinned() {
        let directory = tempfile::tempdir().unwrap();
        let preferences = directory.path().join("DOC42.json");
        let document = directory.path().join("report.docx");
        write_at(&preferences, vec![document.clone()]).unwrap();
        assert_eq!(
            std::fs::read_to_string(&preferences).unwrap(),
            format!(r#"{{"version":1,"paths":[{}]}}"#, serde_json::to_string(&document).unwrap())
        );
        assert_eq!(read_at(&preferences), [document]);
    }
    #[test]
    fn paths_round_trip_deduplicate_and_keep_only_the_latest_ten() {
        let directory = tempfile::tempdir().unwrap();
        let preferences = directory.path().join("prefs/recent.json");
        for index in 0..12 {
            remember_at(
                &preferences,
                &directory.path().join(format!("плата & {index}.docx")),
            )
            .unwrap();
        }
        let paths = read_at(&preferences);
        assert_eq!(paths.len(), 10);
        assert!(paths[0].ends_with("плата & 11.docx"));
        let last = paths.last().unwrap().clone();
        remember_at(&preferences, &last).unwrap();
        let reordered = read_at(&preferences);
        assert_eq!(reordered[0], last);
        assert_eq!(reordered.len(), 10);
        write_at(&preferences, vec![]).unwrap();
        assert!(read_at(&preferences).is_empty());
    }
    #[test]
    fn pins_are_stored_apart_from_the_recent_list() {
        let directory = tempfile::tempdir().unwrap();
        let pins = directory.path().join("DOC42.pinned.json");
        let a = directory.path().join("a.docx");
        let b = directory.path().join("b.docx");
        assert_eq!(set_pinned_at(&pins, &a, true).unwrap(), [a.clone()]);
        assert_eq!(set_pinned_at(&pins, &b, true).unwrap(), [b.clone(), a.clone()]);
        assert_eq!(set_pinned_at(&pins, &a, false).unwrap(), [b.clone()]);
        assert_eq!(read_pins_at(&pins), [b.clone()]);
        assert_eq!(
            std::fs::read_to_string(&pins).unwrap(),
            format!(r#"{{"version":1,"paths":[{}]}}"#, serde_json::to_string(&b).unwrap())
        );
        assert!(set_pinned_at(&pins, Path::new("relative.docx"), true).is_err());
        assert_eq!(pins_location("DOC42").map(|p| p.file_name().unwrap().to_owned()), Some("DOC42.pinned.json".into()));
    }
    #[test]
    fn malformed_oversized_and_relative_preferences_are_ignored() {
        let directory = tempfile::tempdir().unwrap();
        let preferences = directory.path().join("recent.json");
        for bytes in [
            b"broken".to_vec(),
            br#"{"version":2,"paths":[]}"#.to_vec(),
            br#"{"version":1,"paths":["relative.docx"]}"#.to_vec(),
            vec![b' '; MAX_BYTES as usize + 1],
        ] {
            std::fs::write(&preferences, bytes).unwrap();
            assert!(read_at(&preferences).is_empty());
        }
        assert!(location("../other").is_none());
    }
}
