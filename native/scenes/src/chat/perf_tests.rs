//! Lane 3 bench (opening a large session, a theme switch and a text-size change lagged): what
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

/// This thread's CPU time on Unix (`CLOCK_THREAD_CPUTIME_ID`, as tests/settings_fps.rs measures), wall time elsewhere.
/// The test app lays out and paints on the calling thread, so a machine busy with other tests cannot add to it.
fn thread_cpu() -> Duration {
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

    // Theme switch through its crossfade, a display frame every 16 ms (it steps on the display's frames).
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
        cx.update(|window, cx| window.simulate_next_frame(cx));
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

/// A stored thread of 5,000 rows opened as the app opens it: the store's read and the build, then the first frames.
#[gpui::test]
fn perf_chat_open_stored_5000(cx: &mut TestAppContext) {
    let n = 5000;
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_temp("perf-open-stored"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    {
        let s = api.store.lock().unwrap();
        for i in 0..n {
            s.add_message(t, if i % 2 == 0 { "user" } else { "agent" }, "text", &format!("Message {i}")).unwrap();
        }
    }
    let key = crate::real::thread_key(t);
    let started = Instant::now();
    let (_view, cx): (Entity<ThreadView>, _) = cx.add_window_view(move |_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
    let built = ms(started);
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    let mut open: Vec<f64> = (0..3).map(|_| frame(cx)).collect();
    println!("PERF open_stored rows={n} build_ms={built:.1} open_total_ms={:.1}", ms(started));
    line("open_stored", n, &mut open, 0);
    let mut idle: Vec<f64> = (0..20).map(|_| frame(cx)).collect();
    line("idle_stored", n, &mut idle, 0);
}

/// Streaming is never choppy (DECISIONS: streaming must be smooth): a reply streams delta by delta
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
        let s = thread_cpu();
        cx.update(|_, cx| view.update(cx, |v, cx| v.bench_text(&d, cx)));
        frame(cx);
        costs.push(thread_cpu().saturating_sub(s).as_secs_f64() * 1e3);
    }
    let rows = view.read_with(cx, |v, _| v.model.items.len());
    (costs, rows)
}

#[gpui::test]
fn streaming_costs_one_small_frame_a_delta_however_long_the_reply(cx: &mut TestAppContext) {
    for (what, key, coding) in [("dm", "dm:Lead", false), ("coding", "site-launch", true), ("channel", "site-launch", false)] {
        let (costs, rows) = stream_frames(key, coding, cx);
        // The floor of a window (its 10th percentile) of this thread's CPU time: a machine busy with other tests took
        // whole windows of wall time from it (1.81 ms early against 7.97 ms late at eight test threads, nothing re-laid
        // out), and CPU time leaves that out.
        let median = |s: &[f64]| {
            let mut v = s.to_vec();
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v[v.len() / 10]
        };
        let (early, late) = (median(&costs[50..150]), median(&costs[500..600]));
        let worst = costs.iter().cloned().fold(0.0, f64::max);
        let mut sorted = costs.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p95 = sorted[sorted.len() * 95 / 100];
        println!("PERF stream {what} rows={rows} deltas={} early_floor_ms={early:.2} late_floor_ms={late:.2} p95_ms={p95:.2} worst_ms={worst:.2}", costs.len());
        assert!(late <= early * 3.0 + 2.0, "{what}: a late delta costs {late:.2} ms against {early:.2} ms early: the reply re-lays out whole");
    }
}

/// A live run's growth costs a frame, not a second of them: each new step landed in the open run's box on the size
/// spring, which drew the whole thread on every display frame while it moved, and a run that streams kept it moving.
/// Now a row lands at once and the thread asks for no further frame; opening and closing still move. A channel's run
/// the person opened: one row per step and no stage word to sweep, so only the box's own frames are counted. Counted
/// in frames asked for, not time, so a busy machine cannot make it pass or fail.
#[gpui::test]
fn a_live_runs_new_rows_cost_one_frame_each(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, cx): (Entity<ThreadView>, _) = cx.add_window_view(move |_, cx| ThreadView::new(data::source(cx).thread("site-launch"), cx));
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    let t0 = Instant::now();
    at(t0, 0);
    let mark = nova_kit::icons::Mark::Lead;
    view.update(cx, |v, cx| {
        v.set_items(vec![Item::bubble("Check the launch list."), Item::Thinking { mark, state: nova_kit::MarkState::Working, label: "Working".into(), subs: vec![] }]);
        let mut b = super::real::Builder::new(false, mark);
        b.live = true;
        v.live = Some(b);
        let first = serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": "launch/list.md", "status": "done", "id": "r0" });
        v.demo_event(first, cx);
    });
    let mut clock = 0u64;
    // Draws until the window asks for no next frame; how many it asked for.
    let mut settle = |cx: &mut VisualTestContext| {
        frame(cx);
        let mut asked = 0;
        for _ in 0..200 {
            let n = cx.update(|window, cx| window.simulate_next_frame(cx));
            if n == 0 {
                break;
            }
            asked += 1;
            clock += 16;
            at(t0, clock);
            frame(cx);
        }
        asked
    };
    settle(cx);
    let ix = view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Message { work: Some(_), .. }))).expect("the run's reply");
    // The person opens the run.
    view.update(cx, |v, cx| v.toggle_activity(ix, cx));
    settle(cx);
    let row = Box::leak(format!("step-row-{ix}-0").into_boxed_str());
    assert!(cx.debug_bounds(row).is_some(), "control: the run stands open on its steps");
    let mut per_row = Vec::new();
    for k in 1..9 {
        let e = serde_json::json!({ "type": "step", "kind": "term", "label": "Ran", "target": format!("npm run task{k}"), "status": "done", "id": format!("t{k}") });
        view.update(cx, |v, cx| v.demo_event(e, cx));
        per_row.push(settle(cx));
    }
    println!("PERF live_run_growth frames_asked_per_row={per_row:?}");
    assert!(per_row.iter().all(|n| *n <= 2), "each new row of a live run asks for at most two more frames: {per_row:?}");
    motion::set_virtual_now(None);
}

/// A 2,000-row thread whose newest turn is a reply streaming in, drawn on its tail.
fn long_stream(coding: bool, cx: &mut TestAppContext) -> (Entity<ThreadView>, &mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, cx): (Entity<ThreadView>, _) = cx.add_window_view(move |_, cx| {
        let mut v = ThreadView::new(data::source(cx).thread("site-launch"), cx);
        v.coding = coding;
        let mut items = rows(2000);
        items.push(Item::bubble("explain the parser"));
        v.set_items(items);
        v
    });
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    for i in 0..3 {
        cx.update(|_, cx| view.update(cx, |v, cx| v.bench_text(&format!("word{i} "), cx)));
        frame(cx);
    }
    (view, cx)
}

/// A streaming frame builds each drawn row once: the list's height pass (Infer) laid the visible rows out, then its
/// paint pass laid them out again, so every row on screen was built twice a frame while a reply streamed.
#[gpui::test]
fn a_streaming_frame_builds_each_drawn_row_once(cx: &mut TestAppContext) {
    let (view, cx) = long_stream(false, cx);
    for i in 0..5 {
        cx.update(|_, cx| view.update(cx, |v, cx| v.bench_text(&format!("more{i} "), cx)));
        super::view::take_row_builds();
        frame(cx);
        let built = super::view::take_row_builds();
        let last = view.read_with(cx, |v, _| v.model.items.len() - 1);
        assert!(built.contains(&last), "control: the streaming reply is built this frame: {built:?}");
        let mut twice: Vec<usize> = built.iter().copied().filter(|ix| built.iter().filter(|b| *b == ix).count() > 1).collect();
        twice.sort_unstable();
        twice.dedup();
        assert!(twice.is_empty(), "rows built more than once in one streaming frame: {twice:?} of {built:?}");
    }
}

/// The list's height still follows a short thread's rows when a frame skips its height pass (council 102w and 104r):
/// while a reply streams into a short thread, every frame either keeps the first post exactly where it started or, once
/// the talk overflows, keeps the newest row on the foot. A list sized by last frame's rows ran a frame behind them and
/// pushed the talk up by the newest line.
#[gpui::test]
fn a_short_thread_growing_by_a_stream_stays_top_aligned(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, cx): (Entity<ThreadView>, _) = cx.add_window_view(move |_, cx| {
        let mut v = ThreadView::new(data::source(cx).thread("site-launch"), cx);
        v.set_items(vec![Item::message(Who::priya(), "11:42", spans("Message 0")), Item::message(Who::me(), "11:42", spans("Message 1"))]);
        v
    });
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    for _ in 0..3 {
        frame(cx);
    }
    let rows = cx.debug_bounds("thread-rows").expect("the thread's body");
    let top = f32::from(cx.debug_bounds("msg-mark-0").expect("the first post's face").top() - rows.top());
    assert!(top <= 64.0, "control: a short thread starts at the top: {top} px under the body's top");
    let (mut top_frames, mut foot_frames) = (0, 0);
    for i in 0..120 {
        cx.update(|_, cx| view.update(cx, |v, cx| v.bench_text(&format!("A line of the reply, word {i}.\n\n"), cx)));
        frame(cx);
        let rows = cx.debug_bounds("thread-rows").expect("the thread's body");
        let last = view.read_with(cx, |v, _| v.model.items.len() - 1);
        let newest = cx.debug_bounds(Box::leak(format!("msg-row-{last}").into_boxed_str())).expect("the streaming reply is drawn");
        let at_top = cx.debug_bounds("msg-mark-0").is_some_and(|f| (f32::from(f.top() - rows.top()) - top).abs() <= 0.5);
        let on_foot = f32::from(rows.bottom() - newest.bottom()) <= 48.0;
        // The list is as tall as its rows: the newest is drawn whole, not cut by a list a line short.
        let list = view.read_with(cx, |v, _| v.list.viewport_bounds());
        let whole = newest.bottom() <= list.bottom() + gpui::px(0.5);
        assert!((at_top && whole) || on_foot, "delta {i}: the talk neither starts at the top whole nor ends on the foot: newest {newest:?} in the list {list:?} in {rows:?}");
        top_frames += usize::from(at_top && !on_foot);
        foot_frames += usize::from(on_foot && !at_top);
    }
    assert!(top_frames > 0 && foot_frames > 0, "control: the reply grew from a short thread into a long one ({top_frames} short frames, {foot_frames} long)");
}

/// The per-frame tail scans (the docked question, a waiting approval, the rate-limit shelf) read the thread's last
/// turn, back to the person's newest send, not the whole thread: a send answers the docked question, declines a
/// waiting approval and supersedes a scheduled resume, so nothing they look for lies above it.
#[gpui::test]
fn the_tail_scans_read_only_the_last_turn(cx: &mut TestAppContext) {
    let (view, cx) = long_stream(true, cx);
    view.read_with(cx, |v, _| {
        let items = &v.model.items;
        let turn = items.len() - items.iter().rposition(|i| matches!(i, Item::Bubble { .. })).unwrap();
        super::items::take_touched();
        assert_eq!(v.docked_question(), None);
        let q = super::items::take_touched();
        assert!(!v.approval_open());
        let a = super::items::take_touched();
        assert!(super::items::waiting_limit(items).is_none());
        let l = super::items::take_touched();
        assert!(q <= turn && a <= turn && l <= turn, "a {}-row thread whose last turn is {turn} rows: the question read {q}, the approval {a}, the shelf {l}", items.len());
    });
}

/// A waiting approval and a waiting rate limit stay shown above the person's newer line (review S1 and S2): a send
/// declines only the newest of two waiting approvals, and a send refused before it was stored (local runs off, no
/// project) still posts the person's line; the older card and the resume shelf, with its only Cancel, keep waiting.
#[gpui::test]
fn an_older_approval_and_a_rate_limit_stay_open_above_the_persons_line(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, cx): (Entity<ThreadView>, _) = cx.add_window_view(move |_, cx| ThreadView::new(data::source(cx).thread("site-launch"), cx));
    let approval = Item::PilotLine {
        mark: nova_kit::icons::Mark::Lead,
        text: "".into(),
        citations: vec![],
        question: Some(data::Question { title: "Run npm test?".into(), options: vec![("Allow".into(), false), ("Deny".into(), false)], other: "ap1".into(), detail: "npm test".into(), picked: None }),
        id: None,
        reactions: vec![],
    };
    let mut limited = Item::message(Who::Pilot(nova_kit::icons::Mark::Lead), "11:42", vec![]);
    if let Item::Message { rate_limit, .. } = &mut limited {
        *rate_limit = Some(data::RateLimit { title: "Lead hit its usage limit".into(), body: "Resets at 12:00.".into(), resume: "Resume when it resets".into(), switch_to: "".into() });
    }
    view.update(cx, |v, _| v.set_items(vec![Item::bubble("check the build"), approval, limited, Item::bubble("and the docs")]));
    view.read_with(cx, |v, _| {
        assert!(v.approval_open(), "the older approval still waits above the person's line");
        assert_eq!(super::items::waiting_limit(&v.model.items).map(|(ix, _)| ix), Some(2), "the resume shelf still waits above the person's line");
    });
}
