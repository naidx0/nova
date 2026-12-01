//! Memory at scale (owner, Nov 28: "background idle and ram effects are super minimal"): every thread opened kept its
//! whole view (rows, layouts, composer) for the life of the app, so a day of switching between threads only grew. The
//! chat store now keeps the most recently used views; one at rest beyond them is let go and loads again when next
//! opened. A busy view (a turn running, a run followed, a draft about to be kept) is never let go.
#![cfg(test)]
use gpui::{TestAppContext, WeakEntity};

use super::view::ThreadView;

/// How many views at rest the chat store keeps (its `KEPT_VIEWS`).
const KEPT: usize = 8;

fn boot(tag: &str, cx: &mut TestAppContext) -> std::sync::Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_temp(tag), cx);
    });
    cx.executor().allow_parking();
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn threads(api: &nova_data::Api, n: usize) -> Vec<String> {
    let s = api.store.lock().unwrap();
    (0..n)
        .map(|i| {
            let t = s.create_thread(&format!("Thread {i}"), "claude", None).unwrap();
            for m in 0..40 {
                s.add_message(t, if m % 2 == 0 { "user" } else { "agent" }, "text", &format!("message {m} of thread {i}")).unwrap();
            }
            crate::real::thread_key(t)
        })
        .collect()
}

fn alive(weak: &[WeakEntity<ThreadView>]) -> usize {
    weak.iter().filter(|w| w.upgrade().is_some()).count()
}

#[gpui::test]
fn opening_many_threads_keeps_only_the_recent_views_alive(cx: &mut TestAppContext) {
    let api = boot("chat-view-cache", cx);
    let keys = threads(&api, 20);
    let weak: Vec<WeakEntity<ThreadView>> = keys
        .iter()
        .map(|k| {
            let w = cx.update(|cx| super::thread(k, cx).downgrade());
            cx.run_until_parked();
            w
        })
        .collect();
    cx.run_until_parked();
    let kept = alive(&weak);
    assert!(kept <= KEPT, "20 threads opened, {kept} views still alive (kept at most {KEPT})");
    assert!(weak[19].upgrade().is_some(), "the thread opened last stays");
    assert!(weak[0].upgrade().is_none(), "the thread opened first, at rest, is let go");

    // Opened again, a let-go thread loads from the store with its rows.
    let again = cx.update(|cx| super::thread(&keys[0], cx));
    let rows = cx.read(|cx| again.read(cx).model.items.len());
    assert!(rows > 0, "the thread reopened with its messages");
    assert!(cx.update(|cx| super::has_thread(&keys[0], cx)), "and is the view the route draws");
}

#[gpui::test]
fn a_busy_view_is_never_let_go(cx: &mut TestAppContext) {
    let api = boot("chat-view-cache-busy", cx);
    let keys = threads(&api, 20);
    let busy = cx.update(|cx| super::thread(&keys[0], cx));
    cx.update(|cx| busy.update(cx, |v, _| v.following = true));
    let weak_busy = busy.downgrade();
    drop(busy);
    for k in &keys[1..] {
        cx.update(|cx| {
            super::thread(k, cx);
        });
        cx.run_until_parked();
    }
    assert!(weak_busy.upgrade().is_some(), "a view following a run stays however many threads open after it");
    // Control: once at rest it is let go by the next open.
    cx.update(|cx| weak_busy.upgrade().unwrap().update(cx, |v, _| v.following = false));
    let more = threads(&api, 1);
    cx.update(|cx| {
        super::thread(&more[0], cx);
    });
    cx.run_until_parked();
    assert!(weak_busy.upgrade().is_none(), "at rest and least recent, it goes");
}

#[gpui::test]
fn a_view_still_held_elsewhere_is_reused_not_duplicated(cx: &mut TestAppContext) {
    let api = boot("chat-view-cache-held", cx);
    let keys = threads(&api, 20);
    let held = cx.update(|cx| super::thread(&keys[0], cx));
    for k in &keys[1..] {
        cx.update(|cx| {
            super::thread(k, cx);
        });
    }
    cx.run_until_parked();
    let again = cx.update(|cx| super::thread(&keys[0], cx));
    assert_eq!(again.entity_id(), held.entity_id(), "one view per thread while anything still holds it");
}
