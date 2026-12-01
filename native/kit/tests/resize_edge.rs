//! Drag and move, M1 (owner, Nov 20 2026: "everything in general should also be draggable, moveable ... make sure we
//! can communicate that clearly"): a divider's strip shows a line in the signal colour while it is pointed at and while
//! a drag holds it, and none at rest.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{div, point, px, Context, IntoElement, Modifiers, ParentElement, Render, Styled, TestAppContext, Window};
use nova_kit::controls::{resize_edge, EDGE_HIT, EDGE_LINE};

struct Host {
    held: Rc<Cell<bool>>,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let held = self.held.get();
        div().size_full().flex().child(div().w(px(200.)).h(px(100.))).child(div().h(px(100.)).child(resize_edge("probe-edge", held, window, cx))).child(div().w(px(200.)).h(px(100.)))
    }
}

fn frames(cx: &mut gpui::VisualTestContext) {
    for _ in 0..2 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

#[gpui::test]
fn a_divider_shows_its_line_when_pointed_at_or_held_and_none_at_rest(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let held = Rc::new(Cell::new(false));
    let h = held.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Host { held: h });
    frames(cx);
    let edge = cx.debug_bounds("probe-edge").expect("the strip is drawn");
    assert_eq!(f32::from(edge.size.width), EDGE_HIT, "a strip a pointer can catch");
    assert!(cx.debug_bounds("probe-edge-line").is_none(), "at rest: no line");

    cx.simulate_mouse_move(point(px(20.), px(50.)), None, Modifiers::none());
    frames(cx);
    assert!(cx.debug_bounds("probe-edge-line").is_none(), "control: a pointer elsewhere shows nothing");
    cx.simulate_mouse_move(edge.center(), None, Modifiers::none());
    frames(cx);
    let line = cx.debug_bounds("probe-edge-line").expect("pointed at: the line");
    assert_eq!(f32::from(line.size.width), EDGE_LINE);
    assert!((f32::from(line.center().x) - f32::from(edge.center().x)).abs() <= 0.5, "down the strip's middle: {line:?} {edge:?}");

    // BRAND 19 (revised Nov 21 2026): the line fades out over the hover token, then it is gone.
    let t0 = std::time::Instant::now();
    nova_kit::motion::set_virtual_now(Some(t0));
    cx.simulate_mouse_move(point(px(380.), px(50.)), None, Modifiers::none());
    frames(cx);
    nova_kit::motion::set_virtual_now(Some(t0 + nova_kit::motion::HOVER + std::time::Duration::from_millis(1)));
    frames(cx);
    assert!(cx.debug_bounds("probe-edge-line").is_none(), "left: faded out, then gone");
    nova_kit::motion::set_virtual_now(None);

    held.set(true);
    frames(cx);
    assert!(cx.debug_bounds("probe-edge-line").is_some(), "held by a drag: the line stays wherever the pointer is");
}
