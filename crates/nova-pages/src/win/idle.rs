//! The person's next page is made ahead, and with it runs the whole engine. When no page was open for ten minutes both go,
//! until something leads to a page again.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use super::both::{Page, Timer, all_pages};
use super::{Engine, Inner};
use crate::{PageId, Pages};

const IDLE: Duration = Duration::from_secs(600);
const AGAIN: Duration = Duration::from_secs(2);

pub struct Idle {
    after: Cell<Duration>,
    /// A tab has a page.
    stays: Cell<bool>,
    /// This empty page made last what would go with the engine.
    kept: Cell<Option<PageId>>,
    /// It went, and nobody asked yet.
    went: Cell<bool>,
}

impl Default for Idle {
    fn default() -> Self {
        Self { after: Cell::new(IDLE), stays: Cell::default(), kept: Cell::default(), went: Cell::default() }
    }
}

impl Pages {
    /// Whether a tab has a page, also one that is not loaded.
    pub fn stays_ready(&self, on: bool) {
        if self.0.idle.stays.replace(on) != on {
            looks();
        }
    }

    /// Whether the empty page went since this was asked last.
    pub fn went_idle(&self) -> bool {
        self.0.idle.went.take()
    }

    /// How long that takes, for the tests.
    pub fn idle_after(&self, time: Duration) {
        self.0.idle.after.set(time);
        looks();
    }
}

/// A page came or went, in any window. From the moment on when only empty ones are there the time runs. A page that was
/// closed and still brings something down is there.
pub fn looks() {
    let all = all_pages();
    let ready = |page: &Rc<Page>| page.up.upgrade().filter(|inner| inner.spare.get() == Some(page.id));
    let idle = all.iter().all(|page| ready(page).is_some_and(|inner| inner.may_idle()));
    for page in all {
        let Some(inner) = page.up.upgrade() else { continue };
        let runs = inner.rings.borrow().iter().any(|it| (it.0, it.1) == (page.id, Timer::Idle));
        if idle && !runs {
            inner.timer(page.id, Timer::Idle, inner.idle.after.get());
        } else if !idle && runs {
            inner.stop_timer(page.id, Timer::Idle);
        }
    }
}

impl Inner {
    /// An extension works on without a page, and whoever unlocked one would have to do it again.
    fn may_idle(&self) -> bool {
        !self.idle.stays.get() && self.extensions.on.borrow().is_empty()
    }

    /// The time is over. What a site keeps only until the engine ends lasts, as when Nova is closed.
    pub fn idles(self: &Rc<Self>, page: &Rc<Page>) {
        if self.spare.get() != Some(page.id) || !self.may_idle() {
            return;
        }
        if self.idle.kept.get() == Some(page.id) {
            return self.goes_idle(page.id);
        }
        // An engine that does not answer is asked again, so also one that only begins.
        self.timer(page.id, Timer::Idle, self.idle.after.get().max(AGAIN));
        // One that sleeps answers nobody.
        page.wake();
        let (up, id) = (Rc::downgrade(self), page.id);
        page.all_lasts(move || {
            // This is the engine's own answer to that page, so it cannot be closed here.
            if let Some(inner) = up.upgrade().filter(|it| it.spare.get() == Some(id)) {
                inner.idle.kept.set(Some(id));
                inner.timer(id, Timer::Idle, Duration::ZERO);
            }
        });
    }

    fn goes_idle(self: &Rc<Self>, id: PageId) {
        self.spare.set(None);
        self.no_lines();
        self.extensions_die();
        self.close(id);
        // The next page looks first whether the old engine let go of the sign-ins.
        *self.engine.borrow_mut() = Engine::Off;
        self.up.take();
        self.idle.went.set(true);
    }
}
