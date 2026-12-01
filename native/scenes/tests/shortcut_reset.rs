//! Settings > Shortcuts after T3 Code's keybindings: a changed shortcut carries its own "Reset to default", and only a
//! changed one does.

use gpui::{Modifiers, TestAppContext};
use nova_scenes::pages::settings::state;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

#[gpui::test]
fn a_changed_shortcut_resets_on_its_own(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("shortcuts".into()), Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("shortcut-0").is_some(), "New chat is drawn");
    assert!(vcx.debug_bounds("shortcut-reset-0").is_none(), "a default binding has no reset");
    vcx.update(|w, cx| {
        state::update(w, cx, |s| {
            s.shortcuts.start(0);
            s.shortcuts.press("n", &["cmd", "shift"]);
            s.shortcuts.start(1);
            s.shortcuts.press("j", &["cmd"]);
        })
    });
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("shortcut-reset-0").is_some() && vcx.debug_bounds("shortcut-reset-1").is_some(), "each changed binding offers its reset");
    assert!(vcx.debug_bounds("shortcut-reset-2").is_none(), "an untouched one does not");
    let b = vcx.debug_bounds("shortcut-reset-0").unwrap();
    vcx.simulate_click(b.center(), Modifiers::none());
    vcx.run_until_parked();
    let r = vcx.update(|_, cx| state::ui(cx).shortcuts.clone());
    assert_eq!(r.keys[0], "cmd-n", "New chat is back on its default");
    assert_eq!(r.keys[1], "cmd-j", "the other change stays");
    assert_eq!(r.recording, None, "the click resets; it does not also start recording the row");
    assert!(vcx.debug_bounds("shortcut-reset-0").is_none(), "and its reset goes away");
}
