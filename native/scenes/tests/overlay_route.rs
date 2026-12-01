//! 1032 review: a route change closes every overlay layer, not only the top one (a select over the New Pilot card,
//! then a toast's "Connect a provider" action moves to Providers).

use gpui::{px, size, TestAppContext, VisualTestContext};
use nova_scenes::pages::modal;
use nova_scenes::pages::settings::state::{self, Ui};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use serde_json::json;

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
    vcx.run_until_parked();
}

#[gpui::test]
fn a_route_change_closes_a_select_and_the_card_under_it(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("overlay-route");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    api.pilot_defaults_set(&serde_json::from_value(json!({ "agent": "claude" })).unwrap()).unwrap();
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::Settings, Chrome::Mac));
    vcx.simulate_resize(size(px(1400.), px(900.)));
    vcx.update(|_, cx| nova_kit::overlays::settle(cx));
    frames(vcx);
    // Contract change (ui-r4 finding 17): New Pilot is the one focus card; the stepper card it opened here is gone.
    vcx.update(nova_scenes::pages::settings::open_new_pilot);
    frames(vcx);
    let card = vcx.debug_bounds("describe-card").expect("the New Pilot card");
    let anchor = nova_kit::overlays::Rect::new(f32::from(card.left()) + 20., f32::from(card.top()) + 60., 120., 28.);
    let entries = vec![nova_kit::overlays::MenuEntry::Item(nova_kit::overlays::MenuItem::new("pick-a", nova_kit::overlays::Lead::None, "Shipper"))];
    vcx.update(|w, cx| {
        nova_kit::overlays::open_menu("select-over-card", anchor, nova_kit::overlays::Placement::MENU, 160.0, entries, None, None, w, cx);
    });
    frames(vcx);
    assert_eq!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some("select-over-card"), "the popover opens on top");
    assert!(vcx.update(|_, cx| modal::is_open(cx)), "over the New Pilot card");
    vcx.update(|w, cx| nova_scenes::pages::settings::navigate(Route::SettingsPage("providers".into()), w, cx));
    frames(vcx);
    assert_eq!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx)), None, "the select and the card it was over both close");
    assert!(!vcx.update(|_, cx| modal::is_open(cx)), "no card left over the Providers page");
}
