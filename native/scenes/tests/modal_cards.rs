//! Manage (Home, Sandboxes), New Pilot (Home and Settings) open as a card over the screen they were clicked on:
//! the overlay layer holds the card, the route stays, and Escape and its own dismiss close it (walkthrough T10).

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn open(cx: &mut TestAppContext, route: Route) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        // Enter and Escape reach a text field as its own bindings, as in the running app.
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.run_until_parked();
    (view, vcx)
}

fn click(cx: &mut VisualTestContext, sel: &'static str) {
    cx.run_until_parked();
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
    // A card fades out as it closes (round 2, lane M): wait out the motion before reading the frame.
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    cx.run_until_parked();
}

fn route(nova: &gpui::Entity<Nova>, cx: &mut VisualTestContext) -> Route {
    cx.update(|_, cx| nova.read(cx).route.clone())
}

fn card_open(cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    // A card fades in and out (round 2, lane M): read it where its motion lands.
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    cx.run_until_parked();
    cx.update(|_, cx| nova_scenes::pages::modal::is_open(cx)) && cx.debug_bounds("modal-card").is_some()
}

/// `close` is the card's own dismiss: the x in its head, or Cancel where it holds a form.
fn opens_a_card_and_keeps_the_route(cx: &mut TestAppContext, start: Route, button: &'static str, inside: &'static str, close: &'static str) {
    let (nova, cx) = open(cx, start.clone());
    assert!(!card_open(cx));
    click(cx, button);
    assert!(card_open(cx), "{button} opens a card in the overlay layer");
    assert!(cx.debug_bounds(inside).is_some(), "{button}: its content ({inside}) is in the card");
    assert_eq!(route(&nova, cx), start, "{button}: the route stays");
    // Escape closes it.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!card_open(cx), "{button}: Escape closes the card");
    assert_eq!(route(&nova, cx), start);
    // Its dismiss closes it too.
    click(cx, button);
    assert!(card_open(cx));
    click(cx, close);
    assert!(!card_open(cx), "{button}: its close ({close}) closes the card");
    assert_eq!(route(&nova, cx), start);
}

#[gpui::test]
fn settings_new_pilot_opens_the_card(cx: &mut TestAppContext) {
    // Contract changed Nov 19 (owner: "pilots routed to our old pilot system"): New Pilot opens the focus card.
    // Contract change: New Pilot is one form card with Cancel and Create Pilot at its foot, so Cancel is its close.
    opens_a_card_and_keeps_the_route(cx, Route::SettingsPage("pilots".into()), "new-pilot", "describe-card", "describe-cancel");
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[gpui::test]
fn new_pilot_is_one_form_in_its_card_and_cancel_closes_it(cx: &mut TestAppContext) {
    // 1048: New Pilot lives in Settings > Pilots (Home is the start page).
    let (nova, cx) = open(cx, Route::SettingsPage("pilots".into()));
    // Contract change (coordinator relay, Nov 29: "Max dropped chat-style setup. Replace that dialog with the same
    // 'Make it yours' form as your onboarding"): the card holds the one Pilot form, no talk and no steps; a pick
    // changes it in place, the screen stays, and Cancel closes it.
    click(cx, "new-pilot");
    assert!(cx.debug_bounds("describe-form").is_some() && cx.debug_bounds("describe-sentence").is_none(), "the card holds the one form, no talk");
    let looks = nova_scenes::pages::settings::describe::looks().len();
    let i = (0..looks).find(|i| cx.debug_bounds(leak(format!("describe-look-{i}:off"))).is_some()).expect("a look not worn");
    click(cx, leak(format!("describe-look-{i}:off")));
    assert!(cx.debug_bounds(leak(format!("describe-look-{i}:on"))).is_some() && cx.debug_bounds("describe-card").is_some(), "a pick changes the form in its card");
    assert_eq!(route(&nova, cx), Route::SettingsPage("pilots".into()), "picking does not leave the screen");
    click(cx, "describe-cancel");
    assert!(!card_open(cx), "Cancel leaves the card");
}
