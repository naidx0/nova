//! Ticket 1043 (owner walkthrough, Nov 12 2026): the composer's + menu is Attach (images included), the tools and the
//! slash commands; Image, Screenshot and Sandbox are gone from it.
#![cfg(test)]
use gpui::{div, App, AppContext as _, Context, Entity, IntoElement, Modifiers, ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window};
use nova_kit::controls::composer::CommandKind;
use nova_kit::overlays::{Menu, MenuEntry, Rect};

use super::view::{open_add_menu, ThreadView};

struct Root(Entity<ThreadView>);
impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().child(self.0.clone()).child(nova_kit::overlays::layer(cx))
    }
}

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn ids(menu: &Entity<Menu>, cx: &mut VisualTestContext) -> Vec<String> {
    menu.read_with(cx, |m, _| m.entries.iter().filter_map(|e| if let MenuEntry::Item(it) = e { Some(it.id.to_string()) } else { None }).collect())
}

fn drawn(id: String, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(Box::leak(id.into_boxed_str())).is_some()
}

/// Max, Nov 25 walk (A2): the plus is for adding things, Attach files first, then a page, a mention, a goal, the commands,
/// the tools and the skills; the model is not in it (it is under the box), and Attach files opens the file picker.
#[gpui::test]
fn the_plus_menu_adds_things_attach_first_and_holds_no_model(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let model = super::data::ChatSource::thread(&super::data::Fixtures, "site-launch");
    let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| ThreadView::new(model, cx))));
    cx.run_until_parked();
    let view = root.read_with(cx, |r, _| r.0.clone());
    let composer = view.read_with(cx, |v, _| v.composer.downgrade());
    // A coding thread's box holds a model words-and-all; its plus must still not list it.
    view.update(cx, |v, cx| v.composer.update(cx, |c, cx| c.set_model_words(true, cx)));
    let rect = Rect { x: 100., y: 600., w: 28., h: 28. };
    for dm in [false, true] {
        let menu = cx.update(|window, cx: &mut App| open_add_menu(composer.clone(), dm, None, Some(rect), window, cx)).expect("menu opens");
        let rows = ids(&menu, cx);
        assert!(!rows.iter().any(|r| r == "model"), "dm={dm}: no Model row: {rows:?}");
        let at = |id: &str| rows.iter().position(|r| r == id).unwrap_or_else(|| panic!("dm={dm}: a {id} row: {rows:?}"));
        let want = if dm { vec!["attach", "page", "mention", "goal", "tools"] } else { vec!["attach", "page", "mention", "goal", "commands", "tools"] };
        let got: Vec<usize> = want.iter().map(|id| at(id)).collect();
        assert!(got.windows(2).all(|w| w[0] < w[1]), "dm={dm}: rows in the order {want:?}: {rows:?}");
        if let Some(skills) = rows.iter().position(|r| r == "skills") {
            assert!(skills > at("tools"), "dm={dm}: Skills after Tools: {rows:?}");
        }
        // Attach files asks the OS for files.
        let attach = menu.read_with(cx, |m, _| {
            m.entries.iter().find_map(|e| match e {
                MenuEntry::Item(it) if it.id.as_ref() == "attach" => it.on_select.clone(),
                _ => None,
            })
        });
        // (the same row serves both menus; the OS's flag, once set, stays set, so the first menu proves it)
        if !dm {
            assert!(!cx.did_prompt_for_paths(), "nothing asked yet");
        }
        cx.update(|window, cx: &mut App| (attach.expect("Attach files does something"))(window, cx));
        assert!(cx.did_prompt_for_paths(), "dm={dm}: Attach files opens the file picker");
        cx.update(nova_kit::overlays::close_all);
    }
}

#[gpui::test]
fn t1043_the_plus_menu_lists_attach_the_tools_and_the_slash_commands(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let model = super::data::ChatSource::thread(&super::data::Fixtures, "site-launch");
    let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| ThreadView::new(model, cx))));
    cx.run_until_parked();
    let view = root.read_with(cx, |r, _| r.0.clone());
    let composer = view.read_with(cx, |v, _| v.composer.downgrade());
    let rect = Rect { x: 100., y: 600., w: 28., h: 28. };
    for dm in [true, false] {
        let menu = cx.update(|window, cx: &mut App| open_add_menu(composer.clone(), dm, None, Some(rect), window, cx)).expect("menu opens");
        let rows = ids(&menu, cx);
        for gone in ["image", "screenshot", "sandbox"] {
            assert!(!rows.iter().any(|r| r == gone), "dm={dm}: no {gone} row: {rows:?}");
        }
        assert!(rows.iter().any(|r| r == "attach") && rows.iter().any(|r| r == "tools"), "dm={dm}: Attach and Tools: {rows:?}");
        // Pages: any chat asks its Pilot for one from the + menu, right under Attach.
        let attach = rows.iter().position(|r| r == "attach").unwrap();
        assert_eq!(rows.get(attach + 1).map(String::as_str), Some("page"), "dm={dm}: Make a page under Attach: {rows:?}");
        cx.update(nova_kit::overlays::close_all);
    }
    // The thread's menu: Tools opens every tool, Commands every slash command the composer knows (not its skills,
    // which have their own row).
    let menu = cx.update(|window, cx: &mut App| open_add_menu(composer.clone(), false, None, Some(rect), window, cx)).expect("menu opens");
    frames(cx);
    let tools = cx.debug_bounds("composer-add-tools").expect("the Tools row").center();
    cx.simulate_click(tools, Modifiers::none());
    frames(cx);
    for t in super::tools::TOOLS {
        assert!(drawn(format!("composer-tools-tool-{}", t.id), cx), "the {} tool is listed", t.name);
        // Owner, Nov 17: a tool shows its painted tile wherever it is added, the + menu's list included.
        assert!(drawn(format!("tile-{}", t.icon), cx), "the {} tool wears its painted tile", t.name);
    }
    let commands = cx.debug_bounds("composer-add-commands").expect("the Commands row").center();
    cx.simulate_click(commands, Modifiers::none());
    frames(cx);
    let slash: Vec<String> = cx.update(|_, cx| super::data::shared(cx).1.iter().filter(|c| c.kind != CommandKind::Skill).map(|c| c.name.to_string()).collect());
    assert!(slash.iter().any(|s| s == "/status"), "the composer's slash list: {slash:?}");
    for s in &slash {
        assert!(drawn(format!("composer-commands-cmd-{}", s.trim_start_matches('/')), cx), "{s} is listed under Commands");
    }
    drop(menu);
}

/// Audit ui-r4 #10 (102c): a + menu Commands row shows its whole line or its name alone, never a description cut
/// mid-word, the same rule as the `/` list.
#[gpui::test]
fn a_commands_row_shows_its_whole_line_or_its_name_alone(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let model = super::data::ChatSource::thread(&super::data::Fixtures, "site-launch");
    let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| ThreadView::new(model, cx))));
    cx.run_until_parked();
    let view = root.read_with(cx, |r, _| r.0.clone());
    let composer = view.read_with(cx, |v, _| v.composer.downgrade());
    let rect = Rect { x: 100., y: 600., w: 28., h: 28. };
    let menu = cx.update(|window, cx: &mut App| open_add_menu(composer.clone(), false, None, Some(rect), window, cx)).expect("menu opens");
    frames(cx);
    let commands = cx.debug_bounds("composer-add-commands").expect("the Commands row").center();
    cx.simulate_click(commands, Modifiers::none());
    frames(cx);
    let slash: Vec<_> = cx.update(|_, cx| super::data::shared(cx).1.iter().filter(|c| c.kind != CommandKind::Skill && !c.description.is_empty()).cloned().collect());
    let (mut whole, mut dropped) = (0, 0);
    for c in &slash {
        let id = format!("composer-commands-cmd-{}", c.name.trim_start_matches('/'));
        let row = cx.debug_bounds(Box::leak(id.clone().into_boxed_str())).unwrap_or_else(|| panic!("{} is listed", c.name));
        let Some(desc) = cx.debug_bounds(Box::leak(format!("{id}-desc").into_boxed_str())) else {
            dropped += 1;
            continue;
        };
        let natural = cx.update(|w, _| nova_kit::typeface::text_width(&c.description, nova_kit::typeface::Role::META, w));
        assert!(f32::from(desc.size.width) + 0.5 >= natural, "{}: \"{}\" is cut to {:?} of {natural}", c.name, c.description, desc.size.width);
        assert!(desc.right() <= row.right(), "{}: its description ends inside the row", c.name);
        whole += 1;
    }
    assert!(whole > 0 && dropped > 0, "some descriptions fit whole, the long ones are dropped: {whole} whole, {dropped} dropped");
    drop(menu);
}

/// Owner, Nov 27 walk: every row of the + menu does something real. Permissions only showed the mode and did nothing
/// on a click, so it is gone; its mode is set in the Pilot's Details and in Settings.
#[gpui::test]
fn every_plus_row_does_something(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let rect = Rect { x: 100., y: 600., w: 28., h: 28. };
    for (id, dm) in [("dm:Lead", true), ("site-launch", false)] {
        let model = super::data::ChatSource::thread(&super::data::Fixtures, id);
        let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| ThreadView::new(model, cx))));
        cx.run_until_parked();
        let view = root.read_with(cx, |r, _| r.0.clone());
        let composer = view.read_with(cx, |v, _| v.composer.downgrade());
        let menu = cx.update(|window, cx: &mut App| open_add_menu(composer.clone(), dm, None, Some(rect), window, cx)).expect("menu opens");
        let dead: Vec<String> = menu.read_with(cx, |m, _| {
            m.entries
                .iter()
                .filter_map(|e| match e {
                    MenuEntry::Item(it) if it.on_select.is_none() && it.submenu.is_none() && it.list.is_none() => Some(it.id.to_string()),
                    _ => None,
                })
                .collect()
        });
        assert!(dead.is_empty(), "{id}: rows that do nothing: {dead:?}");
        let ids: Vec<String> = menu.read_with(cx, |m, _| m.entries.iter().filter_map(|e| match e { MenuEntry::Item(it) => Some(it.id.to_string()), _ => None }).collect());
        assert!(!ids.iter().any(|i| i == "permissions"), "{id}: no Permissions row: {ids:?}");
        cx.update(nova_kit::overlays::close_all);
    }
}

/// Review 13 §4: once a coding thread has started its project is not under the box but in the + menu, as the Project
/// row with the project's name; a thread that is not a coding one has no such row.
#[gpui::test]
fn a_coding_threads_project_is_in_the_plus_menu(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let model = super::data::ChatSource::thread(&super::data::Fixtures, crate::pages::surfaces::SAMPLE_THREAD);
    let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| ThreadView::new(model, cx))));
    cx.run_until_parked();
    let view = root.read_with(cx, |r, _| r.0.clone());
    let composer = view.read_with(cx, |v, _| v.composer.downgrade());
    let rect = Rect { x: 100., y: 600., w: 28., h: 28. };
    for coding in [true, false] {
        view.update(cx, |v, _| {
            v.coding = coding;
            v.origin = Some(crate::pages::surfaces::origin::Origin::sample());
        });
        let menu = cx.update(|window, cx: &mut App| open_add_menu(composer.clone(), false, None, Some(rect), window, cx)).expect("menu opens");
        cx.update(|_, cx| super::view::project_row(&menu, &view, Some(rect), cx));
        let rows = ids(&menu, cx);
        let hint = menu.read_with(cx, |m, _| {
            m.entries.iter().find_map(|e| match e {
                MenuEntry::Item(it) if it.id.as_ref() == "project" => Some(it.hint.clone().map(|h| h.to_string())),
                _ => None,
            })
        });
        if coding {
            assert_eq!(hint, Some(Some("site".to_string())), "the Project row names the project: {rows:?}");
            let page = rows.iter().position(|r| r == "page").unwrap();
            assert_eq!(rows.get(page + 1).map(String::as_str), Some("project"), "after Make a page: {rows:?}");
        } else {
            assert!(hint.is_none(), "not a coding thread: no Project row: {rows:?}");
        }
        cx.update(nova_kit::overlays::close_all);
    }
}

/// Walk 1739 K3 (05.png): Project took the person out of the chat, to the New thread page, before anything was chosen
/// ("it shouldn't take you outside of it"). Its folders open over the box and the chat stays; choosing one then opens
/// the new thread there.
#[gpui::test]
fn project_opens_its_folders_over_the_box_and_stays_in_the_chat(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let went: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
    let log = went.clone();
    cx.update(|cx| cx.set_global(nova_shell::Navigator(std::rc::Rc::new(move |r, _, _| log.borrow_mut().push(format!("{r:?}"))))));
    let model = super::data::ChatSource::thread(&super::data::Fixtures, crate::pages::surfaces::SAMPLE_THREAD);
    let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| ThreadView::new(model, cx))));
    cx.run_until_parked();
    let view = root.read_with(cx, |r, _| r.0.clone());
    view.update(cx, |v, _| {
        v.coding = true;
        v.origin = Some(crate::pages::surfaces::origin::Origin::sample());
    });
    let composer = view.read_with(cx, |v, _| v.composer.downgrade());
    let rect = Rect { x: 100., y: 600., w: 28., h: 28. };
    let menu = cx.update(|window, cx: &mut App| open_add_menu(composer.clone(), false, None, Some(rect), window, cx)).expect("menu opens");
    cx.update(|_, cx| super::view::project_row(&menu, &view, Some(rect), cx));
    let pick = menu
        .read_with(cx, |m, _| {
            m.entries.iter().find_map(|e| match e {
                MenuEntry::Item(it) if it.id.as_ref() == "project" => it.on_select.clone(),
                _ => None,
            })
        })
        .expect("the Project row");
    cx.update(|window, cx| pick(window, cx));
    cx.run_until_parked();
    assert!(went.borrow().is_empty(), "the chat stays: {:?}", went.borrow());
    assert!(cx.update(|_, cx| nova_kit::overlays::is_open("new-folder-menu", cx)), "the folders open over the box");
    let path = std::env::temp_dir().join("k3-no-such-folder").to_string_lossy().into_owned();
    cx.update(|_, cx| super::thread("new", cx).update(cx, |v, cx| v.set_new_folder("site".into(), path, cx)));
    cx.run_until_parked();
    assert!(went.borrow().iter().any(|r| r.contains("NewThread")), "a folder chosen opens the new thread: {:?}", went.borrow());
}
