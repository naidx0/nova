//! Home and Factory driven through GPUI's test app: real clicks on the drawn pages move the page
//! state (tabs, waiting actions, the board, the ticket view, Later).

use gpui::{px, Entity, Modifiers, TestAppContext, VisualTestContext};
use nova_scenes::pages::factory::data::{Column, SIGNUP_FORM};
use nova_scenes::pages::factory::{FactoryState, View};
use nova_scenes::pages::home::{HomeState, Tab};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn open(cx: &mut TestAppContext, route: Route) -> (Entity<Nova>, &mut VisualTestContext) {
    cx.update(nova_kit::theme::init);
    let (v, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.run_until_parked();
    (v, vcx)
}

fn click(cx: &mut VisualTestContext, sel: &'static str) {
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

fn factory(cx: &mut VisualTestContext) -> FactoryState {
    cx.update(|_, cx| cx.global::<FactoryState>().clone())
}

fn home(cx: &mut VisualTestContext) -> HomeState {
    cx.update(|_, cx| cx.global::<HomeState>().clone())
}

#[gpui::test]
fn a_board_card_opens_its_ticket_and_the_breadcrumb_goes_back(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, Route::Factory);
    click(cx, "ticket-card-102");
    assert_eq!(factory(cx).view, View::Ticket(SIGNUP_FORM));
    assert!(cx.debug_bounds("ticket-card-102").is_none(), "the board is gone");
    // The ticket is its conversation (owner, Nov 5): the run shows in the talk, its changes and checks beside it.
    assert!(cx.debug_bounds("ticket-run").is_some(), "the run is in the talk, no toggle");
    assert!(cx.debug_bounds("ticket-changes").is_some() && cx.debug_bounds("ticket-checks").is_some());
    click(cx, "crumb-factory");
    assert_eq!(factory(cx).view, View::Board);
    assert!(cx.debug_bounds("ticket-card-105").is_some(), "the board is back");
}

#[gpui::test]
fn later_start_moves_a_ticket_onto_the_board(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, Route::Factory);
    // Later is the strip under the board (owner, Nov 5): a click opens it.
    assert!(cx.debug_bounds("later-start-108").is_none(), "collapsed at first");
    click(cx, "factory-later-strip");
    assert!(factory(cx).later_open);
    click(cx, "later-start-108");
    let s = factory(cx);
    assert_eq!(s.ticket(108).unwrap().column(), Some(Column::Queued));
    assert!(cx.debug_bounds("later-start-108").is_none(), "it left the Later list");
}

/// 1048 (owner walk-through Nov 12): Home is the start page, a centred composer with suggestions. Contract change
/// (docs/sidebar-clean-plan.md slice 1): while something waits, Needs you's card sits under the start box; the controls
/// stay on the Needs you page.
#[gpui::test]
fn home_is_the_start_page_with_the_composer_and_no_needs_you(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, Route::Home);
    let composer = cx.debug_bounds("home-composer").expect("the composer is on Home");
    let body = cx.debug_bounds("home-start").expect("the start column");
    assert!((composer.center().x - body.center().x).abs() < px(2.), "the composer is centred");
    let s0 = cx.debug_bounds("home-suggestion-0").expect("suggestions under the composer");
    let s1 = cx.debug_bounds("home-suggestion-1").expect("the second suggestion pill");
    // A6: the suggestions are quiet pills on one wrapping horizontal row — same row line, 28 tall, side by side.
    assert!((s0.center().y - s1.center().y).abs() < px(1.), "the pills share one row, not a vertical list");
    assert!(s0.left() < s1.left() && s0.size.height == px(28.), "a 28 tall pill beside its neighbour");
    let needs = cx.debug_bounds("home-needs").expect("Needs you under the start box while something waits");
    assert!(needs.top() > composer.bottom(), "under the composer: {needs:?} vs {composer:?}");
    assert!(cx.debug_bounds("control-controls").is_none(), "the controls stay on the Needs you page");
    // Contract change (owner, walk r6: "Home docs usage" is the switch, and Memory goes into it as a fourth segment):
    // the switch is Home, Docs, Usage and Memory.
    assert!(cx.debug_bounds("home-view-seg3").is_some() && cx.debug_bounds("home-view-seg4").is_none(), "the switch is Home, Docs, Usage and Memory");
    // A suggestion fills the composer; nothing is sent.
    click(cx, "home-suggestion-0");
    assert!(cx.debug_bounds("home-composer").is_some(), "Home stays");
}

/// A7: arrows or a digit switch the Home tab; the workspace switcher is 28. Contract change (walk r6 audit gap 11:
/// one look for switching a view): the Home switch is the BRAND Segments track like every view switch, a pill track
/// around the chosen pill, each segment the kit's pick height; it was Reason's tint pills, 28 tall with no track.
#[gpui::test]
fn the_home_switch_is_the_track_the_keys_move(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, Route::Home);
    let seg = cx.debug_bounds("home-view-seg0").expect("the Home pill");
    assert_eq!(seg.size.height, px(nova_kit::controls::segmented::PICK_H), "a segment is the pick height");
    let glide = cx.debug_bounds("home-view-glide").expect("the chosen pill");
    let track = cx.debug_bounds("home-view").expect("the switch");
    let (track_r, thumb_r) = nova_kit::controls::segmented_corners();
    assert_eq!(glide.size.height, px(2. * thumb_r), "the chosen pill is a full pill: {glide:?}");
    assert_eq!(track.size.height, px(2. * track_r), "a pill track stands around it: {track:?}");
    let ws = cx.debug_bounds("sb-workspace").expect("the workspace switcher");
    assert_eq!(ws.size.height, px(28.), "the switcher is 28");
    click(cx, "home-view-seg0");
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert!(cx.debug_bounds("doc-0").is_some(), "right opens Docs");
    cx.simulate_keystrokes("3");
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-card").is_some(), "3 opens Usage");
    cx.simulate_keystrokes("1");
    cx.run_until_parked();
    assert!(cx.debug_bounds("home-composer").is_some(), "1 is back on Home");
}

/// 1048, contract change (docs/sidebar-clean-plan.md slice 4): Mission Control has no tabs; Needs you in full is its
/// own page, opened from "See all" under Home's card, and acting on an item works there.
#[gpui::test]
fn needs_you_opens_from_homes_see_all_and_its_actions_work(cx: &mut TestAppContext) {
    let (nova, cx) = open(cx, Route::Home);
    click(cx, "home-needs-all");
    assert_eq!(factory(cx).view, View::Needs);
    assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::Factory);
    assert!(cx.debug_bounds("factory-tabs").is_none(), "no tabs over it");
    let before = home(cx).waiting.len();
    click(cx, "wait-post-approve");
    let s = home(cx);
    assert_eq!(s.waiting.len(), before - 1, "the answered item leaves the list");
    assert_eq!(s.asked[0].answer, "Approved");
}

/// 1048: Control, which repeated Needs you, is gone; its old scenes and Home's old Needs you lead to Mission Control.
#[gpui::test]
fn the_old_control_route_leads_to_mission_control(cx: &mut TestAppContext) {
    use nova_scenes::pages::home::{scene, Preset};
    for p in [Preset::Control, Preset::ControlAdvanced, Preset::Waiting] {
        let route = scene(p);
        assert_eq!(route, Route::Factory, "{p:?}");
        let (_, cx) = open(cx, route);
        assert_eq!(factory(cx).view, View::Needs, "{p:?}");
        assert!(cx.debug_bounds("wait-post-approve").is_some(), "{p:?}: Needs you is drawn");
        assert!(cx.debug_bounds("control-running").is_some(), "{p:?}: the running work beside it");
        assert!(cx.debug_bounds("home-view").is_none(), "{p:?}: not Home");
    }
}

#[gpui::test]
fn review_in_needs_you_opens_the_factory_ticket(cx: &mut TestAppContext) {
    let (nova, cx) = open(cx, nova_scenes::pages::home::scene(nova_scenes::pages::home::Preset::Waiting));
    // The waiting preset's merge item is ticket 105 now (the wait-merge fixture went).
    click(cx, "wait-ticket:105-review");
    assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::Factory);
    assert_eq!(factory(cx).view, View::Ticket(SIGNUP_FORM));
    assert_eq!(home(cx).waiting.len(), 3, "Review keeps the item waiting");
}

#[gpui::test]
fn a_select_opens_its_menu_and_picks(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, Route::Home);
    // Home, Docs, Usage: Docs is the second segment.
    click(cx, "home-view-seg1");
    assert_eq!(home(cx).tab, Tab::Docs);
    let open = |cx: &mut VisualTestContext| cx.update(|_, cx| nova_kit::overlays::is_open("menu-docs-sort", cx));
    assert!(!open(cx), "closed at first");
    click(cx, "menu-docs-sort");
    assert_eq!(home(cx).open_menu, Some("docs-sort"));
    assert!(open(cx), "the options open in the overlay layer");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!open(cx), "Escape closes the menu");
    assert_eq!(home(cx).open_menu, None);
    click(cx, "menu-docs-sort");
    // Recent is highlighted; Down moves to Name and Enter picks it.
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    let s = home(cx);
    assert_eq!(s.value("docs-sort"), "Name");
    assert_eq!(s.open_menu, None, "picking closes the menu");
    assert!(!open(cx));
}

/// The ticket's changes sit beside its talk (owner, Nov 5: talk inside the work instead of sending people away): the file a
/// run step edited is listed there, and nothing on the page leaves the Factory for a bare thread.
#[gpui::test]
fn a_tickets_changes_sit_beside_its_talk_and_it_never_leaves_the_factory(cx: &mut TestAppContext) {
    let (nova, cx) = open(cx, Route::Factory);
    click(cx, "ticket-card-102");
    let side = cx.debug_bounds("ticket-changes").expect("the changes are beside the talk");
    let talk = cx.debug_bounds("ticket-run").expect("the run is in the talk");
    assert!(side.left() > talk.right(), "beside it, on the right");
    assert!(cx.debug_bounds("ticket-open-thread").is_none(), "no Open thread");
    click(cx, "run-step-1");
    assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::Factory, "Edited SignupForm.tsx stays in Mission Control");
}
