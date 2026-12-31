//! The Mac's own list of passwords, at the field that has the keyboard: what Edit, AutoFill, Passwords opens. The system asks
//! for its person, shows the list and writes the one they pick. Nova sees nothing of it. The list is a window of its own, so
//! no test lets it come so far.

use std::rc::Rc;
use std::time::Duration;

use objc2::{MainThreadMarker, sel};
use objc2_app_kit::NSApplication;
use objc2_foundation::NSObjectProtocol;

use super::both::{Page, Timer};
use crate::News;

/// The system knows the field a moment after it has the keyboard. Two presses within it are one.
const KNOWN: Duration = Duration::from_millis(150);

/// Whether this Mac has it. The line in the menu is grey over a page, so what it sends is sent here, and nobody answers for a
/// name that is not Nova's: where the system does not know it there is no key.
pub fn there() -> bool {
    MainThreadMarker::new().is_some_and(|main| {
        NSApplication::sharedApplication(main).respondsToSelector(sel!(_handleInsertFromPasswordsCommand:))
    })
}

impl Page {
    /// The field has the keyboard in the page, and the page gets it in the window.
    pub fn wants_list(self: &Rc<Self>) {
        self.focus();
        self.tell(News::Focus(true));
        if let Some(inner) = self.up.upgrade() {
            inner.timer(self.id, Timer::List, KNOWN);
        }
    }

    pub fn opens_list(&self) {
        let Some(inner) = self.up.upgrade().filter(|_| self.may_list()) else { return };
        if let Some(does) = &*inner.list.borrow() {
            return does();
        }
        self.with(|view| {
            let app = NSApplication::sharedApplication(inner.main);
            let has = view.window().is_some_and(|window| {
                let first = window.firstResponder();
                window.isKeyWindow() && first.is_some_and(|it| std::ptr::eq(&raw const *it, (&raw const *view).cast()))
            });
            if has && app.isActive() && there() {
                // SAFETY: the program answers to this name, as was just asked, and takes any sender.
                unsafe { app.sendAction_to_from(sel!(_handleInsertFromPasswordsCommand:), Some(&app), None) };
            }
        });
    }
}
