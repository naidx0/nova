//! One spacing system: a channel's posts sit the same turn gap apart as a coding thread's turns (BRAND.md 6, 16
//! between turns); a channel kept the older 24.
#![cfg(test)]
use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext};

use super::data::{self, spans, ChatSource, Item, Who};
use super::items::TURN_GAP;
use super::view::ThreadView;

fn at(cx: &mut VisualTestContext, sel: String) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(sel.into_boxed_str()))
}

/// The air between two posts by different people, as drawn.
fn post_gap(cx: &mut TestAppContext) -> f32 {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (_view, vcx) = cx.add_window_view(move |_, cx| {
        let mut v = ThreadView::new(data::Fixtures.thread("site-launch"), cx);
        v.set_items(vec![Item::message(Who::priya(), "11:40", spans("The launch list is in the doc.")), Item::message(Who::me(), "11:42", spans("Thanks, reading it now."))]);
        v
    });
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let (a, b) = (at(vcx, "msg-row-0".into()).expect("the first post"), at(vcx, "msg-row-1".into()).expect("the second post"));
    f32::from(b.top()) - f32::from(a.bottom())
}

#[gpui::test]
fn a_channels_posts_sit_one_turn_gap_apart(cx: &mut TestAppContext) {
    let gap = post_gap(cx);
    assert!((gap - TURN_GAP).abs() < 0.5, "a channel's two posts are {gap} apart, a turn is {TURN_GAP}");
}
