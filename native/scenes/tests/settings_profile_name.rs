//! The owner: "change my name to Max, didn't save, so the name changing didn't work at
//! all." Settings' Profile and Overview drew the person's name as a plain row, so the place the person goes to rename
//! themselves could not. The name is a field there: Enter saves it through the app's own store, every surface that
//! names the person follows, and a restart reads it back. Its own test binary: the kit's person is process-wide.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::testing::TestDir;
use nova_scenes::pages::foundations::settings;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
    }
}

fn rename_at(cx: &mut VisualTestContext, field: &'static str, to: &str) {
    let b = cx.debug_bounds(field).unwrap_or_else(|| panic!("{field}: the name is a field"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    cx.simulate_input(to);
    cx.simulate_keystrokes("enter");
    frames(cx);
}

#[gpui::test]
fn the_profile_row_renames_the_person_and_the_name_survives_a_restart(cx: &mut TestAppContext) {
    let dir = TestDir::new(format!("profile-name-{}", std::process::id()));
    std::env::set_var("SEQUENCE_DATA", dir.path());
    settings::enable_for_this_test();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    nova_kit::platform::set_me(Some("Jordan Lee"));
    // As at launch: the saved name (none yet) and the app's save for a new one.
    let _ = nova_scenes::launch_appearance(nova_kit::Mode::Light);
    let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("account".into()), Chrome::Mac));
    frames(cx);
    rename_at(cx, "account-me-field", "Max");
    assert_eq!(nova_kit::platform::me().name, "Max", "the app names the person Max at once");
    assert_eq!(settings::get("me.name").as_deref(), Some("Max"), "saved in the app's store");
    let first = nova_scenes::pages::settings::data::members().into_iter().next().expect("the person");
    assert_eq!((first.name.as_ref(), first.initials.as_ref()), ("Max", "MA"), "Members names the person by it too");
    // The sidebar's foot names the person too (WIP run: it kept the launch name until a restart).
    assert!(cx.debug_bounds("profile-name:Max").is_some(), "the sidebar's foot says Max");
    assert!(cx.debug_bounds("profile-name:Jordan Lee").is_none(), "not the old name");

    // Overview carries the same field.
    cx.update(|_, cx| {
        nova.update(cx, |v, cx| {
            v.route = Route::SettingsPage("overview".into());
            cx.notify();
        })
    });
    frames(cx);
    rename_at(cx, "overview-me-field", "Sam Doe");
    assert_eq!(settings::get("me.name").as_deref(), Some("Sam Doe"), "Overview saves as Profile does");

    // A restart: the process forgets the person, launch reads the saved name back.
    nova_kit::platform::set_me(None);
    let _ = nova_scenes::launch_appearance(nova_kit::Mode::Light);
    assert_eq!(nova_kit::platform::me().name, "Sam Doe", "the name survives a restart");
}
