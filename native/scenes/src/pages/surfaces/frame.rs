//! COMPONENTS G "Split pane": the chat column (430) beside the pane, the pane tabs in the header
//! row, "Open in", "Merge" and close on the right. And the DM variant (212) whose pane is the
//! browser with its toolbar in the header row.

use gpui::prelude::FluentBuilder;
use gpui::{div, px, AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{Button, ButtonKind};
use nova_kit::units::{hair, HEADER_H, sp_4};
use nova_kit::{u, ActiveTheme};
use nova_shell::{Chrome, HeaderTitle};

use super::data::Workspace;
use super::widgets::pane_tab;
use super::{changes_of, code, files, preview, remote, terminal, tokens, update, PaneState, PreviewOf, Tab};
use crate::pages::Page;

/// The "Open in" chip in the pane header.
/// The room between the pane's buttons, in the header and on the Changes bar alike (BRAND rule 20: one button family,
/// even spacing).
pub const BUTTON_GAP: f32 = nova_kit::units::sp_3;
/// The seam line beside a DM browser: the header and its hairline.
const DM_SEAM_H: f32 = HEADER_H + 1.0;
/// The chat column's Details toggle stands this far in from the pane's edge.
const DETAILS_TOGGLE_INSET: f32 = sp_4;

/// Chat column width, and the pane's left edge in the body (TOKENS 3: chat 430 + hairline), until the divider is moved.
pub const CHAT_W: f32 = 429.0;

/// Dragging a file pane's divider is fluid and locks at 33, 40, 50, 66 and 75% of the screen:
/// the shares of the page's width (the room beside the sidebar) the divider between the chat and the pane rests on.
pub const SNAPS: [f32; 5] = [0.33, 0.40, 0.50, 0.66, 0.75];
/// While it is dragged, the divider follows the pointer and locks onto a share within this many px of it.
pub const SNAP_PULL: f32 = 12.0;
/// Neither the chat nor the pane gets narrower than this.
pub const SIDE_MIN: f32 = 320.0;
/// The grab strip centred on the divider's hairline.
pub const DIVIDER_W: f32 = nova_kit::controls::EDGE_HIT;
/// Good Company BRAND.md, "Side pane": under this window width the pane covers the chat and shows a back arrow (PC audit
/// ui-r1 row 1: at 720 the pane was 31 px beside a full chat, its tabs under the header's buttons).
pub const COVER_BELOW: f32 = 900.0;
/// The room kept between the pane's last tab and the header's first button.
const TABS_CLEAR: f32 = sp_4;

/// Where the divider rests this session, as the chat's share of the page's width; `None` until it is moved (then the
/// share the person saved, else [`pane_rest`]).
#[derive(Default, Clone, Copy)]
pub struct PaneSplit(pub Option<f32>);
impl gpui::Global for PaneSplit {}

/// A pane tab row as laid out: its left edge and the open tab's box (window px).
type TabRow = (f32, Option<(Tab, gpui::Bounds<gpui::Pixels>)>);

thread_local! {
    /// Each window's pane tab row as last laid out: its left edge and the open tab's box (window px).
    static TAB_DRAWN: std::cell::RefCell<std::collections::HashMap<String, TabRow>> = Default::default();
    /// The divider is held: the split follows the pointer until the button is up.
    static DIVIDER_HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The chat column's drawn width: it follows the pointer while held and glides (`ease::SELECT`) when the divider
    /// settles on a share or a double-click puts it back (Round 3 motion polish; it jumped before).
    static DRAWN_W: std::cell::RefCell<Option<nova_kit::motion::Tween>> = const { std::cell::RefCell::new(None) };
    /// Each window's pane header as its last frame measured it ([`Head`]). Keyed by window: two windows sharing one
    /// measure re-drew each other without end (ui-r3 #13, the two-chrome sweep).
    static HEADS: std::cell::RefCell<std::collections::HashMap<gpui::AnyWindowHandle, Head>> = std::cell::RefCell::new(Default::default());
    /// The next change of the split is a settle or a reset, so it glides; a drag or a window resize does not.
    static GLIDE_NEXT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Each window's pane as its last frame drew it, for [`close_shown`].
    static SHOWN: std::cell::RefCell<std::collections::HashMap<gpui::AnyWindowHandle, gpui::WeakEntity<PaneState>>> = std::cell::RefCell::new(Default::default());
    /// The pane was drawn shut: the next split slides it in from the right edge (`ease::DRAWER`).
    static PANE_SHUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The pane is sliding in ([`slide_in`]): its Preview waits for it to settle ([`pane_sliding`]).
    static SLIDING_IN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The pane each window drew open on its last frame: shut on this one, it slides out ([`slide_out`]).
    static DRAWN_OPEN: std::cell::RefCell<std::collections::HashMap<gpui::AnyWindowHandle, gpui::EntityId>> = std::cell::RefCell::new(Default::default());
    /// Each window's shut pane sliding out to the right edge, and its width as it was open, the chat widening on
    /// [`DRAWN_W`] behind it. Another pane on that window (another thread) ends it; another window never sees it.
    static SLIDING_OUT: std::cell::RefCell<std::collections::HashMap<gpui::AnyWindowHandle, (gpui::EntityId, f32)>> = std::cell::RefCell::new(Default::default());
    static PAGE_REDRAWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A pane header as its window's last frame measured it, in window CSS px.
#[derive(Clone, Copy, Default)]
struct Head {
    /// Where the first right-hand button began (`None` before it was drawn): the pane's tabs keep their words only
    /// where they end clear of it, on either chrome. A quarter-wide pane drew its tabs a frame
    /// late, a wide box round its one page): held as the distance from the page's right edge, where the buttons
    /// stand, so it holds the moment the pane's width changes.
    buttons_from_right: Option<f32>,
    /// The right-hand buttons' width, and the tabs' width as icons alone: the pane is never narrower than its header needs.
    buttons_w: f32,
    tabs_icons_w: f32,
    /// "Open in" at its icon alone (the header short of room), and its width with its words and without
    /// on the last frames they were drawn, so the tabs' fit counts the room its words would take back.
    open_in_icon: bool,
    open_in_w: (f32, f32),
}

fn head(window: &Window) -> Head {
    HEADS.with(|h| h.borrow().get(&window.window_handle()).copied().unwrap_or_default())
}

/// Changes `window`'s measure; true where `f` changed it.
fn set_head(window: &Window, f: impl FnOnce(&mut Head)) -> bool {
    HEADS.with(|h| {
        let mut h = h.borrow_mut();
        let e = h.entry(window.window_handle()).or_default();
        let was = *e;
        f(e);
        let now = *e;
        was.buttons_from_right.is_none() != now.buttons_from_right.is_none()
            || (was.buttons_from_right.unwrap_or(0.0) - now.buttons_from_right.unwrap_or(0.0)).abs() > 0.5
            || (was.buttons_w - now.buttons_w).abs() > 0.5
            || (was.tabs_icons_w - now.tabs_icons_w).abs() > 0.5
            || was.open_in_icon != now.open_in_icon
    })
}

/// The pane slides in when it opens: the chat column starts at the page's full width and eases to its split.
fn slide_in(window: &Window, cx: &App) {
    use nova_kit::motion::{self, ease, Tween};
    if !PANE_SHUT.with(|p| p.replace(false)) || cx.reduce_motion() || motion::resting() {
        return;
    }
    let (page_w, _) = page_span(window);
    let target = chat_w(window, cx);
    // Opened again while it slides out: it turns back from where it is.
    let from = match SLIDING_OUT.with_borrow_mut(|m| m.remove(&window.window_handle())) {
        Some(_) => DRAWN_W.with(|d| d.borrow().map(|tw| tw.value())).unwrap_or(page_w),
        None => page_w,
    };
    let mut tw = Tween::new(from.max(target));
    tw.to(target, ease::DRAWER.dur, ease::DRAWER.curve);
    DRAWN_W.with(|d| *d.borrow_mut() = Some(tw));
    SLIDING_IN.with(|s| s.set(true));
}

/// The pane `st` drawn shut this frame: if this window drew it open last frame, it starts sliding out to the right edge on
/// the drawer token, the chat column easing to the page's width behind it. The pane's width while it slides; `None`
/// once it is out (or at once under reduced motion, in a scene at rest, or where the pane covered the chat).
fn slide_out(st: &Entity<PaneState>, window: &mut Window, cx: &App) -> Option<f32> {
    use nova_kit::motion::{self, ease, Tween};
    let win = window.window_handle();
    let was_open = DRAWN_OPEN.with_borrow_mut(|m| m.remove(&win)) == Some(st.entity_id());
    if was_open {
        let (page_w, _) = page_span(window);
        let w = DRAWN_W.with(|d| d.borrow().map(|tw| tw.value()));
        match w.filter(|w| *w > 0.5 && *w < page_w - 0.5) {
            Some(w) if !cx.reduce_motion() && !motion::resting() => {
                let mut tw = Tween::new(w);
                tw.to(page_w, ease::DRAWER.dur, ease::DRAWER.curve);
                DRAWN_W.with(|d| *d.borrow_mut() = Some(tw));
                SLIDING_IN.with(|s| s.set(false));
                SLIDING_OUT.with_borrow_mut(|m| m.insert(win, (st.entity_id(), page_w - w)));
            }
            _ => {
                SLIDING_OUT.with_borrow_mut(|m| m.remove(&win));
            }
        }
    }
    let (of, pane_w) = SLIDING_OUT.with_borrow(|m| m.get(&win).copied())?;
    if of == st.entity_id() && DRAWN_W.with(|d| d.borrow().is_some_and(|tw| tw.active())) {
        window.request_animation_frame();
        return Some(pane_w);
    }
    // Out, or another thread's pane on this window: the chat's width starts afresh at its split the next time the pane
    // opens.
    SLIDING_OUT.with_borrow_mut(|m| m.remove(&win));
    DRAWN_W.with(|d| *d.borrow_mut() = None);
    None
}

/// Pane `st` drawn `open` this frame: open, it is this window's open pane; shut after it was drawn open, its width as it
/// slides out ([`slide_out`]).
fn pane_leaving(st: &Entity<PaneState>, open: bool, window: &mut Window, cx: &App) -> Option<f32> {
    if open {
        DRAWN_OPEN.with_borrow_mut(|m| m.insert(window.window_handle(), st.entity_id()));
        return None;
    }
    slide_out(st, window, cx)
}

/// The pane `st` is sliding in or out. Its Preview shows the pane's ground meanwhile: a web view made on the slide's
/// first frame stalled it, so a coding thread's first page arrived with no motion and jumped; one shown as the pane left
/// was moved by every frame of the slide.
pub fn pane_sliding(st: &Entity<PaneState>, window: &Window) -> bool {
    SLIDING_IN.with(|s| s.get()) || SLIDING_OUT.with_borrow(|m| m.get(&window.window_handle()).is_some_and(|(of, _)| *of == st.entity_id()))
}

/// The chat column's width to draw now: `target` at once while dragging, on first draw, on a resize and under reduced
/// motion; eased towards it after a settle or a reset.
fn drawn_w(target: f32, window: &mut Window, cx: &App) -> f32 {
    use nova_kit::motion::{self, ease, Tween};
    let glide = GLIDE_NEXT.with(|g| g.replace(false)) && !cx.reduce_motion();
    DRAWN_W.with(|d| {
        let mut d = d.borrow_mut();
        let tw = d.get_or_insert_with(|| Tween::new(target));
        if (tw.target() - target).abs() > 0.5 {
            match glide {
                true => tw.to(target, motion::dur(ease::SELECT.dur, motion::resting()), ease::SELECT.curve),
                false if !tw.active() || DIVIDER_HELD.with(|h| h.get()) => tw.set(target),
                // A glide under way keeps going to its new end.
                false => tw.to(target, motion::dur(ease::SELECT.dur, motion::resting()), ease::SELECT.curve),
            }
        }
        if tw.active() {
            window.request_animation_frame();
        } else if SLIDING_IN.with(|s| s.replace(false)) {
            // Settled: the next frame draws what waited for it.
            window.request_animation_frame();
        }
        tw.value()
    })
}

/// The share nearest `share` of [`SNAPS`].
pub fn snap(share: f32) -> f32 {
    SNAPS.into_iter().min_by(|a, b| (a - share).abs().total_cmp(&(b - share).abs())).unwrap_or(SNAPS[0])
}

/// Where a drag at `share` of a page `page_w` wide puts the divider: on a share when it is within [`SNAP_PULL`] px of
/// one, else under the pointer.
pub fn pull(share: f32, page_w: f32) -> f32 {
    let s = snap(share);
    if ((s - share) * page_w).abs() <= SNAP_PULL {
        s
    } else {
        share
    }
}

/// The widest the pane opens before it is dragged, never three quarters of a wide page: room for its four tabs and the
/// header's buttons; a wider page gives the rest to the chat.
pub const PANE_REST: f32 = 840.0;
/// A pane opened on Changes and the like usually took about 60% of the page; this is the share
/// of the page the pane first opens at. The chat keeps the larger part, since the run being read is the work; the
/// pane still holds a diff's code and its tabs with their words on a laptop.
pub const PANE_SHARE: f32 = 0.40;
/// The least the pane first opens at, so a diff's lines read on a small window; never more than half the page.
pub const PANE_MIN: f32 = 400.0;
/// The person's settings key for the pane's share of the page once they dragged it (`ui-settings.json`): one width
/// for every thread, read when the app starts.
pub const PANE_SHARE_KEY: &str = "settings.pane_share";

/// The pane's width when it first opens on a page `page_w` wide: [`PANE_SHARE`] of it, at least [`PANE_MIN`], at most
/// [`PANE_REST`] and never past half the page.
pub fn pane_rest(page_w: f32) -> f32 {
    (PANE_SHARE * page_w).clamp(PANE_MIN, PANE_REST).min(0.5 * page_w)
}

/// Drags the pane out to where it first opened before Nov 30 (the chat at [`CHAT_W`], or the pane at [`PANE_REST`] on a
/// wide page), for this session only: for tests and scenes about the pane's own header and content with that room.
pub fn widen_pane(window: &mut Window, cx: &mut App) {
    let page_w = page_span(window).0;
    if page_w > 0.0 {
        cx.set_global(PaneSplit(Some(CHAT_W.max(page_w - PANE_REST) / page_w)));
        window.refresh();
    }
}

/// The chat column's width on a page `page_w` wide with the divider at `share` (`None`: what leaves the pane
/// [`pane_rest`]), keeping both sides at least [`SIDE_MIN`] where the page has the room.
pub fn chat_w_at(share: Option<f32>, page_w: f32) -> f32 {
    let want = share.map_or(page_w - pane_rest(page_w), |s| s * page_w);
    if page_w < 2.0 * SIDE_MIN {
        return want.min(page_w);
    }
    want.clamp(SIDE_MIN, page_w - SIDE_MIN)
}

/// The page's width (the window beside the sidebar) and its left edge, in CSS px.
fn page_span(window: &Window) -> (f32, f32) {
    let left = if nova_kit::units::sidebar_shut() { 0.0 } else { nova_kit::units::sidebar_w() + 1.0 };
    (crate::chat::side::window_w(window) - left, left)
}

/// The window is under [`COVER_BELOW`]: the pane covers the chat.
pub fn covers(window: &Window) -> bool {
    crate::chat::side::window_w(window) < COVER_BELOW
}

/// The chat column's width beside a pane in this window, where the divider rests now; none where the pane covers it.
/// The chat gives way until the pane holds its header (its tabs as icons, then its buttons, clear of the window's
/// caption); where that leaves the chat under [`SIDE_MIN`], the pane covers it (PC audit ui-r1 rows 1 and 2).
pub fn chat_w(window: &Window, cx: &App) -> f32 {
    if covers(window) {
        return 0.0;
    }
    let page_w = page_span(window).0;
    let inset = nova_shell::chrome::active(cx).header_right_inset();
    let m = head(window);
    let head = TABS_LEFT + m.tabs_icons_w + TABS_CLEAR + m.buttons_w + inset;
    let room = page_w - head;
    if room < SIDE_MIN {
        return 0.0;
    }
    chat_w_at(split_share(cx), page_w).min(room)
}

/// Where the divider rests as the chat's share of the page: this session's drag, else the share the person saved.
fn split_share(cx: &App) -> Option<f32> {
    cx.try_global::<PaneSplit>().and_then(|p| p.0).or_else(saved_share)
}

/// The chat's share from the pane's share the person saved ([`PANE_SHARE_KEY`]), when it is one.
fn saved_share() -> Option<f32> {
    let pane = crate::pages::foundations::settings::get(PANE_SHARE_KEY)?.parse::<f32>().ok()?;
    (pane > 0.0 && pane < 1.0).then_some(1.0 - pane)
}

/// Saves the pane's share of the page for every thread from now on (`None`: forgets it).
fn save_share(chat_share: Option<f32>) {
    let pane = chat_share.map(|s| ((1.0 - s) * 1000.0).round() / 1000.0);
    crate::pages::foundations::settings::set(PANE_SHARE_KEY, &pane.map(|p| p.to_string()).unwrap_or_default());
}

/// The pane covers the chat: the window is narrow, or the chat would be too narrow beside the pane's header.
pub fn pane_covers(window: &Window, cx: &App) -> bool {
    chat_w(window, cx) <= 0.0
}

/// Lets go of the divider: it stays where it was let go; it only locks onto a share within [`SNAP_PULL`] while held.
/// The width the person leaves it at is kept (left at 25, it opens at 25 again): where it was let go is saved for
/// every thread.
fn settle(cx: &mut App) {
    if DIVIDER_HELD.with(|h| h.replace(false)) {
        if let Some(s) = cx.try_global::<PaneSplit>().and_then(|p| p.0) {
            save_share(Some(s));
        }
    }
}

/// More room where the chat and the panel meet the divider: the panel's tabs stand the kit's 24
/// off the divider (16 before), as the chat beside it does (`BESIDE_GUTTER`).
pub const TABS_LEFT: f32 = nova_kit::units::sp_12;

/// The split: the chat column `chat` beside the pane `pane`, with the divider on the pane's left hairline. Dragging it
/// follows the pointer and locks onto [`SNAPS`] within the pull; letting go leaves it there; a double-click puts it back.
fn split(chat: gpui::Div, pane: gpui::Div, window: &mut Window, cx: &mut App) -> gpui::Div {
    slide_in(window, cx);
    let target = chat_w(window, cx);
    let w = drawn_w(target, window, cx);
    // Too narrow for both: the pane alone, its back arrow the switch to the chat; no zero-wide chat column and
    // no divider left standing on the page's edge.
    if target <= 0.0 && w <= 0.5 {
        return div().size_full().relative().flex().flex_row().child(pane);
    }
    // Drag and move, M1: the kit's edge shows the divider moves (the line on hover and while held).
    let divider = nova_kit::controls::resize_edge("pane-divider", DIVIDER_HELD.with(|h| h.get()), window, cx)
        .absolute()
        .top_0()
        .bottom_0()
        .left(u(w - DIVIDER_W / 2.0))
        .on_mouse_down(gpui::MouseButton::Left, |ev, window, cx| {
            if ev.click_count >= 2 {
                DIVIDER_HELD.with(|h| h.set(false));
                GLIDE_NEXT.with(|g| g.set(true));
                cx.set_global(PaneSplit(None));
                save_share(None);
            } else {
                DIVIDER_HELD.with(|h| h.set(true));
            }
            cx.stop_propagation();
            window.refresh();
        });
    div()
        .size_full()
        .relative()
        .flex()
        .flex_row()
        .on_mouse_move(|ev, window, cx| {
            if !DIVIDER_HELD.with(|h| h.get()) {
                return;
            }
            if ev.pressed_button != Some(gpui::MouseButton::Left) {
                settle(cx);
                window.refresh();
                return;
            }
            let (page_w, left) = page_span(window);
            if page_w <= 0.0 {
                return;
            }
            let share = (f32::from(ev.position.x) / nova_kit::zoom() - left) / page_w;
            cx.set_global(PaneSplit(Some(pull(share, page_w))));
            window.refresh();
        })
        .on_mouse_up(gpui::MouseButton::Left, |_, window, cx| {
            settle(cx);
            window.refresh();
        })
        .child(chat.flex_none().w(u(w)).overflow_hidden().debug_selector(|| "pane-chat".into()))
        .child(pane)
        .child(divider)
}

/// The pane sliding out ([`slide_out`]): the chat column at its eased width and the pane beside it at the width it had
/// open, so the pane moves off the page's right edge (clipped there) instead of squeezing its content.
fn sliding_out(chat: gpui::Div, pane: gpui::Div, pane_w: f32) -> gpui::Div {
    let w = DRAWN_W.with(|d| d.borrow().map(|tw| tw.value())).unwrap_or_default();
    div()
        .size_full()
        .relative()
        .flex()
        .flex_row()
        .overflow_hidden()
        .child(chat.flex_none().w(u(w)).overflow_hidden().debug_selector(|| "pane-chat".into()))
        .child(pane.flex_none().w(u(pane_w)))
}

/// "signup-form" reads "Signup form" in the header.
pub fn title_of(thread: &str) -> String {
    let s = thread.replace('-', " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The header's grey part after the name: the channel, and the computer when the thread runs on another one.
pub fn on_computer(channel: &gpui::SharedString, computer: Option<&gpui::SharedString>) -> gpui::SharedString {
    match computer {
        Some(c) if channel.is_empty() => c.clone(),
        Some(c) => format!("{channel}{}{c}", nova_kit::typeface::SEP).into(),
        None => channel.clone(),
    }
}

/// A sample coding thread's title: its mark, its words, then the channel it runs under as "#name".
fn sample_title(channel: &str, thread: &str, own: Option<&'static str>, within: Option<f32>) -> HeaderTitle {
    HeaderTitle::Session { icon: own.unwrap_or("laptop"), name: title_of(thread).into(), sub: Some(nova_kit::typeface::channel_name(channel).into()), within, tile: crate::fixtures::sample_tile(thread).filter(|_| own.is_none()) }
}

/// The pane this window drew last, for a test that says what it held.
#[cfg(test)]
pub(crate) fn shown_pane(window: &Window) -> Option<Entity<PaneState>> {
    SHOWN.with_borrow(|m| m.get(&window.window_handle()).and_then(|st| st.upgrade()))
}

/// Shuts the pane this window draws beside its thread, as its close button does; `false` when none is open. A pane
/// lives in the window's keyed state, so one the last frame did not draw is gone.
pub fn close_shown(window: &mut Window, cx: &mut App) -> bool {
    let shown = SHOWN.with_borrow(|m| m.get(&window.window_handle()).and_then(|st| st.upgrade()));
    let Some(st) = shown.filter(|st| st.read(cx).open) else { return false };
    update(&st, window, cx, |s| s.open = false);
    true
}

/// Opens the Changes pane beside the thread this window draws, as the + menu's Changes does (the thread's panel
/// shows the plus and minus changes); `false` when the window draws no pane.
pub fn show_changes(window: &mut Window, cx: &mut App) -> bool {
    show_panel(super::panels::Panel::Changes, window, cx)
}

/// Opens panel `p` beside the thread this window draws, as the + menu's pick of it does (a side panel's row);
/// `false` when the window draws no pane.
pub fn show_panel(p: super::panels::Panel, window: &mut Window, cx: &mut App) -> bool {
    let shown = SHOWN.with_borrow(|m| m.get(&window.window_handle()).and_then(|st| st.upgrade()));
    let Some(st) = shown else { return false };
    update(&st, window, cx, |s| {
        if super::panels::showing(s) != Some(p) {
            super::panels::pick(s, p);
        }
    });
    true
}

/// The + menu of the pane this window draws, hung from `anchor` (the side panel's More); `false` when the window
/// draws no pane.
pub fn panels_menu(anchor: nova_kit::overlays::Rect, window: &mut Window, cx: &mut App) -> bool {
    let shown = SHOWN.with_borrow(|m| m.get(&window.window_handle()).and_then(|st| st.upgrade()));
    let Some(st) = shown else { return false };
    super::panels::menu(&st, anchor, nova_kit::overlays::Align::End, window, cx);
    true
}

pub fn coding(channel: &str, thread: &str, st: &Entity<PaneState>, ws: &dyn Workspace, window: &mut Window, cx: &mut App) -> Page {
    let t = cx.theme().clone();
    let s = tokens(cx);
    SHOWN.with_borrow_mut(|m| m.insert(window.window_handle(), st.downgrade()));
    super::panels::keep(st, cx);
    let (open, sample, real) = {
        let p = st.read(cx);
        (p.open, p.sample, p.real.as_ref().map(|r| (on_computer(&r.channel, r.computer.as_ref()), r.title.clone(), r.thread_id, r.tile.clone())))
    };
    // Where the thread came from, over its chat: the sample thread's, the store's, none for a channel's own file.
    let origin = match st.read(cx).real.as_ref() {
        Some(r) => Some(r.origin.clone()),
        None if sample && thread != channel => Some(super::origin::Origin::sample()),
        None => None,
    };
    // A coding session's title is Reason's (Reason 03): its mark and plain words on the bar's left,
    // inside the chat column beside an open pane.
    let within = open.then(|| chat_w(window, cx));
    // The icon the person gave the thread, else its project's tile (plan section 14), else where it runs
    // (the environment it runs on, always).
    let given = |key: &str, cx: &App| crate::pages::foundations::sidebar_menu::icon_of(key, cx);
    let (own, sample_own) = (real.as_ref().and_then(|(_, _, id, _)| given(&crate::real::thread_key(*id), cx)), given(thread, cx));
    let title = match &real {
        Some((c, name, id, tile)) => HeaderTitle::Session { icon: own.unwrap_or_else(|| nova_data::api(cx).map_or("laptop", |api| crate::computers::of_thread(&api, *id))), name: name.clone(), sub: (!c.is_empty()).then(|| c.clone()), within, tile: tile.clone().filter(|_| own.is_none()) },
        None if thread == channel => HeaderTitle::Channel(channel.to_string().into()),
        None => sample_title(channel, thread, sample_own, within),
    };
    // Covered by its pane (under COVER_BELOW) the chat has no column for its name: the pane's tabs take the header.
    let title = if open && pane_covers(window, cx) { HeaderTitle::Custom(div().into_any_element()) } else { title };
    // A stored thread's title can be interacted with: it renames in place.
    let from = st.read(cx).real.as_ref().and_then(|r| r.from.map(|l| (l, r.channel.clone(), r.computer.clone())));
    let title = match (title, &real) {
        // A Pilot's own DM keeps its name: the Pilot is renamed in Details.
        (HeaderTitle::Session { icon, name, sub, within, tile }, Some((_, _, id, _))) if !sample && crate::chat::pilot_dm(&crate::real::thread_key(*id), cx).is_none() => {
            HeaderTitle::Custom(session_head(*id, icon, tile, name, sub, from, within, window, cx))
        }
        (title, _) => title,
    };
    // The person's thread is the chat lane's thread view; the sample's is the reference transcript.
    let column: AnyElement = match &real {
        // A sample channel's own file: its own chat stays beside the pane, not the reference transcript.
        _ if sample && thread == channel => crate::chat::channel(channel, window, cx).body,
        // The sample coding thread is drawn by the same chat view as a person's (what is
        // reviewed is what runs; the hand-drawn reference transcript is gone).
        _ if sample => {
            crate::chat::coding(thread, origin.clone(), open, cx);
            crate::chat::channel(thread, window, cx).body
        }
        Some((_, _, id, _)) => {
            // BRAND.md 9 and 10: beside its pane the thread is a coding thread: runs closed, the model named in the
            // composer as plain text.
            let key = crate::real::thread_key(*id);
            crate::chat::coding(&key, origin.clone(), open, cx);
            crate::chat::channel(&key, window, cx).body
        }
        None => div().into_any_element(),
    };
    #[cfg(feature = "webview")]
    if !open {
        super::web::keep_only(st, None, cx);
    }
    if !open {
        PANE_SHUT.with(|p| p.set(true));
    }
    // Shut this frame after it was drawn open: it slides out at its own width while the chat widens behind it.
    let leaving = pane_leaving(st, open, window, cx);
    let key = match &real {
        Some((_, _, id, _)) if !sample => Some(crate::real::thread_key(*id)),
        _ if sample && thread != channel => Some(thread.to_string()),
        _ => None,
    }
    .filter(|k| crate::chat::pilot_dm(k, cx).is_none());
    let body = if open || leaving.is_some() {
        // Before the pane is built, so it knows it is sliding in.
        if open {
            slide_in(window, cx);
        }
        let pane = pane(st, ws, window, cx);
        // Where the thread runs (computer, channel, branch, state) reads under the chat box,
        // not in a bar over the chat.
        let chat = div().h_full().flex().flex_col().child(div().flex_1().min_h(px(0.)).relative().child(column));
        let side = div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .relative()
            .bg(s.pane)
            .border_l(hair(0.5))
            .border_color(t.hairline)
            .child(pane)
            // The tabs sit in the header row; the hairline continues up through it, as beside Details.
            .child(div().absolute().left(-hair(0.5)).top(u(-HEADER_H - 1.)).w(hair(0.5)).h(u(HEADER_H)).bg(t.hairline))
            .child(tabs(st, ws, window, cx))
            // The chat's Details toggle at its column's top right, as on every chat; the chat column
            // clips, so it hangs off the pane's left edge.
            .children(key.as_deref().filter(|_| !pane_covers(window, cx)).map(|k| {
                div()
                    .absolute()
                    .right(gpui::relative(1.))
                    .top(u(-HEADER_H - 1.))
                    .h(u(HEADER_H))
                    .pr(u(DETAILS_TOGGLE_INSET))
                    .flex()
                    .items_center()
                    .occlude()
                    .gap(u(4.))
                    .child(crate::chat::more_button(&crate::chat::thread(k, cx)))
                    .child({
                        // One side panel at a time: Details here puts the panel away.
                        let st = st.clone();
                        crate::chat::details_instead(&crate::chat::thread(k, cx), move |w, cx| update(&st, w, cx, |s| s.open = false))
                    })
                    // The + with them, as with the pane shut: in the pane's own header it took its tabs' room.
                    .child(super::panels::plus(st, nova_kit::overlays::Align::End, window, cx))
            }));
        match leaving {
            Some(pane_w) => sliding_out(chat, side, pane_w).into_any_element(),
            None => split(chat, side, window, cx).into_any_element(),
        }
    } else if (real.is_some() && !sample) || (sample && real.is_none() && thread != channel) {
        // Minimised, the thread gets the whole body back, as on its own page (T88: it kept the 429 column); the sample
        // thread too, so what is reviewed is what runs and its column is the coding thread's 800.
        div().size_full().relative().debug_selector(|| "pane-closed-chat".into()).child(column).into_any_element()
    } else {
        div().size_full().flex().justify_center().child(div().w(u(CHAT_W)).h_full().relative().child(column)).into_any_element()
    };
    if let Some(k) = key.as_deref() {
        let diff = match changes_of(st, ws, cx) {
            Some(Ok(all)) if !all.is_empty() => {
                let (_, plus, minus) = super::pr::totals(&all);
                Some((plus, minus))
            }
            _ => None,
        };
        let pr = super::pr::head(st, cx).filter(|h| h.tab.starts_with("PR")).map(|h| (h.tab, h.status));
        crate::chat::workspace(k, crate::chat::view::WorkspaceFacts { diff, pr }, cx);
    }
    let right = header_right(st, open, key.as_deref(), window, cx);
    // The code pane shut, a page or Details beside the thread takes the bar's right end with its head: the bar's
    // buttons stand left of it, over the chat, as in a DM.
    let lifted = match key.as_deref().filter(|_| !open) {
        Some(k) => {
            let v = crate::chat::thread(k, cx);
            let sides = v.read(cx).sides();
            if sides.is_empty() || v.read(cx).beside { 0.0 } else { crate::chat::side::widths(&sides, window, cx).1.iter().sum::<f32>() }
        }
        None => 0.0,
    };
    let right = if lifted > 0.0 { div().mr(u(lifted)).child(right).into_any_element() } else { right };
    Page { title, right: Some(right), body }
}

/// A stored thread's title in the top bar: its mark and words as Reason draws them, on a quiet hover wash;
/// pressed, the words become a one-line field right there (Return keeps the name, Escape leaves). `from`: the thread it
/// came from (its id), its name and the other computer it runs on, when that thread is listed.
#[allow(clippy::too_many_arguments)]
fn session_head(id: i64, glyph: &'static str, tile: Option<nova_kit::project_tile::ProjectTile>, name: gpui::SharedString, sub: Option<gpui::SharedString>, from: Option<(i64, gpui::SharedString, Option<gpui::SharedString>)>, within: Option<f32>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let slot = window.use_keyed_state(gpui::ElementId::Name(format!("session-title-edit-{id}").into()), cx, |_, _| None::<Entity<nova_kit::controls::TextArea>>);
    let problem = window.use_keyed_state(gpui::ElementId::Name(format!("session-title-problem-{id}").into()), cx, |_, _| None::<String>);
    if let Some(area) = slot.read(cx).clone() {
        return div()
            .debug_selector(|| "header-session-rename".into())
            .occlude()
            .h(u(TITLE_HIT_H))
            .w(u(TITLE_FIELD_W))
            .when_some(within, |d, w| d.max_w(u(w - 40.)))
            .px(u(sp_4))
            .flex()
            .items_center()
            .rounded_full()
            .bg(t.fill)
            .child(div().flex_1().min_w(px(0.)).child(area))
            .into_any_element();
    }
    let gid = gpui::ElementId::Name(format!("session-title-{id}").into());
    let hs = nova_kit::controls::hover_state(gid.clone(), window, cx);
    let h = nova_kit::controls::hover_mix(&hs, window, cx);
    // Where it came from is a press of its own, which opens it there; the words before it rename.
    let sub = if from.is_some() { None } else { sub };
    let title = div()
        .id(gid)
        .occlude()
        .h(u(TITLE_HIT_H))
        .min_w(px(0.))
        .when_some(within, |d, w| d.max_w(u(w - 24.)))
        // The words sit where they did: the wash reaches 8 past them.
        .ml(u(-sp_4))
        .px(u(sp_4))
        .flex()
        .items_center()
        .rounded_full()
        .bg(t.hover.opacity(h))
        .cursor_pointer()
        .on_hover(nova_kit::controls::fade_listener(hs))
        .on_click(move |_, window, cx| {
            // The thread's view is read when pressed, never made while the bar draws.
            let view = crate::chat::thread(&crate::real::thread_key(id), cx);
            crate::chat::details::start_session_rename(&view, slot.clone(), problem.clone(), window, cx)
        })
        .child(nova_shell::header::session_title(Some(glyph), tile, name, sub, None, &t));
    let Some((lead, words, computer)) = from else { return title.into_any_element() };
    let fid = gpui::ElementId::Name(format!("session-from-{id}").into());
    let fs = nova_kit::controls::hover_state(fid.clone(), window, cx);
    let fh = nova_kit::controls::hover_mix(&fs, window, cx);
    let role = nova_shell::header::SESSION_TITLE;
    div()
        .flex()
        .items_center()
        .min_w(px(0.))
        .when_some(within, |d, w| d.max_w(u(w - 24.)))
        .child(title)
        .child(
            div()
                .id(fid)
                .debug_selector(|| "header-session-from".into())
                .occlude()
                .flex_none()
                .h(u(TITLE_HIT_H))
                // Its wash starts where the title's ends, so its words stay where they stood after the title's.
                .ml(u(-sp_4))
                .px(u(sp_4))
                .flex()
                .items_center()
                .rounded_full()
                .bg(t.hover.opacity(fh))
                .cursor_pointer()
                .on_hover(nova_kit::controls::fade_listener(fs))
                .on_click(move |_, window, cx| open_from(lead, window, cx))
                .child(nova_kit::label(words, role, t.text3)),
        )
        .children(computer.map(|c| nova_kit::label(c, role, t.text3).flex_none()))
        .into_any_element()
}

/// Opens the thread a coding thread came from on the route its sidebar row opens (a channel's own), else as its page
/// (a Pilot's DM on its DM's route).
fn open_from(lead: i64, window: &mut Window, cx: &mut App) {
    let key: gpui::SharedString = crate::real::thread_key(lead).into();
    let listed = window.root::<crate::Nova>().flatten().and_then(|n| n.read(cx).model.sections.iter().flat_map(|s| &s.channels).find(|c| c.key == key).map(|c| c.route()));
    let route = listed.or_else(|| crate::chat::canonical(&nova_shell::Route::Channel(key.clone()), cx)).unwrap_or(nova_shell::Route::Channel(key));
    super::go(route, window, cx);
}

/// The title's press area: one control height; the field it becomes is this wide.
const TITLE_HIT_H: f32 = 28.0;
const TITLE_FIELD_W: f32 = 320.0;

/// A thread at work says so at its top right (nothing showed it was working there): its words shimmer, as a working
/// thread's row does; no sky eyes stand in for it.
fn working_word(st: &Entity<PaneState>, window: &mut Window, cx: &App) -> Option<AnyElement> {
    let working = st.read(cx).real.as_ref().is_some_and(|r| r.origin.status == Some(nova_shell::SessionStatus::Working));
    working.then(|| {
        let t = cx.theme();
        div()
            .debug_selector(|| "header-working".into())
            .flex_none()
            .mr(u(sp_4))
            .child(nova_kit::controls::shimmer_text("Working", nova_kit::typeface::Role::SECONDARY, t.text3, t.text1, true, window, cx))
            .into_any_element()
    })
}

/// Audit ui-r3 #13: a measured input of the tabs' fit changed (where the header's buttons begin, their width, the tabs'
/// width as icons, "Open in"'s words), so the page draws once more with it. The page is a cached view: an animation
/// frame or a window refresh draws it from its cache, so after the window shrank the tabs kept the last frame's fit (their
/// words) under the buttons ("Previe"). The root's notify reaches the page; it fires only on a change, never per frame.
fn redraw_page(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, cx| {
            if let Some(Some(root)) = window.root::<crate::Nova>() {
                root.update(cx, |_, cx| cx.notify());
            }
        });
    });
}

/// How many times the pane's tabs were laid out (a test counts them: one resize draws them at most twice, so a redraw
/// never loops).
pub fn tabs_renders() -> usize {
    PAGE_REDRAWS.with(|c| c.get())
}

/// The pane tabs, drawn over the header row from the pane's left edge.
fn tabs(st: &Entity<PaneState>, ws: &dyn Workspace, window: &mut Window, cx: &mut App) -> impl IntoElement {
    PAGE_REDRAWS.with(|c| c.set(c.get() + 1));
    let (tab, desktop, sample, browsing) = {
        let s = st.read(cx);
        let browsing = !s.sample && s.real.as_ref().is_some_and(|r| r.browser.is_some() || r.browser_running);
        (s.tab, s.remote_desktop, s.sample, browsing)
    };
    let changed = match changes_of(st, ws, cx) {
        Some(Ok(all)) if !all.is_empty() => Some(all.len()),
        _ => None,
    };
    let mut items: Vec<(Tab, gpui::SharedString, Option<usize>)> = super::pr::head(st, cx).map(|h| (Tab::Pr, h.tab, None)).into_iter().collect();
    items.extend([
        (Tab::Changes, "Changes".into(), changed),
        (Tab::Files, "Files".into(), None),
        (Tab::Terminal, "Terminal".into(), None),
        (Tab::Preview, "Preview".into(), None),
    ]);
    // Good Company BRAND.md 16: the panel's tabs are Changes, Files, Terminal, Preview, in that order, then the browser.
    // Browser hid in More while there was room: it stands in the row whenever the row fits
    // with "Open in" in words, and is the first to leave for More when it does not (never while it is open or browsing).
    let gap = super::widgets::PANE_TABS_GAP;
    let (page_w, page_left) = page_span(window);
    let row_left = page_left + chat_w(window, cx) + TABS_LEFT;
    let m = head(window);
    let ends_at = page_left + page_w - m.buttons_from_right.unwrap_or(0.0);
    let (full, bare) = m.open_in_w;
    let back = if m.open_in_icon && full > bare { full - bare } else { 0.0 };
    let row_w = |items: &[(Tab, gpui::SharedString, Option<usize>)], more: bool, words: bool, window: &Window| {
        items.iter().map(|(_, text, n)| super::widgets::pane_tab_w(text, *n, words, window)).sum::<f32>()
            + if more { gap + super::widgets::pane_tab_w("More", None, false, window) } else { 0.0 }
            + gap * items.len().saturating_sub(1) as f32
    };
    let mut more: Vec<(Tab, gpui::SharedString)> = Vec::new();
    {
        let s = st.read(cx);
        items.retain(|(w, text, _)| in_use(s, *w) || {
            more.push((*w, text.clone()));
            false
        });
    }
    items.push((Tab::Remote, if sample && desktop { "Desktop" } else { "Browser" }.into(), None));
    let fits = |items: &[(Tab, gpui::SharedString, Option<usize>)], more: bool, words: bool, window: &Window| {
        row_left + row_w(items, more, words, window) + TABS_CLEAR <= if words { ends_at - back } else { ends_at }
    };
    // It leaves only to keep the others' words, or where even the icons would not fit.
    let without = &items[..items.len() - 1];
    let leaves = !fits(&items, false, true, window) && (fits(without, true, true, window) || !fits(&items, false, false, window));
    // Not every tab shows, only what is open or in use. The browser stands in the row only while it is open or a
    // Pilot is browsing (or the sample's remote desktop runs); otherwise it waits under More.
    let in_use = tab == Tab::Remote || browsing || (sample && desktop);
    if !in_use || (tab != Tab::Remote && !browsing && leaves) {
        if let Some((w, text, _)) = items.pop() {
            more.push((w, text));
        }
    }
    // LAYOUT.md call 6 (tabs carry words, with room): short of room for every word, the
    // last tabs go to More, one at a time (never the open one), before any tab falls back to its icon.
    while items.len() > 1 && row_left + row_w(&items, true, true, window) + TABS_CLEAR > ends_at {
        // The browser a Pilot drives stays in the row while it runs.
        let Some(at) = items.iter().rposition(|(w, ..)| *w != tab && !(browsing && *w == Tab::Remote)) else { break };
        let (w, text, _) = items.remove(at);
        more.insert(0, (w, text));
    }
    // The words fit where the row, laid out with them, ends clear of the header's first button (last frame's).
    let natural = row_w(&items, !more.is_empty(), true, window);
    // No cut words in the header. Short of room, "Open in" goes to its icon first (after the project,
    // before the branch and the model under the box), then the tabs go to theirs; the fit is taken with "Open in"'s
    // words back, so the two never trade places frame to frame.
    let open_in_icon = row_left + natural + TABS_CLEAR > ends_at - back;
    if set_head(window, |h| h.open_in_icon = open_in_icon) {
        redraw_page(window, cx);
    }
    // One page alone shows as its icon, then the three dots: a row down to the open page alone is its icon (and
    // count) in a tight chip, then More.
    let alone = items.len() == 1 && !more.is_empty();
    let words = !alone && row_left + natural + TABS_CLEAR <= ends_at;
    let icons = row_w(&items, !more.is_empty(), false, window);
    if set_head(window, |h| h.tabs_icons_w = icons) {
        redraw_page(window, cx);
    }
    // Where not even the icons fit (a covered pane under a Windows caption at 720), the row keeps the open tab and the
    // rest go to More.
    if !words && row_left + icons + TABS_CLEAR > ends_at {
        let (kept, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut items).into_iter().partition(|(w, ..)| *w == tab);
        items = kept;
        more.splice(0..0, rest.into_iter().map(|(w, text, _)| (w, text)));
    }
    let mut row = div()
        .id("pane-tabs")
        .debug_selector(|| "pane-tabs".into())
        .absolute()
        .left(u(TABS_LEFT))
        .top(u(-HEADER_H - 1.))
        .h(u(HEADER_H))
        .flex()
        .items_center()
        .gap(u(gap))
        .occlude();
    // The tab highlight jumped: the open tab's fill is one highlight that travels to the
    // picked tab and morphs into its size as it lands (`motion::morph`, the sidebar's selection), under the tabs.
    // The open tab's box as the layout placed it last frame (text widths round there), else as measured here.
    let key = format!("pane-tabs-{:?}", window.window_handle().window_id());
    let drawn = TAB_DRAWN.with(|m| m.borrow().get(&key).and_then(|(row, t)| t.filter(|(w, _)| *w == tab).map(|(_, b)| (*row, b))));
    let mut x = 0.0;
    let mut want = None;
    for (which, text, count) in &items {
        let w = super::widgets::pane_tab_w(text, *count, words, window);
        if *which == tab {
            // The last frame's box only while it is this tab's size now: a tab that just took or dropped its word
            // (the pane's width changed) is measured here, so the highlight is never wider than the chip.
            let (l, w) = match drawn {
                Some((row, b)) if (f32::from(b.size.width) / nova_kit::zoom() - w).abs() < 1.0 => ((f32::from(b.left()) - row) / nova_kit::zoom(), f32::from(b.size.width) / nova_kit::zoom()),
                _ => (x, w),
            };
            want = Some(nova_kit::motion::morph::Shape::new(l, (HEADER_H - super::widgets::PANE_TAB_H) / 2.0, w, super::widgets::PANE_TAB_H, super::widgets::PANE_TAB_R));
        }
        x += w + gap;
    }
    if let Some(want) = want {
        let (a, b, tr) = nova_kit::motion::morph::track_with(&key, tab as u64, want, nova_kit::motion::ease::TAB, window, cx);
        let fill = tokens(cx).tab_selected;
        row = row.child(nova_kit::motion::morph::fill(a, b, tr, fill, window, cx).debug_selector(|| "pane-tab-glide".into()));
    }
    let k = key.clone();
    row = row.child(gpui::canvas(move |b, _, _| TAB_DRAWN.with(|m| m.borrow_mut().entry(k).or_default().0 = f32::from(b.left())), |_, _, _, _| {}).absolute().size_full());
    for (i, (which, text, count)) in items.into_iter().enumerate() {
        let st = st.clone();
        let el = pane_tab(
            gpui::ElementId::Name(format!("pane-tab-{i}").into()),
            &text,
            count,
            tab == which,
            words,
            // Files again (already on it) goes back to what the thread made (T52).
            move |w, cx| update(&st, w, cx, |s| {
                s.outputs_list |= which == Tab::Files && s.tab == Tab::Files;
                s.tab = which
            }),
            window,
            cx,
        );
        if tab != which {
            row = row.child(el);
            continue;
        }
        // The open tab's laid-out box, for the highlight; a change draws the page once more (never per frame).
        let (k, handle) = (key.clone(), window.window_handle());
        let probe = gpui::canvas(
            move |b, _, cx| {
                let moved = TAB_DRAWN.with(|m| {
                    let mut m = m.borrow_mut();
                    let e = m.entry(k).or_default();
                    let moved = e.1.is_none_or(|(w, was)| w != which || (was.left() - b.left()).abs() > gpui::px(0.01) || (was.size.width - b.size.width).abs() > gpui::px(0.01));
                    e.1 = Some((which, b));
                    moved
                });
                if moved {
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| {
                            if let Some(Some(root)) = window.root::<crate::Nova>() {
                                root.update(cx, |_, cx| cx.notify());
                            }
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        row = row.child(div().flex_none().relative().child(el).child(probe));
    }
    if !more.is_empty() {
        let slot = nova_kit::overlays::AnchorSlot::new();
        let (at, st) = (slot.clone(), st.clone());
        let (options, which): (Vec<gpui::SharedString>, Vec<Tab>) = more.into_iter().map(|(w, t)| (t, w)).unzip();
        let current = which.iter().position(|w| *w == tab);
        row = row.child(div().relative().child(slot.probe()).child(pane_tab(
            gpui::ElementId::Name("pane-tab-more".into()),
            "More",
            None,
            false,
            false,
            move |w, cx| {
                let Some(anchor) = at.rect(cx) else { return };
                let (st, which, options) = (st.clone(), which.clone(), options.clone());
                // Each row wears its tab's icon (09: "Browser" alone in a tight menu).
                let entries = options
                    .iter()
                    .enumerate()
                    .map(|(i, text)| {
                        let (st, which) = (st.clone(), which.clone());
                        let lead = nova_kit::overlays::Lead::Icon(super::widgets::tab_glyph(text).unwrap_or("layout"));
                        nova_kit::overlays::MenuEntry::Item(nova_kit::overlays::MenuItem::new(text.clone(), lead, text.clone()).on_select(move |w, cx| update(&st, w, cx, |s| s.tab = which[i])))
                    })
                    .collect();
                nova_kit::overlays::open_menu("pane-more", anchor, nova_kit::overlays::Placement::MENU, super::widgets::PANE_MORE_W, entries, current, None, w, cx);
            },
            window,
            cx,
        )));
    }
    row
}

/// "Open in" (Cursor), "Merge" and close; a reopen button while the pane is closed.
fn header_right(st: &Entity<PaneState>, open: bool, key: Option<&str>, window: &mut Window, cx: &mut App) -> AnyElement {
    let working = working_word(st, window, cx);
    if !open {
        let st = st.clone();
        return div()
            .flex()
            .items_center()
            .gap(u(4.))
            .children(working)
            .children(key.map(|k| crate::chat::more_button(&crate::chat::thread(k, cx))))
            .children(key.map(|k| crate::chat::pane_toggle(&crate::chat::thread(k, cx))))
            // Three buttons with distinct jobs; the </> reopen is gone, the + opens a panel. Then the side panel's toggle.
            .child(super::panels::plus(&st, nova_kit::overlays::Align::End, window, cx))
            .children(key.and_then(|k| crate::chat::side_toggle(&crate::chat::thread(k, cx), cx)))
            .into_any_element();
    }
    // On Windows the caption buttons take the header's right end: "Open in" shows its icon only,
    // so it stays clear of the pane tabs (with the label it covered "Browser"). It opens the
    // workspace folder in the system's file manager, the one place it can open today.
    // At a larger text size the tabs grow into the same room, so the label goes there too (201 at Large: Preview
    // ran under "Open in").
    let compact = nova_shell::chrome::active(cx) == Chrome::Win || nova_kit::typeface::text_scale() > 1.0 || head(window).open_in_icon;
    let (folder, merges) = {
        let p = st.read(cx);
        match &p.real {
            _ if p.sample => (super::DiskWorkspace::fixture().abs(""), true),
            Some(r) => (r.folder.clone(), r.worktree),
            None => (None, false),
        }
    };
    let shows_folder = folder.is_some();
    let slot = nova_kit::overlays::AnchorSlot::new();
    let at = slot.clone();
    let apps = super::open_in::apps(cx);
    let lead = apps.first().map_or("external", |a| a.icon);
    // "Open in" was a square outlined box beside the filled Merge pill. It is the family's
    // quiet pill now, as History and Ship are: same height, same outline; Merge stays the area's one filled button.
    let measure = gpui::canvas(
        move |b, window, _| {
            let w = f32::from(b.size.width) / nova_kit::zoom();
            set_head(window, |h| {
                let (full, bare) = h.open_in_w;
                h.open_in_w = if compact { (full, w) } else { (w, bare) };
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    let open_in = div()
        .id("pane-open-in-wrap")
        .debug_selector(|| "pane-open-in".into())
        .relative()
        .when(compact, |d| d.tooltip(nova_kit::overlays::Tooltip::text("Open in")))
        .child(slot.probe())
        .child(measure)
        .child(
            if compact { Button::new("pane-open-in", ButtonKind::Secondary).pill() } else { Button::frequent("pane-open-in", "Open in", ButtonKind::Secondary) }
                .icon(lead)
                .on_click(move |_, window, cx| {
                    let Some(anchor) = at.rect(cx) else { return };
                    let (folder, apps) = (folder.clone(), apps.clone());
                    super::open_in::open(anchor, &apps, folder, window, cx);
                }),
        );
    let close = {
        let st = st.clone();
        let glyph = if pane_covers(window, cx) { "arrow-left" } else { "x" };
        div().debug_selector(|| "pane-close".into()).child(Button::icon_only("pane-close", glyph).icon_size(crate::chat::HEADER_ICON).on_click(move |_, w, cx| update(&st, w, cx, |s| s.open = false)))
    };
    // Round 3 (T3 Code's adaptive CTA): Create PR, View PR or Merge as the thread's pull request stands.
    let cta = match &st.read(cx).real {
        Some(r) if !st.read(cx).sample => pr_cta(r.pr.as_deref(), r.pr_status.as_ref()),
        _ => Cta::Merge,
    };
    let real = st.read(cx).real.is_some();
    let (sel, button) = match cta {
        Cta::Merge => ("pane-merge", Button::primary("pane-merge", "Merge").when(real, |b| {
            let st = st.clone();
            b.on_click(move |_, _, cx| merge(&st, cx))
        })),
        Cta::Create => ("pane-create-pr", Button::primary("pane-create-pr", "Create PR").when(real, |b| {
            let st = st.clone();
            b.on_click(move |_, _, cx| super::code::ship(&st, cx))
        })),
        Cta::View => ("pane-view-pr", Button::primary("pane-view-pr", "View PR").when(real, |b| {
            let st = st.clone();
            b.on_click(move |_, w, cx| update(&st, w, cx, |s| s.tab = Tab::Pr))
        })),
    };
    let merge = div().debug_selector(move || sel.into()).child(button);
    // Where the buttons begin, for the tabs' fit on the next frame; a change draws once more.
    let probe = gpui::canvas(
        |b, window, cx| {
            let x = f32::from(b.left()) / nova_kit::zoom();
            let w = f32::from(b.size.width) / nova_kit::zoom();
            let (page_w, page_left) = page_span(window);
            if set_head(window, |h| {
                h.buttons_w = w;
                h.buttons_from_right = Some(page_left + page_w - x);
            }) {
                redraw_page(window, cx);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    div()
        .relative()
        .flex()
        .items_center()
        .child(probe)
        .children(working)
        .when(shows_folder, |d| d.child(open_in))
        .when(merges && st.read(cx).tab != Tab::Pr, |d| d.child(div().ml(u(BUTTON_GAP)).child(merge)))
        .child(div().ml(u(sp_4)).mr(u(-6.)).child(close))
        .into_any_element()
}

/// The header's one blue button, from the thread's pull request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cta {
    /// No pull request yet: Ship opens one (asking first).
    Create,
    /// A pull request that is not ready to land (a draft, a failed or running check, a conflict), or one already closed.
    View,
    /// An open pull request that can land now.
    Merge,
}

/// Which button the header shows (Round 3, T3 Code's adaptive CTA), from `thread_pr_status`'s last answer; before
/// the first answer, the session's own PR link decides.
pub fn pr_cta(pr: Option<&str>, status: Option<&nova_data::serde_json::Value>) -> Cta {
    let state = status.and_then(|v| v["state"].as_str());
    match (state, status) {
        (Some("open"), Some(v)) => {
            let count = |i: usize| v["checks"].get(i).and_then(|n| n.as_u64()).unwrap_or(0);
            let mergeable = v["mergeable"].as_str().is_some_and(|m| m.eq_ignore_ascii_case("mergeable"));
            if mergeable && count(1) == 0 && count(2) == 0 {
                Cta::Merge
            } else {
                Cta::View
            }
        }
        (Some("draft" | "merged" | "closed"), _) => Cta::View,
        (Some("none"), _) => Cta::Create,
        _ if pr.is_some_and(|p| !p.is_empty()) => Cta::View,
        _ => Cta::Create,
    }
}

/// Merge lands the thread's worktree (the project's gates first) and says how it went.
pub(super) fn merge(st: &Entity<PaneState>, cx: &mut App) {
    use nova_kit::overlays::{toast, Toast};
    let Some((api, id)) = st.read(cx).real.as_ref().map(|r| (r.api.clone(), r.thread_id)) else { return };
    cx.spawn(async move |cx| {
        let done = nova_data::seq_shell::rt::spawn(async move { api.worktree_merge(id).await }).await.unwrap_or_else(|e| Err(e.to_string()));
        let into = |v: &nova_data::serde_json::Value| v["into"].as_str().unwrap_or("its branch").to_string();
        let said = match done {
            Ok(v) => match v["outcome"].as_str().unwrap_or("") {
                "conflict" => Toast::warn("Merge stopped on conflicts"),
                "gate_failed" => Toast::warn("A gate failed, nothing merged"),
                "up_to_date" => Toast::done(format!("Already in {}", into(&v))),
                _ => Toast::done(format!("Merged into {}", into(&v))),
            },
            Err(e) => Toast::error(e),
        };
        cx.update(|cx| toast(said, cx));
    })
    .detach();
}

/// The pane body for the current tab.
fn pane(st: &Entity<PaneState>, ws: &dyn Workspace, window: &mut Window, cx: &mut App) -> AnyElement {
    let (tab, preview_of, desktop) = {
        let s = st.read(cx);
        (s.tab, s.preview, s.remote_desktop)
    };
    let settling = pane_sliding(st, window);
    // A webview lives only while the surface that opened it is shown; the Preview's waits on the ground while the pane
    // slides in or out.
    #[cfg(feature = "webview")]
    {
        let file = st.read(cx).file.clone();
        let browser_url = st.read(cx).browser_url.clone();
        let shown = match tab {
            Tab::Files => match super::data::Kind::of(&file) {
                super::data::Kind::Media => Some(format!("video:{file}")),
                super::data::Kind::Pdf => Some(format!("pdf:{file}")),
                super::data::Kind::Page if !st.read(cx).page_source => Some(format!("page:{file}")),
                _ => None,
            },
            Tab::Preview if preview_of != PreviewOf::Tool && !settling => Some("preview".to_string()),
            Tab::Remote => browser_url.as_ref().map(|u| format!("url:{u}")),
            _ => None,
        };
        super::web::keep_only(st, shown.as_deref(), cx);
    }
    let body: AnyElement = match tab {
        Tab::Pr => super::pr::view(st, ws, window, cx),
        Tab::Changes => code::changes(st, ws, window, cx),
        Tab::Preview => match preview_of {
            PreviewOf::Tool => preview::tool(st, window, cx),
            _ if settling => div().debug_selector(|| "preview-settling".into()).size_full().into_any_element(),
            _ => preview::web(st, window, cx),
        },
        Tab::Files => files::view(st, ws, window, cx),
        Tab::Terminal => terminal::view(st, window, cx),
        Tab::Remote if desktop => remote::desktop(st, window, cx),
        Tab::Remote if st.read(cx).browser_url.is_some() => remote::url_in_pane(st, window, cx),
        Tab::Remote => remote::browser_in_pane(st, window, cx),
    };
    div().size_full().flex().flex_col().overflow_hidden().child(body).into_any_element()
}

/// 212: the Lead DM with the browser beside it. The pane's toolbar takes the header row
/// (44 tall) and the page frame starts right under it.
pub fn dm_browser(name: &str, st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> Page {
    let t = cx.theme().clone();
    // The chat lane's own direct thread, on the sample and on a person's data alike: what a review sees is what runs
    // The scene stages the moment (`Moment::Browser212`).
    let dm = crate::chat::dm(name, window, cx);
    let column: AnyElement = dm.body;
    let win = nova_shell::chrome::active(cx) == Chrome::Win;
    let side = div()
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .relative()
        .debug_selector(|| "dm-browser-pane".into())
        .border_l(hair(0.5))
        .border_color(t.hairline)
        .child(div().absolute().left(-hair(0.5)).top(u(-HEADER_H - 1.)).w(hair(0.5)).h(u(DM_SEAM_H)).bg(t.hairline))
        .child(remote::browser_beside_dm(name, st, win, window, cx));
    let body = split(div().h_full().relative().child(column), side, window, cx);
    Page { title: over_chat(dm.title, chat_w(window, cx)), right: None, body: body.into_any_element() }
}

/// Beside the browser, the lead thread's top bar must not disappear: the browser reaches up
/// into the header row, so the DM's own top bar (a Pilot's pill that opens Details) centres over the chat column, not
/// the page. It was a plain name centred on the page, under the browser's toolbar.
pub fn over_chat(title: HeaderTitle, chat_w: f32) -> HeaderTitle {
    match title {
        _ if chat_w <= 0.0 => HeaderTitle::Custom(div().into_any_element()),
        // The header's title column starts 20 in: 20 less each side keeps the bar on the column's centre.
        HeaderTitle::Custom(e) => HeaderTitle::Custom(div().debug_selector(|| "dm-browser-title".into()).flex_none().w(u(chat_w - 40.)).h_full().child(e).into_any_element()),
        HeaderTitle::Plain(name) => HeaderTitle::Room { icon: "message-square", name, sub: None, within: Some(chat_w), tile: None },
        other => other,
    }
}

#[cfg(test)]
mod tests {

    /// Review of the Nov 28 shots (after-201): the sample coding thread's header names its channel "#site-launch".
    #[test]
    fn a_sample_threads_header_names_its_channel_with_its_hash() {
        match sample_title("site-launch", "signup-form", None, None) {
            HeaderTitle::Session { sub, .. } => assert_eq!(sub.as_deref(), Some("#site-launch")),
            _ => panic!("a coding thread's title is a session's"),
        }
    }

    use super::*;

    /// The five shares, the pull within 12 px, and both sides kept at 320 or more.
    #[test]
    fn the_divider_snaps_to_its_shares_and_keeps_both_sides() {
        assert_eq!(SNAPS, [0.33, 0.40, 0.50, 0.66, 0.75]);
        for (share, want) in [(0.0, 0.33), (0.36, 0.33), (0.37, 0.40), (0.44, 0.40), (0.46, 0.50), (0.6, 0.66), (0.71, 0.75), (1.0, 0.75)] {
            assert_eq!(snap(share), want, "{share}");
        }
        let page = 1200.0;
        assert_eq!(pull(0.5 + 11.0 / page, page), 0.5, "within the pull it locks");
        assert_eq!(pull(0.5 + 13.0 / page, page), 0.5 + 13.0 / page, "past it, under the pointer");
        // Contract change (the pane usually takes up about 60% of the page): it first opens
        // at 40% of the page, where it took all but the chat's 429.
        assert_eq!(chat_w_at(None, page), page - PANE_SHARE * page);
        // A wide page (a full screen beside the sidebar) opens the pane at its reading width, never three quarters.
        assert_eq!(chat_w_at(None, 2400.0), 2400.0 - PANE_REST);
        assert!(1.0 - chat_w_at(None, 1640.0) / 1640.0 < 0.6, "the pane well under three quarters of a full-screen page");
        assert_eq!(chat_w_at(Some(0.5), page), 600.0);
        assert_eq!(chat_w_at(Some(0.1), page), SIDE_MIN, "the chat keeps its least");
        assert_eq!(chat_w_at(Some(0.95), page), page - SIDE_MIN, "the pane keeps its least");
        assert_eq!(chat_w_at(Some(0.5), 500.0), 250.0, "a page narrower than both leasts splits as asked");
    }

    /// B5 (a coding thread's first page glitched, with no motion): the Preview's web view was made on
    /// the frame the pane began to slide in, which stalled that frame so the slide was over before the next. The pane
    /// slides in on its ground and the Preview comes once it has settled.
    #[gpui::test]
    fn the_preview_waits_for_the_pane_to_slide_in(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Thread("site-launch".into(), "signup-form".into()), nova_shell::Chrome::Mac));
        vcx.update(|_, cx| cx.set_reduce_motion(false));
        vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        };
        for _ in 0..3 {
            draw(vcx);
        }
        let st = vcx.update(|w, _| SHOWN.with_borrow(|m| m.get(&w.window_handle()).and_then(|s| s.upgrade()))).expect("the coding thread's pane");
        // Shut, then open on its Preview as a page's chip does.
        vcx.update(|_, cx| st.update(cx, |s, cx| {
            s.open = false;
            cx.notify();
        }));
        for _ in 0..3 {
            draw(vcx);
        }
        // The slide runs on the motion clock: pinned, a loaded machine cannot finish it before the first draw looks.
        let t0 = std::time::Instant::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        vcx.update(|_, cx| st.update(cx, |s, cx| {
            s.show(super::super::Open::Preview(PreviewOf::Desktop));
            s.open = true;
            cx.notify();
        }));
        draw(vcx);
        assert!(vcx.debug_bounds("preview-settling").is_some(), "the pane slides in on its ground");
        nova_kit::motion::set_virtual_now(Some(t0 + std::time::Duration::from_secs(2)));
        for _ in 0..3 {
            draw(vcx);
        }
        nova_kit::motion::set_virtual_now(None);
        assert!(vcx.debug_bounds("preview-settling").is_none(), "the Preview once the pane is in place");
    }

    /// Closing thread X's pane and opening thread Y within the slide drew X's pane sliding out over Y, and a second
    /// window drew it too: the slide was one for the whole program. It belongs to the window and the pane that left.
    #[gpui::test]
    fn a_pane_sliding_out_belongs_to_its_window_and_pane(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext as _;
        struct Host {
            st: Entity<PaneState>,
            leaving: Option<f32>,
        }
        impl gpui::Render for Host {
            fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                let open = self.st.read(cx).open;
                if open {
                    // The chat column beside the open pane, as the split draws it.
                    drawn_w(400.0, window, cx);
                }
                self.leaving = pane_leaving(&self.st, open, window, cx);
                div().size_full()
            }
        }
        cx.update(nova_kit::theme::init);
        let t0 = std::time::Instant::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        let x = cx.new(|_| PaneState::with(None, true));
        let y = cx.new(|_| {
            let mut s = PaneState::with(None, true);
            s.open = false;
            s
        });
        let (host, vcx) = cx.add_window_view(|_, _| Host { st: x.clone(), leaving: None });
        vcx.update(|_, cx| cx.set_reduce_motion(false));
        vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        };
        draw(vcx);
        assert_eq!(host.read_with(vcx, |h, _| h.leaving), None, "control: open, nothing leaves");
        vcx.update(|_, cx| x.update(cx, |s, _| s.open = false));
        draw(vcx);
        assert!(host.read_with(vcx, |h, _| h.leaving).is_some(), "control: thread X's pane shut, it slides out");

        // A second window, its pane shut all along, has no pane leaving.
        let other = vcx.update(|_, cx| cx.open_window(gpui::WindowOptions::default(), |_, cx| cx.new(|_| Host { st: y.clone(), leaving: None })).unwrap());
        let in_other = vcx.update(|_, cx| {
            cx.update_window(other.into(), |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            })
            .unwrap();
            other.update(cx, |h, _, _| h.leaving).unwrap()
        });
        assert_eq!(in_other, None, "another window draws no pane sliding out");

        // Thread Y, its pane shut, on this window within the slide: X's pane does not slide out over it.
        host.update(vcx, |h, cx| {
            h.st = y.clone();
            cx.notify();
        });
        draw(vcx);
        assert_eq!(host.read_with(vcx, |h, _| h.leaving), None, "thread Y draws no pane of thread X sliding out");
        nova_kit::motion::set_virtual_now(None);
    }

    /// The pane sliding out drew its Preview again on every frame of the slide, showing the native web view and moving
    /// it with the pane. It slides out on its ground, as it slides in.
    #[gpui::test]
    fn the_preview_slides_out_on_its_ground(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Thread("site-launch".into(), "signup-form".into()), nova_shell::Chrome::Mac));
        vcx.update(|_, cx| cx.set_reduce_motion(false));
        vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        };
        let t0 = std::time::Instant::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        for _ in 0..3 {
            draw(vcx);
        }
        let st = vcx.update(|w, _| SHOWN.with_borrow(|m| m.get(&w.window_handle()).and_then(|s| s.upgrade()))).expect("the coding thread's pane");
        vcx.update(|_, cx| st.update(cx, |s, cx| {
            s.show(super::super::Open::Preview(PreviewOf::Desktop));
            s.open = true;
            cx.notify();
        }));
        let t1 = t0 + std::time::Duration::from_secs(2);
        nova_kit::motion::set_virtual_now(Some(t1));
        for _ in 0..3 {
            draw(vcx);
        }
        assert!(vcx.debug_bounds("preview-settling").is_none(), "control: in place, the Preview itself");
        vcx.update(|_, cx| st.update(cx, |s, cx| {
            s.open = false;
            cx.notify();
        }));
        draw(vcx);
        nova_kit::motion::set_virtual_now(Some(t1 + nova_kit::motion::ease::DRAWER.dur / 2));
        draw(vcx);
        assert!(vcx.debug_bounds("pane-chat").is_some(), "control: half way, the pane is sliding out");
        assert!(vcx.debug_bounds("preview-settling").is_some(), "it slides out on its ground, the Preview not drawn again as it goes");
        nova_kit::motion::set_virtual_now(Some(t1 + std::time::Duration::from_secs(2)));
        for _ in 0..3 {
            draw(vcx);
        }
        nova_kit::motion::set_virtual_now(None);
        assert!(vcx.debug_bounds("pane-chat").is_none(), "out, nothing of it is left");
    }

    #[test]
    fn thread_titles_read_as_sentences() {
        assert_eq!(title_of("signup-form"), "Signup form");
        assert_eq!(title_of(""), "");
    }
}

#[cfg(test)]
mod cta_tests {
    use super::{pr_cta, Cta};
    use nova_data::serde_json::json;

    /// Round 3 (T3 Code's adaptive CTA): no pull request offers Create PR, one that can land offers Merge, and one
    /// that cannot yet (a draft, a failed or running check, a conflict) or that is closed offers View PR.
    #[test]
    fn the_header_button_follows_the_pull_request() {
        assert_eq!(pr_cta(None, None), Cta::Create, "nothing read yet and no PR");
        assert_eq!(pr_cta(None, Some(&json!({ "state": "none" }))), Cta::Create);
        assert_eq!(pr_cta(Some("https://github.com/o/r/pull/7"), None), Cta::View, "the session's PR before gh answers");
        let open = |mergeable: &str, failed: u64, pending: u64| json!({ "state": "open", "mergeable": mergeable, "checks": [3, failed, pending] });
        assert_eq!(pr_cta(None, Some(&open("MERGEABLE", 0, 0))), Cta::Merge);
        assert_eq!(pr_cta(None, Some(&open("MERGEABLE", 1, 0))), Cta::View, "a failed check");
        assert_eq!(pr_cta(None, Some(&open("MERGEABLE", 0, 2))), Cta::View, "checks still running");
        assert_eq!(pr_cta(None, Some(&open("CONFLICTING", 0, 0))), Cta::View, "a conflict");
        for state in ["draft", "merged", "closed"] {
            assert_eq!(pr_cta(None, Some(&json!({ "state": state }))), Cta::View, "{state}");
        }
        assert_eq!(pr_cta(None, Some(&json!({ "state": "unknown", "why": "gh is not signed in" }))), Cta::Create);
    }
}

/// Whatever is open or in use shows: Terminal stands in the row while it is open or a
/// shell runs or ran in it, Preview while it is open or a page is loaded; otherwise each waits under More. The sample
/// thread has both. Every other tab stands (the browser has its own rule in [`tabs`]).
pub(crate) fn in_use(s: &PaneState, which: Tab) -> bool {
    if s.tab == which || s.sample {
        return true;
    }
    match which {
        #[cfg(feature = "terminal")]
        Tab::Terminal => !s.ran.is_empty() || s.live.is_some(),
        #[cfg(not(feature = "terminal"))]
        Tab::Terminal => !s.ran.is_empty(),
        Tab::Preview => s.real.as_ref().is_some_and(|r| r.page.is_some()),
        _ => true,
    }
}
