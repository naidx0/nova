//! What a site means to end with the browser lasts: the person closes Nova, their tabs come back, and they never meant to sign
//! out. It gets its days when the last page that could renew it goes: see `both::any_renews`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Interface;

use super::Inner;
use super::both::{NOBODY, Timer, any_renews};
use super::page::ask_view;
use crate::signs::lasting;

/// To our own window: a view that was the last one may go now. Nothing closes one from inside its own answer.
pub const CLOSES: u32 = WM_APP + 4;
/// So long what a page that closed just now had asked for may still come.
const ON_ITS_WAY: Duration = Duration::from_millis(100);

/// The last view with the person's sign-ins stays until the engine was asked through it, and the engine can end with it.
pub struct Last {
    view: ICoreWebView2_11,
    controller: ICoreWebView2Controller3,
    done: bool,
}

impl Inner {
    /// It is offline until it goes, so nothing in it renews anything.
    pub fn closes_last(self: &Rc<Self>, view: &ICoreWebView2_11, controller: &ICoreWebView2Controller3) {
        // SAFETY: a live view on its own thread. One that sleeps answers nobody.
        let _ = unsafe { view.cast::<ICoreWebView2_3>().and_then(|view| view.Resume()) };
        let off = json!({ "offline": true, "latency": 0, "downloadThroughput": -1, "uploadThroughput": -1 });
        ask_view(view, "", "Network.emulateNetworkConditions", &off, Box::new(|_| {}));
        self.closing.borrow_mut().push(Last { view: view.clone(), controller: controller.clone(), done: false });
        self.timer(NOBODY, Timer::Kept, ON_ITS_WAY);
    }

    pub fn makes_last(self: &Rc<Self>) {
        let Some(view) = self.closing.borrow().last().map(|it| it.view.clone()) else { return };
        let its: Vec<_> = self.closing.borrow().iter().map(|it| it.controller.clone()).collect();
        let (up, to) = (Rc::downgrade(self), view.clone());
        let goes = move || {
            let Some(inner) = up.upgrade() else { return };
            let mut all = inner.closing.borrow_mut();
            all.iter_mut().filter(|it| its.contains(&it.controller)).for_each(|it| it.done = true);
            // SAFETY: a live window of our own.
            let _ = unsafe { PostMessageW(Some(inner.own), CLOSES, WPARAM(0), LPARAM(0)) };
        };
        let there = move |all: Result<Value, String>| {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |it| it.as_secs_f64());
            // One can have opened since it was asked.
            let all = if any_renews() { vec![] } else { lasting(&all.unwrap_or_default(), now) };
            let (open, goes) = (Cell::new(all.len() + 1), Cell::new(Some(goes)));
            let one = Rc::new(move || {
                open.set(open.get() - 1);
                if open.get() == 0 {
                    goes.take().into_iter().for_each(|goes| goes());
                }
            });
            // One by one: the engine takes none of a list in which it does not take one.
            for it in all {
                #[cfg(debug_assertions)]
                crate::writes_back(it["name"].as_str().unwrap_or_default(), it["value"].as_str().unwrap_or_default());
                let one = one.clone();
                ask_view(&to, "", "Network.setCookie", &it, Box::new(move |_| one()));
            }
            one();
        };
        ask_view(&view, "", "Network.getAllCookies", &json!({}), Box::new(there));
    }

    /// Those that were asked, or all.
    pub fn closes_those(&self, all: bool) {
        let goes: Vec<_> = self.closing.borrow_mut().extract_if(.., |it| all || it.done).collect();
        // SAFETY: live controllers on their own thread, or ones that say no.
        goes.iter().for_each(|it| drop(unsafe { it.controller.Close() }));
    }

    /// Nova closes, and its pages are closed. The engine answers in milliseconds, or never. Says with which word the program
    /// was told to end meanwhile.
    pub fn makes_last_now(&self) -> Option<i32> {
        let (mut quit, end) = (None, Instant::now() + Duration::from_secs(1));
        while !self.closing.borrow().is_empty() && Instant::now() < end {
            // SAFETY: the plain message loop of this thread. The window itself hears nothing any more: it is about to go.
            unsafe {
                let mut message = MSG::default();
                MsgWaitForMultipleObjects(None, false, 10, QS_ALLINPUT);
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    if message.message == WM_QUIT {
                        quit = Some(message.wParam.0 as i32);
                    } else if message.hwnd != self.window {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }
        }
        self.closes_those(true);
        quit
    }
}
