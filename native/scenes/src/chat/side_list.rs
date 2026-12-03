//! The side panel at a thread's right: what the run card holds, one line each, floating on the page's ground with no
//! border, no card and no line between it and the chat. A coding thread's: the computer it runs on, its project, its
//! scripts, Changes (the lines added and removed), its pull request, Outputs, its dev server and the sub-threads running
//! while something runs, one meter per plan window and Context; then the files the run made. A row is its name in
//! second text and a small glyph at its end; a meter row ends in the usage meter's thin bar and its share instead, a
//! plan window's bar marked where its clock stands and Context's where the thread's CLI compacts by itself, the count on
//! the bar's hover alone. A pointer over the panel, the keyboard in it or a menu it opened brings in one floating card
//! (the kit's popover surface: corners 12, a hairline, the raised fill and the one soft shadow), lights the row under
//! the pointer and adds a quiet "More" row last, which opens what the panel can add. Moving away settles it back.
//! Nothing moves while it lifts or settles: the rows keep their places and the card's padding is there at rest too, so
//! the thread beside it never shifts. The lift fades on the menu's tokens and lands at once under reduced motion.
//!
//! One treatment for every thread that has a side panel: a coding thread on its page, a coding sub-thread opened beside
//! a chat, and a Pilot's chat. Minimised by the header's toggle, or short of room beside the thread (a narrow window, a
//! panel beside a chat), the panel is a slim column of one icon per section at the edge, floating and lifting the same
//! way; an icon names its section on hover and does what its row does. The panel is never gone.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, ElementId, Entity, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::focus::{is_activation, KeyRing};
use nova_kit::controls::{hover_mix, mix};
use nova_kit::motion::Tween;
use nova_kit::overlays::{AnchorSlot, KitTooltip};
use nova_kit::typeface::{figures, SEP};
use nova_kit::units::{radius, sp_2, sp_4, sp_14};
use nova_kit::{icon, label, u, ActiveTheme, Role, Theme};

use super::data::Item;
use super::obs::{Fill, PrState};
use super::view::ThreadView;
use crate::pages::home::limits::LimitWindow;

/// The list's width: the run card's, so it stands where the card stood and the thread keeps the same room.
pub const LIST_W: f32 = super::obs::CARD_W;
/// The card's inset round its rows (the kit's menu padding); kept at rest too, so a row never moves as it lifts.
pub const PAD: f32 = nova_kit::overlays::menu::PAD;
/// A row: the kit's menu row (BRAND: rows 32 with corners 6, labels 14).
pub const ROW_H: f32 = nova_kit::controls::menu::ROW_H;
const ROW_R: f32 = nova_kit::controls::menu::ROW_RADIUS;
const ROW_X: f32 = nova_kit::controls::menu::GLYPH_X;
pub const GLYPH: f32 = 16.;
/// A meter's bar at a row's end: the line's mini meter under the chat box.
const METER_W: f32 = super::obs::MINI_BAR_W;
/// A meter's share, as wide as "100%" so every bar ends at one place.
const SHARE_W: f32 = super::obs::METER_VALUE_W;
/// An icon in the column: a header button's box; with the gap under it, the rows' 32 pitch.
const ICON_BOX: f32 = sp_14;
const ICON_GAP: f32 = sp_2;
/// The column's card's inset round its icons, there at rest too.
const RAIL_PAD: f32 = sp_2;
/// The most files the run made that the list names; the newest first.
pub const FILES: usize = 4;
/// The header's toggle's glyph.
pub const GLYPH_PANEL: &str = "panel-right";

/// What a row does when pressed.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// The thread's context and run details: the run card over the chat, or a Pilot's Details.
    Context,
    /// The run card over the chat, where a section reads whole (the computer, the scripts, the pull request, the
    /// sub-threads, the plan's windows).
    Card,
    /// The Changes panel beside the chat.
    Changes,
    /// The Files panel on what the thread made.
    Outputs,
    /// A dev server, in the browser.
    Url(SharedString),
    /// A file the run made, by its chip's open key.
    File(SharedString),
}

/// A meter at a row's end, in place of its glyph: a thin bar and its share.
#[derive(Clone, Debug, PartialEq)]
pub enum Meter {
    /// How full the thread's context is, the bar marked where its CLI compacts.
    Context(Fill),
    /// One of the plan's windows, the bar marked where its clock stands.
    Usage(LimitWindow),
}

impl Meter {
    /// The share it reads: "74%".
    fn share(&self) -> String {
        match self {
            Meter::Context(f) => f.figure(),
            Meter::Usage(w) => format!("{}%", w.used_pct.round()),
        }
    }
}

/// One row: its handle, its words, the glyph at its end and that glyph's own ink (a PDF's red, a pull request's
/// state), a figure before the glyph (the lines changed, the number, the sub-threads running) or a meter in their
/// place, its whole words on hover, and its section's icon in the column (`None`: its section's icon is an earlier
/// row's, as a second script's or a plan's second window's).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: SharedString,
    pub words: SharedString,
    pub glyph: &'static str,
    pub tint: Option<Hsla>,
    pub figure: Option<SharedString>,
    pub meter: Option<Meter>,
    pub tip: Option<SharedString>,
    pub column: Option<SharedString>,
    pub act: Act,
}

impl Entry {
    fn new(key: &str, words: impl Into<SharedString>, glyph: &'static str, act: Act) -> Self {
        let key: SharedString = key.to_string().into();
        Self { column: Some(key.clone()), key, words: words.into(), glyph, tint: None, figure: None, meter: None, tip: None, act }
    }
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

/// The rows of a thread's list. A coding thread's are its run card's items in the card's order: the computer, the
/// project, each script, Changes, the pull request, Outputs, the dev server and the sub-threads running while something
/// runs, one meter per plan window, and Context. A Pilot's chat has Context once a run said how full it is. Then the
/// files the run made.
pub fn entries(v: &ThreadView, cx: &App) -> Vec<Entry> {
    let coding = super::obs::coding_room(v);
    let mut out = Vec::new();
    let fill = if coding {
        let r = super::obs::run(v, cx);
        let t = cx.theme();
        let mut e = Entry::new("environment", r.computer.clone(), r.machine, Act::Card);
        e.tip = Some(r.computer.clone());
        out.push(e);
        if let Some(repo) = r.repo.as_ref() {
            let mut e = Entry::new("project", repo.name.clone(), "folder", Act::Card);
            e.tip = Some(repo.path.clone());
            out.push(e);
        }
        for (i, s) in r.scripts.iter().enumerate() {
            let mut e = Entry::new(&format!("script-{i}"), s.name.clone(), "play", Act::Card);
            e.tip = Some(format!("Run {}", s.command).into());
            e.column = (i == 0).then(|| "scripts".into());
            out.push(e);
        }
        let mut e = Entry::new("changes", "Changes", "diff", Act::Changes);
        if let Some(repo) = r.repo.as_ref() {
            e.figure = repo.diff.map(|(added, removed)| format!("+{added} \u{2212}{removed}").into());
            e.tip = repo.branch.clone();
        }
        out.push(e);
        if let Some(p) = r.prs.iter().find(|p| p.state == PrState::Open).or(r.prs.first()) {
            let mut e = Entry::new("pr", p.title.clone(), p.state.glyph(), Act::Card);
            e.tint = Some(p.state.ink(t));
            e.figure = p.number.map(|n| format!("#{n}").into());
            e.tip = Some(format!("{}{SEP}{}", p.title, p.state.word()).into());
            out.push(e);
        }
        out.push(Entry::new("outputs", "Outputs", "layers", Act::Outputs));
        if let Some(s) = r.servers.first() {
            let mut e = Entry::new("servers", s.at.clone(), "globe", Act::Url(format!("http://{}", s.at).into()));
            e.figure = (r.servers.len() > 1).then(|| format!("+{}", r.servers.len() - 1).into());
            e.tip = Some(format!("{}{SEP}{}", s.at, s.what).into());
            out.push(e);
        }
        let n = super::obs::running(&r);
        if n > 0 {
            let mut e = Entry::new("subthreads", "Sub-threads", "agent", Act::Card);
            e.figure = Some(format!("{n} running").into());
            out.push(e);
        }
        for (i, w) in r.windows.iter().enumerate() {
            let mut e = Entry::new(&format!("usage-{i}"), super::details::window_words(&w.label).replace(SEP, " "), "bar-chart", Act::Card);
            e.meter = Some(Meter::Usage(w.clone()));
            e.column = (i == 0).then(|| "usage".into());
            out.push(e);
        }
        r.context
    } else {
        v.fill(cx)
    };
    if coding || fill.is_some() {
        let mut e = Entry::new("context", "Context", "gauge", Act::Context);
        e.meter = fill.map(Meter::Context);
        out.push(e);
    }
    for (i, c) in made(&v.model.items).into_iter().enumerate() {
        let mut e = Entry::new(&format!("file-{i}"), c.name.clone(), c.glyph, Act::File(c.open.clone()));
        e.tint = (c.kind.as_ref() == "PDF").then(|| cx.theme().bad);
        // A coding thread's Outputs stands for its files in the column; a Pilot's chat has no Outputs.
        if coding {
            e.column = None;
        }
        out.push(e);
    }
    out
}

/// The tokens Context's bar shows under the pointer: "124k of 200k tokens".
pub fn tokens(f: Fill) -> String {
    format!("{} tokens", f.totals())
}

/// What the icon of section `e` says on hover: its words and figure; Usage every window's share. Context says its
/// share alone: the count waits for its bar.
fn icon_tip(e: &Entry, rows: &[Entry]) -> SharedString {
    match &e.meter {
        Some(Meter::Usage(_)) => {
            let windows: Vec<String> = rows.iter().filter_map(|r| r.meter.as_ref().filter(|m| matches!(m, Meter::Usage(_))).map(|m| format!("{} {}", r.words, m.share()))).collect();
            format!("Usage{SEP}{}", windows.join(SEP)).into()
        }
        Some(m) => format!("{} {}", e.words, m.share()).into(),
        None => match &e.figure {
            Some(n) => format!("{} {n}", e.words).into(),
            None => e.words.clone(),
        },
    }
}

/// What a press on `act` does in thread `view`.
fn run(act: &Act, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    match act {
        Act::Context | Act::Card => {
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
        Act::Url(url) => cx.open_url(url),
        Act::File(key) => super::items::open_link(super::items::Link::Chip(key), &view.downgrade(), window, cx),
    }
}

/// "More": what the panel can add. A coding thread's + menu of panels, hung from the row; a Pilot's chat has no panels
/// (BRAND 10: a conversation, never a code view), so its More opens Details.
fn more(view: &Entity<ThreadView>, slot: &AnchorSlot, window: &mut Window, cx: &mut App) {
    if super::obs::coding_room(view.read(cx)) {
        if let Some(anchor) = slot.rect(cx) {
            if crate::pages::surfaces::frame::panels_menu(anchor, window, cx) {
                MENU_FROM.with(|m| m.set(true));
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
    /// The + menu of panels was opened from the side panel's More: it holds the card while it is open.
    static MENU_FROM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// How the last list was drawn ([`drawn`]).
    static DRAWN: std::cell::RefCell<(f32, Vec<SharedString>)> = const { std::cell::RefCell::new((0.0, Vec::new())) };
    /// A scene holds the list lifted (the hovered shot) on the row (or the icon) of a key, or settled.
    static HELD: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
    /// A scene holds the tooltip of Context's bar open.
    static HELD_TIP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The last card's ground as drawn ([`ground`]).
    static GROUND: std::cell::Cell<(f32, f32, bool)> = const { std::cell::Cell::new((0.0, 0.0, false)) };
}

/// A scene: the list lifted, the row (or the icon) keyed `key` lit; `None` at rest.
pub fn hold(key: Option<&'static str>) {
    HELD.with(|h| h.set(key));
    HELD_TIP.with(|h| h.set(false));
}

/// A scene: the list lifted on Context, its bar's count shown.
pub fn hold_tokens() {
    hold(Some("context"));
    HELD_TIP.with(|h| h.set(true));
}

fn held() -> Option<&'static str> {
    HELD.with(std::cell::Cell::get)
}

/// How the last card's ground was drawn: its border's alpha, its fill's alpha, and whether its shadow stood.
pub fn ground() -> (f32, f32, bool) {
    GROUND.with(std::cell::Cell::get)
}

/// The card's look at lift `k` (0 at rest, 1 lifted): the popover surface faded in from the page's ground. At rest
/// nothing of it shows (no border, no fill, no shadow); its hairline's width and its padding are there, clear, so
/// nothing moves as it lifts.
fn surface(d: gpui::Stateful<gpui::Div>, k: f32, t: &Theme) -> gpui::Stateful<gpui::Div> {
    let shadows = t
        .shadow_popover()
        .into_iter()
        .map(|mut s| {
            s.color = s.color.opacity(k);
            s
        })
        .collect::<Vec<_>>();
    let (line, fill) = (t.border_popover.opacity(k), mix(gpui::transparent_black(), t.raised, k));
    GROUND.with(|g| g.set((line.a, fill.a, k > 0.001)));
    d.rounded(u(radius::POPOVER))
        .border(nova_kit::units::hair(0.5))
        .border_color(line)
        .bg(fill)
        .when(k > 0.001, |d| d.shadow(shadows))
}

/// How the last list was drawn: its lift (0 at rest, 1 lifted) and the rows (or icons) lit, More as "more".
pub fn drawn() -> (f32, Vec<SharedString>) {
    DRAWN.with(|d| d.borrow().clone())
}

/// The marker that starts a layer over the page, for the text-size sweep: what the lifted card holds paints over it.
fn marker(sel: String) -> gpui::Div {
    div().absolute().top_0().left_0().size_full().debug_selector(move || sel)
}

/// A meter at the end of row `sel`: the usage meter's thin bar, marked where its clock stands (a plan window) or where
/// its CLI compacts (Context), its detail on the bar's hover; then its share.
fn meter(sel: &str, m: &Meter, ink: Hsla, cx: &App) -> gpui::Div {
    let t = cx.theme();
    let now = nova_data::now_ms();
    let (share, fill, tick, tip) = match m {
        Meter::Context(f) => (f.bar(), f.ink(t), f.tick(), tokens(*f)),
        Meter::Usage(w) => ((w.used_pct / 100.) as f32, super::obs::bar_ink(w, now, t), super::obs::pace(w, now).map(|p| p.elapsed), super::obs::window_tip(w, now)),
    };
    let held = HELD_TIP.with(std::cell::Cell::get) && matches!(m, Meter::Context(_));
    let figure = format!("{sel}-figure");
    let tip_sel = format!("{sel}-tip");
    div()
        .flex_none()
        .relative()
        .flex()
        .items_center()
        .gap(u(sp_4))
        .child(super::obs::bar_line(sel, share, fill, tick, tip.clone(), cx).flex_none().w(u(METER_W)))
        .child(figures(m.share(), Role::META, ink).flex_none().w(u(SHARE_W)).flex().justify_end().debug_selector(move || figure))
        // A scene's held tooltip: the kit's, under the bar, where the pointer's would hang.
        .when(held, |d| d.child(div().absolute().top_full().right_0().mt(u(sp_2)).debug_selector(move || tip_sel).child(gpui::deferred(nova_kit::controls::tooltip(tip, cx)).with_priority(nova_kit::units::layer::TIP))))
}

/// One row: its words on the left, then its meter, or its figure and glyph, at its end; lit under the pointer or the
/// keyboard while the list is lifted. A tab stop, so the keyboard reaches it and lifts the list.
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
    let quiet = mix(t.text3, t.text2, lift);
    let (act, host, key_act, key_host) = (e.act.clone(), view.clone(), e.act.clone(), view.clone());
    let sel = id.to_string();
    if h > 0.5 {
        DRAWN.with(|d| d.borrow_mut().1.push(e.key.clone()));
    }
    let end = match &e.meter {
        Some(m) => meter(&id, m, quiet, cx).into_any_element(),
        None => {
            let glyph = format!("{id}-glyph");
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(u(sp_4))
                .children(e.figure.clone().map(|f| figures(f, Role::META, quiet).flex_none()))
                .child(div().flex_none().size(u(GLYPH)).flex().items_center().justify_center().debug_selector(move || glyph).child(icon(e.glyph, GLYPH, e.tint.unwrap_or(quiet))))
                .into_any_element()
        }
    };
    let d = div()
        .id(eid)
        .debug_selector(move || sel)
        .h(u(ROW_H))
        .px(u(ROW_X))
        .flex()
        .items_center()
        .gap(u(sp_4))
        .rounded(u(ROW_R))
        .bg(mix(gpui::transparent_black(), t.hover_raised, h))
        .cursor_pointer()
        .when_some(e.tip.clone(), |d, tip| d.kit_tooltip(tip))
        .on_hover(nova_kit::controls::row_fade_listener(hs))
        .on_click(move |_, w, cx| run(&act, &host, w, cx))
        .on_key_down(move |ev, w, cx| {
            if is_activation(ev) {
                cx.stop_propagation();
                run(&key_act, &key_host, w, cx);
            }
        })
        .child(div().flex_1().min_w_0().overflow_hidden().child(label(e.words.clone(), Role::BODY, ink).truncate()))
        .child(end);
    ring.on(d, ROW_R, nova_kit::units::hair(1.5), &t).into_any_element()
}

/// One icon in the column, keyed `key`: its section's glyph, `tip` on hover, and a press does what its row does; lit
/// under the pointer or the keyboard while the column is lifted.
#[allow(clippy::too_many_arguments)]
fn rail_icon(e: &Entry, key: &SharedString, tip: SharedString, lift: f32, lit: bool, view: &Entity<ThreadView>, focused: &std::rc::Rc<std::cell::Cell<bool>>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let id: SharedString = format!("side-rail-{key}").into();
    let eid = ElementId::Name(id.clone());
    let ring = KeyRing::new(&eid, None, window, cx);
    if ring.shown() {
        focused.set(true);
    }
    let hs = nova_kit::controls::hover_state(ElementId::Name(format!("{id}-hover").into()), window, cx);
    let h = nova_kit::controls::highlight_mix(ElementId::Name(format!("{id}-lit").into()), lit || ring.shown(), hover_mix(&hs, window, cx), window, cx) * lift;
    if h > 0.5 {
        DRAWN.with(|d| d.borrow_mut().1.push(key.clone()));
    }
    let ink = e.tint.unwrap_or_else(|| mix(t.text2, t.text1, h));
    let (act, host, key_act, key_host) = (e.act.clone(), view.clone(), e.act.clone(), view.clone());
    let sel = id.to_string();
    let d = div()
        .id(eid)
        .debug_selector(move || sel)
        .flex_none()
        .size(u(ICON_BOX))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(ROW_R))
        .bg(mix(gpui::transparent_black(), t.hover_raised, h))
        .cursor_pointer()
        .kit_tooltip(tip)
        .on_hover(nova_kit::controls::row_fade_listener(hs))
        .on_click(move |_, w, cx| run(&act, &host, w, cx))
        .on_key_down(move |ev, w, cx| {
            if is_activation(ev) {
                cx.stop_propagation();
                run(&key_act, &key_host, w, cx);
            }
        })
        .child(icon(e.glyph, GLYPH, ink));
    ring.on(d, ROW_R, nova_kit::units::hair(1.5), &t).into_any_element()
}

/// The quiet More the lifted card ends on: a row with its word in the list, the plus alone in the column.
fn more_row(lift: f32, column: bool, view: &Entity<ThreadView>, focused: &std::rc::Rc<std::cell::Cell<bool>>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let sel = if column { "side-rail-more" } else { "side-list-more" };
    let ring = KeyRing::new(&ElementId::Name(sel.into()), None, window, cx);
    if ring.shown() {
        focused.set(true);
    }
    let hs = nova_kit::controls::hover_state(ElementId::Name(format!("{sel}-hover").into()), window, cx);
    let h = nova_kit::controls::highlight_mix(ElementId::Name(format!("{sel}-lit").into()), ring.shown(), hover_mix(&hs, window, cx), window, cx) * lift;
    if h > 0.5 {
        DRAWN.with(|d| d.borrow_mut().1.push("more".into()));
    }
    let slot = MORE_SLOT.with(Clone::clone);
    let (host, s, key_host, key_s) = (view.clone(), slot.clone(), view.clone(), slot.clone());
    let d = div()
        .id(sel)
        .debug_selector(move || sel.into())
        .relative()
        .flex()
        .items_center()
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
        .child(slot.probe());
    let plus = div().flex_none().size(u(GLYPH)).flex().items_center().justify_center().child(icon("plus", GLYPH, t.text3));
    let d = if column {
        d.flex_none().size(u(ICON_BOX)).justify_center().kit_tooltip("More").child(plus)
    } else {
        d.h(u(ROW_H)).px(u(ROW_X)).gap(u(sp_4)).child(div().flex_1().child(label("More", Role::BODY, t.text3))).child(plus)
    };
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

/// The panel for thread `v`: its rows at the thread's right where `full`, else its column of icons on a strip at the
/// edge, the strip its own where `reserve` (the chat would run under it) or over the gutter. `None` when it has no row.
pub fn list(v: &ThreadView, view: &Entity<ThreadView>, full: bool, reserve: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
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
    // A menu the panel opened (More's) holds the card while it is open, the pointer gone over it.
    let menu = MENU_FROM.with(std::cell::Cell::get) && nova_kit::overlays::is_open(crate::pages::surfaces::panels::MENU, cx);
    if !menu {
        MENU_FROM.with(|m| m.set(false));
    }
    let on = *over_state.read(cx) || *was_focused.read(cx) || staged.is_some() || menu;
    // A scene's held lift is drawn whole, never mid-fade.
    let k = if staged.is_some() { 1.0 } else { lift(&id, on, window, cx) };
    DRAWN.with(|d| *d.borrow_mut() = (k, Vec::new()));
    let mut col = div().flex().flex_col().when(!full, |d| d.items_center().gap(u(ICON_GAP)));
    for e in &rows {
        if full {
            col = col.child(row(e, k, staged == Some(e.key.as_ref()), view, &focused, window, cx));
        } else if let Some(key) = e.column.as_ref() {
            col = col.child(rail_icon(e, key, icon_tip(e, &rows), k, staged == Some(key.as_ref()), view, &focused, window, cx));
        }
    }
    if k > 0.001 {
        col = col.child(more_row(k, !full, view, &focused, window, cx));
    }
    if focused.get() != *was_focused.read(cx) {
        let f = focused.get();
        was_focused.update(cx, |w, cx| {
            *w = f;
            cx.notify();
        });
    }
    let sel = if full { "side-list" } else { "side-rail" };
    let card = surface(div().id(ElementId::Name(format!("{id}-card").into())), k, &t)
        .debug_selector(move || sel.into())
        .relative()
        .when(k > 0.001, |d| d.child(marker("overlay-layer".into())))
        .map(|d| if full { d.w(u(LIST_W)).p(u(PAD)) } else { d.p(u(RAIL_PAD)) })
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
    let panel = div().absolute().top(u(inset)).id(ElementId::Name(id.into())).occlude().on_hover(hover).child(card);
    if full {
        return Some(panel.right(u(inset)).into_any_element());
    }
    // The column at the edge, centred on its strip.
    let rail_w = super::obs::RAIL_W;
    let strip = div().w(u(rail_w)).h_full().map(|d| if reserve { d.flex_none().relative() } else { d.absolute().top_0().right_0() });
    Some(strip.child(panel.right(u((rail_w - ICON_BOX - 2. * RAIL_PAD) / 2.))).into_any_element())
}
