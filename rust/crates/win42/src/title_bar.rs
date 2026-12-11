//! The Windows 11 title row (canvas page 13): one row with the app icon, the menu bar, the centred
//! "File — APP" title and the caption buttons. The system caption is removed (`WM_NCCALCSIZE`) and the row is
//! drawn in the client area; hit-testing hands the empty parts back to Windows as the caption, so dragging,
//! double-click maximise, the system menu, Snap Layouts (`HTMAXBUTTON`) and the resize borders keep working.
//! The menu bar is the shared-table `HMENU`, detached from the window and opened with `TrackPopupMenuEx`;
//! Alt alone or F10 highlights the first menu title (Left/Right move, Down/Enter open, Esc leaves), Alt+letter
//! opens a menu, Left/Right move between open menus, and the titles show their access-key underlines only while
//! Alt is held or the bar has the keyboard. Each caption button and menu title also has an accessible stand-in
//! (a pointer-transparent button) so UI Automation reads Minimize, Maximize/Restore, Close and the menu names.
//! The start and templates windows use the same row without menus.

/// Height of the title row in logical pixels.
pub(crate) const HEIGHT: i32 = 40;
/// Width of each caption button in logical pixels.
pub(crate) const BUTTON_WIDTH: i32 = 46;
/// Where the first menu title starts (after the app icon), in logical pixels.
pub(crate) const MENU_LEFT: i32 = 38;

/// A part of the title row the pointer can be over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Icon,
    Menu(usize),
    Minimize,
    Maximize,
    Close,
    /// Empty title row: the caption Windows drags and double-clicks.
    Caption,
}

/// The part at `(x, y)` of a title row `width` wide, with the menu titles' left/right edges in `menus`
/// and `px` scaling logical pixels. `None` below the row.
pub(crate) fn part_at(x: i32, y: i32, width: i32, menus: &[(i32, i32)], px: impl Fn(i32) -> i32) -> Option<Part> {
    if y < 0 || y >= px(HEIGHT) {
        return None;
    }
    let button = px(BUTTON_WIDTH);
    if x >= width - button {
        return Some(Part::Close);
    }
    if x >= width - 2 * button {
        return Some(Part::Maximize);
    }
    if x >= width - 3 * button {
        return Some(Part::Minimize);
    }
    if (px(6)..px(MENU_LEFT) - px(2)).contains(&x) {
        return Some(Part::Icon);
    }
    if let Some(index) = menus.iter().position(|(left, right)| (*left..*right).contains(&x)) {
        return Some(Part::Menu(index));
    }
    Some(Part::Caption)
}

/// Where the centred title goes: centred on the window, but never over the menu titles or caption buttons.
/// Returns `(left, right)`.
pub(crate) fn title_span(width: i32, text_width: i32, menus_end: i32, px: impl Fn(i32) -> i32) -> (i32, i32) {
    let low = menus_end + px(16);
    let high = width - 3 * px(BUTTON_WIDTH) - px(16);
    let mut left = (width - text_width) / 2;
    if left < low {
        left = low;
    }
    let right = (left + text_width).min(high);
    (left.min(right), right)
}

/// The menu title whose access key is `key` (`&File` answers `f`), ignoring case.
pub(crate) fn mnemonic_index(titles: &[String], key: char) -> Option<usize> {
    let key = key.to_lowercase().next()?;
    titles.iter().position(|title| {
        let mut chars = title.chars();
        while let Some(c) = chars.next() {
            if c == '&' {
                match chars.next() {
                    Some('&') => continue,
                    Some(next) => return next.to_lowercase().next() == Some(key),
                    None => return false,
                }
            }
        }
        false
    })
}

#[cfg(windows)]
pub(crate) use native::*;

#[cfg(windows)]
mod native {
    use super::*;
    use crate::chrome::{self as ui, scale};
    use crate::wide;
    use std::cell::{Cell, RefCell};
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Input::KeyboardAndMouse::{
                SetFocus, TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_F10, VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_UP,
            },
            WindowsAndMessaging::*,
        },
    };

    /// The window property that holds the detached menu bar (UI automation and the Windows audit read it,
    /// as `GetMenu` would have answered). It is removed while the window shows a slide show.
    const MENU_PROPERTY: &str = "OFF42Menu";
    const WM_NCMOUSELEAVE: u32 = 0x02A2;
    const WM_MOUSELEAVE: u32 = 0x02A3;
    const MSGF_MENU: i32 = 2;
    const BM_CLICK: u32 = 0x00F5;

    /// How a window's title row looks besides its menus.
    #[derive(Clone, Copy)]
    pub(crate) struct Options {
        /// The app icon at the left opens the system menu (the start window draws its own mark in its column).
        pub icon: bool,
        /// The colour behind the caption buttons and menu titles.
        pub background: fn() -> [u8; 3],
    }

    struct Bar {
        hwnd: HWND,
        menu: HMENU,
        options: Options,
        enabled: bool,
        menus: Vec<(i32, i32)>,
        hover: Option<Part>,
        pressed: Option<Part>,
        alt: bool,
        /// The menu title highlighted after Alt alone (the bar has the keyboard; no menu is open).
        focus: Option<usize>,
        open: Option<usize>,
        keyboard: bool,
        switch: Option<(usize, bool)>,
        selected_menu: HMENU,
        selected_popup: bool,
        hook: HHOOK,
        /// Accessible stand-ins (UI Automation buttons): Minimize, Maximize/Restore, Close, then one per menu title.
        children: Vec<HWND>,
    }

    thread_local! {
        static BARS: RefCell<Vec<Bar>> = const { RefCell::new(Vec::new()) };
        static BUTTON_PROC: Cell<isize> = const { Cell::new(0) };
        static CHILD_PAINT: Cell<bool> = const { Cell::new(false) };
    }

    fn with<T>(hwnd: HWND, f: impl FnOnce(&mut Bar) -> T) -> Option<T> {
        BARS.with(|b| b.borrow_mut().iter_mut().find(|bar| bar.hwnd == hwnd).map(f))
    }

    unsafe fn px(hwnd: HWND) -> impl Fn(i32) -> i32 {
        let dpi = (GetDpiForWindow(hwnd) as i32).max(96);
        move |v| scale(dpi, v)
    }

    fn tr(source: &str) -> String {
        crate::localization::text(source)
    }

    /// Detach `menu` (may be null: start and templates windows) from the window and draw it in the title row.
    pub(crate) unsafe fn attach(hwnd: HWND, menu: HMENU, options: Options) {
        BARS.with(|b| {
            let mut bars = b.borrow_mut();
            bars.retain(|bar| bar.hwnd != hwnd && IsWindow(bar.hwnd) != 0);
            bars.push(Bar {
                hwnd,
                menu,
                options,
                enabled: true,
                menus: Vec::new(),
                hover: None,
                pressed: None,
                alt: false,
                focus: None,
                open: None,
                keyboard: false,
                switch: None,
                selected_menu: null_mut(),
                selected_popup: false,
                hook: null_mut(),
                children: Vec::new(),
            });
        });
        if !menu.is_null() {
            SetMenu(hwnd, null_mut());
            SetPropW(hwnd, wide(MENU_PROPERTY).as_ptr(), menu as HANDLE);
        }
        SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
        sync_children(hwnd);
    }

    /// The custom title row is off during a slide show; the window then has the system caption (or none).
    pub(crate) unsafe fn set_enabled(hwnd: HWND, enabled: bool) {
        let Some((menu, children)) = with(hwnd, |b| {
            b.enabled = enabled;
            (b.menu, b.children.clone())
        }) else {
            return;
        };
        if !menu.is_null() {
            if enabled {
                SetPropW(hwnd, wide(MENU_PROPERTY).as_ptr(), menu as HANDLE);
            } else {
                RemovePropW(hwnd, wide(MENU_PROPERTY).as_ptr());
            }
        }
        for child in children {
            ShowWindow(child, if enabled { SW_SHOWNA } else { SW_HIDE });
        }
    }

    /// Height of the row in device pixels (0 while the row is off).
    pub(crate) unsafe fn height(hwnd: HWND) -> i32 {
        if !active(hwnd) {
            return 0;
        }
        px(hwnd)(HEIGHT)
    }

    /// Paint the row again (the title or the menus changed).
    pub(crate) unsafe fn refresh(hwnd: HWND) {
        if active(hwnd) {
            invalidate(hwnd);
        }
    }

    unsafe fn active(hwnd: HWND) -> bool {
        with(hwnd, |b| b.enabled).unwrap_or(false) && (GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION) == WS_CAPTION
    }

    unsafe fn invalidate(hwnd: HWND) {
        let mut r: RECT = zeroed();
        GetClientRect(hwnd, &mut r);
        r.bottom = px(hwnd)(HEIGHT);
        // The accessible stand-ins lie over the row (the window clips its children): repaint them too.
        RedrawWindow(hwnd, &r, null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
    }

    unsafe fn resize_border(hwnd: HWND) -> i32 {
        let dpi = GetDpiForWindow(hwnd).max(96);
        GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }

    unsafe fn client_point(hwnd: HWND, l: LPARAM) -> POINT {
        let mut p = POINT { x: (l & 0xffff) as i16 as i32, y: ((l >> 16) & 0xffff) as i16 as i32 };
        ScreenToClient(hwnd, &mut p);
        p
    }

    unsafe fn part(hwnd: HWND, x: i32, y: i32) -> Option<Part> {
        let mut r: RECT = zeroed();
        GetClientRect(hwnd, &mut r);
        let (menus, icon) = with(hwnd, |b| (b.menus.clone(), b.options.icon))?;
        match part_at(x, y, r.right, &menus, px(hwnd))? {
            Part::Icon if !icon => Some(Part::Caption),
            part => Some(part),
        }
    }

    fn hit_part(code: usize) -> Option<Part> {
        match code as u32 {
            HTMINBUTTON => Some(Part::Minimize),
            HTMAXBUTTON => Some(Part::Maximize),
            HTCLOSE => Some(Part::Close),
            _ => None,
        }
    }

    unsafe fn set_hover(hwnd: HWND, part: Option<Part>) {
        if with(hwnd, |b| std::mem::replace(&mut b.hover, part)).flatten() != part {
            invalidate(hwnd);
        }
    }

    unsafe fn press(hwnd: HWND, part: Part) {
        match part {
            Part::Minimize => {
                ShowWindow(hwnd, SW_MINIMIZE);
            }
            Part::Maximize => {
                ShowWindow(hwnd, if IsZoomed(hwnd) != 0 { SW_RESTORE } else { SW_MAXIMIZE });
            }
            Part::Close => {
                PostMessageW(hwnd, WM_SYSCOMMAND, SC_CLOSE as WPARAM, 0);
            }
            _ => {}
        }
    }

    fn menu_titles(menu: HMENU) -> Vec<String> {
        if menu.is_null() {
            return Vec::new();
        }
        unsafe {
            let count = GetMenuItemCount(menu).max(0);
            (0..count)
                .map(|i| {
                    let mut buffer = [0u16; 128];
                    let n = GetMenuStringW(menu, i as u32, buffer.as_mut_ptr(), buffer.len() as i32, MF_BYPOSITION);
                    String::from_utf16_lossy(&buffer[..n.max(0) as usize])
                })
                .collect()
        }
    }

    fn menu_count(menu: HMENU) -> usize {
        if menu.is_null() {
            0
        } else {
            unsafe { GetMenuItemCount(menu).max(0) as usize }
        }
    }

    /// The window procedure's share of the title row; `Some` when the message is fully handled.
    pub(crate) unsafe fn handle(hwnd: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if m == WM_NCDESTROY {
            BARS.with(|b| b.borrow_mut().retain(|bar| bar.hwnd != hwnd));
            return None;
        }
        if !active(hwnd) {
            return None;
        }
        match m {
            WM_NCCALCSIZE if w != 0 => {
                // Keep the side and bottom borders; the top of the client area reaches the window's top edge.
                let params = l as *mut NCCALCSIZE_PARAMS;
                let top = (*params).rgrc[0].top;
                DefWindowProcW(hwnd, m, w, l);
                (*params).rgrc[0].top = top + if IsZoomed(hwnd) != 0 { resize_border(hwnd) } else { 0 };
                Some(0)
            }
            WM_NCACTIVATE => {
                invalidate(hwnd);
                Some(DefWindowProcW(hwnd, m, w, -1))
            }
            WM_SIZE => {
                // Maximize turns into Restore (and back) for screen readers too.
                sync_children(hwnd);
                None
            }
            WM_COMMAND if l != 0 => {
                // An accessible stand-in was invoked (UI Automation, or BM_CLICK).
                let index = with(hwnd, |b| b.children.iter().position(|c| *c == l as HWND)).flatten()?;
                match index {
                    0 => press(hwnd, Part::Minimize),
                    1 => press(hwnd, Part::Maximize),
                    2 => press(hwnd, Part::Close),
                    n => open(hwnd, n - 3, true),
                }
                Some(0)
            }
            WM_NCHITTEST => {
                let result = DefWindowProcW(hwnd, m, w, l);
                if result != HTCLIENT as LRESULT {
                    return Some(result);
                }
                let p = client_point(hwnd, l);
                let border = resize_border(hwnd);
                if IsZoomed(hwnd) == 0 && p.y < border {
                    let mut r: RECT = zeroed();
                    GetClientRect(hwnd, &mut r);
                    return Some(if p.x < 2 * border {
                        HTTOPLEFT
                    } else if p.x >= r.right - 2 * border {
                        HTTOPRIGHT
                    } else {
                        HTTOP
                    } as LRESULT);
                }
                Some(match part(hwnd, p.x, p.y) {
                    Some(Part::Minimize) => HTMINBUTTON,
                    Some(Part::Maximize) => HTMAXBUTTON,
                    Some(Part::Close) => HTCLOSE,
                    Some(Part::Icon) => HTSYSMENU,
                    Some(Part::Caption) => HTCAPTION,
                    Some(Part::Menu(_)) | None => HTCLIENT,
                } as LRESULT)
            }
            WM_NCMOUSEMOVE => {
                let part = hit_part(w);
                set_hover(hwnd, part);
                let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut track);
                part.map(|_| 0)
            }
            WM_NCMOUSELEAVE | WM_MOUSELEAVE => {
                with(hwnd, |b| b.pressed = None);
                set_hover(hwnd, None);
                None
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
                let part = hit_part(w)?;
                with(hwnd, |b| b.pressed = Some(part));
                invalidate(hwnd);
                Some(0)
            }
            WM_NCLBUTTONUP => {
                let part = hit_part(w)?;
                let pressed = with(hwnd, |b| b.pressed.take()).flatten();
                invalidate(hwnd);
                if pressed == Some(part) {
                    press(hwnd, part);
                }
                Some(0)
            }
            WM_MOUSEMOVE => {
                let y = ((l >> 16) & 0xffff) as i16 as i32;
                let x = (l & 0xffff) as i16 as i32;
                let part = part(hwnd, x, y);
                if part.is_some() || with(hwnd, |b| b.hover.is_some()).unwrap_or(false) {
                    set_hover(hwnd, part.filter(|p| matches!(p, Part::Menu(_))));
                    let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    TrackMouseEvent(&mut track);
                }
                None
            }
            WM_LBUTTONDOWN => {
                let y = ((l >> 16) & 0xffff) as i16 as i32;
                let x = (l & 0xffff) as i16 as i32;
                match part(hwnd, x, y) {
                    Some(Part::Menu(index)) => {
                        open(hwnd, index, false);
                        Some(0)
                    }
                    _ => None,
                }
            }
            WM_SYSKEYDOWN if w == VK_MENU as WPARAM => {
                if !with(hwnd, |b| std::mem::replace(&mut b.alt, true)).unwrap_or(true) {
                    invalidate(hwnd);
                }
                None
            }
            WM_SYSKEYUP | WM_KEYUP if w == VK_MENU as WPARAM => {
                with(hwnd, |b| b.alt = false);
                invalidate(hwnd);
                None
            }
            WM_KILLFOCUS | WM_ACTIVATE => {
                with(hwnd, |b| b.alt = false);
                invalidate(hwnd);
                None
            }
            WM_SYSCOMMAND if (w & 0xfff0) == SC_KEYMENU as WPARAM => {
                let key = char::from_u32(l as u32).unwrap_or('\0');
                if key == ' ' {
                    return None;
                }
                let menu = with(hwnd, |b| {
                    b.alt = false;
                    b.menu
                })?;
                if menu_count(menu) == 0 {
                    // No menus (start and templates windows): Alt alone does nothing; Alt+Space still works.
                    return Some(0);
                }
                if key == '\0' {
                    // Alt alone (or F10): the first menu title is highlighted without opening it.
                    focus_bar(hwnd);
                    return Some(0);
                }
                if let Some(index) = mnemonic_index(&menu_titles(menu), key) {
                    open(hwnd, index, true);
                }
                Some(0)
            }
            WM_MENUSELECT => {
                let flags = ((w >> 16) & 0xffff) as u32;
                with(hwnd, |b| {
                    b.selected_menu = l as HMENU;
                    b.selected_popup = flags != 0xffff && flags & MF_POPUP != 0;
                });
                None
            }
            _ => None,
        }
    }

    /// The menu bar has the keyboard after Alt alone: Left/Right move the highlight, Down, Up or Enter open the
    /// highlighted menu, an access key opens its menu, and Esc, Alt, F10, a click or leaving the window give the
    /// keyboard back.
    unsafe fn focus_bar(hwnd: HWND) {
        let Some(menu) = with(hwnd, |b| {
            b.focus = Some(0);
            b.menu
        }) else {
            return;
        };
        let count = menu_count(menu);
        invalidate(hwnd);
        let mut opened: Option<usize> = None;
        let mut swallow_alt_up = false;
        let mut m: MSG = zeroed();
        loop {
            if GetForegroundWindow() != hwnd || IsWindow(hwnd) == 0 {
                break;
            }
            let got = GetMessageW(&mut m, null_mut(), 0, 0);
            if got <= 0 {
                if got == 0 {
                    PostQuitMessage(m.wParam as i32);
                }
                break;
            }
            let ours = m.hwnd == hwnd || IsChild(hwnd, m.hwnd) != 0;
            let focus = with(hwnd, |b| b.focus).flatten().unwrap_or(0);
            match m.message {
                WM_KEYDOWN | WM_SYSKEYDOWN if ours => {
                    let key = m.wParam as u16;
                    if key == VK_LEFT || key == VK_RIGHT {
                        let next = if key == VK_LEFT { (focus + count - 1) % count } else { (focus + 1) % count };
                        with(hwnd, |b| b.focus = Some(next));
                        invalidate(hwnd);
                    } else if key == VK_DOWN || key == VK_UP || key == VK_RETURN {
                        opened = Some(focus);
                        break;
                    } else if key == VK_ESCAPE || key == VK_F10 {
                        break;
                    } else if key == VK_MENU {
                        swallow_alt_up = true;
                    } else {
                        // Letters reach the bar as characters (access keys).
                        TranslateMessage(&m);
                    }
                }
                WM_KEYUP | WM_SYSKEYUP if ours => {
                    if m.wParam as u16 == VK_MENU && swallow_alt_up {
                        break;
                    }
                }
                WM_CHAR | WM_SYSCHAR if ours => {
                    let key = char::from_u32(m.wParam as u32).unwrap_or('\0');
                    if let Some(index) = mnemonic_index(&menu_titles(menu), key) {
                        opened = Some(index);
                        break;
                    }
                }
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN => {
                    // The click still happens (a click on a menu title opens that menu).
                    with(hwnd, |b| b.focus = None);
                    invalidate(hwnd);
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                    return;
                }
                _ => {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
        }
        with(hwnd, |b| b.focus = None);
        invalidate(hwnd);
        if let Some(index) = opened {
            open(hwnd, index, true);
        }
    }

    /// Open the menu at `index` under its title; Left/Right or the pointer move to the neighbouring menus.
    pub(crate) unsafe fn open(hwnd: HWND, mut index: usize, mut keyboard: bool) {
        let Some(menu) = with(hwnd, |b| b.menu) else { return };
        let count = menu_count(menu);
        if count == 0 || BARS.with(|b| b.borrow().iter().any(|bar| bar.open.is_some())) {
            return;
        }
        loop {
            let index_now = index.min(count - 1);
            let rect = with(hwnd, |b| {
                b.open = Some(index_now);
                b.keyboard = keyboard;
                b.switch = None;
                b.selected_menu = null_mut();
                b.selected_popup = false;
                b.menus.get(index_now).copied()
            })
            .flatten();
            invalidate(hwnd);
            UpdateWindow(hwnd);
            let (left, right) = rect.unwrap_or((0, 0));
            let row = px(hwnd)(HEIGHT);
            let mut points = [POINT { x: left, y: 0 }, POINT { x: right, y: row }];
            ClientToScreen(hwnd, &mut points[0]);
            ClientToScreen(hwnd, &mut points[1]);
            let exclude = RECT { left: points[0].x, top: points[0].y, right: points[1].x, bottom: points[1].y };
            let params = TPMPARAMS { cbSize: size_of::<TPMPARAMS>() as u32, rcExclude: exclude };
            let hook = SetWindowsHookExW(WH_MSGFILTER, Some(filter), null_mut(), GetCurrentThreadId());
            with(hwnd, |b| b.hook = hook);
            if keyboard {
                // Select the first item, as the menu bar does when it is opened from the keyboard.
                PostMessageW(hwnd, WM_KEYDOWN, VK_DOWN as WPARAM, 0);
            }
            let popup = GetSubMenu(menu, index_now as i32);
            if !popup.is_null() {
                TrackPopupMenuEx(popup, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_LEFTBUTTON | TPM_VERTICAL, exclude.left, exclude.bottom, hwnd, &params);
            }
            if !hook.is_null() {
                UnhookWindowsHookEx(hook);
            }
            match with(hwnd, |b| {
                b.hook = null_mut();
                b.switch.take()
            })
            .flatten()
            {
                Some((next, by_keyboard)) => {
                    index = next;
                    keyboard = by_keyboard;
                }
                None => break,
            }
        }
        with(hwnd, |b| b.open = None);
        invalidate(hwnd);
    }

    unsafe extern "system" fn filter(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        let state = BARS.with(|b| {
            b.borrow().iter().find(|bar| bar.open.is_some()).map(|bar| {
                (bar.hwnd, bar.menu, bar.open, menu_count(bar.menu), bar.selected_menu, bar.selected_popup, bar.hook)
            })
        });
        let Some((hwnd, menu, open, count, selected, popup, hook)) = state else {
            return CallNextHookEx(null_mut(), code, w, l);
        };
        if code == MSGF_MENU && l != 0 {
            let msg = &*(l as *const MSG);
            if let Some(open) = open.filter(|_| count > 0) {
                let top = GetSubMenu(menu, open as i32);
                let next = match msg.message {
                    WM_KEYDOWN if msg.wParam == VK_LEFT as WPARAM && (selected == top || selected.is_null()) => {
                        Some(((open + count - 1) % count, true))
                    }
                    WM_KEYDOWN if msg.wParam == VK_RIGHT as WPARAM && !popup => Some(((open + 1) % count, true)),
                    WM_MOUSEMOVE => {
                        let mut p = msg.pt;
                        ScreenToClient(hwnd, &mut p);
                        match part(hwnd, p.x, p.y) {
                            Some(Part::Menu(other)) if other != open => Some((other, false)),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                if let Some(next) = next {
                    with(hwnd, |b| b.switch = Some(next));
                    SendMessageW(hwnd, WM_CANCELMODE, 0, 0);
                    return 1;
                }
            }
        }
        CallNextHookEx(hook, code, w, l)
    }

    /// Keeps one accessible button over each caption button and menu title: UI Automation reads their names
    /// (Minimize, Maximize or Restore, Close, the menu titles) and invokes them. They are transparent to the
    /// pointer, so the row's own hit-testing (Snap Layouts on Maximize included) is unchanged, and they paint
    /// the row beneath them.
    unsafe fn sync_children(hwnd: HWND) {
        let Some((menu, menus, mut children, enabled)) = with(hwnd, |b| (b.menu, b.menus.clone(), b.children.clone(), b.enabled)) else {
            return;
        };
        let titles = menu_titles(menu);
        // Menu titles get theirs once the row has been painted (their places are measured then).
        let wanted = 3 + titles.len().min(menus.len());
        let instance = GetModuleHandleW(null());
        while children.len() < wanted {
            let child = CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                null(),
                WS_CHILD | WS_GROUP | BS_OWNERDRAW as u32 | if enabled { WS_VISIBLE } else { 0 },
                0,
                0,
                0,
                0,
                hwnd,
                null_mut(),
                instance,
                null(),
            );
            if child.is_null() {
                break;
            }
            let previous = SetWindowLongPtrW(child, GWLP_WNDPROC, child_proc as *const () as isize);
            BUTTON_PROC.with(|p| {
                if p.get() == 0 {
                    p.set(previous)
                }
            });
            children.push(child);
        }
        while children.len() > wanted {
            if let Some(child) = children.pop() {
                DestroyWindow(child);
            }
        }
        with(hwnd, |b| b.children = children.clone());
        let px = px(hwnd);
        let mut client: RECT = zeroed();
        GetClientRect(hwnd, &mut client);
        let (button, row) = (px(BUTTON_WIDTH), px(HEIGHT));
        let maximize = if IsZoomed(hwnd) != 0 { "Restore" } else { "Maximize" };
        for (i, child) in children.iter().enumerate() {
            let (text, rect) = match i {
                0..=2 => (
                    tr(["Minimize", maximize, "Close"][i]),
                    RECT { left: client.right - (3 - i as i32) * button, top: 0, right: client.right - (2 - i as i32) * button, bottom: row },
                ),
                n => {
                    let (left, right) = menus.get(n - 3).copied().unwrap_or((0, 0));
                    (titles.get(n - 3).cloned().unwrap_or_default(), RECT { left, top: px(6), right, bottom: px(34) })
                }
            };
            let mut buffer = [0u16; 128];
            let n = GetWindowTextW(*child, buffer.as_mut_ptr(), buffer.len() as i32).max(0) as usize;
            if String::from_utf16_lossy(&buffer[..n]) != text {
                SetWindowTextW(*child, wide(&text).as_ptr());
            }
            let mut now: RECT = zeroed();
            GetWindowRect(*child, &mut now);
            let mut corner = POINT { x: now.left, y: now.top };
            ScreenToClient(hwnd, &mut corner);
            let same = corner.x == rect.left && corner.y == rect.top && now.right - now.left == rect.right - rect.left && now.bottom - now.top == rect.bottom - rect.top;
            if !same {
                // Last in the tab order and each its own group: Tab and the arrow keys never land on them.
                SetWindowPos(*child, HWND_BOTTOM, rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top, SWP_NOACTIVATE);
            }
        }
    }

    unsafe extern "system" fn child_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match m {
            WM_NCHITTEST => return HTTRANSPARENT as LRESULT,
            WM_ERASEBKGND => return 1,
            BM_CLICK => {
                // Invoke: the title row acts (posted, so an automation client is not held by an open menu).
                let parent = GetParent(h);
                let id = GetDlgCtrlID(h) as usize & 0xffff;
                PostMessageW(parent, WM_COMMAND, id | ((BN_CLICKED as usize) << 16), h as LPARAM);
                return 0;
            }
            WM_SETFOCUS => {
                // Never keep the keyboard: hand it back to where it came from.
                let from = w as HWND;
                if !from.is_null() && IsWindow(from) != 0 {
                    SetFocus(from);
                }
                return 0;
            }
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = zeroed();
                let dc = BeginPaint(h, &mut ps);
                let parent = GetParent(h);
                let mut client: RECT = zeroed();
                GetClientRect(parent, &mut client);
                let mut corner = POINT { x: 0, y: 0 };
                MapWindowPoints(h, parent, &mut corner, 1);
                let background = with(parent, |b| b.options.background);
                if let Some(background) = background {
                    let mut origin: POINT = zeroed();
                    SetViewportOrgEx(dc, -corner.x, -corner.y, &mut origin);
                    let row = RECT { left: 0, top: 0, right: client.right, bottom: px(parent)(HEIGHT) };
                    ui::fill(dc, &row, background());
                    CHILD_PAINT.with(|c| c.set(true));
                    paint(parent, dc, client.right);
                    CHILD_PAINT.with(|c| c.set(false));
                    SetViewportOrgEx(dc, origin.x, origin.y, null_mut());
                }
                EndPaint(h, &ps);
                return 0;
            }
            _ => {}
        }
        let previous = BUTTON_PROC.with(|p| p.get());
        if previous == 0 {
            return DefWindowProcW(h, m, w, l);
        }
        CallWindowProcW(Some(std::mem::transmute::<isize, unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>(previous)), h, m, w, l)
    }

    /// Draw the row (the app icon is drawn by the caller in `0..MENU_LEFT`).
    pub(crate) unsafe fn paint(hwnd: HWND, dc: HDC, width: i32) {
        let px = px(hwnd);
        let p = ui::palette();
        let row = px(HEIGHT);
        let focused = GetForegroundWindow() == hwnd;
        let ink = if focused { p.text } else { p.secondary };
        let Some((menu, hover, pressed, alt, focus, open, keyboard)) = with(hwnd, |b| (b.menu, b.hover, b.pressed, b.alt, b.focus, b.open, b.keyboard)) else {
            return;
        };
        let underline = alt || focus.is_some() || (open.is_some() && keyboard);
        let font = ui::font(px(13), 400);
        let previous = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        let mut x = px(MENU_LEFT);
        let mut menus = Vec::new();
        for (index, title) in menu_titles(menu).iter().enumerate() {
            let mut units: Vec<u16> = title.encode_utf16().collect();
            let mut measure = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            DrawTextW(dc, units.as_mut_ptr(), units.len() as i32, &mut measure, DT_CALCRECT | DT_SINGLELINE);
            let w = measure.right + px(18);
            let item = RECT { left: x, top: px(6), right: x + w, bottom: px(34) };
            if open == Some(index) || focus == Some(index) || hover == Some(Part::Menu(index)) {
                let fill = if open == Some(index) { p.pressed } else { p.hover };
                let (rw, rh) = (f64::from(w), f64::from(item.bottom - item.top));
                ui::paint(dc, item, fill, 255, |s| s.round_rect(0.0, 0.0, rw, rh, f64::from(px(4))));
                SelectObject(dc, font);
                SetBkMode(dc, TRANSPARENT as i32);
            }
            SetTextColor(dc, ui::colorref(ink));
            let mut text_rect = item;
            DrawTextW(
                dc,
                units.as_mut_ptr(),
                units.len() as i32,
                &mut text_rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | if underline { 0 } else { DT_HIDEPREFIX },
            );
            menus.push((item.left, item.right));
            x += w + px(2);
        }
        SelectObject(dc, previous);
        let moved = with(hwnd, |b| {
            let moved = b.menus != menus;
            b.menus = menus;
            moved
        })
        .unwrap_or(false);
        // The one title, centred.
        let mut buffer = [0u16; 512];
        let n = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32).max(0) as usize;
        let title = String::from_utf16_lossy(&buffer[..n]);
        let text_width = ui::text_size(dc, font, &title).cx;
        let (left, right) = title_span(width, text_width, x, &px);
        if right > left {
            ui::text(dc, RECT { left, top: 0, right, bottom: row }, &title, p.secondary, font, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
        // Caption buttons: thin strokes, the close button turning red under the pointer.
        let button = px(BUTTON_WIDTH);
        let zoomed = IsZoomed(hwnd) != 0;
        for (i, part) in [Part::Minimize, Part::Maximize, Part::Close].into_iter().enumerate() {
            let area = RECT { left: width - (3 - i as i32) * button, top: 0, right: width - (2 - i as i32) * button, bottom: row };
            let hot = hover == Some(part);
            let down = pressed == Some(part);
            let close = part == Part::Close;
            if hot || down {
                let fill = if close {
                    if down { [0xc8, 0x40, 0x31] } else { [0xc4, 0x2b, 0x1c] }
                } else if down {
                    p.pressed
                } else {
                    p.hover
                };
                ui::fill(dc, &area, fill);
            }
            let glyph = if close && (hot || down) { [0xff; 3] } else { ink };
            let (cx, cy) = (f64::from(button) / 2.0, f64::from(row) / 2.0);
            let s = f64::from(px(10)) / 2.0;
            let one = f64::from(px(1)).max(1.0);
            ui::paint(dc, area, glyph, 255, |c| match part {
                Part::Minimize => c.stroke(&[(cx - s, cy), (cx + s, cy)], one, false),
                Part::Maximize if zoomed => {
                    let d = f64::from(px(2));
                    c.stroke(&[(cx - s, cy - s + d), (cx + s - d, cy - s + d), (cx + s - d, cy + s), (cx - s, cy + s)], one, true);
                    c.stroke(&[(cx - s + d, cy - s + d), (cx - s + d, cy - s), (cx + s, cy - s), (cx + s, cy + s - d), (cx + s - d, cy + s - d)], one, false);
                }
                Part::Maximize => c.stroke(&[(cx - s, cy - s), (cx + s, cy - s), (cx + s, cy + s), (cx - s, cy + s)], one, true),
                _ => {
                    c.stroke(&[(cx - s, cy - s), (cx + s, cy + s)], one, false);
                    c.stroke(&[(cx + s, cy - s), (cx - s, cy + s)], one, false);
                }
            });
        }
        if moved && !CHILD_PAINT.with(|c| c.get()) {
            // The menu titles moved (first paint, a new language, DPI): move their accessible stand-ins.
            sync_children(hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_hands_its_parts_to_windows() {
        let px = |v: i32| v;
        let menus = [(38, 80), (82, 130)];
        assert_eq!(part_at(1000 - 10, 5, 1000, &menus, px), Some(Part::Close));
        assert_eq!(part_at(1000 - 50, 5, 1000, &menus, px), Some(Part::Maximize));
        assert_eq!(part_at(1000 - 100, 5, 1000, &menus, px), Some(Part::Minimize));
        assert_eq!(part_at(20, 5, 1000, &menus, px), Some(Part::Icon));
        assert_eq!(part_at(90, 5, 1000, &menus, px), Some(Part::Menu(1)));
        assert_eq!(part_at(500, 5, 1000, &menus, px), Some(Part::Caption));
        assert_eq!(part_at(500, 40, 1000, &menus, px), None);
    }

    #[test]
    fn the_title_is_centred_but_keeps_clear_of_the_menus() {
        let px = |v: i32| v;
        assert_eq!(title_span(1000, 200, 300, px), (400, 600));
        let (left, right) = title_span(1000, 200, 500, px);
        assert_eq!(left, 516);
        assert!(right <= 1000 - 3 * BUTTON_WIDTH - 16);
    }

    #[test]
    fn access_keys_find_their_menu() {
        let titles = ["&File".to_string(), "&Edit".into(), "Fo&rmat".into(), "R&&D".into()];
        assert_eq!(mnemonic_index(&titles, 'e'), Some(1));
        assert_eq!(mnemonic_index(&titles, 'R'), Some(2));
        assert_eq!(mnemonic_index(&titles, 'd'), None);
    }
}
