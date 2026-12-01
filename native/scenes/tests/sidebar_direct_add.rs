//! #1046, contract changed Nov 30 (owner, 01:05: "We should have the same thing for channels, but these should be on
//! hover and same thing for palettes [Pilots] as well"; the coordinator's call with it: People's + is "Invite" when an
//! invite flow exists): the People head's + is one action, Invite, which opens Settings > People (the invite and code
//! flow) with no menu. It was a menu of three; New message is New, and Add an agent is the Pilots head's +.
//! Contract changed Dec 1 (walk, 01.png: adding a friend was "only from search"): the one action is Add friend, its
//! sheet straight over the page, with no Customize sheet to go through.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn click(cx: &mut VisualTestContext, s: &'static str) {
    let at = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn")).center();
    cx.simulate_click(at, Modifiers::none());
    frame(cx);
    frame(cx);
}

#[gpui::test]
fn the_people_plus_invites_in_one_click(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    let plus = vcx.debug_bounds("sb-direct-add").expect("the + on the People header");
    let title = vcx.debug_bounds("direct-title").expect("the People label");
    assert!(plus.left() > title.right() + gpui::px(100.) && (plus.center().y - title.center().y).abs() < gpui::px(1.), "the + sits at the header's right, on the label's line: {plus:?} vs {title:?}");
    assert!(vcx.debug_bounds("customize-sheet").is_none(), "control: no sheet before the click");
    click(vcx, "sb-direct-add");
    assert_ne!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some("sb-direct-menu"), "no menu: the + is one action");
    for s in ["sb-direct-menu-message", "sb-direct-menu-invite", "sb-direct-menu-agent"] {
        assert!(vcx.debug_bounds(s).is_none(), "{s}: no choices to make");
    }
    assert_eq!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some("people-join-sheet"), "the + opens Add friend's sheet");
    assert!(vcx.debug_bounds("customize-sheet").is_none(), "with no Customize sheet to go through");
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Home, "the route stays");
}

/// Add an agent left the People + with the change above; its flow is the Pilots head's New Pilot, and it keeps its
/// contract there. Contract changed Nov 19 (owner: "a pop-up focus mode"): it opens the New Pilot focus card, not a page
/// of the Settings sheet; the route stays Home.
#[gpui::test]
fn new_pilot_on_the_pilots_plus_opens_the_one_pilot_form(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    frame(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    click(vcx, "sb-pilots-add");
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    frame(vcx);
    click(vcx, "sb-pilots-menu-pilot-new");
    assert!(vcx.debug_bounds("describe-card").is_some() && vcx.debug_bounds("settings-sheet").is_none(), "New Pilot opens the focus card");
    // Contract change (Max, Nov 25 2026): the talk opens asking what the Pilot should do (composer + big role pills).
    // Contract change (coordinator relay, Nov 29: "Max dropped chat-style setup"): the card is the one Pilot form.
    assert!(vcx.debug_bounds("describe-form").is_some() && vcx.debug_bounds("describe-sentence").is_none(), "the card opens on the one Pilot form");
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Home, "the route stays");
}
