//! The hover fade every control shares: 150 ms ease-out (README), kept per element id across
//! frames with GPUI's keyed element state, retargeted from wherever it is when the pointer leaves.

use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{div, App, Div, Entity, ElementId, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Styled, Window};

use crate::motion::{fade, Tween, HOVER};
use crate::units::u;

/// The hover tween of the element `id`, created at rest the first time it is drawn.
pub fn hover_state(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Entity<Tween> {
    window.use_keyed_state(id, cx, |_, _| Tween::new(0.0))
}

/// The current hover mix (0 = rest, 1 = hovered); keeps frames coming while it moves.
pub fn hover_mix(state: &Entity<Tween>, window: &mut Window, cx: &App) -> f32 {
    let t = state.read(cx);
    if t.active() {
        window.request_animation_frame();
    }
    t.value()
}

/// An `on_hover` listener that drives `state` towards 1 on enter and 0 on leave.
pub fn fade_listener(state: Entity<Tween>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    fade_with(state, HOVER, HOVER)
}

/// The list-row and sidebar-item hover (ui-motion-and-spacing 4.3, DESIGN-INTERACTIONS: pointer
/// sweeps feel fast): the wash is full the frame the pointer arrives and fades out over `HOVER`.
pub fn row_fade_listener(state: Entity<Tween>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    fade_with(state, Duration::ZERO, HOVER)
}

fn fade_with(state: Entity<Tween>, dur_in: Duration, dur_out: Duration) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    move |hovered, window, cx| {
        let target = if *hovered { 1.0 } else { 0.0 };
        // Notifying the tween redraws the views that read it; a window refresh would redraw
        // everything (and bypass cached views).
        let _ = window;
        let d = fade(if *hovered { dur_in } else { dur_out }, cx.reduce_motion());
        state.update(cx, |t, cx| {
            t.to(target, d, crate::motion::ease::HOVER.curve);
            cx.notify();
        });
    }
}

/// How much of the hover wash a press adds on top of a full hover: the pressed row reads one step deeper.
pub const PRESS_WASH: f32 = 0.9;

/// The press of the clickable `id` (owner, Nov 27 2026: "you don't feel like you interact with it"): full on the frame
/// the button goes down, easing out over `ease::PRESS` when it comes up or the pointer leaves. It never delays the
/// click; the click still lands on mouse-up as before.
pub fn press_state(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Entity<Tween> {
    let id: ElementId = id.into();
    window.use_keyed_state(ElementId::Name(format!("{id}-press").into()), cx, |_, _| Tween::new(0.0))
}

/// Wires `state` to `el`'s left button: down sets it at once, up (inside or out) eases it back.
pub fn on_press<E: InteractiveElement>(el: E, state: &Entity<Tween>) -> E {
    let (down, up, out) = (state.clone(), state.clone(), state.clone());
    let release = |s: &Entity<Tween>, cx: &mut App| {
        let d = fade(crate::motion::ease::PRESS.dur, cx.reduce_motion());
        s.update(cx, |t, cx| {
            if t.target() > 0.0 {
                t.to(0.0, d, crate::motion::ease::PRESS.curve);
                cx.notify();
            }
        });
    };
    el.on_mouse_down(MouseButton::Left, move |_, _, cx| {
        down.update(cx, |t, cx| {
            t.set(1.0);
            cx.notify();
        })
    })
    .on_mouse_up(MouseButton::Left, move |_, _, cx| release(&up, cx))
    .on_mouse_up_out(MouseButton::Left, move |_, _, cx| release(&out, cx))
}

/// `fill` with the press on it: another layer of the hover `wash`, `p` of [`PRESS_WASH`].
pub fn pressed(fill: Hsla, wash: Hsla, p: f32) -> Hsla {
    if p <= 0.0 {
        fill
    } else {
        mix(fill, wash, p * PRESS_WASH)
    }
}

/// How far the disclosure `id` has turned towards `open` (0 closed, 1 open), turning over `ease::TURN` (motion pass,
/// Nov 22 2026: chevrons swapped glyphs in one frame). Reduced motion lands it at once. Keeps frames coming while it
/// turns; draw the glyph with [`crate::icons::turned`].
pub fn turn_mix(id: impl Into<ElementId>, open: bool, window: &mut Window, cx: &mut App) -> f32 {
    let want = if open { 1.0 } else { 0.0 };
    let state = window.use_keyed_state(id, cx, move |_, _| Tween::new(want));
    if state.read(cx).target() != want {
        let d = crate::motion::dur(crate::motion::ease::TURN.dur, cx.reduce_motion());
        state.update(cx, |t, _| t.to(want, d, crate::motion::ease::TURN.curve));
    }
    hover_mix(&state, window, cx)
}

/// The keyboard highlight of a menu or picker row (motion pass): lit at once when the highlight arrives, like a row
/// hover, and fading out over `ease::HIGHLIGHT` when it moves on, so arrowing down a list leaves a short trail instead
/// of a hard cut. Returns the row's highlight mix; `hover` is the row's own hover mix, which wins when higher.
pub fn highlight_mix(id: impl Into<ElementId>, lit: bool, hover: f32, window: &mut Window, cx: &mut App) -> f32 {
    let state = window.use_keyed_state(id, cx, move |_, _| Tween::new(if lit { 1.0 } else { 0.0 }));
    let (target, value) = { let t = state.read(cx); (t.target(), t.value()) };
    if lit && (target < 1.0 || value < 1.0) {
        state.update(cx, |t, _| t.set(1.0));
    } else if !lit && target > 0.0 {
        let d = fade(crate::motion::ease::HIGHLIGHT.dur, cx.reduce_motion());
        state.update(cx, |t, _| t.to(0.0, d, crate::motion::ease::HIGHLIGHT.curve));
    }
    hover_mix(&state, window, cx).max(hover)
}

/// `base` with `over` composited on top at `amount` (0..1) of its own alpha.
pub fn mix(base: Hsla, over: Hsla, amount: f32) -> Hsla {
    let amount = amount.clamp(0.0, 1.0);
    if base.a <= 0.0 {
        return over.opacity(amount);
    }
    base.blend(over.opacity(amount))
}

/// The slot beside a row that the row's hover reveals (owner, Nov 5 19:57Z: an X slots out beside a row on hover
/// instead of x marks shown at rest). The row keeps `w` for it so nothing else moves; at rest the slot is empty (no
/// glyph, no hit target); while the row's hover `state` is on, `child` fades in and slides its last 8 px in from the
/// right over the hover fade (reduced motion: it only fades).
pub fn slot_out(state: &Entity<Tween>, w: f32, child: impl IntoElement, window: &mut Window, cx: &App) -> Div {
    let k = hover_mix(state, window, cx);
    let shown = state.read(cx).target() > 0.5 || k > 0.001;
    let dx = if cx.reduce_motion() { 0.0 } else { (1.0 - k) * 8.0 };
    div()
        .flex_none()
        .w(u(w))
        .h_full()
        .flex()
        .items_center()
        .justify_end()
        .when(shown, |d| d.child(div().relative().left(u(dx)).opacity(k).child(child)))
}
