//! The person's name bottom-left, edited in place (owner 22:51Z: "can't click his name bottom-left to edit it"). Its
//! own test binary: the kit's person is process-wide.

use gpui::{Modifiers, TestAppContext};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use std::sync::Mutex;

static SAVED: Mutex<Option<String>> = Mutex::new(None);

#[gpui::test]
fn clicking_the_name_edits_it_and_enter_saves_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    nova_kit::platform::set_me(Some("Jordan Lee"));
    nova_shell::on_rename(|n| *SAVED.lock().unwrap() = Some(n.to_string()));
    let (_view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Home, Chrome::Mac));
    cx.run_until_parked();
    assert!(cx.debug_bounds("profile-name-field").is_none());
    let name = cx.debug_bounds("profile-name").expect("the name bottom-left");
    cx.simulate_click(name.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("profile-name-field").is_some(), "an inline field in place of the name");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    cx.simulate_input("Max Rivera");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("profile-name-field").is_none(), "Enter closes the field");
    assert_eq!(SAVED.lock().unwrap().as_deref(), Some("Max Rivera"), "saved through the app's store");
    let me = nova_kit::platform::me();
    assert_eq!((me.name.as_str(), me.initials.as_str()), ("Max Rivera", "MR"));
}
