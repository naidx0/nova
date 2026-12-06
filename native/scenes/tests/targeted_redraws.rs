//! A control redraws the view that drew it, never the whole window: a press or a flip beside an open chat of 2000
//! messages builds that chat's cached column zero times. A window refresh drops every cached view in the window.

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
                    .child(div().debug_selector(|| "the-button".into()).child(Button::secondary("the-button", "Press").on_click(move |_, _, _| clicks.set(clicks.get() + 1)))),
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
fn a_toggle_flip_and_a_button_press_never_build_the_open_chat(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (flips, clicks) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (f, c) = (flips.clone(), clicks.clone());
    let (_host, vcx) = cx.add_window_view(move |_, cx| {
        let thread = cx.new(|cx| ThreadView::new(dm("Pilot", long_chat()), cx));
        let column = cx.new(|_| Column(thread));
        Host { column, flips: f, clicks: c }
    });
    vcx.update(|w, _| w.activate_window());
    for _ in 0..4 {
        frame(vcx);
    }
    assert!(builds() >= 1, "the chat column was drawn");

    let toggle = vcx.debug_bounds("the-toggle").expect("the toggle is drawn").center();
    let b0 = builds();
    vcx.simulate_click(toggle, Modifiers::none());
    for _ in 0..4 {
        frame(vcx);
    }
    assert_eq!(flips.get(), 1, "the flip reached the page's callback");
    let toggled = builds() - b0;

    let button = vcx.debug_bounds("the-button").expect("the button is drawn").center();
    let b1 = builds();
    vcx.simulate_click(button, Modifiers::none());
    for _ in 0..4 {
        frame(vcx);
    }
    assert_eq!(clicks.get(), 1, "the press reached the page's callback");
    let pressed = builds() - b1;
    println!("REDRAW toggle_column_builds={toggled} button_column_builds={pressed}");
    assert_eq!(toggled, 0, "a toggle flip built the 2000-message chat {toggled} times");
    assert_eq!(pressed, 0, "a button press built the 2000-message chat {pressed} times");
}
