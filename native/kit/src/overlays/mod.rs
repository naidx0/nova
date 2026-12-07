//! Overlays: one layer above the app for popovers anchored to a trigger, modal sheets, menus, the
//! toast stack and tooltips (COMPONENTS D; screens 002 to 013).
//!
//! The app draws [`layer`] as the last child of its root, over the page. One popover or sheet is
//! open at a time, except that a popover can stack over a modal (1032); opening one takes the keyboard (Escape closes it, keys go to its
//! handler first) and closing it gives focus back to whatever had it. Positions are CSS pixels in
//! the layer's own space (the app content), so the same numbers work in the window and in the
//! offscreen scene renders. See native/README.md "Overlays" for the API in short.

mod button;
pub mod context;
mod layer;
pub mod glyphs;
pub mod input;
pub mod menu;
pub mod place;
pub mod toast;
pub mod tooltip;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{canvas, AnyElement, App, AppContext, Bounds, Entity, FocusHandle, Global, IntoElement, KeyDownEvent, Pixels, SharedString, Styled, Window};

pub use button::GlyphButton;
pub use glyphs::glyph;
pub use layer::{drawing_ghost, fold_fade, presented, OverlayLayer, FADE_H};
pub use menu::{Lead, Menu, MenuEntry, MenuItem, SubList};
pub use place::{Align, Placement, Rect, Side};
pub use toast::{Toast, ToastKind};
pub use tooltip::{KitTooltip, Tooltip};

/// Renders an overlay's content each frame.
pub type Content = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;
/// A popover's size (CSS px) read when it is first drawn, so it is placed and shown in that frame.
pub type Size = Rc<dyn Fn(&App) -> (f32, f32)>;
/// Gets each key press while the overlay is open; returns true when it used the key.
pub type KeyHandler = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App) -> bool>;
/// Runs once when the overlay closes, for any reason.
pub type OnClose = Rc<dyn Fn(&mut Window, &mut App)>;

/// What an open overlay is.
#[derive(Clone)]
pub enum Kind {
    /// A surface next to `anchor` (layer CSS px), placed by [`place::place_cut`]. The layer draws the
    /// popover surface (radius 12, raised fill, 0.5 px outline, popover shadow); the content sets
    /// its own width and padding.
    Popover { anchor: Rect, placement: Placement },
    /// A modal panel `width` wide, `top` from the layer's top, centred, over the scrim (006, 007).
    Sheet { top: f32, width: f32 },
    /// The content fills the layer itself (no surface, no scrim); clicks outside it still close.
    Free,
}

/// An overlay to open: id, kind, content, and optional key and close handlers.
#[derive(Clone)]
pub struct Overlay {
    pub id: SharedString,
    pub kind: Kind,
    pub content: Content,
    pub on_key: Option<KeyHandler>,
    pub on_close: Option<OnClose>,
    /// Runs once the overlay is no longer drawn (after any close fade-out finishes), to release GPU resources.
    pub on_gone: Option<OnClose>,
    /// Where focus goes when it closes; `None` = whatever had focus when it opened.
    pub restore: Option<FocusHandle>,
    /// Gets typed text (key presses, IME commits, Unicode input) while it is open.
    pub on_text: Option<crate::controls::text_sink::OnText>,
    /// A popover's trigger, re-read every frame: the popover hangs from where the trigger is drawn now, not where
    /// the caller guessed it was (687: a popover opened before its trigger's first draw, or a window resized).
    pub follow: Option<AnchorSlot>,
    /// The popover's size when its caller knows it (a menu's rows): placed and shown on its first frame instead of
    /// one measuring frame later (the + menu lagged a frame).
    pub size: Option<Size>,
}

impl Overlay {
    pub fn popover(
        id: impl Into<SharedString>,
        anchor: Rect,
        placement: Placement,
        content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self { id: id.into(), kind: Kind::Popover { anchor, placement }, content: Rc::new(content), on_key: None, on_close: None, on_gone: None, restore: None, on_text: None, follow: None, size: None }
    }
    pub fn sheet(id: impl Into<SharedString>, top: f32, width: f32, content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        Self { id: id.into(), kind: Kind::Sheet { top, width }, content: Rc::new(content), on_key: None, on_close: None, on_gone: None, restore: None, on_text: None, follow: None, size: None }
    }
    pub fn on_key(mut self, f: impl Fn(&KeyDownEvent, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_key = Some(Rc::new(f));
        self
    }
    pub fn on_close(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(f));
        self
    }
    pub fn on_gone(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_gone = Some(Rc::new(f));
        self
    }
    /// Typed text goes to `f` (a query field inside the overlay); its key handler leaves printable
    /// keys alone ([`crate::controls::text_sink::is_typing`]).
    pub fn on_text(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_text = Some(Rc::new(f));
        self
    }
    /// Hangs the popover from the trigger `slot` records (`trigger.child(slot.probe())`) once it has been drawn;
    /// the popover's `anchor` is used until then.
    /// The popover's size, read on its first frame (see [`Overlay::size`]).
    pub fn sized(mut self, f: impl Fn(&App) -> (f32, f32) + 'static) -> Self {
        self.size = Some(Rc::new(f));
        self
    }
    pub fn follow(mut self, slot: AnchorSlot) -> Self {
        self.follow = Some(slot);
        self
    }
    /// Returns focus to `h` on close (the composer's text, a select's trigger).
    pub fn restore_to(mut self, h: FocusHandle) -> Self {
        self.restore = Some(h);
        self
    }
}

struct Host(Entity<OverlayLayer>);
impl Global for Host {}

/// The layer entity (created on first use). The root view renders it over the page.
pub fn layer(cx: &mut App) -> Entity<OverlayLayer> {
    if let Some(h) = cx.try_global::<Host>() {
        return h.0.clone();
    }
    let e = cx.new(OverlayLayer::new);
    cx.set_global(Host(e.clone()));
    e
}

/// Runs `f` on `owner` as each next frame of `window` starts to draw, the last frame drawn still on the window, while
/// `owner` lives. The layer draws on every frame, so a control inside a cached view is checked on every frame too.
pub fn each_frame<T: 'static>(owner: gpui::WeakEntity<T>, window: &Window, f: impl Fn(&mut T, &Window) + 'static) {
    layer::hook(window.window_handle(), Box::new(move |window, cx| owner.update(cx, |t, _| f(t, window)).is_ok()));
}

/// A native child view (a web view) paints over everything GPUI draws, so it must hide while an overlay is drawn over
/// its place. As each frame of `window` starts to draw, `hide` hears whether an open sheet, card, menu or popover (or
/// one still fading out) is over `place()` (window pixels, none while it has no place); the watch ends once `hide`
/// answers false.
pub fn under_overlays(window: &Window, place: impl Fn() -> Option<Bounds<Pixels>> + 'static, hide: impl Fn(bool) -> bool + 'static) {
    layer::hook(window.window_handle(), Box::new(move |_, _| hide(place().is_some_and(layer::covers))));
}

thread_local! {
    /// Counts opens: the root view closes, on a route change, only overlays opened before it.
    static OPENS: Cell<u64> = const { Cell::new(0) };
    static OPEN_AT: Cell<u64> = const { Cell::new(0) };
}

/// Set as each overlay opens, so a page hears it through [`on_open`].
struct Opened;
impl Global for Opened {}

/// Runs `f` on the view as each overlay (a sheet, the search palette, a menu, a picker) opens, before the layer draws
/// it: a page closes its own transient popovers here (hover cards, tooltips it holds, reaction pickers), fading out
/// on their close curve, so nothing it draws stands over the overlay. The layer paints over them in
/// any case ([`PRIORITY`]).
pub fn on_open<V: 'static>(cx: &mut gpui::Context<V>, f: impl Fn(&mut V, &mut gpui::Context<V>) + 'static) -> gpui::Subscription {
    cx.observe_global::<Opened>(move |v, cx| f(v, cx))
}

/// How many overlays have been opened so far.
pub fn opens() -> u64 {
    OPENS.with(|c| c.get())
}

/// Which open (see [`opens`]) the overlay showing now was; 0 when none is open.
pub fn open_serial(cx: &mut App) -> u64 {
    if open_id(cx).is_some() {
        OPEN_AT.with(|c| c.get())
    } else {
        0
    }
}

/// Opens `overlay`, closing any other one first, except that a popover (a select, a menu) stacks over an open modal
/// (a sheet or a free card) instead of closing it (1032). Takes focus as the layer draws next (unless something else takes it
/// first, as a prompt's field does) and remembers who had it.
pub fn open(overlay: Overlay, window: &mut Window, cx: &mut App) {
    let l = layer(cx);
    let stacks = matches!(overlay.kind, Kind::Popover { .. });
    // Closes from the top down: a popover over a modal goes, then the modal too unless the new one stacks over it.
    while let Some(modal) = l.read(cx).top_is_modal() {
        if modal && stacks {
            break;
        }
        close(window, cx);
    }
    push(l, overlay, window, cx);
}

/// Opens `overlay` over whatever is open, closing nothing: a dialog opened from inside a modal (Add provider in the
/// Settings sheet) stacks over it, and closing the dialog brings the modal back on top as it was.
pub fn open_over(overlay: Overlay, window: &mut Window, cx: &mut App) {
    push(layer(cx), overlay, window, cx);
}

/// Puts `overlay` on top of the layer `l`, over whatever is still open there.
fn push(l: Entity<OverlayLayer>, overlay: Overlay, window: &mut Window, cx: &mut App) {
    let n = OPENS.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    OPEN_AT.with(|c| c.set(n));
    // The page hears it before the layer draws the overlay: it closes its own popovers ([`on_open`]).
    cx.set_global(Opened);
    let now = window.focused(cx);
    let restore = overlay.restore.clone().or_else(|| now.clone());
    let gone = l.update(cx, |l, cx| {
        let gone = l.set_open(overlay, restore, cx.reduce_motion());
        l.focus_after = Some(now);
        cx.notify();
        gone
    });
    if let Some(f) = gone {
        f(window, cx);
    }
}

/// Closes the top popover or sheet (if any), runs its close handler and returns focus; a modal under a popover is
/// then on top again.
pub fn close(window: &mut Window, cx: &mut App) {
    let l = layer(cx);
    let Some(closed) = l.update(cx, |l, cx| {
        cx.notify();
        l.take_open(cx.reduce_motion())
    }) else {
        return;
    };
    if let Some(f) = closed.on_close {
        f(window, cx);
    }
    if let Some(f) = closed.on_gone {
        f(window, cx);
    }
    if let Some(h) = closed.restore {
        window.focus(&h, cx);
    }
}

/// The layer's deferred priority: it paints after every popover a page draws deferred over itself (hover cards 1,
/// reaction pickers and composer menus 2, held tooltips 3, the quote bar 9), so an overlay is never under one.
pub const PRIORITY: usize = crate::units::layer::OVERLAY;

/// The id of the open overlay.
pub fn open_id(cx: &mut App) -> Option<SharedString> {
    layer(cx).read(cx).open_id()
}

/// Whether `id` is open, on top or as the modal under a popover.
pub fn is_open(id: &str, cx: &mut App) -> bool {
    layer(cx).read(cx).holds(id)
}

/// [`is_open`], read where the app is borrowed (a cached part's key, its build): no layer yet, nothing is open.
pub fn shows(id: &str, cx: &App) -> bool {
    cx.try_global::<Host>().is_some_and(|h| h.0.read(cx).holds(id))
}

/// Opens a menu popover at `anchor` that the keyboard drives (arrows move, Enter picks, Right and
/// Left open and close a submenu, Escape closes) and that returns focus on close (to `restore`, or
/// whatever had focus). Every popup in the app goes through here or [`open`], never an ad-hoc
/// `deferred(anchored())`, so Escape, keys and focus return work everywhere.
#[allow(clippy::too_many_arguments)] // public popup API, one positional arg per option
pub fn open_menu(
    id: impl Into<SharedString>,
    anchor: Rect,
    placement: Placement,
    width: f32,
    entries: Vec<MenuEntry>,
    highlight: Option<usize>,
    restore: Option<FocusHandle>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Menu> {
    let id = id.into();
    let menu = cx.new(|_| {
        let mut m = Menu::new(id.clone(), width, entries);
        m.highlighted = highlight;
        m
    });
    let (view, keys) = (menu.clone(), menu.clone());
    let sized = menu.clone();
    let mut o = Overlay::popover(id, anchor, placement, move |w, cx| menu::render(&view, w, cx).into_any_element())
        .on_key(move |ev, w, cx| menu::handle_key(&keys, ev, w, cx))
        .sized(move |cx| menu::size(sized.read(cx)));
    if let Some(h) = restore {
        o = o.restore_to(h);
    }
    open(o, window, cx);
    menu
}

/// A select's option list under its trigger: one row per option, a check on the current one,
/// highlighted so Enter keeps it. `on_pick` gets the chosen index. For settings selects, row menus
/// ("...") and pickers: pass the trigger's [`AnchorSlot`] rectangle.
pub fn open_select(
    id: impl Into<SharedString>,
    anchor: Rect,
    options: Vec<SharedString>,
    current: Option<usize>,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Menu> {
    let pick = Rc::new(on_pick);
    let entries = options
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            let pick = pick.clone();
            let lead = if current == Some(i) { Lead::Icon("check") } else { Lead::None };
            MenuEntry::Item(MenuItem::new(format!("opt{i}"), lead, text).on_select(move |w, cx| pick(i, w, cx)))
        })
        .collect();
    let width = anchor.w.max(180.0);
    open_menu(id, anchor, Placement::new(Side::Bottom, Align::Start).gap(4.0), width, entries, current, None, window, cx)
}

/// Shows a toast (bottom right; see [`toast`] for timing).
pub fn toast(t: Toast, cx: &mut App) {
    layer(cx).update(cx, |l, cx| {
        l.toasts.push(t);
        cx.notify();
    });
}

/// Starts the exit of every toast of one of `kinds` (a route change clears errors and warnings).
pub fn clear_toasts(kinds: &[ToastKind], cx: &mut App) {
    let l = layer(cx);
    l.update(cx, |l, cx| {
        l.toasts.clear_kinds_at(crate::motion::now(), kinds);
        cx.notify();
    });
}

/// Dismisses a toast by id.
pub fn dismiss_toast(id: u64, cx: &mut App) {
    layer(cx).update(cx, |l, cx| {
        l.toasts.dismiss(id);
        cx.notify();
    });
}

/// Scenes: pushes `t` born `age` ago on the motion clock, so a frozen render draws it mid-motion.
/// Call after [`settle`], which rewrites every toast's birth.
pub fn toast_ago(t: Toast, age: Duration, cx: &mut App) -> u64 {
    layer(cx).update(cx, |l, cx| {
        let id = l.toasts.push_at(crate::motion::now() - age, t);
        cx.notify();
        id
    })
}

/// Scenes: starts `id`'s exit `age` ago on the motion clock (a frozen render draws it mid-exit).
pub fn dismiss_ago(id: u64, age: Duration, cx: &mut App) {
    layer(cx).update(cx, |l, cx| {
        l.toasts.dismiss_at(crate::motion::now() - age, id);
        cx.notify();
    });
}

/// Closes every open layer, top first (a popover, then the modal under it), each with its close handler.
pub fn close_all(window: &mut Window, cx: &mut App) {
    while open_id(cx).is_some() {
        close(window, cx);
    }
}

/// Closes any overlay and clears the toasts (a scene starting from nothing).
pub fn reset(window: &mut Window, cx: &mut App) {
    close_all(window, cx);
    layer(cx).update(cx, |l, cx| {
        l.toasts = toast::ToastStack::default();
        cx.notify();
    });
}

/// Scenes: drop the enter animations so a frozen clock draws everything at rest.
pub fn settle(cx: &mut App) {
    layer(cx).update(cx, |l, cx| {
        l.settle();
        cx.notify();
    });
}

/// Where the open popover sits (layer CSS px) once placed, and its side. Submenus use it to open
/// beside their menu on whichever side has room.
pub fn placed(cx: &mut App) -> Option<(Rect, Side)> {
    let _ = cx;
    layer::placed()
}

/// The layer's size in CSS px (the app content area).
pub fn layer_size(cx: &mut App) -> (f32, f32) {
    let _ = cx;
    layer::size_css()
}

/// The root view tells the layer its size (CSS px) every frame, so an overlay opened before the
/// layer first paints (a scene staged in its first frame) is placed right.
pub fn set_layer_size(w: f32, h: f32) {
    layer::set_hint(w, h);
}

/// The size the root view told the layer this frame (CSS px): unlike [`layer_size`], which is the
/// last paint's, never a frame behind a resize, so a page laid out by the window's width reads it.
pub fn root_size() -> (f32, f32) {
    layer::hint()
}

/// Converts window bounds (from an element's prepaint) to the layer's CSS px.
pub fn to_layer(b: Bounds<Pixels>, cx: &mut App) -> Rect {
    let _ = cx;
    layer::to_layer(b)
}

/// Remembers where a trigger was drawn so a popover can anchor to it:
/// `trigger.child(slot.probe())`, then `slot.rect(cx)` in the click handler.
#[derive(Clone, Default)]
pub struct AnchorSlot(Rc<Cell<Option<Bounds<Pixels>>>>);

impl AnchorSlot {
    pub fn new() -> Self {
        Self::default()
    }
    /// An empty element covering its parent (put it in a `relative` trigger) that records the
    /// parent's bounds every frame.
    pub fn probe(&self) -> impl IntoElement {
        let cell = self.0.clone();
        canvas(move |b, _, _| cell.set(Some(b)), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
    }
    /// The trigger in window pixels, for hit tests against a mouse event.
    pub fn pixels(&self) -> Option<Bounds<Pixels>> {
        self.0.get()
    }

    /// The trigger in layer CSS px; `None` before it was first drawn.
    pub fn rect(&self, cx: &mut App) -> Option<Rect> {
        self.0.get().map(|b| to_layer(b, cx))
    }
}
