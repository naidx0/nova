//! What the engine has of the person's sites: a copy of each that goes with the engine stands beside it, and comes back into
//! a new one. See `signs::stand_by`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Interface;

use super::Inner;
use super::both::Page;
use super::page::ask_view as ask;
use crate::Profile;
use crate::signs::{ASIDE, Does, KEEPS, KNOWN, LASTS, Stands, TURNS, list_of, stand_by};

/// To our own window: a view that was the last one may go now. Nothing closes one from inside its own answer.
pub const CLOSES: u32 = WM_APP + 4;

impl Page {
    /// A site can have given something that goes with the engine.
    pub fn lasts(&self) {
        if self.uses() == Profile::Mine {
            self.stands_by(|| {});
        }
    }

    pub fn stands_by(&self, done: impl FnOnce() + 'static) {
        match self.view() {
            Some(view) => stands_by(&view, false, done),
            None => done(),
        }
    }
}

impl Inner {
    /// The last view with the person's sign-ins. With it the engine can end, and what it has then is what comes back: so
    /// nothing may renew one any more, and it is looked at once more before the view goes.
    pub fn closes_last(self: &Rc<Self>, view: &ICoreWebView2_11, controller: &ICoreWebView2Controller3) {
        self.closing.borrow_mut().push((controller.clone(), false));
        // SAFETY: a live view on its own thread. One that sleeps answers nobody.
        let _ = unsafe { view.cast::<ICoreWebView2_3>().and_then(|view| view.Resume()) };
        let off = json!({ "offline": true, "latency": 0, "downloadThroughput": -1, "uploadThroughput": -1 });
        ask(view, "", "Network.emulateNetworkConditions", &off, Box::new(|_| {}));
        let (again, controller, up) = (view.clone(), controller.clone(), Rc::downgrade(self));
        let goes = move || {
            let Some(inner) = up.upgrade() else { return };
            inner.closing.borrow_mut().iter_mut().filter(|it| it.0 == controller).for_each(|it| it.1 = true);
            // SAFETY: a live window of our own.
            let _ = unsafe { PostMessageW(Some(inner.own), CLOSES, WPARAM(0), LPARAM(0)) };
        };
        // Twice: what a page that closed just now had asked for can still come behind the first.
        stands_by(view, true, move || stands_by(&again, true, goes));
    }

    /// Those that were looked at, or all.
    pub fn closes_those(&self, all: bool) {
        let goes: Vec<_> = self.closing.borrow_mut().extract_if(.., |it| all || it.1).collect();
        // SAFETY: live controllers on their own thread, or ones that say no.
        goes.iter().for_each(|it| drop(unsafe { it.0.Close() }));
    }

    /// Nova closes, and what a site renewed a moment ago is to last too. The engine answers in milliseconds, or never. Says
    /// with which word the program was told to end meanwhile.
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

fn stands_by(view: &ICoreWebView2_11, last: bool, done: impl FnOnce() + 'static) {
    let to = view.clone();
    let there = move |all: Result<Value, String>| {
        // Without an answer nobody knows what is there, and nothing is done about it.
        let Ok(all) = all else { return done() };
        let all: Vec<_> = list_of(&all).collect();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |it| it.as_secs_f64());
        let does = stand_by(&all.iter().map(|it| stands(it)).collect::<Vec<_>>(), now as i64, last);
        let (open, done) = (Cell::new(does.len() + 1), Cell::new(Some(done)));
        let one = Rc::new(move || {
            open.set(open.get() - 1);
            if open.get() == 0 {
                done.take().into_iter().for_each(|done| done());
            }
        });
        for what in does {
            let (method, which) = match what {
                Does::Goes(at) => ("Network.deleteCookies", goes(all[at])),
                Does::Copies(at, before) => {
                    let [name, path] = ["name", "path"].map(|it| all[at][it].as_str().unwrap_or_default());
                    let (name, path) = (format!("{before}{name}"), format!("{ASIDE}{path}"));
                    ("Network.setCookie", as_it_is(all[at], &name, &path, Some(now + LASTS)))
                }
                Does::Back(at) => {
                    let [name, path] = ["name", "path"].map(|it| all[at][it].as_str().unwrap_or_default());
                    let name = [KEEPS, TURNS].into_iter().find_map(|before| name.strip_prefix(before)).unwrap_or(name);
                    #[cfg(debug_assertions)]
                    crate::writes_back(name, all[at]["value"].as_str().unwrap_or_default());
                    let path = path.strip_prefix(ASIDE).unwrap_or(path);
                    ("Network.setCookie", as_it_is(all[at], name, path, None))
                }
                Does::Knows => {
                    let known = json!({ "name": "here", "value": "1", "url": format!("https://{KNOWN}/") });
                    ("Network.setCookie", known)
                }
            };
            let one = one.clone();
            ask(&to, "", method, &which, Box::new(move |_| one()));
        }
        one();
    };
    ask(view, "", "Network.getAllCookies", &json!({}), Box::new(there));
}

fn stands(it: &Value) -> Stands {
    let words = |what: &str| it[what].as_str().unwrap_or_default().to_owned();
    Stands {
        host: words("domain"),
        path: words("path"),
        name: words("name"),
        around: it.get("partitionKey").map(Value::to_string).unwrap_or_default(),
        value: words("value"),
        ends: it["expires"].as_f64().filter(|_| it["session"] != true).map(|ends| ends as i64),
    }
}

fn goes(it: &Value) -> Value {
    let mut which = json!({ "name": it["name"], "domain": it["domain"], "path": it["path"] });
    if let Some(around) = it.get("partitionKey") {
        which["partitionKey"] = around.clone();
    }
    which
}

/// The same with another name and place, and with days or without.
fn as_it_is(it: &Value, name: &str, path: &str, ends: Option<f64>) -> Value {
    let mut new = it.clone();
    let Some(its) = new.as_object_mut() else { return new };
    for gone in ["size", "session", "sameParty", "expires", "partitionKeyOpaque"] {
        its.remove(gone);
    }
    // Without a dot it belongs to this one host, and the engine takes that only from an address.
    let host = it["domain"].as_str().unwrap_or_default();
    if !host.starts_with('.') {
        let safe = it["secure"] == true || it["sourceScheme"] == "Secure";
        its.remove("domain");
        its.insert("url".into(), json!(format!("http{}://{host}/", if safe { "s" } else { "" })));
    }
    its.insert("name".into(), json!(name));
    its.insert("path".into(), json!(path));
    if let Some(ends) = ends {
        its.insert("expires".into(), json!(ends.round()));
    }
    new
}
