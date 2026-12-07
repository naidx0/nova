//! COMPONENTS E "Toggle": track 34 x 20, knob 16 at 2 inset, travel 14 (UI pass OVERRIDE 5, grok.com); the 001 motion
//! (`motion::ToggleMotion`). Pointer down widens the knob, release flips it. `on` is the state the
//! toggle starts in; it animates its own flip and reports it through `on_change`, and when the value it is given moves
//! (a write landed, another window changed it) it follows, so a switch never needs a second click to match its data.

use std::rc::Rc;

use gpui::{
    div, App, ElementId, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderOnce, Styled, Window,
};

use super::focus::{is_activation, KeyRing};
use crate::motion::{ToggleGeometry, ToggleMotion};
use crate::theme::ActiveTheme;
use crate::units::u;

type OnChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// The switch's colour `k` of the way from `off` to `on`, alpha included: the off track is translucent ink
/// (`toggle_off`), and a blend that kept its alpha held the track faint until the end, then popped (PR 1277 review).
/// Interpolates in premultiplied RGBA, so a faded ink and its full ink share one colour all the way.
pub fn track_colour(off: Hsla, on: Hsla, k: f32) -> Hsla {
    let k = k.clamp(0.0, 1.0);
    let (p, q) = (off.to_rgb(), on.to_rgb());
    let a = p.a + (q.a - p.a) * k;
    if a <= 0.0 {
        return gpui::transparent_black();
    }
    let c = |u: f32, v: f32| (u * p.a + (v * q.a - u * p.a) * k) / a;
    gpui::Rgba { r: c(p.r, q.r), g: c(p.g, q.g), b: c(p.b, q.b), a }.into()
}

/// The motion and the value the toggle was last given.
struct Held {
    m: ToggleMotion,
    given: bool,
}

#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    on: bool,
    geo: ToggleGeometry,
    /// Both draw the ink track (UI pass OVERRIDE 5); `ink` reads text-1 and the ground directly, the screens the
    /// `toggle_on` tokens, which are the same colours.
    ink: bool,
    on_change: Option<OnChange>,
    focus: Option<gpui::FocusHandle>,
}

impl Toggle {
    pub fn new(id: impl Into<ElementId>, on: bool) -> Self {
        Self { id: id.into(), on, geo: ToggleGeometry::SCREEN, ink: false, on_change: None, focus: None }
    }
    pub fn geometry(mut self, geo: ToggleGeometry) -> Self {
        self.geo = geo;
        self
    }
    /// The 001 demo colours: text-1 track when on.
    pub fn ink(mut self) -> Self {
        self.ink = true;
        self
    }
    /// Tracks `h`, so a page can put the keyboard focus on this toggle (Space then flips it).
    pub fn focus(mut self, h: gpui::FocusHandle) -> Self {
        self.focus = Some(h);
        self
    }
    pub fn on_change(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (geo, on) = (self.geo, self.on);
        let held = window.use_keyed_state(self.id.clone(), cx, move |_, _| Held { m: ToggleMotion::new(on, geo), given: on });
        if held.read(cx).given != on {
            held.update(cx, |h, cx| {
                h.given = on;
                if h.m.on != on {
                    h.m.set(on, cx.reduce_motion());
                }
            });
        }
        let m = held.read(cx).m;
        if m.active() {
            window.request_animation_frame();
        }
        let t = cx.theme().clone();
        let on_track = if self.ink { t.text1 } else { t.toggle_on };
        let on_knob = if self.ink { t.bg } else { t.toggle_on_knob };
        let track = track_colour(t.toggle_off, on_track, m.track_mix());
        let knob = track_colour(t.toggle_off_knob, on_knob, m.track_mix());
        let (kx, kw) = m.knob();
        let (down, up, out, key) = (held.clone(), held.clone(), held.clone(), held);
        let on_change = self.on_change;
        let on_key = on_change.clone();
        let ring = KeyRing::new(&self.id, self.focus, window, cx);
        let el = div()
            .id(self.id)
            .relative()
            .flex_none()
            .w(u(geo.track_w))
            .h(u(geo.track_h))
            .rounded(u(geo.track_radius()))
            .bg(track)
            .cursor_pointer();
        ring.on(el, geo.track_radius(), gpui::px(0.), &t)
            .on_key_down(move |ev, window, cx| {
                // A held key's auto-repeat is not a new press (1158 review: it flipped a focused toggle back and forth).
                if !is_activation(ev) || ev.is_held {
                    return;
                }
                let now_on = key.update(cx, |h, cx| {
                    h.m.press(cx.reduce_motion());
                    h.m.release(cx.reduce_motion());
                    cx.notify();
                    h.m.on
                });
                if let Some(f) = &on_key {
                    f(now_on, window, cx);
                }
                cx.stop_propagation();
            })
            // The held state's notify redraws the view that drew this toggle (`use_keyed_state` observes it for that
            // view), so a press never refreshes the window: that would drop every cached view in it, the open chat too.
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                down.update(cx, |h, cx| {
                    h.m.press(cx.reduce_motion());
                    cx.notify();
                });
            })
            .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                let now_on = up.update(cx, |h, cx| {
                    h.m.release(cx.reduce_motion());
                    cx.notify();
                    h.m.on
                });
                if let Some(f) = &on_change {
                    f(now_on, window, cx);
                }
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                out.update(cx, |h, cx| {
                    h.m.cancel_press(cx.reduce_motion());
                    cx.notify();
                });
            })
            .child(
                div()
                    .absolute()
                    .left(u(geo.inset + kx))
                    .top(u(geo.inset))
                    .debug_selector(|| "toggle-knob".into())
                    .w(u(kw))
                    .h(u(geo.knob))
                    .rounded(u(geo.knob_radius()))
                    .bg(knob),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, Render, TestAppContext};

    struct Probe {
        on: bool,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().child(Toggle::new("probe", self.on))
        }
    }

    /// Clicking toggles on and off used to leave the slider wrong. A switch keyed once follows the
    /// value it is given when the data moves under it, instead of keeping the state it was first drawn with.
    #[gpui::test]
    fn a_switch_follows_its_value_when_the_data_moves(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        cx.update(|cx| cx.set_reduce_motion(true));
        let (view, cx) = cx.add_window_view(|_, _| Probe { on: false });
        cx.run_until_parked();
        let off = cx.debug_bounds("toggle-knob").expect("knob drawn").origin.x;
        cx.update(|w, cx| {
            view.update(cx, |p, cx| {
                p.on = true;
                cx.notify();
            });
            w.refresh();
        });
        cx.run_until_parked();
        let on = cx.debug_bounds("toggle-knob").expect("knob drawn").origin.x;
        assert!(on > off, "the knob moved to on: {off:?} -> {on:?}");
    }

    /// #345: the switch is fully rounded — track and thumb take half the short side in
    /// off, on, hover, pressed and disabled. Locked against a fixed-corner regression.
    #[test]
    fn the_switch_track_and_thumb_are_pills() {
        for g in [ToggleGeometry::SCREEN, ToggleGeometry::DEMO] {
            assert_eq!(g.track_radius(), g.track_h / 2.0, "the track's radius is half its height");
            assert_eq!(g.knob_radius(), g.knob / 2.0, "the thumb's radius is half its height, pressed or not");
            assert!(g.pressed_knob >= g.knob, "the press widens the thumb along the track: still a pill");
        }
        let src = include_str!("toggle.rs");
        assert!(src.contains(".rounded(u(geo.track_radius()))"), "the track takes the pill radius, not a square corner");
        assert!(src.contains(".rounded(u(geo.knob_radius()))"), "the thumb takes the pill radius");
    }
}
