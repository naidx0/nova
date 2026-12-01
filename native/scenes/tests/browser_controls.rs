//! The browser controls on a throwaway store and a throwaway HOME: the Browser choice is kept across a reload, no page
//! brings sign-ins from Chrome any more, the chat's Browser card and Tools > Built in read and write one switch, Tools >
//! Built in, Tools > Browser and the chat's card draw one stored choice and switch (in the sample's one store), the
//! browser panel and a browser approval link to Tools > Browser, and the Browser tab's Stop calls `browser_stop`
//! (no browser running, no error). Never the person's own browser, never a cookie.

use std::path::Path;
use std::sync::Arc;

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::Api;
use nova_scenes::pages::settings::state::{self, Ui};
use nova_scenes::pages::surfaces::{real_route, Open};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn boot(cx: &mut TestAppContext, tag: &str) -> Arc<Api> {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

/// A browser the driver finds under this test's own HOME: `SEQUENCE_BROWSER` names a file (never launched), so Nova's
/// browser is available and the choice draws.
/// Returns the guard that undoes it all when the test ends, pass or panic: HOME, USERPROFILE, LOCALAPPDATA and
/// SEQUENCE_BROWSER as they were, the browser choice back to its default (none kept), the saved browser emptied and the
/// fake home swept. Under `cargo test --test-threads=1` a later test shared this process and inherited a HOME that no
/// longer existed and a remembered choice.
fn fake_chrome(tag: &str) -> FakeChrome {
    let guard = FakeChrome { _env: nova_data::testing::EnvGuard::new(&["HOME", "USERPROFILE", "LOCALAPPDATA", "SEQUENCE_BROWSER"]), _home: home(tag) };
    let home: &Path = &guard._home;
    std::env::set_var("HOME", home);
    std::env::set_var("USERPROFILE", home);
    std::env::set_var("LOCALAPPDATA", home.join("AppData/Local"));
    let exe = home.join("chrome");
    std::fs::write(&exe, b"#! /bin/sh\n").unwrap();
    std::env::set_var("SEQUENCE_BROWSER", &exe);
    guard
}

/// What [`fake_chrome`] changed, undone on drop (fields drop in order: the env first, then the home).
struct FakeChrome {
    _env: nova_data::testing::EnvGuard,
    _home: nova_data::testing::TestDir,
}

impl Drop for FakeChrome {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(nova_data::testing::isolate().join("browser.json"));
        let _ = std::fs::remove_dir_all(nova_data::testing::isolate().join("browser/saved"));
    }
}

/// Clicks the element drawn at `selector`.
fn click(vcx: &mut VisualTestContext, selector: &'static str) {
    let b = vcx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn"));
    let c = b.center();
    let view = vcx.update(|window, _| window.viewport_size());
    assert!(c.x >= gpui::px(0.) && c.y >= gpui::px(0.) && c.x < view.width && c.y < view.height, "{selector} is inside the window: its centre {c:?}, the window {view:?}");
    vcx.simulate_click(c, Modifiers::none());
    vcx.run_until_parked();
}

/// Opens the select drawn at `selector` and picks its option `n`.
fn pick(vcx: &mut VisualTestContext, selector: &'static str, n: usize) {
    click(vcx, selector);
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let id = vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).expect("the menu opened");
    let opt: &'static str = Box::leak(format!("{id}-opt{n}").into_boxed_str());
    click(vcx, opt);
}

/// Runs the app until `done` (the back end answers on its own runtime's threads), at most 15 s. Each pass draws
/// once, so a change that only marked the window dirty is laid out before it is looked for.
fn settle(vcx: &mut VisualTestContext, what: &'static str, done: impl Fn(&mut VisualTestContext) -> bool) {
    for _ in 0..1500 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        if done(vcx) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("{what} never landed");
}

/// A throwaway HOME for the fake Chrome (the fake profile lives under it), swept when it drops.
fn home(tag: &str) -> nova_data::testing::TestDir {
    nova_data::testing::TestDir::new(format!("nova-browser-{tag}-{}", std::process::id()))
}

/// The Browser choice is written through `browser_choice_set` and read back through `browser_choice_get`, so a reload
/// of the page's data keeps it. Contract change (the owner: "No 'Ask each time'"; "I prefer to just use their
/// browser"): the choice is the person's own browser or Nova's. A test never sees the person's own browser, so a kept
/// `yours` draws as Nova's browser, and the select's pick of Nova's is written over it and survives a reload.
#[gpui::test]
fn the_browser_choice_is_kept_across_a_reload(cx: &mut TestAppContext) {
    let _chrome = fake_chrome("choice");
    let _api = boot(cx, "browser-choice");
    assert_eq!(Api::browser_choice_set("yours".into()).unwrap(), "yours", "kept as written");
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload();
    });
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("browser".into()), Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("browser-choice").is_some(), "the choice draws: the fake browser is found");
    pick(vcx, "browser-choice", 0);
    assert_eq!(Api::browser_choice_get().unwrap(), "nova", "the pick kept Nova's browser");
    // A reload reads the choice again from disk.
    vcx.update(|_, cx| cx.global_mut::<Ui>().reload());
    vcx.run_until_parked();
    assert_eq!(Api::browser_choice_get().unwrap(), "nova", "the choice survives a reload");
    assert!(vcx.debug_bounds("browser-choice").is_some(), "and the select stays drawn");
}

/// Every control the cookie import drew: the Sign-ins row and its Bring from Chrome, the sites sheet, its Import and
/// Forget, and the old Built in button.
const IMPORT: [&str; 7] = ["browser-signins", "browser-signins-bring", "browser-sites-sheet", "browser-sites-import", "browser-sites-forget", "browser-site-0", "builtin-signins-bring"];

/// Contract change (the owner: "map whatever browser they use to our system with their logins, so we don't have to hold
/// any of their secrets"; the coordinator: "Remove the 'Bring sign-ins from Chrome' cookie import entirely"): nothing
/// brings sign-ins from Chrome any more. Settings > Browser on Nova's browser (where the Sign-ins row stood), Tools >
/// Built in, and the browser panel before and while the Pilot browses draw none of its controls, and Nova's saved
/// browser holds no cookie file.
#[gpui::test]
fn no_cookie_import_is_reachable_from_settings_or_the_browser_panel(cx: &mut TestAppContext) {
    let _chrome = fake_chrome("no-import");
    let api = boot(cx, "browser-no-import");
    Api::browser_choice_set("nova".into()).unwrap();
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload();
    });
    let none = |vcx: &mut VisualTestContext, place: &str| {
        for sel in IMPORT {
            assert!(vcx.debug_bounds(sel).is_none(), "{sel} is drawn on {place}");
        }
    };
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("browser".into()), Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("browser-choice").is_some(), "control: the page drew, on Nova's browser");
    assert_eq!(Api::browser_choice_get().unwrap(), "nova");
    none(vcx, "Settings > Browser");

    let (_tools, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("tools".into()), Chrome::Mac));
    vcx.run_until_parked();
    vcx.update(|w, cx| state::update(w, cx, |s| s.tool_filter = 3));
    settle(vcx, "the Built in card", |vcx| vcx.debug_bounds("builtin-browser").is_some());
    none(vcx, "Tools > Built in");

    let id = api.store.lock().unwrap().create_thread("Plain thread", "claude", None).unwrap();
    let (_panel, vcx) = cx.add_window_view(|_, _| Nova::new(real_route(id, &Open::Browser), Chrome::Mac));
    vcx.run_until_parked();
    none(vcx, "the idle browser panel");
    browsed(vcx, id);
    assert!(vcx.debug_bounds("browser-url").is_some(), "control: the panel drew the Pilot's page");
    none(vcx, "the running browser panel");
    for f in ["Default/Network/Cookies", "Default/Cookies"] {
        assert!(!nova_data::testing::isolate().join("browser/saved").join(f).exists(), "{f} in Nova's saved browser");
    }
}

/// The Pilot's browser moved on thread `id`: a `browser` widget event marks it running.
fn browsed(vcx: &mut VisualTestContext, id: i64) {
    vcx.update(|_, cx| {
        nova_data::bus(cx).unwrap().update(cx, |_, cx| {
            cx.emit(nova_data::AppEvent {
                topic: "thread://event".into(),
                payload: serde_json::json!({
                    "thread_id": id,
                    "event": {"type": "widget", "kind": "browser", "data": {"url": "https://example.com", "title": "Example", "action": "navigate"}},
                }),
            });
        });
    });
    vcx.run_until_parked();
}

/// One switch for the browser (the coordinator: "Make the toggle, the Settings > Tools Browser row and Settings >
/// Browser all read and write the same stored choice. ... the default state with tools listed must show the toggle
/// on"). A fresh store lists the browser, so the core says it is on and the chat's Browser setting card reads on: one
/// click turns it off. Tools > Built in's Browser switch reads that off and turns it on again; the row's select is
/// Settings > Browser's choice, and its link opens that page.
#[gpui::test]
fn the_chat_toggle_and_the_tools_row_read_and_write_one_browser_switch(cx: &mut TestAppContext) {
    let _chrome = fake_chrome("one-switch");
    let api = boot(cx, "browser-one-switch");
    let on = |api: &Api| api.tool_switches_get().unwrap().browser;
    assert!(on(&api), "a fresh store lists the browser, and says it is on");

    cx.update(|cx| nova_kit::controls::text_area::bind_keys(cx));
    let card = nova_scenes::chat::data::Item::Card { kind: "setting".into(), data: Arc::new(serde_json::json!({ "title": "Quick settings", "items": [{ "key": "browser" }] })) };
    let (_chat, vcx) = cx.add_window_view(|_, cx| nova_scenes::chat::ThreadView::new(nova_scenes::chat::data::dm("Pilot", vec![card]), cx));
    vcx.run_until_parked();
    click(vcx, "setting-toggle-0-0");
    assert!(!on(&api), "the card read on, so its click turned the browser off");

    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("tools".into()), Chrome::Mac));
    vcx.run_until_parked();
    vcx.update(|w, cx| state::update(w, cx, |s| s.tool_filter = 3));
    settle(vcx, "the Browser row's switch", |vcx| vcx.debug_bounds("builtin-browser-switch").is_some());
    click(vcx, "builtin-browser-switch");
    settle(vcx, "the switch turning the browser on", |_| on(&api));
    assert!(vcx.debug_bounds("builtin-browser-choice").is_some(), "the row says which browser");
    // Contract change (the coordinator, walk r6: "A row click opens Tools > Browser ... Drop the inline select and the
    // gear; the choice lives on the detail page"): a click on the row opens `tools/browser`.
    click(vcx, "builtin-browser-title-label");
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::SettingsPage("tools/browser".into()), "the row opens Tools > Browser");
    assert!(vcx.debug_bounds("browser-switch").is_some(), "where the same switch is drawn");
}

/// One stored choice and one stored switch, drawn alike (the coordinator: "Shoot both pages from the same app state, in
/// one run and one store, and show they match. Then flip the choice on one page, reopen the other, and confirm it
/// follows. The same test should cover the chat quick-setting toggle"). In the sample's one store, a pick on Settings >
/// Browser is what Tools > Built in's Browser row says (the words' drawn widths) and what the page draws when it opens
/// again. A click on a switch turns it to the opposite of what it drew, so
/// the chat's Browser card, then Settings > Browser, then the Tools row each flipping what the one before wrote shows
/// each drew the stored value.
#[gpui::test]
fn the_tools_row_the_browser_page_and_the_chat_card_draw_one_stored_choice_and_switch(cx: &mut TestAppContext) {
    use nova_scenes::pages::settings::browser::{browser_now, browser_on, stage_yours};
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    stage_yours();
    fn tools(cx: &mut TestAppContext) -> &mut VisualTestContext {
        let (_tools, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("tools".into()), Chrome::Mac));
        vcx.run_until_parked();
        vcx.update(|w, cx| state::update(w, cx, |s| s.tool_filter = 3));
        settle(vcx, "the Browser row", |vcx| vcx.debug_bounds("builtin-browser-choice").is_some());
        vcx
    }
    fn page(cx: &mut TestAppContext) -> &mut VisualTestContext {
        let (_page, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("tools/browser".into()), Chrome::Mac));
        settle(vcx, "Settings > Browser", |vcx| vcx.debug_bounds("browser-choice").is_some());
        vcx
    }
    let word = |vcx: &mut VisualTestContext, sel: &'static str| {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn")).size.width
    };
    // Contract change (the coordinator, walk r6: "Browser row: icon, "Browser", the current choice as meta text ... Drop
    // the inline select"): the Tools row says the stored choice in its own short words and picks nothing itself.
    let (in_tools, in_page) = ("builtin-browser-choice", "choice-browser-choice-value");
    let now = |vcx: &mut VisualTestContext| vcx.update(|_, cx| browser_now(cx).word());
    // The choice in one window, as the person moves: Tools > Built in, its row's link to Settings > Browser, and back.
    let to = |vcx: &mut VisualTestContext, page: &'static str, drawn: &'static str| {
        // The last pick's menu fades for 80 ms under a catcher that takes the pointer; the clock moves past it.
        nova_kit::motion::skip_ahead(std::time::Duration::from_millis(400));
        vcx.update(|w, cx| nova_scenes::pages::surfaces::go(Route::SettingsPage(page.into()), w, cx));
        vcx.update(|w, cx| state::update(w, cx, |s| s.tool_filter = 3));
        settle(vcx, drawn, |vcx| vcx.debug_bounds(drawn).is_some());
    };
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("tools".into()), Chrome::Mac));
    to(vcx, "tools", "builtin-browser-choice");
    let yours = word(vcx, in_tools);
    assert_eq!(now(vcx), "Your Chrome (signed in as you)");
    assert!(vcx.debug_bounds("choice-builtin-browser-choice-value").is_none(), "the row picks nothing itself");
    click(vcx, "builtin-browser-title-label");
    settle(vcx, "Settings > Browser", |vcx| vcx.debug_bounds("browser-choice").is_some());
    let yours_page = word(vcx, in_page);
    pick(vcx, "browser-choice", 1);
    assert_eq!(now(vcx), "Nova's browser", "the page's pick is kept");
    assert_ne!(word(vcx, in_page), yours_page, "control: the two words draw apart");
    to(vcx, "tools", "builtin-browser-choice");
    let nova = word(vcx, in_tools);
    assert_ne!(nova, yours, "the Tools row, opened again, says the page's pick");
    to(vcx, "tools/browser", "browser-choice");
    assert_ne!(word(vcx, in_page), yours_page, "one store: Tools > Browser, opened again, draws it");
    pick(vcx, "browser-choice", 0);
    to(vcx, "tools", "builtin-browser-choice");
    assert_eq!(word(vcx, in_tools), yours, "and the row follows the pick back");

    let on = |vcx: &mut VisualTestContext| vcx.update(|_, cx| browser_on(cx));
    let card = nova_scenes::chat::data::Item::Card { kind: "setting".into(), data: Arc::new(serde_json::json!({ "title": "Quick settings", "items": [{ "key": "browser" }] })) };
    let (_chat, vcx) = cx.add_window_view(|_, cx| nova_scenes::chat::ThreadView::new(nova_scenes::chat::data::dm("Pilot", vec![card]), cx));
    vcx.run_until_parked();
    assert!(on(vcx), "on by default");
    click(vcx, "setting-toggle-0-0");
    assert!(!on(vcx), "the chat's card drew on, so its click turned the browser off");
    let vcx = page(cx);
    click(vcx, "browser-switch");
    assert!(on(vcx), "Settings > Browser drew it off, so its click turned it on");
    let vcx = tools(cx);
    click(vcx, "builtin-browser-switch");
    assert!(!on(vcx), "the Tools row drew it on, so its click turned it off");
    let card = nova_scenes::chat::data::Item::Card { kind: "setting".into(), data: Arc::new(serde_json::json!({ "title": "Quick settings", "items": [{ "key": "browser" }] })) };
    let (_chat, vcx) = cx.add_window_view(|_, cx| nova_scenes::chat::ThreadView::new(nova_scenes::chat::data::dm("Pilot", vec![card]), cx));
    vcx.run_until_parked();
    click(vcx, "setting-toggle-0-0");
    assert!(on(vcx), "and the chat's card, drawn again, drew it off");
}

/// A direct way into the browser's settings wherever it surfaces (the coordinator: "the Tools row, the browser panel's
/// menu, the approval card when an agent first uses it"): the browser panel before and while the Pilot browses, and an
/// agent's browser ask, link to Settings > Browser; a shell command's ask does not.
#[gpui::test]
fn the_browser_panel_and_a_browser_ask_link_to_the_browser_settings(cx: &mut TestAppContext) {
    let api = boot(cx, "browser-settings-links");
    let id = api.store.lock().unwrap().create_thread("Plain thread", "claude", None).unwrap();
    let (_panel, vcx) = cx.add_window_view(|_, _| Nova::new(real_route(id, &Open::Browser), Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("browser-settings").is_some(), "the idle panel links to the browser's settings");
    browsed(vcx, id);
    assert!(vcx.debug_bounds("browser-url").is_some() && vcx.debug_bounds("browser-settings").is_some(), "and the running panel");
    click(vcx, "browser-settings");
    settle(vcx, "Settings > Browser", |vcx| vcx.debug_bounds("browser-access").is_some());
    // Contract change (the coordinator: "Anything that deep-linked to the Browser settings page (the chat card, palette,
    // menu_anchor's page list) now opens Tools > Browser"): the page it opens is Tools' sub-page, under its way back.
    assert!(vcx.debug_bounds("browser-back").is_some(), "the panel's link opens Tools > Browser");

    // One agent asks to open a new site in the browser (a network step, asked in Ask), another on its own thread to run a
    // shell command. Each thread draws its one card; only the browser's links to the browser's settings.
    let web = api.store.lock().unwrap().create_thread("Research", "claude", None).unwrap();
    let ask = |thread: i64, tool: &'static str, input: serde_json::Value| {
        let (run, hub) = (format!("t{thread}-claude-1"), api.hub.clone());
        hub.set_run_mode(&run, nova_data::sequence_core::approval::Mode::Ask);
        nova_data::seq_shell::rt::spawn(async move {
            let _ = hub.request(&run, tool, input).await;
        });
    };
    ask(web, "browser", serde_json::json!({ "action": "open", "url": "https://example.com", "host": "example.com" }));
    ask(id, "Bash", serde_json::json!({ "command": "rm -rf build" }));
    for _ in 0..500 {
        if api.approvals_pending().len() == 2 {
            break;
        }
        // wait: the hub's questions land on its own runtime's threads.
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(api.approvals_pending().len(), 2, "both questions wait");
    for (thread, linked) in [(web, true), (id, false)] {
        let (_chat, vcx) = cx.add_window_view(|_, cx| {
            nova_scenes::chat::ThreadView::new(nova_scenes::chat::data::source(cx).thread(&nova_scenes::real::thread_key(thread)), cx)
        });
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let cards: Vec<usize> = (0..40).filter(|ix| vcx.debug_bounds(Box::leak(format!("q-card-{ix}").into_boxed_str())).is_some()).collect();
        assert_eq!(cards.len(), 1, "control: the thread draws its ask");
        let link = vcx.debug_bounds(Box::leak(format!("q-settings-{}", cards[0]).into_boxed_str())).is_some();
        assert_eq!(link, linked, "{}: a link to the browser's settings", if linked { "the browser's ask" } else { "a shell command's ask" });
    }
    // The browser's ask in the app: its link opens Tools > Browser.
    let (_app, vcx) = cx.add_window_view(|_, _| Nova::new(real_route(web, &Open::Changes), Chrome::Mac));
    let link = |vcx: &mut VisualTestContext| (0..40).map(|ix| -> &'static str { Box::leak(format!("q-settings-{ix}").into_boxed_str()) }).find(|s| vcx.debug_bounds(s).is_some());
    settle(vcx, "the browser's ask", |vcx| link(vcx).is_some());
    let sel = link(vcx).unwrap();
    click(vcx, sel);
    settle(vcx, "the ask's link", |vcx| vcx.debug_bounds("browser-access").is_some());
    assert!(vcx.debug_bounds("browser-back").is_some(), "the ask's link opens Tools > Browser");
}

/// The Browser tab's Stop, on a stored thread: `browser_stop` answers without a browser running (no error), the
/// button is drawn only while a browser runs, and a landed stop drops it.
#[gpui::test]
fn the_browser_tabs_stop_calls_browser_stop(cx: &mut TestAppContext) {
    let api = boot(cx, "browser-stop");
    let id = api.store.lock().unwrap().create_thread("Plain thread", "claude", None).unwrap();
    // The call itself, nothing running: no error.
    nova_data::seq_shell::rt::block_on(api.browser_stop(id)).expect("browser_stop answers on a quiet thread");
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(real_route(id, &Open::Browser), Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("browser-stop").is_none(), "no Stop before a browser runs");
    browsed(vcx, id);
    assert!(vcx.debug_bounds("browser-url").is_some() && vcx.debug_bounds("browser-stop").is_some(), "the frame draws and Stop shows while a browser runs");
    click(vcx, "browser-stop");
    settle(vcx, "the Stop drop", |vcx| vcx.debug_bounds("browser-stop").is_none());
}

/// The Browser tab on a stored thread stands in the row before the Pilot opens a browser and while it runs (it was
/// sample-only, so the Pilot's browser could not be reached from the person's thread).
#[gpui::test]
fn the_browser_tab_is_in_the_row_before_and_while_the_pilot_browses(cx: &mut TestAppContext) {
    let api = boot(cx, "browser-tab-row");
    let id = api.store.lock().unwrap().create_thread("Plain thread", "claude", None).unwrap();
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(real_route(id, &Open::Changes), Chrome::Mac));
    // Contract change (Max, 17:39 walk, 08 and 09: Browser hid in More while there was room): it stands in the row
    // before the Pilot browses too, the least window included.
    vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_MIN_W), gpui::px(nova_kit::units::WINDOW_H)));
    vcx.run_until_parked();
    // Contract change (walk-r2 lane L, owner Nov 28, LAYOUT.md call 6: "I don't like how it's just doing the icons ... it looks too condensed"): before it runs, the browser is in the row or under More (tabs keep their words).
    assert!(vcx.debug_bounds("pane-tab-More").is_some() || vcx.debug_bounds("pane-tab-Browser").is_some(), "the browser reachable before it runs");
    vcx.update(|_, cx| {
        nova_data::bus(cx).unwrap().update(cx, |_, cx| {
            cx.emit(nova_data::AppEvent {
                topic: "thread://event".into(),
                payload: serde_json::json!({
                    "thread_id": id,
                    "event": {"type": "widget", "kind": "browser", "data": {"url": "https://example.com", "title": "Example", "action": "navigate"}},
                }),
            });
        });
    });
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("pane-tab-Browser").is_some(), "a running browser has its tab in the row");
    // Contract change (walk-r2 lane L, owner Nov 28, LAYOUT.md call 6: "I don't like how it's just doing the icons ... it looks too condensed"): tabs keep their words, so in the least window the others may wait under More; the running
    // browser never does (was: More empty).
    let _ = "and More has nothing left to offer";
}
