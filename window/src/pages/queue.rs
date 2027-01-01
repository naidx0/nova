//! Many pages that are to load at once come one after the other: what is in front first, then what else is in sight, then
//! what agents have. Each of them says from the start that it loads.

use nova_desk::View;
use nova_model::ThingId;

use super::{Page, page, seen, web};
use crate::nova::{Nova, now};

/// So many load at once.
const MOST: usize = 2;
/// One that did not come after so many seconds holds up nobody any more.
const LONG: f64 = 4.0;
/// Who goes on from one tab to the next within this time flips through them, and what they pass does not load.
const FLIPS: f64 = 0.4;
/// So long they stay on one that they mean.
const STAYS: f64 = 0.2;
/// For so long after it was made a page is one that somebody opens, in milliseconds.
const NEW: i64 = 2_000;

#[derive(Default)]
pub(super) struct Queue {
    front: Option<View>,
    /// Since when that is in front.
    since: f64,
    /// Until when nobody knows whether they mean it.
    until: f64,
}

/// Before each picture: where the person went.
pub(super) fn looks(nova: &mut Nova) {
    let (clock, front) = (nova.clock, Some(nova.desk.front()));
    let was = &seen(nova).queue;
    if was.front != front {
        // An empty tab is none that somebody passes: what comes in its place is what they typed there.
        let flips = matches!(was.front, Some(View::Thing(_))) && clock - was.since < FLIPS;
        web(nova).queue = Queue { front, since: clock, until: if flips { clock + STAYS } else { clock } };
    }
}

/// Until when one that loads holds up the others.
fn holds(page: &Page) -> Option<f64> {
    page.begun.filter(|_| page.loading && page.trouble.is_none()).map(|at| at + LONG)
}

/// It was opened just now, so somebody wants it, however quickly they came there.
fn is_new(nova: &Nova, thing: ThingId) -> bool {
    nova.desk.thing(thing).is_none_or(|it| now() - it.made < NEW)
}

/// Whether this one waits still, and until when at most. `front`: it is in front of the person. `sight`: they see it.
pub(super) fn waits(nova: &Nova, thing: ThingId, front: bool, sight: bool) -> Option<f64> {
    let (clock, web) = (nova.clock, seen(nova));
    if page(nova, thing).is_some_and(|it| it.begun.is_some()) {
        return None;
    }
    if sight && clock < web.queue.until && !is_new(nova, thing) {
        return Some(web.queue.until);
    }
    let mut all: Vec<_> = web.open.values().filter_map(holds).filter(|until| *until > clock).collect();
    all.sort_by(f64::total_cmp);
    // Who looks at it waits for none that is out of sight.
    (!front && all.len() >= MOST).then(|| all[all.len() - MOST])
}
