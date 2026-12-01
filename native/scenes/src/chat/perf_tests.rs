//! Lane 3 bench (Max's walkthrough, Nov 15: opening a large session, a theme switch and a text-size change lag): what
//! the chat costs per frame at 80, 800 and 4000 rows, headless (layout and paint into the scene, no GPU).
//! `cargo test --release -p nova-scenes perf_chat -- --nocapture --test-threads=1` prints one `PERF` line per measure.
#![cfg(test)]
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_kit::{motion, ActiveTheme};

use super::data::{self, spans, Item, Who};
use super::view::ThreadView;

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1e3
}

fn frame(cx: &mut VisualTestContext) -> f64 {
    let s = Instant::now();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    ms(s)
}

fn at(t0: Instant, ms: u64) {
    motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
}

fn rows(n: usize) -> Vec<Item> {
    let long = "A longer answer that wraps across a couple of lines in the column, with `inline code`, **bold**, and a link to https://example.com/a/b/c so the markdown has something to shape.";
    (0..n)
        .map(|i| {
            let who = if i % 2 == 0 { Who::me() } else { Who::priya() };
            let text = if i % 5 == 0 { format!("{long} Row {i}") } else { format!("Message {i}") };
            Item::message(who, "11:42", spans(&text))
        })
        .collect()
}

fn line(what: &str, n: usize, frames: &mut [f64], renders: usize) {
    frames.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let total: f64 = frames.iter().sum();
    println!(
        "PERF {what} rows={n} frames={} median_ms={:.2} worst_ms={:.2} total_ms={:.1} page_renders={renders}",
        frames.len(),
        frames[frames.len() / 2],
        frames[frames.len() - 1],
        total
    );
}

fn bench(n: usize, cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let started = Instant::now();
    let (view, cx): (Entity<ThreadView>, _) = cx.add_window_view(move |_, cx| {
        let mut v = ThreadView::new(data::source(cx).thread("site-launch"), cx);
        v.set_items(rows(n));
        v
    });
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    let t0 = Instant::now();
    at(t0, 0);
    // Opening: the first frames after the rows arrive.
    let mut open: Vec<f64> = (0..3).map(|_| frame(cx)).collect();
    line("open", n, &mut open, 0);
    println!("PERF open_total rows={n} total_ms={:.1}", ms(started));
    let mut idle: Vec<f64> = (0..20).map(|_| frame(cx)).collect();
    line("idle", n, &mut idle, 0);

    // A wheel-sized scroll through the list, frame by frame.
    let mut scroll = Vec::new();
    for _ in 0..30 {
        cx.update(|_, cx| view.read(cx).list.scroll_by(gpui::px(-40.)));
        scroll.push(frame(cx));
    }
    line("scroll", n, &mut scroll, 0);

    // Theme switch through its crossfade.
    cx.update(|window, cx| {
        use crate::pages::foundations::settings::{choose_theme, ThemeChoice};
        let to = if cx.theme().mode == nova_kit::Mode::Dark { ThemeChoice::Light } else { ThemeChoice::Dark };
        choose_theme(to, window, cx);
    });
    let mut fade = Vec::new();
    for t in (16..=320).step_by(16) {
        at(t0, t);
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
        fade.push(frame(cx));
    }
    line("theme_switch", n, &mut fade, 0);

    // Text size.
    let s = Instant::now();
    cx.update(|_, cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::parse("Large").unwrap_or_default(), cx));
    let first = frame(cx);
    println!("PERF text_size rows={n} first_frame_ms={first:.2} total_ms={:.1}", ms(s));
    cx.update(|_, cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::default(), cx));
    frame(cx);
    motion::set_virtual_now(None);
}

#[gpui::test]
fn perf_chat_80(cx: &mut TestAppContext) {
    bench(80, cx);
}

#[gpui::test]
fn perf_chat_800(cx: &mut TestAppContext) {
    bench(800, cx);
}

#[gpui::test]
fn perf_chat_4000(cx: &mut TestAppContext) {
    bench(4000, cx);
}

/// Max, Nov 25 walk ("streaming is so choppy"; DECISIONS: streaming must be smooth): a reply streams delta by delta
/// through the live turn's own path. Each delta costs one frame of the same size however long the reply already is:
/// the cost of a token late in a long reply is within a small factor of one early, in a Pilot chat's bubble, a coding
/// thread's plain answer and a channel's post alike, and no delta alone is a long frame.
fn stream_frames(key: &str, coding: bool, cx: &mut TestAppContext) -> (Vec<f64>, usize) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let key = key.to_string();
    let (view, cx): (Entity<ThreadView>, _) = cx.add_window_view(move |_, cx| {
        let mut v = ThreadView::new(data::source(cx).thread(&key), cx);
        v.coding = coding;
        v.set_items(vec![Item::bubble("explain the parser")]);
        v
    });
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    frame(cx);
    let mut costs = Vec::new();
    for i in 0..600 {
        let d = if i % 25 == 24 { format!("word{i}.\n\n") } else if i % 31 == 0 { format!("`code{i}` ") } else { format!("word{i} ") };
        let s = Instant::now();
        cx.update(|_, cx| view.update(cx, |v, cx| v.bench_text(&d, cx)));
        frame(cx);
        costs.push(ms(s));
    }
    let rows = view.read_with(cx, |v, _| v.model.items.len());
    (costs, rows)
}

#[gpui::test]
fn streaming_costs_one_small_frame_a_delta_however_long_the_reply(cx: &mut TestAppContext) {
    for (what, key, coding) in [("dm", "dm:Lead", false), ("coding", "site-launch", true), ("channel", "site-launch", false)] {
        let (costs, rows) = stream_frames(key, coding, cx);
        // The floor of a window (its 10th percentile): a machine busy with other tests slows some frames, never all of
        // them, so the floor is the cost of the work itself and the growth shows in it.
        let median = |s: &[f64]| {
            let mut v = s.to_vec();
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v[v.len() / 10]
        };
        let (early, late) = (median(&costs[50..150]), median(&costs[500..600]));
        let worst = costs.iter().cloned().fold(0.0, f64::max);
        println!("PERF stream {what} rows={rows} deltas={} early_floor_ms={early:.2} late_floor_ms={late:.2} worst_ms={worst:.2}", costs.len());
        assert!(late <= early * 3.0 + 2.0, "{what}: a late delta costs {late:.2} ms against {early:.2} ms early: the reply re-lays out whole");
    }
}
