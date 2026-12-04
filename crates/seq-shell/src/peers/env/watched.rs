//! One watch's life on the watching side, the same for a computer's shell and for a thread open here: asked, answered,
//! pushed to, ended, its link down and back, let go for want of a sign of life. One pure step ([`step`]), no clock,
//! network or lock; [`super::Viewing`] calls it for each shell and thread and does the effects.

use super::{PROBE_MS, RETRY_MS};

/// Where one watch stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(super) struct Watched {
    pub watch: Option<u64>,
    /// Heard from since its link last came back: what its view says holds now (a shell's status is read only then).
    pub up: bool,
    pub retry_at: i64,
    /// After its link came back: when it is let go if nothing of it was heard ([`PROBE_MS`]).
    pub probe: Option<i64>,
}

/// What happens to a watch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Event {
    /// A pass at `at`: one with none asks when its retry is due.
    Tick { at: i64 },
    /// The ask went out under this id.
    Asked { id: u64 },
    /// Its answer came: a value (the caller reads it).
    Answered,
    /// Its answer came: refused or timed out. A thread waits [`RETRY_MS`] from now; a shell from when it asked.
    Refused { at: i64, wait: bool },
    /// Something came on it, read or not: a sign of life (a thread's push, before it is read).
    Heard,
    /// An item came on it and was read: what its view says holds now (a shell's push).
    Read,
    /// The computer watched ended it (restarted, or let it go): asked again at once.
    Ended { at: i64 },
    /// Its link dropped.
    Down,
    /// Its link came back. `waiting`: its watch still waits for its answer, so there is nothing to say again.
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
    /// What it showed live ends on screen; the threads' status is read again.
    Lost,
}

/// [`Watched`]'s one transition.
pub(super) fn step(w: &Watched, event: Event) -> (Watched, Vec<Effect>) {
    let mut n = *w;
    let mut fx = Vec::new();
    match event {
        Event::Tick { at } => {
            if n.watch.is_none() && at >= n.retry_at {
                n.retry_at = at + RETRY_MS;
                fx.push(Effect::Ask);
            }
        }
        Event::Asked { id } => n.watch = Some(id),
        Event::Answered => {
            n.probe = None;
            n.up = true;
        }
        Event::Refused { at, wait } => {
            n.probe = None;
            n.watch = None;
            if wait {
                n.retry_at = at + RETRY_MS;
            }
        }
        Event::Heard => n.probe = None,
        Event::Read => {
            n.up = true;
            n.probe = None;
        }
        Event::Ended { at } => {
            n.watch = None;
            n.retry_at = at;
            n.probe = None;
        }
        Event::Down => {
            n.up = false;
            n.probe = None;
        }
        Event::Back { at, waiting } => {
            n.retry_at = 0;
            n.probe = Some(at + PROBE_MS);
            if let Some(id) = n.watch.filter(|_| !waiting) {
                fx.push(Effect::Resend(id));
            }
        }
        Event::Probe { at } => {
            if n.probe.is_some_and(|p| at >= p) {
                n.probe = None;
                if let Some(id) = n.watch.take() {
                    n.retry_at = at;
                    fx.extend([Effect::Unwatch(id), Effect::Lost]);
                }
            }
        }
        Event::Close => {
            n.probe = None;
            if let Some(id) = n.watch.take() {
                fx.push(Effect::Unwatch(id));
            }
        }
        Event::Restart => n = Watched::default(),
    }
    (n, fx)
}

/// [`step`] in place: the watch moves on and the effects come back.
pub(super) fn go(w: &mut Watched, event: Event) -> Vec<Effect> {
    let (next, fx) = step(w, event);
    *w = next;
    fx
}
