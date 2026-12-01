//! Drag and move, M2 (owner, Nov 20 2026: "everything in general should also be draggable, moveable ... move it the
//! way we want to"): panes beside the chat (a Pilot's Details, a side thread, a Page) resize from their left edges.
//! The edge is the kit's, so it shows a line when pointed at or held. Several panes stand open at once, newest on the
//! right (docs/plans/panes-plan.md); each keeps at least 300, the chat keeps 360, and the oldest gives way first. A
//! dragged edge follows the pointer and locks onto the coding divider's shares (33, 40, 50, 66 and 75% of the page);
//! a double-click puts the pane back. Each kind keeps its own width for the session.

use std::cell::Cell;

use gpui::{
    div, AnyElement, App, Div, Global, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix, resize_edge, EDGE_HIT};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{hair, sp_4, sp_8, HEADER_H};
use nova_kit::{u, ActiveTheme};

/// The narrowest a side pane gets.
pub const SIDE_MIN: f32 = 300.0;
/// The narrowest the chat gets beside its panes.
pub const CHAT_MIN: f32 = 360.0;
/// The X and the other buttons in a pane's head.
pub const HEAD_BUTTON: f32 = 26.0;

/// A pane sliding in or out on [`ease::DRAWER`](nova_kit::motion::ease::DRAWER) (it appeared and vanished in one frame
/// before round 2): its drawn share of `w`, and what it showed, so a pane that closed can still be drawn as it leaves.
pub struct Move {
    pub side: Side,
    pub k: nova_kit::motion::Tween,
    pub w: f32,
    pub kept: Kept,
}

/// What a leaving pane showed (the view drops it as the pane closes).
#[derive(Clone)]
pub enum Kept {
    Flag,
    Thread(super::thread_panel::Panel),
    Page(super::page_panel::PagePanel),
    Board(super::board_pane::Board),
}

/// Moves `moves` on to the panes open now (`open`, with their widths): a new pane slides in, a closed one slides out,
/// one closed and opened again turns back from where it is. `first`: the view's first panes, already in place.
pub fn plan(moves: &mut Vec<Move>, open: &[(Side, f32, Kept)], first: bool, reduce: bool) {
    use nova_kit::motion::{dur, ease, Tween};
    let go = |k: &mut Tween, to: f32| k.to(to, dur(ease::DRAWER.dur, reduce), ease::DRAWER.curve);
    for (side, w, kept) in open {
        match moves.iter_mut().find(|m| m.side == *side) {
            Some(m) => {
                if m.k.target() < 1.0 {
                    go(&mut m.k, 1.0);
                }
                (m.w, m.kept) = (*w, kept.clone());
            }
            None => {
                // A first pane is already in place: a tween from 1 to 1 would count it as moving for a slide's length,
                // drawn in the slide's samples, and a press there lost its click when the samples went.
                let mut k = Tween::new(if first { 1.0 } else { 0.0 });
                if !first {
                    go(&mut k, 1.0);
                }
                moves.push(Move { side: *side, k, w: *w, kept: kept.clone() });
            }
        }
    }
    for m in moves.iter_mut() {
        if m.k.target() > 0.0 && !open.iter().any(|o| o.0 == m.side) {
            go(&mut m.k, 0.0);
        }
    }
    moves.retain(|m| m.k.target() > 0.0 || m.k.active());
}

/// A pane column `w` wide, drawn at share `k` of its width: it slides with its left edge, its content laid out at its
/// full width so nothing reflows as it moves. With motion blur on, `samples` holds the column drawn at each sub-frame
/// share (`blur::layers` order and alphas).
pub fn slide(w: f32, k: f32, samples: Vec<(f32, f32, AnyElement)>) -> AnyElement {
    let mut slot = div().relative().flex_none().w(u(w * k)).h_full();
    for (i, (c, a, col)) in samples.into_iter().enumerate() {
        let at = div().id(("side-sample", i)).absolute().top_0().h_full().w(u(w)).left(u(w * k - c));
        slot = slot.child(if a < 1.0 { at.opacity(a).child(col) } else { at.child(col) });
    }
    slot.into_any_element()
}

/// A pane's two parts: its head (what it is, its own buttons, its X) and its body.
pub struct Pane {
    pub head: AnyElement,
    pub body: AnyElement,
}

/// Which pane is beside the chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Details,
    Thread,
    /// The channel's sub-coding threads, opened from the header count.
    Sessions,
    /// A Page beside a DM or a group chat (`page_panel`).
    Page,
    /// The ticket board beside a channel or a Pilot's DM (`board_pane`, docs/sidebar-clean-plan.md slice 2).
    Board,
}

impl Side {
    /// Its name in selectors (`side-page`, `side-head-page`).
    pub fn name(self) -> &'static str {
        match self {
            Side::Details => "details",
            Side::Thread => "thread",
            Side::Sessions => "sessions",
            Side::Page => "page",
            Side::Board => "board",
        }
    }
    /// Its width before it is dragged.
    pub fn rest(self) -> f32 {
        match self {
            Side::Details => super::details::PANE_W,
            Side::Thread => super::thread_panel::PANEL_W,
            Side::Sessions => super::sessions::PANEL_W,
            Side::Page => super::page_panel::PANEL_W,
            Side::Board => super::board_pane::PANE_W,
        }
    }
}

/// How far a native web view stands off a divider's hairline: the half of the grab strip on its side, so a press on
/// the strip reaches the app, never the page (owner's walk, Nov 28, 34).
pub const WEB_CLEAR: f32 = EDGE_HIT / 2.0;

/// The widths the person dragged to (`None`: at rest).
#[derive(Default, Clone, Copy)]
pub struct SideWidths {
    pub details: Option<f32>,
    pub thread: Option<f32>,
    pub sessions: Option<f32>,
    pub page: Option<f32>,
    pub board: Option<f32>,
}
impl Global for SideWidths {}

impl SideWidths {
    fn get(&self, side: Side) -> Option<f32> {
        match side {
            Side::Details => self.details,
            Side::Thread => self.thread,
            Side::Sessions => self.sessions,
            Side::Page => self.page,
            Side::Board => self.board,
        }
    }
    fn set(&mut self, side: Side, w: Option<f32>) {
        match side {
            Side::Details => self.details = w,
            Side::Thread => self.thread = w,
            Side::Sessions => self.sessions = w,
            Side::Page => self.page = w,
            Side::Board => self.board = w,
        }
    }
}

thread_local! {
    /// A pane is being drawn mid-slide ([`sliding`]).
    static SLIDING: Cell<bool> = const { Cell::new(false) };
}

/// Draws a pane with `on` saying whether it is mid-slide: a native view (a page's web view) waits for it to settle,
/// since it neither slides nor clips with the column, and making one stalls the frame the slide starts on.
pub fn drawing_slide<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let was = SLIDING.with(|s| s.replace(on));
    let out = f();
    SLIDING.with(|s| s.set(was));
    out
}

/// Whether the pane drawn now is mid-slide.
pub fn sliding() -> bool {
    SLIDING.with(Cell::get)
}

thread_local! {
    /// The drag under way: which pane, where the pointer went down, its width then, the panes to its right (their
    /// width together) and the room the others leave it.
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
struct Drag {
    side: Side,
    from: f32,
    w0: f32,
    right_of: f32,
    most: f32,
}

/// A width kept between [`SIDE_MIN`] and what leaves the chat [`CHAT_MIN`] on a page `page_w` wide (or the least, on
/// a page too narrow for both).
pub fn clamp(w: f32, page_w: f32) -> f32 {
    w.min(page_w - CHAT_MIN).max(SIDE_MIN)
}

/// The widths of panes that want `wants` (oldest first) on a page `page_w` wide, and how many of the oldest do not
/// fit at all: each keeps [`SIDE_MIN`], the chat keeps [`CHAT_MIN`], the newest always stays, and when they are too
/// wide together the oldest gives way first.
pub fn fit(wants: &[f32], page_w: f32) -> (usize, Vec<f32>) {
    let room = page_w - CHAT_MIN;
    let n = wants.len();
    let mut drop = 0;
    while drop + 1 < n && (n - drop) as f32 * SIDE_MIN > room {
        drop += 1;
    }
    let mut ws: Vec<f32> = wants[drop..].iter().map(|w| w.max(SIDE_MIN)).collect();
    let mut over = ws.iter().sum::<f32>() - room;
    for w in ws.iter_mut() {
        if over <= 0.0 {
            break;
        }
        let give = over.min(*w - SIDE_MIN);
        *w -= give;
        over -= give;
    }
    // Chats r3 (720): where even the newest at its least leaves the chat short of its own, the chat showed as a sliver
    // beside it. The newest covers the page instead (BRAND "Side pane": under the width the pane covers the chat).
    if page_w - ws.iter().sum::<f32>() < CHAT_MIN - 0.5 && n > 0 {
        return (n - 1, vec![page_w]);
    }
    (drop, ws)
}

/// The window's width in CSS px, as the root view lays it out: an offscreen shot draws a canvas narrower than its
/// window (the 720 and 1100 passes) or wider (the PC's 1404 canvas through a 702 window, ui-r4 #8), and the root
/// tells the overlay layer that canvas's size each frame. The viewport only until the root has said.
pub fn window_w(window: &Window) -> f32 {
    match nova_kit::overlays::root_size().0 {
        w if w > 0.0 => w,
        _ => f32::from(window.viewport_size().width) / nova_kit::zoom(),
    }
}

/// The page beside the sidebar, in points.
pub fn page_w(window: &Window) -> f32 {
    let shut = nova_kit::units::sidebar_shut();
    window_w(window)
        - if shut {
            0.0
        } else {
            nova_kit::units::sidebar_w() + 1.0
        }
}

/// The width the person wants for `side` (dragged, else at rest).
pub fn stored(side: Side, cx: &App) -> f32 {
    cx.try_global::<SideWidths>()
        .and_then(|w| w.get(side))
        .unwrap_or(side.rest())
}

/// The widths of the panes `sides` (oldest first) in this window, and how many of the oldest do not fit.
pub fn widths(sides: &[Side], window: &Window, cx: &App) -> (usize, Vec<f32>) {
    let wants: Vec<(f32, bool)> = sides
        .iter()
        .map(|s| (stored(*s, cx), cx.try_global::<SideWidths>().and_then(|w| w.get(*s)).is_none()))
        .collect();
    let page = page_w(window);
    fit(&room_at_rest(&wants, page), page)
}

/// The room a chat beside its panes keeps when they are at rest: a chat box at least 640 wide inside the beside
/// gutters (owner, Nov 28, shot 50: "the chat box is very small").
pub const CHAT_ROOM: f32 = 640.0 + 2.0 * super::view::BESIDE_GUTTER;

/// The widths panes at rest (`(want, at rest)`, oldest first) take on a page `page_w` wide: each gives way, down to
/// [`SIDE_MIN`] and the oldest first, so the chat keeps [`CHAT_ROOM`]; a pane the person dragged keeps what they chose.
pub fn room_at_rest(wants: &[(f32, bool)], page_w: f32) -> Vec<f32> {
    let mut over = wants.iter().map(|(w, _)| w).sum::<f32>() - (page_w - CHAT_ROOM);
    wants
        .iter()
        .map(|&(w, rest)| {
            let give = if rest { over.min(w - SIDE_MIN).max(0.0) } else { 0.0 };
            over -= give;
            w - give
        })
        .collect()
}

/// Where a drag puts pane `side`: under the pointer, locked onto a share of the page when its edge is within the
/// coding divider's pull of one, and kept between [`SIDE_MIN`] and `most`.
pub fn dragged(w: f32, right_of: f32, most: f32, page_w: f32) -> f32 {
    let edge = (page_w - right_of - w) / page_w;
    let locked = crate::pages::surfaces::pull(edge, page_w);
    let w = page_w - right_of - locked * page_w;
    w.min(most).max(SIDE_MIN)
}

/// Pane `side`'s left edge, to lay over it: a press starts a drag, a double-click puts the width back. `right_of` is
/// the width of the panes to its right, `others` that of every other pane.
pub fn edge(side: Side, right_of: f32, others: f32, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let held = DRAG.with(|d| d.get()).is_some_and(|d| d.side == side);
    // Each pane's edge keeps its own hover; Details' keeps the first name.
    let id = match side {
        Side::Details => "side-edge",
        Side::Thread => "side-edge-thread",
        Side::Sessions => "side-edge-sessions",
        Side::Page => "side-edge-page",
        Side::Board => "side-edge-board",
    };
    resize_edge(id, held, window, cx)
        .absolute()
        .top_0()
        .bottom_0()
        .left(u(-EDGE_HIT / 2.0))
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            if ev.click_count >= 2 {
                DRAG.with(|d| d.set(None));
                cx.default_global::<SideWidths>().set(side, None);
            } else {
                let from = f32::from(ev.position.x) / nova_kit::zoom();
                let page = page_w(window);
                let (_, ws) = fit(&[stored(side, cx)], page - others);
                let most = (page - CHAT_MIN - others).max(SIDE_MIN);
                DRAG.with(|d| d.set(Some(Drag { side, from, w0: ws[0].min(most), right_of, most })));
            }
            cx.stop_propagation();
            window.refresh();
        })
}

/// A pane's head: its glyph and title, its own buttons, then its X. `close` is the X's selector.
#[allow(clippy::too_many_arguments)]
pub fn head(
    glyph: &'static str,
    title: SharedString,
    sub: Option<SharedString>,
    buttons: Vec<AnyElement>,
    close: &'static str,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let x = head_button(close, "x", "Close", on_close, window, cx);
    div()
        .flex_none()
        .h(u(HEADER_H))
        .w_full()
        .px(u(sp_8))
        .flex()
        .items_center()
        .gap(u(sp_4))
        .child(icon(glyph, 14., t.text2))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(u(sp_4))
                .child(label(title, Role::SECTION, t.text1).flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis())
                .children(sub.map(|s| {
                    label(s, Role::CAPTION, t.text3)
                        .min_w_0()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .overflow_hidden()
                })),
        )
        .children(buttons)
        .child(x)
        .into_any_element()
}

/// A pane's head around a written title (a sub-thread's): its mark, the whole title (it ends in a clean ellipsis only
/// when the pane is too narrow, with the full words on hover), one small state mark right after it, then the quiet
/// buttons and the X. Nothing else is written in the row (Max, Nov 26: "just a lot to read").
#[allow(clippy::too_many_arguments)]
pub fn titled_head(
    id: &'static str,
    lead: AnyElement,
    title: SharedString,
    state: Option<AnyElement>,
    buttons: Vec<AnyElement>,
    close: &'static str,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let x = head_button(close, "x", "Close", on_close, window, cx);
    div()
        .debug_selector(move || id.into())
        .flex_none()
        .h(u(HEADER_H))
        .w_full()
        .px(u(sp_8))
        .flex()
        .items_center()
        .gap(u(sp_4))
        .child(div().flex_none().debug_selector(move || format!("{id}-mark")).child(lead))
        .child(
            div()
                .id(gpui::ElementId::Name(format!("{id}-title").into()))
                .debug_selector(move || format!("{id}-title"))
                .min_w_0()
                .tooltip(nova_kit::overlays::Tooltip::text(title.clone()))
                .child(label(title, Role::SECTION, t.text1).min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis()),
        )
        .children(state)
        .child(div().flex_1().min_w_0())
        .children(buttons)
        .child(x)
        .into_any_element()
}

/// A square button in a pane's head: `glyph`, the tooltip `tip`, and what a press does.
pub fn head_button(
    id: &'static str,
    glyph: &'static str,
    tip: &'static str,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let t = cx.theme().clone();
    let gid = gpui::ElementId::Name(id.into());
    let hs = hover_state(gid.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    div()
        .id(gid)
        .debug_selector(move || id.into())
        .relative()
        .size(u(HEAD_BUTTON))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(nova_kit::units::radius::BUTTON))
        .bg(mix(gpui::transparent_black(), t.hover, h))
        .cursor_pointer()
        .occlude()
        .tooltip(nova_kit::overlays::Tooltip::text(tip))
        .on_hover(fade_listener(hs))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_click(window, cx)
        })
        .child(icon(glyph, 14., mix(t.text3, t.text1, h)))
}

/// Pane `side`'s column, `w` wide: its hairline on the left, its head, its body, and its edge. `lift` puts the head
/// in the top bar's row (a DM, a group chat, a channel on its own page), the hairline running up through it, so the
/// pane's title and X sit beside the room's pill.
#[allow(clippy::too_many_arguments)]
pub fn column(side: Side, pane: Pane, w: f32, lift: bool, right_of: f32, others: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let name = side.name();
    let col = div()
        .id(gpui::ElementId::Name(format!("side-{name}").into()))
        .debug_selector(move || format!("side-{name}"))
        .relative()
        .flex_none()
        .w(u(w))
        .h_full()
        .flex()
        .flex_col()
        .border_l(hair(0.5))
        .border_color(t.hairline)
        .bg(t.bg);
    let col = if lift {
        col.child(
            div()
                .absolute()
                .top(u(-HEADER_H))
                .left_0()
                .right_0()
                .h(u(HEADER_H))
                .debug_selector(move || format!("side-head-{name}"))
                // Owner's walk, Nov 28, 40: nothing of the bar shows through the head.
                .bg(t.bg)
                .occlude()
                .child(pane.head),
        )
        .child(div().absolute().top(u(-HEADER_H)).left(u(-0.5)).w(hair(0.5)).h(u(HEADER_H)).bg(t.hairline))
    } else {
        col.child(pane.head)
    };
    col.child(div().flex_1().min_h_0().relative().child(pane.body))
        .child(edge(side, right_of, others, window, cx))
        .into_any_element()
}

/// The row holding the chat and its panes: while a drag is held it follows the pointer anywhere in the window (the
/// pane grows as the pointer moves left, over the sidebar too) and ends on release. The listeners are the window's,
/// set at paint while a drag is held, so leaving the row does not drop the drag.
pub fn track(row: Div) -> Div {
    row.child(
        gpui::canvas(
            |_, _, _| (),
            |_, _, window, _| {
                if DRAG.with(|d| d.get()).is_none() {
                    return;
                }
                window.on_mouse_event(|ev: &gpui::MouseMoveEvent, phase, window, cx| {
                    if phase != gpui::DispatchPhase::Bubble {
                        return;
                    }
                    let Some(d) = DRAG.with(|d| d.get()) else {
                        return;
                    };
                    if ev.pressed_button != Some(MouseButton::Left) {
                        DRAG.with(|d| d.set(None));
                        window.refresh();
                        return;
                    }
                    let raw = d.w0 + d.from - f32::from(ev.position.x) / nova_kit::zoom();
                    let w = dragged(raw, d.right_of, d.most, page_w(window));
                    cx.default_global::<SideWidths>().set(d.side, Some(w));
                    window.refresh();
                });
                window.on_mouse_event(|ev: &gpui::MouseUpEvent, phase, window, _| {
                    if phase == gpui::DispatchPhase::Bubble
                        && ev.button == MouseButton::Left
                        && DRAG.with(|d| d.take()).is_some()
                    {
                        window.refresh();
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_0(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_side_pane_keeps_300_and_leaves_the_chat_360() {
        assert_eq!(
            (Side::Details.rest(), Side::Thread.rest(), Side::Page.rest()),
            (
                super::super::details::PANE_W,
                super::super::thread_panel::PANEL_W,
                super::super::page_panel::PANEL_W
            )
        );
        assert_eq!(clamp(380.0, 1200.0), 380.0);
        assert_eq!(clamp(100.0, 1200.0), SIDE_MIN, "the least");
        assert_eq!(clamp(1000.0, 1200.0), 1200.0 - CHAT_MIN, "the chat keeps its least");
        assert_eq!(clamp(500.0, 500.0), SIDE_MIN, "a page too narrow for both keeps the least");
    }

    /// Panes-plan slice 2: several panes fit together, the oldest giving way first, and the newest always stays.
    #[test]
    fn several_panes_fit_the_oldest_giving_way_first() {
        assert_eq!(fit(&[380.0, 560.0], 1400.0), (0, vec![380.0, 560.0]), "room for both");
        // 1200 leaves 840 beside the chat: 100 too many, taken from the oldest.
        assert_eq!(fit(&[380.0, 560.0], 1200.0), (0, vec![300.0, 540.0]));
        // 900 leaves 540: one pane at its least is all that fits, so the oldest closes.
        assert_eq!(fit(&[380.0, 560.0], 900.0), (1, vec![540.0]));
        assert_eq!(fit(&[380.0, 420.0, 560.0], 1400.0), (0, vec![300.0, 300.0, 440.0]), "three at 1400: the oldest two give first");
        assert_eq!(fit(&[380.0, 420.0, 560.0], 1200.0), (1, vec![300.0, 540.0]), "three need 900 beside the chat");
        // Contract change (Chats r3, 720): a page too narrow for the chat beside the newest at its least is all pane.
        assert_eq!(fit(&[560.0], 500.0), (0, vec![500.0]), "the newest covers the page");
        assert_eq!(fit(&[380.0, 560.0], 600.0), (1, vec![600.0]), "and the older ones give way");
        assert_eq!(fit(&[], 1400.0), (0, vec![]));
    }

    /// Walk r4 C (shot 50): a pane at rest gives way so the chat keeps room for a 640 box, never under its least; a
    /// dragged pane keeps its width; a wide page changes nothing.
    #[test]
    fn a_pane_at_rest_gives_the_chat_room_for_its_box() {
        assert_eq!(CHAT_ROOM, 688.0);
        assert_eq!(room_at_rest(&[(560.0, true)], 1159.0), vec![471.0], "a page at 1440: the chat keeps 688");
        assert_eq!(room_at_rest(&[(380.0, true)], 1123.0), vec![380.0], "Details at 1404 fits as it is");
        assert_eq!(room_at_rest(&[(560.0, false)], 1159.0), vec![560.0], "dragged: the person's width");
        assert_eq!(room_at_rest(&[(560.0, true)], 800.0), vec![SIDE_MIN], "never under the least");
        assert_eq!(room_at_rest(&[(380.0, true), (560.0, true)], 1400.0), vec![300.0, 412.0], "two at rest: the oldest gives first");
    }

    /// Panes-plan slice 3: a dragged edge locks onto the page's shares within 12 px and keeps its bounds.
    #[test]
    fn a_dragged_edge_locks_onto_the_shares() {
        let page = 1000.0;
        // The edge at 488 of 1000 is 12 from 50%: it locks, so the pane is 500.
        assert_eq!(dragged(512.0, 0.0, 640.0, page), 500.0);
        // 470 is 30 away: it follows the pointer.
        assert_eq!(dragged(530.0, 0.0, 640.0, page), 530.0);
        // With a 300 pane to its right, the edge locks at 40% (400), so the pane is 300.
        assert_eq!(dragged(295.0, 300.0, 340.0, page), 300.0);
        assert_eq!(dragged(900.0, 0.0, 640.0, page), 640.0, "never more than the room");
        assert_eq!(dragged(10.0, 0.0, 640.0, page), SIDE_MIN, "never less than the least");
    }

    fn frames(vcx: &mut gpui::VisualTestContext) {
        for _ in 0..3 {
            vcx.run_until_parked();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        }
        vcx.run_until_parked();
    }

    /// Owner, Nov 28 (shot 50: "the chat box is very small", 668 wide beside a pane): beside a page at rest on a
    /// laptop's window the chat keeps room for a box at least 640 wide; the page gives way, down to its least.
    #[gpui::test]
    fn beside_a_page_at_rest_the_chat_box_keeps_640(cx: &mut gpui::TestAppContext) {
        use gpui::{px, size};
        cx.update(nova_kit::theme::init);
        crate::chat::stage(crate::chat::Moment::PagePanel221);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
        for w in [1440.0, 1512.0] {
            vcx.simulate_resize(size(px(w), px(900.)));
            frames(vcx);
            frames(vcx);
            let page = vcx.debug_bounds("side-page").expect("the page beside the chat");
            let boxed = vcx.debug_bounds("composer-dm:Lead-box").expect("the chat box");
            assert!(f32::from(boxed.size.width) >= 640.0, "{w}: the box is {boxed:?} beside a page {page:?}");
            assert!(f32::from(page.size.width) >= SIDE_MIN, "{w}: the page keeps its least");
        }
    }

    /// Details resizes from its left edge: the line shows when pointed at, the pane follows the pointer, keeps 300 and
    /// leaves the chat 360, and a double-click puts it back to 380.
    #[gpui::test]
    fn the_details_pane_resizes_from_its_left_edge(cx: &mut gpui::TestAppContext) {
        use gpui::{point, px, size, Modifiers, MouseButton, MouseDownEvent};
        cx.update(nova_kit::theme::init);
        crate::chat::stage(crate::chat::Moment::Details107d);
        let (_nova, vcx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Dm("Lead".into()),
                nova_shell::Chrome::Mac,
            )
        });
        vcx.simulate_resize(size(px(1400.), px(900.)));
        frames(vcx);
        let view = vcx.update(|_, cx| crate::chat::thread("dm:Lead", cx));
        vcx.update(|_, cx| {
            view.update(cx, |v, cx| {
                if !v.details_open {
                    v.toggle_details(cx)
                }
            })
        });
        frames(vcx);
        let pane_w = |vcx: &mut gpui::VisualTestContext| {
            f32::from(
                vcx.debug_bounds("side-details")
                    .expect("Details is open")
                    .size
                    .width,
            )
        };
        assert_eq!(pane_w(vcx), super::super::details::PANE_W, "at rest");
        let edge = vcx.debug_bounds("side-edge").expect("its left edge");
        let pane = vcx.debug_bounds("side-details").unwrap();
        assert!(
            (f32::from(edge.center().x) - f32::from(pane.left())).abs() <= 1.0,
            "on the pane's hairline: {edge:?} {pane:?}"
        );
        let y = px(400.);
        let x0 = edge.center().x;
        assert!(
            vcx.debug_bounds("side-edge-line").is_none(),
            "at rest: no line"
        );
        vcx.simulate_mouse_move(point(x0, y), None, Modifiers::none());
        frames(vcx);
        assert!(
            vcx.debug_bounds("side-edge-line").is_some(),
            "pointed at: the line"
        );
        vcx.simulate_mouse_down(point(x0, y), MouseButton::Left, Modifiers::none());
        vcx.simulate_mouse_move(
            point(x0 - px(100.), y),
            Some(MouseButton::Left),
            Modifiers::none(),
        );
        frames(vcx);
        assert!(
            (pane_w(vcx) - 480.0).abs() <= 0.5,
            "100 left, 100 wider: {}",
            pane_w(vcx)
        );
        let page = 1400.0 - (nova_kit::units::sidebar_w() + 1.0);
        vcx.simulate_mouse_move(point(px(2.), y), Some(MouseButton::Left), Modifiers::none());
        frames(vcx);
        assert!(
            (pane_w(vcx) - (page - CHAT_MIN)).abs() <= 0.5,
            "the chat keeps its least: {} of {page}",
            pane_w(vcx)
        );
        vcx.simulate_mouse_move(
            point(px(1398.), y),
            Some(MouseButton::Left),
            Modifiers::none(),
        );
        frames(vcx);
        assert_eq!(pane_w(vcx), SIDE_MIN, "at least 300");
        vcx.simulate_mouse_move(
            point(x0 - px(60.), y),
            Some(MouseButton::Left),
            Modifiers::none(),
        );
        vcx.simulate_mouse_up(point(x0 - px(60.), y), MouseButton::Left, Modifiers::none());
        frames(vcx);
        assert!(
            (pane_w(vcx) - 440.0).abs() <= 0.5,
            "let go at 440: {}",
            pane_w(vcx)
        );
        vcx.simulate_mouse_move(point(px(200.), y), None, Modifiers::none());
        frames(vcx);
        assert!(
            (pane_w(vcx) - 440.0).abs() <= 0.5,
            "a move after letting go moves nothing: {}",
            pane_w(vcx)
        );
        let edge = vcx.debug_bounds("side-edge").unwrap();
        let at = point(edge.center().x, y);
        vcx.simulate_mouse_move(at, None, Modifiers::none());
        vcx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 2,
            first_mouse: false,
        });
        vcx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        frames(vcx);
        assert_eq!(
            pane_w(vcx),
            super::super::details::PANE_W,
            "a double-click puts it back"
        );
    }
}
