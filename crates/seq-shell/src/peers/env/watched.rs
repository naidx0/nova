//! One watch's life on the watching side, the same for a computer's shell and for a thread open here: asked, answered,
//! pushed to, ended, its link down and back, let go for want of a sign of life. One pure step ([`step`]), no clock,
//! network or lock; [`super::Viewing`] calls it for each shell and thread and does the effects.

use super::{on_tick, KEEP_MS, PING_MS, PROBE_MS, RETRY_MS, TICK_MS};

/// The longest a watch refused again and again waits before it is asked again.
pub(super) const RETRY_MAX_MS: i64 = 120_000;

/// Where one watch stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(super) struct Watched {
    pub watch: Option<u64>,
    /// Its watch was answered or read from since it last started and since its link last came back: what its view says
    /// holds now (a shell's status is read only then).
    pub up: bool,
    pub retry_at: i64,
    /// After its link came back: when it is let go if nothing of it was heard ([`PROBE_MS`]).
    pub probe: Option<i64>,
    /// Refusals and time outs since its last answer or its link last came back: each waits twice as long, to
    /// [`RETRY_MAX_MS`].
    pub tries: u8,
    /// What it watched is gone there (a thread discarded): it is never asked again.
    pub gone: bool,
    /// Held, answered and heard from: when it asks whether it is still served if nothing of it is heard by then
    /// ([`KEEP_MS`]).
    pub keep: Option<i64>,
    /// It asked whether it is still served: when it is let go if nothing of it was heard.
    pub ping: Option<i64>,
    /// Its computer answered such an ask since this watch started: only then is a shell watch's ask with no answer taken
    /// for a watch nobody serves (a computer of an earlier version answers none).
    pub answers: bool,
    /// A thread's watch: every version answers its ask, so its silence always counts.
    pub thread: bool,
}

impl Watched {
    /// Bring the next keepalive forward on reopen. An unanswered start can time out
    /// early, but must not be pinged before the owner has registered it.
    pub fn check(&mut self, at: i64, starting: &[u64]) {
        self.retry_at = at;
        if let Some(id) = self.watch {
            self.probe.get_or_insert(at + PROBE_MS);
            if !starting.contains(&id) && self.ping.is_none() {
                self.keep = Some(at);
            }
        }
    }

    /// Its probe, its ask's answer and its next ask, as they stand at `at`: one further ahead than it can be (the clock
    /// was set back) waits only as long as it can from now.
    fn timers(&self, at: i64) -> [Option<i64>; 3] {
        let due = |t: Option<i64>, most: i64| t.map(|t| t.min(at + most));
        [
            due(self.probe, PROBE_MS),
            due(self.ping, PING_MS),
            due(self.keep, KEEP_MS + TICK_MS),
        ]
    }

    /// When the channel looks at it again for want of a sign of life, or to ask whether it is still served.
    pub fn wake(&self, at: i64) -> Option<i64> {
        self.timers(at).into_iter().flatten().min()
    }

    /// When it is asked again, if it is: one with none, unless what it watched is gone, or it was refused and nothing
    /// is `open` here to want it (asked once something is).
    pub fn retry(&self, open: bool) -> Option<i64> {
        let wanted = !self.gone && (open || self.tries == 0);
        (self.watch.is_none() && wanted).then_some(self.retry_at)
    }
}

/// When a watch heard from at `at` asks whether it is still served: [`KEEP_MS`] after, on a tick ([`on_tick`]).
fn keep_at(at: i64) -> i64 {
    on_tick(at + KEEP_MS)
}

/// How long a watch refused `tries` times in a row waits: [`RETRY_MS`], twice as long each time, to [`RETRY_MAX_MS`].
fn backoff(tries: u8) -> i64 {
    (RETRY_MS << tries.saturating_sub(1).min(4)).min(RETRY_MAX_MS)
}

/// What happens to a watch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Event {
    /// A pass at `at`: one with none asks when its retry is due ([`Watched::retry`]). `open`: something here wants it.
    Tick { at: i64, open: bool },
    /// The ask went out under this id.
    Asked { id: u64 },
    /// Its answer came at `at`: a value (the caller reads it).
    Answered { at: i64 },
    /// Its answer came at `at`: refused or timed out; `gone` when what it watched is not there any more.
    Refused { at: i64, gone: bool },
    /// Something came on it at `at`, read or not: a sign of life (a thread's push, before it is read).
    Heard { at: i64 },
    /// An empty item came on it: its computer answers asks (a quiet feed's, as one whose asks are answered pushes).
    Speaks,
    /// An item came on it at `at` and was read: what its view says holds now (a shell's push).
    Read { at: i64 },
    /// The computer watched ended it (restarted, or let it go): its view holds no more, and it is asked again at once.
    Ended { at: i64 },
    /// Its link dropped.
    Down,
    /// Its link came back: what its view says holds no more until it is heard from. `waiting`: its watch still waits for
    /// its answer, so there is nothing to say again.
    Back { at: i64, waiting: bool },
    /// A pass at `at` while it waits for a sign of life.
    Probe { at: i64 },
    /// It is watched no more here (its computer left the circle).
    Close,
    /// This computer's network started again: no watch on the old one holds.
    Restart,
}

/// What the caller of [`step`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    /// Ask the computer for a new watch (then [`Event::Asked`] with its id).
    Ask,
    /// Let this watch go.
    Unwatch(u64),
    /// Say again where this watch is (its view's cursors, sent again).
    Resend(u64),
    /// Ask whether this watch is still served (a cursor of no run: answered with an empty item, or its end).
    Ping(u64),
    /// What it showed live ends on screen; the threads' status is read again.
    Lost,
}

/// [`Watched`]'s one transition.
pub(super) fn step(w: &Watched, event: Event) -> (Watched, Vec<Effect>) {
    let mut n = *w;
    let mut fx = Vec::new();
    // Only a sign of life, its answer or the ask's own pass keep a watch's keepalive: anything else of it starts over.
    if !matches!(
        event,
        Event::Tick { .. }
            | Event::Answered { .. }
            | Event::Heard { .. }
            | Event::Read { .. }
            | Event::Speaks
            | Event::Probe { .. }
    ) {
        n.keep = None;
        n.ping = None;
    }
    match event {
        Event::Tick { at, open } => match n.retry(open) {
            Some(due) if at >= due => {
                n.retry_at = at + RETRY_MS;
                fx.push(Effect::Ask);
            }
            // Refused, and nothing wants it: it is asked as soon as something does.
            None if n.watch.is_none() && !n.gone => n.retry_at = at,
            _ => {}
        },
        Event::Asked { id } => n.watch = Some(id),
        Event::Answered { at } => {
            n.probe = None;
            n.up = true;
            n.tries = 0;
            n.keep = Some(keep_at(at));
        }
        Event::Refused { at, gone } => {
            n.probe = None;
            n.watch = None;
            n.up = false;
            n.tries = n.tries.saturating_add(1);
            n.retry_at = at + backoff(n.tries);
            n.gone |= gone;
        }
        Event::Heard { at } => {
            n.answers |= n.ping.is_some();
            n.probe = None;
            n.ping = None;
            n.keep = n.watch.map(|_| keep_at(at));
        }
        Event::Read { at } => {
            n.up = true;
            n.probe = None;
            n.ping = None;
            n.keep = n.watch.map(|_| keep_at(at));
        }
        Event::Speaks => n.answers |= n.watch.is_some(),
        Event::Ended { at } => {
            n.answers = false;
            n.watch = None;
            n.up = false;
            n.retry_at = at;
            n.probe = None;
        }
        Event::Down => {
            n.up = false;
            n.probe = None;
        }
        Event::Back { at, waiting } => {
            n.up = false;
            n.tries = 0;
            n.retry_at = 0;
            n.probe = Some(at + PROBE_MS);
            if let Some(id) = n.watch.filter(|_| !waiting) {
                fx.push(Effect::Resend(id));
            }
        }
        Event::Probe { at } => {
            [n.probe, n.ping, n.keep] = n.timers(at);
            let silent = n.ping.is_some_and(|p| at >= p);
            if silent && !n.answers && !n.thread {
                // Never answered: it asks again later, and holds on.
                n.ping = None;
                n.keep = n.watch.map(|_| keep_at(at));
            } else if n.probe.is_some_and(|p| at >= p) || silent {
                n.probe = None;
                n.ping = None;
                n.keep = None;
                n.up = false;
                n.answers = false;
                if let Some(id) = n.watch.take() {
                    n.retry_at = at;
                    fx.extend([Effect::Unwatch(id), Effect::Lost]);
                }
            } else if let Some(id) = n.watch.filter(|_| n.keep.is_some_and(|k| at >= k)) {
                n.keep = None;
                n.ping = Some(at + PING_MS);
                fx.push(Effect::Ping(id));
            }
        }
        Event::Close => {
            n.probe = None;
            if let Some(id) = n.watch.take() {
                fx.push(Effect::Unwatch(id));
            }
        }
        Event::Restart => {
            n = Watched {
                thread: n.thread,
                ..Watched::default()
            }
        }
    }
    (n, fx)
}

/// [`step`] in place: the watch moves on and the effects come back.
pub(super) fn go(w: &mut Watched, event: Event) -> Vec<Effect> {
    let (next, fx) = step(w, event);
    *w = next;
    fx
}

#[cfg(test)]
mod model;

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(at: i64) -> Watched {
        let w = Watched {
            retry_at: at,
            ..Watched::default()
        };
        let (w, fx) = step(&w, Event::Tick { at, open: true });
        assert_eq!(fx, [Effect::Ask]);
        step(&w, Event::Asked { id: 7 }).0
    }

    /// A shell's and a thread's watch alike: refused (or timed out) at `at`, it is asked again 15 s after, then twice as
    /// long each time in a row, to 120 s; an answer starts it over.
    #[test]
    fn a_refused_watch_is_asked_again_later_each_time_in_a_row_to_a_ceiling() {
        let mut at = 1_000;
        let mut w = asked(at);
        for wait in [15_000, 30_000, 60_000, 120_000, 120_000, 120_000] {
            w = step(&w, Event::Refused { at, gone: false }).0;
            assert_eq!((w.watch, w.retry(true)), (None, Some(at + wait)));
            assert!(step(
                &w,
                Event::Tick {
                    at: at + wait - 1,
                    open: true
                }
            )
            .1
            .is_empty());
            at += wait;
            let (n, fx) = step(&w, Event::Tick { at, open: true });
            assert_eq!(fx, [Effect::Ask], "asked again {wait} ms after the refusal");
            w = step(&n, Event::Asked { id: 8 }).0;
        }
        w = step(&w, Event::Answered { at }).0;
        w = step(&w, Event::Ended { at }).0;
        let (w, _) = step(&w, Event::Tick { at, open: true });
        let w = step(&w, Event::Asked { id: 9 }).0;
        let w = step(&w, Event::Refused { at, gone: false }).0;
        assert_eq!(w.retry(true), Some(at + 15_000), "an answer starts it over");
    }

    /// Refused while nothing here wants it (a shell with nothing open), it is not asked again and no timer waits for it;
    /// once something does, it is asked at once. A watch never refused is asked whatever is open.
    #[test]
    fn a_refused_watch_nothing_wants_waits_for_something_to_want_it() {
        assert_eq!(Watched::default().retry(false), Some(0));
        let w = step(&asked(0), Event::Refused { at: 0, gone: false }).0;
        assert_eq!(w.retry(false), None);
        let (w, fx) = step(
            &w,
            Event::Tick {
                at: 40_000,
                open: false,
            },
        );
        assert!(fx.is_empty());
        assert_eq!(w.retry(false), None);
        let (_, fx) = step(
            &w,
            Event::Tick {
                at: 40_001,
                open: true,
            },
        );
        assert_eq!(fx, [Effect::Ask], "asked as soon as something is open");
    }

    /// A watch refused because what it watched is gone there is never asked again, and nothing waits for it.
    #[test]
    fn a_watch_refused_as_gone_is_never_asked_again() {
        let w = step(&asked(0), Event::Refused { at: 0, gone: true }).0;
        assert_eq!(w.retry(true), None);
        let (w, fx) = step(
            &w,
            Event::Tick {
                at: 1_000_000,
                open: true,
            },
        );
        assert!(fx.is_empty());
        let (w, fx) = step(
            &w,
            Event::Back {
                at: 1_000_000,
                waiting: false,
            },
        );
        assert!(fx.is_empty());
        assert_eq!(
            step(
                &w,
                Event::Tick {
                    at: 1_000_000,
                    open: true
                }
            )
            .1,
            []
        );
    }

    /// A watch that asked whether it is still served, and was answered before, is let go only when its answer is as late
    /// as a question's time out ([`PING_MS`]), not after a link-back probe's few seconds.
    #[test]
    fn an_unanswered_ping_is_let_go_only_after_a_questions_time_out() {
        let w = step(&asked(0), Event::Answered { at: 0 }).0;
        let k = w.keep.expect("an answered watch keeps alive");
        let (w, fx) = step(&w, Event::Probe { at: k });
        assert_eq!(fx, [Effect::Ping(7)]);
        let w = step(&w, Event::Heard { at: k + 10 }).0;
        let k = w.keep.expect("heard, it keeps alive again");
        let (w, fx) = step(&w, Event::Probe { at: k });
        assert_eq!(fx, [Effect::Ping(7)]);
        let (still, fx) = step(&w, Event::Probe { at: k + PROBE_MS });
        assert!(fx.is_empty(), "let go {PROBE_MS} ms after it asked: {fx:?}");
        assert_eq!(still.watch, Some(7));
        let (_, fx) = step(&w, Event::Probe { at: k + PING_MS });
        assert_eq!(fx, [Effect::Unwatch(7), Effect::Lost]);
    }

    /// A shell watch whose computer answered an ask, then ended it and came back as an earlier version (it answers no
    /// shell watch's ask), is not let go for that silence: what its computer answers is learnt again for each watch. A
    /// thread watch's ask is answered by every version, so its silence always lets it go.
    #[test]
    fn only_a_shell_watch_answered_since_it_started_is_let_go_for_silence() {
        let w = step(&asked(0), Event::Answered { at: 0 }).0;
        let k = w.keep.expect("an answered watch keeps alive");
        let w = step(&w, Event::Probe { at: k }).0;
        let w = step(&w, Event::Heard { at: k + 10 }).0;
        assert!(w.answers, "control: its computer answered");
        let w = step(&w, Event::Ended { at: k + 20 }).0;
        let (w, fx) = step(
            &w,
            Event::Tick {
                at: k + 20,
                open: true,
            },
        );
        assert_eq!(fx, [Effect::Ask]);
        let w = step(&w, Event::Asked { id: 8 }).0;
        let w = step(&w, Event::Answered { at: k + 30 }).0;
        let k = w.keep.expect("answered again");
        let (w, fx) = step(&w, Event::Probe { at: k });
        assert_eq!(fx, [Effect::Ping(8)]);
        let (w, fx) = step(&w, Event::Probe { at: k + PING_MS });
        assert!(
            fx.is_empty(),
            "let go for an old computer's silence: {fx:?}"
        );
        assert_eq!(w.watch, Some(8));

        let thread = Watched {
            thread: true,
            ..asked(0)
        };
        let w = step(&thread, Event::Answered { at: 0 }).0;
        let k = w.keep.expect("an answered watch keeps alive");
        let w = step(&w, Event::Probe { at: k }).0;
        let (_, fx) = step(&w, Event::Probe { at: k + PING_MS });
        assert_eq!(
            fx,
            [Effect::Unwatch(7), Effect::Lost],
            "a thread's silence lets it go"
        );
    }

    /// The clock set back does not hold a watch back, nor cut it short: a time to ask, or to stop waiting for its answer,
    /// further ahead than it can be waits only as long as it can (from now), and a small step back lets nothing go early.
    /// (The first version took such a time as due at once: an ask corrected back 2 s was let go with its answer
    /// milliseconds away.)
    #[test]
    fn a_clock_set_back_leaves_no_watch_waiting_on_a_time_too_far_ahead() {
        let w = step(&asked(0), Event::Answered { at: 100_000 }).0;
        let (w, fx) = step(&w, Event::Probe { at: 50_000 });
        assert!(
            fx.is_empty(),
            "asks only when its wait from now is over: {fx:?}"
        );
        assert_eq!(w.wake(50_000), Some(50_000 + KEEP_MS + TICK_MS), "bounded");
        let (w, fx) = step(
            &w,
            Event::Probe {
                at: 50_000 + KEEP_MS + TICK_MS,
            },
        );
        assert_eq!(fx, [Effect::Ping(7)]);
        let w = step(&w, Event::Heard { at: 70_010 }).0;
        let k = w.keep.expect("heard, it keeps alive again");
        let (w, fx) = step(&w, Event::Probe { at: k });
        assert_eq!(fx, [Effect::Ping(7)]);
        let (back, fx) = step(&w, Event::Probe { at: k - 2_000 });
        assert!(fx.is_empty(), "a step back of 2 s lets nothing go: {fx:?}");
        assert_eq!(
            back.ping,
            Some(k + PING_MS - 2_000),
            "and waits no longer than it can"
        );
        let (w, fx) = step(&w, Event::Probe { at: k - 60_000 });
        assert!(
            fx.is_empty(),
            "a step back of 60 s lets nothing go at once: {fx:?}"
        );
        let (_, fx) = step(
            &w,
            Event::Probe {
                at: k - 60_000 + PING_MS,
            },
        );
        assert_eq!(
            fx,
            [Effect::Unwatch(7), Effect::Lost],
            "but its answer is waited for no longer than it can be"
        );
    }

    /// What a watch's view says is trusted only while that watch is current and heard from since its link came back:
    /// not once it ended or was refused, nor from the link coming back till it is heard from again.
    #[test]
    fn an_end_a_refusal_or_a_link_back_stops_trusting_the_view_till_it_is_heard_from() {
        let live = step(&asked(0), Event::Answered { at: 0 }).0;
        assert!(live.up);
        assert!(!step(&live, Event::Ended { at: 5 }).0.up, "an end");
        assert!(
            !step(
                &live,
                Event::Back {
                    at: 5,
                    waiting: false
                }
            )
            .0
            .up,
            "a link back"
        );
        let back = step(
            &live,
            Event::Back {
                at: 5,
                waiting: false,
            },
        )
        .0;
        assert!(
            step(&back, Event::Read { at: 5 }).0.up,
            "read again after the link came back"
        );
        assert!(
            !step(&back, Event::Heard { at: 5 }).0.up,
            "a thread's push, not read, says nothing of the view"
        );
        let refused = step(&asked(0), Event::Refused { at: 0, gone: false }).0;
        assert!(!refused.up, "a refusal");
    }
}
