//! Max, Nov 27 2026 (Pointcast 03, 04, 08): on the live Mac a new chat took no typing (an I-beam, no caret, no
//! letters) after Settings closed over New and + New picked Thread, and a Pilot's DM opened from the Pilot it was made
//! in took several clicks before it did. Typed text reaches a box only through the window's platform input handler,
//! which a box registers as it paints while it has focus. These walks drive Nova the way the app draws: a frame only
//! when something asked for one (never a forced refresh), clicks on what is drawn, keys through the platform handler.

use gpui::{px, size, IntoElement, Modifiers, TestAppContext, VisualTestContext};
use nova_scenes::pages::foundations::{actions, data::Act};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn boot(cx: &mut TestAppContext, route: Route) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(size(px(1400.), px(900.)));
    vcx.update(|w, _| w.activate_window());
    vcx.run_until_parked();
    (nova, vcx)
}

fn go(nova: &gpui::Entity<Nova>, r: Route, vcx: &mut VisualTestContext) {
    let acts = vcx.update(|_, cx| actions(nova.downgrade(), nova.read(cx).chrome));
    vcx.update(|w, cx| (acts.run)(Act::Go(r), w, cx));
    vcx.run_until_parked();
}

fn text(key: &str, vcx: &mut VisualTestContext) -> String {
    vcx.update(|_, cx| {
        let v = nova_scenes::chat::thread(key, cx);
        v.read(cx).composer.read(cx).text(cx)
    })
}

fn click(sel: &'static str, vcx: &mut VisualTestContext) {
    let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(b.center(), Modifiers::none());
    vcx.run_until_parked();
}

/// New is open; Settings opens over it and closes; + New picks Thread (the page New already is), then Channel. Each
/// pick puts the keyboard in the box: letters land with no click, as when New first opened.
#[gpui::test]
fn picking_a_kind_from_new_on_new_puts_the_keyboard_in_the_box(cx: &mut TestAppContext) {
    let (nova, vcx) = boot(cx, Route::Home);
    go(&nova, Route::NewThread, vcx);
    go(&nova, Route::Settings, vcx);
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    vcx.run_until_parked();
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::NewThread, "Settings closed back over New");
    for (pick, typed) in [("sb-new-menu-new-thread", "hi"), ("sb-new-menu-new-channel", "team")] {
        click("nav-slot-0", vcx);
        assert_eq!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx).map(|s| s.to_string())).as_deref(), Some("sb-new-menu"));
        click(pick, vcx);
        // Owner ("maybe a pop-up will be cleaner"): a channel's name is asked in its dialog.
        let asked = (pick == "sb-new-menu-new-channel").then_some("new-channel");
        assert_eq!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx).map(|s| s.to_string())).as_deref(), asked, "the menu closed");
        vcx.update(|_, cx| nova_scenes::chat::thread("new", cx).update(cx, |v, cx| v.composer.update(cx, |c, cx| c.set_text("", cx))));
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        vcx.simulate_input(typed);
        // Contract change (owner: a new channel "should ask you to make a channel name"; then:
        // "maybe a pop-up will be cleaner"): picking Channel puts the keyboard in its name dialog's field; a thread's
        // letters land in the box.
        let landed = match pick {
            "sb-new-menu-new-channel" => vcx.update(|_, cx| {
                let v = nova_scenes::chat::thread("new", cx);
                let field = v.read(cx).new_channel.clone().expect("the channel's name field");
                field.read(cx).text().to_string()
            }),
            _ => text("new", vcx),
        };
        assert_eq!(landed, typed, "{pick}: letters land in the box with no click");
    }
}

/// A Pilot made in the New Pilot card opens its DM under the card; the card closes and the DM's box has the keyboard.
#[gpui::test]
fn a_dm_opened_under_an_overlay_takes_the_keyboard_when_it_closes(cx: &mut TestAppContext) {
    let (nova, vcx) = boot(cx, Route::NewThread);
    vcx.update(|w, cx| {
        let o = nova_kit::overlays::Overlay::sheet("new-pilot-card", 200., 400., |_, _| gpui::div().into_any_element());
        nova_kit::overlays::open(o, w, cx);
    });
    vcx.run_until_parked();
    go(&nova, Route::Dm("Lead".into()), vcx);
    vcx.update(nova_kit::overlays::close);
    vcx.run_until_parked();
    vcx.simulate_input("go");
    assert_eq!(text("dm:Lead", vcx), "go", "the DM takes the keyboard once the card is gone");
    click("composer-dm:Lead-box", vcx);
    vcx.simulate_input("on");
    assert_eq!(text("dm:Lead", vcx), "goon", "one click on the box keeps the keyboard there");
}

const LONG: &str = "Hi. I'm the Orchestrator for this project. I can split work across your Pilots, start coding threads in \
the right folder, and keep one running summary of what each of them is doing so you never have to chase a status.";

/// Pointcast 08, 10, 11 on the real Mac: a long Pilot reply drew as one cut line, then (after the column fix) as a
/// column one letter wide. Each Pilot bubble around words that fill a line stands most of BUBBLE_MAX wide, and stays
/// so after the window narrows and widens again, as drawn frame to frame with no forced refresh.
#[gpui::test]
fn a_long_pilot_reply_fills_its_bubble_on_every_frame(cx: &mut TestAppContext) {
    use nova_scenes::chat::data::{Item, Span, Who};
    use nova_scenes::chat::items::{BUBBLE_MAX, BUBBLE_PAD_X};
    let (_nova, vcx) = boot(cx, Route::Dm("Lead".into()));
    let text = format!("{LONG}\n\n{LONG}\n\n{LONG}");
    for (how, item) in [
        ("a line", Item::line(nova_kit::icons::Mark::Lead, &text)),
        ("a reply", Item::message(Who::Pilot(nova_kit::icons::Mark::Lead), "", vec![Span::Text(text.clone().into())])),
    ] {
        vcx.update(|_, cx| nova_scenes::chat::thread("dm:Lead", cx).update(cx, |v, cx| {
            v.set_items(vec![item.clone()]);
            cx.notify();
        }));
        vcx.run_until_parked();
        for (w, step) in [(1400., "as drawn"), (520., "narrowed"), (1400., "widened again")] {
            vcx.simulate_resize(size(px(w), px(900.)));
            vcx.run_until_parked();
            let b = vcx.debug_bounds("bubble-0").unwrap_or_else(|| panic!("{how}, {step}: bubble-0 is drawn"));
            let row = vcx.debug_bounds("msg-row-0").unwrap_or_else(|| panic!("{how}, {step}: msg-row-0 is drawn"));
            let room = f32::from(row.size.width).min(BUBBLE_MAX);
            assert!(
                f32::from(b.size.width) >= room * 0.8 && f32::from(b.size.width) <= BUBBLE_MAX + 0.5,
                "{how}, {step}: the bubble fills its line, never a sliver: {b:?} in a row {row:?} (pad {BUBBLE_PAD_X})"
            );
        }
    }
}

/// Pointcast 08: a Pilot's DM opened from its row in the sidebar takes the keyboard on that one click; letters land in
/// its box with no second click, and the row the click pressed keeps no focus of its own.
#[gpui::test]
fn a_pilot_dm_opened_from_its_sidebar_row_takes_the_keyboard_at_once(cx: &mut TestAppContext) {
    let (nova, vcx) = boot(cx, Route::Home);
    for (from, typed) in [("Home", "hi"), ("New", "yo")] {
        if from == "New" {
            go(&nova, Route::NewThread, vcx);
        }
        click("dm-name-0", vcx);
        let Route::Dm(name) = vcx.update(|_, cx| nova.read(cx).route.clone()) else { panic!("{from}: the row opens its DM") };
        let key = format!("dm:{name}");
        vcx.update(|_, cx| nova_scenes::chat::thread(&key, cx).update(cx, |v, cx| v.composer.update(cx, |c, cx| c.set_text("", cx))));
        vcx.run_until_parked();
        vcx.simulate_input(typed);
        assert_eq!(text(&key, vcx), typed, "{from}: one click on the row, and letters land in {key}'s box");
        // The app reopens on the last thread with its box focused; the person clicks that thread's row (already
        // selected). The press focuses the row and the route stays: the box must take the keyboard back.
        click("dm-name-0", vcx);
        vcx.simulate_input("!");
        assert_eq!(text(&key, vcx), format!("{typed}!"), "{from}: a click on the open DM's own row keeps letters in its box");
    }
}

/// Pointcast 08 on the person's data (a throwaway back end, never their folders): a thread opened for the first time
/// draws its skeleton, loads right after, and then its box has the keyboard with no click.
#[gpui::test]
fn a_thread_first_opened_on_real_data_takes_the_keyboard_after_its_skeleton(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("live-focus-skeleton");
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let id = api.store.lock().unwrap().create_thread("Launch notes", "claude", None).unwrap();
    let key = format!("t{id}");
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    vcx.simulate_resize(size(px(1400.), px(900.)));
    vcx.update(|w, _| w.activate_window());
    vcx.run_until_parked();
    go(&nova, Route::Channel(key.clone().into()), vcx);
    assert!(vcx.update(|_, cx| nova_scenes::chat::has_thread(&key, cx)), "the thread is read after its skeleton");
    vcx.simulate_input("hi");
    assert_eq!(text(&key, vcx), "hi", "letters land in the box with no click");
}
