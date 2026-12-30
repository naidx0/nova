//! Extensions of Chrome, with one that is made up here: it writes into every page what its other half says.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use nova_pages::extension::{Extension, unpack};
use nova_pages::*;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{class, sel};
use objc2_app_kit::{NSEventType, NSPopover, NSPopoverDidCloseNotification, NSView};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSNotification, NSNotificationCenter, NSUInteger};
use objc2_web_kit::WKWebView;

use crate::keys::KEYS;
use crate::site::Touch;
use crate::world::{ACCOUNT, Data, Room, World};

pub const ALL: &[(&str, fn())] = &[
    (
        "an_extension_works_in_the_persons_pages_and_never_in_an_agents",
        an_extension_works_in_the_persons_pages_and_never_in_an_agents,
    ),
    (
        "an_extension_opens_its_window_at_the_page_and_pages_beside_it",
        an_extension_opens_its_window_at_the_page_and_pages_beside_it,
    ),
    ("a_password_manager_fills_in_when_the_person_presses", a_password_manager_fills_in_when_the_person_presses),
    ("an_extension_sends_a_tab_somewhere_that_sleeps", an_extension_sends_a_tab_somewhere_that_sleeps),
    ("what_an_extension_keeps_out_stays_out_after_a_file_too", what_an_extension_keeps_out_stays_out_after_a_file_too),
    ("an_extension_is_off_on_the_one_site_where_i_said_so", an_extension_is_off_on_the_one_site_where_i_said_so),
    (KEEPS, what_an_extension_keeps_lasts_until_it_is_removed),
    (
        "an_extension_that_cannot_start_says_so_and_no_page_waits_for_it",
        an_extension_that_cannot_start_says_so_and_no_page_waits_for_it,
    ),
];

/// It counts on what the engine of a Mac does not have, as many do: `docs/proof/extensions.md`.
const FILES: [(&str, &str); 7] = [
    (
        "manifest.json",
        r#"{ // Ours.
        "manifest_version": 3, "name": "__MSG_title__", "default_locale": "en", "version": "1.2",
        "permissions": ["storage", "tabs", "scripting", "webNavigation", "bookmarks", "declarativeNetRequest"], "host_permissions": ["<all_urls>"],
        "background": { "service_worker": "back.js" },
        "content_scripts": [{ "matches": ["<all_urls>"], "js": ["in.js"], "run_at": "document_start" }],
        "declarative_net_request": { "rule_resources": [{ "id": "out", "enabled": true, "path": "out.json" }] },
        "action": { "default_popup": "small.html" } }"#,
    ),
    (
        "out.json",
        r#"[{ "id": 1, "priority": 1, "action": { "type": "block" }, "condition": { "urlFilter": "/words?ad" } }]"#,
    ),
    ("_locales/en/messages.json", r#"{ "Title": { "message": "Paper Hat" } }"#),
    (
        "back.js",
        "chrome.webNavigation.onHistoryStateUpdated.addListener(() => {});
        const isolated = chrome.scripting.ExecutionWorld.ISOLATED;
        chrome.runtime.onMessage.addListener((what, from, say) => {
          (async () => {
            const { times = 0 } = await chrome.storage.local.get();
            await chrome.storage.local.set({ times: times + 1 });
            say([times, isolated, navigator.userAgent.match(/\\w+\\/143/)?.[0]].join(' '));
          })();
          return true;
        });",
    ),
    ("in.js", "chrome.runtime.sendMessage('who').then((said) => { document.documentElement.dataset.hat = said; });"),
    (
        "small.html",
        "<!doctype html><html><head><title>small</title></head><body><script src='small.js'></script></body></html>",
    ),
    (
        "small.js",
        "chrome.tabs.query({ active: true, currentWindow: true }).then(async ([tab]) => {
          const all = await chrome.tabs.query({});
          document.body.textContent = tab.title + ' of ' + all.length;
        });",
    ),
];

fn made(at: &Path) -> PathBuf {
    let folder = at.join("hat");
    for (name, words) in FILES {
        let file = folder.join(name);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
        std::fs::write(file, words).expect("a file");
    }
    folder
}

/// As the window adds it: unpacked into the folder of Nova, and on.
fn added(data: &Path) -> (Extension, Vec<(String, PathBuf)>) {
    let to = data.join("extensions/paper-hat");
    std::fs::create_dir_all(data.join("extensions")).expect("a folder");
    let mut it = unpack(&made(data), &to).expect("one that can be read");
    it.key = "paper-hat".into();
    let on = vec![(it.key.clone(), to)];
    (it, on)
}

fn on(w: &World, all: &[(String, PathBuf)]) {
    w.pages.extensions(all, |key| panic!("{key} does not start"));
}

fn seat(w: &World, page: PageId) -> Room {
    let room = Room::new(w, [0.0, 0.0, 1000.0, 800.0]);
    w.pages.place(page, room.place());
    room
}

/// What the extension wrote into the page.
fn hat(w: &World, room: &Room) -> String {
    w.js(room, "document.documentElement.dataset.hat")
}

fn wears(w: &World, room: &Room) -> String {
    w.until("the extension to write", || hat(w, room) != "undefined");
    hat(w, room)
}

/// One that was just added begins to listen a moment after its scripts come into pages, as in Chrome.
fn begins(w: &World, page: PageId, room: &Room) -> String {
    w.until("the extension to begin", || {
        (0..10).any(|_| {
            w.wait(Duration::from_millis(200));
            hat(w, room) != "undefined"
        }) || {
            w.pages.reload(page);
            false
        }
    });
    hat(w, room)
}

fn an_extension_works_in_the_persons_pages_and_never_in_an_agents() {
    let data = Data::new();
    let w = World::with_keyboard(data.path());
    let (it, all) = added(data.path());
    assert_eq!(it.name, "Paper Hat");
    on(&w, &all);
    let page = w.open_as(Profile::Mine, "/count");
    let room = seat(&w, page);
    assert_eq!(begins(&w, page, &room), "0 ISOLATED Chrome/143");
    assert!(!w.js(&room, "navigator.userAgent").contains("Chrome"), "no site hears that name");

    // A page of an agent has none, also where it is signed in as the person.
    let site = format!("127.0.0.1:{}", w.site.port);
    for open in [false, true] {
        w.pages.sites(vec![(site_of(&format!("http://{site}/")).expect("a site"), open)]);
        let its = w.open("/count");
        let theirs = seat(&w, its);
        w.wait(Duration::from_millis(600));
        assert_eq!(hat(&w, &theirs), "undefined", "as the person: {open}");
    }
    assert_eq!(ACCOUNT, Profile::Account(Uuid::from_u128(1)));
    // And an agent never gets to one that has.
    let ended: Rc<RefCell<Option<Answer>>> = Rc::default();
    let into = ended.clone();
    let ask = Ask { by: w.agent, want: Want::Look { all: true, picture: true }, limit: Duration::from_secs(5) };
    w.pages.ask(page, ask, move |answer| *into.borrow_mut() = Some(answer));
    let answer = ended.take().expect("no, at once");
    assert_eq!((answer.end, &*answer.text, answer.pictures.len()), (End::Failed, "This page is the person's own.", 0));

    // Off: the next page is as it was made.
    on(&w, &[]);
    let plain = w.open_as(Profile::Mine, "/count");
    let plain = seat(&w, plain);
    w.wait(Duration::from_millis(600));
    assert_eq!(hat(&w, &plain), "undefined");
}

thread_local! { static SHOWN: RefCell<Vec<(Retained<NSPopover>, Retained<NSView>)>> = const { RefCell::new(vec![]) }; }

/// From here on no small window comes up on this computer; it is told where it would.
fn no_window_comes_up() {
    extern "C-unwind" fn shown(it: &NSPopover, _: Sel, _: CGRect, at: &NSView, _: NSUInteger) {
        use objc2::Message;
        SHOWN.with_borrow_mut(|all| all.push((it.retain(), at.retain())));
    }
    let show = class!(NSPopover).instance_method(sel!(showRelativeToRect:ofView:preferredEdge:)).expect("the way up");
    type Shown = extern "C-unwind" fn(&NSPopover, Sel, CGRect, &NSView, NSUInteger);
    // SAFETY: the same shape as the method that it stands for, in this process alone.
    unsafe { show.set_implementation(std::mem::transmute::<Shown, Imp>(shown)) };
}

/// The person pressed beside it. It never came up, so the system tells neither the window itself nor all others.
fn closed(window: &NSPopover) {
    // SAFETY: a name of the system's and a live object, whose class listens to that.
    unsafe {
        let gone = NSNotification::notificationWithName_object(NSPopoverDidCloseNotification, Some(window));
        let _: () = objc2::msg_send![window, popoverDidClose: &*gone];
        NSNotificationCenter::defaultCenter().postNotification(&gone);
    }
}

/// The page in such a window.
fn page_in(view: &NSView) -> Option<Retained<WKWebView>> {
    use objc2::Message;
    let own = view.retain().downcast::<WKWebView>().ok();
    own.or_else(|| view.subviews().iter().find_map(|view| page_in(&view)))
}

fn asks(w: &World, view: &WKWebView, ask: &str) -> String {
    let said: Rc<RefCell<Option<String>>> = Rc::default();
    let into = said.clone();
    let done = block2::RcBlock::new(move |it: *mut AnyObject, _: *mut objc2_foundation::NSError| {
        // SAFETY: the engine hands over a live object or nothing.
        let it = unsafe { it.as_ref() }.and_then(|it| it.downcast_ref::<objc2_foundation::NSString>());
        *into.borrow_mut() = Some(it.map(|it| it.to_string()).unwrap_or_default());
    });
    // SAFETY: a live view on its own thread.
    unsafe { view.evaluateJavaScript_completionHandler(&objc2_foundation::NSString::from_str(ask), Some(&done)) };
    w.until("its answer", || said.borrow().is_some());
    said.take().expect("an answer")
}

fn an_extension_opens_its_window_at_the_page_and_pages_beside_it() {
    let data = Data::new();
    let w = World::with_keyboard(data.path());
    no_window_comes_up();
    let (it, all) = added(data.path());
    on(&w, &all);
    let page = w.open_as(Profile::Mine, "/count");
    let room = seat(&w, page);
    begins(&w, page, &room);
    let agents = w.open("/count");
    w.pages.warm();
    // At the page of an agent nothing comes up, whoever presses.
    w.pages.press_extension(agents, &it.key);
    w.wait(Duration::from_millis(500));
    assert!(SHOWN.with_borrow(Vec::is_empty));
    w.pages.press_extension(page, &it.key);
    w.until("its window", || !SHOWN.with_borrow(Vec::is_empty));
    let (window, at) = SHOWN.with_borrow(|all| all[0].clone());
    assert_eq!(
        Retained::as_ptr(&at).cast::<WKWebView>(),
        Retained::as_ptr(&room.page().expect("a page")),
        "it hangs at that page"
    );
    let view = window.contentViewController().and_then(|it| page_in(&it.view())).expect("a page in it");
    // It knows the page it is at, and neither one of an agent nor the one that waits for the person.
    w.until("it is drawn", || asks(&w, &view, "document.body.textContent").ends_with(" of 1"));
    let title = w.js(&room, "document.title");
    assert_eq!(asks(&w, &view, "document.body.textContent"), format!("{title} of 1"));

    // What it opens stands beside that page: a site, and a page of its own.
    for (path, words) in
        [(w.site.at("/words"), "/words"), (format!("webkit-extension://{}/small.html", it.key), "small")]
    {
        w.clear();
        asks(&w, &view, &format!("chrome.tabs.create({{ url: '{path}' }}); ''"));
        let opened = || {
            w.news.borrow().iter().find_map(|(from, news)| match news {
                News::Opened { page: new, address, behind: false } if *from == page => Some((*new, address.clone())),
                _ => None,
            })
        };
        w.until("a page beside it", || opened().is_some());
        let (new, address) = opened().expect("it");
        assert_eq!(address, path);
        w.hears(new, &News::Title(words.into()));
        // From a page of its own one gets back to the web.
        w.pages.go(new, &w.site.at("/icon"));
        w.hears(new, &News::Title("icon".into()));
        // And from the web to a page of its own.
        w.clear();
        w.pages.go(new, &format!("webkit-extension://{}/small.html", it.key));
        w.hears(new, &News::Title("small".into()));
        w.pages.close(new);
    }
    // It closes. The page has the keyboard again, and the next press opens it again.
    w.pages.keyboard(Some(page));
    w.window.makeFirstResponder(None);
    closed(&window);
    let first = w.window.firstResponder().expect("somebody has the keyboard");
    assert_eq!(Retained::as_ptr(&first).cast::<WKWebView>(), Retained::as_ptr(&room.page().expect("a page")));
    w.pages.press_extension(page, &it.key);
    w.until("its window again", || SHOWN.with_borrow(Vec::len) == 2);
    let window = SHOWN.with_borrow(|all| all[1].0.clone());
    let view = window.contentViewController().and_then(|it| page_in(&it.view())).expect("a page in it");
    w.until("it is drawn again", || asks(&w, &view, "document.body.textContent").contains(" of "));

    // Nobody has a page in front: nothing opens by itself, as many do to say hello.
    w.pages.place(page, None);
    w.clear();
    asks(&w, &view, &format!("chrome.tabs.create({{ url: '{}' }}); ''", w.site.at("/words")));
    w.wait(Duration::from_millis(700));
    assert!(!w.news.borrow().iter().any(|(_, news)| matches!(news, News::Opened { .. })));
}

/// By a press on its sign and on its list, and from its small window. Nothing before a press.
fn a_password_manager_fills_in_when_the_person_presses() {
    let data = Data::new();
    let w = World::with_keyboard(data.path());
    no_window_comes_up();
    let (from, to) = (data.path().join("keys"), data.path().join("extensions/keys"));
    [&from, &data.path().join("extensions")].map(|it| std::fs::create_dir_all(it).expect("a folder"));
    KEYS.iter().for_each(|(name, words)| std::fs::write(from.join(name), words).expect("a file"));
    unpack(&from, &to).expect("one that can be read");
    on(&w, &[("keys".into(), to)]);
    let title = |page: PageId, is: &str| w.heard(page, |n| matches!(n, News::Title(it) if it == is));
    let signed = |path: &str| {
        let page = w.open_as(Profile::Mine, path);
        let room = seat(&w, page);
        w.pages.keyboard(Some(page));
        w.until("its sign, and nothing filled in", || {
            (0..10).any(|_| {
                w.wait(Duration::from_millis(200));
                title(page, "keys true 0")
            }) || {
                w.pages.reload(page);
                false
            }
        });
        (page, room)
    };
    let (page, room) = signed("/login#new");
    w.touch(page, Touch::Key("Enter".into()));
    w.until("its list", || w.site.asked().iter().any(|it| it.contains("listed-true")));
    w.wait(Duration::from_millis(500));
    // The keyboard stays with the page here until the person presses in the list.
    for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
        w.mouse(&room, kind, (100.0, 250.0));
    }
    w.wait(Duration::from_secs(3));
    assert!(title(page, "keys filled 10"), "{:?}", w.site.asked());
    let (page, _room) = signed("/login");
    w.pages.press_extension(page, "keys");
    w.until("it to fill in from its small window", || title(page, "keys filled 10"));
}

/// The engine tells the view of a tab by itself what an extension wants of it, and throws when that sleeps.
fn an_extension_sends_a_tab_somewhere_that_sleeps() {
    let data = Data::new();
    let w = World::with_keyboard(data.path());
    w.pages.has_memory(crate::world::roomy);
    no_window_comes_up();
    let (it, all) = added(data.path());
    on(&w, &all);
    let page = w.open_as(Profile::Mine, "/count");
    let room = seat(&w, page);
    begins(&w, page, &room);
    let behind = w.open_as(Profile::Mine, "/words");
    w.pages.press_extension(page, &it.key);
    w.until("its window", || !SHOWN.with_borrow(Vec::is_empty));
    let window = SHOWN.with_borrow(|all| all[0].0.clone());
    let view = window.contentViewController().and_then(|it| page_in(&it.view())).expect("a page in it");
    w.until("it is drawn", || asks(&w, &view, "document.body.textContent").contains(" of "));
    let does = |what: &str| {
        w.hears(behind, &News::Asleep(true));
        w.wait(Duration::from_millis(500));
        w.clear();
        let ask = format!("chrome.tabs.query({{ active: false }}).then(([tab]) => chrome.tabs.{what}); ''");
        asks(&w, &view, &ask);
    };
    does(&format!("update(tab.id, {{ url: '{}' }})", w.site.at("/icon")));
    w.hears(behind, &News::Title("icon".into()));
    does("goBack(tab.id)");
    w.hears(behind, &News::Title("/words".into()));
    does("goForward(tab.id)");
    w.hears(behind, &News::Title("icon".into()));
    does("reload(tab.id)");
    w.hears(behind, &News::Loaded { ok: true });
    does("setZoom(tab.id, 1.5)");
    w.hears(behind, &News::Zoom(1.5));
    assert!(!w.heard(behind, |n| *n == News::Asleep(false)), "its size waits until somebody looks");
}

/// There it writes nothing, and what it keeps out elsewhere comes.
fn an_extension_is_off_on_the_one_site_where_i_said_so() {
    let data = Data::new();
    let w = World::with_keyboard(data.path());
    let (it, all) = added(data.path());
    on(&w, &all);
    let page = w.open_as(Profile::Mine, "/count");
    let room = seat(&w, page);
    begins(&w, page, &room);
    let (one, other) = (w.site.at("/count"), format!("http://localhost:{}/count", w.site.port));
    let sees = |address: &str| {
        w.clear();
        w.pages.go(page, address);
        w.hears(page, &News::Loaded { ok: true });
        w.wait(Duration::from_millis(600));
        let ask = "fetch('/words?ad').then(() => document.title = 'came', () => document.title = 'kept out')";
        w.js(&room, ask);
        w.until("an answer", || ["came", "kept out"].contains(&&*w.js(&room, "document.title")));
        (hat(&w, &room) != "undefined", w.js(&room, "document.title"))
    };
    let (off, works) = ((false, "came".to_owned()), (true, "kept out".to_owned()));
    let site = site_of(&one).expect("a site");
    assert_eq!((sees(&one), sees(&other)), (works.clone(), works.clone()));
    w.pages.extensions_off([(it.key.clone(), vec![site.clone()])].into());
    assert_eq!((sees(&one), sees(&other)), (off.clone(), works.clone()), "off there, and nowhere else");
    // After a restart it is off there from its beginning.
    on(&w, &[]);
    on(&w, &all);
    w.pages.go(page, &other);
    begins(&w, page, &room);
    assert_eq!((sees(&one), sees(&other)), (off, works.clone()));
    w.pages.extensions_off([].into());
    assert_eq!(sees(&one), works, "and on again");
}

/// A page that shows a file has a rule of ours, and that one must not cost it those of an extension.
fn what_an_extension_keeps_out_stays_out_after_a_file_too() {
    let data = Data::new();
    let w = World::with_keyboard(data.path());
    let (_, all) = added(data.path());
    on(&w, &all);
    let page = w.open_as(Profile::Mine, "/count");
    let room = seat(&w, page);
    begins(&w, page, &room);
    let file = data.path().join("report.html");
    std::fs::write(&file, "<title>report</title>").expect("a file");
    for after in ["a site", "a file"] {
        for (what, ends) in [("/words", "came"), ("/words?ad", "kept out")] {
            w.js(
                &room,
                &format!("fetch('{what}').then(() => document.title = 'came', () => document.title = 'kept out')"),
            );
            w.until(&format!("{what} after {after}: {ends}"), || w.js(&room, "document.title") == ends);
        }
        w.clear();
        w.pages.go(page, &format!("file://{}", file.display()));
        w.hears(page, &News::Title("report".into()));
        w.pages.go(page, &w.site.at("/count"));
        w.until("the site again", || w.js(&room, "location.pathname") == "/count");
    }
}

const DATA: &str = "NOVA_TEST_EXTENSIONS";
const KEEPS: &str = "what_an_extension_keeps_lasts_until_it_is_removed";

/// Each time another program, as after a restart. What it says first: how often the extension was asked before.
fn what_an_extension_keeps_lasts_until_it_is_removed() {
    if let Some(it) = std::env::var_os(DATA) {
        let (data, does) = (PathBuf::from(it), std::env::var("NOVA_TEST_DOES").expect("what"));
        let all = vec![("paper-hat".to_owned(), data.join("extensions/paper-hat"))];
        let w = World::with_keyboard(&data);
        on(&w, &all);
        // This tab comes before the engine has read the extension, and waits for it.
        let its = w.pages.open(Profile::Mine, "webkit-extension://paper-hat/small.html");
        w.hears(its, &News::Title("small".into()));
        let page = w.open_as(Profile::Mine, "/count");
        let room = seat(&w, page);
        println!("it says {}", if does == "knows" { wears(&w, &room) } else { begins(&w, page, &room) });
        w.wait(Duration::from_secs(1));
        if does == "knows" {
            on(&w, &[]);
            w.pages.forget_extension("paper-hat");
            w.wait(Duration::from_secs(1));
        }
        return;
    }
    let data = Data::new();
    added(data.path());
    for (does, times) in [("begins", 0), ("knows", 1), ("begins", 0)] {
        let next = std::process::Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", KEEPS])
            .envs([(DATA, data.path().as_os_str()), ("NOVA_TEST_DOES", does.as_ref())])
            .output();
        let next = next.expect("its words");
        let said = String::from_utf8_lossy(&next.stdout);
        assert!(
            said.contains(&format!("it says {times} ISOLATED")),
            "{does}: {said} {}",
            String::from_utf8_lossy(&next.stderr)
        );
    }
}

fn an_extension_that_cannot_start_says_so_and_no_page_waits_for_it() {
    let (data, w) = crate::flows::world();
    let folder = data.path().join("broken");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join("manifest.json"), "no manifest").expect("a file");
    let said: Rc<RefCell<Vec<String>>> = Rc::default();
    let into = said.clone();
    w.pages.extensions(&[("broken".into(), folder)], move |key| into.borrow_mut().push(key.into()));
    w.open_as(Profile::Mine, "/count");
    assert_eq!(*said.borrow(), ["broken"]);
}
