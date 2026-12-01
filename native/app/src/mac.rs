//! macOS: the menu bar every Mac app has (the app menu with Hide and Quit, Edit for the text areas,
//! Window with Minimize and Zoom) and their shortcuts. Without it the menu bar shows a bare app
//! name and Command Q does nothing. The window keeps AppKit's own title bar (transparent, content
//! under it, the system's traffic lights at `nova_shell::chrome::traffic_light_position`).

use gpui::{actions, App, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType};
use nova_kit::controls::text_area::{Copy, Cut, Paste, Redo, SelectAll, Undo};

actions!(sequence_mac, [Quit, Hide, HideOthers, ShowAll, Minimize, Zoom, NewThread, OpenSettings, CloseWindow]);

/// Runs `act` on the active window's app view, as its in-window keys do (the menu has no keys of its own, so a key
/// the person rebinds on the Shortcuts page is never shadowed by the menu).
fn run(act: nova_scenes::pages::foundations::data::Act, cx: &mut App) {
    let Some(w) = cx.active_window() else { return };
    w.update(cx, |_, window, cx| {
        let Some(Some(root)) = window.root::<nova_scenes::Nova>() else { return };
        let acts = nova_scenes::pages::foundations::actions(root.downgrade(), nova_shell::Chrome::Mac);
        (acts.run)(act, window, cx);
    })
    .ok();
}

/// The app's name in the menu bar.
const APP: &str = nova_data::sequence_core::brand::APP_NAME;

pub fn init(cx: &mut App) {
    // A focused key field takes secure keyboard entry (#883); only the app itself reaches the system for it.
    nova_kit::controls::secure_input::arm();
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    // Closing Sequence's one window quits it (main.rs), so Command W puts the window away as a Mac app does when its
    // last window closes: the app keeps running and its Dock icon brings it back.
    cx.on_action(|_: &CloseWindow, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| {
        if let Some(w) = cx.active_window() {
            w.update(cx, |_, window, _| window.minimize_window()).ok();
        }
    });
    cx.on_action(|_: &NewThread, cx| run(nova_scenes::pages::foundations::data::Act::Go(nova_shell::Route::NewThread), cx));
    cx.on_action(|_: &OpenSettings, cx| run(nova_scenes::pages::foundations::data::Act::Go(nova_shell::Route::Settings), cx));
    cx.on_action(|_: &Zoom, cx| {
        if let Some(w) = cx.active_window() {
            w.update(cx, |_, window, _| window.zoom_window()).ok();
        }
    });
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
    ]);
}

/// The menu bar. Set after the first frame (main.rs), not in [`init`]: AppKit fills a new main menu with its own text
/// items (Writing Tools, AutoFill, Dictation), which loads their frameworks, 10 to 16 ms on the first-frame path of
/// every launch (Nov 24 2026). Menu items show the shortcuts [`init`] binds, so the keymap is already in place.
pub fn set_menus(cx: &mut App) {
    cx.set_menus(menus());
    crate::phase("menus");
}

fn menus() -> Vec<Menu> {
    vec![
        Menu::new(APP).items([
            MenuItem::action("Settings\u{2026}", OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(format!("Hide {APP}"), Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action(format!("Quit {APP}"), Quit),
        ]),
        Menu::new("File").items([MenuItem::action("New Thread", NewThread)]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::os_action("Redo", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        // AppKit adopts the menu named "Window" as the window list.
        Menu::new("Window").items([
            MenuItem::action("Close Window", CloseWindow),
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
        ]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(m: &Menu) -> Vec<String> {
        m.items
            .iter()
            .map(|i| match i {
                MenuItem::Action { name, .. } => name.to_string(),
                MenuItem::SystemMenu(_) => "(services)".into(),
                MenuItem::Separator => "-".into(),
                MenuItem::Submenu(s) => s.name.to_string(),
            })
            .collect()
    }

    #[test]
    fn the_menu_bar_is_a_mac_apps() {
        let m = menus();
        let titles: Vec<&str> = m.iter().map(|m| m.name.as_ref()).collect();
        assert_eq!(titles, ["Nova", "File", "Edit", "Window"], "the app menu first; Window by that exact name");
        assert_eq!(names(&m[0]), ["Settings\u{2026}", "-", "(services)", "-", "Hide Nova", "Hide Others", "Show All", "-", "Quit Nova"]);
        assert!(matches!(&m[0].items[0], MenuItem::Action { action, .. } if action.as_any().is::<OpenSettings>()), "Settings opens Settings");
        assert_eq!(names(&m[1]), ["New Thread"]);
        assert!(matches!(&m[1].items[0], MenuItem::Action { action, .. } if action.as_any().is::<NewThread>()), "File > New Thread starts one");
        assert_eq!(names(&m[2]), ["Undo", "Redo", "-", "Cut", "Copy", "Paste", "Select All"], "Undo and Redo head the Edit menu");
        assert!(matches!(m[2].items[0], MenuItem::Action { os_action: Some(OsAction::Undo), .. }), "Undo is the OS undo action");
        assert!(matches!(m[2].items[1], MenuItem::Action { os_action: Some(OsAction::Redo), .. }), "Redo is the OS redo action");
        assert_eq!(names(&m[3]), ["Close Window", "Minimize", "Zoom"], "Command W has a home in Window");
        assert!(matches!(&m[3].items[0], MenuItem::Action { action, .. } if action.as_any().is::<CloseWindow>()), "Close Window runs CloseWindow");
        let quit = m[0].items.last().map(|i| matches!(i, MenuItem::Action { action, .. } if action.as_any().is::<Quit>()));
        assert_eq!(quit, Some(true), "Quit Sequence runs Quit (Command Q)");
    }

    /// GPUI's Mac platform falls back to a text system that draws nothing without `font-kit`, and
    /// no Windows build or test notices if the macOS table goes missing.
    #[test]
    fn mac_builds_turn_on_core_text() {
        let manifest = include_str!("../Cargo.toml");
        let table = manifest.split("[target.'cfg(target_os = \"macos\")'.dependencies]").nth(1).expect("a macOS dependency table");
        let table = table.split("\n[").next().unwrap_or_default();
        assert!(
            table.lines().any(|l| l.starts_with("gpui_platform") && l.contains("\"font-kit\"")),
            "gpui_platform needs font-kit on macOS:\n{table}"
        );
    }
}
