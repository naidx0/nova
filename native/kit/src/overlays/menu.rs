//! COMPONENTS D "Popover menu" (002, 013 menu A): rows 32 tall with a 14 icon (text-1 as the PNGs
//! draw it; the spec says text-2), a 13 label and a 12
//! hint; section labels 11.5/500 text-3; hairline dividers; the highlighted row takes the neutral raised
//! `hover` fill, never the primary (UI-RULES 5), inset [`PAD`] with the 150 ms fade. Keyboard: up and down move, enter picks, right opens
//! a submenu and left closes it. Pointer and keyboard share one highlight.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, Div, ElementId, Entity, Hsla, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::controls::pick_list::{self, pick_list, Pick, PickRow, PickState};
use crate::controls::{avatar, mix};
use crate::icons::{mark, Mark};
use crate::motion::present::{self, Appear};
use crate::theme::{ActiveTheme, Theme};
use crate::typeface::{label, Role};
use crate::units::{sp_1, sp_3, sp_5, u};

use super::glyphs::glyph;
use super::place::{place_cut, Align, Placement, Rect, Side};
use super::Content;

/// What sits at the start of a row.
#[derive(Clone, Debug, PartialEq)]
pub enum Lead {
    None,
    /// A kit icon or stand-in glyph in the row's icon colour.
    Icon(&'static str),
    /// A glyph in a colour the caller gives (provider logos, in the theme's logo tint).
    Tinted(&'static str, Hsla),
    /// A pilot mark in its own colour.
    Mark(Mark),
    /// A person or workspace avatar: initials and fill.
    Avatar(SharedString, u32),
    /// "#" for a channel.
    Hash,
    /// A project's tile: its glyph or letters on its colour (plan section 14).
    Tile(crate::project_tile::ProjectTile),
}

/// Draws `lead` in a `size` box.
pub fn lead(l: &Lead, size: f32, color: Hsla, t: &Theme) -> AnyElement {
    match l {
        Lead::None => div().into_any_element(),
        Lead::Icon(n) => glyph(n, size, color).into_any_element(),
        Lead::Tinted(n, c) => glyph(n, size, *c).into_any_element(),
        Lead::Mark(m) => mark(*m, size, t).into_any_element(),
        Lead::Avatar(i, fill) => avatar(i.clone(), size, *fill).into_any_element(),
        Lead::Hash => crate::center::centered(size, size).child(label("#", Role::SECONDARY, t.text3)).into_any_element(),
        Lead::Tile(tile) => crate::project_tile::tile("menu-tile", tile, size).into_any_element(),
    }
}

pub type Select = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct MenuItem {
    pub id: SharedString,
    pub lead: Lead,
    pub text: SharedString,
    pub hint: Option<SharedString>,
    /// Content of the panel this row opens beside the menu (013 "Model").
    pub submenu: Option<Content>,
    /// The panel is a pick list (Commands, Skills, Tools): the menu's keys move and pick inside it.
    pub list: Option<SubList>,
    pub on_select: Option<Select>,
}

/// A row's pick list: its rows, highlight and scroll, and what a pick does.
#[derive(Clone)]
pub struct SubList {
    pub id: SharedString,
    pub rows: Rc<Vec<PickRow>>,
    pub state: PickState,
    pub on_pick: Pick,
    /// The rows' width (CSS px), inside the panel's padding.
    pub width: f32,
}

impl SubList {
    /// The panel's size (CSS px) in a layer `layer_h` tall: padding around the rows, cut at the list's cap.
    pub fn size(&self, layer_h: f32) -> (f32, f32) {
        (self.width + 2.0 * PAD, pick_list::content_h(&self.rows).min(pick_list::cap(layer_h) - 2.0 * PAD) + 2.0 * PAD)
    }

    fn content(&self, window: &Window, cx: &mut App) -> AnyElement {
        let mut rows = (*self.rows).clone();
        pick_list::fit_descs(&mut rows, self.width, window);
        let max = pick_list::cap(super::layer_size(cx).1) - 2.0 * PAD;
        let st = self.state.clone();
        let hover: Pick = Rc::new(move |i, w, _| {
            st.set_highlight(Some(i));
            w.refresh();
        });
        let on_pick = self.on_pick.clone();
        let pick: Pick = Rc::new(move |i, w, cx| {
            super::close(w, cx);
            on_pick(i, w, cx);
        });
        let lit = self.state.highlight();
        div().w(u(self.width + 2.0 * PAD)).p(u(PAD)).child(pick_list(&self.id, &rows, lit, &self.state, max, hover, pick, cx)).into_any_element()
    }

    fn reset(&self) {
        self.state.set_highlight(None);
        self.state.scroll_to(0.0);
    }
}

impl MenuItem {
    pub fn new(id: impl Into<SharedString>, lead: Lead, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), lead, text: text.into(), hint: None, submenu: None, list: None, on_select: None }
    }
    pub fn hint(mut self, h: impl Into<SharedString>) -> Self {
        self.hint = Some(h.into());
        self
    }
    pub fn submenu(mut self, content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.submenu = Some(Rc::new(content));
        self
    }
    /// The row opens a pick list beside the menu: `rows` in a scroll container `width` wide, `list_id` naming it
    /// (each row is `{list_id}-{row.id}`), `on_pick` run with the row's index after the menu closes.
    pub fn pick_list(mut self, list_id: impl Into<SharedString>, rows: Vec<PickRow>, width: f32, on_pick: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        let list = SubList { id: list_id.into(), rows: Rc::new(rows), state: PickState::new(), on_pick: Rc::new(on_pick), width };
        let draw = list.clone();
        self.submenu = Some(Rc::new(move |w, cx| draw.content(w, cx)));
        self.list = Some(list);
        self
    }
    pub fn on_select(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(f));
        self
    }
}

#[derive(Clone)]
pub enum MenuEntry {
    Label(SharedString),
    Item(MenuItem),
    Divider,
}

/// A menu's rows and its highlight. Hold it in an `Entity` while the menu is open.
pub struct Menu {
    pub id: SharedString,
    pub entries: Vec<MenuEntry>,
    pub width: f32,
    /// Index into `entries` of the highlighted item.
    pub highlighted: Option<usize>,
    /// Index of the item whose submenu is open.
    pub sub_open: Option<usize>,
    /// Width and height of the submenu panel (placement needs them before it is drawn).
    pub sub_size: (f32, f32),
    /// A list inside another popover (DM settings): picking runs the item without closing the
    /// overlay.
    pub keep_open: bool,
    /// The submenu drawn last and where it is in its entrance, and the one closing and where it is in its exit
    /// (submenus move like the menus they hang from, on the same drop-in, [`present::POP`]).
    sub_shown: Option<(usize, Appear)>,
    sub_leaving: Option<(usize, Appear)>,
}

/// What a key press did to a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKey {
    Moved,
    /// Enter on an item: run it (the caller closes the menu).
    Pick(usize),
    SubOpened,
    SubClosed,
    /// Enter on a row of the open pick list: (the menu item that owns it, the row).
    PickSub(usize, usize),
    Ignored,
}

impl Menu {
    pub fn new(id: impl Into<SharedString>, width: f32, entries: Vec<MenuEntry>) -> Self {
        Self { id: id.into(), entries, width, highlighted: None, sub_open: None, sub_size: (440.0, 244.0), keep_open: false, sub_shown: None, sub_leaving: None }
    }

    fn selectable(&self) -> Vec<usize> {
        self.entries.iter().enumerate().filter_map(|(i, e)| matches!(e, MenuEntry::Item(_)).then_some(i)).collect()
    }

    pub fn item(&self, i: usize) -> Option<&MenuItem> {
        match self.entries.get(i) {
            Some(MenuEntry::Item(it)) => Some(it),
            _ => None,
        }
    }

    /// Moves the highlight `by` items, wrapping; from nothing, down starts at the first and up at
    /// the last.
    pub fn move_by(&mut self, by: i32) {
        let items = self.selectable();
        if items.is_empty() {
            return;
        }
        let n = items.len() as i32;
        let at = self.highlighted.and_then(|h| items.iter().position(|&i| i == h));
        let next = match at {
            None if by > 0 => 0,
            None => n - 1,
            Some(p) => (p as i32 + by).rem_euclid(n),
        };
        self.highlighted = Some(items[next as usize]);
        // Moving off a submenu row closes its panel.
        if self.sub_open.is_some() && self.sub_open != self.highlighted {
            self.sub_open = None;
        }
    }

    /// Pointer over an item: it takes the highlight and opens (or closes) the submenu.
    pub fn hover(&mut self, i: usize) {
        self.highlighted = Some(i);
        let opens = self.item(i).and_then(|it| it.submenu.as_ref()).map(|_| i);
        if opens.is_some() && self.sub_open != opens {
            if let Some(l) = self.item(i).and_then(|it| it.list.as_ref()) {
                l.reset();
            }
        }
        self.sub_open = opens;
    }

    /// Notes a submenu opened or closed since the last frame. One that comes back while it still leaves (the pointer
    /// off its row and back) turns back in from where it is instead of starting over (Max: "people...
    /// open multiple times in a row").
    fn track_sub(&mut self, reduce: bool) {
        if self.sub_shown.map(|(i, _)| i) == self.sub_open {
            return;
        }
        let was_leaving = self.sub_leaving.take();
        if let Some((old, mut pose)) = self.sub_shown.take() {
            pose.hide(reduce);
            self.sub_leaving = Some((old, pose));
        }
        self.sub_shown = self.sub_open.map(|i| {
            let mut pose = match was_leaving {
                Some((j, pose)) if j == i => pose,
                _ => Appear::hidden(present::POP),
            };
            pose.show(reduce);
            (i, pose)
        });
    }

    /// Opens row `h`'s submenu by key: a pick list starts with its first row lit.
    fn open_sub(&mut self, h: usize) {
        self.sub_open = Some(h);
        if let Some(l) = self.item(h).and_then(|it| it.list.as_ref()) {
            l.reset();
            l.state.move_by(&l.rows, 1);
        }
    }

    pub fn key(&mut self, ev: &KeyDownEvent) -> MenuKey {
        // An open pick list takes the arrows and enter: its highlight moves and scrolls into view.
        if let Some(i) = self.sub_open {
            if let Some(l) = self.item(i).and_then(|it| it.list.clone()) {
                match ev.keystroke.key.as_str() {
                    "down" => {
                        l.state.move_by(&l.rows, 1);
                        return MenuKey::Moved;
                    }
                    "up" => {
                        l.state.move_by(&l.rows, -1);
                        return MenuKey::Moved;
                    }
                    "enter" => {
                        if let Some(r) = l.state.highlight() {
                            return MenuKey::PickSub(i, r);
                        }
                    }
                    _ => {}
                }
            }
        }
        match ev.keystroke.key.as_str() {
            "down" => {
                self.move_by(1);
                MenuKey::Moved
            }
            "up" => {
                self.move_by(-1);
                MenuKey::Moved
            }
            "right" => match self.highlighted {
                Some(h) if self.item(h).is_some_and(|it| it.submenu.is_some()) => {
                    self.open_sub(h);
                    MenuKey::SubOpened
                }
                _ => MenuKey::Ignored,
            },
            "left" | "escape" if self.sub_open.is_some() => {
                self.sub_open = None;
                MenuKey::SubClosed
            }
            "enter" => match self.highlighted {
                Some(h) if self.item(h).is_some_and(|it| it.submenu.is_some()) => {
                    self.open_sub(h);
                    MenuKey::SubOpened
                }
                Some(h) => MenuKey::Pick(h),
                None => MenuKey::Ignored,
            },
            _ => MenuKey::Ignored,
        }
    }
}

/// Handles a key for a menu held in `menu`: moves, opens submenus, and on enter runs the item and
/// closes the overlay. Use as the overlay's key handler.
pub fn handle_key(menu: &Entity<Menu>, ev: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    let r = menu.update(cx, |m, cx| {
        let r = m.key(ev);
        cx.notify();
        r
    });
    match r {
        MenuKey::Pick(i) => {
            let f = menu.read(cx).item(i).and_then(|it| it.on_select.clone());
            super::close(window, cx);
            if let Some(f) = f {
                f(window, cx);
            }
            true
        }
        MenuKey::PickSub(i, row) => {
            let list = menu.read(cx).item(i).and_then(|it| it.list.clone());
            super::close(window, cx);
            if let Some(l) = list {
                (l.on_pick)(row, window, cx);
            }
            true
        }
        MenuKey::Ignored => false,
        _ => {
            window.refresh();
            true
        }
    }
}

/// A row's fill mix (0..1): the keyboard highlight of every menu and picker, lit at once and leaving over
/// `ease::HIGHLIGHT` ([`crate::controls::highlight_mix`]; it faded 150 ms both ways here before round 2).
pub fn row_mix(id: ElementId, lit: bool, window: &mut Window, cx: &mut App) -> f32 {
    crate::controls::highlight_mix(id, lit, 0.0, window, cx)
}

/// The highlighted-row fill on a raised surface: `--hover` in light; dark measures `#2c2c2e` on
/// 009 and 013 (the dark `--hover` token is for the page background). TODO(kit): a `hover_raised`
/// token.
pub fn hover_fill(t: &Theme) -> Hsla {
    t.hover_raised
}

/// Geometry of a row inside the popover's 4 px padding (UI-RULES 5): icon at 10, label at 35, hint 10 from
/// the right.
pub use crate::controls::menu::{GLYPH, GLYPH_X, HINT, HINT_R, ROW_H, TEXT, TEXT_X};
/// A hint's width per character (its 12 px face, a little over the average), for the room the row's words leave it.
const HINT_CHAR_W: f32 = 7.0;
/// Good Company BRAND 16: a menu has 12 corners and rows 32 with corners 6. Padding 8, on the grid (Max, Nov 22 2026:
/// "don't condense, spread out"; 6 was the tightest inset in the kit).
pub const PAD: f32 = 8.0;

/// Where a submenu hangs off its menu: to the right of its own row, top edges together, a hairline gap out, so the
/// pointer crosses from the row into the panel without passing over another row (owner, Nov 15 2026: Tools opened
/// over the top of the list and could not be picked); `place_cut` flips it left or clamps it inside the window and
/// cuts it to the window's height.
const SUB_PLACEMENT: Placement = Placement::new(Side::Right, Align::Start).gap(sp_1);

/// Where row `i` starts inside the menu (CSS px from its top edge).
fn row_top(entries: &[MenuEntry], i: usize) -> f32 {
    PAD + entries[..i]
        .iter()
        .map(|e| match e {
            MenuEntry::Label(_) => 28.0,
            MenuEntry::Divider => 11.0,
            MenuEntry::Item(_) => ROW_H,
        })
        .sum::<f32>()
}

/// The menu's size (CSS px) as [`render`] draws it with no submenu open: its width, and its rows between the pads.
pub(super) fn size(m: &Menu) -> (f32, f32) {
    (m.width, row_top(&m.entries, m.entries.len()) + PAD)
}

/// The menu panel's content (the layer draws the surface): rows, labels and dividers, plus the
/// open submenu beside the menu on whichever side has room.
pub fn render(menu: &Entity<Menu>, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    if !super::drawing_ghost() {
        let reduce = cx.reduce_motion();
        menu.update(cx, |m, _| m.track_sub(reduce));
    }
    let m = menu.read(cx);
    let (width, highlighted, sub_open, sub_size, menu_id, keep) = (m.width, m.highlighted, m.sub_open, m.sub_size, m.id.clone(), m.keep_open);
    let (sub_shown, sub_leaving) = (m.sub_shown.filter(|_| !super::drawing_ghost()), m.sub_leaving.filter(|_| !super::drawing_ghost()));
    let entries = m.entries.clone();
    let mut col = div().relative().w(u(width)).p(u(PAD)).flex().flex_col();
    for (i, e) in entries.iter().enumerate() {
        match e {
            MenuEntry::Label(s) => {
                col = col.child(div().h(u(28.)).pl(u(10.)).pt(u(sp_5)).child(label(s.clone(), Role::HEAD, crate::typeface::head_ink(&t))));
            }
            MenuEntry::Divider => {
                col = col.child(div().h(u(11.)).px(u(10.)).pt(u(sp_3)).child(div().h(u(1.)).bg(t.hairline)));
            }
            MenuEntry::Item(it) => {
                let lit = highlighted == Some(i);
                let id = ElementId::Name(format!("{menu_id}-{}", it.id).into());
                let k = row_mix(id.clone(), lit, window, cx);
                let ps = crate::controls::press_state(id.clone(), window, cx);
                let p = crate::controls::hover_mix(&ps, window, cx);
                let fill = crate::controls::pressed(mix(gpui::transparent_black(), hover_fill(&t), k), hover_fill(&t), p);
                let me = menu.clone();
                let me2 = menu.clone();
                let pick = it.on_select.clone();
                let has_sub = it.submenu.is_some();
                let hint = it.hint.clone();
                let sel = format!("{menu_id}-{}", it.id);
                col = col.child(
                    div()
                        .id(id)
                        .debug_selector(move || sel)
                        .relative()
                        .h(u(ROW_H))
                        .rounded(u(crate::controls::menu::ROW_RADIUS))
                        .bg(fill)
                        .cursor_pointer()
                        .map(|d| crate::controls::on_press(d, &ps))
                        .on_hover(move |on, window, cx| {
                            // The first frame draws an unplaced (invisible) popover at its anchor:
                            // the pointer over the trigger must not take the highlight then.
                            if *on && super::placed(cx).is_some() {
                                me.update(cx, |m, cx| {
                                    m.hover(i);
                                    cx.notify();
                                });
                                window.refresh();
                            }
                        })
                        .on_click(move |_, window, cx| {
                            if has_sub {
                                me2.update(cx, |m, cx| {
                                    m.sub_open = Some(i);
                                    cx.notify();
                                });
                                return;
                            }
                            if !keep {
                                super::close(window, cx);
                            }
                            if let Some(f) = &pick {
                                f(window, cx);
                            }
                        })
                        .child(div().absolute().left(u(GLYPH_X)).top_0().h_full().flex().items_center().child(lead(&it.lead, GLYPH, t.text1, &t)))
                        // The words stop short of the hint and the chevron and end in an ellipsis (a long one ran under them).
                        .child({
                            let room = hint.as_ref().map_or(0.0, |h| h.chars().count() as f32 * HINT_CHAR_W + sp_5) + if has_sub { 10.0 + sp_5 } else { 0.0 };
                            div()
                                .absolute()
                                .left(u(TEXT_X))
                                .right(u(HINT_R + room))
                                .top_0()
                                .h_full()
                                .flex()
                                .items_center()
                                .overflow_hidden()
                                .child(crate::typeface::clip_fill(label(it.text.clone(), TEXT, t.text1)))
                        })
                        .child(
                            div()
                                .absolute()
                                .right(u(HINT_R))
                                .top_0()
                                .h_full()
                                .flex()
                                .items_center()
                                .gap(u(sp_5))
                                .children(hint.map(|h| label(h, HINT, t.text3)))
                                .when(has_sub, |d| d.child(crate::center::centered(10., 10.).child(crate::icons::icon("chevron-right", 12., t.text3)))),
                        ),
                );
            }
        }
    }
    // The open submenu is a popover of its own: `place_cut` puts it beside the menu on whichever
    // side has room, keeps it inside the window and cuts its height (it scrolls inside itself).
    // Drawn deferred, it is a sibling of the menu surface — the surface's scroll clip cannot cut it.
    let Some((anchor, _)) = super::placed(cx) else { return col };
    let (lw, lh) = super::layer_size(cx);
    let reduce = cx.reduce_motion();
    // Where row `at`'s submenu hangs, the side it hangs on, its row, and whether its size is known (a pick list's).
    let place = |at: usize| {
        let size = match entries.get(at) {
            Some(MenuEntry::Item(it)) => it.list.as_ref().map(|l| l.size(lh)),
            _ => None,
        };
        let (sw, sh) = size.unwrap_or(sub_size);
        let row = Rect::new(anchor.x, anchor.y + row_top(&entries, at), anchor.w, ROW_H);
        let (rect, side) = place_cut(row, sw, sh, Rect::new(0., 0., lw, lh), SUB_PLACEMENT);
        (rect, side, row, size.is_some())
    };
    let content_of = |at: usize| match entries.get(at) {
        Some(MenuEntry::Item(it)) => it.submenu.clone(),
        _ => None,
    };
    // It closes the way it opened: shrinking back toward its row as it fades, from where it was.
    if let Some((at, pose)) = sub_leaving {
        pose.tick(window);
        if pose.gone() {
            menu.update(cx, |m, _| m.sub_leaving = None);
        } else if let Some(sub) = content_of(at) {
            let (rect, side, row, _) = place(at);
            let content = sub(window, cx);
            let catcher = div().id("submenu-catcher").absolute().left_0().top_0().size_full().occlude();
            col = col.child(moving_panel("submenu-ghost", rect, side, row, pose, content.into_any_element(), Some(catcher.into_any_element()), (lw, lh), cx));
        }
    }
    if let Some(sub) = sub_open.and_then(content_of) {
        let at = sub_open.unwrap_or(0);
        let (rect, side, row, known) = place(at);
        let content = sub(window, cx);
        let pose = sub_shown.map_or(Appear::shown(present::POP), |(_, p)| p);
        pose.tick(window);
        let k = pose.alpha();
        if pose.active() && !reduce {
            // Walk r3 (owner, Nov 28): it grows from its row's edge with the menus' scale, its box swept while it moves.
            col = col.child(moving_panel("submenu", rect, side, row, pose, content, None, (lw, lh), cx));
        } else {
            let panel = crate::controls::popover(cx)
                .id("submenu")
                .debug_selector(|| "submenu".into())
                .max_w(u(rect.w))
                .max_h(u(rect.h))
                .when(!known && sub_size.1 > rect.h, |d| d.overflow_y_scroll())
                .opacity(k)
                .occlude()
                .child(content);
            col = col.child(gpui::deferred(
                gpui::anchored().snap_to_window().position(gpui::point(u(rect.x), u(rect.y))).child(panel),
            ));
        }
    }
    col
}

/// A submenu mid-scale, drawn over the whole layer: its box at `pose`'s scale about the edge it hangs from on `row`,
/// swept over the shutter (blur) while it moves, the content pinned at its resting place and never clipped (its rows
/// take the pointer mid-scale, as the layer's do), at the pose's opacity.
#[allow(clippy::too_many_arguments)] // one draw call with the move's whole state
fn moving_panel(
    sel: &'static str,
    rect: Rect,
    side: Side,
    row: Rect,
    pose: Appear,
    content: AnyElement,
    over: Option<AnyElement>,
    (lw, lh): (f32, f32),
    cx: &mut App,
) -> AnyElement {
    let (reduce, a) = (cx.reduce_motion(), pose.alpha());
    let (frame, dx, dy) = super::layer::pinned_frame(rect, side, row, pose.scale());
    let trail = super::layer::swept_box("submenu-blur", |m| super::layer::scaled_frame(rect, side, row, pose.scale_at(m)).0, a, pose.active() && !reduce, cx);
    let shell = if trail.is_some() { super::layer::bare_shell() } else { crate::controls::popover(cx) };
    let panel = shell
        .id(sel)
        .debug_selector(move || sel.into())
        .absolute()
        .left(u(frame.x))
        .top(u(frame.y))
        .w(u(frame.w))
        .h(u(frame.h))
        .opacity(a)
        .occlude()
        .child(div().absolute().left(u(dx)).top(u(dy)).child(content))
        .children(over);
    gpui::deferred(gpui::anchored().position(gpui::point(u(0.), u(0.))).child(div().relative().w(u(lw)).h(u(lh)).children(trail.into_iter().flatten()).child(panel))).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext, Keystroke};

    fn key(s: &'static str) -> KeyDownEvent {
        KeyDownEvent { keystroke: Keystroke::parse(s).unwrap(), is_held: false, prefer_character_input: false }
    }

    fn add_menu() -> Menu {
        Menu::new(
            "add",
            250.0,
            vec![
                MenuEntry::Label("Add".into()),
                MenuEntry::Item(MenuItem::new("mention", Lead::Icon("at"), "Mention a pilot").hint("@")),
                MenuEntry::Item(MenuItem::new("attach", Lead::Icon("paperclip"), "Attach file")),
                MenuEntry::Divider,
                MenuEntry::Item(MenuItem::new("model", Lead::Icon("cpu"), "Model").submenu(|_, _| div().into_any_element())),
            ],
        )
    }

    /// UI-RULES 5: the highlighted row draws the neutral raised hover fill, never the primary.
    #[gpui::test]
    fn the_menu_highlight_is_the_neutral_hover_never_primary(cx: &mut gpui::TestAppContext) {
        cx.update(crate::theme::init);
        let (_v, cx) = cx.add_window_view(|_, cx| {
            Probe(cx.new(|_| {
                let mut m = Menu::new("lit", 200.0, vec![MenuEntry::Item(MenuItem::new("one", Lead::None, "One"))]);
                m.highlighted = Some(0);
                m
            }))
        });
        cx.run_until_parked();
        let row = cx.debug_bounds("lit-one").expect("the row is drawn");
        let scale = cx.update(|w, _| w.scale_factor());
        let quads = cx.update(|w, _| w.painted_quads());
        let want = crate::controls::mix(gpui::transparent_black(), Theme::light().hover_raised, 1.0);
        assert!(
            quads.iter().any(|q| {
                q.background == gpui::Background::from(want)
                    && (q.bounds.origin.x.0 - f32::from(row.origin.x) * scale).abs() < 0.6
                    && (q.bounds.origin.y.0 - f32::from(row.origin.y) * scale).abs() < 0.6
            }),
            "the highlighted row draws the raised hover fill"
        );
        for t in [Theme::light(), Theme::dark()] {
            assert_ne!(hover_fill(&t), t.primary, "the highlight is not the primary");
        }
    }

    struct Probe(Entity<Menu>);
    impl gpui::Render for Probe {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div().p(u(32.)).child(div().debug_selector(|| "menu-col".into()).child(render(&self.0, window, cx)))
        }
    }

    /// The panel pads 8 and its rows are the kit's menu row (contract change, walk-r2 lane R: Reason's 32, was 36).
    #[gpui::test]
    fn the_menu_pads_eight_with_rows_of_thirty_six(cx: &mut gpui::TestAppContext) {
        cx.update(crate::theme::init);
        let rows = vec![
            MenuEntry::Item(MenuItem::new("one", Lead::Icon("at"), "One")),
            MenuEntry::Item(MenuItem::new("two", Lead::Icon("at"), "Two")),
        ];
        let (_v, cx) = cx.add_window_view(|_, cx| Probe(cx.new(|_| Menu::new("pad", 200.0, rows))));
        cx.run_until_parked();
        let col = cx.debug_bounds("menu-col").expect("menu drawn");
        let one = cx.debug_bounds("pad-one").expect("row drawn");
        let two = cx.debug_bounds("pad-two").expect("row drawn");
        assert_eq!((one.left() - col.left(), one.top() - col.top()), (gpui::px(8.), gpui::px(8.)), "padding 8, on the grid");
        assert_eq!(one.size.height, gpui::px(crate::controls::menu::ROW_H), "rows at the kit's menu row");
        assert_eq!(col.bottom() - two.bottom(), gpui::px(8.), "padding 8 under the last row");
    }

    struct Root;
    impl gpui::Render for Root {
        fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().child(super::super::layer(cx))
        }
    }

    /// UI-RULES 5: Escape closes an open menu, and so does a click outside it; neither picks a row.
    #[gpui::test]
    fn escape_and_a_click_outside_close_the_menu(cx: &mut gpui::TestAppContext) {
        use super::super::{open_id, open_menu, Align, Placement, Rect, Side};
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(700.)));
        let picked = Rc::new(std::cell::Cell::new(false));
        let open = |cx: &mut gpui::VisualTestContext| {
            let p = picked.clone();
            let rows = vec![MenuEntry::Item(MenuItem::new("go", Lead::None, "Go").on_select(move |_, _| p.set(true)))];
            cx.update(|w, cx| {
                open_menu("esc-menu", Rect::new(300., 150., 120., 28.), Placement::new(Side::Bottom, Align::Start), 200., rows, Some(0), None, w, cx);
            });
            cx.run_until_parked();
            assert_eq!(cx.update(|_, cx| open_id(cx)).as_deref(), Some("esc-menu"), "the menu is open");
        };
        open(cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| open_id(cx)), None, "Escape closes it");
        open(cx);
        cx.simulate_click(gpui::point(gpui::px(900.), gpui::px(650.)), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| open_id(cx)), None, "a click outside closes it");
        assert!(!picked.get(), "neither picked the highlighted row");
    }

    #[test]
    fn arrows_skip_labels_and_dividers_and_wrap() {
        let mut m = add_menu();
        assert_eq!(m.key(&key("down")), MenuKey::Moved);
        assert_eq!(m.highlighted, Some(1), "the label is skipped");
        m.move_by(1);
        m.move_by(1);
        assert_eq!(m.highlighted, Some(4), "the divider is skipped");
        m.move_by(1);
        assert_eq!(m.highlighted, Some(1), "wraps to the first item");
        let mut fresh = add_menu();
        fresh.move_by(-1);
        assert_eq!(fresh.highlighted, Some(4), "up from nothing starts at the last");
    }

    #[test]
    fn enter_picks_and_submenus_open_and_close() {
        let mut m = add_menu();
        assert_eq!(m.key(&key("enter")), MenuKey::Ignored, "nothing highlighted");
        m.move_by(1);
        assert_eq!(m.key(&key("enter")), MenuKey::Pick(1));
        assert_eq!(m.key(&key("right")), MenuKey::Ignored, "no submenu on this row");
        m.hover(4);
        assert_eq!(m.sub_open, Some(4), "hovering a submenu row opens it");
        assert_eq!(m.key(&key("left")), MenuKey::SubClosed);
        assert_eq!(m.key(&key("right")), MenuKey::SubOpened);
        m.move_by(1);
        assert_eq!(m.sub_open, None, "moving off the row closes its panel");
        m.hover(2);
        assert_eq!(m.sub_open, None);
    }

    fn frame(cx: &mut gpui::VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// UI-RULES 5 (PR 1285, findings 1 and 2): a submenu is placed through `place_cut` like every
    /// other popover — it flips side or clamps to stay inside the window, never landing outside it.
    #[gpui::test]
    fn a_submenu_never_leaves_the_window(cx: &mut gpui::TestAppContext) {
        use super::super::{open_menu, Align, Placement, Rect, Side};
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        // An 800 px window leaves a 400 px submenu no room on either side of a menu at x 300..500.
        cx.simulate_resize(gpui::size(gpui::px(800.), gpui::px(600.)));
        let rows = vec![MenuEntry::Item(
            MenuItem::new("model", Lead::None, "Model").submenu(|_, _| {
                div().debug_selector(|| "submenu-content".into()).w(u(400.)).h(u(240.)).into_any_element()
            }),
        )];
        cx.update(|w, cx| {
            let m = open_menu("sub-window", Rect::new(300., 150., 200., 28.), Placement::new(Side::Bottom, Align::Start).gap(4.), 200., rows, None, None, w, cx);
            m.update(cx, |m, _| {
                m.sub_size = (400., 240.);
                m.sub_open = Some(0);
            });
        });
        frame(cx);
        frame(cx);
        frame(cx);
        let b = cx.debug_bounds("submenu-content").expect("the submenu is drawn");
        assert!(b.left() >= gpui::px(0.) && b.right() <= gpui::px(800.), "the submenu stays inside the 800 px window: {b:?}");
        assert!(b.top() >= gpui::px(0.) && b.bottom() <= gpui::px(600.), "and inside its height: {b:?}");
    }

    /// Owner walkthrough, Nov 15 2026 (Skills and Commands did not scroll, Tools opened over the top and could not be
    /// picked): a pick list is cut to its cap in a short window, hangs beside its own row (top edges together, so the
    /// pointer crosses straight into it), scrolls, and the arrow keys reach the last row and enter picks it.
    #[gpui::test]
    fn a_pick_list_is_bounded_beside_its_row_and_the_last_row_is_reachable(cx: &mut gpui::TestAppContext) {
        use super::super::{open_menu, Align, Placement, Rect, Side};
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(500.)));
        let rows: Vec<PickRow> = (0..40).map(|i| PickRow::new(format!("s{i}"), format!("skill-{i}"))).collect();
        let picked = Rc::new(std::cell::Cell::new(usize::MAX));
        let seen = picked.clone();
        let entries = vec![
            MenuEntry::Item(MenuItem::new("first", Lead::None, "First")),
            MenuEntry::Item(MenuItem::new("skills", Lead::None, "Skills").pick_list("pl", rows, 240., move |i, _, _| seen.set(i))),
        ];
        let m = cx.update(|w, cx| open_menu("pl-menu", Rect::new(300., 40., 200., 28.), Placement::new(Side::Bottom, Align::Start).gap(4.), 200., entries, None, None, w, cx));
        m.update(cx, |m, _| m.hover(1));
        for _ in 0..3 {
            frame(cx);
        }
        let row = cx.debug_bounds("pl-menu-skills").expect("the Skills row is drawn");
        let sub = cx.debug_bounds("submenu").expect("the list is drawn");
        assert!(sub.size.height <= gpui::px(300.0 + 1.0), "the list is cut to 60% of the 500 px window: {sub:?}");
        assert!((f32::from(sub.top() - row.top())).abs() < 2.5, "it hangs from its own row: {sub:?} vs {row:?}");
        assert!(sub.bottom() <= gpui::px(500.), "and stays inside the window: {sub:?}");
        // Keys: right opens it on its first row, down reaches the last, the scroll follows, enter picks it.
        m.update(cx, |m, _| m.sub_open = None);
        assert_eq!(m.update(cx, |m, _| m.key(&key("right"))), MenuKey::SubOpened);
        for _ in 0..39 {
            m.update(cx, |m, _| m.key(&key("down")));
        }
        let (lit, scrolled, max) = m.read_with(cx, |m, _| {
            let l = m.item(1).and_then(|it| it.list.clone()).expect("a list");
            (l.state.highlight(), l.state.scrolled(), pick_list::content_h(&l.rows) - l.state.view_h())
        });
        assert_eq!(lit, Some(39), "arrows reach the last row");
        assert!((scrolled - max).abs() < 1.0, "and scroll it into view: {scrolled} of {max}");
        assert_eq!(m.update(cx, |m, _| m.key(&key("enter"))), MenuKey::PickSub(1, 39));
    }

    /// Walk r3 (owner, Nov 28: submenus still opened the old way): a submenu grows from its row's edge with the menus'
    /// scale and blur at their speed, and shrinks back toward that edge as it closes. With blur off it still scales.
    /// Walk r5 (owner, Nov 29) took the scale to .96, so the specimen is a wide submenu (600): on .96 a 300 one sweeps
    /// about a pixel over the shutter.
    #[gpui::test]
    fn a_submenu_grows_from_its_row_with_a_motion_blur_and_shrinks_back_as_it_closes(cx: &mut gpui::TestAppContext) {
        use super::super::{open_menu, Align, Placement, Rect, Side};
        use crate::motion;
        use std::time::{Duration, Instant};
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
        let at = |t0: Instant, ms: u64| motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
        for on in [true, false] {
            motion::blur::set_enabled(on);
            let t0 = Instant::now() + Duration::from_secs(if on { 0 } else { 10 });
            at(t0, 0);
            let rows = vec![
                MenuEntry::Item(MenuItem::new("first", Lead::None, "First")),
                MenuEntry::Item(MenuItem::new("model", Lead::None, "Model").submenu(|_, _| div().w(u(600.)).h(u(200.)).into_any_element())),
            ];
            let m = cx.update(|w, cx| open_menu("sub-motion", Rect::new(100., 40., 200., 28.), Placement::new(Side::Bottom, Align::Start).gap(4.), 200., rows, None, None, w, cx));
            m.update(cx, |m, _| m.sub_size = (600., 200.));
            frame(cx);
            frame(cx);
            at(t0, 400);
            frame(cx);
            let row = cx.debug_bounds("sub-motion-model").expect("the row is drawn");
            m.update(cx, |m, _| m.hover(1));
            frame(cx);
            at(t0, 420);
            frame(cx);
            let b = cx.debug_bounds("submenu").expect("the submenu draws");
            assert!(f32::from(b.size.width) < 600.0 * 0.97 && f32::from(b.size.width) > 600.0 * 0.88, "early on it is clearly smaller than its place: {b:?}");
            assert!(f32::from(b.left() - row.right()) > 0.0 && f32::from(b.left() - row.right()) < 16.0, "it grows from the row's edge: {b:?} by {row:?}");
            let trail = cx.debug_bounds("submenu-blur");
            if on {
                let trail = trail.expect("while it grows, its sweep is drawn");
                assert!(trail.size.width < b.size.width - gpui::px(1.) && trail.left() >= b.left() - gpui::px(0.5), "the earliest sample sits inside the panel: {trail:?} in {b:?}");
            } else {
                assert!(trail.is_none(), "blur off: the plain box");
            }
            at(t0, 800);
            frame(cx);
            let rest = cx.debug_bounds("submenu").expect("the submenu draws");
            assert!(cx.debug_bounds("submenu-blur").is_none(), "at rest: no sweep");
            assert!((f32::from(rest.size.width) - 600.0).abs() < 1.0, "at rest it is its own size: {rest:?}");
            m.update(cx, |m, _| m.hover(0));
            frame(cx);
            at(t0, 800 + 40);
            frame(cx);
            assert!(cx.debug_bounds("submenu").is_none(), "closed: no live panel");
            let g = cx.debug_bounds("submenu-ghost").expect("the closing submenu draws");
            assert!(f32::from(g.size.width) < 599.0 && f32::from(g.size.width) > 600.0 * 0.9 - 0.5, "closing, it shrinks toward its row: {g:?}");
            assert!((f32::from(g.left() - rest.left())).abs() < 1.0, "held at the row's edge: {g:?} vs {rest:?}");
            at(t0, 800 + 200);
            frame(cx);
            frame(cx);
            assert!(cx.debug_bounds("submenu-ghost").is_none(), "gone once it has faded");
            cx.update(|w, cx| super::super::close(w, cx));
            at(t0, 2000);
            frame(cx);
            frame(cx);
        }
        motion::blur::set_enabled(true);
        motion::set_virtual_now(None);
    }

    /// UI-RULES 5 (PR 1285, findings 1 and 2): a submenu draws as its own layer, not inside the
    /// scrolling menu's clip — a menu taller than the window scrolls and its submenu still shows
    /// whole beside it.
    #[gpui::test]
    fn a_submenu_is_not_clipped_by_a_scrolling_parent_menu(cx: &mut gpui::TestAppContext) {
        use super::super::{open_menu, Align, Placement, Rect, Side};
        cx.update(crate::theme::init);
        // A hitbox probe inside the submenu tells whether the parent's content mask cut it.
        let hit = Rc::new(std::cell::RefCell::new(None::<gpui::Hitbox>));
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(800.), gpui::px(300.)));
        let mut rows: Vec<MenuEntry> =
            (0..30).map(|i| MenuEntry::Item(MenuItem::new(format!("r{i}"), Lead::None, format!("Row {i}")))).collect();
        let probe = {
            let hit = hit.clone();
            move |_: &mut Window, _: &mut gpui::App| {
                let hit = hit.clone();
                div()
                    .relative()
                    .w(u(400.))
                    .h(u(240.))
                    .child(
                        gpui::canvas(
                            move |b, w, _| *hit.borrow_mut() = Some(w.insert_hitbox(b, gpui::HitboxBehavior::Normal)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .into_any_element()
            }
        };
        rows.push(MenuEntry::Item(MenuItem::new("more", Lead::None, "More").submenu(probe)));
        cx.update(|w, cx| {
            let m = open_menu("sub-clip", Rect::new(100., 40., 200., 28.), Placement::new(Side::Bottom, Align::Start).gap(4.), 200., rows, None, None, w, cx);
            m.update(cx, |m, _| {
                m.sub_size = (400., 240.);
                m.sub_open = Some(30);
            });
        });
        frame(cx);
        frame(cx);
        frame(cx);
        let hb = hit.borrow().clone().expect("the submenu is drawn");
        assert!(!cx.update(|w, _| hb.is_covered(w)), "a submenu draws whole beside a scrolling menu, never inside its clip");
    }
}
