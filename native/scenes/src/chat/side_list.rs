//! The side panel at a thread's right: what the run card holds, one line each, floating on the page's ground with no
//! border, no card and no line between it and the chat. A coding thread's, in groups: where it runs (the computer and
//! its project, then its setup scripts), what the run did (Changes with the lines added and removed and its pull
//! request, then Outputs, the files and its dev server, then each sub-thread at work), then its meters (Context, and
//! one per plan window, Usage last). Air stands between those three, and between their parts wherever neither side
//! would be a row alone. A row is its name in second text and a small glyph at its end; a meter row ends in the usage
//! meter's thin bar and its share instead, a plan window's bar marked where its clock stands and Context's where the
//! thread's CLI compacts by itself, the count on the bar's hover alone. A pointer over the panel, the keyboard in it or
//! a menu it opened brings in one floating card (corners 12, the popover's hairline and the raised fill, no shadow, as
//! the run card), lights the row under the pointer and adds a quiet "More" row last, which opens what the panel can
//! add. Moving away settles it back. Nothing moves while it lifts or settles: the rows keep their places and the card's
//! padding is there at rest too, so the thread beside it never shifts. The lift fades on the menu's tokens and lands at
//! once under reduced motion.
//!
//! One treatment for every thread that has a side panel: a coding thread on its page, a coding sub-thread opened beside
//! a chat, and a Pilot's chat. Minimised by the header's toggle, or short of room beside the thread (a narrow window, a
//! panel beside a chat), the panel is a slim column of one bare icon per section at the edge, in the rows' groups, an
//! icon in its row's colour (a pull request's state), a meter a small ring filled as far as its bar; the pointer over
//! it or the keyboard in it opens the same card beside it, touching it and covering no icon, and an icon's press does
//! what its row does. The icons are the column's tab stops; the card they open has none. The panel is never gone.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, ElementId, Entity, EntityId, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::focus::{is_activation, KeyRing};
use nova_kit::controls::{hover_mix, mix};
use nova_kit::motion::Tween;
use nova_kit::overlays::{AnchorSlot, KitTooltip};
use nova_kit::typeface::{figures, SEP};
use nova_kit::units::{radius, sp_2, sp_4, sp_14};
use nova_kit::{icon, label, u, ActiveTheme, Role, Theme};

use super::data::Item;
use super::obs::{Fill, PrState, Run};
use super::view::ThreadView;
use crate::pages::home::limits::LimitWindow;

/// The list's width: the run card's, so it stands where the card stood and the thread keeps the same room.
pub const LIST_W: f32 = super::obs::CARD_W;
/// The card's inset round its rows (the kit's menu padding); kept at rest too, so a row never moves as it lifts.
pub const PAD: f32 = nova_kit::overlays::menu::PAD;
/// A row: the kit's menu row (BRAND: rows 32 with corners 6, labels 14).
pub const ROW_H: f32 = nova_kit::controls::menu::ROW_H;
const ROW_R: f32 = nova_kit::controls::menu::ROW_RADIUS;
/// The air between two groups of rows (or of icons in the column): a group's rows stand flush, so the groups read
/// apart.
pub const GROUP_GAP: f32 = nova_kit::units::sp_6;
const ROW_X: f32 = nova_kit::controls::menu::GLYPH_X;
pub const GLYPH: f32 = 16.;
/// A meter's bar at a row's end: the line's mini meter under the chat box.
const METER_W: f32 = super::obs::MINI_BAR_W;
/// A meter's share, as wide as "100%" so every bar ends at one place.
const SHARE_W: f32 = super::obs::METER_VALUE_W;
/// An icon in the column: a header button's box; with the gap under it, the rows' 32 pitch.
const ICON_BOX: f32 = sp_14;
const ICON_GAP: f32 = sp_2;
/// The band of a meter's ring in the column, as the sidebar's usage ring.
const RING_STROKE: f32 = nova_kit::units::sp_1;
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
    /// A sub-thread, beside the chat, by its session's index.
    Open(usize),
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
    /// How far its bar fills, 0 to 1; `None` when it cannot say: Context with no window, a plan window whose share is
    /// not a number or below zero. A window past its limit fills the bar and keeps its figure ("150%").
    fn fill(&self) -> Option<f32> {
        match self {
            Meter::Context(f) => (f.window > 0).then(|| f.bar()),
            Meter::Usage(w) => (w.used_pct.is_finite() && w.used_pct >= 0.).then(|| (w.used_pct / 100.).min(1.) as f32),
        }
    }

    /// The share it reads, "74%"; none while it cannot say.
    pub(super) fn share(&self) -> Option<String> {
        self.fill()?;
        Some(match self {
            Meter::Context(f) => f.figure(),
            Meter::Usage(w) => format!("{}%", w.used_pct.round()),
        })
    }
}

/// One row: its handle, its words, the glyph at its end and that glyph's own ink (a PDF's red, a pull request's
/// state), a figure before the glyph (the lines changed, the number, the sub-threads running) or a meter in their
/// place, its whole words on hover, its section's icon in the column (`None`: its section's icon is an earlier row's,
/// as a second script's or a plan's second window's), and its group (air stands between two groups).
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
    pub group: (u8, u8),
    pub act: Act,
}

impl Entry {
    fn new(key: &str, words: impl Into<SharedString>, glyph: &'static str, group: (u8, u8), act: Act) -> Self {
        let key: SharedString = key.to_string().into();
        Self { column: Some(key.clone()), key, words: words.into(), glyph, tint: None, figure: None, meter: None, tip: None, group, act }
    }
}

/// The groups, top to bottom, each a tier and a part of it: where it runs (the computer and the folder, then its setup
/// scripts), what the run did (Changes and the pull request, then Outputs, the files and the dev server, then each
/// sub-thread at work), then its meters (Context and the plan's windows). Air stands between two tiers, and between two
/// parts only where neither side is one row ([`apart`]).
const WHERE: (u8, u8) = (0, 0);
const SCRIPTS: (u8, u8) = (0, 1);
const WORK: (u8, u8) = (1, 0);
const MADE: (u8, u8) = (1, 1);
const RUNNING: (u8, u8) = (1, 2);
const METERS: (u8, u8) = (2, 0);
/// The sub-threads at work the panel lists, the rest behind one "N more" row.
const SUBS: usize = 3;

/// Whether air stands before each row of `groups` (each row's tier and part): always between two tiers; between two
/// parts of one tier only when the rows since the last air and the part after both hold two or more, so no row stands
/// alone between two gaps.
pub fn apart(groups: &[(u8, u8)]) -> Vec<bool> {
    let mut out = Vec::with_capacity(groups.len());
    let mut block = 0;
    for (i, g) in groups.iter().enumerate() {
        let air = match i.checked_sub(1).map(|j| groups[j]) {
            Some(p) if p.0 != g.0 => true,
            Some(p) if p.1 != g.1 => block >= 2 && groups[i..].iter().take_while(|h| *h == g).count() >= 2,
            _ => false,
        };
        if air {
            block = 0;
        }
        block += 1;
        out.push(air);
    }
    out
}

/// The files the run made, newest first, each once, at most [`FILES`].
pub fn made(items: &[Item]) -> Vec<super::data::DocChip> {
    #[cfg(test)]
    BUILT.with(|b| b.set(b.get() + 1));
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

/// The rows of a thread's list, in groups. A coding thread's are its run card's items: where it runs (the computer, the
/// project and each script), what the run did (Changes, the pull request, Outputs, the files it made, the dev server
/// and each sub-thread at work, a press opening it), then its meters (Context, and one per plan window). A Pilot's chat
/// has Context once a run said how full it is, then the files its runs made.
pub fn entries(v: &ThreadView, cx: &App) -> Vec<Entry> {
    if super::obs::coding_room(v) {
        return coding_rows(v, &super::obs::run(v, cx), cx);
    }
    let mut out = Vec::new();
    if let Some(f) = v.fill(cx).filter(|_| v.context.is_some()) {
        let mut e = Entry::new("context", "Context", "gauge", METERS, Act::Context);
        e.meter = Some(Meter::Context(f));
        out.push(e);
    }
    out.extend(files(v, true, cx));
    out
}

/// Whether thread `v` has a row to list, asked without building them (the header's toggle asks every frame): a coding
/// thread always does; a Pilot's chat once a run said how full it is or made a file.
pub fn has_rows(v: &ThreadView) -> bool {
    super::obs::coding_room(v) || v.context.is_some() || v.model.items.iter().any(|i| matches!(i, Item::Message { products, .. } if !products.is_empty()))
}

/// The rows of the files the run made, each its own icon in the column where `column` (a Pilot's chat, which has no
/// Outputs to stand for them).
fn files(v: &ThreadView, column: bool, cx: &App) -> Vec<Entry> {
    made(&v.model.items)
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let mut e = Entry::new(&format!("file-{i}"), c.name.clone(), c.glyph, MADE, Act::File(c.open.clone()));
            e.tint = (c.kind.as_ref() == "PDF").then(|| cx.theme().bad);
            if !column {
                e.column = None;
            }
            e
        })
        .collect()
}

/// A coding thread's rows for its run `r`, in groups ([`entries`]).
pub(super) fn coding_rows(v: &ThreadView, r: &Run, cx: &App) -> Vec<Entry> {
    let t = cx.theme();
    let mut out = Vec::new();
    let mut e = Entry::new("environment", r.computer.clone(), r.machine, WHERE, Act::Card);
    e.tip = Some(r.computer.clone());
    out.push(e);
    if let Some(repo) = r.repo.as_ref() {
        let mut e = Entry::new("project", repo.name.clone(), "folder", WHERE, Act::Card);
        e.tip = Some(repo.path.clone());
        out.push(e);
    }
    for (i, s) in r.scripts.iter().enumerate() {
        let mut e = Entry::new(&format!("script-{i}"), s.name.clone(), "play", SCRIPTS, Act::Card);
        // Nova knows no project's scripts yet (only the samples have them), so the press opens the run card.
        e.tip = Some(format!("{}{SEP}Opens the run card", s.command).into());
        e.column = (i == 0).then(|| "scripts".into());
        out.push(e);
    }
    let mut e = Entry::new("changes", "Changes", "diff", WORK, Act::Changes);
    if let Some(repo) = r.repo.as_ref() {
        e.figure = repo.diff.map(|(added, removed)| format!("+{added} \u{2212}{removed}").into());
        e.tip = repo.branch.clone();
    }
    out.push(e);
    if let Some(p) = r.prs.iter().find(|p| p.state == PrState::Open).or(r.prs.first()) {
        let mut e = Entry::new("pr", p.title.clone(), p.state.glyph(), WORK, Act::Card);
        e.tint = Some(p.state.ink(t));
        e.figure = p.number.map(|n| format!("#{n}").into());
        e.tip = Some(format!("{}{SEP}{}", p.title, p.state.word()).into());
        out.push(e);
    }
    out.push(Entry::new("outputs", "Outputs", "layers", MADE, Act::Outputs));
    out.extend(files(v, false, cx));
    if let Some(s) = r.servers.first() {
        let mut e = Entry::new("servers", s.at.clone(), "globe", MADE, Act::Url(format!("http://{}", s.at).into()));
        e.figure = (r.servers.len() > 1).then(|| format!("+{}", r.servers.len() - 1).into());
        e.tip = Some(format!("{}{SEP}{}", s.at, s.what).into());
        out.push(e);
    }
    let live: Vec<&super::obs::Child> = r.children.iter().filter(|c| super::obs::current(c)).collect();
    for (i, c) in live.iter().take(SUBS).enumerate() {
        let glyph = if c.status == Some(nova_shell::SessionStatus::NeedsYou) { nova_kit::icons::NEEDS_YOU } else { "corner-down-right" };
        // A stored one by its session's index, which another ending never moves; the sample's by place.
        let mut e = Entry::new(&format!("subthread-{}", c.ix.unwrap_or(i)), c.title.clone(), glyph, RUNNING, c.ix.map_or(Act::Card, Act::Open));
        e.figure = c.secs.map(|s| super::details::elapsed_words(s).into());
        e.tip = Some(c.title.clone());
        e.column = (i == 0).then(|| "subthreads".into());
        out.push(e);
    }
    if live.len() > SUBS {
        let mut e = Entry::new("subthreads-more", format!("{} more", live.len() - SUBS), "corner-down-right", RUNNING, Act::Card);
        e.column = None;
        out.push(e);
    }
    let mut e = Entry::new("context", "Context", "gauge", METERS, Act::Context);
    e.meter = r.context.map(Meter::Context);
    out.push(e);
    for (i, w) in r.windows.iter().enumerate() {
        let mut e = Entry::new(&format!("usage-{i}"), super::details::window_words(&w.label).replace(SEP, " "), "bar-chart", METERS, Act::Card);
        e.meter = Some(Meter::Usage(w.clone()));
        e.column = (i == 0).then(|| "usage".into());
        out.push(e);
    }
    out
}

/// The tokens Context's bar shows under the pointer: "124k of 200k tokens".
pub fn tokens(f: Fill) -> String {
    format!("{} tokens", f.totals())
}

/// A meter's bar ink: neutral (the third text), warming as it runs low or nears its compaction.
fn meter_ink(m: &Meter, now: i64, t: &Theme) -> Hsla {
    match m {
        Meter::Context(f) => f.ink(t),
        Meter::Usage(w) => super::obs::bar_ink(w, now, t),
    }
}

/// The ink of section `e`'s icon in the column: its row's own (a pull request's state, a PDF's red), else the plain
/// second text. A meter's is its ring's ([`meter_ring`]).
fn icon_ink(e: &Entry, t: &Theme) -> Hsla {
    e.tint.unwrap_or(t.text2)
}

/// The ring a meter's icon is in the column, its share and arc ink: Context's as its bar, Usage's as its most used
/// window, so the column still says how full it runs; empty while it cannot say. `None` for a section that is not a
/// meter.
pub(super) fn meter_ring(e: &Entry, rows: &[Entry], t: &Theme) -> Option<(f32, Hsla)> {
    let now = nova_data::now_ms();
    let m = e.meter.as_ref()?;
    let empty = (0., meter_ink(m, now, t));
    match m {
        Meter::Context(_) => Some(m.fill().map_or(empty, |f| (f, empty.1))),
        Meter::Usage(_) => rows
            .iter()
            .filter_map(|r| match r.meter.as_ref() {
                Some(m @ Meter::Usage(_)) => m.fill().map(|f| (f, meter_ink(m, now, t))),
                _ => None,
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .or(Some(empty)),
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
        Act::Open(ix) => view.update(cx, |v, cx| v.open_session_panel(*ix, window, cx)),
    }
}

/// "More": what the panel can add. A coding thread's + menu of panels, hung from the row; a Pilot's chat has no panels
/// (BRAND 10: a conversation, never a code view), so its More opens Details.
fn more(view: &Entity<ThreadView>, slot: &AnchorSlot, window: &mut Window, cx: &mut App) {
    if super::obs::coding_room(view.read(cx)) {
        if let Some(anchor) = slot.rect(cx) {
            if crate::pages::surfaces::frame::panels_menu(anchor, window, cx) {
                MENU_FROM.with(|m| m.set(Some(view.entity_id())));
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
    /// The thread whose panel's More opened the + menu of panels: the menu holds that card alone while it is open.
    static MENU_FROM: std::cell::Cell<Option<EntityId>> = const { std::cell::Cell::new(None) };
    /// A scene holds the list lifted (the hovered shot) on the row (or the icon) of a key, or settled.
    static HELD: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
    /// A scene holds the tooltip of Context's bar open.
    static HELD_TIP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    /// The panel being drawn ([`Drawn`]).
    static NOW: std::cell::RefCell<Drawn> = std::cell::RefCell::default();
    /// Each panel as last drawn, the last drawn last ([`Drawn`]).
    static DRAWN: std::cell::RefCell<Vec<(EntityId, Drawn)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// How often the list of the files the run made was built ([`made`]).
    static BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How often the list of the files the run made was built.
#[cfg(test)]
pub fn built() -> usize {
    BUILT.with(std::cell::Cell::get)
}

/// How a panel was last drawn, for its tests: its lift (0 at rest, 1 lifted), the rows (or icons) lit with More as
/// "more", each surface's ground by its name ("card", "rail": its border's alpha, its fill's alpha, whether its shadow
/// stood), and the column's icon inks and meter rings by section key. Recorded in the tests alone: no build of the app
/// records it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    pub lift: f32,
    pub lit: Vec<SharedString>,
    pub grounds: Vec<(&'static str, (f32, f32, bool))>,
    pub inks: Vec<(SharedString, Hsla)>,
    pub rings: Vec<(SharedString, f32)>,
}

/// Records into the panel being drawn, for the tests.
fn note(f: impl FnOnce(&mut Drawn)) {
    #[cfg(test)]
    NOW.with(|n| f(&mut n.borrow_mut()));
    #[cfg(not(test))]
    let _ = f;
}

/// Keeps the panel just drawn as the last of thread `view`, for the tests.
fn noted(view: EntityId) {
    #[cfg(test)]
    {
        let d = NOW.with(|n| n.take());
        DRAWN.with(|m| {
            let mut m = m.borrow_mut();
            m.retain(|(v, _)| *v != view);
            m.push((view, d));
        });
    }
    #[cfg(not(test))]
    let _ = view;
}

/// The panel of thread `view` as last drawn.
#[cfg(test)]
pub fn drawn_in(view: EntityId) -> Option<Drawn> {
    DRAWN.with(|m| m.borrow().iter().find(|(v, _)| *v == view).map(|(_, d)| d.clone()))
}

/// The last panel drawn.
#[cfg(test)]
pub fn last() -> Drawn {
    DRAWN.with(|m| m.borrow().last().map(|(_, d)| d.clone()).unwrap_or_default())
}

/// The ink the last column drew each icon in, by its section's key.
#[cfg(test)]
pub fn inks() -> Vec<(SharedString, Hsla)> {
    last().inks
}

/// The meters' rings the last column drew, by section key, each with the share it is filled to.
#[cfg(test)]
pub fn rings() -> Vec<(SharedString, f32)> {
    last().rings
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

/// How the last panel's surface `of` ("card", "rail") was drawn: its border's alpha, its fill's alpha, and whether its
/// shadow stood; `None` when it was not drawn.
#[cfg(test)]
pub fn ground(of: &str) -> Option<(f32, f32, bool)> {
    last().grounds.into_iter().find(|(n, _)| *n == of).map(|(_, g)| g)
}

/// The card's look at lift `k` (0 at rest, 1 lifted): the popover's hairline and fill faded in from the page's ground,
/// no shadow, as the run card has none (a popover's shadow had its tail cut into a box by the chat painted over it).
/// At rest nothing of it shows; its hairline's width and its padding are there, clear, so nothing moves as it lifts.
fn surface(d: gpui::Stateful<gpui::Div>, name: &'static str, k: f32, t: &Theme) -> gpui::Stateful<gpui::Div> {
    let (line, fill) = (t.border_popover.opacity(k), mix(gpui::transparent_black(), t.raised, k));
    let mut d = d.rounded(u(radius::POPOVER)).border(nova_kit::units::hair(0.5)).border_color(line).bg(fill);
    let shadow = d.style().box_shadow.as_ref().is_some_and(|s| !s.is_empty());
    note(|n| n.grounds.push((name, (line.a, fill.a, shadow))));
    d
}

/// How the last panel was drawn: its lift (0 at rest, 1 lifted) and the rows (or icons) lit, More as "more".
#[cfg(test)]
pub fn drawn() -> (f32, Vec<SharedString>) {
    let d = last();
    (d.lift, d.lit)
}

/// The marker that starts a layer over the page, for the text-size sweep: what the lifted card holds paints over it.
fn marker(sel: String) -> gpui::Div {
    div().absolute().top_0().left_0().size_full().debug_selector(move || sel)
}

/// A meter at the end of row `sel`: the usage meter's thin bar, marked where its clock stands (a plan window) or where
/// its CLI compacts (Context), its detail on the bar's hover; then its share.
pub(super) fn meter(sel: &str, m: &Meter, ink: Hsla, cx: &App) -> gpui::Div {
    let t = cx.theme();
    let now = nova_data::now_ms();
    let fill = meter_ink(m, now, t);
    let share = m.fill().unwrap_or(0.);
    let (tick, tip) = match m {
        Meter::Context(f) => (f.tick().filter(|_| f.window > 0), tokens(*f)),
        Meter::Usage(w) => (super::obs::pace(w, now).map(|p| p.elapsed), super::obs::window_tip(w, now)),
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
        .child(super::obs::bar_line(sel, share, fill, tick, m.fill().map(|_| tip.clone().into()), cx).flex_none().w(u(METER_W)))
        .child(figures(m.share().unwrap_or_default(), Role::META, ink).flex_none().w(u(SHARE_W)).flex().justify_end().debug_selector(move || figure))
        // A scene's held tooltip: the kit's, under the bar, where the pointer's would hang, a layer over the rows under it
        // as the pointer's is.
        .when(held, |d| {
            let tooltip = div().relative().child(marker("overlay-layer".into())).child(div().debug_selector(move || tip_sel).child(nova_kit::controls::tooltip(tip, cx)));
            d.child(div().absolute().top_full().right_0().mt(u(sp_2)).child(gpui::deferred(tooltip).with_priority(nova_kit::units::layer::TIP)))
        })
}

/// One row: its words on the left, then its meter, or its figure and glyph, at its end; lit under the pointer or the
/// keyboard while the list is lifted. A tab stop where `stop` (the rows at rest, not the card the column opens, whose
/// icons are the stops), so the keyboard reaches it and lifts the list.
#[allow(clippy::too_many_arguments)]
fn row(e: &Entry, lift: f32, lit: bool, stop: bool, view: &Entity<ThreadView>, focused: &std::rc::Rc<std::cell::Cell<bool>>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let id: SharedString = format!("side-list-{}", e.key).into();
    let eid = ElementId::Name(id.clone());
    let ring = stop.then(|| KeyRing::new(&eid, None, window, cx));
    let shown = ring.as_ref().is_some_and(KeyRing::shown);
    if shown {
        focused.set(true);
    }
    let hs = nova_kit::controls::hover_state(ElementId::Name(format!("{id}-hover").into()), window, cx);
    let h = nova_kit::controls::highlight_mix(ElementId::Name(format!("{id}-lit").into()), lit || shown, hover_mix(&hs, window, cx), window, cx) * lift;
    let ink = mix(t.text2, t.text1, lift);
    let quiet = mix(t.text3, t.text2, lift);
    let (act, host, key_act, key_host) = (e.act.clone(), view.clone(), e.act.clone(), view.clone());
    let sel = id.to_string();
    if h > 0.5 {
        note(|n| n.lit.push(e.key.clone()));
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
    match ring {
        Some(ring) => ring.on(d, ROW_R, nova_kit::units::hair(1.5), &t).into_any_element(),
        None => d.into_any_element(),
    }
}

/// One icon in the column, keyed `key`, in `ink`: its section's glyph, or a meter's ring filled to `ring_fill`'s share
/// in its arc ink, bare (no outline, no fill: the pointer over the column opens the panel's card beside it), and a
/// press does what its row does. A tab stop: focused, it names its section in `focus`, and under the pointer in
/// `pointed`, for the card to light its row.
#[allow(clippy::too_many_arguments)]
fn rail_icon(e: &Entry, key: &SharedString, ink: Hsla, ring_fill: Option<(f32, Hsla)>, view: &Entity<ThreadView>, focused: &std::rc::Rc<std::cell::Cell<bool>>, focus: &std::cell::RefCell<Option<SharedString>>, pointed: &Entity<Option<SharedString>>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let id: SharedString = format!("side-rail-{key}").into();
    let eid = ElementId::Name(id.clone());
    let ring = KeyRing::new(&eid, None, window, cx);
    if ring.shown() {
        focused.set(true);
        *focus.borrow_mut() = Some(key.clone());
    }
    note(|n| n.inks.push((key.clone(), ring_fill.map_or(ink, |(_, arc)| arc))));
    let (act, host, key_act, key_host) = (e.act.clone(), view.clone(), e.act.clone(), view.clone());
    let (under, mine) = (pointed.clone(), key.clone());
    let sel = id.to_string();
    let glyph = match ring_fill {
        Some((share, arc)) => {
            note(|n| n.rings.push((key.clone(), share)));
            let ring_sel = format!("{id}-ring");
            nova_kit::controls::ring(GLYPH, RING_STROKE, t.border_input, vec![(0., share.clamp(0., 1.) * std::f32::consts::TAU, arc)]).debug_selector(move || ring_sel).into_any_element()
        }
        None => icon(e.glyph, GLYPH, ink).into_any_element(),
    };
    let d = div()
        .id(eid)
        .debug_selector(move || sel)
        .flex_none()
        .size(u(ICON_BOX))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_hover(move |h: &bool, _, cx| {
            under.update(cx, |p, cx| {
                let want = if *h { Some(mine.clone()) } else { p.clone().filter(|k| *k != mine) };
                if *p != want {
                    *p = want;
                    cx.notify();
                }
            })
        })
        .on_click(move |_, w, cx| run(&act, &host, w, cx))
        .on_key_down(move |ev, w, cx| {
            if is_activation(ev) {
                cx.stop_propagation();
                run(&key_act, &key_host, w, cx);
            }
        })
        .child(glyph);
    ring.on(d, ROW_R, nova_kit::units::hair(1.5), &t).into_any_element()
}

/// The quiet More the lifted card ends on: its word and a plus, a row like the others, a tab stop where `stop`.
fn more_row(lift: f32, stop: bool, view: &Entity<ThreadView>, focused: &std::rc::Rc<std::cell::Cell<bool>>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let sel = "side-list-more";
    let ring = stop.then(|| KeyRing::new(&ElementId::Name(sel.into()), None, window, cx));
    let shown = ring.as_ref().is_some_and(KeyRing::shown);
    if shown {
        focused.set(true);
    }
    let hs = nova_kit::controls::hover_state(ElementId::Name(format!("{sel}-hover").into()), window, cx);
    let h = nova_kit::controls::highlight_mix(ElementId::Name(format!("{sel}-lit").into()), shown, hover_mix(&hs, window, cx), window, cx) * lift;
    if h > 0.5 {
        note(|n| n.lit.push("more".into()));
    }
    let slot = window.use_keyed_state(ElementId::Name(format!("{sel}-slot").into()), cx, |_, _| AnchorSlot::new()).read(cx).clone();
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
    let d = d.h(u(ROW_H)).px(u(ROW_X)).gap(u(sp_4)).child(div().flex_1().child(label("More", Role::BODY, t.text3))).child(plus);
    match ring {
        Some(ring) => ring.on(d, ROW_R, nova_kit::units::hair(1.5), &t).into_any_element(),
        None => d.into_any_element(),
    }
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

/// A hover listener that keeps `s`, the pointer over a part of the panel, notifying on a change.
fn keep_over(s: Entity<bool>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    move |h: &bool, _: &mut Window, cx: &mut App| {
        let h = *h;
        s.update(cx, |o, cx| {
            if *o != h {
                *o = h;
                cx.notify();
            }
        });
    }
}

/// The panel's card at lift `k`: the rows in their groups, air where [`apart`] puts it, the row of the scene's `staged`
/// key or of the column's focused or pointed `section` lit, More last once lifted, its rows tab stops where `stops`. As
/// tall as its rows, scrolling once it meets the floor's inset.
#[allow(clippy::too_many_arguments)]
fn card(id: &str, rows: &[Entry], k: f32, staged: Option<&str>, section: Option<&SharedString>, stops: bool, over_card: Entity<bool>, view: &Entity<ThreadView>, focused: &std::rc::Rc<std::cell::Cell<bool>>, window: &mut Window, cx: &mut App) -> gpui::Stateful<gpui::Div> {
    let t = cx.theme().clone();
    let mut col = div().flex().flex_col();
    let airs = apart(&rows.iter().map(|e| e.group).collect::<Vec<_>>());
    for (e, air) in rows.iter().zip(airs) {
        let lit = staged == Some(e.key.as_ref()) || (section.is_some() && e.column.as_ref() == section);
        col = col.child(div().when(air, |d| d.pt(u(GROUP_GAP))).child(row(e, k, lit, stops, view, focused, window, cx)));
    }
    if k > 0.001 {
        col = col.child(more_row(k, stops, view, focused, window, cx));
    }
    surface(div().id(ElementId::Name(format!("{id}-card").into())), "card", k, &t)
        .debug_selector(|| "side-list".into())
        .relative()
        .when(k > 0.001, |d| d.child(marker("overlay-layer".into())))
        .w(u(LIST_W))
        .p(u(PAD))
        .flex_shrink(1.)
        .min_h_0()
        .max_h_full()
        .overflow_y_scroll()
        .occlude()
        .on_hover(keep_over(over_card))
        .child(col)
}

/// Where the card stands: at the top under the bar, `right` in from its edge, never past the floor's inset.
fn holder(card: gpui::Stateful<gpui::Div>, right: f32) -> gpui::Div {
    let inset = super::obs::CARD_INSET;
    div().absolute().top(u(inset)).bottom(u(inset)).right(u(right)).w(u(LIST_W)).flex().flex_col().child(card)
}

/// Which parts of a panel a frame drew: the rows' card, the column of icons, the card the column opened. A part not
/// drawn cannot be under the pointer, whatever its hover last heard (it went with the hover still on: the window
/// widened, the toggle pressed from the keyboard).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Parts {
    rows: bool,
    rail: bool,
    card: bool,
}

/// The panel for thread `v`: its rows at the thread's right where `full`, else its column of icons on a strip at the
/// edge, the strip its own where `reserve` (the chat would run under it) or over the gutter, and the pointer over the
/// column or the keyboard in it opens the panel's card beside it. `None` when it has no row.
pub fn list(v: &ThreadView, view: &Entity<ThreadView>, full: bool, reserve: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let rows = entries(v, cx);
    if rows.is_empty() {
        return None;
    }
    let t = cx.theme().clone();
    let id = format!("side-list-{}", view.entity_id());
    // The pointer over each part, kept only for the parts the last frame drew; and the icon under it.
    let (over_rows, over_rail, over_card) = (over(&id, window, cx), over(&format!("{id}-rail"), window, cx), over(&format!("{id}-card"), window, cx));
    let pointed = window.use_keyed_state(ElementId::Name(format!("{id}-pointed").into()), cx, |_, _| None::<SharedString>);
    let parts = window.use_keyed_state(ElementId::Name(format!("{id}-parts").into()), cx, |_, _| Parts::default());
    let last = *parts.read(cx);
    for (s, drew) in [(&over_rows, last.rows), (&over_rail, last.rail), (&over_card, last.card)] {
        if !drew && *s.read(cx) {
            s.update(cx, |o, _| *o = false);
        }
    }
    if !last.rail && pointed.read(cx).is_some() {
        pointed.update(cx, |p, _| *p = None);
    }
    let staged = held();
    let focused = std::rc::Rc::new(std::cell::Cell::new(false));
    // Rows are drawn first so their keyboard focus is known; the lift is read from the last frame's focus.
    let was_focused = window.use_keyed_state(ElementId::Name(format!("{id}-focus").into()), cx, |_, _| false);
    // More's menu holds the card of the panel it was opened from while it is open, the pointer gone over it.
    let open = nova_kit::overlays::is_open(crate::pages::surfaces::panels::MENU, cx);
    if !open {
        MENU_FROM.with(|m| m.set(None));
    }
    let menu = open && MENU_FROM.with(std::cell::Cell::get) == Some(view.entity_id());
    let pointer = if full { *over_rows.read(cx) } else { *over_rail.read(cx) || *over_card.read(cx) };
    // The run card over the chat is the panel's detail: while it stands, the panel lifts no card under it.
    let on = (pointer || *was_focused.read(cx) || staged.is_some() || menu) && !super::obs::peeking(v);
    // A scene's held lift is drawn whole, never mid-fade.
    let k = if staged.is_some() { 1.0 } else { lift(&id, on, window, cx) };
    note(|n| *n = Drawn { lift: k, ..Drawn::default() });
    let lifted = !full && k > 0.001;
    let el = if full {
        let rows_card = card(&id, &rows, k, staged, None, true, over_rows, view, &focused, window, cx);
        holder(rows_card, super::obs::CARD_INSET).into_any_element()
    } else {
        // The column at the edge, centred on its strip, its icons bare and in the rows' groups.
        let focus = std::cell::RefCell::new(None);
        let mut col = div().flex().flex_col().items_center();
        let icons: Vec<&Entry> = rows.iter().filter(|e| e.column.is_some()).collect();
        let airs = apart(&icons.iter().map(|e| e.group).collect::<Vec<_>>());
        for (i, (e, air)) in icons.into_iter().zip(airs).enumerate() {
            let Some(key) = e.column.as_ref() else { continue };
            let gap = if i == 0 { 0. } else if air { ICON_GAP + GROUP_GAP } else { ICON_GAP };
            let ink = icon_ink(e, &t);
            col = col.child(div().pt(u(gap)).child(rail_icon(e, key, ink, meter_ring(e, &rows, &t), view, &focused, &focus, &pointed, window, cx)));
        }
        let icons = surface(div().id(ElementId::Name(format!("{id}-rail").into())), "rail", 0.0, &t).debug_selector(|| "side-rail".into()).p(u(RAIL_PAD)).child(col);
        let rail_w = super::obs::RAIL_W;
        let edge = (rail_w - ICON_BOX - 2. * RAIL_PAD) / 2.;
        let panel = div().id(ElementId::Name(id.clone().into())).flex_none().occlude().on_hover(keep_over(over_rail)).child(icons);
        // The card the column opens stands at its left, touching it, so the pointer crosses into it with no gap and
        // every icon stays in sight; the keyboard's icon or the pointer's lights its row. The icons are the stops.
        let section = focus.borrow().clone().or_else(|| pointed.read(cx).clone());
        let card = lifted.then(|| div().flex_none().w(u(LIST_W)).h_full().flex().flex_col().child(card(&id, &rows, k, staged, section.as_ref(), false, over_card, view, &focused, window, cx)));
        let inset = super::obs::CARD_INSET;
        let side = div().absolute().top(u(inset)).bottom(u(inset)).right(u(edge)).flex().items_start().children(card).child(panel);
        div().w(u(rail_w)).h_full().map(|d| if reserve { d.flex_none().relative() } else { d.absolute().top_0().right_0() }).child(side).into_any_element()
    };
    if focused.get() != *was_focused.read(cx) {
        let f = focused.get();
        was_focused.update(cx, |w, cx| {
            *w = f;
            cx.notify();
        });
    }
    let drew = Parts { rows: full, rail: !full, card: lifted };
    if drew != last {
        parts.update(cx, |p, _| *p = drew);
    }
    noted(view.entity_id());
    Some(el)
}
