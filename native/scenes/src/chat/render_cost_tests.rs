//! A chat frame must not wait on a live run's writes: what `render` reads each frame, timed alone and under a writer.
// The source scans (motion, hosts, sample words) skip a file by this line; its mod line carries a #[path].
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
            let text = format!("Message {m}: a line with `code`, **bold** and a link to https://example.test/{m}.");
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
#[ignore = "timing harness, prints only: run this package with --run-ignored only -E 'test(render_cost)' --no-capture"]
fn render_cost_thread(cx: &mut TestAppContext) {
    let (view, vcx) = thread("render-cost-thread", 300, false, cx);
    costs("thread", &view, vcx);
}

#[gpui::test]
#[ignore = "timing harness, prints only: run this package with --run-ignored only -E 'test(render_cost)' --no-capture"]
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
#[ignore = "timing harness, prints only: run this package with --run-ignored only -E 'test(render_cost)' --no-capture"]
fn render_cost_under_a_live_runs_writer(cx: &mut TestAppContext) {
    let (view, vcx) = thread("render-cost-contend", 300, false, cx);
    contended("thread", &view, false, vcx);
    contended("thread", &view, true, vcx);
}

/// How long `f` takes while another thread holds the writer store, as a long write does: for at most `HELD` ms, let go
/// as soon as `f` is done.
fn while_held(api: &nova_data::Api, f: impl FnOnce()) -> u128 {
    let store = api.store.clone();
    let (held, rx) = std::sync::mpsc::channel();
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let h = std::thread::spawn(move || {
        let _s = store.lock().unwrap();
        held.send(()).unwrap();
        let _ = wait.recv_timeout(std::time::Duration::from_millis(HELD));
    });
    rx.recv().unwrap();
    let s = Instant::now();
    f();
    let took = s.elapsed().as_millis();
    let _ = done.send(());
    h.join().unwrap();
    took
}

const HELD: u64 = 300;

fn frame_while_held(api: &nova_data::Api, cx: &mut VisualTestContext) -> u128 {
    while_held(api, || draw(cx))
}

/// A frame waited on a live run's writer: every chat frame read the first run's state from the writer store, which a
/// run holds for a millisecond or more per event. A frame now draws while the store is held; a write of the run's keys
/// (`save`, `again`, `open`) is read once, by the next frame.
#[gpui::test]
fn a_chat_frame_does_not_wait_on_the_writer_store(cx: &mut TestAppContext) {
    use crate::pages::foundations::first_run;
    let (view, vcx) = thread("render-held-store", 20, false, cx);
    let api = vcx.update(|_, cx| nova_data::api(cx).unwrap());
    api.accounts_use_default("codex", "Codex", first_run::DEFAULT_MODEL).unwrap();
    let (mate, guide) = first_run::open(&api, Vec::new()).unwrap();
    draw(vcx);
    let quiet = frame_while_held(&api, vcx);
    assert!(quiet < (HELD / 2) as u128, "a frame with nothing changed waited {quiet} ms on the held writer store");

    let live = |vcx: &mut VisualTestContext| vcx.update(|_, cx| first_run::active_on_thread(Some(guide), cx));
    let routed = |vcx: &mut VisualTestContext| vcx.update(|_, cx| first_run::active_for_route(&nova_shell::Route::Dm(mate.clone().into()), cx));
    assert!(live(vcx), "control: the guide's thread is live");
    assert_eq!(routed(vcx), Some(guide), "control: the guide's route is the run");
    // The root asks the route every frame too (`foundations::bare`).
    let asked = while_held(&api, || assert_eq!(routed(vcx), Some(guide)));
    assert!(asked < (HELD / 2) as u128, "the route's ask waited {asked} ms on the held writer store");
    let other = view.read_with(vcx, |v, _| v.real_thread());
    assert!(!vcx.update(|_, cx| first_run::active_on_thread(other, cx)), "control: another thread is not");

    // Each write is read by the next frame, which waits on the held store once (the positive control), then not again.
    let mut run = first_run::Run::new(Vec::new());
    run.skip_setup();
    type Write<'a> = Box<dyn Fn() + 'a>;
    let writes: [(&str, Write<'_>, bool); 4] = [
        ("save", Box::new(|| first_run::save(&api.store.lock().unwrap(), &run).unwrap()), false),
        ("again", Box::new(|| first_run::again(&api).unwrap()), true),
        ("save", Box::new(|| first_run::save(&api.store.lock().unwrap(), &run).unwrap()), false),
        // `again` clears the saved run, so `open` saves a fresh one: live from its first step.
        ("again then open", Box::new(|| {
            first_run::again(&api).unwrap();
            first_run::open(&api, Vec::new()).unwrap();
        }), true),
    ];
    for (what, write, now_live) in writes {
        write();
        let read = frame_while_held(&api, vcx);
        assert!(read >= (HELD / 2) as u128, "after {what} the next frame reads the store: it waited only {read} ms");
        let quiet = frame_while_held(&api, vcx);
        assert!(quiet < (HELD / 2) as u128, "after {what} a second frame waited {quiet} ms");
        assert_eq!(live(vcx), now_live, "after {what} the thread is live: {now_live}");
        assert_eq!(routed(vcx), now_live.then_some(guide), "after {what} the route is the run: {now_live}");
    }
}
