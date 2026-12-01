//! Chats r3 (104d, 107d at 1100 and 720): with Details open, the top bar's pill and faces drew over the Details pane's
//! own header, and at 720 a sliver of chat showed left of the pane. The bar's title and controls end at the chat
//! column's right edge; where the chat has no room the pane covers it, with nothing of the chat showing.

use gpui::{px, size, TestAppContext};
use nova_kit::units::WINDOW_H;
use nova_scenes::{chat, Nova};
use nova_shell::{Chrome, Route};

#[gpui::test]
fn the_top_bar_stays_off_the_details_pane_and_no_sliver_of_chat_shows(cx: &mut TestAppContext) {
    cx.update(|cx| nova_kit::theme::init(cx));
    for (route, moment) in [(Route::Channel("site-launch".into()), chat::Moment::Details104d), (Route::Dm("Lead".into()), chat::Moment::Details107d)] {
        chat::stage(moment);
        let r = route.clone();
        let (_, vcx) = cx.add_window_view(move |_, _| Nova::new(r, Chrome::Mac));
        for w in [1100.0, 720.0] {
            vcx.simulate_resize(size(px(w), px(WINDOW_H)));
            vcx.run_until_parked();
            for _ in 0..4 {
                vcx.update(|win, cx| {
                    win.refresh();
                    win.draw(cx).clear(cx)
                });
            }
            let pane = vcx.debug_bounds("details-pane").unwrap_or_else(|| panic!("{route:?} {w}: Details is open"));
            for sel in ["top-bar", "header-right", "channel-title", "dm-title"] {
                if let Some(b) = vcx.debug_bounds(sel) {
                    if b.size.width > px(0.5) {
                        assert!(b.right() <= pane.left() + px(0.5), "{route:?} {w}: {sel} {b:?} runs over Details at {:?}", pane.left());
                    }
                }
            }
            // No sliver: the chat column is either a real column or gone under the pane.
            if let Some(body) = vcx.debug_bounds("thread-rows") {
                let shown = f32::from(pane.left().min(body.right()) - body.left());
                assert!(shown <= 0.5 || shown >= 300.0, "{route:?} {w}: a {shown} px sliver of chat beside Details");
            }
        }
        vcx.update(|w, _| w.remove_window());
    }
}

/// The audit's shots draw a 720 canvas inside a wider window: the panes are laid out by the canvas the root lays out,
/// not by the window around it (the 720 shot showed Details at its 380 rest with 75 px of chat beside it).
#[gpui::test]
fn a_narrow_canvas_in_a_wide_window_lays_the_panes_out_by_the_canvas(cx: &mut TestAppContext) {
    cx.update(|cx| nova_kit::theme::init(cx));
    chat::stage(chat::Moment::Details104d);
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::Channel("site-launch".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(nova_kit::units::WINDOW_W), px(WINDOW_H)));
    vcx.update(|_, cx| nova.update(cx, |v, _| v.canvas = Some(size(px(720.0), px(WINDOW_H)))));
    vcx.run_until_parked();
    for _ in 0..4 {
        vcx.update(|win, cx| {
            win.refresh();
            win.draw(cx).clear(cx)
        });
    }
    let pane = vcx.debug_bounds("details-pane").expect("Details is open");
    let page_left = nova_kit::units::sidebar_w() + 1.0;
    assert!(f32::from(pane.left()) <= page_left + 0.5, "Details covers the 720 canvas's page: it starts at {:?}, the page at {page_left}", pane.left());
    assert!(f32::from(pane.right()) <= 720.5, "and ends inside the canvas: {:?}", pane.right());
}
