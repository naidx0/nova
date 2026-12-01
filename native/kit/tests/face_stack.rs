//! Walk r4 (owner, Nov 28, shot 04): a group's face is up to three member faces stacked as one, one behind at the top
//! and two in front overlapping below it, capped at three.

use gpui::{div, px, Context, IntoElement, ParentElement, Render, Styled, TestAppContext, Window};
use nova_kit::controls::face_stack;

struct Host(usize);

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let faces = (0..self.0).map(|_| div().size(px(nova_kit::controls::stack_face(32.) - 3.)).rounded_full().bg(gpui::red()).into_any_element());
        div().p(px(10.)).child(face_stack(faces, 32., gpui::white()))
    }
}

fn bounds(cx: &mut gpui::VisualTestContext, i: usize) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(format!("face-stack-{i}").into_boxed_str()))
}

#[gpui::test]
fn three_faces_stack_one_behind_two_in_front_and_a_fourth_is_not_drawn(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| Host(4));
    cx.run_until_parked();
    let (back, left, right) = (bounds(cx, 0).unwrap(), bounds(cx, 1).unwrap(), bounds(cx, 2).unwrap());
    assert!(bounds(cx, 3).is_none(), "capped at three");
    assert!(back.origin.y < left.origin.y && left.origin.y == right.origin.y, "one behind at the top, two in front below");
    assert!(left.origin.x < back.origin.x && back.origin.x < right.origin.x, "the one behind sits between the two");
    assert!(left.right() > right.origin.x, "the two in front overlap");
    assert!(back.bottom() > left.origin.y, "and overlap the one behind");
}

#[gpui::test]
fn two_faces_overlap_on_the_diagonal(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| Host(2));
    cx.run_until_parked();
    let (back, front) = (bounds(cx, 0).unwrap(), bounds(cx, 1).unwrap());
    assert!(bounds(cx, 2).is_none());
    assert!(front.origin.x > back.origin.x && front.origin.y > back.origin.y && back.right() > front.origin.x && back.bottom() > front.origin.y);
}
