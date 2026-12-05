//! What one chat frame spends outside layout and paint: each read `render` makes before it draws, timed alone on a real
//! store's thread of a few hundred rows, beside the whole frame, and again while a live run's writer holds the store.
//! `cargo nextest run --manifest-path native/Cargo.toml -p nova-scenes -E 'test(render_cost)' --no-capture` prints one
//! `COST` line per read and one `CONTEND` line per pass.
#![cfg(test)]
use std::time::Instant;

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::*;

const N: usize = 300;

fn us(s: Instant, n: usize) -> f64 {
    s.elapsed().as_secs_f64() * 1e6 / n as f64
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// A real thread of `rows` rows: the person and the agent in turn; `room`: a project channel (a room's reports).
fn thread<'a>(tag: &str, rows: usize, room: bool, cx: &'a mut TestAppContext) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_temp(tag), cx);
    });
    cx.executor().allow_parking();
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let t = {
        let s = api.store.lock().unwrap();
        let t = if room { s.create_thread_as("Launch", "claude", None, "project", None).unwrap() } else { s.create_thread("Launch", "claude", None).unwrap() };
        for m in 0..rows {
            let text = format!("Message {m}: a line with `code`, **bold** and a link to https://example.com/{m}.");
            s.add_message(t, if m % 2 == 0 { "user" } else { "agent" }, "text", &text).unwrap();
        }
        t
    };
    let key = crate::real::thread_key(t);
    let (view, vcx) = cx.add_window_view(move |_, cx| ThreadView::new(super::super::data::source(cx).thread(&key), cx));
    vcx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    vcx.run_until_parked();
    draw(vcx);
    (view, vcx)
}

fn costs(what: &str, view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
    let rows = view.read_with(cx, |v, _| v.model.items.len());
    let s = Instant::now();
    for _ in 0..N {
        draw(cx);
    }
    println!("COST {what} rows={rows} n={N} whole_frame_us={:.1}", us(s, N));
    let each = |name: &str, f: &mut dyn FnMut(&mut ThreadView, &mut Context<ThreadView>), cx: &mut VisualTestContext| {
        let s = Instant::now();
        view.update(cx, |v, cx| {
            for _ in 0..N {
                f(v, cx);
            }
        });
        println!("COST {what} rows={rows} n={N} {name}_us={:.2}", us(s, N));
    };
    each("sync_tail", &mut |v, cx| v.sync_tail(cx), cx);
    each("read_own_runs", &mut |v, cx| v.read_own_runs(cx), cx);
    each("land", &mut |v, cx| v.land(cx), cx);
    each("session_rows_and_sync", &mut |v, cx| {
        let r = v.session_rows();
        v.sync_sessions_with(&r, cx);
    }, cx);
    each("one_voice", &mut |v, _| {
        std::hint::black_box(items::one_voice(&v.model.items));
    }, cx);
    each("docked_and_approval", &mut |v, _| {
        std::hint::black_box((v.docked_question(), v.approval_open()));
    }, cx);
    each("first_run_active", &mut |v, cx| {
        std::hint::black_box(crate::pages::foundations::first_run::active_on_thread(v.real_thread(), cx));
    }, cx);
    each("first_run_retired", &mut |v, cx| {
        std::hint::black_box(crate::pages::foundations::first_run::retired_on_thread(v.real_thread(), cx));
    }, cx);
    each("bottom_inset", &mut |v, cx| {
        let d = v.docked_question();
        std::hint::black_box(v.bottom_inset_with(None, d, false, cx));
    }, cx);
}

#[gpui::test]
fn render_cost_thread(cx: &mut TestAppContext) {
    let (view, vcx) = thread("render-cost-thread", 300, false, cx);
    costs("thread", &view, vcx);
}

#[gpui::test]
fn render_cost_room(cx: &mut TestAppContext) {
    let (view, vcx) = thread("render-cost-room", 300, true, cx);
    costs("room", &view, vcx);
}

/// p50, p99 and max of `v` in µs.
fn spread(v: &mut [f64]) -> (f64, f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (v[v.len() / 2], v[v.len() * 99 / 100], v[v.len() - 1])
}

/// A live run's writer as `savelog::EventWriter::record_for_run` holds it: the writer store locked once per event, a
/// streamed delta or a step written under it, on another thread. Returns the stop flag and its join handle (each hold, µs).
fn writer(api: &nova_data::Api) -> (std::sync::Arc<std::sync::atomic::AtomicBool>, std::thread::JoinHandle<Vec<f64>>) {
    use nova_data::sequence_core::AgentEvent;
    let store = api.store.clone();
    let t = store.lock().unwrap().create_thread("Busy run", "claude", None).unwrap();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = stop.clone();
    let h = std::thread::spawn(move || {
        let mut holds = Vec::new();
        let mut i = 0u64;
        while !flag.load(std::sync::atomic::Ordering::Relaxed) {
            let ev: AgentEvent = if i % 20 == 19 {
                serde_json::from_value(serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": format!("src/file{i}.rs"), "status": "done", "id": format!("t{i}") })).unwrap()
            } else {
                serde_json::from_value(serde_json::json!({ "type": "text", "delta": format!("word{i} and a few more words of a streamed reply ") })).unwrap()
            };
            let s0 = Instant::now();
            {
                let s = store.lock().unwrap();
                let _ = s.record_run_event_id("run-busy", t, "claude", "d0", &ev);
            }
            holds.push(s0.elapsed().as_secs_f64() * 1e6);
            i += 1;
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        holds
    });
    (stop, h)
}

fn contended(what: &str, view: &Entity<ThreadView>, busy: bool, cx: &mut VisualTestContext) {
    let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
    let run = busy.then(|| writer(&api));
    let (mut frames, mut checks) = (Vec::with_capacity(N), Vec::with_capacity(N));
    for _ in 0..N {
        let s = Instant::now();
        draw(cx);
        frames.push(us(s, 1));
        let s = Instant::now();
        view.update(cx, |v, cx| std::hint::black_box(crate::pages::foundations::first_run::active_on_thread(v.real_thread(), cx)));
        checks.push(us(s, 1));
    }
    let writer = if let Some((stop, h)) = run {
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut holds = h.join().unwrap();
        let (a, b, c) = spread(&mut holds);
        format!(" writes={} hold_p50_us={a:.1} hold_p99_us={b:.1} hold_max_us={c:.1}", holds.len())
    } else {
        String::new()
    };
    let (f50, f99, fmax) = spread(&mut frames);
    let (c50, c99, cmax) = spread(&mut checks);
    println!("CONTEND {what} writer={busy} n={N} frame_p50_us={f50:.1} frame_p99_us={f99:.1} frame_max_us={fmax:.1} first_run_active_p50_us={c50:.2} p99_us={c99:.2} max_us={cmax:.2}{writer}");
}

#[gpui::test]
fn render_cost_under_a_live_runs_writer(cx: &mut TestAppContext) {
    let (view, vcx) = thread("render-cost-contend", 300, false, cx);
    contended("thread", &view, false, vcx);
    contended("thread", &view, true, vcx);
}

fn state_reads() -> usize {
    crate::pages::foundations::first_run::STATE_READS.with(|r| r.get())
}

/// A frame waited on a live run's writer: every chat frame read the first run's state from the writer store (a held
/// write is a millisecond or more, up to several). It is read once, and again only after `save`, `again` or `open`
/// changed it.
#[gpui::test]
fn render_reads_the_first_runs_state_only_when_it_changed(cx: &mut TestAppContext) {
    use crate::pages::foundations::first_run;
    let (view, vcx) = thread("render-first-run-reads", 20, false, cx);
    let api = vcx.update(|_, cx| nova_data::api(cx).unwrap());
    api.accounts_use_default("codex", "Codex", first_run::DEFAULT_MODEL).unwrap();
    let (_, guide) = first_run::open(&api, Vec::new()).unwrap();
    draw(vcx);
    let quiet = |vcx: &mut VisualTestContext| {
        let before = state_reads();
        for _ in 0..10 {
            draw(vcx);
        }
        state_reads() - before
    };
    assert_eq!(quiet(vcx), 0, "ten frames with nothing changed read the store's first run state");
    let live = |vcx: &mut VisualTestContext| vcx.update(|_, cx| first_run::active_on_thread(Some(guide), cx));
    assert!(live(vcx), "control: the guide's thread is live");
    let other = view.read_with(vcx, |v, _| v.real_thread());
    assert!(!vcx.update(|_, cx| first_run::active_on_thread(other, cx)), "control: another thread is not");

    // `save`: the run is over, at once.
    let mut run = first_run::Run::new(Vec::new());
    run.skip_setup();
    first_run::save(&api.store.lock().unwrap(), &run).unwrap();
    assert!(!live(vcx), "a save is read on the next ask");
    assert_eq!(quiet(vcx), 0, "and then not again");
    // `again`: the run is due again.
    first_run::again(&api).unwrap();
    assert!(live(vcx), "Run setup again is read on the next ask");
    assert_eq!(quiet(vcx), 0, "and then not again");
    // `open`: the run's thread moves to the guide it opens.
    first_run::save(&api.store.lock().unwrap(), &run).unwrap();
    assert!(!live(vcx));
    api.store.lock().unwrap().delete_kv("first_run.run").unwrap();
    let (_, guide2) = first_run::open(&api, Vec::new()).unwrap();
    assert_eq!(guide2, guide, "the same guide");
    assert!(live(vcx), "an open is read on the next ask");
    assert_eq!(quiet(vcx), 0, "and then not again");
}
