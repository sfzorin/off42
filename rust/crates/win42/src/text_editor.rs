//! DOC42's text editor and Pages view in the Win32 host: line numbers beside the Rich Edit (with the caret's line
//! marked), the status-bar view switch (Formatted | Markup, Pages | Text), the read-only pages stacked on the
//! canvas, and file formats without an extension (Makefile, .gitignore). The geometry and numbering are portable
//! and unit-tested; drawing is Windows-only.
use std::path::Path;

/// Whether `path` fits a save format's extensions; an empty extension stands for names without one (Makefile,
/// Dockerfile, .gitignore).
pub fn extension_matches(extensions: &[&str], path: &Path) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => extensions.iter().any(|v| !v.is_empty() && ext.eq_ignore_ascii_case(v)),
        None => extensions.contains(&""),
    }
}

/// The open-dialog pattern of an extension (`*` for names without one).
pub fn extension_pattern(ext: &str) -> String {
    if ext.is_empty() {
        "*".into()
    } else {
        format!("*.{ext}")
    }
}

/// Start of each paragraph of the editor's raw text (paragraphs end with CR).
pub fn paragraph_starts(raw: &[u16]) -> Vec<usize> {
    std::iter::once(0).chain(raw.iter().enumerate().filter(|(_, u)| **u == 0x0D).map(|(i, _)| i + 1)).collect()
}

/// 1-based line number of the paragraph holding `index`, and whether `index` starts it.
pub fn line_number(starts: &[usize], index: usize) -> (usize, bool) {
    let n = starts.partition_point(|&s| s <= index).max(1);
    (n, starts.get(n - 1) == Some(&index))
}

/// Gutter width in pixels for `lines` lines with digits `digit` pixels wide.
pub fn gutter_width(lines: usize, digit: i32) -> i32 {
    let digits = lines.max(1).to_string().len().max(3) as i32;
    digits * digit + digit * 2
}

/// Pages of `size` points (width, height) stacked down the middle of a `client_width` wide view at `scale` pixels
/// per point with `gap` pixels around them: each page's (left, top, width, height) before scrolling, and the
/// stack's height.
pub fn page_stack(sizes: &[(f64, f64)], scale: f64, client_width: i32, gap: i32) -> (Vec<(i32, i32, i32, i32)>, i32) {
    let mut top = gap;
    let mut rects = Vec::with_capacity(sizes.len());
    for (w, h) in sizes {
        let (pw, ph) = ((w * scale).round() as i32, (h * scale).round() as i32);
        let left = ((client_width - pw) / 2).max(gap);
        rects.push((left, top, pw, ph));
        top += ph + gap;
    }
    (rects, top)
}

/// Scroll offset kept within the stack (`total` tall) in a view `view` tall.
pub fn clamp_scroll(scroll: i32, total: i32, view: i32) -> i32 {
    scroll.clamp(0, (total - view).max(0))
}

#[cfg(windows)]
pub(crate) use native::*;

#[cfg(windows)]
mod native {
    use super::*;
    use crate::{wide, App};
    use std::cell::{Cell, RefCell};
    use std::mem::zeroed;
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{Controls::*, HiDpi::GetDpiForWindow, Shell::DefSubclassProc, WindowsAndMessaging::*},
    };

    const EM_LINEINDEX: u32 = 0x00BB;
    const EM_GETFIRSTVISIBLELINE: u32 = 0x00CE;
    const EM_SETMARGINS: u32 = 0x00D3;
    const EM_POSFROMCHAR: u32 = 0x00D6;
    const EM_EXGETSEL: u32 = WM_USER + 52;
    const EC_LEFTMARGIN: usize = 1;
    const BS_PUSHLIKE_RADIO: u32 = 0x1000 | 0x0009; // BS_PUSHLIKE | BS_AUTORADIOBUTTON
    const SWITCH_BASE: isize = 0x7A00;

    thread_local! {
        /// Paragraph starts of the editor text, rebuilt after each load; `None` while the gutter is off.
        static STARTS: RefCell<Option<Vec<usize>>> = const { RefCell::new(None) };
        static GUTTER: Cell<i32> = const { Cell::new(0) };
        static SWITCH: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
        static SWITCH_ICONS: RefCell<Vec<crate::chrome::Icon>> = const { RefCell::new(Vec::new()) };
        static PAGE_SCROLL: Cell<i32> = const { Cell::new(0) };
    }

    /// After the editor was loaded: number its lines (text editor) or drop the gutter.
    pub(crate) unsafe fn editor_loaded(edit: HWND, source_editor: bool) {
        let dpi = GetDpiForWindow(edit).max(96) as i32;
        if !source_editor {
            STARTS.with(|s| *s.borrow_mut() = None);
            if GUTTER.with(|g| g.replace(0)) != 0 {
                SendMessageW(edit, EM_SETMARGINS, EC_LEFTMARGIN, 0);
            }
            return;
        }
        let raw = crate::proofing::raw_text_for_search(edit).unwrap_or_default();
        let starts = paragraph_starts(&raw);
        let width = gutter_width(starts.len(), crate::chrome::scale(dpi, 8)) + crate::chrome::scale(dpi, 8);
        STARTS.with(|s| *s.borrow_mut() = Some(starts));
        if GUTTER.with(|g| g.replace(width)) != width {
            SendMessageW(edit, EM_SETMARGINS, EC_LEFTMARGIN, width as isize);
        }
        InvalidateRect(edit, null_mut(), 0);
    }

    /// Subclass of the rich editor: paints the line-number gutter after Rich Edit paints, and repaints it when
    /// the caret or the scroll position changes.
    pub(crate) unsafe extern "system" fn gutter_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        let result = DefSubclassProc(h, m, w, l);
        let width = GUTTER.with(Cell::get);
        if width == 0 {
            return result;
        }
        match m {
            WM_PAINT => paint_gutter(h, width),
            WM_KEYUP | WM_LBUTTONUP | WM_MOUSEWHEEL | WM_VSCROLL | WM_SIZE | WM_KEYDOWN | WM_MOUSEMOVE if m != WM_MOUSEMOVE || w & 1 != 0 => {
                let mut r: RECT = zeroed();
                GetClientRect(h, &mut r);
                r.right = width;
                InvalidateRect(h, &r, 0);
            }
            _ => {}
        }
        result
    }

    unsafe fn paint_gutter(edit: HWND, width: i32) {
        let Some(starts) = STARTS.with(|s| s.borrow().clone()) else { return };
        let dc = GetDC(edit);
        if dc.is_null() {
            return;
        }
        let dpi = GetDpiForWindow(edit).max(96) as i32;
        let p = crate::chrome::palette();
        let mut client: RECT = zeroed();
        GetClientRect(edit, &mut client);
        let gutter = RECT { left: 0, top: 0, right: width - crate::chrome::scale(dpi, 6), bottom: client.bottom };
        crate::chrome::fill(dc, &RECT { right: width, ..gutter }, [255, 255, 255]);
        crate::chrome::fill(dc, &gutter, [246, 246, 246]);
        let mut range = [0i32; 2];
        SendMessageW(edit, EM_EXGETSEL, 0, range.as_mut_ptr() as isize);
        let caret = line_number(&starts, range[1].max(0) as usize).0;
        let font = crate::chrome::font(crate::chrome::scale(dpi, 12), 400);
        let previous = SelectObject(dc, font as _);
        SetBkMode(dc, TRANSPARENT as i32);
        let first = SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0).max(0);
        let line_height = crate::chrome::scale(dpi, 16);
        for line in first..first + 2000 {
            let index = SendMessageW(edit, EM_LINEINDEX, line as usize, 0);
            if index < 0 || (line > first && index == 0) {
                break;
            }
            let mut point = POINT { x: 0, y: 0 };
            SendMessageW(edit, EM_POSFROMCHAR, &mut point as *mut _ as usize, index);
            if point.y > client.bottom {
                break;
            }
            let (number, starts_paragraph) = line_number(&starts, index as usize);
            let mut row = RECT { left: 0, top: point.y, right: gutter.right - crate::chrome::scale(dpi, 4), bottom: point.y + line_height };
            if number == caret {
                // The caret's line: tinted in the gutter with an accent edge.
                crate::chrome::fill(dc, &RECT { left: 0, top: point.y, right: gutter.right, bottom: point.y + line_height }, [232, 238, 250]);
                crate::chrome::fill(dc, &RECT { left: gutter.right - crate::chrome::scale(dpi, 2), top: point.y, right: gutter.right, bottom: point.y + line_height }, [9, 105, 218]);
            }
            if starts_paragraph {
                SetTextColor(dc, crate::chrome::colorref(if number == caret { p.text } else { [130, 130, 130] }));
                let text = wide(&number.to_string());
                DrawTextW(dc, text.as_ptr(), -1, &mut row, DT_RIGHT | DT_SINGLELINE | DT_NOPREFIX);
            }
        }
        SelectObject(dc, previous);
        ReleaseDC(edit, dc);
    }

    // ----- Status-bar view buttons ------------------------------------------------------------------------------

    /// Icon of a view by its (English) title: Pages, Continuous, Text.
    pub(crate) fn view_icon(title: &str) -> crate::chrome::Icon {
        match title {
            "Pages" => crate::chrome::Icon::Page,
            "Continuous" => crate::chrome::Icon::AlignLeft,
            "Text" => crate::chrome::Icon::Code,
            _ => crate::chrome::Icon::Command,
        }
    }

    /// Accessible name and tooltip of a view button: its title and shortcut ("Pages Ctrl+1").
    pub(crate) fn view_label(app: &dyn App, id: u16, title: &str) -> String {
        let shortcut = app.command_specs().into_iter().find(|spec| spec.id == id).and_then(|spec| spec.accelerator);
        match shortcut {
            Some(shortcut) => format!("{} {shortcut}", crate::localization::text(title)),
            None => crate::localization::text(title),
        }
    }

    /// The icon a status-bar view button paints (see `custom_draw_button`).
    pub(crate) fn switch_icon(button: HWND) -> Option<crate::chrome::Icon> {
        let index = SWITCH.with(|s| s.try_borrow().ok()?.iter().position(|b| *b == button))?;
        SWITCH_ICONS.with(|icons| icons.try_borrow().ok()?.get(index).copied())
    }

    /// Extract localized labels and icons from `app.view_switch()` before releasing `STATE` borrow.
    pub(crate) fn switch_segments(app: &dyn App) -> Option<(Vec<(u16, String, crate::chrome::Icon)>, usize)> {
        app.view_switch().map(|(segs, selected)| {
            let mapped = segs
                .iter()
                .map(|&(id, title)| (id, view_label(app, id, title), view_icon(title)))
                .collect();
            (mapped, selected)
        })
    }

    /// Create, label and check the view buttons for `app`; returns whether their visibility changed.
    pub(crate) unsafe fn sync_switch(
        hwnd: HWND,
        segments: Option<(Vec<(u16, String, crate::chrome::Icon)>, usize)>,
        tooltip: HWND,
    ) -> bool {
        let wanted = segments.as_ref().map_or(0, |s| s.0.len());
        let instance = GetWindowLongPtrW(hwnd, GWLP_HINSTANCE);
        let mut buttons = SWITCH.with(|s| s.borrow().clone());
        let before = buttons.iter().filter(|b| IsWindowVisible(**b) != 0).count();
        while buttons.len() < wanted {
            let style = WS_CHILD | WS_TABSTOP | BS_PUSHLIKE_RADIO | if buttons.is_empty() { WS_GROUP } else { 0 };
            let button = CreateWindowExW(0, wide("BUTTON").as_ptr(), null_mut(), style, 0, 0, 0, 0, hwnd, (SWITCH_BASE + buttons.len() as isize) as _, instance as _, null_mut());
            if button.is_null() {
                break;
            }
            crate::theme::chrome(&[button]);
            if !tooltip.is_null() {
                let mut info: TTTOOLINFOW = zeroed();
                info.cbSize = std::mem::size_of::<TTTOOLINFOW>() as u32;
                info.uFlags = TTF_IDISHWND | TTF_SUBCLASS;
                info.hwnd = hwnd;
                info.uId = button as usize;
                let mut empty = wide("");
                info.lpszText = empty.as_mut_ptr();
                SendMessageW(tooltip, TTM_ADDTOOLW, 0, &info as *const _ as isize);
            }
            buttons.push(button);
        }
        let icons: Vec<crate::chrome::Icon> = (0..buttons.len())
            .map(|i| {
                segments
                    .as_ref()
                    .and_then(|(segs, _)| segs.get(i).map(|(_, _, icon)| *icon))
                    .unwrap_or(crate::chrome::Icon::Command)
            })
            .collect();
        SWITCH.with(|s| *s.borrow_mut() = buttons.clone());
        SWITCH_ICONS.with(|i| *i.borrow_mut() = icons);
        for (i, button) in buttons.iter().enumerate() {
            match segments.as_ref().and_then(|(segs, selected)| segs.get(i).map(|s| (s, i == *selected))) {
                Some(((id, label_str, _), checked)) => {
                    // The view's command arrives as WM_COMMAND like a menu item; the window text is the
                    // accessible name, painted as an icon.
                    SetWindowLongPtrW(*button, GWLP_ID, *id as isize);
                    let label = wide(label_str);
                    SetWindowTextW(*button, label.as_ptr());
                    if !tooltip.is_null() {
                        let mut info: TTTOOLINFOW = zeroed();
                        info.cbSize = std::mem::size_of::<TTTOOLINFOW>() as u32;
                        info.hwnd = hwnd;
                        info.uId = *button as usize;
                        info.lpszText = label.as_ptr() as *mut u16;
                        SendMessageW(tooltip, TTM_UPDATETIPTEXTW, 0, &info as *const _ as isize);
                    }
                    SendMessageW(*button, BM_SETCHECK, usize::from(checked), 0);
                    InvalidateRect(*button, null_mut(), 0);
                    ShowWindow(*button, SW_SHOW);
                }
                None => {
                    ShowWindow(*button, SW_HIDE);
                }
            }
        }
        before != wanted
    }

    /// Place the shown view buttons at the right end of the status row; returns the width they take.
    pub(crate) unsafe fn place_switch(hwnd: HWND, right: i32, top: i32, height: i32) -> i32 {
        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        let px = |v: i32| crate::chrome::scale(dpi, v);
        let shown: Vec<HWND> = SWITCH.with(|s| s.borrow().iter().copied().filter(|b| IsWindowVisible(*b) != 0).collect());
        if shown.is_empty() {
            return 0;
        }
        if height <= 0 {
            // The status row is hidden: so are the buttons.
            for button in &shown {
                MoveWindow(*button, 0, 0, 0, 0, 0);
            }
            return 0;
        }
        let side = (height - px(4)).clamp(px(16), px(28));
        let total = side * shown.len() as i32 + px(2) * (shown.len() as i32 - 1);
        let mut x = right - total - px(8);
        for button in &shown {
            MoveWindow(*button, x, top + (height - side) / 2, side, side, 1);
            x += side + px(2);
        }
        total + px(16)
    }

    // ----- Pages view ------------------------------------------------------------------------------------------

    fn scale(view: &crate::PageView, dpi: i32) -> f64 {
        f64::from(dpi) / 72.0 * f64::from(view.zoom_percent.clamp(25, 400)) / 100.0
    }

    fn sizes(view: &crate::PageView) -> Vec<(f64, f64)> {
        view.pages.iter().map(|p| (f64::from(p.geometry.width_twips) / 20.0, f64::from(p.geometry.height_twips) / 20.0)).collect()
    }

    /// Scroll the pages by `delta` pixels (or to the start/end with `i32::MIN`/`i32::MAX`).
    pub(crate) unsafe fn scroll_pages(canvas: HWND, view: &crate::PageView, delta: i32) {
        let dpi = GetDpiForWindow(canvas).max(96) as i32;
        let mut r: RECT = zeroed();
        GetClientRect(canvas, &mut r);
        let (_, total) = page_stack(&sizes(view), scale(view, dpi), r.right, crate::chrome::scale(dpi, 24));
        let next = match delta {
            i32::MIN => 0,
            i32::MAX => total,
            d => PAGE_SCROLL.with(Cell::get).saturating_add(d),
        };
        PAGE_SCROLL.with(|s| s.set(clamp_scroll(next, total, r.bottom)));
        InvalidateRect(canvas, null_mut(), 0);
    }

    pub(crate) fn reset_page_scroll() {
        PAGE_SCROLL.with(|s| s.set(0));
    }

    /// Paint the pages stacked on the grey canvas, each scene from its page's margin corner.
    pub(crate) unsafe fn paint_pages(canvas: HWND, dc: HDC, view: &crate::PageView, draw: unsafe fn(HDC, &crate::CanvasScene)) {
        let dpi = GetDpiForWindow(canvas).max(96) as i32;
        let mut r: RECT = zeroed();
        GetClientRect(canvas, &mut r);
        let memory = CreateCompatibleDC(dc);
        let bitmap = CreateCompatibleBitmap(dc, r.right.max(1), r.bottom.max(1));
        let old = SelectObject(memory, bitmap as _);
        let behind = crate::chrome::palette().canvas;
        crate::chrome::fill(memory, &r, behind);
        let s = scale(view, dpi);
        let (rects, total) = page_stack(&sizes(view), s, r.right, crate::chrome::scale(dpi, 24));
        let scroll = clamp_scroll(PAGE_SCROLL.with(Cell::get), total, r.bottom);
        PAGE_SCROLL.with(|c| c.set(scroll));
        for (page, (left, top, w, h)) in view.pages.iter().zip(rects) {
            let top = top - scroll;
            if top > r.bottom || top + h < 0 {
                continue;
            }
            let sheet = RECT { left, top, right: left + w, bottom: top + h };
            crate::chrome::page(memory, sheet, dpi, behind);
            let saved = SaveDC(memory);
            IntersectClipRect(memory, sheet.left, sheet.top, sheet.right, sheet.bottom);
            let mut scene = page.scene.clone();
            scene.viewport = crate::Viewport {
                zoom: s,
                pan: crate::Point {
                    x: f64::from(left) + f64::from(page.geometry.margin_left_twips) / 20.0 * s,
                    y: f64::from(top) + f64::from(page.geometry.margin_top_twips) / 20.0 * s,
                },
            };
            draw(memory, &scene);
            RestoreDC(memory, saved);
        }
        BitBlt(dc, 0, 0, r.right, r.bottom, memory, 0, 0, SRCCOPY);
        SelectObject(memory, old);
        DeleteObject(bitmap as _);
        DeleteDC(memory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_without_extension_match_the_empty_extension() {
        assert!(extension_matches(&[""], Path::new("C:/src/Makefile")));
        assert!(extension_matches(&[""], Path::new("/src/.gitignore")));
        assert!(extension_matches(&[""], Path::new("Dockerfile")));
        assert!(!extension_matches(&[""], Path::new("notes.txt")));
        assert!(extension_matches(&["md", "markdown"], Path::new("A.MD")));
        assert!(!extension_matches(&["md"], Path::new("Makefile")));
        assert_eq!(extension_pattern(""), "*");
        assert_eq!(extension_pattern("md"), "*.md");
    }

    #[test]
    fn line_numbers_count_paragraphs_not_wrapped_rows() {
        let raw: Vec<u16> = "one\rtwo is long\r\rfour".encode_utf16().collect();
        let starts = paragraph_starts(&raw);
        assert_eq!(starts, vec![0, 4, 16, 17]);
        assert_eq!(line_number(&starts, 0), (1, true));
        assert_eq!(line_number(&starts, 8), (2, false), "a wrapped row inside line 2 shows no number");
        assert_eq!(line_number(&starts, 16), (3, true));
        assert_eq!(line_number(&starts, 15), (2, false), "the paragraph mark belongs to its line");
        assert_eq!(line_number(&starts, 19), (4, false));
        assert_eq!(gutter_width(9, 8), 40);
        assert_eq!(gutter_width(12345, 8), 56);
    }

    #[test]
    fn pages_stack_and_scroll_within_bounds() {
        let (rects, total) = page_stack(&[(595.0, 842.0), (595.0, 842.0)], 96.0 / 72.0, 1000, 24);
        assert_eq!(rects[0], (103, 24, 793, 1123));
        assert_eq!(rects[1].1, 24 + 1123 + 24);
        assert_eq!(total, 24 + 2 * (1123 + 24));
        assert_eq!(clamp_scroll(-5, total, 700), 0);
        assert_eq!(clamp_scroll(99_999, total, 700), total - 700);
        assert_eq!(clamp_scroll(50, 300, 700), 0, "a short stack does not scroll");
    }
}
