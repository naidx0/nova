//! A test app quits while another thread wakes it: real_glue's tests quit while the back end's runtime can still finish a
//! read and wake the app (#760). `cx.quit()` blocks with a timeout (`App::shutdown`), and gpui-pre-scheduler 0.3.11 took
//! its rng lock and then its state lock there, while a thread scheduling a task takes the state lock and then the rng
//! lock: the two deadlocked and a full native run hung on real_glue for an hour (native/vendor/README.md).

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{TestAppContext, TestDispatcher};

/// Before the lock order was fixed this deadlocked in each of 5 runs on a Mac, by round 3,678 at the latest.
const ROUNDS: u64 = 50_000;
const STILL: Duration = Duration::from_secs(10);
/// Tasks the other thread keeps queued: a short queue, so each round stays cheap and the queue never outgrows the drain.
const QUEUED: usize = 16;

#[test]
fn blocking_with_a_timeout_while_another_thread_schedules_never_deadlocks() {
    let cx = TestAppContext::build(TestDispatcher::new(0), None);
    cx.executor().allow_parking();
    let (bg, fg) = (cx.executor(), cx.foreground_executor().clone());
    let (stop, rounds, queued) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)), Arc::new(AtomicUsize::new(0)));
    let waker = {
        let (stop, queued) = (stop.clone(), queued.clone());
        std::thread::spawn(move || {
            while !stop.load(SeqCst) {
                if queued.load(SeqCst) < QUEUED {
                    queued.fetch_add(1, SeqCst);
                    let queued = queued.clone();
                    bg.spawn(async move {
                        queued.fetch_sub(1, SeqCst);
                    })
                    .detach();
                } else {
                    std::thread::yield_now();
                }
            }
        })
    };
    // A deadlocked thread cannot be unwound from another one: name the hang and end the process instead of hanging.
    let watch = {
        let (stop, rounds) = (stop.clone(), rounds.clone());
        std::thread::spawn(move || {
            let (mut seen, mut since) = (0, Instant::now());
            while !stop.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(100));
                let now = rounds.load(SeqCst);
                if now != seen {
                    (seen, since) = (now, Instant::now());
                } else if since.elapsed() > STILL {
                    use std::io::Write;
                    let _ = writeln!(std::io::stderr(), "block_with_timeout never returned in round {now}: the test scheduler deadlocked");
                    std::process::abort();
                }
            }
        })
    };
    for i in 1..=ROUNDS {
        let _ = fg.block_with_timeout(Duration::from_millis(1), async {});
        rounds.store(i, SeqCst);
        for _ in 0..QUEUED {
            cx.executor().tick();
        }
    }
    stop.store(true, SeqCst);
    waker.join().unwrap();
    watch.join().unwrap();
}
