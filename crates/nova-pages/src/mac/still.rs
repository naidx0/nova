//! The view of a page that may be asleep. The engine throws at nearly everything that such a one is told, so nobody gets the
//! view itself by just asking for it. There are three ways to it, and each says what becomes of a page that sleeps:
//!
//! - `Page::roused` wakes it, for what cannot wait: going somewhere, printing, saving, every press and key.
//! - `Page::if_awake` gives none, for what waits until it wakes (its size, its sound: `settles`) and for what is of no use then
//!   (to stop a load, to open a line).
//! - `Page::resumed` ends only the engine's own sleep, for the few that put it to sleep or to an end.
//!
//! What can be asked of it at any time stands here, one by one. The engine answers all of these itself, awake or asleep.

use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol};
use objc2::{DefinedClass, msg_send, sel};
use objc2_app_kit::NSView;
use objc2_foundation::{NSNumber, NSURL, ns_string};
use objc2_web_kit::{WKFullscreenState, WKMediaCaptureState, WKUserContentController, WKWebView, WKWebsiteDataStore};

use super::both::Page;
use super::pane::Tracking;
use super::view::Sheet;

/// Nobody but this file sees the view in it.
#[derive(Clone)]
pub struct Still(Retained<Sheet>);

// SAFETY, for all that is unsafe below: a live view on its own thread, asked for what it knows. What the system does not show
// in public is asked for by its name first.
impl Still {
    pub fn new(view: Retained<Sheet>) -> Self {
        Self(view)
    }

    pub fn is(&self, view: &WKWebView) -> bool {
        std::ptr::eq::<WKWebView>(&**self.0, view)
    }

    /// As a view among views: where it lies, how large it is, its window. Nothing of that is the engine's.
    pub fn seat(&self) -> &NSView {
        &self.0
    }

    /// For the engine itself, which wants to know whose view it is. What it would do with it for an extension, the ear does.
    pub fn lent(&self) -> Retained<WKWebView> {
        self.0.clone().into_super()
    }

    pub fn tracking(&self) -> &Tracking {
        self.0.ivars()
    }

    /// The page to come, as soon as it was asked for, by whomever.
    pub fn goes_to(&self) -> Option<String> {
        Some(unsafe { self.0.URL() }?.absoluteString()?.to_string())
    }

    /// The address of the page that one sees, not of one that is still to come. An older engine names the next page in its
    /// place.
    pub fn shows(&self) -> Option<String> {
        let url: Option<Retained<NSURL>> = unsafe {
            if self.0.respondsToSelector(sel!(_committedURL)) {
                msg_send![&*self.0, _committedURL]
            } else {
                self.0.URL()
            }
        };
        Some(url?.absoluteString()?.to_string())
    }

    pub fn title(&self) -> String {
        unsafe { self.0.title() }.map(|it| it.to_string()).unwrap_or_default()
    }

    /// Back, and forward.
    pub fn can_go(&self) -> [bool; 2] {
        unsafe { [self.0.canGoBack(), self.0.canGoForward()] }
    }

    pub fn loads(&self) -> bool {
        unsafe { self.0.isLoading() }
    }

    pub fn fills(&self) -> WKFullscreenState {
        unsafe { self.0.fullscreenState() }
    }

    /// In the small picture over other windows.
    pub fn in_small(&self) -> bool {
        self.0.respondsToSelector(sel!(_isPictureInPictureActive))
            && unsafe { msg_send![&*self.0, _isPictureInPictureActive] }
    }

    /// A call goes on also while one has silenced oneself.
    pub fn hears_or_sees(&self) -> bool {
        let used = unsafe { [self.0.cameraCaptureState(), self.0.microphoneCaptureState()] };
        used.iter().any(|it| *it != WKMediaCaptureState::None)
    }

    /// Whether it is to be heard now. Nothing where the engine does not say.
    pub fn plays(&self) -> Option<bool> {
        let says = self.0.respondsToSelector(sel!(_isPlayingAudio));
        says.then(|| unsafe { msg_send![&*self.0, _isPlayingAudio] })
    }

    pub fn page_zoom(&self) -> f64 {
        unsafe { self.0.pageZoom() }
    }

    /// Where it was, with the way back and forward, in the engine's own words.
    pub fn state(&self) -> Option<Retained<AnyObject>> {
        unsafe { self.0.interactionState() }
    }

    pub fn store(&self) -> Retained<WKWebsiteDataStore> {
        unsafe { self.0.configuration().websiteDataStore() }
    }

    /// What its documents get, and whom they tell.
    pub fn controller(&self) -> Retained<WKUserContentController> {
        unsafe { self.0.configuration().userContentController() }
    }

    /// The program that draws it.
    pub fn program(&self) -> Option<i32> {
        let says = self.0.respondsToSelector(sel!(_webProcessIdentifier));
        let id: libc::pid_t = says.then(|| unsafe { msg_send![&*self.0, _webProcessIdentifier] })?;
        (id > 0).then_some(id)
    }

    /// Whether the engine paints white below a site that says nothing of its ground.
    pub fn has_white(&self, on: bool) {
        let on = NSNumber::new_bool(on);
        unsafe { msg_send![&*self.0, setValue: &*on, forKey: ns_string!("drawsBackground")] }
    }

    /// As if somebody saw it, whatever lies over its window.
    pub fn counts_as_seen(&self, on: bool) {
        if !self.0.respondsToSelector(sel!(_setWindowOcclusionDetectionEnabled:)) {
            return;
        }
        let _: () = unsafe { msg_send![&*self.0, _setWindowOcclusionDetectionEnabled: !on] };
        // It only takes note of that. With this it looks again whether it can be seen.
        self.0.viewDidUnhide();
    }

    pub fn leaves_the_keyboard(&self, on: bool) {
        if self.0.respondsToSelector(sel!(_setShouldSuppressFirstResponderChanges:)) {
            let _: () = unsafe { msg_send![&*self.0, _setShouldSuppressFirstResponderChanges: on] };
        }
    }

    /// Asks the site whether it lets go of its document. The answer comes as if it closed itself, or as its question whether one
    /// wants to leave. False: nothing runs there that could be asked, or the engine does not know how.
    pub fn asks_its_site(&self) -> bool {
        if !self.0.respondsToSelector(sel!(_tryClose)) {
            return false;
        }
        let closed: bool = unsafe { msg_send![&*self.0, _tryClose] };
        !closed
    }

    /// The engine lets a page out of sight run on slowly. This stops it, or lets it go on.
    pub fn halt(&self, on: bool, done: impl Fn() + 'static) {
        let which = if on { sel!(_suspendPage:) } else { sel!(_resumePage:) };
        if !self.0.respondsToSelector(which) {
            return done();
        }
        let done = RcBlock::new(move |_: Bool| _ = super::safely(&done));
        unsafe {
            if on {
                let _: () = msg_send![&*self.0, _suspendPage: &*done];
            } else {
                let _: () = msg_send![&*self.0, _resumePage: &*done];
            }
        }
    }
}

impl Page {
    /// For everything that the engine is to do now.
    pub fn roused(self: &Rc<Self>) -> Option<Retained<Sheet>> {
        self.wake();
        self.rest();
        self.view().map(|view| view.0)
    }

    /// For what a page that sleeps need not hear, or hears when it wakes.
    pub fn if_awake(&self) -> Option<Retained<Sheet>> {
        self.view().filter(|_| self.asleep.get().is_none()).map(|view| view.0)
    }

    /// Ends the engine's own sleep and nothing else: for Nova the page sleeps on, or is about to be closed.
    pub fn resumed(&self) -> Option<Retained<Sheet>> {
        let view = self.view()?;
        if self.asleep.get().is_some() {
            view.halt(false, || {});
        }
        Some(view.0)
    }

    /// What was said to it while it slept.
    pub fn settles(&self, view: &Sheet) {
        // SAFETY: a live view on its own thread, and it knows the second one. The first bit there is the sound.
        unsafe {
            if view.pageZoom() != self.zoom.get() {
                view.setPageZoom(self.zoom.get());
            }
            if view.respondsToSelector(sel!(_setPageMuted:)) {
                let _: () = msg_send![view, _setPageMuted: usize::from(self.silent.get())];
            }
        }
    }
}
