//! What a site may only do when the person lets it: the microphone, the camera, where one is. In a window that draws its
//! pages itself the engine shows no question of its own, and a page would wait for ever.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::{Interface, Result};

use super::Pages;
use super::both::{Page, Timer};
use super::page::{ask, read};
use crate::{May, News, Profile, Wish, origin_of};

/// One question of a page, and what waits for its answer.
pub struct Asked {
    origin: String,
    what: May,
    args: ICoreWebView2PermissionRequestedEventArgs,
    wait: ICoreWebView2Deferral,
}

impl Asked {
    fn is(&self, one: &(String, May)) -> bool {
        self.origin == one.0 && self.what == one.1
    }

    fn answer(&self, yes: bool) {
        let state = if yes { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DENY };
        // SAFETY: the engine waits for exactly this.
        unsafe {
            let _ = self.args.SetState(state);
            let _ = self.wait.Complete();
        }
    }
}

fn may(kind: COREWEBVIEW2_PERMISSION_KIND) -> Option<May> {
    Some(match kind {
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => May::Hear,
        COREWEBVIEW2_PERMISSION_KIND_CAMERA => May::See,
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => May::Place,
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => May::Notify,
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => May::ReadCopied,
        COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE => May::WriteFiles,
        COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS => May::ManyFiles,
        COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES => May::Instruments,
        _ => return None,
    })
}

impl Pages {
    /// Gives a site a yes without a question, or takes one back. The engine takes it back and lets the microphone run on
    /// all the same, by both of its ways, so the program of each page that has this yes ends, and the page loads again.
    pub fn lets(&self, origin: &str, what: May, yes: bool) {
        let one = (origin.to_owned(), what);
        self.0.allowed.borrow_mut().retain(|it| *it != one);
        if yes {
            return self.0.allowed.borrow_mut().push(one);
        }
        let pages = self.0.pages.borrow().clone();
        for page in pages.into_iter().filter(|it| it.given.borrow().contains(&one)) {
            // Its way back and where one was reading, if it says so in this time. One that says nothing ends too.
            page.keep(|_| {});
            self.0.timer(page.id, Timer::Ends, Duration::from_millis(100));
        }
    }
}

impl Page {
    pub fn wants(self: &Rc<Self>, args: &ICoreWebView2PermissionRequestedEventArgs) -> Result<()> {
        // SAFETY: the engine passes live objects on this thread.
        unsafe {
            let kind = ask(|k| args.PermissionKind(k));
            if let Ok(args) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                // The engine would keep it for good, where nobody finds it again.
                args.SetSavesInProfile(false)?;
            }
            // Whether a video starts by itself is no question for a person.
            if kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY {
                return Ok(());
            }
            let origin = origin_of(&read(|p| args.Uri(p))).filter(|_| self.keeps_a_yes() || self.placed());
            let (Some(origin), Some(what), Some(inner)) = (origin, may(kind), self.up.upgrade()) else {
                return args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
            };
            let one = (origin, what);
            if self.keeps_a_yes() && inner.allowed.borrow().contains(&one) {
                args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
                self.lets_it(|all| all.push(one));
                return Ok(());
            }
            if self.refused.borrow().contains(&one) {
                return args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
            }
            let (origin, what) = one;
            let wait = args.GetDeferral()?;
            self.wishes.borrow_mut().push(Asked { origin, what, args: args.clone(), wait });
        }
        if self.wishes.borrow().len() == 1 {
            self.wishes_now();
        }
        Ok(())
    }

    /// A page of the person: what they allow holds for the site. One that an agent has asks when it stands before the
    /// person, and their yes is for that page alone, so that no agent has a microphone that nobody sees.
    fn keeps_a_yes(&self) -> bool {
        self.profile == Profile::Mine && !self.lent()
    }

    /// The person's answer to the first that waits, and to every other that asks the same.
    pub fn allow(&self, yes: bool) {
        let Some(one) = self.wishes.borrow().first().map(|it| (it.origin.clone(), it.what)) else { return };
        let (same, rest): (Vec<_>, Vec<_>) = self.wishes.take().into_iter().partition(|it| it.is(&one));
        *self.wishes.borrow_mut() = rest;
        if yes {
            if let Some(inner) = self.up.upgrade().filter(|_| self.keeps_a_yes()) {
                inner.allowed.borrow_mut().push(one.clone());
            }
            self.lets_it(|all| all.push(one));
        } else {
            self.refused.borrow_mut().push(one);
        }
        same.iter().for_each(|it| it.answer(yes));
        self.wishes_now();
    }

    /// Another document stands there, or none: it may ask again, and does not listen.
    pub fn forgets_wishes(&self) {
        self.refused.take();
        self.no_wishes();
        self.lets_it(Vec::clear);
    }

    /// Nobody is there to answer any more.
    pub fn no_wishes(&self) {
        let all = self.wishes.take();
        all.iter().for_each(|it| it.answer(false));
        if !all.is_empty() {
            self.wishes_now();
        }
    }

    /// Who listens or looks here. The page does not fall asleep in the middle of a call either.
    pub fn listens(&self) -> Vec<(String, May)> {
        let all = self.given.borrow();
        let all: BTreeSet<_> = all.iter().filter(|it| matches!(it.1, May::Hear | May::See)).cloned().collect();
        all.into_iter().collect()
    }

    fn lets_it(&self, does: impl FnOnce(&mut Vec<(String, May)>)) {
        let before = self.listens();
        does(&mut self.given.borrow_mut());
        let now = self.listens();
        if now != before {
            self.tell(News::Listens(now));
        }
    }

    fn wishes_now(&self) {
        let first = self.wishes.borrow().first().map(|it| Wish { origin: it.origin.clone(), what: it.what });
        self.tell(News::Wishes(first));
    }
}
