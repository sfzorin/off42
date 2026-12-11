//! Opt-in variable-geometry native spreadsheet grid.
use crate::grid_geometry::{index_at, index_at_view, position, visible, ScrollRange};
use crate::GridRange;
use std::{
    collections::BTreeSet,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use suite42_app::sheet::formula_edit::{self, PointTarget};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{SetScrollInfo, EM_GETSEL, EM_SETSEL},
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{
            GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_BACK, VK_CONTROL,
            VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F2, VK_HOME, VK_LEFT, VK_MENU, VK_NEXT,
            VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP,
        },
        WindowsAndMessaging::*,
    },
};
pub(super) struct Snapshot {
    pub identity: (u64,u64),
    pub rows: crate::SparseTable,
    pub widths: crate::GridAxis,
    pub heights: crate::GridAxis,
    pub selected: Option<(usize, usize)>,
    pub range: Option<GridRange>,
    pub readonly: bool,
    pub frozen: (usize, usize),
    pub clipboard: Option<(u16, u16)>,
    pub choice: Option<u16>,
    pub pictures: Vec<crate::GridPicture>,
}
const HEADER: i32 = 25;
const ROW_HEADER: i32 = 64;
const COMMIT: u32 = WM_APP + 0x481;
const CANCEL: u32 = WM_APP + 0x482;
#[derive(Clone, Copy, PartialEq, Eq)]
enum PointDrag {
    Cells(usize, usize),
    Rows(usize),
    Cols(usize),
}

#[derive(Default)]
struct FormulaPointState {
    origin: Option<(usize, (usize, usize))>,
    initial_bar_text: Option<String>,
    bar_focused: bool,
    pointed: Option<(usize, usize)>,
    point_drag: Option<PointDrag>,
    last_axis: Option<PointDrag>,
    arrow_anchor: Option<(usize, usize)>,
    arrow_cursor: Option<(usize, usize)>,
    point_keyboard: bool,
}

impl FormulaPointState {
    fn clear(&mut self) {
        *self = Self::default();
    }
}

struct GridState {
    x: i64,
    y: i64,
    drag: Option<Drag>,
    selecting: bool,
    preview_selection: Option<(GridRange, (usize, usize))>,
    anchor: Option<(usize, usize)>,
    focus_pane: Option<(bool, bool)>,
    last_focus: Option<(usize,usize)>,
    last_identity: Option<(u64,u64)>,
    editor: HWND,
    committing: bool,
    picture_drag: Option<PictureDrag>,
    formula: FormulaPointState,
}
#[derive(Clone, Copy)]
struct PictureDrag {
    id: u64,
    start: (i32, i32),
    delta: (i32, i32),
}
#[derive(Clone, Copy)]
struct Drag {
    index: usize,
    start: i32,
    original: i32,
    last: i32,
    row: bool,
}
unsafe fn state(hwnd: HWND) -> Option<&'static mut GridState> {
    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut GridState).as_mut()
}
fn coordinate(l: LPARAM) -> (i32, i32) {
    (
        (l as u32 & 0xffff) as u16 as i16 as i32,
        ((l as u32 >> 16) & 0xffff) as u16 as i16 as i32,
    )
}
fn color(v: [u8; 3]) -> u32 {
    v[0] as u32 | ((v[1] as u32) << 8) | ((v[2] as u32) << 16)
}
fn selected(range: Option<GridRange>, r: usize, c: usize) -> bool {
    range.is_some_and(|v| r >= v.top && r <= v.bottom && c >= v.left && c <= v.right)
}
pub(super) fn col_label(mut c: usize) -> String {
    c += 1;
    let mut s = Vec::new();
    while c > 0 {
        c -= 1;
        s.push((b'A' + (c % 26) as u8) as char);
        c /= 26
    }
    s.iter().rev().collect()
}
unsafe fn fill(dc: HDC, rect: &RECT, c: [u8; 3]) {
    let brush = CreateSolidBrush(color(c));
    FillRect(dc, rect, brush);
    DeleteObject(brush as _);
}
unsafe fn line(dc: HDC, x1: i32, y1: i32, x2: i32, y2: i32, c: [u8; 3]) {
    let pen = CreatePen(PS_SOLID, 1, color(c));
    let old = SelectObject(dc, pen as _);
    MoveToEx(dc, x1, y1, null_mut());
    LineTo(dc, x2, y2);
    SelectObject(dc, old);
    DeleteObject(pen as _);
}
unsafe fn text(
    dc: HDC,
    rect: RECT,
    value: &str,
    c: [u8; 3],
    bold: bool,
    italic: bool,
    center: bool,
) {
    let font = CreateFontW(
        -((14.0 * super::native::grid_zoom()).round() as i32).max(6),
        0,
        0,
        0,
        if bold { 700 } else { 400 },
        italic as u32,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        0,
        0,
        crate::wide("Segoe UI").as_ptr(),
    );
    let old = SelectObject(dc, font as _);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color(c));
    let value = crate::wide(value);
    let mut rect = rect;
    DrawTextW(
        dc,
        value.as_ptr(),
        (value.len() - 1) as i32,
        &mut rect,
        DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | if center { DT_CENTER } else { DT_LEFT },
    );
    SelectObject(dc, old);
    DeleteObject(font as _);
}
fn cell_fragment(
    r: usize,
    c: usize,
    merged: Option<GridRange>,
    xs: &crate::GridAxis,
    ys: &crate::GridAxis,
    st: &GridState,
    frozen: (usize, usize),
    client: (i32, i32),
    pane: (bool, bool),
) -> Option<crate::grid_geometry::Fragment> {
    let range = merged.unwrap_or(GridRange {
        top: r,
        left: c,
        bottom: r,
        right: c,
    });
    crate::grid_geometry::pane_fragment(
        range,
        xs,
        ys,
        frozen,
        (st.x, st.y),
        (ROW_HEADER, HEADER),
        client,
        pane,
    )
}
fn rect_from_tuple(v: (i32, i32, i32, i32)) -> RECT {
    RECT {
        left: v.0,
        top: v.1,
        right: v.2,
        bottom: v.3,
    }
}

fn choice_button(snap: &Snapshot, st: &GridState, client: RECT, width: i32) -> Option<RECT> {
    let (row, column) = snap.selected?;
    snap.choice?;
    if !st.editor.is_null() || st.preview_selection.is_some() {
        return None;
    }
    let merged = super::native::grid_style(row, column).and_then(|style| style.merged);
    let preferred = st.focus_pane.unwrap_or((row < snap.frozen.0, column < snap.frozen.1));
    let fragment = cell_fragment(row, column, merged, &snap.widths, &snap.heights, st,
        snap.frozen, (client.right, client.bottom), preferred)?;
    let (left, top, right, bottom) = fragment.visible;
    (right - left >= width && bottom - top >= 10).then_some(RECT {
        left: right - width, top, right, bottom,
    })
}

pub(super) unsafe fn choice_anchor(hwnd: HWND) -> POINT {
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client);
    let rect = super::native::grid_snapshot().and_then(|snap| {
        choice_button(&snap, state(hwnd)?, client, choice_width(hwnd))
    });
    let mut point = rect.map_or(POINT { x: ROW_HEADER, y: HEADER }, |rect| POINT { x: rect.left, y: rect.bottom });
    ClientToScreen(hwnd, &mut point);
    point
}

unsafe fn choice_width(hwnd: HWND) -> i32 {
    (18 * GetDpiForWindow(hwnd).max(96) / 96) as i32
}

unsafe fn post_choice(hwnd: HWND, id: u16) {
    SetFocus(hwnd);
    PostMessageW(GetParent(hwnd), WM_COMMAND, id as usize, 0);
}

unsafe fn update_scroll(hwnd: HWND) {
    let Some((old_x,old_y))=state(hwnd).map(|s|(s.x,s.y))else{return};
    let Some(snap)=super::native::grid_snapshot()else{return};
    let mut rc=RECT::default();GetClientRect(hwnd,&mut rc);
    for (bar,total,page,old) in [(SB_HORZ,snap.widths.total(),i64::from((rc.right-ROW_HEADER).max(1)),old_x),(SB_VERT,snap.heights.total(),i64::from((rc.bottom-HEADER).max(1)),old_y)] {
        let range=ScrollRange{total,page};let pos=old.clamp(0,range.maximum());
        if let Some(st)=state(hwnd){if bar==SB_VERT{st.y=pos}else{st.x=pos}}
        let info=SCROLLINFO{cbSize:size_of::<SCROLLINFO>()as u32,fMask:SIF_RANGE|SIF_PAGE|SIF_POS,nMin:0,nMax:range.native_total()-1,nPage:range.native_page(),nPos:range.native_position(pos),..zeroed()};
        SetScrollInfo(hwnd,bar,&info,1);
    }
}
unsafe fn paint(hwnd: HWND) {
    let Some(snap) = super::native::grid_snapshot() else {
        let mut ps = PAINTSTRUCT::default();
        BeginPaint(hwnd, &mut ps);
        EndPaint(hwnd, &ps);
        return;
    };
    let Some(st) = state(hwnd) else {
        let mut ps = PAINTSTRUCT::default();
        BeginPaint(hwnd, &mut ps);
        EndPaint(hwnd, &ps);
        return;
    };
    let xs = &snap.widths;
    let ys = &snap.heights;
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut rc = RECT::default();
    GetClientRect(hwnd, &mut rc);
    let choice = choice_button(&snap, st, rc, choice_width(hwnd));
    fill(dc, &rc, [255, 255, 255]);
    let save = SaveDC(dc);
    IntersectClipRect(dc, ROW_HEADER, HEADER, rc.right, rc.bottom);
    let visible_rows=visible(ys,snap.frozen.0,st.y,HEADER,rc.bottom);
    let visible_columns=visible(xs,snap.frozen.1,st.x,ROW_HEADER,rc.right);
    let mut drawn = BTreeSet::new();
    for &r in &visible_rows {
        if snap.heights[r] <= 0 {
            continue;
        }
        let top = position(&ys, r, snap.frozen.0, st.y, HEADER);
        let bottom = top + snap.heights[r];
        if bottom <= HEADER || top >= rc.bottom {
            continue;
        }
        for &c in &visible_columns {
            if snap.widths[c] <= 0 {
                continue;
            }
            let left = position(&xs, c, snap.frozen.1, st.x, ROW_HEADER);
            let right = left + snap.widths[c];
            if right <= ROW_HEADER || left >= rc.right {
                continue;
            }
            let pane_kind = (r < snap.frozen.0, c < snap.frozen.1);
            let style = super::native::grid_style(r, c).unwrap_or_default();
            let (ar, ac) = style.merged.map_or((r, c), |m| (m.top, m.left));
            let style = super::native::grid_style(ar, ac).unwrap_or_default();
            let Some(fragment) = cell_fragment(
                ar,
                ac,
                style.merged,
                &xs,
                &ys,
                st,
                snap.frozen,
                (rc.right, rc.bottom),
                pane_kind,
            ) else {
                continue;
            };
            if !drawn.insert((ar, ac, pane_kind.0, pane_kind.1)) {
                continue;
            }
            let pane = SaveDC(dc);
            IntersectClipRect(
                dc,
                fragment.clip.0,
                fragment.clip.1,
                fragment.clip.2,
                fragment.clip.3,
            );
            let rect = rect_from_tuple(fragment.rect);
            let bg = if selected(st.preview_selection.map(|v| v.0).or(snap.range), r, c) {
                [210, 228, 252]
            } else {
                style.background.unwrap_or([255; 3])
            };
            fill(dc, &rect, bg);
            let fg = style.foreground.unwrap_or([0; 3]);
            let value = snap.rows.cell(ar,ac);
            let mut inner = RECT {
                left: rect.left + 4,
                top: rect.top,
                right: rect.right - 3,
                bottom: rect.bottom,
            };
            if Some((ar, ac)) == snap.selected {
                if let Some(button) = choice.filter(|button| button.top == fragment.visible.1 && button.right == fragment.visible.2) {
                    inner.right = inner.right.min(button.left - 2);
                }
            }
            text(dc, inner, value, fg, style.bold, style.italic, false);
            line(
                dc,
                rect.left,
                rect.bottom - 1,
                rect.right,
                rect.bottom - 1,
                [225, 227, 230],
            );
            line(
                dc,
                rect.right - 1,
                rect.top,
                rect.right - 1,
                rect.bottom,
                [225, 227, 230],
            );
            for (bit, a, b) in [
                (1, (rect.left, rect.top), (rect.right, rect.top)),
                (2, (rect.right - 1, rect.top), (rect.right - 1, rect.bottom)),
                (
                    4,
                    (rect.left, rect.bottom - 1),
                    (rect.right, rect.bottom - 1),
                ),
                (8, (rect.left, rect.top), (rect.left, rect.bottom)),
            ] {
                if style.borders & bit != 0 {
                    line(dc, a.0, a.1, b.0, b.1, [0; 3])
                }
            }
            if st.preview_selection.map(|v| v.1).or(snap.selected) == Some((ar, ac)) {
                line(
                    dc,
                    rect.left,
                    rect.top,
                    rect.right,
                    rect.top,
                    [35, 100, 210],
                );
                line(
                    dc,
                    rect.left,
                    rect.bottom - 1,
                    rect.right,
                    rect.bottom - 1,
                    [35, 100, 210],
                );
                line(
                    dc,
                    rect.left,
                    rect.top,
                    rect.left,
                    rect.bottom,
                    [35, 100, 210],
                );
                line(
                    dc,
                    rect.right - 1,
                    rect.top,
                    rect.right - 1,
                    rect.bottom,
                    [35, 100, 210],
                );
            }
            RestoreDC(dc, pane);
        }
    }
    // Objects share the cell coordinate system, including frozen-pane clipping.
    let split_x = position(xs,snap.frozen.1.min(xs.len()),usize::MAX,0,ROW_HEADER);
    let split_y = position(ys,snap.frozen.0.min(ys.len()),usize::MAX,0,HEADER);
    for picture in &snap.pictures {
        if picture.column >= snap.widths.len() || picture.row >= snap.heights.len() {
            continue;
        }
        for frozen_y in [true, false] {
            for frozen_x in [true, false] {
                let left = if frozen_x { ROW_HEADER } else { split_x };
                let top = if frozen_y { HEADER } else { split_y };
                let right = if frozen_x { split_x } else { rc.right }.min(rc.right);
                let bottom = if frozen_y { split_y } else { rc.bottom }.min(rc.bottom);
                if left >= right || top >= bottom {
                    continue;
                }
                let x = position(xs,picture.column,if frozen_x{usize::MAX}else{0},st.x,ROW_HEADER);
                let y = position(ys,picture.row,if frozen_y{usize::MAX}else{0},st.y,HEADER);
                let delta = st
                    .picture_drag
                    .filter(|drag| drag.id == picture.id)
                    .map_or((0, 0), |drag| drag.delta);
                let x = x + picture.offset_x.round() as i32 + delta.0;
                let y = y + picture.offset_y.round() as i32 + delta.1;
                if x as f64 + picture.width <= left as f64
                    || x >= right
                    || y as f64 + picture.height <= top as f64
                    || y >= bottom
                {
                    continue;
                }
                let pane = SaveDC(dc);
                IntersectClipRect(dc, left, top, right, bottom);
                super::native::draw_rgba(
                    dc,
                    x as f64,
                    y as f64,
                    picture.width,
                    picture.height,
                    picture.pixel_width,
                    picture.pixel_height,
                    &picture.rgba,
                );
                if picture.selected {
                    let right = x + picture.width.round() as i32;
                    let bottom = y + picture.height.round() as i32;
                    for (a, b) in [
                        ((x, y), (right, y)),
                        ((right, y), (right, bottom)),
                        ((right, bottom), (x, bottom)),
                        ((x, bottom), (x, y)),
                    ] {
                        line(dc, a.0, a.1, b.0, b.1, [35, 100, 210]);
                    }
                }
                RestoreDC(dc, pane);
            }
        }
    }
    if let Some(button) = choice {
        let mut button = button;
        DrawFrameControl(dc, &mut button, DFC_SCROLL, DFCS_SCROLLDOWN);
    }
    if let Some((active_edit, _)) = active_formula_edit(hwnd) {
        let (ftext, _) = read_edit_text_and_sel(active_edit);
        if ftext.starts_with('=') && !xs.is_empty() && !ys.is_empty() {
            let sheets = super::native::grid_sheets();
            let cur_name = sheets.as_ref().and_then(|(n, c)| n.get(*c).cloned());
            let same_origin = st
                .formula
                .origin
                .zip(sheets.as_ref().map(|(_, c)| *c))
                .is_none_or(|((orig, _), cur)| orig == cur);
            for fref in formula_edit::find_references(&ftext) {
                let show_here = match (&fref.sheet, &cur_name) {
                    (Some(s), Some(cur)) => s.eq_ignore_ascii_case(cur),
                    (Some(_), None) => false,
                    (None, _) => same_origin,
                };
                if !show_here {
                    continue;
                }
                let range = match fref.target {
                    PointTarget::Cells { top, left, bottom, right } => GridRange {
                        top: top.min(ys.len() - 1),
                        left: left.min(xs.len() - 1),
                        bottom: bottom.min(ys.len() - 1),
                        right: right.min(xs.len() - 1),
                    },
                    PointTarget::Rows { first, last } => GridRange {
                        top: first.min(ys.len() - 1),
                        left: 0,
                        bottom: last.min(ys.len() - 1),
                        right: xs.len() - 1,
                    },
                    PointTarget::Columns { first, last } => GridRange {
                        top: 0,
                        left: first.min(xs.len() - 1),
                        bottom: ys.len() - 1,
                        right: last.min(xs.len() - 1),
                    },
                };
                for pane_kind in [(true, true), (true, false), (false, true), (false, false)] {
                    let Some(frag) = crate::grid_geometry::pane_fragment(
                        range,
                        xs,
                        ys,
                        snap.frozen,
                        (st.x, st.y),
                        (ROW_HEADER, HEADER),
                        (rc.right, rc.bottom),
                        pane_kind,
                    ) else {
                        continue;
                    };
                    let pane_dc = SaveDC(dc);
                    IntersectClipRect(dc, frag.clip.0, frag.clip.1, frag.clip.2, frag.clip.3);
                    let rbox = rect_from_tuple(frag.rect);
                    let pen = CreatePen(PS_SOLID, 2, color(fref.color));
                    let old_pen = SelectObject(dc, pen as _);
                    let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
                    Rectangle(
                        dc,
                        rbox.left + 1,
                        rbox.top + 1,
                        (rbox.right - 1).max(rbox.left + 2),
                        (rbox.bottom - 1).max(rbox.top + 2),
                    );
                    SelectObject(dc, old_brush);
                    SelectObject(dc, old_pen);
                    DeleteObject(pen as _);
                    RestoreDC(dc, pane_dc);
                }
            }
        }
    }
    RestoreDC(dc, save);
    let header = RECT {
        left: 0,
        top: 0,
        right: rc.right,
        bottom: HEADER,
    };
    fill(dc, &header, [248, 249, 250]);
    let left = RECT {
        left: 0,
        top: HEADER,
        right: ROW_HEADER,
        bottom: rc.bottom,
    };
    fill(dc, &left, [248, 249, 250]);
    for &c in &visible_columns {
        if snap.widths[c] <= 0 {
            continue;
        }
        let a = position(&xs, c, snap.frozen.1, st.x, ROW_HEADER);
        let b = a + snap.widths[c];
        let pane = SaveDC(dc);
        let split = position(xs,snap.frozen.1.min(xs.len()),usize::MAX,0,ROW_HEADER);
        IntersectClipRect(
            dc,
            if c < snap.frozen.1 { ROW_HEADER } else { split },
            0,
            if c < snap.frozen.1 {
                split.min(rc.right)
            } else {
                rc.right
            },
            HEADER,
        );
        if b <= ROW_HEADER || a >= rc.right {
            RestoreDC(dc, pane);
            continue;
        }
        text(
            dc,
            RECT {
                left: a.max(ROW_HEADER),
                top: 0,
                right: b,
                bottom: HEADER,
            },
            &col_label(c),
            [45; 3],
            true,
            false,
            true,
        );
        line(dc, b - 1, 0, b - 1, HEADER, [218, 220, 224]);
        RestoreDC(dc, pane);
    }
    for &r in &visible_rows {
        if snap.heights[r] <= 0 {
            continue;
        }
        let a = position(&ys, r, snap.frozen.0, st.y, HEADER);
        let b = a + snap.heights[r];
        let pane = SaveDC(dc);
        let split = position(ys,snap.frozen.0.min(ys.len()),usize::MAX,0,HEADER);
        IntersectClipRect(
            dc,
            0,
            if r < snap.frozen.0 { HEADER } else { split },
            ROW_HEADER,
            if r < snap.frozen.0 {
                split.min(rc.bottom)
            } else {
                rc.bottom
            },
        );
        if b <= HEADER || a >= rc.bottom {
            RestoreDC(dc, pane);
            continue;
        }
        text(
            dc,
            RECT {
                left: 0,
                top: a.max(HEADER),
                right: ROW_HEADER - 4,
                bottom: b,
            },
            &super::native::grid_row_label(r),
            [45; 3],
            false,
            false,
            true,
        );
        line(dc, 0, b - 1, ROW_HEADER, b - 1, [218, 220, 224]);
        RestoreDC(dc, pane);
    }
    line(dc, ROW_HEADER - 1, 0, ROW_HEADER - 1, rc.bottom, [200, 204, 210]);
    line(dc, 0, HEADER - 1, rc.right, HEADER - 1, [200, 204, 210]);
    if let Some(d) = st.drag {
        if d.row {
            line(dc, 0, d.last, rc.right, d.last, [35, 100, 210])
        } else {
            line(dc, d.last, 0, d.last, rc.bottom, [35, 100, 210])
        }
    }
    EndPaint(hwnd, &ps);
}
fn utf16_to_byte_offset(text: &str, u16_offset: usize) -> usize {
    let mut seen_u16 = 0usize;
    for (byte_idx, ch) in text.char_indices() {
        if seen_u16 >= u16_offset {
            return byte_idx;
        }
        seen_u16 += ch.len_utf16();
    }
    text.len()
}

fn byte_to_utf16_offset(text: &str, byte_offset: usize) -> usize {
    let mut end = byte_offset.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].encode_utf16().count()
}

unsafe fn read_edit_text_and_sel(edit: HWND) -> (String, (usize, usize)) {
    let len = GetWindowTextLengthW(edit).max(0) as usize;
    let mut buf = vec![0u16; len + 1];
    let count = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
    let text = String::from_utf16_lossy(&buf[..count]);
    let mut s_u16: u32 = 0;
    let mut e_u16: u32 = 0;
    SendMessageW(
        edit,
        EM_GETSEL,
        (&mut s_u16 as *mut u32) as usize,
        (&mut e_u16 as *mut u32) as isize,
    );
    let sb = utf16_to_byte_offset(&text, s_u16 as usize);
    let eb = utf16_to_byte_offset(&text, e_u16 as usize);
    (text, (sb.min(eb), sb.max(eb)))
}

unsafe fn active_formula_edit(hwnd: HWND) -> Option<(HWND, bool)> {
    let st = state(hwnd)?;
    if !st.editor.is_null() {
        return Some((st.editor, true));
    }
    let bar = super::native::formula_bar_hwnd()?;
    if GetFocus() == bar || st.formula.bar_focused {
        return Some((bar, false));
    }
    None
}

unsafe fn ensure_formula_origin(hwnd: HWND) {
    let Some(st) = state(hwnd) else { return };
    if st.formula.origin.is_none() {
        let sheet = super::native::grid_sheets().map_or(0, |(_, cur)| cur);
        let cell = super::native::grid_snapshot()
            .and_then(|s| s.selected)
            .unwrap_or((0, 0));
        st.formula.origin = Some((sheet, cell));
    }
}

pub(super) unsafe fn formula_origin(hwnd: HWND) -> Option<(usize, (usize, usize))> {
    state(hwnd).and_then(|st| st.formula.origin)
}

pub(super) unsafe fn is_formula_editing(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    let Some((edit, _)) = active_formula_edit(hwnd) else {
        return false;
    };
    let (text, _) = read_edit_text_and_sel(edit);
    text.starts_with('=')
}

pub(super) unsafe fn is_pointing(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    if super::native::grid_snapshot().is_none_or(|s| s.readonly) {
        return false;
    }
    let Some((edit, _)) = active_formula_edit(hwnd) else {
        return false;
    };
    let pointed = state(hwnd).and_then(|st| st.formula.pointed);
    let (text, (_, caret)) = read_edit_text_and_sel(edit);
    formula_edit::can_insert_reference(&text, caret, pointed)
}

unsafe fn cross_sheet_target_name(hwnd: HWND) -> Option<String> {
    let (names, current) = super::native::grid_sheets()?;
    let origin_sheet = state(hwnd)
        .and_then(|st| st.formula.origin.map(|(s, _)| s))
        .unwrap_or(current);
    if origin_sheet != current {
        names.get(current).cloned()
    } else {
        None
    }
}

unsafe fn apply_pointed_reference(hwnd: HWND, target: PointTarget, replace: bool) -> bool {
    let Some((edit, in_cell)) = active_formula_edit(hwnd) else {
        return false;
    };
    ensure_formula_origin(hwnd);
    let pointed_prev = state(hwnd).and_then(|st| st.formula.pointed);
    let sheet_name = cross_sheet_target_name(hwnd);
    let (text, sel) = read_edit_text_and_sel(edit);
    if !replace && !formula_edit::can_insert_reference(&text, sel.1, pointed_prev) {
        return false;
    }
    let (next, pointed_span, new_caret_byte) = formula_edit::insert_reference(
        &text,
        sel,
        pointed_prev,
        sheet_name.as_deref(),
        target,
        replace,
    );
    let new_caret_u16 = byte_to_utf16_offset(&next, new_caret_byte);
    if let Some(st) = state(hwnd) {
        st.formula.pointed = Some(pointed_span);
        st.formula.point_keyboard = true;
    }
    SetWindowTextW(edit, crate::wide(&next).as_ptr());
    SetFocus(edit);
    SendMessageW(edit, EM_SETSEL, new_caret_u16, new_caret_u16 as isize);
    if in_cell {
        super::native::grid_sync_formula_bar_preview(&next);
    } else {
        super::native::grid_apply_formula_bar_live(&next);
    }
    InvalidateRect(hwnd, null(), 0);
    true
}

pub(super) unsafe fn begin_cross_sheet_point(hwnd: HWND, target_sheet: usize) {
    ensure_formula_origin(hwnd);
    let origin_sheet = state(hwnd).and_then(|st| st.formula.origin.map(|(s, _)| s));
    let in_cell_edit = state(hwnd).map(|st| st.editor).filter(|h| !h.is_null());
    if let Some(st) = state(hwnd) {
        st.formula.point_drag = None;
        st.formula.arrow_anchor = None;
        st.formula.arrow_cursor = None;
    }
    super::native::grid_select_sheet_preview(target_sheet);
    if let Some(edit) = in_cell_edit {
        if origin_sheet == Some(target_sheet) {
            position_editor(hwnd);
        } else {
            MoveWindow(edit, -10000, -10000, 1, 1, 0);
        }
        let (text, (_, caret)) = read_edit_text_and_sel(edit);
        let u16_pos = byte_to_utf16_offset(&text, caret);
        SetFocus(edit);
        SendMessageW(edit, EM_SETSEL, u16_pos, u16_pos as isize);
    } else if let Some(bar) = super::native::formula_bar_hwnd() {
        let (text, (_, caret)) = read_edit_text_and_sel(bar);
        let u16_pos = byte_to_utf16_offset(&text, caret);
        SetFocus(bar);
        SendMessageW(bar, EM_SETSEL, u16_pos, u16_pos as isize);
    }
    InvalidateRect(hwnd, null(), 0);
}

pub(super) unsafe fn on_formula_bar_focus(hwnd: HWND, focused: bool) {
    let Some(st) = state(hwnd) else { return };
    st.formula.bar_focused = focused;
    if focused {
        if st.formula.initial_bar_text.is_none() {
            if let Some(bar) = super::native::formula_bar_hwnd() {
                let (text, (_, caret)) = read_edit_text_and_sel(bar);
                st.formula.point_keyboard = formula_edit::can_insert_reference(&text, caret, None);
                st.formula.initial_bar_text = Some(text);
            }
        }
        ensure_formula_origin(hwnd);
    }
    InvalidateRect(hwnd, null(), 0);
}

pub(super) unsafe fn on_formula_bar_changed(hwnd: HWND) {
    InvalidateRect(hwnd, null(), 0);
}

pub(super) unsafe fn activate_fx(hwnd: HWND) {
    if super::native::grid_snapshot().is_none_or(|s| s.readonly) {
        return;
    }
    if let Some((edit, _)) = active_formula_edit(hwnd) {
        let (mut text, _) = read_edit_text_and_sel(edit);
        if !text.starts_with('=') {
            text = format!("={text}");
            SetWindowTextW(edit, crate::wide(&text).as_ptr());
        }
        let end_u16 = byte_to_utf16_offset(&text, text.len());
        if let Some(st) = state(hwnd) {
            st.formula.pointed = None;
            st.formula.point_keyboard = true;
        }
        SetFocus(edit);
        SendMessageW(edit, EM_SETSEL, end_u16, end_u16 as isize);
        if Some(edit) == super::native::formula_bar_hwnd() {
            super::native::grid_apply_formula_bar_live(&text);
        } else {
            super::native::grid_sync_formula_bar_preview(&text);
        }
        InvalidateRect(hwnd, null(), 0);
        return;
    }
    let Some(bar) = super::native::formula_bar_hwnd() else {
        return;
    };
    ensure_formula_origin(hwnd);
    let (orig_text, _) = read_edit_text_and_sel(bar);
    if let Some(st) = state(hwnd) {
        st.formula.initial_bar_text = Some(orig_text.clone());
        st.formula.bar_focused = true;
        st.formula.pointed = None;
        st.formula.point_keyboard = true;
    }
    let next = if orig_text.starts_with('=') {
        orig_text
    } else {
        format!("={orig_text}")
    };
    let end_u16 = byte_to_utf16_offset(&next, next.len());
    SetWindowTextW(bar, crate::wide(&next).as_ptr());
    SetFocus(bar);
    SendMessageW(bar, EM_SETSEL, end_u16, end_u16 as isize);
    super::native::grid_apply_formula_bar_live(&next);
    InvalidateRect(hwnd, null(), 0);
}

unsafe fn step_point_arrow(hwnd: HWND, edit: HWND, key: u16, shift: bool) -> bool {
    let Some(snap) = super::native::grid_snapshot() else {
        return false;
    };
    if snap.readonly || snap.rows.is_empty() || snap.widths.is_empty() {
        return false;
    }
    let Some((point_kb, pointed, origin, anchor_prev, cursor_prev)) = state(hwnd).map(|st| {
        (
            st.formula.point_keyboard,
            st.formula.pointed,
            st.formula.origin,
            st.formula.arrow_anchor,
            st.formula.arrow_cursor,
        )
    }) else {
        return false;
    };
    if !point_kb {
        return false;
    }
    let (text, (_, caret)) = read_edit_text_and_sel(edit);
    if !formula_edit::can_insert_reference(&text, caret, pointed) {
        return false;
    }
    let cur_sheet = super::native::grid_sheets().map_or(0, |(_, cur)| cur);
    let base = origin
        .filter(|(s, _)| *s == cur_sheet)
        .map(|(_, cell)| cell)
        .or(snap.selected)
        .unwrap_or((0, 0));
    let cur = cursor_prev.unwrap_or(base);
    let (dr, dc): (isize, isize) = match key {
        VK_UP => (-1, 0),
        VK_DOWN => (1, 0),
        VK_LEFT => (0, -1),
        VK_RIGHT => (0, 1),
        _ => return false,
    };
    let nr = (cur.0 as isize + dr).clamp(0, snap.rows.len().saturating_sub(1) as isize) as usize;
    let nc = (cur.1 as isize + dc).clamp(0, snap.widths.len().saturating_sub(1) as isize) as usize;
    let anc = if shift { anchor_prev.unwrap_or(cur) } else { (nr, nc) };
    if let Some(st) = state(hwnd) {
        st.formula.arrow_anchor = Some(anc);
        st.formula.arrow_cursor = Some((nr, nc));
    }
    let ok = apply_pointed_reference(hwnd, PointTarget::cells(anc.0, anc.1, nr, nc), true);
    if ok {
        ensure_visible(hwnd, nr, nc);
    }
    ok
}

unsafe fn sync_edit_post_key(hwnd: HWND, edit: HWND, in_cell: bool) {
    let (text, (_, caret)) = read_edit_text_and_sel(edit);
    if let Some(st) = state(hwnd) {
        st.formula.pointed = None;
        st.formula.arrow_anchor = None;
        st.formula.arrow_cursor = None;
        st.formula.point_keyboard = formula_edit::can_insert_reference(&text, caret, None);
    }
    if in_cell {
        super::native::grid_sync_formula_bar_preview(&text);
    }
    InvalidateRect(hwnd, null(), 0);
}

pub(super) unsafe fn formula_bar_mouse_down(hwnd: HWND) {
    if let Some(st) = state(hwnd) {
        st.formula.point_keyboard = false;
        st.formula.pointed = None;
    }
}

pub(super) unsafe fn formula_bar_key(hwnd: HWND, bar: HWND, msg: u32, w: WPARAM) -> Option<LRESULT> {
    if hwnd.is_null() {
        return None;
    }
    if msg == WM_KEYDOWN {
        let key = w as u16;
        let shift = GetKeyState(VK_SHIFT as i32) < 0;
        let alt = GetKeyState(VK_MENU as i32) < 0;
        if key == VK_F2 {
            if let Some(st) = state(hwnd) {
                st.formula.point_keyboard = !st.formula.point_keyboard;
            }
            return Some(0);
        }
        if key == VK_ESCAPE {
            let (origin, initial) = state(hwnd)
                .map(|st| {
                    let o = st.formula.origin;
                    let init = st.formula.initial_bar_text.clone();
                    st.formula.clear();
                    (o, init)
                })
                .unwrap_or((None, None));
            if let Some(initial) = initial {
                let _ = super::native::grid_commit_at(origin, initial);
            } else if let Some((sheet, (r, c))) = origin {
                super::native::grid_select_sheet_preview(sheet);
                super::native::grid_select(r, c);
            }
            SetFocus(hwnd);
            InvalidateRect(hwnd, null(), 0);
            return Some(0);
        }
        if key == VK_RETURN && !alt {
            let (text, _) = read_edit_text_and_sel(bar);
            let origin = state(hwnd).and_then(|st| st.formula.origin);
            if super::native::grid_commit_at(origin, text) {
                if let Some(st) = state(hwnd) {
                    st.formula.clear();
                }
                move_selection(hwnd, if shift { VK_UP } else { VK_DOWN }, false);
                SetFocus(hwnd);
            }
            return Some(0);
        }
        if key == VK_TAB {
            let (text, _) = read_edit_text_and_sel(bar);
            let origin = state(hwnd).and_then(|st| st.formula.origin);
            if super::native::grid_commit_at(origin, text) {
                if let Some(st) = state(hwnd) {
                    st.formula.clear();
                }
                move_selection(hwnd, VK_TAB, shift);
                SetFocus(hwnd);
            }
            return Some(0);
        }
        if matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) && step_point_arrow(hwnd, bar, key, shift) {
            return Some(0);
        }
    }
    None
}

pub(super) unsafe fn formula_bar_post_mutation(hwnd: HWND, bar: HWND) {
    if !hwnd.is_null() {
        sync_edit_post_key(hwnd, bar, false);
    }
}

unsafe fn finish_formula_bar_if_needed(hwnd: HWND) {
    let origin = state(hwnd).and_then(|st| {
        let o = st.formula.origin;
        st.formula.clear();
        o
    });
    if let Some((orig_sheet, (r, c))) = origin {
        if super::native::grid_sheets().map(|(_, cur)| cur) != Some(orig_sheet) {
            if let Some(bar) = super::native::formula_bar_hwnd() {
                let (text, _) = read_edit_text_and_sel(bar);
                let _ = super::native::grid_commit_at(Some((orig_sheet, (r, c))), text);
            }
        }
    }
}

unsafe fn scroll_keep_editor(hwnd: HWND, vertical: bool, code: i32) {
    let Some(snap) = super::native::grid_snapshot() else { return };
    let Some(st) = state(hwnd) else { return };
    let mut rc = RECT::default();
    GetClientRect(hwnd, &mut rc);
    let bar = if vertical { SB_VERT } else { SB_HORZ };
    let range = ScrollRange {
        total: if vertical { snap.heights.total() } else { snap.widths.total() },
        page: i64::from(if vertical { rc.bottom - HEADER } else { rc.right - ROW_HEADER }).max(1),
    };
    let mut info = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_ALL,
        ..zeroed()
    };
    GetScrollInfo(hwnd, bar, &mut info);
    let pos = if vertical { &mut st.y } else { &mut st.x };
    *pos = match code {
        SB_LINEUP => pos.saturating_sub(20),
        SB_LINEDOWN => pos.saturating_add(20),
        SB_PAGEUP => pos.saturating_sub(range.page),
        SB_PAGEDOWN => pos.saturating_add(range.page),
        SB_THUMBTRACK | SB_THUMBPOSITION => range.logical_position(info.nTrackPos),
        SB_TOP => 0,
        SB_BOTTOM => range.maximum(),
        _ => *pos,
    };
    extend_view(hwnd);
    update_scroll(hwnd);
    if super::native::grid_sheets().map(|(_, cur)| cur)
        == state(hwnd).and_then(|st| st.formula.origin.map(|(s, _)| s))
    {
        position_editor(hwnd);
    }
    InvalidateRect(hwnd, null(), 0);
}

unsafe fn hit(hwnd: HWND, x: i32, y: i32) -> Option<((usize, usize), (bool, bool))> {
    if x < ROW_HEADER || y < HEADER {
        return None;
    }
    let st = state(hwnd)?;
    let snap = super::native::grid_snapshot()?;
    let xs = &snap.widths;
    let ys = &snap.heights;
    let c = index_at_view(&xs, x, snap.frozen.1, st.x, ROW_HEADER)?;
    let r = index_at_view(&ys, y, snap.frozen.0, st.y, HEADER)?;
    let anchor = super::native::grid_style(r, c)
        .and_then(|s| s.merged)
        .map_or((r, c), |m| (m.top, m.left));
    Some((anchor, (r < snap.frozen.0, c < snap.frozen.1)))
}
unsafe fn finish_editor(hwnd: HWND, commit: bool) -> bool {
    let Some(st) = state(hwnd) else { return true };
    if st.editor.is_null() || st.committing {
        return true;
    }
    let edit = st.editor;
    let origin = st.formula.origin;
    if commit {
        let len = GetWindowTextLengthW(edit).max(0) as usize;
        let mut buf = vec![0u16; len + 1];
        let count = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        let value = String::from_utf16_lossy(&buf[..count]);
        st.committing = true;
        let ok = super::native::grid_commit_at(origin, value);
        let Some(st) = state(hwnd) else { return ok };
        st.committing = false;
        if !ok {
            SetFocus(edit);
            return false;
        }
    } else if let Some((orig_sheet, (r, c))) = origin {
        if super::native::grid_sheets().map(|(_, cur)| cur) != Some(orig_sheet) {
            super::native::grid_select_sheet_preview(orig_sheet);
            super::native::grid_select(r, c);
        }
    }
    let Some(st) = state(hwnd) else { return true };
    st.formula.clear();
    st.editor = null_mut();
    DestroyWindow(edit);
    if !commit {
        super::native::grid_sync_formula_bar_preview(&super::native::grid_editor_text());
    }
    InvalidateRect(hwnd, null(), 0);
    true
}
unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let old = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    let parent = GetParent(hwnd);
    if msg == WM_LBUTTONDOWN {
        if let Some(st) = state(parent) {
            st.formula.point_keyboard = false;
            st.formula.pointed = None;
        }
    }
    if msg == WM_KEYDOWN {
        let key = w as u16;
        let shift = GetKeyState(VK_SHIFT as i32) < 0;
        if key == VK_ESCAPE {
            SendMessageW(parent, CANCEL, 0, 0);
            return 0;
        }
        if key == VK_F2 {
            if let Some(st) = state(parent) {
                st.formula.point_keyboard = !st.formula.point_keyboard;
            }
            return 0;
        }
        if key == VK_TAB {
            SendMessageW(parent, COMMIT, 0, 0);
            if IsWindow(hwnd) == 0 {
                SendMessageW(parent, WM_KEYDOWN, VK_TAB as usize, 0);
            }
            return 0;
        }
        if key == VK_RETURN && GetKeyState(VK_MENU as i32) >= 0 {
            SendMessageW(parent, COMMIT, 0, 0);
            if IsWindow(hwnd) == 0 {
                move_selection(parent, if shift { VK_UP } else { VK_DOWN }, false);
            }
            return 0;
        }
        if matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN)
            && step_point_arrow(parent, hwnd, key, shift)
        {
            return 0;
        }
    }
    let proc: WNDPROC = std::mem::transmute(old);
    let res = CallWindowProcW(proc, hwnd, msg, w, l);
    if IsWindow(hwnd) != 0
        && (msg == WM_CHAR
            || (msg == WM_KEYDOWN && matches!(w as u16, VK_BACK | VK_DELETE)))
    {
        sync_edit_post_key(parent, hwnd, true);
    }
    res
}
unsafe fn begin_editor(hwnd: HWND, replace: bool) {
    let Some(snap) = super::native::grid_snapshot() else {
        return;
    };
    if snap.readonly {
        return;
    }
    let Some((r, c)) = snap.selected else { return };
    let Some(st) = state(hwnd) else { return };
    if !st.editor.is_null() {
        SetFocus(st.editor);
        return;
    }
    let xs = &snap.widths;
    let ys = &snap.heights;
    let style = super::native::grid_style(r, c).unwrap_or_default();
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client);
    let preferred = st
        .focus_pane
        .unwrap_or((r < snap.frozen.0, c < snap.frozen.1));
    let fragment = cell_fragment(
        r,
        c,
        style.merged,
        &xs,
        &ys,
        st,
        snap.frozen,
        (client.right, client.bottom),
        preferred,
    )
    .or_else(|| {
        [(true, true), (true, false), (false, true), (false, false)]
            .into_iter()
            .find_map(|pane| {
                cell_fragment(
                    r,
                    c,
                    style.merged,
                    &xs,
                    &ys,
                    st,
                    snap.frozen,
                    (client.right, client.bottom),
                    pane,
                )
            })
    });
    let Some(fragment) = fragment else {
        return;
    };
    let rect = rect_from_tuple(fragment.visible);
    if rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    let value = if replace {
        String::new()
    } else {
        super::native::grid_editor_text()
    };
    let instance = GetModuleHandleW(null());
    let edit = CreateWindowExW(
        WS_EX_CLIENTEDGE,
        crate::wide("EDIT").as_ptr(),
        crate::wide(&value).as_ptr(),
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | ES_MULTILINE as u32
            | ES_AUTOVSCROLL as u32
            | ES_WANTRETURN as u32,
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
        hwnd,
        null_mut(),
        instance,
        null(),
    );
    if edit.is_null() {
        return;
    }
    let old = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as usize as isize);
    if old == 0 {
        DestroyWindow(edit);
        return;
    }
    SetWindowLongPtrW(edit, GWLP_USERDATA, old);
    let cur_sheet = super::native::grid_sheets().map_or(0, |(_, cur)| cur);
    st.formula.clear();
    st.formula.origin = Some((cur_sheet, (r, c)));
    st.formula.point_keyboard = replace;
    st.editor = edit;
    SetFocus(edit);
    if !replace {
        SendMessageW(edit, EM_SETSEL, 0, -1);
    }
}
unsafe fn position_editor(hwnd: HWND) {
    let Some(edit) = state(hwnd).map(|s| s.editor).filter(|h| !h.is_null()) else {
        return;
    };
    if state(hwnd)
        .and_then(|st| st.formula.origin.map(|(s, _)| s))
        .zip(super::native::grid_sheets().map(|(_, cur)| cur))
        .is_some_and(|(orig, cur)| orig != cur)
    {
        MoveWindow(edit, -10000, -10000, 1, 1, 0);
        return;
    }
    let Some(snap) = super::native::grid_snapshot() else {
        return;
    };
    let Some((r, c)) = snap.selected else { return };
    let Some(st) = state(hwnd) else { return };
    let xs = &snap.widths;
    let ys = &snap.heights;
    let style = super::native::grid_style(r, c).unwrap_or_default();
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client);
    let preferred = st
        .focus_pane
        .unwrap_or((r < snap.frozen.0, c < snap.frozen.1));
    let fragment = cell_fragment(
        r,
        c,
        style.merged,
        &xs,
        &ys,
        st,
        snap.frozen,
        (client.right, client.bottom),
        preferred,
    )
    .or_else(|| {
        [(true, true), (true, false), (false, true), (false, false)]
            .into_iter()
            .find_map(|pane| {
                cell_fragment(
                    r,
                    c,
                    style.merged,
                    &xs,
                    &ys,
                    st,
                    snap.frozen,
                    (client.right, client.bottom),
                    pane,
                )
            })
    });
    let Some(fragment) = fragment else {
        return;
    };
    let rect = rect_from_tuple(fragment.visible);
    if rect.right > rect.left && rect.bottom > rect.top {
        MoveWindow(
            edit,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            1,
        );
    }
}
pub(super) unsafe fn finish_pending(hwnd: HWND) -> bool {
    finish_formula_bar_if_needed(hwnd);
    finish_editor(hwnd, true)
}
/// Scroll offset that shows the span `start..end` (offsets past the frozen panes at `frozen`) in a
/// `page` of scrollable pixels. A view with no scrollable area keeps its offset: a grid that has not
/// been laid out yet must not scroll its first cells out of sight.
fn reveal(scroll: i64, start: i64, end: i64, frozen: i64, page: i64) -> i64 {
    if page <= 0 {
        scroll
    } else if start < scroll + frozen {
        start - frozen
    } else if end > scroll + page {
        end - page
    } else {
        scroll
    }
}
/// Scrolls the cell into view; false while the grid has no client area beyond its headers.
unsafe fn ensure_visible(hwnd: HWND, row: usize, col: usize) -> bool {
    let Some(snap) = super::native::grid_snapshot() else {
        return false;
    };
    let Some(st) = state(hwnd) else { return false };
    let xs = &snap.widths;
    let ys = &snap.heights;
    if row >= ys.len() || col >= xs.len() {
        return true;
    }
    let mut rc = RECT::default();
    GetClientRect(hwnd, &mut rc);
    let w = i64::from(rc.right - ROW_HEADER);
    let h = i64::from(rc.bottom - HEADER);
    if w <= 0 || h <= 0 {
        return false;
    }
    if col >= snap.frozen.1 {
        st.x = reveal(st.x, xs.offset(col), xs.offset(col + 1), xs.offset(snap.frozen.1.min(xs.len())), w);
    }
    if row >= snap.frozen.0 {
        st.y = reveal(st.y, ys.offset(row), ys.offset(row + 1), ys.offset(snap.frozen.0.min(ys.len())), h);
    }
    update_scroll(hwnd);
    InvalidateRect(hwnd, null(), 0);
    true
}
unsafe fn scroll(hwnd:HWND,vertical:bool,code:i32) {
    if !finish_editor(hwnd,true){return}
    let Some(snap)=super::native::grid_snapshot()else{return};
    let Some(st)=state(hwnd)else{return};
    let mut rc=RECT::default();GetClientRect(hwnd,&mut rc);
    let bar=if vertical{SB_VERT}else{SB_HORZ};
    let range=ScrollRange{total:if vertical{snap.heights.total()}else{snap.widths.total()},page:i64::from(if vertical{rc.bottom-HEADER}else{rc.right-ROW_HEADER}).max(1)};
    let mut info=SCROLLINFO{cbSize:size_of::<SCROLLINFO>()as u32,fMask:SIF_ALL,..zeroed()};GetScrollInfo(hwnd,bar,&mut info);
    let pos=if vertical{&mut st.y}else{&mut st.x};
    *pos=match code {SB_LINEUP=>pos.saturating_sub(20),SB_LINEDOWN=>pos.saturating_add(20),SB_PAGEUP=>pos.saturating_sub(range.page),SB_PAGEDOWN=>pos.saturating_add(range.page),SB_THUMBTRACK|SB_THUMBPOSITION=>range.logical_position(info.nTrackPos),SB_TOP=>0,SB_BOTTOM=>range.maximum(),_=>*pos};
    extend_view(hwnd);
    update_scroll(hwnd);InvalidateRect(hwnd,null(),0);
}
unsafe fn extend_view(hwnd:HWND) {
    let Some(snap)=super::native::grid_snapshot()else{return};
    let Some(st)=state(hwnd)else{return};
    if snap.widths.is_empty()||snap.heights.is_empty(){return}
    let mut rc=RECT::default();GetClientRect(hwnd,&mut rc);
    let row=snap.heights.index_at((st.y+i64::from((rc.bottom-HEADER).max(1))).min(snap.heights.total().saturating_sub(1))).unwrap_or(0);
    let col=snap.widths.index_at((st.x+i64::from((rc.right-ROW_HEADER).max(1))).min(snap.widths.total().saturating_sub(1))).unwrap_or(0);
    super::native::grid_extend_view(row,col);
}
unsafe fn move_selection(hwnd: HWND, key: u16, shift: bool) {
    if let Some((row,col))=super::native::grid_snapshot().and_then(|snap|snap.selected){super::native::grid_extend_view(row,col);}
    let Some(snap) = super::native::grid_snapshot() else {
        return;
    };
    let Some((r, c)) = snap.selected else { return };
    if snap.rows.is_empty()
        || snap.widths.is_empty()
        || r >= snap.rows.len()
        || c >= snap.widths.len()
    {
        return;
    }
    let current = super::native::grid_style(r, c)
        .and_then(|s| s.merged)
        .unwrap_or(GridRange {
            top: r,
            left: c,
            bottom: r,
            right: c,
        });
    let target = match key {
        VK_LEFT => (r, current.left.saturating_sub(1)),
        VK_RIGHT => (r, (current.right + 1).min(snap.widths.len() - 1)),
        VK_UP => (current.top.saturating_sub(1), c),
        VK_DOWN => ((current.bottom + 1).min(snap.rows.len() - 1), c),
        VK_HOME => (
            r,
            snap.widths.iter().position(|width| *width > 0).unwrap_or(c),
        ),
        VK_END => (
            r,
            snap.widths
                .iter()
                .rposition(|width| *width > 0)
                .unwrap_or(c),
        ),
        VK_PRIOR | VK_NEXT => {
            let ys = &snap.heights;
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc);
            let page = (rc.bottom - HEADER).max(1);
            let target = if key == VK_PRIOR {
                ys.offset(r).saturating_sub(i64::from(page))
            } else {
                ys.offset(r).saturating_add(i64::from(page)).min(ys.total()-1)
            };
            (index_at(&ys, target).unwrap_or(r), c)
        }
        VK_TAB if shift => {
            if c > 0 {
                (r, c - 1)
            } else {
                (r.saturating_sub(1), snap.widths.len() - 1)
            }
        }
        VK_TAB => {
            if current.right + 1 < snap.widths.len() {
                (r, current.right + 1)
            } else {
                ((r + 1).min(snap.rows.len() - 1), 0)
            }
        }
        _ => (r, c),
    };
    let mut target = target;
    if key == VK_TAB {
        let width = snap.widths.len();
        let total = snap.rows.len().saturating_mul(width);
        let mut index = target.0 * width + target.1;
        for _ in 0..total {
            if snap.heights[index / width] > 0 && snap.widths[index % width] > 0 {
                break;
            }
            if shift {
                if index == 0 {
                    return;
                }
                index -= 1;
            } else {
                index += 1;
                if index >= total {
                    return;
                }
            }
        }
        target = (index / width, index % width);
    } else {
        let backwards = matches!(key, VK_LEFT | VK_UP | VK_HOME | VK_PRIOR);
        while snap.widths[target.1] <= 0 {
            if backwards {
                if target.1 == 0 {
                    return;
                }
                target.1 -= 1;
            } else {
                target.1 += 1;
                if target.1 >= snap.widths.len() {
                    return;
                }
            }
        }
        while snap.heights[target.0] <= 0 {
            if backwards {
                if target.0 == 0 {
                    return;
                }
                target.0 -= 1;
            } else {
                target.0 += 1;
                if target.0 >= snap.heights.len() {
                    return;
                }
            }
        }
    }
    let target = super::native::grid_style(target.0, target.1)
        .and_then(|s| s.merged)
        .map_or(target, |m| (m.top, m.left));
    if let Some(st) = state(hwnd) {
        st.focus_pane = None;
    }
    if shift && key != VK_TAB {
        let anchor = state(hwnd).and_then(|s| s.anchor).unwrap_or((r, c));
        if let Some(st) = state(hwnd) {
            st.anchor = Some(anchor)
        }
        super::native::grid_select_range(
            GridRange {
                top: anchor.0.min(target.0),
                left: anchor.1.min(target.1),
                bottom: anchor.0.max(target.0),
                right: anchor.1.max(target.1),
            },
            target,
        );
    } else {
        if let Some(st) = state(hwnd) {
            st.anchor = Some(target);
            st.focus_pane = None;
        }
        super::native::grid_select(target.0, target.1);
    }
    let target = super::native::grid_snapshot()
        .and_then(|s| s.selected)
        .unwrap_or(target);
    ensure_visible(hwnd, target.0, target.1);
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCCREATE => {
            let st = Box::new(GridState {
                x: 0,
                y: 0,
                drag: None,
                selecting: false,
                preview_selection: None,
                anchor: None,
                focus_pane: None,
                last_focus:None,
                last_identity:None,
                editor: null_mut(),
                committing: false,
                picture_drag: None,
                formula: FormulaPointState::default(),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
            1
        }
        WM_NCDESTROY => {
            let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut GridState;
            if !ptr.is_null() {
                drop(Box::from_raw(ptr));
            }
            DefWindowProcW(hwnd, msg, w, l)
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_SIZE => {
            update_scroll(hwnd);
            position_editor(hwnd);
            0
        }
        WM_VSCROLL => {
            if is_formula_editing(hwnd) {
                scroll_keep_editor(hwnd, true, (w & 0xffff) as i32);
            } else {
                scroll(hwnd, true, (w & 0xffff) as i32);
            }
            0
        }
        WM_HSCROLL => {
            if is_formula_editing(hwnd) {
                scroll_keep_editor(hwnd, false, (w & 0xffff) as i32);
            } else {
                scroll(hwnd, false, (w & 0xffff) as i32);
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((w >> 16) & 0xffff) as u16 as i16;
            let count = (delta.unsigned_abs() as usize / 120).max(1).min(12);
            let keep = is_formula_editing(hwnd);
            for _ in 0..count {
                let dir = if delta > 0 { SB_LINEUP } else { SB_LINEDOWN };
                if keep {
                    scroll_keep_editor(hwnd, true, dir);
                } else {
                    scroll(hwnd, true, dir);
                }
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = coordinate(l);
            if is_pointing(hwnd) {
                let Some(snap) = super::native::grid_snapshot() else {
                    return 0;
                };
                if !snap.rows.is_empty() && !snap.widths.is_empty() {
                    let (sx, sy) = state(hwnd).map_or((0, 0), |s| (s.x, s.y));
                    let shift = GetKeyState(VK_SHIFT as i32) < 0;
                    if x < ROW_HEADER && y < HEADER {
                        apply_pointed_reference(hwnd, PointTarget::rows(0, 1_048_575), false);
                        return 0;
                    }
                    if y < HEADER && x >= ROW_HEADER {
                        if let Some(c) = index_at_view(&snap.widths, x, snap.frozen.1, sx, ROW_HEADER) {
                            let start = match (shift, state(hwnd).and_then(|s| s.formula.last_axis)) {
                                (true, Some(PointDrag::Cols(a))) => a,
                                _ => c,
                            };
                            if let Some(st) = state(hwnd) {
                                st.formula.point_drag = Some(PointDrag::Cols(start));
                                st.formula.last_axis = Some(PointDrag::Cols(start));
                            }
                            apply_pointed_reference(hwnd, PointTarget::columns(start, c), false);
                            SetCapture(hwnd);
                            return 0;
                        }
                    }
                    if x < ROW_HEADER && y >= HEADER {
                        if let Some(r) = index_at_view(&snap.heights, y, snap.frozen.0, sy, HEADER) {
                            let start = match (shift, state(hwnd).and_then(|s| s.formula.last_axis)) {
                                (true, Some(PointDrag::Rows(a))) => a,
                                _ => r,
                            };
                            if let Some(st) = state(hwnd) {
                                st.formula.point_drag = Some(PointDrag::Rows(start));
                                st.formula.last_axis = Some(PointDrag::Rows(start));
                            }
                            apply_pointed_reference(hwnd, PointTarget::rows(start, r), false);
                            SetCapture(hwnd);
                            return 0;
                        }
                    }
                    if let Some((target, _)) = hit(hwnd, x, y) {
                        let start = match (shift, state(hwnd).and_then(|s| s.formula.arrow_anchor)) {
                            (true, Some(a)) => a,
                            _ => target,
                        };
                        if let Some(st) = state(hwnd) {
                            st.formula.point_drag = Some(PointDrag::Cells(start.0, start.1));
                            st.formula.arrow_anchor = Some(start);
                            st.formula.arrow_cursor = Some(target);
                        }
                        apply_pointed_reference(
                            hwnd,
                            PointTarget::cells(start.0, start.1, target.0, target.1),
                            false,
                        );
                        SetCapture(hwnd);
                        return 0;
                    }
                }
            }
            finish_formula_bar_if_needed(hwnd);
            if !finish_editor(hwnd, true) {
                return 0;
            }
            let Some(snap) = super::native::grid_snapshot() else {
                return 0;
            };
            if let Some(id) = snap.choice {
                let mut client = RECT::default();
                GetClientRect(hwnd, &mut client);
                if state(hwnd).and_then(|st| choice_button(&snap, st, client, choice_width(hwnd)))
                    .is_some_and(|button| PtInRect(&button, POINT { x, y }) != 0)
                {
                    post_choice(hwnd, id);
                    return 0;
                }
            }
            let Some((sx, sy, old_anchor)) = state(hwnd).map(|s| (s.x, s.y, s.anchor)) else {
                return 0;
            };
            let xs = &snap.widths;
            let ys = &snap.heights;
            if x >= ROW_HEADER && y >= HEADER {
                let logical_x = i64::from(x - ROW_HEADER)
                    + if x < position(xs,snap.frozen.1.min(xs.len()),usize::MAX,0,ROW_HEADER) {
                        0
                    } else {
                        sx
                    };
                let logical_y = i64::from(y - HEADER)
                    + if y < position(ys,snap.frozen.0.min(ys.len()),usize::MAX,0,HEADER) {
                        0
                    } else {
                        sy
                    };
                let picture = snap.pictures.iter().rev().find(|picture| {
                    if picture.column>=xs.len()||picture.row>=ys.len(){return false}
                    let (left,top)=(xs.offset(picture.column),ys.offset(picture.row));
                    let px = left as f64 + picture.offset_x;
                    let py = top as f64 + picture.offset_y;
                    logical_x as f64 >= px
                        && (logical_x as f64) < px + picture.width
                        && logical_y as f64 >= py
                        && (logical_y as f64) < py + picture.height
                });
                if let Some(picture) = picture {
                    super::native::grid_select_picture(Some(picture.id));
                    SetFocus(hwnd);
                    if !snap.readonly {
                        if let Some(st) = state(hwnd) {
                            st.picture_drag = Some(PictureDrag {
                                id: picture.id,
                                start: (x, y),
                                delta: (0, 0),
                            });
                        }
                        SetCapture(hwnd);
                    }
                    return 0;
                }
            }
            let mut rc=RECT::default();GetClientRect(hwnd,&mut rc);
            let boundary = if y < HEADER && x >= ROW_HEADER {
                visible(xs,snap.frozen.1,sx,ROW_HEADER,rc.right).into_iter().map(|i|i+1)
                    .find(|i| {
                        let split = position(xs,snap.frozen.1.min(xs.len()),usize::MAX,0,ROW_HEADER);
                        let belongs = if *i - 1 < snap.frozen.1 {
                            x <= split
                        } else {
                            x >= split
                        };
                        belongs
                            && snap.widths[*i - 1] > 0
                            && (position(&xs, *i - 1, snap.frozen.1, sx, ROW_HEADER)
                                + snap.widths[*i - 1]
                                - x)
                                .abs()
                                <= 4
                    })
                    .map(|i| Drag {
                        index: i - 1,
                        start: x,
                        last: x,
                        original: snap.widths[i - 1],
                        row: false,
                    })
            } else if x < ROW_HEADER && y >= HEADER {
                visible(ys,snap.frozen.0,sy,HEADER,rc.bottom).into_iter().map(|i|i+1)
                    .find(|i| {
                        let split = position(ys,snap.frozen.0.min(ys.len()),usize::MAX,0,HEADER);
                        let belongs = if *i - 1 < snap.frozen.0 {
                            y <= split
                        } else {
                            y >= split
                        };
                        belongs
                            && snap.heights[*i - 1] > 0
                            && (position(&ys, *i - 1, snap.frozen.0, sy, HEADER)
                                + snap.heights[*i - 1]
                                - y)
                                .abs()
                                <= 4
                    })
                    .map(|i| Drag {
                        index: i - 1,
                        start: y,
                        last: y,
                        original: snap.heights[i - 1],
                        row: true,
                    })
            } else {
                None
            };
            if let Some(d) = boundary {
                if let Some(st) = state(hwnd) {
                    st.drag = Some(d)
                }
                SetCapture(hwnd);
                return 0;
            }
            if !snap.rows.is_empty() && !snap.widths.is_empty() {
                let current = snap.selected.unwrap_or((0, 0));
                let shift = GetKeyState(VK_SHIFT as i32) < 0;
                let prior = snap.range.unwrap_or(GridRange {
                    top: current.0,
                    left: current.1,
                    bottom: current.0,
                    right: current.1,
                });
                let header = if x < ROW_HEADER && y < HEADER {
                    Some((
                        GridRange {
                            top: 0,
                            left: 0,
                            bottom: snap.rows.len() - 1,
                            right: snap.widths.len() - 1,
                        },
                        current,
                    ))
                } else if y < HEADER && x >= ROW_HEADER {
                    index_at_view(&xs, x, snap.frozen.1, sx, ROW_HEADER).map(|c| {
                        (
                            GridRange {
                                top: 0,
                                left: if shift { prior.left.min(c) } else { c },
                                bottom: snap.rows.len() - 1,
                                right: if shift { prior.right.max(c) } else { c },
                            },
                            (current.0.min(snap.rows.len() - 1), c),
                        )
                    })
                } else if x < ROW_HEADER && y >= HEADER {
                    index_at_view(&ys, y, snap.frozen.0, sy, HEADER).map(|r| {
                        (
                            GridRange {
                                top: if shift { prior.top.min(r) } else { r },
                                left: 0,
                                bottom: if shift { prior.bottom.max(r) } else { r },
                                right: snap.widths.len() - 1,
                            },
                            (r, current.1.min(snap.widths.len() - 1)),
                        )
                    })
                } else {
                    None
                };
                if let Some((range, focus)) = header {
                    super::native::grid_select_range(range, focus);
                    if let Some(st) = state(hwnd) {
                        st.anchor = Some(focus);
                        st.focus_pane = None;
                    }
                    SetFocus(hwnd);
                    InvalidateRect(hwnd, null(), 0);
                    return 0;
                }
            }
            if let Some((target, pane)) = hit(hwnd, x, y) {
                let shift = GetKeyState(VK_SHIFT as i32) < 0;
                let anchor = if shift {
                    old_anchor.or(snap.selected).unwrap_or(target)
                } else {
                    target
                };
                if let Some(st) = state(hwnd) {
                    st.anchor = Some(anchor);
                    st.focus_pane = Some(pane);
                    st.selecting = true
                }
                if shift {
                    if let Some(st) = state(hwnd) {
                        st.preview_selection = Some((
                            GridRange {
                                top: anchor.0.min(target.0),
                                left: anchor.1.min(target.1),
                                bottom: anchor.0.max(target.0),
                                right: anchor.1.max(target.1),
                            },
                            target,
                        ))
                    }
                } else {
                    if let Some(st) = state(hwnd) {
                        st.preview_selection = None
                    }
                    super::native::grid_select(target.0, target.1);
                    if let Some(focus) = super::native::grid_snapshot().and_then(|s| s.selected) {
                        if let Some(st) = state(hwnd) {
                            st.anchor = Some(focus)
                        }
                    }
                }
                SetCapture(hwnd);
                SetFocus(hwnd);
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_MOUSEMOVE => {
            let (px, py) = coordinate(l);
            if let Some(pdrag) = state(hwnd).and_then(|st| st.formula.point_drag) {
                let mut client = RECT::default();
                GetClientRect(hwnd, &mut client);
                match pdrag {
                    PointDrag::Cells(ar, ac) => {
                        if py < HEADER {
                            scroll_keep_editor(hwnd, true, SB_LINEUP);
                        } else if py >= client.bottom {
                            scroll_keep_editor(hwnd, true, SB_LINEDOWN);
                        }
                        if px < ROW_HEADER {
                            scroll_keep_editor(hwnd, false, SB_LINEUP);
                        } else if px >= client.right {
                            scroll_keep_editor(hwnd, false, SB_LINEDOWN);
                        }
                        let cx = px.clamp(ROW_HEADER, client.right.max(ROW_HEADER + 1) - 1);
                        let cy = py.clamp(HEADER, client.bottom.max(HEADER + 1) - 1);
                        if let Some((target, _)) = hit(hwnd, cx, cy) {
                            if let Some(st) = state(hwnd) {
                                st.formula.arrow_cursor = Some(target);
                            }
                            apply_pointed_reference(
                                hwnd,
                                PointTarget::cells(ar, ac, target.0, target.1),
                                true,
                            );
                        }
                    }
                    PointDrag::Rows(ar) => {
                        if py < HEADER {
                            scroll_keep_editor(hwnd, true, SB_LINEUP);
                        } else if py >= client.bottom {
                            scroll_keep_editor(hwnd, true, SB_LINEDOWN);
                        }
                        let cy = py.clamp(HEADER, client.bottom.max(HEADER + 1) - 1);
                        let sy = state(hwnd).map_or(0, |s| s.y);
                        if let Some(snap) = super::native::grid_snapshot() {
                            if let Some(r) = index_at_view(&snap.heights, cy, snap.frozen.0, sy, HEADER) {
                                apply_pointed_reference(hwnd, PointTarget::rows(ar, r), true);
                            }
                        }
                    }
                    PointDrag::Cols(ac) => {
                        if px < ROW_HEADER {
                            scroll_keep_editor(hwnd, false, SB_LINEUP);
                        } else if px >= client.right {
                            scroll_keep_editor(hwnd, false, SB_LINEDOWN);
                        }
                        let cx = px.clamp(ROW_HEADER, client.right.max(ROW_HEADER + 1) - 1);
                        let sx = state(hwnd).map_or(0, |s| s.x);
                        if let Some(snap) = super::native::grid_snapshot() {
                            if let Some(c) = index_at_view(&snap.widths, cx, snap.frozen.1, sx, ROW_HEADER) {
                                apply_pointed_reference(hwnd, PointTarget::columns(ac, c), true);
                            }
                        }
                    }
                }
                return 0;
            }
            if let Some(drag) = state(hwnd).and_then(|st| st.picture_drag.as_mut()) {
                drag.delta = (px - drag.start.0, py - drag.start.1);
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            let (x, y) = coordinate(l);
            let (drag, selecting, anchor) = state(hwnd)
                .map(|s| (s.drag, s.selecting, s.anchor))
                .unwrap_or((None, false, None));
            if let Some(mut d) = drag {
                d.last = if d.row { y } else { x };
                if let Some(st) = state(hwnd) {
                    st.drag = Some(d)
                }
                InvalidateRect(hwnd, null(), 0);
            } else if selecting {
                let mut client = RECT::default();
                GetClientRect(hwnd, &mut client);
                if y < HEADER {
                    scroll(hwnd, true, SB_LINEUP)
                } else if y >= client.bottom {
                    scroll(hwnd, true, SB_LINEDOWN)
                }
                if x < ROW_HEADER {
                    scroll(hwnd, false, SB_LINEUP)
                } else if x >= client.right {
                    scroll(hwnd, false, SB_LINEDOWN)
                }
                let px = x.clamp(ROW_HEADER, client.right.max(ROW_HEADER + 1) - 1);
                let py = y.clamp(HEADER, client.bottom.max(HEADER + 1) - 1);
                if let (Some(anchor), Some((target, pane))) = (anchor, hit(hwnd, px, py)) {
                    if let Some(st) = state(hwnd) {
                        st.focus_pane = Some(pane);
                        st.preview_selection = Some((
                            GridRange {
                                top: anchor.0.min(target.0),
                                left: anchor.1.min(target.1),
                                bottom: anchor.0.max(target.0),
                                right: anchor.1.max(target.1),
                            },
                            target,
                        ));
                    }
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = coordinate(l);
            if state(hwnd).and_then(|st| st.formula.point_drag.take()).is_some() {
                ReleaseCapture();
                return 0;
            }
            if let Some(drag) = state(hwnd).and_then(|st| st.picture_drag.take()) {
                ReleaseCapture();
                if x != drag.start.0 || y != drag.start.1 {
                    super::native::grid_move_picture(
                        drag.id,
                        (x - drag.start.0) as f64,
                        (y - drag.start.1) as f64,
                    );
                }
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            let (drag, selecting, selection) = if let Some(st) = state(hwnd) {
                let d = st.drag.take();
                let active = st.selecting;
                st.selecting = false;
                (d, active, st.preview_selection.take())
            } else {
                (None, false, None)
            };
            if drag.is_some() || selecting {
                ReleaseCapture();
            }
            if let Some((range, focus)) = selection {
                super::native::grid_select_range(range, focus);
                InvalidateRect(hwnd, null(), 0);
            }
            if let Some(d) = drag {
                let distance = if d.row { y - d.start } else { x - d.start };
                let max = if d.row { 65535 } else { 1785 };
                let size = (d.original + distance).clamp(1, max) as u16;
                super::native::grid_resize(d.row, d.index, size);
                update_scroll(hwnd);
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_CAPTURECHANGED => {
            if let Some(st) = state(hwnd) {
                st.formula.point_drag = None;
                st.picture_drag = None;
                st.drag = None;
                st.selecting = false;
                st.preview_selection = None
            }
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_LBUTTONDBLCLK => {
            if super::native::grid_picture_command(false) {
                return 0;
            }
            let (x, y) = coordinate(l);
            if let Some(((r, c), pane)) = hit(hwnd, x, y) {
                if let Some(st) = state(hwnd) {
                    st.focus_pane = Some(pane);
                }
                super::native::grid_select(r, c);
                begin_editor(hwnd, false)
            }
            0
        }
        WM_COMMAND => {
            if ((w >> 16) & 0xffff) as u16 == EN_KILLFOCUS as u16 {
                let next_focus = GetFocus();
                let keep_for_sheet_or_grid = next_focus == hwnd
                    || super::native::sheet_list_hwnd() == Some(next_focus);
                if !(keep_for_sheet_or_grid && is_pointing(hwnd)) {
                    finish_editor(hwnd, true);
                }
            }
            0
        }
        COMMIT => {
            if finish_editor(hwnd, true) {
                SetFocus(hwnd);
            }
            0
        }
        CANCEL => {
            finish_editor(hwnd, false);
            SetFocus(hwnd);
            0
        }
        WM_GETDLGCODE => DLGC_WANTARROWS as isize | DLGC_WANTCHARS as isize | DLGC_WANTTAB as isize,
        WM_SYSKEYDOWN if w as u16 == VK_DOWN && (l as usize & (1 << 29)) != 0 => {
            if let Some(id) = super::native::grid_snapshot().and_then(|snap| snap.choice) {
                post_choice(hwnd, id);
                return 0;
            }
            DefWindowProcW(hwnd, WM_SYSKEYDOWN, w, l)
        }
        WM_KEYDOWN => {
            let key = w as u16;
            if key == VK_ESCAPE {
                if let Some(st) = state(hwnd) {
                    st.picture_drag = None;
                }
                ReleaseCapture();
                super::native::grid_select_picture(None);
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            let control = GetKeyState(VK_CONTROL as i32) < 0;
            let shift = GetKeyState(VK_SHIFT as i32) < 0;
            if control {
                if key == 65 {
                    if let Some(snap) = super::native::grid_snapshot() {
                        if !snap.rows.is_empty() && !snap.widths.is_empty() {
                            let focus = snap.selected.unwrap_or((0, 0));
                            super::native::grid_select_range(
                                GridRange {
                                    top: 0,
                                    left: 0,
                                    bottom: snap.rows.len() - 1,
                                    right: snap.widths.len() - 1,
                                },
                                focus,
                            );
                            InvalidateRect(hwnd, null(), 0);
                        }
                        return 0;
                    }
                }
                if let Some(snap) = super::native::grid_snapshot() {
                    let id = match key {
                        67 => snap.clipboard.map(|v| v.0),
                        86 => snap.clipboard.map(|v| v.1),
                        90 => Some(4),
                        89 => Some(5),
                        _ => None,
                    };
                    if let Some(id) = id {
                        SendMessageW(GetParent(hwnd), WM_COMMAND, id as usize, 0);
                        return 0;
                    }
                }
            }
            match key {
                VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_TAB | VK_HOME | VK_END | VK_PRIOR
                | VK_NEXT => {
                    move_selection(hwnd, key, shift);
                    0
                }
                VK_RETURN | VK_F2 => {
                    begin_editor(hwnd, false);
                    0
                }
                VK_DELETE => {
                    if super::native::grid_picture_command(true) {
                        return 0;
                    }
                    super::native::grid_commit(String::new());
                    0
                }
                _ => DefWindowProcW(hwnd, msg, w, l),
            }
        }
        WM_CHAR => {
            if w >= 32 && GetKeyState(VK_CONTROL as i32) >= 0 {
                begin_editor(hwnd, true);
                if let Some(st) = state(hwnd) {
                    if !st.editor.is_null() {
                        SendMessageW(st.editor, WM_CHAR, w, l);
                    }
                }
                0
            } else {
                DefWindowProcW(hwnd, msg, w, l)
            }
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}
pub(super) unsafe fn create(parent: HWND, id: usize) -> HWND {
    let instance = GetModuleHandleW(null());
    let class = crate::wide("Off42VariableGrid");
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(proc),
        hInstance: instance,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: (COLOR_WINDOW + 1) as HBRUSH,
        lpszClassName: class.as_ptr(),
        ..zeroed()
    };
    RegisterClassW(&wc);
    CreateWindowExW(
        WS_EX_CLIENTEDGE,
        class.as_ptr(),
        null(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_HSCROLL | WS_VSCROLL,
        0,
        0,
        0,
        0,
        parent,
        id as HMENU,
        instance,
        null(),
    )
}
pub(super) unsafe fn refresh(hwnd: HWND) {
    let identity=super::native::grid_snapshot().map(|s|s.identity);
    if let Some(st)=state(hwnd){if st.last_identity!=identity {
        st.last_identity=identity;st.last_focus=None;st.x=0;st.y=0;st.anchor=None;st.focus_pane=None;
        if st.selecting||st.drag.is_some()||st.picture_drag.is_some(){ReleaseCapture();}
        st.selecting=false;st.drag=None;st.picture_drag=None;st.preview_selection=None;
    }}
    extend_view(hwnd);
    let selected=super::native::grid_snapshot().and_then(|s|s.selected);
    let moved=state(hwnd).is_some_and(|st|{let changed=st.last_focus!=selected;st.last_focus=selected;changed});
    update_scroll(hwnd);
    // Until the grid has been laid out, keep the focus pending so the first sized refresh reveals it.
    if moved {if let Some((r,c))=selected{if !ensure_visible(hwnd,r,c){if let Some(st)=state(hwnd){st.last_focus=None;}}}}
    position_editor(hwnd);
    InvalidateRect(hwnd, null(), 0);
}

#[cfg(test)]
mod tests {
    use super::reveal;

    #[test]
    fn unsized_grid_keeps_the_first_cell_in_view() {
        // A1 (0..80) in a grid created at 0x0 before layout: no scrollable page, no scroll.
        assert_eq!(reveal(0, 0, 80, 0, 1 - 64), 0);
        assert_eq!(reveal(0, 0, 80, 0, 0), 0);
    }

    #[test]
    fn reveal_scrolls_only_as_far_as_needed() {
        assert_eq!(reveal(0, 0, 80, 0, 500), 0);
        assert_eq!(reveal(0, 800, 880, 0, 500), 380);
        assert_eq!(reveal(400, 160, 240, 0, 500), 160);
        // Frozen first column (0..80): the next column reveals at offset 0 behind it.
        assert_eq!(reveal(300, 80, 160, 80, 500), 0);
    }

    #[test]
    fn utf16_and_byte_offsets_round_trip_with_cyrillic_and_emoji() {
        let s = "='Лист 2'!B3+😀";
        for (byte_idx, _) in s.char_indices() {
            let u16_off = super::byte_to_utf16_offset(s, byte_idx);
            assert_eq!(super::utf16_to_byte_offset(s, u16_off), byte_idx);
        }
        let end_u16 = super::byte_to_utf16_offset(s, s.len());
        assert_eq!(super::utf16_to_byte_offset(s, end_u16), s.len());
    }
}
