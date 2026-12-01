//! #1029: `KeyRing::on` keeps an absolutely placed control where it was put (the sidebar's rows are absolute), and
//! makes an unplaced one relative so its band, an absolute child, sits round it.
use gpui::{div, px, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext, Window};
use nova_kit::controls::focus::KeyRing;
use nova_kit::ActiveTheme;

struct Stage;

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let placed = div().id("placed").absolute().left(px(40.)).top(px(30.)).w(px(100.)).h(px(20.)).debug_selector(|| "placed".into());
        let placed = KeyRing::new(&"placed".into(), None, window, cx).on(placed, 4., px(0.), &t);
        let flow = div().id("flow").w(px(100.)).h(px(20.)).debug_selector(|| "flow".into());
        let flow = KeyRing::new(&"flow".into(), None, window, cx).on(flow, 4., px(0.), &t);
        // an in-flow block first: a control turned relative would be laid out below it, not at its own top
        div().size_full().relative().flex().flex_col().child(div().w(px(100.)).h(px(200.))).child(placed).child(flow)
    }
}

#[gpui::test]
fn on_keeps_an_absolute_control_in_place_and_an_unplaced_one_in_flow(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(|_, _| Stage);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let placed = cx.debug_bounds("placed").expect("placed drawn");
    assert_eq!((placed.origin.x, placed.origin.y), (px(40.), px(30.)), "the absolute control stays where it was put");
    let flow = cx.debug_bounds("flow").expect("flow drawn");
    assert_eq!(flow.origin.y, px(200.), "the unplaced control stays in flow, after the block");
}
