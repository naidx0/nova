//! The line to a site before anybody goes there. This engine has no call for that, but it opens one as soon as a page sets out
//! for a site. So a page that nobody sees sets out, and is told here that there is nothing: the site is asked for nothing, and
//! as the page never arrives, nowhere is it written down.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};
use windows::core::{HSTRING, Interface, Result, w};

use super::page::profile_name;
use super::{Engine, Inner};
use crate::Profile;

/// Pages are counted from one, so their timers have other numbers.
pub const ENDS: usize = 0;
/// The engine lets go of a line that nobody used somewhat sooner, so it is not needed for longer.
const STAYS: u32 = 30_000;

#[derive(Default)]
pub struct Ahead {
    controller: RefCell<Option<ICoreWebView2Controller>>,
    /// It is being made, or on its way.
    busy: Cell<bool>,
    /// It could not set out, and is closed in a moment. Until then nobody waits for it.
    failed: Cell<bool>,
    next: RefCell<VecDeque<String>>,
}

impl Inner {
    /// `site` has no more than `https://example.com`.
    pub fn line_to(self: &Rc<Self>, site: &str) {
        let engine = match &*self.engine.borrow() {
            Engine::On(engine) => engine.clone(),
            _ => return,
        };
        if self.ahead.failed.get() {
            return;
        }
        self.ahead.next.borrow_mut().push_back(site.into());
        // SAFETY: a timer on our own window; it goes with it.
        unsafe { SetTimer(Some(self.own), ENDS, STAYS, None) };
        if self.ahead.busy.get() {
            return;
        }
        self.ahead.busy.set(true);
        if self.ahead.controller.borrow().is_some() {
            return self.says_next();
        }
        let up = Rc::downgrade(self);
        let made = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |result, by| {
            let by: ICoreWebView2Controller =
                result.and_then(|()| by.ok_or_else(windows::core::Error::empty))?.cast()?;
            let Some(inner) = up.upgrade().filter(|inner| inner.ahead.busy.get()) else {
                // SAFETY: a live controller on its own thread.
                return unsafe { by.Close() };
            };
            // SAFETY: as above.
            match unsafe { inner.answers_all(&by) } {
                Ok(()) => {
                    inner.ahead.controller.replace(Some(by));
                    inner.says_next();
                }
                Err(_) => inner.no_lines(),
            }
            Ok(())
        }));
        // SAFETY: the engine lives on this thread.
        let asked = unsafe {
            engine.CreateCoreWebView2ControllerOptions().and_then(|options| {
                options.SetProfileName(&HSTRING::from(profile_name(Profile::Mine)))?;
                engine.CreateCoreWebView2CompositionControllerWithOptions(self.own, &options, &made)
            })
        };
        if asked.is_err() {
            self.no_lines();
        }
    }

    /// Nothing of that page ever leaves this computer, nor does it wake what the site left here to answer for it.
    ///
    /// SAFETY: `by` has to be a live controller of this thread.
    unsafe fn answers_all(self: &Rc<Self>, by: &ICoreWebView2Controller) -> Result<()> {
        // SAFETY: the engine calls both on this thread and drops them with the page.
        unsafe {
            let view = by.CoreWebView2()?;
            by.SetIsVisible(false)?;
            view.Settings()?.SetIsScriptEnabled(false)?;
            view.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
            let up = Rc::downgrade(self);
            let answers = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let (Some(inner), Some(args)) = (up.upgrade(), args) else { return Ok(()) };
                let engine = match &*inner.engine.borrow() {
                    Engine::On(engine) => engine.clone(),
                    _ => return Ok(()),
                };
                args.SetResponse(&engine.CreateWebResourceResponse(None, 204, w!("No Content"), w!(""))?)
            }));
            view.add_WebResourceRequested(&answers, &mut 0)?;
            let up = Rc::downgrade(self);
            let there = NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                if let Some(inner) = up.upgrade() {
                    inner.ahead.next.borrow_mut().pop_front();
                    inner.says_next();
                }
                Ok(())
            }));
            view.add_NavigationCompleted(&there, &mut 0)?;
            for (what, how) in
                [(w!("Network.enable"), w!("{}")), (w!("Network.setBypassServiceWorker"), w!("{\"bypass\":true}"))]
            {
                view.CallDevToolsProtocolMethod(what, how, None)?;
            }
            Ok(())
        }
    }

    fn says_next(&self) {
        let next = self.ahead.next.borrow().front().cloned();
        self.ahead.busy.set(next.is_some());
        let (Some(site), Some(by)) = (next, self.ahead.controller.borrow().clone()) else { return };
        // SAFETY: a live controller on its own thread, and a timer on our own window. That page may be the one that tells us
        // something now, so it is closed a moment later.
        unsafe {
            if by.CoreWebView2().and_then(|view| view.Navigate(&HSTRING::from(site))).is_err() {
                self.ahead.failed.set(true);
                SetTimer(Some(self.own), ENDS, 0, None);
            }
        }
    }

    pub fn no_lines(&self) {
        // SAFETY: as above; stopping a timer that is not there does nothing.
        unsafe {
            let _ = KillTimer(Some(self.own), ENDS);
            self.ahead.controller.take().into_iter().for_each(|by| _ = by.Close());
        }
        self.ahead.busy.set(false);
        self.ahead.failed.set(false);
        self.ahead.next.borrow_mut().clear();
    }
}
