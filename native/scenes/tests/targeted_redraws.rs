//! A control redraws the view that drew it, never the whole window: a press or a flip beside an open chat of 2000
//! messages builds that chat's cached column zero times. A window refresh drops every cached view in the window.
//!
//! The count is of keyboard presses on a focused control: GPUI itself refreshes the window when focus moves
//! (`Window::focus`), when input switches between mouse and keyboard (`last_input_modality`), and on every mouse down
//! and up over an element with an id (its `:active` state), none of which the kit owns. A mouse click's count is
//! printed, not held.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{div, px, AppContext, Context, Entity, InteractiveElement, IntoElement, Modifiers, ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window};
use nova_kit::controls::{Button, Toggle};
use nova_scenes::chat::data::{dm, t, Item, Who};
use nova_scenes::chat::ThreadView;

thread_local! {
    static COLUMN_BUILDS: Cell<usize> = const { Cell::new(0) };
}

/// The open chat as the app holds it: its own view, drawn through the cache.
struct Column(Entity<ThreadView>);

impl Render for Column {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        COLUMN_BUILDS.with(|c| c.set(c.get() + 1));
        div().size_full().child(self.0.clone())
    }
}

struct Host {
    column: Entity<Column>,
    flips: Rc<Cell<usize>>,
    clicks: Rc<Cell<usize>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (flips, clicks) = (self.flips.clone(), self.clicks.clone());
        div()
            .size_full()
            .flex()
            .child(
                div().flex_none().w(px(200.)).flex().flex_col().items_start().gap(px(16.))
                    .child(div().debug_selector(|| "the-toggle".into()).child(Toggle::new("the-toggle", false).on_change(move |_, _, _| flips.set(flips.get() + 1))))
                    .child(div().debug_selector(|| "the-button".into()).child(Button::secondary("the-button", "Press").on_async(move |_, _, _| {
                        clicks.set(clicks.get() + 1);
                        async { Ok::<(), ()>(()) }
                    }))),
            )
            .child(div().flex_1().h_full().child(self.column.clone().cached(div().size_full().style().clone())))
    }
}

fn long_chat() -> Vec<Item> {
    let who = Who::Person { name: "Sample Person".into(), initials: "SP".into(), fill: 0x5b8def };
    (0..2000).map(|i| Item::message(who.clone(), "10:00", vec![t(&format!("Message {i}"))])).collect()
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
}

fn builds() -> usize {
    COLUMN_BUILDS.with(Cell::get)
}

#[gpui::test]
fn a_key_press_on_a_toggle_or_a_button_never_builds_the_open_chat(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (flips, clicks) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (f, c) = (flips.clone(), clicks.clone());
    let (host, vcx) = cx.add_window_view(move |_, cx| {
        let thread = cx.new(|cx| ThreadView::new(dm("Pilot", long_chat()), cx));
        let column = cx.new(|_| Column(thread));
        Host { column, flips: f, clicks: c }
    });
    vcx.update(|w, _| w.activate_window());
    let settle = |vcx: &mut VisualTestContext| {
        for _ in 0..4 {
            frame(vcx);
        }
    };
    settle(vcx);
    assert!(builds() >= 1, "the chat column was drawn");
    // A click focuses the control; a key no control takes moves the window to keyboard input.
    let focus = |at: gpui::Point<gpui::Pixels>, vcx: &mut VisualTestContext| {
        vcx.simulate_click(at, Modifiers::none());
        settle(vcx);
        vcx.simulate_keystrokes("f12");
        settle(vcx);
    };
    // A key click lands on the key's release; the test context's keystrokes send only the press.
    let space = |vcx: &mut VisualTestContext| {
        vcx.simulate_keystrokes("space");
        vcx.simulate_event(gpui::KeyUpEvent { keystroke: gpui::Keystroke::parse("space").expect("a keystroke") });
        settle(vcx);
    };

    let toggle = vcx.debug_bounds("the-toggle").expect("the toggle is drawn").center();
    let b0 = builds();
    vcx.simulate_click(toggle, Modifiers::none());
    settle(vcx);
    let mouse = builds() - b0;
    focus(toggle, vcx);
    assert_eq!(flips.get(), 2, "both clicks reached the page's callback");
    let b1 = builds();
    space(vcx);
    assert_eq!(flips.get(), 3, "Space reached the page's callback");
    let toggled = builds() - b1;

    let button = vcx.debug_bounds("the-button").expect("the button is drawn").center();
    focus(button, vcx);
    assert_eq!(clicks.get(), 1, "the click reached the button's callback");
    // A pressed button takes no second press until its done pose has played out; it moves on as the host draws.
    nova_kit::motion::set_virtual_now(Some(std::time::Instant::now() + std::time::Duration::from_secs(10)));
    host.update(vcx, |_, cx| cx.notify());
    settle(vcx);
    let b2 = builds();
    space(vcx);
    nova_kit::motion::set_virtual_now(None);
    assert_eq!(clicks.get(), 2, "Space reached the button's callback");
    let pressed = builds() - b2;

    println!("REDRAW toggle_mouse_click={mouse} toggle_space={toggled} button_space={pressed}");
    assert_eq!(toggled, 0, "Space on a focused toggle built the 2000-message chat {toggled} times");
    assert_eq!(pressed, 0, "Space on a focused button built the 2000-message chat {pressed} times");
    // GPUI's own :active refresh on mouse down and up is all a click may cost; a control of ours adds none.
    assert!(mouse <= 2, "a click on a toggle built the 2000-message chat {mouse} times");
}
