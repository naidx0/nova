//! Whether another computer is away. This is the one place that says so, for the window, for agents and for services.
//!
//! That is certain when it said goodbye, or when for a long time nothing at all came from it, while somebody here tried to
//! reach it and the net of this computer is proven to work. Anything else is "not known": it may be busy, or it is this
//! computer that has no net, or slept itself.
use iroh::endpoint::Connection;
use n0_future::time::{Instant, SystemTime, sleep};
use std::{
    future::Future,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::sync::Notify;

/// A computer that is awake was never silent for so long: not under a load of twenty seconds, not while a relay starts anew.
pub(crate) const LONG: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_secs(1);
/// After such a gap nobody has listened here: this computer slept or stood still.
const GAP: Duration = Duration::from_secs(4);

struct Quiet {
    since: Instant,
    /// When somebody looked last, by both clocks: one of them stands still while a Mac sleeps.
    looked: (Instant, SystemTime),
    /// How much had come from there by then.
    heard: u64,
    /// The net here was asked and did not work: a whole silence begins when it does.
    deaf: bool,
    away: bool,
}

/// What is known of one other computer. Nothing is quiet as long as it is there.
#[derive(Default)]
pub(crate) struct Stand {
    quiet: Mutex<Option<Quiet>>,
    news: Notify,
}

#[derive(PartialEq)]
enum Is {
    Away,
    Silent(Instant),
    Unknown,
}

impl Stand {
    fn quiet(&self) -> MutexGuard<'_, Option<Quiet>> {
        self.quiet.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// It answered, or it called.
    pub fn here(&self) {
        *self.quiet() = None;
    }

    /// Hears it when this line ends with a goodbye. That counts when it comes, and once: whoever reads the line later only hears
    /// the same again, and the computer there can be back since.
    pub fn listens(self: &Arc<Self>, line: &Connection) {
        let (stand, ends) = (self.clone(), line.weak_handle().closed());
        let hears = async move {
            if ends.await.is_some_and(|it| crate::wire::is_bye(&it.reason)) {
                stand.bye();
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        tokio::spawn(hears);
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(hears);
    }

    /// It said that it goes.
    fn bye(&self) {
        let now = Instant::now();
        *self.quiet() = Some(Quiet { since: now, looked: (now, SystemTime::now()), heard: 0, deaf: false, away: true });
        self.news.notify_waiters();
    }

    fn looks(&self, heard: u64, up: bool) -> Is {
        let (now, wall) = (Instant::now(), SystemTime::now());
        let mut quiet = self.quiet();
        let it = quiet.get_or_insert(Quiet { since: now, looked: (now, wall), heard, deaf: false, away: false });
        if it.away {
            return Is::Away;
        }
        let missed = now - it.looked.0 > GAP || wall.duration_since(it.looked.1).is_ok_and(|gap| gap > GAP);
        if missed || !up || heard > it.heard {
            (it.since, it.deaf) = (now, false);
        }
        (it.looked, it.heard) = ((now, wall), heard);
        if now - it.since >= LONG { Is::Silent(it.since) } else { Is::Unknown }
    }

    /// Ends once it is certain. `heard`: how much came from there until now, over every way. `up`: this computer takes its
    /// own way out for open. `works`: it is asked for real, which takes a moment.
    pub async fn gone<F: Future<Output = bool>>(
        &self,
        heard: impl Fn() -> u64,
        up: impl Fn() -> bool,
        works: impl Fn() -> F,
    ) {
        loop {
            let news = self.news.notified();
            match self.looks(heard(), up()) {
                Is::Away => return,
                Is::Silent(since) => {
                    // It can have come back while that was asked.
                    let (works, heard) = (works().await, heard());
                    if let Some(it) = &mut *self.quiet()
                        && it.since == since
                        && heard <= it.heard
                    {
                        if works && !it.deaf {
                            it.away = true;
                            return;
                        }
                        if works {
                            it.since = Instant::now();
                        }
                        it.deaf = !works;
                    }
                }
                Is::Unknown => {}
            }
            tokio::select! {
                () = news => {}
                () = sleep(STEP) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        future::ready,
        sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    };
    use tokio::time::timeout;

    const MINUTE: Duration = Duration::from_secs(60);

    #[tokio::test(start_paused = true)]
    async fn a_long_silence_is_away_when_the_net_here_works() {
        let (stand, begun) = (Stand::default(), Instant::now());
        timeout(MINUTE, stand.gone(|| 0, || true, || ready(true))).await.expect("away");
        assert!(begun.elapsed() >= LONG && begun.elapsed() < LONG + 2 * STEP, "after {:?}", begun.elapsed());
        // It is known now, until it answers.
        let begun = Instant::now();
        stand.gone(|| 0, || true, || ready(true)).await;
        assert_eq!(begun.elapsed(), Duration::ZERO);
        stand.here();
        assert!(timeout(LONG / 2, stand.gone(|| 0, || true, || ready(true))).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_is_away_while_this_computer_has_no_net() {
        let stand = Stand::default();
        assert!(timeout(10 * MINUTE, stand.gone(|| 0, || false, || ready(true))).await.is_err(), "its line is down");
        assert!(timeout(10 * MINUTE, stand.gone(|| 0, || true, || ready(false))).await.is_err(), "no proof");
        // The silence counts from when the net is back.
        let up = AtomicBool::new(false);
        let begun = Instant::now();
        let back = async {
            sleep(MINUTE).await;
            up.store(true, Relaxed);
        };
        tokio::join!(back, stand.gone(|| 0, || up.load(Relaxed), || ready(true)));
        assert!(begun.elapsed() >= MINUTE + LONG - STEP, "after {:?}", begun.elapsed());
    }

    /// The relay seems to be there, and the net drops everything. What was not heard until then says nothing.
    #[tokio::test(start_paused = true)]
    async fn a_silence_in_which_the_net_here_did_not_work_does_not_count() {
        let (stand, works, begun) = (Stand::default(), AtomicBool::new(false), Instant::now());
        let back = async {
            sleep(5 * MINUTE).await;
            works.store(true, Relaxed);
        };
        tokio::join!(back, stand.gone(|| 0, || true, || ready(works.load(Relaxed))));
        let quiet = begun.elapsed() - 5 * MINUTE;
        assert!(quiet >= LONG && quiet < LONG + 3 * STEP, "after {quiet:?} with a net that works");
    }

    #[tokio::test(start_paused = true)]
    async fn whoever_is_still_heard_is_not_away() {
        let (stand, heard) = (Stand::default(), AtomicU64::new(1));
        let speaks = async {
            for _ in 0..20 {
                sleep(LONG - 2 * STEP).await;
                heard.fetch_add(1, Relaxed);
            }
        };
        tokio::select! {
            () = speaks => {}
            () = stand.gone(|| heard.load(Relaxed), || true, || ready(true)) => panic!("it spoke"),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_goodbye_is_certain_at_once_and_a_call_ends_it() {
        let stand = Stand::default();
        let says = async {
            sleep(Duration::from_millis(300)).await;
            stand.bye();
        };
        let begun = Instant::now();
        // Without a net here too: it said so itself.
        tokio::join!(says, stand.gone(|| 0, || false, || ready(false)));
        assert_eq!(begun.elapsed(), Duration::from_millis(300));
        stand.here();
        assert!(timeout(LONG / 2, stand.gone(|| 0, || true, || ready(true))).await.is_err());
    }

    /// Nobody asked for an hour, or this computer slept: that silence says nothing.
    #[tokio::test(start_paused = true)]
    async fn only_the_silence_counts_in_which_somebody_listened() {
        let stand = Stand::default();
        assert!(timeout(LONG / 2, stand.gone(|| 0, || true, || ready(true))).await.is_err());
        tokio::time::advance(60 * MINUTE).await;
        let begun = Instant::now();
        stand.gone(|| 0, || true, || ready(true)).await;
        assert!(begun.elapsed() >= LONG, "after {:?}", begun.elapsed());
    }
}
