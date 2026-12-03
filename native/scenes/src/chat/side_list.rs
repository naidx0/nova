//! The side panel at a thread's right: what the thread has beside its words (Context, Changes, Outputs and the files
//! the run made) as plain rows on the page's ground, the name in second text and a small glyph at the row's end. A
//! pointer over it or the keyboard in it lifts the same rows into one floating card (the kit's popover surface: corners
//! 12, a hairline, the raised fill and the one soft shadow), lights the row under the pointer and adds a quiet "More"
//! row last, which opens what the panel can add. Moving away settles it back. Nothing moves while it lifts or settles:
//! the rows keep their places and the card's padding is there at rest too, so the thread beside it never shifts. The
//! lift fades on the menu's tokens and lands at once under reduced motion.
//!
//! One treatment for every thread that has a side panel: a coding thread on its page, a coding sub-thread opened beside
//! a chat, and a Pilot's chat. Short of room beside the thread (a narrow window, a panel beside a chat) the rows wait
//! behind one panel glyph at the edge, which lifts the same card.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::focus::{is_activation, KeyRing};
use nova_kit::controls::{hover_mix, mix};
use nova_kit::motion::Tween;
use nova_kit::overlays::{AnchorSlot, KitTooltip};
use nova_kit::typeface::figures;
use nova_kit::units::radius;
use nova_kit::{icon, label, u, ActiveTheme, Role, Theme};

use super::data::Item;
use super::view::ThreadView;

/// The list's width: the run card's, so it stands where the card stood and the thread keeps the same room.
pub const LIST_W: f32 = super::obs::CARD_W;
/// The card's inset round its rows (the kit's menu padding); kept at rest too, so a row never moves as it lifts.
pub const PAD: f32 = nova_kit::overlays::menu::PAD;
/// A row: the kit's menu row (BRAND: rows 32 with corners 6, labels 14).
pub const ROW_H: f32 = nova_kit::controls::menu::ROW_H;
const ROW_R: f32 = nova_kit::controls::menu::ROW_RADIUS;
const ROW_X: f32 = nova_kit::controls::menu::GLYPH_X;
pub const GLYPH: f32 = 16.;
/// The most files the run made that the list names; the newest first.
pub const FILES: usize = 4;
/// The glyph that stands for the list where there is no room for its rows, and the header's toggle.
pub const GLYPH_PANEL: &str = "panel-right";

/// What a row does when pressed.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// The thread's context and run details: the run card over the chat, or a Pilot's Details.
    Context,
    /// The Changes panel beside the chat.
    Changes,
    /// The Files panel on what the thread made.
    Outputs,
    /// A file the run made, by its chip's open key.
    File(SharedString),
}

/// One row: its handle, its words, the glyph at its end and that glyph's ink (a PDF's is red), and a figure before the
/// glyph (Context's share).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: SharedString,
    pub words: SharedString,
    pub glyph: &'static str,
    pub red: bool,
    pub figure: Option<SharedString>,
    pub meter: Option<Meter>,
    pub act: Act,
}

/// A meter at a row's end, in place of its glyph: a thin bar and its share.
#[derive(Clone, Debug, PartialEq)]
pub enum Meter {
    /// How full the thread's context is, the bar marked where its CLI compacts.
    Context(super::obs::Fill),
    /// One of the plan's windows, the bar marked where its clock stands.
    Usage(crate::pages::home::limits::LimitWindow),
}

/// The files the run made, newest first, each once, at most [`FILES`].
pub fn made(items: &[Item]) -> Vec<super::data::DocChip> {
    let mut out: Vec<super::data::DocChip> = Vec::new();
    for i in items.iter().rev() {
        if let Item::Message { products, .. } = i {
            for p in products.iter().rev() {
                if out.len() < FILES && !out.iter().any(|o| o.open == p.open) {
                    out.push(p.clone());
                }
            }
        }
    }
    out
}

/// The rows of a thread's list: a coding thread has Context, Changes and Outputs; a Pilot's chat has Context once a
/// run said how full it is; then the files the run made.
pub fn entries(v: &ThreadView, cx: &App) -> Vec<Entry> {
    let fill = v.fill(cx);
    let coding = super::obs::coding_room(v);
    let mut out = Vec::new();
    if coding || fill.is_some() {
        out.push(Entry { key: "context".into(), words: "Context".into(), glyph: "gauge", red: false, figure: fill.map(|f| f.figure().into()), meter: None, act: Act::Context });
    }
    if coding {
        out.push(Entry { key: "changes".into(), words: "Changes".into(), glyph: "diff", red: false, figure: None, meter: None, act: Act::Changes });
        out.push(Entry { key: "outputs".into(), words: "Outputs".into(), glyph: "layers", red: false, figure: None, meter: None, act: Act::Outputs });
    }
    for (i, c) in made(&v.model.items).into_iter().enumerate() {
        let red = c.kind.as_ref() == "PDF";
        out.push(Entry { key: format!("file-{i}").into(), words: c.name.clone(), glyph: c.glyph, red, figure: None, meter: None, act: Act::File(c.open.clone()) });
    }
    out
}

/// What a press on `act` does in thread `view`.
fn run(act: &Act, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    match act {
        Act::Context => {
            if super::obs::coding_room(view.read(cx)) {
                super::obs::peek(Some(view.read(cx).model.key.clone()));
                view.update(cx, |_, cx| cx.notify());
            } else {
                view.update(cx, |v, cx| {
                    if !v.details_open {
                        v.toggle_details(cx);
                    }
                });
            }
        }
        Act::Changes => super::obs::open_changes(view, window, cx),
        Act::Outputs => {
            use crate::pages::surfaces::panels::Panel;
            if !crate::pages::surfaces::frame::show_panel(Panel::Files, window, cx) {
                super::obs::open_changes(view, window, cx);
            }
        }
        Act::File(key) => super::items::open_link(super::items::Link::Chip(key), &view.downgrade(), window, cx),
    }
}

/// "More": what the panel can add. A coding thread's + menu of panels, hung from the row; a Pilot's chat has no panels
/// (BRAND 10: a conversation, never a code view), so its More opens Details.
fn more(view: &Entity<ThreadView>, slot: &AnchorSlot, window: &mut Window, cx: &mut App) {
    if super::obs::coding_room(view.read(cx)) {
        if let Some(anchor) = slot.rect(cx) {
            if crate::pages::surfaces::frame::panels_menu(anchor, window, cx) {
                return;
            }
        }
        super::obs::open_changes(view, window, cx);
        return;
    }
    view.update(cx, |v, cx| {
        if !v.details_open {
            v.toggle_details(cx);
        }
    });
}

thread_local! {
    /// Where More was drawn, for the + menu to hang from.
    static MORE_SLOT: AnchorSlot = AnchorSlot::new();
    /// How the last list was drawn ([`drawn`]).
    static DRAWN: std::cell::RefCell<(f32, Vec<SharedString>)> = const { std::cell::RefCell::new((0.0, Vec::new())) };
    /// A scene holds the list lifted (the hovered shot) on a row, or settled.
    static HELD: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    /// The last card's ground as drawn ([`ground`]).
    static GROUND: std::cell::Cell<(f32, f32, bool)> = const { std::cell::Cell::new((0.0, 0.0, false)) };
}

/// The tokens Context reveals under the pointer: "124k of 200k tokens".
pub fn tokens(f: super::obs::Fill) -> String {
    format!("{} tokens", f.totals())
}

/// How the last card's ground was drawn: its border's alpha, its fill's alpha, and whether its shadow stood.
pub fn ground() -> (f32, f32, bool) {
    GROUND.with(std::cell::Cell::get)
}

/// A scene: the list lifted, row `row` lit; `None` at rest.
pub fn hold(row: Option<usize>) {
    HELD.with(|h| h.set(row));
}

fn held() -> Option<usize> {
    HELD.with(std::cell::Cell::get)
}

/// The card's look at lift `k` (0 at rest, 1 lifted): the popover surface faded in from the page's ground. Its hairline
/// and padding are there at rest, clear, so nothing moves as it lifts.
fn surface(d: gpui::Stateful<gpui::Div>, k: f32, t: &Theme) -> gpui::Stateful<gpui::Div> {
    let shadows = t
        .shadow_popover()
        .into_iter()
        .map(|mut s| {
            s.color = s.color.opacity(s.color.a * k);
            s
        })
        .collect::<Vec<_>>();
    let (line, fill) = (t.border_popover.opacity(t.border_popover.a * k), mix(gpui::transparent_black(), t.raised, k));
    GROUND.with(|g| g.set((line.a, fill.a, k > 0.001)));
    d.rounded(u(radius::POPOVER))
        .border(nova_kit::units::hair(0.5))
        .border_color(line)
        .bg(fill)
        .when(k > 0.001, |d| d.shadow(shadows))
}

/// How the last list was drawn: its lift (0 at rest, 1 lifted) and the rows lit, More as "more".
pub fn drawn() -> (f32, Vec<SharedString>) {
    DRAWN.with(|d| d.borrow().clone())
}

/// The marker that starts a layer over the page, for the text-size sweep: what the lifted card holds paints over it.
fn marker(sel: String) -> gpui::Div {
    div().absolute().top_0().left_0().size_full().debug_selector(move || sel)
}

/// One row: its words on the left, its figure and glyph at its end; lit under the pointer or the keyboard while the
/// list is lifted. A tab stop, so the keyboard reaches it and lifts the list.
#[allow(clippy::too_many_arguments)]
fn row(e: &Entry, lift: f32, lit: bool, view: &Entity<ThreadView>, focused: &std::rc::Rc<std::cell::Cell<bool>>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let id: SharedString = format!("side-list-{}", e.key).into();
    let eid = ElementId::Name(id.clone());
    let ring = KeyRing::new(&eid, None, window, cx);
    if ring.shown() {
        focused.set(true);
    }
    let hs = nova_kit::controls::hover_state(ElementId::Name(format!("{id}-hover").into()), window, cx);
    let h = nova_kit::controls::highlight_mix(ElementId::Name(format!("{id}-lit").into()), lit || ring.shown(), hover_mix(&hs, window, cx), window, cx) * lift;
    let ink = mix(t.text2, t.text1, lift);
    let glyph_ink = if e.red { t.bad } else { mix(t.text3, t.text2, lift) };
    let (act, host, key_act, key_host) = (e.act.clone(), view.clone(), e.act.clone(), view.clone());
    let sel = id.to_string();
    if h > 0.5 {
        DRAWN.with(|d| d.borrow_mut().1.push(e.key.clone()));
    }
    let d = div()
        .id(eid)
        .debug_selector(move || sel)
        .h(u(ROW_H))
        .px(u(ROW_X))
        .flex()
        .items_center()
        .gap(u(nova_kit::units::sp_4))
        .rounded(u(ROW_R))
        .bg(mix(gpui::transparent_black(), t.hover_raised, h))
        .cursor_pointer()
        .on_hover(nova_kit::controls::row_fade_listener(hs))
        .on_click(move |_, w, cx| run(&act, &host, w, cx))
        .on_key_down(move |ev, w, cx| {
            if is_activation(ev) {
                cx.stop_propagation();
                run(&key_act, &key_host, w, cx);
            }
        })
        .child(div().flex_1().min_w_0().overflow_hidden().child(label(e.words.clone(), Role::BODY, ink).truncate()))
        .children(e.figure.clone().map(|f| figures(f, Role::META, t.text3).flex_none()))
        .child(div().flex_none().size(u(GLYPH)).flex().items_center().justify_center().child(icon(e.glyph, GLYPH, glyph_ink)));
    ring.on(d, ROW_R, nova_kit::units::hair(1.5), &t).into_any_element()
}

/// The quiet More row the lifted card ends on.
fn more_row(lift: f32, view: &Entity<ThreadView>, focused: &std::rc::Rc<std::cell::Cell<bool>>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let ring = KeyRing::new(&ElementId::Name("side-list-more".into()), None, window, cx);
    if ring.shown() {
        focused.set(true);
    }
    let hs = nova_kit::controls::hover_state(ElementId::Name("side-list-more-hover".into()), window, cx);
    let h = nova_kit::controls::highlight_mix(ElementId::Name("side-list-more-lit".into()), ring.shown(), hover_mix(&hs, window, cx), window, cx) * lift;
    if h > 0.5 {
        DRAWN.with(|d| d.borrow_mut().1.push("more".into()));
    }
    let slot = MORE_SLOT.with(Clone::clone);
    let (host, s, key_host, key_s) = (view.clone(), slot.clone(), view.clone(), slot.clone());
    let d = div()
        .id("side-list-more")
        .debug_selector(|| "side-list-more".into())
        .relative()
        .h(u(ROW_H))
        .px(u(ROW_X))
        .flex()
        .items_center()
        .gap(u(nova_kit::units::sp_4))
        .rounded(u(ROW_R))
        .bg(mix(gpui::transparent_black(), t.hover_raised, h))
        .opacity(lift)
        .cursor_pointer()
        .on_hover(nova_kit::controls::row_fade_listener(hs))
        .on_click(move |_, w, cx| more(&host, &s, w, cx))
        .on_key_down(move |ev, w, cx| {
            if is_activation(ev) {
                cx.stop_propagation();
                more(&key_host, &key_s, w, cx);
            }
        })
        .child(slot.probe())
        .child(div().flex_1().child(label("More", Role::BODY, t.text3)))
        .child(div().flex_none().size(u(GLYPH)).flex().items_center().justify_center().child(icon("plus", GLYPH, t.text3)));
    ring.on(d, ROW_R, nova_kit::units::hair(1.5), &t).into_any_element()
}

/// The lift of the list in thread `view`: towards 1 while the pointer is over it or the keyboard is in it, else 0, on
/// the menu's fade in and out; at once under reduced motion.
fn lift(id: &str, on: bool, window: &mut Window, cx: &mut App) -> f32 {
    let state = window.use_keyed_state(ElementId::Name(format!("{id}-lift").into()), cx, |_, _| Tween::new(0.0));
    let want = if on { 1.0 } else { 0.0 };
    if state.read(cx).target() != want {
        let e = if on { nova_kit::motion::ease::MENU_IN } else { nova_kit::motion::ease::MENU_OUT };
        let d = nova_kit::motion::dur(e.dur, cx.reduce_motion());
        state.update(cx, |t, _| t.to(want, d, e.curve));
    }
    hover_mix(&state, window, cx)
}

/// Whether the pointer is over the list of thread `id`, kept across frames.
fn over(id: &str, window: &mut Window, cx: &mut App) -> Entity<bool> {
    window.use_keyed_state(ElementId::Name(format!("{id}-over").into()), cx, |_, _| false)
}

/// The list for thread `v`: `room` stands its rows at the thread's right; without room, the panel glyph alone, which
/// lifts the rows into the card, on a strip of its own where `reserve` (a coding thread) or over the gutter. `None`
/// when it has no row.
pub fn list(v: &ThreadView, view: &Entity<ThreadView>, room: bool, reserve: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let rows = entries(v, cx);
    if rows.is_empty() {
        return None;
    }
    let t = cx.theme().clone();
    let id = format!("side-list-{}", view.entity_id());
    let over_state = over(&id, window, cx);
    let staged = held();
    let focused = std::rc::Rc::new(std::cell::Cell::new(false));
    // Rows are drawn first so their keyboard focus is known; the lift is read from the last frame's focus.
    let was_focused = window.use_keyed_state(ElementId::Name(format!("{id}-focus").into()), cx, |_, _| false);
    let on = *over_state.read(cx) || *was_focused.read(cx) || staged.is_some();
    // A scene's held lift is drawn whole, never mid-fade.
    let k = if staged.is_some() { 1.0 } else { lift(&id, on, window, cx) };
    DRAWN.with(|d| *d.borrow_mut() = (k, Vec::new()));
    let shown = room || k > 0.001;
    let ring = (!room).then(|| KeyRing::new(&ElementId::Name("side-list-open".into()), None, window, cx));
    if ring.as_ref().is_some_and(KeyRing::shown) {
        focused.set(true);
    }
    let mut col = div().flex().flex_col();
    if shown {
        for (i, e) in rows.iter().enumerate() {
            col = col.child(row(e, k, staged == Some(i), view, &focused, window, cx));
        }
        if k > 0.001 {
            col = col.child(more_row(k, view, &focused, window, cx));
        }
    }
    if focused.get() != *was_focused.read(cx) {
        let f = focused.get();
        was_focused.update(cx, |w, cx| {
            *w = f;
            cx.notify();
        });
    }
    let card = surface(div().id(ElementId::Name(format!("{id}-card").into())), k, &t)
        .debug_selector(|| "side-list".into())
        .relative()
        .when(k > 0.001, |d| d.child(marker("overlay-layer".into())))
        .w(u(LIST_W))
        .p(u(PAD))
        .child(col);
    let hover = {
        let s = over_state.clone();
        move |h: &bool, _: &mut Window, cx: &mut App| {
            let h = *h;
            s.update(cx, |o, cx| {
                if *o != h {
                    *o = h;
                    cx.notify();
                }
            });
        }
    };
    let inset = super::obs::CARD_INSET;
    if room {
        return Some(div().absolute().top(u(inset)).right(u(inset)).id(ElementId::Name(id.into())).occlude().on_hover(hover).child(card).into_any_element());
    }
    // No room: the panel glyph at the edge, a tab stop that lifts the card too; the card hangs under it while lifted.
    let ring = ring.expect("drawn without room");
    let toggle = div()
        .id("side-list-open")
        .debug_selector(|| "side-list-open".into())
        .flex_none()
        .size(u(nova_kit::units::sp_14))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(ROW_R))
        .bg(mix(gpui::transparent_black(), t.hover, k))
        .kit_tooltip("Side panel")
        .child(icon(GLYPH_PANEL, GLYPH, mix(t.text2, t.text1, k)));
    let toggle = ring.on(toggle, ROW_R, nova_kit::units::hair(1.5), &t);
    let strip = div().w(u(super::obs::RAIL_W)).h_full().map(|d| if reserve { d.flex_none().relative() } else { d.absolute().top_0().right_0() }).child(
        div()
            .absolute()
            .top(u(inset))
            .right(u((super::obs::RAIL_W - nova_kit::units::sp_14) / 2.))
            .id(ElementId::Name(id.into()))
            .occlude()
            .on_hover(hover)
            .flex()
            .flex_col()
            .items_end()
            .gap(u(nova_kit::units::sp_2))
            .child(toggle)
            .when(shown, |d| d.child(card)),
    );
    Some(strip.into_any_element())
}
