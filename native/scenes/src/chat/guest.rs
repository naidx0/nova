//! A guest's message in a coding thread (after T3 Code's GuestMessageName, guestMessageStyle.tsx; MIT, T3 Tools Inc.):
//! a guest sends as the thread's owner, so the words sit on the right like the person's own bubble, under a small pill
//! with the guest's name.

use gpui::{div, AnyElement, App, InteractiveElement, IntoElement, ParentElement, SharedString, Styled};
use nova_kit::{label, u, ActiveTheme, Role};

/// The pill's height, its padding each side, and its gap over the bubble.
pub const PILL_H: f32 = 18.0;
pub const PILL_PAD: f32 = 6.0;
pub const PILL_GAP: f32 = 4.0;

/// `bubble` under its guest's name pill, both at the right.
pub fn named(name: &SharedString, bubble: AnyElement, cx: &App) -> AnyElement {
    let t = cx.theme();
    div()
        .debug_selector(|| "guest-message".into())
        .w_full()
        .flex()
        .flex_col()
        .items_end()
        .gap(u(PILL_GAP))
        .child(
            div()
                .debug_selector(|| "guest-name".into())
                .flex_none()
                .h(u(PILL_H))
                .px(u(PILL_PAD))
                .mr(u(4.))
                .flex()
                .items_center()
                .rounded_full()
                .bg(t.pill)
                .child(label(name.clone(), Role::META, t.text2).whitespace_nowrap()),
        )
        .child(div().w_full().child(bubble))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use crate::chat::{data, data::ChatSource, view::ThreadView};
    use gpui::{px, size, TestAppContext};

    /// SURFACES (Nov 23): in a coding thread a guest's message is the owner's right bubble under the guest's name pill;
    /// the person's own has no pill.
    #[gpui::test]
    fn a_guests_message_in_a_coding_thread_is_a_right_bubble_under_its_name(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let key = crate::pages::surfaces::SAMPLE_THREAD;
        let (view, vcx) = cx.add_window_view(|_, cx| {
            let mut v = ThreadView::new(data::Fixtures.thread(key), cx);
            v.coding = true;
            v.model.items.clear();
            v
        });
        vcx.simulate_resize(size(px(1400.), px(900.)));
        view.update(vcx, |v, cx| {
            v.push(data::Item::message(data::Who::priya(), "10:02", vec![data::Span::Text("Can you also fix the footer?".into())]), cx)
        });
        for _ in 0..2 {
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            vcx.run_until_parked();
        }
        let pill = vcx.debug_bounds("guest-name").expect("the guest's name pill");
        let msg = vcx.debug_bounds("guest-message").expect("the guest's message");
        let column = vcx.debug_bounds("composer-column").unwrap();
        assert!(pill.top() >= msg.top() && pill.bottom() < msg.bottom(), "the pill is over the bubble");
        assert!(f32::from(column.right() - pill.right()) < 40.0, "the pill sits at the right: {pill:?} in {column:?}");
        assert!(f32::from(pill.left() - column.left()) > f32::from(column.size.width) / 2.0, "on the owner's side, not the left");
    }
}
