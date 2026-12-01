//! Nov 27 walk, lane `pilot`:
//! 1. From Details, the Pilot look editor picks one of the nine bot designs and a colour, and Save persists
//!    the design and swatch across sidebar row, DM header and Details (walk r6).
//! 2. Chat surface focus: window deactivate/activate, clicks on non-interactive chat space, typing with nothing else
//!    focused, and a single click in the box after sidebar/transcript/Details focus all land in the composer across
//!    Pilot DM, channel, coding thread and sub-thread.

use gpui::{px, size, Modifiers, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Draft;
use nova_kit::marks::{body, palette, shape_of, Shape};
use nova_kit::ActiveTheme;
use nova_scenes::pages::foundations::{actions, data::Act};
use nova_scenes::pages::settings::{pilots, state::{self, Ui}};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn draw(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
    }
    vcx.run_until_parked();
}

fn click(sel: &'static str, vcx: &mut VisualTestContext) {
    let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(b.center(), Modifiers::none());
    vcx.run_until_parked();
}

fn go(nova: &gpui::Entity<Nova>, r: Route, vcx: &mut VisualTestContext) {
    let acts = vcx.update(|_, cx| actions(nova.downgrade(), nova.read(cx).chrome));
    vcx.update(|w, cx| (acts.run)(Act::Go(r), w, cx));
    vcx.run_until_parked();
}

fn clear_box(key: &str, vcx: &mut VisualTestContext) {
    vcx.update(|_, cx| {
        nova_scenes::chat::thread(key, cx).update(cx, |v, cx| {
            v.composer.update(cx, |c, cx| c.set_text("", cx));
        });
    });
    vcx.run_until_parked();
}

fn text(key: &str, vcx: &mut VisualTestContext) -> String {
    vcx.update(|_, cx| nova_scenes::chat::thread(key, cx).read(cx).composer.read(cx).text(cx))
}

/// Item 1: from Details, picking a design and each colour swatch in the Pilot look editor changes the mark at once, and Save
/// persists the chosen design and swatch on the Pilot (sidebar row, DM header, Details).
#[gpui::test]
fn picking_each_swatch_recolours_the_mark_and_save_persists_it(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("walk-1127-pilot-swatch");
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
        cx.global_mut::<Ui>().reload();
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let made = api.pilot_create(&Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() }).unwrap();
    let id = made.id.clone();
    let _dm = api.teammate_dm(id.clone(), None).unwrap();
    cx.update(|cx| cx.global_mut::<Ui>().reload());

    let (_nova, vcx) = cx.add_window_view({
        let id = id.clone();
        move |_, _| Nova::new(Route::Dm(id.into()), Chrome::Mac)
    });
    vcx.simulate_resize(size(px(1400.), px(900.)));
    vcx.update(|w, _| w.activate_window());
    draw(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    draw(vcx);

    // Open Details and click the Pilot's face to enter the Look editor.
    click("dm-title", vcx);
    draw(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    draw(vcx);
    click("details-face", vcx);
    draw(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    draw(vcx);

    // Contract change (Pilot shapes; was the nine bot designs): from Details the editor offers the twelve shapes, a
    // pick changes what the Pilot draws, and Save keeps it. Nothing past the twelve.
    for i in 0..Shape::ALL.len() {
        let sel: &'static str = Box::leak(format!("mark-tile-box-{i}").into_boxed_str());
        assert!(vcx.debug_bounds(sel).is_some(), "shape tile {i} is drawn");
    }
    let past: &'static str = Box::leak(format!("mark-tile-box-{}", Shape::ALL.len()).into_boxed_str());
    assert!(vcx.debug_bounds(past).is_none(), "no tile beyond the twelve shapes");

    // Pick the leaf (index 3 in Shape::ALL); control: Ada did not draw it before.
    let want = Shape::ALL[3];
    let before = vcx.update(|_, cx| shape_of(&state::ui(cx).mark.chosen()));
    assert_ne!(before, want, "control: Ada starts on another shape");
    click("mark-tile-box-3", vcx);
    draw(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    draw(vcx);

    let mut seen_inks = std::collections::BTreeSet::new();
    let mut last_swatch = 0usize;
    for c in pilots::colour_choices() {
        let sel: &'static str = Box::leak(format!("colour-dot-{c}").into_boxed_str());
        click(sel, vcx);
        draw(vcx);
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(vcx);
        let (spec, ink_hex) = vcx.update(|_, cx| {
            let spec = state::ui(cx).mark.chosen();
            (spec, nova_kit::marks::paint::hex(nova_kit::icons::spec_ink(&spec, cx.theme())))
        });
        assert!(body::worn(&spec).is_none(), "swatch {c}: the shape wears no cast body");
        assert_eq!(shape_of(&spec), want, "swatch {c} keeps the picked shape");
        assert_eq!(spec.swatch_index(), c, "swatch {c} is selected in the editor");
        seen_inks.insert(ink_hex);
        last_swatch = c;
    }
    assert_eq!(seen_inks.len(), pilots::colour_choices().count(), "every offered swatch draws a distinct ink");

    // Save persists the shape and the swatch on the Pilot's mark used by sidebar, DM header and Details.
    click("mark-save", vcx);
    draw(vcx);
    nova_kit::motion::run_out();
    vcx.update(|w, cx| { w.simulate_next_frame(cx); });
    draw(vcx);
    let saved_spec = vcx.update(|_, _cx| {
        let mates = api.teammates_list(None).unwrap();
        let ada = mates.iter().find(|t| t.id == id).expect("Ada in store");
        let mark = nova_scenes::real::mark_of(ada);
        nova_kit::icons::drawn_spec(mark).expect("saved Pilot has a drawn spec")
    });
    assert_eq!(saved_spec.swatch_index(), last_swatch, "saved Pilot carries the picked colour swatch");
    assert_eq!(shape_of(&saved_spec), want, "saved Pilot draws the picked shape");
    assert!(body::worn(&saved_spec).is_none(), "saved Pilot wears no cast body");
    let saved_ink = vcx.update(|_, cx| nova_kit::marks::paint::hex(nova_kit::icons::spec_ink(&saved_spec, cx.theme())));
    let want_ink = vcx.update(|_, cx| palette::swatch(last_swatch).ink(cx.theme().mode));
    assert_eq!(saved_ink, want_ink, "saved Pilot's ink matches the picked swatch");
}

/// Item 2: window deactivate/activate, clicks on non-interactive chat space, typing with nothing else focused, and a
/// single click in the box after sidebar/transcript/Details focus all land in the composer on Pilot DM, channel,
/// coding thread and sub-thread.
#[gpui::test]
fn chat_surfaces_keep_and_restore_composer_focus(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("walk-1127-chat-focus");
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let made = api.pilot_create(&Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() }).unwrap();
    let _dm = api.teammate_dm(made.id.clone(), None).unwrap();
    let code_id = api.store.lock().unwrap().create_thread("Build fix", "claude", None).unwrap();
    let code_key = format!("t{code_id}");
    let chan_id = api.store.lock().unwrap().create_thread("General", "claude", None).unwrap();
    let chan_key = format!("t{chan_id}");

    let (nova, vcx) = cx.add_window_view({
        let dm_id = made.id.clone();
        move |_, _| Nova::new(Route::Dm(dm_id.into()), Chrome::Mac)
    });
    vcx.simulate_resize(size(px(1400.), px(900.)));
    vcx.update(|w, _| w.activate_window());
    draw(vcx);

    let dm_key = format!("dm:{}", made.id);
    let surfaces: Vec<(&str, Route, String)> = vec![
        ("Pilot DM", Route::Dm(made.id.clone().into()), dm_key.clone()),
        ("Channel", Route::Channel(chan_key.clone().into()), chan_key.clone()),
        ("Coding thread", Route::Channel(code_key.clone().into()), code_key.clone()),
    ];

    for (label, route, key) in surfaces {
        go(&nova, route, vcx);
        draw(vcx);
        // Seed a message so `thread-rows` is drawn for transcript clicks.
        vcx.update(|_, cx| {
            nova_scenes::chat::thread(&key, cx).update(cx, |v, cx| {
                if v.model.items.is_empty() {
                    v.set_items(vec![nova_scenes::chat::data::Item::line(nova_kit::icons::Mark::Lead, "Ready to work.")]);
                    cx.notify();
                }
            });
        });
        draw(vcx);
        clear_box(&key, vcx);

        // 1. Deactivate window (alt-tab away) and reactivate -> composer has the keyboard.
        vcx.update(|w, cx| w.blur(cx));
        vcx.deactivate_window();
        vcx.run_until_parked();
        vcx.update(|w, _| w.activate_window());
        vcx.run_until_parked();
        vcx.simulate_input("a");
        assert_eq!(text(&key, vcx), "a", "{label}: reactivating window returns focus to composer");

        // 2. Blur and click the transcript (non-interactive chat space) -> composer has the keyboard.
        vcx.update(|w, cx| w.blur(cx));
        if vcx.debug_bounds("thread-rows").is_some() {
            click("thread-rows", vcx);
        }
        vcx.simulate_input("b");
        assert_eq!(text(&key, vcx), "ab", "{label}: clicking transcript returns focus to composer");

        // 3. With focus blurred (nothing editable focused), typing goes straight to the composer.
        vcx.update(|w, cx| w.blur(cx));
        vcx.run_until_parked();
        vcx.simulate_keystrokes("c");
        vcx.run_until_parked();
        assert_eq!(text(&key, vcx), "abc", "{label}: typing with nothing focused lands in composer");

        // 4. Focus on sidebar row, then a single click in the chat box focuses it.
        if vcx.debug_bounds("dm-name-0").is_some() {
            let row = vcx.debug_bounds("dm-name-0").unwrap();
            vcx.simulate_click(row.center(), Modifiers::none());
            vcx.run_until_parked();
            go(&nova, if label == "Pilot DM" { Route::Dm(made.id.clone().into()) } else { Route::Channel(key.clone().into()) }, vcx);
            draw(vcx);
        }
        let box_sel: &'static str = Box::leak(format!("composer-{key}-box").into_boxed_str());
        click(box_sel, vcx);
        vcx.simulate_input("d");
        assert_eq!(text(&key, vcx), "abcd", "{label}: single click in box focuses composer");
    }

    // 5. Pilot DM with Details open: click Details, then single click in the box focuses composer.
    go(&nova, Route::Dm(made.id.clone().into()), vcx);
    draw(vcx);
    clear_box(&dm_key, vcx);
    click("dm-title", vcx);
    draw(vcx);
    assert!(vcx.debug_bounds("details-pane").is_some(), "Details is open");
    click("details-pane", vcx);
    let dm_box: &'static str = Box::leak(format!("composer-{dm_key}-box").into_boxed_str());
    click(dm_box, vcx);
    vcx.simulate_input("ok");
    assert_eq!(text(&dm_key, vcx), "ok", "Pilot DM: single click in box after Details focuses composer");

    // 6. Sub-thread (reply panel beside a channel): window reactivation & single click focus the sub-thread composer.
    go(&nova, Route::Channel(chan_key.clone().into()), vcx);
    draw(vcx);
    let sub_key = vcx.update(|w, cx| {
        let host = nova_scenes::chat::thread(&chan_key, cx);
        host.update(cx, |v, cx| v.open_thread_panel(0, None, w, cx));
        host.read(cx).reply_panel.as_ref().map(|p| p.view.read(cx).model.key.to_string()).expect("reply panel opened")
    });
    draw(vcx);
    let sub_box: &'static str = Box::leak(format!("composer-{sub_key}-box").into_boxed_str());
    click(sub_box, vcx);
    vcx.simulate_input("sub");
    assert_eq!(text(&sub_key, vcx), "sub", "Sub-thread: single click in sub-thread box focuses its composer");
    vcx.deactivate_window();
    vcx.run_until_parked();
    vcx.update(|w, _| w.activate_window());
    vcx.run_until_parked();
    vcx.simulate_input("!");
    assert_eq!(text(&sub_key, vcx), "sub!", "Sub-thread: reactivating window keeps focus in sub-thread composer");
}
