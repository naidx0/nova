//! Memory (Home's view) writes on the person's data, driven through GPUI's test app against a throwaway back end
//! (`boot_temp`): New note saves through `memory_remember` and its row shows, a body the secret scan flags is
//! refused with its line drawn, the open note's Edit changes its text through `memory_edit`, and its Pin through
//! `memory_pin` survives the page reading the store again. Never the person's own folders, never a real agent CLI.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::sequence_core::memapi;
use nova_data::Api;
use nova_scenes::pages::settings::real;
use nova_scenes::pages::settings::state::{self, Ui};
use nova_scenes::Nova;
use nova_shell::Chrome;
use serde_json::json;
use std::sync::Arc;

fn click(cx: &mut VisualTestContext, sel: &'static str) {
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

/// Frames so the last change is painted before its bounds are read (tests/model_menu_ids.rs).
fn draw(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn boot(cx: &mut TestAppContext, tag: &str) -> Arc<Api> {
    // The back end sends some events from its own runtime's threads: let the test scheduler hear them.
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
        // The notes are the Notes part (walk r6: the page in four parts).
        nova_scenes::pages::memory::show_part(1, cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

/// A note seeded straight into the person's own layer (what New note saves), the uid the row's buttons name.
fn seed(api: &Api, text: &str, topic: &str) -> String {
    memapi::call(
        &api.store.lock().unwrap(),
        "memory_remember",
        &json!({ "by": real::ME, "layer": "person", "text": text, "topic": topic }),
    )
    .unwrap()["uid"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Opens note `uid` over the page: its row, pressed.
fn open_note(cx: &mut VisualTestContext, uid: &str) {
    draw(cx);
    click(cx, format!("memory-row-{uid}").leak());
    draw(cx);
    assert!(cx.debug_bounds("memory-item-card").is_some(), "the note opens");
}

fn notes(cx: &mut VisualTestContext) -> Vec<(String, String)> {
    cx.update(|_, cx| {
        cx.global_mut::<Ui>()
            .memory()
            .map(|m| m.notes.iter().map(|n| (n.uid.clone(), n.text.to_string())).collect())
            .unwrap_or_default()
    })
}

/// A closed sheet fades out over the kit's exit (BRAND 19, revised Nov 21 2026): past it, and drawn again.
fn faded_out(cx: &mut VisualTestContext) {
    nova_kit::motion::set_virtual_now(Some(nova_kit::motion::now() + std::time::Duration::from_millis(400)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    nova_kit::motion::set_virtual_now(None);
}

#[gpui::test]
fn a_new_note_saves_and_its_row_shows(cx: &mut TestAppContext) {
    boot(cx, "memory-note-new");
    let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    cx.run_until_parked();

    click(cx, "memory-new");
    assert!(cx.debug_bounds("memory-note-card").is_some(), "the New note sheet");
    click(cx, "memory-note-topic");
    cx.simulate_input("Style");
    click(cx, "memory-note-text");
    cx.simulate_input("Prefers short answers");
    draw(cx);
    click(cx, "memory-note-save");
    cx.run_until_parked();
    faded_out(cx);

    assert!(cx.debug_bounds("memory-note-card").is_none(), "the sheet closed on save");
    let got = notes(cx);
    assert_eq!(got.len(), 1, "the saved note: {got:?}");
    assert_eq!(got[0].1, "Prefers short answers");
    draw(cx);
    assert!(
        cx.debug_bounds(format!("memory-row-{}", got[0].0).leak()).is_some(),
        "the row is on the page"
    );
}

#[gpui::test]
fn a_secret_in_the_note_is_refused_with_its_line(cx: &mut TestAppContext) {
    boot(cx, "memory-note-secret");
    let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    cx.run_until_parked();

    click(cx, "memory-new");
    click(cx, "memory-note-topic");
    cx.simulate_input("Keys");
    click(cx, "memory-note-text");
    // What memory_scan_secrets flags: an AWS-style access key (AKIA + 16 uppercase).
    cx.simulate_input("the key is AKIAIOSFODNN7EXAMPLE");
    draw(cx);
    assert!(
        cx.debug_bounds("memory-note-secret").is_some(),
        "the one plain line the sheet shows"
    );

    click(cx, "memory-note-save");
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("memory-note-card").is_some(),
        "Save is off while the secret is in"
    );
    assert!(notes(cx).is_empty(), "nothing was saved");
    // Round-3 council: Enter in the note field submits too; it must hold off the same way the button does.
    click(cx, "memory-note-text");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("memory-note-card").is_some(), "Enter does not save a secret either");
    assert!(notes(cx).is_empty(), "nothing was saved by Enter");

    click(cx, "memory-note-cancel");
    faded_out(cx);
    assert!(cx.debug_bounds("memory-note-card").is_none(), "Cancel closes it");
}

#[gpui::test]
fn editing_a_note_changes_its_text(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-note-edit");
    let uid = seed(&api, "Prefers short answers", "Style");
    let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    open_note(cx, &uid);

    click(cx, "memory-item-edit");
    assert!(cx.debug_bounds("memory-note-card").is_some(), "the Edit sheet");
    assert!(
        cx.debug_bounds("memory-note-topic").is_none(),
        "an edit keeps the note's topic and place"
    );
    let all = if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" };
    cx.simulate_keystrokes(all);
    cx.simulate_input("Prefers short replies");
    draw(cx);
    click(cx, "memory-note-save");
    cx.run_until_parked();

    let got = notes(cx);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].1, "Prefers short replies", "the row's text changed");
    assert_eq!(got[0].0, uid, "the same note, edited in place");
}

#[gpui::test]
fn pinning_a_note_marks_it_and_it_survives_a_reload(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-note-pin");
    let uid = seed(&api, "Prefers short answers", "Style");
    let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    open_note(cx, &uid);

    click(cx, "memory-item-pin");
    draw(cx);
    assert!(
        cx.debug_bounds(format!("memory-pinned-{uid}").leak()).is_some(),
        "the pin mark on the row"
    );
    let pinned = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            cx.global_mut::<Ui>().memory_stale();
            cx.global_mut::<Ui>()
                .memory()
                .map(|m| m.notes.iter().any(|n| n.uid == uid && n.pinned))
                .unwrap_or(false)
        })
    };
    assert!(pinned(cx), "pinned in the store read");
    assert!(pinned(cx), "pinned across the page reading the store again");
}
