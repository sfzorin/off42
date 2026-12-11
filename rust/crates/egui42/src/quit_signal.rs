//! Quit for all windows of one app (Linux Ctrl+Q). Each window is its own process, so Quit leaves a time stamp in
//! the user's runtime folder; every window of the same app that started before it closes, asking about its own
//! unsaved changes. A window opened later is not affected.
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn location(app: &str) -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("off42").join(format!("{}.quit", app.to_ascii_lowercase()))
}

fn stamp(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}

/// Ask every running window of `app` to close.
pub(crate) fn send(app: &str) {
    let path = location(app);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, stamp(SystemTime::now()).to_string());
}

/// Whether a Quit was sent after `since` (and within the last minute, so a stale stamp never closes new windows).
pub(crate) fn received(app: &str, since: SystemTime) -> bool {
    let Ok(text) = std::fs::read_to_string(location(app)) else { return false };
    let Ok(sent) = text.trim().parse::<u128>() else { return false };
    let recent = stamp(SystemTime::now().checked_sub(Duration::from_secs(60)).unwrap_or(UNIX_EPOCH));
    sent > stamp(since) && sent > recent
}

#[cfg(test)]
mod tests {
    #[test]
    fn quit_reaches_windows_started_before_it_only() {
        let app = format!("TEST{}", std::process::id());
        let before = std::time::SystemTime::now();
        std::thread::sleep(std::time::Duration::from_millis(5));
        super::send(&app);
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(super::received(&app, before));
        assert!(!super::received(&app, std::time::SystemTime::now()), "a window opened after Quit stays");
        let _ = std::fs::remove_file(super::location(&app));
    }
}
