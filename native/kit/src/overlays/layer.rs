//! The overlay layer view: the open popover or sheet (with its click-away catcher or scrim), the
//! toast stack, focus and the measuring that placement needs.

use std::cell::Cell;
use std::time::Instant;

use gpui::{
    canvas, div, prelude::FluentBuilder, Bounds, Context, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Render, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::place::{place_cut, Rect, Side};
use super::toast::{self, ToastStack};
use super::{Kind, OnClose, Overlay};
use crate::controls::popover;
use crate::motion;
use crate::motion::present::{self, Appear, Presence, Recipe};
use crate::theme::ActiveTheme;
use crate::units::{radius, u, zoom};

struct Open {
    overlay: Overlay,
    restore: Option<FocusHandle>,
    /// Where it stands in its entrance or exit ([`present::Appear`]): set once it is visible (a popover after it was
    /// measured), and carried over when the same surface is opened again while it still leaves.
    pose: Option<Appear>,
    /// The content's size in CSS px, measured on the frame before it is placed.
    measured: Option<(f32, f32)>,
    placed: Option<(Rect, Side)>,
    /// The surface's scroll, so the bottom fade knows when nothing is left under the fold.
    scroll: gpui::ScrollHandle,
}

pub struct OverlayLayer {
    open: Option<Open>,
    /// What the open overlay stacks over, bottom first: a modal under a popover (1032: a select or menu opened inside
    /// a modal stacks over it instead of closing it), or a modal under a modal opened over it ([`super::open_over`]:
    /// Add provider over the Settings sheet). Escape and a click away close only the top; the next one comes back on
    /// top.
    under: Vec<Open>,
    /// The overlay that just closed, leaving from where it was (drawn under a catcher, so it takes no input).
    closing: Option<Open>,
    pub(super) toasts: ToastStack,
    focus: FocusHandle,
    /// Just opened: the layer takes focus as it draws next, if the focus is still where it was at the open (T6). A
    /// focus change outside drawing refreshes the whole window (every cached view draws again); during the draw it
    /// does not, so opening a menu draws the layer, not the window.
    pub(super) focus_after: Option<Option<FocusHandle>>,
    /// A timer is pending for the next toast deadline at this instant.
    wake: Option<Instant>,
    settled: bool,
    /// A ghost [`Self::settle`] dropped leaves through its `on_gone` as the layer draws next (settle has no window).
    gone: Vec<OnClose>,
}

/// What content needs to know about the layer while the layer itself is rendering (the entity
/// cannot be read then): its window bounds and where the open popover sits.
#[derive(Clone, Copy, Default)]
struct Info {
    bounds: Bounds<Pixels>,
    placed: Option<(Rect, Side)>,
}

thread_local! {
    static INFO: Cell<Info> = Cell::new(Info::default());
}

fn info() -> Info {
    INFO.with(|i| i.get())
}

fn set_info(f: impl FnOnce(&mut Info)) {
    INFO.with(|i| {
        let mut v = i.get();
        f(&mut v);
        i.set(v);
    });
}

thread_local! {
    /// The root view's word on the layer size, for overlays opened before the layer first painted.
    static HINT: Cell<(f32, f32)> = const { Cell::new((0.0, 0.0)) };
}

pub(super) fn set_hint(w: f32, h: f32) {
    HINT.with(|c| c.set((w, h)));
}

pub(super) fn hint() -> (f32, f32) {
    HINT.with(|c| c.get())
}

/// A window's check, run as its next frame starts to draw; dropped once it returns false.
type Hook = (gpui::AnyWindowHandle, Box<dyn FnMut(&Window, &mut gpui::App) -> bool>);

thread_local! {
    static HOOKS: std::cell::RefCell<Vec<Hook>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[allow(clippy::type_complexity)] // one-off boxed frame hook, an alias would not be reused
pub(super) fn hook(window: gpui::AnyWindowHandle, f: Box<dyn FnMut(&Window, &mut gpui::App) -> bool>) {
    HOOKS.with_borrow_mut(|h| h.push((window, f)));
}

thread_local! {
    /// Where the overlays of the frame being drawn are, for [`covers`]: each one's rect, or none for one that takes the
    /// whole layer (a sheet's scrim, a free card).
    static COVER: std::cell::RefCell<Vec<Option<Rect>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether an overlay is drawn over `b` (window pixels) on the frame being drawn.
pub(super) fn covers(b: Bounds<Pixels>) -> bool {
    let r = to_layer(b);
    COVER.with_borrow(|c| c.iter().any(|o| o.is_none_or(|o| o.x < r.right() && r.x < o.right() && o.y < r.bottom() && r.y < o.bottom())))
}

#[cfg(test)]
fn hooks_for(window: gpui::AnyWindowHandle) -> usize {
    HOOKS.with_borrow(|h| h.iter().filter(|(w, _)| *w == window).count())
}

/// The layer's size in CSS px (the root view's hint until the layer has painted once).
pub(super) fn size_css() -> (f32, f32) {
    let (b, z) = (info().bounds, zoom());
    let (w, h) = (f32::from(b.size.width) / z, f32::from(b.size.height) / z);
    if w > 0.0 && h > 0.0 {
        (w, h)
    } else {
        HINT.with(|c| c.get())
    }
}

/// Where the open popover sits.
pub(super) fn placed() -> Option<(Rect, Side)> {
    info().placed
}

/// Window bounds to layer CSS px.
pub(super) fn to_layer(b: Bounds<Pixels>) -> Rect {
    let (o, z) = (info().bounds.origin, zoom());
    Rect::new(
        f32::from(b.origin.x - o.x) / z,
        f32::from(b.origin.y - o.y) / z,
        f32::from(b.size.width) / z,
        f32::from(b.size.height) / z,
    )
}

/// The height of the fade a cut popover's last rows leave through.
pub const FADE_H: f32 = 32.0;

/// A popover's body on its surface. Cut (shorter than its content), the rows scroll inside a clip of their own and,
/// while more is under the fold, leave through a soft fade on the surface's own fill instead of a hard cut (audit r9).
/// The fade is the surface's child over the rows, so it takes the popover's opacity and follows its box as it scales
/// (drawn beside the surface, it stood at full strength while the popover faded).
fn cut_body<E: ParentElement>(surface: E, body: gpui::Div, cut: Option<(&gpui::ScrollHandle, &'static str)>, fill: gpui::Hsla) -> E {
    let Some((scroll, id)) = cut else { return surface.child(body) };
    let below = -f32::from(scroll.offset().y) < f32::from(scroll.max_offset().y) - 0.5;
    surface.child(div().id(id).size_full().overflow_y_scroll().track_scroll(scroll).child(body)).children(below.then(|| {
        fold_fade(fill)
            .debug_selector(|| "overlay-more-fade".into())
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .rounded_bl(u(radius::POPOVER - 1.))
            .rounded_br(u(radius::POPOVER - 1.))
    }))
}

/// The fold's soft fade (audit r9): a list cut by its box leaves through it, clear at its top to `fill` at its foot,
/// [`FADE_H`] tall and as wide as its parent. The caller places it at the box's foot.
pub fn fold_fade(fill: gpui::Hsla) -> gpui::Div {
    let clear = gpui::Hsla { a: 0.0, ..fill };
    gpui::div().w_full().h(u(FADE_H)).bg(gpui::linear_gradient(180., gpui::linear_color_stop(clear, 0.), gpui::linear_color_stop(fill, 1.)))
}

/// The entrance box at scale `s` about the point of the placed rect the anchor touches: the edge
/// at the anchor stays put, the far edges open out. GPUI has no element transform, so the surface
/// box itself grows and `dx`/`dy` pin the measured content to the same point inside it (clipped to
/// the box). At `s` = 1 this is the placed rect itself.
pub(super) fn scaled_frame(rect: Rect, side: Side, anchor: Rect, s: f32) -> (Rect, f32, f32) {
    let (ax, ay) = (anchor.x + anchor.w / 2.0, anchor.y + anchor.h / 2.0);
    let (ox, oy) = match side {
        Side::Top => (ax.clamp(rect.x, rect.right()), rect.bottom()),
        Side::Bottom => (ax.clamp(rect.x, rect.right()), rect.y),
        Side::Left => (rect.right(), ay.clamp(rect.y, rect.bottom())),
        Side::Right => (rect.x, ay.clamp(rect.y, rect.bottom())),
    };
    (
        Rect::new(ox + s * (rect.x - ox), oy + s * (rect.y - oy), rect.w * s, rect.h * s),
        (1.0 - s) * (rect.x - ox),
        (1.0 - s) * (rect.y - oy),
    )
}

/// A popover's box as the camera sees it while it scales (menus want motion and blur): its fill at each
/// sub-frame sample of `frame_at` over the shutter, least covering first at the alphas of [`motion::blur::layers`], all
/// at opacity `a`, drawn under the content. `None` with blur off, under reduced motion, at rest, or when the box moved
/// too little to see one; the caller then draws the plain surface.
pub(super) fn swept_box(sel: &'static str, frame_at: impl Fn(Instant) -> Rect, a: f32, moving: bool, cx: &gpui::App) -> Option<Vec<gpui::AnyElement>> {
    if !moving || !motion::blur::on(cx) {
        return None;
    }
    let mut v = motion::blur::moments(motion::now()).map(frame_at).to_vec();
    v.sort_by(|p, q| (p.w * p.h).total_cmp(&(q.w * q.h)));
    let (lo, hi) = (v[0], v[v.len() - 1]);
    if hi.w - lo.w < motion::blur::MIN_SWEEP && hi.h - lo.h < motion::blur::MIN_SWEEP {
        return None;
    }
    let t = cx.theme();
    let n = v.len();
    Some(
        v.into_iter()
            .enumerate()
            .map(|(i, r)| {
                let k = 1.0 / (i + 1) as f32;
                div()
                    .absolute()
                    .left(u(r.x))
                    .top(u(r.y))
                    .w(u(r.w))
                    .h(u(r.h))
                    .rounded(u(radius::POPOVER))
                    .bg(gpui::Hsla { a: t.raised.a * k, ..t.raised })
                    .when(i == 0, |d| d.debug_selector(move || sel.into()).shadow(t.shadow_popover()))
                    .when(i + 1 == n, |d| d.border(crate::units::hair(0.5)).border_color(gpui::Hsla { a: t.border_popover.a * k, ..t.border_popover }))
                    .opacity(a)
                    .into_any_element()
            })
            .collect(),
    )
}

/// [`scaled_frame`] with the box's corner on the half-pixel grid (its far edges kept) and the content's offset on it too,
/// so mid-scale the content lands where the layout rounds the placed rect at rest: a float remainder put it half a pixel
/// off while the box moved (the chooser jumped as the pointer crossed its rows).
pub(super) fn pinned_frame(rect: Rect, side: Side, anchor: Rect, s: f32) -> (Rect, f32, f32) {
    let (f, dx, dy) = scaled_frame(rect, side, anchor, s);
    if s >= 1.0 {
        return (f, dx, dy);
    }
    let half = |v: f32| (v * 2.0).round() / 2.0;
    let (x, y) = (half(f.x), half(f.y));
    (Rect::new(x, y, f.right() - x, f.bottom() - y), half(rect.x) - x, half(rect.y) - y)
}

/// The surface's own box while its sweep is drawn under it: no fill, but the popover's hairline width kept (clear), so the
/// content inside sits where it does on the plain surface.
pub(super) fn bare_shell() -> gpui::Div {
    div().rounded(u(radius::POPOVER)).border(crate::units::hair(0.5)).border_color(gpui::transparent_black())
}

thread_local! {
    static GHOST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PRESENTED: std::cell::Cell<Presence> = const { std::cell::Cell::new(Presence::REST) };
}

/// While a sheet or modal's content draws: where its card stands on this frame of its entrance or exit
/// ([`present::Appear::presence`] on [`present::SHEET`]). The layer fades the whole overlay; the card moves by this pose's
/// offset, so the scrim stays put while the card rises in and drops away. At rest everywhere else.
pub fn presented() -> Presence {
    PRESENTED.with(|p| p.get())
}

fn presenting<R>(pose: Presence, f: impl FnOnce() -> R) -> R {
    let was = PRESENTED.with(|p| p.replace(pose));
    let r = f();
    PRESENTED.with(|p| p.set(was));
    r
}

/// True while a closed overlay's content is drawn for its fade-out (a ghost): nothing it draws is live.
pub fn drawing_ghost() -> bool {
    GHOST.with(|g| g.get())
}

/// Covers a closing overlay so its rows take no clicks or hovers while it fades.
fn catcher() -> gpui::Stateful<gpui::Div> {
    div().id("overlay-ghost").absolute().left_0().top_0().size_full().occlude()
}

/// How an overlay of `kind` comes and goes: popovers on the anchored recipe, modals on the sheet's.
fn recipe(kind: &Kind) -> Recipe {
    match kind {
        Kind::Sheet { .. } | Kind::Free => present::SHEET,
        Kind::Popover { .. } => present::POP,
    }
}

/// A surface on `recipe` that comes in from its origin now (at once under reduced motion).
fn entering(recipe: Recipe, reduce: bool) -> Appear {
    let mut a = Appear::hidden(recipe);
    a.show(reduce);
    a
}

pub(super) struct Closed {
    pub(super) on_close: Option<OnClose>,
    pub(super) on_gone: Option<OnClose>,
    pub(super) restore: Option<FocusHandle>,
}

impl OverlayLayer {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            open: None,
            under: Vec::new(),
            closing: None,
            toasts: ToastStack::default(),
            focus: cx.focus_handle(),
            focus_after: None,
            wake: None,
            settled: false,
            gone: Vec::new(),
        }
    }

    pub(super) fn set_open(&mut self, overlay: Overlay, restore: Option<FocusHandle>, reduce: bool) -> Option<OnClose> {
        // People open things several times in a row, or close and open them at once: the same surface opened again
        // while it still leaves turns back in from where it is, keeping its measured size and place, so it never
        // replays its entrance or blanks for a measuring frame.
        let (pose, measured, placed, gone) = match self.closing.take_if(|o| o.overlay.id == overlay.id) {
            Some(mut o) => (
                o.pose.map(|mut p| {
                    p.show(reduce);
                    p
                }),
                o.measured,
                o.placed,
                o.overlay.on_gone.take(),
            ),
            None => (matches!(overlay.kind, Kind::Sheet { .. } | Kind::Free).then(|| entering(recipe(&overlay.kind), reduce)), None, None, None),
        };
        // Only a popover over a modal ([`super::open`]) or anything over anything ([`super::open_over`]) reaches here
        // with something open: it stacks.
        self.under.extend(self.open.take());
        self.open = Some(Open { overlay, restore, pose, measured, placed, scroll: gpui::ScrollHandle::new() });
        if self.settled {
            self.settle();
        }
        gone
    }

    pub(super) fn take_open(&mut self, reduce: bool) -> Option<Closed> {
        self.focus_after = None;
        let mut o = self.open.take()?;
        let on_close = o.overlay.on_close.take();
        let restore = o.restore.take();
        // A popover that was never shown (or a scene at rest) leaves at once; one on screen leaves from where it is in
        // its entrance (shrinking back as it fades, never from whole), a modal card too.
        let shown = match o.overlay.kind {
            Kind::Popover { .. } => o.placed.is_some(),
            Kind::Sheet { .. } | Kind::Free => true,
        };
        let on_gone = if let (Some(pose), true, false, true) = (o.pose.as_mut(), shown, self.settled, self.under.is_empty()) {
            pose.hide(reduce);
            self.closing.replace(o).and_then(|mut old| old.overlay.on_gone.take())
        } else {
            o.overlay.on_gone.take()
        };
        self.open = self.under.pop();
        Some(Closed { on_close, on_gone, restore })
    }

    /// The live toasts' texts, oldest first (tests).
    pub fn toast_texts(&self) -> Vec<SharedString> {
        self.toasts.texts()
    }

    /// How many times a live toast titled `text` was raised, repeats folded into it included (tests).
    pub fn toast_raised(&self, text: &str) -> u32 {
        self.toasts.raised(text)
    }

    /// Every toast's title and detail, one leaving too ([`ToastStack::texts_with_details`]; tests).
    pub fn toast_texts_with_details(&self) -> Vec<SharedString> {
        self.toasts.texts_with_details()
    }

    /// Whether a live toast is about `about` ([`toast::Toast::about`]): a notice the app raises once while it shows.
    pub fn shows_about(&self, about: &str) -> bool {
        self.toasts.shows_about(about)
    }

    /// Where every overlay drawn now is, one fading out included ([`covers`]); a popover not yet placed is not drawn.
    fn cover(&self) -> Vec<Option<Rect>> {
        let drawn = self.open.iter().chain(&self.under).chain(self.closing.iter());
        drawn
            .filter_map(|o| match o.overlay.kind {
                Kind::Popover { .. } => o.placed.map(|(r, _)| Some(r)),
                Kind::Sheet { .. } | Kind::Free => Some(None),
            })
            .collect()
    }

    pub(super) fn open_id(&self) -> Option<SharedString> {
        self.open.as_ref().map(|o| o.overlay.id.clone())
    }

    /// Whether `id` is open, on top or as the modal under a popover.
    pub(super) fn holds(&self, id: &str) -> bool {
        self.open.iter().chain(&self.under).any(|o| o.overlay.id == id)
    }

    /// The top overlay's kind is a modal (a sheet or a free card) that a popover can stack over; `None` when none
    /// is open.
    pub(super) fn top_is_modal(&self) -> Option<bool> {
        self.open.as_ref().map(|o| matches!(o.overlay.kind, Kind::Sheet { .. } | Kind::Free))
    }

    pub(super) fn settle(&mut self) {
        self.settled = true;
        self.gone.extend(self.closing.take().and_then(|mut o| o.overlay.on_gone.take()));
        motion::set_rest(true);
        let past = motion::now() - motion::SETTLE_PAST;
        for o in self.open.iter_mut().chain(self.under.iter_mut()) {
            o.pose = Some(Appear::shown(recipe(&o.overlay.kind)));
        }
        self.toasts.settle(past);
    }

    /// The closing overlay's pose while it still fades; once its fade is over it is dropped, through its `on_gone`.
    /// Ticked while another overlay is open over it too, so an open menu never holds it.
    fn fading(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Appear> {
        let o = self.closing.as_ref()?;
        let pose = o.pose.unwrap_or(Appear::hidden(recipe(&o.overlay.kind)));
        pose.tick(window);
        if !pose.gone() {
            return Some(pose);
        }
        if let Some(f) = self.closing.take().and_then(|mut o| o.overlay.on_gone.take()) {
            f(window, cx);
        }
        // One more frame, so a window's checks see the ghost gone (a native view hidden under it shows again).
        if HOOKS.with_borrow(|h| !h.is_empty()) {
            window.request_animation_frame();
        }
        None
    }

    /// The overlay that just closed, leaving from where it was; a catcher over it takes the pointer while it fades, so
    /// its rows cannot be picked again. Dropped once it is gone.
    fn ghost(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let pose = self.fading(window, cx)?;
        let o = self.closing.as_ref()?;
        let a = pose.alpha();
        // The ghost re-runs the closed overlay's content to draw it fading; content that records something as it
        // draws (Settings' page used last) asks `drawing_ghost` and skips that, so a closed sheet changes nothing.
        GHOST.with(|g| g.set(true));
        let content = presenting(pose.presence(), || (o.overlay.content.clone())(window, cx));
        GHOST.with(|g| g.set(false));
        let t = cx.theme().clone();
        let (lw, _) = size_css();
        let surface = match o.overlay.kind {
            Kind::Popover { anchor, .. } => {
                // It leaves the way it came: shrinking back toward its anchor as it fades, its box swept while it moves.
                let (rect, side) = o.placed.unwrap_or((Rect::default(), Side::Bottom));
                let reduce = cx.reduce_motion();
                let (frame, dx, dy) = pinned_frame(rect, side, anchor, pose.scale());
                let trail = swept_box("overlay-blur", |m| scaled_frame(rect, side, anchor, pose.scale_at(m)).0, a, pose.active() && !reduce, cx);
                let body = div().absolute().left(u(dx)).top(u(dy)).child(content);
                let shell = if trail.is_some() { bare_shell() } else { popover(cx) };
                // Cut, it leaves as it was shown: scrolled where it was, clipped to its box, its fold fading with it.
                let cut = o.measured.is_some_and(|(_, h)| h > rect.h + 0.25);
                let shell = shell
                    .debug_selector(|| "overlay-ghost-surface".into())
                    .absolute()
                    .left(u(frame.x))
                    .top(u(frame.y))
                    .w(u(frame.w))
                    .h(u(frame.h))
                    .opacity(a);
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .size_full()
                    .children(trail.into_iter().flatten())
                    .child(cut_body(shell, body, cut.then_some((&o.scroll, "overlay-ghost-scroll")), t.raised).child(catcher()))
                    .into_any_element()
            }
            Kind::Sheet { top, width } => div()
                .absolute()
                .left_0()
                .top_0()
                .size_full()
                .child(div().absolute().left_0().top_0().size_full().bg(t.scrim.opacity(a)))
                .child(
                    div()
                        .absolute()
                        .left(u(((lw - width) / 2.0).round()))
                        .top(u(top + if cx.reduce_motion() { 0.0 } else { pose.presence().dy }))
                        .w(u(width))
                        .opacity(a)
                        .rounded(u(radius::POPOVER))
                        .bg(t.raised)
                        .border(crate::units::hair(0.5))
                        .border_color(t.border_popover)
                        .shadow(t.shadow_popover())
                        .child(content)
                        .child(catcher()),
                )
                .into_any_element(),
            Kind::Free => div().absolute().left_0().top_0().size_full().opacity(a).child(content).child(catcher()).into_any_element(),
        };
        Some(surface)
    }

    /// Schedules one redraw at the next toast deadline (not one per frame). Nothing is armed while
    /// the window is in the background or a scene froze the clock: the next draw reschedules.
    fn schedule_wake(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if motion::resting() || !window.is_window_active() {
            return;
        }
        let Some(next) = self.toasts.next_deadline() else { return };
        if self.wake.is_some_and(|w| w <= next) {
            return;
        }
        self.wake = Some(next);
        let wait = next.saturating_duration_since(motion::now());
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |l, cx| {
                l.wake = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// A modal sheet `width` wide at `top`, centred over its scrim (`scrim`, or a plain one under a popover), where `pose`
/// stands in its entrance.
fn sheet(content: gpui::AnyElement, top: f32, width: f32, pose: Appear, scrim: Option<gpui::Stateful<gpui::Div>>, reduce: bool, cx: &mut gpui::App) -> gpui::AnyElement {
    let t = cx.theme().clone();
    let f = pose.alpha();
    let (lw, _) = size_css();
    div()
        .absolute()
        .left_0()
        .top_0()
        .size_full()
        .map(|d| match scrim {
            Some(s) => d.child(s),
            None => d.child(div().absolute().left_0().top_0().size_full().bg(t.scrim.opacity(f))),
        })
        .child(
            div()
                .id("overlay-sheet")
                .debug_selector(|| "overlay-sheet".into())
                .absolute()
                .left(u(((lw - width) / 2.0).round()))
                .top(u(top + if reduce { 0.0 } else { pose.presence().dy }))
                .w(u(width))
                .opacity(f)
                .rounded(u(radius::POPOVER))
                .bg(t.raised)
                .border(crate::units::hair(0.5))
                .border_color(t.border_popover)
                .shadow(t.shadow_popover())
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(content),
        )
        .into_any_element()
}

impl Render for OverlayLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let this = cx.entity().downgrade();
        let (lw, lh) = size_css();
        let reduce = cx.reduce_motion();
        // The root draws the layer on every frame, cached page or not: the window's checks see each frame drawn.
        // A closed window draws no more frames: its checks go with it.
        let (here, open) = (window.window_handle(), cx.windows());
        COVER.set(self.cover());
        let mut hooks = HOOKS.take();
        hooks.retain_mut(|(w, f)| if *w == here { f(window, cx) } else { open.contains(w) });
        HOOKS.with_borrow_mut(|h| {
            hooks.append(h);
            std::mem::swap(h, &mut hooks);
        });
        if let Some(was) = self.focus_after.take() {
            if self.open.is_some() && window.focused(cx) == was {
                window.focus(&self.focus, cx);
            }
        }

        let mut root = div().absolute().left_0().top_0().size_full().child({
            // Records the layer's own window bounds for anchor conversion and placement.
            canvas(
                move |b, _, _| set_info(|i| i.bounds = b),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        });

        for f in std::mem::take(&mut self.gone) {
            f(window, cx);
        }
        if self.open.is_none() {
            if let Some(g) = self.ghost(window, cx) {
                root = root.child(g);
            }
        } else {
            self.fading(window, cx);
        }
        for under in &self.under {
            // What the top overlay stacks over, drawn as it was; the top's click-away catcher covers it.
            let content = (under.overlay.content.clone())(window, cx);
            let pose = under.pose.unwrap_or(Appear::shown(recipe(&under.overlay.kind)));
            pose.tick(window);
            root = root.child(match under.overlay.kind {
                Kind::Sheet { top, width } => sheet(content, top, width, pose, None, reduce, cx),
                _ => div().absolute().left_0().top_0().size_full().opacity(pose.alpha()).child(content).into_any_element(),
            });
        }
        if let Some(open) = &mut self.open {
            // Placement first (from last frame's measurement), so content can read it. A followed trigger is
            // read where it was drawn last frame (687).
            // A popover whose size is known is placed and shown on this frame, its fade one frame in, as the
            // measured path shows it on the frame after the measuring one.
            if let (None, Some(size), Kind::Popover { .. }) = (open.measured, open.overlay.size.clone(), &open.overlay.kind) {
                open.measured = Some(size(cx));
                let mut p = Appear::hidden(present::POP);
                p.show_at(reduce, motion::now().checked_sub(motion::FRAME).unwrap_or_else(motion::now));
                open.pose.get_or_insert(p);
            }
            let follow = open.overlay.follow.as_ref().and_then(|s| s.rect(cx));
            let place_now = match open.overlay.kind {
                Kind::Popover { anchor, placement } => Some(match open.measured {
                    Some((w, h)) => place_cut(follow.unwrap_or(anchor), w, h, Rect::new(0., 0., lw, lh), placement),
                    None => (Rect::new(anchor.x, anchor.y, 0., 0.), placement.side),
                }),
                _ => None,
            };
            open.placed = open.measured.and(place_now);
            set_info(|i| i.placed = open.placed);
            let pose = open.pose.unwrap_or(Appear::hidden(recipe(&open.overlay.kind)));
            pose.tick(window);
            let f = pose.alpha();
            let presence = if matches!(open.overlay.kind, Kind::Popover { .. }) { Presence::REST } else { pose.presence() };
            let content = presenting(presence, || (open.overlay.content.clone())(window, cx));
            let close_on_click = |d: gpui::Div| {
                d.id("overlay-away").occlude().on_any_mouse_down(|_, window, cx| {
                    super::close(window, cx);
                    cx.stop_propagation();
                })
            };
            // Keys: the content's handler first, then Escape closes; typed text through the sink. The
            // handler sits on the layer itself, so a key still reaches it once a control inside the
            // popover or sheet took focus (a clicked button, a field).
            let on_key = open.overlay.on_key.clone();
            let sink = open.overlay.on_text.clone().map(|f| crate::controls::text_sink::text_sink(self.focus.clone(), f));
            let has_sink = sink.is_some();
            let keys = div().absolute().left_0().top_0().size_full().track_focus(&self.focus).children(sink);
            let layer_focus = self.focus.clone();
            root = root.on_key_down(move |ev, window, cx| {
                let used = on_key.as_ref().is_some_and(|h| h(ev, window, cx));
                if !used && ev.keystroke.key == "escape" {
                    super::close(window, cx);
                }
                // Tab is the overlay's own: the app's Tab handler sits on the root under the layer, which this
                // key never reaches, so the layer moves focus between the overlay's controls itself.
                let used = used || crate::controls::focus::tab_keys(ev, window, cx);
                // An open overlay owns the keyboard: a key it does not use never reaches the page under it.
                // Typed text is the focused control's, not the page's: a typing key goes through when the
                // overlay has the sink or a control inside it took focus, else the input handler never runs.
                let types_in = !used
                    && crate::controls::text_sink::is_typing(ev)
                    && (has_sink || window.focused(cx).as_ref() != Some(&layer_focus));
                if !types_in {
                    cx.stop_propagation();
                }
            });
            let mut trail = None;
            let surface: gpui::AnyElement = match open.overlay.kind.clone() {
                Kind::Popover { anchor, placement } => {
                    let measure = {
                        let this = this.clone();
                        canvas(
                            move |b, window, cx| {
                                let z = zoom();
                                let size = (f32::from(b.size.width) / z, f32::from(b.size.height) / z);
                                this.update(cx, |l, _| {
                                    if let Some(o) = &mut l.open {
                                        let changed = o.measured.is_none_or(|m| (m.0 - size.0).abs() > 0.25 || (m.1 - size.1).abs() > 0.25);
                                        if changed {
                                            o.measured = Some(size);
                                            if o.pose.is_none() {
                                                o.pose = Some(entering(present::POP, reduce));
                                            }
                                            window.request_animation_frame();
                                        }
                                    }
                                })
                                .ok();
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full()
                    };
                    let _ = placement;
                    let anchor = follow.unwrap_or(anchor);
                    let (rect, side) = place_now.unwrap_or((Rect::default(), Side::Bottom));
                    // Shorter than its content (no room under the trigger): it scrolls inside itself.
                    let scrolls = open.measured.is_some_and(|(_, h)| h > rect.h + 0.25);
                    // The shared drop-in (`present::POP`): fade + scale from the anchor while it fades in (the box grows
                    // from the point the anchor hangs from; reduced motion lands it at once).
                    let (frame, dx, dy) = pinned_frame(rect, side, anchor, pose.scale());
                    // While it grows, its box is drawn as its sweep over the shutter, the content over it.
                    trail = match (open.pose, open.measured) {
                        (Some(p), Some(_)) => swept_box("overlay-blur", |m| scaled_frame(rect, side, anchor, p.scale_at(m)).0, f, p.active() && !reduce, cx),
                        _ => None,
                    };
                    let mut surface = if trail.is_some() { bare_shell() } else { popover(cx) }
                        .id("overlay-surface")
                        .debug_selector(|| "overlay-surface".into())
                        .absolute()
                        .left(u(frame.x))
                        .top(u(frame.y))
                        .opacity(if open.measured.is_some() { f } else { 0.0 });
                    if open.measured.is_some() {
                        surface = surface.w(u(frame.w)).h(u(frame.h));
                    }
                    // The content keeps its measured size and place, pinned at the point the anchor hangs from (never
                    // clipped unless the popover is cut, so a row still takes the pointer while the box is mid-scale).
                    let body = div().when(open.measured.is_some(), |d| d.absolute().left(u(dx)).top(u(dy))).child(content).child(measure);
                    let surface = surface.occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
                    cut_body(surface, body, scrolls.then_some((&open.scroll, "overlay-scroll")), t.raised).into_any_element()
                }
                Kind::Sheet { top, width } => {
                    sheet(content, top, width, pose, Some(close_on_click(div().absolute().left_0().top_0().size_full().bg(t.scrim.opacity(f)))), reduce, cx)
                }
                Kind::Free => div().absolute().left_0().top_0().size_full().opacity(f).child(content).into_any_element(),
            };
            let away = match open.overlay.kind {
                Kind::Sheet { .. } => None,
                _ => Some(close_on_click(div().absolute().left_0().top_0().size_full())),
            };
            root = root.child(keys).children(away).children(trail.into_iter().flatten()).child(surface);
        }

        // Toasts: pruned and animated from the motion clock; one timer per deadline.
        let now = motion::now();
        self.toasts.prune(now);
        if self.toasts.animating(now, reduce) {
            window.request_animation_frame();
        }
        self.schedule_wake(window, cx);
        if !self.toasts.is_empty() {
            root = root.child(toast::stack(&self.toasts, now, reduce, window, cx));
        }
        // Over everything the page draws, its own deferred popovers too: a hover card or a picker still open
        // as an overlay opens is under it, never over it.
        gpui::deferred(root).with_priority(super::PRIORITY)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{close, layer, open, Overlay};
    use super::*;
    use crate::overlays::place::{Align, Placement};
    use gpui::{TestAppContext, VisualTestContext};
    use std::time::Duration;

    struct Root;
    impl Render for Root {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(layer(cx))
        }
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn at(t0: Instant, ms: u64) {
        motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
    }

    fn tally() -> std::rc::Rc<std::cell::Cell<usize>> {
        std::rc::Rc::default()
    }

    /// An overlay whose `on_gone` counts its calls.
    fn counted(id: &'static str, sheet: bool, n: &std::rc::Rc<std::cell::Cell<usize>>) -> Overlay {
        let n = n.clone();
        let body = |_: &mut Window, _: &mut gpui::App| div().w(u(120.)).h(u(60.)).into_any_element();
        let o = if sheet { Overlay::sheet(id, 40., 400., body) } else { Overlay::popover(id, Rect::new(40., 40., 20., 20.), Placement::new(Side::Bottom, Align::Start), body) };
        o.on_gone(move |_, _| n.set(n.get() + 1))
    }

    /// `on_gone` runs exactly once whichever way an overlay leaves: at once when it was never shown, after its fade,
    /// when another closing overlay replaces its ghost, and when the same overlay opens again mid-fade.
    #[gpui::test]
    fn on_gone_runs_once_however_the_overlay_leaves(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        let t0 = Instant::now();
        at(t0, 0);
        // Never shown (closed before it was placed): gone at once.
        let quick = tally();
        cx.update(|window, cx| open(counted("quick", false, &quick), window, cx));
        cx.update(close);
        assert_eq!(quick.get(), 1, "a popover closed before it showed is gone at once");
        frame(cx);
        frame(cx);
        assert_eq!(quick.get(), 1, "and only once");
        // Shown: gone after its fade, not before.
        let faded = tally();
        cx.update(|window, cx| open(counted("faded", false, &faded), window, cx));
        frame(cx);
        frame(cx);
        at(t0, 200);
        cx.update(close);
        at(t0, 240);
        frame(cx);
        assert_eq!(faded.get(), 0, "not gone while it still fades");
        at(t0, 310);
        frame(cx);
        frame(cx);
        assert_eq!(faded.get(), 1, "gone once its fade ends, once");
        // Its ghost replaced by another closing overlay.
        let (a, b) = (tally(), tally());
        cx.update(|window, cx| open(counted("a", false, &a), window, cx));
        frame(cx);
        frame(cx);
        at(t0, 600);
        cx.update(close);
        cx.update(|window, cx| open(counted("b", false, &b), window, cx));
        frame(cx);
        frame(cx);
        cx.update(close);
        assert_eq!(a.get(), 1, "a ghost replaced by the next one is gone");
        at(t0, 1000);
        frame(cx);
        frame(cx);
        assert_eq!((a.get(), b.get()), (1, 1), "each once");
        // The same overlay opened again while its ghost fades.
        let (first, again) = (tally(), tally());
        cx.update(|window, cx| open(counted("same", false, &first), window, cx));
        frame(cx);
        frame(cx);
        at(t0, 1400);
        cx.update(close);
        cx.update(|window, cx| open(counted("same", false, &again), window, cx));
        assert_eq!(first.get(), 1, "the first opening is gone when the same overlay turns back in");
        frame(cx);
        cx.update(close);
        at(t0, 2000);
        frame(cx);
        frame(cx);
        assert_eq!((first.get(), again.get()), (1, 1), "each once");
    }

    /// A ghost dropped by `settle` (a scene coming to rest) still runs its `on_gone`.
    #[gpui::test]
    fn on_gone_runs_when_settle_drops_the_ghost(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        let t0 = Instant::now();
        at(t0, 0);
        let gone = tally();
        cx.update(|window, cx| open(counted("s", true, &gone), window, cx));
        frame(cx);
        frame(cx);
        at(t0, 600);
        cx.update(close);
        assert!(cx.update(|_, cx| layer(cx).read(cx).closing.is_some()), "control: it fades");
        cx.update(|_, cx| super::super::settle(cx));
        frame(cx);
        frame(cx);
        assert_eq!(gone.get(), 1, "settle dropped the ghost: it is gone, once");
    }

    /// A menu opened while a sheet fades out does not hold the sheet's ghost: it is gone when its fade ends, with the
    /// menu still open.
    #[gpui::test]
    fn on_gone_runs_when_a_menu_opens_during_the_fade(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::theme::init(cx);
            cx.set_reduce_motion(false);
        });
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        let t0 = Instant::now();
        at(t0, 0);
        let (sheet, menu) = (tally(), tally());
        cx.update(|window, cx| open(counted("sheet", true, &sheet), window, cx));
        frame(cx);
        frame(cx);
        at(t0, 600);
        cx.update(close);
        assert!(cx.update(|_, cx| layer(cx).read(cx).closing.is_some()), "control: the sheet fades");
        cx.update(|window, cx| open(counted("menu", false, &menu), window, cx));
        frame(cx);
        at(t0, 3000);
        frame(cx);
        frame(cx);
        assert!(cx.update(|_, cx| layer(cx).read(cx).open_id()).is_some_and(|id| id == "menu"), "control: the menu is still open");
        assert_eq!((sheet.get(), menu.get()), (1, 0), "the sheet is gone once its fade ended, the menu is not");
    }

    /// A popover fades out over 100 ms where it was (under a catcher), then is gone; scenes at rest drop it at once.
    /// Contract change (so the menu's pop up shows its motion): menus close on `MENU_OUT`'s
    /// 100 ms (was `POP_OUT`'s 80).
    #[gpui::test]
    fn a_closed_popover_fades_out_then_goes(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        let t0 = Instant::now();
        at(t0, 0);
        let pop = || Overlay::popover("p", Rect::new(40., 40., 20., 20.), Placement::new(Side::Bottom, Align::Start), |_, _| div().w(u(120.)).h(u(60.)).into_any_element());
        cx.update(|window, cx| open(pop(), window, cx));
        frame(cx);
        frame(cx);
        at(t0, 200);
        cx.update(close);
        let ghost = |cx: &mut VisualTestContext| cx.update(|_, cx| layer(cx).read(cx).closing.is_some());
        assert!(ghost(cx), "it fades out instead of vanishing");
        at(t0, 240);
        frame(cx);
        assert!(ghost(cx), "still fading half way");
        at(t0, 310);
        frame(cx);
        assert!(!ghost(cx), "gone after its 100 ms");
        cx.update(|window, cx| {
            layer(cx).update(cx, |l, _| l.settle());
            open(pop(), window, cx);
        });
        frame(cx);
        frame(cx);
        cx.update(close);
        assert!(!ghost(cx), "a scene at rest closes at once");
        motion::set_rest(false);
        motion::set_virtual_now(None);
    }

    /// 849 round 2 (review L5): a window's per-frame checks run while it draws and go once it closes, at the next
    /// frame any window draws, even while their owner lives on.
    #[gpui::test]
    fn a_closed_windows_checks_go_with_it(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (a, _owner) = {
            let (_root, acx) = cx.add_window_view(|_, _| Root);
            let ran = std::rc::Rc::new(std::cell::Cell::new(0));
            let (a, owner) = acx.update(|w, cx| {
                let owner = gpui::AppContext::new(cx, |_| ());
                let ran = ran.clone();
                super::super::each_frame(owner.downgrade(), w, move |_, _| ran.set(ran.get() + 1));
                (w.window_handle(), owner)
            });
            frame(acx);
            frame(acx);
            assert!(ran.get() >= 1 && hooks_for(a) == 1, "it runs as its window draws ({})", ran.get());
            acx.update(|w, _| w.remove_window());
            acx.run_until_parked();
            (a, owner)
        };
        let (_root, bcx) = cx.add_window_view(|_, _| Root);
        frame(bcx);
        assert_eq!(hooks_for(a), 0, "the closed window's check is gone");
    }

    /// A probe under the whole window, a tooltip's trigger at (600, 400), and the layer over them.
    struct Under(std::rc::Rc<std::cell::RefCell<Option<gpui::Hitbox>>>);
    impl Render for Under {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let hit = self.0.clone();
            let probe = canvas(move |b, w, _| *hit.borrow_mut() = Some(w.insert_hitbox(b, gpui::HitboxBehavior::Normal)), |_, _, _, _| {});
            let tip = div().id("tip-849").absolute().left(gpui::px(600.)).top(gpui::px(400.)).size(gpui::px(20.)).tooltip(super::super::tooltip::Tooltip::text("A tip"));
            div().size_full().relative().child(probe.absolute().size_full()).child(tip).child(layer(cx))
        }
    }

    /// Each overlay kind in turn; adding a kind stops this from building until the walk (and the test) covers it.
    fn next_kind(k: Option<&Kind>) -> Option<Kind> {
        match k {
            None => Some(Kind::Popover { anchor: Rect::new(40., 40., 20., 20.), placement: Placement::new(Side::Bottom, Align::Start) }),
            Some(Kind::Popover { .. }) => Some(Kind::Sheet { top: 60., width: 300. }),
            Some(Kind::Sheet { .. }) => Some(Kind::Free),
            Some(Kind::Free) => None,
        }
    }

    /// Each toast kind in turn, the same way.
    fn next_toast(k: Option<toast::ToastKind>) -> Option<toast::Toast> {
        use toast::{Toast, ToastKind};
        match k {
            None => Some(Toast::done("Done")),
            Some(ToastKind::Done) => Some(Toast::warn("Warn")),
            Some(ToastKind::Warn) => Some(Toast::error("Error")),
            Some(ToastKind::Error) => Some(Toast::info("Info")),
            Some(ToastKind::Info) => None,
        }
    }

    /// 849 round 2 (review L4): every surface the kit draws over a page takes the pointer, so whatever it is drawn
    /// over counts as covered: each overlay kind and its closing ghost, and each toast kind. A probe under the whole
    /// window is reached at a point before the surface is drawn there, and not while it is. A tooltip (round 3) lets
    /// the pointer through but still covers what it is drawn over.
    #[gpui::test]
    #[allow(clippy::bool_assert_comparison)] // the assertion is kept as written, false is the point
    fn every_kit_surface_over_a_page_takes_the_pointer(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let hit = std::rc::Rc::new(std::cell::RefCell::new(None));
        let (_root, cx) = cx.add_window_view({
            let hit = hit.clone();
            move |_, _| Under(hit)
        });
        cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(700.)));
        let reached = |cx: &mut VisualTestContext, p: gpui::Point<Pixels>| {
            let h = hit.borrow().clone().expect("the probe is drawn");
            cx.update(|w, _| (h.is_hovered_at(p, w), h.is_covered(w)))
        };
        let t0 = Instant::now();
        at(t0, 0);
        frame(cx);
        let mut kind = next_kind(None);
        let mut ms = 0;
        while let Some(k) = kind {
            let content = |_: &mut Window, _: &mut gpui::App| div().debug_selector(|| "content-849".into()).w(u(120.)).h(u(60.)).into_any_element();
            cx.update(|w, cx| open(Overlay { kind: k.clone(), ..Overlay::popover("k", Rect::default(), Placement::new(Side::Bottom, Align::Start), content) }, w, cx));
            for _ in 0..3 {
                ms += 200;
                at(t0, ms);
                frame(cx);
            }
            let p = cx.debug_bounds("content-849").expect("the content is drawn").center();
            assert_eq!(reached(cx, p), (false, true), "open: the surface takes the pointer");
            cx.update(close);
            at(t0, ms + 40);
            frame(cx);
            // Every kind fades out where it was. A free overlay (a modal card: the Settings sheet, Customize) left at
            // once before round 2 (Nov 27 motion inventory: the one surface that closed in a single frame).
            let fading = cx.update(|_, cx| layer(cx).read(cx).closing.is_some());
            assert!(fading, "every kind fades out (this one free: {})", matches!(k, Kind::Free));
            if fading {
                assert_eq!(reached(cx, p), (false, true), "closing: its ghost takes the pointer");
            }
            ms += 400;
            at(t0, ms);
            frame(cx);
            frame(cx);
            assert_eq!(reached(cx, p), (true, false), "closed: nothing over the probe");
            kind = next_kind(Some(&k));
        }
        let mut t = next_toast(None);
        while let Some(toast) = t {
            let k = toast.kind;
            cx.update(|_, cx| super::super::toast(toast, cx));
            for _ in 0..3 {
                ms += 200;
                at(t0, ms);
                frame(cx);
            }
            let b = (1..50).rev().find_map(|i| cx.debug_bounds(Box::leak(format!("toast-{i}").into_boxed_str()))).expect("the toast is drawn");
            assert_eq!(reached(cx, b.center()).0, false, "{k:?}: the toast takes the pointer");
            cx.update(|_, cx| super::super::clear_toasts(&[toast::ToastKind::Done, toast::ToastKind::Warn, toast::ToastKind::Error, toast::ToastKind::Info], cx));
            for _ in 0..3 {
                ms += 1_000;
                at(t0, ms);
                frame(cx);
            }
            t = next_toast(Some(k));
        }
        let under = gpui::point(gpui::px(630.), gpui::px(425.));
        assert_eq!(reached(cx, under), (true, false), "no tooltip yet: the probe is reached");
        cx.simulate_mouse_move(gpui::point(gpui::px(610.), gpui::px(410.)), None, gpui::Modifiers::none());
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        frame(cx);
        // Round 3 (PR 861): a tooltip lets the click through to what it is drawn over (its own control, just under the
        // pointer it follows), but what it is drawn over still counts as covered.
        assert_eq!(reached(cx, under), (true, true), "the tooltip at the pointer lets the click through and counts as cover");
        motion::set_virtual_now(None);
    }

    /// Settings opened beside an open Preview was half hidden, because the Preview's web view is a
    /// native child that paints over everything GPUI draws. A native view is told to hide while any overlay kind is
    /// drawn over its place, through that overlay's fade out, and to come back after; a popover that is not over it
    /// leaves it alone, while a sheet or a free card (the scrim, the whole window) hides it wherever it is.
    #[gpui::test]
    fn a_native_view_hides_under_every_overlay_drawn_over_it(cx: &mut TestAppContext) {
        use std::cell::Cell;
        use std::rc::Rc;
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(700.)));
        let (near, far) = (Rc::new(Cell::new(None)), Rc::new(Cell::new(None)));
        let place = |x: f32, y: f32| Bounds::new(gpui::point(gpui::px(x), gpui::px(y)), gpui::size(gpui::px(150.), gpui::px(150.)));
        cx.update(|w, _| {
            for (told, at) in [(near.clone(), place(0., 0.)), (far.clone(), place(800., 500.))] {
                super::super::under_overlays(w, move || Some(at), move |on| {
                    told.set(Some(on));
                    true
                });
            }
        });
        let t0 = Instant::now();
        at(t0, 0);
        frame(cx);
        assert_eq!((near.get(), far.get()), (Some(false), Some(false)), "nothing open: both show");
        let mut kind = next_kind(None);
        let mut ms = 0;
        while let Some(k) = kind {
            let content = |_: &mut Window, _: &mut gpui::App| div().w(u(120.)).h(u(60.)).into_any_element();
            cx.update(|w, cx| open(Overlay { kind: k.clone(), ..Overlay::popover("k", Rect::default(), Placement::new(Side::Bottom, Align::Start), content) }, w, cx));
            for _ in 0..3 {
                ms += 200;
                at(t0, ms);
                frame(cx);
            }
            let whole = !matches!(k, Kind::Popover { .. });
            assert_eq!((near.get(), far.get()), (Some(true), Some(whole)), "open: the view under it hides, one clear of a popover stays");
            cx.update(close);
            at(t0, ms + 40);
            frame(cx);
            if cx.update(|_, cx| layer(cx).read(cx).closing.is_some()) {
                assert_eq!((near.get(), far.get()), (Some(true), Some(whole)), "closing: still under its ghost");
            }
            ms += 400;
            at(t0, ms);
            frame(cx);
            frame(cx);
            assert_eq!((near.get(), far.get()), (Some(false), Some(false)), "closed: both show again");
            kind = next_kind(Some(&k));
        }
        motion::set_virtual_now(None);
    }

    /// 1032: a select opened inside a modal stacks over it. Picking closes only the select and applies the choice;
    /// Escape and a click away close only the top layer; the next Escape closes the modal.
    #[gpui::test]
    fn a_select_inside_a_modal_closes_only_itself(cx: &mut TestAppContext) {
        use super::super::{is_open, open_id, open_select, Kind};
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(700.)));
        let picked = std::rc::Rc::new(Cell::new(None));
        let modal = |kind: Kind| Overlay { kind, ..Overlay::sheet("modal-1032", 80., 400., |_, _| div().w(u(400.)).h(u(200.)).into_any_element()) };
        let select = |cx: &mut VisualTestContext| {
            let picked = picked.clone();
            cx.update(|w, cx| {
                open_select("select-1032", Rect::new(300., 150., 160., 28.), vec!["Blank".into(), "Coder".into()], Some(0), move |i, _, _| picked.set(Some(i)), w, cx);
            });
            frame(cx);
            frame(cx);
        };
        for kind in [Kind::Free, Kind::Sheet { top: 80., width: 400. }] {
            cx.update(|w, cx| open(modal(kind.clone()), w, cx));
            frame(cx);
            select(cx);
            assert_eq!(cx.update(|_, cx| open_id(cx)).as_deref(), Some("select-1032"), "the select is on top");
            assert!(cx.update(|_, cx| is_open("modal-1032", cx)), "the modal stays open under it");
            cx.simulate_keystrokes("down enter");
            frame(cx);
            assert_eq!(picked.take(), Some(1), "the choice is applied");
            assert_eq!(cx.update(|_, cx| open_id(cx)).as_deref(), Some("modal-1032"), "picking closes only the select");
            select(cx);
            cx.simulate_keystrokes("escape");
            frame(cx);
            assert_eq!(cx.update(|_, cx| open_id(cx)).as_deref(), Some("modal-1032"), "Escape closes only the select");
            select(cx);
            cx.simulate_click(gpui::point(gpui::px(900.), gpui::px(650.)), gpui::Modifiers::none());
            frame(cx);
            assert_eq!(cx.update(|_, cx| open_id(cx)).as_deref(), Some("modal-1032"), "a click away closes only the select");
            assert_eq!(picked.take(), None, "nothing picked by Escape or a click away");
            cx.simulate_keystrokes("escape");
            frame(cx);
            assert_eq!(cx.update(|_, cx| open_id(cx)), None, "the next Escape closes the modal");
        }
        // A sheet opened over a modal still replaces it.
        cx.update(|w, cx| open(modal(Kind::Free), w, cx));
        cx.update(|w, cx| open(Overlay::sheet("other", 80., 300., |_, _| div().into_any_element()), w, cx));
        assert!(cx.update(|_, cx| !is_open("modal-1032", cx) && is_open("other", cx)), "a sheet replaces a modal");
    }

    /// 1031: a long toast grows to its max width and wraps its text; the action sits after the text, never over it;
    /// a short one keeps the 004 box.
    #[gpui::test]
    fn a_long_toast_wraps_and_its_action_sits_after_the_text(cx: &mut TestAppContext) {
        use super::super::toast::{Toast, HEIGHT, MAX_WIDTH, WIDTH};
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(700.)));
        cx.update(|_, cx| layer(cx).update(cx, |l, _| l.settle()));
        let long = "This Pilot could not start because the folder it works in was moved or deleted; pick another folder";
        cx.update(|_, cx| super::super::toast(Toast::error(long).action("Choose folder", None, |_, _| {}), cx));
        cx.update(|_, cx| super::super::toast(Toast::done("Saved"), cx));
        frame(cx);
        frame(cx);
        let b = |cx: &mut VisualTestContext, s: &str| cx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).expect(s);
        let (row, text, act) = (b(cx, "toast-1"), b(cx, "toast-1-text"), b(cx, "toast-1-action"));
        let w = |b: Bounds<Pixels>| f32::from(b.size.width);
        assert!((w(row) - MAX_WIDTH).abs() < 0.5, "a long toast grows to its max width: {row:?}");
        assert!(f32::from(text.size.height) > 30.0, "its text wraps onto more lines: {text:?}");
        assert!(f32::from(row.size.height) > HEIGHT, "and the toast grows taller: {row:?}");
        assert!(text.right() <= act.left(), "the action sits after the text, not over it: {text:?} {act:?}");
        assert!(act.right() <= row.right() && text.left() >= row.left(), "both inside the toast");
        let short = b(cx, "toast-2");
        assert!((w(short) - WIDTH).abs() < 0.5 && (f32::from(short.size.height) - HEIGHT).abs() < 0.5, "a short toast keeps the 004 box: {short:?}");
        assert!((f32::from(row.right()) - f32::from(short.right())).abs() < 0.5, "the stack is right-aligned");
        motion::set_rest(false);
    }

    /// An action that fails (it returns false: the run said why) leaves its notice up and unread; one that runs reads
    /// it and puts it away. The notice is found by what it is about.
    #[gpui::test]
    fn an_action_that_fails_leaves_its_notice_up_and_unread(cx: &mut TestAppContext) {
        use super::super::toast::Toast;
        use std::{cell::Cell, rc::Rc};
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(700.)));
        let read = Rc::new(Cell::new(0));
        let works = Rc::new(Cell::new(false));
        let (r, ok) = (read.clone(), works.clone());
        let notice = Toast::info("Desk PC linked through your GitHub account").about("k1").try_action("Remove", None, move |_, _| ok.get()).until_read(move |_, _| r.set(r.get() + 1));
        cx.update(|_, cx| super::super::toast(notice, cx));
        cx.update(|_, cx| layer(cx).update(cx, |l, _| l.settle()));
        frame(cx);
        frame(cx);
        assert!(cx.update(|_, cx| layer(cx).read(cx).shows_about("k1") && !layer(cx).read(cx).shows_about("k2")));
        let remove = cx.debug_bounds("toast-1-action").expect("Remove").center();
        cx.simulate_click(remove, gpui::Modifiers::none());
        frame(cx);
        assert!(cx.update(|_, cx| layer(cx).read(cx).shows_about("k1")), "a failed action leaves it up");
        assert_eq!(read.get(), 0, "and unread");
        works.set(true);
        cx.simulate_click(remove, gpui::Modifiers::none());
        frame(cx);
        assert_eq!(read.get(), 1, "an action that ran reads it");
        assert!(cx.update(|_, cx| !layer(cx).read(cx).shows_about("k1")), "and puts it away");
        motion::set_rest(false);
    }

    /// UI-RULES 5: toasts are 360 wide and stack with the older one tucked behind, its top 10 px showing.
    #[gpui::test]
    fn toasts_are_360_wide_and_stack_with_a_10_px_peek(cx: &mut TestAppContext) {
        use super::super::toast::Toast;
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(700.)));
        cx.update(|_, cx| super::super::toast(Toast::done("Saved"), cx));
        cx.update(|_, cx| super::super::toast(Toast::info("Scout joined #nova-pricing"), cx));
        // At rest: both entrances done, so neither is still rising.
        cx.update(|_, cx| layer(cx).update(cx, |l, _| l.settle()));
        frame(cx);
        frame(cx);
        let b = |cx: &mut VisualTestContext, s: &'static str| cx.debug_bounds(s).expect(s);
        let (older, newer) = (b(cx, "toast-1"), b(cx, "toast-2"));
        let w = |b: Bounds<Pixels>| f32::from(b.size.width);
        assert!((w(older) - 360.0).abs() < 0.5 && (w(newer) - 360.0).abs() < 0.5, "360 wide: {older:?} {newer:?}");
        assert!((f32::from(newer.top() - older.top()) - 10.0).abs() < 0.5, "the older toast peeks 10 px above: {older:?} {newer:?}");
        motion::set_rest(false);
    }

    /// The entrance box at scale `s` of the spec's .98-to-1 (4.4): it grows from the point of the
    /// placed rect the anchor touches, so the edge at the anchor stays put while the far edges
    /// open out; the second value pins the measured content inside the box at that same point.
    #[test]
    fn a_popover_scales_in_from_the_point_it_hangs_from() {
        let anchor = Rect::new(100.0, 40.0, 60.0, 20.0);
        let rect = Rect::new(100.0, 66.0, 200.0, 100.0);
        let (done, dx, dy) = scaled_frame(rect, Side::Bottom, anchor, 1.0);
        assert_eq!(done, rect);
        assert_eq!((dx, dy), (0.0, 0.0));
        // Below a trigger centred at x=130: the top edge hangs, the box opens about x=130.
        let (f, dx, dy) = scaled_frame(rect, Side::Bottom, anchor, 0.98);
        assert_eq!(f.y, rect.y, "the edge at the anchor stays put");
        assert_eq!(f.h, 98.0);
        assert!((f.x - 100.6).abs() < 1e-3, "the box opens about the anchor's x, not its own corner: {f:?}");
        assert!((dx + 0.6).abs() < 1e-3 && dy.abs() < 1e-3, "content pinned at the same point: {dx} {dy}");
        // One above its trigger grows from the bottom edge; one to the right from the left edge.
        assert_eq!(scaled_frame(rect, Side::Top, anchor, 0.98).0.bottom(), rect.bottom());
        assert_eq!(scaled_frame(rect, Side::Right, anchor, 0.98).0.x, rect.x);
    }

    /// Drawn: a menu part way through its 160 ms `MENU_IN` entrance (was 120 ms `POP_IN`) is part way through the scale
    /// — smaller than its place and hung from the anchor's edge — then full at rest.
    /// Contract change (people open things several times in a row, or close one at once): the scale rides a spring that
    /// can turn back mid-flight, so "at rest" is the spring's rest (`spring::POP_IN`, about 310 ms), no longer the
    /// fade's 160 ms end.
    #[gpui::test]
    fn an_opening_popover_scales_up_from_its_anchor(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        let t0 = Instant::now();
        at(t0, 0);
        cx.update(|window, cx| {
            open(
                Overlay::popover("p", Rect::new(40., 40., 20., 20.), Placement::new(Side::Bottom, Align::Start), |_, _| {
                    div().w(u(120.)).h(u(60.)).into_any_element()
                }),
                window,
                cx,
            )
        });
        frame(cx);
        frame(cx);
        at(t0, 30);
        frame(cx);
        let b = cx.debug_bounds("overlay-surface").expect("the surface draws");
        // Contract change Nov 27 2026: .94 to 1 (was .98, which is above 119 px here and read as no growth at all).
        assert!(f32::from(b.size.width) < 119.0 && f32::from(b.size.width) > 112.8, "early in the scale up from POP.scale_from: {b:?}");
        assert!(f32::from(b.size.height) < 60.0, "{b:?}");
        at(t0, 400);
        frame(cx);
        let b = cx.debug_bounds("overlay-surface").expect("the surface draws");
        assert_eq!((f32::from(b.size.width), f32::from(b.size.height)), (120.0, 60.0), "full at rest");
        motion::set_virtual_now(None);
    }

    /// Menus want smoothing, motion and blur: a menu grows from its anchor over a clear scale,
    /// its box drawn as its sweep over the shutter while it grows (the least covering sample inside the surface), and
    /// shrinks back toward the anchor as it fades out. With blur off, and at rest, it is the plain box.
    /// The scale went to .96, so the specimen is a wide menu (480): on .96 a 240 one sweeps
    /// under a pixel over the shutter. The drop-in spring then starts from rest, where the ease-out started at its
    /// fastest, so its first 20 ms sweep about half as far: the specimen is 960.
    #[gpui::test]
    fn a_menu_grows_with_a_motion_blur_and_shrinks_back_as_it_closes(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
        let pop = || Overlay::popover("p", Rect::new(40., 40., 20., 20.), Placement::new(Side::Bottom, Align::Start), |_, _| div().w(u(960.)).h(u(160.)).into_any_element());
        for on in [true, false] {
            motion::blur::set_enabled(on);
            let t0 = Instant::now() + Duration::from_secs(if on { 0 } else { 10 });
            at(t0, 0);
            cx.update(|window, cx| open(pop(), window, cx));
            frame(cx);
            frame(cx);
            at(t0, 20);
            frame(cx);
            let b = cx.debug_bounds("overlay-surface").expect("the surface draws");
            assert!(f32::from(b.size.width) < 960.0 * 0.97, "early on the menu is clearly smaller than its place: {b:?}");
            let trail = cx.debug_bounds("overlay-blur");
            if on {
                let trail = trail.expect("while it grows, its sweep is drawn");
                assert!(trail.size.width < b.size.width - gpui::px(1.) && trail.left() >= b.left() && trail.top() >= b.top(), "the earliest sample sits inside the surface: {trail:?} in {b:?}");
            } else {
                assert!(trail.is_none(), "blur off: the plain box");
            }
            at(t0, 400);
            frame(cx);
            assert!(cx.debug_bounds("overlay-blur").is_none(), "at rest: no sweep");
            cx.update(close);
            at(t0, 400 + 40);
            frame(cx);
            let g = cx.debug_bounds("overlay-ghost-surface").expect("the closing menu draws");
            assert!(f32::from(g.size.width) < 959.0 && f32::from(g.size.width) > 960.0 * present::POP.scale_from - 0.5, "closing, it shrinks toward its anchor: {g:?}");
            assert!((f32::from(g.left()) - 40.0).abs() < 1.5 && (f32::from(g.top()) - 60.0).abs() < 8.0, "held at the anchor's corner: {g:?}");
            at(t0, 400 + 200);
            frame(cx);
            frame(cx);
        }
        motion::blur::set_enabled(true);
        motion::set_virtual_now(None);
    }

    /// The @ menu's pop up shows its motion and blur: every
    /// kit menu and popover grows from .96 at its anchor and fades in over 160 ms eased out, closes in 100 ms, opens
    /// and closes at once under reduced motion, and asks for no frame once it rests.
    /// Contract change (people close and open it again): the growth rides a spring that turns
    /// back from where it is, so the menu is whole once that spring rests (`spring::POP_IN`, about 310 ms) rather than
    /// when the 160 ms fade ends; the fade and the 100 ms close are unchanged.
    #[gpui::test]
    fn a_menu_opens_over_160_ms_closes_in_100_and_rests_without_frames(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        let pop = || Overlay::popover("p", Rect::new(40., 40., 20., 20.), Placement::new(Side::Bottom, Align::Start), |_, _| div().w(u(120.)).h(u(60.)).into_any_element());
        let width = |cx: &mut VisualTestContext| f32::from(cx.debug_bounds("overlay-surface").expect("the surface draws").size.width);
        let ghost = |cx: &mut VisualTestContext| cx.update(|_, cx| layer(cx).read(cx).closing.is_some());
        // Frames asked for by one draw now: the asks of the frames drawn before it are delivered first.
        let rest_frames = |cx: &mut VisualTestContext| cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx)
        });
        let t0 = Instant::now();
        at(t0, 0);
        cx.update(|window, cx| open(pop(), window, cx));
        frame(cx);
        frame(cx);
        at(t0, 10);
        frame(cx);
        let w = width(cx);
        assert!((120.0 * 0.96 - 0.5..120.0).contains(&w), "it starts at .96 of its size: {w}");
        assert!(rest_frames(cx) > 0, "while it moves it asks for frames (the control for the rest checks)");
        at(t0, 100);
        frame(cx);
        assert!(width(cx) < 120.0, "still growing at 100 ms of its 160 (the old 120 ms pop was whole by then): {}", width(cx));
        at(t0, 340);
        frame(cx);
        assert_eq!(width(cx), 120.0, "full once its spring rests");
        frame(cx);
        assert_eq!(rest_frames(cx), 0, "an open menu at rest asks for no frame");
        cx.update(close);
        at(t0, 340 + 90);
        frame(cx);
        assert!(ghost(cx), "still closing at 90 ms of its 100");
        at(t0, 340 + 110);
        frame(cx);
        assert!(!ghost(cx), "closed after its 100 ms");
        frame(cx);
        assert_eq!(rest_frames(cx), 0, "a closed menu asks for no frame");
        // Reduced motion: whole on the first frame it shows, gone on the first frame after it closes.
        cx.update(|_, cx| cx.set_reduce_motion(true));
        at(t0, 1000);
        cx.update(|window, cx| open(pop(), window, cx));
        frame(cx);
        frame(cx);
        assert_eq!(width(cx), 120.0, "reduced motion opens at full size");
        assert_eq!(rest_frames(cx), 0, "and at once: no frame asked for a fade");
        cx.update(close);
        frame(cx);
        assert!(!ghost(cx), "reduced motion closes at once");
        assert!(cx.debug_bounds("overlay-ghost-surface").is_none());
        cx.update(|_, cx| cx.set_reduce_motion(false));
        motion::set_virtual_now(None);
    }

    /// People open things several times in a row, or close and open them at once; Apple's interruptible-by-default: a
    /// popover closed 40 % into its growth turns back from where it is by the next frame, and opened again while it
    /// still leaves turns back in again. Its box never jumps (it never restarts from .96 and never waits to finish),
    /// and open, close, open is whole and asks for no frame within one settle of the spring. The control: another
    /// popover opened over the leaving one starts from .96, and the same check sees that jump. Under reduced motion the
    /// same three presses land whole at once.
    #[gpui::test]
    fn a_popover_closed_and_reopened_mid_flight_turns_back_from_where_it_is(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
        let pop = |id: &'static str| {
            Overlay::popover(id, Rect::new(40., 40., 20., 20.), Placement::new(Side::Bottom, Align::Start), |_, _| div().w(u(960.)).h(u(160.)).into_any_element()).sized(|_| (960., 160.))
        };
        // The drawn box's width, live or leaving.
        let width = |cx: &mut VisualTestContext| {
            let b = cx.debug_bounds("overlay-surface").or_else(|| cx.debug_bounds("overlay-ghost-surface")).expect("a surface draws");
            f32::from(b.size.width)
        };
        let rest_frames = |cx: &mut VisualTestContext| cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx)
        });
        // Open at 0 (shown one frame in), close at 32 ms (40 % of its growth), reopen `again` at 72 ms; the widths every
        // 2 ms to `end`. A wide specimen, so a jump stands well clear of the pixel snapping of its edges.
        let run = |cx: &mut VisualTestContext, t0: Instant, again: &'static str, end: u64| {
            at(t0, 0);
            cx.update(|window, cx| open(pop("p"), window, cx));
            frame(cx);
            let mut seen = vec![];
            for ms in (0..=end).step_by(2) {
                at(t0, ms);
                if ms == 32 {
                    cx.update(close);
                }
                if ms == 72 {
                    cx.update(|window, cx| open(pop(again), window, cx));
                }
                frame(cx);
                seen.push(width(cx));
            }
            seen
        };
        let biggest_step = |seen: &[f32]| seen.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        let t0 = Instant::now();
        let seen = run(cx, t0, "p", 72 + 360);
        let at_close = seen[32 / 2];
        assert!(at_close > 960.0 * 0.96 + 4.0 && at_close < 956.0, "closed part way through its growth: {at_close}");
        assert!(seen[72 / 2] < 958.0 && seen[72 / 2 - 1] < 958.0, "still leaving when it is opened again: {}", seen[72 / 2]);
        // It turns back at once: a frame (16 ms) after the close its box is smaller, a frame after the reopen bigger.
        assert!(seen[(32 + 16) / 2] < at_close - 1.0, "a frame after the close it has gone back: {} from {at_close}", seen[(32 + 16) / 2]);
        assert!(seen[(72 + 16) / 2] > seen[72 / 2] + 1.0, "a frame after the reopen it grows again: {} from {}", seen[(72 + 16) / 2], seen[72 / 2]);
        let step = biggest_step(&seen);
        assert!(step < 2.5, "its box never jumps through close and reopen: {step} px in 2 ms");
        assert_eq!(seen.last().copied(), Some(960.0), "open, close, open is whole within one settle");
        assert_eq!(rest_frames(cx), 0, "and asks for no frame once it rests");
        cx.update(close);
        at(t0, 2000);
        frame(cx);
        frame(cx);
        // The control: a different popover over the leaving one starts from .96, a jump the check sees.
        let t1 = t0 + Duration::from_secs(10);
        let seen = run(cx, t1, "q", 100);
        assert!(biggest_step(&seen) > 4.0, "a restart from .96 is seen as a jump: {}", biggest_step(&seen));
        cx.update(close);
        at(t1, 2000);
        frame(cx);
        frame(cx);
        // Reduced motion: whole on every frame it shows, gone at once when closed.
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let t2 = t0 + Duration::from_secs(20);
        at(t2, 0);
        cx.update(|window, cx| open(pop("p"), window, cx));
        frame(cx);
        assert_eq!(width(cx), 960.0, "reduced motion: whole on its first frame");
        cx.update(close);
        frame(cx);
        assert!(cx.debug_bounds("overlay-ghost-surface").is_none(), "reduced motion: gone at once");
        cx.update(|window, cx| open(pop("p"), window, cx));
        frame(cx);
        assert_eq!(width(cx), 960.0, "reduced motion: whole again at once");
        assert_eq!(rest_frames(cx), 0, "reduced motion asks for no frame");
        cx.update(close);
        frame(cx);
        cx.update(|_, cx| cx.set_reduce_motion(false));
        motion::set_virtual_now(None);
    }

    /// Review (PR 1285, finding 3): while a modal is open, key presses stay on the layer — none
    /// reaches a page-level handler under it; once it closes the page sees keys again.
    #[gpui::test]
    fn keys_do_not_reach_the_page_under_a_modal(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let hits = std::rc::Rc::new(Cell::new(0_u32));
        struct Page {
            hits: std::rc::Rc<Cell<u32>>,
            focus: FocusHandle,
        }
        impl Render for Page {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let hits = self.hits.clone();
                div()
                    .size_full()
                    .track_focus(&self.focus)
                    .on_key_down(move |_, _, _| hits.set(hits.get() + 1))
                    .child(layer(cx))
            }
        }
        let (page, cx) = cx.add_window_view({
            let hits = hits.clone();
            move |_, cx| Page { hits, focus: cx.focus_handle() }
        });
        cx.update(|w, cx| {
            let h = page.read(cx).focus.clone();
            w.focus(&h, cx);
        });
        cx.simulate_keystrokes("j");
        assert_eq!(hits.get(), 1, "with nothing open the page sees keys");
        cx.update(|w, cx| open(Overlay::sheet("keys-modal", 80., 400., |_, _| div().into_any_element()), w, cx));
        frame(cx);
        cx.simulate_keystrokes("j");
        assert_eq!(hits.get(), 1, "under a modal the key stays on the layer");
        cx.simulate_keystrokes("escape");
        frame(cx);
        cx.simulate_keystrokes("j");
        assert_eq!(hits.get(), 2, "closed, the page sees keys again");
    }

    /// Tab inside an open modal moves focus to the modal's own control (the layer does it: the page's Tab
    /// handler is under the layer and never sees the key), and the page still sees nothing.
    #[gpui::test]
    fn tab_moves_focus_to_a_control_inside_the_modal(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let hits = std::rc::Rc::new(Cell::new(0_u32));
        struct Page {
            hits: std::rc::Rc<Cell<u32>>,
            focus: FocusHandle,
        }
        impl Render for Page {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let hits = self.hits.clone();
                div()
                    .size_full()
                    .track_focus(&self.focus)
                    .on_key_down(move |_, _, _| hits.set(hits.get() + 1))
                    .child(layer(cx))
            }
        }
        let (page, cx) = cx.add_window_view({
            let hits = hits.clone();
            move |_, cx| Page { hits, focus: cx.focus_handle() }
        });
        let inside = cx.update(|w, cx| {
            let h = page.read(cx).focus.clone();
            w.focus(&h, cx);
            cx.focus_handle().tab_stop(true).tab_index(0)
        });
        let stop = inside.clone();
        cx.update(|w, cx| {
            let content = move |_: &mut Window, _: &mut gpui::App| div().w(u(80.)).h(u(30.)).track_focus(&stop).into_any_element();
            open(Overlay::sheet("tab-modal", 80., 400., content), w, cx)
        });
        frame(cx);
        assert!(!cx.update(|w, _| inside.is_focused(w)), "the layer holds focus as the modal opens");
        cx.simulate_keystrokes("tab");
        assert!(cx.update(|w, _| inside.is_focused(w)), "Tab reached the control inside the modal");
        assert_eq!(hits.get(), 0, "and the page under it saw no key");
    }

    /// Audit r9: a popover cut to the window fades its last rows (the fold reads scrollable); one
    /// that fits draws no fade.
    #[gpui::test]
    fn a_cut_popover_fades_its_fold(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        let pop = |h: f32| {
            Overlay::popover("p", Rect::new(40., 40., 20., 20.), Placement::new(Side::Bottom, Align::Start), move |_, _| {
                div().w(u(120.)).h(u(h)).into_any_element()
            })
        };
        cx.update(|window, cx| open(pop(5000.), window, cx));
        frame(cx);
        frame(cx);
        assert!(cx.debug_bounds("overlay-more-fade").is_some(), "a cut popover fades its fold");
        cx.update(|_, cx| {
            layer(cx).update(cx, |l, _| {
                let s = &l.open.as_ref().unwrap().scroll;
                s.set_offset(gpui::point(gpui::px(0.), -s.max_offset().y));
            })
        });
        frame(cx);
        assert!(cx.debug_bounds("overlay-more-fade").is_none(), "at the end nothing is under the fold");
        cx.update(close);
        cx.update(|window, cx| open(pop(60.), window, cx));
        frame(cx);
        frame(cx);
        assert!(cx.debug_bounds("overlay-more-fade").is_none(), "a popover that fits shows no fade");
    }

    /// A cut popover's fold band is the popover's own (it was drawn beside the popover, so it
    /// stood at full strength while the popover faded in or out). Mid-fade, opening and closing, the band is no
    /// stronger than the popover and lies inside its box as it scales. The closing popover keeps what it showed: its
    /// band, its scroll and its clip, so nothing jumps or spills as it leaves. The control: at rest the same reading
    /// finds the band drawn whole.
    #[gpui::test]
    fn a_cut_popovers_fold_band_fades_and_scales_with_it(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(600.), gpui::px(400.)));
        let pop = || {
            Overlay::popover("p", Rect::new(40., 40., 20., 20.), Placement::new(Side::Bottom, Align::Start), |_, _| {
                div().w(u(120.)).children((0..40).map(|i| div().debug_selector(move || format!("cut-row-{i}")).w_full().h(u(40.)))).into_any_element()
            })
        };
        // The band as painted: its box, and the strongest stop of the gradient quad drawn there.
        let band = |cx: &mut VisualTestContext| {
            let b = cx.debug_bounds("overlay-more-fade")?;
            let (s, quads) = cx.update(|w, _| (w.scale_factor(), w.painted_quads()));
            let a = quads
                .iter()
                .filter(|q| (q.bounds.origin.x.0 - f32::from(b.left()) * s).abs() < 1.0 && (q.bounds.origin.y.0 - f32::from(b.top()) * s).abs() < 1.0)
                .filter_map(|q| q.background.gradient_stops())
                .map(|[a, b]| a.color.a.max(b.color.a))
                .fold(None, |m: Option<f32>, a| Some(m.map_or(a, |m| m.max(a))))?;
            Some((b, a))
        };
        let inside = |b: Bounds<Pixels>, o: Bounds<Pixels>| b.left() >= o.left() - gpui::px(0.01) && b.right() <= o.right() + gpui::px(0.01) && b.top() >= o.top() - gpui::px(0.01) && b.bottom() <= o.bottom() + gpui::px(0.01);
        let fill = cx.update(|_, cx| cx.theme().raised.a);
        let t0 = Instant::now();
        at(t0, 0);
        cx.update(|window, cx| open(pop(), window, cx));
        frame(cx);
        frame(cx);
        at(t0, 40);
        frame(cx);
        let a = cx.update(|_, cx| layer(cx).read(cx).open.as_ref().and_then(|o| o.pose).map(|p| p.alpha())).expect("open");
        assert!(a > 0.05 && a < 0.8, "40 ms in it is part way through its fade: {a}");
        let (b, ba) = band(cx).expect("a cut popover draws its band as it opens");
        let surface = cx.debug_bounds("overlay-surface").expect("the surface draws");
        assert!(surface.size.width < gpui::px(119.0), "40 ms in it is still scaled: {surface:?}");
        assert!(ba <= a * fill + 0.01, "opening, the band is no stronger than the popover: {ba} over {a}");
        assert!(inside(b, surface), "opening, the band lies inside the popover's box: {b:?} in {surface:?}");
        at(t0, 400);
        frame(cx);
        let (_, rest) = band(cx).expect("at rest the band draws");
        assert!(rest >= fill - 0.01, "the control: at rest the reading finds the band whole: {rest} of {fill}");
        cx.update(|_, cx| layer(cx).update(cx, |l, _| l.open.as_ref().unwrap().scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(-200.)))));
        frame(cx);
        let shown = |cx: &mut VisualTestContext| {
            cx.debug_selectors_visible().into_iter().filter(|(n, v)| n.starts_with("cut-row-") && v.size.height > gpui::px(0.5)).collect::<Vec<_>>()
        };
        let first = |rows: &[(String, Bounds<Pixels>)]| rows.iter().min_by(|a, b| a.1.top().partial_cmp(&b.1.top()).unwrap()).map(|r| r.0.clone());
        let top_before = first(&shown(cx)).expect("rows show");
        cx.update(close);
        at(t0, 400 + 40);
        frame(cx);
        let a = cx.update(|_, cx| layer(cx).read(cx).closing.as_ref().and_then(|o| o.pose).map(|p| p.alpha())).expect("closing");
        assert!(a > 0.05 && a < 0.95, "40 ms into the close it is part way out: {a}");
        let ghost = cx.debug_bounds("overlay-ghost-surface").expect("the closing popover draws");
        let (b, ba) = band(cx).expect("the closing popover keeps its band");
        assert!(ba <= a * fill + 0.01, "closing, the band is no stronger than the popover: {ba} over {a}");
        assert!(inside(b, ghost), "closing, the band lies inside the popover's box: {b:?} in {ghost:?}");
        let rows = shown(cx);
        assert!(rows.iter().all(|(_, v)| inside(*v, ghost)), "closing, its rows show only inside its box: {rows:?} in {ghost:?}");
        assert_eq!(first(&rows), Some(top_before), "closing, it keeps its scroll");
        at(t0, 400 + 400);
        frame(cx);
        frame(cx);
        motion::set_virtual_now(None);
    }

    /// The layer painted in the page's order, so a page's own popover (a hover card, a reaction
    /// picker, a tooltip: a deferred draw at any priority) that was open as a sheet opened drew over the sheet. Opening
    /// an overlay tells the page first ([`super::super::on_open`]) so it can close them, and the layer always paints
    /// over them. What an overlay itself defers (a submenu) still paints over the overlay. The control: the page's card
    /// is drawn, where the sheet covers it.
    #[gpui::test]
    fn the_layer_paints_over_the_pages_own_popovers_and_tells_the_page_it_opens(cx: &mut TestAppContext) {
        struct Page {
            _heard: gpui::Subscription,
        }
        impl Render for Page {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let card = div().debug_selector(|| "page-card".into()).w(u(300.)).h(u(200.)).bg(gpui::red());
                div()
                    .size_full()
                    .relative()
                    .child(div().absolute().left(u(150.)).top(u(100.)).child(gpui::deferred(card).with_priority(9)))
                    .child(layer(cx))
            }
        }
        cx.update(crate::theme::init);
        let heard = std::rc::Rc::new(Cell::new(0));
        let (_page, cx) = cx.add_window_view({
            let heard = heard.clone();
            move |_, cx| Page { _heard: super::super::on_open(cx, move |_, _| heard.set(heard.get() + 1)) }
        });
        cx.simulate_resize(gpui::size(gpui::px(800.), gpui::px(600.)));
        frame(cx);
        cx.run_until_parked();
        assert_eq!(heard.get(), 0, "nothing opened yet");
        let t0 = Instant::now();
        at(t0, 0);
        let content = |_: &mut Window, _: &mut gpui::App| {
            let nested = div().debug_selector(|| "sheet-nested".into()).w(u(40.)).h(u(40.)).bg(gpui::blue());
            div().w(u(400.)).h(u(240.)).child(gpui::deferred(nested)).into_any_element()
        };
        cx.update(|w, cx| open(Overlay::sheet("fl2-sheet", 80., 400., content), w, cx));
        cx.run_until_parked();
        assert_eq!(heard.get(), 1, "the page hears the overlay open before it is drawn");
        at(t0, 600);
        frame(cx);
        frame(cx);
        let order: Vec<String> = cx.debug_selectors().into_iter().map(|(n, _)| n).collect();
        let pos = |n: &str| order.iter().position(|s| s == n);
        let (card, sheet, nested) = (pos("page-card"), pos("overlay-sheet"), pos("sheet-nested"));
        let (cb, sb) = (cx.debug_bounds("page-card").expect("the control: the page's card draws"), cx.debug_bounds("overlay-sheet").expect("the sheet draws"));
        assert!(cb.intersects(&sb), "the control: the sheet lies over the card: {cb:?} {sb:?}");
        assert!(card.is_some() && sheet.is_some() && nested.is_some(), "all three draw: {order:?}");
        assert!(card < sheet, "the sheet paints over the page's card: {order:?}");
        assert!(nested > sheet, "what the sheet defers paints over the sheet: {order:?}");
        motion::set_virtual_now(None);
    }

    /// Review (PR 1285, finding 5): `ToastStack::bottom` uses the toast's real wrapped height, so a
    /// two-line toast still keeps its `clear_of` control uncovered.
    #[gpui::test]
    fn a_wrapped_toast_stays_clear_of_its_control(cx: &mut TestAppContext) {
        use super::super::toast::{Toast, GAP};
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(400.)));
        let long = "This Pilot could not start because the folder it works in was moved or deleted; pick another folder";
        // Where the stack sits at its rest bottom: this control's bottom edge overlaps only the
        // wrapped toast's extra height, which a fixed-HEIGHT `bottom` does not count.
        let control = Rect::new(900., 210., 80., 48.);
        cx.update(|_, cx| super::super::toast(Toast::error(long).clear_of(control), cx));
        cx.update(|_, cx| layer(cx).update(cx, |l, _| l.settle()));
        frame(cx);
        frame(cx);
        let b = cx.debug_bounds("toast-1").expect("the toast is drawn");
        assert!(f32::from(b.bottom()) <= control.y - GAP + 0.5, "the stack rises above the control: {b:?} vs {control:?}");
        motion::set_rest(false);
    }
}
