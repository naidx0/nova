//! 1242: a thread's unsent text survives a restart (Slack's drafts), sending clears it, and the sidebar row shows a
//! pencil only while a draft is kept. Writes wait for the typing to pause ([`super::view::DRAFT_PAUSE`]).
#![cfg(test)]
use gpui::TestAppContext;
use nova_data::sequence_core::Store;

use super::view::DRAFT_PAUSE;

fn draft_row(api: &nova_data::Api, key: &str) -> Option<bool> {
    crate::real::sidebar(api).sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == key).map(|c| c.draft)
}

#[gpui::test]
fn a_draft_comes_back_after_a_restart_sending_clears_it_and_the_row_pencils_only_meanwhile(cx: &mut TestAppContext) {
    cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-drafts"), cx));
    cx.executor().allow_parking();
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let t = api.store.lock().unwrap().create_thread("Launch", "claude", None).unwrap();
    let key = crate::real::thread_key(t);
    let view = cx.update(|cx| super::thread(&key, cx));
    let composer = cx.read(|cx| view.read(cx).composer.clone());
    assert_eq!(draft_row(&api, &key), Some(false), "no draft, no pencil");

    // Typing: each keystroke's text lands in the composer, none in the store until the typing pauses.
    for text in ["h", "ha", "half", "half a thought"] {
        cx.update(|cx| composer.update(cx, |c, cx| c.set_text(text, cx)));
        cx.executor().advance_clock(super::view::DRAFT_PAUSE / 4);
        cx.run_until_parked();
        assert_eq!(api.draft_get(&key).unwrap(), None, "written on a keystroke ({text:?}): not debounced");
    }
    cx.executor().advance_clock(super::view::DRAFT_PAUSE);
    cx.run_until_parked();
    assert_eq!(api.draft_get(&key).unwrap().as_deref(), Some("half a thought"));
    assert_eq!(draft_row(&api, &key), Some(true), "the row pencils while the draft is kept");

    // A restart: the views go and a fresh store opens over the same data folder.
    let db = api.store.lock().unwrap().db_path().unwrap();
    *api.store.lock().unwrap() = Store::open(&db).unwrap();
    cx.update(|cx| cx.set_global(super::ChatStore::default()));
    let view = cx.update(|cx| super::thread(&key, cx));
    let composer = cx.read(|cx| view.read(cx).composer.clone());
    assert_eq!(cx.read(|cx| composer.read(cx).text(cx)), "half a thought", "the draft is back in its thread's composer");

    // Sending clears the kept draft at once, and the pencil goes.
    cx.update(|cx| composer.update(cx, |c, cx| c.send(cx)));
    assert_eq!(api.draft_get(&key).unwrap(), None, "the sent text stays kept as a draft");
    cx.executor().advance_clock(super::view::DRAFT_PAUSE * 2);
    cx.run_until_parked();
    assert_eq!(api.draft_get(&key).unwrap(), None);
    assert_eq!(draft_row(&api, &key), Some(false), "no draft, no pencil");
}

// The reviewer's cases for PR 1248 (~/dev/lanes/review-tests/rev1248), kept as written.

fn boot(tag: &str, cx: &mut TestAppContext) -> std::sync::Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_temp(tag), cx);
    });
    cx.executor().allow_parking();
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn type_in(key: &str, text: &str, cx: &mut TestAppContext) {
    let view = cx.update(|cx| super::thread(key, cx));
    let composer = cx.read(|cx| view.read(cx).composer.clone());
    cx.update(|cx| composer.update(cx, |c, cx| c.set_text(text, cx)));
}

fn composer_text(key: &str, cx: &mut TestAppContext) -> String {
    let view = cx.update(|cx| super::thread(key, cx));
    let composer = cx.read(|cx| view.read(cx).composer.clone());
    cx.read(|cx| composer.read(cx).text(cx))
}

/// Lens 1a: text typed less than DRAFT_PAUSE before the app quits is still kept (the quit hook writes it).
#[gpui::test]
fn r1_quit_before_the_pause_keeps_the_draft(cx: &mut TestAppContext) {
    let api = boot("rev1248-quit", cx);
    let t = api.store.lock().unwrap().create_thread("Launch", "claude", None).unwrap();
    let key = crate::real::thread_key(t);
    type_in(&key, "typed just before quit", cx);
    cx.executor().advance_clock(DRAFT_PAUSE / 4);
    cx.run_until_parked();
    assert_eq!(api.draft_get(&key).unwrap(), None, "precondition: the pause has not passed");
    cx.update(|cx| cx.shutdown());
    assert_eq!(api.draft_get(&key).unwrap().as_deref(), Some("typed just before quit"));
}

/// Lens 1d: a send that fails (no provider) puts the text back in the composer; the draft must come back too, and a
/// restart after the pause must still find it.
#[gpui::test]
fn r3_a_send_with_no_provider_keeps_the_draft(cx: &mut TestAppContext) {
    let api = boot("rev1248-noprov", cx);
    cx.update(|cx| crate::pages::settings::clis::set(cx, vec![]));
    let t = api.store.lock().unwrap().create_thread("Launch", "claude", None).unwrap();
    let key = crate::real::thread_key(t);
    type_in(&key, "do not lose me", cx);
    cx.executor().advance_clock(DRAFT_PAUSE * 2);
    cx.run_until_parked();
    assert_eq!(api.draft_get(&key).unwrap().as_deref(), Some("do not lose me"));
    let view = cx.update(|cx| super::thread(&key, cx));
    let composer = cx.read(|cx| view.read(cx).composer.clone());
    cx.update(|cx| composer.update(cx, |c, cx| c.send(cx)));
    cx.run_until_parked();
    assert_eq!(composer_text(&key, cx), "do not lose me", "the failed send puts the text back");
    let msgs = api.thread_messages(t, None, None).unwrap();
    assert!(!msgs.iter().any(|m| m.body.contains("do not lose me")), "precondition: nothing was stored: {msgs:?}");
    // The window right after the failed send, before the pause: what a crash here would leave.
    let at_once = api.draft_get(&key).unwrap();
    cx.executor().advance_clock(DRAFT_PAUSE * 2);
    cx.run_until_parked();
    assert_eq!(api.draft_get(&key).unwrap().as_deref(), Some("do not lose me"), "after the pause the draft is back");
    assert_eq!(draft_row(&api, &key), Some(true));
    assert_eq!(at_once.as_deref(), Some("do not lose me"), "crash window: the failed send removed the kept draft at once");
}

/// Lens 2c: a deleted thread leaves no draft behind. SQLite reuses the highest rowid, so the next thread gets the
/// deleted one's id and with it its key `t<id>`: it must not inherit the deleted thread's text or pencil.
#[gpui::test]
fn r5_a_deleted_thread_leaves_no_draft_for_the_next_thread_with_its_id(cx: &mut TestAppContext) {
    let api = boot("rev1248-delete", cx);
    let old = api.create_thread("Secret".into(), "claude".into(), None, None, None).unwrap();
    let key = crate::real::thread_key(old);
    type_in(&key, "the plan for the deleted thread", cx);
    cx.executor().advance_clock(DRAFT_PAUSE * 2);
    cx.run_until_parked();
    assert_eq!(api.draft_get(&key).unwrap().as_deref(), Some("the plan for the deleted thread"));
    assert!(api.thread_delete(old).unwrap());
    let new = api.create_thread("Unrelated".into(), "claude".into(), None, None, None).unwrap();
    assert_eq!(new, old, "precondition: SQLite gave the new thread the deleted one's id");
    assert_eq!(draft_row(&api, &crate::real::thread_key(new)), Some(false), "a brand-new thread shows a pencil");
    assert_eq!(api.draft_get(&crate::real::thread_key(new)).unwrap(), None, "the deleted thread's text is the new thread's draft");
}

#[gpui::test]
fn draft_event_flips_sidebar_row_in_place_without_full_rebuild(cx: &mut TestAppContext) {
    let api = boot("draft-in-place", cx);
    let t = api.create_thread("Quick note".into(), "claude".into(), None, None, None).unwrap();
    let key = crate::real::thread_key(t);
    let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel(key.clone().into()), nova_shell::Chrome::Mac));
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let rev_before = cx.read(|cx| nova.read(cx).sidebar_rev);
    let has_draft = |cx: &mut gpui::VisualTestContext| {
        cx.read(|cx| {
            nova.read(cx)
                .model
                .sections
                .iter()
                .flat_map(|s| &s.channels)
                .find(|c| c.key.as_ref() == key)
                .map(|c| c.draft)
        })
    };
    assert_eq!(has_draft(cx), Some(false));
    api.draft_set(&key, "hello world").unwrap();
    cx.run_until_parked();
    assert_eq!(has_draft(cx), Some(true), "thread://draft updates the channel draft flag");
    assert_eq!(cx.read(|cx| nova.read(cx).sidebar_rev), rev_before, "draft toggle skips full 209-thread sidebar rebuild");
    api.draft_set(&key, "").unwrap();
    cx.run_until_parked();
    assert_eq!(has_draft(cx), Some(false), "clearing draft clears the pencil flag");
    assert_eq!(cx.read(|cx| nova.read(cx).sidebar_rev), rev_before, "clearing draft skips full sidebar rebuild");
}
