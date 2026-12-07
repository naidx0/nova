//! The UI bench: what a theme switch, a text-size change and a compact-sidebar toggle
//! cost per frame, headless (layout + paint into the scene, no GPU). Prints one `PERF` line per measure; run with
//! `cargo test -p nova-scenes --test integration perf_ui --release -- --nocapture --test-threads=1`.

use std::time::{Duration, Instant};

use nova_kit::ActiveTheme;
use gpui::{TestAppContext, VisualTestContext};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn at(t0: Instant, ms: u64) {
    nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
}

/// Draws one frame; returns its thread CPU time in ms (wall time off Unix).
fn frame(cx: &mut VisualTestContext) -> f64 {
    let s = super::settings_fps::thread_cpu();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    super::settings_fps::thread_cpu().saturating_sub(s).as_secs_f64() * 1e3
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn report(what: &str, route: &str, frames: &mut [f64], renders: usize) {
    let worst = frames.iter().cloned().fold(0.0, f64::max);
    let total: f64 = frames.iter().sum();
    let n = frames.len();
    println!(
        "PERF {what} route={route} frames={n} median_ms={:.2} worst_ms={:.2} total_ms={:.1} page_renders={renders}",
        median(frames),
        worst,
        total
    );
}

fn run(route_name: &'static str, route: fn() -> Route, cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(route(), Chrome::Mac));
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    cx.run_until_parked();
    let t0 = Instant::now();
    at(t0, 0);
    for _ in 0..3 {
        frame(cx);
    }
    // Idle frame: the floor.
    let mut idle: Vec<f64> = (0..20).map(|_| frame(cx)).collect();
    report("idle", route_name, &mut idle, 0);

    // Theme switch: Light -> Dark through the 260 ms crossfade, a display frame every 16 ms (it steps on the display's
    // frames, not a timer).
    let r0 = nova_scenes::page_renders();
    cx.update(|window, cx| {
        use nova_scenes::pages::foundations::settings::{choose_theme, ThemeChoice};
        let to = if cx.theme().mode == nova_kit::Mode::Dark { ThemeChoice::Light } else { ThemeChoice::Dark };
        println!("  mode before={:?} choosing {:?}", cx.theme().mode, to);
        choose_theme(to, window, cx);
        println!("  mode after={:?} bg={:?}", cx.theme().mode, cx.theme().bg);
    });
    let mut fade = Vec::new();
    for ms in (0..=320).step_by(16) {
        at(t0, ms);
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        fade.push(frame(cx));
        if std::env::var("PERF_TRACE").is_ok() { let bg = cx.update(|_, cx| { use nova_kit::ActiveTheme; format!("{:?}", cx.theme().bg) }); println!("  t={ms} bg={bg} renders={}", nova_scenes::page_renders()); }
    }
    let drawn = nova_scenes::page_renders() - r0;
    assert!(drawn >= 10, "the crossfade redraws the page on its frames: {drawn}");
    report("theme_switch", route_name, &mut fade, drawn);

    // Text size Medium -> Large.
    let r0 = nova_scenes::page_renders();
    let s = Instant::now();
    cx.update(|_, cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::parse("Large").unwrap_or_default(), cx));
    let mut one = vec![frame(cx)];
    let _ = s;
    report("text_size", route_name, &mut one, nova_scenes::page_renders() - r0);
    cx.update(|_, cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::default(), cx));
    frame(cx);
    nova_kit::motion::set_virtual_now(None);
}

#[gpui::test]
fn perf_home(cx: &mut TestAppContext) {
    run("home", || Route::Home, cx);
}

#[gpui::test]
fn perf_settings(cx: &mut TestAppContext) {
    run("settings", || Route::Settings, cx);
}
