//! Reading a thread: the person's own sent prompt is words they can select and copy, as an answer's are.
#![cfg(test)]
use gpui::{point, px, size, Bounds, Modifiers, MouseButton, Pixels, TestAppContext, VisualTestContext};

use super::data::{self, ChatSource, Item};
use super::view::ThreadView;

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_kit::selectable::bind_keys(cx);
    });
}

fn draw(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
}

fn at(cx: &mut VisualTestContext, sel: String) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(sel.into_boxed_str()))
}

/// The person's own prompt, sent: a drag over its words selects them, as over an answer's, so they can copy it. It was
/// drawn as plain text no drag could take. In a coding thread (its bubble) and a Pilot's DM alike.
#[gpui::test]
fn the_persons_sent_prompt_is_words_to_select(cx: &mut TestAppContext) {
    init(cx);
    for (key, coding) in [("site-launch", true), ("dm:Lead", false)] {
        let words = "make me a better way to view it in dark mode so the text is visible";
        let (view, vcx) = cx.add_window_view(move |_, cx| {
            let mut v = ThreadView::new(data::Fixtures.thread(key), cx);
            v.coding = coding;
            v.set_items(vec![Item::bubble(words)]);
            v
        });
        vcx.simulate_resize(size(px(1280.), px(800.)));
        draw(vcx);
        let sel = format!("sel:{}:msg-0.0", view.entity_id());
        let run = at(vcx, sel.clone()).unwrap_or_else(|| panic!("{key}: the prompt's words are a selectable run ({sel})"));
        let y = run.top() + px(8.);
        let (from, to) = (point(run.left() + px(1.), y), point(run.left() + px(60.), y));
        vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        for i in 1..=6 {
            let x = from.x + (to.x - from.x) * (i as f32 / 6.);
            vcx.simulate_mouse_move(point(x, y), Some(MouseButton::Left), Modifiers::none());
        }
        vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        draw(vcx);
        let picked = vcx.update(|_, cx| nova_kit::selectable::selected_text(cx)).unwrap_or_else(|| panic!("{key}: the drag selected words"));
        assert!(!picked.trim().is_empty() && words.starts_with(picked.trim_start()), "{key}: the start of the prompt: {picked:?}");
        vcx.update(|_, cx| nova_kit::selectable::clear(cx));
    }
}
