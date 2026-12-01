//! COMPONENTS E "Slider": track 4 tall, radius 2, filled part text-1, rest grey; thumb 17 white
//! with a 0.5 px outline and a small drop; value tip pill 39 x 21 while dragging. Motion is
//! `motion::SliderMotion` (001: hover 1.18 in 100 ms, drag 1:1, snap 120 ms, tip 80 ms).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, hsla, point, px, App, Bounds, BoxShadow, ElementId, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement,
    Styled, Window,
};

use super::focus::KeyRing;
use crate::motion::SliderMotion;
use crate::theme::ActiveTheme;
use crate::typeface::{label, Role};
use crate::units::u;

type Format = Rc<dyn Fn(f32) -> SharedString>;
type OnChange = Rc<dyn Fn(f32, &mut Window, &mut App)>;

struct State {
    m: SliderMotion,
    track: Rc<Cell<Option<Bounds<Pixels>>>>,
}

#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    steps: u32,
    width: f32,
    format: Format,
    /// Shots: freeze the thumb in a state (hover scale, tip shown) without a pointer.
    pose: Option<(f32, f32)>,
    on_change: Option<OnChange>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, value: f32, steps: u32, width: f32) -> Self {
        Self { id: id.into(), value, steps, width, format: Rc::new(|v| format!("{:.0}%", v * 100.0).into()), pose: None, on_change: None }
    }
    pub fn format(mut self, f: impl Fn(f32) -> SharedString + 'static) -> Self {
        self.format = Rc::new(f);
        self
    }
    /// Called on release and on arrow keys with the snapped value (0..1).
    pub fn on_change(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
    /// Draw with a fixed thumb scale and tip opacity (the 001 motion row).
    pub fn pose(mut self, thumb_scale: f32, tip: f32) -> Self {
        self.pose = Some((thumb_scale, tip));
        self
    }
}

fn fraction(track: &Rc<Cell<Option<Bounds<Pixels>>>>, x: Pixels) -> f32 {
    match track.get() {
        Some(b) if b.size.width > px(0.) => ((x - b.origin.x) / b.size.width).clamp(0.0, 1.0),
        _ => 0.0,
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (value, steps) = (self.value, self.steps);
        let state = window.use_keyed_state(self.id.clone(), cx, move |_, _| State {
            m: SliderMotion::new(value, steps),
            track: Rc::new(Cell::new(None)),
        });
        let (m, track) = {
            let s = state.read(cx);
            (s.m, s.track.clone())
        };
        if m.active() {
            window.request_animation_frame();
        }
        let t = cx.theme().clone();
        let (scale, tip) = self.pose.unwrap_or((m.thumb_scale(), m.tip_opacity()));
        let thumb = 17.0 * scale;
        let x = m.value() * self.width;
        let text = (self.format)(m.value());
        let (hover, down, mv, up, up_out, key) = (state.clone(), state.clone(), state.clone(), state.clone(), state.clone(), state);
        let (t_down, t_move) = (track.clone(), track.clone());
        let (change_up, change_out, change_key) = (self.on_change.clone(), self.on_change.clone(), self.on_change);
        // The slider's box carries no corner of its own: its ring is the pill round the 21 px box (track and thumb).
        let ring = KeyRing::new(&self.id, None, window, cx);
        let el = div()
            .id(self.id)
            .relative()
            .flex_none()
            .w(u(self.width + 17.))
            .h(u(21.))
            .cursor_pointer();
        ring.on(el, 21. / 2., gpui::px(0.), &t)
            .on_key_down(move |ev, window, cx| {
                let by = super::focus::arrow_step(ev);
                if by == 0 {
                    return;
                }
                let v = key.update(cx, |s, cx| {
                    s.m.step(by, cx.reduce_motion());
                    cx.notify();
                    s.m.target()
                });
                if let Some(f) = &change_key {
                    f(v, window, cx);
                }
                cx.stop_propagation();
                window.refresh();
            })
            .on_hover(move |on, window, cx| {
                hover.update(cx, |s, cx| {
                    s.m.hover(*on, cx.reduce_motion());
                    cx.notify();
                });
                window.refresh();
            })
            .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
                let at = fraction(&t_down, e.position.x);
                down.update(cx, |s, cx| {
                    s.m.press(at, cx.reduce_motion());
                    cx.notify();
                });
                window.refresh();
            })
            .on_mouse_move(move |e: &MouseMoveEvent, window, cx| {
                if mv.read(cx).m.dragging {
                    let at = fraction(&t_move, e.position.x);
                    mv.update(cx, |s, cx| {
                        s.m.drag(at);
                        cx.notify();
                    });
                    window.refresh();
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                let v = up.update(cx, |s, cx| {
                    s.m.release(cx.reduce_motion());
                    cx.notify();
                    s.m.target()
                });
                if let Some(f) = &change_up {
                    f(v, window, cx);
                }
                window.refresh();
            })
            .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
                if up_out.read(cx).m.dragging {
                    let v = up_out.update(cx, |s, cx| {
                        s.m.release(cx.reduce_motion());
                        cx.notify();
                        s.m.target()
                    });
                    if let Some(f) = &change_out {
                        f(v, window, cx);
                    }
                    window.refresh();
                }
            })
            .child(
                div()
                    .absolute()
                    .left(u(8.5))
                    .top(u(8.5))
                    .w(u(self.width))
                    .h(u(4.))
                    .rounded(u(2.))
                    .bg(t.slider_rest)
                    .child(canvas(move |b, _, _| track.set(Some(b)), |_, _, _, _| {}).absolute().size_full()),
            )
            .child(div().absolute().left(u(8.5)).top(u(8.5)).w(u(x)).h(u(4.)).rounded(u(2.)).bg(t.text1))
            .child(
                div()
                    .absolute()
                    .left(u(8.5 + x - thumb / 2.))
                    .top(u(10.5 - thumb / 2.))
                    .size(u(thumb))
                    .rounded_full()
                    .bg(t.slider_thumb)
                    .border(crate::units::hair(0.5))
                    .border_color(t.slider_thumb_border)
                    // TOKENS 5: "1-2 px soft drop" (TODO fit).
                    .shadow(vec![BoxShadow {
                        color: hsla(0., 0., 0., 0.10),
                        offset: point(px(0.), u(1.)),
                        blur_radius: u(2.),
                        spread_radius: px(0.),
                        inset: false,
                    }]),
            )
            .child(
                div()
                    .absolute()
                    .left(u(8.5 + x - 19.5))
                    .top(u(-27.))
                    .w(u(39.))
                    .h(u(21.))
                    .rounded_full()
                    .bg(t.raised)
                    .border(crate::units::hair(0.5))
                    .border_color(t.border_popover)
                    .shadow(t.shadow_toast())
                    .opacity(tip)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(label(text, Role::SECONDARY, t.text1)),
            )
    }
}
