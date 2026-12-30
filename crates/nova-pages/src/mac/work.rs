//! How the main thread hears of the jobs, and what a page needs while an agent has it.

use std::rc::{Rc, Weak};
use std::sync::Arc;

use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::runtime::NSObjectProtocol;
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};

use super::both::Page;
use super::view::Away;
use super::{Inner, safely};
use crate::{Holder, News, OUT_OF_SIGHT};

/// Calls the main thread to the jobs, from any thread.
pub fn bell(inner: Weak<Inner>, main: MainThreadMarker) -> impl Fn() + Send + Sync + 'static {
    let inner = Arc::new(MainThreadBound::new(inner, main));
    move || {
        let inner = inner.clone();
        DispatchQueue::main().exec_async(move || {
            let inner = MainThreadMarker::new().and_then(|main| inner.get(main).upgrade());
            while let Some((inner, job)) = inner.as_ref().and_then(|inner| Some((inner, inner.jobs.next()?))) {
                safely(|| inner.work(job));
            }
        });
    }
}

impl Inner {
    pub fn held(self: &Rc<Self>, page: &Rc<Page>, holder: Holder) {
        self.lend(page, page.lent());
        if page.lent() {
            page.no_places();
        }
        self.tell(page.id, News::Held(holder));
    }

    /// The engine draws nothing and slows all clocks of a page that nobody can see. An agent's has to go on, also behind
    /// other windows and in the window that is never shown. And it takes the keyboard for a page that wants it, which an
    /// agent's may not take from the person.
    pub fn lend(&self, page: &Page, on: bool) {
        let Some(view) = page.view() else { return };
        page.counts_as_seen(on);
        if view.respondsToSelector(sel!(_setShouldSuppressFirstResponderChanges:)) {
            // SAFETY: as above.
            unsafe {
                let _: () = msg_send![&*view, _setShouldSuppressFirstResponderChanges: on];
            }
        }
        let away = on && !page.placed();
        if away == page.away_in.borrow().is_some() {
            return;
        }
        let old = page.away_in.take();
        if away {
            let (wide, high) = OUT_OF_SIGHT;
            let far = CGPoint { x: -30000.0, y: -30000.0 };
            let window =
                Away::new(CGRect { origin: far, size: CGSize { width: wide.into(), height: high.into() } }, self.main);
            window.orderBack(None);
            *page.away_in.borrow_mut() = Some(window.clone());
            page.sit();
            window.makeFirstResponder(Some(&view));
        } else {
            page.sit();
        }
        old.iter().for_each(|window| window.close());
    }
}

impl Page {
    pub fn counts_as_seen(&self, on: bool) {
        let Some(view) = self.view().filter(|it| it.respondsToSelector(sel!(_setWindowOcclusionDetectionEnabled:)))
        else {
            return;
        };
        // SAFETY: the view knows it, and it wants yes or no.
        unsafe {
            let _: () = msg_send![&*view, _setWindowOcclusionDetectionEnabled: !on];
        }
        // It only takes note of that. With this it looks again whether it can be seen.
        view.viewDidUnhide();
    }
}
