//! The name field bottom-left closes when the person clicks away, keeping what they typed (Max, Nov 25 walk: "just
//! standing there ... click Enter, finally it goes away"). Its own test binary: the kit's person is process-wide.

use gpui::{point, px, Modifiers, TestAppContext};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use std::sync::Mutex;

static SAVED: Mutex<Option<String>> = Mutex::new(None);

#[gpui::test]
fn the_name_starts_as_text_and_clicking_away_saves_and_closes_the_field(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    nova_kit::platform::set_me(Some("Jordan Lee"));
    nova_shell::on_rename(|n| *SAVED.lock().unwrap() = Some(n.to_string()));
    let (_view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Home, Chrome::Mac));
    cx.run_until_parked();
    assert!(cx.debug_bounds("profile-name-field").is_none(), "the name starts as plain text, never an open field");
    let name = cx.debug_bounds("profile-name").expect("the name bottom-left");
    cx.simulate_click(name.center(), Modifiers::none());
    cx.run_until_parked();
    let field = cx.debug_bounds("profile-name-field").expect("an inline field in place of the name");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    cx.simulate_input("Max Rivera");
    // Away from the field: well above it, in the sidebar's own rows.
    cx.simulate_click(point(field.center().x, field.top() - px(300.)), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("profile-name-field").is_none(), "a click away closes the field");
    assert_eq!(SAVED.lock().unwrap().as_deref(), Some("Max Rivera"), "and keeps what was typed");
    assert_eq!(nova_kit::platform::me().name.as_str(), "Max Rivera");
}
