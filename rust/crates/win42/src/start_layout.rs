//! Geometry of the native start window, the same window as the Mac's (`Sources/Shared/WelcomeWindow.swift`) and
//! egui42's (approved 2026-12-08): a 280 px left column with the app's identity, its actions (New, New from
//! Template…, Open…) and the language; on the right the search field and one flat list, pinned documents first,
//! each row with its pin button. The templates are a separate window (`StartTab::New`): the filters, the cards and
//! the note in one scrolling pane. Everything is in 96-dpi logical pixels; the Win32 window scales it and places one
//! native control per item, so keyboard focus, Tab order and accessible names stay native.
#![cfg_attr(not(windows), allow(dead_code))]
use suite42_app::start::{StartAction, StartLayout, StartTab, TemplateFilter};

/// Width of the left column.
pub(crate) const SIDE: i32 = 280;
pub(crate) const CARD_W: i32 = 176;
pub(crate) const CARD_H: i32 = 228;
pub(crate) const CARD_GAP: i32 = 16;
pub(crate) const ROW_H: i32 = 56;
const MARGIN: i32 = 32;
const TOP: i32 = 24;
const FILTER_H: i32 = 28;
/// The pin button at the right end of a recent row.
pub(crate) const PIN_W: i32 = 32;
const NOTE_H: i32 = 44;

/// One clickable control of the start window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    New,
    /// Opens the separate templates window.
    FromTemplate,
    Open,
    OpenFolder,
    /// An option of a filter with up to three options (segmented buttons).
    Segment { filter: usize, option: usize },
    /// A longer filter: a drop-down button.
    Dropdown(usize),
    /// 0 is the blank card, `n` the app's template `n - 1`.
    Card(usize),
    Recent(usize),
    /// Pin or unpin recent row `n`.
    Pin(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub(crate) const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub(crate) fn bottom(&self) -> i32 {
        self.y + self.h
    }
}

/// What the window shows: the host fills this from the app.
#[derive(Clone, Debug)]
pub(crate) struct Model {
    /// The left column's buttons in order (`start::start_actions`).
    pub actions: Vec<StartAction>,
    /// `Recent`: the start window; `New`: the templates window.
    pub tab: StartTab,
    pub filters: Vec<TemplateFilter>,
    /// Template cards after the blank card.
    pub templates: usize,
    pub rows: usize,
    pub note: bool,
}

/// A control and where it goes; `pane` items are placed in the scrolling pane, relative to its top-left corner and
/// already moved by the scroll offset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Placed {
    pub item: Item,
    pub rect: Rect,
    pub pane: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Frame {
    pub items: Vec<Placed>,
    /// The scrolling pane in window coordinates.
    pub pane: Rect,
    /// The search field (start window only), in window coordinates.
    pub search: Option<Rect>,
    /// Captions before drop-downs (filter index, pane rect).
    pub captions: Vec<(usize, Rect)>,
    /// The app's note under the cards, in the pane.
    pub note: Option<Rect>,
    /// The empty list's title and hint ("Nothing found" for a search), in the pane.
    pub empty: Option<Rect>,
    /// "Version …" under the language, at the bottom of the left column (start window only).
    pub version: Option<Rect>,
    /// Height of everything in the pane; the scroll range is `content - pane.h`.
    pub content: i32,
}

impl Frame {
    pub(crate) fn max_scroll(&self) -> i32 {
        (self.content - self.pane.h).max(0)
    }
}

/// Text of a drop-down button: the chosen option and an arrow.
pub(crate) fn dropdown_text(filter: &TemplateFilter) -> String {
    format!("{}  ▾", filter.options.get(filter.selected).map(String::as_str).unwrap_or(""))
}

/// Lays the window out at `width` × `height` with the pane scrolled by `scroll`. `measure(text, bold)` is the
/// width of 13–15 px interface text in logical pixels.
pub(crate) fn layout(m: &Model, width: i32, height: i32, scroll: i32, measure: &dyn Fn(&str, bool) -> i32) -> Frame {
    let mut f = Frame::default();
    let start = m.tab == StartTab::Recent;
    if start {
        // Left column: the app's actions, the version at the bottom (the language lives in Settings).
        let mut y = 162;
        for action in &m.actions {
            let item = match action {
                StartAction::New => Item::New,
                StartAction::FromTemplate => Item::FromTemplate,
                StartAction::Open => Item::Open,
                StartAction::OpenFolder => Item::OpenFolder,
            };
            f.items.push(Placed { item, rect: Rect::new(20, y, SIDE - 40, 40), pane: false });
            y += 48;
        }
        f.version = Some(Rect::new(20, (height - 16 - 14).max(y), SIDE - 40, 14));
    }
    let left = if start { SIDE + MARGIN } else { MARGIN };
    let right_w = (width - left - MARGIN).max(CARD_W);
    let mut top = TOP;
    if start {
        f.search = Some(Rect::new(left, top, right_w.min(360), 30));
        top += 44;
    }
    f.pane = Rect::new(left, top, right_w, (height - top - 16).max(0));
    let w = f.pane.w;
    let mut pane: Vec<Placed> = Vec::new();
    let mut y = 0;
    match m.tab {
        StartTab::New => {
            // Filters flow left to right and wrap; a drop-down keeps its caption beside it.
            let mut x = 0;
            let mut rows = 0;
            for (index, filter) in m.filters.iter().enumerate() {
                let mut group: Vec<(Option<Item>, i32)> = Vec::new();
                if filter.segmented() {
                    for (option, text) in filter.options.iter().enumerate() {
                        group.push((Some(Item::Segment { filter: index, option }), measure(text, false) + 28));
                    }
                } else {
                    group.push((None, measure(&filter.label, false) + 6));
                    group.push((Some(Item::Dropdown(index)), measure(&dropdown_text(filter), false) + 28));
                }
                let total: i32 = group.iter().map(|g| g.1 + 2).sum::<i32>() - 2;
                if x > 0 && x + total > w {
                    x = 0;
                    rows += 1;
                }
                let gy = rows * (FILTER_H + 8);
                for (item, gw) in group {
                    let rect = Rect::new(x, gy, gw, FILTER_H);
                    match item {
                        Some(item) => pane.push(Placed { item, rect, pane: true }),
                        None => f.captions.push((index, rect)),
                    }
                    x += gw + 2;
                }
                x += 12;
            }
            if !m.filters.is_empty() {
                y = (rows + 1) * (FILTER_H + 8) + 12;
            }
            let columns = ((w + CARD_GAP) / (CARD_W + CARD_GAP)).max(1) as usize;
            let cards = m.templates + 1;
            for card in 0..cards {
                let (row, col) = ((card / columns) as i32, (card % columns) as i32);
                pane.push(Placed { item: Item::Card(card), rect: Rect::new(col * (CARD_W + CARD_GAP), y + row * (CARD_H + CARD_GAP), CARD_W, CARD_H), pane: true });
            }
            y += cards.div_ceil(columns) as i32 * (CARD_H + CARD_GAP);
            if m.note {
                f.note = Some(Rect::new(0, y, w, NOTE_H));
                y += NOTE_H;
            }
        }
        StartTab::Recent => {
            // One flat list; each row is the document's button with its pin button beside it.
            for row in 0..m.rows {
                let top = row as i32 * ROW_H;
                pane.push(Placed { item: Item::Recent(row), rect: Rect::new(0, top, (w - PIN_W - 8).max(0), ROW_H - 4), pane: true });
                pane.push(Placed { item: Item::Pin(row), rect: Rect::new(w - PIN_W, top + (ROW_H - 4 - PIN_W) / 2, PIN_W, PIN_W), pane: true });
            }
            y = m.rows as i32 * ROW_H;
            if m.rows == 0 {
                f.empty = Some(Rect::new(0, 0, w, 64));
                y = 64;
            }
        }
    }
    f.content = y;
    let scroll = scroll.clamp(0, f.max_scroll());
    let shift = |r: Rect| Rect { y: r.y - scroll, ..r };
    for p in &mut pane {
        p.rect = shift(p.rect);
    }
    for c in &mut f.captions {
        c.1 = shift(c.1);
    }
    f.note = f.note.map(shift);
    f.items.extend(pane);
    f
}

/// What a launch shows first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Launch {
    /// The files on the command line (also a language restart or New Window with a document).
    Files,
    /// Crash-recovery data: the document window at once, with the recovery copies, as the Mac reopens them.
    Recovery,
    /// A new blank document: File > New (`OFF42_START_NEW`) or an app without a start window (SCN42).
    Blank,
    /// The start window.
    Start,
}

/// Decides what a launch shows. Only a launch with nothing to open goes through the (modal) start window, so a
/// file, recovery data or File > New is never held up behind it.
pub(crate) fn launch(files: bool, recoverable: bool, blank: bool, layout: StartLayout) -> Launch {
    if files {
        Launch::Files
    } else if recoverable {
        Launch::Recovery
    } else if blank || layout == StartLayout::Hidden {
        Launch::Blank
    } else {
        Launch::Start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression (Windows CI, PR #40): only a launch with nothing to open shows the start window.
    #[test]
    fn only_a_launch_with_nothing_to_open_shows_the_start_window() {
        for layout in [StartLayout::Create, StartLayout::OpenOnly] {
            assert_eq!(launch(true, false, false, layout), Launch::Files);
            assert_eq!(launch(true, true, true, layout), Launch::Files, "a file wins over recovery and File > New");
            assert_eq!(launch(false, true, false, layout), Launch::Recovery, "recovery data skips the start window");
            assert_eq!(launch(false, true, true, layout), Launch::Recovery);
            assert_eq!(launch(false, false, true, layout), Launch::Blank, "File > New opens a blank document");
            assert_eq!(launch(false, false, false, layout), Launch::Start);
        }
        assert_eq!(launch(false, false, false, StartLayout::Hidden), Launch::Blank, "SCN42 has no start window");
        assert_eq!(launch(false, true, false, StartLayout::Hidden), Launch::Recovery);
    }

    fn measure(text: &str, _bold: bool) -> i32 {
        text.chars().count() as i32 * 7
    }
    fn model(actions: Vec<StartAction>, tab: StartTab) -> Model {
        Model { actions, tab, filters: vec![], templates: 0, rows: 0, note: false }
    }
    fn items(f: &Frame) -> Vec<Item> {
        f.items.iter().map(|p| p.item.clone()).collect()
    }

    #[test]
    fn the_left_column_has_the_actions_and_the_version_but_no_language() {
        let actions = suite42_app::start::start_actions("DOC42", StartLayout::Create, true, false);
        let f = layout(&model(actions, StartTab::Recent), 920, 620, 0, &measure);
        assert_eq!(items(&f), [Item::New, Item::FromTemplate, Item::Open]);
        assert_eq!(f.items[0].rect, Rect::new(20, 162, 240, 40));
        assert_eq!(f.version, Some(Rect::new(20, 620 - 16 - 14, 240, 14)), "the version sits at the bottom (the language is in Settings)");
        assert_eq!(f.search, Some(Rect::new(SIDE + 32, 24, 360, 30)), "the search field heads the list; there are no tabs");
        assert_eq!(f.empty, Some(Rect::new(0, 0, 920 - SIDE - 64, 64)), "an empty list says so");
        assert_eq!(f.pane.y, 68);
        // IMG42: Open first and Open Folder.
        let actions = suite42_app::start::start_actions("IMG42", StartLayout::OpenOnly, false, true);
        let f = layout(&model(actions, StartTab::Recent), 920, 620, 0, &measure);
        assert_eq!(items(&f), [Item::Open, Item::OpenFolder]);
    }

    #[test]
    fn every_recent_row_has_its_pin_button() {
        let mut m = model(vec![StartAction::Open], StartTab::Recent);
        m.rows = 3;
        let f = layout(&m, 920, 620, 0, &measure);
        let w = f.pane.w;
        let row = f.items.iter().find(|p| p.item == Item::Recent(1)).unwrap().rect;
        let pin = f.items.iter().find(|p| p.item == Item::Pin(1)).unwrap().rect;
        assert_eq!(row, Rect::new(0, ROW_H, w - PIN_W - 8, ROW_H - 4));
        assert_eq!(pin.x + pin.w, w, "the pin button ends the row");
        assert!(pin.y >= row.y && pin.bottom() <= row.bottom());
        assert_eq!(f.content, 3 * ROW_H);
    }

    #[test]
    fn the_templates_window_has_no_left_column() {
        let mut m = model(vec![StartAction::New], StartTab::New);
        m.templates = 2;
        let f = layout(&m, 700, 600, 0, &measure);
        assert!(f.version.is_none() && f.search.is_none());
        assert!(!f.items.iter().any(|p| matches!(p.item, Item::New)));
        assert_eq!(f.pane, Rect::new(32, 24, 700 - 64, 600 - 24 - 16));
    }

    #[test]
    fn cards_start_with_the_blank_card_and_wrap_to_the_width() {
        let mut m = model(Vec::new(), StartTab::New);
        m.templates = 6;
        let f = layout(&m, 64 + 3 * CARD_W + 2 * CARD_GAP, 700, 0, &measure);
        let cards: Vec<_> = f.items.iter().filter(|p| matches!(p.item, Item::Card(_))).collect();
        assert_eq!(cards.len(), 7);
        assert_eq!(cards[0].item, Item::Card(0));
        assert_eq!(cards[0].rect, Rect::new(0, 0, CARD_W, CARD_H));
        assert_eq!(cards[2].rect.x, 2 * (CARD_W + CARD_GAP), "three columns fit");
        assert_eq!(cards[3].rect, Rect::new(0, CARD_H + CARD_GAP, CARD_W, CARD_H), "the fourth wraps");
        assert_eq!(f.content, 3 * (CARD_H + CARD_GAP));
        // Narrower than one card still shows one column.
        let f = layout(&m, 260, 700, 0, &measure);
        assert!(f.items.iter().filter(|p| matches!(p.item, Item::Card(_))).all(|p| p.rect.x == 0));
    }

    #[test]
    fn filters_sit_above_the_cards_and_the_note_below_them() {
        let mut m = model(Vec::new(), StartTab::New);
        let filter = |id: &str, n: usize| TemplateFilter { id: id.into(), label: format!("{id} label"), options: (0..n).map(|i| format!("option {i}")).collect(), selected: 0 };
        m.filters = vec![filter("shelf", 3), filter("target", 2), filter("size", 6)];
        m.templates = 2;
        m.note = true;
        let f = layout(&m, 920 - SIDE, 620, 0, &measure);
        let segments = f.items.iter().filter(|p| matches!(p.item, Item::Segment { .. })).count();
        assert_eq!(segments, 5, "short filters are segmented buttons");
        let dropdown = f.items.iter().find(|p| p.item == Item::Dropdown(2)).expect("a long filter is a drop-down");
        let caption = f.captions.iter().find(|c| c.0 == 2).expect("with its caption").1;
        assert_eq!(caption.x + caption.w + 2, dropdown.rect.x, "the caption is just before its drop-down");
        let first_card = f.items.iter().find(|p| p.item == Item::Card(0)).unwrap().rect;
        let last_filter = f.items.iter().filter(|p| p.pane && !matches!(p.item, Item::Card(_))).map(|p| p.rect.bottom()).max().unwrap();
        assert!(first_card.y >= last_filter + 12, "cards start under the filters");
        let note = f.note.unwrap();
        assert!(note.y >= first_card.bottom(), "the note follows the cards");
        assert_eq!(f.content, note.bottom());
        // A narrow window wraps the filters onto more rows.
        let narrow = layout(&m, 64 + 300, 620, 0, &measure);
        let rows: std::collections::BTreeSet<i32> = narrow.items.iter().filter(|p| p.pane && !matches!(p.item, Item::Card(_))).map(|p| p.rect.y).collect();
        assert!(rows.len() > 1, "{rows:?}");
        assert!(narrow.items.iter().filter(|p| p.pane).all(|p| p.rect.x + p.rect.w <= narrow.pane.w || p.rect.x == 0));
    }

    #[test]
    fn the_pane_scrolls_within_its_content() {
        let mut m = model(vec![StartAction::New, StartAction::Open], StartTab::Recent);
        m.rows = 20;
        let f = layout(&m, 920, 620, 0, &measure);
        assert_eq!(f.content, 20 * ROW_H);
        assert_eq!(f.max_scroll(), 20 * ROW_H - f.pane.h);
        let scrolled = layout(&m, 920, 620, 100, &measure);
        let first = |f: &Frame| f.items.iter().find(|p| p.item == Item::Recent(0)).unwrap().rect.y;
        assert_eq!(first(&scrolled), -100);
        let past = layout(&m, 920, 620, 100_000, &measure);
        assert_eq!(first(&past), -f.max_scroll(), "scrolling stops at the end");
        // The left column does not scroll.
        assert_eq!(scrolled.items.iter().find(|p| p.item == Item::Open).unwrap().rect, f.items.iter().find(|p| p.item == Item::Open).unwrap().rect);
    }
}
