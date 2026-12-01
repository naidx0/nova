//! Settings frame times (Max's review 12: "Settings feels low FPS moving through it"). Headless layout + paint per
//! frame, no GPU, over every top-level settings page the registry draws. Every build holds the page to its builds per
//! switch (a count, which does not flake); a release build also holds it to its frame times. The `FPS` lines are the
//! report: `cargo test -p nova-scenes --test integration settings_fps --release -- --nocapture --test-threads=1`.

use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_scenes::{page_renders, Nova, SCENES};
use nova_shell::{Chrome, Route};

/// A switch builds the page as it starts (uncached, then once into the column's cache) and once more where the rail's
/// selection lands; the fade's frames redraw only its veil (it built on every one, 14 to 15 times, before Nov 24).
const BUILDS_PER_SWITCH: usize = 3;
/// Release: the slowest page's redraw after a switch, and the slowest page's median scroll frame (ms, headless).
const FIRST_MS: f64 = 4.0;
/// Release: the slowest page's first frame, the one that builds it (ms, headless): one refresh at 120 Hz. The test app
/// draws a dirty window inside the update that dirtied it (gpui app.rs, test mode), so the switch's own update holds
/// that frame; the redraw above came after it and never saw a first-frame cost (Nov 28, the motion lane's real-window
/// bench: Appearance 35 to 64 ms while this test passed).
const BUILD_MS: f64 = 8.3;
const SCROLL_MS: f64 = 2.0;

/// Thread CPU time on Unix (`CLOCK_THREAD_CPUTIME_ID`), wall time elsewhere. Headless `window.draw` runs on the
/// calling thread, so CPU time excludes OS preemption when the machine is under load (15-20 on 10 cores).
pub(crate) fn thread_cpu() -> Duration {
    #[cfg(unix)]
    {
        let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `ts` is a valid out pointer on this stack.
        let rc = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
        assert_eq!(rc, 0, "clock_gettime(CLOCK_THREAD_CPUTIME_ID)");
        Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
    }
    #[cfg(not(unix))]
    {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        START.get_or_init(Instant::now).elapsed()
    }
}

fn frame(cx: &mut VisualTestContext) -> f64 {
    let s = thread_cpu();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    thread_cpu().saturating_sub(s).as_secs_f64() * 1e3
}

fn step(cx: &mut VisualTestContext, t0: Instant, ms: &mut u64) -> f64 {
    *ms += 16;
    nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(*ms)));
    cx.executor().advance_clock(Duration::from_millis(16));
    cx.run_until_parked();
    frame(cx)
}

/// The settings pages a person moves through: every top-level settings route the registry draws.
fn settings_routes() -> Vec<(String, Route)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = vec![("settings".to_string(), Route::Settings)];
    for s in SCENES {
        if let Route::SettingsPage(slug) = (s.route)() {
            if !slug.contains(['/', ':']) && seen.insert(slug.clone()) {
                out.push((slug.to_string(), Route::SettingsPage(slug)));
            }
        }
    }
    out
}

fn window(cx: &mut TestAppContext) -> (Entity<Nova>, &mut VisualTestContext) {
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Settings, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
    vcx.run_until_parked();
    (nova, vcx)
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

#[test]
fn the_settings_pages_are_derived() {
    let routes = settings_routes();
    assert!(routes.len() >= 20, "the registry draws the settings pages: {}", routes.len());
    assert!(routes.iter().any(|(s, _)| s == "providers") && routes.iter().any(|(s, _)| s == "account"));
}

#[cfg(unix)]
#[test]
fn thread_cpu_excludes_sleeping_wall_time() {
    let c0 = thread_cpu();
    let w0 = Instant::now();
    std::thread::sleep(Duration::from_millis(40));
    let wall = w0.elapsed();
    let cpu = thread_cpu().saturating_sub(c0);
    assert!(wall >= Duration::from_millis(35), "sleep advanced wall clock: {wall:?}");
    assert!(cpu < Duration::from_millis(15), "sleep should not burn thread CPU time (got {cpu:?} over {wall:?} wall)");
}

#[gpui::test]
fn every_settings_page_switch_and_scroll_stays_in_budget(cx: &mut TestAppContext) {
    let release = !cfg!(debug_assertions);
    let (nova, vcx) = window(cx);
    let t0 = Instant::now();
    let mut ms = 0;
    nova_kit::motion::set_virtual_now(Some(t0));
    for _ in 0..3 {
        frame(vcx);
    }
    let (mut over_builds, mut firsts, mut scrolls, mut builds_ms) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (slug, r) in settings_routes() {
        let n = nova.clone();
        let b0 = page_renders();
        let c0 = thread_cpu();
        vcx.update(|w, cx| n.update(cx, |n, cx| n.go_to(r, w, cx)));
        let built = thread_cpu().saturating_sub(c0).as_secs_f64() * 1e3;
        vcx.run_until_parked();
        let first = frame(vcx);
        // The fade (160 ms) and the rail's glide (180 ms), with frames to spare.
        let rest: Vec<f64> = (0..20).map(|_| step(vcx, t0, &mut ms)).collect();
        let builds = page_renders() - b0;
        println!("FPS switch {slug} build_ms={built:.2} first_ms={first:.2} settle_worst_ms={:.2} idle_median_ms={:.2} builds={builds}", rest.iter().cloned().fold(0., f64::max), median(rest.clone()));
        if builds > BUILDS_PER_SWITCH {
            over_builds.push(format!("{slug}: {builds}"));
        }
        firsts.push((first, slug.clone()));
        builds_ms.push((built, slug.clone()));
        if !release {
            continue;
        }
        // Twelve wheel steps over the page's middle.
        let scroll: Vec<f64> = (0..12)
            .map(|_| {
                vcx.simulate_event(gpui::ScrollWheelEvent {
                    position: gpui::point(gpui::px(900.), gpui::px(450.)),
                    delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-60.))),
                    ..Default::default()
                });
                step(vcx, t0, &mut ms)
            })
            .collect();
        let m = median(scroll.clone());
        println!("FPS scroll {slug} median_ms={m:.2} worst_ms={:.2}", scroll.iter().cloned().fold(0., f64::max));
        scrolls.push((m, slug));
    }
    nova_kit::motion::set_virtual_now(None);
    assert!(over_builds.is_empty(), "a switch built the page more than {BUILDS_PER_SWITCH} times: {over_builds:?}");
    if release {
        let worst = |v: &[(f64, String)]| v.iter().cloned().fold((0., String::new()), |a, b| if b.0 > a.0 { b } else { a });
        let (first, scroll, built) = (worst(&firsts), worst(&scrolls), worst(&builds_ms));
        println!("FPS worst_build {} {:.2} worst_switch {} {:.2} worst_scroll_median {} {:.2}", built.1, built.0, first.1, first.0, scroll.1, scroll.0);
        assert!(built.0 < BUILD_MS, "{}'s first frame, the one that builds it, took {:.2} ms (budget {BUILD_MS})", built.1, built.0);
        assert!(first.0 < FIRST_MS, "{}'s first frame after a switch took {:.2} ms (budget {FIRST_MS})", first.1, first.0);
        assert!(scroll.0 < SCROLL_MS, "{}'s median scroll frame took {:.2} ms (budget {SCROLL_MS})", scroll.1, scroll.0);
    }
}
