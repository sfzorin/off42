//! The Windows menu bar and accelerators from the suite's one menu/shortcut table (`suite42_app::menus`).
//!
//! Windows 11 rules: File, Edit, View, Insert, Format, the app's menus, Window, Help; Alt mnemonics on the top-level
//! titles (underlined only while Alt is held, the system default); F12 Save As, Ctrl+W closes the window, Alt+F4
//! exits, F5 starts a slide show, F11 is full screen, Ctrl+Y redoes. The portable part (which host command a table
//! entry runs, the menu text, the virtual-key codes) is unit-tested; the HMENU building lives in `native.rs`.
use suite42_app::menus::{Entry, Key, Os, Shortcut, Standard, Target};

/// Host command ids for table entries the Win32 host carries out itself (outside the apps' 10..62000 range).
pub const CLOSE_WINDOW: u16 = 65479;
pub const CUT: u16 = 65478;
pub const COPY: u16 = 65477;
pub const PASTE: u16 = 65476;
pub const SELECT_ALL: u16 = 65475;
pub const FULL_SCREEN: u16 = 65474;
pub const KEYBOARD_SHORTCUTS: u16 = 65473;
pub const NEW_FROM_TEMPLATE: u16 = 65466;
pub const REVERT: u16 = 65465;
pub const PROPERTIES: u16 = 65464;
pub const TOGGLE_INSPECTOR: u16 = 65463;
pub const ZOOM_IN: u16 = 65462;
pub const ZOOM_OUT: u16 = 65461;
pub const ACTUAL_SIZE: u16 = 65460;
pub const SETTINGS: u16 = 65459;

/// The host's existing command ids for the table's standard commands (`native.rs` owns them).
#[derive(Clone, Copy, Debug)]
pub struct HostIds {
    pub new: u16,
    pub new_window: u16,
    pub open: u16,
    pub save: u16,
    pub save_as: u16,
    pub exit: u16,
    pub undo: u16,
    pub redo: u16,
    pub find: u16,
    pub replace: u16,
    pub about: u16,
    pub toggle_sidebar: u16,
    pub toggle_toolbar: u16,
    pub toggle_status: u16,
}

/// The command id a table entry runs on Windows; `None` leaves the entry out (the host has no such command yet).
pub fn command_id(target: &Target, ids: &HostIds) -> Option<u16> {
    let id = match target {
        Target::App(id) => return Some(*id),
        Target::Standard(s) => match s {
            Standard::New => ids.new,
            Standard::NewWindow => ids.new_window,
            Standard::Open => ids.open,
            Standard::CloseWindow => CLOSE_WINDOW,
            Standard::Save => ids.save,
            Standard::SaveAs => ids.save_as,
            Standard::Quit => ids.exit,
            Standard::Undo => ids.undo,
            Standard::Redo => ids.redo,
            Standard::Cut => CUT,
            Standard::Copy => COPY,
            Standard::Paste => PASTE,
            Standard::SelectAll => SELECT_ALL,
            Standard::Find => ids.find,
            Standard::Replace => ids.replace,
            Standard::ToggleSidebar => ids.toggle_sidebar,
            Standard::ToggleToolStrip => ids.toggle_toolbar,
            Standard::ToggleStatusBar => ids.toggle_status,
            Standard::FullScreen => FULL_SCREEN,
            Standard::KeyboardShortcuts => KEYBOARD_SHORTCUTS,
            Standard::About => ids.about,
            Standard::NewFromTemplate => NEW_FROM_TEMPLATE,
            Standard::RevertToSaved => REVERT,
            Standard::Properties => PROPERTIES,
            Standard::ToggleInspector => TOGGLE_INSPECTOR,
            Standard::ZoomIn => ZOOM_IN,
            Standard::ZoomOut => ZOOM_OUT,
            Standard::ActualSize => ACTUAL_SIZE,
            Standard::Settings => SETTINGS,
            // Page Setup is the app's own command (DOC42, XLS42); Print, the slide show and Scan are app commands
            // the table already names; Open Recent is a submenu.
            Standard::OpenRecent | Standard::PageSetup | Standard::Print | Standard::SlideShow | Standard::Scan => return None,
        },
    };
    Some(id)
}

/// A top-level menu title with its Alt mnemonic.
pub fn top_title(title: &str) -> String {
    match title {
        "File" => "&File".into(),
        "Edit" => "&Edit".into(),
        "View" => "&View".into(),
        "Insert" => "&Insert".into(),
        "Format" => "F&ormat".into(),
        "Window" => "&Window".into(),
        "Help" => "&Help".into(),
        other => other.into(),
    }
}

/// The item text before translation: the title, then a tab and the Windows key label.
pub fn item_text(title: &str, shortcut: Option<Shortcut>) -> (String, Option<String>) {
    (title.to_string(), shortcut.map(|s| s.label(Os::Windows)))
}

/// Accelerator flags (FVIRTKEY 1, FSHIFT 4, FCONTROL 8, FALT 16) and the virtual-key code of a table shortcut.
/// `None` for keys the focused control handles itself (Escape) and for clipboard keys, which stay with edit
/// controls and the grid.
pub fn accelerator(shortcut: Shortcut) -> Option<(u8, u16)> {
    let mut flags = 1u8;
    if shortcut.shift {
        flags |= 4;
    }
    if shortcut.command || shortcut.control {
        flags |= 8;
    }
    if shortcut.alt {
        flags |= 16;
    }
    let key = match shortcut.key {
        Key::Char(c) if c.is_ascii_alphanumeric() => c.to_ascii_uppercase() as u16,
        Key::Char('/') => 0xBF,
        Key::Char('[') => 0xDB,
        Key::Char(']') => 0xDD,
        Key::Char(_) => return None,
        Key::F(n) if (1..=24).contains(&n) => 0x70 + u16::from(n) - 1,
        Key::F(_) => return None,
        Key::Plus => 0xBB,
        Key::Minus => 0xBD,
        Key::Comma => 0xBC,
        Key::Period => 0xBE,
        Key::Question => {
            flags |= 4;
            0xBF
        }
        Key::Escape => return None,
    };
    Some((flags, key))
}

/// Every (flags, key, command) accelerator of the menu bar, first come first served for a repeated key.
pub fn accelerators(entries: &[Entry], ids: &HostIds) -> Vec<(u8, u16, u16)> {
    let mut out: Vec<(u8, u16, u16)> = Vec::new();
    let mut add = |shortcut: Option<Shortcut>, target: &Target| {
        let Some(shortcut) = shortcut else { return };
        if matches!(target, Target::Standard(Standard::Cut | Standard::Copy | Standard::Paste | Standard::SelectAll)) {
            return;
        }
        let (Some((flags, key)), Some(id)) = (accelerator(shortcut), command_id(target, ids)) else { return };
        if !out.iter().any(|a| a.0 == flags && a.1 == key) {
            out.push((flags, key, id));
        }
    };
    fn walk(entries: &[Entry], add: &mut dyn FnMut(Option<Shortcut>, &Target)) {
        for entry in entries {
            match entry {
                Entry::Item { target, shortcut, .. } => add(*shortcut, target),
                Entry::Submenu { entries, .. } => walk(entries, add),
                _ => {}
            }
        }
    }
    walk(entries, &mut add);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use suite42_app::menus::{menu_bar, HostCommands};

    const IDS: HostIds = HostIds {
        new: 9,
        new_window: 65506,
        open: 1,
        save: 2,
        save_as: 65507,
        exit: 3,
        undo: 4,
        redo: 5,
        find: 7,
        replace: 8,
        about: 6,
        toggle_sidebar: 65503,
        toggle_toolbar: 65502,
        toggle_status: 65501,
    };

    struct Doc;
    impl suite42_app::App for Doc {
        fn name(&self) -> &'static str {
            "DOC42"
        }
        fn extension(&self) -> &'static str {
            "txt"
        }
        fn format_name(&self) -> &'static str {
            "Text"
        }
        fn actions(&self) -> &'static [(u16, &'static str)] {
            &[(10, "Add &Row")]
        }
        fn supports_new(&self) -> bool {
            true
        }
        fn items(&self) -> Vec<String> {
            vec![]
        }
        fn text(&self) -> String {
            String::new()
        }
        fn status(&self) -> String {
            String::new()
        }
        fn dirty(&self) -> bool {
            false
        }
        fn can_undo(&self) -> bool {
            false
        }
        fn can_redo(&self) -> bool {
            false
        }
        fn open(&mut self, _: &std::path::Path) -> Result<(), String> {
            Ok(())
        }
        fn save(&mut self, _: &std::path::Path) -> Result<(), String> {
            Ok(())
        }
        fn edit(&mut self, _: String) -> Result<(), String> {
            Ok(())
        }
        fn select(&mut self, _: usize) {}
        fn action(&mut self, _: u16) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn windows_keys_follow_the_approved_table() {
        let menus = menu_bar(&Doc, &HostCommands::default(), Os::Windows);
        let all: Vec<Entry> = menus.iter().flat_map(|m| m.entries.clone()).collect();
        let acc = accelerators(&all, &IDS);
        let has = |flags: u8, key: u16, id: u16| acc.iter().any(|a| *a == (flags, key, id));
        assert!(has(1, 0x7B, IDS.save_as), "F12 is Save As: {acc:?}");
        assert!(has(9, b'W' as u16, CLOSE_WINDOW), "Ctrl+W closes the window");
        assert!(has(17, 0x73, IDS.exit), "Alt+F4 exits");
        assert!(has(1, 0x7A, FULL_SCREEN), "F11 is full screen");
        assert!(has(9, b'Y' as u16, IDS.redo), "Ctrl+Y redoes");
        assert!(has(9, b'S' as u16, IDS.save));
        assert!(!acc.iter().any(|a| a.2 == COPY || a.2 == PASTE), "clipboard keys stay with the focused control");
        let titles: Vec<&str> = menus.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(titles.first(), Some(&"File"));
        assert_eq!(titles.last(), Some(&"Help"));
        assert!(titles.contains(&"Window"));
        assert_eq!(top_title("Format"), "F&ormat");
    }

    #[test]
    fn labels_and_keys() {
        assert_eq!(item_text("Save As…", Standard::SaveAs.shortcut(Os::Windows)).1.as_deref(), Some("F12"));
        assert_eq!(accelerator(Shortcut::parse("Ctrl+Shift+N").unwrap()), Some((13, b'N' as u16)));
        assert_eq!(accelerator(Shortcut::parse("F5").unwrap()), Some((1, 0x74)));
        assert_eq!(command_id(&Target::Standard(Standard::ToggleInspector), &IDS), Some(TOGGLE_INSPECTOR));
        assert_eq!(command_id(&Target::Standard(Standard::PageSetup), &IDS), None, "the app's own Page Setup command");
        assert_eq!(command_id(&Target::App(41), &IDS), Some(41));
    }
}
