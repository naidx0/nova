//! Motion on the person's data, against a throwaway back end (`boot_temp`; never the person's folders): a thread opened
//! for the first time draws its skeleton in the click's own frame, is read from the store right after, then fades in.

use gpui::TestAppContext;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

#[gpui::test]
fn a_thread_opens_on_its_skeleton_then_its_messages(cx: &mut TestAppContext) {
    // The back end sends some events from its own runtime's threads: let the test scheduler hear them.
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("motion-skeleton");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let id = api.store.lock().unwrap().create_thread("Launch notes", "claude", None).unwrap();
    let key = format!("t{id}");
    let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Win));
    cx.run_until_parked();
    let route = Route::Channel(key.clone().into());
    cx.update(|_, cx| {
        nova.update(cx, |n, cx| {
            n.route = route;
            cx.notify();
        })
    });
    assert!(cx.debug_bounds("thread-skeleton").is_some(), "the click's own frame draws the thread's skeleton");
    assert!(!cx.update(|_, cx| nova_scenes::chat::has_thread(&key, cx)), "before the store is read");
    cx.run_until_parked();
    assert!(cx.update(|_, cx| nova_scenes::chat::has_thread(&key, cx)), "the thread is read right after");
    // It fades in over the skeleton (140 ms), then the skeleton is gone.
    std::thread::sleep(std::time::Duration::from_millis(200));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-skeleton").is_none(), "and draws in the skeleton's place");
}
