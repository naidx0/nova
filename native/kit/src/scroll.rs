//! Smooth wheel scrolling for every scrollable surface (T7: "scrolling is super jagged all across the app").
//!
//! GPUI moves a scroll area by a whole wheel notch (lines times the line height) in the frame the notch arrives, so a
//! mouse wheel steps the page. The chat eased its own list ([`crate::motion::Glide`]); every other page stepped.
//! [`wheel`] is the one place the app eases them all: drawn once over the window, it takes each mouse wheel notch
//! (line deltas, before any scroll area sees it) into a glide, then hands the glide out frame by frame as pixel
//! scrolls at the pointer, which every area (a page's `overflow_scroll`, a list, a menu) already takes as it takes a
//! touchpad's. A notch eases over [`crate::motion::ease::WHEEL`] and lands exactly a notch away, then nothing moves.
//! Touchpads (pixel deltas) and modified wheels (Shift sideways, Ctrl) pass through untouched.

use gpui::{
    canvas, App, DispatchPhase, Entity, IntoElement, PlatformInput, ScrollDelta, ScrollEvent,
    Styled, TouchPhase, Window,
};

use crate::motion::Glide;

/// A wheel line in CSS px (the chat list's step): a three-line notch moves 60.
pub const LINE: f32 = 20.0;

/// The window's wheel glide.
#[derive(Default)]
pub struct Wheel {
    glide: Glide,
}

impl Wheel {
    /// True while a notch is still easing (frames are asked for).
    pub fn active(&self) -> bool {
        self.glide.active()
    }
}

thread_local! {
    static LAST: std::cell::RefCell<Option<gpui::WeakEntity<Wheel>>> = const { std::cell::RefCell::new(None) };
}

/// The window's wheel state, kept across frames.
fn state(window: &mut Window, cx: &mut App) -> Entity<Wheel> {
    let st = window.use_keyed_state("kit-smooth-wheel", cx, |_, _| Wheel::default());
    LAST.with(|l| *l.borrow_mut() = Some(st.downgrade()));
    st
}

/// Whether the wheel drawn last is still easing a notch (tests: a glide rests and asks for no more frames).
pub fn gliding(cx: &App) -> bool {
    LAST.with(|l| l.borrow().as_ref().and_then(|w| w.upgrade()))
        .is_some_and(|w| w.read(cx).active())
}

/// Draw once per window, as the root's last child: it eases every mouse wheel notch over the window. A surface with
/// its own glide (the chat list) catches its notches first and they never reach this one.
pub fn wheel(window: &mut Window, cx: &mut App) -> impl IntoElement {
    let st = state(window, cx);
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            let view = window.current_view();
            if st.read(cx).active() {
                // This frame's share goes out once the frame is drawn, and the next frame is asked for.
                window.request_animation_frame();
                let st = st.clone();
                window.defer(cx, move |window, cx| step(&st, window, cx));
            }
            let st = st.clone();
            window.on_mouse_event(move |ev: &ScrollEvent, phase, _, cx| {
                let ScrollDelta::Lines(l) = ev.delta else {
                    return;
                };
                let m = ev.modifiers;
                if phase != DispatchPhase::Capture
                    || l.y == 0.0
                    || l.x != 0.0
                    || m.shift
                    || m.control
                    || m.alt
                    || m.platform
                {
                    return;
                }
                let reduce = cx.reduce_motion();
                // Wheel up (positive lines) moves the content down: a glide up the page.
                st.update(cx, |w, _| w.glide.push(-l.y * LINE, reduce));
                cx.notify(view);
                cx.stop_propagation();
            });
        },
    )
    .absolute()
    .size_0()
}

/// Hands this frame's share of the glide to whatever scrolls under the pointer, as a touchpad's pixel scroll.
fn step(st: &Entity<Wheel>, window: &mut Window, cx: &mut App) {
    let (d, _) = st.update(cx, |w, _| w.glide.step());
    if d != 0.0 {
        let ev = ScrollEvent {
            position: window.mouse_position(),
            delta: ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-d))),
            modifiers: Default::default(),
            touch_phase: TouchPhase::Moved,
            source: Default::default(),
        };
        window.dispatch_event(PlatformInput::Scroll(ev), cx);
    }
}
