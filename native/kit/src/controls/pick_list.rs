//! The one pick list (owner walkthrough, Nov 15 2026: Commands, Skills, Tools and the `/` menu looked different and
//! the long ones did not scroll): a bounded-height scroll container of single-line rows (glyph, name, a quiet
//! ellipsized description, a key hint on the lit row), grouped under small section labels with hairlines between
//! rows. The wheel scrolls it; the keyboard moves the highlight and [`PickState::reveal`] scrolls the lit row into
//! view. The geometry (row tops, content height, the scroll that reveals a row) is pure, so it is tested alone.

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use gpui::{div, point, px, App, ElementId, InteractiveElement, ParentElement, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, Div};

use super::menu::menu_row;
use crate::theme::ActiveTheme;
use crate::typeface::{label, Role};
use crate::units::{sp_3, sp_4, sp_5, u, zoom};

/// A row's height and the room under it.
pub const ROW: f32 = 28.0;
pub const ROW_GAP: f32 = 2.0;
/// A row's name and its quiet description after it.
pub const NAME: Role = Role::BODY;
pub const DESC: Role = Role::ROW;
/// A section label's height (the menus' own).
pub const LABEL_H: f32 = 28.0;
/// The tallest a list grows, before the window cuts it (CSS px).
pub const LIST_MAX_H: f32 = 320.0;
/// The share of the window's height a list may take.
pub const LIST_WINDOW_SHARE: f32 = 0.6;
/// The key hint on the lit row.
const HINT: Role = Role::MONO_META;
/// Where the description starts after the name.
const NAME_GAP: f32 = sp_5;
/// A tiled lead's size: the painted tool tile in a 32 px menu row.
pub const TILE: f32 = 20.0;

/// One row: what it is called, a quiet line after it, an optional glyph and the section it sits under.
#[derive(Clone, Debug, PartialEq)]
pub struct PickRow {
    pub id: SharedString,
    pub lead: Option<&'static str>,
    /// The lead wears the painted tool tile (`icons::tool_tile`) instead of a bare glyph: tools and skills.
    pub tile: bool,
    pub name: SharedString,
    pub desc: SharedString,
    pub group: Option<SharedString>,
}

impl PickRow {
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self { id: id.into(), lead: None, tile: false, name: name.into(), desc: SharedString::default(), group: None }
    }
    pub fn lead(mut self, glyph: &'static str) -> Self {
        self.lead = Some(glyph);
        self
    }
    /// The lead glyph on its painted tool tile (owner, Nov 17: tools show the coloured tile wherever they are added).
    pub fn tiled(mut self) -> Self {
        self.tile = true;
        self
    }
    pub fn desc(mut self, d: impl Into<SharedString>) -> Self {
        self.desc = d.into();
        self
    }
    pub fn group(mut self, g: impl Into<SharedString>) -> Self {
        self.group = Some(g.into());
        self
    }
}

/// How tall a list may be in a window `window_h` tall (CSS px): its cap, then the share of the window.
pub fn cap(window_h: f32) -> f32 {
    LIST_MAX_H.min(window_h * LIST_WINDOW_SHARE).max(ROW)
}

/// Section labels show only where the rows fall in two or more groups.
fn labelled(rows: &[PickRow]) -> bool {
    rows.iter().filter_map(|r| r.group.as_ref()).collect::<HashSet<_>>().len() > 1
}

/// Whether a label is drawn above row `i`: the first row of its group.
fn label_above(rows: &[PickRow], i: usize, labelled: bool) -> bool {
    labelled && rows[i].group.is_some() && (i == 0 || rows[i - 1].group != rows[i].group)
}

/// Each row's span in the content (CSS px from the top): from its section label, if it has one, to its bottom.
pub fn spans(rows: &[PickRow]) -> Vec<(f32, f32)> {
    let l = labelled(rows);
    let mut y = 0.0;
    rows.iter()
        .enumerate()
        .map(|(i, _)| {
            let top = y;
            y += if label_above(rows, i, l) { LABEL_H } else { 0.0 } + ROW + ROW_GAP;
            (top, y)
        })
        .collect()
}

/// The whole content's height.
pub fn content_h(rows: &[PickRow]) -> f32 {
    spans(rows).last().map_or(0.0, |s| s.1)
}

/// The scroll distance (CSS px, 0 = top) that shows row `i` whole in a `view_h` window already scrolled `scrolled`:
/// unchanged when it is in view, else the least move that brings it in.
pub fn reveal(rows: &[PickRow], i: usize, view_h: f32, scrolled: f32) -> f32 {
    let Some(&(top, bottom)) = spans(rows).get(i) else { return scrolled };
    let max = (content_h(rows) - view_h).max(0.0);
    let to = if top < scrolled {
        top
    } else if bottom > scrolled + view_h {
        bottom - view_h
    } else {
        scrolled
    };
    to.clamp(0.0, max)
}

/// A list's highlight and scroll, shared by clones.
#[derive(Clone)]
pub struct PickState {
    highlight: Rc<Cell<Option<usize>>>,
    scroll: ScrollHandle,
    view_h: Rc<Cell<f32>>,
}

impl Default for PickState {
    fn default() -> Self {
        Self::new()
    }
}

impl PickState {
    pub fn new() -> Self {
        Self { highlight: Rc::default(), scroll: ScrollHandle::new(), view_h: Rc::new(Cell::new(LIST_MAX_H)) }
    }
    pub fn highlight(&self) -> Option<usize> {
        self.highlight.get()
    }
    pub fn set_highlight(&self, i: Option<usize>) {
        self.highlight.set(i);
    }
    /// How far the list is scrolled (CSS px).
    pub fn scrolled(&self) -> f32 {
        -f32::from(self.scroll.offset().y) / zoom()
    }
    /// Scrolls to `to` CSS px.
    pub fn scroll_to(&self, to: f32) {
        self.scroll.set_offset(point(px(0.), -u(to)));
    }
    /// Scrolls row `i` into view.
    pub fn reveal(&self, rows: &[PickRow], i: usize) {
        let to = reveal(rows, i, self.view_h.get().min(content_h(rows)), self.scrolled());
        self.scroll_to(to);
    }
    /// The highlight moves `by` rows, wrapping; from nothing, down starts at the first and up at the last. The row
    /// scrolls into view.
    pub fn move_by(&self, rows: &[PickRow], by: i32) {
        let n = rows.len() as i32;
        if n == 0 {
            return;
        }
        let next = match self.highlight.get() {
            None if by > 0 => 0usize,
            None => (n - 1) as usize,
            Some(h) => (h as i32 + by).rem_euclid(n) as usize,
        };
        self.highlight.set(Some(next));
        self.reveal(rows, next);
    }
    /// The height the list was last drawn at (CSS px).
    pub fn view_h(&self) -> f32 {
        self.view_h.get()
    }
    pub fn set_view_h(&self, h: f32) {
        self.view_h.set(h);
    }
    pub(crate) fn handle(&self) -> &ScrollHandle {
        &self.scroll
    }
}

pub type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// Drops each description that would not show whole in a list `list_w` wide (CSS px, inside its padding): a row shows
/// its whole line or its name alone, never a description cut mid-word (ui-r4 #10, "Review the open pull requ…"). The
/// lit row's key hint is counted on every row, so a description does not come and go as the highlight moves.
pub fn fit_descs(rows: &mut [PickRow], list_w: f32, window: &Window) {
    use super::menu::{GLYPH_X, HINT_R, TEXT_X};
    use crate::typeface::text_width;
    let hint = text_width("\u{21b5}", HINT, window) + sp_5;
    for r in rows.iter_mut().filter(|r| !r.desc.is_empty()) {
        let text_x = if r.tile && r.lead.is_some() { GLYPH_X + TILE + sp_5 } else { TEXT_X };
        let room = list_w - text_x - HINT_R - hint;
        if text_width(&r.name, Role::CONTROL, window) + NAME_GAP + text_width(&r.desc, Role::META, window) > room {
            r.desc = SharedString::default();
        }
    }
}

/// The list: `rows` in a scroll container at most `max_h` tall (CSS px), row `lit` highlighted. `id` names the list;
/// each row is `{id}-{row.id}`. `hover` moves the highlight with the pointer, `pick` runs on a click.
#[allow(clippy::too_many_arguments)]
pub fn pick_list(id: &str, rows: &[PickRow], lit: Option<usize>, state: &PickState, max_h: f32, hover: Pick, pick: Pick, cx: &App) -> Stateful<Div> {
    let t = cx.theme().clone();
    state.set_view_h(max_h.min(content_h(rows)));
    let l = labelled(rows);
    let mut col = div().flex().flex_col();
    for (i, r) in rows.iter().enumerate() {
        if label_above(rows, i, l) {
            let g = r.group.clone().unwrap_or_default();
            col = col.child(div().h(u(LABEL_H)).pl(u(sp_4)).pt(u(sp_3)).flex().items_center().child(label(g, Role::HEAD, crate::typeface::head_ink(&t))));
        }
        let (h, p) = (hover.clone(), pick.clone());
        let sel = format!("{id}-{}", r.id);
        let mut text = div().flex().items_center().gap(u(NAME_GAP)).child(label(r.name.clone(), NAME, t.text1));
        if !r.desc.is_empty() {
            let dsel = format!("{sel}-desc");
            text = text.child(label(r.desc.clone(), DESC, t.text3).flex_1().min_w(px(0.)).text_ellipsis().debug_selector(move || dsel));
        }
        let mut row = menu_row(ElementId::Name(sel.clone().into()), r.name.clone(), cx).text(text).height(ROW).highlighted(lit == Some(i));
        if let Some(g) = r.lead {
            row = if r.tile { row.face(crate::icons::tool_tile(g, TILE).debug_selector(move || format!("tile-{g}")), TILE) } else { row.glyph(g, cx) };
        }
        let row = row.on_enter(move |w, cx| h(i, w, cx)).on_click(move |_, w, cx| p(i, w, cx));
        // Reason's list: no rule between rows, 2 under each.
        col = col.child(div().relative().mb(u(ROW_GAP)).debug_selector(move || sel.clone()).child(row));
    }
    div().id(ElementId::Name(format!("{id}-scroll").into())).max_h(u(max_h)).overflow_y_scroll().track_scroll(state.handle()).child(col)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row's step in the list.
    const PITCH: f32 = ROW + ROW_GAP;

    fn rows(n: usize) -> Vec<PickRow> {
        (0..n).map(|i| PickRow::new(format!("r{i}"), format!("row-{i}"))).collect()
    }

    /// A list taller than its cap scrolls: the last row is reachable, and a row already in view does not move it.
    #[test]
    fn reveal_brings_the_last_row_in_and_leaves_a_visible_row_alone() {
        let r = rows(30);
        let view = 320.0;
        assert_eq!(content_h(&r), 30.0 * PITCH);
        assert_eq!(reveal(&r, 29, view, 0.0), 30.0 * PITCH - view, "the last row scrolls fully in");
        assert_eq!(reveal(&r, 3, view, 0.0), 0.0, "a visible row leaves the scroll alone");
        assert_eq!(reveal(&r, 0, view, 400.0), 0.0, "the first row scrolls back to the top");
        assert_eq!(reveal(&r, 12, view, 0.0), 13.0 * PITCH - view, "a row below the fold scrolls in by the least move");
    }

    /// A section label above a group's first row is revealed with it.
    #[test]
    fn labels_count_in_the_geometry_only_with_two_groups() {
        let one: Vec<PickRow> = rows(3).into_iter().map(|r| r.group("Skills")).collect();
        assert_eq!(content_h(&one), 3.0 * PITCH, "one group draws no label");
        let two: Vec<PickRow> = rows(4).into_iter().enumerate().map(|(i, r)| r.group(if i < 2 { "Commands" } else { "Built in" })).collect();
        assert_eq!(content_h(&two), 4.0 * PITCH + 2.0 * LABEL_H);
        assert_eq!(spans(&two)[2].0, 2.0 * PITCH + LABEL_H, "the second group starts under its label");
    }

    /// Reason's `/` and `@` list (demo.reasonmachines.com, Nov 27 2026): rows 28 tall, 2 apart, section labels 28,
    /// no rule between rows, the name and its quiet description on one line at 14.
    #[test]
    fn the_list_is_reasons() {
        assert_eq!((ROW, ROW_GAP, LABEL_H), (28.0, 2.0, 28.0));
        assert_eq!((NAME.size, DESC.size), (14.0, 14.0));
        let r = rows(3);
        assert_eq!(spans(&r)[1], (ROW + ROW_GAP, 2.0 * (ROW + ROW_GAP)), "each row steps one row and its gap");
        assert!(!include_str!("pick_list.rs").contains(concat!(".bg(t.", "hairline)")), "no rule between rows");
    }

    /// The cap follows the window: never over its constant, never more than the share of a short window.
    #[test]
    fn the_cap_follows_the_window() {
        assert_eq!(cap(2000.0), LIST_MAX_H);
        assert_eq!(cap(400.0), 400.0 * LIST_WINDOW_SHARE);
    }

    /// Arrow keys wrap and the lit row is always inside the scrolled window.
    #[test]
    fn move_by_wraps_and_keeps_the_row_in_view() {
        let r = rows(30);
        let s = PickState::new();
        s.set_view_h(320.0);
        s.move_by(&r, -1);
        assert_eq!(s.highlight(), Some(29), "up from nothing starts at the last row");
        assert!((s.scrolled() - (30.0 * PITCH - 320.0)).abs() < 0.01, "and scrolls it in: {}", s.scrolled());
        s.move_by(&r, 1);
        assert_eq!(s.highlight(), Some(0), "down from the last wraps");
        assert!(s.scrolled().abs() < 0.01, "and back to the top");
    }
}
