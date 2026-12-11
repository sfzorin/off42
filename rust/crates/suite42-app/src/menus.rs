//! One menu and shortcut table for the seven desktop editors.
//!
//! Every editor describes its commands once (`App::actions`, `App::view_actions`, `App::command_specs` and the
//! host's standard commands below); this module turns them into the menus and keys each system expects:
//!
//! * macOS and Windows: a menu bar `File · Edit · View · Insert · Format · <app menus> · Window · Help`, with groups
//!   divided by separators (Windows draws it in the title row);
//! * Linux (GNOME): the header bar's main menu ☰, which keeps the window and document commands at the top level and
//!   the remaining menus as submenus.
//!
//! The keys follow each system's rules (Save As is F12 on Windows and Ctrl+Shift+S on Linux; Quit is Alt+F4 and
//! Ctrl+Q; Redo is Ctrl+Y and Ctrl+Shift+Z). Titles are English sources for the hosts' catalogs.
use crate::App;

/// The system whose rules a host follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Os {
    Mac,
    Windows,
    Linux,
}

impl Os {
    /// The system this build runs on (Linux rules for every Unix other than macOS).
    pub fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
}

/// A key of a shortcut, independent of any toolkit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// An upper-case ASCII letter or a digit.
    Char(char),
    /// F1–F24.
    F(u8),
    Plus,
    Minus,
    Comma,
    Period,
    /// The `?` key (Shift+/ on most layouts).
    Question,
    Escape,
}

/// A key with modifiers. `command` is ⌘ on macOS and Ctrl elsewhere; `control` is the Mac's ^ (unused elsewhere).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
    pub control: bool,
    pub key: Key,
}

impl Shortcut {
    const fn key(key: Key) -> Self {
        Shortcut { command: false, shift: false, alt: false, control: false, key }
    }
    const fn cmd(c: char) -> Self {
        Shortcut { command: true, shift: false, alt: false, control: false, key: Key::Char(c) }
    }
    const fn cmd_shift(c: char) -> Self {
        Shortcut { command: true, shift: true, alt: false, control: false, key: Key::Char(c) }
    }
    const fn cmd_alt(c: char) -> Self {
        Shortcut { command: true, shift: false, alt: true, control: false, key: Key::Char(c) }
    }

    /// Parse an accelerator as the apps write it: `Ctrl+Shift+S`, `Ctrl+1`, `F5`, `Alt+F4`, `Ctrl++`.
    pub fn parse(text: &str) -> Option<Shortcut> {
        let mut shortcut = Shortcut::key(Key::Escape);
        let mut rest = text.trim();
        loop {
            let lower = rest.to_ascii_lowercase();
            let prefix = ["ctrl+", "cmd+", "shift+", "alt+"].into_iter().find(|p| lower.starts_with(p) && rest.len() > p.len());
            let Some(prefix) = prefix else { break };
            match prefix {
                "ctrl+" | "cmd+" => shortcut.command = true,
                "shift+" => shortcut.shift = true,
                _ => shortcut.alt = true,
            }
            rest = &rest[prefix.len()..];
        }
        shortcut.key = match rest {
            "+" | "=" => Key::Plus,
            "-" => Key::Minus,
            "," => Key::Comma,
            "." => Key::Period,
            "?" => Key::Question,
            "Esc" | "Escape" => Key::Escape,
            _ if rest.len() > 1 && rest.starts_with(['F', 'f']) => Key::F(rest[1..].parse().ok().filter(|n| (1..=24).contains(n))?),
            _ => {
                let mut chars = rest.chars();
                let c = chars.next()?.to_ascii_uppercase();
                if chars.next().is_some() || !c.is_ascii_alphanumeric() {
                    return None;
                }
                Key::Char(c)
            }
        };
        Some(shortcut)
    }

    /// How the system writes the shortcut in menus: `⇧⌘S` on macOS, `Ctrl+Shift+S` on Windows and Linux.
    pub fn label(self, os: Os) -> String {
        let key = match self.key {
            Key::Char(c) => c.to_string(),
            Key::F(n) => format!("F{n}"),
            Key::Plus => "+".into(),
            Key::Minus => "-".into(),
            Key::Comma => ",".into(),
            Key::Period => ".".into(),
            Key::Question => "?".into(),
            Key::Escape => if os == Os::Mac { "⎋".into() } else { "Esc".into() },
        };
        if os == Os::Mac {
            let mut out = String::new();
            for (on, glyph) in [(self.control, "^"), (self.alt, "⌥"), (self.shift, "⇧"), (self.command, "⌘")] {
                if on {
                    out.push_str(glyph);
                }
            }
            return out + &key;
        }
        let mut out = String::new();
        for (on, word) in [(self.command, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                out.push_str(word);
            }
        }
        out + &key
    }
}

/// Commands every editor's window has; the host carries them out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Standard {
    New,
    /// Linux: Ctrl+N opens a new window with a new document (GNOME); the current window stays.
    NewWindow,
    NewFromTemplate,
    Open,
    OpenRecent,
    CloseWindow,
    Save,
    SaveAs,
    RevertToSaved,
    PageSetup,
    Print,
    Properties,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    Replace,
    ToggleSidebar,
    ToggleToolStrip,
    ToggleInspector,
    ToggleStatusBar,
    ZoomIn,
    ZoomOut,
    ActualSize,
    FullScreen,
    Settings,
    KeyboardShortcuts,
    About,
    /// PPT42's slide show from the current slide (the app's own command runs it).
    SlideShow,
    /// SCN42's Scan (the app's own command runs it).
    Scan,
}

impl Standard {
    /// English source title for the hosts' catalogs.
    pub fn title(self) -> &'static str {
        match self {
            Standard::New => "New",
            Standard::NewWindow => "New Window",
            Standard::NewFromTemplate => "New from Template…",
            Standard::Open => "Open…",
            Standard::OpenRecent => "Open Recent",
            Standard::CloseWindow => "Close Window",
            Standard::Save => "Save",
            Standard::SaveAs => "Save As…",
            Standard::RevertToSaved => "Revert to Saved",
            Standard::PageSetup => "Page Setup…",
            Standard::Print => "Print…",
            Standard::Properties => "Properties",
            Standard::Quit => "Quit",
            Standard::Undo => "Undo",
            Standard::Redo => "Redo",
            Standard::Cut => "Cut",
            Standard::Copy => "Copy",
            Standard::Paste => "Paste",
            Standard::SelectAll => "Select All",
            Standard::Find => "Find…",
            Standard::Replace => "Replace…",
            Standard::ToggleSidebar => "Show Sidebar",
            Standard::ToggleToolStrip => "Show Format Bar",
            Standard::ToggleInspector => "Inspector",
            Standard::ToggleStatusBar => "Show Status Bar",
            Standard::ZoomIn => "Zoom In",
            Standard::ZoomOut => "Zoom Out",
            Standard::ActualSize => "Actual Size",
            Standard::FullScreen => "Full Screen",
            Standard::Settings => "Settings…",
            Standard::KeyboardShortcuts => "Keyboard Shortcuts",
            Standard::About => "About %@",
            Standard::SlideShow => "Start Slide Show",
            Standard::Scan => "Scan",
        }
    }

    /// The command's key on `os`, if it has one.
    pub fn shortcut(self, os: Os) -> Option<Shortcut> {
        use Os::*;
        let s = match (self, os) {
            (Standard::New, _) => Shortcut::cmd('N'),
            (Standard::NewWindow, Linux) => Shortcut::cmd('N'),
            (Standard::NewWindow, _) => return None,
            (Standard::NewFromTemplate, _) => Shortcut::cmd_shift('N'),
            (Standard::Open, _) => Shortcut::cmd('O'),
            (Standard::CloseWindow, _) => Shortcut::cmd('W'),
            (Standard::Save, _) => Shortcut::cmd('S'),
            (Standard::SaveAs, Windows) => Shortcut::key(Key::F(12)),
            (Standard::SaveAs, _) => Shortcut::cmd_shift('S'),
            (Standard::PageSetup, Mac) => Shortcut::cmd_shift('P'),
            (Standard::Print, _) => Shortcut::cmd('P'),
            (Standard::Quit, Windows) => Shortcut { alt: true, ..Shortcut::key(Key::F(4)) },
            (Standard::Quit, _) => Shortcut::cmd('Q'),
            (Standard::Undo, _) => Shortcut::cmd('Z'),
            (Standard::Redo, Windows) => Shortcut::cmd('Y'),
            (Standard::Redo, _) => Shortcut::cmd_shift('Z'),
            (Standard::Cut, _) => Shortcut::cmd('X'),
            (Standard::Copy, _) => Shortcut::cmd('C'),
            (Standard::Paste, _) => Shortcut::cmd('V'),
            (Standard::SelectAll, _) => Shortcut::cmd('A'),
            (Standard::Find, _) => Shortcut::cmd('F'),
            (Standard::Replace, Mac) => Shortcut::cmd_alt('F'),
            (Standard::Replace, _) => Shortcut::cmd('H'),
            (Standard::ToggleSidebar, Mac) => Shortcut { control: true, ..Shortcut::cmd('S') },
            (Standard::ToggleSidebar, Linux) => Shortcut::key(Key::F(9)),
            (Standard::ToggleInspector, _) => Shortcut::cmd_alt('I'),
            (Standard::ZoomIn, _) => Shortcut { command: true, ..Shortcut::key(Key::Plus) },
            (Standard::ZoomOut, _) => Shortcut { command: true, ..Shortcut::key(Key::Minus) },
            (Standard::ActualSize, _) => Shortcut::cmd('0'),
            (Standard::FullScreen, Mac) => Shortcut { control: true, ..Shortcut::cmd('F') },
            (Standard::FullScreen, _) => Shortcut::key(Key::F(11)),
            (Standard::Settings, _) => Shortcut { command: true, ..Shortcut::key(Key::Comma) },
            (Standard::KeyboardShortcuts, Linux) => Shortcut { command: true, ..Shortcut::key(Key::Question) },
            (Standard::SlideShow, Mac) => Shortcut::cmd_alt('P'),
            (Standard::SlideShow, _) => Shortcut::key(Key::F(5)),
            (Standard::Scan, _) => Shortcut::cmd('R'),
            _ => return None,
        };
        Some(s)
    }
}

/// What a menu entry runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Standard(Standard),
    /// An app command (`App::action` and friends) or a file action (`App::file_actions`).
    App(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Item {
        target: Target,
        /// English source title; app titles may carry Windows `&` mnemonics.
        title: String,
        shortcut: Option<Shortcut>,
    },
    Separator,
    Submenu { title: String, entries: Vec<Entry> },
    /// The recent documents, filled in by the host.
    Recent,
}

impl Entry {
    fn standard(command: Standard, os: Os) -> Entry {
        Entry::Item { target: Target::Standard(command), title: command.title().into(), shortcut: command.shortcut(os) }
    }
    fn app(id: u16, title: &str, accelerator: Option<&str>) -> Entry {
        Entry::Item { target: Target::App(id), title: title.into(), shortcut: accelerator.and_then(Shortcut::parse) }
    }
}

/// A save file action (a former "Export …") named as a Save As format: "Export PDF..." becomes "PDF",
/// "Export one PDF per page" becomes "One PDF per page"; mnemonics and trailing dots go.
pub fn save_as_title(title: &str) -> String {
    let title = title.replace('&', "");
    let title = title.trim_end_matches(['…', '.']);
    let title = title.strip_prefix("Export ").unwrap_or(title);
    let mut chars = title.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// One top-level menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    pub title: String,
    pub entries: Vec<Entry>,
}

/// What the host can do besides the app's own commands. Hosts fill this from the app and their own abilities.
#[derive(Clone, Debug, Default)]
pub struct HostCommands {
    /// The app offers templates (`App::templates` is not empty); hosts ask once, menus are built often.
    pub templates: bool,
    pub page_setup: bool,
    pub revert: bool,
    pub properties: bool,
    /// The app's print command (`App::default_print_command`), shown as File › Print….
    pub print: Option<u16>,
    /// PPT42's command that starts the slide show; it takes F5 (⌥⌘P).
    pub slide_show: Option<u16>,
    /// SCN42's command that scans; it takes Ctrl+R (⌘R).
    pub scan: Option<u16>,
    /// Host-only entries appended to a menu by its English title (Windows: printer calibration; signatures).
    pub extras: Vec<(&'static str, Vec<Entry>)>,
}

/// An app command in menu order: its menu, section, id, title and accelerator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppCommand {
    pub menu: String,
    pub section: u8,
    pub id: u16,
    pub title: String,
    pub accelerator: Option<String>,
}

/// The top-level menu an app group belongs to. Groups that name a standard menu join it; the rest become app menus.
pub fn menu_for_group(group: &str) -> &str {
    match group {
        "File" => "File",
        "Edit" | "Editing" => "Edit",
        "View" | "Views" => "View",
        "Insert" => "Insert",
        "Format" | "Formatting" => "Format",
        "Help" => "Help",
        _ => group,
    }
}

/// Every app command once, in menu order. `actions` go to Edit and `view_actions` to View (as on every platform
/// so far); `command_specs` follow their group. A spec that repeats an action only lends it its accelerator.
pub fn app_commands(app: &dyn App) -> Vec<AppCommand> {
    let mut out: Vec<AppCommand> = Vec::new();
    let mut push = |menu: &str, section: u8, id: u16, title: &str, acc: Option<&str>| {
        if id == 4 || id == 5 {
            return; // Undo and Redo are standard commands.
        }
        match out.iter_mut().find(|c| c.id == id) {
            Some(known) => {
                if known.accelerator.is_none() {
                    known.accelerator = acc.map(str::to_string);
                }
            }
            None => out.push(AppCommand {
                menu: menu.into(),
                section,
                id,
                title: title.into(),
                accelerator: acc.map(str::to_string),
            }),
        }
    };
    for (id, title) in app.actions() {
        push("Edit", app.command_section(*id), *id, title, None);
    }
    for (id, title) in app.view_actions() {
        push("View", app.command_section(*id), *id, title, None);
    }
    for spec in app.command_specs() {
        push(menu_for_group(spec.group), app.command_section(spec.id), spec.id, spec.title, spec.accelerator);
    }
    out
}

/// The app's commands of one menu with separators between sections.
fn app_entries(commands: &[AppCommand], menu: &str, skip: &[u16]) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut section = None;
    for c in commands.iter().filter(|c| c.menu == menu && !skip.contains(&c.id)) {
        if section.is_some_and(|s| s != c.section) {
            out.push(Entry::Separator);
        }
        section = Some(c.section);
        out.push(Entry::app(c.id, &c.title, c.accelerator.as_deref()));
    }
    out
}

/// Append `group` after a separator, when both sides have entries.
fn extend(entries: &mut Vec<Entry>, group: Vec<Entry>) {
    if group.is_empty() {
        return;
    }
    if !entries.is_empty() && entries.last() != Some(&Entry::Separator) {
        entries.push(Entry::Separator);
    }
    entries.extend(group);
}

/// Whether a file action is an Insert (it adds content from a file) rather than an import.
pub fn file_action_inserts(title: &str) -> bool {
    title.trim_start_matches('&').starts_with("Insert")
}

/// The app's Insert entries: Insert-group commands and file actions that insert a file. The toolbar's "Insert ▾"
/// shows the same list.
pub fn insert_entries(app: &dyn App, os: Os) -> Vec<Entry> {
    let commands = app_commands(app);
    let mut out: Vec<Entry> = app
        .file_actions()
        .iter()
        .filter(|a| !a.save && file_action_inserts(a.title))
        .map(|a| Entry::app(a.id, a.title, None))
        .collect();
    extend(&mut out, app_entries(&commands, "Insert", &[]));
    let _ = os;
    out
}

fn file_menu(app: &dyn App, host: &HostCommands, os: Os) -> Vec<Entry> {
    let std = |c| Entry::standard(c, os);
    let mut file = Vec::new();
    if os == Os::Linux {
        file.push(std(Standard::NewWindow));
    } else if app.supports_new() {
        file.push(std(Standard::New));
    }
    if app.supports_new() && host.templates {
        file.push(std(Standard::NewFromTemplate));
    }
    file.extend([std(Standard::Open), Entry::Recent]);
    let mut save = vec![std(Standard::CloseWindow)];
    if app.can_save() || !app.save_formats().is_empty() {
        save.extend([std(Standard::Save), std(Standard::SaveAs)]);
    }
    if host.revert {
        save.push(std(Standard::RevertToSaved));
    }
    extend(&mut file, save);
    // Imports (Insert… actions go to Insert; exports became Save As formats).
    let imports: Vec<Entry> = app
        .file_actions()
        .iter()
        .filter(|a| !a.save && !file_action_inserts(a.title))
        .map(|a| Entry::app(a.id, a.title, None))
        .collect();
    extend(&mut file, imports);
    let commands = app_commands(app);
    extend(&mut file, app_entries(&commands, "File", &[]));
    let mut print = Vec::new();
    if host.page_setup {
        print.push(std(Standard::PageSetup));
    }
    if let Some(id) = host.print {
        print.push(Entry::Item { target: Target::App(id), title: Standard::Print.title().into(), shortcut: Standard::Print.shortcut(os) });
    }
    extend(&mut file, print);
    if host.properties {
        extend(&mut file, vec![std(Standard::Properties)]);
    }
    if os == Os::Windows {
        extend(&mut file, vec![Entry::Item { target: Target::Standard(Standard::Quit), title: "Exit".into(), shortcut: Standard::Quit.shortcut(os) }]);
    }
    file
}

/// Commands the host binds to a standard key instead of the app's own accelerator.
fn keyed(host: &HostCommands, os: Os, id: u16, title: &str, acc: Option<&str>) -> Entry {
    if host.slide_show == Some(id) {
        return Entry::Item { target: Target::App(id), title: title.into(), shortcut: Standard::SlideShow.shortcut(os) };
    }
    if host.scan == Some(id) {
        return Entry::Item { target: Target::App(id), title: title.into(), shortcut: Standard::Scan.shortcut(os) };
    }
    Entry::app(id, title, acc)
}

fn rekey(entries: Vec<Entry>, host: &HostCommands, os: Os) -> Vec<Entry> {
    entries
        .into_iter()
        .map(|e| match e {
            Entry::Item { target: Target::App(id), title, shortcut } if host.slide_show == Some(id) || host.scan == Some(id) => {
                let _ = shortcut;
                keyed(host, os, id, &title, None)
            }
            other => other,
        })
        .collect()
}

/// The menu bar for macOS and Windows: File, Edit, View, Insert, Format, the app's menus, Window, Help. Empty menus
/// are left out. The print command appears once, in File.
pub fn menu_bar(app: &dyn App, host: &HostCommands, os: Os) -> Vec<Menu> {
    let std = |c| Entry::standard(c, os);
    let commands = app_commands(app);
    let skip: Vec<u16> = host.print.into_iter().collect();
    let mut menus = vec![Menu { title: "File".into(), entries: file_menu(app, host, os) }];

    let mut edit = vec![std(Standard::Undo), std(Standard::Redo)];
    extend(&mut edit, vec![std(Standard::Cut), std(Standard::Copy), std(Standard::Paste), std(Standard::SelectAll)]);
    if app.supports_find_replace() {
        extend(&mut edit, vec![std(Standard::Find), std(Standard::Replace)]);
    }
    extend(&mut edit, app_entries(&commands, "Edit", &skip));
    menus.push(Menu { title: "Edit".into(), entries: edit });

    let mut view = app_entries(&commands, "View", &skip);
    extend(&mut view, vec![std(Standard::ToggleSidebar), std(Standard::ToggleToolStrip), std(Standard::ToggleInspector), std(Standard::ToggleStatusBar)]);
    extend(&mut view, vec![std(Standard::ZoomIn), std(Standard::ZoomOut), std(Standard::ActualSize)]);
    extend(&mut view, vec![std(Standard::FullScreen)]);
    menus.push(Menu { title: "View".into(), entries: view });

    let insert = insert_entries(app, os);
    if !insert.is_empty() {
        menus.push(Menu { title: "Insert".into(), entries: insert });
    }
    let format = app_entries(&commands, "Format", &skip);
    if !format.is_empty() {
        menus.push(Menu { title: "Format".into(), entries: format });
    }
    let mut custom: Vec<&str> = Vec::new();
    for c in &commands {
        if !["File", "Edit", "View", "Insert", "Format", "Help"].contains(&c.menu.as_str()) && !custom.contains(&c.menu.as_str()) {
            custom.push(&c.menu);
        }
    }
    for title in custom {
        let entries = app_entries(&commands, title, &skip);
        if !entries.is_empty() {
            menus.push(Menu { title: title.into(), entries });
        }
    }
    if os != Os::Linux {
        let mut window = Vec::new();
        if os == Os::Windows {
            window.push(Entry::Item { target: Target::Standard(Standard::NewWindow), title: "New Window".into(), shortcut: None });
        }
        window.push(std(Standard::CloseWindow));
        menus.push(Menu { title: "Window".into(), entries: window });
    }
    let mut help = app_entries(&commands, "Help", &skip);
    if os != Os::Mac {
        extend(&mut help, vec![std(Standard::KeyboardShortcuts)]);
        extend(&mut help, vec![std(Standard::About)]);
    }
    menus.push(Menu { title: "Help".into(), entries: help });
    if os != Os::Mac {
        // Settings live in Edit on Windows (as Notepad, Paint) and in the main menu on Linux; macOS has the app menu.
        if let Some(edit) = menus.iter_mut().find(|m| m.title == "Edit") {
            extend(&mut edit.entries, vec![std(Standard::Settings)]);
        }
    }
    for (title, extra) in &host.extras {
        if let Some(menu) = menus.iter_mut().find(|m| m.title == *title) {
            let quit = if title == &"File" && os == Os::Windows { menu.entries.pop() } else { None };
            if quit.is_some() {
                menu.entries.pop(); // the separator before Exit
            }
            extend(&mut menu.entries, extra.clone());
            if let Some(quit) = quit {
                extend(&mut menu.entries, vec![quit]);
            }
        } else if !extra.is_empty() {
            let at = menus.len() - if os == Os::Linux { 1 } else { 2 };
            menus.insert(at, Menu { title: (*title).into(), entries: extra.clone() });
        }
    }
    for menu in &mut menus {
        menu.entries = rekey(std::mem::take(&mut menu.entries), host, os);
    }
    menus
}

/// The GNOME main menu (☰ in the header bar): new window, template, open and recent; save and print; the editing,
/// view and app menus as submenus; settings, shortcuts and about; close window and quit.
pub fn main_menu(app: &dyn App, host: &HostCommands) -> Vec<Entry> {
    let os = Os::Linux;
    let std = |c| Entry::standard(c, os);
    let bar = menu_bar(app, host, os);
    let mut out = Vec::new();
    let mut first = vec![std(Standard::NewWindow)];
    if app.supports_new() && host.templates {
        first.push(std(Standard::NewFromTemplate));
    }
    first.extend([std(Standard::Open), Entry::Recent]);
    extend(&mut out, first);
    let mut save = Vec::new();
    if app.can_save() || !app.save_formats().is_empty() {
        save.extend([std(Standard::Save), std(Standard::SaveAs)]);
    }
    if host.revert {
        save.push(std(Standard::RevertToSaved));
    }
    if host.page_setup {
        save.push(std(Standard::PageSetup));
    }
    if let Some(id) = host.print {
        save.push(Entry::Item { target: Target::App(id), title: Standard::Print.title().into(), shortcut: Standard::Print.shortcut(os) });
    }
    extend(&mut out, save);
    // Whatever the File menu has beyond those (imports, app file commands) stays reachable as a submenu.
    let file_rest: Vec<Entry> = bar
        .iter()
        .find(|m| m.title == "File")
        .map(|m| {
            m.entries
                .iter()
                .filter(|e| match e {
                    Entry::Item { target: Target::Standard(_), .. } | Entry::Recent => false,
                    Entry::Item { target: Target::App(id), .. } => host.print != Some(*id),
                    _ => true,
                })
                .cloned()
                .collect::<Vec<_>>()
        })
        .map(trim_separators)
        .unwrap_or_default();
    let mut submenus = Vec::new();
    if !file_rest.is_empty() {
        submenus.push(Entry::Submenu { title: "Import".into(), entries: file_rest });
    }
    for menu in bar.into_iter().filter(|m| m.title != "File" && m.title != "Help") {
        let entries: Vec<Entry> = menu
            .entries
            .into_iter()
            .filter(|e| !matches!(e, Entry::Item { target: Target::Standard(Standard::Settings), .. }))
            .collect();
        let entries = trim_separators(entries);
        if !entries.is_empty() {
            submenus.push(Entry::Submenu { title: menu.title, entries });
        }
    }
    extend(&mut out, submenus);
    extend(&mut out, vec![std(Standard::Settings), std(Standard::KeyboardShortcuts), std(Standard::About)]);
    extend(&mut out, vec![std(Standard::CloseWindow), std(Standard::Quit)]);
    out
}

fn trim_separators(entries: Vec<Entry>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for e in entries {
        if e == Entry::Separator && (out.is_empty() || out.last() == Some(&Entry::Separator)) {
            continue;
        }
        out.push(e);
    }
    while out.last() == Some(&Entry::Separator) {
        out.pop();
    }
    out
}

/// One row of the keyboard-shortcuts window: the command and its key on macOS, Windows and Linux.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyRow {
    pub title: &'static str,
    pub keys: [String; 3],
}

/// The shortcuts every editor shares, in the order of the shortcuts window (the same table on every system).
pub fn shared_keys() -> Vec<KeyRow> {
    let both = |a: Standard, b: Standard, os: Os| {
        let label = |c: Standard| c.shortcut(os).map(|s| s.label(os)).unwrap_or_default();
        format!("{} / {}", label(a), label(b))
    };
    let mut rows = Vec::new();
    let one = |title: &'static str, c: Standard| KeyRow {
        title,
        keys: [Os::Mac, Os::Windows, Os::Linux].map(|os| c.shortcut(os).map(|s| s.label(os)).unwrap_or_default()),
    };
    rows.push(one("New", Standard::New));
    rows.push(one("New from Template…", Standard::NewFromTemplate));
    rows.push(one("Open…", Standard::Open));
    rows.push(one("Save", Standard::Save));
    rows.push(one("Save As…", Standard::SaveAs));
    rows.push(one("Close Window", Standard::CloseWindow));
    rows.push(one("Quit", Standard::Quit));
    rows.push(KeyRow { title: "Undo / Redo", keys: [Os::Mac, Os::Windows, Os::Linux].map(|os| both(Standard::Undo, Standard::Redo, os)) });
    rows.push(one("Find…", Standard::Find));
    rows.push(one("Replace…", Standard::Replace));
    rows.push(one("Inspector", Standard::ToggleInspector));
    rows.push(one("Start Slide Show", Standard::SlideShow));
    rows.push(one("Scan", Standard::Scan));
    rows.push(one("Print…", Standard::Print));
    rows.push(one("Settings…", Standard::Settings));
    rows.push(one("Full Screen", Standard::FullScreen));
    rows.push(one("Zoom In", Standard::ZoomIn));
    rows.push(one("Zoom Out", Standard::ZoomOut));
    rows.push(one("Actual Size", Standard::ActualSize));
    rows
}

/// Every shortcut in `menus` (and their submenus) with what it runs; hosts check these instead of their own lists.
pub fn shortcuts(entries: &[Entry]) -> Vec<(Shortcut, Target)> {
    let mut out = Vec::new();
    for e in entries {
        match e {
            Entry::Item { target, shortcut: Some(s), .. } => out.push((*s, target.clone())),
            Entry::Submenu { entries, .. } => out.extend(shortcuts(entries)),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommandSpec, FileAction};
    use std::path::Path;

    struct Demo;
    impl App for Demo {
        fn name(&self) -> &'static str {
            "DOC42"
        }
        fn extension(&self) -> &'static str {
            "docx"
        }
        fn format_name(&self) -> &'static str {
            "Word"
        }
        fn actions(&self) -> &'static [(u16, &'static str)] {
            &[(10, "Add &Row"), (11, "Add &Column"), (12, "Sort")]
        }
        fn view_actions(&self) -> &'static [(u16, &'static str)] {
            &[(20, "Pages")]
        }
        fn command_section(&self, id: u16) -> u8 {
            if id == 12 { 1 } else { 0 }
        }
        fn command_specs(&self) -> Vec<CommandSpec> {
            vec![
                CommandSpec { id: 20, title: "Pages", accelerator: Some("Ctrl+1"), group: "View" },
                CommandSpec { id: 30, title: "Bold", accelerator: Some("Ctrl+B"), group: "Format" },
                CommandSpec { id: 31, title: "Table…", accelerator: None, group: "Insert" },
                CommandSpec { id: 40, title: "Track Changes", accelerator: None, group: "Review" },
                CommandSpec { id: 50, title: "Start Slide Show", accelerator: None, group: "Slide" },
                CommandSpec { id: 60, title: "Print…", accelerator: None, group: "Format" },
            ]
        }
        fn file_actions(&self) -> &'static [FileAction] {
            const A: &[FileAction] = &[
                FileAction { id: 70, title: "Insert &Picture…", pattern: "*.png", extension: "png", format: "png", save: false },
                FileAction { id: 71, title: "Import CSV…", pattern: "*.csv", extension: "csv", format: "csv", save: false },
            ];
            A
        }
        fn supports_new(&self) -> bool {
            true
        }
        fn supports_find_replace(&self) -> bool {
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
        fn open(&mut self, _: &Path) -> Result<(), String> {
            Ok(())
        }
        fn save(&mut self, _: &Path) -> Result<(), String> {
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

    fn host() -> HostCommands {
        HostCommands { print: Some(60), slide_show: Some(50), page_setup: true, templates: true, ..Default::default() }
    }

    fn titles(entries: &[Entry]) -> Vec<String> {
        entries
            .iter()
            .map(|e| match e {
                Entry::Item { title, shortcut, .. } => match shortcut {
                    Some(s) => format!("{title}\t{}", s.label(Os::Windows)),
                    None => title.clone(),
                },
                Entry::Separator => "-".into(),
                Entry::Submenu { title, .. } => format!("{title} ›"),
                Entry::Recent => "Recent ›".into(),
            })
            .collect()
    }

    #[test]
    fn shortcuts_follow_each_system() {
        assert_eq!(Standard::SaveAs.shortcut(Os::Windows).unwrap().label(Os::Windows), "F12");
        assert_eq!(Standard::SaveAs.shortcut(Os::Linux).unwrap().label(Os::Linux), "Ctrl+Shift+S");
        assert_eq!(Standard::SaveAs.shortcut(Os::Mac).unwrap().label(Os::Mac), "⇧⌘S");
        assert_eq!(Standard::Quit.shortcut(Os::Windows).unwrap().label(Os::Windows), "Alt+F4");
        assert_eq!(Standard::Quit.shortcut(Os::Linux).unwrap().label(Os::Linux), "Ctrl+Q");
        assert_eq!(Standard::Redo.shortcut(Os::Windows).unwrap().label(Os::Windows), "Ctrl+Y");
        assert_eq!(Standard::Redo.shortcut(Os::Linux).unwrap().label(Os::Linux), "Ctrl+Shift+Z");
        assert_eq!(Standard::ToggleInspector.shortcut(Os::Linux).unwrap().label(Os::Linux), "Ctrl+Alt+I");
        assert_eq!(Standard::ToggleInspector.shortcut(Os::Mac).unwrap().label(Os::Mac), "⌥⌘I");
        assert_eq!(Standard::FullScreen.shortcut(Os::Windows).unwrap().label(Os::Windows), "F11");
        assert_eq!(Standard::FullScreen.shortcut(Os::Mac).unwrap().label(Os::Mac), "^⌘F");
        assert_eq!(Standard::SlideShow.shortcut(Os::Windows).unwrap().label(Os::Windows), "F5");
        assert_eq!(Standard::Settings.shortcut(Os::Linux).unwrap().label(Os::Linux), "Ctrl+,");
        assert_eq!(Standard::KeyboardShortcuts.shortcut(Os::Linux).unwrap().label(Os::Linux), "Ctrl+?");
        assert_eq!(Shortcut::parse("Ctrl+Shift+S"), Standard::SaveAs.shortcut(Os::Linux));
        assert_eq!(Shortcut::parse("Alt+F4"), Standard::Quit.shortcut(Os::Windows));
        assert_eq!(Shortcut::parse("Ctrl++"), Standard::ZoomIn.shortcut(Os::Linux));
        assert_eq!(Shortcut::parse("F12").unwrap().key, Key::F(12));
        assert_eq!(Shortcut::parse("Ctrl+1").unwrap().key, Key::Char('1'));
        assert!(Shortcut::parse("Ctrl+").is_none() && Shortcut::parse("F99").is_none());
    }

    #[test]
    fn windows_menu_bar_has_the_shared_order_groups_and_keys() {
        let bar = menu_bar(&Demo, &host(), Os::Windows);
        let names: Vec<_> = bar.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(names, ["File", "Edit", "View", "Insert", "Format", "Review", "Slide", "Window", "Help"]);
        assert_eq!(
            titles(&bar[0].entries),
            [
                "New\tCtrl+N", "New from Template…\tCtrl+Shift+N", "Open…\tCtrl+O", "Recent ›", "-",
                "Close Window\tCtrl+W", "Save\tCtrl+S", "Save As…\tF12", "-", "Import CSV…", "-",
                "Page Setup…", "Print…\tCtrl+P", "-", "Exit\tAlt+F4",
            ]
        );
        // Sections of the app's Edit commands are divided; the print command appears only in File.
        let edit = titles(&bar[1].entries);
        assert!(edit.windows(3).any(|w| w == ["Add &Column", "-", "Sort"]), "{edit:?}");
        assert!(edit.contains(&"Redo\tCtrl+Y".to_string()));
        assert_eq!(titles(&bar[4].entries), ["Bold\tCtrl+B"]);
        assert_eq!(titles(&bar[3].entries), ["Insert &Picture…", "-", "Table…"]);
        assert_eq!(titles(&bar[6].entries), ["Start Slide Show\tF5"]);
        assert!(titles(&bar[2].entries).contains(&"Pages\tCtrl+1".to_string()));
        assert!(titles(&bar[2].entries).contains(&"Full Screen\tF11".to_string()));
        // No menu starts or ends with a separator or has two in a row.
        for m in &bar {
            assert_ne!(m.entries.first(), Some(&Entry::Separator), "{}", m.title);
            assert_ne!(m.entries.last(), Some(&Entry::Separator), "{}", m.title);
            assert!(!m.entries.windows(2).any(|w| w[0] == Entry::Separator && w[1] == Entry::Separator), "{}", m.title);
        }
    }

    #[test]
    fn linux_main_menu_keeps_every_command_reachable() {
        let menu = main_menu(&Demo, &host());
        let top = titles(&menu);
        assert_eq!(&top[..4], ["New Window\tCtrl+N", "New from Template…\tCtrl+Shift+N", "Open…\tCtrl+O", "Recent ›"]);
        assert!(top.contains(&"Save As…\tCtrl+Shift+S".into()));
        assert!(top.ends_with(&["Close Window\tCtrl+W".into(), "Quit\tCtrl+Q".into()]));
        assert!(top.contains(&"Keyboard Shortcuts\tCtrl+?".into()) && top.contains(&"Settings…\tCtrl+,".into()));
        let keys = shortcuts(&menu);
        for id in [10u16, 11, 12, 20, 30, 31, 40, 50, 60, 70, 71] {
            fn has(entries: &[Entry], id: u16) -> bool {
                entries.iter().any(|e| match e {
                    Entry::Item { target: Target::App(i), .. } => *i == id,
                    Entry::Submenu { entries, .. } => has(entries, id),
                    _ => false,
                })
            }
            assert!(has(&menu, id), "command {id} is in the main menu");
        }
        assert!(keys.contains(&(Standard::SlideShow.shortcut(Os::Linux).unwrap(), Target::App(50))));
        // No shortcut runs two things.
        let mut seen = std::collections::HashSet::new();
        for (s, _) in &keys {
            assert!(seen.insert(*s), "{s:?} is bound twice");
        }
    }

    #[test]
    fn the_shortcuts_window_lists_one_table() {
        let rows = shared_keys();
        let save_as = rows.iter().find(|r| r.title == "Save As…").unwrap();
        assert_eq!(save_as.keys, ["⇧⌘S".to_string(), "F12".into(), "Ctrl+Shift+S".into()]);
        let undo = rows.iter().find(|r| r.title == "Undo / Redo").unwrap();
        assert_eq!(undo.keys[1], "Ctrl+Z / Ctrl+Y");
        assert_eq!(undo.keys[2], "Ctrl+Z / Ctrl+Shift+Z");
    }
}
