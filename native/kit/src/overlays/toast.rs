//! COMPONENTS D "Toast" (004, UI-RULES 5): a stack at the bottom right, [`WIDTH`] wide (1031: longer text wraps),
//! the older ones tucked behind the newest with a [`PEEK`] showing, the pop-up shell's corners, raised fill, 0.5 px outline,
//! toast shadow; icon 14 at inset 12, text 13/500 at inset 37, an optional secondary button after the text and a quiet
//! Later after it, inset 12 from the right.
//! The same toast raised again while it shows is one toast whose dwell starts over, not a second one.
//!
//! Timing (ui-motion-and-spacing 4.7): fade + 8 px rise in over the `TOAST` tier on the `out`
//! curve, out at 0.7x on `in` while it slides right and its slot closes, so the rest glide down.
//! Done, info and warnings dwell for their reading time ([`dwell`]), errors until their action runs or they are clicked;
//! the dwell pauses while the pointer rests on a toast. At most three show; a fourth pushes the
//! oldest out. A notice that waits to be read ([`Toast::until_read`]) stays apart from that: it leaves only when the
//! person reads it. The newest is at the bottom, nearest the corner. A toast about a control keeps the stack clear of
//! it (`clear_of`): the stack rises above the control instead of covering it.
//!
//! Errors are one short line in plain words; the raw error text goes in `detail`, shown only in the
//! ink tooltip when the pointer rests on the toast (orchestrator, Nov 5).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{div, App, Div, ElementId, InteractiveElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};

use crate::icons::icon;
use crate::motion::{self, ease, Ease};
use crate::theme::ActiveTheme;
use crate::typeface::{label, Role};
use crate::units::{radius, sp_5, sp_6, u};

use super::glyphs::glyph;
use super::{GlyphButton, KitTooltip};

pub const MAX_SHOWN: usize = 3;
/// Spec 4.7 entrance: the `TOAST` tier on the `out` curve.
const ENTER: Ease = ease::TOAST;
/// Spec 2.1: an exit runs at 0.7x its entrance tier; 4.7 puts the toast's on `in`.
fn exit_ease() -> Ease {
    ease::TOAST_OUT
}
/// A leaving toast slides this far right (CSS px).
const SLIDE: f32 = 16.0;
/// The stack's corner 24 from the right edge and 96 from the bottom (clear of the composer). Measured on 004 as 23.5
/// and 95.5; put on the 4 px grid in the spacing pass (Nov 22 2026).
pub const RIGHT: f32 = 24.0;
pub const BOTTOM: f32 = 96.0;
/// UI-RULES 5: every toast is 360 wide; longer text wraps.
pub const WIDTH: f32 = 360.0;
/// The widest a toast grows for its text before the text wraps (1031): the same 360.
pub const MAX_WIDTH: f32 = WIDTH;
/// How much of each older toast shows above the one stacked in front of it (UI-RULES 5).
pub const PEEK: f32 = 10.0;
/// Above and below the text: a single 18 px line still sits in the 45 px box, and wrapped lines keep off its edges.
const TEXT_PAD_Y: f32 = 8.0;
pub const HEIGHT: f32 = 45.0;
/// The same inset on both sides, from the icon on the left and the last button on the right.
const INSET: f32 = sp_6;
/// Between stacked toasts: 8, on the grid (was 7, off it).
pub const GAP: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    /// check, `--ok`
    Done,
    /// alert-triangle, `--warn`
    Warn,
    /// x, `--bad-toast`
    Error,
    /// sparkle, text-1
    Info,
}

/// Reading time (UI-RULES 5): [`motion::overlay::TOAST_BASE`] plus [`motion::overlay::TOAST_PER_WORD`] a word,
/// capped at [`motion::overlay::TOAST_CAP`].
pub fn dwell(text: &str) -> Duration {
    use motion::overlay::{TOAST_BASE, TOAST_CAP, TOAST_PER_WORD};
    (TOAST_BASE + TOAST_PER_WORD * text.split_whitespace().count() as u32).min(TOAST_CAP)
}

impl ToastKind {
    /// How long a toast of this kind saying `text` stays: its reading time; errors stay until acted on.
    pub fn ttl(self, text: &str) -> Option<Duration> {
        match self {
            ToastKind::Error => None,
            _ => Some(dwell(text)),
        }
    }
}

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
/// An action's run: false when it failed (it said why), so its toast stays as it was.
type Act = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

#[derive(Clone)]
pub struct Toast {
    id: u64,
    pub kind: ToastKind,
    pub text: SharedString,
    /// The raw cause, shown on hover only.
    pub detail: Option<SharedString>,
    action: Option<(SharedString, Option<&'static str>, Act)>,
    /// A quiet text button before the action ("Later"); running it dismisses the toast too.
    later: Option<(SharedString, Handler)>,
    ttl: Option<Duration>,
    born: Option<Instant>,
    leaving: Option<Instant>,
    /// Dwell the pointer already held back, and the hold in progress.
    paused: Duration,
    pause_since: Option<Instant>,
    clear_of: Option<super::Rect>,
    /// How many times it was raised while it showed (1031: a repeat is this toast again, counted here).
    raised: u32,
    /// Its height as last drawn at rest (CSS px): a leaving toast's slot closes from it, wrapped or not.
    drawn_h: Rc<Cell<f32>>,
    /// Waits to be read ([`Toast::until_read`]): what runs when the person reads it.
    read: Option<Handler>,
    /// What it is about ([`Toast::about`]).
    about: Option<SharedString>,
}

/// A core refusal reaches a toast as its JSON body (`{"code":"not_allowed","detail":"Personal cannot be shared"}`): a
/// toast says it in words instead, the detail as a sentence, else a plain line for the code. Any other text stays.
fn words(text: SharedString) -> SharedString {
    let Some(v) = text.trim().starts_with('{').then(|| serde_json::from_str::<serde_json::Value>(text.trim()).ok()).flatten() else { return text };
    let said = ["detail", "message", "error"].iter().find_map(|k| v[*k].as_str()).map(str::trim).filter(|d| !d.is_empty());
    match (said, v["code"].as_str()) {
        (Some(d), _) => {
            let mut c = d.chars();
            let head: String = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
            if head.ends_with(['.', '!', '?']) { head.into() } else { format!("{head}.").into() }
        }
        (None, Some("not_allowed")) => "That is not allowed here.".into(),
        (None, Some(_)) => "That could not be done.".into(),
        (None, None) => text,
    }
}

impl Toast {
    pub fn new(kind: ToastKind, text: impl Into<SharedString>) -> Self {
        let text: SharedString = words(text.into());
        Self { id: 0, kind, ttl: kind.ttl(&text), text, detail: None, action: None, later: None, born: None, leaving: None, paused: Duration::ZERO, pause_since: None, clear_of: None, raised: 1, drawn_h: Rc::new(Cell::new(HEIGHT)), read: None, about: None }
    }
    /// The control (layer CSS px) this toast speaks about: while it shows, the stack never covers it.
    pub fn clear_of(mut self, r: super::Rect) -> Self {
        self.clear_of = Some(r);
        self
    }
    pub fn done(text: impl Into<SharedString>) -> Self {
        Self::new(ToastKind::Done, text)
    }
    pub fn warn(text: impl Into<SharedString>) -> Self {
        Self::new(ToastKind::Warn, text)
    }
    pub fn error(text: impl Into<SharedString>) -> Self {
        Self::new(ToastKind::Error, text)
    }
    pub fn info(text: impl Into<SharedString>) -> Self {
        Self::new(ToastKind::Info, text)
    }
    /// A secondary button ("View", "Raise", refresh "Retry"); running it dismisses the toast.
    pub fn action(mut self, text: impl Into<SharedString>, icon: Option<&'static str>, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.action = Some((text.into(), icon, Rc::new(move |w: &mut Window, cx: &mut App| {
            f(w, cx);
            true
        })));
        self
    }
    /// A secondary button whose run can fail: when `f` returns false (it said why) the toast stays as it was, unread.
    pub fn try_action(mut self, text: impl Into<SharedString>, icon: Option<&'static str>, f: impl Fn(&mut Window, &mut App) -> bool + 'static) -> Self {
        self.action = Some((text.into(), icon, Rc::new(f)));
        self
    }
    /// What the notice is about (a computer's key): the app finds the one showing by it ([`ToastStack::shows_about`]),
    /// whatever its words say now.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = Some(about.into());
        self
    }
    /// A quiet text button before the action ("Later"); running it dismisses the toast.
    pub fn later(mut self, text: impl Into<SharedString>, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.later = Some((text.into(), Rc::new(f)));
        self
    }
    /// The raw cause (an OS error, a status code), shown in the hover tooltip only.
    pub fn detail(mut self, text: impl Into<SharedString>) -> Self {
        self.detail = Some(words(text.into()));
        self
    }
    /// Waits to be read: it stays until the person clicks it or runs its action, newer toasts never push it out, and the
    /// same words raised again are another notice. `read` runs when the person reads it (the click or the action).
    pub fn until_read(mut self, read: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.read = Some(Rc::new(read));
        self.ttl = None;
        self
    }
    /// Overrides how long it stays (`None` = until dismissed).
    pub fn ttl(mut self, ttl: Option<Duration>) -> Self {
        self.ttl = ttl;
        self
    }
    pub fn id(&self) -> u64 {
        self.id
    }
    /// The dwell's end at `now`: held time counts, and a hold in progress moves the deadline with the clock.
    fn expires_at(&self, now: Instant) -> Option<Instant> {
        let mut at = self.born? + self.ttl? + self.paused;
        if let Some(s) = self.pause_since {
            at += now.saturating_duration_since(s);
        }
        Some(at)
    }

    /// The dwell's fixed end once unpaused; `None` while the pointer holds it (or it never expires).
    fn deadline(&self) -> Option<Instant> {
        if self.pause_since.is_some() {
            return None;
        }
        Some(self.born? + self.ttl? + self.paused)
    }
}

/// The stack's state. Pure: every method takes the time, so tests drive it with any clock.
#[derive(Default)]
pub struct ToastStack {
    items: Vec<Toast>,
    next_id: u64,
}

impl ToastStack {
    pub fn push(&mut self, t: Toast) -> u64 {
        self.push_at(motion::now(), t)
    }

    pub fn push_at(&mut self, now: Instant, mut t: Toast) -> u64 {
        // 1031: the same toast again while it shows is that one toast, its dwell restarted (no second row, no replayed
        // entrance); the newer action and control replace the old.
        let fold = |o: &Toast| o.leaving.is_none() && o.read.is_none() && t.read.is_none() && o.kind == t.kind && o.text == t.text && o.detail == t.detail;
        if let Some(old) = self.items.iter_mut().find(|o| fold(o)) {
            old.paused = old.born.map_or(Duration::ZERO, |b| now.saturating_duration_since(b));
            old.pause_since = old.pause_since.map(|_| now);
            old.ttl = t.ttl;
            old.action = t.action.or(old.action.take());
            old.later = t.later.or(old.later.take());
            old.clear_of = t.clear_of.or(old.clear_of);
            old.raised += 1;
            return old.id;
        }
        self.next_id += 1;
        t.id = self.next_id;
        t.born.get_or_insert(now);
        self.items.push(t);
        // A notice that waits to be read neither counts nor goes.
        let shown = self.items.iter().filter(|t| t.leaving.is_none() && t.read.is_none()).count();
        if shown > MAX_SHOWN {
            if let Some(old) = self.items.iter_mut().find(|t| t.leaving.is_none() && t.read.is_none()) {
                old.leaving = Some(now);
            }
        }
        self.next_id
    }

    pub fn dismiss(&mut self, id: u64) {
        self.dismiss_at(motion::now(), id)
    }

    pub fn dismiss_at(&mut self, now: Instant, id: u64) {
        if let Some(t) = self.items.iter_mut().find(|t| t.id == id && t.leaving.is_none()) {
            t.leaving = Some(now);
        }
    }

    /// Starts the exit of every live toast about `about` ([`Toast::about`]), one that waits to be read too: what it said
    /// no longer holds. Its read is not called.
    pub fn dismiss_about_at(&mut self, now: Instant, about: &str) {
        for t in &mut self.items {
            if t.leaving.is_none() && t.about.as_deref() == Some(about) {
                t.leaving = Some(now);
            }
        }
    }

    /// Starts the exit of every live toast of one of `kinds` (leaving a page clears its errors).
    pub fn clear_kinds_at(&mut self, now: Instant, kinds: &[ToastKind]) {
        for t in &mut self.items {
            if t.leaving.is_none() && t.read.is_none() && kinds.contains(&t.kind) {
                t.leaving = Some(now);
            }
        }
    }

    /// The pointer resting on `id` holds its dwell; leaving resumes it where it stopped.
    pub fn set_paused(&mut self, now: Instant, id: u64, paused: bool) {
        let Some(t) = self.items.iter_mut().find(|t| t.id == id && t.leaving.is_none()) else { return };
        if paused {
            t.pause_since.get_or_insert(now);
        } else if let Some(s) = t.pause_since.take() {
            t.paused += now.saturating_duration_since(s);
        }
    }

    /// Starts the exit of expired toasts and drops the ones whose exit finished.
    pub fn prune(&mut self, now: Instant) {
        for t in &mut self.items {
            if t.leaving.is_none() && t.expires_at(now).is_some_and(|e| e <= now) {
                t.leaving = Some(now);
            }
        }
        self.items.retain(|t| t.leaving.is_none_or(|l| now < l + exit_ease().dur));
    }

    /// True while a toast is fading in or out (the layer then asks for frames). Under reduced
    /// motion the entrance fade is capped at [`crate::motion::REDUCED_FADE`] (spec 6).
    pub fn animating(&self, now: Instant, reduce: bool) -> bool {
        let enter = ENTER.faded(reduce).dur;
        self.items.iter().any(|t| t.leaving.is_some() || t.born.is_some_and(|b| now < b + enter))
    }

    /// The next instant something changes without input: an expiry or the end of an exit. A toast
    /// the pointer holds has no fixed deadline; unpausing reschedules it.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.items.iter().filter_map(|t| t.leaving.map(|l| l + exit_ease().dur).or_else(|| t.deadline())).min()
    }

    /// Scenes: as if every toast had appeared at `past`; one already leaving is gone at rest.
    pub fn settle(&mut self, past: Instant) {
        self.items.retain(|t| t.leaving.is_none());
        for t in &mut self.items {
            t.born = Some(past);
            t.paused = Duration::ZERO;
            t.pause_since = None;
        }
    }

    /// The stack's distance from the layer's bottom edge: [`BOTTOM`], or just above a control a toast speaks about
    /// when the stack in its corner would cover it, until that toast is gone (leaving, it still draws in the stack).
    pub fn bottom(&self, layer: (f32, f32)) -> f32 {
        let (w, h) = layer;
        let n = self.items.len() as f32;
        // The front toast wraps taller than HEIGHT; the stack's top edge counts its drawn height,
        // or `clear_of` would not see the overlap a wrapped toast makes (PR 1285, finding 5).
        let top = h - BOTTOM - self.items.last().map_or(0.0, |t| t.drawn_h.get()) - (n - 1.0).max(0.0) * PEEK;
        self.items
            .iter()
            .filter_map(|t| t.clear_of)
            .filter(|r| r.x < w - RIGHT && r.right() > w - RIGHT - WIDTH && r.y < h - BOTTOM && r.bottom() > top)
            .map(|r| h - r.y + GAP)
            .fold(BOTTOM, f32::max)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The live toasts' texts, oldest first (tests).
    pub fn texts(&self) -> Vec<SharedString> {
        self.items.iter().filter(|t| t.leaving.is_none()).map(|t| t.text.clone()).collect()
    }

    /// Whether a live toast is about `about` ([`Toast::about`]).
    pub fn shows_about(&self, about: &str) -> bool {
        self.items.iter().any(|t| t.leaving.is_none() && t.about.as_deref() == Some(about))
    }

    /// How many times a live toast titled `text` was raised, repeats folded into it included (tests).
    pub fn raised(&self, text: &str) -> u32 {
        self.items.iter().filter(|t| t.leaving.is_none() && t.text == text).map(|t| t.raised).sum()
    }

    /// Every toast still in the stack, one leaving too, oldest first: its title, then its detail on a line of its own
    /// (tests: everything a toast can show, the hover included, so a secret echoed into either is seen).
    pub fn texts_with_details(&self) -> Vec<SharedString> {
        self.items.iter().map(|t| t.detail.as_ref().map_or_else(|| t.text.clone(), |d| format!("{}\n{d}", t.text).into())).collect()
    }

    /// Opacity (0..1) and rise (CSS px) of a toast at `now`; the entrance fade is capped at
    /// [`crate::motion::REDUCED_FADE`] under reduced motion (spec 6).
    fn look(t: &Toast, now: Instant, reduce: bool) -> (f32, f32) {
        let k = |since: Instant, e: Ease| (now.saturating_duration_since(since).as_secs_f32() / e.dur.as_secs_f32()).clamp(0.0, 1.0);
        let enter_e = ENTER.faded(reduce);
        let enter = t.born.map_or(1.0, |b| enter_e.curve.apply(k(b, enter_e)));
        let out = exit_ease();
        let exit = t.leaving.map_or(1.0, |l| 1.0 - out.curve.apply(k(l, out)));
        (enter.min(exit), (1.0 - enter) * 8.0)
    }

    /// How far (0..1) a toast is through its exit: it slides right and its slot closes.
    fn leave(t: &Toast, now: Instant) -> f32 {
        let e = exit_ease();
        t.leaving.map_or(0.0, |l| e.curve.apply(now.saturating_duration_since(l).as_secs_f32() / e.dur.as_secs_f32()))
    }
}

/// The stack element, anchored to the layer's bottom right.
pub(super) fn stack(s: &ToastStack, now: Instant, reduce: bool, _window: &mut Window, cx: &App) -> Div {
    let mut col = div().absolute().right(u(RIGHT)).bottom(u(s.bottom(super::layer::size_css()))).flex().flex_col().items_end();
    let outs: Vec<f32> = s.items.iter().map(|t| if reduce { 0.0 } else { ToastStack::leave(t, now) }).collect();
    let last = s.items.len().saturating_sub(1);
    for (i, t) in s.items.iter().enumerate() {
        // An older toast tucks behind the next one with only its top [`PEEK`] showing (later children draw on top);
        // the one behind a leaving front toast comes forward as that one goes.
        let front = if i + 1 == last { 1.0 - outs[last] } else { 1.0 };
        let tuck = if i < last { -(t.drawn_h.get() - PEEK) * front } else { 0.0 };
        let (alpha, rise) = ToastStack::look(t, now, reduce);
        let out = outs[i];
        let el = row(t, cx).opacity(alpha).top(u(if reduce { 0.0 } else { rise })).left(u(out * SLIDE));
        // The slot closes with the exit (its gap too), from the height it was drawn at, so the toasts above glide
        // down instead of jumping. The minimum height holds only at rest: it would keep a leaving slot open.
        col = col.child(if out > 0.0 {
            let tuck = tuck * (1.0 - out);
            el.h(u(t.drawn_h.get() * (1.0 - out))).mb(u(tuck))
        } else {
            let h = t.drawn_h.clone();
            // The probe fills the box inside its hairline outline: add the outline back for the toast's whole height.
            el.min_h(u(HEIGHT)).mb(u(tuck)).child(gpui::canvas(move |b, _, _| h.set(f32::from(b.size.height + crate::units::hair(0.5) * 2.0)), |_, _, _, _| {}).absolute().size_full())
        });
    }
    col
}

fn row(t: &Toast, cx: &App) -> gpui::Stateful<Div> {
    let th = cx.theme();
    let (glyph_name, color) = match t.kind {
        ToastKind::Done => ("check", crate::icons::tick_colour(true, th)),
        ToastKind::Warn => ("alert-triangle", th.warn),
        ToastKind::Error => ("x", th.bad_text),
        ToastKind::Info => ("spark", th.text1),
    };
    let id = t.id;
    // Read: the person clicked it or ran its action or its quiet answer.
    let read = t.read.clone();
    let done = move |window: &mut Window, cx: &mut App| {
        if let Some(r) = &read {
            r(window, cx);
        }
        super::dismiss_toast(id, cx);
    };
    let (done_a, done_l) = (done.clone(), done.clone());
    let action = t.action.clone().map(|(text, ic, f)| {
        let mut b = GlyphButton::secondary(ElementId::Name(format!("toast-{id}-action").into()), text).pill().on_click(move |_, window, cx| {
            cx.stop_propagation();
            if f(window, cx) {
                done_a(window, cx);
            }
        });
        if let Some(ic) = ic {
            b = b.glyph(ic);
        }
        div().flex_none().debug_selector(move || format!("toast-{id}-action")).child(b)
    });
    // The quiet answer is the shell's quiet button, the grey pill at the action's size (it was bare words).
    let later = t.later.clone().map(|(text, f)| {
        let b = crate::controls::Button::new(ElementId::Name(format!("toast-{id}-later").into()), crate::controls::ButtonKind::Quiet).label(text).pill().on_click(move |_, window, cx| {
            cx.stop_propagation();
            f(window, cx);
            done_l(window, cx);
        });
        div().flex_none().debug_selector(move || format!("toast-{id}-later")).child(b)
    });
    let detail = t.detail.clone();
    div()
        .id(ElementId::Name(format!("toast-{id}").into()))
        .debug_selector(move || format!("toast-{id}"))
        .when_some(detail, |d, text| d.kit_tooltip(text))
        .relative()
        .flex_none()
        .w(u(WIDTH))
        .flex()
        .items_center()
        .gap(u(sp_5))
        .px(u(INSET))
        .rounded(u(radius::TOAST))
        .bg(th.raised)
        .border(crate::units::hair(0.5))
        .border_color(th.border_popover)
        .shadow(th.shadow_toast())
        .occlude()
        .cursor_pointer()
        .on_hover(move |hovered: &bool, _, cx| {
            let hovered = *hovered;
            super::layer(cx).update(cx, |l, cx| {
                l.toasts.set_paused(motion::now(), id, hovered);
                cx.notify();
            });
        })
        .on_click(move |_, window, cx| done(window, cx))
        // The icon in a 15 px column and a 10 px gap: the text starts at inset 37.
        .child(div().flex_none().w(u(15.)).flex().items_center().debug_selector(move || format!("toast-{id}-icon")).child(toast_icon(glyph_name, color)))
        .child(label(t.text.clone(), Role::CONTROL, th.text1).debug_selector(move || format!("toast-{id}-text")).flex_1().min_w_0().whitespace_normal().py(u(TEXT_PAD_Y)))
        // The shell's foot order: the decision first, the quiet answer after it, a decision row's gap apart.
        .when(action.is_some() || later.is_some(), |d| d.child(div().flex_none().flex().items_center().gap(u(crate::controls::card::PILL_GAP)).children(action).children(later)))
}

fn toast_icon(name: &'static str, color: gpui::Hsla) -> gpui::Svg {
    if crate::icons::path(name).is_some() {
        icon(name, 14., color)
    } else {
        glyph(name, 14., color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    /// UI-RULES 5: a toast stays for its reading time, 2 s plus 240 ms a word, never past 15 s.
    #[test]
    fn a_toast_dwells_for_its_reading_time_capped_at_fifteen_seconds() {
        let words = |n: usize| vec!["word"; n].join(" ");
        assert_eq!(dwell("Pricing editor merged"), Duration::from_millis(2_720), "3 words: 2 s + 3 x 240 ms");
        assert_eq!(dwell(&words(50)), Duration::from_millis(14_000), "50 words: 2 s + 50 x 240 ms");
        assert_eq!(dwell(&words(60)), Duration::from_secs(15), "60 words would be 16.4 s: capped at 15 s");
        assert_eq!(dwell(&words(500)), Duration::from_secs(15), "the cap holds for any length");
        assert_eq!(Toast::done("Pricing editor merged").ttl, Some(Duration::from_millis(2_720)), "a done toast reads its own text");
        assert_eq!(Toast::warn(words(50)).ttl, Some(Duration::from_millis(14_000)), "so does a warning");
        assert_eq!(Toast::error(words(3)).ttl, None, "an error still stays until acted on");
    }

    /// A notice that waits to be read (a computer the person's account linked) stays until the person reads it: newer
    /// toasts never push it out, a page's clearing passes it by, and the same words twice are two notices, each its own.
    #[test]
    fn a_notice_that_waits_to_be_read_is_never_pushed_out_folded_or_cleared() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        let line = "Desk PC linked through your GitHub account";
        let a = s.push_at(t0, Toast::info(line).until_read(|_, _| {}));
        let b = s.push_at(at(t0, 1), Toast::info(line).until_read(|_, _| {}));
        assert_ne!(a, b, "two computers, two notices");
        for i in 0..5 {
            s.push_at(at(t0, 10 + i), Toast::done(format!("Saved {i}")));
        }
        let waiting = |s: &ToastStack| s.texts().iter().filter(|t| t.as_ref() == line).count();
        assert_eq!(waiting(&s), 2, "not pushed out: {:?}", s.texts());
        assert_eq!(s.texts().len(), 2 + MAX_SHOWN, "the others still show three at most: {:?}", s.texts());
        s.clear_kinds_at(at(t0, 20), &[ToastKind::Done, ToastKind::Warn, ToastKind::Error, ToastKind::Info]);
        s.prune(at(t0, 120_000));
        assert_eq!(s.texts(), vec![SharedString::from(line); 2], "nor cleared, nor timed out");
        s.dismiss_at(at(t0, 120_001), a);
        assert_eq!(waiting(&s), 1, "read, it goes");
        let plain = s.push_at(at(t0, 120_002), Toast::info("Saved"));
        assert_eq!(s.push_at(at(t0, 120_003), Toast::info("Saved")), plain, "control: plain toasts still fold");
    }

    #[test]
    fn done_and_info_leave_after_their_reading_time_and_errors_stay() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        s.push_at(t0, Toast::done("Pricing editor merged"));
        s.push_at(t0, Toast::info("Scout joined #nova-pricing"));
        s.push_at(t0, Toast::error("Mac mini is offline"));
        s.prune(at(t0, 2_719));
        assert_eq!(s.texts().len(), 3);
        s.prune(at(t0, 2_720));
        assert_eq!(s.texts(), vec![SharedString::from("Mac mini is offline")], "the 3-word done and info toasts start leaving at 2.72 s");
        assert!(s.animating(at(t0, 2_770), false), "their exit fades");
        s.prune(at(t0, 2_720) + exit_ease().dur);
        assert_eq!(s.items.len(), 1, "and they are gone after the 0.7x exit");
        s.prune(at(t0, 600_000));
        assert_eq!(s.texts().len(), 1, "errors never expire");
        assert_eq!(s.next_deadline(), None, "so nothing is scheduled");
    }

    /// Members > Invite toasted the core's refusal as its JSON body,
    /// `{"code":"not_allowed","detail":"Personal cannot be shared"}`. A toast never shows a JSON body: its words are the
    /// refusal's detail as a sentence, or a plain line for a bare code, in the title and the hover detail alike.
    #[test]
    fn a_json_refusal_reads_as_words() {
        let t = Toast::error(r#"{"code":"not_allowed","detail":"Personal cannot be shared"}"#);
        assert_eq!(t.text.as_ref(), "Personal cannot be shared.");
        let t = Toast::error("Could not invite").detail(r#"{"code":"no_such_member","detail":"workspace w1"}"#);
        assert_eq!((t.text.as_ref(), t.detail.as_deref()), ("Could not invite", Some("Workspace w1.")));
        let t = Toast::error(r#"{"code":"not_allowed"}"#);
        assert_eq!(t.text.as_ref(), "That is not allowed here.");
        let t = Toast::error(r#"{"code":"rate_limited"}"#);
        assert_eq!(t.text.as_ref(), "That could not be done.");
        assert_eq!(Toast::error("Mac mini is offline").text.as_ref(), "Mac mini is offline", "words stay as they are");
        assert_eq!(Toast::error("{not json").text.as_ref(), "{not json", "only a JSON object is a body");
    }

    #[test]
    fn toasts_that_differ_only_in_detail_stay_separate() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        let a = s.push_at(t0, Toast::error("Could not save").detail("disk full"));
        let b = s.push_at(t0, Toast::error("Could not save").detail("permission denied"));
        let c = s.push_at(t0, Toast::error("Could not save"));
        assert_eq!(s.items.len(), 3, "a different cause is a different toast");
        assert!(a != b && b != c && a != c);
        assert!(s.items.iter().all(|t| t.raised == 1), "none was folded into another");
    }

    #[test]
    fn a_fourth_toast_pushes_the_oldest_out() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        for i in 0..4 {
            s.push_at(t0, Toast::info(format!("t{i}")));
        }
        assert_eq!(s.texts(), ["t1", "t2", "t3"].map(SharedString::from).to_vec());
        assert!(s.items[0].leaving.is_some(), "the oldest leaves early instead of vanishing");
    }

    #[test]
    fn dismiss_and_deadlines() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        let a = s.push_at(t0, Toast::warn("Spend reached $50 today"));
        assert_eq!(s.next_deadline(), Some(at(t0, 2_960)), "4 words: 2 s + 4 x 240 ms");
        s.dismiss_at(at(t0, 1_000), a);
        assert_eq!(s.next_deadline(), Some(at(t0, 1_000) + exit_ease().dur));
        assert!(s.texts().is_empty());
    }

    #[test]
    fn resting_the_pointer_on_a_toast_pauses_its_dwell() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        let id = s.push_at(t0, Toast::done("Saved").ttl(Some(Duration::from_secs(4))));
        assert_eq!(s.next_deadline(), Some(at(t0, 4_000)));
        s.set_paused(at(t0, 2_000), id, true);
        assert_eq!(s.next_deadline(), None, "a held toast has no fixed deadline");
        s.prune(at(t0, 30_000));
        assert_eq!(s.texts().len(), 1, "and does not expire under the pointer");
        s.set_paused(at(t0, 12_000), id, false);
        assert_eq!(s.next_deadline(), Some(at(t0, 14_000)), "the held 10 s do not count: 2 s of dwell left");
        s.prune(at(t0, 13_999));
        assert_eq!(s.texts().len(), 1);
        s.prune(at(t0, 14_000));
        assert!(s.texts().is_empty(), "it leaves once the held dwell runs out");
    }

    #[test]
    fn leaving_a_page_clears_errors_and_warnings_only() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        s.push_at(t0, Toast::error("Can't reach the device").detail("os error 10060"));
        s.push_at(t0, Toast::warn("Spend limit reached"));
        s.push_at(t0, Toast::done("Merged"));
        s.clear_kinds_at(at(t0, 10), &[ToastKind::Error, ToastKind::Warn]);
        assert_eq!(s.texts(), vec![SharedString::from("Merged")]);
        assert_eq!(s.items[0].detail.as_deref(), Some("os error 10060"), "the raw cause rides along for the hover");
    }

    /// #948: the reader a "no toast carries the secret" check uses gives each toast's detail with its title, and a
    /// toast on its way out too; `texts` stays titles only.
    #[test]
    fn texts_with_details_reads_every_title_and_detail() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        let gone = s.push_at(t0, Toast::error("Can't reach the device").detail("os error 10060"));
        s.push_at(t0, Toast::done("Merged"));
        assert_eq!(s.texts_with_details(), ["Can't reach the device\nos error 10060", "Merged"].map(SharedString::from).to_vec());
        s.dismiss_at(at(t0, 1), gone);
        assert_eq!(s.texts(), vec![SharedString::from("Merged")]);
        assert_eq!(s.texts_with_details().len(), 2, "a dismissed toast is read until it is gone");
    }

    #[test]
    fn enter_fades_and_rises() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        s.push_at(t0, Toast::info("Scout joined #nova-pricing"));
        let (a0, r0) = ToastStack::look(&s.items[0], t0, false);
        let (a1, r1) = ToastStack::look(&s.items[0], at(t0, 200), false);
        assert_eq!((a0, r0), (0.0, 8.0));
        assert_eq!((a1, r1), (1.0, 0.0));
        let (am, rm) = ToastStack::look(&s.items[0], at(t0, 75), false);
        assert!((am - motion::Curve::Soft.apply(0.5)).abs() < 1e-4, "the entrance runs on the spec `out` curve: {am}");
        assert!(rm > 0.0 && rm < 8.0, "and still rises: {rm}");
        s.settle(t0 - Duration::from_secs(2));
        assert!(!s.animating(t0, false), "settled toasts are at rest");
    }

    /// Review40: a toast about a control keeps the stack clear of it until it is gone, its exit too (leaving, it
    /// still draws where the stack is); a toast about nothing, or about a control the corner does not reach, moves
    /// nothing.
    #[test]
    fn a_toast_keeps_clear_of_its_control_until_it_is_gone() {
        let t0 = Instant::now();
        let layer = (1500.0, 420.0);
        let control = crate::overlays::Rect { x: 1236.5, y: 266.0, w: 67.0, h: 28.0 };
        let mut s = ToastStack::default();
        s.push_at(t0, Toast::info("elsewhere"));
        assert_eq!(s.bottom(layer), BOTTOM, "a toast about nothing");
        s.push_at(t0, Toast::info("far").clear_of(crate::overlays::Rect { x: 10.0, ..control }));
        assert_eq!(s.bottom(layer), BOTTOM, "a control the corner does not reach");
        let id = s.push_at(t0, Toast::info("Read it, then click Allow.").clear_of(control));
        let lifted = layer.1 - control.y + GAP;
        assert_eq!(s.bottom(layer), lifted, "it rises above the control it speaks about");
        s.prune(at(t0, 4_000));
        assert!(s.items.iter().find(|t| t.id == id).is_some_and(|t| t.leaving.is_some()), "its dwell is over");
        assert_eq!(s.bottom(layer), lifted, "leaving, it still keeps clear");
        s.prune(at(t0, 4_000) + exit_ease().dur / 2);
        assert_eq!(s.bottom(layer), lifted, "half way out too");
        s.prune(at(t0, 4_000) + exit_ease().dur);
        assert!(s.is_empty());
        assert_eq!(s.bottom(layer), BOTTOM, "gone, the stack is back in its corner");
    }

    /// 1031: the same toast raised three times is one toast, its dwell restarted each time; another text, another
    /// kind or one already leaving makes a new one.
    #[test]
    fn the_same_toast_again_is_one_toast_with_its_dwell_restarted() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        let a = s.push_at(t0, Toast::error("No provider is connected"));
        assert_eq!(s.push_at(at(t0, 100), Toast::error("No provider is connected")), a, "the same toast keeps its id");
        s.push_at(at(t0, 200), Toast::error("No provider is connected"));
        assert_eq!(s.texts(), vec![SharedString::from("No provider is connected")], "shown once, not three times");
        assert_eq!(s.raised("No provider is connected"), 3, "each raise is still counted");
        let d = s.push_at(at(t0, 1_000), Toast::done("Saved"));
        s.push_at(at(t0, 3_000), Toast::done("Saved"));
        assert_eq!(s.items.iter().find(|t| t.id == d).and_then(|t| t.deadline()), Some(at(t0, 5_240)), "the 1-word dwell (2.24 s) starts over");
        assert_eq!(ToastStack::look(&s.items[1], at(t0, 3_000), false), (1.0, 0.0), "without replaying its entrance");
        s.push_at(at(t0, 3_000), Toast::warn("Saved"));
        s.push_at(at(t0, 3_000), Toast::done("Saved again"));
        assert_eq!(s.texts().len(), 3, "another kind or text is its own toast (and a fourth pushes the oldest out)");
        s.dismiss_at(at(t0, 3_100), d);
        let e = s.push_at(at(t0, 3_100), Toast::done("Saved"));
        assert_ne!(e, d, "one already leaving is not revived");
    }

    /// An update alert carries Update and Later; raised again without them it keeps both.
    #[test]
    fn a_toast_keeps_its_later_button_when_raised_again() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        let a = s.push_at(t0, Toast::info("Update ready").ttl(None).action("Update", None, |_, _| {}).later("Later", |_, _| {}));
        assert_eq!(s.push_at(at(t0, 100), Toast::info("Update ready").ttl(None)), a);
        let t = &s.items[0];
        assert_eq!((t.action.as_ref().map(|a| a.0.clone()), t.later.as_ref().map(|l| l.0.clone())), (Some("Update".into()), Some("Later".into())));
        assert_eq!(t.deadline(), None, "an alert without a dwell stays until it is answered");
    }

    /// A notice whose news no longer holds (another computer dealt with it) leaves by what it is about, one that waits to
    /// be read too, and leaves the notices about anything else.
    #[test]
    fn a_notice_leaves_by_what_it_is_about() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        s.push_at(t0, Toast::info("Desk PC linked").about("k1".to_string()).until_read(|_, _| {}));
        s.push_at(t0, Toast::info("Studio Mac linked").about("k2".to_string()).until_read(|_, _| {}));
        s.push_at(t0, Toast::done("Saved"));
        s.dismiss_about_at(at(t0, 100), "k1");
        assert!(!s.shows_about("k1") && s.shows_about("k2"));
        assert_eq!(s.texts(), vec![SharedString::from("Studio Mac linked"), SharedString::from("Saved")]);
        s.dismiss_about_at(at(t0, 200), "k9");
        assert_eq!(s.texts().len(), 2, "nothing about it: nothing leaves");
    }

    #[test]
    fn exit_slides_out_and_closes_its_slot() {
        let t0 = Instant::now();
        let mut s = ToastStack::default();
        s.push_at(t0, Toast::info("Saved"));
        assert_eq!(ToastStack::leave(&s.items[0], at(t0, 1_000)), 0.0, "a live toast stays put");
        s.dismiss_at(at(t0, 1_000), s.items[0].id);
        let mid = ToastStack::leave(&s.items[0], at(t0, 1_055));
        assert!(mid > 0.1 && mid < 0.5, "half way through its 105 ms exit the `in` curve is still early: {mid}");
        assert_eq!(ToastStack::leave(&s.items[0], at(t0, 1_105)), 1.0);
        assert!(ToastStack::look(&s.items[0], at(t0, 1_105), false).0 < 1e-4, "and it is fully faded");
    }
}
