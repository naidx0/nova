//! Review of PR 1182 (ticket 1043), written from the done-when: a person's real draft that puts a long file chip at a
//! line end keeps the chip inside the composer.
#![cfg(test)]
use gpui::{div, px, size, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window};

use super::view::ThreadView;

struct Root(Entity<ThreadView>);
impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().child(self.0.clone()).child(nova_kit::overlays::layer(cx))
    }
}

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

/// Types `draft` into the site-launch composer in a window `w` wide and returns (composer box, every chip drawn).
fn typed(cx: &mut TestAppContext, w: f32, draft: &str) -> (gpui::Bounds<gpui::Pixels>, Vec<gpui::Bounds<gpui::Pixels>>) {
    cx.update(nova_kit::init);
    let model = super::data::ChatSource::thread(&super::data::Fixtures, "site-launch");
    let key = model.key.clone();
    let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| ThreadView::new(model, cx))));
    cx.simulate_resize(size(px(w), px(800.)));
    cx.run_until_parked();
    let view = root.read_with(cx, |r, _| r.0.clone());
    let composer = view.read_with(cx, |v, _| v.composer.clone());
    cx.update(|window, cx| composer.update(cx, |c, cx| c.focus(window, cx)));
    cx.run_until_parked();
    cx.simulate_input(draft);
    frames(cx);
    let text = composer.read_with(cx, |c, cx| c.text(cx).to_string());
    assert_eq!(text, draft, "the draft was typed");
    let boxed = cx.debug_bounds(Box::leak(format!("composer-{key}-box").into_boxed_str())).expect("the composer box draws");
    let chips = (0..4).filter_map(|i| cx.debug_bounds(Box::leak(format!("text-atom-{i}").into_boxed_str()))).collect();
    (boxed, chips)
}

fn inside(boxed: gpui::Bounds<gpui::Pixels>, chips: &[gpui::Bounds<gpui::Pixels>]) {
    assert!(!chips.is_empty(), "the file token draws as a chip");
    for c in chips {
        assert!(c.left() >= boxed.left() && c.right() <= boxed.right(), "chip {c:?} draws outside the composer {boxed:?}");
    }
}

/// A file name the line can hold, typed so it falls at the end of the first line at the 720 px window: it wraps whole.
#[gpui::test]
fn r1182_a_long_chip_at_a_line_end_wraps_whole_inside_the_composer(cx: &mut TestAppContext) {
    let (boxed, chips) = typed(cx, 720., "Please compare the header copy and numbers against [[+quarterly-research-findings-by-region.pdf]] today");
    inside(boxed, &chips);
}

/// A real attached file whose name is wider than the composer's line at the 720 px window (Attach files puts
/// `[[+name]]` at the caret): the chip still stays inside the composer.
#[gpui::test]
fn r1182_a_file_chip_wider_than_the_line_stays_inside_the_composer(cx: &mut TestAppContext) {
    let (boxed, chips) = typed(cx, 720., "Read [[+2026-11-quarterly-research-findings-by-region-and-channel-with-appendix-tables-final-v3.pdf]] first");
    inside(boxed, &chips);
}
