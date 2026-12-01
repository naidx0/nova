//! #429: the bespoke row hovers the round-3 audit found still snap off instantly now use the
//! shared listeners — a true row's wash is full the frame the pointer arrives and fades out over
//! `HOVER` (the kit's `hover.rs` test covers the listener itself; these cover the call sites:
//! settings shortcut rows, the Factory review list and the Providers add menu). The DM Pilot
//! settings panel's rows went with the panel (Max's walkthrough, Nov 21 2026: no second
//! panel repeating Model and Autonomy over Details).

use std::time::{Duration, Instant};

use gpui::{point, px, Entity, Modifiers, TestAppContext, VisualTestContext};
use nova_kit::motion;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn frames(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, cx| window.simulate_next_frame(cx))
}

/// Opens `route` with the clock frozen in the past (every transition is born already at rest),
/// then walks the virtual clock forward until the page asks for no more frames. Returns the
/// window and the monotonic virtual clock the checks continue from: tween progress is read off
/// `motion::now()`, so the clock must never run backwards between checks or a rested fade would
/// look active again.
fn open(cx: &mut TestAppContext, route: Route) -> (Entity<Nova>, &mut VisualTestContext, Instant) {
    cx.update(nova_kit::theme::init);
    motion::set_virtual_now(Some(Instant::now() - Duration::from_secs(60)));
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    let mut t = Instant::now();
    settle(cx, &mut t);
    (nova, cx, t)
}

/// Advances the frozen clock and the executor half a second at a time until a draw leaves no
/// frame pending; leaves the virtual clock at `t`.
fn settle(cx: &mut VisualTestContext, t: &mut Instant) {
    motion::set_virtual_now(Some(*t));
    for _ in 0..40 {
        *t += Duration::from_millis(50);
        motion::set_virtual_now(Some(*t));
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        draw(cx);
        if frames(cx) == 0 {
            return;
        }
    }
    panic!("the page never came to rest");
}

/// Parks the pointer on neutral ground and walks the clock until the leave-fade that move
/// started has rested, so the next check's arrival assert sees a quiet page.
fn park(cx: &mut VisualTestContext, clk: &mut Instant) {
    cx.simulate_mouse_move(point(px(4.), px(4.)), None, Modifiers::none());
    cx.run_until_parked();
    motion::set_virtual_now(Some(*clk));
    for _ in 0..8 {
        draw(cx);
        if frames(cx) == 0 {
            return;
        }
        *clk += Duration::from_millis(50);
        motion::set_virtual_now(Some(*clk));
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
    }
    panic!("the pointer never came to rest");
}

/// `sel` under the pointer, then off it: a row's wash is full on arrival (no frames asked), the
/// leave fades out over `HOVER` (frames asked until it rests); a chip fades both ways. `clk` is
/// the shared virtual now: it only moves forward, and lands just past the fade it watched.
fn check(cx: &mut VisualTestContext, clk: &mut Instant, sel: &'static str, instant_in: bool) {
    park(cx, clk);
    motion::set_virtual_now(Some(*clk));
    let t0 = *clk;
    let at = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    cx.simulate_mouse_move(at.center(), None, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    if instant_in {
        assert_eq!(frames(cx), 0, "{sel}: a row's wash is full the frame the pointer arrives");
    }
    cx.simulate_mouse_move(point(px(4.), px(4.)), None, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert!(frames(cx) > 0, "{sel}: leaving fades out over HOVER instead of snapping off");
    motion::set_virtual_now(Some(t0 + Duration::from_millis(75)));
    draw(cx);
    assert!(frames(cx) > 0, "{sel}: still fading halfway out");
    motion::set_virtual_now(Some(t0 + Duration::from_millis(200)));
    for _ in 0..8 {
        cx.run_until_parked();
        draw(cx);
        if frames(cx) == 0 {
            *clk = t0 + Duration::from_millis(200);
            return;
        }
    }
    panic!("{sel}: the fade out never rested");
}

fn click(cx: &mut VisualTestContext, clk: &mut Instant, sel: &'static str) {
    let at = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn")).center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    settle(cx, clk);
}

#[gpui::test]
fn shortcut_rows_fade_out_on_hover_leave(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::SettingsPage("shortcuts".into()));
    check(cx, &mut clk, "shortcut-0", true);
}

#[gpui::test]
fn the_factory_review_rows_and_trigger_fade_out(cx: &mut TestAppContext) {
    use nova_scenes::pages::factory::{self, data::Status, Preset};
    let (_nova, cx, mut clk) = open(cx, factory::scene(Preset::Board));
    cx.update(|w, cx| {
        factory::update(w, cx, |s| {
            let base = s.tickets[0].clone();
            for k in 0..3 {
                let mut t = base.clone();
                t.id = 900 + k;
                t.status = Status::NeedsPerson;
                t.board = None;
                s.tickets.push(t);
            }
        })
    });
    cx.run_until_parked();
    settle(cx, &mut clk);
    check(cx, &mut clk, "factory-waiting-all", false);
    click(cx, &mut clk, "factory-waiting-all");
    check(cx, &mut clk, "factory-review-row-0", true);
}

#[gpui::test]
fn the_add_provider_menu_rows_fade_out(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::SettingsPage("providers/add-menu".into()));
    check(cx, &mut clk, "add-preset-Ollama", true);
}

/// The sidebar's Pilot rows had no hover at all; each fades in and out like any row.
#[gpui::test]
fn the_sidebar_pilot_rows_fade_on_hover(cx: &mut TestAppContext) {
    let (_nova, cx, mut clk) = open(cx, Route::Home);
    for sel in ["sb-dm-0", "sb-dm-1", "sb-dm-2"] {
        check(cx, &mut clk, sel, true);
    }
}
