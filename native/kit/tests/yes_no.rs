//! The kit's plain yes/no pair: an X and a check, each a 28 px icon button with its word as its tooltip, each
//! answering with its own value.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{div, px, Context, IntoElement, Modifiers, ParentElement, Render, Styled, TestAppContext, Window};
use nova_kit::controls::{yes_no, YesNo};

struct Host(Rc<RefCell<Vec<bool>>>);

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let heard = self.0.clone();
        div().size_full().p(px(80.)).child(YesNo::new("ask", "Decline", "Accept").on_answer(move |yes, _, _| heard.borrow_mut().push(yes)))
    }
}

#[gpui::test]
fn the_pair_is_an_x_and_a_check_that_keep_their_words_and_answer(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let heard = Rc::new(RefCell::new(vec![]));
    let host = heard.clone();
    let (_view, cx) = cx.add_window_view(move |_, _| Host(host));
    cx.run_until_parked();
    assert_eq!((yes_no::NO_ICON, yes_no::YES_ICON), ("x", "check"));
    let (no, yes) = (cx.debug_bounds("ask-no").expect("the X"), cx.debug_bounds("ask-yes").expect("the check"));
    assert_eq!([no.size.width, no.size.height, yes.size.width, yes.size.height], [px(28.); 4], "two icon buttons, no words drawn");
    assert!(no.right() <= yes.left() && no.top() == yes.top(), "the X, then the check, on one line: {no:?} {yes:?}");
    // Each keeps its word: the tooltip shows it after the kit's delay.
    for (at, word) in [(no, "tooltip-Decline"), (yes, "tooltip-Accept")] {
        assert!(cx.debug_bounds(word).is_none(), "{word}: no tip before the pointer is there");
        cx.simulate_mouse_move(at.center(), None, Modifiers::none());
        cx.executor().advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        assert!(cx.debug_bounds(word).is_some(), "{word} shows under the pointer");
    }
    cx.simulate_click(no.center(), Modifiers::none());
    cx.simulate_click(yes.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*heard.borrow(), [false, true], "the X answers no and the check yes");
}
