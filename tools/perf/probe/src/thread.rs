//! A channel thread of `--messages` items (the chat lane's fixtures, cycled), then three timed phases:
//! wheel scrolling up from the bottom one 120 px notch per frame, hovering down the rows 6 px per frame, and an
//! idle window. Each phase is bracketed by `probe-mark:` lines on stderr so GPUI's "frame duration" lines
//! (ZED_MEASUREMENTS=1) can be cut per phase; frame intervals measured here come with them.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{point, px, App, Entity, Modifiers, MouseMoveEvent, PlatformInput, ScrollDelta, ScrollEvent, Window, WindowHandle};
use nova_scenes::chat::{self, data, data::Item, ThreadView};
use nova_scenes::Nova;
use nova_shell::Route;

use crate::{emit, mark, mem_line, sleep, Args};

const KEY: &str = "nova-pricing";
const SCROLL_FRAMES: usize = 600;
const HOVER_FRAMES: usize = 300;
/// A point over the message text in the chat column (window px, 1404 x 864 window).
const X: f32 = 760.0;

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Scroll,
    Hover,
}

struct Drive {
    phase: Phase,
    n: usize,
    last: Instant,
    intervals: Vec<f64>,
    done: Option<Box<dyn FnOnce(&mut App)>>,
}

fn stats(label: &str, xs: &mut [f64]) -> String {
    if xs.is_empty() {
        return format!("{label}: no frames");
    }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p = |q: f64| xs[((xs.len() - 1) as f64 * q).round() as usize];
    let over = xs.iter().filter(|&&x| x > 17.5).count();
    format!("{label}: frames={} interval_ms p50={:.1} p95={:.1} p99={:.1} max={:.1} over_17_5ms={over}", xs.len(), p(0.5), p(0.95), p(0.99), xs[xs.len() - 1])
}

fn tick(st: Rc<RefCell<Drive>>, view: Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    let now = Instant::now();
    let (phase, n) = {
        let mut s = st.borrow_mut();
        if s.n > 0 {
            let dt = (now - s.last).as_secs_f64() * 1000.0;
            s.intervals.push(dt);
        }
        s.last = now;
        (s.phase, s.n)
    };
    match phase {
        Phase::Scroll if n < SCROLL_FRAMES => {
            let ev = ScrollEvent {
                position: point(px(X), px(400.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(120.))),
                modifiers: Modifiers::default(),
                ..Default::default()
            };
            window.dispatch_event(PlatformInput::Scroll(ev), cx);
        }
        Phase::Scroll => {
            let top = view.read(cx).list.logical_scroll_top();
            let mut s = st.borrow_mut();
            let mut iv = std::mem::take(&mut s.intervals);
            emit(format!("{} top_item_after_scroll={}", stats("scroll", &mut iv), top.item_ix));
            mark("scroll-end");
            mark("hover-begin");
            s.phase = Phase::Hover;
            s.n = 0;
            drop(s);
            window.on_next_frame(move |w, cx| tick(st, view, w, cx));
            return;
        }
        Phase::Hover if n < HOVER_FRAMES => {
            let y = 70.0 + (n as f32 * 6.0) % 700.0;
            let ev = MouseMoveEvent { position: point(px(X), px(y)), pressed_button: None, modifiers: Modifiers::default() };
            window.dispatch_event(PlatformInput::MouseMove(ev), cx);
        }
        Phase::Hover => {
            let mut s = st.borrow_mut();
            let mut iv = std::mem::take(&mut s.intervals);
            emit(stats("hover", &mut iv));
            mark("hover-end");
            if let Some(done) = s.done.take() {
                drop(s);
                done(cx);
            }
            return;
        }
    }
    st.borrow_mut().n += 1;
    window.on_next_frame(move |w, cx| tick(st, view, w, cx));
}

pub fn run(handle: WindowHandle<Nova>, args: &Args, cx: &mut App) {
    let pool: Vec<Item> = [
        data::items_102(),
        data::items_103(),
        data::items_104(),
        data::items_106(),
        data::items_107(),
        data::items_108(),
        data::items_110(),
        data::items_111(),
        data::items_112(),
        data::items_113(),
        data::items_114(),
    ]
    .concat()
    .into_iter()
    .filter(|i| !matches!(i, Item::Thinking { .. }))
    .collect();
    let items: Vec<Item> = pool.iter().cycle().take(args.messages).cloned().collect();
    let count = items.len();
    let view = chat::thread(KEY, cx);
    view.update(cx, |v, cx| {
        v.set_items(items);
        cx.notify();
    });
    let _ = handle.update(cx, |nova, _, cx| {
        nova.route = Route::Channel(KEY.into());
        cx.notify();
    });
    let secs = args.secs;
    cx.spawn(async move |cx| {
        sleep(cx, 3000).await;
        emit(format!("thread items={count}"));
        emit(mem_line("thread-open+3s"));
        mark("idle-open-begin");
        sleep(cx, 5000).await;
        mark("idle-open-end");
        let (tx, rx) = futures_lite_oneshot();
        let _ = handle.update(cx, |_, window, _| {
            let st = Rc::new(RefCell::new(Drive {
                phase: Phase::Scroll,
                n: 0,
                last: Instant::now(),
                intervals: Vec::new(),
                done: Some(Box::new(move |_cx: &mut App| {
                    let _ = tx.send(());
                })),
            }));
            mark("scroll-begin");
            window.on_next_frame(move |w, cx| tick(st, view, w, cx));
        });
        let _ = rx.recv_async(cx).await;
        sleep(cx, 2000).await;
        emit(mem_line("thread-after-scroll-hover+2s"));
        mark("idle-after-begin");
        sleep(cx, (secs * 1000.0) as u64).await;
        mark("idle-after-end");
        emit(mem_line(&format!("thread-after-idle-{secs:.0}s")));
        let _ = cx.update(|cx| cx.quit());
    })
    .detach();
}

/// A one-shot signal from a frame callback to the async driver, polled on the app's timer (no extra crates).
fn futures_lite_oneshot() -> (Sender, Receiver) {
    let flag = Rc::new(std::cell::Cell::new(false));
    (Sender(flag.clone()), Receiver(flag))
}

struct Sender(Rc<std::cell::Cell<bool>>);
struct Receiver(Rc<std::cell::Cell<bool>>);

impl Sender {
    fn send(self, _: ()) -> Result<(), ()> {
        self.0.set(true);
        Ok(())
    }
}

impl Receiver {
    async fn recv_async(&self, cx: &gpui::AsyncApp) {
        while !self.0.get() {
            sleep(cx, 50).await;
        }
    }
}
