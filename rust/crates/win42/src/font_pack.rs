//! The optional font pack (fonts42) on Windows: its files are added to GDI for this process only
//! (`AddFontResourceExW` with `FR_PRIVATE`), so library fonts such as Carlito or Inter draw by name, and a document
//! font Windows lacks draws with its library substitute instead of a GDI fallback.
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static REGISTERED: OnceLock<HashSet<String>> = OnceLock::new();

/// Where the pack is installed: `<off42 data>/fonts`, as on Linux (OFF42_FONTS_DIR overrides it).
pub fn dir() -> Option<PathBuf> {
    std::env::var_os("OFF42_FONTS_DIR")
        .map(PathBuf::from)
        .or_else(|| suite42_app::storage::local_data().map(|d| d.join("fonts")))
}

/// Adds the installed pack's faces to GDI once per process and returns the families that were added.
pub fn register() -> &'static HashSet<String> {
    REGISTERED.get_or_init(|| dir().map(|d| register_dir(&d)).unwrap_or_default())
}

fn register_dir(dir: &Path) -> HashSet<String> {
    let mut families = HashSet::new();
    for face in fonts42::pack::installed(dir) {
        if add_private(&face.path) {
            families.insert(face.family);
        }
    }
    families
}

#[cfg(windows)]
fn add_private(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Graphics::Gdi::{AddFontResourceExW, FR_PRIVATE};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe { AddFontResourceExW(wide.as_ptr(), FR_PRIVATE, std::ptr::null()) > 0 }
}

#[cfg(not(windows))]
fn add_private(path: &Path) -> bool {
    path.is_file()
}

/// The family GDI should be asked for to draw text set in `family`: the family itself when Windows has it, else
/// the pack family it resolves to (Calibri → Carlito) when that was registered, else the family unchanged.
pub fn family(family: &str) -> String {
    substitute(family, register(), installed).unwrap_or_else(|| family.to_string())
}

fn substitute(family: &str, registered: &HashSet<String>, installed: impl Fn(&str) -> bool) -> Option<String> {
    if registered.is_empty() || registered.contains(family) {
        return None;
    }
    let (info, _) = fonts42::resolve(family)?;
    (registered.contains(&info.name) && !installed(family)).then(|| info.name.clone())
}

/// Whether GDI has `family` itself rather than a fallback, remembered per name.
fn installed(family: &str) -> bool {
    static CACHE: std::sync::Mutex<Option<std::collections::HashMap<String, bool>>> = std::sync::Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    *cache.get_or_insert_with(Default::default).entry(family.to_lowercase()).or_insert_with(|| crate::system_font::has(family))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_document_fonts_draw_with_registered_pack_families() {
        let registered: HashSet<String> = ["Carlito", "Liberation Sans"].map(String::from).into();
        let none = |_: &str| false;
        assert_eq!(substitute("Calibri", &registered, none).as_deref(), Some("Carlito"));
        assert_eq!(substitute("Calibri Light", &registered, none).as_deref(), Some("Carlito"));
        assert_eq!(substitute("Arial", &registered, none).as_deref(), Some("Liberation Sans"));
        // Windows has the font: draw the original.
        assert_eq!(substitute("Calibri", &registered, |f| f == "Calibri"), None);
        // A pack family itself, an unknown font, or a substitute that was not registered: no change.
        assert_eq!(substitute("Carlito", &registered, none), None);
        assert_eq!(substitute("Wingdings", &registered, none), None);
        assert_eq!(substitute("Cambria", &registered, none), None);
        assert_eq!(substitute("Calibri", &HashSet::new(), none), None);
    }

    #[test]
    fn registering_a_folder_reports_the_pack_families() {
        let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fonts42/dist");
        if !dist.join("manifest.json").exists() {
            eprintln!("fonts42/dist not built: skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        fonts42::pack::install_from_dir(&dist, dir.path()).unwrap();
        let families = register_dir(dir.path());
        assert_eq!(families.len(), fonts42::catalogue().len());
        assert!(families.contains("Carlito") && families.contains("Liberation Sans"));
        assert!(register_dir(&dir.path().join("missing")).is_empty());
    }
}
