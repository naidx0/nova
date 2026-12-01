//! The away clock. A Pilot's schedule pauses once nobody has looked at the app for the hours set in Settings >
//! Routines (`routines_seen` restarts that clock). "Looked" is a frame drawn while the window is the active one; the
//! back end is told at most once a minute, off the thread that draws.

use gpui::{App, Global, Window};

/// The least time between two marks.
pub const EVERY_MS: i64 = 60_000;

/// When this app last told the back end the person is here.
struct Last(i64);
impl Global for Last {}

/// Whether a mark is owed at `now`, given the last one.
pub fn due(last: Option<i64>, now: i64) -> bool {
    last.is_none_or(|l| now - l >= EVERY_MS)
}

/// Called from the root's draw: marks the person as here when the window is active and a mark is owed.
pub fn looked(window: &Window, cx: &mut App) {
    if !window.is_window_active() {
        return;
    }
    let Some(api) = nova_data::api(cx) else { return };
    let now = nova_data::now_ms();
    if !due(cx.try_global::<Last>().map(|l| l.0), now) {
        return;
    }
    cx.set_global(Last(now));
    drop(nova_data::seq_shell::rt::spawn_blocking(move || {
        let _ = api.routines_seen();
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_owed_at_first_and_then_once_a_minute() {
        assert!(due(None, 5));
        assert!(!due(Some(1_000), 1_000 + EVERY_MS - 1));
        assert!(due(Some(1_000), 1_000 + EVERY_MS));
    }

    /// The running app marks the person as here on a frame of its active window, and not on one drawn in the
    /// background: the away clock in the store starts only from the first.
    #[gpui::test]
    fn a_frame_of_the_active_window_restarts_the_away_clock(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("seen");
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let seen = || api.routines_state()["seen_at"].as_i64();
        assert_eq!(seen(), None, "nothing has looked yet");
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        vcx.deactivate_window();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(150));
        assert_eq!(seen(), None, "a frame in the background is not a look");
        vcx.update(|w, _| w.activate_window());
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        for _ in 0..200 {
            if seen().is_some() {
                break;
            }
            vcx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let at = seen().expect("the active window's frame is a look");
        assert!((nova_data::now_ms() - at).abs() < 60_000);
    }
}
